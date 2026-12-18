use crate::atomic_fs::{self, CandidateState};
use crate::executor::{VolumeWriteGuard, resolve_confined_card_path};
use aura_lens_core::{
    ACTIVE_SAVE_OWNER_REL, AURA_DEFAULT_QUICK_RETURN, ActiveSaveOwnerRecord, ErrorCode,
    MAX_ACTIVE_SAVE_OWNERS_BYTES, MAX_PROFILES, PENDING_QUARANTINE_RECONCILE_REL,
    PROFILE_DELETE_JOURNAL_REL, PROFILE_QUARANTINE_REL, PROFILE_SWAP_JOURNAL_REL,
    PROFILES_MANIFEST_REL, PROFILES_ROOT_REL, PendingProfileDeleteJournal,
    ProfilesInventory,
    ProfilesManifest, SaveSnapshotManifest, UserProfile, canonicalize_rom_path,
    clamp_user_profile, collect_3ds_save_tree, default_owner_profile, default_profiles_manifest,
    enumerate_legacy_crc8_ds_sav_rel_paths, generate_uid8, inspect_profiles, is_strict_hex64,
    is_strict_uid8_token, parse_active_save_owner_manifest,
    parse_pending_profile_delete_journal, parse_pending_quarantine_reconcile,
    parse_pending_swap_journal, parse_profiles_manifest,
    profile_avatar_preset_color, resolve_effective_ds_sav_rel_path, sha256_hex,
    validate_and_normalize_manifest, validate_hotkey_set, validate_kid_lock_pin,
    validate_rel_path, validate_save_snapshot_manifest,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveTransferReport {
    pub from_uid8: String,
    pub to_uid8: String,
    pub source_rel_path: String,
    pub dest_rel_path: String,
    pub bytes_transferred: u64,
    pub sha256_hex: String,
    pub moved: bool,
    pub previous_dest_archived: Option<String>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_valid_profiles_manifest(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|raw| parse_profiles_manifest(raw).is_ok())
}

fn is_valid_user_profile(bytes: &[u8]) -> bool {
    serde_json::from_slice::<UserProfile>(bytes).is_ok_and(|p| {
        is_strict_uid8_token(&p.uid8)
            && aura_lens_core::is_valid_kid_lock_pin(&p.pin_combo)
            && is_valid_language_override(p.language_override)
    })
}

fn is_valid_language_override(v: i8) -> bool {
    (-1..=5).contains(&v)
}

fn is_valid_active_save_owner(bytes: &[u8]) -> bool {
    (bytes.len() as u64) <= MAX_ACTIVE_SAVE_OWNERS_BYTES
        && std::str::from_utf8(bytes)
            .ok()
            .is_some_and(|raw| parse_active_save_owner_manifest(raw).is_ok())
}

fn is_valid_pending_quarantine_reconcile(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|raw| parse_pending_quarantine_reconcile(raw).is_ok())
}

fn is_valid_pending_delete_journal(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|raw| parse_pending_profile_delete_journal(raw).is_ok())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DsSaveShaSidecar {
    size_bytes: u64,
    sha256: String,
}

fn ds_save_sidecar_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.sha256", path.display()))
}

fn is_valid_ds_save_sidecar(bytes: &[u8]) -> bool {
    serde_json::from_slice::<DsSaveShaSidecar>(bytes)
        .ok()
        .is_some_and(|s| s.size_bytes > 0 && is_strict_hex64(&s.sha256))
}

fn read_ds_save_sidecar(sidecar_path: &Path) -> Result<Option<DsSaveShaSidecar>, String> {
    match fs::symlink_metadata(sidecar_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!(
            "Failed inspecting DS save sidecar {}: {e}",
            sidecar_path.display()
        )),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "DS save sidecar {} is not a regular file",
                    sidecar_path.display()
                ));
            }
            if meta.len() > 262144 {
                return Err("DS save checksum metadata exceeds the maximum size.".into());
            }
            let raw = fs::read_to_string(sidecar_path).map_err(|e| {
                format!(
                    "Failed reading DS save sidecar {}: {e}",
                    sidecar_path.display()
                )
            })?;
            let parsed: DsSaveShaSidecar = serde_json::from_str(&raw).map_err(|e| {
                format!(
                    "Corrupt DS save sidecar {}: {e}",
                    sidecar_path.display()
                )
            })?;
            if parsed.size_bytes == 0 || !is_strict_hex64(&parsed.sha256) {
                return Err(format!(
                    "Invalid size/hash in DS save sidecar {}",
                    sidecar_path.display()
                ));
            }
            Ok(Some(parsed))
        }
    }
}

fn inspect_ds_save_candidate(dst: &Path, cand_path: &Path, bytes: &[u8]) -> CandidateState {
    if bytes.is_empty() {
        return CandidateState::Invalid;
    }
    let cand_sidecar_path = ds_save_sidecar_path(cand_path);
    let dst_sidecar_path = ds_save_sidecar_path(dst);
    let bak_path = atomic_fs::bak_path_for(dst);
    let part_path = atomic_fs::part_path_for(dst);
    let bak_sidecar_path = ds_save_sidecar_path(&bak_path);
    let part_sidecar_path = ds_save_sidecar_path(&part_path);

    // Metadata errors must preserve all generations for manual recovery.
    let read_sidecar_state = |path: &Path| {
        read_ds_save_sidecar(path).map_err(|_| CandidateState::Unreadable)
    };

    let cand_sidecar = match read_sidecar_state(&cand_sidecar_path) {
        Ok(s) => s,
        Err(st) => return st,
    };

    let matches_sc = |sc: &DsSaveShaSidecar| -> bool {
        bytes.len() as u64 == sc.size_bytes && sha256_hex(bytes) == sc.sha256.to_ascii_lowercase()
    };

    // Only transaction files have immutable checksums. Games write to the
    // canonical save in place, leaving a previous transfer's hash behind.
    if cand_path != dst && let Some(sc) = cand_sidecar {
        return if matches_sc(&sc) {
            CandidateState::Verified
        } else {
            CandidateState::Invalid
        };
    }

    // Check active transaction sidecars when candidate lacks its own sidecar.
    let part_sc = match read_sidecar_state(&part_sidecar_path) {
        Ok(s) => s,
        Err(st) => return st,
    };
    let bak_sc = match read_sidecar_state(&bak_sidecar_path) {
        Ok(s) => s,
        Err(st) => return st,
    };
    let dst_sc = match read_sidecar_state(&dst_sidecar_path) {
        Ok(s) => s,
        Err(st) => return st,
    };

    if cand_path == dst {
        if part_sc.is_some() || bak_sc.is_some() {
            // An interrupted write has transaction sidecars: dst is verified only if it
            // matches part_sc (post-promote) or bak_sc (pre-rotate when .bak not yet moved).
            if part_sc.as_ref().is_some_and(matches_sc)
                || (!bak_path.exists() && bak_sc.as_ref().is_some_and(matches_sc))
            {
                return CandidateState::Verified;
            }
            return CandidateState::Invalid;
        }
        return CandidateState::Verified;
    }

    // For .bak or .part without its own sidecar while a sidecar-tracked tx was active:
    if part_sc.is_some() || bak_sc.is_some() || dst_sc.is_some() {
        if let Some(sc) = dst_sc.as_ref()
            && matches_sc(sc)
        {
            return CandidateState::Verified;
        }
        return CandidateState::Invalid;
    }

    CandidateState::Verified
}

fn write_ds_save_with_sidecar(dst: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err(format!("Refusing to write empty DS save {}", dst.display()));
    }
    let expected_sha = sha256_hex(bytes);
    let expected_len = bytes.len();

    let part_path = atomic_fs::part_path_for(dst);
    let bak_path = atomic_fs::bak_path_for(dst);
    let part_sidecar_path = ds_save_sidecar_path(&part_path);
    let bak_sidecar_path = ds_save_sidecar_path(&bak_path);

    if let Ok(meta) = fs::symlink_metadata(dst)
        && !meta.file_type().is_symlink()
        && meta.is_file()
        && let Ok(existing) = fs::read(dst)
        && !existing.is_empty()
    {
        let existing_doc = DsSaveShaSidecar {
            size_bytes: existing.len() as u64,
            sha256: sha256_hex(&existing),
        };
        let existing_sc_bytes = serde_json::to_vec_pretty(&existing_doc)
            .map_err(|e| format!("Failed serializing {}: {e}", bak_sidecar_path.display()))?;
        atomic_write_with_bak(&bak_sidecar_path, &existing_sc_bytes, is_valid_ds_save_sidecar)?;
    }

    let part_doc = DsSaveShaSidecar {
        size_bytes: expected_len as u64,
        sha256: expected_sha.clone(),
    };
    let part_sc_bytes = serde_json::to_vec_pretty(&part_doc)
        .map_err(|e| format!("Failed serializing {}: {e}", part_sidecar_path.display()))?;
    atomic_write_with_bak(&part_sidecar_path, &part_sc_bytes, is_valid_ds_save_sidecar)?;

    // Write the actual .sav atomically verifying exact length + SHA-256 while transaction sidecars are present.
    atomic_write_with_bak(dst, bytes, |b| {
        b.len() == expected_len && sha256_hex(b) == expected_sha
    })?;

    // Clean transaction sidecars only AFTER committed .sav + .bak cleanup succeed so later
    // on-console DS writes directly to .sav without touching sidecars do not trigger false failures.
    remove_if_regular_or_file(&part_sidecar_path)?;
    remove_if_regular_or_file(&bak_sidecar_path)?;
    Ok(())
}

pub(crate) const MAX_DS_SAVE_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const FOREIGN_SAVE_RECOVERY_SUFFIXES: &[&str] = &[
    ".new", ".lens-part", ".lens-bak", ".sha256.lens-part", ".sha256.lens-bak",
    ".meta.lens-part", ".meta.lens-bak",
];

