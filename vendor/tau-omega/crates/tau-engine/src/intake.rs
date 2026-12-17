//! Taking in a mixed folder (D-042): which group a file belongs to and why, and what the user may do with it. Pure:
//! the resolver in [`crate::filetypes`] decides systems; this only says how sure it is.

use crate::filetypes::{Basis, LeftOut, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum Group {
    Certain,
    Likely,
    NeedsYou,
    AlreadyHave,
    SystemFile,
    /// A `.cue`, `.gdi` or `.m3u` and the files it names: kept together.
    Disc,
    Other,
}

impl Group {
    /// Ticked when the review opens.
    pub fn ticked(self) -> bool {
        matches!(self, Self::Certain | Self::Likely)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum Why {
    /// The user said so, now or in an earlier import.
    Chosen,
    Database,
    Contents,
    Folder,
    Ending,
    ZipContents,
    NoSystem,
    /// The folder or name says one system, what is inside says another.
    Disagrees,
    Duplicate,
    SystemFile,
    DiscSet,
    /// Goes with a game: its save or picture.
    Companion,
    Document,
    Audio,
    Unused,
    ZipNoGame,
}

/// One file an import looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct Found {
    pub id: u32,
    /// Full path of the file.
    pub path: String,
    /// The path as it is judged: from the chosen folder's own name down.
    pub rel: String,
    /// The chosen folder it was found in; none for a file picked by itself.
    pub root: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub modified: i64,
    pub system: Option<String>,
    pub group: Group,
    pub why: Why,
    /// The other system for a disagreement; where the same contents already are for a duplicate.
    pub detail: Option<String>,
    /// The game this file goes with, or the disc file that names it.
    pub with: Option<u32>,
}

/// What to do with a ticked file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum Handling {
    Copy,
    /// Copy, check, then remove the original.
    Move,
    /// Leave it where it is and make the chosen folder a library folder.
    Link,
}

/// The user's say about one ticked file. Files without one stay behind.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct Decision {
    pub id: u32,
    pub handling: Handling,
    /// A system the user picked, over what was found.
    pub system: Option<String>,
}

/// Where copied and moved games go.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(tag = "kind", content = "value", rename_all = "snake_case")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum Destination {
    /// A library folder there already is, by its id.
    Library(String),
    /// A new, empty folder.
    NewFolder(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct Step {
    pub id: u32,
    pub from: String,
    pub handling: Handling,
    pub system: Option<String>,
    /// The path inside the library folder it ends up in (the destination's, or for a link the chosen folder).
    pub to: String,
    /// The chosen folder being linked.
    pub root: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Given a number because another file has its name.
    pub renamed: bool,
    /// The same contents are there already, so nothing is written.
    pub already: bool,
    /// The system has to be remembered as the user's, since the new place would not say it.
    pub remember: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct Refusal {
    pub id: u32,
    pub path: String,
    pub reason: String,
}

/// Files of a linked folder the user did not take, kept out of its list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct KeptOut {
    pub root: String,
    pub rel_path: String,
}

/// Exactly what an import will do. The token changes if anything in it does (D-004).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ImportPlan {
    pub token: String,
    pub destination: Option<Destination>,
    /// The full path of the destination folder.
    pub folder: Option<String>,
    pub steps: Vec<Step>,
    pub refused: Vec<Refusal>,
    pub kept_out: Vec<KeptOut>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_to_write: u64,
}

/// Everything known about one file that bears on its group.
#[derive(Debug, Clone, Default)]
pub struct Seen<'a> {
    pub verdict: Verdict,
    pub left_out: Option<LeftOut>,
    /// The system its first bytes name.
    pub header: Option<&'a str>,
    /// A ZIP: the one system its contents point to.
    pub zip: bool,
    pub zip_system: Option<&'a str>,
    pub system_file: bool,
}

pub fn classify(seen: &Seen) -> (Group, Why) {
    if seen.system_file {
        return (Group::SystemFile, Why::SystemFile);
    }
    if let Some(reason) = seen.left_out {
        let why = match reason {
            LeftOut::Document => Why::Document,
            LeftOut::Audio => Why::Audio,
            LeftOut::Unused => Why::Unused,
            LeftOut::NoGameInZip => Why::ZipNoGame,
        };
        return (Group::Other, why);
    }
    let Some(system) = seen.verdict.system.as_deref() else {
        return (Group::NeedsYou, Why::NoSystem);
    };
    match seen.verdict.basis {
        Some(Basis::Choice) => (Group::Certain, Why::Chosen),
        Some(Basis::Database) => (Group::Certain, Why::Database),
        Some(Basis::Contents) => (Group::Certain, Why::Contents),
        Some(Basis::Archive) => (Group::Likely, Why::ZipContents),
        basis => {
            let why = if basis == Some(Basis::Folder) {
                Why::Folder
            } else {
                Why::Ending
            };
            if seen.header.is_some_and(|h| h != system) {
                (Group::NeedsYou, Why::Disagrees)
            } else if seen.header.is_some() {
                (Group::Certain, Why::Contents)
            } else if seen.zip && seen.zip_system != Some(system) && system != "arcade" {
                // Only the folder speaks for what is packed in it.
                match seen.zip_system {
                    Some(_) => (Group::NeedsYou, Why::Disagrees),
                    None => (Group::NeedsYou, Why::NoSystem),
                }
            } else {
                (Group::Likely, why)
            }
        }
    }
}

