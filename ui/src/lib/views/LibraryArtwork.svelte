<script lang="ts">
  import ArtworkStorage from './ArtworkStorage.svelte';
  import Button from '../ui/Button.svelte';
  import { compileGameArt, pickImageFile, syncSdBoxArt } from '../api';
  import type { ArtCompileReport, SyncBoxArtReport } from '../types';

  let { cardPath, onChanged, busy = $bindable(false) }: { cardPath: string; onChanged: () => void; busy?: boolean } = $props();
  let macStorage=$state(false);
  let artCode = $state('');
  let artFront = $state('');
  let artSpine = $state('');
  let artBack = $state('');
  let compilingArt = $state(false);
  let artError = $state<string | null>(null);
  let artReport = $state<ArtCompileReport | null>(null);

  let resultsPage = $state(0);
  let syncingLibraryArt = $state(false);
  let syncArtError = $state<string | null>(null);
  let syncArtReport = $state<SyncBoxArtReport | null>(null);

  async function pickArtInto(slot: 'front' | 'spine' | 'back') {
    const picked = await pickImageFile();
    if (!picked) return;
    if (slot === 'front') artFront = picked;
    else if (slot === 'spine') artSpine = picked;
    else artBack = picked;
  }

  async function handleCompileArt(targetFilter?: string[]) {
    if (busy || !cardPath || !artCode.trim() || !artFront.trim()) return;
    busy = compilingArt = true;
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
      onChanged();
    } catch (err) {
      artError = err instanceof Error ? err.message : String(err);
    } finally {
      busy = compilingArt = false;
    }
  }

  let failedArtTargets = $derived(
    (artReport?.targets ?? []).filter((t) => t.status === 'failed').map((t) => t.target_id),
  );

  async function handleSyncLibraryArt() {
    if (!cardPath || busy) return;
    busy = syncingLibraryArt = true;
    syncArtError = null;
    syncArtReport = null;
    try {
      resultsPage = 0;
      syncArtReport = await syncSdBoxArt(cardPath);
      if (syncArtReport.synced) onChanged();
    } catch (err) {
      syncArtError = err instanceof Error ? err.message : String(err);
    } finally {
      busy = syncingLibraryArt = false;
    }
  }
