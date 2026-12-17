use crate::atomic_fs::{self, CandidateState};
use crate::executor::{VolumeWriteGuard, resolve_confined_card_path};
use aura_lens_core::{
    LUMEN_LOADERS_DIR_REL, PICO_ACTIVE_DIR_REL, PICO_SWAP_JOURNAL_REL, PICO_TX_DIR_REL,
    PICO_TX_NEW_DIR_REL, PICO_TX_PREV_DIR_REL, PicoLoaderInventory, inspect_pico_loaders,
    parse_pico_loader_images, sanitize_loader_pack_id, sha256_hex,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TX_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicoSwapJournalV2 {
    pub schema_version: u32,
    pub tx_id: String,
    pub writer: String,
    pub phase: String,
    pub target_pack_id: String,
    pub had_prev9: bool,
    pub had_prev7: bool,
    pub prev_sha9: String,
    pub prev_sha7: String,
    pub new_sha9: String,
    pub new_sha7: String,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_safe_tx_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn normalize_tx_pack_id(raw: &str) -> Result<String, String> {
    let clean = sanitize_loader_pack_id(raw).map_err(|e| e.message)?;
    let mut normalized: String = clean
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if normalized.is_empty() {
        normalized = "custom".into();
    }
    Ok(normalized)
}

fn is_valid_swap_phase(phase: &str) -> bool {
    matches!(
        phase,
        "STAGING" | "BACKING_UP" | "COMMITTING" | "VERIFYING" | "ROLLBACK_DONE"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeStatus {
    Regular,
    Absent,
}

fn probe_regular_file(path: &Path) -> Result<ProbeStatus, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(ProbeStatus::Absent),
        Err(e) => Err(format!("Failed inspecting {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "Expected regular file at {}, found symlink or directory.",
                    path.display()
                ));
            }
            Ok(ProbeStatus::Regular)
        }
    }
}

fn probe_dir_or_absent(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("Failed inspecting {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(format!(
                    "Expected directory at {}, found symlink or non-directory.",
                    path.display()
                ));
            }
            Ok(true)
        }
    }
}

pub fn parse_pico_swap_journal_v2(raw: &str) -> Result<PicoSwapJournalV2, String> {
    let mut j: PicoSwapJournalV2 = serde_json::from_str(raw)
        .map_err(|e| format!("Invalid _lumen/.pico_swap.json format: {e}"))?;

    if j.schema_version != 2 {
        return Err(format!(
            "Unsupported .pico_swap.json schemaVersion {} (expected 2)",
            j.schema_version
        ));
    }
    if !is_safe_tx_token(&j.tx_id) {
        return Err("Invalid txId in .pico_swap.json".into());
    }
    if j.writer != "lumen" && j.writer != "aura-lens" {
        return Err(format!("Unsupported .pico_swap.json writer '{}'", j.writer));
    }
    if !is_valid_swap_phase(&j.phase) {
        return Err(format!("Unknown .pico_swap.json phase '{}'", j.phase));
    }
    if !is_safe_tx_token(&j.target_pack_id) {
        return Err("Invalid targetPackId in .pico_swap.json".into());
    }

    if j.had_prev9 {
        if !is_hex64(&j.prev_sha9) {
            return Err("Invalid prevSha9 in .pico_swap.json".into());
        }
        j.prev_sha9 = j.prev_sha9.to_ascii_lowercase();
    } else if !j.prev_sha9.is_empty() {
        return Err("Unexpected prevSha9 when hadPrev9 is false".into());
    }

    if j.had_prev7 {
        if !is_hex64(&j.prev_sha7) {
            return Err("Invalid prevSha7 in .pico_swap.json".into());
        }
        j.prev_sha7 = j.prev_sha7.to_ascii_lowercase();
    } else if !j.prev_sha7.is_empty() {
        return Err("Unexpected prevSha7 when hadPrev7 is false".into());
    }

    if !is_hex64(&j.new_sha9) || !is_hex64(&j.new_sha7) {
        return Err("Invalid newSha9/newSha7 in .pico_swap.json".into());
    }
    j.new_sha9 = j.new_sha9.to_ascii_lowercase();
    j.new_sha7 = j.new_sha7.to_ascii_lowercase();

    Ok(j)
}

fn is_valid_journal_v2_bytes(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|s| parse_pico_swap_journal_v2(s).is_ok())
}

struct TxPaths {
    lumen_dir: std::path::PathBuf,
    tx_root: std::path::PathBuf,
    new_dir: std::path::PathBuf,
    prev_dir: std::path::PathBuf,
    journal_path: std::path::PathBuf,
    pico_dir: std::path::PathBuf,
    dst9: std::path::PathBuf,
    dst7: std::path::PathBuf,
    prev9: std::path::PathBuf,
    prev7: std::path::PathBuf,
    new9: std::path::PathBuf,
    new7: std::path::PathBuf,
}

