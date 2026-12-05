use super::{
    Credentials, MinecraftAccountType, MinecraftCharacterExpressionState,
    MinecraftProfile, MinecraftSkin, MinecraftSkinVariant,
};
use crate::ErrorKind;
use crate::util::fetch::INSECURE_REQWEST_CLIENT;
use base64::Engine;
use base64::prelude::{BASE64_STANDARD, BASE64_STANDARD_NO_PAD};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Sqlite;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration as StdDuration, Instant};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

const PENDING_LOGIN_LIFETIME: StdDuration = StdDuration::from_secs(600);

/// Age after which a launch swaps the access token for a fresh one. Skin sites
/// expire tokens after a fixed lifetime (seven days on ours) and refuse to
/// refresh an expired one, so rolling the token while it is still valid keeps
/// an account that launches at least once a week signed in indefinitely.
const TOKEN_ROLL_AFTER_SECS: i64 = 24 * 60 * 60;

static PENDING_LOGINS: LazyLock<Mutex<HashMap<Uuid, PendingYggdrasilLogin>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct YggdrasilAccount {
    pub api_root: String,
    pub server_name: String,
    pub login: String,
    #[serde(skip_serializing)]
    pub client_token: String,
    /// Unix seconds when the service issued `client_token`'s current access
    /// token; 0 when unknown (accounts stored before this was recorded).
    #[serde(default, skip_serializing)]
    pub token_issued: i64,
}

