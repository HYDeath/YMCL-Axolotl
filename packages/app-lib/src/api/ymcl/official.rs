//! The launcher's built-in official domain (璇玑之境).
//!
//! A fresh install starts on it instead of the empty personal domain, and
//! installs that once joined it through the backend's raw address are moved
//! onto the public origin so players never land on a bare IP. The official
//! domain signs in through third-party accounts (QQ) only: username and
//! password login is never offered or sent for it, whatever the adapter
//! advertises.

use std::path::Path;
use std::time::Duration;

use sqlx::SqlitePool;

use super::manifest::YmclCapabilities;
use super::registry::{self, PERSONAL_DOMAIN_ID};
use crate::State;

/// Public origin of the official domain.
pub const OFFICIAL_DOMAIN_ORIGIN: &str = "https://doc.uwqq.com";
/// Name shown until the adapter's capabilities have been fetched.
const OFFICIAL_DOMAIN_NAME: &str = "璇玑之境";
/// Hosts that served the official domain before its current origin.
const LEGACY_OFFICIAL_HOSTS: &[&str] = &["110.42.62.221", "nb.i9mr.com"];
/// Written next to the app database once the official domain was seeded, so a
/// player who removes it does not get it back on the next launch.
const SEEDED_MARKER_FILE: &str = "ymcl-official-domain-seeded";
const CAPABILITIES_TIMEOUT: Duration = Duration::from_secs(5);

fn origin_host(origin: &str) -> Option<String> {
    url::Url::parse(origin)
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
}

/// True for an origin that served the official domain before its public one.
pub fn is_legacy_official_origin(origin: &str) -> bool {
    origin_host(origin)
        .is_some_and(|host| LEGACY_OFFICIAL_HOSTS.contains(&host.as_str()))
}

/// True for the official domain under its public or a legacy origin.
pub fn is_official_origin(origin: &str) -> bool {
    origin.trim_end_matches('/') == OFFICIAL_DOMAIN_ORIGIN
        || is_legacy_official_origin(origin)
}

/// Removes username/password login and account registration from an
/// official domain's capabilities; other domains are left untouched.
pub fn restrict_capabilities(
    origin: &str,
    capabilities: &mut YmclCapabilities,
) {
    if !is_official_origin(origin) {
        return;
    }
    if let Some(auth) = capabilities.auth.as_mut() {
        auth.methods.retain(|method| method.r#type != "password");
        if let Some(registration) = auth.registration.as_mut() {
            registration.enabled = Some(false);
        }
    }
}

/// Refuses username/password requests (login and registration) for the
/// official domain.
pub fn ensure_password_allowed(origin: &str) -> crate::Result<()> {
    if is_official_origin(origin) {
        return Err(crate::ErrorKind::OtherError(
            "璇玑之境不支持账号密码登录，请使用 QQ 登录".to_string(),
        )
        .into());
    }
    Ok(())
}

/// Moves domains joined through a legacy official origin onto the public
/// origin, carrying their session and active selection along. When the public
/// origin is already joined, the legacy entry is dropped instead.
pub(crate) async fn migrate_legacy_origins_in(
    pool: &SqlitePool,
) -> crate::Result<()> {
    let official_id = registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN);
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, origin FROM ymcl_domains")
            .fetch_all(pool)
            .await?;
    for (legacy_id, origin) in rows {
        if !is_legacy_official_origin(&origin) {
            continue;
        }
        let mut tx = pool.begin().await?;
        let official_exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM ymcl_domains WHERE id = $1")
                .bind(&official_id)
                .fetch_optional(&mut *tx)
                .await?;
        if official_exists.is_some() {
            sqlx::query("DELETE FROM ymcl_domains WHERE id = $1")
                .bind(&legacy_id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "UPDATE ymcl_domains SET id = $1, origin = $2 WHERE id = $3",
            )
            .bind(&official_id)
            .bind(OFFICIAL_DOMAIN_ORIGIN)
            .bind(&legacy_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE OR IGNORE ymcl_sessions SET domain_id = $1 WHERE domain_id = $2",
        )
        .bind(&official_id)
        .bind(&legacy_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM ymcl_sessions WHERE domain_id = $1")
            .bind(&legacy_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE ymcl_state SET active_domain_id = $1 WHERE id = 0 AND active_domain_id = $2",
        )
        .bind(&official_id)
        .bind(&legacy_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(
            "Moved legacy official domain {origin} to {OFFICIAL_DOMAIN_ORIGIN}"
        );
    }
    Ok(())
}

/// Joins the official domain when it is missing and makes it active when the
/// launcher still sits on the personal domain. `capabilities` are stored when
/// they could be fetched; otherwise they are probed on first use.
pub(crate) async fn seed_official_domain_in(
    pool: &SqlitePool,
    capabilities: Option<&YmclCapabilities>,
) -> crate::Result<()> {
    let official_id = registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN);
    let display_name = capabilities
        .and_then(|caps| caps.domain.as_ref())
        .map(|domain| domain.name.clone())
        .unwrap_or_else(|| OFFICIAL_DOMAIN_NAME.to_string());
    let logo_url = capabilities
        .and_then(|caps| caps.domain.as_ref())
        .and_then(|domain| domain.logo_url.clone());
    let capabilities_json =
        capabilities.map(serde_json::to_string).transpose()?;
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        "INSERT OR IGNORE INTO ymcl_domains \
         (id, origin, display_name, logo_url, capabilities_json, added_at, last_active_at, kind) \
         VALUES ($1, $2, $3, $4, $5, $6, $6, $7)",
    )
    .bind(&official_id)
    .bind(OFFICIAL_DOMAIN_ORIGIN)
    .bind(&display_name)
    .bind(&logo_url)
    .bind(&capabilities_json)
    .bind(now)
    .bind(registry::DOMAIN_KIND_YAP)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE ymcl_state SET active_domain_id = $1 WHERE id = 0 AND active_domain_id = $2",
    )
    .bind(&official_id)
    .bind(PERSONAL_DOMAIN_ID)
    .execute(pool)
    .await?;
    Ok(())
}

