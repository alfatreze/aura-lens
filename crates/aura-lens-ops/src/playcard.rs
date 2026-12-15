use aura_lens_core::{browse_card, list_save_backups, sha256_hex};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayCardExportReport {
    pub output_png_path: String,
    pub width: u32,
    pub height: u32,
    pub theme_id: String,
    pub games_featured: usize,
    pub sha256_hex: String,
}

fn theme_palette(theme_id: &str) -> ([u8; 3], [u8; 3], [u8; 3], [u8; 3]) {
    match theme_id {
        "sakura-light" | "matcha-cream" | "porcelain-mono" | "sunset-peach" => (
            [250, 242, 247],
            [236, 218, 229],
            [224, 72, 132],
            [38, 20, 34],
        ),
        "midnight-ocean" => ([14, 22, 42], [10, 14, 30], [92, 176, 255], [244, 248, 255]),
        "cyber-berry" => ([26, 14, 38], [16, 10, 24], [238, 102, 214], [250, 242, 254]),
        "forest-moss" => ([16, 28, 24], [10, 18, 16], [110, 227, 174], [240, 252, 246]),
        "lavender-mist" => ([24, 18, 40], [16, 12, 28], [184, 146, 255], [248, 244, 255]),
        _ => ([24, 18, 38], [16, 11, 28], [255, 141, 184], [250, 242, 252]),
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0; 7],
    }
}

fn blend_px(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, col: [u8; 4]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = ((y as u32 * w + x as u32) as usize) * 4;
    let a = col[3] as f32 / 255.0;
    let inv = 1.0 - a;
    canvas[idx] = (canvas[idx] as f32 * inv + col[0] as f32 * a).round() as u8;
    canvas[idx + 1] = (canvas[idx + 1] as f32 * inv + col[1] as f32 * a).round() as u8;
    canvas[idx + 2] = (canvas[idx + 2] as f32 * inv + col[2] as f32 * a).round() as u8;
    canvas[idx + 3] = 255;
}

fn fill_rect(canvas: &mut [u8], cw: u32, ch: u32, x: i32, y: i32, w: i32, h: i32, col: [u8; 4]) {
    for yy in y..(y + h) {
        for xx in x..(x + w) {
            blend_px(canvas, cw, ch, xx, yy, col);
        }
    }
}

fn draw_text(
    canvas: &mut [u8],
    cw: u32,
    ch: u32,
    mut x: i32,
    y: i32,
    scale: i32,
    text: &str,
    col: [u8; 4],
) {
    for ch_val in text.chars().take(48) {
        let rows = glyph_5x7(ch_val);
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row >> (4 - rx)) & 1 != 0 {
                    fill_rect(
                        canvas,
                        cw,
                        ch,
                        x + rx * scale,
                        y + (ry as i32) * scale,
                        scale,
                        scale,
                        col,
                    );
                }
            }
        }
        x += 6 * scale;
    }
}

