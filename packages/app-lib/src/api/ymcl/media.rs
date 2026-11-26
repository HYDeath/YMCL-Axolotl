//! Local cache for domain home media (key art, per-server backgrounds and
//! videos). Each URL is downloaded once and served from disk afterwards, so a
//! home that stays open or is reopened does not stream the same video again.
//! Domains publish changed media under a new URL, so the URL is the cache key;
//! the oldest files are evicted once the cache grows past its budget.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::State;
use crate::util::fetch::fetch_advanced;

const MEDIA_DIR: &str = "ymcl-media";
const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

fn media_dir(state: &State) -> PathBuf {
    state.directories.caches_dir().join(MEDIA_DIR)
}

/// Cache key: the first 32 hex characters of the URL's SHA-256.
pub fn cache_key(url: &str) -> String {
    Sha256::digest(url.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// File extension from the content's magic bytes; domain uploads often have
/// no extension in the URL (`/api/files/{id}/content`).
pub fn sniff_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        if &bytes[8..12] == b"avif" || &bytes[8..12] == b"avis" {
            Some("avif")
        } else {
            Some("mp4")
        }
    } else if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        Some("webm")
    } else {
        None
    }
}

fn validate_url(url: &str) -> crate::Result<()> {
    let parsed = reqwest::Url::parse(url).map_err(|_| {
        crate::ErrorKind::OtherError("Media URL is not valid".to_string())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(crate::ErrorKind::OtherError(
            "Only http(s) media can be cached".to_string(),
        )
        .into());
    }
    Ok(())
}

async fn find_cached(dir: &Path, key: &str) -> Option<PathBuf> {
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let prefix = format!("{key}.");
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && !name.ends_with(".part") {
            if let Ok(meta) = entry.metadata().await {
                if meta.len() > 0 {
                    return Some(entry.path());
                }
            }
        }
    }
    None
}

/// Removes the least recently written files until the cache fits its budget.
async fn prune(dir: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    let mut files = Vec::new();
    let mut total = 0u64;
    while let Ok(Some(entry)) = entries.next_entry().await {
        if let Ok(meta) = entry.metadata().await {
            if meta.is_file() {
                total += meta.len();
                let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                files.push((modified, meta.len(), entry.path()));
            }
        }
    }
    if total <= MAX_TOTAL_BYTES {
        return;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total <= MAX_TOTAL_BYTES {
            break;
        }
        if path == keep {
            continue;
        }
        if tokio::fs::remove_file(&path).await.is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Returns the local path of a cached media file, downloading it on first use.
pub async fn cache_media(url: &str) -> crate::Result<PathBuf> {
    validate_url(url)?;
    let state = State::get().await?;
    let dir = media_dir(&state);
    let key = cache_key(url);
    if let Some(path) = find_cached(&dir, &key).await {
        return Ok(path);
    }
    tokio::fs::create_dir_all(&dir).await?;
    let bytes = fetch_advanced(
        reqwest::Method::GET,
        url,
        None,
        None,
        None,
        None,
        None,
        None,
        &state.api_semaphore,
        &state.pool,
    )
    .await?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(crate::ErrorKind::OtherError(
            "Media file is too large to cache".to_string(),
        )
        .into());
    }
    let extension = sniff_extension(&bytes).ok_or_else(|| {
        crate::ErrorKind::OtherError("Media is not a supported image or video".to_string())
    })?;
    let path = dir.join(format!("{key}.{extension}"));
    let partial = dir.join(format!("{key}.{extension}.part"));
    tokio::fs::write(&partial, &bytes).await?;
    tokio::fs::rename(&partial, &path).await?;
    prune(&dir, &path).await;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_common_image_and_video_formats() {
        assert_eq!(sniff_extension(&[0x89, b'P', b'N', b'G', 0x0D]), Some("png"));
        assert_eq!(sniff_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(sniff_extension(b"GIF89a"), Some("gif"));
        assert_eq!(sniff_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff_extension(b"\0\0\0\x20ftypisom\0\0"), Some("mp4"));
        assert_eq!(sniff_extension(b"\0\0\0\x1cftypavif\0\0"), Some("avif"));
        assert_eq!(sniff_extension(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F]), Some("webm"));
        assert_eq!(sniff_extension(b"<!doctype html>"), None);
    }

    #[test]
    fn cache_key_is_stable_and_url_specific() {
        let a = cache_key("https://yg.example/api/files/1/content");
        assert_eq!(a.len(), 32);
        assert_eq!(a, cache_key("https://yg.example/api/files/1/content"));
        assert_ne!(a, cache_key("https://yg.example/api/files/2/content"));
    }

    #[test]
    fn only_http_urls_are_accepted() {
        assert!(validate_url("https://yg.example/a.mp4").is_ok());
        assert!(validate_url("http://110.42.62.221:18000/api/files/1/content").is_ok());
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("not a url").is_err());
    }
}
