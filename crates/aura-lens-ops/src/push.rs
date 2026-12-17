use crate::executor::VolumeWriteGuard;
use aura_lens_core::schema::{BackdropEffectDoc, validate_effect_doc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, Write};
use std::net::{TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_CONTROL_LINE_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    Cia = 1,
    NdsRom = 2,
    ThemeJson = 3,
    CoverBmp = 4,
    EffectJson = 5,
    EffectSprite = 6,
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

pub const PUSH_PROTOCOL_VERSION: u8 = 2;
pub const PUSH_V2_HEADER_SIZE: usize = 96;
pub const PUSH_MAX_PAYLOAD_BYTES: u64 = 0xFFFF_FFFF; // 4 GiB - 1 (FAT32 cap)
pub const PUSH_TCP_PORT: u16 = 5000;
pub const PUSH_UDP_DISCOVERY_PORT: u16 = 5001;
pub const PUSH_DISCOVERY_PROBE: &[u8] = b"AURA_DISCOVER_V2";

pub fn is_valid_pairing_code(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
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

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let mut h = Sha256::new();
        h.update(key);
        key_block[..32].copy_from_slice(&h.finalize());
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut i_pad = [0u8; 64];
    let mut o_pad = [0u8; 64];
    for i in 0..64 {
        i_pad[i] = key_block[i] ^ 0x36;
        o_pad[i] = key_block[i] ^ 0x5c;
    }

    let mut inner = Sha256::new();
    inner.update(i_pad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_pad);
    outer.update(inner_digest);
    outer.finalize().into()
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

pub fn encode_push_v2_header(
    kind: PushKind,
    filename: &str,
    payload_size: u64,
    title_id: u64,
    nonce: [u8; 8],
    payload_sha256: [u8; 32],
    pairing_code: &str,
) -> Result<[u8; PUSH_V2_HEADER_SIZE], String> {
    validate_push_filename(filename)?;
    if payload_size == 0 || payload_size > PUSH_MAX_PAYLOAD_BYTES {
        return Err("Payload size must be 1 byte to 4 GiB - 1".into());
    }
    if !is_valid_pairing_code(pairing_code) {
        return Err(
            "Pairing code must be exact 6 numeric digits from your 3DS Receive sheet".into(),
        );
    }

    let name_len =
        u16::try_from(filename.len()).map_err(|_| "Filename exceeds 128 bytes".to_string())?;

    let mut out = [0u8; PUSH_V2_HEADER_SIZE];
    out[0..4].copy_from_slice(b"AURA");
    out[4] = PUSH_PROTOCOL_VERSION;
    out[5] = kind as u8;
    out[6..8].copy_from_slice(&name_len.to_be_bytes());
    out[8..16].copy_from_slice(&payload_size.to_be_bytes());
    out[16..24].copy_from_slice(&title_id.to_be_bytes());
    out[24..32].copy_from_slice(&nonce);
    out[32..64].copy_from_slice(&payload_sha256);

    let mut mac_msg = Vec::with_capacity(64 + filename.len());
    mac_msg.extend_from_slice(&out[0..64]);
    mac_msg.extend_from_slice(filename.as_bytes());
    let hmac = hmac_sha256(pairing_code.as_bytes(), &mac_msg);
    out[64..96].copy_from_slice(&hmac);
    Ok(out)
}

pub fn parse_discovery_reply(raw: &str) -> Option<Discovered3ds> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split('|');
    if parts.next()? != "AURA2" {
        return None;
    }
    let ip = parts.next()?.trim();
    let port: u16 = parts.next()?.trim().parse().ok()?;
    let model = parts.next()?.trim();
    if parts.next().is_some()
        || model.is_empty()
        || port < 1024
        || (ip != "0.0.0.0" && normalize_host_port(&format!("{ip}:{port}")).is_err())
    {
        return None;
    }
    Some(Discovered3ds {
        ip: ip.to_string(),
        tcp_port: port,
        model: model.to_string(),
    })
}

pub fn discover_3ds_receivers(timeout: Duration) -> Result<Vec<Discovered3ds>, String> {
    let sock = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| format!("Failed opening UDP discovery socket: {e}"))?;
    sock.set_broadcast(true)
        .map_err(|e| format!("Failed enabling UDP broadcast: {e}"))?;
    sock.set_read_timeout(Some(Duration::from_millis(180)))
        .map_err(|e| format!("Failed setting discovery timeout: {e}"))?;

    let target = format!("255.255.255.255:{PUSH_UDP_DISCOVERY_PORT}");
    let _ = sock.send_to(PUSH_DISCOVERY_PROBE, &target);

    let deadline = Instant::now() + timeout;
    let mut seen = BTreeSet::new();
    let mut results = Vec::new();
    let mut buf = [0u8; 256];

    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                if let Ok(text) = std::str::from_utf8(&buf[..n])
                    && let Some(mut item) = parse_discovery_reply(text)
                {
                    if item.ip == "0.0.0.0" {
                        item.ip = src.ip().to_string();
                    }
                    let key = format!("{}:{}", item.ip, item.tcp_port);
                    if item.ip == src.ip().to_string()
                        && normalize_host_port(&key).is_ok()
                        && seen.insert(key)
                    {
                        results.push(item);
                    }
                }
            }
            Err(_) => {
                if !results.is_empty() {
                    break;
                }
            }
        }
    }
    Ok(results)
}

