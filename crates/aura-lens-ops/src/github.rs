use aura_lens_core::{
    ConsoleModel, DeviceTarget, MigrationPhaseId, Region, ResolvedArtifact, is_strict_hex64,
    sha256_hex, soundhax_filename,
};
use crate::atomic_fs;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const ALLOWED_GITHUB_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "raw.githubusercontent.com",
    "archive.flashcarts.net",
    "mirrors.flashcarts.net",
];

#[derive(Debug, Deserialize)]
pub(crate) struct GithubAsset {
    pub(crate) name: String,
    pub(crate) browser_download_url: String,
    pub(crate) size: u64,
    #[serde(default)]
    pub(crate) digest: Option<String>,
}

pub(crate) fn asset_sha256_hex(asset: &GithubAsset) -> Option<String> {
    let raw = asset.digest.as_deref()?.trim();
    let hex_part = raw.strip_prefix("sha256:").unwrap_or(raw).trim();
    if is_strict_hex64(hex_part) {
        Some(hex_part.to_ascii_lowercase())
    } else {
        None
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct GithubRelease {
    pub(crate) tag_name: String,
    pub(crate) assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamCheckResult {
    pub artifacts: BTreeMap<String, ResolvedArtifact>,
    pub warnings: Vec<String>,
}

pub fn validate_github_url(raw_url: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw_url).map_err(|e| format!("Invalid URL '{raw_url}': {e}"))?;
    if url.scheme() != "https" {
        return Err(format!("Only HTTPS URLs are permitted: {raw_url}"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!("URL userinfo is not allowed: {raw_url}"));
    }
    if url.port().is_some() {
        return Err(format!("Non-standard ports are not allowed: {raw_url}"));
    }
    let host = url
        .host_str()
        .ok_or_else(|| format!("URL has no host: {raw_url}"))?
        .to_ascii_lowercase();
    if !ALLOWED_GITHUB_HOSTS.contains(&host.as_str()) {
        return Err(format!("Host '{host}' is outside the GitHub allowlist"));
    }
    Ok(url)
}

pub(crate) fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("aura-lens/0.1 (Tau-Omega-compatible)")
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                return attempt.error("Too many redirects");
            }
            if let Err(err) = validate_github_url(attempt.url().as_str()) {
                return attempt.error(err);
            }
            attempt.follow()
        }))
        .build()
        .map_err(|e| format!("Could not initialize HTTP client: {e}"))
}

fn parse_semver_parts(ver: &str) -> Vec<u32> {
    let trimmed = ver.trim().trim_start_matches(|c: char| c == 'v' || c == 'V');
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    core.split('.')
        .filter_map(|seg| seg.trim().parse::<u32>().ok())
        .collect()
}

/// Returns true when `installed` semantic version is `>=` `latest` (e.g. `"13.3.3-abcd"` >= `"v13.3.3"`).
pub fn is_version_at_least(installed: &str, latest: &str) -> bool {
    let inst = parse_semver_parts(installed);
    let lat = parse_semver_parts(latest);
    if inst.is_empty() || lat.is_empty() {
        return false;
    }
    let len = inst.len().max(lat.len());
    for i in 0..len {
        let a = *inst.get(i).unwrap_or(&0);
        let b = *lat.get(i).unwrap_or(&0);
        if a > b {
            return true;
        }
        if a < b {
            return false;
        }
    }
    true
}

static CFW_TAG_CACHE: OnceLock<Mutex<Option<(Instant, Option<String>, Option<String>)>>> =
    OnceLock::new();

/// Queries GitHub for latest `LumaTeam/Luma3DS` and `d0k3/GodMode9` tags with a 15-minute
/// in-memory cache and a 4-second timeout so offline sessions fail fast without blocking UI.
pub async fn fetch_latest_3ds_cfw_tags() -> (Option<String>, Option<String>) {
    let cache = CFW_TAG_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((ts, luma, gm9)) = &*guard
        && ts.elapsed() < Duration::from_secs(900)
    {
        return (luma.clone(), gm9.clone());
    }

    let Ok(client) = Client::builder()
        .user_agent("aura-lens/0.1 (Tau-Omega-compatible)")
        .timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                return attempt.error("Too many redirects");
            }
            if let Err(err) = validate_github_url(attempt.url().as_str()) {
                return attempt.error(err);
            }
            attempt.follow()
        }))
        .build()
    else {
        return (None, None);
    };

    let luma_res = fetch_latest_release(&client, "LumaTeam/Luma3DS").await;
    let gm9_res = fetch_latest_release(&client, "d0k3/GodMode9").await;
    let luma_tag = luma_res.ok().map(|r| r.tag_name);
    let gm9_tag = gm9_res.ok().map(|r| r.tag_name);

    if (luma_tag.is_some() || gm9_tag.is_some())
        && let Ok(mut guard) = cache.lock()
    {
        *guard = Some((Instant::now(), luma_tag.clone(), gm9_tag.clone()));
    }
    (luma_tag, gm9_tag)
}

const UNKNOWN_SIZE_LIMIT: u64 = 128 << 20;
const MAX_ARTIFACT_BYTES: u64 = 512 << 20;

fn download_limit(expected_size: Option<u64>) -> Result<u64,String> {
    match expected_size {
        Some(size @ 1..=MAX_ARTIFACT_BYTES) => Ok(size),
        Some(_) => Err("Invalid or oversized software package.".into()),
        None => Ok(UNKNOWN_SIZE_LIMIT),
    }
}

async fn bounded_response(mut response: reqwest::Response, limit:u64) -> Result<Vec<u8>,String> {
    if response.content_length().is_some_and(|n| n > limit) {
        return Err("Download exceeds the allowed size.".into());
    }
    let mut bytes=Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e|format!("Download interrupted: {e}"))? {
        if chunk.len() as u64 > limit - bytes.len() as u64 {
            return Err("Download exceeds the allowed size.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(crate) async fn fetch_latest_release(client: &Client, repo: &str) -> Result<GithubRelease, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    validate_github_url(&url)?;
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed querying {repo}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API returned {} for {repo}", resp.status()));
    }
    serde_json::from_slice::<GithubRelease>(&bounded_response(resp,4 << 20).await?)
        .map_err(|e| format!("Invalid JSON from {repo}: {e}"))
}

fn cache_sha_sidecar_path(dest_file: &Path) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.sha256", dest_file.display()))
}

