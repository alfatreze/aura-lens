//! Signed hardware restrictions for exact release bytes. Package provenance,
//! binary validation, card identity and operator confirmation remain independent.
use super::{ConsoleModel, compatible, safe, valid_file};
use ring::signature;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::OnceLock};

const KEY: &[u8] = include_bytes!("compatibility/dev-public.der");
const RULES: &[u8] = include_bytes!("compatibility/rules.json");
const SIG: &[u8] = include_bytes!("compatibility/rules.sig");
const INVALID: &str =
    "The signed homebrew compatibility list is invalid. Reinstall Lens before copying apps.";

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Pin {
    repo: String,
    tag: String,
    file: String,
    sha256: String,
    target: String,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Dedicated {
    file: String,
    sha256: String,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: u32,
    releases: Vec<Pin>,
    dedicated: Vec<Dedicated>,
}

#[derive(Serialize, Debug, PartialEq)]
pub(super) struct Evidence {
    rule: String,
    signed_match: bool,
    #[serde(skip)]
    model: ConsoleModel,
}

impl Evidence {
    pub(super) fn required_model(&self) -> Option<ConsoleModel> {
        match self.rule.as_str() {
            "new" => Some(ConsoleModel::New3ds),
            "old" => Some(ConsoleModel::Old3ds),
            _ => None,
        }
    }

    pub(super) fn recheck(
        &self,
        repo: &str,
        tag: &str,
        file: &str,
        sha: &str,
        console: bool,
    ) -> Result<(), String> {
        let checked = policy()?.evaluate(repo, tag, file, sha, &self.rule)?;
        if checked.confirm(console, self.model)? != *self {
            return Err("The release changed. Review compatibility again.".into());
        }
        Ok(())
    }
}

pub(super) fn policy() -> Result<&'static Policy, String> {
    static VALIDATED: OnceLock<Result<Policy, &'static str>> = OnceLock::new();
    VALIDATED
        .get_or_init(|| verify(RULES, SIG))
        .as_ref()
        .map_err(|msg| msg.to_string())
}

fn verify(data: &[u8], sig: &[u8]) -> Result<Policy, &'static str> {
    if data.is_empty() || data.len() > 512 * 1024 || sig.len() != 256 {
        return Err(INVALID);
    }
    let message = [b"aura.lens.homebrew.v1\n".as_slice(), data].concat();
    signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, KEY)
        .verify(&message, sig)
        .map_err(|_| INVALID)?;
    decode(data)
}

fn decode(data: &[u8]) -> Result<Policy, &'static str> {
    let list: Policy = serde_json::from_slice(data).map_err(|_| INVALID)?;
    let mut keys = HashSet::new();
    let mut used = HashSet::new();
    let mut unique_hash = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            && used.insert(s.to_owned())
    };
    if list.schema != 1 || list.dedicated.is_empty() {
        return Err(INVALID);
    }
    for entry in &list.dedicated {
        if !safe(&entry.file) || !unique_hash(&entry.sha256) {
            return Err(INVALID);
        }
    }
    for pin in &list.releases {
        if pin.repo.split('/').count() != 2
            || !pin.repo.split('/').all(safe)
            || !safe(&pin.tag)
            || !valid_file(&pin.file)
            || !valid_target(&pin.target, &pin.file)
            || !unique_hash(&pin.sha256)
            || !keys.insert((
                pin.repo.to_ascii_lowercase(),
                pin.tag.clone(),
                pin.file.to_ascii_lowercase(),
            ))
        {
            return Err(INVALID);
        }
    }
    Ok(list)
}

fn valid_target(rule: &str, file: &str) -> bool {
    if file.ends_with(".nds") {
        matches!(rule, "ds" | "dsi")
    } else {
        matches!(rule, "3ds" | "old" | "new")
    }
}

pub(super) struct Decision {
    rule: String,
    signed_match: bool,
}
impl Decision {
    pub(super) fn confirm(self, console: bool, model: ConsoleModel) -> Result<Evidence, String> {
        if !compatible(&self.rule, console, model) {
            let requirement = match self.rule.as_str() {
                "new" => "a New 3DS or New 2DS",
                "old" => "an original 3DS or 2DS",
                "dsi" => "DSi mode on a console SD card",
                _ => "a compatible console SD card",
            };
            let source = if self.signed_match {
                "The signed compatibility check"
            } else {
                "The release check"
            };
            return Err(format!(
                "{source} requires {requirement}. Check the target model before copying."
            ));
        }
        Ok(Evidence {
            rule: self.rule,
            signed_match: self.signed_match,
            model,
        })
    }
}