impl TxPaths {
    fn for_card(card_path: &Path) -> Result<Self,String> {
        let path = |rel: &str| resolve_confined_card_path(card_path,rel);
        let loader = |dir: &str, cpu: u8| path(&format!("{dir}/picoLoader{cpu}.bin"));
        Ok(Self {
            lumen_dir: path("_lumen")?,
            tx_root: path(PICO_TX_DIR_REL)?,
            journal_path: path(PICO_SWAP_JOURNAL_REL)?,
            dst9: loader(PICO_ACTIVE_DIR_REL,9)?,
            dst7: loader(PICO_ACTIVE_DIR_REL,7)?,
            prev9: loader(PICO_TX_PREV_DIR_REL,9)?,
            prev7: loader(PICO_TX_PREV_DIR_REL,7)?,
            new9: loader(PICO_TX_NEW_DIR_REL,9)?,
            new7: loader(PICO_TX_NEW_DIR_REL,7)?,
            pico_dir: path(PICO_ACTIVE_DIR_REL)?,
            prev_dir: path(PICO_TX_PREV_DIR_REL)?,
            new_dir: path(PICO_TX_NEW_DIR_REL)?,
        })
    }
}

fn file_matches_sha256_checked(path: &Path, expected_hex: &str) -> Result<bool, String> {
    if !is_hex64(expected_hex) {
        return Ok(false);
    }
    match probe_regular_file(path)? {
        ProbeStatus::Absent => Ok(false),
        ProbeStatus::Regular => {
            let bytes =
                fs::read(path).map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
            Ok(sha256_hex(&bytes) == expected_hex.to_ascii_lowercase())
        }
    }
}

fn file_matches_sha256(path: &Path, expected_hex: &str) -> bool {
    file_matches_sha256_checked(path, expected_hex).unwrap_or(false)
}

fn validate_loader_pair_files(path9: &Path, path7: &Path) -> Result<(), String> {
    let bytes_9 =
        fs::read(path9).map_err(|e| format!("Failed reading {}: {e}", path9.display()))?;
    let bytes_7 =
        fs::read(path7).map_err(|e| format!("Failed reading {}: {e}", path7.display()))?;
    parse_pico_loader_images(&bytes_9, &bytes_7)
        .map(|_| ())
        .map_err(|e| format!("Invalid Pico-Loader image pair: {}", e.message))
}

fn verify_active_pair_with_sha_and_image(
    path9: &Path,
    path7: &Path,
    sha9: &str,
    sha7: &str,
) -> Result<(), String> {
    if !file_matches_sha256_checked(path9, sha9)? {
        return Err(format!("{} SHA-256 mismatch", path9.display()));
    }
    if !file_matches_sha256_checked(path7, sha7)? {
        return Err(format!("{} SHA-256 mismatch", path7.display()));
    }
    validate_loader_pair_files(path9, path7)
}

fn remove_if_present_checked(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Failed inspecting {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || meta.is_dir() {
                return Err(format!(
                    "Refusing to remove non-regular file {}",
                    path.display()
                ));
            }
            fs::remove_file(path)
                .map_err(|e| format!("Failed removing {}: {e}", path.display()))
        }
    }
}

fn remove_protocol_file_and_temps(base_path: &Path) -> Result<(), String> {
    remove_if_present_checked(base_path)?;
    remove_if_present_checked(&atomic_fs::part_path_for(base_path))?;
    remove_if_present_checked(&atomic_fs::bak_path_for(base_path))?;
    Ok(())
}

fn write_journal_v2(journal_path: &Path, j: &PicoSwapJournalV2) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(j)
        .map_err(|e| format!("Failed serializing .pico_swap.json: {e}"))?;
    atomic_fs::write_validated_atomic(journal_path, &bytes, is_valid_journal_v2_bytes)
}

fn write_verified_loader_bin(
    dest: &Path,
    bytes: &[u8],
    expected_sha: &str,
) -> Result<(), String> {
    let expected = expected_sha.to_ascii_lowercase();
    atomic_fs::write_validated_atomic(dest, bytes, |b| sha256_hex(b) == expected)
}

fn make_tx_id(new_sha9: &str) -> String {
    let seq = TX_SEQ.fetch_add(1, Ordering::Relaxed);
    let prefix = if new_sha9.len() >= 8 {
        &new_sha9[..8]
    } else {
        "tx"
    };
    format!("al_{prefix}_{seq}")
}

fn prev_backup_ready(j: &PicoSwapJournalV2, p: &TxPaths) -> bool {
    if j.had_prev9 && !file_matches_sha256(&p.prev9, &j.prev_sha9) {
        return false;
    }
    if j.had_prev7 && !file_matches_sha256(&p.prev7, &j.prev_sha7) {
        return false;
    }
    if j.had_prev9 && j.had_prev7 && validate_loader_pair_files(&p.prev9, &p.prev7).is_err() {
        return false;
    }
    true
}

fn restore_active_from_prev(j: &PicoSwapJournalV2, p: &TxPaths) -> Result<(), String> {
    if !prev_backup_ready(j, p) {
        return Err("Swap backup missing or corrupt in _lumen/.pico_tx/prev".into());
    }
    fs::create_dir_all(&p.pico_dir)
        .map_err(|e| format!("Failed ensuring {}: {e}", p.pico_dir.display()))?;

    if j.had_prev9 {
        if !file_matches_sha256_checked(&p.dst9, &j.prev_sha9)? {
            let b9 = fs::read(&p.prev9)
                .map_err(|e| format!("Failed reading backup {}: {e}", p.prev9.display()))?;
            write_verified_loader_bin(&p.dst9, &b9, &j.prev_sha9)?;
        }
    } else {
        remove_protocol_file_and_temps(&p.dst9)?;
    }

    if j.had_prev7 {
        if !file_matches_sha256_checked(&p.dst7, &j.prev_sha7)? {
            let b7 = fs::read(&p.prev7)
                .map_err(|e| format!("Failed reading backup {}: {e}", p.prev7.display()))?;
            write_verified_loader_bin(&p.dst7, &b7, &j.prev_sha7)?;
        }
    } else {
        remove_protocol_file_and_temps(&p.dst7)?;
    }

    verify_live_matches_prev(j, p)
}

