<script lang="ts">
  import {
    exportSaveSnapshot,
    listRosalinaScreenshots,
    listSaveBackups,
    pickFolder,
    previewSaveRestore,
    pullScreenshotsToMac,
  } from '../api';
  import CopySave from '../ui/CopySave.svelte';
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

  import DisplayCover from '../ui/DisplayCover.svelte';
  import LibraryArtwork from './LibraryArtwork.svelte';
  import { groups, inGroup, displayItems, keyFor, type Filter, type LibraryItem } from '../library';

  interface Props {
    section: 'browse' | 'saves' | 'files';
    copying?:boolean;
    excludeSaves?: Set<string>;
    initialPath?: string;
    artworkBusy?: boolean;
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
    copying=$bindable(false), section, initialPath, excludeSaves, artworkBusy = $bindable(false),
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
  let category = $state<Filter>('all');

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

  let supplementalError = $state('');
  let supplementalLoading = $state(false);
  $effect(() => {
    const path = cardPath;
    const active = section;
    if (!inventory || active === 'browse') return;
    let cancelled = false;
    supplementalLoading = true;
    supplementalError = '';
    saveInventory = null;
    galleryReport = null;
    const pending = active === 'saves'
      ? listSaveBackups(path).then(data => { if (!cancelled) saveInventory = data; })
      : listRosalinaScreenshots(path).then(data => { if (!cancelled) galleryReport = data; });
    pending.catch(e => { if (!cancelled) supplementalError = String(e); })
      .finally(() => { if (!cancelled) supplementalLoading = false; });
    return () => { cancelled = true; };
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

  let selected = $state<LibraryItem | null>(null);
  let artworkOpen = $state(false);
  // Only user-supplied names are saved. No card paths or library scans are persisted.
  let revision = $state(0);
  let draftName = $state('');
  let nameError = $state('');
  const items = $derived.by(() => {
    revision;
    return displayItems(inventory);
  });

  function showTitle(item: LibraryItem) {
    selected = item;
    draftName = item.alias;
    nameError = '';
  }

  function saveName() {
    if (!selected?.unnamed) return;
    try {
      const key = keyFor(selected.id);
      if (draftName.trim()) window.localStorage.setItem(key, draftName.trim());
      else window.localStorage.removeItem(key);
      revision++;
      selected = null;
    } catch { nameError = 'Lens could not save this name on your Mac.'; }
  }
  const options = Object.keys(groups) as Filter[];
  const headings = {games:'Games',homebrew:'Homebrew',packages:'Installers',other:'Other titles and system apps'};
  const sections = $derived(Object.entries(headings).map(([id, title]) => ({
    title, books: visible.filter(t => t.group === id),
  })).filter(s => s.books.length));
  let openedPath = '';
  $effect(() => {
    if (initialPath && initialPath !== openedPath) {
      const match = items.find(item => item.path === initialPath);
      if (match) { openedPath = initialPath; showTitle(match); }
    }
  });
  const query = $derived(searchQuery.trim().toLowerCase());
  const visible = $derived(items.filter(item => inGroup(item, category) && item.search.includes(query)));
  const saves = $derived(items.filter(item => item.save && !excludeSaves?.has(item.save)));
  const extraSaves = $derived((inventory?.extras ?? []).filter(e => e.kind === 'save' && !excludeSaves?.has(e.rel_path) &&
    !saveInventory?.groups.some(group => group.snapshots.some(snap =>
      snap.rel_path === e.rel_path || snap.rel_path.startsWith(e.rel_path + '/') || e.rel_path.startsWith(snap.rel_path + '/')))));
  const files = $derived([
    ...(inventory?.homebrew ?? []).filter(a => ['gm9_script', 'firm_payload'].includes(a.kind)).map(a => ({...a, detail:a.note})),
    ...(inventory?.extras ?? []).filter(e => e.kind !== 'save'),
  ]);
</script>

{#snippet thumb(item: LibraryItem)}
  <span class="thumb"><DisplayCover {item}/></span>
{/snippet}

{#snippet reveal(rel:string)}
  <Button variant="ghost" size="xs" onclick={() => onReveal(joinCardPath(rel))}><Icon name="folder" size={15}/> Show in Finder</Button>
{/snippet}

<div class="collection view-enter">
  {#if error}
    <div role="alert" class="notice danger">{error} <Button onclick={onRefresh}>Try again</Button></div>
  {:else if loading && !inventory}
    <div class="activity-banner" role="status"><Spinner size={16}/> Reading titles and artwork from the card…</div>
  {:else if inventory}
    {#if inventory.truncated}<p class="notice warn">Scan limit reached. Some files may be missing from this view.</p>{/if}
    {#if section === 'browse'}
      {#if inventory.previews_limited}<p class="notice info">Preview limit reached. Some titles appear without artwork.</p>{/if}
      <div class="library-tools">
        <div class="scope" role="group" aria-label="Filter library">
          {#each options as option}
            <button aria-pressed={category === option} onclick={() => category = option}>{groups[option]}</button>
          {/each}
        </div>
        <label class="find"><Icon name="search" size={17}/>
          <input type="search" aria-label="Search library" bind:value={searchQuery} placeholder="Search titles or codes" />
        </label>
        <button class="art-action" onclick={() => artworkOpen = true}><Icon name="layers"/> Manage covers</button>
      </div>
      {#if loading}<p role="status">Updating library…</p>{/if}
      {#if !items.length}
        <section class="blank"><Icon name="gamepad" size={38}/><h2>No titles found</h2>
          <p>Games, installed titles and homebrew will appear here. Check the folder or explore Software to set up this card.</p>
          {@render reveal('')}
        </section>
      {:else if !visible.length}
        <section class="blank"><h2>No matching titles</h2>
          <Button onclick={() => { searchQuery = ''; category = 'all'; }}>Show all titles</Button>
        </section>
      {:else}
        {#if query}<p role="status" class="muted">{visible.length} {visible.length === 1 ? 'match' : 'matches'}</p>{/if}
        {#each sections as group}
        <section>
        <h2 class="group-title">{group.title} <span>{group.books.length}</span></h2>
        <ul class="shelf" aria-label={group.title}>
          {#each group.books as item (item.path)}
            <li>
              <button class="book" onclick={() => showTitle(item)} aria-haspopup="dialog" title={item.name + ' · ' + item.label}>
                {@render thumb(item)}
                <strong>{item.name}</strong>
                <small class:code={!!item.code || item.caption === item.id}>{item.caption}</small>
              </button>
            </li>
          {/each}
        </ul>
        </section>
        {/each}
      {/if}
    {:else if section === 'saves'}
      <section>
        <h2>Other save files</h2>
        <p class="intro">These files have no confirmed player. Lens keeps them separate until their owner is known.</p>
        <ul class="item-list">
          {#each saves as item}
            <li class="item-row">
              {#if item.image}<img class="mini" src={item.icon || item.image} alt="" />{:else}<Icon name="save" />{/if}
              <div class="item-main"><strong>{item.name}</strong><div class="item-path mono">{item.save}</div></div>
              <CopySave source={{cardPath}} paths={[item.save!]} bind:busy={copying}/>
              {@render reveal(item.save!)}
            </li>
          {/each}
          {#each extraSaves as save}
            <li class="item-row"><Icon name="save"/><div class="item-main"><strong>{save.name}</strong>
              <div class="item-path">{save.detail} · {formatBytes(save.size_bytes)}</div><div class="item-path mono">{save.rel_path}</div></div>
              <CopySave source={{cardPath}} paths={[save.rel_path]} bind:busy={copying}/>
              {@render reveal(save.rel_path)}
            </li>
          {/each}
        </ul>
        {#if !saves.length && !extraSaves.length}<p class="quiet">No unassigned files found.</p>{/if}
      </section>
      {#if supplementalLoading}<p role="status">Checking for backups…</p>
      {:else if supplementalError}<p class="notice warn">{supplementalError}</p>
      {:else if !saveInventory?.groups.length}<h2>Save backups</h2><p class="quiet">No Checkpoint or Aura backups found.</p>{/if}
      {#if saveInventory && saveInventory.groups.length > 0}
        <section >
          <div class="section-head">
            <h3 class="tnum">
              Save backups ({saveInventory.total_snapshots} snapshots · {formatBytes(saveInventory.total_bytes)})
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
                      Preview restore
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


    {:else}
      <section>
        <h2>Configuration files</h2>
        <p class="intro">Edit supported settings or open the original files in Finder.</p>
        <ul class="item-list">
          {#each inventory.configs as cfg}
            <li class="item-row"><Icon name="sliders"/><div class="item-main"><strong>{cfg.title}</strong>
              <div class="item-path mono">{cfg.rel_path}</div></div>
              {@render reveal(cfg.rel_path)}
              <Button onclick={() => openConfigEditor(cfg)}>Edit</Button>
            </li>
          {:else}<li class="quiet">No supported settings files found.</li>{/each}
        </ul>
      </section>
      {#if files.length}
        <section>
          <h2>Tools, backups and media</h2>
          <ul class="item-list">
            {#each files as file}
              <li class="item-row"><Icon name="folder"/><div class="item-main"><strong>{file.name}</strong>
                <div class="item-path">{file.detail}{file.size_bytes ? ' · ' + formatBytes(file.size_bytes) : ''}</div>
                <div class="item-path mono">{file.rel_path}</div></div>
                {@render reveal(file.rel_path)}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
      {#if supplementalLoading}<p role="status">Checking for screenshots…</p>
      {:else if supplementalError}<p class="notice warn">{supplementalError}</p>{/if}
      {#if galleryReport && galleryReport.pairs.length > 0}
        <section >
          <div class="section-head">
            <h3 class="tnum">Rosalina screenshots ({galleryReport.pairs.length} pairs)</h3>
            <Button variant="secondary" size="xs" loading={pullBusy} onclick={handlePullScreenshots}>
              Export all as PNG…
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
            {#each galleryReport.pairs as pair}
              <li class="item-row">
                {#if pair.preview}<img class="mini" src={pair.preview} alt=""/>{:else}<Icon name="grid"/>{/if}
                <div class="item-main">
                  <strong class="mono">{pair.stem}</strong>
                  <div class="mono muted item-path tnum">{formatBytes(pair.total_bytes)}</div>
                </div>
                {#if pair.top_rel_path || pair.bot_rel_path}{@render reveal(pair.top_rel_path || pair.bot_rel_path!)}{/if}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  {/if}
</div>

<Modal open={!!selected} title="Title details" onclose={() => selected = null}>
  {#if selected}
    {@const item = selected}
    <div class="detail">
      {@render thumb(item)}
      <div>
        <h2>{item.name}</h2>
        {#if item.code}<p class="mono muted">{item.code}</p>{/if}
        <p>{item.platform} · {item.format}</p>
        {#if item.publisher}<p>{item.publisher}</p>{/if}
        {#if item.unnamed && !item.catalogName && !item.alias}
          <p class="muted">No reliable name found. You can add one below.</p>
        {/if}
        {#if item.note && item.note !== item.name}<p class="muted">{item.note}</p>{/if}
      </div>
    </div>
    {#if item.kind === 'installed'}
      <section class="manage-note">
        <strong>Manage on your 3DS</strong>
        <p>Back up your save before removing this title. On the console, open System Settings → Data Management → Nintendo 3DS → Software. Deleting folders in Finder can damage the installation.</p>
      </section>
    {:else if item.kind === 'package'}
      <section class="manage-note"><strong>Installer file</strong>
        <p>Install trusted homebrew on your 3DS with FBI. Removing the installer file leaves any installed copy in place.</p></section>
    {/if}
    {#if item.unnamed}
      <details class="rename" open={!!item.alias || !item.catalogName}><summary>Customize display name</summary>
      <form class="local-name" onsubmit={event => {event.preventDefault(); saveName();}}>
        <label for="title-name">Display name on this Mac</label>
        <div><input id="title-name" maxlength="120" placeholder="Enter a title" bind:value={draftName} />
          <Button type="submit" disabled={draftName.trim() === item.alias}>{draftName.trim() || !item.alias ? 'Save name' : 'Remove name'}</Button>
        </div>
        {#if nameError}<p class="notice danger">{nameError}</p>{/if}
      </form>
      </details>
      {#if item.catalogName}<small class="muted">Title data from No-Intro via Libretro Database · adapted under CC BY-SA 4.0</small>{/if}
    {/if}
    <dl>
      {#if item.id && item.name !== item.id}<dt>Title ID</dt><dd class="mono">{item.id}</dd>{/if}
      {#if item.size}<dt>Size</dt><dd>{formatBytes(item.size)}</dd>{/if}
      <dt>Location</dt><dd class="mono">{item.path}</dd>
      {#if item.save}<dt>Save file</dt><dd class="mono">{item.save}</dd>{/if}
    </dl>
    <div class="actions">
      {#if item.save}<Button onclick={() => onReveal(joinCardPath(item.save!))}>Show save in Finder</Button>{/if}
      <Button variant="primary" onclick={() => onReveal(joinCardPath(item.path))}>Show {item.kind === 'installed' ? 'folder' : 'item'} in Finder</Button>
    </div>
  {/if}
</Modal>
<Modal open={artworkOpen} title="Manage covers" locked={artworkBusy} onclose={() => artworkOpen = false}>
  {#if artworkOpen}<LibraryArtwork {cardPath} bind:busy={artworkBusy} onChanged={onRefresh}/>{/if}
</Modal>

<Modal
  open={previewOpen}
  title="Preview restore"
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
  .collection {color:var(--ink)}
  .scope {display:flex;gap:2px;border-radius:10px;padding:3px;background:var(--rail)}
  .scope button {background:none;border:none;color:var(--note);font-size:13px;font-family:inherit;font-weight:600;cursor:pointer;padding:9px 13px;border-radius:7px}
  .scope button[aria-pressed=true] {color:var(--ink);background:var(--paper);box-shadow:0 1px 3px #12232120}
  .group-title {margin:0 0 14px;display:flex;align-items:baseline;gap:9px}
  .group-title span {font-size:14px;color:var(--note);font-weight:500;letter-spacing:0}
  @media(max-width:1000px){.scope button{padding-inline:9px}}
  h2,h3 {font-size:20px;letter-spacing:-.025em;margin:0;font-weight:680;line-height:1.25}
  .library-tools,.find,.art-action,.actions,.section-head,.item-row,.item-title-row {display:flex;align-items:center;gap:10px}
  .library-tools {gap:12px;flex-wrap:wrap;margin:0 0 24px}
  .find,select,.art-action {box-sizing:border-box;font:inherit;font-size:14px;color:inherit;height:39px;border-radius:9px;padding:0 12px;border:1px solid var(--rule);background:var(--paper)}
  .find {flex:1;min-width:195px;color:var(--note);background:var(--bg-subtle)}
  .find input {appearance:none;background:transparent;width:100%;min-width:0;color:var(--ink);font:inherit;border:0;padding:0;outline:0;box-shadow:none}
  .find:focus-within,.book:focus-visible {outline:2px solid var(--accent);outline-offset:3px}
  select,.art-action {cursor:pointer;font-weight:550}
  .art-action {color:var(--accent);border-color:transparent}
  .art-action:hover {background:var(--bg-subtle)}
  .shelf,.item-list {list-style:none;padding:0;margin:0}
  .shelf {display:grid;grid-template-columns:repeat(auto-fill,minmax(122px,1fr));gap:26px 20px}
  .shelf li {min-width:0}
  .book {background:transparent;border:0;text-align:left;color:inherit;font:inherit;cursor:pointer;width:100%;padding:0;border-radius:10px;display:block}
  .thumb {display:block;aspect-ratio:1;border-radius:10px;overflow:hidden;box-shadow:0 1px 3px #12232116,0 0 0 1px #1923210e}
  .book:hover .thumb {outline:2px solid var(--accent);outline-offset:3px}
  .book:hover strong {color:var(--accent)}
  .book strong {display:-webkit-box;-webkit-line-clamp:2;line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;font-size:14px;margin:10px 0 3px;line-height:1.25;overflow-wrap:anywhere;letter-spacing:-.01em}
  .book small.code {font:500 12px/1.35 ui-monospace,Menlo,monospace;overflow-wrap:anywhere}
  .book small,.item-path,.intro,.quiet,.blank p,dt {color:var(--note)}
  .book small {font-size:12.5px;line-height:1.25;display:block}
  .blank {max-width:400px;margin:60px auto;text-align:center}
  .blank h2 {margin:14px 0}
  .detail {display:grid;grid-template-columns:minmax(106px,32%) 1fr;align-items:center;gap:24px;overflow-wrap:anywhere}
  .detail p {margin:6px 0 0}
  .manage-note {padding:14px 16px;margin:18px 0;background:var(--bg-subtle);border-radius:10px;font-size:13px}
  .manage-note p {margin:4px 0 0}
  .rename {margin:12px 0}
  .rename summary {cursor:pointer;font-weight:600}
  .local-name {margin-top:20px;display:grid;gap:6px;font-weight:600}
  .local-name div {display:flex;gap:8px}
  .local-name input {min-width:0;flex:1;font-weight:400}
  dl {display:grid;grid-template-columns:106px 1fr;gap:10px;border-block:1px solid var(--rule);padding:18px 0;margin:20px 0;font-size:13px}
  dd {overflow-wrap:anywhere;margin:0}
  .actions {justify-content:flex-end;flex-wrap:wrap}
  .intro {margin:5px 0 12px;font-size:14px}
  .quiet {padding:14px;background:var(--bg-subtle);border-radius:8px;margin:12px 0 24px}
  section {margin:0 0 30px}
  .item-row {gap:14px;min-height:60px;padding:12px 0;border-bottom:1px solid var(--rule)}
  .item-main {min-width:0;flex:1;overflow-wrap:anywhere}
  .item-title-row {flex-wrap:wrap;gap:6px}
  .item-path {font-size:12px;margin-top:3px}
  .mini {width:40px;height:40px;object-fit:contain;border-radius:5px}
  .section-head {justify-content:space-between;margin-bottom:12px;flex-wrap:wrap}
  .row-icon {color:var(--accent)}
  @media(max-width:1000px){.shelf {grid-template-columns:repeat(auto-fill,minmax(113px,1fr));gap:20px 16px}.library-tools {gap:7px}.find,select,.art-action {padding-inline:9px;font-size:13px}}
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
