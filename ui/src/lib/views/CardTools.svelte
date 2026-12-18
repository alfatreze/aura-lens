<script lang="ts">
  import { exportLibraryPlayCard, inspectCardHealth, pickFolder, revealInFinder, sweepAppleDouble } from '../api';
  import { formatBytes, isDsFlashcartTarget, type AppleDoubleSweepReport, type CardReport, type CardHealthReport, type DeviceTarget, type PlayCardExportReport } from '../types';
  import { proposePlansForCard, summarizeCardIssues, type ProposedPlan } from '../plans';
  import ArtworkStorage from './ArtworkStorage.svelte';
  import CardShelf from './CardShelf.svelte';
  import Button from '../ui/Button.svelte';
  import Modal from '../ui/Modal.svelte';
  import Icon from '../ui/Icon.svelte';

  let { report, targetOverride, onChangeTarget, onPlan, busy=$bindable(false) }:{
    report:CardReport; targetOverride:DeviceTarget|null;
    onChangeTarget:(target:DeviceTarget|null)=>void; onPlan:(plan:ProposedPlan)=>void;busy?:boolean;
  }=$props();
  let storage=$state(false);
  let open=$state(false);
  let changing=$state(false);
  let health=$state<CardHealthReport|null>(null);
  let preview=$state<AppleDoubleSweepReport|null>(null);
  let removed=$state<AppleDoubleSweepReport|null>(null);
  let playCard=$state<PlayCardExportReport|null>(null);
  let error=$state('');
  const repeat=$derived(proposePlansForCard(report).find(p=>p.id==='revisit-move-emunand'));
  const issues=$derived(summarizeCardIssues(report));
  function close(){open=changing=false;preview=null;}
  function change(target:DeviceTarget|null){close();onChangeTarget(target);}
  async function run(task:'inspect'|'preview'|'clean'|'export'|'show') {
    if(busy)return;
    busy=true;error='';
    try {
      if(task==='inspect')health=await inspectCardHealth(report.card_path);
      if(task==='preview')preview=await sweepAppleDouble(report.card_path,true);
      if(task==='clean' && preview?.matched_count){
        removed=await sweepAppleDouble(report.card_path,false);
        preview=null;
        health=await inspectCardHealth(report.card_path);
      }
      if(task==='export'){
        const folder=await pickFolder('Choose a folder for the play card');
        if(folder)playCard=await exportLibraryPlayCard(report.card_path,folder+'/aura-play-card-'+Date.now()+'.png');
      }
      if(task==='show' && playCard)await revealInFinder(playCard.output_png_path);
    } catch(e){error=String(e);}
    finally{busy=false;}
  }
</script>

<button class="tools" onclick={()=>{open=true;void run('inspect');}}>
  <Icon name="wrench" size={20}/><span><strong>Card tools</strong><small>Check storage, clean up Mac files or export a play card</small></span><Icon name="chevron-right"/>
</button>
<button class="tools" disabled={busy} onclick={()=>storage=true}>
  <Icon name="layers" size={20}/><span><strong>Artwork storage</strong><small>Manage downloads and storage limits on this Mac</small></span><Icon name="chevron-right"/>
