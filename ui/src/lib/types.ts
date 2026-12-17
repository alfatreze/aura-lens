const flashcartTargets = [
  'm3ds_real',
  'm3i_zero_g003',
  'dspico_sd',
  'ace3ds_r4ils',
  'dstti_demon',
  'dstti_clone',
  'r4ids_cn',
  'acekard2i',
  'bl2ck_clone',
  'r4_original',
  'supercard_dsone',
  'supercard_dstwo',
  'ezflash_parallel',
  'cyclods_edge',
  'stargate3ds',
] as const;

export type DeviceTarget = typeof flashcartTargets[number] | 'nintendo_3ds' | 'dspico_uf2' | 'unknown';

export type CfwKind =
  | 'luma3ds'
  | 'rei_nand'
  | 'menu_hax_only'
  | 'arm9_loader_hax'
  | 'stock'
  | 'unknown';

export type Region = 'eur' | 'usa' | 'jpn' | 'kor' | 'twn' | 'chn' | 'unknown';
export type ConsoleModel = 'new3ds' | 'old3ds' | 'unknown';
export type NandRole = 'single_nand' | 'likely_sys_nand' | 'likely_emu_nand' | 'unknown';
export type AppCategory = 'modern' | 'legacy' | 'other';
export type RecommendedTrack =
  | 'needs_hardware_check'
  | 'soundhax_migration'
  | 'a9lh_to_b9s_migration'
  | 'move_emu_nand_pending'
  | 'finalize_pending'
  | 'luma_update'
  | 'not_a3ds_card';

export type BootWithoutSdResult = 'unknown' | 'boots_to_home_menu' | 'blue_led_flashes_off';
export type MigrationPhaseId =
  | 'phase1_install_b9s'
  | 'phase2_move_emu_nand'
  | 'phase3_finalize_and_cleanup'
  | 'update_luma_only'
  | 'm3_sakura_ysmenu_dual_boot'
  | 'm3_ysmenu_standalone'
  | 'm3_pico_launcher'
  | 'm3_akmenu_next'
  | 'dspico_sd_setup'
  | 'dspico_akmenu_next'
  | 'dspico_uf2_flash'
  | 'dspico_uf2_devkit'
  | 'dspico_uf2_custom'
  | 'flashcart_pico_launcher'
  | 'flashcart_akmenu_next'
  | 'flashcart_wood_r4'
  | 'flashcart_r4i_menu43'
  | 'flashcart_r4i_menu187'
  | 'flashcart_demon_ysmenu'
  | 'flashcart_akaio'
  | 'flashcart_bl2ck'
  | 'flashcart_eos'
  | 'flashcart_m3_sakura_pico'
  | 'flashcart_cyclo_or_edge'
  | 'flashcart_stargate';

export type MediaKind = 'sd' | 'usb_reader' | 'usb_bootloader' | 'usb_storage' | 'nvme' | 'ssd' | 'hard_drive' | 'external_drive' | 'unknown';

export interface VolumeInfo {
  root_token?: string;
  setup_eligible?: boolean;
  scope_id?: string;
  media_kind: MediaKind;
  name: string;
  path: string;
  total_bytes: number;
  available_bytes: number;
  is_removable: boolean;
  has_3ds_markers: boolean;
  detected_target: DeviceTarget;
}

export interface Id0Entry {
  id0: string;
  id1s: string[];
  size_bytes: number;
  menuhax_extdata_paths: string[];
  likely_role: NandRole;
}

export interface HomebrewApp {
  name: string;
  rel_path: string;
  category: AppCategory;
  note: string;
}

export interface LegacyClutterItem {
  rel_path: string;
  is_dir: boolean;
  size_bytes: number;
  reason: string;
}

