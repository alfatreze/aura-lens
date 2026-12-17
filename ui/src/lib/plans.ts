import {
  formatBytes,
  type AuraUpdateState,
  type CardReport,
  type DeviceTarget,
  type MigrationPhaseId,
  type ThreeDsSoftwareStatus,
} from './types';

export type StepKind = 'backup' | 'console_check' | 'stage_phase' | 'console_action';

export interface GuidedStep {
  id: string;
  kind: StepKind;
  title: string;
  shortLabel: string;
  subtitle: string;
  phase?: MigrationPhaseId;
  includeCleanup?: boolean;
}

export interface PlanFeature {
  title: string;
  detail: string;
}

export interface PlanCapability {
  label: string;
  status: 'yes' | 'partial' | 'no';
}

export type HardwareCategory = 'modern' | 'r4_clones' | 'classic' | '3ds';

export interface HardwareSetupOption {
  target: DeviceTarget;
  category: HardwareCategory;
  title: string;
  subtitle: string;
  badge: string;
  previewImage: string;
  labelDomains: string[];
  visualCues: string[];
  sdRequirement: string;
  safetyWarning?: string;
  highlights: string[];
  actionLabel: string;
}

export interface ManualAlternativeNote {
  title: string;
  summary: string;
  whenToConsider: string;
}

export interface ProposedPlan {
  id: string;
  title: string;
  subtitle: string;
  recommended: boolean;
  isUpToDate?: boolean;
  updateAvailable?: boolean;
  statusBadge?: string;
  ctaLabel?: string;
  isAuraSignature?: boolean;
  signatureBadge?: string;
  auraAction?: 'stage_aura_3ds' | 'open_switcher_aura_lite' | 'open_push_3ds';
  kernelKey?: string;
  isInstalled?: boolean;
  isSwitch?: boolean;
  estimatedTime: string;
  sdSwaps: string;
  previewImage: string;
  previewCaption: string;
  bestFor: string;
  uiStyle: string;
  sdSupport: string;
  keyStrength: string;
  tradeoffSummary: string;
  capabilities: PlanCapability[];
  features: PlanFeature[];
  whatsInstalled: string[];
  pros: string[];
  cons: string[];
  steps: GuidedStep[];
}

export interface CardIssue {
  id: string;
  severity: 'danger' | 'warn' | 'info';
  title: string;
  detail: string;
}

export interface TargetSafetyNotice {
  severity: 'danger' | 'warn' | 'info';
  title: string;
  body: string;
}

