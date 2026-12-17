//! Core plugin manifest (D-033, D-034): what a plugin is, which cores it belongs to and which screens it adds.
//!
//! A manifest is data only. The code behind a view ships inside Omega and is found by id; the registry of compiled-in
//! plugins is `tau-modules`. Nothing here belongs to any one core's own conventions.

use crate::device::DeviceKind;

/// Backend extension trust tier from Tau Omega Architecture v3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum ExtensionTier {
    /// Tier D: data-only declarative descriptor (Libretro `.info`-style manifest).
    Descriptor,
    /// Tier N: first-party in-workspace native Rust module (`tau-modules` / `tau-targets`).
    Native,
    /// Tier W: future plan-only WASM sandbox plugin (zero direct card writes).
    Wasm,
    /// Tier P: host-only staging processor confined to `ApprovedTempRoot`.
    StagingProcessor,
}

/// One test of a core. Text comparisons ignore case.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(tag = "kind", content = "value", rename_all = "snake_case")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum MatchClause {
    /// The core id is this word, or starts with it followed by a space, `.` or `_`.
    IdWord(String),
    /// The core id starts with this text.
    IdPrefix(String),
    /// The core's own platform or media platform; without a loaded core, any platform of the lookup.
    Platform(String),
    /// Any platform listed for the page being shown, whether or not a core is loaded.
    ListedPlatform(String),
    /// The loaded core says it keeps a library.
    LibraryCapable,
    /// The loaded core is by this author and has a playlist.
    AuthorWithPlaylist(String),
    /// The loaded core's file slots take audio Omega can put on a card.
    PlaysAudio,
}

/// A plugin belongs to a core when the device matches, some `any` clause holds and no `none` clause holds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct MatchRule {
    pub device: DeviceKind,
    pub any: Vec<MatchClause>,
    pub none: Vec<MatchClause>,
}

/// What is known about a core that was read from a card.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadedCore<'a> {
    pub platform: &'a str,
    pub media_platform: &'a str,
    pub author: &'a str,
    pub library_capable: bool,
    pub has_playlist: bool,
    pub plays_audio: bool,
}

/// The core, or just the id and platforms, being matched.
#[derive(Debug, Clone, Copy)]
pub struct MatchSubject<'a> {
    pub device: DeviceKind,
    pub core_id: &'a str,
    pub listed_platforms: &'a [&'a str],
    pub core: Option<LoadedCore<'a>>,
}

impl MatchClause {
    pub fn holds(&self, s: &MatchSubject<'_>) -> bool {
        let id = s.core_id.to_ascii_lowercase();
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        match self {
            Self::IdWord(word) => id
                .strip_prefix(&word.to_ascii_lowercase())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '.', '_'])),
            Self::IdPrefix(prefix) => id.starts_with(&prefix.to_ascii_lowercase()),
            Self::Platform(p) => match s.core {
                Some(c) => same(c.platform, p) || same(c.media_platform, p),
                None => s.listed_platforms.iter().any(|l| same(l, p)),
            },
            Self::ListedPlatform(p) => s.listed_platforms.iter().any(|l| same(l, p)),
            Self::LibraryCapable => s.core.is_some_and(|c| c.library_capable),
            Self::AuthorWithPlaylist(a) => {
                s.core.is_some_and(|c| c.has_playlist && same(c.author, a))
            }
            Self::PlaysAudio => s.core.is_some_and(|c| c.plays_audio),
        }
    }
}

impl MatchRule {
    pub fn matches(&self, s: &MatchSubject<'_>) -> bool {
        self.device == s.device
            && self.any.iter().any(|c| c.holds(s))
            && !self.none.iter().any(|c| c.holds(s))
    }
}

/// What must be present for a view to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum ViewNeed {
    Nothing,
    Card,
    MatchingCore,
}

/// One screen a plugin ships. The interface maps the id to a component.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ViewManifest {
    pub id: String,
    pub label: String,
    pub needs: ViewNeed,
    /// Tab position on a core page; lower is further left, and all sit before `Files`.
    pub order: u32,
    /// Opened first on a matching core page.
    pub default_tab: bool,
    /// Also offered on the platform page.
    pub on_platform_page: bool,
}

