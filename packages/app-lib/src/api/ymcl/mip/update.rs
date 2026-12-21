//! MIP update orchestration (YAP §7): launch-time binding check and
//! incremental update application for MIP-managed instances.
//!
//! Flow per YAP §7 / MIP WF-5: load the instance's `.pack-state.json` →
//! resolve the domain binding's current target version → diff → apply →
//! persist the new state. The check is read-only; applying is a separate
//! step so the UI can confirm (updatePolicy `prompt`).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use async_trait::async_trait;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

use super::apply::{BACKUP_DIR_NAME, STAGING_DIR_NAME};
use super::apply::{ObjectFetcher, apply_update};
use super::diff::compute_update_plan;
use super::manifest::{MipFileEntry, MipManifest};
use super::state::{self, MipPackState};
use crate::State;
use crate::api::ymcl::registry;
use crate::util::fetch::fetch_advanced;

#[derive(Serialize, Clone, Debug)]
pub struct YmclUpdateCheck {
    pub managed: bool,
    pub pack_id: Option<String>,
    pub current_version: Option<String>,
    pub target_version: Option<String>,
    pub server_id: Option<String>,
    pub season_id: Option<String>,
    /// Change counts from the computed plan (None until applied).
    pub pending_changes: Option<usize>,
    pub pending_deletions: Option<usize>,
    /// Paths skipped during apply because every remote source failed.
    pub skipped_files: Option<Vec<String>>,
    /// Release notes of the target version (publisher-attached, optional) —
    /// shown to the player before they update.
    pub notes: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct YmclUpdateResult {
    pub applied: bool,
    pub staged_files: usize,
    pub deleted_files: usize,
    pub new_version: String,
    /// Paths whose remote object could not be fetched; local content was kept.
    pub skipped_files: Vec<String>,
}

/// Binding of a pack to a domain server (MIP appendix B.2), from
/// `GET {mip}/api/servers`.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct MipServerBinding {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub binding: Option<MipPackBinding>,
    /// Server address for join-flow matching (MIP appendix B.2 `mcAddress`).
    #[serde(rename = "mcAddress", default)]
    pub mc_address: Option<String>,
    /// Optional all lines (primary first) contributed by the adapter.
    #[serde(default)]
    pub endpoints: Option<Vec<MipServerEndpoint>>,
    /// Season currently running on the server (MIP appendix B.2).
    #[serde(rename = "currentSeason", default)]
    pub current_season: Option<MipSeason>,
    /// Domain-side instance behind this server, when the server can also be
    /// reached through the direct-connect face (YAP §6.12). Absent for
    /// servers with a plain public address; the join flow then connects
    /// directly.
    #[serde(rename = "p2pInstanceId", alias = "p2p_instance_id", default)]
    pub p2p_instance_id: Option<String>,
}

/// One connect line on a domain server. The adapter lists them in failover
/// order; `health`, `checkedAt` and `ping` come from its own status ping.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct MipServerEndpoint {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub primary: Option<bool>,
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub public: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub priority: Option<i64>,
    /// `up`, `down` or `unknown`.
    #[serde(default)]
    pub health: Option<String>,
    #[serde(rename = "checkedAt", default, deserialize_with = "lenient_i64")]
    pub checked_at: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub ping: Option<i64>,
}

/// Reads an integer sent as a JSON number or numeric string; anything else
/// (null, empty, malformed) becomes `None` instead of failing the list.
fn lenient_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value.round() as i64)),
        serde_json::Value::String(text) => {
            let text = text.trim();
            text.parse::<i64>().ok().or_else(|| {
                text.parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .map(|value| value.round() as i64)
            })
        }
        _ => None,
    })
}

/// Season currently running on the server (MIP appendix B.2).
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct MipSeason {
    #[serde(rename = "seasonId", default)]
    pub season_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct MipPackBinding {
    #[serde(rename = "packId", default)]
    pub pack_id: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(rename = "pinnedVersion", default)]
    pub pinned_version: Option<String>,
    /// Version requirement for pure/vanilla servers (no pack bound): players
    /// may join with any local instance of this version (YAP §7).
    #[serde(rename = "mcVersion", default)]
    pub mc_version: Option<String>,
    /// Optional vanilla-enhanced pack offered as a download choice on
    /// vanilla-requiring servers (YAP §7 原版增强包); bound alongside `packId`
    /// or `mcVersion` via merge-write, never replacing them.
    #[serde(rename = "optionalPackId", default)]
    pub optional_pack_id: Option<String>,
    #[serde(rename = "optionalChannel", default)]
    pub optional_channel: Option<String>,
    #[serde(rename = "optionalPinnedVersion", default)]
    pub optional_pinned_version: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct MipVersionEntry {
    pub version: String,
    #[serde(default)]
    pub channel: Option<String>,
    /// Release notes the publisher attached at ingest (optional; absent for
    /// versions published before the field existed).
    #[serde(default)]
    pub notes: Option<String>,
}

pub(crate) fn versions_url(mip_base: &str, pack_id: &str) -> String {
    format!("{mip_base}/api/packs/{pack_id}/versions")
}

pub(crate) fn servers_url(mip_base: &str) -> String {
    format!("{mip_base}/api/servers")
}

pub(crate) fn manifest_url(
    mip_base: &str,
    pack_id: &str,
    version: &str,
) -> String {
    format!("{mip_base}/api/packs/{pack_id}/manifest/{version}")
}

pub(crate) async fn fetch_json(
    state: &State,
    url: &str,
) -> crate::Result<serde_json::Value> {
    // The adapter's MIP distribution face sits behind its plugin permission
    // wall, so attach the active domain's (freshest) session when one exists.
    let active = registry::active_domain_id(&state.pool).await?;
    let bytes = crate::api::ymcl::auth::domain_request_opt(
        state,
        &active,
        Method::GET,
        url,
        None,
    )
    .await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// HTTP-backed object fetcher: walks a manifest entry's `sources[]` in
/// order, verifying sha512 for each attempt (MIP §3.3). A source that
/// returns mismatched bytes is abandoned and the next source is tried so a
/// single corrupt CDN object cannot fail the whole update.
pub struct HttpFetcher<'a> {
    state: &'a State,
    mip_base: Option<&'a str>,
    /// Manifest of the version being applied; re-requested (with the domain
    /// session) to obtain fresh download tickets when they expire mid-update.
    manifest_url: Option<String>,
    refresh: TicketRefresh,
}

/// Upper bound on manifest re-requests during one apply. Tickets live 15
/// minutes, so this covers about two hours of downloading; past that the
/// verified-object cache lets the next attempt resume.
pub(crate) const MAX_TICKET_REFRESHES: u32 = 8;

/// Fresh sources (keyed by sha512) from the latest manifest re-request.
#[derive(Default)]
pub(crate) struct TicketRefresh {
    fresh: tokio::sync::Mutex<
        Option<HashMap<String, Vec<super::manifest::MipSource>>>,
    >,
    used: std::sync::atomic::AtomicU32,
}

fn carries_ticket(sources: &[super::manifest::MipSource]) -> bool {
    sources.iter().any(|source| {
        source
            .url
            .as_deref()
            .is_some_and(|url| url.contains("ticket="))
    })
}

/// Download one entry; when every source fails and the sources carry a
/// login ticket (likely expired), re-request the manifest once for this
/// entry and retry with its fresh sources. Later entries reuse the refreshed
/// sources directly. Bounded by [`MAX_TICKET_REFRESHES`] per apply.
pub(crate) async fn fetch_with_ticket_refresh<A, AF, R, RF>(
    entry: &MipFileEntry,
    refresh: &TicketRefresh,
    attempt: A,
    refetch_manifest: R,
) -> crate::Result<Vec<u8>>
where
    A: Fn(Vec<super::manifest::MipSource>) -> AF,
    AF: std::future::Future<Output = crate::Result<Vec<u8>>>,
    R: Fn() -> RF,
    RF: std::future::Future<Output = crate::Result<MipManifest>>,
{
    let key = entry.sha512.to_ascii_lowercase();
    let sources = refresh
        .fresh
        .lock()
        .await
        .as_ref()
        .and_then(|fresh| fresh.get(&key).cloned())
        .unwrap_or_else(|| entry.sources.clone());
    let error = match attempt(sources.clone()).await {
        Ok(bytes) => return Ok(bytes),
        Err(error) => error,
    };
    if !carries_ticket(&sources)
        || refresh
            .used
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            >= MAX_TICKET_REFRESHES
    {
        return Err(error);
    }
    tracing::info!(
        "Download of {} failed with a ticketed source; refreshing tickets",
        entry.path
    );
    let manifest = match refetch_manifest().await {
        Ok(manifest) => manifest,
        Err(refresh_error) => {
            tracing::warn!(
                "Ticket refresh failed for {}: {refresh_error}",
                entry.path
            );
            return Err(error);
        }
    };
    let fresh: HashMap<String, Vec<super::manifest::MipSource>> = manifest
        .files
        .iter()
        .map(|file| (file.sha512.to_ascii_lowercase(), file.sources.clone()))
        .collect();
    let retry = fresh.get(&key).cloned();
    *refresh.fresh.lock().await = Some(fresh);
    match retry {
        Some(sources) => attempt(sources).await,
        None => Err(error),
    }
}

/// SPA / error pages must never count as a successful object download: some
/// hosts answer unknown `/mip/objects/...` paths with the site shell (HTTP
/// 200 + `text/html`), which then fails checksum and masks the real cause.
fn looks_like_error_page(bytes: &[u8]) -> bool {
    let head = bytes.iter().take(256).copied().collect::<Vec<u8>>();
    let head = String::from_utf8_lossy(&head);
    let head = head.trim_start().to_ascii_lowercase();
    head.starts_with("<!doctype") || head.starts_with("<html")
}

/// Candidate object URLs for one manifest source. Adapters sometimes publish
/// CAS sources as `{origin}/mip/objects/{hash}` while the real MIP face is
/// advertised at `{mip_base}/objects/{hash}` — prefer the advertised face
/// first, then fall back to the published absolute URL.
pub(crate) fn candidate_object_urls(
    source: &super::manifest::MipSource,
    entry: &MipFileEntry,
    mip_base: Option<&str>,
) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let looks_like_mip_object = source.source_type == "cas"
        || source
            .url
            .as_deref()
            .is_some_and(|url| url.contains("/mip/objects/"));
    if looks_like_mip_object && let Some(base) = mip_base {
        let mut url =
            format!("{}/objects/{}", base.trim_end_matches('/'), entry.sha512);
        // 自研文件登录后才能下载：适配器给网关地址附 ?ticket=（下载器不带
        // 域会话）。通告面的地址也要带上，否则第一次请求必然 401。
        if let Some(query) = source
            .url
            .as_deref()
            .filter(|url| url.contains("/mip/objects/"))
            .and_then(|url| url.split_once('?'))
            .map(|(_, query)| query)
            .filter(|query| !query.is_empty())
        {
            url.push('?');
            url.push_str(query);
        }
        urls.push(url);
    }
    if let Some(url) = &source.url
        && !urls.iter().any(|existing| existing == url)
    {
        urls.push(url.clone());
    }
    urls
}

