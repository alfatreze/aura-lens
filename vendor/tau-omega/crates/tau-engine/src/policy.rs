//! 4-level policy inheritance (`Global → Platform → Core → Item`) with field-level locks (`D-027`).

use std::collections::BTreeMap;

/// Resolution precedence from broadest (`Global`) to most specific (`Item`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum PolicyScope {
    Global = 0,
    Platform = 1,
    Core = 2,
    Item = 3,
}

/// Origin of a policy or metadata field value.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum FieldProvenance {
    Default,
    Provider(String),
    UserEdit,
}

/// Single policy or metadata assignment bound to a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PolicyEntry {
    pub scope: PolicyScope,
    pub field_key: String,
    pub value_json: String,
    pub locked: bool,
    pub provenance: FieldProvenance,
}

/// Resolves overlapping policy entries for one item context (`Global < Platform < Core < Item`).
///
/// Locked user edits at a given scope cannot be overwritten by an external provider entry at the same scope.
pub fn resolve_entries(entries: &[PolicyEntry]) -> BTreeMap<String, PolicyEntry> {
    let mut resolved: BTreeMap<String, PolicyEntry> = BTreeMap::new();
    for candidate in entries {
        match resolved.get(&candidate.field_key) {
            None => {
                resolved.insert(candidate.field_key.clone(), candidate.clone());
            }
            Some(existing) => {
                if candidate.scope > existing.scope {
                    if existing.locked
                        && matches!(candidate.provenance, FieldProvenance::Provider(_))
                    {
                        continue;
                    }
                    resolved.insert(candidate.field_key.clone(), candidate.clone());
                } else if candidate.scope == existing.scope {
                    let existing_user_locked =
                        existing.locked && existing.provenance == FieldProvenance::UserEdit;
                    let provider_update =
                        matches!(candidate.provenance, FieldProvenance::Provider(_));
                    if existing_user_locked && provider_update {
                        continue;
                    }
                    if candidate.provenance == FieldProvenance::UserEdit || !existing.locked {
                        resolved.insert(candidate.field_key.clone(), candidate.clone());
                    }
                }
            }
        }
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specific_scope_overrides_broader_unless_locked_against_provider() {
        let entries = vec![
            PolicyEntry {
                scope: PolicyScope::Global,
                field_key: "art.priority".into(),
                value_json: "\"boxart\"".into(),
                locked: false,
                provenance: FieldProvenance::Default,
            },
            PolicyEntry {
                scope: PolicyScope::Platform,
                field_key: "art.priority".into(),
                value_json: "\"title\"".into(),
                locked: true,
                provenance: FieldProvenance::UserEdit,
            },
            PolicyEntry {
                scope: PolicyScope::Core,
                field_key: "art.priority".into(),
                value_json: "\"snap\"".into(),
                locked: false,
                provenance: FieldProvenance::Provider("libretro".into()),
            },
            PolicyEntry {
                scope: PolicyScope::Item,
                field_key: "region".into(),
                value_json: "\"JP\"".into(),
                locked: false,
                provenance: FieldProvenance::UserEdit,
            },
        ];

        let map = resolve_entries(&entries);
        assert_eq!(map["art.priority"].value_json, "\"title\"");
        assert_eq!(map["region"].value_json, "\"JP\"");
    }
}
