use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosalinaScreenshotPair {
    pub stem: String,
    #[serde(default)]
    pub preview: Option<String>,
    pub top_rel_path: Option<String>,
    pub bot_rel_path: Option<String>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenshotGalleryReport {
    pub card_path: String,
    pub pairs: Vec<RosalinaScreenshotPair>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenshotPullReport {
    pub dest_dir: String,
    pub exported_pairs: usize,
    pub failures: Vec<String>,
    pub png_files_written: usize,
}

struct RgbaBuf {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn decode_bmp(path: &Path) -> Result<RgbaBuf, String> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 8 * 1024 * 1024) {
        return Err("Expected a regular BMP under 8 MiB.".into());
    }
    let bytes =
        fs::read(path).map_err(|e| format!("Failed reading BMP {}: {e}", path.display()))?;
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return Err(format!("Not a valid BMP file: {}", path.display()));
    }
    let data_off = u32::from_le_bytes(bytes[10..14].try_into().unwrap_or([0; 4])) as usize;
    let w = i32::from_le_bytes(bytes[18..22].try_into().unwrap_or([0; 4]));
    let h_signed = i32::from_le_bytes(bytes[22..26].try_into().unwrap_or([0; 4]));
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap_or([0; 2]));
    let comp = u32::from_le_bytes(bytes[30..34].try_into().unwrap_or([0; 4]));
    if w <= 0 || h_signed == 0 || comp != 0 || (bpp != 24 && bpp != 32) {
        return Err(format!("Unsupported BMP format in {}", path.display()));
    }
    let width = w as u32;
    let height = h_signed.unsigned_abs();
    if width > 2048 || height > 2048 {
        return Err("Screenshot exceeds 2048 pixels per side.".into());
    }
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
                return Err(format!("Truncated BMP pixels in {}", path.display()));
            }
            let out_i = (y * (width as usize) + x) * 4;
            rgba[out_i] = bytes[p + 2];
            rgba[out_i + 1] = bytes[p + 1];
            rgba[out_i + 2] = bytes[p];
            rgba[out_i + 3] = if bpp == 32 { bytes[p + 3] } else { 255 };
        }
    }
    Ok(RgbaBuf {
        width,
        height,
        rgba,
    })
}

fn write_png(path: &Path, img: &RgbaBuf) -> Result<(), String> {
    let f =
        File::create_new(path).map_err(|e| format!("Failed creating {}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(f, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|e| format!("PNG header error: {e}"))?;
    writer
        .write_image_data(&img.rgba)
        .map_err(|e| format!("PNG write error: {e}"))
}

pub fn list_rosalina_screenshots(card_path: &Path) -> Result<ScreenshotGalleryReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    let dir = crate::executor::resolve_confined_card_path(card_path, "luma/screenshots")?;
    if !dir.is_dir() {
        return Ok(ScreenshotGalleryReport {
            card_path: card_path.display().to_string(),
            pairs: Vec::new(),
        });
    }

    #[derive(Default)]
    struct Entry {
        top: Option<(String, u64)>,
        bot: Option<(String, u64)>,
    }
    let mut grouped: BTreeMap<String, Entry> = BTreeMap::new();
    let entries =
        fs::read_dir(&dir).map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;

    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("._") {
            continue;
        }
        let Ok(meta) = ent.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with("_top.bmp") {
            let stem = name[..name.len() - 8].to_string();
            grouped.entry(stem).or_default().top =
                Some((format!("luma/screenshots/{name}"), meta.len()));
        } else if lower.ends_with("_bot.bmp") {
            let stem = name[..name.len() - 8].to_string();
            grouped.entry(stem).or_default().bot =
                Some((format!("luma/screenshots/{name}"), meta.len()));
        }
    }

    let mut pairs: Vec<RosalinaScreenshotPair> = grouped
        .into_iter()
        .map(|(stem, e)| {
            let total_bytes =
                e.top.as_ref().map(|x| x.1).unwrap_or(0) + e.bot.as_ref().map(|x| x.1).unwrap_or(0);
            RosalinaScreenshotPair {
                stem,
                preview: None,
                top_rel_path: e.top.map(|x| x.0),
                bot_rel_path: e.bot.map(|x| x.0),
                total_bytes,
            }
        })
        .collect();
    pairs.sort_by(|a, b| b.stem.cmp(&a.stem));

    // A small gallery of recent captures. Never send camera photos or arbitrary paths.
    for pair in pairs.iter_mut().take(12) {
        let Some(rel) = pair
            .top_rel_path
            .as_deref()
            .or(pair.bot_rel_path.as_deref())
        else {
            continue;
        };
        if let Some(b) = crate::library::read(card_path, rel, 512 * 1024)
            && b.len() >= 54
            && b.starts_with(b"BM")
            && matches!(u32::from_le_bytes(b[18..22].try_into().unwrap()), 1..=512)
            && matches!(
                i32::from_le_bytes(b[22..26].try_into().unwrap()).unsigned_abs(),
                1..=512
            )
        {
            pair.preview = Some(format!("data:image/bmp;base64,{}", STANDARD.encode(b)));
        }
    }

    Ok(ScreenshotGalleryReport {
        card_path: card_path.display().to_string(),
        pairs,
    })
}

