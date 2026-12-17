//! Copy a recovered 3DS tree into one player's offline snapshot slot.
//! The live save is encrypted. Only Aura can compare it against the original
//! quarantine tree and commit live ownership. Neither is modified here.
use super::{io, write_new};
use crate::executor::{
    available_space_for_path, check_space, resolve_confined_card_path, VolumeWriteGuard,
};
use aura_lens_core::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;
pub(crate) const JOURNAL: &str = "_aura/profiles/.lens-recovery.json";
const CHANGED: &str = "The card, player or save changed. Review the recovered save again.";
const INCOMPLETE: &str = "A snapshot or recovery file is incomplete. Keep all copies and check the card before continuing.";

#[derive(Deserialize)]
pub struct Confirmation {
    token: String,
    replace_previous: bool,
}

#[derive(Serialize, Debug)]
pub struct Review {
    token: String,
    player: String,
    source: SaveSnapshotManifest,
    previous: Option<SaveSnapshotManifest>,
    resuming: bool,
    backup: Option<String>,
}

// No arbitrary paths from the card. Only the numeric generation is used
// in derived staging, archive and backup names.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    generation: u64,
    directory: String,
    uid: String,
    source: SaveSnapshotManifest,
    previous: Option<SaveSnapshotManifest>,
    context: String,
}

struct Slots {
    target: PathBuf,
    staged: PathBuf,
    archive: PathBuf,
    journal: PathBuf,
    local: PathBuf,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path).map_err(io)?;
    if !m.is_file() || m.len() > MAX_ACTIVE_SAVE_OWNERS_BYTES {
        return Err(INCOMPLETE.into());
    }
    fs::read(path).map_err(io)
}

pub(crate) fn recovery_warning(
    root: &Path,
    inventory: &ProfilesInventory,
) -> Result<Option<String>> {
    let path = resolve_confined_card_path(root, JOURNAL)?;
    if !path.try_exists().map_err(io)? {
        return Ok(None);
    }
    let transaction: Transaction = serde_json::from_slice(&read(&path)?).map_err(|_| INCOMPLETE)?;
    let player = inventory
        .manifest
        .profiles
        .iter()
        .find(|p| p.uid8 == transaction.uid)
        .ok_or(INCOMPLETE)?;
    let save = inventory
        .quarantined_saves
        .iter()
        .find(|q| q.dir_name == transaction.directory)
        .ok_or(INCOMPLETE)?;
    Ok(Some(format!(
        "A snapshot assignment was interrupted. In Recovered saves, choose Assign snapshot for {} and select {} to resume on this Mac before using the card.",
        save.dir_name,player.display_name)))
}

fn meta(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".meta.json");
    PathBuf::from(name)
}

fn ensure_absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(INCOMPLETE.into()),
    }
}

fn describe(path: &Path, title: &str) -> Result<(SaveSnapshotManifest, Vec<SaveTreeEntry>)> {
    let (entries, sha256) = collect_3ds_save_tree(path).map_err(|e| e.message)?;
    let file_count = entries.iter().filter(|e| !e.is_dir).count() as u32;
    let total_bytes = entries.iter().map(|e| e.bytes.len() as u64).sum();
    if file_count == 0 || total_bytes == 0 {
        return Err("This save is empty. Check it in Aura on the 3DS.".into());
    }
    Ok((
        SaveSnapshotManifest {
            schema_version: 2,
            title_id_hex: title.to_string(),
            file_count,
            dir_count: entries.len() as u32 - file_count,
            total_bytes,
            sha256,
        },
        entries,
    ))
}

fn manifest(path: &Path) -> Result<SaveSnapshotManifest> {
    let m = serde_json::from_slice(&read(path)?).map_err(|_| INCOMPLETE)?;
    validate_save_snapshot_manifest(&m).map_err(|e| e.message)?;
    Ok(m)
}

fn verify(tree: &Path, doc: &Path, expected: &SaveSnapshotManifest) -> Result<()> {
    if manifest(doc)? != *expected || describe(tree, &expected.title_id_hex)?.0 != *expected {
        return Err("Save data and manifest do not match. All copies have been kept.".into());
    }
    Ok(())
}

