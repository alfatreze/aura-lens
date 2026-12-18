//! Community metadata is display-only. Downloads are resolved independently against
//! the repository release, with no UniStore scripts, arbitrary destinations or URLs from IPC.
mod compatibility;

use crate::{
    atomic_fs,
    batch::{self, Mount},
    console_saves::linked::{Device, backup_dir},
    executor::{VolumeWriteGuard, resolve_confined_card_path},
    github,
};
use aura_lens_core::{ConsoleModel, DeviceTarget, inspect_card, sha256_hex};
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
    screenshots: Vec<String>,
    banner: String,
    icon: String,
    systems: Vec<String>,
    requirements: std::collections::BTreeMap<String, String>,
    hardware: String,
    dsi_only: bool,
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
        && crate::push::validate_push_filename(name).is_ok()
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
// Reject incomplete downloads before a working launcher copy can be replaced.
// Check the on-disk sections, not the in-memory BSS. This is a format check,
// independent of the release checksum and the user's decision to trust the app.
// https://www.3dbrew.org/wiki/3DSX_Format
fn valid_3dsx(bytes: &[u8]) -> bool {
    if bytes.len() < 32 || !bytes.starts_with(b"3DSX") {
        return false;
    }
    let header = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let reloc = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let start = header + 3 * reloc;
    if !(header == 32 || header >= 44)
        || reloc < 8
        || !reloc.is_multiple_of(4)
        || start > bytes.len()
    {
        return false;
    }
    // Read sizes in u64 so even maximal u32 counts cannot overflow the sum.
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as u64;
    let (code, rodata, data, bss) = (word(16), word(20), word(24), word(28));
    if code == 0 || bss > data {
        return false;
    }
    let records: u64 = (header..start).step_by(4).map(word).sum();
    let mut end = start as u64 + code + rodata + data - bss + records * 4;
    if header >= 44 {
        let (icon, size, romfs) = (word(32), word(36), word(40));
        if size > 0 {
            if icon < end {
                return false;
            }
            end = icon + size;
        }
        if romfs > 0 && (romfs < end || romfs > bytes.len() as u64) {
            return false;
        }
    }
    end <= bytes.len() as u64
}

// Universal-DB groups both console generations under 3DS. Only strong evidence
// can narrow a release. A faster mode or a recommended model is not a requirement.
fn requirement(slug: &str, description: &str, file: &str) -> String {
    if file.ends_with(".nds") {
        let text = description
            .to_ascii_lowercase()
            .replace([' ', '-', '_'], "");
        let dsi = file
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tag| tag == "dsi")
            || ["dsionly", "requiresdsi", "dsimoderequired"]
                .iter()
                .any(|tag| text.contains(tag));
        return if dsi { "dsi" } else { "ds" }.into();
    }
    let compact = |s: &str| {
        s.to_ascii_lowercase()
            .replace([' ', '-', '_', '*'], "")
            .replace("nintendo", "")
    };
    let name = file.to_ascii_lowercase();
    let tags = name
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .collect::<Vec<_>>();
    if ["old3ds", "o3ds", "old2ds", "o2ds"]
        .iter()
        .any(|k| tags.iter().any(|tag| tag.trim_end_matches("xl") == *k))
        || compact(&name).contains("old3ds")
        || compact(&name).contains("old2ds")
    {
        return "old".into();
    }
    if ["new3ds", "n3ds", "new2ds", "n2ds"]
        .iter()
        .any(|k| tags.iter().any(|tag| tag.trim_end_matches("xl") == *k))
        || compact(&name).contains("new3ds")
        || compact(&name).contains("new2ds")
    {
        return "new".into();
    }
    // Expand abbreviations before removing spaces. Otherwise "on 3DS only"
    // becomes "on3dsonly" and looks like a New 3DS restriction.
    let expanded = description
        .to_ascii_lowercase()
        .replace("n3ds", "new3ds")
        .replace("n2ds", "new3ds")
        .replace("o3ds", "old3ds")
        .replace("o2ds", "old3ds");
    let text = compact(&expanded)
        .replace("new3ds/2ds", "new3ds")
        .replace("new2ds", "new3ds")
        .replace("old2ds", "old3ds")
        .replace("3dsxl", "3ds");
    if matches!(
        slug,
        "sonic-1--2"
            | "sonic-mania"
            | "tssm-dehydrated"
            | "sonic-robo-blast-2"
            | "minecraft3d"
            | "sliderpong"
            | "tor3ds"
            | "aahead-unofficial-telegram"
            | "descry"
            | "moonlight-streaming-client"
            | "n3ds-weather"
    ) || [
        "requiresanew3ds",
        "requiresnew3ds",
        "new3dsisrequired",
        "new3dsonly",
        "new3dsrequired",
        "new3dsexclusive",
        "onlyworksonnew3ds",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        return "new".into();
    }
    if text.contains("old3dsonly") || text.contains("old3dsrequired") {
        return "old".into();
    }
    "3ds".into()
}
// A console model inferred from legacy files is authoritative only on
// legacy cards. Modern setups can retain old filenames after a migration.
fn check_model(detected: ConsoleModel, modern: bool, selected: ConsoleModel) -> Result<(), String> {
    if !modern && detected != ConsoleModel::Unknown && selected != detected {
        return Err("The selected model conflicts with the SD card.".into());
    }
    Ok(())
}
// SD cards can move between consoles. A local boot record is only a hint.
// The receiver, in contrast, reports the hardware on its authenticated channel.
fn last_boot_model(log: &[u8]) -> ConsoleModel {
    log.split_inclusive(|&b| b == b'\n')
        .rev()
        .filter_map(|line| line.strip_suffix(b"\n"))
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .find_map(|line| match line {
            b"[INFO] AURA.boot_n3ds" => Some(ConsoleModel::New3ds),
            b"[INFO] AURA.boot_o3ds" => Some(ConsoleModel::Old3ds),
            b"[INFO] AURA.boot_unknown" => Some(ConsoleModel::Unknown),
            _ => None,
        })
        .unwrap_or(ConsoleModel::Unknown)
}

