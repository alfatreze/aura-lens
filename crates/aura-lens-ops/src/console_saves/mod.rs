//! Read-only 3DS and DS saves. A save is never evidence of a particular player's ownership.
pub(crate) mod linked;
pub(crate) mod secure;
pub mod sync;
use crate::executor::resolve_confined_card_path;
use aura_lens_core::{
    is_incomplete_snapshot_dir_name, is_os_metadata_junk, profiles::is_strict_uid8_token,
    sha256_hex,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

type Result<T> = std::result::Result<T, String>;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_BATCH: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) dir: bool,
    pub(crate) size: u64,
}
trait Store {
    fn list(&mut self, path: &str) -> Result<Vec<Entry>>;
    fn read(&mut self, path: &str, max: u64) -> Result<Vec<u8>>;
}
// This client exposes authenticated reads only. Never fall back to FTPD.
impl Store for secure::Channel {
    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        secure::Channel::list(self, path)
    }
    fn read(&mut self, path: &str, max: u64) -> Result<Vec<u8>> {
        secure::Channel::read(self, path, max)
    }
}
struct Card(PathBuf);
fn safe(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn ds_file(s: &str) -> bool {
    s.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "sav" | "sav1" | "sav2" | "sav3" | "dsv"
        )
    })
}
fn normal(name: &str) -> bool {
    safe(name) && !is_incomplete_snapshot_dir_name(name)
}
fn slot_game(name: &str) -> bool {
    name.split_at_checked(4).is_some_and(|(code, hash)| {
        code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && hash.strip_prefix('_').is_some_and(|v| hex(v, 8))
    })
}
fn slot_name(name: &str) -> bool {
    matches!(name, "slot0" | "slot1" | "slot2" | "slot3")
}
fn loose_game(parts: &[&str]) -> bool {
    let relative = match parts {
        [file] => return ds_file(file),
        [root, rest @ ..]
            if matches!(
                root.to_ascii_lowercase().as_str(),
                "rom" | "roms" | "games" | "nds" | "saves"
            ) =>
        {
            rest
        }
        ["_aura", "p", uid, "nds", rest @ ..] if is_strict_uid8_token(uid) => rest,
        _ => return false,
    };
    relative.len() <= 5 && relative.last().is_some_and(|file| ds_file(file))
}
// Mounted cards can use custom DS folders. Over the network only request
// locations actually enumerated by the paired console's backup reader.
fn validate_wireless(path: &str) -> Result<()> {
    let parts: Vec<_> = path.split('/').collect();
    match classify(path)? {
        "ds" if !loose_game(&parts) => Err("Choose a DS save listed by Aura.".into()),
        "slot" if !slot_game(parts[3]) || !slot_name(parts[4]) => {
            Err("Choose an Aura save slot.".into())
        }
        _ => Ok(()),
    }
}
fn classify(path: &str) -> Result<&'static str> {
    let parts: Vec<_> = path.split('/').collect();
    if path.len() > 1024 || !parts.iter().all(|p| normal(p)) {
        return Err("Invalid save path.".into());
    }
    match parts.as_slice() {
        [
            "Nintendo 3DS",
            a,
            b,
            "title",
            "00040000",
            low,
            "data",
            "00000001.sav",
        ] if hex(a, 32) && hex(b, 32) && hex(low, 8) => Ok("encrypted"),
        ["_aura", "p", uid, "3ds", id]
            if is_strict_uid8_token(uid) && (hex(id, 8) || hex(id, 16)) =>
        {
            Ok("profile")
        }
        ["3ds", "Checkpoint", "saves", _, _] => Ok("checkpoint"),
        ["_aura", "saves", uid, _, slot]
            if is_strict_uid8_token(uid) && slot.starts_with("slot") =>
        {
            Ok("slot")
        }
        ["Nintendo 3DS", ..] | ["3ds", "Checkpoint", ..] | ["_aura", "saves", ..] => {
            Err("Choose the complete save.".into())
        }
        _ if ds_file(path) => Ok("ds"),
        _ => Err("Unrecognized save type.".into()),
    }
}
impl Store for Card {
    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        let dir = if path.is_empty() {
            self.0.clone()
        } else {
            resolve_confined_card_path(&self.0, path)?
        };
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_empty() => {
                return Ok(vec![]);
            }
            Err(e) => return Err(e.to_string()),
        };
        let mut out = vec![];
        for e in entries {
            let e = e.map_err(|e| e.to_string())?;
            let ty = e.file_type().map_err(|e| e.to_string())?;
            if !ty.is_dir() && !ty.is_file() {
                return Err(format!("Unsupported link or special file under {path}"));
            }
            let name = e
                .file_name()
                .into_string()
                .map_err(|_| "Invalid filename.")?;
            out.push(Entry {
                name,
                dir: ty.is_dir(),
                size: if ty.is_dir() {
                    0
                } else {
                    e.metadata().map_err(|e| e.to_string())?.len()
                },
            });
        }
        Ok(out)
    }
    fn read(&mut self, path: &str, max: u64) -> Result<Vec<u8>> {
        let file =
            File::open(resolve_confined_card_path(&self.0, path)?).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Invalid save.".into());
        }
        let mut data = vec![];
        file.take(max + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > max {
            return Err("Save exceeds size limit.".into());
        }
        Ok(data)
    }
}
#[derive(Serialize, Debug)]
pub struct Save {
    path: String,
    kind: &'static str,
    bytes: u64,
    title_id: String,
    code: String,
    name: String,
}
struct Reader<'a> {
    store: Box<dyn Store + 'a>,
    requests: usize,
}
impl Reader<'_> {
    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        self.requests += 1;
        if self.requests > 2048 {
            return Err("Too many folders. Choose a smaller source.".into());
        }
        self.store.list(path)
    }
    fn dirs(&mut self, path: &str) -> Result<Vec<String>> {
        Ok(self
            .list(path)?
            .into_iter()
            .filter(|e| e.dir && normal(&e.name))
            .map(|e| e.name)
            .collect())
    }
    fn search(&mut self, remote: bool) -> Result<Vec<Save>> {
        let mut saves = vec![];
        if remote {
            let root = self.list("")?;
            // Request only saves. Never download the console's game index.
            for e in root {
                if !e.dir && ds_file(&e.name) && normal(&e.name) {
                    add(&mut saves, e.name, e.size)?;
                }
            }
            for root in ["rom", "roms", "Games", "nds", "saves"] {
                self.loose(root, 0, &mut saves)?;
            }
            for title in self.dirs("3ds/Checkpoint/saves")? {
                let root = format!("3ds/Checkpoint/saves/{title}");
                for slot in self.dirs(&root)? {
                    add(&mut saves, format!("{root}/{slot}"), 0)?;
                }
            }
            for uid in self
                .dirs("_aura/saves")?
                .into_iter()
                .filter(|n| is_strict_uid8_token(n))
            {
                let dir = format!("_aura/saves/{uid}");
                for game in self.dirs(&dir)?.into_iter().filter(|n| slot_game(n)) {
                    let root = format!("{dir}/{game}");
                    for slot in self.dirs(&root)?.into_iter().filter(|n| slot_name(n)) {
                        add(&mut saves, format!("{root}/{slot}"), 0)?;
                    }
                }
            }
            for uid in self
                .dirs("_aura/p")?
                .into_iter()
                .filter(|n| is_strict_uid8_token(n))
            {
                self.loose(&format!("_aura/p/{uid}/nds"), 0, &mut saves)?;
                let dir = format!("_aura/p/{uid}/3ds");
                for tid in self
                    .dirs(&dir)?
                    .into_iter()
                    .filter(|t| hex(t, 8) || hex(t, 16))
                {
                    add(&mut saves, format!("{dir}/{tid}"), 0)?;
                }
            }
        }
        for a in self
            .dirs("Nintendo 3DS")?
            .into_iter()
            .filter(|n| hex(n, 32))
        {
            let dir = format!("Nintendo 3DS/{a}");
            for b in self.dirs(&dir)?.into_iter().filter(|n| hex(n, 32)) {
                let titles_root = format!("{dir}/{b}/title/00040000");
                for low in self.dirs(&titles_root)?.into_iter().filter(|n| hex(n, 8)) {
                    let data = format!("{titles_root}/{low}/data");
                    for e in self.list(&data)? {
                        if !e.dir && e.size != 0 && e.name == "00000001.sav" {
                            add(&mut saves, format!("{data}/{}", e.name), e.size)?;
                        }
                    }
                }
            }
        }
        saves.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(saves)
    }
    fn loose(&mut self, path: &str, depth: usize, out: &mut Vec<Save>) -> Result<()> {
        for e in self.list(path)? {
            if !normal(&e.name) {
                continue;
            }
            let child = format!("{path}/{}", e.name);
            if e.dir && depth < 4 {
                self.loose(&child, depth + 1, out)?
            } else if !e.dir && ds_file(&e.name) {
                add(out, child, e.size)?
            }
        }
        Ok(())
    }
    fn tree(
        &mut self,
        path: &str,
        depth: usize,
        files: &mut BTreeMap<String, u64>,
        dirs: &mut BTreeSet<String>,
    ) -> Result<()> {
        if depth > 12 || path.len() > 1024 {
            return Err("Save tree exceeds the supported depth.".into());
        }
        dirs.insert(path.into());
        for e in self.list(path)? {
            if is_os_metadata_junk(&e.name) {
                continue;
            }
            if !safe(&e.name) || files.len() + dirs.len() >= MAX_ENTRIES {
                return Err("Unsupported save tree.".into());
            }
            let child = format!("{path}/{}", e.name);
            if e.dir {
                self.tree(&child, depth + 1, files, dirs)?;
            } else if files.insert(child, e.size).is_some() {
                return Err("Duplicate save file.".into());
            }
        }
        Ok(())
    }
    fn export(&mut self, paths: &[String], dest: &Path) -> Result<Receipt> {
        if paths.is_empty() || paths.len() > 512 {
            return Err("Select between one and 512 saves.".into());
        }
        let mut files = BTreeMap::new();
        let mut dirs = BTreeSet::new();
        for path in paths {
            match classify(path)? {
                "encrypted" | "ds" => {
                    let (parent, leaf) = path.rsplit_once('/').unwrap_or(("", path));
                    let entry = self
                        .list(parent)?
                        .into_iter()
                        .find(|e| !e.dir && e.name == leaf)
                        .ok_or("Save no longer available. Scan again.")?;
                    if entry.size == 0 {
                        return Err("The selected save is empty.".into());
                    }
                    files.insert(path.clone(), entry.size);
                }
                _ => {
                    let n = files.len();
                    self.tree(path, 0, &mut files, &mut dirs)?;
                    if files.len() == n {
                        return Err("The backup is empty or no longer available.".into());
                    }
                    if classify(path)? == "profile" {
                        let (parent, name) = path.rsplit_once('/').ok_or("Missing profile path")?;
                        let sidecar = format!("{name}.meta.json");
                        if let Some(meta) = self
                            .list(parent)?
                            .into_iter()
                            .find(|e| !e.dir && e.name == sidecar)
                        {
                            files.insert(format!("{parent}/{sidecar}"), meta.size);
                        }
                    }
                }
            }
        }
        if files.values().any(|n| *n > MAX_FILE) || files.values().sum::<u64>() > MAX_BATCH {
            return Err("Choose fewer saves. Maximum 128 MB per file and 1 GB per copy.".into());
        }
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis();
        static EXPORT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = EXPORT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = format!("{stamp}-{}-{seq}", std::process::id());
        let target = dest.join(format!("Aura saves {stamp}"));
        let stage = dest.join(format!(".aura-{stamp}.partial"));
        fs::create_dir(&stage).map_err(|e| e.to_string())?;
        let result = (|| {
            for dir in dirs {
                fs::create_dir_all(stage.join(dir)).map_err(|e| e.to_string())?;
            }
            let mut hashes = BTreeMap::new();
            for (path, size) in &files {
                let data = self.store.read(path, *size)?;
                if data.len() as u64 != *size {
                    return Err("Save changed or transfer interrupted. Retry the copy.".into());
                }
                let digest = sha256_hex(&data);
                let output = stage.join(path);
                fs::create_dir_all(output.parent().ok_or("Invalid output.")?)
                    .map_err(|e| e.to_string())?;
                let mut file = File::create_new(&output).map_err(|e| e.to_string())?;
                file.write_all(&data)
                    .and_then(|_| file.sync_all())
                    .map_err(|e| e.to_string())?;
                drop(file);
                drop(data);
                if sha256_hex(&fs::read(output).map_err(|e| e.to_string())?) != digest {
                    return Err("Save verification failed.".into());
                }
                hashes.insert(path, digest);
            }
            let manifest=serde_json::to_vec_pretty(&serde_json::json!({"paths":paths,"sha256":hashes,"encrypted3ds":"Nintendo 3DS files require the original console. Use Checkpoint for portable saves."})).map_err(|e|e.to_string())?;
            let mut checksum = File::create_new(stage.join("Aura Lens checksums.json"))
                .map_err(|e| e.to_string())?;
            checksum
                .write_all(&manifest)
                .and_then(|_| checksum.sync_all())
                .map_err(|e| e.to_string())?;
            drop(checksum);
            if target.try_exists().map_err(|e| e.to_string())? {
                return Err("Destination already exists.".into());
            }
            fs::rename(&stage, &target).map_err(|e| e.to_string())?;
            Ok(Receipt {
                folder: target.display().to_string(),
                files: files.len(),
                bytes: files.values().sum(),
            })
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&stage);
        }
        result
    }
}
#[derive(Serialize, Debug)]
pub struct Receipt {
    folder: String,
    files: usize,
    bytes: u64,
}
fn add(out: &mut Vec<Save>, path: String, bytes: u64) -> Result<()> {
    if out.len() >= MAX_ENTRIES {
        return Err("Too many saves to list.".into());
    }
    let kind = classify(&path)?;
    let parts: Vec<_> = path.split('/').collect();
    let id = match kind {
        "encrypted" => parts[5],
        "profile" => parts[4],
        _ => "",
    };
    let title_id = if id.len() == 8 {
        format!("00040000{id}").to_uppercase()
    } else {
        id.to_uppercase()
    };
    out.push(Save {
        path,
        kind,
        bytes,
        title_id,
        code: String::new(),
        name: String::new(),
    });
    Ok(())
}
fn reader(card: Option<&Path>, connection: Option<(&str, &str)>) -> Result<Reader<'static>> {
    let store: Box<dyn Store> = match (card, connection) {
        (Some(path), None) if path.is_dir() => Box::new(Card(path.to_owned())),
        (None, Some((address, key))) => Box::new(secure::Channel::open(address, key)?),
        _ => return Err("Choose a connected card or a paired Secure Air Sync console.".into()),
    };
    Ok(Reader { store, requests: 0 })
}
/// Verify the current receiver before sharing a temporary key across tools.
/// Neither the key nor the endpoint is included in the reply.
pub type VerifiedAir = (aura_lens_core::ConsoleModel, u64, Option<u16>);
pub fn verify_air(
    address: &str,
    key: &str,
) -> Result<(VerifiedAir, crate::installation::Observation)> {
    let channel = secure::Channel::open(address, key)?;
    let model = channel.model()?;
    let free = channel.free_bytes()?;
    let mut device = linked::Device::Secure(Box::new(channel));
    let identity = device.console_id().ok();
    let linked::Device::Secure(channel) = device else {
        return Err("Secure session unavailable.".into());
    };
    // Optional queries come last so older receivers continue to pair.
    let build = channel.aura_build().ok();
    let wire = if build.is_some_and(|b| b >= 5) {
        channel.delivery_records().ok()
    } else {
        None
    };
    Ok((
        (model, free, build),
        crate::installation::remote(identity, build, wire),
    ))
}