export interface CardReport {
  root_token?: string;
  is_empty: boolean;
  card_path: string;
  target: DeviceTarget;
  detected_target: DeviceTarget;
  is_3ds_card: boolean;
  m3_has_sakura: boolean;
  m3_has_ysmenu: boolean;
  m3_has_pico: boolean;
  dspico_has_picoboot: boolean;
  dspico_has_loader: boolean;
  has_akmenu: boolean;
  is_uf2_bootloader: boolean;
  uf2_board_info: string | null;
  detected_kernels: string[];
  detected_kernel_paths: string[];
  cheat_db_rel_path: string | null;
  legacy_m3_dot0_saves: string[];
  cfw: CfwKind;
  luma_version: string | null;
  godmode9_version: string | null;
  has_aura_3dsx: boolean;
  has_aura_cia_staged: boolean;
  has_aura_cia_installed: boolean;
  has_aura_twl_bridge: boolean;
  has_boot_firm: boolean;
  has_boot_3dsx: boolean;
  has_luma_config: boolean;
  luma_autoboot_emunand: boolean;
  has_boot9strap_files: boolean;
  has_godmode9: boolean;
  has_finalize_staged: boolean;
  has_finalize_script: boolean;
  has_nand_backup: boolean;
  has_a9lh_payload: boolean;
  has_menuhax_files: boolean;
  has_ctrbootmanager: boolean;
  has_reinand_files: boolean;
  has_emunand_split: boolean;
  likely_emunand_migrated: boolean;
  region: Region;
  model: ConsoleModel;
  id0_folders: Id0Entry[];
  homebrew_apps: HomebrewApp[];
  installed_modern_titles: string[];
  legacy_clutter: LegacyClutterItem[];
  recommended_track: RecommendedTrack;
  summary: string;
  warnings: string[];
}

export interface ConsoleCheckInput {
  boot_without_sd: BootWithoutSdResult;
  firmware_version: string | null;
  region_override: Region | null;
  model_override: ConsoleModel | null;
  sysnand_id0_override: string | null;
}

export interface ResolvedArtifact {
  id: string;
  version_tag: string;
  filename: string;
  sha256: string;
  size_bytes: number;
  download_url: string;
}

export interface UpstreamCheckResult {
  artifacts: Record<string, ResolvedArtifact>;
  warnings: string[];
}

export interface SafetyNotice {
  id: string;
  severity: 'info' | 'warning' | 'critical';
  when: 'pre_sync' | 'pre_firmware' | 'pre_install';
  title: string;
  body: string;
}

export type PlanOp =
  | { op: 'mkdir'; rel_path: string }
  | {
      op: 'stage_artifact';
      artifact_id: string;
      dest_rel: string;
      expected_sha256: string;
      size_bytes: number;
      description: string;
    }
  | {
      op: 'extract_archive_entry';
      artifact_id: string;
      archive_path: string;
      dest_rel: string;
      description: string;
    }
  | {
      op: 'extract_archive_dir';
      artifact_id: string;
      archive_prefix: string;
      dest_rel: string;
      description: string;
    }
  | {
      op: 'extract_archive_root';
      artifact_id: string;
      description: string;
    }
  | {
      op: 'copy_rel_path';
      from_rel: string;
      to_rel: string;
      description: string;
    }
  | {
      op: 'delete_rel_path';
      rel_path: string;
      reason: string;
      is_menuhax_extdata: boolean;
    };

export interface MigrationPlan {
  plan_id: string;
  phase: MigrationPhaseId;
  title: string;
  summary: string;
  guide_url: string;
  operations: PlanOp[];
  has_deletions: boolean;
  safety_notices: SafetyNotice[];
  console_steps: string[];
  notes: string[];
}

export type BackupMode = 'full' | 'essential';

export interface ProgressEvent {
  kind: string;
  current: number;
  total: number;
  label: string;
  bytes_done: number;
  bytes_total: number;
  file_bytes_done: number;
  file_bytes_total: number;
  speed_bytes_per_sec: number;
  eta_seconds: number | null;
}

export interface BackupReport {
  backup_dir: string;
  backup_mode: BackupMode;
  files_copied: number;
  files_verified: number;
  files_skipped: number;
  files_total: number;
  bytes_copied: number;
  bytes_total: number;
  completed: boolean;
  resumed: boolean;
  manifest_path: string | null;
  paused_reason: string | null;
}

export interface ActiveVolumeJobInfo {
  volumeKey: string;
  operation: string;
  startedUnix: number;
  timedOut: boolean;
}

export interface ExecutedOpRecord {
  label: string;
  status: 'verified' | 'deleted' | 'skipped' | 'failed';
  dest_rel: string;
  verified_sha256: string | null;
  detail: string;
}

export interface ExecutionReport {
  plan_id: string;
  card_path: string;
  journal_path: string;
  records: ExecutedOpRecord[];
  warnings: string[];
}

