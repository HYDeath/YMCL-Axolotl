//! 包内模组优先（整合包更新冲突，用户决定 2026-12-16）：`mods/` 里不归整合包管理、
//! 但 modid 与某个整合包模组相同的 jar——
//! - 内容与整合包文件完全相同（同哈希）：不隔离，只记日志并提示；
//! - 内容不同（另一个版本）：移到 `mods/.ymcl-quarantine/<时间>/`，绝不删除；
//!
//! 与整合包模组 modid 不同的玩家模组、读不出 modid 的 jar、`.jar.disabled` 一律不动。
//! 只比较 jar 的主 modid（`provides` / 内嵌声明不参与，避免把共享前置库误判为重复）。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::apply::sha512_hex;
use super::state::StateFile;

/// Quarantine folder inside `mods/`. Loaders only read top-level jars in
/// `mods/`, and the leading dot keeps it out of version-named subfolders.
pub const QUARANTINE_DIR_NAME: &str = ".ymcl-quarantine";

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct QuarantinedMod {
    /// Original instance-relative path, e.g. `mods/ours-1.1.jar`.
    pub path: String,
    pub mod_id: String,
    /// The pack-managed file that keeps the mod id.
    pub pack_path: String,
    /// Instance-relative destination inside the quarantine folder.
    pub moved_to: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct QuarantineReport {
    pub quarantined: Vec<QuarantinedMod>,
    /// Same mod id and identical bytes to the pack file, but at another path:
    /// deleted (user rule: the pack file wins, nothing is lost, no quarantine).
    pub removed_identical: Vec<String>,
    /// Identical copies left in place because the pack file was not verified at
    /// that moment (missing or its hash differed from the manifest), or the
    /// delete failed.
    pub identical: Vec<String>,
    /// Conflicting jars that could not be moved (e.g. locked by a running game).
    pub failed: Vec<String>,
}

impl QuarantineReport {
    pub fn is_empty(&self) -> bool {
        self.quarantined.is_empty()
            && self.removed_identical.is_empty()
            && self.identical.is_empty()
            && self.failed.is_empty()
    }

    /// One-line player notice (Chinese UI), `None` when nothing happened.
    pub fn notice(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.quarantined.is_empty() {
            parts.push(format!(
                "已将 {} 个与整合包重复的模组移到 mods/{QUARANTINE_DIR_NAME}（未删除）：{}",
                self.quarantined.len(),
                join_names(self.quarantined.iter().map(|item| item.path.as_str()))
            ));
        }
        if !self.removed_identical.is_empty() {
            parts.push(format!(
                "已删除 {} 个与整合包文件内容完全相同的重复模组（保留整合包内的文件）：{}",
                self.removed_identical.len(),
                join_names(self.removed_identical.iter().map(String::as_str))
            ));
        }
        if !self.identical.is_empty() {
            parts.push(format!(
                "以下模组与整合包文件内容相同但文件名不同，整合包文件暂未校验通过，未作处理：{}",
                join_names(self.identical.iter().map(String::as_str))
            ));
        }
        if !self.failed.is_empty() {
            parts.push(format!(
                "以下与整合包重复的模组无法移动（可能正被占用），请关闭游戏后重试：{}",
                join_names(self.failed.iter().map(String::as_str))
            ));
        }
        (!parts.is_empty()).then(|| parts.join("；"))
    }
}

fn join_names<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    paths
        .map(|path| path.rsplit('/').next().unwrap_or(path))
        .collect::<Vec<_>>()
        .join("、")
}

fn top_level_jar(relative: &str) -> Option<&str> {
    let name = relative.strip_prefix("mods/")?;
    (!name.contains('/') && name.to_ascii_lowercase().ends_with(".jar"))
        .then_some(name)
}

