//! Shared read-only version checks for DS setup and the launcher review.
use aura_lens_core::verify::resolve_confined_card_path;
use serde::Serialize;
use std::{fs, io::Read, path::Path};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct NativeStatus {
    pub state: &'static str,
    pub build: u16,
    pub target: u16,
}

// A receipt is a local observation for this card, never permission to install.
pub fn receipt(root: &Path) -> Option<NativeStatus> {
    let path = resolve_confined_card_path(root, "_aura/update/status.txt").ok()?;
    let m = fs::symlink_metadata(&path).ok()?;
    if !m.is_file() || m.len() > 80 {
        return None;
    }
    let mut line = String::new();
    fs::File::open(path)
        .ok()?
        .take(81)
        .read_to_string(&mut line)
        .ok()?;
    parse_receipt(line.as_bytes())
}

pub fn parse_receipt(bytes: &[u8]) -> Option<NativeStatus> {
    if bytes.len() > 80 {
        return None;
    }
    let line = std::str::from_utf8(bytes).ok()?;
    let fields: Vec<_> = line.strip_suffix('\n')?.split(' ').collect();
    let ["AURADEV1", phase, from, to] = fields.as_slice() else {
        return None;
    };
    let build = from.parse::<u16>().ok()?;
    let target = to.parse::<u16>().ok()?;
    if build == 0 || target < build {
        return None;
    }
    let state = match *phase {
        "running" if build == target => "running",
        "restart" if target > build => "restart",
        "installing" | "recovery" if target > build => "recovery",
        _ => return None,
    };
    Some(NativeStatus {
        state,
        build,
        target,
    })
}

// The title metadata identifies the SD installer, never a HOME Menu installation.
pub fn cia_build(data: &[u8]) -> Option<u16> {
    let field = |offset: usize| {
        Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize)
    };
    let mut tmd = 0usize;
    for offset in [0, 8, 12] {
        let n = field(offset)?;
        if n == 0 || n > data.len() {
            return None;
        }
        tmd = tmd.checked_add(n.checked_add(63)? & !63)?;
    }
    if data.get(tmd..tmd + 4)? != [0, 1, 0, 4] || field(16)? < 0x1e4 {
        return None;
    }
    let body = data.get(tmd + 0x140..tmd.checked_add(field(16)?)?)?;
    if body.get(0x4c..0x54)? != 0x000400000a0a0000u64.to_be_bytes() {
        return None;
    }
    Some(u16::from_be_bytes(body.get(0x9c..0x9e)?.try_into().ok()?))
}
