use crate::api::Result;
use crate::api::oauth_utils::auth_code_reply;
use crate::api::oauth_utils::login_attempts::{LoginAttempt, LoginAttempts};
use crate::lightweight_mode::show_main_window;
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration as StdDuration;
use tauri::plugin::TauriPlugin;
use tauri::{Emitter, Manager, Runtime, UserAttentionType};
use tauri_plugin_opener::OpenerExt;
use theseus::prelude::minecraft_auth::{
    DeviceLoginEvent, DeviceLoginOutcome, MicrosoftLoginRoute,
};
use theseus::prelude::*;
use tokio::sync::mpsc;

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::<R>::new("auth")
        .invoke_handler(tauri::generate_handler![
            check_reachable,
            check_mojang_services,
            set_mojang_auth_use_mirror,
            login,
            cancel_login,
            device_login,
            cancel_device_login,
            begin_yggdrasil_login,
            finish_yggdrasil_login,
            list_yggdrasil_saved_logins,
            get_yggdrasil_password,
            set_yggdrasil_password,
            delete_yggdrasil_password,
            add_offline_user,
            remove_user,
            get_default_user,
            set_default_user,
            get_users,
        ])
        .build()
}

/// Checks if the authentication servers are reachable.
#[tauri::command]
pub async fn check_reachable() -> Result<()> {
    minecraft_auth::check_reachable().await?;
    Ok(())
}

/// Checks all Mojang services that the Fallen proxy mirrors.
#[tauri::command]
pub async fn check_mojang_services()
-> Result<Vec<minecraft_auth::MojangServiceStatus>> {
    Ok(minecraft_auth::check_mojang_services().await)
}

