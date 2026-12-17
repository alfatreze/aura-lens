//! A single user-selected FTPD endpoint, passive binary transfers. Writes are private to reviewed operations.
use super::{Entry, Result, Store, safe};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddrV4, TcpStream};
use std::time::Duration;

fn endpoint(raw: &str) -> Result<SocketAddrV4> {
    let a = raw
        .parse::<SocketAddrV4>()
        .map_err(|_| "Enter the IPv4 address and port shown by FTPD.")?;
    if !a.ip().is_private() || a.port() < 1024 {
        return Err("Use a private network address and a port above 1023.".into());
    }
    Ok(a)
}
fn connect(addr: SocketAddrV4) -> Result<TcpStream> {
    let socket = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(5)).map_err(
        |_| "Cannot reach FTPD. Check the address and keep FTPD open on the same Wi-Fi network.",
    )?;
    // Bound stalls on every control/data read and write. An active transfer
    // of a large release can legitimately take many minutes on an old 3DS.
    let timeout = Some(Duration::from_secs(30));
    socket
        .set_read_timeout(timeout)
        .and_then(|_| socket.set_write_timeout(timeout))
        .map_err(|e| e.to_string())?;
    Ok(socket)
}
fn passive_port(reply: &str) -> Result<u16> {
    let err = "Unexpected FTPD passive address.";
    let (_, part) = reply.split_once('(').ok_or(err)?;
    let (tuple, _) = part.split_once(')').ok_or(err)?;
    let nums = tuple
        .split(',')
        .map(|s| s.trim().parse::<u8>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| err)?;
    if nums.len() != 6 {
        return Err(err.into());
    }
    let port = u16::from_be_bytes([nums[4], nums[5]]);
    if port < 1024 {
        return Err(err.into());
    }
    Ok(port)
}
fn entries(bytes: Vec<u8>) -> Result<Vec<Entry>> {
    let listing = String::from_utf8(bytes).map_err(|_| "FTPD returned an invalid filename.")?;
    let mut out = vec![];
    for line in listing.lines().filter(|l| !l.is_empty()) {
        let (facts, name) = line
            .split_once(' ')
            .ok_or("FTPD must support MLSD directory listings.")?;
        let mut kind = "";
        let mut size = None;
        for fact in facts.split(';') {
            if let Some((key, value)) = fact.split_once('=') {
                if key.eq_ignore_ascii_case("type") {
                    kind = value
                }
                if key.eq_ignore_ascii_case("size") {
                    size = value.parse::<u64>().ok()
                }
            }
        }
        let dir = kind.eq_ignore_ascii_case("dir");
        if !dir && !kind.eq_ignore_ascii_case("file") {
            continue;
        }
        if name == "." || name == ".." {
            continue;
        }
        if !safe(name) {
            return Err("Unsafe filename received from FTPD.".into());
        }
        out.push(Entry {
            name: name.into(),
            dir,
            size: if dir {
                0
            } else {
                size.ok_or("FTPD did not report a file size.")?
            },
        });
    }
    Ok(out)
}

