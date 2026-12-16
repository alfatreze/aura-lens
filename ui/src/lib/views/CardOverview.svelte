<script lang="ts">
  import { inspectProfiles, revealInFinder } from '../api';
  import { displayItems } from '../library';
  import { readPhoto, readSet } from '../players';
  import { formatBytes, type CardReport, type CardInventory, type ProfilesInventory } from '../types';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';
  import PlayerFace from '../ui/PlayerFace.svelte';
  import DisplayCover from '../ui/DisplayCover.svelte';
  import Button from '../ui/Button.svelte';
  type Page = 'browse' | 'profiles' | 'software' | 'files' | 'switcher';
  let { report, inventory, error, onOpen, onRefresh, onBackup, scope } : {
    report: CardReport; inventory:CardInventory|null; error:string|null; scope:string;
    onOpen:(page:Page, target?:string)=>void; onRefresh:()=>void; onBackup:()=>void;
  } = $props();

  let profiles = $state<ProfilesInventory|null>(null);
  let profileError = $state(false);
  let review = $state('');
  let revealError = $state('');
  const items = $derived(displayItems(inventory));
  const games = $derived(items.filter(i => i.group === 'games'));
  const apps = $derived(items.filter(i => i.group === 'homebrew'));
  const featured = $derived([...games, ...apps, ...items.filter(i => i.group === 'other')].slice(0,6));
  const software = $derived([
    report.has_boot_firm && (report.cfw === 'luma3ds' || report.has_luma_config) ? 'Luma3DS' + (report.luma_version ? ' ' + report.luma_version : '') : '',
    report.has_godmode9 ? 'GodMode9' + (report.godmode9_version ? ' ' + report.godmode9_version : '') : '',
    report.has_aura_cia_installed || report.has_aura_3dsx ? 'Aura' : '',
    ...report.detected_kernels,
  ].filter(Boolean));
  $effect(() => {
    const path = report.card_path;
    let cancelled = false;
    inspectProfiles(path).then(data => { if (!cancelled) profiles = data; })
      .catch(() => { if (!cancelled) profileError = true; });
    return () => {cancelled = true;};
  });
  function issue(warning: string) {
    if (/ID0|pre-migration/.test(warning)) return {
      title: report.likely_emunand_migrated ? 'An older 3DS data folder may still be on this card' : 'Multiple 3DS data folders found',
      body: 'Compare their sizes before making changes. Both folders can contain saves.',
      action: 'Compare folders', kind: 'folders',
    };
    if (warning.includes('sysUpdater')) return { title:'Legacy firmware tools found', body:'Do not run the old updater on your 3DS.',action:'Review tools',kind:'tools' };
    if (warning.includes('Autoboot')) return { title:'Luma starts in EmuNAND',body:'Check the startup setting if you expected SysNAND.',action:'Check setting',kind:'settings' };
    if (warning.includes('arm9loaderhax')) return {title:'Check how the console starts',body:'Two older startup methods were detected.',action:'View steps',kind:'boot'};
    return {title:'Card needs attention',body:warning,action:'Review software',kind:'software'};
  }
  async function reveal(rel:string) {
    revealError='';
    try { await revealInFinder(report.card_path + '/' + rel); } catch (e) { revealError=String(e); }
  }
</script>

