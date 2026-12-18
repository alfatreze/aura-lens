use crate::atomic_fs::write_validated_atomic;
use crate::executor::{VolumeWriteGuard, resolve_confined_card_path};
use aura_lens_core::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tokio::task::JoinSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtCompileRequest {
    pub game_code: String,
    pub front_source: String,
    pub spine_source: Option<String>,
    pub back_source: Option<String>,
    #[serde(default)]
    pub target_filter: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtTargetStatus {
    Ok,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtTargetResult {
    pub target_id: String,
    pub rel_path: String,
    pub status: ArtTargetStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtCompileReport {
    pub game_code: String,
    pub ds_bmp_rel_path: String,
    pub ctr_dir_rel_path: String,
    pub ctr_t3x_compiled: bool,
    pub has_spine: bool,
    pub has_back: bool,
    pub dominant_accent_rgb: [u8; 3],
    #[serde(default)]
    pub overall_status: String,
    #[serde(default)]
    pub targets: Vec<ArtTargetResult>,
}

struct RgbaImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn sanitize_game_code(raw: &str) -> Result<String, String> {
    if raw
        .trim()
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && let Some(short) = extract_short_code4(raw)
    {
        return Ok(short);
    }
    Err("Enter a four-character game code or product code, e.g. AENE or CTR-P-BZLE.".into())
}

fn check_dimensions(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err(format!("Unsupported artwork dimensions ({w}x{h})"));
    }
    Ok(())
}

fn decode_png_bytes(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    // The pixel loop expects a byte per channel. Expand packed grayscale
    // and indexed images, including transparency, and normalize 16-bit art.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Failed parsing PNG header: {e}"))?;
    check_dimensions(reader.info().width, reader.info().height)?;
    let mut buf = vec![
        0u8;
        reader
            .output_buffer_size()
            .ok_or("PNG image buffer size overflow")?
    ];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("Failed decoding PNG frame: {e}"))?;
    let raw = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let px_count = (w as usize) * (h as usize);
    let mut rgba = vec![255u8; px_count * 4];

    match info.color_type {
        png::ColorType::Rgba => {
            rgba.copy_from_slice(&raw[..px_count * 4]);
        }
        png::ColorType::Rgb => {
            for i in 0..px_count {
                rgba[i * 4] = raw[i * 3];
                rgba[i * 4 + 1] = raw[i * 3 + 1];
                rgba[i * 4 + 2] = raw[i * 3 + 2];
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..px_count {
                let g = raw[i];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..px_count {
                let g = raw[i * 2];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = raw[i * 2 + 1];
            }
        }
        other => {
            return Err(format!(
                "Unsupported PNG color type {other:?} — convert image to RGB/RGBA PNG first"
            ));
        }
    }

    Ok(RgbaImage {
        width: w,
        height: h,
        rgba,
    })
}

fn decode_bmp_24_32(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return Err("Unsupported image file (expected PNG or 24/32-bit BMP)".into());
    }
    let data_off = u32::from_le_bytes(bytes[10..14].try_into().unwrap_or([0; 4])) as usize;
    let w = i32::from_le_bytes(bytes[18..22].try_into().unwrap_or([0; 4]));
    let h_signed = i32::from_le_bytes(bytes[22..26].try_into().unwrap_or([0; 4]));
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap_or([0; 2]));
    let comp = u32::from_le_bytes(bytes[30..34].try_into().unwrap_or([0; 4]));
    if w <= 0 || h_signed == 0 || comp != 0 || (bpp != 24 && bpp != 32) {
        return Err("BMP must be uncompressed 24-bit or 32-bit".into());
    }
    let width = w as u32;
    let height = h_signed.unsigned_abs();
    check_dimensions(width, height)?;
    let top_down = h_signed < 0;
    let row_stride = (((width as usize) * (bpp as usize) + 31) / 32) * 4;
    let mut rgba = vec![255u8; (width as usize) * (height as usize) * 4];
    for y in 0..height as usize {
        let src_y = if top_down {
            y
        } else {
            (height as usize) - 1 - y
        };
        let row_start = data_off + src_y * row_stride;
        for x in 0..width as usize {
            let p = row_start + x * ((bpp as usize) / 8);
            if p + (bpp as usize) / 8 > bytes.len() {
                return Err("Truncated BMP pixel data".into());
            }
            let out_i = (y * (width as usize) + x) * 4;
            rgba[out_i] = bytes[p + 2];
            rgba[out_i + 1] = bytes[p + 1];
            rgba[out_i + 2] = bytes[p];
            rgba[out_i + 3] = if bpp == 32 { bytes[p + 3] } else { 255 };
        }
    }
    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}

fn decode_jpeg_bytes(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder
        .read_info()
        .map_err(|e| format!("Failed parsing JPEG header: {e}"))?;
    let info = decoder.info().ok_or("Missing JPEG image metadata")?;
    let w = info.width as u32;
    let h = info.height as u32;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err(format!("Unsupported JPEG dimensions ({w}x{h})"));
    }
    let raw = decoder
        .decode()
        .map_err(|e| format!("Failed decoding JPEG frame: {e}"))?;
    let px_count = (w as usize) * (h as usize);
    let mut rgba = vec![255u8; px_count * 4];
    match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            if raw.len() < px_count {
                return Err("Truncated L8 JPEG buffer".into());
            }
            for i in 0..px_count {
                let g = raw[i];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = 255;
            }
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            if raw.len() < px_count * 3 {
                return Err("Truncated RGB24 JPEG buffer".into());
            }
            for i in 0..px_count {
                rgba[i * 4] = raw[i * 3];
                rgba[i * 4 + 1] = raw[i * 3 + 1];
                rgba[i * 4 + 2] = raw[i * 3 + 2];
                rgba[i * 4 + 3] = 255;
            }
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            if raw.len() < px_count * 4 {
                return Err("Truncated CMYK32 JPEG buffer".into());
            }
            for i in 0..px_count {
                let c = raw[i * 4] as u16;
                let m = raw[i * 4 + 1] as u16;
                let y = raw[i * 4 + 2] as u16;
                let k = raw[i * 4 + 3] as u16;
                rgba[i * 4] = ((c * k) / 255) as u8;
                rgba[i * 4 + 1] = ((m * k) / 255) as u8;
                rgba[i * 4 + 2] = ((y * k) / 255) as u8;
                rgba[i * 4 + 3] = 255;
            }
        }
        other => {
            return Err(format!("Unsupported JPEG pixel format {other:?}"));
        }
    }
    Ok(RgbaImage {
        width: w,
        height: h,
        rgba,
    })
}

fn is_png_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn is_jpeg_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF
}

fn decode_image_bytes(bytes: &[u8]) -> Result<RgbaImage, String> {
    if is_png_magic(bytes) {
        decode_png_bytes(bytes)
    } else if is_jpeg_magic(bytes) {
        decode_jpeg_bytes(bytes)
    } else {
        decode_bmp_24_32(bytes)
    }
}

fn load_local_image(trimmed: &str) -> Result<RgbaImage, String> {
    let mut bytes = vec![];
    let file = File::open(trimmed).map_err(|e| format!("Failed reading artwork file: {e}"))?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Choose a local image file.".into());
    }
    file.take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("Image exceeds the 16 MiB limit.".into());
    }
    decode_image_bytes(&bytes)
}

async fn load_image_from_source(src: &str) -> Result<RgbaImage, String> {
    let trimmed = src.trim();
    if trimmed.contains("://") {
        validate_artwork_sync_url(trimmed)?;
        fetch_url_image(&build_gametdb_client()?, trimmed, "Custom artwork", "cover")
            .await?
            .ok_or_else(|| "No supported JPEG or PNG was found at this address.".into())
    } else {
        load_local_image(trimmed)
    }
}

