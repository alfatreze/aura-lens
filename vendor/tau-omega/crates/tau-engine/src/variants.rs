//! A plugin's library of games and the files behind each (D-036, D-038): which game a newly seen file belongs to, and
//! which file of a game is sent to a card. Nothing here knows a format or a core; the plugin supplies both.

use std::collections::{BTreeMap, BTreeSet};

use crate::library_source::VaultItemRecord;
use crate::plugin::FormatManifest;

/// A game the plugin keeps. Its id is permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PluginGame {
    pub game_id: String,
    pub title: String,
    /// Files with this key join this game.
    pub group_key: String,
    pub details: String,
    pub model: String,
    /// The user's own choice of file; empty means Omega picks.
    pub preferred_sha256: Option<String>,
    /// Per-game control mapping serialized as canonical JSON, when set in Omega.
    pub controls_json: Option<String>,
}

/// One file of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PluginRelease {
    pub sha256: String,
    pub game_id: String,
    pub source_id: String,
    pub rel_path: String,
    pub format: String,
    pub label: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// A file Omega made from another one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PluginConversion {
    pub output_sha256: String,
    pub input_sha256: String,
    pub converter_id: String,
    pub fidelity: String,
    pub created_at_unix: i64,
}

/// What a card's library already says about a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardEntry {
    pub game_id: String,
    pub title: String,
    pub model: String,
    /// The card's library starts this file for its game.
    pub is_default: bool,
    pub details: String,
    pub card_rel_path: String,
    pub format: String,
    pub label: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginLibrary {
    pub games: Vec<PluginGame>,
    pub releases: Vec<PluginRelease>,
    pub conversions: Vec<PluginConversion>,
}

/// What a scan of the library sources adds or moves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryChanges {
    pub new_games: Vec<PluginGame>,
    /// Existing games whose title or grouping key changed (for example, consolidating multi-part releases).
    pub updated_games: Vec<PluginGame>,
    /// `(removed_game_id, surviving_game_id)` pairs when split-part entries consolidate into one game.
    pub merged_games: Vec<(String, String)>,
    /// New files, and known files now found somewhere else.
    pub releases: Vec<PluginRelease>,
    /// Files of this kind that have not been identified yet, so cannot be listed.
    pub unidentified: u32,
}

/// Multi-side, multi-tape, multi-part, or multi-disk marker extracted from a release name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartInfo {
    pub base_title: String,
    pub kind: &'static str,
    pub part_label: String,
    pub order: u32,
}

fn parse_part_value(tokens: &[String]) -> Option<(String, u32)> {
    if tokens.is_empty() {
        return None;
    }
    let valid_trail = tokens.len() == 1
        || (tokens.len() == 3
            && tokens[1].eq_ignore_ascii_case("of")
            && (tokens[2].chars().all(|c| c.is_ascii_digit())
                || (tokens[2].len() == 1 && tokens[2].chars().all(|c| c.is_ascii_alphabetic()))));
    if !valid_trail {
        return None;
    }
    let val = tokens[0].trim();
    if let Ok(num) = val.parse::<u32>()
        && (1..=99).contains(&num)
    {
        return Some((num.to_string(), num));
    }
    if val.len() == 1 {
        let ch = val.chars().next()?;
        if ch.is_ascii_alphabetic() {
            let up = ch.to_ascii_uppercase();
            let order = (up as u32) - ('A' as u32) + 1;
            return Some((up.to_string(), order));
        }
    }
    None
}

fn canonical_part_kind(word: &str) -> Option<&'static str> {
    if word.eq_ignore_ascii_case("side") {
        Some("Side")
    } else if word.eq_ignore_ascii_case("tape") {
        Some("Tape")
    } else if word.eq_ignore_ascii_case("part") {
        Some("Part")
    } else if word.eq_ignore_ascii_case("disk") || word.eq_ignore_ascii_case("disc") {
        Some("Disk")
    } else {
        None
    }
}

