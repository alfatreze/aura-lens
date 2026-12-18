<script lang="ts">
  import {auraVersion, fileLabels, updateSummary, type LauncherFile} from '../auraUpdate';
  let {files}:{files:LauncherFile[]}=$props();
  const update=$derived(updateSummary(files));
</script>
<div class="changes">
  <strong>Aura {auraVersion} · {update.label}</strong>
  <p>{update.detail}</p>
  {#if update.native}
    <p>Last reported HOME Menu build · DEV {update.native.build}{#if update.native.target!==update.native.build} → DEV {update.native.target}{/if}</p>
  {/if}
  {#if !update.current && !update.blocked && !update.recovery && !update.restart && !update.pending && update.canCopy}
    <ul>
      <li>On DEV 2 or later, open Aura from the HOME Menu and approve the update. Keep the default Luma Homebrew Launcher installed.</li>
      <li>For a first install or a build before DEV 2, use FBI → SD → cias → Aura.cia.</li>
    </ul>
  {/if}
  {#each files as file}
    <div><span>{file.label}</span><b>{fileLabels[file.status]}</b></div>
  {/each}
  {#if update.uncertain}<p>Lens cannot confirm the version of every file. Back up any custom build before replacing it.</p>{/if}
  <p>The Homebrew Launcher copy runs from SD. The DS bridge has its own installation step if it changes.</p>
</div>
<style>
  .changes{display:grid;gap:10px;font-size:14px;line-height:1.45}
  ul,p{margin:0}ul{padding-left:20px}li+li{margin-top:5px}
  .changes div{display:flex;flex-wrap:wrap;justify-content:space-between;gap:6px;border-top:1px solid var(--rule);padding-top:8px}
  .changes b{color:var(--accent)}p{color:var(--note)}
</style>
