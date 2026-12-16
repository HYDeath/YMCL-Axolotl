//! Game-session presence (YAP extension, adapter `/v1/game-sessions`).
//!
//! While a game client started by this launcher is running with a domain
//! account of the active domain, the launcher registers a session for the
//! selected profile, heartbeats it and ends it when the process exits. The
//! domain uses it to let that client join without a password; other launchers
//! keep using the password. Everything here is best effort and never affects
//! the game. If the launcher itself quits, the server's TTL expires the
//! session.

use std::future::Future;
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::state::{Credentials, State};

const DEFAULT_HEARTBEAT: Duration = Duration::from_secs(60);
const MIN_HEARTBEAT: Duration = Duration::from_secs(10);
const MAX_HEARTBEAT: Duration = Duration::from_secs(600);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// How often the waiter checks whether the game is still running.
const LIVENESS_POLL: Duration = Duration::from_secs(1);

/// A registered session as returned by `POST /v1/game-sessions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Registered {
    pub session_id: String,
    pub heartbeat: Duration,
}

/// Why a call did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CallFailure {
    /// 401 / 403 (e.g. `profile_not_owned`): stop silently for this process.
    Rejected,
    /// 404 `unknown_session` on heartbeat: register again.
    UnknownSession,
    /// Network or other server error: retry on the normal schedule.
    Transient,
}

/// The three adapter calls, abstracted so the scheduling can be tested.
pub(crate) trait GameSessionApi {
    fn register(
        &self,
    ) -> impl Future<Output = Result<Registered, CallFailure>> + Send;
    fn heartbeat(
        &self,
        session_id: &str,
    ) -> impl Future<Output = Result<(), CallFailure>> + Send;
    fn end(&self, session_id: &str) -> impl Future<Output = ()> + Send;
}

/// Waits up to `duration`; returns false as soon as the game process is gone.
pub(crate) trait ProcessWatch {
    fn wait_while_alive(
        &self,
        duration: Duration,
    ) -> impl Future<Output = bool> + Send;
    fn is_alive(&self) -> bool;
}

/// How the session loop ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LoopEnd {
    /// The process exited; the last session (if any) was ended.
    ProcessExited { ended: Option<String> },
    /// The domain rejected the account or profile; nothing more is sent.
    Rejected,
}

/// Registers, heartbeats every `heartbeatSeconds`, re-registers after an
/// `unknown_session`, and ends the session once the process exits.
pub(crate) async fn run_session_loop<A, W>(api: &A, watch: &W) -> LoopEnd
where
    A: GameSessionApi + Sync,
    W: ProcessWatch + Sync,
{
    let mut current: Option<String> = None;
    let mut interval = DEFAULT_HEARTBEAT;
    loop {
        if !watch.is_alive() {
            break;
        }
        match &current {
            None => match api.register().await {
                Ok(registered) => {
                    interval = registered.heartbeat;
                    current = Some(registered.session_id);
                }
                Err(CallFailure::Rejected) => return LoopEnd::Rejected,
                Err(_) => {}
            },
            Some(session_id) => match api.heartbeat(session_id).await {
                Ok(()) => {}
                Err(CallFailure::UnknownSession) => {
                    current = None;
                    continue;
                }
                Err(CallFailure::Rejected) => return LoopEnd::Rejected,
                Err(CallFailure::Transient) => {}
            },
        }
        if !watch.wait_while_alive(interval).await {
            break;
        }
    }
    if let Some(session_id) = &current {
        api.end(session_id).await;
    }
    LoopEnd::ProcessExited { ended: current }
}