/// Primary mod id of a jar, lower-cased; `None` for non-mods and loader ids.
pub(crate) fn primary_mod_id(bytes: &[u8]) -> Option<String> {
    let metadata = crate::mod_metadata::extract_mod_metadata(
        &bytes::Bytes::copy_from_slice(bytes),
    )?;
    let id = metadata.mod_id.trim().to_ascii_lowercase();
    (!id.is_empty() && !crate::mod_metadata::is_env_dependency_id(&id))
        .then_some(id)
}

/// Scans `instance_dir/mods` against the pack-managed files in `managed`
/// (the pack state after apply). `stamp` names the quarantine subfolder.
/// Per-file failures are reported, never fatal.
pub fn quarantine_conflicting_mods(
    instance_dir: &Path,
    managed: &BTreeMap<String, StateFile>,
    stamp: &str,
) -> crate::Result<QuarantineReport> {
    let mut report = QuarantineReport::default();
    let mods = instance_dir.join("mods");
    if !mods.is_dir() {
        return Ok(report);
    }

    // mod id → (pack path, pack sha512), from the pack's jars actually on disk.
    let mut pack: HashMap<String, (String, String)> = HashMap::new();
    for (path, file) in managed {
        if top_level_jar(path).is_none() {
            continue;
        }
        let Ok(bytes) = std::fs::read(instance_dir.join(path)) else {
            continue;
        };
        if let Some(id) = primary_mod_id(&bytes) {
            pack.entry(id).or_insert_with(|| {
                (path.clone(), file.sha512.to_ascii_lowercase())
            });
        }
    }
    if pack.is_empty() {
        return Ok(report);
    }

    let mut names: Vec<String> = std::fs::read_dir(&mods)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();

    let destination_dir = mods.join(QUARANTINE_DIR_NAME).join(stamp);
    for name in names {
        let relative = format!("mods/{name}");
        if top_level_jar(&relative).is_none() || managed.contains_key(&relative)
        {
            continue;
        }
        let source = mods.join(&name);
        let Ok(bytes) = std::fs::read(&source) else {
            continue;
        };
        let Some(id) = primary_mod_id(&bytes) else {
            continue;
        };
        let Some((pack_path, pack_sha)) = pack.get(&id) else {
            continue;
        };
        if sha512_hex(&bytes) == *pack_sha {
            drop(bytes);
            // The pack file must be present and match the manifest right now;
            // otherwise the player's copy may be the only good one: keep it.
            let pack_ok = std::fs::read(instance_dir.join(pack_path.as_str()))
                .is_ok_and(|pack_bytes| sha512_hex(&pack_bytes) == *pack_sha);
            if !pack_ok {
                tracing::warn!(
                    "Mod {relative} duplicates pack file {pack_path} (mod id {id}) but the pack file is missing or fails verification; left in place"
                );
                report.identical.push(relative);
                continue;
            }
            match std::fs::remove_file(&source) {
                Ok(()) => {
                    tracing::warn!(
                        "Deleted {relative}: byte-identical duplicate of pack file {pack_path} (mod id {id})"
                    );
                    report.removed_identical.push(relative);
                }
                Err(error) => {
                    tracing::warn!(
                        "Could not delete identical duplicate {relative} (mod id {id}): {error}"
                    );
                    report.failed.push(relative);
                }
            }
            continue;
        }
        drop(bytes);
        let moved = std::fs::create_dir_all(&destination_dir).and_then(|()| {
            let target = free_name(&destination_dir, &name);
            std::fs::rename(&source, &target).map(|()| target)
        });
        match moved {
            Ok(target) => {
                let moved_to = format!(
                    "mods/{QUARANTINE_DIR_NAME}/{stamp}/{}",
                    target
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&name)
                );
                tracing::warn!(
                    "Quarantined {relative} → {moved_to}: mod id {id} is provided by pack file {pack_path}"
                );
                report.quarantined.push(QuarantinedMod {
                    path: relative,
                    mod_id: id,
                    pack_path: pack_path.clone(),
                    moved_to,
                });
            }
            Err(error) => {
                tracing::warn!(
                    "Could not quarantine {relative} (mod id {id}): {error}"
                );
                report.failed.push(relative);
            }
        }
    }
    Ok(report)
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    (1..)
        .map(|index| dir.join(format!("{name}.{index}")))
        .find(|path| !path.exists())
        .unwrap_or(candidate)
}

