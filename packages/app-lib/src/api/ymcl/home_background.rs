//! Player-chosen home backgrounds. Picked files are copied into the launcher
//! data directory, so the home page never reads the original location.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Largest accepted background image.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Largest accepted background video.
pub const MAX_VIDEO_BYTES: u64 = 200 * 1024 * 1024;
const FOLDER_NAME: &str = "ymcl-home-background";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundKind {
    Image,
    Video,
}

impl BackgroundKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    fn limit(self) -> u64 {
        match self {
            Self::Image => MAX_IMAGE_BYTES,
            Self::Video => MAX_VIDEO_BYTES,
        }
    }
}

/// A background copied into the launcher. `name` is what the frontend keeps;
/// `path` is only valid until the launcher directory moves.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomBackground {
    pub kind: BackgroundKind,
    pub name: String,
    pub path: String,
    pub size: u64,
}

fn rejected(message: &str) -> crate::Error {
    crate::ErrorKind::InputError(message.to_string()).into()
}

/// The launcher's background folder.
pub async fn background_dir() -> crate::Result<PathBuf> {
    let state = crate::State::get().await?;
    Ok(state.directories.config_dir.join(FOLDER_NAME))
}

fn extension_for(
    kind: BackgroundKind,
    path: &Path,
) -> crate::Result<&'static str> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match (kind, extension.as_str()) {
        (BackgroundKind::Image, "png") => Ok("png"),
        (BackgroundKind::Image, "jpg" | "jpeg") => Ok("jpg"),
        (BackgroundKind::Image, "webp") => Ok("webp"),
        (BackgroundKind::Video, "mp4" | "m4v") => Ok("mp4"),
        (BackgroundKind::Video, "webm") => Ok("webm"),
        (BackgroundKind::Image, _) => {
            Err(rejected("背景图片仅支持 PNG、JPG 或 WebP 格式"))
        }
        (BackgroundKind::Video, _) => {
            Err(rejected("背景视频仅支持 MP4 或 WebM 格式"))
        }
    }
}

/// Checks the file signature so a renamed file is refused before it is copied.
fn content_matches(extension: &str, head: &[u8]) -> bool {
    match extension {
        "png" => head.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" => head.starts_with(&[0xFF, 0xD8, 0xFF]),
        "webp" => {
            head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP"
        }
        "mp4" => head.len() >= 8 && &head[4..8] == b"ftyp",
        "webm" => head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]),
        _ => false,
    }
}

/// True for names produced by [`import_into`]; anything else is never served.
pub fn is_background_name(name: &str) -> bool {
    let Some((stem, extension)) = name.split_once('.') else {
        return false;
    };
    let Some((prefix, hash)) = stem.split_once('-') else {
        return false;
    };
    let valid_extension = match prefix {
        "image" => matches!(extension, "png" | "jpg" | "webp"),
        "video" => matches!(extension, "mp4" | "webm"),
        _ => false,
    };
    valid_extension
        && hash.len() == 16
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn too_large(kind: BackgroundKind) -> crate::Error {
    rejected(match kind {
        BackgroundKind::Image => "背景图片不能超过 20 MB",
        BackgroundKind::Video => "背景视频不能超过 200 MB",
    })
}

async fn import_into(
    dir: &Path,
    source: &Path,
    kind: BackgroundKind,
) -> crate::Result<CustomBackground> {
    let extension = extension_for(kind, source)?;
    let metadata = tokio::fs::metadata(source)
        .await
        .map_err(|_| rejected("无法读取所选文件"))?;
    if !metadata.is_file() {
        return Err(rejected("请选择一个文件"));
    }
    if metadata.len() == 0 {
        return Err(rejected("所选文件是空的"));
    }
    if metadata.len() > kind.limit() {
        return Err(too_large(kind));
    }
    let mut input = tokio::fs::File::open(source)
        .await
        .map_err(|_| rejected("无法读取所选文件"))?;
    let mut head = [0_u8; 16];
    let mut filled = 0;
    while filled < head.len() {
        let read = input.read(&mut head[filled..]).await?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    if !content_matches(extension, &head[..filled]) {
        return Err(rejected("文件内容与扩展名不符，可能已损坏或不是所选格式"));
    }

    tokio::fs::create_dir_all(dir).await?;
    let temporary = tempfile::NamedTempFile::new_in(dir)?;
    let mut output = tokio::fs::File::from_std(temporary.reopen()?);
    let mut hash = Sha256::new();
    hash.update(&head[..filled]);
    output.write_all(&head[..filled]).await?;
    let mut size = filled as u64;
    let mut buffer = vec![0_u8; 256 * 1024];
    loop {
        let read = input.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        size += read as u64;
        if size > kind.limit() {
            return Err(too_large(kind));
        }
        hash.update(&buffer[..read]);
        output.write_all(&buffer[..read]).await?;
    }
    output.flush().await?;
    drop(output);

    let digest = format!("{:x}", hash.finalize());
    let name = format!("{}-{}.{extension}", kind.prefix(), &digest[..16]);
    let path = dir.join(&name);
    let destination = path.clone();
    tokio::task::spawn_blocking(move || {
        temporary.persist(destination).map_err(|err| err.error)
    })
    .await??;
    prune(dir, Some(kind), Some(&name)).await?;
    Ok(CustomBackground {
        kind,
        name,
        path: path.to_string_lossy().to_string(),
        size,
    })
}

/// Removes earlier copies of `kind` (every kind when `None`) except `keep`.
async fn prune(
    dir: &Path,
    kind: Option<BackgroundKind>,
    keep: Option<&str>,
) -> std::io::Result<()> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let stale_temporary = name.starts_with(".tmp");
        let matches_kind = is_background_name(&name)
            && kind.is_none_or(|kind| name.starts_with(kind.prefix()));
        if entry.file_type().await?.is_file()
            && (stale_temporary || matches_kind)
            && keep != Some(name.as_ref())
        {
            tokio::fs::remove_file(entry.path()).await?;
        }
    }
    Ok(())
}

