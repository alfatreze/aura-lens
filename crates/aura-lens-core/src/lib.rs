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
    sanitize_loader_pack_id,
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
    AURA_DEFAULT_QUICK_RETURN, ACTIVE_SAVE_OWNER_REL, ActiveSaveOwnerRecord, LAUNCH_STATE_REL,
    MAX_AVATAR_ID, MAX_CANON_ROM_PATH_BYTES, MAX_PROFILES, PENDING_QUARANTINE_RECONCILE_REL,
    PROFILE_QUARANTINE_REL, PROFILE_SWAP_JOURNAL_REL, PROFILES_MANIFEST_REL, PROFILES_ROOT_REL,
    PROFILES_SCHEMA_VERSION, PendingQuarantineReconcileDoc, PendingQuarantineReconcileEntry,
    PendingSwapJournal, ProfileInventoryItem, ProfilesInventory, ProfilesManifest,
    QuarantinedSaveEntry, SaveSnapshotManifest, SaveTreeEntry, UserProfile, canonicalize_rom_path,
    clamp_user_profile, collect_3ds_save_tree, compute_3ds_save_tree_sha256, crc8_path,
    default_owner_profile, default_profiles_manifest, fnv32_path, generate_uid8, inspect_profiles,
    is_valid_kid_lock_pin, parse_active_save_owner_manifest, parse_pending_quarantine_reconcile,
    parse_pending_swap_journal, parse_profiles_manifest, parse_quarantine_save_dir_name,
    profile_avatar_preset_color, resolve_ds_save_rel_path, resolve_effective_ds_sav_path,
    resolve_effective_ds_sav_rel_path, resolve_legacy_crc8_ds_sav_rel_path, sanitize_gamecode4,
    sanitize_uid8, strip_drive_prefix, validate_and_normalize_manifest, validate_kid_lock_pin,
    validate_save_snapshot_manifest, validate_swap_journal_strict,
};
pub use saves::{
    SaveArchiveKind, SaveBackupInventory, SavePreviewFile, SaveRestorePreview, SaveSnapshotInfo,
    SaveTitleGroup, list_save_backups, preview_save_restore, validate_save_snapshot_rel_path,
};
pub use schema::{
    AuraSettingsDoc, AuraThemeDoc, BacklogDoc, BacklogEntryDoc, BacklogRibbon, RgbColorDoc,
    validate_backlog_doc, validate_settings_doc, validate_theme_doc,
};
pub use switcher::{
    AutobootMode, BootHotkey, CatalogShellSpec, InstalledShellStatus, ShellEntry, ShellFamily,
    SwitcherConfig, SwitcherStatus, boot_entry_rel_path, builtin_shell_catalog,
    contains_switcher_marker, inspect_switcher, is_ysmenu_brick_risk, normalize_nds_sd_path,
    sanitize_shell_id, validate_switcher_config,
};
pub use verify::{sha256_hex, validate_rel_path, validate_safe_delete_path};
