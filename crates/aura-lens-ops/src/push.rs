use crate::{console_saves::secure::Channel, executor::VolumeWriteGuard};
use aura_lens_core::schema::{BackdropEffectDoc, validate_effect_doc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    Cia = 1,
    NdsRom = 2,
    ThemeJson = 3,
    CoverBmp = 4,
    EffectJson = 5,
    EffectSprite = 6,
    AuraUpdate = 7,
}

impl PushKind {
    pub fn infer_from_path(path: &Path) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "cia" => Ok(Self::Cia),
            "nds" => Ok(Self::NdsRom),
            "json" => {
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("effect.json"))
                {
                    Ok(Self::EffectJson)
                } else {
                    Ok(Self::ThemeJson)
                }
            }
            "bmp" => Ok(Self::CoverBmp),
            "png" => Ok(Self::EffectSprite),
            _ => Err(format!(
                "Unsupported file extension '.{ext}' (expected .cia, .nds, .json, .bmp, or .png)"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectPackValidation {
    pub id: String,
    pub name: String,
    pub effect_json_path: String,
    pub sprite_path: Option<String>,
    pub sprite_dims: Option<(u32, u32)>,
    pub layer_count: usize,
    #[serde(default)]
    pub sprite_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushReport {
    pub host_port: String,
    pub filename: String,
    pub kind: PushKind,
    pub title_id: Option<String>,
    pub bytes_sent: u64,
    pub sha256_hex: String,
    pub server_ack: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovered3ds {
    pub ip: String,
    pub tcp_port: u16,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuraStageReport {
    pub card_path: String,
    pub staged_3dsx_rel: Option<String>,
    pub staged_cia_rel: Option<String>,
    #[serde(default)]
    pub staged_twl_bridge_rel: Option<String>,
    pub sha256_verified: bool,
}

pub const PUSH_MAX_PAYLOAD_BYTES: u64 = 0xFFFF_FFFF; // 4 GiB - 1 (FAT32 cap)
pub const PUSH_TCP_PORT: u16 = 5002;

pub fn is_valid_pairing_code(code: &str) -> bool {
    crate::console_saves::secure::decode(code).is_ok()
}

pub fn validate_push_filename(raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.len() > 128 {
        return Err("Filename must be between 1 and 128 bytes".into());
    }
    if raw.starts_with('.') || raw.ends_with('.') || raw.ends_with(' ') || raw.contains("..") {
        return Err("Filename cannot start with '.', end with '.'/' ', or contain '..'".into());
    }
    for b in raw.bytes() {
        if !(32..127).contains(&b) || b"/\\:*?\"<>|".contains(&b) {
            return Err("Filename contains disallowed control or path characters".into());
        }
    }
    let stem = raw
        .split('.')
        .next()
        .unwrap_or(raw)
        .trim_end()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9')
            && (stem.starts_with("COM") || stem.starts_with("LPT")))
    {
        return Err("Filename uses a reserved FAT device name".into());
    }
    Ok(())
}

/// Keep review, stream and the 3DS receiver's transferName() limits in sync.
pub(crate) fn check_wire_file(kind: PushKind, name: &str, len: u64) -> Result<(), String> {
    validate_push_filename(name)?;
    if name.starts_with(' ') || name.contains(" .") {
        return Err("Remove spaces at the start of the filename or before a dot.".into());
    }
    let (min, max, limit) = match kind {
        PushKind::AuraUpdate => {
            if name != "Aura.aup" {
                return Err("Invalid update filename.".into());
            }
            (1024, (15 << 20) + 512, "15 MiB plus signature")
        }
        PushKind::Cia => (32, PUSH_MAX_PAYLOAD_BYTES, "4 GiB minus one byte"),
        PushKind::NdsRom => (512, 512 << 20, "512 MiB"),
        PushKind::ThemeJson => (1, 1 << 20, "1 MiB"),
        PushKind::CoverBmp => (1, 8 << 20, "8 MiB"),
        PushKind::EffectJson => (1, 32 << 10, "32 KiB"),
        PushKind::EffectSprite => {
            let hint = "Select the effect pack folder or name the sprite effect_id__sprite.png.";
            let (id, sprite) = name.split_once("__").ok_or(hint)?;
            if id.is_empty()
                || id.len() > 40
                || !id.bytes().enumerate().all(|(i, b)| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || (i > 0 && matches!(b, b'_' | b'-'))
                })
                || sprite.len() > 48
                || sprite.contains("__")
            {
                return Err(hint.into());
            }
            validate_push_filename(sprite)?;
            (1, 64 << 10, "64 KiB")
        }
    };
    if len < min {
        return Err(format!("The file {name} is empty or incomplete."));
    }
    if len > max {
        return Err(format!(
            "The file {name} exceeds the {limit} Secure Air Sync limit."
        ));
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<([u8; 32], u64), String> {
    let mut f =
        File::open(path).map_err(|e| format!("Failed opening file {}: {e}", path.display()))?;
    hash_open_file(&mut f, path)
}
fn hash_open_file(f: &mut File, path: &Path) -> Result<([u8; 32], u64), String> {
    let meta_len = f
        .metadata()
        .map_err(|e| format!("Failed reading file size {}: {e}", path.display()))?
        .len();
    if meta_len == 0 || meta_len > PUSH_MAX_PAYLOAD_BYTES {
        return Err(format!(
            "File size {meta_len} is invalid (must be 1 B to 4 GiB - 1)"
        ));
    }

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading file {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
        if total > PUSH_MAX_PAYLOAD_BYTES {
            return Err("File exceeds FAT32 4 GiB - 1 push cap".into());
        }
    }
    let digest: [u8; 32] = hasher.finalize().into();
    if total != meta_len || f.metadata().map_err(|e| e.to_string())?.len() != total {
        return Err("File changed during verification. Review it again.".into());
    }
    Ok((digest, total))
}

/// Parses 3DS CIA header + TMD to extract the big-endian 64-bit Title ID if present.
pub fn extract_cia_title_id(path: &Path) -> u64 {
    let Ok(mut f) = File::open(path) else {
        return 0;
    };
    let mut hdr = [0u8; 0x20];
    if f.read_exact(&mut hdr).is_err() {
        return 0;
    }
    let align64 = |v: u32| -> u64 { (u64::from(v) + 63) & !63 };
    let hdr_sz = u32::from_le_bytes(hdr[0..4].try_into().unwrap_or([0; 4]));
    let cert_sz = u32::from_le_bytes(hdr[8..12].try_into().unwrap_or([0; 4]));
    let tik_sz = u32::from_le_bytes(hdr[12..16].try_into().unwrap_or([0; 4]));
    let tmd_sz = u32::from_le_bytes(hdr[16..20].try_into().unwrap_or([0; 4]));
    if hdr_sz < 0x20 || tmd_sz < 0x194 {
        return 0;
    }
    let tmd_offset = align64(hdr_sz) + align64(cert_sz) + align64(tik_sz);
    let mut tid_buf = [0u8; 8];
    use std::io::Seek;
    if f.seek(std::io::SeekFrom::Start(tmd_offset + 0x18C))
        .is_err()
    {
        return 0;
    }
    if f.read_exact(&mut tid_buf).is_err() {
        return 0;
    }
    u64::from_be_bytes(tid_buf)
}

pub fn normalize_host_port(host: &str) -> Result<String, String> {
    let raw = host.trim();
    let value = if raw.contains(':') {
        raw.to_owned()
    } else {
        format!("{raw}:{PUSH_TCP_PORT}")
    };
    let addr: std::net::SocketAddrV4 = value
        .parse()
        .map_err(|_| "Use the local IPv4 address and port shown on the 3DS.")?;
    if !(addr.ip().is_private() || addr.ip().is_link_local()) || addr.port() < 1024 {
        return Err("Use a local 3DS address and a port from 1024 to 65535.".into());
    }
    Ok(addr.to_string())
}

pub fn hex_encode_32(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn read_sprite_dims_under_64(path: &Path) -> Result<(u32, u32), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let (w, h) = if ext == "png" {
        let f = File::open(path)
            .map_err(|e| format!("Failed opening sprite {}: {e}", path.display()))?;
        let decoder = png::Decoder::new(BufReader::new(f));
        let reader = decoder
            .read_info()
            .map_err(|e| format!("Invalid PNG sprite {}: {e}", path.display()))?;
        let info = reader.info();
        (info.width, info.height)
    } else if ext == "bmp" {
        let mut hdr = [0u8; 26];
        let mut f = File::open(path)
            .map_err(|e| format!("Failed opening BMP sprite {}: {e}", path.display()))?;
        f.read_exact(&mut hdr)
            .map_err(|e| format!("Invalid BMP header {}: {e}", path.display()))?;
        if &hdr[0..2] != b"BM" {
            return Err("Sprite file does not have a valid BM header".into());
        }
        let w = u32::from_le_bytes(hdr[18..22].try_into().unwrap_or([0; 4]));
        let h_signed = i32::from_le_bytes(hdr[22..26].try_into().unwrap_or([0; 4]));
        (w, h_signed.unsigned_abs())
    } else {
        return Err(format!(
            "Unsupported sprite format '.{ext}' (use PNG or BMP <= 64x64)"
        ));
    };

    if w == 0 || h == 0 || w > 64 || h > 64 {
        return Err(format!(
            "Backdrop sprite dimensions {w}x{h} exceed 64x64 maximum limit"
        ));
    }
    Ok((w, h))
}

pub fn validate_effect_pack_path(path: &Path) -> Result<EffectPackValidation, String> {
    let json_path = if path.is_dir() {
        path.join("effect.json")
    } else {
        path.to_path_buf()
    };
    if !json_path.is_file() {
        return Err(format!("Effect pack not found: {}", json_path.display()));
    }
    let mut raw = String::new();
    File::open(&json_path)
        .and_then(|f| f.take((32 << 10) + 1).read_to_string(&mut raw))
        .map_err(|e| format!("Failed reading {}: {e}", json_path.display()))?;
    check_wire_file(PushKind::EffectJson, "effect.json", raw.len() as u64)?;
    let doc: BackdropEffectDoc =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid effect JSON: {e}"))?;
    validate_effect_doc(&doc)?;
    if doc.id.contains("__") {
        return Err(format!(
            "Effect id '{}' cannot contain '__' delimiter",
            doc.id
        ));
    }

    check_wire_file(
        PushKind::EffectJson,
        &format!("{}.json", doc.id),
        raw.len() as u64,
    )?;
    let mut sprite_path_opt = None;
    let mut sprite_dims = None;
    let mut sprite_paths = Vec::new();
    let mut seen_sprites = BTreeSet::new();
    if let Some(dir) = json_path.parent() {
        for layer in &doc.layers {
            if let Some(ref sp_name) = layer.sprite {
                if sp_name.contains("__") {
                    return Err(format!(
                        "Effect '{}' sprite '{}' cannot contain '__' delimiter",
                        doc.id, sp_name
                    ));
                }
                let sp_path = dir.join(sp_name);
                if !sp_path.is_file() {
                    return Err(format!(
                        "Effect '{}' references missing sprite '{}'",
                        doc.id,
                        sp_path.display()
                    ));
                }
                if doc.id.ends_with('_') {
                    return Err("Effect IDs with sprites cannot end with an underscore.".into());
                }
                check_wire_file(
                    PushKind::EffectSprite,
                    &format!("{}__{}", doc.id, sp_name),
                    fs::metadata(&sp_path).map_err(|e| e.to_string())?.len(),
                )?;
                let dims = read_sprite_dims_under_64(&sp_path)?;
                let sp_str = sp_path.display().to_string();
                if sprite_path_opt.is_none() {
                    sprite_path_opt = Some(sp_str.clone());
                    sprite_dims = Some(dims);
                }
                if seen_sprites.insert(sp_str.clone()) {
                    sprite_paths.push(sp_str);
                }
            }
        }
    }

    Ok(EffectPackValidation {
        id: doc.id,
        name: doc.name,
        effect_json_path: json_path.display().to_string(),
        sprite_path: sprite_path_opt,
        sprite_dims,
        layer_count: doc.layers.len(),
        sprite_paths,
    })
}

#[derive(Debug, Serialize)]
pub struct TransferPreview {
    pub kind: PushKind,
    pub total_bytes: u64,
    pub effect: Option<EffectPackValidation>,
}

/// Review local inputs before asking for a receiver or a pairing code.
/// The sender still verifies each file again at transfer time.
pub fn preview_transfer(path: &Path) -> Result<TransferPreview, String> {
    fn size(path: &Path, name: &str) -> Result<u64, String> {
        validate_push_filename(name)?;
        let metadata = fs::metadata(path).map_err(|e| format!("Cannot read {name}. {e}"))?;
        if !metadata.is_file() || !(1..=PUSH_MAX_PAYLOAD_BYTES).contains(&metadata.len()) {
            return Err(format!(
                "Choose a nonempty file smaller than 4 GiB. Check {name}."
            ));
        }
        Ok(metadata.len())
    }
    fn filename(path: &Path) -> Result<&str, String> {
        path.file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "Choose a file with a valid name.".to_string())
    }
    let kind = if path.is_dir() {
        PushKind::EffectJson
    } else {
        PushKind::infer_from_path(path)?
    };
    let (total_bytes, effect) = if kind == PushKind::EffectJson {
        let fx = validate_effect_pack_path(path)?;
        let mut bytes = size(Path::new(&fx.effect_json_path), &format!("{}.json", fx.id))?;
        for sprite in &fx.sprite_paths {
            let path = Path::new(sprite);
            bytes += size(path, &format!("{}__{}", fx.id, filename(path)?))?;
        }
        (bytes, Some(fx))
    } else {
        let name = filename(path)?;
        let bytes = size(path, name)?;
        check_wire_file(kind, name, bytes)?;
        (bytes, None)
    };
    Ok(TransferPreview {
        kind,
        total_bytes,
        effect,
    })
}

pub(crate) fn push_via<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    kind: PushKind,
    wire_filename: String,
    reviewed_hash: Option<&str>,
    connect: impl FnOnce(&str, &str) -> Result<Channel, String>,
    on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    push_via_observed(
        host_port,
        pairing_code,
        file_path,
        kind,
        wire_filename,
        reviewed_hash,
        connect,
        on_progress,
        |_, _, _| {},
    )
}

fn push_via_observed<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    kind: PushKind,
    wire_filename: String,
    reviewed_hash: Option<&str>,
    connect: impl FnOnce(&str, &str) -> Result<Channel, String>,
    on_progress: F,
    uncertain: impl FnOnce(PushKind, &str, &str),
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    if !file_path.is_file() {
        return Err(format!("File not found: {}", file_path.display()));
    }
    crate::console_saves::secure::decode(pairing_code)?;
    validate_push_filename(&wire_filename)?;
    let addr = normalize_host_port(host_port)?;
    let mut source = File::open(file_path).map_err(|e| e.to_string())?;
    check_wire_file(
        kind,
        &wire_filename,
        source.metadata().map_err(|e| e.to_string())?.len(),
    )?;
    let (sha256, total_bytes) = hash_open_file(&mut source, file_path)?;
    let sha256_hex = hex_encode_32(&sha256);
    if reviewed_hash.is_some_and(|expected| expected != sha256_hex) {
        return Err("File changed after review. Review the batch again.".into());
    }
    let title_id = match kind {
        PushKind::Cia => crate::batch::validate_cia(&mut source, total_bytes)?,
        PushKind::NdsRom => {
            let mut hdr = [0; 0x160];
            source
                .rewind()
                .and_then(|_| source.read_exact(&mut hdr))
                .map_err(|_| "Incomplete DS game header.")?;
            crate::batch::validate_nds(&hdr, total_bytes)?;
            0
        }
        _ => 0,
    };
    source.rewind().map_err(|e| e.to_string())?;
    let channel = connect(&addr, pairing_code)?;
    let result = channel.send_file(
        kind,
        &wire_filename,
        total_bytes,
        &sha256,
        source,
        on_progress,
    );
    if result
        .as_ref()
        .is_err_and(|e| e.starts_with("UnknownCommit:"))
    {
        uncertain(kind, &wire_filename, &sha256_hex);
    }
    result?;
    Ok(PushReport {
        host_port: addr,
        filename: wire_filename,
        kind,
        title_id: (title_id != 0).then(|| format!("{title_id:016X}")),
        bytes_sent: total_bytes,
        sha256_hex,
        server_ack: "Secure Air Sync verified SHA-256".into(),
    })
}

pub fn push_file_to_3ds<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    push_file_observed(
        host_port,
        pairing_code,
        file_path,
        on_progress,
        |_, _, _| {},
    )
}

pub fn push_file_observed<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    on_progress: F,
    uncertain: impl FnOnce(PushKind, &str, &str),
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    let kind = PushKind::infer_from_path(file_path)?;
    if kind == PushKind::EffectJson {
        let reports = push_effect_pack(host_port, pairing_code, file_path, on_progress)?;
        return reports
            .into_iter()
            .find(|r| r.kind == PushKind::EffectJson)
            .ok_or_else(|| "Effect pack produced no effect.json transfer report".to_string());
    }
    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid UTF-8 filename".to_string())?
        .to_string();
    push_via_observed(
        host_port,
        pairing_code,
        file_path,
        kind,
        filename,
        None,
        Channel::open,
        on_progress,
        uncertain,
    )
}

