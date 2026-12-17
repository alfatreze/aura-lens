//! Non-destructive 1G1R (One Game, One ROM) deployment filtering (`M3 · v0.9`, `D-029`).
//!
//! Ranks region and revision tags cleanly without altering Vault files or SQLite state.

use crate::library_source::VaultItemRecord;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct OneG1RPolicy {
    pub region_priority: Vec<String>,
    pub prefer_latest_revision: bool,
    pub exclude_demos: bool,
    pub exclude_betas: bool,
    pub exclude_protos: bool,
    pub exclude_unlicensed: bool,
}

impl Default for OneG1RPolicy {
    fn default() -> Self {
        Self {
            region_priority: vec![
                "USA".into(),
                "World".into(),
                "Europe".into(),
                "Japan".into(),
            ],
            prefer_latest_revision: true,
            exclude_demos: true,
            exclude_betas: true,
            exclude_protos: true,
            exclude_unlicensed: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct OneG1RResult {
    pub total_count: u32,
    pub kept_count: u32,
    pub excluded_count: u32,
    pub kept_items: Vec<VaultItemRecord>,
}

fn extract_paren_tags(title: &str) -> (String, Vec<String>) {
    let mut base = String::new();
    let mut tags = Vec::new();
    let mut in_paren = false;
    let mut cur = String::new();

    for ch in title.chars() {
        match ch {
            '(' => {
                in_paren = true;
                cur.clear();
            }
            ')' if in_paren => {
                in_paren = false;
                let t = cur.trim();
                if !t.is_empty() {
                    tags.push(t.to_string());
                }
            }
            _ if in_paren => cur.push(ch),
            '[' => break, // Stop base title before `[!]` / `[T+...]` bracket tags
            _ => base.push(ch),
        }
    }

    let norm_base = base
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    (norm_base, tags)
}

fn parse_revision(tags: &[String]) -> u32 {
    let mut best = 0u32;
    for tag in tags {
        let lower = tag.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("rev ") {
            if let Ok(n) = rest.trim().parse::<u32>() {
                best = best.max(n);
            } else if let Some(ch) = rest.trim().chars().next()
                && ch.is_ascii_alphabetic()
            {
                best = best.max((ch as u32) - ('a' as u32) + 1);
            }
        } else if let Some(rest) = lower.strip_prefix('v') {
            let digits: String = rest
                .chars()
                .map(|c| if c.is_ascii_digit() { c } else { ' ' })
                .collect();
            let val: u32 = digits
                .split_whitespace()
                .enumerate()
                .map(|(i, d)| {
                    let parsed = d.parse::<u32>().unwrap_or(0);
                    if i == 0 { parsed * 100 } else { parsed }
                })
                .sum();
            best = best.max(val);
        }
    }
    best
}

fn is_excluded(tags: &[String], title: &str, policy: &OneG1RPolicy) -> bool {
    let joined = format!("{} {}", title, tags.join(" ")).to_ascii_lowercase();
    (policy.exclude_demos
        && (joined.contains("(demo") || joined.contains("(sample") || joined.contains("(kiosk")))
        || (policy.exclude_betas && joined.contains("(beta"))
        || (policy.exclude_protos && (joined.contains("(proto") || joined.contains("(preview")))
        || (policy.exclude_unlicensed && (joined.contains("(unl)") || joined.contains("(pirate)")))
}

fn region_score(item: &VaultItemRecord, tags: &[String], policy: &OneG1RPolicy) -> i32 {
    let regions_text = item
        .region
        .as_deref()
        .map(str::to_string)
        .unwrap_or_else(|| tags.join(", "));
    let lower = regions_text.to_ascii_lowercase();

    for (idx, reg) in policy.region_priority.iter().enumerate() {
        if lower.contains(&reg.to_ascii_lowercase()) {
            return (policy.region_priority.len() - idx) as i32 * 1000;
        }
    }
    if lower.is_empty() { 100 } else { 50 }
}

/// Non-destructively selects at most one best candidate per `(platform, canonical base title)`.
pub fn filter_one_game_one_rom(items: &[VaultItemRecord], policy: &OneG1RPolicy) -> OneG1RResult {
    let total_count = items.len() as u32;
    let mut best_by_key: BTreeMap<(String, String), (i64, VaultItemRecord)> = BTreeMap::new();

    for item in items {
        let name_source = item
            .canonical_title
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&item.title);
        let (base, tags) = extract_paren_tags(name_source);
        if is_excluded(&tags, &item.title, policy) {
            continue;
        }
        let key_title = if base.is_empty() {
            item.title.to_ascii_lowercase()
        } else {
            base
        };
        let key = (item.platform_id.clone().unwrap_or_default(), key_title);

        let reg = i64::from(region_score(item, &tags, policy));
        let rev = if policy.prefer_latest_revision {
            i64::from(parse_revision(&tags))
        } else {
            0
        };
        let dat_bonus = if item.dat_verified { 500_000 } else { 0 };
        let score = dat_bonus + reg * 100 + rev;

        match best_by_key.get(&key) {
            Some((prev_score, _)) if *prev_score >= score => {}
            _ => {
                best_by_key.insert(key, (score, item.clone()));
            }
        }
    }

    let mut kept_items: Vec<VaultItemRecord> =
        best_by_key.into_values().map(|(_, item)| item).collect();
    kept_items.sort_by(|a, b| {
        a.title
            .cmp(&b.title)
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    let kept_count = kept_items.len() as u32;

    OneG1RResult {
        total_count,
        kept_count,
        excluded_count: total_count.saturating_sub(kept_count),
        kept_items,
    }
}