#[derive(Serialize, Debug)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum YggdrasilLoginResult {
    Complete {
        credentials: Credentials,
    },
    SelectProfile {
        flow_id: Uuid,
        profiles: Vec<YggdrasilProfile>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct YggdrasilProfile {
    #[serde(with = "simple_uuid")]
    pub id: Uuid,
    pub name: String,
}

mod simple_uuid {
    use serde::{Deserialize, Deserializer, Serializer};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(
        value: &Uuid,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.simple().to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Uuid, D::Error> {
        let value = String::deserialize(deserializer)?;
        Uuid::parse_str(&value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone)]
pub struct YggdrasilMetadata {
    pub api_root: String,
    pub server_name: String,
    pub raw: String,
}

#[derive(Deserialize)]
struct MetadataDocument {
    #[serde(default)]
    meta: Metadata,
}

#[derive(Deserialize, Default)]
struct Metadata {
    #[serde(rename = "serverName")]
    server_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthenticateResponse {
    access_token: String,
    client_token: String,
    #[serde(default)]
    available_profiles: Vec<YggdrasilProfile>,
    selected_profile: Option<YggdrasilProfile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RefreshResponse {
    access_token: String,
    client_token: String,
    selected_profile: Option<YggdrasilProfile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ErrorResponse {
    error: Option<String>,
    error_message: Option<String>,
    cause: Option<String>,
}

#[derive(Deserialize)]
struct SessionProfile {
    #[serde(with = "simple_uuid")]
    id: Uuid,
    name: String,
    #[serde(default)]
    properties: Vec<SessionProperty>,
}

#[derive(Deserialize)]
struct SessionProperty {
    name: String,
    value: String,
}

#[derive(Deserialize)]
struct TexturePayload {
    #[serde(default)]
    textures: SessionTextures,
}

#[derive(Deserialize, Default)]
struct SessionTextures {
    #[serde(rename = "SKIN")]
    skin: Option<SessionTexture>,
}

#[derive(Deserialize)]
struct SessionTexture {
    url: String,
    #[serde(default)]
    metadata: SessionTextureMetadata,
}

#[derive(Deserialize, Default)]
struct SessionTextureMetadata {
    model: Option<String>,
}

struct PendingYggdrasilLogin {
    created: Instant,
    api_root: String,
    server_name: String,
    login: String,
    access_token: String,
    client_token: String,
    profiles: Vec<YggdrasilProfile>,
    /// Profile the service already bound to `access_token`, if any. Some
    /// services (ours included) pre-select the first role even when the
    /// account owns several; the player must still be able to pick.
    bound_profile: Option<YggdrasilProfile>,
}

pub async fn begin_yggdrasil_login(
    api_root: &str,
    login: &str,
    password: &str,
    exec: impl sqlx::Executor<'_, Database = Sqlite> + Copy,
) -> crate::Result<YggdrasilLoginResult> {
    let login = login.trim();
    if login.is_empty() {
        return Err(ErrorKind::InputError(
            "The Yggdrasil account name cannot be empty".to_string(),
        )
        .as_error());
    }
    if password.is_empty() {
        return Err(ErrorKind::InputError(
            "The Yggdrasil account password cannot be empty".to_string(),
        )
        .as_error());
    }

    let metadata = fetch_yggdrasil_metadata(api_root).await?;
    let client_token = Uuid::new_v4().simple().to_string();
    let response = post_json::<AuthenticateResponse>(
        &metadata.api_root,
        "authenticate",
        json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": login,
            "password": password,
            "clientToken": client_token,
            "requestUser": true,
        }),
    )
    .await?;

    if let Some(profile) = response
        .selected_profile
        .clone()
        .filter(|_| response.available_profiles.len() <= 1)
    {
        let credentials = create_credentials(
            profile,
            response.access_token,
            response.client_token,
            metadata,
            login,
        );
        credentials.upsert(exec).await?;
        return Ok(YggdrasilLoginResult::Complete { credentials });
    }

    if response.available_profiles.is_empty() {
        return Err(ErrorKind::OtherError(
            "The Yggdrasil account does not have a Minecraft profile"
                .to_string(),
        )
        .as_error());
    }

    if response.available_profiles.len() == 1 {
        let profile = response.available_profiles[0].clone();
        let refreshed = refresh_selected_profile(
            &metadata.api_root,
            &response.access_token,
            &response.client_token,
            &profile,
        )
        .await?;
        let selected_profile = refreshed.selected_profile.ok_or_else(|| {
            ErrorKind::OtherError(
                "The Yggdrasil service did not select the requested profile"
                    .to_string(),
            )
            .as_error()
        })?;
        let credentials = create_credentials(
            selected_profile,
            refreshed.access_token,
            refreshed.client_token,
            metadata,
            login,
        );
        credentials.upsert(exec).await?;
        return Ok(YggdrasilLoginResult::Complete { credentials });
    }

    let flow_id = Uuid::new_v4();
    let profiles = response.available_profiles.clone();
    let mut pending = PENDING_LOGINS.lock().await;
    pending.retain(|_, login| login.created.elapsed() < PENDING_LOGIN_LIFETIME);
    pending.insert(
        flow_id,
        PendingYggdrasilLogin {
            created: Instant::now(),
            api_root: metadata.api_root,
            server_name: metadata.server_name,
            login: login.to_string(),
            access_token: response.access_token,
            client_token: response.client_token,
            profiles: response.available_profiles,
            bound_profile: response.selected_profile,
        },
    );

    Ok(YggdrasilLoginResult::SelectProfile { flow_id, profiles })
}

pub async fn finish_yggdrasil_login(
    flow_id: Uuid,
    profile_id: Uuid,
    exec: impl sqlx::Executor<'_, Database = Sqlite> + Copy,
) -> crate::Result<Credentials> {
    let login =
        PENDING_LOGINS
            .lock()
            .await
            .remove(&flow_id)
            .ok_or_else(|| {
                ErrorKind::InputError(
                    "The Yggdrasil profile selection has expired".to_string(),
                )
                .as_error()
            })?;

    if login.created.elapsed() >= PENDING_LOGIN_LIFETIME {
        return Err(ErrorKind::InputError(
            "The Yggdrasil profile selection has expired".to_string(),
        )
        .as_error());
    }

    let profile = login
        .profiles
        .into_iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| {
            ErrorKind::InputError(
                "The selected Yggdrasil profile is not available".to_string(),
            )
            .as_error()
        })?;
    let (selected_profile, access_token, client_token) = match login
        .bound_profile
        .filter(|bound| bound.id == profile.id)
    {
        Some(bound) => (bound, login.access_token, login.client_token),
        None => {
            let refreshed = refresh_selected_profile(
                &login.api_root,
                &login.access_token,
                &login.client_token,
                &profile,
            )
            .await?;
            let selected_profile =
                refreshed.selected_profile.ok_or_else(|| {
                    ErrorKind::OtherError(
                        "The Yggdrasil service did not select the requested profile"
                            .to_string(),
                    )
                    .as_error()
                })?;
            if selected_profile.id != profile.id {
                return Err(ErrorKind::OtherError(
                    "The Yggdrasil service selected a different profile than requested"
                        .to_string(),
                )
                .as_error());
            }
            (
                selected_profile,
                refreshed.access_token,
                refreshed.client_token,
            )
        }
    };
    let credentials = create_credentials(
        selected_profile,
        access_token,
        client_token,
        YggdrasilMetadata {
            api_root: login.api_root,
            server_name: login.server_name,
            raw: String::new(),
        },
        &login.login,
    );
    credentials.upsert(exec).await?;
    Ok(credentials)
}

pub async fn refresh_yggdrasil_credentials(
    credentials: &mut Credentials,
    exec: impl sqlx::Executor<'_, Database = Sqlite> + Copy,
) -> crate::Result<()> {
    if credentials.expires > Utc::now() {
        return Ok(());
    }

    let account = credentials.yggdrasil.clone().ok_or_else(|| {
        ErrorKind::OtherError(
            "Yggdrasil credentials are missing provider information"
                .to_string(),
        )
        .as_error()
    })?;
    let validate_url = endpoint(&account.api_root, "validate")?;
    let response = INSECURE_REQWEST_CLIENT
        .post(validate_url)
        .json(&json!({
            "accessToken": credentials.access_token,
            "clientToken": account.client_token,
        }))
        .send()
        .await?;

    if response.status().is_success() {
        credentials.expires = Utc::now() + Duration::minutes(5);
        credentials.upsert(exec).await?;
        return Ok(());
    }
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        tracing::warn!(
            "Yggdrasil token validation for {} was rate limited",
            account.server_name
        );
        credentials.expires = Utc::now() + Duration::minutes(1);
        credentials.upsert(exec).await?;
        return Ok(());
    }
    if response.status().as_u16() != 403 && response.status().as_u16() != 401 {
        return Err(response_error(response).await);
    }

    let refreshed = match refresh_bound_token(
        &account.api_root,
        &credentials.access_token,
        &account.client_token,
    )
    .await
    {
        Ok(refreshed) => refreshed,
        Err(error) => {
            let Some(reissued) = crate::api::ymcl::auth::reissue_ygg_session(
                &account.api_root,
                credentials.offline_profile.id,
            )
            .await
            else {
                if matches!(&*error.raw, ErrorKind::FetchError(_)) {
                    return Err(error);
                }
                return Err(ErrorKind::YggdrasilSessionExpired {
                    server_name: account.server_name.clone(),
                    profile_name: credentials.offline_profile.name.clone(),
                    reason: error.to_string(),
                }
                .as_error());
            };
            tracing::info!(
                "Re-issued the expired Yggdrasil session for {} from the domain login",
                account.server_name
            );
            credentials.access_token = reissued.access_token;
            credentials.offline_profile.name = reissued.offline_profile.name;
            if let (Some(account), Some(reissued)) =
                (credentials.yggdrasil.as_mut(), reissued.yggdrasil)
            {
                account.client_token = reissued.client_token;
                account.token_issued = reissued.token_issued;
            }
            credentials.expires = Utc::now() + Duration::minutes(5);
            credentials.upsert(exec).await?;
            return Ok(());
        }
    };
    let profile = refreshed.selected_profile.ok_or_else(|| {
        ErrorKind::OtherError(
            "The Yggdrasil service rejected the selected profile".to_string(),
        )
        .as_error()
    })?;
    if profile.id != credentials.offline_profile.id {
        return Err(ErrorKind::OtherError(
            "The Yggdrasil service refreshed the session for a different profile"
                .to_string(),
        )
        .as_error());
    }

    apply_refresh(
        credentials,
        refreshed.access_token,
        refreshed.client_token,
        profile.name,
    );
    credentials.expires = Utc::now() + Duration::minutes(5);
    credentials.upsert(exec).await?;
    Ok(())
}

fn apply_refresh(
    credentials: &mut Credentials,
    access_token: String,
    client_token: String,
    profile_name: String,
) {
    credentials.access_token = access_token;
    credentials.offline_profile.name = profile_name;
    if let Some(account) = credentials.yggdrasil.as_mut() {
        account.client_token = client_token;
        account.token_issued = Utc::now().timestamp();
    }
}

/// Whether a token issued at `token_issued` (Unix seconds, 0 if unknown) is
/// old enough to be swapped for a fresh one before a launch.
fn token_roll_due(token_issued: i64, now: chrono::DateTime<Utc>) -> bool {
    now.timestamp() - token_issued >= TOKEN_ROLL_AFTER_SECS
}

/// Swaps a still-valid access token for a fresh one once it is a day old, so
/// the skin site's fixed token lifetime restarts. Only the launch path calls
/// this: refreshing revokes the previous token, which a game started earlier
/// may still be using. Failures leave the valid token in place.
pub(crate) async fn roll_yggdrasil_token_if_due(
    credentials: &mut Credentials,
    exec: impl sqlx::Executor<'_, Database = Sqlite> + Copy,
) {
    let Some(account) = credentials.yggdrasil.clone() else {
        return;
    };
    if !token_roll_due(account.token_issued, Utc::now()) {
        return;
    }
    match refresh_bound_token(
        &account.api_root,
        &credentials.access_token,
        &account.client_token,
    )
    .await
    {
        Ok(refreshed) => {
            let Some(profile) = refreshed
                .selected_profile
                .filter(|profile| profile.id == credentials.offline_profile.id)
            else {
                tracing::warn!(
                    "{} refreshed the token for a different profile; keeping the current token",
                    account.server_name
                );
                return;
            };
            apply_refresh(
                credentials,
                refreshed.access_token,
                refreshed.client_token,
                profile.name,
            );
            if let Err(error) = credentials.upsert(exec).await {
                tracing::warn!(
                    "Could not store the refreshed Yggdrasil token: {error}"
                );
            }
        }
        Err(error) => tracing::warn!(
            "Could not refresh the Yggdrasil token for {} ahead of expiry: {error}",
            account.server_name
        ),
    }
}

/// Refreshes a token that is already bound to a profile. `selectedProfile`
/// is deliberately left out: the protocol only allows it for unbound tokens,
/// and strict services reject it otherwise.
async fn refresh_bound_token(
    api_root: &str,
    access_token: &str,
    client_token: &str,
) -> crate::Result<RefreshResponse> {
    post_json(
        api_root,
        "refresh",
        json!({
            "accessToken": access_token,
            "clientToken": client_token,
            "requestUser": true,
        }),
    )
    .await
}

pub async fn fetch_yggdrasil_profile(
    account: &YggdrasilAccount,
    profile_id: Uuid,
) -> crate::Result<Option<MinecraftProfile>> {
    let mut url = Url::parse(&format!(
        "{}/sessionserver/session/minecraft/profile/{}",
        account.api_root,
        profile_id.simple()
    ))?;
    url.query_pairs_mut().append_pair("unsigned", "false");
    let response = INSECURE_REQWEST_CLIENT.get(url).send().await?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(response_error(response).await);
    }

    let raw = response.text().await?;
    let profile: SessionProfile =
        serde_json::from_str(&raw).map_err(|error| {
            ErrorKind::OtherError(format!(
                "The Yggdrasil session profile is not valid JSON: {error}"
            ))
            .as_error()
        })?;
    let skin = profile
        .properties
        .iter()
        .find(|property| property.name == "textures")
        .and_then(|property| match decode_session_skin(profile.id, &property.value) {
            Ok(skin) => skin,
            Err(error) => {
                tracing::warn!(
                    "Unable to decode the Yggdrasil skin for profile {}: {error}",
                    profile.id
                );
                None
            }
        });

    Ok(Some(MinecraftProfile {
        id: profile.id,
        name: profile.name,
        skins: skin.into_iter().collect(),
        capes: Vec::new(),
        fetch_time: Some(Instant::now()),
    }))
}

fn decode_session_skin(
    profile_id: Uuid,
    encoded_textures: &str,
) -> Result<Option<MinecraftSkin>, String> {
    let decoded = BASE64_STANDARD
        .decode(encoded_textures)
        .or_else(|_| BASE64_STANDARD_NO_PAD.decode(encoded_textures))
        .map_err(|error| {
            format!("invalid Base64 textures property: {error}")
        })?;
    let payload: TexturePayload = serde_json::from_slice(&decoded)
        .map_err(|error| format!("invalid textures JSON: {error}"))?;
    let Some(skin) = payload.textures.skin else {
        return Ok(None);
    };
    let url = Url::parse(&skin.url)
        .map_err(|error| format!("invalid skin texture URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("skin texture URL must use HTTP or HTTPS".to_string());
    }
    let variant = if skin.metadata.model.as_deref() == Some("slim") {
        MinecraftSkinVariant::Slim
    } else {
        MinecraftSkinVariant::Classic
    };

    Ok(Some(MinecraftSkin {
        id: profile_id,
        state: MinecraftCharacterExpressionState::Active,
        url: Arc::new(url),
        texture_key: None,
        variant,
        name: None,
    }))
}

pub async fn fetch_yggdrasil_metadata(
    api_root: &str,
) -> crate::Result<YggdrasilMetadata> {
    let api_root = normalize_api_root(api_root)?;
    let response = INSECURE_REQWEST_CLIENT.get(&api_root).send().await?;
    if !response.status().is_success() {
        return Err(response_error(response).await);
    }
    let raw = response.text().await?;
    let document: MetadataDocument =
        serde_json::from_str(&raw).map_err(|error| {
            ErrorKind::InputError(format!(
                "The Yggdrasil service metadata is not valid JSON: {error}"
            ))
            .as_error()
        })?;
    let fallback_name = Url::parse(&api_root)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "Yggdrasil".to_string());
    let server_name = document
        .meta
        .server_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(fallback_name);

    Ok(YggdrasilMetadata {
        api_root,
        server_name,
        raw,
    })
}

fn metadata_cache_path(
    cache_dir: &std::path::Path,
    api_root: &str,
) -> std::path::PathBuf {
    cache_dir.join(format!("{}.json", sha1_smol::Sha1::from(api_root).digest()))
}

/// Fetches the metadata handed to authlib-injector at launch, remembering the
/// last good copy in `cache_dir`.
///
/// When the skin site cannot be reached the cached copy is used instead, so
/// the game still starts: the server then cannot verify the session and falls
/// back to the game password, which is the intended degraded behaviour.
pub async fn fetch_yggdrasil_metadata_for_launch(
    api_root: &str,
    cache_dir: &std::path::Path,
) -> crate::Result<YggdrasilMetadata> {
    let normalized = normalize_api_root(api_root)?;
    let cache_path = metadata_cache_path(cache_dir, &normalized);
    match fetch_yggdrasil_metadata(&normalized).await {
        Ok(metadata) => {
            if let Err(error) = crate::util::io::create_dir_all(cache_dir).await
            {
                tracing::warn!(
                    "Unable to create the Yggdrasil metadata cache: {error}"
                );
            } else if let Err(error) =
                crate::util::io::write(&cache_path, metadata.raw.as_bytes())
                    .await
            {
                tracing::warn!(
                    "Unable to cache Yggdrasil metadata for {normalized}: {error}"
                );
            }
            Ok(metadata)
        }
        Err(error) => {
            let cached = crate::util::io::read(&cache_path)
                .await
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .filter(|raw| {
                    serde_json::from_str::<serde_json::Value>(raw).is_ok()
                });
            let Some(raw) = cached else {
                return Err(error);
            };
            tracing::warn!(
                "Yggdrasil metadata for {normalized} is unavailable ({error}); launching with the cached copy"
            );
            let server_name = serde_json::from_str::<MetadataDocument>(&raw)
                .ok()
                .and_then(|document| document.meta.server_name)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| normalized.clone());
            Ok(YggdrasilMetadata {
                api_root: normalized,
                server_name,
                raw,
            })
        }
    }
}