/// Validates and pushes an `effect.json` pack (pushing all `<= 64x64` sprites first, then `effect.json`)
/// to `/_aura/effects/<id>/`.
pub fn push_effect_pack(
    host_port: &str,
    pairing_code: &str,
    effect_path: &Path,
    on_progress: impl FnMut(u64, u64),
) -> Result<Vec<PushReport>, String> {
    push_effect_pack_via(
        host_port,
        pairing_code,
        effect_path,
        Channel::open,
        on_progress,
    )
}

fn push_effect_pack_via<F>(
    host_port: &str,
    pairing_code: &str,
    effect_path: &Path,
    mut connect: impl FnMut(&str, &str) -> Result<Channel, String>,
    mut on_progress: F,
) -> Result<Vec<PushReport>, String>
where
    F: FnMut(u64, u64),
{
    let info = validate_effect_pack_path(effect_path)?;
    if info.id.contains("__") {
        return Err(format!("Effect id '{}' cannot contain '__'", info.id));
    }
    let mut reports = Vec::new();

    // A later rejection does not undo the sprites already accepted by Aura.
    // Mark partial delivery even if the last failure predates its own upload.
    let partial = |count: usize, error: String| {
        if count == 0 {
            error
        } else {
            format!("PartialPack: {count} files already received. {error}")
        }
    };
    for sp_str in &info.sprite_paths {
        let sp_path = Path::new(sp_str);
        let sp_file = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| partial(reports.len(), "Invalid sprite filename".to_string()))?;
        if sp_file.contains("__") {
            return Err(partial(
                reports.len(),
                format!("Sprite filename '{sp_file}' cannot contain '__' delimiter"),
            ));
        }
        let wire_sp_name = format!("{}__{}", info.id, sp_file);
        reports.push(
            push_via(
                host_port,
                pairing_code,
                sp_path,
                PushKind::EffectSprite,
                wire_sp_name,
                None,
                &mut connect,
                &mut on_progress,
            )
            .map_err(|e| partial(reports.len(), e))?,
        );
    }

    let wire_json_name = format!("{}.json", info.id);
    reports.push(
        push_via(
            host_port,
            pairing_code,
            Path::new(&info.effect_json_path),
            PushKind::EffectJson,
            wire_json_name,
            None,
            &mut connect,
            &mut on_progress,
        )
        .map_err(|e| partial(reports.len(), e))?,
    );

    Ok(reports)
}

