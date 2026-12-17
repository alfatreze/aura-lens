//! Console SD setup only. Never install to NAND, write a game save, or replace a shared bootstrap.
use crate::{batch, executor::VolumeWriteGuard, github, push};
use aura_lens_core::{DeviceTarget, parse_pico_loader_images, sha256_hex};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
};

const ROUTE: &str = "_aura/ds/route.txt";
const P7: &str = "_aura/picoLoader7.bin";
const P9: &str = "_aura/picoLoader9.bin";
const DB: &str = "_aura/ds/ROMList.h";
const DSX: &str = "3ds/Aura/Aura.3dsx";
const CIA: &str = "cias/Aura.cia";
const BRIDGE: &str = "_aura/AURA_TWL_BRIDGE.nds";
const BOOT: &str = "_nds/nds-bootstrap-release.nds";
const DB_SHA: &str = "b1a7a45e8b0bacc6aec1b1acd7ed2e1d02ff380c9cc2405d1268b393106f397b";
const DB_REV: &str = "f40a056d1af930adbda52850f41ef9fd3f16a059";
type Result<T> = std::result::Result<T, String>;
type Files = Vec<(&'static str, Vec<u8>)>;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Ask,
    Aura,
    Card,
}
impl Route {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Ask => b"ask\n",
            Self::Aura => b"aura\n",
            Self::Card => b"card\n",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Status {
    route: Route,
    boot: bool,
    runtime: bool,
    bridge: bool,
    aura: bool,
    available: bool,
    cfw: bool,
    token: String,
}

// The app signs this inventory into its executable. Never trust a replacement
// manifest placed alongside external resources at runtime.
const PROVENANCE: &str = include_str!("../../../packs/PROVENANCE.json");

pub fn bundled_file(bundle: &Path, name: &str) -> Result<Vec<u8>> {
    let inventory: serde_json::Value =
        serde_json::from_str(PROVENANCE).map_err(|e| e.to_string())?;
    let key = format!("ds/{name}");
    let row = inventory["embeddedBinaries"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["path"] == key))
        .ok_or("Unknown Aura component.")?;
    let len = row["sizeBytes"]
        .as_u64()
        .filter(|n| (512..=16 << 20).contains(n))
        .ok_or("Invalid Aura component size.")?;
    let err = || format!("Check {name} in the Lens app bundle. Reinstall Lens if it changed.");
    let path = bundle.join(name);
    if !fs::symlink_metadata(bundle).is_ok_and(|m| m.is_dir())
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == len)
    {
        return Err(err());
    }
    let mut bytes = Vec::with_capacity(len as usize);
    fs::File::open(path)
        .map_err(|_| err())?
        .take(len + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| err())?;
    if bytes.len() as u64 != len || row["sha256"] != sha256_hex(&bytes) {
        return Err(err());
    }
    Ok(bytes)
}

fn compatible_loader(p9: &[u8], p7: &[u8]) -> bool {
    parse_pico_loader_images(p9, p7).is_ok()
        && [b"/_pico/picoLoader7.bin\0", b"/_pico/picoLoader9.bin\0"]
            .iter()
            .all(|path| p7.windows(path.len()).any(|w| w == path.as_slice()))
}

fn console(root: &Path) -> Result<batch::Mount> {
    let identity = batch::mount(root)?;
    if identity.target != DeviceTarget::Nintendo3ds {
        return Err("Choose a 3DS console SD. Flashcart setup is separate.".into());
    }
    Ok(identity)
}

fn read(root: &Path, rel: &str, max: u64) -> Result<Option<Vec<u8>>> {
    batch::directory(root, rel, false)?;
    let path = root.join(rel);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() && m.len() <= max => {
            fs::read(&path).map(Some).map_err(|e| e.to_string())
        }
        _ => Err(format!("Check {rel} before continuing.")),
    }
}
fn nds(data: &[u8]) -> bool {
    if data.len() < 512 {
        return false;
    }
    [0x20, 0x30].iter().all(|&i| {
        let n = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        n(i) >= 512 && n(i + 4) > 0 && n(i + 12) > 0 && n(i) + n(i + 12) <= data.len()
    })
}
fn is_bridge(data: &[u8]) -> bool {
    nds(data)
        && data.get(12..16) == Some(b"HAUL")
        && data[18] == 3
        && data.get(0x230..0x238) == Some(&0x000300044841554cu64.to_le_bytes()[..])
}