pub fn export_library_play_card_png(
    card_path: &Path,
    output_png_path: &Path,
) -> Result<PlayCardExportReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    let canon_card = fs::canonicalize(card_path).unwrap_or_else(|_| card_path.to_path_buf());
    if let Some(parent) = output_png_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating output folder {}: {e}", parent.display()))?;
        let canon_out = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        if canon_out.starts_with(&canon_card) {
            return Err("Refusing to write Play Card PNG inside the source SD card".into());
        }
    }

    let inv = browse_card(card_path).map_err(|e| e.message)?;
    let saves = list_save_backups(card_path);

    let mut theme_id = "sakura".to_string();
    if let Ok(settings_raw) = fs::read_to_string(card_path.join("_aura/settings.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&settings_raw) {
            if let Some(tid) = v["themeId"].as_str().or_else(|| v["theme"].as_str()) {
                if !tid.is_empty() {
                    theme_id = tid.to_string();
                }
            }
        }
    }

    let (mut playing_cnt, mut beaten_cnt) = (0usize, 0usize);
    if let Ok(backlog_raw) = fs::read_to_string(card_path.join("_aura/backlog.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&backlog_raw) {
            if let Some(arr) = v["entries"].as_array() {
                for item in arr {
                    match item["ribbon"].as_str().unwrap_or("") {
                        "playing" => playing_cnt += 1,
                        "beaten" | "completed_100" => beaten_cnt += 1,
                        _ => {}
                    }
                }
            }
        }
    }

    const W: u32 = 1200;
    const H: u32 = 630;
    let (bg_top, bg_bot, acc, ink) = theme_palette(&theme_id);
    let mut canvas = vec![255u8; (W as usize) * (H as usize) * 4];

    // Gradient backdrop + subtle glowing Aura orb
    for y in 0..H {
        let t = y as f32 / (H - 1) as f32;
        let r = (bg_top[0] as f32 * (1.0 - t) + bg_bot[0] as f32 * t).round() as u8;
        let g = (bg_top[1] as f32 * (1.0 - t) + bg_bot[1] as f32 * t).round() as u8;
        let b = (bg_top[2] as f32 * (1.0 - t) + bg_bot[2] as f32 * t).round() as u8;
        for x in 0..W {
            let idx = ((y * W + x) as usize) * 4;
            canvas[idx] = r;
            canvas[idx + 1] = g;
            canvas[idx + 2] = b;
            canvas[idx + 3] = 255;
        }
    }

    // Accent strip & glass panels
    fill_rect(&mut canvas, W, H, 48, 42, 1104, 546, [255, 255, 255, 18]);
    fill_rect(&mut canvas, W, H, 48, 42, 12, 546, [acc[0], acc[1], acc[2], 235]);

    draw_text(
        &mut canvas,
        W,
        H,
        88,
        74,
        4,
        "AURA LIBRARY & PLAY CARD",
        [ink[0], ink[1], ink[2], 255],
    );
    let sub = format!("THEME: {}  ·  GAMES: {}  ·  SAVES: {}", theme_id, inv.games.len(), saves.total_snapshots);
    draw_text(&mut canvas, W, H, 88, 122, 2, &sub, [acc[0], acc[1], acc[2], 255]);

    // 4 crisp stat cards
    let stats = [
        ("GAMES", inv.games.len() + inv.installed_3ds_title_count as usize),
        ("PLAYING", playing_cnt),
        ("BEATEN", beaten_cnt),
        ("SAVES", saves.total_snapshots),
    ];
    for (i, (label, val)) in stats.iter().enumerate() {
        let bx = 88 + (i as i32) * 260;
        fill_rect(&mut canvas, W, H, bx, 174, 240, 88, [255, 255, 255, 24]);
        draw_text(&mut canvas, W, H, bx + 18, 190, 2, label, [acc[0], acc[1], acc[2], 255]);
        draw_text(
            &mut canvas,
            W,
            H,
            bx + 18,
            220,
            4,
            &val.to_string(),
            [ink[0], ink[1], ink[2], 255],
        );
    }

    // Cover mosaic tiles on left + featured titles list on right
    let tile_cols: [[u8; 3]; 6] = [
        [255, 141, 184],
        [108, 184, 255],
        [110, 227, 174],
        [255, 197, 107],
        [184, 146, 255],
        [255, 158, 138],
    ];
    let featured = inv.games.len().min(6);
    for idx in 0..featured {
        let col = (idx % 3) as i32;
        let row = (idx / 3) as i32;
        let tx = 88 + col * 140;
        let ty = 292 + row * 136;
        let tc = tile_cols[idx % tile_cols.len()];
        fill_rect(&mut canvas, W, H, tx, ty, 122, 118, [tc[0], tc[1], tc[2], 210]);
        fill_rect(&mut canvas, W, H, tx + 8, ty + 8, 106, 102, [20, 16, 30, 110]);
        let g = &inv.games[idx];
        draw_text(&mut canvas, W, H, tx + 16, ty + 48, 2, &g.platform, [255, 255, 255, 255]);
    }

    draw_text(
        &mut canvas,
        W,
        H,
        540,
        292,
        2,
        "FEATURED ON THIS CARD",
        [acc[0], acc[1], acc[2], 255],
    );
    for (idx, g) in inv.games.iter().take(6).enumerate() {
        let ry = 326 + (idx as i32) * 38;
        fill_rect(&mut canvas, W, H, 540, ry, 560, 30, [255, 255, 255, 16]);
        draw_text(
            &mut canvas,
            W,
            H,
            552,
            ry + 8,
            2,
            &g.name,
            [ink[0], ink[1], ink[2], 255],
        );
    }

    let f = File::create(output_png_path)
        .map_err(|e| format!("Failed creating {}: {e}", output_png_path.display()))?;
    let mut enc = png::Encoder::new(f, W, H);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|e| format!("PNG header error: {e}"))?;
    writer
        .write_image_data(&canvas)
        .map_err(|e| format!("PNG write error: {e}"))?;

    let bytes = fs::read(output_png_path)
        .map_err(|e| format!("Failed reading output PNG: {e}"))?;
    Ok(PlayCardExportReport {
        output_png_path: output_png_path.display().to_string(),
        width: W,
        height: H,
        theme_id,
        games_featured: featured,
        sha256_hex: sha256_hex(&bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn exports_1200x630_library_play_card_png() {
        let card = TempDir::new().unwrap();
        fs::create_dir_all(card.path().join("roms/nds")).unwrap();
        fs::create_dir_all(card.path().join("_aura")).unwrap();
        fs::write(card.path().join("roms/nds/Chrono Trigger.nds"), b"NDS").unwrap();
        fs::write(
            card.path().join("_aura/settings.json"),
            r#"{"themeId":"midnight-ocean"}"#,
        )
        .unwrap();
        fs::write(
            card.path().join("_aura/backlog.json"),
            r#"{"version":1,"entries":[{"id":"/roms/nds/Chrono Trigger.nds","ribbon":"playing"}]}"#,
        )
        .unwrap();

        let out_dir = TempDir::new().unwrap();
        let out_png = out_dir.path().join("aura-play-card.png");
        let rep = export_library_play_card_png(card.path(), &out_png).unwrap();
        assert_eq!(rep.width, 1200);
        assert_eq!(rep.height, 630);
        assert_eq!(rep.theme_id, "midnight-ocean");
        let raw = fs::read(&out_png).unwrap();
        assert_eq!(&raw[0..8], b"\x89PNG\r\n\x1a\n");

        // Refuses writing inside source SD card
        assert!(export_library_play_card_png(card.path(), &card.path().join("bad.png")).is_err());
    }
}
