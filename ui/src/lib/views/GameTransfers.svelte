<script lang="ts">
  import {pendingReceipt, acknowledgeReceipt, awaitReceipt} from '../receipt';
  import DsSupport from './DsSupport.svelte';
  import {onMount,tick} from 'svelte';
  import {listen} from '@tauri-apps/api/event';
  import {discover3dsReceivers,isTauriRuntime} from '../api';
  import {codeDigits,receiverAddress,transferIssue} from '../transfer';
  import {formatBytes,type VolumeInfo,type PushReport,type Discovered3ds} from '../types';
  import {eligibleCards,makeQueue,summary,moveRow,chooseSources,reviewGames,transferGame,type GamePlan,type QueueItem} from '../batch';
  import Icon from '../ui/Icon.svelte';
  import Spinner from '../ui/Spinner.svelte';

  let {volumes,visible=$bindable(false),waiting=$bindable(0),history=$bindable([]),refresh,onChanged}:{
    volumes:VolumeInfo[];visible?:boolean;waiting?:number;history?:PushReport[];refresh:()=>Promise<void>;onChanged:(path:string)=>void
  }=$props();
  const storage='aura-lens:pending-games-v1';
  const cards=$derived(eligibleCards(volumes));
  let paths=$state<string[]>([]),target=$state('air'),address=$state(''),code=$state('');
  let message=$state(''),checking=$state(false),finding=$state(false),checked=$state('');
  let receivers=$state<Discovered3ds[]>([]);
  let plan=$state<GamePlan|null>(null),rows=$state<QueueItem[]>([]);
  let active=$state<number|null>(null),bytes=$state(0),started=$state(false),pause=$state(false);
  let localInterruption=$state(false);
  let space=$state<HTMLElement>(),heading=$state<HTMLElement>();
  let changed=$state('');
  let previousFocus:HTMLElement|null=null;
  const air=$derived(target==='air');
  const interrupted=$derived(localInterruption || (air && !!$pendingReceipt));
  const card=$derived(cards.find(v=>v.path===target));
  const destination=$derived(air?'Air Sync · '+(plan?.receiver||'3DS'):(card?.name??target));
  const stats=$derived(summary(rows,plan?.available??null));
  let dsBusy=$state(false);
  const busy=$derived(active!==null||checking||finding||dsBusy);
  const finished=$derived(started&&stats.verified>0&&!stats.pending.length);
  const endpoint=$derived(receiverAddress(address));
  const paired=$derived(!air||!!codeDigits(code));
  const current=$derived(rows.find(r=>r.index===active));
  const completed=$derived(stats.bytes-stats.remaining+bytes);
  const totalPercent=$derived(stats.bytes?Math.min(100,Math.floor(completed*100/stats.bytes)):0);
  const short=(path:string)=>path.split(/[\\/]/).pop()||path;

  onMount(()=>{
    if(!isTauriRuntime())return;
    try{
      const data=JSON.parse(localStorage.getItem(storage)||'null');
      if(data&&Array.isArray(data.paths)&&data.paths.every((p:unknown)=>typeof p==='string')&&typeof data.target==='string'){
        paths=data.paths;target=data.target;localInterruption=data.interrupted===true;waiting=paths.length;
      }
    }catch{/* A broken draft never starts a transfer. */}
    const handlers=[
      listen<[string,number,number]>('aura-lens://game-review',({payload:[name,n,total]})=>{
        if(checking)checked='Checking '+n+' of '+total+' · '+name;
      }),
      listen<[number,number,number,number]>('aura-lens://game-progress',({payload:[id,index,done]})=>{
        if(plan?.id===id&&index===active)bytes=done;
      })
    ];
    return ()=>{for(const handler of handlers)void handler.then(stop=>stop())};
  });

  // Save only draft references. On restart require a new review, fresh pairing
  // and explicit confirmation. No receiver secrets or executable plans on disk.
  function remember(inFlight=false){
    const files=plan?stats.pending.map(r=>r.source):paths;
    waiting=files.length;
    if(!isTauriRuntime())return;
    try{
      if(files.length||localInterruption)localStorage.setItem(storage,JSON.stringify({paths:files,target,interrupted:(inFlight&&!air)||localInterruption}));
      else localStorage.removeItem(storage);
    }catch{message='The queue will only be available until you quit Lens.'}
  }
  async function top(){
    await tick();space?.scrollTo(0,0);heading?.focus({preventScroll:true});
  }
  export function show(preferred:string|null=null,drop:string[]=[]){
    if(busy)return;
    if(!visible&&!plan&&!paths.length)target=preferred&&(preferred==='air'||cards.some(v=>v.path===preferred))?preferred:cards[0]?.path??'air';
    else if(!visible&&preferred&&target!==preferred)message='Your saved queue is for '+destination+'. Change the destination before transferring if needed.';
    if(!visible)previousFocus=document.activeElement instanceof HTMLElement?document.activeElement:null;
    visible=true;
    if(drop.length){
      if(plan)message='Finish this review or choose Edit before adding more files.';
      else add(drop);
    }
    void top();
  }
  function add(files:string[]){
    if(!files.length)return;
    message='';paths=Array.from(new Set([...paths,...files]));remember();
  }
  async function pick(folder:boolean){
    checking=true;checked='';
    try{add(await chooseSources(folder))}catch(e){message=String(e)}finally{checking=false}
  }
  function edit(){
    if(plan)paths=rows.filter(r=>!r.done&&(!started||r.selected||r.issue)).map(r=>r.source);
    plan=null;rows=[];started=false;pause=false;message='';bytes=0;remember();void top();
  }
  function clear(){
    paths=[];plan=null;rows=[];message='';started=false;pause=false;code='';bytes=0;remember();
  }
  function close(){
    if(busy)return;
    if(!interrupted&&(finished||!waiting))clear();
    code='';visible=false;
    const restore=previousFocus;
    previousFocus=null;
    void tick().then(()=>{if(!visible&&restore?.isConnected)restore.focus()});
    if(changed){onChanged(changed);changed=''}
  }
  async function search(){
    finding=true;receivers=[];message='';
    try{
      receivers=(await discover3dsReceivers()).filter(r=>receiverAddress(r.ip+':'+r.tcp_port));
      if(!receivers.length)message='No consoles found. Open Receive games and artwork in Aura or enter the address below.';
      if(receivers.length===1)setReceiver(receivers[0]);
    }catch(e){message=String(e)}finally{finding=false}
  }
  function setReceiver(r:Discovered3ds){address=r.ip+':'+r.tcp_port;code='';message=''}
  async function review(){
    if(!paths.length||busy||(air?!endpoint:!card))return;
    checking=true;message='';checked='Reading game files…';
    try{
      plan=await reviewGames(paths,air?null:target,air?endpoint:null);
      rows=makeQueue(plan);remember();void top();
    }catch(e){message=String(e)}finally{checking=false;checked=''}
  }
  function toggle(r:QueueItem){
    if(r.done||r.issue||busy)return;
    r.selected=!r.selected;message='';remember();
  }
  async function run(){
    if(!plan||busy||!paired||stats.tooLarge||!stats.pending.length||finished||interrupted)return;
    const batch=plan;
    started=true;pause=false;message='';void top();
    for(const row of stats.pending){
      if(pause)break;
      row.error='';active=row.index;bytes=0;remember(true);
      try{
        const sendRow=()=>transferGame(batch.id,row.index,air?codeDigits(code):'');
        const receipt=air?await awaitReceipt('game',sendRow):await sendRow();
        if(receipt)history=[receipt,...history];
        if(batch.selected_card)changed=batch.selected_card;
        row.done=true;
        if(air&&row.cia&&stats.pending.length){
          message='Finish the installation prompt on your 3DS, then return to Receive before continuing.';
          pause=true;
        }
      }catch(e){
        row.error=String(e);
        const info=transferIssue(row.error,false);
        message=air?info.title+'. '+info.hint:'Transfer paused. Check the file or card, then retry or uncheck this file.';
        if(air&&$pendingReceipt)code='';
        pause=true;
      }finally{
        bytes=0;active=null;remember();
      }
    }
    if(finished){message='';code=''}
  }
  function keydown(event:KeyboardEvent){
    if(visible && !busy && !event.defaultPrevented && event.key==='Escape'){
      event.preventDefault();
      close();
    }
  }
