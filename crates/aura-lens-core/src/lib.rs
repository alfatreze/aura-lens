#![forbid(unsafe_code)]

pub mod browse;
pub mod error;
pub mod inspect;
pub mod loaders;
pub mod pack;
pub mod plan;
pub mod profiles;
pub mod saves;
pub mod schema;
pub mod switcher;
pub mod verify;

pub use browse::{
    CardInventory, ConfigFileEntry, EditableSetting, ExtraFeatureItem, GameEntry, HomebrewItem,
    SettingKind, apply_ini_updates, browse_card, validate_editable_config_path,
};
pub use error::{CoreError, ErrorCode};
pub use inspect::{
    AppCategory, CardReport, CfwKind, ConsoleModel, DeviceTarget, HomebrewApp, Id0Entry,
    LegacyClutterItem, NandRole, RecommendedTrack, Region, inspect_card, inspect_card_for_target,
};
pub use loaders::{
    LUMEN_LOADERS_DIR_REL, PICO_ACTIVE_DIR_REL, PICO_BACKUP_DIR_REL, PICO_SWAP_JOURNAL_REL,
    PICO_TX_DIR_REL, PICO_TX_NEW_DIR_REL, PICO_TX_PREV_DIR_REL, PLE1_MAGIC, PLOAD_ARM7_VRAM_BASE,
    PLOAD_MAX_ARM7_SIZE, PLOAD_MAX_ARM9_SIZE, PLOAD_MAX_SUPPORTED_API, PLOAD_MIN_ARM9_SIZE,
    PicoLoaderBinaryInfo, PicoLoaderFamily, PicoLoaderInventory, PicoLoaderPackStatus,
    inspect_pico_loaders, min_header_bytes_for_api, parse_pico_loader_7_header,
    parse_pico_loader_images, sanitize_loader_pack_id,
};
pub use pack::{
    PackBundle, builtin_3ds_pack, builtin_dspico_pack, builtin_m3ds_pack, builtin_packs,
    builtin_universal_ds_pack,
};
pub use plan::{
    BootWithoutSdResult, ConsoleCheckInput, MigrationPhaseId, MigrationPlan, PlanOp,
    ResolvedArtifact, build_migration_plan, soundhax_filename,
};
pub use profiles::{
    ACTIVE_SAVE_OWNER_REL, AURA_DEFAULT_QUICK_RETURN, AURA_KEY_SDK_SOFT_RESET,
    AURA_KEY_SLIPPERSTREE_RTS_A, AURA_KEY_SLIPPERSTREE_RTS_B, ActiveSaveOwnerRecord,
    FAVORITES_SCHEMA_VERSION, LAUNCH_STATE_REL, MAX_ACTIVE_SAVE_OWNERS_BYTES,
    MAX_APPLIED_PLAYTIME_SESSIONS, MAX_AVATAR_ID, MAX_CANON_ROM_PATH_BYTES, MAX_PROFILES,
    PENDING_QUARANTINE_RECONCILE_REL, PLAYTIME_SCHEMA_VERSION, PROFILES_MANIFEST_REL,
    PROFILES_ROOT_REL, PROFILES_SCHEMA_VERSION, PROFILE_DELETE_JOURNAL_REL,
    PROFILE_QUARANTINE_REL, PROFILE_SWAP_JOURNAL_REL, PendingProfileDeleteJournal,
    PendingQuarantineReconcileDoc, PendingQuarantineReconcileEntry, PendingSwapJournal,
    ProfileFavoritesDoc, ProfileInventoryItem, ProfilePlaytimeDoc, ProfilePlaytimeEntry,
    ProfilesInventory, ProfilesManifest, QuarantinedSaveEntry, SaveSnapshotManifest, SaveTreeEntry,
    UserProfile, canonicalize_rom_path, clamp_user_profile, clamp_user_profile_with_warnings,
    collect_3ds_save_tree, compute_3ds_save_tree_sha256, crc8_path,
    credit_playtime_session_idempotent, default_owner_profile, default_profiles_manifest,
    enumerate_legacy_crc8_ds_sav_rel_paths, fnv32_path, generate_uid8, inspect_profiles,
    is_strict_hex64, is_strict_uid8_token, is_valid_kid_lock_pin, lookup_playtime_minutes,
    parse_active_save_owner_manifest, parse_legacy_playtime_txt,
    parse_pending_profile_delete_journal, parse_pending_quarantine_reconcile,
    parse_pending_swap_journal, parse_profile_favorites_json, parse_profile_playtime_json,
    parse_profiles_manifest, parse_profiles_manifest_with_warnings,
    parse_quarantine_save_dir_name, profile_avatar_preset_color, resolve_ds_save_rel_path,
    resolve_effective_ds_sav_path, resolve_effective_ds_sav_rel_path,
    resolve_legacy_crc8_ds_sav_rel_path, sanitize_gamecode4, sanitize_uid8,
    serialize_profile_favorites_json, serialize_profile_playtime_json, strip_drive_prefix,
    validate_and_normalize_manifest, validate_and_normalize_manifest_with_warnings,
    validate_hotkey_set, validate_kid_lock_pin, validate_save_snapshot_manifest,
    validate_swap_journal_strict,
};
pub use saves::{
    SaveArchiveKind, SaveBackupInventory, SavePreviewFile, SaveRestorePreview, SaveSnapshotInfo,
    SaveTitleGroup, is_incomplete_snapshot_dir_name, is_os_metadata_junk, list_save_backups,
    preview_save_restore, validate_save_snapshot_rel_path,
};
pub use schema::{
    AuraSettingsDoc, AuraThemeDoc, BacklogDoc, BacklogEntryDoc, BacklogRibbon, RgbColorDoc,
    validate_backlog_doc, validate_settings_doc, validate_theme_doc,
};
pub use switcher::{
    AutobootMode, BootHotkey, CatalogShellSpec, InstalledShellStatus, ShellEntry, ShellFamily,
    SwitcherConfig, SwitcherStatus, boot_entry_rel_path, builtin_shell_catalog,
    contains_switcher_marker, inspect_switcher, is_ysmenu_brick_risk, normalize_nds_sd_path,
    sanitize_shell_id, target_supports_lumen_switcher, validate_switcher_config,
};
pub use verify::{
    sha256_hex, validate_plan_id, validate_rel_path, validate_safe_delete_descendant_rel,
    validate_safe_delete_path, validate_save_tree_rel_path_raw,
};