pub fn pull_screenshots_to_mac(
    card_path: &Path,
    dest_dir: &Path,
) -> Result<ScreenshotPullReport, String> {
    let canon_card = fs::canonicalize(card_path).unwrap_or_else(|_| card_path.to_path_buf());
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating {}: {e}", dest_dir.display()))?;
    let canon_dest = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.to_path_buf());
    if canon_dest.starts_with(&canon_card) {
        return Err("Refusing to pull Rosalina screenshots onto the source SD card".into());
    }

    let gallery = list_rosalina_screenshots(card_path)?;
    let mut exported_pairs = 0usize;
    let mut png_files_written = 0usize;

    let mut failures = Vec::new();
    for pair in &gallery.pairs {
        let result = (|| -> Result<(), String> {
            let top_img = pair
                .top_rel_path
                .as_ref()
                .map(|r| decode_bmp(&crate::executor::resolve_confined_card_path(card_path, r)?))
                .transpose()?;
            let bot_img = pair
                .bot_rel_path
                .as_ref()
                .map(|r| decode_bmp(&crate::executor::resolve_confined_card_path(card_path, r)?))
                .transpose()?;

            if let Some(ref t) = top_img {
                write_png(&dest_dir.join(format!("{}_top.png", pair.stem)), t)?;
                png_files_written += 1;
            }
            if let Some(ref b) = bot_img {
                write_png(&dest_dir.join(format!("{}_bot.png", pair.stem)), b)?;
                png_files_written += 1;
            }

            if let (Some(t), Some(b)) = (&top_img, &bot_img) {
                let cw = t.width.max(b.width);
                let ch = t.height + b.height + 8;
                let mut dual = vec![0u8; (cw as usize) * (ch as usize) * 4];
                for px in dual.chunks_exact_mut(4) {
                    px[0] = 18;
                    px[1] = 14;
                    px[2] = 28;
                    px[3] = 255;
                }
                let blit = |canvas: &mut [u8], img: &RgbaBuf, ox: u32, oy: u32| {
                    for y in 0..img.height {
                        for x in 0..img.width {
                            let s = ((y * img.width + x) as usize) * 4;
                            let d = (((oy + y) * cw + (ox + x)) as usize) * 4;
                            canvas[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
                        }
                    }
                };
                blit(&mut dual, t, (cw - t.width) / 2, 0);
                blit(&mut dual, b, (cw - b.width) / 2, t.height + 8);
                write_png(
                    &dest_dir.join(format!("{}_dual.png", pair.stem)),
                    &RgbaBuf {
                        width: cw,
                        height: ch,
                        rgba: dual,
                    },
                )?;
                png_files_written += 1;
            }

            if top_img.is_some() || bot_img.is_some() {
                exported_pairs += 1;
            }
            Ok(())
        })();
        if let Err(error) = result {
            failures.push(format!("{} — {error}", pair.stem));
        }
    }

    Ok(ScreenshotPullReport {
        failures,
        dest_dir: dest_dir.display().to_string(),
        exported_pairs,
        png_files_written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_tiny_bmp(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
        let stride = (((w * 24) + 31) / 32) * 4;
        let mut out = vec![0u8; 54 + (stride * h) as usize];
        out[0..2].copy_from_slice(b"BM");
        let total_len = out.len() as u32;
        out[2..6].copy_from_slice(&total_len.to_le_bytes());
        out[10..14].copy_from_slice(&54u32.to_le_bytes());
        out[14..18].copy_from_slice(&40u32.to_le_bytes());
        out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
        out[22..26].copy_from_slice(&(h as i32).to_le_bytes());
        out[26..28].copy_from_slice(&1u16.to_le_bytes());
        out[28..30].copy_from_slice(&24u16.to_le_bytes());
        for y in 0..h {
            for x in 0..w {
                let p = 54 + (y * stride + x * 3) as usize;
                out[p] = rgb[2];
                out[p + 1] = rgb[1];
                out[p + 2] = rgb[0];
            }
        }
        fs::write(path, out).unwrap();
    }

    #[test]
    fn scans_and_pulls_rosalina_top_bottom_pairs_as_dual_pngs() {
        let card = TempDir::new().unwrap();
        let ss_dir = card.path().join("luma/screenshots");
        fs::create_dir_all(&ss_dir).unwrap();
        write_tiny_bmp(&ss_dir.join("bot_0001_top.bmp"), 40, 24, [255, 140, 184]);
        write_tiny_bmp(&ss_dir.join("bot_0001_bot.bmp"), 32, 24, [108, 184, 255]);

        let gallery = list_rosalina_screenshots(card.path()).unwrap();
        assert_eq!(gallery.pairs.len(), 1);
        assert_eq!(gallery.pairs[0].stem, "bot_0001");

        let dest = TempDir::new().unwrap();
        fs::write(ss_dir.join("bad_0002_top.bmp"), b"BROKEN").unwrap();
        let pulled = pull_screenshots_to_mac(card.path(), dest.path()).unwrap();
        assert_eq!(pulled.failures.len(), 1);
        assert!(pulled.failures[0].contains("bad_0002"));
        assert_eq!(pulled.exported_pairs, 1);
        assert_eq!(pulled.png_files_written, 3);
        assert!(dest.path().join("bot_0001_top.png").is_file());
        assert!(dest.path().join("bot_0001_bot.png").is_file());
        assert!(dest.path().join("bot_0001_dual.png").is_file());
    }
}
