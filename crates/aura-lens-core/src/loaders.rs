use crate::error::{CoreError, ErrorCode};
use crate::verify::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Relative directory on the SD card containing active Pico-Loader binaries.
pub const PICO_ACTIVE_DIR_REL: &str = "_pico";
/// Relative directory on the SD card containing staged Pico-Loader pack variants.
pub const LUMEN_LOADERS_DIR_REL: &str = "_lumen/loaders";
/// Relative path to the crash-recovery swap journal written while switching loaders.
pub const PICO_SWAP_JOURNAL_REL: &str = "_lumen/.pico_swap.json";
/// Relative root directory for unified v2 Pico-Loader swap transactions.
pub const PICO_TX_DIR_REL: &str = "_lumen/.pico_tx";
/// Relative staging directory for incoming loader binaries during a v2 swap.
pub const PICO_TX_NEW_DIR_REL: &str = "_lumen/.pico_tx/new";
/// Relative backup directory for previous loader binaries during a v2 swap.
pub const PICO_TX_PREV_DIR_REL: &str = "_lumen/.pico_tx/prev";
/// Legacy v1 backup directory kept only for warning detection.
pub const PICO_BACKUP_DIR_REL: &str = "_pico.bak";

/// Minimum valid `picoLoader9.bin` byte size (`PLOAD_MIN_ARM9_SIZE`).
pub const PLOAD_MIN_ARM9_SIZE: u64 = 512;
/// Maximum valid `picoLoader9.bin` byte size (`PLOAD_MAX_ARM9_SIZE`).
pub const PLOAD_MAX_ARM9_SIZE: u64 = 256 * 1024;
/// Maximum valid `picoLoader7.bin` byte size (`PLOAD_MAX_ARM7_SIZE`).
pub const PLOAD_MAX_ARM7_SIZE: u64 = 256 * 1024;
/// ARM7 VRAM base address (`PLOAD_ARM7_VRAM_BASE`).
pub const PLOAD_ARM7_VRAM_BASE: u32 = 0x0600_0000;
/// Maximum supported Pico-Loader API version (`PLOAD_MAX_SUPPORTED_API`).
pub const PLOAD_MAX_SUPPORTED_API: u16 = 16;

/// Little-endian `"PLE1"` extension magic (`0x31454C50`) located at offset `0x480` in `picoLoader7.bin`.
pub const PLE1_MAGIC: u32 = 0x3145_4C50;
pub const PLE1_MAGIC_OFFSET: usize = 0x480;
pub const PLE1_HEADER_SIZE: usize = 0x48C;
pub const PLE1_SAFE_ENTRY_MIN_OFFSET: u32 = 0x48C;

/// Known Pico-Loader distribution families supported by Lumen Switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PicoLoaderFamily {
    Rasalopa,
    Upstream,
    DsiInGameMenu,
    Djaysan,
    Slipperstree,
    #[default]
    Unknown,
}

impl PicoLoaderFamily {
    /// Infers the loader family from a pack directory identifier.
    pub fn from_pack_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "rasalopa" | "lumen" => Self::Rasalopa,
            "upstream" | "dspico" | "official" => Self::Upstream,
            "dsigm" | "dsi_igm" | "dsi_in_game_menu" | "in_game_menu" => Self::DsiInGameMenu,
            "djaysan" => Self::Djaysan,
            "slipperstree" => Self::Slipperstree,
            _ => Self::Unknown,
        }
    }
}

/// Binary metadata parsed from `picoLoader7.bin` and paired `picoLoader9.bin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PicoLoaderBinaryInfo {
    pub api_version: u16,
    pub entry_point_hex: String,
    pub has_ple1: bool,
    pub ple1_safe_entry: bool,
    pub size_9: u64,
    pub size_7: u64,
}

/// Inspection status for a single Pico-Loader pack under `/_lumen/loaders/<id>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PicoLoaderPackStatus {
    pub id: String,
    pub name: String,
    pub family: PicoLoaderFamily,
    pub recommended: bool,
    pub experimental_warning: Option<String>,
    pub active: bool,
    pub installed: bool,
    pub bin_info: Option<PicoLoaderBinaryInfo>,
}