export const HARDWARE_SETUP_OPTIONS: HardwareSetupOption[] = [
  {
    target: 'dspico_sd',
    category: 'modern',
    title: 'DSpico (microSD Card)',
    subtitle: 'Open-source RP2040 DSpico flashcart microSD stack with native Pico-Loader runtime.',
    badge: '2 kernels',
    previewImage: '/previews/hw-dspico.svg',
    labelDomains: ['lnh-team.org', 'DSpico'],
    visualCues: [
      'Visible RP2040 chip & USB-C/Micro-USB port on top edge',
      'Open-source LNH Team cartridge shell or bare PCB',
    ],
    sdRequirement: 'FAT32 microSD (32 KB cluster size, up to 2 TB)',
    highlights: ['Pico-Launcher', 'AKMenu-Next (DSi)', 'AP & Save DB'],
    actionLabel: 'Confirm & open DSpico SD options',
  },
  {
    target: 'dspico_uf2',
    category: 'modern',
    title: 'DSpico Firmware (USB UF2)',
    subtitle: 'Flash DSpico Hybrid, Devkit (Panda), or custom local .uf2 (e.g. WRFUxxed) over USB.',
    badge: '3 UF2 modes',
    previewImage: '/previews/hw-dspico-uf2.svg',
    labelDomains: ['RPI-RP2', 'DSpico USB'],
    visualCues: [
      'Appears as removable RPI-RP2 volume on your Mac when plugged via USB',
      'Insert USB without microSD (or hold BOOTSEL) to enter bootloader',
    ],
    sdRequirement: 'Internal RP2040 flash (auto-ejects when complete)',
    safetyWarning: 'Hybrid FW targets DS, DS Lite & modded DSi/3DS. Unmodded stock DSi/3DS needs a self-built WRFUxxed .uf2 via Custom Local UF2.',
    highlights: ['Hybrid FW', 'Devkit (Panda)', 'Custom Local .uf2'],
    actionLabel: 'Confirm & open USB UF2 options',
  },
  {
    target: 'ace3ds_r4ils',
    category: 'r4_clones',
    title: 'Ace3DS+ / Ace3DS X / R4iLS',
    subtitle: 'Most common modern budget carts and unlabeled 208/500-in-1 red-PCB carts.',
    badge: '3 kernels',
    previewImage: '/previews/hw-ace3ds-r4ils.svg',
    labelDomains: ['r4isdhc.hk 2020+', 'r4isdhc.com.cn', 'ace3ds.com', 'XXX-in-1'],
    visualCues: [
      'Distinct red PCB visible behind the gold cartridge pins',
      'Often labeled "2020–2026" on r4isdhc.hk or has a 3DS/DS toggle switch (Ace3DS X)',
    ],
    sdRequirement: 'FAT32 microSD (32 KB cluster size recommended)',
    safetyWarning: 'Do not install YSMenu on Ace3DS+ / R4iLS — use Ace Wood R4 1.62, AKMenu-Next, or Pico-Launcher.',
    highlights: ['Ace Wood R4 1.62', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open Ace3DS+ options',
  },
  {
    target: 'dstti_demon',
    category: 'r4_clones',
    title: 'DSTTi DEMON (r4isdhc.com / Timebomb)',
    subtitle: 'Popular Gold Pro, RTS Lite & Dual-Core 2014+ carts using padded R4.dat.',
    badge: '4 kernels',
    previewImage: '/previews/hw-dstti-demon.svg',
    labelDomains: ['r4isdhc.com 2014+', 'r4i-sdhc.com', 'r4i-gold.eu', 'DEMON'],
    visualCues: [
      'Gold, White, or Silver shell stamped with a year ribbon (2014–2025)',
      'URL ends in r4isdhc.com (NO .hk/.cn) or r4i-sdhc.com',
    ],
    sdRequirement: 'FAT32 microSD (none of our packages have timebombs)',
    highlights: ['R4iMenu 4.3 / 1.87b', 'YSMenu 7.06', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open DEMON options',
  },
  {
    target: 'm3ds_real',
    category: 'classic',
    title: 'M3 DS Real / M3i Zero (non-G003)',
    subtitle: 'Original M3 DS Real, non-GMP-Z003 M3i Zero, iTouchDS, and r4rts.com carts.',
    badge: '4 kernels',
    previewImage: '/previews/hw-m3ds-real.svg',
    labelDomains: ['m3adapter.com', 'itouchds.com', 'r4rts.com'],
    visualCues: [
      'Black Slot-1 shell with "M3 DS Real" or "iTouchDS" label and side microSD slot',
      'For M3i Zero, check pins/back: NOT stamped "GMP-Z003"',
    ],
    sdRequirement: 'FAT32 microSD (Sakura ≤32 GB SDHC; YSMenu/AKMenu/Pico 64 GB+)',
    highlights: ['Sakura + YSMenu (RTS)', 'YSMenu 7.06', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open M3DS Real options',
  },
  {
    target: 'm3i_zero_g003',
    category: 'classic',
    title: 'M3i Zero [GMP-Z003]',
    subtitle: 'Later-revision M3i Zero using an onboard flash cable & GMP-Z003 ASIC.',
    badge: '3 kernels',
    previewImage: '/previews/hw-m3i-zero-g003.svg',
    labelDomains: ['m3adapter.com', 'GMP-Z003'],
    visualCues: [
      'Black M3i Zero shell with side micro-USB power/flash port',
      'Stamped "GMP-Z003" on the PCB above the gold contacts',
    ],
    sdRequirement: 'FAT32 microSD (Sakura ≤32 GB; Pico/AKMenu 64 GB+)',
    safetyWarning: 'GMP-Z003 does not run standard M3 YSMenu — use Sakura + Pico-Launcher, AKMenu-Next, or Pico-Launcher G003.',
    highlights: ['Sakura + Pico', 'AKMenu-Next', 'Pico-Launcher G003'],
    actionLabel: 'Confirm & open GMP-Z003 options',
  },
  {
    target: 'r4ids_cn',
    category: 'classic',
    title: 'R4i Gold 3DS RTS / Plus (r4ids.cn)',
    subtitle: 'Gold-standard Acekard-based cart running official Wood R4 1.64 with RTS & ntrboot switch.',
    badge: '3 kernels',
    previewImage: '/previews/hw-r4ids-cn.svg',
    labelDomains: ['r4ids.cn', 'r4ultra.com'],
    visualCues: [
      'Dark matte shell with gold "R4i GOLD 3DS" label printed with r4ids.cn',
      'Plus revision contains an internal N/D switch for ntrboot inside shell',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    safetyWarning: 'Never install YSMenu on r4ids.cn carts (brick risk) — use Wood R4 1.64, AKMenu-Next, or Pico-Launcher.',
    highlights: ['Official Wood R4 1.64', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open r4ids.cn options',
  },
  {
    target: 'dstti_clone',
    category: 'r4_clones',
    title: 'DSTT / DSTTi & Clones',
    subtitle: 'Classic Top-Toy DSTT/i cartridges and TTMenu-booting clones using ttmenu.dat.',
    badge: '3 kernels',
    previewImage: '/previews/hw-dstti-clone.svg',
    labelDomains: ['ndstt.com', 'dstti', 'ttmenu.dat'],
    visualCues: [
      'Ivory/white shell with blue "DSTT" or "DSTTi" emblem',
      'Boots directly from ttmenu.dat rather than R4.dat',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    highlights: ['YSMenu 7.06', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open DSTTi options',
  },
  {
    target: 'acekard2i',
    category: 'classic',
    title: 'Acekard 2 / 2.1 / 2i',
    subtitle: 'Beloved genuine Acekard carts powered by Normmatt’s AKAIO 1.9.0.',
    badge: '2 kernels',
    previewImage: '/previews/hw-acekard-2i.svg',
    labelDomains: ['acekard.com', 'ak2', 'ak2i'],
    visualCues: [
      'Matte-black shell with spring/no-spring microSD slot & green Acekard sticker',
      'Authentic acekard.com hardware (not a purple/screw R4iTT clone)',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    safetyWarning: 'Do not run YSMenu on genuine Acekard 2/2i — use AKAIO 1.9.0 or Pico-Launcher AK2.',
    highlights: ['AKAIO 1.9.0', 'Pico-Launcher AK2'],
    actionLabel: 'Confirm & open Acekard options',
  },
  {
    target: 'bl2ck_clone',
    category: 'r4_clones',
    title: 'BL2CK Clones (R4iTT / r4igold.cc)',
    subtitle: 'Acekard/R4iTT hardware clones requiring the brick-safe BL2CK OS kernel.',
    badge: '3 kernels',
    previewImage: '/previews/hw-bl2ck-clone.svg',
    labelDomains: ['r4itt.net', 'r4igold.cc 3DS', 'r4i-sdhc.com (pre-2013)'],
    visualCues: [
      'Purple, black, or gold shells often printed r4itt.net or r4igold.cc',
      'Critical: YSMenu permanently bricks these carts',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    safetyWarning: 'CRITICAL BRICK RISK: NEVER install YSMenu on a BL2CK cart! Always use BL2CK 1.31.0, AKMenu-Next, or Pico-Launcher.',
    highlights: ['BL2CK 1.31.0', 'AKMenu-Next', 'Pico-Launcher'],
    actionLabel: 'Confirm & open BL2CK options',
  },
  {
    target: 'r4_original',
    category: 'classic',
    title: 'Original R4 / M3 Simply',
    subtitle: '2006–2007 non-SDHC R4 Revolution & M3 Simply carts (2 GB card maximum).',
    badge: '3 kernels',
    previewImage: '/previews/hw-r4-original.svg',
    labelDomains: ['r4ds.com', 'm3adapter.com (Simply)'],
    visualCues: [
      'Matte dark-grey shell labeled "R4 Revolution for DS" with NO "SDHC" badge',
      'Hardware cannot physically read 4 GB+ SDHC/SDXC cards',
    ],
    sdRequirement: 'Standard non-SDHC microSD (2 GB or smaller ONLY)',
    safetyWarning: '2 GB maximum microSD limit — SDHC (4 GB+) cards will freeze on the Loading screen.',
    highlights: ['Wood R4 1.62', 'AKMenu-Next', 'Pico-Launcher R4'],
    actionLabel: 'Confirm & open Original R4 options',
  },
  {
    target: 'supercard_dsone',
    category: 'classic',
    title: 'SuperCard DSONE SDHC / DSONEi',
    subtitle: 'Classic white SuperCard carts running Evolution OS SP6 (with 4-slot RTS).',
    badge: '4 kernels',
    previewImage: '/previews/hw-supercard-dsone.svg',
    labelDomains: ['supercard.sc (DSONE)'],
    visualCues: [
      'White or silver shell with metallic blue "DSONE SDHC" or "DSONEi" label',
      'Note: carts with faulty PSRAM can fall back to YSMenu, AKMenu-Next, or Pico-Launcher',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    highlights: ['Evolution OS SP6 (RTS)', 'AKMenu-Next', 'YSMenu 7.06', 'Pico-Launcher'],
    actionLabel: 'Confirm & open DSONE options',
  },
  {
    target: 'supercard_dstwo',
    category: 'classic',
    title: 'SuperCard DSTWO / DSTWO+',
    subtitle: 'Flagship flashcart with an onboard MIPS CPU for GBA/SNES emulation & in-game RTS.',
    badge: '1 kernel',
    previewImage: '/previews/hw-supercard-dstwo.svg',
    labelDomains: ['supercard.sc (DSTWO)'],
    visualCues: [
      'Matte-black shell labeled "DSTWO" (slightly warmer in-use due to onboard CPU)',
      'Runs Evolution OS 1.14 with /_dstwoplug emulator plugins',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    safetyWarning: 'DSTWO requires Evolution OS 1.14 — never flash YSMenu onto DSTWO.',
    highlights: ['Evolution OS 1.14', 'RTS & Slow-Mo', 'GBA / SNES Plugins'],
    actionLabel: 'Confirm & open DSTWO options',
  },
  {
    target: 'ezflash_parallel',
    category: 'modern',
    title: 'EZ-Flash Parallel',
    subtitle: '2024 translucent smoked-grey flashcart — ensure Kernel 1.06+ or use AKMenu-Next.',
    badge: '1+ kernel',
    previewImage: '/previews/hw-ezflash-parallel.svg',
    labelDomains: ['ezflash.cn', 'EZ-Flash Parallel'],
    visualCues: [
      'Translucent smoked-grey shell with bright orange/white EZ-FLASH PARALLEL label',
      'Side-flush microSD slot; visible PCB beneath smoky plastic',
    ],
    sdRequirement: 'FAT32 microSD up to 128 GB+',
    safetyWarning: 'CRITICAL: Stock kernels older than v1.06 can brick when saving in certain games. Upgrade stock kernel to 1.06+ or use AKMenu-Next + Pico-Loader.',
    highlights: ['AKMenu-Next + Pico', 'Save-Bug Safe', 'Wood UI'],
    actionLabel: 'Confirm & open EZ-Flash options',
  },
  {
    target: 'cyclods_edge',
    category: 'classic',
    title: 'CycloDS Evolution / EDGE',
    subtitle: 'Rare classic carts pairing Stock OS 2.3 with AKMenu-Next + nds-bootstrap for late games.',
    badge: '1 hybrid setup',
    previewImage: '/previews/hw-cyclods-edge.svg',
    labelDomains: ['cyclopsds.com', 'edge-ds.cn'],
    visualCues: [
      'Black or white shell with metallic CycloDS emblem or red-triangle EDGE logo',
      'EDGE launches AKMenu-Next via BOOT.NDS; CycloDS autoboots boot.nds',
    ],
    sdRequirement: 'FAT32 microSD up to 32 GB SDHC recommended',
    highlights: ['Stock OS 2.3', 'AKMenu-Next', 'nds-bootstrap'],
    actionLabel: 'Confirm & open CycloDS / EDGE options',
  },
  {
    target: 'stargate3ds',
    category: 'classic',
    title: 'Stargate 3DS',
    subtitle: 'Dual-mode 3DS/DS flashcart with two physical front toggle buttons & built-in ntrboot.',
    badge: '1 kernel',
    previewImage: '/previews/hw-stargate-3ds.svg',
    labelDomains: ['stargate-3ds.com'],
    visualCues: [
      'Matte-black shell with two tactile micro-switch buttons on the lower front face',
      'Switch toggle controls .3ds vs DS mode; built-in ntrboot support',
    ],
    sdRequirement: 'FAT32 microSD (required for DS homebrew)',
    highlights: ['DS-Mode Kernel 1.0', 'Built-in ntrboot', 'CFW Launcher CIA'],
    actionLabel: 'Confirm & open Stargate 3DS options',
  },
  {
    target: 'nintendo_3ds',
    category: '3ds',
    title: 'Nintendo 3DS / New 3DS / 2DS',
    subtitle: 'Upgrade ReiNand/MenuHax to boot9strap + Luma3DS v13.5, move EmuNAND, or prep fresh SD.',
    badge: 'CFW & updates',
    previewImage: '/previews/hw-nintendo-3ds.svg',
    labelDomains: ['Nintendo 3DS', 'Luma3DS', 'ReiNand', 'boot.firm'],
    visualCues: [
      'Full-size SD (Old 3DS/2DS) or microSD from backplate (New 3DS/2DS XL)',
      'Normally contains a /Nintendo 3DS folder',
    ],
    sdRequirement: 'FAT32 SD/microSD (64 KB cluster for 64 GB+)',
    highlights: ['Luma3DS v13.5', 'boot9strap 1.4', 'GodMode9', 'Finalizing Setup'],
    actionLabel: 'Confirm & open 3DS options',
  },
];

export function hardwareOptionForTarget(target: DeviceTarget): HardwareSetupOption | null {
  return HARDWARE_SETUP_OPTIONS.find((opt) => opt.target === target) ?? null;
}

export function safetyNoticeForTarget(target: DeviceTarget): TargetSafetyNotice | null {
  switch (target) {
    case 'bl2ck_clone':
      return {
        severity: 'danger',
        title: 'Brick Prevention: Never install YSMenu on BL2CK carts',
        body: 'BL2CK hardware clones are permanently bricked by YSMenu. Only install BL2CK 1.31.0, AKMenu-Next, or Pico-Launcher (all options shown below are brick-safe).',
      };
    case 'r4ids_cn':
    case 'ace3ds_r4ils':
    case 'acekard2i':
    case 'supercard_dstwo':
    case 'm3i_zero_g003':
      return {
        severity: 'warn',
        title: 'YSMenu blocked for hardware safety',
        body: 'This cartridge family is incompatible with RetroGameFan YSMenu and can be damaged by it. Only verified safe kernels for this hardware are shown below.',
      };
    case 'ezflash_parallel':
      return {
        severity: 'danger',
        title: 'EZ-Flash Parallel Brick Bug Advisory',
        body: 'Do not run stock kernels below v1.06 (they contain a save-patch brick bug). AKMenu-Next + Pico-Loader bypasses the buggy stock loader safely.',
      };
    case 'r4_original':
      return {
        severity: 'warn',
        title: '2 GB Non-SDHC MicroSD Limit',
        body: 'Original R4 / M3 Simply hardware cannot read SDHC cards (4 GB or larger). Make sure you are using a standard 2 GB or smaller microSD.',
      };
    default:
      return null;
  }
}

export function manualAlternativesForTarget(target: DeviceTarget): ManualAlternativeNote[] {
  if (
    target === 'm3ds_real' ||
    target === 'dspico_sd' ||
    target === 'ace3ds_r4ils' ||
    target === 'dstti_demon' ||
    target === 'dstti_clone' ||
    target === 'r4ids_cn' ||
    target === 'm3i_zero_g003'
  ) {
    return [
      {
        title: 'TWiLight Menu++ (Manual .7z)',
        summary: 'DSi/3DS-style frontend bundling GBARunner2, GameYob, and retro emulators via nds-bootstrap / Pico-Loader.',
        whenToConsider: 'Download TWiLightMenu-Flashcard.7z (~41 MB) from DS-Homebrew/TWiLightMenu if you want built-in emulators alongside your DS library.',
      },
    ];
  }
  if (target === 'dspico_uf2') {
    return [
      {
        title: 'Building a Custom WRFUxxed .uf2',
        summary: 'Bypasses stock DSi/3DS flashcart blocklists using the WRFU Tester v0.60 exploit.',
        whenToConsider: 'Build your own DSpico_wrfuxxed.uf2 locally, then select "Flash Custom Local .uf2" above to validate and flash it onto RPI-RP2.',
      },
    ];
  }
  return [];
}

export function summarizeCardIssues(report: CardReport): CardIssue[] {
  const issues: CardIssue[] = [];

  if (report.target === 'nintendo_3ds' && report.is_3ds_card) {
    // Detailed 3DS diagnostics below
  } else if (report.target === 'nintendo_3ds') {
    issues.push({
      id: 'n3ds-fresh-sd',
      severity: 'info',
      title: 'Fresh / non-3DS SD card selected for Nintendo 3DS',
      detail:
        'You can stage Luma3DS + GodMode9 onto this card now for an already-modded 3DS, or boot your 3DS once with the card inserted first to create /Nintendo 3DS.',
    });
    return issues;
  } else if (report.target === 'dspico_uf2') {
    issues.push({
      id: 'dspico-uf2-mode',
      severity: 'info',
      title: 'RP2040 BOOTSEL mode (RPI-RP2) detected',
      detail: report.uf2_board_info
        ? `Bootloader info: ${report.uf2_board_info}. Pick Hybrid, Devkit (Panda), or Custom Local .uf2 below.`
        : 'Ready to flash a validated .uf2 binary onto RPI-RP2.',
    });
    return issues;
  } else if (report.target === 'unknown') {
    issues.push({
      id: 'not-recognized',
      severity: 'warn',
      title: 'No 3DS or flashcart kernel auto-detected',
      detail:
        'Pick your flashcart below to inspect its photo/visual cues first, then choose from all safe setup options.',
    });
    return issues;
  } else {
    if (report.detected_kernels.length > 0) {
      issues.push({
        id: 'active-kernels',
        severity: 'info',
        title: `Active kernel${report.detected_kernels.length > 1 ? 's' : ''} found: ${report.detected_kernels.join(', ')}`,
        detail:
          'You can update the current kernel or switch cleanly to any other supported option below. Old kernel files are quarantined for rollback; ROMs, saves & BIOS stay safe.',
      });
    } else {
      issues.push({
        id: 'clean-flashcart-sd',
        severity: 'info',
        title: 'Ready for initial flashcart kernel installation',
        detail:
          'No conflicting kernel files were found. Existing user folders (such as /3ds or /Games) stay untouched.',
      });
    }
    if (report.cheat_db_rel_path) {
      issues.push({
        id: 'cheat-db-found',
        severity: 'info',
        title: `Cheat database found at /${report.cheat_db_rel_path}`,
        detail: 'Automatically copied to the new kernel’s cheat folder if you switch kernels.',
      });
    }
    if (report.legacy_m3_dot0_saves.length > 0) {
      issues.push({
        id: 'm3-dot0-saves',
        severity: 'info',
        title: `${report.legacy_m3_dot0_saves.length} legacy M3 .0 save(s) detected`,
        detail: 'Migrating to YSMenu, AKMenu-Next, or Pico-Launcher automatically creates .sav copies while keeping your .0 backups.',
      });
    }
    if (report.target === 'm3ds_real' && report.m3_has_sakura && !report.m3_has_ysmenu && !report.has_akmenu && !report.m3_has_pico) {
      issues.push({
        id: 'm3-sakura-only',
        severity: 'warn',
        title: 'Stock M3 Sakura lacks post-2011 game patches',
        detail: 'Many post-2011 DS releases white-screen on Sakura alone; dual-booting YSMenu or switching to AKMenu-Next / Pico-Launcher fixes them.',
      });
    }
    return issues;
  }

  if (report.cfw !== 'luma3ds') {
    issues.push({
      id: 'legacy-cfw',
      severity: 'warn',
      title:
        report.cfw === 'rei_nand'
          ? 'Outdated 2016 ReiNand + MenuHax stack'
          : report.cfw === 'arm9_loader_hax'
            ? 'Legacy arm9loaderhax (A9LH) payload'
            : report.cfw === 'menu_hax_only'
              ? 'Legacy 2016 MenuHax setup'
              : 'Stock / unmodded 3DS card',
      detail:
        report.cfw === 'arm9_loader_hax'
          ? 'A9LH is obsolete and replaced by boot9strap + Luma3DS.'
          : 'ReiNand, CtrBootManager, and MenuHax are ~10 years out of date and replaced by boot9strap + Luma3DS.',
    });
  } else {
    issues.push({
      id: 'luma-present',
      severity: 'info',
      title: `Luma3DS${report.luma_version ? ` v${report.luma_version}` : ''} is installed`,
      detail: report.has_luma_config
        ? 'Luma3DS configuration exists on the SD card.'
        : 'Luma3DS boot.firm is staged, waiting for initial console boot configuration.',
    });
  }

  if (report.cfw === 'luma3ds' && report.luma_autoboot_emunand) {
    issues.push({
      id: 'luma-autoboot-emunand',
      severity: 'warn',
      title: 'Luma3DS is still set to Autoboot EmuNAND',
      detail:
        "Hold (Select) while powering on your 3DS, uncheck 'Autoboot EmuNAND', keep 'Show NAND or user string in System Settings' checked, and press (Start) so System Settings shows 'Sys' instead of 'Emu'.",
    });
  }

  if (report.has_emunand_split) {
    if (report.likely_emunand_migrated) {
      issues.push({
        id: 'emunand-leftover-id0',
        severity: 'info',
        title: `Extra Nintendo 3DS ID0 folder remaining (${report.id0_folders.length} folders)`,
        detail:
          'After Restore SysNAND (safe), your games run from the large ID0 folder on SysNAND while the tiny pre-migration SysNAND folder sits unused. It is harmless to keep; once confirmed working, you can archive it or use GodMode9 SD format menu to reclaim hidden partition space.',
      });
    } else {
      issues.push({
        id: 'emunand-split',
        severity: 'warn',
        title: `Unlinked EmuNAND split (${report.id0_folders.length} Nintendo 3DS folders)`,
        detail:
          'Your games and saves live in a separate EmuNAND environment from SysNAND, wasting space and complicating system updates.',
      });
    }
  }

  if (report.has_a9lh_payload && (report.has_menuhax_files || report.has_reinand_files)) {
    issues.push({
      id: 'a9lh-ambiguity',
      severity: 'info',
      title: 'Needs 5-second console boot check',
      detail:
        'Both MenuHax and arm9loaderhax.bin exist on the card. Checking whether the 3DS boots without the SD card confirms the safe path.',
    });
  }

  const hasSysUpdater = report.homebrew_apps.some((a) =>
    ['sysupdater', 'safesysupdater', 'sysupdater-julian20'].includes(a.name.toLowerCase()),
  );
  if (hasSysUpdater) {
    issues.push({
      id: 'sysupdater-danger',
      severity: 'danger',
      title: 'Legacy firmware downgraders found in /3ds',
      detail:
        'Do not run sysUpdater or SafeSysUpdater on your 3DS — they can brick the console. Phase 3 Clean Up can safely quarantine and remove them.',
    });
  }

  if (report.legacy_clutter.length > 0) {
    const total = report.legacy_clutter.reduce((acc, item) => acc + item.size_bytes, 0);
    issues.push({
      id: 'legacy-clutter',
      severity: 'info',
      title: `${report.legacy_clutter.length} legacy 2016 clutter items (${formatBytes(total)})`,
      detail: 'Obsolete downgrade tools, staging files, and legacy 2016 folders can be safely quarantined and cleaned up.',
    });
  }

  const hasUniversalUpdater =
    report.homebrew_apps.some((a) => a.name.toLowerCase() === 'universal-updater') ||
    report.installed_modern_titles.includes('Universal-Updater');
  if (report.cfw === 'luma3ds' && (!hasUniversalUpdater || !report.has_godmode9)) {
    issues.push({
      id: 'missing-modern-apps',
      severity: 'warn',
      title: report.has_finalize_script
        ? 'Finalizing Setup script ready to run in GodMode9'
        : 'Modern homebrew suite is incomplete',
      detail: report.has_finalize_script
        ? 'Finalizing Setup is already extracted on the card — boot into GodMode9 (hold Start), press Home → Scripts… → finalize to install FBI, Universal-Updater, Checkpoint, Anemone3DS, and FTPD.'
        : 'Universal-Updater or GodMode9 is missing; Finalizing Setup installs the complete modern toolkit.',
    });
  } else if (report.cfw === 'luma3ds' && report.installed_modern_titles.length > 0) {
    issues.push({
      id: 'modern-suite-installed',
      severity: 'info',
      title: `Modern homebrew titles installed (${report.installed_modern_titles.join(', ')})`,
      detail: report.has_nand_backup
        ? 'Installed on your HOME Menu, and a SysNAND backup was found in /gm9/backups (or /gm9/out).'
        : 'Installed on your HOME Menu.',
    });
  }

  return issues;
}

const STEP_BACKUP: GuidedStep = {
  id: 'backup',
  kind: 'backup',
  title: 'Back Up Your SD Card',
  shortLabel: 'Back up SD card',
  subtitle: 'Save a copy to your Mac before modifying or switching kernels.',
};

const STEP_CONSOLE_CHECK: GuidedStep = {
  id: 'console-check',
  kind: 'console_check',
  title: '5-Second Console Check',
  shortLabel: 'Check console boot',
  subtitle: 'Confirm whether the 3DS boots without the SD card and verify region/model.',
};

const STEP_STAGE_P1: GuidedStep = {
  id: 'stage-p1',
  kind: 'stage_phase',
  title: 'Stage boot9strap & Luma3DS',
  shortLabel: 'Stage B9S & Luma',
  subtitle: 'Fetch official GitHub releases, clear MenuHax extdata, and verify files on the card.',
  phase: 'phase1_install_b9s',
};

const STEP_CONSOLE_P1: GuidedStep = {
  id: 'console-p1',
  kind: 'console_action',
  title: 'Install boot9strap on 3DS',
  shortLabel: 'Install B9S on 3DS',
  subtitle: 'Run Soundhax and SafeB9SInstaller on the 3DS, then re-insert the SD card to validate.',
  phase: 'phase1_install_b9s',
};

const STEP_STAGE_P2: GuidedStep = {
  id: 'stage-p2',
  kind: 'stage_phase',
  title: 'Stage GodMode9 (Move EmuNAND)',
  shortLabel: 'Stage GodMode9',
  subtitle: 'Write and verify GodMode9 so your 3DS can copy EmuNAND onto SysNAND.',
  phase: 'phase2_move_emu_nand',
};

const STEP_CONSOLE_P2: GuidedStep = {
  id: 'console-p2',
  kind: 'console_action',
  title: 'Move EmuNAND to SysNAND on 3DS',
  shortLabel: 'Move EmuNAND on 3DS',
  subtitle: 'Use GodMode9 to restore EmuNAND safely to SysNAND and reclaim hidden SD space.',
  phase: 'phase2_move_emu_nand',
};

function makeStageP3(includeCleanup: boolean): GuidedStep {
  return {
    id: includeCleanup ? 'stage-p3-clean' : 'stage-p3',
    kind: 'stage_phase',
    title: includeCleanup ? 'Stage Finalize & Clean Up Clutter' : 'Stage Finalizing Setup',
    shortLabel: includeCleanup ? 'Stage Finalize & Clean' : 'Stage Finalize',
    subtitle: includeCleanup
      ? 'Stage the Finalizing Setup helper and safely quarantine legacy 2016 clutter.'
      : 'Stage the Finalizing Setup helper while keeping legacy files untouched.',
    phase: 'phase3_finalize_and_cleanup',
    includeCleanup,
  };
}

function makeConsoleP3(includeCleanup: boolean): GuidedStep {
  return {
    id: includeCleanup ? 'console-p3-clean' : 'console-p3',
    kind: 'console_action',
    title: 'Update Firmware & Finalize on 3DS',
    shortLabel: 'Finalize on 3DS',
    subtitle: 'Run official System Update and Finalizing Setup to install modern homebrew and a NAND backup.',
    phase: 'phase3_finalize_and_cleanup',
    includeCleanup,
  };
}

const STEP_STAGE_LUMA_UPDATE: GuidedStep = {
  id: 'stage-luma-update',
  kind: 'stage_phase',
  title: 'Stage Latest Luma3DS & GodMode9',
  shortLabel: 'Stage Luma3DS update',
  subtitle: 'Fetch the latest official Luma3DS (and GodMode9) release and verify writes.',
  phase: 'update_luma_only',
};

const STEP_CONSOLE_LUMA_UPDATE: GuidedStep = {
  id: 'console-luma-update',
  kind: 'console_action',
  title: 'Verify Luma3DS Update on 3DS',
  shortLabel: 'Verify on 3DS',
  subtitle: 'Hold Select while booting to confirm the updated Luma3DS version.',
  phase: 'update_luma_only',
};

function flashcartSteps(
  phase: MigrationPhaseId,
  stageTitle: string,
  stageShort: string,
  consoleTitle: string,
  consoleSub: string,
  includeCleanup: boolean,
): GuidedStep[] {
  return [
    STEP_BACKUP,
    {
      id: `stage-${phase}`,
      kind: 'stage_phase',
      title: stageTitle,
      shortLabel: stageShort,
      subtitle: includeCleanup
        ? 'Preserve saves & cheats, quarantine old kernel files, and write verified new packages.'
        : 'Download only the exact official packages for this setup and verify writes on SD.',
      phase,
      includeCleanup,
    },
    {
      id: `console-${phase}`,
      kind: 'console_action',
      title: consoleTitle,
      shortLabel: 'Test on Console',
      subtitle: consoleSub,
      phase,
      includeCleanup,
    },
  ];
}

function enrichPlanMigrationState(
  report: CardReport,
  plans: ProposedPlan[],
): ProposedPlan[] {
  const hasExisting = report.detected_kernels.length > 0 && report.detected_kernel_paths.length > 0;
  return plans.map((plan) => {
    const installed = Boolean(
      plan.kernelKey &&
        report.detected_kernels.some((k) =>
          k.toLowerCase().includes(plan.kernelKey!.toLowerCase()),
        ),
    );
    const isSwitch = hasExisting && !installed;
    const steps = plan.steps.map((s) =>
      s.kind === 'stage_phase' ? { ...s, includeCleanup: isSwitch } : s,
    );
    return {
      ...plan,
      isInstalled: installed,
      isSwitch,
      steps,
    };
  });
}

function makePicoPlan(
  report: CardReport,
  id: string,
  title: string,
  sdSupport: string,
  whatsInstalled: string[],
  phase: MigrationPhaseId = 'flashcart_pico_launcher',
  recommended = false,
): ProposedPlan {
  const hasExisting = report.detected_kernels.length > 0 && report.detected_kernel_paths.length > 0;
  const installed = report.detected_kernels.some((k) => k === 'Pico-Launcher');
  const isSwitch = hasExisting && !installed;
  return {
    id,
    title,
    subtitle: 'Modern Material 3 touch carousel powered by LNH-team Pico-Loader.',
    recommended,
    kernelKey: 'Pico-Launcher',
    estimatedTime: '~2 min',
    sdSwaps: '1 SD swap',
    previewImage: '/previews/pico-launcher.svg',
    previewCaption: 'Modern touch cover flow & fast Pico-Loader runtime',
    bestFor: 'Best sleek modern UI, cover art & fast ROM loading',
    uiStyle: 'Modern Material Carousel',
    sdSupport,
    keyStrength: 'Cleanest modern UI + official AP & save database',
    tradeoffSummary: 'Pico-Loader does not yet support in-game soft-reset or RTS',
    capabilities: [
      { label: 'Modern Touch UI', status: 'yes' },
      { label: 'Cover Art & Themes', status: 'yes' },
      { label: '64 GB+ SDXC', status: sdSupport.includes('2 GB') ? 'no' : 'yes' },
      { label: 'Soft-Reset / RTS', status: 'no' },
    ],
    features: [
      {
        title: 'Material 3 Cover Carousel',
        detail: 'Horizontal cover-flow cards, box art thumbnails in /_pico/covers, and JSON themes.',
      },
      {
        title: 'Fast Pico-Loader Engine',
        detail: 'Uses LNH-team ARM7/ARM9 loader, aplist.bin, patchlist.bin, and savelist.bin.',
      },
    ],
    whatsInstalled,
    pros: [
      'Fastest, cleanest modern UI with box art & custom themes',
      'Preserves ROMs, saves, and existing user folders',
    ],
    cons: ['No in-game soft-reset back to menu or Real-Time Save (RTS) yet'],
    steps: flashcartSteps(
      phase,
      `Stage ${title}`,
      'Stage Pico-Launcher',
      'Test Pico-Launcher on Console',
      'Insert microSD into your flashcart and confirm Pico-Launcher boots.',
      isSwitch,
    ),
  };
}

function makeAkmenuNextPlan(
  report: CardReport,
  id: string,
  sdSupport: string,
  whatsInstalled: string[],
  phase: MigrationPhaseId = 'flashcart_akmenu_next',
  recommended = false,
): ProposedPlan {
  const hasExisting = report.detected_kernels.length > 0 && report.detected_kernel_paths.length > 0;
  const installed = report.detected_kernels.some((k) => k === 'AKMenu-Next');
  const isSwitch = hasExisting && !installed;
  return {
    id,
    title: 'AKMenu-Next + Pico-Loader',
    subtitle: 'Beloved Wood R4 / AKAIO interface featuring top-screen clock, calendar, animated icons & per-game settings.',
    recommended,
    kernelKey: 'AKMenu-Next',
    estimatedTime: '~2 min',
    sdSwaps: '1 SD swap',
    previewImage: '/previews/akmenu-next.svg',
    previewCaption: 'Classic Wood R4 / AKAIO layout backed by modern Pico-Loader',
    bestFor: 'Best classic Wood R4 experience + animated icons + cover themes',
    uiStyle: 'Classic Wood R4 / AKAIO',
    sdSupport,
    keyStrength: 'Classic Wood UI + animated DS icons + per-game loader toggles',
    tradeoffSummary: 'Pico-Loader currently lacks in-game soft-reset back to menu',
    capabilities: [
      { label: 'Wood / AKAIO UI', status: 'yes' },
      { label: 'Cover & Classic Skins', status: 'yes' },
      { label: '64 GB+ SDXC', status: sdSupport.includes('2 GB') ? 'no' : 'yes' },
      { label: 'In-Game Soft-Reset', status: 'no' },
    ],
    features: [
      {
        title: 'Wood R4 / AKAIO Signature Layout',
        detail: 'Top-screen clock/calendar, customizable Start menu, favorites, and animated ROM icons.',
      },
      {
        title: 'Hardware-Matched Pico-Loader',
        detail: 'Pairs AKMenu-Next with the exact Pico-Loader build and autoboot shim for your cart.',
      },
    ],
    whatsInstalled,
    pros: [
      'Beloved Wood R4 / AKAIO UX with full cover & classic theme ecosystem',
      'Easy switching from Sakura, YSMenu, Wood, or Pico-Launcher (cheats & saves preserved)',
    ],
    cons: ['Pico-Loader does not currently support in-game soft-reset or RTS'],
    steps: flashcartSteps(
      phase,
      'Stage AKMenu-Next + Pico-Loader',
      'Stage AKMenu-Next',
      'Test AKMenu-Next on Console',
      'Insert microSD into your flashcart and confirm AKMenu-Next boots.',
      isSwitch,
    ),
  };
}

function makeAuraLiteSignaturePlan(sdSupport: string): ProposedPlan {
  return {
    id: 'aura-lite-signature',
    title: 'Aura Lite + Lumen Switcher',
    subtitle:
      'Sakura-inspired 60 fps inertial DS shell with cover flow, multi-boot Lumen switcher & 10 Aura themes.',
    recommended: true,
    isAuraSignature: true,
    signatureBadge: 'Aura Preferred · DS',
    auraAction: 'open_switcher_aura_lite',
    estimatedTime: '~2 min',
    sdSwaps: '1 SD swap',
    previewImage: '/previews/aura-lite.svg',
    previewCaption: 'Aura Lite touch UI powered by Pico-Loader + Lumen multi-boot',
    bestFor: 'Best unified Aura visual experience & multi-shell testing on DS flashcarts',
    uiStyle: 'Aura Sakura Touch UI',
    sdSupport,
    keyStrength: '60 fps kinetic touch drawer + side-by-side shell switching via Lumen',
    tradeoffSummary: 'Staged and configured cleanly through the Lumen Switcher tab',
    capabilities: [
      { label: 'Aura Touch UI', status: 'yes' },
      { label: 'Lumen Multi-Boot', status: 'yes' },
      { label: '64 GB+ SDXC', status: sdSupport.includes('2 GB') ? 'no' : 'yes' },
      { label: 'Custom Themes', status: 'yes' },
    ],
    features: [
      {
        title: 'Kinetic Sakura Touch Browser',
        detail: 'Built atop Pico-Loader with smooth drag inertia, slide drawer, favorites & 10 Aura palettes.',
      },
      {
        title: 'Zero-Clobber Lumen Bootloader',
        detail: 'Boot straight into Aura Lite while keeping AKMenu-Next, Pico-Launcher, or YSMenu a button hold away.',
      },
    ],
    whatsInstalled: ['/_picoboot.nds (Lumen)', '/_switcher/shells/aura-lite/', '/_pico/themes/'],
    pros: [
      'Signature Aura aesthetic across your DS flashcart and 3DS',
      'Instantly switchable with community kernels without moving ROMs or saves',
    ],
    cons: ['Pico-Loader AP support applies (no in-game RTS on Pico backend)'],
    steps: [],
  };
}

function makeAura3dsSignaturePlan(
  report: CardReport,
  softwareStatus?: ThreeDsSoftwareStatus | null,
): ProposedPlan {
  const anyAuraOnSd =
    report.has_aura_3dsx ||
    report.has_aura_cia_installed ||
    report.has_aura_cia_staged ||
    report.has_aura_twl_bridge;
  const effectiveState: AuraUpdateState =
    softwareStatus?.aura_state ?? (anyAuraOnSd ? 'installed_unknown_local' : 'not_installed');

  const isUpToDate = effectiveState === 'up_to_date';
  const updateAvailable = effectiveState === 'update_available';
  const isInstalled = effectiveState !== 'not_installed';

  let signatureBadge = 'Aura Preferred · 3DS';
  let ctaLabel = 'Install Aura';
  let subtitle =
    'Native stereoscopic 3D launcher, cover-tinted Glass Prism Hero, worker-thread CIA installer & encrypted Air Sync.';
  let keyStrength =
    'Bypass 300-title limit + hardware SMDH icons + Air Sync & pinned QR installer';

  if (effectiveState === 'up_to_date') {
    signatureBadge = 'Aura · Up to Date';
    ctaLabel = 'Re-stage Aura';
    subtitle =
      softwareStatus?.aura_detail ??
      'Latest Aura build is already staged on this 3DS SD card (SHA-256 verified).';
  } else if (effectiveState === 'update_available') {
    signatureBadge = 'Aura · Review files';
    ctaLabel = 'Review Aura';
    subtitle =
      softwareStatus?.aura_detail ?? 'Compare the Aura files on the card with this Lens build.';
    if (softwareStatus?.aura_outdated_files.length) {
      keyStrength = `Updates ${softwareStatus.aura_outdated_files.join(', ')} directly with SHA-256 verification`;
    }
  } else if (effectiveState === 'installed_unknown_local') {
    signatureBadge = 'Aura Installed';
    ctaLabel = 'Re-stage Aura';
    subtitle =
      softwareStatus?.aura_detail ??
      'Aura is detected on this 3DS SD card (re-stage anytime with SHA-256 verification).';
  }

  return {
    id: 'aura-3ds-signature',
    title: 'Aura Launcher for Nintendo 3DS',
    subtitle,
    recommended: !isInstalled || updateAvailable,
    isInstalled,
    isUpToDate,
    updateAvailable,
    statusBadge: signatureBadge,
    ctaLabel,
    isAuraSignature: true,
    signatureBadge,
    auraAction: 'stage_aura_3ds',
    estimatedTime: '~30 sec',
    sdSwaps: '1 SD copy (or Wi-Fi)',
    previewImage: '/previews/aura-3ds.svg',
    previewCaption: 'Stereoscopic 400×240 Glass Prism UI + Hardened CIA/QR Installer',
    bestFor: 'Your primary daily 3DS HOME replacement (>300 titles) + Mac wireless Push v2',
    uiStyle: 'Aura 3D Glass Prism',
    sdSupport: 'All FAT32 SD sizes',
    keyStrength,
    tradeoffSummary: 'Copies the signed update, Homebrew Launcher app, CIA installer and DS bridge to SD',
    capabilities: [
      { label: 'Glass Prism 3D UI', status: 'yes' },
      { label: '>300 Titles', status: 'yes' },
      { label: 'Worker CIA + Push v2', status: 'yes' },
      { label: 'HTTPS Pinned QR', status: 'yes' },
    ],
    features: [
      {
        title: 'Cover-Tinted Glass Prism & SMDH GPU Cache',
        detail: 'Dynamic Old 3DS (40-icon LRU) & New 3DS (804 MHz + C-Stick + 128-icon LRU) hardware scaling.',
      },
      {
        title: 'Calm & Safe Built-In Installer',
        detail: 'Background worker-thread CIA installs with sleep lock, low-battery gate, read-only orphan audit & encrypted Air Sync.',
      },
    ],
    whatsInstalled: ['/3ds/Aura/Aura.3dsx', '/cias/Aura.cia', '/_aura/update/card.aup', '/_aura/AURA_TWL_BRIDGE.nds'],
    pros: [
      'Stages both Homebrew Launcher (.3dsx) and HOME Menu (.cia) packages in one click',
      'Preserves all existing /Nintendo 3DS data, games, saves, and Luma3DS settings',
    ],
    cons: ['Requires Luma3DS CFW (use Phase 1–3 below first if stock/2016 CFW)'],
    steps: [],
  };
}

export function proposePlansForCard(
  report: CardReport,
  softwareStatus?: ThreeDsSoftwareStatus | null,
): ProposedPlan[] {
  if (report.target === 'm3ds_real') {
    const m3Plans = enrichPlanMigrationState(report, [
      {
        id: 'm3-sakura-ysmenu-dual',
        title: 'M3 Sakura 1.49a + YSMenu 7.06 Dual-Boot',
        subtitle:
          'Rich native Sakura menu with Real-Time Save (RTS) as primary shell, paired with YSMenu.nds for post-2011 games.',
        recommended: false,
        kernelKey: 'M3 Sakura',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-sakura-dual.svg',
        previewCaption: 'Sakura visual browser + built-in YSMenu.nds fallback',
        bestFor: 'Best all-round setup on ≤32 GB SDHC cards when you want save states (RTS)',
        uiStyle: 'Polished Sakura + Media Player',
        sdSupport: 'Up to 32 GB SDHC',
        keyStrength: 'Only M3 kernel with Real-Time Save states (RTS)',
        tradeoffSummary: '32 GB limit; open YSMenu.nds inside Sakura for late DS games',
        capabilities: [
          { label: 'Real-Time Save (RTS)', status: 'yes' },
          { label: 'AP-Patched 2011+ Games', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'no' },
        ],
        features: [
          {
            title: 'Real-Time Save (RTS) & Media Player',
            detail: 'Instant in-game save states plus Sakura’s built-in MP3/DPG player and smooth scrolling.',
          },
          {
            title: 'YSMenu.nds High-Compatibility Fallback',
            detail: 'Launch YSMenu.nds inside Sakura anytime a newer release needs updated AP patches.',
          },
        ],
        whatsInstalled: ['/SYSTEM/ (M3 Sakura 1.49a)', '/TTMenu/ (YSMenu 7.06)', '/YSMenu.nds & /SRESET.DAT', '/Games/'],
        pros: [
          'Keeps Sakura visual UI, media playback, and Real-Time Save (RTS)',
          'Includes YSMenu.nds fallback for late DS releases',
        ],
        cons: ['Sakura only works reliably up to 32 GB SDHC'],
        steps: flashcartSteps(
          'm3_sakura_ysmenu_dual_boot',
          'Stage M3 Sakura + YSMenu Dual-Boot',
          'Stage Sakura + YSMenu',
          'Test M3 Sakura + YSMenu on DS',
          'Insert microSD into your M3DS Real and confirm Sakura & YSMenu.nds boot.',
          false,
        ),
      },
      {
        id: 'm3-ysmenu-standalone',
        title: 'YSMenu 7.06 Standalone (Autoboot)',
        subtitle:
          'Lightweight RetroGameFan loader booting straight to the ROM list with maximum compatibility and 64 GB+ SD support.',
        recommended: false,
        kernelKey: 'YSMenu',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-ysmenu.svg',
        previewCaption: 'Direct minimalist browser with DMA, Cheat, and Soft-Reset toggles',
        bestFor: 'Best for plug-and-play compatibility & 64 GB+ microSD cards',
        uiStyle: 'Minimalist Text List',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Plays virtually every DS game directly with soft-reset',
        tradeoffSummary: 'Minimalist UI without Sakura RTS',
        capabilities: [
          { label: '64 GB+ SDXC Cards', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'no' },
        ],
        features: [
          {
            title: 'Direct Autoboot & RetroGameFan AP',
            detail: 'Boots directly to the ROM list in ~2 seconds with updated AP patches and soft-reset.',
          },
          {
            title: 'Automatic .0 → .sav Save Migration',
            detail: 'Automatically creates .sav copies of any legacy M3 .0 saves while keeping your .0 backups.',
          },
        ],
        whatsInstalled: ['/SYSTEM/ (YSMenu autoboot)', '/boot.* & /_ds_menu.sys', '/TTMenu/ & /YSMenu.nds'],
        pros: [
          'Highest DS game compatibility without switching menus',
          'Works reliably on 64 GB+ FAT32 cards',
        ],
        cons: ['Minimalist UI; no Real-Time Save (RTS)'],
        steps: flashcartSteps(
          'm3_ysmenu_standalone',
          'Stage YSMenu 7.06 Standalone',
          'Stage YSMenu',
          'Test YSMenu on DS',
          'Insert microSD into your M3DS Real and confirm direct YSMenu boot.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'm3-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /SYSTEM/g6dsload.eng', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_M3DS)', '/roms/nds/'],
        'm3_akmenu_next',
      ),
      makePicoPlan(
        report,
        'm3-pico-launcher',
        'Pico-Launcher for M3DS Real',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds', '/_pico/ (M3 runtime & themes)', '/SYSTEM/ (autoboot)', '/roms/nds/'],
        'm3_pico_launcher',
      ),
    ]);
    return [makeAuraLiteSignaturePlan('Up to 128 GB+ FAT32'), ...m3Plans];
  }

  if (report.target === 'dspico_sd') {
    const dspicoPlans = enrichPlanMigrationState(report, [
      makePicoPlan(
        report,
        'dspico-sd-setup',
        'Pico-Launcher + Pico-Loader (Official)',
        'Up to 2 TB FAT32 SDXC',
        ['/_picoboot.nds', '/_pico/themes/', '/_pico/picoLoader7.bin & 9.bin + DBs', '/roms/nds/'],
        'dspico_sd_setup',
        false,
      ),
      makeAkmenuNextPlan(
        report,
        'dspico-akmenu-next',
        'Up to 2 TB FAT32 SDXC',
        ['/_picoboot.nds (akmenu-next-pico)', '/_nds/akmenunext/', '/_pico/picoLoader7/9.bin + DBs', '/roms/nds/'],
        'dspico_akmenu_next',
      ),
    ]);
    return [makeAuraLiteSignaturePlan('Up to 2 TB FAT32 SDXC'), ...dspicoPlans];
  }

  if (report.target === 'dspico_uf2') {
    return [
      {
        id: 'dspico-uf2-hybrid',
        title: 'DSpico Hybrid Firmware (Recommended)',
        subtitle:
          'Prebuilt official hybrid UF2 (includes ntrboot) for DS, DS Lite, and modded DSi/3DS consoles.',
        recommended: true,
        estimatedTime: '~1 min',
        sdSwaps: 'USB only',
        previewImage: '/previews/dspico-uf2.svg',
        previewCaption: 'Writes Hybrid .uf2 straight to RP2040 USB bootloader',
        bestFor: 'DS, DS Lite, modded DSi (Unlaunch), modded 3DS (Luma3DS) & ntrboot',
        uiStyle: 'Cartridge Microcontroller Firmware',
        sdSupport: 'Pairs with FAT32 DSpico microSD',
        keyStrength: 'Fast direct boot + proper DSpico icon + built-in ntrboot',
        tradeoffSummary: 'Does not boot on unmodded stock DSi/3DS',
        capabilities: [
          { label: 'DS & DS Lite', status: 'yes' },
          { label: 'Modded DSi / 3DS', status: 'yes' },
          { label: 'ntrboot Recovery', status: 'yes' },
          { label: 'Stock Unmodded DSi/3DS', status: 'no' },
        ],
        features: [
          {
            title: 'Direct USB UF2 Flashing',
            detail: 'Validates UF2 header and flashes RPI-RP2, which auto-ejects once complete.',
          },
          {
            title: 'Hybrid + ntrboot Ready',
            detail: 'Shows native DSpico icon on CFW DSi/3DS and supports ntrboot unbricking.',
          },
        ],
        whatsInstalled: ['DSpico_Hybrid_B9S-1.3_GCD.uf2 (flashed to RP2040)'],
        pros: [
          'Instant USB UF2 flash — zero manual drag-and-drop mistakes',
          'Supports DS/Lite, modded DSi/3DS, and ntrboot',
        ],
        cons: ['Stock unmodded DSi/3DS needs a local WRFUxxed .uf2 below'],
        steps: [
          {
            id: 'stage-dspico-uf2',
            kind: 'stage_phase',
            title: 'Flash DSpico Hybrid Firmware (.uf2)',
            shortLabel: 'Flash Hybrid UF2',
            subtitle: 'Fetch official DSpico Hybrid UF2 and write to RPI-RP2.',
            phase: 'dspico_uf2_flash',
          },
          {
            id: 'console-dspico-uf2',
            kind: 'console_action',
            title: 'Confirm Flash & Insert microSD',
            shortLabel: 'Verify Flash',
            subtitle: 'Unplug USB after RPI-RP2 auto-ejects and insert your prepared microSD.',
            phase: 'dspico_uf2_flash',
          },
        ],
      },
      {
        id: 'dspico-uf2-custom',
        title: 'Custom Local .uf2 (WRFUxxed / R4-Mode)',
        subtitle:
          'Validate and flash your own local .uf2 binary — ideal for self-built WRFUxxed firmware (stock DSi/3DS) or R4 mode.',
        recommended: false,
        estimatedTime: '~1 min',
        sdSwaps: 'USB only',
        previewImage: '/previews/dspico-uf2.svg',
        previewCaption: 'Choose a local .uf2 file from your Mac and verify before flashing',
        bestFor: 'Running DSpico on unmodded stock DSi / 3DS (with your WRFUxxed .uf2)',
        uiStyle: 'Custom RP2040 Firmware',
        sdSupport: 'Verified UF2 magic header + size check',
        keyStrength: 'Safely flashes self-built WRFUxxed or ENABLE_R4_MODE builds',
        tradeoffSummary: 'Requires supplying your own compiled/patched .uf2 file',
        capabilities: [
          { label: 'WRFUxxed Supported', status: 'yes' },
          { label: 'UF2 Magic Checked', status: 'yes' },
          { label: 'Auto-Eject Safe', status: 'yes' },
          { label: 'Download Required', status: 'no' },
        ],
        features: [
          {
            title: 'Works for Stock DSi / 3DS (WRFUxxed)',
            detail: 'Safely flashes any user-built DSpico_wrfuxxed.uf2 onto RPI-RP2.',
          },
          {
            title: 'Pre-Flash UF2 Header Validation',
            detail: 'Checks the RP2040 UF2\\n header and size bounds before touching the bootloader.',
          },
        ],
        whatsInstalled: ['Your selected *.uf2 (flashed to RP2040 internal flash)'],
        pros: ['Zero network download needed; supports stock-console WRFUxxed builds'],
        cons: ['Must select a .uf2 file you built or downloaded locally'],
        steps: [
          {
            id: 'stage-dspico-uf2-custom',
            kind: 'stage_phase',
            title: 'Choose & Flash Local .uf2 File',
            shortLabel: 'Flash Local UF2',
            subtitle: 'Pick your .uf2 binary, verify its UF2 header, and write to RPI-RP2.',
            phase: 'dspico_uf2_custom',
          },
          {
            id: 'console-dspico-uf2-custom',
            kind: 'console_action',
            title: 'Confirm Flash & Test on Console',
            shortLabel: 'Verify Flash',
            subtitle: 'Unplug USB after RPI-RP2 auto-ejects and insert your microSD.',
            phase: 'dspico_uf2_custom',
          },
        ],
      },
      {
        id: 'dspico-uf2-devkit',
        title: 'DSpico Devkit (Panda) Firmware',
        subtitle:
          'Specialized profi200 devkit build for IS-NITRO / Panda DS development hardware.',
        recommended: false,
        estimatedTime: '~1 min',
        sdSwaps: 'USB only',
        previewImage: '/previews/dspico-uf2.svg',
        previewCaption: 'Development firmware for Panda / IS-NITRO units',
        bestFor: 'Hardware developers using Panda / IS-NITRO DS dev units only',
        uiStyle: 'Devkit Microcontroller Firmware',
        sdSupport: 'Pairs with FAT32 DSpico microSD',
        keyStrength: 'Official profi200 devkit support from dspico-hybrid-fw',
        tradeoffSummary: 'Not intended for retail DS/DSi/3DS consoles',
        capabilities: [
          { label: 'Panda / Devkit', status: 'yes' },
          { label: 'Direct UF2 Flash', status: 'yes' },
          { label: 'Retail Consoles', status: 'no' },
          { label: 'WRFUxxed', status: 'no' },
        ],
        features: [
          {
            title: 'Direct Devkit Flash',
            detail: 'Downloads DSpico-profi200-dev.uf2 from coderkei/dspico-hybrid-fw and writes to RPI-RP2.',
          },
        ],
        whatsInstalled: ['DSpico-profi200-dev.uf2'],
        pros: ['Official devkit build for Panda units'],
        cons: ['Not meant for retail consoles'],
        steps: [
          {
            id: 'stage-dspico-uf2-devkit',
            kind: 'stage_phase',
            title: 'Flash DSpico Devkit (.uf2)',
            shortLabel: 'Flash Devkit UF2',
            subtitle: 'Fetch DSpico-profi200-dev.uf2 and write to RPI-RP2.',
            phase: 'dspico_uf2_devkit',
          },
          {
            id: 'console-dspico-uf2-devkit',
            kind: 'console_action',
            title: 'Confirm Devkit Flash',
            shortLabel: 'Verify Flash',
            subtitle: 'Unplug USB after RPI-RP2 auto-ejects and test on devkit.',
            phase: 'dspico_uf2_devkit',
          },
        ],
      },
    ];
  }

  if (report.target === 'ace3ds_r4ils') {
    return enrichPlanMigrationState(report, [
      {
        id: 'ace-wood-162',
        title: 'Ace Wood R4 1.62 (Standard)',
        subtitle: 'Clean classic Wood R4 kernel supporting soft-reset, cheats, and full SDHC/SDXC capacity.',
        recommended: true,
        kernelKey: 'Wood R4',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Classic Wood R4 interface with soft-reset & Action Replay cheats',
        bestFor: 'Best native speed with in-game soft-reset and usrcheat.dat support',
        uiStyle: 'Classic Wood R4',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Includes soft-reset + classic Wood speed & AP patches',
        tradeoffSummary: 'Older Wood 1.25 codebase (use AKMenu-Next/Pico if any obscure game hits AP)',
        capabilities: [
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'no' },
        ],
        features: [
          {
            title: 'Native Hardware Wood Kernel',
            detail: 'Instant boot with classic AKMenu/Wood themes, favorites, and L+R+A+B+X+Y soft-reset.',
          },
          {
            title: 'Brick-Safe Package',
            detail: 'Official Ace3DS+/R4iLS archive cleanly separated from dangerous YSMenu files.',
          },
        ],
        whatsInstalled: ['/_DSMENU.DAT & /_DS_MENU.DAT', '/__rpg/ (Wood R4 1.62)', '/Games/'],
        pros: ['Supports in-game soft-reset & cheats', 'Fast cold boot & low battery draw'],
        cons: ['A handful of late games run cleaner on Pico-Loader (AKMenu-Next / Pico-Launcher)'],
        steps: flashcartSteps(
          'flashcart_wood_r4',
          'Stage Ace Wood R4 1.62',
          'Stage Wood R4',
          'Test Wood R4 on Console',
          'Insert microSD into your Ace3DS+ / R4iLS cart and power on.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'ace-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds, /_ds_menu.dat, /_dsmenu.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_ACE3DS)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'ace-pico-launcher',
        'Pico-Launcher (Ace3DS+)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds, /_ds_menu.dat, /_dsmenu.dat', '/_pico/ (Pico-Loader ACE3DS)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'dstti_demon') {
    return enrichPlanMigrationState(report, [
      {
        id: 'demon-r4imenu-43',
        title: 'R4iMenu v4.3 (r4isdhc.com · No Timebomb)',
        subtitle: 'Updated official DEMON kernel with timebomb removed, Real-Time Save (RTS), and strong romhack compatibility.',
        recommended: true,
        kernelKey: 'R4iMenu',
        estimatedTime: '~3 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/r4imenu.svg',
        previewCaption: 'Timebomb-free R4iMenu with Real-Time Save (RTS) & romhack support',
        bestFor: 'r4isdhc.com 2014+ carts wanting RTS, romhacks & zero timebomb',
        uiStyle: 'Classic 3-Icon R4iMenu',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Only DEMON kernel with Real-Time Save (RTS) & best romhack support',
        tradeoffSummary: 'Larger ~43 MB download; use v1.87b below if your sticker says r4i-sdhc.com',
        capabilities: [
          { label: 'Timebomb Removed', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Romhacks & Translations', status: 'yes' },
        ],
        features: [
          {
            title: 'Real-Time Save & Romhack Friendly',
            detail: 'Supports save states and fan-translated / hacked ROMs better than YSMenu.',
          },
          {
            title: 'Timebomb Permanently Removed',
            detail: 'Sanrax timebomb-free package works regardless of your console system date.',
          },
        ],
        whatsInstalled: ['/R4.dat', '/R4iMenu/ (v4.3)', '/moonshl2/', '/Games/'],
        pros: ['Includes Real-Time Save (RTS) & soft-reset', 'No date timebomb lockouts'],
        cons: ['Specific to r4isdhc.com 2014+ carts (r4i-sdhc.com carts should pick v1.87b or YSMenu)'],
        steps: flashcartSteps(
          'flashcart_r4i_menu43',
          'Stage R4iMenu v4.3 (Timebomb-Free)',
          'Stage R4iMenu 4.3',
          'Test R4iMenu v4.3 on Console',
          'Insert microSD into your r4isdhc.com cart and confirm R4iMenu boots.',
          false,
        ),
      },
      {
        id: 'demon-ysmenu',
        title: 'YSMenu 7.06 (Timebomb-Free)',
        subtitle: 'Ultra-fast RetroGameFan YSMenu supporting all DSTTi DEMON carts with clean list browsing and soft-reset.',
        recommended: false,
        kernelKey: 'YSMenu',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-ysmenu.svg',
        previewCaption: 'Fast minimalist ROM browser working on every DEMON variant',
        bestFor: 'Universal across all r4isdhc.com / r4i-sdhc.com / r4i-gold.eu DEMON carts',
        uiStyle: 'Minimalist Text List',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Lightweight (~5 MB) and universal across all DEMON labels',
        tradeoffSummary: 'No Real-Time Save (RTS); occasional romhack issues',
        capabilities: [
          { label: 'Timebomb Free', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'no' },
        ],
        features: [
          {
            title: 'Universal DEMON Autoboot (R4.dat)',
            detail: 'Works uniformly across Gold Pro, Dual-Core, RTS Lite, and r4i-sdhc.com carts.',
          },
        ],
        whatsInstalled: ['/R4.dat & /TTMenu.dat', '/TTMenu/ (DEMON YSMenu 7.06)', '/Games/'],
        pros: ['Very fast boot & tiny download', 'No timebomb'],
        cons: ['No RTS; basic visual UI'],
        steps: flashcartSteps(
          'flashcart_demon_ysmenu',
          'Stage DEMON YSMenu 7.06',
          'Stage YSMenu',
          'Test YSMenu on Console',
          'Insert microSD into your DEMON cart and confirm direct YSMenu boot.',
          false,
        ),
      },
      {
        id: 'demon-r4imenu-187',
        title: 'R4iMenu v1.87b (r4i-sdhc.com · No Timebomb)',
        subtitle: 'Timebomb-removed v1.87b kernel specifically for red-box r4i-sdhc.com DEMON carts with RTS.',
        recommended: false,
        kernelKey: 'R4iMenu',
        estimatedTime: '~3 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/r4imenu.svg',
        previewCaption: 'Timebomb-free R4iMenu v1.87b for r4i-sdhc.com carts',
        bestFor: 'Red-box r4i-sdhc.com carts (RTS/3DS) wanting Real-Time Save',
        uiStyle: 'Classic 3-Icon R4iMenu',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Real-Time Save + romhacks for r4i-sdhc.com hardware',
        tradeoffSummary: 'Matches r4i-sdhc.com carts specifically (not r4isdhc.com)',
        capabilities: [
          { label: 'Timebomb Removed', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
        ],
        features: [
          {
            title: 'Tailored to r4i-sdhc.com Hardware',
            detail: 'Removes the legacy date check while keeping RTS and soft-reset.',
          },
        ],
        whatsInstalled: ['/R4.dat', '/R4iMenu/ (v1.87b)', '/moonshl2/', '/Games/'],
        pros: ['Supports RTS & soft-reset without any timebomb'],
        cons: ['Large ~43 MB package'],
        steps: flashcartSteps(
          'flashcart_r4i_menu187',
          'Stage R4iMenu v1.87b (Timebomb-Free)',
          'Stage R4iMenu 1.87b',
          'Test R4iMenu v1.87b on Console',
          'Insert microSD into your r4i-sdhc.com cart and confirm R4iMenu boots.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'demon-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /r4.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_DSTT)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'demon-pico-launcher',
        'Pico-Launcher (DSTT/DEMON)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds & /r4.dat', '/_pico/ (Pico-Loader DSTT)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'dstti_clone') {
    return enrichPlanMigrationState(report, [
      {
        id: 'dstti-ysmenu',
        title: 'YSMenu 7.06 (DSTT / DSTTi)',
        subtitle: 'Clean RetroGameFan YSMenu with soft-reset and near-100% retail DS compatibility.',
        recommended: true,
        kernelKey: 'YSMenu',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-ysmenu.svg',
        previewCaption: 'Classic DSTT YSMenu file browser with soft-reset & cheats',
        bestFor: 'Fastest, lightest native DSTT/i setup with soft-reset',
        uiStyle: 'Minimalist Text List',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Includes soft-reset + cheats + tiny footprint',
        tradeoffSummary: 'Some exotic DSTTi clones need an extra renamed boot .dat copy',
        capabilities: [
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
          { label: 'Modern Cover UI', status: 'no' },
        ],
        features: [
          {
            title: 'Direct TTMenu.dat Autoboot',
            detail: 'Replaces dated stock TTMenu kernels with YSMenu 7.06 AP patches.',
          },
        ],
        whatsInstalled: ['/TTMenu.dat & /R4.dat', '/TTMenu/ (YSMenu 7.06)', '/Games/'],
        pros: ['Very fast, supports soft-reset & usrcheat.dat'],
        cons: ['Minimalist UI'],
        steps: flashcartSteps(
          'flashcart_demon_ysmenu',
          'Stage DSTTi YSMenu 7.06',
          'Stage YSMenu',
          'Test YSMenu on Console',
          'Insert microSD into your DSTT/i cart and power on.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'dstti-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /ttmenu.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_DSTT)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'dstti-pico-launcher',
        'Pico-Launcher (DSTT/i)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds & /ttmenu.dat', '/_pico/ (Pico-Loader DSTT)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'r4ids_cn') {
    return enrichPlanMigrationState(report, [
      {
        id: 'r4ids-wood-164',
        title: 'Official Wood R4 1.64 (with RTS)',
        subtitle: 'Gold-standard native Wood R4 1.64 kernel built specifically for r4ids.cn hardware, including Real-Time Save (RTS).',
        recommended: true,
        kernelKey: 'Wood R4',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Official Wood R4 1.64 with Real-Time Save & soft-reset',
        bestFor: 'Best native compatibility, RTS save states & soft-reset on r4ids.cn',
        uiStyle: 'Classic Wood R4',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Official Wood 1.64 with RTS & near-100% compatibility',
        tradeoffSummary: 'Late faulty-batch r4ids.cn carts should use BL2CK/AKMenu-Next instead',
        capabilities: [
          { label: 'Real-Time Save (RTS)', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
        ],
        features: [
          {
            title: 'Real-Time Save & High Compatibility',
            detail: 'The benchmark DS kernel: fast cold boot, RTS, soft-reset, cheats, and full theme support.',
          },
        ],
        whatsInstalled: ['/_DS_MENU.DAT', '/__rpg/ (Wood R4 1.64)', '/Games/'],
        pros: ['RTS + soft-reset + legendary compatibility'],
        cons: ['If a last-batch cart refuses to launch games in Wood, switch to AKMenu-Next or Pico-Launcher'],
        steps: flashcartSteps(
          'flashcart_wood_r4',
          'Stage Wood R4 1.64 (r4ids.cn)',
          'Stage Wood R4',
          'Test Wood R4 on Console',
          'Insert microSD into your r4ids.cn cart and launch.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'r4ids-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /_ds_menu.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_AK2)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'r4ids-pico-launcher',
        'Pico-Launcher (AK2/r4ids)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds & /_ds_menu.dat', '/_pico/ (Pico-Loader AK2)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'acekard2i') {
    return enrichPlanMigrationState(report, [
      {
        id: 'ak2-akaio-190',
        title: 'AKAIO 1.9.0 (Recommended)',
        subtitle: 'Normmatt’s signature kernel for Acekard 2 / 2.1 / 2i with DMA mode, AP bypass & soft-reset.',
        recommended: true,
        kernelKey: 'AKAIO',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Classic AKAIO 1.9.0 with DMA loader & soft-reset',
        bestFor: 'Best native speed, soft-reset & full AP bypass on genuine Acekard 2/2i',
        uiStyle: 'Classic AKAIO',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Legendary DMA/AAP engine + soft-reset + cheats',
        tradeoffSummary: 'Traditional list UI without box-art carousel',
        capabilities: [
          { label: 'DMA + AP Bypass', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
        ],
        features: [
          {
            title: 'Normmatt’s AKAIO Loader',
            detail: 'Plays almost the entire DS library natively with fast DMA reads and soft-reset.',
          },
        ],
        whatsInstalled: ['/akmenu4.nds', '/__aio/ (AKAIO 1.9.0)', '/Games/'],
        pros: ['Built specifically for Acekard hardware; supports soft-reset'],
        cons: ['Classic list UI only'],
        steps: flashcartSteps(
          'flashcart_akaio',
          'Stage AKAIO 1.9.0',
          'Stage AKAIO',
          'Test AKAIO on Console',
          'Insert microSD into your Acekard 2/2i and launch.',
          false,
        ),
      },
      makePicoPlan(
        report,
        'ak2-pico-launcher',
        'Pico-Launcher (Acekard 2)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds, /akmenu4.nds, /_ds_menu.dat', '/_pico/ (Pico-Loader AK2)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'bl2ck_clone') {
    return enrichPlanMigrationState(report, [
      {
        id: 'bl2ck-standard',
        title: 'BL2CK 1.31.0 (Brick-Safe Wood Kernel)',
        subtitle: 'Maintained brick-safe Wood-derived kernel for R4iTT / r4igold.cc / pre-2013 Acekard clones.',
        recommended: true,
        kernelKey: 'BL2CK OS',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Brick-safe Wood-style BL2CK 1.31.0 with soft-reset & cheats',
        bestFor: 'Safest, fastest native setup with in-game soft-reset on BL2CK clones',
        uiStyle: 'Classic Wood R4 (BL2CK)',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Brick-safe native loader + soft-reset + cheats',
        tradeoffSummary: 'A few late 2012 games work better in AKMenu-Next / Pico-Launcher',
        capabilities: [
          { label: 'Brick-Safe Hardware Match', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
        ],
        features: [
          {
            title: 'Purpose-Built for BL2CK Clones',
            detail: 'Uses standard BL2CK akmenu4.nds & /__rpg without any dangerous YSMenu calls.',
          },
        ],
        whatsInstalled: ['/akmenu4.nds & /_ds_menu.dat', '/__rpg/ (BL2CK 1.31.0)', '/Games/'],
        pros: ['100% brick-safe on BL2CK carts; supports soft-reset'],
        cons: ['If a specific late game white-screens, switch cleanly to AKMenu-Next or Pico-Launcher'],
        steps: flashcartSteps(
          'flashcart_bl2ck',
          'Stage BL2CK 1.31.0',
          'Stage BL2CK',
          'Test BL2CK on Console',
          'Insert microSD into your BL2CK clone cart and power on.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'bl2ck-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /_ds_menu.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_AK2)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'bl2ck-pico-launcher',
        'Pico-Launcher (AK2/BL2CK)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds, /akmenu4.nds, /_ds_menu.dat', '/_pico/ (Pico-Loader AK2)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'r4_original') {
    return enrichPlanMigrationState(report, [
      {
        id: 'r4ds-wood-162',
        title: 'Official Wood R4 1.62 (Recommended)',
        subtitle: 'Legendary final Wood R4 release for Original R4 / M3 Simply with soft-reset and near-100% compatibility.',
        recommended: true,
        kernelKey: 'Wood R4',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Iconic Wood R4 1.62 with soft-reset & themes (2 GB max)',
        bestFor: 'Unbeatable compatibility & speed on Original R4 / M3 Simply',
        uiStyle: 'Classic Wood R4',
        sdSupport: '2 GB Max Non-SDHC',
        keyStrength: 'Tiny footprint + soft-reset + plays nearly every DS game',
        tradeoffSummary: 'Hardware physically limited to 2 GB or smaller microSD',
        capabilities: [
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Tiny 2 GB Footprint', status: 'yes' },
          { label: 'Action Replay Cheats', status: 'yes' },
          { label: 'SDHC (4 GB+) Cards', status: 'no' },
        ],
        features: [
          {
            title: 'Official Original R4 Wood 1.62',
            detail: 'Tiny footprint ideal for 1–2 GB non-SDHC cards with fast boot and soft-reset.',
          },
        ],
        whatsInstalled: ['/_DS_MENU.DAT', '/__rpg/ (Wood 1.62)', '/Games/'],
        pros: ['Tiny size + fast boot + in-game soft-reset'],
        cons: ['Original R4 hardware supports ≤2 GB non-SDHC microSD cards only'],
        steps: flashcartSteps(
          'flashcart_wood_r4',
          'Stage Wood R4 1.62',
          'Stage Wood R4',
          'Test Wood R4 on DS',
          'Insert your ≤2 GB microSD into your Original R4 / M3 Simply and boot.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'r4ds-akmenu-next',
        '2 GB Max Non-SDHC',
        ['/boot.nds & /_DS_MENU.DAT', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_R4)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'r4ds-pico-launcher',
        'Pico-Launcher (Original R4)',
        '2 GB Max Non-SDHC',
        ['/_picoboot.nds & /_DS_MENU.DAT', '/_pico/ (Pico-Loader R4)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'supercard_dsone') {
    return enrichPlanMigrationState(report, [
      {
        id: 'dsone-eos-sp6',
        title: 'Evolution OS SP6 (Recommended · RTS)',
        subtitle: 'Official SuperCard DSONE/i kernel featuring 4-slot Real-Time Save (RTS), live cheats, slow-motion, and TXT guides.',
        recommended: true,
        kernelKey: 'Evolution OS (DSONE)',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/eos-supercard.svg',
        previewCaption: 'Evolution OS with in-game L+R+Start hotkey menu & 4 RTS slots',
        bestFor: 'Healthy DSONE/i carts wanting Real-Time Save & live in-game cheats',
        uiStyle: 'SuperCard Evolution OS',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: '4-slot Real-Time Save, Slow-Motion & Live Cheat Menu',
        tradeoffSummary: 'Carts with faulty onboard PSRAM must switch to AKMenu-Next, Pico-Launcher, or YSMenu',
        capabilities: [
          { label: 'Real-Time Save (4 Slots)', status: 'yes' },
          { label: 'Live In-Game Menu', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Works w/ Bad PSRAM', status: 'no' },
        ],
        features: [
          {
            title: 'In-Game Overlay Menu (L+R+Start)',
            detail: 'Trigger Real-Time Save, load states, toggle cheats, read TXT guides, or slow-motion mid-game.',
          },
          {
            title: 'PSRAM Fallback Covered',
            detail: 'If EOS refuses to boot due to a known DSONE PSRAM hardware defect, switch one-click to AKMenu-Next, YSMenu, or Pico-Launcher.',
          },
        ],
        whatsInstalled: ['/SCFW.SC', '/_dsone/ (EOS SP6)', '/Games/'],
        pros: ['Rich feature set (RTS, slow-mo, live guides)', 'Soft-reset supported'],
        cons: ['Requires working onboard PSRAM (use other options below if PSRAM is faulty)'],
        steps: flashcartSteps(
          'flashcart_eos',
          'Stage SuperCard DSONE Evolution OS SP6',
          'Stage EOS SP6',
          'Test Evolution OS on Console',
          'Insert microSD into your DSONE/i cart and launch.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'dsone-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /scfw.sc', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_DSTT)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'dsone-pico-launcher',
        'Pico-Launcher (DSTT/DSONE)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds & /scfw.sc', '/_pico/ (Pico-Loader DSTT)', '/roms/nds/'],
      ),
      {
        id: 'dsone-ysmenu',
        title: 'YSMenu 7.06 (PSRAM-Bypass Fallback)',
        subtitle: 'Lightweight fallback for DSONE clones with faulty PSRAM that still want soft-reset & cheats.',
        recommended: false,
        kernelKey: 'YSMenu',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-ysmenu.svg',
        previewCaption: 'Runs cleanly even on DSONE carts with bad PSRAM',
        bestFor: 'Faulty-PSRAM DSONE carts needing in-game soft-reset',
        uiStyle: 'Minimalist Text List',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Bypasses broken DSONE PSRAM while keeping soft-reset',
        tradeoffSummary: 'No Evolution OS RTS/slow-motion features',
        capabilities: [
          { label: 'Works w/ Bad PSRAM', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
          { label: 'Real-Time Save (RTS)', status: 'no' },
        ],
        features: [
          {
            title: 'Clean YSMenu Loader',
            detail: 'Restores full DS game booting on defective-PSRAM DSONE units.',
          },
        ],
        whatsInstalled: ['/TTMenu.dat & /R4.dat', '/TTMenu/ (YSMenu 7.06)', '/Games/'],
        pros: ['Works on defective-PSRAM DSONE carts'],
        cons: ['Lacks EOS Real-Time Save'],
        steps: flashcartSteps(
          'flashcart_demon_ysmenu',
          'Stage YSMenu Fallback for DSONE',
          'Stage YSMenu',
          'Test YSMenu on Console',
          'Insert microSD into your DSONE cart and power on.',
          false,
        ),
      },
    ]);
  }

  if (report.target === 'supercard_dstwo') {
    return enrichPlanMigrationState(report, [
      {
        id: 'dstwo-eos-114',
        title: 'Evolution OS 1.14 (Official Flagship)',
        subtitle: 'Official SuperCard DSTWO OS enabling Clean/Patch mode, 4-slot RTS, Free Cheat & onboard CPU plugins (GBA/SNES).',
        recommended: true,
        kernelKey: 'Evolution OS (DSTWO)',
        estimatedTime: '~3 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/eos-supercard.svg',
        previewCaption: 'DSTWO Evolution OS 1.14 with RTS, Live Cheats & CPU plugin hooks',
        bestFor: 'Full DSTWO hardware support (RTS, anti-AP clean mode & TempGBA/CATSFC)',
        uiStyle: 'SuperCard Evolution OS',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Supports onboard MIPS CPU plugins, Clean Mode & 4-slot RTS',
        tradeoffSummary: 'Requires EOS 1.14 specifically (incompatible with YSMenu)',
        capabilities: [
          { label: 'Onboard CPU Plugins', status: 'yes' },
          { label: 'Real-Time Save (4 Slots)', status: 'yes' },
          { label: 'Live Cheats & Slow-Mo', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'yes' },
        ],
        features: [
          {
            title: 'Clean Mode + Anti-Piracy Bypass',
            detail: 'Uses DSTWO’s onboard processor so even unpatched late DS games boot cleanly.',
          },
          {
            title: 'Ready for TempGBA / CATSFC Plugins',
            detail: 'Drop plugins into /_dstwoplug to run hardware-accelerated GBA and SNES emulators.',
          },
        ],
        whatsInstalled: ['/_dstwo/ (Evolution OS 1.14)', '/Games/'],
        pros: ['Full access to DSTWO exclusive hardware features'],
        cons: ['Do not mix with other kernels'],
        steps: flashcartSteps(
          'flashcart_eos',
          'Stage SuperCard DSTWO EOS 1.14',
          'Stage DSTWO EOS',
          'Test DSTWO on Console',
          'Insert microSD into your SuperCard DSTWO and power on.',
          false,
        ),
      },
    ]);
  }

  if (report.target === 'm3i_zero_g003') {
    return enrichPlanMigrationState(report, [
      {
        id: 'g003-sakura-pico',
        title: 'M3 Sakura 1.49a + Pico-Launcher (Dual-Boot)',
        subtitle: 'Keep classic Sakura RTS for older titles and tap _picoboot.nds inside Sakura for newer DS releases.',
        recommended: true,
        kernelKey: 'M3 Sakura',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/m3-sakura-dual.svg',
        previewCaption: 'Sakura RTS browser + _picoboot.nds fallback for GMP-Z003',
        bestFor: 'GMP-Z003 cards ≤32 GB SDHC wanting Sakura RTS + modern game compatibility',
        uiStyle: 'Sakura + Pico Dual-Boot',
        sdSupport: 'Up to 32 GB SDHC',
        keyStrength: 'Combines Sakura RTS with modern Pico-Loader compatibility',
        tradeoffSummary: '32 GB limit in Sakura (pick AKMenu-Next or Pico-Launcher for 64 GB+)',
        capabilities: [
          { label: 'Real-Time Save (RTS)', status: 'yes' },
          { label: 'Modern AP Compatibility', status: 'yes' },
          { label: 'GMP-Z003 Safe', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'no' },
        ],
        features: [
          {
            title: 'Safe Dual-Boot (Zero YSMenu)',
            detail: 'Uses Pico-Launcher instead of incompatible YSMenu on GMP-Z003 hardware.',
          },
        ],
        whatsInstalled: ['/SYSTEM/ (Sakura 1.49a)', '/_picoboot.nds & /_pico/ (G003)', '/Games/'],
        pros: ['Keeps Sakura RTS while fixing post-2011 games via _picoboot.nds'],
        cons: ['32 GB SDHC limit inside Sakura'],
        steps: flashcartSteps(
          'flashcart_m3_sakura_pico',
          'Stage Sakura + Pico Dual-Boot (GMP-Z003)',
          'Stage Sakura + Pico',
          'Test GMP-Z003 on Console',
          'Insert microSD into your M3i Zero [GMP-Z003] and boot Sakura / _picoboot.nds.',
          false,
        ),
      },
      makeAkmenuNextPlan(
        report,
        'g003-akmenu-next',
        'Up to 128 GB+ FAT32',
        ['/boot.nds & /system', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_G003)', '/roms/nds/'],
      ),
      makePicoPlan(
        report,
        'g003-pico-launcher',
        'Pico-Launcher (GMP-Z003)',
        'Up to 128 GB+ FAT32',
        ['/_picoboot.nds', '/SYSTEM/ & /_pico/ (G003)', '/roms/nds/'],
      ),
    ]);
  }

  if (report.target === 'ezflash_parallel') {
    return enrichPlanMigrationState(report, [
      {
        id: 'ezp-akmenu-next',
        title: 'AKMenu-Next + Pico-Loader (Brick-Safe)',
        subtitle: 'Boot directly into modern AKMenu-Next powered by LNH-team Pico_Loader_EZP — bypasses older stock save-bug firmware.',
        recommended: true,
        kernelKey: 'AKMenu-Next',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/akmenu-next.svg',
        previewCaption: 'Wood R4 / AKAIO interface running cleanly on EZ-Flash Parallel',
        bestFor: 'Fastest, safest modern setup avoiding pre-1.06 stock kernel brick risks',
        uiStyle: 'Classic Wood R4 / AKAIO',
        sdSupport: 'Up to 128 GB+ FAT32',
        keyStrength: 'Official Pico_Loader_EZP AP patches + avoids buggy stock kernel',
        tradeoffSummary: 'Pico-Loader currently lacks in-game soft-reset',
        capabilities: [
          { label: 'Avoids Stock Brick Bug', status: 'yes' },
          { label: 'Pico-Loader AP & Saves', status: 'yes' },
          { label: '64 GB+ SDXC Cards', status: 'yes' },
          { label: 'In-Game Soft-Reset', status: 'no' },
        ],
        features: [
          {
            title: 'Native /ezds.dat Autoboot + Pico_Loader_EZP',
            detail: 'Autoboots AKMenu-Next directly with official LNH-team EZ-Flash Parallel support.',
          },
        ],
        whatsInstalled: ['/boot.nds & /ezds.dat', '/_nds/akmenunext/', '/_pico/ (Pico_Loader_EZP)', '/roms/nds/'],
        pros: ['Clean GitHub-hosted releases; bypasses older EZ-Flash save-patch bug'],
        cons: ['No in-game soft-reset back to menu yet'],
        steps: flashcartSteps(
          'flashcart_akmenu_next',
          'Stage AKMenu-Next for EZ-Flash Parallel',
          'Stage AKMenu-Next',
          'Test EZ-Flash Parallel on Console',
          'Insert microSD into your EZ-Flash Parallel and power on.',
          false,
        ),
      },
    ]);
  }

  if (report.target === 'cyclods_edge') {
    return enrichPlanMigrationState(report, [
      {
        id: 'cyclo-edge-hybrid',
        title: 'Stock OS 2.3 + AKMenu-Next + nds-bootstrap',
        subtitle: 'Stage CycloDS 2.3 & EDGE OS 2.3 alongside AKMenu-Next + nds-bootstrap so late-era DS games boot cleanly.',
        recommended: true,
        kernelKey: 'AKMenu-Next',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/akmenu-next.svg',
        previewCaption: 'Pairs Stock OS 2.3 with AKMenu-Next + nds-bootstrap',
        bestFor: 'Playing late 2010–2012 DS games on CycloDS Evolution or EDGE',
        uiStyle: 'Classic Wood / Stock Dual Setup',
        sdSupport: 'Up to 32 GB SDHC',
        keyStrength: 'Adds modern nds-bootstrap compatibility onto legacy hardware',
        tradeoffSummary: 'EDGE requires launching boot.nds manually inside EDGE OS',
        capabilities: [
          { label: 'CycloDS & EDGE OS 2.3', status: 'yes' },
          { label: 'nds-bootstrap Late AP', status: 'yes' },
          { label: 'AKMenu-Next UI', status: 'yes' },
          { label: 'EDGE Autoboot', status: 'no' },
        ],
        features: [
          {
            title: 'Upgraded Legacy Compatibility',
            detail: 'Includes EDGE.DAT, CycloDS update.evo, AKMenu-Next, and DS-Homebrew nds-bootstrap.',
          },
        ],
        whatsInstalled: ['/EDGE.DAT & /update.evo', '/boot.nds & /_nds/akmenunext/', '/_nds/nds-bootstrap-release.nds'],
        pros: ['Brings modern game support to scarce CycloDS & EDGE carts'],
        cons: ['EDGE lacks autoboot — launch boot.nds inside EDGE OS'],
        steps: flashcartSteps(
          'flashcart_cyclo_or_edge',
          'Stage Stock OS + AKMenu-Next + nds-bootstrap',
          'Stage CycloDS/EDGE',
          'Test CycloDS / EDGE on Console',
          'Boot your CycloDS (auto) or launch boot.nds from EDGE OS.',
          false,
        ),
      },
    ]);
  }

  if (report.target === 'stargate3ds') {
    return enrichPlanMigrationState(report, [
      {
        id: 'stargate-kernel-10',
        title: 'Stargate 3DS DS-Mode Kernel 1.0',
        subtitle: 'Install the official Stargate 3DS DS-mode menu and runtime (/sg_system & /_ds_menu.dat).',
        recommended: true,
        kernelKey: 'Stargate 3DS',
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/wood-r4.svg',
        previewCaption: 'Official Stargate 3DS DS-Mode menu + ntrboot ready',
        bestFor: 'Setting up DS-mode & homebrew on Stargate 3DS (use FAT32)',
        uiStyle: 'Wood-Derived DS Mode',
        sdSupport: 'FAT32 recommended',
        keyStrength: 'Official Stargate DS kernel + built-in ntrboot switch',
        tradeoffSummary: 'CFW 3DS units need Stargate-launcher .cia to launch DS mode',
        capabilities: [
          { label: 'Official DS-Mode Kernel', status: 'yes' },
          { label: 'Built-in ntrboot', status: 'yes' },
          { label: 'FAT32 Homebrew', status: 'yes' },
          { label: 'CFW Direct DS Launch', status: 'no' },
        ],
        features: [
          {
            title: 'Official Stargate DS Runtime',
            detail: 'Installs _ds_menu.dat and /sg_system cleanly onto your FAT32 microSD.',
          },
        ],
        whatsInstalled: ['/_ds_menu.dat', '/sg_system/', '/Games/'],
        pros: ['Quick setup; works cleanly with ntrboot'],
        cons: ['Remember to install Stargate-launcher .cia if using DS mode on a modded 3DS'],
        steps: flashcartSteps(
          'flashcart_stargate',
          'Stage Stargate 3DS DS Kernel 1.0',
          'Stage Stargate Kernel',
          'Test Stargate 3DS on Console',
          'Insert microSD into your Stargate 3DS and toggle to DS mode.',
          false,
        ),
      },
    ]);
  }

  if (report.target === 'nintendo_3ds' && !report.is_3ds_card) {
    return [
      makeAura3dsSignaturePlan(report, softwareStatus),
      {
        id: 'n3ds-prepare-fresh-sd',
        title: 'Prepare Fresh Luma3DS + GodMode9 SD Card',
        subtitle:
          'Stage the latest Luma3DS boot.firm, boot.3dsx, and GodMode9.firm onto this card for an already-modded (boot9strap) 3DS.',
        recommended: true,
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/luma-3ds.svg',
        previewCaption: 'Clean Luma3DS v13.5 + GodMode9 payload ready for an already-modded 3DS',
        bestFor: 'Setting up a replacement or fresh SD card for a 3DS that already has boot9strap',
        uiStyle: 'Luma3DS + GodMode9',
        sdSupport: 'FAT32 up to 128 GB+',
        keyStrength: 'Gets an already-modded 3DS booting straight to Luma3DS',
        tradeoffSummary: 'Unmodded stock consoles need Soundhax/MSET9 on a /Nintendo 3DS initialized card',
        capabilities: [
          { label: 'Luma3DS v13.5', status: 'yes' },
          { label: 'Homebrew Launcher', status: 'yes' },
          { label: 'GodMode9 Payload', status: 'yes' },
          { label: 'Existing Files Untouched', status: 'yes' },
        ],
        features: [
          {
            title: 'Verified Core CFW Files',
            detail: 'Extracts official boot.firm and boot.3dsx from LumaTeam/Luma3DS with SHA-256 verification.',
          },
          {
            title: 'GodMode9 Payload Included',
            detail: 'Places GodMode9.firm into /luma/payloads so you can hold (Start) on boot for NAND backups and title tools.',
          },
        ],
        whatsInstalled: ['/boot.firm (Luma3DS)', '/boot.3dsx (Homebrew Launcher)', '/luma/payloads/GodMode9.firm'],
        pros: ['Fast, clean setup for an already-modded 3DS SD card'],
        cons: ['Unmodded stock 3DS must boot once with the SD card first so /Nintendo 3DS exists'],
        steps: [STEP_BACKUP, STEP_STAGE_LUMA_UPDATE, STEP_CONSOLE_LUMA_UPDATE],
      },
    ];
  }

  if (!report.is_3ds_card) return [];

  if (report.recommended_track === 'a9lh_to_b9s_migration') {
    return [
      {
        id: 'a9lh-guidance',
        title: 'A9LH → boot9strap Upgrade Required',
        subtitle: 'Your card has arm9loaderhax without MenuHax. Back up first and follow the A9LH-to-B9S path.',
        recommended: true,
        estimatedTime: '~10 min',
        sdSwaps: '1–2 swaps',
        previewImage: '/previews/luma-3ds.svg',
        previewCaption: 'Safely upgrades legacy arm9loaderhax to modern boot9strap + Luma3DS',
        bestFor: 'Consoles already running 2016 arm9loaderhax (blue LED flashes without SD)',
        uiStyle: 'boot9strap + Luma3DS',
        sdSupport: 'FAT32 SD/SDHC/SDXC',
        keyStrength: 'Avoids incompatible Soundhax payloads on A9LH units',
        tradeoffSummary: 'Manual A9LH payload swap using 3ds.hacks.guide/a9lh-to-b9s',
        capabilities: [
          { label: 'Full SD Backup', status: 'yes' },
          { label: 'Console Check', status: 'yes' },
          { label: 'Soundhax Avoided', status: 'yes' },
          { label: '1-Click Auto Stage', status: 'partial' },
        ],
        features: [
          {
            title: 'Safety-First Card Backup',
            detail: 'Saves all games, saves, and legacy files to your Mac before any console action.',
          },
        ],
        whatsInstalled: ['Verified Mac backup of your full SD card'],
        pros: ['Safely upgrades legacy A9LH directly to boot9strap + Luma3DS v13.5'],
        cons: ['Uses 3ds.hacks.guide/a9lh-to-b9s for the A9LH payload swap'],
        steps: [STEP_BACKUP, STEP_CONSOLE_CHECK],
      },
    ];
  }

  if (report.cfw !== 'luma3ds') {
    if (report.has_emunand_split) {
      return [
        {
          id: 'full-modernization',
          title: 'Full Modernization (SysNAND + Clean Setup)',
          subtitle: 'Upgrade from ReiNand/MenuHax to boot9strap + Luma3DS, move EmuNAND to SysNAND, and clean up.',
          recommended: true,
          estimatedTime: '~15–20 min',
          sdSwaps: '3 SD swaps',
          previewImage: '/previews/luma-3ds.svg',
          previewCaption: 'Modern Luma3DS v13.5 on SysNAND + full homebrew toolkit',
          bestFor: 'Best long-term setup — unifies saves on SysNAND and reclaims ~1.9 GB',
          uiStyle: 'Luma3DS + Full Homebrew Suite',
          sdSupport: 'All FAT32 SD sizes',
          keyStrength: 'Permanent B9S + unified SysNAND + modern apps + NAND backup',
          tradeoffSummary: 'Takes ~15–20 minutes across 3 SD swaps with GodMode9 restore',
          capabilities: [
            { label: 'boot9strap + Luma3DS', status: 'yes' },
            { label: 'Unified SysNAND', status: 'yes' },
            { label: 'Modern Homebrew Suite', status: 'yes' },
            { label: 'SysNAND Backup', status: 'yes' },
          ],
          features: [
            {
              title: 'Phase 1 — boot9strap + Luma3DS',
              detail: 'Clears legacy MenuHax extdata safely on SysNAND ID0 only, then installs permanent B9S via Soundhax.',
            },
            {
              title: 'Phase 2 — Move EmuNAND to SysNAND',
              detail: 'Stages GodMode9 so your existing EmuNAND games and saves transfer cleanly onto SysNAND.',
            },
            {
              title: 'Phase 3 — Finalize & Clean Up',
              detail: 'Installs Universal-Updater, FBI, Checkpoint, Anemone3DS, FTPD, creates a NAND backup, and quarantines 2016 clutter.',
            },
          ],
          whatsInstalled: ['/boot.firm & /boot.3dsx', '/boot9strap/ & /luma/payloads/GodMode9.firm', 'Universal-Updater, FBI, Checkpoint, Anemone3DS, FTPD', '/gm9/backups/ SysNAND backup'],
          pros: [
            'Boots straight into Luma3DS reliably without MenuHax',
            'Keeps all your games and saves directly on SysNAND',
            'Safe to run official System Updates afterward',
            'Installs Universal-Updater, Checkpoint, FTPD, and Anemone3DS',
          ],
          cons: ['Takes ~15–20 minutes across 3 SD swaps between Mac and 3DS'],
          steps: [
            STEP_BACKUP,
            STEP_CONSOLE_CHECK,
            STEP_STAGE_P1,
            STEP_CONSOLE_P1,
            STEP_STAGE_P2,
            STEP_CONSOLE_P2,
            makeStageP3(true),
            makeConsoleP3(true),
          ],
        },
        {
          id: 'cfw-only-keep-emunand',
          title: 'Upgrade CFW Only (Keep EmuNAND)',
          subtitle: 'Install boot9strap + Luma3DS and modern homebrew while leaving your existing EmuNAND split untouched.',
          recommended: false,
          estimatedTime: '~8–10 min',
          sdSwaps: '2 SD swaps',
          previewImage: '/previews/luma-keep-emu.svg',
          previewCaption: 'Modernizes CFW quickly while preserving your existing EmuNAND partition',
          bestFor: 'Best if you want fewer on-console steps and prefer keeping EmuNAND split',
          uiStyle: 'Luma3DS + Existing EmuNAND',
          sdSupport: 'All FAT32 SD sizes',
          keyStrength: 'Skips Phase 2 EmuNAND transfer & keeps legacy files intact',
          tradeoffSummary: 'Keeps ~1.9 GB hidden partition and dual ID0 folders',
          capabilities: [
            { label: 'boot9strap + Luma3DS', status: 'yes' },
            { label: 'Modern Homebrew Suite', status: 'yes' },
            { label: 'SysNAND Backup', status: 'yes' },
            { label: 'Unified SysNAND', status: 'no' },
          ],
          features: [
            {
              title: 'boot9strap + Luma3DS Install',
              detail: 'Replaces ReiNand + MenuHax with permanent boot9strap and Luma3DS while preserving EmuNAND.',
            },
          ],
          whatsInstalled: ['/boot.firm & /boot.3dsx', '/boot9strap/', 'Modern homebrew CIAs + SysNAND backup'],
          pros: ['Faster with fewer GodMode9 steps', 'Leaves existing EmuNAND partition intact'],
          cons: ['Keeps wasting ~1.9 GB on hidden EmuNAND'],
          steps: [
            STEP_BACKUP,
            STEP_CONSOLE_CHECK,
            STEP_STAGE_P1,
            STEP_CONSOLE_P1,
            makeStageP3(false),
            makeConsoleP3(false),
          ],
        },
      ];
    }

    return [
      {
        id: 'soundhax-single-nand',
        title: 'Install boot9strap + Luma3DS & Finalize',
        subtitle: 'Upgrade your 3DS to modern boot9strap + Luma3DS and install the modern homebrew suite.',
        recommended: true,
        estimatedTime: '~10 min',
        sdSwaps: '2 SD swaps',
        previewImage: '/previews/luma-3ds.svg',
        previewCaption: 'Clean single-NAND boot9strap + Luma3DS v13.5 upgrade',
        bestFor: 'Single-NAND 3DS setups ready for modern Luma3DS & homebrew',
        uiStyle: 'Luma3DS + Full Homebrew Suite',
        sdSupport: 'All FAT32 SD sizes',
        keyStrength: 'Complete permanent CFW upgrade with zero EmuNAND complexity',
        tradeoffSummary: 'Requires 2 SD swaps between Mac and 3DS',
        capabilities: [
          { label: 'boot9strap + Luma3DS', status: 'yes' },
          { label: 'Modern Homebrew Suite', status: 'yes' },
          { label: 'SysNAND Backup', status: 'yes' },
        ],
        features: [
          {
            title: 'Soundhax → SafeB9SInstaller',
            detail: 'Installs boot9strap + Luma3DS permanently onto SysNAND.',
          },
        ],
        whatsInstalled: ['/boot.firm & /boot.3dsx', '/boot9strap/', 'Modern homebrew CIAs + SysNAND backup'],
        pros: ['Permanent CFW on SysNAND', 'Full modern homebrew suite'],
        cons: ['Requires 2 SD swaps between Mac and 3DS'],
        steps: [
          STEP_BACKUP,
          STEP_CONSOLE_CHECK,
          STEP_STAGE_P1,
          STEP_CONSOLE_P1,
          makeStageP3(report.legacy_clutter.length > 0),
          makeConsoleP3(report.legacy_clutter.length > 0),
        ],
      },
    ];
  }

  if (report.has_emunand_split && !report.likely_emunand_migrated) {
    return [
      {
        id: 'finish-emunand-and-finalize',
        title: 'Move EmuNAND to SysNAND & Finalize',
        subtitle: 'Luma3DS is installed. Consolidate your EmuNAND onto SysNAND and finish modern setup.',
        recommended: true,
        estimatedTime: '~10 min',
        sdSwaps: '2 SD swaps',
        previewImage: '/previews/luma-3ds.svg',
        previewCaption: 'Consolidates EmuNAND onto SysNAND and installs modern CIAs',
        bestFor: 'Finishing the migration once Luma3DS is already installed',
        uiStyle: 'Luma3DS SysNAND + Homebrew Suite',
        sdSupport: 'All FAT32 SD sizes',
        keyStrength: 'Brings EmuNAND games onto SysNAND + installs modern suite',
        tradeoffSummary: 'Requires running GodMode9 Restore SysNAND (safe) on-console',
        capabilities: [
          { label: 'Unified SysNAND', status: 'yes' },
          { label: 'GodMode9 + Finalize', status: 'yes' },
          { label: 'SysNAND Backup', status: 'yes' },
        ],
        features: [
          {
            title: 'GodMode9 EmuNAND Restore',
            detail: 'Transfers games, saves, and tickets safely from EmuNAND into SysNAND.',
          },
        ],
        whatsInstalled: ['/luma/payloads/GodMode9.firm', '/gm9/scripts/finalize.gm9', 'Modern homebrew CIAs + SysNAND backup'],
        pros: ['Consolidates games into SysNAND', 'Reclaims hidden partition space'],
        cons: ['Requires running GodMode9 Restore SysNAND (safe) on-console'],
        steps: [
          STEP_BACKUP,
          STEP_STAGE_P2,
          STEP_CONSOLE_P2,
          makeStageP3(report.legacy_clutter.length > 0),
          makeConsoleP3(report.legacy_clutter.length > 0),
        ],
      },
      {
        id: 'update-luma-keep-emunand',
        title: 'Update Luma3DS Only (Keep EmuNAND)',
        subtitle: 'Update boot.firm and GodMode9 without migrating EmuNAND.',
        recommended: false,
        estimatedTime: '~2 min',
        sdSwaps: '1 SD swap',
        previewImage: '/previews/luma-keep-emu.svg',
        previewCaption: 'Quick binary refresh of Luma3DS & GodMode9',
        bestFor: 'Fastest CFW update when you want zero NAND or folder changes',
        uiStyle: 'Luma3DS Binary Refresh',
        sdSupport: 'All FAT32 SD sizes',
        keyStrength: '1-swap update of boot.firm, boot.3dsx & GodMode9',
        tradeoffSummary: 'Leaves EmuNAND split and legacy clutter untouched',
        capabilities: [
          { label: 'Latest Luma3DS', status: 'yes' },
          { label: 'Zero NAND Changes', status: 'yes' },
          { label: 'Unified SysNAND', status: 'no' },
        ],
        features: [
          {
            title: 'Core CFW Binary Update',
            detail: 'Updates boot.firm and boot.3dsx to the latest LumaTeam release.',
          },
        ],
        whatsInstalled: ['/boot.firm', '/boot.3dsx', '/luma/payloads/GodMode9.firm'],
        pros: ['Very fast, zero NAND changes'],
        cons: ['Leaves EmuNAND split intact'],
        steps: [STEP_BACKUP, STEP_STAGE_LUMA_UPDATE, STEP_CONSOLE_LUMA_UPDATE],
      },
    ];
  }

  const finalizeRecommended = report.recommended_track === 'finalize_pending';
  const cleanupCount = report.legacy_clutter.length;
  const bothCfwPresent = report.has_boot_firm && report.has_godmode9;
  const cfwState = softwareStatus?.cfw_state;
  const cfwUpToDate = cfwState === 'up_to_date';
  const cfwUpdateAvail = cfwState === 'update_available';

  let lumaPlanTitle = 'Update Luma3DS & GodMode9';
  let lumaPlanSubtitle =
    'Fetch and verify the latest Luma3DS boot.firm, boot.3dsx, and GodMode9 payload.';
  let lumaPlanBadge: string | undefined;
  let lumaPlanCta: string | undefined;
  let lumaPlanRecommended = !finalizeRecommended;

  if (bothCfwPresent && !finalizeRecommended) {
    if (cfwUpToDate) {
      lumaPlanTitle = 'Luma3DS & GodMode9';
      lumaPlanSubtitle =
        softwareStatus?.cfw_detail ??
        'Installed Luma3DS and GodMode9 match the latest releases.';
      lumaPlanBadge = 'Up to Date';
      lumaPlanCta = 'Re-verify';
      lumaPlanRecommended = false;
    } else if (cfwUpdateAvail) {
      lumaPlanTitle = 'Update Luma3DS & GodMode9';
      lumaPlanSubtitle =
        softwareStatus?.cfw_detail ?? 'A newer Luma3DS or GodMode9 release is available.';
      lumaPlanBadge = 'Update Available';
      lumaPlanCta = 'Update';
      lumaPlanRecommended = true;
    } else {
      const lTxt = report.luma_version ? `Luma3DS v${report.luma_version}` : 'Luma3DS';
      const gTxt = report.godmode9_version ? `GodMode9 v${report.godmode9_version}` : 'GodMode9';
      lumaPlanTitle = 'Luma3DS & GodMode9';
      lumaPlanSubtitle =
        softwareStatus?.cfw_detail ?? `${lTxt} & ${gTxt} are already installed on this card.`;
      lumaPlanBadge = 'Installed';
      lumaPlanCta = 'Check / Update';
      lumaPlanRecommended = false;
    }
  }

  const plans: ProposedPlan[] = [
    makeAura3dsSignaturePlan(report, softwareStatus),
    {
      id: 'finalize-refresh',
      title: cleanupCount > 0 ? 'Run Finalizing Setup & Clean Up' : 'Run Finalizing Setup',
      subtitle:
        cleanupCount > 0
          ? `Stage Finalizing Setup to install FBI, Universal-Updater, Checkpoint, FTPD, and Anemone3DS, and quarantine ${cleanupCount} legacy items.`
          : 'Stage Finalizing Setup to install/refresh FBI, Universal-Updater, Checkpoint, FTPD, and Anemone3DS.',
      recommended: finalizeRecommended,
      estimatedTime: '~15–60 min',
      sdSwaps: '1 SD swap',
      previewImage: '/previews/luma-3ds.svg',
      previewCaption: 'Installs modern homebrew CIAs, NAND backup & clears legacy clutter',
      bestFor: 'Complete modern 3DS software toolkit + clean SysNAND backup',
      uiStyle: 'Full Modern HOME Menu Suite',
      sdSupport: 'All FAT32 SD sizes',
      keyStrength: 'Installs all essential apps & makes a clean SysNAND backup',
      tradeoffSummary: 'On-console GodMode9 script takes 5–60 min depending on NAND backup',
      capabilities: [
        { label: 'Universal-Updater & FBI', status: 'yes' },
        { label: 'Checkpoint & FTPD', status: 'yes' },
        { label: 'SysNAND Backup', status: 'yes' },
      ],
      features: [
        {
          title: 'Full Modern HOME Menu Suite',
          detail: 'Installs Universal-Updater, FBI, Checkpoint, Anemone3DS, FTPD, and Homebrew Launcher wrapper.',
        },
        {
          title: 'Automated SysNAND Backup',
          detail: 'Dumps essential.exefs and your SysNAND image into /gm9/backups for full brick protection.',
        },
      ],
      whatsInstalled: ['/luma/payloads/x_finalize_helper.firm', '/finalize.romfs', 'Modern HOME Menu CIAs + /gm9/backups/'],
      pros: [
        'Installs the full modern homebrew suite and creates a clean SysNAND backup',
        ...(cleanupCount > 0
          ? [`Safely quarantines ${cleanupCount} legacy 2016 files & /3ds tools`]
          : []),
      ],
      cons: ['Takes a few extra minutes running the script in GodMode9'],
      steps: [
        STEP_BACKUP,
        makeStageP3(cleanupCount > 0),
        makeConsoleP3(cleanupCount > 0),
      ],
    },
    {
      id: 'luma-quick-update',
      title: lumaPlanTitle,
      subtitle: lumaPlanSubtitle,
      recommended: lumaPlanRecommended,
      isInstalled: bothCfwPresent,
      isUpToDate: cfwUpToDate,
      updateAvailable: cfwUpdateAvail,
      statusBadge: lumaPlanBadge,
      ctaLabel: lumaPlanCta,
      estimatedTime: '~2 min',
      sdSwaps: '1 SD swap',
      previewImage: '/previews/luma-3ds.svg',
      previewCaption: 'Quick binary refresh of Luma3DS & GodMode9',
      bestFor: 'Fast routine CFW maintenance when your homebrew suite is already installed',
      uiStyle: 'Core CFW Maintenance',
      sdSupport: 'All FAT32 SD sizes',
      keyStrength: '2-minute verified update of boot.firm, boot.3dsx & GodMode9',
      tradeoffSummary: 'Does not install missing HOME Menu CIAs or clean clutter',
      capabilities: [
        { label: 'Latest Luma3DS', status: 'yes' },
        { label: 'GodMode9 Payload', status: 'yes' },
        { label: 'Non-Destructive', status: 'yes' },
      ],
      features: [
        {
          title: 'Latest Official Luma3DS Release',
          detail: 'Keeps boot.firm and boot.3dsx current for Nintendo System Updates.',
        },
      ],
      whatsInstalled: ['/boot.firm', '/boot.3dsx', '/luma/payloads/GodMode9.firm'],
      pros: ['Keeps CFW compatible with the latest 3DS firmware', 'Fast, non-destructive update'],
      cons: ['Does not install missing homebrew CIAs or remove legacy /3ds clutter'],
      steps: [STEP_BACKUP, STEP_STAGE_LUMA_UPDATE, STEP_CONSOLE_LUMA_UPDATE],
    },
  ];

  plans.sort((a, b) => Number(Boolean(b.isAuraSignature)) - Number(Boolean(a.isAuraSignature)) || Number(b.recommended) - Number(a.recommended));

  if (report.has_emunand_split) {
    plans.push({
      id: 'revisit-move-emunand',
      title: 'Re-run Move EmuNAND to SysNAND',
      subtitle: 'Only needed if your games did not move to SysNAND yet or you want to format out the old hidden EmuNAND partition.',
      recommended: false,
      estimatedTime: '~10 min',
      sdSwaps: '2 SD swaps',
      previewImage: '/previews/luma-keep-emu.svg',
      previewCaption: 'Re-stage GodMode9 to transfer EmuNAND or format old hidden partition',
      bestFor: 'Reclaiming hidden EmuNAND space or re-running Restore SysNAND (safe)',
      uiStyle: 'GodMode9 Utility Flow',
      sdSupport: 'All FAT32 SD sizes',
      keyStrength: 'Stages GodMode9 scripts for EmuNAND transfer or SD reformat',
      tradeoffSummary: 'Unnecessary if your games already appear under SysNAND',
      capabilities: [
        { label: 'GodMode9 Scripts', status: 'yes' },
        { label: 'Reclaim Partition', status: 'yes' },
      ],
      features: [
        {
          title: 'GodMode9 EmuNAND Tools',
          detail: 'Lets you re-run Restore SysNAND (safe) or SD format menu in GodMode9 after backing up.',
        },
      ],
      whatsInstalled: ['/luma/payloads/GodMode9.firm', '/gm9/scripts/', 'Finalizing Setup helper'],
      pros: ['Lets you re-run Restore SysNAND (safe) or SD format menu in GodMode9'],
      cons: ['Not needed if your EmuNAND games already appear on SysNAND'],
      steps: [
        STEP_BACKUP,
        STEP_STAGE_P2,
        STEP_CONSOLE_P2,
        makeStageP3(cleanupCount > 0),
        makeConsoleP3(cleanupCount > 0),
      ],
    });
  }

  return plans;
}
