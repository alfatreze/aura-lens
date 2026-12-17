//! Cross-platform automatic ROM mod, hack, translation, undub, and patch detection (`D-027`).
//!
//! Combines binary cartridge/disc header invariants (`internal_id`, `internal_title`),
//! full-ROM checksum verification + size-expansion heuristics, filename scene/GoodTools
//! tags, and co-located per-game folder structure to link derivative ROMs back to clean parents.

use crate::{library_source::VaultItemRecord, platforms};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModCategory {
    Hack,
    Translation,
    Undub,
    Trainer,
    Patch,
    SceneFix,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ModConfidence {
    High,
    Medium,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DetectedModMatch {
    pub mod_rel_path: String,
    pub mod_title: String,
    pub parent_rel_path: String,
    pub parent_title: String,
    pub platform_id: String,
    pub category: ModCategory,
    pub mod_label: String,
    pub confidence: ModConfidence,
    pub reason: String,
    pub internal_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ModDetectOptions {
    pub include_scene_fixes: bool,
    pub include_already_linked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ModDetectSummary {
    pub scanned_items: usize,
    pub detected_count: usize,
    pub high_confidence_count: usize,
    pub matches: Vec<DetectedModMatch>,
}

#[derive(Debug, Clone)]
struct ParsedMeta {
    base_norm: String,
    series_prefix_norm: Option<String>,
    region: Option<&'static str>,
    has_verified_tag: bool,
    is_bad_or_alt: bool,
    is_official_addon: bool,
    is_pre_release: bool,
    explicit_cat: Option<(ModCategory, String)>,
}

fn file_name_only(rel_path: &str) -> &str {
    rel_path.rsplit(['/', '\\']).next().unwrap_or(rel_path)
}

fn leaf_folder(rel_path: &str) -> &str {
    match rel_path.rfind(['/', '\\']) {
        Some(idx) if idx > 0 => &rel_path[..idx],
        _ => "",
    }
}

fn strip_ext(name: &str) -> &str {
    if let Some(dot) = name.rfind('.')
        && name.len() - dot <= 7
        && dot > 0
    {
        return &name[..dot];
    }
    name
}

fn normalize_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn compact_alnum(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn extract_tokens(stem: &str) -> (String, Vec<(bool, String)>) {
    let mut stripped = String::with_capacity(stem.len());
    let mut tokens = Vec::new();
    let chars: Vec<char> = stem.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            let bracketed = ch == '[';
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let trimmed = inner.trim();
                if !trimmed.is_empty() {
                    tokens.push((bracketed, trimmed.to_string()));
                }
                i += rel_end + 2;
                continue;
            }
        }
        stripped.push(ch);
        i += 1;
    }
    (stripped.trim().to_string(), tokens)
}

fn translation_lang_suffix(token: &str) -> Option<&'static str> {
    let lc = token.to_ascii_lowercase();
    let rest = if let Some(r) = lc.strip_prefix("t+").or_else(|| lc.strip_prefix("t-")) {
        r
    } else if lc.starts_with("eng") || lc == "en" {
        "eng"
    } else {
        return None;
    };
    if rest.starts_with("eng") || rest == "en" {
        Some("EN")
    } else if rest.starts_with("spa") || rest == "es" {
        Some("ES")
    } else if rest.starts_with("fre") || rest == "fr" {
        Some("FR")
    } else if rest.starts_with("ger") || rest == "de" {
        Some("DE")
    } else if rest.starts_with("ita") || rest == "it" {
        Some("IT")
    } else if rest.starts_with("por") || rest == "pt" {
        Some("PT")
    } else if rest.starts_with("pol") || rest == "pl" {
        Some("PL")
    } else if rest.starts_with("dan") || rest == "da" {
        Some("DA")
    } else if rest.starts_with("rus") || rest == "ru" {
        Some("RU")
    } else if rest.starts_with("tha") {
        Some("TH")
    } else if rest.starts_with("chi") || rest.starts_with("chs") || rest.starts_with("cht") {
        Some("ZH")
    } else {
        None
    }
}

fn parse_region_token(token: &str) -> Option<&'static str> {
    let lc = token.trim().to_ascii_lowercase();
    match lc.as_str() {
        "u" | "usa" | "us" => Some("USA"),
        "e" | "eur" | "europe" => Some("Europe"),
        "j" | "jp" | "jpn" | "japan" => Some("Japan"),
        "w" | "world" => Some("World"),
        "ju" => Some("Japan, USA"),
        "ue" | "usa, europe" => Some("USA, Europe"),
        _ => None,
    }
}

