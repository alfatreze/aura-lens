//! Two independent profile stores. No clock-based winners or cross-device playtime writes.
pub mod history;
mod inventory;
mod portrait;
pub use portrait::{card_portrait, Portrait};
mod tracking;
#[cfg(test)]
mod tracking_tests;
use super::{
    linked::{backup_dir, Device},
    Result,
};
use crate::executor::VolumeWriteGuard;
use aura_lens_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
const SMALL: u64 = 262144;
const SAVE: u64 = crate::profiles::MAX_DS_SAVE_BYTES;
#[derive(Deserialize, Serialize, Clone)]
pub struct Connection {
    pub aura: String,
    pub lite: String,
    pub wifi: bool,
    #[serde(default, skip_serializing)]
    pub pairing_key: String,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Selection {
    aura: String,
    lite: String,
    identity: String,
    games: bool,
    #[serde(default)]
    preferences: bool,
    #[serde(default)]
    portrait: Option<Portrait>,
}
#[derive(Deserialize)]
pub struct Approval {
    token: String,
    choices: BTreeMap<String, String>,
    #[serde(default)]
    tracked: Option<Vec<String>>,
}
#[derive(Serialize, Clone)]
struct Player {
    uid: String,
    name: String,
    avatar: u8,
    portrait: Option<Portrait>,
    theme: String,
    backdrop: String,
    language: i8,
    owner: bool,
    playtime: Vec<ProfilePlaytimeEntry>,
    minutes_only: bool,
}
#[derive(Serialize)]
pub struct Pair {
    inventory: inventory::Inventory,
    aura: Vec<Player>,
    lite: Vec<Player>,
    scope: String,
    token: String,
    games: Vec<Game>,
    aliases: [BTreeMap<String, String>; 2],
    skipped: usize,
    players: Vec<Player>,
    backup: Option<String>,
}
#[derive(Serialize)]
struct Game {
    code: String,
    name: String,
    aura: String,
    lite: String,
    aura_modified: Option<u64>,
    lite_modified: Option<u64>,
    aura_hash: Option<String>,
    lite_hash: Option<String>,
    last_sync: Option<u64>,
    aura_size: usize,
    lite_size: usize,
    same: bool,
    trackable: bool,
    tracked: bool,
    suggested: Option<String>,
    state: String,
}
struct Side {
    d: Device,
    m: ProfilesManifest,
    raw: Option<Vec<u8>>,
}
struct Change {
    dest: usize,
    path: String,
    retire_checksum: Option<String>,
    old: Option<String>,
    data: Vec<u8>,
}
fn text(data: &[u8]) -> Result<&str> {
    std::str::from_utf8(data).map_err(|_| "Invalid player data.".into())
}
fn json<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(v).map_err(|e| e.to_string())
}
fn fingerprint(v: &Option<Vec<u8>>) -> Option<String> {
    v.as_deref().map(sha256_hex)
}
impl Side {
    fn open(mut d: Device) -> Result<Self> {
        let files = d.list("_aura/profiles")?;
        for entry in files {
            let path = format!("_aura/profiles/{}", entry.name.to_lowercase());
            if [
                PROFILE_SWAP_JOURNAL_REL,
                crate::snapshots::recovered::JOURNAL,
                PROFILE_DELETE_JOURNAL_REL,
                PENDING_QUARANTINE_RECONCILE_REL,
                "_aura/profiles/.restore_journal.json",
            ]
            .iter()
            .any(|j| path.starts_with(j))
                || path.starts_with("_aura/profiles/profiles.json.")
                || path.starts_with("_aura/profiles/active_save_owner.json.")
            {
                return Err("Finish the interrupted profile operation on the device first.".into());
            }
        }
        let raw = d.get(PROFILES_MANIFEST_REL, SMALL)?;
        let m = if let Some(bytes) = &raw {
            let original: ProfilesManifest = serde_json::from_slice(bytes)
                .map_err(|_| "Unreadable profiles. Repair the card first.")?;
            let normalized = parse_profiles_manifest(text(bytes)?).map_err(|e| e.message)?;
            if original != normalized
                || !original
                    .profiles
                    .iter()
                    .all(|p| is_strict_uid8_token(&p.uid8))
            {
                return Err("Repair the profile list before syncing.".into());
            }
            original
        } else {
            if !d.list(PROFILES_ROOT_REL)?.is_empty() || d.exists(ACTIVE_SAVE_OWNER_REL)? {
                return Err(
                    "Profile data exists without a player list. Open the launcher first.".into(),
                );
            }
            default_profiles_manifest()
        };
        Ok(Self { d, m, raw })
    }
    fn player(&mut self, p: &UserProfile) -> Result<Player> {
        let mut player = Player {
            uid: p.uid8.clone(),
            name: p.display_name.clone(),
            avatar: p.avatar_id,
            portrait: portrait::read(&mut self.d, p),
            theme: p.theme_id.clone(),
            backdrop: p.backdrop_fx_id.clone(),
            language: p.language_override,
            owner: p.is_owner,
            playtime: vec![],
            minutes_only: false,
        };
        let mut locations = vec![
            format!("_aura/p/{}/playtime.json", p.uid8),
            format!("_aura/p/{}/playtime.txt", p.uid8),
        ];
        if p.is_owner {
            locations.extend([
                "_aura/playtime.txt".to_owned(),
                "_aura/playtime.json".to_owned(),
            ])
        }
        for path in locations {
            let Some(data) = self.d.get(&path, SMALL)? else {
                continue;
            };
            let doc = if path.ends_with(".txt") {
                player.minutes_only = true;
                parse_legacy_playtime_txt(text(&data)?, &p.uid8)
            } else {
                let raw: serde_json::Value =
                    serde_json::from_slice(&data).map_err(|_| "Unreadable activity file.")?;
                if raw
                    .get("uid8")
                    .is_some_and(|id| id.as_str() != Some(&p.uid8))
                {
                    return Err("This history belongs to another profile.".into());
                }
                player.minutes_only = raw.get("entries").is_none();
                parse_profile_playtime_json(text(&data)?).map_err(|e| e.message)?
            };
            let mut keys = BTreeSet::new();
            player.playtime = doc
                .entries
                .into_iter()
                .filter(|e| keys.insert(e.id.clone()) && (e.play_count > 0 || e.play_minutes > 0))
                .collect();
            break;
        }
        Ok(player)
    }
    fn people(&mut self) -> Result<Vec<Player>> {
        self.m
            .profiles
            .clone()
            .iter()
            .map(|p| self.player(p))
            .collect()
    }
    fn profile(&self, id: &str) -> Result<UserProfile> {
        self.m
            .profiles
            .iter()
            .find(|p| p.uid8 == id)
            .cloned()
            .ok_or("Select a player on each device.".into())
    }
    fn merge(
        &mut self,
        uid: &str,
        src: &UserProfile,
        preferences: bool,
        i: usize,
        changes: &mut Vec<Change>,
    ) -> Result<UserProfile> {
        let mut dst = if uid.is_empty() {
            if self.m.profiles.len() >= MAX_PROFILES {
                return Err("This device already has eight players.".into());
            }
            let mut p = default_owner_profile();
            p.is_owner = false;
            if self
                .m
                .profiles
                .iter()
                .any(|q| q.display_name.to_lowercase() == src.display_name.to_lowercase())
            {
                return Err(
                    "That player name already exists. Link the existing profile instead.".into(),
                );
            }
            let mut reserved: BTreeSet<_> =
                self.m.profiles.iter().map(|q| q.uid8.clone()).collect();
            for dir in [PROFILES_ROOT_REL, PROFILE_QUARANTINE_REL, "_aura/saves"] {
                for e in self.d.list(dir)? {
                    let uid = e
                        .name
                        .split_once('_')
                        .map_or(e.name.as_str(), |(prefix, _)| prefix);
                    if is_strict_uid8_token(uid) {
                        reserved.insert(uid.to_ascii_lowercase());
                    }
                }
            }
            if let Some(b) = self.d.get(ACTIVE_SAVE_OWNER_REL, 4194304)? {
                for owner in parse_active_save_owner_manifest(text(&b)?).map_err(|e| e.message)? {
                    reserved.insert(owner.owner_uid);
                }
            }
            p.uid8 = (0..1000)
                .map(|salt| generate_uid8(&src.display_name, salt))
                .find(|id| !reserved.contains(id))
                .ok_or("No unused profile identifier.")?;
            p
        } else {
            self.profile(uid)?
        };
        dst.display_name = src.display_name.clone();
        dst.avatar_id = src.avatar_id;
        dst.accent_color = src.accent_color.clone();
        let mut keys = vec!["displayName", "avatarId", "accentColor"];
        if preferences {
            dst.theme_id = src.theme_id.clone();
            dst.backdrop_fx_id = src.backdrop_fx_id.clone();
            dst.language_override = src.language_override;
            keys.extend(["themeId", "backdropFxId", "languageOverride"]);
        }
        if self.m.profiles.iter().any(|q| {
            q.uid8 != dst.uid8 && q.display_name.to_lowercase() == dst.display_name.to_lowercase()
        }) {
            return Err("Another player already uses that name on the receiving device.".into());
        }
        if !uid.is_empty() && self.raw.is_some() && self.profile(uid)? == dst {
            return Ok(dst);
        }
        let mut doc: serde_json::Value = if let Some(bytes) = &self.raw {
            serde_json::from_slice(bytes).map_err(|e| e.to_string())?
        } else {
            serde_json::to_value(&self.m).map_err(|e| e.to_string())?
        };
        let profiles = doc["profiles"].as_array_mut().ok_or("Missing profiles.")?;
        let profile = serde_json::to_value(&dst).map_err(|e| e.to_string())?;
        if uid.is_empty() {
            profiles.push(profile.clone())
        } else {
            let q = profiles
                .iter_mut()
                .find(|q| q["uid8"] == uid)
                .ok_or("Profile changed.")?;
            for &key in &keys {
                q[key] = profile[key].clone()
            }
        }
        let bytes = json(&doc)?;
        parse_profiles_manifest(text(&bytes)?).map_err(|e| e.message)?;
        let path = format!("_aura/p/{}/profile.json", dst.uid8);
        let old = self.d.get(&path, SMALL)?;
        let mut mirror = profile;
        if let Some(b) = &old {
            let mut prior: serde_json::Value =
                serde_json::from_slice(b).map_err(|_| "Invalid player settings.")?;
            if prior["uid8"] != dst.uid8 {
                return Err("Player folder belongs to a different profile.".into());
            }
            // The mirror can contain additional per-device settings and PINs.
            // Only the fields shown in this review are shared between devices.
            for key in keys {
                prior[key] = mirror[key].clone()
            }
            mirror = prior;
        }
        changes.push(Change {
            dest: i,
            path,
            retire_checksum: None,
            old: fingerprint(&old),
            data: json(&mirror)?,
        });
        changes.push(Change {
            dest: i,
            path: PROFILES_MANIFEST_REL.into(),
            retire_checksum: None,
            old: fingerprint(&self.raw),
            data: bytes,
        });
        Ok(dst)
    }
}
type Roms = BTreeMap<String, Vec<String>>;
fn roms(d: &mut Device) -> Result<Roms> {
    let mut result = Roms::new();
    let mut queue = vec![String::new()];
    let mut count = 0;
    while let Some(dir) = queue.pop() {
        count += 1;
        if count > 512 {
            return Err("Too many folders. Sync profiles without saves.".into());
        }
        for e in d.list(&dir)? {
            if e.name.starts_with('.') || !super::safe(&e.name) {
                continue;
            }
            let path = if dir.is_empty() {
                e.name.clone()
            } else {
                format!("{dir}/{}", e.name)
            };
            let name = e.name.to_ascii_lowercase();
            if e.dir {
                if (dir.is_empty() && matches!(name.as_str(), "roms" | "rom" | "games" | "nds"))
                    || (!dir.is_empty()
                        && dir.matches('/').count() < 5
                        && !matches!(name.as_str(), "saves" | "save"))
                {
                    queue.push(path)
                }
            } else if name.ends_with(".nds")
                && e.size >= 512
                && !matches!(
                    name.as_str(),
                    "launcher.nds" | "boot.nds" | "_picoboot.nds" | "ysmenu.nds"
                )
            {
                if result.len() >= 2048 {
                    return Err("Too many games to compare in one session.".into());
                }
                let header = d.header(&path)?;
                let code = String::from_utf8_lossy(&header[12..16]).into_owned();
                if code
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                    && !matches!(code.as_str(), "####" | "PASS" | "HOME" | "XXXX" | "0000")
                {
                    result
                        .entry(format!("{code}-{}", sha256_hex(&header)))
                        .or_default()
                        .push(path);
                }
            }
        }
    }
    Ok(result)
}
struct SaveFile {
    path: String,
    bytes: Option<Vec<u8>>,
    rom: String,
    owner: bool,
    meta: Option<String>,
    sha: Option<String>,
    legacy: bool,
}
fn save(d: &mut Device, p: &UserProfile, code: &str, rom: &str) -> Result<SaveFile> {
    let path =
        resolve_effective_ds_sav_rel_path(p.is_owner, &p.uid8, code, rom).map_err(|e| e.message)?;
    let canon = canonicalize_rom_path(rom).map_err(|e| e.message)?;
    // Check once per directory over Air Sync. Never shadow another launcher's save.
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
    let listing = d.list(parent)?;
    if listing.iter().any(|entry| {
        let lower = entry.name.to_ascii_lowercase();
        lower
            .strip_prefix(&name.to_ascii_lowercase())
            .is_some_and(|suffix| {
                matches!(suffix, ".bak" | ".part" | ".part.sha256" | ".bak.sha256")
                    || crate::profiles::FOREIGN_SAVE_RECOVERY_SUFFIXES.contains(&suffix)
            })
    }) {
        return Err(format!(
            "An unfinished save operation for {code} needs recovery. Compare without saves."
        ));
    }
    let bytes = d.get(&path, SAVE)?;
    let mut legacy = false;
    if p.is_owner {
        let other = if parent.is_empty() {
            format!("saves/{name}")
        } else {
            format!("{parent}/saves/{name}")
        };
        if d.exists(&other)? {
            if bytes.is_none() {
                return Err(format!(
                    "Found {other}. Import this save before syncing {code}, or compare without saves."
                ));
            }
            legacy = true;
        }
    } else {
        for old in
            enumerate_legacy_crc8_ds_sav_rel_paths(&p.uid8, code, rom).map_err(|e| e.message)?
        {
            if d.exists(&old)? {
                if bytes.is_none() {
                    return Err(format!(
                        "An older save exists for {code}. Migrate it in Aura first, or compare without saves."
                    ));
                }
                legacy = true;
            }
        }
    }
    let meta = d.get(&format!("{path}.meta"), SMALL)?;
    let sha = d.get(&format!("{path}.sha256"), SMALL)?;
    if !p.is_owner
        && meta
            .as_ref()
            .is_some_and(|v| text(v).map(str::trim_end).ok() != Some(&canon))
    {
        return Err(format!(
            "Conflicting game identity for {code}. Compare without saves."
        ));
    }
    if let Some(sidecar) = &sha {
        let m: serde_json::Value =
            serde_json::from_slice(sidecar).map_err(|_| "Invalid save checksum.")?;
        // Old Lens versions attached a permanent hash to mutable game data.
        // Validate the record, but allow a game to have updated the live bytes.
        bytes.as_ref().ok_or("Missing save for checksum.")?;
        if !m["sha256"].as_str().is_some_and(is_strict_hex64)
            || m["sizeBytes"].as_u64().unwrap_or(0) == 0
        {
            return Err(format!(
                "Check the save checksum for {code} before syncing."
            ));
        }
    }
    legacy |= sha.is_some() || (!p.is_owner && bytes.is_some() && meta.is_none());
    Ok(SaveFile {
        legacy,
        path,
        bytes,
        rom: canon,
        owner: p.is_owner,
        meta: fingerprint(&meta),
        sha: fingerprint(&sha),
    })
}
fn add_save(dest: usize, file: &SaveFile, bytes: &[u8], changes: &mut Vec<Change>) -> Result<()> {
    if !file.owner && file.meta.is_none() {
        changes.push(Change {
            dest,
            path: format!("{}.meta", file.path),
            retire_checksum: None,
            old: None,
            data: format!("{}\n", file.rom).into_bytes(),
        })
    }
    changes.push(Change {
        dest,
        path: file.path.clone(),
        retire_checksum: file.sha.clone(),
        old: fingerprint(&file.bytes),
        data: bytes.to_vec(),
    });
    Ok(())
}
fn local(path: &str) -> Result<Device> {
    let p = Path::new(path);
    if !p.is_absolute() || p.parent().is_none() || !p.is_dir() {
        return Err("Select a mounted card or a card folder.".into());
    }
    Ok(Device::Local(
        fs::canonicalize(p).map_err(|e| e.to_string())?,
    ))
}
// Read only headers for games actually present in a player's activity history.
// A metadata-only sync must not enumerate or fetch private save data.
fn history_aliases(d: &mut Device, player: &Player) -> BTreeMap<String, String> {
    let mut aliases = BTreeMap::new();
    for row in player
        .playtime
        .iter()
        .filter(|row| row.id.to_ascii_lowercase().ends_with(".nds"))
        .take(2048)
    {
        let Ok(canon) = canonicalize_rom_path(&row.id) else {
            continue;
        };
        let path = canon.trim_start_matches('/');
        let Ok(header) = d.header(path) else { continue };
        let Ok(code) = std::str::from_utf8(&header[12..16]) else {
            continue;
        };
        if code
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && !matches!(code, "PASS" | "HOME" | "XXXX" | "0000")
        {
            aliases.insert(path.to_lowercase(), code.to_string());
        }
    }
    aliases
}

