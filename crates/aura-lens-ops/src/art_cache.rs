//! Downloaded Mac artwork only. No operation accepts a user path or traverses
//! a card, the package cache, custom artwork or recovery directories.
use aura_lens_core::sha256_hex;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};
type Result<T> = std::result::Result<T, String>;
const MIB: u64 = 1 << 20;
const DEFAULT_MB: u64 = 256;
const LIMITS: [u64; 5] = [64, 128, 256, 512, 1024];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    GameTdb,
    Wikipedia,
    NintendoLife,
    Eshop,
    Libretro,
    Legacy,
}
use Source::*;
const SOURCES: [Source; 6] = [GameTdb, Wikipedia, NintendoLife, Eshop, Libretro, Legacy];
// Do not recurse into unknown subdirectories or treat arbitrary downloads as art.
const DIRS: [(Source, &str); 7] = [
    (GameTdb, "display-covers-v1/ds"),
    (GameTdb, "display-covers-v1/3ds"),
    (Wikipedia, "previews-v1/wiki"),
    (NintendoLife, "previews-v1/life"),
    (Eshop, "previews-v1/shop"),
    (Libretro, "previews-v1/libretro"),
    (Legacy, "previews-v1"),
];

fn managed(source: Source, name: &str) -> bool {
    if source == GameTdb {
        let Some(key) = name
            .strip_suffix(".jpg")
            .or_else(|| name.strip_suffix(".miss"))
        else {
            return false;
        };
        return key.len() == 4
            && key
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    }
    let key = name.strip_suffix(".miss").unwrap_or(name);
    key.len() == 64
        && key
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

#[derive(Clone, Debug)]
pub struct ArtCache {
    downloads: PathBuf,
    preferences: PathBuf,
}
#[derive(Serialize, Default, Debug)]
pub struct Summary {
    bytes: u64,
    files: u64,
    misses: u64,
    limit_mb: u64,
    groups: Vec<Group>,
}
#[derive(Serialize, Debug)]
struct Group {
    source: Source,
    bytes: u64,
    files: u64,
    misses: u64,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Limit { mb: u64 },
    Clear { source: Source },
    ClearAll {},
    Retry { source: Source },
}
#[derive(Debug)]
struct Record {
    source: Source,
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
    miss: bool,
}

fn regular(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return false;
        }
    }
    m.is_file()
}

fn directory(path: &Path, create: bool) -> Result<bool> {
    if create
        && let Err(e) = fs::create_dir(path)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err("Could not create artwork storage.".into());
    }
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound && !create => Ok(false),
        _ => Err("Check for a linked or blocked artwork cache folder.".into()),
    }
}
fn checked_dir(root: &Path, rel: &str, create: bool) -> Result<Option<PathBuf>> {
    let mut path = root.to_path_buf();
    if !directory(&path, false)? {
        return Err("The cache folder is unavailable.".into());
    }
    for component in rel.split('/') {
        path.push(component);
        if !directory(&path, create)? {
            return Ok(None);
        }
    }
    Ok(Some(path))
}

fn read_small(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !regular(&meta) || meta.len() == 0 || meta.len() > limit {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    let mut contents = vec![];
    options
        .open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut contents)
        .ok()?;
    (contents.len() as u64 == meta.len()).then_some(contents)
}

fn replace(path: &Path, data: &[u8]) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if regular(&m) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        _ => return Err("The cache file is linked or inaccessible.".into()),
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    tmp.write_all(data).map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

// The advisory lock serializes independent Lens processes. Memoize the byte
// count until a directory timestamp changes to avoid re-scanning every cover.
#[derive(Default)]
struct Usage {
    root: PathBuf,
    bytes: u64,
    stamps: Vec<Option<SystemTime>>,
}
static USAGE: Mutex<Option<Usage>> = Mutex::new(None);
#[derive(Default, Serialize, Deserialize)]
struct Settings {
    limit_mb: u64,
    generation: u64,
}

