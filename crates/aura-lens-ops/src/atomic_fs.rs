use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub(crate) fn part_path_for(dst: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dst.display()))
}

pub(crate) fn bak_path_for(dst: &Path) -> PathBuf {
    PathBuf::from(format!("{}.bak", dst.display()))
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
}

fn read_file_fresh(path: &Path) -> Result<Vec<u8>, std::io::Error> {
    let mut f = File::open(path)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

fn is_valid_candidate<F>(path: &Path, validator: &F) -> bool
where
    F: Fn(&[u8]) -> bool,
{
    if !is_regular_file(path) {
        return false;
    }
    match read_file_fresh(path) {
        Ok(bytes) => !bytes.is_empty() && validator(&bytes),
        Err(_) => false,
    }
}

fn rename_over_file(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_err) if cfg!(windows) && is_regular_file(dst) => {
            fs::remove_file(dst)?;
            fs::rename(src, dst)
        }
        Err(err) => Err(err),
    }
}

/// Crash recovery that selects among `dst`, `.bak`, and `.part` by validating
/// candidate contents rather than trusting mere file existence.
pub(crate) fn recover_atomic_file<F>(dst: &Path, validator: F) -> Result<(), String>
where
    F: Fn(&[u8]) -> bool,
{
    let part = part_path_for(dst);
    let bak = bak_path_for(dst);

    if is_valid_candidate(dst, &validator) {
        if is_regular_file(&part) {
            fs::remove_file(&part).map_err(|e| {
                format!("Failed cleaning stale staging file {}: {e}", part.display())
            })?;
        }
        if is_regular_file(&bak) {
            fs::remove_file(&bak).map_err(|e| {
                format!("Failed cleaning stale backup file {}: {e}", bak.display())
            })?;
        }
        return Ok(());
    }

    if is_valid_candidate(&bak, &validator) {
        rename_over_file(&bak, dst).map_err(|e| {
            format!(
                "Failed recovering {} from {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
        if !is_valid_candidate(dst, &validator) {
            return Err(format!(
                "Recovered {} from {}, but post-recovery validation failed",
                dst.display(),
                bak.display()
            ));
        }
        if is_regular_file(&part) {
            let _ = fs::remove_file(&part);
        }
        return Ok(());
    }

    if is_valid_candidate(&part, &validator) {
        if is_regular_file(&bak) {
            let _ = fs::remove_file(&bak);
        }
        rename_over_file(&part, dst).map_err(|e| {
            format!(
                "Failed recovering {} from {}: {e}",
                dst.display(),
                part.display()
            )
        })?;
        if !is_valid_candidate(dst, &validator) {
            return Err(format!(
                "Recovered {} from {}, but post-recovery validation failed",
                dst.display(),
                part.display()
            ));
        }
        return Ok(());
    }

    // No valid candidate exists; clean up only invalid transient artifacts.
    if is_regular_file(&part) {
        let _ = fs::remove_file(&part);
    }
    if is_regular_file(&bak) {
        let _ = fs::remove_file(&bak);
    }
    Ok(())
}

/// Writes `bytes` via `<dst>.part` + `sync_all()` + `<dst>.bak` rotation + atomic rename,
/// preserving an existing valid `.bak` if `dst` is already corrupt/truncated, and verifying an
/// independent reopened readback of `dst` matches exact bytes and `validator` before deleting `.bak`.
pub(crate) fn write_validated_atomic<F>(dst: &Path, bytes: &[u8], validator: F) -> Result<(), String>
where
    F: Fn(&[u8]) -> bool,
{
    if bytes.is_empty() || !validator(bytes) {
        return Err(format!(
            "Refusing to write invalid or empty payload for {}",
            dst.display()
        ));
    }

    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory {}: {e}", parent.display()))?;
    }

    let part = part_path_for(dst);
    let bak = bak_path_for(dst);

    {
        let mut f = File::create(&part)
            .map_err(|e| format!("Failed creating temp file {}: {e}", part.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("Failed writing temp file {}: {e}", part.display()))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing temp file {}: {e}", part.display()))?;
    }

    match read_file_fresh(&part) {
        Ok(staged) if staged.len() == bytes.len() && staged == bytes && validator(&staged) => {}
        Ok(_) => {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "Staged readback verification failed for {}",
                part.display()
            ));
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "Failed reopening staged file {} for verification: {e}",
                part.display()
            ));
        }
    }

    let dst_valid = is_valid_candidate(dst, &validator);
    let bak_valid = is_valid_candidate(&bak, &validator);
    let mut rotated_dst_to_bak = false;
    let mut has_valid_bak = false;

    if dst_valid {
        if is_regular_file(&bak) {
            fs::remove_file(&bak).map_err(|e| {
                let _ = fs::remove_file(&part);
                format!(
                    "Failed removing stale backup {} before replacement: {e}",
                    bak.display()
                )
            })?;
        }
        if let Err(e) = fs::rename(dst, &bak) {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "Failed moving {} to backup {}: {e}",
                dst.display(),
                bak.display()
            ));
        }
        rotated_dst_to_bak = true;
        has_valid_bak = true;
    } else if bak_valid {
        // Preserve existing valid .bak when current dst is missing or already corrupt/truncated.
        has_valid_bak = true;
    } else if is_regular_file(&bak) {
        let _ = fs::remove_file(&bak);
    }

    if let Err(e) = rename_over_file(&part, dst) {
        if rotated_dst_to_bak && !dst.exists() && is_valid_candidate(&bak, &validator) {
            let _ = fs::rename(&bak, dst);
        }
        let _ = fs::remove_file(&part);
        return Err(format!(
            "Failed finalizing atomic replacement {}: {e}",
            dst.display()
        ));
    }

    let readback = match read_file_fresh(dst) {
        Ok(b) => b,
        Err(e) => {
            if rotated_dst_to_bak && is_valid_candidate(&bak, &validator) {
                let _ = rename_over_file(&bak, dst);
            }
            return Err(format!(
                "Failed reopening {} for post-write verification: {e}",
                dst.display()
            ));
        }
    };

    if readback.len() != bytes.len() || readback != bytes || !validator(&readback) {
        if rotated_dst_to_bak && is_valid_candidate(&bak, &validator) {
            let _ = rename_over_file(&bak, dst);
        }
        return Err(format!(
            "Post-write readback verification failed for {}: bytes mismatch",
            dst.display()
        ));
    }

    if has_valid_bak && is_regular_file(&bak) {
        fs::remove_file(&bak).map_err(|e| {
            format!(
                "Replaced {} successfully, but failed cleaning up backup {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
    }

    Ok(())
}
