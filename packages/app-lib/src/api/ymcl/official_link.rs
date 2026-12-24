//! Which site role a Microsoft (official) account belongs to.
//!
//! After a player signs in with Microsoft inside the official domain, the
//! launcher asks the site which role owns that official UUID. The site proves
//! ownership itself by reading the profile behind the Minecraft access token,
//! so no UUID is ever trusted from the launcher. The lookup only reads: it
//! never links, transfers or signs anyone in, and the QQ session stays the
//! only identity of a site account.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::official::OFFICIAL_DOMAIN_ORIGIN;
use crate::State;
use crate::state::Credentials;

const RESOLVE_PATH: &str = "/api/plugins/ymcl-adapter/v1/auth/official/resolve";
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ROLE_NAME_CHARS: usize = 64;

/// The site's answer for one official account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OfficialLink {
    /// The official account belongs to a site role, which may be locked.
    Linked {
        role_name: Option<String>,
        locked: bool,
    },
    /// The site has no role for this official account yet.
    NotLinked { official_name: Option<String> },
    /// The Microsoft account owns no Minecraft: Java Edition profile.
    NoProfile,
    /// This domain cannot answer the question.
    Unsupported,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveResponse {
    linked: bool,
    #[serde(default)]
    role_name: Option<String>,
    #[serde(default)]
    official_name: Option<String>,
    #[serde(default)]
    locked: bool,
}

#[derive(Deserialize, Default)]
struct ErrorResponse {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    retry_after: Option<u64>,
}

fn clean_name(name: Option<String>) -> Option<String> {
    let name = name?;
    let name: String = name
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_ROLE_NAME_CHARS)
        .collect();
    (!name.is_empty()).then_some(name)
}

fn failure(message: impl Into<String>) -> crate::Error {
    crate::ErrorKind::OtherError(message.into()).into()
}

/// Turns the site's reply into an [`OfficialLink`].
fn interpret(status: u16, body: &[u8]) -> crate::Result<OfficialLink> {
    if status == 200 {
        let response: ResolveResponse =
            serde_json::from_slice(body).map_err(|_| unreadable_reply())?;
        return Ok(if response.linked {
            OfficialLink::Linked {
                role_name: clean_name(response.role_name),
                locked: response.locked,
            }
        } else {
            OfficialLink::NotLinked {
                official_name: clean_name(response.official_name),
            }
        });
    }
    let error: ErrorResponse = serde_json::from_slice(body).unwrap_or_default();
    match (status, error.error.as_deref()) {
        (404, Some("no_profile")) => Ok(OfficialLink::NoProfile),
        (404 | 405 | 501, _) => Ok(OfficialLink::Unsupported),
        (401 | 403, _) => {
            Err(failure("微软账号的登录已失效，请移除后重新登录"))
        }
        (429, _) => Err(failure(match error.retry_after {
            Some(seconds) if seconds > 0 => {
                format!("查询过于频繁，{seconds} 秒后再试")
            }
            _ => "查询过于频繁，请稍后再试".to_string(),
        })),
        (502, _) => Err(failure("正版服务暂时不可用，稍后重试")),
        (503, _) => Err(failure("站点身份服务暂不可用")),
        (400, _) => {
            Err(failure("查询正版关联的请求无效，请移除后重新登录微软账号"))
        }
        _ => Err(failure(format!(
            "查询正版关联失败（HTTP {status}），请稍后再试"
        ))),
    }
}

fn unreadable_reply() -> crate::Error {
    crate::ErrorKind::OtherError("站点返回的正版关联信息无法识别".to_string())
        .into()
}

/// Only the official domain may receive a Minecraft access token: any other
/// site could use it to act on the player's Minecraft account.
fn may_receive_token(origin: &str) -> bool {
    origin.trim_end_matches('/') == OFFICIAL_DOMAIN_ORIGIN
}

