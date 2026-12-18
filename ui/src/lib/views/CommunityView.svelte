<script lang="ts">
  import AirPairing from '../ui/AirPairing.svelte';
  import {secureAddress,validSecureKey} from '../transfer';
  import {invoke} from '../api';
  import {onMount,untrack} from 'svelte';
  import Gallery from "../ui/Gallery.svelte";
  import {compatible,matchesPlatform,preferredBuild,targetModel,platformName,requirement,type Presence,community, categories, type Listing, type CommunityApp, type Release} from '../community';
  import {formatBytes,type CardInventory,type CardReport} from '../types';
  import {revealInFinder,isTauriRuntime} from '../api';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';

  let {report,inventory,detail,wireless=false,onChanged,busy=$bindable(false)}:{
    detail?:{app:CommunityApp;presence:Presence|null;onclose:()=>void};
    wireless?:boolean;report?:CardReport; inventory:CardInventory|null; onChanged:()=>void; busy?:boolean;
  }=$props();
  let rows=$state.raw<Listing[]>([]);
  let fetching=$state(false);
  let banner=$state('');
  let query=$state('');
  let category=$state('');
  let platform=$state('');
  let installedOnly=$state(false);
  let limit=$state(30);
  function lazy(node:HTMLElement){
    // Recreate the observer with each batch so tall windows can fill more than one batch.
    let active=true;
    const observer=new IntersectionObserver(entries=>{
      if(!active||!entries.some(e=>e.isIntersecting))return;
      active=false;
      observer.disconnect();
      limit+=30;
    },{rootMargin:'0px 0px 480px 0px'});
    observer.observe(node);
    return {destroy(){active=false;observer.disconnect()}};
  }
  let selected=$state<CommunityApp|null>(null);
  let file=$state('');
  let review=$state<Release|null>(null);
  let trusted=$state(false);
  let error=$state('');
  let success=$state('');
  let backup=$state('');
  let failed=$state<Record<string,boolean>>({});
  let presence=$state.raw<Presence|null>(null);
  let address=$state('');
  let linkKey=$state('');
  const canConnect=$derived(!!secureAddress(address)&&validSecureKey(linkKey));
  let connection=$state('');
  let detecting=$state(false);
  let deviceError=$state('');
  let declared=$state('unknown');
  const consoleSD=$derived(wireless||report?.target==='nintendo_3ds');
  const modern=$derived(!!(report?.has_boot_firm||report?.has_luma_config));
  const detected=$derived(modern?'unknown':report?.model??'unknown');
  const observed=$derived(presence?.observed_model??'unknown');
  const model=$derived(!consoleSD?'ds':targetModel(wireless,detected,declared,observed));
  const target=$derived({cardPath:wireless?'secure:'+connection:report?.card_path||'',wifi:wireless?connection:null,linkKey:wireless?linkKey:null});
  const ready=$derived(!wireless||!!connection&&!!presence);
  // Flashcart scans carry no 3DS console ID. The mounted volume identifies the card.
  const unverifiedDetail=$derived(!!detail&&(!presence||(consoleSD&&!presence.id)));
  const rule=$derived(selected&&file?requirement(selected,file):'');
  async function inspect(){
    if(detecting||!isTauriRuntime())return;
    if(wireless){if(!canConnect)return;connection=secureAddress(address)!;presence=null}
    detecting=true;deviceError='';
    try{
      presence=await invoke<Presence>('homebrew_presence',target);
      if(selected)selected=apps.find(a=>a.slug===selected?.slug)??selected;
    }
    catch(e){deviceError='Could not verify installed apps. '+String(e);presence=null}
    finally{detecting=false}
  }
  const apps=$derived(community(rows,report??{target:'nintendo_3ds',installed_modern_titles:[]},inventory,presence));
  const results=$derived(apps.filter(a=>(!installedOnly||a.local) && (!category||a.categories.includes(category)) &&
    a.rules.some(r=>matchesPlatform(r,platform,model)) && [a.title,a.searchExtra,a.author,a.description,a.repo,...a.copies].join(' ').toLowerCase().includes(query.trim().toLowerCase())));
  const featured=$derived(!query.trim()&&!category&&!platform&&!installedOnly);
  const groups=$derived([
    {title:'Essentials',apps:featured?results.filter(a=>a.key>=0):[]},
    {title:installedOnly?(wireless?'On this 3DS':'On this card'):featured?'Community catalog':'Results',apps:featured?results.filter(a=>a.key<0):results}
  ].filter(g=>g.apps.length));
  async function load(force=false){
    fetching=true;banner='';
    try{
      if(!isTauriRuntime())throw Error('Open the Mac app to browse Universal-DB.');
      const data=await invoke<{apps:Listing[],offline:boolean}>('community_apps',{force});
      rows=data.apps;
      if(data.offline)banner='Offline · Showing the last catalog saved on this Mac.';
    }catch(e){banner=String(e)}
    finally{fetching=false;}
  }
  // The card identity and app come from a single Update Centre scan.
  untrack(()=>{
    if(detail){
      presence=detail.presence;
      choose(detail.app);
    }
  });
  onMount(()=>{if(!detail){void load();if(!wireless)void inspect()}});
  function reset(){category=platform=query='';installedOnly=false;limit=30}
  function choose(a:CommunityApp){
    selected=a;
    file=preferredBuild(a,model,platform);
    clearReview();
  }
  function clearReview(){
    error=success=backup='';review=null;trusted=false;
  }
  function changeModel(event:Event){
    declared=(event.currentTarget as HTMLSelectElement).value;
    clearReview();
    if(selected&&!compatible(rule,model))file=preferredBuild(selected,model,platform)||file;
  }
  async function check(){
    if(!selected||!file||busy||!compatible(rule,model)||!ready||unverifiedDetail)return;
    busy=true;error=success=backup='';review=null;trusted=false;
    const {slug,repo}=selected;
    try{
      const result=await invoke<Release>('review_homebrew',{...target,slug,file,model:model==='ds'?'unknown':model,expectedId:wireless?presence?.id??null:report?.root_token??null});
      if(result.repo!==repo)throw Error('The project source changed. Refresh the catalog and review the new source before installing.');
      review=result;
    }
    catch(e){error=String(e)}
    finally{busy=false}
  }
  async function apply(){
    if(!review||busy||review.same||(!review.recovery&&!review.published_hash&&!trusted))return;
    busy=true;error='';
    try{
      backup=await invoke<string|null>('apply_homebrew',{cardPath:target.cardPath,token:review.token,linkKey:target.linkKey})||'';
      success=review.recovery?'Recovery files backed up on this Mac. Check the release again before installing.':file.endsWith('.cia')?'Installer copied and verified. Finish in FBI on the 3DS.':wireless?'Copied and verified on the connected 3DS.':'Copied and verified on this card.';
      onChanged();if(!detail)void inspect();
    }catch(e){error=String(e);review=null}
    finally{busy=false}
  }
