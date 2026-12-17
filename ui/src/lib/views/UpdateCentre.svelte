<script lang="ts">
  import {getVersion} from '@tauri-apps/api/app';
  import {onMount} from 'svelte';
  import {invoke,isTauriRuntime} from '../api';
  import CommunityView from './CommunityView.svelte';
  import {community,type Listing,type Presence,type CommunityApp} from '../community';
  import type {CardInventory, CardReport, ThreeDsSoftwareStatus} from '../types';
  import type {ProposedPlan} from '../plans';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  type FileRow={label:string;path:string;status:'same'|'different'|'missing'|'unknown'};
  const labels={same:'Matches bundle',different:'Files differ',missing:'Missing',unknown:'Unknown'};
  let {report,inventory,plans,aura,system,status,checking,disabled,busy=$bindable(false),refreshStatus,revision,review,openSystem,onChanged}:{
    report:CardReport; inventory:CardInventory|null; plans:ProposedPlan[]; aura?:ProposedPlan; system?:ProposedPlan;
    status:ThreeDsSoftwareStatus|null; checking:boolean; disabled:boolean;busy:boolean; revision:number;
    refreshStatus:()=>void;review:(id:string)=>void;openSystem:()=>void;onChanged:()=>void;
  }=$props();
  const usb=$derived(report.is_uf2_bootloader);
  const consoleSD=$derived(report.target==='nintendo_3ds');
  const menus=$derived(plans.filter(p=>p.kernelKey&&p.isInstalled));
  let version=$state('');
  let files=$state.raw<FileRow[]>([]);
  let rows=$state.raw<Listing[]>([]);
  let presence=$state.raw<Presence|null>(null);
  let readingCard=$state(false);
  let progress=$state(false),offline=$state(false),unavailable=$state(false),retry=$state(0),limit=$state(12);
  const installed=$derived(usb?[]:community(rows,report,inventory,presence).filter(app=>app.local));
  const locked=$derived(busy||disabled);
  const dev=import.meta.env.MODE==='lens-dev';
  let failed=$state<Record<string,boolean>>({});
  let detail=$state.raw<{app:CommunityApp;presence:Presence|null;onclose:()=>void}|null>(null);
  let changed=false;
  const summary=$derived(files.some(f=>f.status==='different')?'Files differ':
    !files.length?'Comparison unavailable':
    files.every(f=>f.status==='missing')?'Files missing':
    files.some(f=>f.status==='missing')?'Some files missing':
    files.every(f=>f.status==='same')?'Matches bundle':'Comparison incomplete');
  function openApp(slug:string){
    if(locked||progress||detail)return;
    const matches=installed.filter(a=>a.slug===slug);
    if(matches.length!==1)return;
    detail={app:matches[0],presence,onclose:()=>{
      detail=null;
      if(changed){changed=false;retry++;}
    }};
  }
  function reviewLauncher(){
    if(!locked&&!readingCard&&aura)review(aura.id);
  }
  function reviewSystem(){
    if(locked||readingCard||checking)return;
    if(consoleSD&&system)review(system.id);
    else openSystem();
  }
  function showReleases(){
    window.dispatchEvent(new CustomEvent('lens:releases'));
  }
  onMount(()=>{if(isTauriRuntime())void getVersion().then(value=>version=value).catch(()=>{})});
  function observe(node:HTMLElement){
    const observer=new IntersectionObserver(entries=>{
      if(entries.some(entry=>entry.isIntersecting))limit+=12;
    },{rootMargin:'220px'});
    observer.observe(node);
    return {destroy(){observer.disconnect()}};
  }
  $effect(()=>{
    const cardPath=report.card_path,token=report.root_token;
    const force=retry>0;
    revision;
    if(usb||!isTauriRuntime())return;
    let stale=false;
    readingCard=progress=true;unavailable=offline=false;rows=[];files=[];presence=null;limit=12;
    const catalog=invoke<{apps:Listing[];offline:boolean}>('community_apps',{force})
      .then(data=>{if(!stale){rows=data.apps;offline=data.offline}})
      .catch(()=>{if(!stale)unavailable=true});
    async function readCard(){
      if(token){
        try{
          const result=await invoke<{files:FileRow[]}>('launcher_versions',{cardPath,token});
          if(!stale)files=result.files;
        }catch{/* Leave the comparison unavailable. */}
      }
      if(stale)return;
      try{
        const scan=await invoke<Presence>('homebrew_presence',{cardPath,linkKey:null,wifi:null});
        if(!stale)presence=scan;
      }catch{/* Retain the last inventory only. */}
      finally{if(!stale)readingCard=false;}
    }
    void Promise.all([catalog,readCard()]).finally(()=>{if(!stale)progress=false});
    return ()=>{stale=true};
  });
  const firmware=$derived(!report.has_boot_firm||!report.has_godmode9?'Setup incomplete':
    status?.cfw_state==='update_available'?'Update available':
    status?.cfw_state==='installed_offline'?'Offline':
    status?.cfw_state==='up_to_date'&&status.luma_installed_version&&status.luma_latest_version&&
    status.godmode9_installed_version&&status.godmode9_latest_version?'Up to date':'Check versions');
  function line(installed:string|null,present:boolean,latest?:string|null){
    const local=!present?'Missing':installed?'v'+installed.replace(/^v/i,''):'Unknown version';
    return latest?local+' · Release v'+latest.replace(/^v/i,''):local;
  }
