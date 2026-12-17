import type {
  BackupMode,
  BackupReport,
  CardInventory,
  CardReport,
  ConfigSaveReport,
  ConsoleCheckInput,
  ConsoleModel,
  ExecutionReport,
  MigrationPhaseId,
  MigrationPlan,
  PackBundle,
  Region,
  ResolvedArtifact,
  ShellFamily,
  SwitcherConfig,
  SwitcherStatus,
  CatalogShellSpec,
  UpstreamCheckResult,
  VolumeInfo,
} from './types';

export const MOCK_VOLUMES: VolumeInfo[] = [
  {
    name: 'N3DS', media_kind: 'sd',
    path: '/Volumes/N3DS-MOCK',
    total_bytes: 62277025792,
    available_bytes: 31138512896,
    is_removable: true,
    has_3ds_markers: true,
    detected_target: 'nintendo_3ds',
  },
  ...([
    ['PICO', 'dspico_sd', 32, 18, 'sd'],
    ['UNTITLED', 'unknown', 32, 32, 'sd'],
    ['RPI-RP2', 'dspico_uf2', 0, 0, 'usb_bootloader'],
    ['ARCHIVE', 'unknown', 16, 7, 'usb_reader'],
    ['EXTERNAL', 'unknown', 3726, 950, 'external_drive'],
  ] as const).map(([name, detected_target, total, free, media_kind]) => ({
    name, media_kind, setup_eligible: name === 'UNTITLED', path: `/Volumes/${name}-MOCK`, detected_target,
    total_bytes: total * 2 ** 30, available_bytes: free * 2 ** 30,
    is_removable: media_kind !== 'external_drive', has_3ds_markers: false,
  })),
];

export const MOCK_REPORT: CardReport = {
  is_empty: false,
  card_path: '/Volumes/N3DS-MOCK',
  target: 'nintendo_3ds',
  detected_target: 'nintendo_3ds',
  is_3ds_card: true,
  m3_has_sakura: false,
  m3_has_ysmenu: false,
  m3_has_pico: false,
  dspico_has_picoboot: false,
  dspico_has_loader: false,
  has_akmenu: false,
  is_uf2_bootloader: false,
  uf2_board_info: null,
  detected_kernels: [],
  detected_kernel_paths: [],
  cheat_db_rel_path: null,
  legacy_m3_dot0_saves: [],
  cfw: 'rei_nand',
  luma_version: null,
  godmode9_version: null,
  has_aura_3dsx: false,
  has_aura_cia_staged: false,
  has_aura_cia_installed: false,
  has_aura_twl_bridge: false,
  has_boot_firm: false,
  has_boot_3dsx: true,
  has_luma_config: false,
  luma_autoboot_emunand: false,
  has_boot9strap_files: false,
  has_godmode9: false,
  has_finalize_staged: false,
  has_finalize_script: false,
  has_nand_backup: false,
  has_a9lh_payload: true,
  has_menuhax_files: true,
  has_ctrbootmanager: true,
  has_reinand_files: true,
  has_emunand_split: true,
  likely_emunand_migrated: false,
  region: 'eur',
  model: 'new3ds',
  id0_folders: [
    {
      id0: 'a9def58231467d96fef0909d6ea9986d',
      id1s: ['0123456789abcdef0123456789abcdef'],
      size_bytes: 4200000,
      menuhax_extdata_paths: [
        'Nintendo 3DS/a9def58231467d96fef0909d6ea9986d/0123456789abcdef0123456789abcdef/extdata/00000000/00000098',
      ],
      likely_role: 'likely_sys_nand',
    },
    {
      id0: 'b99e56cebafd3b20234cf74e835d32d9',
      id1s: ['0123456789abcdef0123456789abcdef'],
      size_bytes: 28900000000,
      menuhax_extdata_paths: [],
      likely_role: 'likely_emu_nand',
    },
  ],
  homebrew_apps: [
    { name: 'FBI', rel_path: '3ds/FBI', category: 'other', note: 'Title manager (replace with latest CIA via Finalizing Setup)' },
    { name: 'EmuNAND9', rel_path: '3ds/EmuNAND9', category: 'legacy', note: 'Legacy 2016 EmuNAND tool (replaced by GodMode9)' },
    { name: 'sysUpdater', rel_path: '3ds/sysUpdater', category: 'legacy', note: 'Dangerous legacy firmware downgrader — do not run' },
    { name: 'GameYob', rel_path: '3ds/GameYob', category: 'other', note: 'Game Boy / Game Boy Color emulator' },
  ],
  installed_modern_titles: [],
  legacy_clutter: [
    { rel_path: 'ReiNand.dat', is_dir: false, size_bytes: 95832, reason: 'Legacy 2016 ReiNand CFW payload' },
    { rel_path: 'rei', is_dir: true, size_bytes: 1500000, reason: 'Legacy ReiNand firmware & patches folder' },
    { rel_path: 'updates', is_dir: true, size_bytes: 185000000, reason: 'Old 2016 firmware downgrade .cia cache — no longer needed' },
    { rel_path: '3ds Hax_2', is_dir: true, size_bytes: 32000000, reason: 'Duplicate backup copy of legacy 2016 homebrew apps' },
  ],
  recommended_track: 'needs_hardware_check',
  summary:
    'Legacy ReiNand + MenuHax setup detected (with arm9loaderhax.bin). Confirm whether the 3DS boots without the SD card to choose the safe upgrade path.',
  warnings: [
    'Legacy firmware downgraders (sysUpdater) are on this card — do not launch them on your 3DS.',
    "Both MenuHax and arm9loaderhax.bin were found. Run the 5-second 'boot without SD' check to confirm whether A9LH is installed.",
  ],
};

