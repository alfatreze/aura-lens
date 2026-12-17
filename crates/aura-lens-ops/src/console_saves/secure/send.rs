//! Secure Air Sync command 10 streams a validated file after on-console approval.
//! A transfer gets its own authenticated connection. No operation retries a write.
use super::{CHUNK, Channel, Result};
use crate::push::{PushKind, check_wire_file};
use std::io::Read;
use std::time::{Duration, Instant};

const APPROVAL: Duration = Duration::from_secs(70);
const VERIFY_IDLE: Duration = Duration::from_secs(60);
const VERIFY_LIMIT: Duration = Duration::from_secs(30 * 60);

fn rejection(status: u8) -> Option<&'static str> {
    Some(match status {
        1 => "Aura rejected this file. Check its type, name and size.",
        2 => "Not enough free space on the 3DS SD card.",
        3 => {
            "A file with this name already exists on the 3DS. Check the SD card before trying again."
        }
        4 => "Transfer declined or approval timed out on the 3DS.",
        5 => "Aura could not verify or store this file. Check the file and SD card.",
        8 => "Open the HOME Menu version of Aura and check whether it already has this update.",
        6 => {
            "Aura has pending files. Finish the current effect pack or close Secure Air Sync and review pending CIA installs."
        }
        _ => return None,
    })
}

impl Channel {
    pub(crate) fn send_file(
        self,
        kind: PushKind,
        name: &str,
        len: u64,
        sha256: &[u8; 32],
        mut source: impl Read,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<()> {
        check_wire_file(kind, name, len)?;
        let mut s = self.0.into_inner();
        let mut command = vec![10, kind as u8];
        command.extend_from_slice(&len.to_be_bytes());
        command.extend_from_slice(sha256);
        command.extend_from_slice(name.as_bytes());
        s.socket
            .set_read_timeout(Some(APPROVAL))
            .map_err(|e| e.to_string())?;
        s.send.send(&mut s.socket, &command)?;
        match s.receive()?.as_slice() {
            [0] => (),
            [status] if let Some(reason) = rejection(*status) => return Err(reason.into()),
            _ => {
                return Err("Invalid approval from Secure Air Sync. No file data was sent.".into());
            }
        }
        s.socket
            .set_read_timeout(Some(VERIFY_IDLE))
            .map_err(|e| e.to_string())?;
        let uncertain = || {
            format!(
                "UnknownCommit: Could not verify the receipt for '{name}'. Check the 3DS SD card before retrying."
            )
        };
        let mut sent = 0;
        let mut chunk = [0; CHUNK];
        while sent < len {
            let n = (len - sent).min(CHUNK as u64) as usize;
            source
                .read_exact(&mut chunk[..n])
                .map_err(|_| "The source file changed or became unreadable. Review it again.")?;
            if let Err(e) = s.send.send(&mut s.socket, &chunk[..n]) {
                // A failed final write cannot prove that the receiver lost the last bytes.
                return Err(if sent + n as u64 == len {
                    uncertain()
                } else {
                    e
                });
            }
            sent += n as u64;
            on_progress(sent, len);
        }
        // Never mistake an authenticated heartbeat, malformed response or wrong
        // hash for a commit. Verification may be slow on large SD cards.
        let start = Instant::now();
        for _ in 0..=8192 {
            if start.elapsed() >= VERIFY_LIMIT {
                break;
            }
            match s.receive().map_err(|_| uncertain())?.as_slice() {
                [7] => continue,
                [0, digest @ ..] if digest == sha256 => return Ok(()),
                [status] if let Some(reason) = rejection(*status) => return Err(reason.into()),
                _ => return Err(uncertain()),
            }
        }
        Err(uncertain())
    }
}

#[cfg(test)]
pub(crate) mod mock {
    use super::super::{Direction, MAGIC};
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        io::Write,
        net::{TcpListener, TcpStream},
        thread,
    };

    pub(crate) const KEY: &str = "00000 00000 00000 00000 000000";
    pub(crate) const HOST: &str = "192.168.10.11:5002";
    #[derive(Copy, Clone)]
    pub(crate) enum Reply {
        Ok,
        Rejected(u8),
        Failed(u8),
        Lost,
        WrongDigest,
        Tampered,
        Short,
        ExcessHeartbeats,
    }

    pub(crate) fn receiver(reply: Reply) -> (Channel, thread::JoinHandle<(u8, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket.set_nodelay(true).unwrap();
            let mut salt = [0; 40];
            socket.read_exact(&mut salt[..20]).unwrap();
            assert_eq!(&salt[..4], MAGIC);
            salt[20..24].copy_from_slice(MAGIC);
            socket.write_all(&salt[20..]).unwrap();
            let mut incoming = Direction::new(&[0; 16], &salt, b"ASL1 client").unwrap();
            let mut outgoing = Direction::new(&[0; 16], &salt, b"ASL1 console").unwrap();
            assert_eq!(incoming.recv(&mut socket).unwrap(), [0]);
            outgoing.send(&mut socket, b"\0ASL1").unwrap();
            let cmd = incoming.recv(&mut socket).unwrap();
            assert_eq!(cmd[0], 10);
            let len = u64::from_be_bytes(cmd[2..10].try_into().unwrap());
            let sha = &cmd[10..42];
            let item = (cmd[1], String::from_utf8(cmd[42..].into()).unwrap());
            if let Reply::Rejected(code) = reply {
                outgoing.send(&mut socket, &[code]).unwrap();
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                return item;
            }
            outgoing.send(&mut socket, &[0]).unwrap();
            let mut received = 0;
            let mut hash = Sha256::new();
            while received < len {
                let bytes = incoming.recv(&mut socket).unwrap();
                received += bytes.len() as u64;
                hash.update(&bytes);
            }
            assert_eq!(received, len);
            assert_eq!(&hash.finalize()[..], sha);
            let mut ack = vec![0];
            ack.extend(sha);
            match reply {
                Reply::Rejected(_) => unreachable!(),
                Reply::Failed(code) => ack = vec![code],
                Reply::Lost => return item,
                Reply::WrongDigest => ack[1] ^= 1,
                Reply::Tampered => {
                    let mut wire = vec![];
                    outgoing.send(&mut wire, &ack).unwrap();
                    wire[4] ^= 1;
                    socket.write_all(&wire).unwrap();
                    return item;
                }
                Reply::Short => ack.truncate(1),
                Reply::ExcessHeartbeats => {
                    let mut wire = vec![];
                    for _ in 0..8193 {
                        outgoing.send(&mut wire, &[7]).unwrap();
                    }
                    socket.write_all(&wire).unwrap();
                    return item;
                }
                Reply::Ok => outgoing.send(&mut socket, &[7]).unwrap(),
            }
            outgoing.send(&mut socket, &ack).unwrap();
            item
        });
        (
            Channel::authenticate(TcpStream::connect(addr).unwrap(), &[0; 16]).unwrap(),
            handle,
        )
    }
}
