//! A minimal OAuth 2.0 authorization code grant flow redirection/reply loopback URI HTTP
//! server implementation, compliant with [RFC 6749]'s authorization code grant flow and
//! [RFC 8252]'s best current practices for OAuth 2.0 in native apps.
//!
//! This server is needed for the step 4 of the OAuth authentication dance represented in
//! figure 1 of [RFC 8252].
//!
//! Further reading: https://www.oauth.com/oauth2-servers/oauth-native-apps/redirect-urls-for-native-apps/
//!
//! [RFC 6749]: https://datatracker.ietf.org/doc/html/rfc6749
//! [RFC 8252]: https://datatracker.ietf.org/doc/html/rfc8252

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{LazyLock, Mutex},
    time::Duration,
};

use hyper::body::Incoming;
use hyper_util::rt::{TokioIo, TokioTimer};
use theseus::ErrorKind;
use theseus::prelude::tcp_listen_any_loopback;
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;

static SERVER_SHUTDOWN: LazyLock<broadcast::Sender<()>> =
    LazyLock::new(|| broadcast::channel(1024).0);

/// Starts a temporary HTTP server to receive OAuth 2.0 authorization code grant flow redirects
/// on a loopback interface with an ephemeral port. The caller can know the bound socket address
/// by listening on the counterpart channel for `listen_socket_tx`.
///
/// If the server is stopped before receiving an authorization code, `Ok(None)` is returned.
pub async fn listen(
    listen_socket_tx: oneshot::Sender<Result<SocketAddr, theseus::Error>>,
) -> Result<Option<AuthorizationCodeReply>, theseus::Error> {
    let listener = tcp_listen_any_loopback().await;
    listen_with_listener(listener, listen_socket_tx).await
}

/// Starts a temporary HTTP server on a fixed port, listening on both IPv4 and IPv6 loopback.
///
/// `localhost` may resolve to either `127.0.0.1` or `::1` depending on the browser and OS
/// resolver order. A service registered as `http://localhost:<port>/...` therefore has to
/// accept both families, otherwise the redirect silently fails on whichever family the
/// browser picked (typically `::1` on Windows).
///
/// Replies whose `state` differs from `expected_state` are refused, so a browser page left
/// over from an earlier sign-in cannot end this one. Cancelling `cancel` yields `Ok(None)`.
async fn listen_fixed_loopback(
    port: u16,
    expected_state: String,
    cancel: CancellationToken,
    listen_socket_tx: oneshot::Sender<Result<SocketAddr, theseus::Error>>,
) -> Result<Option<AuthorizationCodeReply>, theseus::Error> {
    let mut listeners = Vec::new();
    let mut first_error = None;
    let mut bound_address = None;

    for address in [
        SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
    ] {
        match tokio::net::TcpListener::bind(address).await {
            Ok(listener) => {
                if bound_address.is_none() {
                    bound_address = Some(address);
                }
                listeners.push(listener);
            }
            Err(e) => {
                // A missing IPv6 stack is expected on some systems; only fail when
                // nothing at all could be bound.
                first_error.get_or_insert(e);
            }
        }
    }

    if listeners.is_empty() {
        let error_msg = format!(
            "Failed to bind auth code reply socket: {}",
            first_error.map(|e| e.to_string()).unwrap_or_else(|| {
                "no loopback interface available".to_string()
            })
        );
        listen_socket_tx
            .send(Err(ErrorKind::OtherError(error_msg.clone()).into()))
            .ok();
        return Err(ErrorKind::OtherError(error_msg).into());
    }

    listen_with_listeners(
        listeners,
        bound_address,
        Some(expected_state),
        cancel,
        listen_socket_tx,
    )
    .await
}

