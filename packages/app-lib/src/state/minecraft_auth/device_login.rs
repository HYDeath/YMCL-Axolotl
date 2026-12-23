//! Signing in with a code the user enters on Microsoft's page (RFC 8628).
//!
//! The launcher asks Microsoft from here rather than from the interface, whose
//! timers slow down while the launcher is behind the browser.

use std::future::Future;
use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{
    Credentials, MICROSOFT_CLIENT_ID, MICROSOFT_TOKEN_URL, MicrosoftOAuthError,
    MinecraftAuthStep, MinecraftAuthenticationError, OAuthToken,
    REQUESTED_SCOPE, RequestWithDate, auth_retry, exchange_microsoft_login,
    get_date_header, microsoft_response,
};
use crate::util::fetch::INSECURE_REQWEST_CLIENT;

const MICROSOFT_DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
/// Every `slow_down` lengthens the interval by this much for good, as RFC 8628
/// section 3.5 demands.
const SLOW_DOWN_STEP: Duration = Duration::from_secs(5);
const POLL_TIMEOUT: Duration = Duration::from_secs(15);

/// Microsoft's reply to a request for a code. `device_code` can redeem the
/// sign-in, so it never leaves the backend.
#[derive(Deserialize)]
struct DeviceCodeGrant {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

/// The interval RFC 8628 prescribes when the server names none.
fn default_interval() -> u64 {
    5
}

/// Reports the progress of a device-code sign-in to the interface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceLoginEvent {
    /// The code is ready to be entered at `verification_uri`.
    Code {
        user_code: String,
        verification_uri: String,
    },
    /// The user has approved the sign-in, which is now being finished.
    Approved,
}

/// How a device-code sign-in ended. It can carry credentials, so only tests may
/// print it.
#[derive(Serialize)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeviceLoginOutcome<C = Credentials> {
    SignedIn { credentials: C },
    Expired,
    Declined,
    Cancelled,
}

/// Microsoft's answer to one poll.
#[derive(Debug, PartialEq, Eq)]
enum DeviceCodeReply<T> {
    Pending,
    SlowDown,
    Expired,
    Declined,
    Approved(T),
}

impl<T> DeviceCodeReply<T> {
    fn map<U>(self, approved: impl FnOnce(T) -> U) -> DeviceCodeReply<U> {
        match self {
            Self::Pending => DeviceCodeReply::Pending,
            Self::SlowDown => DeviceCodeReply::SlowDown,
            Self::Expired => DeviceCodeReply::Expired,
            Self::Declined => DeviceCodeReply::Declined,
            Self::Approved(value) => DeviceCodeReply::Approved(approved(value)),
        }
    }
}

/// How often, and for how long, Microsoft may be asked about one code.
struct PollSchedule {
    interval: Duration,
    slow_down_step: Duration,
    expires_in: Duration,
}

impl PollSchedule {
    fn new(grant: &DeviceCodeGrant) -> Self {
        Self {
            interval: Duration::from_secs(grant.interval.max(1)),
            slow_down_step: SLOW_DOWN_STEP,
            expires_in: Duration::from_secs(grant.expires_in),
        }
    }
}

/// Signs in with a code. Cancelling `cancel` ends it at any point before
/// `accept`, which is asked last and decides whether the account is stored.
pub async fn device_login(
    cancel: &CancellationToken,
    on_event: impl Fn(DeviceLoginEvent),
    accept: impl FnOnce() -> bool,
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite> + Copy,
) -> crate::Result<DeviceLoginOutcome> {
    let Some(grant) = cancel.run_until_cancelled(request_device_code()).await
    else {
        return Ok(DeviceLoginOutcome::Cancelled);
    };
    let grant = grant?;
    let schedule = PollSchedule::new(&grant);
    on_event(DeviceLoginEvent::Code {
        user_code: grant.user_code,
        verification_uri: grant.verification_uri,
    });

    let outcome = redeem_device_code(
        schedule,
        cancel,
        || poll_device_code(&grant.device_code),
        || on_event(DeviceLoginEvent::Approved),
        exchange_microsoft_login,
        accept,
    )
    .await?;
    if let DeviceLoginOutcome::SignedIn { credentials } = &outcome {
        credentials.upsert(exec).await?;
    }
    Ok(outcome)
}