export const MOCK_PACK: PackBundle = {
  schema_version: 1,
  hardware: {
    id: 'nintendo_3ds',
    name: 'Nintendo 3DS Family',
    short_name: '3DS',
    manufacturer: 'Nintendo',
    summary: 'Nintendo 3DS / New 3DS / 2DS SD card supporting Soundhax, boot9strap, Luma3DS, and GodMode9.',
    topology: 'system_or_cart',
    detect_markers: ['Nintendo 3DS', 'boot.firm', 'ReiNand.dat', 'arm9loaderhax.bin'],
    safety_notices: [
      {
        id: 'n3ds_never_sysupdater',
        severity: 'critical',
        when: 'pre_install',
        title: 'Never run legacy sysUpdater tools',
        body: 'Legacy 2016 downgrade tools can brick your console. Modern Soundhax + boot9strap does not downgrade firmware.',
      },
    ],
  },
  stack: {
    id: 'luma3ds_b9s',
    name: 'boot9strap + Luma3DS',
    upstream_repo: 'LumaTeam/Luma3DS',
    summary: 'Modern permanent 3DS custom firmware stack.',
    required_loader_files: ['boot.firm', 'boot.3dsx', 'luma/payloads/GodMode9.firm'],
  },
  region_extdata: { eur: '00000098', usa: '0000008f', jpn: '00000082' },
  upstream_sources: [
    { id: 'luma3ds', name: 'Luma3DS', repo: 'LumaTeam/Luma3DS', kind: 'github_latest_release', asset_pattern: 'Luma3DS*.zip', notes: 'Provides boot.firm and boot.3dsx' },
    { id: 'boot9strap', name: 'boot9strap', repo: 'SciresM/boot9strap', kind: 'github_latest_release', asset_pattern: 'boot9strap-*.zip', notes: 'Provides boot9strap.firm and .sha' },
    { id: 'safeb9sinstaller', name: 'SafeB9SInstaller', repo: 'd0k3/SafeB9SInstaller', kind: 'github_latest_release', asset_pattern: 'SafeB9SInstaller-*.zip', notes: 'Provides SafeB9SInstaller.bin' },
    { id: 'otherapp', name: 'universal-otherapp', repo: 'TuxSH/universal-otherapp', kind: 'github_latest_release', asset_pattern: 'otherapp.bin', notes: 'Provides otherapp.bin' },
    { id: 'godmode9', name: 'GodMode9', repo: 'd0k3/GodMode9', kind: 'github_latest_release', asset_pattern: 'GodMode9-*.zip', notes: 'Provides GodMode9.firm and gm9/' },
    { id: 'finalize', name: 'hacks-guide/finalize', repo: 'hacks-guide/finalize', kind: 'github_latest_release', asset_pattern: 'finalize.romfs|x_finalize_helper.firm', notes: 'Provides finalize assets' },
    { id: 'soundhax', name: 'Soundhax', repo: 'nedwill/soundhax', kind: 'github_raw', asset_pattern: 'soundhax-{region}-{model}.m4a', notes: 'Audio exploit file' },
  ],
  workflows: [],
};

