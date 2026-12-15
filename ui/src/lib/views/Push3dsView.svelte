<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import { onProgress, pickPushFile, pushFileTo3ds } from '../api';
  import { formatBytes, type ProgressEvent, type PushKind, type PushReport } from '../types';

  const STORAGE_KEY_HOST = 'aura-lens:3ds-host-port';

  let hostPort = $state('192.168.1.42:5000');
  let filePath = $state('');
  let autoInstallDelete = $state(true);
  let pushing = $state(false);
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
  let canPush = $derived(!pushing && targetAddr.length > 0 && detectedKind !== null);
  let progressPct = $derived(
    pushProgress && pushProgress.bytes_total > 0
      ? Math.min(100, Math.round((pushProgress.bytes_done / pushProgress.bytes_total) * 100))
      : 0,
  );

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
      const report = await pushFileTo3ds(
        addr,
        filePath.trim(),
        detectedKind === 'cia' ? autoInstallDelete : false,
      );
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
      <div class="eyebrow">Aura Wi-Fi Transfer</div>
      <h2>Push Packages &amp; Themes to 3DS</h2>
      <p class="muted">
        Send <span class="mono">.cia</span> installers, <span class="mono">.nds</span> ROMs, themes, or cover art straight to
        Aura on your Nintendo 3DS over local Wi-Fi — no SD card removal required.
      </p>
    </div>
    <div class="hero-hint">
      <div class="hint-chip">
        <Icon name="sparkles" size={14} />
        <span>Open <strong>Installer → Mac Push</strong> on 3DS to see its IP</span>
      </div>
    </div>
  </section>

  <section class="card form-card">
    <div class="form-grid">
      <div class="field-block">
        <label class="field-label" for="push-host-port">3DS Address (IP or IP:Port)</label>
        <input
          id="push-host-port"
          class="input mono"
          type="text"
          bind:value={hostPort}
          placeholder="192.168.1.42:5000"
          disabled={pushing}
        />
        <span class="field-help">Defaults to Aura port <span class="mono">5000</span> if omitted.</span>
      </div>

      <div class="field-block">
        <label class="field-label" for="push-file-path">File to Transfer</label>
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

    {#if detectedKind === 'cia'}
      <label class="toggle-row">
        <input type="checkbox" bind:checked={autoInstallDelete} disabled={pushing} />
        <div>
          <strong>Auto-install on 3DS and remove temporary CIA</strong>
          <div class="muted" style="font-size: 12px;">
            Instructs Aura to queue immediate AM installation after CRC32 verification and clean up the staged <span class="mono">.cia</span>.
          </div>
        </div>
      </label>
    {/if}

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
            Sending {fileName} to <span class="mono">{targetAddr}</span>…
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
        {pushing ? 'Transferring…' : `Push to ${targetAddr || '3DS'}`}
      </Button>
    </div>
  </section>

  {#if history.length > 0}
    <section class="card">
      <div class="eyebrow">Session Transfers</div>
      <h3>Completed Pushes</h3>
      <div class="history-list">
        {#each history as item}
          <div class="history-item">
            <div class="history-main">
              <div class="history-title">
                <Icon name="check-circle" size={15} />
                <strong>{item.filename}</strong>
                <Badge tone={kindTone(item.kind)}>{kindLabel(item.kind)}</Badge>
              </div>
              <div class="history-sub mono muted">
                {item.host_port} · {formatBytes(item.bytes_sent)} · CRC32 0x{item.crc32.toString(16).padStart(8, '0')}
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
    max-width: 600px;
  }

  .hero-copy h2 {
    margin: 4px 0 6px;
  }

  .hint-chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: 999px;
    background: var(--bg-soft, rgba(255, 255, 255, 0.05));
    border: 1px solid var(--border);
    font-size: 12.5px;
  }

  .form-card {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .form-grid {
    display: grid;
    grid-template-columns: minmax(220px, 280px) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  @media (max-width: 760px) {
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
    color: var(--text-muted, var(--muted));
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

  .toggle-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-soft, rgba(255, 255, 255, 0.03));
    cursor: pointer;
  }

  .toggle-row input {
    margin-top: 3px;
  }

  .progress-panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-soft, rgba(255, 255, 255, 0.03));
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
