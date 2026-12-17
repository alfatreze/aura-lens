<script lang="ts">
  import type {DualInventory} from '../profileSync';
  let {inventory}:{inventory:DualInventory}=$props();
  let query=$state('');
  const issues=$derived(inventory.issues.filter(row=>[row.code,...row.aura,...row.lite].join(' ').toLowerCase().includes(query.trim().toLowerCase())));
  const reason={
    only_aura:'Only on Aura. Add the same DS game to the flashcart.',
    only_lite:'Only on Aura Lite. Add the same DS game to the console SD.',
    duplicate:'Multiple copies. Check which copy you play before moving any files.',
    revision:'Game headers differ. Use the same game revision on both cards.'
  };
</script>
<details>
  <summary>{inventory.matched} games on both cards · {inventory.issues.length} skipped</summary>
  <p>Lens compares DS game headers. Only unique matches can share saves. This list includes games without saves.</p>
  {#if inventory.issues.length>6}<input type="search" aria-label="Search skipped games" placeholder="Search skipped games" bind:value={query}/>{/if}
  <div class="rows">
    {#each issues as issue}
      <section>
        <strong>{(issue.aura[0]??issue.lite[0]).split('/').pop()?.replace(/\.nds$/i,'')}</strong>
        <p>{reason[issue.reason]}</p>
        {#each issue.aura as path}<small>Aura · {path}</small>{/each}
        {#each issue.lite as path}<small>Aura Lite · {path}</small>{/each}
      </section>
    {:else}{#if query}<p>No matching files.</p>{/if}{/each}
  </div>
</details>
<style>
  details{background:var(--rail);padding:12px;border-radius:12px}
  summary{cursor:pointer;font-weight:650}
  .rows{max-height:28vh;overflow:auto}
  section{border-top:1px solid var(--rule);padding:10px 0}
  small,p{display:block;color:var(--note);margin:5px 0}
  input{font:inherit;width:100%;border:1px solid var(--rule);border-radius:8px;padding:8px;background:var(--paper);color:inherit;margin:8px 0}
</style>