fn recover_ds_save_with_sidecar(dst: &Path) -> Result<(), String> {
    // A profile move cannot resolve a different writer's interrupted transaction.
    for suffix in FOREIGN_SAVE_RECOVERY_SUFFIXES {
        let mut path = dst.as_os_str().to_owned();
        path.push(suffix);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Cannot check save recovery files: {e}")),
            Ok(_) => return Err(format!(
                "An unfinished save operation needs review. All copies were kept. Check {}.",
                Path::new(&path).display()
            )),
        }
    }
    if fs::symlink_metadata(dst).is_ok_and(|m| m.len() > MAX_DS_SAVE_BYTES) {
        return Err("DS save exceeds the 16 MiB transfer limit. All copies were kept.".into());
    }
    let part = atomic_fs::part_path_for(dst);
    let bak = atomic_fs::bak_path_for(dst);
    let part_sidecar = ds_save_sidecar_path(&part);
    let bak_sidecar = ds_save_sidecar_path(&bak);
    let legacy = read_ds_save_sidecar(&ds_save_sidecar_path(dst))?;
    let pending = read_ds_save_sidecar(&part_sidecar)?.is_some();
    let previous = read_ds_save_sidecar(&bak_sidecar)?.is_some();
    if !pending && !previous &&
        ((legacy.is_some() && !dst.is_file()) || part.try_exists().map_err(|e| e.to_string())?
            || bak.try_exists().map_err(|e| e.to_string())?) {
        return Err("An interrupted save without verified recovery data needs review. All copies were kept.".into());
    }
    if pending || previous {
        let mut verified = false;
        for path in [dst, &part, &bak] {
            match fs::symlink_metadata(path) {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Ok(m) if m.is_file() && m.len() <= MAX_DS_SAVE_BYTES => {
                    let bytes = fs::read(path).map_err(|e| e.to_string())?;
                    verified |= inspect_ds_save_candidate(dst, path, &bytes) == CandidateState::Verified;
                }
                _ => return Err("Unreadable DS save transaction. All copies were kept.".into()),
            }
        }
        if !verified {
            return Err("No verified DS save generation. Check the recovery files before retrying.".into());
        }
    }
    atomic_fs::recover_atomic_file_with_state(dst, |cand, b| {
        inspect_ds_save_candidate(dst, cand, b)
    })?;
    remove_if_regular_or_file(&part_sidecar)?;
    remove_if_regular_or_file(&bak_sidecar)?;
    Ok(())
}

/// Crash recovery matching `aura_recover_atomic_file` in `aura_atomic_fs.h`:
/// validates `<dst>`, `<dst>.bak`, and `<dst>.part` candidates instead of selecting by existence,
/// and preserves backups on any unreadable candidate (`R2-01`).
fn recover_atomic_file<F>(dst: &Path, validator: F) -> Result<(), String>
where
    F: Fn(&[u8]) -> bool,
{
    atomic_fs::recover_atomic_file(dst, validator)
}

/// Atomic file write matching `aura_atomic_write_bytes` in `aura_atomic_fs.h`:
/// writes `<dst>.part`, fsyncs, verifies staged readback, moves valid `<dst>` -> `<dst>.bak`
/// (preserving an existing valid `.bak` if `dst` is already corrupt/truncated),
/// moves `<dst>.part` -> `<dst>`, and reopens `<dst>` to verify exact bytes before removing `<dst>.bak`.
fn atomic_write_with_bak<F>(dst: &Path, bytes: &[u8], validator: F) -> Result<(), String>
where
    F: Fn(&[u8]) -> bool,
{
    atomic_fs::write_validated_atomic(dst, bytes, validator)
}

fn load_or_init_manifest(card_path: &Path) -> Result<ProfilesManifest, String> {
    let manifest_path = resolve_confined_card_path(card_path, PROFILES_MANIFEST_REL)?;
    recover_atomic_file(&manifest_path, is_valid_profiles_manifest)?;

    match fs::symlink_metadata(&manifest_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "Profiles manifest {} is not a regular file",
                    manifest_path.display()
                ));
            }
            let raw = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?;
            parse_profiles_manifest(&raw).map_err(|e| e.message)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(default_profiles_manifest()),
        Err(e) => Err(format!(
            "Failed inspecting {}: {e}",
            manifest_path.display()
        )),
    }
}

fn load_active_save_owners_strict(card_path: &Path) -> Result<Vec<ActiveSaveOwnerRecord>, String> {
    let owner_json_path = resolve_confined_card_path(card_path, ACTIVE_SAVE_OWNER_REL)?;
    recover_atomic_file(&owner_json_path, is_valid_active_save_owner)?;
    match fs::symlink_metadata(&owner_json_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!(
            "Failed inspecting {}: {e}",
            owner_json_path.display()
        )),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "{} is not a regular file",
                    owner_json_path.display()
                ));
            }
            if meta.len() > MAX_ACTIVE_SAVE_OWNERS_BYTES {
                return Err(format!(
                    "{} exceeds {} byte reader limit",
                    owner_json_path.display(),
                    MAX_ACTIVE_SAVE_OWNERS_BYTES
                ));
            }
            let raw = fs::read_to_string(&owner_json_path)
                .map_err(|e| format!("Failed reading {}: {e}", owner_json_path.display()))?;
            parse_active_save_owner_manifest(&raw).map_err(|e| e.message)
        }
    }
}

#[allow(dead_code)]
fn save_active_save_owners_strict(
    card_path: &Path,
    owners: &[ActiveSaveOwnerRecord],
) -> Result<(), String> {
    let mut sorted = owners.to_vec();
    sorted.sort_by(|a, b| a.title_id_hex.cmp(&b.title_id_hex));
    let wire_titles: Vec<ActiveSaveOwnerWireEntry<'_>> = sorted
        .iter()
        .map(|rec| ActiveSaveOwnerWireEntry {
            title_id_hex: &rec.title_id_hex,
            owner_uid: &rec.owner_uid,
            sha256: &rec.sha256_hex,
        })
        .collect();
    let owner_doc = ActiveSaveOwnerWireDoc {
        schema_version: 2,
        digest_version: 2,
        titles: wire_titles,
    };
    let owner_bytes = serde_json::to_vec_pretty(&owner_doc)
        .map_err(|e| format!("Failed serializing active_save_owner.json: {e}"))?;
    if owner_bytes.len() as u64 > MAX_ACTIVE_SAVE_OWNERS_BYTES {
        return Err("active_save_owner.json exceeds 4 MiB limit.".into());
    }
    let owner_json_path = resolve_confined_card_path(card_path, ACTIVE_SAVE_OWNER_REL)?;
    atomic_write_with_bak(&owner_json_path, &owner_bytes, is_valid_active_save_owner)?;

    // R2-05: Full multi-record readback verification (every record, not just 1 title).
    let reopened = load_active_save_owners_strict(card_path)?;
    if reopened.len() != sorted.len() {
        return Err(format!(
            "active_save_owner.json post-write verification record count mismatch (expected {}, got {}).",
            sorted.len(),
            reopened.len()
        ));
    }
    for (exp, act) in sorted.iter().zip(reopened.iter()) {
        if act.title_id_hex != exp.title_id_hex.to_ascii_uppercase()
            || act.owner_uid != exp.owner_uid.to_ascii_lowercase()
            || act.sha256_hex != exp.sha256_hex.to_ascii_lowercase()
        {
            return Err(format!(
                "active_save_owner.json post-write verification mismatch on title {}.",
                exp.title_id_hex
            ));
        }
    }
    Ok(())
}

fn save_profile_files(
    card_path: &Path,
    profile: &UserProfile,
    manifest: &ProfilesManifest,
) -> Result<(), String> {
    let profile_dir = resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}", profile.uid8))?;
    for sub in ["nds", "3ds", "cheats"] {
        fs::create_dir_all(resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}/{sub}", profile.uid8))?).map_err(|e| {
            format!(
                "Failed creating profile directory {}: {e}",
                profile_dir.join(sub).display()
            )
        })?;
    }

    let profile_json = serde_json::to_vec_pretty(profile)
        .map_err(|e| format!("Failed serializing profile.json: {e}"))?;
    atomic_write_with_bak(
        &profile_dir.join("profile.json"),
        &profile_json,
        is_valid_user_profile,
    )?;

    let manifest_json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed serializing profiles.json: {e}"))?;
    atomic_write_with_bak(
        &resolve_confined_card_path(card_path, PROFILES_MANIFEST_REL)?,
        &manifest_json,
        is_valid_profiles_manifest,
    )?;
    Ok(())
}

fn ensure_owner_dir_seeded(card_path: &Path, manifest: &ProfilesManifest) -> Result<(), String> {
    if let Some(owner) = manifest.profiles.iter().find(|p| p.is_owner) {
        let owner_dir = resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}", owner.uid8))?;
        let owner_json = owner_dir.join("profile.json");
        recover_atomic_file(&owner_json, is_valid_user_profile)?;
        if !owner_json.is_file() {
            for sub in ["nds", "3ds", "cheats"] {
                fs::create_dir_all(resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}/{sub}", owner.uid8))?).map_err(|e| {
                    format!(
                        "Failed creating owner profile directory {}: {e}",
                        owner_dir.join(sub).display()
                    )
                })?;
            }
            let raw = serde_json::to_vec_pretty(owner)
                .map_err(|e| format!("Failed serializing owner profile.json: {e}"))?;
            atomic_write_with_bak(&owner_json, &raw, is_valid_user_profile)?;
        }
    }
    Ok(())
}

fn move_dir_to_quarantine(card_path: &Path, uid8: &str, profile_dir: &Path) -> Result<PathBuf, String> {
    let quarantine_root = resolve_confined_card_path(card_path, PROFILE_QUARANTINE_REL)?;
    fs::create_dir_all(&quarantine_root).map_err(|e| {
        format!(
            "Failed creating quarantine directory {}: {e}",
            quarantine_root.display()
        )
    })?;
    let ts = unix_now();
    let mut q_dest = quarantine_root.join(format!("{uid8}_{ts}"));
    let mut suffix = 0u32;
    while q_dest.exists() {
        suffix += 1;
        q_dest = quarantine_root.join(format!("{uid8}_{ts}_{suffix}"));
    }
    fs::rename(profile_dir, &q_dest).map_err(|e| {
        format!(
            "Failed quarantining profile folder {} -> {}: {e}",
            profile_dir.display(),
            q_dest.display()
        )
    })?;
    Ok(q_dest)
}

fn remove_file_and_temps(path: &Path) -> Result<(), String> {
    for p in [
        path.to_path_buf(),
        atomic_fs::part_path_for(path),
        atomic_fs::bak_path_for(path),
    ] {
        match fs::symlink_metadata(&p) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!("Failed inspecting {}: {e}", p.display()));
            }
            Ok(_) => {
                fs::remove_file(&p)
                    .map_err(|e| format!("Failed removing {}: {e}", p.display()))?;
            }
        }
    }
    Ok(())
}

/// Crash-recovers any pending profile deletion recorded in `.pending_delete.json` (`R2-13`),
/// moving orphaned `/_aura/p/<uid8>` folders into `.quarantine/` if `profiles.json` already dropped them.
pub fn recover_pending_profile_deletes(card_path: &Path) -> Result<(), String> {
    if resolve_confined_card_path(card_path, crate::snapshots::recovered::JOURNAL)?
        .try_exists().map_err(|e| e.to_string())?
    {
        return Err("Finish the interrupted recovered save assignment in Profiles before editing players.".into());
    }
    let delete_journal_path = resolve_confined_card_path(card_path, PROFILE_DELETE_JOURNAL_REL)?;
    recover_atomic_file(&delete_journal_path, is_valid_pending_delete_journal)?;
    match fs::symlink_metadata(&delete_journal_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(format!(
                "Failed inspecting {}: {e}",
                delete_journal_path.display()
            ));
        }
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
            return Err(format!(
                "{} is not a regular file",
                delete_journal_path.display()
            ));
        }
        Ok(_) => {}
    }

    let raw = fs::read_to_string(&delete_journal_path)
        .map_err(|e| format!("Failed reading {}: {e}", delete_journal_path.display()))?;
    let journal = parse_pending_profile_delete_journal(&raw).map_err(|e| e.message)?;
    let manifest = load_or_init_manifest(card_path)?;
    let still_in_manifest = manifest
        .profiles
        .iter()
        .any(|p| p.uid8.eq_ignore_ascii_case(&journal.uid8));

    if !still_in_manifest {
        let profile_dir = resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}", journal.uid8))?;
        match fs::symlink_metadata(&profile_dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Failed inspecting orphaned profile dir {}: {e}",
                    profile_dir.display()
                ));
            }
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(format!(
                        "Orphaned profile path {} is not a real directory",
                        profile_dir.display()
                    ));
                }
                move_dir_to_quarantine(card_path, &journal.uid8, &profile_dir)?;
            }
        }
    }

    remove_file_and_temps(&delete_journal_path)
}

