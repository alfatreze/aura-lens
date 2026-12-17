<script lang="ts">
  import {auraVersion, fileLabels, updateSummary, type LauncherFile} from '../auraUpdate';
  let {files}:{files:LauncherFile[]}=$props();
  const update=$derived(updateSummary(files));
</script>
<div class="changes">
  <strong>Aura {auraVersion} · {update.label}</strong>
  <ul>
    <li>Transfer games and homebrew over encrypted Air Sync with a new pairing key.</li>
    <li>Share profile pictures and preferences with Aura Lite through Lens.</li>
    <li>Launch DS games from Aura and choose between the console SD and an inserted card.</li>
  </ul>
  {#each files as file}
    <div><span>{file.label}</span><b>{fileLabels[file.status]}</b></div>
  {/each}
  {#if update.blocked}<p>The installer on the card is newer. Keep it and check for a newer Lens build.</p>
  {:else if update.uncertain}<p>Lens cannot confirm the version of every file. Back up any custom build before replacing it.</p>{/if}
  <p>Copying updates the SD files. To update the HOME Menu app, install Aura.cia on your 3DS. The installed DS bridge also needs a separate update on the console.</p>
</div>
<style>
  .changes{display:grid;gap:10px;font-size:14px;line-height:1.45}
  ul,p{margin:0}ul{padding-left:20px}li+li{margin-top:5px}
  .changes div{display:flex;flex-wrap:wrap;justify-content:space-between;gap:6px;border-top:1px solid var(--rule);padding-top:8px}
  .changes b{color:var(--accent)}p{color:var(--note)}
</style>
