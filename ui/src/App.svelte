<script lang="ts">
  import { onMount } from 'svelte';
  import {
    browseCard,
    buildMigrationPlan,
    checkUpstreamReleases,
    ejectVolume,
    getActiveVolumeJob,
    getBuiltinPacks,
    inspectCard,
    isTauriRuntime,
    listVolumes,
    onProgress,
    pickFolder,
    pickUf2File,
    readConfigFile,
    revealInFinder,
    runBackupCard,
    runExecutePlan,
    runResumeBackupCard,
    saveConfigFile,
    stageAura3dsToSd,
    stageLocalUf2,
  } from './lib/api';
  import type { ProposedPlan } from './lib/plans';
  import Badge from './lib/ui/Badge.svelte';
  import Button from './lib/ui/Button.svelte';
  import Icon from './lib/ui/Icon.svelte';
  import Modal from './lib/ui/Modal.svelte';
  import Spinner from './lib/ui/Spinner.svelte';
  import BrowseCardView from './lib/views/BrowseCardView.svelte';
  import GuidedFlowView from './lib/views/GuidedFlowView.svelte';
  import OverviewAndPlansView from './lib/views/OverviewAndPlansView.svelte';
  import ProfilesView from './lib/views/ProfilesView.svelte';
  import Push3dsView from './lib/views/Push3dsView.svelte';
  import SwitcherView from './lib/views/SwitcherView.svelte';
  import {
    formatBytes,
    isDsFlashcartTarget,
    type BackupMode,
    type BackupReport,
    type CardInventory,
    type CardReport,
    type ConfigSaveReport,
    type ConsoleCheckInput,
    type DeviceTarget,
    type ExecutionReport,
    type MigrationPhaseId,
    type MigrationPlan,
    type PackBundle,
    type ProgressEvent,
    type ResolvedArtifact,
    type VolumeInfo,
  } from './lib/types';

  let volumes = $state<VolumeInfo[]>([]);
  let selectedPath = $state<string | null>(null);
  let targetOverride = $state<DeviceTarget | null>(null);
  let report = $state<CardReport | null>(null);
  let inspectError = $state<string | null>(null);

  let activeTab = $state<'overview' | 'switcher' | 'profiles' | 'browse' | 'push3ds'>('overview');
  let auraStageBusy = $state(false);
  let auraStageNotice = $state<string | null>(null);
  let auraStageError = $state<string | null>(null);
  let softwareStatusRefreshKey = $state(0);
  let inventory = $state<CardInventory | null>(null);
  let browsing = $state(false);
  let browseError = $state<string | null>(null);

  let selectedPlan = $state<ProposedPlan | null>(null);
  let stepIndex = $state(0);

  let consoleCheck = $state<ConsoleCheckInput>({
    boot_without_sd: 'unknown',
    firmware_version: null,
    region_override: null,
    model_override: null,
    sysnand_id0_override: null,
  });

  let artifacts = $state<Record<string, ResolvedArtifact>>({});
  let upstreamWarnings = $state<string[]>([]);
  let fetchingUpstream = $state(false);
  let fetchError = $state<string | null>(null);

  let builtPlan = $state<MigrationPlan | null>(null);
  let planning = $state(false);
  let planError = $state<string | null>(null);

  let backupMode = $state<BackupMode>('full');
  let backupReport = $state<BackupReport | null>(null);
  let manualBackupConfirmed = $state(false);
  let backupBusy = $state(false);
  let backupError = $state<string | null>(null);

  let scanning = $state(false);
  let executing = $state(false);
  let execError = $state<string | null>(null);
  let execReport = $state<ExecutionReport | null>(null);
  let progress = $state<ProgressEvent | null>(null);

  let ejecting = $state(false);
  let ejectMessage = $state<string | null>(null);
  let packOpen = $state(false);
  let packBundles = $state<PackBundle[]>([]);
  let activePackIdx = $state(0);
  let mainEl: HTMLElement | undefined = $state();

  const selectedVolume = $derived(volumes.find((v) => v.path === selectedPath) ?? null);
  const canUseSwitcher = $derived(isDsFlashcartTarget(report?.target));
  const canUseProfiles = $derived(
    Boolean(report && report.target !== 'dspico_uf2' && report.target !== 'unknown'),
  );
  const canUseBrowse = $derived(Boolean(report && report.target !== 'dspico_uf2'));

  function scrollMainToTop() {
    mainEl?.scrollTo({ top: 0, behavior: 'instant' });
  }

  $effect(() => {
    selectedPath;
    activeTab;
    selectedPlan?.id;
    stepIndex;
    scrollMainToTop();
  });

  $effect(() => {
    if (activeTab === 'switcher' && !canUseSwitcher) {
      activeTab = 'overview';
    } else if (activeTab === 'profiles' && !canUseProfiles) {
      activeTab = 'overview';
    } else if (activeTab === 'browse' && !canUseBrowse) {
      activeTab = 'overview';
    }
  });

  function targetBadgeInfo(target: DeviceTarget): { label: string; tone: 'accent' | 'info' } | null {
    switch (target) {
      case 'nintendo_3ds':
        return { label: '3DS', tone: 'accent' };
      case 'm3ds_real':
        return { label: 'M3DS', tone: 'accent' };
      case 'm3i_zero_g003':
        return { label: 'G003', tone: 'accent' };
      case 'dspico_sd':
        return { label: 'DSpico', tone: 'accent' };
      case 'dspico_uf2':
        return { label: 'RPI-RP2', tone: 'info' };
      case 'ace3ds_r4ils':
        return { label: 'Ace3DS', tone: 'accent' };
      case 'dstti_demon':
      case 'dstti_clone':
        return { label: 'DSTTi', tone: 'accent' };
      case 'r4ids_cn':
      case 'r4_original':
        return { label: 'R4', tone: 'accent' };
      case 'acekard2i':
        return { label: 'Acekard', tone: 'accent' };
      case 'bl2ck_clone':
        return { label: 'BL2CK', tone: 'accent' };
      case 'supercard_dsone':
        return { label: 'DSONE', tone: 'accent' };
      case 'supercard_dstwo':
        return { label: 'DSTWO', tone: 'accent' };
      case 'ezflash_parallel':
        return { label: 'EZ-Flash', tone: 'accent' };
      case 'cyclods_edge':
        return { label: 'Cyclo/EDGE', tone: 'accent' };
      case 'stargate3ds':
        return { label: 'Stargate', tone: 'accent' };
      default:
        return null;
    }
  }

  async function refreshVolumes(autoSelect = true) {
    scanning = true;
    try {
      const list = await listVolumes();
      volumes = list;
      if (autoSelect && !selectedPath) {
        const preferred =
          list.find((v) => v.detected_target && v.detected_target !== 'unknown') ?? list[0];
        if (preferred) {
          await selectCard(preferred.path);
        }
      }
    } catch (e) {
      inspectError = String(e);
    } finally {
      scanning = false;
    }
  }

  async function selectCard(path: string, overrideArg?: DeviceTarget | null) {
    const switchingCard = path !== selectedPath;
    const nextOverride = overrideArg !== undefined ? overrideArg : switchingCard ? null : targetOverride;
    const switchingTarget = nextOverride !== targetOverride;
    selectedPath = path;
    targetOverride = nextOverride;
    inspectError = null;
    scanning = true;
    if (switchingCard || switchingTarget) {
      selectedPlan = null;
      stepIndex = 0;
      builtPlan = null;
      planError = null;
      execReport = null;
      execError = null;
      artifacts = {};
      upstreamWarnings = [];
      fetchError = null;
    }
    if (switchingCard) {
      backupReport = null;
      manualBackupConfirmed = false;
      backupError = null;
      ejectMessage = null;
      inventory = null;
      browseError = null;
    }
    try {
      report = await inspectCard(path, nextOverride);
      if (activeTab === 'browse' && report.target !== 'dspico_uf2') {
        void loadInventory(path);
      }
    } catch (e) {
      report = null;
      inspectError = String(e);
    } finally {
      scanning = false;
    }
  }

  async function loadInventory(path: string) {
    browsing = true;
    browseError = null;
    try {
      inventory = await browseCard(path);
    } catch (e) {
      browseError = String(e);
    } finally {
      browsing = false;
    }
  }

  function handleOpenBrowse() {
    selectedPlan = null;
    activeTab = 'browse';
    if (selectedPath && !inventory && !browsing) {
      void loadInventory(selectedPath);
    }
  }

  async function handleSaveConfig(relPath: string, content: string): Promise<ConfigSaveReport> {
    if (!selectedPath) {
      throw new Error('No SD card selected.');
    }
    const res = await saveConfigFile(selectedPath, relPath, content);
    // Refresh card diagnosis & inventory so Overview warnings reflect updated config.
    await Promise.all([selectCard(selectedPath, targetOverride), loadInventory(selectedPath)]);
    return res;
  }

  async function handleChooseFolder() {
    const picked = await pickFolder('Select 3DS / Flashcart SD Card Folder');
    if (picked) {
      await selectCard(picked);
    }
  }

  async function handleFetchUpstream() {
    if (!report) return;
    fetchingUpstream = true;
    fetchError = null;
    try {
      const region =
        consoleCheck.region_override && consoleCheck.region_override !== 'unknown'
          ? consoleCheck.region_override
          : report.region;
      const model =
        consoleCheck.model_override && consoleCheck.model_override !== 'unknown'
          ? consoleCheck.model_override
          : report.model;
      const currentStep = selectedPlan?.steps[stepIndex];
      const res = await checkUpstreamReleases(
        report.target,
        region,
        model,
        consoleCheck.firmware_version,
        currentStep?.phase,
      );
      artifacts = res.artifacts;
      upstreamWarnings = res.warnings;

      if (currentStep?.kind === 'stage_phase' && currentStep.phase) {
        await handleBuildPlan(currentStep.phase, Boolean(currentStep.includeCleanup));
      }
    } catch (e) {
      fetchError = String(e);
    } finally {
      fetchingUpstream = false;
    }
  }

  async function handleStageLocalUf2() {
    if (!report) return;
    const picked = await pickUf2File();
    if (!picked) return;
    fetchingUpstream = true;
    fetchError = null;
    try {
      const art = await stageLocalUf2(picked);
      artifacts = { ...artifacts, custom_local_uf2: art };
      const currentStep = selectedPlan?.steps[stepIndex];
      if (currentStep?.kind === 'stage_phase' && currentStep.phase) {
        await handleBuildPlan(currentStep.phase, Boolean(currentStep.includeCleanup));
      }
    } catch (e) {
      fetchError = String(e);
    } finally {
      fetchingUpstream = false;
    }
  }

  async function handleBuildPlan(phase: MigrationPhaseId, includeCleanup: boolean) {
    if (!report) return;
    planning = true;
    planError = null;
    execReport = null;
    execError = null;
    try {
      builtPlan = await buildMigrationPlan(report, consoleCheck, phase, artifacts, includeCleanup);
    } catch (e) {
      builtPlan = null;
      planError = String(e);
    } finally {
      planning = false;
    }
  }

  async function handleStartBackup() {
    if (!selectedPath) return;
    const dest = await pickFolder('Select Backup Destination Folder (on Mac)');
    if (!dest) return;
    backupBusy = true;
    backupError = null;
    progress = null;
    try {
      backupReport = await runBackupCard(selectedPath, dest, backupMode);
    } catch (e) {
      backupError = String(e);
    } finally {
      backupBusy = false;
    }
  }

  async function handleResumeBackup(existingDir?: string) {
    if (!selectedPath) return;
    const dir =
      existingDir ?? (await pickFolder('Select Partial Aura Lens Backup Folder to Resume'));
    if (!dir) return;
    backupBusy = true;
    backupError = null;
    progress = null;
    try {
      backupReport = await runResumeBackupCard(selectedPath, dir, backupMode);
    } catch (e) {
      backupError = String(e);
    } finally {
      backupBusy = false;
    }
  }

  async function handleExecutePlan(confirmWrites: boolean, confirmDeletes: boolean) {
    if (!selectedPath || !builtPlan) return;
    executing = true;
    execError = null;
    progress = null;
    try {
      execReport = await runExecutePlan(
        selectedPath,
        builtPlan,
        artifacts,
        confirmWrites,
        confirmDeletes,
      );
      if (
        builtPlan.phase !== 'dspico_uf2_flash' &&
        builtPlan.phase !== 'dspico_uf2_devkit' &&
        builtPlan.phase !== 'dspico_uf2_custom'
      ) {
        report = await inspectCard(selectedPath, targetOverride);
      }
    } catch (e) {
      execError = String(e);
    } finally {
      executing = false;
    }
  }

  async function handleEject() {
    if (!selectedPath) return;
    const activeJob = await getActiveVolumeJob(selectedPath);
    if (activeJob) {
      ejectMessage = `Cannot eject SD card while '${activeJob.operation}' is still running${activeJob.timedOut ? ' (timed out — waiting for SD writer thread to exit)' : ''}. Wait for the background SD operation to finish.`;
      return;
    }
    ejecting = true;
    try {
      ejectMessage = await ejectVolume(selectedPath);
      await refreshVolumes(false);
    } catch (e) {
      ejectMessage = String(e);
    } finally {
      ejecting = false;
    }
  }

  function handleSelectPlan(plan: ProposedPlan) {
    activeTab = 'overview';
    selectedPlan = plan;
    stepIndex = 0;
    artifacts = {};
    upstreamWarnings = [];
    fetchError = null;
    builtPlan = null;
    planError = null;
    execReport = null;
    execError = null;
    ejectMessage = null;
  }

  function handleSelectStep(idx: number) {
    if (!selectedPlan) return;
    stepIndex = Math.max(0, Math.min(idx, selectedPlan.steps.length - 1));
    builtPlan = null;
    planError = null;
    execReport = null;
    execError = null;
    ejectMessage = null;
  }

  async function handleOpenPack() {
    if (packBundles.length === 0) {
      packBundles = await getBuiltinPacks();
    }
    packOpen = true;
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    void refreshVolumes(true);
    void getBuiltinPacks().then((bundles) => {
      packBundles = bundles;
    });
    void onProgress((ev) => {
      progress = ev;
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  });
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="brand">
      <img src="/app-icon.png" alt="" class="brand-icon" width="36" height="36" />
      <div>
        <div class="brand-title">Aura Lens</div>
        <div class="brand-sub">DS &amp; 3DS Upgrader</div>
      </div>
    </div>

    {#if !isTauriRuntime()}
      <div class="notice info" style="font-size: 12px; padding: 8px 10px;">
        Preview mode (mock card).
      </div>
    {/if}

    <div class="side-section">
      <div class="side-head">
        <span>SD Card</span>
        <Button variant="ghost" size="xs" loading={scanning} onclick={() => refreshVolumes(false)}>
          {#if !scanning}
            <Icon name="refresh" size={13} />
          {/if}
        </Button>
      </div>

      <div class="vol-list">
        {#each volumes as vol}
          {@const badge = targetBadgeInfo(vol.detected_target)}
          {@const usedRatio =
            vol.total_bytes > 0
              ? Math.max(0, Math.min(100, Math.round(((vol.total_bytes - vol.available_bytes) / vol.total_bytes) * 100)))
              : 0}
          <button
            type="button"
            class={`vol-btn ${selectedPath === vol.path ? 'active' : ''}`}
            onclick={() => selectCard(vol.path)}
          >
            <div class="vol-name">
              <span class="vol-label">
                <Icon name={vol.detected_target === 'dspico_uf2' ? 'cpu' : 'sd-card'} size={14} />
                <span class="vol-title">{vol.name}</span>
              </span>
              {#if badge}
                <Badge tone={badge.tone}>{badge.label}</Badge>
              {/if}
            </div>
            {#if vol.total_bytes > 0}
              <div class="vol-meta tnum muted">
                {formatBytes(vol.available_bytes)} free / {formatBytes(vol.total_bytes)}
              </div>
              <div class="vol-bar" aria-hidden="true">
                <div class="vol-bar-fill" style={`width: ${usedRatio}%;`}></div>
              </div>
            {/if}
          </button>
        {/each}
      </div>

      <div class="side-actions">
        <Button variant="secondary" size="xs" onclick={handleChooseFolder}>
          <Icon name="folder" size={13} />
          Folder…
        </Button>
        {#if selectedVolume}
          <Button variant="secondary" size="xs" loading={ejecting} onclick={handleEject}>
            {#if !ejecting}
              <Icon name="eject" size={13} />
            {/if}
            {ejecting ? 'Ejecting…' : 'Eject'}
          </Button>
        {/if}
      </div>
    </div>

    <nav class="side-section" aria-label="Workflow steps">
      <div class="side-head">
        <span>{selectedPlan ? 'Active Plan' : 'Workspace'}</span>
      </div>

      {#if !selectedPlan}
        <button
          type="button"
          class={`nav-item ${activeTab === 'overview' ? 'active' : ''}`}
          aria-current={activeTab === 'overview' ? 'page' : undefined}
          onclick={() => (activeTab = 'overview')}
        >
          <Icon name="grid" size={15} />
          <span>Overview &amp; Plans</span>
        </button>
        {#if canUseSwitcher}
          <button
            type="button"
            class={`nav-item ${activeTab === 'switcher' ? 'active' : ''}`}
            aria-current={activeTab === 'switcher' ? 'page' : undefined}
            onclick={() => (activeTab = 'switcher')}
          >
            <Icon name="swap" size={15} />
            <span>Lumen Switcher</span>
          </button>
        {/if}
        {#if canUseProfiles}
          <button
            type="button"
            class={`nav-item ${activeTab === 'profiles' ? 'active' : ''}`}
            aria-current={activeTab === 'profiles' ? 'page' : undefined}
            onclick={() => (activeTab = 'profiles')}
          >
            <Icon name="users" size={15} />
            <span>Profiles</span>
          </button>
        {/if}
        {#if canUseBrowse}
          <button
            type="button"
            class={`nav-item ${activeTab === 'browse' ? 'active' : ''}`}
            aria-current={activeTab === 'browse' ? 'page' : undefined}
            onclick={handleOpenBrowse}
          >
            <Icon name="sliders" size={15} />
            <span>Browse &amp; Configure</span>
          </button>
        {/if}
        <button
          type="button"
          class={`nav-item ${activeTab === 'push3ds' ? 'active' : ''}`}
          aria-current={activeTab === 'push3ds' ? 'page' : undefined}
          onclick={() => (activeTab = 'push3ds')}
        >
          <Icon name="download" size={15} />
          <span>Push to 3DS</span>
        </button>
      {:else}
        <button
          type="button"
          class="nav-item"
          onclick={() => {
            selectedPlan = null;
            stepIndex = 0;
          }}
        >
          <Icon name="arrow-left" size={14} />
          <span>Back to Options</span>
        </button>
        <ol class="step-nav">
          {#each selectedPlan.steps as st, idx}
            <li>
              <button
                type="button"
                class={`step-nav-btn ${idx === stepIndex ? 'active' : idx < stepIndex ? 'done' : ''}`}
                aria-current={idx === stepIndex ? 'step' : undefined}
                onclick={() => handleSelectStep(idx)}
              >
                <span class="step-num">
                  {#if idx < stepIndex}
                    <Icon name="check" size={11} />
                  {:else}
                    {idx + 1}
                  {/if}
                </span>
                <span>{st.shortLabel}</span>
              </button>
            </li>
          {/each}
        </ol>
      {/if}
    </nav>

    <div class="side-footer">
      <Button variant="ghost" size="xs" onclick={handleOpenPack}>
        <Icon name="package" size={13} />
        Pack Manifest (D-029)
      </Button>
    </div>
  </aside>

  <main class="main" bind:this={mainEl}>
    <header class="topbar">
      {#if selectedPlan}
        <div class="topbar-crumb">
          <Button
            variant="ghost"
            size="xs"
            onclick={() => {
              selectedPlan = null;
              stepIndex = 0;
            }}
          >
            <Icon name="arrow-left" size={14} />
            All Plans
          </Button>
          <span class="crumb-sep" aria-hidden="true">/</span>
          <h1 class="topbar-title-inline">{selectedPlan.title}</h1>
          {#if report}
            {@const topBadge = targetBadgeInfo(report.target)}
            {#if topBadge}
              <Badge tone={topBadge.tone}>{topBadge.label}</Badge>
            {/if}
          {/if}
        </div>
      {:else}
        <div class="topbar-heading">
          <h1>
            {activeTab === 'browse'
              ? 'Browse & Configure'
              : activeTab === 'switcher'
                ? 'Lumen Switcher'
                : activeTab === 'profiles'
                  ? 'Profiles'
                  : activeTab === 'push3ds'
                    ? 'Push to 3DS'
                    : 'Card Overview'}
          </h1>
          {#if selectedPath}
            <span class="path-pill mono" title={selectedPath}>{selectedPath}</span>
          {/if}
        </div>
      {/if}

      {#if selectedPath}
        <Button
          variant="secondary"
          size="sm"
          loading={scanning || browsing}
          onclick={() => selectCard(selectedPath!)}
        >
          {#if !scanning && !browsing}
            <Icon name="refresh" size={14} />
          {/if}
          {scanning || browsing ? 'Scanning…' : 'Re-scan'}
        </Button>
      {/if}
    </header>

    {#if !selectedPlan && activeTab === 'push3ds'}
      <Push3dsView cardPath={selectedPath} />
    {:else if inspectError}
      <div class="notice danger" style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <div class="notice-row">
          <span class="notice-icon"><Icon name="warning" size={16} /></span>
          <span>{inspectError}</span>
        </div>
        <Button
          variant="secondary"
          size="xs"
          loading={scanning}
          onclick={() => (selectedPath ? selectCard(selectedPath) : refreshVolumes(true))}
        >
          {#if !scanning}
            <Icon name="refresh" size={13} />
          {/if}
          {scanning ? 'Retrying…' : 'Retry Scan'}
        </Button>
      </div>
    {:else if scanning && !report}
      <div class="activity-banner">
        <Spinner size={16} />
        <span>Scanning SD card…</span>
      </div>
    {:else if !report}
      <section class="card empty-state view-enter">
        <img src="/previews/step-empty-card.svg" alt="SD card and USB flashcart ready" width="280" height="122" />
        <h2>No SD Card or Flashcart Selected</h2>
        <p class="muted">
          Insert a 3DS or flashcart microSD card, plug a DSpico in over USB, or choose a folder on your Mac to inspect.
        </p>
        <div class="empty-actions">
          <Button variant="primary" size="md" onclick={handleChooseFolder}>
            <Icon name="folder" size={15} />
            Choose SD Card Folder…
          </Button>
          <Button variant="secondary" size="md" loading={scanning} onclick={() => refreshVolumes(true)}>
            {#if !scanning}
              <Icon name="refresh" size={15} />
            {/if}
            Refresh Drives
          </Button>
        </div>
      </section>
    {:else if !selectedPlan && activeTab === 'switcher' && canUseSwitcher}
      <SwitcherView
        cardPath={selectedPath!}
        target={report.target}
        onChanged={() => selectedPath && selectCard(selectedPath, targetOverride)}
      />
    {:else if !selectedPlan && activeTab === 'profiles' && canUseProfiles}
      <ProfilesView
        cardPath={selectedPath!}
        onChanged={() => selectedPath && selectCard(selectedPath, targetOverride)}
      />
    {:else if !selectedPlan && activeTab === 'browse' && canUseBrowse}
      <BrowseCardView
        cardPath={selectedPath!}
        {inventory}
        loading={browsing}
        error={browseError}
        onRefresh={() => selectedPath && loadInventory(selectedPath)}
        onReveal={(absPath) => revealInFinder(absPath)}
        onReadConfig={(relPath) => readConfigFile(selectedPath!, relPath)}
        onSaveConfig={handleSaveConfig}
      />
    {:else if !selectedPlan}
      <OverviewAndPlansView
        {report}
        {targetOverride}
        {scanning}
        {softwareStatusRefreshKey}
        auraBusy={auraStageBusy}
        auraResultMessage={auraStageNotice}
        auraResultError={auraStageError}
        onChangeTarget={(t) => selectedPath && selectCard(selectedPath, t)}
        onSelectPlan={handleSelectPlan}
        onAuraAction={async (action) => {
          if (action === 'open_switcher_aura_lite' && canUseSwitcher) {
            activeTab = 'switcher';
            scrollMainToTop();
          } else if (action === 'open_push_3ds') {
            activeTab = 'push3ds';
            scrollMainToTop();
          } else if (action === 'stage_aura_3ds' && selectedPath) {
            auraStageBusy = true;
            auraStageNotice = null;
            auraStageError = null;
            try {
              const res = await stageAura3dsToSd(selectedPath);
              const parts = [res.staged_3dsx_rel, res.staged_cia_rel, res.staged_twl_bridge_rel].filter(Boolean);
              auraStageNotice = `Staged ${parts.join(', ')} (SHA-256 verified) — launch via Homebrew Launcher or install CIA on 3DS.`;
              await selectCard(selectedPath, targetOverride);
              softwareStatusRefreshKey += 1;
            } catch (err) {
              auraStageError = err instanceof Error ? err.message : String(err);
            } finally {
              auraStageBusy = false;
            }
          }
        }}
        onScrollTop={scrollMainToTop}
      />
    {:else}
      <GuidedFlowView
        plan={selectedPlan}
        {stepIndex}
        {report}
        {packBundles}
        {consoleCheck}
        {backupMode}
        {backupReport}
        {manualBackupConfirmed}
        {backupBusy}
        {backupError}
        {artifacts}
        {upstreamWarnings}
        {fetchingUpstream}
        {fetchError}
        {builtPlan}
        {planning}
        {planError}
        {executing}
        {execError}
        {execReport}
        {progress}
        {scanning}
        {ejecting}
        {ejectMessage}
        onBackToPlans={() => {
          selectedPlan = null;
          stepIndex = 0;
        }}
        onSelectStep={handleSelectStep}
        onUpdateCheck={(next) => {
          consoleCheck = next;
        }}
        onChangeBackupMode={(mode) => {
          backupMode = mode;
        }}
        onToggleManualBackup={(val) => {
          manualBackupConfirmed = val;
        }}
        onStartBackup={handleStartBackup}
        onResumeBackup={handleResumeBackup}
        onFetchUpstream={handleFetchUpstream}
        onStageLocalUf2={handleStageLocalUf2}
        onBuildPlan={handleBuildPlan}
        onExecutePlan={handleExecutePlan}
        onEject={handleEject}
        onRescan={() => selectedPath && selectCard(selectedPath, targetOverride)}
      />
    {/if}
  </main>
</div>

<Modal open={packOpen} title="Tau Omega Target Pack Manifests (D-029)" onclose={() => (packOpen = false)}>
  {#if packBundles.length > 0}
    <p class="muted" style="margin-top: 0;">
      Each declarative pack uses the same <span class="mono">HardwarePackManifest</span> +
      <span class="mono">StackPackManifest</span> + <span class="mono">SafetyNotice</span> schema as Tau Omega (<span class="mono">D-029</span>),
      making it ready to install into Tau Omega as a Tier D or Tier W plugin.
    </p>
    <div style="display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 10px;">
      {#each packBundles as bundle, idx}
        <Button
          variant={activePackIdx === idx ? 'primary' : 'secondary'}
          size="xs"
          onclick={() => (activePackIdx = idx)}
        >
          {bundle.hardware.short_name}
        </Button>
      {/each}
    </div>
    <pre class="pack-json mono">{JSON.stringify(packBundles[activePackIdx] ?? packBundles[0], null, 2)}</pre>
  {/if}
</Modal>

<style>
  .shell {
    display: grid;
    grid-template-columns: 248px 1fr;
    height: 100%;
    overflow: hidden;
  }

  .sidebar {
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    padding: 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    overflow: auto;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .brand-icon {
    width: 36px;
    height: 36px;
    display: block;
    flex-shrink: 0;
    object-fit: contain;
  }

  .brand-title {
    font-weight: 700;
    font-size: 15px;
  }

  .brand-sub {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .side-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .side-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 11px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .vol-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .vol-btn {
    text-align: left;
    padding: 8px 10px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text);
    cursor: pointer;
    font: inherit;
    display: flex;
    flex-direction: column;
    gap: 4px;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .vol-btn:hover {
    background: var(--bg-hover);
  }

  .vol-btn.active {
    border-color: var(--accent-solid);
    background: var(--accent-soft-bg);
  }

  .vol-name {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
    font-weight: 600;
    font-size: 13px;
  }

  .vol-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text);
  }

  .vol-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .vol-meta {
    font-size: 11px;
  }

  .vol-bar {
    width: 100%;
    height: 3px;
    border-radius: 999px;
    background: var(--border-subtle);
    overflow: hidden;
    margin-top: 1px;
  }

  .vol-bar-fill {
    height: 100%;
    background: var(--accent-solid);
    border-radius: 999px;
  }

  .side-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    font: inherit;
    font-size: 13px;
    font-weight: 550;
  }

  .nav-item:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .nav-item.active {
    background: var(--accent-soft-bg);
    color: var(--accent-soft-text);
    border-color: var(--accent-soft-border);
  }

  .step-nav {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .step-nav-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 8px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
  }

  .step-nav-btn:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .step-nav-btn.active {
    background: var(--accent-soft-bg);
    color: var(--accent-soft-text);
    border-color: var(--accent-soft-border);
    font-weight: 600;
  }

  .step-nav-btn.done {
    color: var(--text);
  }

  .step-num {
    width: 20px;
    height: 20px;
    border-radius: 999px;
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    flex-shrink: 0;
  }

  .step-nav-btn.active .step-num,
  .step-nav-btn.done .step-num {
    background: var(--accent-solid);
    color: var(--accent-on-solid);
    border-color: var(--accent-solid);
  }

  .side-footer {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .main {
    padding: 22px 28px;
    overflow: auto;
  }

  .topbar {
    max-width: 980px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    margin-bottom: 18px;
    min-height: 38px;
  }

  .topbar-heading {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .topbar h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .path-pill {
    font-size: 11.5px;
    color: var(--text-muted);
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    padding: 2px 10px;
    max-width: 340px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .topbar-crumb {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .crumb-sep {
    color: var(--text-muted);
    font-size: 13px;
  }

  .topbar-title-inline {
    margin: 0;
    font-size: 16px;
    font-weight: 680;
  }

  .empty-state {
    max-width: 560px;
    margin: 32px auto;
    padding: 32px 28px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
  }

  .empty-state img {
    display: block;
    width: 280px;
    max-width: 100%;
    height: auto;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    margin-bottom: 6px;
  }

  .empty-state h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 700;
  }

  .empty-state p {
    margin: 0;
    font-size: 13.5px;
    max-width: 440px;
  }

  .empty-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    justify-content: center;
    margin-top: 8px;
  }

  .pack-json {
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 12px;
    font-size: 12px;
    overflow: auto;
    max-height: 460px;
    margin: 0;
  }
</style>