/// The files a `.cue`, `.gdi` or `.m3u` names, as written.
pub fn disc_references(extension: &str, text: &str) -> Vec<String> {
    let quoted = |line: &str| line.split('"').nth(1).map(str::to_string);
    text.lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .filter_map(|line| match extension {
            "cue" => line
                .get(..5)
                .is_some_and(|w| w.eq_ignore_ascii_case("file "))
                .then(|| {
                    quoted(line).or_else(|| line.split_whitespace().nth(1).map(str::to_string))
                })
                .flatten(),
            // `track start type sector-size name offset`
            "gdi" => (line.split_whitespace().count() >= 6)
                .then(|| {
                    quoted(line).or_else(|| line.split_whitespace().nth(4).map(str::to_string))
                })
                .flatten(),
            "m3u" => (!line.is_empty() && !line.starts_with('#')).then(|| line.to_string()),
            _ => None,
        })
        .map(|name| name.replace('\\', "/"))
        .filter(|name| !name.is_empty())
        .collect()
}

/// What goes along with a game of the same name beside it.
pub fn is_companion_type(extension: &str) -> bool {
    matches!(
        extension,
        "sav" | "srm" | "sta" | "state" | "rtc" | "eep" | "fla" | "scr" | "png" | "jpg" | "jpeg"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filetypes::{Catalog, Choices, Evidence, extension_of};

    fn group(rel: &str, header: Option<&str>, inside: Option<&[&str]>) -> (Group, Why) {
        let catalog = Catalog::builtin();
        let names: Option<Vec<String>> = inside.map(|n| n.iter().map(|s| s.to_string()).collect());
        let verdict = catalog.resolve_with(
            rel,
            &Evidence {
                header,
                inside: names.as_deref(),
                ..Evidence::default()
            },
            &Choices::default(),
        );
        let zip_system = names.as_deref().and_then(|n| catalog.from_archive(n));
        classify(&Seen {
            left_out: catalog.left_out(rel, &verdict, names.as_deref()),
            header,
            zip: extension_of(rel) == "zip",
            zip_system: zip_system.as_deref(),
            system_file: crate::filetypes::is_system_file(rel),
            verdict,
        })
    }

    #[test]
    fn files_are_grouped_by_how_sure_omega_is() {
        use {Group::*, Why::*};
        assert_eq!(group("x/a.nes", None, None), (Likely, Ending));
        assert_eq!(group("x/a.nes", Some("nes"), None), (Certain, Contents));
        assert_eq!(group("gba/a.nes", Some("gb"), None), (NeedsYou, Disagrees));
        assert_eq!(group("x/a.bin", Some("genesis"), None), (Certain, Contents));
        assert_eq!(group("psx/a.bin", None, None), (Likely, Folder));
        assert_eq!(group("x/a.bin", None, None), (NeedsYou, NoSystem));
        assert_eq!(
            group("x/a.zip", None, Some(&["g.sfc"])),
            (Likely, ZipContents)
        );
        assert_eq!(
            group("snes/a.zip", None, Some(&["g.sfc"])),
            (Likely, Folder)
        );
        assert_eq!(
            group("snes/a.zip", None, Some(&["g.nes"])),
            (NeedsYou, Disagrees)
        );
        assert_eq!(
            group("snes/a.zip", None, Some(&["g.xyz"])),
            (NeedsYou, NoSystem)
        );
        assert_eq!(
            group("arcade/a.zip", None, Some(&["p.6e"])),
            (Likely, Folder)
        );
        assert_eq!(
            group("snes/a.zip", None, Some(&["m.pdf"])),
            (Other, ZipNoGame)
        );
        assert_eq!(group("x/a.docx", None, None), (Other, Unused));
        assert_eq!(group("x/a.pdf", None, None), (Other, Document));
        assert_eq!(group("x/a.mp3", None, None), (Other, Audio));
        assert_eq!(
            group("bios/a.bin", None, None),
            (Group::SystemFile, Why::SystemFile)
        );
    }

    #[test]
    fn disc_files_name_their_parts() {
        assert_eq!(
            disc_references(
                "cue",
                "\u{feff}FILE \"A (Track 1).bin\" BINARY\n  TRACK 01\nfile b.bin BINARY"
            ),
            ["A (Track 1).bin", "b.bin"]
        );
        assert_eq!(
            disc_references(
                "gdi",
                "3\n1 0 4 2352 track01.bin 0\n2 600 0 2352 \"track 02.raw\" 0\n"
            ),
            ["track01.bin", "track 02.raw"]
        );
        assert_eq!(
            disc_references("m3u", "#EXTM3U\nDisc 1.cue\n\ndir\\Disc 2.cue\n"),
            ["Disc 1.cue", "dir/Disc 2.cue"]
        );
    }
}