fn is_short_tag_digit(lc: &str, prefix: char) -> bool {
    let mut chars = lc.chars();
    chars.next() == Some(prefix) && chars.next().is_some_and(|c| c.is_ascii_digit())
}

fn classify_item(item: &VaultItemRecord, canon_plat: &str) -> ParsedMeta {
    let fname = file_name_only(&item.rel_path);
    let stem = strip_ext(fname);
    let (stripped, tokens) = extract_tokens(stem);
    let base_norm = normalize_title(&stripped);

    let series_prefix_norm = stripped
        .split_once(" - ")
        .map(|(left, _)| normalize_title(left))
        .filter(|s| s.len() >= 4 && *s != base_norm);

    let stem_lc = stem.to_ascii_lowercase();
    let mut region = None;
    let mut has_verified_tag = false;
    let mut is_bad_or_alt = false;
    let mut is_pre_release = false;
    let mut has_official_upd_dlc = false;

    let mut has_undub = stem_lc.contains("_undub") || stem_lc.contains("-undub");
    let mut translation_label: Option<String> = None;
    let mut has_trainer = false;
    let mut has_hack = false;
    let mut has_patch = stem_lc.contains("_cracked");
    let mut has_scene_fix = false;

    if stem_lc.contains("crc error") || stem_lc.contains("wii-scrubber") {
        is_bad_or_alt = true;
    }

    // Check 3DS Update / DLC title IDs (e.g. 0004000E..., 0004008C...) and Switch update TIDs (...800)
    if canon_plat == "3ds"
        && let Some(id) = item.internal_id.as_deref()
    {
        let up = id.to_ascii_uppercase();
        if up.starts_with("0004000E") || up.starts_with("0004008C") {
            has_official_upd_dlc = true;
        }
    }
    if canon_plat == "switch" && stem_lc.contains("800]") && !stem_lc.contains("patched") {
        has_official_upd_dlc = true;
    }

    for (bracketed, raw) in &tokens {
        let lc = raw.to_ascii_lowercase();
        if raw == "!" {
            has_verified_tag = true;
            continue;
        }
        if let Some(reg) = parse_region_token(raw) {
            if region.is_none() {
                region = Some(reg);
            }
            continue;
        }

        if *bracketed && (is_short_tag_digit(&lc, 'b') || is_short_tag_digit(&lc, 'o')) {
            is_bad_or_alt = true;
            continue;
        }
        if *bracketed && is_short_tag_digit(&lc, 'a') {
            is_bad_or_alt = true;
            continue;
        }
        if lc.contains("beta")
            || lc.contains("proto")
            || lc.contains("demo")
            || lc.contains("sample")
        {
            is_pre_release = true;
        }
        if lc == "dlc"
            || lc.starts_with("update ")
            || lc == "update"
            || lc.ends_with(" update")
            || (lc.starts_with("0100") && lc.ends_with("800"))
        {
            has_official_upd_dlc = true;
        }

        if lc.contains("undub") {
            has_undub = true;
        } else if lc.starts_with("t+")
            || lc.starts_with("t-")
            || lc == "trans"
            || lc == "translated"
            || lc == "translation"
            || lc.starts_with("retrans")
            || lc.starts_with("engv")
            || (*bracketed
                && matches!(lc.as_str(), "en" | "es" | "fr" | "de" | "it" | "pt" | "eng"))
        {
            if translation_label.is_none() {
                let lbl = translation_lang_suffix(raw)
                    .map(|code| format!("Translation ({code})"))
                    .unwrap_or_else(|| "Translation".into());
                translation_label = Some(lbl);
            }
        } else if *bracketed && is_short_tag_digit(&lc, 't') {
            has_trainer = true;
        } else if lc.contains("hack")
            || lc == "mod"
            || lc == "redux"
            || lc == "remix"
            || lc == "kaizo"
            || lc.contains("randomizer")
            || lc == "rando"
            || lc.contains("rebalanced")
            || lc.contains("hardtype")
            || lc.contains("uncensored")
            || lc.contains("restored")
            || lc == "fastrom"
            || lc == "sa-1"
            || lc == "msu-1"
            || lc == "msu1"
            || lc.contains("impossible")
            || lc.contains("non-cheeseball")
        {
            has_hack = true;
        } else if lc.starts_with("patched")
            || lc == "cracked"
            || lc == "cryptofix"
            || lc.contains("unlocker")
        {
            has_patch = true;
        } else if *bracketed
            && (is_short_tag_digit(&lc, 'f') || is_short_tag_digit(&lc, 'h') || lc == "hi")
        {
            has_scene_fix = true;
        }
    }

    let explicit_cat = if has_undub {
        Some((ModCategory::Undub, "Undub".into()))
    } else if let Some(lbl) = translation_label {
        Some((ModCategory::Translation, lbl))
    } else if has_trainer {
        Some((ModCategory::Trainer, "Trainer".into()))
    } else if has_hack {
        Some((ModCategory::Hack, "Hack".into()))
    } else if has_patch {
        Some((ModCategory::Patch, "Patch".into()))
    } else if has_scene_fix {
        Some((ModCategory::SceneFix, "Fix".into()))
    } else {
        None
    };

    let is_official_addon = has_official_upd_dlc && !has_undub && !has_patch && !has_hack;

    ParsedMeta {
        base_norm,
        series_prefix_norm,
        region,
        has_verified_tag,
        is_bad_or_alt,
        is_official_addon,
        is_pre_release,
        explicit_cat,
    }
}