fn parse_part_tag(tag: &str) -> Option<(&'static str, String, u32)> {
    let cleaned: String = tag
        .chars()
        .map(|c| match c {
            '_' | '-' => ' ',
            _ => c,
        })
        .collect();
    let tokens: Vec<String> = cleaned.split_whitespace().map(str::to_string).collect();
    if tokens.is_empty() {
        return None;
    }
    if let Some(kind) = canonical_part_kind(&tokens[0]) {
        let (part_label, order) = parse_part_value(&tokens[1..])?;
        return Some((kind, part_label, order));
    }
    // Glued forms such as `Side1`, `SideB`, `Tape2`, `Disk1` (single token, optionally `of N`).
    let first = &tokens[0];
    let prefix_len = 4usize;
    if first.len() > prefix_len
        && first.is_char_boundary(prefix_len)
        && let Some(kind) = canonical_part_kind(&first[..prefix_len])
    {
        let rest = &first[prefix_len..];
        // Only allow glued single letter on `SideA`/`SideB` etc. or digits on any kind (`Side1`, `Disk2`).
        let glued_ok = rest.chars().all(|c| c.is_ascii_digit())
            || (kind == "Side" && rest.len() == 1 && rest.chars().all(|c| c.is_ascii_alphabetic()));
        if glued_ok {
            let mut vtokens = vec![rest.to_string()];
            vtokens.extend(tokens[1..].iter().cloned());
            if let Some((part_label, order)) = parse_part_value(&vtokens) {
                return Some((kind, part_label, order));
            }
        }
    }
    None
}

/// Detects a trailing multi-side / multi-tape / multi-part / multi-disk marker on a title string
/// such as `Dynamite Dan - Side 1`, `Game_Tape_B`, or `chase-h-q-side2`.
pub fn parse_part_marker(text: &str) -> Option<PartInfo> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut best: Option<(usize, &'static str, String, u32)> = None;
    for (idx, _) in trimmed.char_indices() {
        let prev_sep = idx > 0
            && matches!(
                bytes[idx - 1],
                b' ' | b'\t' | b'-' | b'_' | b',' | b'(' | b'['
            );
        if !prev_sep {
            continue;
        }
        let tail = trimmed[idx..].trim();
        if let Some((kind, part_label, order)) = parse_part_tag(tail) {
            best = Some((idx, kind, part_label, order));
        }
    }
    let (split_at, kind, part_label, order) = best?;
    let base_title = trimmed[..split_at]
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | ','))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if base_title.is_empty() {
        return None;
    }
    Some(PartInfo {
        base_title,
        kind,
        part_label,
        order,
    })
}

/// Formats a concise release label for one part of a multi-side/tape game (e.g. `Side 1 (TZX)`).
pub fn format_part_label(part: &PartInfo, ext: &str) -> String {
    let ext_upper = ext.trim().to_ascii_uppercase();
    if ext_upper.is_empty() {
        format!("{} {}", part.kind, part.part_label)
    } else {
        format!("{} {} ({ext_upper})", part.kind, part.part_label)
    }
}

/// Splits a file stem into base title, remaining bracketed tags, and any detected multi-part marker.
pub fn split_title_and_part(file_stem: &str) -> (String, Vec<String>, Option<PartInfo>) {
    let (title, mut tags) = split_title(file_stem);
    let mut part: Option<PartInfo> = None;
    if let Some(pos) = tags.iter().position(|t| parse_part_tag(t).is_some()) {
        let tag = tags.remove(pos);
        if let Some((kind, part_label, order)) = parse_part_tag(&tag) {
            part = Some(PartInfo {
                base_title: title.clone(),
                kind,
                part_label,
                order,
            });
        }
    } else if let Some(parsed) = parse_part_marker(&title) {
        let base_title = parsed.base_title.clone();
        part = Some(parsed);
        return (base_title, tags, part);
    }
    (title, tags, part)
}

/// Extracts the 1-based side/tape/part/disk order from a file path if it carries a part marker.
pub fn release_part_order(rel_path: &str) -> Option<u32> {
    let (stem, _) = split_name(rel_path);
    split_title_and_part(stem).2.map(|p| p.order)
}

/// The title and the bracketed notes of a file name: `Manic Miner (1983)(Bug-Byte)[a]` gives `Manic Miner` and
/// `1983`, `Bug-Byte`, `a`.
pub fn split_title(file_stem: &str) -> (String, Vec<String>) {
    let mut title = String::new();
    let mut tags = Vec::new();
    let mut tag = String::new();
    let mut depth = 0u32;
    for c in file_stem.chars() {
        match c {
            '(' | '[' => {
                if depth == 0 {
                    tag.clear();
                }
                depth += 1;
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 && !tag.trim().is_empty() {
                    tags.push(tag.trim().to_string());
                }
            }
            _ if depth > 0 => tag.push(c),
            '_' => title.push(' '),
            c => title.push(c),
        }
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        (file_stem.trim().to_string(), tags)
    } else {
        (title, tags)
    }
}

/// What an online provider knows about one file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GameFacts {
    pub title: String,
    pub year: Option<u16>,
    pub publisher: Option<String>,
    pub genre: Option<String>,
    pub model: Option<String>,
}

/// A game's name must fit the card's index.
const TITLE_BYTES: usize = 255;

