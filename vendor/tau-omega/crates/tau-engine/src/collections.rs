//! Manual & rule-based Smart Collections domain models and pure evaluators (`D-027`).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum CollectionKind {
    #[default]
    Manual,
    Smart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SmartRuleMatch {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SmartRuleField {
    Platform,
    Title,
    Region,
    Status,
    HasMods,
    DatVerified,
    HasInternalId,
    HasPatchOnSync,
    ModCategory,
    Tag,
    SizeMb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SmartRuleOp {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    GreaterThan,
    LessThan,
    IsTrue,
    IsFalse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SmartRule {
    pub field: SmartRuleField,
    pub op: SmartRuleOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibraryCollectionRecord {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub kind: CollectionKind,
    pub is_builtin: bool,
    pub match_mode: SmartRuleMatch,
    #[cfg_attr(feature = "serde", serde(default))]
    pub rules: Vec<SmartRule>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub item_keys: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at_unix: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at_unix: i64,
}

/// Lightweight game summary used by the pure Rust smart-collection rule evaluator.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CollectionEvalCandidate {
    pub platform_id: String,
    pub title: String,
    pub region: String,
    pub status: Option<String>,
    pub has_mods: bool,
    pub dat_verified: bool,
    pub has_internal_id: bool,
    pub has_patch_on_sync: bool,
    pub mod_categories: Vec<String>,
    pub tags: Vec<String>,
    pub size_mb: f64,
}

fn eval_text(actual: &str, op: SmartRuleOp, target: &str) -> bool {
    let a = actual.trim().to_ascii_lowercase();
    let t = target.trim().to_ascii_lowercase();
    match op {
        SmartRuleOp::Equals => a == t,
        SmartRuleOp::NotEquals => a != t,
        SmartRuleOp::Contains => !t.is_empty() && a.contains(&t),
        SmartRuleOp::NotContains => t.is_empty() || !a.contains(&t),
        SmartRuleOp::IsTrue => !a.is_empty(),
        SmartRuleOp::IsFalse => a.is_empty(),
        SmartRuleOp::GreaterThan | SmartRuleOp::LessThan => false,
    }
}

fn eval_list(items: &[String], op: SmartRuleOp, target: &str) -> bool {
    let t = target.trim().to_ascii_lowercase();
    match op {
        SmartRuleOp::Equals => items.iter().any(|s| s.trim().to_ascii_lowercase() == t),
        SmartRuleOp::NotEquals => items.iter().all(|s| s.trim().to_ascii_lowercase() != t),
        SmartRuleOp::Contains => {
            !t.is_empty() && items.iter().any(|s| s.to_ascii_lowercase().contains(&t))
        }
        SmartRuleOp::NotContains => {
            t.is_empty() || items.iter().all(|s| !s.to_ascii_lowercase().contains(&t))
        }
        SmartRuleOp::IsTrue => !items.is_empty(),
        SmartRuleOp::IsFalse => items.is_empty(),
        SmartRuleOp::GreaterThan | SmartRuleOp::LessThan => false,
    }
}

fn eval_bool(flag: bool, op: SmartRuleOp, target: &str) -> bool {
    match op {
        SmartRuleOp::IsTrue => flag,
        SmartRuleOp::IsFalse => !flag,
        SmartRuleOp::Equals => {
            let t = target.trim().to_ascii_lowercase();
            let want = matches!(t.as_str(), "true" | "1" | "yes");
            flag == want
        }
        SmartRuleOp::NotEquals => {
            let t = target.trim().to_ascii_lowercase();
            let want = matches!(t.as_str(), "true" | "1" | "yes");
            flag != want
        }
        _ => false,
    }
}

fn eval_rule(rule: &SmartRule, c: &CollectionEvalCandidate) -> bool {
    match rule.field {
        SmartRuleField::Platform => eval_text(&c.platform_id, rule.op, &rule.value),
        SmartRuleField::Title => eval_text(&c.title, rule.op, &rule.value),
        SmartRuleField::Region => eval_text(&c.region, rule.op, &rule.value),
        SmartRuleField::Status => {
            eval_text(c.status.as_deref().unwrap_or(""), rule.op, &rule.value)
        }
        SmartRuleField::HasMods => eval_bool(c.has_mods, rule.op, &rule.value),
        SmartRuleField::DatVerified => eval_bool(c.dat_verified, rule.op, &rule.value),
        SmartRuleField::HasInternalId => eval_bool(c.has_internal_id, rule.op, &rule.value),
        SmartRuleField::HasPatchOnSync => eval_bool(c.has_patch_on_sync, rule.op, &rule.value),
        SmartRuleField::ModCategory => eval_list(&c.mod_categories, rule.op, &rule.value),
        SmartRuleField::Tag => eval_list(&c.tags, rule.op, &rule.value),
        SmartRuleField::SizeMb => {
            let Ok(threshold) = rule.value.trim().parse::<f64>() else {
                return false;
            };
            match rule.op {
                SmartRuleOp::GreaterThan => c.size_mb > threshold,
                SmartRuleOp::LessThan => c.size_mb < threshold,
                SmartRuleOp::Equals => (c.size_mb - threshold).abs() < 0.01,
                SmartRuleOp::NotEquals => (c.size_mb - threshold).abs() >= 0.01,
                _ => false,
            }
        }
    }
}

/// Evaluates whether `candidate` satisfies the smart collection rules.
pub fn evaluate_smart_collection(
    match_mode: SmartRuleMatch,
    rules: &[SmartRule],
    candidate: &CollectionEvalCandidate,
) -> bool {
    if rules.is_empty() {
        return false;
    }
    match match_mode {
        SmartRuleMatch::All => rules.iter().all(|r| eval_rule(r, candidate)),
        SmartRuleMatch::Any => rules.iter().any(|r| eval_rule(r, candidate)),
    }
}

/// Seven curated built-in Smart Collections always available in the Library.
pub fn builtin_smart_collections() -> Vec<LibraryCollectionRecord> {
    let mk = |id: &str,
              name: &str,
              desc: &str,
              icon: &str,
              match_mode: SmartRuleMatch,
              rules: Vec<SmartRule>| LibraryCollectionRecord {
        id: id.into(),
        name: name.into(),
        description: Some(desc.into()),
        icon: Some(icon.into()),
        kind: CollectionKind::Smart,
        is_builtin: true,
        match_mode,
        rules,
        item_keys: Vec::new(),
        created_at_unix: 0,
        updated_at_unix: 0,
    };

    vec![
        mk(
            "builtin-now-playing",
            "Now Playing",
            "Games actively marked as Now Playing.",
            "game-controller",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::Status,
                op: SmartRuleOp::Equals,
                value: "now_playing".into(),
            }],
        ),
        mk(
            "builtin-backlog",
            "Backlog",
            "Queued games ready for your next playthrough.",
            "clock",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::Status,
                op: SmartRuleOp::Equals,
                value: "backlogged".into(),
            }],
        ),
        mk(
            "builtin-completed",
            "Completed 100%",
            "Games finished to 100% completion.",
            "trophy",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::Status,
                op: SmartRuleOp::Equals,
                value: "completed_100".into(),
            }],
        ),
        mk(
            "builtin-mods-and-patches",
            "Games with Mods & Patches",
            "Titles with linked mod ROMs or virtual patch-on-sync recipes.",
            "stack",
            SmartRuleMatch::Any,
            vec![
                SmartRule {
                    field: SmartRuleField::HasMods,
                    op: SmartRuleOp::IsTrue,
                    value: String::new(),
                },
                SmartRule {
                    field: SmartRuleField::HasPatchOnSync,
                    op: SmartRuleOp::IsTrue,
                    value: String::new(),
                },
            ],
        ),
        mk(
            "builtin-verified",
            "DAT Hash Verified",
            "Clean ROM dumps verified against No-Intro / Redump / Hasheous.",
            "check",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::DatVerified,
                op: SmartRuleOp::IsTrue,
                value: String::new(),
            }],
        ),
        mk(
            "builtin-needs-verification",
            "Needs Verification",
            "Games without a verified DAT / Hasheous checksum yet.",
            "warning",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::DatVerified,
                op: SmartRuleOp::IsFalse,
                value: String::new(),
            }],
        ),
        mk(
            "builtin-missing-internal-id",
            "Missing Internal ID",
            "Games whose cartridge or disc internal serial hasn't been extracted.",
            "sparkle",
            SmartRuleMatch::All,
            vec![SmartRule {
                field: SmartRuleField::HasInternalId,
                op: SmartRuleOp::IsFalse,
                value: String::new(),
            }],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CollectionEvalCandidate {
        CollectionEvalCandidate {
            platform_id: "snes".into(),
            title: "Chrono Trigger (USA)".into(),
            region: "USA".into(),
            status: Some("now_playing".into()),
            has_mods: true,
            dat_verified: true,
            has_internal_id: true,
            has_patch_on_sync: true,
            mod_categories: vec!["Translation".into(), "MSU-1".into()],
            tags: vec!["rpg".into(), "classic".into()],
            size_mb: 4.5,
        }
    }

    #[test]
    fn evaluates_all_and_any_modes_across_fields() {
        let c = sample();
        let all_rules = vec![
            SmartRule {
                field: SmartRuleField::Platform,
                op: SmartRuleOp::Equals,
                value: "SNES".into(),
            },
            SmartRule {
                field: SmartRuleField::Title,
                op: SmartRuleOp::Contains,
                value: "chrono".into(),
            },
            SmartRule {
                field: SmartRuleField::Region,
                op: SmartRuleOp::NotEquals,
                value: "Japan".into(),
            },
            SmartRule {
                field: SmartRuleField::Status,
                op: SmartRuleOp::Equals,
                value: "now_playing".into(),
            },
            SmartRule {
                field: SmartRuleField::HasMods,
                op: SmartRuleOp::IsTrue,
                value: String::new(),
            },
            SmartRule {
                field: SmartRuleField::DatVerified,
                op: SmartRuleOp::IsTrue,
                value: String::new(),
            },
            SmartRule {
                field: SmartRuleField::HasInternalId,
                op: SmartRuleOp::IsTrue,
                value: String::new(),
            },
            SmartRule {
                field: SmartRuleField::HasPatchOnSync,
                op: SmartRuleOp::IsTrue,
                value: String::new(),
            },
            SmartRule {
                field: SmartRuleField::ModCategory,
                op: SmartRuleOp::Contains,
                value: "trans".into(),
            },
            SmartRule {
                field: SmartRuleField::Tag,
                op: SmartRuleOp::Equals,
                value: "RPG".into(),
            },
            SmartRule {
                field: SmartRuleField::SizeMb,
                op: SmartRuleOp::GreaterThan,
                value: "4".into(),
            },
            SmartRule {
                field: SmartRuleField::SizeMb,
                op: SmartRuleOp::LessThan,
                value: "8".into(),
            },
        ];
        assert!(evaluate_smart_collection(
            SmartRuleMatch::All,
            &all_rules,
            &c
        ));

        let mixed = vec![
            SmartRule {
                field: SmartRuleField::Platform,
                op: SmartRuleOp::Equals,
                value: "gba".into(),
            },
            SmartRule {
                field: SmartRuleField::Tag,
                op: SmartRuleOp::NotContains,
                value: "multiplayer".into(),
            },
        ];
        assert!(!evaluate_smart_collection(SmartRuleMatch::All, &mixed, &c));
        assert!(evaluate_smart_collection(SmartRuleMatch::Any, &mixed, &c));
        assert!(!evaluate_smart_collection(SmartRuleMatch::All, &[], &c));
    }

    #[test]
    fn builtin_collections_cover_core_workflows() {
        let builtins = builtin_smart_collections();
        assert_eq!(builtins.len(), 7);
        let c = sample();
        let now_playing = builtins
            .iter()
            .find(|b| b.id == "builtin-now-playing")
            .unwrap();
        assert!(evaluate_smart_collection(
            now_playing.match_mode,
            &now_playing.rules,
            &c
        ));
        let needs_verif = builtins
            .iter()
            .find(|b| b.id == "builtin-needs-verification")
            .unwrap();
        assert!(!evaluate_smart_collection(
            needs_verif.match_mode,
            &needs_verif.rules,
            &c
        ));
    }
}