/// Where a section can appear (D-034).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SectionPlacement {
    CorePage,
    MainMenu,
    Both,
}

/// A named group of views that is placed as one: tabs on the core page, a main-menu entry, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SectionManifest {
    pub id: String,
    pub label: String,
    /// Phosphor icon name.
    pub icon: String,
    pub order: u32,
    pub views: Vec<String>,
    pub default_placement: SectionPlacement,
    /// False for a section that has no core page behind it.
    pub core_page: bool,
}

/// A file type a plugin's library accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct FormatManifest {
    /// Lower case, without the dot.
    pub extension: String,
    pub label: String,
    /// The core can start it from its own library.
    pub launchable: bool,
}

/// A conversion Omega offers for a plugin's files (D-036). The converter itself is found by id.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ConverterManifest {
    pub id: String,
    pub from: String,
    pub to: String,
    /// `lossless`, `lossy` or `needs_review`.
    pub fidelity: String,
    pub default_on: bool,
    pub summary: String,
}

/// Limits a core documents for its playlists but does not state in its own files.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PlaylistLimits {
    /// Compared without case.
    pub core_id: String,
    pub max_tracks: u32,
    /// Largest playlist file read, in bytes.
    pub max_bytes: u32,
    /// Longest playlist name remembered, unless the playlist is named in `list_file`.
    pub name_limit: u8,
    pub list_file: String,
}

/// A library of games that the plugin keeps and publishes to its core.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibraryManifest {
    /// Folder names that mean this system in the user's own folders, besides the system's own.
    pub folder_names: Vec<String>,
    /// A short name for these games, as in "Spectrum games".
    pub title: String,
    /// The view, among the plugin's own, that shows the library.
    pub view: String,
    /// Card folder that exists when the core is installed.
    pub core_folder: String,
    /// Files in `core_dir` the core cannot run without and Omega does not supply.
    pub needed_files: Vec<String>,
    /// A copy beside the library would never show, so sending these games from Library goes through the library.
    pub takes_library_sends: bool,
    /// Platform id of the library files it takes from the user's sources.
    pub platform: String,
    /// Card folder holding the files the core reads its library from.
    pub core_dir: String,
    /// Card folder the games are copied under.
    pub media_dir: String,
    /// Best first: this order ranks the files of a game.
    pub formats: Vec<FormatManifest>,
    pub converters: Vec<ConverterManifest>,
    /// Schema id for per-game control mappings edited in the UI and passed as opaque JSON.
    #[cfg_attr(feature = "serde", serde(default))]
    pub controls_schema: Option<String>,
}

/// An online service a plugin names. Omega makes every request; the plugin's code only builds and reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ProviderManifest {
    pub id: String,
    pub name: String,
    /// The only hosts this provider may be asked at.
    pub hosts: Vec<String>,
    /// Shortest time between two requests.
    pub min_interval_ms: u32,
    /// What leaves the computer, shown before it can be turned on.
    pub notice: String,
    /// Shown wherever its data is.
    pub attribution: String,
}

/// Everything Omega knows about one plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tier: ExtensionTier,
    pub matches: Vec<MatchRule>,
    pub views: Vec<ViewManifest>,
    pub sections: Vec<SectionManifest>,
    pub library: Option<LibraryManifest>,
    /// Applies only to a core for which no other matching plugin offers any of the same sections.
    #[cfg_attr(feature = "serde", serde(default))]
    pub fallback: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub playlist_limits: Vec<PlaylistLimits>,
    /// Online services the plugin can ask about its files. All are off until the user turns them on.
    #[cfg_attr(feature = "serde", serde(default))]
    pub providers: Vec<ProviderManifest>,
}

impl PluginManifest {
    pub fn matches(&self, s: &MatchSubject<'_>) -> bool {
        self.matches.iter().any(|r| r.matches(s))
    }
}
