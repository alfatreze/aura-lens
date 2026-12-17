//! Layer-2 headerless content hashing and Logiqx / No-Intro / Redump DAT matching (`D-027`).
//!
//! Preserves fast filename grouping as Layer 1 while enabling exact byte/headerless verification
//! without altering original ROM files.

use crc32fast::hash as crc32;
use sha2::{Digest, Sha256};
use std::io::Read;

/// Header normalization rule applied before computing the canonical content hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum HashMethod {
    #[default]
    Raw,
    HeaderlessInes,
    HeaderlessSmc,
    HeaderlessLynx,
    HeaderlessA78,
}

/// Layer-2 identity evidence computed from raw and header-normalized ROM bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ContentIdentity {
    pub platform_id: Option<String>,
    pub hash_method: HashMethod,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub raw_crc32: String,
    pub raw_sha256: String,
    pub normalized_crc32: String,
    pub normalized_sha256: String,
    pub header_bytes_stripped: u32,
}

/// Parsed entry from a No-Intro / Redump Logiqx XML DAT catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct DatEntry {
    pub canonical_title: String,
    pub rom_name: String,
    pub crc32: Option<String>,
    pub sha256: Option<String>,
    pub region: Option<String>,
}

/// Verification result linking a local file to a DAT entry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct DatMatch {
    pub canonical_title: String,
    pub rom_name: String,
    pub crc32: Option<String>,
    pub sha256: Option<String>,
    pub region: Option<String>,
    pub verified: bool,
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn hex_crc32(bytes: &[u8]) -> String {
    format!("{:08x}", crc32(bytes))
}

/// The copier or emulator header in front of a ROM, if it has one: how to hash past it and how long it is. `head` is
/// the start of the file (128 bytes are enough), `len` the whole length.
pub fn header_of(head: &[u8], len: u64, platform_id: Option<&str>) -> (HashMethod, u32) {
    let plat = platform_id.unwrap_or("").to_ascii_lowercase();
    let any = plat.is_empty();
    if (plat == "nes" || any) && len > 16 && head.starts_with(b"NES\x1a") {
        return (HashMethod::HeaderlessInes, 16);
    }
    if plat == "snes" && len > 512 && len % 1024 == 512 {
        return (HashMethod::HeaderlessSmc, 512);
    }
    if (plat == "lynx" || any) && len > 64 && head.starts_with(b"LYNX") {
        return (HashMethod::HeaderlessLynx, 64);
    }
    if (plat == "7800" || any) && len > 128 && head.get(1..10) == Some(b"ATARI7800".as_slice()) {
        return (HashMethod::HeaderlessA78, 128);
    }
    (HashMethod::Raw, 0)
}

/// Computes both raw and platform-normalized hashes for a ROM/content buffer.
pub fn compute_identity(bytes: &[u8], platform_id: Option<&str>) -> ContentIdentity {
    let (hash_method, header_bytes_stripped) = header_of(bytes, bytes.len() as u64, platform_id);
    let norm = &bytes[header_bytes_stripped as usize..];
    ContentIdentity {
        platform_id: platform_id.map(|s| s.to_string()),
        hash_method,
        bytes: bytes.len() as u64,
        raw_crc32: hex_crc32(bytes),
        raw_sha256: hex_sha256(bytes),
        normalized_crc32: hex_crc32(norm),
        normalized_sha256: hex_sha256(norm),
        header_bytes_stripped,
    }
}

/// The fingerprints a game database may know a file by: as it is and, if it has a header, without it. Read in pieces,
/// so a large disc image costs no memory.
pub fn fingerprints(mut file: impl Read) -> std::io::Result<Vec<crate::gamedb::Fingerprint>> {
    let mut buffer = vec![0u8; 1 << 16];
    let mut head = Vec::new();
    let mut whole = crc32fast::Hasher::new();
    // One hasher for each header length a file could turn out to have.
    let mut past: [(u64, crc32fast::Hasher); 4] =
        [16, 64, 128, 512].map(|skip| (skip, crc32fast::Hasher::new()));
    let mut len = 0u64;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        let chunk = &buffer[..n];
        if head.len() < 128 {
            head.extend_from_slice(&chunk[..chunk.len().min(128 - head.len())]);
        }
        whole.update(chunk);
        for (skip, hasher) in &mut past {
            let from = skip.saturating_sub(len).min(n as u64) as usize;
            hasher.update(&chunk[from..]);
        }
        len += n as u64;
    }
    let mut found = vec![crate::gamedb::Fingerprint {
        bytes: len,
        crc32: whole.finalize(),
    }];
    // A file whose system is not known yet is also tried as a Super Nintendo copier dump.
    let skip = match header_of(&head, len, None).1 {
        0 => header_of(&head, len, Some("snes")).1,
        skip => skip,
    };
    if let Some((_, hasher)) = past.into_iter().find(|(s, _)| *s == u64::from(skip)) {
        found.push(crate::gamedb::Fingerprint {
            bytes: len - u64::from(skip),
            crc32: hasher.finalize(),
        });
    }
    Ok(found)
}