/// Waits on a fixed loopback port for the reply to one browser sign-in.
///
/// `open_browser` runs once the port is bound. Returns `Ok(None)` when `cancel` fires first.
/// The port is free again by the time this returns, whatever the outcome.
pub async fn wait_for_fixed_loopback_reply(
    port: u16,
    expected_state: String,
    timeout: Duration,
    cancel: &CancellationToken,
    open_browser: impl FnOnce() -> Result<(), theseus::Error>,
) -> Result<Option<AuthorizationCodeReply>, theseus::Error> {
    let stop = cancel.child_token();
    let (listen_socket_tx, listen_socket) = oneshot::channel();
    let mut listener = tokio::spawn(listen_fixed_loopback(
        port,
        expected_state,
        stop.clone(),
        listen_socket_tx,
    ));

    listen_socket.await.map_err(|_| {
        ErrorKind::OtherError(
            "Browser sign-in listener stopped before it was ready".into(),
        )
    })??;

    if let Err(error) = open_browser() {
        stop.cancel();
        listener.await.ok();
        return Err(error);
    }

    match tokio::time::timeout(timeout, &mut listener).await {
        Ok(reply) => reply.map_err(|error| {
            ErrorKind::OtherError(format!(
                "Browser sign-in listener stopped unexpectedly: {error}"
            ))
        })?,
        Err(_) => {
            stop.cancel();
            listener.await.ok();
            Err(ErrorKind::OtherError("Browser sign-in timed out".into())
                .into())
        }
    }
}

async fn listen_with_listener(
    listener: Result<tokio::net::TcpListener, std::io::Error>,
    listen_socket_tx: oneshot::Sender<Result<SocketAddr, theseus::Error>>,
) -> Result<Option<AuthorizationCodeReply>, theseus::Error> {
    match listener {
        Ok(listener) => {
            let bound_address = listener.local_addr().ok();
            listen_with_listeners(
                vec![listener],
                bound_address,
                None,
                CancellationToken::new(),
                listen_socket_tx,
            )
            .await
        }
        Err(e) => {
            let error_msg =
                format!("Failed to bind auth code reply socket: {e}");

            listen_socket_tx
                .send(Err(ErrorKind::OtherError(error_msg.clone()).into()))
                .ok();

            Err(ErrorKind::OtherError(error_msg).into())
        }
    }
}

/// Serves the reply loop over every bound listener until a code arrives or listening stops.
///
/// Accept loops run as abortable tasks so that closing this function releases the callback
/// port; a leaked accept task would keep the registered port bound and break the next login.
async fn listen_with_listeners(
    listeners: Vec<tokio::net::TcpListener>,
    bound_address: Option<SocketAddr>,
    expected_state: Option<String>,
    cancel: CancellationToken,
    listen_socket_tx: oneshot::Sender<Result<SocketAddr, theseus::Error>>,
) -> Result<Option<AuthorizationCodeReply>, theseus::Error> {
    let bound_address = match bound_address {
        Some(address) => address,
        None => {
            let error_msg =
                "Failed to get auth code reply socket address".to_string();
            listen_socket_tx
                .send(Err(ErrorKind::OtherError(error_msg.clone()).into()))
                .ok();
            return Err(ErrorKind::OtherError(error_msg).into());
        }
    };
    listen_socket_tx.send(Ok(bound_address)).ok();

    let mut auth_code = Mutex::new(None);
    let mut shutdown_notification = SERVER_SHUTDOWN.subscribe();
    let (socket_tx, mut socket_rx) = tokio::sync::mpsc::channel(16);
    let mut accept_tasks = tokio::task::JoinSet::new();

    for listener in listeners {
        let socket_tx = socket_tx.clone();
        let mut task_shutdown = SERVER_SHUTDOWN.subscribe();
        accept_tasks.spawn(async move {
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = task_shutdown.recv() => break,
                    accepted = listener.accept() => accepted,
                };
                match accepted {
                    Ok((socket, _)) => {
                        if socket_tx.send(socket).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to accept auth code reply: {e}");
                    }
                }
            }
        });
    }
    drop(socket_tx);

    // A malformed browser request should be reported as a failed request, not
    // poison the shared slot and panic the launcher on the next sign-in.
    while auth_code
        .get_mut()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_none()
    {
        let client_socket = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            _ = shutdown_notification.recv() => {
                break;
            }
            received = socket_rx.recv() => {
                match received {
                    Some(socket) => socket,
                    None => break,
                }
            }
        };

        let connection = hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .header_read_timeout(Duration::from_secs(5))
            .timer(TokioTimer::new())
            .auto_date_header(false)
            .serve_connection(
                TokioIo::new(client_socket),
                hyper::service::service_fn(|req| {
                    handle_reply(req, &auth_code, expected_state.as_deref())
                }),
            );
        let served = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            served = connection => served,
        };
        if let Err(e) = served {
            tracing::warn!("Failed to handle auth code reply: {e}");
        }
    }

    accept_tasks.shutdown().await;

    Ok(auth_code
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// Stops any active OAuth 2.0 authorization code grant flow reply listening HTTP servers.
pub fn stop_listeners() {
    SERVER_SHUTDOWN.send(()).ok();
}

pub struct AuthorizationCodeReply {
    pub code: String,
    pub state: Option<String>,
}

struct ReplyPageCopy {
    language: &'static str,
    success_title: &'static str,
    success_message: &'static str,
    error_title: &'static str,
    error_message: &'static str,
}

fn reply_page_copy(
    accept_language: Option<&hyper::header::HeaderValue>,
) -> ReplyPageCopy {
    let is_chinese = accept_language
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|language| language.trim_start().starts_with("zh"))
        });

    if is_chinese {
        ReplyPageCopy {
            language: "zh-CN",
            success_title: "登录成功",
            success_message: "你已成功登录！现在可以关闭此页面。",
            error_title: "发生错误",
            error_message: "未找到授权代码。请重新尝试登录。",
        }
    } else {
        ReplyPageCopy {
            language: "en",
            success_title: "Success",
            success_message: "You have successfully signed in! You can close this page now.",
            error_title: "Error",
            error_message: "Authorization code not found. Please try signing in again.",
        }
    }
}