</script>


  <div class="places" role="group" aria-label="Artwork location">
    <button disabled={busy} aria-pressed={!macStorage} onclick={()=>macStorage=false}>On this card</button>
    <button disabled={busy} aria-pressed={macStorage} onclick={()=>macStorage=true}>On this Mac</button>
  </div>
  {#if macStorage}
    <ArtworkStorage bind:busy/>
  {:else}
  <p class="mono">{cardPath}</p>
  <section>
    <div style="display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; flex-wrap: wrap;">
      <div class="hero-copy" style="max-width: 580px;">

        <h3>Sync library covers</h3>
        <p>Look up missing covers on GameTDB and Libretro using the game codes on this card. Save the results to the card.</p>
      </div>
      <Button
        variant="primary"
        size="sm"
        loading={syncingLibraryArt}
        disabled={busy}
        onclick={handleSyncLibraryArt}
      >
        {syncingLibraryArt ? 'Syncing Covers…' : 'Sync covers'}
      </Button>
    </div>

    {#if syncArtError}
      <div role="alert" class="notice danger">{syncArtError}</div>
    {/if}
    {#if syncArtReport}
      <div
        class={`notice ${syncArtReport.failed > 0 ? 'warn' : syncArtReport.synced > 0 ? 'success' : 'info'}`}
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
            {#each syncArtReport.items.slice(resultsPage * 40, (resultsPage + 1) * 40) as item}
              <li>
                <span class="mono">[{item.platform}] {item.code4}</span>
                {item.title_hint ? ` (${item.title_hint})` : ''} ·
                <strong>{item.status}</strong>{item.detail ? ` — ${item.detail}` : ''}
              </li>
            {/each}
          </ul>
          {#if syncArtReport.items.length > 40}
            <div>
              <Button size="xs" disabled={resultsPage===0} onclick={()=>resultsPage--}>Previous</Button>
              Page {resultsPage+1} of {Math.ceil(syncArtReport.items.length/40)}
              <Button size="xs" disabled={(resultsPage+1)*40 >= syncArtReport.items.length} onclick={()=>resultsPage++}>Next</Button>
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </section>

  <section>
    <div class="hero-copy" style="max-width: none;">

      <h3>Create a custom cover</h3>
      <p>Use a PNG, BMP or GameTDB image URL. Lens saves a DS cover and 3DS textures to the selected card.</p>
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
          disabled={busy}
        />
      </div>

      <div class="field-block">
        <label class="field-label" for="art-front">Front cover (local PNG, JPEG or BMP, or HTTPS from GameTDB or raw.githubusercontent.com)</label>
        <div class="file-row">
          <input id="art-front" class="input mono" type="text" bind:value={artFront} placeholder="/path/front.png" disabled={busy} />
          <Button variant="secondary" size="sm" disabled={busy} onclick={() => pickArtInto('front')}>
            Browse
          </Button>
        </div>
      </div>

      <div class="field-block">
        <label class="field-label" for="art-spine">Spine (Optional, 3DS)</label>
        <div class="file-row">
          <input id="art-spine" class="input mono" type="text" bind:value={artSpine} placeholder="Optional spine PNG…" disabled={busy} />
          <Button variant="secondary" size="sm" disabled={busy} onclick={() => pickArtInto('spine')}>
            Browse
          </Button>
        </div>
      </div>

      <div class="field-block">
        <label class="field-label" for="art-back">Back Box Art (Optional, 3DS)</label>
        <div class="file-row">
          <input id="art-back" class="input mono" type="text" bind:value={artBack} placeholder="Optional back PNG…" disabled={busy} />
          <Button variant="secondary" size="sm" disabled={busy} onclick={() => pickArtInto('back')}>
            Browse
          </Button>
        </div>
      </div>
    </div>

    {#if artError}
      <div role="alert" class="notice danger">{artError}</div>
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
              Compiled <span class="mono">{artReport.game_code}</span> → DS <span class="mono">{artReport.ds_bmp_rel_path}</span> · 3DS <span class="mono">{artReport.ctr_dir_rel_path}</span> ({artReport.ctr_t3x_compiled ? '.t3x compiled' : 'RGB565 fallback'})
            {/if}
          </span>
        </div>

        {#if (artReport.targets ?? []).length > 0 && isPartialOrFailed}
          <ul style="margin: 0; padding-left: 18px; font-size: 12px;">
            {#each artReport.targets ?? [] as t}
              <li>
                <span class="mono">{t.target_id}</span> (<span class="mono">{t.rel_path}</span>) ·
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
                disabled={busy}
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
        disabled={busy || !artCode.trim() || !artFront.trim()}
        onclick={() => handleCompileArt()}
      >
        Save cover to card
      </Button>
    </div>
  </section>


  {/if}
<style>
  .places{display:inline-flex;gap:4px;padding:4px;background:var(--rail);border-radius:11px;margin-bottom:12px}
  .places button{background:transparent;color:var(--note);border:0;border-radius:8px;padding:8px 14px;font:inherit;font-size:14px;font-weight:600;cursor:pointer}
  .places button[aria-pressed=true]{background:var(--paper);color:var(--ink);box-shadow:0 1px 5px #0001}
  .places button:disabled{cursor:default}
  p {color:var(--note);font-size:14px;font-weight:400;overflow-wrap:anywhere}
  section {display:grid;gap:14px;padding:18px 0;border-top:1px solid var(--rule)}
  h3,p {margin:4px 0}
  .form-grid {display:grid;gap:14px}
  .field-block {display:grid;gap:6px;min-width:0}
  label {font-weight:600}
  .file-row,.actions-row {display:flex;gap:10px;align-items:center}
  .file-row input {flex:1;min-width:0}
  .actions-row {justify-content:flex-end}
  .notice {overflow-wrap:anywhere}
</style>
