//! Apply pipeline (MIP WF-5 steps 7-9): materializes an [`UpdatePlan`]
//! against an instance directory.
//!
//! Required objects are verified before the instance is changed. A complete
//! undo journal remains available until files and pack state are committed.

use async_trait::async_trait;
use sha2::{Digest, Sha512};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::event::LoadingBarId;
use crate::event::LoadingBarType;
use crate::event::emit::{emit_loading, init_loading};

use super::diff::{ChangeAction, UpdatePlan};
use super::manifest::{MipFileEntry, MipManifest};
use super::state::{MipJavaConstraint, MipPackState};

pub const STAGING_DIR_NAME: &str = ".pack-staging";
pub const BACKUP_DIR_NAME: &str = ".pack-backup";
pub const PACK_NEW_SUFFIX: &str = ".pack-new";
/// Verified objects kept across failed apply attempts (`<sha512>` files), so
/// a slow update that fails midway (e.g. an expired download ticket) resumes
/// instead of starting from zero. Removed after a successful apply. Pack
/// paths can never reach it: `sanitize` rejects `.pack-*` path segments.
pub const OBJECT_CACHE_DIR_NAME: &str = ".pack-objects";

static APPLYING: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// True while any pack apply (download, backup or commit) is running. The
/// launcher refuses to exit or restart-to-update meanwhile.
pub fn pack_update_in_progress() -> bool {
    APPLYING.load(std::sync::atomic::Ordering::SeqCst) > 0
}

struct ApplyingGuard;

impl ApplyingGuard {
    fn enter() -> Self {
        APPLYING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self
    }
}

