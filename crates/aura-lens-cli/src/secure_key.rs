//! Keep pairing keys off command lines, out of shell history and out of logs.
use std::io::{self, BufRead, IsTerminal};
use zeroize::Zeroizing;

#[cfg(unix)]
struct Terminal(rustix::termios::Termios);

#[cfg(unix)]
impl Terminal {
    fn hide() -> Result<Self, String> {
        use rustix::termios::{
            LocalModes, OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr,
        };
        let stdin = io::stdin();
        let original = tcgetattr(&stdin).map_err(|e| e.to_string())?;
        let mut hidden = original.clone();
        // Handle Ctrl-C as input so the guard always restores echo on cancellation.
        hidden
            .local_modes
            .remove(LocalModes::ECHO | LocalModes::ISIG | LocalModes::ICANON);
        hidden.special_codes[SpecialCodeIndex::VMIN] = 1;
        hidden.special_codes[SpecialCodeIndex::VTIME] = 0;
        tcsetattr(&stdin, OptionalActions::Now, &hidden).map_err(|e| e.to_string())?;
        Ok(Self(original))
    }
}
#[cfg(unix)]
impl Drop for Terminal {
    fn drop(&mut self) {
        use rustix::termios::{OptionalActions, tcsetattr};
        let _ = tcsetattr(io::stdin(), OptionalActions::Flush, &self.0);
        eprintln!();
    }
}

pub fn read() -> Result<Zeroizing<String>, String> {
    let tty = io::stdin().is_terminal();
    #[cfg(unix)]
    let _guard = tty.then(Terminal::hide).transpose()?;
    #[cfg(not(unix))]
    if tty {
        return Err("Supply the Secure Air Sync key through standard input.".into());
    }
    if tty {
        eprint!("Enter the 26-character Secure Air Sync key shown in Aura (hidden) > ");
    }
    read_key(io::stdin().lock())
}

fn read_key(input: impl BufRead) -> Result<Zeroizing<String>, String> {
    let mut key = Zeroizing::new(String::with_capacity(80));
    for byte in input.bytes().take(81) {
        match byte.map_err(|_| "Cannot read the pairing key.")? {
            b'\n' | b'\r' => break,
            3 | 4 | 27 => return Err("Pairing cancelled.".into()),
            8 | 127 => {
                key.pop();
            }
            c @ 32..=126 if key.len() < 80 => key.push(c as char),
            _ => return Err("Invalid Secure Air Sync key.".into()),
        }
    }
    if !aura_lens_ops::push::is_valid_pairing_code(&key) {
        return Err("Enter the 26-character key shown in Aura’s Secure Air Sync screen.".into());
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_grouped_key_and_never_echoes_invalid_input() {
        let key = "00000 00000 00000 00000 000000";
        let typed = format!("9\x7f{key}\r\n");
        assert_eq!(&**read_key(typed.as_bytes()).unwrap(), key);
        for bad in ["123456", "bad-secret", "abc\x03"] {
            assert!(!read_key(bad.as_bytes()).unwrap_err().contains(bad));
        }
    }
}