pub fn inspect(root: &Path, bundle: &Path) -> Result<Status> {
    let id = console(root)?;
    let mut stamp = format!("{id:?}");
    let mut get = |rel, limit| -> Result<Vec<u8>> {
        let data = read(root, rel, limit)?;
        stamp.push_str(
            &data
                .as_deref()
                .map(sha256_hex)
                .unwrap_or_else(|| "-".into()),
        );
        Ok(data.unwrap_or_default())
    };
    let route = match get(ROUTE, 64)?.as_slice() {
        b"card\n" => Route::Card,
        b"aura\n" => Route::Aura,
        _ => Route::Ask,
    };
    let boot = get(BOOT, 16 << 20)?;
    if root.join(BOOT).exists() && !nds(&boot) {
        return Err("Existing nds-bootstrap looks damaged. Back it up and check it first.".into());
    }
    let p7 = get(P7, 256 << 10)?;
    let p9 = get(P9, 256 << 10)?;
    let db = get(DB, 1 << 20)?;
    let bridge = get(BRIDGE, 8 << 20)?;
    let dsx = get(DSX, 16 << 20)?;
    let cia = get(CIA, 16 << 20)?;
    let current_bridge = bundled_file(bundle, "AURA_TWL_BRIDGE.nds").ok();
    let current_dsx = bundled_file(bundle, "Aura.3dsx").ok();
    let current_cia = bundled_file(bundle, "Aura.cia").ok();
    Ok(Status {
        route,
        boot: nds(&boot),
        runtime: compatible_loader(&p9, &p7) && sha256_hex(&db) == DB_SHA,
        bridge: is_bridge(&bridge) && current_bridge.as_ref() == Some(&bridge),
        aura: current_dsx.as_ref() == Some(&dsx) && current_cia.as_ref() == Some(&cia),
        available: current_bridge.is_some() && current_dsx.is_some() && current_cia.is_some(),
        cfw: !get("boot.firm", 16 << 20)?.is_empty(),
        token: sha256_hex(stamp.as_bytes()),
    })
}

fn member(archive: &[u8], name: &str, limit: u64) -> Result<Vec<u8>> {
    let mut zip = crate::archive::open_zip(Cursor::new(archive))?;
    let mut found = None;
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(|e| e.to_string())?;
        if file
            .enclosed_name()
            .and_then(|p| p.file_name().map(|s| s == name))
            != Some(true)
        {
            continue;
        }
        if found.is_some() || file.is_dir() || file.size() > limit {
            return Err(format!("Invalid or duplicate {name}."));
        }
        let mut bytes = Vec::new();
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() as u64 > limit {
            return Err(format!("Invalid size for {name}."));
        }
        found = Some(bytes);
    }
    found.ok_or_else(|| format!("{name} missing from the release."))
}