fn tidy(text: &str) -> String {
    let mut out = String::new();
    for c in text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        if out.len() + c.len_utf8() > TITLE_BYTES {
            break;
        }
        if !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// Shows games under what a provider found for any of their files, by file hash. This changes the picture only; the
/// stored library keeps its own names, so turning the provider off brings them back. Returns the games touched.
pub fn apply_facts(
    library: &mut PluginLibrary,
    facts: &BTreeMap<String, GameFacts>,
) -> BTreeSet<String> {
    let mut found: BTreeMap<&str, &GameFacts> = BTreeMap::new();
    for release in &library.releases {
        if let Some(f) = facts.get(&release.sha256) {
            found.entry(&release.game_id).or_insert(f);
        }
    }
    let mut touched = BTreeSet::new();
    for game in &mut library.games {
        let Some(f) = found.get(game.game_id.as_str()) else {
            continue;
        };
        let title = tidy(&f.title);
        if !title.is_empty() {
            game.title = title;
        }
        let mut details = String::new();
        let publisher = f.publisher.as_deref().map(tidy).filter(|s| !s.is_empty());
        let genre = f.genre.as_deref().map(tidy).filter(|s| !s.is_empty());
        match (publisher, f.year, genre) {
            (Some(p), Some(y), Some(g)) => details = format!("{p} ({y}). {g}."),
            (Some(p), Some(y), None) => details = format!("{p} ({y})."),
            (Some(p), None, Some(g)) => details = format!("{p}. {g}."),
            (None, Some(y), Some(g)) => details = format!("({y}). {g}."),
            (None, Some(y), None) => details = y.to_string(),
            (Some(p), None, None) => details = format!("{p}."),
            (None, None, Some(g)) => details = format!("{g}."),
            (None, None, None) => {}
        }
        if !details.is_empty() {
            game.details = details;
        }
        if let Some(model) = &f.model {
            game.model.clone_from(model);
        }
        touched.insert(game.game_id.clone());
    }
    touched
}

/// Titles that differ only in case, spacing or punctuation are the same game.
pub fn group_key(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn model_of(tags: &[String]) -> &'static str {
    let says = |word: &str| {
        tags.iter().any(|t| {
            t.split(['/', '-', ' ', ','])
                .any(|p| p.eq_ignore_ascii_case(word))
        })
    };
    if says("pentagon") {
        "pentagon"
    } else if says("128k") || says("128") {
        "128k"
    } else {
        "48k"
    }
}

fn file_name(rel_path: &str) -> &str {
    rel_path.rsplit('/').next().unwrap_or(rel_path)
}

fn split_name(rel_path: &str) -> (&str, String) {
    match file_name(rel_path).rsplit_once('.') {
        Some((stem, ext)) => (stem, ext.to_ascii_lowercase()),
        None => (file_name(rel_path), String::new()),
    }
}

/// The position of a format in the plugin's list, which is ordered best first.
pub fn format_rank(formats: &[FormatManifest], format: &str) -> usize {
    formats
        .iter()
        .position(|f| f.extension.eq_ignore_ascii_case(format))
        .unwrap_or(formats.len())
}

/// Sorts the library sources' files into games. A file already filed keeps its game for good. A new one takes the id
/// the card gives it, else joins the game with the same title, else starts a game with `derive_id` of its hash.
pub fn file_items(
    library: &PluginLibrary,
    items: &[VaultItemRecord],
    formats: &[FormatManifest],
    card: &BTreeMap<String, CardEntry>,
    derive_id: impl Fn(&str) -> String,
) -> LibraryChanges {
    file_items_with_title_id(library, items, formats, card, |_, sha| derive_id(sha))
}

/// Like [`file_items`], but groups multi-side / multi-tape releases under one base game and passes
/// both the clean base title and file SHA-256 to `derive_id` for brand-new games.
pub fn file_items_with_title_id(
    library: &PluginLibrary,
    items: &[VaultItemRecord],
    formats: &[FormatManifest],
    card: &BTreeMap<String, CardEntry>,
    derive_id: impl Fn(&str, &str) -> String,
) -> LibraryChanges {
    let mut changes = LibraryChanges::default();
    let mut releases_by_game: BTreeMap<&str, Vec<&PluginRelease>> = BTreeMap::new();
    for r in &library.releases {
        releases_by_game
            .entry(r.game_id.as_str())
            .or_default()
            .push(r);
    }

    // Consolidate any previously split multi-part games in the library (e.g. Side 1 + Side 2).
    struct Candidate<'a> {
        game: &'a PluginGame,
        base_title: String,
        has_title_part: bool,
        min_part_order: Option<u32>,
    }
    let mut by_base_key: BTreeMap<String, Vec<Candidate<'_>>> = BTreeMap::new();
    for g in &library.games {
        let parsed_title = parse_part_marker(&g.title);
        let has_title_part = parsed_title.is_some();
        let base_title = parsed_title
            .as_ref()
            .map_or_else(|| g.title.clone(), |p| p.base_title.clone());
        let min_part_order = parsed_title.as_ref().map(|p| p.order).or_else(|| {
            releases_by_game.get(g.game_id.as_str()).and_then(|rs| {
                rs.iter()
                    .filter_map(|r| release_part_order(&r.rel_path))
                    .min()
            })
        });
        by_base_key
            .entry(group_key(&base_title))
            .or_default()
            .push(Candidate {
                game: g,
                base_title,
                has_title_part,
                min_part_order,
            });
    }

    let mut game_remap: BTreeMap<String, String> = BTreeMap::new();
    let mut updated_release_map: BTreeMap<String, PluginRelease> = BTreeMap::new();
    let mut effective_games: Vec<(String, String, String)> = Vec::new();
    for (base_key, mut group) in by_base_key {
        let should_consolidate = group.len() > 1 || group.iter().any(|c| c.has_title_part);
        if should_consolidate {
            group.sort_by(|a, b| {
                (
                    a.has_title_part,
                    a.min_part_order.unwrap_or(u32::MAX),
                    &a.game.title,
                    &a.game.game_id,
                )
                    .cmp(&(
                        b.has_title_part,
                        b.min_part_order.unwrap_or(u32::MAX),
                        &b.game.title,
                        &b.game.game_id,
                    ))
            });
            let survivor = &group[0];
            let clean_title = survivor.base_title.clone();
            if survivor.game.title != clean_title || survivor.game.group_key != base_key {
                changes.updated_games.push(PluginGame {
                    title: clean_title.clone(),
                    group_key: base_key.clone(),
                    ..survivor.game.clone()
                });
            }
            for member in &group {
                let removed = member.game.game_id != survivor.game.game_id;
                if removed {
                    game_remap.insert(member.game.game_id.clone(), survivor.game.game_id.clone());
                    changes
                        .merged_games
                        .push((member.game.game_id.clone(), survivor.game.game_id.clone()));
                }
                if let Some(rs) = releases_by_game.get(member.game.game_id.as_str()) {
                    for &r in rs {
                        let part_label = split_title_and_part(split_name(&r.rel_path).0)
                            .2
                            .map(|p| format_part_label(&p, &r.format));
                        let next_label = part_label.unwrap_or_else(|| r.label.clone());
                        if removed || next_label != r.label {
                            updated_release_map.insert(
                                r.sha256.clone(),
                                PluginRelease {
                                    game_id: survivor.game.game_id.clone(),
                                    label: next_label,
                                    ..r.clone()
                                },
                            );
                        }
                    }
                }
            }
            effective_games.push((survivor.game.game_id.clone(), clean_title, base_key));
        } else {
            let only = &group[0];
            effective_games.push((
                only.game.game_id.clone(),
                only.game.title.clone(),
                only.game.group_key.clone(),
            ));
        }
    }

    let known: BTreeMap<&str, &PluginRelease> = library
        .releases
        .iter()
        .map(|r| (r.sha256.as_str(), r))
        .collect();
    let mut wanted: Vec<(usize, String, &VaultItemRecord, String)> = Vec::new();
    for item in items {
        let (_, ext) = split_name(&item.rel_path);
        let rank = format_rank(formats, &ext);
        if rank == formats.len() {
            continue;
        }
        match item.raw_sha256.as_deref() {
            Some(sha) => wanted.push((rank, sha.to_ascii_lowercase(), item, ext)),
            None => changes.unidentified += 1,
        }
    }
    // Best format first, then part order (Side 1 before Side 2), so Side 1 names/anchors a new game.
    wanted.sort_by(|a, b| {
        let part_a = release_part_order(&a.2.rel_path).unwrap_or(u32::MAX);
        let part_b = release_part_order(&b.2.rel_path).unwrap_or(u32::MAX);
        (a.0, part_a, &a.2.rel_path, &a.2.source_id).cmp(&(
            b.0,
            part_b,
            &b.2.rel_path,
            &b.2.source_id,
        ))
    });

    let present: BTreeSet<(&str, &str, &str)> = wanted
        .iter()
        .map(|(_, sha, item, _)| {
            (
                sha.as_str(),
                item.source_id.as_str(),
                item.rel_path.as_str(),
            )
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut fresh = Vec::new();
    for (rank, sha, item, ext) in &wanted {
        if seen.contains(sha.as_str()) {
            continue;
        }
        match known.get(sha.as_str()) {
            Some(release) => {
                let target_game_id = updated_release_map
                    .get(sha.as_str())
                    .map(|r| r.game_id.clone())
                    .or_else(|| game_remap.get(&release.game_id).cloned())
                    .unwrap_or_else(|| release.game_id.clone());
                let target_label = updated_release_map
                    .get(sha.as_str())
                    .map(|r| r.label.clone())
                    .unwrap_or_else(|| release.label.clone());
                let there = (
                    sha.as_str(),
                    release.source_id.as_str(),
                    release.rel_path.as_str(),
                );
                if !present.contains(&there)
                    || target_game_id != release.game_id
                    || target_label != release.label
                {
                    updated_release_map.insert(
                        sha.clone(),
                        PluginRelease {
                            game_id: target_game_id,
                            source_id: item.source_id.clone(),
                            rel_path: item.rel_path.clone(),
                            label: target_label,
                            ..(*release).clone()
                        },
                    );
                }
            }
            None => fresh.push((*rank, sha, *item, ext)),
        }
        seen.insert(sha.as_str());
    }

    let mut by_key: BTreeMap<String, String> = effective_games
        .iter()
        .map(|(gid, _, key)| (key.clone(), gid.clone()))
        .collect();
    let mut ids: BTreeSet<String> = effective_games
        .iter()
        .map(|(gid, _, _)| gid.clone())
        .collect();

    // Pre-seed card entries whose card title includes a split marker (normalize base key -> Part 1's card ID).
    let mut card_part_groups: BTreeMap<String, (Option<u32>, String)> = BTreeMap::new();
    for (sha, entry) in card {
        let parsed = parse_part_marker(&entry.title);
        let base_title = parsed
            .as_ref()
            .map_or_else(|| entry.title.clone(), |p| p.base_title.clone());
        let order = parsed.as_ref().map(|p| p.order);
        let bkey = group_key(&base_title);
        let replace = match card_part_groups.get(&bkey) {
            None => true,
            Some((prev_ord, prev_id)) => {
                (order.unwrap_or(u32::MAX), &entry.game_id)
                    < (prev_ord.unwrap_or(u32::MAX), prev_id)
            }
        };
        if replace
            && (parsed.is_some()
                || card.values().any(|other| {
                    other.game_id != entry.game_id
                        && parse_part_marker(&other.title)
                            .is_some_and(|p| group_key(&p.base_title) == bkey)
                }))
        {
            card_part_groups.insert(bkey, (order, entry.game_id.clone()));
        }
        let _ = sha;
    }

    // Files the card already knows go first, preserving best-format rank and ordering Part 1 first.
    fresh.sort_by_key(|(rank, sha, item, _)| {
        (
            !card.contains_key(sha.as_str()),
            *rank,
            release_part_order(&item.rel_path).unwrap_or(u32::MAX),
            item.rel_path.clone(),
        )
    });
    for (_, sha, item, ext) in fresh {
        let (stem, _) = split_name(&item.rel_path);
        let (title, tags, part) = split_title_and_part(stem);
        let key = group_key(&title);
        let on_card = card.get(sha.as_str());
        let game_id = match by_key.get(&key) {
            Some(existing) => existing.clone(),
            None => match on_card {
                Some(entry) => card_part_groups
                    .get(&key)
                    .map(|(_, gid)| gid.clone())
                    .unwrap_or_else(|| entry.game_id.clone()),
                None => derive_id(&title, sha),
            },
        };
        if ids.insert(game_id.clone()) {
            let clean_card_title = on_card.map(|e| {
                parse_part_marker(&e.title).map_or_else(|| e.title.clone(), |p| p.base_title)
            });
            changes.new_games.push(PluginGame {
                game_id: game_id.clone(),
                title: clean_card_title.unwrap_or(title),
                group_key: key.clone(),
                details: String::new(),
                model: on_card.map_or_else(|| model_of(&tags).to_string(), |e| e.model.clone()),
                preferred_sha256: None,
                controls_json: None,
            });
        }
        by_key.entry(key).or_insert_with(|| game_id.clone());
        let label = match part {
            Some(p) => format_part_label(&p, ext),
            None if tags.is_empty() => ext.to_ascii_uppercase(),
            None => tags.join(", "),
        };
        updated_release_map.insert(
            sha.clone(),
            PluginRelease {
                sha256: sha.clone(),
                game_id,
                source_id: item.source_id.clone(),
                rel_path: item.rel_path.clone(),
                format: ext.clone(),
                label,
                bytes: item.bytes,
            },
        );
    }
    changes.releases = updated_release_map.into_values().collect();
    changes
}

impl PluginLibrary {
    /// The library with `changes` in it, as the host stores it.
    pub fn apply(&mut self, changes: &LibraryChanges) {
        self.games.extend(changes.new_games.iter().cloned());
        for updated in &changes.updated_games {
            if let Some(existing) = self.games.iter_mut().find(|g| g.game_id == updated.game_id) {
                existing.title.clone_from(&updated.title);
                existing.group_key.clone_from(&updated.group_key);
            }
        }
        for (old_id, keep_id) in &changes.merged_games {
            let old_ctl = self
                .games
                .iter()
                .find(|g| &g.game_id == old_id)
                .and_then(|g| g.controls_json.clone());
            if let Some(ctl) = old_ctl
                && let Some(survivor) = self.games.iter_mut().find(|g| &g.game_id == keep_id)
                && survivor.controls_json.is_none()
            {
                survivor.controls_json = Some(ctl);
            }
            self.games.retain(|g| &g.game_id != old_id);
        }
        for release in &changes.releases {
            match self
                .releases
                .iter_mut()
                .find(|r| r.sha256 == release.sha256)
            {
                Some(old) => *old = release.clone(),
                None => self.releases.push(release.clone()),
            }
        }
    }
}

/// One file as the preferred-file rule sees it.
#[derive(Debug, Clone, Copy)]
pub struct ReleaseFacts<'a> {
    pub sha256: &'a str,
    pub rel_path: &'a str,
    pub launchable: bool,
    /// Position of its format in the plugin's list.
    pub rank: usize,
    /// When Omega made it from another file.
    pub converted_at: Option<i64>,
    /// The file is still in a library source.
    pub present: bool,
    /// The card already starts this file for its game.
    pub card_default: bool,
}

/// The file of a game to send: the user's choice; else, among the files the core can start (if there are any), the
/// newest conversion, else the file the card already starts, else the best original. Files that have gone missing are
/// only picked when nothing else is left.
pub fn preferred<'a>(releases: &[ReleaseFacts<'a>], chosen: Option<&str>) -> Option<&'a str> {
    if let Some(r) = releases
        .iter()
        .find(|r| chosen.is_some_and(|c| c == r.sha256))
    {
        return Some(r.sha256);
    }
    releases
        .iter()
        .min_by_key(|r| {
            (
                !r.present,
                !r.launchable,
                r.converted_at.is_none(),
                std::cmp::Reverse(r.converted_at),
                !r.card_default,
                r.rank,
                r.rel_path,
                r.sha256,
            )
        })
        .map(|r| r.sha256)
}