export function mockFetchUpstream(_region: Region, _model: ConsoleModel): UpstreamCheckResult {
  const mk = (id: string, version_tag: string, filename: string): ResolvedArtifact => ({
    id,
    version_tag,
    filename,
    sha256: 'mock000000000000000000000000000000000000000000000000000000000000',
    size_bytes: 262144,
    download_url: `https://github.com/mock/${filename}`,
  });
  return {
    artifacts: {
      luma3ds: mk('luma3ds', 'v13.5', 'Luma3DSv13.5.zip'),
      boot9strap: mk('boot9strap', '1.4', 'boot9strap-1.4.zip'),
      safeb9sinstaller: mk('safeb9sinstaller', 'v0.0.7', 'SafeB9SInstaller-20170605-122940.zip'),
      otherapp: mk('otherapp', 'v1.4.0', 'otherapp.bin'),
      godmode9: mk('godmode9', 'v2.1.1', 'GodMode9-v2.1.1.zip'),
      finalize: mk('finalize', 'v1.8.2', 'x_finalize_helper.firm'),
      finalize_romfs: mk('finalize_romfs', 'v1.8.2', 'finalize.romfs'),
      soundhax: mk('soundhax', 'master', 'soundhax-eur-n3ds.m4a'),
    },
    warnings: [],
  };
}

export function mockBuildPlan(
  phase: MigrationPhaseId,
  consoleCheck: ConsoleCheckInput,
  includeCleanup: boolean,
): MigrationPlan {
  if (phase === 'phase1_install_b9s') {
    if (consoleCheck.boot_without_sd !== 'boots_to_home_menu') {
      throw new Error("Complete the 5-second 'Boot without SD' check first.");
    }
    return {
      plan_id: 'mock-phase1-plan',
      phase,
      title: 'Phase 1: Install boot9strap + Luma3DS',
      summary: 'Clear MenuHax extdata and stage Soundhax, SafeB9SInstaller, boot9strap, and Luma3DS.',
      guide_url: 'https://3ds.hacks.guide/installing-boot9strap-(soundhax)',
      has_deletions: true,
      safety_notices: MOCK_PACK.hardware.safety_notices,
      console_steps: [
        'Safely eject the SD card from your Mac and insert it into your 3DS.',
        'Open Nintendo 3DS Sound and play <3 nedwill 2016.',
        'Enter the SafeB9SInstaller button prompt to install boot9strap.',
      ],
      notes: ['Legacy ReiNand files stay untouched during Phase 1.'],
      operations: [
        {
          op: 'delete_rel_path',
          rel_path: MOCK_REPORT.id0_folders[0].menuhax_extdata_paths[0],
          reason: 'Clear MenuHax HOME Menu extdata so SysNAND boots cleanly',
          is_menuhax_extdata: true,
        },
        { op: 'mkdir', rel_path: 'boot9strap' },
        {
          op: 'stage_artifact',
          artifact_id: 'soundhax',
          dest_rel: 'soundhax-eur-n3ds.m4a',
          expected_sha256: 'mock',
          size_bytes: 262144,
          description: 'Soundhax audio exploit (soundhax-eur-n3ds.m4a)',
        },
        {
          op: 'extract_archive_entry',
          artifact_id: 'luma3ds',
          archive_path: 'boot.firm',
          dest_rel: 'boot.firm',
          description: 'Luma3DS firmware (v13.5)',
        },
      ],
    };
  }
  return {
    plan_id: `mock-${phase}`,
    phase,
    title: phase === 'phase2_move_emu_nand' ? 'Phase 2: Move EmuNAND to SysNAND' : 'Phase 3: Finalize & Clean Up',
    summary: 'Mock plan for browser preview.',
    guide_url: 'https://3ds.hacks.guide/',
    has_deletions: includeCleanup && phase === 'phase3_finalize_and_cleanup',
    safety_notices: MOCK_PACK.hardware.safety_notices,
    console_steps: ['Follow the on-console prompt in GodMode9.'],
    notes: [],
    operations: [{ op: 'mkdir', rel_path: 'luma/payloads' }],
  };
}

