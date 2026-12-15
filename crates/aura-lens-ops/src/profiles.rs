use crate::executor::VolumeWriteGuard;
use aura_lens_core::{
    ACTIVE_SAVE_OWNER_REL, AURA_DEFAULT_QUICK_RETURN, ActiveSaveOwnerRecord, MAX_PROFILES,
    PROFILE_QUARANTINE_REL, PROFILES_MANIFEST_REL, PROFILES_ROOT_REL, ProfilesInventory,
    ProfilesManifest, UserProfile, clamp_user_profile, collect_3ds_save_tree,
    default_owner_profile, default_profiles_manifest, generate_uid8, inspect_profiles,
    parse_active_save_owner_manifest, parse_profiles_manifest, parse_quarantine_save_dir_name,
    profile_avatar_preset_color, resolve_effective_ds_sav_rel_path, sanitize_uid8, sha256_hex,
    validate_kid_lock_pin, validate_rel_path,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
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
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn part_path_for(dst: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dst.display()))
}

fn bak_path_for(dst: &Path) -> PathBuf {
    PathBuf::from(format!("{}.bak", dst.display()))
}

/// Crash recovery matching `aura_recover_atomic_file` in `aura_atomic_fs.h`:
/// restores `<dst>.bak` if `<dst>` is missing, and cleans stale `.part` / `.bak`.
fn recover_atomic_file(dst: &Path) -> Result<(), String> {
    let part = part_path_for(dst);
    let bak = bak_path_for(dst);

    if part.is_file() {
        let _ = fs::remove_file(&part);
    }
    if !dst.exists() && bak.is_file() {
        fs::rename(&bak, dst).map_err(|e| {
            format!(
                "Failed recovering {} from {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
    } else if dst.exists() && bak.is_file() {
        let _ = fs::remove_file(&bak);
    }
    Ok(())
}

/// Atomic file write matching `aura_atomic_write_bytes` in `aura_atomic_fs.h`:
/// writes `<dst>.part`, fsyncs, moves existing `<dst>` -> `<dst>.bak`,
/// moves `<dst>.part` -> `<dst>` (rolling back `<dst>.bak` on error), and removes `<dst>.bak`.
fn atomic_write_with_bak(dst: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory {}: {e}", parent.display()))?;
    }

    recover_atomic_file(dst)?;

    let part = part_path_for(dst);
    let bak = bak_path_for(dst);

    let mut f = File::create(&part)
        .map_err(|e| format!("Failed creating temp file {}: {e}", part.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("Failed writing temp file {}: {e}", part.display()))?;
    f.sync_all()
        .map_err(|e| format!("Failed syncing temp file {}: {e}", part.display()))?;
    drop(f);

    let had_orig = dst.is_file();
    if had_orig {
        if bak.exists() {
            let _ = fs::remove_file(&bak);
        }
        if let Err(e) = fs::rename(dst, &bak) {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "Failed moving {} to backup {}: {e}",
                dst.display(),
                bak.display()
            ));
        }
    }

    if let Err(e) = fs::rename(&part, dst) {
        if had_orig {
            let _ = fs::rename(&bak, dst);
        }
        let _ = fs::remove_file(&part);
        return Err(format!(
            "Failed finalizing atomic replacement {}: {e}",
            dst.display()
        ));
    }

    if had_orig && bak.is_file() {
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

fn load_or_init_manifest(card_path: &Path) -> Result<ProfilesManifest, String> {
    let manifest_path = card_path.join(PROFILES_MANIFEST_REL);
    recover_atomic_file(&manifest_path)?;

    if manifest_path.is_file() {
        let raw = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?;
        parse_profiles_manifest(&raw).map_err(|e| e.message)
    } else {
        Ok(default_profiles_manifest())
    }
}

fn save_profile_files(
    card_path: &Path,
    profile: &UserProfile,
    manifest: &ProfilesManifest,
) -> Result<(), String> {
    let profile_dir = card_path.join(PROFILES_ROOT_REL).join(&profile.uid8);
    for sub in ["nds", "3ds", "cheats"] {
        fs::create_dir_all(profile_dir.join(sub)).map_err(|e| {
            format!(
                "Failed creating profile directory {}: {e}",
                profile_dir.join(sub).display()
            )
        })?;
    }

    let profile_json = serde_json::to_vec_pretty(profile)
        .map_err(|e| format!("Failed serializing profile.json: {e}"))?;
    atomic_write_with_bak(&profile_dir.join("profile.json"), &profile_json)?;

    let manifest_json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed serializing profiles.json: {e}"))?;
    atomic_write_with_bak(&card_path.join(PROFILES_MANIFEST_REL), &manifest_json)?;
    Ok(())
}

fn ensure_owner_dir_seeded(card_path: &Path, manifest: &ProfilesManifest) -> Result<(), String> {
    if let Some(owner) = manifest.profiles.iter().find(|p| p.is_owner) {
        let owner_dir = card_path.join(PROFILES_ROOT_REL).join(&owner.uid8);
        let owner_json = owner_dir.join("profile.json");
        if !owner_json.is_file() {
            for sub in ["nds", "3ds", "cheats"] {
                fs::create_dir_all(owner_dir.join(sub)).map_err(|e| {
                    format!(
                        "Failed creating owner profile directory {}: {e}",
                        owner_dir.join(sub).display()
                    )
                })?;
            }
            let raw = serde_json::to_vec_pretty(owner)
                .map_err(|e| format!("Failed serializing owner profile.json: {e}"))?;
            atomic_write_with_bak(&owner_json, &raw)?;
        }
    }
    Ok(())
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
    let mut manifest = load_or_init_manifest(card_path)?;
    if manifest.profiles.len() >= MAX_PROFILES {
        return Err(format!(
            "Maximum of {MAX_PROFILES} profiles reached on this SD card."
        ));
    }

    ensure_owner_dir_seeded(card_path, &manifest)?;

    let mut salt = 0u32;
    let uid8 = loop {
        let candidate = generate_uid8(trimmed_name, salt);
        if candidate != "owner001" && !manifest.profiles.iter().any(|p| p.uid8 == candidate) {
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

    manifest.profiles.push(profile.clone());
    save_profile_files(card_path, &profile, &manifest)?;
    inspect_profiles(card_path).map_err(|e| e.message)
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
    profile.pin_combo = validate_kid_lock_pin(&profile.pin_combo).map_err(|e| e.message)?;

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let mut manifest = load_or_init_manifest(card_path)?;
    ensure_owner_dir_seeded(card_path, &manifest)?;

    let target_uid = sanitize_uid8(&profile.uid8);
    let idx = manifest
        .profiles
        .iter()
        .position(|p| p.uid8 == target_uid)
        .ok_or_else(|| format!("Profile '{target_uid}' not found."))?;

    profile.uid8 = target_uid;
    profile.is_owner = manifest.profiles[idx].is_owner;
    clamp_user_profile(&mut profile);

    manifest.profiles[idx] = profile.clone();
    save_profile_files(card_path, &profile, &manifest)?;
    inspect_profiles(card_path).map_err(|e| e.message)
}

/// Deletes a secondary profile from the manifest and quarantines its directory.
/// Explicitly refuses deleting the Owner (`is_owner == true`) profile.
pub fn delete_profile(card_path: &Path, uid8: &str) -> Result<ProfilesInventory, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let target_uid = sanitize_uid8(uid8);
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let mut manifest = load_or_init_manifest(card_path)?;

    let idx = manifest
        .profiles
        .iter()
        .position(|p| p.uid8 == target_uid)
        .ok_or_else(|| format!("Profile '{target_uid}' not found."))?;

    if manifest.profiles[idx].is_owner {
        return Err("Refusing to delete the Owner profile (isOwner == true).".into());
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

    let profile_dir = card_path.join(PROFILES_ROOT_REL).join(&target_uid);
    if profile_dir.is_dir() {
        let quarantine_root = card_path.join(PROFILE_QUARANTINE_REL);
        fs::create_dir_all(&quarantine_root).map_err(|e| {
            format!(
                "Failed creating quarantine directory {}: {e}",
                quarantine_root.display()
            )
        })?;
        let mut q_dest = quarantine_root.join(format!("{target_uid}_{}", unix_now()));
        let mut suffix = 0u32;
        while q_dest.exists() {
            suffix += 1;
            q_dest = quarantine_root.join(format!("{target_uid}_{}_{suffix}", unix_now()));
        }
        fs::rename(&profile_dir, &q_dest).map_err(|e| {
            format!(
                "Failed quarantining profile folder {} -> {}: {e}",
                profile_dir.display(),
                q_dest.display()
            )
        })?;
    }

    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("Failed serializing profiles.json: {e}"))?;
    atomic_write_with_bak(&card_path.join(PROFILES_MANIFEST_REL), &manifest_json)?;

    inspect_profiles(card_path).map_err(|e| e.message)
}

/// Copies or moves a DS `.sav` file between two profiles using deterministic CRC-8 path
/// resolution, verifying SHA-256 on disk, writing via `.part`/`.bak` replacement, and
/// requiring strictly pure-ASCII destination paths.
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
    validate_rel_path(rom_rel_path).map_err(|e| e.message)?;

    let from_clean = sanitize_uid8(from_uid8);
    let to_clean = sanitize_uid8(to_uid8);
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

    let src_rel = resolve_effective_ds_sav_rel_path(
        from_profile.is_owner,
        &from_profile.uid8,
        game_code,
        rom_rel_path,
    )
    .map_err(|e| e.message)?;
    let dst_rel = resolve_effective_ds_sav_rel_path(
        to_profile.is_owner,
        &to_profile.uid8,
        game_code,
        rom_rel_path,
    )
    .map_err(|e| e.message)?;

    if !dst_rel.is_ascii() {
        return Err(format!(
            "Refusing to write non-ASCII destination save path: {dst_rel}"
        ));
    }

    let src_abs = card_path.join(&src_rel);
    if !src_abs.is_file() {
        return Err(format!(
            "Source DS save file not found at /{src_rel}"
        ));
    }

    let src_bytes = fs::read(&src_abs)
        .map_err(|e| format!("Failed reading source save {}: {e}", src_abs.display()))?;
    if src_bytes.is_empty() {
        return Err(format!("Source save /{src_rel} is empty (0 bytes)."));
    }
    let expected_sha = sha256_hex(&src_bytes);

    let dst_abs = card_path.join(&dst_rel);
    atomic_write_with_bak(&dst_abs, &src_bytes)?;

    let read_back = fs::read(&dst_abs)
        .map_err(|e| format!("Failed verifying written save {}: {e}", dst_abs.display()))?;
    let actual_sha = sha256_hex(&read_back);
    if actual_sha != expected_sha {
        return Err(format!(
            "SHA-256 verification failed after writing /{dst_rel} (expected {expected_sha}, got {actual_sha})."
        ));
    }

    if move_file {
        fs::remove_file(&src_abs).map_err(|e| {
            format!(
                "Copied and verified /{dst_rel}, but failed removing source {}: {e}",
                src_abs.display()
            )
        })?;
    }

    Ok(SaveTransferReport {
        from_uid8: from_profile.uid8.clone(),
        to_uid8: to_profile.uid8.clone(),
        source_rel_path: src_rel,
        dest_rel_path: dst_rel,
        bytes_transferred: src_bytes.len() as u64,
        sha256_hex: actual_sha,
        moved: move_file,
    })
}

/// Inspects Aura multi-user profiles (including 3DS live ownership, swap journal, and quarantine).
pub fn inspect_profiles_inventory(card_path: &Path) -> Result<ProfilesInventory, String> {
    inspect_profiles(card_path).map_err(|e| e.message)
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
    titles: Vec<ActiveSaveOwnerWireEntry<'a>>,
}

fn recover_atomic_dir(dst: &Path, part: &Path, bak: &Path) -> Result<(), String> {
    if part.exists() {
        fs::remove_dir_all(part)
            .map_err(|e| format!("Failed cleaning stale staging dir {}: {e}", part.display()))?;
    }
    if !dst.exists() && bak.exists() {
        fs::rename(bak, dst).map_err(|e| {
            format!(
                "Failed recovering directory {} from {}: {e}",
                dst.display(),
                bak.display()
            )
        })?;
    } else if dst.exists() && bak.exists() {
        let _ = fs::remove_dir_all(bak);
    }
    Ok(())
}

fn resolve_quarantined_save_with_guard(
    root: &Path,
    quarantine_dir_name: &str,
    assigned_uid: &str,
    _guard: &VolumeWriteGuard,
) -> Result<ProfilesInventory, String> {
    if !root.is_dir() {
        return Err(format!("SD card folder not found: {}", root.display()));
    }

    let clean_q_name = quarantine_dir_name.trim();
    if clean_q_name.is_empty()
        || !clean_q_name.is_ascii()
        || clean_q_name.contains('/')
        || clean_q_name.contains('\\')
    {
        return Err(format!(
            "Invalid quarantined save directory name '{quarantine_dir_name}'."
        ));
    }
    validate_rel_path(clean_q_name).map_err(|e| e.message)?;

    let (title_id_hex, _timestamp) = parse_quarantine_save_dir_name(clean_q_name).ok_or_else(|| {
        format!(
            "Quarantined directory '{clean_q_name}' does not match <TITLEID>_<TIMESTAMP>."
        )
    })?;

    let trimmed_uid = assigned_uid.trim();
    if trimmed_uid.is_empty()
        || !trimmed_uid.is_ascii()
        || trimmed_uid.len() > 8
        || !trimmed_uid.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(format!("Invalid pure-ASCII profile UID '{assigned_uid}'."));
    }
    let clean_uid = sanitize_uid8(trimmed_uid);

    let manifest = load_or_init_manifest(root)?;
    if !manifest.profiles.iter().any(|p| p.uid8 == clean_uid) {
        return Err(format!(
            "Target profile '{clean_uid}' does not exist in profiles.json."
        ));
    }

    let q_dir = root.join(PROFILE_QUARANTINE_REL).join(clean_q_name);
    let q_meta = fs::symlink_metadata(&q_dir).map_err(|_| {
        format!("Quarantined 3DS save folder not found: /{PROFILE_QUARANTINE_REL}/{clean_q_name}")
    })?;
    if q_meta.file_type().is_symlink() || !q_meta.is_dir() {
        return Err(format!(
            "Quarantined path /{PROFILE_QUARANTINE_REL}/{clean_q_name} is not a real directory."
        ));
    }
    if q_dir.join("profile.json").is_file() {
        return Err(format!(
            "Refusing to resolve deleted profile archive '{clean_q_name}' as a 3DS save."
        ));
    }

    let (files, expected_sha) = collect_3ds_save_tree(&q_dir).map_err(|e| e.message)?;
    if files.is_empty() {
        return Err(format!(
            "Quarantined folder '{clean_q_name}' contains no valid 3DS save files."
        ));
    }

    let three_ds_root = root.join(PROFILES_ROOT_REL).join(&clean_uid).join("3ds");
    fs::create_dir_all(&three_ds_root).map_err(|e| {
        format!(
            "Failed creating 3DS profile save root {}: {e}",
            three_ds_root.display()
        )
    })?;

    let dest_rel = format!("{PROFILES_ROOT_REL}/{clean_uid}/3ds/{title_id_hex}");
    if !dest_rel.is_ascii() {
        return Err(format!(
            "Refusing to write non-ASCII 3DS save path: /{dest_rel}"
        ));
    }
    validate_rel_path(&dest_rel).map_err(|e| e.message)?;

    let dest_dir = three_ds_root.join(&title_id_hex);
    let part_dir = three_ds_root.join(format!("{title_id_hex}.part"));
    let bak_dir = three_ds_root.join(format!("{title_id_hex}.bak"));
    recover_atomic_dir(&dest_dir, &part_dir, &bak_dir)?;

    fs::create_dir_all(&part_dir).map_err(|e| {
        format!(
            "Failed creating staging directory {}: {e}",
            part_dir.display()
        )
    })?;

    let write_res: Result<(), String> = (|| {
        for (rel_with_slash, bytes) in &files {
            let rel_inner = rel_with_slash.trim_start_matches('/');
            validate_rel_path(rel_inner).map_err(|e| e.message)?;
            let target_file = part_dir.join(rel_inner);
            if let Some(parent) = target_file.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "Failed creating save subdirectory {}: {e}",
                        parent.display()
                    )
                })?;
            }
            let mut f = File::create(&target_file).map_err(|e| {
                format!(
                    "Failed creating destination save file {}: {e}",
                    target_file.display()
                )
            })?;
            f.write_all(bytes).map_err(|e| {
                format!(
                    "Failed writing destination save file {}: {e}",
                    target_file.display()
                )
            })?;
            f.sync_all().map_err(|e| {
                format!(
                    "Failed syncing destination save file {}: {e}",
                    target_file.display()
                )
            })?;
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_dir_all(&part_dir);
        return Err(err);
    }

    let (_, staged_sha) = collect_3ds_save_tree(&part_dir).map_err(|e| {
        let _ = fs::remove_dir_all(&part_dir);
        e.message
    })?;
    if staged_sha != expected_sha {
        let _ = fs::remove_dir_all(&part_dir);
        return Err(format!(
            "SHA-256 verification failed on staged 3DS save tree (expected {expected_sha}, got {staged_sha})."
        ));
    }

    let had_existing_dest = dest_dir.exists();
    if had_existing_dest {
        if let Err(e) = fs::rename(&dest_dir, &bak_dir) {
            let _ = fs::remove_dir_all(&part_dir);
            return Err(format!(
                "Failed backing up existing 3DS save {} -> {}: {e}",
                dest_dir.display(),
                bak_dir.display()
            ));
        }
    }

    if let Err(e) = fs::rename(&part_dir, &dest_dir) {
        if had_existing_dest {
            let _ = fs::rename(&bak_dir, &dest_dir);
        }
        let _ = fs::remove_dir_all(&part_dir);
        return Err(format!(
            "Failed finalizing 3DS save folder {}: {e}",
            dest_dir.display()
        ));
    }

    if had_existing_dest && bak_dir.exists() {
        let _ = fs::remove_dir_all(&bak_dir);
    }

    let owner_json_path = root.join(ACTIVE_SAVE_OWNER_REL);
    recover_atomic_file(&owner_json_path)?;
    let mut owners = if owner_json_path.is_file() {
        let raw = fs::read_to_string(&owner_json_path)
            .map_err(|e| format!("Failed reading {}: {e}", owner_json_path.display()))?;
        parse_active_save_owner_manifest(&raw).map_err(|e| e.message)?
    } else {
        Vec::new()
    };

    owners.retain(|r| !r.title_id_hex.eq_ignore_ascii_case(&title_id_hex));
    owners.push(ActiveSaveOwnerRecord {
        title_id_hex,
        owner_uid: clean_uid,
        sha256_hex: expected_sha,
    });
    owners.sort_by(|a, b| a.title_id_hex.cmp(&b.title_id_hex));

    let wire_titles: Vec<ActiveSaveOwnerWireEntry<'_>> = owners
        .iter()
        .map(|rec| ActiveSaveOwnerWireEntry {
            title_id_hex: &rec.title_id_hex,
            owner_uid: &rec.owner_uid,
            sha256: &rec.sha256_hex,
        })
        .collect();
    let owner_doc = ActiveSaveOwnerWireDoc {
        schema_version: 1,
        titles: wire_titles,
    };
    let owner_bytes = serde_json::to_vec_pretty(&owner_doc)
        .map_err(|e| format!("Failed serializing active_save_owner.json: {e}"))?;
    atomic_write_with_bak(&owner_json_path, &owner_bytes)?;

    fs::remove_dir_all(&q_dir).map_err(|e| {
        format!(
            "Assigned save owner and updated active_save_owner.json, but failed removing quarantine dir {}: {e}",
            q_dir.display()
        )
    })?;

    inspect_profiles_inventory(root)
}

