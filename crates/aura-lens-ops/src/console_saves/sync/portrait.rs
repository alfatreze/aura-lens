//! ALP1 is a fixed-size console texture, not an uploaded image file.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

const PIXELS: usize = 32 * 32 * 2;
const SIZE: usize = 16 + PIXELS + 4;
const INVALID: &str = "Choose a valid 32 × 32 profile portrait.";

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Portrait {
    pub set: u8,
    pub pixels: String,
}

fn path(uid: &str) -> Option<String> {
    (uid.len() == 8 && is_strict_uid8_token(uid) && uid == sanitize_uid8(uid))
        .then(|| format!("_aura/p/{uid}/portrait.bin"))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn valid(set: u8, pixels: &[u8]) -> bool {
    matches!(set, 0..=9 | 255)
        && pixels.len() == PIXELS
        && pixels.chunks_exact(2).all(|p| p[1] & 0x80 != 0)
}

impl Portrait {
    pub(super) fn encode(&self, p: &UserProfile) -> Result<Vec<u8>> {
        if path(&p.uid8).is_none()
            || p.avatar_id >= 12
            || self.pixels.len() != PIXELS.div_ceil(3) * 4
        {
            return Err(INVALID.into());
        }
        let pixels = STANDARD.decode(&self.pixels).map_err(|_| INVALID)?;
        if !valid(self.set, &pixels) {
            return Err(INVALID.into());
        }
        let mut bytes = Vec::with_capacity(SIZE);
        bytes.extend_from_slice(b"ALP1");
        bytes.extend_from_slice(p.uid8.as_bytes());
        bytes.extend_from_slice(&[p.avatar_id, self.set, 0, 0]);
        bytes.extend_from_slice(&pixels);
        bytes.extend_from_slice(&crc32(&bytes).to_le_bytes());
        Ok(bytes)
    }

    fn decode(bytes: &[u8], p: &UserProfile) -> Option<Self> {
        if bytes.len() != SIZE
            || &bytes[..4] != b"ALP1"
            || &bytes[4..12] != p.uid8.as_bytes()
            || bytes[12] >= 12
            || bytes[12] != p.avatar_id
            || bytes[14..16] != [0, 0]
            || bytes[SIZE - 4..] != crc32(&bytes[..SIZE - 4]).to_le_bytes()
        {
            return None;
        }
        let set = bytes[13];
        let pixels = &bytes[16..SIZE - 4];
        valid(set, pixels).then(|| Self {
            set,
            pixels: STANDARD.encode(pixels),
        })
    }
}

// Absence, invalid data or an older receiver means the built-in avatar is used.
// Writes below independently re-read and fingerprint the existing file.
pub(super) fn read(device: &mut Device, p: &UserProfile) -> Option<Portrait> {
    let bytes = device.get(&path(&p.uid8)?, SIZE as u64).ok()??;
    Portrait::decode(&bytes, p)
}

pub fn card_portrait(root: &Path, profile: &UserProfile) -> Option<Portrait> {
    if !fs::symlink_metadata(root).ok()?.is_dir() {
        return None;
    }
    read(&mut Device::Local(root.to_owned()), profile)
}

pub(super) fn plan(
    sides: &mut [Side; 2],
    players: [&UserProfile; 2],
    proposed: &Portrait,
    changes: &mut Vec<Change>,
) -> Result<()> {
    for (dest, p) in players.into_iter().enumerate() {
        let path =
            path(&p.uid8).ok_or("Both players need an eight-character ID to sync a portrait.")?;
        let data = proposed.encode(p)?;
        let d = &mut sides[dest].d;
        let old = d.get(&path, SIZE as u64)?;
        if old.as_deref() == Some(&data) {
            continue;
        }
        for suffix in [".part", ".bak", ".lens-part", ".lens-bak"] {
            if d.exists(&format!("{path}{suffix}"))? {
                return Err(
                    "Finish recovering the interrupted portrait copy before syncing.".into(),
                );
            }
        }
        changes.push(Change {
            dest,
            path,
            old: fingerprint(&old),
            data,
            retire_checksum: None,
        });
    }
    Ok(())
}

// The profile list must be committed before installing a texture for a new
// avatar. Check again on both transports, even when no name/avatar edit ran.
pub(super) fn check_slot(device: &mut Device, change: &Change) -> Result<()> {
    if !change.path.ends_with("/portrait.bin") {
        return Ok(());
    }
    let raw = device
        .get(PROFILES_MANIFEST_REL, SMALL)?
        .ok_or("Player list missing.")?;
    let manifest = parse_profiles_manifest(text(&raw)?).map_err(|e| e.message)?;
    if manifest.profiles.iter().any(|p| {
        path(&p.uid8).as_ref() == Some(&change.path) && Portrait::decode(&change.data, p).is_some()
    }) {
        Ok(())
    } else {
        Err("The portrait no longer matches the player. Compare again.".into())
    }
}

#[cfg(test)]
pub(super) fn fixture() -> Portrait {
    let mut pixels = Vec::new();
    for y in 0u16..32 {
        for x in 0u16..32 {
            pixels.extend_from_slice(&(0x8000 | x | (y << 5) | ((x ^ y) << 10)).to_le_bytes());
        }
    }
    Portrait {
        set: 9,
        pixels: STANDARD.encode(pixels),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{connection, put, select};
    use super::*;
    const PROFILE: &str = "_aura/p/owner001/profile.json";
    const PORTRAIT: &str = "_aura/p/owner001/portrait.bin";
    fn approval(view: Pair) -> Approval {
        Approval {
            token: view.token,
            choices: BTreeMap::new(),
            tracked: None,
        }
    }
    fn owner(root: &Path) -> UserProfile {
        parse_profiles_manifest(&fs::read_to_string(root.join(PROFILES_MANIFEST_REL)).unwrap())
            .unwrap()
            .profiles
            .remove(0)
    }
    fn custom(root: &Path) -> UserProfile {
        let mut m = default_profiles_manifest();
        let p = &mut m.profiles[0];
        p.display_name = "Sky".into();
        p.avatar_id = 3;
        p.theme_id = "sakura-light".into();
        p.backdrop_fx_id = "silk-wave".into();
        p.language_override = 2;
        p.pin_combo = "ABAB".into();
        let p = p.clone();
        put(root, PROFILES_MANIFEST_REL, &json(&m).unwrap());
        p
    }
    #[test]
    fn golden_opaque_texture_matches_aura_and_rejects_bad_headers_pixels_and_crc() {
        let mut profile = default_owner_profile();
        profile.avatar_id = 3;
        let art = fixture();
        let bytes = art.encode(&profile).unwrap();
        assert_eq!(bytes.len(), 2068);
        assert_eq!(
            sha256_hex(&bytes),
            "a4381fd47ad33c9f1a478f171ddc2083cf01add1db07603b75a1fb8ad670a286"
        );
        assert!(Portrait::decode(&bytes, &profile) == Some(art.clone()));
        for (index, value) in [
            (0, 0),
            (4, b'z'),
            (12, 4),
            (13, 10),
            (14, 1),
            (15, 1),
            (17, 0),
        ] {
            let mut bad = bytes.clone();
            bad[index] = value;
            let crc = crc32(&bad[..SIZE - 4]).to_le_bytes();
            bad[SIZE - 4..].copy_from_slice(&crc);
            assert!(Portrait::decode(&bad, &profile).is_none());
        }
        let mut bad = bytes.clone();
        bad[200] ^= 1;
        assert!(Portrait::decode(&bad, &profile).is_none());
        assert!(Portrait::decode(&bytes[..SIZE - 1], &profile).is_none());
        for v in [
            Portrait {
                set: 10,
                ..art.clone()
            },
            Portrait {
                set: 255,
                pixels: STANDARD.encode([0; PIXELS]),
            },
            Portrait {
                set: 1,
                pixels: "*".repeat(2732),
            },
            Portrait {
                set: 1,
                pixels: String::new(),
            },
        ] {
            assert!(v.encode(&profile).is_err());
        }
        for uid in ["bad", "../guest", "OWNER001"] {
            profile.uid8 = uid.into();
            assert!(art.encode(&profile).is_err());
        }
    }

    #[test]
    fn preferences_opt_in_preserves_both_destination_security_and_custom_fields() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let b = Path::new(&c.lite);
        let src = custom(a);
        let current = owner(b);
        let mut mirror = serde_json::to_value(&current).unwrap();
        mirror["localDeviceOnly"] = true.into();
        mirror["exitComboKeys"] = 256.into();
        mirror["pinCombo"] = "YXYX".into();
        put(b, PROFILE, &json(&mirror).unwrap());
        let legacy: Selection = serde_json::from_str(
            r#"{"aura":"owner001","lite":"owner001","identity":"aura","games":false}"#,
        )
        .unwrap();
        let run = |s: Selection, request| super::run(c.clone(), Some(s), request, t.path());
        let view = run(legacy.clone(), None).unwrap();
        assert_eq!(view.players[1].theme, current.theme_id);
        assert!(view.players.iter().all(|p| p.portrait.is_none()));
        run(legacy.clone(), Some(approval(view))).unwrap();
        let p = owner(b);
        assert_eq!(p.display_name, src.display_name);
        assert_eq!(p.theme_id, current.theme_id);
        assert_eq!(p.language_override, current.language_override);
        assert!(!b.join(PORTRAIT).exists());
        let s = Selection {
            preferences: true,
            ..legacy
        };
        let view = run(s.clone(), None).unwrap();
        assert_eq!(view.players[1].theme, src.theme_id);
        assert_eq!(view.players[1].backdrop, src.backdrop_fx_id);
        assert_eq!(view.players[1].language, src.language_override);
        run(s, Some(approval(view))).unwrap();
        let p = owner(b);
        assert_eq!(p.theme_id, src.theme_id);
        assert_eq!(p.backdrop_fx_id, src.backdrop_fx_id);
        assert_eq!(p.language_override, src.language_override);
        assert_eq!(p.pin_combo, current.pin_combo);
        assert_eq!(p.exit_combo_keys, current.exit_combo_keys);
        assert_eq!(p.is_owner, current.is_owner);
        let mirror: serde_json::Value =
            serde_json::from_slice(&fs::read(b.join(PROFILE)).unwrap()).unwrap();
        assert_eq!(mirror["pinCombo"], "YXYX");
        assert_eq!(mirror["exitComboKeys"], 256);
        assert_eq!(mirror["themeId"], src.theme_id);
        assert_eq!(mirror["localDeviceOnly"], true);
        assert_eq!(owner(a), src);
    }

    #[test]
    fn bilateral_portrait_is_reviewed_backed_up_and_bound_to_each_uid_and_slot() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let b = Path::new(&c.lite);
        let src = custom(a);
        let old = fixture().encode(&owner(b)).unwrap();
        put(b, PORTRAIT, &old);
        let art = Portrait {
            set: 255,
            ..fixture()
        };
        let s = Selection {
            identity: "aura".into(),
            games: false,
            portrait: Some(art.clone()),
            ..select()
        };
        let run = |s: Selection, request| super::run(c.clone(), Some(s), request, t.path());
        let view = run(s.clone(), None).unwrap();
        assert!(view
            .players
            .iter()
            .all(|p| p.portrait.as_ref() == Some(&art)));
        assert!(view.aura[0].portrait.is_none());
        assert!(view.lite[0].portrait.as_ref() == Some(&fixture()));
        assert!(!a.join(PORTRAIT).exists());
        assert!(run(
            Selection {
                portrait: Some(fixture()),
                ..s.clone()
            },
            Some(approval(view))
        )
        .is_err());
        let view = run(s.clone(), None).unwrap();
        put(a, PORTRAIT, &fixture().encode(&src).unwrap());
        assert!(run(s.clone(), Some(approval(view))).is_err());
        assert_eq!(fs::read(b.join(PORTRAIT)).unwrap(), old);
        let applied = run(s.clone(), Some(approval(run(s.clone(), None).unwrap()))).unwrap();
        assert!(card_portrait(a, &src).as_ref() == Some(&art));
        assert!(card_portrait(b, &owner(b)).as_ref() == Some(&art));
        let backup = std::path::PathBuf::from(applied.backup.unwrap());
        assert_eq!(
            fs::read(backup.join("Aura Lite").join(PORTRAIT)).unwrap(),
            old
        );
        assert_eq!(
            fs::read(backup.join("Aura").join(PORTRAIT)).unwrap(),
            fixture().encode(&src).unwrap()
        );
        let same = run(s.clone(), Some(approval(run(s.clone(), None).unwrap()))).unwrap();
        assert!(same.backup.is_none());
        assert!(run(
            Selection {
                identity: "keep".into(),
                ..s
            },
            None
        )
        .is_err());
    }

    #[test]
    fn new_guest_gets_personal_texture_under_own_uid_only() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let b = Path::new(&c.lite);
        let src = custom(b);
        let mut m = default_profiles_manifest();
        m.profiles[0].display_name = "Local".into();
        put(a, PROFILES_MANIFEST_REL, &json(&m).unwrap());
        let art = fixture();
        let s = Selection {
            identity: "lite".into(),
            preferences: true,
            games: false,
            portrait: Some(art.clone()),
            aura: String::new(),
            ..select()
        };
        let run = |request| super::run(c.clone(), Some(s.clone()), request, t.path());
        run(Some(approval(run(None).unwrap()))).unwrap();
        let guest =
            parse_profiles_manifest(&fs::read_to_string(a.join(PROFILES_MANIFEST_REL)).unwrap())
                .unwrap()
                .profiles
                .remove(1);
        assert!(guest.pin_combo.is_empty() && !guest.is_owner && guest.uid8 != src.uid8);
        assert!(card_portrait(a, &guest).as_ref() == Some(&art));
        assert!(card_portrait(b, &src).as_ref() == Some(&art));
        assert!(!a.join(PORTRAIT).exists());
        assert_eq!(guest.theme_id, src.theme_id);
    }

    #[test]
    fn pending_portrait_operations_stop_identity_changes_before_the_first_write() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let b = Path::new(&c.lite);
        custom(a);
        let original = owner(b);
        let s = Selection {
            identity: "aura".into(),
            games: false,
            portrait: Some(fixture()),
            ..select()
        };
        let review = run(c.clone(), Some(s.clone()), None, t.path()).unwrap();
        put(b, &format!("{PORTRAIT}.bak"), b"keep");
        assert!(run(c.clone(), Some(s), Some(approval(review)), t.path()).is_err());
        assert_eq!(owner(b), original);
        assert!(!a.join(PORTRAIT).exists());
        assert!(!b.join(PORTRAIT).exists());
    }

    #[cfg(unix)]
    #[test]
    fn confined_card_reader_rejects_symlinked_portraits() {
        let t = tempfile::tempdir().unwrap();
        let c = connection(t.path());
        let a = Path::new(&c.aura);
        let src = custom(a);
        let outside = t.path().join("elsewhere");
        fs::write(&outside, fixture().encode(&src).unwrap()).unwrap();
        std::os::unix::fs::symlink(&outside, a.join(PORTRAIT)).unwrap();
        assert!(card_portrait(a, &src).is_none());
        let s = Selection {
            identity: "aura".into(),
            games: false,
            portrait: Some(fixture()),
            ..select()
        };
        assert!(run(c, Some(s), None, t.path()).is_err());
    }
}
