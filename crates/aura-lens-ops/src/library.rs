//! Read-only presentation data. Only files found by the card scan can enter the library.
//! The Aura index is an optional cache, never an authority for paths or installed titles.
use crate::{artwork::extract_short_code4, executor::resolve_confined_card_path};
use aura_lens_core::{CardInventory, inspect::known_title_name};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Serialize)]
pub struct LibraryInventory {
    #[serde(flatten)]
    base: CardInventory,
    media: BTreeMap<String, Metadata>,
    previews_limited: bool,
}
#[derive(Default, Serialize)]
struct Metadata {
    save_key: Option<String>,
    name: String,
    publisher: String,
    code: String,
    icon: Option<String>,
    cover: Option<String>,
    size_bytes: u64,
    executable: Option<String>,
}

#[derive(Default)]
pub(crate) struct Row<'a> {
    pub(crate) id: u64,
    size: u64,
    pub platform: u8,
    pub name: String,
    publisher: String,
    pub nds_path: String,
    pub code: String,
    app: String,
    icon: &'a [u8],
    banner: &'a [u8],
}
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = input.split_at_checked(n)?;
    *input = b;
    Some(a)
}
fn word(input: &mut &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(take(input, 4)?.try_into().ok()?) as usize)
}
fn blob<'a>(input: &mut &'a [u8], max: usize) -> Option<&'a [u8]> {
    let n = word(input)?;
    if n > max {
        return None;
    }
    take(input, n)
}
fn string(input: &mut &[u8]) -> Option<String> {
    Some(
        String::from_utf8_lossy(blob(input, 512)?)
            .trim_matches('\0')
            .trim()
            .into(),
    )
}
fn row<'a>(input: &mut &'a [u8]) -> Option<Row<'a>> {
    let header = take(input, 23)?;
    Some(Row {
        id: u64::from_le_bytes(header[..8].try_into().ok()?),
        platform: header[9],
        size: u64::from_le_bytes(header[12..20].try_into().ok()?),
        name: string(input)?,
        publisher: string(input)?,
        nds_path: string(input)?,
        code: string(input)?,
        app: string(input)?,
        icon: blob(input, 16384)?,
        banner: blob(input, 0x23c0)?,
    })
}
pub(crate) fn index_rows(mut input: &[u8]) -> Vec<Row<'_>> {
    if input.get(..8) != Some(b"AIDX\x03\0\0\0") || input.len() < 16 {
        return vec![];
    }
    input = &input[12..];
    let count = word(&mut input).unwrap_or_default();
    if count > 4096 {
        return vec![];
    }
    (0..count).map_while(|_| row(&mut input)).collect()
}

fn open(root: &Path, rel: &str) -> Option<File> {
    let path = resolve_confined_card_path(root, rel).ok()?;
    if !path.is_file() {
        return None;
    }
    File::open(path).ok()
}
pub(crate) fn read(root: &Path, rel: &str, max: u64) -> Option<Vec<u8>> {
    let file = open(root, rel)?;
    if file.metadata().ok()?.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}
fn at(file: &mut File, offset: usize, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset as u64)).ok()?;
    let mut buf = vec![0; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}
