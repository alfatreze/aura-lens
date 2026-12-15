#![forbid(unsafe_code)]

pub mod browse;
pub mod error;
pub mod inspect;
pub mod loaders;
pub mod pack;
pub mod plan;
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
    PLE1_MAGIC, PicoLoaderBinaryInfo, PicoLoaderFamily, PicoLoaderInventory, PicoLoaderPackStatus,
    inspect_pico_loaders, parse_pico_loader_7_header, sanitize_loader_pack_id,
};
pub use pack::{
    PackBundle, builtin_3ds_pack, builtin_dspico_pack, builtin_m3ds_pack, builtin_packs,
    builtin_universal_ds_pack,
};
pub use plan::{
    BootWithoutSdResult, ConsoleCheckInput, MigrationPhaseId, MigrationPlan, PlanOp,
    ResolvedArtifact, build_migration_plan, soundhax_filename,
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
