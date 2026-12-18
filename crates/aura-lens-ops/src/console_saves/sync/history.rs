//! Per-device, per-player DS history on this Mac. The UI never chooses a
//! destination path or supplies save bytes. Restore requires a fresh preview.
use super::*;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::SystemTime;

const INVALID: &str = "This save version is missing or damaged. No save was restored.";
const CHANGED: &str = "The card, player or save has changed. Open history again.";
const STORE: &str = "save-history-v1";

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Action {
    List,
    Create,
    Preview,
    Restore,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    action: Action,
    uid: String,
    rom: String,
    version: Option<String>,
    token: Option<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Origin {
    Manual,
    Sync,
    Restore,
}

#[derive(Serialize)]
struct Version {
    id: String,
    time: u64,
    origin: Origin,
    size: u64,
    digest: String,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Serialize)]
pub struct Review {
    path: String,
    code: String,
    size: usize,
    modified: Option<u64>,
    digest: Option<String>,
    versions: Vec<Version>,
    token: String,
}

pub(super) fn now_ms() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64)
}

/// Display only. The secure link does not report file modification times.
pub(super) fn modified(device: &Device, file: &SaveFile) -> Option<u64> {
    let Device::Local(root) = device else {
        return None;
    };
    file.bytes.as_ref()?;
    let path = crate::executor::resolve_confined_card_path(root, &file.path).ok()?;
    let time = fs::symlink_metadata(path).ok()?.modified().ok()?;
    Some(
        time.duration_since(SystemTime::UNIX_EPOCH)
            .ok()?
            .as_millis() as u64,
    )
}

pub(super) fn console_scope(id: &str) -> String {
    format!("console:{id}")
}
pub(super) fn lite_scope(root: &str) -> String {
    // Folder fixtures and cards without a UUID only match this mount.
    format!(
        "lite:{}",
        tracking::volume_id(root).as_deref().unwrap_or(root)
    )
}

pub(super) fn binding(
    scope: &str,
    player: &UserProfile,
    revision: &str,
    file: &SaveFile,
) -> Result<String> {
    Ok(sha256_hex(&json(&(
        scope,
        &player.uid8,
        player.is_owner,
        revision,
        &file.rom,
        &file.path,
    ))?))
}

fn dir(journal: &Path, bucket: &str) -> Result<PathBuf> {
    let mut path = journal.to_owned();
    for component in [STORE, bucket] {
        path.push(component);
        match fs::create_dir(&path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(format!("Couldn’t open save history on this Mac. {e}")),
        }
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            return Err("Check the save history folder on this Mac.".into());
        }
    }
    Ok(path)
}

impl Version {
    fn new(
        base: &Path,
        bucket: &str,
        time: u64,
        origin: Origin,
        size: u64,
        digest: String,
    ) -> Result<Self> {
        if !(1..=SAVE).contains(&size) || !is_strict_hex64(&digest) {
            return Err(INVALID.into());
        }
        let tag = match origin {
            Origin::Manual => "manual",
            Origin::Sync => "sync",
            Origin::Restore => "restore",
        };
        let label = format!("{time}_{tag}_{size}_{digest}");
        let id = sha256_hex(&json(&(bucket, &label))?);
        Ok(Self {
            path: base.join(format!("{label}_{id}.sav")),
            id,
            time,
            origin,
            size,
            digest,
        })
    }

    fn from_path(base: &Path, bucket: &str, path: &Path) -> Option<Self> {
        let mut parts = path.file_name()?.to_str()?.split('_');
        let time = parts.next()?.parse().ok()?;
        let origin = match parts.next()? {
            "manual" => Origin::Manual,
            "sync" => Origin::Sync,
            "restore" => Origin::Restore,
            _ => return None,
        };
        let size = parts.next()?.parse().ok()?;
        let v = Self::new(base, bucket, time, origin, size, parts.next()?.into()).ok()?;
        (v.path == path).then_some(v)
    }

    fn read(&self) -> Result<Vec<u8>> {
        if !fs::symlink_metadata(&self.path).is_ok_and(|m| m.is_file() && m.len() == self.size) {
            return Err(INVALID.into());
        }
        let mut bytes = Vec::new();
        fs::File::open(&self.path)
            .and_then(|f| f.take(self.size + 1).read_to_end(&mut bytes))
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 != self.size || sha256_hex(&bytes) != self.digest {
            return Err(INVALID.into());
        }
        Ok(bytes)
    }
}