/// Stores whether the launcher should route Mojang service requests through
/// the Fallen proxy.
#[tauri::command]
pub async fn set_mojang_auth_use_mirror(
    use_mirror: bool,
    automatic: bool,
) -> Result<()> {
    Ok(
        minecraft_auth::set_mojang_auth_use_mirror(use_mirror, automatic)
            .await?,
    )
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftLoginTroubleLinks {
    trouble: String,
    browser_login: String,
    device_code: String,
}

enum MinecraftLoginAlternative {
    Browser,
    DeviceCode,
}

/// The port of the redirect URI registered for browser sign-in.
const BROWSER_LOGIN_PORT: u16 = 53682;

static LOGIN_ATTEMPTS: LoginAttempts = LoginAttempts::new();
static DEVICE_LOGIN_ATTEMPTS: LoginAttempts = LoginAttempts::new();

/// A Microsoft sign-in the user has approved but that is not exchanged yet.
struct ApprovedLogin {
    code: String,
    state: String,
    flow: minecraft_auth::MinecraftLoginFlow,
}

enum LoginWindowOutcome {
    Approved(ApprovedLogin),
    Alternative(MinecraftLoginAlternative),
    Closed,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum LoginPhase {
    Browser,
    Finishing,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct LoginPhaseEvent {
    attempt_id: u32,
    phase: LoginPhase,
}

/// Why a sign-in continues with a device code.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum DeviceLoginReason {
    /// The user asked for a code.
    Requested,
    /// Microsoft has just refused the browser sign-in.
    BrowserRejected,
    /// Microsoft refused an earlier browser sign-in of this launcher version.
    BrowserRejectedBefore,
}

#[derive(Clone, Copy, Serialize)]
struct DeviceLoginRequest {
    reason: DeviceLoginReason,
}

fn request_device_login<R: Runtime>(
    app: &tauri::AppHandle<R>,
    reason: DeviceLoginReason,
) -> Result<()> {
    app.emit(
        "minecraft-device-login-requested",
        DeviceLoginRequest { reason },
    )?;
    Ok(())
}

/// Brings the launcher back from behind the browser. Windows ignores a focus
/// request for a minimized window, so the window is restored first.
fn return_to_launcher<R: Runtime>(app: &tauri::AppHandle<R>) {
    if let Err(error) = show_main_window(app) {
        tracing::warn!("Could not bring the launcher to the front: {error}");
    }
}

/// Signs in to a Microsoft account, resolving to `None` when the user closes
/// the window, cancels, or continues with a device code instead.
///
/// `attempt_id` is echoed in `minecraft-login-phase` events so that the
/// frontend can ignore the events of an attempt it has already replaced.
/// `use_browser` is the user asking for the browser, even if Microsoft refused
/// it before.
#[tauri::command]
pub async fn login<R: Runtime>(
    app: tauri::AppHandle<R>,
    trouble_links: MinecraftLoginTroubleLinks,
    attempt_id: u32,
    use_browser: bool,
) -> Result<Option<Credentials>> {
    let attempt = LOGIN_ATTEMPTS.begin().await;
    let emit_phase = |phase| {
        app.emit(
            "minecraft-login-phase",
            LoginPhaseEvent { attempt_id, phase },
        )
    };

    let mut used_browser = false;
    // The embedded Windows sign-in WebView shares the main event loop.
    // Hand off to the system browser before creating any secondary window.
    let route = minecraft_auth::microsoft_login_route(
        cfg!(target_os = "windows"),
        use_browser,
    )
    .await?;
    let outcome = match route {
        MicrosoftLoginRoute::Window => {
            wait_for_login_window(&app, trouble_links, &attempt).await?
        }
        MicrosoftLoginRoute::Browser => {
            LoginWindowOutcome::Alternative(MinecraftLoginAlternative::Browser)
        }
        MicrosoftLoginRoute::DeviceCode => {
            request_device_login(
                &app,
                DeviceLoginReason::BrowserRejectedBefore,
            )?;
            return Ok(None);
        }
    };
    let approved = match outcome {
        LoginWindowOutcome::Approved(approved) => approved,
        LoginWindowOutcome::Alternative(MinecraftLoginAlternative::Browser) => {
            emit_phase(LoginPhase::Browser)?;
            used_browser = true;
            match wait_for_browser_login(&app, &attempt).await? {
                Some(approved) => approved,
                None => return Ok(None),
            }
        }
        LoginWindowOutcome::Alternative(
            MinecraftLoginAlternative::DeviceCode,
        ) => {
            request_device_login(&app, DeviceLoginReason::Requested)?;
            return Ok(None);
        }
        LoginWindowOutcome::Closed => return Ok(None),
    };

    if !attempt.accept() {
        return Ok(None);
    }
    emit_phase(LoginPhase::Finishing)?;

    let result = minecraft_auth::finish_login(
        &approved.code,
        &approved.state,
        approved.flow,
    )
    .await;
    if used_browser {
        return_to_launcher(&app);
    }

    match result {
        Err(error)
            if used_browser && minecraft_auth::needs_device_login(&error) =>
        {
            tracing::warn!(
                "Microsoft rejected the desktop redirect (AADSTS70002); switching to device code"
            );
            minecraft_auth::record_browser_login(false).await;
            request_device_login(&app, DeviceLoginReason::BrowserRejected)?;
            Ok(None)
        }
        Ok(credentials) => {
            if used_browser {
                minecraft_auth::record_browser_login(true).await;
            }
            Ok(Some(credentials))
        }
        Err(error) => Err(error.into()),
    }
}

/// Cancels the Microsoft sign-in that is waiting for the user, whose `login`
/// call then resolves to `None`. The callback port is free once this returns.
/// Returns `false` when there was nothing left to cancel.
#[tauri::command]
pub async fn cancel_login() -> Result<bool> {
    Ok(LOGIN_ATTEMPTS.cancel().await)
}

/// Closes the sign-in window and waits for its label to become available.
async fn close_login_window<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<()> {
    let Some(window) = app.get_webview_window("signin") else {
        return Ok(());
    };
    window.close()?;
    for _ in 0..100 {
        if app.get_webview_window("signin").is_none() {
            break;
        }
        tokio::time::sleep(StdDuration::from_millis(20)).await;
    }
    Ok(())
}

async fn wait_for_login_window<R: Runtime>(
    app: &tauri::AppHandle<R>,
    trouble_links: MinecraftLoginTroubleLinks,
    attempt: &LoginAttempt<'_>,
) -> Result<LoginWindowOutcome> {
    let flow = minecraft_auth::begin_login().await?;

    let start = Utc::now();

    close_login_window(app).await?;

    let (alternative_tx, mut alternative_rx) = mpsc::unbounded_channel();
    let trouble_links =
        serde_json::to_string(&trouble_links).map_err(|error| {
            theseus::ErrorKind::OtherError(format!(
                "Failed to serialize Minecraft sign-in help links: {error}"
            ))
            .as_error()
        })?;
    let help_bar_script = format!(
        r#"
        (() => {{
            const labels = {trouble_links};
            const addHelpBar = () => {{
                if (document.getElementById('axolotl-minecraft-login-help')) return;

                const bar = document.createElement('div');
                bar.id = 'axolotl-minecraft-login-help';
                bar.style.cssText = 'box-sizing:border-box;position:sticky;top:0;z-index:2147483647;display:flex;align-items:center;gap:8px;width:100%;min-height:36px;padding:8px 16px;background:#fff;color:#1f1f1f;border-bottom:1px solid #d1d1d1;font:13px/20px system-ui,sans-serif;';
                const trouble = document.createElement('span');
                trouble.textContent = labels.trouble;
                bar.append(trouble);

                const createLink = (label, destination) => {{
                    const link = document.createElement('a');
                    link.href = destination;
                    link.textContent = label;
                    link.style.cssText = 'color:#0067b8;text-decoration:underline;cursor:pointer;';
                    return link;
                }};

                bar.append(createLink(labels.browserLogin, 'axolotl-auth://browser'));
                const separator = document.createElement('span');
                separator.textContent = '|';
                bar.append(separator);
                bar.append(createLink(labels.deviceCode, 'axolotl-auth://device-code'));
                document.body.prepend(bar);
            }};

            if (document.readyState === 'loading') {{
                document.addEventListener('DOMContentLoaded', addHelpBar, {{ once: true }});
            }} else {{
                addHelpBar();
            }}
        }})();
        "#,
    );
    let window = tauri::WebviewWindowBuilder::new(
        app,
        "signin",
        tauri::WebviewUrl::External(flow.auth_request_uri.parse().map_err(
            |_| {
                theseus::ErrorKind::OtherError(
                    "Error parsing auth redirect URL".to_string(),
                )
                .as_error()
            },
        )?),
    )
    .title("登录璇玑之境")
    .always_on_top(true)
    .center()
    .initialization_script(help_bar_script)
    .on_navigation(move |url| {
        let alternative = match url.host_str() {
            Some("browser") if url.scheme() == "axolotl-auth" => {
                Some(MinecraftLoginAlternative::Browser)
            }
            Some("device-code") if url.scheme() == "axolotl-auth" => {
                Some(MinecraftLoginAlternative::DeviceCode)
            }
            _ => None,
        };

        if let Some(alternative) = alternative {
            let _ = alternative_tx.send(alternative);
            return false;
        }

        true
    })
    .build()?;

    window.request_user_attention(Some(UserAttentionType::Critical))?;

    while (Utc::now() - start) < Duration::minutes(10) {
        tokio::select! {
            _ = attempt.cancellation().cancelled() => break,
            Some(alternative) = alternative_rx.recv() => {
                close_login_window(app).await?;
                return Ok(LoginWindowOutcome::Alternative(alternative));
            }
            _ = tokio::time::sleep(StdDuration::from_millis(50)) => {}
        }

        if window.title().is_err() {
            return Ok(LoginWindowOutcome::Closed);
        }

        // The window can close between the two calls; the next round sees it.
        let Ok(callback_url) = window.url() else {
            continue;
        };
        if callback_url
            .as_str()
            .starts_with("https://login.live.com/oauth20_desktop.srf")
            && let Some((_, code)) =
                callback_url.query_pairs().find(|x| x.0 == "code")
        {
            let state = callback_url
                .query_pairs()
                .find(|x| x.0 == "state")
                .map(|(_, state)| state.into_owned())
                .ok_or_else(|| {
                    theseus::ErrorKind::InputError(
                        "Microsoft sign-in response did not include state"
                            .into(),
                    )
                    .as_error()
                })?;
            close_login_window(app).await?;
            return Ok(LoginWindowOutcome::Approved(ApprovedLogin {
                code: code.into_owned(),
                state,
                flow,
            }));
        }
    }

    close_login_window(app).await?;
    Ok(LoginWindowOutcome::Closed)
}

async fn wait_for_browser_login<R: Runtime>(
    app: &tauri::AppHandle<R>,
    attempt: &LoginAttempt<'_>,
) -> Result<Option<ApprovedLogin>> {
    let flow = minecraft_auth::begin_browser_login().await?;
    let reply = auth_code_reply::wait_for_fixed_loopback_reply(
        BROWSER_LOGIN_PORT,
        flow.state.clone(),
        StdDuration::from_secs(10 * 60),
        attempt.cancellation(),
        || {
            app.opener()
                .open_url(&flow.auth_request_uri, None::<&str>)
                .map_err(|error| {
                    theseus::ErrorKind::OtherError(format!(
                        "Failed to open browser sign-in: {error}"
                    ))
                    .into()
                })
        },
    )
    .await?;

    Ok(reply.map(|reply| ApprovedLogin {
        code: reply.code,
        state: flow.state.clone(),
        flow,
    }))
}

/// Signs in to a Microsoft account with a code the user enters on Microsoft's
/// page. `on_event` receives the code, then the approval.
#[tauri::command]
pub async fn device_login<R: Runtime>(
    app: tauri::AppHandle<R>,
    on_event: tauri::ipc::Channel<DeviceLoginEvent>,
) -> Result<DeviceLoginOutcome> {
    let attempt = DEVICE_LOGIN_ATTEMPTS.begin().await;
    let cancel = attempt.cancellation().clone();
    let approved = AtomicBool::new(false);
    let result = minecraft_auth::device_login(
        &cancel,
        |event| {
            if event == DeviceLoginEvent::Approved {
                approved.store(true, Ordering::Relaxed);
            }
            on_event.send(event).ok();
        },
        || attempt.accept(),
    )
    .await;

    if let Err(error) = &result {
        tracing::warn!("Microsoft sign-in with a code failed: {error}");
    }
    let cancelled = matches!(result, Ok(DeviceLoginOutcome::Cancelled));
    if approved.load(Ordering::Relaxed) && !cancelled {
        return_to_launcher(&app);
    }
    Ok(result?)
}

/// Cancels the device-code sign-in, after which it no longer signs in, even if
/// the user approves the code. Returns `false` when there was nothing left to
/// cancel.
#[tauri::command]
pub async fn cancel_device_login() -> Result<bool> {
    Ok(DEVICE_LOGIN_ATTEMPTS.cancel().await)
}

/// Ends the device-code sign-in whose dialog is gone with the main window, so
/// that approving its code later does not sign in unseen.
pub fn abandon_device_login() {
    tauri::async_runtime::spawn(DEVICE_LOGIN_ATTEMPTS.cancel());
}

#[tauri::command]
pub async fn begin_yggdrasil_login(
    api_root: String,
    login: String,
    password: String,
) -> Result<minecraft_auth::YggdrasilLoginResult> {
    Ok(
        minecraft_auth::begin_yggdrasil_login(&api_root, &login, &password)
            .await?,
    )
}

#[tauri::command]
pub async fn finish_yggdrasil_login(
    flow_id: uuid::Uuid,
    profile_id: uuid::Uuid,
) -> Result<Credentials> {
    Ok(minecraft_auth::finish_yggdrasil_login(flow_id, profile_id).await?)
}

const YGGDRASIL_SAVED_LOGINS_KEY: &str = "yggdrasil-saved-logins";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedYggdrasilLogin {
    pub api_root: String,
    pub login: String,
}

#[tauri::command]
pub fn list_yggdrasil_saved_logins() -> Result<Vec<SavedYggdrasilLogin>> {
    read_yggdrasil_saved_logins()
}

#[tauri::command]
pub fn get_yggdrasil_password(
    api_root: String,
    login: String,
) -> Result<Option<String>> {
    let entry = yggdrasil_password_entry(&api_root, &login)?;
    match entry.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(keyring_error(error)),
    }
}

#[tauri::command]
pub fn set_yggdrasil_password(
    api_root: String,
    login: String,
    password: String,
) -> Result<()> {
    if password.is_empty() {
        return delete_yggdrasil_password(api_root, login);
    }
    let saved_login = normalize_saved_yggdrasil_login(&api_root, &login)?;
    yggdrasil_password_entry(&saved_login.api_root, &saved_login.login)?
        .set_password(&password)
        .map_err(keyring_error)?;

    let mut saved_logins = read_yggdrasil_saved_logins()?;
    upsert_saved_yggdrasil_login(&mut saved_logins, saved_login);
    write_yggdrasil_saved_logins(&saved_logins)
}

#[tauri::command]
pub fn delete_yggdrasil_password(
    api_root: String,
    login: String,
) -> Result<()> {
    let saved_login = normalize_saved_yggdrasil_login(&api_root, &login)?;
    match yggdrasil_password_entry(&saved_login.api_root, &saved_login.login)?
        .delete_credential()
    {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(keyring_error(error)),
    }

    let mut saved_logins = read_yggdrasil_saved_logins()?;
    remove_saved_yggdrasil_login(&mut saved_logins, &saved_login);
    write_yggdrasil_saved_logins(&saved_logins)
}

fn yggdrasil_password_entry(
    api_root: &str,
    login: &str,
) -> Result<keyring::Entry> {
    let login = login.trim();
    if login.is_empty() {
        return Err(theseus::ErrorKind::InputError(
            "The Yggdrasil account name cannot be empty".to_string(),
        )
        .as_error()
        .into());
    }
    let api_root = minecraft_auth::normalize_yggdrasil_api_root(api_root)?;
    keyring::Entry::new(
        theseus::brand::BUNDLE_IDENTIFIER,
        &format!("{api_root}\n{login}"),
    )
    .map_err(keyring_error)
}

fn normalize_saved_yggdrasil_login(
    api_root: &str,
    login: &str,
) -> Result<SavedYggdrasilLogin> {
    let login = login.trim();
    if login.is_empty() {
        return Err(theseus::ErrorKind::InputError(
            "The Yggdrasil account name cannot be empty".to_string(),
        )
        .as_error()
        .into());
    }
    Ok(SavedYggdrasilLogin {
        api_root: minecraft_auth::normalize_yggdrasil_api_root(api_root)?,
        login: login.to_string(),
    })
}

fn yggdrasil_saved_logins_entry() -> Result<keyring::Entry> {
    keyring::Entry::new(
        theseus::brand::BUNDLE_IDENTIFIER,
        YGGDRASIL_SAVED_LOGINS_KEY,
    )
    .map_err(keyring_error)
}

fn read_yggdrasil_saved_logins() -> Result<Vec<SavedYggdrasilLogin>> {
    match yggdrasil_saved_logins_entry()?.get_password() {
        Ok(saved_logins) => match serde_json::from_str(&saved_logins) {
            Ok(saved_logins) => Ok(saved_logins),
            Err(error) => {
                tracing::warn!(
                    "Ignoring an invalid saved Yggdrasil login index: {error}"
                );
                Ok(Vec::new())
            }
        },
        Err(keyring::Error::NoEntry) => Ok(Vec::new()),
        Err(error) => Err(keyring_error(error)),
    }
}

fn write_yggdrasil_saved_logins(
    saved_logins: &[SavedYggdrasilLogin],
) -> Result<()> {
    let entry = yggdrasil_saved_logins_entry()?;
    if saved_logins.is_empty() {
        return match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(keyring_error(error)),
        };
    }

    let saved_logins =
        serde_json::to_string(saved_logins).map_err(|error| {
            theseus::ErrorKind::OtherError(format!(
                "Unable to serialize saved Yggdrasil logins: {error}"
            ))
            .as_error()
        })?;
    entry.set_password(&saved_logins).map_err(keyring_error)
}

