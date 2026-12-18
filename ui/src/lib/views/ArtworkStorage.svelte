<script lang="ts">
  import {onMount} from 'svelte';
  import {invoke,isTauriRuntime} from '../api';
  import {formatBytes} from '../types';
  import {refreshCovers} from '../covers';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';

  const sources={
    game_tdb:['GameTDB','DS and 3DS covers'],
    wikipedia:['Wikipedia','Alternate covers and game details'],
    nintendo_life:['Nintendo Life','Screenshots and galleries'],
    eshop:['3DS eShop archive','Descriptions and screenshots'],
    libretro:['Libretro','DS game details'],
    legacy:['Earlier downloads','Previews saved before Lens tracked sources'],
  } as const;
  type Source=keyof typeof sources;
  type Group={source:Source;bytes:number;files:number;misses:number};
  type Summary={bytes:number;files:number;misses:number;limit_mb:number;groups:Group[]};
  type Action={kind:'limit';mb:number}|{kind:'clear';source:Source}|{kind:'clear_all'}|{kind:'retry';source:Source};
  let {busy=$bindable(false)}:{busy?:boolean}=$props();
  let summary=$state.raw<Summary|null>(null);
  let error=$state(''), notice=$state('');
  let limit=$state(256);
  let choice=$state.raw<{action:Action;title:string;description:string;confirm:string;refresh:boolean}|null>(null);
  const bytes=(mb:number)=>mb*1024*1024;
  const native=isTauriRuntime();
  const trim=$derived((summary?.bytes??0)>bytes(limit));

  async function run(action?:Action,refresh=false) {
    if(busy||!native)return;
    busy=true; error='';notice='';
    const previous=summary;
    try {
      summary=action?await invoke<Summary>('art_cache_manage',{action}):await invoke<Summary>('art_cache_status');
      limit=summary.limit_mb;
      if(action){
        const released=Math.max(0,(previous?.bytes??0)-summary.bytes);
        if(action.kind==='limit')notice='Storage limit saved.';
        else if(action.kind==='retry')notice='Missing artwork will be checked again as you browse.';
        else if(refresh)notice='Ready to refresh. Lens will download these items again as you browse.';
        else notice='Downloads cleared.';
        if(released)notice+=' '+formatBytes(released)+' freed.';
        if(refresh||action.kind==='retry'){
          if('source' in action)refreshCovers(action.source);
        }
      }
    } catch (e) {
      error=String(e);
    } finally {busy=false;choice=null}
  }

  function clear(group:Group|null,refresh:boolean) {
    const subject=group?sources[group.source][0]:'all sources';
    const size=formatBytes(group?.bytes??summary?.bytes??0);
    choice={action:group?{kind:'clear',source:group.source}:{kind:'clear_all'},refresh,
      title:refresh?'Refresh '+subject+'?':'Clear '+size+' from this Mac?',
      description:refresh?'Lens will discard the downloaded copies and fetch new ones as you browse. You’ll need an internet connection to see them again.':
        'Only temporary downloads from '+subject+' will be removed. Lens can fetch these again when you’re online.',
      confirm:refresh?'Refresh':'Clear downloads'};
  }

  function saveLimit(){
    const action={kind:'limit' as const,mb:limit};
    if(trim)choice={action,refresh:false,title:'Reduce storage to '+formatBytes(bytes(limit))+'?',
      description:'Lens will clear the oldest downloads until they fit. Your original files and card artwork stay in place.',confirm:'Reduce storage'};
    else void run(action);
  }
  onMount(()=>{void run()});
</script>

