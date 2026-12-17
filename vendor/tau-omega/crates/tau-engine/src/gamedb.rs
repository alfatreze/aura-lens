//! Game databases (D-041): which published lists exist for which system, how their records are read and how a match
//! is judged. The lists are `libretro-database`'s copies of No-Intro and TOSEC. Pure: text and fingerprints in,
//! answers out. Downloading is the host's, and nothing about the user's files is ever sent.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DbSet {
    NoIntro,
    Tosec,
}

impl DbSet {
    /// The folder the set lives in, under `metadat/`.
    pub fn folder(self) -> &'static str {
        match self {
            Self::NoIntro => "no-intro",
            Self::Tosec => "tosec",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NoIntro => "No-Intro",
            Self::Tosec => "TOSEC",
        }
    }
}

/// One published list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DbFile {
    pub system: &'static str,
    pub set: DbSet,
    /// The file name without `.dat`.
    pub name: &'static str,
    /// Size when last looked at (2026-12-03), to tell the user what a download costs.
    pub approx_kb: u32,
}

const fn ni(system: &'static str, name: &'static str, approx_kb: u32) -> DbFile {
    DbFile {
        system,
        set: DbSet::NoIntro,
        name,
        approx_kb,
    }
}

const fn tosec(system: &'static str, name: &'static str, approx_kb: u32) -> DbFile {
    DbFile {
        system,
        set: DbSet::Tosec,
        name,
        approx_kb,
    }
}

pub const FILES: &[DbFile] = &[
    ni("gb", "Nintendo - Game Boy", 531),
    ni("gbc", "Nintendo - Game Boy Color", 676),
    ni("gba", "Nintendo - Game Boy Advance", 1021),
    ni("nds", "Nintendo - Nintendo DS", 2325),
    ni("nds", "Nintendo - Nintendo DSi", 254),
    ni("virtualboy", "Nintendo - Virtual Boy", 16),
    ni("poke_mini", "Nintendo - Pokemon Mini", 12),
    ni("gg", "Sega - Game Gear", 144),
    ni("lynx", "Atari - Lynx", 150),
    ni("ngp", "SNK - Neo Geo Pocket", 3),
    ni("ngpc", "SNK - Neo Geo Pocket Color", 30),
    ni("wonderswan", "Bandai - WonderSwan", 55),
    ni("wonderswan", "Bandai - WonderSwan Color", 59),
    ni("arduboy", "Arduboy Inc - Arduboy", 107),
    ni("supervision", "Watara - Supervision", 16),
    ni("gamecom", "Tiger - Game.com", 5),
    ni("psp", "Sony - PlayStation Portable", 1227),
    ni("3ds", "Nintendo - Nintendo 3DS", 672),
    ni("nes", "Nintendo - Nintendo Entertainment System", 3231),
    ni("fds", "Nintendo - Family Computer Disk System", 186),
    ni(
        "snes",
        "Nintendo - Super Nintendo Entertainment System",
        881,
    ),
    ni("n64", "Nintendo - Nintendo 64", 598),
    ni("sg1000", "Sega - SG-1000", 49),
    ni("sms", "Sega - Master System - Mark III", 260),
    ni("genesis", "Sega - Mega Drive - Genesis", 785),
    ni("32x", "Sega - 32X", 21),
    ni("pce", "NEC - PC Engine - TurboGrafx 16", 112),
    ni("sgx", "NEC - PC Engine SuperGrafx", 1),
    ni("2600", "Atari - 2600", 189),
    ni("5200", "Atari - 5200", 35),
    ni("7800", "Atari - 7800", 78),
    ni("jaguar", "Atari - Jaguar", 107),
    ni("coleco", "Coleco - ColecoVision", 38),
    ni("intv", "Mattel - Intellivision", 56),
    ni("vectrex", "GCE - Vectrex", 10),
    ni("odyssey2", "Magnavox - Odyssey2", 29),
    ni("channel_f", "Fairchild - Channel F", 7),
    ni("avision", "Entex - Adventure Vision", 1),
    ni("studio2", "RCA - Studio II", 4),
    ni("arcadia", "Emerson - Arcadia 2001", 10),
    ni("creativision", "VTech - CreatiVision", 8),
    ni("scv", "Epoch - Super Cassette Vision", 8),
    ni("pv1000", "Casio - PV-1000", 3),
    ni("amiga", "Commodore - Amiga", 764),
    ni("c64", "Commodore - 64", 786),
    ni("vic20", "Commodore - VIC-20", 54),
    ni("c16", "Commodore - Plus-4", 1),
    ni("atarist", "Atari - ST", 85),
    ni("atari800", "Atari - 8-bit Family", 9),
    ni("msx", "Microsoft - MSX", 188),
    ni("msx2", "Microsoft - MSX2", 44),
    ni("zxspectrum", "Sinclair - ZX Spectrum +3", 29),
    ni("x68000", "Sharp - X68000", 1),
    tosec("zxspectrum", "Sinclair - ZX Spectrum", 19841),
    tosec("amstrad", "Amstrad - CPC", 1377),
    tosec("apple2", "Apple - II", 2870),
    tosec("2600", "Atari - 2600", 234),
    tosec("5200", "Atari - 5200", 56),
    tosec("7800", "Atari - 7800", 34),
    tosec("atari800", "Atari - 8-bit Family", 2753),
    tosec("jaguar", "Atari - Jaguar", 58),
    tosec("lynx", "Atari - Lynx", 68),
    tosec("atarist", "Atari - ST", 3618),
    tosec("amiga", "Commodore - Amiga", 13334),
    tosec("intv", "Mattel - Intellivision", 64),
    tosec("pc88", "NEC - PC-88", 1110),
    tosec("pc98", "NEC - PC-98", 1536),
    tosec("gb", "Nintendo - Game Boy", 1030),
    tosec("gbc", "Nintendo - Game Boy Color", 642),
    tosec("gba", "Nintendo - Game Boy Advance", 92),
    tosec("nes", "Nintendo - Nintendo Entertainment System", 3485),
    tosec(
        "snes",
        "Nintendo - Super Nintendo Entertainment System",
        1000,
    ),
    tosec("32x", "Sega - 32X", 28),
    tosec("gg", "Sega - Game Gear", 191),
    tosec("sms", "Sega - Master System - Mark III", 223),
    tosec("genesis", "Sega - Mega Drive - Genesis", 1840),
    tosec("sg1000", "Sega - SG-1000", 53),
    tosec("x68000", "Sharp - X68000", 831),
    tosec("svi", "Spectravideo - SVI-318 - SVI-328", 66),
];

