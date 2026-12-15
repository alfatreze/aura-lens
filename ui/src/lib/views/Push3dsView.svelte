<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import { discover3dsReceivers, onProgress, pickPushFile, pushFileTo3ds } from '../api';
  import {
    formatBytes,
    type Discovered3ds,
    type ProgressEvent,
    type PushKind,
    type PushReport,
  } from '../types';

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
    const ext = path.split('.').pop()?.toLowerCase() ?? '';
    switch (ext) {
      case 'cia':
        return 'cia';
      case 'nds':
        return 'nds_rom';
      case 'json':
        return 'theme_json';
      case 'bmp':
        return 'cover_bmp';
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
      default:
        return 'Unsupported type';
    }
  }

  function kindTone(kind: PushKind | null): 'accent' | 'info' | 'warn' | 'neutral' {
    switch (kind) {
      case 'cia':
        return 'accent';
      case 'nds_rom':
      case 'theme_json':
      case 'cover_bmp':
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
    const picked = await pickPushFile();
    if (picked) {
      filePath = picked;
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
      const report = await pushFileTo3ds(addr, cleanCode, filePath.trim());
      history = [report, ...history].slice(0, 8);
    } catch (err) {
      pushError = err instanceof Error ? err.message : String(err);
    } finally {
      pushing = false;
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
        </div>
        {#if filePath.trim()}
          <div class="file-meta">
            <Badge tone={kindTone(detectedKind)}>{kindLabel(detectedKind)}</Badge>
            <span class="mono muted">{fileName}</span>
          </div>
        {:else}
          <span class="field-help">Supports <span class="mono">.cia</span>, <span class="mono">.nds</span>, <span class="mono">.json</span>, and <span class="mono">.bmp</span>.</span>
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
