import { invoke } from '@tauri-apps/api/core';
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
  BackupMode,
  BackupReport,
  BootHotkey,
  CardInventory,
  CardReport,
  CatalogShellSpec,
  ConfigSaveReport,
  ConsoleCheckInput,
  ConsoleModel,
  DeviceTarget,
  ExecutionReport,
  MigrationPhaseId,
  MigrationPlan,
  PackBundle,
  ProgressEvent,
  PushReport,
  Region,
  ResolvedArtifact,
  ShellFamily,
  SwitcherConfig,
  SwitcherStatus,
  UpstreamCheckResult,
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
): Promise<CardReport> {
  if (!isTauriRuntime()) {
    const target = targetOverride && targetOverride !== 'unknown' ? targetOverride : MOCK_REPORT.target;
    return { ...MOCK_REPORT, card_path: cardPath, target };
  }
  return invoke<CardReport>('inspect_card', {
    cardPath,
    targetOverride: targetOverride && targetOverride !== 'unknown' ? targetOverride : null,
  });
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

export async function ejectVolume(path: string): Promise<string> {
  if (!isTauriRuntime()) return `Safely ejected ${path} (mock)`;
  return invoke<string>('eject_volume', { path });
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
    title: 'Select 3DS CIA, DS ROM (.nds), Theme (.json), or Cover (.bmp)',
    filters: [
      {
        name: 'Aura 3DS Packages',
        extensions: ['cia', 'nds', 'json', 'bmp'],
      },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function pushFileTo3ds(
  hostPort: string,
  filePath: string,
  autoInstallDelete: boolean,
): Promise<PushReport> {
  const filename = filePath.split('/').pop() ?? filePath;
  if (!isTauriRuntime()) {
    return {
      host_port: hostPort,
      filename,
      kind: 'cia',
      bytes_sent: 1048576,
      crc32: 0x9e3779b9,
      server_ack: 'OK (mock Aura Push)',
    };
  }
  return invoke<PushReport>('push_file_to_3ds', {
    hostPort,
    filePath,
    autoInstallDelete,
  });
}