</script>
<div class="centre">
  <header>
    <h2>Update Centre</h2>
    {#if !usb}
      <Button variant="ghost" loading={checking||progress} disabled={locked||checking} onclick={()=>{retry++;refreshStatus()}}>
        {checking||progress?'Checking…':'Refresh'}
      </Button>
    {/if}
  </header>
  <section aria-label="Aura software">
    <button class="entry" disabled={locked} onclick={showReleases}>
      <img src={dev?'/app-icon-dev.png':'/app-icon.png'} alt=""/><span><strong>Aura Lens{dev?' DEV':''}</strong><small>On this Mac{version?' · v'+version:''}</small></span><b>Releases</b>
    </button>
    {#if aura}
      <button class="entry" aria-haspopup="dialog" disabled={locked||readingCard} onclick={reviewLauncher}>
        <img src={aura.previewImage} alt=""/>
        <span><strong>{consoleSD?'Aura':'Aura Lite'}</strong>
          <small>{consoleSD?'Compared with the Lens bundle · Check the HOME Menu version on your 3DS.':'Compared with the Lens bundle · Manage the launcher in Startup.'}</small></span>
        <b>{readingCard?'Checking…':summary}</b>
      </button>
      {#if files.length}
        <details>
          <summary>Launcher files · {files.length}</summary>
          {#each files as file}
            <div class="file"><span>{file.label}<small>{file.path}</small></span><b>{labels[file.status]}</b></div>
          {/each}
          {#if files.some(f=>f.status==='different')}
            <small>A different file may be newer or customized. Review before replacing.</small>
          {/if}
        </details>
      {/if}
    {/if}
  </section>
  <section aria-label="System software">
    {#if consoleSD}
      <button class="entry" disabled={locked||checking||readingCard} onclick={reviewSystem}>
        <span class="icon"><SoftwareArt kind="system"/></span>
        <span><strong>Luma3DS &amp; GodMode9</strong>
          <small>Luma3DS · {line(status?.luma_installed_version??report.luma_version,report.has_boot_firm,status?.luma_latest_version)}</small>
          <small>GodMode9 · {line(status?.godmode9_installed_version??report.godmode9_version,report.has_godmode9,status?.godmode9_latest_version)}</small></span>
        <b>{checking?'Checking…':system?firmware:'Review setup'}</b>
      </button>
    {:else if usb}
      <button class="entry" disabled={locked} onclick={reviewSystem}><Icon name="cpu"/>
        <span><strong>DSpico firmware</strong><small>USB bootloader · Installed version unavailable</small></span>
        <b>Review firmware</b></button>
    {:else}
      {#each menus as menu (menu.id)}
        <button class="entry" aria-haspopup="dialog" disabled={locked||readingCard} onclick={()=>review(menu.id)}>
          <img alt="" src={menu.previewImage}/><span><strong>{menu.title}</strong><small>Startup files detected · Installed version unknown</small></span>
          <b>Review menu</b>
        </button>
      {:else}
        <button class="entry" disabled={locked||readingCard} onclick={reviewSystem}>
          <Icon name="sd-card"/><span><strong>Startup menus</strong><small>No installed menu matched a supported package.</small></span>
          <b>View options</b>
        </button>
      {/each}
      {#if report.target==='dspico_sd'}<p>Connect DSpico in USB bootloader mode to review its firmware.</p>{/if}
    {/if}
  </section>
  {#if !usb}
    <section aria-label="Installed homebrew">
      <h3>Homebrew on this card {#if !progress}· {installed.length}{/if}</h3>
      {#if progress}<p role="status">Matching apps to Universal-DB…</p>
      {:else}
        {#if unavailable}<p role="status">Catalog unavailable. Refresh to try again.</p>
        {:else if offline}<p role="status">Offline · Using the last saved catalog.</p>{/if}
        {#if !presence}<p role="status">Showing the last inventory. Refresh before reviewing downloads.</p>{/if}
        {#each installed.slice(0,limit) as app (app.slug)}
          <button class="entry" aria-haspopup="dialog" disabled={locked} onclick={()=>openApp(app.slug)}>
            <span class="icon">
              {#if app.icon&&!failed[app.slug]}<img src={app.icon} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={()=>failed[app.slug]=true}/>
              {:else if app.key>=0}<SoftwareArt kind={app.title}/>
              {:else}<Icon name="package"/>{/if}
            </span>
            <span><strong>{app.title}</strong>
            <small>{app.home?'HOME Menu':app.boot?'Menu file detected':app.copies[0]}{app.version?' · Catalog '+app.version:''}</small></span>
            <b>{app.files.length&&presence&&(!consoleSD||presence.id)?'Review release':'Details'}</b>
          </button>
        {:else}<p>No installed homebrew identified in this scan.</p>{/each}
        {#if installed.length>limit}{#key limit}<div use:observe></div>{/key}{/if}
      {/if}
    </section>
  {/if}
</div>
{#if detail}
  <CommunityView {detail} {report} {inventory} bind:busy onChanged={()=>{changed=true;onChanged()}}/>
{/if}
<style>
  .icon{display:grid;place-items:center;width:36px;height:36px;border-radius:8px;overflow:hidden;background:var(--rail);color:var(--accent)}
  .centre{display:grid;gap:19px;min-width:0}
  header,.file{display:flex;align-items:center;justify-content:space-between;gap:10px}
  h2,h3,p{margin:0}
  h2{font-size:22px;letter-spacing:-.03em}
  h3{font-size:16px}
  p,small,summary{font-size:13px;line-height:1.45;color:var(--note);overflow-wrap:anywhere}
  small{display:block}
  p{margin:6px 0}
  .entry{display:grid;grid-template-columns:36px minmax(0,1fr) auto;gap:12px;width:100%;text-align:left;background:none;color:inherit;font:inherit;align-items:center;border:0;border-bottom:1px solid var(--rule);padding:11px 6px;cursor:pointer}
  .entry:hover:not(:disabled){background:var(--rail);border-radius:8px}
  .entry:disabled{opacity:.55}
  img{width:36px;height:36px;object-fit:contain}
  strong{font-size:15px;overflow-wrap:anywhere}
  b,summary{font-size:13px;color:var(--accent);font-weight:600}
  details{padding:8px 8px 0 48px}
  summary{cursor:pointer}
  .file{padding:8px 0;flex-wrap:wrap}
  @container(max-width:545px){.entry{grid-template-columns:36px minmax(0,1fr)}.entry b{grid-column:2}details{padding-left:6px}}
</style>
