//! Multi-line (多线路) failover for domain servers.
//!
//! A server may publish several connect lines in failover order. Before a
//! launch the lines are probed with a Minecraft status ping and the first one
//! that answers, in priority order, is used. Lines the adapter reports as
//! `down` are only tried after every other line failed. The last line that
//! worked is remembered per server for the rest of the session.

use super::mip::update::{MipServerBinding, MipServerEndpoint};
use crate::api::server_address::{
    parse_server_address, resolve_server_address,
};
use crate::util::server_ping;
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How long one line may take to answer a status ping.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(2500);
/// How many lines are probed at the same time.
pub const PROBE_PARALLELISM: usize = 3;

/// One joinable line of a server, as shown in the line selector.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ServerLine {
    pub id: String,
    pub name: Option<String>,
    pub address: String,
    /// `up`, `down` or `unknown`, from the adapter's own ping.
    pub health: String,
    /// Round trip the adapter measured, in milliseconds.
    pub reported_ping: Option<i64>,
}

impl ServerLine {
    fn is_down(&self) -> bool {
        self.health == "down"
    }
}

/// The line to launch against.
#[derive(Serialize, Clone, Debug)]
pub struct LineChoice {
    pub line: ServerLine,
    /// Round trip measured by this launcher, when the line was probed.
    pub ping_ms: Option<u64>,
    /// `false` when the player picked this line by hand.
    pub automatic: bool,
    /// `false` when there was nothing to choose between, so no probe ran.
    pub probed: bool,
    pub lines: Vec<ServerLine>,
}

/// Answers whether a line is reachable, with its round trip in milliseconds.
pub trait LineProber: Sync {
    fn probe(&self, address: &str) -> impl Future<Output = Option<u64>> + Send;
}

/// Probes with a real Minecraft status ping.
pub struct StatusPingProber {
    pub timeout: Duration,
}

impl Default for StatusPingProber {
    fn default() -> Self {
        Self {
            timeout: PROBE_TIMEOUT,
        }
    }
}

impl LineProber for StatusPingProber {
    async fn probe(&self, address: &str) -> Option<u64> {
        let started = Instant::now();
        let ping = async {
            let (host, port) = parse_server_address(address)?;
            let (resolved_host, resolved_port) =
                resolve_server_address(host, port).await?;
            server_ping::get_server_status(
                &(resolved_host.as_str(), resolved_port),
                (host, port),
                None,
            )
            .await
        };
        match tokio::time::timeout(self.timeout, ping).await {
            Ok(Ok(status)) => Some(
                status
                    .ping
                    .and_then(|ping| u64::try_from(ping).ok())
                    .unwrap_or_else(|| started.elapsed().as_millis() as u64),
            ),
            Ok(Err(error)) => {
                tracing::debug!(%address, %error, "Server line did not answer");
                None
            }
            Err(_) => {
                tracing::debug!(%address, "Server line timed out");
                None
            }
        }
    }
}

fn is_java(endpoint: &MipServerEndpoint) -> bool {
    endpoint
        .edition
        .as_deref()
        .is_none_or(|edition| edition.eq_ignore_ascii_case("java"))
}

/// The server's Java lines in failover order: the adapter's array order,
/// stably re-sorted by `priority` when it is given. Falls back to
/// `mcAddress` as a single line for adapters without endpoints.
pub fn server_lines(server: &MipServerBinding) -> Vec<ServerLine> {
    let mut endpoints: Vec<&MipServerEndpoint> = server
        .endpoints
        .iter()
        .flatten()
        .filter(|endpoint| is_java(endpoint))
        .filter(|endpoint| {
            endpoint
                .address
                .as_deref()
                .is_some_and(|address| !address.trim().is_empty())
        })
        .collect();
    endpoints.sort_by_key(|endpoint| endpoint.priority.unwrap_or(i64::MAX));
    let mut lines: Vec<ServerLine> = Vec::new();
    for endpoint in endpoints {
        let address = endpoint.address.as_deref().unwrap_or_default().trim();
        if lines.iter().any(|line| line.address == address) {
            continue;
        }
        let id = endpoint
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .unwrap_or(address);
        lines.push(ServerLine {
            id: id.to_string(),
            name: endpoint
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string),
            address: address.to_string(),
            health: endpoint
                .health
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| "unknown".to_string()),
            reported_ping: endpoint.ping,
        });
    }
    if lines.is_empty()
        && let Some(address) = server
            .mc_address
            .as_deref()
            .map(str::trim)
            .filter(|address| !address.is_empty())
    {
        lines.push(ServerLine {
            id: address.to_string(),
            name: None,
            address: address.to_string(),
            health: "unknown".to_string(),
            reported_ping: None,
        });
    }
    lines
}