/// Verifies a cached artifact file on disk against optional expected byte size, expected SHA-256,
/// and companion `.sha256` sidecar. Rejects unpinned cache entries lacking both `expected_sha256`
/// and a valid companion `.sha256` sidecar (`P1-15`).
pub fn verify_cached_artifact_file(
    dest_file: &Path,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(dest_file)
        .map_err(|e| format!("Cached artifact missing ({}): {e}", dest_file.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!(
            "Cached artifact {} is not a regular file.",
            dest_file.display()
        ));
    }
    let limit = download_limit(expected_size)?;
    if meta.len() > limit { return Err("Cached artifact exceeds the allowed size.".into()); }
    let mut existing = Vec::new();
    File::open(dest_file).and_then(|f| f.take(limit+1).read_to_end(&mut existing))
        .map_err(|e| format!("Failed reading cached {}: {e}", dest_file.display()))?;
    if existing.len() as u64 > limit {return Err("Cached artifact exceeds the allowed size.".into());}
    if existing.is_empty() {
        return Err(format!("Cached artifact {} is empty.", dest_file.display()));
    }
    if let Some(sz) = expected_size
        && existing.len() as u64 != sz
    {
        return Err(format!(
            "Cached artifact {} size mismatch (expected {sz} bytes, got {}).",
            dest_file.display(),
            existing.len()
        ));
    }

    let actual_sha = sha256_hex(&existing);
    let mut verified_by_hash = false;

    if let Some(exp_sha) = expected_sha256 {
        let exp_lower = exp_sha.trim().to_ascii_lowercase();
        if !is_strict_hex64(&exp_lower) {
            return Err(format!(
                "Invalid expected SHA-256 digest '{exp_sha}' for {}.",
                dest_file.display()
            ));
        }
        if actual_sha != exp_lower {
            return Err(format!(
                "Cached artifact {} failed SHA-256 verification (expected {exp_lower}, got {actual_sha}).",
                dest_file.display()
            ));
        }
        verified_by_hash = true;
    }

    let sidecar = cache_sha_sidecar_path(dest_file);
    match fs::symlink_metadata(&sidecar) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed inspecting cache SHA sidecar {}: {e}",
                sidecar.display()
            ));
        }
        Ok(sc_meta) => {
            if sc_meta.file_type().is_symlink() || !sc_meta.is_file() || sc_meta.len() > 1024 {
                return Err(format!(
                    "Cache SHA sidecar {} is not a regular file.",
                    sidecar.display()
                ));
            }
            let recorded = fs::read_to_string(&sidecar).map_err(|e| {
                format!("Failed reading cache SHA sidecar {}: {e}", sidecar.display())
            })?;
            let recorded_lower = recorded.trim().to_ascii_lowercase();
            if !is_strict_hex64(&recorded_lower) || actual_sha != recorded_lower {
                return Err(format!(
                    "Cached artifact {} failed companion SHA-256 sidecar verification.",
                    dest_file.display()
                ));
            }
            verified_by_hash = true;
        }
    }

    if !verified_by_hash {
        return Err(format!(
            "Cached artifact {} lacks an expected SHA-256 pin or companion .sha256 sidecar.",
            dest_file.display()
        ));
    }

    Ok(existing)
}

pub(crate) async fn download_and_cache(
    client: &Client,
    cache_dir: &Path,
    id: &str,
    version_tag: &str,
    filename: &str,
    download_url: &str,
) -> Result<ResolvedArtifact, String> {
    download_and_cache_verified(
        client,
        cache_dir,
        id,
        version_tag,
        filename,
        download_url,
        None,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_and_cache_verified(
    client: &Client,
    cache_dir: &Path,
    id: &str,
    version_tag: &str,
    filename: &str,
    download_url: &str,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
) -> Result<ResolvedArtifact, String> {
    let url = validate_github_url(download_url)?;
    // No automatic downloads from unresolved flashcart mirrors. Apply the same
    // policy before reusing a cache entry from an older Lens version.
    let provenance: serde_json::Value =
        serde_json::from_str(include_str!("../../../packs/PROVENANCE.json"))
            .map_err(|_| "Cannot verify package provenance.")?;
    let unreviewed = provenance["externalDownloads"]
        .as_array()
        .ok_or("Missing package provenance.")?
        .iter()
        .filter(|entry| entry["provenanceStatus"] == "review-required")
        .any(|entry| {
            // A group ID can also be the package key. Treat case variants
            // identically on case-insensitive cache volumes.
            std::iter::once(&entry["id"])
                .chain(entry["artifactIds"].as_array().into_iter().flatten())
                .any(|key| key.as_str().is_some_and(|s| s.eq_ignore_ascii_case(id)))
        });
    if unreviewed
        || matches!(url.host_str(), Some("archive.flashcarts.net" | "mirrors.flashcarts.net"))
        || url.path().to_ascii_lowercase().starts_with("/sanrax/ysmenu-custom-packages/")
    {
        return Err("Automatic download unavailable while this package’s origin and license are under review.".into());
    }
    let safe_tag: String = version_tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    download_limit(expected_size)?;
    for segment in [id, &safe_tag, filename] {
        if segment.contains('/') || segment.trim()!=segment {
            return Err("Invalid software cache path.".into());
        }
        aura_lens_core::validate_rel_path(segment).map_err(|e| e.message)?;
    }
    fs::create_dir_all(cache_dir).map_err(|e|e.to_string())?;
    let dest_file = crate::executor::resolve_confined_card_path(cache_dir,&format!("{id}/{safe_tag}/{filename}"))?;
    let dest_dir = dest_file.parent().ok_or("Missing cache folder.")?;
    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Failed creating cache dir {}: {e}", dest_dir.display()))?;

    let bytes = match verify_cached_artifact_file(&dest_file, expected_size, expected_sha256) {
        Ok(existing) => existing,
        Err(_) => fetch_bytes_verified(client, url, &dest_file, expected_size, expected_sha256).await?,
    };

    Ok(ResolvedArtifact {
        id: id.into(),
        version_tag: version_tag.into(),
        filename: filename.into(),
        sha256: sha256_hex(&bytes),
        size_bytes: bytes.len() as u64,
        download_url: download_url.into(),
    })
}

async fn fetch_bytes_verified(
    client: &Client,
    url: reqwest::Url,
    dest_file: &Path,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| format!("Failed downloading {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed ({}) for {url}", resp.status()));
    }
    let bytes = bounded_response(resp,download_limit(expected_size)?).await?;
    if bytes.is_empty() {
        return Err(format!("Downloaded empty artifact from {url}"));
    }
    if let Some(sz) = expected_size
        && bytes.len() as u64 != sz
    {
        return Err(format!(
            "Downloaded artifact from {url} has unexpected size (expected {sz} bytes, got {})",
            bytes.len()
        ));
    }
    let actual_sha = sha256_hex(&bytes);
    if let Some(exp_sha) = expected_sha256 {
        let exp_lower = exp_sha.trim().to_ascii_lowercase();
        if actual_sha != exp_lower {
            return Err(format!(
                "Downloaded artifact from {url} failed SHA-256 verification (expected {exp_lower}, got {actual_sha})"
            ));
        }
    }

    let mut tmp = tempfile::NamedTempFile::new_in(dest_file.parent().ok_or("Missing cache folder.")?)
        .map_err(|e|format!("Cannot stage cache download: {e}"))?;
    tmp.write_all(&bytes).map_err(|e|format!("Cannot write cache download: {e}"))?;
    tmp.as_file().sync_all().map_err(|e|format!("Cannot flush cache download: {e}"))?;
    let mut digest = sha2::Sha256::default();
    let mut reader = tmp.reopen().map_err(|e|e.to_string())?;
    let len = std::io::copy(&mut reader,&mut digest).map_err(|e|e.to_string())?;
    use sha2::Digest;
    if len != bytes.len() as u64 || format!("{:x}",digest.finalize()) != actual_sha {
        return Err("Cache readback SHA-256 mismatch.".into());
    }
    tmp.persist(dest_file).map_err(|e|format!("Failed finalizing cache file: {e}"))?;
    let sidecar_bytes = format!("{actual_sha}\n");
    let expected_sidecar = sidecar_bytes.as_bytes();
    atomic_fs::write_validated_atomic(&cache_sha_sidecar_path(dest_file), expected_sidecar, |b| {
        b == expected_sidecar
    })?;
    Ok(bytes)
}