fn is_unique_internal_id(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.starts_with("INES-M") {
        return false;
    }
    trimmed.len() >= 4
}

fn is_checksum_cart_platform(plat: &str) -> bool {
    matches!(plat, "snes" | "gb" | "gbc" | "genesis" | "32x")
}

fn is_expandable_cart_platform(plat: &str) -> bool {
    matches!(plat, "snes" | "gba" | "gb" | "gbc" | "n64" | "genesis")
}

fn label_for_binary_untagged(
    meta: &ParsedMeta,
    is_expanded: bool,
    checksum_failed: bool,
) -> (ModCategory, String) {
    if is_expanded || checksum_failed {
        (ModCategory::Hack, "Hack".into())
    } else if meta.base_norm.contains("spanish")
        || meta.base_norm.contains("espanol")
        || meta.base_norm.contains("mago")
        || meta.base_norm.contains("english")
    {
        (ModCategory::Translation, "Translation".into())
    } else {
        (ModCategory::Hack, "Mod".into())
    }
}

/// Analyzes vault items across all platforms to detect mods, hacks, translations,
/// undubs, trainers, and patches, and links them to the best clean parent ROM.
pub fn detect_mods_for_items<F>(
    items: &[VaultItemRecord],
    opts: &ModDetectOptions,
    mut checksum_oracle: F,
) -> ModDetectSummary
where
    F: FnMut(&VaultItemRecord) -> Option<bool>,
{
    let mut by_platform: HashMap<String, Vec<usize>> = HashMap::new();
    let mut parsed = Vec::with_capacity(items.len());
    let mut checksum_cache: HashMap<usize, Option<bool>> = HashMap::new();

    for (idx, it) in items.iter().enumerate() {
        let plat = it
            .platform_id
            .as_deref()
            .filter(|s| !s.is_empty() && it.is_recognized)
            .map(platforms::library_family)
            .unwrap_or_default();
        parsed.push(classify_item(it, &plat));
        if !plat.is_empty() {
            by_platform.entry(plat).or_default().push(idx);
        }
    }

    let mut get_checksum = |idx: usize| -> Option<bool> {
        if let Some(&cached) = checksum_cache.get(&idx) {
            return cached;
        }
        let val = checksum_oracle(&items[idx]);
        checksum_cache.insert(idx, val);
        val
    };

    let mut matches = Vec::new();

    for (plat, indices) in &by_platform {
        // Count internal_id group sizes so we only invoke the disk checksum oracle when multiple files share an ID.
        let mut id_counts: HashMap<String, usize> = HashMap::new();
        for &idx in indices {
            if let Some(id) = items[idx]
                .internal_id
                .as_deref()
                .filter(|s| is_unique_internal_id(s))
            {
                *id_counts.entry(id.to_string()).or_insert(0) += 1;
            }
        }

        let parent_score = |idx: usize, cksum: Option<bool>| -> i32 {
            let it = &items[idx];
            let m = &parsed[idx];
            let mut score = 0i32;
            if it.dat_verified {
                score += 200;
            }
            if m.explicit_cat.is_none() && !m.is_bad_or_alt && !m.is_official_addon {
                score += 120;
            }
            if m.has_verified_tag {
                score += 60;
            }
            if cksum == Some(true) {
                score += 40;
            }
            match m.region {
                Some("USA") => score += 30,
                Some("World") => score += 25,
                Some("Europe") => score += 20,
                Some("Japan") => score += 15,
                _ => {}
            }
            if m.is_pre_release {
                score -= 60;
            }
            if m.is_bad_or_alt {
                score -= 120;
            }
            if m.is_official_addon {
                score -= 100;
            }
            if it.parent_rel_path.is_some() {
                score -= 150;
            }
            score
        };

        // Eligible clean parents (never mods, bad dumps, or official updates/DLC)
        let clean_parents: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&idx| {
                let m = &parsed[idx];
                m.explicit_cat.is_none()
                    && !m.is_bad_or_alt
                    && !m.is_official_addon
                    && items[idx].parent_rel_path.is_none()
            })
            .collect();

        if clean_parents.is_empty() {
            continue;
        }

        // Index clean parents by internal_id, internal_title, base_norm, and leaf folder
        let mut parents_by_id: HashMap<String, Vec<usize>> = HashMap::new();
        let mut parents_by_int_title: HashMap<String, Vec<usize>> = HashMap::new();
        let mut parents_by_base: HashMap<String, Vec<usize>> = HashMap::new();
        let mut parents_by_folder: HashMap<String, Vec<usize>> = HashMap::new();
        let mut folder_clean_titles: HashMap<String, HashSet<String>> = HashMap::new();

        for &pidx in &clean_parents {
            let it = &items[pidx];
            let m = &parsed[pidx];
            if let Some(id) = it
                .internal_id
                .as_deref()
                .filter(|s| is_unique_internal_id(s))
            {
                parents_by_id.entry(id.to_string()).or_default().push(pidx);
            }
            if let Some(ititle) = it.internal_title.as_deref().map(normalize_title)
                && ititle.len() >= 5
            {
                parents_by_int_title.entry(ititle).or_default().push(pidx);
            }
            if !m.base_norm.is_empty() {
                parents_by_base
                    .entry(m.base_norm.clone())
                    .or_default()
                    .push(pidx);
            }
            let folder = leaf_folder(&it.rel_path).to_string();
            if !folder.is_empty() {
                parents_by_folder
                    .entry(folder.clone())
                    .or_default()
                    .push(pidx);
                if !m.base_norm.is_empty() {
                    folder_clean_titles
                        .entry(folder)
                        .or_default()
                        .insert(m.base_norm.clone());
                }
            }
        }

        let expandable = is_expandable_cart_platform(plat);
        let check_cksum = is_checksum_cart_platform(plat);

        let pick_best_parent = |mod_idx: usize,
                                candidates: &[usize],
                                cksums: &HashMap<usize, Option<bool>>|
         -> usize {
            let mod_reg = parsed[mod_idx].region;
            *candidates
                .iter()
                .max_by(|&&a, &&b| {
                    let reg_a = if mod_reg.is_some() && parsed[a].region == mod_reg {
                        50
                    } else {
                        0
                    };
                    let reg_b = if mod_reg.is_some() && parsed[b].region == mod_reg {
                        50
                    } else {
                        0
                    };
                    let sa = parent_score(a, cksums.get(&a).copied().flatten()) + reg_a;
                    let sb = parent_score(b, cksums.get(&b).copied().flatten()) + reg_b;
                    sa.cmp(&sb).then_with(|| {
                        if expandable {
                            // Prefer smaller unexpanded original when scores tie
                            items[b].bytes.cmp(&items[a].bytes)
                        } else {
                            items[a].bytes.cmp(&items[b].bytes)
                        }
                    })
                })
                .unwrap()
        };

        let mut candidate_matches: Vec<(usize, DetectedModMatch)> = Vec::new();
        let mut chosen_parents = HashSet::<usize>::new();

        for &idx in indices {
            let it = &items[idx];
            let m = &parsed[idx];

            if !opts.include_already_linked && it.parent_rel_path.is_some() {
                continue;
            }
            if m.is_bad_or_alt || m.is_official_addon {
                continue;
            }
            if let Some((ModCategory::SceneFix, _)) = m.explicit_cat
                && !opts.include_scene_fixes
            {
                continue;
            }

            let mut matched: Option<(usize, ModCategory, String, ModConfidence, String)> = None;

            // Signal 1: Binary internal_id match
            if let Some(id) = it
                .internal_id
                .as_deref()
                .filter(|s| is_unique_internal_id(s))
                && let Some(cands) = parents_by_id.get(id)
            {
                let filtered: Vec<usize> = cands.iter().copied().filter(|&p| p != idx).collect();
                if !filtered.is_empty() {
                    let need_cksum = check_cksum && id_counts.get(id).copied().unwrap_or(0) > 1;
                    let mut cksum_map = HashMap::new();
                    let mod_cksum = if need_cksum { get_checksum(idx) } else { None };
                    if need_cksum {
                        for &p in &filtered {
                            cksum_map.insert(p, get_checksum(p));
                        }
                    }

                    let pidx = pick_best_parent(idx, &filtered, &cksum_map);
                    let parent = &items[pidx];
                    let parent_meta = &parsed[pidx];
                    let parent_cksum = cksum_map.get(&pidx).copied().flatten();
                    let checksum_failed = mod_cksum == Some(false) && parent_cksum == Some(true);
                    let is_expanded = expandable
                        && parent.bytes > 0
                        && it.bytes >= parent.bytes + (parent.bytes / 4);

                    if let Some((cat, lbl)) = m.explicit_cat.clone() {
                        let mut reason = format!("Header ID match ({id})");
                        if is_expanded {
                            reason.push_str(" · ROM expanded");
                        } else if checksum_failed {
                            reason.push_str(" · Checksum modified");
                        }
                        matched = Some((pidx, cat, lbl, ModConfidence::High, reason));
                    } else {
                        // Untagged candidate sharing the exact internal_id: check strong binary/title divergence
                        let mod_compact = compact_alnum(&m.base_norm);
                        let par_compact = compact_alnum(&parent_meta.base_norm);
                        let is_trivial_name_variant = mod_compact == par_compact
                            || (it.bytes <= parent.bytes
                                && (mod_compact.contains(&par_compact)
                                    || par_compact.contains(&mod_compact)));
                        let same_or_untagged_region = match (m.region, parent_meta.region) {
                            (Some(r1), Some(r2)) => r1 == r2,
                            _ => true,
                        };
                        let title_diverged = !is_trivial_name_variant && same_or_untagged_region;

                        if checksum_failed || is_expanded || title_diverged {
                            let (cat, lbl) =
                                label_for_binary_untagged(m, is_expanded, checksum_failed);
                            let reason = if is_expanded && checksum_failed {
                                format!("Header ID match ({id}) · ROM expanded & checksum modified")
                            } else if is_expanded {
                                format!("Header ID match ({id}) · ROM expanded")
                            } else if checksum_failed {
                                format!("Header ID match ({id}) · Checksum modified")
                            } else {
                                format!("Header ID match ({id}) · Modified title")
                            };
                            matched = Some((pidx, cat, lbl, ModConfidence::High, reason));
                        }
                    }
                }
            }

            // Signal 2: Internal Cartridge Title match (for explicit mods whose ID changed)
            if matched.is_none()
                && let Some((cat, lbl)) = m.explicit_cat.clone()
                && let Some(ititle) = it.internal_title.as_deref().map(normalize_title)
                && ititle.len() >= 5
                && let Some(cands) = parents_by_int_title.get(&ititle)
            {
                let filtered: Vec<usize> = cands.iter().copied().filter(|&p| p != idx).collect();
                if !filtered.is_empty() {
                    let empty_ck = HashMap::new();
                    let pidx = pick_best_parent(idx, &filtered, &empty_ck);
                    matched = Some((
                        pidx,
                        cat,
                        lbl,
                        ModConfidence::High,
                        "Internal header title match".into(),
                    ));
                }
            }

            // Signal 3: Stripped Base Title match (covers NES, PCE, and checksum-fixed hacks)
            if matched.is_none()
                && let Some((cat, lbl)) = m.explicit_cat.clone()
            {
                let mut found: Option<&Vec<usize>> = parents_by_base.get(&m.base_norm);
                if found.is_none()
                    && let Some(pref) = m.series_prefix_norm.as_ref()
                {
                    found = parents_by_base.get(pref);
                }
                if let Some(cands) = found {
                    let filtered: Vec<usize> =
                        cands.iter().copied().filter(|&p| p != idx).collect();
                    if !filtered.is_empty() {
                        let empty_ck = HashMap::new();
                        let pidx = pick_best_parent(idx, &filtered, &empty_ck);
                        matched = Some((
                            pidx,
                            cat,
                            lbl,
                            ModConfidence::High,
                            "Base title match".into(),
                        ));
                    }
                }
            }

            // Signal 4: Co-located per-game folder fallback (<= 2 distinct clean game titles in leaf folder)
            if matched.is_none()
                && let Some((cat, lbl)) = m.explicit_cat.clone()
            {
                let folder = leaf_folder(&it.rel_path);
                if !folder.is_empty()
                    && folder_clean_titles
                        .get(folder)
                        .is_some_and(|titles| titles.len() <= 2)
                    && let Some(cands) = parents_by_folder.get(folder)
                {
                    let filtered: Vec<usize> =
                        cands.iter().copied().filter(|&p| p != idx).collect();
                    if !filtered.is_empty() {
                        let empty_ck = HashMap::new();
                        let pidx = pick_best_parent(idx, &filtered, &empty_ck);
                        matched = Some((
                            pidx,
                            cat,
                            lbl,
                            ModConfidence::Medium,
                            "Same game folder".into(),
                        ));
                    }
                }
            }

            if let Some((pidx, category, mod_label, confidence, reason)) = matched {
                chosen_parents.insert(pidx);
                let parent = &items[pidx];
                candidate_matches.push((
                    idx,
                    DetectedModMatch {
                        mod_rel_path: it.rel_path.clone(),
                        mod_title: it.title.clone(),
                        parent_rel_path: parent.rel_path.clone(),
                        parent_title: parent
                            .canonical_title
                            .clone()
                            .unwrap_or_else(|| parent.title.clone()),
                        platform_id: plat.clone(),
                        category,
                        mod_label,
                        confidence,
                        reason,
                        internal_id: it.internal_id.clone(),
                    },
                ));
            }
        }

        // Guarantee no chosen parent is itself emitted as a mod
        for (mod_idx, m) in candidate_matches {
            if !chosen_parents.contains(&mod_idx) {
                matches.push(m);
            }
        }
    }

    matches.sort_by(|a, b| {
        a.platform_id
            .cmp(&b.platform_id)
            .then_with(|| a.parent_title.cmp(&b.parent_title))
            .then_with(|| a.mod_title.cmp(&b.mod_title))
    });

    let high_confidence_count = matches
        .iter()
        .filter(|m| m.confidence == ModConfidence::High)
        .count();
    ModDetectSummary {
        scanned_items: items.len(),
        detected_count: matches.len(),
        high_confidence_count,
        matches,
    }
}
