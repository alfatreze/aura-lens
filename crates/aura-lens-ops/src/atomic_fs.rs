use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CandidateState {
    Verified,
    Absent,
    Invalid,
    Unreadable,
}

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

fn inspect_candidate_with<F>(path: &Path, validator: &F) -> CandidateState
where
    F: Fn(&Path, &[u8]) -> CandidateState,
{
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return CandidateState::Absent,
        Err(_) => return CandidateState::Unreadable,
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return CandidateState::Invalid;
            }
        }
    }
    match read_file_fresh(path) {
        Ok(bytes) => {
            if bytes.is_empty() {
                CandidateState::Invalid
            } else {
                validator(path, &bytes)
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => CandidateState::Absent,
        Err(_) => CandidateState::Unreadable,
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

/// Crash recovery using a 4-state `CandidateState` (`Verified`, `Absent`, `Invalid`, `Unreadable`).
/// NEVER unlinks `.bak`/`.part` when any candidate is `Unreadable`, returning `Err(...)` instead (`R2-01`).
pub(crate) fn recover_atomic_file_with_state<F>(dst: &Path, validator: F) -> Result<(), String>
where
    F: Fn(&Path, &[u8]) -> CandidateState,
{
    let part = part_path_for(dst);
    let bak = bak_path_for(dst);

    let dst_state = inspect_candidate_with(dst, &validator);
    let bak_state = inspect_candidate_with(&bak, &validator);
    let part_state = inspect_candidate_with(&part, &validator);

    if dst_state == CandidateState::Unreadable
        || bak_state == CandidateState::Unreadable
        || part_state == CandidateState::Unreadable
    {
        return Err(format!(
            "Unreadable atomic file candidate for {} (dst={dst_state:?}, bak={bak_state:?}, part={part_state:?}); preserving backup/staging files",
            dst.display()
        ));
    }

    if dst_state == CandidateState::Verified {
        if part_state != CandidateState::Absent {
            fs::remove_file(&part).map_err(|e| {
                format!("Failed cleaning stale staging file {}: {e}", part.display())
            })?;
        }
        if bak_state != CandidateState::Absent {
            fs::remove_file(&bak).map_err(|e| {
                format!("Failed cleaning stale backup file {}: {e}", bak.display())
            })?;
        }
        return Ok(());
    }

    if bak_state == CandidateState::Verified {
        if dst_state == CandidateState::Invalid
            && fs::symlink_metadata(dst).is_ok_and(|m| m.is_dir())
        {
            return Err(format!(
                "Cannot recover {} from {}: destination is a directory",
                dst.display(),
                bak.display()
            ));
        }
        rename_over_file(&bak, dst).map_err(|e| {
            format!(
                "Failed recovering {} from {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
        if inspect_candidate_with(dst, &validator) != CandidateState::Verified {
            return Err(format!(
                "Recovered {} from {}, but post-recovery validation failed",
                dst.display(),
                bak.display()
            ));
        }
        if part_state != CandidateState::Absent {
            let _ = fs::remove_file(&part);
        }
        return Ok(());
    }

    if part_state == CandidateState::Verified {
        if bak_state != CandidateState::Absent {
            let _ = fs::remove_file(&bak);
        }
        rename_over_file(&part, dst).map_err(|e| {
            format!(
                "Failed recovering {} from {}: {e}",
                dst.display(),
                part.display()
            )
        })?;
        if inspect_candidate_with(dst, &validator) != CandidateState::Verified {
            return Err(format!(
                "Recovered {} from {}, but post-recovery validation failed",
                dst.display(),
                part.display()
            ));
        }
        return Ok(());
    }

    // Only remove confirmed readable-but-invalid transient artifacts (never Unreadable ones).
    if part_state == CandidateState::Invalid {
        fs::remove_file(&part).map_err(|e| {
            format!("Failed cleaning invalid staging file {}: {e}", part.display())
        })?;
    }
    if bak_state == CandidateState::Invalid {
        fs::remove_file(&bak).map_err(|e| {
            format!("Failed cleaning invalid backup file {}: {e}", bak.display())
        })?;
    }
    Ok(())
}

/// Crash recovery that selects among `dst`, `.bak`, and `.part` by validating
/// candidate contents rather than trusting mere file existence.
pub(crate) fn recover_atomic_file<F>(dst: &Path, validator: F) -> Result<(), String>
where
    F: Fn(&[u8]) -> bool,
{
    recover_atomic_file_with_state(dst, |_, bytes| {
        if validator(bytes) {
            CandidateState::Verified
        } else {
            CandidateState::Invalid
        }
    })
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
    let state_validator = |_: &Path, b: &[u8]| {
        if validator(b) {
            CandidateState::Verified
        } else {
            CandidateState::Invalid
        }
    };

    let dst_state = inspect_candidate_with(dst, &state_validator);
    let bak_state = inspect_candidate_with(&bak, &state_validator);
    if dst_state == CandidateState::Unreadable || bak_state == CandidateState::Unreadable {
        return Err(format!(
            "Refusing atomic replacement of {} while existing candidate is unreadable (dst={dst_state:?}, bak={bak_state:?})",
            dst.display()
        ));
    }

    {
        // Never truncate an existing path. It may alias a live save via a
        // hard link, redirect outside the card, or be the only recovery copy.
        match fs::symlink_metadata(&part) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed inspecting {}: {e}", part.display())),
            Ok(meta) if !meta.is_file() => {
                return Err(format!("Expected a regular staging file at {}", part.display()));
            }
            Ok(_) => {
                let staged = inspect_candidate_with(&part, &state_validator);
                if staged == CandidateState::Unreadable
                    || (staged == CandidateState::Verified
                        && dst_state != CandidateState::Verified
                        && bak_state != CandidateState::Verified)
                {
                    return Err(format!("Recover {} before replacing it.", part.display()));
                }
                fs::remove_file(&part)
                    .map_err(|e| format!("Failed clearing stale {}: {e}", part.display()))?;
            }
        }
        let mut f = File::create_new(&part)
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

    let mut rotated_dst_to_bak = false;
    let mut has_valid_bak = false;

    if dst_state == CandidateState::Verified {
        if bak_state != CandidateState::Absent {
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
    } else if bak_state == CandidateState::Verified {
        // Preserve existing valid .bak when current dst is missing or already corrupt/truncated.
        has_valid_bak = true;
    } else if bak_state == CandidateState::Invalid {
        let _ = fs::remove_file(&bak);
    }

    if let Err(e) = rename_over_file(&part, dst) {
        if rotated_dst_to_bak
            && !dst.exists()
            && inspect_candidate_with(&bak, &state_validator) == CandidateState::Verified
        {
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
            if rotated_dst_to_bak
                && inspect_candidate_with(&bak, &state_validator) == CandidateState::Verified
            {
                let _ = rename_over_file(&bak, dst);
            }
            return Err(format!(
                "Failed reopening {} for post-write verification: {e}",
                dst.display()
            ));
        }
    };

    if readback.len() != bytes.len() || readback != bytes || !validator(&readback) {
        if rotated_dst_to_bak
            && inspect_candidate_with(&bak, &state_validator) == CandidateState::Verified
        {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn staging_does_not_overwrite_link_targets() {
        let root = tempfile::tempdir().unwrap();
        let dst = root.path().join("game.sav");
        let part = part_path_for(&dst);
        let other = root.path().join("other.sav");
        fs::write(&other, b"other").unwrap();
        fs::write(&dst, b"first").unwrap();
        std::os::unix::fs::symlink(&other, &part).unwrap();
        assert!(write_validated_atomic(&dst, b"new", |_| true).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"other");
        assert_eq!(fs::read(&dst).unwrap(), b"first");
        fs::remove_file(&part).unwrap();
        fs::hard_link(&other, &part).unwrap();
        write_validated_atomic(&dst, b"new", |_| true).unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"other");
        assert_eq!(fs::read(&dst).unwrap(), b"new");
    }

    #[test]
    fn only_valid_staging_copy_survives_another_write() {
        let root = tempfile::tempdir().unwrap();
        let dst = root.path().join("game.sav");
        let part = part_path_for(&dst);
        fs::write(&part, b"progress").unwrap();
        assert!(write_validated_atomic(&dst, b"new", |_| true).is_err());
        assert_eq!(fs::read(&part).unwrap(), b"progress");
        recover_atomic_file(&dst, |_| true).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"progress");
    }
}
