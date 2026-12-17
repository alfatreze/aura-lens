//! Where a library file goes on a card (D-035). This is the only place that decides it; the interface has a copy of the
//! rule (`ui/src/lib/cardDest.ts`) and both are tested against `testdata/plugins/destination-cases.json`.

use crate::platforms;

/// What is known about a file that is to be copied to a card.
#[derive(Debug, Clone, Copy, Default)]
pub struct DestRequest<'a> {
    pub hardware_id: &'a str,
    /// The platform folder of a core the user chose; used as the card spells it.
    pub core_platform: Option<&'a str>,
    /// The platform the library filed the item under.
    pub item_platform: Option<&'a str>,
    pub file_name: &'a str,
    /// A folder the user typed or picked; it wins.
    pub folder: Option<&'a str>,
}

/// The folder shared by a platform's cores on an Analogue Pocket card.
pub fn pocket_shared_folder(platform: &str) -> String {
    format!("Assets/{platform}/common")
}

/// The card-relative path for the file, or `None` when its system is unknown and no folder was given.
pub fn library_dest(r: &DestRequest<'_>) -> Option<String> {
    let name = r
        .file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(r.file_name)
        .trim();
    if name.is_empty() {
        return None;
    }
    let folder = r.folder.map(|f| f.trim().trim_matches('/')).unwrap_or("");
    if !folder.is_empty() {
        return Some(format!("{folder}/{name}"));
    }
    let given = |p: Option<&str>| -> Option<String> {
        p.map(str::trim)
            .filter(|p| !p.is_empty() && !["common", "other"].contains(p))
            .map(str::to_string)
    };
    let platform = given(r.core_platform)
        .or_else(|| given(r.item_platform).map(|p| platforms::canonical_id(&p)));
    let hardware = r.hardware_id.trim();
    match hardware {
        // A DSpico card is a Nintendo DS card: that is where an unfiled game goes.
        "dspico" => Some(format!(
            "roms/{}/{name}",
            platform.as_deref().unwrap_or("nds")
        )),
        "game_bub" | "gamebub" => platform.map(|p| format!("roms/{p}/{name}")),
        _ => platform.map(|p| format!("{}/{name}", pocket_shared_folder(&p))),
    }
}