/// Explicitly checks and downloads the latest official upstream releases needed for 3DS migration.
pub async fn check_and_fetch_upstream(
    cache_dir: &Path,
    region: Region,
    model: ConsoleModel,
    firmware: Option<&str>,
) -> Result<UpstreamCheckResult, String> {
    let client = build_client()?;
    let mut artifacts = BTreeMap::new();
    let mut warnings = Vec::new();

    // 1. Luma3DS
    let luma_rel = fetch_latest_release(&client, "LumaTeam/Luma3DS").await?;
    let luma_asset = luma_rel
        .assets
        .iter()
        .find(|a| a.name.starts_with("Luma3DS") && a.name.ends_with(".zip"))
        .ok_or_else(|| {
            "Could not find Luma3DS*.zip in LumaTeam/Luma3DS latest release".to_string()
        })?;
    artifacts.insert(
        "luma3ds".into(),
        download_and_cache(
            &client,
            cache_dir,
            "luma3ds",
            &luma_rel.tag_name,
            &luma_asset.name,
            &luma_asset.browser_download_url,
        )
        .await?,
    );

    // 2. boot9strap (exclude -dev and -ntr)
    let b9s_rel = fetch_latest_release(&client, "SciresM/boot9strap").await?;
    let b9s_asset = b9s_rel
        .assets
        .iter()
        .find(|a| {
            a.name.starts_with("boot9strap-")
                && a.name.ends_with(".zip")
                && !a.name.contains("-dev")
                && !a.name.contains("-ntr")
        })
        .ok_or_else(|| "Could not find standard boot9strap-*.zip asset".to_string())?;
    artifacts.insert(
        "boot9strap".into(),
        download_and_cache(
            &client,
            cache_dir,
            "boot9strap",
            &b9s_rel.tag_name,
            &b9s_asset.name,
            &b9s_asset.browser_download_url,
        )
        .await?,
    );

    // 3. SafeB9SInstaller
    let safe_rel = fetch_latest_release(&client, "d0k3/SafeB9SInstaller").await?;
    let safe_asset = safe_rel
        .assets
        .iter()
        .find(|a| a.name.starts_with("SafeB9SInstaller-") && a.name.ends_with(".zip"))
        .ok_or_else(|| "Could not find SafeB9SInstaller-*.zip asset".to_string())?;
    artifacts.insert(
        "safeb9sinstaller".into(),
        download_and_cache(
            &client,
            cache_dir,
            "safeb9sinstaller",
            &safe_rel.tag_name,
            &safe_asset.name,
            &safe_asset.browser_download_url,
        )
        .await?,
    );

    // 4. universal-otherapp
    let otherapp_rel = fetch_latest_release(&client, "TuxSH/universal-otherapp").await?;
    let otherapp_asset = otherapp_rel
        .assets
        .iter()
        .find(|a| a.name == "otherapp.bin")
        .ok_or_else(|| "Could not find otherapp.bin in TuxSH/universal-otherapp".to_string())?;
    artifacts.insert(
        "otherapp".into(),
        download_and_cache(
            &client,
            cache_dir,
            "otherapp",
            &otherapp_rel.tag_name,
            &otherapp_asset.name,
            &otherapp_asset.browser_download_url,
        )
        .await?,
    );

    // 5. GodMode9
    let gm9_rel = fetch_latest_release(&client, "d0k3/GodMode9").await?;
    let gm9_asset = gm9_rel
        .assets
        .iter()
        .find(|a| a.name.starts_with("GodMode9-") && a.name.ends_with(".zip"))
        .ok_or_else(|| "Could not find GodMode9-*.zip asset".to_string())?;
    artifacts.insert(
        "godmode9".into(),
        download_and_cache(
            &client,
            cache_dir,
            "godmode9",
            &gm9_rel.tag_name,
            &gm9_asset.name,
            &gm9_asset.browser_download_url,
        )
        .await?,
    );

    // 6. hacks-guide/finalize
    let fin_rel = fetch_latest_release(&client, "hacks-guide/finalize").await?;
    let fin_helper = fin_rel
        .assets
        .iter()
        .find(|a| a.name == "x_finalize_helper.firm")
        .ok_or_else(|| {
            "Could not find x_finalize_helper.firm in hacks-guide/finalize".to_string()
        })?;
    let fin_romfs = fin_rel
        .assets
        .iter()
        .find(|a| a.name == "finalize.romfs")
        .ok_or_else(|| "Could not find finalize.romfs in hacks-guide/finalize".to_string())?;
    artifacts.insert(
        "finalize".into(),
        download_and_cache(
            &client,
            cache_dir,
            "finalize",
            &fin_rel.tag_name,
            &fin_helper.name,
            &fin_helper.browser_download_url,
        )
        .await?,
    );
    artifacts.insert(
        "finalize_romfs".into(),
        download_and_cache(
            &client,
            cache_dir,
            "finalize_romfs",
            &fin_rel.tag_name,
            &fin_romfs.name,
            &fin_romfs.browser_download_url,
        )
        .await?,
    );

    // 7. Soundhax (optional if region/model not yet known)
    match soundhax_filename(region, model, firmware) {
        Ok(sh_name) => {
            let url =
                format!("https://raw.githubusercontent.com/nedwill/soundhax/master/{sh_name}");
            let art = download_and_cache(&client, cache_dir, "soundhax", "master", &sh_name, &url)
                .await?;
            artifacts.insert("soundhax".into(), art);
        }
        Err(e) => {
            warnings.push(format!("Skipped Soundhax download: {}", e.message));
        }
    }

    let _ = luma_asset.size;
    Ok(UpstreamCheckResult {
        artifacts,
        warnings,
    })
}