fn resize_bilinear(src: &RgbaImage, dst_w: u32, dst_h: u32) -> RgbaImage {
    let mut out = vec![255u8; (dst_w as usize) * (dst_h as usize) * 4];
    for y in 0..dst_h {
        let fy = if dst_h > 1 {
            (y as f32) * ((src.height - 1) as f32) / ((dst_h - 1) as f32)
        } else {
            0.0
        };
        let y0 = (fy.floor() as u32).min(src.height - 1);
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = fy - (y0 as f32);

        for x in 0..dst_w {
            let fx = if dst_w > 1 {
                (x as f32) * ((src.width - 1) as f32) / ((dst_w - 1) as f32)
            } else {
                0.0
            };
            let x0 = (fx.floor() as u32).min(src.width - 1);
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = fx - (x0 as f32);

            let sample = |sx: u32, sy: u32, c: usize| -> f32 {
                let idx = ((sy * src.width + sx) as usize) * 4 + c;
                src.rgba[idx] as f32
            };

            for c in 0..4 {
                let top = sample(x0, y0, c) * (1.0 - wx) + sample(x1, y0, c) * wx;
                let bot = sample(x0, y1, c) * (1.0 - wx) + sample(x1, y1, c) * wx;
                let v = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
                out[((y * dst_w + x) as usize) * 4 + c] = v;
            }
        }
    }
    RgbaImage {
        width: dst_w,
        height: dst_h,
        rgba: out,
    }
}

/// Encodes an Aura Lite compatible 128x96 8-bit indexed uncompressed BMP matching `BmpHeader::Validate`.
fn encode_ds_indexed_bmp_128x96(img: &RgbaImage) -> Vec<u8> {
    let resized = resize_bilinear(img, 128, 96);
    // Uniform RGB332-ish 256-entry palette (8x8x4 = 256 levels) weighted smoothly or frequency-mapped.
    let mut freq: HashMap<(u8, u8, u8), usize> = HashMap::new();
    for px in resized.rgba.chunks_exact(4) {
        let qr = (px[0] >> 3) << 3;
        let qg = (px[1] >> 3) << 3;
        let qb = (px[2] >> 3) << 3;
        *freq.entry((qr, qg, qb)).or_insert(0) += 1;
    }
    let mut ranked: Vec<((u8, u8, u8), usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut palette = Vec::with_capacity(256);
    for (col, _) in ranked.into_iter().take(256) {
        palette.push(col);
    }
    while palette.len() < 256 {
        let i = palette.len();
        let r = ((i >> 5) & 7) as u8 * 36;
        let g = ((i >> 2) & 7) as u8 * 36;
        let b = (i & 3) as u8 * 85;
        palette.push((r, g, b));
    }

    let pixel_bytes = 128 * 96;
    let data_offset: u32 = 14 + 40 + 256 * 4; // 0x436
    let file_size: u32 = data_offset + (pixel_bytes as u32);

    let mut out = Vec::with_capacity(file_size as usize);
    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_offset.to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&128i32.to_le_bytes());
    out.extend_from_slice(&96i32.to_le_bytes()); // bottom-up positive height
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB uncompressed
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&256u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    for &(r, g, b) in &palette {
        out.extend_from_slice(&[b, g, r, 0]);
    }

    // Bottom-up BMP rows
    for y in (0..96usize).rev() {
        for x in 0..128usize {
            let p = &resized.rgba[(y * 128 + x) * 4..][..4];
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            let mut best_idx = 0u8;
            let mut best_dist = i32::MAX;
            for (idx, &(pr, pg, pb)) in palette.iter().enumerate() {
                let dr = r - pr as i32;
                let dg = g - pg as i32;
                let db = b - pb as i32;
                let d = dr * dr + dg * dg + db * db;
                if d < best_dist {
                    best_dist = d;
                    best_idx = idx as u8;
                    if d == 0 {
                        break;
                    }
                }
            }
            out.push(best_idx);
        }
    }

    out
}

fn write_png_rgba(path: &Path, img: &RgbaImage) -> Result<(), String> {
    let f =
        File::create_new(path).map_err(|e| format!("Failed creating {}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(f, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|e| format!("Failed encoding PNG header: {e}"))?;
    writer
        .write_image_data(&img.rgba)
        .map_err(|e| format!("Failed writing PNG data: {e}"))
}

fn dominant_accent(img: &RgbaImage) -> [u8; 3] {
    let mut best = [255u8, 141u8, 184u8];
    let mut best_score = 0i32;
    for px in img.rgba.chunks_exact(4) {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        let maxc = r.max(g).max(b);
        let minc = r.min(g).min(b);
        if maxc < 36 {
            continue;
        }
        let sat = maxc - minc;
        let score = sat * 2 + maxc;
        if score > best_score {
            best_score = score;
            best = [px[0], px[1], px[2]];
        }
    }
    best
}

fn validate_ds_bmp(bytes: &[u8]) -> bool {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return false;
    }
    let declared_size = u32::from_le_bytes(bytes[2..6].try_into().unwrap_or([0; 4])) as usize;
    let data_offset = u32::from_le_bytes(bytes[10..14].try_into().unwrap_or([0; 4])) as usize;
    let dib_size = u32::from_le_bytes(bytes[14..18].try_into().unwrap_or([0; 4]));
    let width = i32::from_le_bytes(bytes[18..22].try_into().unwrap_or([0; 4]));
    let height = i32::from_le_bytes(bytes[22..26].try_into().unwrap_or([0; 4]));
    let planes = u16::from_le_bytes(bytes[26..28].try_into().unwrap_or([0; 2]));
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap_or([0; 2]));
    let compression = u32::from_le_bytes(bytes[30..34].try_into().unwrap_or([0; 4]));
    declared_size == bytes.len()
        && data_offset >= 54
        && data_offset <= bytes.len()
        && dib_size == 40
        && width == 128
        && height == 96
        && planes == 1
        && bpp == 8
        && compression == 0
        && bytes.len() == 0x436 + 128 * 96
}

fn validate_non_empty(bytes: &[u8]) -> bool {
    !bytes.is_empty()
}

fn validate_json_object(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|v| v.is_object())
}

fn compile_3ds_face(
    img: &RgbaImage,
    w: u32,
    h: u32,
    dir: &Path,
    stem: &str,
) -> Result<bool, String> {
    let scaled = resize_bilinear(img, w, h);
    let temp_png = dir.join(format!("{stem}.{}.tmp.png", std::process::id()));
    write_png_rgba(&temp_png, &scaled)?;

    let t3x_out = dir.join(format!("{stem}.t3x"));
    let t3x_stage = dir.join(format!("{stem}.{}.stage.t3x", std::process::id()));
    let tex3ds_bin = Path::new("/opt/devkitpro/tools/bin/tex3ds");
    let staged_t3x_bytes = if tex3ds_bin.is_file() {
        let _ = fs::remove_file(&t3x_stage);
        let status = Command::new(tex3ds_bin)
            .args([
                "-f",
                "rgb565",
                "-z",
                "auto",
                "-o",
                &t3x_stage.display().to_string(),
                &temp_png.display().to_string(),
            ])
            .status();
        let bytes = if status.is_ok_and(|s| s.success() && t3x_stage.is_file()) {
            fs::read(&t3x_stage).ok().filter(|b| !b.is_empty())
        } else {
            None
        };
        let _ = fs::remove_file(&t3x_stage);
        bytes
    } else {
        None
    };
    let _ = fs::remove_file(&temp_png);

    let compiled_t3x = if let Some(t3x_bytes) = staged_t3x_bytes {
        write_validated_atomic(&t3x_out, &t3x_bytes, validate_non_empty)
            .map_err(|e| format!("Failed writing 3DS texture {stem}.t3x: {e}"))?;
        true
    } else {
        // Clean raw RGB565 fallback when devkitPro tex3ds is not installed.
        let mut raw565 = Vec::with_capacity((w * h * 2) as usize);
        for px in scaled.rgba.chunks_exact(4) {
            let r5 = (px[0] >> 3) as u16;
            let g6 = (px[1] >> 2) as u16;
            let b5 = (px[2] >> 3) as u16;
            let v = (r5 << 11) | (g6 << 5) | b5;
            raw565.extend_from_slice(&v.to_le_bytes());
        }
        let expected_len = (w as usize) * (h as usize) * 2;
        write_validated_atomic(&dir.join(format!("{stem}.rgb565")), &raw565, |b| {
            b.len() == expected_len
        })
        .map_err(|e| format!("Failed writing raw RGB565 fallback: {e}"))?;
        false
    };
    Ok(compiled_t3x)
}

