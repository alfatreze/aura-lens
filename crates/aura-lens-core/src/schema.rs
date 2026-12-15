use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BacklogRibbon {
    #[default]
    None,
    Playing,
    Beaten,
    #[serde(rename = "completed_100")]
    Completed100,
    Backlog,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuraSettingsDoc {
    pub theme_id: String,
    pub dark_mode_override: u8,
    pub accent_preset: u8,
    pub petal_density: u8,
    pub depth_3d_percent: u8,
    pub glass_prism_hero: bool,
    pub frosted_glass: bool,
    pub luma_autoboot: bool,
    pub kiosk_mode: bool,
    pub guest_pin: String,
    pub locale: String,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    #[serde(default)]
    pub auto_day_night: bool,
    #[serde(default = "default_day_theme")]
    pub day_theme_id: String,
    #[serde(default = "default_night_theme")]
    pub night_theme_id: String,
    #[serde(default = "default_day_hour")]
    pub day_start_hour: u8,
    #[serde(default = "default_night_hour")]
    pub night_start_hour: u8,
    #[serde(default)]
    pub audio_muted: bool,
    #[serde(default = "default_true")]
    pub bgm_enabled: bool,
    #[serde(default = "default_backdrop_fx")]
    pub backdrop_fx_id: String,
}

fn default_backdrop_fx() -> String {
    "prism-rays".into()
}

fn default_day_theme() -> String {
    "sakura-light".into()
}
fn default_night_theme() -> String {
    "sakura".into()
}
fn default_day_hour() -> u8 {
    7
}
fn default_night_hour() -> u8 {
    19
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColorDoc {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuraThemeDoc {
    #[serde(default)]
    pub r#type: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    pub primary_color: RgbColorDoc,
    pub dark_theme: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogEntryDoc {
    pub id: String,
    pub ribbon: BacklogRibbon,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogDoc {
    pub version: u32,
    pub entries: Vec<BacklogEntryDoc>,
}

pub fn validate_settings_doc(doc: &AuraSettingsDoc) -> Result<(), String> {
    if doc.theme_id.trim().is_empty() {
        return Err("themeId cannot be empty".into());
    }
    if doc.dark_mode_override > 2 {
        return Err("darkModeOverride must be 0..=2".into());
    }
    if doc.accent_preset > 6 {
        return Err("accentPreset must be 0..=6".into());
    }
    if doc.petal_density > 3 {
        return Err("petalDensity must be 0..=3".into());
    }
    if doc.depth_3d_percent > 100 {
        return Err("depth3dPercent must be 0..=100".into());
    }
    if doc.guest_pin.len() != 4 || !doc.guest_pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err("guestPin must be exact 4 numeric digits".into());
    }
    if !matches!(doc.locale.as_str(), "en" | "es" | "ja" | "fr" | "de") {
        return Err(format!("Unsupported locale '{}'", doc.locale));
    }
    Ok(())
}

pub fn validate_theme_doc(doc: &AuraThemeDoc) -> Result<(), String> {
    if doc.name.trim().is_empty() {
        return Err("Theme name cannot be empty".into());
    }
    Ok(())
}

pub fn validate_backlog_doc(doc: &BacklogDoc) -> Result<(), String> {
    if doc.version != 1 {
        return Err(format!("Unsupported backlog version {} (expected 1)", doc.version));
    }
    for e in &doc.entries {
        if e.id.trim().is_empty() {
            return Err("Backlog entry id cannot be empty".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxTierCapsDoc {
    #[serde(default)]
    pub count: Option<u16>,
    #[serde(default)]
    pub secondary: Option<u16>,
    #[serde(default)]
    pub amplitude: Option<f32>,
    #[serde(default)]
    pub opacity_scale: Option<f32>,
    #[serde(default)]
    pub extra_caustic: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FxTiersDoc {
    #[serde(default)]
    pub n3ds: Option<FxTierCapsDoc>,
    #[serde(default)]
    pub o3ds: Option<FxTierCapsDoc>,
    #[serde(default)]
    pub ds: Option<FxTierCapsDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxLayerDoc {
    pub kind: String,
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub primary_color: Option<serde_json::Value>,
    #[serde(default)]
    pub secondary_color: Option<serde_json::Value>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub crest_opacity: Option<f32>,
    #[serde(default)]
    pub speed: Option<f32>,
    #[serde(default)]
    pub amplitude: Option<f32>,
    #[serde(default)]
    pub spread: Option<f32>,
    #[serde(default)]
    pub gust_reactivity: Option<f32>,
    #[serde(default)]
    pub sprite: Option<String>,
    #[serde(default)]
    pub sprite_max_w: Option<u16>,
    #[serde(default)]
    pub sprite_max_h: Option<u16>,
    #[serde(default)]
    pub tiers: Option<FxTiersDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackdropEffectDoc {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub targets: Option<Vec<String>>,
    #[serde(default)]
    pub ds_fallback: Option<String>,
    pub layers: Vec<FxLayerDoc>,
}

fn is_valid_effect_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && !s.contains("__")
        && s.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn validate_safe_sprite_name(raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.len() > 48 {
        return Err("Sprite filename must be 1..=48 characters".into());
    }
    if raw.starts_with('.') || raw.contains("..") {
        return Err("Sprite filename cannot start with '.' or contain '..'".into());
    }
    if raw.contains("__") {
        return Err("Sprite filename cannot contain '__' delimiter".into());
    }
    if !raw
        .bytes()
        .all(|b| (32..127).contains(&b) && !b"/\\:*?\"<>|".contains(&b))
    {
        return Err("Sprite filename contains disallowed path or control characters".into());
    }
    Ok(())
}

pub fn validate_effect_doc(doc: &BackdropEffectDoc) -> Result<(), String> {
    if doc.schema_version != 1 {
        return Err(format!(
            "Unsupported effect schemaVersion {} (expected 1)",
            doc.schema_version
        ));
    }
    if !is_valid_effect_slug(&doc.id) {
        return Err(format!(
            "Invalid effect id '{}' (use lowercase alphanumeric, '-' or '_', 1..=40 chars)",
            doc.id
        ));
    }
    if doc.name.trim().is_empty() || doc.name.len() > 48 {
        return Err("Effect name must be 1..=48 characters".into());
    }
    if let Some(ref fb) = doc.ds_fallback
        && !is_valid_effect_slug(fb)
    {
        return Err(format!("Invalid dsFallback slug '{fb}'"));
    }
    if let Some(ref targets) = doc.targets {
        if targets.is_empty() || targets.len() > 3 {
            return Err("targets must list 1..=3 valid platforms".into());
        }
        for t in targets {
            if !matches!(t.as_str(), "n3ds" | "o3ds" | "ds") {
                return Err(format!("Unsupported target '{t}' (expected n3ds, o3ds, ds)"));
            }
        }
    }
    if doc.layers.is_empty() || doc.layers.len() > 4 {
        return Err(format!(
            "Effect must contain 1..=4 layers (got {})",
            doc.layers.len()
        ));
    }

    for (idx, layer) in doc.layers.iter().enumerate() {
        if !matches!(
            layer.kind.as_str(),
            "gradient" | "case_refraction" | "particles" | "ribbons" | "mesh_grid"
        ) {
            return Err(format!("Layer {idx} has unsupported kind '{}'", layer.kind));
        }
        if let Some(ref shape) = layer.shape
            && !matches!(shape.as_str(), "petal" | "starlight" | "bokeh_orb" | "sprite")
        {
            return Err(format!("Layer {idx} has unsupported particle shape '{shape}'"));
        }
        if let Some(op) = layer.opacity
            && !(0.0..=1.0).contains(&op)
        {
            return Err(format!("Layer {idx} opacity {op} must be within 0.0..=1.0"));
        }
        if let Some(co) = layer.crest_opacity
            && !(0.0..=1.0).contains(&co)
        {
            return Err(format!("Layer {idx} crestOpacity {co} must be within 0.0..=1.0"));
        }
        if let Some(sp) = layer.speed
            && !(0.0..=4.0).contains(&sp)
        {
            return Err(format!("Layer {idx} speed {sp} must be within 0.0..=4.0"));
        }
        if let Some(amp) = layer.amplitude
            && !(0.0..=32.0).contains(&amp)
        {
            return Err(format!("Layer {idx} amplitude {amp} must be within 0.0..=32.0"));
        }
        if let Some(ref sp_file) = layer.sprite {
            validate_safe_sprite_name(sp_file)?;
        }
        if layer.sprite_max_w.is_some_and(|w| w == 0 || w > 64)
            || layer.sprite_max_h.is_some_and(|h| h == 0 || h > 64)
        {
            return Err(format!("Layer {idx} sprite dimensions must be 1..=64 px"));
        }
        if let Some(ref tiers) = layer.tiers {
            for cap in [&tiers.n3ds, &tiers.o3ds, &tiers.ds].into_iter().flatten() {
                if cap.count.is_some_and(|c| c > 64) || cap.secondary.is_some_and(|s| s > 64) {
                    return Err(format!("Layer {idx} tier count/secondary exceeds 64 ceiling"));
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_settings_theme_and_backlog_fixtures_validate() {
        let settings_raw = include_str!("../../../../aura-core/schemas/golden/settings_golden.json");
        let settings: AuraSettingsDoc = serde_json::from_str(settings_raw).expect("settings golden");
        assert!(validate_settings_doc(&settings).is_ok());

        let theme_raw = include_str!("../../../../aura-core/schemas/golden/theme_golden.json");
        let theme: AuraThemeDoc = serde_json::from_str(theme_raw).expect("theme golden");
        assert!(validate_theme_doc(&theme).is_ok());
        assert_eq!(theme.name, "Sakura Twilight");

        let backlog_raw = include_str!("../../../../aura-core/schemas/golden/backlog_golden.json");
        let backlog: BacklogDoc = serde_json::from_str(backlog_raw).expect("backlog golden");
        assert!(validate_backlog_doc(&backlog).is_ok());
        assert_eq!(backlog.entries.len(), 3);
        assert_eq!(backlog.entries[1].ribbon, BacklogRibbon::Completed100);
    }

    #[test]
    fn canonical_backdrop_effect_packs_validate_and_reject_invalid() {
        let builtins = [
            include_str!("../../../../aura-core/effects/prism-rays/effect.json"),
            include_str!("../../../../aura-core/effects/sakura-drift/effect.json"),
            include_str!("../../../../aura-core/effects/silk-wave/effect.json"),
            include_str!("../../../../aura-core/effects/aurora-mesh/effect.json"),
            include_str!("../../../../aura-core/effects/starlight-bokeh/effect.json"),
            include_str!("../../../../aura-core/effects/calm/effect.json"),
        ];
        for raw in builtins {
            let doc: BackdropEffectDoc = serde_json::from_str(raw).expect("valid effect.json");
            assert!(validate_effect_doc(&doc).is_ok(), "Failed on {}", doc.id);
        }

        let mut bad_sprite: BackdropEffectDoc = serde_json::from_str(builtins[1]).unwrap();
        bad_sprite.layers[1].sprite = Some("../../etc/passwd".into());
        assert!(validate_effect_doc(&bad_sprite).is_err());

        let mut oversized: BackdropEffectDoc = serde_json::from_str(builtins[1]).unwrap();
        oversized.layers[1].sprite_max_w = Some(128);
        assert!(validate_effect_doc(&oversized).is_err());

        let mut too_many_layers: BackdropEffectDoc = serde_json::from_str(builtins[0]).unwrap();
        too_many_layers.layers.push(too_many_layers.layers[0].clone());
        too_many_layers.layers.push(too_many_layers.layers[0].clone());
        too_many_layers.layers.push(too_many_layers.layers[0].clone());
        assert!(validate_effect_doc(&too_many_layers).is_err());

        let mut double_underscore_id: BackdropEffectDoc = serde_json::from_str(builtins[0]).unwrap();
        double_underscore_id.id = "bad__slug".into();
        assert!(validate_effect_doc(&double_underscore_id).is_err());

        let mut double_underscore_sprite: BackdropEffectDoc = serde_json::from_str(builtins[1]).unwrap();
        double_underscore_sprite.layers[1].sprite = Some("bad__petal.png".into());
        assert!(validate_effect_doc(&double_underscore_sprite).is_err());
    }
}
