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
                for part in path.rsplit_once('/').ok_or("Missing folder")?.0.split('/') {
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
        let old = self.get(path, MAX_FILE)?;
        if old.as_deref().map(sha256_hex).as_deref() != original {
            return Err(format!("{path} changed. Compare again."));
        }
        if old.as_deref() == Some(bytes) {
            return Ok(());
        }
        if let Some(data) = &old {
            let dest = backups.join(path);
            fs::create_dir_all(dest.parent().ok_or("Missing backup folder")?).map_err(err)?;
            write_new(&dest, data)?;
            if fs::read(&dest).map_err(err)? != *data {
                return Err("Mac backup failed verification.".into());
            }
        }
        let tmp = format!("{path}.lens-part");
        let bak = format!("{path}.lens-bak");
        self.stage(&tmp, bytes)?;
        if self.get(path, MAX_FILE)? != old {
            let _ = self.discard(&tmp);
            return Err("Destination changed. Compare again.".into());
        }
        if old.is_some() {
            self.rename(path, &bak)?
        }
        if let Err(e) = self.rename(&tmp, path) {
            if old.is_some() {
                let _ = self.rename(&bak, path);
            }
            return Err(e);
        }
        if self.get(path, MAX_FILE)?.as_deref() != Some(bytes) {
            return Err(format!(
                "Check {path}. Verification failed. Recovery files have been kept."
            ));
        }
        if old.is_some() {
            self.discard(&bak)?
        }
        Ok(())
    }
}