pub(crate) struct Ftp {
    socket: BufReader<TcpStream>,
    addr: SocketAddrV4,
}
impl Ftp {
    #[cfg(test)]
    pub(super) fn local_fixture(addr: SocketAddrV4) -> Self {
        assert!(addr.ip().is_loopback());
        Self {
            socket: BufReader::new(connect(addr).unwrap()),
            addr,
        }
    }
    pub fn new(address: &str) -> Result<Self> {
        let addr = endpoint(address)?;
        let mut ftp = Self {
            socket: BufReader::new(connect(addr)?),
            addr,
        };
        if ftp.reply()?.0 != 220 {
            return Err("Open FTPD on the console first.".into());
        }
        let mut status = ftp.command("USER anonymous")?.0;
        if status == 331 {
            status = ftp.command("PASS anonymous@")?.0;
        }
        if status != 230 {
            return Err("This connection requires a login. Lens only supports anonymous FTPD. Use the card reader instead.".into());
        }
        if ftp.command("TYPE I")?.0 != 200 {
            return Err("FTPD could not enable binary transfers.".into());
        }
        Ok(ftp)
    }
    fn reply(&mut self) -> Result<(u16, String)> {
        let mut first = None;
        for _ in 0..32 {
            let mut line = String::new();
            (&mut self.socket)
                .take(4096)
                .read_line(&mut line)
                .map_err(|_| "FTPD stopped responding.")?;
            if !line.ends_with('\n') {
                return Err("FTPD disconnected or timed out. Try a smaller selection.".into());
            }
            if let Some(code) = line.get(..3).and_then(|s| s.parse::<u16>().ok()) {
                let expected = *first.get_or_insert(code);
                if code == expected && line.as_bytes().get(3) != Some(&b'-') {
                    return Ok((code, line));
                }
            }
        }
        Err("Invalid FTPD response.".into())
    }
    pub(super) fn command(&mut self, cmd: &str) -> Result<(u16, String)> {
        if cmd.chars().any(char::is_control) || cmd.len() > 1024 {
            return Err("Invalid FTPD path.".into());
        }
        write!(self.socket.get_mut(), "{cmd}\r\n").map_err(|_| "Connection to FTPD lost.")?;
        self.reply()
    }
    fn channel(&mut self, cmd: &str) -> Result<TcpStream> {
        let (status, line) = self.command("PASV")?;
        if status != 227 {
            return Err("FTPD must support passive transfers.".into());
        }
        // Never connect to a different host supplied in a PASV reply.
        let data = connect(SocketAddrV4::new(*self.addr.ip(), passive_port(&line)?))?;
        let status = self.command(cmd)?.0;
        if !matches!(status, 125 | 150) {
            return Err(format!(
                "FTPD refused a transfer ({status}). Refresh and try again."
            ));
        }
        Ok(data)
    }
    pub(super) fn upload(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        let mut data = self.channel(&format!("STOR /{path}"))?;
        for chunk in bytes.chunks(65536) {
            data.write_all(chunk)
                .map_err(|_| "Upload interrupted. Check the connection.")?;
        }
        drop(data);
        if !matches!(self.reply()?.0, 226 | 250) {
            return Err("FTPD could not confirm the upload.".into());
        }
        Ok(())
    }
    // A separate short-lived session prevents a partial RETR from desynchronizing the control stream.
    pub(super) fn header(&self, path: &str) -> Result<[u8; 352]> {
        let mut ftp = Self::new(&self.addr.to_string())?;
        let mut data = ftp.channel(&format!("RETR /{path}"))?;
        let mut header = [0; 352];
        data.read_exact(&mut header)
            .map_err(|_| "Could not verify the DS game header.")?;
        Ok(header)
    }
    fn data(&mut self, cmd: &str, max: u64) -> Result<Vec<u8>> {
        let mut data = self.channel(cmd)?;
        let mut out = vec![];
        let mut buffer = [0; 32768];
        loop {
            let n = data
                .read(&mut buffer)
                .map_err(|_| "Transfer interrupted. Keep FTPD open.")?;
            if n == 0 {
                break;
            }
            if out.len() as u64 + n as u64 > max {
                return Err("Transfer exceeded its size limit.".into());
            }
            out.extend_from_slice(&buffer[..n]);
        }
        drop(data);
        if !matches!(self.reply()?.0, 226 | 250) {
            return Err("FTPD did not confirm the transfer.".into());
        }
        Ok(out)
    }
}
impl Store for Ftp {
    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        let status = self.command(&format!("CWD /{path}"))?.0;
        if status == 550 && !path.is_empty() {
            return Ok(vec![]);
        }
        if !matches!(status, 200 | 250) {
            return Err("Cannot read the console folder.".into());
        }
        entries(self.data("MLSD", 2 * 1024 * 1024)?)
    }
    fn read(&mut self, path: &str, max: u64) -> Result<Vec<u8>> {
        self.data(&format!("RETR /{path}"), max)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_host_only_and_passive_port() {
        for addr in [
            "localhost:5000",
            "127.0.0.1:5000",
            "1.2.3.4:5000",
            "192.168.1.1:80",
            "192.168.1.1:5000\r\n",
        ] {
            assert!(endpoint(addr).is_err());
        }
        assert!(endpoint("192.168.1.13:5000").is_ok());
        assert_eq!(
            passive_port("227 Entering Passive Mode (1,1,1,1,20,88)").unwrap(),
            5208
        );
        assert!(passive_port("227 (0,0,0,0,0,22)").is_err());
    }
    #[test]
    fn parses_realistic_mlsd() {
        let ls = entries(
            b"Type=cdir; .\r\ntype=dir; Nintendo 3DS\r\nType=file;Size=3; save 1.sav\r\n".to_vec(),
        )
        .unwrap();
        assert_eq!(ls.len(), 2);
        assert_eq!(ls[1].size, 3);
        assert!(entries(b"Type=file;Size=3; ../test\r\n".to_vec()).is_err());
    }
}