fn render_reply_page(language: &str, title: &str, message: &str) -> String {
    include_str!("auth_code_reply/page.html")
        .replace("lang=en", &format!("lang={language}"))
        .replace("{{title}}", title)
        .replace("{{message}}", message)
}

async fn handle_reply(
    req: hyper::Request<Incoming>,
    auth_code_out: &Mutex<Option<AuthorizationCodeReply>>,
    expected_state: Option<&str>,
) -> Result<hyper::Response<String>, hyper::http::Error> {
    if req.method() != hyper::Method::GET {
        return hyper::Response::builder()
            .status(hyper::StatusCode::METHOD_NOT_ALLOWED)
            .header("Allow", "GET")
            .body("".into());
    }

    let copy =
        reply_page_copy(req.headers().get(hyper::header::ACCEPT_LANGUAGE));

    // The authorization code is guaranteed to be sent as a "code" query parameter
    // in the request URI query string as per RFC 6749 § 4.1.2
    let auth_code = req.uri().query().and_then(|query_string| {
        let params: std::collections::HashMap<_, _> =
            url::form_urlencoded::parse(query_string.as_bytes()).collect();
        Some(AuthorizationCodeReply {
            code: params.get("code")?.to_string(),
            state: params.get("state").map(ToString::to_string),
        })
    });
    let auth_code = auth_code.filter(|reply| {
        expected_state.is_none() || reply.state.as_deref() == expected_state
    });

    let response = if let Some(auth_code) = auth_code {
        let mut auth_code_slot = auth_code_out
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *auth_code_slot = Some(auth_code);

        hyper::Response::builder()
            .status(hyper::StatusCode::OK)
            .header("Content-Type", "text/html;charset=utf-8")
            .body(render_reply_page(
                copy.language,
                copy.success_title,
                copy.success_message,
            ))
    } else {
        hyper::Response::builder()
            .status(hyper::StatusCode::BAD_REQUEST)
            .header("Content-Type", "text/html;charset=utf-8")
            .body(render_reply_page(
                copy.language,
                copy.error_title,
                copy.error_message,
            ))
    }?;

    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::oauth_utils::login_attempts::LoginAttempts;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const LONG: Duration = Duration::from_secs(60);

    async fn free_port() -> u16 {
        tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    async fn assert_port_is_free(port: u16) {
        tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .expect("the IPv4 callback port should be released");
        if let Err(error) =
            tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await
        {
            assert_ne!(error.kind(), std::io::ErrorKind::AddrInUse);
        }
    }

    async fn request(port: u16, query: &str) -> String {
        let mut socket =
            tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .unwrap();
        socket
            .write_all(
                format!("GET /?{query} HTTP/1.1\r\nHost: localhost\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).await.unwrap();
        response
    }

    #[tokio::test]
    async fn cancelling_returns_nothing_and_frees_the_port() {
        let port = free_port().await;
        let cancel = CancellationToken::new();
        let reply = wait_for_fixed_loopback_reply(
            port,
            "state".into(),
            LONG,
            &cancel,
            || {
                cancel.cancel();
                Ok(())
            },
        )
        .await
        .unwrap();

        assert!(reply.is_none());
        assert_port_is_free(port).await;
    }

    #[tokio::test]
    async fn cancelling_does_not_wait_for_an_idle_browser_connection() {
        let port = free_port().await;
        let cancel = CancellationToken::new();
        let (ready_tx, ready) = oneshot::channel();
        let (reply, _socket) = tokio::time::timeout(
            Duration::from_secs(2),
            futures::future::join(
                wait_for_fixed_loopback_reply(
                    port,
                    "state".into(),
                    LONG,
                    &cancel,
                    || {
                        ready_tx.send(()).ok();
                        Ok(())
                    },
                ),
                async {
                    ready.await.unwrap();
                    let socket = tokio::net::TcpStream::connect((
                        Ipv4Addr::LOCALHOST,
                        port,
                    ))
                    .await
                    .unwrap();
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    cancel.cancel();
                    socket
                },
            ),
        )
        .await
        .expect("cancelling should not wait for the header timeout");

        assert!(reply.unwrap().is_none());
        assert_port_is_free(port).await;
    }

    #[tokio::test]
    async fn repeated_reopening_never_finds_the_port_in_use() {
        let port = free_port().await;
        let attempts = LoginAttempts::new();

        let wait = async || {
            let attempt = attempts.begin().await;
            wait_for_fixed_loopback_reply(
                port,
                "state".into(),
                LONG,
                attempt.cancellation(),
                || Ok(()),
            )
            .await
        };
        let replies = futures::future::join(
            futures::future::join_all((0..20).map(|_| wait())),
            async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                assert!(attempts.cancel().await);
            },
        )
        .await
        .0;

        for reply in replies {
            assert!(reply.unwrap().is_none());
        }
        assert_port_is_free(port).await;
    }

    #[tokio::test]
    async fn a_reply_from_an_earlier_sign_in_is_refused() {
        let port = free_port().await;
        let cancel = CancellationToken::new();
        let (ready_tx, ready) = oneshot::channel();
        let (reply, ()) = tokio::join!(
            wait_for_fixed_loopback_reply(
                port,
                "current".into(),
                LONG,
                &cancel,
                || {
                    ready_tx.send(()).ok();
                    Ok(())
                },
            ),
            async {
                ready.await.unwrap();
                let stale = request(port, "code=old&state=earlier").await;
                assert!(stale.starts_with("HTTP/1.1 400"));
                let current = request(port, "code=new&state=current").await;
                assert!(current.starts_with("HTTP/1.1 200"));
            }
        );

        assert_eq!(reply.unwrap().unwrap().code, "new");
        assert_port_is_free(port).await;
    }

    #[tokio::test]
    async fn timing_out_or_failing_to_open_frees_the_port() {
        let port = free_port().await;
        let cancel = CancellationToken::new();

        let timed_out = wait_for_fixed_loopback_reply(
            port,
            "state".into(),
            Duration::from_millis(20),
            &cancel,
            || Ok(()),
        )
        .await;
        assert!(timed_out.is_err());
        assert_port_is_free(port).await;

        let not_opened = wait_for_fixed_loopback_reply(
            port,
            "state".into(),
            LONG,
            &cancel,
            || Err(ErrorKind::OtherError("no browser".into()).into()),
        )
        .await;
        assert!(not_opened.is_err());
        assert_port_is_free(port).await;
    }
}
