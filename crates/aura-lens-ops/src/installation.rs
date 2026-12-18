//! Local installation observations. Neither a transfer nor a receipt authorizes a write.
//! No full paths, pairing data, raw console identifiers or server replies in this journal.
use crate::{
    aura_version::{NativeStatus, receipt},
    console_saves::linked::Device,
};
use aura_lens_core::{sha256_hex, verify::resolve_confined_card_path};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, String>;
const LIMIT: usize = 250;
const LOG: &str = "software-history-v1.json";
const ERROR: &str = "Installation history is unavailable. Check storage on your Mac.";
static LOCK: Mutex<()> = Mutex::new(());
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Card,
    Air,
    Web,
    Console,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Aura,
    Homebrew,
    Cia,
    Ds,
    Setup,
    Launcher,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Delivered,
    Copied,
    Restart,
    Recovery,
    Running,
    Unconfirmed,
    Detected,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    at: u64,
    changed: u64,
    scope: String,
    kind: Kind,
    route: Route,
    phase: Phase,
    name: String,
    version: String,
    build: Option<u16>,
    sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    payload: String,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn short(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(96).collect()
}
pub(crate) fn console_scope(id: &str) -> String {
    sha256_hex(format!("console-v1:{id}").as_bytes())
}
pub fn local_scope(root: &Path) -> String {
    if let Ok(id) = Device::Local(root.into()).console_id() {
        return console_scope(&id);
    }
    aura_lens_core::inspect::root_token(root)
        .map(|token| {
            let id = token
                .split_once('.')
                .map(|(_, scope)| scope)
                .unwrap_or(&token);
            sha256_hex(format!("card-v1:{id}").as_bytes())
        })
        .unwrap_or_default()
}
impl Event {
    pub fn new(
        scope: String,
        kind: Kind,
        route: Route,
        phase: Phase,
        name: &str,
        version: &str,
        hash: &str,
    ) -> Self {
        let at = now();
        Self {
            at,
            changed: at,
            scope,
            kind,
            route,
            phase,
            name: if kind == Kind::Homebrew
                && !name.starts_with('/')
                && name.matches('/').count() == 1
            {
                short(name)
            } else {
                short(name.rsplit(['/', '\\']).next().unwrap_or_default())
            },
            version: short(version.rsplit(['/', '\\']).next().unwrap_or_default()),
            build: None,
            sha256: hash.to_lowercase(),
            payload: String::new(),
        }
    }
    pub fn aura(scope: String, route: Route, package: &[u8]) -> Option<Self> {
        let body = package.get(512..)?;
        let build = crate::aura_version::cia_build(body)?;
        if !package.starts_with(b"AURADEV1") || package[16..18] != build.to_le_bytes() {
            return None;
        }
        let mut row = Self::new(
            scope,
            Kind::Aura,
            route,
            Phase::Delivered,
            "Aura",
            "",
            &sha256_hex(package),
        );
        row.payload = sha256_hex(body);
        row.build = Some(build);
        Some(row)
    }
    pub fn uncertain(mut self) -> Self {
        self.phase = Phase::Unconfirmed;
        self
    }
    fn valid(&self) -> bool {
        [&self.scope, &self.payload, &self.sha256]
            .iter()
            .all(|s| s.is_empty() || hex(s))
            && self.name == short(&self.name)
            && self.version == short(&self.version)
            && self.build != Some(0)
    }
}

fn read_log(dir: &Path) -> Result<Vec<Event>> {
    let path = dir.join(LOG);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Ok(m) if m.is_file() && m.len() <= 524288 => (),
        _ => return Err(ERROR.into()),
    }
    let file = fs::File::open(path).map_err(|_| ERROR)?;
    let rows: Vec<Event> = serde_json::from_reader(file.take(524289)).map_err(|_| ERROR)?;
    if rows.len() > LIMIT || !rows.iter().all(Event::valid) {
        return Err(ERROR.into());
    }
    Ok(rows)
}
fn edit(dir: &Path, change: impl FnOnce(&mut Vec<Event>)) -> Result<()> {
    let _guard = LOCK.lock().map_err(|_| ERROR)?;
    let mut rows = read_log(dir)?;
    let before = rows.clone();
    change(&mut rows);
    rows.truncate(LIMIT);
    if before == rows {
        return Ok(());
    }
    if !rows.iter().all(Event::valid) {
        return Err(ERROR.into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| ERROR)?;
    serde_json::to_writer(&mut temp, &rows).map_err(|_| ERROR)?;
    temp.flush()
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| ERROR)?;
    temp.persist(dir.join(LOG)).map_err(|_| ERROR)?;
    Ok(())
}
pub fn history(dir: &Path) -> Result<Vec<Event>> {
    let _guard = LOCK.lock().map_err(|_| ERROR)?;
    read_log(dir)
}
pub fn clear(dir: &Path) -> Result<()> {
    let _guard = LOCK.lock().map_err(|_| ERROR)?;
    match fs::remove_file(dir.join(LOG)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(ERROR.into()),
    }
}
pub fn append(dir: &Path, event: Event) -> Result<()> {
    edit(dir, |rows| rows.insert(0, event))
}

