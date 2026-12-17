//! Community metadata is display-only. Downloads are resolved independently against
//! the repository release, with no UniStore scripts, arbitrary destinations or URLs from IPC.
use crate::{
    atomic_fs,
    executor::{VolumeWriteGuard, resolve_confined_card_path},
    github,
    push::extract_cia_title_id,
};
use aura_lens_core::{DeviceTarget, inspect_card, sha256_hex};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Serialize, Clone, Debug)]
pub struct App {
    slug: String,
    title: String,
    author: String,
    description: String,
    icon: String,
    systems: Vec<String>,
    categories: Vec<String>,
    ids: Vec<u64>,
    version: String,
    repo: String,
    files: Vec<String>,
    page: String,
}
#[derive(Serialize, Clone)]
pub struct Catalog {
    pub apps: Vec<App>,
    pub offline: bool,
}
fn safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 110
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn valid_file(name: &str) -> bool {
    safe(name)
        && matches!(name.rsplit('.').next(), Some("3dsx" | "cia" | "nds"))
        && !matches!(
            name.to_lowercase().as_str(),
            "boot.3dsx"
                | "boot.nds"
                | "aura.3dsx"
                | "aura.cia"
                | "sysupdater.3dsx"
                | "sysupdater.cia"
        )
}
fn parse(bytes: &[u8]) -> Result<Vec<App>, String> {
    let rows: Vec<Value> =
        serde_json::from_slice(bytes).map_err(|_| "Unexpected catalog format")?;
    let apps = rows
        .iter()
        .filter_map(|row| {
            let text = |key: &str| row[key].as_str().unwrap_or("").to_string();
            let list = |key: &str| {
                row[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect::<Vec<_>>()
            };
            let slug = text("slug");
            let categories = list("categories");
            if !safe(&slug)
                || categories
                    .iter()
                    .any(|c| matches!(c.as_str(), "firm" | "exploit"))
                || slug.to_lowercase().contains("sysupdater")
            {
                return None;
            }
            let systems = list("systems")
                .into_iter()
                .map(|s| s.to_uppercase())
                .filter(|s| s == "3DS" || s == "DS")
                .collect::<Vec<_>>();
            if systems.is_empty() {
                return None;
            }
            let repo = text("github");
            let valid = repo.split('/').count() == 2 && repo.split('/').all(safe);
            let files = row["downloads"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
                .filter(|f| valid && valid_file(f))
                .cloned()
                .collect();
            let ids = row["unique_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .filter(|n| *n > 0 && *n <= 0xffffff)
                .collect();
            let icon = text("icon");
            let page = format!(
                "https://db.universal-team.net/{}/{}",
                systems[0].to_lowercase(),
                slug
            );
            Some(App {
                slug,
                title: text("title"),
                author: text("author"),
                description: text("description"),
                version: text("version"),
                icon: if icon.starts_with("https://raw.githubusercontent.com/")
                    || icon.starts_with("https://db.universal-team.net/assets/")
                {
                    icon
                } else {
                    String::new()
                },
                repo: if valid { repo } else { String::new() },
                systems,
                categories,
                files,
                ids,
                page,
            })
        })
        .collect::<Vec<_>>();
    if apps.is_empty() {
        return Err("Empty community catalog".into());
    }
    Ok(apps)
}
async fn refresh() -> Result<Vec<u8>, String> {
    let client = github::build_client()?;
    let mut res = client
        .get("https://raw.githubusercontent.com/Universal-Team/db/master/docs/data/full.json")
        .timeout(Duration::from_secs(14))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err("Catalog is too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
pub async fn catalog(cache: &Path, force: bool) -> Result<Catalog, String> {
    let path = cache.join("community.json");
    let saved = fs::read(&path).ok().and_then(|b| parse(&b).ok());
    if !force
        && fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() < 3600))
        && let Some(apps) = saved.as_ref()
    {
        return Ok(Catalog {
            apps: apps.clone(),
            offline: false,
        });
    }
    if let Ok(bytes) = refresh().await
        && let Ok(apps) = parse(&bytes)
    {
        atomic_fs::write_validated_atomic(&path, &bytes, |b| parse(b).is_ok())?;
        return Ok(Catalog {
            apps,
            offline: false,
        });
    }
    saved
        .map(|apps| Catalog {
            apps,
            offline: true,
        })
        .ok_or("Couldn’t reach Universal-DB. Check your connection and try again.".into())
}
fn lookup(cache: &Path, slug: &str) -> Result<App, String> {
    parse(&fs::read(cache.join("community.json")).map_err(|_| "Refresh the catalog first.")?)?
        .into_iter()
        .find(|a| a.slug == slug)
        .ok_or("App unavailable. Refresh the catalog.".into())
}
pub fn open_page(cache: &Path, slug: &str) -> Result<(), String> {
    let url = lookup(cache, slug)?.page;
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?
        .success()
        .then_some(())
        .ok_or("Couldn’t open the catalog page.".into())
}
#[derive(Serialize, Debug)]
pub struct Review {
    pub token: String,
    pub path: String,
    pub version: String,
    pub sha: String,
    pub published_hash: bool,
    pub size: u64,
    pub same: bool,
    pub replacing: bool,
    pub repo: String,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    source: PathBuf,
    #[serde(skip)]
    original: Option<String>,
    #[serde(skip)]
    target: DeviceTarget,
}
fn target(root: &Path) -> Result<DeviceTarget, String> {
    let t = inspect_card(root).map_err(|e| e.message)?.detected_target;
    if matches!(t, DeviceTarget::Unknown | DeviceTarget::DspicoUf2) {
        return Err("Choose a recognized SD card.".into());
    }
    Ok(t)
}
fn destination(root: &Path, file: &str, slug: &str, console: bool) -> Result<String, String> {
    if !valid_file(file) || !safe(slug) {
        return Err("Unsupported filename".into());
    }
    let stem = file.rsplit_once('.').ok_or("Invalid filename")?.0;
    let paths = match file.rsplit('.').next() {
        Some("3dsx") if console => vec![format!("3ds/{stem}/{file}"), format!("3ds/{file}")],
        Some("cia") if console => vec![format!("cias/{slug}-{file}")],
        Some("nds") => vec![
            format!("Homebrew/{file}"),
            format!("Homebrew/{stem}/{file}"),
        ],
        _ => return Err("This format does not match the card.".into()),
    };
    let mut found = None;
    for p in &paths {
        if resolve_confined_card_path(root, p)?
            .try_exists()
            .map_err(|e| e.to_string())?
            && found.replace(p.clone()).is_some()
        {
            return Err("Multiple copies found. Check the folders before updating.".into());
        }
    }
    Ok(found.unwrap_or_else(|| paths[0].clone()))
}
const LIMIT: u64 = 128 * 1024 * 1024;
fn existing(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= LIMIT) {
        return Err("The existing file cannot be safely replaced.".into());
    }
    fs::read(path).map(Some).map_err(|e| e.to_string())
}
pub async fn prepare(cache: &Path, root: &Path, slug: &str, file: &str) -> Result<Review, String> {
    let app = lookup(cache, slug)?;
    let family = if file.ends_with(".nds") { "DS" } else { "3DS" };
    if !app.systems.iter().any(|s| s == family) || !app.files.iter().any(|f| f == file) {
        return Err("No matching release file.".into());
    }
    let t = target(root)?;
    let path = destination(root, file, slug, t == DeviceTarget::Nintendo3ds)?;
    let client = github::build_client()?;
    let release = github::fetch_latest_release(&client, &app.repo).await?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == file)
        .ok_or("The latest release has changed. Check the project page.")?;
    let version = release.tag_name;
    let prefix = format!("https://github.com/{}/releases/download/", app.repo).to_lowercase();
    if !(1..=LIMIT).contains(&asset.size)
        || !safe(&version)
        || !asset
            .browser_download_url
            .to_lowercase()
            .starts_with(&prefix)
    {
        return Err("This release requires manual installation. Check the project page.".into());
    }
    let digest = github::asset_sha256_hex(asset);
    let id = format!(
        "community-{}",
        sha256_hex(asset.browser_download_url.as_bytes())
    );
    let artifact = github::download_and_cache_verified(
        &client,
        cache,
        &id,
        &version,
        file,
        &asset.browser_download_url,
        Some(asset.size),
        digest.as_deref(),
    )
    .await?;
    let source = github::cached_artifact_path(cache, &id, &version, file);
    let bytes =
        github::verify_cached_artifact_file(&source, Some(asset.size), Some(&artifact.sha256))?;
    let valid = if file.ends_with(".cia") {
        let tid = extract_cia_title_id(&source);
        tid >> 32 == 0x40000 && (app.ids.is_empty() || app.ids.contains(&((tid >> 8) & 0xffffff)))
    } else if file.ends_with(".3dsx") {
        bytes.starts_with(b"3DSX")
    } else {
        bytes.len() >= 512
            && [32, 48].iter().all(|&i| {
                let offset = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
                offset >= 512 && offset < bytes.len()
            })
    };
    if !valid {
        return Err("The downloaded file doesn’t match this app or format.".into());
    }
    let original = existing(&resolve_confined_card_path(root, &path)?)?.map(|b| sha256_hex(&b));
    if original.is_some() && !file.ends_with(".cia") {
        let catalog = fs::read(cache.join("community.json")).map_err(|e| e.to_string())?;
        if parse(&catalog)?.iter().any(|other| {
            other.slug != slug && other.files.iter().any(|f| f.eq_ignore_ascii_case(file))
        }) {
            return Err("Several projects use this filename. Check the original project before replacing this copy.".into());
        }
    }
    let sha = artifact.sha256;
    let token = sha256_hex(format!("{root:?}|{path}|{sha}|{original:?}").as_bytes());
    Ok(Review {
        same: original.as_ref() == Some(&sha),
        replacing: original.is_some(),
        published_hash: digest.is_some(),
        root: root.into(),
        target: t,
        repo: app.repo,
        source,
        original,
        version,
        sha,
        path,
        size: asset.size,
        token,
    })
}
impl Review {
    pub fn apply(self, root: &Path, token: &str, journal: &Path) -> Result<Option<String>, String> {
        if token != self.token || root != self.root || self.same {
            return Err("Review the release again.".into());
        }
        let _guard = VolumeWriteGuard::acquire(root)?;
        if target(root)? != self.target {
            return Err("The selected card changed.".into());
        }
        let bytes =
            github::verify_cached_artifact_file(&self.source, Some(self.size), Some(&self.sha))?;
        let dest = resolve_confined_card_path(root, &self.path)?;
        for suffix in [".bak", ".part"] {
            if resolve_confined_card_path(root, &format!("{}{suffix}", self.path))?
                .try_exists()
                .map_err(|e| e.to_string())?
            {
                return Err(
                    "An unfinished copy exists. Check the destination folder first.".into(),
                );
            }
        }
        let old = existing(&dest)?;
        if old.as_deref().map(sha256_hex) != self.original {
            return Err("The file changed. Check the release again.".into());
        }
        let mut backup = None;
        if let (Some(b), Some(hash)) = (old, self.original.as_ref()) {
            let path = journal
                .join("homebrew")
                .join(hash)
                .join(dest.file_name().ok_or("Invalid path")?);
            atomic_fs::write_validated_atomic(&path, &b, |data| data == b)?;
            backup = Some(path.display().to_string());
        }
        atomic_fs::write_validated_atomic(&dest, &bytes, |data| {
            data == bytes
                || self
                    .original
                    .as_ref()
                    .is_some_and(|h| sha256_hex(data) == *h)
        })?;
        Ok(backup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_never_uses_arbitrary_urls_or_system_payloads() {
        let json = serde_json::json!([
            {"slug":"known","title":"Test","github":"Demo/One","systems":["3ds"],"downloads":{"One.3dsx":{},"boot.3dsx":{},"../two.cia":{},"run.sh":{}},"icon":"https://example.net/private"},
            {"slug":"other","github":"../other","systems":["DS"],"downloads":{"One.nds":{}}},
            {"slug":"system","categories":["firm"],"systems":["3DS"]},
            {"slug":"../bad","systems":["3DS"]}
        ]);
        let entries = parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].icon.is_empty());
        assert_eq!(entries[0].files, ["One.3dsx"]);
        assert!(entries[1].files.is_empty());
    }
    #[test]
    fn checks_existing_files_and_rejects_ambiguous_destinations() {
        let card = tempfile::tempdir().unwrap();
        let root = card.path();
        assert!(destination(root, "Game.cia", "test", false).is_err());
        assert_eq!(
            destination(root, "Game.nds", "test", false).unwrap(),
            "Homebrew/Game.nds"
        );
        assert_eq!(
            destination(root, "Game.cia", "test", true).unwrap(),
            "cias/test-Game.cia"
        );
        fs::create_dir_all(root.join("3ds/Game")).unwrap();
        fs::write(root.join("3ds/Game.3dsx"), b"before").unwrap();
        assert_eq!(
            destination(root, "Game.3dsx", "test", true).unwrap(),
            "3ds/Game.3dsx"
        );
        fs::write(root.join("3ds/Game/Game.3dsx"), b"also").unwrap();
        assert!(destination(root, "Game.3dsx", "test", true).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("3ds"), root.join("Homebrew")).unwrap();
            assert!(destination(root, "Game.nds", "test", false).is_err());
        }
    }
    #[test]
    fn replacement_verifies_and_backs_up_before_writing() {
        let card = tempfile::tempdir().unwrap();
        let journal = tempfile::tempdir().unwrap();
        let root = card.path();
        fs::create_dir_all(root.join(
            "Nintendo 3DS/0123456789abcdef0123456789abcdef/0123456789abcdef0123456789abcdef/title",
        ))
        .unwrap();
        fs::create_dir_all(root.join("luma")).unwrap();
        fs::write(root.join("luma/config.ini"), b"[boot]").unwrap();
        fs::write(root.join("boot.firm"), b"Luma3DS v13.5").unwrap();
        assert_eq!(target(root).unwrap(), DeviceTarget::Nintendo3ds);
        let source = journal.path().join("demo.3dsx");
        let before = b"3DSXold";
        let after = b"3DSXnew";
        let dest = root.join("3ds/demo/demo.3dsx");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&source, after).unwrap();
        let plan = || Review {
            root: root.into(),
            target: DeviceTarget::Nintendo3ds,
            token: "ok".into(),
            path: "3ds/demo/demo.3dsx".into(),
            version: "v1".into(),
            repo: "Test/Demo".into(),
            published_hash: true,
            size: 7,
            sha: sha256_hex(after),
            original: Some(sha256_hex(before)),
            replacing: true,
            same: false,
            source: source.clone(),
        };
        fs::write(&dest, b"other").unwrap();
        assert!(plan().apply(root, "ok", journal.path()).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"other");
        fs::write(&dest, before).unwrap();
        assert!(plan().apply(root, "bad", journal.path()).is_err());
        fs::write(&source, b"corrupt").unwrap();
        assert!(plan().apply(root, "ok", journal.path()).is_err());
        assert_eq!(fs::read(&dest).unwrap(), before);
        fs::write(&source, after).unwrap();
        let backup = plan().apply(root, "ok", journal.path()).unwrap().unwrap();
        assert_eq!(fs::read(backup).unwrap(), before);
        assert_eq!(fs::read(dest).unwrap(), after);
    }
}
