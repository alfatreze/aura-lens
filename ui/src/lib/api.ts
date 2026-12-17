import { invoke as nativeInvoke } from '@tauri-apps/api/core';

export async function invoke<T>(command:string, args?:Record<string,unknown>):Promise<T>{
  try {return await nativeInvoke<T>(command,args)}
  catch(e) {
    if(String(e).includes('UNRESOLVED_SD_JOB') && typeof window!=='undefined'){
      window.dispatchEvent(new CustomEvent('lens:pending-job',{detail:args?.cardPath??args?.path}));
    }
    throw e;
  }
}
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import {
  MOCK_PACK,
  MOCK_REPORT,
  MOCK_VOLUMES,
  mockBackup,
  mockBrowseCard,
  mockBuildPlan,
  mockExecute,
  mockFetchUpstream,
  mockInspectSwitcher,
  mockReadConfig,
  mockSaveConfig,
  mockShellCatalog,
} from './mockApi';
import type {
  ActiveSaveOwnerRecord,
  ActiveVolumeJobInfo,
  AppleDoubleSweepReport,
  ArtCompileReport,
  ArtCompileRequest,
  AuraStageReport,
  BackupMode,
  BackupReport,
  BootHotkey,
  CardHealthReport,
  CardInventory,
  CardReport,
  CatalogShellSpec,
  ConfigSaveReport,
  ConsoleCheckInput,
  ConsoleModel,
  DeviceTarget,
  Discovered3ds,
  EffectPackValidation,
  ExecutionReport,
  MigrationPhaseId,
  MigrationPlan,
  PackBundle,
  PendingQuarantineReconcileEntry,
  PicoLoaderInventory,
  PlayCardExportReport,
  ProfileInventoryItem,
  ProfilesInventory,
  ProgressEvent,
  PushReport,
  QuarantinedSaveEntry,
  Region,
  ResolvedArtifact,
  SaveBackupInventory,
  SaveExportReport,
  SaveRestorePreview,
  SaveTransferReport,
  ScreenshotGalleryReport,
  ScreenshotPullReport,
  ShellFamily,
  SwitcherConfig,
  SwitcherStatus,
  SyncBoxArtReport,
  ThreeDsSoftwareStatus,
  TransferPreview,
  UpstreamCheckResult,
  UserProfile,
  VolumeInfo,
} from './types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function getBuiltinPack(): Promise<PackBundle> {
  if (!isTauriRuntime()) return MOCK_PACK;
  return invoke<PackBundle>('get_builtin_pack');
}

export async function getBuiltinPacks(): Promise<PackBundle[]> {
  if (!isTauriRuntime()) return [MOCK_PACK];
  return invoke<PackBundle[]>('get_builtin_packs');
}

export async function listVolumes(): Promise<VolumeInfo[]> {
  if (!isTauriRuntime()) return MOCK_VOLUMES;
  return invoke<VolumeInfo[]>('list_volumes');
}

export async function pickFolder(title: string): Promise<string | null> {
  if (!isTauriRuntime()) return '/Users/demo/Backups';
  const result = await open({ directory: true, multiple: false, title });
  return typeof result === 'string' ? result : null;
}