/// The order to probe in. A manual choice probes only that line (an unknown
/// id falls back to automatic). Automatic tries the remembered good line
/// first unless it is now down, then the other lines in priority order, and
/// the lines reported down last.
pub fn probe_order(
    lines: &[ServerLine],
    manual: Option<&str>,
    last_good: Option<&str>,
) -> (Vec<ServerLine>, bool) {
    if let Some(manual) = manual
        && let Some(line) = lines.iter().find(|line| line.id == manual)
    {
        return (vec![line.clone()], false);
    }
    let (mut order, down): (Vec<ServerLine>, Vec<ServerLine>) =
        lines.iter().cloned().partition(|line| !line.is_down());
    if let Some(last_good) = last_good
        && let Some(index) = order.iter().position(|line| line.id == last_good)
    {
        let remembered = order.remove(index);
        order.insert(0, remembered);
    }
    order.extend(down);
    (order, true)
}

/// Probes `order` in groups of [`PROBE_PARALLELISM`] and returns the first
/// line, in order, that answered.
pub async fn pick_line<P: LineProber>(
    order: &[ServerLine],
    prober: &P,
) -> Option<(ServerLine, u64)> {
    for group in order.chunks(PROBE_PARALLELISM) {
        let answers = futures::future::join_all(
            group.iter().map(|line| prober.probe(&line.address)),
        )
        .await;
        if let Some((line, ping)) = group
            .iter()
            .zip(answers)
            .find_map(|(line, ping)| ping.map(|ping| (line.clone(), ping)))
        {
            return Some((line, ping));
        }
    }
    None
}

static LAST_GOOD: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(Default::default);

fn cache_key(server_id: &str, lines: &[ServerLine]) -> String {
    let addresses: Vec<&str> =
        lines.iter().map(|line| line.address.as_str()).collect();
    format!("{server_id}|{}", addresses.join(","))
}

/// Chooses a line from `lines` with `prober`, remembering automatic picks.
pub async fn choose_line<P: LineProber>(
    server_id: &str,
    lines: Vec<ServerLine>,
    manual: Option<&str>,
    prober: &P,
) -> crate::Result<LineChoice> {
    let Some(only) = lines.first().cloned() else {
        return Err(crate::ErrorKind::InputError(
            "该服务器没有可用的连接地址".to_string(),
        )
        .into());
    };
    if lines.len() == 1 {
        return Ok(LineChoice {
            line: only,
            ping_ms: None,
            automatic: true,
            probed: false,
            lines,
        });
    }
    let key = cache_key(server_id, &lines);
    let remembered = LAST_GOOD
        .lock()
        .ok()
        .and_then(|cache| cache.get(&key).cloned());
    let (order, automatic) = probe_order(&lines, manual, remembered.as_deref());
    match pick_line(&order, prober).await {
        Some((line, ping)) => {
            if automatic && let Ok(mut cache) = LAST_GOOD.lock() {
                cache.insert(key, line.id.clone());
            }
            Ok(LineChoice {
                line,
                ping_ms: Some(ping),
                automatic,
                probed: true,
                lines,
            })
        }
        None => {
            if automatic && let Ok(mut cache) = LAST_GOOD.lock() {
                cache.remove(&key);
            }
            let message = match order.first().filter(|_| !automatic) {
                Some(line) => format!(
                    "所选线路「{}」暂时无法连接，可切换为「自动」后重试",
                    line.name.as_deref().unwrap_or(&line.address)
                ),
                None => "所有线路暂时无法连接，请稍后重试".to_string(),
            };
            Err(crate::ErrorKind::OtherError(message).into())
        }
    }
}

/// The active domain's lines for `server_id`, without probing.
pub async fn lines_for_server(
    server_id: &str,
) -> crate::Result<Vec<ServerLine>> {
    let servers = super::mip::publish::list_servers().await?;
    let server = servers
        .iter()
        .find(|server| server.server_id == server_id)
        .ok_or_else(|| {
            crate::ErrorKind::InputError("未找到该服务器".to_string())
        })?;
    Ok(server_lines(server))
}