/// Runs the scan off the async runtime and surfaces a launcher toast.
/// Never fails the caller: a failed scan is logged and returns an empty report.
pub async fn quarantine_after_pack_change(
    instance_dir: &Path,
    managed: &BTreeMap<String, StateFile>,
) -> QuarantineReport {
    let dir = instance_dir.to_path_buf();
    let managed = managed.clone();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let report = tokio::task::spawn_blocking(move || {
        quarantine_conflicting_mods(&dir, &managed, &stamp)
    })
    .await
    .map_err(|error| error.to_string())
    .and_then(|result| result.map_err(|error| error.to_string()));
    match report {
        Ok(report) => {
            if let Some(notice) = report.notice() {
                let _ = crate::event::emit::emit_warning(&notice).await;
            }
            report
        }
        Err(error) => {
            tracing::warn!("Mod quarantine scan failed: {error}");
            QuarantineReport::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn fabric_jar(id: &str, version: &str) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("fabric.mod.json", options).unwrap();
            write!(
                zip,
                r#"{{"schemaVersion":1,"id":"{id}","version":"{version}"}}"#
            )
            .unwrap();
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn neoforge_jar(id: &str, version: &str) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("META-INF/neoforge.mods.toml", options)
                .unwrap();
            write!(
                zip,
                "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"{version}\"\n"
            )
            .unwrap();
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn write(dir: &Path, relative: &str, bytes: &[u8]) {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn managed(entries: &[(&str, &[u8])]) -> BTreeMap<String, StateFile> {
        entries
            .iter()
            .map(|(path, bytes)| {
                (
                    path.to_string(),
                    StateFile {
                        sha512: sha512_hex(bytes),
                        policy: "managed".into(),
                        feature: None,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn different_version_of_a_pack_mod_is_quarantined_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let ours_new = fabric_jar("ours", "1.1");
        let ours_old = fabric_jar("ours", "1.0");
        let minimap = fabric_jar("minimap", "3.0");
        write(dir.path(), "mods/ours-1.1.jar", &ours_new);
        write(dir.path(), "mods/ours-1.0.jar", &ours_old);
        write(dir.path(), "mods/minimap.jar", &minimap);
        write(dir.path(), "mods/readme.txt", b"hello");
        write(dir.path(), "mods/broken.jar", b"not a zip");
        write(
            dir.path(),
            "mods/ours-0.9.jar.disabled",
            &fabric_jar("ours", "0.9"),
        );

        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("mods/ours-1.1.jar", &ours_new)]),
            "20261216-120000",
        )
        .unwrap();

        assert_eq!(report.quarantined.len(), 1);
        let item = &report.quarantined[0];
        assert_eq!(item.path, "mods/ours-1.0.jar");
        assert_eq!(item.mod_id, "ours");
        assert_eq!(item.pack_path, "mods/ours-1.1.jar");
        assert_eq!(
            item.moved_to,
            "mods/.ymcl-quarantine/20261216-120000/ours-1.0.jar"
        );
        assert!(!dir.path().join("mods/ours-1.0.jar").exists());
        assert_eq!(
            std::fs::read(
                dir.path()
                    .join("mods/.ymcl-quarantine/20261216-120000/ours-1.0.jar")
            )
            .unwrap(),
            ours_old,
            "moved intact, never deleted"
        );
        for kept in [
            "mods/ours-1.1.jar",
            "mods/minimap.jar",
            "mods/readme.txt",
            "mods/broken.jar",
            "mods/ours-0.9.jar.disabled",
        ] {
            assert!(dir.path().join(kept).exists(), "{kept} must stay");
        }
        assert!(report.identical.is_empty() && report.failed.is_empty());
        assert!(report.notice().unwrap().contains("ours-1.0.jar"));
    }

    #[test]
    fn identical_copy_is_deleted_and_pack_file_kept() {
        let dir = tempfile::tempdir().unwrap();
        let ours = neoforge_jar("ours", "1.1");
        write(dir.path(), "mods/ours.jar", &ours);
        write(dir.path(), "mods/ours-copy.jar", &ours);

        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("mods/ours.jar", &ours)]),
            "t",
        )
        .unwrap();

        assert!(
            report.quarantined.is_empty()
                && report.identical.is_empty()
                && report.failed.is_empty()
        );
        assert_eq!(
            report.removed_identical,
            vec!["mods/ours-copy.jar".to_string()]
        );
        assert!(!dir.path().join("mods/ours-copy.jar").exists());
        assert_eq!(
            std::fs::read(dir.path().join("mods/ours.jar")).unwrap(),
            ours
        );
        assert!(!dir.path().join("mods").join(QUARANTINE_DIR_NAME).exists());
        assert!(report.notice().unwrap().contains("ours-copy.jar"));
    }

    #[test]
    fn identical_copy_is_kept_when_pack_file_fails_verification() {
        let dir = tempfile::tempdir().unwrap();
        let ours = neoforge_jar("ours", "1.1");
        let damaged = neoforge_jar("ours", "1.1-damaged");
        // On disk the pack path holds bytes that do not match the manifest,
        // while the player's copy is exactly the manifest's file.
        write(dir.path(), "mods/ours.jar", &damaged);
        write(dir.path(), "mods/ours-copy.jar", &ours);

        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("mods/ours.jar", &ours)]),
            "t",
        )
        .unwrap();

        assert!(
            report.removed_identical.is_empty()
                && report.quarantined.is_empty()
        );
        assert_eq!(report.identical, vec!["mods/ours-copy.jar".to_string()]);
        assert_eq!(
            std::fs::read(dir.path().join("mods/ours-copy.jar")).unwrap(),
            ours
        );
    }

    #[test]
    fn identical_copy_is_kept_when_pack_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let ours = neoforge_jar("ours", "1.1");
        write(dir.path(), "mods/ours-copy.jar", &ours);

        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("mods/ours.jar", &ours)]),
            "t",
        )
        .unwrap();

        assert!(report.is_empty());
        assert!(dir.path().join("mods/ours-copy.jar").exists());
    }

    #[test]
    fn mod_id_match_is_case_insensitive_across_loaders_and_names_never_collide()
    {
        let dir = tempfile::tempdir().unwrap();
        let pack = neoforge_jar("OursMod", "2.0");
        write(dir.path(), "mods/ours.jar", &pack);
        write(dir.path(), "mods/old-a.jar", &fabric_jar("oursmod", "1.0"));
        // An earlier run already parked a file with the same name.
        write(dir.path(), "mods/.ymcl-quarantine/t/old-a.jar", b"earlier");

        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("mods/ours.jar", &pack)]),
            "t",
        )
        .unwrap();

        assert_eq!(report.quarantined.len(), 1);
        assert_eq!(
            report.quarantined[0].moved_to,
            "mods/.ymcl-quarantine/t/old-a.jar.1"
        );
        assert_eq!(
            std::fs::read(dir.path().join("mods/.ymcl-quarantine/t/old-a.jar"))
                .unwrap(),
            b"earlier"
        );
    }

    #[test]
    fn nothing_happens_without_pack_mods_or_mods_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            quarantine_conflicting_mods(dir.path(), &BTreeMap::new(), "t")
                .unwrap()
                .is_empty()
        );
        write(dir.path(), "mods/a.jar", &fabric_jar("a", "1"));
        write(dir.path(), "config/x.toml", b"x");
        let report = quarantine_conflicting_mods(
            dir.path(),
            &managed(&[("config/x.toml", b"x")]),
            "t",
        )
        .unwrap();
        assert!(report.is_empty());
        assert!(dir.path().join("mods/a.jar").exists());
    }
}