pub fn normalize_api_root(api_root: &str) -> crate::Result<String> {
    let mut url = Url::parse(api_root.trim()).map_err(|error| {
        ErrorKind::InputError(format!("Invalid Yggdrasil API URL: {error}"))
            .as_error()
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(ErrorKind::InputError(
            "The Yggdrasil API URL must be an HTTP or HTTPS URL".to_string(),
        )
        .as_error());
    }
    if url.username() != "" || url.password().is_some() {
        return Err(ErrorKind::InputError(
            "The Yggdrasil API URL cannot contain credentials".to_string(),
        )
        .as_error());
    }
    url.set_query(None);
    url.set_fragment(None);
    let path = url.path().trim_end_matches('/').to_string();
    url.set_path(&path);
    Ok(url.to_string().trim_end_matches('/').to_string())
}

fn endpoint(api_root: &str, action: &str) -> crate::Result<Url> {
    Url::parse(&format!("{api_root}/authserver/{action}")).map_err(|error| {
        ErrorKind::InputError(format!("Invalid Yggdrasil endpoint: {error}"))
            .as_error()
    })
}

async fn refresh_selected_profile(
    api_root: &str,
    access_token: &str,
    client_token: &str,
    profile: &YggdrasilProfile,
) -> crate::Result<RefreshResponse> {
    post_json(
        api_root,
        "refresh",
        json!({
            "accessToken": access_token,
            "clientToken": client_token,
            "selectedProfile": profile,
            "requestUser": true,
        }),
    )
    .await
}

async fn post_json<T: for<'de> Deserialize<'de>>(
    api_root: &str,
    action: &str,
    body: serde_json::Value,
) -> crate::Result<T> {
    let response = INSECURE_REQWEST_CLIENT
        .post(endpoint(api_root, action)?)
        .header(reqwest::header::ACCEPT_LANGUAGE, "zh-CN")
        .json(&body)
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(response_error(response).await);
    }
    Ok(response.json().await?)
}