fn save_copy(from: &Path, to: &Path, expected: &SaveSnapshotManifest) -> Result<()> {
    let (actual, entries) = describe(from, &expected.title_id_hex)?;
    if actual != *expected {
        return Err(CHANGED.into());
    }
    ensure_absent(&meta(to))?;
    fs::create_dir(to).map_err(io)?;
    for item in entries {
        let rel = item.rel_path.trim_start_matches('/');
        let child = resolve_confined_card_path(to, rel)?;
        if item.is_dir {
            fs::create_dir_all(child).map_err(io)?;
        } else {
            fs::create_dir_all(child.parent().ok_or(INCOMPLETE)?).map_err(io)?;
            write_new(&child, &item.bytes)?;
        }
    }
    write_new(
        &meta(to),
        &serde_json::to_vec_pretty(expected).map_err(|e| e.to_string())?,
    )?;
    verify(to, &meta(to), expected)
}

fn move_new(src: &Path, dst: &Path) -> Result<()> {
    ensure_absent(dst)?;
    fs::rename(src, dst).map_err(io)?;
    #[cfg(unix)]
    fs::File::open(dst.parent().ok_or(INCOMPLETE)?)
        .and_then(|f| f.sync_all())
        .map_err(io)?;
    Ok(())
}

fn ensure_space(path: &Path, bytes: u64) -> Result<()> {
    check_space(
        bytes,
        available_space_for_path(path).ok_or("Cannot read free space.")?,
    )
}

impl Slots {
    fn new(root: &Path, backups: &Path, t: &Transaction) -> Result<Self> {
        let base = format!("{PROFILES_ROOT_REL}/{}/3ds", t.uid);
        let title = &t.source.title_id_hex;
        let generation = t.generation;
        let path = |slot: &str| resolve_confined_card_path(root, &format!("{base}/{slot}"));
        Ok(Self {
            target: path(title)?,
            staged: path(&format!(".lens-{title}-{generation}"))?,
            archive: path(&format!("{title}_prev_{generation}"))?,
            journal: resolve_confined_card_path(root, JOURNAL)?,
            local: resolve_confined_card_path(backups, &format!("recovered-{generation}"))?,
        })
    }

    // Every rename has exactly one valid before/after location. A missing,
    // extra or edited generation stops recovery without deleting anything.
    fn remaining(&self, t: &Transaction) -> Result<Vec<(PathBuf, PathBuf)>> {
        let mut moves = vec![];
        let incoming = self.local.join("Recovered");
        verify(&incoming, &meta(&incoming), &t.source)?;
        let staged = self.staged.try_exists().map_err(io)?;
        let staged_meta = meta(&self.staged).try_exists().map_err(io)?;
        if staged && !staged_meta {
            return Err(INCOMPLETE.into());
        }
        if let Some(old) = &t.previous {
            if old == &t.source {
                return Err(INCOMPLETE.into());
            }
            let copy = self.local.join("Previous");
            verify(&copy, &meta(&copy), old)?;
            let archived = self.archive.try_exists().map_err(io)?;
            let archived_meta = meta(&self.archive).try_exists().map_err(io)?;
            if archived && !archived_meta || !archived && !staged {
                return Err(INCOMPLETE.into());
            }
            let old_dir = if archived {
                &self.archive
            } else {
                &self.target
            };
            let old_doc = if archived_meta {
                meta(&self.archive)
            } else {
                meta(&self.target)
            };
            verify(old_dir, &old_doc, old)?;
            if !archived_meta {
                moves.push((meta(&self.target), meta(&self.archive)));
            }
            if !archived {
                moves.push((self.target.clone(), self.archive.clone()));
            }
        } else {
            ensure_absent(&self.archive)?;
            ensure_absent(&meta(&self.archive))?;
        }
        let incoming_dir = if staged { &self.staged } else { &self.target };
        let incoming_doc = if staged_meta {
            meta(&self.staged)
        } else {
            meta(&self.target)
        };
        verify(incoming_dir, &incoming_doc, &t.source)?;
        if staged {
            if moves.is_empty() {
                ensure_absent(&self.target)?;
            }
            moves.push((self.staged.clone(), self.target.clone()));
        }
        if staged_meta {
            if !moves.iter().any(|(from, _)| from == &meta(&self.target)) {
                ensure_absent(&meta(&self.target))?;
            }
            moves.push((meta(&self.staged), meta(&self.target)));
        }
        Ok(moves)
    }
}

fn binding(players: &[u8], owners: &[u8]) -> String {
    sha256_hex(format!("{}{}", sha256_hex(players), sha256_hex(owners)).as_bytes())
}

