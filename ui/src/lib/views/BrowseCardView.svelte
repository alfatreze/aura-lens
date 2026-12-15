<script lang="ts">
  import {
    exportSaveSnapshot,
    listRosalinaScreenshots,
    listSaveBackups,
    pickFolder,
    previewSaveRestore,
    pullScreenshotsToMac,
  } from '../api';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    formatBytes,
    type CardInventory,
    type ConfigFileEntry,
    type ConfigSaveReport,
    type EditableSetting,
    type SaveBackupInventory,
    type SaveExportReport,
    type SaveRestorePreview,
    type ScreenshotGalleryReport,
    type ScreenshotPullReport,
  } from '../types';

  type CategoryFilter = 'all' | 'configs' | 'games' | 'homebrew' | 'extras';

  const ALL_PREVIEW_LIMIT = 6;

  interface Props {
    cardPath: string;
    inventory: CardInventory | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => void;
    onReveal: (absPath: string) => void;
    onReadConfig: (relPath: string) => Promise<string>;
    onSaveConfig: (relPath: string, content: string) => Promise<ConfigSaveReport>;
  }

  let {
    cardPath,
    inventory,
    loading,
    error,
    onRefresh,
    onReveal,
    onReadConfig,
    onSaveConfig,
  }: Props = $props();

  let searchQuery = $state('');
  let category = $state<CategoryFilter>('all');
  let formatFilter = $state<string>('all');

  let editorOpen = $state(false);
  let activeConfig = $state<ConfigFileEntry | null>(null);
  let draftSettings = $state<EditableSetting[]>([]);
  let rawText = $state('');
  let loadingConfig = $state(false);
  let savingConfig = $state(false);
  let configError = $state<string | null>(null);
  let saveReport = $state<ConfigSaveReport | null>(null);

  let saveInventory = $state<SaveBackupInventory | null>(null);
  let previewOpen = $state(false);
  let restorePreview = $state<SaveRestorePreview | null>(null);
  let previewError = $state<string | null>(null);
  let exportReport = $state<SaveExportReport | null>(null);
  let saveBusy = $state(false);
  let galleryReport = $state<ScreenshotGalleryReport | null>(null);
  let pullReport = $state<ScreenshotPullReport | null>(null);
  let pullBusy = $state(false);
  let pullError = $state<string | null>(null);

  $effect(() => {
    const path = cardPath;
    exportReport = null;
    previewError = null;
    pullReport = null;
    pullError = null;
    listSaveBackups(path)
      .then((res) => {
        saveInventory = res;
      })
      .catch(() => {
        saveInventory = null;
      });
    listRosalinaScreenshots(path)
      .then((res) => {
        galleryReport = res;
      })
      .catch(() => {
        galleryReport = null;
      });
  });

  async function handlePullScreenshots() {
    const dest = await pickFolder('Select Destination Folder on Mac for Rosalina Screenshots');
    if (!dest) return;
    pullBusy = true;
    pullError = null;
    pullReport = null;
    try {
      pullReport = await pullScreenshotsToMac(cardPath, dest);
    } catch (e) {
      pullError = e instanceof Error ? e.message : String(e);
    } finally {
      pullBusy = false;
    }
  }

  async function handleOpenSavePreview(relPath: string) {
    saveBusy = true;
    previewError = null;
    exportReport = null;
    restorePreview = null;
    previewOpen = true;
    try {
      restorePreview = await previewSaveRestore(cardPath, relPath);
    } catch (e) {
      previewError = e instanceof Error ? e.message : String(e);
    } finally {
      saveBusy = false;
    }
  }

  async function handleExportSnapshot(relPath: string) {
    const dest = await pickFolder('Select Destination Folder on Mac for Save Export');
    if (!dest) return;
    saveBusy = true;
    previewError = null;
    try {
      exportReport = await exportSaveSnapshot(cardPath, relPath, dest);
    } catch (e) {
      previewError = e instanceof Error ? e.message : String(e);
    } finally {
      saveBusy = false;
    }
  }

  function joinCardPath(rel: string): string {
    const cleanCard = cardPath.replace(/\/+$/, '');
    return `${cleanCard}/${rel}`;
  }

  function applyIniSettingToText(text: string, key: string, value: string): string {
    const lineEnding = text.includes('\r\n') ? '\r\n' : '\n';
    const trailing = text.endsWith('\n');
    const body = text.endsWith('\r\n')
      ? text.slice(0, -2)
      : text.endsWith('\n')
        ? text.slice(0, -1)
        : text;
    const lines = body.split('\n');
    let replaced = false;
    const keyLower = key.toLowerCase();

    const updated = lines.map((rawLine) => {
      const line = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
      const trimmed = line.trim();
      if (
        !replaced &&
        trimmed &&
        !trimmed.startsWith(';') &&
        !trimmed.startsWith('#') &&
        !trimmed.startsWith('[')
      ) {
        const eqIdx = line.indexOf('=');
        if (eqIdx !== -1) {
          const lhs = line.slice(0, eqIdx);
          if (lhs.trim().toLowerCase() === keyLower) {
            const afterEq = line.slice(eqIdx + 1);
            const pad = afterEq.startsWith(' ') ? ' ' : '';
            replaced = true;
            return `${lhs}=${pad}${value}`;
          }
        }
      }
      return line;
    });

    if (!replaced) {
      updated.push(`${key} = ${value}`);
    }
    let result = updated.join(lineEnding);
    if (trailing && !result.endsWith(lineEnding)) {
      result += lineEnding;
    }
    return result;
  }

  async function openConfigEditor(cfg: ConfigFileEntry) {
    activeConfig = cfg;
    draftSettings = cfg.settings.map((s) => ({ ...s }));
    rawText = '';
    configError = null;
    saveReport = null;
    editorOpen = true;
    loadingConfig = true;
    try {
      rawText = await onReadConfig(cfg.rel_path);
    } catch (e) {
      configError = String(e);
    } finally {
      loadingConfig = false;
    }
  }

  function updateSetting(key: string, value: string) {
    draftSettings = draftSettings.map((s) => (s.key === key ? { ...s, value } : s));
    rawText = applyIniSettingToText(rawText, key, value);
    saveReport = null;
  }

  async function handleSaveConfig() {
    if (!activeConfig) return;
    savingConfig = true;
    configError = null;
    saveReport = null;
    try {
      saveReport = await onSaveConfig(activeConfig.rel_path, rawText);
    } catch (e) {
      configError = String(e);
    } finally {
      savingConfig = false;
    }
  }

  const normalizedQuery = $derived(searchQuery.trim().toLowerCase());
  const capAllView = $derived(category === 'all' && !normalizedQuery && formatFilter === 'all');

  const availableFormats = $derived.by(() => {
    if (!inventory) return [];
    const set = new Set<string>();
    for (const g of inventory.games) set.add(g.format);
    return Array.from(set).sort();
  });

  const filteredConfigs = $derived.by(() => {
    if (!inventory) return [];
    if (!normalizedQuery) return inventory.configs;
    return inventory.configs.filter(
      (c) =>
        c.title.toLowerCase().includes(normalizedQuery) ||
        c.rel_path.toLowerCase().includes(normalizedQuery) ||
        c.summary.toLowerCase().includes(normalizedQuery),
    );
  });

  const filteredGames = $derived.by(() => {
    if (!inventory) return [];
    return inventory.games.filter((g) => {
      if (formatFilter !== 'all' && g.format !== formatFilter) return false;
      if (!normalizedQuery) return true;
      return (
        g.name.toLowerCase().includes(normalizedQuery) ||
        g.filename.toLowerCase().includes(normalizedQuery) ||
        g.platform.toLowerCase().includes(normalizedQuery) ||
        g.rel_path.toLowerCase().includes(normalizedQuery) ||
        (g.internal_title?.toLowerCase().includes(normalizedQuery) ?? false)
      );
    });
  });

  const filteredHomebrew = $derived.by(() => {
    if (!inventory) return [];
    if (!normalizedQuery) return inventory.homebrew;
    return inventory.homebrew.filter(
      (h) =>
        h.name.toLowerCase().includes(normalizedQuery) ||
        h.rel_path.toLowerCase().includes(normalizedQuery) ||
        h.note.toLowerCase().includes(normalizedQuery),
    );
  });

  const filteredExtras = $derived.by(() => {
    if (!inventory) return [];
    if (!normalizedQuery) return inventory.extras;
    return inventory.extras.filter(
      (x) =>
        x.name.toLowerCase().includes(normalizedQuery) ||
        x.rel_path.toLowerCase().includes(normalizedQuery) ||
        x.detail.toLowerCase().includes(normalizedQuery),
    );
  });

  const visibleConfigs = $derived(
    capAllView ? filteredConfigs.slice(0, ALL_PREVIEW_LIMIT) : filteredConfigs,
  );
  const visibleGames = $derived(
    capAllView ? filteredGames.slice(0, ALL_PREVIEW_LIMIT) : filteredGames,
  );
  const visibleHomebrew = $derived(
    capAllView ? filteredHomebrew.slice(0, ALL_PREVIEW_LIMIT) : filteredHomebrew,
  );
  const visibleExtras = $derived(
    capAllView ? filteredExtras.slice(0, ALL_PREVIEW_LIMIT) : filteredExtras,
  );

  function homebrewBadgeTone(cat: string): 'accent' | 'warn' | 'neutral' {
    if (cat === 'modern') return 'accent';
    if (cat === 'legacy') return 'warn';
    return 'neutral';
  }

  function extraKindLabel(kind: string): string {
    switch (kind) {
      case 'nand_backup':
        return 'NAND Backup';
      case 'save':
        return 'Save';
      case 'theme':
        return 'Theme';
      case 'cheat_db':
        return 'Cheats';
      case 'bios':
        return 'BIOS';
      case 'media':
        return 'Media';
      default:
        return kind;
    }
  }