/// Validates and caches a user-selected local `.uf2` firmware file for flashing onto `RPI-RP2`.
pub fn stage_local_uf2(cache_dir: &Path, local_path: &Path) -> Result<ResolvedArtifact, String> {
    if !local_path.is_file() {
        return Err(format!(
            "Selected UF2 file does not exist: {}",
            local_path.display()
        ));
    }
    let meta = fs::metadata(local_path)
        .map_err(|e| format!("Failed inspecting UF2 file {}: {e}", local_path.display()))?;
    if meta.len() < 512 || meta.len() > 16 * 1024 * 1024 {
        return Err(
            "Selected file size is outside valid RP2040 UF2 bounds (512 B – 16 MB).".into(),
        );
    }
    let bytes = fs::read(local_path)
        .map_err(|e| format!("Failed reading UF2 file {}: {e}", local_path.display()))?;
    if bytes.len() < 512 || &bytes[0..4] != b"UF2\n" {
        return Err("Selected file does not have a valid UF2 magic header (UF2\\n).".into());
    }
    let raw_name = local_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("custom.uf2");
    let filename: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dest_dir = cache_dir.join("custom_local_uf2").join("local");
    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Failed creating UF2 cache dir {}: {e}", dest_dir.display()))?;
    let dest_file = dest_dir.join(&filename);
    fs::write(&dest_file, &bytes)
        .map_err(|e| format!("Failed caching UF2 file {}: {e}", dest_file.display()))?;
    Ok(ResolvedArtifact {
        id: "custom_local_uf2".into(),
        version_tag: "local".into(),
        filename,
        sha256: sha256_hex(&bytes),
        size_bytes: bytes.len() as u64,
        download_url: "local://uf2".into(),
    })
}

/// Fetches official upstream packages for the selected device target (and optional specific phase).
pub async fn check_and_fetch_upstream_for_target(
    cache_dir: &Path,
    target: DeviceTarget,
    phase: Option<MigrationPhaseId>,
    region: Region,
    model: ConsoleModel,
    firmware: Option<&str>,
) -> Result<UpstreamCheckResult, String> {
    if let Some(ph) = phase
        && !ph.is_3ds_phase()
    {
        return fetch_for_flashcart_phase(cache_dir, target, ph).await;
    }
    match target {
        DeviceTarget::Nintendo3ds | DeviceTarget::Unknown => {
            check_and_fetch_upstream(cache_dir, region, model, firmware).await
        }
        DeviceTarget::M3dsReal => fetch_m3ds_upstream(cache_dir).await,
        DeviceTarget::DspicoSd => fetch_dspico_sd_upstream(cache_dir).await,
        DeviceTarget::DspicoUf2 => fetch_dspico_uf2_upstream(cache_dir).await,
        _ => Err(
            "Select a setup option first so only the exact packages needed for that flashcart are downloaded."
                .into(),
        ),
    }
}

pub(crate) async fn fetch_pico_loader_asset(
    client: &Client,
    cache_dir: &Path,
    artifact_id: &str,
    asset_name: &str,
) -> Result<ResolvedArtifact, String> {
    let rel = fetch_latest_release(client, "LNH-team/pico-loader").await?;
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| format!("Could not find {asset_name} in LNH-team/pico-loader"))?;
    let digest = asset_sha256_hex(asset);
    download_and_cache_verified(
        client,
        cache_dir,
        artifact_id,
        &rel.tag_name,
        &asset.name,
        &asset.browser_download_url,
        (asset.size > 0).then_some(asset.size),
        digest.as_deref(),
    )
    .await
}

pub(crate) async fn fetch_sanrax_ysmenu_asset(
    client: &Client,
    cache_dir: &Path,
    artifact_id: &str,
    asset_name: &str,
) -> Result<ResolvedArtifact, String> {
    let rel = fetch_latest_release(client, "Sanrax/YSMenu-Custom-Packages").await?;
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| format!("Could not find {asset_name} in Sanrax/YSMenu-Custom-Packages"))?;
    let digest = asset_sha256_hex(asset);
    download_and_cache_verified(
        client,
        cache_dir,
        artifact_id,
        &rel.tag_name,
        &asset.name,
        &asset.browser_download_url,
        (asset.size > 0).then_some(asset.size),
        digest.as_deref(),
    )
    .await
}

pub(crate) async fn fetch_akmenu_next_asset_by_id(
    client: &Client,
    cache_dir: &Path,
    artifact_id: &str,
    asset_name: &str,
) -> Result<ResolvedArtifact, String> {
    let rel = fetch_latest_release(client, "coderkei/akmenu-next").await?;
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| format!("Could not find {asset_name} in coderkei/akmenu-next"))?;
    let digest = asset_sha256_hex(asset);
    download_and_cache_verified(
        client,
        cache_dir,
        artifact_id,
        &rel.tag_name,
        &asset.name,
        &asset.browser_download_url,
        (asset.size > 0).then_some(asset.size),
        digest.as_deref(),
    )
    .await
}

