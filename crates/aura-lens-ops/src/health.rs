use crate::atomic_fs::write_validated_atomic;
use crate::executor::resolve_confined_card_path;
use aura_lens_core::{
    is_incomplete_snapshot_dir_name, is_os_metadata_junk, sha256_hex,
    validate_save_snapshot_rel_path,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static EXPORT_STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardHealthReport {
    pub card_path: String,
    pub filesystem_type: String,
    pub allocation_block_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub fat32_ok: bool,
    pub cluster_size_ok: bool,
    pub apple_double_count: usize,
    pub apple_double_bytes: u64,
    pub apple_double_samples: Vec<String>,
    pub root_entry_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppleDoubleSweepReport {
    pub card_path: String,
    pub dry_run: bool,
    pub matched_count: usize,
    pub deleted_count: usize,
    pub reclaimed_bytes: u64,
    pub sample_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveExportReport {
    pub snapshot_rel_path: String,
    pub export_dir: String,
    pub file_count: usize,
    pub total_bytes: u64,
    #[serde(default)]
    pub excluded_entries: Vec<String>,
    #[serde(default)]
    pub provenance_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedFileRecord {
    pub rel_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[cfg(target_os = "macos")]
fn query_diskutil_info(card_path: &Path) -> (String, Option<u64>, Option<u64>) {
    if !card_path.starts_with("/Volumes/") {
        return ("directory".into(), None, None);
    }
    let Ok(out) = Command::new("diskutil")
        .args(["info", &card_path.display().to_string()])
        .output()
    else {
        return ("unknown".into(), None, None);
    };
    if !out.status.success() {
        return ("unknown".into(), None, None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut fs_type = "unknown".to_string();
    let mut block_sz: Option<u64> = None;
    let mut total_bytes: Option<u64> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Type (Bundle):") {
            let v = rest.trim();
            if !v.is_empty() {
                fs_type = v.to_string();
            }
        } else if let Some(rest) = trimmed.strip_prefix("File System Personality:") {
            let v = rest.trim();
            if !v.is_empty() {
                fs_type = v.to_string();
            }
        } else if let Some(rest) = trimmed.strip_prefix("Allocation Block Size:") {
            let num: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(v) = num.parse::<u64>() {
                block_sz = Some(v);
            }
        } else if trimmed.starts_with("Disk Size:") || trimmed.starts_with("Volume Total Space:") {
            if let Some(lparen) = trimmed.find('(') {
                let num: String = trimmed[lparen + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = num.parse::<u64>() {
                    total_bytes = Some(v);
                }
            }
        }
    }
    (fs_type, block_sz, total_bytes)
}

#[cfg(not(target_os = "macos"))]
fn query_diskutil_info(_card_path: &Path) -> (String, Option<u64>, Option<u64>) {
    ("directory".into(), None, None)
}

fn collect_apple_double(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(PathBuf, String, u64)>,
    budget: &mut usize,
) -> Result<(), String> {
    if dir
        .strip_prefix(root)
        .map_or(usize::MAX, |p| p.components().count())
        > 48
    {
        return Err("Folder nesting exceeds the safe scan limit.".into());
    }
    let entries =
        fs::read_dir(dir).map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
    for ent_res in entries {
        *budget = budget
            .checked_sub(1)
            .ok_or("Too many files for a safe scan.")?;
        let ent = ent_res.map_err(|e| format!("Failed iterating {}: {e}", dir.display()))?;
        let name = ent.file_name().to_string_lossy().into_owned();
        let path = ent.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("Failed reading metadata for {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() && (name.starts_with("._") || name == ".DS_Store") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((path, rel, meta.len()));
        } else if meta.is_dir() && name != ".Spotlight-V100" && name != ".Trashes" {
            collect_apple_double(root, &path, out, budget)?;
        }
    }
    Ok(())
}

pub fn inspect_card_health(card_path: &Path) -> Result<CardHealthReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }

    let (filesystem_type, allocation_block_bytes, total_bytes) = query_diskutil_info(card_path);
    let fs_lower = filesystem_type.to_ascii_lowercase();
    let fat32_ok = fs_lower == "directory" || fs_lower.contains("fat32") || fs_lower == "msdos";

    let cluster_size_ok = match (total_bytes, allocation_block_bytes) {
        (Some(tot), Some(blk)) if tot >= 64 * 1024 * 1024 * 1024 => blk >= 32 * 1024,
        _ => true,
    };

    let mut root_entry_count = 0usize;
    let root_entries = fs::read_dir(card_path)
        .map_err(|e| format!("Failed reading card root {}: {e}", card_path.display()))?;
    for entry_res in root_entries {
        let _ = entry_res
            .map_err(|e| format!("Failed iterating card root {}: {e}", card_path.display()))?;
        root_entry_count += 1;
    }

    let mut junk = Vec::new();
    collect_apple_double(card_path, card_path, &mut junk, &mut 250_000)?;
    let apple_double_count = junk.len();
    let apple_double_bytes: u64 = junk.iter().map(|(_, _, sz)| *sz).sum();
    let apple_double_samples: Vec<String> =
        junk.iter().take(12).map(|(_, r, _)| r.clone()).collect();

    let mut warnings = Vec::new();
    if !fat32_ok {
        warnings.push(format!(
            "Filesystem '{filesystem_type}' detected — 3DS & DS flashcarts require FAT32 (MBR)."
        ));
    }
    if !cluster_size_ok {
        warnings.push(format!(
            "SD card >= 64 GiB has {} B clusters (32 KiB+ recommended to reduce FAT32 fragmentation and 3DS boot lag).",
            allocation_block_bytes.unwrap_or(0)
        ));
    }
    if apple_double_count > 0 {
        warnings.push(format!(
            "Found {apple_double_count} macOS AppleDouble (._* / .DS_Store) metadata files cluttering ROM/title folders."
        ));
    }
    if root_entry_count > 64 {
        warnings.push(format!(
            "Root folder has {root_entry_count} entries; moving loose ROMs into /roms/nds keeps FAT lookup fast."
        ));
    }

    Ok(CardHealthReport {
        card_path: card_path.display().to_string(),
        filesystem_type,
        allocation_block_bytes,
        total_bytes,
        fat32_ok,
        cluster_size_ok,
        apple_double_count,
        apple_double_bytes,
        apple_double_samples,
        root_entry_count,
        warnings,
    })
}

pub fn sweep_apple_double(
    card_path: &Path,
    dry_run: bool,
) -> Result<AppleDoubleSweepReport, String> {
    let _guard = if dry_run {
        None
    } else {
        Some(crate::executor::VolumeWriteGuard::acquire(card_path)?)
    };
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    let canonical_root = fs::canonicalize(card_path).map_err(|e| e.to_string())?;
    let card_path = canonical_root.as_path();
    let mut junk = Vec::new();
    collect_apple_double(card_path, card_path, &mut junk, &mut 250_000)?;

    let matched_count = junk.len();
    let mut deleted_count = 0usize;
    let mut reclaimed_bytes = 0u64;
    let mut sample_paths = Vec::new();

    for (abs, rel, sz) in junk {
        if sample_paths.len() < 16 {
            sample_paths.push(rel.clone());
        }
        if dry_run {
            reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
        } else {
            if resolve_confined_card_path(card_path, &rel)? != abs {
                return Err("File location changed. Scan the card again.".into());
            }
            fs::remove_file(&abs).map_err(|e| format!("Could not remove metadata: {e}"))?;
            deleted_count += 1;
            reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
        }
    }

    Ok(AppleDoubleSweepReport {
        card_path: card_path.display().to_string(),
        dry_run,
        matched_count,
        deleted_count,
        reclaimed_bytes,
        sample_paths,
    })
}

struct CopyInventory {
    files: Vec<ExportedFileRecord>,
    excluded_entries: Vec<String>,
    total_bytes: u64,
}

fn collect_expected_export_tree(
    src: &Path,
    rel_prefix: &str,
    out: &mut BTreeMap<String, (u64, String)>,
) -> Result<(), String> {
    let entries =
        fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))?;
    for ent_res in entries {
        let ent = ent_res.map_err(|e| format!("Failed iterating {}: {e}", src.display()))?;
        let name = ent.file_name().to_string_lossy().into_owned();
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        if is_os_metadata_junk(&name) {
            continue;
        }
        let sp = ent.path();
        let meta = fs::symlink_metadata(&sp)
            .map_err(|e| format!("Metadata error {}: {e}", sp.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if is_incomplete_snapshot_dir_name(&name) {
                continue;
            }
            collect_expected_export_tree(&sp, &rel, out)?;
        } else if meta.is_file() {
            let bytes = fs::read(&sp).map_err(|e| format!("Read error {}: {e}", sp.display()))?;
            out.insert(rel, (bytes.len() as u64, sha256_hex(&bytes)));
        }
    }
    Ok(())
}

fn collect_actual_export_tree(
    dst: &Path,
    rel_prefix: &str,
    out: &mut BTreeMap<String, (u64, String)>,
) -> Result<(), String> {
    let entries =
        fs::read_dir(dst).map_err(|e| format!("Failed reading {}: {e}", dst.display()))?;
    for ent_res in entries {
        let ent = ent_res.map_err(|e| format!("Failed iterating {}: {e}", dst.display()))?;
        let name = ent.file_name().to_string_lossy().into_owned();
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        let dp = ent.path();
        let meta = fs::symlink_metadata(&dp)
            .map_err(|e| format!("Metadata error {}: {e}", dp.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("Unexpected symlink in export tree: {rel}"));
        }
        if meta.is_dir() {
            collect_actual_export_tree(&dp, &rel, out)?;
        } else if meta.is_file() {
            let bytes = fs::read(&dp).map_err(|e| format!("Read error {}: {e}", dp.display()))?;
            out.insert(rel, (bytes.len() as u64, sha256_hex(&bytes)));
        } else {
            return Err(format!("Unsupported entry in export tree: {rel}"));
        }
    }
    Ok(())
}

fn verify_exact_tree_parity(
    expected: &BTreeMap<String, (u64, String)>,
    target_dir: &Path,
    context_label: &str,
) -> Result<(), String> {
    let mut actual = BTreeMap::new();
    collect_actual_export_tree(target_dir, "", &mut actual)?;
    if &actual != expected {
        for (rel, (sz, sha)) in expected {
            match actual.get(rel) {
                None => {
                    return Err(format!(
                        "{context_label}: destination is missing expected file '{rel}'"
                    ));
                }
                Some((dsz, dsha)) if dsz != sz || dsha != sha => {
                    return Err(format!(
                        "{context_label}: file '{rel}' differs in destination"
                    ));
                }
                _ => {}
            }
        }
        for rel in actual.keys() {
            if !expected.contains_key(rel) {
                return Err(format!(
                    "{context_label}: destination contains unexpected extra file '{rel}'"
                ));
            }
        }
        return Err(format!("{context_label}: export tree parity mismatch"));
    }
    Ok(())
}

fn copy_dir_verified(
    src: &Path,
    dst: &Path,
    rel_prefix: &str,
    inv: &mut CopyInventory,
) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    let entries =
        fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))?;
    for ent_res in entries {
        let ent = ent_res.map_err(|e| format!("Failed iterating {}: {e}", src.display()))?;
        let name = ent.file_name().to_string_lossy().into_owned();
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        if is_os_metadata_junk(&name) {
            inv.excluded_entries.push(rel);
            continue;
        }
        let sp = ent.path();
        let dp = dst.join(&name);
        let meta = fs::symlink_metadata(&sp)
            .map_err(|e| format!("Metadata error {}: {e}", sp.display()))?;
        if meta.file_type().is_symlink() {
            inv.excluded_entries.push(rel);
            continue;
        }
        if meta.is_dir() {
            if is_incomplete_snapshot_dir_name(&name) {
                inv.excluded_entries.push(rel);
                continue;
            }
            copy_dir_verified(&sp, &dp, &rel, inv)?;
        } else if meta.is_file() {
            let data = fs::read(&sp).map_err(|e| format!("Read error {}: {e}", sp.display()))?;
            let expect = sha256_hex(&data);
            {
                let mut f =
                    File::create(&dp).map_err(|e| format!("Write error {}: {e}", dp.display()))?;
                f.write_all(&data)
                    .map_err(|e| format!("Write error {}: {e}", dp.display()))?;
                f.sync_all()
                    .map_err(|e| format!("Sync error {}: {e}", dp.display()))?;
            }
            let read_back =
                fs::read(&dp).map_err(|e| format!("Verify error {}: {e}", dp.display()))?;
            if read_back.len() != data.len() || sha256_hex(&read_back) != expect {
                return Err(format!("Export verification mismatch for {}", dp.display()));
            }
            let sz = data.len() as u64;
            inv.total_bytes = inv.total_bytes.saturating_add(sz);
            inv.files.push(ExportedFileRecord {
                rel_path: rel,
                size_bytes: sz,
                sha256: expect,
            });
        }
    }
    Ok(())
}