fn png_url(side: usize, pixels: &[u8]) -> Option<String> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, side as u32, side as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_compression(png::Compression::Fast);
    enc.write_header().ok()?.write_image_data(pixels).ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(out)))
}
fn rgb565(bytes: &[u8], side: usize, tiled: bool) -> Option<String> {
    if bytes.len() != side * side * 2 {
        return None;
    }
    const SPREAD: [usize; 8] = [0, 1, 4, 5, 16, 17, 20, 21];
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let i = 2 * if tiled {
                ((y / 8) * (side / 8) + x / 8) * 64 + SPREAD[x % 8] + 2 * SPREAD[y % 8]
            } else {
                y * side + x
            };
            let c = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
            rgba.extend(
                [
                    (c >> 11) * 255 / 31,
                    ((c >> 5) & 63) * 255 / 63,
                    (c & 31) * 255 / 31,
                    255,
                ]
                .map(|v| v as u8),
            );
        }
    }
    png_url(side, &rgba)
}
fn byte(input: &mut &[u8]) -> Option<usize> {
    Some(take(input, 1)?[0] as usize)
}
const COVER_BYTES: usize = 128 * 128 * 2;
// Aura front.t3x uses a single 128px tiled RGB565 texture. Never allocate
// using sizes from the file or accept references outside the decoded prefix.
fn texture(data: &[u8]) -> Option<Vec<u8>> {
    if data.get(..17)? != [1, 0, 0x24, 3, 0, 128, 0, 128, 0, 0, 0, 0, 4, 0, 4, 0, 0] {
        return None;
    }
    let mut src = &data[17..];
    let header = word(&mut src)?;
    if header >> 8 != COVER_BYTES {
        return None;
    }
    let mut out = Vec::with_capacity(COVER_BYTES);
    match header & 255 {
        0 => return Some(take(&mut src, COVER_BYTES)?.to_vec()),
        0x11 => {
            while out.len() < COVER_BYTES {
                let flags = byte(&mut src)?;
                for shift in (0..8).rev() {
                    if out.len() == COVER_BYTES {
                        break;
                    }
                    if flags & (1 << shift) == 0 {
                        out.push(byte(&mut src)? as u8);
                        continue;
                    }
                    let a = byte(&mut src)?;
                    let (len, last) = match a >> 4 {
                        0 => {
                            let b = byte(&mut src)?;
                            (((a & 15) << 4 | b >> 4) + 17, b)
                        }
                        1 => {
                            let b = byte(&mut src)?;
                            let c = byte(&mut src)?;
                            (((a & 15) << 12 | b << 4 | c >> 4) + 273, c)
                        }
                        n => (n + 1, a),
                    };
                    let dist = ((last & 15) << 8 | byte(&mut src)?) + 1;
                    if dist > out.len() || len > COVER_BYTES - out.len() {
                        return None;
                    }
                    for _ in 0..len {
                        out.push(out[out.len() - dist]);
                    }
                }
            }
        }
        0x28 => {
            let tree_size = (usize::from(*src.first()?) + 1) * 2;
            let tree = take(&mut src, tree_size)?;
            let mut node = 1;
            while out.len() < COVER_BYTES {
                let bits = word(&mut src)?;
                for shift in (0..32).rev() {
                    let bit = (bits >> shift) & 1;
                    let desc = usize::from(*tree.get(node)?);
                    node = (node & !1) + ((desc & 63) + 1) * 2 + bit;
                    if desc & (128 >> bit) != 0 {
                        out.push(*tree.get(node)?);
                        node = 1;
                        if out.len() == COVER_BYTES {
                            break;
                        }
                    }
                }
            }
        }
        _ => return None,
    }
    Some(out)
}
// Homebrew may reuse a retail code. A known application ID takes precedence.
pub(crate) fn retail_code(id: u64, code: &str) -> bool {
    known_title_name(&format!("{:08x}", id as u32)).is_none()
        && !code.starts_with("CTR-HB-")
        && !matches!(
            code,
            "CTR-P-CFBI" | "CTR-P-ANEM" | "CTR-P-L33T" | "HWC-P-COIN"
        )
}