/// One file as the library screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ReleaseView {
    pub release: PluginRelease,
    pub launchable: bool,
    pub present: bool,
    pub on_card: bool,
    pub preferred: bool,
    /// The hash of the file Omega made this one from.
    pub converted_from: Option<String>,
    /// A conversion that may not behave like its original.
    pub untested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct GameView {
    pub game_id: String,
    pub title: String,
    pub model: String,
    /// Year, publisher and kind, when known.
    pub details: String,
    /// Best first, the preferred file leading.
    pub releases: Vec<ReleaseView>,
    pub on_card: bool,
    /// The user picked the file to send.
    pub chosen: bool,
    /// User-edited control mapping stored in Omega, serialized as JSON.
    pub controls_json: Option<String>,
    /// Existing control mapping read from the open card, serialized as JSON.
    pub card_controls_json: Option<String>,
}

/// What was found of the plugin's library on the open card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "state", rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum CardLibrary {
    #[default]
    NoCard,
    /// The card has no library yet.
    Empty,
    /// Omega cannot read what is there, and will not write over it unasked.
    Unreadable { problem: String },
    Present {
        games: u32,
        files: u32,
        /// Games on the card that the user's sources do not hold.
        only_on_card: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibraryView {
    /// By title.
    pub games: Vec<GameView>,
    pub unidentified: u32,
    pub card: CardLibrary,
    /// Files that could not be converted, and why.
    pub conversion_problems: Vec<String>,
}

/// The screen's picture of a library, after `changes` from [`file_items`] have been applied to it.
pub fn view(
    library: &PluginLibrary,
    items: &[VaultItemRecord],
    formats: &[FormatManifest],
    card: &BTreeMap<String, CardEntry>,
) -> Vec<GameView> {
    let present: BTreeSet<String> = items
        .iter()
        .filter_map(|i| i.raw_sha256.as_deref().map(str::to_ascii_lowercase))
        .collect();
    let made: BTreeMap<&str, &PluginConversion> = library
        .conversions
        .iter()
        .map(|c| (c.output_sha256.as_str(), c))
        .collect();
    let mut files: BTreeMap<&str, Vec<&PluginRelease>> = BTreeMap::new();
    for release in &library.releases {
        files.entry(&release.game_id).or_default().push(release);
    }
    let mut games: Vec<GameView> = library
        .games
        .iter()
        .filter_map(|game| {
            let mine = files.get(game.game_id.as_str())?;
            let facts: Vec<ReleaseFacts<'_>> = mine
                .iter()
                .map(|r| {
                    let rank = format_rank(formats, &r.format);
                    ReleaseFacts {
                        sha256: &r.sha256,
                        rel_path: &r.rel_path,
                        launchable: formats.get(rank).is_some_and(|f| f.launchable),
                        rank,
                        converted_at: made.get(r.sha256.as_str()).map(|c| c.created_at_unix),
                        present: present.contains(&r.sha256),
                        card_default: card.get(&r.sha256).is_some_and(|e| e.is_default),
                    }
                })
                .collect();
            let distinct_parts: BTreeSet<u32> = facts
                .iter()
                .zip(mine)
                .filter(|(f, _)| f.present)
                .filter_map(|(_, r)| release_part_order(&r.rel_path))
                .collect();
            let first = if distinct_parts.len() >= 2 && game.preferred_sha256.is_none() {
                let first_order = distinct_parts.iter().next().copied();
                let first_part_facts: Vec<ReleaseFacts<'_>> = facts
                    .iter()
                    .zip(mine)
                    .filter(|(_, r)| release_part_order(&r.rel_path) == first_order)
                    .map(|(f, _)| *f)
                    .collect();
                preferred(&first_part_facts, None)
            } else {
                preferred(&facts, game.preferred_sha256.as_deref())
            };
            let mut releases: Vec<(usize, u32, ReleaseView)> = mine
                .iter()
                .zip(&facts)
                .map(|(r, f)| {
                    (
                        f.rank,
                        release_part_order(&r.rel_path).unwrap_or(u32::MAX),
                        ReleaseView {
                            release: (*r).clone(),
                            launchable: f.launchable,
                            present: f.present,
                            on_card: card.contains_key(&r.sha256),
                            preferred: first == Some(f.sha256),
                            converted_from: made.get(f.sha256).map(|c| c.input_sha256.clone()),
                            untested: made.get(f.sha256).is_some_and(|c| c.fidelity != "lossless"),
                        },
                    )
                })
                .collect();
            releases.sort_by(|a, b| {
                (!a.2.preferred, a.1, a.0, &a.2.release.rel_path).cmp(&(
                    !b.2.preferred,
                    b.1,
                    b.0,
                    &b.2.release.rel_path,
                ))
            });
            let releases: Vec<ReleaseView> = releases.into_iter().map(|(_, _, r)| r).collect();
            Some(GameView {
                game_id: game.game_id.clone(),
                title: game.title.clone(),
                model: game.model.clone(),
                details: game.details.clone(),
                on_card: releases.iter().any(|r| r.on_card),
                releases,
                chosen: game
                    .preferred_sha256
                    .as_deref()
                    .is_some_and(|c| mine.iter().any(|r| r.sha256 == c)),
                controls_json: game.controls_json.clone(),
                card_controls_json: None,
            })
        })
        .collect();
    games.sort_by(|a, b| {
        (a.title.to_lowercase(), &a.game_id).cmp(&(b.title.to_lowercase(), &b.game_id))
    });
    games
}

/// Selects the release(s) to send for one game: for multi-part sets (2+ distinct sides/tapes/parts/disks),
/// returns one best release per part sorted in ascending part order (`Side 1` marked `is_default = true`);
/// otherwise returns the game's single preferred release.
pub fn releases_to_send(game: &GameView) -> Vec<(&ReleaseView, Option<u32>, bool)> {
    let mut by_part: BTreeMap<u32, Vec<&ReleaseView>> = BTreeMap::new();
    for r in game.releases.iter().filter(|r| r.present) {
        if let Some(order) = release_part_order(&r.release.rel_path) {
            by_part.entry(order).or_default().push(r);
        }
    }
    if by_part.len() >= 2 {
        return by_part
            .into_iter()
            .enumerate()
            .filter_map(|(idx, (order, candidates))| {
                let best = candidates
                    .iter()
                    .copied()
                    .min_by_key(|r| (!r.preferred, !r.launchable, &r.release.rel_path))?;
                Some((best, Some(order), idx == 0))
            })
            .collect();
    }
    game.releases
        .iter()
        .find(|r| r.preferred)
        .map(|r| (r, release_part_order(&r.release.rel_path), true))
        .into_iter()
        .collect()
}

/// Fills each game's card-side control mapping from the open card's index.
pub fn apply_card_controls(games: &mut [GameView], card_controls: &BTreeMap<String, String>) {
    for game in games {
        game.card_controls_json = card_controls.get(&game.game_id).cloned();
    }
}

/// Which conversions the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ConversionSettings {
    /// Convert new files as they are found.
    pub auto: bool,
    /// Converters switched on or off; the others keep their default.
    pub converters: BTreeMap<String, bool>,
}

