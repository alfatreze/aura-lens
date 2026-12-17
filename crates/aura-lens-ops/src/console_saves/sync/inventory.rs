//! An inventory is evidence of titles only. It never grants write access.
use super::{Roms, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
pub(super) struct Inventory {
    matched: usize,
    issues: Vec<Issue>,
}

#[derive(Serialize)]
struct Issue {
    code: String,
    reason: &'static str,
    aura: Vec<String>,
    lite: Vec<String>,
}

pub(super) fn compare(aura: &Roms, lite: &Roms) -> Inventory {
    let mut titles = BTreeMap::<&str, [Vec<(&str, &str)>; 2]>::new();
    for (index, device) in [aura, lite].into_iter().enumerate() {
        for (fingerprint, paths) in device {
            let code = fingerprint
                .split_once('-')
                .map_or(fingerprint.as_str(), |v| v.0);
            let side = &mut titles.entry(code).or_default()[index];
            side.extend(paths.iter().map(|p| (fingerprint.as_str(), p.as_str())));
        }
    }
    let mut inventory = Inventory::default();
    for (code, [a, b]) in titles {
        let reason = if a.len() > 1 || b.len() > 1 {
            "duplicate"
        } else if a.is_empty() {
            "only_lite"
        } else if b.is_empty() {
            "only_aura"
        } else if a[0].0 != b[0].0 {
            "revision"
        } else {
            inventory.matched += 1;
            continue;
        };
        let names =
            |files: Vec<(&str, &str)>| files.into_iter().map(|(_, p)| p.to_owned()).collect();
        inventory.issues.push(Issue {
            code: code.to_owned(),
            reason,
            aura: names(a),
            lite: names(b),
        });
    }
    inventory
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_missing_games_copies_and_revisions() {
        let side = |ids: &[&str]| {
            let mut list = Roms::new();
            for id in ids {
                list.entry(id.to_string())
                    .or_default()
                    .push(format!("{id}.nds"));
            }
            list
        };
        let a = side(&["AAAA-1", "BBBB-1", "CCCC-1", "DDDD-1", "DDDD-1"]);
        let b = side(&["AAAA-1", "BBBB-2", "DDDD-1", "EEEE-1"]);
        let result = compare(&a, &b);
        assert_eq!(result.matched, 1);
        assert_eq!(
            result.issues.iter().map(|i| i.reason).collect::<Vec<_>>(),
            ["revision", "only_aura", "duplicate", "only_lite"]
        );
        assert_eq!(compare(&a, &Roms::new()).issues.len(), 4);
    }
}