</script>

{#snippet tile(a:CommunityApp)}
  {#if a.icon && !failed[a.slug]}
    <img src={a.icon} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={()=>failed[a.slug]=true}/>
  {:else if a.key>=0}
    <SoftwareArt kind={a.title}/>
  {:else}
    <Icon name={a.categories.includes('game')?'gamepad':a.categories.includes('emulator')?'cpu':'package'} size={24}/>
  {/if}
{/snippet}

{#snippet modelChoice()}
    <div class="model"><span>Target model</span>
      <select aria-label="Target console model" value={declared} disabled={busy} onchange={changeModel}>
        <option value="unknown">Unknown · Block model-specific apps</option>
        <option value="old3ds">Original 3DS / 3DS XL / 2DS</option>
        <option value="new3ds">New 3DS / New 3DS XL / New 2DS XL</option>
      </select>
    </div>
    {#if observed!=='unknown'}
      <small>Aura last ran on {observed==='new3ds'?'a New 3DS family console':'an original 3DS family console'}. Confirm which console uses this card now.</small>
    {:else if modern && report && report.model!=='unknown'}
      <small>Older setup files suggest {report.model==='new3ds'?'New 3DS':'Original 3DS'}. Confirm the current console before installing model-specific apps.</small>
    {/if}
{/snippet}

{#if !detail}
<div class="catalog">
  <header><h2>Homebrew</h2><Button variant="ghost" loading={fetching} onclick={()=>load(true)}><Icon name="refresh"/>Refresh catalog</Button></header>
  {#if wireless}
    <div class="receiver">
      <strong>Secure Air Sync</strong>
      {#if ready}
        <p>Connected to {connection} · Keep Aura open until the transfer finishes.</p>
        <Button size="sm" onclick={()=>{connection='';address='';linkKey='';review=null;presence=null;declared='unknown';installedOnly=false}}>Disconnect</Button>
      {:else}
        <div class="filters">
          <AirPairing bind:address bind:code={linkKey} disabled={detecting}/>
          <Button loading={detecting} disabled={!canConnect||detecting} onclick={inspect}>{detecting?'Checking apps…':'Connect'}</Button>
        </div>

      {/if}
    </div>
  {/if}
  {#if wireless}
    {#if ready}
      <p class="model">{model==='unknown'?'Console model unverified · Model-specific releases are blocked.':model==='new3ds'?'New 3DS family · Verified by Aura':'Original 3DS family · Verified by Aura'}</p>
    {/if}
  {:else if consoleSD&&detected==='unknown'}
    {@render modelChoice()}
  {:else if consoleSD}<p>Target · {detected==='new3ds'?'New 3DS':'Original 3DS'}</p>{/if}
  {#if deviceError}<p class="notice warn" role="alert">{deviceError}</p>{/if}
  {#if detecting&&!wireless}<p role="status">Checking installed titles…</p>{/if}
  <div class="filters">
    <label><Icon name="search"/><input type="search" aria-label="Search homebrew" placeholder="Search apps or authors" bind:value={query} oninput={()=>limit=30}/></label>
    {#if consoleSD}<select aria-label="Platform" bind:value={platform} onchange={()=>limit=30}><option value="">All platforms</option><option value="compatible">Compatible</option><option value="ds">DS</option><option value="dsi">DSi mode</option><option value="3ds">3DS</option><option value="new3ds">New 3DS only</option><option value="old3ds">Original 3DS only</option></select>{/if}
    <select aria-label="Category" bind:value={category} onchange={()=>limit=30}><option value="">All categories</option>{#each Object.entries(categories) as [id,title]}<option value={id}>{title}</option>{/each}</select>
    <button disabled={!ready} class="scope" aria-pressed={installedOnly} onclick={()=>{installedOnly=!installedOnly;limit=30}}>Installed ({apps.filter(a=>a.local).length})</button>
  </div>
  {#if banner}<p role="status">{banner}</p>{/if}
  {#if fetching}<p role="status">Loading the Universal-DB catalog…</p>{/if}
  {#each groups as group}
    <section>
      <h3>{group.title} <small>{group.apps.length}</small></h3>
      <div class="grid">
        {#each group.apps.slice(0,limit) as a (a.slug)}
          <button class="app" class:key={a.key>=0} onclick={()=>choose(a)} aria-haspopup="dialog">
            <span class="icon">{@render tile(a)}</span>
            <span class="copy"><strong>{a.title}</strong><small>{a.rules.map(platformName).join(' · ')}</small></span>
            {#if a.local}<span class="badge">✓ {a.home?'Installed · HOME Menu':a.boot?'Menu file present':(wireless?'On 3DS · ':'On card · ')+(a.copies[0]?.toLowerCase().endsWith('.nds')?'DS':'3DSX')}</span>
            {:else if a.installers.length}<span class="badge pending">{wireless?'Installer on 3DS':'Installer on card'}</span>{/if}
            <span class="description">{a.description||categories[a.categories[0]]||'View details'}</span>
          </button>
        {/each}
      </div>
      {#if group.apps.length>limit}
        {#key limit}<div class="next" use:lazy aria-hidden="true"></div>{/key}
      {/if}
    </section>
  {:else}
    {#if !fetching}<p>No matching apps. <Button onclick={reset}>Clear filters</Button></p>{/if}
  {/each}
  <p class="credit">Data from Universal-DB · Versions shown are catalog releases. Check an app to compare its files.</p>
</div>

{/if}

<Modal open={!!selected} locked={busy} title={selected?.title||'Homebrew'} onclose={()=>{selected=null;detail?.onclose()}}>
  {#if selected}
    {@const a=selected}
    <div class="detail">
      {#if !wireless&&consoleSD&&detected==='unknown'&&(error||a.files.some(f=>['new','old'].includes(requirement(a,f))))}
        {@render modelChoice()}
      {/if}
      <div class="hero"><span class="icon">{@render tile(a)}</span><div><strong>{a.title}</strong>
        <p>{a.description}</p></div></div>
      {#if a.slug==='homebrew_launcher_dummy'}
        <div class="result">
          <strong>Homebrew Menu · 3ds-hbmenu</strong>
          <p>{a.boot?'boot.3dsx found':presence?'boot.3dsx not detected':'Requires boot.3dsx'} · The menu on the SD card lists and runs .3dsx apps. Another menu can also use this filename.</p>
          {#if a.menu}<Button size="sm" variant="ghost" onclick={()=>invoke('community_page',{slug:'3ds-hbmenu'}).catch(e=>error=String(e))}>Menu project ↗</Button>{/if}
          <strong>HOME Menu shortcut · {a.home?'Installed':presence?'Not detected':'Status unknown'}</strong>
          <p>The CIA below adds the shortcut. It opens the menu through Luma3DS and does not update boot.3dsx.</p>
        </div>
      {/if}
      {#if a.home}<p><b>HOME Menu</b> · Detected on {wireless?'the connected 3DS':'the card'}. Check the installed version on your 3DS.</p>{/if}
      {#each a.installers as path}<p>Installer file · {path} · This alone does not confirm installation.</p>{/each}
      {#each a.copies as path}<p>{wireless?'On 3DS':'On card'} · {path}</p>{/each}
      {#if a.page}
        <header><div><strong>{a.version?'Release '+a.version:'Community release'} · {a.systems.join(' / ')}</strong><p>{a.repo||a.author}</p></div>
          <Button variant="ghost" disabled={busy} onclick={()=>invoke('community_page',{slug:a.slug}).catch(e=>error=String(e))}>Project details <Icon name="external-link"/></Button>
        </header>
      {/if}
      <Gallery images={a.screenshots??[]} banner={a.banner} title={a.title}/>
      {#if a.files.length}
        <label class="format">Choose how to use this app
          <select aria-label="Release file" bind:value={file} disabled={busy} onchange={clearReview}>
            {#each a.files as f}<option value={f}>{f.endsWith('.cia')?'HOME Menu installer':f.endsWith('.nds')?'DS menu':'Homebrew Launcher'} · {platformName(requirement(a,f))} · {f}</option>{/each}
          </select>
        </label>
        <p>{file.endsWith('.cia')?'Copies an installer to the card. Open it in FBI on the 3DS to install or update the HOME Menu app.':file.endsWith('.nds')?'Copies a DS app to the Homebrew folder. Open it from a compatible DS menu.':'Open this copy from Homebrew Launcher. A separate HOME Menu installation stays unchanged.'}</p>
        <small>Only the selected file is copied. Check the project for any required data files.</small>
        {#if unverifiedDetail}
          <p role="status">Close this review and refresh the card to verify its identity before checking downloads.</p>
        {:else if !success&&!compatible(rule,model)}
          <p role="alert" class="notice warn">{platformName(rule)}. {model==='unknown'?(wireless?'Connect to a console that reports its model in Secure Air Sync.':'Choose your console model before installing.'):'This build is incompatible with the current target.'}</p>
        {:else if !success&&!ready}<p>Connect to Secure Air Sync in Aura to install or check for updates.</p>
        {:else if review}
          <div class="result">
            {#if review.recovery}
              <strong>Interrupted transfer</strong>
              <p>{review.path}</p>
              {#if !success}<p class="notice warn" role="alert">Lens will save the current file and temporary copies on this Mac. If the original is missing, Lens will restore the previous backup when available. It will then remove the temporary copies from the 3DS.</p>{/if}
            {:else}
            <strong>{review.version} · {formatBytes(review.size)}</strong>
            {#if review.compatibility}
              {@const proof=review.compatibility}
              <div class="hardware">
                <Icon name="cpu" size={18}/>
                <div>
                  <b>{platformName(proof.rule)} · {proof.signed_match?'Signed rule matched':'Estimated compatibility'}</b>
                  <small>{proof.signed_match?'This file matches the release fingerprint in Lens’s signed hardware list.':'Lens used the catalog and file format. Check the project’s hardware requirements before copying.'}</small>
                </div>
              </div>
            {/if}
            {#if !review.published_hash}<p class="notice warn" role="alert">GitHub provides no checksum for this file. Check the project and release before continuing.</p>{/if}
            {#if wireless && !success && !review.same && review.available_bytes != null}
              <small>{formatBytes(review.available_bytes)} free on the console SD. Lens checks again before copying and keeps 128 MiB free.</small>
            {/if}
            <p>{review.path}</p>
            {#if !success}<p>{review.same?'This file already matches the release.':review.replacing?'The files differ. Lens will back up the existing file on this Mac before replacing it. The current version may be newer.':'This adds a new file to the card.'}</p>{/if}
            {#if !success&&!review.same&&!review.replacing&&a.copies.some(p=>p.toLowerCase().endsWith('/'+file.toLowerCase()))}
              <p class="notice warn" role="status">A copy with this name exists in another folder. Installing here will leave that copy unchanged.</p>
            {/if}
            <details><summary>{review.published_hash?'GitHub checksum matched':'No published checksum · Local SHA-256'}</summary>{review.sha}</details>
            {/if}
          </div>
          {#if success}
          <p class="notice success" role="status">{success}</p>
          {#if deviceError}<p class="notice warn" role="alert">{deviceError}</p>{/if}
          {#if review.recovery}<Button disabled={busy||detecting||!ready||!compatible(rule,model)} onclick={check}>Review release</Button>{/if}
          {#if backup}<Button onclick={()=>revealInFinder(backup).catch(e=>error=String(e))}>Show backup in Finder</Button>{/if}

        {:else if !review.same}
          {#if !review.recovery && !review.published_hash}
            <label><input type="checkbox" bind:checked={trusted} disabled={busy}/> I checked the project and trust this release</label>
          {/if}
          <Button variant="primary" disabled={!review.recovery&&!review.published_hash&&!trusted} loading={busy} onclick={apply}>{busy?'Working…':review.recovery?'Back up & recover':review.replacing?'Back up & replace file':file.endsWith('.cia')?'Copy installer to card':wireless?'Install over Wi-Fi':'Install on card'}</Button>
        {/if}
        {:else}
          <Button variant="primary" disabled={detecting} loading={busy} onclick={check}>{busy?'Checking release…':a.local?'Check release & review update':'Download to Mac & review'}</Button>
        {/if}
      {:else if a.page}
        <p>This release needs manual setup. See the project details for downloads and instructions.</p>
      {:else if a.key>=0}<p>Refresh the catalog to check this app’s releases.</p>{/if}
      {#if error}<p class="notice danger" role="alert">{error}</p>{/if}
    </div>
  {/if}
</Modal>
<style>
  .next{height:1px;pointer-events:none}
  .badge{grid-column:1/-1;justify-self:start;display:inline-flex;font-weight:650;font-size:12px;padding:4px 8px;border-radius:7px;background:#d7f5e5;color:#16543d}
  .badge.pending{background:#fff0d6;color:#83460c}
  .model{display:flex;align-items:center;gap:12px;flex-wrap:wrap;font-size:13px;color:var(--note)}
  .receiver{display:grid;gap:10px;font-size:14px;padding:16px;border-radius:14px;background:var(--rail)}
  .receiver p{line-height:1.45}
  .catalog,.detail {display:grid;gap:16px;min-width:0}
  header,.filters,label,.hero {display:flex;align-items:center;gap:10px;flex-wrap:wrap}
  header,.format {justify-content:space-between}
  h2,h3,p {margin:0}
  h2 {font-size:23px;letter-spacing:-.03em}
  h3 {display:flex;align-items:center;gap:8px;font-size:16px;letter-spacing:-.015em}
  h3 small {margin:0;border-radius:20px;line-height:20px;padding:0 7px;background:var(--rail);font-variant-numeric:tabular-nums}
  button,input,select {font:inherit;color:inherit;cursor:pointer;background:none;border:0}
  .filters,label,select,.scope {font-size:13px;font-weight:550}
  .filters label,select,.scope {border:1px solid var(--rule);padding:0 10px;height:36px;border-radius:9px}
  .filters label {flex:1;min-width:155px;flex-wrap:nowrap}
  input {min-width:0;flex:1;cursor:text}
  .scope[aria-pressed=true] {background:var(--accent-solid);color:var(--accent-on-solid)}
  .grid {display:grid;grid-template-columns:repeat(auto-fill,minmax(min(223px,100%),1fr));gap:10px;margin:10px 0}
  .app {display:grid;grid-template-columns:42px 1fr;gap:9px 11px;text-align:left;border:1px solid var(--rule);padding:14px;border-radius:14px;align-content:start}
  .key {background:color-mix(in srgb,var(--accent) 5%,var(--paper));border-color:transparent}
  .app:hover,.scope:hover {border-color:var(--accent)}
  .icon {display:grid;width:42px;height:42px;border-radius:10px;place-items:center;overflow:hidden;background:var(--rail);color:var(--accent)}
  .icon img {width:100%;height:100%;object-fit:contain}
  .copy {min-width:0;align-self:center}
  strong,small {display:block;overflow-wrap:anywhere}
  strong {font-size:15px;letter-spacing:-.02em}
  small,.credit {font-size:12px;color:var(--note);margin-top:3px}
  .description {grid-column:1/-1;display:-webkit-box;line-clamp:2;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;font-size:13px;line-height:1.45;color:var(--note);overflow-wrap:anywhere}
  .key .description {line-clamp:3;-webkit-line-clamp:3}
  .detail {font-size:14px;line-height:1.45;overflow-wrap:anywhere}
  .hero,.result {padding:16px;background:var(--rail);border-radius:13px}
  .hardware {display:flex;align-items:flex-start;gap:9px;padding-block:12px}
  .hardware > div {flex:1}
  .hardware b {font-weight:620}
  .hardware small {font-size:13px;line-height:1.45;margin-top:3px}
  .hero .icon {width:64px;height:64px}
  .hero>div {flex:1}
  .hero strong {font-size:20px}
  .hero {gap:16px}
  .format select,.model select,.filters select {max-width:100%;min-width:0}
  summary {cursor:pointer;font-size:13px;margin-top:8px;color:var(--accent)}
</style>