export async function pickUf2File(): Promise<string | null> {
  if (!isTauriRuntime()) return '/Users/demo/WRFUxxed.uf2';
  const result = await open({
    directory: false,
    multiple: false,
    title: 'Select Local .uf2 Firmware File',
    filters: [{ name: 'RP2040 UF2 Firmware', extensions: ['uf2'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function stageLocalUf2(localPath: string): Promise<ResolvedArtifact> {
  if (!isTauriRuntime()) {
    return {
      id: 'custom_local_uf2',
      version_tag: 'local',
      filename: localPath.split('/').pop() || 'custom.uf2',
      sha256: 'mocksha256',
      size_bytes: 524288,
      download_url: 'local://uf2',
    };
  }
  return invoke<ResolvedArtifact>('stage_local_uf2', { localPath });
}

export async function inspectCard(
  cardPath: string,
  targetOverride?: DeviceTarget | null,
  expectedToken?: string,
): Promise<CardReport> {
  if (!isTauriRuntime()) {
    const volume = MOCK_VOLUMES.find(v => v.path === cardPath);
    const detected = volume?.detected_target ?? 'unknown';
    const target = targetOverride && targetOverride !== 'unknown' ? targetOverride : detected;
    const base = { ...MOCK_REPORT, card_path: cardPath, target, detected_target: detected };
    if (detected === 'nintendo_3ds') return base;
    const pico = detected === 'dspico_sd';
    const usb = detected === 'dspico_uf2';
    return {
      ...base, is_empty: volume?.name === 'UNTITLED', is_3ds_card: false,
      is_uf2_bootloader: usb, uf2_board_info: usb ? 'RP2040' : null,
      dspico_has_picoboot: pico, dspico_has_loader: pico, detected_kernels: pico ? ['Pico-Launcher'] : [],
      cfw: 'unknown', has_boot_3dsx: false, has_reinand_files: false, has_a9lh_payload: false,
      has_menuhax_files: false, has_ctrbootmanager: false, has_emunand_split: false,
      region: 'unknown', model: 'unknown', id0_folders: [], homebrew_apps: [], legacy_clutter: [],
      recommended_track: 'not_a3ds_card', warnings: [],
      summary: pico ? 'Pico-Loader detected.' : usb ? 'USB bootloader connected.' : 'No hardware detected.',
    };
  }
  return invoke<CardReport>('inspect_card', {
    cardPath, expectedToken,
    targetOverride: targetOverride && targetOverride !== 'unknown' ? targetOverride : null,
  });
}

export async function check3dsSoftwareStatus(cardPath: string): Promise<ThreeDsSoftwareStatus> {
  if (!isTauriRuntime()) {
    return {
      aura_state: 'not_installed',
      aura_detail: 'Aura is not installed on this mock 3DS SD card yet.',
      aura_outdated_files: [],
      aura_3dsx_matches: false,
      aura_cia_matches: false,
      aura_twl_bridge_matches: false,
      aura_home_menu_installed: false,
      luma_installed_version: null,
      luma_latest_version: null,
      godmode9_installed_version: null,
      godmode9_latest_version: null,
      cfw_state: 'not_installed',
      cfw_detail: 'Mock legacy CFW card.',
    };
  }
  return invoke<ThreeDsSoftwareStatus>('check_3ds_software_status', { cardPath });
}

export async function checkUpstreamReleases(
  target: DeviceTarget,
  region: Region,
  model: ConsoleModel,
  firmware: string | null,
  phase?: MigrationPhaseId,
): Promise<UpstreamCheckResult> {
  if (!isTauriRuntime()) return mockFetchUpstream(region, model);
  return invoke<UpstreamCheckResult>('check_upstream_releases', {
    target,
    phase: phase ?? null,
    region,
    model,
    firmware,
  });
}

export async function buildMigrationPlan(
  report: CardReport,
  consoleCheck: ConsoleCheckInput,
  phase: MigrationPhaseId,
  artifacts: Record<string, ResolvedArtifact>,
  includeCleanup: boolean,
): Promise<MigrationPlan> {
  if (!isTauriRuntime()) return mockBuildPlan(phase, consoleCheck, includeCleanup);
  return invoke<MigrationPlan>('build_migration_plan', {
    report,
    consoleCheck,
    phase,
    artifacts,
    includeCleanup,
  });
}

export async function runBackupCard(
  cardPath: string,
  destDir: string,
  mode: BackupMode,
): Promise<BackupReport> {
  if (!isTauriRuntime()) return mockBackup(false, mode);
  return invoke<BackupReport>('run_backup_card', { cardPath, destDir, mode });
}

export async function runResumeBackupCard(
  cardPath: string,
  backupDir: string,
  mode: BackupMode,
): Promise<BackupReport> {
  if (!isTauriRuntime()) return mockBackup(true, mode);
  return invoke<BackupReport>('run_resume_backup_card', { cardPath, backupDir, mode });
}

export async function runExecutePlan(
  cardPath: string,
  plan: MigrationPlan,
  artifacts: Record<string, ResolvedArtifact>,
  confirmWrites: boolean,
  confirmDeletes: boolean,
): Promise<ExecutionReport> {
  if (!isTauriRuntime()) return mockExecute(plan);
  return invoke<ExecutionReport>('run_execute_plan', {
    cardPath,
    plan,
    artifacts,
    confirmWrites,
    confirmDeletes,
  });
}

export async function ejectVolume(path: string,expectedToken?:string): Promise<string> {
  if (!isTauriRuntime()) return `Safely ejected ${path} (mock)`;
  return invoke<string>('eject_volume', { path,expectedToken });
}

export async function getActiveVolumeJob(
  cardPath: string,
): Promise<ActiveVolumeJobInfo | null> {
  if (!isTauriRuntime()) return null;
  return invoke<ActiveVolumeJobInfo | null>('get_active_volume_job', { cardPath });
}

export async function onProgress(cb: (ev: ProgressEvent) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<ProgressEvent>('aura-lens://progress', (event) => cb(event.payload));
}

export async function browseCard(cardPath: string): Promise<CardInventory> {
  if (!isTauriRuntime()) return mockBrowseCard(cardPath);
  return invoke<CardInventory>('browse_card', { cardPath });
}

export async function readConfigFile(cardPath: string, relPath: string): Promise<string> {
  if (!isTauriRuntime()) return mockReadConfig(relPath);
  return invoke<string>('read_config_file', { cardPath, relPath });
}

export async function saveConfigFile(
  cardPath: string,
  relPath: string,
  content: string,
): Promise<ConfigSaveReport> {
  if (!isTauriRuntime()) return mockSaveConfig(relPath, content);
  return invoke<ConfigSaveReport>('save_config_file', { cardPath, relPath, content });
}

export async function revealInFinder(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('reveal_in_finder', { path });
}

export async function pickNdsFile(): Promise<string | null> {
  if (!isTauriRuntime()) return '/Users/demo/LAUNCHER.nds';
  const result = await open({
    directory: false,
    multiple: false,
    title: 'Select DS Shell / Kernel Binary (.nds)',
    filters: [{ name: 'Nintendo DS ROM / Homebrew', extensions: ['nds'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function inspectSwitcher(
  cardPath: string,
  target: DeviceTarget,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('inspect_switcher', { cardPath, target });
}

export async function getShellCatalog(target: DeviceTarget): Promise<CatalogShellSpec[]> {
  if (!isTauriRuntime()) return mockShellCatalog(target);
  return invoke<CatalogShellSpec[]>('get_shell_catalog', { target });
}

export async function detectLocalSakuraBuild(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>('detect_local_sakura_build');
}

export async function installSwitcherBootloader(
  cardPath: string,
  target: DeviceTarget,
  ensurePicoLoader: boolean,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('install_switcher_bootloader', {
    cardPath,
    target,
    ensurePicoLoader,
  });
}

export async function addCommunityShell(
  cardPath: string,
  target: DeviceTarget,
  catalogId: string,
  customVersion: string | null,
  hotkey: BootHotkey,
  setDefault: boolean,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('add_community_shell', {
    cardPath,
    target,
    catalogId,
    customVersion,
    hotkey,
    setDefault,
  });
}

export async function addLocalShell(
  cardPath: string,
  target: DeviceTarget,
  localNdsPath: string,
  name: string,
  version: string,
  family: ShellFamily,
  loaderDir: string,
  hotkey: BootHotkey,
  setDefault: boolean,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('add_local_shell', {
    cardPath,
    target,
    localNdsPath,
    name,
    version,
    family,
    loaderDir,
    hotkey,
    setDefault,
  });
}

export async function saveSwitcherConfig(
  cardPath: string,
  target: DeviceTarget,
  config: SwitcherConfig,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('save_switcher_config', { cardPath, target, config });
}

export async function removeShell(
  cardPath: string,
  target: DeviceTarget,
  shellId: string,
): Promise<SwitcherStatus> {
  if (!isTauriRuntime()) return mockInspectSwitcher(cardPath);
  return invoke<SwitcherStatus>('remove_shell', { cardPath, target, shellId });
}

export async function pickPushFile(): Promise<string | null> {
  if (!isTauriRuntime()) return '/Users/demo/AuraDemo.cia';
  const result = await open({
    directory: false,
    multiple: false,
    title: 'Select a theme, cover or sprite',
    filters: [
      {
        name: 'Aura themes and artwork',
        extensions: ['json', 'bmp', 'png'],
      },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function previewTransfer(path: string): Promise<TransferPreview> {
  if (isTauriRuntime()) return invoke<TransferPreview>('preview_transfer', { path });
  if (path.endsWith('.cia')) return { kind: 'cia', total_bytes: 1048576, effect: null };
  return { kind: 'effect_json', total_bytes: 1024, effect: await validateEffectPack(path) };
}

export async function validateEffectPack(path: string): Promise<EffectPackValidation> {
  if (!isTauriRuntime()) {
    return {
      id: 'custom-fx',
      name: 'Custom Backdrop FX',
      effect_json_path: path.endsWith('.json') ? path : `${path}/effect.json`,
      sprite_path: null,
      sprite_dims: null,
      layer_count: 2,
    };
  }
  return invoke<EffectPackValidation>('validate_effect_pack', { path });
}

export async function pushEffectPackTo3ds(
  hostPort: string,
  pairingCode: string,
  effectPath: string,
): Promise<PushReport[]> {
  if (!isTauriRuntime()) {
    return [
      {
        host_port: hostPort,
        filename: 'custom-fx.json',
        kind: 'effect_json',
        title_id: null,
        bytes_sent: 1024,
        sha256_hex: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678',
        server_ack: 'OK (mock Effect Pack Push v2)',
      },
    ];
  }
  return invoke<PushReport[]>('push_effect_pack_to_3ds', {
    hostPort,
    pairingCode,
    effectPath,
  });
}

export async function pushFileTo3ds(
  hostPort: string,
  pairingCode: string,
  filePath: string,
): Promise<PushReport> {
  const filename = filePath.split('/').pop() ?? filePath;
  if (!isTauriRuntime()) {
    return {
      host_port: hostPort,
      filename,
      kind: 'cia',
      title_id: '000400000A0A0000',
      bytes_sent: 1048576,
      sha256_hex: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678',
      server_ack: 'OK (mock Push v2)',
    };
  }
  return invoke<PushReport>('push_file_to_3ds', {
    hostPort,
    pairingCode,
    filePath,
  });
}

export async function discover3dsReceivers(): Promise<Discovered3ds[]> {
  if (!isTauriRuntime()) {
    return [{ ip: '192.168.1.42', tcp_port: 5000, model: 'New 3DS (Mock)' }];
  }
  return invoke<Discovered3ds[]>('discover_3ds_receivers');
}

export async function detectLocalAura3dsBuild(): Promise<[string | null, string | null] | null> {
  if (!isTauriRuntime()) return ['/mock/Aura.3dsx', '/mock/Aura.cia'];
  return invoke<[string | null, string | null] | null>('detect_local_aura_3ds_build');
}

export async function stageAura3dsToSd(cardPath: string): Promise<AuraStageReport> {
  if (!isTauriRuntime()) {
    return {
      card_path: cardPath,
      staged_3dsx_rel: '3ds/Aura/Aura.3dsx',
      staged_cia_rel: 'cias/Aura.cia',
      staged_twl_bridge_rel: '_aura/AURA_TWL_BRIDGE.nds',
      sha256_verified: true,
    };
  }
  return invoke<AuraStageReport>('stage_aura_3ds_to_sd', { cardPath });
}

export async function inspectCardHealth(cardPath: string): Promise<CardHealthReport> {
  if (!isTauriRuntime()) {
    return {
      card_path: cardPath,
      filesystem_type: 'MS-DOS FAT32',
      allocation_block_bytes: 32768,
      total_bytes: 64 * 1024 * 1024 * 1024,
      fat32_ok: true,
      cluster_size_ok: true,
      apple_double_count: 3,
      apple_double_bytes: 12288,
      apple_double_samples: ['roms/nds/._Chrono Trigger.nds', '.DS_Store'],
      root_entry_count: 14,
      warnings: ['Found 3 macOS AppleDouble (._* / .DS_Store) metadata files cluttering ROM/title folders.'],
    };
  }
  return invoke<CardHealthReport>('inspect_card_health', { cardPath });
}

export async function sweepAppleDouble(
  cardPath: string,
  dryRun: boolean,
): Promise<AppleDoubleSweepReport> {
  if (!isTauriRuntime()) {
    return {
      card_path: cardPath,
      dry_run: dryRun,
      matched_count: 3,
      deleted_count: dryRun ? 0 : 3,
      reclaimed_bytes: 12288,
      sample_paths: ['roms/nds/._Chrono Trigger.nds', '.DS_Store'],
    };
  }
  return invoke<AppleDoubleSweepReport>('sweep_apple_double', { cardPath, dryRun });
}

export async function listSaveBackups(cardPath: string): Promise<SaveBackupInventory> {
  if (!isTauriRuntime()) {
    return {
      card_path: cardPath,
      total_snapshots: 1,
      total_bytes: 65536,
      groups: [
        {
          title_label: '0x000EC300 A Link Between Worlds',
          kind: 'checkpoint_user_save',
          snapshots: [
            {
              snapshot_name: '20261215_slot1',
              rel_path: '3ds/Checkpoint/saves/0x000EC300 A Link Between Worlds/20261215_slot1',
              kind: 'checkpoint_user_save',
              file_count: 2,
              total_bytes: 65536,
              is_cartridge_save: false,
            },
          ],
        },
      ],
    };
  }
  return invoke<SaveBackupInventory>('list_save_backups', { cardPath });
}

export async function previewSaveRestore(
  cardPath: string,
  snapshotRelPath: string,
): Promise<SaveRestorePreview> {
  if (!isTauriRuntime()) {
    return {
      valid: true,
      snapshot_rel_path: snapshotRelPath,
      file_count: 2,
      total_bytes: 65536,
      requires_safety_backup: true,
      files: [
        { rel_path: 'save00.bin', size_bytes: 32768, sha256: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678' },
        { rel_path: 'sysdata.bin', size_bytes: 32768, sha256: 'a1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef0' },
      ],
    };
  }
  return invoke<SaveRestorePreview>('preview_save_restore', { cardPath, snapshotRelPath });
}

export async function exportSaveSnapshot(
  cardPath: string,
  snapshotRelPath: string,
  destDir: string,
): Promise<SaveExportReport> {
  if (!isTauriRuntime()) {
    return {
      snapshot_rel_path: snapshotRelPath,
      export_dir: `${destDir}/20261215_slot1`,
      file_count: 2,
      total_bytes: 65536,
    };
  }
  return invoke<SaveExportReport>('export_save_snapshot', {
    cardPath,
    snapshotRelPath,
    destDir,
  });
}

export async function pickImageFile(): Promise<string | null> {
  if (!isTauriRuntime()) return '/Users/demo/cover.png';
  const result = await open({
    directory: false,
    multiple: false,
    title: 'Select Box Art Image (PNG, JPEG, or BMP)',
    filters: [{ name: 'Artwork Images', extensions: ['png', 'jpg', 'jpeg', 'bmp'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function compileGameArt(
  cardPath: string,
  request: ArtCompileRequest,
): Promise<ArtCompileReport> {
  if (!isTauriRuntime()) {
    const code = request.game_code.trim().toUpperCase() || 'AENE';
    return {
      game_code: code,
      ds_bmp_rel_path: `_pico/covers/nds/${code}.bmp`,
      ctr_dir_rel_path: `_aura/covers/3ds/${code}`,
      ctr_t3x_compiled: true,
      has_spine: Boolean(request.spine_source),
      has_back: Boolean(request.back_source),
      dominant_accent_rgb: [255, 141, 184],
    };
  }
  return invoke<ArtCompileReport>('compile_game_art', { cardPath, request });
}

export async function syncSdBoxArt(cardPath: string): Promise<SyncBoxArtReport> {
  if (!isTauriRuntime()) {
    return {
      total_titles: 2,
      synced: 2,
      skipped_existing: 0,
      not_found: 0,
      failed: 0,
      items: [
        { code4: 'BZLE', platform: '3ds', title_hint: 'Zelda Ocarina of Time 3D', status: 'synced', detail: 'GameTDB US' },
        { code4: 'A2DE', platform: 'nds', title_hint: 'New Super Mario Bros.', status: 'synced', detail: 'GameTDB US' },
      ],
    };
  }
  return invoke<SyncBoxArtReport>('sync_sd_box_art', { cardPath });
}

export async function listRosalinaScreenshots(cardPath: string): Promise<ScreenshotGalleryReport> {
  if (!isTauriRuntime()) {
    return {
      card_path: cardPath,
      pairs: [
        {
          stem: 'bot_0001',
          top_rel_path: 'luma/screenshots/bot_0001_top.bmp',
          bot_rel_path: 'luma/screenshots/bot_0001_bot.bmp',
          total_bytes: 518400,
        },
      ],
    };
  }
  return invoke<ScreenshotGalleryReport>('list_rosalina_screenshots', { cardPath });
}

export async function pullScreenshotsToMac(
  cardPath: string,
  destDir: string,
): Promise<ScreenshotPullReport> {
  if (!isTauriRuntime()) {
    return {
      dest_dir: destDir,
      exported_pairs: 1,
      png_files_written: 3,
    };
  }
  return invoke<ScreenshotPullReport>('pull_screenshots_to_mac', { cardPath, destDir });
}

export async function exportLibraryPlayCard(
  cardPath: string,
  outputPngPath: string,
): Promise<PlayCardExportReport> {
  if (!isTauriRuntime()) {
    return {
      output_png_path: outputPngPath,
      width: 1200,
      height: 630,
      theme_id: 'sakura',
      games_featured: 6,
      sha256_hex: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678',
    };
  }
  return invoke<PlayCardExportReport>('export_library_play_card', { cardPath, outputPngPath });
}

function mockPicoLoaderInventory(cardPath: string, activePackId: string): PicoLoaderInventory {
  const defaultBin = {
    api_version: 4,
    entry_point_hex: '0x0380048C',
    has_ple1: true,
    ple1_safe_entry: true,
    size_9: 65536,
    size_7: 24576,
  };
  return {
    card_path: cardPath,
    has_active_pico: true,
    active_pack_id: activePackId,
    active_bin_info: defaultBin,
    packs: [
      {
        id: 'rasalopa',
        name: 'Rasalopa (Lumen Recommended)',
        family: 'rasalopa',
        recommended: true,
        experimental_warning: null,
        active: activePackId === 'rasalopa',
        installed: true,
        bin_info: defaultBin,
      },
      {
        id: 'upstream',
        name: 'Official DSpico Upstream',
        family: 'upstream',
        recommended: false,
        experimental_warning: null,
        active: activePackId === 'upstream',
        installed: true,
        bin_info: { ...defaultBin, has_ple1: false, ple1_safe_entry: false },
      },
      {
        id: 'dsigm',
        name: 'DSi In-Game Menu (dsigm)',
        family: 'dsi_in_game_menu',
        recommended: false,
        experimental_warning: 'Experimental · Single-Profile · DLDI Only',
        active: activePackId === 'dsigm',
        installed: true,
        bin_info: defaultBin,
      },
    ],
    warnings: [],
  };
}

export async function inspectPicoLoaders(cardPath: string): Promise<PicoLoaderInventory> {
  if (!isTauriRuntime()) return mockPicoLoaderInventory(cardPath, 'rasalopa');
  return invoke<PicoLoaderInventory>('inspect_pico_loaders', { cardPath });
}

export async function switchPicoLoader(
  cardPath: string,
  packId: string,
): Promise<PicoLoaderInventory> {
  if (!isTauriRuntime()) return mockPicoLoaderInventory(cardPath, packId);
  return invoke<PicoLoaderInventory>('switch_pico_loader', { cardPath, packId });
}

const MOCK_PRESET_RGB = [
  { r: 255, g: 141, b: 184 },
  { r: 108, g: 184, b: 255 },
  { r: 110, g: 227, b: 174 },
  { r: 255, g: 197, b: 107 },
  { r: 184, g: 146, b: 255 },
  { r: 255, g: 123, b: 142 },
];

let mockProfileItems: ProfileInventoryItem[] = [
  {
    profile: {
      uid8: 'owner001',
      displayName: 'Owner',
      avatarId: 0,
      accentColor: MOCK_PRESET_RGB[0],
      pinCombo: '',
      themeId: 'sakura',
      backdropFxId: 'prism-rays',
      languageOverride: -1,
      exitComboKeys: 0x0b80,
      isOwner: true,
    },
    playtime_entries: 2,
    playtime: [{id:'Games/MarioKartDS.nds',playMinutes:145,playCount:6},{id:'00040000001B5000',playMinutes:32,playCount:2}],
    nds_save_count: 6,
    ctr_save_count: 2,
    ctr_3ds_save_count: 1,
    ctr_3ds_title_ids: ['00040000001B5000'],
  },
];

let mockActive3dsOwners: ActiveSaveOwnerRecord[] = [
  {
    titleIdHex: '00040000001B5000',
    ownerUid: 'owner001',
    sha256Hex: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678',
  },
];

const mockQuarantinedSaves: QuarantinedSaveEntry[] = [];
const mockPendingQuarantineReconcile: PendingQuarantineReconcileEntry[] = [];

function buildMockProfilesInventory(cardPath: string): ProfilesInventory {
  return {
    card_path: cardPath,
    manifest_exists: true,
    manifest: {
      schemaVersion: 1,
      activeUid: mockProfileItems[0]?.profile.uid8 ?? 'owner001',
      showBootPicker: true,
      profiles: mockProfileItems.map((i) => i.profile),
    },
    items: mockProfileItems.map((i) => ({ ...i })),
    ignored_apple_double_count: 0,
    warnings: [],
    active3dsOwners: mockActive3dsOwners.map((o) => ({ ...o })),
    pendingSwapJournal: null,
    quarantinedSaves: mockQuarantinedSaves.map((q) => ({ ...q })),
    pendingQuarantineReconcile: mockPendingQuarantineReconcile.map((r) => ({ ...r })),
  };
}

export async function inspectProfiles(cardPath: string): Promise<ProfilesInventory> {
  if (!isTauriRuntime()) return buildMockProfilesInventory(cardPath);
  return invoke<ProfilesInventory>('inspect_profiles', { cardPath });
}

export async function createProfile(
  cardPath: string,
  displayName: string,
  avatarId: number,
  pinCombo: string,
  themeId: string,
  backdropFxId: string,
): Promise<ProfilesInventory> {
  if (!isTauriRuntime()) {
    const clean = displayName.toLowerCase().replace(/[^a-z0-9]/g, '').slice(0, 4).padEnd(4, 'p');
    const uid8 = `${clean}${String(mockProfileItems.length + 1).padStart(4, '0')}`;
    const avatar = Math.abs(avatarId) % 12;
    mockProfileItems = [
      ...mockProfileItems,
      {
        profile: {
          uid8,
          displayName: displayName.trim() || 'Player',
          avatarId: avatar,
          accentColor: MOCK_PRESET_RGB[avatar % MOCK_PRESET_RGB.length],
          pinCombo: pinCombo.toUpperCase(),
          themeId: themeId || 'sakura',
          backdropFxId: backdropFxId || 'prism-rays',
          languageOverride: -1,
          exitComboKeys: 0x0b80,
          isOwner: false,
        },
        playtime_entries: 0,
        nds_save_count: 0,
        ctr_save_count: 0,
        ctr_3ds_save_count: 0,
        ctr_3ds_title_ids: [],
      },
    ];
    return buildMockProfilesInventory(cardPath);
  }
  return invoke<ProfilesInventory>('create_profile', {
    cardPath,
    displayName,
    avatarId,
    pinCombo,
    themeId,
    backdropFxId,
  });
}

export async function updateProfile(
  cardPath: string,
  profile: UserProfile,
): Promise<ProfilesInventory> {
  if (!isTauriRuntime()) {
    mockProfileItems = mockProfileItems.map((item) =>
      item.profile.uid8 === profile.uid8
        ? { ...item, profile: { ...profile, isOwner: item.profile.isOwner } }
        : item,
    );
    return buildMockProfilesInventory(cardPath);
  }
  return invoke<ProfilesInventory>('update_profile', { cardPath, profile });
}

export async function deleteProfile(cardPath: string, uid8: string): Promise<ProfilesInventory> {
  if (!isTauriRuntime()) {
    const target = mockProfileItems.find((i) => i.profile.uid8 === uid8);
    if (target?.profile.isOwner) {
      throw new Error('Refusing to delete the Owner profile (isOwner == true).');
    }
    mockProfileItems = mockProfileItems.filter((i) => i.profile.uid8 !== uid8);
    return buildMockProfilesInventory(cardPath);
  }
  return invoke<ProfilesInventory>('delete_profile', { cardPath, uid8 });
}

export async function transferProfileDsSave(
  cardPath: string,
  romRelPath: string,
  gameCode: string,
  fromUid8: string,
  toUid8: string,
  moveFile: boolean,
): Promise<SaveTransferReport> {
  if (!isTauriRuntime()) {
    const code = (
      gameCode
        .trim()
        .replace(/^(?:NTR|TWL|CTR|KTR)-/i, '')
        .toUpperCase()
        .replace(/[^A-Z0-9]/g, '') + 'XXXX'
    ).slice(0, 4);
    const cleanRom = romRelPath
      .trim()
      .replace(/^(?:sdmc:|sd:|fat:)/i, '')
      .replace(/\\+/g, '/')
      .replace(/\/+/g, '/')
      .replace(/^\/+/, '')
      .replace(/\/+$/, '');
    const dest =
      toUid8 === 'owner001'
        ? cleanRom.replace(/\.[^/.]+$/, '.sav')
        : `_aura/p/${toUid8}/nds/${code}_e96525d0.sav`;
    return {
      from_uid8: fromUid8,
      to_uid8: toUid8,
      source_rel_path:
        fromUid8 === 'owner001'
          ? cleanRom.replace(/\.[^/.]+$/, '.sav')
          : `_aura/p/${fromUid8}/nds/${code}_e96525d0.sav`,
      dest_rel_path: dest,
      bytes_transferred: 32768,
      sha256_hex: '4f8d2b1c9e70a3126b44d19f22c8103a8b55d601e4a7f90c231b00aa12345678',
      moved: moveFile,
      previous_dest_archived: null,
    };
  }
  return invoke<SaveTransferReport>('transfer_profile_ds_save', {
    cardPath,
    romRelPath,
    gameCode,
    fromUid8,
    toUid8,
    moveFile,
  });
}

export async function supportSnapshot(path: string | null, history: boolean): Promise<import('./support').Snapshot> {
  if (isTauriRuntime()) return invoke('support_snapshot', { path, history });
  // Browser fixtures cannot inspect cards or obtain private desktop logs.
  return {
    version: 'preview', channel: 'preview', revision: 'offline',
    aura_source_revision: null, os: 'browser', arch: 'unknown',
    session: history ? [] : null, card: null,
  };
}

export async function saveSupportFile(report: string | null): Promise<boolean> {
  if (isTauriRuntime()) return invoke('save_support_file', { report });
  if (report === null) throw new Error('Save the test app from Aura Lens on your Mac.');
  if (typeof document === 'undefined') throw new Error('Open the report in a browser to save it.');
  const url = URL.createObjectURL(new Blob([report], { type: 'application/json' }));
  try {
    const link = document.createElement('a');
    link.href = url;
    link.download = `Aura-report-${Date.now()}.json`;
    link.click();
    return true;
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
}

// Reading this local setting performs no network request. Browser previews and
// desktop builds without a configured HTTPS origin remain local-only.
export async function supportDestination(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke('support_destination');
}

export async function previewPrivateReport(report: string): Promise<string> {
  if (!isTauriRuntime()) throw new Error('Private reporting is unavailable.');
  return invoke('support_preview', { report });
}

export async function submitPrivateReport(origin: string, code: string, report: string, confirmed: boolean): Promise<string> {
  if (!isTauriRuntime() || !confirmed) throw new Error('Review the report and confirm first.');
  return invoke('submit_support_report', { origin, code, report, confirmed });
}

export async function deletePrivateReport(origin: string, code: string, confirmed: boolean): Promise<void> {
  if (!isTauriRuntime() || !confirmed) throw new Error('Confirm deletion first.');
  return invoke('delete_support_report', { origin, code, confirmed });
}