impl Drop for ApplyingGuard {
    fn drop(&mut self) {
        APPLYING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Source of pack objects. Production implementations download over HTTP
/// (MIP sources, CAS); tests use in-memory maps.
#[async_trait]
pub trait ObjectFetcher: Send + Sync {
    /// Fetches the bytes for a manifest entry, trying its sources in order.
    /// Implementations should verify sha512 per source and advance to the
    /// next source on mismatch. Returns `Err` when every source fails.
    async fn fetch(&self, entry: &MipFileEntry) -> crate::Result<Vec<u8>>;
}

pub(crate) fn sha512_hex(bytes: &[u8]) -> String {
    let digest = Sha512::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn verify_payload(
    bytes: &[u8],
    expected: &str,
    path: &str,
) -> crate::Result<()> {
    let actual = sha512_hex(bytes);
    if actual != expected.to_lowercase() {
        return Err(crate::ErrorKind::OtherError(format!(
            "Checksum mismatch for {path}: expected {expected}, got {actual}"
        ))
        .into());
    }
    Ok(())
}

/// A planned change that could not be applied because every object source
/// failed; the local file was kept when one already existed.
#[derive(Clone, Debug)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

pub struct ApplyOutcome {
    pub new_state: MipPackState,
    pub staged_files: usize,
    pub deleted_files: usize,
    pub skipped_files: Vec<SkippedFile>,
    /// Non-pack jars sharing a mod id with a pack mod, handled after commit.
    pub quarantine: super::quarantine::QuarantineReport,
}

/// Per-file progress reporter for the staging download loop, surfaced as a
/// standard pack-download loading bar (download toast + Downloads page) with
/// a `(done/total) path` message. Byte-weighted when the manifest carries
/// sizes; falls back to a flat per-file weight (and the mean known size for
/// unsized files) so the bar keeps moving either way.
pub struct ApplyProgress {
    bar: LoadingBarId,
    total: f64,
    finished: f64,
    byte_weighted: bool,
    avg_known: f64,
    count: usize,
    done: usize,
}

impl ApplyProgress {
    /// Creates the loading bar for one apply run; `None` when there is
    /// nothing to download or the event system is unavailable (tests, CLI).
    pub async fn create(
        instance_id: &str,
        pack_id: &str,
        target_version: &str,
        plan: &UpdatePlan,
        entry_by_path: &HashMap<String, MipFileEntry>,
    ) -> Option<Self> {
        if plan.changes.is_empty() {
            return None;
        }
        let known: Vec<u64> = plan
            .changes
            .iter()
            .filter_map(|change| {
                entry_by_path
                    .get(&change.path)
                    .and_then(|entry| entry.size)
                    .filter(|size| *size > 0)
            })
            .collect();
        let byte_weighted = !known.is_empty();
        let (total, avg_known) = if byte_weighted {
            let sum = known.iter().sum::<u64>() as f64;
            (sum, sum / known.len() as f64)
        } else {
            (plan.changes.len() as f64, 0.0)
        };
        let bar = init_loading(
            LoadingBarType::PackFileDownload {
                instance_id: instance_id.to_string(),
                pack_name: pack_id.to_string(),
                icon: None,
                pack_version: target_version.to_string(),
            },
            100.0,
            &format!("正在更新整合包 {pack_id} → {target_version}"),
        )
        .await
        .ok()?;
        Some(Self {
            bar,
            total,
            finished: 0.0,
            byte_weighted,
            avg_known,
            count: plan.changes.len(),
            done: 0,
        })
    }

    fn weight(&self, entry: Option<&MipFileEntry>) -> f64 {
        if !self.byte_weighted {
            return 1.0;
        }
        match entry.and_then(|entry| entry.size).filter(|size| *size > 0) {
            Some(size) => size as f64,
            None => self.avg_known,
        }
    }

    /// Records one planned change as processed (its download attempted).
    pub fn step(&mut self, path: &str, entry: Option<&MipFileEntry>) {
        self.done += 1;
        let weight = self.weight(entry);
        self.finished += weight;
        let _ = emit_loading(
            &self.bar,
            ((weight / self.total) * 100.0).max(0.0),
            Some(&format!("({}/{}) {}", self.done, self.count, path)),
        );
    }
}

/// Applies `plan` to `instance_dir`. `entry_by_path` maps each planned
/// change path to its target manifest entry. Files and state commit together. `progress`
/// receives one [`ApplyProgress::step`] per attempted change.
pub async fn apply_update<F>(
    instance_dir: &Path,
    base: &MipPackState,
    target: &MipManifest,
    plan: &UpdatePlan,
    entry_by_path: &HashMap<String, MipFileEntry>,
    fetcher: &F,
    selection: Option<Vec<String>>,
    mut progress: Option<&mut ApplyProgress>,
) -> crate::Result<ApplyOutcome>
where
    F: ObjectFetcher + ?Sized,
{
    target.validate()?;
    let _applying = ApplyingGuard::enter();

    let staging = instance_dir.join(STAGING_DIR_NAME);
    let backup = instance_dir.join(BACKUP_DIR_NAME);

    recover(instance_dir)?;
    tokio::fs::create_dir_all(&staging).await?;

    let stage_result = stage_all(
        instance_dir,
        &staging,
        base,
        target,
        plan,
        entry_by_path,
        fetcher,
        progress.as_deref_mut(),
    )
    .await;
    let skipped_files = match stage_result {
        Ok(skipped) => skipped,
        Err(error) => {
            tokio::fs::remove_dir_all(&staging).await.ok();
            return Err(error);
        }
    };

    let mut new_state =
        build_new_state(base, target, plan, entry_by_path, &skipped_files);
    if let Some(selection) = selection {
        new_state.selected_features = selection;
    }
    prepare_backup(instance_dir, plan, &skipped_files)?;
    let result = async {
        commit(instance_dir, &staging, plan, &skipped_files).await?;
        super::state::save(instance_dir, &new_state).await?;
        // Atomically retire the journal before deleting any of its contents.
        std::fs::rename(&backup, staging.join(".pack-originals"))?;
        Ok::<(), crate::Error>(())
    }
    .await;
    if let Err(error) = result {
        recover(instance_dir)?;
        return Err(error);
    }
    tokio::fs::remove_dir_all(&staging).await.ok();
    tokio::fs::remove_dir_all(instance_dir.join(OBJECT_CACHE_DIR_NAME))
        .await
        .ok();

    // Only the pack's version of each pack mod may load (user rule).
    let quarantine = super::quarantine::quarantine_after_pack_change(
        instance_dir,
        &new_state.files,
    )
    .await;

    Ok(ApplyOutcome {
        new_state,
        staged_files: plan.changes.len() - skipped_files.len(),
        deleted_files: plan.deletions.len(),
        skipped_files,
        quarantine,
    })
}

/// Stage 1: download / copy every planned target into the staging dir.
/// Returns recoverable skips (local kept) after trying every change.
async fn stage_all<F>(
    instance_dir: &Path,
    staging: &Path,
    base: &MipPackState,
    target: &MipManifest,
    plan: &UpdatePlan,
    entry_by_path: &HashMap<String, MipFileEntry>,
    fetcher: &F,
    mut progress: Option<&mut ApplyProgress>,
) -> crate::Result<Vec<SkippedFile>>
where
    F: ObjectFetcher + ?Sized,
{
    let mut skipped: Vec<SkippedFile> = Vec::new();
    let cache = instance_dir.join(OBJECT_CACHE_DIR_NAME);
    let cache = cache.as_path();
    for change in &plan.changes {
        let Some(entry) = entry_by_path.get(&change.path) else {
            return Err(crate::ErrorKind::OtherError(format!(
                "Missing manifest entry for planned change {}",
                change.path
            ))
            .into());
        };
        if let Some(progress) = progress.as_deref_mut() {
            progress.step(&change.path, Some(entry));
        }

        let destination = staging.join(sanitize(&change.path)?);
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        match &change.action {
            ChangeAction::Move { from } => {
                // Local rename semantics: copy the local source (zero
                // download). If the content also changed, the downloaded
                // bytes replace the copied local content (MIP §6 挪+改).
                let source = instance_dir.join(sanitize(from)?);
                let source_exists = source.exists();
                if source_exists {
                    tokio::fs::copy(&source, &destination).await?;
                }
                if !source_exists
                    || base.files.get(from.as_str()).is_none_or(|base_file| {
                        base_file.sha512 != entry.sha512
                    })
                {
                    let bytes = fetch_verified(fetcher, entry, cache).await?;
                    tokio::fs::write(&destination, bytes).await?;
                }
            }
            ChangeAction::SeedIfMissing => {
                // seed never overwrites: only stage when absent on disk.
                if !instance_dir.join(sanitize(&change.path)?).exists() {
                    let bytes = fetch_verified(fetcher, entry, cache).await?;
                    tokio::fs::write(&destination, bytes).await?;
                }
            }
            ChangeAction::MergeDegrade => {
                // MIP §9.2 degradation: keep ours, write theirs alongside as
                // `<path>.pack-new`. When theirs cannot be fetched, keep ours
                // and skip the sidecar.
                let local_exists =
                    instance_dir.join(sanitize(&change.path)?).exists();
                match fetch_verified(fetcher, entry, cache).await {
                    Ok(bytes) => {
                        let theirs = staging.join(sanitize(&format!(
                            "{path}{PACK_NEW_SUFFIX}",
                            path = change.path
                        ))?);
                        tokio::fs::write(theirs, bytes).await?;
                    }
                    Err(error) if local_exists => {
                        tracing::warn!(
                            "Skipping merge sidecar for {}: {error}",
                            change.path
                        );
                        skipped.push(SkippedFile {
                            path: change.path.clone(),
                            reason: error.to_string(),
                        });
                    }
                    Err(error) => return Err(error),
                }
            }
            ChangeAction::Add | ChangeAction::Replace => {
                let bytes = fetch_verified(fetcher, entry, cache).await?;
                tokio::fs::write(&destination, bytes).await?;
            }
            // Deletions never appear in plan.changes (they live in
            // UpdatePlan.deletions and need no download).
            ChangeAction::Delete => {}
        }
    }

    // Merge conflicts may reference entries not in the change list; keep the
    // manifest reachable for the caller building the report.
    let _ = target;

    Ok(skipped)
}

async fn fetch_verified<F>(
    fetcher: &F,
    entry: &MipFileEntry,
    cache: &Path,
) -> crate::Result<Vec<u8>>
where
    F: ObjectFetcher + ?Sized,
{
    let key = entry.sha512.to_ascii_lowercase();
    let cacheable =
        !key.is_empty() && key.chars().all(|c| c.is_ascii_hexdigit());
    let cached = cache.join(&key);
    if cacheable && let Ok(bytes) = tokio::fs::read(&cached).await {
        if verify_payload(&bytes, &entry.sha512, &entry.path).is_ok() {
            return Ok(bytes);
        }
        tokio::fs::remove_file(&cached).await.ok();
    }
    let bytes = fetcher.fetch(entry).await?;
    verify_payload(&bytes, &entry.sha512, &entry.path)?;
    if cacheable {
        // Best effort: a cache write failure only loses resumability.
        let partial = cache.join(format!("{key}.part"));
        let stored = async {
            tokio::fs::create_dir_all(cache).await?;
            tokio::fs::write(&partial, &bytes).await?;
            tokio::fs::rename(&partial, &cached).await
        }
        .await;
        if let Err(error) = stored {
            tracing::debug!(
                "Pack object cache write failed for {}: {error}",
                entry.path
            );
        }
    }
    Ok(bytes)
}

fn is_skipped(skipped: &[SkippedFile], path: &str) -> bool {
    skipped.iter().any(|item| item.path == path)
}

/// Publish the journal only after all original files have been copied.
fn prepare_backup(
    instance: &Path,
    plan: &UpdatePlan,
    skipped: &[SkippedFile],
) -> crate::Result<()> {
    use std::collections::BTreeSet;
    use std::fs;
    let staging = instance.join(STAGING_DIR_NAME);
    let draft = staging.join(".pack-originals");
    fs::create_dir(&draft)?;
    let mut paths = BTreeSet::new();
    for path in &plan.deletions {
        sanitize(path)?;
        paths.insert(path.clone());
    }
    for change in &plan.changes {
        if is_skipped(skipped, &change.path) {
            continue;
        }
        sanitize(&change.path)?;
        match &change.action {
            ChangeAction::MergeDegrade => {
                paths.insert(format!("{}{PACK_NEW_SUFFIX}", change.path));
            }
            ChangeAction::Move { from } => {
                sanitize(from)?;
                paths.insert(from.clone());
                paths.insert(change.path.clone());
            }
            _ => {
                paths.insert(change.path.clone());
            }
        }
    }
    paths.insert(super::state::STATE_FILE_NAME.into());
    let mut journal = Vec::new();
    for (index, path) in paths.into_iter().enumerate() {
        let source = instance.join(&path);
        let existed = source.try_exists()?;
        if existed {
            let saved = draft.join(index.to_string());
            fs::copy(&source, &saved)?;
            fs::OpenOptions::new().write(true).open(saved)?.sync_all()?;
        }
        journal.push((path, existed));
    }
    let index = draft.join("paths.json");
    fs::write(&index, serde_json::to_vec(&journal)?)?;
    fs::OpenOptions::new().write(true).open(index)?.sync_all()?;
    fs::rename(draft, instance.join(BACKUP_DIR_NAME))?;
    Ok(())
}

/// Recovery is repeatable. Keep all originals if any restoration fails.
pub(super) fn recover(instance: &Path) -> crate::Result<()> {
    use std::fs;
    let backup = instance.join(BACKUP_DIR_NAME);
    let staging = instance.join(STAGING_DIR_NAME);
    if backup.try_exists()? {
        let journal: Vec<(String, bool)> = serde_json::from_slice(
            &fs::read(backup.join("paths.json")).map_err(|e| {
                crate::ErrorKind::OtherError(format!(
                    "Cannot read pack recovery journal at {}: {e}",
                    backup.display()
                ))
            })?,
        )?;
        for (index, (path, existed)) in journal.iter().enumerate() {
            if path != super::state::STATE_FILE_NAME {
                sanitize(path)?;
            }
            let target = instance.join(path);
            if *existed {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(backup.join(index.to_string()), &target)?;
            } else if target.try_exists()? {
                fs::remove_file(&target)?;
            }
        }
        fs::create_dir_all(&staging)?;
        fs::rename(&backup, staging.join(".pack-originals"))?;
    }
    if staging.try_exists()? {
        fs::remove_dir_all(staging)?;
    }
    Ok(())
}

/// Stage 3: commit — move staged files into the instance, delete planned
/// deletions and consumed `Move` sources. `.pack-new` files stay as staged.
async fn commit(
    instance_dir: &Path,
    staging: &Path,
    plan: &UpdatePlan,
    skipped: &[SkippedFile],
) -> crate::Result<()> {
    for change in &plan.changes {
        if is_skipped(skipped, &change.path) {
            // Nothing was staged for this path; leave the local file alone.
            // A skipped Move still consumes its source only when the
            // destination was staged — which it was not, so keep the source.
            continue;
        }
        let destination = staging.join(sanitize(&change.path)?);
        if !destination.exists() {
            // Seed skipped (file existed) or merge-degrade (ours kept):
            // nothing to move in.
            continue;
        }
        let target_path = instance_dir.join(sanitize(&change.path)?);
        if let Some(parent) = target_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&destination, &target_path).await?;
    }
    for path in &plan.deletions {
        let target = instance_dir.join(sanitize(path)?);
        if target.exists() {
            tokio::fs::remove_file(&target).await?;
        }
    }
    // Move sources are consumed by the rename-in of the new path.
    for change in &plan.changes {
        if is_skipped(skipped, &change.path) {
            continue;
        }
        if let ChangeAction::Move { from } = &change.action {
            let source = instance_dir.join(sanitize(from)?);
            if source.exists() {
                tokio::fs::remove_file(&source).await?;
            }
        }
    }
    // Move `.pack-new` sidecars (merge degradation) into the instance next
    // to their kept originals (MIP §9.2).
    for change in &plan.changes {
        if change.action == ChangeAction::MergeDegrade {
            let sidecar_name = format!("{}{PACK_NEW_SUFFIX}", change.path);
            let staged = staging.join(sanitize(&sidecar_name)?);
            let target = instance_dir.join(sanitize(&sidecar_name)?);
            if staged.exists() {
                if let Some(parent) = target.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::rename(&staged, &target).await?;
            }
        }
    }
    Ok(())
}

fn sanitize(relative: &str) -> crate::Result<PathBuf> {
    let path = PathBuf::from(relative);
    if path.is_absolute()
        || relative.contains("..")
        || relative.contains([':', '\\'])
        || relative.split('/').any(|part| {
            part.is_empty()
                || part == "."
                || part
                    .to_ascii_lowercase()
                    .trim_end_matches([' ', '.'])
                    .starts_with(".pack-")
        })
    {
        return Err(crate::ErrorKind::OtherError(format!(
            "Unsafe pack path {relative}"
        ))
        .into());
    }
    Ok(path)
}

/// Builds the post-apply state (MIP WF-5 step 9): target file map, same
/// channel, feature selections carried over — plus features new in the
/// target manifest merged in at their default (WF-5 step 2). The feature
/// selection command overrides this afterwards with the explicit choice.
/// Skipped paths keep their previous state entry so the next update retries
/// them.
fn build_new_state(
    base: &MipPackState,
    target: &MipManifest,
    plan: &UpdatePlan,
    entry_by_path: &HashMap<String, MipFileEntry>,
    skipped: &[SkippedFile],
) -> MipPackState {
    let mut files = base.files.clone();
    for change in &plan.changes {
        if is_skipped(skipped, &change.path) {
            // Keep the previous recorded hash for this path (or the Move
            // source's hash when the rename was staged but content fetch
            // failed — that case is not skipped for the path itself).
            if let Some(previous) = base.files.get(&change.path) {
                files.insert(change.path.clone(), previous.clone());
            }
            continue;
        }
        if let Some(entry) = entry_by_path.get(&change.path) {
            files.insert(
                change.path.clone(),
                super::state::StateFile {
                    sha512: entry.sha512.clone(),
                    policy: entry.policy.clone(),
                    feature: entry.feature.clone(),
                },
            );
        }
    }
    for path in &plan.deletions {
        files.remove(path);
    }
    // Move sources are consumed by the rename; their base entry goes away.
    // A skipped Move never completed, so the source entry stays.
    for change in &plan.changes {
        if is_skipped(skipped, &change.path) {
            continue;
        }
        if let ChangeAction::Move { from } = &change.action {
            files.remove(from);
        }
    }
    // 只并入本版本新声明的默认组件（可选组件缺陷 2）：玩家关掉的默认组件
    // 更新后不再回来。与 diff.rs 的 new_default_features 同一口径——旧状态
    // 没有 declared_features 时分不清，什么都不假设。
    let mut selected_features = base.selected_features.clone();
    if let Some(declared) = &base.declared_features {
        for feature in &target.features {
            if feature.default
                && !declared.contains(&feature.id)
                && !selected_features.contains(&feature.id)
            {
                selected_features.push(feature.id.clone());
            }
        }
    }
    // 内容没变、归属变了的文件（必装改可选、换组件）不在变更计划里：同步
    // feature/policy；玩家本来就有这个文件，视为选中它的新组件（缺陷 5），
    // 否则界面显示未选、关也关不掉。
    for entry in &target.files {
        if is_skipped(skipped, &entry.path) {
            continue;
        }
        let Some(current) = files.get_mut(&entry.path) else {
            continue;
        };
        if current.sha512 != entry.sha512 {
            continue;
        }
        if current.feature != entry.feature {
            if let Some(feature) = &entry.feature
                && !selected_features.contains(feature)
                && !conflicts_with_selection(
                    target,
                    feature,
                    &selected_features,
                )
            {
                selected_features.push(feature.clone());
            }
            current.feature = entry.feature.clone();
        }
        current.policy = entry.policy.clone();
    }
    MipPackState {
        pack_id: target.pack_id.clone(),
        version: target.version.clone(),
        channel: target.channel.clone(),
        selected_features,
        declared_features: Some(
            target
                .features
                .iter()
                .map(|feature| feature.id.clone())
                .collect(),
        ),
        files,
        locked_paths: base.locked_paths.clone(),
        disabled_paths: base.disabled_paths.clone(),
        binding: base.binding.clone(),
        // The admin's publish selection survives updates applied from the
        // domain, so excluded files don't resurface in the next delta.
        publish_profile: base.publish_profile.clone(),
        // MIP §3.6：java 约束随版本更新重新评估；适配器读路径已把包级绑定
        // 注入 manifest，这里取到的即有效约束。
        java: target
            .game
            .as_ref()
            .and_then(|game| game.java.as_ref())
            .and_then(MipJavaConstraint::from_manifest_value),
    }
}

fn conflicts_with_selection(
    target: &MipManifest,
    feature: &str,
    selected: &[String],
) -> bool {
    target.features.iter().any(|declared| {
        (declared.id == feature
            && declared
                .conflicts
                .iter()
                .any(|other| selected.contains(other)))
            || (selected.contains(&declared.id)
                && declared.conflicts.iter().any(|other| other == feature))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ymcl::mip::diff::compute_update_plan;
    use crate::api::ymcl::mip::manifest::{MipFileEntry, MipManifest};
    use crate::api::ymcl::mip::state::{self, StateFile};
    use std::collections::BTreeMap;

    struct MemoryFetcher {
        objects: HashMap<String, Vec<u8>>,
    }

    impl MemoryFetcher {
        fn new(objects: &[(&str, &[u8])]) -> Self {
            Self {
                objects: objects
                    .iter()
                    .map(|(hash, bytes)| ((*hash).to_string(), bytes.to_vec()))
                    .collect(),
            }
        }
    }

    #[async_trait]
    impl ObjectFetcher for MemoryFetcher {
        async fn fetch(&self, entry: &MipFileEntry) -> crate::Result<Vec<u8>> {
            self.objects.get(&entry.sha512).cloned().ok_or_else(|| {
                crate::Error::from(crate::ErrorKind::OtherError(format!(
                    "no object {}",
                    &entry.sha512[..8]
                )))
            })
        }
    }

    fn hash(bytes: &[u8]) -> String {
        sha512_hex(bytes)
    }

    fn entry(path: &str, sha512: &str) -> MipFileEntry {
        MipFileEntry {
            path: path.to_string(),
            sha512: sha512.to_string(),
            size: None,
            policy: "managed".to_string(),
            feature: None,
            moved_from: None,
            sources: Vec::new(),
        }
    }

    fn manifest(version: &str, files: Vec<MipFileEntry>) -> MipManifest {
        MipManifest {
            format_version: 1,
            pack_id: "test".to_string(),
            version: version.to_string(),
            parent: None,
            channel: Some("stable".to_string()),
            game: None,
            features: Vec::new(),
            files,
        }
    }

    fn plan_for(
        base: &MipPackState,
        target: &MipManifest,
        local: &HashMap<String, String>,
    ) -> (UpdatePlan, HashMap<String, MipFileEntry>) {
        let plan = compute_update_plan(base, target, local).unwrap();
        let entries = target
            .files
            .iter()
            .map(|file| (file.path.clone(), file.clone()))
            .collect();
        (plan, entries)
    }

    async fn write_instance(instance: &Path, path: &str, bytes: &[u8]) {
        let full = instance.join(path);
        tokio::fs::create_dir_all(full.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(full, bytes).await.unwrap();
    }

    fn state_file_from(bytes: &[u8]) -> StateFile {
        StateFile {
            sha512: hash(bytes),
            policy: "managed".to_string(),
            feature: None,
        }
    }

    fn feature(
        id: &str,
        default: bool,
        conflicts: &[&str],
    ) -> super::super::manifest::MipFeature {
        super::super::manifest::MipFeature {
            id: id.to_string(),
            name: None,
            default,
            conflicts: conflicts.iter().map(|id| (*id).to_string()).collect(),
        }
    }

    fn with_feature(mut file: MipFileEntry, feature: &str) -> MipFileEntry {
        file.feature = Some(feature.to_string());
        file
    }

    #[test]
    fn deselected_default_feature_stays_off_but_new_defaults_are_opted_in() {
        let mut base = MipPackState {
            selected_features: Vec::new(),
            declared_features: Some(vec!["shaders".to_string()]),
            ..MipPackState::default()
        };
        base.files
            .insert("mods/a.jar".to_string(), state_file_from(b"a"));
        let mut target = manifest("2", vec![entry("mods/a.jar", &hash(b"a"))]);
        target.features =
            vec![feature("shaders", true, &[]), feature("sodium", true, &[])];
        let local = HashMap::from([("mods/a.jar".to_string(), hash(b"a"))]);
        let (plan, entries) = plan_for(&base, &target, &local);
        let state = build_new_state(&base, &target, &plan, &entries, &[]);
        assert_eq!(state.selected_features, vec!["sodium".to_string()]);

        // 旧状态（无 declared_features）不假设任何默认项
        base.declared_features = None;
        let state = build_new_state(&base, &target, &plan, &entries, &[]);
        assert!(state.selected_features.is_empty());
    }

    #[test]
    fn required_file_turned_optional_keeps_the_player_copy_selected() {
        let mut base = MipPackState {
            declared_features: Some(vec!["minimap".to_string()]),
            selected_features: vec!["minimap".to_string()],
            ..MipPackState::default()
        };
        base.files
            .insert("mods/map.jar".to_string(), state_file_from(b"map"));
        base.files
            .insert("mods/opt.jar".to_string(), state_file_from(b"opt"));
        let mut target = manifest(
            "2",
            vec![
                with_feature(entry("mods/map.jar", &hash(b"map")), "extras"),
                with_feature(entry("mods/opt.jar", &hash(b"opt")), "shaders"),
            ],
        );
        target.features = vec![
            feature("extras", false, &[]),
            feature("shaders", false, &["minimap"]),
            feature("minimap", false, &[]),
        ];
        let local = HashMap::from([
            ("mods/map.jar".to_string(), hash(b"map")),
            ("mods/opt.jar".to_string(), hash(b"opt")),
        ]);
        let (plan, entries) = plan_for(&base, &target, &local);
        assert!(plan.changes.is_empty(), "same hash: nothing to download");
        let state = build_new_state(&base, &target, &plan, &entries, &[]);
        assert_eq!(
            state.files["mods/map.jar"].feature.as_deref(),
            Some("extras")
        );
        assert_eq!(
            state.files["mods/opt.jar"].feature.as_deref(),
            Some("shaders")
        );
        // extras 记为已选；shaders 与已选的 minimap 互斥，不自动选上
        assert_eq!(
            state.selected_features,
            vec!["minimap".to_string(), "extras".to_string()]
        );
    }

    // Fixture: two unpacked packs, each with a sibling <version>.json array of managed paths.
    #[tokio::test]
    #[ignore = "requires YMCL_MIP_FIXTURE containing both 26.3 releases"]
    async fn portable_pack_install_repair_upgrade() {
        let root = std::path::PathBuf::from(
            std::env::var_os("YMCL_MIP_FIXTURE").unwrap(),
        );
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        let mut base = MipPackState::default();
        for (round, version) in
            ["2.6.3.0", "2.6.3.0", "2.6.3.1"].iter().enumerate()
        {
            let paths: Vec<String> = serde_json::from_slice(
                &std::fs::read(root.join(format!("{version}.json"))).unwrap(),
            )
            .unwrap();
            if round == 1 {
                let missing =
                    paths.iter().find(|p| p.contains("krypton-")).unwrap();
                std::fs::remove_file(instance.join(missing)).unwrap();
            }
            let mut objects = HashMap::new();
            let mut files = Vec::new();
            for p in &paths {
                let bytes = std::fs::read(root.join(version).join(p)).unwrap();
                files.push(entry(p, &hash(&bytes)));
                objects.insert(hash(&bytes), bytes);
            }
            let target = manifest(version, files);
            let mut local = HashMap::new();
            for p in base.files.keys() {
                if let Ok(bytes) = std::fs::read(instance.join(p)) {
                    local.insert(p.clone(), hash(&bytes));
                }
            }
            let (plan, entries) = plan_for(&base, &target, &local);
            let outcome = apply_update(
                instance,
                &base,
                &target,
                &plan,
                &entries,
                &MemoryFetcher { objects },
                None,
                None,
            )
            .await
            .unwrap();
            println!(
                "round={round} staged={} deleted={}",
                outcome.staged_files, outcome.deleted_files
            );
            assert_eq!(
                outcome.staged_files,
                if round == 0 { paths.len() } else { 1 }
            );
            for f in &target.files {
                assert_eq!(
                    hash(&std::fs::read(instance.join(&f.path)).unwrap()),
                    f.sha512
                );
            }
            for p in base.files.keys().filter(|p| !paths.contains(p)) {
                assert!(!instance.join(p).exists());
            }
            base = outcome.new_state;
        }
    }

    #[tokio::test]
    async fn add_replace_delete_full_pipeline() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        write_instance(instance, "mods/keep.jar", b"keep").await;
        write_instance(instance, "mods/replace.jar", b"old-replace").await;
        write_instance(instance, "mods/gone.jar", b"gone").await;

        let mut base = MipPackState {
            pack_id: "test".to_string(),
            version: "1.0.0".to_string(),
            ..MipPackState::default()
        };
        base.files
            .insert("mods/keep.jar".into(), state_file_from(b"keep"));
        base.files
            .insert("mods/replace.jar".into(), state_file_from(b"old-replace"));
        base.files
            .insert("mods/gone.jar".into(), state_file_from(b"gone"));

        let new_replace = b"new-replace";
        let new_add = b"added";
        let target = manifest(
            "2.0.0",
            vec![
                entry("mods/keep.jar", &hash(b"keep")),
                entry("mods/replace.jar", &hash(new_replace)),
                entry("mods/add.jar", &hash(new_add)),
            ],
        );

        let mut local = HashMap::new();
        local.insert("mods/keep.jar".to_string(), hash(b"keep"));
        local.insert("mods/replace.jar".to_string(), hash(b"old-replace"));
        local.insert("mods/gone.jar".to_string(), hash(b"gone"));

        let (plan, entries) = plan_for(&base, &target, &local);
        let fetcher = MemoryFetcher::new(&[
            (hash(new_replace).as_str(), new_replace.as_slice()),
            (hash(new_add).as_str(), new_add.as_slice()),
        ]);

        let outcome = apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();

        assert_eq!(
            tokio::fs::read(instance.join("mods/replace.jar"))
                .await
                .unwrap(),
            new_replace
        );
        assert_eq!(
            tokio::fs::read(instance.join("mods/add.jar"))
                .await
                .unwrap(),
            new_add
        );
        assert_eq!(
            tokio::fs::read(instance.join("mods/keep.jar"))
                .await
                .unwrap(),
            b"keep"
        );
        assert!(!instance.join("mods/gone.jar").exists());
        assert!(!instance.join(STAGING_DIR_NAME).exists());
        assert!(!instance.join(BACKUP_DIR_NAME).exists());
        assert_eq!(outcome.new_state.version, "2.0.0");
        assert!(outcome.new_state.files.contains_key("mods/add.jar"));
        assert!(!outcome.new_state.files.contains_key("mods/gone.jar"));
    }

    #[tokio::test]
    async fn move_renames_local_file_with_zero_download() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        write_instance(instance, "mods/old.jar", b"moved-content").await;

        let mut base = MipPackState::default();
        base.files
            .insert("mods/old.jar".into(), state_file_from(b"moved-content"));

        // Same hash at a new path: implicit move, no download needed.
        let target = manifest(
            "2.0.0",
            vec![entry("mods/new.jar", &hash(b"moved-content"))],
        );
        let mut local = HashMap::new();
        local.insert("mods/old.jar".to_string(), hash(b"moved-content"));

        let (plan, entries) = plan_for(&base, &target, &local);
        // Fetcher has no objects: any download attempt would fail the test.
        let fetcher = MemoryFetcher::new(&[]);

        let outcome = apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();

        assert_eq!(
            tokio::fs::read(instance.join("mods/new.jar"))
                .await
                .unwrap(),
            b"moved-content"
        );
        assert!(!instance.join("mods/old.jar").exists());
        assert!(outcome.new_state.files.contains_key("mods/new.jar"));
        assert!(!outcome.new_state.files.contains_key("mods/old.jar"));
    }

    #[tokio::test]
    async fn seed_never_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        write_instance(instance, "options.txt", b"player options").await;

        let mut files = BTreeMap::new();
        files.insert("options.txt".into(), state_file_from(b"player options"));
        let base = MipPackState {
            files,
            ..MipPackState::default()
        };

        let mut seed = entry("options.txt", &hash(b"author options"));
        seed.policy = "seed".to_string();
        let target = manifest("2.0.0", vec![seed]);

        let mut local = HashMap::new();
        local.insert("options.txt".to_string(), hash(b"player options"));
        let (plan, entries) = plan_for(&base, &target, &local);
        let fetcher = MemoryFetcher::new(&[(
            hash(b"author options").as_str(),
            b"author options",
        )]);

        apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();

        assert_eq!(
            tokio::fs::read(instance.join("options.txt")).await.unwrap(),
            b"player options"
        );
    }

    #[tokio::test]
    async fn merge_degrade_writes_pack_new_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        write_instance(instance, "config/x.toml", b"player-edited").await;

        let mut files = BTreeMap::new();
        files.insert("config/x.toml".into(), state_file_from(b"base"));
        let base = MipPackState {
            files,
            ..MipPackState::default()
        };

        let mut merge = entry("config/x.toml", &hash(b"author-updated"));
        merge.policy = "merge".to_string();
        let target = manifest("2.0.0", vec![merge]);

        let mut local = HashMap::new();
        local.insert("config/x.toml".to_string(), hash(b"player-edited"));
        let (plan, entries) = plan_for(&base, &target, &local);
        let fetcher = MemoryFetcher::new(&[(
            hash(b"author-updated").as_str(),
            b"author-updated",
        )]);

        apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();

        // Ours kept, theirs written alongside (MIP §9.2 degradation).
        assert_eq!(
            tokio::fs::read(instance.join("config/x.toml"))
                .await
                .unwrap(),
            b"player-edited"
        );
        assert_eq!(
            tokio::fs::read(instance.join("config/x.toml.pack-new"))
                .await
                .unwrap(),
            b"author-updated"
        );
    }

    #[tokio::test]
    async fn checksum_failure_preserves_both_original_files() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        write_instance(instance, "mods/a.jar", b"original").await;
        write_instance(instance, "mods/b.jar", b"keep-b").await;

        let mut base = MipPackState::default();
        base.files
            .insert("mods/a.jar".into(), state_file_from(b"original"));
        base.files
            .insert("mods/b.jar".into(), state_file_from(b"keep-b"));

        // Manifest claims a hash the fetcher cannot serve correctly for a.jar,
        // while b.jar updates normally.
        let bad_hash = "0".repeat(128);
        let new_b = b"new-b";
        let target = manifest(
            "2.0.0",
            vec![
                entry("mods/a.jar", &bad_hash),
                entry("mods/b.jar", &hash(new_b)),
            ],
        );

        let mut local = HashMap::new();
        local.insert("mods/a.jar".to_string(), hash(b"original"));
        local.insert("mods/b.jar".to_string(), hash(b"keep-b"));
        let (plan, entries) = plan_for(&base, &target, &local);
        let fetcher = MemoryFetcher::new(&[
            (bad_hash.as_str(), b"corrupt".as_slice()),
            (hash(new_b).as_str(), new_b.as_slice()),
        ]);

        let result = apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            tokio::fs::read(instance.join("mods/a.jar")).await.unwrap(),
            b"original"
        );
        assert_eq!(
            tokio::fs::read(instance.join("mods/b.jar")).await.unwrap(),
            b"keep-b"
        );
        assert!(!instance.join(STAGING_DIR_NAME).exists());
    }

    #[tokio::test]
    async fn checksum_failure_without_local_file_still_aborts() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();

        let bad_hash = "0".repeat(128);
        let target =
            manifest("2.0.0", vec![entry("mods/required.jar", &bad_hash)]);
        let base = MipPackState::default();
        let (plan, entries) = plan_for(&base, &target, &HashMap::new());
        let fetcher =
            MemoryFetcher::new(&[(bad_hash.as_str(), b"corrupt".as_slice())]);

        let result = apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await;
        assert!(result.is_err());
        assert!(!instance.join("mods/required.jar").exists());
        assert!(!instance.join(STAGING_DIR_NAME).exists());
    }

    #[tokio::test]
    async fn interrupted_commit_restores_version_and_removes_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        let mut base = MipPackState::default();
        base.version = "1".into();
        base.files
            .insert("mods/old.jar".into(), state_file_from(b"old"));
        state::save(instance, &base).await.unwrap();
        write_instance(instance, "mods/old.jar", b"old").await;
        let target = manifest("2", vec![entry("mods/new.jar", &hash(b"new"))]);
        let (plan, _) = plan_for(
            &base,
            &target,
            &HashMap::from([("mods/old.jar".into(), hash(b"old"))]),
        );
        std::fs::create_dir(instance.join(STAGING_DIR_NAME)).unwrap();
        prepare_backup(instance, &plan, &[]).unwrap();
        std::fs::remove_file(instance.join("mods/old.jar")).unwrap();
        write_instance(instance, "mods/new.jar", b"new").await;
        write_instance(instance, state::STATE_FILE_NAME, b"interrupted").await;
        recover(instance).unwrap();
        recover(instance).unwrap();
        assert_eq!(
            std::fs::read(instance.join("mods/old.jar")).unwrap(),
            b"old"
        );
        assert!(!instance.join("mods/new.jar").exists());
        assert_eq!(state::load(instance).await.unwrap(), Some(base));
    }

    #[tokio::test]
    async fn failed_apply_keeps_verified_objects_and_the_retry_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        let first = b"first-object".to_vec();
        let second = b"second-object".to_vec();
        let base = MipPackState::default();
        let target = manifest(
            "2",
            vec![
                entry("config/a.txt", &hash(&first)),
                entry("config/b.txt", &hash(&second)),
            ],
        );
        let (plan, entries) = plan_for(&base, &target, &HashMap::new());

        // First attempt: the second object fails (e.g. ticket expired).
        let partial = MemoryFetcher::new(&[(&hash(&first), &first)]);
        assert!(
            apply_update(
                instance, &base, &target, &plan, &entries, &partial, None, None
            )
            .await
            .is_err()
        );
        assert!(
            !instance.join("config/a.txt").exists(),
            "nothing committed on failure"
        );
        assert!(
            instance
                .join(OBJECT_CACHE_DIR_NAME)
                .join(hash(&first))
                .exists(),
            "verified object kept"
        );

        // Retry: only the missing object is available, the first comes from cache.
        let rest = MemoryFetcher::new(&[(&hash(&second), &second)]);
        let outcome = apply_update(
            instance, &base, &target, &plan, &entries, &rest, None, None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.staged_files, 2);
        assert_eq!(
            std::fs::read(instance.join("config/a.txt")).unwrap(),
            first
        );
        assert_eq!(
            std::fs::read(instance.join("config/b.txt")).unwrap(),
            second
        );
        assert!(
            !instance.join(OBJECT_CACHE_DIR_NAME).exists(),
            "cache removed after success"
        );
    }

    #[test]
    fn exit_guard_reports_an_apply_in_progress_while_held() {
        // The counter is process-wide and other tests apply concurrently, so
        // only the held state is asserted deterministically.
        let guard = ApplyingGuard::enter();
        assert!(pack_update_in_progress());
        drop(guard);
    }

    #[tokio::test]
    async fn corrupt_cached_object_is_refetched() {
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        let body = b"real-object".to_vec();
        write_instance(
            instance,
            &format!("{OBJECT_CACHE_DIR_NAME}/{}", hash(&body)),
            b"tampered",
        )
        .await;
        let base = MipPackState::default();
        let target = manifest("2", vec![entry("config/a.txt", &hash(&body))]);
        let (plan, entries) = plan_for(&base, &target, &HashMap::new());
        let fetcher = MemoryFetcher::new(&[(&hash(&body), &body)]);
        apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(instance.join("config/a.txt")).unwrap(), body);
    }

    #[tokio::test]
    async fn apply_quarantines_an_older_copy_of_a_pack_mod() {
        use std::io::Write;
        fn jar(version: &str) -> Vec<u8> {
            let mut buffer = std::io::Cursor::new(Vec::new());
            {
                let mut zip = zip::ZipWriter::new(&mut buffer);
                zip.start_file(
                    "fabric.mod.json",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
                write!(
                    zip,
                    r#"{{"schemaVersion":1,"id":"ours","version":"{version}"}}"#
                )
                .unwrap();
                zip.finish().unwrap();
            }
            buffer.into_inner()
        }
        let dir = tempfile::tempdir().unwrap();
        let instance = dir.path();
        let old = jar("1.0");
        let new = jar("1.1");
        write_instance(instance, "mods/ours-1.0.jar", &old).await; // dropped in by the player
        let base = MipPackState::default();
        let target =
            manifest("2", vec![entry("mods/ours-1.1.jar", &hash(&new))]);
        let (plan, entries) = plan_for(&base, &target, &HashMap::new());
        let fetcher = MemoryFetcher::new(&[(&hash(&new), &new)]);
        let outcome = apply_update(
            instance, &base, &target, &plan, &entries, &fetcher, None, None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.quarantine.quarantined.len(), 1);
        assert!(!instance.join("mods/ours-1.0.jar").exists());
        assert!(instance.join("mods/ours-1.1.jar").exists());
        assert!(
            instance
                .join(&outcome.quarantine.quarantined[0].moved_to)
                .exists()
        );
    }

    #[tokio::test]
    async fn state_round_trips_through_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut base = MipPackState::default();
        base.selected_features.push("shaders".to_string());
        base.files
            .insert("mods/a.jar".into(), state_file_from(b"a"));

        state::save(dir.path(), &base).await.unwrap();
        let loaded = state::load(dir.path()).await.unwrap().unwrap();
        assert_eq!(loaded, base);
    }
}
