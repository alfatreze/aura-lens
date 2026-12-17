//! Offline transfers are restricted to verified Aura v2 snapshots and empty slots.
//! The live save, ownership records, and any pending console recovery belong to Aura.
pub mod recovered;
use crate::executor::{VolumeWriteGuard, resolve_confined_card_path};
use aura_lens_core::{
    ACTIVE_SAVE_OWNER_REL, PENDING_QUARANTINE_RECONCILE_REL, PROFILE_DELETE_JOURNAL_REL,
    PROFILE_SWAP_JOURNAL_REL, PROFILES_MANIFEST_REL, PROFILES_ROOT_REL, SaveSnapshotManifest,
    collect_3ds_save_tree, inspect_profiles, is_strict_uid8_token,
    parse_active_save_owner_manifest, parse_profiles_manifest, validate_rel_path,
    validate_save_snapshot_manifest,
};
use std::{
    fs,
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = fs::File::create_new(path).map_err(io)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(io)
}

// Publish the verified save directory first. A manifest without a directory
// blocks recovery on Aura. A failed second rename must leave the source intact.
fn publish(stage: &Path, target: &Path, temp_meta: &Path, dest_meta: &Path) -> Result<(), String> {
    fs::rename(stage, target).map_err(io)?;
    if let Err(e) = fs::rename(temp_meta, dest_meta) {
        fs::rename(target, stage).map_err(|rollback| {
            format!("The copied save needs recovery. Its source is safe. {e} (rollback failed: {rollback})")
        })?;
        return Err(io(e));
    }
    Ok(())
}

