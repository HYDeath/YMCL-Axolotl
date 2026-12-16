//! YAP real-time event channel (YAP §6.10, `push` capability): a long-lived
//! SSE connection to the active domain. Events carry only locating metadata;
//! the frontend reacts by pulling (manifest refresh, data reload). The
//! channel is best-effort — the launcher falls back to polling on failure.

use std::time::Duration;

use futures::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::manifest::YAP_API_BASE;
use crate::State;

const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(45);
const INITIAL_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(120);
/// A stream that stayed open this long was a real subscription, not a
/// server that answers 200 and hangs up straight away.
const HEALTHY_STREAM: Duration = Duration::from_secs(30);

/// Outcome of one finished SSE connection, used to pace the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StreamOutcome {
    received_events: bool,
    lasted: Duration,
}

impl StreamOutcome {
    /// True when the connection actually carried a subscription. Only then
    /// may events have been missed while it was down, and only then is a
    /// quick reconnect worth it.
    fn was_healthy(self) -> bool {
        self.received_events || self.lasted >= HEALTHY_STREAM
    }
}

/// Backoff before reconnecting after `outcome`. Servers without a working
/// event stream (an empty 200 that closes at once) back off exponentially
/// instead of being re-polled every couple of seconds.
fn next_backoff(current: Duration, outcome: StreamOutcome) -> Duration {
    if outcome.was_healthy() {
        INITIAL_BACKOFF
    } else {
        (current * 2).min(MAX_BACKOFF)
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct YmclEvent {
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub event_type: String,
    pub payload: serde_json::Value,
}

struct SseEvent {
    id: Option<String>,
    event_type: String,
    data: String,
}

fn parse_sse_block(block: &str) -> Option<SseEvent> {
    let mut id = None;
    let mut event_type = String::new();
    let mut data = Vec::new();
    for line in block.lines() {
        if let Some(rest) = line.strip_prefix("id:") {
            id = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("event:") {
            event_type = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data:") {
            data.push(rest.trim_start().to_string());
        }
    }
    if data.is_empty() {
        return None;
    }
    Some(SseEvent {
        id,
        event_type,
        data: data.join("\n"),
    })
}

fn events_url(origin: &str, last_event_id: Option<&str>) -> String {
    let mut url = format!("{origin}{YAP_API_BASE}/events");
    if let Some(last) = last_event_id {
        url.push_str("?lastEventId=");
        url.push_str(&urlencoding::encode(last));
    }
    url
}

/// Task loop: connects to the active domain's event stream, forwards each
/// event as a `ymcl://event` Tauri event, reconnects with backoff and
/// `Last-Event-ID` resume while the domain stays active. Exits when the
/// personal domain becomes active or the app shuts down.
pub async fn run_event_loop(app: AppHandle) {
    let mut last_event_id: Option<String> = None;
    let mut backoff = INITIAL_BACKOFF;
    let mut previous_healthy = false;

    loop {
        let Some((origin, token)) = current_session(&app).await else {
            // Personal domain active (or state unavailable): idle quietly
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        };

        let client = match reqwest::Client::builder().build() {
            Ok(client) => client,
            Err(_) => {
                tokio::time::sleep(backoff).await;
                continue;
            }
        };

        let request = client
            .get(events_url(&origin, last_event_id.as_deref()))
            .header("Authorization", &token)
            .header("Accept", "text/event-stream")
            .timeout(HEARTBEAT_TIMEOUT);

        let response = match request.send().await {
            Ok(response) if response.status().is_success() => response,
            _ => {
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };
        // 只有上一条连接真的订阅成功过，断线期间才可能漏事件，才需要让前端
        // 重拉 manifest；空响应立即关闭的服务端不能每次重连都触发整页刷新。
        if previous_healthy {
            app.emit(
                "ymcl://event",
                &YmclEvent {
                    id: None,
                    event_type: "manifest.updated".to_string(),
                    payload: serde_json::json!({ "reason": "stream.reconnected" }),
                },
            )
            .ok();
        }

        let connected_at = std::time::Instant::now();
        let mut received_events = false;
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        loop {
            match tokio::time::timeout(HEARTBEAT_TIMEOUT, stream.next()).await {
                Ok(Some(Ok(chunk))) => {
                    buffer.push_str(&String::from_utf8_lossy(&chunk));
                    while let Some(boundary) = buffer.find("\n\n") {
                        let block = buffer[..boundary].to_string();
                        buffer.drain(..boundary + 2);
                        if let Some(event) = parse_sse_block(&block) {
                            received_events = true;
                            if let Some(id) = event.id.clone() {
                                last_event_id = Some(id);
                            }
                            let payload =
                                serde_json::from_str::<serde_json::Value>(
                                    &event.data,
                                )
                                .unwrap_or(serde_json::Value::Null);
                            let forwarded = YmclEvent {
                                id: last_event_id.clone(),
                                event_type: if event.event_type.is_empty() {
                                    "message".to_string()
                                } else {
                                    event.event_type
                                },
                                payload,
                            };
                            app.emit("ymcl://event", &forwarded).ok();
                        }
                    }
                }
                // heartbeat timeout, stream end, or transport error → reconnect
                _ => break,
            }
        }

        let outcome = StreamOutcome {
            received_events,
            lasted: connected_at.elapsed(),
        };
        previous_healthy = outcome.was_healthy();
        backoff = next_backoff(backoff, outcome);
        tokio::time::sleep(backoff).await;
    }
}

async fn current_session(app: &AppHandle) -> Option<(String, String)> {
    let _ = app;
    let state = State::get_if_initialized()?;
    let active = super::registry::active_domain_id(&state.pool).await.ok()?;
    if active == super::registry::PERSONAL_DOMAIN_ID {
        return None;
    }
    let origin = super::registry::domain_origin(&active).await.ok()?;
    // ensure_session renews an expired token before each (re)connect, so a
    // long-lived SSE loop never reconnects with a stale token.
    let session = super::auth::ensure_session(&active).await.ok()??;
    Some((origin, session.access_token))
}

/// Spawns the event loop once at app startup; the loop self-manages its
/// lifecycle based on the active domain.
pub fn start_event_loop(handle: AppHandle) {
    // Called from the synchronous `.setup()` hook on the main thread, where
    // no Tokio runtime context exists — route through Tauri's managed runtime.
    tauri::async_runtime::spawn(async move {
        run_event_loop(handle).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(received_events: bool, secs: u64) -> StreamOutcome {
        StreamOutcome {
            received_events,
            lasted: Duration::from_secs(secs),
        }
    }

    #[test]
    fn empty_stream_that_closes_at_once_backs_off_exponentially() {
        let mut backoff = INITIAL_BACKOFF;
        let mut waits = Vec::new();
        for _ in 0..8 {
            backoff = next_backoff(backoff, outcome(false, 0));
            waits.push(backoff.as_secs());
        }
        assert_eq!(waits, vec![4, 8, 16, 32, 64, 120, 120, 120]);
        assert!(!outcome(false, 0).was_healthy());
    }

    #[test]
    fn working_stream_reconnects_quickly() {
        assert_eq!(
            next_backoff(Duration::from_secs(64), outcome(true, 1)),
            INITIAL_BACKOFF
        );
        assert_eq!(
            next_backoff(Duration::from_secs(64), outcome(false, 45)),
            INITIAL_BACKOFF
        );
        assert!(outcome(false, 30).was_healthy());
    }

    #[test]
    fn parses_sse_block() {
        let event = parse_sse_block("id: 7\nevent: pack.published\ndata: {}")
            .expect("block with data");
        assert_eq!(event.id.as_deref(), Some("7"));
        assert_eq!(event.event_type, "pack.published");
        assert!(parse_sse_block(": keep-alive").is_none());
    }
}
