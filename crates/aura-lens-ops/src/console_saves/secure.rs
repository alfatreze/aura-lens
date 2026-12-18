//! Aura Secure Air Sync v1. The pairing secret is independent of the short Push
//! code and never travels over the wire. No automatic retry or FTP downgrade.
mod send;
use super::{Entry, MAX_FILE, Result, safe};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
#[cfg(test)]
pub(crate) use send::mock;
use std::{
    cell::RefCell,
    io::{Read, Write},
    net::{SocketAddrV4, TcpStream},
    time::Duration,
};
use zeroize::Zeroizing;
const KEY_ERROR: &str =
    "Enter the 26-character pairing key shown in Aura’s Secure Air Sync screen.";
const AUTH_ERROR: &str =
    "Secure Air Sync authentication failed. Check the pairing key and reopen the connection.";
const CONNECTION_ERROR: &str = "Secure Air Sync disconnected. Check the console before retrying.";
const BAD: &str = "Unexpected secure transfer response.";
const CHUNK: usize = 16 * 1024;
const MAGIC: &[u8; 4] = b"ASL1";
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub(crate) fn decode(raw: &str) -> Result<Zeroizing<[u8; 16]>> {
    let mut secret = Zeroizing::new([0u8; 16]);
    let mut bits = 0usize;
    for ch in raw.bytes().filter(|b| !matches!(b, b' ' | b'-')) {
        let v = match ch.to_ascii_uppercase() {
            b'O' => 0,
            b'L' | b'I' => 1,
            c => ALPHABET.iter().position(|&x| x == c).ok_or(KEY_ERROR)?,
        };
        for n in (0..5).rev() {
            let bit = ((v >> n) & 1) as u8;
            if bits < 128 {
                secret[bits / 8] |= bit << (7 - bits % 8);
            } else if bits >= 130 || bit != 0 {
                return Err(KEY_ERROR.into());
            }
            bits += 1;
        }
    }
    if bits != 130 {
        return Err(KEY_ERROR.into());
    }
    Ok(secret)
}

struct Direction {
    key: aead::LessSafeKey,
    seq: u64,
}
impl Direction {
    fn new(secret: &[u8], salt: &[u8], label: &[u8]) -> Result<Self> {
        let alg = &aead::CHACHA20_POLY1305;
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(secret);
        let mut bytes = Zeroizing::new([0; 32]);
        prk.expand(&[label], alg)
            .and_then(|okm| okm.fill(&mut *bytes))
            .map_err(|_| AUTH_ERROR)?;
        Ok(Self {
            key: aead::LessSafeKey::new(
                aead::UnboundKey::new(alg, &*bytes).map_err(|_| AUTH_ERROR)?,
            ),
            seq: 0,
        })
    }
    fn nonce(&mut self) -> Result<aead::Nonce> {
        let mut bytes = [0; 12];
        bytes[4..].copy_from_slice(&self.seq.to_be_bytes());
        self.seq = self.seq.checked_add(1).ok_or(AUTH_ERROR)?;
        Ok(aead::Nonce::assume_unique_for_key(bytes))
    }
    fn send(&mut self, socket: &mut impl Write, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > CHUNK {
            return Err(BAD.into());
        }
        let mut frame = Vec::with_capacity(data.len() + 20);
        let len = (data.len() as u32).to_be_bytes();
        frame.extend(len);
        frame.extend(data);
        let nonce = self.nonce()?;
        let tag = self
            .key
            .seal_in_place_separate_tag(nonce, aead::Aad::from(len), &mut frame[4..])
            .map_err(|_| AUTH_ERROR)?;
        frame.extend(tag.as_ref());
        socket
            .write_all(&frame)
            .map_err(|_| CONNECTION_ERROR.into())
    }
    fn recv(&mut self, socket: &mut impl Read) -> Result<Vec<u8>> {
        let mut len = [0; 4];
        socket.read_exact(&mut len).map_err(|_| CONNECTION_ERROR)?;
        let n = u32::from_be_bytes(len) as usize;
        if !(1..=CHUNK).contains(&n) {
            return Err(BAD.into());
        }
        let mut frame = vec![0; n + 16];
        socket
            .read_exact(&mut frame)
            .map_err(|_| CONNECTION_ERROR)?;
        let nonce = self.nonce()?;
        self.key
            .open_in_place(nonce, aead::Aad::from(len), &mut frame)
            .map_err(|_| AUTH_ERROR)?;
        frame.truncate(n);
        Ok(frame)
    }
}
struct Session {
    socket: TcpStream,
    send: Direction,
    recv: Direction,
}
impl Session {
    fn stop(&self, reason: &str) -> String {
        // A caller may treat an optional file as unavailable and try another read.
        // Never allow leftover payload bytes to be interpreted as a fresh response.
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        reason.into()
    }
    fn receive(&mut self) -> Result<Vec<u8>> {
        self.recv.recv(&mut self.socket).map_err(|e| self.stop(&e))
    }
    fn response(&mut self) -> Result<Vec<u8>> {
        let frame = self.receive()?;
        match frame[0] {
            0 => Ok(frame[1..].to_vec()),
            1 => Err("Aura could not complete the request. Check the file, available space and recovery copies.".into()),
            2 => Err("Not enough free space on the 3DS SD card.".into()),
            _ => Err(self.stop(BAD)),
        }
    }
    fn request(&mut self, op: u8, path: &str, extra: &[u8]) -> Result<Vec<u8>> {
        let mut data = vec![op];
        data.extend_from_slice(path.as_bytes());
        if !extra.is_empty() {
            data.push(0);
            data.extend_from_slice(extra);
        }
        self.send.send(&mut self.socket, &data)?;
        self.response()
    }
    fn get(&mut self, op: u8, path: &str, max: u64) -> Result<Vec<u8>> {
        let n = u64::from_be_bytes(
            self.request(op, path, &[])?
                .try_into()
                .map_err(|_| self.stop(BAD))?,
        );
        if n > max.min(MAX_FILE) {
            return Err(self.stop("Secure transfer exceeds file size limit."));
        }
        let mut data = Vec::with_capacity(n as usize);
        while data.len() < n as usize {
            let frame = self.receive()?;
            if frame.len() > n as usize - data.len() {
                return Err(self.stop(BAD));
            }
            data.extend(frame);
        }
        Ok(data)
    }
}