/// Full SD-card Pico-Loader inventory combining `/_pico/` and `/_lumen/loaders/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PicoLoaderInventory {
    pub card_path: String,
    pub has_active_pico: bool,
    pub active_pack_id: Option<String>,
    pub active_bin_info: Option<PicoLoaderBinaryInfo>,
    pub packs: Vec<PicoLoaderPackStatus>,
    pub warnings: Vec<String>,
}

struct BuiltinLoaderMeta {
    id: &'static str,
    name: &'static str,
    family: PicoLoaderFamily,
    recommended: bool,
    experimental_warning: Option<&'static str>,
}

const BUILTIN_LOADER_META: &[BuiltinLoaderMeta] = &[
    BuiltinLoaderMeta {
        id: "rasalopa",
        name: "Rasalopa (Lumen Recommended)",
        family: PicoLoaderFamily::Rasalopa,
        recommended: true,
        experimental_warning: None,
    },
    BuiltinLoaderMeta {
        id: "upstream",
        name: "Official DSpico Upstream",
        family: PicoLoaderFamily::Upstream,
        recommended: false,
        experimental_warning: None,
    },
    BuiltinLoaderMeta {
        id: "dsigm",
        name: "DSi In-Game Menu (dsigm)",
        family: PicoLoaderFamily::DsiInGameMenu,
        recommended: false,
        experimental_warning: Some("Experimental · Single-Profile · DLDI Only"),
    },
    BuiltinLoaderMeta {
        id: "djaysan",
        name: "Djaysan Fork",
        family: PicoLoaderFamily::Djaysan,
        recommended: false,
        experimental_warning: None,
    },
    BuiltinLoaderMeta {
        id: "slipperstree",
        name: "Slipperstree Fork",
        family: PicoLoaderFamily::Slipperstree,
        recommended: false,
        experimental_warning: None,
    },
];

fn is_ignored_entry_name(name: &str) -> bool {
    name.starts_with("._") || name.starts_with('.')
}

/// Validates a Pico-Loader pack identifier so it maps safely to a single directory name.
pub fn sanitize_loader_pack_id(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.starts_with("._")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Invalid Pico-Loader pack ID '{raw}'"),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
    {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Pico-Loader pack ID '{raw}' contains unsupported characters"),
        ));
    }
    Ok(trimmed.to_string())
}

/// Returns the minimum `picoLoader7.bin` header size in bytes for `api_version`,
/// matching `pload_min_header_bytes_for_api` in `aura-core/include/aura/pico_loader_header.h`.
pub fn min_header_bytes_for_api(api_version: u16) -> usize {
    if api_version <= 1 {
        0x310
    } else if api_version == 2 {
        0x410
    } else if api_version == 3 {
        0x414
    } else {
        0x480
    }
}