impl Default for ConversionSettings {
    fn default() -> Self {
        Self {
            auto: true,
            converters: BTreeMap::new(),
        }
    }
}

impl ConversionSettings {
    pub fn wants(&self, converter: &crate::plugin::ConverterManifest) -> bool {
        self.converters
            .get(&converter.id)
            .copied()
            .unwrap_or(converter.default_on)
    }
}

/// What the user chose for sending a library to a card.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PublishOptions {
    pub conversions: ConversionSettings,
    /// Online providers the user has turned on; their stored findings name the games.
    pub providers: Vec<String>,
    /// Add cover pictures for games the card has none for.
    pub covers: bool,
    /// Replace existing cover pictures on the card when newer/enhanced covers are available.
    #[cfg_attr(feature = "serde", serde(default))]
    pub replace_covers: bool,
    /// Put a new library over one Omega cannot read, after backing it up.
    pub replace_unreadable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PublishFile {
    /// Relative to the card.
    pub rel_path: String,
    pub title: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Copied, but the core cannot start it from its library.
    pub copy_only: bool,
}

/// A game's cover picture, for the library screen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct GameCover {
    pub game_id: String,
    pub data_url: String,
    /// `card`, `art` (a box picture) or `screen` (the game's own loading screen).
    pub source: String,
}

