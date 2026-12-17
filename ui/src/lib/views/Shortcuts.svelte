<script lang="ts">
  import {invoke} from '@tauri-apps/api/core';
  import {onMount} from 'svelte';
  import {inspectSwitcher,isTauriRuntime} from '../api';
  import {displayItems} from '../library';
  import {guide,matches,sources,ftpSession,type Guide,type Scan} from '../shortcuts';
  import {isDsFlashcartTarget,type CardInventory,type CardReport,type VolumeInfo} from '../types';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  import Icon from '../ui/Icon.svelte';
  import {illustrations} from '../workbench';
  let {volumes,report,inventory=null,air=false}:{
    volumes:VolumeInfo[];report?:CardReport;inventory?:CardInventory|null;air?:boolean
  }=$props();
  type Source=ReturnType<typeof sources>[number] & {wifi?:string};
  type Result={source:Source;guide?:Guide;error?:string};
  let host=$state(ftpSession.host),remote=$state(''),showWifi=$state(false),query=$state(''),filter=$state('');
  let results=$state<Result[]>([]),expanded=$state(false),collapsed=$state(false);
  let generation=0;
  const local=$derived(sources(volumes,report));
  const tools=$derived(displayItems(inventory).filter(i=>i.group==='homebrew'&&i.icon));
  const loading=$derived(results.some(r=>!r.error&&!r.guide));
  function refresh(){
    const id=++generation;
    const all:Source[]=[...local];
    if(remote)all.unshift({path:'ftpd:'+remote,target:'nintendo_3ds',name:remote,wifi:remote});
    filter='';
    results=all.map(source=>({source}));
    all.forEach(async(source,i)=>{
      try{
        const {target,path,wifi}=source;
        if(wifi&&!isTauriRuntime())throw Error('Use the desktop app to read a 3DS over Wi-Fi.');
        const consoleSD=target==='nintendo_3ds';
        const scan:Scan=isTauriRuntime()?await invoke<Scan>('shortcut_scan',{target,cardPath:path,wifi:wifi||null}):{
          luma:consoleSD,rosalina:null,apps:consoleSD?['Checkpoint','FTPD','Aura']:[],
          payloads:consoleSD?['GodMode9.firm']:[],lite:false,quick:[],enhanced:false,bootstrap:false,nds_combo:null,warnings:[]
        };
        let sw;
        if(id!==generation)return;
        if(isDsFlashcartTarget(target)){
          try{sw=await inspectSwitcher(path,target)}catch{scan.warnings.push('Couldn’t read Lumen. Check Startup.')}
        }
        if(id!==generation)return;
        if(wifi){ftpSession.host=wifi;showWifi=false}
        if(path===report?.card_path){
          for(const k of report.detected_kernels)if(!scan.apps.includes(k)&&!/^luma3ds|^godmode9/i.test(k))scan.apps.push(k);
        }
        results[i]={source,guide:guide(scan,sw)};
      }catch(e){if(id===generation)results[i]={source,error:String(e)}}
    });
  }
  onMount(()=>{showWifi=air;refresh();return ()=>{generation++}});
  const subset=$derived(results.filter(r=>!filter||r.source.path===filter));
  const groups=$derived(subset.map(({source,guide,error})=>{
    const rows=guide?.rows.filter(row=>matches(row,query))??[];
    const unknown=guide?.unknown.filter(s=>s.toLowerCase().includes(query.trim().toLowerCase()))??[];
    const names=[...new Set(rows.map(r=>r.tool))];
    return {source,guide,error,unknown,rows,names};
  }));
  function forget(){
    remote='';host='';ftpSession.host='';showWifi=false;refresh();
  }
</script>