/// Reads `{"sessionId": "...", "heartbeatSeconds": 60}` tolerantly: snake
/// case, numeric strings and a missing interval are accepted.
pub(crate) fn parse_registered(value: &Value) -> Option<Registered> {
    let root = value
        .get("data")
        .filter(|data| data.is_object())
        .unwrap_or(value);
    let session_id = ["sessionId", "session_id", "id"]
        .iter()
        .find_map(|key| root.get(*key))
        .and_then(|id| match id {
            Value::String(text) => Some(text.trim().to_string()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .filter(|id| !id.is_empty() && id.len() <= 64)?;
    let seconds = ["heartbeatSeconds", "heartbeat_seconds"]
        .iter()
        .find_map(|key| root.get(*key))
        .and_then(|seconds| match seconds {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    let heartbeat = seconds
        .map(Duration::from_secs_f64)
        .unwrap_or(DEFAULT_HEARTBEAT)
        .clamp(MIN_HEARTBEAT, MAX_HEARTBEAT);
    Some(Registered {
        session_id,
        heartbeat,
    })
}

/// Maps an HTTP failure onto the loop's reaction.
fn classify(error: &crate::Error) -> CallFailure {
    let (status, code) = match error.raw.as_ref() {
        crate::ErrorKind::HttpError { status, .. } => (Some(*status), None),
        crate::ErrorKind::LabrinthError(error) => {
            (error.status, Some(error.error.as_str()))
        }
        _ => (None, None),
    };
    match (status, code) {
        (_, Some("unknown_session")) | (Some(404), _) => {
            CallFailure::UnknownSession
        }
        (_, Some("profile_not_owned")) | (Some(401 | 403), _) => {
            CallFailure::Rejected
        }
        _ if error.to_string().contains("Not logged in") => {
            CallFailure::Rejected
        }
        _ => CallFailure::Transient,
    }
}

/// What the launcher knows about the launch being reported.
#[derive(Clone, Debug)]
struct LaunchInfo {
    domain_id: String,
    origin: String,
    profile_uuid: String,
    profile_name: String,
    instance_id: String,
    pack_id: Option<String>,
    server_id: Option<String>,
}

struct HttpApi {
    info: LaunchInfo,
}

impl HttpApi {
    fn base(&self) -> String {
        format!(
            "{}{}/game-sessions",
            self.info.origin,
            super::manifest::YAP_API_BASE
        )
    }

    async fn call(
        &self,
        method: Method,
        url: &str,
        body: Option<Value>,
    ) -> Result<bytes::Bytes, CallFailure> {
        let state = State::get().await.map_err(|_| CallFailure::Transient)?;
        let attempt = tokio::time::timeout(
            REQUEST_TIMEOUT,
            super::auth::domain_request(
                &state,
                &self.info.domain_id,
                method.clone(),
                url,
                body,
            ),
        )
        .await;
        match attempt {
            Ok(Ok(bytes)) => {
                tracing::debug!("Game session {method} {url} succeeded");
                Ok(bytes)
            }
            Ok(Err(error)) => {
                let failure = classify(&error);
                tracing::debug!(
                    "Game session {method} {url} failed ({failure:?}): {error}"
                );
                Err(failure)
            }
            Err(_) => {
                tracing::debug!("Game session {method} {url} timed out");
                Err(CallFailure::Transient)
            }
        }
    }
}

impl GameSessionApi for HttpApi {
    async fn register(&self) -> Result<Registered, CallFailure> {
        let body = json!({
            "profileUuid": self.info.profile_uuid,
            "profileName": self.info.profile_name,
            "instanceId": self.info.instance_id,
            "packId": self.info.pack_id,
            "serverId": self.info.server_id,
            "launcherVersion": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
        });
        let bytes = self.call(Method::POST, &self.base(), Some(body)).await?;
        let value: Value =
            serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        parse_registered(&value).ok_or_else(|| {
            tracing::debug!("Game session register returned no sessionId");
            CallFailure::Transient
        })
    }

    async fn heartbeat(&self, session_id: &str) -> Result<(), CallFailure> {
        let url = format!(
            "{}/{}/heartbeat",
            self.base(),
            urlencoding::encode(session_id)
        );
        self.call(Method::POST, &url, None).await.map(|_| ())
    }

    async fn end(&self, session_id: &str) {
        let url =
            format!("{}/{}", self.base(), urlencoding::encode(session_id));
        let _ = self.call(Method::DELETE, &url, None).await;
    }
}

struct ProcessManagerWatch {
    process: Uuid,
}

impl ProcessManagerWatch {
    fn alive_now(&self) -> bool {
        State::get_if_initialized().is_some_and(|state| {
            state.process_manager.get(self.process).is_some()
        })
    }
}

impl ProcessWatch for ProcessManagerWatch {
    async fn wait_while_alive(&self, duration: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + duration;
        loop {
            if !self.alive_now() {
                return false;
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return true;
            }
            tokio::time::sleep(LIVENESS_POLL.min(deadline - now)).await;
        }
    }

    fn is_alive(&self) -> bool {
        self.alive_now()
    }
}

/// The account fields presence reporting needs; no tokens are kept.
#[derive(Clone, Debug)]
struct LaunchAccount {
    api_root: String,
    profile_uuid: String,
    profile_name: String,
}

impl LaunchAccount {
    /// None for Microsoft and offline accounts.
    fn from_credentials(credentials: &Credentials) -> Option<Self> {
        let yggdrasil = credentials.yggdrasil.as_ref()?;
        Some(Self {
            api_root: yggdrasil.api_root.clone(),
            profile_uuid: credentials.offline_profile.id.simple().to_string(),
            profile_name: credentials.offline_profile.name.clone(),
        })
    }
}

/// Resolves the launch against the active domain, or None when the account
/// was issued by another server or the personal domain is active.
async fn launch_info(
    account: LaunchAccount,
    instance_id: &str,
) -> crate::Result<Option<LaunchInfo>> {
    let state = State::get().await?;
    let active = super::registry::active_domain_id(&state.pool).await?;
    if active == super::registry::PERSONAL_DOMAIN_ID {
        return Ok(None);
    }
    let Some(matched) =
        super::skins::domain_for_yggdrasil_root(&account.api_root).await?
    else {
        return Ok(None);
    };
    if matched.domain_id != active {
        return Ok(None);
    }
    let origin = super::registry::domain_origin(&active).await?;
    let pack = match crate::api::instance::get_full_path(instance_id).await {
        Ok(dir) => super::mip::state::load(&dir).await.ok().flatten(),
        Err(_) => None,
    };
    Ok(Some(LaunchInfo {
        domain_id: active,
        origin,
        profile_uuid: account.profile_uuid,
        profile_name: account.profile_name,
        instance_id: instance_id.to_string(),
        server_id: pack
            .as_ref()
            .and_then(|pack| pack.binding.as_ref())
            .map(|binding| binding.server_id.clone()),
        pack_id: pack.map(|pack| pack.pack_id),
    }))
}

/// Starts presence reporting for a freshly spawned game process. Returns
/// immediately; the work runs in the background for the life of the process.
pub fn track_launch(
    process: Uuid,
    instance_id: &str,
    credentials: &Credentials,
) {
    let Some(account) = LaunchAccount::from_credentials(credentials) else {
        tracing::debug!("Game session not reported: not a Yggdrasil account");
        return;
    };
    let instance_id = instance_id.to_string();
    tokio::spawn(async move {
        let info = match launch_info(account, &instance_id).await {
            Ok(Some(info)) => info,
            Ok(None) => {
                tracing::debug!(
                    "Game session not reported: account is not from the active domain"
                );
                return;
            }
            Err(error) => {
                tracing::debug!("Game session not reported: {error}");
                return;
            }
        };
        let api = HttpApi { info };
        let watch = ProcessManagerWatch { process };
        let end = run_session_loop(&api, &watch).await;
        tracing::debug!(
            "Game session loop for process {process} finished: {end:?}"
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct FakeApi {
        registers: Mutex<VecDeque<Result<Registered, CallFailure>>>,
        heartbeats: Mutex<VecDeque<Result<(), CallFailure>>>,
        log: Mutex<Vec<String>>,
    }

    impl FakeApi {
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl GameSessionApi for FakeApi {
        async fn register(&self) -> Result<Registered, CallFailure> {
            self.log.lock().unwrap().push("register".into());
            self.registers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Err(CallFailure::Transient))
        }
        async fn heartbeat(&self, id: &str) -> Result<(), CallFailure> {
            self.log.lock().unwrap().push(format!("heartbeat {id}"));
            self.heartbeats
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(()))
        }
        async fn end(&self, id: &str) {
            self.log.lock().unwrap().push(format!("end {id}"));
        }
    }

    /// Alive for `waits` waits, recording each requested interval.
    struct FakeWatch {
        waits_left: AtomicUsize,
        intervals: Mutex<Vec<Duration>>,
    }

    impl FakeWatch {
        fn alive_for(waits: usize) -> Self {
            Self {
                waits_left: AtomicUsize::new(waits),
                intervals: Mutex::new(Vec::new()),
            }
        }
    }

    impl ProcessWatch for FakeWatch {
        async fn wait_while_alive(&self, duration: Duration) -> bool {
            self.intervals.lock().unwrap().push(duration);
            let left = self.waits_left.load(Ordering::SeqCst);
            if left == 0 {
                return false;
            }
            self.waits_left.store(left - 1, Ordering::SeqCst);
            left > 1
        }
        fn is_alive(&self) -> bool {
            self.waits_left.load(Ordering::SeqCst) > 0
        }
    }

    fn registered(id: &str, secs: u64) -> Result<Registered, CallFailure> {
        Ok(Registered {
            session_id: id.into(),
            heartbeat: Duration::from_secs(secs),
        })
    }

    #[tokio::test]
    async fn registers_heartbeats_on_schedule_and_ends_on_exit() {
        let api = FakeApi::default();
        api.registers
            .lock()
            .unwrap()
            .push_back(registered("s1", 30));
        let watch = FakeWatch::alive_for(3);
        let end = run_session_loop(&api, &watch).await;
        assert_eq!(
            end,
            LoopEnd::ProcessExited {
                ended: Some("s1".into())
            }
        );
        assert_eq!(
            api.log(),
            vec!["register", "heartbeat s1", "heartbeat s1", "end s1"]
        );
        assert!(
            watch
                .intervals
                .lock()
                .unwrap()
                .iter()
                .all(|interval| *interval == Duration::from_secs(30))
        );
    }

    #[tokio::test]
    async fn unknown_session_registers_again_and_keeps_the_new_id() {
        let api = FakeApi::default();
        api.registers
            .lock()
            .unwrap()
            .extend([registered("s1", 60), registered("s2", 60)]);
        api.heartbeats
            .lock()
            .unwrap()
            .push_back(Err(CallFailure::UnknownSession));
        let watch = FakeWatch::alive_for(3);
        let end = run_session_loop(&api, &watch).await;
        assert_eq!(
            end,
            LoopEnd::ProcessExited {
                ended: Some("s2".into())
            }
        );
        assert_eq!(
            api.log(),
            vec![
                "register",
                "heartbeat s1",
                "register",
                "heartbeat s2",
                "end s2"
            ]
        );
    }

    #[tokio::test]
    async fn transient_failures_keep_the_schedule() {
        let api = FakeApi::default();
        api.registers
            .lock()
            .unwrap()
            .extend([Err(CallFailure::Transient), registered("s1", 60)]);
        api.heartbeats
            .lock()
            .unwrap()
            .push_back(Err(CallFailure::Transient));
        let watch = FakeWatch::alive_for(4);
        let end = run_session_loop(&api, &watch).await;
        assert_eq!(
            end,
            LoopEnd::ProcessExited {
                ended: Some("s1".into())
            }
        );
        assert_eq!(
            api.log(),
            vec![
                "register",
                "register",
                "heartbeat s1",
                "heartbeat s1",
                "end s1"
            ]
        );
    }

    #[tokio::test]
    async fn rejected_profile_stops_without_further_calls() {
        let api = FakeApi::default();
        api.registers
            .lock()
            .unwrap()
            .push_back(Err(CallFailure::Rejected));
        let watch = FakeWatch::alive_for(5);
        assert_eq!(run_session_loop(&api, &watch).await, LoopEnd::Rejected);
        assert_eq!(api.log(), vec!["register"]);
    }

    #[tokio::test]
    async fn process_already_gone_sends_nothing() {
        let api = FakeApi::default();
        let watch = FakeWatch::alive_for(0);
        assert_eq!(
            run_session_loop(&api, &watch).await,
            LoopEnd::ProcessExited { ended: None }
        );
        assert!(api.log().is_empty());
    }

    #[test]
    fn parses_registration_tolerantly() {
        assert_eq!(
            parse_registered(
                &json!({"sessionId": "abc", "heartbeatSeconds": 60, "ttlSeconds": 180})
            ),
            Some(Registered {
                session_id: "abc".into(),
                heartbeat: Duration::from_secs(60)
            })
        );
        assert_eq!(
            parse_registered(
                &json!({"data": {"session_id": " x ", "heartbeat_seconds": "2"}})
            ),
            Some(Registered {
                session_id: "x".into(),
                heartbeat: MIN_HEARTBEAT
            })
        );
        assert_eq!(
            parse_registered(&json!({"sessionId": "y"})).map(|r| r.heartbeat),
            Some(DEFAULT_HEARTBEAT)
        );
        assert_eq!(parse_registered(&json!({"sessionId": ""})), None);
        assert_eq!(
            parse_registered(&json!({"sessionId": "z".repeat(65)})),
            None
        );
        assert_eq!(parse_registered(&Value::Null), None);
    }

    #[test]
    fn classifies_http_failures() {
        let http = |status| -> crate::Error {
            crate::ErrorKind::HttpError {
                status,
                method: "POST".into(),
                url: "u".into(),
            }
            .into()
        };
        assert_eq!(classify(&http(404)), CallFailure::UnknownSession);
        assert_eq!(classify(&http(401)), CallFailure::Rejected);
        assert_eq!(classify(&http(403)), CallFailure::Rejected);
        assert_eq!(classify(&http(502)), CallFailure::Transient);
    }
}