const ALL_ART_TARGETS: &[&str] = &[
    "pico_nds_bmp",
    "aura_nds_mirror",
    "ctr_front",
    "ctr_spine",
    "ctr_back",
    "ctr_manifest",
];

fn validate_target_filter(filter: Option<&Vec<String>>) -> Result<(), String> {
    let Some(list) = filter else {
        return Ok(());
    };
    if list.is_empty() {
        return Err("target_filter cannot be empty when specified".into());
    }
    for t in list {
        if !ALL_ART_TARGETS.contains(&t.as_str()) {
            return Err(format!("Unsupported artwork target '{t}'"));
        }
    }
    Ok(())
}

fn compile_dual_target_art_images(
    card_path: &Path,
    code: String,
    front_img: RgbaImage,
    spine_img: Option<RgbaImage>,
    back_img: Option<RgbaImage>,
    target_filter: Option<&Vec<String>>,
) -> Result<ArtCompileReport, String> {
    validate_target_filter(target_filter)?;
    let is_enabled =
        |id: &str| -> bool { target_filter.is_none_or(|list| list.iter().any(|t| t == id)) };

    let accent = dominant_accent(&front_img);
    let ds_bmp = encode_ds_indexed_bmp_128x96(&front_img);
    let ds_bmp_rel_path = format!("_pico/covers/nds/{code}.bmp");
    let aura_nds_rel_path = format!("_aura/covers/nds/{code}.bmp");
    let ctr_dir_rel_path = format!("_aura/covers/3ds/{code}");

    // Resolve every requested destination before any mutations, including intermediate directories.
    let pico_dest = resolve_confined_card_path(card_path, &ds_bmp_rel_path)?;
    let aura_dest = resolve_confined_card_path(card_path, &aura_nds_rel_path)?;
    let ctr_dir = resolve_confined_card_path(card_path, &ctr_dir_rel_path)?;
    for face in ["front", "spine", "back"] {
        for suffix in ["t3x", "rgb565"] {
            resolve_confined_card_path(card_path, &format!("{ctr_dir_rel_path}/{face}.{suffix}"))?;
        }
    }
    resolve_confined_card_path(card_path, &format!("{ctr_dir_rel_path}/art_manifest.json"))?;
    let mut targets = Vec::with_capacity(6);

    // 1. DS target: 128x96 8-bit indexed BMP for Aura Lite (/_pico/covers/nds/<CODE>.bmp)
    if is_enabled("pico_nds_bmp") {
        let ds_dir = pico_dest.parent().ok_or("Missing artwork directory")?;
        let res = fs::create_dir_all(&ds_dir)
            .map_err(|e| format!("Failed creating DS cover dir: {e}"))
            .and_then(|()| {
                write_validated_atomic(&pico_dest, &ds_bmp, validate_ds_bmp)
                    .map_err(|e| format!("Failed writing DS BMP cover: {e}"))
            });
        match res {
            Ok(()) => targets.push(ArtTargetResult {
                target_id: "pico_nds_bmp".into(),
                rel_path: ds_bmp_rel_path.clone(),
                status: ArtTargetStatus::Ok,
                error: None,
            }),
            Err(err) => targets.push(ArtTargetResult {
                target_id: "pico_nds_bmp".into(),
                rel_path: ds_bmp_rel_path.clone(),
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "pico_nds_bmp".into(),
            rel_path: ds_bmp_rel_path.clone(),
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    // 2. Mirror DS BMP into /_aura/covers/nds/ for Aura 3DS DS cover fallback.
    if is_enabled("aura_nds_mirror") {
        let aura_nds_dir = aura_dest.parent().ok_or("Missing artwork directory")?;
        let res = fs::create_dir_all(&aura_nds_dir)
            .map_err(|e| format!("Failed creating Aura DS cover dir: {e}"))
            .and_then(|()| {
                write_validated_atomic(&aura_dest, &ds_bmp, validate_ds_bmp)
                    .map_err(|e| format!("Failed writing Aura DS BMP cover mirror: {e}"))
            });
        match res {
            Ok(()) => targets.push(ArtTargetResult {
                target_id: "aura_nds_mirror".into(),
                rel_path: aura_nds_rel_path.clone(),
                status: ArtTargetStatus::Ok,
                error: None,
            }),
            Err(err) => targets.push(ArtTargetResult {
                target_id: "aura_nds_mirror".into(),
                rel_path: aura_nds_rel_path.clone(),
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "aura_nds_mirror".into(),
            rel_path: aura_nds_rel_path,
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    // 3-6. 3DS targets: PICA200 .t3x (or RGB565 fallback) front + optional spine + back + manifest

    let ctr_dir_ready = if is_enabled("ctr_front")
        || (is_enabled("ctr_spine") && spine_img.is_some())
        || (is_enabled("ctr_back") && back_img.is_some())
        || is_enabled("ctr_manifest")
    {
        fs::create_dir_all(&ctr_dir).map_err(|e| format!("Failed creating 3DS cover dir: {e}"))
    } else {
        Ok(())
    };

    let mut ctr_t3x_compiled = false;
    if is_enabled("ctr_front") {
        let res = ctr_dir_ready
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|()| compile_3ds_face(&front_img, 128, 128, &ctr_dir, "front"));
        match res {
            Ok(t3x) => {
                ctr_t3x_compiled = t3x;
                let ext = if t3x { "t3x" } else { "rgb565" };
                targets.push(ArtTargetResult {
                    target_id: "ctr_front".into(),
                    rel_path: format!("{ctr_dir_rel_path}/front.{ext}"),
                    status: ArtTargetStatus::Ok,
                    error: None,
                });
            }
            Err(err) => targets.push(ArtTargetResult {
                target_id: "ctr_front".into(),
                rel_path: format!("{ctr_dir_rel_path}/front"),
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "ctr_front".into(),
            rel_path: format!("{ctr_dir_rel_path}/front"),
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    let mut has_spine = false;
    if is_enabled("ctr_spine")
        && let Some(sp_img) = spine_img
    {
        let res = ctr_dir_ready
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|()| compile_3ds_face(&sp_img, 32, 128, &ctr_dir, "spine"));
        match res {
            Ok(t3x) => {
                has_spine = true;
                let ext = if t3x { "t3x" } else { "rgb565" };
                targets.push(ArtTargetResult {
                    target_id: "ctr_spine".into(),
                    rel_path: format!("{ctr_dir_rel_path}/spine.{ext}"),
                    status: ArtTargetStatus::Ok,
                    error: None,
                });
            }
            Err(err) => targets.push(ArtTargetResult {
                target_id: "ctr_spine".into(),
                rel_path: format!("{ctr_dir_rel_path}/spine"),
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "ctr_spine".into(),
            rel_path: format!("{ctr_dir_rel_path}/spine"),
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    let mut has_back = false;
    if is_enabled("ctr_back")
        && let Some(bk_img) = back_img
    {
        let res = ctr_dir_ready
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|()| compile_3ds_face(&bk_img, 128, 128, &ctr_dir, "back"));
        match res {
            Ok(t3x) => {
                has_back = true;
                let ext = if t3x { "t3x" } else { "rgb565" };
                targets.push(ArtTargetResult {
                    target_id: "ctr_back".into(),
                    rel_path: format!("{ctr_dir_rel_path}/back.{ext}"),
                    status: ArtTargetStatus::Ok,
                    error: None,
                });
            }
            Err(err) => targets.push(ArtTargetResult {
                target_id: "ctr_back".into(),
                rel_path: format!("{ctr_dir_rel_path}/back"),
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "ctr_back".into(),
            rel_path: format!("{ctr_dir_rel_path}/back"),
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    let manifest_rel_path = format!("{ctr_dir_rel_path}/art_manifest.json");
    if is_enabled("ctr_manifest") {
        let manifest = serde_json::json!({
            "gameCode": code,
            "dsBmp": ds_bmp_rel_path,
            "dsBmpSha256": sha256_hex(&ds_bmp),
            "t3xCompiled": ctr_t3x_compiled,
            "hasSpine": has_spine,
            "hasBack": has_back,
            "dominantAccentRgb": accent,
        });
        let res = ctr_dir_ready
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|()| {
                serde_json::to_vec_pretty(&manifest)
                    .map_err(|e| format!("Failed serializing art manifest: {e}"))
            })
            .and_then(|manifest_bytes| {
                write_validated_atomic(
                    &ctr_dir.join("art_manifest.json"),
                    &manifest_bytes,
                    validate_json_object,
                )
                .map_err(|e| format!("Failed writing art manifest: {e}"))
            });
        match res {
            Ok(()) => targets.push(ArtTargetResult {
                target_id: "ctr_manifest".into(),
                rel_path: manifest_rel_path,
                status: ArtTargetStatus::Ok,
                error: None,
            }),
            Err(err) => targets.push(ArtTargetResult {
                target_id: "ctr_manifest".into(),
                rel_path: manifest_rel_path,
                status: ArtTargetStatus::Failed,
                error: Some(err),
            }),
        }
    } else {
        targets.push(ArtTargetResult {
            target_id: "ctr_manifest".into(),
            rel_path: manifest_rel_path,
            status: ArtTargetStatus::Skipped,
            error: None,
        });
    }

    let ok_count = targets
        .iter()
        .filter(|t| t.status == ArtTargetStatus::Ok)
        .count();
    let failed: Vec<&ArtTargetResult> = targets
        .iter()
        .filter(|t| t.status == ArtTargetStatus::Failed)
        .collect();

    if ok_count == 0 {
        let details = if failed.is_empty() {
            "No artwork targets were enabled.".to_string()
        } else {
            failed
                .iter()
                .map(|t| {
                    format!(
                        "{}: {}",
                        t.target_id,
                        t.error.as_deref().unwrap_or("failed")
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        };
        return Err(format!("All enabled artwork targets failed: {details}"));
    }

    let overall_status = if failed.is_empty() {
        "ok".to_string()
    } else {
        "partial".to_string()
    };

    Ok(ArtCompileReport {
        game_code: code,
        ds_bmp_rel_path,
        ctr_dir_rel_path,
        ctr_t3x_compiled,
        has_spine,
        has_back,
        dominant_accent_rgb: accent,
        overall_status,
        targets,
    })
}

pub fn compile_dual_target_art_local(
    card_path: &Path,
    req: &ArtCompileRequest,
) -> Result<ArtCompileReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    validate_target_filter(req.target_filter.as_ref())?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let code = sanitize_game_code(&req.game_code)?;
    let front_img = load_local_image(req.front_source.trim())?;
    let spine_img = req
        .spine_source
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| load_local_image(s.trim()))
        .transpose()?;
    let back_img = req
        .back_source
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| load_local_image(s.trim()))
        .transpose()?;
    compile_dual_target_art_images(
        card_path,
        code,
        front_img,
        spine_img,
        back_img,
        req.target_filter.as_ref(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncBoxArtStatus {
    Synced,
    SkippedExisting,
    NotFound,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBoxArtItem {
    pub code4: String,
    pub platform: String,
    pub title_hint: String,
    pub status: SyncBoxArtStatus,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBoxArtReport {
    pub total_titles: usize,
    pub synced: usize,
    pub skipped_existing: usize,
    pub not_found: usize,
    pub failed: usize,
    pub items: Vec<SyncBoxArtItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredCoverTarget {
    pub code4: String,
    pub is_3ds: bool,
    pub title_hint: String,
}

const MAX_GAMETDB_PNG_BYTES: usize = 2 * 1024 * 1024;
const MAX_AIDX_BYTES: u64 = 16 * 1024 * 1024;

pub fn extract_short_code4(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if matches!(
        clean.as_str(),
        "" | "CTR-3DSX" | "CTR-CART" | "NTR-NDS" | "NTR-SLOT1"
    ) {
        return None;
    }
    if clean.len() == 4 && clean.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Some(clean);
    }
    if let Some((_, tail)) = clean.rsplit_once('-')
        && tail.len() == 4
        && tail.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Some(tail.to_string());
    }
    None
}

fn read_nds_gamecode4(rom_path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(rom_path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() < 0x10 {
        return None;
    }
    let mut f = File::open(rom_path).ok()?;
    let mut hdr = [0u8; 0x10];
    f.read_exact(&mut hdr).ok()?;
    let raw = std::str::from_utf8(&hdr[0x0C..0x10]).ok()?;
    extract_short_code4(raw)
}

fn parse_aidx_v3_targets(
    card_path: &Path,
    bytes: &[u8],
    out: &mut BTreeMap<(bool, String), DiscoveredCoverTarget>,
) {
    for row in crate::library::index_rows(bytes) {
        if matches!(row.platform, 0 | 2) && !crate::library::retail_code(row.id, &row.code) {
            continue;
        }
        let (plat, name, nds_path, product_code) = (row.platform, row.name, row.nds_path, row.code);
        // platform: 0=Ctr3ds, 1=NdsSd, 2=VirtualConsole
        if plat == 0 || plat == 2 {
            if let Some(code4) = extract_short_code4(&product_code) {
                out.entry((true, code4.clone()))
                    .or_insert(DiscoveredCoverTarget {
                        code4,
                        is_3ds: true,
                        title_hint: if name.trim().is_empty() {
                            product_code
                        } else {
                            name
                        },
                    });
            }
        } else if plat == 1 {
            let mut code4 = extract_short_code4(&product_code);
            if code4.is_none() && !nds_path.is_empty() {
                let rel = nds_path.trim_start_matches('/');
                code4 = resolve_confined_card_path(card_path, rel)
                    .ok()
                    .and_then(|path| read_nds_gamecode4(&path));
            }
            if let Some(c4) = code4 {
                out.entry((false, c4.clone()))
                    .or_insert(DiscoveredCoverTarget {
                        code4: c4,
                        is_3ds: false,
                        title_hint: if name.trim().is_empty() {
                            nds_path
                        } else {
                            name
                        },
                    });
            }
        }
    }
}

pub fn discover_sd_cover_targets(card_path: &Path) -> Result<Vec<DiscoveredCoverTarget>, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    let mut found: BTreeMap<(bool, String), DiscoveredCoverTarget> = BTreeMap::new();

    let aidx_path = resolve_confined_card_path(card_path, "_aura/library_index.bin")?;
    if let Ok(meta) = fs::symlink_metadata(&aidx_path)
        && !meta.file_type().is_symlink()
        && meta.is_file()
        && meta.len() <= MAX_AIDX_BYTES
        && let Ok(bytes) = fs::read(&aidx_path)
    {
        parse_aidx_v3_targets(card_path, &bytes, &mut found);
    }

    let mut dirs = vec![
        ("roms/nds".to_owned(), 0),
        ("nds".to_owned(), 0),
        ("Games".to_owned(), 0),
        ("games".to_owned(), 0),
    ];
    let mut seen = std::collections::BTreeSet::new();
    let mut remaining = 8_000usize;
    while let Some((rel, depth)) = dirs.pop() {
        let dir = resolve_confined_card_path(card_path, &rel)?;
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        if !seen.insert(dir.canonicalize().map_err(|e| e.to_string())?) {
            continue;
        }
        for ent in entries.flatten() {
            if remaining == 0 {
                return Err("Artwork scan limit reached. Try a smaller collection.".into());
            }
            remaining -= 1;
            let name = ent.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = ent.file_type() else { continue };
            if kind.is_dir() && depth < 6 {
                dirs.push((format!("{rel}/{name}"), depth + 1));
            } else if kind.is_file()
                && name.to_ascii_lowercase().ends_with(".nds")
                && let Some(code4) = read_nds_gamecode4(&ent.path())
            {
                found
                    .entry((false, code4.clone()))
                    .or_insert(DiscoveredCoverTarget {
                        code4,
                        is_3ds: false,
                        title_hint: name[..name.len() - 4].to_string(),
                    });
            }
        }
    }

    Ok(found.into_values().collect())
}

pub(crate) fn validate_artwork_sync_url(raw_url: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw_url).map_err(|e| format!("Invalid URL '{raw_url}': {e}"))?;
    if url.scheme() != "https" {
        return Err("Only HTTPS URLs are permitted for cover sync".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err("Unexpected credentials or port in cover sync URL".into());
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if host != "art.gametdb.com" && host != "raw.githubusercontent.com" {
        return Err(format!(
            "Host '{host}' is outside the artwork sync allowlist"
        ));
    }
    Ok(url)
}

pub(crate) fn build_gametdb_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("AuraLens-ArtSync/0.3")
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 2 {
                return attempt.error("Too many redirects");
            }
            if let Err(err) = validate_artwork_sync_url(attempt.url().as_str()) {
                return attempt.error(err);
            }
            attempt.follow()
        }))
        .build()
        .map_err(|e| format!("Failed building artwork sync client: {e}"))
}

pub fn gametdb_regions_for_code(code4: &str) -> &'static [&'static str] {
    match code4.as_bytes().last().map(|b| b.to_ascii_uppercase()) {
        Some(b'E') => &["US", "EN", "JA", "FR", "DE", "ES"],
        Some(b'J') => &["JA", "US", "EN"],
        Some(b'P' | b'D' | b'F' | b'I' | b'S' | b'H' | b'U' | b'V' | b'X' | b'Y' | b'Z' | b'A') => {
            &["EN", "US", "FR", "DE", "ES", "IT", "NL", "PT", "JA"]
        }
        _ => &["EN", "US", "JA"],
    }
}

pub fn cross_region_alt_codes(code4: &str) -> Vec<(String, &'static str)> {
    let bytes = code4.as_bytes();
    if bytes.len() != 4 {
        return Vec::new();
    }
    let own = bytes[3].to_ascii_uppercase();
    let prefix = std::str::from_utf8(&bytes[..3]).unwrap_or_default();
    let candidates: [(u8, &'static str); 4] =
        [(b'E', "US"), (b'P', "EN"), (b'A', "EN"), (b'J', "JA")];
    candidates
        .into_iter()
        .filter(|(ch, _)| *ch != own)
        .map(|(ch, reg)| (format!("{prefix}{}", ch as char), reg))
        .collect()
}

fn sanitize_libretro_title(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '&' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | '"' => '_',
            _ => c,
        })
        .collect()
}

fn percent_encode_url_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn is_human_title_hint(hint: &str) -> bool {
    let trimmed = hint.trim();
    !trimmed.is_empty()
        && !trimmed.starts_with("CTR-")
        && !trimmed.starts_with("KTR-")
        && !trimmed.starts_with("NTR-")
        && !trimmed.starts_with("TWL-")
}

fn has_existing_cover(card_path: &Path, target: &DiscoveredCoverTarget) -> bool {
    let code = &target.code4;
    let paths = if target.is_3ds {
        [
            format!("_aura/covers/3ds/{code}/front.t3x"),
            format!("_aura/covers/3ds/{code}/front.rgb565"),
        ]
    } else {
        [
            format!("_aura/covers/nds/{code}.bmp"),
            format!("_pico/covers/nds/{code}.bmp"),
        ]
    };
    paths
        .iter()
        .any(|rel| resolve_confined_card_path(card_path, rel).is_ok_and(|path| path.is_file()))
}

async fn fetch_url_image(
    client: &reqwest::Client,
    url: &str,
    source_tag: &str,
    code4: &str,
) -> Result<Option<RgbaImage>, String> {
    validate_artwork_sync_url(url)?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Network error querying {source_tag} for {code4}: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("{source_tag} HTTP {} for {code4}", resp.status()));
    }
    if let Some(len) = resp.content_length()
        && len as usize > MAX_GAMETDB_PNG_BYTES
    {
        return Err(format!(
            "Oversized {source_tag} cover for {code4} ({len} bytes)"
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if chunk.len() > MAX_GAMETDB_PNG_BYTES - bytes.len() {
            return Err(format!("Oversized {source_tag} cover for {code4}"));
        }
        bytes.extend_from_slice(&chunk);
    }
    if !is_png_magic(&bytes) && !is_jpeg_magic(&bytes) {
        return Ok(None);
    }
    let img = decode_image_bytes(&bytes)?;
    Ok(Some(img))
}

async fn fetch_gametdb_cover(
    client: &reqwest::Client,
    is_3ds: bool,
    code4: &str,
    title_hint: &str,
) -> Result<Option<(RgbaImage, String)>, String> {
    let sys = if is_3ds { "3ds" } else { "ds" };
    let regions = gametdb_regions_for_code(code4);
    let top2_len = regions.len().min(2);

    // 1a. Primary regions on medium JPEG covers (most widely populated GameTDB endpoint).
    for &reg in &regions[..top2_len] {
        let url = format!("https://art.gametdb.com/{sys}/coverM/{reg}/{code4}.jpg");
        if let Some(img) = fetch_url_image(client, &url, "GameTDB", code4).await? {
            return Ok(Some((img, format!("GameTDB {reg}"))));
        }
    }
    // 1b. Secondary regional fallbacks on coverM.jpg.
    for &reg in &regions[top2_len..] {
        let url = format!("https://art.gametdb.com/{sys}/coverM/{reg}/{code4}.jpg");
        if let Some(img) = fetch_url_image(client, &url, "GameTDB", code4).await? {
            return Ok(Some((img, format!("GameTDB {reg}"))));
        }
    }
    // 1c. Standard cover.jpg and PNG box/coverS endpoints for top 2 regions.
    for &reg in &regions[..top2_len] {
        let cover_jpg = format!("https://art.gametdb.com/{sys}/cover/{reg}/{code4}.jpg");
        if let Some(img) = fetch_url_image(client, &cover_jpg, "GameTDB", code4).await? {
            return Ok(Some((img, format!("GameTDB {reg}"))));
        }
        let png_kind = if is_3ds { "box" } else { "coverS" };
        let alt_png = format!("https://art.gametdb.com/{sys}/{png_kind}/{reg}/{code4}.png");
        if let Some(img) = fetch_url_image(client, &alt_png, "GameTDB", code4).await? {
            return Ok(Some((img, format!("GameTDB {reg} ({png_kind})"))));
        }
    }

    // 2. Cross-region GameTDB lookup (e.g. JESP -> JESE on US when PAL EN art is absent).
    for (alt_code, best_reg) in cross_region_alt_codes(code4) {
        for folder in ["coverM", "cover"] {
            let url = format!("https://art.gametdb.com/{sys}/{folder}/{best_reg}/{alt_code}.jpg");
            if let Some(img) = fetch_url_image(client, &url, "GameTDB", &alt_code).await? {
                return Ok(Some((img, format!("GameTDB {best_reg} (alt {alt_code})"))));
            }
        }
    }

    // 3. Libretro-thumbnails Named_Boxarts PNG fallback by title name.
    if is_human_title_hint(title_hint) {
        let repo = if is_3ds {
            "Nintendo_-_Nintendo_3DS"
        } else {
            "Nintendo_-_Nintendo_DS"
        };
        let sanitized = sanitize_libretro_title(title_hint);
        if !sanitized.is_empty() {
            for lib_reg in ["USA", "Europe", "World", "Japan"] {
                let encoded = percent_encode_url_segment(&format!("{sanitized} ({lib_reg})"));
                let url = format!(
                    "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{encoded}.png"
                );
                if let Some(img) = fetch_url_image(client, &url, "Libretro", code4).await? {
                    return Ok(Some((img, format!("Libretro ({lib_reg})"))));
                }
            }
        }
    }

    Ok(None)
}

pub async fn sync_sd_box_art(card_path: &Path) -> Result<SyncBoxArtReport, String> {
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let targets = discover_sd_cover_targets(card_path)?;
    let total_titles = targets.len();
    let client = Arc::new(build_gametdb_client()?);

    let mut report = SyncBoxArtReport {
        total_titles,
        synced: 0,
        skipped_existing: 0,
        not_found: 0,
        failed: 0,
        items: Vec::with_capacity(total_titles),
    };

    enum FetchOutcome {
        SkippedExisting,
        Found(RgbaImage, String),
        NotFound,
        Error(String),
    }

    // Release decoded images after each small batch instead of retaining the entire collection.
    for batch in targets.chunks(4) {
        let mut outcomes: Vec<Option<FetchOutcome>> = (0..batch.len()).map(|_| None).collect();
        let mut pending: Vec<(usize, DiscoveredCoverTarget)> = Vec::new();
        for (idx, target) in batch.iter().enumerate() {
            if has_existing_cover(card_path, target) {
                outcomes[idx] = Some(FetchOutcome::SkippedExisting);
            } else {
                pending.push((idx, target.clone()));
            }
        }

        const MAX_CONCURRENT_FETCHES: usize = 6;
        for chunk in pending.chunks(MAX_CONCURRENT_FETCHES) {
            let mut set = JoinSet::new();
            for (idx, target) in chunk {
                let idx = *idx;
                let t = target.clone();
                let cli = Arc::clone(&client);
                set.spawn(async move {
                    let res = fetch_gametdb_cover(&cli, t.is_3ds, &t.code4, &t.title_hint).await;
                    (idx, res)
                });
            }
            while let Some(joined) = set.join_next().await {
                match joined {
                    Ok((idx, Ok(Some((img, detail))))) => {
                        outcomes[idx] = Some(FetchOutcome::Found(img, detail));
                    }
                    Ok((idx, Ok(None))) => {
                        outcomes[idx] = Some(FetchOutcome::NotFound);
                    }
                    Ok((idx, Err(err))) => {
                        outcomes[idx] = Some(FetchOutcome::Error(err));
                    }
                    Err(join_err) => {
                        return Err(format!("Box art worker task panicked: {join_err}"));
                    }
                }
            }
        }

        for (idx, target) in batch.iter().cloned().enumerate() {
            let platform_str = if target.is_3ds { "3ds" } else { "ds" }.to_string();
            match outcomes[idx].take().unwrap_or(FetchOutcome::NotFound) {
                FetchOutcome::SkippedExisting => {
                    report.skipped_existing += 1;
                    report.items.push(SyncBoxArtItem {
                        code4: target.code4,
                        platform: platform_str,
                        title_hint: target.title_hint,
                        status: SyncBoxArtStatus::SkippedExisting,
                        detail: Some("Already present on SD".into()),
                    });
                }
                FetchOutcome::Found(front_img, detail) => {
                    let filter: Vec<String> = if target.is_3ds {
                        vec!["ctr_front".into(), "ctr_manifest".into()]
                    } else {
                        vec!["pico_nds_bmp".into(), "aura_nds_mirror".into()]
                    };
                    let write_res = compile_dual_target_art_images(
                        card_path,
                        target.code4.clone(),
                        front_img,
                        None,
                        None,
                        Some(&filter),
                    );
                    match write_res {
                        Ok(art_rep) if art_rep.overall_status == "ok" => {
                            report.synced += 1;
                            report.items.push(SyncBoxArtItem {
                                code4: target.code4,
                                platform: platform_str,
                                title_hint: target.title_hint,
                                status: SyncBoxArtStatus::Synced,
                                detail: Some(detail),
                            });
                        }
                        Ok(art_rep) => {
                            report.failed += 1;
                            report.items.push(SyncBoxArtItem {
                                code4: target.code4,
                                platform: platform_str,
                                title_hint: target.title_hint,
                                status: SyncBoxArtStatus::Failed,
                                detail: Some(format!(
                                    "Partial/failed write ({})",
                                    art_rep.overall_status
                                )),
                            });
                        }
                        Err(err) => {
                            report.failed += 1;
                            report.items.push(SyncBoxArtItem {
                                code4: target.code4,
                                platform: platform_str,
                                title_hint: target.title_hint,
                                status: SyncBoxArtStatus::Failed,
                                detail: Some(err),
                            });
                        }
                    }
                }
                FetchOutcome::NotFound => {
                    report.not_found += 1;
                    report.items.push(SyncBoxArtItem {
                        code4: target.code4,
                        platform: platform_str,
                        title_hint: target.title_hint,
                        status: SyncBoxArtStatus::NotFound,
                        detail: Some(
                            "Not found on GameTDB (exact + alt regions) or Libretro".into(),
                        ),
                    });
                }
                FetchOutcome::Error(err) => {
                    report.failed += 1;
                    report.items.push(SyncBoxArtItem {
                        code4: target.code4,
                        platform: platform_str,
                        title_hint: target.title_hint,
                        status: SyncBoxArtStatus::Failed,
                        detail: Some(err),
                    });
                }
            }
        }
    }
    Ok(report)
}

pub async fn compile_dual_target_art(
    card_path: &Path,
    req: &ArtCompileRequest,
) -> Result<ArtCompileReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    validate_target_filter(req.target_filter.as_ref())?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let code = sanitize_game_code(&req.game_code)?;
    let front_img = load_image_from_source(&req.front_source).await?;
    let spine_img = match req.spine_source.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(src) => Some(load_image_from_source(src).await?),
        None => None,
    };
    let back_img = match req.back_source.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(src) => Some(load_image_from_source(src).await?),
        None => None,
    };
    compile_dual_target_art_images(
        card_path,
        code,
        front_img,
        spine_img,
        back_img,
        req.target_filter.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atomic_fs::{bak_path_for, part_path_for, recover_atomic_file};
    use tempfile::TempDir;

    fn make_test_rgba(r: u8, b: u8) -> RgbaImage {
        let mut rgba = vec![0u8; 64 * 64 * 4];
        for y in 0..64 {
            for x in 0..64 {
                let i = (y * 64 + x) * 4;
                rgba[i] = r;
                rgba[i + 1] = ((x * 4) % 256) as u8;
                rgba[i + 2] = b;
                rgba[i + 3] = 255;
            }
        }
        RgbaImage {
            width: 64,
            height: 64,
            rgba,
        }
    }

    #[test]
    fn compiles_synthetic_png_to_ds_bmp_and_3ds_t3x_or_manifest() {
        let tmp = TempDir::new().unwrap();
        let src_png = tmp.path().join("cover.png");
        let back_png = tmp.path().join("back.png");
        let img = make_test_rgba(255, 180);
        write_png_rgba(&src_png, &img).unwrap();
        write_png_rgba(&back_png, &img).unwrap();

        let card = tmp.path().join("sd");
        fs::create_dir_all(&card).unwrap();

        let rep = compile_dual_target_art_local(
            &card,
            &ArtCompileRequest {
                game_code: "CTR-P-AENE".into(),
                front_source: src_png.display().to_string(),
                spine_source: None,
                back_source: Some(back_png.display().to_string()),
                target_filter: None,
            },
        )
        .unwrap();

        assert_eq!(rep.game_code, "AENE");
        assert_eq!(rep.overall_status, "ok");
        assert!(rep.has_back && !rep.has_spine);

        // Verify DS 128x96 8-bit BMP matches Aura Lite BmpHeader::Validate invariants exactly
        let bmp = fs::read(card.join(&rep.ds_bmp_rel_path)).unwrap();
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[14..18].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 128);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 96);
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 8);
        assert_eq!(u32::from_le_bytes(bmp[30..34].try_into().unwrap()), 0);
        assert_eq!(bmp.len(), 0x436 + 128 * 96);

        // Reopened mirror BMP matches primary DS BMP byte-for-byte and has no leftover temp files
        let mirror_bmp_path = card.join("_aura/covers/nds/AENE.bmp");
        assert_eq!(fs::read(&mirror_bmp_path).unwrap(), bmp);
        assert!(!part_path_for(&card.join(&rep.ds_bmp_rel_path)).exists());
        assert!(!bak_path_for(&card.join(&rep.ds_bmp_rel_path)).exists());
        assert!(!part_path_for(&mirror_bmp_path).exists());
        assert!(!bak_path_for(&mirror_bmp_path).exists());

        // Verify 3DS target exists (.t3x if tex3ds installed on Mac, else .rgb565 fallback) + manifest
        assert!(
            card.join("_aura/covers/3ds/AENE/art_manifest.json")
                .is_file()
        );
        if Path::new("/opt/devkitpro/tools/bin/tex3ds").is_file() {
            assert!(rep.ctr_t3x_compiled);
            assert!(card.join("_aura/covers/3ds/AENE/front.t3x").is_file());
            assert!(card.join("_aura/covers/3ds/AENE/back.t3x").is_file());
        }
    }

    #[test]
    fn corrupt_bmp_beside_valid_bak_restores_on_recovery_and_preserves_bak_on_write_failure() {
        let tmp = TempDir::new().unwrap();
        let bmp_path = tmp.path().join("_pico/covers/nds/AENE.bmp");
        fs::create_dir_all(bmp_path.parent().unwrap()).unwrap();

        let valid_v1 = encode_ds_indexed_bmp_128x96(&make_test_rgba(200, 50));
        let valid_v2 = encode_ds_indexed_bmp_128x96(&make_test_rgba(20, 220));
        assert!(validate_ds_bmp(&valid_v1));
        assert_ne!(valid_v1, valid_v2);

        // Truncated/corrupt dst beside valid .bak
        fs::write(&bmp_path, b"BM\x00\x00truncated").unwrap();
        fs::write(bak_path_for(&bmp_path), &valid_v1).unwrap();

        // Force write failure by blocking .part with a directory; valid .bak must be preserved
        fs::create_dir_all(part_path_for(&bmp_path)).unwrap();
        let err = write_validated_atomic(&bmp_path, &valid_v2, validate_ds_bmp).unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(fs::read(bak_path_for(&bmp_path)).unwrap(), valid_v1);
        fs::remove_dir_all(part_path_for(&bmp_path)).unwrap();

        // Recovery must select valid .bak over corrupt dst instead of deleting .bak
        recover_atomic_file(&bmp_path, validate_ds_bmp).unwrap();
        assert_eq!(fs::read(&bmp_path).unwrap(), valid_v1);
        assert!(!bak_path_for(&bmp_path).exists());

        // Subsequent validated atomic write replaces dst, verifies exact bytes, and cleans .bak
        write_validated_atomic(&bmp_path, &valid_v2, validate_ds_bmp).unwrap();
        assert_eq!(fs::read(&bmp_path).unwrap(), valid_v2);
        assert!(!part_path_for(&bmp_path).exists());
        assert!(!bak_path_for(&bmp_path).exists());
    }

    #[test]
    fn artwork_mirror_write_failure_reports_partial_preserves_bak_and_allows_selective_retry() {
        let tmp = TempDir::new().unwrap();
        let src_png = tmp.path().join("cover.png");
        let img = make_test_rgba(120, 240);
        write_png_rgba(&src_png, &img).unwrap();

        let card = tmp.path().join("sd");
        let mirror_path = card.join("_aura/covers/nds/AENE.bmp");
        fs::create_dir_all(mirror_path.parent().unwrap()).unwrap();

        let prior_valid_bmp = encode_ds_indexed_bmp_128x96(&make_test_rgba(40, 90));
        fs::write(&mirror_path, b"BM_CORRUPT").unwrap();
        fs::write(bak_path_for(&mirror_path), &prior_valid_bmp).unwrap();
        // Block mirror .part creation so mirror write fails
        fs::create_dir_all(part_path_for(&mirror_path)).unwrap();

        let rep = compile_dual_target_art_local(
            &card,
            &ArtCompileRequest {
                game_code: "AENE".into(),
                front_source: src_png.display().to_string(),
                spine_source: None,
                back_source: None,
                target_filter: None,
            },
        )
        .unwrap();
        assert_eq!(rep.overall_status, "partial");
        let mirror_res = rep
            .targets
            .iter()
            .find(|t| t.target_id == "aura_nds_mirror")
            .unwrap();
        assert_eq!(mirror_res.status, ArtTargetStatus::Failed);
        assert!(mirror_res.error.is_some());
        assert_eq!(
            rep.targets
                .iter()
                .find(|t| t.target_id == "pico_nds_bmp")
                .unwrap()
                .status,
            ArtTargetStatus::Ok
        );
        assert_eq!(
            fs::read(bak_path_for(&mirror_path)).unwrap(),
            prior_valid_bmp
        );

        // If ONLY the blocked target is enabled, all enabled targets fail -> Err
        let err = compile_dual_target_art_local(
            &card,
            &ArtCompileRequest {
                game_code: "AENE".into(),
                front_source: src_png.display().to_string(),
                spine_source: None,
                back_source: None,
                target_filter: Some(vec!["aura_nds_mirror".into()]),
            },
        )
        .unwrap_err();
        assert!(err.contains("aura_nds_mirror"));

        // Unblock mirror and retry ONLY aura_nds_mirror -> succeeds cleanly
        fs::remove_dir_all(part_path_for(&mirror_path)).unwrap();
        let retry_rep = compile_dual_target_art_local(
            &card,
            &ArtCompileRequest {
                game_code: "AENE".into(),
                front_source: src_png.display().to_string(),
                spine_source: None,
                back_source: None,
                target_filter: Some(vec!["aura_nds_mirror".into()]),
            },
        )
        .unwrap();
        assert_eq!(retry_rep.overall_status, "ok");
        assert_eq!(
            retry_rep
                .targets
                .iter()
                .find(|t| t.target_id == "aura_nds_mirror")
                .unwrap()
                .status,
            ArtTargetStatus::Ok
        );
        assert_eq!(
            retry_rep
                .targets
                .iter()
                .find(|t| t.target_id == "pico_nds_bmp")
                .unwrap()
                .status,
            ArtTargetStatus::Skipped
        );
        assert_eq!(
            fs::read(&mirror_path).unwrap(),
            fs::read(card.join("_pico/covers/nds/AENE.bmp")).unwrap()
        );
    }

    #[test]
    fn discovers_aidx_v3_and_nds_header_cover_targets() {
        let tmp = TempDir::new().unwrap();
        let card = tmp.path();
        fs::create_dir_all(card.join("_aura")).unwrap();
        fs::create_dir_all(card.join("roms/nds")).unwrap();

        // Build synthetic AIDX v3 index with 1 3DS title (CTR-P-BZLE) and 1 placeholder DS entry (NTR-NDS)
        let mut aidx = Vec::new();
        aidx.extend_from_slice(b"AIDX");
        aidx.extend_from_slice(&3u32.to_le_bytes());
        aidx.extend_from_slice(&0x12345678u32.to_le_bytes());
        aidx.extend_from_slice(&2u32.to_le_bytes());

        let push_str = |buf: &mut Vec<u8>, s: &str| {
            buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        };

        // Entry 0: 3DS (platform = 0)
        aidx.extend_from_slice(&0x0004000000055D00u64.to_le_bytes());
        aidx.push(1);
        aidx.push(0); // Ctr3ds
        aidx.push(0);
        aidx.push(0);
        aidx.extend_from_slice(&1024u64.to_le_bytes());
        aidx.extend_from_slice(&[100, 150, 200]);
        push_str(&mut aidx, "Zelda OOT");
        push_str(&mut aidx, "Nintendo");
        push_str(&mut aidx, "");
        push_str(&mut aidx, "CTR-P-BZLE");
        push_str(&mut aidx, "");
        aidx.extend_from_slice(&0u32.to_le_bytes());
        aidx.extend_from_slice(&0u32.to_le_bytes());

        // Entry 1: DS placeholder NTR-NDS pointing to /roms/nds/mario.nds
        aidx.extend_from_slice(&0u64.to_le_bytes());
        aidx.push(1);
        aidx.push(1); // NdsSd
        aidx.push(0);
        aidx.push(0);
        aidx.extend_from_slice(&2048u64.to_le_bytes());
        aidx.extend_from_slice(&[200, 80, 90]);
        push_str(&mut aidx, "New Super Mario Bros");
        push_str(&mut aidx, "Nintendo");
        push_str(&mut aidx, "/roms/nds/mario.nds");
        push_str(&mut aidx, "NTR-NDS");
        push_str(&mut aidx, "");
        aidx.extend_from_slice(&0u32.to_le_bytes());
        aidx.extend_from_slice(&0u32.to_le_bytes());

        fs::write(card.join("_aura/library_index.bin"), &aidx).unwrap();

        let mut nds_hdr = vec![0u8; 0x200];
        nds_hdr[0x0C..0x10].copy_from_slice(b"A2DE");
        fs::write(card.join("roms/nds/mario.nds"), &nds_hdr).unwrap();

        fs::create_dir_all(card.join("Games/Action")).unwrap();
        nds_hdr[0x0C..0x10].copy_from_slice(b"NEW1");
        fs::write(card.join("Games/Action/example.nds"), &nds_hdr).unwrap();
        let targets = discover_sd_cover_targets(card).unwrap();
        assert_eq!(targets.len(), 3);
        assert!(
            targets
                .iter()
                .any(|t| t.is_3ds && t.code4 == "BZLE" && t.title_hint == "Zelda OOT")
        );
        assert!(targets.iter().any(|t| !t.is_3ds && t.code4 == "A2DE"));
    }

    #[test]
    fn handles_packed_grayscale_indexed_and_16_bit_png_covers() {
        use png::{BitDepth, ColorType};
        let decode = |color, depth, raw: &[u8]| {
            let mut png = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut png, 2, 1);
                encoder.set_color(color);
                encoder.set_depth(depth);
                if color == ColorType::Indexed {
                    encoder.set_palette(vec![255, 0, 0, 0, 255, 0]);
                    encoder.set_trns(vec![255, 64]);
                }
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(raw)
                    .unwrap();
            }
            decode_png_bytes(&png).unwrap().rgba
        };
        assert_eq!(
            decode(ColorType::Grayscale, BitDepth::One, &[0x40]),
            [0, 0, 0, 255, 255, 255, 255, 255]
        );
        assert_eq!(
            decode(ColorType::Indexed, BitDepth::One, &[0x40]),
            [255, 0, 0, 255, 0, 255, 0, 64]
        );
        assert_eq!(
            decode(ColorType::Grayscale, BitDepth::Sixteen, &[23, 0, 42, 0]),
            [23, 23, 23, 255, 42, 42, 42, 255]
        );
    }

    #[test]
    fn rejects_invalid_custom_cover_inputs() {
        assert_eq!(sanitize_game_code("KTR-P-CODE").unwrap(), "CODE");
        assert!(sanitize_game_code("../CODE").is_err());
        assert!(sanitize_game_code("ABC").is_err());
        assert!(check_dimensions(65535, 65535).is_err());
        assert!(validate_artwork_sync_url("https://example.com/image.jpg").is_err());
        assert!(validate_artwork_sync_url("http://art.gametdb.com/image.jpg").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_redirected_artwork_directory_before_writing() {
        let card = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), card.path().join("_aura")).unwrap();
        let img = make_test_rgba(255, 180);
        assert!(
            compile_dual_target_art_images(card.path(), "ABCD".into(), img, None, None, None)
                .is_err()
        );
        assert!(!card.path().join("_pico").exists());
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
    }

    #[test]
    fn gametdb_region_order_and_cross_region_fallbacks() {
        assert_eq!(gametdb_regions_for_code("JESP")[0], "EN");
        assert_eq!(gametdb_regions_for_code("JESP")[1], "US");
        assert_eq!(gametdb_regions_for_code("JKSE")[0], "US");
        assert_eq!(gametdb_regions_for_code("ABCJ")[0], "JA");

        let alts_p = cross_region_alt_codes("JESP");
        assert_eq!(
            alts_p,
            vec![
                ("JESE".to_string(), "US"),
                ("JESA".to_string(), "EN"),
                ("JESJ".to_string(), "JA"),
            ]
        );
        let alts_e = cross_region_alt_codes("JKSE");
        assert_eq!(
            alts_e,
            vec![
                ("JKSP".to_string(), "EN"),
                ("JKSA".to_string(), "EN"),
                ("JKSJ".to_string(), "JA"),
            ]
        );
    }

    #[test]
    fn decodes_synthetic_jpeg_and_dispatches_image_magic() {
        let tmp = TempDir::new().unwrap();
        let png_path = tmp.path().join("sample.png");
        let img = make_test_rgba(210, 120);
        write_png_rgba(&png_path, &img).unwrap();
        let png_bytes = fs::read(&png_path).unwrap();
        assert!(is_png_magic(&png_bytes));
        let decoded_png = decode_image_bytes(&png_bytes).unwrap();
        assert_eq!(decoded_png.width, 64);
        assert_eq!(decoded_png.height, 64);

        let bmp_bytes = encode_ds_indexed_bmp_128x96(&img);
        assert!(!is_png_magic(&bmp_bytes) && !is_jpeg_magic(&bmp_bytes));
        assert!(decode_image_bytes(&bmp_bytes).is_err());

        let bad_jpeg = [0xFFu8, 0xD8, 0xFF, 0xD9];
        assert!(is_jpeg_magic(&bad_jpeg));
        assert!(decode_image_bytes(&bad_jpeg).is_err());

        assert_eq!(
            sanitize_libretro_title("Zelda: A Link / Between?"),
            "Zelda_ A Link _ Between_"
        );
        assert_eq!(
            percent_encode_url_segment("A Link (USA)"),
            "A%20Link%20%28USA%29"
        );
    }
}