/// Asks the domain which site role owns the official account `account_id`.
pub async fn resolve(
    domain_id: &str,
    account_id: &str,
) -> crate::Result<OfficialLink> {
    let origin = super::registry::domain_origin(domain_id).await?;
    if !may_receive_token(&origin) {
        return Ok(OfficialLink::Unsupported);
    }
    let state = State::get().await?;
    let credentials = Credentials::get_refreshed(account_id, &state.pool)
        .await?
        .filter(Credentials::is_microsoft)
        .ok_or_else(|| {
            crate::Error::from(crate::ErrorKind::InputError(
                "只能查询微软正版账号的关联".to_string(),
            ))
        })?;
    let url = format!("{}{RESOLVE_PATH}", origin.trim_end_matches('/'));
    let response = state
        .configured_http_client()
        .post(&url)
        .timeout(RESOLVE_TIMEOUT)
        .json(&serde_json::json!({ "access_token": credentials.access_token }))
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(error = %error, "official link lookup failed");
            crate::Error::from(crate::ErrorKind::OtherError(
                "无法连接站点查询正版关联，请检查网络后重试".to_string(),
            ))
        })?;
    let status = response.status().as_u16();
    let body = response.bytes().await.unwrap_or_default();
    interpret(status, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(result: crate::Result<OfficialLink>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn linked_reply_names_the_role() {
        assert_eq!(
            interpret(
                200,
                br#"{"linked":true,"roleName":" Steve ","officialName":"Notch"}"#,
            )
            .unwrap(),
            OfficialLink::Linked {
                role_name: Some("Steve".to_string()),
                locked: false,
            }
        );
    }

    #[test]
    fn linked_reply_without_a_role_name_or_with_a_lock() {
        assert_eq!(
            interpret(
                200,
                br#"{"linked":true,"roleName":null,"officialName":"Notch"}"#
            )
            .unwrap(),
            OfficialLink::Linked {
                role_name: None,
                locked: false,
            }
        );
        assert_eq!(
            interpret(
                200,
                br#"{"linked":true,"roleName":"Steve","locked":true}"#
            )
            .unwrap(),
            OfficialLink::Linked {
                role_name: Some("Steve".to_string()),
                locked: true,
            }
        );
    }

    #[test]
    fn unlinked_reply_keeps_the_official_name() {
        assert_eq!(
            interpret(200, br#"{"linked":false,"officialName":"Notch"}"#)
                .unwrap(),
            OfficialLink::NotLinked {
                official_name: Some("Notch".to_string())
            }
        );
        assert_eq!(
            interpret(200, br#"{"linked":false}"#).unwrap(),
            OfficialLink::NotLinked {
                official_name: None
            }
        );
    }

    #[test]
    fn missing_profile_differs_from_a_missing_endpoint() {
        assert_eq!(
            interpret(404, br#"{"error":"no_profile"}"#).unwrap(),
            OfficialLink::NoProfile
        );
        for (status, body) in [
            (404, &b""[..]),
            (404, &b"<html>"[..]),
            (405, &b""[..]),
            (501, &b""[..]),
        ] {
            assert_eq!(
                interpret(status, body).unwrap(),
                OfficialLink::Unsupported
            );
        }
    }

    #[test]
    fn error_replies_explain_themselves() {
        assert_eq!(
            message(interpret(
                429,
                br#"{"error":"rate_limited","retry_after":30}"#
            )),
            "Error: 查询过于频繁，30 秒后再试"
        );
        assert_eq!(
            message(interpret(429, br#"{"error":"rate_limited"}"#)),
            "Error: 查询过于频繁，请稍后再试"
        );
        assert_eq!(
            message(interpret(502, br#"{"error":"upstream"}"#)),
            "Error: 正版服务暂时不可用，稍后重试"
        );
        assert_eq!(
            message(interpret(503, br#"{"error":"unavailable"}"#)),
            "Error: 站点身份服务暂不可用"
        );
        assert!(interpret(401, br#"{"error":"invalid_token"}"#).is_err());
        assert!(interpret(400, br#"{"error":"invalid_request"}"#).is_err());
        assert!(interpret(500, b"").is_err());
        assert!(interpret(200, b"not json").is_err());
    }

    #[test]
    fn only_the_official_origin_receives_tokens() {
        assert!(may_receive_token("https://doc.uwqq.com"));
        assert!(may_receive_token("https://doc.uwqq.com/"));
        assert!(!may_receive_token("https://nb.i9mr.com"));
        assert!(!may_receive_token("http://110.42.62.221:18000"));
        assert!(!may_receive_token("https://doc.uwqq.com.evil.example"));
        assert!(!may_receive_token("https://example.com"));
    }

    #[test]
    fn link_serializes_with_a_status_tag() {
        assert_eq!(
            serde_json::to_value(OfficialLink::Linked {
                role_name: Some("Steve".to_string()),
                locked: true,
            })
            .unwrap(),
            serde_json::json!({"status": "linked", "role_name": "Steve", "locked": true})
        );
        assert_eq!(
            serde_json::to_value(OfficialLink::NotLinked {
                official_name: None
            })
            .unwrap(),
            serde_json::json!({"status": "not_linked", "official_name": null})
        );
        assert_eq!(
            serde_json::to_value(OfficialLink::NoProfile).unwrap(),
            serde_json::json!({"status": "no_profile"})
        );
    }
}