fn verify_receiver_model(expected: Option<ConsoleModel>, live: ConsoleModel) -> Result<(), String> {
    if expected.is_some_and(|model| live == ConsoleModel::Unknown || model != live) {
        return Err("The connected console does not confirm the model required by this release. Reconnect in Secure Air Sync.".into());
    }
    Ok(())
}

fn compatible(rule: &str, console: bool, model: ConsoleModel) -> bool {
    match rule {
        "ds" => true,
        "3ds" | "dsi" => console,
        "new" => console && model == ConsoleModel::New3ds,
        "old" => console && model == ConsoleModel::Old3ds,
        _ => false,
    }
}
fn parse(bytes: &[u8]) -> Result<Vec<App>, String> {
    let rows: Vec<Value> =
        serde_json::from_slice(bytes).map_err(|_| "Unexpected catalog format")?;
    let mut apps = rows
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
            let tags = list("systems");
            let dsi_only = tags.iter().any(|s| s.eq_ignore_ascii_case("DSi"))
                && !tags.iter().any(|s| s.eq_ignore_ascii_case("DS"));
            let systems = tags
                .into_iter()
                .map(|s| {
                    if s.eq_ignore_ascii_case("DSi") {
                        "DS".into()
                    } else {
                        s.to_uppercase()
                    }
                })
                .filter(|s| s == "3DS" || s == "DS")
                .collect::<Vec<_>>();
            if systems.is_empty() {
                return None;
            }
            let repo = match text("github").as_str() {
                "mariohackandglitch/homebrew_launcher_dummy" => {
                    "PabloMK7/homebrew_launcher_dummy".to_owned()
                }
                other => other.to_owned(),
            };
            let valid = repo.split('/').count() == 2 && repo.split('/').all(safe);
            let files: Vec<String> = row["downloads"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
                .filter(|f| valid && valid_file(f))
                .cloned()
                .collect();
            let desc = format!(
                "{} {} {} {}",
                text("title"),
                text("description"),
                text("long_description"),
                text("preinstall_message")
            );
            let requirements = files
                .iter()
                .map(|f| {
                    (
                        f.clone(),
                        if dsi_only && f.ends_with(".nds") {
                            "dsi".into()
                        } else {
                            requirement(&slug, &desc, f)
                        },
                    )
                })
                .collect();
            let hardware = requirement(&slug, &desc, "");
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
            let media = |url: &str| {
                (url.starts_with("https://db.universal-team.net/assets/")
                    || url.starts_with("https://raw.githubusercontent.com/"))
                    && url.len() < 512
            };
            let screenshots = row["screenshots"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["url"].as_str())
                .filter(|url| media(url))
                .take(10)
                .map(str::to_string)
                .collect();
            let banner = text("image");
            Some(App {
                screenshots,
                banner: if media(&banner) {
                    banner
                } else {
                    String::new()
                },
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
                requirements,
                hardware,
                dsi_only,
                categories,
                files,
                ids,
                page,
            })
        })
        .collect::<Vec<_>>();
    // Review and project-page requests identify apps by slug. Never show the
    // last entry for a duplicate key and then download the first entry.
    let mut seen = std::collections::HashSet::new();
    let mut ambiguous = std::collections::HashSet::new();
    for app in &apps {
        if !seen.insert(app.slug.clone()) {
            ambiguous.insert(app.slug.clone());
        }
    }
    apps.retain(|app| !ambiguous.contains(&app.slug));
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
    compatibility: Option<compatibility::Evidence>,
    pub recovery: bool,
    pub available_bytes: Option<u64>,
    #[serde(skip)]
    mount: Option<Mount>,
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
    #[serde(skip)]
    wireless: Option<(String, String)>,
    #[serde(skip)]
    required_model: Option<ConsoleModel>,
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
    let paths = candidates(file, slug, console)?;
    pick_path(paths, |p| {
        resolve_confined_card_path(root, p)?
            .try_exists()
            .map_err(|e| e.to_string())
    })
}
fn candidates(file: &str, slug: &str, console: bool) -> Result<Vec<String>, String> {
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
    Ok(paths)
}
fn pick_path(
    paths: Vec<String>,
    mut exists: impl FnMut(&str) -> Result<bool, String>,
) -> Result<String, String> {
    let mut found = None;
    for p in &paths {
        if exists(p)? && found.replace(p.clone()).is_some() {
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
// A release review never stores the pairing secret. Every new connection
// authenticates independently, including after a long release download.
fn receiver(address: &str, key: Option<&str>) -> Result<Device, String> {
    let secret = key
        .filter(|s| !s.trim().is_empty())
        .ok_or("Enter the temporary code shown in Aura’s Secure Air Sync screen.")?;
    Device::connect_secure(address, secret)
}
fn check_wireless_space(size: u64, free: u64, identical: bool) -> Result<(), String> {
    if !identical {
        crate::executor::check_space(size, free)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn prepare(
    cache: &Path,
    root: &Path,
    slug: &str,
    file: &str,
    model: ConsoleModel,
    wifi: Option<String>,
    expected_id: Option<String>,
    link_key: Option<&str>,
) -> Result<Review, String> {
    let app = lookup(cache, slug)?;
    let family = if file.ends_with(".nds") { "DS" } else { "3DS" };
    if !app.systems.iter().any(|s| s == family) || !app.files.iter().any(|f| f == file) {
        return Err("No matching release file.".into());
    }
    let mut remote = None;
    let mount = if wifi.is_none() {
        Some(batch::reviewed_mount(root, expected_id.as_deref())?)
    } else {
        None
    };
    let required_model = match app.requirements.get(file).map(String::as_str) {
        Some("old") => Some(ConsoleModel::Old3ds),
        Some("new") => Some(ConsoleModel::New3ds),
        _ => None,
    };
    let (t, path, wireless) = if let Some(address) = wifi {
        let mut d = receiver(&address, link_key)?;
        verify_receiver_model(required_model, d.console_model()?)?;
        let id = d.console_id()?;
        if expected_id.as_deref() != Some(&sha256_hex(id.as_bytes())) {
            return Err("Different 3DS detected. Reconnect in Air Sync.".into());
        }
        let dest = pick_path(candidates(file, slug, true)?, |p| {
            Ok(d.exists(p)?
                || d.exists(&format!("{p}.lens-bak"))?
                || d.exists(&format!("{p}.lens-part"))?)
        })?;
        remote = Some(d);
        (DeviceTarget::Nintendo3ds, dest, Some((address, id)))
    } else {
        let t = target(root)?;
        if t == DeviceTarget::Nintendo3ds {
            let report = inspect_card(root).map_err(|e| e.message)?;
            check_model(
                report.model,
                report.has_boot_firm || report.has_luma_config,
                model,
            )?;
        }
        (
            t,
            destination(root, file, slug, t == DeviceTarget::Nintendo3ds)?,
            None,
        )
    };
    if !app
        .requirements
        .get(file)
        .is_some_and(|rule| compatible(rule, t == DeviceTarget::Nintendo3ds, model))
    {
        return Err("This download is not compatible with the selected model. Check the console generation.".into());
    }
    if let Some(device) = remote.as_mut()
        && let Some(state) = device.recovery_token(&path)?
    {
        let token = sha256_hex(format!("{wireless:?}|{path}|{state}").as_bytes());
        return Ok(Review {
            token,
            path,
            version: "Interrupted transfer".into(),
            sha: state,
            published_hash: false,
            compatibility: None,
            recovery: true,
            available_bytes: None,
            mount,
            size: 0,
            same: false,
            replacing: false,
            repo: app.repo,
            root: root.into(),
            source: PathBuf::new(),
            original: None,
            target: t,
            wireless,
            required_model,
        });
    }
    drop(remote);
    let policy = compatibility::policy()?;
    let client = github::build_client()?;
    let release = github::fetch_latest_release(&client, &app.repo).await?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == file)
        .ok_or("The latest release has changed. Check the project page.")?;
    let version = release.tag_name;
    let prefix = format!(
        "https://github.com/{}/releases/download/{version}/",
        app.repo
    )
    .to_lowercase();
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
    if asset.digest.is_some() && digest.is_none() {
        return Err(
            "The published release checksum is invalid or unsupported. Check the project page."
                .into(),
        );
    }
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
    let mut observed = app
        .requirements
        .get(file)
        .ok_or("Unknown release file.")?
        .as_str();
    let valid = if file.ends_with(".cia") {
        let tid = batch::validate_cia(std::io::Cursor::new(&bytes), bytes.len() as u64)?;
        tid >> 32 == 0x40000 && (app.ids.is_empty() || app.ids.contains(&((tid >> 8) & 0xffffff)))
    } else if file.ends_with(".3dsx") {
        valid_3dsx(&bytes)
    } else {
        batch::validate_nds(&bytes, bytes.len() as u64)?;
        if bytes[0x12] == 3 {
            observed = "dsi";
        }
        true
    };
    if !valid {
        return Err("The downloaded file doesn’t match this app or format.".into());
    }
    let evidence = policy
        .evaluate(&app.repo, &version, file, &artifact.sha256, observed)?
        .confirm(t == DeviceTarget::Nintendo3ds, model)?;
    let required_model = evidence.required_model();
    let mut available_bytes = None;
    let original = if let Some((address, id)) = &wireless {
        // The release download can outlive an idle receiver session. Reconnect
        // and check the same console before reading the destination.
        let mut d = receiver(address, link_key)?;
        verify_receiver_model(required_model, d.console_model()?)?;
        if d.console_id()? != *id {
            return Err("Different console. Reconnect in Secure Air Sync.".into());
        }
        available_bytes = Some(d.free_bytes()?);
        d.get(&path, LIMIT)?
    } else {
        existing(&resolve_confined_card_path(root, &path)?)?
    }
    .map(|b| sha256_hex(&b));
    if original.is_some() && !file.ends_with(".cia") {
        let catalog = fs::read(cache.join("community.json")).map_err(|e| e.to_string())?;
        if parse(&catalog)?.iter().any(|other| {
            other.slug != slug && other.files.iter().any(|f| f.eq_ignore_ascii_case(file))
        }) {
            return Err("Several projects use this filename. Check the original project before replacing this copy.".into());
        }
    }
    let sha = artifact.sha256;
    if let Some(free) = available_bytes {
        check_wireless_space(asset.size, free, original.as_ref() == Some(&sha))?;
    }
    if let Some(ref expected) = mount
        && batch::mount(root)? != *expected
    {
        return Err("The card changed during review. Select it again.".into());
    }
    let token = sha256_hex(
        format!(
            "{root:?}|{path}|{sha}|{original:?}|{wireless:?}|{mount:?}|{}|{version}|{file}|{evidence:?}",
            app.repo
        )
        .as_bytes(),
    );
    Ok(Review {
        mount,
        recovery: false,
        available_bytes,
        same: original.as_ref() == Some(&sha),
        replacing: original.is_some(),
        published_hash: digest.is_some(),
        compatibility: Some(evidence),
        root: root.into(),
        target: t,
        wireless,
        required_model,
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
    pub fn wireless_scope(&self) -> Option<String> {
        self.wireless
            .as_ref()
            .map(|(_, id)| crate::installation::console_scope(id))
    }
    pub fn wireless_address(&self) -> Option<&str> {
        self.wireless.as_ref().map(|(address, _)| address.as_str())
    }
    pub fn apply(
        self,
        root: &Path,
        token: &str,
        journal: &Path,
        link_key: Option<&str>,
    ) -> Result<Option<String>, String> {
        if token != self.token || root != self.root || self.same {
            return Err("Review the release again.".into());
        }
        // The native review owns the evidence. A caller can only send a token.
        // Recovery uses its own journal and never installs a release payload.
        if !self.recovery {
            let name = self
                .source
                .file_name()
                .and_then(|f| f.to_str())
                .ok_or("Missing release filename.")?;
            let proof = self
                .compatibility
                .as_ref()
                .ok_or("Review compatibility again.")?;
            proof.recheck(
                &self.repo,
                &self.version,
                name,
                &self.sha,
                self.target == DeviceTarget::Nintendo3ds,
            )?;
            if proof.required_model() != self.required_model {
                return Err("Review the target model again.".into());
            }
        }
        if let Some((address, id)) = &self.wireless {
            let mut device = receiver(address, link_key)?;
            verify_receiver_model(self.required_model, device.console_model()?)?;
            if device.console_id()? != *id {
                return Err("Different console. Reconnect in Secure Air Sync.".into());
            }
            if self.recovery {
                let dir = backup_dir(journal)?;
                device
                    .recover_reviewed(&self.path, &self.sha, &dir)
                    .map_err(|e| format!("{e} Recovery folder: {}", dir.display()))?;
                return Ok(Some(dir.display().to_string()));
            }
            let bytes = github::verify_cached_artifact_file(
                &self.source,
                Some(self.size),
                Some(&self.sha),
            )?;
            // The console may have used free clusters since review. Reserve
            // the entire new file while the old copy still exists.
            check_wireless_space(bytes.len() as u64, device.free_bytes()?, false)?;
            let dir = backup_dir(journal)?;
            device
                .replace(&self.path, self.original.as_deref(), &bytes, &dir)
                .map_err(|e| {
                    format!(
                        "{e} Check the transfer before retrying. Backup folder: {}",
                        dir.display()
                    )
                })?;
            return Ok(self
                .original
                .map(|_| dir.join(self.path).display().to_string()));
        }
        let _guard = VolumeWriteGuard::acquire(root)?;
        if self.mount != Some(batch::mount(root)?) || target(root)? != self.target {
            return Err("The selected card changed.".into());
        }
        let bytes =
            github::verify_cached_artifact_file(&self.source, Some(self.size), Some(&self.sha))?;
        crate::executor::check_space(
            self.size,
            crate::executor::available_space_for_path(root)
                .ok_or("Cannot read free space on the card.")?,
        )?;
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

mod shortcuts;
pub use shortcuts::{ShortcutScan, shortcut_scan};

#[derive(Serialize)]
pub struct Presence {
    observed_model: ConsoleModel,
    id: String,
    installed: Vec<u64>,
    files: Vec<String>,
    menu: bool,
}
pub fn presence(
    path: &Path,
    wifi: Option<String>,
    link_key: Option<&str>,
) -> Result<Presence, String> {
    let console = wifi.is_some() || target(path)? == DeviceTarget::Nintendo3ds;
    let mut device = if let Some(addr) = wifi {
        receiver(&addr, link_key)?
    } else {
        Device::Local(path.into())
    };
    read_presence(&mut device, console)
}

fn read_presence(device: &mut Device, console: bool) -> Result<Presence, String> {
    let mut out = Presence {
        observed_model: ConsoleModel::Unknown,
        id: String::new(),
        installed: vec![],
        files: vec![],
        menu: false,
    };
    if console {
        let ids = device.console_id()?;
        out.observed_model = match device {
            Device::Local(_) => device
                .get("_aura/logs/aura.log", 68 * 1024)
                .ok()
                .flatten()
                .as_deref()
                .map(last_boot_model)
                .unwrap_or(ConsoleModel::Unknown),
            _ => device.console_model()?,
        };
        out.id = sha256_hex(ids.as_bytes());
        out.menu = device
            .get("boot.3dsx", LIMIT)?
            .is_some_and(|b| valid_3dsx(&b));
        for id in ids.split('.') {
            let base = format!("Nintendo 3DS/{id}");
            for child in device
                .list(&base)?
                .into_iter()
                .filter(|e| {
                    e.dir && e.name.len() == 32 && e.name.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .take(8)
            {
                let title = format!("{base}/{}/title/00040000", child.name);
                for t in device
                    .list(&title)?
                    .into_iter()
                    .filter(|e| {
                        e.dir && e.name.len() == 8 && e.name.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .take(2048)
                {
                    let code = u64::from_str_radix(&t.name, 16).unwrap_or_default();
                    let title_dir = format!("{title}/{}", t.name);
                    let present = match device {
                        Device::Local(root) => aura_lens_core::browse::installed_app(
                            &resolve_confined_card_path(root, &title_dir)?,
                        ),
                        _ => device
                            .list(&format!("{title_dir}/content"))?
                            .iter()
                            .any(|e| {
                                !e.dir
                                    && e.size > 0
                                    && e.name.to_ascii_lowercase().ends_with(".app")
                            }),
                    };
                    if code > 0 && present {
                        out.installed.push(code);
                    }
                }
            }
        }
    }
    for base in ["3ds", "Homebrew", "cias", "cia"] {
        if !console && base != "Homebrew" {
            continue;
        }
        let mut folders = vec![base.to_owned()];
        while let Some(dir) = folders.pop() {
            for e in device.list(&dir)? {
                if e.name.starts_with('.') {
                    continue;
                }
                let name = format!("{dir}/{}", e.name);
                if e.dir && dir == base && folders.len() < 512 {
                    folders.push(name)
                } else if !e.dir
                    && e.size > 0
                    && [".3dsx", ".nds", ".cia"]
                        .iter()
                        .any(|ext| name.to_lowercase().ends_with(ext))
                {
                    out.files.push(name)
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_executables_and_out_of_bounds_sections() {
        let mut bytes = vec![0u8; 60];
        bytes[..8].copy_from_slice(b"3DSX\x20\0\x08\0");
        bytes[16] = 4;
        bytes[24] = 8;
        bytes[28] = 8;
        assert!(valid_3dsx(&bytes));
        for n in 0..bytes.len() {
            assert!(!valid_3dsx(&bytes[..n]));
        }
        bytes[28] = 9;
        assert!(!valid_3dsx(&bytes));
        bytes[28] = 8;
        bytes[32] = 1;
        assert!(!valid_3dsx(&bytes));
        bytes.extend_from_slice(&[0; 4]);
        assert!(valid_3dsx(&bytes));
        bytes[32..36].fill(255);
        assert!(!valid_3dsx(&bytes));
        bytes[4] = 44;
        bytes[32..44].fill(0);
        bytes.resize(72, 0);
        assert!(valid_3dsx(&bytes));
        bytes[32] = 72;
        bytes[36] = 4;
        assert!(!valid_3dsx(&bytes));
        bytes.resize(76, 0);
        assert!(valid_3dsx(&bytes));
        bytes[40] = 75;
        assert!(!valid_3dsx(&bytes));
        bytes[40] = 77;
        assert!(!valid_3dsx(&bytes));
    }

    #[test]
    fn ambiguous_slugs_cannot_redirect_a_review_to_another_project() {
        let entries = parse(
            br#"[{"slug":"demo","systems":["3DS"],"github":"Demo/One"},
            {"slug":"demo","systems":["DS"],"github":"Demo/Two"},
            {"slug":"safe","systems":["DSi"]}]"#,
        )
        .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].slug, "safe");
        assert!(entries[0].dsi_only);
    }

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
    fn wireless_preflight_requires_space_for_staging_and_an_authenticated_receiver() {
        let bytes = 12_u64 << 20;
        let enough = bytes + (128 << 20);
        assert!(check_wireless_space(bytes, enough, false).is_ok());
        assert!(check_wireless_space(bytes, enough - 1, false).is_err());
        assert!(check_wireless_space(bytes, 0, true).is_ok());
        assert!(receiver("192.168.1.1:5002", None).is_err());
        assert!(receiver("192.168.1.1:5002", Some(" ")).is_err());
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
        let token = aura_lens_core::inspect::root_token(root).unwrap();
        assert!(batch::reviewed_mount(root, Some(&token)).is_ok());
        assert!(batch::reviewed_mount(root, None).is_err());
        let source = journal.path().join("demo.3dsx");
        let before = b"3DSXold";
        let after = b"3DSXnew";
        let dest = root.join("3ds/demo/demo.3dsx");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&source, after).unwrap();
        let plan = || Review {
            root: root.into(),
            mount: Some(batch::mount(root).unwrap()),
            recovery: false,
            available_bytes: None,
            target: DeviceTarget::Nintendo3ds,
            wireless: None,
            required_model: None,
            token: "ok".into(),
            path: "3ds/demo/demo.3dsx".into(),
            version: "v1".into(),
            repo: "Test/Demo".into(),
            published_hash: true,
            compatibility: Some(
                compatibility::policy()
                    .unwrap()
                    .evaluate("Test/Demo", "v1", "demo.3dsx", &sha256_hex(after), "3ds")
                    .unwrap()
                    .confirm(true, ConsoleModel::Unknown)
                    .unwrap(),
            ),
            size: 7,
            sha: sha256_hex(after),
            original: Some(sha256_hex(before)),
            replacing: true,
            same: false,
            source: source.clone(),
        };
        fs::write(&dest, b"other").unwrap();
        assert!(plan().apply(root, "ok", journal.path(), None).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"other");
        fs::write(&dest, before).unwrap();
        assert!(plan().apply(root, "bad", journal.path(), None).is_err());
        fs::write(&source, b"corrupt").unwrap();
        assert!(plan().apply(root, "ok", journal.path(), None).is_err());
        assert_eq!(fs::read(&dest).unwrap(), before);
        fs::write(&source, after).unwrap();
        let mut missing_proof = plan();
        missing_proof.compatibility = None;
        assert!(
            missing_proof
                .apply(root, "ok", journal.path(), None)
                .is_err()
        );
        assert_eq!(fs::read(&dest).unwrap(), before);
        let backup = plan()
            .apply(root, "ok", journal.path(), None)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(backup).unwrap(), before);
        assert_eq!(fs::read(&dest).unwrap(), after);
        let mut pending = plan();
        pending.original = None;
        pending.replacing = false;
        // A newly mounted card of the same target type must not inherit a review.
        let saved = journal.path().join("old-mount");
        fs::rename(root, &saved).unwrap();
        fs::create_dir_all(root.join(
            "Nintendo 3DS/0123456789abcdef0123456789abcdef/0123456789abcdef0123456789abcdef/title",
        ))
        .unwrap();
        fs::create_dir_all(root.join("luma")).unwrap();
        fs::write(root.join("luma/config.ini"), b"[boot]").unwrap();
        fs::write(root.join("boot.firm"), b"Luma3DS v13.5").unwrap();
        assert_eq!(target(root).unwrap(), DeviceTarget::Nintendo3ds);
        assert!(batch::reviewed_mount(root, Some(&token)).is_err());
        assert!(
            pending
                .apply(root, "ok", journal.path(), None)
                .unwrap_err()
                .contains("changed")
        );
        assert!(!dest.exists());
    }
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    #[test]
    fn model_hints_require_exact_complete_boot_records_and_never_override_live_hardware() {
        use ConsoleModel::*;
        assert_eq!(last_boot_model(b"[INFO] AURA.boot_n3ds\r\n"), New3ds);
        assert_eq!(
            last_boot_model(b"[INFO] AURA.boot_n3ds\n[INFO] AURA.boot_o3ds\n[INFO] other\n"),
            Old3ds
        );
        assert_eq!(
            last_boot_model(
                b"noise [INFO] AURA.boot_n3ds\n[INFO] AURA.boot_o3ds-extra\n[INFO] AURA.boot_n3ds"
            ),
            Unknown
        );
        assert_eq!(
            last_boot_model(b"[INFO] AURA.boot_n3ds\n[INFO] AURA.boot_unknown\n"),
            Unknown
        );
        assert!(verify_receiver_model(None, Unknown).is_ok());
        assert!(verify_receiver_model(Some(New3ds), Unknown).is_err());
        assert!(verify_receiver_model(Some(New3ds), Old3ds).is_err());
        assert!(verify_receiver_model(Some(Old3ds), New3ds).is_err());
        assert!(verify_receiver_model(Some(Old3ds), Old3ds).is_ok());
    }
    #[test]
    fn rejects_model_specific_builds_on_unknown_or_wrong_hardware() {
        let entries=parse(br#"[{"slug":"demo","title":"Test","description":"New 3DS only","systems":["3DS"],"github":"Demo/One","downloads":{"Demo.3dsx":{}}}]"#).unwrap();
        assert_eq!(entries[0].requirements["Demo.3dsx"], "new");
        assert_eq!(
            requirement("demo", "New 3DS recommended", "test.cia"),
            "3ds"
        );
        assert_eq!(requirement("demo", "", "test-o3ds.3dsx"), "old");
        assert_eq!(requirement("demo", "", "test-n2dsxl.3dsx"), "new");
        assert_eq!(requirement("demo", "Works on 3DS only", "demo.cia"), "3ds");
        for description in [
            "Requires a New Nintendo 2DS XL",
            "N3DS required",
            "New 3DS/2DS only",
        ] {
            assert_eq!(requirement("demo", description, "test.3dsx"), "new");
        }
        assert!(!compatible("new", true, ConsoleModel::Old3ds));
        assert!(!compatible("new", true, ConsoleModel::Unknown));
        assert!(compatible("new", true, ConsoleModel::New3ds));
        assert!(!compatible("old", true, ConsoleModel::New3ds));
        assert!(!compatible("3ds", false, ConsoleModel::New3ds));
        assert!(compatible("ds", false, ConsoleModel::Unknown));
        let list = parse(br#"[{"slug":"demo","title":"Test","systems":["DSi"],"github":"Demo/One","downloads":{"Demo.nds":{}}}]"#).unwrap();
        assert_eq!(list[0].requirements["Demo.nds"], "dsi");
        assert!(!compatible("dsi", false, ConsoleModel::Unknown));
        assert!(compatible("dsi", true, ConsoleModel::New3ds));
        assert!(check_model(ConsoleModel::Old3ds, true, ConsoleModel::New3ds).is_ok());
        assert!(check_model(ConsoleModel::Old3ds, false, ConsoleModel::New3ds).is_err());
        assert_eq!(requirement("demo", "Requires DSi mode", "demo.nds"), "dsi");
    }
    #[test]
    fn local_presence_never_exports_aura_log_contents_or_uses_oversized_logs() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir_all(root.join("Nintendo 3DS/0123456789abcdef0123456789abcdef")).unwrap();
        let log = root.join("_aura/logs/aura.log");
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        fs::write(&log, b"[INFO] AURA.boot_n3ds\nprivate-log-data\n").unwrap();
        let read = || read_presence(&mut Device::Local(root.into()), true).unwrap();
        let observed = read();
        assert_eq!(observed.observed_model, ConsoleModel::New3ds);
        assert!(
            !serde_json::to_string(&observed)
                .unwrap()
                .contains("private-log-data")
        );
        fs::OpenOptions::new()
            .write(true)
            .open(&log)
            .unwrap()
            .set_len(70 * 1024)
            .unwrap();
        assert_eq!(read().observed_model, ConsoleModel::Unknown);
        #[cfg(unix)]
        {
            fs::remove_file(&log).unwrap();
            let outside = tempfile::NamedTempFile::new().unwrap();
            fs::write(outside.path(), b"[INFO] AURA.boot_o3ds\n").unwrap();
            std::os::unix::fs::symlink(outside.path(), &log).unwrap();
            assert_eq!(read().observed_model, ConsoleModel::Unknown);
        }
    }
    #[test]
    fn distinguishes_installed_content_from_save_folders_and_installers() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let path=root.join("Nintendo 3DS/0123456789abcdef0123456789abcdef/0123456789abcdef0123456789abcdef/title/00040000");
        fs::create_dir_all(path.join("00012300/content")).unwrap();
        fs::create_dir_all(path.join("00045600/data")).unwrap();
        fs::create_dir_all(root.join("cias")).unwrap();
        fs::write(root.join("boot.firm"), b"Luma3DS v13.5").unwrap();
        fs::write(root.join("cias/app.cia"), b"installer").unwrap();
        fs::write(path.join("00012300/content/file.app"), b"installed").unwrap();
        let p = presence(root, None, None).unwrap();
        assert_eq!(p.installed, [0x12300]);
        assert_eq!(p.files, ["cias/app.cia"]);
    }
}
