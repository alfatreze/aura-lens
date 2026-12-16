<script lang="ts">
  import { check3dsSoftwareStatus } from '../api';
  import { displayItems } from '../library';
  import { proposePlansForCard, manualAlternativesForTarget, safetyNoticeForTarget, type ProposedPlan } from '../plans';
  import type { CardReport, CardInventory, ThreeDsSoftwareStatus } from '../types';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';

  let { report, inventory, softwareStatusRefreshKey, auraBusy, auraResultMessage, auraResultError, onSelectPlan, onAuraAction, onFiles }: {
    report:CardReport; inventory:CardInventory|null; softwareStatusRefreshKey:number; auraBusy:boolean;
    auraResultMessage:string|null; auraResultError:string|null;
    onSelectPlan:(plan:ProposedPlan)=>void;
    onAuraAction:(action:NonNullable<ProposedPlan['auraAction']>)=>void;
    onFiles:()=>void;
  }=$props();

  let status=$state<ThreeDsSoftwareStatus|null>(null);
  let checking=$state(false);
  let checkError=$state(false);
  let refresh=$state(0);
  let picked=$state('');
  const consoleSD=$derived(report.target==='nintendo_3ds');
  const usb=$derived(report.is_uf2_bootloader);
  const items=$derived(displayItems(inventory));
  const alternatives=$derived(manualAlternativesForTarget(report.target));
  const warning=$derived(safetyNoticeForTarget(report.target));
  const checkable=$derived(consoleSD && report.is_3ds_card && report.cfw==='luma3ds');
  const apps=['FBI','Universal-Updater','Checkpoint','Anemone3DS','FTPD','Homebrew Launcher'];
  const detected=$derived(apps.filter(app=>report.installed_modern_titles.includes(app)));
  const plans=$derived(proposePlansForCard(report,status).filter(p=>p.id!=='revisit-move-emunand' &&
    !(p.auraAction==='open_switcher_aura_lite' && report.detected_target==='unknown')));
  const current=$derived(plans.find(p=>p.id===picked));
  const sections=$derived([
    {title:'On this card', rows:plans.filter(installed)},
    {title:usb?'Firmware options':consoleSD?'Available software':'Other startup menus', rows:plans.filter(p=>!installed(p)&&!setup(p))},
    {title:'Guided setup', rows:plans.filter(setup)},
  ].filter(group=>group.rows.length));
  const core=(p:ProposedPlan)=>['luma-quick-update','update-luma-keep-emunand'].includes(p.id);
  function setup(p:ProposedPlan) {
    return consoleSD && !p.isAuraSignature && !core(p) && p.id!=='finalize-refresh';
  }
  function installed(p:ProposedPlan) {
    if(setup(p)) return false;
    if(core(p)) return report.has_boot_firm || report.has_godmode9;
    if(p.id==='finalize-refresh') return detected.length>0;
    if(p.id==='aura-3ds-signature') return report.has_aura_cia_installed || report.has_aura_3dsx;
    if(p.id==='aura-lite-signature') return report.detected_kernels.some(k=>/aura lite/i.test(k));
    return !!p.isInstalled;
  }
  function name(p:ProposedPlan) {
    if(core(p))return 'Luma3DS & GodMode9';
    if(p.id==='finalize-refresh')return 'Homebrew apps';
    if(p.id==='aura-3ds-signature')return 'Aura';
    if(p.id==='aura-lite-signature')return 'Aura Lite';
    return p.title.replace(/\s*\(Recommended\)$/i,'');
  }
  function version(v:string|null) {return v?' v'+v.replace(/^v/i,''):'';}
  function description(p:ProposedPlan) {
    if(core(p))return [
      report.has_boot_firm?'Luma3DS'+version(report.luma_version):'Luma3DS missing',
      report.has_godmode9?'GodMode9'+version(report.godmode9_version):'GodMode9 missing'
    ].join(' · ');
    if(p.id==='finalize-refresh')return detected.length+' of '+apps.length+' apps detected on the HOME Menu';
    if(p.id==='aura-3ds-signature')return report.has_aura_cia_installed?'Game launcher · HOME Menu':report.has_aura_3dsx?'Game launcher · Homebrew Launcher':report.has_aura_cia_staged?'Installer on card · Finish on the 3DS':'Game launcher with profiles and save backups';
    if(p.id==='aura-lite-signature')return 'Touch launcher · Managed in Startup';
    if(setup(p))return p.estimatedTime+' · '+p.sdSwaps;
    return p.uiStyle;
  }
  function planStatus(p:ProposedPlan) {
    if(core(p)) {
      if(!report.has_boot_firm||!report.has_godmode9)return 'Incomplete';
      if(status?.cfw_state==='update_available')return 'Update available';
      if(status?.cfw_state==='up_to_date' && status.luma_latest_version && status.godmode9_latest_version && report.luma_version && report.godmode9_version)return 'Up to date';
      return 'Detected';
    }
    if(p.id==='finalize-refresh')return detected.length===apps.length?'Installed':report.has_finalize_script?'Finish on 3DS':'View apps';
    if(p.updateAvailable)return 'Update available';
    if(p.isUpToDate)return 'Files match';
    if(installed(p))return 'Installed';
    return p.recommended?'Recommended':p.isSwitch?'Switch':'Review';
  }
  function iconFor(app:string) {return items.find(item=>item.name===app && item.icon)?.icon;}
  function start(plan:ProposedPlan) {
    picked='';
    if(plan.auraAction)onAuraAction(plan.auraAction);
    else onSelectPlan(plan);
  }
  $effect(()=>{
    const path=report.card_path;
    softwareStatusRefreshKey; refresh;
    status=null; checkError=false;
    checking=checkable;
    if(!checkable)return;
    let stale=false;
    check3dsSoftwareStatus(path).then(result=>{if(!stale)status=result;})
      .catch(()=>{if(!stale)checkError=true;})
      .finally(()=>{if(!stale)checking=false;});
    return ()=>{stale=true;};
  });
