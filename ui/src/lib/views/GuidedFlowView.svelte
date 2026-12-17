<script lang="ts">
  import type { GuidedStep, ProposedPlan } from '../plans';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon, { type IconName } from '../ui/Icon.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    formatBytes,
    formatDuration,
    type BackupMode,
    type BackupReport,
    type CardReport,
    type ConsoleCheckInput,
    type ConsoleModel,
    type ExecutionReport,
    type MigrationPhaseId,
    type MigrationPlan,
    type PackBundle,
    type PlanOp,
    type ProgressEvent,
    type Region,
    type ResolvedArtifact,
  } from '../types';

  interface ValidationCheck {
    status: 'pass' | 'warn' | 'fail' | 'pending';
    label: string;
    detail: string;
  }

  interface Props {
    targetName: string;
    busy: boolean;
    ejected: boolean;
    plan: Pick<ProposedPlan, 'id' | 'steps'>;
    stepIndex: number;
    report: CardReport;
    packBundles: PackBundle[];
    consoleCheck: ConsoleCheckInput;
    backupMode: BackupMode;
    backupReport: BackupReport | null;
    manualBackupConfirmed: boolean;
    backupBusy: boolean;
    backupError: string | null;
    artifacts: Record<string, ResolvedArtifact>;
    upstreamWarnings: string[];
    fetchingUpstream: boolean;
    fetchError: string | null;
    builtPlan: MigrationPlan | null;
    planning: boolean;
    planError: string | null;
    executing: boolean;
    execError: string | null;
    execReport: ExecutionReport | null;
    progress: ProgressEvent | null;
    scanning: boolean;
    ejecting: boolean;
    ejectMessage: string | null;
    onBackToPlans: () => void;
    onSelectStep: (idx: number) => void;
    onUpdateCheck: (next: ConsoleCheckInput) => void;
    onChangeBackupMode: (mode: BackupMode) => void;
    onToggleManualBackup: (val: boolean) => void;
    onStartBackup: () => void;
    onResumeBackup: (existingDir?: string) => void;
    onFetchUpstream: () => void;
    onStageLocalUf2: () => void;
    onBuildPlan: (phase: MigrationPhaseId, includeCleanup: boolean) => void;
    onExecutePlan: (confirmWrites: boolean, confirmDeletes: boolean) => void;
    onEject: () => void;
    onRescan: () => void;
  }

  let {
    plan,
    targetName,
    busy,
    ejected,
    stepIndex,
    report,
    packBundles,
    consoleCheck,
    backupMode,
    backupReport,
    manualBackupConfirmed,
    backupBusy,
    backupError,
    artifacts,
    upstreamWarnings,
    fetchingUpstream,
    fetchError,
    builtPlan,
    planning,
    planError,
    executing,
    execError,
    execReport,
    progress,
    scanning,
    ejecting,
    ejectMessage,
    onBackToPlans,
    onSelectStep,
    onUpdateCheck,
    onChangeBackupMode,
    onToggleManualBackup,
    onStartBackup,
    onResumeBackup,
    onFetchUpstream,
    onStageLocalUf2,
    onBuildPlan,
    onExecutePlan,
    onEject,
    onRescan,
  }: Props = $props();

  let confirmWrites = $state(false);
  let confirmDeletes = $state(false);
  let migrateReplaceOldKernel = $state(false);
  let checkedConsoleSteps = $state<Record<number, boolean>>({});
  let autoBuiltStepKey = $state<string | null>(null);

  const step: GuidedStep = $derived(plan.steps[stepIndex] ?? plan.steps[0]);
  const hasBackup = $derived(Boolean(backupReport?.completed) || manualBackupConfirmed);
  const artifactList = $derived(Object.values(artifacts));
  const isLastStep = $derived(stepIndex >= plan.steps.length - 1);

  $effect(() => {
    // Reset per-step checkboxes when switching step or plan
    step.id;
    plan.id;
    migrateReplaceOldKernel = Boolean(step.includeCleanup);
  });

  $effect(() => {
    // Reset confirmation checkboxes when builtPlan changes
    step.id;
    builtPlan?.plan_id;
    confirmWrites = false;
    confirmDeletes = false;
    checkedConsoleSteps = {};
  });

  $effect(() => {
    // Automatically build the reviewed plan whenever we enter a stage_phase step and releases are already fetched
    if (step.kind === 'stage_phase' && step.phase && artifactList.length > 0) {
      const key = `${step.id}:${artifactList.length}:${migrateReplaceOldKernel}:${consoleCheck.boot_without_sd}:${consoleCheck.region_override ?? ''}:${consoleCheck.model_override ?? ''}`;
      if (autoBuiltStepKey !== key && (!builtPlan || builtPlan.phase !== step.phase)) {
        autoBuiltStepKey = key;
        onBuildPlan(step.phase, migrateReplaceOldKernel);
      }
    }
  });

  const stepHero = $derived.by((): { image: string; icon: IconName; label: string } => {
    if (step.kind === 'backup') {
      return { image: '/previews/step-backup.svg', icon: 'hard-drive', label: 'Safety Backup' };
    }
    if (step.kind === 'console_check') {
      return { image: '/previews/step-console-check.svg', icon: 'gamepad', label: 'Console Check' };
    }
    if (step.kind === 'stage_phase') {
      if (step.phase?.startsWith('dspico_uf2')) {
        return { image: '/previews/step-usb-flash.svg', icon: 'cpu', label: 'USB Firmware Flash' };
      }
      return { image: '/previews/step-stage-files.svg', icon: 'download', label: 'Stage & Verify' };
    }
    return { image: '/previews/step-eject-console.svg', icon: 'eject', label: 'Run on Hardware' };
  });

  const consoleActionHeading = $derived.by(() => {
    if (step.phase?.startsWith('dspico_uf2')) return 'Complete your DSpico USB flash:';
    if (report.target === 'nintendo_3ds') return 'Follow these steps on your 3DS:';
    return 'Follow these steps on your DS / 3DS:';
  });

  const consoleEjectLabel = $derived.by(() => {
    if (step.phase?.startsWith('dspico_uf2')) return 'Eject RPI-RP2 (if mounted)';
    return 'Safe Eject SD Card';
  });

  function effectiveRegion(): Region {
    return consoleCheck.region_override && consoleCheck.region_override !== 'unknown'
      ? consoleCheck.region_override
      : report.region;
  }

  function effectiveModel(): ConsoleModel {
    return consoleCheck.model_override && consoleCheck.model_override !== 'unknown'
      ? consoleCheck.model_override
      : report.model;
  }

  function expectedSoundhaxName(): string | null {
    const reg = effectiveRegion();
    const mdl = effectiveModel();
    if (!['eur', 'usa', 'jpn', 'kor'].includes(reg)) return null;
    if (mdl === 'new3ds') return `soundhax-${reg}-n3ds.m4a`;
    if (mdl === 'old3ds') return `soundhax-${reg}-o3ds-post5.0.m4a`;
    return null;
  }

  const consoleCheckValidations = $derived.by((): ValidationCheck[] => {
    const checks: ValidationCheck[] = [];
    if (consoleCheck.boot_without_sd === 'boots_to_home_menu') {
      checks.push({
        status: 'pass',
        label: 'Boot behavior confirmed (MenuHax / SysNAND)',
        detail: 'Console boots normally without the SD card — Soundhax is safe to run.',
      });
    } else if (consoleCheck.boot_without_sd === 'blue_led_flashes_off') {
      checks.push({
        status: 'fail',
        label: 'A9LH detected (blue LED flashes off)',
        detail:
          'Do not run Soundhax. Your console uses arm9loaderhax; follow 3ds.hacks.guide/a9lh-to-b9s instead.',
      });
    } else {
      checks.push({
        status: 'pending',
        label: 'Boot-without-SD check pending',
        detail: 'Select what happened when you powered on the 3DS without the SD card.',
      });
    }

    const sh = expectedSoundhaxName();
    if (sh) {
      checks.push({
        status: 'pass',
        label: `Region & model resolved (${effectiveRegion().toUpperCase()} · ${effectiveModel() === 'new3ds' ? 'New 3DS' : 'Old 3DS'})`,
        detail: `Will use ${sh}.`,
      });
    } else {
      checks.push({
        status: 'pending',
        label: 'Region or model not yet set',
        detail: 'Pick EUR/USA/JPN/KOR and New 3DS / Old 3DS above.',
      });
    }

    if (report.id0_folders.length >= 2) {
      const selectedId0 =
        consoleCheck.sysnand_id0_override ??
        report.id0_folders.find(
          (f) => f.likely_role === 'likely_sys_nand' && f.menuhax_extdata_paths.length > 0,
        )?.id0;
      checks.push(
        selectedId0
          ? {
              status: 'pass',
              label: 'SysNAND extdata target identified',
              detail: `Only HOME Menu extdata inside ${selectedId0.slice(0, 8)}… will be cleared; EmuNAND games stay untouched.`,
            }
          : {
              status: 'warn',
              label: 'SysNAND ID0 unclear',
              detail: 'Select which Nintendo 3DS ID0 holds SysNAND above.',
            },
      );
    }

    return checks;
  });

  const consoleActionValidations = $derived.by((): ValidationCheck[] => {
    const checks: ValidationCheck[] = [];
    const phase = step.phase;
    if (phase === 'phase1_install_b9s') {
      checks.push(
        report.has_boot_firm
          ? {
              status: 'pass',
              label: `Luma3DS boot.firm present${report.luma_version ? ` (v${report.luma_version})` : ''}`,
              detail: 'boot.firm is on the SD card root.',
            }
          : {
              status: 'fail',
              label: 'boot.firm missing',
              detail: 'Go back to the staging step to write boot.firm.',
            },
      );
      checks.push(
        report.has_luma_config
          ? {
              status: 'pass',
              label: 'Luma3DS booted on your 3DS (config saved)',
              detail: 'Found /luma/config.ini created by your console after pressing Start.',
            }
          : {
              status: 'pending',
              label: 'Waiting for first Luma3DS boot on console',
              detail:
                'Once you finish SafeB9SInstaller and press Start in Luma3DS config, re-insert the SD card and click Validate.',
            },
      );
      const anyMenuhaxExtdata = report.id0_folders.some(
        (f) => f.likely_role === 'likely_sys_nand' && f.menuhax_extdata_paths.length > 0,
      );
      if (report.has_boot_firm && report.has_luma_config) {
        checks.push({
          status: 'pass',
          label: 'boot9strap + Luma3DS active (MenuHax bypassed)',
          detail:
            'Your console boots directly into Luma3DS. Any fresh HOME Menu extdata folder on SysNAND is normal stock data recreated by the Home Menu.',
        });
      } else {
        checks.push(
          anyMenuhaxExtdata
            ? {
                status: 'warn',
                label: 'MenuHax extdata still present on SysNAND ID0',
                detail: 'Check Step 2 staging if MenuHax still triggers before installing boot9strap.',
              }
            : {
                status: 'pass',
                label: 'MenuHax extdata cleared',
                detail: 'SysNAND HOME Menu extdata is clean.',
              },
        );
      }
    } else if (phase === 'phase2_move_emu_nand') {
      checks.push(
        report.has_godmode9
          ? {
              status: 'pass',
              label: 'GodMode9.firm present in /luma/payloads',
              detail: 'Hold (Start) while powering on the 3DS to launch GodMode9.',
            }
          : {
              status: 'fail',
              label: 'GodMode9.firm missing',
              detail: 'Return to the previous step to stage GodMode9.',
            },
      );
      if (!report.has_emunand_split) {
        checks.push({
          status: 'pass',
          label: 'Single Nintendo 3DS folder detected',
          detail: 'EmuNAND split has been consolidated.',
        });
      } else if (report.likely_emunand_migrated) {
        checks.push({
          status: 'pass',
          label: `EmuNAND migration complete (${report.id0_folders.length} ID0 folders on card)`,
          detail:
            'Your games run from the main ID0 folder on SysNAND; the small pre-migration SysNAND folder is harmless unused data (or run GodMode9 SD format menu later to reclaim hidden space).',
        });
      } else {
        checks.push({
          status: 'warn',
          label: `EmuNAND split still on card (${report.id0_folders.length} ID0 folders)`,
          detail:
            'This is normal if you kept the old folders after Restore SysNAND (safe); optionally use GodMode9 SD format menu after backing up to reclaim space.',
        });
      }
      if (report.luma_autoboot_emunand) {
        checks.push({
          status: 'warn',
          label: "Luma3DS 'Autoboot EmuNAND' is enabled",
          detail:
            "Hold (Select) on boot and uncheck 'Autoboot EmuNAND' so your 3DS boots into SysNAND ('Sys') instead of EmuNAND ('Emu').",
        });
      }
    } else if (phase === 'phase3_finalize_and_cleanup') {
      if (report.luma_autoboot_emunand) {
        checks.push({
          status: 'warn',
          label: "Luma3DS 'Autoboot EmuNAND' is enabled",
          detail:
            "Hold (Select) on boot and uncheck 'Autoboot EmuNAND' so your 3DS boots into SysNAND ('Sys') instead of EmuNAND ('Emu').",
        });
      }
      const hasUU =
        report.homebrew_apps.some((a) => a.name.toLowerCase() === 'universal-updater') ||
        report.installed_modern_titles.includes('Universal-Updater');
      checks.push(
        hasUU
          ? {
              status: 'pass',
              label:
                report.installed_modern_titles.length > 0
                  ? `Modern homebrew installed (${report.installed_modern_titles.join(', ')})`
                  : 'Modern homebrew installed',
              detail: 'Universal-Updater and the modern HOME Menu suite are ready.',
            }
          : report.has_finalize_script
            ? {
                status: 'pending',
                label: 'Finalize script extracted — run it in GodMode9',
                detail:
                  'Hold (Start) on boot to open GodMode9, then press (Home) → Scripts… → finalize → (A).',
              }
            : {
                status: 'pending',
                label: 'Waiting for Finalizing Setup to run on 3DS',
                detail:
                  'Hold (X) on boot to launch x_finalize_helper.firm, then run Home → Scripts… → finalize in GodMode9.',
              },
      );
      checks.push(
        report.has_nand_backup
          ? {
              status: 'pass',
              label: 'SysNAND backup found in /gm9/backups',
              detail:
                'Copy SD:/gm9/backups (essential.exefs + sysnand .bin/.sha) to your Mac for safekeeping.',
            }
          : {
              status: 'pending',
              label: 'SysNAND backup not created yet',
              detail: 'Created automatically in /gm9/backups when finalize.gm9 finishes.',
            },
      );
      checks.push(
        report.legacy_clutter.length === 0
          ? {
              status: 'pass',
              label: 'No 2016 legacy clutter remaining',
              detail: 'ReiNand, MenuHax, downgrade caches, and staging leftovers are cleaned up.',
            }
          : {
              status: 'warn',
              label: `${report.legacy_clutter.length} legacy items remain`,
              detail: 'Run Clean Up in the previous step or ignore if you chose to keep legacy files.',
            },
      );
    } else if (phase === 'update_luma_only') {
      const targetVer = artifacts.luma3ds?.version_tag?.replace(/^v/i, '');
      const matches = targetVer && report.luma_version && report.luma_version === targetVer;
      checks.push(
        matches
          ? {
              status: 'pass',
              label: `Luma3DS v${report.luma_version} confirmed on card`,
              detail: 'Matches the latest fetched official release.',
            }
          : {
              status: report.has_boot_firm ? 'pass' : 'fail',
              label: `Luma3DS ${report.luma_version ? `v${report.luma_version}` : 'present'}`,
              detail: 'Hold (Select) on 3DS boot to confirm the updated version on screen.',
            },
      );
    } else if (phase === 'm3_sakura_ysmenu_dual_boot') {
      checks.push(
        report.m3_has_sakura
          ? {
              status: 'pass',
              label: 'M3 Sakura /SYSTEM kernel present',
              detail: 'Sakura assets and fonts are on the SD card.',
            }
          : {
              status: 'fail',
              label: 'M3 Sakura /SYSTEM missing',
              detail: 'Return to the previous step to extract M3 Sakura.',
            },
      );
      checks.push(
        report.m3_has_ysmenu
          ? {
              status: 'pass',
              label: 'YSMenu fallback (/TTMenu & /YSMenu.nds) present',
              detail: 'Launch YSMenu.nds inside Sakura for post-2011 DS releases.',
            }
          : {
              status: 'fail',
              label: 'YSMenu files missing',
              detail: 'Return to the previous step to extract YSMenu 7.06.',
            },
      );
    } else if (phase === 'm3_ysmenu_standalone') {
      checks.push(
        report.m3_has_ysmenu
          ? {
              status: 'pass',
              label: 'YSMenu autoboot files present',
              detail: 'Put your .nds ROMs in /Games and boot your M3DS Real.',
            }
          : {
              status: 'fail',
              label: 'YSMenu files missing',
              detail: 'Return to the previous step to write YSMenu Standalone.',
            },
      );
    } else if (phase === 'm3_pico_launcher') {
      checks.push(
        report.m3_has_pico
          ? {
              status: 'pass',
              label: 'Pico-Launcher + Pico-Loader for M3DS Real present',
              detail: 'Put your .nds ROMs in /roms/nds and boot your M3DS Real.',
            }
          : {
              status: 'fail',
              label: 'Pico-Launcher M3 files missing',
              detail: 'Return to the previous step to write Pico-Launcher.',
            },
      );
    } else if (phase === 'm3_akmenu_next') {
      checks.push(
        report.has_akmenu
          ? {
              status: 'pass',
              label: 'AKMenu-Next (/boot.nds & /_nds/akmenunext) present',
              detail: 'Classic Wood/AKAIO interface and themes are staged.',
            }
          : {
              status: 'fail',
              label: 'AKMenu-Next files missing',
              detail: 'Return to the previous step to extract AKMenu-Next.',
            },
      );
      checks.push(
        report.dspico_has_loader
          ? {
              status: 'pass',
              label: 'M3DS Pico-Loader runtime (/_pico) present',
              detail: 'Put your .nds ROMs in /roms/nds and boot your M3DS Real.',
            }
          : {
              status: 'fail',
              label: 'M3DS Pico-Loader files missing',
              detail: 'Return to the previous step to stage /_pico loader binaries.',
            },
      );
    } else if (phase === 'dspico_sd_setup') {
      checks.push(
        report.dspico_has_picoboot && report.dspico_has_loader
          ? {
              status: 'pass',
              label: 'DSpico _picoboot.nds and /_pico loader verified',
              detail: 'Insert this FAT32 microSD into your DSpico cartridge and place .nds ROMs in /roms/nds.',
            }
          : {
              status: 'fail',
              label: 'DSpico microSD files incomplete',
              detail: 'Return to the previous step to stage Pico-Launcher & Pico-Loader.',
            },
      );
    } else if (phase === 'dspico_akmenu_next') {
      checks.push(
        report.has_akmenu && report.dspico_has_picoboot && report.dspico_has_loader
          ? {
              status: 'pass',
              label: 'DSpico AKMenu-Next (_picoboot.nds) + /_pico loader verified',
              detail: 'Insert this FAT32 microSD into your DSpico cartridge and place .nds ROMs in /roms/nds.',
            }
          : {
              status: 'fail',
              label: 'DSpico AKMenu-Next files incomplete',
              detail: 'Return to the previous step to stage AKMenu-Next & Pico-Loader.',
            },
      );
    } else if (phase === 'dspico_uf2_flash' || phase === 'dspico_uf2_devkit' || phase === 'dspico_uf2_custom') {
      checks.push(
        execReport && execReport.plan_id === builtPlan?.plan_id
          ? {
              status: 'pass',
              label: 'UF2 firmware written to RPI-RP2',
              detail: 'If RPI-RP2 disappeared / auto-ejected, flashing succeeded. Unplug USB and insert your microSD card.',
            }
          : {
              status: 'pending',
              label: 'Ready to write UF2 in the previous step',
              detail: 'Confirm and click Write & Verify Files to flash RPI-RP2.',
            },
      );
    } else if (phase?.startsWith('flashcart_')) {
      checks.push(
        report.detected_kernels.length > 0
          ? {
              status: 'pass',
              label: `Flashcart kernel staged (${report.detected_kernels.join(', ')})`,
              detail: 'Safely eject the FAT32 microSD and test in your flashcart.',
            }
          : {
              status: 'pending',
              label: 'Re-insert card to verify staged kernel files',
              detail: 'Once written in the previous step, click Validate.',
            },
      );
    }
    return checks;
  });

  function workflowIdForPhase(phase?: MigrationPhaseId): string {
    switch (phase) {
      case 'phase1_install_b9s':
        return 'phase1_install_b9s';
      case 'phase2_move_emu_nand':
        return 'phase2_move_emunand';
      case 'phase3_finalize_and_cleanup':
        return 'phase3_finalize_and_cleanup';
      case 'update_luma_only':
        return 'update_luma_only';
      case 'm3_sakura_ysmenu_dual_boot':
        return 'm3_sakura_ysmenu_dual';
      case 'm3_ysmenu_standalone':
        return 'm3_ysmenu_standalone';
      case 'm3_pico_launcher':
        return 'm3_pico_launcher';
      case 'm3_akmenu_next':
        return 'm3_akmenu_next';
      case 'dspico_sd_setup':
        return 'dspico_sd_setup';
      case 'dspico_akmenu_next':
        return 'dspico_akmenu_next';
      case 'dspico_uf2_flash':
        return 'dspico_uf2_flash';
      case 'dspico_uf2_devkit':
        return 'dspico_uf2_devkit';
      case 'dspico_uf2_custom':
        return 'dspico_uf2_custom';
      case 'flashcart_pico_launcher':
        return 'flashcart_pico_launcher';
      case 'flashcart_akmenu_next':
        return 'flashcart_akmenu_next';
      case 'flashcart_wood_r4':
        return 'flashcart_wood_r4';
      case 'flashcart_r4i_menu43':
        return 'flashcart_r4imenu_43';
      case 'flashcart_r4i_menu187':
        return 'flashcart_r4imenu_187';
      case 'flashcart_demon_ysmenu':
        return 'flashcart_demon_ysmenu';
      case 'flashcart_akaio':
        return 'flashcart_akaio';
      case 'flashcart_bl2ck':
        return 'flashcart_bl2ck';
      case 'flashcart_eos':
        return 'flashcart_eos';
      case 'flashcart_m3_sakura_pico':
        return 'flashcart_m3_sakura_pico';
      case 'flashcart_cyclo_or_edge':
        return 'flashcart_cyclo_edge';
      case 'flashcart_stargate':
        return 'flashcart_stargate';
      default:
        return 'phase1_install_b9s';
    }
  }

  function workflowStepsForPhase(phase?: MigrationPhaseId): string[] {
    if (builtPlan && builtPlan.phase === phase && builtPlan.console_steps.length > 0) {
      return builtPlan.console_steps;
    }
    const wfId = workflowIdForPhase(phase);
    for (const bundle of packBundles) {
      const wf = bundle.workflows.find((w) => w.id === wfId);
      if (wf) return wf.console_steps;
    }
    return [];
  }

  function workflowGuideUrl(phase?: MigrationPhaseId): string {
    if (builtPlan && builtPlan.phase === phase) return builtPlan.guide_url;
    const wfId = workflowIdForPhase(phase);
    for (const bundle of packBundles) {
      const wf = bundle.workflows.find((w) => w.id === wfId);
      if (wf) return wf.guide_url;
    }
    return 'https://3ds.hacks.guide/';
  }

  function summarizeOps(ops: PlanOp[]): { creates: number; writes: number; deletes: number } {
    let creates = 0;
    let writes = 0;
    let deletes = 0;
    for (const op of ops) {
      if (op.op === 'mkdir') creates += 1;
      else if (op.op === 'delete_rel_path') deletes += 1;
      else writes += 1;
    }
    return { creates, writes, deletes };
  }

  function opSummaryLine(op: PlanOp): string {
    switch (op.op) {
      case 'mkdir':
        return `Create folder /${op.rel_path}`;
      case 'stage_artifact':
        return `Write /${op.dest_rel} (${formatBytes(op.size_bytes)})`;
      case 'extract_archive_entry':
        return `Extract ${op.archive_path} -> /${op.dest_rel}`;
      case 'extract_archive_dir':
        return `Extract ${op.archive_prefix}/ -> /${op.dest_rel}`;
      case 'extract_archive_root':
        return `Extract ${op.description} -> / (card root)`;
      case 'copy_rel_path':
        return `Preserve /${op.from_rel} -> /${op.to_rel}`;
      case 'delete_rel_path':
        return `Quarantine /${op.rel_path} (rollback backup first)`;
    }
  }

  const canContinue = $derived.by(() => {
    if (step.kind === 'backup') return hasBackup;
    if (step.kind === 'console_check') {
      return (
        consoleCheck.boot_without_sd === 'boots_to_home_menu' &&
        expectedSoundhaxName() !== null
      );
    }
    if (step.kind === 'stage_phase') {
      return Boolean(execReport && execReport.plan_id === builtPlan?.plan_id &&
        !execReport.records.some(record => record.status === 'failed'));
    }
    return true;
  });

  const continueHint = $derived.by(() => {
    if (canContinue || isLastStep) return null;
    if (step.kind === 'backup') return 'Complete or confirm backup to continue';
    if (step.kind === 'console_check') return 'Confirm boot check, region & model above';
    if (step.kind === 'stage_phase') return 'Write & verify files above to continue';
    return null;
  });

  function badgeTone(status: ValidationCheck['status']): 'accent' | 'warn' | 'danger' | 'neutral' {
    if (status === 'pass') return 'accent';
    if (status === 'warn') return 'warn';
    if (status === 'fail') return 'danger';
    return 'neutral';
  }

  function badgeText(status: ValidationCheck['status']): string {
    if (status === 'pass') return 'Pass';
    if (status === 'warn') return 'Warning';
    if (status === 'fail') return 'Blocked';
    return 'Pending';
  }

  function validationIcon(status: ValidationCheck['status']): IconName {
    if (status === 'pass') return 'check-circle';
    if (status === 'warn' || status === 'fail') return 'warning';
    return 'clock';
  }
