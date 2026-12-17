//! Strict software archive reader. Only regular files and directories are supported.
//! Never delegate path selection or writing to an external extractor.
use crate::executor::resolve_confined_card_path;
use aura_lens_core::validate_rel_path;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::TempDir;
use zip::{ZipArchive, read::ZipFile};

const MAX_ENTRIES: usize = 16_384;
const MAX_MEMBER: u64 = 128 << 20;
const MAX_TOTAL: u64 = 512 << 20;

#[derive(Default)]
struct Budget {
    names: BTreeSet<String>,
    total: u64,
}

impl Budget {
    fn admit(&mut self, path: &str, size: u64, directory: bool) -> Result<(), String> {
        let path = if directory {
            path.strip_suffix('/').unwrap_or(path)
        } else {
            path
        };
        validate_rel_path(path).map_err(|e| e.message)?;
        if path.len() > 1024
            || path.split('/').count() > 24
            || path.split('/').any(|s| s.trim() != s || s.ends_with('.'))
            || path
                .chars()
                .any(|c| c.is_control() || ":*?\"<>|".contains(c))
        {
            return Err("Invalid or excessively deep archive path.".into());
        }
        if self.names.len() >= MAX_ENTRIES
            || size > MAX_MEMBER
            || size > MAX_TOTAL - self.total
            || (directory && size != 0)
        {
            return Err("Software archive exceeds the file count or size limit.".into());
        }
        if !self.names.insert(path.to_lowercase()) {
            return Err(format!("Duplicate archive path: {path}"));
        }
        self.total += size;
        Ok(())
    }
}

fn io_err(e: io::Error) -> String {
    format!("Cannot read or stage software archive: {e}")
}

pub(crate) fn open_zip<R: Read + Seek>(mut input: R) -> Result<ZipArchive<R>, String> {
    // Limit central-directory allocations before the ZIP library builds its index.
    // These small software packages have no need for ZIP64 or multi-part archives.
    let len = input.seek(SeekFrom::End(0)).map_err(io_err)?;
    let mut tail = vec![0; len.min(65_535 + 22) as usize];
    input
        .seek(SeekFrom::End(-(tail.len() as i64)))
        .map_err(io_err)?;
    input.read_exact(&mut tail).map_err(io_err)?;
    let eocd = tail
        .windows(22)
        .rfind(|b| &b[..4] == b"PK\x05\x06")
        .ok_or("Missing ZIP directory.")?;
    let entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let directory = u32::from_le_bytes(eocd[12..16].try_into().unwrap());
    if entries > MAX_ENTRIES || directory > 16 << 20 || eocd[4..8] != [0; 4] {
        return Err("ZIP directory exceeds the allowed limits.".into());
    }
    input.rewind().map_err(io_err)?;
    let mut zip = ZipArchive::new(input).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    if zip.len() != entries {
        return Err("Duplicate or inconsistent ZIP directory entries.".into());
    }
    let mut budget = Budget::default();
    for i in 0..zip.len() {
        let f = zip
            .by_index_raw(i)
            .map_err(|e| format!("Invalid ZIP header: {e}"))?;
        let kind = f.unix_mode().unwrap_or_default() & 0o170000;
        if f.is_symlink() || !matches!(kind, 0 | 0o100000 | 0o040000) || f.enclosed_name().is_none()
        {
            return Err("Archive contains an unsafe path, link or special file.".into());
        }
        budget.admit(f.name(), f.size(), f.is_dir())?;
    }
    Ok(zip)
}

pub(crate) fn read_member<R: Read>(f: &mut ZipFile<'_, R>) -> Result<Vec<u8>, String> {
    let size = f.size();
    if size > MAX_MEMBER || !f.is_file() {
        return Err("Invalid ZIP member.".into());
    }
    let mut data = Vec::new();
    f.take(size + 1).read_to_end(&mut data).map_err(io_err)?;
    if data.len() as u64 != size {
        return Err("ZIP member size mismatch.".into());
    }
    Ok(data)
}

fn field(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes.split(|b| *b == 0).next().unwrap_or_default())
        .map_err(|_| "Invalid UTF-8 archive name.".into())
}

