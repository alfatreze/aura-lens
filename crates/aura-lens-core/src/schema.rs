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
}
