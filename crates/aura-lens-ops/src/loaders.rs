use crate::executor::VolumeWriteGuard;
use aura_lens_core::{
    LUMEN_LOADERS_DIR_REL, PICO_ACTIVE_DIR_REL, PICO_BACKUP_DIR_REL, PICO_SWAP_JOURNAL_REL,
    PicoLoaderInventory, inspect_pico_loaders, parse_pico_loader_7_header, sanitize_loader_pack_id,
    sha256_hex,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PicoSwapJournal {
    schema_version: u32,
    target_pack_id: String,
    sha256_9: String,
    sha256_7: String,
    started_at: u64,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn atomic_write_synced(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.swap.tmp",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("loader")
    );
    let tmp = dest.with_file_name(tmp_name);
    let mut f = File::create(&tmp)
        .map_err(|e| format!("Failed creating temp file {}: {e}", tmp.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("Failed writing temp file {}: {e}", tmp.display()))?;
    f.sync_all()
        .map_err(|e| format!("Failed syncing temp file {}: {e}", tmp.display()))?;
    drop(f);
    fs::rename(&tmp, dest)
        .map_err(|e| format!("Failed finalizing file {}: {e}", dest.display()))?;
    Ok(())
}

fn write_verified_bin(dest: &Path, bytes: &[u8], expected_sha256: &str) -> Result<(), String> {
    let mut f = File::create(dest)
        .map_err(|e| format!("Failed creating {}: {e}", dest.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    f.sync_all()
        .map_err(|e| format!("Failed syncing {}: {e}", dest.display()))?;
    drop(f);

    let read_back = fs::read(dest)
        .map_err(|e| format!("Failed verifying {}: {e}", dest.display()))?;
    if sha256_hex(&read_back) != expected_sha256 {
        return Err(format!(
            "SHA-256 verification mismatch after writing {}",
            dest.display()
        ));
    }
    Ok(())
}

fn is_ignored_name(name: &str) -> bool {
    name.starts_with("._") || name == ".DS_Store"
}

fn preserve_non_loader_tree(src_dir: &Path, dst_dir: &Path, is_root: bool) -> Result<(), String> {
    let entries = fs::read_dir(src_dir)
        .map_err(|e| format!("Failed reading backup directory {}: {e}", src_dir.display()))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("Failed reading backup entry: {e}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_ignored_name(&name) {
            continue;
        }
        if is_root && (name == "picoLoader9.bin" || name == "picoLoader7.bin") {
            continue;
        }

        let src_path = entry.path();
        let meta = fs::symlink_metadata(&src_path)
            .map_err(|e| format!("Failed inspecting {}: {e}", src_path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }

        let dst_path = dst_dir.join(&name);
        if meta.is_dir() {
            fs::create_dir_all(&dst_path)
                .map_err(|e| format!("Failed creating {}: {e}", dst_path.display()))?;
            preserve_non_loader_tree(&src_path, &dst_path, false)?;
        } else if meta.is_file() && !dst_path.exists() {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "Failed preserving {} -> {}: {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
        }
    }
    Ok(())
}

fn recover_interrupted_swap(pico_dir: &Path, pico_bak: &Path) -> Result<(), String> {
    if !pico_bak.exists() {
        return Ok(());
    }

    if !pico_dir.exists() {
        fs::rename(pico_bak, pico_dir).map_err(|e| {
            format!(
                "Failed recovering interrupted swap ({} -> {}): {e}",
                pico_bak.display(),
                pico_dir.display()
            )
        })?;
        return Ok(());
    }

    let has_complete_active =
        pico_dir.join("picoLoader9.bin").is_file() && pico_dir.join("picoLoader7.bin").is_file();
    if !has_complete_active {
        fs::remove_dir_all(pico_dir).map_err(|e| {
            format!(
                "Failed removing incomplete {} during swap recovery: {e}",
                pico_dir.display()
            )
        })?;
        fs::rename(pico_bak, pico_dir).map_err(|e| {
            format!(
                "Failed restoring {} -> {} during swap recovery: {e}",
                pico_bak.display(),
                pico_dir.display()
            )
        })?;
    } else {
        preserve_non_loader_tree(pico_bak, pico_dir, true)?;
        fs::remove_dir_all(pico_bak).map_err(|e| {
            format!(
                "Failed cleaning up stale backup {}: {e}",
                pico_bak.display()
            )
        })?;
    }

    Ok(())
}

/// Atomically switches the active `/_pico` loader binaries to `/_lumen/loaders/<pack_id>/`.
///
/// Guarded by `VolumeWriteGuard`, writes `/_lumen/.pico_swap.json`, moves `/_pico` to `/_pico.bak`,
/// copies verified `picoLoader9.bin` and `picoLoader7.bin` into `/_pico` (while preserving user
/// files such as `settings.json`, `biosnds7.rom`, `usrcheat.dat`, and `covers/`), and removes
/// `/_pico.bak` and `/_lumen/.pico_swap.json` once verified.
pub fn switch_active_pico_loader(
    card_path: &Path,
    pack_id: &str,
) -> Result<PicoLoaderInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }

    let clean_id = sanitize_loader_pack_id(pack_id).map_err(|e| e.message)?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;

    let pack_dir = card_path.join(LUMEN_LOADERS_DIR_REL).join(&clean_id);
    let src_9 = pack_dir.join("picoLoader9.bin");
    let src_7 = pack_dir.join("picoLoader7.bin");
    if !src_9.is_file() || !src_7.is_file() {
        return Err(format!(
            "Loader pack '{clean_id}' is missing picoLoader9.bin or picoLoader7.bin under /{LUMEN_LOADERS_DIR_REL}/{clean_id}/"
        ));
    }

    let bytes_9 = fs::read(&src_9)
        .map_err(|e| format!("Failed reading {}: {e}", src_9.display()))?;
    let bytes_7 = fs::read(&src_7)
        .map_err(|e| format!("Failed reading {}: {e}", src_7.display()))?;
    if bytes_9.is_empty() || bytes_7.is_empty() {
        return Err(format!(
            "Loader pack '{clean_id}' contains an empty loader binary."
        ));
    }

    parse_pico_loader_7_header(&bytes_7, bytes_9.len() as u64, bytes_7.len() as u64)
        .map_err(|e| format!("Loader pack '{clean_id}' has invalid picoLoader7.bin: {}", e.message))?;

    let sha256_9 = sha256_hex(&bytes_9);
    let sha256_7 = sha256_hex(&bytes_7);

    let pico_dir = card_path.join(PICO_ACTIVE_DIR_REL);
    let pico_bak = card_path.join(PICO_BACKUP_DIR_REL);
    let swap_journal_path = card_path.join(PICO_SWAP_JOURNAL_REL);

    recover_interrupted_swap(&pico_dir, &pico_bak)?;

    let journal = PicoSwapJournal {
        schema_version: 1,
        target_pack_id: clean_id.clone(),
        sha256_9: sha256_9.clone(),
        sha256_7: sha256_7.clone(),
        started_at: unix_now(),
    };
    let journal_bytes = serde_json::to_vec_pretty(&journal)
        .map_err(|e| format!("Failed serializing .pico_swap.json: {e}"))?;
    atomic_write_synced(&swap_journal_path, &journal_bytes)?;

    let had_existing_pico = pico_dir.exists();
    if had_existing_pico {
        fs::rename(&pico_dir, &pico_bak).map_err(|e| {
            format!(
                "Failed backing up {} -> {}: {e}",
                pico_dir.display(),
                pico_bak.display()
            )
        })?;
    }

    let swap_result: Result<(), String> = (|| {
        fs::create_dir_all(&pico_dir)
            .map_err(|e| format!("Failed creating {}: {e}", pico_dir.display()))?;
        write_verified_bin(&pico_dir.join("picoLoader9.bin"), &bytes_9, &sha256_9)?;
        write_verified_bin(&pico_dir.join("picoLoader7.bin"), &bytes_7, &sha256_7)?;
        if had_existing_pico && pico_bak.exists() {
            preserve_non_loader_tree(&pico_bak, &pico_dir, true)?;
        }
        Ok(())
    })();

    if let Err(err) = swap_result {
        if had_existing_pico && pico_bak.exists() {
            let _ = fs::remove_dir_all(&pico_dir);
            let _ = fs::rename(&pico_bak, &pico_dir);
        }
        return Err(err);
    }

    if pico_bak.exists() {
        fs::remove_dir_all(&pico_bak).map_err(|e| {
            format!(
                "Swapped /_pico successfully, but failed removing backup {}: {e}",
                pico_bak.display()
            )
        })?;
    }
    if swap_journal_path.is_file() {
        fs::remove_file(&swap_journal_path).map_err(|e| {
            format!(
                "Swapped /_pico successfully, but failed removing swap journal {}: {e}",
                swap_journal_path.display()
            )
        })?;
    }

    inspect_pico_loaders(card_path).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::PLE1_MAGIC;
    use tempfile::TempDir;

    fn build_loader7_bin(entry_point: u32, api_version: u16) -> Vec<u8> {
        let mut buf = vec![0u8; 0x500];
        buf[0x00..0x04].copy_from_slice(&entry_point.to_le_bytes());
        buf[0x0A..0x0C].copy_from_slice(&api_version.to_le_bytes());
        buf[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());
        buf
    }

    #[test]
    fn switch_active_pico_loader_swaps_bins_preserves_user_files_and_cleans_up_journal() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let rasalopa_9 = b"RASALOPA-9";
        let rasalopa_7 = build_loader7_bin(0x0380_0500, 4);
        let dsigm_9 = b"DSIGM-9";
        let dsigm_7 = build_loader7_bin(0x0380_048C, 5);

        fs::create_dir_all(root.join("_lumen/loaders/rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader9.bin"), rasalopa_9).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader7.bin"), &rasalopa_7).unwrap();

        fs::create_dir_all(root.join("_lumen/loaders/dsigm")).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader9.bin"), dsigm_9).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader7.bin"), &dsigm_7).unwrap();

        fs::create_dir_all(root.join("_pico/covers/nds")).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), rasalopa_9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &rasalopa_7).unwrap();
        fs::write(root.join("_pico/settings.json"), b"{\"theme\":\"sakura\"}").unwrap();
        fs::write(root.join("_pico/covers/nds/ABCD.bmp"), b"BMPDATA").unwrap();

        let inv = switch_active_pico_loader(root, "dsigm").unwrap();
        assert_eq!(inv.active_pack_id.as_deref(), Some("dsigm"));
        assert!(inv.has_active_pico);
        assert_eq!(inv.active_bin_info.as_ref().unwrap().api_version, 5);

        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), dsigm_9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), dsigm_7);
        assert_eq!(
            fs::read(root.join("_pico/settings.json")).unwrap(),
            b"{\"theme\":\"sakura\"}"
        );
        assert_eq!(
            fs::read(root.join("_pico/covers/nds/ABCD.bmp")).unwrap(),
            b"BMPDATA"
        );
        assert!(!root.join("_pico.bak").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
    }

    #[test]
    fn switch_active_pico_loader_recovers_from_interrupted_swap() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let rasalopa_9 = b"RASALOPA-9";
        let rasalopa_7 = build_loader7_bin(0x0380_0500, 4);

        fs::create_dir_all(root.join("_lumen/loaders/rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader9.bin"), rasalopa_9).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader7.bin"), &rasalopa_7).unwrap();

        // Simulate prior crash after `_pico -> _pico.bak` rename.
        fs::create_dir_all(root.join("_pico.bak")).unwrap();
        fs::write(root.join("_pico.bak/picoLoader9.bin"), b"OLD9").unwrap();
        fs::write(
            root.join("_pico.bak/picoLoader7.bin"),
            build_loader7_bin(0x0380_0490, 4),
        )
        .unwrap();
        fs::write(root.join("_pico.bak/settings.json"), b"{\"preserved\":true}").unwrap();
        fs::write(root.join("_lumen/.pico_swap.json"), b"{\"target_pack_id\":\"old\"}").unwrap();

        let inv = switch_active_pico_loader(root, "rasalopa").unwrap();
        assert_eq!(inv.active_pack_id.as_deref(), Some("rasalopa"));
        assert!(inv.warnings.is_empty());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), rasalopa_9);
        assert_eq!(
            fs::read(root.join("_pico/settings.json")).unwrap(),
            b"{\"preserved\":true}"
        );
        assert!(!root.join("_pico.bak").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
    }

    #[test]
    fn switch_active_pico_loader_rejects_missing_or_unsafe_pack_id() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let orig_9 = b"ORIG9";
        let orig_7 = build_loader7_bin(0x0380_0500, 4);
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), orig_9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &orig_7).unwrap();

        assert!(switch_active_pico_loader(root, "nonexistent").is_err());
        assert!(switch_active_pico_loader(root, "../evil").is_err());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig_9);
        assert!(!root.join("_pico.bak").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
    }
}