async fn resolve_in(dir: &Path, name: &str) -> Option<PathBuf> {
    if !is_background_name(name) {
        return None;
    }
    let path = dir.join(name);
    tokio::fs::metadata(&path)
        .await
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|_| path)
}

/// Copies a picked file into the launcher after checking format and size.
pub async fn import(
    source: &str,
    kind: BackgroundKind,
) -> crate::Result<CustomBackground> {
    import_into(&background_dir().await?, Path::new(source), kind).await
}

/// The current path of an imported background, or `None` when it is gone.
pub async fn resolve(name: &str) -> crate::Result<Option<String>> {
    Ok(resolve_in(&background_dir().await?, name)
        .await
        .map(|path| path.to_string_lossy().to_string()))
}

/// Deletes every imported background ("restore defaults").
pub async fn clear() -> crate::Result<()> {
    prune(&background_dir().await?, None, None).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MP4: &[u8] = b"\0\0\0\x18ftypisom\0\0\0\0";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    async fn source(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        tokio::fs::write(&path, bytes).await.unwrap();
        path
    }

    #[tokio::test]
    async fn imports_copy_into_the_folder_and_replace_the_previous_file() {
        let picked = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let first =
            source(picked.path(), "Clip.MP4", &[MP4, b"one"].concat()).await;
        let imported = import_into(store.path(), &first, BackgroundKind::Video)
            .await
            .unwrap();
        assert!(is_background_name(&imported.name));
        assert!(imported.name.starts_with("video-"));
        assert!(imported.name.ends_with(".mp4"));
        assert_eq!(imported.size, (MP4.len() + 3) as u64);
        tokio::fs::remove_file(&first).await.unwrap();
        assert_eq!(
            resolve_in(store.path(), &imported.name).await,
            Some(store.path().join(&imported.name))
        );

        let image = source(picked.path(), "a.png", PNG).await;
        let image = import_into(store.path(), &image, BackgroundKind::Image)
            .await
            .unwrap();
        let second =
            source(picked.path(), "b.webm", b"\x1a\x45\xdf\xa3webm").await;
        let replaced =
            import_into(store.path(), &second, BackgroundKind::Video)
                .await
                .unwrap();
        assert!(resolve_in(store.path(), &imported.name).await.is_none());
        assert!(resolve_in(store.path(), &replaced.name).await.is_some());
        assert!(resolve_in(store.path(), &image.name).await.is_some());

        prune(store.path(), None, None).await.unwrap();
        assert!(resolve_in(store.path(), &image.name).await.is_none());
        assert!(resolve_in(store.path(), &replaced.name).await.is_none());
    }

    #[tokio::test]
    async fn refuses_wrong_formats_disguised_and_empty_files() {
        let picked = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        for (name, bytes, kind) in [
            ("a.gif", b"GIF89a".as_slice(), BackgroundKind::Image),
            ("a.mov", MP4, BackgroundKind::Video),
            ("a.mp4", PNG, BackgroundKind::Image),
            ("fake.png", b"<html>".as_slice(), BackgroundKind::Image),
            (
                "fake.mp4",
                b"<html>hello</html>".as_slice(),
                BackgroundKind::Video,
            ),
            ("empty.png", b"".as_slice(), BackgroundKind::Image),
        ] {
            let path = source(picked.path(), name, bytes).await;
            assert!(
                import_into(store.path(), &path, kind).await.is_err(),
                "{name}"
            );
        }
        let missing = picked.path().join("missing.png");
        assert!(
            import_into(store.path(), &missing, BackgroundKind::Image)
                .await
                .is_err()
        );
        let mut entries = tokio::fs::read_dir(store.path()).await.unwrap();
        assert!(entries.next_entry().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn refuses_files_over_the_limit() {
        let picked = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let path = picked.path().join("big.png");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_IMAGE_BYTES + 1).unwrap();
        let error = import_into(store.path(), &path, BackgroundKind::Image)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("20 MB"));
    }

    #[test]
    fn only_generated_names_are_served() {
        assert!(is_background_name("image-0123456789abcdef.png"));
        assert!(is_background_name("video-0123456789abcdef.webm"));
        for name in [
            "../image-0123456789abcdef.png",
            "image-0123456789abcdef.mp4",
            "video-0123456789ABCDEF.mp4",
            "video-0123.mp4",
            "other-0123456789abcdef.png",
            "image-0123456789abcdef.png/..",
        ] {
            assert!(!is_background_name(name), "{name}");
        }
    }
}