export interface PackBundle {
  schema_version: number;
  hardware: {
    id: string;
    name: string;
    short_name: string;
    manufacturer: string;
    summary: string;
    topology: string;
    detect_markers: string[];
    safety_notices: SafetyNotice[];
  };
  stack: {
    id: string;
    name: string;
    upstream_repo: string;
    summary: string;
    required_loader_files: string[];
  };
  region_extdata: Record<string, string>;
  upstream_sources: Array<{
    id: string;
    name: string;
    repo: string;
    kind: string;
    asset_pattern: string;
    notes: string;
  }>;
  workflows: Array<{
    id: string;
    title: string;
    summary: string;
    guide_url: string;
    console_steps: string[];
  }>;
}

export interface GameEntry {
  name: string;
  filename: string;
  rel_path: string;
  platform: string;
  format: string;
  size_bytes: number;
  internal_title: string | null;
  has_save: boolean;
  save_rel_path: string | null;
}

export interface HomebrewItem {
  name: string;
  rel_path: string;
  kind: string;
  category: string;
  size_bytes: number;
  note: string;
}

export interface ExtraFeatureItem {
  name: string;
  rel_path: string;
  kind: string;
  size_bytes: number;
  detail: string;
}

export type SettingKind =
  | { type: 'boolean' }
  | { type: 'choice'; options: string[] }
  | { type: 'text' };

export interface EditableSetting {
  key: string;
  label: string;
  description: string;
  kind: SettingKind;
  value: string;
}

export interface ConfigFileEntry {
  rel_path: string;
  title: string;
  kind: string;
  size_bytes: number;
  summary: string;
  settings: EditableSetting[];
}

export interface TitleMedia {
  save_key?: string | null;
  name: string;
  publisher: string;
  code: string;
  icon: string | null;
  cover: string | null;
  size_bytes: number;
  executable: string | null;
}

export interface CardInventory {
  installed_paths?: Record<string, string>;
  media?: Record<string, TitleMedia>;
  previews_limited?: boolean;
  card_path: string;
  games: GameEntry[];
  installed_3ds_title_count: number;
  homebrew: HomebrewItem[];
  extras: ExtraFeatureItem[];
  configs: ConfigFileEntry[];
  truncated: boolean;
}

export interface ConfigSaveReport {
  rel_path: string;
  verified_sha256: string;
  backup_path: string;
  size_bytes: number;
}

export type ShellFamily =
  | 'aura_lite'
  | 'sakura_infinite'
  | 'pico_launcher'
  | 'akmenu_next'
  | 'twilight_menu'
  | 'ysmenu'
  | 'm3_sakura'
  | 'godmode9i'
  | 'custom';

export type BootHotkey =
  | 'none'
  | 'A'
  | 'B'
  | 'X'
  | 'Y'
  | 'L'
  | 'R'
  | 'UP'
  | 'DOWN'
  | 'LEFT'
  | 'RIGHT'
  | 'SELECT'
  | 'START'
  | 'L+R';

export type AutobootMode = 'instant' | 'countdown' | 'menu';

export interface ShellEntry {
  id: string;
  name: string;
  version: string;
  family: ShellFamily;
  nds_path: string;
  loader_dir: string;
  hotkey: BootHotkey;
  enabled: boolean;
  notes: string;
  installed_at: number | null;
}

export interface SwitcherConfig {
  schema_version: number;
  default_id: string | null;
  menu_hotkey: BootHotkey;
  autoboot_mode: AutobootMode;
  countdown_sec: number;
  remember_last: boolean;
  last_booted_id: string | null;
  shells: ShellEntry[];
}

export interface InstalledShellStatus {
  entry: ShellEntry;
  file_exists: boolean;
  file_size_bytes: number | null;
  is_default: boolean;
}

export interface SwitcherStatus {
  card_path: string;
  target: DeviceTarget;
  boot_entry_rel_path: string;
  switcher_installed: boolean;
  switcher_size_bytes: number | null;
  has_pico_loader_runtime: boolean;
  has_existing_non_switcher_boot: boolean;
  config: SwitcherConfig;
  shells: InstalledShellStatus[];
  warnings: string[];
}

export interface CatalogShellSpec {
  id: string;
  name: string;
  family: ShellFamily;
  tagline: string;
  description: string;
  default_version_hint: string;
  runtime_dirs: string[];
  source_kind: string;
  compatible: boolean;
  incompatibility_reason: string | null;
  is_brick_risk: boolean;
}

export type PushKind = 'cia' | 'nds_rom' | 'theme_json' | 'cover_bmp' | 'effect_json' | 'effect_sprite';

export interface EffectPackValidation {
  id: string;
  name: string;
  effect_json_path: string;
  sprite_path: string | null;
  sprite_dims: [number, number] | null;
  layer_count: number;
  sprite_paths?: string[];
}

