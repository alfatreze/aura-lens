use crate::error::{CoreError, ErrorCode};
use crate::inspect::{CardReport, ConsoleModel, DeviceTarget, NandRole, Region};
use crate::pack::{SafetyNotice, builtin_3ds_pack, builtin_dspico_pack, builtin_m3ds_pack};
use crate::verify::{sha256_hex, validate_rel_path, validate_safe_delete_path};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BootWithoutSdResult {
    Unknown,
    BootsToHomeMenu,
    BlueLedFlashesOff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleCheckInput {
    pub boot_without_sd: BootWithoutSdResult,
    pub firmware_version: Option<String>,
    pub region_override: Option<Region>,
    pub model_override: Option<ConsoleModel>,
    pub sysnand_id0_override: Option<String>,
}

impl Default for ConsoleCheckInput {
    fn default() -> Self {
        Self {
            boot_without_sd: BootWithoutSdResult::Unknown,
            firmware_version: None,
            region_override: None,
            model_override: None,
            sysnand_id0_override: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationPhaseId {
    Phase1InstallB9s,
    Phase2MoveEmuNand,
    Phase3FinalizeAndCleanup,
    UpdateLumaOnly,
    M3SakuraYsmenuDualBoot,
    M3YsmenuStandalone,
    M3PicoLauncher,
    M3AkmenuNext,
    DspicoSdSetup,
    DspicoAkmenuNext,
    DspicoUf2Flash,
    DspicoUf2Devkit,
    DspicoUf2Custom,
    FlashcartPicoLauncher,
    FlashcartAkmenuNext,
    FlashcartWoodR4,
    FlashcartR4iMenu43,
    FlashcartR4iMenu187,
    FlashcartDemonYsmenu,
    FlashcartAkaio,
    FlashcartBl2ck,
    FlashcartEos,
    FlashcartM3SakuraPico,
    FlashcartCycloOrEdge,
    FlashcartStargate,
}

impl MigrationPhaseId {
    pub fn workflow_id(self) -> &'static str {
        match self {
            Self::Phase1InstallB9s => "phase1_install_b9s",
            Self::Phase2MoveEmuNand => "phase2_move_emunand",
            Self::Phase3FinalizeAndCleanup => "phase3_finalize_and_cleanup",
            Self::UpdateLumaOnly => "update_luma_only",
            Self::M3SakuraYsmenuDualBoot => "m3_sakura_ysmenu_dual",
            Self::M3YsmenuStandalone => "m3_ysmenu_standalone",
            Self::M3PicoLauncher => "m3_pico_launcher",
            Self::M3AkmenuNext => "m3_akmenu_next",
            Self::DspicoSdSetup => "dspico_sd_setup",
            Self::DspicoAkmenuNext => "dspico_akmenu_next",
            Self::DspicoUf2Flash => "dspico_uf2_flash",
            Self::DspicoUf2Devkit => "dspico_uf2_devkit",
            Self::DspicoUf2Custom => "dspico_uf2_custom",
            Self::FlashcartPicoLauncher => "flashcart_pico_launcher",
            Self::FlashcartAkmenuNext => "flashcart_akmenu_next",
            Self::FlashcartWoodR4 => "flashcart_wood_r4",
            Self::FlashcartR4iMenu43 => "flashcart_r4imenu_43",
            Self::FlashcartR4iMenu187 => "flashcart_r4imenu_187",
            Self::FlashcartDemonYsmenu => "flashcart_demon_ysmenu",
            Self::FlashcartAkaio => "flashcart_akaio",
            Self::FlashcartBl2ck => "flashcart_bl2ck",
            Self::FlashcartEos => "flashcart_eos",
            Self::FlashcartM3SakuraPico => "flashcart_m3_sakura_pico",
            Self::FlashcartCycloOrEdge => "flashcart_cyclo_edge",
            Self::FlashcartStargate => "flashcart_stargate",
        }
    }

    pub fn is_3ds_phase(self) -> bool {
        matches!(
            self,
            Self::Phase1InstallB9s
                | Self::Phase2MoveEmuNand
                | Self::Phase3FinalizeAndCleanup
                | Self::UpdateLumaOnly
        )
    }

    pub fn is_m3ds_phase(self) -> bool {
        matches!(
            self,
            Self::M3SakuraYsmenuDualBoot
                | Self::M3YsmenuStandalone
                | Self::M3PicoLauncher
                | Self::M3AkmenuNext
        )
    }

    pub fn is_dspico_phase(self) -> bool {
        matches!(
            self,
            Self::DspicoSdSetup | Self::DspicoAkmenuNext | Self::DspicoUf2Flash
        )
    }

    pub fn is_uf2_phase(self) -> bool {
        matches!(
            self,
            Self::DspicoUf2Flash | Self::DspicoUf2Devkit | Self::DspicoUf2Custom
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedArtifact {
    pub id: String,
    pub version_tag: String,
    pub filename: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PlanOp {
    Mkdir {
        rel_path: String,
    },
    StageArtifact {
        artifact_id: String,
        dest_rel: String,
        expected_sha256: String,
        size_bytes: u64,
        description: String,
    },
    ExtractArchiveEntry {
        artifact_id: String,
        archive_path: String,
        dest_rel: String,
        description: String,
    },
    ExtractArchiveDir {
        artifact_id: String,
        archive_prefix: String,
        dest_rel: String,
        description: String,
    },
    ExtractArchiveRoot {
        artifact_id: String,
        description: String,
    },
    CopyRelPath {
        from_rel: String,
        to_rel: String,
        description: String,
    },
    DeleteRelPath {
        rel_path: String,
        reason: String,
        is_menuhax_extdata: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationPlan {
    pub reviewed_root: Option<(String, String, DeviceTarget)>,
    pub plan_id: String,
    pub phase: MigrationPhaseId,
    pub title: String,
    pub summary: String,
    pub guide_url: String,
    pub operations: Vec<PlanOp>,
    pub has_deletions: bool,
    pub safety_notices: Vec<SafetyNotice>,
    pub console_steps: Vec<String>,
    pub notes: Vec<String>,
}

/// Computes the exact Soundhax filename in `nedwill/soundhax` for a region/model/firmware.
pub fn soundhax_filename(
    region: Region,
    model: ConsoleModel,
    firmware: Option<&str>,
) -> Result<String, CoreError> {
    let reg = region.code().ok_or_else(|| {
        CoreError::new(
            ErrorCode::UnsupportedState,
            "Console region is unknown. Select EUR, USA, JPN, or KOR before staging Soundhax.",
        )
    })?;
    if !matches!(
        region,
        Region::Eur | Region::Usa | Region::Jpn | Region::Kor
    ) {
        return Err(CoreError::new(
            ErrorCode::UnsupportedState,
            format!("Soundhax does not ship a prebuilt payload for region '{reg}'."),
        ));
    }
    match model {
        ConsoleModel::New3ds => Ok(format!("soundhax-{reg}-n3ds.m4a")),
        ConsoleModel::Old3ds => {
            let fw_suffix = classify_o3ds_soundhax_suffix(firmware);
            Ok(format!("soundhax-{reg}-o3ds-{fw_suffix}.m4a"))
        }
        ConsoleModel::Unknown => Err(CoreError::new(
            ErrorCode::UnsupportedState,
            "Console model (New 3DS vs Old 3DS) is unknown. Select your model before staging Soundhax.",
        )),
    }
}

fn classify_o3ds_soundhax_suffix(firmware: Option<&str>) -> &'static str {
    let Some(fw) = firmware.map(str::trim).filter(|s| !s.is_empty()) else {
        return "post5.0";
    };
    let mut parts = fw.split('.');
    let major: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(9);
    let minor: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    if major < 2 || (major == 2 && minor == 0) {
        "pre2.1"
    } else if major == 2 {
        "v2.1and2.2"
    } else if major == 3 || major == 4 {
        "v3.xand4.x"
    } else {
        "post5.0"
    }
}

fn require_artifact<'a>(
    artifacts: &'a BTreeMap<String, ResolvedArtifact>,
    id: &str,
) -> Result<&'a ResolvedArtifact, CoreError> {
    artifacts.get(id).ok_or_else(|| {
        CoreError::new(
            ErrorCode::MissingArtifact,
            format!("Required upstream artifact '{id}' has not been fetched yet."),
        )
    })
}

fn validate_plan_ops(ops: &[PlanOp]) -> Result<(), CoreError> {
    for op in ops {
        match op {
            PlanOp::Mkdir { rel_path } => validate_rel_path(rel_path)?,
            PlanOp::StageArtifact { dest_rel, .. } => validate_rel_path(dest_rel)?,
            PlanOp::ExtractArchiveEntry {
                archive_path,
                dest_rel,
                ..
            } => {
                validate_rel_path(archive_path)?;
                validate_rel_path(dest_rel)?;
            }
            PlanOp::ExtractArchiveDir {
                archive_prefix,
                dest_rel,
                ..
            } => {
                validate_rel_path(archive_prefix)?;
                validate_rel_path(dest_rel)?;
            }
            PlanOp::ExtractArchiveRoot { .. } => {}
            PlanOp::CopyRelPath {
                from_rel, to_rel, ..
            } => {
                validate_rel_path(from_rel)?;
                validate_rel_path(to_rel)?;
            }
            PlanOp::DeleteRelPath { rel_path, .. } => validate_safe_delete_path(rel_path)?,
        }
    }
    Ok(())
}

fn path_overlaps(ancestor: &str, candidate: &str) -> bool {
    candidate == ancestor || candidate.starts_with(&format!("{ancestor}/"))
}

fn append_kernel_migration_ops(
    report: &CardReport,
    dest_cheat_path: Option<&str>,
    convert_dot0_saves: bool,
    include_cleanup: bool,
    operations: &mut Vec<PlanOp>,
    notes: &mut Vec<String>,
) {
    if convert_dot0_saves && !report.legacy_m3_dot0_saves.is_empty() {
        for dot0 in &report.legacy_m3_dot0_saves {
            if let Some(stem) = dot0.strip_suffix(".0") {
                operations.push(PlanOp::CopyRelPath {
                    from_rel: dot0.clone(),
                    to_rel: format!("{stem}.sav"),
                    description: format!(
                        "Copy M3 save {dot0} -> {stem}.sav (original .0 kept as backup)"
                    ),
                });
            }
        }
        notes.push(format!(
            "Converted {} legacy M3 .0 save(s) to .sav copies (originals kept intact).",
            report.legacy_m3_dot0_saves.len()
        ));
    }

    if !include_cleanup {
        return;
    }

    let is_active_pico_boot_or_runtime = |rel: &str| -> bool {
        let lower = rel.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "_pico/picoloader7.bin"
                | "_pico/picoloader9.bin"
                | "_pico/aplist.bin"
                | "_pico/patchlist.bin"
                | "_pico/savelist.bin"
                | "_pico/themes"
                | "_picoboot.nds"
        )
    };

    let mut deleted_early: Vec<String> = Vec::new();
    if let Some(dest_cheat) = dest_cheat_path
        && let Some(src_cheat) = report.cheat_db_rel_path.as_deref()
        && src_cheat != dest_cheat
    {
        for old_rel in &report.detected_kernel_paths {
            if is_active_pico_boot_or_runtime(old_rel) {
                continue;
            }
            if path_overlaps(old_rel, dest_cheat)
                && !path_overlaps(old_rel, src_cheat)
                && validate_safe_delete_path(old_rel).is_ok()
            {
                deleted_early.push(old_rel.clone());
                operations.push(PlanOp::DeleteRelPath {
                    rel_path: old_rel.clone(),
                    reason:
                        "Quarantine old kernel folder before migrating cheat database (reversible)"
                            .into(),
                    is_menuhax_extdata: false,
                });
            }
        }
        if let Some((parent, _)) = dest_cheat.rsplit_once('/') {
            operations.push(PlanOp::Mkdir {
                rel_path: parent.into(),
            });
        }
        operations.push(PlanOp::CopyRelPath {
            from_rel: src_cheat.into(),
            to_rel: dest_cheat.into(),
            description: format!("Migrate cheat database ({src_cheat} -> {dest_cheat})"),
        });
        notes.push(format!(
            "Preserved existing cheat database from /{src_cheat} to /{dest_cheat}."
        ));
    }

    let mut quarantined = 0usize;
    for old_rel in &report.detected_kernel_paths {
        if deleted_early.contains(old_rel) || is_active_pico_boot_or_runtime(old_rel) {
            continue;
        }
        if validate_safe_delete_path(old_rel).is_err() {
            continue;
        }
        if let Some(dest_cheat) = dest_cheat_path
            && report.cheat_db_rel_path.as_deref() == Some(dest_cheat)
            && path_overlaps(old_rel, dest_cheat)
        {
            continue;
        }
        operations.push(PlanOp::DeleteRelPath {
            rel_path: old_rel.clone(),
            reason:
                "Quarantine previous kernel file before switching kernels (reversible via DS Doctor rollback journal)"
                    .into(),
            is_menuhax_extdata: false,
        });
        quarantined += 1;
    }

    if quarantined > 0 || !deleted_early.is_empty() {
        notes.push(
            "Previous kernel system files are quarantined to your Mac rollback journal before writing the new kernel. ROMs, .sav saves, /3ds, and /_pico/biosnds7.rom stay untouched."
                .into(),
        );
    }
}

/// Builds a reviewed, non-destructive migration plan for a given phase without touching disk.
pub fn build_migration_plan(
    report: &CardReport,
    console_check: &ConsoleCheckInput,
    phase: MigrationPhaseId,
    artifacts: &BTreeMap<String, ResolvedArtifact>,
    include_cleanup: bool,
) -> Result<MigrationPlan, CoreError> {
    if report.detected_target == DeviceTarget::Unknown && !report.is_empty {
        return Err(CoreError::new(ErrorCode::UnsupportedState, "Unrecognized files found. Use an empty SD card to start a new setup."));
    }
    if phase.is_3ds_phase()
        && !report.is_3ds_card
        && !(phase == MigrationPhaseId::UpdateLumaOnly
            && report.target == DeviceTarget::Nintendo3ds)
    {
        return Err(CoreError::new(
            ErrorCode::UnsupportedState,
            "Selected path is not a recognized Nintendo 3DS SD card.",
        ));
    }
    if phase.is_uf2_phase() && !report.is_uf2_bootloader {
        return Err(CoreError::new(
            ErrorCode::UnsupportedState,
            "Connected drive is not an RP2040 UF2 bootloader (missing INFO_UF2.TXT). Eject the microSD card and plug the DSpico via USB (or hold BOOTSEL).",
        ));
    }

    let pack = if phase.is_3ds_phase() {
        builtin_3ds_pack()
    } else if phase.is_m3ds_phase() {
        builtin_m3ds_pack()
    } else if phase.is_dspico_phase() {
        builtin_dspico_pack()
    } else {
        crate::pack::builtin_universal_ds_pack()
    };
    let workflow = pack
        .workflows
        .iter()
        .find(|w| w.id == phase.workflow_id())
        .ok_or_else(|| {
            CoreError::new(
                ErrorCode::NotFound,
                format!("Missing workflow definition for '{}'", phase.workflow_id()),
            )
        })?;

    let region = console_check
        .region_override
        .filter(|&r| r != Region::Unknown)
        .unwrap_or(report.region);
    let model = console_check
        .model_override
        .filter(|&m| m != ConsoleModel::Unknown)
        .unwrap_or(report.model);

    let mut operations = Vec::new();
    let mut notes = Vec::new();

    match phase {
        MigrationPhaseId::Phase1InstallB9s => {
            if console_check.boot_without_sd == BootWithoutSdResult::BlueLedFlashesOff {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "Your 3DS flashed blue and shut off without the SD card, which indicates arm9loaderhax (A9LH) is installed. Follow https://3ds.hacks.guide/a9lh-to-b9s instead of Soundhax.",
                ));
            }
            if console_check.boot_without_sd == BootWithoutSdResult::Unknown
                && report.has_a9lh_payload
                && (report.has_menuhax_files || report.has_reinand_files)
            {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "Please complete the 5-second 'Boot without SD' check first to confirm whether your 3DS boots to the Home Menu or flashes its blue LED.",
                ));
            }

            let soundhax_name =
                soundhax_filename(region, model, console_check.firmware_version.as_deref())?;

            // Clear MenuHax HOME Menu extdata ONLY for the selected/likely SysNAND ID0.
            let target_id0 = console_check.sysnand_id0_override.as_deref().or_else(|| {
                report
                    .id0_folders
                    .iter()
                    .find(|e| {
                        matches!(
                            e.likely_role,
                            NandRole::LikelySysNand | NandRole::SingleNand
                        ) && !e.menuhax_extdata_paths.is_empty()
                    })
                    .map(|e| e.id0.as_str())
            });

            if let Some(id0) = target_id0
                && let Some(entry) = report.id0_folders.iter().find(|e| e.id0 == id0)
            {
                for ext_rel in &entry.menuhax_extdata_paths {
                    operations.push(PlanOp::DeleteRelPath {
                        rel_path: ext_rel.clone(),
                        reason:
                            "Clear MenuHax HOME Menu extdata so SysNAND boots cleanly for Soundhax"
                                .into(),
                        is_menuhax_extdata: true,
                    });
                }
            } else if report.has_menuhax_files {
                notes.push(
                    "No region HOME Menu extdata folder was found on this SD card; MenuHax may already be cleared or stored elsewhere.".into(),
                );
            }

            let soundhax = require_artifact(artifacts, "soundhax")?;
            let otherapp = require_artifact(artifacts, "otherapp")?;
            let safe_b9s = require_artifact(artifacts, "safeb9sinstaller")?;
            let b9s = require_artifact(artifacts, "boot9strap")?;
            let luma = require_artifact(artifacts, "luma3ds")?;

            operations.push(PlanOp::Mkdir {
                rel_path: "boot9strap".into(),
            });
            operations.push(PlanOp::StageArtifact {
                artifact_id: soundhax.id.clone(),
                dest_rel: soundhax_name.clone(),
                expected_sha256: soundhax.sha256.clone(),
                size_bytes: soundhax.size_bytes,
                description: format!("Soundhax audio exploit ({soundhax_name})"),
            });
            operations.push(PlanOp::StageArtifact {
                artifact_id: otherapp.id.clone(),
                dest_rel: "otherapp.bin".into(),
                expected_sha256: otherapp.sha256.clone(),
                size_bytes: otherapp.size_bytes,
                description: "Universal otherapp payload".into(),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: safe_b9s.id.clone(),
                archive_path: "SafeB9SInstaller.bin".into(),
                dest_rel: "SafeB9SInstaller.bin".into(),
                description: format!("SafeB9SInstaller ({})", safe_b9s.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: b9s.id.clone(),
                archive_path: "boot9strap.firm".into(),
                dest_rel: "boot9strap/boot9strap.firm".into(),
                description: format!("boot9strap firm ({})", b9s.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: b9s.id.clone(),
                archive_path: "boot9strap.firm.sha".into(),
                dest_rel: "boot9strap/boot9strap.firm.sha".into(),
                description: format!("boot9strap SHA-256 verification ({})", b9s.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: luma.id.clone(),
                archive_path: "boot.firm".into(),
                dest_rel: "boot.firm".into(),
                description: format!("Luma3DS firmware ({})", luma.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: luma.id.clone(),
                archive_path: "boot.3dsx".into(),
                dest_rel: "boot.3dsx".into(),
                description: format!("Homebrew Launcher loader ({})", luma.version_tag),
            });
            notes.push(
                "Legacy ReiNand files are kept untouched during Phase 1 so nothing breaks mid-migration.".into(),
            );
        }
        MigrationPhaseId::Phase2MoveEmuNand => {
            let gm9 = require_artifact(artifacts, "godmode9")?;
            operations.push(PlanOp::Mkdir {
                rel_path: "luma/payloads".into(),
            });
            operations.push(PlanOp::Mkdir {
                rel_path: "gm9".into(),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: gm9.id.clone(),
                archive_path: "GodMode9.firm".into(),
                dest_rel: "luma/payloads/GodMode9.firm".into(),
                description: format!("GodMode9 payload ({})", gm9.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: gm9.id.clone(),
                archive_prefix: "gm9".into(),
                dest_rel: "gm9".into(),
                description: format!("GodMode9 support scripts ({})", gm9.version_tag),
            });
            notes.push(
                "Do not delete your Nintendo 3DS folders here; GodMode9 handles restoring EmuNAND to SysNAND safely on-console.".into(),
            );
        }
        MigrationPhaseId::Phase3FinalizeAndCleanup => {
            let finalize = require_artifact(artifacts, "finalize")?;
            let finalize_romfs = require_artifact(artifacts, "finalize_romfs")?;
            operations.push(PlanOp::Mkdir {
                rel_path: "luma/payloads".into(),
            });
            operations.push(PlanOp::StageArtifact {
                artifact_id: finalize.id.clone(),
                dest_rel: "luma/payloads/x_finalize_helper.firm".into(),
                expected_sha256: finalize.sha256.clone(),
                size_bytes: finalize.size_bytes,
                description: format!("Finalizing Setup helper ({})", finalize.version_tag),
            });
            operations.push(PlanOp::StageArtifact {
                artifact_id: finalize_romfs.id.clone(),
                dest_rel: "finalize.romfs".into(),
                expected_sha256: finalize_romfs.sha256.clone(),
                size_bytes: finalize_romfs.size_bytes,
                description: format!("Finalizing Setup bundle ({})", finalize_romfs.version_tag),
            });
            if include_cleanup {
                for item in &report.legacy_clutter {
                    operations.push(PlanOp::DeleteRelPath {
                        rel_path: item.rel_path.clone(),
                        reason: item.reason.clone(),
                        is_menuhax_extdata: false,
                    });
                }
            }
        }
        MigrationPhaseId::UpdateLumaOnly => {
            let luma = require_artifact(artifacts, "luma3ds")?;
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: luma.id.clone(),
                archive_path: "boot.firm".into(),
                dest_rel: "boot.firm".into(),
                description: format!("Luma3DS firmware ({})", luma.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: luma.id.clone(),
                archive_path: "boot.3dsx".into(),
                dest_rel: "boot.3dsx".into(),
                description: format!("Homebrew Launcher loader ({})", luma.version_tag),
            });
            if (report.has_godmode9 || !report.is_3ds_card)
                && let Some(gm9) = artifacts.get("godmode9")
            {
                operations.push(PlanOp::Mkdir {
                    rel_path: "luma/payloads".into(),
                });
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: gm9.id.clone(),
                    archive_path: "GodMode9.firm".into(),
                    dest_rel: "luma/payloads/GodMode9.firm".into(),
                    description: format!("GodMode9 payload ({})", gm9.version_tag),
                });
            }
        }
        MigrationPhaseId::M3SakuraYsmenuDualBoot => {
            let sakura = require_artifact(artifacts, "m3_sakura")?;
            let ysmenu = require_artifact(artifacts, "m3_ysmenu")?;
            append_kernel_migration_ops(
                report,
                Some("TTMenu/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["SYSTEM", "TTMenu", "Games"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: sakura.id.clone(),
                archive_prefix: "SYSTEM".into(),
                dest_rel: "SYSTEM".into(),
                description: format!("M3 Sakura {} kernel (/SYSTEM)", sakura.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: ysmenu.id.clone(),
                archive_prefix: "TTMenu".into(),
                dest_rel: "TTMenu".into(),
                description: format!(
                    "RetroGameFan YSMenu {} (/TTMenu with M3 DLDI)",
                    ysmenu.version_tag
                ),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: ysmenu.id.clone(),
                archive_path: "SRESET.DAT".into(),
                dest_rel: "SRESET.DAT".into(),
                description: "YSMenu soft-reset loader (/SRESET.DAT)".into(),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: ysmenu.id.clone(),
                archive_path: "SRESET.DAT".into(),
                dest_rel: "YSMenu.nds".into(),
                description: "YSMenu fallback launcher (/YSMenu.nds)".into(),
            });
            notes.push(
                "Existing folders such as /3ds are left untouched. Place .nds ROMs in /Games."
                    .into(),
            );
        }
        MigrationPhaseId::M3YsmenuStandalone => {
            let autoboot = require_artifact(artifacts, "m3_ysmenu_autoboot")?;
            let ysmenu = require_artifact(artifacts, "m3_ysmenu")?;
            append_kernel_migration_ops(
                report,
                Some("TTMenu/usrcheat.dat"),
                true,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["SYSTEM", "TTMenu", "Games"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: autoboot.id.clone(),
                archive_prefix: "SYSTEM".into(),
                dest_rel: "SYSTEM".into(),
                description: "M3 YSMenu autoboot shim (/SYSTEM)".into(),
            });
            for root_file in [
                "_ds_menu.sys",
                "boot.eng",
                "boot.gb",
                "boot.jp",
                "loader.eng",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: autoboot.id.clone(),
                    archive_path: root_file.into(),
                    dest_rel: root_file.into(),
                    description: format!("M3 YSMenu boot stub (/{root_file})"),
                });
            }
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: ysmenu.id.clone(),
                archive_prefix: "TTMenu".into(),
                dest_rel: "TTMenu".into(),
                description: format!(
                    "RetroGameFan YSMenu {} (/TTMenu with M3 DLDI)",
                    ysmenu.version_tag
                ),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: ysmenu.id.clone(),
                archive_path: "SRESET.DAT".into(),
                dest_rel: "SRESET.DAT".into(),
                description: "YSMenu soft-reset loader (/SRESET.DAT)".into(),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: ysmenu.id.clone(),
                archive_path: "SRESET.DAT".into(),
                dest_rel: "YSMenu.nds".into(),
                description: "YSMenu kernel binary (/YSMenu.nds)".into(),
            });
            notes.push(
                "Existing folders such as /3ds are left untouched. Place .nds ROMs in /Games."
                    .into(),
            );
        }
        MigrationPhaseId::M3PicoLauncher => {
            let pico = require_artifact(artifacts, "pico_m3_package")?;
            append_kernel_migration_ops(
                report,
                Some("_pico/usrcheat.dat"),
                true,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["SYSTEM", "_pico", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: pico.id.clone(),
                archive_prefix: "SYSTEM".into(),
                dest_rel: "SYSTEM".into(),
                description: "M3DS Real Pico-Loader boot files (/SYSTEM)".into(),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: pico.id.clone(),
                archive_prefix: "_pico".into(),
                dest_rel: "_pico".into(),
                description: "Pico-Loader & Pico-Launcher runtime (/_pico)".into(),
            });
            for root_file in ["_picoboot.nds", "_ds_menu.sys", "boot.eng", "boot.gb"] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: pico.id.clone(),
                    archive_path: root_file.into(),
                    dest_rel: root_file.into(),
                    description: format!("Pico M3 boot file (/{root_file})"),
                });
            }
            notes.push(
                "Existing folders such as /3ds are left untouched. Place .nds ROMs in /roms/nds."
                    .into(),
            );
        }
        MigrationPhaseId::M3AkmenuNext => {
            let akmenu = require_artifact(artifacts, "akmenu_next")?;
            let loader = require_artifact(artifacts, "pico_loader_m3ds")?;
            append_kernel_migration_ops(
                report,
                Some("_nds/akmenunext/cheats/usrcheat.dat"),
                true,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            const M3_AUTOBOOT_PREFIX: &str =
                "Autoboot/M3 DS Real, M3i Zero (non-GMP-Z003), iTouchDS, R4(i) SDHC (r4rts.com)";
            for dir in ["SYSTEM", "_nds", "_pico", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: akmenu.id.clone(),
                archive_path: "boot.nds".into(),
                dest_rel: "boot.nds".into(),
                description: format!("AKMenu-Next {} launcher (/boot.nds)", akmenu.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: akmenu.id.clone(),
                archive_prefix: "_nds".into(),
                dest_rel: "_nds".into(),
                description: format!("AKMenu-Next {} themes & assets (/_nds)", akmenu.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: akmenu.id.clone(),
                archive_prefix: format!("{M3_AUTOBOOT_PREFIX}/SYSTEM"),
                dest_rel: "SYSTEM".into(),
                description: "M3DS Real AKMenu-Next autoboot loader (/SYSTEM)".into(),
            });
            for root_file in [
                "boot.eng",
                "boot.gb",
                "boot.jp",
                "loader.eng",
                "_ds_menu.sys",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: akmenu.id.clone(),
                    archive_path: format!("{M3_AUTOBOOT_PREFIX}/{root_file}"),
                    dest_rel: root_file.into(),
                    description: format!("M3DS Real autoboot file (/{root_file})"),
                });
            }
            for file in [
                "picoLoader7.bin",
                "picoLoader9.bin",
                "aplist.bin",
                "patchlist.bin",
                "savelist.bin",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: loader.id.clone(),
                    archive_path: file.into(),
                    dest_rel: format!("_pico/{file}"),
                    description: format!("M3DS Pico-Loader {} (/_pico/{file})", loader.version_tag),
                });
            }
            notes.push(
                "Existing folders such as /3ds are left untouched. Place .nds ROMs in /roms/nds."
                    .into(),
            );
        }
        MigrationPhaseId::DspicoSdSetup => {
            let launcher = require_artifact(artifacts, "pico_launcher")?;
            let loader = require_artifact(artifacts, "pico_loader_dspico")?;
            append_kernel_migration_ops(
                report,
                Some("_pico/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["_pico", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: launcher.id.clone(),
                archive_path: "LAUNCHER.nds".into(),
                dest_rel: "_picoboot.nds".into(),
                description: format!("Pico Launcher {} (/_picoboot.nds)", launcher.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: launcher.id.clone(),
                archive_prefix: "_pico".into(),
                dest_rel: "_pico".into(),
                description: "Pico Launcher themes (/_pico/themes)".into(),
            });
            for file in [
                "picoLoader7.bin",
                "picoLoader9.bin",
                "aplist.bin",
                "patchlist.bin",
                "savelist.bin",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: loader.id.clone(),
                    archive_path: file.into(),
                    dest_rel: format!("_pico/{file}"),
                    description: format!(
                        "DSpico Pico-Loader {} (/_pico/{file})",
                        loader.version_tag
                    ),
                });
            }
            notes.push("Place .nds ROMs in /roms/nds. Existing files stay untouched.".into());
        }
        MigrationPhaseId::DspicoAkmenuNext => {
            let akmenu = require_artifact(artifacts, "akmenu_next_pico")?;
            let loader = require_artifact(artifacts, "pico_loader_dspico")?;
            append_kernel_migration_ops(
                report,
                Some("_nds/akmenunext/cheats/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["_nds", "_pico", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: akmenu.id.clone(),
                description: format!(
                    "AKMenu-Next DSpico Edition {} (/_picoboot.nds & /_nds/akmenunext)",
                    akmenu.version_tag
                ),
            });
            for file in [
                "picoLoader7.bin",
                "picoLoader9.bin",
                "aplist.bin",
                "patchlist.bin",
                "savelist.bin",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: loader.id.clone(),
                    archive_path: file.into(),
                    dest_rel: format!("_pico/{file}"),
                    description: format!(
                        "DSpico Pico-Loader {} (/_pico/{file})",
                        loader.version_tag
                    ),
                });
            }
            notes.push(
                "Uses the native DSi-mode akmenu-next-pico package plus Pico_Loader_DSPICO. Place .nds ROMs in /roms/nds."
                    .into(),
            );
        }
        MigrationPhaseId::DspicoUf2Flash => {
            let fw = require_artifact(artifacts, "dspico_hybrid_fw")?;
            operations.push(PlanOp::StageArtifact {
                artifact_id: fw.id.clone(),
                dest_rel: fw.filename.clone(),
                expected_sha256: fw.sha256.clone(),
                size_bytes: fw.size_bytes,
                description: format!(
                    "Flash DSpico Hybrid Firmware ({}) to RPI-RP2",
                    fw.version_tag
                ),
            });
            notes.push(
                "RPI-RP2 automatically ejects and reboots once the UF2 finishes flashing.".into(),
            );
        }
        MigrationPhaseId::DspicoUf2Devkit => {
            let fw = require_artifact(artifacts, "dspico_devkit_fw")?;
            operations.push(PlanOp::StageArtifact {
                artifact_id: fw.id.clone(),
                dest_rel: fw.filename.clone(),
                expected_sha256: fw.sha256.clone(),
                size_bytes: fw.size_bytes,
                description: format!(
                    "Flash DSpico Devkit (Panda) Firmware ({}) to RPI-RP2",
                    fw.version_tag
                ),
            });
            notes.push(
                "RPI-RP2 automatically ejects and reboots once the UF2 finishes flashing.".into(),
            );
        }
        MigrationPhaseId::DspicoUf2Custom => {
            let fw = require_artifact(artifacts, "custom_local_uf2")?;
            operations.push(PlanOp::StageArtifact {
                artifact_id: fw.id.clone(),
                dest_rel: fw.filename.clone(),
                expected_sha256: fw.sha256.clone(),
                size_bytes: fw.size_bytes,
                description: format!("Flash custom UF2 ({}) to RPI-RP2", fw.filename),
            });
            notes.push(
                "Validated UF2 header before flashing. RPI-RP2 automatically ejects and reboots when done."
                    .into(),
            );
        }
        MigrationPhaseId::FlashcartPicoLauncher => {
            let pkg_id = match report.target {
                DeviceTarget::Ace3dsR4ils => "pico_ace3ds",
                DeviceTarget::DsttiDemon
                | DeviceTarget::DsttiClone
                | DeviceTarget::SupercardDsone => "pico_dstt",
                DeviceTarget::R4idsCn | DeviceTarget::Acekard2i | DeviceTarget::Bl2ckClone => {
                    "pico_ak2"
                }
                DeviceTarget::R4Original => "pico_r4",
                DeviceTarget::M3iZeroG003 => "pico_g003",
                DeviceTarget::M3dsReal => "pico_m3_package",
                _ => {
                    return Err(CoreError::new(
                        ErrorCode::UnsupportedState,
                        "Pico-Launcher standalone package does not match this flashcart hardware target.",
                    ));
                }
            };
            let pkg = require_artifact(artifacts, pkg_id)?;
            append_kernel_migration_ops(
                report,
                Some("_pico/usrcheat.dat"),
                matches!(
                    report.target,
                    DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003
                ),
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "roms/nds".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: pkg.id.clone(),
                description: format!("Pico-Launcher & Pico-Loader ({})", pkg.filename),
            });
            notes.push(
                "Place .nds ROMs in /roms/nds. Existing ROMs and saves stay untouched.".into(),
            );
        }
        MigrationPhaseId::FlashcartAkmenuNext => {
            let akmenu = require_artifact(artifacts, "akmenu_next")?;
            let (autoboot_dir, autoboot_files, loader_id): (&str, &[&str], &str) = match report
                .target
            {
                DeviceTarget::Ace3dsR4ils => (
                    "Autoboot/Ace3DS+",
                    &["_ds_menu.dat", "_dsmenu.dat"],
                    "pico_loader_ace3ds",
                ),
                DeviceTarget::DsttiDemon => ("Autoboot/R4i-SDHC", &["r4.dat"], "pico_loader_dstt"),
                DeviceTarget::DsttiClone => {
                    ("Autoboot/DSTT & DSTTi", &["ttmenu.dat"], "pico_loader_dstt")
                }
                DeviceTarget::R4idsCn => (
                    "Autoboot/R4 Ultra & r4ids.cn",
                    &["_ds_menu.dat"],
                    "pico_loader_ak2",
                ),
                DeviceTarget::Bl2ckClone => (
                    "Autoboot/R4iTT (Without Screw on Back)",
                    &["_ds_menu.dat"],
                    "pico_loader_ak2",
                ),
                DeviceTarget::R4Original => (
                    "Autoboot/Original R4 & M3 Simply",
                    &["_DS_MENU.DAT"],
                    "pico_loader_r4",
                ),
                DeviceTarget::SupercardDsone => (
                    "Autoboot/SuperCard DSONE SDHC & DSONEi",
                    &["scfw.sc"],
                    "pico_loader_dstt",
                ),
                DeviceTarget::M3iZeroG003 => (
                    "Autoboot/M3i Zero GMP-Z003",
                    &["system"],
                    "pico_loader_g003",
                ),
                DeviceTarget::EzflashParallel => (
                    "Autoboot/EZ Flash Parallel",
                    &["ezds.dat"],
                    "pico_loader_ezp",
                ),
                _ => {
                    return Err(CoreError::new(
                        ErrorCode::UnsupportedState,
                        "Use the dedicated M3DS Real, DSpico, or CycloDS/EDGE plan for this target.",
                    ));
                }
            };
            let loader = require_artifact(artifacts, loader_id)?;
            append_kernel_migration_ops(
                report,
                Some("_nds/akmenunext/cheats/usrcheat.dat"),
                matches!(
                    report.target,
                    DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003
                ),
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["_nds", "_pico", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: akmenu.id.clone(),
                archive_path: "boot.nds".into(),
                dest_rel: "boot.nds".into(),
                description: format!("AKMenu-Next {} (/boot.nds)", akmenu.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: akmenu.id.clone(),
                archive_prefix: "_nds".into(),
                dest_rel: "_nds".into(),
                description: format!("AKMenu-Next {} themes & assets (/_nds)", akmenu.version_tag),
            });
            for f in autoboot_files {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: akmenu.id.clone(),
                    archive_path: format!("{autoboot_dir}/{f}"),
                    dest_rel: (*f).into(),
                    description: format!("Autoboot shim (/{f})"),
                });
            }
            for file in [
                "picoLoader7.bin",
                "picoLoader9.bin",
                "aplist.bin",
                "patchlist.bin",
                "savelist.bin",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: loader.id.clone(),
                    archive_path: file.into(),
                    dest_rel: format!("_pico/{file}"),
                    description: format!("Pico-Loader {} (/_pico/{file})", loader.version_tag),
                });
            }
            notes.push(
                "Place .nds ROMs in /roms/nds. Includes Wood/AKAIO themes and per-game settings."
                    .into(),
            );
        }
        MigrationPhaseId::FlashcartWoodR4 => {
            let wood_id = match report.target {
                DeviceTarget::Ace3dsR4ils => "ace_wood",
                DeviceTarget::R4idsCn => "r4ids_wood",
                DeviceTarget::R4Original => "r4ds_wood",
                _ => {
                    return Err(CoreError::new(
                        ErrorCode::UnsupportedState,
                        "Wood R4 is only safe for Ace3DS+/R4iLS, R4i Gold 3DS (r4ids.cn), and Original R4 / M3 Simply.",
                    ));
                }
            };
            let wood = require_artifact(artifacts, wood_id)?;
            append_kernel_migration_ops(
                report,
                Some("__rpg/cheats/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: wood.id.clone(),
                description: format!("Wood R4 kernel ({})", wood.filename),
            });
            if report.target == DeviceTarget::R4Original {
                notes.push(
                    "Original R4 supports non-SDHC microSD cards (2 GB or smaller) only.".into(),
                );
            }
        }
        MigrationPhaseId::FlashcartR4iMenu43 => {
            if report.target != DeviceTarget::DsttiDemon {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "R4iMenu v4.3 is exclusively for DSTTi DEMON carts (r4isdhc.com 2014+).",
                ));
            }
            let menu = require_artifact(artifacts, "demon_r4imenu_43")?;
            append_kernel_migration_ops(
                report,
                Some("R4iMenu/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: menu.id.clone(),
                description: "R4iMenu v4.3 (Timebomb Removed + RTS)".into(),
            });
        }
        MigrationPhaseId::FlashcartR4iMenu187 => {
            if report.target != DeviceTarget::DsttiDemon {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "R4iMenu v1.87b is exclusively for DSTTi DEMON carts (r4i-sdhc.com).",
                ));
            }
            let menu = require_artifact(artifacts, "demon_r4imenu_187")?;
            append_kernel_migration_ops(
                report,
                Some("R4iMenu/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: menu.id.clone(),
                description: "R4iMenu v1.87b (Timebomb Removed + RTS)".into(),
            });
        }
        MigrationPhaseId::FlashcartDemonYsmenu => {
            if !matches!(
                report.target,
                DeviceTarget::DsttiDemon | DeviceTarget::DsttiClone | DeviceTarget::SupercardDsone
            ) {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "Brick prevention: YSMenu MUST NOT be installed on BL2CK, r4ids.cn, Ace3DS+, Acekard, DSTWO, or M3i Zero GMP-Z003 carts.",
                ));
            }
            let ys = require_artifact(artifacts, "demon_ysmenu")?;
            append_kernel_migration_ops(
                report,
                Some("TTMenu/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: ys.id.clone(),
                description: format!("RetroGameFan YSMenu {} (Timebomb-free)", ys.version_tag),
            });
        }
        MigrationPhaseId::FlashcartAkaio => {
            if report.target != DeviceTarget::Acekard2i {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "AKAIO 1.9.0 is specifically for genuine Acekard 2 / 2.1 / 2i carts.",
                ));
            }
            let akaio = require_artifact(artifacts, "akaio")?;
            append_kernel_migration_ops(
                report,
                Some("__aio/cheats/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: akaio.id.clone(),
                description: "AKAIO 1.9.0 kernel (/akmenu4.nds & /__aio)".into(),
            });
        }
        MigrationPhaseId::FlashcartBl2ck => {
            if report.target != DeviceTarget::Bl2ckClone {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "BL2CK 1.31.0 targets Acekard/R4iTT clones only.",
                ));
            }
            let bl2ck = require_artifact(artifacts, "bl2ck")?;
            append_kernel_migration_ops(
                report,
                Some("__rpg/cheats/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: bl2ck.id.clone(),
                description: "BL2CK 1.31.0 kernel (/akmenu4.nds, /_ds_menu.dat & /__rpg)".into(),
            });
        }
        MigrationPhaseId::FlashcartEos => {
            let (pkg_id, dest_cheat, desc) = match report.target {
                DeviceTarget::SupercardDsone => (
                    "dsone_eos",
                    "_dsone/usrcheat.dat",
                    "SuperCard DSONE Evolution OS SP6 (with RTS)",
                ),
                DeviceTarget::SupercardDstwo => (
                    "dstwo_eos",
                    "_dstwo/usrcheat.dat",
                    "SuperCard DSTWO Evolution OS 1.14 (RTS + CPU plugins)",
                ),
                _ => {
                    return Err(CoreError::new(
                        ErrorCode::UnsupportedState,
                        "Evolution OS is exclusively for SuperCard DSONE / DSTWO.",
                    ));
                }
            };
            let eos = require_artifact(artifacts, pkg_id)?;
            append_kernel_migration_ops(
                report,
                Some(dest_cheat),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: eos.id.clone(),
                description: desc.into(),
            });
        }
        MigrationPhaseId::FlashcartM3SakuraPico => {
            if report.target != DeviceTarget::M3iZeroG003 {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "Sakura + Pico-Launcher dual-boot is designed for M3i Zero [GMP-Z003].",
                ));
            }
            let sakura = require_artifact(artifacts, "m3_sakura")?;
            let pico = require_artifact(artifacts, "pico_g003")?;
            append_kernel_migration_ops(
                report,
                Some("_pico/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["SYSTEM", "_pico", "Games"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: sakura.id.clone(),
                archive_prefix: "SYSTEM".into(),
                dest_rel: "SYSTEM".into(),
                description: format!("M3 Sakura {} kernel (/SYSTEM)", sakura.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: pico.id.clone(),
                archive_prefix: "_pico".into(),
                dest_rel: "_pico".into(),
                description: "Pico-Loader G003 runtime (/_pico)".into(),
            });
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: pico.id.clone(),
                archive_path: "_picoboot.nds".into(),
                dest_rel: "_picoboot.nds".into(),
                description: "Pico-Launcher fallback (/_picoboot.nds)".into(),
            });
            notes.push(
                "Use Sakura for Real-Time Save (RTS) or launch _picoboot.nds for newer DS games."
                    .into(),
            );
        }
        MigrationPhaseId::FlashcartCycloOrEdge => {
            if report.target != DeviceTarget::CyclodsEdge {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "CycloDS/EDGE hybrid setup applies only to CycloDS Evolution / EDGE targets.",
                ));
            }
            let akmenu = require_artifact(artifacts, "akmenu_next")?;
            let bootstrap = require_artifact(artifacts, "nds_bootstrap")?;
            append_kernel_migration_ops(
                report,
                Some("_nds/akmenunext/cheats/usrcheat.dat"),
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            for dir in ["_nds", "roms/nds"] {
                operations.push(PlanOp::Mkdir {
                    rel_path: dir.into(),
                });
            }
            if let Some(edge) = artifacts.get("edge") {
                operations.push(PlanOp::ExtractArchiveRoot {
                    artifact_id: edge.id.clone(),
                    description: "EDGE OS 2.3 (/EDGE.DAT)".into(),
                });
            }
            if let Some(cyclo) = artifacts.get("cyclods") {
                operations.push(PlanOp::ExtractArchiveRoot {
                    artifact_id: cyclo.id.clone(),
                    description: "CycloDS Evolution 2.3 (/update.evo)".into(),
                });
            }
            operations.push(PlanOp::ExtractArchiveEntry {
                artifact_id: akmenu.id.clone(),
                archive_path: "boot.nds".into(),
                dest_rel: "boot.nds".into(),
                description: format!("AKMenu-Next {} (/boot.nds)", akmenu.version_tag),
            });
            operations.push(PlanOp::ExtractArchiveDir {
                artifact_id: akmenu.id.clone(),
                archive_prefix: "_nds".into(),
                dest_rel: "_nds".into(),
                description: "AKMenu-Next themes & assets (/_nds)".into(),
            });
            for bs_file in [
                "nds-bootstrap-release.nds",
                "nds-bootstrap-hb-release.nds",
                "release-bootstrap.ver",
            ] {
                operations.push(PlanOp::ExtractArchiveEntry {
                    artifact_id: bootstrap.id.clone(),
                    archive_path: bs_file.into(),
                    dest_rel: format!("_nds/{bs_file}"),
                    description: format!("nds-bootstrap (/_nds/{bs_file})"),
                });
            }
        }
        MigrationPhaseId::FlashcartStargate => {
            if report.target != DeviceTarget::Stargate3ds {
                return Err(CoreError::new(
                    ErrorCode::UnsupportedState,
                    "Stargate 3DS DS-mode kernel applies only to Stargate 3DS.",
                ));
            }
            let stargate = require_artifact(artifacts, "stargate")?;
            append_kernel_migration_ops(
                report,
                None,
                false,
                include_cleanup,
                &mut operations,
                &mut notes,
            );
            operations.push(PlanOp::Mkdir {
                rel_path: "Games".into(),
            });
            operations.push(PlanOp::ExtractArchiveRoot {
                artifact_id: stargate.id.clone(),
                description: "Stargate 3DS DS-Mode Kernel 1.0".into(),
            });
        }
    }

    validate_plan_ops(&operations)?;

    let has_deletions = operations
        .iter()
        .any(|op| matches!(op, PlanOp::DeleteRelPath { .. }));

    let reviewed_root = Some((report.card_path.clone(),report.root_token.clone(),report.detected_target));
    let canonical_payload = serde_json::to_vec(&(&reviewed_root, &phase, &operations))
        .map_err(|e| CoreError::new(ErrorCode::Serialization, e.to_string()))?;
    let plan_id = sha256_hex(&canonical_payload)[..16].to_string();

    Ok(MigrationPlan {
        reviewed_root,
        plan_id,
        phase,
        title: workflow.title.clone(),
        summary: workflow.summary.clone(),
        guide_url: workflow.guide_url.clone(),
        operations,
        has_deletions,
        safety_notices: pack.hardware.safety_notices,
        console_steps: workflow.console_steps.clone(),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::inspect_card;
    use std::fs;
    use tempfile::tempdir;

    fn sample_artifacts() -> BTreeMap<String, ResolvedArtifact> {
        let mut map = BTreeMap::new();
        for (id, tag, file) in [
            ("soundhax", "master", "soundhax-eur-n3ds.m4a"),
            ("otherapp", "v1.4.0", "otherapp.bin"),
            (
                "safeb9sinstaller",
                "v0.0.7",
                "SafeB9SInstaller-20170605-122940.zip",
            ),
            ("boot9strap", "1.4", "boot9strap-1.4.zip"),
            ("luma3ds", "v13.5", "Luma3DSv13.5.zip"),
            ("godmode9", "v2.1.1", "GodMode9-v2.1.1.zip"),
            ("finalize", "v1.8.2", "x_finalize_helper.firm"),
            ("finalize_romfs", "v1.8.2", "finalize.romfs"),
            (
                "m3_sakura",
                "1.49a",
                "m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
            ),
            ("m3_ysmenu", "v7.06", "iTouchDS_YSMenu_7.06.zip"),
            (
                "m3_ysmenu_autoboot",
                "latest",
                "M3_YSMenu_autoboot_package.zip",
            ),
            ("pico_m3_package", "latest", "pico_package_M3DS.zip"),
            ("akmenu_next", "v1.2.4", "akmenu-next-flashcart.zip"),
            ("akmenu_next_pico", "v1.2.4", "akmenu-next-pico.zip"),
            ("pico_loader_m3ds", "v1.7.1", "Pico_Loader_M3DS.zip"),
            ("pico_loader_g003", "v1.7.1", "Pico_Loader_G003.zip"),
            ("pico_loader_ace3ds", "v1.7.1", "Pico_Loader_ACE3DS.zip"),
            ("pico_loader_dstt", "v1.7.1", "Pico_Loader_DSTT.zip"),
            ("pico_loader_ak2", "v1.7.1", "Pico_Loader_AK2.zip"),
            ("pico_loader_r4", "v1.7.1", "Pico_Loader_R4.zip"),
            ("pico_loader_ezp", "v1.7.1", "Pico_Loader_EZP.zip"),
            ("pico_ace3ds", "latest", "pico_package_ACE3DS.zip"),
            ("pico_dstt", "latest", "pico_package_DSTT.zip"),
            ("pico_ak2", "latest", "pico_package_AK2.zip"),
            ("pico_r4", "latest", "pico_package_R4.zip"),
            ("pico_g003", "latest", "pico_package_G003.zip"),
            ("ace_wood", "1.62", "Ace3DS+_R4iLS_Wood_R4_1.62.zip"),
            ("r4ids_wood", "1.64", "r4ids.cn_Wood_R4_1.64.zip"),
            ("r4ds_wood", "1.62", "R4DS_Wood_R4_1.62.zip"),
            ("demon_r4imenu_43", "4.3", "r4isdhc.com_DEMON_4.3.zip"),
            ("demon_r4imenu_187", "1.87b", "r4i-sdhc.com_DEMON_1.87b.zip"),
            ("demon_ysmenu", "7.06", "DEMON_YSMenu_7.06.zip"),
            ("akaio", "1.9.0", "AKAIO_1.9.0-20121129.zip"),
            ("bl2ck", "1.31.0", "BL2CK_1.31.0.zip"),
            (
                "dsone_eos",
                "sp6",
                "SuperCard_DSONE_SDHC_EOS_sp6_20121206.zip",
            ),
            ("dstwo_eos", "1.14", "SuperCard_DSTWO_EOS_1.14.zip"),
            ("edge", "2.3", "EDGE_OS_2.3.zip"),
            ("cyclods", "2.3", "CycloDS_Evolution_2.3.zip"),
            ("stargate", "1.0", "stargate-3ds.com_Kernel_1.0.zip"),
            ("nds_bootstrap", "latest", "nds-bootstrap.zip"),
            ("pico_launcher", "v1.3.0", "Pico_Launcher.zip"),
            ("pico_loader_dspico", "v1.7.1", "Pico_Loader_DSPICO.zip"),
            ("dspico_hybrid_fw", "1.4", "DSpico_Hybrid_B9S-1.3_GCD.uf2"),
            ("dspico_devkit_fw", "1.4", "DSpico-profi200-dev.uf2"),
            ("custom_local_uf2", "local", "WRFUxxed.uf2"),
        ] {
            map.insert(
                id.into(),
                ResolvedArtifact {
                    id: id.into(),
                    version_tag: tag.into(),
                    filename: file.into(),
                    sha256: "0".repeat(64),
                    size_bytes: 1024,
                    download_url: format!("https://github.com/example/{file}"),
                },
            );
        }
        map
    }

    #[test]
    fn soundhax_filename_rules() {
        assert_eq!(
            soundhax_filename(Region::Eur, ConsoleModel::New3ds, Some("9.2.0-20E")).unwrap(),
            "soundhax-eur-n3ds.m4a"
        );
        assert_eq!(
            soundhax_filename(Region::Usa, ConsoleModel::Old3ds, Some("9.2.0-20U")).unwrap(),
            "soundhax-usa-o3ds-post5.0.m4a"
        );
        assert_eq!(
            soundhax_filename(Region::Jpn, ConsoleModel::Old3ds, Some("4.5.0-10J")).unwrap(),
            "soundhax-jpn-o3ds-v3.xand4.x.m4a"
        );
    }

    #[test]
    fn never_deletes_nintendo_3ds_root_or_id0() {
        assert!(validate_safe_delete_path("Nintendo 3DS").is_err());
        assert!(
            validate_safe_delete_path("Nintendo 3DS/a9def58231467d96fef0909d6ea9986d").is_err()
        );
        assert!(
            validate_safe_delete_path(
                "Nintendo 3DS/a9def58231467d96fef0909d6ea9986d/0123456789abcdef0123456789abcdef/title"
            )
            .is_err()
        );
        assert!(validate_safe_delete_path("../etc/passwd").is_err());
        assert!(validate_safe_delete_path("boot.firm").is_err());
        assert!(
            validate_safe_delete_path(
                "Nintendo 3DS/a9def58231467d96fef0909d6ea9986d/0123456789abcdef0123456789abcdef/extdata/00000000/00000098"
            )
            .is_ok()
        );
    }

    #[test]
    fn phase1_plan_is_deterministic_and_clears_only_sysnand_extdata() {
        let dir = tempdir().unwrap();
        let sys_id0 = "a9def58231467d96fef0909d6ea9986d";
        let emu_id0 = "b99e56cebafd3b20234cf74e835d32d9";
        let id1 = "0123456789abcdef0123456789abcdef";
        fs::create_dir_all(dir.path().join(format!(
            "Nintendo 3DS/{sys_id0}/{id1}/extdata/00000000/00000098"
        )))
        .unwrap();
        fs::create_dir_all(
            dir.path()
                .join(format!("Nintendo 3DS/{emu_id0}/{id1}/title")),
        )
        .unwrap();
        fs::write(
            dir.path()
                .join(format!("Nintendo 3DS/{emu_id0}/{id1}/title/game.app")),
            vec![1u8; 4096],
        )
        .unwrap();
        fs::write(dir.path().join("ReiNand.dat"), b"reinand").unwrap();
        fs::write(dir.path().join("arm9loaderhax.bin"), b"a9lh").unwrap();
        fs::write(
            dir.path().join("ropbinpayload_menuhax_EUR12288_new3ds.bin"),
            vec![0u8; 32],
        )
        .unwrap();

        let report = inspect_card(dir.path()).unwrap();
        let artifacts = sample_artifacts();

        // Ambiguous hardware check blocks Phase 1 until confirmed.
        assert!(
            build_migration_plan(
                &report,
                &ConsoleCheckInput::default(),
                MigrationPhaseId::Phase1InstallB9s,
                &artifacts,
                false,
            )
            .is_err()
        );

        let check = ConsoleCheckInput {
            boot_without_sd: BootWithoutSdResult::BootsToHomeMenu,
            firmware_version: Some("9.2.0-20E".into()),
            ..Default::default()
        };

        let p1 = build_migration_plan(
            &report,
            &check,
            MigrationPhaseId::Phase1InstallB9s,
            &artifacts,
            false,
        )
        .unwrap();
        let p1_repeat = build_migration_plan(
            &report,
            &check,
            MigrationPhaseId::Phase1InstallB9s,
            &artifacts,
            false,
        )
        .unwrap();
        assert_eq!(p1.plan_id, p1_repeat.plan_id);
        assert!(p1.has_deletions);
        let deletes: Vec<_> = p1
            .operations
            .iter()
            .filter_map(|op| match op {
                PlanOp::DeleteRelPath { rel_path, .. } => Some(rel_path.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            deletes,
            vec![
                "Nintendo 3DS/a9def58231467d96fef0909d6ea9986d/0123456789abcdef0123456789abcdef/extdata/00000000/00000098"
            ]
        );
    }

    #[test]
    fn phase2_phase3_and_update_plans_build() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Nintendo 3DS")).unwrap();
        fs::write(dir.path().join("boot.firm"), b"Luma3DS v13.0").unwrap();
        fs::write(dir.path().join("ReiNand.dat"), b"old").unwrap();

        let report = inspect_card(dir.path()).unwrap();
        let artifacts = sample_artifacts();
        let check = ConsoleCheckInput::default();

        let p2 = build_migration_plan(
            &report,
            &check,
            MigrationPhaseId::Phase2MoveEmuNand,
            &artifacts,
            false,
        )
        .unwrap();
        assert!(!p2.has_deletions);

        let p3 = build_migration_plan(
            &report,
            &check,
            MigrationPhaseId::Phase3FinalizeAndCleanup,
            &artifacts,
            true,
        )
        .unwrap();
        assert!(p3.has_deletions);

        let upd = build_migration_plan(
            &report,
            &check,
            MigrationPhaseId::UpdateLumaOnly,
            &artifacts,
            false,
        )
        .unwrap();
        assert!(!upd.has_deletions);
    }

    #[test]
    fn m3ds_and_dspico_plans_are_non_destructive_and_packs_valid() {
        assert_eq!(crate::pack::builtin_packs().len(), 4);

        let sd_dir = tempdir().unwrap();

        let m3_report = crate::inspect::inspect_card_for_target(
            sd_dir.path(),
            Some(crate::inspect::DeviceTarget::M3dsReal),
        )
        .unwrap();
        let artifacts = sample_artifacts();
        let check = ConsoleCheckInput::default();

        for phase in [
            MigrationPhaseId::M3SakuraYsmenuDualBoot,
            MigrationPhaseId::M3YsmenuStandalone,
            MigrationPhaseId::M3PicoLauncher,
            MigrationPhaseId::M3AkmenuNext,
            MigrationPhaseId::DspicoSdSetup,
            MigrationPhaseId::DspicoAkmenuNext,
        ] {
            let plan = build_migration_plan(&m3_report, &check, phase, &artifacts, false).unwrap();
            assert!(!plan.has_deletions);
            assert!(!plan.operations.is_empty());
        }

        // Fresh SD card overridden to Nintendo 3DS can prepare Luma3DS + GodMode9
        let fresh_3ds = crate::inspect::inspect_card_for_target(
            sd_dir.path(),
            Some(crate::inspect::DeviceTarget::Nintendo3ds),
        )
        .unwrap();
        let fresh_plan = build_migration_plan(
            &fresh_3ds,
            &check,
            MigrationPhaseId::UpdateLumaOnly,
            &artifacts,
            false,
        )
        .unwrap();
        assert!(!fresh_plan.has_deletions);
        assert!(
            fresh_plan
                .operations
                .iter()
                .any(|op| matches!(op, PlanOp::ExtractArchiveEntry { dest_rel, .. } if dest_rel == "luma/payloads/GodMode9.firm"))
        );

        // UF2 plans require INFO_UF2.TXT
        assert!(
            build_migration_plan(
                &m3_report,
                &check,
                MigrationPhaseId::DspicoUf2Flash,
                &artifacts,
                false,
            )
            .is_err()
        );

        let uf2_dir = tempdir().unwrap();
        fs::write(uf2_dir.path().join("INFO_UF2.TXT"), b"UF2 Bootloader\n").unwrap();
        let uf2_report = inspect_card(uf2_dir.path()).unwrap();
        for uf2_phase in [
            MigrationPhaseId::DspicoUf2Flash,
            MigrationPhaseId::DspicoUf2Devkit,
            MigrationPhaseId::DspicoUf2Custom,
        ] {
            let uf2_plan =
                build_migration_plan(&uf2_report, &check, uf2_phase, &artifacts, false).unwrap();
            assert!(!uf2_plan.has_deletions);
            assert_eq!(uf2_plan.operations.len(), 1);
        }
    }

    #[test]
    fn universal_flashcart_plans_and_brick_guards() {
        let dir = tempdir().unwrap();
        let artifacts = sample_artifacts();
        let check = ConsoleCheckInput::default();

        let valid_pairs = [
            (
                DeviceTarget::Ace3dsR4ils,
                MigrationPhaseId::FlashcartPicoLauncher,
            ),
            (
                DeviceTarget::Ace3dsR4ils,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (DeviceTarget::Ace3dsR4ils, MigrationPhaseId::FlashcartWoodR4),
            (
                DeviceTarget::DsttiDemon,
                MigrationPhaseId::FlashcartR4iMenu43,
            ),
            (
                DeviceTarget::DsttiDemon,
                MigrationPhaseId::FlashcartR4iMenu187,
            ),
            (
                DeviceTarget::DsttiDemon,
                MigrationPhaseId::FlashcartDemonYsmenu,
            ),
            (
                DeviceTarget::DsttiDemon,
                MigrationPhaseId::FlashcartPicoLauncher,
            ),
            (
                DeviceTarget::DsttiDemon,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (
                DeviceTarget::DsttiClone,
                MigrationPhaseId::FlashcartDemonYsmenu,
            ),
            (
                DeviceTarget::DsttiClone,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (DeviceTarget::R4idsCn, MigrationPhaseId::FlashcartWoodR4),
            (DeviceTarget::R4idsCn, MigrationPhaseId::FlashcartAkmenuNext),
            (DeviceTarget::Acekard2i, MigrationPhaseId::FlashcartAkaio),
            (
                DeviceTarget::Acekard2i,
                MigrationPhaseId::FlashcartPicoLauncher,
            ),
            (DeviceTarget::Bl2ckClone, MigrationPhaseId::FlashcartBl2ck),
            (
                DeviceTarget::Bl2ckClone,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (DeviceTarget::R4Original, MigrationPhaseId::FlashcartWoodR4),
            (
                DeviceTarget::R4Original,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (DeviceTarget::SupercardDsone, MigrationPhaseId::FlashcartEos),
            (
                DeviceTarget::SupercardDsone,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (DeviceTarget::SupercardDstwo, MigrationPhaseId::FlashcartEos),
            (
                DeviceTarget::M3iZeroG003,
                MigrationPhaseId::FlashcartM3SakuraPico,
            ),
            (
                DeviceTarget::M3iZeroG003,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (
                DeviceTarget::EzflashParallel,
                MigrationPhaseId::FlashcartAkmenuNext,
            ),
            (
                DeviceTarget::CyclodsEdge,
                MigrationPhaseId::FlashcartCycloOrEdge,
            ),
            (
                DeviceTarget::Stargate3ds,
                MigrationPhaseId::FlashcartStargate,
            ),
        ];

        for (target, phase) in valid_pairs {
            let rep = crate::inspect::inspect_card_for_target(dir.path(), Some(target)).unwrap();
            let plan = build_migration_plan(&rep, &check, phase, &artifacts, false).unwrap();
            assert!(!plan.operations.is_empty());
        }

        // Brick-prevention checks: YSMenu MUST be rejected on non-DSTT hardware
        for unsafe_target in [
            DeviceTarget::Bl2ckClone,
            DeviceTarget::R4idsCn,
            DeviceTarget::Ace3dsR4ils,
            DeviceTarget::Acekard2i,
            DeviceTarget::SupercardDstwo,
            DeviceTarget::M3iZeroG003,
        ] {
            let rep =
                crate::inspect::inspect_card_for_target(dir.path(), Some(unsafe_target)).unwrap();
            assert!(
                build_migration_plan(
                    &rep,
                    &check,
                    MigrationPhaseId::FlashcartDemonYsmenu,
                    &artifacts,
                    false,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn kernel_to_kernel_migration_preserves_cheats_dot0_saves_and_bios() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("SYSTEM")).unwrap();
        fs::write(dir.path().join("SYSTEM/g6dsload.eng"), b"sakura").unwrap();
        fs::create_dir_all(dir.path().join("TTMenu")).unwrap();
        fs::write(dir.path().join("TTMenu/m3dldi.dat"), b"dldi").unwrap();
        fs::write(dir.path().join("TTMenu/usrcheat.dat"), b"cheatdb").unwrap();
        fs::create_dir_all(dir.path().join("Games")).unwrap();
        fs::write(dir.path().join("Games/Mario.nds"), b"rom").unwrap();
        fs::write(dir.path().join("Games/Mario.0"), b"save0").unwrap();
        fs::create_dir_all(dir.path().join("_pico")).unwrap();
        fs::write(dir.path().join("_pico/biosnds7.rom"), b"bios").unwrap();

        let report = inspect_card(dir.path()).unwrap();
        let artifacts = sample_artifacts();
        let plan = build_migration_plan(
            &report,
            &ConsoleCheckInput::default(),
            MigrationPhaseId::M3AkmenuNext,
            &artifacts,
            true,
        )
        .unwrap();

        assert!(plan.has_deletions);
        assert!(plan.operations.iter().any(|op| matches!(
            op,
            PlanOp::CopyRelPath { from_rel, to_rel, .. }
                if from_rel == "TTMenu/usrcheat.dat" && to_rel == "_nds/akmenunext/cheats/usrcheat.dat"
        )));
        assert!(plan.operations.iter().any(|op| matches!(
            op,
            PlanOp::CopyRelPath { from_rel, to_rel, .. }
                if from_rel == "Games/Mario.0" && to_rel == "Games/Mario.sav"
        )));
        assert!(!plan.operations.iter().any(|op| matches!(
            op,
            PlanOp::DeleteRelPath { rel_path, .. }
                if rel_path.starts_with("Games") || rel_path == "_pico/biosnds7.rom"
        )));
        assert!(plan.operations.iter().any(|op| matches!(
            op,
            PlanOp::DeleteRelPath { rel_path, .. } if rel_path == "TTMenu"
        )));
    }
}