fn upsert_saved_yggdrasil_login(
    saved_logins: &mut Vec<SavedYggdrasilLogin>,
    saved_login: SavedYggdrasilLogin,
) {
    saved_logins.retain(|entry| entry != &saved_login);
    saved_logins.push(saved_login);
    saved_logins.sort_by(|left, right| {
        left.login
            .cmp(&right.login)
            .then_with(|| left.api_root.cmp(&right.api_root))
    });
}

fn remove_saved_yggdrasil_login(
    saved_logins: &mut Vec<SavedYggdrasilLogin>,
    saved_login: &SavedYggdrasilLogin,
) {
    saved_logins.retain(|entry| entry != saved_login);
}

fn keyring_error(
    error: keyring::Error,
) -> crate::api::TheseusSerializableError {
    theseus::ErrorKind::OtherError(format!(
        "Unable to access the system credential store: {error}"
    ))
    .as_error()
    .into()
}

fn parse_custom_uuid(uuid: Option<String>) -> Result<Option<uuid::Uuid>> {
    let Some(uuid) = uuid else {
        return Ok(None);
    };
    let uuid = uuid.trim().replace('-', "");
    if uuid.len() != 32
        || !uuid.chars().all(|character| character.is_ascii_hexdigit())
    {
        return Err(theseus::ErrorKind::InputError(
            "Custom UUID must be 32 hexadecimal characters; hyphens are optional"
                .to_string(),
        )
        .as_error()
        .into());
    }

    Ok(Some(uuid::Uuid::parse_str(&uuid).map_err(|_| {
        theseus::ErrorKind::InputError("Invalid custom UUID".to_string())
            .as_error()
    })?))
}