async fn official_domain_joined(pool: &SqlitePool) -> crate::Result<bool> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT id FROM ymcl_domains WHERE id = $1")
            .bind(registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN))
            .fetch_optional(pool)
            .await?;
    Ok(row.is_some())
}

async fn ensure_official_domain_in(
    state: &State,
    marker: &Path,
) -> crate::Result<()> {
    migrate_legacy_origins_in(&state.pool).await?;
    if marker.exists() {
        return Ok(());
    }
    let capabilities = if official_domain_joined(&state.pool).await? {
        None
    } else {
        tokio::time::timeout(
            CAPABILITIES_TIMEOUT,
            super::client::fetch_capabilities(
                OFFICIAL_DOMAIN_ORIGIN,
                &state.api_semaphore,
                &state.pool,
            ),
        )
        .await
        .ok()
        .and_then(Result::ok)
    };
    seed_official_domain_in(&state.pool, capabilities.as_ref()).await?;
    tokio::fs::write(marker, b"").await?;
    Ok(())
}

/// Startup hook: moves legacy official origins and seeds the official domain
/// on first launch. Failures are logged and never block startup.
pub async fn ensure_official_domain(state: &State) {
    let marker = state.directories.settings_dir.join(SEEDED_MARKER_FILE);
    if let Err(error) = ensure_official_domain_in(state, &marker).await {
        tracing::warn!("Could not set up the official domain: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!().run(&pool).await.unwrap();
        pool
    }

    async fn insert_domain(pool: &SqlitePool, origin: &str) -> String {
        let id = registry::domain_id_for_origin(origin);
        sqlx::query(
            "INSERT INTO ymcl_domains (id, origin, display_name, capabilities_json, added_at) \
             VALUES ($1, $2, '璇玑之境', '{\"protocol_version\":1}', 1)",
        )
        .bind(&id)
        .bind(origin)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    async fn insert_session(pool: &SqlitePool, domain_id: &str, token: &str) {
        sqlx::query(
            "INSERT INTO ymcl_sessions (domain_id, access_token, session_json, updated_at) \
             VALUES ($1, $2, '{}', 1)",
        )
        .bind(domain_id)
        .bind(token)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn active(pool: &SqlitePool) -> String {
        registry::active_domain_id(pool).await.unwrap()
    }

    async fn origins(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_as::<_, (String,)>(
            "SELECT origin FROM ymcl_domains ORDER BY origin",
        )
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.0)
        .collect()
    }

    #[test]
    fn recognizes_official_origins() {
        assert!(is_official_origin("https://doc.uwqq.com"));
        assert!(is_official_origin("https://doc.uwqq.com/"));
        assert!(is_official_origin("https://nb.i9mr.com"));
        assert!(is_legacy_official_origin("https://nb.i9mr.com/"));
        assert!(!is_legacy_official_origin("https://doc.uwqq.com"));
        assert!(!is_official_origin("https://nb.i9mr.com.evil.example"));
        assert!(is_official_origin("http://110.42.62.221:18000"));
        assert!(is_official_origin("http://110.42.62.221"));
        assert!(!is_official_origin("https://littleskin.cn"));
        assert!(!is_official_origin("http://110.42.62.222:18000"));
        assert!(ensure_password_allowed("http://110.42.62.221:18000").is_err());
        assert!(ensure_password_allowed("https://other.example").is_ok());
    }

    #[test]
    fn strips_password_login_from_official_capabilities_only() {
        let json = r#"{"protocol_version":1,"auth":{"required":true,
            "methods":[{"type":"password","endpoint":"/api/user/login"},{"type":"external"}],
            "registration":{"enabled":true}}}"#;
        let mut official: YmclCapabilities =
            serde_json::from_str(json).unwrap();
        restrict_capabilities(OFFICIAL_DOMAIN_ORIGIN, &mut official);
        let auth = official.auth.unwrap();
        assert_eq!(auth.methods.len(), 1);
        assert_eq!(auth.methods[0].r#type, "external");
        assert_eq!(auth.registration.unwrap().enabled, Some(false));

        let mut other: YmclCapabilities = serde_json::from_str(json).unwrap();
        restrict_capabilities("https://other.example", &mut other);
        assert_eq!(other.auth.unwrap().methods.len(), 2);
    }

    #[tokio::test]
    async fn legacy_origin_moves_to_the_public_origin_with_its_session() {
        let pool = pool().await;
        let legacy = insert_domain(&pool, "http://110.42.62.221:18000").await;
        insert_session(&pool, &legacy, "tok").await;
        registry::set_active_domain_id(&legacy, &pool)
            .await
            .unwrap();

        migrate_legacy_origins_in(&pool).await.unwrap();

        let official = registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN);
        assert_eq!(origins(&pool).await, vec![OFFICIAL_DOMAIN_ORIGIN]);
        assert_eq!(active(&pool).await, official);
        let session: (String,) = sqlx::query_as(
            "SELECT access_token FROM ymcl_sessions WHERE domain_id = $1",
        )
        .bind(&official)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(session.0, "tok");
        let left: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM ymcl_sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left.0, 1);
    }

    #[tokio::test]
    async fn previous_public_origin_keeps_its_session() {
        let pool = pool().await;
        let previous = insert_domain(&pool, "https://nb.i9mr.com").await;
        insert_session(&pool, &previous, "kept").await;
        registry::set_active_domain_id(&previous, &pool)
            .await
            .unwrap();

        migrate_legacy_origins_in(&pool).await.unwrap();

        let official = registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN);
        assert_eq!(origins(&pool).await, vec![OFFICIAL_DOMAIN_ORIGIN]);
        assert_eq!(active(&pool).await, official);
        let sessions: Vec<(String, String)> =
            sqlx::query_as("SELECT domain_id, access_token FROM ymcl_sessions")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(sessions, vec![(official, "kept".to_string())]);
    }

    #[tokio::test]
    async fn legacy_origin_is_dropped_when_the_public_origin_is_joined() {
        let pool = pool().await;
        let official = insert_domain(&pool, OFFICIAL_DOMAIN_ORIGIN).await;
        insert_session(&pool, &official, "public").await;
        let legacy = insert_domain(&pool, "http://110.42.62.221:18000").await;
        insert_session(&pool, &legacy, "legacy").await;
        registry::set_active_domain_id(&legacy, &pool)
            .await
            .unwrap();

        migrate_legacy_origins_in(&pool).await.unwrap();

        assert_eq!(origins(&pool).await, vec![OFFICIAL_DOMAIN_ORIGIN]);
        assert_eq!(active(&pool).await, official);
        let sessions: Vec<(String, String)> =
            sqlx::query_as("SELECT domain_id, access_token FROM ymcl_sessions")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(sessions, vec![(official, "public".to_string())]);
    }

    #[tokio::test]
    async fn seeding_joins_and_activates_the_official_domain_on_a_fresh_install()
     {
        let pool = pool().await;
        seed_official_domain_in(&pool, None).await.unwrap();
        assert_eq!(origins(&pool).await, vec![OFFICIAL_DOMAIN_ORIGIN]);
        assert_eq!(
            active(&pool).await,
            registry::domain_id_for_origin(OFFICIAL_DOMAIN_ORIGIN)
        );
    }

    #[tokio::test]
    async fn seeding_keeps_another_active_domain() {
        let pool = pool().await;
        let other = insert_domain(&pool, "https://other.example").await;
        registry::set_active_domain_id(&other, &pool).await.unwrap();
        seed_official_domain_in(&pool, None).await.unwrap();
        assert_eq!(
            origins(&pool).await,
            vec![OFFICIAL_DOMAIN_ORIGIN, "https://other.example"]
        );
        assert_eq!(active(&pool).await, other);
    }
}