</script>

<div class="browse-wrap view-enter">
  {#if loading && !inventory}
    <div class="activity-banner">
      <Spinner size={16} />
      <span>Scanning games, homebrew, saves, and editable configs…</span>
    </div>
  {:else if error}
    <div class="notice danger" style="display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap;">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="warning" size={15} /></span>
        <span>{error}</span>
      </div>
      <Button variant="secondary" size="xs" loading={loading} onclick={onRefresh}>
        {#if !loading}
          <Icon name="refresh" size={13} />
        {/if}
        Retry Browse
      </Button>
    </div>
  {:else if inventory}
    {#if inventory.truncated}
      <div class="notice warn notice-row">
        <span class="notice-icon"><Icon name="info" size={15} /></span>
        <span>Large SD card detected — showing the first 8,000 scanned entries for fast browsing.</span>
      </div>
    {/if}

    <div class="stats-grid">
      <button
        type="button"
        class={`card stat-card ${category === 'games' ? 'active' : ''}`}
        onclick={() => (category = category === 'games' ? 'all' : 'games')}
      >
        <div class="stat-top">
          <div class="eyebrow">Games &amp; ROMs</div>
          <span class="stat-well accent"><Icon name="gamepad" size={15} /></span>
        </div>
        <div class="stat-num tnum">{inventory.games.length}</div>
        <div class="muted stat-sub">
          {inventory.installed_3ds_title_count > 0
            ? `+ ${inventory.installed_3ds_title_count} installed 3DS titles`
            : 'ROMs & .3ds/.cia files'}
        </div>
      </button>

      <button
        type="button"
        class={`card stat-card ${category === 'homebrew' ? 'active' : ''}`}
        onclick={() => (category = category === 'homebrew' ? 'all' : 'homebrew')}
      >
        <div class="stat-top">
          <div class="eyebrow">Homebrew</div>
          <span class="stat-well info"><Icon name="sparkles" size={15} /></span>
        </div>
        <div class="stat-num tnum">{inventory.homebrew.length}</div>
        <div class="muted stat-sub">Apps, CIAs &amp; payloads</div>
      </button>

      <button
        type="button"
        class={`card stat-card ${category === 'configs' ? 'active' : ''}`}
        onclick={() => (category = category === 'configs' ? 'all' : 'configs')}
      >
        <div class="stat-top">
          <div class="eyebrow">Configs</div>
          <span class="stat-well warn"><Icon name="sliders" size={15} /></span>
        </div>
        <div class="stat-num tnum">{inventory.configs.length}</div>
        <div class="muted stat-sub">Editable on card</div>
      </button>

      <button
        type="button"
        class={`card stat-card ${category === 'extras' ? 'active' : ''}`}
        onclick={() => (category = category === 'extras' ? 'all' : 'extras')}
      >
        <div class="stat-top">
          <div class="eyebrow">Saves &amp; Extras</div>
          <span class="stat-well neutral"><Icon name="save" size={15} /></span>
        </div>
        <div class="stat-num tnum">{inventory.extras.length}</div>
        <div class="muted stat-sub">Backups, themes, saves</div>
      </button>
    </div>

    <section class="card filter-card">
      <div class="filter-top">
        <div class="search-field search-grow">
          <span class="search-field-icon"><Icon name="search" size={14} /></span>
          <input
            type="search"
            aria-label="Filter card contents"
            placeholder="Search games, homebrew, configs, saves…"
            bind:value={searchQuery}
          />
          {#if searchQuery}
            <button
              type="button"
              class="search-clear-btn"
              aria-label="Clear filter"
              onclick={() => (searchQuery = '')}
            >
              <Icon name="x" size={13} />
            </button>
          {/if}
        </div>
        <div class="pill-row" role="tablist" aria-label="Category filter">
          {#each [
            ['all', 'All'],
            ['configs', 'Configs'],
            ['games', 'Games'],
            ['homebrew', 'Homebrew'],
            ['extras', 'Saves & Extras'],
          ] as [id, label]}
            <button
              type="button"
              role="tab"
              aria-selected={category === id}
              class={`filter-pill ${category === id ? 'active' : ''}`}
              onclick={() => (category = id as CategoryFilter)}
            >
              {label}
            </button>
          {/each}
        </div>
      </div>

      {#if (category === 'all' || category === 'games') && availableFormats.length > 1}
        <div class="format-row">
          <span class="muted" style="font-size: 12px;">Format:</span>
          <button
            type="button"
            class={`filter-pill small tnum ${formatFilter === 'all' ? 'active' : ''}`}
            onclick={() => (formatFilter = 'all')}
          >
            All ({inventory.games.length})
          </button>
          {#each availableFormats as fmt}
            <button
              type="button"
              class={`filter-pill small ${formatFilter === fmt ? 'active' : ''}`}
              onclick={() => (formatFilter = fmt)}
            >
              {fmt}
            </button>
          {/each}
        </div>
      {/if}
    </section>

    {#if category === 'all' || category === 'configs'}
      <section class="card">
        <div class="section-head">
          <h3 class="tnum">Editable Configs ({filteredConfigs.length})</h3>
          <span class="muted" style="font-size: 12px;">Atomic save with SHA-256 verification &amp; backup</span>
        </div>
        {#if filteredConfigs.length === 0}
          <p class="muted" style="margin: 0;">No editable configuration files found matching this filter.</p>
        {:else}
          <ul class="item-list">
            {#each visibleConfigs as cfg}
              <li class="item-row">
                <span class="row-icon warn"><Icon name="sliders" size={15} /></span>
                <div class="item-main">
                  <div class="item-title-row">
                    <strong>{cfg.title}</strong>
                    <Badge tone="info">{cfg.kind.replace('_', ' ')}</Badge>
                    {#if cfg.settings.length > 0}
                      <Badge tone="accent">{cfg.settings.length} toggles</Badge>
                    {/if}
                  </div>
                  <div class="mono muted item-path tnum">{cfg.rel_path} · {formatBytes(cfg.size_bytes)}</div>
                  <div class="muted item-desc">{cfg.summary}</div>
                </div>
                <div class="row-gap">
                  <Button variant="primary" size="xs" onclick={() => openConfigEditor(cfg)}>
                    <Icon name="wrench" size={12} />
                    Configure
                  </Button>
                  <Button variant="ghost" size="xs" onclick={() => onReveal(joinCardPath(cfg.rel_path))}>
                    <Icon name="external-link" size={12} />
                    Reveal
                  </Button>
                </div>
              </li>
            {/each}
          </ul>
          {#if capAllView && filteredConfigs.length > ALL_PREVIEW_LIMIT}
            <div class="section-more">
              <Button variant="ghost" size="xs" onclick={() => (category = 'configs')}>
                View all {filteredConfigs.length} Configs
                <Icon name="arrow-right" size={13} />
              </Button>
            </div>
          {/if}
        {/if}
      </section>
    {/if}

    {#if category === 'all' || category === 'games'}
      <section class="card">
        <div class="section-head">
          <h3 class="tnum">Games &amp; ROMs ({filteredGames.length})</h3>
          {#if inventory.installed_3ds_title_count > 0}
            <Badge>{inventory.installed_3ds_title_count} installed 3DS titles in Nintendo 3DS/</Badge>
          {/if}
        </div>
        {#if filteredGames.length === 0}
          <p class="muted" style="margin: 0;">No standalone ROM files (.nds, .3ds, .cia, .gba, etc.) matched.</p>
        {:else}
          <ul class="item-list">
            {#each visibleGames as game}
              <li class="item-row">
                <span class="row-icon accent"><Icon name="gamepad" size={15} /></span>
                <div class="item-main">
                  <div class="item-title-row">
                    <strong>{game.internal_title ?? game.name}</strong>
                    <Badge tone="info">{game.platform}</Badge>
                    <Badge>{game.format}</Badge>
                    {#if game.has_save}
                      <Badge tone="accent">Has Save</Badge>
                    {/if}
                  </div>
                  <div class="mono muted item-path tnum">
                    {game.rel_path} · {formatBytes(game.size_bytes)}
                    {#if game.save_rel_path}
                      · Save: {game.save_rel_path}
                    {/if}
                  </div>
                </div>
                <Button variant="ghost" size="xs" onclick={() => onReveal(joinCardPath(game.rel_path))}>
                  <Icon name="external-link" size={12} />
                  Reveal
                </Button>
              </li>
            {/each}
          </ul>
          {#if capAllView && filteredGames.length > ALL_PREVIEW_LIMIT}
            <div class="section-more">
              <Button variant="ghost" size="xs" onclick={() => (category = 'games')}>
                View all {filteredGames.length} Games &amp; ROMs
                <Icon name="arrow-right" size={13} />
              </Button>
            </div>
          {/if}
        {/if}
      </section>
    {/if}

    {#if category === 'all' || category === 'homebrew'}
      <section class="card">
        <div class="section-head">
          <h3 class="tnum">Homebrew &amp; Payloads ({filteredHomebrew.length})</h3>
        </div>
        {#if filteredHomebrew.length === 0}
          <p class="muted" style="margin: 0;">No homebrew apps or payloads matched.</p>
        {:else}
          <ul class="item-list">
            {#each visibleHomebrew as item}
              <li class="item-row">
                <span class="row-icon info"><Icon name="sparkles" size={15} /></span>
                <div class="item-main">
                  <div class="item-title-row">
                    <strong>{item.name}</strong>
                    <Badge tone={homebrewBadgeTone(item.category)}>{item.kind.replace('_', ' ')}</Badge>
                  </div>
                  <div class="mono muted item-path tnum">
                    {item.rel_path}
                    {#if item.size_bytes > 0}
                      · {formatBytes(item.size_bytes)}
                    {/if}
                  </div>
                  <div class="muted item-desc">{item.note}</div>
                </div>
                <Button variant="ghost" size="xs" onclick={() => onReveal(joinCardPath(item.rel_path))}>
                  <Icon name="external-link" size={12} />
                  Reveal
                </Button>
              </li>
            {/each}
          </ul>
          {#if capAllView && filteredHomebrew.length > ALL_PREVIEW_LIMIT}
            <div class="section-more">
              <Button variant="ghost" size="xs" onclick={() => (category = 'homebrew')}>
                View all {filteredHomebrew.length} Homebrew &amp; Payloads
                <Icon name="arrow-right" size={13} />
              </Button>
            </div>
          {/if}
        {/if}
      </section>
    {/if}

    {#if category === 'all' || category === 'extras'}
      <section class="card">
        <div class="section-head">
          <h3 class="tnum">Saves, Backups &amp; Extras ({filteredExtras.length})</h3>
        </div>
        {#if filteredExtras.length === 0}
          <p class="muted" style="margin: 0;">No extra saves, backups, themes, or media matched.</p>
        {:else}
          <ul class="item-list">
            {#each visibleExtras as item}
              <li class="item-row">
                <span class="row-icon neutral"><Icon name="save" size={15} /></span>
                <div class="item-main">
                  <div class="item-title-row">
                    <strong>{item.name}</strong>
                    <Badge>{extraKindLabel(item.kind)}</Badge>
                  </div>
                  <div class="mono muted item-path tnum">{item.rel_path} · {formatBytes(item.size_bytes)}</div>
                  <div class="muted item-desc">{item.detail}</div>
                </div>
                <Button variant="ghost" size="xs" onclick={() => onReveal(joinCardPath(item.rel_path))}>
                  <Icon name="external-link" size={12} />
                  Reveal
                </Button>
              </li>
            {/each}
          </ul>
          {#if capAllView && filteredExtras.length > ALL_PREVIEW_LIMIT}
            <div class="section-more">
              <Button variant="ghost" size="xs" onclick={() => (category = 'extras')}>
                View all {filteredExtras.length} Saves &amp; Extras
                <Icon name="arrow-right" size={13} />
              </Button>
            </div>
          {/if}
        {/if}
      </section>

      {#if saveInventory && saveInventory.groups.length > 0}
        <section class="card">
          <div class="section-head">
            <h3 class="tnum">
              Checkpoint &amp; Aura Save Backups ({saveInventory.total_snapshots} snapshots · {formatBytes(saveInventory.total_bytes)})
            </h3>
          </div>
          {#if exportReport}
            <div class="notice success" style="margin-bottom: 10px;">
              Exported &amp; SHA-256 verified {exportReport.file_count} file(s) ({formatBytes(exportReport.total_bytes)}) → <span class="mono">{exportReport.export_dir}</span>
            </div>
          {/if}
          {#if previewError && !previewOpen}
            <div class="notice danger" style="margin-bottom: 10px;">{previewError}</div>
          {/if}
          <ul class="item-list">
            {#each saveInventory.groups as grp}
              {#each grp.snapshots as snap}
                <li class="item-row">
                  <span class="row-icon accent"><Icon name="save" size={15} /></span>
                  <div class="item-main">
                    <div class="item-title-row">
                      <strong>{grp.title_label}</strong>
                      <Badge tone={grp.kind === 'checkpoint_ext_data' ? 'info' : 'accent'}>
                        {grp.kind === 'checkpoint_ext_data' ? 'ExtData' : grp.kind === 'aura_nds_save' ? 'DS Save' : 'User Save'}
                      </Badge>
                      {#if snap.is_cartridge_save}
                        <Badge tone="warn">Slot-1 Cart</Badge>
                      {/if}
                    </div>
                    <div class="mono muted item-path tnum">
                      {snap.snapshot_name} · {snap.file_count} file(s) · {formatBytes(snap.total_bytes)}
                    </div>
                  </div>
                  <div style="display: flex; gap: 6px; flex-wrap: wrap;">
                    <Button variant="secondary" size="xs" onclick={() => handleOpenSavePreview(snap.rel_path)}>
                      Restore Preview
                    </Button>
                    <Button variant="ghost" size="xs" disabled={saveBusy} onclick={() => handleExportSnapshot(snap.rel_path)}>
                      Export to Mac…
                    </Button>
                  </div>
                </li>
              {/each}
            {/each}
          </ul>
        </section>
      {/if}

      {#if galleryReport && galleryReport.pairs.length > 0}
        <section class="card">
          <div class="section-head">
            <h3 class="tnum">Memories · Rosalina Screenshots ({galleryReport.pairs.length} pairs)</h3>
            <Button variant="secondary" size="xs" loading={pullBusy} onclick={handlePullScreenshots}>
              Pull All to Mac as PNG…
            </Button>
          </div>
          {#if pullError}
            <div class="notice danger" style="margin-bottom: 8px;">{pullError}</div>
          {/if}
          {#if pullReport}
            <div class="notice success" style="margin-bottom: 8px;">
              Exported {pullReport.exported_pairs} screenshot pair(s) ({pullReport.png_files_written} PNGs incl. stacked dual-screen images) → <span class="mono">{pullReport.dest_dir}</span>
            </div>
          {/if}
          <ul class="item-list">
            {#each galleryReport.pairs.slice(0, 6) as pair}
              <li class="item-row">
                <span class="row-icon accent"><Icon name="sparkles" size={15} /></span>
                <div class="item-main">
                  <strong class="mono">{pair.stem}</strong>
                  <div class="mono muted item-path tnum">{formatBytes(pair.total_bytes)}</div>
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  {/if}
</div>

<Modal
  open={previewOpen}
  title="Dry-Run Save Restore Preview"
  onclose={() => (previewOpen = false)}
>
  {#if saveBusy}
    <div class="activity-banner">
      <Spinner size={15} />
      <span>Hashing save snapshot files…</span>
    </div>
  {:else if previewError}
    <div class="notice danger">{previewError}</div>
  {:else if restorePreview}
    <div class="editor-stack">
      <div class="notice info">
        Restoring on Aura 3DS automatically creates a <span class="mono">pre_restore_auto</span> Checkpoint safety backup of your current save before overwriting.
      </div>
      <div class="mono muted" style="font-size: 12px;">
        {restorePreview.snapshot_rel_path} · {restorePreview.file_count} file(s) · {formatBytes(restorePreview.total_bytes)}
      </div>
      <ul class="item-list" style="max-height: 260px; overflow: auto;">
        {#each restorePreview.files as f}
          <li class="item-row">
            <div class="item-main">
              <strong class="mono" style="font-size: 12.5px;">{f.rel_path}</strong>
              <div class="mono muted" style="font-size: 11px;">{formatBytes(f.size_bytes)} · SHA-256 {f.sha256.slice(0, 16)}…</div>
            </div>
          </li>
        {/each}
      </ul>
      <div class="editor-actions">
        <Button variant="secondary" size="sm" onclick={() => (previewOpen = false)}>Close</Button>
        <Button
          variant="primary"
          size="sm"
          onclick={() => {
            previewOpen = false;
            handleExportSnapshot(restorePreview!.snapshot_rel_path);
          }}
        >
          Export Snapshot to Mac…
        </Button>
      </div>
    </div>
  {/if}
</Modal>

<Modal
  open={editorOpen}
  title={activeConfig ? `Edit ${activeConfig.title} (${activeConfig.rel_path})` : 'Edit Config'}
  onclose={() => (editorOpen = false)}
>
  {#if loadingConfig}
    <div class="activity-banner">
      <Spinner size={15} />
      <span>Reading configuration from card…</span>
    </div>
  {:else if activeConfig}
    <div class="editor-stack">
      {#if draftSettings.length > 0}
        <div class="quick-settings">
          <div class="eyebrow" style="margin-bottom: 6px;">Quick Settings</div>
          {#each draftSettings as setting}
            <div class="setting-row">
              <div class="setting-copy">
                <label class="setting-label" for={`cfg-${setting.key}`}>{setting.label}</label>
                <div class="muted" style="font-size: 12px;">{setting.description}</div>
              </div>
              <div class="setting-ctrl">
                {#if setting.kind.type === 'boolean'}
                  <input
                    id={`cfg-${setting.key}`}
                    type="checkbox"
                    checked={setting.value === '1'}
                    onchange={(e) =>
                      updateSetting(
                        setting.key,
                        (e.currentTarget as HTMLInputElement).checked ? '1' : '0',
                      )}
                  />
                {:else if setting.kind.type === 'choice'}
                  <select
                    id={`cfg-${setting.key}`}
                    value={setting.value}
                    onchange={(e) =>
                      updateSetting(setting.key, (e.currentTarget as HTMLSelectElement).value)}
                  >
                    {#each setting.kind.options as opt}
                      <option value={opt}>{opt}</option>
                    {/each}
                    {#if !setting.kind.options.includes(setting.value)}
                      <option value={setting.value}>{setting.value}</option>
                    {/if}
                  </select>
                {:else}
                  <input
                    id={`cfg-${setting.key}`}
                    type="text"
                    value={setting.value}
                    oninput={(e) =>
                      updateSetting(setting.key, (e.currentTarget as HTMLInputElement).value)}
                  />
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}

      <details class="disclosure raw-details" open={draftSettings.length === 0}>
        <summary>Raw config text ({activeConfig.rel_path})</summary>
        <textarea
          class="raw-editor mono"
          rows={12}
          aria-label="Raw configuration file text"
          bind:value={rawText}
        ></textarea>
      </details>

      {#if configError}
        <div class="notice danger notice-row">
          <span class="notice-icon"><Icon name="warning" size={15} /></span>
          <span>{configError}</span>
        </div>
      {/if}

      {#if saveReport}
        <div class="notice success">
          <strong>Saved &amp; verified ({formatBytes(saveReport.size_bytes)})</strong>
          <div class="mono" style="font-size: 11.5px; margin-top: 3px;">
            Backup saved to: {saveReport.backup_path}
          </div>
        </div>
      {/if}

      <div class="editor-actions">
        <Button variant="secondary" size="sm" onclick={() => (editorOpen = false)}>
          Close
        </Button>
        <Button variant="primary" size="sm" loading={savingConfig} onclick={handleSaveConfig}>
          {#if !savingConfig}
            <Icon name="shield-check" size={14} />
          {/if}
          {savingConfig ? 'Saving & verifying…' : 'Save & Verify to SD Card'}
        </Button>
      </div>
    </div>
  {/if}
</Modal>

<style>
  .browse-wrap {
    max-width: 980px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .eyebrow {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    font-weight: 650;
  }

  .stats-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    gap: 12px;
  }

  .stat-card {
    text-align: left;
    cursor: pointer;
    font: inherit;
    color: inherit;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .stat-card:hover {
    background: var(--bg-hover);
  }

  .stat-card.active {
    border-color: var(--accent-soft-border);
    background: var(--accent-soft-bg);
  }

  .stat-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .stat-well {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .stat-well.accent {
    background: var(--accent-soft-bg);
    color: var(--accent-soft-text);
  }

  .stat-well.info {
    background: var(--info-bg);
    color: var(--info-text);
  }

  .stat-well.warn {
    background: var(--warn-bg);
    color: var(--warn-text);
  }

  .stat-well.neutral {
    background: var(--bg-subtle);
    color: var(--text-secondary);
    border: 1px solid var(--border-subtle);
  }

  .stat-num {
    font-size: 24px;
    font-weight: 700;
    line-height: 1.1;
  }

  .stat-sub {
    font-size: 12px;
  }

  .filter-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .filter-top {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .search-grow {
    flex: 1 1 240px;
    width: auto;
  }

  .pill-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .format-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .filter-pill {
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 4px 11px;
    font: inherit;
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
  }

  .filter-pill.small {
    padding: 2px 9px;
    font-size: 11.5px;
  }

  .filter-pill.active {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
    color: var(--accent-soft-text);
    font-weight: 650;
  }

  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }

  .section-head h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 650;
  }

  .item-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .item-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .row-icon {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .row-icon.accent {
    color: var(--accent);
  }

  .row-icon.info {
    color: var(--info-text);
  }

  .row-icon.warn {
    color: var(--warn-text);
  }

  .item-main {
    min-width: 0;
    flex: 1;
  }

  .item-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 13.5px;
  }

  .item-path {
    font-size: 11.5px;
    margin-top: 2px;
    word-break: break-all;
  }

  .item-desc {
    font-size: 12px;
    margin-top: 2px;
  }

  .section-more {
    margin-top: 10px;
    display: flex;
    justify-content: flex-end;
  }

  .row-gap {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .editor-stack {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .quick-settings {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .setting-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 6px 0;
    border-top: 1px solid var(--border-subtle);
  }

  .setting-row:first-of-type {
    border-top: none;
    padding-top: 0;
  }

  .setting-copy {
    flex: 1;
  }

  .setting-label {
    font-weight: 600;
    font-size: 13px;
    cursor: pointer;
  }

  .setting-ctrl {
    flex-shrink: 0;
  }

  .raw-details {
    border-top: none;
    padding-top: 0;
  }

  .raw-details summary {
    margin-bottom: 8px;
  }

  .raw-editor {
    width: 100%;
    min-height: 220px;
    padding: 10px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text);
    font-size: 12px;
    line-height: 1.45;
    resize: vertical;
  }

  .editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
