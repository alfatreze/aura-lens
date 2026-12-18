//! Mac-only common save fingerprints. Never select by date or write from a suggestion.
use super::*;
use std::io::{Read, Write};
use std::path::PathBuf;

const LIMIT: u64 = 2 * 1024 * 1024;
const INVALID: &str =
    "The saved sync history could not be verified. Compare profiles without saves.";
const CHANGED: &str = "Save history changed. Compare the games again.";

// inspect::root_token appends a UUID digest only for real mounted volumes.
// Device numbers, folder paths, IPs, and card labels are not durable IDs.
pub(super) fn volume_id(token: &str) -> Option<String> {
    let (mount, uuid) = token.split_once('.')?;
    let (dev, ino) = mount.split_once('-')?;
    if ![dev, ino, uuid]
        .iter()
        .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_hexdigit()))
        || uuid.len() != 16
        || uuid == "0000000000000000"
    {
        return None;
    }
    Some(uuid.to_ascii_lowercase())
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Baseline {
    digest: String,
    size: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    synced_at: Option<u64>,
}

type Records = BTreeMap<String, Baseline>;

struct Observation {
    binding: String,
    available: [Option<Baseline>; 2],
}

#[derive(Default)]
pub(super) struct Tracker {
    scope: Option<String>,
    file: Option<PathBuf>,
    seal: Option<String>,
    records: Records,
    seen: BTreeMap<String, Observation>,
    verify: Vec<(String, Baseline)>,
    dirty: bool,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= LIMIT => {}
        _ => return Err(INVALID.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    Ok(Some(bytes))
}

impl Tracker {
    pub(super) fn open(
        journal: &Path,
        console: &str,
        volume: Option<String>,
        players: [&UserProfile; 2],
    ) -> Result<Self> {
        let Some(volume) = volume else {
            return Ok(Self::default());
        };
        if !super::super::hex(console, 32) || console.bytes().all(|c| c == b'0') {
            return Ok(Self::default());
        }
        let pair = sha256_hex(&json(&(
            console,
            volume,
            players.map(|p| (&p.uid8, p.is_owner)),
        ))?);
        let path = journal.join(format!("ds-saves-v1-{pair}.json"));
        let bytes = read(&path)?;
        let records = match &bytes {
            None => Records::new(),
            Some(data) => serde_json::from_slice::<Records>(data).map_err(|_| INVALID)?,
        };
        if !records.iter().all(|(key, v)| {
            is_strict_hex64(key)
                && is_strict_hex64(&v.digest)
                && (1..=SAVE).contains(&(v.size as u64))
        }) {
            return Err(INVALID.into());
        }
        Ok(Self {
            scope: Some(pair),
            file: Some(path),
            seal: fingerprint(&bytes),
            records,
            ..Default::default()
        })
    }

    pub(super) fn seal(&self) -> (&Option<String>, &Option<String>) {
        (&self.scope, &self.seal)
    }

    // Bind both canonical game locations and resolved save destinations. A
    // rearranged card or a different ROM revision requires a fresh opt-in.
    pub(super) fn observe(
        &mut self,
        game: &mut Game,
        revision: &str,
        files: [&SaveFile; 2],
        hashes: [Option<String>; 2],
    ) -> Result<()> {
        let binding = sha256_hex(&json(&(
            &self.scope,
            revision,
            files.map(|f| (&f.rom, &f.path)),
        ))?);
        let old = self.records.get(&binding);
        let [a, b] = [game.aura_size, game.lite_size];
        game.tracked = old.is_some();
        game.last_sync = old.and_then(|record| record.synced_at);
        game.trackable = self.file.is_some() && files.iter().all(|f| !f.legacy);
        game.state = match (a, b) {
            (0, 0) => "missing",
            (_, 0) => "only_aura",
            (0, _) => "only_lite",
            _ if game.same => "same",
            _ if a != b || old.is_some_and(|p| p.size != a) => "size_mismatch",
            _ if !game.trackable || old.is_none() => "unknown",
            _ => {
                let prior = old.expect("baseline checked");
                match (
                    hashes[0].as_ref() == Some(&prior.digest),
                    hashes[1].as_ref() == Some(&prior.digest),
                ) {
                    (false, true) => {
                        game.suggested = Some("aura".into());
                        "aura_changed"
                    }
                    (true, false) => {
                        game.suggested = Some("lite".into());
                        "lite_changed"
                    }
                    _ => "conflict",
                }
            }
        }
        .into();
        let [x, y] = hashes;
        self.seen.insert(
            game.code.clone(),
            Observation {
                binding,
                available: [
                    x.map(|digest| Baseline {
                        digest,
                        size: a,
                        synced_at: None,
                    }),
                    y.map(|digest| Baseline {
                        digest,
                        size: b,
                        synced_at: None,
                    }),
                ],
            },
        );
        Ok(())
    }