/// Extracts common `<game name="..."> ... <rom name="..." crc="..." sha256="..."/></game>` entries
/// from a Logiqx XML DAT document.
pub fn parse_logiqx_dat(xml: &str) -> Vec<DatEntry> {
    let mut entries = Vec::new();
    let mut rest = xml;
    while let Some(game_start) = rest.find("<game ") {
        let after_start = &rest[game_start..];
        let Some(game_end) = after_start.find("</game>") else {
            break;
        };
        let block = &after_start[..game_end];
        let canonical_title = attr_value(block, "name")
            .unwrap_or_default()
            .trim()
            .to_string();
        let region = extract_region(&canonical_title);

        let mut inner = block;
        while let Some(rom_pos) = inner.find("<rom ") {
            let rom_slice = &inner[rom_pos..];
            let Some(rom_close) = rom_slice.find('>') else {
                break;
            };
            let rom_tag = &rom_slice[..rom_close + 1];
            let rom_name = attr_value(rom_tag, "name")
                .unwrap_or_else(|| canonical_title.clone())
                .trim()
                .to_string();
            let crc32 = attr_value(rom_tag, "crc").map(|s| s.trim().to_ascii_lowercase());
            let sha256 = attr_value(rom_tag, "sha256").map(|s| s.trim().to_ascii_lowercase());
            if !canonical_title.is_empty() && (crc32.is_some() || sha256.is_some()) {
                entries.push(DatEntry {
                    canonical_title: canonical_title.clone(),
                    rom_name,
                    crc32,
                    sha256,
                    region: region.clone(),
                });
            }
            inner = &rom_slice[rom_close + 1..];
        }
        rest = &after_start[game_end + 7..];
    }
    entries
}

/// Matches a computed [`ContentIdentity`] against parsed Logiqx DAT entries (SHA-256 preferred).
pub fn match_identity(entries: &[DatEntry], id: &ContentIdentity) -> Option<DatMatch> {
    let by_sha = |target: &str| {
        entries.iter().find(|e| {
            e.sha256
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(target))
        })
    };
    let by_crc = |target: &str| {
        entries.iter().find(|e| {
            e.crc32
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(target))
        })
    };

    let matched = by_sha(&id.normalized_sha256)
        .or_else(|| by_sha(&id.raw_sha256))
        .or_else(|| by_crc(&id.normalized_crc32))
        .or_else(|| by_crc(&id.raw_crc32))?;

    Some(DatMatch {
        canonical_title: matched.canonical_title.clone(),
        rom_name: matched.rom_name.clone(),
        crc32: matched.crc32.clone(),
        sha256: matched.sha256.clone(),
        region: matched.region.clone(),
        verified: true,
    })
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let double = format!("{name}=\"");
    if let Some(pos) = tag.find(&double) {
        let v = &tag[pos + double.len()..];
        if let Some(end) = v.find('"') {
            return Some(unescape_xml(&v[..end]));
        }
    }
    let single = format!("{name}='");
    if let Some(pos) = tag.find(&single) {
        let v = &tag[pos + single.len()..];
        if let Some(end) = v.find('\'') {
            return Some(unescape_xml(&v[..end]));
        }
    }
    None
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn extract_region(title: &str) -> Option<String> {
    let start = title.find('(')?;
    let rest = &title[start + 1..];
    let end = rest.find(')')?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

/// Lower-case SHA-512, for services that know files by it.
pub fn sha512_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha512};
    Sha512::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_headerless_ines_and_smc_hashes_and_matches_dat() {
        let payload = b"PRG_ROM_BODY_BYTES";
        let mut ines = Vec::new();
        ines.extend_from_slice(b"NES\x1a\x02\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        ines.extend_from_slice(payload);

        let id = compute_identity(&ines, Some("nes"));
        assert_eq!(id.hash_method, HashMethod::HeaderlessInes);
        assert_eq!(id.header_bytes_stripped, 16);
        assert_ne!(id.raw_crc32, id.normalized_crc32);

        let body_id = compute_identity(payload, Some("nes"));
        assert_eq!(id.normalized_crc32, body_id.raw_crc32);
        assert_eq!(id.normalized_sha256, body_id.raw_sha256);

        let dat = format!(
            r#"<datafile><game name="Super Mario Bros. (World)"><rom name="Super Mario Bros. (World).nes" crc="{}" sha256="{}"/></game></datafile>"#,
            id.normalized_crc32, id.normalized_sha256
        );
        let entries = parse_logiqx_dat(&dat);
        let matched = match_identity(&entries, &id).unwrap();
        assert_eq!(matched.canonical_title, "Super Mario Bros. (World)");
        assert_eq!(matched.region.as_deref(), Some("World"));
        assert!(matched.verified);

        let mut smc = vec![0u8; 512];
        smc.extend(vec![0xAAu8; 1024]);
        let smc_id = compute_identity(&smc, Some("snes"));
        assert_eq!(smc_id.hash_method, HashMethod::HeaderlessSmc);
        assert_eq!(smc_id.header_bytes_stripped, 512);
    }
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    #[test]
    fn reading_in_pieces_agrees_with_hashing_whole_with_and_without_a_header() {
        let mut nes = b"NES\x1a".to_vec();
        nes.extend((0..200_000u32).map(|i| (i % 251) as u8));
        let mut copier: Vec<u8> = (0..(512 + 2048u32)).map(|i| (i % 13) as u8).collect();
        copier[0] = 0;
        for bytes in [nes, copier, b"short".to_vec()] {
            let got = fingerprints(bytes.as_slice()).unwrap();
            assert_eq!(got[0].crc32, crc32(&bytes));
            assert_eq!(got[0].bytes, bytes.len() as u64);
            let skip = bytes.len() as u64 - got.last().unwrap().bytes;
            assert_eq!(got.last().unwrap().crc32, crc32(&bytes[skip as usize..]));
            assert_eq!(got.len() == 2, bytes.len() > 512);
        }
    }
}