fn bundled_path(bundle: &Path, name: &str) -> Option<String> {
    crate::ds_support::bundled_file(bundle, name).ok()?;
    Some(bundle.join(name).display().to_string())
}

pub fn detect_local_aura_3ds_build(bundle: &Path) -> Option<(Option<String>, Option<String>)> {
    let dsx = bundled_path(bundle, "Aura.3dsx");
    let cia = bundled_path(bundle, "Aura.cia");
    (dsx.is_some() || cia.is_some()).then_some((dsx, cia))
}

struct BundleStageItem {
    rel: &'static str,
    bytes: Vec<u8>,
    expected_sha: [u8; 32],
    staged_path: PathBuf,
    dest_path: PathBuf,
    backup_path: PathBuf,
    had_prev: bool,
    promoted: bool,
}

impl BundleStageItem {
    fn rollback(&self, root: &Path) -> std::io::Result<()> {
        if !self.promoted && !self.had_prev {
            return Ok(());
        }
        crate::batch::directory(root, self.rel, false).map_err(std::io::Error::other)?;
        if self.promoted {
            // A second writer may have replaced our file. Leave both copies
            // for recovery if we cannot establish that this one is ours.
            let meta = fs::symlink_metadata(&self.dest_path)?;
            if !meta.is_file()
                || meta.len() != self.bytes.len() as u64
                || <[u8; 32]>::from(Sha256::digest(fs::read(&self.dest_path)?)) != self.expected_sha
            {
                return Err(std::io::Error::other(
                    "The destination changed during rollback.",
                ));
            }
            fs::remove_file(&self.dest_path)?;
        }
        if self.had_prev {
            crate::batch::rename_new(&self.backup_path, &self.dest_path)?;
        }
        Ok(())
    }
}