fn collect_reserved_uids(
    card_path: &Path,
    manifest: &ProfilesManifest,
) -> Result<BTreeSet<String>, String> {
    let mut reserved = BTreeSet::new();
    reserved.insert("owner001".to_string());
    for p in &manifest.profiles {
        reserved.insert(p.uid8.to_ascii_lowercase());
    }

    // Reserve any existing or orphaned /_aura/p/<uid8> directories on disk (`R2-13`).
    let profiles_root = resolve_confined_card_path(card_path, PROFILES_ROOT_REL)?;
    match fs::read_dir(&profiles_root) {
        Ok(entries) => {
            for ent_res in entries {
                let ent = ent_res.map_err(|e| {
                    format!(
                        "Failed enumerating {}: {e}",
                        profiles_root.display()
                    )
                })?;
                let name = ent.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') {
                    reserved.insert(name.to_ascii_lowercase());
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed reading {}: {e}",
                profiles_root.display()
            ));
        }
    }

    // Reserve any previously deleted/quarantined profile UIDs under .quarantine/<uid8>_* (`R2-13`).
    let quarantine_root = resolve_confined_card_path(card_path, PROFILE_QUARANTINE_REL)?;
    match fs::read_dir(&quarantine_root) {
        Ok(entries) => {
            for ent_res in entries {
                let ent = ent_res.map_err(|e| {
                    format!(
                        "Failed enumerating {}: {e}",
                        quarantine_root.display()
                    )
                })?;
                let name = ent.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                if let Some((prefix, _)) = name.split_once('_')
                    && (ent.path().join("profile.json").is_file() || is_strict_uid8_token(prefix))
                {
                    reserved.insert(prefix.to_ascii_lowercase());
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed reading {}: {e}",
                quarantine_root.display()
            ));
        }
    }

    for rec in load_active_save_owners_strict(card_path)? {
        reserved.insert(rec.owner_uid.to_ascii_lowercase());
    }

    let swap_journal_path = resolve_confined_card_path(card_path, PROFILE_SWAP_JOURNAL_REL)?;
    if let Ok(meta) = fs::symlink_metadata(&swap_journal_path)
        && meta.is_file()
    {
        let raw = fs::read_to_string(&swap_journal_path)
            .map_err(|e| format!("Failed reading {}: {e}", swap_journal_path.display()))?;
        let journal = parse_pending_swap_journal(&raw).map_err(|e| e.message)?;
        reserved.insert(journal.from_uid.to_ascii_lowercase());
        reserved.insert(journal.to_uid.to_ascii_lowercase());
    }

    let reconcile_path = resolve_confined_card_path(card_path, PENDING_QUARANTINE_RECONCILE_REL)?;
    recover_atomic_file(&reconcile_path, is_valid_pending_quarantine_reconcile)?;
    if reconcile_path.is_file() {
        let raw = fs::read_to_string(&reconcile_path)
            .map_err(|e| format!("Failed reading {}: {e}", reconcile_path.display()))?;
        let doc = parse_pending_quarantine_reconcile(&raw).map_err(|e| e.message)?;
        for e in doc.entries {
            reserved.insert(e.assigned_uid.to_ascii_lowercase());
        }
    }

    Ok(reserved)
}

/// Creates a new secondary user profile on the SD card, guarded by `VolumeWriteGuard`
/// and atomic `.part`/`.bak` writes.
pub fn create_profile(
    card_path: &Path,
    display_name: &str,
    avatar_id: u8,
    pin_combo: &str,
    theme_id: &str,
    backdrop_fx_id: &str,
) -> Result<ProfilesInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let trimmed_name = display_name.trim();
    if trimmed_name.is_empty() {
        return Err("Display name cannot be empty.".into());
    }
    let validated_pin = validate_kid_lock_pin(pin_combo).map_err(|e| e.message)?;

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    recover_pending_profile_deletes(card_path)?;
    let mut manifest = load_or_init_manifest(card_path)?;
    if manifest.profiles.len() >= MAX_PROFILES {
        return Err(format!(
            "Maximum of {MAX_PROFILES} profiles reached on this SD card."
        ));
    }

    ensure_owner_dir_seeded(card_path, &manifest)?;
    let reserved = collect_reserved_uids(card_path, &manifest)?;

    let mut salt = 0u32;
    let uid8 = loop {
        if salt >= 10_000 {
            return Err("Exhausted UID8 candidates while avoiding reserved profile directories.".into());
        }
        let candidate = generate_uid8(trimmed_name, salt);
        if !reserved.contains(&candidate.to_ascii_lowercase()) {
            break candidate;
        }
        salt = salt.saturating_add(1);
    };

    let clean_avatar = avatar_id % 12;
    let mut profile = UserProfile {
        uid8,
        display_name: trimmed_name.to_string(),
        avatar_id: clean_avatar,
        accent_color: profile_avatar_preset_color(clean_avatar),
        pin_combo: validated_pin,
        theme_id: if theme_id.trim().is_empty() {
            "sakura".into()
        } else {
            theme_id.trim().to_string()
        },
        backdrop_fx_id: if backdrop_fx_id.trim().is_empty() {
            "prism-rays".into()
        } else {
            backdrop_fx_id.trim().to_string()
        },
        language_override: -1,
        exit_combo_keys: AURA_DEFAULT_QUICK_RETURN,
        is_owner: false,
    };
    clamp_user_profile(&mut profile);

    if manifest.profiles.iter().any(|other| other.display_name.to_lowercase() == profile.display_name.to_lowercase()) {
        return Err("A player already uses that name on this card.".into());
    }
    manifest.profiles.push(profile.clone());
    save_profile_files(card_path, &profile, &manifest)?;
    inspect_profiles(card_path).map_err(|e| e.message)
}

// A malformed ID must not be sanitized to another player's ID or guest001.
fn checked_profile_uid(uid: &str) -> Result<String, String> {
    if !is_strict_uid8_token(uid) {
        return Err("Profile ID must contain 1–8 ASCII letters or digits.".into());
    }
    Ok(uid.to_ascii_lowercase())
}

/// Updates an existing profile's metadata/preferences atomically.
/// Preserves the Owner invariant (`is_owner` cannot be toggled away or duplicated).
pub fn update_profile(card_path: &Path, mut profile: UserProfile) -> Result<ProfilesInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    if profile.display_name.trim().is_empty() {
        return Err("Display name cannot be empty.".into());
    }
    let target_uid = checked_profile_uid(&profile.uid8)?;
    profile.pin_combo = validate_kid_lock_pin(&profile.pin_combo).map_err(|e| e.message)?;
    if profile.exit_combo_keys == 0 {
        return Err("QuickReturn hotkey cannot be empty (0x0000).".into());
    }
    validate_hotkey_set(profile.exit_combo_keys, 0, 0).map_err(|e| e.message)?;

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    recover_pending_profile_deletes(card_path)?;
    let mut manifest = load_or_init_manifest(card_path)?;
    ensure_owner_dir_seeded(card_path, &manifest)?;

    let idx = manifest
        .profiles
        .iter()
        .position(|p| p.uid8 == target_uid)
        .ok_or_else(|| format!("Profile '{target_uid}' not found."))?;

    profile.uid8 = target_uid;
    profile.is_owner = manifest.profiles[idx].is_owner;
    clamp_user_profile(&mut profile);

    if manifest.profiles.iter().any(|other| other.uid8 != profile.uid8
        && other.display_name.to_lowercase() == profile.display_name.to_lowercase()) {
        return Err("A player already uses that name on this card.".into());
    }
    manifest.profiles[idx] = profile.clone();
    save_profile_files(card_path, &profile, &manifest)?;
    inspect_profiles(card_path).map_err(|e| e.message)
}