pub fn run(
    c: Connection,
    selection: Option<Selection>,
    approval: Option<Approval>,
    journal: &Path,
) -> Result<Pair> {
    run_with_identity(c, selection, approval, journal, tracking::volume_id)
}

fn run_with_identity(
    mut c: Connection,
    selection: Option<Selection>,
    approval: Option<Approval>,
    journal: &Path,
    volume_id: fn(&str) -> Option<String>,
) -> Result<Pair> {
    let pairing_key = zeroize::Zeroizing::new(std::mem::take(&mut c.pairing_key));
    if c.wifi {
        super::secure::decode(&pairing_key)?;
    }
    let roots = [
        Some(Path::new(&c.lite)),
        (!c.wifi).then_some(Path::new(&c.aura)),
    ];
    let ids = roots
        .into_iter()
        .flatten()
        .map(|root| aura_lens_core::inspect::root_token(root).map_err(|e| e.message))
        .collect::<Result<Vec<_>>>()?;
    if ids.len() == 2 && ids[0] == ids[1] {
        return Err("Choose two different cards for Aura and Aura Lite.".into());
    }
    if approval.is_none() {
        for root in roots.into_iter().flatten() {
            crate::volumes::review_root(root)?;
        }
    }
    let _lite_guard = VolumeWriteGuard::acquire(Path::new(&c.lite))?;
    let _aura_guard = if c.wifi {
        None
    } else {
        Some(VolumeWriteGuard::acquire(Path::new(&c.aura))?)
    };
    for root in roots.into_iter().flatten() {
        crate::volumes::check_reviewed_root(root)?;
    }
    let mut lite = local(&c.lite)?;
    if lite.exists("Nintendo 3DS")?
        || !(lite.exists(PROFILES_MANIFEST_REL)?
            || lite.exists("_pico")?
            || lite.exists("_aura")? && lite.exists("LAUNCHER.nds")?)
    {
        return Err("Select the Aura Lite flashcart. Open Aura Lite once to initialize it.".into());
    }
    let mut aura = if c.wifi {
        Device::connect_secure(&c.aura, &pairing_key)?
    } else {
        local(&c.aura)?
    };
    let scope = aura.console_id()?;
    if !aura.exists("_aura")? {
        return Err("Open Aura on the 3DS once before pairing.".into());
    }
    let mut sides = [Side::open(aura)?, Side::open(lite)?];
    let mut pair = Pair {
        inventory: inventory::Inventory::default(),
        aura: sides[0].people()?,
        lite: sides[1].people()?,
        scope,
        token: String::new(),
        games: vec![],
        aliases: Default::default(),
        skipped: 0,
        players: vec![],
        backup: None,
    };
    let Some(s) = selection else {
        if approval.is_some() {
            return Err("Compare the players first.".into());
        }
        return Ok(pair);
    };
    let mut changes = vec![];
    if s.identity == "keep" && (s.preferences || s.portrait.is_some()) {
        return Err("Choose a player to share a portrait or preferences.".into());
    }
    let (a, b) = match s.identity.as_str() {
        "aura" => {
            let a = sides[0].profile(&s.aura)?;
            let b = sides[1].merge(&s.lite, &a, s.preferences, 1, &mut changes)?;
            (a, b)
        }
        "lite" => {
            let b = sides[1].profile(&s.lite)?;
            let a = sides[0].merge(&s.aura, &b, s.preferences, 0, &mut changes)?;
            (a, b)
        }
        "keep" => (sides[0].profile(&s.aura)?, sides[1].profile(&s.lite)?),
        _ => return Err("Choose which player details to keep.".into()),
    };
    pair.players = vec![sides[0].player(&a)?, sides[1].player(&b)?];
    if let Some(portrait) = &s.portrait {
        let source = usize::from(s.identity == "lite");
        if sides[source].raw.is_none() {
            return Err(
                "Open the source launcher once to create the player list before sharing portraits."
                    .into(),
            );
        }
        portrait::plan(&mut sides, [&a, &b], portrait, &mut changes)?;
        for p in &mut pair.players {
            p.portrait = Some(portrait.clone());
        }
    }
    let mut hashes = vec![fingerprint(&sides[0].raw), fingerprint(&sides[1].raw)];
    for change in &changes {
        hashes.push(change.old.clone())
    }
    let mut choices = approval
        .as_ref()
        .map(|r| r.choices.clone())
        .unwrap_or_default();
    let mut tracker = if s.games
        && sides.iter().all(|side| side.raw.is_some())
        && !s.aura.is_empty()
        && !s.lite.is_empty()
    {
        tracking::Tracker::open(journal, &pair.scope, volume_id(&ids[0]), [&a, &b])?
    } else {
        tracking::Tracker::default()
    };
    let mut histories = BTreeMap::new();
    if !s.games {
        for (i, side) in sides.iter_mut().enumerate() {
            pair.aliases[i] = history_aliases(&mut side.d, &pair.players[i]);
        }
    } else {
        let lite = roms(&mut sides[1].d)?;
        let aura = roms(&mut sides[0].d)?;
        pair.inventory = inventory::compare(&aura, &lite);
        let keys = aura.keys().chain(lite.keys()).collect::<BTreeSet<_>>();
        let mut paths = BTreeSet::new();
        let mut volume = 0usize;
        for key in keys {
            let (Some(left), Some(right)) = (aura.get(key), lite.get(key)) else {
                pair.skipped += 1;
                continue;
            };
            let code = &key[..4];
            if left.len() != 1
                || right.len() != 1
                || aura.keys().filter(|k| k.starts_with(code)).count() != 1
                || lite.keys().filter(|k| k.starts_with(code)).count() != 1
            {
                pair.skipped += 1;
                continue;
            }
            pair.aliases[0].insert(left[0].to_lowercase(), code.to_string());
            pair.aliases[1].insert(right[0].to_lowercase(), code.to_string());
            let x = save(&mut sides[0].d, &a, code, &left[0])?;
            let y = save(&mut sides[1].d, &b, code, &right[0])?;
            if !paths.insert((0, x.path.to_lowercase()))
                || !paths.insert((1, y.path.to_lowercase()))
            {
                return Err("Ambiguous save paths. Compare without saves.".into());
            }
            let sizes = [
                x.bytes.as_ref().map_or(0, Vec::len),
                y.bytes.as_ref().map_or(0, Vec::len),
            ];
            volume += sizes[0] + sizes[1];
            if volume > 256 * 1024 * 1024 {
                return Err("More than 256 MB of saves. Sync profiles without saves.".into());
            }
            let same = x.bytes.is_some() && x.bytes == y.bytes;
            let source_hashes = [fingerprint(&x.bytes), fingerprint(&y.bytes)];
            let mut game = Game {
                code: code.into(),
                name: Path::new(&left[0])
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                aura: x.path.clone(),
                lite: y.path.clone(),
                aura_modified: history::modified(&sides[0].d, &x),
                lite_modified: history::modified(&sides[1].d, &y),
                aura_hash: source_hashes[0].clone(),
                lite_hash: source_hashes[1].clone(),
                last_sync: None,
                aura_size: sizes[0],
                lite_size: sizes[1],
                same,
                trackable: false,
                tracked: false,
                suggested: None,
                state: String::new(),
            };
            tracker.observe(&mut game, key, [&x, &y], source_hashes.clone())?;
            if !game.tracked && sizes == [0, 0] {
                continue;
            }
            hashes.extend(source_hashes);
            hashes.extend([
                Some(key.clone()),
                Some(x.rom.clone()),
                Some(y.rom.clone()),
                x.meta.clone(),
                x.sha.clone(),
                y.meta.clone(),
                y.sha.clone(),
            ]);
            if let Some(from) = choices.remove(code) {
                if same {
                    return Err("Saves changed. Compare again.".into());
                }
                let (dest, src, file) = match from.as_str() {
                    "aura" => (1, &x, &y),
                    "lite" => (0, &y, &x),
                    _ => return Err("Invalid save direction.".into()),
                };
                if file.bytes.is_some() {
                    let bucket = if dest == 0 {
                        history::binding(&history::console_scope(&pair.scope), &a, key, file)?
                    } else {
                        history::binding(&history::lite_scope(&ids[0]), &b, key, file)?
                    };
                    histories.insert((dest, file.path.clone()), bucket);
                }
                add_save(
                    dest,
                    file,
                    src.bytes.as_deref().ok_or("Missing source save.")?,
                    &mut changes,
                )?;
            }
            pair.games.push(game);
        }
    }
    pair.token = sha256_hex(&json(&(&c, &s, &pair, &hashes, &ids, tracker.seal()))?);
    if let Some(approval) = approval {
        if approval.token != pair.token || !choices.is_empty() {
            return Err("Players, history or saves changed. Compare again.".into());
        }
        tracker.plan(&pair.games, &approval)?;
        if !changes.is_empty() {
            let dir = backup_dir(journal)?;
            for ch in &changes {
                let target = if ch.dest == 0 { "Aura" } else { "Aura Lite" };
                for root in roots.into_iter().flatten() {
                    crate::volumes::check_reviewed_root(root)?;
                }
                let device = &mut sides[ch.dest].d;
                if let Err(e) = portrait::check_slot(device, ch)
                    .and_then(|_| {
                        device.replace_recorded(
                            &ch.path,
                            ch.old.as_deref(),
                            &ch.data,
                            &dir.join(target),
                            |previous| {
                                if let Some(bucket) = histories.get(&(ch.dest, ch.path.clone())) {
                                    history::archive(
                                        journal,
                                        bucket,
                                        history::Origin::Sync,
                                        previous,
                                    )?;
                                }
                                Ok(())
                            },
                        )
                    })
                    .and_then(|_| match &ch.retire_checksum {
                        Some(hash) => device.retire_checksum(&ch.path, hash),
                        None => Ok(()),
                    })
                {
                    return Err(format!(
                        "Sync stopped on {target}. {e} Some files may have copied. Compare again. Previous files are backed up in {}.",
                        dir.display()
                    ));
                }
            }
            if changes.iter().any(|ch| ch.old.is_some()) {
                pair.backup = Some(dir.display().to_string())
            }
        }
        for root in roots.into_iter().flatten() {
            crate::volumes::check_reviewed_root(root)?;
        }
        tracker.publish(&pair,&mut sides).map_err(|e|format!(
            "Couldn’t update remembered saves. {e} Some files may already have copied. Compare again."
        ))?;
    }
    Ok(pair)
}