fn verify_live_matches_prev(j: &PicoSwapJournalV2, p: &TxPaths) -> Result<(), String> {
    if j.had_prev9 && j.had_prev7 {
        verify_active_pair_with_sha_and_image(&p.dst9, &p.dst7, &j.prev_sha9, &j.prev_sha7)?;
    } else {
        if j.had_prev9 {
            if !file_matches_sha256_checked(&p.dst9, &j.prev_sha9)? {
                return Err("Restored picoLoader9.bin SHA-256 mismatch".into());
            }
        } else if probe_regular_file(&p.dst9)? != ProbeStatus::Absent {
            return Err("Unexpected picoLoader9.bin present after rollback".into());
        }
        if j.had_prev7 {
            if !file_matches_sha256_checked(&p.dst7, &j.prev_sha7)? {
                return Err("Restored picoLoader7.bin SHA-256 mismatch".into());
            }
        } else if probe_regular_file(&p.dst7)? != ProbeStatus::Absent {
            return Err("Unexpected picoLoader7.bin present after rollback".into());
        }
    }

    Ok(())
}

fn forward_complete_from_new(j: &PicoSwapJournalV2, p: &TxPaths) -> Result<(), String> {
    verify_active_pair_with_sha_and_image(&p.new9, &p.new7, &j.new_sha9, &j.new_sha7)?;
    fs::create_dir_all(&p.pico_dir)
        .map_err(|e| format!("Failed ensuring {}: {e}", p.pico_dir.display()))?;

    if !file_matches_sha256(&p.dst9, &j.new_sha9) {
        let b9 = fs::read(&p.new9)
            .map_err(|e| format!("Failed reading staged {}: {e}", p.new9.display()))?;
        write_verified_loader_bin(&p.dst9, &b9, &j.new_sha9)?;
    }
    if !file_matches_sha256(&p.dst7, &j.new_sha7) {
        let b7 = fs::read(&p.new7)
            .map_err(|e| format!("Failed reading staged {}: {e}", p.new7.display()))?;
        write_verified_loader_bin(&p.dst7, &b7, &j.new_sha7)?;
    }

    verify_active_pair_with_sha_and_image(&p.dst9, &p.dst7, &j.new_sha9, &j.new_sha7)
}

fn cleanup_transaction_state(p: &TxPaths) -> Result<(), String> {
    if probe_dir_or_absent(&p.tx_root)? {
        fs::remove_dir_all(&p.tx_root).map_err(|e| {
            format!(
                "Failed removing transaction directory {}: {e}",
                p.tx_root.display()
            )
        })?;
    }
    remove_protocol_file_and_temps(&p.journal_path)?;
    Ok(())
}

fn inspect_journal_candidate(path: &Path) -> CandidateState {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => CandidateState::Absent,
        Err(_) => CandidateState::Unreadable,
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => CandidateState::Invalid,
        Ok(_) => match fs::read(path) {
            Err(_) => CandidateState::Unreadable,
            Ok(bytes) => {
                if !bytes.is_empty() && is_valid_journal_v2_bytes(&bytes) {
                    CandidateState::Verified
                } else {
                    CandidateState::Invalid
                }
            }
        },
    }
}

fn recover_loader_protocol_file(
    path: &Path,
    sha_a: Option<&str>,
    sha_b: Option<&str>,
) -> Result<(), String> {
    atomic_fs::recover_atomic_file_with_state(path, |_cand, bytes| {
        if bytes.is_empty() {
            return CandidateState::Invalid;
        }
        let actual = sha256_hex(bytes);
        let ok_a = sha_a.is_some_and(|exp| is_hex64(exp) && actual == exp.to_ascii_lowercase());
        let ok_b = sha_b.is_some_and(|exp| is_hex64(exp) && actual == exp.to_ascii_lowercase());
        if ok_a || ok_b {
            CandidateState::Verified
        } else {
            CandidateState::Invalid
        }
    })
}

/// Recovers any interrupted unified v2 Pico-Loader transaction (`_lumen/.pico_swap.json` +
/// `_lumen/.pico_tx/{new,prev}`), supporting cross-writer recovery (`writer == "lumen"` or
/// `"aura-lens"`). Preserves malformed/unknown or unreadable journals untouched and returns `Err(...)`.
/// Never moves/deletes `_pico/` or touches unrelated files/subdirs (including `*.bak`/`*.part`)
/// inside `_pico/`.
pub fn recover_pico_swap_v2(card_path: &Path) -> Result<bool, String> {
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    recover_pico_swap_locked(card_path)
}