#[tauri::command]
pub async fn add_offline_user(
    username: String,
    uuid: Option<String>,
) -> Result<Credentials> {
    Ok(
        minecraft_auth::add_offline_user(&username, parse_custom_uuid(uuid)?)
            .await?,
    )
}

#[tauri::command]
pub async fn remove_user(user: String) -> Result<()> {
    Ok(minecraft_auth::remove_user(&user).await?)
}

#[tauri::command]
pub async fn get_default_user(offline_mode: bool) -> Result<Option<String>> {
    Ok(minecraft_auth::get_default_user(offline_mode).await?)
}

#[tauri::command]
pub async fn set_default_user(user: String) -> Result<()> {
    Ok(minecraft_auth::set_default_user(&user).await?)
}

/// Get a copy of the list of all user credentials
#[tauri::command]
pub async fn get_users(
    offline_mode: bool,
) -> Result<Vec<minecraft_auth::MinecraftUser>> {
    Ok(minecraft_auth::users(offline_mode).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved_login(api_root: &str, login: &str) -> SavedYggdrasilLogin {
        SavedYggdrasilLogin {
            api_root: api_root.to_string(),
            login: login.to_string(),
        }
    }

    #[test]
    fn saved_login_index_upserts_and_sorts_entries() {
        let mut saved_logins =
            vec![saved_login("https://example.com", "second")];
        upsert_saved_yggdrasil_login(
            &mut saved_logins,
            saved_login("https://example.com", "first"),
        );
        upsert_saved_yggdrasil_login(
            &mut saved_logins,
            saved_login("https://example.com", "second"),
        );

        assert_eq!(saved_logins.len(), 2);
        assert_eq!(saved_logins[0].login, "first");
        assert_eq!(saved_logins[1].login, "second");
    }

    #[test]
    fn saved_login_index_removes_only_matching_entry() {
        let removed =
            saved_login("https://first.example", "player@example.com");
        let retained =
            saved_login("https://second.example", "player@example.com");
        let mut saved_logins = vec![removed.clone(), retained.clone()];

        remove_saved_yggdrasil_login(&mut saved_logins, &removed);

        assert_eq!(saved_logins, vec![retained]);
    }

    #[test]
    fn parses_custom_offline_uuid() {
        let expected =
            uuid::Uuid::parse_str("b50ad385-829d-3141-a216-7e7d7539ca7f")
                .unwrap();

        assert_eq!(
            parse_custom_uuid(Some(
                "b50ad385829d3141a2167e7d7539ca7f".to_string()
            ))
            .unwrap(),
            Some(expected)
        );
        assert_eq!(
            parse_custom_uuid(Some(
                "B50AD385-829D-3141-A216-7E7D7539CA7F".to_string()
            ))
            .unwrap(),
            Some(expected)
        );
        assert_eq!(parse_custom_uuid(None).unwrap(), None);
        assert!(parse_custom_uuid(Some("not-a-uuid".to_string())).is_err());
        assert!(
            parse_custom_uuid(Some(
                "b50ad385829d3141a2167e7d7539ca7".to_string()
            ))
            .is_err()
        );
    }
}