impl<'a> HttpFetcher<'a> {
    pub(crate) fn new(
        state: &'a State,
        mip_base: Option<&'a str>,
        manifest_url: Option<String>,
    ) -> Self {
        Self {
            state,
            mip_base,
            manifest_url,
            refresh: TicketRefresh::default(),
        }
    }

    async fn refetch_manifest(&self) -> crate::Result<MipManifest> {
        let Some(url) = self.manifest_url.as_deref() else {
            return Err(crate::ErrorKind::OtherError(
                "no manifest URL to refresh tickets".into(),
            )
            .into());
        };
        let value = fetch_json(self.state, url).await?;
        Ok(serde_json::from_value(value)?)
    }
}

#[async_trait]
impl ObjectFetcher for HttpFetcher<'_> {
    async fn fetch(&self, entry: &MipFileEntry) -> crate::Result<Vec<u8>> {
        fetch_with_ticket_refresh(
            entry,
            &self.refresh,
            |sources| async move { self.fetch_from_sources(entry, &sources).await },
            || self.refetch_manifest(),
        )
        .await
    }
}

impl HttpFetcher<'_> {
    async fn fetch_from_sources(
        &self,
        entry: &MipFileEntry,
        sources: &[super::manifest::MipSource],
    ) -> crate::Result<Vec<u8>> {
        let mut last_error: Option<crate::Error> = None;
        for source in sources {
            for url in candidate_object_urls(source, entry, self.mip_base) {
                match fetch_advanced(
                    Method::GET,
                    &url,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    &self.state.api_semaphore,
                    &self.state.pool,
                )
                .await
                {
                    Ok(bytes) => {
                        let bytes = bytes.to_vec();
                        if looks_like_error_page(&bytes) {
                            let error = crate::ErrorKind::OtherError(format!(
                                "Source {url} returned an HTML page instead of {}",
                                entry.path
                            ))
                            .into();
                            tracing::warn!(
                                "HTML page from {url} for {}",
                                entry.path
                            );
                            last_error = Some(error);
                            continue;
                        }
                        match super::apply::verify_payload(
                            &bytes,
                            &entry.sha512,
                            &entry.path,
                        ) {
                            Ok(()) => return Ok(bytes),
                            Err(error) => {
                                tracing::warn!(
                                    "Checksum mismatch from {url} for {}: {error}",
                                    entry.path
                                );
                                last_error = Some(error);
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(
                            "Source {url} failed for {}: {error}",
                            entry.path
                        );
                        last_error = Some(error);
                    }
                }
            }
        }
        Err(crate::ErrorKind::OtherError(format!(
            "All sources failed for {}: {}",
            entry.path,
            last_error
                .map(|e| e.to_string())
                .unwrap_or_else(|| "no sources declared".to_string())
        ))
        .into())
    }
}

/// Scans the instance directory into a local hash index (MIP WF-5 step 3).
/// Paths that can never enter a pack (`is_excluded_from_publish`) are
/// pruned before hashing: saves/logs alone can be gigabytes, and a game
/// directory that is a whole `.minecraft` carries the launcher's own
/// `assets`/`libraries`/`versions` (tens of thousands of files) on top. None
/// of them is ever a manifest entry. The cached variant
/// ([`scan_local_hashes_cached`]) is what callers should usually prefer.
pub fn scan_local_hashes(
    instance_dir: &Path,
) -> crate::Result<HashMap<String, String>> {
    Ok(scan_instance_files(instance_dir, None)?.0)
}

/// Cached scan: sha512 results are reused for files whose size and mtime
/// match the previous scan (persisted in `.pack-hashes.json`), so repeated
/// publish diffs and update checks re-hash only what changed. A missing or
/// corrupt cache degrades to a full rescan; the refreshed cache is written
/// back atomically.
pub fn scan_local_hashes_cached(
    instance_dir: &Path,
) -> crate::Result<HashMap<String, String>> {
    let cached = read_hash_cache(instance_dir);
    let (hashes, fresh) = scan_instance_files(instance_dir, cached)?;
    write_hash_cache(instance_dir, &fresh);
    Ok(hashes)
}

/// [`scan_local_hashes_cached`] for async callers: walking a large instance
/// and reading every uncached file is blocking disk work (seconds to minutes
/// on a first publish), so it runs on the blocking pool instead of stalling
/// an async worker.
pub async fn scan_local_hashes_cached_async(
    instance_dir: &Path,
) -> crate::Result<HashMap<String, String>> {
    let instance_dir = instance_dir.to_path_buf();
    tokio::task::spawn_blocking(move || scan_local_hashes_cached(&instance_dir))
        .await
        .map_err(|error| {
            crate::Error::from(crate::ErrorKind::OtherError(format!(
                "Local scan task failed: {error}"
            )))
        })?
}

/// One cache entry: the stat fingerprint that makes a stored sha512 reusable.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
struct HashCacheEntry {
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    sha512: String,
}

/// A walked file the cache could not answer for, still awaiting its read.
struct PendingHash {
    path: std::path::PathBuf,
    relative: String,
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

/// Hashing workers per scan. The pass is disk-bound: a handful of readers
/// already saturates an SSD, while more on an HDD mostly collects seeks. Four
/// matches the launcher's other bulk-read budget (`FILE_VALIDATION_SEMAPHORE`).
const SCAN_HASH_WORKERS: usize = 4;

/// Per-worker read buffer. Contents stream through it, so a multi-gigabyte
/// mod never lands in memory.
const SCAN_HASH_BUFFER_BYTES: usize = 1 << 20;

fn scan_hash_workers() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |threads| threads.get())
        .clamp(1, SCAN_HASH_WORKERS)
}

