//! Download only a named, signed release. Installation remains a separate macOS action.
//! Configure the HTTPS origin and Ed25519 verification key at build time.
use aura_lens_core::sha256_hex;
use reqwest::{Client, Url};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
type Result<T> = std::result::Result<T, String>;
const LIMIT: u64 = 128 << 20;
const FEED: u64 = 48 << 10;

#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub version: String,
    pub sha256: String,
    pub bytes: u64,
}
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub product: String,
    pub target: String,
    pub channel: String,
    pub generation: u64,
    pub issued: u64,
    pub expires: u64,
    pub release: Artifact,
    pub rollback: Option<Artifact>,
}

fn unhex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid signature or fingerprint.".into());
    }
    let mut bytes = [0u8; N];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}
fn version(s: &str) -> Result<[u32; 3]> {
    let mut v = [0; 3];
    let mut parts = s.split('.');
    for part in &mut v {
        let next = parts.next().ok_or("Missing version component.")?;
        *part = next.parse().map_err(|_| "Invalid version.")?;
        if next != part.to_string() {
            return Err("Use a canonical numeric version.".into());
        }
    }
    if parts.next().is_some() {
        return Err("Unexpected version component.".into());
    }
    Ok(v)
}
fn validate(x: &Artifact) -> Result<[u32; 3]> {
    unhex::<32>(&x.sha256)?;
    if !(1..=LIMIT).contains(&x.bytes) {
        return Err("Invalid update size.".into());
    }
    version(&x.version)
}
fn channel(s: &str) -> Result<()> {
    if !matches!(s, "stable" | "experimental") {
        return Err("Unknown update channel.".into());
    }
    Ok(())
}
fn verify(key: &[u8; 32], data: &[u8], sig: &[u8], chosen: &str, now: u64) -> Result<Manifest> {
    channel(chosen)?;
    if data.len() as u64 > FEED {
        return Err("Update manifest too large.".into());
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(data, sig)
        .map_err(|_| "Release signature could not be verified.")?;
    let m: Manifest = serde_json::from_slice(data).map_err(|_| "Unreadable update manifest.")?;
    if m.product != "Aura Lens"
        || m.target != "macos-arm64"
        || m.channel != chosen
        || m.generation == 0
        || m.issued > now.saturating_add(300)
        || m.expires <= now
        || m.issued >= m.expires
        || m.expires - m.issued > 31 * 86400
    {
        return Err("Update details do not match this channel, computer or date.".into());
    }
    let ver = validate(&m.release)?;
    if let Some(back) = &m.rollback {
        if validate(back)? >= ver || back.sha256.eq_ignore_ascii_case(&m.release.sha256) {
            return Err("Invalid rollback target.".into());
        }
    }
    Ok(m)
}
fn publisher() -> Result<(Url, [u8; 32])> {
    let origin =
        option_env!("AURA_RELEASE_ORIGIN").ok_or("This build has no release server configured.")?;
    let u = Url::parse(origin).map_err(|_| "Invalid update origin.")?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.host_str().is_none()
        || u.path() != "/"
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("Invalid release origin.".into());
    }
    let key = unhex::<32>(option_env!("AURA_RELEASE_PUBLIC_KEY").ok_or("Missing publisher key.")?)?;
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("This release channel supports Apple Silicon Macs.".into());
    }
    Ok((u, key))
}
async fn fetch(client: &Client, origin: &Url, part: &str, max: u64) -> Result<Vec<u8>> {
    let url = origin.join(part).map_err(|_| "Invalid release path.")?;
    if url.origin() != origin.origin() {
        return Err("Unexpected release origin.".into());
    }
    let mut res = client
        .get(url)
        .send()
        .await
        .map_err(|_| "Cannot reach the release server.")?;
    if res.status().as_u16() != 200 || res.content_length().is_some_and(|x| x > max) {
        return Err("Release file unavailable or too large.".into());
    }
    let mut data = Vec::new();
    while let Some(bytes) = res
        .chunk()
        .await
        .map_err(|_| "Interrupted release transfer.")?
    {
        if data.len() as u64 + bytes.len() as u64 > max {
            return Err("Release response exceeded its declared limit.".into());
        }
        data.extend_from_slice(&bytes);
    }
    Ok(data)
}
fn clock() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Check system clock.")?
        .as_secs())
}