fn generate_nonce() -> Result<[u8; 8], String> {
    let mut f = File::open("/dev/urandom")
        .map_err(|e| format!("Failed opening /dev/urandom for CSPRNG nonce: {e}"))?;
    let mut nonce = [0u8; 8];
    f.read_exact(&mut nonce)
        .map_err(|e| format!("Failed reading CSPRNG nonce from /dev/urandom: {e}"))?;
    Ok(nonce)
}

pub fn expected_push_accept(
    pairing_code: &str,
    nonce: &[u8; 8],
    payload_sha256: &[u8; 32],
) -> String {
    let mut msg = Vec::with_capacity(14 + 8 + 32);
    msg.extend_from_slice(b"AURA_ACCEPT_V2");
    msg.extend_from_slice(nonce);
    msg.extend_from_slice(payload_sha256);
    let mac = hmac_sha256(pairing_code.as_bytes(), &msg);
    format!("ACCEPT:{}", hex_encode_32(&mac))
}

pub fn expected_push_ack(pairing_code: &str, nonce: &[u8; 8], payload_sha256: &[u8; 32]) -> String {
    let mut msg = Vec::with_capacity(3 + 8 + 32);
    msg.extend_from_slice(b"OK|");
    msg.extend_from_slice(nonce);
    msg.extend_from_slice(payload_sha256);
    let mac = hmac_sha256(pairing_code.as_bytes(), &msg);
    format!("OK:{}", hex_encode_32(&mac))
}

fn read_bounded_line<R: BufRead>(reader: &mut R, max_len: usize) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(128);
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            if buf.is_empty() {
                return Err(std::io::Error::new(
                    ErrorKind::UnexpectedEof,
                    "Connection closed before receiving response line",
                ));
            }
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > max_len {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    format!("Control line exceeded {max_len} byte limit"),
                ));
            }
            buf.extend_from_slice(&avail[..take]);
            reader.consume(take);
            break;
        } else {
            let take = avail.len();
            if buf.len() + take > max_len {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    format!("Control line exceeded {max_len} byte limit"),
                ));
            }
            buf.extend_from_slice(avail);
            reader.consume(take);
        }
    }
    String::from_utf8(buf).map_err(|e| {
        std::io::Error::new(ErrorKind::InvalidData, format!("Invalid UTF-8 line: {e}"))
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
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
    let raw = fs::read_to_string(&json_path)
        .map_err(|e| format!("Failed reading {}: {e}", json_path.display()))?;
    let doc: BackdropEffectDoc =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid effect JSON: {e}"))?;
    validate_effect_doc(&doc)?;
    if doc.id.contains("__") {
        return Err(format!(
            "Effect id '{}' cannot contain '__' delimiter",
            doc.id
        ));
    }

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
        (size(path, filename(path)?)?, None)
    };
    Ok(TransferPreview {
        kind,
        total_bytes,
        effect,
    })
}

pub(crate) fn connect_receiver(addr: &str) -> Result<(TcpStream, TcpStream), String> {
    let stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|_| "Invalid receiver address")?,
        Duration::from_secs(12),
    )
    .map_err(|e| format!("Failed connecting to Aura on {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(90)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(45)))
        .map_err(|e| e.to_string())?;
    let reader = stream
        .try_clone()
        .map_err(|e| format!("Failed cloning TCP stream: {e}"))?;
    Ok((reader, stream))
}

fn push_file_with_kind_and_name<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    kind: PushKind,
    wire_filename: String,
    on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    push_via(
        host_port,
        pairing_code,
        file_path,
        kind,
        wire_filename,
        None,
        connect_receiver,
        on_progress,
    )
}

fn verifying_budget(total_bytes: u64) -> u64 {
    (total_bytes.div_ceil(512 * 1024) + 64).clamp(120, 16384)
}