async fn release(
    client: &reqwest::Client,
    cache: &Path,
    repo: &str,
    name: &str,
) -> Result<Vec<u8>> {
    // Fetch by tag so a new release cannot silently change the loader ABI.
    let tag = match repo {
        "LNH-team/pico-loader" => "v1.7.1",
        "DS-Homebrew/nds-bootstrap" => "v2.17.0",
        _ => return Err("Unknown runtime project.".into()),
    };
    let url = github::validate_github_url(&format!(
        "https://api.github.com/repos/{repo}/releases/tags/{tag}"
    ))?;
    let mut response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut details = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if details.len() + chunk.len() > 2 << 20 {
            return Err("Invalid release metadata.".into());
        }
        details.extend_from_slice(&chunk);
    }
    let release: github::GithubRelease =
        serde_json::from_slice(&details).map_err(|e| e.to_string())?;
    if release.tag_name != tag {
        return Err("Unexpected runtime release.".into());
    }
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == name && a.size > 0 && a.size <= 32 << 20)
        .ok_or_else(|| format!("No compatible {name} in {tag}."))?;
    if asset.browser_download_url
        != format!("https://github.com/{repo}/releases/download/{tag}/{name}")
    {
        return Err(format!("Unexpected source for {name}."));
    }
    let hash = github::asset_sha256_hex(asset)
        .ok_or_else(|| format!("No published checksum for {name}."))?;
    let info = github::download_and_cache_verified(
        client,
        cache,
        "ds-runtime",
        &hash,
        name,
        &asset.browser_download_url,
        Some(asset.size),
        Some(&hash),
    )
    .await?;
    let bytes =
        fs::read(cache.join("ds-runtime").join(&hash).join(name)).map_err(|e| e.to_string())?;
    if sha256_hex(&bytes) != info.sha256 || info.sha256 != hash {
        return Err("Download changed. Try again.".into());
    }
    Ok(bytes)
}

fn aura_files(bundle: &Path) -> Result<Files> {
    let bridge = bundled_file(bundle, "AURA_TWL_BRIDGE.nds")?;
    let dsx = bundled_file(bundle, "Aura.3dsx")?;
    let cia = bundled_file(bundle, "Aura.cia")?;
    if !is_bridge(&bridge) || !dsx.starts_with(b"3DSX") || cia.len() < 0x2020 {
        return Err("Check the bundled Aura build.".into());
    }
    Ok(vec![(DSX, dsx), (CIA, cia), (BRIDGE, bridge)])
}

async fn runtime(status: &Status, cache: &Path, bundle: &Path) -> Result<Files> {
    let mut files = aura_files(bundle)?;
    let client = github::build_client()?;
    if !status.boot {
        let zip = release(
            &client,
            cache,
            "DS-Homebrew/nds-bootstrap",
            "nds-bootstrap.zip",
        )
        .await?;
        let data = member(&zip, "nds-bootstrap-release.nds", 16 << 20)?;
        if !nds(&data) {
            return Err("Invalid nds-bootstrap executable.".into());
        }
        files.push((BOOT, data));
    }
    if !status.runtime {
        let zip = release(
            &client,
            cache,
            "LNH-team/pico-loader",
            "Pico_Loader_DSPICO.zip",
        )
        .await?;
        let p7 = member(&zip, "picoLoader7.bin", 256 << 10)?;
        let p9 = member(&zip, "picoLoader9.bin", 256 << 10)?;
        if !compatible_loader(&p9, &p7) {
            return Err(
                "The Pico Loader files don’t match Aura’s DS bridge. No files changed.".into(),
            );
        }
        // Read only the size data. No menu executable, UI or configuration is installed.
        let url = format!(
            "https://raw.githubusercontent.com/DS-Homebrew/TWiLightMenu/{DB_REV}/universal/include/ROMList.h"
        );
        github::download_and_cache_verified(
            &client,
            cache,
            "ds-runtime",
            DB_REV,
            "ROMList.h",
            &url,
            None,
            Some(DB_SHA),
        )
        .await?;
        let db = fs::read(cache.join("ds-runtime").join(DB_REV).join("ROMList.h"))
            .map_err(|e| e.to_string())?;
        if sha256_hex(&db) != DB_SHA {
            return Err("Save data table changed.".into());
        }
        files.extend([(P7, p7), (P9, p9), (DB, db)]);
    }
    Ok(files)
}

fn commit(
    root: &Path,
    bundle: &Path,
    token: &str,
    route: Route,
    mut files: Files,
) -> Result<Status> {
    let _guard = VolumeWriteGuard::acquire(root)?;
    let before = inspect(root, bundle)?;
    if before.token != token || !before.cfw {
        return Err("The card changed or boot.firm is missing. Review setup again.".into());
    }
    files.push((ROUTE, route.bytes().to_vec()));
    push::stage_locked(root, files)?;
    inspect(root, bundle)
}