export interface TransferPreview {
  kind: PushKind;
  total_bytes: number;
  effect: EffectPackValidation | null;
}

export interface PushReport {
  host_port: string;
  filename: string;
  kind: PushKind;
  title_id: string | null;
  bytes_sent: number;
  sha256_hex: string;
  server_ack: string;
}

export interface Discovered3ds {
  ip: string;
  tcp_port: number;
  model: string;
}

export interface AuraStageReport {
  card_path: string;
  staged_3dsx_rel: string | null;
  staged_cia_rel: string | null;
  staged_twl_bridge_rel?: string | null;
  sha256_verified: boolean;
}

export interface CardHealthReport {
  card_path: string;
  filesystem_type: string;
  allocation_block_bytes: number | null;
  total_bytes: number | null;
  fat32_ok: boolean;
  cluster_size_ok: boolean;
  apple_double_count: number;
  apple_double_bytes: number;
  apple_double_samples: string[];
  root_entry_count: number;
  warnings: string[];
}

export interface AppleDoubleSweepReport {
  card_path: string;
  dry_run: boolean;
  matched_count: number;
  deleted_count: number;
  reclaimed_bytes: number;
  sample_paths: string[];
}

export type SaveArchiveKind = 'checkpoint_user_save' | 'checkpoint_ext_data' | 'aura_nds_save';

export interface SaveSnapshotInfo {
  snapshot_name: string;
  rel_path: string;
  kind: SaveArchiveKind;
  file_count: number;
  total_bytes: number;
  is_cartridge_save: boolean;
}

export interface SaveTitleGroup {
  title_label: string;
  kind: SaveArchiveKind;
  snapshots: SaveSnapshotInfo[];
}

export interface SaveBackupInventory {
  card_path: string;
  groups: SaveTitleGroup[];
  total_snapshots: number;
  total_bytes: number;
}

export interface SavePreviewFile {
  rel_path: string;
  size_bytes: number;
  sha256: string;
}

export interface SaveRestorePreview {
  valid: boolean;
  snapshot_rel_path: string;
  file_count: number;
  total_bytes: number;
  requires_safety_backup: boolean;
  files: SavePreviewFile[];
}

export interface SaveExportReport {
  snapshot_rel_path: string;
  export_dir: string;
  file_count: number;
  total_bytes: number;
  excluded_entries?: string[];
  provenance_path?: string;
}

export interface ArtCompileRequest {
  game_code: string;
  front_source: string;
  spine_source: string | null;
  back_source: string | null;
  target_filter?: string[] | null;
}

export type ArtTargetStatus = 'ok' | 'failed' | 'skipped';

export interface ArtTargetResult {
  target_id: string;
  rel_path: string;
  status: ArtTargetStatus;
  error: string | null;
}

export interface ArtCompileReport {
  game_code: string;
  ds_bmp_rel_path: string;
  ctr_dir_rel_path: string;
  ctr_t3x_compiled: boolean;
  has_spine: boolean;
  has_back: boolean;
  dominant_accent_rgb: [number, number, number];
  overall_status?: string;
  targets?: ArtTargetResult[];
}

export type SyncBoxArtStatus = 'synced' | 'skipped_existing' | 'not_found' | 'failed';

export interface SyncBoxArtItem {
  code4: string;
  platform: string;
  title_hint: string;
  status: SyncBoxArtStatus;
  detail: string | null;
}

export interface SyncBoxArtReport {
  total_titles: number;
  synced: number;
  skipped_existing: number;
  not_found: number;
  failed: number;
  items: SyncBoxArtItem[];
}

export interface RosalinaScreenshotPair {
  preview?: string | null;
  stem: string;
  top_rel_path: string | null;
  bot_rel_path: string | null;
  total_bytes: number;
}

export interface ScreenshotGalleryReport {
  card_path: string;
  pairs: RosalinaScreenshotPair[];
}

export interface ScreenshotPullReport {
  failures?: string[];
  dest_dir: string;
  exported_pairs: number;
  png_files_written: number;
}

export interface PlayCardExportReport {
  output_png_path: string;
  width: number;
  height: number;
  theme_id: string;
  games_featured: number;
  sha256_hex: string;
}

export type PicoLoaderFamily =
  | 'rasalopa'
  | 'upstream'
  | 'dsi_in_game_menu'
  | 'djaysan'
  | 'slipperstree'
  | 'unknown';

