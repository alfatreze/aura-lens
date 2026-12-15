use crate::verify::sha256_hex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveArchiveKind {
    CheckpointUserSave,
    CheckpointExtData,
    AuraNdsSave,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSnapshotInfo {
    pub snapshot_name: String,
    pub rel_path: String,
    pub kind: SaveArchiveKind,
    pub file_count: usize,
    pub total_bytes: u64,
    pub is_cartridge_save: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveTitleGroup {
    pub title_label: String,
    pub kind: SaveArchiveKind,
    pub snapshots: Vec<SaveSnapshotInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveBackupInventory {
    pub card_path: String,
    pub groups: Vec<SaveTitleGroup>,
    pub total_snapshots: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavePreviewFile {
    pub rel_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveRestorePreview {
    pub valid: bool,
    pub snapshot_rel_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub requires_safety_backup: bool,
    pub files: Vec<SavePreviewFile>,
}

pub fn is_os_metadata_junk(name: &str) -> bool {
    name == ".DS_Store"
        || name.starts_with("._")
        || name == ".Spotlight-V100"
        || name == ".Trashes"
        || name == ".fseventsd"
}

pub fn is_incomplete_snapshot_dir_name(name: &str) -> bool {
    is_os_metadata_junk(name)
        || name.starts_with('.')
        || name.ends_with(".part")
        || name.ends_with(".bak")
        || name.ends_with(".tmp")
}

fn count_files_recursive(dir: &Path) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry_res in entries {
        let Ok(entry) = entry_res else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_os_metadata_junk(&name) {
            continue;
        }
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let (cf, cb) = count_files_recursive(&p);
            files += cf;
            bytes = bytes.saturating_add(cb);
        } else if meta.is_file() {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (files, bytes)
}

fn scan_save_root(
    card_root: &Path,
    rel_root: &str,
    kind: SaveArchiveKind,
    groups: &mut Vec<SaveTitleGroup>,
) {
    let base = card_root.join(rel_root);
    let Ok(title_dirs) = fs::read_dir(&base) else {
        return;
    };
    for title_res in title_dirs {
        let Ok(title_ent) = title_res else {
            continue;
        };
        let title_name = title_ent.file_name().to_string_lossy().into_owned();
        let title_path = title_ent.path();
        let Ok(title_meta) = fs::symlink_metadata(&title_path) else {
            continue;
        };
        if is_incomplete_snapshot_dir_name(&title_name)
            || title_meta.file_type().is_symlink()
            || !title_meta.is_dir()
        {
            continue;
        }
        let mut snapshots = Vec::new();
        if let Ok(snaps) = fs::read_dir(&title_path) {
            for snap_res in snaps {
                let Ok(snap_ent) = snap_res else {
                    continue;
                };
                let snap_name = snap_ent.file_name().to_string_lossy().into_owned();
                let snap_path = snap_ent.path();
                let Ok(snap_meta) = fs::symlink_metadata(&snap_path) else {
                    continue;
                };
                if is_incomplete_snapshot_dir_name(&snap_name)
                    || snap_meta.file_type().is_symlink()
                    || !snap_meta.is_dir()
                {
                    continue;
                }
                let (file_count, total_bytes) = count_files_recursive(&snap_path);
                snapshots.push(SaveSnapshotInfo {
                    snapshot_name: snap_name.clone(),
                    rel_path: format!("{rel_root}/{title_name}/{snap_name}"),
                    kind,
                    file_count,
                    total_bytes,
                    is_cartridge_save: snap_name.to_ascii_lowercase().contains("cart"),
                });
            }
        }
        snapshots.sort_by(|a, b| b.snapshot_name.cmp(&a.snapshot_name));
        if !snapshots.is_empty() {
            groups.push(SaveTitleGroup {
                title_label: title_name,
                kind,
                snapshots,
            });
        }
    }
}

pub fn list_save_backups(card_root: &Path) -> SaveBackupInventory {
    let mut groups = Vec::new();
    scan_save_root(
        card_root,
        "3ds/Checkpoint/saves",
        SaveArchiveKind::CheckpointUserSave,
        &mut groups,
    );
    scan_save_root(
        card_root,
        "3ds/Checkpoint/extdata",
        SaveArchiveKind::CheckpointExtData,
        &mut groups,
    );
    scan_save_root(card_root, "_aura/saves", SaveArchiveKind::AuraNdsSave, &mut groups);

    let total_snapshots: usize = groups.iter().map(|g| g.snapshots.len()).sum();
    let total_bytes: u64 = groups
        .iter()
        .flat_map(|g| g.snapshots.iter())
        .map(|s| s.total_bytes)
        .sum();

    SaveBackupInventory {
        card_path: card_root.display().to_string(),
        groups,
        total_snapshots,
        total_bytes,
    }
}

pub fn validate_save_snapshot_rel_path(rel_path: &str) -> Result<String, String> {
    let clean = rel_path.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('\\') {
        return Err("Invalid save snapshot path".into());
    }
    let allowed = clean.starts_with("3ds/Checkpoint/saves/")
        || clean.starts_with("3ds/Checkpoint/extdata/")
        || clean.starts_with("_aura/saves/");
    if !allowed {
        return Err("Save snapshot path must reside under 3ds/Checkpoint/ or _aura/saves/".into());
    }
    if let Some(leaf) = clean.rsplit('/').next()
        && is_incomplete_snapshot_dir_name(leaf)
    {
        return Err(format!(
            "Refusing incomplete/staging save snapshot folder '{leaf}'."
        ));
    }
    Ok(clean.to_string())
}

fn collect_preview_files(root: &Path, dir: &Path, out: &mut Vec<SavePreviewFile>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed reading save snapshot {}: {e}", dir.display()))?;
    for ent_res in entries {
        let ent = ent_res.map_err(|e| {
            format!(
                "Directory enumeration error in save snapshot {}: {e}",
                dir.display()
            )
        })?;
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_os_metadata_junk(&name) {
            continue;
        }
        let p = ent.path();
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("Failed reading metadata {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_preview_files(root, &p, out)?;
        } else if meta.is_file() {
            let bytes = fs::read(&p)
                .map_err(|e| format!("Failed reading save file {}: {e}", p.display()))?;
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(SavePreviewFile {
                rel_path: rel,
                size_bytes: bytes.len() as u64,
                sha256: sha256_hex(&bytes),
            });
        }
    }
    Ok(())
}

pub fn preview_save_restore(card_root: &Path, snapshot_rel_path: &str) -> Result<SaveRestorePreview, String> {
    let rel = validate_save_snapshot_rel_path(snapshot_rel_path)?;
    let full = card_root.join(&rel);
    if !full.is_dir() {
        return Err(format!("Snapshot directory not found: {rel}"));
    }
    let mut files = Vec::new();
    collect_preview_files(&full, &full, &mut files)?;
    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    let total_bytes = files.iter().map(|f| f.size_bytes).sum();
    Ok(SaveRestorePreview {
        valid: !files.is_empty(),
        snapshot_rel_path: rel,
        file_count: files.len(),
        total_bytes,
        requires_safety_backup: true,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_checkpoint_saves_and_builds_dry_run_restore_preview() {
        let tmp = tempfile::tempdir().unwrap();
        let snap = tmp
            .path()
            .join("3ds/Checkpoint/saves/0x000EC300 A Link Between Worlds/20261215_slot1");
        fs::create_dir_all(&snap).unwrap();
        fs::write(snap.join("save00.bin"), b"HYRULE_SAVE").unwrap();

        let inv = list_save_backups(tmp.path());
        assert_eq!(inv.total_snapshots, 1);
        assert_eq!(inv.total_bytes, 11);
        assert_eq!(inv.groups[0].kind, SaveArchiveKind::CheckpointUserSave);

        let preview =
            preview_save_restore(tmp.path(), &inv.groups[0].snapshots[0].rel_path).unwrap();
        assert!(preview.valid);
        assert!(preview.requires_safety_backup);
        assert_eq!(preview.file_count, 1);
        assert_eq!(preview.files[0].rel_path, "save00.bin");

        assert!(validate_save_snapshot_rel_path("../../etc/passwd").is_err());
    }
}