pub fn files_for(system: &str) -> impl Iterator<Item = &'static DbFile> + '_ {
    FILES.iter().filter(move |f| f.system == system)
}

/// What a list identifies a file by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fingerprint {
    pub bytes: u64,
    pub crc32: u32,
}

/// A record whose fingerprint is one asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub fingerprint: Fingerprint,
    pub title: String,
    pub rom_name: String,
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Open,
    Close,
    Word(&'a str),
}

fn tokens(text: &str) -> impl Iterator<Item = Token<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let (token, used) = match first {
            '(' => (Token::Open, 1),
            ')' => (Token::Close, 1),
            // A quoted value may hold spaces and brackets. An unfinished one ends the file.
            '"' => {
                let end = rest[1..].find('"')?;
                (Token::Word(&rest[1..=end]), end + 2)
            }
            _ => {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '(' || c == ')')
                    .unwrap_or(rest.len());
                (Token::Word(&rest[..end]), end)
            }
        };
        rest = &rest[used..];
        Some(token)
    })
}

/// The `key value` pairs of a block, calling `nested` for blocks inside it. The opening bracket is already read.
fn block<'a>(
    tokens: &mut impl Iterator<Item = Token<'a>>,
    mut nested: impl FnMut(&'a str, BTreeMap<&'a str, &'a str>),
) -> BTreeMap<&'a str, &'a str> {
    let mut pairs = BTreeMap::new();
    let mut key = None;
    while let Some(token) = tokens.next() {
        match token {
            Token::Close => break,
            Token::Word(word) => match key.take() {
                Some(name) => {
                    pairs.insert(name, word);
                }
                None => key = Some(word),
            },
            Token::Open => {
                let mut inner = BTreeMap::new();
                let mut name = None;
                let mut depth = 0u32;
                for token in tokens.by_ref() {
                    match token {
                        Token::Open => depth += 1,
                        Token::Close if depth == 0 => break,
                        Token::Close => depth -= 1,
                        Token::Word(word) if depth == 0 => match name.take() {
                            Some(n) => {
                                inner.insert(n, word);
                            }
                            None => name = Some(word),
                        },
                        Token::Word(_) => {}
                    }
                }
                nested(key.take().unwrap_or_default(), inner);
            }
        }
    }
    pairs
}