fn read_final_receipt(
    mut reader: impl BufRead,
    sent: u64,
    wire_filename: &str,
    expected_ack: &str,
) -> Result<String, String> {
    // Aura sends a heartbeat every 64 reads of 8 KiB, including a partial
    // final read. Reserve one additional line for the authenticated receipt.
    let heartbeat_limit = verifying_budget(sent);
    let mut ack_out = None;
    for _ in 0..=heartbeat_limit {
        let line = match read_bounded_line(&mut reader, MAX_CONTROL_LINE_BYTES) {
            Ok(l) => l,
            Err(e) => {
                return Err(format!(
                    "UnknownCommit: Transfer of '{wire_filename}' finished streaming ({sent} bytes), \
but the 3DS connection timed out or dropped before final ACK ({e}). \
Inspect your 3DS Receive sheet / SD card before retrying."
                ));
            }
        };
        let trimmed = line.trim().to_string();
        if trimmed == "VERIFYING" {
            continue;
        }
        if !constant_time_eq(trimmed.as_bytes(), expected_ack.as_bytes()) {
            return Err(format!(
                "Aura 3DS rejected push or failed ACK authentication: {trimmed}"
            ));
        }
        ack_out = Some(trimmed);
        break;
    }
    ack_out.ok_or_else(|| {
            format!(
                "UnknownCommit: 3DS exceeded VERIFYING heartbeat limit while committing '{wire_filename}'."
            )
        })
}

pub(crate) fn push_via<F, R: Read, W: Write>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    kind: PushKind,
    wire_filename: String,
    reviewed_hash: Option<&str>,
    connect: impl FnOnce(&str) -> Result<(R, W), String>,
    mut on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    if !file_path.is_file() {
        return Err(format!("File not found: {}", file_path.display()));
    }
    if !is_valid_pairing_code(pairing_code) {
        return Err("Enter the 6-digit Pairing Code shown on your 3DS Receive sheet".into());
    }
    validate_push_filename(&wire_filename)?;

    let addr = normalize_host_port(host_port).or_else(|e| {
        // Unit tests use an ephemeral TCP receiver on the same machine.
        #[cfg(test)]
        if let Ok(local) = host_port.parse::<std::net::SocketAddrV4>()
            && local.ip().is_loopback()
            && local.port() >= 1024
        {
            return Ok(local.to_string());
        }
        Err(e)
    })?;
    let mut source = File::open(file_path).map_err(|e| e.to_string())?;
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
    let nonce = generate_nonce()?;
    let expected_accept = expected_push_accept(pairing_code, &nonce, &sha256);
    let expected_ack = expected_push_ack(pairing_code, &nonce, &sha256);
    let header = encode_push_v2_header(
        kind,
        &wire_filename,
        total_bytes,
        title_id,
        nonce,
        sha256,
        pairing_code,
    )?;

    let (reader, mut stream) = connect(&addr)?;
    stream
        .write_all(&header)
        .map_err(|e| format!("Failed sending Aura Push v2 header: {e}"))?;
    stream
        .write_all(wire_filename.as_bytes())
        .map_err(|e| format!("Failed sending filename: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("Failed flushing v2 header: {e}"))?;

    // Wait for authenticated Tap-to-Accept confirmation ("ACCEPT:<64-hex>\n") before streaming payload.
    let mut reader = BufReader::new(reader);
    let gate_line = read_bounded_line(&mut reader, MAX_CONTROL_LINE_BYTES)
        .map_err(|e| format!("Timed out or failed waiting for 3DS Tap-to-Accept: {e}"))?;
    let gate_trimmed = gate_line.trim();
    if gate_trimmed.starts_with("ERR:") {
        return Err(format!("Aura 3DS declined push: {gate_trimmed}"));
    }
    if !constant_time_eq(gate_trimmed.as_bytes(), expected_accept.as_bytes()) {
        return Err(format!(
            "Aura 3DS failed Tap-to-Accept authentication: {gate_trimmed}"
        ));
    }

    let mut f = source.take(total_bytes);
    let mut chunk = [0u8; 64 * 1024];
    let mut sent = 0u64;
    loop {
        let n = f
            .read(&mut chunk)
            .map_err(|e| format!("Failed reading {}: {e}", file_path.display()))?;
        if n == 0 {
            break;
        }
        stream
            .write_all(&chunk[..n])
            .map_err(|e| format!("Failed streaming payload: {e}"))?;
        sent += n as u64;
        on_progress(sent, total_bytes);
    }
    if sent != total_bytes {
        return Err("File shrank during transfer. Review it again.".into());
    }
    stream
        .flush()
        .map_err(|e| format!("UnknownCommit: Failed flushing TCP stream: {e}"))?;

    let final_ack = read_final_receipt(&mut reader, sent, &wire_filename, &expected_ack)?;

    Ok(PushReport {
        host_port: addr,
        filename: wire_filename,
        kind,
        title_id: (title_id != 0).then(|| format!("{title_id:016X}")),
        bytes_sent: sent,
        sha256_hex,
        server_ack: final_ack,
    })
}

pub fn push_file_to_3ds<F>(
    host_port: &str,
    pairing_code: &str,
    file_path: &Path,
    mut on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    let kind = PushKind::infer_from_path(file_path)?;
    if kind == PushKind::EffectJson {
        let reports = push_effect_pack_v2(host_port, pairing_code, file_path, on_progress)?;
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
    push_file_with_kind_and_name(
        host_port,
        pairing_code,
        file_path,
        kind,
        filename,
        |d, t| on_progress(d, t),
    )
}

/// Validates and pushes an `effect.json` pack (pushing all `<= 64x64` sprites first, then `effect.json`)
/// to `/_aura/effects/<id>/`.
pub fn push_effect_pack_v2<F>(
    host_port: &str,
    pairing_code: &str,
    effect_path: &Path,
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
            push_file_with_kind_and_name(
                host_port,
                pairing_code,
                sp_path,
                PushKind::EffectSprite,
                wire_sp_name,
                |d, t| on_progress(d, t),
            )
            .map_err(|e| partial(reports.len(), e))?,
        );
    }

    let wire_json_name = format!("{}.json", info.id);
    reports.push(
        push_file_with_kind_and_name(
            host_port,
            pairing_code,
            Path::new(&info.effect_json_path),
            PushKind::EffectJson,
            wire_json_name,
            |d, t| on_progress(d, t),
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

fn write_and_verify_in_stage(path: &Path, bytes: &[u8], expected: &[u8; 32]) -> Result<(), String> {
    {
        let mut f = File::create(path)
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
    crate::batch::directory(card_path, "_aura/staging", false)?;
    let aura_dir = card_path.join("_aura");
    fs::create_dir_all(&aura_dir)
        .map_err(|e| format!("Failed creating {}: {e}", aura_dir.display()))?;
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging_dir = aura_dir.join(format!(".stage_bundle_{}_{seq}", std::process::id()));
    if fs::symlink_metadata(&staging_dir).is_ok() {
        return Err(format!("Staging collision at {}", staging_dir.display()));
    }
    fs::create_dir_all(&staging_dir).map_err(|e| {
        format!(
            "Failed creating bundle staging dir {}: {e}",
            staging_dir.display()
        )
    })?;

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
                if let Some(parent) = item.dest_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed creating destination dir {}: {e}", parent.display())
                    })?;
                }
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
                        fs::rename(&item.dest_path, &item.backup_path).map_err(|e| {
                            format!(
                                "Failed backing up existing {}: {e}",
                                item.dest_path.display()
                            )
                        })?;
                        item.had_prev = true;
                    }
                }
            }

            for item in &mut items {
                fs::rename(&item.staged_path, &item.dest_path)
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
                if item.promoted {
                    let _ = fs::remove_file(&item.dest_path);
                }
                if item.had_prev && item.backup_path.is_file() {
                    let _ = fs::rename(&item.backup_path, &item.dest_path);
                }
            }
            return Err(err);
        }

        let staged_3dsx_rel = items
            .iter()
            .find(|i| i.rel == "3ds/Aura/Aura.3dsx")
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

    if outcome.is_err()
        && fs::read_dir(&staging_dir).is_ok_and(|mut entries| {
            entries.any(|e| {
                e.is_ok_and(|file| file.path().extension().is_some_and(|ext| ext == "prev"))
            })
        })
    {
        return Err(format!(
            "Rollback incomplete. Previous files preserved at {}",
            staging_dir.display()
        ));
    }
    let _ = fs::remove_dir_all(&staging_dir);
    outcome
}