/// One round of asking a provider about files it has not been asked about.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LookupReport {
    pub asked: u32,
    pub found: u32,
    /// Games still to ask about.
    pub remaining: u32,
    /// Why this round stopped early.
    pub problem: Option<String>,
}

/// What sending would do. Nothing has been written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PublishPlan {
    /// Send this back to carry the plan out; it changes if anything it was built from changes.
    pub plan_id: String,
    pub games_added: u32,
    pub games_updated: u32,
    pub covers_added: u32,
    pub controls_count: u32,
    pub files: Vec<PublishFile>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_to_write: u64,
    /// The card's library files will be rewritten.
    pub writes_library: bool,
    /// Why the card's library cannot be read, when it cannot.
    pub unreadable: Option<String>,
    /// Reasons the plan cannot be carried out.
    pub blockers: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PublishReport {
    pub files_copied: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_written: u64,
    pub backup_dir: Option<String>,
}

/// One release of a game present on an open card that is not yet in the local library.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct CardOnlyRelease {
    pub sha256: String,
    pub card_rel_path: String,
    pub file_name: String,
    pub format: String,
    pub label: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub is_default: bool,
    pub present_on_card: bool,
}

/// A game listed on the card that is not yet in the user's local library.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct CardOnlyGame {
    pub game_id: String,
    pub title: String,
    pub model: String,
    pub details: String,
    pub has_controls: bool,
    pub controls_json: Option<String>,
    pub cover_data_url: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total_bytes: u64,
    pub releases: Vec<CardOnlyRelease>,
}