/// Deletes a secondary profile from the manifest and quarantines its directory.
/// Refuses deleting the Owner (`is_owner == true`), any profile currently owning a live 3DS save
/// in `active_save_owner.json`, or any profile referenced by a pending `.swap_journal.json`.
/// Persists `.pending_delete.json` and verifies `profiles.json` atomically BEFORE moving the profile directory (`R2-13`).
pub fn delete_profile(card_path: &Path, uid8: &str) -> Result<ProfilesInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let target_uid = checked_profile_uid(uid8)?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    recover_pending_profile_deletes(card_path)?;

    let manifest_path = resolve_confined_card_path(card_path, PROFILES_MANIFEST_REL)?;
    let mut manifest = load_or_init_manifest(card_path)?;
    let prev_manifest_bytes = if manifest_path.is_file() {
        Some(
            fs::read(&manifest_path)
                .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?,
        )
    } else {
        None
    };

    let idx = manifest
        .profiles
        .iter()
        .position(|p| p.uid8 == target_uid)
        .ok_or_else(|| format!("Profile '{target_uid}' not found."))?;

    if manifest.profiles[idx].is_owner {
        return Err("Refusing to delete the Owner profile (isOwner == true).".into());
    }

    // Refuse redirected paths before making the deletion durable.
    resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{target_uid}"))?;
    resolve_confined_card_path(card_path, PROFILE_QUARANTINE_REL)?;
    let owners = load_active_save_owners_strict(card_path)?;
    if let Some(rec) = owners
        .iter()
        .find(|r| r.owner_uid.eq_ignore_ascii_case(&target_uid))
    {
        return Err(format!(
            "Refusing to delete profile '{target_uid}' because it owns live 3DS save for title {}.",
            rec.title_id_hex
        ));
    }

    let swap_journal_path = resolve_confined_card_path(card_path, PROFILE_SWAP_JOURNAL_REL)?;
    match fs::symlink_metadata(&swap_journal_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Refusing to delete profile '{target_uid}' while {} is unreadable: {e}",
                swap_journal_path.display()
            ));
        }
        Ok(_) => {
            let raw = fs::read_to_string(&swap_journal_path).map_err(|e| {
                format!(
                    "Refusing to delete profile '{target_uid}' while {} is unreadable: {e}",
                    swap_journal_path.display()
                )
            })?;
            let journal = parse_pending_swap_journal(&raw).map_err(|e| {
                format!(
                    "Refusing to delete profile '{target_uid}' while {} is malformed: {}",
                    swap_journal_path.display(),
                    e.message
                )
            })?;
            if journal.from_uid.eq_ignore_ascii_case(&target_uid)
                || journal.to_uid.eq_ignore_ascii_case(&target_uid)
            {
                return Err(format!(
                    "Refusing to delete profile '{target_uid}' because it is referenced in pending .swap_journal.json for title {}.",
                    journal.title_id_hex
                ));
            }
        }
    }

    manifest.profiles.remove(idx);
    if manifest.profiles.is_empty() {
        manifest.profiles.push(default_owner_profile());
    }
    if manifest.active_uid == target_uid {
        manifest.active_uid = manifest
            .profiles
            .iter()
            .find(|p| p.is_owner)
            .map(|p| p.uid8.clone())
            .unwrap_or_else(|| manifest.profiles[0].uid8.clone());
    }
    validate_and_normalize_manifest(&mut manifest).map_err(|e| e.message)?;

    let delete_journal_path = resolve_confined_card_path(card_path, PROFILE_DELETE_JOURNAL_REL)?;
    let delete_journal = PendingProfileDeleteJournal {
        schema_version: 1,
        uid8: target_uid.clone(),
        phase: "PENDING_MANIFEST".into(),
        quarantine_dir: None,
        created_unix: unix_now(),
    };
    let delete_journal_bytes = serde_json::to_vec_pretty(&delete_journal)
        .map_err(|e| format!("Failed serializing .pending_delete.json: {e}"))?;
    atomic_write_with_bak(
        &delete_journal_path,
        &delete_journal_bytes,
        is_valid_pending_delete_journal,
    )?;

    let rollback_manifest = || {
        if let Some(prev_bytes) = &prev_manifest_bytes {
            let _ = atomic_write_with_bak(&manifest_path, prev_bytes, is_valid_profiles_manifest);
        }
        let _ = remove_file_and_temps(&delete_journal_path);
    };

    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("Failed serializing profiles.json: {e}"))?;
    if let Err(err) = atomic_write_with_bak(&manifest_path, &manifest_json, is_valid_profiles_manifest)
    {
        let _ = remove_file_and_temps(&delete_journal_path);
        return Err(err);
    }

    let reopened_raw = fs::read_to_string(&manifest_path).map_err(|e| {
        rollback_manifest();
        format!("Failed reopening {} after write: {e}", manifest_path.display())
    })?;
    let reopened_manifest = parse_profiles_manifest(&reopened_raw).map_err(|e| {
        rollback_manifest();
        format!(
            "Failed verifying {} after write: {}",
            manifest_path.display(),
            e.message
        )
    })?;
    if reopened_manifest != manifest {
        rollback_manifest();
        return Err(format!(
            "Post-write verification mismatch on {}.",
            manifest_path.display()
        ));
    }

    let committed_journal = PendingProfileDeleteJournal {
        schema_version: 1,
        uid8: target_uid.clone(),
        phase: "MANIFEST_COMMITTED".into(),
        quarantine_dir: None,
        created_unix: delete_journal.created_unix,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&committed_journal) {
        let _ = atomic_write_with_bak(
            &delete_journal_path,
            &bytes,
            is_valid_pending_delete_journal,
        );
    }

    let profile_dir = resolve_confined_card_path(card_path, &format!("{PROFILES_ROOT_REL}/{}", target_uid))?;
    if profile_dir.is_dir() {
        if let Err(err) = move_dir_to_quarantine(card_path, &target_uid, &profile_dir) {
            rollback_manifest();
            return Err(err);
        }
    }

    remove_file_and_temps(&delete_journal_path)?;
    inspect_profiles(card_path).map_err(|e| e.message)
}

fn remove_if_regular_or_file(path: &Path) -> Result<(), String> {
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

fn ds_save_rom_meta_path(save_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.meta", save_path.display()))
}

fn check_or_bind_ds_save_rom(
    save_path: &Path,
    canon_rom: &str,
    write_if_missing: bool,
) -> Result<(), String> {
    let meta_path = ds_save_rom_meta_path(save_path);
    recover_atomic_file(&meta_path, |b| {
        std::str::from_utf8(b)
            .ok()
            .is_some_and(|s| !s.trim_end_matches(['\r', '\n']).is_empty())
    })?;

    match fs::symlink_metadata(&meta_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "DS save ROM binding sidecar {} is not a regular file.",
                    meta_path.display()
                ));
            }
            let raw = fs::read_to_string(&meta_path)
                .map_err(|e| format!("Failed reading {}: {e}", meta_path.display()))?;
            let stored = raw.trim_end_matches(['\r', '\n']);
            if stored.is_empty() {
                return Err(format!(
                    "Empty DS save ROM binding sidecar {}.",
                    meta_path.display()
                ));
            }
            if stored != canon_rom {
                return Err(format!(
                    "DS save FNV-32 ROM collision at {}: save is bound to '{}', refusing '{}'.",
                    save_path.display(),
                    stored,
                    canon_rom
                ));
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if !write_if_missing {
                return Ok(());
            }
            let line = format!("{canon_rom}\n");
            let expected = line.as_bytes();
            atomic_write_with_bak(&meta_path, expected, |b| b == expected)
        }
        Err(e) => Err(format!("Failed inspecting {}: {e}", meta_path.display())),
    }
}

fn resolve_source_ds_save_rel(
    card_path: &Path,
    from_profile: &UserProfile,
    game_code: &str,
    clean_rom_rel: &str,
) -> Result<String, String> {
    let primary_rel = resolve_effective_ds_sav_rel_path(
        from_profile.is_owner,
        &from_profile.uid8,
        game_code,
        clean_rom_rel,
    )
    .map_err(|e| e.message)?;

    let primary_abs = resolve_confined_card_path(card_path, &primary_rel)?;
    // A crash between rotation and commit may leave no canonical file.
    // Recover it before the legacy fallback can select an older save.
    recover_ds_save_with_sidecar(&primary_abs)?;
    match fs::symlink_metadata(&primary_abs) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "Source DS save /{primary_rel} is not a regular file."
                ));
            }
            return Ok(primary_rel);
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed inspecting source DS save {}: {e}",
                primary_abs.display()
            ));
        }
    }

    if !from_profile.is_owner {
        let legacy_candidates =
            enumerate_legacy_crc8_ds_sav_rel_paths(&from_profile.uid8, game_code, clean_rom_rel)
                .map_err(|e| e.message)?;
        let mut found = Vec::new();
        for cand_rel in legacy_candidates {
            let cand_abs = resolve_confined_card_path(card_path, &cand_rel)?;
            match fs::symlink_metadata(&cand_abs) {
                Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() => {
                    found.push(cand_rel);
                }
                Ok(_) => {
                    return Err(format!(
                        "Legacy DS save candidate /{cand_rel} is not a regular file."
                    ));
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(format!(
                        "Failed inspecting legacy DS save candidate {}: {e}",
                        cand_abs.display()
                    ));
                }
            }
        }
        if found.len() > 1 {
            return Err(format!(
                "Multiple ambiguous legacy CRC-8 DS saves exist for ROM '{}': {}.",
                clean_rom_rel,
                found.join(", ")
            ));
        }
        if let Some(only) = found.into_iter().next() {
            recover_ds_save_with_sidecar(&resolve_confined_card_path(card_path, &only)?)?;
            return Ok(only);
        }
    }

    Err(format!("Source DS save file not found at /{primary_rel}"))
}