// bsdtar converts 7z to a plain USTAR stream. It never writes to the filesystem.
// Accept only basic USTAR headers, never extensions that override name or length.
fn stage_ustar(mut stream: impl Read, root: &Path) -> Result<(), String> {
    let mut budget = Budget::default();
    let mut header = [0u8; 512];
    loop {
        stream.read_exact(&mut header).map_err(io_err)?;
        if header == [0; 512] {
            let mut trailer = Vec::new();
            stream
                .take(64 * 1024 + 1)
                .read_to_end(&mut trailer)
                .map_err(io_err)?;
            if !(512..=64 * 1024).contains(&trailer.len()) || trailer.iter().any(|b| *b != 0) {
                return Err("Unexpected end of software archive.".into());
            }
            return Ok(());
        }
        if &header[257..263] != b"ustar\0" || !matches!(header[156], 0 | b'0' | b'5') {
            return Err("Unsupported 7z member type. Links and special files are blocked.".into());
        }
        let name = field(&header[..100])?;
        let prefix = field(&header[345..500])?;
        let rel = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        let size = u64::from_str_radix(field(&header[124..136])?.trim(), 8)
            .map_err(|_| "Invalid 7z member size.")?;
        let dir = header[156] == b'5';
        budget.admit(&rel, size, dir)?;
        let dest = resolve_confined_card_path(root, rel.trim_end_matches('/'))?;
        if dir {
            fs::create_dir_all(dest).map_err(io_err)?;
            continue;
        }
        fs::create_dir_all(dest.parent().ok_or("Missing file parent.")?).map_err(io_err)?;
        let mut out = File::create_new(dest).map_err(io_err)?;
        if io::copy(&mut stream.by_ref().take(size), &mut out).map_err(io_err)? != size {
            return Err("Truncated 7z file.".into());
        }
        let padding = (512 - size % 512) as usize % 512;
        stream.read_exact(&mut header[..padding]).map_err(io_err)?;
    }
}

pub(crate) fn stage(archive: &Path) -> Result<TempDir, String> {
    let dir = tempfile::tempdir().map_err(io_err)?;
    let mut file = File::open(archive).map_err(io_err)?;
    let mut magic = [0; 6];
    file.read_exact(&mut magic).map_err(io_err)?;
    file.rewind().map_err(io_err)?;
    if magic == *b"7z\xbc\xaf\x27\x1c" {
        let mut child = Command::new("/usr/bin/tar")
            .args(["--format", "ustar", "-cf", "-", "@-"])
            .stdin(file)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(io_err)?;
        let staged = stage_ustar(
            child.stdout.take().ok_or("Missing archive stream.")?,
            dir.path(),
        );
        if staged.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(io_err)?;
        staged?;
        if !status.success() {
            return Err("Failed to read 7z archive.".into());
        }
    } else {
        let mut zip = open_zip(file)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let dest = resolve_confined_card_path(dir.path(), entry.name())?;
            fs::create_dir_all(dest.parent().ok_or("Missing ZIP parent.")?).map_err(io_err)?;
            fs::write(dest, read_member(&mut entry)?).map_err(io_err)?;
        }
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    #[test]
    fn rejects_too_many_entries_and_oversized_members_before_extraction() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("ok.nds", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"demo").unwrap();
        let data = writer.finish().unwrap().into_inner();
        let mut archive = open_zip(Cursor::new(&data)).unwrap();
        assert_eq!(
            read_member(&mut archive.by_index(0).unwrap()).unwrap(),
            b"demo"
        );
        let mut too_many = data.clone();
        let tail = too_many.len() - 22;
        too_many[tail + 10..tail + 12].copy_from_slice(&((MAX_ENTRIES + 1) as u16).to_le_bytes());
        assert!(open_zip(Cursor::new(too_many)).is_err());

        let mut oversize = data;
        let cd = oversize
            .windows(4)
            .position(|w| w == b"PK\x01\x02")
            .unwrap();
        oversize[cd + 24..cd + 28].copy_from_slice(&((MAX_MEMBER + 1) as u32).to_le_bytes());
        assert!(open_zip(Cursor::new(oversize)).is_err());

        let mut budget = Budget::default();
        for n in 0..MAX_TOTAL / MAX_MEMBER {
            budget
                .admit(&format!("{n}.bin"), MAX_MEMBER, false)
                .unwrap();
        }
        assert!(budget.admit("overflow", 1, false).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn stages_7z_in_private_scratch_and_rejects_links() {
        use std::os::unix::fs::symlink;
        let source = tempfile::tempdir().unwrap();
        let folder = source.path().join("two words");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("test.nds"), b"data").unwrap();
        let archive = source.path().join("fixture.7z");
        let pack = || {
            assert!(
                Command::new("/usr/bin/tar")
                    .current_dir(source.path())
                    .args(["--format", "7zip", "-cf", "fixture.7z", "two words"])
                    .status()
                    .unwrap()
                    .success()
            )
        };
        pack();
        let extracted = stage(&archive).unwrap();
        assert_eq!(
            fs::read(extracted.path().join("two words/test.nds")).unwrap(),
            b"data"
        );
        symlink("test.nds", folder.join("link")).unwrap();
        pack();
        assert!(stage(&archive).is_err());
    }
}
