use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    Cia = 1,
    NdsRom = 2,
    ThemeJson = 3,
    CoverBmp = 4,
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
            "json" => Ok(Self::ThemeJson),
            "bmp" => Ok(Self::CoverBmp),
            _ => Err(format!(
                "Unsupported file extension '.{ext}' (expected .cia, .nds, .json, or .bmp)"
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushReport {
    pub host_port: String,
    pub filename: String,
    pub kind: PushKind,
    pub bytes_sent: u64,
    pub crc32: u32,
    pub server_ack: String,
}

pub const PUSH_FLAG_AUTO_INSTALL_DELETE: u8 = 0x01;
pub const PUSH_HEADER_SIZE: usize = 20;

pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &byte in data {
        c ^= u32::from(byte);
        for _ in 0..8 {
            c = if (c & 1) != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

pub fn crc32_bytes(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

pub fn crc32_file(path: &Path) -> Result<(u32, u64), String> {
    let mut f = File::open(path)
        .map_err(|e| format!("Failed opening file {}: {e}", path.display()))?;
    let meta_len = f
        .metadata()
        .map_err(|e| format!("Failed reading file size {}: {e}", path.display()))?
        .len();
    let mut buf = [0u8; 64 * 1024];
    let mut crc = 0u32;
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading file {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        crc = crc32_update(crc, &buf[..n]);
        total += n as u64;
    }
    Ok((crc, total.max(meta_len)))
}

pub fn normalize_host_port(host: &str) -> Result<String, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err("Target 3DS IP/host cannot be empty".into());
    }
    if trimmed.contains(':') {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}:5000"))
    }
}

pub fn encode_push_header(
    kind: PushKind,
    flags: u8,
    name_len: u16,
    payload_size: u64,
    crc32: u32,
) -> Result<[u8; PUSH_HEADER_SIZE], String> {
    if name_len == 0 || name_len > 128 {
        return Err("Filename must be between 1 and 128 bytes".into());
    }
    if payload_size == 0 {
        return Err("Cannot push an empty file".into());
    }
    let mut out = [0u8; PUSH_HEADER_SIZE];
    out[0..4].copy_from_slice(b"AURA");
    out[4] = kind as u8;
    out[5] = flags;
    out[6..8].copy_from_slice(&name_len.to_be_bytes());
    out[8..16].copy_from_slice(&payload_size.to_be_bytes());
    out[16..20].copy_from_slice(&crc32.to_be_bytes());
    Ok(out)
}

pub fn push_file_to_3ds<F>(
    host_port: &str,
    file_path: &Path,
    auto_install_delete: bool,
    mut on_progress: F,
) -> Result<PushReport, String>
where
    F: FnMut(u64, u64),
{
    if !file_path.is_file() {
        return Err(format!("File not found: {}", file_path.display()));
    }
    let kind = PushKind::infer_from_path(file_path)?;
    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid UTF-8 filename".to_string())?
        .to_string();
    if filename.len() > 128 || filename.starts_with('.') {
        return Err("Filename must be <=128 bytes and cannot start with '.'".into());
    }

    let addr = normalize_host_port(host_port)?;
    let (crc32, total_bytes) = crc32_file(file_path)?;
    let flags = if kind == PushKind::Cia && auto_install_delete {
        PUSH_FLAG_AUTO_INSTALL_DELETE
    } else {
        0
    };
    let header = encode_push_header(kind, flags, filename.len() as u16, total_bytes, crc32)?;

    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| format!("Failed connecting to Aura on {addr}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    stream
        .write_all(&header)
        .map_err(|e| format!("Failed sending Aura header: {e}"))?;
    stream
        .write_all(filename.as_bytes())
        .map_err(|e| format!("Failed sending filename: {e}"))?;

    let mut f = File::open(file_path)
        .map_err(|e| format!("Failed reopening {}: {e}", file_path.display()))?;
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
    stream
        .flush()
        .map_err(|e| format!("Failed flushing TCP stream: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut ack = String::new();
    reader
        .read_line(&mut ack)
        .map_err(|e| format!("Failed waiting for Aura 3DS acknowledgment: {e}"))?;
    let trimmed = ack.trim().to_string();
    if trimmed != "OK" {
        return Err(format!("Aura 3DS rejected push: {trimmed}"));
    }

    Ok(PushReport {
        host_port: addr,
        filename,
        kind,
        bytes_sent: sent,
        crc32,
        server_ack: trimmed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;
    use tempfile::TempDir;

    #[test]
    fn infers_kind_and_rejects_unknown_ext() {
        assert_eq!(PushKind::infer_from_path(Path::new("game.cia")).unwrap(), PushKind::Cia);
        assert_eq!(PushKind::infer_from_path(Path::new("rom.NDS")).unwrap(), PushKind::NdsRom);
        assert_eq!(PushKind::infer_from_path(Path::new("cyber-berry.json")).unwrap(), PushKind::ThemeJson);
        assert_eq!(PushKind::infer_from_path(Path::new("AENE.bmp")).unwrap(), PushKind::CoverBmp);
        assert!(PushKind::infer_from_path(Path::new("bad.txt")).is_err());
    }

    #[test]
    fn loopback_tcp_push_streams_header_payload_and_verifies_crc() {
        let td = TempDir::new().unwrap();
        let cia_path = td.path().join("HomebrewDemo.cia");
        let payload: Vec<u8> = (0..150_000).map(|i| (i % 251) as u8).collect();
        std::fs::write(&cia_path, &payload).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut hdr = [0u8; PUSH_HEADER_SIZE];
            sock.read_exact(&mut hdr).unwrap();
            assert_eq!(&hdr[0..4], b"AURA");
            assert_eq!(hdr[4], PushKind::Cia as u8);
            assert_eq!(hdr[5], PUSH_FLAG_AUTO_INSTALL_DELETE);
            let name_len = u16::from_be_bytes([hdr[6], hdr[7]]) as usize;
            let size = u64::from_be_bytes(hdr[8..16].try_into().unwrap());
            let crc = u32::from_be_bytes(hdr[16..20].try_into().unwrap());

            let mut name_buf = vec![0u8; name_len];
            sock.read_exact(&mut name_buf).unwrap();
            assert_eq!(std::str::from_utf8(&name_buf).unwrap(), "HomebrewDemo.cia");

            let mut rx_payload = vec![0u8; size as usize];
            sock.read_exact(&mut rx_payload).unwrap();
            assert_eq!(crc32_bytes(&rx_payload), crc);

            sock.write_all(b"OK\n").unwrap();
        });

        let mut progress_updates = Vec::new();
        let report = push_file_to_3ds(&addr.to_string(), &cia_path, true, |done, total| {
            progress_updates.push((done, total));
        })
        .unwrap();

        handle.join().unwrap();
        assert_eq!(report.bytes_sent, 150_000);
        assert_eq!(report.server_ack, "OK");
        assert!(!progress_updates.is_empty());
        assert_eq!(progress_updates.last().copied().unwrap(), (150_000, 150_000));
    }

    #[test]
    fn loopback_tcp_push_propagates_error_ack() {
        let td = TempDir::new().unwrap();
        let nds_path = td.path().join("Demo.nds");
        std::fs::write(&nds_path, b"NDS_ROM_DATA").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut drain = [0u8; 20 + 8 + 12];
            sock.read_exact(&mut drain).unwrap();
            sock.write_all(b"ERR:CRC32 mismatch\n").unwrap();
        });

        let err = push_file_to_3ds(&addr.to_string(), &nds_path, false, |_, _| {}).unwrap_err();
        handle.join().unwrap();
        assert!(err.contains("CRC32 mismatch"));
    }
}