</button>
<Modal open={storage} locked={busy} title="Artwork on this Mac" onclose={()=>storage=false}>
  {#if storage}<ArtworkStorage bind:busy/>{/if}
</Modal>
<Modal {open} locked={busy} title={changing?'Check flashcart model':'Card tools'} onclose={close}>
  {#if changing}
    <CardShelf modelsOnly onConfirm={change} onDismiss={()=>changing=false} onIdentify={()=>{}} inspected={false}/>
  {:else}
    <div class="stack">
      {#if error}<div class="notice danger" role="alert">{error}</div>{/if}
      {#if busy}<p role="status">Working… Keep this card connected.</p>{/if}
      {#if health}
        <div class="line"><strong>Storage</strong><span>{health.filesystem_type}{health.allocation_block_bytes?' · '+formatBytes(health.allocation_block_bytes)+' clusters':''}</span></div>
        {#each health.warnings as caution}<p class="notice warn">{caution}</p>{/each}
        <div class="line">
          <div><strong>Mac metadata</strong><small>{health.apple_double_count} files · {formatBytes(health.apple_double_bytes)}</small></div>
          {#if health.apple_double_count && !preview}
            <Button disabled={busy} onclick={()=>run('preview')}>Preview cleanup</Button>
          {/if}
        </div>
        {#if preview}
          <div class="notice warn">
            <p>Remove {preview.matched_count} Mac metadata files from this card? This deletes .DS_Store and ._ files.</p>
            {#each preview.sample_paths as path}<div class="mono">{path}</div>{/each}
            <div class="actions">
              <Button disabled={busy} onclick={()=>preview=null}>Cancel</Button>
              <Button variant="danger" disabled={busy||!preview.matched_count} onclick={()=>run('clean')}>Remove files</Button>
            </div>
          </div>
        {/if}
        {#if removed}<p class="notice success">Removed {removed.deleted_count} files · {formatBytes(removed.reclaimed_bytes)} reclaimed</p>{/if}
      {:else if !busy}<Button onclick={()=>run('inspect')}>Retry storage check</Button>{/if}
      <div class="line">
        <div><strong>Library play card</strong><small>Save a picture of your collection on this Mac</small></div>
        <Button disabled={busy} onclick={()=>run('export')}>Export PNG…</Button>
      </div>
      {#if playCard}<div class="line"><small>{playCard.output_png_path}</small><Button disabled={busy} onclick={()=>run('show')}>Show in Finder</Button></div>{/if}
      <details>
        <summary>Card diagnostics</summary>
        <p>{report.summary}</p><small>{report.card_path}</small>
        {#each issues as issue}<p><b>{issue.title}</b><br/>{issue.detail}</p>{/each}
        {#each report.id0_folders as folder}<small>{folder.id0} · {formatBytes(folder.size_bytes)}</small>{/each}
        {#each report.legacy_clutter as file}<small>{file.rel_path} · {formatBytes(file.size_bytes)} · {file.reason}</small>{/each}
        {#if report.is_3ds_card}
          <p>System backup · {report.has_nand_backup?'Found':'Not found'}</p>
          <p>HOME Menu · {report.installed_modern_titles.join(', ')||'No recognized apps'}</p>
          <p>Homebrew folder · {report.homebrew_apps.map(app=>app.name).join(', ')||'No apps found'}</p>
        {/if}
      </details>
      {#if repeat || isDsFlashcartTarget(report.target)}
        <details>
          <summary>Advanced</summary>
          {#if repeat}
            <p>An extra data folder alone does not mean migration is needed. Only revisit this if your games are still missing after moving to SysNAND.</p>
            <Button disabled={busy} onclick={()=>{if(repeat){close();onPlan(repeat);}}}>Review EmuNAND migration</Button>
          {/if}
          {#if isDsFlashcartTarget(report.target)}
            <p>Only change the model if the physical label differs from the detected flashcart.</p>
            <Button disabled={busy} onclick={()=>changing=true}>Check flashcart model</Button>
            {#if targetOverride}<Button disabled={busy} onclick={()=>change(null)}>Use detected model</Button>{/if}
          {/if}
        </details>
      {/if}
    </div>
  {/if}
</Modal>
<style>
  .tools,.line,.actions {display:flex;align-items:center;gap:12px;justify-content:space-between}
  .tools {width:100%;margin-bottom:20px;padding:14px 16px;cursor:pointer;border:1px solid var(--rule);border-radius:12px;background:var(--rail);color:inherit;text-align:left;font:inherit;font-size:15px}
  .tools:hover {border-color:var(--accent)}
  .tools span {flex:1}
  small {display:block;font-size:13px;font-weight:400;margin-top:3px;color:var(--text-muted);overflow-wrap:anywhere}
  .stack {display:grid;gap:14px;font-size:14px;line-height:1.45;overflow-wrap:anywhere}
  .line,details {padding-bottom:12px;border-bottom:1px solid var(--rule)}
  .actions {margin-top:12px;justify-content:flex-end}
  summary {cursor:pointer;font-weight:600}
</style>
