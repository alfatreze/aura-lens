<script lang="ts">
  import {
    HARDWARE_SETUP_OPTIONS,
    hardwareOptionForTarget,
    manualAlternativesForTarget,
    proposePlansForCard,
    safetyNoticeForTarget,
    summarizeCardIssues,
    type HardwareCategory,
    type HardwareSetupOption,
    type ProposedPlan,
  } from '../plans';
  import {
    check3dsSoftwareStatus,
    exportLibraryPlayCard,
    inspectCardHealth,
    pickFolder,
    revealInFinder,
    sweepAppleDouble,
  } from '../api';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import {
    formatBytes,
    type AppleDoubleSweepReport,
    type CardHealthReport,
    type CardReport,
    type DeviceTarget,
    type PlayCardExportReport,
    type ThreeDsSoftwareStatus,
  } from '../types';

  interface Props {
    report: CardReport;
    targetOverride: DeviceTarget | null;
    scanning?: boolean;
    softwareStatusRefreshKey?: number;
    auraBusy?: boolean;
    auraResultMessage?: string | null;
    auraResultError?: string | null;
    onChangeTarget: (target: DeviceTarget | null) => void;
    onSelectPlan: (plan: ProposedPlan) => void;
    onAuraAction?: (action: NonNullable<ProposedPlan['auraAction']>, plan: ProposedPlan) => void;
    onScrollTop?: () => void;
  }

  let {
    report,
    targetOverride,
    scanning = false,
    softwareStatusRefreshKey = 0,
    auraBusy = false,
    auraResultMessage = null,
    auraResultError = null,
    onChangeTarget,
    onSelectPlan,
    onAuraAction,
    onScrollTop,
  }: Props = $props();

  let showDirectory = $state(false);
  let pendingConfirmTarget = $state<DeviceTarget | null>(null);
  let searchQuery = $state('');
  let categoryFilter = $state<'all' | HardwareCategory>('all');
  let viewMode = $state<'cards' | 'compare'>('cards');
  let healthReport = $state<CardHealthReport | null>(null);
  let sweepPreview = $state<AppleDoubleSweepReport | null>(null);
  let sweepResult = $state<AppleDoubleSweepReport | null>(null);
  let sweepBusy = $state(false);
  let healthError = $state<string | null>(null);
  let playCardBusy = $state(false);
  let playCardReport = $state<PlayCardExportReport | null>(null);
  let playCardError = $state<string | null>(null);
  let softwareStatus = $state<ThreeDsSoftwareStatus | null>(null);

  const issues = $derived(summarizeCardIssues(report));
  const flaggedIssues = $derived(issues.filter((i) => i.severity !== 'info'));
  const plans = $derived(proposePlansForCard(report, softwareStatus));
  const manualAlternatives = $derived(manualAlternativesForTarget(report.target));
  const safetyNotice = $derived(safetyNoticeForTarget(report.target));
  const currentHardware = $derived(hardwareOptionForTarget(report.target));
  const pendingOption = $derived(
    pendingConfirmTarget ? hardwareOptionForTarget(pendingConfirmTarget) : null,
  );

  // Reset directory / confirmation state cleanly when inspecting a different SD card path or target
  let lastCardKey = $state<string | null>(null);
  let lastCardPath = $state<string | null>(null);
  $effect(() => {
    const path = report.card_path;
    const target = report.target;
    const cardKey = `${path}::${target}`;
    if (path !== lastCardPath) {
      lastCardPath = path;
      showDirectory = false;
      pendingConfirmTarget = null;
      searchQuery = '';
      categoryFilter = 'all';
      viewMode = 'cards';
    }
    if (cardKey !== lastCardKey) {
      lastCardKey = cardKey;
      sweepPreview = null;
      sweepResult = null;
      healthError = null;
      playCardReport = null;
      playCardError = null;
      if (target === 'dspico_uf2') {
        healthReport = null;
      } else {
        inspectCardHealth(path)
          .then((res) => {
            if (lastCardKey === cardKey) healthReport = res;
          })
          .catch((e) => {
            if (lastCardKey === cardKey) healthError = e instanceof Error ? e.message : String(e);
          });
      }
    }
  });

  $effect(() => {
    const path = report.card_path;
    const is3dsTarget = report.target === 'nintendo_3ds' && report.is_3ds_card;
    const _refreshTick = softwareStatusRefreshKey;
    softwareStatus = null;
    if (!is3dsTarget) return;
    let cancelled = false;
    check3dsSoftwareStatus(path)
      .then((res) => {
        if (!cancelled && lastCardPath === path && _refreshTick === softwareStatusRefreshKey) {
          softwareStatus = res;
        }
      })
      .catch(() => {
        if (!cancelled && lastCardPath === path) {
          softwareStatus = null;
        }
      });
    return () => {
      cancelled = true;
    };
  });

  async function handlePreviewSweep() {
    sweepBusy = true;
    healthError = null;
    try {
      sweepPreview = await sweepAppleDouble(report.card_path, true);
    } catch (e) {
      healthError = e instanceof Error ? e.message : String(e);
    } finally {
      sweepBusy = false;
    }
  }

  async function handleConfirmSweep() {
    sweepBusy = true;
    healthError = null;
    try {
      sweepResult = await sweepAppleDouble(report.card_path, false);
      sweepPreview = null;
      healthReport = await inspectCardHealth(report.card_path);
    } catch (e) {
      healthError = e instanceof Error ? e.message : String(e);
    } finally {
      sweepBusy = false;
    }
  }

  async function handleExportPlayCard() {
    const dest = await pickFolder('Select Destination Folder on Mac for Aura Play Card PNG');
    if (!dest) return;
    playCardBusy = true;
    playCardError = null;
    playCardReport = null;
    try {
      const cleanDest = dest.replace(/\/+$/, '');
      playCardReport = await exportLibraryPlayCard(report.card_path, `${cleanDest}/aura-play-card.png`);
    } catch (e) {
      playCardError = e instanceof Error ? e.message : String(e);
    } finally {
      playCardBusy = false;
    }
  }

  const directoryOpen = $derived(report.target === 'unknown' || showDirectory);

  // A bootloader is a different physical connection, never a manual SD profile.
  const availableHardware = $derived(HARDWARE_SETUP_OPTIONS.filter(option =>
    (option.target === 'dspico_uf2') === report.is_uf2_bootloader,
  ));
  const categoryCounts = $derived.by(() => {
    const counts: Record<'all' | HardwareCategory, number> = {
      all: availableHardware.length,
      modern: 0,
      r4_clones: 0,
      classic: 0,
      '3ds': 0,
    };
    for (const opt of availableHardware) {
      counts[opt.category] += 1;
    }
    return counts;
  });

  const categoryTabs: Array<{ id: 'all' | HardwareCategory; label: string }> = [
    { id: 'all', label: 'All' },
    { id: 'modern', label: 'Modern & Open-Source' },
    { id: 'r4_clones', label: 'R4 & Clones' },
    { id: 'classic', label: 'Classic & Premium' },
    { id: '3ds', label: 'Nintendo 3DS' },
  ];

  const filteredHardware = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    return availableHardware.filter((opt) => {
      if (categoryFilter !== 'all' && opt.category !== categoryFilter) return false;
      if (!q) return true;
      const haystack = [
        opt.title,
        opt.subtitle,
        ...opt.labelDomains,
        ...opt.highlights,
        ...opt.visualCues,
      ]
        .join(' ')
        .toLowerCase();
      return haystack.includes(q);
    });
  });

  const cfwLabels: Record<CardReport['cfw'], string> = {
    luma3ds: 'Luma3DS',
    rei_nand: 'ReiNand (2016)',
    menu_hax_only: 'MenuHax (2016)',
    arm9_loader_hax: 'arm9loaderhax',
    stock: 'Stock / Unmodded',
    unknown: 'Unrecognized Card',
  };

  function diagnosisHeading(r: CardReport): string {
    if (r.target === 'nintendo_3ds') {
      if (!r.is_3ds_card) return 'Nintendo 3DS (Fresh SD)';
      return `${cfwLabels[r.cfw]}${r.luma_version ? ` v${r.luma_version}` : ''}`;
    }
    if (r.target === 'unknown') return 'Card Not Auto-Detected';
    return hardwareOptionForTarget(r.target)?.title ?? 'Flashcart';
  }

  function openDirectory() {
    pendingConfirmTarget = null;
    showDirectory = true;
    onScrollTop?.();
  }

  function closeDirectory() {
    pendingConfirmTarget = null;
    showDirectory = false;
    onScrollTop?.();
  }

  function handleDirectoryCardClick(opt: HardwareSetupOption) {
    pendingConfirmTarget = opt.target;
    onScrollTop?.();
  }

  function confirmSelectedFlashcart() {
    if (!pendingConfirmTarget) return;
    const chosen = pendingConfirmTarget;
    pendingConfirmTarget = null;
    showDirectory = false;
    viewMode = 'cards';
    onChangeTarget(chosen);
    onScrollTop?.();
  }