/// Assigns ownership of a quarantined 3DS HOME Menu save snapshot (`/ _aura/profiles/.quarantine/<TITLEID>_<TIMESTAMP>/`)
/// to a target profile, copying the non-`._*` save tree into `/_aura/p/<uid8>/3ds/<TITLEID_HEX>/`,
/// updating `active_save_owner.json` atomically, and removing the quarantine directory.
pub fn resolve_quarantined_save(
    root: &Path,
    quarantine_dir_name: &str,
    assigned_uid: &str,
) -> Result<ProfilesInventory, String> {
    if !root.is_dir() {
        return Err(format!("SD card folder not found: {}", root.display()));
    }
    let guard = VolumeWriteGuard::acquire(root)?;
    resolve_quarantined_save_with_guard(root, quarantine_dir_name, assigned_uid, &guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::crc8_path;
    use tempfile::TempDir;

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
        assert_eq!(copy_rep.sha256_hex, expected_sha);
        assert_eq!(copy_rep.bytes_transferred, 8192);
        assert!(copy_rep.dest_rel_path.is_ascii());
        let expected_crc = crc8_path(unicode_rom);
        assert_eq!(
            copy_rep.dest_rel_path,
            format!("_aura/p/{kid_uid}/nds/ADAE_{expected_crc:02x}.sav")
        );
        // Both source and dest exist after copy
        assert!(owner_sav_path.is_file());
        assert!(root.join(&copy_rep.dest_rel_path).is_file());

        // Move Secondary -> Owner using an ASCII ROM path
        let ascii_rom = "roms/nds/Mario Kart DS.nds";
        let mario_crc = crc8_path(ascii_rom);
        let kid_mario_sav = root.join(format!("_aura/p/{kid_uid}/nds/AMCE_{mario_crc:02x}.sav"));
        fs::create_dir_all(kid_mario_sav.parent().unwrap()).unwrap();
        let mario_payload = vec![0xA5u8; 4096];
        fs::write(&kid_mario_sav, &mario_payload).unwrap();

        let move_rep = transfer_ds_save_between_profiles(
            root,
            ascii_rom,
            "AMCE",
            &kid_uid,
            "owner001",
            true,
        )
        .unwrap();
        assert!(move_rep.moved);
        assert_eq!(move_rep.dest_rel_path, "roms/nds/Mario Kart DS.sav");
        assert_eq!(move_rep.sha256_hex, sha256_hex(&mario_payload));
        assert!(!kid_mario_sav.exists());
        assert_eq!(
            fs::read(root.join("roms/nds/Mario Kart DS.sav")).unwrap(),
            mario_payload
        );

        // Refusing non-ASCII destination when transferring back to Owner for a non-ASCII ROM
        let non_ascii_owner_dst = transfer_ds_save_between_profiles(
            root,
            unicode_rom,
            "ADAE",
            &kid_uid,
            "owner001",
            false,
        );
        assert!(non_ascii_owner_dst.is_err());
    }

    #[test]
    fn resolve_quarantined_save_round_trip_copies_hashes_updates_owner_and_cleans_quarantine() {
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
        // AppleDouble & Spotlight files inside quarantine must NOT be copied or hashed
        fs::write(q_dir.join("._main"), b"APPLEDOUBLE").unwrap();
        fs::write(q_dir.join(".Spotlight-V100/idx"), b"SPOTLIGHT").unwrap();

        let pre = inspect_profiles_inventory(root).unwrap();
        assert_eq!(pre.quarantined_saves.len(), 1);
        assert_eq!(pre.quarantined_saves[0].file_count, 2);

        // Path traversal and invalid UIDs must be rejected
        assert!(resolve_quarantined_save(root, "../evil", &alice_uid).is_err());
        assert!(resolve_quarantined_save(root, q_name, "nonexist").is_err());
        assert!(resolve_quarantined_save(root, q_name, "ééé").is_err());

        let post = resolve_quarantined_save(root, q_name, &alice_uid).unwrap();
        assert!(post.quarantined_saves.is_empty());
        assert!(!q_dir.exists());

        let dest_title_dir = root
            .join(PROFILES_ROOT_REL)
            .join(&alice_uid)
            .join("3ds/00040000001B5000");
        assert!(dest_title_dir.join("main").is_file());
        assert!(dest_title_dir.join("ext/slot1.dat").is_file());
        assert!(!dest_title_dir.join("._main").exists());
        assert!(!dest_title_dir.join(".Spotlight-V100").exists());

        assert_eq!(post.active_3ds_owners.len(), 1);
        let owner_rec = &post.active_3ds_owners[0];
        assert_eq!(owner_rec.title_id_hex, "00040000001B5000");
        assert_eq!(owner_rec.owner_uid, alice_uid);
        assert_eq!(owner_rec.sha256_hex.len(), 64);

        let (_, expected_sha) = collect_3ds_save_tree(&dest_title_dir).unwrap();
        assert_eq!(owner_rec.sha256_hex, expected_sha);

        let owner_raw = fs::read_to_string(root.join(ACTIVE_SAVE_OWNER_REL)).unwrap();
        assert!(owner_raw.contains("\"titles\""));
        assert!(owner_raw.contains("\"sha256\""));

        let alice_item = post
            .items
            .iter()
            .find(|i| i.profile.uid8 == alice_uid)
            .unwrap();
        assert_eq!(alice_item.ctr_3ds_save_count, 1);
        assert_eq!(
            alice_item.ctr_3ds_title_ids,
            vec!["00040000001B5000".to_string()]
        );
    }
}