pub fn assign(
    root: &Path,
    backups: &Path,
    directory: &str,
    uid: &str,
    confirm: Option<Confirmation>,
) -> Result<Review> {
    let _guard = VolumeWriteGuard::acquire(root)?;
    crate::volumes::check_reviewed_root(root)?;
    let card = aura_lens_core::inspect::root_token(root).map_err(|e| e.message)?;
    if aura_lens_core::inspect::detect_card_target(root) != DeviceTarget::Nintendo3ds {
        return Err("Select the 3DS console SD card.".into());
    }
    let (title, stamp) =
        parse_quarantine_save_dir_name(directory).ok_or("Select a recovered 3DS save.")?;
    if title.len() != 16
        || !title.starts_with("00040000")
        || stamp.len() > 48
        || !stamp.bytes().all(|c| c.is_ascii_digit() || c == b'_')
        || !stamp.bytes().any(|c| c.is_ascii_digit())
        || !is_strict_uid8_token(uid)
    {
        return Err("Invalid title, recovery folder or player.".into());
    }
    let path = |rel: &str| resolve_confined_card_path(root, rel);
    let q_rel = format!("{PROFILE_QUARANTINE_REL}/{directory}");
    let source = path(&q_rel)?;
    ensure_absent(&source.join("profile.json"))?;
    for j in [
        PROFILE_SWAP_JOURNAL_REL,
        PROFILE_DELETE_JOURNAL_REL,
        "_aura/profiles/.restore_journal.json",
    ] {
        ensure_absent(&path(j)?)?;
    }
    for rel in [
        PROFILE_SWAP_JOURNAL_REL,
        PROFILE_DELETE_JOURNAL_REL,
        "_aura/profiles/.restore_journal.json",
        PROFILES_MANIFEST_REL,
        ACTIVE_SAVE_OWNER_REL,
        PENDING_QUARANTINE_RECONCILE_REL,
    ] {
        for suffix in [".bak", ".part"] {
            ensure_absent(&path(&format!("{rel}{suffix}"))?)?;
        }
    }
    let raw = read(&path(PROFILES_MANIFEST_REL)?)?;
    let players = parse_profiles_manifest(std::str::from_utf8(&raw).map_err(|_| INCOMPLETE)?)
        .map_err(|e| e.message)?;
    let player = players
        .profiles
        .iter()
        .find(|p| p.uid8 == uid)
        .ok_or("Choose a player on this card.")?;
    let owner = path(ACTIVE_SAVE_OWNER_REL)?;
    let owner_bytes = if owner.try_exists().map_err(io)? {
        let data = read(&owner)?;
        parse_active_save_owner_manifest(std::str::from_utf8(&data).map_err(|_| INCOMPLETE)?)
            .map_err(|e| e.message)?;
        data
    } else {
        vec![]
    };
    let slot = format!("{PROFILES_ROOT_REL}/{uid}/3ds/{title}");
    for suffix in [
        ".bak",
        ".part",
        ".incoming",
        ".meta.json.bak",
        ".bak.meta.json",
        ".meta.json.part",
        ".incoming.meta.json",
    ] {
        ensure_absent(&path(&format!("{slot}{suffix}"))?)?;
    }
    ensure_absent(&path(&format!(
        "{PROFILES_ROOT_REL}/{uid}/3ds/{}",
        &title[8..]
    ))?)?;
    let context = binding(&raw, &owner_bytes);
    let (current, _) = describe(&source, &title)?;
    let journal = path(JOURNAL)?;
    let resume = journal.try_exists().map_err(io)?;
    let t = if resume {
        let t: Transaction = serde_json::from_slice(&read(&journal)?).map_err(|_| INCOMPLETE)?;
        if t.directory != directory || t.uid != uid {
            return Err("Finish the interrupted assignment shown in Profiles first.".into());
        }
        if t.source != current || t.context != context {
            return Err(CHANGED.into());
        }
        t
    } else {
        let dest = path(&slot)?;
        let previous = if dest.try_exists().map_err(io)? {
            let old = manifest(&meta(&dest))?;
            if old.title_id_hex != title {
                return Err(INCOMPLETE.into());
            }
            verify(&dest, &meta(&dest), &old)?;
            Some(old)
        } else {
            ensure_absent(&meta(&dest))?;
            None
        };
        Transaction {
            generation: 0,
            directory: directory.into(),
            uid: uid.into(),
            source: current,
            previous,
            context,
        }
    };
    let phase = if resume {
        Slots::new(root, backups, &t)?.remaining(&t)?.len()
    } else {
        0
    };
    let token = sha256_hex(&serde_json::to_vec(&(&card, &t, phase)).map_err(|e| e.to_string())?);
    let mut review = Review {
        token,
        player: player.display_name.clone(),
        source: t.source.clone(),
        previous: t.previous.clone(),
        resuming: resume,
        backup: None,
    };
    let Some(approval) = confirm else {
        return Ok(review);
    };
    if approval.token != review.token {
        return Err(CHANGED.into());
    }
    if t.previous.as_ref() == Some(&t.source) {
        return Ok(review);
    }
    if t.previous.is_some() && !approval.replace_previous {
        return Err("Confirm archiving the previous snapshot before replacing it.".into());
    }
    let mut t = t;
    if !resume {
        t.generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
            .try_into()
            .map_err(|_| INCOMPLETE)?;
    }
    let slots = Slots::new(root, backups, &t)?;
    let recheck = || -> Result<()> {
        if card != aura_lens_core::inspect::root_token(root).map_err(|e| e.message)? {
            return Err(CHANGED.into());
        }
        if path(&slot)? != slots.target
            || path(JOURNAL)? != slots.journal
            || path(&q_rel)? != source
        {
            return Err(CHANGED.into());
        }
        let owners = if path(ACTIVE_SAVE_OWNER_REL)?.try_exists().map_err(io)? {
            read(&owner)?
        } else {
            vec![]
        };
        if binding(&read(&path(PROFILES_MANIFEST_REL)?)?, &owners) != t.context {
            return Err(CHANGED.into());
        }
        Ok(())
    };
    if !resume {
        if slots.local.starts_with(fs::canonicalize(root).map_err(io)?) {
            return Err("Choose a backup location outside this card.".into());
        }
        ensure_space(
            backups,
            t.source.total_bytes + t.previous.as_ref().map_or(0, |p| p.total_bytes),
        )?;
        ensure_space(root, t.source.total_bytes)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&slots.local).map_err(io)?;
        save_copy(&source, &slots.local.join("Recovered"), &t.source)?;
        if let Some(old) = &t.previous {
            save_copy(&slots.target, &slots.local.join("Previous"), old)?;
        }
        recheck()?;
        fs::create_dir_all(slots.target.parent().ok_or(INCOMPLETE)?).map_err(io)?;
        save_copy(&source, &slots.staged, &t.source)?;
        if describe(&source, &title)?.0 != t.source {
            return Err(CHANGED.into());
        }
        slots.remaining(&t)?;
        let temp = path(&format!("{JOURNAL}.{}", t.generation))?;
        write_new(&temp, &serde_json::to_vec(&t).map_err(|e| e.to_string())?)?;
        recheck()?;
        move_new(&temp, &slots.journal)?;
    }
    for (from, to) in slots.remaining(&t)? {
        recheck()?;
        move_new(&from, &to)
            .map_err(|e| format!("Keep both backups and review this save again to resume. {e}"))?;
    }
    recheck()?;
    if !slots.remaining(&t)?.is_empty() {
        return Err(INCOMPLETE.into());
    }
    fs::remove_file(slots.journal).map_err(io)?;
    review.backup = Some(slots.local.display().to_string());
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    const TITLE: &str = "00040000001B5000";
    const Q: &str = "00040000001B5000_20261222_152020";
    const UID: &str = "owner001";
    fn setup() -> (TempDir, TempDir, PathBuf, PathBuf) {
        let card = TempDir::new().unwrap();
        let backups = TempDir::new().unwrap();
        let root = card.path();
        fs::create_dir(root.join("Nintendo 3DS")).unwrap();
        crate::profiles::create_profile(root, "Eva", 0, "", "", "").unwrap();
        let q = root.join(PROFILE_QUARANTINE_REL).join(Q);
        fs::create_dir_all(q.join("blank")).unwrap();
        fs::write(q.join("progress"), b"recovered").unwrap();
        let target = root
            .join(PROFILES_ROOT_REL)
            .join(UID)
            .join("3ds")
            .join(TITLE);
        (card, backups, q, target)
    }
    fn approval(r: Review, replace_previous: bool) -> Option<Confirmation> {
        Some(Confirmation {
            token: r.token,
            replace_previous,
        })
    }
    #[test]
    fn assigns_snapshot_with_verified_backup_and_separate_live_ownership() {
        let (card, backups, q, target) = setup();
        let owners = card.path().join(ACTIVE_SAVE_OWNER_REL);
        let raw=serde_json::json!({"schemaVersion":2,"digestVersion":2,"titles":[{"titleIdHex":TITLE,"ownerUid":UID,"sha256":"a".repeat(64)}]}).to_string();
        fs::write(&owners, &raw).unwrap();
        let run = |c| assign(card.path(), backups.path(), Q, UID, c);
        let first = run(None).unwrap();
        assert!(!target.exists());
        fs::write(q.join("progress"), b"changed").unwrap();
        assert!(run(approval(first, false)).is_err());
        assert!(!target.exists());
        let installed = run(approval(run(None).unwrap(), false)).unwrap();
        assert_eq!(fs::read(target.join("progress")).unwrap(), b"changed");
        assert!(target.join("blank").is_dir());
        let path = PathBuf::from(installed.backup.unwrap()).join("Recovered");
        verify(&path, &meta(&path), &installed.source).unwrap();
        fs::write(q.join("progress"), b"final").unwrap();
        assert!(run(approval(run(None).unwrap(), false)).is_err());
        assert_eq!(fs::read(target.join("progress")).unwrap(), b"changed");
        let done = run(approval(run(None).unwrap(), true)).unwrap();
        let previous = PathBuf::from(done.backup.unwrap()).join("Previous");
        assert_eq!(fs::read(previous.join("progress")).unwrap(), b"changed");
        assert_eq!(fs::read(target.join("progress")).unwrap(), b"final");
        assert_eq!(fs::read(q.join("progress")).unwrap(), b"final");
        assert_eq!(fs::read_to_string(owners).unwrap(), raw);
        assert!(run(None).unwrap().previous.as_ref() == Some(&done.source));
        assert!(!card.path().join(JOURNAL).exists());
    }
    #[test]
    fn resumes_after_every_publish_boundary_without_removing_quarantine() {
        for phase in 0..=4 {
            let (card, backups, q, target) = setup();
            let root = card.path();
            let run = |c| assign(root, backups.path(), Q, UID, c);
            run(approval(run(None).unwrap(), false)).unwrap();
            fs::write(q.join("progress"), b"new").unwrap();
            let review = run(None).unwrap();
            let t = Transaction {
                directory: Q.into(),
                uid: UID.into(),
                generation: 1,
                source: review.source,
                previous: review.previous,
                context: binding(&read(&root.join(PROFILES_MANIFEST_REL)).unwrap(), &[]),
            };
            let slots = Slots::new(root, backups.path(), &t).unwrap();
            fs::create_dir(&slots.local).unwrap();
            save_copy(&q, &slots.local.join("Recovered"), &t.source).unwrap();
            save_copy(
                &target,
                &slots.local.join("Previous"),
                t.previous.as_ref().unwrap(),
            )
            .unwrap();
            save_copy(&q, &slots.staged, &t.source).unwrap();
            write_new(&slots.journal, &serde_json::to_vec(&t).unwrap()).unwrap();
            let steps = slots.remaining(&t).unwrap();
            assert_eq!(steps.len(), 4);
            for (from, to) in steps.into_iter().take(phase) {
                move_new(&from, &to).unwrap();
            }
            let inventory = crate::profiles::inspect_profiles_inventory(root).unwrap();
            assert!(inventory
                .warnings
                .iter()
                .any(|w| w.contains(Q) && w.contains("resume")));
            let again = run(None).unwrap();
            assert!(again.resuming);
            assert!(crate::profiles::create_profile(root, "Test", 0, "", "", "").is_err());
            if phase == 1 {
                fs::write(slots.local.join("Previous/progress"), b"altered").unwrap();
                assert!(run(None).is_err());
                assert!(slots.journal.exists());
                fs::write(slots.local.join("Previous/progress"), b"recovered").unwrap();
            }
            run(approval(again, true)).unwrap();
            assert!(!slots.journal.exists());
            verify(&target, &meta(&target), &t.source).unwrap();
            verify(
                &slots.archive,
                &meta(&slots.archive),
                t.previous.as_ref().unwrap(),
            )
            .unwrap();
            assert_eq!(fs::read(q.join("progress")).unwrap(), b"new");
        }
    }

    #[test]
    fn refuses_unsafe_or_unverified_data() {
        let (card, backups, q, target) = setup();
        let run = || assign(card.path(), backups.path(), Q, UID, None);
        assert!(assign(card.path(), backups.path(), "../x", UID, None).is_err());
        assert!(assign(card.path(), backups.path(), Q, "missing", None).is_err());
        fs::write(card.path().join(PROFILE_SWAP_JOURNAL_REL), b"pending").unwrap();
        assert!(run().is_err());
        fs::remove_file(card.path().join(PROFILE_SWAP_JOURNAL_REL)).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(run().is_err());
        fs::remove_dir(&target).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(backups.path(), q.join("linked")).unwrap();
            assert!(run().is_err());
            fs::remove_file(q.join("linked")).unwrap();
        }
        fs::remove_file(q.join("progress")).unwrap();
        assert!(run().is_err());
    }
}