/// Parses and validates `picoLoader9.bin` / `picoLoader7.bin` bounds and header fields in safe Rust,
/// matching `pload_validate_images` in `aura-core/include/aura/pico_loader_header.h`.
///
/// Header offsets:
/// - `0x00..0x04`: ARM7 `entryPoint` (`u32` LE, 4-byte ARM-aligned, in `[0x06000000 + min_hdr, 0x06000000 + size_7 - 4]`)
/// - `0x0A..0x0C`: Pico-Loader `apiVersion` (`u16` LE, in `1..=16`)
/// - `0x480..0x484`: optional `PLE1` magic (`0x31454C50` LE), checked only when `size_7 >= 0x48C` and `api_version >= 4`;
///   entryPoint overlapping `[0x06000480..0x0600048C)` is rejected (`P1-05`).
pub fn parse_pico_loader_7_header(
    data_7: &[u8],
    size_9: u64,
    size_7: u64,
) -> Result<PicoLoaderBinaryInfo, CoreError> {
    if !(PLOAD_MIN_ARM9_SIZE..=PLOAD_MAX_ARM9_SIZE).contains(&size_9) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid picoLoader9.bin size ({size_9} bytes; expected {PLOAD_MIN_ARM9_SIZE}..={PLOAD_MAX_ARM9_SIZE})"
            ),
        ));
    }

    let min_v1_hdr = min_header_bytes_for_api(1) as u64;
    if size_7 < min_v1_hdr || size_7 > PLOAD_MAX_ARM7_SIZE || data_7.len() as u64 != size_7 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid picoLoader7.bin size ({size_7} bytes, buffer {} bytes; expected {min_v1_hdr}..={PLOAD_MAX_ARM7_SIZE})",
                data_7.len()
            ),
        ));
    }

    let entry_bytes: [u8; 4] = data_7[0x00..0x04].try_into().map_err(|_| {
        CoreError::new(ErrorCode::Serialization, "Missing picoLoader7.bin entryPoint")
    })?;
    let entry_point = u32::from_le_bytes(entry_bytes);

    let api_bytes: [u8; 2] = data_7[0x0A..0x0C].try_into().map_err(|_| {
        CoreError::new(ErrorCode::Serialization, "Missing picoLoader7.bin apiVersion")
    })?;
    let api_version = u16::from_le_bytes(api_bytes);
    if !(1..=PLOAD_MAX_SUPPORTED_API).contains(&api_version) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported picoLoader7.bin apiVersion {api_version} (expected 1..={PLOAD_MAX_SUPPORTED_API})"
            ),
        ));
    }

    let min_hdr = min_header_bytes_for_api(api_version);
    if data_7.len() < min_hdr {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Truncated picoLoader7.bin header ({} bytes < {min_hdr} required for apiVersion {api_version})",
                data_7.len()
            ),
        ));
    }

    if (entry_point & 3) != 0 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Unaligned picoLoader7.bin ARM entryPoint 0x{entry_point:08X}"),
        ));
    }

    let size_7_u32 = size_7 as u32;
    let min_ep = PLOAD_ARM7_VRAM_BASE + (min_hdr as u32);
    let max_ep = PLOAD_ARM7_VRAM_BASE + size_7_u32 - 4;
    if entry_point < min_ep || entry_point > max_ep {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "picoLoader7.bin entryPoint 0x{entry_point:08X} outside mapped binary [0x{min_ep:08X}..=0x{max_ep:08X}]"
            ),
        ));
    }

    let has_ple1 = size_7 >= PLE1_HEADER_SIZE as u64
        && api_version >= 4
        && data_7
            .get(PLE1_MAGIC_OFFSET..PLE1_MAGIC_OFFSET + 4)
            .and_then(|slice| <[u8; 4]>::try_from(slice).ok())
            .is_some_and(|b| u32::from_le_bytes(b) == PLE1_MAGIC);

    let ple1_min_ep = PLOAD_ARM7_VRAM_BASE + PLE1_SAFE_ENTRY_MIN_OFFSET;
    let ple1_max_ep = PLOAD_ARM7_VRAM_BASE + size_7_u32 - 4;
    if has_ple1 && entry_point < ple1_min_ep {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "picoLoader7.bin entryPoint 0x{entry_point:08X} overlaps PLE1 block [0x{0:08X}..0x{ple1_min_ep:08X})",
                PLOAD_ARM7_VRAM_BASE + PLE1_MAGIC_OFFSET as u32
            ),
        ));
    }
    let ple1_safe_entry = has_ple1 && entry_point >= ple1_min_ep && entry_point <= ple1_max_ep;

    Ok(PicoLoaderBinaryInfo {
        api_version,
        entry_point_hex: format!("0x{entry_point:08X}"),
        has_ple1,
        ple1_safe_entry,
        size_9,
        size_7,
    })
}

/// Validates complete ARM9 + ARM7 Pico-Loader image pair (`pload_validate_images` parity, `P1-05`).
pub fn parse_pico_loader_images(
    data_9: &[u8],
    data_7: &[u8],
) -> Result<PicoLoaderBinaryInfo, CoreError> {
    let size_9 = data_9.len() as u64;
    if !(PLOAD_MIN_ARM9_SIZE..=PLOAD_MAX_ARM9_SIZE).contains(&size_9) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid picoLoader9.bin size ({size_9} bytes; expected {PLOAD_MIN_ARM9_SIZE}..={PLOAD_MAX_ARM9_SIZE})"
            ),
        ));
    }
    let head9 = &data_9[..data_9.len().min(256)];
    if head9.iter().all(|&b| b == 0) || head9.iter().all(|&b| b == 0xFF) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Blank picoLoader9.bin payload",
        ));
    }
    parse_pico_loader_7_header(data_7, size_9, data_7.len() as u64)
}