impl Policy {
    // All restrictions are additive. A signed generic 3DS family match, for
    // example, never clears a newer model restriction in the current catalog.
    pub(super) fn evaluate(
        &self,
        repo: &str,
        tag: &str,
        file: &str,
        sha: &str,
        observed: &str,
    ) -> Result<Decision, String> {
        if self.dedicated.iter().any(|e| e.sha256 == sha) {
            return Err("This file is part of Aura or Lumen. Use the launcher setup in Software or Startup.".into());
        }
        if !valid_target(observed, file) {
            return Err("Unsupported platform for this release.".into());
        }
        let mut matched = None;
        for pin in &self.releases {
            let release = pin.repo.eq_ignore_ascii_case(repo)
                && pin.tag == tag
                && pin.file.eq_ignore_ascii_case(file);
            if release && pin.sha256 != sha {
                return Err("This release changed after its compatibility review. Check the original project and update Lens before copying.".into());
            }
            if pin.sha256 == sha {
                if !release {
                    return Err("These bytes belong to a different reviewed release. Check the source, tag and filename.".into());
                }
                matched = Some(pin.target.as_str());
            }
        }
        let rule =
            match (observed, matched) {
                (rule, None) => rule,
                ("new", Some("old")) | ("old", Some("new")) => return Err(
                    "The signed rule conflicts with the catalog model. Check the original release."
                        .into(),
                ),
                ("3ds" | "ds", Some(rule)) => rule,
                (rule, Some(_)) => rule,
            };
        Ok(Decision {
            rule: rule.to_string(),
            signed_match: matched.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_are_required_and_bound_to_the_exact_document() {
        assert!(verify(RULES, SIG).is_ok());
        let mut tampered = RULES.to_vec();
        tampered.push(b' ');
        assert!(verify(&tampered, SIG).is_err());
        let mut bad = SIG.to_vec();
        bad[0] ^= 1;
        assert!(verify(RULES, &bad).is_err());
        assert!(verify(RULES, &[]).is_err());
    }
    #[test]
    fn reject_ambiguous_or_malformed_policy_entries() {
        let valid: serde_json::Value = serde_json::from_slice(RULES).unwrap();
        let mut data = valid.clone();
        let mut duplicate = valid["releases"][0].clone();
        duplicate["sha256"] = serde_json::json!("a".repeat(64));
        data["releases"].as_array_mut().unwrap().push(duplicate);
        assert!(decode(&serde_json::to_vec(&data).unwrap()).is_err());
        for target in ["ds", "dsi", "unspecified"] {
            let mut data = valid.clone();
            data["releases"][0]["target"] = target.into();
            assert!(decode(&serde_json::to_vec(&data).unwrap()).is_err());
        }
    }
    #[test]
    fn exact_release_and_fallback_are_distinguished() {
        let rules = policy().unwrap();
        let hash = "4d4fc5ef0532a263fe8ad633854d82cdc374175e375a0ea049f34b4a417ec3c8";
        let lookup = |repo: &str, tag: &str, file: &str, sha: &str| {
            rules.evaluate(repo, tag, file, sha, "3ds")
        };
        let exact = lookup("mtheall/ftpd", "v3.2.1", "ftpd.cia", hash)
            .unwrap()
            .confirm(true, ConsoleModel::Old3ds)
            .unwrap();
        assert!(exact.signed_match);
        exact
            .recheck("mtheall/ftpd", "v3.2.1", "ftpd.cia", hash, true)
            .unwrap();
        let other = "1".repeat(64);
        assert!(lookup("mtheall/ftpd", "v3.2.1", "ftpd.cia", &other).is_err());
        assert!(lookup("Other/Fork", "v3.2.1", "ftpd.cia", hash).is_err());
        assert!(lookup("mtheall/ftpd", "v3.2.1", "other.cia", hash).is_err());
        assert!(lookup("mtheall/ftpd", "v3.2.2", "ftpd.cia", hash).is_err());
        assert!(
            !lookup("mtheall/ftpd", "v3.2.2", "ftpd.cia", &other)
                .unwrap()
                .signed_match
        );
        for entry in &rules.dedicated {
            assert!(lookup("Other/Fork", "v1", "renamed.3dsx", &entry.sha256).is_err());
        }
    }
    #[test]
    fn a_signed_rule_only_tightens_hardware_requirements() {
        let mut list = verify(RULES, SIG).unwrap();
        let hash = list.releases[0].sha256.clone();
        list.releases[0].target = "new".into();
        let check = |hint: &str| list.evaluate("mtheall/ftpd", "v3.2.1", "ftpd.cia", &hash, hint);
        assert!(check("old").is_err());
        for model in [ConsoleModel::Unknown, ConsoleModel::Old3ds] {
            assert!(check("3ds").unwrap().confirm(true, model).is_err());
        }
        assert_eq!(
            check("3ds")
                .unwrap()
                .confirm(true, ConsoleModel::New3ds)
                .unwrap()
                .required_model(),
            Some(ConsoleModel::New3ds)
        );
        list.releases[0].target = "3ds".into();
        assert!(
            list.evaluate("mtheall/ftpd", "v3.2.1", "ftpd.cia", &hash, "new")
                .unwrap()
                .confirm(true, ConsoleModel::Old3ds)
                .is_err()
        );
        list.releases[0].file = "demo.nds".into();
        list.releases[0].target = "dsi".into();
        assert!(
            list.evaluate("mtheall/ftpd", "v3.2.1", "demo.nds", &hash, "ds")
                .unwrap()
                .confirm(false, ConsoleModel::Unknown)
                .is_err()
        );
    }
}