<div class="overview view-enter">
  {#each report.warnings as warning}
    {@const alert = issue(warning)}
    <div class="alert">
      <Icon name="warning" size={19}/>
      <div><strong>{alert.title}</strong><p>{alert.body}</p></div>
      <button onclick={() => {revealError=''; if (alert.kind==='software') onOpen('software'); else review=alert.kind;}}>{alert.action}<Icon name="chevron-right" size={14}/></button>
    </div>
  {/each}
  {#if profiles && (profiles.pendingSwapJournal || profiles.quarantinedSaves.length)}
    <div class="alert"><Icon name="warning"/><div><strong>{profiles.pendingSwapJournal ? 'A save transfer was interrupted' : 'Recovered saves need a player'}</strong></div>
      <button onclick={() => onOpen('profiles')}>Review saves <Icon name="chevron-right"/></button>
    </div>
  {/if}
  {#if error}
    <div class="alert"><div>{error}</div><button onclick={onRefresh}>Try again</button></div>
  {:else if !inventory}
    <div class="loading" role="status">Reading games and apps…</div>
  {:else}
    <section>
      <div class="row"><h2>On this card</h2><button class="link" onclick={() => onOpen('browse')}>Open library <Icon name="arrow-right"/></button></div>
      <p class="counts">{games.length} {games.length === 1 ? 'game' : 'games'} · {apps.length} homebrew {apps.length === 1 ? 'app' : 'apps'}{#if items.length > games.length + apps.length} · {items.length - games.length - apps.length} other {items.length - games.length - apps.length === 1 ? 'item' : 'items'}{/if}</p>
      {#if featured.length}
        <div class="strip">
          {#each featured as item (item.path)}
            <button class="book" title={item.name} onclick={() => onOpen('browse', item.path)}>
              <span class="art"><DisplayCover {item}/></span>
              <strong>{item.name}</strong>
              <small>{item.caption}</small>
            </button>
          {/each}
        </div>
      {:else}<p>No games or apps found. You can review setup options in Software.</p>{/if}
      {#if inventory.truncated}<p>Scan limit reached. Counts include only the files Lens could read.</p>{/if}
    </section>
  {/if}
  <div class="lower">
    <button class="panel" onclick={() => onOpen('profiles')}>
      <span class="row"><strong>Players &amp; saves</strong><Icon name="chevron-right"/></span>
      {#if profiles}
        <span class="faces">
          {#each profiles.items.slice(0,5) as item}
            <PlayerFace id={item.profile.avatarId} set={readSet(scope,item.profile.uid8)} photo={readPhoto(scope,item.profile.uid8)} size={40}/>
          {/each}
          {#if profiles.items.length > 5}+{profiles.items.length-5}{/if}
        </span>
        <span class="muted">{profiles.items.length} {profiles.items.length === 1 ? 'player' : 'players'} · {profiles.items.find(i => i.profile.uid8 === profiles?.manifest.activeUid)?.profile.displayName ?? 'No player'} active</span>
      {:else}<span>{profileError ? 'Check profiles on this card' : 'Reading players…'}</span>{/if}
    </button>
    <button class="panel" onclick={() => onOpen('software')}>
      <span class="row"><strong>System software</strong><Icon name="chevron-right"/></span>
      <span class="apps">{#each software as tool}<span><Icon name="check-circle" size={15}/>{tool}</span>{:else}Check compatible software for this card.{/each}</span>
    </button>
  </div>
</div>

<Modal open={!!review} title={review === 'folders' ? 'Nintendo 3DS data folders' : 'Review card alert'} onclose={() => review = ''}>
  {#if review === 'folders'}
    <p>These folders can belong to different consoles or to an earlier setup. Size alone cannot tell you which one is active. Keep both until you have a backup and have checked your games and saves on the console.</p>
    {#each report.id0_folders as folder}
      <div class="folder"><Icon name="folder"/><div><strong>{formatBytes(folder.size_bytes)}</strong><small class="mono">{folder.id0}</small></div>
        <Button onclick={() => reveal('Nintendo 3DS/' + folder.id0)}>Show in Finder</Button></div>
    {/each}
    <div class="actions"><Button variant="primary" onclick={() => {review='';onBackup();}}>Back up card</Button></div>
  {:else if review === 'tools'}
    <p>These older firmware tools may damage a modern installation. Leave them unopened and back up your card before changing files.</p>
    {#each report.homebrew_apps.filter(app => /sysupdater/i.test(app.name)) as app}
      <div class="folder"><div>{app.name}</div><Button onclick={() => reveal(app.rel_path)}>Show in Finder</Button></div>
    {:else}<Button onclick={() => reveal('3ds')}>Show homebrew folder</Button>{/each}
  {:else if review === 'settings'}
    <p>Check whether System Settings shows Emu or Sys. If you rely on EmuNAND, keep your current setting. You can inspect Luma’s configuration in Files &amp; settings.</p>
    <Button onclick={() => onOpen('files')}>Open Files &amp; settings</Button>
  {:else if review === 'boot'}
    <p>Shut down the 3DS. With the SD card removed, power on and note whether the HOME Menu appears. Turn the console off before reinserting the card.</p>
    <Button onclick={() => onOpen('software')}>Review setup options</Button>
  {/if}
  {#if revealError}<p class="notice danger">{revealError}</p>{/if}
</Modal>
<style>
  .overview {display:grid;gap:24px}
  button {background:none;border:0;color:inherit;padding:0;cursor:pointer;font:inherit;text-align:left}
  button:focus-visible {outline:2px solid var(--accent);outline-offset:3px}
  .row,.alert,.alert button,.link,.folder,.faces,.apps span,.actions {display:flex;align-items:center;gap:10px}
  .row {justify-content:space-between}
  h2 {margin:0;font-size:21px;letter-spacing:-.03em}
  .counts {color:var(--note);font-size:14px;margin:3px 0 15px}
  .link {font-size:14px;font-weight:600;color:var(--accent)}
  .link:hover,.alert button:hover {text-decoration:underline}
  .alert {background:var(--warn-bg);color:var(--warn-text);padding:13px 16px;gap:14px;border-radius:12px;font-size:14px}
  .alert div,.folder div {flex:1;min-width:0;overflow-wrap:anywhere}
  .alert p {margin:2px 0 0;font-size:13px}
  .alert button {flex-shrink:0;font-weight:650;gap:4px;padding-block:8px}
  .strip {display:grid;grid-template-columns:repeat(6,minmax(0,1fr));align-items:start;gap:15px}
  .art {display:block;aspect-ratio:1;border-radius:8px;box-shadow:0 1px 3px #12232120,0 0 0 1px #1923210a}
  .book:hover .art {outline:2px solid var(--accent);outline-offset:2px}
  .book strong {display:-webkit-box;line-clamp:2;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;font-size:13px;line-height:1.28;margin-top:8px;overflow-wrap:anywhere}
  small {display:block;margin-top:4px;color:var(--note);font:500 11px ui-monospace,Menlo,monospace;overflow-wrap:anywhere}
  .lower {display:grid;grid-template-columns:1fr 1fr;gap:16px}
  .panel {background:color-mix(in srgb,var(--rail) 67%,var(--paper));border:1px solid transparent;border-radius:14px;padding:17px 19px;display:flex;flex-direction:column;gap:11px;font-size:14px;min-width:0}
  .panel:hover {border-color:var(--accent)}
  .panel .row {width:100%;font-size:16px}
  .apps {display:grid;gap:6px}
  .apps span {gap:7px;overflow-wrap:anywhere}
  .folder {padding:14px 0;border-bottom:1px solid var(--rule)}
  .faces {flex-wrap:wrap;gap:5px}
  .actions {justify-content:flex-end;margin-top:16px}
  .loading {padding:42px 0;color:var(--note)}
  @media(max-width:1000px){.strip{grid-template-columns:repeat(5,minmax(0,1fr))}.book:nth-child(6){display:none}.overview{gap:16px}}
</style>