pub fn scan(card: Option<&Path>, connection: Option<(&str, &str)>) -> Result<Vec<Save>> {
    reader(card, connection)?.search(connection.is_some())
}
pub fn copy(
    card: Option<&Path>,
    connection: Option<(&str, &str)>,
    paths: &[String],
    dest: &Path,
) -> Result<Receipt> {
    let dest = dest.canonicalize().map_err(|e| e.to_string())?;
    if let Some(source) = card {
        let root = source.canonicalize().map_err(|e| e.to_string())?;
        if dest.starts_with(root) {
            return Err("Choose a folder on your Mac outside the source card.".into());
        }
    }
    if connection.is_some() {
        for path in paths {
            validate_wireless(path)?;
        }
    }
    reader(card, connection)?.export(paths, &dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    fn put(root: &Path, path: &str, data: &[u8]) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }
    impl Store for &secure::Channel {
        fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
            secure::Channel::list(self, path)
        }
        fn read(&mut self, path: &str, max: u64) -> Result<Vec<u8>> {
            secure::Channel::read(self, path, max)
        }
    }

    // Runs against the actual console reader in the secure transport's host fixture.
    pub(super) fn backup_interop(channel: &secure::Channel, root: &Path) {
        let id = "0".repeat(32);
        let encrypted = format!("Nintendo 3DS/{id}/{id}/title/00040000/1234abcd/data/00000001.sav");
        let profile = "_aura/p/guest001/3ds/000400001234abcd";
        let paths = [
            encrypted.as_str(),
            profile,
            "3ds/Checkpoint/saves/ABC Game/slot one",
            "_aura/saves/owner001/ABCD_12345678/slot0",
            "roms/nds/saves/test.sav2",
            "Test.dsv",
        ];
        let files = [
            encrypted.clone(),
            format!("{profile}/data/main"),
            format!("{profile}.meta.json"),
            format!("{}/data", paths[2]),
            format!("{}/save.sav", paths[3]),
            paths[4].into(),
            paths[5].into(),
        ];
        for file in &files {
            put(root, file, b"fixture");
        }
        for path in [
            "_aura/library_index.bin",
            "3ds/Checkpoint/extdata/game/slot/main",
        ] {
            put(root, path, b"private");
            assert!(channel.read(path, 64).is_err());
        }
        assert!(
            channel
                .stage(&format!("{encrypted}.lens-part"), b"deny")
                .is_err()
        );
        let mut reader = Reader {
            store: Box::new(channel),
            requests: 0,
        };
        let found = reader.search(true).unwrap();
        for path in paths {
            assert!(
                found.iter().any(|e| e.path == path),
                "missing {path}: {found:?}"
            );
        }
        let selected: Vec<_> = paths.into_iter().map(String::from).collect();
        let dest = tempdir().unwrap();
        let receipt = reader.export(&selected, dest.path()).unwrap();
        assert_eq!(receipt.files, files.len());
        for path in files {
            assert_eq!(
                fs::read(Path::new(&receipt.folder).join(&path)).unwrap(),
                b"fixture"
            );
            assert_eq!(fs::read(root.join(&path)).unwrap(), b"fixture");
        }
    }
    #[test]
    fn keeps_separate_systems_and_copies_without_changing_sources() {
        let card = tempdir().unwrap();
        let dest = tempdir().unwrap();
        let root = card.path();
        for system in ["a", "b"] {
            put(
                root,
                &format!(
                    "Nintendo 3DS/{}/{}/title/00040000/00552200/data/00000001.sav",
                    system.repeat(32),
                    "0".repeat(32)
                ),
                b"encrypted",
            );
        }
        let list = scan(Some(root), None).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title_id, "0004000000552200");
        assert_ne!(list[0].path, list[1].path);
        let mut paths: Vec<_> = list.into_iter().map(|r| r.path).collect();
        let slot = "_aura/p/guest001/3ds/0004000000552200";
        put(root, &format!("{slot}/world/save.dat"), b"test");
        put(root, &format!("{slot}.meta.json"), b"meta");
        put(root, "Games/Mario.sav", b"old");
        paths.extend([slot.into(), "Games/Mario.sav".into()]);
        let receipt = copy(Some(root), None, &paths, dest.path()).unwrap();
        assert_eq!(receipt.files, 5);
        assert_eq!(receipt.bytes, 29);
        assert_eq!(
            fs::read(Path::new(&receipt.folder).join(format!("{slot}.meta.json"))).unwrap(),
            b"meta"
        );
        for path in [&paths[0], &paths[1], &paths[3]] {
            assert_eq!(
                fs::read(Path::new(&receipt.folder).join(path)).unwrap(),
                fs::read(root.join(path)).unwrap()
            );
        }
        assert!(
            Path::new(&receipt.folder)
                .join("Aura Lens checksums.json")
                .is_file()
        );
        assert!(copy(Some(root), None, &paths, root).is_err());
        // A manifest alone must never pass as a complete profile backup.
        fs::remove_file(root.join(format!("{slot}/world/save.dat"))).unwrap();
        assert!(copy(Some(root), None, &[slot.into()], dest.path()).is_err());
    }
    #[test]
    fn backup_requires_one_source_and_a_valid_key_before_connection() {
        let card = tempdir().unwrap();
        assert!(scan(Some(card.path()), Some(("192.168.1.1:5002", "1234"))).is_err());
        assert!(scan(None, None).is_err());
        let custom = "Custom DS/Game.sav";
        put(card.path(), custom, b"save");
        let dest = tempdir().unwrap();
        assert_eq!(
            copy(Some(card.path()), None, &[custom.into()], dest.path())
                .unwrap()
                .bytes,
            4
        );
        assert!(validate_wireless(custom).is_err());
        let err = scan(None, Some(("invalid", "1234"))).unwrap_err();
        assert!(err.contains("pairing key") && !err.contains("1234"));
        for path in [
            "private/file.sav",
            "_aura/p/guest001/3ds/1234abcd/part.sav",
            "_aura/saves/owner001/ABCD_12345678/slot9",
            "_aura/saves/owner001/invalid/slot0",
            "3ds/Checkpoint/extdata/a/b",
            "_aura/library_index.bin",
            "Nintendo 3DS/fake.sav",
        ] {
            assert!(validate_wireless(path).is_err(), "{path}");
        }
    }
    #[test]
    fn remote_layout_includes_cartridge_backups_slots_and_ds_files() {
        let root = tempdir().unwrap();
        for path in [
            "3ds/Checkpoint/saves/ABC Game/Slot one/main",
            "_aura/saves/owner001/ABCD_12345678/slot0/save.sav",
            "roms/nds/saves/Game.sav",
            "nds/Another.sav",
            "_aura/p/guest001/nds/test.sav2",
        ] {
            put(root.path(), path, b"data");
        }
        let mut mock = reader(Some(root.path()), None).unwrap();
        let saves = mock.search(true).unwrap();
        assert_eq!(saves.len(), 5);
        let dest = tempdir().unwrap();
        let paths: Vec<_> = saves.into_iter().map(|s| s.path).collect();
        let receipt = mock.export(&paths, dest.path()).unwrap();
        assert_eq!(receipt.bytes, 20);
    }
    #[test]
    fn rejects_traversal_links_and_incomplete_backups() {
        for path in [
            "../bad.sav",
            "_aura/p/guest001/3ds/../save",
            "_aura/profiles/profiles.json",
            "3ds/Checkpoint/saves/game/incomplete.part",
            "Nintendo 3DS/a/b/title/00040000/00552200/data/00000001.sav",
            "a\r\nDELE.sav",
        ] {
            assert!(classify(path).is_err(), "{path}");
        }
        #[cfg(unix)]
        {
            let card = tempdir().unwrap();
            let dest = tempdir().unwrap();
            std::os::unix::fs::symlink(dest.path(), card.path().join("Games")).unwrap();
            put(dest.path(), "test.sav", b"data");
            assert!(
                copy(
                    Some(card.path()),
                    None,
                    &["Games/test.sav".into()],
                    dest.path()
                )
                .is_err()
            );
        }
    }
    #[test]
    #[ignore = "explicit read-only hardware check"]
    fn check_mounted_console_inventory() {
        let path = std::env::var("LENS_READ_ONLY_CARD").unwrap();
        let saves = scan(Some(Path::new(&path)), None).unwrap();
        println!(
            "{} console save archives, {} bytes",
            saves.len(),
            saves.iter().map(|s| s.bytes).sum::<u64>()
        );
        assert!(!saves.is_empty());
    }
}