<section class="shortcuts view-enter" aria-label="Device shortcuts">
  <header>
    <div><h2>Button shortcuts</h2><p>Press buttons joined by + together. Expand a tool to see its controls.</p></div>
    <div class="actions">
      <button onclick={()=>showWifi=!showWifi} aria-expanded={showWifi}><Icon name="wifi"/>{remote?'Wi-Fi':'Add 3DS'}</button>
      <button aria-label="Refresh shortcuts" title="Refresh shortcuts" disabled={loading} onclick={refresh}><Icon name="refresh"/></button>
    </div>
  </header>
  {#if showWifi}
    <form onsubmit={e=>{e.preventDefault();if(!loading&&host.trim()){remote=host.trim();refresh()}}}>
      <strong>Read shortcuts over Wi-Fi</strong>
      <p>Open FTPD on your 3DS and enter the address it shows. Use trusted Wi-Fi only. FTP is unencrypted. Connect a flashcart separately with a card reader.</p>
      <div class="actions">
        <input bind:value={host} aria-label="FTPD address and port" placeholder="192.168.1.20:5000" disabled={loading}/>
        <button class="primary" disabled={!host.trim()||loading}>{remote?'Read again':'Read shortcuts'}</button>
        {#if remote}<button type="button" onclick={forget}>Remove</button>{/if}
      </div>
    </form>
  {/if}
  {#if results.length}
    <div class="toolbar">
      <label><Icon name="search"/><input type="search" aria-label="Search shortcuts" placeholder="Search tools, actions or buttons" bind:value={query}/></label>
      {#if results.length>1}
        <select aria-label="Device" bind:value={filter}>
          <option value="">All devices</option>
          {#each results as {source}}<option value={source.path}>{source.name}</option>{/each}
        </select>
      {/if}
      <button onclick={()=>{expanded=!expanded;collapsed=!expanded}} disabled={!!query.trim()}>{expanded?'Collapse all':'Expand all'}</button>
    </div>
  {:else if !showWifi}
    <p>Connect a 3DS SD card or flashcart, or add a 3DS over Wi-Fi.</p>
  {/if}
  {#each groups as group (group.source.path)}
    {@const {source,guide,error,unknown,rows,names}=group}
    {@const ds=isDsFlashcartTarget(source.target)}
    <div class="device">
      <img src={ds?illustrations.flashcart:illustrations.console} alt=""/>
      <div><h3>{ds?'DS flashcart':'Nintendo 3DS'} · {source.name}</h3>
        <p>{source.wifi?'Wi-Fi · FTPD':ds?'Flashcart reader':'Console SD'}{#if guide} · {rows.length} {rows.length===1?'shortcut':'shortcuts'}{/if}</p></div>
      {#if source.wifi}<button onclick={forget}>Remove</button>{/if}
    </div>
    {#if error}
      <p class="notice warn" role="alert">{error}</p>
    {:else if !guide}
      <p role="status">Reading installed tools and button settings…</p>
    {:else}
      {#each guide.warnings as warning}<p class="notice warn">{warning}</p>{/each}
      {#if names.length}
        <div class="list">
          {#each names as name (name)}
            {@const entries=rows.filter(r=>r.tool===name)}
            {@const icon=source.path===report?.card_path && tools.find(i=>i.name.toLowerCase()===name.toLowerCase())?.icon}
            {#key [expanded,!!query.trim()].join()}
              <details open={expanded||!!query.trim()||(!collapsed&&['Luma3DS','Lumen','nds-bootstrap','Aura Lite'].includes(name))}>
                <summary>
                  {#if icon}<img src={icon} alt=""/>{:else if ['Anemone3DS','Checkpoint','Universal-Updater','FTPD','FBI','Homebrew Launcher'].includes(name)}<span class="symbol"><SoftwareArt kind={name}/></span>{:else}<span class="symbol"><Icon name={name==='Luma3DS'?'shield-check':name==='GodMode9'?'cpu':'gamepad'}/></span>{/if}
                  <strong>{name}</strong><small>{entries.length}</small><span class="arrow"><Icon name="chevron-down"/></span>
                </summary>
                {#each entries as row}
                  <div class="entry">
                    <div class="keys">{#each row.keys.split('+') as key,i}{#if i}<span>+</span>{/if}<kbd>{key}</kbd>{/each}</div>
                    <div class="task">{row.action}{#if row.context}<small>{row.context}</small>{/if}</div>
                    {#if row.configured}<span class="tag">On card</span>{/if}
                  </div>
                {/each}
              </details>
            {/key}
          {/each}
        </div>
        <p class="note">“On card” uses settings or startup files found on this device. Other buttons are defaults and may vary by version.</p>
      {:else if !unknown.length}
        <p>{query.trim()?'No matching shortcuts on this device.':'No supported shortcuts found on this device.'}</p>
      {/if}
      {#if unknown.length}<p class="note">{#if unknown.includes('Aura TWL Bridge')}Aura TWL Bridge runs automatically when Aura launches a DS game. It has no separate button controls. {/if}
        {#if unknown.some(name=>name!=='Aura TWL Bridge')}<strong>No verified shortcuts yet</strong> · {unknown.filter(name=>name!=='Aura TWL Bridge').join(', ')}{/if}</p>{/if}
    {/if}
  {/each}
</section>
<style>
  .shortcuts{display:grid;gap:14px;min-width:0;color:var(--ink);font-size:14px}
  header,.toolbar,.device,summary,.entry,.actions,label,button,.keys{display:flex;align-items:center;gap:10px}
  header,.toolbar,.actions{flex-wrap:wrap}
  header{justify-content:space-between;margin-bottom:3px}
  h2,h3,p{margin:0}h2{font-size:22px;letter-spacing:-.03em}h3{font-size:16px;overflow-wrap:anywhere}
  p,small{font-size:13px;color:var(--note);line-height:1.45}p{margin-top:3px}
  button,select,label,form input{border:1px solid var(--rule);background:var(--paper);border-radius:10px;padding:9px 12px;color:inherit;font:inherit;min-height:38px}
  select{max-width:210px}
  button,summary{cursor:pointer;font-weight:600}
  button:hover,summary:hover{background:var(--rail)}button:disabled{opacity:.5;cursor:default}
  .primary,.primary:hover{color:var(--paper);background:var(--ink)}
  label{flex:1;min-width:210px;color:var(--note)}
  label input{border:0;outline:none;background:none;min-width:0;width:100%;font:inherit;color:var(--ink)}
  label:focus-within,button:focus-visible,summary:focus-visible{outline:2px solid var(--accent)}
  form{padding:16px;background:var(--rail);border-radius:14px}form .actions{margin-top:12px}
  .device{margin-top:5px}.device img{width:44px;height:44px}.device button{margin-left:auto}
  .list{border:1px solid var(--rule);border-radius:15px;overflow:clip}
  details+details{border-top:1px solid var(--rule)}
  summary{list-style:none;padding:13px 17px}summary::-webkit-details-marker{display:none}
  summary img,.symbol{width:28px;height:28px;border-radius:7px}.symbol{display:grid;place-items:center;background:var(--rail);color:var(--accent)}
  summary strong{font-size:15px;overflow-wrap:anywhere}summary small{font-weight:500}
  .arrow{display:flex;margin-left:auto}details[open] .arrow{transform:rotate(180deg)}
  .entry{padding:11px 17px;gap:15px;border-top:1px solid color-mix(in srgb,var(--rule) 65%,transparent)}
  .keys{gap:5px;flex-wrap:wrap;flex:0 0 34%;color:var(--note);font-size:11px}
  kbd{font:650 12px ui-monospace,Menlo,monospace;background:var(--rail);color:var(--ink);border:1px solid var(--rule);border-bottom-width:2px;border-radius:7px;padding:4px 7px;min-width:26px;text-align:center}
  .symbol{overflow:hidden}
  .task{flex:1;font-weight:550;overflow-wrap:anywhere}.task small{display:block;font-weight:400;margin-top:2px}
  .tag{font-size:11px;color:var(--accent);font-weight:600}
  .note{font-size:12px;overflow-wrap:anywhere}
  @media(max-width:980px){.entry{gap:8px}.keys{flex-basis:40%}}
</style>
