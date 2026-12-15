use aura_lens_core::{sha256_hex, validate_save_snapshot_rel_path};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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
}

#[cfg(target_os = "macos")]
fn query_diskutil_info(card_path: &Path) -> (String, Option<u64>, Option<u64>) {
    if !card_path.starts_with("/Volumes/") {
        return ("directory".into(), None, None);
    }
    let Ok(out) = Command::new("diskutil").args(["info", &card_path.display().to_string()]).output() else {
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

fn collect_apple_double(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String, u64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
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
            collect_apple_double(root, &path, out);
        }
    }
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

    let root_entry_count = fs::read_dir(card_path)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);

    let mut junk = Vec::new();
    collect_apple_double(card_path, card_path, &mut junk);
    let apple_double_count = junk.len();
    let apple_double_bytes: u64 = junk.iter().map(|(_, _, sz)| *sz).sum();
    let apple_double_samples: Vec<String> = junk.iter().take(12).map(|(_, r, _)| r.clone()).collect();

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

pub fn sweep_apple_double(card_path: &Path, dry_run: bool) -> Result<AppleDoubleSweepReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    let mut junk = Vec::new();
    collect_apple_double(card_path, card_path, &mut junk);

    let matched_count = junk.len();
    let mut deleted_count = 0usize;
    let mut reclaimed_bytes = 0u64;
    let mut sample_paths = Vec::new();

    for (abs, rel, sz) in junk {
        if sample_paths.len() < 16 {
            sample_paths.push(rel);
        }
        if dry_run {
            reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
        } else if fs::remove_file(&abs).is_ok() {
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

fn copy_dir_verified(src: &Path, dst: &Path) -> Result<(usize, u64), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    let mut files = 0usize;
    let mut bytes = 0u64;
    let entries = fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))?;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("._") {
            continue;
        }
        let sp = ent.path();
        let dp = dst.join(&name);
        let meta = fs::symlink_metadata(&sp)
            .map_err(|e| format!("Metadata error {}: {e}", sp.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let (cf, cb) = copy_dir_verified(&sp, &dp)?;
            files += cf;
            bytes = bytes.saturating_add(cb);
        } else if meta.is_file() {
            let data = fs::read(&sp).map_err(|e| format!("Read error {}: {e}", sp.display()))?;
            let expect = sha256_hex(&data);
            fs::write(&dp, &data).map_err(|e| format!("Write error {}: {e}", dp.display()))?;
            let read_back = fs::read(&dp).map_err(|e| format!("Verify error {}: {e}", dp.display()))?;
            if sha256_hex(&read_back) != expect {
                return Err(format!("Export verification mismatch for {}", dp.display()));
            }
            files += 1;
            bytes = bytes.saturating_add(data.len() as u64);
        }
    }
    Ok((files, bytes))
}

pub fn export_save_snapshot(
    card_path: &Path,
    snapshot_rel_path: &str,
    dest_dir: &Path,
) -> Result<SaveExportReport, String> {
    let clean_rel = validate_save_snapshot_rel_path(snapshot_rel_path)?;
    let canon_card = fs::canonicalize(card_path).unwrap_or_else(|_| card_path.to_path_buf());
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating export destination {}: {e}", dest_dir.display()))?;
    let canon_dest = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.to_path_buf());
    if canon_dest.starts_with(&canon_card) {
        return Err("Refusing to export save backups inside the source SD card".into());
    }

    let src = card_path.join(&clean_rel);
    if !src.is_dir() {
        return Err(format!("Snapshot directory not found: {clean_rel}"));
    }

    let snap_folder = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("save_snapshot");
    let target = dest_dir.join(snap_folder);
    let (file_count, total_bytes) = copy_dir_verified(&src, &target)?;

    Ok(SaveExportReport {
        snapshot_rel_path: clean_rel,
        export_dir: target.display().to_string(),
        file_count,
        total_bytes,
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
        let snap = card.path().join("3ds/Checkpoint/saves/0x000EC300 Zelda/20261215");
        fs::create_dir_all(&snap).unwrap();
        fs::write(snap.join("save.dat"), b"SAVEBYTES").unwrap();
        assert!(export_save_snapshot(card.path(), "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215", &card.path().join("out")).is_err());

        let mac_dest = TempDir::new().unwrap();
        let rep = export_save_snapshot(card.path(), "3ds/Checkpoint/saves/0x000EC300 Zelda/20261215", mac_dest.path()).unwrap();
        assert_eq!(rep.file_count, 1);
        assert_eq!(rep.total_bytes, 9);
    }
}
