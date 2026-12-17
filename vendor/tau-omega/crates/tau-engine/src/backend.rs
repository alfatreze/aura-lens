//! What the code behind a plugin library does (D-039). The host knows only this contract: it scans the user's folders,
//! reads and writes the card, keeps backups and talks to the network. A backend only turns bytes into bytes and never
//! opens a file or a connection. Where things live on the card comes from the plugin's manifest.

use std::collections::{BTreeMap, BTreeSet};

use crate::variants::CardEntry;

/// Plain pixels, three bytes each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// A cover the way a backend keeps it. The host passes it back without looking inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover(pub Vec<u8>);

/// What a library's index says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardIndex {
    pub games: u32,
    /// By file hash.
    pub files: BTreeMap<String, CardEntry>,
    /// Per-game controls serialized as canonical JSON, by game ID.
    pub controls: BTreeMap<String, String>,
}

/// The library files a card holds, by name. Missing and empty files are left out.
pub type CardFiles = BTreeMap<String, Vec<u8>>;

/// Games on the card that already have a cover.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Covered {
    pub game_ids: BTreeSet<String>,
    /// Hashes of their files.
    pub files: BTreeSet<String>,
}

/// One game to send, with the file chosen for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendGame {
    pub game_id: String,
    pub title: String,
    pub details: String,
    pub model: String,
    pub sha256: String,
    pub bytes: u32,
    /// Lower-case file extension.
    pub extension: String,
    pub label: String,
    /// The core can start it from its library. Others are only copied.
    pub launchable: bool,
    /// Whether this release should be the game's default entry point (`Side 1` / primary release).
    pub is_default: bool,
    /// 1-based multi-part sequence order (`Side 1` -> `Some(1)`), if any.
    pub part_order: Option<u32>,
    pub cover: Option<Cover>,
    pub replace_cover: bool,
    pub controls_json: Option<String>,
}

/// A game file the card must hold afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardMedia {
    pub sha256: String,
    /// Relative to the card.
    pub rel_path: String,
    pub bytes: u64,
    pub title: String,
    pub copy_only: bool,
}

/// What a card's library becomes when games are sent to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Merge {
    /// Library files that change, in the order they are to be written: the one that makes the others live goes last.
    pub files: Vec<(String, Vec<u8>)>,
    pub media: Vec<CardMedia>,
    pub added: u32,
    pub updated: u32,
    pub covers_added: u32,
    /// Total games carrying per-game control mappings in the written index, when supported.
    pub controls_count: u32,
    /// Anything the user should know before agreeing.
    pub notes: Vec<String>,
}

/// What a converter made of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedFile {
    pub bytes: Vec<u8>,
    pub extension: String,
    /// `lossless`, `lossy` or `needs_review`.
    pub fidelity: String,
}

/// The code behind one plugin library.
pub trait LibraryBackend: Send + Sync {
    /// The ID of a game first seen with this file. It must not change between runs.
    fn new_game_id(&self, sha256: &str) -> String;

    /// Deterministic game ID derived from canonical base title when known, falling back to `sha256`.
    fn new_game_id_for_title(&self, _base_title: &str, sha256: &str) -> String {
        self.new_game_id(sha256)
    }

    /// Optional curated/default `details` summary for a game title.
    fn default_details(&self, _title: &str) -> Option<String> {
        None
    }

    /// The names of the files in the library folder, in writing order.
    fn library_files(&self) -> &'static [&'static str];

    /// The one of [`Self::library_files`] that lists the games.
    fn index_file(&self) -> &'static str;

    /// Largest library file that is read.
    fn max_library_bytes(&self) -> u64;

    /// Reads the index alone.
    fn read_index(&self, index: &[u8]) -> Result<CardIndex, String>;

    /// Reads the whole library, refusing anything not fully understood. This is what sending builds on.
    fn read_library(&self, files: &CardFiles) -> Result<Covered, String>;

    /// What sending these games to a card holding `old` would give. `old` is empty for a new or replaced library.
    /// `media_dir` is the manifest's.
    fn merge(&self, old: &CardFiles, games: &[SendGame], media_dir: &str) -> Result<Merge, String>;

    /// The covers a card's library holds, by game ID.
    fn card_covers(&self, files: &CardFiles) -> BTreeMap<String, Picture>;

    /// A cover made from a picture, or `None` when the picture cannot be used.
    fn cover(&self, picture: &Picture) -> Option<Cover>;

    /// How a cover looks.
    fn show_cover(&self, cover: &Cover) -> Option<Picture>;

    /// Extensions of picture files that may sit beside a game and stand for it, such as a saved screen.
    fn picture_sidecars(&self) -> &'static [&'static str];

    /// A picture found in a game's file or in a sidecar of it.
    fn picture_in(&self, bytes: &[u8], extension: &str) -> Option<Picture>;

    /// Largest file a converter is given.
    fn max_input_bytes(&self) -> u64;

    /// Runs the converter of this id from the manifest. `Ok(None)`: the file needs nothing. `None`: no such converter.
    fn convert(
        &self,
        converter: &str,
        input: &[u8],
    ) -> Option<Result<Option<ConvertedFile>, String>>;

    /// Validates and canonicalizes a per-game control mapping JSON string.
    fn validate_controls(&self, _json: &str) -> Result<String, String> {
        Err("this plugin does not support custom controls".into())
    }
}