/// Copies or moves a DS `.sav` file between two profiles using deterministic FNV-32 path
/// resolution (plus unambiguous legacy CRC-8 fallback on source), `.meta` ROM-binding collision
/// checks (`P0-10`), `.sha256` sidecar-verified atomic recovery/writes (`R2-01`), atomically
/// archiving any differing existing destination save to `<dst>.prev_<ts>.sav` before replacement,
/// verifying SHA-256 on disk before deleting source on move, and requiring pure-ASCII destinations.
pub fn transfer_ds_save_between_profiles(
    card_path: &Path,
    rom_rel_path: &str,
    game_code: &str,
    from_uid8: &str,
    to_uid8: &str,
    move_file: bool,
) -> Result<SaveTransferReport, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let canon_rom = canonicalize_rom_path(rom_rel_path).map_err(|e| e.message)?;
    let clean_rom_rel = canon_rom.trim_start_matches('/');
    validate_rel_path(clean_rom_rel).map_err(|e| e.message)?;

    let from_clean = checked_profile_uid(from_uid8)?;
    let to_clean = checked_profile_uid(to_uid8)?;
    if from_clean == to_clean {
        return Err("Source and destination profiles must be different.".into());
    }

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let manifest = load_or_init_manifest(card_path)?;

    let from_profile = manifest
        .profiles
        .iter()
        .find(|p| p.uid8 == from_clean)
        .ok_or_else(|| format!("Source profile '{from_clean}' not found."))?;
    let to_profile = manifest
        .profiles
        .iter()
        .find(|p| p.uid8 == to_clean)
        .ok_or_else(|| format!("Destination profile '{to_clean}' not found."))?;

    let src_rel =
        resolve_source_ds_save_rel(card_path, from_profile, game_code, clean_rom_rel)?;
    let dst_rel = resolve_effective_ds_sav_rel_path(
        to_profile.is_owner,
        &to_profile.uid8,
        game_code,
        clean_rom_rel,
    )
    .map_err(|e| e.message)?;

    if !dst_rel.is_ascii() && (!to_profile.is_owner || !resolve_confined_card_path(card_path, clean_rom_rel)?.is_file()) {
        return Err("Select the existing DS game on this card before copying its save.".into());
    }

    let src_abs = resolve_confined_card_path(card_path, &src_rel)?;
    if !from_profile.is_owner {
        check_or_bind_ds_save_rom(&src_abs, &canon_rom, false)?;
    }

    let src_bytes = fs::read(&src_abs)
        .map_err(|e| format!("Failed reading source save {}: {e}", src_abs.display()))?;
    if src_bytes.is_empty() {
        return Err(format!("Source save /{src_rel} is empty (0 bytes)."));
    }
    let expected_sha = sha256_hex(&src_bytes);

    let dst_abs = resolve_confined_card_path(card_path, &dst_rel)?;
    recover_ds_save_with_sidecar(&dst_abs)?;
    if !dst_abs.try_exists().map_err(|e| e.to_string())? {
        let alternatives = if to_profile.is_owner {
            let (dir, name) = dst_rel.rsplit_once('/').unwrap_or(("", &dst_rel));
            vec![if dir.is_empty() { format!("saves/{name}") } else { format!("{dir}/saves/{name}") }]
        } else {
            enumerate_legacy_crc8_ds_sav_rel_paths(&to_profile.uid8, game_code, clean_rom_rel)
                .map_err(|e| e.message)?
        };
        for other in alternatives {
            if resolve_confined_card_path(card_path, &other)?.try_exists().map_err(|e| e.to_string())? {
                return Err(format!("An existing save was found at /{other}. Import or migrate it first."));
            }
        }
    }
    if !to_profile.is_owner {
        check_or_bind_ds_save_rom(&dst_abs, &canon_rom, false)?;
    }

    let mut previous_dest_archived = None;
    match fs::symlink_metadata(&dst_abs) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed inspecting existing destination save {}: {e}",
                dst_abs.display()
            ));
        }
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "Destination save path {} is not a regular file.",
                    dst_abs.display()
                ));
            }
            let existing_bytes = fs::read(&dst_abs).map_err(|e| {
                format!(
                    "Failed reading existing destination save {}: {e}",
                    dst_abs.display()
                )
            })?;
            if !existing_bytes.is_empty() {
                let existing_sha = sha256_hex(&existing_bytes);
                if existing_sha != expected_sha {
                    let ts = unix_now();
                    let stem = dst_rel.strip_suffix(".sav").unwrap_or(&dst_rel);
                    let mut archive_rel = format!("{stem}.prev_{ts}.sav");
                    let mut suffix = 0u32;
                    while resolve_confined_card_path(card_path, &archive_rel)?.exists() {
                        suffix += 1;
                        archive_rel = format!("{stem}.prev_{ts}_{suffix}.sav");
                    }
                    let archive_abs = resolve_confined_card_path(card_path, &archive_rel)?;
                    write_ds_save_with_sidecar(&archive_abs, &existing_bytes)?;
                    let archive_readback = fs::read(&archive_abs).map_err(|e| {
                        format!(
                            "Failed verifying archived destination save {}: {e}",
                            archive_abs.display()
                        )
                    })?;
                    if sha256_hex(&archive_readback) != existing_sha {
                        return Err(format!(
                            "SHA-256 verification failed after archiving existing destination save to /{archive_rel}."
                        ));
                    }
                    previous_dest_archived = Some(archive_rel);
                }
            }
        }
    }

    write_ds_save_with_sidecar(&dst_abs, &src_bytes)?;

    let read_back = fs::read(&dst_abs)
        .map_err(|e| format!("Failed verifying written save {}: {e}", dst_abs.display()))?;
    let actual_sha = sha256_hex(&read_back);
    if read_back.len() != src_bytes.len() || actual_sha != expected_sha {
        return Err(format!(
            "SHA-256 verification failed after writing /{dst_rel} (expected {expected_sha}, got {actual_sha})."
        ));
    }

    remove_if_regular_or_file(&ds_save_sidecar_path(&dst_abs))?;
    if !to_profile.is_owner {
        check_or_bind_ds_save_rom(&dst_abs, &canon_rom, true)?;
    }

    if move_file {
        crate::volumes::check_reviewed_root(card_path)?;
        let current = resolve_confined_card_path(card_path, &src_rel)?;
        if !fs::metadata(&current).is_ok_and(|m| m.len() == src_bytes.len() as u64)
            || !fs::read(&current).is_ok_and(|bytes| bytes == src_bytes)
        {
            return Err("Save copied, but the original changed or became unavailable. Both copies were kept.".into());
        }
        remove_if_regular_or_file(&src_abs).map_err(|e| {
            format!("Copied and verified /{dst_rel}, but failed removing source: {e}")
        })?;
        let _ = remove_if_regular_or_file(&ds_save_sidecar_path(&src_abs));
        if !from_profile.is_owner {
            let _ = remove_if_regular_or_file(&ds_save_rom_meta_path(&src_abs));
        }
    }

    Ok(SaveTransferReport {
        from_uid8: from_profile.uid8.clone(),
        to_uid8: to_profile.uid8.clone(),
        source_rel_path: src_rel,
        dest_rel_path: dst_rel,
        bytes_transferred: src_bytes.len() as u64,
        sha256_hex: actual_sha,
        moved: move_file,
        previous_dest_archived,
    })
}

/// Inspects Aura multi-user profiles (including 3DS live ownership, swap journal, and quarantine).
pub fn inspect_profiles_inventory(card_path: &Path) -> Result<ProfilesInventory, String> {
    let mut inventory = inspect_profiles(card_path).map_err(|e| e.message)?;
    match crate::snapshots::recovered::recovery_warning(card_path, &inventory) {
        Ok(Some(warning)) => inventory.warnings.push(warning),
        Err(_) => inventory.warnings.push(
            "Lens couldn’t verify the snapshot recovery record. Keep all copies and check the card before continuing.".into()
        ),
        Ok(None) => {}
    }
    Ok(inventory)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActiveSaveOwnerWireEntry<'a> {
    title_id_hex: &'a str,
    owner_uid: &'a str,
    sha256: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActiveSaveOwnerWireDoc<'a> {
    schema_version: u32,
    digest_version: u32,
    titles: Vec<ActiveSaveOwnerWireEntry<'a>>,
}

#[allow(dead_code)]
fn inspect_3ds_save_dir_state(dir: &Path, meta_path: Option<&Path>) -> CandidateState {
    let meta = match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return CandidateState::Absent,
        Err(_) => return CandidateState::Unreadable,
        Ok(m) => m,
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return CandidateState::Invalid;
    }
    let (files, sha) = match collect_3ds_save_tree(dir) {
        Ok(v) => v,
        Err(err) => {
            return match err.code {
                ErrorCode::Io => CandidateState::Unreadable,
                _ => CandidateState::Invalid,
            };
        }
    };
    if !files.is_empty() {
        return CandidateState::Verified;
    }
    let Some(m_path) = meta_path else {
        return CandidateState::Invalid;
    };
    match fs::symlink_metadata(m_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => CandidateState::Invalid,
        Err(_) => CandidateState::Unreadable,
        Ok(m_meta) => {
            if m_meta.file_type().is_symlink() || !m_meta.is_file() {
                return CandidateState::Invalid;
            }
            let Ok(raw) = fs::read_to_string(m_path) else {
                return CandidateState::Unreadable;
            };
            if serde_json::from_str::<SaveSnapshotManifest>(&raw)
                .ok()
                .is_some_and(|m| {
                    validate_save_snapshot_manifest(&m).is_ok()
                        && m.file_count == 0
                        && m.dir_count == 0
                        && m.sha256 == sha
                })
            {
                CandidateState::Verified
            } else {
                CandidateState::Invalid
            }
        }
    }
}