pub(crate) struct Channel(RefCell<Session>);
impl Channel {
    pub(crate) fn open(address: &str, key: &str) -> Result<Self> {
        let secret = decode(key)?;
        let address: SocketAddrV4 = address
            .parse()
            .map_err(|_| "Use the IPv4 address and port in Secure Air Sync.")?;
        crate::push::normalize_host_port(&address.to_string())?;
        let socket = TcpStream::connect_timeout(&address.into(), Duration::from_secs(8))
            .map_err(|_| "Open Secure Air Sync in Aura and check the console address.")?;
        Self::authenticate(socket, &*secret)
    }
    fn authenticate(mut socket: TcpStream, secret: &[u8]) -> Result<Self> {
        let timeout = Some(Duration::from_secs(30));
        socket
            .set_read_timeout(timeout)
            .and_then(|_| socket.set_write_timeout(timeout))
            .and_then(|_| socket.set_nodelay(true))
            .map_err(|_| CONNECTION_ERROR)?;
        let mut hello = [0; 20];
        hello[..4].copy_from_slice(MAGIC);
        SystemRandom::new()
            .fill(&mut hello[4..])
            .map_err(|_| AUTH_ERROR)?;
        let mut server = [0; 20];
        socket
            .write_all(&hello)
            .and_then(|_| socket.read_exact(&mut server))
            .map_err(|_| AUTH_ERROR)?;
        if &server[..4] != MAGIC {
            return Err(AUTH_ERROR.into());
        }
        let salt = [hello, server].concat();
        let mut s = Session {
            socket,
            send: Direction::new(secret, &salt, b"ASL1 client")?,
            recv: Direction::new(secret, &salt, b"ASL1 console")?,
        };
        // Authenticate both directions before sending paths or profile bytes.
        if s.request(0, "", &[]).map_err(|_| AUTH_ERROR)? != MAGIC {
            return Err(AUTH_ERROR.into());
        }
        Ok(Self(RefCell::new(s)))
    }
    pub(super) fn list(&self, path: &str) -> Result<Vec<Entry>> {
        let data = self.0.borrow_mut().get(1, path, 524288)?;
        let mut out = vec![];
        let mut rest = &data[..];
        while !rest.is_empty() {
            if rest.len() < 11 || out.len() >= 8192 || rest[0] > 1 {
                return Err(BAD.into());
            }
            let len = u16::from_be_bytes(rest[9..11].try_into().unwrap()) as usize;
            let name = std::str::from_utf8(rest.get(11..11 + len).ok_or(BAD)?).map_err(|_| BAD)?;
            if !safe(name) {
                return Err(BAD.into());
            }
            out.push(Entry {
                name: name.into(),
                dir: rest[0] == 1,
                size: u64::from_be_bytes(rest[1..9].try_into().unwrap()),
            });
            rest = &rest[11 + len..];
        }
        Ok(out)
    }
    pub(super) fn read(&self, path: &str, max: u64) -> Result<Vec<u8>> {
        self.0.borrow_mut().get(2, path, max)
    }
    pub(super) fn header(&self, path: &str) -> Result<[u8; 352]> {
        self.0
            .borrow_mut()
            .get(3, path, 352)?
            .try_into()
            .map_err(|_| BAD.into())
    }
    pub(super) fn stage(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let s = &mut *self.0.borrow_mut();
        s.request(4, path, &(bytes.len() as u64).to_be_bytes())?;
        for chunk in bytes.chunks(CHUNK) {
            s.send.send(&mut s.socket, chunk)?;
        }
        s.response().map(|_| ())
    }
    pub(super) fn rename(&self, from: &str, to: &str) -> Result<()> {
        self.0
            .borrow_mut()
            .request(5, from, to.as_bytes())
            .map(|_| ())
    }
    pub(super) fn discard(&self, path: &str) -> Result<()> {
        self.0.borrow_mut().request(6, path, &[]).map(|_| ())
    }
    pub(super) fn free_bytes(&self) -> Result<u64> {
        Ok(u64::from_be_bytes(
            self.0
                .borrow_mut()
                .request(7, "", &[])?
                .try_into()
                .map_err(|_| BAD)?,
        ))
    }
    pub(super) fn exists(&self, path: &str) -> Result<bool> {
        match self.0.borrow_mut().request(8, path, &[])?.as_slice() {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(BAD.into()),
        }
    }
    pub(crate) fn delivery_records(&self) -> Result<[u8; 113]> {
        self.0
            .borrow_mut()
            .request(12, "", &[])?
            .try_into()
            .map_err(|_| BAD.into())
    }
    pub(crate) fn aura_build(&self) -> Result<u16> {
        let reply = self.0.borrow_mut().request(11, "", &[])?;
        let build = u64::from_be_bytes(reply.try_into().map_err(|_| BAD)?);
        u16::try_from(build).map_err(|_| BAD.into())
    }
    pub(super) fn model(&self) -> Result<aura_lens_core::ConsoleModel> {
        use aura_lens_core::ConsoleModel::*;
        match self.0.borrow_mut().request(9, "", &[])?.as_slice() {
            [1] => Ok(Old3ds),
            [2] => Ok(New3ds),
            _ => Ok(Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::linked::Device;
    use super::*;
    use std::{
        fs,
        io::{BufRead, BufReader, Cursor},
    };
    #[test]
    fn rejects_bad_pairing_format_and_public_targets() {
        for value in [
            "",
            "123456",
            "00000 00000 00000 00000 000001",
            "UUUUUUUUUUUUUUUUUUUUUUUUUU",
        ] {
            assert!(decode(value).is_err());
        }
        let key = "00000 00000 00000 00000 000000";
        assert_eq!(&*decode(key).unwrap(), &[0; 16]);
        assert!(Channel::open("127.0.0.1:5002", key).is_err());
        assert!(Channel::open("example.org:5002", key).is_err());
        assert!(Channel::open("8.8.8.8:5002", key).is_err());
    }
    #[test]
    fn encrypted_records_reject_tampering_reflection_and_replay() {
        let init = || Direction::new(&[1; 16], &[2; 40], b"ASL1 client").unwrap();
        let data = b"player-secret-and-save";
        let mut wire = vec![];
        init().send(&mut wire, data).unwrap();
        assert!(!wire.windows(data.len()).any(|x| x == data));
        let mut peer = init();
        assert_eq!(peer.recv(&mut Cursor::new(&wire)).unwrap(), data);
        assert!(peer.recv(&mut Cursor::new(&wire)).is_err());
        let mut other = Direction::new(&[1; 16], &[2; 40], b"ASL1 console").unwrap();
        assert!(other.recv(&mut Cursor::new(&wire)).is_err());
        wire[7] ^= 1;
        assert!(init().recv(&mut Cursor::new(&wire)).is_err());
        assert!(init().recv(&mut Cursor::new([255; 4])).is_err());
    }
    #[test]
    #[ignore = "requires the isolated C++ host fixture from aura/tests/check_secure_air.sh"]
    fn receiver_interop() {
        let card = tempfile::tempdir().unwrap();
        let backup = tempfile::tempdir().unwrap();
        fs::write(card.path().join(".fixture"), b"synthetic").unwrap();
        fs::create_dir_all(
            card.path()
                .join("Nintendo 3DS/00000000000000000000000000000000"),
        )
        .unwrap();
        let mut child = std::process::Command::new(std::env::var("AURA_SECURE_FIXTURE").unwrap())
            .current_dir(card.path())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let (port, key) = line.trim().split_once(' ').unwrap();
        let socket = || TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        assert!(Channel::authenticate(socket(), &[99; 16]).is_err());
        let secret = decode(&key.to_lowercase().replace(' ', "-")).unwrap();
        assert_eq!(&*secret, &std::array::from_fn::<u8, 16, _>(|i| i as u8));
        let link = Channel::authenticate(socket(), &*secret).unwrap();
        assert_eq!(link.aura_build().unwrap(), 2);
        assert!(link.read("boot.firm", 65535).is_err());
        assert!(link.stage("boot.firm.lens-part", b"denied").is_err());
        assert!(link.stage("3ds/../Demo.3dsx.lens-part", b"denied").is_err());
        assert!(link.stage("luma/config.ini.lens-part", b"denied").is_err());
        super::super::tests::backup_interop(&link, card.path());
        let mut dev = Device::Secure(Box::new(link));
        assert_eq!(dev.console_id().unwrap(), "0".repeat(32));
        assert_eq!(dev.free_bytes().unwrap(), 1 << 30);
        assert_eq!(
            dev.console_model().unwrap(),
            aura_lens_core::ConsoleModel::New3ds
        );
        for path in [
            "Root Game.sav",
            "_aura/p/guest001/nds/AMCE_cafe1234.sav",
            "3ds/demo/demo.3dsx",
            "Homebrew/Demo.nds",
            "cias/demo-App.cia",
        ] {
            let original = vec![5; 32000];
            let fresh = vec![42; 47500];
            dev.replace(path, None, &original, backup.path())
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(dev.get(path, 50000).unwrap().unwrap(), original);
            let hash = aura_lens_core::sha256_hex(&original);
            dev.replace(path, Some(&hash), &fresh, backup.path())
                .unwrap();
            assert_eq!(fs::read(card.path().join(path)).unwrap(), fresh);
            assert_eq!(fs::read(backup.path().join(path)).unwrap(), original);
        }
        let dev = super::super::sync::profile_interop(dev, card.path(), backup.path());
        // Dropping the connection between rename operations must put the old save back.
        let Device::Secure(link) = dev else { panic!() };
        link.rename("Root Game.sav", "Root Game.sav.lens-bak")
            .unwrap();
        let stale = "Other.sav.sha256.lens-bak";
        assert!(link.discard(stale).is_err());
        fs::write(card.path().join(stale), b"stale").unwrap();
        link.discard(stale).unwrap();
        assert!(!card.path().join(stale).exists());
        drop(link);
        let game = crate::batch::tests::make_nds(33);
        let source = backup.path().join("Demo.nds");
        fs::write(&source, &game).unwrap();
        let receive = || {
            crate::push::push_via(
                "192.168.10.11:5002",
                key,
                &source,
                crate::push::PushKind::NdsRom,
                "Demo.nds".into(),
                None,
                |_, _| Channel::authenticate(socket(), &*secret),
                |_, _| {},
            )
        };
        let marker = card.path().join(".decline");
        fs::write(&marker, b"decline").unwrap();
        assert!(receive().unwrap_err().contains("declined"));
        let dest = card.path().join("roms/nds/Demo.nds");
        assert!(!dest.exists());
        fs::remove_file(marker).unwrap();
        let report = receive().unwrap();
        assert_eq!(report.bytes_sent, game.len() as u64);
        assert_eq!(fs::read(&dest).unwrap(), game);
        assert!(receive().unwrap_err().contains("already exists"));
        assert_eq!(fs::read(dest).unwrap(), game);
        let reconnect = Channel::authenticate(socket(), &*secret).unwrap();
        let receipt = reconnect.delivery_records().unwrap();
        assert_eq!(receipt[0], crate::push::PushKind::NdsRom as u8);
        assert_eq!(
            &receipt[1..33],
            &ring::digest::digest(&ring::digest::SHA256, &game).as_ref()[..]
        );
        assert!(receipt[33..].iter().all(|&b| b == 0));
        drop(reconnect);
        assert!(child.wait().unwrap().success());
        assert_eq!(
            fs::read(card.path().join("Root Game.sav")).unwrap(),
            vec![42; 47500]
        );
        assert!(!card.path().join("Root Game.sav.lens-bak").exists());
    }
}