pub fn transfer(
    root: &Path,
    from: &str,
    to: &str,
    title: &str,
    moving: bool,
) -> Result<(), String> {
    if !is_strict_uid8_token(from)
        || !is_strict_uid8_token(to)
        || from.eq_ignore_ascii_case(to)
        || title.len() != 16
        || !title.starts_with("00040000")
        || !title.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Choose a 3DS game and two different profiles.".into());
    }
    let _guard = VolumeWriteGuard::acquire(root)?;
    let path = |rel: &str| resolve_confined_card_path(root, rel);
    let absent = |rel: &str| -> Result<(), String> {
        if path(rel)?.try_exists().map_err(io)? {
            return Err(format!(
                "An existing save or recovery file needs attention. Check {rel} in Aura first."
            ));
        }
        Ok(())
    };
    for journal in [
        recovered::JOURNAL,
        PROFILE_SWAP_JOURNAL_REL,
        PROFILE_DELETE_JOURNAL_REL,
        "_aura/profiles/.restore_journal.json",
        PENDING_QUARANTINE_RECONCILE_REL,
    ] {
        for suffix in ["", ".part", ".bak"] {
            absent(&format!("{journal}{suffix}"))?;
        }
    }
    for file in [PROFILES_MANIFEST_REL, ACTIVE_SAVE_OWNER_REL] {
        for suffix in [".bak", ".part"] {
            absent(&format!("{file}{suffix}"))?;
        }
    }
    let manifest =
        parse_profiles_manifest(&fs::read_to_string(path(PROFILES_MANIFEST_REL)?).map_err(io)?)
            .map_err(|e| e.message)?;
    let owners = parse_active_save_owner_manifest(
        &fs::read_to_string(path(ACTIVE_SAVE_OWNER_REL)?).map_err(io)?,
    )
    .map_err(|e| e.message)?;
    let owner = owners
        .iter()
        .find(|r| r.title_id_hex.eq_ignore_ascii_case(title))
        .ok_or("Open this title in Aura first to confirm the live player.")?;
    for uid in [from, to, &owner.owner_uid] {
        if !manifest.profiles.iter().any(|p| p.uid8 == uid) {
            return Err("Profile unavailable. Refresh the card.".into());
        }
    }
    if owner.owner_uid == to || moving && owner.owner_uid == from {
        return Err("Keep the live player’s save in place. Choose another destination or copy the snapshot.".into());
    }
    if inspect_profiles(root)
        .map_err(|e| e.message)?
        .quarantined_saves
        .iter()
        .any(|s| s.title_id_hex.eq_ignore_ascii_case(title))
    {
        return Err("Resolve the recovered save in Aura first.".into());
    }
    let src = format!("{PROFILES_ROOT_REL}/{from}/3ds/{title}");
    let dst = format!("{PROFILES_ROOT_REL}/{to}/3ds/{title}");
    for base in [&src, &dst] {
        for suffix in [
            ".bak",
            ".part",
            ".incoming",
            ".meta.json.bak",
            ".bak.meta.json",
            ".meta.json.part",
            ".incoming.meta.json",
        ] {
            absent(&format!("{base}{suffix}"))?;
        }
    }
    absent(&dst)?;
    absent(&format!("{dst}.meta.json"))?;
    absent(&format!("{PROFILES_ROOT_REL}/{to}/3ds/{}", &title[8..]))?;
    let meta = path(&format!("{src}.meta.json"))?;
    if !fs::metadata(&meta).is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024) {
        return Err("No readable Aura manifest. Make a fresh backup on the 3DS.".into());
    }
    let bytes = fs::read(&meta).map_err(io)?;
    let m: SaveSnapshotManifest =
        serde_json::from_slice(&bytes).map_err(|_| "Unreadable snapshot manifest")?;
    validate_save_snapshot_manifest(&m).map_err(|e| e.message)?;
    let (entries, digest) = collect_3ds_save_tree(&path(&src)?).map_err(|e| e.message)?;
    if !m.title_id_hex.eq_ignore_ascii_case(title)
        || m.sha256 != digest
        || m.file_count == 0
        || m.file_count as usize != entries.iter().filter(|e| !e.is_dir).count()
        || m.dir_count as usize != entries.iter().filter(|e| e.is_dir).count()
        || m.total_bytes != entries.iter().map(|e| e.bytes.len() as u64).sum::<u64>()
    {
        return Err("Snapshot data failed verification. Create a fresh copy on the 3DS.".into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let stage = path(&format!("{dst}.lens-{stamp}"))?;
    let target = path(&dst)?;
    let dest_meta = path(&format!("{dst}.meta.json"))?;
    let temp_meta = path(&format!("{dst}.lens-{stamp}.json"))?;
    fs::create_dir_all(stage.parent().ok_or("Missing destination")?).map_err(io)?;
    fs::create_dir(&stage).map_err(io)?;
    let result = (|| -> Result<(), String> {
        for entry in &entries {
            let rel = entry.rel_path.trim_start_matches('/');
            validate_rel_path(rel).map_err(|e| e.message)?;
            let child = stage.join(rel);
            if entry.is_dir {
                fs::create_dir_all(child).map_err(io)?
            } else {
                fs::create_dir_all(child.parent().ok_or("Missing directory")?).map_err(io)?;
                write_new(&child, &entry.bytes)?;
            }
        }
        write_new(&temp_meta, &bytes)?;
        if collect_3ds_save_tree(&stage).map_err(|e| e.message)?.1 != digest
            || fs::read(&temp_meta).map_err(io)? != bytes
        {
            return Err("Copy verification failed.".into());
        }
        absent(&dst)?;
        absent(&format!("{dst}.meta.json"))?;
        publish(&stage, &target, &temp_meta, &dest_meta)?;
        if collect_3ds_save_tree(&target).map_err(|e| e.message)?.1 != digest
            || fs::read(&dest_meta).map_err(io)? != bytes
        {
            return Err("Check the destination snapshot. The source was kept.".into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
        let _ = fs::remove_file(&temp_meta);
        return result;
    }
    if moving {
        // Retire into Aura’s archive convention. Never delete the only good copy.
        let archive = path(&format!("{src}_prev_{stamp}"))?;
        let archive_meta = path(&format!("{src}_prev_{stamp}.meta.json"))?;
        let source = path(&src)?;
        if collect_3ds_save_tree(&source).map_err(|e| e.message)?.1 != digest
            || fs::read(&meta).map_err(io)? != bytes
        {
            return Err("Copied, but the source changed. Original kept.".into());
        }
        fs::rename(&source, &archive)
            .map_err(|_| "Copied, but the original could not be archived.")?;
        if fs::rename(&meta, &archive_meta).is_err() {
            let _ = fs::rename(&archive, &source);
            return Err(
                "Copied, but the original manifest could not be archived. Review the source."
                    .into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::create_profile;
    #[test]
    fn failed_manifest_publish_rolls_back_directory() {
        let t = tempfile::tempdir().unwrap();
        let stage = t.path().join("stage");
        let target = t.path().join("target");
        let meta = t.path().join("target.meta.json");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("save"), b"progress").unwrap();
        assert!(publish(&stage, &target, &t.path().join("missing"), &meta).is_err());
        assert_eq!(fs::read(stage.join("save")).unwrap(), b"progress");
        assert!(!target.exists() && !meta.exists());
    }
    #[test]
    fn v2_snapshot_transfer_preserves_live_ownership_and_archives_move() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut uids = vec![];
        for name in ["Alice", "Bob"] {
            let p = create_profile(root, name, 2, "", "sakura", "prism-rays").unwrap();
            uids.push(
                p.items
                    .iter()
                    .find(|i| i.profile.display_name == name)
                    .unwrap()
                    .profile
                    .uid8
                    .clone(),
            );
        }
        let (a, b) = (&uids[0], &uids[1]);
        let id = "00040000001B5000";
        let record=serde_json::json!({"schemaVersion":2,"digestVersion":2,"titles":[{"titleIdHex":id,"ownerUid":"owner001","sha256":"a".repeat(64)}]}).to_string();
        fs::write(root.join(ACTIVE_SAVE_OWNER_REL), &record).unwrap();
        let slot = |u: &str| root.join(format!("_aura/p/{u}/3ds/{id}"));
        let src = slot("owner001");
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("progress"), b"data").unwrap();
        let hash = collect_3ds_save_tree(&src).unwrap().1;
        let meta = serde_json::json!({"schemaVersion":2,"titleIdHex":id,"fileCount":1,"dirCount":1,"totalBytes":4,"sha256":hash});
        fs::write(src.with_extension("meta.json"), meta.to_string()).unwrap();
        assert!(transfer(root, "owner001", a, id, true).is_err());
        fs::write(src.join("progress"), b"edit").unwrap();
        assert!(transfer(root, "owner001", a, id, false).is_err());
        fs::write(src.join("progress"), b"data").unwrap();
        let incomplete = slot(a).with_extension("part");
        fs::create_dir(&incomplete).unwrap();
        assert!(transfer(root, "owner001", a, id, false).is_err());
        assert!(incomplete.exists() && !slot(a).exists());
        fs::remove_dir(incomplete).unwrap();
        transfer(root, "owner001", a, id, false).unwrap();
        assert!(transfer(root, "owner001", a, id, false).is_err());
        assert!(transfer(root, a, "owner001", id, false).is_err());
        fs::write(root.join(PROFILE_SWAP_JOURNAL_REL), b"pending").unwrap();
        assert!(transfer(root, a, b, id, true).is_err());
        fs::remove_file(root.join(PROFILE_SWAP_JOURNAL_REL)).unwrap();
        transfer(root, a, b, id, true).unwrap();
        assert!(!slot(a).exists());
        assert!(
            slot(a)
                .parent()
                .unwrap()
                .read_dir()
                .unwrap()
                .flatten()
                .any(|e| e.path().is_dir() && e.file_name().to_string_lossy().contains("_prev_"))
        );
        assert_eq!(collect_3ds_save_tree(&slot(b)).unwrap().1, hash);
        assert!(src.exists());
        assert_eq!(
            fs::read_to_string(root.join(ACTIVE_SAVE_OWNER_REL)).unwrap(),
            record
        );
    }
}
