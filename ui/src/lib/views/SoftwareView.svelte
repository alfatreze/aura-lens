<script lang="ts">
  import AuraChanges from '../ui/AuraChanges.svelte';
  import {type LauncherFile, updateSummary, auraVersion} from '../auraUpdate';
  import UpdateCentre from './UpdateCentre.svelte';
  import DsSupport from './DsSupport.svelte';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  import CommunityView from './CommunityView.svelte';
  import {essentials} from '../community';
  import { check3dsSoftwareStatus } from '../api';
  import { displayItems } from '../library';
  import { proposePlansForCard, manualAlternativesForTarget, safetyNoticeForTarget, type ProposedPlan } from '../plans';
  import type { CardReport, CardInventory, ThreeDsSoftwareStatus } from '../types';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';

  let { report, inventory, launchers, checkingLaunchers, retryLaunchers, busy=$bindable(false),onChanged, softwareStatusRefreshKey, auraBusy, auraResultMessage, auraResultError, onSelectPlan, onAuraAction, onFiles }: {
    launchers:LauncherFile[]; checkingLaunchers:boolean; retryLaunchers:()=>void;
    busy?:boolean;onChanged:()=>void;report:CardReport; inventory:CardInventory|null; softwareStatusRefreshKey:number; auraBusy:boolean;
    auraResultMessage:string|null; auraResultError:string|null;
    onSelectPlan:(plan:ProposedPlan)=>void;
    onAuraAction:(action:NonNullable<ProposedPlan['auraAction']>)=>void;
    onFiles:()=>void;
  }=$props();

  const update=$derived(updateSummary(launchers));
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
  const apps=essentials.map(a=>a[1]);
  let page=$state<'main'|'apps'|'system'|'updates'>('main');
  const canBrowse=$derived(!usb && report.detected_target!=='unknown');
  const hub=$derived(page==='main' && canBrowse);
  let top=$state<HTMLDivElement>();
  function go(to:typeof page) {
    page=to;
    top?.scrollIntoView({block:'nearest'});
  }
  const detected=$derived(apps.filter(app=>report.installed_modern_titles.includes(app)));
  const plans=$derived(proposePlansForCard(report,status).filter(p=>p.id!=='revisit-move-emunand' &&
    !(p.auraAction==='open_switcher_aura_lite' && report.detected_target==='unknown')));
  const current=$derived(plans.find(p=>p.id===picked));
  const detailPlans=$derived(plans.filter(p=>!canBrowse||!p.isAuraSignature));
  const sections=$derived([
    {title:'On this card', rows:detailPlans.filter(p=>installed(p)&&p.id!=='finalize-refresh')},
    {title:usb?'Firmware options':consoleSD?'Available software':'Other startup menus', rows:detailPlans.filter(p=>!installed(p)&&!setup(p)&&p.id!=='finalize-refresh')},
    {title:'Guided setup', rows:detailPlans.filter(p=>setup(p)||p.id==='finalize-refresh')},
  ].filter(group=>group.rows.length));
  function core(p:ProposedPlan){return ['luma-quick-update','update-luma-keep-emunand'].includes(p.id)}
  const aura=$derived(plans.find(p=>p.isAuraSignature));
  const system=$derived(plans.find(core));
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
    if(p.id==='finalize-refresh')return 'Finish setup & back up system';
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
    if(p.id==='finalize-refresh')return report.has_finalize_script?'Finish on 3DS':'Review guide';
    if(p.id==='aura-3ds-signature'){
      if(checkingLaunchers)return 'Checking Aura…';
      if(update.available)return 'Update available · '+auraVersion;
      if(update.attention||update.current||update.blocked||update.uncertain)return update.label;
      if(update.matches)return 'SD files current · '+auraVersion;
      if(report.has_aura_cia_staged&&!installed(p))return 'Installer on card';
      return installed(p)?'Detected':'Review';
    }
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
    report.root_token; softwareStatusRefreshKey; refresh;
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