#[derive(Serialize)]
pub struct Offer {
    pub manifest: Manifest,
    pub seal: String,
    pub available: bool,
    pub can_revert: bool,
    pub saved: Option<String>,
}

fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing destination.")?)
        .map_err(|e| e.to_string())?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist_noclobber(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn check_generation(root: &Path, generation: u64, seal: &str) -> Result<()> {
    // Atomic high-water mark protects against replay and conflicting channel snapshots.
    let watermark = root.join("latest");
    if let Ok(meta) = std::fs::symlink_metadata(&watermark) {
        if !meta.is_file() || meta.len() > 100 {
            return Err("Invalid local release history.".into());
        }
    }
    let previous = match std::fs::read_to_string(&watermark) {
        Ok(v) => Some(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => return Err("Could not verify local release history.".into()),
    };
    let next = format!("{} {}", generation, seal);
    if let Some(old) = &previous {
        let (previous_generation, hash) =
            old.split_once(' ').ok_or("Unreadable release history.")?;
        let previous_generation = previous_generation
            .parse::<u64>()
            .map_err(|_| "Invalid release generation.")?;
        unhex::<32>(hash)?;
        if previous_generation > generation || (previous_generation == generation && hash != seal) {
            return Err("A newer or conflicting release manifest was already seen.".into());
        }
    }
    if previous.as_ref() != Some(&next) {
        let mut tmp = tempfile::NamedTempFile::new_in(&root).map_err(|e| e.to_string())?;
        tmp.write_all(next.as_bytes())
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        tmp.persist(&watermark).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn select<'a>(
    m: &'a Manifest,
    current: &str,
    seal: &str,
    reviewed: &str,
    rollback: bool,
) -> Result<&'a Artifact> {
    let available = version(&m.release.version)? > version(current)?;
    let can_revert = m.release.version == current && m.rollback.is_some();
    if reviewed != seal {
        return Err("The release changed. Review it again.".into());
    }
    let item = match (rollback, available, can_revert) {
        (true, _, true) => m.rollback.as_ref().ok_or("No rollback available.")?,
        (false, true, _) => &m.release,
        _ => return Err("This version is no longer applicable.".into()),
    };
    Ok(item)
}
fn verify_archive(item: &Artifact, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 != item.bytes || !sha256_hex(bytes).eq_ignore_ascii_case(&item.sha256) {
        return Err("Package integrity check failed.".into());
    }
    Ok(())
}
pub async fn check(
    dir: &Path,
    chosen: &str,
    current: &str,
    request: Option<(String, bool)>,
) -> Result<Offer> {
    channel(chosen)?;
    let (origin, key) = publisher()?;
    let client = Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|_| "Release client unavailable.")?;
    let path = format!("aura-lens/{chosen}/macos-arm64");
    let data = fetch(&client, &origin, &format!("{path}/manifest.json"), FEED).await?;
    let sig = fetch(&client, &origin, &format!("{path}/manifest.sig"), 64).await?;
    let m = verify(&key, &data, &sig, chosen, clock()?)?;
    let seal = sha256_hex(&data);
    let root = dir.join("verified-releases").join(chosen);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    if !std::fs::symlink_metadata(dir.join("verified-releases")).is_ok_and(|m| m.is_dir()) {
        return Err("Check the release folder.".into());
    }
    let _guard = crate::executor::VolumeWriteGuard::lock_for_eject(&root)?;
    check_generation(&root, m.generation, &seal)?;
    let available = version(&m.release.version)? > version(current)?;
    let can_revert = m.release.version == current && m.rollback.is_some();
    let mut saved = None;
    if let Some((reviewed, rollback)) = request {
        let item = select(&m, current, &seal, &reviewed, rollback)?;
        let name = format!("Aura-Lens-{}-macOS-arm64.zip", item.version);
        let bytes = fetch(&client, &origin, &format!("{path}/{name}"), item.bytes).await?;
        if clock()? >= m.expires || verify_archive(item, &bytes).is_err() {
            return Err("Cannot verify the downloaded package. Nothing was saved.".into());
        }
        let dest = root.join(format!("{}-{}", m.generation, name));
        match std::fs::symlink_metadata(&dest) {
            Ok(meta)
                if meta.is_file()
                    && meta.len() == item.bytes
                    && std::fs::read(&dest).ok().as_deref() == Some(bytes.as_slice()) =>
            {
                ()
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => save_new(&dest, &bytes)?,
            _ => return Err("A different file already occupies the destination.".into()),
        }
        let confirmed = std::fs::read(&dest).map_err(|_| "Could not read the verified package.")?;
        verify_archive(item, &confirmed)?;
        saved = Some(dest.display().to_string());
    }
    Ok(Offer {
        manifest: m,
        seal,
        available,
        can_revert,
        saved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    #[test]
    fn signatures_and_channel_binding() {
        let signing = Ed25519KeyPair::from_seed_unchecked(&[77; 32]).unwrap();
        let key: [u8; 32] = signing.public_key().as_ref().try_into().unwrap();
        let m = Manifest {
            product: "Aura Lens".into(),
            target: "macos-arm64".into(),
            channel: "stable".into(),
            generation: 2,
            issued: 90,
            expires: 110,
            release: Artifact {
                version: "2.0.0".into(),
                sha256: "01".repeat(32),
                bytes: 44,
            },
            rollback: Some(Artifact {
                version: "1.0.0".into(),
                sha256: "02".repeat(32),
                bytes: 10,
            }),
        };
        assert!(select(&m, "2.0.0", "a", "b", true).is_err());
        assert!(select(&m, "1.0.0", "a", "a", true).is_err());
        assert_eq!(
            select(&m, "2.0.0", "a", "a", true).unwrap().version,
            "1.0.0"
        );
        assert_eq!(
            select(&m, "1.0.0", "a", "a", false).unwrap().version,
            "2.0.0"
        );
        assert!(select(&m, "3.0.0", "a", "a", false).is_err());
        let bytes = serde_json::to_vec(&m).unwrap();
        let sig = signing.sign(&bytes);
        assert!(verify(&key, &bytes, sig.as_ref(), "stable", 100).is_ok());
        assert!(verify(&key, &bytes, sig.as_ref(), "stable", 111).is_err());
        assert!(verify(&key, &bytes, sig.as_ref(), "experimental", 100).is_err());
        let mut changed = bytes;
        changed.push(32);
        assert!(verify(&key, &changed, sig.as_ref(), "stable", 100).is_err());
        assert!(version("../1.2.3").is_err());
    }

    #[test]
    fn monotonic_and_single_value_per_generation() {
        let t = tempfile::tempdir().unwrap();
        let hash = sha256_hex(b"a");
        check_generation(t.path(), 2, &hash).unwrap();
        check_generation(t.path(), 2, &hash).unwrap();
        assert!(check_generation(t.path(), 1, &hash).is_err());
        assert!(check_generation(t.path(), 2, &sha256_hex(b"b")).is_err());
        check_generation(t.path(), 3, &sha256_hex(b"b")).unwrap();
    }
    #[test]
    fn download_cannot_replace_or_reuse_different_bytes() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("archive.zip");
        let item = Artifact {
            version: "1.2.3".into(),
            sha256: sha256_hex(b"one"),
            bytes: 3,
        };
        save_new(&path, b"one").unwrap();
        assert!(save_new(&path, b"two").is_err());
        verify_archive(&item, &std::fs::read(&path).unwrap()).unwrap();
        assert!(verify_archive(&item, b"two").is_err());
        assert!(verify_archive(&item, b"on").is_err());
    }
}
