//! Chooses how a Microsoft sign-in starts, and remembers when Microsoft has
//! refused the launcher's browser sign-in.
//!
//! Microsoft only refuses the browser redirect after the user has signed in on
//! its page, so trying it again would make them sign in twice every time. The
//! memory belongs to one launcher version: an update tries the browser again.

use std::future::Future;
use std::io;
use std::path::Path;

use super::MinecraftAuthenticationError;

/// Written next to the app database, holding the launcher version whose browser
/// sign-in was refused.
const REJECTED_MARKER_FILE: &str = "ymcl-browser-login-rejected";

/// Where a Microsoft sign-in starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicrosoftLoginRoute {
    /// The launcher's own sign-in window.
    Window,
    /// The user's browser, which returns to the launcher by itself.
    Browser,
    /// A code the user enters on Microsoft's page.
    DeviceCode,
}

/// Picks the single route of a sign-in. `browser_requested` is the user asking
/// for the browser, which also retries one that was refused before.
pub fn microsoft_login_route(
    prefers_browser: bool,
    browser_requested: bool,
    browser_rejected: bool,
) -> MicrosoftLoginRoute {
    match (prefers_browser, browser_requested, browser_rejected) {
        (_, true, _) | (true, false, false) => MicrosoftLoginRoute::Browser,
        (true, false, true) => MicrosoftLoginRoute::DeviceCode,
        (false, false, _) => MicrosoftLoginRoute::Window,
    }
}

/// Whether Microsoft refused the browser sign-in of this launcher `version`.
pub async fn browser_login_rejected(dir: &Path, version: &str) -> bool {
    tokio::fs::read_to_string(dir.join(REJECTED_MARKER_FILE))
        .await
        .is_ok_and(|rejected| rejected.trim() == version)
}

async fn remember_browser_login_rejected(
    dir: &Path,
    version: &str,
) -> io::Result<()> {
    tokio::fs::write(dir.join(REJECTED_MARKER_FILE), version).await
}

async fn forget_browser_login_rejected(dir: &Path) -> io::Result<()> {
    match tokio::fs::remove_file(dir.join(REJECTED_MARKER_FILE)).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Continues a browser sign-in with Microsoft's `reply` to its authorization
/// code. That reply alone tells whether Microsoft accepts the browser, so it is
/// remembered before `exchange` runs, which may still fail for other reasons.
pub(super) async fn conclude_browser_login<T, C, Exchange>(
    dir: &Path,
    version: &str,
    reply: Result<T, MinecraftAuthenticationError>,
    exchange: impl FnOnce(T) -> Exchange,
) -> crate::Result<C>
where
    Exchange: Future<Output = crate::Result<C>>,
{
    let recorded = match &reply {
        Ok(_) => forget_browser_login_rejected(dir).await,
        Err(MinecraftAuthenticationError::DesktopRedirectRejected) => {
            remember_browser_login_rejected(dir, version).await
        }
        Err(_) => Ok(()),
    };
    if let Err(error) = recorded {
        tracing::warn!("Could not record the browser sign-in result: {error}");
    }
    exchange(reply?).await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn windows_route(
        dir: &Path,
        version: &str,
        browser_requested: bool,
    ) -> MicrosoftLoginRoute {
        microsoft_login_route(
            true,
            browser_requested,
            browser_login_rejected(dir, version).await,
        )
    }

    #[tokio::test]
    async fn a_refused_browser_sign_in_is_not_offered_again() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(
            windows_route(dir, "1.0.0", false).await,
            MicrosoftLoginRoute::Browser
        );

        remember_browser_login_rejected(dir, "1.0.0").await.unwrap();
        for _ in 0..2 {
            assert_eq!(
                windows_route(dir, "1.0.0", false).await,
                MicrosoftLoginRoute::DeviceCode
            );
        }
    }

    #[tokio::test]
    async fn an_update_or_the_user_brings_the_browser_back() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        remember_browser_login_rejected(dir, "1.0.0").await.unwrap();

        assert_eq!(
            windows_route(dir, "1.0.1", false).await,
            MicrosoftLoginRoute::Browser
        );
        assert_eq!(
            windows_route(dir, "1.0.0", true).await,
            MicrosoftLoginRoute::Browser
        );

        forget_browser_login_rejected(dir).await.unwrap();
        forget_browser_login_rejected(dir).await.unwrap();
        assert_eq!(
            windows_route(dir, "1.0.0", false).await,
            MicrosoftLoginRoute::Browser
        );
    }

    #[tokio::test]
    async fn an_accepted_browser_is_remembered_even_if_the_sign_in_fails_later()
    {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        remember_browser_login_rejected(dir, "1.0.0").await.unwrap();

        let result = conclude_browser_login(dir, "1.0.0", Ok(()), async |()| {
            Err::<(), _>(
                MinecraftAuthenticationError::NoMinecraftEntitlement.into(),
            )
        })
        .await;

        assert!(result.is_err());
        assert_eq!(
            windows_route(dir, "1.0.0", false).await,
            MicrosoftLoginRoute::Browser
        );
    }

    #[tokio::test]
    async fn only_a_refused_redirect_turns_the_browser_off() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let conclude = async |error| {
            let result: crate::Result<()> = conclude_browser_login(
                dir,
                "1.0.0",
                Err::<(), _>(error),
                async |()| panic!("a refused sign-in must not continue"),
            )
            .await;
            assert!(result.is_err());
            windows_route(dir, "1.0.0", false).await
        };

        assert_eq!(
            conclude(MinecraftAuthenticationError::NoUserHash).await,
            MicrosoftLoginRoute::Browser
        );
        assert_eq!(
            conclude(MinecraftAuthenticationError::DesktopRedirectRejected)
                .await,
            MicrosoftLoginRoute::DeviceCode
        );
        assert_eq!(
            conclude(MinecraftAuthenticationError::NoUserHash).await,
            MicrosoftLoginRoute::DeviceCode
        );
    }

    #[test]
    fn a_launcher_with_its_own_window_keeps_using_it() {
        for rejected in [false, true] {
            assert_eq!(
                microsoft_login_route(false, false, rejected),
                MicrosoftLoginRoute::Window
            );
            assert_eq!(
                microsoft_login_route(false, true, rejected),
                MicrosoftLoginRoute::Browser
            );
        }
    }
}
