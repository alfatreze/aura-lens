//! Pure-Rust binary ROM header inspection (`D-027` Layer-2 content identity helper).
//!
//! Extracts internal game codes, titles, maker codes, platform classifications, and
//! full-ROM checksum verification directly from ROM bytes without relying solely on filenames.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct RomHeaderInfo {
    pub platform_id: Option<String>,
    pub internal_id: Option<String>,
    pub internal_title: Option<String>,
    pub maker_code: Option<String>,
    pub region_hint: Option<String>,
    pub format_note: Option<String>,
}

const GB_NINTENDO_LOGO: [u8; 48] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
    0x00, 0x08, 0x11, 0x1F, 0x88, 0x89, 0x00, 0x0E, 0xDC, 0xCC, 0x6E, 0xE6, 0xDD, 0xDD, 0xD9, 0x99,
    0xBB, 0xBB, 0x67, 0x63, 0x6E, 0x0E, 0xEC, 0xCC, 0xDD, 0xDC, 0x99, 0x9F, 0xBB, 0xB9, 0x33, 0x3E,
];

fn clean_ascii(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    for &b in bytes {
        if b == 0 {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            out.push(b as char);
        }
    }
    let trimmed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn is_ascii_code(bytes: &[u8]) -> bool {
    bytes.len() == 4
        && bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn extract_snes_ext_code(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 4 {
        return None;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b' ')
    {
        return None;
    }
    let trimmed = std::str::from_utf8(bytes).ok()?.trim_end_matches(' ');
    if (2..=4).contains(&trimmed.len())
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn clean_code(bytes: &[u8]) -> Option<String> {
    if bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
    {
        let s = String::from_utf8_lossy(bytes).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn region_from_code_suffix(c: Option<u8>) -> Option<String> {
    match c {
        Some(b'E') => Some("USA".into()),
        Some(b'J') => Some("Japan".into()),
        Some(b'P') | Some(b'O') | Some(b'V') | Some(b'X') | Some(b'Y') => Some("Europe".into()),
        Some(b'D') => Some("Germany".into()),
        Some(b'F') => Some("France".into()),
        Some(b'I') => Some("Italy".into()),
        Some(b'S') => Some("Spain".into()),
        Some(b'K') => Some("Korea".into()),
        _ => None,
    }
}

fn parse_gb(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 0x0150 {
        return None;
    }
    if bytes[0x0104..0x0134] != GB_NINTENDO_LOGO {
        return None;
    }
    let cgb_flag = bytes[0x0143];
    let is_gbc = cgb_flag == 0x80 || cgb_flag == 0xC0;
    let cgb_code = if is_gbc && is_ascii_code(&bytes[0x013F..0x0143]) {
        Some(String::from_utf8_lossy(&bytes[0x013F..0x0143]).into_owned())
    } else {
        None
    };
    let title_end = if cgb_code.is_some() {
        0x013F
    } else if is_gbc {
        0x0143
    } else {
        0x0144
    };
    let internal_title = clean_ascii(&bytes[0x0134..title_end]);
    let cksum = u16::from_be_bytes([bytes[0x014E], bytes[0x014F]]);
    let plat = if is_gbc { "gbc" } else { "gb" };
    let internal_id = if let Some(code) = cgb_code {
        format!("CGB-{code}")
    } else {
        let prefix = if is_gbc { "DMG-CGB" } else { "DMG" };
        format!("{prefix}-{cksum:04X}")
    };
    let old_licensee = bytes[0x014B];
    let maker_code = if old_licensee == 0x33 {
        clean_code(&bytes[0x0144..0x0146])
            .or_else(|| Some(format!("{:02X}{:02X}", bytes[0x0144], bytes[0x0145])))
    } else {
        Some(format!("{old_licensee:02X}"))
    };
    Some(RomHeaderInfo {
        platform_id: Some(plat.into()),
        internal_id: Some(internal_id),
        internal_title,
        maker_code,
        region_hint: match bytes[0x014A] {
            0x00 => Some("Japan".into()),
            0x01 => Some("World".into()),
            _ => None,
        },
        format_note: Some(
            if is_gbc {
                "Game Boy Color ROM"
            } else {
                "Game Boy ROM"
            }
            .into(),
        ),
    })
}

fn parse_gba(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 0x00C0 {
        return None;
    }
    // Check fixed byte at 0x00B2 (0x96) and portion of Nintendo logo
    if bytes[0x00B2] != 0x96
        || bytes[0x0004..0x0010]
            != [
                0x24, 0xFF, 0xAE, 0x51, 0x69, 0x9A, 0xA2, 0x21, 0x3D, 0x84, 0x82, 0x0A,
            ]
    {
        return None;
    }
    let code_bytes = &bytes[0x00AC..0x00B0];
    let code = if is_ascii_code(code_bytes) {
        Some(String::from_utf8_lossy(code_bytes).into_owned())
    } else {
        clean_code(code_bytes)
    };
    let region_hint = code
        .as_deref()
        .and_then(|c| region_from_code_suffix(c.as_bytes().get(3).copied()));
    Some(RomHeaderInfo {
        platform_id: Some("gba".into()),
        internal_id: code.map(|c| format!("AGB-{c}")),
        internal_title: clean_ascii(&bytes[0x00A0..0x00AC]),
        maker_code: clean_code(&bytes[0x00B0..0x00B2]),
        region_hint,
        format_note: Some("Game Boy Advance ROM".into()),
    })
}

fn parse_nds(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 0x0160 {
        return None;
    }
    // ARM9 entry & device code sanity + 4-char ASCII game code at 0x000C..0x0010
    let code_bytes = &bytes[0x000C..0x0010];
    if !is_ascii_code(code_bytes) {
        return None;
    }
    // Check header CRC16 at 0x015E is non-zero and unitcode is valid (0x00, 0x02, 0x03)
    if !matches!(bytes[0x0012], 0x00 | 0x02 | 0x03) || (bytes[0x015E] == 0 && bytes[0x015F] == 0) {
        return None;
    }
    let code = String::from_utf8_lossy(code_bytes).into_owned();
    let region_hint = region_from_code_suffix(code.as_bytes().get(3).copied());
    Some(RomHeaderInfo {
        platform_id: Some("nds".into()),
        internal_id: Some(code),
        internal_title: clean_ascii(&bytes[0x0000..0x000C]),
        maker_code: clean_code(&bytes[0x0010..0x0012]),
        region_hint,
        format_note: Some("Nintendo DS ROM".into()),
    })
}

fn snes_region(code: u8) -> Option<String> {
    match code {
        0 => Some("Japan".into()),
        1 => Some("USA".into()),
        2 => Some("Europe".into()),
        _ => None,
    }
}

fn snes_body(bytes: &[u8]) -> &[u8] {
    if bytes.len() > 512 && bytes.len() % 1024 == 512 {
        &bytes[512..]
    } else {
        bytes
    }
}

fn find_snes_header(body: &[u8]) -> Option<(usize, &'static str)> {
    let mut best: Option<(i32, usize, &'static str)> = None;
    for (offset, label) in [
        (0x7FC0usize, "LoROM"),
        (0xFFC0usize, "HiROM"),
        (0x40FFC0usize, "ExHiROM"),
    ] {
        if body.len() < offset + 0x20 {
            continue;
        }
        let h = &body[offset..offset + 0x20];
        let comp = u16::from_le_bytes([h[0x1C], h[0x1D]]);
        let cksum = u16::from_le_bytes([h[0x1E], h[0x1F]]);
        if (comp ^ cksum) != 0xFFFF || (cksum == 0 && comp == 0xFFFF) {
            continue;
        }
        let mut score = 40i32;
        let map_mode = h[0x15] & 0x0F;
        if (offset == 0x7FC0 && matches!(map_mode, 0x00 | 0x02 | 0x03))
            || (offset == 0xFFC0 && matches!(map_mode, 0x01 | 0x05))
            || (offset == 0x40FFC0 && map_mode == 0x05)
        {
            score += 20;
        }
        let printable = h[0x00..0x15]
            .iter()
            .filter(|b| (0x20..=0x7E).contains(*b))
            .count();
        if printable >= 16 {
            score += 15;
        } else if printable >= 6 {
            score += 5;
        }
        if matches!(h[0x17], 0x07..=0x0E) {
            score += 10;
        }
        if h[0x19] <= 0x0D {
            score += 5;
        }
        if best.is_none_or(|(bs, _, _)| score > bs) {
            best = Some((score, offset, label));
        }
    }
    best.map(|(_, offset, label)| (offset, label))
}

fn parse_snes(bytes: &[u8]) -> Option<RomHeaderInfo> {
    let body = snes_body(bytes);
    let (offset, label) = find_snes_header(body)?;
    let h = &body[offset..offset + 0x20];
    let cksum = u16::from_le_bytes([h[0x1E], h[0x1F]]);

    let (ext_code, ext_maker) = if h[0x1A] == 0x33 && offset >= 0x10 {
        let ex = &body[offset - 0x10..offset];
        let code = extract_snes_ext_code(&ex[2..6]);
        let maker = if ex[0..2].iter().all(|b| b.is_ascii_alphanumeric()) {
            Some(String::from_utf8_lossy(&ex[0..2]).into_owned())
        } else {
            Some(format!("{:02X}{:02X}", ex[0], ex[1]))
        };
        (code, maker)
    } else {
        (None, Some(format!("{:02X}", h[0x1A])))
    };

    let internal_id = ext_code
        .map(|code| format!("SNS-{code}"))
        .unwrap_or_else(|| format!("SNS-{cksum:04X}"));
    Some(RomHeaderInfo {
        platform_id: Some("snes".into()),
        internal_id: Some(internal_id),
        internal_title: clean_ascii(&h[0x00..0x15]),
        maker_code: ext_maker,
        region_hint: snes_region(h[0x19]),
        format_note: Some(format!("Super Nintendo {label}")),
    })
}

fn parse_nes(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 16 || &bytes[0..4] != b"NES\x1a" {
        return None;
    }
    let prg = bytes[4];
    let chr = bytes[5];
    let mapper = ((bytes[7] & 0xF0) | (bytes[6] >> 4)) as u16;
    Some(RomHeaderInfo {
        platform_id: Some("nes".into()),
        internal_id: Some(format!("INES-M{mapper}-P{prg}C{chr}")),
        internal_title: None,
        maker_code: None,
        region_hint: None,
        format_note: Some(format!("iNES ROM (Mapper {mapper})")),
    })
}

fn parse_fds(bytes: &[u8]) -> Option<RomHeaderInfo> {
    let body = if bytes.len() >= 16 && &bytes[0..4] == b"FDS\x1a" {
        &bytes[16..]
    } else {
        bytes
    };
    if body.len() < 0x18 || body[0] != 0x01 || &body[1..15] != b"*NINTENDO-HVC*" {
        return None;
    }
    let maker = Some(format!("{:02X}", body[0x0F]));
    let game_id = clean_code(&body[0x10..0x13]);
    Some(RomHeaderInfo {
        platform_id: Some("fds".into()),
        internal_id: game_id.map(|id| format!("FDS-{id}")),
        internal_title: None,
        maker_code: maker,
        region_hint: Some("Japan".into()),
        format_note: Some("Famicom Disk System Image".into()),
    })
}

fn parse_n64(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 0x40 {
        return None;
    }
    let magic = &bytes[0..4];
    let (format_note, norm): (&str, Vec<u8>) = if magic == [0x80, 0x37, 0x12, 0x40] {
        ("N64 Big-Endian (.z64)", bytes[..0x40].to_vec())
    } else if magic == [0x37, 0x80, 0x40, 0x12] {
        let mut out = vec![0u8; 0x40];
        for i in (0..0x40).step_by(2) {
            out[i] = bytes[i + 1];
            out[i + 1] = bytes[i];
        }
        ("N64 Byte-Swapped (.v64)", out)
    } else if magic == [0x40, 0x12, 0x37, 0x80] {
        let mut out = vec![0u8; 0x40];
        for i in (0..0x40).step_by(4) {
            out[i] = bytes[i + 3];
            out[i + 1] = bytes[i + 2];
            out[i + 2] = bytes[i + 1];
            out[i + 3] = bytes[i];
        }
        ("N64 Little-Endian (.n64)", out)
    } else {
        return None;
    };
    let code = clean_code(&norm[0x3B..0x3F]);
    let region_hint = code
        .as_deref()
        .and_then(|c| region_from_code_suffix(c.as_bytes().get(3).copied()));
    Some(RomHeaderInfo {
        platform_id: Some("n64".into()),
        internal_id: code.map(|c| format!("NUS-{c}")),
        internal_title: clean_ascii(&norm[0x20..0x34]),
        maker_code: None,
        region_hint,
        format_note: Some(format_note.into()),
    })
}

fn is_smd_interleaved(bytes: &[u8]) -> bool {
    bytes.len() >= 512 + 16384 && bytes.len() % 16384 == 512 && bytes[8] == 0xAA && bytes[9] == 0xBB
}

fn deinterleave_smd_block(block: &[u8], out: &mut Vec<u8>) {
    let half = 8192usize;
    for i in 0..half {
        out.push(block[half + i]);
        out.push(block[i]);
    }
}

fn parse_genesis(bytes: &[u8]) -> Option<RomHeaderInfo> {
    let mut smd_head = Vec::new();
    let hdr_bytes: &[u8] = if is_smd_interleaved(bytes) {
        smd_head.reserve(16384);
        deinterleave_smd_block(&bytes[512..512 + 16384], &mut smd_head);
        &smd_head
    } else {
        bytes
    };

    if hdr_bytes.len() < 0x0200 {
        return None;
    }
    let console = clean_ascii(&hdr_bytes[0x0100..0x0110])?;
    if !console.to_ascii_uppercase().contains("SEGA") {
        return None;
    }
    let is_32x = console.to_ascii_uppercase().contains("32X");
    let overseas = clean_ascii(&hdr_bytes[0x0150..0x0180]);
    let domestic = clean_ascii(&hdr_bytes[0x0120..0x0150]);
    let serial = clean_ascii(&hdr_bytes[0x0180..0x018E]);
    let reg_raw = clean_ascii(&hdr_bytes[0x01F0..0x01F3]);
    let region_hint = reg_raw.as_deref().and_then(|r| {
        if r.contains('U') && r.contains('E') {
            Some("USA, Europe".into())
        } else if r.contains('U') {
            Some("USA".into())
        } else if r.contains('E') {
            Some("Europe".into())
        } else if r.contains('J') {
            Some("Japan".into())
        } else {
            None
        }
    });
    Some(RomHeaderInfo {
        platform_id: Some(if is_32x { "32x" } else { "genesis" }.into()),
        internal_id: serial,
        internal_title: overseas.or(domestic),
        maker_code: Some("SEGA".into()),
        region_hint,
        format_note: Some(console),
    })
}

fn parse_sms_gg(bytes: &[u8], hint: Option<&str>) -> Option<RomHeaderInfo> {
    for &base in &[0x7FF0usize, 0x3FF0usize, 0x1FF0usize] {
        if bytes.len() < base + 16 {
            continue;
        }
        if &bytes[base..base + 8] == b"TMR SEGA" {
            let reg_byte = bytes[base + 15] >> 4;
            let is_gg = hint == Some("gg") || matches!(reg_byte, 5..=7);
            let serial_num = format!(
                "{:02X}{:02X}{:X}",
                bytes[base + 14],
                bytes[base + 13],
                bytes[base + 12] >> 4
            );
            let region_hint = match reg_byte {
                3 | 5 => Some("Japan".into()),
                4 | 6 | 7 => Some("USA, Europe".into()),
                _ => None,
            };
            return Some(RomHeaderInfo {
                platform_id: Some(if is_gg { "gg" } else { "sms" }.into()),
                internal_id: Some(format!("SEGA-{serial_num}")),
                internal_title: None,
                maker_code: Some("SEGA".into()),
                region_hint,
                format_note: Some("TMR SEGA Header".into()),
            });
        }
    }
    None
}

fn parse_lynx_7800(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() >= 64 && &bytes[0..4] == b"LYNX" {
        return Some(RomHeaderInfo {
            platform_id: Some("lynx".into()),
            internal_id: clean_ascii(&bytes[10..42])
                .map(|s| format!("LNX-{}", s.chars().take(12).collect::<String>())),
            internal_title: clean_ascii(&bytes[10..42]),
            maker_code: clean_ascii(&bytes[42..58]),
            region_hint: None,
            format_note: Some("Atari Lynx LNX".into()),
        });
    }
    if bytes.len() >= 128 && &bytes[1..10] == b"ATARI7800" {
        return Some(RomHeaderInfo {
            platform_id: Some("7800".into()),
            internal_id: None,
            internal_title: clean_ascii(&bytes[17..49]),
            maker_code: Some("Atari".into()),
            region_hint: None,
            format_note: Some("Atari 7800 A78".into()),
        });
    }
    None
}

fn parse_gc_wii(bytes: &[u8]) -> Option<RomHeaderInfo> {
    let base = if bytes.len() >= 0x260 && &bytes[0..4] == b"WBFS" {
        0x200usize
    } else if bytes.len() >= 0xB8 && &bytes[0..4] == b"RVZ\x01" {
        0x58usize
    } else {
        0usize
    };
    if bytes.len() < base + 0x60 {
        return None;
    }
    let is_wii = bytes[base + 0x18..base + 0x1C] == [0x5D, 0x1C, 0x9E, 0xA3];
    let is_gc = bytes[base + 0x1C..base + 0x20] == [0xC2, 0x33, 0x9F, 0x3D];
    if !is_wii && !is_gc {
        return None;
    }
    let game_id = clean_code(&bytes[base..base + 6])?;
    if game_id.len() != 6 {
        return None;
    }
    let maker = clean_code(&bytes[base + 4..base + 6]);
    let title = clean_ascii(&bytes[base + 0x20..base + 0x60]);
    let region_hint = region_from_code_suffix(game_id.as_bytes().get(3).copied());
    Some(RomHeaderInfo {
        platform_id: Some(if is_wii { "wii" } else { "gamecube" }.into()),
        internal_id: Some(game_id),
        internal_title: title,
        maker_code: maker,
        region_hint,
        format_note: Some(
            if is_wii {
                "Nintendo Wii Disc Image"
            } else {
                "Nintendo GameCube Disc Image"
            }
            .into(),
        ),
    })
}

fn find_3ds_product_code(bytes: &[u8]) -> Option<String> {
    for prefix in [b"CTR-".as_slice(), b"KTR-".as_slice()] {
        if let Some(pos) = bytes.windows(prefix.len()).position(|w| w == prefix) {
            let end = (pos + 16).min(bytes.len());
            if let Some(code) = clean_code(&bytes[pos..end])
                && code.len() >= 9
            {
                return Some(code);
            }
        }
    }
    None
}

fn parse_3ds(bytes: &[u8]) -> Option<RomHeaderInfo> {
    // .3ds / .cci NCSD + NCCH Partition 0
    if bytes.len() >= 0x4160 && &bytes[0x100..0x104] == b"NCSD" && &bytes[0x4100..0x4104] == b"NCCH"
    {
        let title_id = u64::from_le_bytes(bytes[0x4118..0x4120].try_into().ok()?);
        let prod_code = clean_code(&bytes[0x4150..0x4160]);
        let maker = clean_code(&bytes[0x4110..0x4112]);
        let tid_hex = format!("{title_id:016X}");
        let suffix = prod_code
            .as_deref()
            .and_then(|c| c.as_bytes().last().copied());
        return Some(RomHeaderInfo {
            platform_id: Some("3ds".into()),
            internal_id: prod_code.or(Some(tid_hex)),
            internal_title: None,
            maker_code: maker,
            region_hint: region_from_code_suffix(suffix),
            format_note: Some("Nintendo 3DS CCI/NCSD ROM".into()),
        });
    }

    // .cia CIA archive: header_size == 0x2020 LE, type == 0
    if bytes.len() >= 0x2040 {
        let header_size = u32::from_le_bytes(bytes[0x00..0x04].try_into().ok()?) as usize;
        let cia_type = u16::from_le_bytes(bytes[0x04..0x06].try_into().ok()?);
        if header_size == 0x2020 && cia_type == 0 {
            let cert_size = u32::from_le_bytes(bytes[0x08..0x0C].try_into().ok()?) as usize;
            let ticket_size = u32::from_le_bytes(bytes[0x0C..0x10].try_into().ok()?) as usize;
            let align64 = |n: usize| (n + 63) & !63;
            let tmd_off = align64(header_size) + align64(cert_size) + align64(ticket_size);
            if tmd_off + 0x194 <= bytes.len() {
                let tid =
                    u64::from_be_bytes(bytes[tmd_off + 0x18C..tmd_off + 0x194].try_into().ok()?);
                if (tid >> 48) == 0x0004 {
                    let tid_hex = format!("{tid:016X}");
                    let prod_code = find_3ds_product_code(bytes);
                    let suffix = prod_code
                        .as_deref()
                        .and_then(|c| c.as_bytes().last().copied());
                    return Some(RomHeaderInfo {
                        platform_id: Some("3ds".into()),
                        internal_id: prod_code.or(Some(tid_hex)),
                        internal_title: None,
                        maker_code: None,
                        region_hint: region_from_code_suffix(suffix),
                        format_note: Some("Nintendo 3DS CIA Package".into()),
                    });
                }
            }
        }
    }
    None
}

fn parse_pbp(bytes: &[u8]) -> Option<RomHeaderInfo> {
    if bytes.len() < 0x28 || &bytes[0..4] != b"\x00PBP" {
        return None;
    }
    let sfo_off = u32::from_le_bytes(bytes[0x08..0x0C].try_into().ok()?) as usize;
    let icon_off = u32::from_le_bytes(bytes[0x0C..0x10].try_into().ok()?) as usize;
    if sfo_off >= bytes.len() || icon_off <= sfo_off || icon_off > bytes.len() {
        return None;
    }
    let sfo = &bytes[sfo_off..icon_off];
    if sfo.len() < 20 || &sfo[0..4] != b"\x00PSF" {
        return None;
    }
    let key_table_off = u32::from_le_bytes(sfo[0x08..0x0C].try_into().ok()?) as usize;
    let data_table_off = u32::from_le_bytes(sfo[0x0C..0x10].try_into().ok()?) as usize;
    let entry_count = u32::from_le_bytes(sfo[0x10..0x14].try_into().ok()?) as usize;

    let mut disc_id: Option<String> = None;
    let mut title: Option<String> = None;
    for i in 0..entry_count.min(64) {
        let e_off = 20 + i * 16;
        if e_off + 16 > sfo.len() {
            break;
        }
        let k_rel = u16::from_le_bytes(sfo[e_off..e_off + 2].try_into().ok()?) as usize;
        let data_len = u32::from_le_bytes(sfo[e_off + 4..e_off + 8].try_into().ok()?) as usize;
        let d_rel = u32::from_le_bytes(sfo[e_off + 12..e_off + 16].try_into().ok()?) as usize;

        let k_start = key_table_off + k_rel;
        if k_start >= sfo.len() {
            continue;
        }
        let key_end = sfo[k_start..]
            .iter()
            .position(|&b| b == 0)
            .map(|p| k_start + p)
            .unwrap_or(sfo.len());
        let key = std::str::from_utf8(&sfo[k_start..key_end]).unwrap_or("");

        let d_start = data_table_off + d_rel;
        let d_end = (d_start + data_len).min(sfo.len());
        if d_start >= d_end {
            continue;
        }
        let val = clean_ascii(&sfo[d_start..d_end]);
        match key {
            "DISC_ID" => disc_id = val,
            "TITLE" => title = val,
            _ => {}
        }
    }

    let is_ps1_classic = disc_id.as_deref().is_some_and(|d| {
        d.starts_with("SLUS")
            || d.starts_with("SCUS")
            || d.starts_with("SLES")
            || d.starts_with("SCES")
            || d.starts_with("SLPS")
            || d.starts_with("SCPS")
    });
    Some(RomHeaderInfo {
        platform_id: Some(if is_ps1_classic { "psx" } else { "psp" }.into()),
        internal_id: disc_id,
        internal_title: title,
        maker_code: None,
        region_hint: None,
        format_note: Some("Sony EBOOT PBP Container".into()),
    })
}

fn parse_sega_disc(bytes: &[u8]) -> Option<RomHeaderInfo> {
    for base in [0usize, 16usize] {
        if bytes.len() < base + 0x200 {
            continue;
        }
        let sec = &bytes[base..];
        if sec.starts_with(b"SEGA SEGASATURN") {
            return Some(RomHeaderInfo {
                platform_id: Some("saturn".into()),
                internal_id: clean_ascii(&sec[0x20..0x2A]),
                internal_title: clean_ascii(&sec[0x60..0xD0]),
                maker_code: clean_ascii(&sec[0x10..0x20]),
                region_hint: clean_ascii(&sec[0x40..0x50]),
                format_note: Some("Sega Saturn IP.BIN".into()),
            });
        }
        if sec.starts_with(b"SEGA SEGAKATANA") {
            return Some(RomHeaderInfo {
                platform_id: Some("dreamcast".into()),
                internal_id: clean_ascii(&sec[0x40..0x4A]),
                internal_title: clean_ascii(&sec[0x80..0x100]),
                maker_code: clean_ascii(&sec[0x10..0x20]),
                region_hint: clean_ascii(&sec[0x30..0x38]),
                format_note: Some("Sega Dreamcast IP.BIN".into()),
            });
        }
        if sec.starts_with(b"SEGADISCSYSTEM") {
            let overseas = clean_ascii(&sec[0x150..0x180]);
            let domestic = clean_ascii(&sec[0x120..0x150]);
            return Some(RomHeaderInfo {
                platform_id: Some("megacd".into()),
                internal_id: clean_ascii(&sec[0x180..0x18E]),
                internal_title: overseas.or(domestic),
                maker_code: Some("SEGA".into()),
                region_hint: clean_ascii(&sec[0x1F0..0x1F3]),
                format_note: Some("Sega CD IP.BIN".into()),
            });
        }
    }
    None
}

fn parse_disc_serial(bytes: &[u8], hint: Option<&str>) -> Option<RomHeaderInfo> {
    const PREFIXES: &[(&str, &str)] = &[
        ("SLUS", "psx"),
        ("SCUS", "psx"),
        ("SLES", "psx"),
        ("SCES", "psx"),
        ("SLPS", "psx"),
        ("SCPS", "psx"),
        ("SLPM", "psx"),
        ("SLKA", "psx"),
        ("ULUS", "psp"),
        ("UCUS", "psp"),
        ("ULES", "psp"),
        ("UCES", "psp"),
        ("ULJM", "psp"),
        ("ULJS", "psp"),
        ("NPJH", "psp"),
        ("NPUH", "psp"),
        ("NPEH", "psp"),
        ("UCJS", "psp"),
        ("NPUG", "psp"),
    ];
    let hay = String::from_utf8_lossy(&bytes[..bytes.len().min(65536)]);
    for (pref, plat) in PREFIXES {
        if let Some(idx) = hay.find(pref) {
            let tail: String = hay[idx..].chars().take(12).collect();
            let cleaned: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
                .collect();
            if cleaned.len() >= 9 {
                let norm_id = cleaned.replace('_', "-").replace('.', "");
                let eff_plat = match (hint, *plat) {
                    (Some("ps2"), "psx") => "ps2",
                    (Some("ps1"), "psx") => "psx",
                    (Some(h), _) if !h.is_empty() => h,
                    _ => *plat,
                };
                return Some(RomHeaderInfo {
                    platform_id: Some(eff_plat.to_string()),
                    internal_id: Some(norm_id),
                    internal_title: None,
                    maker_code: None,
                    region_hint: None,
                    format_note: Some(format!("Disc Serial ({})", eff_plat.to_ascii_uppercase())),
                });
            }
        }
    }
    None
}

/// Spectrum tape and snapshot files begin with their format's name. Tapes of other 8-bit machines use some of these
/// formats too, but a file that says so in its first bytes is at least not something else.
fn parse_spectrum_media(bytes: &[u8]) -> Option<RomHeaderInfo> {
    let note = [
        (&b"ZXTape!\x1a"[..], "TZX tape"),
        (b"PZXT", "PZX tape"),
        (b"ZXST", "SZX snapshot"),
        (b"Compressed Square Wave\x1a", "CSW tape recording"),
    ]
    .into_iter()
    .find(|(magic, _)| bytes.starts_with(magic))?
    .1;
    Some(RomHeaderInfo {
        platform_id: Some("zxspectrum".into()),
        format_note: Some(note.into()),
        ..RomHeaderInfo::default()
    })
}

/// Inspects raw ROM bytes (at least first 64 KiB recommended) and extracts internal ID,
/// internal title, maker code, region, and platform classification when recognizable.
pub fn inspect_rom_header(bytes: &[u8], platform_hint: Option<&str>) -> Option<RomHeaderInfo> {
    let hint = platform_hint.map(|s| s.trim().to_ascii_lowercase());
    let h = hint.as_deref();

    if let Some(info) = parse_spectrum_media(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_nes(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_fds(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_lynx_7800(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_n64(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_pbp(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_gc_wii(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_3ds(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_sega_disc(bytes) {
        return Some(info);
    }
    if matches!(h, None | Some("gb") | Some("gbc"))
        && let Some(info) = parse_gb(bytes)
    {
        return Some(info);
    }
    if matches!(h, None | Some("gba"))
        && let Some(info) = parse_gba(bytes)
    {
        return Some(info);
    }
    if matches!(h, None | Some("nds"))
        && let Some(info) = parse_nds(bytes)
    {
        return Some(info);
    }
    if matches!(
        h,
        None | Some("genesis") | Some("md") | Some("megadrive") | Some("32x")
    ) && let Some(info) = parse_genesis(bytes)
    {
        return Some(info);
    }
    if matches!(h, None | Some("sms") | Some("gg"))
        && let Some(info) = parse_sms_gg(bytes, h)
    {
        return Some(info);
    }
    if matches!(h, None | Some("snes") | Some("sfc"))
        && let Some(info) = parse_snes(bytes)
    {
        return Some(info);
    }
    if matches!(
        h,
        None | Some("ps1") | Some("psx") | Some("ps2") | Some("psp")
    ) && let Some(info) = parse_disc_serial(bytes, h)
    {
        return Some(info);
    }
    None
}

fn verify_snes_checksum(bytes: &[u8]) -> Option<bool> {
    let body = snes_body(bytes);
    if body.len() < 0x8000 {
        return None;
    }
    let (offset, _) = find_snes_header(body)?;
    let h = &body[offset..offset + 0x20];
    // Satellaview BS-X images have non-standard checksums in hardware; avoid false mod alerts.
    let title_ascii = clean_ascii(&h[0x00..0x15]).unwrap_or_default();
    if title_ascii.starts_with("BS ") || title_ascii.starts_with("BS-") {
        return None;
    }
    let stored = u16::from_le_bytes([h[0x1E], h[0x1F]]);

    let mut pow2 = 1usize;
    while pow2 * 2 <= body.len() {
        pow2 *= 2;
    }
    let mut sum: u32 = body[..pow2].iter().map(|&b| b as u32).sum();
    if body.len() > pow2 {
        let rem = &body[pow2..];
        let rem_sum: u32 = rem.iter().map(|&b| b as u32).sum();
        let repeats = (pow2 / rem.len()).max(1);
        sum = sum.wrapping_add(rem_sum.wrapping_mul(repeats as u32));
    }
    Some((sum as u16) == stored)
}

fn verify_gb_checksum(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 0x0150 || bytes[0x0104..0x0134] != GB_NINTENDO_LOGO {
        return None;
    }
    let stored = u16::from_be_bytes([bytes[0x014E], bytes[0x014F]]);
    let mut sum = 0u16;
    for (idx, &b) in bytes.iter().enumerate() {
        if idx == 0x014E || idx == 0x014F {
            continue;
        }
        sum = sum.wrapping_add(b as u16);
    }
    Some(sum == stored)
}

fn verify_genesis_checksum(bytes: &[u8]) -> Option<bool> {
    let owned;
    let rom: &[u8] = if is_smd_interleaved(bytes) {
        let payload = &bytes[512..];
        let mut out = Vec::with_capacity(payload.len());
        for chunk in payload.as_chunks::<16384>().0 {
            deinterleave_smd_block(chunk, &mut out);
        }
        owned = out;
        &owned
    } else {
        bytes
    };
    if rom.len() < 0x0202 {
        return None;
    }
    let console = clean_ascii(&rom[0x0100..0x0110])?;
    if !console.to_ascii_uppercase().contains("SEGA") {
        return None;
    }
    let stored = u16::from_be_bytes([rom[0x018E], rom[0x018F]]);
    let mut sum = 0u16;
    for pair in rom[0x0200..].as_chunks::<2>().0 {
        sum = sum.wrapping_add(u16::from_be_bytes([pair[0], pair[1]]));
    }
    Some(sum == stored)
}

/// Verifies full-ROM embedded header checksums on cartridge platforms that carry one
/// (`snes`, `gb`, `gbc`, `genesis`, `32x`). Returns `None` when a platform has no
/// whole-ROM checksum (GBA, NDS, NES, N64, PSP, 3DS, disc formats).
pub fn verify_rom_checksum(bytes: &[u8], platform_hint: Option<&str>) -> Option<bool> {
    let hint = platform_hint.map(|s| s.trim().to_ascii_lowercase());
    match hint.as_deref() {
        Some("snes") | Some("sfc") | Some("super_famicom") => verify_snes_checksum(bytes),
        Some("gb") | Some("gbc") => verify_gb_checksum(bytes),
        Some("genesis") | Some("md") | Some("megadrive") | Some("32x") => {
            verify_genesis_checksum(bytes)
        }
        None => verify_gb_checksum(bytes)
            .or_else(|| verify_genesis_checksum(bytes))
            .or_else(|| verify_snes_checksum(bytes)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spectrum_tape_and_snapshot_formats_are_told_by_their_first_bytes() {
        for (bytes, note) in [
            (&b"ZXTape!\x1a\x01\x14"[..], "TZX tape"),
            (b"PZXT\x02\0\0\0", "PZX tape"),
            (b"ZXST\x01\x04", "SZX snapshot"),
            (b"Compressed Square Wave\x1a\x01", "CSW tape recording"),
        ] {
            let info = super::inspect_rom_header(bytes, None).unwrap();
            assert_eq!(info.platform_id.as_deref(), Some("zxspectrum"));
            assert_eq!(info.format_note.as_deref(), Some(note));
        }
        assert!(super::inspect_rom_header(b"ZXTape", None).is_none());
    }

    use super::*;

    #[test]
    fn parses_gb_cgb_and_ines_headers() {
        let mut rom = vec![0u8; 0x200];
        rom[0x0104..0x0134].copy_from_slice(&GB_NINTENDO_LOGO);
        rom[0x0134..0x0140].copy_from_slice(b"ZELDA DX    ");
        rom[0x0143] = 0x80;
        rom[0x0144..0x0146].copy_from_slice(b"01");
        rom[0x014B] = 0x33;
        rom[0x014A] = 0x01;
        rom[0x014E] = 0xAB;
        rom[0x014F] = 0xCD;

        let info = inspect_rom_header(&rom, Some("gb")).unwrap();
        assert_eq!(info.platform_id.as_deref(), Some("gbc"));
        assert_eq!(info.internal_id.as_deref(), Some("DMG-CGB-ABCD"));
        assert_eq!(info.internal_title.as_deref(), Some("ZELDA DX"));
        assert_eq!(info.maker_code.as_deref(), Some("01"));
        assert_eq!(info.region_hint.as_deref(), Some("World"));

        let nes = b"NES\x1a\x02\x01\x10\x00\x00\x00\x00\x00\x00\x00\x00\x00";
        let nes_info = inspect_rom_header(nes, None).unwrap();
        assert_eq!(nes_info.platform_id.as_deref(), Some("nes"));
        assert_eq!(nes_info.internal_id.as_deref(), Some("INES-M1-P2C1"));
    }

    #[test]
    fn parses_nds_and_n64_headers() {
        let mut nds = vec![0u8; 0x200];
        nds[0x0000..0x000A].copy_from_slice(b"MARIOKART ");
        nds[0x000C..0x0010].copy_from_slice(b"AMCE");
        nds[0x0010..0x0012].copy_from_slice(b"01");
        nds[0x015E] = 0x12;
        nds[0x015F] = 0x34;
        let nds_info = inspect_rom_header(&nds, None).unwrap();
        assert_eq!(nds_info.platform_id.as_deref(), Some("nds"));
        assert_eq!(nds_info.internal_id.as_deref(), Some("AMCE"));
        assert_eq!(nds_info.region_hint.as_deref(), Some("USA"));

        let mut z64 = vec![0u8; 0x40];
        z64[0..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        z64[0x20..0x2F].copy_from_slice(b"SUPER MARIO 64 ");
        z64[0x3B..0x3F].copy_from_slice(b"NSME");
        let z64_info = inspect_rom_header(&z64, None).unwrap();
        assert_eq!(z64_info.platform_id.as_deref(), Some("n64"));
        assert_eq!(z64_info.internal_id.as_deref(), Some("NUS-NSME"));
        assert_eq!(z64_info.internal_title.as_deref(), Some("SUPER MARIO 64"));
    }
}
