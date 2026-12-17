<script lang="ts">
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    addCommunityShell,
    addLocalShell,
    detectLocalSakuraBuild,
    getShellCatalog,
    installSwitcherBootloader,
    inspectSwitcher,
    pickNdsFile,
    removeShell,
    saveSwitcherConfig,
  } from '../api';
  import {
    formatBytes,
    isDsFlashcartTarget,
    type AutobootMode,
    type BootHotkey,
    type CatalogShellSpec,
    type DeviceTarget,
    type ShellEntry,
    type ShellFamily,
    type SwitcherConfig,
    type SwitcherStatus,
  } from '../types';

  interface Props {
    cardPath: string;
    target: DeviceTarget;
    busy?: boolean;
    onChanged?: () => void;
  }

  let { cardPath, target, onChanged, busy=$bindable(false) }: Props = $props();

  const HOTKEYS: Array<{ value: BootHotkey; label: string }> = [
    { value: 'none', label: 'No Hotkey' },
    { value: 'A', label: 'Hold A' },
    { value: 'B', label: 'Hold B' },
    { value: 'X', label: 'Hold X' },
    { value: 'Y', label: 'Hold Y' },
    { value: 'L', label: 'Hold L' },
    { value: 'R', label: 'Hold R' },
    { value: 'UP', label: 'Hold Up' },
    { value: 'DOWN', label: 'Hold Down' },
    { value: 'LEFT', label: 'Hold Left' },
    { value: 'RIGHT', label: 'Hold Right' },
    { value: 'SELECT', label: 'Hold SELECT' },
    { value: 'START', label: 'Hold START' },
    { value: 'L+R', label: 'Hold L + R' },
  ];

  const MENU_TRIGGERS: Array<{ value: BootHotkey; label: string }> = [
    { value: 'X', label: 'X Button (Default)' },
    { value: 'SELECT', label: 'SELECT' },
    { value: 'START', label: 'START' },
    { value: 'L+R', label: 'L + R' },
    { value: 'A', label: 'A Button' },
    { value: 'B', label: 'B Button' },
    { value: 'Y', label: 'Y Button' },
    { value: 'L', label: 'L Shoulder' },
    { value: 'R', label: 'R Shoulder' },
  ];

  const FAMILIES: Array<{ value: ShellFamily; label: string }> = [
    { value: 'aura_lite', label: 'Aura Lite' },
    { value: 'pico_launcher', label: 'Pico-Launcher' },
    { value: 'akmenu_next', label: 'AKMenu-Next (Wood)' },
    { value: 'twilight_menu', label: 'TWiLight Menu++' },
    { value: 'ysmenu', label: 'RetroGameFan YSMenu' },
    { value: 'm3_sakura', label: 'M3 Sakura' },
    { value: 'godmode9i', label: 'GodMode9i' },
    { value: 'custom', label: 'Custom Homebrew' },
  ];

  let status = $state<SwitcherStatus | null>(null);
  let catalog = $state<CatalogShellSpec[]>([]);
  let localSakuraPath = $state<string | null>(null);

  let loading = $state(false);
  let busyLabel = $state<string | null>(null);
  $effect(()=>{busy=loading||!!busyLabel;return ()=>{busy=false}});
  let errorMsg = $state<string | null>(null);
  let successMsg = $state<string | null>(null);

  let ensurePicoLoader = $state(true);

  // Add Community Shell modal/state
  let pendingCatalog = $state<CatalogShellSpec | null>(null);
  let addVersionTag = $state('');
  let addHotkey = $state<BootHotkey>('none');
  let addSetDefault = $state(false);

  // Import Local .nds state
  let localNdsPath = $state('');
  let localName = $state('');
  let localVersion = $state('test-v1');
  let localFamily = $state<ShellFamily>('aura_lite');
  let localLoaderDir = $state('/_pico');
  let localHotkey = $state<BootHotkey>('none');
  let localSetDefault = $state(false);

  // Edit & Remove state
  let editingShell = $state<ShellEntry | null>(null);
  let confirmRemoveId = $state<string | null>(null);

  const switcherSupported = $derived(isDsFlashcartTarget(target));

  let lastKey = '';
  $effect(() => {
    const key = `${cardPath}::${target}`;
    if (key !== lastKey) {
      lastKey = key;
      if (!isDsFlashcartTarget(target)) {
        status = null;
        catalog = [];
        errorMsg = null;
        return;
      }
      void reloadAll();
    }
  });

  async function reloadAll() {
    loading = true;
    errorMsg = null;
    try {
      const [st, cat, sakuraBuild] = await Promise.all([
        inspectSwitcher(cardPath, target),
        getShellCatalog(target),
        detectLocalSakuraBuild(),
      ]);
      status = st;
      catalog = cat;
      localSakuraPath = sakuraBuild;
      ensurePicoLoader = !st.has_pico_loader_runtime;
    } catch (e) {
      errorMsg = String(e);
    } finally {
      loading = false;
    }
  }

  function applyStatus(next: SwitcherStatus, msg?: string) {
    status = next;
    ensurePicoLoader = !next.has_pico_loader_runtime;
    if (msg) successMsg = msg;
    onChanged?.();
  }

  async function handleInstallSwitcher() {
    busyLabel = 'Installing Lumen Switcher & runtime…';
    errorMsg = null;
    successMsg = null;
    try {
      const next = await installSwitcherBootloader(cardPath, target, ensurePicoLoader);
      applyStatus(
        next,
        `Lumen Switcher staged cleanly at /${next.boot_entry_rel_path}.`,
      );
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyLabel = null;
    }
  }

  async function commitConfig(cfg: SwitcherConfig, msg: string) {
    busyLabel = 'Saving switcher config…';
    errorMsg = null;
    successMsg = null;
    try {
      const next = await saveSwitcherConfig(cardPath, target, cfg);
      applyStatus(next, msg);
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyLabel = null;
    }
  }

  function cloneConfig(): SwitcherConfig | null {
    if (!status) return null;
    return JSON.parse(JSON.stringify(status.config)) as SwitcherConfig;
  }

  async function handleSetDefault(shellId: string) {
    const cfg = cloneConfig();
    if (!cfg) return;
    cfg.default_id = shellId;
    await commitConfig(cfg, 'Default boot shell updated.');
  }

  async function handleHotkeyChange(shellId: string, hotkey: BootHotkey) {
    const cfg = cloneConfig();
    if (!cfg) return;
    const item = cfg.shells.find((s) => s.id === shellId);
    if (!item) return;
    item.hotkey = hotkey;
    await commitConfig(cfg, `Updated boot hotkey for ${item.name}.`);
  }

  async function handleMoveShell(index: number, delta: number) {
    const cfg = cloneConfig();
    if (!cfg) return;
    const nextIdx = index + delta;
    if (nextIdx < 0 || nextIdx >= cfg.shells.length) return;
    const [item] = cfg.shells.splice(index, 1);
    cfg.shells.splice(nextIdx, 0, item);
    await commitConfig(cfg, 'Shell display order updated.');
  }

  async function handleUpdateBootSettings(
    mode: AutobootMode,
    countdown: number,
    menuHotkey: BootHotkey,
    rememberLast: boolean,
  ) {
    const cfg = cloneConfig();
    if (!cfg) return;
    cfg.autoboot_mode = mode;
    cfg.countdown_sec = countdown;
    cfg.menu_hotkey = menuHotkey;
    cfg.remember_last = rememberLast;
    await commitConfig(cfg, 'Boot preferences saved to /_switcher/config.json.');
  }

  function openAddCatalogModal(spec: CatalogShellSpec) {
    pendingCatalog = spec;
    addVersionTag = spec.default_version_hint === 'latest' ? '' : spec.default_version_hint;
    addHotkey = 'none';
    addSetDefault = (status?.shells.length ?? 0) === 0;
  }

  async function handleConfirmAddCatalog() {
    if (!pendingCatalog) return;
    const spec = pendingCatalog;
    pendingCatalog = null;
    busyLabel = `Fetching & installing ${spec.name}…`;
    errorMsg = null;
    successMsg = null;
    try {
      const ver = addVersionTag.trim() ? addVersionTag.trim() : null;
      const next = await addCommunityShell(
        cardPath,
        target,
        spec.id,
        ver,
        addHotkey,
        addSetDefault,
      );
      applyStatus(next, `Added ${spec.name} to your Multi-Shell Switcher!`);
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyLabel = null;
    }
  }

  async function handleBrowseLocalNds() {
    const picked = await pickNdsFile();
    if (picked) {
      localNdsPath = picked;
      if (!localName.trim()) {
        const stem = picked.split('/').pop()?.replace(/\.nds$/i, '') ?? 'Custom Shell';
        localName = stem;
      }
    }
  }

  async function handleImportLocalShell() {
    if (!localNdsPath.trim()) {
      errorMsg = 'Choose a .nds binary first.';
      return;
    }
    busyLabel = `Copying ${localName || 'custom shell'} onto SD card…`;
    errorMsg = null;
    successMsg = null;
    try {
      const next = await addLocalShell(
        cardPath,
        target,
        localNdsPath,
        localName.trim() || 'Custom Shell',
        localVersion.trim() || 'local',
        localFamily,
        localLoaderDir.trim() || '/_pico',
        localHotkey,
        localSetDefault,
      );
      applyStatus(next, `Added local shell '${localName.trim() || 'Custom Shell'}'.`);
      localNdsPath = '';
      localName = '';
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyLabel = null;
    }
  }

  async function handleSaveEditModal() {
    if (!editingShell) return;
    const cfg = cloneConfig();
    if (!cfg) return;
    const idx = cfg.shells.findIndex((s) => s.id === editingShell!.id);
    if (idx !== -1) {
      cfg.shells[idx] = { ...editingShell };
    }
    const editedName = editingShell.name;
    editingShell = null;
    await commitConfig(cfg, `Saved changes for ${editedName}.`);
  }

  async function handleRemoveShell(shellId: string) {
    busyLabel = 'Removing shell version…';
    errorMsg = null;
    successMsg = null;
    confirmRemoveId = null;
    try {
      const next = await removeShell(cardPath, target, shellId);
      applyStatus(next, 'Shell removed from Switcher (your ROMs & saves were untouched).');
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyLabel = null;
    }
  }