/// Picks the line to join `server_id` through on the active domain.
pub async fn select_line(
    server_id: &str,
    manual: Option<&str>,
) -> crate::Result<LineChoice> {
    let lines = lines_for_server(server_id).await?;
    choose_line(server_id, lines, manual, &StatusPingProber::default()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn line(id: &str, health: &str) -> ServerLine {
        ServerLine {
            id: id.to_string(),
            name: Some(id.to_string()),
            address: format!("{id}.test"),
            health: health.to_string(),
            reported_ping: None,
        }
    }

    fn ids(lines: &[ServerLine]) -> Vec<&str> {
        lines.iter().map(|line| line.id.as_str()).collect()
    }

    struct FakeProber(HashMap<String, Option<u64>>);

    impl LineProber for FakeProber {
        async fn probe(&self, address: &str) -> Option<u64> {
            self.0.get(address).copied().flatten()
        }
    }

    fn prober(answers: &[(&str, Option<u64>)]) -> FakeProber {
        FakeProber(
            answers
                .iter()
                .map(|(id, ping)| (format!("{id}.test"), *ping))
                .collect(),
        )
    }

    #[test]
    fn lines_follow_priority_skip_bedrock_and_fall_back_to_mc_address() {
        let endpoint = |id: &str, priority: i64, edition: Option<&str>| {
            MipServerEndpoint {
                id: Some(id.to_string()),
                address: Some(format!("{id}.test:25565")),
                edition: edition.map(str::to_string),
                priority: Some(priority),
                health: Some("UP".to_string()),
                ..Default::default()
            }
        };
        let server: MipServerBinding = serde_json::from_value(
            serde_json::json!({ "serverId": "s", "mcAddress": "legacy.test" }),
        )
        .unwrap();
        assert_eq!(ids(&server_lines(&server)), vec!["legacy.test"]);

        let server = MipServerBinding {
            endpoints: Some(vec![
                endpoint("b", 1, None),
                endpoint("pe", 0, Some("bedrock")),
                endpoint("a", 0, Some("java")),
                MipServerEndpoint {
                    address: Some("a.test:25565".to_string()),
                    ..Default::default()
                },
            ]),
            ..server
        };
        let lines = server_lines(&server);
        assert_eq!(ids(&lines), vec!["a", "b"]);
        assert_eq!(lines[0].health, "up");
    }

    #[test]
    fn adapter_payload_with_string_numbers_parses() {
        let server: MipServerBinding = serde_json::from_value(serde_json::json!({
            "serverId": "s",
            "mcAddress": "a.test",
            "endpoints": [
                { "id": "ct", "name": "电信", "address": "a.test", "edition": "java",
                  "primary": true, "public": true, "priority": 0, "health": "up",
                  "checkedAt": "1797503123456", "ping": "38" },
                { "id": "bk", "name": "备用", "address": "b.test:25566", "edition": "java",
                  "primary": false, "public": false, "priority": "1", "health": "down",
                  "checkedAt": null, "ping": null },
                { "id": "odd", "address": "c.test", "priority": 2,
                  "checkedAt": "", "ping": "n/a" }
            ]
        }))
        .unwrap();
        let endpoints = server.endpoints.as_deref().unwrap();
        assert_eq!(endpoints[0].checked_at, Some(1_797_503_123_456));
        assert_eq!(endpoints[0].ping, Some(38));
        assert_eq!(endpoints[1].priority, Some(1));
        assert_eq!(endpoints[2].checked_at, None);
        assert_eq!(endpoints[2].ping, None);
        let lines = server_lines(&server);
        assert_eq!(ids(&lines), vec!["ct", "bk", "odd"]);
        assert_eq!(lines[0].reported_ping, Some(38));
        assert_eq!(lines[1].health, "down");
    }

    #[test]
    fn down_lines_go_last_and_remembered_line_goes_first() {
        let lines = [line("a", "down"), line("b", "up"), line("c", "unknown")];
        let (order, automatic) = probe_order(&lines, None, None);
        assert!(automatic);
        assert_eq!(ids(&order), vec!["b", "c", "a"]);
        let (order, _) = probe_order(&lines, None, Some("c"));
        assert_eq!(ids(&order), vec!["c", "b", "a"]);
        let (order, _) = probe_order(&lines, None, Some("a"));
        assert_eq!(ids(&order), vec!["b", "c", "a"]);
    }

    #[test]
    fn manual_choice_probes_only_that_line_unless_it_is_gone() {
        let lines = [line("a", "up"), line("b", "down")];
        let (order, automatic) = probe_order(&lines, Some("b"), Some("a"));
        assert!(!automatic);
        assert_eq!(ids(&order), vec!["b"]);
        let (order, automatic) = probe_order(&lines, Some("gone"), None);
        assert!(automatic);
        assert_eq!(ids(&order), vec!["a", "b"]);
    }

    #[tokio::test]
    async fn first_answer_in_priority_order_wins_and_down_lines_are_a_last_resort()
     {
        let lines = vec![
            line("a", "up"),
            line("b", "up"),
            line("c", "up"),
            line("d", "down"),
        ];
        let choice = choose_line(
            "order",
            lines.clone(),
            None,
            &prober(&[("a", None), ("b", Some(80)), ("c", Some(5))]),
        )
        .await
        .unwrap();
        assert_eq!(choice.line.id, "b");
        assert_eq!(choice.ping_ms, Some(80));

        let choice = choose_line(
            "last-resort",
            lines.clone(),
            None,
            &prober(&[("d", Some(40))]),
        )
        .await
        .unwrap();
        assert_eq!(choice.line.id, "d");

        let error = choose_line("none", lines, None, &prober(&[]))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("所有线路暂时无法连接"));
    }

    #[tokio::test]
    async fn remembered_line_is_tried_first_and_manual_failures_name_the_line()
    {
        let lines = vec![line("a", "up"), line("b", "up")];
        let flaky = prober(&[("a", None), ("b", Some(9))]);
        let first = choose_line("sticky", lines.clone(), None, &flaky)
            .await
            .unwrap();
        assert_eq!(first.line.id, "b");
        let both = prober(&[("a", Some(1)), ("b", Some(9))]);
        let again = choose_line("sticky", lines.clone(), None, &both)
            .await
            .unwrap();
        assert_eq!(again.line.id, "b");

        let manual = choose_line("sticky", lines.clone(), Some("a"), &both)
            .await
            .unwrap();
        assert!(!manual.automatic);
        assert_eq!(manual.line.id, "a");
        let error = choose_line("sticky", lines, Some("a"), &flaky)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("所选线路「a」"));
    }

    #[tokio::test]
    async fn a_single_line_is_used_without_probing() {
        let choice = choose_line(
            "single",
            vec![line("only", "down")],
            None,
            &prober(&[]),
        )
        .await
        .unwrap();
        assert_eq!(choice.line.id, "only");
        assert!(!choice.probed);
    }

    async fn read_varint(stream: &mut tokio::net::TcpStream) -> i32 {
        let mut value = 0i32;
        for shift in 0..5 {
            let byte = stream.read_u8().await.unwrap();
            value |= i32::from(byte & 0x7f) << (7 * shift);
            if byte & 0x80 == 0 {
                break;
            }
        }
        value
    }

    fn write_varint(out: &mut Vec<u8>, mut value: u32) {
        loop {
            if value & !0x7f == 0 {
                out.push(value as u8);
                return;
            }
            out.push((value as u8 & 0x7f) | 0x80);
            value >>= 7;
        }
    }

    /// A server that answers the status handshake and ping like Minecraft.
    async fn alive_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let handshake = read_varint(&mut stream).await;
                    let mut skip = vec![0u8; handshake as usize];
                    stream.read_exact(&mut skip).await.unwrap();
                    let request = read_varint(&mut stream).await;
                    let mut skip = vec![0u8; request as usize];
                    stream.read_exact(&mut skip).await.unwrap();
                    let json =
                        br#"{"version":{"name":"1.21.1","protocol":767}}"#;
                    let mut body = vec![0x00];
                    write_varint(&mut body, json.len() as u32);
                    body.extend_from_slice(json);
                    let mut packet = Vec::new();
                    write_varint(&mut packet, body.len() as u32);
                    packet.extend(body);
                    stream.write_all(&packet).await.unwrap();
                    let mut ping = [0u8; 10];
                    if stream.read_exact(&mut ping).await.is_ok() {
                        let _ = stream.write_all(&ping).await;
                    }
                });
            }
        });
        address
    }

    /// A black-holed line: accepts the connection and never answers.
    async fn silent_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                held.push(stream);
            }
        });
        address
    }

    async fn refused_address() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().to_string()
    }

    #[tokio::test]
    async fn status_ping_fails_over_from_dead_lines_to_a_live_one() {
        let prober = StatusPingProber {
            timeout: Duration::from_millis(400),
        };
        let live = alive_server().await;
        let make = |id: &str, address: String| ServerLine {
            id: id.to_string(),
            name: Some(id.to_string()),
            address,
            health: "unknown".to_string(),
            reported_ping: None,
        };
        let lines = vec![
            make("blackholed", silent_server().await),
            make("refused", refused_address().await),
            make("live", live.clone()),
        ];
        let started = Instant::now();
        let choice = choose_line("integration", lines.clone(), None, &prober)
            .await
            .unwrap();
        assert_eq!(choice.line.id, "live");
        assert_eq!(choice.line.address, live);
        assert!(choice.ping_ms.is_some());
        assert!(started.elapsed() < Duration::from_secs(2));

        let dead = vec![lines[0].clone(), lines[1].clone()];
        let error = choose_line("integration-dead", dead, None, &prober)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("所有线路暂时无法连接"));
    }
}