<section class="storage" aria-busy={busy} aria-label="Artwork storage on this Mac">
  <p>These are temporary copies of covers, screenshots and game details. Your custom artwork, profiles and SD card are always kept.</p>
  {#if !native}
    <p class="notice info">Open Aura Lens on your Mac to see storage usage and manage downloads.</p>
  {:else if choice}
    {@const pending=choice}
    <div class="confirm">
      <strong>{pending.title}</strong>
      <p>{pending.description}</p>
      <div class="actions">
        <Button disabled={busy} onclick={()=>choice=null}>Cancel</Button>
        <Button variant="primary" loading={busy} onclick={()=>run(pending.action,pending.refresh)}>{pending.confirm}</Button>
      </div>
    </div>
  {:else}
    {#if error}
      <div class="notice danger" role="alert">{error}</div>
      <div><Button disabled={busy} onclick={()=>run()}>Check again</Button></div>
    {:else if summary}
      <div class="meter">
        <div class="row"><strong>{formatBytes(summary.bytes)} used</strong>
          <span>of {formatBytes(bytes(summary.limit_mb))}</span>
          <Button size="xs" variant="ghost" ariaLabel="Recheck storage" disabled={busy} onclick={()=>run()}><Icon name="refresh" size={16}/></Button>
        </div>
        <progress aria-label="Storage used" value={Math.min(summary.bytes,bytes(summary.limit_mb))} max={bytes(summary.limit_mb)}></progress>
        <div class="row">
          <label>Keep up to
            <select bind:value={limit} disabled={busy}>
              {#each [64,128,256,512,1024] as mb}
                <option value={mb}>{formatBytes(bytes(mb))}</option>
              {/each}
            </select>
          </label>
          <Button size="sm" disabled={busy||(!trim&&limit===summary.limit_mb)} onclick={saveLimit}>Apply limit</Button>
        </div>
        <small>When the limit is reached, Lens removes the oldest downloads first.</small>
      </div>
      {#if notice}<div class="notice success" role="status">{notice}</div>{/if}
      {#if summary.misses}
        <small>Retry missing items as you browse to skip the usual 24-hour wait.</small>
      {/if}
      {#if !summary.files}
        <p>No artwork downloads on this Mac yet.</p>
      {:else}
        <div>
          {#each summary.groups.filter(group=>group.files) as group (group.source)}
            {@const source=sources[group.source]}
            <div class="row entry">
              <div class="source"><strong>{source[0]}</strong><small>{source[1]}</small></div>
              <span>{formatBytes(group.bytes)}</span>
              {#if group.misses}
                <Button size="xs" variant="ghost" disabled={busy} ariaLabel={'Retry missing items from '+source[0]} onclick={()=>run({kind:'retry',source:group.source})}>Retry {group.misses} missing</Button>
              {:else if group.source==='game_tdb'||group.source==='wikipedia'}
                <Button size="xs" variant="ghost" disabled={busy} ariaLabel={'Refresh '+source[0]} onclick={()=>clear(group,true)}>Refresh</Button>
              {/if}
              <Button size="xs" disabled={busy} ariaLabel={'Clear '+source[0]} onclick={()=>clear(group,false)}>Clear</Button>
            </div>
          {/each}
        </div>
        <div class="actions"><Button disabled={busy} onclick={()=>clear(null,false)}>Clear all downloads</Button></div>
      {/if}
    {:else if busy}
      <p role="status">Checking artwork storage…</p>
    {/if}
  {/if}
</section>
<style>
  .storage,.confirm,.meter{display:grid;gap:14px;min-width:0;font:inherit;font-size:14px;line-height:1.45;color:var(--ink)}
  .meter,.confirm{background:var(--rail);border-radius:14px;padding:16px;gap:10px}
  .row,.actions,label{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
  .actions{justify-content:flex-end}
  .row>strong,label{margin-right:auto}
  .entry{border-top:1px solid var(--rule);padding:11px 0}
  .source{flex:1;min-width:135px}
  .source small{display:block}
  p,small{margin:0;color:var(--note);overflow-wrap:anywhere}
  small{font-size:12px}
  progress{width:100%;height:8px;accent-color:var(--accent)}
  select{font:inherit;background:var(--paper);color:inherit;border:1px solid var(--rule);border-radius:8px;padding:6px}
</style>