impl ArtCache {
    pub fn new(downloads: PathBuf, journal: PathBuf) -> Self {
        Self {
            downloads,
            preferences: journal.join("artwork-cache"),
        }
    }
    fn lock(&self) -> Result<File> {
        if !directory(self.preferences.parent().unwrap(), false)? {
            return Err("Lens data folder missing.".into());
        }
        directory(&self.preferences, true)?;
        let path = self.preferences.join("usage.lock");
        if fs::symlink_metadata(&path).is_ok_and(|m| !regular(&m)) {
            return Err("Invalid cache lock.".into());
        }
        let mut options = File::options();
        options.read(true).write(true).truncate(false).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
        }
        let lock = options.open(path).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        Ok(lock)
    }
    fn settings(&self) -> Result<Settings> {
        let path = self.preferences.join("policy.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Settings {
                limit_mb: DEFAULT_MB,
                generation: 0,
            }),
            _ => read_small(&path, 512)
                .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
                .filter(|s| LIMITS.contains(&s.limit_mb))
                .ok_or_else(|| "Check the artwork storage settings.".into()),
        }
    }
    fn scan(&self) -> Result<Vec<Record>> {
        let mut entries = vec![];
        for (source, rel) in DIRS {
            let Some(dir) = checked_dir(&self.downloads, rel, false)? else {
                continue;
            };
            for file in fs::read_dir(dir).map_err(|e| e.to_string())? {
                let file = file.map_err(|e| e.to_string())?;
                let name = file.file_name();
                let Some(name) = name.to_str().filter(|n| managed(source, n)) else {
                    continue;
                };
                let meta = fs::symlink_metadata(file.path()).map_err(|e| e.to_string())?;
                if !regular(&meta) {
                    continue;
                }
                entries.push(Record {
                    source,
                    path: file.path(),
                    bytes: meta.len(),
                    modified: meta.modified().map_err(|e| e.to_string())?,
                    miss: name.ends_with(".miss"),
                });
            }
        }
        Ok(entries)
    }
    fn stamps(&self) -> Result<Vec<Option<SystemTime>>> {
        DIRS.iter()
            .map(|(_, rel)| {
                checked_dir(&self.downloads, rel, false)?
                    .map(|dir| {
                        fs::symlink_metadata(dir)
                            .and_then(|m| m.modified())
                            .map_err(|e| e.to_string())
                    })
                    .transpose()
            })
            .collect()
    }
    fn forget(&self, r: &Record) -> Result<()> {
        let Some((_, rel)) = DIRS
            .iter()
            .find(|(_, d)| r.path.parent() == Some(&self.downloads.join(d)))
        else {
            return Err("Unexpected cache location.".into());
        };
        let Some(_) = checked_dir(&self.downloads, rel, false)? else {
            return Ok(());
        };
        let m = fs::symlink_metadata(&r.path).map_err(|e| e.to_string())?;
        if !regular(&m) || m.len() != r.bytes || m.modified().ok() != Some(r.modified) {
            return Err("Artwork changed during cleanup. Check storage again.".into());
        }
        fs::remove_file(&r.path).map_err(|e| e.to_string())
    }
    fn trim(&self, mut entries: Vec<Record>, limit: u64) -> Result<u64> {
        let mut used = entries.iter().map(|r| r.bytes).sum::<u64>();
        entries.sort_unstable_by_key(|r| r.modified);
        for r in entries {
            if used <= limit {
                break;
            }
            self.forget(&r)?;
            used -= r.bytes;
        }
        Ok(used)
    }
    pub fn manage(&self, action: Option<Action>) -> Result<Summary> {
        let _lock = self.lock()?;
        let mut settings = self.settings()?;
        let mut entries = self.scan()?;
        if let Some(action) = action {
            if let Action::Limit { mb } = action {
                if !LIMITS.contains(&mb) {
                    return Err("Choose a supported storage limit.".into());
                }
                settings.limit_mb = mb;
            }
            // Outstanding downloads must not put cleared responses straight back.
            settings.generation = settings.generation.wrapping_add(1);
            replace(
                &self.preferences.join("policy.json"),
                &serde_json::to_vec(&settings).map_err(|e| e.to_string())?,
            )?;
            match action {
                Action::Limit { mb } => {
                    self.trim(entries, mb * MIB)?;
                }
                action => {
                    for entry in &entries {
                        let selected = match action {
                            Action::Retry { source } => entry.miss && entry.source == source,
                            Action::Clear { source } => entry.source == source,
                            Action::ClearAll {} => true,
                            _ => false,
                        };
                        if selected {
                            self.forget(entry)?;
                        }
                    }
                }
            }
            entries = self.scan()?;
        }
        let mut summary = Summary {
            limit_mb: settings.limit_mb,
            ..Default::default()
        };
        for source in SOURCES {
            let mut group = Group {
                source,
                bytes: 0,
                files: 0,
                misses: 0,
            };
            for entry in entries.iter().filter(|entry| entry.source == source) {
                group.bytes += entry.bytes;
                group.files += 1;
                group.misses += u64::from(entry.miss);
            }
            summary.bytes += group.bytes;
            summary.files += group.files;
            summary.misses += group.misses;
            summary.groups.push(group);
        }
        *USAGE.lock().map_err(|_| "Cache unavailable.")? = Some(Usage {
            root: self.downloads.clone(),
            bytes: summary.bytes,
            stamps: self.stamps()?,
        });
        Ok(summary)
    }

    pub(crate) fn cover(&self, system: &str, code: &str) -> Option<Entry> {
        let rel = match system {
            "ds" => DIRS[0].1,
            "3ds" => DIRS[1].1,
            _ => return None,
        };
        self.entry(rel, GameTdb, format!("{code}.jpg"))
    }
    pub(crate) fn preview(&self, url: &str) -> Option<Entry> {
        let source = match reqwest::Url::parse(url).ok()?.host_str()? {
            "en.wikipedia.org" | "upload.wikimedia.org" => Wikipedia,
            "images.nintendolife.com" | "www.nintendolife.com" => NintendoLife,
            "api.ghseshop.cc" => Eshop,
            "raw.githubusercontent.com" => Libretro,
            _ => return None,
        };
        self.entry(
            DIRS.iter().find(|(s, _)| *s == source)?.1,
            source,
            sha256_hex(url.as_bytes()),
        )
    }
    fn entry(&self, rel: &'static str, source: Source, name: String) -> Option<Entry> {
        if !managed(source, &name) {
            return None;
        }
        let _lock = self.lock().ok()?;
        let generation = self.settings().ok()?.generation;
        let _ = checked_dir(&self.downloads, rel, false).ok()?;
        // A pre-upgrade preview is keyed only by URL digest. Migrate it in
        // place when that exact URL is requested, retaining offline access.
        if source != GameTdb {
            for missing in [false, true] {
                let mut legacy = self.downloads.join("previews-v1").join(&name);
                if missing {
                    legacy.set_extension("miss");
                }
                if !fs::symlink_metadata(&legacy).is_ok_and(|m| regular(&m)) {
                    continue;
                }
                let dest = checked_dir(&self.downloads, rel, true)
                    .ok()??
                    .join(legacy.file_name()?);
                if matches!(fs::symlink_metadata(&dest),Err(e) if e.kind()==ErrorKind::NotFound) {
                    let _ = fs::rename(legacy, dest);
                }
            }
        }
        Some(Entry {
            cache: self.clone(),
            rel,
            name,
            generation,
        })
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    cache: ArtCache,
    rel: &'static str,
    name: String,
    generation: u64,
}
impl Entry {
    fn path(&self, miss: bool) -> PathBuf {
        let path = self.cache.downloads.join(self.rel).join(&self.name);
        if miss {
            path.with_extension("miss")
        } else {
            path
        }
    }
    pub fn read(&self, limit: usize, ttl: Option<Duration>) -> Option<Vec<u8>> {
        checked_dir(&self.cache.downloads, self.rel, false).ok()??;
        let path = self.path(false);
        if let Some(ttl) = ttl
            && fs::symlink_metadata(&path)
                .ok()?
                .modified()
                .ok()?
                .elapsed()
                .ok()?
                >= ttl
        {
            return None;
        }
        read_small(&path, limit as u64)
    }
    pub fn missed(&self) -> bool {
        if !matches!(
            checked_dir(&self.cache.downloads, self.rel, false),
            Ok(Some(_))
        ) {
            return false;
        }
        let path = self.path(true);
        fs::symlink_metadata(&path).is_ok_and(|m| {
            regular(&m)
                && m.modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() < 86400)
        }) && read_small(&path, 7).is_some_and(|b| b == b"404" || b == b"missing")
    }
    pub async fn save(&self, bytes: Vec<u8>, miss: bool) {
        let entry = self.clone();
        let _ = tokio::task::spawn_blocking(move || entry.store(&bytes, miss)).await;
    }
    pub fn store(&self, data: &[u8], miss: bool) -> Result<()> {
        let _lock = self.cache.lock()?;
        let settings = self.cache.settings()?;
        let limit = settings.limit_mb * MIB;
        let size = data.len() as u64;
        if size == 0 || size > limit || self.generation != settings.generation {
            return Ok(());
        }
        let mut usage = USAGE.lock().map_err(|_| "Cache unavailable.")?;
        let stamps = self.cache.stamps()?;
        let bytes = match usage.take() {
            Some(memo) if memo.root == self.cache.downloads && memo.stamps == stamps => memo.bytes,
            _ => self.cache.scan()?.iter().map(|r| r.bytes).sum::<u64>(),
        };
        checked_dir(&self.cache.downloads, self.rel, true)?;
        let path = self.path(miss);
        let old = fs::symlink_metadata(&path)
            .map(|m| m.len())
            .unwrap_or_default();
        replace(&path, data)?;
        let mut total = bytes.saturating_sub(old) + size;
        if !miss {
            let marker = self.path(true);
            if let Some(value) = read_small(&marker, 7)
                && (value == b"missing" || value == b"404")
                && fs::remove_file(marker).is_ok()
            {
                total = total.saturating_sub(value.len() as u64);
            }
        }
        if total > limit {
            // Reserve room for the next batch before scanning again.
            total = self.cache.trim(self.cache.scan()?, limit * 95 / 100)?;
        }
        *usage = Some(Usage {
            root: self.cache.downloads.clone(),
            bytes: total,
            stamps: self.cache.stamps()?,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, ArtCache) {
        let t = tempfile::tempdir().unwrap();
        let cache = ArtCache::new(t.path().join("cache"), t.path().into());
        fs::create_dir(&cache.downloads).unwrap();
        (t, cache)
    }

    #[test]
    fn source_refresh_and_retry_preserve_other_downloads_and_custom_assets() {
        let (_tmp, cache) = fixture();
        let cover = cache.cover("ds", "AMCE").unwrap();
        cover.store(b"data", false).unwrap();
        let wiki = cache.preview("https://en.wikipedia.org/wiki/Test").unwrap();
        wiki.store(b"store", false).unwrap();
        let missing = cache
            .preview("https://api.ghseshop.cc/0004000000000000")
            .unwrap();
        missing.store(b"missing", true).unwrap();
        let folder = cover.path(false).parent().unwrap().to_owned();
        for name in [
            "custom.png",
            "MY-COVER.jpg",
            "AMCE.jpg.bak",
            "cover.bmp",
            "portrait.jpg",
            "README",
        ] {
            fs::write(folder.join(name), b"mine").unwrap();
        }
        let status = cache.manage(None).unwrap();
        assert_eq!((status.bytes, status.files, status.misses), (16, 3, 1));
        assert_eq!(
            status
                .groups
                .iter()
                .find(|g| g.source == Wikipedia)
                .unwrap()
                .bytes,
            5
        );
        let status = cache
            .manage(Some(Action::Retry { source: Wikipedia }))
            .unwrap();
        assert_eq!(status.misses, 1);
        let status = cache.manage(Some(Action::Retry { source: Eshop })).unwrap();
        assert_eq!((status.bytes, status.files, status.misses), (9, 2, 0));
        assert!(!missing.missed());
        let status = cache
            .manage(Some(Action::Clear { source: Wikipedia }))
            .unwrap();
        assert_eq!(status.bytes, 4);
        assert!(wiki.read(8, None).is_none());
        assert_eq!(cover.read(8, None).unwrap(), b"data");
        // An older request completing after Clear must not refill the cache.
        wiki.store(b"stale", false).unwrap();
        assert!(wiki.read(8, None).is_none());
        assert_eq!(cache.manage(Some(Action::ClearAll {})).unwrap().bytes, 0);
        assert_eq!(fs::read_dir(folder).unwrap().count(), 6);
    }

    #[test]
    fn successful_lookup_replaces_miss_and_refresh_payload_maps_to_source() {
        let (_tmp, cache) = fixture();
        let entry = cache.cover("3ds", "ACBE").unwrap();
        entry.store(b"404", true).unwrap();
        assert!(entry.missed());
        entry.store(b"data", false).unwrap();
        assert!(!entry.missed());
        let status = cache.manage(None).unwrap();
        assert_eq!((status.bytes, status.files, status.misses), (4, 1, 0));
        let action: Action =
            serde_json::from_str(r#"{"kind":"clear","source":"game_tdb"}"#).unwrap();
        assert_eq!(cache.manage(Some(action)).unwrap().bytes, 0);
    }

    #[test]
    fn legacy_entry_is_migrated_without_download_and_owned_by_provider() {
        let (_tmp, cache) = fixture();
        let url = "https://images.nintendolife.com/test.jpg";
        let dir = cache.downloads.join("previews-v1");
        fs::create_dir(&dir).unwrap();
        let flat = dir.join(sha256_hex(url.as_bytes()));
        fs::write(&flat, b"content").unwrap();
        let status = cache.manage(None).unwrap();
        assert_eq!(
            status
                .groups
                .iter()
                .find(|g| g.source == Legacy)
                .unwrap()
                .bytes,
            7
        );
        let entry = cache.preview(url).unwrap();
        assert_eq!(entry.read(7, None).unwrap(), b"content");
        assert!(!flat.exists());
        assert!(entry.read(6, None).is_none());
        let status = cache
            .manage(Some(Action::Clear {
                source: NintendoLife,
            }))
            .unwrap();
        assert_eq!(status.files, 0);
        assert!(cache.preview("https://other.invalid/example").is_none());
    }

    #[test]
    fn storage_limit_applies_immediately_and_to_future_writes() {
        let (_tmp, cache) = fixture();
        let a = cache.cover("3ds", "ABCD").unwrap();
        let b = cache.cover("ds", "ABCD").unwrap();
        for (entry, age) in [(&a, 300), (&b, 200)] {
            entry.store(b"art", false).unwrap();
            let f = File::options().write(true).open(entry.path(false)).unwrap();
            f.set_len(40 * MIB).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        assert!(cache.manage(Some(Action::Limit { mb: 0 })).is_err());
        let status = cache.manage(Some(Action::Limit { mb: 64 })).unwrap();
        assert_eq!((status.bytes, status.files), (40 * MIB, 1));
        assert!(!a.path(false).exists() && b.path(false).exists());
        let c = cache.cover("ds", "MORE").unwrap();
        let f = File::options().write(true).open(b.path(false)).unwrap();
        f.set_len(64 * MIB).unwrap();
        assert_eq!(cache.manage(None).unwrap().bytes, 64 * MIB);
        c.store(b"new", false).unwrap();
        let status = cache.manage(None).unwrap();
        assert_eq!((status.bytes, status.limit_mb), (3, 64));
        assert_eq!(c.read(8, None).unwrap(), b"new");
        assert!(!b.path(false).exists());
    }

    #[test]
    fn malformed_requests_cannot_target_paths_or_accidentally_clear_all() {
        for value in [
            r#"{"kind":"clear"}"#,
            r#"{"kind":"clear_all","source":"game_tdb"}"#,
            r#"{"kind":"retry"}"#,
            r#"{"kind":"clear","source":"../../"}"#,
            r#"{"kind":"clear","source":"game_tdb","path":"/"}"#,
        ] {
            assert!(serde_json::from_str::<Action>(value).is_err());
        }
        assert!(matches!(
            serde_json::from_str::<Action>(r#"{"kind":"clear","source":"game_tdb"}"#),
            Ok(Action::Clear { source: GameTdb })
        ));
        let (_tmp, cache) = fixture();
        assert!(cache.cover("ds", "../X").is_none());
        assert!(cache.cover("ds/../../", "AMCE").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn linked_files_and_directories_never_touch_user_artwork() {
        use std::os::unix::fs::symlink;
        let (tmp, cache) = fixture();
        let art = tmp.path().join("ABCD.jpg");
        fs::write(&art, b"custom").unwrap();
        let ds = cache.downloads.join("display-covers-v1/ds");
        fs::create_dir_all(&ds).unwrap();
        symlink(&art, ds.join("ABCD.jpg")).unwrap();
        fs::hard_link(&art, ds.join("WXYZ.jpg")).unwrap();
        for code in ["ABCD", "WXYZ"] {
            let entry = cache.cover("ds", code).unwrap();
            assert!(entry.read(1024, None).is_none());
            assert!(entry.store(b"new", false).is_err());
        }
        assert_eq!(cache.manage(Some(Action::ClearAll {})).unwrap().files, 0);
        symlink(tmp.path(), cache.downloads.join("display-covers-v1/3ds")).unwrap();
        assert!(cache.manage(Some(Action::ClearAll {})).is_err());
        assert!(cache.cover("3ds", "ABCD").is_none());
        assert_eq!(fs::read(art).unwrap(), b"custom");
        assert_eq!(fs::read_dir(ds).unwrap().count(), 2);
    }
}