export function mockBackup(resumed = false, mode: BackupMode = 'full'): BackupReport {
  const bytes = mode === 'essential' ? 240000000 : 29100000000;
  return {
    backup_dir: '/Users/demo/Backups/aura-lens-backup-mock',
    backup_mode: mode,
    files_copied: resumed ? 420 : 1420,
    files_verified: 1420,
    files_skipped: resumed ? 1000 : 0,
    files_total: 1420,
    bytes_copied: bytes,
    bytes_total: bytes,
    completed: true,
    resumed,
    manifest_path: '/Users/demo/Backups/aura-lens-backup-mock/backup-manifest.json',
    paused_reason: null,
  };
}

export function mockExecute(plan: MigrationPlan): ExecutionReport {
  return {
    plan_id: plan.plan_id,
    card_path: '/Volumes/N3DS-MOCK',
    journal_path: `/tmp/aura-lens-journal-${plan.plan_id}.json`,
    records: plan.operations.map((op) => ({
      label: op.op,
      status: op.op === 'delete_rel_path' ? 'deleted' : 'verified',
      dest_rel:
        'rel_path' in op
          ? op.rel_path
          : 'dest_rel' in op
            ? op.dest_rel
            : 'to_rel' in op
              ? op.to_rel
              : '/',
      verified_sha256: op.op === 'delete_rel_path' ? null : 'mocksha256',
      detail: 'Preview simulation completed',
    })),
    warnings: [],
  };
}

export function mockBrowseCard(cardPath: string): CardInventory {
  return {
    card_path: cardPath,
    installed_3ds_title_count: 38,
    truncated: false,
    games: [
      {
        name: 'Animal Crossing - New Leaf',
        filename: 'Animal Crossing - New Leaf (Europe).3ds',
        rel_path: '3ds/Animal Crossing - New Leaf (Europe).3ds',
        platform: '3DS',
        format: '.3ds',
        size_bytes: 855282176,
        internal_title: null,
        has_save: false,
        save_rel_path: null,
      },
      {
        name: 'Mario Kart DS',
        filename: 'MarioKartDS.nds',
        rel_path: 'Games/MarioKartDS.nds',
        platform: 'NDS',
        format: '.nds',
        size_bytes: 33554432,
        internal_title: 'MARIO KART [AMCE]',
        has_save: true,
        save_rel_path: 'Games/MarioKartDS.sav',
      },
    ],
    homebrew: [
      {
        name: 'GodMode9.firm',
        rel_path: 'luma/payloads/GodMode9.firm',
        kind: 'firm_payload',
        category: 'modern',
        size_bytes: 726528,
        note: 'Luma3DS chainloader payload (.firm)',
      },
      {
        name: 'GameYob',
        rel_path: '3ds/GameYob',
        kind: '3ds_app',
        category: 'other',
        size_bytes: 1400000,
        note: 'Game Boy / Game Boy Color emulator',
      },
    ],
    extras: [
      {
        name: '261214_123456_sysnand_000.bin',
        rel_path: 'gm9/backups/261214_123456_sysnand_000.bin',
        kind: 'nand_backup',
        size_bytes: 1979711488,
        detail: 'GodMode9 NAND / essential backup',
      },
      {
        name: '3DS Camera Photos & Screenshots',
        rel_path: 'DCIM',
        kind: 'media',
        size_bytes: 42000000,
        detail: '24 photos in /DCIM',
      },
    ],
    configs: [
      {
        rel_path: 'luma/config.ini',
        title: 'Luma3DS Configuration',
        kind: 'luma_ini',
        size_bytes: 7231,
        summary: 'Luma3DS settings (2 quick toggles)',
        settings: [
          {
            key: 'autoboot_emunand',
            label: 'Autoboot EmuNAND',
            description: 'Off (0) boots directly into SysNAND (recommended). On (1) boots EmuNAND.',
            kind: { type: 'boolean' },
            value: '0',
          },
          {
            key: 'show_nand',
            label: 'Show NAND or user string in System Settings',
            description: "Prefixes System Settings firmware version with 'Sys' or 'Emu'.",
            kind: { type: 'boolean' },
            value: '1',
          },
        ],
      },
    ],
  };
}