</script>

<div class="switcher-wrap view-enter">
  {#if !switcherSupported}
    <section class="card">
      <div class="notice info">
        <div class="notice-row">
          <span class="notice-icon"><Icon name="info" size={16} /></span>
          <span>
            Lumen Switcher is only available for DS flashcart microSD cards (internal Nintendo 3DS SD cards and RP2040 USB bootloaders are excluded).
          </span>
        </div>
      </div>
    </section>
  {:else}
  {#if loading && !status}
    <div class="activity-banner">
      <Spinner size={16} />
      <span>Inspecting Lumen Switcher configuration…</span>
    </div>
  {/if}

  {#if busyLabel}
    <div class="activity-banner">
      <Spinner size={16} />
      <span>{busyLabel}</span>
    </div>
  {/if}

  {#if errorMsg}
    <div class="notice danger">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="warning" size={16} /></span>
        <span>{errorMsg}</span>
      </div>
    </div>
  {/if}

  {#if successMsg}
    <div class="notice info">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="check-circle" size={16} /></span>
        <span>{successMsg}</span>
      </div>
    </div>
  {/if}

  {#if status}
    <!-- 1. Bootloader & Behavior Card -->
    <section class="card hero-card">
      <div class="hero-top">
        <div>
          <h2>Startup menu</h2>
          <p class="muted" style="margin: 4px 0 0; font-size: 13px;">
            Use Lumen Switcher to choose a default menu and assign button shortcuts to other menus. Open Lumen in <strong>Aura Lite</strong> with
            <span class="mono">L + R + SELECT</span>.
          </p>
        </div>
        <div class="hero-actions">
          <Button
            variant={status.switcher_installed ? 'secondary' : 'primary'}
            size="md"
            loading={!!busyLabel}
            onclick={handleInstallSwitcher}
          >
            <Icon name="swap" size={15} />
            {status.switcher_installed ? 'Update Lumen Switcher' : 'Install Lumen Switcher'}
          </Button>
        </div>
      </div>

      <div class="status-pills">
        <Badge tone={status.switcher_installed ? 'accent' : 'warn'}>
          {status.switcher_installed ? 'Lumen Switcher Ready' : 'Lumen Not Installed'}
        </Badge>
        <Badge tone={status.has_pico_loader_runtime ? 'accent' : 'warn'}>
          {status.has_pico_loader_runtime ? 'Pico-Loader Runtime Ready' : 'Pico-Loader Runtime Missing'}
        </Badge>
        <Badge tone="neutral">
          Boot Path: <span class="mono">/{status.boot_entry_rel_path}</span>
        </Badge>
        {#if status.switcher_size_bytes}
          <Badge tone="neutral">{formatBytes(status.switcher_size_bytes)}</Badge>
        {/if}
      </div>

      {#if !status.switcher_installed}
        <label class="inline-check" style="margin-top: 10px;">
          <input type="checkbox" bind:checked={ensurePicoLoader} />
          <span>Also download &amp; install Pico-Loader runtime (<span class="mono">/_pico/</span>) if missing</span>
        </label>
      {/if}

      {#if status.has_existing_non_switcher_boot && !status.switcher_installed}
        <div class="notice info" style="margin-top: 10px;">
          <div class="notice-row">
            <span class="notice-icon"><Icon name="shield-check" size={16} /></span>
            <span>
              An existing launcher was found at <span class="mono">/{status.boot_entry_rel_path}</span>.
              Installing DS Switcher automatically preserves it as <strong>Previous Launcher</strong> inside
              <span class="mono">/_switcher/shells/previous-boot/</span>.
            </span>
          </div>
        </div>
      {/if}

      {#each status.warnings as warn}
        <div class="notice warn" style="margin-top: 10px;">
          <div class="notice-row">
            <span class="notice-icon"><Icon name="warning" size={16} /></span>
            <span>{warn}</span>
          </div>
        </div>
      {/each}

      <div class="boot-prefs-grid">
        <label class="field">
          <span class="field-label">Startup Behavior</span>
          <select
            class="input"
            value={status.config.autoboot_mode}
            onchange={(e) => {
              const val = (e.currentTarget as HTMLSelectElement).value as AutobootMode;
              void handleUpdateBootSettings(
                val,
                status!.config.countdown_sec,
                status!.config.menu_hotkey,
                status!.config.remember_last,
              );
            }}
          >
            <option value="instant">Instant Boot Default (hold hotkey for menu)</option>
            <option value="countdown">Show Brief Countdown Before Default</option>
            <option value="menu">Always Open Shell Picker Menu</option>
          </select>
        </label>

        <label class="field">
          <span class="field-label">Hold On Boot for Menu</span>
          <select
            class="input"
            value={status.config.menu_hotkey}
            onchange={(e) => {
              const val = (e.currentTarget as HTMLSelectElement).value as BootHotkey;
              void handleUpdateBootSettings(
                status!.config.autoboot_mode,
                status!.config.countdown_sec,
                val,
                status!.config.remember_last,
              );
            }}
          >
            {#each MENU_TRIGGERS as opt}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </label>

        {#if status.config.autoboot_mode === 'countdown'}
          <label class="field">
            <span class="field-label">Countdown (sec)</span>
            <select
              class="input"
              value={String(status.config.countdown_sec)}
              onchange={(e) => {
                const sec = Number((e.currentTarget as HTMLSelectElement).value) || 2;
                void handleUpdateBootSettings(
                  status!.config.autoboot_mode,
                  sec,
                  status!.config.menu_hotkey,
                  status!.config.remember_last,
                );
              }}
            >
              <option value="1">1 second</option>
              <option value="2">2 seconds</option>
              <option value="3">3 seconds</option>
              <option value="4">4 seconds</option>
              <option value="5">5 seconds</option>
            </select>
          </label>
        {/if}

        <label class="inline-check" style="align-self: end; padding-bottom: 6px;">
          <input
            type="checkbox"
            checked={status.config.remember_last}
            onchange={(e) => {
              const checked = (e.currentTarget as HTMLInputElement).checked;
              void handleUpdateBootSettings(
                status!.config.autoboot_mode,
                status!.config.countdown_sec,
                status!.config.menu_hotkey,
                checked,
              );
            }}
          />
          <span>Remember last booted shell</span>
        </label>
      </div>

      <div class="shortcuts-strip">
        <div><strong>Boot normal:</strong> Auto-boots Default</div>
        <div><strong>Hold shell hotkey:</strong> Instant-boots that build</div>
        <div><strong>Hold {status.config.menu_hotkey}:</strong> Opens Switcher Menu</div>
        <div><strong>In Aura Lite:</strong> <span class="mono">L+R+SELECT</span> opens Switcher</div>
      </div>
    </section>

    <!-- 2. Installed Shells & Versions Card -->
    <section class="card">
      <div class="section-head">
        <div>
          <div class="eyebrow">Configured Environments</div>
          <h3>Installed Shells &amp; Versions ({status.shells.length})</h3>
        </div>
        <Button variant="ghost" size="xs" onclick={reloadAll}>
          <Icon name="refresh" size={13} />
          Refresh
        </Button>
      </div>

      {#if status.shells.length === 0}
        <p class="muted" style="margin: 8px 0 0;">
          No shells registered yet. Install one from the catalog below or import a local <span class="mono">.nds</span> build.
        </p>
      {:else}
        <div class="shell-list">
          {#each status.shells as item, idx}
            <div class={`shell-row ${item.is_default ? 'is-default' : ''}`}>
              <div class="shell-main">
                <div class="shell-title-line">
                  <button
                    type="button"
                    class={`star-btn ${item.is_default ? 'active' : ''}`}
                    title={item.is_default ? 'Current Default Boot Shell' : 'Set as Default Boot Shell'}
                    onclick={() => handleSetDefault(item.entry.id)}
                  >
                    {item.is_default ? '★ Default' : '☆ Set Default'}
                  </button>
                  <strong class="shell-name">{item.entry.name}</strong>
                  <Badge tone="accent">{item.entry.version || 'local'}</Badge>
                  <Badge tone={item.file_exists ? 'neutral' : 'danger'}>
                    {item.file_exists && item.file_size_bytes
                      ? formatBytes(item.file_size_bytes)
                      : 'Missing Binary'}
                  </Badge>
                </div>
                <div class="shell-meta mono">
                  {item.entry.nds_path} · loader: {item.entry.loader_dir}
                  {#if item.entry.notes} · {item.entry.notes}{/if}
                </div>
              </div>

              <div class="shell-controls">
                <select
                  class="input input-sm"
                  aria-label={`Boot hotkey for ${item.entry.name}`}
                  value={item.entry.hotkey}
                  onchange={(e) =>
                    handleHotkeyChange(
                      item.entry.id,
                      (e.currentTarget as HTMLSelectElement).value as BootHotkey,
                    )}
                >
                  {#each HOTKEYS as hk}
                    <option value={hk.value}>{hk.label}</option>
                  {/each}
                </select>

                <Button
                  variant="ghost"
                  size="xs"
                  disabled={idx === 0}
                  onclick={() => handleMoveShell(idx, -1)}
                >
                  ↑
                </Button>
                <Button
                  variant="ghost"
                  size="xs"
                  disabled={idx === status.shells.length - 1}
                  onclick={() => handleMoveShell(idx, 1)}
                >
                  ↓
                </Button>
                <Button
                  variant="secondary"
                  size="xs"
                  onclick={() => {
                    editingShell = { ...item.entry };
                  }}
                >
                  Edit
                </Button>

                {#if confirmRemoveId === item.entry.id}
                  <Button
                    variant="danger"
                    size="xs"
                    onclick={() => handleRemoveShell(item.entry.id)}
                  >
                    Confirm
                  </Button>
                  <Button variant="ghost" size="xs" onclick={() => (confirmRemoveId = null)}>
                    Cancel
                  </Button>
                {:else}
                  <Button
                    variant="ghost"
                    size="xs"
                    ariaLabel={`Remove ${item.entry.name}`}
                    onclick={() => (confirmRemoveId = item.entry.id)}
                  >
                    <Icon name="trash" size={13} />
                  </Button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <!-- 3. Community Catalog & Local Test Build Import -->
    <section class="card">
      <div class="eyebrow">Add Shells &amp; Versions</div>
      <h3>Community Solutions</h3>
      <p class="muted" style="margin: 4px 0 12px; font-size: 13px;">
        Add multiple versions side-by-side in isolated <span class="mono">/_switcher/shells/</span> folders without touching your ROMs or saves.
      </p>

      <div class="catalog-grid">
        {#each catalog as spec}
          {@const localReady = (spec.id === 'aura_lite' || spec.id === 'sakura_infinite') ? !!localSakuraPath : true}
          {@const isAuraSpec = spec.id === 'aura_lite' || spec.id === 'sakura_infinite'}
          <div class={`catalog-card ${!spec.compatible ? 'locked' : ''} ${isAuraSpec ? 'aura-signature' : ''}`}>
            <div class="catalog-head">
              <strong>{spec.name}</strong>
              {#if isAuraSpec}
                <span class="aura-chip">✦ Aura Preferred</span>
              {:else}
                <Badge tone={spec.is_brick_risk ? 'danger' : spec.compatible ? 'accent' : 'warn'}>
                  {spec.is_brick_risk
                    ? 'Brick Risk'
                    : spec.source_kind === 'local_build'
                      ? localSakuraPath
                        ? 'Local Build Ready'
                        : 'Needs .nds'
                      : 'Online Release'}
                </Badge>
              {/if}
            </div>
            <div class="catalog-tagline">{spec.tagline}</div>
            <p class="catalog-desc muted">{spec.description}</p>
            {#if spec.incompatibility_reason}
              <p class="catalog-warn">{spec.incompatibility_reason}</p>
            {/if}
            <div class="catalog-foot">
              <Button
                variant={(spec.id === 'aura_lite' || spec.id === 'sakura_infinite') && localReady ? 'primary' : 'secondary'}
                size="xs"
                disabled={!spec.compatible || !localReady || !!busyLabel}
                onclick={() => openAddCatalogModal(spec)}
              >
                <Icon name="download" size={13} />
                Add {spec.name}
              </Button>
            </div>
          </div>
        {/each}
      </div>

      <div class="divider"></div>

      <div>
        <div class="eyebrow">Custom / Dev Version</div>
        <h3 style="margin-bottom: 8px;">Import Any <span class="mono">.nds</span> Shell or Test Build</h3>
        <div class="import-grid">
          <div class="field field-wide">
            <span class="field-label">Local .nds Binary</span>
            <div class="file-pick-row">
              <input
                class="input mono"
                type="text"
                placeholder="/path/to/LAUNCHER.nds or custom_shell.nds"
                bind:value={localNdsPath}
              />
              <Button variant="secondary" size="sm" onclick={handleBrowseLocalNds}>
                Browse .nds…
              </Button>
            </div>
          </div>

          <label class="field">
            <span class="field-label">Display Name</span>
            <input class="input" type="text" placeholder="Aura Lite" bind:value={localName} />
          </label>

          <label class="field">
            <span class="field-label">Version Label</span>
            <input class="input" type="text" placeholder="v0.4-test" bind:value={localVersion} />
          </label>

          <label class="field">
            <span class="field-label">Family</span>
            <select class="input" bind:value={localFamily}>
              {#each FAMILIES as fam}
                <option value={fam.value}>{fam.label}</option>
              {/each}
            </select>
          </label>

          <label class="field">
            <span class="field-label">Loader Dir</span>
            <input class="input mono" type="text" bind:value={localLoaderDir} />
          </label>

          <label class="field">
            <span class="field-label">Boot Hotkey</span>
            <select class="input" bind:value={localHotkey}>
              {#each HOTKEYS as hk}
                <option value={hk.value}>{hk.label}</option>
              {/each}
            </select>
          </label>
        </div>

        <div class="import-actions">
          <label class="inline-check">
            <input type="checkbox" bind:checked={localSetDefault} />
            <span>Set as Default boot shell</span>
          </label>
          <Button
            variant="primary"
            size="sm"
            disabled={!localNdsPath.trim() || !!busyLabel}
            onclick={handleImportLocalShell}
          >
            Add Version to SD Card
          </Button>
        </div>
      </div>
    </section>
  {/if}
  {/if}
</div>

<Modal
  open={!!pendingCatalog}
  title={`Add ${pendingCatalog?.name ?? 'Shell'}`}
  onclose={() => (pendingCatalog = null)}
>
  {#if pendingCatalog}
    <p class="muted" style="margin-top: 0;">{pendingCatalog.description}</p>
    <div class="modal-fields">
      <label class="field">
        <span class="field-label">Version Label (optional — allows multiple versions side-by-side)</span>
        <input
          class="input"
          type="text"
          placeholder="Leave blank to use release tag"
          bind:value={addVersionTag}
        />
      </label>
      <label class="field">
        <span class="field-label">Direct Boot Hotkey</span>
        <select class="input" bind:value={addHotkey}>
          {#each HOTKEYS as hk}
            <option value={hk.value}>{hk.label}</option>
          {/each}
        </select>
      </label>
      <label class="inline-check">
        <input type="checkbox" bind:checked={addSetDefault} />
        <span>Set as Default boot shell</span>
      </label>
    </div>
    <div class="modal-actions">
      <Button variant="ghost" size="sm" onclick={() => (pendingCatalog = null)}>Cancel</Button>
      <Button variant="primary" size="sm" onclick={handleConfirmAddCatalog}>Install Shell</Button>
    </div>
  {/if}
</Modal>

<Modal
  open={!!editingShell}
  title={`Edit ${editingShell?.name ?? 'Shell'}`}
  onclose={() => (editingShell = null)}
>
  {#if editingShell}
    <div class="modal-fields">
      <label class="field">
        <span class="field-label">Display Name</span>
        <input class="input" type="text" bind:value={editingShell.name} />
      </label>
      <label class="field">
        <span class="field-label">Version Tag</span>
        <input class="input" type="text" bind:value={editingShell.version} />
      </label>
      <label class="field">
        <span class="field-label">Binary SD Path</span>
        <input class="input mono" type="text" bind:value={editingShell.nds_path} />
      </label>
      <label class="field">
        <span class="field-label">Pico-Loader Dir</span>
        <input class="input mono" type="text" bind:value={editingShell.loader_dir} />
      </label>
      <label class="field">
        <span class="field-label">Notes</span>
        <input class="input" type="text" bind:value={editingShell.notes} />
      </label>
      <label class="inline-check">
        <input type="checkbox" bind:checked={editingShell.enabled} />
        <span>Enabled in switcher menu</span>
      </label>
    </div>
    <div class="modal-actions">
      <Button variant="ghost" size="sm" onclick={() => (editingShell = null)}>Cancel</Button>
      <Button variant="primary" size="sm" onclick={handleSaveEditModal}>Save Changes</Button>
    </div>
  {/if}
</Modal>

<style>
  .switcher-wrap {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .hero-top,
  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 14px;
    flex-wrap: wrap;
  }

  .status-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }

  .boot-prefs-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 12px;
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .shortcuts-strip {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
    gap: 8px;
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 9px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field-wide {
    grid-column: 1 / -1;
  }

  .field-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .input {
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text);
    font: inherit;
    font-size: 13px;
  }

  .input-sm {
    padding: 4px 8px;
    font-size: 12px;
  }

  .inline-check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text);
    cursor: pointer;
  }

  .shell-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }

  .shell-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
  }

  .shell-row.is-default {
    border-color: var(--accent-soft-border);
    background: var(--accent-soft-bg);
  }

  .shell-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 240px;
    flex: 1;
  }

  .shell-title-line {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .shell-name {
    font-size: 14px;
  }

  .shell-meta {
    font-size: 11.5px;
    color: var(--text-muted);
    word-break: break-all;
  }

  .shell-controls {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .star-btn {
    border: 1px solid var(--border);
    background: var(--bg-surface);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 2px 9px;
    font: inherit;
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .star-btn.active {
    border-color: var(--accent-solid);
    background: var(--accent-solid);
    color: var(--accent-on-solid);
  }

  .catalog-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 10px;
  }

  .catalog-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-subtle);
  }

  .catalog-card.locked {
    opacity: 0.72;
  }

  .catalog-card.aura-signature {
    border: 1.5px solid rgba(255, 118, 178, 0.55);
    background: linear-gradient(
      145deg,
      rgba(255, 118, 178, 0.12) 0%,
      rgba(146, 114, 255, 0.08) 65%,
      var(--bg-subtle) 100%
    );
    box-shadow: 0 4px 16px rgba(244, 91, 154, 0.12);
  }

  .aura-chip {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 999px;
    color: #fff;
    background: linear-gradient(135deg, #f45b9a 0%, #8b5cf6 100%);
  }

  .catalog-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .catalog-tagline {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text);
  }

  .catalog-desc {
    font-size: 12px;
    margin: 0;
    flex: 1;
  }

  .catalog-warn {
    font-size: 11.5px;
    color: var(--danger-text);
    margin: 0;
  }

  .catalog-foot {
    margin-top: 4px;
  }

  .divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 18px 0;
  }

  .import-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 10px;
  }

  .file-pick-row {
    display: flex;
    gap: 8px;
  }

  .file-pick-row .input {
    flex: 1;
  }

  .import-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    margin-top: 12px;
  }

  .modal-fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
</style>