</script>

<svelte:window onkeydown={keydown}/>

{#if visible}
  <section class="batch" aria-label="Game transfers" bind:this={space}>
    <div class="page">
      <header>
        <button class="link" disabled={busy} onclick={close}><Icon name="arrow-left"/> {finished?'Done':waiting?'Save & close':'Back'}</button>
        <span>GAME TRANSFERS</span>
        {#if !started}<button class="link" disabled={busy||!paths.length} onclick={clear}>Clear all</button>{:else if !busy&&!finished}<button class="link" onclick={clear}>Cancel remaining</button>{:else}<span>{stats.verified} / {stats.count}</span>{/if}
      </header>
      <h1 tabindex="-1" bind:this={heading}>{!plan?'Add games':finished?'Transfer complete':active!==null?'Transferring games':started?'Transfer paused':'Review games'}</h1>
      {#if interrupted}
        <div class="warning" role="alert">
          <p>A previous transfer may have finished. Check the destination and remove anything already received before retrying.</p>
          <button disabled={busy} onclick={()=>{if(air&&$pendingReceipt&&!acknowledgeReceipt()){message='Check Mac storage and try again.';return}localInterruption=false;message='';remember()}}>I checked the destination</button>
        </div>
      {/if}
      {#if !plan}
        <div class="columns">
          <div>
            <h2>Files and folders</h2>
            <div class="drop">
              <img src="/devices/send-file.svg" alt=""/>
              <strong>Drop games here</strong>
              <p>DS games (.nds) and 3DS installers (.cia)</p>
              <div class="buttons">
                <button disabled={busy} onclick={()=>pick(false)}>Choose files</button>
                <button disabled={busy} onclick={()=>pick(true)}><Icon name="folder"/> Add folder</button>
              </div>
            </div>
            {#each paths as path (path)}
              <div class="entry"><span title={path}>{short(path)}</span>
                <button class="link" aria-label={'Remove '+short(path)} disabled={busy} onclick={()=>{paths=paths.filter(p=>p!==path);remember()}}><Icon name="x"/></button>
              </div>
            {/each}
          </div>
          <div>
            <div class="between"><h2>Destination</h2><button class="link" aria-label="Refresh cards" title="Refresh cards" disabled={busy} onclick={async()=>{finding=true;try{await refresh()}finally{finding=false}}}><Icon name="refresh"/></button></div>
            <div class="destinations">
              {#each cards as v}
                {@const consoleCard=v.detected_target==='nintendo_3ds'}
                <button class="dest" aria-pressed={target===v.path} disabled={busy} onclick={()=>{target=v.path;message='';remember()}}>
                  <img alt="" src={consoleCard?'/devices/console.svg':'/devices/flashcart.svg'}/>
                  <span><strong>{v.name}</strong><small>{consoleCard?'Console SD':'Flashcart · DS games only'} · {formatBytes(v.available_bytes)} free</small></span>
                  {#if target===v.path}<Icon name="check-circle" size={21}/>{/if}
                </button>
              {/each}
              <button class="dest" aria-pressed={air} disabled={busy} onclick={()=>{target='air';message='';remember()}}>
                <span class="wifi"><Icon name="wifi" size={28}/></span>
                <span><strong>Air Sync</strong><small>Send to a 3DS over Wi-Fi</small></span>
                {#if air}<Icon name="check-circle" size={21}/>{/if}
              </button>
            </div>
            {#if air}
              <p>In Aura, open Installer → Receive → Receive games and artwork. Keep both devices on the same Wi-Fi.</p>
              <div class="buttons">
                <input aria-label="3DS address and port" placeholder="192.168.1.20:5000" value={address} disabled={busy} oninput={e=>{address=e.currentTarget.value;code='';message=''}}/>
                <button onclick={search} disabled={busy}>{finding?'Finding…':'Find 3DS'}</button>
              </div>
              {#if receivers.length>1}
                {#each receivers as r}<button class="link" disabled={busy} onclick={()=>setReceiver(r)}>{r.model} · {r.ip}</button>{/each}
              {/if}
            {:else if !card}
              <p class="warning">Reconnect {short(target)} and refresh, or choose another destination.</p>
            {:else}
              <p>Lens checks for existing files and available space before copying. Your original files stay in place.</p>
            {/if}
          </div>
        </div>
      {:else}
        <div class="between meta">
          <strong><Icon name={air?'wifi':'sd-card'}/> {destination}</strong>
          {#if !started}<button class="link" disabled={busy} onclick={edit}>Edit files or destination</button>{/if}
        </div>
        {#if started}
          <div class="between">
            <strong>{stats.verified} of {stats.count} verified</strong><span>{formatBytes(completed)} of {formatBytes(stats.bytes)}</span>
          </div>
          <progress value={totalPercent} max="100" aria-label="Batch transfer progress"></progress>
          {#if current}<p role="status">{current.name} · {bytes>=current.bytes?'Verifying…':air&&!bytes?'Checking file and waiting for Accept on the 3DS…':formatBytes(bytes)+' of '+formatBytes(current.bytes)}</p>{/if}
        {:else}
          <div class="between">
            <h2>{stats.count} selected · {formatBytes(stats.bytes)}{#if stats.blocked} · {stats.blocked} skipped{/if}</h2>
            {#if rows.length-stats.blocked>1}
              {@const all=stats.count===rows.length-stats.blocked}
              <button class="link" onclick={()=>{for(const r of rows)r.selected=!all&&!r.issue;remember()}}>{all?'Deselect all':'Select all'}</button>
            {/if}
          </div>
          {#if plan.ignored}<p>{plan.ignored} unrelated or hidden entries ignored.</p>{/if}
        {/if}
        {#if stats.packages}
          <p class="note">{#if air}Confirm each CIA installation separately in Aura on your 3DS.{:else}CIA files go to /cias. Insert the card in your 3DS and finish installation in Aura or FBI. Allow extra space for installation.{/if}</p>
        {/if}
        {#if stats.count>stats.packages}
          {#if air}
            <p>DS games go to /roms/nds on the console SD. Air Sync can’t check DS support. For direct play, connect the SD and open Software → DS game support.</p>
          {:else if card?.detected_target==='nintendo_3ds' && !started}
            <DsSupport path={target} bind:busy={dsBusy} transfer onChanged={()=>{changed=target}}/>
          {:else if card?.detected_target!=='nintendo_3ds'}
            <p>Open /roms/nds on your flashcart. Choose your player in Aura Lite before starting the game. Saves stay on the flashcart.</p>
          {:else}
            <p>Open the games in Aura on your 3DS once DS support is installed.</p>
          {/if}
        {/if}
        {#if air&&!finished}
          <div class="pair">
            <label>Pairing code <input disabled={busy} type="password" inputmode="numeric" autocomplete="off" placeholder="000 000" maxlength="7" bind:value={code}/></label>
            <p>Tap Accept for each file. Aura checks space and existing filenames on the console.</p>
          </div>
        {/if}
        {#if stats.tooLarge}<p class="warning">Select fewer games. Leave at least 128 MB free on the card.</p>{/if}
        {#if plan.available!==null&&!started}<p>{formatBytes(plan.available)} free before transfer · {formatBytes(Math.max(0,plan.available-stats.bytes))} after copying</p>{/if}
        <div class="list">
          {#each rows as row,i (row.index)}
            <div class="row" class:current={active===row.index}>
              {#if row.done}<Icon name="check-circle" size={21}/>
              {:else if row.issue}<Icon name="warning"/>
              {:else}<input type="checkbox" aria-label={'Include '+row.name} checked={row.selected} disabled={busy||finished} onchange={()=>toggle(row)}/>{/if}
              <div class="detail">
                <strong title={row.source}>{row.name}</strong>
                <small class:warn={!!row.issue||!!row.error}>{row.issue||row.error||(row.done?(row.cia?'Verified · Finish on 3DS':'Copy verified'):!row.selected?'Skipped':row.cia?'3DS installer · /cias':'DS game · /roms/nds')}</small>
              </div>
              <span>{formatBytes(row.bytes)}</span>
              {#if !busy&&!row.done&&!row.issue&&!finished}
                <button class="link" aria-label={'Move '+row.name+' up'} disabled={!i||rows[i-1].done} onclick={()=>{rows=moveRow(rows,i,-1);remember()}}>↑</button>
                <button class="link" aria-label={'Move '+row.name+' down'} disabled={i===rows.length-1||!!rows[i+1]?.issue||rows[i+1]?.done} onclick={()=>{rows=moveRow(rows,i,1);remember()}}>↓</button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
      <footer>
        <div class="status" role="status">
          {#if checking}<Spinner/> {checked}
          {:else if message}<span class="warn">{message}</span>
          {:else if !plan}{paths.length?paths.length+' selected':'Choose files or a folder to begin.'}
          {:else if finished}Verified {stats.verified} {stats.verified===1?'file':'files'}{stats.packages?' · Check installations on your 3DS.':''}
          {:else if active!==null}{pause?'Finishing this file…':totalPercent+'% transferred'}
          {:else if !stats.count}No games selected.
          {:else}{stats.pending.length} remaining · {formatBytes(stats.remaining)}{/if}
        </div>
        {#if !plan}
          <button class="primary" disabled={busy||!paths.length||(air?!endpoint:!card)} onclick={review}>Review games <Icon name="arrow-right"/></button>
        {:else if finished}
          <button onclick={clear}>Add more</button><button class="primary" onclick={close}>Done</button>
        {:else if active!==null}
          <button disabled={pause} onclick={()=>pause=true}>Pause after file</button>
        {:else}
          {#if started}<button onclick={edit}>Review remaining</button>{/if}
          <button class="primary" disabled={busy||!paired||!stats.pending.length||stats.tooLarge||interrupted} onclick={run}>{started?(stats.pending.some(r=>r.error)?'Retry & continue':'Continue'):air?'Send games':'Copy to card'} <Icon name="arrow-right"/></button>
        {/if}
      </footer>
    </div>
  </section>
{/if}

<style>
  .batch{position:fixed;inset:0;z-index:40;overflow:auto;background:#111d1b;color:#f6faf8;color-scheme:dark;--mint:#b3f5c9;--line:#354944;--quiet:#b1c8bf;--accent:var(--mint)}
  .page{max-width:950px;margin:auto;padding:0 36px;min-height:100%;display:flex;flex-direction:column}
  button,input{font:inherit;border:1px solid #49615a;border-radius:10px;padding:11px 15px;color:inherit;background:#253a35;min-width:0}
  button,.buttons,.between,.entry,.pair,.row,.status,header,footer,.meta strong,label{display:flex;align-items:center;gap:10px}
  button{font-weight:620;cursor:pointer;justify-content:center;min-height:40px;line-height:1.3}
  button:hover:not(:disabled){background:#354f48}
  button:disabled{opacity:.42;cursor:default}
  .link{border:0;background:transparent;color:var(--mint);padding:5px 8px;min-height:32px}
  .primary{background:var(--mint);border-color:transparent;color:#10251c;padding:13px 22px}
  .primary:hover:not(:disabled){background:#d2ffdf}
  header,.between,.entry{justify-content:space-between}
  header,footer{position:sticky;background:#111d1b;z-index:1;flex-wrap:wrap;padding:16px 0}
  header{top:0;border-bottom:1px solid var(--line);display:grid;grid-template-columns:1fr auto 1fr}
  header>:first-child{justify-self:start}header>:last-child{justify-self:end}
  header span{letter-spacing:.08em;font:600 12px ui-monospace,Menlo,monospace;color:var(--quiet)}
  h1,h2,p{margin:0;color:inherit}
  h1{font-size:clamp(30px,3.8vw,42px);letter-spacing:-.045em;margin:28px 0 22px;outline:none}
  h2{font-size:19px;letter-spacing:-.025em;line-height:32px}
  strong{font-size:16px;letter-spacing:-.01em}
  p,small{display:block;color:var(--quiet);line-height:1.5;overflow-wrap:anywhere}
  p{margin:10px 0}small{margin-top:4px;font-size:13px;font-weight:450}
  .columns{display:grid;grid-template-columns:1.07fr 1fr;gap:36px;margin-bottom:26px}
  .drop,.destinations{margin-top:14px}
  .drop{border-radius:18px;border:1.5px dashed #56816e;background:#192d28;display:flex;align-items:center;flex-direction:column;padding:22px 10px 28px;text-align:center}
  .drop img{height:105px;margin-bottom:10px}.drop strong{font-size:22px;letter-spacing:-.035em}
  .drop p{margin:4px 0 19px}
  .entry,.row{border-bottom:1px solid var(--line);padding:12px 0}
  .entry span,.detail strong{display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:0}
  .destinations{display:grid;gap:9px}
  .dest{text-align:left;justify-content:flex-start;background:#192825;padding:14px;gap:14px;border:1px solid var(--line);border-radius:14px}
  .dest span:nth-child(2){flex:1}
  .dest[aria-pressed=true]{color:var(--mint);border-color:var(--mint);background:#1d4434}
  .dest img,.wifi{display:grid;place-items:center;width:50px;height:50px}
  .wifi{border-radius:12px;background:#162822}
  .buttons input{flex:1;background:#0f1917}
  .meta{margin-bottom:16px;color:var(--mint)}
  .note,.warning{padding:12px 16px;border-radius:12px;background:#203632;color:#d4efdf}
  .warning,.warn{color:#ffdc95}.warning{background:#402f1d}
  .pair{margin:10px 0;gap:20px}.pair input{width:102px;letter-spacing:.08em}
  .pair p{flex:1}
  .list{margin:12px 0 30px;border-top:1px solid var(--line)}
  .detail,.status{min-width:0;flex:1}
  .row{padding-inline:8px;gap:14px}
  .row.current{background:#1d4434}
  .row input{width:18px;height:18px;accent-color:var(--mint)}
  .row .link{font-size:18px}
  .row span{color:var(--quiet);font-variant-numeric:tabular-nums}
  progress{width:100%;margin-top:14px;accent-color:var(--mint)}
  footer{bottom:0;margin-top:auto;border-top:1px solid var(--line);padding:20px 0}
  .status{color:var(--quiet);line-height:1.45;overflow-wrap:anywhere}
  @media(max-width:760px){.columns{grid-template-columns:1fr}.page{padding:0 18px}.buttons,.pair{flex-wrap:wrap}}
</style>
