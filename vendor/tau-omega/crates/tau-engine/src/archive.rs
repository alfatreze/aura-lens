//! What a ZIP file holds, read from its table of contents alone. Nothing is unpacked (D-040).

use std::io::{Read, Seek, SeekFrom};

/// Most names read from one archive; the system of a file does not need more.
const MAX_ENTRIES: usize = 4096;
/// The end record sits within this many bytes of the end of the file.
const TAIL: u64 = 65_557;

fn u16_at(b: &[u8], i: usize) -> usize {
    usize::from(u16::from_le_bytes([b[i], b[i + 1]]))
}

fn u32_at(b: &[u8], i: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]))
}

/// One file the table of contents lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    /// Unpacked size and checksum as the table states them.
    pub bytes: u64,
    pub crc32: u32,
}

/// The names of the files inside a ZIP (folders left out), or `None` when it is not a readable ZIP. ZIP64 and
/// encrypted tables are treated as unreadable: the file then stays as it was without a look inside.
pub fn zip_names<R: Read + Seek>(file: R) -> Option<Vec<String>> {
    Some(zip_entries(file)?.into_iter().map(|e| e.name).collect())
}

/// [`zip_names`] with what the table says about each file.
pub fn zip_entries<R: Read + Seek>(mut file: R) -> Option<Vec<ZipEntry>> {
    let len = file.seek(SeekFrom::End(0)).ok()?;
    let from = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut tail = Vec::new();
    file.by_ref().take(TAIL).read_to_end(&mut tail).ok()?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let record = tail.get(end..end + 22)?;
    let entries = u16_at(record, 10);
    let size = u32_at(record, 12);
    let offset = u32_at(record, 16);
    if entries == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF || offset + size > len {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut table = Vec::new();
    file.by_ref().take(size).read_to_end(&mut table).ok()?;
    let mut names = Vec::new();
    let mut at = 0;
    while at + 46 <= table.len() && names.len() < MAX_ENTRIES && &table[at..at + 4] == b"PK\x01\x02"
    {
        let name_len = u16_at(&table, at + 28);
        let skip = name_len + u16_at(&table, at + 30) + u16_at(&table, at + 32);
        let name = table.get(at + 46..at + 46 + name_len)?;
        let name = String::from_utf8_lossy(name).replace('\\', "/");
        if !name.ends_with('/') {
            names.push(ZipEntry {
                name,
                bytes: u32_at(&table, at + 24),
                crc32: u32_at(&table, at + 16) as u32,
            });
        }
        at += 46 + skip;
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A stored (uncompressed) ZIP made by hand, so the reader is tested against the format and not against itself.
    fn zip(names: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut table = Vec::new();
        for name in names {
            let offset = out.len() as u32;
            out.extend(b"PK\x03\x04");
            out.extend([0; 26]);
            out[offset as usize + 26..offset as usize + 28]
                .copy_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
            table.extend(b"PK\x01\x02");
            table.extend([
                20, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]);
            table.extend((name.len() as u16).to_le_bytes());
            table.extend([0; 12]);
            table.extend(offset.to_le_bytes());
            table.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&table);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((names.len() as u16).to_le_bytes());
        out.extend((names.len() as u16).to_le_bytes());
        out.extend((table.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn lists_files_and_leaves_folders_out() {
        let bytes = zip(&[
            "Roms/",
            "Roms/Jet Pac.tap",
            "Roms\\Atic Atac.tzx",
            "readme.txt",
        ]);
        assert_eq!(
            zip_names(Cursor::new(bytes)).unwrap(),
            ["Roms/Jet Pac.tap", "Roms/Atic Atac.tzx", "readme.txt"]
        );
    }

    #[test]
    fn sizes_and_checksums_come_from_the_table() {
        let mut bytes = zip(&["a.tap"]);
        let at = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[at + 16..at + 20].copy_from_slice(&0xAABB_CCDDu32.to_le_bytes());
        bytes[at + 24..at + 28].copy_from_slice(&1234u32.to_le_bytes());
        let got = zip_entries(Cursor::new(bytes)).unwrap();
        assert_eq!((got[0].bytes, got[0].crc32), (1234, 0xAABB_CCDD));
    }

    #[test]
    fn something_that_is_not_a_zip_is_not_read() {
        assert_eq!(zip_names(Cursor::new(b"not a zip at all".to_vec())), None);
        assert_eq!(zip_names(Cursor::new(Vec::new())), None);
    }
}
