//! Only internally derived destinations can be staged. Never accept a write path from the webview.
use super::{Card, Entry, MAX_FILE, Result, Store, ftpd::Ftp, safe};
use crate::executor::resolve_confined_card_path;
use aura_lens_core::{sha256_hex, validate_rel_path};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) enum Device {
    Local(PathBuf),
    Wifi(Ftp),
}
fn err(e: std::io::Error) -> String {
    e.to_string()
}
pub(crate) fn backup_dir(root: &Path) -> Result<PathBuf> {
    let id = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = root.join("sync").join(id.to_string());
    fs::create_dir_all(dir.parent().unwrap()).map_err(err)?;
    fs::create_dir(&dir).map_err(err)?;
    Ok(dir)
}
fn write_new(file: &Path, data: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(file)
        .map_err(err)?;
    f.write_all(data).and_then(|_| f.sync_all()).map_err(err)
}
fn check(path: &str) -> Result<()> {
    validate_rel_path(path).map_err(|e| e.message)?;
    if !path.split('/').all(safe) {
        return Err("Unsafe path.".into());
    }
    Ok(())
}
impl Device {
    pub(crate) fn connect(addr: &str) -> Result<Self> {
        Ok(Self::Wifi(Ftp::new(addr)?))
    }
    pub(crate) fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        if !path.is_empty() {
            check(path)?
        }
        match self {
            Self::Local(p) => Card(p.clone()).list(path),
            Self::Wifi(ftp) => ftp.list(path),
        }
    }
    pub(crate) fn console_id(&mut self) -> Result<String> {
        let mut ids = self
            .list("Nintendo 3DS")?
            .into_iter()
            .filter(|e| e.dir && super::hex(&e.name, 32))
            .map(|e| e.name.to_ascii_lowercase())
            .collect::<Vec<_>>();
        ids.sort();
        if ids.is_empty() {
            return Err(
                "Couldn’t identify the 3DS. Open FTPD on the console or select its SD card.".into(),
            );
        }
        Ok(ids.join("."))
    }
    pub(super) fn header(&self, path: &str) -> Result<[u8; 352]> {
        check(path)?;
        match self {
            Self::Wifi(f) => f.header(path),
            Self::Local(root) => {
                let mut buf = [0; 352];
                File::open(resolve_confined_card_path(root, path)?)
                    .and_then(|mut f| f.read_exact(&mut buf))
                    .map_err(err)?;
                Ok(buf)
            }
        }
    }
    pub(crate) fn exists(&mut self, path: &str) -> Result<bool> {
        check(path)?;
        if let Self::Local(root) = self {
            return resolve_confined_card_path(root, path)?
                .try_exists()
                .map_err(err);
        }
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        Ok(self
            .list(dir)?
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case(name)))
    }
    pub(crate) fn get(&mut self, path: &str, max: u64) -> Result<Option<Vec<u8>>> {
        if !self.exists(path)? {
            return Ok(None);
        }
        let data = match self {
            Self::Local(p) => Card(p.clone()).read(path, max)?,
            Self::Wifi(ftp) => ftp.read(path, max)?,
        };
        if data.is_empty() {
            return Err(format!("Empty file at {path}. Check the card first."));
        }
        Ok(Some(data))
    }
    fn stage(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        check(path)?;
        if self.exists(path)? {
            return Err(format!("Unfinished transfer at {path}."));
        }
        match self {
            Self::Local(root) => {
                let file = resolve_confined_card_path(root, path)?;
                fs::create_dir_all(file.parent().ok_or("Missing directory")?).map_err(err)?;
                write_new(&file, bytes)?;
            }
            Self::Wifi(f) => {
                let mut dir = String::new();
                for part in path
                    .rsplit_once('/')
                    .into_iter()
                    .flat_map(|(parent, _)| parent.split('/'))
                {
                    dir.push('/');
                    dir.push_str(part);
                    if !matches!(f.command(&format!("CWD {dir}"))?.0, 200 | 250)
                        && !matches!(f.command(&format!("MKD {dir}"))?.0, 250 | 257)
                    {
                        return Err("FTPD cannot create the app or player folder.".into());
                    }
                }
                f.upload(path, bytes)?;
            }
        }
        if self.get(path, MAX_FILE)?.as_deref() != Some(bytes) {
            return Err("Staged copy failed verification.".into());
        }
        Ok(())
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        check(from)?;
        if self.exists(to)? {
            return Err(format!("File appeared at {to}. Review again."));
        }
        match self {
            Self::Local(root) => fs::rename(
                resolve_confined_card_path(root, from)?,
                resolve_confined_card_path(root, to)?,
            )
            .map_err(err),
            Self::Wifi(f) => {
                if f.command(&format!("RNFR /{from}"))?.0 == 350
                    && f.command(&format!("RNTO /{to}"))?.0 == 250
                {
                    Ok(())
                } else {
                    Err("FTPD cannot rename the staged file.".into())
                }
            }
        }
    }
    fn discard(&mut self, temp: &str) -> Result<()> {
        if !temp.ends_with(".lens-part") && !temp.ends_with(".lens-bak") {
            return Err("Invalid temporary file.".into());
        }
        match self {
            Self::Local(root) => {
                fs::remove_file(resolve_confined_card_path(root, temp)?).map_err(err)
            }
            Self::Wifi(f) => {
                if f.command(&format!("DELE /{temp}"))?.0 == 250 {
                    Ok(())
                } else {
                    Err("Could not remove temporary file.".into())
                }
            }
        }
    }
    // Games mutate the live save without updating an old Lens checksum.
    // Retire that known sidecar only after its replacement save was verified.
    pub(super) fn retire_checksum(&mut self, save: &str, expected: &str) -> Result<()> {
        let path = format!("{save}.sha256");
        let current = self
            .get(&path, 262144)?
            .ok_or("Checksum file disappeared. Review the card.")?;
        if sha256_hex(&current) != expected {
            return Err("Checksum changed while saving. Review the card.".into());
        }
        let temp = format!("{path}.lens-bak");
        self.rename(&path, &temp)?;
        self.discard(&temp)
    }
    // Recovery is explicitly reviewed. Preserve the active file and archive
    // all transaction remnants on the Mac before removing or restoring any.
    fn recovery_files(&mut self, path: &str) -> Result<[Option<Vec<u8>>; 2]> {
        let bak = self.get(&format!("{path}.lens-bak"), MAX_FILE)?;
        let tmp = format!("{path}.lens-part");
        let part = if self.exists(&tmp)? {
            Some(match self {
                Self::Local(root) => Card(root.clone()).read(&tmp, MAX_FILE)?,
                Self::Wifi(f) => f.read(&tmp, MAX_FILE)?,
            })
        } else {
            None
        };
        Ok([bak, part])
    }
    pub(crate) fn recovery_token(&mut self, path: &str) -> Result<Option<String>> {
        let [bak, part] = self.recovery_files(path)?;
        if bak.is_none() && part.is_none() {
            return Ok(None);
        }
        let live = self.get(path, MAX_FILE)?;
        Ok(Some(sha256_hex(
            format!(
                "{:?}",
                [live, bak, part].map(|v| v.as_deref().map(sha256_hex))
            )
            .as_bytes(),
        )))
    }
    pub(crate) fn recover_reviewed(&mut self, path: &str, token: &str, dir: &Path) -> Result<()> {
        let [bak, part] = self.recovery_files(path)?;
        let live = self.get(path, MAX_FILE)?;
        let state = [live.as_deref(), bak.as_deref(), part.as_deref()].map(|v| v.map(sha256_hex));
        if (bak.is_none() && part.is_none()) || sha256_hex(format!("{state:?}").as_bytes()) != token
        {
            return Err("The interrupted transfer changed. Review it again.".into());
        }
        let backup = format!("{path}.lens-bak");
        let staged = format!("{path}.lens-part");
        for (name, data) in [(path, &live), (&backup, &bak), (&staged, &part)] {
            if let Some(bytes) = data {
                let dest = dir.join(name);
                fs::create_dir_all(dest.parent().ok_or("Missing backup folder")?).map_err(err)?;
                write_new(&dest, bytes)?;
                if fs::read(&dest).map_err(err)? != *bytes {
                    return Err("Mac recovery backup failed verification.".into());
                }
            }
        }
        if self.recovery_token(path)?.as_deref() != Some(token) {
            return Err("The interrupted transfer changed during backup. Review it again.".into());
        }
        if let Some(old) = bak {
            if live.is_some() {
                self.discard(&backup)?;
            } else {
                self.rename(&backup, path)?;
                if self.get(path, MAX_FILE)? != Some(old) {
                    return Err("Restored file could not be verified. Keep the Mac backup.".into());
                }
            }
        }
        if part.is_some() {
            self.discard(&staged)?;
        }
        Ok(())
    }
    pub(crate) fn replace(
        &mut self,
        path: &str,
        original: Option<&str>,
        bytes: &[u8],
        backups: &Path,
    ) -> Result<()> {
        if bytes.is_empty() || bytes.len() as u64 > MAX_FILE {
            return Err("Invalid copy size.".into());
        }
        for suffix in [".bak", ".part", ".lens-bak", ".lens-part"] {
            if self.exists(&format!("{path}{suffix}"))? {
                return Err(format!(
                    "Unfinished operation for {path}. Check recovery files first."
                ));
            }
        }
        if let Self::Local(root) = self {
            crate::executor::check_space(
                bytes.len() as u64,
                crate::executor::available_space_for_path(root).ok_or("Cannot read free space.")?,
            )?;
        }
        if self.exists(path)? != original.is_some() {
            return Err(format!("{path} changed. Compare again."));
        }
        let tmp = format!("{path}.lens-part");
        let bak = format!("{path}.lens-bak");
        self.stage(&tmp, bytes)?;
        // Read the original once, after the potentially long upload, so the
        // bytes checked against the review are the bytes in the Mac backup.
        let prepare = (|| -> Result<bool> {
            let old = self.get(path, MAX_FILE)?;
            if old.as_deref().map(sha256_hex).as_deref() != original {
                return Err(format!("{path} changed. Compare again."));
            }
            if old.as_deref() == Some(bytes) {
                return Ok(false);
            }
            if let Some(data) = &old {
                fs::create_dir_all(backups).map_err(err)?;
                crate::executor::check_space(
                    data.len() as u64,
                    crate::executor::available_space_for_path(backups)
                        .ok_or("Cannot read backup space.")?,
                )?;
                let dest = backups.join(path);
                fs::create_dir_all(dest.parent().ok_or("Missing backup folder")?).map_err(err)?;
                write_new(&dest, data)?;
                if fs::read(&dest).map_err(err)? != *data {
                    return Err("Mac backup failed verification.".into());
                }
            }

            Ok(true)
        })();
        if !matches!(prepare, Ok(true)) {
            self.discard(&tmp)?;
            return prepare.map(|_| ());
        }
        if original.is_some() {
            self.rename(path, &bak)?
        }
        if let Err(e) = self.rename(&tmp, path) {
            if original.is_some() {
                let _ = self.rename(&bak, path);
            }
            return Err(e);
        }
        if self.get(path, MAX_FILE)?.as_deref() != Some(bytes) {
            return Err(format!(
                "Check {path}. Verification failed. Recovery files have been kept."
            ));
        }
        if original.is_some() {
            self.discard(&bak)?
        }
        Ok(())
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn stale_recovery_does_nothing_then_explicit_recovery_restores_and_archives() {
        let root = tempfile::tempdir().unwrap();
        let archive = tempfile::tempdir().unwrap();
        let mut d = Device::Local(root.path().to_path_buf());
        let path = "Homebrew/Demo.nds";
        let part = format!("{path}.lens-part");
        let bak = format!("{path}.lens-bak");
        fs::create_dir(root.path().join("Homebrew")).unwrap();
        fs::write(root.path().join(&bak), b"previous").unwrap();
        fs::write(root.path().join(&part), b"partial").unwrap();
        let token = d.recovery_token(path).unwrap().unwrap();
        fs::write(root.path().join(&part), b"different").unwrap();
        assert!(d.recover_reviewed(path, &token, archive.path()).is_err());
        assert!(root.path().join(&bak).exists());
        let token = d.recovery_token(path).unwrap().unwrap();
        d.recover_reviewed(path, &token, archive.path()).unwrap();
        assert_eq!(fs::read(root.path().join(path)).unwrap(), b"previous");
        assert_eq!(fs::read(archive.path().join(&bak)).unwrap(), b"previous");
        assert_eq!(fs::read(archive.path().join(&part)).unwrap(), b"different");
        assert!(d.recovery_token(path).unwrap().is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{SocketAddr, TcpListener};

    #[test]
    fn wifi_stages_owner_save_at_card_root_and_checks_readback() {
        let control = TcpListener::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(addr) = control.local_addr().unwrap() else {
            unreachable!()
        };
        let mock = std::thread::spawn(move || {
            let (socket, _) = control.accept().unwrap();
            let mut reader = BufReader::new(socket);
            let mut passive = None;
            let mut uploaded = vec![];
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let cmd = line.trim_end();
                let control = reader.get_mut();
                match cmd {
                    "CWD /" => write!(control, "250 Root\r\n").unwrap(),
                    "PASV" => {
                        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
                        let [a, b] = socket.local_addr().unwrap().port().to_be_bytes();
                        passive = Some(socket);
                        write!(control, "227 (127,0,0,1,{a},{b})\r\n").unwrap();
                    }
                    "MLSD" | "STOR /Game.sav.lens-part" | "RETR /Game.sav.lens-part" => {
                        let (mut data, _) = passive.take().unwrap().accept().unwrap();
                        write!(control, "150 Begin\r\n").unwrap();
                        if cmd == "MLSD" {
                            if !uploaded.is_empty() {
                                write!(
                                    data,
                                    "type=file;size={}; Game.sav.lens-part\r\n",
                                    uploaded.len()
                                )
                                .unwrap();
                            }
                        } else if cmd.starts_with("STOR") {
                            data.read_to_end(&mut uploaded).unwrap();
                        } else {
                            data.write_all(&uploaded).unwrap();
                        }
                        drop(data);
                        write!(control, "226 Done\r\n").unwrap();
                    }
                    _ => panic!("unexpected command: {cmd}"),
                }
            }
            uploaded
        });
        let mut d = Device::Wifi(Ftp::local_fixture(addr));
        d.stage("Game.sav.lens-part", b"save").unwrap();
        drop(d);
        assert_eq!(mock.join().unwrap(), b"save");
    }
}
