//! Mac-only cover cache. Never passed a path on the selected card.
use crate::artwork::{build_gametdb_client, gametdb_regions_for_code, validate_artwork_sync_url};
use crate::atomic_fs::write_validated_atomic;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{fs, path::Path, sync::OnceLock, time::Duration};
const LIMIT: usize = 2 * 1024 * 1024;
static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
fn valid(bytes: &[u8]) -> bool {
    if bytes.len() > LIMIT || !bytes.starts_with(&[255, 216, 255]) {
        return false;
    }
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    if decoder.read_info().is_err() {
        return false;
    }
    let Some(info) = decoder.info() else {
        return false;
    };
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    (192..=2048).contains(&w)
        && (192..=2048).contains(&h)
        && w * 3 >= h * 2
        && h * 3 >= w * 2
        && decoder.decode().is_ok()
}
fn data(bytes: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes))
}
pub async fn display_cover(cache: &Path, sys: &str, code: &str) -> Result<Option<String>, String> {
    if !matches!(sys, "ds" | "3ds")
        || code.len() != 4
        || !code
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Err("Invalid cover code".into());
    }
    let dir = cache.join("display-covers-v1").join(sys);
    let path = dir.join(format!("{code}.jpg"));
    let miss = dir.join(format!("{code}.miss"));
    let cached = path.clone();
    let missed = miss.clone();
    // Decode on the blocking pool even on cache hits. A corrupt cache entry must not reach the webview.
    if let Some(result) = tokio::task::spawn_blocking(move || {
        if fs::symlink_metadata(&cached).is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
            && let Ok(bytes) = fs::read(&cached)
            && valid(&bytes)
        {
            return Some(Some(data(&bytes)));
        }
        fs::symlink_metadata(&missed)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() < 86400)
            .then_some(None)
    })
    .await
    .map_err(|e| e.to_string())?
    {
        return Ok(result);
    }
    if CLIENT.get().is_none() {
        let _ = CLIENT.set(build_gametdb_client()?);
    }
    let client = CLIENT.get().ok_or("Cover service unavailable")?;
    let mut not_found = true;
    for reg in gametdb_regions_for_code(code).iter().take(2) {
        for folder in ["coverHQ", "coverM", "cover"] {
            let url = format!("https://art.gametdb.com/{sys}/{folder}/{reg}/{code}.jpg");
            let mut response = client
                .get(validate_artwork_sync_url(&url)?)
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                continue;
            }
            if !response.status().is_success() {
                return Err(format!("Cover lookup returned {}", response.status()));
            }
            not_found = false;
            if response.content_length().is_some_and(|n| n > LIMIT as u64) {
                continue;
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                if bytes.len() + chunk.len() > LIMIT {
                    bytes.clear();
                    break;
                }
                bytes.extend_from_slice(&chunk);
            }
            let dest = path.clone();
            let ready = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
                if !valid(&bytes) {
                    return Ok(None);
                }
                write_validated_atomic(&dest, &bytes, |b| b == bytes)?;
                Ok(Some(data(&bytes)))
            })
            .await
            .map_err(|e| e.to_string())??;
            if ready.is_some() {
                return Ok(ready);
            }
        }
    }
    if not_found {
        let _ = tokio::task::spawn_blocking(move || {
            write_validated_atomic(&miss, b"404", |b| b == b"404")
        })
        .await;
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_keys_and_corrupt_thumbnails() {
        let temp = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        for (sys, code) in [("../", "CDEF"), ("ds", "/ABC"), ("3ds", "CTR-P-ABBE")] {
            assert!(rt.block_on(display_cover(temp.path(), sys, code)).is_err())
        }
        assert!(!valid(&[255, 216, 255, 0, 9]));
        let dir = temp.path().join("display-covers-v1/3ds");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ABCD.miss"), b"404").unwrap();
        assert_eq!(
            rt.block_on(display_cover(temp.path(), "3ds", "ABCD"))
                .unwrap(),
            None
        );
    }
}