    // Build the proposed history before the first write. Unresolved games can
    // keep their prior baseline, but skipped games can never acquire a new one.
    pub(super) fn plan(&mut self, games: &[Game], approval: &Approval) -> Result<()> {
        let Some(tracked) = &approval.tracked else {
            return Ok(());
        };
        let mut requested = tracked.iter().collect::<BTreeSet<_>>();
        if requested.len() != tracked.len() {
            return Err("Duplicate tracking selection.".into());
        }
        for game in games {
            let item = &self.seen[&game.code];
            if !requested.remove(&game.code) {
                self.dirty |= self.records.remove(&item.binding).is_some();
                continue;
            }
            if !game.trackable {
                if game.tracked {
                    continue;
                }
                return Err(
                    "Cannot remember this save without a verified card, game and player pair."
                        .into(),
                );
            }
            let source = match approval.choices.get(&game.code).map(String::as_str) {
                Some("aura") => 0,
                Some("lite") => 1,
                None if game.same => 0,
                None if game.tracked => continue,
                _ => return Err("Choose a save to copy before remembering the game.".into()),
            };
            let mut baseline = item.available[source]
                .clone()
                .ok_or("Missing source save.")?;
            // Matching bytes were just read from both devices. A transfer
            // also needs read-back before its timestamp may be published.
            let known = self.records.get(&item.binding).is_some_and(|prior| {
                prior.digest == baseline.digest && prior.size == baseline.size
            });
            if !game.same || !known {
                self.verify.push((game.code.clone(), baseline.clone()));
            }
            baseline.synced_at = Some(history::now_ms()?);
            self.records.insert(item.binding.clone(), baseline);
            self.dirty = true;
        }
        if !requested.is_empty() {
            return Err("Choose only games from this comparison.".into());
        }
        if self.dirty && json(&self.records)?.len() as u64 > LIMIT {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn publish(&self, pair: &Pair, sides: &mut [Side; 2]) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let path = self.file.as_ref().ok_or(INVALID)?;
        if sides[0].d.console_id()? != pair.scope {
            return Err(CHANGED.into());
        }
        // The current profile list can legitimately differ from the preview
        // after a name/avatar merge. Ownership and the two UIDs must not.
        for (side, player) in sides.iter_mut().zip(&pair.players) {
            let raw = side.d.get(PROFILES_MANIFEST_REL, SMALL)?.ok_or(CHANGED)?;
            let manifest = parse_profiles_manifest(text(&raw)?).map_err(|_| CHANGED)?;
            if !manifest
                .profiles
                .iter()
                .any(|p| p.uid8 == player.uid && p.is_owner == player.owner)
            {
                return Err(CHANGED.into());
            }
        }
        for (code, baseline) in &self.verify {
            let game = pair.games.iter().find(|g| &g.code == code).ok_or(CHANGED)?;
            for (side, path) in sides.iter_mut().zip([&game.aura, &game.lite]) {
                let current = side.d.get(path, SAVE)?.ok_or(CHANGED)?;
                if current.len() != baseline.size || sha256_hex(&current) != baseline.digest {
                    return Err(CHANGED.into());
                }
            }
        }
        let data = json(&self.records)?;
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(INVALID)?).map_err(|_| INVALID)?;
        tmp.write_all(&data)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| INVALID)?;
        if fingerprint(&read(path)?) != self.seal {
            return Err(CHANGED.into());
        }
        tmp.persist(path).map_err(|_| INVALID)?;
        Ok(())
    }
}