pub(super) fn archive(journal: &Path, bucket: &str, origin: Origin, bytes: &[u8]) -> Result<()> {
    let base = dir(journal, bucket)?;
    let v = Version::new(
        &base,
        bucket,
        now_ms()?,
        origin,
        bytes.len() as u64,
        sha256_hex(bytes),
    )?;
    let mut temp = tempfile::NamedTempFile::new_in(&base).map_err(|e| e.to_string())?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| format!("Couldn’t save a version on this Mac. {e}"))?;
    temp.persist_noclobber(&v.path)
        .map_err(|e| format!("Couldn’t store a new save version. {e}"))?;
    v.read()?;
    Ok(())
}

pub fn run(root: &Path, journal: &Path, request: Request) -> Result<Review> {
    use crate::volumes::{check_reviewed_root, review_root};
    let Request {
        action,
        uid,
        rom,
        version,
        token,
    } = request;
    if action == Action::List {
        review_root(root)?;
    }
    let _guard = VolumeWriteGuard::acquire(root)?;
    crate::volumes::require_review(root, false)?;
    let mount = inspect::root_token(root).map_err(|e| e.message)?;
    let mut side = Side::open(local(root.to_str().ok_or(CHANGED)?)?)?;
    let player = side.profile(&uid)?;
    let scope = if side.d.exists("Nintendo 3DS")? {
        console_scope(&side.d.console_id()?)
    } else {
        lite_scope(&mount)
    };
    let games = roms(&mut side.d)?;
    let (key, paths) = games
        .iter()
        .find(|(_, paths)| paths.contains(&rom))
        .ok_or("Couldn’t verify this DS game. Check its location and game header.")?;
    let code = &key[..4];
    if paths.len() != 1 || games.keys().filter(|s| s.starts_with(code)).count() != 1 {
        return Err(
            "Multiple copies or revisions share this code. Keep one copy before restoring.".into(),
        );
    }
    let mut file = save(&mut side.d, &player, code, &rom)?;
    if file.legacy {
        return Err(
            "An older or alternate save was detected. Resolve it in Aura before using history."
                .into(),
        );
    }
    let bucket = binding(&scope, &player, key, &file)?;
    let base = dir(journal, &bucket)?;
    let stamp = |file: &SaveFile, version: Option<&str>| -> Result<String> {
        Ok(sha256_hex(&json(&(
            &mount,
            &bucket,
            fingerprint(&side.raw),
            fingerprint(&file.bytes),
            &file.meta,
            version,
        ))?))
    };
    let read_versions = || -> Result<Vec<Version>> {
        let mut versions = Vec::new();
        for entry in fs::read_dir(&base).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if let Some(v) = Version::from_path(&base, &bucket, &path) {
                versions.push(v);
            }
        }
        Ok(versions)
    };
    let mut versions = read_versions()?;
    let mut selected = None;
    match action {
        Action::List => (),
        Action::Create => {
            if token.as_deref() != Some(&stamp(&file, None)?) {
                return Err(CHANGED.into());
            }
            let current = file
                .bytes
                .as_deref()
                .ok_or("There’s no save to back up yet.")?;
            check_reviewed_root(root)?;
            archive(journal, &bucket, Origin::Manual, current)?;
        }
        Action::Preview | Action::Restore => {
            let v = versions
                .iter()
                .find(|v| Some(&v.id) == version.as_ref())
                .ok_or(INVALID)?;
            let previous = v.read()?;
            if let Some(live) = file.bytes.as_deref() {
                if live == previous {
                    return Err("This version already matches the save on the card.".into());
                }
                if live.len() != previous.len() {
                    return Err(
                        "These saves are different sizes. Restore stopped to protect this game."
                            .into(),
                    );
                }
            }
            if action == Action::Preview {
                if token.as_deref() != Some(&stamp(&file, None)?) {
                    return Err(CHANGED.into());
                }
                selected = Some(v.id.clone());
            } else {
                if token.as_deref() != Some(&stamp(&file, Some(&v.id))?) {
                    return Err(CHANGED.into());
                }
                let mut changes = Vec::new();
                add_save(0, &file, &previous, &mut changes)?;
                let backups = backup_dir(journal)?;
                for ch in changes {
                    check_reviewed_root(root)?;
                    if side.d.get(PROFILES_MANIFEST_REL, SMALL)? != side.raw
                        || sha256_hex(&side.d.header(&rom)?) != key[5..]
                    {
                        return Err(CHANGED.into());
                    }
                    side.d.replace_recorded(
                        &ch.path,
                        ch.old.as_deref(),
                        &ch.data,
                        &backups,
                        |old| {
                            archive(journal, &bucket, Origin::Restore, old)?;
                            check_reviewed_root(root)
                        },
                    )?;
                }
                file = save(&mut side.d, &player, code, &rom)?;
                if file.bytes.as_ref() != Some(&previous) {
                    return Err("Couldn’t confirm the restored save. Check the card and the previous version on this Mac.".into());
                }
            }
        }
    }
    check_reviewed_root(root)?;
    if matches!(action, Action::Create | Action::Restore) {
        versions = read_versions()?;
    }
    versions.sort_by_key(|v| std::cmp::Reverse(v.time));
    Ok(Review {
        token: stamp(&file, selected.as_deref())?,
        modified: modified(&side.d, &file),
        path: file.path,
        code: code.into(),
        size: file.bytes.as_ref().map_or(0, Vec::len),
        digest: fingerprint(&file.bytes),
        versions,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{connection, select};
    use super::*;
    const ROM: &str = "roms/nds/First.nds";
    const LIVE: &str = "roms/nds/First.sav";
    struct Fixture {
        temp: tempfile::TempDir,
        c: Connection,
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let c = connection(temp.path());
            let root = PathBuf::from(&c.lite);
            Self { temp, c, root }
        }
        fn request(
            &self,
            action: Action,
            token: Option<&str>,
            version: Option<&str>,
        ) -> Result<Review> {
            run(
                &self.root,
                self.temp.path(),
                Request {
                    action,
                    uid: "owner001".into(),
                    rom: ROM.into(),
                    token: token.map(String::from),
                    version: version.map(String::from),
                },
            )
        }
        fn list(&self) -> Review {
            self.request(Action::List, None, None).unwrap()
        }
        fn snapshot(&self) -> Version {
            let token = self.list().token;
            let mut view = self.request(Action::Create, Some(&token), None).unwrap();
            view.versions.remove(0)
        }
        fn live(&self) -> PathBuf {
            self.root.join(LIVE)
        }
        fn preview(&self, v: &Version) -> String {
            self.request(Action::Preview, Some(&self.list().token), Some(&v.id))
                .unwrap()
                .token
        }
        fn restore(&self, v: &Version, token: &str) -> Result<Review> {
            self.request(Action::Restore, Some(token), Some(&v.id))
        }
    }

    #[test]
    fn restore_needs_preview_and_keeps_a_verified_undo_version() {
        let f = Fixture::new();
        let v = f.snapshot();
        assert_eq!(v.read().unwrap(), b"lite");
        fs::write(f.live(), b"game").unwrap();
        assert!(f.restore(&v, &f.list().token).is_err());
        let token = f.preview(&v);
        assert_eq!(fs::read(f.live()).unwrap(), b"game");
        let view = f.restore(&v, &token).unwrap();
        assert_eq!(fs::read(f.live()).unwrap(), b"lite");
        assert_eq!(view.versions.len(), 2);
        let undo = view
            .versions
            .iter()
            .find(|row| matches!(row.origin, Origin::Restore))
            .unwrap();
        assert_eq!(undo.read().unwrap(), b"game");
        f.restore(undo, &f.preview(undo)).unwrap();
        assert_eq!(fs::read(f.live()).unwrap(), b"game");
        assert_eq!(
            fs::read(f.root.join("roms/nds/Second.sav")).unwrap(),
            b"lite"
        );
    }

    #[test]
    fn changed_live_or_tampered_snapshot_blocks_restore() {
        let f = Fixture::new();
        let v = f.snapshot();
        fs::write(f.live(), b"aaaa").unwrap();
        let token = f.preview(&v);
        fs::write(f.live(), b"bbbb").unwrap();
        assert!(f.restore(&v, &token).is_err());
        let token = f.preview(&v);
        fs::write(&v.path, b"fake").unwrap();
        assert!(f.restore(&v, &token).is_err());
        assert_eq!(fs::read(f.live()).unwrap(), b"bbbb");
        assert_eq!(f.list().versions.len(), 1);
    }

    #[test]
    fn missing_save_is_recoverable_but_ambiguous_evidence_is_protected() {
        let f = Fixture::new();
        let v = f.snapshot();
        fs::remove_file(f.live()).unwrap();
        let token = f.preview(&v);
        let evidence = f.root.join(format!("{LIVE}.lens-part"));
        fs::write(&evidence, b"part").unwrap();
        assert!(f.restore(&v, &token).is_err());
        assert!(!f.live().exists());
        assert_eq!(fs::read(&evidence).unwrap(), b"part");
        fs::remove_file(evidence).unwrap();
        f.restore(&v, &token).unwrap();
        assert_eq!(fs::read(f.live()).unwrap(), b"lite");
        fs::write(f.live(), b"smaller").unwrap();
        assert!(f
            .request(Action::Preview, Some(&f.list().token), Some(&v.id))
            .is_err());
    }

    #[test]
    fn different_rom_or_player_cannot_inherit_history() {
        let f = Fixture::new();
        f.snapshot();
        let request = Request {
            action: Action::List,
            rom: ROM.into(),
            uid: "guest001".into(),
            version: None,
            token: None,
        };
        assert!(run(&f.root, f.temp.path(), request).is_err());
        let mut bytes = fs::read(f.root.join(ROM)).unwrap();
        bytes[16] = 1;
        fs::write(f.root.join(ROM), bytes).unwrap();
        assert!(f.list().versions.is_empty());
    }

    #[test]
    fn sync_archives_only_the_overwritten_copy() {
        let f = Fixture::new();
        let view = super::super::run(f.c.clone(), Some(select()), None, f.temp.path()).unwrap();
        assert!(f.list().versions.is_empty());
        let game = view.games.iter().find(|g| g.code == "AMCE").unwrap();
        assert_eq!(game.aura_hash, Some(sha256_hex(b"aura")));
        assert_eq!(game.lite_hash, Some(sha256_hex(b"lite")));
        let approval = Approval {
            token: view.token,
            choices: BTreeMap::from([("AMCE".into(), "aura".into())]),
            tracked: None,
        };
        super::super::run(f.c.clone(), Some(select()), Some(approval), f.temp.path()).unwrap();
        let view = f.list();
        assert_eq!(view.versions.len(), 1);
        let v = &view.versions[0];
        assert!(matches!(v.origin, Origin::Sync));
        assert_eq!(v.read().unwrap(), b"lite");
        assert_eq!(fs::read(f.live()).unwrap(), b"aura");
        f.restore(v, &f.preview(v)).unwrap();
        assert_eq!(fs::read(f.live()).unwrap(), b"lite");
    }

    #[test]
    fn guest_recovery_recreates_identity_without_touching_owner() {
        let f = Fixture::new();
        let selection = Selection {
            identity: "aura".into(),
            lite: String::new(),
            ..select()
        };
        let view =
            super::super::run(f.c.clone(), Some(selection.clone()), None, f.temp.path()).unwrap();
        let uid = view.players[1].uid.clone();
        let approval = Approval {
            token: view.token,
            choices: BTreeMap::from([("AMCE".into(), "aura".into())]),
            tracked: None,
        };
        super::super::run(f.c.clone(), Some(selection), Some(approval), f.temp.path()).unwrap();
        let guest = |action, token, version| {
            run(
                &f.root,
                f.temp.path(),
                Request {
                    action,
                    rom: ROM.into(),
                    uid: uid.clone(),
                    token,
                    version,
                },
            )
            .unwrap()
        };
        let token = guest(Action::List, None, None).token;
        let view = guest(Action::Create, Some(token), None);
        assert!(f.list().versions.is_empty());
        let meta = f.root.join(format!("{}.meta", view.path));
        let path = f.root.join(&view.path);
        let identity = fs::read(&meta).unwrap();
        let id = view.versions[0].id.clone();
        fs::remove_file(&meta).unwrap();
        fs::remove_file(&path).unwrap();
        let empty = guest(Action::List, None, None);
        let review = guest(Action::Preview, Some(empty.token), Some(id.clone()));
        guest(Action::Restore, Some(review.token), Some(id));
        assert_eq!(fs::read(meta).unwrap(), identity);
        assert_eq!(fs::read(path).unwrap(), b"aura");
        assert_eq!(fs::read(f.live()).unwrap(), b"lite");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_version_is_rejected_even_with_matching_bytes() {
        let f = Fixture::new();
        let v = f.snapshot();
        fs::write(f.live(), b"game").unwrap();
        let token = f.preview(&v);
        let other = f.temp.path().join("other");
        fs::rename(&v.path, &other).unwrap();
        std::os::unix::fs::symlink(&other, &v.path).unwrap();
        assert!(f.restore(&v, &token).is_err());
        assert_eq!(fs::read(f.live()).unwrap(), b"game");
    }

    #[test]
    fn backup_failure_and_late_external_writes_never_discard_live_data() {
        let f = Fixture::new();
        let mut d = local(&f.c.lite).unwrap();
        let digest = sha256_hex(b"lite");
        let dir = backup_dir(f.temp.path()).unwrap();
        assert!(d
            .replace_recorded(LIVE, Some(&digest), b"game", &dir, |_| Err(
                "Disk full".into()
            ))
            .is_err());
        assert_eq!(fs::read(f.live()).unwrap(), b"lite");
        let dir = backup_dir(f.temp.path()).unwrap();
        assert!(d
            .replace_recorded(LIVE, Some(&digest), b"game", &dir, |_| {
                fs::write(f.live(), b"late").unwrap();
                Ok(())
            })
            .is_err());
        assert_eq!(fs::read(f.live()).unwrap(), b"late");
        assert!(!f.root.join(format!("{LIVE}.lens-part")).exists());
    }
}