</script>

<div class="overview-wrap">
  <!-- SCREEN 2: Visual Flashcart Confirmation Spotlight -->
  {#if pendingOption}
    <section class="card confirm-spotlight view-enter" aria-label="Confirm selected flashcart">
      <div class="confirm-header-bar">
        <Button
          variant="ghost"
          size="xs"
          onclick={() => {
            pendingConfirmTarget = null;
            showDirectory = true;
            onScrollTop?.();
          }}
        >
          <Icon name="arrow-left" size={14} />
          Back to Catalog
        </Button>
        <Badge tone="info">{pendingOption.badge}</Badge>
      </div>

      <div class="confirm-title-block">
        <div class="eyebrow">Visual Cart Check</div>
        <h2>Does this match your {pendingOption.title}?</h2>
        <p class="muted" style="margin: 4px 0 0; font-size: 13px;">
          Verify the shell shape, printed sticker URL, and physical cues before opening setup &amp; upgrade options.
        </p>
      </div>

      <div class="confirm-body">
        <div class="confirm-visual">
          <img src={pendingOption.previewImage} alt={pendingOption.title} />
        </div>

        <div class="confirm-info">
          <div class="cue-row">
            <span class="cue-icon"><Icon name="eye" size={15} /></span>
            <div class="cue-content">
              <div class="block-eyebrow">Printed Label / URLs</div>
              <div class="pill-row" style="margin-top: 5px;">
                {#each pendingOption.labelDomains as dom}
                  <Badge tone="neutral">{dom}</Badge>
                {/each}
              </div>
            </div>
          </div>

          <div class="cue-row">
            <span class="cue-icon"><Icon name="sparkles" size={15} /></span>
            <div class="cue-content">
              <div class="block-eyebrow">Physical Cues</div>
              <ul class="cue-list">
                {#each pendingOption.visualCues as cue}
                  <li>{cue}</li>
                {/each}
              </ul>
            </div>
          </div>

          <div class="cue-row">
            <span class="cue-icon"><Icon name="sd-card" size={15} /></span>
            <div class="cue-content">
              <div class="block-eyebrow">SD Requirement &amp; Supported Kernels</div>
              <div class="muted" style="font-size: 12.5px; margin-top: 3px;">
                {pendingOption.sdRequirement}
              </div>
              <div class="hw-tags" style="margin-top: 6px;">
                {#each pendingOption.highlights as tag}
                  <span class="hw-tag">{tag}</span>
                {/each}
              </div>
            </div>
          </div>

          {#if pendingOption.safetyWarning}
            <div class="notice warn notice-row" style="margin: 0;">
              <span class="notice-icon"><Icon name="warning" size={15} /></span>
              <div><strong>Hardware Safety:</strong> {pendingOption.safetyWarning}</div>
            </div>
          {/if}
        </div>
      </div>

      <div class="confirm-actions">
        <Button
          variant="secondary"
          size="md"
          onclick={() => {
            pendingConfirmTarget = null;
            showDirectory = true;
            onScrollTop?.();
          }}
        >
          <Icon name="arrow-left" size={14} />
          Choose Different Cart
        </Button>
        <Button variant="primary" size="md" onclick={confirmSelectedFlashcart}>
          Yes, Confirm &amp; View Options
          <Icon name="arrow-right" size={15} />
        </Button>
      </div>
    </section>

  <!-- SCREEN 1: Searchable, Categorized Flashcart & Console Directory -->
  {:else if directoryOpen}
    <section class="card directory-screen view-enter" aria-label="All supported flashcarts and consoles">
      <div class="dir-top-bar">
        <div class="dir-title-row">
          {#if report.target !== 'unknown'}
            <Button variant="ghost" size="xs" onclick={closeDirectory}>
              <Icon name="arrow-left" size={14} />
              Back
            </Button>
          {/if}
          <div>
            <h2 style="margin: 0;">Choose Your Flashcart or Console</h2>
            <p class="muted section-sub">
              {#if report.target === 'unknown'}
                This card wasn't auto-detected. Pick your hardware to inspect its visual check and safe options.
              {:else}
                Select any of the {availableHardware.length} supported profiles to verify it visually before viewing options.
              {/if}
            </p>
          </div>
        </div>
        {#if targetOverride !== null}
          <Button
            variant="secondary"
            size="xs"
            disabled={scanning}
            onclick={() => {
              onChangeTarget(null);
              closeDirectory();
            }}
          >
            Reset Auto-Detect
          </Button>
        {/if}
      </div>

      <div class="dir-controls">
        <div class="search-field">
          <span class="search-field-icon"><Icon name="search" size={15} /></span>
          <input
            type="search"
            aria-label="Search flashcarts by name or printed sticker URL"
            placeholder="Search by cart name or sticker URL (e.g. r4isdhc.com, r4ids.cn, ace3ds, dstwo, dspico…)"
            bind:value={searchQuery}
          />
          {#if searchQuery}
            <button
              type="button"
              class="search-clear-btn"
              aria-label="Clear search"
              onclick={() => (searchQuery = '')}
            >
              <Icon name="x" size={13} />
            </button>
          {/if}
        </div>
        <div class="pill-row">
          {#each categoryTabs.filter(tab => categoryCounts[tab.id]) as tab}
            <button
              type="button"
              class={`target-pill tnum ${categoryFilter === tab.id ? 'active' : ''}`}
              onclick={() => (categoryFilter = tab.id)}
            >
              {tab.label} ({categoryCounts[tab.id]})
            </button>
          {/each}
        </div>
      </div>

      {#if filteredHardware.length === 0}
        <div class="empty-search">
          <p class="muted" style="margin: 0;">
            No flashcart matched "{searchQuery}". Try searching by printed website URL or selecting All.
          </p>
          <Button
            variant="secondary"
            size="xs"
            onclick={() => {
              searchQuery = '';
              categoryFilter = 'all';
            }}
          >
            Clear Filters
          </Button>
        </div>
      {:else}
        <div class="hardware-grid">
          {#each filteredHardware as opt}
            <button
              type="button"
              class={`hardware-card ${report.target === opt.target ? 'current' : ''}`}
              disabled={scanning}
              onclick={() => handleDirectoryCardClick(opt)}
            >
              <div class="hw-preview-frame">
                <img src={opt.previewImage} alt={opt.title} loading="lazy" />
              </div>
              <div class="hw-body">
                <div class="hw-top">
                  <h4>{opt.title}</h4>
                  <Badge tone={opt.safetyWarning?.includes('CRITICAL') ? 'danger' : 'info'}>
                    {opt.badge}
                  </Badge>
                </div>
                <p class="muted hw-sub">{opt.subtitle}</p>
                <div class="hw-tags">
                  {#each opt.labelDomains.slice(0, 2) as dom}
                    <span class="hw-domain">{dom}</span>
                  {/each}
                </div>
                <div class="hw-cta">
                  <span>Inspect Cart</span>
                  <Icon name="arrow-right" size={14} />
                </div>
              </div>
            </button>
          {/each}
        </div>
      {/if}
    </section>

  <!-- SCREEN 3: Focused Card Diagnosis & Available Options -->
  {:else}
    <div class="overview-stack view-enter">
      <!-- Section 1: Compact Card Identity + Health Summary -->
      <section class="card summary-card">
        <div class="summary-top">
          <div class="summary-identity">
            {#if currentHardware}
              <button
                type="button"
                class="diag-thumb-btn"
                title="Click to switch flashcart or console"
                onclick={openDirectory}
              >
                <img src={currentHardware.previewImage} alt={currentHardware.title} />
              </button>
            {/if}
            <div>
              <div class="eyebrow">Card Diagnosis</div>
              <h2>{diagnosisHeading(report)}</h2>
              <div class="pill-row" style="margin-top: 6px;">
                {#if report.target === 'dspico_uf2'}
                  <Badge tone="accent">RP2040 USB</Badge>
                  <Badge>UF2 Bootloader</Badge>
                {:else if report.target === 'nintendo_3ds' && report.is_3ds_card}
                  <Badge tone={report.cfw === 'luma3ds' ? 'accent' : 'warn'}>
                    {report.cfw === 'luma3ds'
                      ? report.luma_version
                        ? `Luma3DS v${report.luma_version}`
                        : 'Modern CFW'
                      : 'Needs Update'}
                  </Badge>
                  {#if report.has_godmode9}
                    <Badge tone={softwareStatus?.cfw_state === 'update_available' ? 'warn' : 'accent'}>
                      {report.godmode9_version ? `GodMode9 v${report.godmode9_version}` : 'GodMode9'}
                    </Badge>
                  {/if}
                  {#if softwareStatus?.aura_state === 'up_to_date'}
                    <Badge tone="accent">Aura · Up to Date</Badge>
                  {:else if softwareStatus?.aura_state === 'update_available'}
                    <Badge tone="warn">Aura · Update Ready</Badge>
                  {:else if report.has_aura_3dsx || report.has_aura_cia_installed || report.has_aura_cia_staged}
                    <Badge tone="accent">Aura Installed</Badge>
                  {/if}
                  {#if report.has_emunand_split}
                    <Badge tone={report.likely_emunand_migrated ? 'neutral' : 'info'}>
                      {report.likely_emunand_migrated ? '2 ID0 Folders' : 'EmuNAND Split'}
                    </Badge>
                  {/if}
                  {#if report.region !== 'unknown'}
                    <Badge>{report.region.toUpperCase()}</Badge>
                  {/if}
                  {#if report.model !== 'unknown'}
                    <Badge>{report.model === 'new3ds' ? 'New 3DS' : 'Old 3DS'}</Badge>
                  {/if}
                {:else if report.target === 'nintendo_3ds'}
                  <Badge tone="info">Fresh SD Prep</Badge>
                {:else if report.detected_kernels.length > 0}
                  {#each report.detected_kernels as kernel}
                    <Badge tone="accent">{kernel}</Badge>
                  {/each}
                {:else}
                  <Badge tone="warn">No Kernel Yet</Badge>
                {/if}
              </div>
            </div>
          </div>

          <div class="summary-actions">
            {#if targetOverride !== null}
              <Button variant="ghost" size="xs" disabled={scanning} onclick={() => onChangeTarget(null)}>
                Reset Auto
              </Button>
            {/if}
            <Button variant="secondary" size="sm" disabled={scanning} onclick={openDirectory}>
              <Icon name="swap" size={14} />
              Change Hardware
            </Button>
          </div>
        </div>

        <p class="summary-text">{report.summary}</p>

        {#if safetyNotice || flaggedIssues.length > 0}
          <div class="health-alerts">
            {#if safetyNotice}
              <div class={`notice ${safetyNotice.severity} notice-row`}>
                <span class="notice-icon">
                  <Icon name={safetyNotice.severity === 'info' ? 'info' : 'warning'} size={15} />
                </span>
                <div><strong>{safetyNotice.title}:</strong> {safetyNotice.body}</div>
              </div>
            {/if}
            {#each flaggedIssues as issue}
              <div class={`notice ${issue.severity === 'danger' ? 'danger' : 'warn'} notice-row`}>
                <span class="notice-icon"><Icon name="warning" size={15} /></span>
                <div>
                  <strong>{issue.title}:</strong>
                  <span>{issue.detail}</span>
                </div>
              </div>
            {/each}
          </div>
        {/if}

        <details class="disclosure health-disclosure">
          <summary>Card Health &amp; Diagnostics ({issues.length} checks)</summary>
          <div class="details-body">
            <ul class="issue-list">
              {#each issues as issue}
                <li class="issue-item">
                  <Badge tone={issue.severity === 'danger' ? 'danger' : issue.severity === 'warn' ? 'warn' : 'info'}>
                    {issue.severity === 'danger' ? 'Caution' : issue.severity === 'warn' ? 'Note' : 'Info'}
                  </Badge>
                  <div>
                    <div class="issue-title">{issue.title}</div>
                    <div class="muted issue-detail">{issue.detail}</div>
                  </div>
                </li>
              {/each}
            </ul>

            {#if report.is_3ds_card || report.target === 'nintendo_3ds'}
              <div class="raw-3ds-grid">
                <div>
                  <div class="subhead">Nintendo 3DS Folders ({report.id0_folders.length})</div>
                  {#if report.id0_folders.length === 0}
                    <p class="muted" style="margin: 4px 0;">None found.</p>
                  {:else}
                    <ul class="compact-list">
                      {#each report.id0_folders as id0}
                        <li>
                          <span class="mono">{id0.id0}</span>
                          <span class="muted">
                            — {formatBytes(id0.size_bytes)} ({id0.likely_role === 'likely_sys_nand' ? 'Likely SysNAND' : id0.likely_role === 'likely_emu_nand' ? 'Likely EmuNAND' : id0.likely_role})
                          </span>
                        </li>
                      {/each}
                    </ul>
                  {/if}
                </div>

                {#if report.homebrew_apps.length > 0}
                  <div>
                    <div class="subhead">Homebrew in /3ds ({report.homebrew_apps.length})</div>
                    <div class="pill-row">
                      {#each report.homebrew_apps as app}
                        <Badge tone={app.category === 'modern' ? 'accent' : app.category === 'legacy' ? 'warn' : 'neutral'}>
                          {app.name}
                        </Badge>
                      {/each}
                    </div>
                  </div>
                {/if}

                <div>
                  <div class="subhead">Installed Modern Homebrew CIAs ({report.installed_modern_titles.length})</div>
                  {#if report.installed_modern_titles.length > 0}
                    <div class="pill-row">
                      {#each report.installed_modern_titles as title}
                        <Badge tone="accent">{title}</Badge>
                      {/each}
                    </div>
                  {:else}
                    <p class="muted" style="margin: 4px 0;">None detected yet (installed by Finalizing Setup).</p>
                  {/if}
                  <div class="muted" style="margin-top: 4px;">
                    SysNAND Backup: {report.has_nand_backup ? 'Found in /gm9/backups (or /gm9/out)' : 'Not found yet'}
                  </div>
                </div>

                {#if report.legacy_clutter.length > 0}
                  <div>
                    <div class="subhead">Legacy 2016 Clutter ({report.legacy_clutter.length})</div>
                    <ul class="compact-list">
                      {#each report.legacy_clutter as item}
                        <li>
                          <span class="mono">{item.rel_path}</span>
                          <span class="muted">({formatBytes(item.size_bytes)}) — {item.reason}</span>
                        </li>
                      {/each}
                    </ul>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        </details>

        {#if report.target !== 'dspico_uf2' && (healthReport || healthError)}
          <div style="margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border-subtle); display: flex; flex-direction: column; gap: 8px;">
            <div style="display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap;">
              <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                <span class="eyebrow">FAT32 &amp; ._* Guard</span>
                {#if healthReport}
                  <Badge tone={healthReport.fat32_ok ? 'accent' : 'danger'}>
                    {healthReport.filesystem_type}
                  </Badge>
                  {#if healthReport.allocation_block_bytes}
                    <Badge tone={healthReport.cluster_size_ok ? 'info' : 'warn'}>
                      {formatBytes(healthReport.allocation_block_bytes)} clusters
                    </Badge>
                  {/if}
                  <Badge tone={healthReport.apple_double_count === 0 ? 'accent' : 'warn'}>
                    {healthReport.apple_double_count} ._* clutter ({formatBytes(healthReport.apple_double_bytes)})
                  </Badge>
                {/if}
              </div>
                  <Button variant="secondary" size="xs" loading={playCardBusy} onclick={handleExportPlayCard}>
                    Export Play Card PNG…
                  </Button>
                  {#if healthReport && healthReport.apple_double_count > 0}
                    <div style="display: flex; gap: 6px; align-items: center;">
                      {#if !sweepPreview}
                        <Button variant="secondary" size="xs" loading={sweepBusy} onclick={handlePreviewSweep}>
                          Preview ._* Sweep
                        </Button>
                      {:else}
                        <Button variant="primary" size="xs" loading={sweepBusy} onclick={handleConfirmSweep}>
                          Clean {sweepPreview.matched_count} Junk Files ({formatBytes(sweepPreview.reclaimed_bytes)})
                        </Button>
                        <Button variant="ghost" size="xs" disabled={sweepBusy} onclick={() => (sweepPreview = null)}>
                          Cancel
                        </Button>
                      {/if}
                    </div>
                  {/if}
            </div>
            {#if playCardError}
              <div class="notice danger">{playCardError}</div>
            {/if}
            {#if playCardReport}
              <div class="notice success" style="display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap;">
                <span>
                  Exported <strong>{playCardReport.width}×{playCardReport.height}</strong> Play Card (theme <span class="mono">{playCardReport.theme_id}</span>) → <span class="mono">{playCardReport.output_png_path}</span>
                </span>
                <Button variant="ghost" size="xs" onclick={() => revealInFinder(playCardReport!.output_png_path)}>
                  Reveal in Finder
                </Button>
              </div>
            {/if}
            {#if healthError}
              <div class="notice danger">{healthError}</div>
            {/if}
            {#if sweepResult}
              <div class="notice success">
                Removed {sweepResult.deleted_count} macOS AppleDouble / .DS_Store files ({formatBytes(sweepResult.reclaimed_bytes)} reclaimed). Games &amp; saves untouched.
              </div>
            {/if}
            {#if healthReport && healthReport.warnings.length > 0}
              {#each healthReport.warnings as w}
                <div class="notice warn">{w}</div>
              {/each}
            {/if}
          </div>
        {/if}
      </section>

      <!-- Section 2: Available Setup, Upgrade & Migration Options (Cards / Compare Toggle) -->
      {#if plans.length > 0}
        <section class="plans-section">
          <div class="section-head">
            <div>
              <h3 class="section-title" style="margin: 0;">
                {plans.length === 1 ? 'Available Option' : `Available Options (${plans.length})`}
              </h3>
              <p class="muted section-sub">
                {#if report.detected_kernels.length > 0 && plans.length >= 2}
                  Update your active kernel or switch cleanly — ROMs, saves, BIOS &amp; cheats are preserved.
                {:else}
                  Compare interfaces and key capabilities, then follow the guided step-by-step setup.
                {/if}
              </p>
            </div>

            {#if plans.length >= 2}
              <div class="view-toggle" role="group" aria-label="Options display mode">
                <button
                  type="button"
                  class={`toggle-seg ${viewMode === 'cards' ? 'active' : ''}`}
                  aria-pressed={viewMode === 'cards'}
                  onclick={() => (viewMode = 'cards')}
                >
                  <Icon name="grid" size={14} />
                  <span>Cards</span>
                </button>
                <button
                  type="button"
                  class={`toggle-seg ${viewMode === 'compare' ? 'active' : ''}`}
                  aria-pressed={viewMode === 'compare'}
                  onclick={() => (viewMode = 'compare')}
                >
                  <Icon name="layers" size={14} />
                  <span>Compare</span>
                </button>
              </div>
            {/if}
          </div>

          {#if auraResultMessage}
            <div class="notice info" style="margin-bottom: 12px;">
              <div class="notice-row">
                <span class="notice-icon"><Icon name="check-circle" size={16} /></span>
                <span>{auraResultMessage}</span>
              </div>
            </div>
          {/if}
          {#if auraResultError}
            <div class="notice danger" style="margin-bottom: 12px;">
              <div class="notice-row">
                <span class="notice-icon"><Icon name="warning" size={16} /></span>
                <span>{auraResultError}</span>
              </div>
            </div>
          {/if}

          {#if viewMode === 'cards' || plans.length < 2}
            <div class="plans-grid">
              {#each plans as plan}
                <article class={`card plan-card ${plan.recommended ? 'recommended' : ''} ${plan.isAuraSignature ? 'aura-signature' : ''}`}>
                  <div class="plan-main">
                    <figure class={`plan-preview ${plan.isAuraSignature ? 'aura-preview' : ''}`}>
                      <img src={plan.previewImage} alt={plan.previewCaption} loading="lazy" />
                      <figcaption>{plan.previewCaption}</figcaption>
                    </figure>

                    <div class="plan-badges">
                      <div class="pill-row">
                        {#if plan.isAuraSignature}
                          {#if plan.isUpToDate}
                            <Badge tone="accent">{plan.signatureBadge ?? 'Aura · Up to Date'}</Badge>
                          {:else if plan.updateAvailable}
                            <Badge tone="warn">{plan.signatureBadge ?? 'Aura · Update Ready'}</Badge>
                          {:else}
                            <span class="aura-preferred-pill">
                              <Icon name="sparkles" size={11} />
                              <span>{plan.signatureBadge ?? 'Aura Preferred'}</span>
                            </span>
                          {/if}
                        {:else if plan.isUpToDate}
                          <Badge tone="accent">{plan.statusBadge ?? 'Up to Date'}</Badge>
                        {:else if plan.updateAvailable}
                          <Badge tone="warn">{plan.statusBadge ?? 'Update Available'}</Badge>
                        {:else if plan.isInstalled}
                          <Badge tone="accent">{plan.statusBadge ?? 'Installed · Update'}</Badge>
                        {:else if plan.isSwitch}
                          <Badge tone="info">Switch Kernel</Badge>
                        {:else if plan.recommended}
                          <Badge tone="accent">Recommended</Badge>
                        {:else}
                          <Badge>Alternative</Badge>
                        {/if}
                        {#if plan.recommended && (plan.isInstalled || plan.isSwitch) && !plan.isAuraSignature && !plan.updateAvailable}
                          <Badge tone="neutral">Default</Badge>
                        {/if}
                      </div>
                      <span class="muted meta-text tnum">{plan.estimatedTime} · {plan.sdSwaps}</span>
                    </div>

                    <h4>{plan.title}</h4>
                    <p class="muted plan-sub">{plan.subtitle}</p>

                    {#if plan.capabilities.length > 0}
                      <div class="cap-strip">
                        {#each plan.capabilities.slice(0, 4) as cap}
                          <span class={`cap-pill cap-${cap.status}`}>
                            {#if cap.status === 'yes'}
                              <Icon name="check" size={11} />
                            {:else if cap.status === 'partial'}
                              <Icon name="clock" size={11} />
                            {:else}
                              <span aria-hidden="true">–</span>
                            {/if}
                            <span>{cap.label}</span>
                          </span>
                        {/each}
                      </div>
                    {/if}

                    <div class="best-for">
                      <span class="best-for-label">Best for:</span>
                      <span>{plan.bestFor}</span>
                    </div>

                    <details class="disclosure plan-details">
                      <summary>Key features, pros &amp; files written</summary>
                      <div class="plan-details-body">
                        {#if plan.features.length > 0}
                          <div class="features-block">
                            <div class="block-eyebrow">Key Features</div>
                            <ul class="feature-list">
                              {#each plan.features as feat}
                                <li>
                                  <strong>{feat.title}:</strong>
                                  <span class="muted">{feat.detail}</span>
                                </li>
                              {/each}
                            </ul>
                          </div>
                        {/if}

                        <div class="pros-cons">
                          <div>
                            <div class="pc-label pro">Pros</div>
                            <ul class="pc-list">
                              {#each plan.pros as pro}
                                <li>+ {pro}</li>
                              {/each}
                            </ul>
                          </div>
                          <div>
                            <div class="pc-label con">Trade-offs</div>
                            <ul class="pc-list">
                              {#each plan.cons as con}
                                <li>− {con}</li>
                              {/each}
                            </ul>
                          </div>
                        </div>

                        {#if plan.whatsInstalled.length > 0}
                          <div class="files-box">
                            <div class="pc-label" style="color: var(--text-secondary);">Written to card</div>
                            <div class="pill-row">
                              {#each plan.whatsInstalled as file}
                                <code class="file-chip">{file}</code>
                              {/each}
                            </div>
                          </div>
                        {/if}
                      </div>
                    </details>
                  </div>

                  <div class="plan-footer">
                    {#if plan.isAuraSignature && plan.auraAction && onAuraAction}
                      {#if plan.isUpToDate}
                        <Button
                          variant="secondary"
                          size="md"
                          disabled={auraBusy}
                          onclick={() => onAuraAction(plan.auraAction!, plan)}
                        >
                          <Icon name="check-circle" size={15} />
                          <span>{auraBusy ? 'Staging Aura…' : (plan.ctaLabel ?? 'Re-stage Aura')}</span>
                        </Button>
                      {:else}
                        <button
                          type="button"
                          class="aura-cta-btn"
                          disabled={auraBusy}
                          onclick={() => onAuraAction(plan.auraAction!, plan)}
                        >
                          <Icon name="sparkles" size={15} />
                          <span>
                            {auraBusy
                              ? 'Staging Aura…'
                              : plan.auraAction === 'stage_aura_3ds'
                                ? (plan.ctaLabel ?? 'Install Aura on 3DS SD')
                                : plan.auraAction === 'open_switcher_aura_lite'
                                  ? 'Open Aura Lite in Lumen'
                                  : 'Open Push to 3DS'}
                          </span>
                          <Icon name="arrow-right" size={15} />
                        </button>
                      {/if}
                    {:else}
                      <Button variant={plan.recommended ? 'primary' : 'secondary'} size="md" onclick={() => onSelectPlan(plan)}>
                        {plan.ctaLabel
                          ? plan.ctaLabel
                          : plan.isInstalled
                            ? 'Update Current Kernel'
                            : plan.isSwitch
                              ? 'Migrate to This Kernel'
                              : plan.recommended
                                ? 'Start Recommended Option'
                                : 'Choose This Option'}
                        <Icon name="arrow-right" size={15} />
                      </Button>
                    {/if}
                  </div>
                </article>
              {/each}
            </div>
          {:else}
            <div class="card compare-card">
              <div class="table-wrap">
                <table class="compare-table">
                  <thead>
                    <tr>
                      <th>Option</th>
                      <th>Interface</th>
                      <th>SD Limit</th>
                      <th>Key Strength</th>
                      <th>Main Trade-off</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    {#each plans as plan}
                      <tr class={`${plan.recommended ? 'row-rec' : ''} ${plan.isAuraSignature ? 'row-aura' : ''}`}>
                        <td>
                          <div class="table-title">{plan.title}</div>
                          {#if plan.isAuraSignature}
                            {#if plan.isUpToDate}
                              <Badge tone="accent">{plan.signatureBadge ?? 'Aura · Up to Date'}</Badge>
                            {:else if plan.updateAvailable}
                              <Badge tone="warn">{plan.signatureBadge ?? 'Aura · Update Ready'}</Badge>
                            {:else}
                              <span class="aura-preferred-pill">
                                <Icon name="sparkles" size={10} />
                                <span>{plan.signatureBadge ?? 'Aura Preferred'}</span>
                              </span>
                            {/if}
                          {:else if plan.isUpToDate}
                            <Badge tone="accent">{plan.statusBadge ?? 'Up to Date'}</Badge>
                          {:else if plan.updateAvailable}
                            <Badge tone="warn">{plan.statusBadge ?? 'Update Available'}</Badge>
                          {:else if plan.isInstalled}
                            <Badge tone="accent">{plan.statusBadge ?? 'Installed'}</Badge>
                          {:else if plan.isSwitch}
                            <Badge tone="info">Switch</Badge>
                          {:else if plan.recommended}
                            <Badge tone="accent">Recommended</Badge>
                          {/if}
                        </td>
                        <td class="muted">{plan.uiStyle}</td>
                        <td class="muted">{plan.sdSupport}</td>
                        <td>{plan.keyStrength}</td>
                        <td class="muted">{plan.tradeoffSummary}</td>
                        <td class="table-cta">
                          {#if plan.isAuraSignature && plan.auraAction && onAuraAction}
                            {#if plan.isUpToDate}
                              <Button
                                variant="secondary"
                                size="sm"
                                disabled={auraBusy}
                                onclick={() => onAuraAction(plan.auraAction!, plan)}
                              >
                                {auraBusy ? 'Staging…' : (plan.ctaLabel ?? 'Re-stage Aura')}
                              </Button>
                            {:else}
                              <button
                                type="button"
                                class="aura-cta-btn aura-cta-sm"
                                disabled={auraBusy}
                                onclick={() => onAuraAction(plan.auraAction!, plan)}
                              >
                                {auraBusy ? 'Staging…' : (plan.ctaLabel ?? 'Install Aura')}
                              </button>
                            {/if}
                          {:else}
                            <Button variant={plan.recommended ? 'primary' : 'secondary'} size="sm" onclick={() => onSelectPlan(plan)}>
                              {plan.ctaLabel ? plan.ctaLabel : plan.isSwitch ? 'Migrate' : plan.isInstalled ? 'Update' : 'Select'}
                            </Button>
                          {/if}
                        </td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            </div>
          {/if}
        </section>
      {/if}

      {#if manualAlternatives.length > 0}
        <section class="card manual-card">
          <details class="disclosure manual-details">
            <summary>Other manual / advanced options ({manualAlternatives.length})</summary>
            <div class="manual-list">
              {#each manualAlternatives as item}
                <div class="manual-item">
                  <div class="issue-title">{item.title}</div>
                  <div class="muted issue-detail">{item.summary}</div>
                  <div class="manual-when">{item.whenToConsider}</div>
                </div>
              {/each}
            </div>
          </details>
        </section>
      {/if}
    </div>
  {/if}
</div>

<style>
  .overview-wrap {
    max-width: 980px;
  }

  .overview-stack {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .eyebrow,
  .block-eyebrow {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    font-weight: 650;
  }

  h2 {
    margin: 2px 0 0;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .section-title {
    margin: 0 0 10px;
    font-size: 16px;
    font-weight: 680;
  }

  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    gap: 12px;
    margin-bottom: 12px;
    flex-wrap: wrap;
  }

  .section-sub {
    margin: 3px 0 0;
    font-size: 13px;
  }

  .pill-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
  }

  /* Screen 3: Card Diagnosis Header */
  .summary-top {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 14px;
    flex-wrap: wrap;
  }

  .summary-identity {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }

  .summary-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .diag-thumb-btn {
    width: 108px;
    height: 52px;
    padding: 4px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    cursor: pointer;
    flex-shrink: 0;
    transition: border-color 120ms ease, transform 120ms ease;
  }

  .diag-thumb-btn:hover {
    border-color: var(--accent-soft-border);
    transform: translateY(-1px);
  }

  .diag-thumb-btn img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .summary-text {
    margin: 12px 0 0;
    color: var(--text-secondary);
    font-size: 13.5px;
  }

  .health-alerts {
    margin-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .health-disclosure {
    margin-top: 12px;
  }

  /* Segmented Cards / Compare Toggle */
  .view-toggle {
    display: inline-flex;
    padding: 3px;
    border-radius: 9px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .toggle-seg {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    border-radius: 6px;
    padding: 4px 10px;
    font: inherit;
    font-size: 12.5px;
    font-weight: 550;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .toggle-seg:hover {
    color: var(--text);
  }

  .toggle-seg.active {
    background: var(--bg-surface);
    color: var(--text-strong);
    box-shadow: 0 1px 3px var(--shadow);
    font-weight: 650;
  }

  /* Screen 2: Visual Flashcart Confirmation Spotlight */
  .confirm-spotlight {
    border-color: var(--accent-soft-border);
    box-shadow: 0 4px 18px var(--shadow);
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .confirm-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
  }

  .confirm-title-block h2 {
    margin: 3px 0 0;
    font-size: 20px;
  }

  .confirm-body {
    display: grid;
    grid-template-columns: minmax(250px, 340px) 1fr;
    gap: 20px;
    align-items: start;
  }

  @media (max-width: 720px) {
    .confirm-body {
      grid-template-columns: 1fr;
    }
  }

  .confirm-visual {
    border-radius: 12px;
    overflow: hidden;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    padding: 10px;
  }

  .confirm-visual img {
    display: block;
    width: 100%;
    height: auto;
    aspect-ratio: 320 / 140;
    object-fit: contain;
  }

  .confirm-info {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .cue-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .cue-icon {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--accent);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .cue-content {
    flex: 1;
    min-width: 0;
  }

  .cue-list {
    margin: 4px 0 0;
    padding-left: 18px;
    font-size: 13px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .confirm-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
  }

  /* Screen 1: Flashcart Directory */
  .directory-screen {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .dir-top-bar {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    flex-wrap: wrap;
  }

  .dir-title-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    flex-wrap: wrap;
  }

  .dir-controls {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .target-pill {
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 4px 11px;
    font: inherit;
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .target-pill:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text);
  }

  .target-pill.active {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
    color: var(--accent-soft-text);
    font-weight: 650;
  }

  .empty-search {
    padding: 20px;
    border-radius: 10px;
    background: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
  }

  .hardware-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(248px, 1fr));
    gap: 12px;
  }

  .hardware-card {
    text-align: left;
    font: inherit;
    color: inherit;
    cursor: pointer;
    padding: 12px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 10px;
    transition: border-color 140ms ease, transform 140ms ease, box-shadow 140ms ease;
  }

  .hardware-card:hover:not(:disabled) {
    border-color: var(--accent-soft-border);
    box-shadow: 0 4px 12px var(--shadow);
    transform: translateY(-1px);
  }

  .hardware-card.current {
    border-color: var(--accent);
    background: var(--bg-subtle);
  }

  .hardware-card:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .hw-preview-frame {
    border-radius: 9px;
    overflow: hidden;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
    aspect-ratio: 320 / 140;
    padding: 6px;
  }

  .hw-preview-frame img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .hw-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: 1;
  }

  .hw-top {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 6px;
  }

  .hw-top h4 {
    margin: 0;
    font-size: 14px;
    font-weight: 680;
    line-height: 1.3;
  }

  .hw-sub {
    margin: 0;
    font-size: 12px;
    line-height: 1.4;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .hw-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 2px;
  }

  .hw-tag,
  .hw-domain {
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .hw-domain {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 10.5px;
  }

  .hw-cta {
    margin-top: auto;
    padding-top: 4px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 650;
    color: var(--accent);
  }

  /* Diagnostics inside disclosure */
  .details-body {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    font-size: 12.5px;
  }

  .issue-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .issue-item {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 9px 11px;
    border-radius: 9px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .issue-title {
    font-weight: 600;
    font-size: 13px;
  }

  .issue-detail {
    font-size: 12px;
    margin-top: 2px;
  }

  .raw-3ds-grid {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .subhead {
    font-weight: 650;
    color: var(--text-secondary);
    margin-bottom: 4px;
  }

  .compact-list {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  /* Plan Cards Grid */
  .plans-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(380px, 1fr));
    gap: 16px;
  }

  .plan-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 14px;
  }

  .plan-main {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .plan-card.recommended {
    border-color: var(--accent-soft-border);
    box-shadow: 0 2px 14px var(--shadow);
  }

  .plan-card.aura-signature {
    position: relative;
    overflow: hidden;
    border: 1.5px solid rgba(255, 118, 178, 0.55);
    background: linear-gradient(
      145deg,
      rgba(255, 118, 178, 0.11) 0%,
      rgba(146, 114, 255, 0.08) 52%,
      var(--bg-surface) 100%
    );
    box-shadow:
      0 8px 26px rgba(255, 105, 175, 0.14),
      inset 0 1px 0 rgba(255, 255, 255, 0.22);
  }

  .plan-card.aura-signature::before {
    content: '';
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 3px;
    background: linear-gradient(90deg, #ff6fa8 0%, #b892ff 50%, #63dce8 100%);
  }

  .aura-preview {
    border-color: rgba(255, 118, 178, 0.38);
  }

  .aura-preferred-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 10px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.02em;
    color: #fff;
    background: linear-gradient(135deg, #f45b9a 0%, #8b5cf6 100%);
    box-shadow: 0 2px 8px rgba(244, 91, 154, 0.28);
  }

  .aura-cta-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    border: none;
    border-radius: 9px;
    padding: 9px 16px;
    font: inherit;
    font-size: 13.5px;
    font-weight: 650;
    color: #fff;
    background: linear-gradient(135deg, #f45b9a 0%, #8b5cf6 100%);
    box-shadow: 0 4px 14px rgba(244, 91, 154, 0.30);
    cursor: pointer;
    transition: transform 130ms ease, filter 130ms ease, opacity 130ms ease;
  }

  .aura-cta-btn:hover:not(:disabled) {
    filter: brightness(1.06);
    transform: translateY(-1px);
  }

  .aura-cta-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .aura-cta-sm {
    padding: 6px 12px;
    font-size: 12px;
  }

  .row-aura {
    background: rgba(255, 118, 178, 0.06);
  }

  .plan-preview {
    margin: 0 0 2px;
    border-radius: 10px;
    overflow: hidden;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
  }

  .plan-preview img {
    display: block;
    width: 100%;
    height: auto;
    aspect-ratio: 480 / 220;
    object-fit: cover;
  }

  .plan-preview figcaption {
    padding: 6px 10px;
    font-size: 11.5px;
    color: var(--text-muted);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .plan-badges {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .meta-text {
    font-size: 12px;
  }

  .plan-card h4 {
    margin: 0;
    font-size: 16.5px;
    font-weight: 690;
  }

  .plan-sub {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
  }

  .best-for {
    font-size: 12px;
    padding: 7px 10px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .best-for-label {
    font-weight: 650;
    color: var(--text-strong);
    margin-right: 4px;
  }

  .cap-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .cap-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 550;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
  }

  .cap-yes {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
    color: var(--accent-soft-text);
  }

  .cap-partial {
    background: var(--warn-bg);
    border-color: var(--warn-border);
    color: var(--warn-text);
  }

  .cap-no {
    background: var(--bg-subtle);
    color: var(--text-muted);
  }

  .features-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .feature-list {
    margin: 0;
    padding-left: 16px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12.5px;
    line-height: 1.45;
  }

  .plan-details-body {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .pros-cons {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .pc-label {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    margin-bottom: 4px;
  }

  .pc-label.pro {
    color: var(--accent-soft-text);
  }

  .pc-label.con {
    color: var(--warn-text);
  }

  .pc-list {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12.5px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    color: var(--text-secondary);
  }

  .files-box {
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .file-chip {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .plan-footer {
    display: flex;
    justify-content: flex-start;
    padding-top: 4px;
  }

  /* Comparison Table */
  .compare-card {
    padding: 8px 14px;
  }

  .table-wrap {
    overflow-x: auto;
  }

  .compare-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .compare-table th {
    text-align: left;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
    padding: 10px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  .compare-table td {
    padding: 10px;
    border-bottom: 1px solid var(--border-subtle);
    vertical-align: top;
    line-height: 1.4;
  }

  .compare-table tr:last-child td {
    border-bottom: none;
  }

  .row-rec {
    background: var(--bg-subtle);
  }

  .table-title {
    font-weight: 650;
    margin-bottom: 4px;
  }

  .table-cta {
    text-align: right;
    white-space: nowrap;
  }

  /* Manual Alternatives Note */
  .manual-card {
    padding-top: 10px;
    padding-bottom: 12px;
  }

  .manual-details {
    border-top: none;
    padding-top: 0;
  }

  .manual-list {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .manual-item {
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .manual-when {
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-secondary);
  }
</style>