pub async fn apply(
    root: &Path,
    cache: &Path,
    bundle: &Path,
    token: &str,
    route: Route,
    install: bool,
) -> Result<Status> {
    let status = inspect(root, bundle)?;
    if status.token != token || !status.cfw {
        return Err("Review the current console SD first.".into());
    }
    let files = if install {
        runtime(&status, cache, bundle).await?
    } else {
        vec![]
    };
    commit(root, bundle, token, route, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn fixture() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("Nintendo 3DS")).unwrap();
        fs::write(d.path().join("boot.firm"), b"mock").unwrap();
        d
    }
    #[test]
    fn only_a_reviewed_console_can_change_route() {
        let tmp = fixture();
        let d = tmp.path();
        let before = inspect(d, d).unwrap();
        assert_eq!(before.route, Route::Ask);
        let after = commit(d, d, &before.token, Route::Card, vec![]).unwrap();
        assert_eq!(after.route, Route::Card);
        assert!(commit(d, d, &before.token, Route::Aura, vec![]).is_err());
        assert_eq!(fs::read(d.join(ROUTE)).unwrap(), b"card\n");
        assert!(!d.join("_nds").exists());
        fs::remove_dir(d.join("Nintendo 3DS")).unwrap();
        fs::remove_file(d.join("boot.firm")).unwrap();
        fs::write(d.join("_picoboot.nds"), "demo").unwrap();
        assert!(inspect(d, d).is_err());
    }
    #[test]
    fn setup_leaves_profiles_saves_and_global_settings_alone() {
        let tmp = fixture();
        let d = tmp.path();
        let old = [
            "_aura/profiles.json",
            "roms/nds/a.sav",
            "_nds/nds-bootstrap.ini",
            "_pico/picoLoader7.bin",
        ];
        for file in old {
            fs::create_dir_all(d.join(file).parent().unwrap()).unwrap();
            fs::write(d.join(file), b"original").unwrap();
        }
        let mut bridge = vec![0; 1024];
        bridge[12..16].copy_from_slice(b"HAUL");
        bridge[18] = 3;
        for i in [32, 48] {
            bridge[i + 1] = 2;
            bridge[i + 4] = 4;
            bridge[i + 12] = 16;
        }
        bridge[0x230..0x238].copy_from_slice(&0x000300044841554cu64.to_le_bytes());
        assert!(is_bridge(&bridge));
        let bridge = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/ds/AURA_TWL_BRIDGE.nds"),
        )
        .unwrap();
        fs::write(d.join("AURA_TWL_BRIDGE.nds"), &bridge).unwrap();
        let token = inspect(d, d).unwrap().token;
        let s = commit(
            d,
            d,
            &token,
            Route::Aura,
            vec![(BRIDGE, bridge.clone()), (BOOT, bridge)],
        )
        .unwrap();
        assert!(s.bridge && s.boot && !s.runtime);
        for file in old {
            assert_eq!(fs::read(d.join(file)).unwrap(), b"original");
        }
        fs::write(d.join(BOOT), b"bad").unwrap();
        assert!(inspect(d, d).is_err());
    }
    #[test]
    fn resources_are_verified_and_cia_is_required() {
        let tmp = fixture();
        let d = tmp.path();
        let bundle = tempfile::tempdir().unwrap();
        let b = bundle.path();
        for name in [
            "Aura.3dsx",
            "Aura.cia",
            "AURA_TWL_BRIDGE.nds",
            "AuraProbe.nds",
            "LAUNCHER.nds",
        ] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../packs/ds")
                    .join(name),
                b.join(name),
            )
            .unwrap();
            assert!(bundled_file(b, name).is_ok());
        }
        assert!(bundled_file(b, "../Aura.cia").is_err());
        let files = aura_files(b).unwrap();
        let before = inspect(d, b).unwrap();
        let after = commit(d, b, &before.token, Route::Ask, files).unwrap();
        assert!(after.available && after.aura && after.bridge);
        fs::remove_file(d.join(CIA)).unwrap();
        assert!(!inspect(d, b).unwrap().aura);
        let mut stale = fs::read(b.join("Aura.cia")).unwrap();
        stale[100] ^= 1;
        fs::write(d.join(CIA), &stale).unwrap();
        assert!(!inspect(d, b).unwrap().aura);
        fs::write(b.join("Aura.cia"), stale).unwrap();
        assert!(aura_files(b).is_err());
        assert!(!inspect(d, b).unwrap().available);
    }

    #[test]
    fn preference_without_install_never_requires_or_stages_executables() {
        let tmp = fixture();
        let d = tmp.path();
        let before = inspect(d, d).unwrap();
        let after = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(apply(d, d, d, &before.token, Route::Card, false))
            .unwrap();
        assert_eq!(after.route, Route::Card);
        assert!(!d.join(DSX).exists() && !d.join(CIA).exists() && !d.join(BRIDGE).exists());
    }
    #[test]
    fn loader_contract_matches_the_bridge_without_using_the_flashcart_namespace() {
        let arm9 = vec![0xA5; 1024];
        let mut arm7 = vec![0; 0x800];
        arm7[..4].copy_from_slice(&0x0600_048Cu32.to_le_bytes());
        arm7[10..12].copy_from_slice(&3u16.to_le_bytes());
        assert!(parse_pico_loader_images(&arm9, &arm7).is_ok());
        assert!(!compatible_loader(&arm9, &arm7));
        arm7.extend_from_slice(b"/_pico/picoLoader7.bin\0");
        assert!(!compatible_loader(&arm9, &arm7));
        arm7.extend_from_slice(b"/_pico/picoLoader9.bin");
        assert!(!compatible_loader(&arm9, &arm7));
        arm7.push(0);
        assert!(compatible_loader(&arm9, &arm7));
        assert_eq!(P7, "_aura/picoLoader7.bin");
        assert_eq!(P9, "_aura/picoLoader9.bin");
    }

    #[test]
    fn archive_selection_requires_one_bounded_exact_match() {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in [
            "_pico/picoLoader7.bin",
            "other/picoLoader7.bin",
            "picoLoader9.bin",
        ] {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(b"payload").unwrap();
        }
        let bytes = archive.finish().unwrap().into_inner();
        assert!(member(&bytes, "picoLoader7.bin", 100).is_err());
        assert!(member(&bytes, "picoLoader9.bin", 2).is_err());
        assert_eq!(member(&bytes, "picoLoader9.bin", 20).unwrap(), b"payload");
    }
    #[cfg(unix)]
    #[test]
    fn linked_parent_is_blocked_before_writes() {
        let tmp = fixture();
        let d = tmp.path();
        let token = inspect(d, d).unwrap().token;
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), d.join("_aura")).unwrap();
        assert!(commit(d, d, &token, Route::Card, vec![]).is_err());
        assert!(!outside.path().join("ds").exists());
    }
    #[test]
    #[ignore = "read-only check against a mounted console and the packaged DEV resources"]
    fn packaged_console() {
        let path = std::env::var("LENS_READ_ONLY_CARD").unwrap();
        let bundle = std::env::var("LENS_DS_BUNDLE").unwrap();
        let files = aura_files(Path::new(&bundle)).unwrap();
        let state = inspect(Path::new(&path), Path::new(&bundle)).unwrap();
        println!(
            "Console SD · route {:?}, boot {}, runtime {}, current bridge {}, current Aura {}, boot.firm {}",
            state.route, state.boot, state.runtime, state.bridge, state.aura, state.cfw
        );
        // Only stage into a fresh fake console, never the mounted volume.
        let tmp = fixture();
        let token = inspect(tmp.path(), Path::new(&bundle)).unwrap().token;
        let staged = commit(tmp.path(), Path::new(&bundle), &token, Route::Ask, files).unwrap();
        assert!(staged.aura && staged.bridge && !staged.runtime);
    }
}