pub fn export_save_snapshot(
    card_path: &Path,
    snapshot_rel_path: &str,
    dest_dir: &Path,
) -> Result<SaveExportReport, String> {
    let clean_rel = validate_save_snapshot_rel_path(snapshot_rel_path)?;
    if let Some(leaf) = Path::new(&clean_rel).file_name().and_then(|n| n.to_str())
        && is_incomplete_snapshot_dir_name(leaf)
    {
        return Err(format!(
            "Refusing to export incomplete staging/backup snapshot '{clean_rel}'."
        ));
    }
    let canon_card = fs::canonicalize(card_path).unwrap_or_else(|_| card_path.to_path_buf());
    fs::create_dir_all(dest_dir).map_err(|e| {
        format!(
            "Failed creating export destination {}: {e}",
            dest_dir.display()
        )
    })?;
    let canon_dest = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.to_path_buf());
    if canon_dest.starts_with(&canon_card) {
        return Err("Refusing to export save backups inside the source SD card".into());
    }

    let src = resolve_confined_card_path(card_path, &clean_rel)?;
    if !src.is_dir() {
        return Err(format!("Snapshot directory not found: {clean_rel}"));
    }

    let target = dest_dir.join(&clean_rel);
    let target_parent = target
        .parent()
        .ok_or_else(|| "Invalid export destination path".to_string())?;
    fs::create_dir_all(target_parent).map_err(|e| {
        format!(
            "Failed creating export parent {}: {e}",
            target_parent.display()
        )
    })?;

    // Always place provenance metadata OUTSIDE the exported payload folder (`P2-12`).
    let provenance_path = PathBuf::from(format!("{}.provenance.json", target.display()));
    match fs::symlink_metadata(&provenance_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed inspecting provenance {}: {e}",
                provenance_path.display()
            ));
        }
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "Export conflict: provenance path {} is not a regular file",
                    provenance_path.display()
                ));
            }
            let existing_raw = fs::read_to_string(&provenance_path).map_err(|e| {
                format!(
                    "Failed reading provenance {}: {e}",
                    provenance_path.display()
                )
            })?;
            let existing_val: serde_json::Value = serde_json::from_str(&existing_raw)
                .map_err(|e| format!("Corrupt provenance {}: {e}", provenance_path.display()))?;
            if existing_val
                .get("source_rel_path")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s != clean_rel)
            {
                return Err(format!(
                    "Export conflict: provenance at {} belongs to a different snapshot",
                    provenance_path.display()
                ));
            }
        }
    }

    let mut expected_tree = BTreeMap::new();
    collect_expected_export_tree(&src, "", &mut expected_tree)?;

    let target_exists = match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => {
            return Err(format!(
                "Failed inspecting export target {}: {e}",
                target.display()
            ));
        }
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(format!(
                    "Export conflict: destination {} already exists and is not a directory",
                    target.display()
                ));
            }
            verify_exact_tree_parity(&expected_tree, &target, "Export conflict")?;
            true
        }
    };

    // Stage into a unique temporary sibling directory, verify exact tree parity, then promote atomically.
    let seq = EXPORT_STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let leaf_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("snapshot");
    let stage_dir = target_parent.join(format!(
        ".{leaf_name}.export_stage_{}_{seq}",
        std::process::id()
    ));
    if fs::symlink_metadata(&stage_dir).is_ok() {
        return Err(format!(
            "Export staging collision at {}",
            stage_dir.display()
        ));
    }

    let mut inv = CopyInventory {
        files: Vec::new(),
        excluded_entries: Vec::new(),
        total_bytes: 0,
    };

    let stage_res = (|| -> Result<(), String> {
        copy_dir_verified(&src, &stage_dir, "", &mut inv)?;
        verify_exact_tree_parity(
            &expected_tree,
            &stage_dir,
            "Staged export verification failed",
        )?;

        if !target_exists {
            fs::rename(&stage_dir, &target).map_err(|e| {
                format!(
                    "Failed promoting staged export {} -> {}: {e}",
                    stage_dir.display(),
                    target.display()
                )
            })?;
            verify_exact_tree_parity(
                &expected_tree,
                &target,
                "Promoted export verification failed",
            )?;
        } else {
            // Identical target already verified with exact parity; discard redundant stage dir.
            let _ = fs::remove_dir_all(&stage_dir);
        }
        Ok(())
    })();

    if let Err(err) = stage_res {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(err);
    }

    inv.files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    inv.excluded_entries.sort();

    let exported_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let provenance_bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "source_rel_path": clean_rel,
        "exported_unix": exported_unix,
        "files": inv.files,
        "excluded_entries": inv.excluded_entries,
    }))
    .map_err(|e| format!("Failed serializing save provenance: {e}"))?;
    write_validated_atomic(&provenance_path, &provenance_bytes, |b| {
        serde_json::from_slice::<serde_json::Value>(b).is_ok_and(|v| v.is_object())
    })?;

    Ok(SaveExportReport {
        snapshot_rel_path: clean_rel,
        export_dir: target.display().to_string(),
        file_count: inv.files.len(),
        total_bytes: inv.total_bytes,
        excluded_entries: inv.excluded_entries,
        provenance_path: provenance_path.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn apple_double_sweep_never_touches_games_and_exports_saves_safely() {
        let card = TempDir::new().unwrap();
        fs::create_dir_all(card.path().join("roms/nds")).unwrap();
        fs::write(card.path().join("roms/nds/Chrono.nds"), b"ROM").unwrap();
        fs::write(card.path().join("roms/nds/._Chrono.nds"), b"JUNK1").unwrap();
        fs::write(card.path().join(".DS_Store"), b"JUNK22").unwrap();

        let health = inspect_card_health(card.path()).unwrap();
        assert_eq!(health.apple_double_count, 2);
        assert_eq!(health.apple_double_bytes, 11);

        let dry = sweep_apple_double(card.path(), true).unwrap();
        assert!(dry.dry_run && dry.matched_count == 2 && dry.deleted_count == 0);
        assert!(card.path().join("roms/nds/._Chrono.nds").is_file());

        let clean = sweep_apple_double(card.path(), false).unwrap();
        assert_eq!(clean.deleted_count, 2);
        assert!(card.path().join("roms/nds/Chrono.nds").is_file());
        assert!(!card.path().join("roms/nds/._Chrono.nds").exists());

        // Verified save export refuses writing inside SD card
        let snap = card
            .path()
            .join("3ds/Checkpoint/saves/0x000EC300 Zelda/20261215");
        fs::create_dir_all(&snap).unwrap();
        fs::write(snap.join("save.dat"), b"SAVEBYTES").unwrap();
        assert!(
            export_save_snapshot(
                card.path(),
                "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215",
                &card.path().join("out")
            )
            .is_err()
        );

        let mac_dest = TempDir::new().unwrap();
        let rep = export_save_snapshot(
            card.path(),
            "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215",
            mac_dest.path(),
        )
        .unwrap();
        assert_eq!(rep.file_count, 1);
        assert_eq!(rep.total_bytes, 9);
        assert!(Path::new(&rep.provenance_path).is_file());
    }

    #[test]
    fn save_export_preserves_rel_paths_keeps_hidden_save_state_inventories_junk_and_refuses_conflicts()
     {
        let card = TempDir::new().unwrap();
        let dest = TempDir::new().unwrap();

        let snap_a_rel = "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215";
        let snap_b_rel = "3ds/Checkpoint/saves/0x000AA100 Mario/20261215";
        let snap_a = card.path().join(snap_a_rel);
        let snap_b = card.path().join(snap_b_rel);
        fs::create_dir_all(&snap_a).unwrap();
        fs::create_dir_all(&snap_b).unwrap();

        // Same-named snapshots in different subtrees + hidden save state + OS junk
        fs::write(snap_a.join("save.dat"), b"ZELDA_DATA").unwrap();
        fs::write(snap_a.join(".meta"), b"META_V1").unwrap();
        fs::write(snap_a.join(".save_cfg"), b"CFG=1").unwrap();
        fs::write(snap_a.join(".DS_Store"), b"JUNK").unwrap();
        fs::write(snap_a.join("._save.dat"), b"APPLEDOUBLE").unwrap();

        fs::write(snap_b.join("save.dat"), b"MARIO_DATA").unwrap();

        let rep_a = export_save_snapshot(card.path(), snap_a_rel, dest.path()).unwrap();
        let rep_b = export_save_snapshot(card.path(), snap_b_rel, dest.path()).unwrap();

        assert_ne!(rep_a.export_dir, rep_b.export_dir);
        assert_eq!(
            fs::read(dest.path().join(snap_a_rel).join("save.dat")).unwrap(),
            b"ZELDA_DATA"
        );
        assert_eq!(
            fs::read(dest.path().join(snap_b_rel).join("save.dat")).unwrap(),
            b"MARIO_DATA"
        );
        // Legitimate hidden save state MUST be preserved
        assert_eq!(
            fs::read(dest.path().join(snap_a_rel).join(".meta")).unwrap(),
            b"META_V1"
        );
        assert_eq!(
            fs::read(dest.path().join(snap_a_rel).join(".save_cfg")).unwrap(),
            b"CFG=1"
        );
        // OS junk MUST be skipped and inventoried
        assert!(!dest.path().join(snap_a_rel).join(".DS_Store").exists());
        assert!(!dest.path().join(snap_a_rel).join("._save.dat").exists());
        assert_eq!(rep_a.file_count, 3);
        assert_eq!(
            rep_a.excluded_entries,
            vec![".DS_Store".to_string(), "._save.dat".to_string()]
        );

        let prov: serde_json::Value =
            serde_json::from_slice(&fs::read(&rep_a.provenance_path).unwrap()).unwrap();
        assert_eq!(prov["source_rel_path"], snap_a_rel);
        assert_eq!(prov["files"].as_array().unwrap().len(), 3);
        assert_eq!(prov["excluded_entries"].as_array().unwrap().len(), 2);

        // Mutate source save.dat and attempt export to same dest -> must return conflict error
        fs::write(snap_a.join("save.dat"), b"ZELDA_CHANGED").unwrap();
        let err = export_save_snapshot(card.path(), snap_a_rel, dest.path()).unwrap_err();
        assert!(err.contains("conflict"));
        // Existing exported file remains undamaged
        assert_eq!(
            fs::read(dest.path().join(snap_a_rel).join("save.dat")).unwrap(),
            b"ZELDA_DATA"
        );
    }

    #[test]
    fn p2_12_export_stages_cleanly_keeps_provenance_outside_payload_and_enforces_exact_parity() {
        let card = TempDir::new().unwrap();
        let dest = TempDir::new().unwrap();

        let snap_rel = "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215";
        let snap = card.path().join(snap_rel);
        fs::create_dir_all(snap.join("sub.part")).unwrap();
        fs::write(snap.join("save.dat"), b"ZELDA_DATA").unwrap();
        fs::write(snap.join(".hidden_state"), b"STATE").unwrap();
        fs::write(snap.join("sub.part/partial.bin"), b"INCOMPLETE").unwrap();

        let rep = export_save_snapshot(card.path(), snap_rel, dest.path()).unwrap();
        // Provenance MUST sit outside the payload folder!
        assert!(!Path::new(&rep.provenance_path).starts_with(&rep.export_dir));
        assert!(Path::new(&rep.provenance_path).is_file());
        assert!(!Path::new(&rep.export_dir).join("provenance.json").exists());
        assert!(!Path::new(&rep.export_dir).join("sub.part").exists());
        assert_eq!(rep.file_count, 2);

        // Pre-existing destination with an extra unexpected file MUST fail tree parity
        fs::write(Path::new(&rep.export_dir).join("stale_extra.dat"), b"EXTRA").unwrap();
        let parity_err = export_save_snapshot(card.path(), snap_rel, dest.path()).unwrap_err();
        assert!(parity_err.contains("extra file") || parity_err.contains("conflict"));
    }
}