struct ReadPairResult {
    info: Option<PicoLoaderBinaryInfo>,
    hashes: Option<(String, String)>,
    has_9: bool,
    has_7: bool,
    warning: Option<String>,
}

fn read_loader_pair(dir: &Path, label: &str) -> ReadPairResult {
    let p9 = dir.join("picoLoader9.bin");
    let p7 = dir.join("picoLoader7.bin");
    let has_9 = p9.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= PLOAD_MAX_ARM9_SIZE);
    let has_7 = p7.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= PLOAD_MAX_ARM7_SIZE);

    if !has_9 || !has_7 {
        return ReadPairResult {
            info: None,
            hashes: None,
            has_9,
            has_7,
            warning: None,
        };
    }

    let bytes_9 = match fs::read(&p9) {
        Ok(b) => b,
        Err(e) => {
            return ReadPairResult {
                info: None,
                hashes: None,
                has_9,
                has_7,
                warning: Some(format!("Failed reading {label}/picoLoader9.bin: {e}")),
            };
        }
    };
    let bytes_7 = match fs::read(&p7) {
        Ok(b) => b,
        Err(e) => {
            return ReadPairResult {
                info: None,
                hashes: None,
                has_9,
                has_7,
                warning: Some(format!("Failed reading {label}/picoLoader7.bin: {e}")),
            };
        }
    };

    let hashes = Some((sha256_hex(&bytes_9), sha256_hex(&bytes_7)));
    match parse_pico_loader_images(&bytes_9, &bytes_7) {
        Ok(info) => ReadPairResult {
            info: Some(info),
            hashes,
            has_9,
            has_7,
            warning: None,
        },
        Err(e) => ReadPairResult {
            info: None,
            hashes,
            has_9,
            has_7,
            warning: Some(format!("{label}: {}", e.message)),
        },
    }
}

fn meta_for_pack_id(id: &str) -> (String, PicoLoaderFamily, bool, Option<String>) {
    if let Some(meta) = BUILTIN_LOADER_META
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(id))
    {
        return (
            meta.name.to_string(),
            meta.family,
            meta.recommended,
            meta.experimental_warning.map(str::to_string),
        );
    }

    let family = PicoLoaderFamily::from_pack_id(id);
    let experimental_warning = if family == PicoLoaderFamily::DsiInGameMenu {
        Some("Experimental · Single-Profile · DLDI Only".to_string())
    } else {
        None
    };
    (id.to_string(), family, false, experimental_warning)
}