<div class="software view-enter" bind:this={top}>
  {#if page!=='main'}
    <button class="link" disabled={busy||auraBusy} onclick={()=>go('main')}><Icon name="arrow-left"/>Software</button>
  {/if}
  {#if page==='updates'}
    {#key report.root_token}
      <UpdateCentre files={launchers} {checkingLaunchers} {report} {inventory} {plans} {aura} {system} {status} {checking}
        disabled={auraBusy} bind:busy {onChanged} revision={softwareStatusRefreshKey}
        refreshStatus={()=>{refresh++;retryLaunchers()}} review={(id)=>{if(consoleSD && aura && id===aura.id && update.attention)start(aura);else picked=id}} openSystem={()=>go(usb?'main':'system')}/>
    {/key}
    {#if auraResultMessage}<div class="notice success" role="status">{auraResultMessage}</div>{/if}
    {#if auraResultError}<div class="notice danger" role="alert">{auraResultError}</div>{/if}
  {:else if page==='apps'}
    <CommunityView {report} {inventory} bind:busy {onChanged}/>
  {:else}
  <header>
    <h2>{usb?'Review firmware':hub?'Software':consoleSD?'System setup':'Startup software'}</h2>
    {#if hub||usb}
      <Button disabled={busy||auraBusy} onclick={()=>go('updates')}><Icon name="download" size={16}/>Update Centre</Button>
    {:else if checkable}
      <Button variant="ghost" loading={checking} disabled={auraBusy} onclick={()=>refresh++}>
        {#if !checking}<Icon name="refresh"/>{/if}{checking?'Checking versions…':'Check for updates'}
      </Button>
    {/if}
  </header>
  {#if hub}
    <div class="choices">
      {#if aura}
        <button class="choice purple" disabled={auraBusy} aria-haspopup="dialog" onclick={()=>consoleSD && update.attention ? start(aura!) : picked=aura!.id}>
          <span class="art"><SoftwareArt kind="launcher" native={iconFor('Aura')}/></span>
          <strong>{name(aura)}</strong>
          <span>{consoleSD&&update.attention?update.detail:consoleSD?'Launch games, switch profiles and manage saves.':'Choose your DS launcher and startup menu.'}</span>
          <small>{planStatus(aura)}</small>
          <b>{consoleSD&&update.attention?'Review update':'View launcher'} <Icon name="arrow-right"/></b>
        </button>
      {/if}
      <button class="choice green" disabled={auraBusy} onclick={()=>go('apps')}>
        <span class="art"><SoftwareArt kind="apps"/></span>
        <strong>Homebrew</strong>
        <span>Discover community apps, games and updates.</span>
        <small>{consoleSD?detected.length+' of '+apps.length+' essentials detected':'Nintendo DS'}</small>
        <b>Browse apps <Icon name="arrow-right"/></b>
      </button>
      <button class="choice orange" disabled={auraBusy} onclick={()=>go('system')}>
        <span class="art"><SoftwareArt kind="system"/></span>
        <strong>{consoleSD?'System setup':'Startup menus'}</strong>
        <span>{consoleSD?'Set up or update Luma3DS and GodMode9.':'Choose what opens when your flashcart starts.'}</span>
        <small>{system?planStatus(system):consoleSD?'Guided setup':report.detected_kernels[0]||'Compatible menus'}</small>
        <b>{consoleSD?'Review setup':'View menus'} <Icon name="arrow-right"/></b>
      </button>
    </div>
    {#if consoleSD}{#key report.card_path}<DsSupport path={report.card_path} bind:busy disabled={auraBusy} {onChanged}/>{/key}{/if}
    {#if auraResultMessage}<div class="notice success" role="status">{auraResultMessage}</div>{/if}
    {#if auraResultError}<div class="notice danger" role="alert">{auraResultError}</div>{/if}
  {:else}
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
          <span class="preview"><SoftwareArt kind={plan.id==='finalize-refresh'?'apps':core(plan)?'system':'preview'} preview={plan.previewImage}/></span>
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
  {/if}
  {#if !hub && !usb && report.detected_target!=='unknown'}
    <button class="link" onclick={onFiles}><Icon name="wrench"/>Card tools in Files &amp; settings <Icon name="arrow-right" size={14}/></button>
  {/if}
  {/if}
</div>

<Modal open={!!current} title={current?name(current):'Software'} onclose={()=>picked=''}>
  {#if current}
    {@const suite=current.id==='finalize-refresh'}
    <div class="review">
      {#if suite}
        <p>This installs the six essentials together. To update just one app, choose Homebrew in Software.</p>
        {#each essentials as [,app,help]}
          <div class="app">
            <span class="badge"><SoftwareArt kind={app} native={iconFor(app)}/></span>
            <div class="body"><strong>{app}</strong><small>{help}</small></div>
            <small>{detected.includes(app)?'Detected':'Not detected'}</small>
          </div>
        {/each}
        <p>The guide prepares the full bundle and a console backup. Finish in GodMode9 on the 3DS.</p>
        {#if report.legacy_clutter.length}<p class="notice warn">The plan also moves {report.legacy_clutter.length} older items into quarantine. Check the file list before applying it.</p>{/if}
      {:else if core(current)}
        <p><strong>Luma3DS{version(report.luma_version)}</strong> lets the console run homebrew at startup.</p>
        <p><strong>GodMode9{version(report.godmode9_version)}</strong> manages system files and creates recovery backups on the 3DS.</p>
        <p>{description(current)}</p>
        <p>Lens updates the startup files and GodMode9 together. The guide starts with a backup and ends with a console check.</p>
        {#if status?.cfw_state==='update_available'}<p class="notice info">{status.cfw_detail}</p>{/if}
        {#if current.id==='update-luma-keep-emunand'}<p>Your EmuNAND setup stays in place.</p>{/if}
      {:else if current.id==='aura-3ds-signature'}
        <AuraChanges files={launchers}/>
        {#if (!launchers.length || launchers.some(f=>f.status==='unknown')) && !checkingLaunchers}
          <Button onclick={retryLaunchers}>Check card again</Button>
        {/if}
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
          {#each current.whatsInstalled as file}<div class="mono">{file==='/3ds/Aura/Aura.3dsx' && launchers.some(f=>f.path==='3ds/Aura.3dsx')?'/3ds/Aura.3dsx':file}</div>{/each}
        </details>
      {/if}
      {#if current.auraAction!=='stage_aura_3ds' || update.canCopy}
      <footer>
        <span>{current.estimatedTime}</span>
        <Button variant="primary" disabled={auraBusy || (current.auraAction==='stage_aura_3ds' && (checkingLaunchers || update.blocked || launchers.some(f=>f.status==='unknown') || !launchers.length))} onclick={()=>start(current)}>
          {current.auraAction==='open_switcher_aura_lite'?'Open Startup':current.auraAction==='stage_aura_3ds'?'Continue to copy':suite?'Review full setup':'Open guide'}
        </Button>
      </footer>
      {/if}
    </div>
  {/if}
</Modal>
<style>
  .software {max-width:980px;display:grid;grid-template-columns:minmax(0,1fr);gap:18px;container-type:inline-size}
  header,.software-row,.app,footer,.link {display:flex;align-items:center;gap:12px}
  header,footer {justify-content:space-between}
  h2,h3,h4,p {margin:0}
  h2 {font-size:22px;letter-spacing:-.03em}
  h3 {font-size:13px;font-weight:600;color:var(--note);margin-bottom:5px}
  button {background:none;border:0;color:inherit;cursor:pointer;text-align:left;font:inherit}
  .software-row {padding:12px 9px;width:100%;border-bottom:1px solid var(--rule);min-height:74px}
  .software-row:hover {background:var(--rail);border-radius:8px}
  .software-row:disabled {opacity:.55}
  .choices {display:grid;grid-template-columns:repeat(auto-fit,minmax(min(185px,100%),1fr));gap:14px}
  .choice {display:flex;flex-direction:column;align-items:center;text-align:center;gap:6px;border-radius:17px;padding:18px 12px;color:#192521;background:var(--tint)}
  .green {--tint:#ddf3e8;--action:#105941}
  .purple {--tint:#eae7ff;--action:#4437a4}
  .orange {--tint:#ffead8;--action:#963e15}
  .choice:hover {box-shadow:inset 0 0 0 2px var(--action)}
  .choice strong {font-size:clamp(17px,2.7cqw,22px);letter-spacing:-.04em}
  .choice>span:not(.art) {font-size:14px;line-height:1.38;max-width:26ch}
  .choice small {font-size:12px;color:var(--action);font-weight:600;margin:auto 0 7px;padding-top:5px}
  .choice b {display:flex;align-items:center;justify-content:center;gap:8px;font-size:13px;font-weight:600;padding:9px 13px;background:var(--action);color:white;border-radius:9px}
  .art {display:block;width:112px;height:80px;margin-bottom:6px;flex-shrink:0}
  .preview {width:64px;height:46px;flex:none}
  .intro {display:flex;background:var(--rail);padding:16px;border-radius:14px;align-items:center;gap:12px}
  .badge {flex:none;width:38px;height:38px}
  @container(max-width:585px){
    .choices {grid-template-columns:1fr;gap:9px}
    .choice {display:grid;grid-template-columns:72px 1fr auto;text-align:left;gap:3px 12px;padding:12px}
    .choice>span:not(.art) {max-width:none;font-size:13px}
    .choice .art {grid-row:1/4;width:72px;height:58px;margin:0}
    .choice b {grid-column:3;grid-row:1/4}
    .choice small {margin:0;padding:0}
  }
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
  .app>small,footer span {color:var(--text-muted);font-size:13px}
  footer {border-top:1px solid var(--border-subtle);padding-top:14px}
  @media(prefers-color-scheme:dark) {
    .choice {color:var(--ink)}
    .green {--tint:#18392e;--action:#a2e8c1}
    .purple {--tint:#302c4b;--action:#c5bdff}
    .orange {--tint:#432d20;--action:#ffc298}
    .choice b {color:#121e1b}
  }
</style>