async fn response_error(response: reqwest::Response) -> crate::Error {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let message = serde_json::from_str::<ErrorResponse>(&body)
        .ok()
        .and_then(|error| {
            error
                .error_message
                .or(error.cause)
                .or(error.error)
                .filter(|message| !message.trim().is_empty())
        })
        .unwrap_or_else(|| {
            if body.trim().is_empty() {
                format!("The Yggdrasil service returned HTTP {status}")
            } else {
                format!("The Yggdrasil service returned HTTP {status}: {body}")
            }
        });
    ErrorKind::OtherError(message).as_error()
}

pub(crate) fn create_credentials(
    profile: YggdrasilProfile,
    access_token: String,
    client_token: String,
    metadata: YggdrasilMetadata,
    login: &str,
) -> Credentials {
    let account_id = format!(
        "yggdrasil:{}:{}",
        metadata.api_root,
        profile.id.as_hyphenated()
    );
    Credentials {
        account_id: Some(account_id),
        offline_profile: MinecraftProfile {
            id: profile.id,
            name: profile.name,
            ..MinecraftProfile::default()
        },
        account_type: MinecraftAccountType::Yggdrasil,
        access_token,
        refresh_token: String::new(),
        expires: Utc::now() + Duration::minutes(5),
        active: true,
        yggdrasil: Some(YggdrasilAccount {
            api_root: metadata.api_root,
            server_name: metadata.server_name,
            login: login.to_string(),
            client_token,
            token_issued: Utc::now().timestamp(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_roll_once_a_day_and_when_their_age_is_unknown() {
        let now = Utc::now();
        assert!(token_roll_due(0, now));
        assert!(!token_roll_due((now - Duration::hours(23)).timestamp(), now));
        assert!(token_roll_due((now - Duration::hours(25)).timestamp(), now));
    }

    #[test]
    fn normalizes_api_roots() {
        assert_eq!(
            normalize_api_root(" https://littleskin.cn/api/yggdrasil/ ")
                .unwrap(),
            "https://littleskin.cn/api/yggdrasil"
        );
        assert!(normalize_api_root("file:///tmp/yggdrasil").is_err());
        assert!(
            normalize_api_root("https://user:pass@example.com/api").is_err()
        );
    }

    #[test]
    fn serializes_profile_ids_without_hyphens() {
        let profile = YggdrasilProfile {
            id: Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef")
                .unwrap(),
            name: "Player".to_string(),
        };
        let serialized = serde_json::to_value(&profile).unwrap();
        assert_eq!(serialized["id"], "0123456789abcdef0123456789abcdef");
        assert_eq!(
            serde_json::from_value::<YggdrasilProfile>(serialized)
                .unwrap()
                .id,
            profile.id
        );
    }

    #[test]
    fn decodes_classic_and_slim_session_skins() {
        let profile_id = Uuid::new_v4();
        let classic = BASE64_STANDARD.encode(
            br#"{"textures":{"SKIN":{"url":"https://textures.example/skin.png"}}}"#,
        );
        let slim = BASE64_STANDARD.encode(
            br#"{"textures":{"SKIN":{"url":"https://textures.example/slim.png","metadata":{"model":"slim"}}}}"#,
        );

        let classic =
            decode_session_skin(profile_id, &classic).unwrap().unwrap();
        let slim = decode_session_skin(profile_id, &slim).unwrap().unwrap();
        assert_eq!(classic.variant, MinecraftSkinVariant::Classic);
        assert_eq!(slim.variant, MinecraftSkinVariant::Slim);
        assert_eq!(classic.id, profile_id);
        assert_eq!(classic.url.as_str(), "https://textures.example/skin.png");
    }

    #[test]
    fn safely_handles_missing_or_invalid_session_skins() {
        let profile_id = Uuid::new_v4();
        let missing = BASE64_STANDARD.encode(br#"{"textures":{}}"#);
        let invalid_url = BASE64_STANDARD
            .encode(br#"{"textures":{"SKIN":{"url":"file:///tmp/skin.png"}}}"#);

        assert!(decode_session_skin(profile_id, &missing).unwrap().is_none());
        assert!(decode_session_skin(profile_id, "not-base64").is_err());
        assert!(decode_session_skin(profile_id, &invalid_url).is_err());
    }

    #[tokio::test]
    async fn launch_metadata_falls_back_to_the_cached_copy() {
        let cache = tempfile::tempdir().unwrap();
        let api_root = "http://127.0.0.1:9/api/plugins/authlib-injector";
        assert!(
            fetch_yggdrasil_metadata_for_launch(api_root, cache.path())
                .await
                .is_err(),
            "without a cached copy an unreachable site must fail the launch"
        );

        let raw =
            r#"{"meta":{"serverName":"Test Site"},"signaturePublickey":"key"}"#;
        std::fs::write(metadata_cache_path(cache.path(), api_root), raw)
            .unwrap();
        let metadata = fetch_yggdrasil_metadata_for_launch(
            &format!("{api_root}/"),
            cache.path(),
        )
        .await
        .unwrap();
        assert_eq!(metadata.api_root, api_root);
        assert_eq!(metadata.server_name, "Test Site");
        assert_eq!(metadata.raw, raw);
    }

    #[tokio::test]
    async fn persists_yggdrasil_account_metadata() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!().run(&pool).await.unwrap();
        let profile_id = Uuid::new_v4();
        let credentials = create_credentials(
            YggdrasilProfile {
                id: profile_id,
                name: "Player".to_string(),
            },
            "access-token".to_string(),
            "client-token".to_string(),
            YggdrasilMetadata {
                api_root: "https://littleskin.cn/api/yggdrasil".to_string(),
                server_name: "LittleSkin".to_string(),
                raw: "{}".to_string(),
            },
            "player@example.com",
        );
        credentials.upsert(&pool).await.unwrap();

        let stored = Credentials::get_active_without_refresh(&pool)
            .await
            .unwrap()
            .unwrap();
        assert!(stored.is_yggdrasil());
        assert_eq!(stored.offline_profile.id, profile_id);
        let account = stored.yggdrasil.unwrap();
        assert_eq!(account.server_name, "LittleSkin");
        assert_eq!(account.login, "player@example.com");
        assert_eq!(account.client_token, "client-token");
    }
}