</script>

<div class="flow-wrap view-enter">
  <!-- Compact Horizontal Stepper Header -->
  <header class="flow-header card">
    <div class="stepper-meta">
      <div class="stepper-pills" role="group" aria-label="Plan steps">
        {#each plan.steps as st, idx}
          <button
            type="button"
            class={`stepper-pill ${idx === stepIndex ? 'active' : idx < stepIndex ? 'done' : ''}`}
            aria-current={idx === stepIndex ? 'step' : undefined}
            disabled={busy || ejected || idx >= stepIndex}
            onclick={() => onSelectStep(idx)}
          >
            <span class="stepper-dot">
              {#if idx < stepIndex}
                <Icon name="check" size={11} />
              {:else}
                {idx + 1}
              {/if}
            </span>
            <span class="stepper-label">{st.shortLabel}</span>
          </button>
        {/each}
      </div>
      <span class="mono muted tnum" style="font-size: 12px; white-space: nowrap;">
        Step {stepIndex + 1} / {plan.steps.length}
      </span>
    </div>
    <progress class="step-progress" max={plan.steps.length} value={stepIndex + 1}></progress>
  </header>

  <section class="card step-card" aria-busy={busy}>
    <!-- Illustrated Step Hero -->
    <div class="step-hero">
      <div class="step-hero-copy">
        <div class="step-kind-chip">
          <Icon name={stepHero.icon} size={13} />
          <span>{stepHero.label}</span>
        </div>
        <h2>{step.title}</h2>
        <p class="muted step-subtitle">{step.subtitle}</p>
      </div>
      <div class="step-hero-art">
        <img src={stepHero.image} alt={stepHero.label} />
      </div>
    </div>

    {#if step.kind === 'backup'}
      {#if backupReport?.completed && !backupBusy}
        <div class="backup-done-card">
          <div class="backup-done-top">
            <div class="backup-done-title">
              <span class="done-icon"><Icon name="check" size={15} /></span>
              <strong>Backup Complete</strong>
            </div>
            <Badge tone="accent">
              {backupReport.backup_mode === 'essential' ? 'Essential Backup' : 'Full Backup'}
            </Badge>
          </div>
          <p class="backup-done-msg tnum">
            Copied: <strong>{backupReport.files_copied.toLocaleString()}</strong> ·
            SHA-256 Verified: <strong>{backupReport.files_verified.toLocaleString()}</strong> ·
            Unchanged Skipped: <strong>{backupReport.files_skipped.toLocaleString()}</strong>
            ({backupReport.files_total.toLocaleString()} files, {formatBytes(backupReport.bytes_total)} total).
          </p>
          <div class="mono muted backup-done-path">
            Saved to: {backupReport.backup_dir}
          </div>
          {#if backupReport.backup_mode === 'essential' && report.has_emunand_split}
            <div class="muted" style="font-size: 12px; margin-top: 6px;">
              Note: Essential backup skips .app game binaries. Run a Full backup before formatting the SD card in GodMode9 during Phase 2.
            </div>
          {/if}
        </div>

        <details class="disclosure">
          <summary>Run another backup or change backup scope</summary>
          <div style="display: flex; flex-direction: column; gap: 12px; margin-top: 10px;">
            <fieldset class="radio-group" disabled={backupBusy}>
              <legend class="sr-label">Backup scope</legend>
              <label class="radio-row">
                <input
                  type="radio"
                  name="backup-mode"
                  checked={backupMode === 'full'}
                  onchange={() => onChangeBackupMode('full')}
                />
                <div>
                  <strong>Full SD Backup (Recommended)</strong>
                  <div class="muted" style="font-size: 12px;">
                    Copies everything including installed game binaries (.app). Required if you plan to reformat the SD card in Phase 2.
                  </div>
                </div>
              </label>
              <label class="radio-row">
                <input
                  type="radio"
                  name="backup-mode"
                  checked={backupMode === 'essential'}
                  onchange={() => onChangeBackupMode('essential')}
                />
                <div>
                  <strong>Quick Essential Backup (Seconds)</strong>
                  <div class="muted" style="font-size: 12px;">
                    Copies all saves (.sav), extdata, databases, CFW files, and homebrew — skips giant game .app binaries.
                  </div>
                </div>
              </label>
            </fieldset>

            <div class="row-gap">
              <Button variant="secondary" size="sm" loading={backupBusy} onclick={onStartBackup}>
                {#if !backupBusy}
                  <Icon name="download" size={14} />
                {/if}
                Run New Backup…
              </Button>
              <Button variant="secondary" size="sm" loading={backupBusy} onclick={() => onResumeBackup()}>
                {#if !backupBusy}
                  <Icon name="refresh" size={14} />
                {/if}
                Verify / Update Existing Backup…
              </Button>
            </div>
          </div>
        </details>
      {:else}
        <fieldset class="radio-group" disabled={backupBusy}>
          <legend class="sr-label">Backup scope</legend>
          <label class="radio-row">
            <input
              type="radio"
              name="backup-mode"
              checked={backupMode === 'full'}
              onchange={() => onChangeBackupMode('full')}
            />
            <div>
              <strong>Full SD Backup (Recommended)</strong>
              <div class="muted" style="font-size: 12px;">
                Copies everything including installed game binaries (.app). Required if you plan to reformat the SD card in Phase 2.
              </div>
            </div>
          </label>
          <label class="radio-row">
            <input
              type="radio"
              name="backup-mode"
              checked={backupMode === 'essential'}
              onchange={() => onChangeBackupMode('essential')}
            />
            <div>
              <strong>Quick Essential Backup (Seconds)</strong>
              <div class="muted" style="font-size: 12px;">
                Copies all saves (.sav), extdata, databases, CFW files, and homebrew — skips giant game .app binaries.
              </div>
            </div>
          </label>
        </fieldset>

        <div class="row-gap">
          <Button variant="primary" size="md" loading={backupBusy} onclick={onStartBackup}>
            {#if !backupBusy}
              <Icon name="download" size={15} />
            {/if}
            {backupBusy ? 'Backing up…' : 'Back Up SD Card to Folder…'}
          </Button>
          <Button variant="secondary" size="md" loading={backupBusy} onclick={() => onResumeBackup()}>
            {#if !backupBusy}
              <Icon name="refresh" size={15} />
            {/if}
            Resume / Update Existing Backup…
          </Button>
        </div>

        {#if !backupBusy}
          {#if plan.id !== 'backup-only'}
          <label class="inline-check">
            <input
              type="checkbox"
              checked={manualBackupConfirmed}
              onchange={(e) => onToggleManualBackup((e.currentTarget as HTMLInputElement).checked)}
            />
            <span>I already backed up this SD card outside the card</span>
          </label>
          {/if}
        {/if}

        {#if backupBusy}
          {#if progress && progress.kind === 'backup'}
            {@const totalPct =
              progress.bytes_total > 0
                ? Math.min(100, Math.round((progress.bytes_done / progress.bytes_total) * 100))
                : 0}
            <div class="progress-panel">
              <div class="progress-block">
                <div class="progress-meta">
                  <span style="display: inline-flex; align-items: center; gap: 7px;">
                    <Spinner size={14} />
                    <span class="live-dot" aria-hidden="true"></span>
                    <strong class="tnum">Total Progress ({totalPct}%)</strong>
                  </span>
                  <span class="mono muted tnum">
                    {formatBytes(progress.bytes_done)} / {formatBytes(progress.bytes_total)} · {progress.current} / {progress.total} files
                    {#if progress.speed_bytes_per_sec > 0}
                      · {formatBytes(progress.speed_bytes_per_sec)}/s · ~{formatDuration(progress.eta_seconds)} left
                    {/if}
                  </span>
                </div>
                <progress
                  class="progress-active"
                  max={Math.max(progress.bytes_total, 1)}
                  value={progress.bytes_done}
                ></progress>
              </div>

              <div class="progress-block">
                <div class="progress-meta">
                  <span>Current file</span>
                  <span class="mono muted tnum">
                    {formatBytes(progress.file_bytes_done)} / {formatBytes(progress.file_bytes_total)}
                  </span>
                </div>
                <progress
                  class="progress-active"
                  max={Math.max(progress.file_bytes_total, 1)}
                  value={progress.file_bytes_done}
                ></progress>
                <div class="mono muted file-label">{progress.label}</div>
              </div>
            </div>
          {:else}
            <div class="activity-banner">
              <Spinner size={15} />
              <span>Preparing backup and checking available disk space…</span>
            </div>
          {/if}
        {/if}

        {#if backupError}
          <div role="alert" class="notice danger notice-row">
            <span class="notice-icon"><Icon name="warning" size={15} /></span>
            <span>{backupError}</span>
          </div>
        {/if}

        {#if backupReport && !backupReport.completed}
          <div class="notice warn" style="display: flex; flex-direction: column; gap: 8px;">
            <div>
              <strong>Backup paused ({backupReport.files_skipped + backupReport.files_copied} / {backupReport.files_total} files · {formatBytes(backupReport.bytes_copied)} saved):</strong>
              {backupReport.paused_reason ?? 'Interrupted before finishing.'}
            </div>
            <div class="row-gap">
              <Button
                variant="primary"
                size="xs"
                loading={backupBusy}
                onclick={() => onResumeBackup(backupReport?.backup_dir)}
              >
                {#if !backupBusy}
                  <Icon name="refresh" size={13} />
                {/if}
                Resume This Backup
              </Button>
              <span class="mono" style="font-size: 11.5px;">{backupReport.backup_dir}</span>
            </div>
          </div>
        {/if}

        <div class="validation-box">
          <div class="val-head">Validation</div>
          {#if backupReport && !backupReport.completed}
            <div class="val-row">
              <span class="val-icon warn"><Icon name="warning" size={15} /></span>
              <Badge tone="warn">Paused</Badge>
              <span>
                Partial backup saved ({backupReport.files_skipped + backupReport.files_copied} / {backupReport.files_total} files).
                Free up space or resume to finish before continuing.
              </span>
            </div>
          {:else if manualBackupConfirmed}
            <div class="val-row">
              <span class="val-icon pass"><Icon name="check-circle" size={15} /></span>
              <Badge tone="accent">Pass</Badge>
              <span>Manual external backup confirmed.</span>
            </div>
          {:else}
            <div class="val-row">
              <span class="val-icon pending"><Icon name="clock" size={15} /></span>
              <Badge>Pending</Badge>
              <span class="muted">{plan.id === 'backup-only' ? 'Choose a folder or resume a backup.' : 'Complete, resume, or confirm a backup to unlock the next step.'}</span>
            </div>
          {/if}
        </div>
      {/if}

    {:else if step.kind === 'console_check'}
      <ol class="quick-instructions">
        <li>Power off your 3DS completely.</li>
        <li>Take out the SD card (leave it plugged into your Mac).</li>
        <li>Press Power on the 3DS and watch what happens.</li>
      </ol>

      <fieldset class="radio-group">
        <legend class="sr-label">What happened when booting without the SD card?</legend>
        <label class="radio-row">
          <input
            type="radio"
            name="boot-without-sd"
            checked={consoleCheck.boot_without_sd === 'boots_to_home_menu'}
            onchange={() => onUpdateCheck({ ...consoleCheck, boot_without_sd: 'boots_to_home_menu' })}
          />
          <span>Boots normally into the Home Menu (MenuHax setup)</span>
        </label>
        <label class="radio-row">
          <input
            type="radio"
            name="boot-without-sd"
            checked={consoleCheck.boot_without_sd === 'blue_led_flashes_off'}
            onchange={() => onUpdateCheck({ ...consoleCheck, boot_without_sd: 'blue_led_flashes_off' })}
          />
          <span>Blue power LED flashes once and shuts off (A9LH setup)</span>
        </label>
      </fieldset>

      <div class="form-row">
        <div class="field">
          <label for="fw-input">System Settings version</label>
          <input
            id="fw-input"
            type="text"
            value={consoleCheck.firmware_version ?? ''}
            placeholder="e.g. 9.2.0-20E"
            oninput={(e) =>
              onUpdateCheck({
                ...consoleCheck,
                firmware_version: (e.currentTarget as HTMLInputElement).value.trim() || null,
              })}
          />
        </div>
        <div class="field">
          <label for="region-select">Region</label>
          <select
            id="region-select"
            value={effectiveRegion()}
            onchange={(e) =>
              onUpdateCheck({
                ...consoleCheck,
                region_override: (e.currentTarget as HTMLSelectElement).value as Region,
              })}
          >
            <option value="unknown">Unknown</option>
            <option value="eur">EUR (Europe)</option>
            <option value="usa">USA (Americas)</option>
            <option value="jpn">JPN (Japan)</option>
            <option value="kor">KOR (Korea)</option>
          </select>
        </div>
        <div class="field">
          <label for="model-select">Model</label>
          <select
            id="model-select"
            value={effectiveModel()}
            onchange={(e) =>
              onUpdateCheck({
                ...consoleCheck,
                model_override: (e.currentTarget as HTMLSelectElement).value as ConsoleModel,
              })}
          >
            <option value="unknown">Unknown</option>
            <option value="new3ds">New 3DS / 2DS XL</option>
            <option value="old3ds">Old 3DS / 2DS</option>
          </select>
        </div>
      </div>

      {#if report.id0_folders.length >= 2}
        <div class="field">
          <label for="sysnand-select">SysNAND ID0 (for clearing MenuHax extdata only)</label>
          <select
            id="sysnand-select"
            value={consoleCheck.sysnand_id0_override ?? ''}
            onchange={(e) =>
              onUpdateCheck({
                ...consoleCheck,
                sysnand_id0_override: (e.currentTarget as HTMLSelectElement).value || null,
              })}
          >
            <option value="">Auto-detect (smallest / extdata-bearing)</option>
            {#each report.id0_folders as entry}
              <option value={entry.id0}>{entry.id0} ({formatBytes(entry.size_bytes)})</option>
            {/each}
          </select>
        </div>
      {/if}

      <div class="validation-box">
        <div class="val-head">Validation</div>
        {#each consoleCheckValidations as check}
          <div class="val-row">
            <span class={`val-icon ${check.status}`}><Icon name={validationIcon(check.status)} size={15} /></span>
            <Badge tone={badgeTone(check.status)}>{badgeText(check.status)}</Badge>
            <div>
              <strong>{check.label}</strong>
              <div class="muted" style="font-size: 12px;">{check.detail}</div>
            </div>
          </div>
        {/each}
      </div>

    {:else if step.kind === 'stage_phase' && step.phase}
      {@const activePhase = step.phase}
      {@const isCustomUf2 = activePhase === 'dspico_uf2_custom'}
      {@const phase1Done = artifactList.length > 0}
      {@const phase2Done = Boolean(builtPlan && builtPlan.phase === activePhase)}
      {@const phase3Done = Boolean(execReport && execReport.plan_id === builtPlan?.plan_id)}

      <!-- Phase 1: Official Packages / Local UF2 -->
      {#if phase1Done && !fetchingUpstream}
        <div class="phase-row done">
          <div class="phase-summary">
            <span class="phase-badge done"><Icon name="check" size={12} /></span>
            <div class="phase-summary-text">
              <strong>
                {artifactList.length} {isCustomUf2 ? 'UF2 firmware' : 'official package'}{artifactList.length === 1 ? '' : 's'} ready
              </strong>
              <span class="muted">
                {artifactList.map((a) => `${a.filename} (${a.version_tag})`).join(' · ')}
              </span>
            </div>
          </div>
          <Button
            variant="ghost"
            size="xs"
            loading={fetchingUpstream}
            onclick={isCustomUf2 ? onStageLocalUf2 : onFetchUpstream}
          >
            <Icon name={isCustomUf2 ? 'folder' : 'refresh'} size={13} />
            {isCustomUf2 ? 'Change .uf2' : 'Refresh'}
          </Button>
        </div>
      {:else}
        <div class="phase-card active">
          <div class="substep-head">
            <div class="phase-title-wrap">
              <span class="phase-badge active">1</span>
              <strong>{isCustomUf2 ? 'Select Local .uf2 File' : 'Fetch Official Upstream Packages'}</strong>
            </div>
            {#if isCustomUf2}
              <Button
                variant="primary"
                size="sm"
                loading={fetchingUpstream}
                onclick={onStageLocalUf2}
              >
                {#if !fetchingUpstream}
                  <Icon name="folder" size={14} />
                {/if}
                Choose Local .uf2 File…
              </Button>
            {:else}
              <Button
                variant="primary"
                size="sm"
                loading={fetchingUpstream}
                onclick={onFetchUpstream}
              >
                {#if !fetchingUpstream}
                  <Icon name="download" size={14} />
                {/if}
                {fetchingUpstream ? 'Fetching…' : 'Fetch Official Packages'}
              </Button>
            {/if}
          </div>
          {#if fetchingUpstream}
            <div class="activity-banner" style="margin-top: 10px;">
              <Spinner size={14} />
              <span>{isCustomUf2 ? 'Validating local UF2 magic header and checksum…' : 'Downloading official upstream packages and verifying SHA-256 checksums…'}</span>
            </div>
          {:else}
            <div class="muted" style="font-size: 12.5px; margin-top: 6px;">
              {isCustomUf2
                ? 'Select a .uf2 file from your Mac (for example a self-built WRFUxxed .uf2). Verified before flashing.'
                : 'Downloads only the exact official packages needed for this option on click.'}
            </div>
          {/if}
          {#if fetchError}
            <div role="alert" class="notice danger notice-row" style="margin-top: 8px;">
              <span class="notice-icon"><Icon name="warning" size={15} /></span>
              <span>{fetchError}</span>
            </div>
          {/if}
        </div>
      {/if}

      {#each upstreamWarnings as warn}
        <div class="notice warn notice-row">
          <span class="notice-icon"><Icon name="warning" size={15} /></span>
          <span>{warn}</span>
        </div>
      {/each}

      <!-- Phase 2: Reviewed File Plan -->
      {#if !phase1Done}
        <div class="phase-row locked">
          <div class="phase-summary">
            <span class="phase-badge">2</span>
            <span class="muted">Reviewed File Plan — complete Step 1 above first</span>
          </div>
        </div>
      {:else}
        <div class={`phase-card ${phase2Done ? 'ready' : 'active'}`}>
          <div class="substep-head">
            <div class="phase-title-wrap">
              <span class={`phase-badge ${phase2Done ? 'done' : 'active'}`}>
                {#if phase2Done}
                  <Icon name="check" size={12} />
                {:else}
                  2
                {/if}
              </span>
              <strong>Reviewed File Plan</strong>
            </div>
            <Button
              variant="secondary"
              size="xs"
              loading={planning}
              onclick={() => onBuildPlan(activePhase, migrateReplaceOldKernel)}
            >
              {#if !planning}
                <Icon name="wrench" size={13} />
              {/if}
              {planning ? 'Building…' : 'Rebuild Plan'}
            </Button>
          </div>

          {#if !activePhase.startsWith('phase') && activePhase !== 'update_luma_only' && !activePhase.startsWith('dspico_uf2') && report.detected_kernel_paths.length > 0}
            <label class="inline-check" style="margin-top: 10px;">
              <input
                type="checkbox"
                checked={migrateReplaceOldKernel}
                onchange={(e) => {
                  migrateReplaceOldKernel = (e.currentTarget as HTMLInputElement).checked;
                  onBuildPlan(activePhase, migrateReplaceOldKernel);
                }}
              />
              <span>
                Cleanly migrate / replace existing kernel files ({report.detected_kernels.join(', ')}) — quarantined for rollback; ROMs, saves, BIOS &amp; cheats stay safe
              </span>
            </label>
          {/if}

          {#if planning}
            <div class="activity-banner" style="margin-top: 10px;">
              <Spinner size={14} />
              <span>Building verified file plan…</span>
            </div>
          {:else if planError}
            <div class="notice warn notice-row" style="margin-top: 10px;">
              <span class="notice-icon"><Icon name="warning" size={15} /></span>
              <span>{planError}</span>
            </div>
          {:else if builtPlan && builtPlan.phase === activePhase}
            {@const counts = summarizeOps(builtPlan.operations)}
            <div class="tnum" style="margin-top: 8px; font-size: 13px;">
              {counts.creates} folder{counts.creates === 1 ? '' : 's'}, {counts.writes} verified file write{counts.writes === 1 ? '' : 's'}, {counts.deletes} safe deletion{counts.deletes === 1 ? '' : 's'}.
            </div>
            <details class="disclosure details-inline">
              <summary>Show exact file operations ({builtPlan.operations.length})</summary>
              <ul>
                {#each builtPlan.operations as op}
                  <li class="mono">{opSummaryLine(op)}</li>
                {/each}
              </ul>
            </details>
          {/if}
        </div>
      {/if}

      <!-- Phase 3: Confirm & Write -->
      {#if !phase2Done || !builtPlan}
        <div class="phase-row locked">
          <div class="phase-summary">
            <span class="phase-badge">3</span>
            <span class="muted">Confirm &amp; Write Files — waiting for reviewed plan</span>
          </div>
        </div>
      {:else if phase3Done && execReport && !executing}
        {@const verifiedCount = execReport.records.filter((r) => r.status === 'verified').length}
        {@const deletedCount = execReport.records.filter((r) => r.status === 'deleted').length}
        {@const skippedCount = execReport.records.filter((r) => r.status === 'skipped').length}
        {@const failedCount = execReport.records.filter((r) => r.status === 'failed').length}
        {#if failedCount}
          <section class="notice danger" role="alert">
            <h3><Icon name="warning" size={18} /> Setup incomplete</h3>
            <p>{failedCount} of {execReport.records.length} operations failed. Check the files below and review the new plan before retrying.</p>
            <ul>
              {#each execReport.records.filter(r => r.status === 'failed') as record}
                <li><strong>{record.dest_rel || record.label}</strong> {record.detail}</li>
              {/each}
            </ul>
            <p class="mono backup-done-path">Journal: {execReport.journal_path}</p>
            <Button disabled={busy || ejected} loading={planning}
              onclick={() => onBuildPlan(activePhase, migrateReplaceOldKernel)}>Rebuild plan</Button>
          </section>
        {:else}
          <div class="backup-done-card">
            <div class="backup-done-top">
              <div class="backup-done-title">
                <span class="done-icon"><Icon name="check" size={15} /></span>
                <strong class="tnum">{verifiedCount} verified · {deletedCount} quarantined · {skippedCount} skipped</strong>
              </div>
              <Badge tone="accent">SHA-256 verified</Badge>
            </div>
            <p class="backup-done-msg">Lens checked the files it wrote. Select <strong>Continue</strong> for hardware instructions.</p>
            <div class="mono muted backup-done-path">Journal: {execReport.journal_path}</div>
          </div>
        {/if}
      {:else}
        <div class="phase-card active">
          <div class="substep-head">
            <div class="phase-title-wrap">
              <span class="phase-badge active">3</span>
              <strong>Confirm &amp; Write Files</strong>
            </div>
            <Button
              variant="primary"
              size="sm"
              loading={executing}
              disabled={busy || ejected || !confirmWrites || (builtPlan.has_deletions && !confirmDeletes)}
              onclick={() => onExecutePlan(confirmWrites, confirmDeletes)}
            >
              {#if !executing}
                <Icon name="shield-check" size={14} />
              {/if}
              {executing ? 'Writing & verifying…' : `Write to ${targetName} and verify`}
            </Button>
          </div>

          <div class="confirm-checks">
            <label class="inline-check">
              <input type="checkbox" bind:checked={confirmWrites} />
              <span>Write these files to the card and verify each with SHA-256 read-back.</span>
            </label>
            {#if builtPlan.has_deletions}
              <label class="inline-check danger-text">
                <input type="checkbox" bind:checked={confirmDeletes} />
                <span>Confirm safe quarantine (each item is backed up in the rollback journal first).</span>
              </label>
            {/if}
          </div>

          {#if executing}
            {#if progress && progress.kind === 'execute'}
              <div class="progress-wrap">
                <div style="display: flex; align-items: center; gap: 7px;">
                  <Spinner size={13} />
                  <span class="live-dot" aria-hidden="true"></span>
                  <span class="muted tnum">{progress.current} / {progress.total} · {progress.label}</span>
                </div>
                <progress class="progress-active" max={Math.max(progress.total, 1)} value={progress.current}></progress>
              </div>
            {:else}
              <div class="activity-banner" style="margin-top: 10px;">
                <Spinner size={14} />
                <span>Staging and verifying files…</span>
              </div>
            {/if}
          {/if}

          {#if execError}
            <div role="alert" class="notice danger notice-row" style="margin-top: 10px;">
              <span class="notice-icon"><Icon name="warning" size={15} /></span>
              <span>{execError}</span>
            </div>
          {/if}
        </div>
      {/if}

    {:else if step.kind === 'console_action'}
      {@const cSteps = workflowStepsForPhase(step.phase)}
      <div class="substep-head">
        <strong>{consoleActionHeading}</strong>
        <Button variant="secondary" size="sm" disabled={busy || ejected} loading={ejecting} onclick={onEject}>
          {#if !ejecting}
            <Icon name="eject" size={14} />
          {/if}
          {ejecting ? 'Ejecting…' : consoleEjectLabel}
        </Button>
      </div>

      {#if ejectMessage}
        <div class="notice info notice-row">
          <span class="notice-icon"><Icon name="info" size={15} /></span>
          <span>{ejectMessage}</span>
        </div>
      {/if}

      <ol class="console-checklist">
        {#each cSteps as item, idx}
          <li>
            <label class={`step-check ${checkedConsoleSteps[idx] ? 'checked' : ''}`}>
              <input
                type="checkbox"
                checked={Boolean(checkedConsoleSteps[idx])}
                onchange={(e) => {
                  checkedConsoleSteps = {
                    ...checkedConsoleSteps,
                    [idx]: (e.currentTarget as HTMLInputElement).checked,
                  };
                }}
              />
              <span class="step-check-num tnum">{idx + 1}.</span>
              <span>{item}</span>
            </label>
          </li>
        {/each}
      </ol>

      <div class="guide-link-row muted">
        <Icon name="external-link" size={12} />
        <span>Guide reference:</span>
        <span class="mono">{workflowGuideUrl(step.phase)}</span>
      </div>

      <div class="validation-box">
        <div class="val-head-row">
          <div class="val-head" style="margin: 0;">After Swapping Back · Hardware Validation</div>
          <Button variant="primary" size="xs" loading={scanning} onclick={onRescan}>
            {#if !scanning}
              <Icon name="refresh" size={13} />
            {/if}
            {scanning ? 'Validating…' : 'Re-insert & Validate SD Card'}
          </Button>
        </div>

        {#each consoleActionValidations as check}
          <div class="val-row">
            <span class={`val-icon ${check.status}`}><Icon name={validationIcon(check.status)} size={15} /></span>
            <Badge tone={badgeTone(check.status)}>{badgeText(check.status)}</Badge>
            <div>
              <strong>{check.label}</strong>
              <div class="muted" style="font-size: 12px;">{check.detail}</div>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <footer class="flow-footer">
    <div>
      {#if stepIndex > 0}
        <Button variant="secondary" size="md" disabled={busy || ejected} onclick={() => onSelectStep(stepIndex - 1)}>
          <Icon name="arrow-left" size={15} />
          Previous Step
        </Button>
      {/if}
    </div>
    <div class="row-gap">
      {#if continueHint}
        <span class="muted footer-hint">{continueHint}</span>
      {/if}
      {#if isLastStep}
        <Button variant="primary" size="md" disabled={busy || !canContinue} onclick={onBackToPlans}>
          <Icon name="check" size={15} />
          Finish and return
        </Button>
      {:else}
        <Button
          variant="primary"
          size="md"
          disabled={busy || ejected || !canContinue}
          onclick={() => onSelectStep(stepIndex + 1)}
        >
          Continue
          <Icon name="arrow-right" size={15} />
        </Button>
      {/if}
    </div>
  </footer>
</div>

<style>
  .flow-wrap .flow-header, .flow-wrap .step-card, .step-card .step-hero {
    background:transparent;
    border:none;
    padding:0;
    box-shadow:none;
  }
  .flow-wrap .step-card {gap:20px}
  .step-card .step-hero {padding-block:16px}
  .step-hero .step-hero-copy h2 {font-size:clamp(23px,2.7vw,32px);line-height:1.2;letter-spacing:-.03em}
  .step-hero .step-subtitle {font-size:15px;margin-top:6px}
  .step-card .step-kind-chip {background:none;border:none;padding:0}
  .stepper-pill:disabled { cursor: default; }
  .flow-wrap {
    max-width: 960px;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .flow-header {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 16px;
  }

  .stepper-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .stepper-pills {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .stepper-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 3px 10px 3px 4px;
    font: inherit;
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
    transition: border-color 120ms ease, background-color 120ms ease, color 120ms ease;
  }

  .stepper-pill:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .stepper-pill.active {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
    color: var(--accent-soft-text);
    font-weight: 650;
  }

  .stepper-pill.done {
    color: var(--text);
  }

  .stepper-dot {
    width: 19px;
    height: 19px;
    border-radius: 999px;
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    flex-shrink: 0;
  }

  .stepper-pill.active .stepper-dot,
  .stepper-pill.done .stepper-dot {
    background: var(--accent-solid);
    color: var(--accent-on-solid);
    border-color: var(--accent-solid);
  }

  .step-progress {
    height: 5px;
  }

  .step-card {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  /* Illustrated Step Hero */
  .step-hero {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 200px;
    gap: 16px;
    align-items: center;
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  @container (max-width: 640px) {
    .step-hero {
      grid-template-columns: 1fr;
    }
  }

  .step-hero-copy {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .step-kind-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    align-self: flex-start;
    font-size: 11px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--accent-soft-text);
    background: var(--accent-soft-bg);
    border: 1px solid var(--accent-soft-border);
    padding: 2px 8px;
    border-radius: 999px;
    margin-bottom: 2px;
  }

  .step-hero-copy h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .step-subtitle {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
  }

  .step-hero-art {
    border-radius: 9px;
    overflow: hidden;
    border: 1px solid var(--border);
    background: var(--bg-surface);
    aspect-ratio: 320 / 140;
  }

  .step-hero-art img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  /* Progressive 3-Phase Cards on stage_phase */
  .phase-card {
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .phase-card.active {
    background: var(--bg-surface);
    border-color: var(--accent-soft-border);
    box-shadow: 0 2px 10px var(--shadow);
  }

  .phase-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
  }

  .phase-row.done {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
  }

  .phase-row.locked {
    opacity: 0.72;
  }

  .phase-summary {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    font-size: 13px;
  }

  .phase-summary-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .phase-title-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .phase-badge {
    width: 22px;
    height: 22px;
    border-radius: 999px;
    display: grid;
    place-items: center;
    font-size: 11.5px;
    font-weight: 700;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .phase-badge.active,
  .phase-badge.done {
    background: var(--accent-solid);
    border-color: var(--accent-solid);
    color: var(--accent-on-solid);
  }

  .substep-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .details-inline {
    margin-top: 8px;
    font-size: 12px;
  }

  .details-inline ul {
    margin: 6px 0 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .confirm-checks {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .inline-check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    cursor: pointer;
  }

  .danger-text {
    color: var(--danger-text);
    font-weight: 550;
  }

  .quick-instructions {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 13.5px;
  }

  .radio-group {
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 10px 12px;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sr-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    padding: 0 4px;
  }

  .radio-row {
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    font-size: 13px;
  }

  .form-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .field label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .console-checklist {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .step-check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 9px 12px;
    border-radius: 9px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    cursor: pointer;
    font-size: 13px;
    transition: background-color 120ms ease, opacity 120ms ease;
  }

  .step-check:hover {
    background: var(--bg-hover);
  }

  .step-check.checked {
    opacity: 0.68;
    text-decoration: line-through;
  }

  .step-check-num {
    font-weight: 650;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .guide-link-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    flex-wrap: wrap;
  }

  .validation-box {
    border-top: 1px solid var(--border-subtle);
    padding-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .val-head-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .val-head {
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
    margin-bottom: 2px;
  }

  .val-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    font-size: 13px;
  }

  .val-icon {
    margin-top: 2px;
    display: inline-flex;
    flex-shrink: 0;
  }

  .val-icon.pass {
    color: var(--accent);
  }

  .val-icon.warn {
    color: var(--warn-text);
  }

  .val-icon.fail {
    color: var(--danger-text);
  }

  .val-icon.pending {
    color: var(--text-muted);
  }

  .progress-wrap {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .progress-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .progress-block {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .progress-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    flex-wrap: wrap;
  }

  .file-label {
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-gap {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .flow-footer {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .footer-hint {
    font-size: 12px;
  }

  .backup-done-card {
    padding: 14px 16px;
    border-radius: 10px;
    background: var(--accent-soft-bg);
    border: 1px solid var(--accent-soft-border);
  }

  .backup-done-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .backup-done-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 15px;
    color: var(--accent-soft-text);
  }

  .done-icon {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    background: var(--accent-solid);
    color: var(--accent-on-solid);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .backup-done-msg {
    margin: 8px 0 4px;
    font-size: 13.5px;
    color: var(--text);
  }

  .backup-done-path {
    font-size: 12px;
    word-break: break-all;
  }
</style>