/// The records of a list (clrmamepro text) whose fingerprint is in `wanted`. Only those are kept, so a large list
/// costs little memory.
pub fn find(text: &str, wanted: &BTreeSet<Fingerprint>) -> Vec<Hit> {
    let mut tokens = tokens(text);
    let mut hits = Vec::new();
    let mut kind = "";
    while let Some(token) = tokens.next() {
        match token {
            Token::Word(word) => kind = word,
            Token::Open => {
                let mut roms = Vec::new();
                let pairs = block(&mut tokens, |name, inner| {
                    if name == "rom" {
                        roms.push(inner);
                    }
                });
                if kind != "game" {
                    continue;
                }
                for rom in roms {
                    let fingerprint = rom
                        .get("size")
                        .and_then(|s| s.parse().ok())
                        .zip(rom.get("crc").and_then(|c| u32::from_str_radix(c, 16).ok()))
                        .map(|(bytes, crc32)| Fingerprint { bytes, crc32 });
                    let Some(fingerprint) = fingerprint.filter(|f| wanted.contains(f)) else {
                        continue;
                    };
                    let rom_name = rom.get("name").copied().unwrap_or_default();
                    let title = pairs.get("name").copied().unwrap_or(rom_name);
                    // TOSEC names a game plainly and tells its releases apart in the file name.
                    let title = rom_name
                        .rsplit_once('.')
                        .map(|(stem, _)| stem)
                        .filter(|stem| stem.starts_with(title))
                        .unwrap_or(title);
                    hits.push(Hit {
                        fingerprint,
                        title: title.to_string(),
                        rom_name: rom_name.to_string(),
                    });
                }
            }
            Token::Close => {}
        }
    }
    hits
}

/// The system a file's matches point to: the one it is already filed under if that is among them, else the only one.
/// `None` when several others claim it.
pub fn decide<'a>(matched: &BTreeSet<&'a str>, current: Option<&str>) -> Option<&'a str> {
    if let Some(kept) = matched.iter().find(|s| Some(**s) == current) {
        return Some(kept);
    }
    let mut systems = matched.iter();
    systems.next().filter(|_| systems.next().is_none()).copied()
}

/// What a list said about one of the user's files, with what the file looked like then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub system: String,
    pub title: String,
    pub rom_name: String,
    /// The label of the set the record is in.
    pub set: String,
    pub bytes: u64,
    pub modified: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platforms;

    const LIST: &str = r#"clrmamepro (
	name "Amstrad - CPC"
	version "x"
)

game (
	name "180"
	releaseyear "1986"
	rom ( name "180 (1986)(Mastertronic).dsk" size 194816 crc 7425F9AF md5 AA sha1 BB )
)
game (
	name "Jet (Pac) (World)"
	region "World"
	rom ( name "Jet (Pac) (World).tap" size 10 crc 0000000A serial "X" )
	rom ( name unquoted.tap size 11 crc 0000000B )
)
"#;

    fn print(bytes: u64, crc32: u32) -> Fingerprint {
        Fingerprint { bytes, crc32 }
    }

    #[test]
    fn only_records_with_a_wanted_size_and_checksum_are_found() {
        let wanted = [
            print(194_816, 0x7425_F9AF),
            print(10, 0x0A),
            print(11, 0x0A),
        ]
        .into_iter()
        .collect();
        let hits = find(LIST, &wanted);
        let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, ["180 (1986)(Mastertronic)", "Jet (Pac) (World)"]);
        assert_eq!(hits[1].rom_name, "Jet (Pac) (World).tap");
    }

    #[test]
    fn a_broken_list_finds_nothing_and_ends() {
        let wanted = [print(10, 0x0A)].into_iter().collect();
        for text in ["", "game (", "game ( name \"x", ")))", "<html></html>"] {
            assert!(find(text, &wanted).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_match_in_several_other_systems_decides_nothing() {
        let two: BTreeSet<&str> = ["gb", "gbc"].into();
        assert_eq!(decide(&two, Some("gbc")), Some("gbc"));
        assert_eq!(decide(&two, Some("nes")), None);
        assert_eq!(decide(&two, None), None);
        assert_eq!(decide(&["msx"].into(), Some("zxspectrum")), Some("msx"));
        assert_eq!(decide(&BTreeSet::new(), None), None);
    }

    #[test]
    fn every_list_belongs_to_a_known_system() {
        for f in FILES {
            assert_eq!(
                platforms::find(f.system).map(|p| p.id),
                Some(f.system),
                "{}",
                f.name
            );
        }
    }
}