export interface PicoLoaderBinaryInfo {
  api_version: number;
  entry_point_hex: string;
  has_ple1: boolean;
  ple1_safe_entry: boolean;
  size_9: number;
  size_7: number;
}

export interface PicoLoaderPackStatus {
  id: string;
  name: string;
  family: PicoLoaderFamily;
  recommended: boolean;
  experimental_warning: string | null;
  active: boolean;
  installed: boolean;
  bin_info: PicoLoaderBinaryInfo | null;
}

export interface PicoLoaderInventory {
  card_path: string;
  has_active_pico: boolean;
  active_pack_id: string | null;
  active_bin_info: PicoLoaderBinaryInfo | null;
  packs: PicoLoaderPackStatus[];
  warnings: string[];
}

export interface RgbColorDoc {
  r: number;
  g: number;
  b: number;
}

export interface UserProfile {
  uid8: string;
  displayName: string;
  avatarId: number;
  accentColor: RgbColorDoc;
  pinCombo: string;
  themeId: string;
  backdropFxId: string;
  languageOverride: number;
  exitComboKeys: number;
  isOwner: boolean;
}

export interface ProfilesManifest {
  schemaVersion: number;
  activeUid: string;
  showBootPicker: boolean;
  profiles: UserProfile[];
}

export interface ActiveSaveOwnerRecord {
  titleIdHex: string;
  ownerUid: string;
  sha256Hex: string;
}

export interface PendingSwapJournal {
  schemaVersion?: number;
  state: string;
  phase?: string;
  titleIdHex: string;
  mediaType?: number;
  fromUid: string;
  toUid: string;
  fileCount: number;
}

export interface QuarantinedSaveEntry {
  dirName: string;
  relPath: string;
  titleIdHex: string;
  timestamp: string;
  fileCount: number;
  totalBytes: number;
}

export interface ProfileInventoryItem {
  portrait?: import('./portableIdentity').Portrait | null;
  profile: UserProfile;
  playtime_entries: number;
  playtime?: { id: string; playCount: number; playMinutes: number }[];
  minutes_only?: boolean;
  nds_save_count: number;
  ctr_save_count: number;
  ctr_3ds_save_count: number;
  ctr_3ds_title_ids: string[];
}

export interface PendingQuarantineReconcileEntry {
  titleIdHex: string;
  assignedUid: string;
  sha256: string;
  quarantineDir: string;
}

export interface ProfilesInventory {
  card_path: string;
  manifest_exists: boolean;
  manifest: ProfilesManifest;
  items: ProfileInventoryItem[];
  ignored_apple_double_count: number;
  warnings: string[];
  active3dsOwners: ActiveSaveOwnerRecord[];
  pendingSwapJournal: PendingSwapJournal | null;
  quarantinedSaves: QuarantinedSaveEntry[];
  pendingQuarantineReconcile?: PendingQuarantineReconcileEntry[];
}

export type AuraUpdateState =
  | 'not_installed'
  | 'up_to_date'
  | 'update_available'
  | 'installed_unknown_local';

export type CfwUpdateState =
  | 'not_installed'
  | 'up_to_date'
  | 'update_available'
  | 'installed_offline';

export interface ThreeDsSoftwareStatus {
  aura_state: AuraUpdateState;
  aura_detail: string;
  aura_outdated_files: string[];
  aura_3dsx_matches: boolean | null;
  aura_cia_matches: boolean | null;
  aura_twl_bridge_matches: boolean | null;
  aura_home_menu_installed: boolean;
  luma_installed_version: string | null;
  luma_latest_version: string | null;
  godmode9_installed_version: string | null;
  godmode9_latest_version: string | null;
  cfw_state: CfwUpdateState;
  cfw_detail: string;
}

export interface SaveTransferReport {
  from_uid8: string;
  to_uid8: string;
  source_rel_path: string;
  dest_rel_path: string;
  bytes_transferred: number;
  sha256_hex: string;
  moved: boolean;
  previous_dest_archived: string | null;
}

export function isDsFlashcartTarget(target: DeviceTarget | null | undefined): boolean {
  return flashcartTargets.some(model => model === target);
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export function formatDuration(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds <= 0) return 'calculating…';
  if (seconds < 60) return `${Math.round(seconds)}s`;
  const mins = Math.floor(seconds / 60);
  const secs = Math.round(seconds % 60);
  if (mins < 60) return secs > 0 ? `${mins}m ${secs}s` : `${mins}m`;
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return remMins > 0 ? `${hrs}h ${remMins}m` : `${hrs}h`;
}