/// Inspects active `/_pico/` loader binaries and available `/_lumen/loaders/<id>/` packs on `card_path`.
pub fn inspect_pico_loaders(card_path: &Path) -> Result<PicoLoaderInventory, CoreError> {
    if !card_path.is_dir() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            format!("SD card folder not found: {}", card_path.display()),
        ));
    }

    let mut warnings = Vec::new();
    if crate::verify::card_child(card_path, PICO_BACKUP_DIR_REL)?.exists()
        || crate::verify::card_child(card_path, PICO_SWAP_JOURNAL_REL)?.is_file()
        || crate::verify::card_child(card_path, PICO_TX_DIR_REL)?.exists()
    {
        warnings.push(
            "Interrupted Pico-Loader swap detected (_lumen/.pico_swap.json or .pico_tx present). Re-run loader switch to recover cleanly."
                .into(),
        );
    }

    let active_dir = crate::verify::card_child(card_path, PICO_ACTIVE_DIR_REL)?;
    let active_read = read_loader_pair(&active_dir, "/_pico");
    if let Some(w) = active_read.warning {
        warnings.push(w);
    }
    if active_read.has_9 ^ active_read.has_7 {
        warnings.push(
            "Active /_pico directory is incomplete (requires both picoLoader9.bin and picoLoader7.bin)."
                .into(),
        );
    }
    let has_active_pico = active_read.has_9 && active_read.has_7;

    if let Some(ref info) = active_read.info {
        if info.has_ple1 && !info.ple1_safe_entry {
            warnings.push(format!(
                "Active /_pico/picoLoader7.bin advertises PLE1 but entryPoint {} overlaps header (< 0x48C).",
                info.entry_point_hex
            ));
        }
        if info.api_version < 4 {
            warnings.push(format!(
                "Active /_pico/picoLoader7.bin reports apiVersion {} (< 4); newer Lumen Switcher features require apiVersion >= 4.",
                info.api_version
            ));
        }
    }

    let loaders_root = crate::verify::card_child(card_path, LUMEN_LOADERS_DIR_REL)?;
    let mut ordered_ids: Vec<String> = BUILTIN_LOADER_META
        .iter()
        .map(|m| m.id.to_string())
        .collect();
    let mut seen_ids: BTreeSet<String> = ordered_ids.iter().cloned().collect();

    if loaders_root.is_dir()
        && let Ok(entries) = fs::read_dir(&loaders_root)
    {
        let mut discovered = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_ignored_entry_name(&name) {
                continue;
            }
            if entry.path().is_dir() && sanitize_loader_pack_id(&name).is_ok() {
                discovered.push(name);
            }
        }
        discovered.sort();
        for id in discovered {
            if seen_ids.insert(id.clone()) {
                ordered_ids.push(id);
            }
        }
    }

    let mut active_pack_id: Option<String> = None;
    let mut packs = Vec::with_capacity(ordered_ids.len());

    for id in ordered_ids {
        let (name, family, recommended, experimental_warning) = meta_for_pack_id(&id);
        let pack_dir = crate::verify::card_child(card_path, &format!("{LUMEN_LOADERS_DIR_REL}/{id}"))?;
        let pair = read_loader_pair(&pack_dir, &format!("/{LUMEN_LOADERS_DIR_REL}/{id}"));
        if let Some(w) = pair.warning {
            warnings.push(w);
        }
        if pair.has_9 ^ pair.has_7 {
            warnings.push(format!(
                "Loader pack '{id}' is incomplete (missing picoLoader9.bin or picoLoader7.bin)."
            ));
        }

        let installed = pair.has_9 && pair.has_7;
        let active = installed
            && active_read.hashes.is_some()
            && pair.hashes == active_read.hashes;
        if active && active_pack_id.is_none() {
            active_pack_id = Some(id.clone());
        }

        if let Some(ref info) = pair.info
            && info.has_ple1
            && !info.ple1_safe_entry
        {
            warnings.push(format!(
                "Loader pack '{id}' has PLE1 header with unsafe entryPoint {}.",
                info.entry_point_hex
            ));
        }

        packs.push(PicoLoaderPackStatus {
            id,
            name,
            family,
            recommended,
            experimental_warning,
            active,
            installed,
            bin_info: pair.info,
        });
    }

    Ok(PicoLoaderInventory {
        card_path: card_path.display().to_string(),
        has_active_pico,
        active_pack_id,
        active_bin_info: active_read.info,
        packs,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn build_loader7_bin(entry_point: u32, api_version: u16, with_ple1: bool) -> Vec<u8> {
        let len = if with_ple1 || api_version >= 4 {
            0x800
        } else {
            0x500
        };
        let mut buf = vec![0u8; len];
        buf[0x00..0x04].copy_from_slice(&entry_point.to_le_bytes());
        buf[0x0A..0x0C].copy_from_slice(&api_version.to_le_bytes());
        if with_ple1 {
            buf[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());
        }
        buf
    }

    fn build_loader9_bin(fill: u8) -> Vec<u8> {
        vec![fill; 1024]
    }

    #[test]
    fn parses_pico_loader_7_header_with_safe_ple1_entry() {
        let bin7 = build_loader7_bin(0x0600_048C, 4, true);
        let info = parse_pico_loader_7_header(&bin7, 65536, bin7.len() as u64).unwrap();
        assert_eq!(info.api_version, 4);
        assert_eq!(info.entry_point_hex, "0x0600048C");
        assert!(info.has_ple1);
        assert!(info.ple1_safe_entry);
        assert_eq!(info.size_9, 65536);
        assert_eq!(info.size_7, 0x800);
    }

    #[test]
    fn detects_unsafe_ple1_entry_point() {
        let bin7_480 = build_loader7_bin(0x0600_0480, 5, true);
        assert!(parse_pico_loader_7_header(&bin7_480, 32768, bin7_480.len() as u64).is_err());

        let bin7_488 = build_loader7_bin(0x0600_0488, 5, true);
        assert!(parse_pico_loader_7_header(&bin7_488, 32768, bin7_488.len() as u64).is_err());
    }

    #[test]
    fn rejects_blank_arm9_2byte_alignment_and_incomplete_tail_bounds() {
        let valid7 = build_loader7_bin(0x0600_048C, 4, true);
        let blank9 = vec![0u8; 1024];
        assert!(parse_pico_loader_images(&blank9, &valid7).is_err());

        let valid9 = build_loader9_bin(0xA5);
        assert!(parse_pico_loader_images(&valid9, &valid7).is_ok());

        // 2-byte Thumb-aligned entryPoint (0x0600_048E) must be rejected (4-byte ARM required)
        let thumb_ep = build_loader7_bin(0x0600_048E, 4, true);
        assert!(parse_pico_loader_images(&valid9, &thumb_ep).is_err());

        // EntryPoint at size7 - 2 (0x0600_07FE) leaves only 2 bytes; must be rejected (requires size7 - 4)
        let tail_2b = build_loader7_bin(0x0600_0800 - 2, 4, true);
        assert!(parse_pico_loader_images(&valid9, &tail_2b).is_err());
        let tail_4b = build_loader7_bin(0x0600_0800 - 4, 4, true);
        assert!(parse_pico_loader_images(&valid9, &tail_4b).is_ok());
    }

    #[test]
    fn handles_legacy_header_without_ple1_and_boundary_rejections() {
        let legacy = build_loader7_bin(0x0600_0420, 3, false);
        let info = parse_pico_loader_7_header(&legacy, 1024, legacy.len() as u64).unwrap();
        assert_eq!(info.api_version, 3);
        assert!(!info.has_ple1);
        assert!(!info.ple1_safe_entry);

        // apiVersion < 4 must NOT enable PLE1 even if magic bytes appear at 0x480
        let mut legacy_with_magic = build_loader7_bin(0x0600_0490, 3, true);
        legacy_with_magic[0x0A..0x0C].copy_from_slice(&3u16.to_le_bytes());
        let info_legacy_magic = parse_pico_loader_7_header(
            &legacy_with_magic,
            1024,
            legacy_with_magic.len() as u64,
        )
        .unwrap();
        assert!(!info_legacy_magic.has_ple1);
        assert!(!info_legacy_magic.ple1_safe_entry);

        // Short / out-of-bounds ARM9 and ARM7 sizes
        assert!(parse_pico_loader_7_header(&legacy, 511, legacy.len() as u64).is_err());
        assert!(parse_pico_loader_7_header(&legacy, 262_145, legacy.len() as u64).is_err());
        assert!(parse_pico_loader_7_header(&[0u8; 8], 1024, 8).is_err());
        let oversized7 = vec![0u8; 262_145];
        assert!(parse_pico_loader_7_header(&oversized7, 1024, oversized7.len() as u64).is_err());

        // Odd entryPoint
        let odd_ep = build_loader7_bin(0x0600_0491, 4, true);
        assert!(parse_pico_loader_7_header(&odd_ep, 1024, odd_ep.len() as u64).is_err());

        // EntryPoint below min_hdr or past end of mapped binary (0x06000000 + size7 - 2)
        let low_ep = build_loader7_bin(0x0600_0400, 4, true);
        assert!(parse_pico_loader_7_header(&low_ep, 1024, low_ep.len() as u64).is_err());
        let oob_ep = build_loader7_bin(0x0600_0800, 4, true);
        assert!(parse_pico_loader_7_header(&oob_ep, 1024, oob_ep.len() as u64).is_err());

        // Unsupported apiVersion (0 or > 16)
        let api0 = build_loader7_bin(0x0600_0490, 0, false);
        assert!(parse_pico_loader_7_header(&api0, 1024, api0.len() as u64).is_err());
        let api17 = build_loader7_bin(0x0600_0490, 17, false);
        assert!(parse_pico_loader_7_header(&api17, 1024, api17.len() as u64).is_err());

        // Truncated picoLoader7 for apiVersion 4 (< 0x480)
        let mut trunc_v4 = vec![0u8; 0x400];
        trunc_v4[0x00..0x04].copy_from_slice(&0x0600_0380u32.to_le_bytes());
        trunc_v4[0x0A..0x0C].copy_from_slice(&4u16.to_le_bytes());
        assert!(parse_pico_loader_7_header(&trunc_v4, 1024, trunc_v4.len() as u64).is_err());
    }

    #[test]
    fn inspect_pico_loaders_tags_rasalopa_dsigm_and_filters_apple_double() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        let rasalopa_9 = build_loader9_bin(0x11);
        let rasalopa_7 = build_loader7_bin(0x0600_0500, 4, true);
        let dsigm_9 = build_loader9_bin(0x22);
        let dsigm_7 = build_loader7_bin(0x0600_048C, 4, true);

        fs::create_dir_all(root.join("_lumen/loaders/rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader9.bin"), &rasalopa_9).unwrap();
        fs::write(root.join("_lumen/loaders/rasalopa/picoLoader7.bin"), &rasalopa_7).unwrap();
        fs::write(
            root.join("_lumen/loaders/rasalopa/._picoLoader7.bin"),
            b"appledouble",
        )
        .unwrap();

        fs::create_dir_all(root.join("_lumen/loaders/dsigm")).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader9.bin"), &dsigm_9).unwrap();
        fs::write(root.join("_lumen/loaders/dsigm/picoLoader7.bin"), &dsigm_7).unwrap();

        // AppleDouble ghost folder should be filtered out.
        fs::create_dir_all(root.join("_lumen/loaders/._rasalopa")).unwrap();
        fs::write(root.join("_lumen/loaders/.DS_Store"), b"junk").unwrap();

        // Custom third-party loader pack.
        fs::create_dir_all(root.join("_lumen/loaders/community_custom")).unwrap();
        fs::write(
            root.join("_lumen/loaders/community_custom/picoLoader9.bin"),
            build_loader9_bin(0x33),
        )
        .unwrap();
        fs::write(
            root.join("_lumen/loaders/community_custom/picoLoader7.bin"),
            build_loader7_bin(0x0600_0600, 4, true),
        )
        .unwrap();

        // Active /_pico matches dsigm.
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), &dsigm_9).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), &dsigm_7).unwrap();

        let inv = inspect_pico_loaders(root).unwrap();
        assert!(inv.has_active_pico);
        assert_eq!(inv.active_pack_id.as_deref(), Some("dsigm"));
        assert!(!inv.packs.iter().any(|p| p.id.starts_with("._")));

        let rasalopa = inv.packs.iter().find(|p| p.id == "rasalopa").unwrap();
        assert!(rasalopa.recommended);
        assert_eq!(rasalopa.family, PicoLoaderFamily::Rasalopa);
        assert!(rasalopa.installed);
        assert!(!rasalopa.active);
        assert_eq!(rasalopa.experimental_warning, None);

        let dsigm = inv.packs.iter().find(|p| p.id == "dsigm").unwrap();
        assert!(!dsigm.recommended);
        assert_eq!(dsigm.family, PicoLoaderFamily::DsiInGameMenu);
        assert!(dsigm.installed);
        assert!(dsigm.active);
        assert_eq!(
            dsigm.experimental_warning.as_deref(),
            Some("Experimental · Single-Profile · DLDI Only")
        );

        let custom = inv.packs.iter().find(|p| p.id == "community_custom").unwrap();
        assert_eq!(custom.family, PicoLoaderFamily::Unknown);
        assert!(custom.installed);
        assert!(!custom.active);
    }
}