/// Crash-safe directory recovery that NEVER unlinks `dst`, `bak`, or `part` when any candidate
/// is `Unreadable` (`P0-07` / `R2-01`).
#[allow(dead_code)]
fn recover_atomic_dir(
    dst: &Path,
    part: &Path,
    bak: &Path,
    meta_path: &Path,
) -> Result<(), String> {
    let dst_state = inspect_3ds_save_dir_state(dst, Some(meta_path));
    let bak_state = inspect_3ds_save_dir_state(bak, None);
    let part_state = inspect_3ds_save_dir_state(part, None);

    if matches!(dst_state, CandidateState::Unreadable) {
        return Err(format!(
            "Refusing directory recovery while target {} is unreadable.",
            dst.display()
        ));
    }
    if matches!(bak_state, CandidateState::Unreadable) {
        return Err(format!(
            "Refusing directory recovery while backup {} is unreadable.",
            bak.display()
        ));
    }
    if matches!(part_state, CandidateState::Unreadable) {
        return Err(format!(
            "Refusing directory recovery while staging {} is unreadable.",
            part.display()
        ));
    }

    if matches!(dst_state, CandidateState::Verified) {
        if !matches!(part_state, CandidateState::Absent) {
            fs::remove_dir_all(part)
                .map_err(|e| format!("Failed cleaning stale staging dir {}: {e}", part.display()))?;
        }
        if !matches!(bak_state, CandidateState::Absent) {
            let _ = fs::remove_dir_all(bak);
        }
        return Ok(());
    }

    if matches!(bak_state, CandidateState::Verified) {
        if !matches!(dst_state, CandidateState::Absent) {
            fs::remove_dir_all(dst).map_err(|e| {
                format!(
                    "Failed removing corrupt directory {} before recovery: {e}",
                    dst.display()
                )
            })?;
        }
        fs::rename(bak, dst).map_err(|e| {
            format!(
                "Failed recovering directory {} from {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
        if !matches!(part_state, CandidateState::Absent) {
            let _ = fs::remove_dir_all(part);
        }
        return Ok(());
    }

    if matches!(part_state, CandidateState::Verified) {
        if !matches!(bak_state, CandidateState::Absent) {
            let _ = fs::remove_dir_all(bak);
        }
        if !matches!(dst_state, CandidateState::Absent) {
            fs::remove_dir_all(dst).map_err(|e| {
                format!(
                    "Failed removing corrupt directory {} before recovery: {e}",
                    dst.display()
                )
            })?;
        }
        fs::rename(part, dst).map_err(|e| {
            format!(
                "Failed recovering directory {} from {}: {e}",
                dst.display(),
                part.display()
            )
        })?;
        return Ok(());
    }

    if !matches!(part_state, CandidateState::Absent) {
        fs::remove_dir_all(part)
            .map_err(|e| format!("Failed cleaning stale staging dir {}: {e}", part.display()))?;
    }
    if !matches!(bak_state, CandidateState::Absent) {
        let _ = fs::remove_dir_all(bak);
    }
    Ok(())
}

/// Compatibility entry point for older clients. Only Aura can resolve live ownership.
pub fn resolve_quarantined_save_ex(
    _root: &Path,
    _quarantine_dir_name: &str,
    _assigned_uid: &str,
    _keep_previous_archive: bool,
    _allow_empty: bool,
) -> Result<ProfilesInventory, String> {
    Err("Recovered saves need a live ownership check. Open Aura on the 3DS to resolve this save.".into())
}

pub fn resolve_quarantined_save(
    root: &Path,
    quarantine_dir_name: &str,
    assigned_uid: &str,
) -> Result<ProfilesInventory, String> {
    resolve_quarantined_save_ex(root, quarantine_dir_name, assigned_uid, true, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::fnv32_path;
    use tempfile::TempDir;

    #[test]
    fn malformed_profile_ids_cannot_target_an_existing_player() {
        let card = TempDir::new().unwrap();
        let mut profile = default_owner_profile();
        profile.uid8 = "owner001extra".into();
        assert!(update_profile(card.path(), profile).is_err());
        assert!(delete_profile(card.path(), "!!!").unwrap_err().contains("Profile ID"));
        assert!(transfer_ds_save_between_profiles(
            card.path(), "roms/test.nds", "TEST", "owner001", "guest!001", true,
        ).unwrap_err().contains("Profile ID"));
        assert_eq!(fs::read_dir(card.path()).unwrap().count(), 0);
    }

    #[test]
    fn create_update_and_delete_profiles_with_owner_protection_and_pin_validation() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        // Reject invalid kid-lock PIN
        let bad_pin = create_profile(root, "Alice", 3, "1234", "sakura-light", "prism-rays");
        assert!(bad_pin.is_err());

        // Create valid secondary profile
        let inv = create_profile(root, "Alice", 3, "abxy", "sakura-light", "silk-wave").unwrap();
        assert!(inv.manifest_exists);
        assert_eq!(inv.items.len(), 2);

        let alice = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .clone();
        assert_eq!(alice.display_name, "Alice");
        assert_eq!(alice.pin_combo, "ABXY");
        assert!(alice.uid8.is_ascii());
        assert!(root.join(format!("_aura/p/{}/profile.json", alice.uid8)).is_file());
        assert!(root.join(format!("_aura/p/{}/nds", alice.uid8)).is_dir());
        assert!(root.join(format!("_aura/p/{}/3ds", alice.uid8)).is_dir());

        // Owner deletion MUST be refused
        let owner_del = delete_profile(root, "owner001");
        assert!(owner_del.is_err());
        assert!(owner_del.unwrap_err().contains("Owner"));

        // Update Alice's display name and PIN (validating PIN again)
        let mut updated_alice = alice.clone();
        updated_alice.display_name = "Alice P2".into();
        updated_alice.pin_combo = "UDLR".into();
        let inv2 = update_profile(root, updated_alice.clone()).unwrap();
        let alice_after = inv2
            .items
            .iter()
            .find(|i| i.profile.uid8 == alice.uid8)
            .unwrap();
        assert_eq!(alice_after.profile.display_name, "Alice P2");
        assert_eq!(alice_after.profile.pin_combo, "UDLR");

        // Invalid PIN on update is rejected
        let mut bad_update = updated_alice;
        bad_update.pin_combo = "9999".into();
        assert!(update_profile(root, bad_update).is_err());

        // Deleting secondary profile succeeds & quarantines directory
        let inv3 = delete_profile(root, &alice.uid8).unwrap();
        assert_eq!(inv3.items.len(), 1);
        assert!(inv3.items[0].profile.is_owner);
        assert!(!root.join(format!("_aura/p/{}", alice.uid8)).exists());
        assert!(root.join(PROFILE_QUARANTINE_REL).is_dir());
    }

    #[test]
    fn profile_moves_keep_unfinished_air_sync_and_unverified_save_files() {
        let dir = TempDir::new().unwrap();
        let card = dir.path();
        let inv = create_profile(card, "Kid", 2, "UDLR", "sakura", "prism-rays").unwrap();
        let kid = &inv.items.iter().find(|i| !i.profile.is_owner).unwrap().profile.uid8;
        let dst = card.join("game.sav");
        fs::write(&dst, b"played").unwrap();
        for suffix in [".lens-bak", ".meta.lens-part", ".sha256.lens-part", ".part", ".bak"] {
            let evidence = card.join(format!("game.sav{suffix}"));
            fs::write(&evidence, b"previous").unwrap();
            assert!(transfer_ds_save_between_profiles(
                card, "game.nds", "TEST", "owner001", kid, true,
            ).is_err());
            assert_eq!(fs::read(&dst).unwrap(), b"played");
            assert_eq!(fs::read(&evidence).unwrap(), b"previous");
            fs::remove_file(evidence).unwrap();
        }

        // A verified Lens transaction can be recovered even without a live file.
        let bak = atomic_fs::bak_path_for(&dst);
        fs::rename(&dst, &bak).unwrap();
        let sidecar = DsSaveShaSidecar { size_bytes: 6, sha256: sha256_hex(b"played") };
        fs::write(ds_save_sidecar_path(&bak), serde_json::to_vec(&sidecar).unwrap()).unwrap();
        let copied = transfer_ds_save_between_profiles(
            card, "game.nds", "TEST", "owner001", kid, false,
        ).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"played");
        assert_eq!(fs::read(card.join(copied.dest_rel_path)).unwrap(), b"played");
    }

    #[test]
    fn interrupted_save_with_bad_evidence_does_not_discard_progress() {
        let dir = TempDir::new().unwrap();
        let dst = dir.path().join("game.sav");
        let bak = atomic_fs::bak_path_for(&dst);
        let sidecar = ds_save_sidecar_path(&bak);
        fs::write(&dst, b"played").unwrap();
        fs::write(&bak, b"backup").unwrap();
        for bytes in [b"invalid".to_vec(), serde_json::to_vec(&DsSaveShaSidecar {
            size_bytes: 6, sha256: sha256_hex(b"neither"),
        }).unwrap()] {
            fs::write(&sidecar,&bytes).unwrap();
            assert!(recover_ds_save_with_sidecar(&dst).is_err());
            assert_eq!(fs::read(&dst).unwrap(),b"played");
            assert_eq!(fs::read(&bak).unwrap(),b"backup");
            assert_eq!(fs::read(&sidecar).unwrap(),bytes);
        }
    }

    #[test]
    fn rejects_duplicate_names_after_utf8_clamping() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let inv = create_profile(root, "遊遊遊遊遊遊遊遊9", 0, "", "", "").unwrap();
        assert!(create_profile(root, "遊遊遊遊遊遊遊遊", 0, "", "", "").is_err());
        assert!(create_profile(root, "oWner", 0, "", "", "").is_err());
        let mut player = inv.items.iter().find(|i| !i.profile.is_owner).unwrap().profile.clone();
        player.display_name = "OWNER".into();
        assert!(update_profile(root, player).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn profile_mutation_rejects_redirected_root_and_guest_directory() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root = dir.path();
        symlink(outside.path(), root.join("_aura")).unwrap();
        assert!(create_profile(root, "Alex", 0, "", "", "").is_err());
        fs::remove_file(root.join("_aura")).unwrap();
        let inv = create_profile(root, "Alex", 0, "", "", "").unwrap();
        let player = inv.items.iter().find(|i| !i.profile.is_owner).unwrap().profile.clone();
        let path = root.join(PROFILES_ROOT_REL).join(&player.uid8);
        fs::rename(&path, root.join("original")).unwrap();
        symlink(outside.path(), &path).unwrap();
        assert!(inspect_profiles_inventory(root).is_err());
        assert!(delete_profile(root, &player.uid8).is_err());
        assert_eq!(load_or_init_manifest(root).unwrap().profiles.len(), 2);
        assert!(update_profile(root, player).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn atomic_ds_sav_copy_and_move_between_owner_and_secondary() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Kid", 2, "UDLR", "sakura", "prism-rays").unwrap();
        let kid_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        // Unicode ROM path owned by Owner -> Owner .sav beside ROM, Secondary .sav strictly pure-ASCII
        let unicode_rom = "roms/nds/Pokémon Diamond (USA).nds";
        let owner_sav_path = root.join("roms/nds/Pokémon Diamond (USA).sav");
        fs::create_dir_all(owner_sav_path.parent().unwrap()).unwrap();
        let sav_payload = vec![0x5Au8; 8192];
        fs::write(&owner_sav_path, &sav_payload).unwrap();
        let expected_sha = sha256_hex(&sav_payload);

        // Copy Owner -> Secondary (even though ROM path has 'é', dest path is strictly pure-ASCII!)
        let copy_rep = transfer_ds_save_between_profiles(
            root,
            unicode_rom,
            "ADAE",
            "owner001",
            &kid_uid,
            false,
        )
        .unwrap();
        assert!(!copy_rep.moved);
        assert!(copy_rep.previous_dest_archived.is_none());
        assert_eq!(copy_rep.sha256_hex, expected_sha);
        assert_eq!(copy_rep.bytes_transferred, 8192);
        assert!(copy_rep.dest_rel_path.is_ascii());
        let expected_fnv = fnv32_path(unicode_rom);
        assert_eq!(
            copy_rep.dest_rel_path,
            format!("_aura/p/{kid_uid}/nds/ADAE_{expected_fnv:08x}.sav")
        );
        // Both source and dest exist after copy
        assert!(owner_sav_path.is_file());
        assert!(root.join(&copy_rep.dest_rel_path).is_file());

        // Move Secondary -> Owner using an ASCII ROM path (and NTR- prefix + drive prefix canonicalization)
        let ascii_rom = "sdmc:\\roms\\nds\\Mario Kart DS.nds";
        let mario_fnv = fnv32_path(ascii_rom);
        let kid_mario_sav = root.join(format!("_aura/p/{kid_uid}/nds/AMCE_{mario_fnv:08x}.sav"));
        fs::create_dir_all(kid_mario_sav.parent().unwrap()).unwrap();
        let mario_payload = vec![0xA5u8; 4096];
        fs::write(&kid_mario_sav, &mario_payload).unwrap();

        let move_rep = transfer_ds_save_between_profiles(
            root,
            ascii_rom,
            "NTR-AMCE",
            &kid_uid,
            "owner001",
            true,
        )
        .unwrap();
        assert!(move_rep.moved);
        assert!(move_rep.previous_dest_archived.is_none());
        assert_eq!(move_rep.dest_rel_path, "roms/nds/Mario Kart DS.sav");
        assert_eq!(move_rep.sha256_hex, sha256_hex(&mario_payload));
        assert!(!kid_mario_sav.exists());
        assert_eq!(
            fs::read(root.join("roms/nds/Mario Kart DS.sav")).unwrap(),
            mario_payload
        );

        // Preserve the actual UTF-8 owner path. A stale checksum from pre-gameplay
        // bytes must not prevent a new copy after the game changes its save.
        fs::write(root.join(unicode_rom), b"game").unwrap();
        let guest_path = root.join(&copy_rep.dest_rel_path);
        let old_sc = serde_json::to_vec(&DsSaveShaSidecar {
            size_bytes: 8192, sha256: expected_sha,
        }).unwrap();
        fs::write(ds_save_sidecar_path(&guest_path), &old_sc).unwrap();
        fs::write(ds_save_sidecar_path(&owner_sav_path), &old_sc).unwrap();
        fs::write(&guest_path, vec![7; 8192]).unwrap();
        let non_ascii_owner_dst = transfer_ds_save_between_profiles(
            root,
            unicode_rom,
            "ADAE",
            &kid_uid,
            "owner001",
            false,
        );
        assert!(non_ascii_owner_dst.is_ok(), "{non_ascii_owner_dst:?}");
        assert_eq!(fs::read(&owner_sav_path).unwrap(), vec![7; 8192]);
        assert!(!ds_save_sidecar_path(&owner_sav_path).exists());
    }

    #[test]
    fn transfer_ds_save_archives_existing_differing_dest_before_replacing() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Alice", 1, "ABXY", "sakura", "prism-rays").unwrap();
        let alice_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        let rom_rel = "roms/nds/Mario Kart DS.nds";
        let owner_sav = root.join("roms/nds/Mario Kart DS.sav");
        fs::create_dir_all(owner_sav.parent().unwrap()).unwrap();
        let owner_payload = vec![0x11u8; 4096];
        fs::write(&owner_sav, &owner_payload).unwrap();

        let alice_sav_rel =
            resolve_effective_ds_sav_rel_path(false, &alice_uid, "AMCE", rom_rel).unwrap();
        let alice_sav_abs = root.join(&alice_sav_rel);
        fs::create_dir_all(alice_sav_abs.parent().unwrap()).unwrap();
        let newer_alice_payload = vec![0x99u8; 4096];
        fs::write(&alice_sav_abs, &newer_alice_payload).unwrap();

        // 1. Copy Owner -> Alice where Alice already has a different save: must archive Alice's save first.
        let copy_rep = transfer_ds_save_between_profiles(
            root,
            "sdmc:/roms//nds/Mario Kart DS.nds",
            "NTR-AMCE",
            "owner001",
            &alice_uid,
            false,
        )
        .unwrap();
        assert!(!copy_rep.moved);
        let archived_rel = copy_rep
            .previous_dest_archived
            .as_deref()
            .expect("expected previous destination to be archived");
        assert!(archived_rel.contains(".prev_"));
        assert!(archived_rel.ends_with(".sav"));
        assert_eq!(fs::read(root.join(archived_rel)).unwrap(), newer_alice_payload);
        assert_eq!(fs::read(&alice_sav_abs).unwrap(), owner_payload);
        assert_eq!(fs::read(&owner_sav).unwrap(), owner_payload);

        // 2. Repeating transfer with identical bytes does not create another archive.
        let identical_rep = transfer_ds_save_between_profiles(
            root,
            rom_rel,
            "AMCE",
            "owner001",
            &alice_uid,
            false,
        )
        .unwrap();
        assert!(identical_rep.previous_dest_archived.is_none());

        // 3. Move Alice -> Owner when Owner has different bytes archives Owner's file and removes Alice's source.
        let updated_alice_payload = vec![0x42u8; 4096];
        fs::write(&alice_sav_abs, &updated_alice_payload).unwrap();
        let move_rep = transfer_ds_save_between_profiles(
            root,
            rom_rel,
            "AMCE",
            &alice_uid,
            "owner001",
            true,
        )
        .unwrap();
        assert!(move_rep.moved);
        let owner_archived = move_rep
            .previous_dest_archived
            .as_deref()
            .expect("expected owner's previous save to be archived");
        assert!(owner_archived.starts_with("roms/nds/Mario Kart DS.prev_"));
        assert_eq!(fs::read(root.join(owner_archived)).unwrap(), owner_payload);
        assert_eq!(fs::read(&owner_sav).unwrap(), updated_alice_payload);
        assert!(!alice_sav_abs.exists());
    }

    #[test]
    fn offline_assignment_is_disabled_without_mutating_owner_or_quarantine() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Alice", 3, "ABXY", "sakura", "prism-rays").unwrap();
        let alice_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        let q_name = "00040000001B5000_1734281820";
        let q_dir = root.join(PROFILE_QUARANTINE_REL).join(q_name);
        fs::create_dir_all(q_dir.join("ext")).unwrap();
        fs::create_dir_all(q_dir.join(".Spotlight-V100")).unwrap();
        fs::write(q_dir.join("main"), b"3DS_MAIN_SAVE").unwrap();
        fs::write(q_dir.join("ext/slot1.dat"), b"SLOT1").unwrap();
        // AppleDouble & Spotlight files inside quarantine must NOT be hashed
        fs::write(q_dir.join("._main"), b"APPLEDOUBLE").unwrap();
        fs::write(q_dir.join(".Spotlight-V100/idx"), b"SPOTLIGHT").unwrap();

        let pre = inspect_profiles_inventory(root).unwrap();
        assert_eq!(pre.quarantined_saves.len(), 1);
        assert_eq!(pre.quarantined_saves[0].file_count, 2);

        // Path traversal and invalid UIDs must be rejected
        assert!(resolve_quarantined_save(root, "../evil", &alice_uid).is_err());
        assert!(resolve_quarantined_save(root, q_name, "nonexist").is_err());
        assert!(resolve_quarantined_save(root, q_name, "ééé").is_err());

        assert!(resolve_quarantined_save(root, q_name, &alice_uid).unwrap_err().contains("3DS"));
        let post = inspect_profiles_inventory(root).unwrap();

        // P0-07: Quarantine directory, target profile 3ds dir, and active_save_owner.json stay untouched offline
        assert!(q_dir.is_dir());
        assert_eq!(post.quarantined_saves.len(), 1);
        let dest_title_dir = root
            .join(PROFILES_ROOT_REL)
            .join(&alice_uid)
            .join("3ds/00040000001B5000");
        assert!(!dest_title_dir.exists());
        assert!(!root.join(ACTIVE_SAVE_OWNER_REL).exists());
        assert!(post.active_3ds_owners.is_empty());

        assert!(post.pending_quarantine_reconcile.is_empty());
        assert!(!root.join(PENDING_QUARANTINE_RECONCILE_REL).exists());
    }

    #[test]
    fn corrupt_profiles_json_beside_valid_bak_recovers_and_preserves_bak_on_write_failure() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Alice", 3, "ABXY", "sakura", "prism-rays").unwrap();
        assert_eq!(inv.items.len(), 2);

        let manifest_path = root.join(PROFILES_MANIFEST_REL);
        let bak_path = atomic_fs::bak_path_for(&manifest_path);
        let part_path = atomic_fs::part_path_for(&manifest_path);
        let valid_manifest_bytes = fs::read(&manifest_path).unwrap();

        // Simulate truncated/corrupt profiles.json beside a valid profiles.json.bak
        fs::write(&manifest_path, b"{\"schemaVersion\": 1, \"profiles\": [").unwrap();
        fs::write(&bak_path, &valid_manifest_bytes).unwrap();

        // Force write failure via blocking .part directory; valid .bak must be preserved
        fs::create_dir_all(&part_path).unwrap();
        let new_manifest = default_profiles_manifest();
        let new_bytes = serde_json::to_vec_pretty(&new_manifest).unwrap();
        let write_err =
            atomic_write_with_bak(&manifest_path, &new_bytes, is_valid_profiles_manifest)
                .unwrap_err();
        assert!(!write_err.is_empty());
        assert_eq!(fs::read(&bak_path).unwrap(), valid_manifest_bytes);
        fs::remove_dir_all(&part_path).unwrap();

        // Recovery via load_or_init_manifest must restore valid .bak instead of deleting it
        let recovered = load_or_init_manifest(root).unwrap();
        assert_eq!(recovered.profiles.len(), 2);
        assert!(recovered.profiles.iter().any(|p| p.display_name == "Alice"));
        assert_eq!(fs::read(&manifest_path).unwrap(), valid_manifest_bytes);
        assert!(!bak_path.exists());
    }

    #[test]
    fn atomic_write_with_bak_and_recovery_validate_candidates_and_exact_bytes() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let profile_path = root.join("_aura/p/owner001/profile.json");
        fs::create_dir_all(profile_path.parent().unwrap()).unwrap();

        let owner_v1 = default_owner_profile();
        let mut owner_v2 = default_owner_profile();
        owner_v2.display_name = "Player One".into();
        let v1_bytes = serde_json::to_vec_pretty(&owner_v1).unwrap();
        let v2_bytes = serde_json::to_vec_pretty(&owner_v2).unwrap();

        // When both dst and .bak are corrupt but .part is valid, recovery promotes .part
        fs::write(&profile_path, b"{truncated").unwrap();
        fs::write(atomic_fs::bak_path_for(&profile_path), b"").unwrap();
        fs::write(atomic_fs::part_path_for(&profile_path), &v1_bytes).unwrap();

        recover_atomic_file(&profile_path, is_valid_user_profile).unwrap();
        assert_eq!(fs::read(&profile_path).unwrap(), v1_bytes);
        assert!(!atomic_fs::bak_path_for(&profile_path).exists());
        assert!(!atomic_fs::part_path_for(&profile_path).exists());

        // Atomic replacement verifies exact bytes via reopened readback and cleans .bak
        atomic_write_with_bak(&profile_path, &v2_bytes, is_valid_user_profile).unwrap();
        assert_eq!(fs::read(&profile_path).unwrap(), v2_bytes);
        assert!(!atomic_fs::bak_path_for(&profile_path).exists());
        assert!(!atomic_fs::part_path_for(&profile_path).exists());
    }

    #[test]
    fn resolve_quarantined_save_preserves_existing_live_save_and_checks_allow_empty() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Bob", 1, "", "sakura", "prism-rays").unwrap();
        let bob_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        let tid_hex = "000400000011C400";
        let dest_three_ds = root.join(PROFILES_ROOT_REL).join(&bob_uid).join("3ds");
        let dest_title_dir = dest_three_ds.join(tid_hex);
        fs::create_dir_all(&dest_title_dir).unwrap();
        fs::write(dest_title_dir.join("live.dat"), b"LIVE_SAVE").unwrap();

        let q_name = format!("{tid_hex}_1734289999");
        let q_dir = root.join(PROFILE_QUARANTINE_REL).join(&q_name);
        fs::create_dir_all(q_dir.join("sub")).unwrap();
        fs::write(q_dir.join("main.bak"), b"BAK_SAVE").unwrap();
        fs::write(q_dir.join("sub/slot.part"), b"PART_SAVE").unwrap();

        assert!(resolve_quarantined_save(root, &q_name, &bob_uid).is_err());
        // Quarantine remains on disk, live save directory remains untouched offline
        assert!(q_dir.is_dir());
        assert_eq!(fs::read(dest_title_dir.join("live.dat")).unwrap(), b"LIVE_SAVE");
        assert!(!dest_title_dir.join("main.bak").exists());
        assert!(!root.join(PENDING_QUARANTINE_RECONCILE_REL).exists());

        let q_empty_name = format!("{tid_hex}_1797336001");
        let q_empty = root.join(PROFILE_QUARANTINE_REL).join(&q_empty_name);
        fs::create_dir_all(&q_empty).unwrap();
        assert!(resolve_quarantined_save_ex(root, &q_empty_name, &bob_uid, false, false).is_err());
        assert!(resolve_quarantined_save_ex(root, &q_empty_name, &bob_uid, true, true).is_err());
        assert!(!root.join(PENDING_QUARANTINE_RECONCILE_REL).exists());
        assert!(q_empty.is_dir());
    }

    #[test]
    fn delete_profile_refuses_live_owner_and_swap_journal_and_persists_manifest_before_moving_dir() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Alice", 3, "ABXY", "sakura", "prism-rays").unwrap();
        let alice_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        // 1. Refuse deleting profile while it owns a live 3DS save (v2 owner manifest)
        let owner_json_path = root.join(ACTIVE_SAVE_OWNER_REL);
        fs::write(
            &owner_json_path,
            format!(
                "{{\"schemaVersion\":2,\"digestVersion\":2,\"titles\":[{{\"titleIdHex\":\"00040000001B5000\",\"ownerUid\":\"{alice_uid}\",\"sha256\":\"{}\"}}]}}",
                "a".repeat(64)
            ),
        )
        .unwrap();
        let err_owner = delete_profile(root, &alice_uid).unwrap_err();
        assert!(err_owner.contains("owns live 3DS save"));
        assert!(root.join(format!("_aura/p/{alice_uid}")).is_dir());
        fs::remove_file(&owner_json_path).unwrap();

        // 2. Refuse deleting profile while referenced in pending .swap_journal.json
        let journal_path = root.join(PROFILE_SWAP_JOURNAL_REL);
        fs::write(
            &journal_path,
            format!(
                "{{\"schemaVersion\":2,\"phase\":\"STAGED_A\",\"mediaType\":1,\"titleIdHex\":\"00040000001B5000\",\"fromUid\":\"owner001\",\"toUid\":\"{alice_uid}\",\"fileCount\":2,\"outgoingSha256\":\"{}\",\"incomingSha256\":\"{}\"}}",
                "a".repeat(64),
                "b".repeat(64)
            ),
        )
        .unwrap();
        let err_journal = delete_profile(root, &alice_uid).unwrap_err();
        assert!(err_journal.contains(".swap_journal.json"));
        assert!(root.join(format!("_aura/p/{alice_uid}")).is_dir());
        fs::remove_file(&journal_path).unwrap();

        // 3. Manifest persistence failure leaves profile_dir intact; quarantine move failure rolls back profiles.json
        let manifest_path = root.join(PROFILES_MANIFEST_REL);
        let manifest_part = atomic_fs::part_path_for(&manifest_path);
        fs::create_dir_all(&manifest_part).unwrap();
        assert!(delete_profile(root, &alice_uid).is_err());
        assert!(root.join(format!("_aura/p/{alice_uid}")).is_dir());
        fs::remove_dir_all(&manifest_part).unwrap();

        // Force quarantine directory creation to fail by placing a regular file at .quarantine
        let quarantine_root = root.join(PROFILE_QUARANTINE_REL);
        fs::write(&quarantine_root, b"BLOCKER").unwrap();
        assert!(delete_profile(root, &alice_uid).is_err());
        // profiles.json MUST have rolled back so Alice is still present
        let after_rollback = inspect_profiles_inventory(root).unwrap();
        assert!(after_rollback.items.iter().any(|i| i.profile.uid8 == alice_uid));
        assert!(root.join(format!("_aura/p/{alice_uid}")).is_dir());
        fs::remove_file(&quarantine_root).unwrap();

        // 4. Clean delete persists manifest, quarantines profile_dir, and reserves UID against reuse (R2-13)
        let after_delete = delete_profile(root, &alice_uid).unwrap();
        assert!(!after_delete.items.iter().any(|i| i.profile.uid8 == alice_uid));
        assert!(!root.join(format!("_aura/p/{alice_uid}")).exists());
        assert!(!root.join(PROFILE_DELETE_JOURNAL_REL).exists());

        // Recreating with the same display name must NOT reuse the quarantined UID (R2-13)
        let recreated = create_profile(root, "Alice", 3, "ABXY", "sakura", "prism-rays").unwrap();
        let new_alice = recreated
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap();
        assert_ne!(new_alice.profile.uid8, alice_uid);
    }

    #[cfg(unix)]
    #[test]
    fn r2_01_unreadable_backup_and_recover_atomic_dir_preserve_files() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let root = dir.path();

        // 1. Unreadable profiles.json.bak must fail closed without unlinking .bak or falling back to defaults
        let manifest_path = root.join(PROFILES_MANIFEST_REL);
        fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
        fs::write(&manifest_path, b"{truncated").unwrap();
        let bak_path = atomic_fs::bak_path_for(&manifest_path);
        fs::write(&bak_path, b"keep-me").unwrap();
        fs::set_permissions(&bak_path, fs::Permissions::from_mode(0o000)).unwrap();

        let err = load_or_init_manifest(root).unwrap_err();
        assert!(err.contains("unreadable") || err.contains("Unreadable") || err.contains("Permission"));
        assert!(bak_path.exists());
        fs::set_permissions(&bak_path, fs::Permissions::from_mode(0o644)).unwrap();

        // 2. Unreadable target dir in recover_atomic_dir must error and NEVER unlink dst or bak
        let three_ds = root.join("_aura/p/owner001/3ds");
        let dst = three_ds.join("00040000001B5000");
        let part = three_ds.join("00040000001B5000.part");
        let bak = three_ds.join("00040000001B5000.bak");
        let meta = three_ds.join("00040000001B5000.meta.json");
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("main"), b"SAVE").unwrap();
        fs::create_dir_all(&bak).unwrap();
        fs::write(bak.join("main"), b"OLD").unwrap();
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o000)).unwrap();

        let dir_err = recover_atomic_dir(&dst, &part, &bak, &meta).unwrap_err();
        assert!(dir_err.contains("unreadable"));
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(dst.join("main").is_file());
        assert!(bak.join("main").is_file());
    }

    #[test]
    fn r2_01_r2_05_p0_10_ds_save_sidecar_rom_binding_and_legacy_crc8_fallback() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Kid", 2, "UDLR", "sakura", "prism-rays").unwrap();
        let kid_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        // P0-10: Legacy CRC-8 save in secondary profile is found & migrated to FNV-32 on move to owner
        let rom_rel = "roms/nds/Chrono Trigger (USA).nds";
        let legacy_paths =
            enumerate_legacy_crc8_ds_sav_rel_paths(&kid_uid, "YQUE", rom_rel).unwrap();
        let legacy_abs = root.join(&legacy_paths[0]);
        fs::create_dir_all(legacy_abs.parent().unwrap()).unwrap();
        let payload = vec![0x33u8; 4096];
        fs::write(&legacy_abs, &payload).unwrap();

        let moved = transfer_ds_save_between_profiles(
            root,
            rom_rel,
            "YQUE",
            &kid_uid,
            "owner001",
            true,
        )
        .unwrap();
        assert_eq!(moved.source_rel_path, legacy_paths[0]);
        assert!(!legacy_abs.exists());

        // Write to secondary writes .sav AND .sav.meta ROM binding, cleaning transient tx sidecars on commit
        let copied = transfer_ds_save_between_profiles(
            root,
            rom_rel,
            "YQUE",
            "owner001",
            &kid_uid,
            false,
        )
        .unwrap();
        let dst_abs = root.join(&copied.dest_rel_path);
        assert_eq!(
            fs::read_to_string(ds_save_rom_meta_path(&dst_abs))
                .unwrap()
                .trim(),
            "/roms/nds/Chrono Trigger (USA).nds"
        );

        // Tampering .sav against an in-flight .bak.sha256 sidecar triggers .bak recovery via recover_ds_save_with_sidecar
        let bak_abs = atomic_fs::bak_path_for(&dst_abs);
        let bak_sidecar = ds_save_sidecar_path(&bak_abs);
        let part_sidecar = ds_save_sidecar_path(&atomic_fs::part_path_for(&dst_abs));
        let orig_bytes = fs::read(&dst_abs).unwrap();
        let orig_sc = serde_json::to_vec_pretty(&DsSaveShaSidecar {
            size_bytes: orig_bytes.len() as u64,
            sha256: sha256_hex(&orig_bytes),
        })
        .unwrap();
        fs::write(&bak_abs, &orig_bytes).unwrap();
        fs::write(&bak_sidecar, &orig_sc).unwrap();
        fs::write(&part_sidecar, &orig_sc).unwrap();
        fs::write(&dst_abs, b"TRUNCATED_BYTES").unwrap();

        recover_ds_save_with_sidecar(&dst_abs).unwrap();
        assert_eq!(fs::read(&dst_abs).unwrap(), orig_bytes);
        assert!(!bak_sidecar.exists());
        assert!(!part_sidecar.exists());

        // P0-10: Collision detected if .meta points to another ROM path
        fs::write(ds_save_rom_meta_path(&dst_abs), "/roms/nds/Other Game.nds\n").unwrap();
        let collision = transfer_ds_save_between_profiles(
            root,
            rom_rel,
            "YQUE",
            &kid_uid,
            "owner001",
            false,
        )
        .unwrap_err();
        assert!(collision.contains("collision"));

        // R2-05: ActiveSaveOwners rejects empty `{}` and invalid UIDs on strict load
        fs::write(root.join(ACTIVE_SAVE_OWNER_REL), "{}").unwrap();
        assert!(load_active_save_owners_strict(root).is_err());
        fs::write(
            root.join(ACTIVE_SAVE_OWNER_REL),
            format!(
                "{{\"schemaVersion\":2,\"digestVersion\":2,\"titles\":[{{\"titleIdHex\":\"00040000001B5000\",\"ownerUid\":\"bad!\",\"sha256\":\"{}\"}}]}}",
                "a".repeat(64)
            ),
        )
        .unwrap();
        assert!(load_active_save_owners_strict(root).is_err());

        // R2-05: Strict multi-record save + readback passes cleanly
        save_active_save_owners_strict(
            root,
            &[ActiveSaveOwnerRecord {
                title_id_hex: "00040000001B5000".into(),
                owner_uid: kid_uid,
                sha256_hex: "a".repeat(64),
            }],
        )
        .unwrap();
        let loaded = load_active_save_owners_strict(root).unwrap();
        assert_eq!(loaded.len(), 1);
    }

    #[test]
    fn r2_13_delete_journal_crash_recovery_moves_orphan_profile_dir_and_reserves_uid() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let inv = create_profile(root, "Eve", 1, "", "sakura", "prism-rays").unwrap();
        let eve_uid = inv
            .items
            .iter()
            .find(|i| !i.profile.is_owner)
            .unwrap()
            .profile
            .uid8
            .clone();

        // Simulate crash after manifest update committed while _aura/p/<uid> still exists
        let mut manifest = load_or_init_manifest(root).unwrap();
        manifest.profiles.retain(|p| p.uid8 != eve_uid);
        let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        atomic_write_with_bak(
            &root.join(PROFILES_MANIFEST_REL),
            &m_bytes,
            is_valid_profiles_manifest,
        )
        .unwrap();
        let journal = PendingProfileDeleteJournal {
            schema_version: 1,
            uid8: eve_uid.clone(),
            phase: "MANIFEST_COMMITTED".into(),
            quarantine_dir: None,
            created_unix: 1_734_281_820,
        };
        let j_bytes = serde_json::to_vec_pretty(&journal).unwrap();
        atomic_write_with_bak(
            &root.join(PROFILE_DELETE_JOURNAL_REL),
            &j_bytes,
            is_valid_pending_delete_journal,
        )
        .unwrap();

        // Creating a new profile recovers the pending delete journal and quarantines the orphaned dir
        let after = create_profile(root, "Eve", 1, "", "sakura", "prism-rays").unwrap();
        assert!(!root.join(PROFILE_DELETE_JOURNAL_REL).exists());
        assert!(!root.join(format!("_aura/p/{eve_uid}")).exists());
        assert!(
            after
                .items
                .iter()
                .filter(|i| !i.profile.is_owner)
                .all(|i| i.profile.uid8 != eve_uid)
        );
    }
}