/// Atomically stages Aura.3dsx (`/3ds/Aura/Aura.3dsx`), Aura.cia (`/cias/Aura.cia`),
/// and AURA_TWL_BRIDGE.nds (`/_aura/AURA_TWL_BRIDGE.nds`) to a 3DS SD card.
pub fn stage_aura_3ds_to_sd(card_path: &Path, bundle: &Path) -> Result<AuraStageReport, String> {
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    if crate::batch::mount(card_path)?.target != aura_lens_core::DeviceTarget::Nintendo3ds {
        return Err("Choose a recognized 3DS SD card.".into());
    }
    let mut files = Vec::new();
    for (name, rel) in [
        ("Aura.3dsx", "3ds/Aura/Aura.3dsx"),
        ("Aura.cia", "cias/Aura.cia"),
        ("AURA_TWL_BRIDGE.nds", "_aura/AURA_TWL_BRIDGE.nds"),
    ] {
        files.push((rel, crate::ds_support::bundled_file(bundle, name)?));
    }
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
            "Latest Aura build on your Mac is already staged on this card (SHA-256 verified)."
                .into(),
            outdated,
            dsx_match,
            cia_match,
            bridge_match,
        )
    } else {
        (
            AuraUpdateState::UpdateAvailable,
            format!("Newer local Aura build ready: {}.", outdated.join(", ")),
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
    use std::net::TcpListener;
    use std::thread;
    use tempfile::TempDir;

    #[test]
    fn large_receipts_consume_progress_lines_and_still_require_a_valid_ack() {
        let auth = expected_push_ack("123456", &[1; 8], &[7; 32]);
        for beats in [119u64, 120, 121, 256, 4096, 8192] {
            let bytes = (beats * 512 * 1024 - 8191).min(PUSH_MAX_PAYLOAD_BYTES);
            let mut messages = "VERIFYING\n".repeat(beats as usize);
            messages.push_str(&format!("{auth}\n"));
            assert_eq!(
                read_final_receipt(messages.as_bytes(), bytes, "Demo.nds", &auth).unwrap(),
                auth
            );
        }
        let excess = "VERIFYING\n".repeat(122);
        assert!(
            read_final_receipt(excess.as_bytes(), 100, "Demo.nds", &auth)
                .unwrap_err()
                .contains("UnknownCommit")
        );
    }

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
            "169.254.1.1:5000"
        );
        assert!(parse_discovery_reply("AURA2|8.8.8.8|5000|New").is_none());
        let d = TempDir::new().unwrap();
        for (file, bytes) in [
            ("bad.cia", make_cia(0x000400100a0a0000)),
            ("bad.nds", vec![0; 1000]),
        ] {
            let path = d.path().join(file);
            fs::write(&path, bytes).unwrap();
            let e = push_file_to_3ds("127.0.0.1:49001", "123456", &path, |_, _| {}).unwrap_err();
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
    fn previews_transfers_before_connecting() {
        let folder = TempDir::new().unwrap();
        let demo = folder.path().join("Demo.NDS");
        fs::write(&demo, b"").unwrap();
        assert!(preview_transfer(&demo).is_err());
        fs::write(&demo, b"demo").unwrap();
        let preview = preview_transfer(&demo).unwrap();
        assert_eq!(preview.kind, PushKind::NdsRom);
        assert_eq!(preview.total_bytes, 4);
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
    fn validates_push_v2_pairing_code_and_filenames() {
        assert!(is_valid_pairing_code("042918"));
        assert!(!is_valid_pairing_code("42918"));
        assert!(!is_valid_pairing_code("12a456"));

        assert!(validate_push_filename("Homebrew_Demo.cia").is_ok());
        assert!(validate_push_filename("../evil.cia").is_err());
        assert!(validate_push_filename(".hidden.cia").is_err());
        assert!(validate_push_filename("CON.cia").is_err());
        assert!(validate_push_filename("bad:name.cia").is_err());
        assert!(validate_push_filename("trailing.").is_err());

        let hdr = encode_push_v2_header(
            PushKind::Cia,
            "Demo.cia",
            PUSH_MAX_PAYLOAD_BYTES,
            0x0004_0000_0A0A_0000,
            [1, 2, 3, 4, 5, 6, 7, 8],
            [0xAA; 32],
            "123456",
        )
        .unwrap();
        assert_eq!(&hdr[0..4], b"AURA");
        assert_eq!(hdr[4], PUSH_PROTOCOL_VERSION);
        assert!(
            encode_push_v2_header(
                PushKind::Cia,
                "Demo.cia",
                PUSH_MAX_PAYLOAD_BYTES + 1,
                0,
                [0; 8],
                [0; 32],
                "123456"
            )
            .is_err()
        );
    }

    #[test]
    fn extracts_cia_title_id_and_parses_udp_discovery_reply() {
        let td = TempDir::new().unwrap();
        let cia_path = td.path().join("Sample.cia");
        // Minimal CIA layout: 0x20 byte header aligned to 64, 0 cert, 0 tik, 0x200 byte TMD with TID at +0x18C.
        let mut cia = vec![0u8; 64 + 0x200];
        cia[0..4].copy_from_slice(&0x20u32.to_le_bytes());
        cia[16..20].copy_from_slice(&0x200u32.to_le_bytes());
        cia[64 + 0x18C..64 + 0x194].copy_from_slice(&0x0004_0000_0A0A_0000u64.to_be_bytes());
        fs::write(&cia_path, cia).unwrap();
        assert_eq!(extract_cia_title_id(&cia_path), 0x0004_0000_0A0A_0000);

        let parsed = parse_discovery_reply("AURA2|192.168.1.42|5000|New 3DS\n").unwrap();
        assert_eq!(
            parsed,
            Discovered3ds {
                ip: "192.168.1.42".into(),
                tcp_port: 5000,
                model: "New 3DS".into()
            }
        );
        assert!(parse_discovery_reply("AURA1|192.168.1.42|5000|Old").is_none());
    }

    #[test]
    fn loopback_tcp_push_v2_authenticates_accepts_and_verifies_sha256() {
        let td = TempDir::new().unwrap();
        let cia_path = td.path().join("HomebrewDemo.cia");
        let mut payload = make_cia(0x000400000a0a0000);
        payload.resize(150_000, 1);
        fs::write(&cia_path, &payload).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pairing_code = "654321";

        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            assert_eq!(&hdr[0..4], b"AURA");
            assert_eq!(hdr[4], PUSH_PROTOCOL_VERSION);
            assert_eq!(hdr[5], PushKind::Cia as u8);
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let mut nonce = [0u8; 8];
            nonce.copy_from_slice(&hdr[24..32]);
            let mut expected_sha = [0u8; 32];
            expected_sha.copy_from_slice(&hdr[32..64]);

            let mut name_buf = vec![0u8; name_len];
            sock.read_exact(&mut name_buf).unwrap();
            assert_eq!(std::str::from_utf8(&name_buf).unwrap(), "HomebrewDemo.cia");

            let mut mac_msg = Vec::with_capacity(64 + name_len);
            mac_msg.extend_from_slice(&hdr[0..64]);
            mac_msg.extend_from_slice(&name_buf);
            assert_eq!(hmac_sha256(b"654321", &mac_msg), hdr[64..96]);

            let accept = expected_push_accept("654321", &nonce, &expected_sha);
            sock.write_all(format!("{accept}\n").as_bytes()).unwrap();

            let mut rx_payload = vec![0u8; size as usize];
            sock.read_exact(&mut rx_payload).unwrap();
            let actual_sha: [u8; 32] = Sha256::digest(&rx_payload).into();
            assert_eq!(actual_sha, expected_sha);

            let ack = expected_push_ack("654321", &nonce, &actual_sha);
            sock.write_all(format!("{ack}\n").as_bytes()).unwrap();
            ack
        });

        let mut progress_updates = Vec::new();
        let report = push_file_to_3ds(&addr.to_string(), pairing_code, &cia_path, |done, total| {
            progress_updates.push((done, total));
        })
        .unwrap();

        let expected_ack = handle.join().unwrap();
        assert_eq!(report.bytes_sent, 150_000);
        assert_eq!(report.server_ack, expected_ack);
        assert!(report.server_ack.starts_with("OK:"));
        assert_eq!(report.sha256_hex.len(), 64);
        assert_eq!(
            progress_updates.last().copied().unwrap(),
            (150_000, 150_000)
        );
    }

    #[test]
    fn loopback_tcp_push_v2_propagates_decline_and_bad_hmac() {
        let td = TempDir::new().unwrap();
        let nds_path = td.path().join("Demo.nds");
        fs::write(&nds_path, make_nds(1)).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut drain = [0u8; PUSH_V2_HEADER_SIZE + 8];
            sock.read_exact(&mut drain).unwrap();
            sock.write_all(b"ERR:Declined by user\n").unwrap();
        });

        let err = push_file_to_3ds(&addr.to_string(), "111222", &nds_path, |_, _| {}).unwrap_err();
        handle.join().unwrap();
        assert!(err.contains("Declined by user"));
    }

    #[test]
    fn golden_push_v2_header_matches_aura_core_fixture_byte_for_byte() {
        let raw = include_str!("../../../../aura-core/schemas/golden/push_v2_golden.json");
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let filename = v["filename"].as_str().unwrap();
        let payload_size = v["payloadSize"].as_u64().unwrap();
        let title_id = u64::from_str_radix(v["titleIdHex"].as_str().unwrap(), 16).unwrap();
        let nonce_hex = v["nonceHex"].as_str().unwrap();
        let mut nonce = [0u8; 8];
        for i in 0..8 {
            nonce[i] = u8::from_str_radix(&nonce_hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        let sha_hex = v["payloadSha256Hex"].as_str().unwrap();
        let mut payload_sha = [0u8; 32];
        for i in 0..32 {
            payload_sha[i] = u8::from_str_radix(&sha_hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        let code = v["pairingCode"].as_str().unwrap();
        let hdr = encode_push_v2_header(
            PushKind::Cia,
            filename,
            payload_size,
            title_id,
            nonce,
            payload_sha,
            code,
        )
        .unwrap();
        let got_hex: String = hdr.iter().map(|b| format!("{b:02x}")).collect();
        let got_hmac: String = hdr[64..96].iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got_hmac, v["headerHmacHex"].as_str().unwrap());
        assert_eq!(got_hex, v["header96Hex"].as_str().unwrap());
    }

    #[test]
    fn validates_and_pushes_effect_pack_with_optional_sprite() {
        let td = TempDir::new().unwrap();
        let fx_dir = td.path().join("starburst");
        fs::create_dir_all(&fx_dir).unwrap();

        // Write a tiny 4x4 PNG sprite using crate's png dependency
        let sprite_path = fx_dir.join("star.png");
        {
            let file = File::create(&sprite_path).unwrap();
            let mut enc = png::Encoder::new(file, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let pixels = vec![255u8; 4 * 4 * 4];
            writer.write_image_data(&pixels).unwrap();
        }

        let json_path = fx_dir.join("effect.json");
        fs::write(
            &json_path,
            r#"{
              "schemaVersion": 1,
              "id": "starburst",
              "name": "Starburst",
              "targets": ["n3ds", "o3ds"],
              "layers": [
                { "kind": "gradient" },
                { "kind": "particles", "shape": "sprite", "sprite": "star.png", "tiers": { "n3ds": { "count": 12 } } }
              ]
            }"#,
        )
        .unwrap();

        let val = validate_effect_pack_path(&fx_dir).unwrap();
        assert_eq!(val.id, "starburst");
        assert_eq!(val.sprite_dims, Some((4, 4)));

        // Spin a 2-connection loopback receiver for effect.json + star.png
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut received_kinds = Vec::new();
            let mut received_names = Vec::new();
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
                sock.read_exact(&mut hdr).unwrap();
                let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
                let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
                let mut nonce = [0u8; 8];
                nonce.copy_from_slice(&hdr[24..32]);
                let mut hdr_sha = [0u8; 32];
                hdr_sha.copy_from_slice(&hdr[32..64]);
                let mut name_buf = vec![0u8; name_len];
                sock.read_exact(&mut name_buf).unwrap();
                received_kinds.push(hdr[5]);
                received_names.push(String::from_utf8(name_buf).unwrap());
                let accept = expected_push_accept("123456", &nonce, &hdr_sha);
                sock.write_all(format!("{accept}\n").as_bytes()).unwrap();
                let mut payload = vec![0u8; size as usize];
                sock.read_exact(&mut payload).unwrap();
                let sha: [u8; 32] = Sha256::digest(&payload).into();
                let ack = expected_push_ack("123456", &nonce, &sha);
                sock.write_all(format!("{ack}\n").as_bytes()).unwrap();
            }
            (received_kinds, received_names)
        });

        let reports = push_effect_pack_v2(&addr.to_string(), "123456", &fx_dir, |_, _| {}).unwrap();
        let (kinds, names) = handle.join().unwrap();
        assert_eq!(reports.len(), 2);
        assert_eq!(
            kinds,
            vec![PushKind::EffectSprite as u8, PushKind::EffectJson as u8]
        );
        assert_eq!(names, vec!["starburst__star.png", "starburst.json"]);
    }

    #[test]
    fn push_v2_rejects_unauthenticated_or_tampered_ack_and_uses_csprng_nonces() {
        let n1 = generate_nonce().unwrap();
        let n2 = generate_nonce().unwrap();
        assert_ne!(n1, n2);

        let td = TempDir::new().unwrap();
        let nds_path = td.path().join("Demo.nds");
        fs::write(&nds_path, make_nds(1)).unwrap();

        // 1. Bare "OK" rejected
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let mut nonce = [0u8; 8];
            nonce.copy_from_slice(&hdr[24..32]);
            let mut hdr_sha = [0u8; 32];
            hdr_sha.copy_from_slice(&hdr[32..64]);
            let mut drain = vec![0u8; name_len];
            sock.read_exact(&mut drain).unwrap();
            let accept = expected_push_accept("123456", &nonce, &hdr_sha);
            sock.write_all(format!("{accept}\n").as_bytes()).unwrap();
            let mut payload = vec![0u8; size as usize];
            sock.read_exact(&mut payload).unwrap();
            sock.write_all(b"OK\n").unwrap();
        });
        let err = push_file_to_3ds(&addr.to_string(), "123456", &nds_path, |_, _| {}).unwrap_err();
        handle.join().unwrap();
        assert!(err.contains("ACK authentication"));

        // 2. Tampered MAC rejected
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let handle2 = thread::spawn(move || {
            let (mut sock, _) = listener2.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let mut nonce = [0u8; 8];
            nonce.copy_from_slice(&hdr[24..32]);
            let mut hdr_sha = [0u8; 32];
            hdr_sha.copy_from_slice(&hdr[32..64]);
            let mut drain = vec![0u8; name_len];
            sock.read_exact(&mut drain).unwrap();
            let accept = expected_push_accept("123456", &nonce, &hdr_sha);
            sock.write_all(format!("{accept}\n").as_bytes()).unwrap();
            let mut payload = vec![0u8; size as usize];
            sock.read_exact(&mut payload).unwrap();
            let fake_ack = format!("OK:{}", "00".repeat(32));
            sock.write_all(format!("{fake_ack}\n").as_bytes()).unwrap();
        });
        let err2 =
            push_file_to_3ds(&addr2.to_string(), "123456", &nds_path, |_, _| {}).unwrap_err();
        handle2.join().unwrap();
        assert!(err2.contains("ACK authentication"));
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

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut received = Vec::new();
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
                sock.read_exact(&mut hdr).unwrap();
                let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
                let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
                let mut nonce = [0u8; 8];
                nonce.copy_from_slice(&hdr[24..32]);
                let mut hdr_sha = [0u8; 32];
                hdr_sha.copy_from_slice(&hdr[32..64]);
                let mut name_buf = vec![0u8; name_len];
                sock.read_exact(&mut name_buf).unwrap();
                received.push((hdr[5], String::from_utf8(name_buf).unwrap()));
                let accept = expected_push_accept("123456", &nonce, &hdr_sha);
                sock.write_all(format!("{accept}\n").as_bytes()).unwrap();
                let mut payload = vec![0u8; size as usize];
                sock.read_exact(&mut payload).unwrap();
                let sha: [u8; 32] = Sha256::digest(&payload).into();
                let ack = expected_push_ack("123456", &nonce, &sha);
                sock.write_all(format!("{ack}\n").as_bytes()).unwrap();
            }
            received
        });

        let reports = push_effect_pack_v2(&addr.to_string(), "123456", &fx_dir, |_, _| {}).unwrap();
        let received = handle.join().unwrap();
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
    fn p1_11_and_r2_11_accept_hmac_verifying_heartbeats_bounded_lines_and_unknown_commit() {
        let td = TempDir::new().unwrap();
        let nds_path = td.path().join("Demo.nds");
        fs::write(&nds_path, make_nds(1)).unwrap();

        // 1. Bare unauthenticated ACCEPT\n MUST be rejected before streaming
        let listener1 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr1 = listener1.local_addr().unwrap();
        let h1 = thread::spawn(move || {
            let (mut sock, _) = listener1.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let mut name_buf = vec![0u8; name_len];
            sock.read_exact(&mut name_buf).unwrap();
            sock.write_all(b"ACCEPT\n").unwrap();
        });
        let err1 =
            push_file_to_3ds(&addr1.to_string(), "123456", &nds_path, |_, _| {}).unwrap_err();
        h1.join().unwrap();
        assert!(err1.contains("Tap-to-Accept authentication"));

        // 2. Authenticated ACCEPT:<hmac> + VERIFYING heartbeats + OK:<hmac> succeeds cleanly
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let h2 = thread::spawn(move || {
            let (mut sock, _) = listener2.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let mut nonce = [0u8; 8];
            nonce.copy_from_slice(&hdr[24..32]);
            let mut hdr_sha = [0u8; 32];
            hdr_sha.copy_from_slice(&hdr[32..64]);
            let mut name_buf = vec![0u8; name_len];
            sock.read_exact(&mut name_buf).unwrap();

            let accept = expected_push_accept("123456", &nonce, &hdr_sha);
            sock.write_all(format!("{accept}\n").as_bytes()).unwrap();

            let mut payload = vec![0u8; size as usize];
            sock.read_exact(&mut payload).unwrap();
            let actual_sha: [u8; 32] = Sha256::digest(&payload).into();
            sock.write_all(b"VERIFYING\nVERIFYING\n").unwrap();
            let ack = expected_push_ack("123456", &nonce, &actual_sha);
            sock.write_all(format!("{ack}\n").as_bytes()).unwrap();
            ack
        });
        let rep = push_file_to_3ds(&addr2.to_string(), "123456", &nds_path, |_, _| {}).unwrap();
        let expected_ack = h2.join().unwrap();
        assert_eq!(rep.server_ack, expected_ack);

        // 3. Disconnect/EOF after payload streaming returns explicit UnknownCommit
        let listener3 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let h3 = thread::spawn(move || {
            let (mut sock, _) = listener3.accept().unwrap();
            let mut hdr = [0u8; PUSH_V2_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let mut nonce = [0u8; 8];
            nonce.copy_from_slice(&hdr[24..32]);
            let mut hdr_sha = [0u8; 32];
            hdr_sha.copy_from_slice(&hdr[32..64]);
            let mut name_buf = vec![0u8; name_len];
            sock.read_exact(&mut name_buf).unwrap();

            let accept = expected_push_accept("123456", &nonce, &hdr_sha);
            sock.write_all(format!("{accept}\n").as_bytes()).unwrap();

            let mut payload = vec![0u8; size as usize];
            sock.read_exact(&mut payload).unwrap();
            sock.write_all(b"VERIFYING\n").unwrap();
            drop(sock);
        });
        let err3 =
            push_file_to_3ds(&addr3.to_string(), "123456", &nds_path, |_, _| {}).unwrap_err();
        h3.join().unwrap();
        assert!(err3.contains("UnknownCommit"));

        // 4. Bounded line reader rejects oversized control lines (> 256 bytes)
        let oversized = vec![b'A'; 300];
        let mut cursor = std::io::Cursor::new(oversized);
        assert!(read_bounded_line(&mut cursor, MAX_CONTROL_LINE_BYTES).is_err());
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