export function mockReadConfig(relPath: string): string {
  if (relPath.toLowerCase().includes('luma')) {
    return '[boot]\nautoboot_emunand = 0\nshow_nand = 1\nenable_game_patching = 0\n';
  }
  return '[YSMENU]\nDMA=true\nCHEAT=false\n';
}

export function mockSaveConfig(relPath: string, content: string): ConfigSaveReport {
  return {
    rel_path: relPath,
    verified_sha256: 'mocksha256',
    backup_path: '/tmp/config-backup-mock',
    size_bytes: content.length,
  };
}

export function mockShellCatalog(target: string): CatalogShellSpec[] {
  return [
    {
      id: 'aura_lite',
      name: 'Aura Lite',
      family: 'aura_lite',
      tagline: 'Aura 2.0 kinetic touch UI + 3DS HOME features',
      description: 'Built from local aura-lite workspace.',
      default_version_hint: '1.0.0',
      runtime_dirs: ['_pico'],
      source_kind: 'local_build',
      compatible: true,
      incompatibility_reason: null,
      is_brick_risk: false,
    },
    {
      id: 'pico_launcher',
      name: 'Pico-Launcher',
      family: 'pico_launcher',
      tagline: 'Official LNH Team Material UI menu + Pico-Loader',
      description: 'Upstream LNH-team/pico-launcher release.',
      default_version_hint: 'latest',
      runtime_dirs: ['_pico'],
      source_kind: 'community_online',
      compatible: true,
      incompatibility_reason: null,
      is_brick_risk: false,
    },
    {
      id: 'akmenu_next',
      name: 'AKMenu-Next',
      family: 'akmenu_next',
      tagline: 'Wood R4 / AKAIO menu powered by Pico-Loader',
      description: `Upstream AKMenu-Next flashcart package (${target}).`,
      default_version_hint: 'latest',
      runtime_dirs: ['_nds/akmenunext', '_pico'],
      source_kind: 'community_online',
      compatible: true,
      incompatibility_reason: null,
      is_brick_risk: false,
    },
  ];
}

export function mockInspectSwitcher(cardPath: string): SwitcherStatus {
  const config: SwitcherConfig = {
    schema_version: 1,
    default_id: 'aura-lite',
    menu_hotkey: 'SELECT',
    autoboot_mode: 'instant',
    countdown_sec: 2,
    remember_last: false,
    last_booted_id: null,
    shells: [
      {
        id: 'aura-lite',
        name: 'Aura Lite',
        version: '1.0.0',
        family: 'aura_lite',
        nds_path: '/_switcher/shells/aura-lite/boot.nds',
        loader_dir: '/_pico',
        hotkey: 'A',
        enabled: true,
        notes: 'Mock shell entry',
        installed_at: null,
      },
    ],
  };
  return {
    card_path: cardPath,
    target: 'dspico_sd',
    boot_entry_rel_path: '_picoboot.nds',
    switcher_installed: true,
    switcher_size_bytes: 150000,
    has_pico_loader_runtime: true,
    has_existing_non_switcher_boot: false,
    config,
    shells: config.shells.map((entry) => ({
      entry,
      file_exists: true,
      file_size_bytes: 678000,
      is_default: entry.id === config.default_id,
    })),
    warnings: [],
  };
}
