<script lang="ts">
  import {invoke} from '../api';
  import {isTauriRuntime} from '../api';
  import Button from '../ui/Button.svelte';
  import Modal from '../ui/Modal.svelte';
  type Route='ask'|'aura'|'card';
  type Status={route:Route;boot:boolean;runtime:boolean;bridge:boolean;aura:boolean;available:boolean;cfw:boolean;token:string};
  let {path,busy=$bindable(false),disabled=false,transfer=false,onChanged}:{
    path:string; busy?:boolean; disabled?:boolean; transfer?:boolean; onChanged:()=>void
  }=$props();
  const routes=[
    ['ask','Ask when a DS card is inserted','Choose Aura or Slot-1 each time.'],
    ['aura','Always use Aura','Start the selected game from the console SD.'],
    ['card','Prefer the flashcart','Confirm Slot-1, then choose your player and game on the flashcart.']
  ] as const;
  let open=$state(false),status=$state<Status|null>(null),route=$state<Route>('ask');
  let error=$state(''),message=$state(''),retry=$state(0);
  const staged=$derived(status?.aura&&status?.bridge&&status?.runtime&&status?.boot);
  $effect(()=>{
    const card=path;
    retry;
    let live=true;
    status=null;error='';message='';
    if(isTauriRuntime())void invoke<Status>('ds_status',{path:card}).then(s=>{
      if(live){status=s;route=s.route}
    }).catch(e=>{if(live)error=String(e)});
    return ()=>{live=false};
  });
  async function apply(install:boolean){
    if(!status||disabled||busy)return;
    busy=true;error='';message='';
    try{
      status=await invoke<Status>('ds_setup',{path,route,token:status.token,install});
      message=install?'SD files verified. Finish setup on your 3DS.':'Preference saved. Your installed software is unchanged.';
      onChanged();
    }catch(e){error=String(e)}finally{busy=false}
  }
</script>

<div class="ds" class:transfer>
  <img src="/devices/console.svg" alt="" width="44" height="44"/>
  <div>
    <strong>{transfer?'DS games · /roms/nds':'DS game support'}</strong>
    <small>{error&&!status?'Couldn’t check DS support.':!status?'Check how to play from the console SD.':!status.cfw?'Check system setup before playing DS games.':staged?'SD files detected · Aura checks the bridge on your 3DS.':transfer?'You can copy now. Set up Aura to play from this SD.':'Launch from Aura or open the inserted DS card.'}</small>
  </div>
  <Button disabled={busy||disabled} onclick={()=>{open=true;message='';if(status){route=status.route;error=''}}}>{staged?'Launch options':'Set up DS games'}</Button>
</div>

<Modal {open} title="DS games" locked={busy} onclose={()=>open=false}>
  {#if status}
    <div class="setup">
      <strong>Play from the console SD</strong>
      <p>Choose a game in Aura. The bridge includes its own loader and starts nds-bootstrap directly. You don’t need a flashcart or TWiLight Menu++ to play from this SD.</p>
      {#if !status.cfw}
        <p>Check System setup first. Lens couldn’t find boot.firm on this SD.</p>
      {:else}
        <fieldset disabled={busy}>
          <legend>When a DS card is inserted</legend>
          {#each routes as choice}
            <label><input type="radio" name="ds-route" value={choice[0]} bind:group={route}/>
              <span><strong>{choice[1]}</strong><small>{choice[2]}</small></span>
            </label>
          {/each}
        </fieldset>
        <p>Without a DS card, Aura uses the console SD. Slot-1 can also hold a retail cartridge. Aura can’t check the game or player inside a flashcart.</p>
        <p><strong>Saves stay where you play.</strong> Aura uses your active profile and save slot. In Aura Lite, select the matching player. Use Profiles → Sync profiles to copy selected main saves.</p>
        {#if !status.available}
          <p role="alert">Lens couldn’t verify the included DS software. Reinstall Lens to prepare this SD. You can still change your launch preference.</p>
        {:else if !staged}
          <strong>Prepare the SD for direct play</strong>
          <p>Updates Aura.3dsx, stages the signed update, Aura.cia and the bridge. {status.boot?'Keeps your existing nds-bootstrap.':'Downloads nds-bootstrap.'} {status.runtime?'Keeps your save-size table.':'Downloads the TWiLight Menu++ save-size table (GPL-3.0).'} Games and saves stay untouched. If you already use a compatible Aura, save a Slot-1 preference without updating any software.</p>
        {:else}
          <strong>One-time setup on the 3DS</strong>
          <ol>
            <li>Start GodMode9 and select <code>0:/_aura/AURA_TWL_BRIDGE.nds</code>. Under NDS image options, build a CIA.</li>
            <li>In FBI, install the bridge from <code>/gm9/out</code>. Check the title ID is <code>000480044841554C</code>.</li>
            <li>Open Aura and review the update. For the first install or builds before DEV 2, install <code>/cias/Aura.cia</code> with FBI. Then select a DS game.</li>
          </ol>
          <p>Upgrading from an older bridge? Rebuild and reinstall the CIA using the steps above. Lens can check the SD files only.</p>
        {/if}
        {#if message}<p role="status">{message}</p>{/if}
        <footer>
          {#if route!==status.route}
            <Button disabled={busy||disabled} onclick={()=>apply(false)}>Save preference</Button>
          {/if}
          {#if !staged && status.available}
            <Button variant="primary" loading={busy} {disabled} onclick={()=>apply(true)}>{busy?'Preparing SD…':'Prepare SD & save choice'}</Button>
          {:else}
            {#if route===status.route}<Button variant="primary" disabled={busy} onclick={()=>open=false}>Done</Button>{/if}
          {/if}
        </footer>
      {/if}
    </div>
  {:else if !error}<p>Checking DS files…</p>{/if}
  {#if error}<p role="alert">{error}</p><Button disabled={busy} onclick={()=>retry++}>Check again</Button>{/if}
</Modal>
<style>
  .ds{display:flex;align-items:center;gap:14px;padding:14px 16px;border:1px solid var(--border-subtle);border-radius:14px}
  .ds>div{flex:1}
  .transfer{border-color:currentColor;padding:12px}
  small{display:block;color:var(--text-secondary);margin-top:4px;line-height:1.35}
  .transfer small{color:inherit;opacity:.8}
  .setup{display:grid;gap:13px;font-size:14px;line-height:1.45}
  p,ol{margin:0}
  ol{padding-left:20px}
  li+li{margin-top:6px}
  fieldset{margin:0;padding:6px 12px;border:1px solid var(--border-subtle);border-radius:12px}
  legend{font-weight:650;padding:0 6px}
  label{display:flex;align-items:flex-start;gap:10px;padding:8px 0;cursor:pointer}
  input{margin-top:4px}
  footer{display:flex;justify-content:flex-end;gap:8px;flex-wrap:wrap}
  [role=alert]{margin:12px 0}
</style>