async fn fetch_for_flashcart_phase(
    cache_dir: &Path,
    target: DeviceTarget,
    phase: MigrationPhaseId,
) -> Result<UpstreamCheckResult, String> {
    let client = build_client()?;
    let mut artifacts = BTreeMap::new();
    let warnings = Vec::new();

    match phase {
        MigrationPhaseId::M3SakuraYsmenuDualBoot => {
            artifacts.insert(
                "m3_sakura".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "m3_sakura",
                    "1.49a",
                    "m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
                    "https://archive.flashcarts.net/m3adapter.com/m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
                )
                .await?,
            );
            artifacts.insert(
                "m3_ysmenu".into(),
                fetch_sanrax_ysmenu_asset(
                    &client,
                    cache_dir,
                    "m3_ysmenu",
                    "iTouchDS_YSMenu_7.06.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::M3YsmenuStandalone => {
            artifacts.insert(
                "m3_ysmenu_autoboot".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "m3_ysmenu_autoboot",
                    "latest",
                    "M3_YSMenu_autoboot_package.zip",
                    "https://mirrors.flashcarts.net/archive/YSMenu/M3_YSMenu_autoboot_package.zip",
                )
                .await?,
            );
            artifacts.insert(
                "m3_ysmenu".into(),
                fetch_sanrax_ysmenu_asset(
                    &client,
                    cache_dir,
                    "m3_ysmenu",
                    "iTouchDS_YSMenu_7.06.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::M3PicoLauncher => {
            artifacts.insert(
                "pico_m3_package".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "pico_m3_package",
                    "latest",
                    "pico_package_M3DS.zip",
                    "https://mirrors.flashcarts.net/pico-builds/pico_package_M3DS.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::M3AkmenuNext => {
            artifacts.insert(
                "akmenu_next".into(),
                fetch_akmenu_next_asset_by_id(
                    &client,
                    cache_dir,
                    "akmenu_next",
                    "akmenu-next-flashcart.zip",
                )
                .await?,
            );
            artifacts.insert(
                "pico_loader_m3ds".into(),
                fetch_pico_loader_asset(
                    &client,
                    cache_dir,
                    "pico_loader_m3ds",
                    "Pico_Loader_M3DS.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::DspicoSdSetup => {
            let launcher_rel = fetch_latest_release(&client, "LNH-team/pico-launcher").await?;
            let launcher_asset = launcher_rel
                .assets
                .iter()
                .find(|a| a.name == "Pico_Launcher.zip")
                .ok_or_else(|| {
                    "Could not find Pico_Launcher.zip in LNH-team/pico-launcher".to_string()
                })?;
            artifacts.insert(
                "pico_launcher".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "pico_launcher",
                    &launcher_rel.tag_name,
                    &launcher_asset.name,
                    &launcher_asset.browser_download_url,
                )
                .await?,
            );
            artifacts.insert(
                "pico_loader_dspico".into(),
                fetch_pico_loader_asset(
                    &client,
                    cache_dir,
                    "pico_loader_dspico",
                    "Pico_Loader_DSPICO.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::DspicoAkmenuNext => {
            artifacts.insert(
                "akmenu_next_pico".into(),
                fetch_akmenu_next_asset_by_id(
                    &client,
                    cache_dir,
                    "akmenu_next_pico",
                    "akmenu-next-pico.zip",
                )
                .await?,
            );
            artifacts.insert(
                "pico_loader_dspico".into(),
                fetch_pico_loader_asset(
                    &client,
                    cache_dir,
                    "pico_loader_dspico",
                    "Pico_Loader_DSPICO.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::DspicoUf2Flash => {
            return fetch_dspico_uf2_upstream(cache_dir).await;
        }
        MigrationPhaseId::DspicoUf2Devkit => {
            let fw_rel = fetch_latest_release(&client, "coderkei/dspico-hybrid-fw").await?;
            let fw_asset = fw_rel
                .assets
                .iter()
                .find(|a| a.name == "DSpico-profi200-dev.uf2")
                .ok_or_else(|| {
                    "Could not find DSpico-profi200-dev.uf2 in coderkei/dspico-hybrid-fw"
                        .to_string()
                })?;
            artifacts.insert(
                "dspico_devkit_fw".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "dspico_devkit_fw",
                    &fw_rel.tag_name,
                    &fw_asset.name,
                    &fw_asset.browser_download_url,
                )
                .await?,
            );
        }
        MigrationPhaseId::DspicoUf2Custom => {
            return Ok(UpstreamCheckResult {
                artifacts,
                warnings,
            });
        }
        MigrationPhaseId::FlashcartPicoLauncher => {
            let (id, file) = match target {
                DeviceTarget::Ace3dsR4ils => ("pico_ace3ds", "pico_package_ACE3DS.zip"),
                DeviceTarget::DsttiDemon
                | DeviceTarget::DsttiClone
                | DeviceTarget::SupercardDsone => ("pico_dstt", "pico_package_DSTT.zip"),
                DeviceTarget::R4idsCn | DeviceTarget::Acekard2i | DeviceTarget::Bl2ckClone => {
                    ("pico_ak2", "pico_package_AK2.zip")
                }
                DeviceTarget::R4Original => ("pico_r4", "pico_package_R4.zip"),
                DeviceTarget::M3iZeroG003 => ("pico_g003", "pico_package_G003.zip"),
                DeviceTarget::M3dsReal => ("pico_m3_package", "pico_package_M3DS.zip"),
                _ => {
                    return Err(
                        "Pico-Launcher standalone package does not match this target.".into(),
                    );
                }
            };
            let url = format!("https://mirrors.flashcarts.net/pico-builds/{file}");
            artifacts.insert(
                id.into(),
                download_and_cache(&client, cache_dir, id, "latest", file, &url).await?,
            );
        }
        MigrationPhaseId::FlashcartAkmenuNext => {
            let (loader_id, loader_asset) = match target {
                DeviceTarget::Ace3dsR4ils => ("pico_loader_ace3ds", "Pico_Loader_ACE3DS.zip"),
                DeviceTarget::DsttiDemon
                | DeviceTarget::DsttiClone
                | DeviceTarget::SupercardDsone => ("pico_loader_dstt", "Pico_Loader_DSTT.zip"),
                DeviceTarget::R4idsCn | DeviceTarget::Bl2ckClone => {
                    ("pico_loader_ak2", "Pico_Loader_AK2.zip")
                }
                DeviceTarget::R4Original => ("pico_loader_r4", "Pico_Loader_R4.zip"),
                DeviceTarget::M3iZeroG003 => ("pico_loader_g003", "Pico_Loader_G003.zip"),
                DeviceTarget::EzflashParallel => ("pico_loader_ezp", "Pico_Loader_EZP.zip"),
                _ => return Err("AKMenu-Next flashcart loader does not match this target.".into()),
            };
            artifacts.insert(
                "akmenu_next".into(),
                fetch_akmenu_next_asset_by_id(
                    &client,
                    cache_dir,
                    "akmenu_next",
                    "akmenu-next-flashcart.zip",
                )
                .await?,
            );
            artifacts.insert(
                loader_id.into(),
                fetch_pico_loader_asset(&client, cache_dir, loader_id, loader_asset).await?,
            );
        }
        MigrationPhaseId::FlashcartWoodR4 => {
            let (id, tag, file, url) = match target {
                DeviceTarget::Ace3dsR4ils => (
                    "ace_wood",
                    "1.62",
                    "Ace3DS+_R4iLS_Wood_R4_1.62.zip",
                    "https://archive.flashcarts.net/Ace3DS+_R4iLS/Ace3DS+_R4iLS_Wood_R4_1.62.zip",
                ),
                DeviceTarget::R4idsCn => (
                    "r4ids_wood",
                    "1.64",
                    "r4ids.cn_Wood_R4_1.64.zip",
                    "https://archive.flashcarts.net/r4ids.cn/r4ids.cn_Wood_R4_1.64.zip",
                ),
                DeviceTarget::R4Original => (
                    "r4ds_wood",
                    "1.62",
                    "R4DS_Wood_R4_1.62.zip",
                    "https://archive.flashcarts.net/R4_original_M3_Simply/R4DS_Wood_R4_1.62.zip",
                ),
                _ => return Err("Wood R4 is not compatible with this flashcart target.".into()),
            };
            artifacts.insert(
                id.into(),
                download_and_cache(&client, cache_dir, id, tag, file, url).await?,
            );
        }
        MigrationPhaseId::FlashcartR4iMenu43 => {
            artifacts.insert(
                "demon_r4imenu_43".into(),
                fetch_sanrax_ysmenu_asset(
                    &client,
                    cache_dir,
                    "demon_r4imenu_43",
                    "r4isdhc.com_DEMON_4.3.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartR4iMenu187 => {
            artifacts.insert(
                "demon_r4imenu_187".into(),
                fetch_sanrax_ysmenu_asset(
                    &client,
                    cache_dir,
                    "demon_r4imenu_187",
                    "r4i-sdhc.com_DEMON_1.87b.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartDemonYsmenu => {
            artifacts.insert(
                "demon_ysmenu".into(),
                fetch_sanrax_ysmenu_asset(
                    &client,
                    cache_dir,
                    "demon_ysmenu",
                    "DEMON_YSMenu_7.06.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartAkaio => {
            artifacts.insert(
                "akaio".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "akaio",
                    "1.9.0",
                    "AKAIO_1.9.0-20121129.zip",
                    "https://archive.flashcarts.net/acekard.com/AceKard_2i/AKAIO_1.9.0-20121129.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartBl2ck => {
            artifacts.insert(
                "bl2ck".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "bl2ck",
                    "1.31.0",
                    "BL2CK_1.31.0.zip",
                    "https://archive.flashcarts.net/BL2CK/BL2CK_1.31.0.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartEos => {
            let (id, tag, file, url) = match target {
                DeviceTarget::SupercardDsone => (
                    "dsone_eos",
                    "sp6",
                    "SuperCard_DSONE_SDHC_EOS_sp6_20121206.zip",
                    "https://archive.flashcarts.net/SuperCard/DSONE_SDHC_DSONEi/SuperCard_DSONE_SDHC_EOS_sp6_20121206.zip",
                ),
                DeviceTarget::SupercardDstwo => (
                    "dstwo_eos",
                    "1.14",
                    "SuperCard_DSTWO_EOS_1.14.zip",
                    "https://archive.flashcarts.net/SuperCard/DSTWO/SuperCard_DSTWO_EOS_1.14.zip",
                ),
                _ => return Err("Evolution OS is only for SuperCard DSONE / DSTWO.".into()),
            };
            artifacts.insert(
                id.into(),
                download_and_cache(&client, cache_dir, id, tag, file, url).await?,
            );
        }
        MigrationPhaseId::FlashcartM3SakuraPico => {
            artifacts.insert(
                "m3_sakura".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "m3_sakura",
                    "1.49a",
                    "m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
                    "https://archive.flashcarts.net/m3adapter.com/m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
                )
                .await?,
            );
            artifacts.insert(
                "pico_g003".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "pico_g003",
                    "latest",
                    "pico_package_G003.zip",
                    "https://mirrors.flashcarts.net/pico-builds/pico_package_G003.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartCycloOrEdge => {
            artifacts.insert(
                "akmenu_next".into(),
                fetch_akmenu_next_asset_by_id(
                    &client,
                    cache_dir,
                    "akmenu_next",
                    "akmenu-next-flashcart.zip",
                )
                .await?,
            );
            let bs_rel = fetch_latest_release(&client, "DS-Homebrew/nds-bootstrap").await?;
            let bs_asset = bs_rel
                .assets
                .iter()
                .find(|a| a.name == "nds-bootstrap.zip")
                .ok_or_else(|| "Could not find nds-bootstrap.zip".to_string())?;
            artifacts.insert(
                "nds_bootstrap".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "nds_bootstrap",
                    &bs_rel.tag_name,
                    &bs_asset.name,
                    &bs_asset.browser_download_url,
                )
                .await?,
            );
            artifacts.insert(
                "cyclods".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "cyclods",
                    "2.3",
                    "CycloDS_Evolution_2.3.zip",
                    "https://archive.flashcarts.net/CycloDS/CycloDS_Evolution/CycloDS_Evolution_2.3.zip",
                )
                .await?,
            );
            artifacts.insert(
                "edge".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "edge",
                    "2.3",
                    "EDGE_OS_2.3.zip",
                    "https://archive.flashcarts.net/EDGE/EDGE_OS_2.3.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::FlashcartStargate => {
            artifacts.insert(
                "stargate".into(),
                download_and_cache(
                    &client,
                    cache_dir,
                    "stargate",
                    "1.0",
                    "stargate-3ds.com_Kernel_1.0.zip",
                    "https://archive.flashcarts.net/stargate-3ds.com/stargate-3ds.com_Kernel_1.0.zip",
                )
                .await?,
            );
        }
        MigrationPhaseId::Phase1InstallB9s
        | MigrationPhaseId::Phase2MoveEmuNand
        | MigrationPhaseId::Phase3FinalizeAndCleanup
        | MigrationPhaseId::UpdateLumaOnly => unreachable!(),
    }

    Ok(UpstreamCheckResult {
        artifacts,
        warnings,
    })
}

async fn fetch_akmenu_next_asset(
    client: &Client,
    cache_dir: &Path,
) -> Result<ResolvedArtifact, String> {
    let rel = fetch_latest_release(client, "coderkei/akmenu-next").await?;
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == "akmenu-next-flashcart.zip")
        .or_else(|| {
            rel.assets.iter().find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.contains("flashcart") && lower.ends_with(".zip")
            })
        })
        .ok_or_else(|| {
            "Could not find akmenu-next-flashcart.zip in coderkei/akmenu-next".to_string()
        })?;
    download_and_cache(
        client,
        cache_dir,
        "akmenu_next",
        &rel.tag_name,
        &asset.name,
        &asset.browser_download_url,
    )
    .await
}

async fn fetch_m3ds_upstream(cache_dir: &Path) -> Result<UpstreamCheckResult, String> {
    let client = build_client()?;
    let mut artifacts = BTreeMap::new();
    let mut warnings = Vec::new();

    // 1. M3 Sakura 1.49a from Flashcard Archive
    artifacts.insert(
        "m3_sakura".into(),
        download_and_cache(
            &client,
            cache_dir,
            "m3_sakura",
            "1.49a",
            "m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
            "https://archive.flashcarts.net/m3adapter.com/m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
        )
        .await?,
    );

    // 2. RetroGameFan YSMenu 7.06 (Sanrax custom package for M3/iTouchDS)
    let ys_rel = fetch_latest_release(&client, "Sanrax/YSMenu-Custom-Packages").await?;
    let ys_asset = ys_rel
        .assets
        .iter()
        .find(|a| a.name == "iTouchDS_YSMenu_7.06.zip")
        .or_else(|| {
            ys_rel
                .assets
                .iter()
                .find(|a| a.name.starts_with("iTouchDS_YSMenu") && a.name.ends_with(".zip"))
        })
        .ok_or_else(|| {
            "Could not find iTouchDS_YSMenu_7.06.zip in Sanrax/YSMenu-Custom-Packages".to_string()
        })?;
    artifacts.insert(
        "m3_ysmenu".into(),
        download_and_cache(
            &client,
            cache_dir,
            "m3_ysmenu",
            &ys_rel.tag_name,
            &ys_asset.name,
            &ys_asset.browser_download_url,
        )
        .await?,
    );

    // 3. M3 YSMenu autoboot package
    artifacts.insert(
        "m3_ysmenu_autoboot".into(),
        download_and_cache(
            &client,
            cache_dir,
            "m3_ysmenu_autoboot",
            "latest",
            "M3_YSMenu_autoboot_package.zip",
            "https://mirrors.flashcarts.net/archive/YSMenu/M3_YSMenu_autoboot_package.zip",
        )
        .await?,
    );

    // 4. Pico Package for M3DS Real
    artifacts.insert(
        "pico_m3_package".into(),
        download_and_cache(
            &client,
            cache_dir,
            "pico_m3_package",
            "latest",
            "pico_package_M3DS.zip",
            "https://mirrors.flashcarts.net/pico-builds/pico_package_M3DS.zip",
        )
        .await?,
    );

    // 5. AKMenu-Next + Pico-Loader for M3DS Real (optional alternative)
    match fetch_akmenu_next_asset(&client, cache_dir).await {
        Ok(art) => {
            artifacts.insert("akmenu_next".into(), art);
        }
        Err(e) => warnings.push(format!("AKMenu-Next fetch skipped: {e}")),
    }
    match fetch_latest_release(&client, "LNH-team/pico-loader").await {
        Ok(loader_rel) => {
            if let Some(loader_asset) = loader_rel
                .assets
                .iter()
                .find(|a| a.name == "Pico_Loader_M3DS.zip")
            {
                match download_and_cache(
                    &client,
                    cache_dir,
                    "pico_loader_m3ds",
                    &loader_rel.tag_name,
                    &loader_asset.name,
                    &loader_asset.browser_download_url,
                )
                .await
                {
                    Ok(art) => {
                        artifacts.insert("pico_loader_m3ds".into(), art);
                    }
                    Err(e) => warnings.push(format!("Pico_Loader_M3DS fetch skipped: {e}")),
                }
            } else {
                warnings.push(
                    "Pico_Loader_M3DS.zip was not found in LNH-team/pico-loader latest release."
                        .into(),
                );
            }
        }
        Err(e) => warnings.push(format!("Pico-Loader M3DS fetch skipped: {e}")),
    }

    Ok(UpstreamCheckResult {
        artifacts,
        warnings,
    })
}

async fn fetch_dspico_sd_upstream(cache_dir: &Path) -> Result<UpstreamCheckResult, String> {
    let client = build_client()?;
    let mut artifacts = BTreeMap::new();
    let mut warnings = Vec::new();

    let launcher_rel = fetch_latest_release(&client, "LNH-team/pico-launcher").await?;
    let launcher_asset = launcher_rel
        .assets
        .iter()
        .find(|a| a.name == "Pico_Launcher.zip")
        .or_else(|| {
            launcher_rel
                .assets
                .iter()
                .find(|a| a.name.ends_with(".zip"))
        })
        .ok_or_else(|| "Could not find Pico_Launcher.zip in LNH-team/pico-launcher".to_string())?;
    artifacts.insert(
        "pico_launcher".into(),
        download_and_cache(
            &client,
            cache_dir,
            "pico_launcher",
            &launcher_rel.tag_name,
            &launcher_asset.name,
            &launcher_asset.browser_download_url,
        )
        .await?,
    );

    let loader_rel = fetch_latest_release(&client, "LNH-team/pico-loader").await?;
    let loader_asset = loader_rel
        .assets
        .iter()
        .find(|a| a.name == "Pico_Loader_DSPICO.zip")
        .ok_or_else(|| {
            "Could not find Pico_Loader_DSPICO.zip in LNH-team/pico-loader".to_string()
        })?;
    artifacts.insert(
        "pico_loader_dspico".into(),
        download_and_cache(
            &client,
            cache_dir,
            "pico_loader_dspico",
            &loader_rel.tag_name,
            &loader_asset.name,
            &loader_asset.browser_download_url,
        )
        .await?,
    );

    match fetch_akmenu_next_asset(&client, cache_dir).await {
        Ok(art) => {
            artifacts.insert("akmenu_next".into(), art);
        }
        Err(e) => warnings.push(format!("AKMenu-Next fetch skipped: {e}")),
    }

    Ok(UpstreamCheckResult {
        artifacts,
        warnings,
    })
}

async fn fetch_dspico_uf2_upstream(cache_dir: &Path) -> Result<UpstreamCheckResult, String> {
    let client = build_client()?;
    let mut artifacts = BTreeMap::new();
    let warnings = Vec::new();

    let fw_rel = fetch_latest_release(&client, "coderkei/dspico-hybrid-fw").await?;
    let fw_asset = fw_rel
        .assets
        .iter()
        .find(|a| a.name == "DSpico_Hybrid_B9S-1.3_GCD.uf2")
        .or_else(|| {
            fw_rel.assets.iter().find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.contains("hybrid") && lower.ends_with(".uf2")
            })
        })
        .ok_or_else(|| {
            "Could not find DSpico Hybrid UF2 asset in coderkei/dspico-hybrid-fw".to_string()
        })?;
    artifacts.insert(
        "dspico_hybrid_fw".into(),
        download_and_cache(
            &client,
            cache_dir,
            "dspico_hybrid_fw",
            &fw_rel.tag_name,
            &fw_asset.name,
            &fw_asset.browser_download_url,
        )
        .await?,
    );

    Ok(UpstreamCheckResult {
        artifacts,
        warnings,
    })
}

/// Locates a cached artifact file by id and filename inside `cache_dir`.
pub fn cached_artifact_path(
    cache_dir: &Path,
    id: &str,
    version_tag: &str,
    filename: &str,
) -> std::path::PathBuf {
    let safe_tag: String = version_tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    cache_dir.join(id).join(safe_tag).join(filename)
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn pending_provenance_never_reuses_cache_or_starts_download() {
        let tmp = tempfile::tempdir().unwrap();
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../packs/PROVENANCE.json")).unwrap();
        let client = build_client().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        for entry in data["externalDownloads"].as_array().unwrap() {
            if entry["provenanceStatus"] == "review-required" {
                for key in std::iter::once(&entry["id"]).chain(entry["artifactIds"].as_array().unwrap()) {
                    let id = key.as_str().unwrap();
                    for spelling in [id.to_owned(), id.to_ascii_uppercase()] {
                        let result = rt.block_on(download_and_cache_verified(
                            &client, tmp.path(), &spelling, "v1", "demo.zip",
                            "https://github.com/example/demo/releases/download/v1/demo.zip",
                            None, None,
                        ));
                        assert!(result.unwrap_err().contains("under review"));
                    }
                }
            }
        }
        assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn unpinned_and_oversized_downloads_have_absolute_limits() {
        assert_eq!(download_limit(None).unwrap(),128 << 20);
        assert!(download_limit(Some(0)).is_err());
        assert!(download_limit(Some(MAX_ARTIFACT_BYTES+1)).is_err());
        let cache = tempfile::tempdir().unwrap();
        let file = cache.path().join("large.zip");
        File::create(&file).unwrap().set_len(UNKNOWN_SIZE_LIMIT+1).unwrap();
        assert!(verify_cached_artifact_file(&file,None,None).unwrap_err().contains("allowed size"));
    }

    #[test]
    fn allowlist_blocks_non_github_hosts_and_http() {
        assert!(
            validate_github_url("https://api.github.com/repos/LumaTeam/Luma3DS/releases/latest")
                .is_ok()
        );
        assert!(
            validate_github_url(
                "https://raw.githubusercontent.com/nedwill/soundhax/master/soundhax-eur-n3ds.m4a"
            )
            .is_ok()
        );
        assert!(validate_github_url("http://github.com/foo/bar").is_err());
        assert!(validate_github_url("https://evil.example.com/Luma3DS.zip").is_err());
        assert!(validate_github_url("https://user:pass@github.com/foo").is_err());
        assert!(
            validate_github_url(
                "https://archive.flashcarts.net/m3adapter.com/m3adapter.com_GMP-Z003_Sakura_1.49a.zip"
            )
            .is_ok()
        );
        assert!(
            validate_github_url("https://mirrors.flashcarts.net/pico-builds/pico_package_M3DS.zip")
                .is_ok()
        );
    }

    #[test]
    fn verify_cached_artifact_file_rejects_stale_same_size_cache_on_sha256_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let cached = dir.path().join("Pico_Loader_DSPICO.zip");
        let expected_bytes = b"FRESH_VALID_ZIP_BYTES_1234";
        let expected_sha = sha256_hex(expected_bytes);

        // Stale payload with IDENTICAL byte length must STILL be rejected when expected_sha256 differs.
        let stale_same_size = b"STALE_WRONG_ZIP_BYTES_1234";
        assert_eq!(stale_same_size.len(), expected_bytes.len());
        fs::write(&cached, stale_same_size).unwrap();

        let err = verify_cached_artifact_file(
            &cached,
            Some(expected_bytes.len() as u64),
            Some(&expected_sha),
        )
        .unwrap_err();
        assert!(err.contains("SHA-256"));

        // Matching payload + sidecar passes cleanly, and tampered file against sidecar fails even without explicit hash.
        fs::write(&cached, expected_bytes).unwrap();
        fs::write(cache_sha_sidecar_path(&cached), format!("{expected_sha}\n")).unwrap();
        assert_eq!(
            verify_cached_artifact_file(
                &cached,
                Some(expected_bytes.len() as u64),
                Some(&expected_sha),
            )
            .unwrap(),
            expected_bytes
        );

        fs::write(&cached, stale_same_size).unwrap();
        assert!(
            verify_cached_artifact_file(&cached, Some(expected_bytes.len() as u64), None).is_err()
        );

        // P1-15: Unpinned cache entry without expected SHA-256 and without companion .sha256 sidecar MUST be rejected
        let unpinned = dir.path().join("unpinned.zip");
        fs::write(&unpinned, expected_bytes).unwrap();
        let unpinned_err = verify_cached_artifact_file(
            &unpinned,
            Some(expected_bytes.len() as u64),
            None,
        )
        .unwrap_err();
        assert!(unpinned_err.contains("sidecar") || unpinned_err.contains("SHA-256"));
    }

    #[test]
    fn compares_cfw_semver_tags_accurately() {
        assert!(is_version_at_least("13.3.3", "v13.3.3"));
        assert!(is_version_at_least("13.3.3-8f3c", "v13.3.3"));
        assert!(is_version_at_least("14.0", "v13.3.3"));
        assert!(!is_version_at_least("13.3.2", "v13.3.3"));
        assert!(!is_version_at_least("13.1", "v13.3.3"));
        assert!(is_version_at_least("2.1.1", "v2.1.1"));
        assert!(!is_version_at_least("2.1.0", "v2.1.1"));
    }
}