fn cover(root: &Path, code: &str, ds: bool) -> Option<String> {
    let short = extract_short_code4(code)?;
    if ds {
        for dir in ["_aura", "_pico"] {
            if let Some(b) = read(root, &format!("{dir}/covers/nds/{short}.bmp"), 65536)
                && b.starts_with(b"BM")
                && b.get(18..26) == Some(&[128, 0, 0, 0, 96, 0, 0, 0])
            {
                return Some(format!("data:image/bmp;base64,{}", STANDARD.encode(b)));
            }
        }
        return None;
    }
    let base = format!("_aura/covers/3ds/{short}/front");
    if let Some(raw) = read(root, &format!("{base}.t3x"), 65536).and_then(|b| texture(&b)) {
        return rgb565(&raw, 128, true);
    }
    rgb565(&read(root, &format!("{base}.rgb565"), 32768)?, 128, false)
}
fn utf16(raw: &[u8]) -> String {
    String::from_utf16_lossy(
        &raw.chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .take_while(|n| *n != 0)
            .collect::<Vec<_>>(),
    )
    .trim()
    .into()
}
fn app_info(root: &Path, rel: &str, meta: &mut Metadata, previews: bool) -> Option<()> {
    let path = Path::new(rel);
    let exe = if rel.to_ascii_lowercase().ends_with(".3dsx") {
        rel.to_owned()
    } else {
        format!("{rel}/{}.3dsx", path.file_name()?.to_str()?)
    };
    let mut file = open(root, &exe)?;
    meta.executable = Some(exe.clone());
    let icon_file = Path::new(&exe).with_extension("smdh");
    let smdh = read(root, icon_file.to_str()?, 0x4000).or_else(|| {
        let h = at(&mut file, 0, 44)?;
        if &h[..4] != b"3DSX" || u16::from_le_bytes([h[4], h[5]]) < 44 {
            return None;
        }
        let mut fields = &h[32..];
        let offset = word(&mut fields)?;
        if word(&mut fields)? < 0x36c0 {
            return None;
        }
        at(&mut file, offset, 0x36c0)
    })?;
    if !smdh.starts_with(b"SMDH") || smdh.len() < 0x36c0 {
        return None;
    }
    for lang in [1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] {
        let start = 8 + lang * 512;
        let name = utf16(&smdh[start..start + 128]);
        if !name.is_empty() {
            meta.name = name;
            meta.publisher = utf16(&smdh[start + 384..start + 512]);
            break;
        }
    }
    if previews {
        meta.icon = rgb565(&smdh[0x24c0..0x36c0], 48, true).or(meta.icon.take());
    }
    Some(())
}
fn ds_info(
    root: &Path,
    rel: &str,
    cached: &[u8],
    meta: &mut Metadata,
    previews: bool,
) -> Option<()> {
    let mut file = open(root, rel)?;
    let h = at(&mut file, 0, 0x6c)?;
    if h[12..16].iter().all(u8::is_ascii_alphanumeric) {
        meta.code = String::from_utf8_lossy(&h[12..16]).into()
    }
    if previews {
        meta.cover = cover(root, &meta.code, true);
    }
    let offset = word(&mut &h[0x68..])?;
    let raw;
    let banner = if cached.len() >= 0x840 {
        cached
    } else {
        if offset < 0x200 {
            return None;
        }
        raw = at(&mut file, offset, 0x840)?;
        &raw
    };
    // Some releases leave the English slot blank. The base banner has
    // six 128-character UTF-16 slots, Japanese first and English second.
    let title = [1, 0, 2, 3, 4, 5]
        .into_iter()
        .map(|language| {
            let at = 0x240 + language * 0x100;
            utf16(&banner[at..at + 0x100])
        })
        .find(|name| !name.is_empty())
        .unwrap_or_default();
    let mut lines = title
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>();
    if lines.len() > 1 {
        if meta.publisher.is_empty() {
            meta.publisher = lines.pop()?.into()
        } else if lines.last()?.eq_ignore_ascii_case(meta.publisher.trim()) {
            lines.pop();
        }
    }
    if !lines.is_empty() {
        meta.name = lines.join(" ")
    }
    if !previews {
        return Some(());
    }
    let mut pixels = Vec::with_capacity(4096);
    for y in 0..32 {
        for x in 0..32 {
            let pos = (y / 8 * 4 + x / 8) * 64 + y % 8 * 8 + x % 8;
            let idx = usize::from((banner[32 + pos / 2] >> (4 * (pos % 2))) & 15);
            let i = 0x220 + idx * 2;
            let c = u16::from_le_bytes([banner[i], banner[i + 1]]);
            pixels.extend(
                [
                    (c & 31) * 255 / 31,
                    ((c >> 5) & 31) * 255 / 31,
                    ((c >> 10) & 31) * 255 / 31,
                    if idx == 0 { 0 } else { 255 },
                ]
                .map(|v| v as u8),
            );
        }
    }
    if pixels.chunks_exact(4).any(|p| p[3] != 0) {
        meta.icon = png_url(32, &pixels)
    }
    Some(())
}