/// Walks the instance, pruning excluded paths, hashing what remains. When a
/// cache is supplied, entries whose size+mtime fingerprint still match skip
/// the file read entirely; the returned second map holds fresh entries for
/// exactly the files seen this walk (stale cache entries drop out). The walk
/// is single-threaded (directory listings are cheap); the sha512 pass over
/// the cache misses is spread over a small worker pool.
fn scan_instance_files(
    instance_dir: &Path,
    cache: Option<std::collections::BTreeMap<String, HashCacheEntry>>,
) -> crate::Result<(
    HashMap<String, String>,
    std::collections::BTreeMap<String, HashCacheEntry>,
)> {
    let mut hashes = HashMap::new();
    let mut fresh: std::collections::BTreeMap<String, HashCacheEntry> =
        std::collections::BTreeMap::new();
    let mut pending: Vec<PendingHash> = Vec::new();
    let mut stack = vec![(instance_dir.to_path_buf(), String::new())];
    while let Some((dir, dir_relative)) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            // Protocol bookkeeping never enters packs, wherever it sits.
            if name == super::state::STATE_FILE_NAME
                || name == super::state::HASH_CACHE_FILE_NAME
            {
                continue;
            }
            let relative = if dir_relative.is_empty() {
                name.clone()
            } else {
                format!("{dir_relative}/{name}")
            };
            // The directory listing already carries the entry type and (on
            // Windows) its attributes. Only a symlink needs the extra lookup
            // that keeps the follow-the-link behavior of a plain stat.
            let file_type = entry.file_type()?;
            let is_symlink = file_type.is_symlink();
            let is_dir = if is_symlink {
                path.is_dir()
            } else {
                file_type.is_dir()
            };
            if is_dir {
                if name == STAGING_DIR_NAME
                    || name == BACKUP_DIR_NAME
                    || super::publish::is_excluded_from_publish(&relative)
                {
                    continue;
                }
                stack.push((path, relative));
            } else if super::publish::is_excluded_from_publish(&relative) {
                continue;
            } else {
                let metadata = if is_symlink {
                    std::fs::metadata(&path)?
                } else {
                    entry.metadata()?
                };
                let size = metadata.len();
                let (mtime_secs, mtime_nanos) = mtime_key(&metadata);
                if let Some(hit) = cache
                    .as_ref()
                    .and_then(|cache| cache.get(&relative))
                    .filter(|hit| {
                        hit.size == size
                            && hit.mtime_secs == mtime_secs
                            && hit.mtime_nanos == mtime_nanos
                    })
                {
                    hashes.insert(relative.clone(), hit.sha512.clone());
                    fresh.insert(relative, hit.clone());
                    continue;
                }
                pending.push(PendingHash {
                    path,
                    relative,
                    size,
                    mtime_secs,
                    mtime_nanos,
                });
            }
        }
    }

    let digests = hash_pending_files(&pending)?;
    for (file, sha512) in pending.into_iter().zip(digests) {
        hashes.insert(file.relative.clone(), sha512.clone());
        fresh.insert(
            file.relative,
            HashCacheEntry {
                size: file.size,
                mtime_secs: file.mtime_secs,
                mtime_nanos: file.mtime_nanos,
                sha512,
            },
        );
    }
    Ok((hashes, fresh))
}