fn recover_pico_swap_locked(card_path: &Path) -> Result<bool, String> {
    let p = TxPaths::for_card(card_path)?;
    let journal_part = atomic_fs::part_path_for(&p.journal_path);
    let journal_bak = atomic_fs::bak_path_for(&p.journal_path);

    let j_state = inspect_journal_candidate(&p.journal_path);
    let bak_state = inspect_journal_candidate(&journal_bak);
    let part_state = inspect_journal_candidate(&journal_part);

    if matches!(j_state, CandidateState::Unreadable)
        || matches!(bak_state, CandidateState::Unreadable)
        || matches!(part_state, CandidateState::Unreadable)
    {
        return Err(
            "Blocked: unreadable _lumen/.pico_swap.json or fragment (preserved untouched)."
                .into(),
        );
    }

    if !matches!(j_state, CandidateState::Absent)
        || !matches!(bak_state, CandidateState::Absent)
        || !matches!(part_state, CandidateState::Absent)
    {
        if !matches!(j_state, CandidateState::Verified)
            && !matches!(bak_state, CandidateState::Verified)
            && !matches!(part_state, CandidateState::Verified)
        {
            return Err(
                "Blocked: malformed or unknown _lumen/.pico_swap.json found (preserved untouched for inspection)."
                    .into(),
            );
        }
        atomic_fs::recover_atomic_file(&p.journal_path, is_valid_journal_v2_bytes)?;
    }

    if probe_regular_file(&p.journal_path)? == ProbeStatus::Absent {
        if probe_dir_or_absent(&p.tx_root)? {
            fs::remove_dir_all(&p.tx_root).map_err(|e| {
                format!(
                    "Failed cleaning stale transaction folder {}: {e}",
                    p.tx_root.display()
                )
            })?;
        }
        return Ok(false);
    }

    // Parse v2 journal strictly. NEVER delete malformed or unknown schema/phase journals!
    let raw_journal = fs::read_to_string(&p.journal_path).map_err(|e| {
        format!(
            "Blocked reading swap journal {}: {e}",
            p.journal_path.display()
        )
    })?;
    let mut j = parse_pico_swap_journal_v2(&raw_journal).map_err(|e| {
        format!("Blocked by unknown or invalid _lumen/.pico_swap.json (preserved untouched): {e}")
    })?;

    // Recover .bak/.part ONLY for the 6 protocol-owned loader paths using expected SHA-256s (never sweep /_pico!).
    let prev9_opt = j.had_prev9.then_some(j.prev_sha9.as_str());
    let prev7_opt = j.had_prev7.then_some(j.prev_sha7.as_str());
    recover_loader_protocol_file(&p.dst9, Some(j.new_sha9.as_str()), prev9_opt)?;
    recover_loader_protocol_file(&p.dst7, Some(j.new_sha7.as_str()), prev7_opt)?;
    recover_loader_protocol_file(&p.prev9, prev9_opt, None)?;
    recover_loader_protocol_file(&p.prev7, prev7_opt, None)?;
    recover_loader_protocol_file(&p.new9, Some(j.new_sha9.as_str()), None)?;
    recover_loader_protocol_file(&p.new7, Some(j.new_sha7.as_str()), None)?;

    match j.phase.as_str() {
        "STAGING" | "BACKING_UP" => {
            let active_intact = verify_live_matches_prev(&j, &p).is_ok();
            if !active_intact {
                restore_active_from_prev(&j, &p)?;
            }
            cleanup_transaction_state(&p)?;
            Ok(true)
        }
        "COMMITTING" => {
            // P0-09: Only roll back to prev when prior pair was complete and backed up;
            // when prior pair was absent/incomplete, forward-complete verified new pair!
            if j.had_prev9 && j.had_prev7 && prev_backup_ready(&j, &p) {
                restore_active_from_prev(&j, &p)?;
                j.phase = "ROLLBACK_DONE".into();
                write_journal_v2(&p.journal_path, &j)?;
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            if forward_complete_from_new(&j, &p).is_ok() {
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            if verify_active_pair_with_sha_and_image(&p.dst9, &p.dst7, &j.new_sha9, &j.new_sha7)
                .is_ok()
            {
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            if restore_active_from_prev(&j, &p).is_ok() {
                j.phase = "ROLLBACK_DONE".into();
                write_journal_v2(&p.journal_path, &j)?;
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            Err("Swap recovery at COMMITTING failed: neither prev backup nor new staged pair could be verified.".into())
        }
        "VERIFYING" => {
            if verify_active_pair_with_sha_and_image(&p.dst9, &p.dst7, &j.new_sha9, &j.new_sha7)
                .is_ok()
            {
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            if forward_complete_from_new(&j, &p).is_ok() {
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            if restore_active_from_prev(&j, &p).is_ok() {
                j.phase = "ROLLBACK_DONE".into();
                write_journal_v2(&p.journal_path, &j)?;
                cleanup_transaction_state(&p)?;
                return Ok(true);
            }
            Err("Swap recovery at VERIFYING failed: neither active/new pair nor prev backup could be verified.".into())
        }
        "ROLLBACK_DONE" => {
            if verify_live_matches_prev(&j, &p).is_err() {
                restore_active_from_prev(&j, &p)?;
            }
            cleanup_transaction_state(&p)?;
            Ok(true)
        }
        other => Err(format!("Unsupported .pico_swap.json phase '{other}'")),
    }
}

/// Core unified v2 transaction runner (caller MUST already hold `VolumeWriteGuard`).
pub(crate) fn install_pico_loader_binaries_tx_inner(
    card_path: &Path,
    pack_id: &str,
    bytes_9: &[u8],
    bytes_7: &[u8],
) -> Result<(), String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }

    let clean_pack_id = normalize_tx_pack_id(pack_id)?;

    // 1. Recover any pending transaction first; block cleanly if journal is unknown/corrupt.
    recover_pico_swap_locked(card_path)?;

    // 2. Validate incoming pair BEFORE touching /_pico or /_lumen/.pico_tx!
    parse_pico_loader_images(bytes_9, bytes_7).map_err(|e| {
        format!(
            "Loader pack '{clean_pack_id}' has invalid Pico-Loader binary bounds/header: {}",
            e.message
        )
    })?;

    let new_sha9 = sha256_hex(bytes_9);
    let new_sha7 = sha256_hex(bytes_7);
    let p = TxPaths::for_card(card_path)?;

    let had_prev9 = probe_regular_file(&p.dst9)? == ProbeStatus::Regular;
    let had_prev7 = probe_regular_file(&p.dst7)? == ProbeStatus::Regular;
    let prev_bytes_9 = if had_prev9 {
        Some(
            fs::read(&p.dst9)
                .map_err(|e| format!("Failed reading active {}: {e}", p.dst9.display()))?,
        )
    } else {
        None
    };
    let prev_bytes_7 = if had_prev7 {
        Some(
            fs::read(&p.dst7)
                .map_err(|e| format!("Failed reading active {}: {e}", p.dst7.display()))?,
        )
    } else {
        None
    };
    let prev_sha9 = prev_bytes_9.as_deref().map(sha256_hex).unwrap_or_default();
    let prev_sha7 = prev_bytes_7.as_deref().map(sha256_hex).unwrap_or_default();

    fs::create_dir_all(&p.lumen_dir)
        .map_err(|e| format!("Failed creating {}: {e}", p.lumen_dir.display()))?;
    if p.tx_root.exists() {
        fs::remove_dir_all(&p.tx_root)
            .map_err(|e| format!("Failed clearing {}: {e}", p.tx_root.display()))?;
    }
    fs::create_dir_all(&p.new_dir)
        .map_err(|e| format!("Failed creating {}: {e}", p.new_dir.display()))?;
    fs::create_dir_all(&p.prev_dir)
        .map_err(|e| format!("Failed creating {}: {e}", p.prev_dir.display()))?;
    fs::create_dir_all(&p.pico_dir)
        .map_err(|e| format!("Failed creating {}: {e}", p.pico_dir.display()))?;

    let mut journal = PicoSwapJournalV2 {
        schema_version: 2,
        tx_id: make_tx_id(&new_sha9),
        writer: "aura-lens".into(),
        phase: "STAGING".into(),
        target_pack_id: clean_pack_id,
        had_prev9,
        had_prev7,
        prev_sha9,
        prev_sha7,
        new_sha9: new_sha9.clone(),
        new_sha7: new_sha7.clone(),
    };

    // Phase 1: STAGING
    write_journal_v2(&p.journal_path, &journal)?;
    if let Err(err) = (|| -> Result<(), String> {
        write_verified_loader_bin(&p.new9, bytes_9, &new_sha9)?;
        write_verified_loader_bin(&p.new7, bytes_7, &new_sha7)?;
        verify_active_pair_with_sha_and_image(&p.new9, &p.new7, &new_sha9, &new_sha7)
    })() {
        let _ = recover_pico_swap_locked(card_path);
        return Err(err);
    }

    // Phase 2: BACKING_UP
    journal.phase = "BACKING_UP".into();
    if let Err(err) = (|| -> Result<(), String> {
        write_journal_v2(&p.journal_path, &journal)?;
        if let Some(ref b9) = prev_bytes_9 {
            write_verified_loader_bin(&p.prev9, b9, &journal.prev_sha9)?;
        }
        if let Some(ref b7) = prev_bytes_7 {
            write_verified_loader_bin(&p.prev7, b7, &journal.prev_sha7)?;
        }
        Ok(())
    })() {
        let _ = recover_pico_swap_locked(card_path);
        return Err(err);
    }

    // Phase 3: COMMITTING (ONLY replace /_pico/picoLoader9.bin and /_pico/picoLoader7.bin!)
    journal.phase = "COMMITTING".into();
    if let Err(err) = (|| -> Result<(), String> {
        write_journal_v2(&p.journal_path, &journal)?;
        write_verified_loader_bin(&p.dst9, bytes_9, &new_sha9)?;
        write_verified_loader_bin(&p.dst7, bytes_7, &new_sha7)?;
        Ok(())
    })() {
        let _ = recover_pico_swap_locked(card_path);
        return Err(err);
    }

    // Phase 4: VERIFYING
    journal.phase = "VERIFYING".into();
    if let Err(err) = write_journal_v2(&p.journal_path, &journal) {
        let _ = recover_pico_swap_locked(card_path);
        return Err(err);
    }

    if let Err(err) = verify_active_pair_with_sha_and_image(&p.dst9, &p.dst7, &new_sha9, &new_sha7)
    {
        if restore_active_from_prev(&journal, &p).is_ok() {
            journal.phase = "ROLLBACK_DONE".into();
            if write_journal_v2(&p.journal_path, &journal).is_ok() {
                cleanup_transaction_state(&p).map_err(|ce| format!("{err}; cleanup failed: {ce}"))?;
            }
        }
        return Err(err);
    }

    cleanup_transaction_state(&p)
}

/// Installs/replaces `/_pico/picoLoader9.bin` and `/_pico/picoLoader7.bin` using the unified v2
/// `_lumen/.pico_swap.json` transaction protocol, guarded by `VolumeWriteGuard`.
pub fn install_pico_loader_binaries_tx(
    card_path: &Path,
    pack_id: &str,
    bytes_9: &[u8],
    bytes_7: &[u8],
) -> Result<(), String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    install_pico_loader_binaries_tx_inner(card_path, pack_id, bytes_9, bytes_7)
}

/// Atomically switches the active `/_pico` loader binaries to `/_lumen/loaders/<pack_id>/`
/// via the unified v2 `_lumen/.pico_swap.json` transaction protocol (`P0-09`).
///
/// NEVER renames/moves/deletes `/_pico/` itself and NEVER sweeps arbitrary `*.bak`/`*.part` files
/// inside `/_pico/`, leaving `settings.json`, nested directories, and user files untouched.
pub fn switch_active_pico_loader(
    card_path: &Path,
    pack_id: &str,
) -> Result<PicoLoaderInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }

    let clean_id = sanitize_loader_pack_id(pack_id).map_err(|e| e.message)?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;

    let pack_dir = format!("{LUMEN_LOADERS_DIR_REL}/{clean_id}");
    let src_9 = resolve_confined_card_path(card_path, &format!("{pack_dir}/picoLoader9.bin"))?;
    let src_7 = resolve_confined_card_path(card_path, &format!("{pack_dir}/picoLoader7.bin"))?;
    if !src_9.is_file() || !src_7.is_file() {
        return Err(format!(
            "Loader pack '{clean_id}' is missing picoLoader9.bin or picoLoader7.bin under /{LUMEN_LOADERS_DIR_REL}/{clean_id}/"
        ));
    }

    let bytes_9 =
        fs::read(&src_9).map_err(|e| format!("Failed reading {}: {e}", src_9.display()))?;
    let bytes_7 =
        fs::read(&src_7).map_err(|e| format!("Failed reading {}: {e}", src_7.display()))?;

    install_pico_loader_binaries_tx_inner(card_path, &clean_id, &bytes_9, &bytes_7)?;
    inspect_pico_loaders(card_path).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::{PLE1_MAGIC, PLOAD_ARM7_VRAM_BASE};
    use tempfile::TempDir;

    fn build_loader9_bin(len: usize, fill: u8) -> Vec<u8> {
        vec![fill; len]
    }

    fn build_loader7_bin(
        len: usize,
        api_version: u16,
        entry_point: u32,
        with_ple1: bool,
        fill: u8,
    ) -> Vec<u8> {
        let mut buf = vec![fill; len];
        buf[0x00..0x04].copy_from_slice(&entry_point.to_le_bytes());
        buf[0x0A..0x0C].copy_from_slice(&api_version.to_le_bytes());
        if with_ple1 && len >= 0x48C {
            buf[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());
        }
        buf
    }

    fn seed_unrelated_pico_tree(root: &Path) {
        fs::create_dir_all(root.join("_pico/covers/nds")).unwrap();
        fs::create_dir_all(root.join("_pico/sub")).unwrap();
        fs::create_dir_all(root.join("_pico/cheats")).unwrap();
        fs::write(root.join("_pico/settings.json"), b"{\"theme\":\"sakura\"}").unwrap();
        fs::write(root.join("_pico/covers/nds/ABCD.bmp"), b"BMPDATA").unwrap();
        fs::write(root.join("_pico/sub/file.dat"), b"keep-sub-file").unwrap();
        fs::write(root.join("_pico/sub/custom.part"), b"keep-sub-part").unwrap();
        fs::write(root.join("_pico/legit.bak"), b"keep-legit-bak").unwrap();
        fs::write(root.join("_pico/legit.part"), b"keep-legit-part").unwrap();
        fs::write(root.join("_pico/cheats/game.dat"), b"keep-cheat").unwrap();
    }

    fn assert_unrelated_pico_tree_intact(root: &Path) {
        assert_eq!(
            fs::read(root.join("_pico/settings.json")).unwrap(),
            b"{\"theme\":\"sakura\"}"
        );
        assert_eq!(
            fs::read(root.join("_pico/covers/nds/ABCD.bmp")).unwrap(),
            b"BMPDATA"
        );
        assert_eq!(
            fs::read(root.join("_pico/sub/file.dat")).unwrap(),
            b"keep-sub-file"
        );
        assert_eq!(
            fs::read(root.join("_pico/sub/custom.part")).unwrap(),
            b"keep-sub-part"
        );
        assert_eq!(
            fs::read(root.join("_pico/legit.bak")).unwrap(),
            b"keep-legit-bak"
        );
        assert_eq!(
            fs::read(root.join("_pico/legit.part")).unwrap(),
            b"keep-legit-part"
        );
        assert_eq!(
            fs::read(root.join("_pico/cheats/game.dat")).unwrap(),
            b"keep-cheat"
        );
    }


    #[cfg(unix)]
    #[test]
    fn recovery_and_install_refuse_redirected_loader_roots() {
        for folder in ["_lumen","_pico"] {
            let card = tempfile::tempdir().unwrap();
            let external = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(external.path(),card.path().join(folder)).unwrap();
            let err = recover_pico_swap_v2(card.path()).unwrap_err();
            assert!(err.contains("Symlink"),"{err}");
            assert!(install_pico_loader_binaries_tx(card.path(),"demo",b"123",b"123").unwrap_err().contains("Symlink"));
            assert_eq!(fs::read_dir(external.path()).unwrap().count(),0);
        }
    }

    #[test]
    fn switch_active_pico_loader_swaps_bins_preserves_user_files_and_cleans_up_journal() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let rasalopa_9 = build_loader9_bin(2048, 0x51);
        let rasalopa_7 = build_loader7_bin(2048, 4, PLOAD_ARM7_VRAM_BASE + 0x500, true, 0x52);
        let dsigm_9 = build_loader9_bin(2049, 0x61);
        let dsigm_7 = build_loader7_bin(2048, 5, PLOAD_ARM7_VRAM_BASE + 0x48C, true, 0x62);

        fs::create_dir_all(root.join("_lumen/loaders/rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader9.bin"), &rasalopa_9).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader7.bin"), &rasalopa_7).unwrap();

        fs::create_dir_all(root.join("_lumen/loaders/dsigm")).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader9.bin"), &dsigm_9).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader7.bin"), &dsigm_7).unwrap();

        seed_unrelated_pico_tree(root);
        fs::write(root.join("_pico/picoLoader9.bin"), &rasalopa_9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &rasalopa_7).unwrap();

        let inv = switch_active_pico_loader(root, "dsigm").unwrap();
        assert_eq!(inv.active_pack_id.as_deref(), Some("dsigm"));
        assert!(inv.has_active_pico);
        assert_eq!(inv.active_bin_info.as_ref().unwrap().api_version, 5);

        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), dsigm_9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), dsigm_7);
        assert_unrelated_pico_tree_intact(root);
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
    }

    #[test]
    fn v2_cross_writer_swap_recovery_and_unknown_journal_rejection() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let orig9 = build_loader9_bin(2048, 0x51);
        let orig7 = build_loader7_bin(2048, 4, PLOAD_ARM7_VRAM_BASE + 0x490, true, 0x52);
        let next9 = build_loader9_bin(2049, 0x71);
        let next7 = build_loader7_bin(2048, 3, PLOAD_ARM7_VRAM_BASE + 0x490, false, 0x72);
        let orig_sha9 = sha256_hex(&orig9);
        let orig_sha7 = sha256_hex(&orig7);
        let next_sha9 = sha256_hex(&next9);
        let next_sha7 = sha256_hex(&next7);

        seed_unrelated_pico_tree(root);

        let make_journal = |writer: &str, phase: &str| {
            let j = PicoSwapJournalV2 {
                schema_version: 2,
                tx_id: "tx_cross_01".into(),
                writer: writer.into(),
                phase: phase.into(),
                target_pack_id: "upstream".into(),
                had_prev9: true,
                had_prev7: true,
                prev_sha9: orig_sha9.clone(),
                prev_sha7: orig_sha7.clone(),
                new_sha9: next_sha9.clone(),
                new_sha7: next_sha7.clone(),
            };
            serde_json::to_vec_pretty(&j).unwrap()
        };

        // 1. Lumen interrupted at STAGING -> aura-lens cleans tx & keeps orig
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), &orig9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &orig7).unwrap();
        fs::write(
            root.join("_lumen/.pico_tx/new/picoLoader9.bin.part"),
            b"partial",
        )
        .unwrap();
        fs::write(
            root.join("_lumen/.pico_swap.json"),
            make_journal("lumen", "STAGING"),
        )
        .unwrap();
        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), orig7);
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
        assert_unrelated_pico_tree_intact(root);

        // 2. Lumen interrupted at BACKING_UP -> aura-lens cleans tx & keeps orig
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader9.bin"), &next9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader7.bin"), &next7).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader9.bin.part"), b"half").unwrap();
        fs::write(
            root.join("_lumen/.pico_swap.json"),
            make_journal("lumen", "BACKING_UP"),
        )
        .unwrap();
        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), orig7);
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
        assert_unrelated_pico_tree_intact(root);

        // 3. Lumen interrupted at COMMITTING with protocol .part/.bak on picoLoader7.bin -> rolls back to prev, keeps user .bak/.part!
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader9.bin"), &orig9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader7.bin"), &orig7).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader9.bin"), &next9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader7.bin"), &next7).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), &next9).unwrap();
        fs::remove_file(root.join("_pico/picoLoader7.bin")).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin.part"), b"half").unwrap();
        fs::write(root.join("_pico/picoLoader7.bin.bak"), &orig7).unwrap();
        fs::write(
            root.join("_lumen/.pico_swap.json"),
            make_journal("lumen", "COMMITTING"),
        )
        .unwrap();
        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), orig7);
        assert!(!root.join("_pico/picoLoader7.bin.part").exists());
        assert!(!root.join("_pico/picoLoader7.bin.bak").exists());
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
        assert_unrelated_pico_tree_intact(root);

        // 4. aura-lens interrupted at VERIFYING -> finalizes forward to next (does NOT roll back)
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader9.bin"), &orig9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader7.bin"), &orig7).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader9.bin"), &next9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader7.bin"), &next7).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), &next9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &next7).unwrap();
        fs::write(
            root.join("_lumen/.pico_swap.json"),
            make_journal("aura-lens", "VERIFYING"),
        )
        .unwrap();
        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), next9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), next7);
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
        assert_unrelated_pico_tree_intact(root);

        // 5. Unknown/malformed journal returns Err and preserves journal, tx, and _pico untouched
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader9.bin"), &orig9).unwrap();
        let unknown_journal =
            b"{\n  \"schemaVersion\": 99,\n  \"writer\": \"future-tool\",\n  \"phase\": \"COMMITTING\"\n}\n";
        fs::write(root.join("_lumen/.pico_swap.json"), unknown_journal).unwrap();
        assert!(recover_pico_swap_v2(root).is_err());
        assert_eq!(
            fs::read(root.join("_lumen/.pico_swap.json")).unwrap(),
            unknown_journal
        );
        assert!(root.join("_lumen/.pico_tx/prev/picoLoader9.bin").is_file());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), next9);
        assert_unrelated_pico_tree_intact(root);

        // Subsequent install/switch attempt must also fail cleanly without clobbering unknown journal
        fs::create_dir_all(root.join("_lumen/loaders/rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader9.bin"), &orig9).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader7.bin"), &orig7).unwrap();
        assert!(switch_active_pico_loader(root, "rasalopa").is_err());
        assert_eq!(
            fs::read(root.join("_lumen/.pico_swap.json")).unwrap(),
            unknown_journal
        );
        assert_unrelated_pico_tree_intact(root);
    }

    #[test]
    fn switch_active_pico_loader_rejects_missing_unsafe_or_invalid_pack() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let orig_9 = build_loader9_bin(1024, 0x11);
        let orig_7 = build_loader7_bin(2048, 4, PLOAD_ARM7_VRAM_BASE + 0x500, true, 0x22);
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), &orig_9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &orig_7).unwrap();

        // Invalid loader bounds in pack must be rejected before touching /_pico or .pico_tx
        fs::create_dir_all(root.join("_lumen/loaders/badpack")).unwrap();
        fs::write(root.join("_lumen/loaders/badpack/picoLoader9.bin"), b"SHORT9").unwrap();
        fs::write(root.join("_lumen/loaders/badpack/picoLoader7.bin"), &orig_7).unwrap();

        assert!(switch_active_pico_loader(root, "nonexistent").is_err());
        assert!(switch_active_pico_loader(root, "../evil").is_err());
        assert!(switch_active_pico_loader(root, "badpack").is_err());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig_9);
        assert!(!root.join("_lumen/.pico_tx").exists());
        assert!(!root.join("_lumen/.pico_swap.json").exists());
    }

    #[test]
    fn p0_09_r2_08_p1_05_committing_no_prev_rollback_done_and_loader_header_bounds() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let next9 = build_loader9_bin(2048, 0x51);
        let next7 = build_loader7_bin(2048, 5, PLOAD_ARM7_VRAM_BASE + 0x48C, true, 0x52);
        let next_sha9 = sha256_hex(&next9);
        let next_sha7 = sha256_hex(&next7);

        // 1. P0-09: COMMITTING when no prior pair existed forward-completes verified new pair cleanly
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader9.bin"), &next9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/new/picoLoader7.bin"), &next7).unwrap();
        let j_no_prev = PicoSwapJournalV2 {
            schema_version: 2,
            tx_id: "tx_fresh_01".into(),
            writer: "aura-lens".into(),
            phase: "COMMITTING".into(),
            target_pack_id: "upstream".into(),
            had_prev9: false,
            had_prev7: false,
            prev_sha9: String::new(),
            prev_sha7: String::new(),
            new_sha9: next_sha9.clone(),
            new_sha7: next_sha7.clone(),
        };
        write_journal_v2(&root.join("_lumen/.pico_swap.json"), &j_no_prev).unwrap();

        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), next9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), next7);
        assert!(!root.join("_lumen/.pico_swap.json").exists());

        // 2. R2-08: ROLLBACK_DONE checks live prevSha and restores if mismatched
        let orig9 = build_loader9_bin(2048, 0x33);
        let orig7 = build_loader7_bin(2048, 4, PLOAD_ARM7_VRAM_BASE + 0x500, true, 0x34);
        let orig_sha9 = sha256_hex(&orig9);
        let orig_sha7 = sha256_hex(&orig7);
        fs::create_dir_all(root.join("_lumen/.pico_tx/prev")).unwrap();
        fs::create_dir_all(root.join("_lumen/.pico_tx/new")).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader9.bin"), &orig9).unwrap();
        fs::write(root.join("_lumen/.pico_tx/prev/picoLoader7.bin"), &orig7).unwrap();
        // Live dst9 still holds next9 (interrupted before rollback completed)
        fs::write(root.join("_pico/picoLoader9.bin"), &next9).unwrap();
        let j_rb_done = PicoSwapJournalV2 {
            schema_version: 2,
            tx_id: "tx_rb_01".into(),
            writer: "lumen".into(),
            phase: "ROLLBACK_DONE".into(),
            target_pack_id: "upstream".into(),
            had_prev9: true,
            had_prev7: true,
            prev_sha9: orig_sha9,
            prev_sha7: orig_sha7,
            new_sha9: next_sha9,
            new_sha7: next_sha7,
        };
        write_journal_v2(&root.join("_lumen/.pico_swap.json"), &j_rb_done).unwrap();
        assert!(recover_pico_swap_v2(root).unwrap());
        assert_eq!(fs::read(root.join("_pico/picoLoader9.bin")).unwrap(), orig9);
        assert_eq!(fs::read(root.join("_pico/picoLoader7.bin")).unwrap(), orig7);
        assert!(!root.join("_lumen/.pico_swap.json").exists());

        // 3. P1-05: Blank ARM9 (all 0xFF) and PLE1-overlapping entryPoint rejected
        let blank9 = build_loader9_bin(2048, 0xFF);
        assert!(install_pico_loader_binaries_tx(root, "blank9", &blank9, &next7).is_err());

        let overlap7 = build_loader7_bin(2048, 5, PLOAD_ARM7_VRAM_BASE + 0x484, true, 0x52);
        assert!(install_pico_loader_binaries_tx(root, "overlap7", &next9, &overlap7).is_err());
    }
}