</script>

<div class="software view-enter">
  <header>
    <h2>{usb?'Review firmware':consoleSD?'Software':'Startup software'}</h2>
    {#if checkable}
      <Button variant="ghost" loading={checking} disabled={auraBusy} onclick={()=>refresh++}>
        {#if !checking}<Icon name="refresh"/>{/if}{checking?'Checking versions…':'Check for updates'}
      </Button>
    {/if}
  </header>
  {#if checkError || status?.cfw_state==='installed_offline'}
    <p role="status">Couldn’t check releases. Showing files detected on this card.</p>
  {/if}
  {#if usb}<p>{report.uf2_board_info ?? 'USB bootloader'} · Choose firmware for your hardware.</p>{/if}
  {#if warning}<div class={'notice '+warning.severity}>{warning.body}</div>{/if}
  {#if report.homebrew_apps.some(app=>/sysupdater/i.test(app.name))}
    <div class="notice warn">Old firmware tools detected. Do not run sysUpdater on the console.</div>
  {/if}
  {#if auraResultMessage}<div class="notice success" role="status">{auraResultMessage}</div>{/if}
  {#if auraResultError}<div class="notice danger" role="alert">{auraResultError}</div>{/if}
  {#each sections as section}
    <section>
      <h3>{section.title}</h3>
      {#each section.rows as plan (plan.id)}
        <button class="software-row" aria-haspopup="dialog" disabled={auraBusy} onclick={()=>picked=plan.id}>
          {#if plan.id==='finalize-refresh'}
            <span class="mosaic" aria-hidden="true">
              {#each apps.slice(0,4) as app}
                {@const icon=iconFor(app)}
                {#if icon}<img src={icon} alt=""/>{:else}<span>{app[0]}</span>{/if}
              {/each}
            </span>
          {:else if plan.id==='aura-3ds-signature' && iconFor('Aura')}
            <img class="native" src={iconFor('Aura')!} alt=""/>
          {:else}
            <img class="preview" src={plan.previewImage} alt=""/>
          {/if}
          <span class="body"><strong>{name(plan)}</strong><small>{description(plan)}</small></span>
          <span class="state" class:highlight={planStatus(plan)==='Update available'||planStatus(plan)==='Incomplete'}>{planStatus(plan)}</span>
          <Icon name="chevron-right" size={16}/>
        </button>
      {/each}
    </section>
  {:else}
    <p>No compatible software plans found.</p>
  {/each}
  {#if alternatives.length}
    <details><summary>Manual alternatives</summary>
      {#each alternatives as alt}<h4>{alt.title}</h4><p>{alt.summary} {alt.whenToConsider}</p>{/each}
    </details>
  {/if}
  {#if !usb && report.detected_target!=='unknown'}
    <button class="link" onclick={onFiles}><Icon name="wrench"/>Card tools in Files &amp; settings <Icon name="arrow-right" size={14}/></button>
  {/if}
</div>

<Modal open={!!current} title={current?name(current):'Software'} onclose={()=>picked=''}>
  {#if current}
    {@const suite=current.id==='finalize-refresh'}
    <div class="review">
      {#if suite}
        <p>These apps are installed together through Finalizing Setup. You can review what’s already on the HOME Menu below.</p>
        {#each apps as app}
          {@const icon=iconFor(app)}
          <div class="app">
            {#if icon}<img src={icon} alt=""/>{:else}<Icon name="package" size={21}/>{/if}
            <strong>{app}</strong><span>{detected.includes(app)?'Detected':'Not detected'}</span>
          </div>
        {/each}
        <p>The guide prepares the full bundle and a console backup. Finish in GodMode9 on the 3DS.</p>
        {#if report.legacy_clutter.length}<p class="notice warn">The plan also moves {report.legacy_clutter.length} older items into quarantine. Check the file list before applying it.</p>{/if}
      {:else if core(current)}
        <p>{description(current)}</p>
        <p>Lens updates the startup files and GodMode9 together. The guide starts with a backup and ends with a console check.</p>
        {#if status?.cfw_state==='update_available'}<p class="notice info">{status.cfw_detail}</p>{/if}
        {#if current.id==='update-luma-keep-emunand'}<p>Your EmuNAND setup stays in place.</p>{/if}
      {:else if current.id==='aura-3ds-signature'}
        <p>Copy Aura, its installer and the DS bridge from this Mac. Open Aura in Homebrew Launcher or finish the HOME Menu installation on the 3DS.</p>
        {#if status}<p>{status.aura_detail}</p>{/if}
      {:else if current.id==='aura-lite-signature'}
        <p>Use Lumen in Startup to manage Aura Lite and choose which menu opens on your DS.</p>
      {:else}
        <p>{current.subtitle}</p>
        {#if current.isSwitch}<p class="notice warn">This changes the startup menu. Review the existing files that will move before continuing.</p>{/if}
        {#if current.cons.length}<p>{current.cons.join(' · ')}</p>{/if}
      {/if}
      {#if warning}<p class={'notice '+warning.severity}>{warning.body}</p>{/if}
      {#if current.whatsInstalled.length}
        <details><summary>Files and components</summary>
          {#each current.whatsInstalled as file}<div class="mono">{file}</div>{/each}
        </details>
      {/if}
      <footer>
        <span>{current.estimatedTime}</span>
        <Button variant="primary" disabled={auraBusy} onclick={()=>start(current)}>
          {current.auraAction==='open_switcher_aura_lite'?'Open Startup':current.auraAction==='stage_aura_3ds'?'Review Aura files':suite?'Review full setup':'Open guide'}
        </Button>
      </footer>
    </div>
  {/if}
</Modal>
<style>
  .software {max-width:980px;display:grid;gap:18px}
  header,.software-row,.app,footer,.link {display:flex;align-items:center;gap:12px}
  header,footer {justify-content:space-between}
  h2,h3,h4,p {margin:0}
  h2 {font-size:22px;letter-spacing:-.03em}
  h3 {font-size:13px;font-weight:600;color:var(--note);margin-bottom:5px}
  button {background:none;border:0;color:inherit;cursor:pointer;text-align:left;font:inherit}
  .software-row {padding:12px 9px;width:100%;border-bottom:1px solid var(--rule);min-height:74px}
  .software-row:hover {background:var(--rail);border-radius:8px}
  .software-row:disabled {opacity:.55}
  .preview,.native,.mosaic {width:64px;height:46px;object-fit:contain;flex:none;border-radius:8px}
  .native {image-rendering:pixelated}
  .mosaic {display:grid;grid-template-columns:repeat(2,21px);justify-content:center;gap:3px}
  .mosaic span,.mosaic img {display:grid;place-items:center;width:21px;height:21px;border-radius:4px;background:var(--rail);font-weight:700;font-size:12px}
  .body,.app strong {flex:1;min-width:0}
  .body strong {font-size:16px;letter-spacing:-.015em}
  .body small {display:block;margin-top:3px;font-size:13px;color:var(--note);line-height:1.35}
  .state {font-size:13px;font-weight:600;color:var(--accent)}
  .highlight {background:var(--warn-bg);color:var(--warn-text);padding:4px 8px;border-radius:6px}
  .link {justify-self:start;color:var(--note);font-size:13px;gap:8px;padding:8px 0}
  .link:hover {color:var(--accent)}
  details,p,.review {font-size:14px;line-height:1.5;overflow-wrap:anywhere}
  summary {cursor:pointer;font-weight:600}
  h4,.mono {margin-top:8px}
  .review {display:grid;gap:12px}
  .app img {height:24px;width:24px;border-radius:5px}
  .app span,footer span {color:var(--text-muted);font-size:13px}
  footer {border-top:1px solid var(--border-subtle);padding-top:14px}
</style>