pub fn enrich(root: &Path, base: CardInventory) -> LibraryInventory {
    enrich_with_budget(root, base, 12 * 1024 * 1024)
}
fn enrich_with_budget(root: &Path, base: CardInventory, mut left: usize) -> LibraryInventory {
    let index = read(root, "_aura/library_index.bin", 16 * 1024 * 1024).unwrap_or_default();
    let mut rows = BTreeMap::new();
    for row in index_rows(&index) {
        let key = match row.platform {
            0 | 2 if row.id >> 32 == 0x40000 => format!("{:08x}", row.id as u32),
            1 => row.nds_path.trim_start_matches('/').to_lowercase(),
            4 => row.app.trim_start_matches('/').to_lowercase(),
            _ => continue,
        };
        rows.insert(key, row);
    }
    let mut media = BTreeMap::new();
    let installed = base
        .installed_paths
        .iter()
        .map(|(low, path)| (path, low.clone(), "installed"));
    let apps = base
        .homebrew
        .iter()
        .filter(|a| matches!(a.kind.as_str(), "3ds_app" | "ds_homebrew"))
        .map(|a| {
            let mut key = a.rel_path.to_lowercase();
            if a.kind == "3ds_app" && !key.ends_with(".3dsx") {
                key = format!("{key}/{}.3dsx", key.rsplit('/').next().unwrap_or_default())
            }
            (&a.rel_path, key, a.kind.as_str())
        });
    let games = base
        .games
        .iter()
        .filter(|g| g.platform == "NDS")
        .map(|g| (&g.rel_path, g.rel_path.to_lowercase(), "nds"));
    let mut previews_limited = false;
    for (path, key, kind) in installed.chain(apps).chain(games) {
        let row = rows.remove(&key).unwrap_or_default();
        let retail = retail_code(row.id, &row.code);
        let mut meta = Metadata {
            name: row.name,
            publisher: row.publisher,
            code: row.code,
            size_bytes: row.size,
            ..Default::default()
        };
        if meta.publisher == "Nintendo 3DS" {
            meta.publisher.clear()
        }
        if kind == "installed"
            && let Some(name) = known_title_name(&key)
        {
            meta.name = name.into()
        }
        let previews = left > 0;
        if previews {
            meta.icon = rgb565(row.icon, 48, true);
        }
        match kind {
            "installed" => {
                if previews && retail && known_title_name(&key).is_none() {
                    meta.cover = cover(root, &meta.code, false)
                }
            }
            "3ds_app" => {
                app_info(root, path, &mut meta, previews);
            }
            _ => {
                ds_info(root, path, row.banner, &mut meta, previews);
            }
        }
        let bytes =
            meta.cover.as_ref().map_or(0, String::len) + meta.icon.as_ref().map_or(0, String::len);
        if !previews || bytes > left {
            previews_limited = true;
            meta.cover = None;
            meta.icon = None;
            left = 0;
        } else {
            left -= bytes;
        }
        if kind == "nds"
            && meta.code.len() == 4
            && meta.code.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            meta.save_key = Some(format!(
                "{}_{:08x}.sav",
                meta.code.to_uppercase(),
                aura_lens_core::profiles::fnv32_path(path)
            ));
        }
        media.insert(path.clone(), meta);
    }
    // HOME Menu and Homebrew Launcher can contain the same utility.
    // Reuse its native icon only when we can match the known app name.
    let app_icons: BTreeMap<_, _> = base
        .homebrew
        .iter()
        .filter(|a| a.kind == "3ds_app")
        .filter_map(|a| {
            let icon = media.get(&a.rel_path)?.icon.clone()?;
            Some((a.name.to_lowercase(), icon))
        })
        .collect();
    for (low, path) in &base.installed_paths {
        if let Some(name) = known_title_name(low)
            && let Some(data) = media.get_mut(path)
            && data.icon.is_none()
        {
            if let Some(icon) = app_icons
                .get(&name.to_lowercase())
                .filter(|icon| icon.len() <= left)
            {
                left -= icon.len();
                data.icon = Some(icon.clone());
            }
        }
    }
    LibraryInventory {
        base,
        media,
        previews_limited,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skips_colliding_codes_and_classifies_bridge() {
        assert!(!retail_code(0x000400000bafe000, "CTR-P-ANEM"));
        assert!(!retail_code(0x0004000000193000, "CTR-P-CFBI"));
        assert!(retail_code(0x0004000000112200, "CTR-P-TEST"));
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("_aura")).unwrap();
        std::fs::write(dir.path().join("_aura/AURA_TWL_BRIDGE.nds"), [0; 512]).unwrap();
        let inv = aura_lens_core::browse_card(dir.path()).unwrap();
        assert!(inv.games.is_empty());
        assert_eq!(inv.homebrew[0].kind, "ds_homebrew");
    }
    #[test]
    fn decodes_tiled_texture_streams() {
        let header = [1, 0, 0x24, 3, 0, 128, 0, 128, 0, 0, 0, 0, 4, 0, 4, 0, 0];
        let mut huff = header.to_vec();
        huff.extend([0x28, 0, 128, 0, 1, 0xc0, 23, 42]);
        huff.extend([0x55; COVER_BYTES / 8]);
        assert_eq!(texture(&huff).unwrap(), [23, 42].repeat(COVER_BYTES / 2));
        let mut lz = header.to_vec();
        lz.extend([0x11, 0, 128, 0, 0x40, 42, 0x17, 0xee, 0xe0, 0]);
        assert_eq!(texture(&lz).unwrap(), vec![42; COVER_BYTES]);
    }
    #[test]
    fn rejects_bad_art_and_index() {
        for n in 0..32 {
            assert!(texture(&vec![0; n]).is_none());
            assert!(index_rows(&vec![0; n]).is_empty());
        }
        let mut buf = vec![
            1, 0, 0x24, 3, 0, 128, 0, 128, 0, 0, 0, 0, 4, 0, 4, 0, 0, 17, 0, 128, 0, 128, 0x20, 0,
        ];
        assert!(texture(&buf).is_none());
        buf[17] = 0x28;
        assert!(texture(&buf).is_none());
    }
    #[test]
    fn ds_banner_uses_the_first_available_title_without_repeating_the_publisher() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Sample.nds"), [0; 0x200]).unwrap();
        let mut banner = [0; 0x840];
        for (i, unit) in "サンプル\nStudio".encode_utf16().enumerate() {
            banner[0x240 + i * 2..0x242 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
        let mut meta = Metadata {
            publisher: "Studio".into(),
            ..Default::default()
        };
        ds_info(dir.path(), "Sample.nds", &banner, &mut meta, false).unwrap();
        assert_eq!(meta.name, "サンプル");
        assert_eq!(meta.publisher, "Studio");
    }
    #[test]
    fn banner_title_and_icon() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = vec![0; 0x1040];
        bytes[12..16].copy_from_slice(b"ABCD");
        bytes[0x69] = 8;
        bytes[0x820] = 1;
        bytes[0xb40..0xb46].copy_from_slice(b"D\0S\0!\0");
        std::fs::write(dir.path().join("Sample.nds"), bytes).unwrap();
        let mut meta = Metadata::default();
        ds_info(dir.path(), "Sample.nds", &[], &mut meta, true).unwrap();
        assert_eq!(meta.code, "ABCD");
        assert_eq!(meta.name, "DS!");
        assert!(meta.icon.is_some());
        let root = dir.path();
        std::fs::create_dir_all(root.join("roms/nds")).unwrap();
        std::fs::rename(root.join("Sample.nds"), root.join("roms/nds/Sample.nds")).unwrap();
        std::fs::create_dir_all(root.join("3ds/Test")).unwrap();
        std::fs::write(root.join("3ds/Test/Test.3dsx"), b"3DSX").unwrap();
        let data = enrich_with_budget(root, aura_lens_core::browse_card(root).unwrap(), 0);
        let game = &data.media["roms/nds/Sample.nds"];
        assert!(data.previews_limited && game.icon.is_none());
        assert_eq!(game.name, "DS!");
        assert_eq!(game.code, "ABCD");
        assert!(game.save_key.is_some());
        assert!(
            data.media
                .values()
                .any(|m| m.executable.as_deref() == Some("3ds/Test/Test.3dsx"))
        );
    }
    #[test]
    #[ignore = "requires a read-only test volume"]
    fn check_volume() {
        let path = std::env::var("LENS_TEST_VOLUME").unwrap();
        let root = Path::new(&path);
        let inv = enrich(root, aura_lens_core::browse_card(root).unwrap());
        println!(
            "{} installed, {} games, {} covers, {} icons, {} executables",
            inv.base.installed_paths.len(),
            inv.base.games.len(),
            inv.media.values().filter(|v| v.cover.is_some()).count(),
            inv.media.values().filter(|v| v.icon.is_some()).count(),
            inv.media
                .values()
                .filter(|v| v.executable.is_some())
                .count()
        );
    }
}