/// Waits for the approval of a code and exchanges it. `poll` is never called
/// sooner than the schedule allows, not even for the first time.
async fn redeem_device_code<T, C, Poll, Exchange>(
    mut schedule: PollSchedule,
    cancel: &CancellationToken,
    mut poll: impl FnMut() -> Poll,
    on_approved: impl FnOnce(),
    exchange: impl FnOnce(T) -> Exchange,
    accept: impl FnOnce() -> bool,
) -> crate::Result<DeviceLoginOutcome<C>>
where
    Poll: Future<Output = crate::Result<DeviceCodeReply<T>>>,
    Exchange: Future<Output = crate::Result<C>>,
{
    let expires_at = Instant::now() + schedule.expires_in;
    let approval = loop {
        let next_poll = Instant::now() + schedule.interval;
        let wait = tokio::time::sleep_until(next_poll.min(expires_at));
        if cancel.run_until_cancelled(wait).await.is_none() {
            return Ok(DeviceLoginOutcome::Cancelled);
        }
        if next_poll >= expires_at {
            return Ok(DeviceLoginOutcome::Expired);
        }
        let Some(reply) = cancel.run_until_cancelled(poll()).await else {
            return Ok(DeviceLoginOutcome::Cancelled);
        };
        match reply? {
            DeviceCodeReply::Pending => {}
            DeviceCodeReply::SlowDown => {
                schedule.interval += schedule.slow_down_step;
            }
            DeviceCodeReply::Expired => return Ok(DeviceLoginOutcome::Expired),
            DeviceCodeReply::Declined => {
                return Ok(DeviceLoginOutcome::Declined);
            }
            DeviceCodeReply::Approved(approval) => break approval,
        }
    };

    on_approved();
    let Some(credentials) =
        cancel.run_until_cancelled(exchange(approval)).await
    else {
        return Ok(DeviceLoginOutcome::Cancelled);
    };
    let credentials = credentials?;
    Ok(if accept() {
        DeviceLoginOutcome::SignedIn { credentials }
    } else {
        DeviceLoginOutcome::Cancelled
    })
}

#[tracing::instrument(skip_all)]
async fn request_device_code() -> crate::Result<DeviceCodeGrant> {
    let request_error = |source| MinecraftAuthenticationError::Request {
        source,
        step: MinecraftAuthStep::GetOAuthToken,
    };
    let form = [
        ("client_id", MICROSOFT_CLIENT_ID),
        ("scope", REQUESTED_SCOPE),
    ];
    let res = auth_retry(|| {
        INSECURE_REQWEST_CLIENT
            .post(MICROSOFT_DEVICE_CODE_URL)
            .header("Accept", "application/json")
            .form(&form)
            .send()
    })
    .await
    .map_err(request_error)?;
    let status = res.status();
    let text = res.text().await.map_err(request_error)?;

    Ok(microsoft_response(
        status,
        &text,
        MinecraftAuthStep::GetOAuthToken,
        false,
    )?)
}