#[derive(Default)]
pub struct Observation {
    pub scope: String,
    status: Option<NativeStatus>,
    push: Option<(Kind, String)>,
    installed: Option<(Route, u16, String)>,
}
fn delivery(data: &[u8]) -> Option<(Kind, String)> {
    if data.len() != 33 {
        return None;
    }
    let kind = match data[0] {
        1 => Kind::Cia,
        2 => Kind::Ds,
        7 => Kind::Aura,
        _ => return None,
    };
    Some((kind, data[1..].iter().map(|b| format!("{b:02x}")).collect()))
}
fn installed(data: &[u8]) -> Option<(Route, u16, String)> {
    let row = std::str::from_utf8(data)
        .ok()?
        .trim_end_matches('\0')
        .strip_suffix('\n')?;
    let mut fields = row.split(' ');
    let route = match fields.next()? {
        "card" => Route::Card,
        "air" => Route::Air,
        "web" => Route::Web,
        _ => return None,
    };
    let build = fields.next()?.parse::<u16>().ok()?;
    let digest = fields.next()?;
    if build == 0 || !hex(digest) || fields.next().is_some() {
        return None;
    }
    Some((route, build, digest.to_ascii_lowercase()))
}
pub fn local(root: &Path) -> Observation {
    fn bounded(root: &Path, name: &str, max: u64) -> Option<Vec<u8>> {
        let p = resolve_confined_card_path(root, name).ok()?;
        let m = fs::symlink_metadata(&p).ok()?;
        if !m.is_file() || m.len() > max {
            return None;
        }
        let mut raw = vec![];
        fs::File::open(p)
            .ok()?
            .take(max + 1)
            .read_to_end(&mut raw)
            .ok()?;
        (raw.len() as u64 == m.len()).then_some(raw)
    }
    Observation {
        scope: local_scope(root),
        status: receipt(root),
        push: bounded(root, "_aura/update/last-push.bin", 33).and_then(|b| delivery(&b)),
        installed: bounded(root, "_aura/update/last-install.txt", 80).and_then(|b| installed(&b)),
    }
}
pub(crate) fn remote(
    id: Option<String>,
    build: Option<u16>,
    data: Option<[u8; 113]>,
) -> Observation {
    Observation {
        scope: id.as_deref().map(console_scope).unwrap_or_default(),
        status: build.filter(|&b| b > 0).map(|b| NativeStatus {
            state: "running",
            build: b,
            target: b,
        }),
        push: data.as_ref().and_then(|b| delivery(&b[..33])),
        installed: data.as_ref().and_then(|b| installed(&b[33..])),
    }
}
pub fn observe(dir: &Path, obs: Observation) -> Result<()> {
    if obs.scope.is_empty() {
        return Ok(());
    }
    edit(dir, |rows| {
        // A digest proves the receiver committed these bytes at least once.
        // Never retry automatically, remove a queue marker, or infer a CIA installation.
        if let Some((kind, hash)) = obs.push
            && let Some(row) = rows.iter_mut().find(|r| {
                r.scope == obs.scope && r.kind == kind && r.route == Route::Air && r.sha256 == hash
            })
            && row.phase == Phase::Unconfirmed
        {
            // The console retains one receipt without a transaction number. A
            // duplicate may belong to an earlier attempt with identical bytes.
            row.phase = Phase::Detected;
            row.changed = now();
        }
        let Some(n) = obs.status else { return };
        let phase = match n.state {
            "running" => Phase::Running,
            "restart" => Phase::Restart,
            "recovery" => Phase::Recovery,
            _ => return,
        };
        let proof = obs.installed.filter(|(_, build, _)| *build == n.target);
        let matching = rows.iter_mut().find(|r| {
            r.kind == Kind::Aura
                && r.scope == obs.scope
                && r.build == Some(n.target)
                && !(r.phase == Phase::Running && phase != Phase::Running)
                && proof.as_ref().is_none_or(|(route, _, hash)| {
                    r.route == *route && (r.payload == *hash || r.sha256 == *hash)
                })
        });
        if let Some(row) = matching {
            if row.phase != phase {
                row.phase = phase;
                row.changed = now();
            }
        } else {
            let (route, _, digest) = proof.unwrap_or((Route::Console, n.target, String::new()));
            let mut row = Event::new(obs.scope, Kind::Aura, route, phase, "Aura", "", &digest);
            row.build = Some(n.target);
            rows.insert(0, row);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_matching_receipt_on_the_same_console_advances_a_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let mut bytes = [0; 113];
        bytes[0] = 1;
        bytes[1..33].fill(42);
        let scope = console_scope("first");
        let event = Event::new(
            scope,
            Kind::Cia,
            Route::Air,
            Phase::Unconfirmed,
            "/private/Game.cia",
            "",
            "2a".repeat(32).as_str(),
        );
        append(d, event.clone()).unwrap();
        observe(d, remote(Some("second".into()), None, Some(bytes))).unwrap();
        bytes[0] = 2;
        observe(d, remote(Some("first".into()), None, Some(bytes))).unwrap();
        assert_eq!(history(d).unwrap(), vec![event.clone()]);
        bytes[0] = 1;
        observe(d, remote(Some("first".into()), None, Some(bytes))).unwrap();
        let rows = history(d).unwrap();
        assert_eq!(rows[0].phase, Phase::Detected);
        assert_eq!(rows[0].name, "Game.cia");
        assert!(!fs::read_to_string(d.join(LOG)).unwrap().contains("first"));
        assert!(delivery(&bytes[..32]).is_none());
        assert!(installed(b"card 0 malformed\n").is_none());
    }
    #[test]
    fn card_and_air_reconcile_one_signed_install() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let u = d.join("_aura/update");
        fs::create_dir_all(&u).unwrap();
        fs::create_dir_all(d.join("Nintendo 3DS").join("a".repeat(32))).unwrap();
        let id = Device::Local(d.into()).console_id().unwrap();
        let pkg = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/ds/Aura.aup"))
            .unwrap();
        let event = Event::aura(local_scope(d), Route::Air, &pkg).unwrap();
        let build = event.build.unwrap();
        let raw = format!("air {build} {}\n", event.payload);
        assert_eq!(event.sha256, sha256_hex(&pkg));
        append(d, event).unwrap();
        fs::write(u.join("last-install.txt"), &raw).unwrap();
        fs::write(
            u.join("status.txt"),
            format!("AURADEV1 restart 1 {build}\n"),
        )
        .unwrap();
        observe(d, local(d)).unwrap();
        assert_eq!(history(d).unwrap()[0].phase, Phase::Restart);
        let mut wire = [0; 113];
        wire[33..33 + raw.len()].copy_from_slice(raw.as_bytes());
        for _ in 0..2 {
            observe(d, remote(Some(id.clone()), Some(build), Some(wire))).unwrap()
        }
        let rows = history(d).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].phase, Phase::Running);
        assert_eq!(rows[0].route, Route::Air);
        fs::write(
            u.join("last-install.txt"),
            format!("web {build} {}\n", "34".repeat(32)),
        )
        .unwrap();
        fs::write(
            u.join("status.txt"),
            format!("AURADEV1 running {build} {build}\n"),
        )
        .unwrap();
        observe(d, local(d)).unwrap();
        let rows = history(d).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].route, Route::Web);
        clear(d).unwrap();
        assert!(history(d).unwrap().is_empty());
        assert!(u.join("status.txt").exists());
    }
    #[test]
    fn journal_keeps_latest_and_refuses_damaged_history() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        edit(d, |rows| {
            for i in 0..LIMIT + 2 {
                rows.insert(
                    0,
                    Event::new(
                        String::new(),
                        Kind::Ds,
                        Route::Card,
                        Phase::Copied,
                        &i.to_string(),
                        "",
                        "",
                    ),
                );
            }
        })
        .unwrap();
        let rows = history(d).unwrap();
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows.last().unwrap().name, "2");
        fs::write(d.join(LOG), b"broken").unwrap();
        assert!(append(d, rows[0].clone()).is_err());
        assert_eq!(fs::read(d.join(LOG)).unwrap(), b"broken");
    }
}
