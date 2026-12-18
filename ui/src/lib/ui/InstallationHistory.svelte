<script lang="ts">
  import {onMount} from 'svelte';
  import {listen} from '@tauri-apps/api/event';
  import {invoke,isTauriRuntime} from '../api';
  import Modal from './Modal.svelte';
  import Button from './Button.svelte';

  const route={air:'Air Sync',card:'Direct to card',web:'Console download',console:'Console'};
  const phase={delivered:'Delivered',copied:'Copied',running:'Running build confirmed',restart:'Restart required',
    recovery:'Check installation',unconfirmed:'Delivery uncertain',detected:'Matching receipt'};
  type Row={at:number;changed:number;scope:string;kind:string;route:keyof typeof route;phase:keyof typeof phase;
    name:string;version:string;build:number|null;sha256:string;payload?:string};
  let open=$state(false),loading=$state(false),confirming=$state(false),error=$state(''),warning=$state(false);
  let rows=$state.raw<Row[]>([]),filter=$state('');
  const shown=$derived(rows.filter(r=>!filter||r.scope===filter));
  const consoles=$derived([...new Set(rows.map(r=>r.scope).filter(Boolean))]);
  const date=(seconds:number)=>new Date(seconds*1000).toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'});
  let generation=0;
  async function load(){
    const seq=++generation;
    loading=true;error='';
    try{
      const data=isTauriRuntime()?await invoke<Row[]>('installation_history'):[];
      if(seq===generation){
        rows=data;
        if(!data.some(r=>r.scope===filter))filter='';
      }
    }catch{if(seq===generation)error='Could not read history. Check storage on your Mac.'}
    finally{if(seq===generation)loading=false}
  }
  async function clear(){
    confirming=false;
    try{await invoke('clear_installation_history');warning=false;await load()}
    catch{error='Could not clear local history.'}
  }
  onMount(()=>{
    if(!isTauriRuntime())return;
    const stop=listen<boolean>('aura-lens://installation-history',({payload})=>{
      if(!payload)warning=true;
      else if(open)void load();
    }).catch(()=>undefined);
    return ()=>{void stop.then(fn=>fn?.())};
  });
  function next(r:Row){
    // Keep older transfers visible without giving instructions for superseded builds.
    if(r.kind==='aura' && r.scope && rows.some(other=>
      other!==r && other.kind==='aura' && other.scope===r.scope && (
        (other.phase==='running' && (other.build??0)>=(r.build??0)) ||
        (rows.indexOf(other)<rows.indexOf(r) && (other.build??0)>=(r.build??0))
      )))return '';
    switch(r.phase){
      case 'restart':return 'Restart the 3DS and open Aura. Pair again or reconnect the SD card to confirm.';
      case 'recovery':return 'Open the updater on your 3DS and check its recovery message before continuing.';
      case 'unconfirmed':return 'Pair again or reconnect the SD card to check the last receipt. Check the destination before resending.';
      case 'detected':return 'The 3DS received these same bytes at least once. Check the destination before resending.';
      case 'delivered':return r.kind==='aura'?'Open Aura on your 3DS and approve the update.':'Check the HOME Menu. If the title is missing, finish installation on your 3DS.';
      case 'copied':return r.kind==='setup'?'Follow the remaining console steps in the setup guide.':'';
      default:return '';
    }
  }
</script>

<Button variant="ghost" onclick={()=>{open=true;void load()}}>Installation history{warning?' ⚠':''}</Button>
<Modal {open} title="Installation history" onclose={()=>{open=false;confirming=false}}>
  <p>Up to 250 recent records on this Mac. Pair again or reconnect the card to check Aura’s running build.</p>
  {#if warning}<p role="alert">Some activity could not be recorded. Check your Mac’s storage.</p>{/if}
  {#if error}<p role="alert">{error}</p><Button onclick={load}>Try again</Button>
  {:else if loading && !rows.length}<p role="status">Reading history…</p>
  {:else if !rows.length}<p class="empty">No installations recorded yet. Copies and updates will appear here.</p>
  {:else}
    {#if consoles.length}
      <label>Device <select bind:value={filter}>
        <option value="">All devices</option>
        {#each consoles as id}<option value={id}>Device {id.slice(0,8)}</option>{/each}
      </select></label>
    {/if}
    {#each shown as r}
      <article>
        <div><strong>{r.name}{r.version?' · '+r.version:''}{r.build?' · Build '+r.build:''}</strong>
          <b class:attention={['unconfirmed','recovery','restart','detected'].includes(r.phase)}>{phase[r.phase]}</b></div>
        <small>{route[r.route]} · {r.scope?'Device '+r.scope.slice(0,8):'Unassigned'} · {date(r.at)}</small>
        {#if next(r)}<p>{next(r)}</p>{/if}
        {#if r.sha256||r.changed!==r.at}
          <details><summary>Verification details</summary>
            {#if r.changed!==r.at}<small>Status updated {date(r.changed)}</small>{/if}
            {#if r.sha256}<small>SHA-256</small><code>{r.sha256}</code>{/if}
            {#if r.payload}<small>Installer SHA-256</small><code>{r.payload}</code>{/if}
          </details>
        {/if}
      </article>
    {/each}
  {/if}
  {#if rows.length||error}
    {#if confirming}
      <p>Clear all installation records on this Mac? Your cards and console will stay unchanged.</p>
      <div><Button onclick={()=>confirming=false}>Cancel</Button><Button variant="danger" onclick={clear}>Clear all records</Button></div>
    {:else}<Button variant="ghost" onclick={()=>confirming=true}>Clear local history…</Button>{/if}
  {/if}
</Modal>
<style>
  article{border-top:1px solid var(--border-subtle);padding:16px 0;overflow-wrap:anywhere}
  div,label{display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:8px}
  label,p{margin:0 0 12px}
  article p{margin:6px 0 0}
  p,summary,label{font-size:14px;line-height:1.45}
  b,summary{color:var(--accent);font-size:13px}
  .attention,[role=alert]{color:var(--warning, currentColor)}
  small,code{display:block;font-size:12px;margin-top:5px}
  summary{cursor:pointer;margin-top:7px}
  .empty{padding:24px 0;text-align:center}
</style>