/// Exercise actual profile and save resolution against the opt-in C++ receiver.
#[cfg(test)]
pub(super) fn profile_interop(device: Device, root: &Path, backup: &Path) -> Device {
    let dir = root.join("_aura/profiles");
    fs::create_dir_all(&dir).unwrap();
    let m = default_profiles_manifest();
    fs::write(root.join(PROFILES_MANIFEST_REL), json(&m).unwrap()).unwrap();
    let mut rom = vec![0; 512];
    rom[12..16].copy_from_slice(b"AMCE");
    fs::write(root.join("Root Game.nds"), rom).unwrap();
    let mut side = Side::open(device).unwrap();
    assert_eq!(side.people().unwrap().len(), 1);
    let list = roms(&mut side.d).unwrap();
    assert!(list.values().flatten().any(|p| p == "Root Game.nds"));
    let mut guest = default_owner_profile();
    guest.display_name = "Sky".into();
    guest.avatar_id = 3;
    guest.pin_combo = "ABAB".into();
    let mut changes = vec![];
    let dst = side.merge("", &guest, false, 0, &mut changes).unwrap();
    assert!(!dst.is_owner && dst.pin_combo.is_empty());
    assert_eq!(changes.len(), 2);
    for change in changes {
        side.d
            .replace(&change.path, change.old.as_deref(), &change.data, backup)
            .unwrap();
    }
    let mut side = Side::open(side.d).unwrap();
    assert_eq!(side.people().unwrap().len(), 2);
    let texture = portrait::fixture();
    let path = format!("_aura/p/{}/portrait.bin", dst.uid8);
    let data = texture.encode(&dst).unwrap();
    side.d.replace(&path, None, &data, backup).unwrap();
    assert!(portrait::read(&mut side.d, &dst).as_ref() == Some(&texture));
    let personal = Portrait {
        set: 255,
        ..texture
    };
    side.d
        .replace(
            &path,
            Some(&sha256_hex(&data)),
            &personal.encode(&dst).unwrap(),
            backup,
        )
        .unwrap();
    assert!(portrait::read(&mut side.d, &dst).as_ref() == Some(&personal));
    assert_eq!(fs::read(backup.join(path)).unwrap(), data);
    let missing = save(&mut side.d, &dst, "AMCE", "Root Game.nds").unwrap();
    assert!(missing.bytes.is_none());
    side.d
        .replace(&missing.path, None, b"test guest", backup)
        .unwrap();
    let copied = save(&mut side.d, &dst, "AMCE", "Root Game.nds").unwrap();
    assert_eq!(copied.bytes.unwrap(), b"test guest");
    assert_eq!(
        fs::read(root.join("Root Game.sav")).unwrap(),
        vec![42; 47500]
    );
    side.d
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn put(root: &Path, path: &str, data: &[u8]) {
        let f = root.join(path);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, data).unwrap();
    }
    pub(super) fn connection(root: &Path) -> Connection {
        let a = root.join("console");
        let b = root.join("flash");
        fs::create_dir_all(a.join("Nintendo 3DS/00000000000000000000000000000000")).unwrap();
        for dir in [&a, &b] {
            let mut m = default_profiles_manifest();
            m.profiles[0].display_name = if dir == &a { "Sky" } else { "Jun" }.into();
            m.profiles[0].pin_combo = if dir == &a { "ABAB" } else { "XYXY" }.into();
            put(dir, PROFILES_MANIFEST_REL, &json(&m).unwrap());
            put(dir,"_aura/p/owner001/playtime.json",br#"{"schemaVersion":1,"uid8":"owner001","entries":[{"id":"AMCE","playMinutes":3,"playCount":1}]}"#);
            for (f, code) in [("First", "AMCE"), ("Second", "ABCD")] {
                let mut rom = vec![0; 512];
                rom[12..16].copy_from_slice(code.as_bytes());
                let folder = if dir == &a { "Games" } else { "roms/nds" };
                put(dir, &format!("{folder}/{f}.nds"), &rom);
                put(
                    dir,
                    &format!("{folder}/{f}.sav"),
                    if dir == &a { b"aura" } else { b"lite" },
                );
            }
        }
        put(&b, "_picoboot.nds", b"loader");
        Connection {
            aura: a.display().to_string(),
            lite: b.display().to_string(),
            wifi: false,
            pairing_key: String::new(),
        }
    }
    pub(super) fn select() -> Selection {
        Selection {
            aura: "owner001".into(),
            lite: "owner001".into(),
            identity: "keep".into(),
            games: true,
            preferences: false,
            portrait: None,
        }
    }
    fn approval(pair: Pair) -> Approval {
        Approval {
            token: pair.token,
            choices: BTreeMap::from([("AMCE".into(), "aura".into())]),
            tracked: None,
        }
    }
    #[test]
    fn wifi_requires_secure_key_before_opening_a_connection() {
        let t = tempfile::tempdir().unwrap();
        let mut c = connection(t.path());
        c.wifi = true;
        assert!(run(c, None, None, t.path())
            .err()
            .unwrap()
            .contains("pairing key"));
    }
    #[test]
    fn mutable_saves_tolerate_stale_checksums_but_preserve_recovery_evidence() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let root = Path::new(&c.lite);
        let sidecar = "roms/nds/First.sav.sha256";
        let stale = serde_json::json!({"sizeBytes":4,"sha256":sha256_hex(b"prev")}).to_string();
        put(root, sidecar, stale.as_bytes());
        let preview = run(c.clone(), Some(select()), None, t.path()).unwrap();
        run(c.clone(), Some(select()), Some(approval(preview)), t.path()).unwrap();
        assert!(!root.join(sidecar).exists());
        put(root, "roms/nds/First.sav", b"game");
        run(c.clone(), Some(select()), None, t.path()).unwrap();
        put(
            root,
            "roms/nds/First.sav.sha256.lens-part",
            stale.as_bytes(),
        );
        assert!(run(c.clone(), Some(select()), None, t.path()).is_err());
        fs::remove_file(root.join("roms/nds/First.sav.sha256.lens-part")).unwrap();
        put(root, "roms/nds/First.sav.part.sha256", stale.as_bytes());
        assert!(run(c.clone(), Some(select()), None, t.path()).is_err());
        assert_eq!(fs::read(root.join("roms/nds/First.sav")).unwrap(), b"game");
    }
    #[test]
    fn legacy_locations_are_never_shadowed_by_sync() {
        let t = tempfile::tempdir().unwrap();
        let mut d = Device::Local(t.path().into());
        let mut p = default_owner_profile();
        let rom = "roms/nds/First.nds";
        put(t.path(), "roms/nds/saves/First.sav", b"old");
        assert!(save(&mut d, &p, "AMCE", rom)
            .err()
            .unwrap()
            .contains("saves/"));
        p.is_owner = false;
        p.uid8 = "kid".into();
        let legacy = enumerate_legacy_crc8_ds_sav_rel_paths(&p.uid8, "AMCE", rom).unwrap();
        put(t.path(), &legacy[0], b"prior");
        assert!(save(&mut d, &p, "AMCE", rom)
            .err()
            .unwrap()
            .contains("older"));
    }
    #[test]
    fn metadata_only_sync_links_rom_paths_without_touching_saves() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        put(Path::new(&c.lite), "_aura/p/owner001/playtime.json",br#"{"schemaVersion":1,"uid8":"owner001","entries":[{"id":"fat:/roms/nds/First.nds","playMinutes":3,"playCount":1}]}"#);
        put(Path::new(&c.lite), "roms/nds/First.sav.part", b"incomplete");
        let p = run(
            c,
            Some(Selection {
                games: false,
                ..select()
            }),
            None,
            t.path(),
        )
        .unwrap();
        assert_eq!(p.aliases[1]["roms/nds/first.nds"], "AMCE");
        assert!(p.games.is_empty());
    }
    #[test]
    fn rejects_new_card_at_same_mount_even_with_identical_data() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let plan = run(c.clone(), Some(select()), None, t.path()).unwrap();
        fs::rename(&c.lite, t.path().join("first")).unwrap();
        let other = connection(t.path());
        // The stale selection must fail even at preview. Re-inspection authorizes
        // a fresh preview without making the old approval valid again.
        assert!(run(other.clone(), None, None, t.path()).is_err());
        let replacement = aura_lens_core::inspect::inspect_card(Path::new(&other.lite)).unwrap();
        crate::volumes::bind_report(&replacement).unwrap();
        let _fresh = run(other, None, None, t.path()).unwrap();
        assert!(run(c.clone(), Some(select()), Some(approval(plan)), t.path()).is_err());
        assert_eq!(
            fs::read(Path::new(&c.lite).join("roms/nds/First.sav")).unwrap(),
            b"lite"
        );
    }
    #[test]
    fn explicit_choices_only_and_no_activity_rewrite() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let root = Path::new(&c.lite);
        let preview = run(c.clone(), Some(select()), None, t.path()).unwrap();
        assert_eq!(preview.games.len(), 2);
        assert_eq!(preview.players[1].playtime[0].play_minutes, 3);
        assert_eq!(fs::read(root.join("roms/nds/First.sav")).unwrap(), b"lite");
        let result = run(c.clone(), Some(select()), Some(approval(preview)), t.path()).unwrap();
        assert_eq!(fs::read(root.join("roms/nds/First.sav")).unwrap(), b"aura");
        assert_eq!(fs::read(root.join("roms/nds/Second.sav")).unwrap(), b"lite");
        assert_eq!(
            fs::read(Path::new(&result.backup.unwrap()).join("Aura Lite/roms/nds/First.sav"))
                .unwrap(),
            b"lite"
        );
        let after = run(c.clone(), Some(select()), None, t.path()).unwrap();
        assert_eq!(after.players[1].playtime[0].play_minutes, 3);
        assert!(after.games.iter().any(|g| g.code == "AMCE" && g.same));
        assert!(run(c.clone(), Some(select()), Some(approval(after)), t.path()).is_err());
    }
    #[test]
    fn new_guest_keeps_owner_pin_and_saves_separate() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let s = Selection {
            identity: "aura".into(),
            lite: String::new(),
            ..select()
        };
        let preview = run(c.clone(), Some(s.clone()), None, t.path()).unwrap();
        let guest = preview.players[1].uid.clone();
        run(c.clone(), Some(s), Some(approval(preview)), t.path()).unwrap();
        let root = Path::new(&c.lite);
        let m =
            parse_profiles_manifest(&fs::read_to_string(root.join(PROFILES_MANIFEST_REL)).unwrap())
                .unwrap();
        assert_eq!(m.profiles[0].pin_combo, "XYXY");
        assert_eq!(m.profiles[1].display_name, "Sky");
        assert!(!m.profiles[1].is_owner && m.profiles[1].pin_combo.is_empty());
        assert_eq!(m.active_uid, "owner001");
        let save =
            resolve_effective_ds_sav_rel_path(false, &guest, "AMCE", "roms/nds/First.nds").unwrap();
        assert_eq!(fs::read(root.join(save)).unwrap(), b"aura");
        assert_eq!(fs::read(root.join("roms/nds/First.sav")).unwrap(), b"lite");
    }
    #[test]
    fn blocks_changed_source_wrong_player_same_card_and_journals() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let plan = run(c.clone(), Some(select()), None, t.path()).unwrap();
        put(a, "Games/First.sav", b"newer");
        assert!(run(c.clone(), Some(select()), Some(approval(plan)), t.path()).is_err());
        assert!(run(
            Connection {
                lite: c.aura.clone(),
                ..c.clone()
            },
            None,
            None,
            t.path()
        )
        .is_err());
        assert!(run(
            c.clone(),
            Some(Selection {
                aura: "other001".into(),
                ..select()
            }),
            None,
            t.path()
        )
        .is_err());
        put(a, PROFILE_SWAP_JOURNAL_REL, b"pending");
        assert!(run(c.clone(), None, None, t.path()).is_err());
    }
    #[test]
    fn skips_region_or_revision_mismatches_and_duplicates() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let mut rom = fs::read(a.join("Games/First.nds")).unwrap();
        rom[30] = 1;
        put(a, "Games/First.nds", &rom);
        put(
            a,
            "Games/Duplicate.nds",
            &fs::read(a.join("Games/Second.nds")).unwrap(),
        );
        assert!(run(c, Some(select()), None, t.path())
            .unwrap()
            .games
            .is_empty());
    }
    #[test]
    #[ignore = "read-only check against a mounted 3DS"]
    fn mounted_pair() {
        let t = tempfile::tempdir().unwrap();
        let mut c = connection(t.path());
        c.aura = std::env::var("LENS_READ_ONLY_CARD").unwrap();
        let pair = run(c, None, None, t.path()).unwrap();
        println!("{} console profiles", pair.aura.len());
    }
}
