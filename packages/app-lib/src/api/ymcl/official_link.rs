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
    /// The official account belongs to a site role.
    Linked { role_name: String },
    /// The site has no role for this official account yet.
    NotLinked,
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

/// Turns the site's reply into an [`OfficialLink`].
fn interpret(status: u16, body: &[u8]) -> crate::Result<OfficialLink> {
    match status {
        200 => {
            let response: ResolveResponse =
                serde_json::from_slice(body).map_err(|_| unreadable_reply())?;
            if !response.linked {
                return Ok(OfficialLink::NotLinked);
            }
            let role_name = clean_name(response.role_name)
                .or_else(|| clean_name(response.official_name))
                .ok_or_else(unreadable_reply)?;
            Ok(OfficialLink::Linked { role_name })
        }
        401 | 403 => Err(crate::ErrorKind::OtherError(
            "微软账号的登录已失效，请移除后重新登录".to_string(),
        )
        .into()),
        404 | 405 | 501 => Ok(OfficialLink::Unsupported),
        _ => Err(crate::ErrorKind::OtherError(format!(
            "查询正版关联失败（HTTP {status}），请稍后再试"
        ))
        .into()),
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

    #[test]
    fn linked_reply_names_the_role() {
        let link = interpret(
            200,
            br#"{"linked":true,"roleName":" Steve ","officialName":"Notch"}"#,
        )
        .unwrap();
        assert_eq!(
            link,
            OfficialLink::Linked {
                role_name: "Steve".to_string()
            }
        );
    }

    #[test]
    fn linked_reply_falls_back_to_the_official_name() {
        let link = interpret(200, br#"{"linked":true,"officialName":"Notch"}"#)
            .unwrap();
        assert_eq!(
            link,
            OfficialLink::Linked {
                role_name: "Notch".to_string()
            }
        );
    }

    #[test]
    fn unlinked_and_unsupported_replies() {
        assert_eq!(
            interpret(200, br#"{"linked":false}"#).unwrap(),
            OfficialLink::NotLinked
        );
        for status in [404, 405, 501] {
            assert_eq!(
                interpret(status, b"").unwrap(),
                OfficialLink::Unsupported
            );
        }
    }

    #[test]
    fn bad_replies_are_errors() {
        assert!(interpret(200, b"not json").is_err());
        assert!(interpret(200, br#"{"linked":true,"roleName":"  "}"#).is_err());
        assert!(interpret(401, b"").is_err());
        assert!(interpret(500, b"").is_err());
    }

    #[test]
    fn only_the_official_origin_receives_tokens() {
        assert!(may_receive_token("https://nb.i9mr.com"));
        assert!(may_receive_token("https://nb.i9mr.com/"));
        assert!(!may_receive_token("http://110.42.62.221:18000"));
        assert!(!may_receive_token("https://nb.i9mr.com.evil.example"));
        assert!(!may_receive_token("https://example.com"));
    }

    #[test]
    fn link_serializes_with_a_status_tag() {
        assert_eq!(
            serde_json::to_value(OfficialLink::Linked {
                role_name: "Steve".to_string()
            })
            .unwrap(),
            serde_json::json!({"status": "linked", "role_name": "Steve"})
        );
        assert_eq!(
            serde_json::to_value(OfficialLink::NotLinked).unwrap(),
            serde_json::json!({"status": "not_linked"})
        );
    }
}
