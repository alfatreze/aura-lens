<script lang="ts">
  import {invoke,revealInFinder} from '../api';
  import {formatBytes} from '../types';
  import Modal from '../ui/Modal.svelte';
  import Button from '../ui/Button.svelte';
  type Artifact={version:string;bytes:number;sha256:string};
  type Offer={manifest:{release:Artifact;rollback:Artifact|null};available:boolean;can_revert:boolean;seal:string;saved:string|null};
  let {close}:{close:()=>void}=$props();
  let channel=$state<'stable'|'experimental'>('stable');
  let error=$state(''),busy=$state(false),rollback=$state(false),offer=$state.raw<Offer|null>(null);
  const target=$derived(rollback?offer?.manifest.rollback:offer?.manifest.release);
  async function check(download=false){
    if(busy||download&&!offer)return;
    const selection=download?[offer!.seal,rollback]:null;
    busy=true;error='';
    if(!download)rollback=false;
    try{offer=await invoke<Offer>('lens_release',{channel,selection})}
    catch(e){error=String(e);offer=null}
    finally{busy=false}
  }
</script>
<Modal open locked={busy} title="Aura Lens updates" onclose={close}>
  <div class="releases">
    <label>Release channel
      <select disabled={busy} bind:value={channel} onchange={()=>{offer=null;error='';rollback=false}}>
        <option value="stable">Stable</option><option value="experimental">Experimental</option>
      </select>
    </label>
    <p>{channel==='experimental'?'Early builds may change how profiles and saves are stored. Test on copies.':'Choose stable for everyday use.'}</p>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if offer&&target}
      <strong>{rollback?'Previous release':'Latest release'} · {target.version} · {formatBytes(target.bytes)}</strong>
      {#if offer.saved}
        <p>Signature and download verified. Keep the current app until the replacement opens successfully. The package has not been installed.</p>
        <Button onclick={()=>revealInFinder(offer!.saved!).catch(e=>error=String(e))}>Show verified package</Button>
      {:else}
        {#if offer.can_revert}
          <label><input disabled={busy} type="checkbox" bind:checked={rollback}/> Download the previous signed version</label>
        {/if}
        {#if rollback}<p>Reverting the app does not undo changes made to your cards or profiles. Make a backup first.</p>{/if}
        {#if rollback||offer.available}
          <Button variant="primary" loading={busy} onclick={()=>check(true)}>Download {target.version}</Button>
        {:else}<p>No newer release on this channel.</p>{/if}
      {/if}
    {/if}
    <Button disabled={busy} onclick={()=>check()}>{busy?'Checking…':'Check releases'}</Button>
  </div>
</Modal>
<style>
  .releases{display:grid;gap:14px;line-height:1.45;font-size:14px}
  label{display:flex;align-items:center;gap:10px;font-weight:600}
  select{font:inherit;padding:8px;background:var(--paper);color:inherit;border:1px solid var(--rule);border-radius:8px}
  p{margin:0;color:var(--note)}
</style>