/// One planned file transfer from an open card into a local library source.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PullFromCardFile {
    pub sha256: String,
    pub game_id: String,
    pub game_title: String,
    pub label: String,
    pub card_rel_path: String,
    pub dest_rel_path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// `"copy"`, `"rename_copy"`, `"already_in_library"`, or `"missing_on_card"`.
    pub status: String,
}

/// Dry-run review plan for copying selected games or ROMs from an open card to a local library folder.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PullFromCardPlan {
    pub plan_id: String,
    pub source_id: String,
    pub source_name: String,
    pub dest_folder: String,
    pub files: Vec<PullFromCardFile>,
    pub games_count: u32,
    pub files_to_copy: u32,
    pub already_in_library: u32,
    pub missing_on_card: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_to_copy: u64,
    pub blockers: Vec<String>,
    pub notes: Vec<String>,
}

/// Result summary after executing a reviewed card-to-library sync plan.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PullFromCardReport {
    pub games_imported: u32,
    pub files_copied: u32,
    pub already_present: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_written: u64,
    pub controls_imported: u32,
}

/// One ROM/tape/disk file present inside a core asset folder on a card that is not in the local library.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct CardMissingRom {
    pub name: String,
    pub card_rel_path: String,
    pub folder_rel: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub modified: u64,
}