#[tracing::instrument(skip_all)]
async fn poll_device_code(
    device_code: &str,
) -> crate::Result<DeviceCodeReply<RequestWithDate<OAuthToken>>> {
    let request = async {
        let res = INSECURE_REQWEST_CLIENT
            .post(MICROSOFT_TOKEN_URL)
            .header("Accept", "application/json")
            .timeout(POLL_TIMEOUT)
            .form(&[
                ("client_id", MICROSOFT_CLIENT_ID),
                ("device_code", device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .send()
            .await?;
        let status = res.status();
        let date = get_date_header(res.headers());
        Ok::<_, reqwest::Error>((status, date, res.text().await?))
    };
    let (status, date, text) = match request.await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(
                "Could not ask Microsoft about the device code, trying again: {error}"
            );
            return Ok(if error.is_timeout() {
                DeviceCodeReply::SlowDown
            } else {
                DeviceCodeReply::Pending
            });
        }
    };

    Ok(interpret_reply(status, &text)?
        .map(|value| RequestWithDate { date, value }))
}

fn interpret_reply(
    status: StatusCode,
    text: &str,
) -> Result<DeviceCodeReply<OAuthToken>, MinecraftAuthenticationError> {
    let error = serde_json::from_str::<MicrosoftOAuthError>(text).ok();
    Ok(match error.as_ref().map(|error| error.error.as_str()) {
        Some("authorization_pending") => DeviceCodeReply::Pending,
        Some("slow_down") => DeviceCodeReply::SlowDown,
        Some("expired_token") => DeviceCodeReply::Expired,
        Some("authorization_declined" | "access_denied") => {
            DeviceCodeReply::Declined
        }
        _ if status.is_server_error()
            || status == StatusCode::TOO_MANY_REQUESTS =>
        {
            DeviceCodeReply::SlowDown
        }
        _ => DeviceCodeReply::Approved(microsoft_response(
            status,
            text,
            MinecraftAuthStep::GetOAuthToken,
            false,
        )?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    const TICK: Duration = Duration::from_millis(40);
    const LONG: Duration = Duration::from_secs(60);

    fn schedule(expires_in: Duration) -> PollSchedule {
        PollSchedule {
            interval: TICK,
            slow_down_step: TICK * 3,
            expires_in,
        }
    }

    /// Replays `replies` and records when each of them was asked for.
    struct Microsoft {
        started: Instant,
        replies: RefCell<VecDeque<DeviceCodeReply<&'static str>>>,
        asked: RefCell<Vec<Duration>>,
    }

    impl Microsoft {
        fn new(
            replies: impl IntoIterator<Item = DeviceCodeReply<&'static str>>,
        ) -> Self {
            Self {
                started: Instant::now(),
                replies: RefCell::new(replies.into_iter().collect()),
                asked: RefCell::default(),
            }
        }

        async fn poll(&self) -> crate::Result<DeviceCodeReply<&'static str>> {
            self.asked.borrow_mut().push(self.started.elapsed());
            Ok(self
                .replies
                .borrow_mut()
                .pop_front()
                .unwrap_or(DeviceCodeReply::Pending))
        }

        fn gaps(&self) -> Vec<Duration> {
            let asked = self.asked.borrow();
            std::iter::once(asked[0])
                .chain(asked.windows(2).map(|pair| pair[1] - pair[0]))
                .collect()
        }
    }

    #[tokio::test]
    async fn an_approved_code_signs_in() {
        let microsoft = Microsoft::new([
            DeviceCodeReply::Pending,
            DeviceCodeReply::Approved("approval"),
        ]);
        let approved = Cell::new(false);
        let outcome = redeem_device_code(
            schedule(LONG),
            &CancellationToken::new(),
            || microsoft.poll(),
            || approved.set(true),
            async |approval| {
                assert!(approved.get(), "the interface hears of it first");
                Ok(format!("{approval} exchanged"))
            },
            || true,
        )
        .await
        .unwrap();

        assert_eq!(
            outcome,
            DeviceLoginOutcome::SignedIn {
                credentials: "approval exchanged".to_string()
            }
        );
        assert_eq!(microsoft.asked.borrow().len(), 2);
    }

    #[tokio::test]
    async fn slow_down_lengthens_every_later_interval() {
        let microsoft = Microsoft::new([
            DeviceCodeReply::Pending,
            DeviceCodeReply::SlowDown,
            DeviceCodeReply::Pending,
            DeviceCodeReply::Approved("approval"),
        ]);
        redeem_device_code(
            schedule(LONG),
            &CancellationToken::new(),
            || microsoft.poll(),
            || {},
            async |_| Ok(()),
            || true,
        )
        .await
        .unwrap();

        let gaps = microsoft.gaps();
        assert_eq!(gaps.len(), 4);
        assert!(gaps[0] >= TICK && gaps[1] >= TICK, "{gaps:?}");
        assert!(gaps[2] >= TICK * 4 && gaps[3] >= TICK * 4, "{gaps:?}");
    }

    #[tokio::test]
    async fn an_unanswered_code_expires() {
        let microsoft = Microsoft::new([]);
        let outcome = redeem_device_code(
            schedule(TICK * 5 / 2),
            &CancellationToken::new(),
            || microsoft.poll(),
            || panic!("nobody approved the code"),
            async |_| Ok(()),
            || true,
        )
        .await
        .unwrap();

        assert_eq!(outcome, DeviceLoginOutcome::Expired);
        assert!(microsoft.asked.borrow().len() <= 2);
    }

    #[tokio::test]
    async fn cancelling_while_microsoft_answers_discards_the_approval() {
        let cancel = CancellationToken::new();
        let outcome = redeem_device_code(
            schedule(LONG),
            &cancel,
            || async {
                cancel.cancel();
                tokio::task::yield_now().await;
                Ok(DeviceCodeReply::Approved("late"))
            },
            || panic!("a cancelled sign-in must not continue"),
            async |_| Ok(()),
            || panic!("a cancelled sign-in must not be stored"),
        )
        .await
        .unwrap();

        assert_eq!(outcome, DeviceLoginOutcome::Cancelled);
    }

    #[tokio::test]
    async fn cancelling_while_finishing_does_not_sign_in() {
        let cancel = CancellationToken::new();
        let microsoft = Microsoft::new([DeviceCodeReply::Approved("approval")]);
        let outcome = redeem_device_code(
            schedule(LONG),
            &cancel,
            || microsoft.poll(),
            || {},
            async |_| {
                cancel.cancel();
                tokio::task::yield_now().await;
                Ok(())
            },
            || panic!("a cancelled sign-in must not be stored"),
        )
        .await
        .unwrap();
        assert_eq!(outcome, DeviceLoginOutcome::Cancelled);

        let microsoft = Microsoft::new([DeviceCodeReply::Approved("approval")]);
        let refused = redeem_device_code(
            schedule(LONG),
            &CancellationToken::new(),
            || microsoft.poll(),
            || {},
            async |_| Ok(()),
            || false,
        )
        .await
        .unwrap();
        assert_eq!(refused, DeviceLoginOutcome::Cancelled);
    }

    #[test]
    fn microsoft_replies_are_told_apart() {
        let reply = |status: u16, text: &str| {
            interpret_reply(StatusCode::from_u16(status).unwrap(), text)
                .map(|reply| reply.map(|token| token.expires_in))
        };
        let refusal = |error: &str| format!(r#"{{"error":"{error}"}}"#);

        for (status, error, expected) in [
            (400, "authorization_pending", DeviceCodeReply::Pending),
            (400, "slow_down", DeviceCodeReply::SlowDown),
            (400, "expired_token", DeviceCodeReply::Expired),
            (400, "authorization_declined", DeviceCodeReply::Declined),
            (400, "access_denied", DeviceCodeReply::Declined),
            (503, "temporarily_unavailable", DeviceCodeReply::SlowDown),
        ] {
            assert_eq!(reply(status, &refusal(error)).unwrap(), expected);
        }
        assert_eq!(reply(502, "<html>").unwrap(), DeviceCodeReply::SlowDown);
        assert_eq!(reply(429, "").unwrap(), DeviceCodeReply::SlowDown);
        assert_eq!(
            reply(
                200,
                r#"{"expires_in":3600,"access_token":"a","refresh_token":"r"}"#
            )
            .unwrap(),
            DeviceCodeReply::Approved(3600)
        );
        assert!(reply(400, &refusal("invalid_grant")).is_err());
    }

    #[test]
    fn the_interface_never_receives_the_device_code() {
        let event = serde_json::to_value(DeviceLoginEvent::Code {
            user_code: "ABCD1234".to_string(),
            verification_uri: "https://www.microsoft.com/link".to_string(),
        })
        .unwrap();
        assert_eq!(
            event,
            serde_json::json!({
                "type": "code",
                "user_code": "ABCD1234",
                "verification_uri": "https://www.microsoft.com/link",
            })
        );
        assert_eq!(
            serde_json::to_value(DeviceLoginEvent::Approved).unwrap(),
            serde_json::json!({ "type": "approved" })
        );
        assert_eq!(
            serde_json::to_value(DeviceLoginOutcome::<Credentials>::Expired)
                .unwrap(),
            serde_json::json!({ "status": "expired" })
        );
    }
}
