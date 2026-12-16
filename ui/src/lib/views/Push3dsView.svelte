<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    compileGameArt,
    discover3dsReceivers,
    onProgress,
    pickFolder,
    pickImageFile,
    pickPushFile,
    pushEffectPackTo3ds,
    pushFileTo3ds,
    syncSdBoxArt,
    validateEffectPack,
  } from '../api';
  import {
    formatBytes,
    type ArtCompileReport,
    type Discovered3ds,
    type EffectPackValidation,
    type ProgressEvent,
    type PushKind,
    type PushReport,
    type SyncBoxArtReport,
  } from '../types';

  interface Props {
    cardPath?: string | null;
  }

  let { cardPath = null }: Props = $props();

  const STORAGE_KEY_HOST = 'aura-lens:3ds-host-port';

  let hostPort = $state('192.168.1.42:5000');
  let pairingCode = $state('');
  let filePath = $state('');
  let pushing = $state(false);
  let scanningLan = $state(false);
  let discovered = $state<Discovered3ds[]>([]);
  let discoveryHint = $state<string | null>(null);
  let pushProgress = $state<ProgressEvent | null>(null);
  let pushError = $state<string | null>(null);
  let history = $state<PushReport[]>([]);
  let fxValidation = $state<EffectPackValidation | null>(null);

  // GameTDB / Local Dual-Target Box Art Compiler (DS 128x96 BMP + 3DS .t3x)
  let artCode = $state('');
  let artFront = $state('');
  let artSpine = $state('');
  let artBack = $state('');
  let compilingArt = $state(false);
  let artError = $state<string | null>(null);
  let artReport = $state<ArtCompileReport | null>(null);

  let syncingLibraryArt = $state(false);
  let syncArtError = $state<string | null>(null);
  let syncArtReport = $state<SyncBoxArtReport | null>(null);

  onMount(() => {
    try {
      const saved = localStorage.getItem(STORAGE_KEY_HOST);
      if (saved && saved.trim()) hostPort = saved.trim();
    } catch {
      // Ignore storage access failures in restricted webviews.
    }

    let unlisten: (() => void) | null = null;
    onProgress((ev) => {
      if (ev.kind === 'push') {
        pushProgress = ev;
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  });

  function normalizedHostPort(raw: string): string {
    const trimmed = raw.trim();
    if (!trimmed) return '';
    return trimmed.includes(':') ? trimmed : `${trimmed}:5000`;
  }

  function cleanPairingCode(raw: string): string {
    return raw.replace(/\D+/g, '').slice(0, 6);
  }

  function inferKind(path: string): PushKind | null {
    const trimmed = path.trim();
    const base = trimmed.split('/').pop()?.toLowerCase() ?? '';
    if (base === 'effect.json') return 'effect_json';
    if (!base.includes('.') && trimmed.length > 0) return 'effect_json';
    const ext = base.split('.').pop() ?? '';
    switch (ext) {
      case 'cia':
        return 'cia';
      case 'nds':
        return 'nds_rom';
      case 'json':
        return 'theme_json';
      case 'bmp':
        return 'cover_bmp';
      case 'png':
        return 'effect_sprite';
      default:
        return null;
    }
  }

  function kindLabel(kind: PushKind | null): string {
    switch (kind) {
      case 'cia':
        return '3DS Package (.cia)';
      case 'nds_rom':
        return 'Nintendo DS ROM (.nds)';
      case 'theme_json':
        return 'Aura Theme (.json)';
      case 'cover_bmp':
        return 'Box Art (.bmp)';
      case 'effect_json':
        return 'Backdrop FX Pack (effect.json)';
      case 'effect_sprite':
        return 'Backdrop Sprite (.png)';
      default:
        return 'Unsupported type';
    }
  }

  function kindTone(kind: PushKind | null): 'accent' | 'info' | 'warn' | 'neutral' {
    switch (kind) {
      case 'cia':
      case 'effect_json':
        return 'accent';
      case 'nds_rom':
      case 'theme_json':
      case 'cover_bmp':
      case 'effect_sprite':
        return 'info';
      default:
        return 'warn';
    }
  }

  let detectedKind = $derived(filePath.trim() ? inferKind(filePath) : null);
  let fileName = $derived(filePath.trim() ? filePath.split('/').pop() ?? filePath : '');
  let targetAddr = $derived(normalizedHostPort(hostPort));
  let cleanCode = $derived(cleanPairingCode(pairingCode));
  let codeValid = $derived(cleanCode.length === 6);
  let canPush = $derived(!pushing && targetAddr.length > 0 && codeValid && detectedKind !== null);
  let progressPct = $derived(
    pushProgress && pushProgress.bytes_total > 0
      ? Math.min(100, Math.round((pushProgress.bytes_done / pushProgress.bytes_total) * 100))
      : 0,
  );

  async function handleDiscover() {
    scanningLan = true;
    discoveryHint = null;
    try {
      const list = await discover3dsReceivers();
      discovered = list;
      if (list.length === 0) {
        discoveryHint = 'No open Receive sheets responded on UDP 5001. Open Installer → Mac Push → Open Receive Sheet on your 3DS.';
      } else if (list.length === 1) {
        hostPort = `${list[0].ip}:${list[0].tcp_port}`;
      }
    } catch (err) {
      discoveryHint = err instanceof Error ? err.message : String(err);
    } finally {
      scanningLan = false;
    }
  }

  async function handleBrowseFile() {
    pushError = null;
    fxValidation = null;
    const picked = await pickPushFile();
    if (picked) {
      filePath = picked;
      if (inferKind(picked) === 'effect_json') {
        try {
          fxValidation = await validateEffectPack(picked);
        } catch (err) {
          pushError = err instanceof Error ? err.message : String(err);
        }
      }
    }
  }

  async function handleBrowseEffectFolder() {
    pushError = null;
    fxValidation = null;
    const folder = await pickFolder('Select Backdrop FX Pack Folder (containing effect.json)');
    if (folder) {
      filePath = folder;
      try {
        fxValidation = await validateEffectPack(folder);
      } catch (err) {
        pushError = err instanceof Error ? err.message : String(err);
      }
    }
  }

  async function handlePush() {
    if (!canPush) return;
    pushing = true;
    pushError = null;
    pushProgress = null;
    const addr = targetAddr;
    try {
      try {
        localStorage.setItem(STORAGE_KEY_HOST, addr);
      } catch {
        // Ignore storage write errors.
      }
      if (detectedKind === 'effect_json') {
        const reports = await pushEffectPackTo3ds(addr, cleanCode, filePath.trim());
        history = [...reports.reverse(), ...history].slice(0, 8);
      } else {
        const report = await pushFileTo3ds(addr, cleanCode, filePath.trim());
        history = [report, ...history].slice(0, 8);
      }
    } catch (err) {
      pushError = err instanceof Error ? err.message : String(err);
    } finally {
      pushing = false;
    }
  }

  async function pickArtInto(slot: 'front' | 'spine' | 'back') {
    const picked = await pickImageFile();
    if (!picked) return;
    if (slot === 'front') artFront = picked;
    else if (slot === 'spine') artSpine = picked;
    else artBack = picked;
  }

  async function handleCompileArt(targetFilter?: string[]) {
    if (!cardPath || !artCode.trim() || !artFront.trim()) return;
    compilingArt = true;
    artError = null;
    if (!targetFilter) {
      artReport = null;
    }
    try {
      artReport = await compileGameArt(cardPath, {
        game_code: artCode.trim(),
        front_source: artFront.trim(),
        spine_source: artSpine.trim() || null,
        back_source: artBack.trim() || null,
        target_filter: targetFilter ?? null,
      });
    } catch (err) {
      artError = err instanceof Error ? err.message : String(err);
    } finally {
      compilingArt = false;
    }
  }

  let failedArtTargets = $derived(
    (artReport?.targets ?? []).filter((t) => t.status === 'failed').map((t) => t.target_id),
  );

  async function handleSyncLibraryArt() {
    if (!cardPath || syncingLibraryArt) return;
    syncingLibraryArt = true;
    syncArtError = null;
    syncArtReport = null;
    try {
      syncArtReport = await syncSdBoxArt(cardPath);
    } catch (err) {
      syncArtError = err instanceof Error ? err.message : String(err);
    } finally {
      syncingLibraryArt = false;
    }
  }
</script>

<div class="push-layout view-enter">
  <section class="card hero-card">
    <div class="hero-copy">
      <div class="eyebrow">Aura Wi-Fi Push v2 · Paired &amp; Authenticated</div>
      <h2>Push Packages &amp; Themes to 3DS</h2>
      <p class="muted">
        Uses UDP LAN discovery, a 6-digit Pairing Code with <span class="mono">HMAC-SHA256</span>, and Tap-to-Accept confirmation on your 3DS.
      </p>
    </div>
    <div class="hero-actions">
      <Button variant="secondary" size="sm" loading={scanningLan} disabled={pushing} onclick={handleDiscover}>
        {#if !scanningLan}
          <Icon name="refresh" size={14} />
        {/if}
        {scanningLan ? 'Scanning LAN…' : 'Scan LAN for 3DS'}
      </Button>
    </div>
  </section>

  {#if discovered.length > 0 || discoveryHint}
    <section class="card discovery-card">
      {#if discovered.length > 0}
        <div class="eyebrow">Active 3DS Receive Sheets</div>
        <div class="discovered-row">
          {#each discovered as d}
            <button
              type="button"
              class={`disc-chip ${targetAddr === `${d.ip}:${d.tcp_port}` ? 'active' : ''}`}
              onclick={() => (hostPort = `${d.ip}:${d.tcp_port}`)}
            >
              <Icon name="sparkles" size={13} />
              <span><strong>{d.model}</strong></span>
              <span class="mono">{d.ip}:{d.tcp_port}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if discoveryHint}
        <p class="muted" style="margin: 0; font-size: 12.5px;">{discoveryHint}</p>
      {/if}
    </section>
  {/if}

  <section class="card form-card">
    <div class="form-grid">
      <div class="field-block">
        <label class="field-label" for="push-host-port">3DS Address (IP:Port)</label>
        <input
          id="push-host-port"
          class="input mono"
          type="text"
          bind:value={hostPort}
          placeholder="192.168.1.42:5000"
          disabled={pushing}
        />
        <span class="field-help">TCP port <span class="mono">5000</span> (UDP discovery on <span class="mono">5001</span>).</span>
      </div>

      <div class="field-block">
        <label class="field-label" for="push-pairing-code">6-Digit Pairing Code</label>
        <input
          id="push-pairing-code"
          class="input mono code-input"
          type="text"
          inputmode="numeric"
          maxlength={7}
          bind:value={pairingCode}
          placeholder="123456"
          disabled={pushing}
        />
        <span class="field-help">Shown inside Aura → Installer → Mac Push when the Receive Sheet is open.</span>
      </div>

      <div class="field-block field-wide">
        <label class="field-label" for="push-file-path">File to Transfer (up to 4 GiB − 1)</label>
        <div class="file-row">
          <input
            id="push-file-path"
            class="input mono"
            type="text"
            bind:value={filePath}
            placeholder="Choose a .cia, .nds, .json, or .bmp file…"
            disabled={pushing}
          />
          <Button variant="secondary" size="sm" disabled={pushing} onclick={handleBrowseFile}>
            <Icon name="folder" size={14} />
            Choose File…
          </Button>
          <Button variant="secondary" size="sm" disabled={pushing} onclick={handleBrowseEffectFolder}>
            <Icon name="sparkles" size={14} />
            FX Pack…
          </Button>
        </div>
        {#if fxValidation}
          <div class="file-meta">
            <Badge tone="accent">{fxValidation.name} ({fxValidation.id})</Badge>
            <span class="mono muted">
              {fxValidation.layer_count}L{fxValidation.sprite_dims ? ` · sprite ${fxValidation.sprite_dims[0]}x${fxValidation.sprite_dims[1]}` : ''}
            </span>
          </div>
        {:else if filePath.trim()}
          <div class="file-meta">
            <Badge tone={kindTone(detectedKind)}>{kindLabel(detectedKind)}</Badge>
            <span class="mono muted">{fileName}</span>
          </div>
        {:else}
          <span class="field-help">Supports <span class="mono">.cia</span>, <span class="mono">.nds</span>, <span class="mono">theme.json</span>, <span class="mono">effect.json</span> FX packs, and <span class="mono">.bmp</span>/<span class="mono">.png</span>.</span>
        {/if}
      </div>
    </div>

    <div class="notice info">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="shield-check" size={16} /></span>
        <span>
          Your 3DS will prompt you to <strong>Accept</strong> (filename, Title ID &amp; size) before payload bytes stream, and lets you choose on-console whether to keep or delete temporary <span class="mono">.cia</span> files.
        </span>
      </div>
    </div>

    {#if pushError}
      <div class="notice danger">
        <div class="notice-row">
          <span class="notice-icon"><Icon name="warning" size={16} /></span>
          <span>{pushError}</span>
        </div>
      </div>
    {/if}

    {#if pushing}
      <div class="progress-panel">
        <div class="progress-head">
          <span class="progress-title">
            <Spinner size={14} />
            {pushProgress && pushProgress.bytes_total > 0
              ? `Streaming ${fileName} to ${targetAddr}…`
              : `Waiting for Tap-to-Accept on ${targetAddr}…`}
          </span>
          <span class="mono">{progressPct}%</span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" style={`width: ${progressPct}%`}></div>
        </div>
        {#if pushProgress && pushProgress.bytes_total > 0}
          <div class="progress-sub mono muted">
            {formatBytes(pushProgress.bytes_done)} / {formatBytes(pushProgress.bytes_total)}
          </div>
        {/if}
      </div>
    {/if}

    <div class="actions-row">
      <Button variant="primary" size="md" loading={pushing} disabled={!canPush} onclick={handlePush}>
        {#if !pushing}
          <Icon name="download" size={15} />
        {/if}
        {pushing ? 'Transferring…' : codeValid ? `Authenticate & Push to ${targetAddr}` : 'Enter 6-Digit Code'}
      </Button>
    </div>
  </section>

  {#if history.length > 0}
    <section class="card">
      <div class="eyebrow">Session Transfers</div>
      <h3>Verified Push v2 History</h3>
      <div class="history-list">
        {#each history as item}
          <div class="history-item">
            <div class="history-main">
              <div class="history-title">
                <Icon name="check-circle" size={15} />
                <strong>{item.filename}</strong>
                <Badge tone={kindTone(item.kind)}>{kindLabel(item.kind)}</Badge>
                {#if item.title_id}
                  <Badge tone="neutral">{item.title_id}</Badge>
                {/if}
              </div>
              <div class="history-sub mono muted">
                {item.host_port} · {formatBytes(item.bytes_sent)} · SHA-256 {item.sha256_hex.slice(0, 12)}…
              </div>
            </div>
            <span class="ack-pill mono">{item.server_ack}</span>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <section class="card form-card">
    <div style="display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; flex-wrap: wrap;">
      <div class="hero-copy" style="max-width: 580px;">
        <div class="eyebrow">Library Artwork · One-Click Sync</div>
        <h3 style="margin: 4px 0 4px;">Sync Library Covers (GameTDB)</h3>
        <p class="muted" style="margin: 0; font-size: 13px;">
          Reads <span class="mono">_aura/library_index.bin</span> and SD <span class="mono">.nds</span> headers, fetches <span class="mono">EN</span>/<span class="mono">US</span>/regional + cross-region covers from <span class="mono">art.gametdb.com</span> (with Libretro box-art fallback), and writes <span class="mono">.t3x</span> &amp; <span class="mono">.bmp</span> covers automatically.
        </p>
      </div>
      <Button
        variant="primary"
        size="sm"
        loading={syncingLibraryArt}
        disabled={syncingLibraryArt || !cardPath}
        onclick={handleSyncLibraryArt}
      >
        {syncingLibraryArt ? 'Syncing Covers…' : cardPath ? 'Sync Library Covers' : 'Select SD Card First'}
      </Button>
    </div>

    {#if syncArtError}
      <div class="notice danger">{syncArtError}</div>
    {/if}
    {#if syncArtReport}
      <div
        class={`notice ${syncArtReport.failed > 0 ? 'warn' : 'success'}`}
        style="display: flex; flex-direction: column; gap: 6px;"
      >
        <div>
          <strong>Scanned {syncArtReport.total_titles} titles</strong> —
          {syncArtReport.synced} synced,
          {syncArtReport.skipped_existing} already present,
          {syncArtReport.not_found} not found,
          {syncArtReport.failed} failed.
        </div>
        {#if syncArtReport.items.length > 0}
          <ul style="margin: 0; padding-left: 18px; font-size: 12px; max-height: 180px; overflow-y: auto;">
            {#each syncArtReport.items.slice(0, 40) as item}
              <li>
                <span class="mono">[{item.platform}] {item.code4}</span>
                {item.title_hint ? ` (${item.title_hint})` : ''}:
                <strong>{item.status}</strong>{item.detail ? ` — ${item.detail}` : ''}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  </section>

  <section class="card form-card">
    <div class="hero-copy" style="max-width: none;">
      <div class="eyebrow">Aura Box Art Compiler · Per-User Only</div>
      <h3 style="margin: 4px 0 4px;">Compile Box Art (DS 8-bit BMP + 3DS <span class="mono">.t3x</span>)</h3>
      <p class="muted" style="margin: 0; font-size: 13px;">
        Compiles local PNG/BMP art or a per-user <span class="mono">https://art.gametdb.com/...</span> URL into Aura Lite <span class="mono">128×96</span> 8-bit BMP and Aura 3DS PICA200 <span class="mono">.t3x</span> textures (front + optional spine &amp; back).
      </p>
    </div>

    <div class="form-grid">
      <div class="field-block">
        <label class="field-label" for="art-code">Game / Product Code</label>
        <input
          id="art-code"
          class="input mono"
          type="text"
          bind:value={artCode}
          placeholder="e.g. AENE or CTR-P-BZLE"
          disabled={compilingArt}
        />
      </div>

      <div class="field-block">
        <label class="field-label" for="art-front">Front Cover (PNG/BMP or https:// URL)</label>
        <div class="file-row">
          <input id="art-front" class="input mono" type="text" bind:value={artFront} placeholder="/path/front.png" disabled={compilingArt} />
          <Button variant="secondary" size="sm" disabled={compilingArt} onclick={() => pickArtInto('front')}>
            Browse
          </Button>
        </div>
      </div>

      <div class="field-block">
        <label class="field-label" for="art-spine">Spine (Optional, 3DS)</label>
        <div class="file-row">
          <input id="art-spine" class="input mono" type="text" bind:value={artSpine} placeholder="Optional spine PNG…" disabled={compilingArt} />
          <Button variant="secondary" size="sm" disabled={compilingArt} onclick={() => pickArtInto('spine')}>
            Browse
          </Button>
        </div>
      </div>

      <div class="field-block">
        <label class="field-label" for="art-back">Back Box Art (Optional, 3DS)</label>
        <div class="file-row">
          <input id="art-back" class="input mono" type="text" bind:value={artBack} placeholder="Optional back PNG…" disabled={compilingArt} />
          <Button variant="secondary" size="sm" disabled={compilingArt} onclick={() => pickArtInto('back')}>
            Browse
          </Button>
        </div>
      </div>
    </div>

    {#if artError}
      <div class="notice danger">{artError}</div>
    {/if}
    {#if artReport}
      {@const isPartialOrFailed =
        artReport.overall_status === 'partial' ||
        artReport.overall_status === 'failed' ||
        failedArtTargets.length > 0}
      <div
        class={`notice ${artReport.overall_status === 'failed' ? 'danger' : isPartialOrFailed ? 'warn' : 'success'}`}
        style="display: flex; flex-direction: column; gap: 8px;"
      >
        <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
          <span
            style={`width: 14px; height: 14px; border-radius: 4px; background: rgb(${artReport.dominant_accent_rgb.join(',')}); display: inline-block;`}
          ></span>
          <span>
            {#if isPartialOrFailed}
              <strong>
                {artReport.overall_status === 'failed' ? 'Box Art Compile Failed' : 'Partial Box Art Compile'}
              </strong>
              — Some targets for <span class="mono">{artReport.game_code}</span> failed while existing SD backups (<span class="mono">.bak</span>) were retained.
            {:else}
              Compiled <span class="mono">{artReport.game_code}</span> → DS: <span class="mono">{artReport.ds_bmp_rel_path}</span> · 3DS: <span class="mono">{artReport.ctr_dir_rel_path}</span> ({artReport.ctr_t3x_compiled ? '.t3x compiled' : 'RGB565 fallback'})
            {/if}
          </span>
        </div>

        {#if (artReport.targets ?? []).length > 0 && isPartialOrFailed}
          <ul style="margin: 0; padding-left: 18px; font-size: 12px;">
            {#each artReport.targets ?? [] as t}
              <li>
                <span class="mono">{t.target_id}</span> (<span class="mono">{t.rel_path}</span>):
                <strong>{t.status}</strong>{t.error ? ` — ${t.error}` : ''}
              </li>
            {/each}
          </ul>
          {#if failedArtTargets.length > 0}
            <div>
              <Button
                variant="secondary"
                size="xs"
                loading={compilingArt}
                disabled={compilingArt || !cardPath}
                onclick={() => handleCompileArt(failedArtTargets)}
              >
                Retry Failed Targets Only ({failedArtTargets.join(', ')})
              </Button>
            </div>
          {/if}
        {/if}
      </div>
    {/if}

    <div class="actions-row">
      <Button
        variant="secondary"
        size="sm"
        loading={compilingArt}
        disabled={compilingArt || !cardPath || !artCode.trim() || !artFront.trim()}
        onclick={() => handleCompileArt()}
      >
        {cardPath ? 'Compile Box Art to SD' : 'Select an SD Card First'}
      </Button>
    </div>
  </section>
</div>

<style>
  .push-layout {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .hero-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
  }

  .hero-copy {
    max-width: 580px;
  }

  .hero-copy h2 {
    margin: 4px 0 6px;
  }

  .discovery-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .discovered-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .disc-chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }

  .disc-chip.active {
    border-color: var(--accent);
    background: var(--accent-soft-bg);
    color: var(--accent-soft-text);
  }

  .form-card {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .form-grid {
    display: grid;
    grid-template-columns: minmax(200px, 1fr) minmax(180px, 220px);
    gap: 16px;
    align-items: start;
  }

  .field-wide {
    grid-column: 1 / -1;
  }

  @media (max-width: 720px) {
    .form-grid {
      grid-template-columns: 1fr;
    }
  }

  .field-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field-label {
    font-size: 12.5px;
    font-weight: 600;
  }

  .field-help {
    font-size: 12px;
    color: var(--text-muted);
  }

  .code-input {
    letter-spacing: 0.18em;
    font-size: 15px;
    font-weight: 650;
  }

  .file-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .file-row .input {
    flex: 1;
    min-width: 0;
  }

  .file-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }

  .progress-panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
  }

  .progress-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 13px;
  }

  .progress-title {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .progress-track {
    height: 7px;
    border-radius: 999px;
    background: var(--border);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 120ms ease-out;
  }

  .progress-sub {
    font-size: 11.5px;
  }

  .actions-row {
    display: flex;
    justify-content: flex-end;
  }

  .history-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }

  .history-item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    flex-wrap: wrap;
  }

  .history-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .history-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13.5px;
    flex-wrap: wrap;
  }

  .history-sub {
    font-size: 12px;
  }

  .ack-pill {
    font-size: 11.5px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border);
  }
</style>