/// Hashes the cache-missing files across [`SCAN_HASH_WORKERS`] threads at
/// most, returning digests aligned with `pending`. A read failure fails the
/// whole scan, as it did when the scan hashed in place.
fn hash_pending_files(pending: &[PendingHash]) -> crate::Result<Vec<String>> {
    let worker_count = scan_hash_workers().min(pending.len());
    if worker_count <= 1 {
        return pending.iter().map(|file| hash_file(&file.path)).collect();
    }
    let chunk_size = pending.len().div_ceil(worker_count);
    let collected: std::sync::Mutex<Vec<(usize, String)>> =
        std::sync::Mutex::new(Vec::with_capacity(pending.len()));
    std::thread::scope(|scope| -> crate::Result<()> {
        let mut workers = Vec::with_capacity(worker_count);
        for (chunk_index, chunk) in pending.chunks(chunk_size).enumerate() {
            let collected = &collected;
            workers.push(scope.spawn(move || -> crate::Result<()> {
                let base = chunk_index * chunk_size;
                let mut digests = Vec::with_capacity(chunk.len());
                for (offset, file) in chunk.iter().enumerate() {
                    digests.push((base + offset, hash_file(&file.path)?));
                }
                collected
                    .lock()
                    .expect("scan hash sink is never poisoned")
                    .extend(digests);
                Ok(())
            }));
        }
        for worker in workers {
            match worker.join() {
                Ok(Ok(probe)) => probe,
                Ok(Err(error)) => {
                    tracing::warn!("MIP probe unavailable: {error}");
                    return Ok(());
                }
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(())
    })?;
    let mut digests = vec![String::new(); pending.len()];
    for (index, digest) in collected
        .into_inner()
        .expect("scan hash sink is never poisoned")
    {
        digests[index] = digest;
    }
    Ok(digests)
}

/// Streams one file through sha512 in [`SCAN_HASH_BUFFER_BYTES`] chunks,
/// returning lowercase hex.
fn hash_file(path: &Path) -> crate::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha512::new();
    let mut buffer = vec![0u8; SCAN_HASH_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let sha512: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(sha512)
}

fn mtime_key(metadata: &std::fs::Metadata) -> (u64, u32) {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| (duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or((0, 0))
}

fn read_hash_cache(
    instance_dir: &Path,
) -> Option<std::collections::BTreeMap<String, HashCacheEntry>> {
    let bytes =
        std::fs::read(instance_dir.join(super::state::HASH_CACHE_FILE_NAME))
            .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_hash_cache(
    instance_dir: &Path,
    entries: &std::collections::BTreeMap<String, HashCacheEntry>,
) {
    let Ok(bytes) = serde_json::to_vec_pretty(entries) else {
        return;
    };
    let path = instance_dir.join(super::state::HASH_CACHE_FILE_NAME);
    let temp = instance_dir
        .join(format!("{}.tmp", super::state::HASH_CACHE_FILE_NAME));
    if std::fs::write(&temp, bytes).is_ok() {
        std::fs::rename(&temp, &path).ok();
    }
}

/// Only releases on the selected channel are eligible. Older manifests
/// without an explicit channel belong to the stable channel.
pub fn resolve_target_version<'a>(
    versions: &'a [MipVersionEntry],
    channel: Option<&str>,
    pinned: Option<&str>,
) -> Option<&'a str> {
    versions
        .iter()
        .find(|entry| {
            channel.is_none_or(|value| {
                entry.channel.as_deref().unwrap_or("stable") == value
            }) && pinned.is_none_or(|value| entry.version == value)
        })
        .map(|entry| entry.version.as_str())
}

/// A recorded server remains authoritative even if it disappears from the
/// directory. An older unbound instance can only be inferred unambiguously.
fn find_bound_server<'a>(
    servers: &'a [MipServerBinding],
    pack_id: &str,
    server_id: Option<&str>,
) -> Option<(&'a str, &'a MipPackBinding)> {
    let mut matches = servers.iter().filter_map(|server| {
        let binding = server.binding.as_ref()?;
        (binding.pack_id == pack_id
            && server_id.is_none_or(|id| id == server.server_id))
        .then_some((server.server_id.as_str(), binding))
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// Core orchestration (YAP §7 step 2/4): check — and optionally apply — the
/// incremental update for a MIP-managed instance. When `apply` is false the
/// instance is only inspected; nothing is written.
pub async fn check_instance(
    instance_id: &str,
    apply: bool,
) -> crate::Result<YmclUpdateCheck> {
    let _guard =
        crate::api::instance::lock_instance_maintenance(instance_id).await;
    let dir = crate::api::instance::get_full_path(instance_id).await?;
    super::apply::recover(&dir)?;
    check_instance_locked(instance_id, apply).await
}

async fn check_instance_locked(
    instance_id: &str,
    apply: bool,
) -> crate::Result<YmclUpdateCheck> {
    let state = State::get().await?;
    let instance_dir = crate::api::instance::get_full_path(instance_id).await?;

    let Some(pack_state) = state::load(&instance_dir).await? else {
        return Ok(YmclUpdateCheck {
            managed: false,
            pack_id: None,
            current_version: None,
            target_version: None,
            server_id: None,
            season_id: None,
            pending_changes: None,
            pending_deletions: None,
            skipped_files: None,
            notes: None,
        });
    };
    let pack_id = pack_state.pack_id.clone();

    // Active domain context: capabilities carry the MIP base URL.
    let active = registry::active_domain_id(&state.pool).await?;
    if active == registry::PERSONAL_DOMAIN_ID {
        return Ok(unchanged(&pack_state, "not in a domain"));
    }
    let capabilities = registry::domain_capabilities(&active).await?;
    let Some(mip_base) = capabilities
        .mip
        .as_ref()
        .and_then(|mip| mip.base_url.clone())
    else {
        return Ok(unchanged(&pack_state, "domain has no MIP distribution"));
    };

    let servers_value = fetch_json(&state, &servers_url(&mip_base)).await?;
    let servers: Vec<MipServerBinding> = serde_json::from_value(
        servers_value
            .get("servers")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let resolved = find_bound_server(
        &servers,
        &pack_id,
        pack_state
            .binding
            .as_ref()
            .map(|binding| binding.server_id.as_str()),
    );
    let Some((bound_server_id, binding)) = resolved else {
        return Ok(unchanged(
            &pack_state,
            "pack is no longer bound to a server",
        ));
    };

    // Target version: pinned wins, else channel latest.
    let versions_value =
        fetch_json(&state, &versions_url(&mip_base, &pack_id)).await?;
    let versions: Vec<MipVersionEntry> = serde_json::from_value(
        versions_value
            .get("versions")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let Some(target_version) = resolve_target_version(
        &versions,
        binding.channel.as_deref(),
        binding.pinned_version.as_deref(),
    ) else {
        return Ok(unchanged(&pack_state, "no released versions"));
    };
    if target_version == pack_state.version {
        // Keep the fast path manifest-free unless a managed jar disappeared.
        let mut missing = false;
        for path in pack_state
            .files
            .keys()
            .filter(|p| p.starts_with("mods/") && p.ends_with(".jar"))
        {
            if !pack_state.disabled_paths.contains(path)
                && !pack_state.locked_paths.contains(path)
                && !tokio::fs::try_exists(instance_dir.join(path)).await?
                && !tokio::fs::try_exists(
                    instance_dir.join(format!("{path}.disabled")),
                )
                .await?
            {
                missing = true;
                break;
            }
        }
        if !missing {
            return Ok(unchanged(&pack_state, "already up to date"));
        }
    }

    // Manifest + plan.
    let manifest_value =
        fetch_json(&state, &manifest_url(&mip_base, &pack_id, target_version))
            .await?;
    let manifest: MipManifest = serde_json::from_value(manifest_value)?;
    manifest.validate()?;
    let local_hashes = scan_local_hashes_cached_async(&instance_dir).await?;
    let plan = compute_update_plan(&pack_state, &manifest, &local_hashes)?;

    let check = YmclUpdateCheck {
        managed: true,
        pack_id: Some(pack_id.clone()),
        current_version: Some(pack_state.version.clone()),
        target_version: Some(target_version.to_string()),
        server_id: Some(bound_server_id.to_owned()),
        season_id: pack_state
            .binding
            .as_ref()
            .and_then(|binding| binding.season_id.clone()),
        pending_changes: Some(plan.changes.len()),
        pending_deletions: Some(plan.deletions.len()),
        skipped_files: None,
        notes: versions
            .iter()
            .find(|entry| entry.version == target_version)
            .and_then(|entry| entry.notes.clone()),
    };

    if !apply {
        return Ok(check);
    }

    let entries: HashMap<String, MipFileEntry> = manifest
        .files
        .iter()
        .map(|file| (file.path.clone(), file.clone()))
        .collect();
    let fetcher = HttpFetcher::new(
        &state,
        Some(mip_base.as_str()),
        Some(manifest_url(&mip_base, &pack_id, target_version)),
    );
    let mut progress = super::apply::ApplyProgress::create(
        instance_id,
        &pack_id,
        target_version,
        &plan,
        &entries,
    )
    .await;
    let outcome = apply_update(
        &instance_dir,
        &pack_state,
        &manifest,
        &plan,
        &entries,
        &fetcher,
        None,
        progress.as_mut(),
    )
    .await?;
    let new_state = outcome.new_state;

    Ok(YmclUpdateCheck {
        managed: true,
        pack_id: Some(pack_id),
        current_version: check.current_version,
        target_version: Some(new_state.version.clone()),
        server_id: check.server_id,
        season_id: check.season_id,
        pending_changes: Some(outcome.staged_files),
        pending_deletions: Some(outcome.deleted_files),
        skipped_files: Some(
            outcome
                .skipped_files
                .iter()
                .map(|skipped| skipped.path.clone())
                .collect(),
        ),
        notes: check.notes,
    })
}

fn unchanged(pack_state: &MipPackState, reason: &str) -> YmclUpdateCheck {
    tracing::debug!("MIP update check: {reason} (pack {})", pack_state.pack_id);
    YmclUpdateCheck {
        managed: true,
        pack_id: Some(pack_state.pack_id.clone()),
        current_version: Some(pack_state.version.clone()),
        target_version: Some(pack_state.version.clone()),
        server_id: pack_state
            .binding
            .as_ref()
            .map(|binding| binding.server_id.clone()),
        season_id: pack_state
            .binding
            .as_ref()
            .and_then(|binding| binding.season_id.clone()),
        pending_changes: Some(0),
        pending_deletions: Some(0),
        skipped_files: None,
        notes: None,
    }
}

/// Authoritative pre-launch step (MIP appendix B.3 / WF-5): a MIP-managed
/// instance is brought to the binding's target version before the game
/// starts. The probe is time-boxed so an unreachable adapter costs seconds,
/// not minutes; an actual update download runs to completion. A site that is
/// down launches the local state as-is; any other error blocks the launch.
pub async fn pre_launch_update(instance_id: &str) -> crate::Result<()> {
    let dir = crate::api::instance::get_full_path(instance_id).await?;
    super::apply::recover(&dir)?;
    let probe = match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        check_instance_locked(instance_id, false),
    )
    .await
    {
        Ok(Ok(probe)) => probe,
        Ok(Err(error)) if error.is_site_unavailable() => {
            tracing::warn!(
                "MIP pre-launch check is unavailable ({error}); launching local state as-is"
            );
            return Ok(());
        }
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            tracing::warn!(
                "MIP pre-launch check timed out; launching local state as-is"
            );
            return Ok(());
        }
    };
    let up_to_date = !probe.managed
        || probe.target_version.as_ref().is_some_and(|target| {
            Some(target) == probe.current_version.as_ref()
                && probe.pending_changes.unwrap_or(0) == 0
                && probe.pending_deletions.unwrap_or(0) == 0
        });
    if up_to_date {
        return Ok(());
    }
    let applied = check_instance_locked(instance_id, true).await?;
    tracing::info!(
        "MIP pre-launch updated pack {} to {}",
        applied.pack_id.as_deref().unwrap_or("?"),
        applied.target_version.as_deref().unwrap_or("?")
    );
    Ok(())
}

/// Feature catalog for a MIP-managed instance (YAP §7 player side): the
/// binding's target manifest features plus the instance's current
/// selection. `managed: false` when the instance is not MIP-managed or the
/// active domain has no MIP distribution for it.
#[derive(Serialize, Clone, Debug)]
pub struct YmclPackFeatures {
    pub managed: bool,
    pub pack_id: Option<String>,
    pub target_version: Option<String>,
    pub features: Vec<super::manifest::MipFeature>,
    pub selected: Vec<String>,
}

/// Resolves the binding's current target manifest for a managed instance.
/// The update check inlines its own flow so its up-to-date fast path stays
/// manifest-free; the feature and publish commands share this helper.
pub(crate) async fn resolve_target_manifest(
    state: &State,
    pack_state: &MipPackState,
) -> crate::Result<Option<(MipPackBinding, String, MipManifest)>> {
    let active = registry::active_domain_id(&state.pool).await?;
    if active == registry::PERSONAL_DOMAIN_ID {
        return Ok(None);
    }
    let capabilities = registry::domain_capabilities(&active).await?;
    let Some(mip_base) = capabilities
        .mip
        .as_ref()
        .and_then(|mip| mip.base_url.clone())
    else {
        return Ok(None);
    };
    let servers_value = fetch_json(state, &servers_url(&mip_base)).await?;
    let servers: Vec<MipServerBinding> = serde_json::from_value(
        servers_value
            .get("servers")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let Some((_, binding)) = find_bound_server(
        &servers,
        &pack_state.pack_id,
        pack_state
            .binding
            .as_ref()
            .map(|binding| binding.server_id.as_str()),
    ) else {
        return Ok(None);
    };
    let versions_value =
        fetch_json(state, &versions_url(&mip_base, &pack_state.pack_id))
            .await?;
    let versions: Vec<MipVersionEntry> = serde_json::from_value(
        versions_value
            .get("versions")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let Some(target_version) = resolve_target_version(
        &versions,
        binding.channel.as_deref(),
        binding.pinned_version.as_deref(),
    ) else {
        return Ok(None);
    };
    let manifest_value = fetch_json(
        state,
        &manifest_url(&mip_base, &pack_state.pack_id, target_version),
    )
    .await?;
    let manifest: MipManifest = serde_json::from_value(manifest_value)?;
    manifest.validate()?;
    Ok(Some((
        binding.clone(),
        target_version.to_string(),
        manifest,
    )))
}

/// Lists the declared features and the current selection for a managed
/// instance so the player can toggle optional content.
pub async fn pack_features(
    instance_id: &str,
) -> crate::Result<YmclPackFeatures> {
    let state = State::get().await?;
    let instance_dir = crate::api::instance::get_full_path(instance_id).await?;
    let Some(pack_state) = state::load(&instance_dir).await? else {
        return Ok(YmclPackFeatures {
            managed: false,
            pack_id: None,
            target_version: None,
            features: Vec::new(),
            selected: Vec::new(),
        });
    };
    let Some((_binding, target_version, manifest)) =
        resolve_target_manifest(&state, &pack_state).await?
    else {
        return Ok(YmclPackFeatures {
            managed: false,
            pack_id: Some(pack_state.pack_id),
            target_version: None,
            features: Vec::new(),
            selected: pack_state.selected_features,
        });
    };
    Ok(YmclPackFeatures {
        managed: true,
        pack_id: Some(pack_state.pack_id),
        target_version: Some(target_version),
        features: manifest.features,
        selected: pack_state.selected_features,
    })
}

/// Applies a new feature selection (WF-5 selection-change special case):
/// newly selected features' files download through the normal apply
/// pipeline; deselecting deletes a feature's files only when they are
/// locally unmodified. Requires the instance to already be at the binding's
/// target version so the version stamp stays truthful; toggling never
/// changes the version (MIP WF-5).
pub async fn set_features(
    instance_id: &str,
    selected: Vec<String>,
) -> crate::Result<YmclUpdateResult> {
    let _guard =
        crate::api::instance::lock_instance_maintenance(instance_id).await;
    let state = State::get().await?;
    let instance_dir = crate::api::instance::get_full_path(instance_id).await?;
    super::apply::recover(&instance_dir)?;
    let Some(pack_state) = state::load(&instance_dir).await? else {
        return Err(crate::ErrorKind::OtherError(
            "This instance is not a MIP-managed instance".to_string(),
        )
        .into());
    };
    let Some((_binding, target_version, manifest)) =
        resolve_target_manifest(&state, &pack_state).await?
    else {
        return Err(crate::ErrorKind::OtherError(
            "The active domain has no MIP distribution for this pack"
                .to_string(),
        )
        .into());
    };
    if target_version != pack_state.version {
        return Err(crate::ErrorKind::OtherError(format!(
            "Update the instance to {target_version} before changing optional features"
        ))
        .into());
    }

    // 校验：所选必须是已声明 feature，且不与其它所选互斥（MIP §3.5）。
    validate_feature_selection(&manifest, &selected)?;

    let old: HashSet<&str> = pack_state
        .selected_features
        .iter()
        .map(|id| id.as_str())
        .collect();
    let new: HashSet<&str> = selected.iter().map(|id| id.as_str()).collect();
    let newly_selected: HashSet<&str> = new.difference(&old).copied().collect();
    let deselected: HashSet<&str> = old.difference(&new).copied().collect();
    let local_hashes = scan_local_hashes_cached_async(&instance_dir).await?;

    let mut plan = super::diff::UpdatePlan::default();
    let mut entries: HashMap<String, MipFileEntry> = HashMap::new();
    for file in &manifest.files {
        entries.insert(file.path.clone(), file.clone());
        let Some(feature) = file.feature.as_deref() else {
            continue;
        };
        if newly_selected.contains(feature) {
            // 已存在且内容一致的不动；seed 语义走 SeedIfMissing。
            if local_hashes
                .get(&file.path)
                .is_some_and(|hash| hash.as_str() == file.sha512)
            {
                continue;
            }
            let action = if file.policy == "seed" {
                super::diff::ChangeAction::SeedIfMissing
            } else {
                super::diff::ChangeAction::Add
            };
            plan.changes.push(super::diff::PlannedChange {
                path: file.path.clone(),
                action,
                target_sha512: file.sha512.clone(),
                sources_needed: true,
            });
        } else if deselected.contains(feature)
            && local_hashes
                .get(&file.path)
                .is_some_and(|hash| hash.as_str() == file.sha512)
        {
            // 取消选中只删未修改的文件（MIP WF-5）。
            plan.deletions.push(file.path.clone());
        }
    }

    let mip_base = resolve_mip_base(&state).await?;
    let fetcher = HttpFetcher::new(
        &state,
        mip_base.as_deref(),
        mip_base.as_deref().map(|base| {
            manifest_url(base, &pack_state.pack_id, &target_version)
        }),
    );
    let mut progress = super::apply::ApplyProgress::create(
        instance_id,
        &pack_state.pack_id,
        &target_version,
        &plan,
        &entries,
    )
    .await;
    let outcome = apply_update(
        &instance_dir,
        &pack_state,
        &manifest,
        &plan,
        &entries,
        &fetcher,
        Some(selected),
        progress.as_mut(),
    )
    .await?;
    Ok(YmclUpdateResult {
        applied: !plan.changes.is_empty() || !plan.deletions.is_empty(),
        staged_files: outcome.staged_files,
        deleted_files: outcome.deleted_files,
        new_version: outcome.new_state.version.clone(),
        skipped_files: outcome
            .skipped_files
            .iter()
            .map(|skipped| skipped.path.clone())
            .collect(),
    })
}

/// Validates a feature selection against a manifest: every id must be
/// declared and no two selected features may conflict (MIP §3.5).
pub(crate) fn validate_feature_selection(
    manifest: &MipManifest,
    selected: &[String],
) -> crate::Result<()> {
    let declared: HashMap<&str, &super::manifest::MipFeature> = manifest
        .features
        .iter()
        .map(|feature| (feature.id.as_str(), feature))
        .collect();
    for id in selected {
        if !declared.contains_key(id.as_str()) {
            return Err(crate::ErrorKind::OtherError(format!(
                "Unknown feature {id}"
            ))
            .into());
        }
    }
    for id in selected {
        for conflict in &declared[id.as_str()].conflicts {
            if selected.contains(conflict) {
                return Err(crate::ErrorKind::OtherError(format!(
                    "Features {id} and {conflict} are mutually exclusive"
                ))
                .into());
            }
        }
    }
    Ok(())
}

/// Resolves the active domain's MIP base URL; `Ok(None)` when no domain is
/// active or the domain has no MIP distribution face.
pub(crate) async fn resolve_mip_base(
    state: &State,
) -> crate::Result<Option<String>> {
    let active = registry::active_domain_id(&state.pool).await?;
    if active == registry::PERSONAL_DOMAIN_ID {
        return Ok(None);
    }
    let capabilities = registry::domain_capabilities(&active).await?;
    Ok(capabilities
        .mip
        .as_ref()
        .and_then(|mip| mip.base_url.clone()))
}

/// Everything WF-4 needs resolved up front: chosen server binding plus its
/// target manifest.
struct InstallTarget {
    server: MipServerBinding,
    binding: MipPackBinding,
    target_version: String,
    manifest: MipManifest,
}

/// Picks the binding (explicit server wins, else the only bound server) and
/// resolves its target manifest. The inner error is a user-facing "nothing
/// to install here" reason; the outer error is a transport failure.
async fn resolve_install_target(
    state: &State,
    server_id: Option<&str>,
) -> crate::Result<std::result::Result<InstallTarget, String>> {
    let Some(mip_base) = resolve_mip_base(state).await? else {
        return Ok(Err("请先在顶栏选择一个域".to_string()));
    };
    let servers_value = fetch_json(state, &servers_url(&mip_base)).await?;
    let servers: Vec<MipServerBinding> = serde_json::from_value(
        servers_value
            .get("servers")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let bound: Vec<&MipServerBinding> = servers
        .iter()
        .filter(|server| {
            server
                .binding
                .as_ref()
                .is_some_and(|binding| !binding.pack_id.is_empty())
        })
        .collect();
    let server = match server_id {
        Some(id) => bound.iter().copied().find(|server| server.server_id == id),
        None if bound.len() == 1 => bound.first().copied(),
        None => None,
    };
    let Some(server) = server else {
        return Ok(Err(if server_id.is_none() && bound.len() > 1 {
            "多个服务器绑定了整合包，请选择一个".to_string()
        } else {
            "当前域没有绑定整合包的服务器".to_string()
        }));
    };
    let Some(binding) = server.binding.clone() else {
        return Ok(Err("当前域没有绑定整合包的服务器".to_string()));
    };
    let versions_value =
        fetch_json(state, &versions_url(&mip_base, &binding.pack_id)).await?;
    let versions: Vec<MipVersionEntry> = serde_json::from_value(
        versions_value
            .get("versions")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let Some(target_version) = resolve_target_version(
        &versions,
        binding.channel.as_deref(),
        binding.pinned_version.as_deref(),
    ) else {
        return Ok(Err(format!("整合包 {} 没有已发布的版本", binding.pack_id)));
    };
    let manifest_value = fetch_json(
        state,
        &manifest_url(&mip_base, &binding.pack_id, target_version),
    )
    .await?;
    let manifest: MipManifest = serde_json::from_value(manifest_value)?;
    manifest.validate()?;
    Ok(Ok(InstallTarget {
        server: server.clone(),
        binding,
        target_version: target_version.to_string(),
        manifest,
    }))
}

/// First-install preview (MIP WF-4 prereq): what would be installed into an
/// unmanaged instance for the chosen server binding, plus the feature
/// catalog for selection. `available: false` carries a user-facing reason.
#[derive(Serialize, Clone, Debug)]
pub struct YmclInstallPreview {
    pub available: bool,
    pub reason: Option<String>,
    pub server_id: Option<String>,
    pub server_name: Option<String>,
    pub pack_id: Option<String>,
    pub channel: Option<String>,
    pub target_version: Option<String>,
    pub season_id: Option<String>,
    pub season_name: Option<String>,
    pub install_files: usize,
    pub install_bytes: u64,
    pub features: Vec<super::manifest::MipFeature>,
}

fn unavailable_preview(reason: String) -> YmclInstallPreview {
    YmclInstallPreview {
        available: false,
        reason: Some(reason),
        server_id: None,
        server_name: None,
        pack_id: None,
        channel: None,
        target_version: None,
        season_id: None,
        season_name: None,
        install_files: 0,
        install_bytes: 0,
        features: Vec::new(),
    }
}

/// Previews the WF-4 install for an unmanaged instance.
pub async fn install_preview(
    instance_id: &str,
    server_id: Option<&str>,
) -> crate::Result<YmclInstallPreview> {
    let state = State::get().await?;
    let instance_dir = crate::api::instance::get_full_path(instance_id).await?;
    if let Some(pack_state) = state::load(&instance_dir).await? {
        return Ok(unavailable_preview(format!(
            "该实例已由整合包 {} 管理",
            pack_state.pack_id
        )));
    }
    let target = match resolve_install_target(&state, server_id).await? {
        Ok(target) => target,
        Err(reason) => return Ok(unavailable_preview(reason)),
    };
    let install_bytes = target
        .manifest
        .files
        .iter()
        .map(|file| file.size.unwrap_or(0))
        .sum();
    Ok(YmclInstallPreview {
        available: true,
        reason: None,
        server_id: Some(target.server.server_id.clone()),
        server_name: target.server.name.clone(),
        pack_id: Some(target.binding.pack_id.clone()),
        channel: target.binding.channel.clone(),
        target_version: Some(target.target_version),
        season_id: target
            .server
            .current_season
            .as_ref()
            .and_then(|season| season.season_id.clone()),
        season_name: target
            .server
            .current_season
            .as_ref()
            .and_then(|season| season.name.clone()),
        install_files: target.manifest.files.len(),
        install_bytes,
        features: target.manifest.features,
    })
}

/// Local instance that already holds a server's bound pack, surfaced so the
/// join modal can offer a direct launch instead of reinstall (YAP §7
/// 自动备齐整合包 → 一键进服：已备齐的玩家直接走启动).
#[derive(Serialize, Clone, Debug)]
pub struct YmclInstalledPack {
    pub instance_id: String,
    pub pack_id: String,
    pub version: Option<String>,
    /// Whether the installed version matches the binding's current target.
    /// `true` when the target could not be resolved (no scary outdated note).
    pub up_to_date: bool,
}

/// Join-flow preview (YAP §7 进服分流): what a server requires before a
/// player can join — either its bound pack (`has_pack`, with feature
/// catalog for opt-in) or just a game version (pure/vanilla servers).
/// `required_version` drives the local-instance match and the
/// download-vanilla fallback in the join modal.
#[derive(Serialize, Clone, Debug)]
pub struct YmclJoinPreview {
    pub available: bool,
    pub reason: Option<String>,
    pub server_id: Option<String>,
    pub server_name: Option<String>,
    pub mc_address: Option<String>,
    pub status: Option<String>,
    pub has_pack: bool,
    pub pack_id: Option<String>,
    pub channel: Option<String>,
    pub target_version: Option<String>,
    pub required_version: Option<String>,
    pub season_id: Option<String>,
    pub season_name: Option<String>,
    pub features: Vec<super::manifest::MipFeature>,
    /// Vanilla-enhanced pack the player may optionally download instead of
    /// pure vanilla (YAP §7 原版增强包); set only on `!has_pack` servers
    /// whose binding carries `optionalPackId` with a resolvable version.
    pub optional_pack_id: Option<String>,
    pub optional_target_version: Option<String>,
    pub optional_features: Vec<super::manifest::MipFeature>,
    /// Local instance already holding this server's bound pack. `None` when
    /// the server has no required pack or no local instance carries it.
    pub installed: Option<YmclInstalledPack>,
    /// Loopback address to launch against when the domain offers the
    /// direct-connect face for this server (YAP §6.12). `None` keeps the
    /// plain `mc_address`: the face is optional and never blocks a join.
    pub launch_address: Option<String>,
}

fn join_unavailable(reason: String) -> YmclJoinPreview {
    YmclJoinPreview {
        available: false,
        reason: Some(reason),
        server_id: None,
        server_name: None,
        mc_address: None,
        status: None,
        has_pack: false,
        pack_id: None,
        channel: None,
        target_version: None,
        required_version: None,
        season_id: None,
        season_name: None,
        features: Vec::new(),
        optional_pack_id: None,
        optional_target_version: None,
        optional_features: Vec::new(),
        installed: None,
        launch_address: None,
    }
}

/// Scans local instances for one holding the server's current bound pack.
/// The instance's `.pack-state.json` pack id must equal the binding's pack
/// id — a same-server instance carrying a *previous season's* pack is not
/// recognized (MIP B.3: season switch prompts reinstall, no silent reuse).
/// Prefers the instance recorded against this server, then the most
/// recently modified one. Errors degrade to `None` (the modal just offers
/// a fresh install).
async fn find_installed_instance(
    state: &State,
    server_id: &str,
    pack_id: &str,
    target_version: Option<&str>,
    allow_unbound: bool,
) -> Option<YmclInstalledPack> {
    let instances = match crate::state::list_instances(&state.pool).await {
        Ok(instances) => instances,
        Err(error) => {
            tracing::warn!("MIP join: instance scan failed: {error}");
            return None;
        }
    };
    let mut candidates: Vec<(
        bool,
        chrono::DateTime<chrono::Utc>,
        String,
        String,
    )> = Vec::new();
    for metadata in instances {
        let dir =
            match crate::api::instance::get_full_path(&metadata.instance.id)
                .await
            {
                Ok(dir) => dir,
                Err(_) => continue,
            };
        let pack_state = match state::load(&dir).await {
            Ok(Some(pack_state)) => pack_state,
            _ => continue,
        };
        if pack_state.pack_id != pack_id {
            continue;
        }
        let this_server = pack_state
            .binding
            .as_ref()
            .is_some_and(|binding| binding.server_id == server_id);
        if !this_server && (pack_state.binding.is_some() || !allow_unbound) {
            continue;
        }
        candidates.push((
            this_server,
            metadata.instance.modified,
            metadata.instance.id.clone(),
            pack_state.version,
        ));
    }
    candidates
        .into_iter()
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(_, _, instance_id, version)| {
            let up_to_date =
                target_version.is_none_or(|target| target == version.as_str());
            YmclInstalledPack {
                instance_id,
                pack_id: pack_id.to_string(),
                version: (!version.is_empty()).then_some(version),
                up_to_date,
            }
        })
}

/// Previews the join requirements of a domain server.
/// Resolves the vanilla-enhanced (optional) pack binding to its target
/// version and feature catalog. Errors here degrade the join modal to the
/// two-option flow — the caller logs and continues.
async fn load_optional_pack(
    state: &State,
    mip_base: &str,
    optional_pack_id: &str,
    binding: &MipPackBinding,
) -> crate::Result<(String, Vec<super::manifest::MipFeature>)> {
    let versions_value =
        fetch_json(state, &versions_url(mip_base, optional_pack_id)).await?;
    let versions: Vec<MipVersionEntry> = serde_json::from_value(
        versions_value
            .get("versions")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let target = resolve_target_version(
        &versions,
        binding.optional_channel.as_deref(),
        binding.optional_pinned_version.as_deref(),
    )
    .ok_or_else(|| {
        crate::ErrorKind::OtherError(format!(
            "optional pack {optional_pack_id} has no version for its channel"
        ))
    })?;
    let manifest_value =
        fetch_json(state, &manifest_url(mip_base, optional_pack_id, target))
            .await?;
    let manifest: MipManifest = serde_json::from_value(manifest_value)?;
    manifest.validate()?;
    Ok((target.to_string(), manifest.features))
}

pub async fn join_preview(
    server_id: Option<&str>,
) -> crate::Result<YmclJoinPreview> {
    let state = State::get().await?;
    let Some(mip_base) = resolve_mip_base(&state).await? else {
        return Ok(join_unavailable("请先在顶栏选择一个域".to_string()));
    };
    let servers_value = fetch_json(&state, &servers_url(&mip_base)).await?;
    let servers: Vec<MipServerBinding> = serde_json::from_value(
        servers_value
            .get("servers")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![])),
    )?;
    let server = match server_id {
        Some(id) => servers.iter().find(|server| server.server_id == id),
        None => servers.first(),
    };
    let Some(server) = server else {
        return Ok(join_unavailable(
            if server_id.is_none() {
                "当前域没有可加入的服务器"
            } else {
                "未找到该服务器"
            }
            .to_string(),
        ));
    };
    let binding = server.binding.clone().unwrap_or_default();
    let has_pack = !binding.pack_id.is_empty();
    let mut preview = YmclJoinPreview {
        available: true,
        reason: None,
        server_id: Some(server.server_id.clone()),
        server_name: server.name.clone(),
        mc_address: server.mc_address.clone(),
        status: server.status.clone(),
        has_pack,
        pack_id: if has_pack {
            Some(binding.pack_id.clone())
        } else {
            None
        },
        channel: binding.channel.clone(),
        target_version: None,
        required_version: binding.mc_version.clone(),
        season_id: server
            .current_season
            .as_ref()
            .and_then(|season| season.season_id.clone()),
        season_name: server
            .current_season
            .as_ref()
            .and_then(|season| season.name.clone()),
        features: Vec::new(),
        optional_pack_id: None,
        optional_target_version: None,
        optional_features: Vec::new(),
        installed: None,
        launch_address: None,
    };
    // 直连入口（YAP §6.12）：域为这台服务器提供了 P2P 实例时，玩家侧的
    // 实际连接地址换成 sidecar 的本地回环口；失败/不可用一律回退公网地址。
    if let Some(p2p_instance_id) = server
        .p2p_instance_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        && let Some(endpoint) =
            crate::api::ymcl::p2p::launch_endpoint(p2p_instance_id).await
    {
        preview.launch_address = Some(endpoint.address);
    }
    if has_pack {
        let versions_value =
            fetch_json(&state, &versions_url(&mip_base, &binding.pack_id))
                .await?;
        let versions: Vec<MipVersionEntry> = serde_json::from_value(
            versions_value
                .get("versions")
                .cloned()
                .unwrap_or(serde_json::Value::Array(vec![])),
        )?;
        if let Some(target) = resolve_target_version(
            &versions,
            binding.channel.as_deref(),
            binding.pinned_version.as_deref(),
        ) {
            preview.target_version = Some(target.to_string());
            let manifest_value = fetch_json(
                &state,
                &manifest_url(&mip_base, &binding.pack_id, target),
            )
            .await?;
            let manifest: MipManifest = serde_json::from_value(manifest_value)?;
            manifest.validate()?;
            preview.required_version = manifest
                .game
                .as_ref()
                .and_then(|game| game.minecraft.clone())
                // 存量包（game 透传上线前入库）的兜底：绑定上的 mcVersion。
                .or(binding.mc_version.clone());
            preview.features = manifest.features;
        } else {
            preview.available = false;
            preview.reason = Some(
                "该服的整合包或指定渠道暂无可用版本，请联系管理员。"
                    .to_string(),
            );
        }
    }
    if !preview.has_pack
        && let Some(optional_pack_id) = binding
            .optional_pack_id
            .as_ref()
            .filter(|id| !id.is_empty())
    {
        // 原版增强包：纯原版服给玩家的第三个下载选择（YAP §7 进服分流）。
        // 它只是可选项：解析/校验失败（接口瞬断、版本被清空）一律降级为
        // 两选一并留日志——不能让增强包的问题挡住进服本身。
        match load_optional_pack(&state, &mip_base, optional_pack_id, &binding)
            .await
        {
            Ok((target, features)) => {
                preview.optional_pack_id = Some(optional_pack_id.clone());
                preview.optional_target_version = Some(target.to_string());
                preview.optional_features = features;
            }
            Err(error) => {
                tracing::warn!(
                    server_id = %server.server_id,
                    optional_pack_id = %optional_pack_id,
                    error = %error,
                    "Optional (vanilla-enhanced) pack binding is not resolvable; hiding the third join option"
                );
            }
        }
    }
    if preview.available
        && preview.has_pack
        && let Some(pack_id) = preview.pack_id.clone()
    {
        // 本地已装识别（YAP §7 选定即启动）：绑定包的持有者可直接进服，
        // 版本落后由 run.rs 的 pre_launch_update 在启动前权威补齐。
        preview.installed = find_installed_instance(
            &state,
            &server.server_id,
            &pack_id,
            preview.target_version.as_deref(),
            find_bound_server(&servers, &pack_id, None).is_some(),
        )
        .await;
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {

    mod ticket_refresh {
        use super::super::*;
        use crate::api::ymcl::mip::manifest::{
            MipFileEntry, MipManifest, MipSource,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn ticketed(ticket: &str) -> Vec<MipSource> {
            vec![MipSource {
                source_type: "cas".into(),
                url: Some(format!(
                    "https://site.test/api/plugins/ymcl-adapter/mip/objects/abc?ticket={ticket}"
                )),
            }]
        }

        fn file(sources: Vec<MipSource>) -> MipFileEntry {
            MipFileEntry {
                path: "mods/ours.jar".into(),
                sha512: "ABC".into(),
                size: None,
                policy: "managed".into(),
                feature: None,
                moved_from: None,
                sources,
            }
        }

        fn manifest_with(sources: Vec<MipSource>) -> MipManifest {
            MipManifest {
                format_version: 1,
                pack_id: "p".into(),
                version: "2".into(),
                parent: None,
                channel: None,
                game: None,
                features: Vec::new(),
                files: vec![file(sources)],
            }
        }

        fn only_fresh_ticket(sources: &[MipSource]) -> crate::Result<Vec<u8>> {
            if sources[0].url.as_deref().unwrap().ends_with("ticket=new") {
                Ok(b"bytes".to_vec())
            } else {
                Err(crate::ErrorKind::OtherError("401".into()).into())
            }
        }

        #[tokio::test]
        async fn expired_ticket_is_refreshed_once_and_reused_for_later_files() {
            let refresh = TicketRefresh::default();
            let refetches = AtomicUsize::new(0);
            let entry = file(ticketed("old"));
            for _ in 0..3 {
                let bytes = fetch_with_ticket_refresh(
                    &entry,
                    &refresh,
                    |sources| async move { only_fresh_ticket(&sources) },
                    || {
                        refetches.fetch_add(1, Ordering::SeqCst);
                        async { Ok(manifest_with(ticketed("new"))) }
                    },
                )
                .await
                .unwrap();
                assert_eq!(bytes, b"bytes");
            }
            assert_eq!(
                refetches.load(Ordering::SeqCst),
                1,
                "later files reuse the fresh ticket"
            );
        }

        #[tokio::test]
        async fn refresh_is_bounded_and_skipped_without_tickets() {
            let refresh = TicketRefresh::default();
            let refetches = AtomicUsize::new(0);
            let entry = file(ticketed("old"));
            for _ in 0..(MAX_TICKET_REFRESHES + 3) {
                let result = fetch_with_ticket_refresh(
                    &entry,
                    &refresh,
                    |_sources| async {
                        Err::<Vec<u8>, _>(crate::Error::from(
                            crate::ErrorKind::OtherError("down".into()),
                        ))
                    },
                    || {
                        refetches.fetch_add(1, Ordering::SeqCst);
                        async { Ok(manifest_with(ticketed("still-bad"))) }
                    },
                )
                .await;
                assert!(result.is_err());
            }
            assert_eq!(
                refetches.load(Ordering::SeqCst),
                MAX_TICKET_REFRESHES as usize
            );

            let plain = TicketRefresh::default();
            let public = file(vec![MipSource {
                source_type: "http".into(),
                url: Some("https://cdn.test/x.jar".into()),
            }]);
            let result = fetch_with_ticket_refresh(
                &public,
                &plain,
                |_sources| async {
                    Err::<Vec<u8>, _>(crate::Error::from(
                        crate::ErrorKind::OtherError("404".into()),
                    ))
                },
                || async { panic!("public sources never refresh tickets") },
            )
            .await;
            assert!(result.is_err());
        }
    }
    use super::*;
    use crate::api::ymcl::mip::manifest::{MipFileEntry, MipSource};

    #[test]
    fn server_pack_selection_keeps_server_and_channel_isolated() {
        let servers: Vec<MipServerBinding> =
            serde_json::from_value(serde_json::json!([
                {"serverId":"a","binding":{"packId":"a-pack"}},
                {"serverId":"b","binding":{"packId":"b-pack"}}
            ]))
            .unwrap();
        assert!(find_bound_server(&servers, "a-pack", Some("b")).is_none());
        assert!(
            find_bound_server(&servers, "a-pack", Some("removed")).is_none()
        );
        assert_eq!(find_bound_server(&servers, "a-pack", None).unwrap().0, "a");
        let versions: Vec<MipVersionEntry> = serde_json::from_value(serde_json::json!([
            {"version":"3", "channel":"beta"}, {"version":"2"}, {"version":"1", "channel":"stable"}
        ])).unwrap();
        assert_eq!(
            resolve_target_version(&versions, Some("stable"), None),
            Some("2")
        );
        assert_eq!(
            resolve_target_version(&versions, Some("stable"), Some("1")),
            Some("1")
        );
        assert_eq!(
            resolve_target_version(&versions, Some("stable"), Some("3")),
            None
        );
        assert_eq!(
            resolve_target_version(&versions, Some("nightly"), None),
            None
        );
    }

    fn entry(sha512: &str) -> MipFileEntry {
        MipFileEntry {
            path: "mods/a.jar".to_string(),
            sha512: sha512.to_string(),
            size: None,
            policy: "managed".to_string(),
            feature: None,
            moved_from: None,
            sources: Vec::new(),
        }
    }

    #[test]
    fn cas_source_prefers_advertised_mip_base() {
        let entry = entry("abc123");
        let source = MipSource {
            source_type: "cas".to_string(),
            url: Some("http://localhost:9002/mip/objects/abc123".to_string()),
        };
        let urls = candidate_object_urls(
            &source,
            &entry,
            Some("http://localhost:9002/api/plugins/ymcl-adapter/mip"),
        );
        assert_eq!(
            urls,
            vec![
                "http://localhost:9002/api/plugins/ymcl-adapter/mip/objects/abc123"
                    .to_string(),
                "http://localhost:9002/mip/objects/abc123".to_string(),
            ]
        );
    }

    #[test]
    fn gateway_ticket_is_carried_to_the_advertised_mip_base() {
        let entry = entry("abc123");
        let source = MipSource {
            source_type: "cas".to_string(),
            url: Some(
                "http://localhost:9002/api/plugins/ymcl-adapter/mip/objects/abc123?ticket=t0k"
                    .to_string(),
            ),
        };
        let urls = candidate_object_urls(
            &source,
            &entry,
            Some("http://localhost:9002/api/plugins/ymcl-adapter/mip"),
        );
        assert_eq!(
            urls,
            vec![
                "http://localhost:9002/api/plugins/ymcl-adapter/mip/objects/abc123?ticket=t0k"
                    .to_string()
            ]
        );
    }

    #[test]
    fn http_cdn_source_is_kept_as_is() {
        let entry = entry("abc123");
        let source = MipSource {
            source_type: "http".to_string(),
            url: Some("https://edge.forgecdn.net/files/1/2/a.jar".to_string()),
        };
        let urls = candidate_object_urls(
            &source,
            &entry,
            Some("http://localhost:9002/api/plugins/ymcl-adapter/mip"),
        );
        assert_eq!(
            urls,
            vec!["https://edge.forgecdn.net/files/1/2/a.jar".to_string()]
        );
    }

    #[test]
    fn html_spa_shell_is_detected_as_error_page() {
        assert!(looks_like_error_page(b"<!DOCTYPE html>\n<html>"));
        assert!(looks_like_error_page(b"  <html lang=\"en\">"));
        assert!(!looks_like_error_page(b"PK\x03\x04jar-bytes"));
        assert!(!looks_like_error_page(b"{\"code\":404}"));
    }

    fn write_file(root: &std::path::Path, relative: &str, bytes: &[u8]) {
        let path =
            root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn scan_hashes_pack_content_and_prunes_game_runtime_paths() {
        let instance = tempfile::TempDir::new().unwrap();
        let root = instance.path();
        // Publishable content, including a file larger than one read buffer
        // (the hash pass streams instead of loading whole files) and one
        // nested under a name that is only pruned at the top level.
        let big: Vec<u8> =
            (0..(3 << 20)).map(|index| (index % 251) as u8).collect();
        write_file(root, "mods/a.jar", b"mod-a");
        write_file(root, "mods/b.jar", b"mod-b");
        write_file(root, "mods/big.jar", &big);
        write_file(root, "config/deep/nested/c.toml", b"deep = true");
        write_file(
            root,
            "resourcepacks/MyPack/assets/minecraft/x.png",
            b"nested-assets-stay",
        );
        // Launcher-owned game runtime, player-side and bookkeeping paths.
        write_file(root, "assets/objects/ab/cdef", b"vanilla-asset");
        write_file(root, "libraries/net/foo/1.0/foo.jar", b"vanilla-lib");
        write_file(root, "versions/1.21/client.jar", b"vanilla-client");
        write_file(root, "logs/latest.log", b"log-line");
        write_file(root, "saves/world/level.dat", b"save-data");
        write_file(root, super::super::state::STATE_FILE_NAME, b"{}");
        write_file(root, super::super::state::HASH_CACHE_FILE_NAME, b"{}");

        let hashes = scan_local_hashes(root).unwrap();

        let mut paths: Vec<&str> = hashes.keys().map(String::as_str).collect();
        paths.sort();
        assert_eq!(
            paths,
            vec![
                "config/deep/nested/c.toml",
                "mods/a.jar",
                "mods/b.jar",
                "mods/big.jar",
                "resourcepacks/MyPack/assets/minecraft/x.png",
            ]
        );
        assert_eq!(
            hashes["mods/a.jar"],
            super::super::apply::sha512_hex(b"mod-a")
        );
        assert_eq!(
            hashes["mods/big.jar"],
            super::super::apply::sha512_hex(&big)
        );
    }

    #[test]
    fn cached_scan_reuses_matches_and_refreshes_what_changed() {
        let instance = tempfile::TempDir::new().unwrap();
        let root = instance.path();
        write_file(root, "mods/a.jar", b"first");
        write_file(root, "mods/b.jar", b"second");

        let first = scan_local_hashes_cached(root).unwrap();
        assert_eq!(
            first["mods/a.jar"],
            super::super::apply::sha512_hex(b"first")
        );
        assert!(
            root.join(super::super::state::HASH_CACHE_FILE_NAME)
                .is_file()
        );

        // Unchanged files keep their cached digests on the next scan.
        let second = scan_local_hashes_cached(root).unwrap();
        assert_eq!(second, first);

        // Changed content is re-hashed…
        write_file(root, "mods/a.jar", b"third-and-longer");
        let third = scan_local_hashes_cached(root).unwrap();
        assert_eq!(
            third["mods/a.jar"],
            super::super::apply::sha512_hex(b"third-and-longer")
        );
        assert_eq!(third["mods/b.jar"], second["mods/b.jar"]);

        // …and deleted files drop out of the index and the cache.
        std::fs::remove_file(root.join("mods").join("b.jar")).unwrap();
        let fourth = scan_local_hashes_cached(root).unwrap();
        assert!(!fourth.contains_key("mods/b.jar"));
        let cache: std::collections::BTreeMap<String, super::HashCacheEntry> =
            serde_json::from_slice(
                &std::fs::read(
                    root.join(super::super::state::HASH_CACHE_FILE_NAME),
                )
                .unwrap(),
            )
            .unwrap();
        assert!(!cache.contains_key("mods/b.jar"));
        assert!(cache.contains_key("mods/a.jar"));
    }

    #[test]
    fn scan_stays_correct_across_more_files_than_workers() {
        let instance = tempfile::TempDir::new().unwrap();
        let root = instance.path();
        let mut expected = HashMap::new();
        for index in 0..(SCAN_HASH_WORKERS * 5) {
            let relative = format!("mods/pack-{index}.jar");
            let bytes = format!("payload-{index}").into_bytes();
            write_file(root, &relative, &bytes);
            expected.insert(relative, super::super::apply::sha512_hex(&bytes));
        }
        let hashes = scan_local_hashes(root).unwrap();
        assert_eq!(hashes, expected);

        // The same walk through the cache must reproduce the digests exactly.
        assert_eq!(scan_local_hashes_cached(root).unwrap(), expected);
    }
}