fn write_and_verify_in_stage(path: &Path, bytes: &[u8], expected: &[u8; 32]) -> Result<(), String> {
    {
        let mut f = File::create_new(path)
            .map_err(|e| format!("Failed creating staged file {}: {e}", path.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("Failed writing staged file {}: {e}", path.display()))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing staged file {}: {e}", path.display()))?;
    }
    let readback = fs::read(path)
        .map_err(|e| format!("Failed verifying staged file {}: {e}", path.display()))?;
    let actual: [u8; 32] = Sha256::digest(&readback).into();
    if readback.len() != bytes.len() || actual != *expected {
        return Err(format!(
            "SHA-256 readback mismatch staging {}",
            path.display()
        ));
    }
    Ok(())
}

pub fn stage_aura_3ds_bundle_from_paths(
    card_path: &Path,
    dsx_opt: Option<&Path>,
    cia_opt: Option<&Path>,
    twl_bridge_opt: Option<&Path>,
) -> Result<AuraStageReport, String> {
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    if dsx_opt.is_none() && cia_opt.is_none() && twl_bridge_opt.is_none() {
        return Err(
            "No Aura 3DS binaries (.3dsx, .cia, or AURA_TWL_BRIDGE.nds) were found to stage."
                .into(),
        );
    }

    let mut specs: Vec<(&'static str, &Path)> = Vec::new();
    if let Some(dsx) = dsx_opt {
        specs.push(("3ds/Aura/Aura.3dsx", dsx));
    }
    if let Some(cia) = cia_opt {
        specs.push(("cias/Aura.cia", cia));
    }
    if let Some(bridge) = twl_bridge_opt {
        specs.push(("_aura/AURA_TWL_BRIDGE.nds", bridge));
    }

    let files = specs
        .into_iter()
        .map(|(rel, src)| {
            fs::read(src)
                .map(|bytes| (rel, bytes))
                .map_err(|e| format!("Failed reading {}: {e}", src.display()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    stage_locked(card_path, files)
}

/// The caller holds the volume guard through validation, promotion and rollback.
pub(crate) fn stage_locked(
    card_path: &Path,
    specs: Vec<(&'static str, Vec<u8>)>,
) -> Result<AuraStageReport, String> {
    for (rel, _) in &specs {
        crate::batch::directory(card_path, rel, false)?;
    }
    let aura_dir = crate::batch::directory(card_path, "_aura/staging", true)?;
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging_dir = aura_dir.join(format!(".stage_bundle_{}_{seq}", std::process::id()));
    fs::create_dir(&staging_dir).map_err(|e| {
        format!(
            "Failed creating bundle staging dir {}: {e}",
            staging_dir.display()
        )
    })?;

    let mut rollback_failed = false;
    let outcome: Result<AuraStageReport, String> = (|| {
        let mut items: Vec<BundleStageItem> = Vec::with_capacity(specs.len());
        for (idx, (rel, bytes)) in specs.into_iter().enumerate() {
            if bytes.is_empty() {
                return Err(format!("Refusing to stage empty file {rel}"));
            }
            let expected_sha: [u8; 32] = Sha256::digest(&bytes).into();
            let staged_path = staging_dir.join(format!("new_{idx}.part"));
            write_and_verify_in_stage(&staged_path, &bytes, &expected_sha)?;
            let dest_path = card_path.join(rel);
            let backup_path = staging_dir.join(format!("bak_{idx}.prev"));
            items.push(BundleStageItem {
                rel,
                bytes,
                expected_sha,
                staged_path,
                dest_path,
                backup_path,
                had_prev: false,
                promoted: false,
            });
        }

        // Preserve any prior copies before promoting any file, and promote atomically across all targets.
        let promote_res: Result<(), String> = (|| {
            for item in &mut items {
                crate::batch::directory(card_path, item.rel, true)?;
                match fs::symlink_metadata(&item.dest_path) {
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => {
                        return Err(format!(
                            "Failed inspecting destination {}: {e}",
                            item.dest_path.display()
                        ));
                    }
                    Ok(meta) => {
                        if meta.file_type().is_symlink() || !meta.is_file() {
                            return Err(format!(
                                "Destination {} exists and is not a regular file.",
                                item.dest_path.display()
                            ));
                        }
                        crate::batch::rename_new(&item.dest_path, &item.backup_path).map_err(
                            |e| {
                                format!(
                                    "Failed backing up existing {}: {e}",
                                    item.dest_path.display()
                                )
                            },
                        )?;
                        item.had_prev = true;
                    }
                }
            }

            for item in &mut items {
                crate::batch::directory(card_path, item.rel, false)?;
                crate::batch::rename_new(&item.staged_path, &item.dest_path)
                    .map_err(|e| format!("Failed finalizing {}: {e}", item.dest_path.display()))?;
                item.promoted = true;

                let readback = fs::read(&item.dest_path).map_err(|e| {
                    format!(
                        "Failed verifying finalized {}: {e}",
                        item.dest_path.display()
                    )
                })?;
                let actual: [u8; 32] = Sha256::digest(&readback).into();
                if readback.len() != item.bytes.len() || actual != item.expected_sha {
                    return Err(format!(
                        "Post-promotion SHA-256 verification failed for {}",
                        item.dest_path.display()
                    ));
                }
            }
            Ok(())
        })();

        if let Err(err) = promote_res {
            for item in items.iter().rev() {
                // Always try every restore, even if an earlier one failed.
                rollback_failed |= item.rollback(card_path).is_err();
            }
            return Err(err);
        }

        let staged_3dsx_rel = items
            .iter()
            .find(|i| matches!(i.rel, "3ds/Aura/Aura.3dsx" | "3ds/Aura.3dsx"))
            .map(|i| i.rel.to_string());
        let staged_cia_rel = items
            .iter()
            .find(|i| i.rel == "cias/Aura.cia")
            .map(|i| i.rel.to_string());
        let staged_twl_bridge_rel = items
            .iter()
            .find(|i| i.rel == "_aura/AURA_TWL_BRIDGE.nds")
            .map(|i| i.rel.to_string());

        Ok(AuraStageReport {
            card_path: card_path.display().to_string(),
            staged_3dsx_rel,
            staged_cia_rel,
            staged_twl_bridge_rel,
            sha256_verified: true,
        })
    })();

    // A card I/O failure can also prevent reading the staging directory.
    // Never infer that it is safe to remove a backup from a failed listing.
    if rollback_failed {
        return outcome.map_err(|err| {
            format!(
                "{err} Rollback incomplete. Check recovery files at {}",
                staging_dir.display()
            )
        });
    }
    let _ = fs::remove_dir_all(&staging_dir);
    outcome
}

/// This command only sends the authenticated package pinned in this Lens build.
pub fn send_aura_update(host: &str, key: &str, bundle: &Path) -> Result<(), String> {
    let addr = normalize_host_port(host)?;
    let bytes = crate::ds_support::bundled_file(bundle, "Aura.aup")?;
    let digest = Sha256::digest(&bytes).into();
    Channel::open(&addr, key)?.send_file(
        PushKind::AuraUpdate,
        "Aura.aup",
        bytes.len() as u64,
        &digest,
        &bytes[..],
        |_, _| {},
    )
}

/// Atomically stages Aura.3dsx (`/3ds/Aura/Aura.3dsx`), Aura.cia (`/cias/Aura.cia`),
/// and AURA_TWL_BRIDGE.nds (`/_aura/AURA_TWL_BRIDGE.nds`) to a 3DS SD card.
pub fn stage_aura_3ds_to_sd(
    card_path: &Path,
    bundle: &Path,
    validate_review: impl FnOnce() -> Result<(), String>,
) -> Result<AuraStageReport, String> {
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    if crate::batch::mount(card_path)?.target != aura_lens_core::DeviceTarget::Nintendo3ds {
        return Err("Choose a recognized 3DS SD card.".into());
    }
    let mut files = Vec::new();
    for (name, rel) in [
        ("Aura.3dsx", crate::ds_support::launcher_path(card_path)?),
        ("Aura.cia", "cias/Aura.cia"),
        ("Aura.aup", "_aura/update/card.aup"),
        ("AURA_TWL_BRIDGE.nds", "_aura/AURA_TWL_BRIDGE.nds"),
    ] {
        files.push((rel, crate::ds_support::bundled_file(bundle, name)?));
    }
    validate_review()?;
    stage_locked(card_path, files)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuraUpdateState {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
    InstalledUnknownLocal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CfwUpdateState {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
    InstalledOffline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreeDsSoftwareStatus {
    pub aura_state: AuraUpdateState,
    pub aura_detail: String,
    pub aura_outdated_files: Vec<String>,
    pub aura_3dsx_matches: Option<bool>,
    pub aura_cia_matches: Option<bool>,
    pub aura_twl_bridge_matches: Option<bool>,
    pub aura_home_menu_installed: bool,
    pub luma_installed_version: Option<String>,
    pub luma_latest_version: Option<String>,
    pub godmode9_installed_version: Option<String>,
    pub godmode9_latest_version: Option<String>,
    pub cfw_state: CfwUpdateState,
    pub cfw_detail: String,
}

pub fn evaluate_aura_sd_status_from_paths(
    card_path: &Path,
    local_dsx: Option<&Path>,
    local_cia: Option<&Path>,
    local_bridge: Option<&Path>,
    home_menu_installed: bool,
) -> (
    AuraUpdateState,
    String,
    Vec<String>,
    Option<bool>,
    Option<bool>,
    Option<bool>,
) {
    let sd_dsx = if card_path.join("3ds/Aura/Aura.3dsx").is_file() {
        Some(card_path.join("3ds/Aura/Aura.3dsx"))
    } else if card_path.join("3ds/Aura.3dsx").is_file() {
        Some(card_path.join("3ds/Aura.3dsx"))
    } else {
        None
    };
    let sd_cia = card_path.join("cias/Aura.cia");
    let sd_bridge = card_path.join("_aura/AURA_TWL_BRIDGE.nds");

    let any_on_sd =
        sd_dsx.is_some() || sd_cia.is_file() || sd_bridge.is_file() || home_menu_installed;

    let compare_pair = |sd_opt: Option<&Path>, local_opt: Option<&Path>| -> Option<bool> {
        let local_p = local_opt?;
        let (local_sha, _) = sha256_file(local_p).ok()?;
        let Some(sd_p) = sd_opt else {
            return Some(false);
        };
        let Ok((sd_sha, _)) = sha256_file(sd_p) else {
            return Some(false);
        };
        Some(sd_sha == local_sha)
    };

    if !home_menu_installed && sd_dsx.is_none() && sd_cia.is_file() {
        return (
            AuraUpdateState::NotInstalled,
            "The Aura installer is on the card. Finish installation on your 3DS.".into(),
            Vec::new(),
            None,
            compare_pair(Some(&sd_cia), local_cia),
            None,
        );
    }
    if !any_on_sd || (!home_menu_installed && sd_dsx.is_none()) {
        return (
            AuraUpdateState::NotInstalled,
            "Aura is not installed on this 3DS SD card yet.".into(),
            Vec::new(),
            None,
            None,
            None,
        );
    }

    let dsx_match = compare_pair(sd_dsx.as_deref(), local_dsx);
    let cia_match = compare_pair(sd_cia.is_file().then_some(sd_cia.as_path()), local_cia);
    let bridge_match = compare_pair(
        sd_bridge.is_file().then_some(sd_bridge.as_path()),
        local_bridge,
    );

    if dsx_match.is_none() && cia_match.is_none() && bridge_match.is_none() {
        return (
            AuraUpdateState::InstalledUnknownLocal,
            "Aura is installed on this card (no local build found on Mac to compare).".into(),
            Vec::new(),
            None,
            None,
            None,
        );
    }

    let mut outdated = Vec::new();
    if dsx_match == Some(false) {
        outdated.push("Aura.3dsx".to_string());
    }
    if cia_match == Some(false) {
        outdated.push("Aura.cia".to_string());
    }
    if bridge_match == Some(false) {
        outdated.push("AURA_TWL_BRIDGE.nds".to_string());
    }

    if outdated.is_empty() {
        (
            AuraUpdateState::UpToDate,
            "The SD files match Lens. The HOME Menu installation is unconfirmed.".into(),
            outdated,
            dsx_match,
            cia_match,
            bridge_match,
        )
    } else {
        (
            AuraUpdateState::UpdateAvailable,
            format!(
                "Review the Aura files on the SD card: {}.",
                outdated.join(", ")
            ),
            outdated,
            dsx_match,
            cia_match,
            bridge_match,
        )
    }
}

/// Checks local Aura artifact SHA-256 parity plus Luma3DS / GodMode9 versions on the 3DS SD card.
pub async fn check_3ds_software_status(
    card_path: &Path,
    bundle: &Path,
) -> Result<ThreeDsSoftwareStatus, String> {
    let bundle = bundle.to_path_buf();
    let card_owned = card_path.to_path_buf();
    let (report, aura_state, aura_detail, aura_outdated_files, dsx_m, cia_m, bridge_m) =
        tokio::task::spawn_blocking(move || -> Result<_, String> {
            let report = aura_lens_core::inspect_card_for_target(
                &card_owned,
                Some(aura_lens_core::DeviceTarget::Nintendo3ds),
            )
            .map_err(|e| e.message)?;
            let (dsx_opt, cia_opt) = detect_local_aura_3ds_build(&bundle).unwrap_or((None, None));
            let bridge_opt = bundled_path(&bundle, "AURA_TWL_BRIDGE.nds");
            let (a_state, a_detail, a_outdated, dm, cm, bm) = evaluate_aura_sd_status_from_paths(
                &card_owned,
                dsx_opt.as_deref().map(Path::new),
                cia_opt.as_deref().map(Path::new),
                bridge_opt.as_deref().map(Path::new),
                report.has_aura_cia_installed,
            );
            Ok((report, a_state, a_detail, a_outdated, dm, cm, bm))
        })
        .await
        .map_err(|e| format!("3DS status check panicked: {e}"))??;

    let (luma_latest, godmode9_latest) = crate::github::fetch_latest_3ds_cfw_tags().await;
    let luma_inst = report.luma_version.clone();
    let gm9_inst = report.godmode9_version.clone();

    let (cfw_state, cfw_detail) = if !report.has_boot_firm || !report.has_godmode9 {
        let mut missing = Vec::new();
        if !report.has_boot_firm {
            missing.push("Luma3DS");
        }
        if !report.has_godmode9 {
            missing.push("GodMode9");
        }
        (
            CfwUpdateState::NotInstalled,
            format!("Missing {} on SD card.", missing.join(" & ")),
        )
    } else if luma_latest.is_some() || godmode9_latest.is_some() {
        let mut updates = Vec::new();
        if let (Some(inst), Some(lat)) = (&luma_inst, &luma_latest)
            && !crate::github::is_version_at_least(inst, lat)
        {
            updates.push(format!("Luma3DS v{inst} -> {lat}"));
        }
        if let (Some(inst), Some(lat)) = (&gm9_inst, &godmode9_latest)
            && !crate::github::is_version_at_least(inst, lat)
        {
            updates.push(format!("GodMode9 v{inst} -> {lat}"));
        }
        if !updates.is_empty() {
            (
                CfwUpdateState::UpdateAvailable,
                format!("Update available: {}.", updates.join(", ")),
            )
        } else {
            let l_txt = luma_inst
                .as_deref()
                .map(|v| format!("Luma3DS v{v}"))
                .unwrap_or_else(|| "Luma3DS".into());
            let g_txt = gm9_inst
                .as_deref()
                .map(|v| format!("GodMode9 v{v}"))
                .unwrap_or_else(|| "GodMode9".into());
            (
                CfwUpdateState::UpToDate,
                format!("{l_txt} & {g_txt} are up to date."),
            )
        }
    } else {
        let l_txt = luma_inst
            .as_deref()
            .map(|v| format!("Luma3DS v{v}"))
            .unwrap_or_else(|| "Luma3DS".into());
        let g_txt = gm9_inst
            .as_deref()
            .map(|v| format!("GodMode9 v{v}"))
            .unwrap_or_else(|| "GodMode9".into());
        (
            CfwUpdateState::InstalledOffline,
            format!("{l_txt} & {g_txt} installed (offline — could not check newer GitHub tags)."),
        )
    };

    Ok(ThreeDsSoftwareStatus {
        aura_state,
        aura_detail,
        aura_outdated_files,
        aura_3dsx_matches: dsx_m,
        aura_cia_matches: cia_m,
        aura_twl_bridge_matches: bridge_m,
        aura_home_menu_installed: report.has_aura_cia_installed,
        luma_installed_version: luma_inst,
        luma_latest_version: luma_latest,
        godmode9_installed_version: gm9_inst,
        godmode9_latest_version: godmode9_latest,
        cfw_state,
        cfw_detail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::tests::{make_cia, make_nds};
    use crate::console_saves::secure::mock::{self, HOST, KEY, Reply};
    use tempfile::TempDir;

    #[test]
    fn restricts_push_to_lan_and_validates_direct_files_before_connecting() {
        for value in [
            "127.0.0.1:5000",
            "localhost",
            "8.8.8.8",
            "10.0.0.1:80",
            "::1",
        ] {
            assert!(normalize_host_port(value).is_err());
        }
        assert_eq!(
            normalize_host_port("169.254.1.1").unwrap(),
            "169.254.1.1:5002"
        );
        let d = TempDir::new().unwrap();
        for (file, bytes) in [
            ("bad.cia", make_cia(0x000400100a0a0000)),
            ("bad.nds", vec![0; 1000]),
        ] {
            let path = d.path().join(file);
            fs::write(&path, bytes).unwrap();
            let e = push_file_to_3ds(HOST, KEY, &path, |_, _| {}).unwrap_err();
            assert!(
                e.contains("base applications") || e.contains("checksum"),
                "{e}"
            );
        }
    }

    #[test]
    fn staged_cia_does_not_imply_installation() {
        let d = TempDir::new().unwrap();
        fs::create_dir(d.path().join("cias")).unwrap();
        fs::write(d.path().join("cias/Aura.cia"), b"cia").unwrap();
        let status = evaluate_aura_sd_status_from_paths(d.path(), None, None, None, false);
        assert!(status.1.contains("Finish installation"));
    }

    #[test]
    fn preflight_matches_secure_receiver_size_and_sprite_name_limits() {
        for (kind, name, max) in [
            (PushKind::Cia, "Demo.cia", PUSH_MAX_PAYLOAD_BYTES),
            (PushKind::NdsRom, "Demo.nds", 512 << 20),
            (PushKind::CoverBmp, "Art.bmp", 8 << 20),
            (PushKind::ThemeJson, "Art.json", 1 << 20),
            (PushKind::EffectJson, "snow.json", 32 << 10),
            (PushKind::EffectSprite, "snow__flake.png", 64 << 10),
        ] {
            check_wire_file(kind, name, max).unwrap();
            assert!(check_wire_file(kind, name, max + 1).is_err());
            assert!(check_wire_file(kind, name, 0).is_err());
        }
        for bad in [
            "snow.png",
            "snow__sprite__extra.png",
            "Snow__flake.png",
            "snow__CON.png",
        ] {
            assert!(check_wire_file(PushKind::EffectSprite, bad, 100).is_err());
        }
    }

    #[test]
    fn previews_transfers_before_connecting() {
        let folder = TempDir::new().unwrap();
        let demo = folder.path().join("Demo.NDS");
        fs::write(&demo, b"").unwrap();
        assert!(preview_transfer(&demo).is_err());
        fs::write(&demo, make_nds(0)).unwrap();
        let preview = preview_transfer(&demo).unwrap();
        assert_eq!(preview.kind, PushKind::NdsRom);
        assert_eq!(preview.total_bytes, 65536);
        assert!(preview.effect.is_none());
        assert!(preview_transfer(folder.path()).is_err());
        assert!(preview_transfer(&folder.path().join("CON.cia")).is_err());
    }

    #[test]
    fn previews_effect_directory_and_manifest_with_the_same_sprite_total() {
        let folder = TempDir::new().unwrap();
        let root = folder.path().join("my.pack");
        fs::create_dir(&root).unwrap();
        let sprite = root.join("star.png");
        let manifest = root.join("effect.json");
        fs::write(&manifest, br#"{
            "schemaVersion": 1, "id": "starburst", "name": "Starburst",
            "targets": ["n3ds", "o3ds"],
            "layers": [
                { "kind": "gradient" },
                { "kind": "particles", "shape": "sprite", "sprite": "star.png", "tiers": { "n3ds": { "count": 12 } } }
            ]
        }"#).unwrap();
        assert!(preview_transfer(&root).is_err());
        {
            let mut enc = png::Encoder::new(File::create(&sprite).unwrap(), 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&[255; 64])
                .unwrap();
        }
        let bytes = fs::metadata(&sprite).unwrap().len() + fs::metadata(&manifest).unwrap().len();
        for path in [&root, &manifest] {
            let preview = preview_transfer(path).unwrap();
            assert_eq!(preview.kind, PushKind::EffectJson);
            assert_eq!(preview.total_bytes, bytes);
            assert_eq!(preview.effect.unwrap().sprite_paths.len(), 1);
        }
    }

    #[test]
    fn infers_kind_and_rejects_unknown_ext() {
        assert_eq!(
            PushKind::infer_from_path(Path::new("game.cia")).unwrap(),
            PushKind::Cia
        );
        assert_eq!(
            PushKind::infer_from_path(Path::new("rom.NDS")).unwrap(),
            PushKind::NdsRom
        );
        assert_eq!(
            PushKind::infer_from_path(Path::new("cyber-berry.json")).unwrap(),
            PushKind::ThemeJson
        );
        assert_eq!(
            PushKind::infer_from_path(Path::new("AENE.bmp")).unwrap(),
            PushKind::CoverBmp
        );
        assert!(PushKind::infer_from_path(Path::new("bad.txt")).is_err());
    }

    #[test]
    fn validates_secure_pairing_key_and_filenames() {
        assert!(is_valid_pairing_code(KEY));
        assert!(!is_valid_pairing_code("042918"));
        assert!(!is_valid_pairing_code("42918"));
        assert!(!is_valid_pairing_code("12a456"));

        assert!(validate_push_filename("Homebrew_Demo.cia").is_ok());
        assert!(validate_push_filename("../evil.cia").is_err());
        assert!(validate_push_filename(".hidden.cia").is_err());
        assert!(validate_push_filename("CON.cia").is_err());
        assert!(validate_push_filename("bad:name.cia").is_err());
        assert!(validate_push_filename("trailing.").is_err());
    }

    #[test]
    fn extracts_cia_title_id() {
        let td = TempDir::new().unwrap();
        let cia_path = td.path().join("Sample.cia");
        // Minimal CIA layout: 0x20 byte header aligned to 64, 0 cert, 0 tik, 0x200 byte TMD with TID at +0x18C.
        let mut cia = vec![0u8; 64 + 0x200];
        cia[0..4].copy_from_slice(&0x20u32.to_le_bytes());
        cia[16..20].copy_from_slice(&0x200u32.to_le_bytes());
        cia[64 + 0x18C..64 + 0x194].copy_from_slice(&0x0004_0000_0A0A_0000u64.to_be_bytes());
        fs::write(&cia_path, cia).unwrap();
        assert_eq!(extract_cia_title_id(&cia_path), 0x0004_0000_0A0A_0000);
    }

    #[test]
    fn sender_marks_lost_or_malformed_receipts_uncertain_and_never_resends() {
        let dir = TempDir::new().unwrap();
        let data = make_nds(7);
        let path = dir.path().join("Demo.nds");
        fs::write(&path, &data).unwrap();
        for (reply, reason) in [
            (Reply::Rejected(1), "rejected"),
            (Reply::Rejected(2), "free space"),
            (Reply::Rejected(3), "already exists"),
            (Reply::Rejected(4), "declined"),
            (Reply::Failed(5), "verify"),
            (Reply::Rejected(6), "pending files"),
            (Reply::Lost, "UnknownCommit"),
            (Reply::WrongDigest, "UnknownCommit"),
            (Reply::Tampered, "UnknownCommit"),
            (Reply::Short, "UnknownCommit"),
            (Reply::ExcessHeartbeats, "UnknownCommit"),
        ] {
            let mut last = 0;
            let (channel, receiver) = mock::receiver(reply);
            let mut lost = false;
            let error = push_via_observed(
                HOST,
                KEY,
                &path,
                PushKind::NdsRom,
                "Demo.nds".into(),
                None,
                |_, _| Ok(channel),
                |done, _| last = done,
                |kind, name, digest| {
                    assert_eq!(kind, PushKind::NdsRom);
                    assert_eq!(name, "Demo.nds");
                    assert_eq!(digest, aura_lens_core::sha256_hex(&data));
                    lost = true;
                },
            )
            .unwrap_err();
            assert_eq!(lost, reason == "UnknownCommit");
            assert!(error.contains(reason), "{error}");
            assert!(!error.contains(KEY));
            assert_eq!(
                last,
                if matches!(reply, Reply::Rejected(_)) {
                    0
                } else {
                    data.len() as u64
                }
            );
            receiver.join().unwrap();
        }
    }

    #[test]
    fn artwork_and_theme_require_secure_consent() {
        let dir = TempDir::new().unwrap();
        for file in ["cover.bmp", "theme.json", "snow__sprite.png"] {
            let path = dir.path().join(file);
            fs::write(&path, b"private art").unwrap();
            let kind = PushKind::infer_from_path(&path).unwrap();
            let (channel, receiver) = mock::receiver(Reply::Ok);
            let report = push_via(
                HOST,
                KEY,
                &path,
                kind,
                file.into(),
                None,
                |_, _| Ok(channel),
                |_, _| {},
            )
            .unwrap();
            assert_eq!(receiver.join().unwrap(), (kind as u8, file.into()));
            assert_eq!(report.bytes_sent, 11);
            assert!(push_file_to_3ds(HOST, "123456", &path, |_, _| {}).is_err());
        }
    }

    #[test]
    fn effect_pack_validates_all_sprites_rejects_double_underscore_and_pushes_sprites_first() {
        let td = TempDir::new().unwrap();
        let fx_dir = td.path().join("twinkle");
        fs::create_dir_all(&fx_dir).unwrap();

        let write_tiny_png = |path: &Path| {
            let file = File::create(path).unwrap();
            let mut enc = png::Encoder::new(file, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&vec![255u8; 4 * 4 * 4]).unwrap();
        };

        write_tiny_png(&fx_dir.join("a.png"));
        write_tiny_png(&fx_dir.join("b.png"));

        // Second sprite missing must fail validation (not skipped after first!)
        fs::write(
            fx_dir.join("effect.json"),
            r#"{
              "schemaVersion": 1,
              "id": "twinkle",
              "name": "Twinkle",
              "layers": [
                { "kind": "particles", "shape": "sprite", "sprite": "a.png" },
                { "kind": "particles", "shape": "sprite", "sprite": "missing_b.png" }
              ]
            }"#,
        )
        .unwrap();
        assert!(validate_effect_pack_path(&fx_dir).is_err());

        // Double-underscore in id or sprite filename rejected
        fs::write(
            fx_dir.join("effect.json"),
            r#"{
              "schemaVersion": 1,
              "id": "bad__id",
              "name": "Twinkle",
              "layers": [
                { "kind": "particles", "shape": "sprite", "sprite": "a.png" }
              ]
            }"#,
        )
        .unwrap();
        assert!(validate_effect_pack_path(&fx_dir).is_err());

        // Valid 2-sprite pack pushes both sprites BEFORE effect.json
        fs::write(
            fx_dir.join("effect.json"),
            r#"{
              "schemaVersion": 1,
              "id": "twinkle",
              "name": "Twinkle",
              "layers": [
                { "kind": "particles", "shape": "sprite", "sprite": "a.png" },
                { "kind": "particles", "shape": "sprite", "sprite": "b.png" }
              ]
            }"#,
        )
        .unwrap();
        let val = validate_effect_pack_path(&fx_dir).unwrap();
        assert_eq!(val.sprite_paths.len(), 2);

        let mut handles = Vec::new();
        let reports = push_effect_pack_via(
            HOST,
            KEY,
            &fx_dir,
            |_, _| {
                let (channel, rx) = mock::receiver(Reply::Ok);
                handles.push(rx);
                Ok(channel)
            },
            |_, _| {},
        )
        .unwrap();
        let received: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let mut handles = vec![];
        let partial = push_effect_pack_via(
            HOST,
            KEY,
            &fx_dir,
            |_, _| {
                let (channel, rx) = mock::receiver(if handles.is_empty() {
                    Reply::Ok
                } else {
                    Reply::Rejected(4)
                });
                handles.push(rx);
                Ok(channel)
            },
            |_, _| {},
        )
        .unwrap_err();
        assert!(partial.starts_with("PartialPack: 1"));
        assert_eq!(handles.len(), 2);
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(reports.len(), 3);
        assert_eq!(
            received,
            vec![
                (PushKind::EffectSprite as u8, "twinkle__a.png".into()),
                (PushKind::EffectSprite as u8, "twinkle__b.png".into()),
                (PushKind::EffectJson as u8, "twinkle.json".into()),
            ]
        );
    }

    #[test]
    fn stages_aura_3dsx_cia_and_twl_bridge_atomically() {
        let dir = TempDir::new().unwrap();
        let src = dir.path().join("src");
        let sd = dir.path().join("sd");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&sd).unwrap();

        let dsx = src.join("Aura.3dsx");
        let cia = src.join("Aura.cia");
        let bridge = src.join("AURA_TWL_BRIDGE.nds");
        fs::write(&dsx, b"3DSX_BYTES").unwrap();
        fs::write(&cia, b"CIA_BYTES").unwrap();
        fs::write(&bridge, b"TWL_BRIDGE_BYTES").unwrap();

        let rep =
            stage_aura_3ds_bundle_from_paths(&sd, Some(&dsx), Some(&cia), Some(&bridge)).unwrap();
        assert_eq!(rep.staged_3dsx_rel.as_deref(), Some("3ds/Aura/Aura.3dsx"));
        assert_eq!(rep.staged_cia_rel.as_deref(), Some("cias/Aura.cia"));
        assert_eq!(
            rep.staged_twl_bridge_rel.as_deref(),
            Some("_aura/AURA_TWL_BRIDGE.nds")
        );
        assert!(rep.sha256_verified);
        assert_eq!(
            fs::read(sd.join("3ds/Aura/Aura.3dsx")).unwrap(),
            b"3DSX_BYTES"
        );
        assert_eq!(fs::read(sd.join("cias/Aura.cia")).unwrap(), b"CIA_BYTES");
        assert_eq!(
            fs::read(sd.join("_aura/AURA_TWL_BRIDGE.nds")).unwrap(),
            b"TWL_BRIDGE_BYTES"
        );
    }

    #[test]
    fn rollback_preserves_conflicting_file_and_original_backup() {
        let sd = TempDir::new().unwrap();
        let item = BundleStageItem {
            rel: "Aura.cia",
            bytes: b"new".to_vec(),
            expected_sha: Sha256::digest(b"new").into(),
            staged_path: sd.path().join("new.part"),
            dest_path: sd.path().join("Aura.cia"),
            backup_path: sd.path().join("bak.prev"),
            had_prev: true,
            promoted: false,
        };
        fs::write(&item.backup_path, b"old").unwrap();
        fs::write(&item.dest_path, b"usr").unwrap();
        assert!(item.rollback(sd.path()).is_err());
        let item = BundleStageItem {
            promoted: true,
            ..item
        };
        assert!(item.rollback(sd.path()).is_err());
        assert_eq!(fs::read(&item.dest_path).unwrap(), b"usr");
        assert_eq!(fs::read(&item.backup_path).unwrap(), b"old");
        fs::write(&item.dest_path, b"new").unwrap();
        item.rollback(sd.path()).unwrap();
        assert_eq!(fs::read(&item.dest_path).unwrap(), b"old");
    }

    #[test]
    fn r2_09_bundle_staging_rolls_back_all_targets_without_touching_part_siblings() {
        let dir = TempDir::new().unwrap();
        let src = dir.path().join("src");
        let sd = dir.path().join("sd");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(sd.join("3ds/Aura")).unwrap();
        fs::create_dir_all(sd.join("cias/Aura.cia")).unwrap(); // Directory blocks promotion of 2nd artifact!

        // Existing target 1 + unrelated Aura.part sibling must both remain untouched if bundle promotion fails
        fs::write(sd.join("3ds/Aura/Aura.3dsx"), b"OLD_3DSX").unwrap();
        fs::write(sd.join("3ds/Aura/Aura.part"), b"KEEP_UNRELATED_PART").unwrap();

        let dsx = src.join("Aura.3dsx");
        let cia = src.join("Aura.cia");
        let bridge = src.join("AURA_TWL_BRIDGE.nds");
        fs::write(&dsx, b"NEW_3DSX").unwrap();
        fs::write(&cia, b"NEW_CIA").unwrap();
        fs::write(&bridge, b"NEW_BRIDGE").unwrap();

        let err = stage_aura_3ds_bundle_from_paths(&sd, Some(&dsx), Some(&cia), Some(&bridge))
            .unwrap_err();
        assert!(!err.is_empty());

        // Prior 3dsx MUST be rolled back intact, no partial bridge written, and .part sibling untouched
        assert_eq!(
            fs::read(sd.join("3ds/Aura/Aura.3dsx")).unwrap(),
            b"OLD_3DSX"
        );
        assert_eq!(
            fs::read(sd.join("3ds/Aura/Aura.part")).unwrap(),
            b"KEEP_UNRELATED_PART"
        );
        assert!(!sd.join("_aura/AURA_TWL_BRIDGE.nds").exists());
    }

    #[test]
    fn ui_public_assets_cover_every_referenced_icon_and_preview() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let ui_dir = manifest_dir.join("../../ui");
        let ui_src = ui_dir.join("src");
        let ui_public = ui_dir.join("public");

        fn collect_src_files(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect_src_files(&path, out);
                } else if matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("svelte" | "ts" | "js")
                ) {
                    out.push(path);
                }
            }
        }

        let mut src_files = Vec::new();
        collect_src_files(&ui_src, &mut src_files);
        assert!(!src_files.is_empty());

        let mut refs = std::collections::BTreeSet::new();
        for file in src_files {
            let txt = fs::read_to_string(&file).unwrap();
            for quote in ['\'', '"'] {
                let mut rest = txt.as_str();
                let prefix = format!("{quote}/");
                while let Some(idx) = rest.find(&prefix) {
                    let after = &rest[idx + 1..];
                    if let Some(end) = after.find(quote) {
                        let cand = &after[..end];
                        if cand == "/app-icon.png"
                            || (cand.starts_with("/previews/") && cand.ends_with(".svg"))
                        {
                            refs.insert(cand.trim_start_matches('/').to_string());
                        }
                        rest = &after[end + 1..];
                    } else {
                        break;
                    }
                }
            }
        }

        assert!(
            refs.contains("app-icon.png") && refs.len() >= 30,
            "expected app-icon.png and preview SVGs in ui/src, got {refs:?}"
        );

        for rel in &refs {
            let full = ui_public.join(rel);
            assert!(
                full.is_file(),
                "Missing UI static asset: {}",
                full.display()
            );
            assert!(
                fs::metadata(&full).unwrap().len() > 0,
                "Empty UI static asset: {}",
                full.display()
            );
        }
    }

    #[test]
    fn evaluates_aura_sd_sha256_update_states() {
        let sd = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let dsx = src.path().join("Aura.3dsx");
        let cia = src.path().join("Aura.cia");
        let bridge = src.path().join("AURA_TWL_BRIDGE.nds");
        fs::write(&dsx, b"DSX_V1").unwrap();
        fs::write(&cia, b"CIA_V1").unwrap();
        fs::write(&bridge, b"BRIDGE_V1").unwrap();

        // 1. Not installed on empty SD
        let (st, _, _, _, _, _) = evaluate_aura_sd_status_from_paths(
            sd.path(),
            Some(&dsx),
            Some(&cia),
            Some(&bridge),
            false,
        );
        assert_eq!(st, AuraUpdateState::NotInstalled);

        // 2. Installed via HOME Menu only with no local files on Mac -> InstalledUnknownLocal
        let (st_unknown, _, _, _, _, _) =
            evaluate_aura_sd_status_from_paths(sd.path(), None, None, None, true);
        assert_eq!(st_unknown, AuraUpdateState::InstalledUnknownLocal);

        // 3. Staged matching files -> UpToDate
        stage_aura_3ds_bundle_from_paths(sd.path(), Some(&dsx), Some(&cia), Some(&bridge)).unwrap();
        let (st_ok, _, outdated, dm, cm, bm) = evaluate_aura_sd_status_from_paths(
            sd.path(),
            Some(&dsx),
            Some(&cia),
            Some(&bridge),
            false,
        );
        assert_eq!(st_ok, AuraUpdateState::UpToDate);
        assert!(outdated.is_empty());
        assert_eq!((dm, cm, bm), (Some(true), Some(true), Some(true)));

        // 4. Local Aura.3dsx rebuilt -> UpdateAvailable listing Aura.3dsx only
        fs::write(&dsx, b"DSX_V2_NEW").unwrap();
        let (st_upd, _, outdated_upd, dm2, cm2, bm2) = evaluate_aura_sd_status_from_paths(
            sd.path(),
            Some(&dsx),
            Some(&cia),
            Some(&bridge),
            true,
        );
        assert_eq!(st_upd, AuraUpdateState::UpdateAvailable);
        assert_eq!(outdated_upd, vec!["Aura.3dsx".to_string()]);
        assert_eq!((dm2, cm2, bm2), (Some(false), Some(true), Some(true)));
    }
}
