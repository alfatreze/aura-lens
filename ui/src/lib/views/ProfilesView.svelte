<script lang="ts">
  import ProfileSync from './ProfileSync.svelte';
  import {combine,linkFor,unlink,renameLink} from '../profileSync';
  import type {VolumeInfo} from '../types';
  import {invoke} from '../api';
  import type {Save} from '../consoleSaves';
  import { onDestroy } from 'svelte';
  import type { Snippet } from 'svelte';
  import { face } from '../portableIdentity';
  import { titleId, playStats, duration, portraitSets, writeSet, writePhoto, thumbnail, playerTitles, separateSaves } from '../players';
  import { displayItems, type LibraryItem } from '../library';
  import type { CardInventory } from '../types';
  import CopySave from '../ui/CopySave.svelte';
  import SaveHistory from './SaveHistory.svelte';
  import ConsoleSaves from './ConsoleSaves.svelte';
  import PlayerFace from '../ui/PlayerFace.svelte';
  import DisplayCover from '../ui/DisplayCover.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    revealInFinder,
    createProfile,
    deleteProfile,
    getActiveVolumeJob,
    inspectProfiles,
    transferProfileDsSave,
    updateProfile,
  } from '../api';
  import {
    formatBytes,
    type ActiveVolumeJobInfo,
    type ProfilesInventory,
    type QuarantinedSaveEntry,
    type RgbColorDoc,

    type UserProfile,
  } from '../types';

  interface Props {
    volumes?:VolumeInfo[];
    consoleCard:boolean;
    cardPath: string;
    card: CardInventory | null;
    scope: string;
    busy?: boolean;
    error: string | null;
    loadingCard: boolean;
    archive: Snippet<[Set<string>]>;
    onChanged?: () => void;
  }

  let { volumes=[], consoleCard, cardPath, card, scope, archive, busy = $bindable(false), error, loadingCard, onChanged }: Props = $props();

  const AVATAR_SWATCHES: Array<{ id: number; rgb: RgbColorDoc; label: string }> = [
    { id: 0, rgb: { r: 255, g: 141, b: 184 }, label: 'Sakura Rose' },
    { id: 1, rgb: { r: 108, g: 184, b: 255 }, label: 'Sky Blue' },
    { id: 2, rgb: { r: 110, g: 227, b: 174 }, label: 'Mint Jade' },
    { id: 3, rgb: { r: 255, g: 197, b: 107 }, label: 'Honey Gold' },
    { id: 4, rgb: { r: 184, g: 146, b: 255 }, label: 'Lavender' },
    { id: 5, rgb: { r: 255, g: 123, b: 142 }, label: 'Coral' },
    { id: 6, rgb: { r: 99, g: 220, b: 232 }, label: 'Aqua' },
    { id: 7, rgb: { r: 155, g: 229, b: 100 }, label: 'Matcha' },
    { id: 8, rgb: { r: 255, g: 165, b: 99 }, label: 'Peach' },
    { id: 9, rgb: { r: 240, g: 130, b: 215 }, label: 'Orchid' },
    { id: 10, rgb: { r: 132, g: 168, b: 255 }, label: 'Periwinkle' },
    { id: 11, rgb: { r: 245, g: 214, b: 118 }, label: 'Lemon' },
  ];

  const THEMES = [
    { id: 'sakura', label: 'Sakura Twilight' },
    { id: 'sakura-light', label: 'Sakura Blossom (Light)' },
    { id: 'midnight-ocean', label: 'Midnight Ocean' },
    { id: 'matcha-cream', label: 'Matcha Cream (Light)' },
    { id: 'cyber-berry', label: 'Cyber Berry' },
    { id: 'sunset-peach', label: 'Sunset Peach (Light)' },
    { id: 'lavender-mist', label: 'Lavender Mist' },
    { id: 'forest-moss', label: 'Forest Moss' },
    { id: 'porcelain-mono', label: 'Porcelain Mono (Light)' },
    { id: 'oled-pitch', label: 'OLED Pitch' },
  ];

  const BACKDROP_FX = [
    { id: 'prism-rays', label: 'Prism Rays' },
    { id: 'sakura-drift', label: 'Sakura Drift' },
    { id: 'silk-wave', label: 'Silk Wave' },
    { id: 'starfield-glint', label: 'Starfield Glint' },
    { id: 'none', label: 'None (Static)' },
  ];

  const PIN_BUTTONS = ['U', 'D', 'L', 'R', 'A', 'B', 'X', 'Y'] as const;

  let inventory = $state<ProfilesInventory | null>(null);
  let loading = $state(false);

  let unresolvedJob = $state<ActiveVolumeJobInfo | null>(null);
  let errorMsg = $state<string | null>(null);
  let successMsg = $state<string | null>(null);
  let pollTimer: ReturnType<typeof setInterval> | null = null;


  let draft = $state<UserProfile | null>(null);
  let pickedSet = $state('pixel');
  let browsingSet = $state(0);
  let photo = $state('');
  let decoding = $state(false);
  let photoInput = $state<HTMLInputElement>();
  let selectedUid = $state('');
  let transferOpen = $state(false);
  let pictureRevision = $state(0);
  const items = $derived(displayItems(card));
  const dsGames = $derived(items.filter(i=>i.kind==='game' && i.platform==='NDS'));
  const selected = $derived(inventory?.items.find(i => i.profile.uid8 === selectedUid) ??
    inventory?.items.find(i => i.profile.uid8 === inventory?.manifest.activeUid) ?? inventory?.items[0]);
  let linkedRevision=$state(0);
  let thisCardOnly=$state(false);
  const link=$derived.by(()=>{void linkedRevision;return selected?linkFor(scope,selected.profile.uid8,selected.profile.displayName):undefined});
  const stats = $derived(playStats(selected&&link&&!thisCardOnly?{...selected,
    minutes_only:selected.minutes_only||link.player.minutes_only,
    playtime:combine(selected.playtime??[],link.player.playtime,items,link.aliases)}:selected,items));
  function refreshLinked(){linkedRevision++;pictureRevision++;thisCardOnly=false;void reloadProfiles();onChanged?.()}

  const saves = $derived(separateSaves(card, inventory, items));
  const ds = $derived(saves.byPlayer.get(selected?.profile.uid8 ?? '') ?? []);
  const titles = $derived(selected && inventory ? playerTitles(selected,inventory) : []);
  const blocked = $derived(busy || loading || !!inventory?.pendingSwapJournal);
  const sheet = $derived(portraitSets[browsingSet]);
  const unmatched = $derived(inventory?.active3dsOwners.filter(row =>
    !inventory?.items.some(i => i.profile.uid8 === row.ownerUid)) ?? []);
  // Delete confirmation modal
  let confirmDeleteUid = $state<string | null>(null);

  // DS Save transfer form
  let txRomRelPath = $state('roms/nds/');
  let txGameCode = $state('');
  let txFromUid8 = $state('owner001');
  let txToUid8 = $state('');
  let txMoveFile = $state(false);
  let snapshot = $state('');
  let txName = $state('');
  let consoleFiles=$state<Save[]|null>(null);
  const linkedArchives=$derived.by(()=>{
    const linked=new Map<string,string>();
    for(const title of titles){
      if(!title.active || inventory?.active3dsOwners.filter(row=>titleId(row.titleIdHex)===title.id).length!==1)continue;
      const files=consoleFiles?.filter(f=>f.kind==='encrypted' && f.title_id===title.id);
      if(files?.length===1)linked.set(title.id,files[0].path);
    }
    return linked;
  });
  const backupPaths=$derived([...linkedArchives.values(),...ds.map(f=>f.path),...(selected?.ctr_3ds_title_ids??[]).map(id=>'_aura/p/'+selected!.profile.uid8+'/3ds/'+id)]);
  const liveUid=$derived(inventory?.active3dsOwners.find(a=>titleId(a.titleIdHex)===snapshot.toUpperCase())?.ownerUid);
  const eligible=$derived(inventory?.items.filter(i=>i.profile.uid8!==txFromUid8 && (!snapshot ||
    (liveUid && i.profile.uid8!==liveUid && !i.ctr_3ds_title_ids.some(id=>titleId(id)===snapshot.toUpperCase()))))??[]);
  async function sendSnapshot(){
    if(!snapshot||blocked||!eligible.some(i=>i.profile.uid8===txToUid8))return;
    busy=true;errorMsg=successMsg=null;
    try{
      await invoke('transfer_profile_snapshot',{cardPath,fromUid:txFromUid8,toUid:txToUid8,title:snapshot,moving:txMoveFile});
      transferOpen=false;
      successMsg=(txMoveFile?'Moved':'Copied')+' the verified snapshot to '+profileLabelForUid(txToUid8)+'. The live game is unchanged.';
      await reloadProfiles();onChanged?.();
    }catch(e){errorMsg=String(e)}
    finally{await releaseBusyOrTrackUnresolved()}
  }

  type SnapshotSummary = {sha256:string; totalBytes:number; fileCount:number};
  type RecoveryReview = {
    token:string; player:string; source:SnapshotSummary; previous:SnapshotSummary|null;
    resuming:boolean; backup:string|null;
  };
  let recovered=$state<QuarantinedSaveEntry|null>(null);
  let recipient=$state('');
  let recoveryReview=$state<RecoveryReview|null>(null);
  let recoveryError=$state('');
  let confirmedReplace=$state(false);
  let backupFolder=$state('');
  const matching=$derived(!!recoveryReview?.previous && recoveryReview.previous.sha256===recoveryReview.source.sha256);
  const conflict=$derived(!!recoveryReview?.previous && !matching);
  function openRecovery(entry:QuarantinedSaveEntry|null){
    recovered=entry;
    recipient='';
    recoveryReview=null;
    confirmedReplace=false;
    recoveryError='';
  }
  async function assignRecovered(){
    if(!recovered||!recipient||blocked||matching||conflict&&!confirmedReplace)return;
    const path=cardPath;
    const confirmation=recoveryReview ? {token:recoveryReview.token,replace_previous:confirmedReplace} : null;
    busy=true;
    recoveryError='';
    try{
      const data=await invoke<RecoveryReview>('resolve_quarantined_save',{
        cardPath:path,quarantineDirName:recovered.dirName,assignedUid:recipient,confirmation,
      });
      if(path!==cardPath)return;
      if(!confirmation){
        recoveryReview=data;
        return;
      }
      backupFolder=data.backup??'';
      selectedUid=recipient;
      openRecovery(null);
      successMsg='Snapshot saved for '+data.player+'. Open Aura on the 3DS to confirm the live save owner.';
      await reloadProfiles();
      onChanged?.();
    }catch(e){
      recoveryReview=null;
      confirmedReplace=false;
      recoveryError=String(e);
    }finally{
      if(path===cardPath)await releaseBusyOrTrackUnresolved();
    }
  }

  let lastCardPath = '';
  $effect(() => {
    const path = cardPath;
    if (path !== lastCardPath) {
      lastCardPath = path;
      backupFolder='';
      openRecovery(null);

      stopUnresolvedJobPolling();
      unresolvedJob = null;
      busy = false;
      void syncActiveVolumeJob(path);
      void reloadProfiles();
    }
  });

  onDestroy(() => {
    stopUnresolvedJobPolling();
  });

  function stopUnresolvedJobPolling() {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function startUnresolvedJobPolling(path: string) {
    if (pollTimer !== null) return;
    pollTimer = setInterval(() => {
      void (async () => {
        try {
          const active = await getActiveVolumeJob(path);
          if (path !== cardPath) {
            stopUnresolvedJobPolling();
            return;
          }
          if (active) {
            unresolvedJob = active;
            busy = true;
          } else {
            stopUnresolvedJobPolling();
            unresolvedJob = null;
            busy = false;
            await reloadProfiles();
            onChanged?.();
          }
        } catch {
          // Keep unresolved lock active if status check itself fails.
        }
      })();
    }, 1000);
  }

  async function syncActiveVolumeJob(path: string): Promise<ActiveVolumeJobInfo | null> {
    try {
      const active = await getActiveVolumeJob(path);
      if (path !== cardPath) return active;
      unresolvedJob = active;
      if (active) {
        busy = true;
        startUnresolvedJobPolling(path);
      } else {
        stopUnresolvedJobPolling();
      }
      return active;
    } catch {
      return null;
    }
  }

  async function releaseBusyOrTrackUnresolved() {
    const active = await syncActiveVolumeJob(cardPath);
    if (!active) {
      busy = false;
    }
  }

  function isPinValid(pin: string): boolean {
    return pin === '' || /^[UDLRABXY]{4}$/i.test(pin);
  }

  function appendPinButton(current: string, ch: string): string {
    if (current.length >= 4) return current;
    return (current + ch).toUpperCase();
  }

  function profileLabelForUid(uid: string): string {
    const found = inventory?.items.find((i) => i.profile.uid8 === uid);
    return found ? `${found.profile.displayName} (${found.profile.uid8})` : uid;
  }

  async function reloadProfiles() {
    loading = true;
    errorMsg = null;
    try {
      const inv = await inspectProfiles(cardPath);
      inventory = inv;
      if (inv.items.length >= 2) {
        if (!inv.items.some((i) => i.profile.uid8 === txFromUid8)) {
          txFromUid8 = inv.items[0].profile.uid8;
        }
        if (!txToUid8 || txToUid8 === txFromUid8 || !inv.items.some((i) => i.profile.uid8 === txToUid8)) {
          const alt = inv.items.find((i) => i.profile.uid8 !== txFromUid8);
          txToUid8 = alt ? alt.profile.uid8 : '';
        }
      }
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }


  function openEditor(profile?: UserProfile) {
    const index = profileCount % 12;
    draft = profile ? { ...profile, accentColor: { ...profile.accentColor } } : {
      uid8:'', displayName:'', avatarId:index, accentColor: AVATAR_SWATCHES[index].rgb,
      pinCombo:'', themeId:'sakura', backdropFxId:'prism-rays', languageOverride:-1,
      exitComboKeys:0x0b80, isOwner:false,
    };
    const picture = profile && face(scope,profile.uid8,inventory?.items.find(i=>i.profile.uid8===profile.uid8)?.portrait);
    pickedSet = picture?.set ?? 'pixel';
    browsingSet = portraitSets.findIndex(s => s.id === pickedSet);
    photo = picture?.photo ?? '';
    errorMsg = successMsg = null;
  }

  async function upload(input: HTMLInputElement) {
    const file = input.files?.[0];
    if (!file) return;
    decoding = true;
    errorMsg = null;
    try { photo = await thumbnail(file); }
    catch (e) { errorMsg = e instanceof Error ? e.message : String(e); }
    finally { input.value = ''; decoding = false; }
  }

  async function savePlayer() {
    if (!draft || blocked || decoding || !inventory) return;
    const name = draft.displayName.trim();
    if (!name) { errorMsg = 'Enter a player name.'; return; }
    if (!isPinValid(draft.pinCombo)) { errorMsg = 'Choose four buttons for the PIN or clear it.'; return; }
    busy = true;
    errorMsg = successMsg = null;
    const previous = inventory.items;
    const current = previous.find(i => i.profile.uid8 === draft?.uid8)?.profile;
    const payload = { ...draft, displayName:name, pinCombo:draft.pinCombo.toUpperCase() };
    if (current && current.avatarId !== payload.avatarId) payload.accentColor = AVATAR_SWATCHES[payload.avatarId].rgb;
    try {
      let uid = payload.uid8;
      if (!uid) {
        inventory = await createProfile(cardPath,name,payload.avatarId,payload.pinCombo,payload.themeId,payload.backdropFxId);
        const added = inventory.items.filter(i => !i.profile.isOwner && !previous.some(old => old.profile.uid8 === i.profile.uid8));
        uid = added.length === 1 ? added[0].profile.uid8 : '';
        onChanged?.();
      } else if (JSON.stringify(current) !== JSON.stringify(payload)) {
        inventory = await updateProfile(cardPath,payload);
        onChanged?.();
      }
      for (const item of inventory.items) {
        item.portrait ??= previous.find(i=>i.profile.uid8===item.profile.uid8 && i.profile.avatarId===item.profile.avatarId)?.portrait;
      }
      draft = null;
      selectedUid = uid;
      if (!uid) { errorMsg = 'Player created. Reopen the profile to choose a picture.'; return; }
      try {
        const storedName = inventory.items.find(i => i.profile.uid8 === uid)?.profile.displayName ?? name;
        if (current && current.displayName !== storedName) {
          renameLink(scope, uid, current.displayName, storedName);
          linkedRevision++;
        }
        const original = face(scope,uid,previous.find(i=>i.profile.uid8===uid)?.portrait);
        if (!current || original.photo !== photo || original.set !== pickedSet || current.avatarId !== payload.avatarId) {
          writePhoto(scope,uid,photo);
          writeSet(scope,uid,pickedSet,true);
        }
        successMsg = 'Saved ' + storedName + '’s profile.';
      } catch {
        errorMsg = 'Could not store the picture on this Mac. Check available storage and choose the picture again.';
      }
      pictureRevision++;
    } catch (e) { errorMsg = e instanceof Error ? e.message : String(e); }
    finally { await releaseBusyOrTrackUnresolved(); }
  }

  function startTransfer(game?: LibraryItem, stored='') {
    if (!inventory || !selected || blocked) return;
    txFromUid8 = selected.profile.uid8;
    snapshot=stored;
    txName=game?.name||stored;
    txToUid8=eligible[0]?.profile.uid8??'';
    txRomRelPath = game?.path ?? '';
    txGameCode = game?.code ?? '';
    txMoveFile = false;
    errorMsg = successMsg = null;
    transferOpen = true;
  }

  async function handleConfirmDelete() {
    if (!confirmDeleteUid) return;
    if (unresolvedJob) {
      errorMsg = `Waiting for active SD operation (${unresolvedJob.operation}) to finish before deleting a profile.`;
      return;
    }
    const uid = confirmDeleteUid;
    busy = true;
    errorMsg = null;
    successMsg = null;
    try {
      const prior = inventory?.items;
      inventory = await deleteProfile(cardPath, uid);
      for (const item of inventory.items) item.portrait ??= prior?.find(i=>i.profile.uid8===item.profile.uid8)?.portrait;
      confirmDeleteUid = null;
      selectedUid = '';
      try { unlink(scope,uid); writePhoto(scope,uid,''); writeSet(scope,uid,'pixel'); }
      catch { errorMsg = 'Could not remove the local portrait.'; }
      successMsg = `Deleted profile ${uid} and quarantined its profile folder.`;
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  async function handleTransferSave() {
    if (blocked) return;
    const cleanRom = txRomRelPath
      .trim()
      .replace(/^(?:sdmc:|sd:|fat:)/i, '')
      .replace(/\\+/g, '/')
      .replace(/\/+/g, '/')
      .replace(/^\/+/, '')
      .replace(/\/+$/, '');
    const cleanCode = txGameCode
      .trim()
      .replace(/^(?:NTR|TWL|CTR|KTR)-/i, '')
      .toUpperCase();
    if (!cleanRom || cleanRom.split('/').some((seg) => !seg || seg === '.' || seg === '..')) {
      errorMsg = 'Enter a valid relative ROM path on the SD card (e.g. roms/nds/Mario Kart DS.nds).';
      return;
    }
    if (!/^[A-Z0-9]{4}$/.test(cleanCode)) {
      errorMsg = 'Enter the 4-character DS game code (e.g. AMCE or NTR-AMCE).';
      return;
    }
    if (!txFromUid8 || !txToUid8 || txFromUid8 === txToUid8) {
      errorMsg = 'Choose two different profiles for source and destination.';
      return;
    }

    busy = true;
    errorMsg = null;
    successMsg = null;

    try {
      const rep = await transferProfileDsSave(
        cardPath,
        cleanRom,
        cleanCode,
        txFromUid8,
        txToUid8,
        txMoveFile,
      );
      transferOpen = false;
      const archiveNote = rep.previous_dest_archived
        ? ` Previous destination archived at /${rep.previous_dest_archived}.`
        : '';
      successMsg = `${rep.moved ? 'Moved' : 'Copied'} DS save (${formatBytes(rep.bytes_transferred)}) to /${rep.dest_rel_path} (SHA-256 verified).${archiveNote}`;
      await reloadProfiles();
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  const profileCount = $derived(inventory?.items.length ?? 0);
  const canCreateMore = $derived(profileCount < 8);
  const deleteTargetItem = $derived(
    inventory?.items.find((i) => i.profile.uid8 === confirmDeleteUid) ?? null,
  );
</script>

<div class="players view-enter">
  <header class="row">
    <div><h2>Profiles</h2><p>Select a player to see their saves. Switch players on the console.</p></div>
    <div class="row"><ProfileSync {volumes} path={cardPath} {consoleCard} uid={selected?.profile.uid8} bind:busy disabled={blocked||!inventory} onChanged={refreshLinked}/>
    <Button variant="primary" disabled={!canCreateMore || blocked || !inventory} onclick={() => openEditor()}>
      {canCreateMore ? 'New player' : '8 players maximum'}
    </Button></div>
  </header>
  {#if unresolvedJob}<div class="notice warn" role="status">Waiting for {unresolvedJob.operation} to finish. Keep the card connected.</div>{/if}
  {#if successMsg}<div class="notice success" role="status">{successMsg}</div>{/if}
  {#if errorMsg && !draft && !confirmDeleteUid && !transferOpen}
    <div class="notice danger" role="alert">{errorMsg}
      {#if !inventory}<Button onclick={reloadProfiles}>Try again</Button>{/if}
    </div>
  {/if}
  {#if consoleCard}<ConsoleSaves bind:saves={consoleFiles} {cardPath} {items} profiles={inventory} bind:busy disabled={blocked}/>{/if}
  {#if loading && !inventory}<div class="row"><Spinner/>Reading players…</div>{/if}
  {#if inventory}
    {#if inventory.pendingSwapJournal}
      {@const journal = inventory.pendingSwapJournal}
      <div class="notice warn"><strong>Finish the interrupted save switch on the 3DS</strong>
        <p>{journal.titleIdHex} · {journal.state} · {profileLabelForUid(journal.fromUid)} → {profileLabelForUid(journal.toUid)}</p>
        Safely eject the card and launch Aura on the console before editing players or transferring saves.</div>
    {/if}
    {#each inventory.warnings as warning}<div class="notice warn">{warning}</div>{/each}
    {#if inventory.quarantinedSaves.length}
      <section>
        <h3>Recovered saves</h3>
        <p>Save a copy to a player’s snapshots here. Open Aura on the 3DS to confirm who owns the live game save.</p>
        {#if backupFolder}<Button size="sm" onclick={()=>revealInFinder(backupFolder).catch(e=>errorMsg=String(e))}>Show recovery backup on this Mac</Button>{/if}
        {#each inventory.quarantinedSaves as q}
          {@const queued = inventory.pendingQuarantineReconcile?.find(r => r.quarantineDir.replace(/^\/+/, '') === q.dirName || r.quarantineDir.replace(/^\/+/, '') === q.relPath)}
          <div class="row save">
            <div class="grow"><strong>{items.find(i => i.id === q.titleIdHex.toUpperCase())?.name ?? q.titleIdHex}</strong>
              <small>{q.timestamp} · {formatBytes(q.totalBytes)}</small><small>{q.relPath}</small></div>
            {#if queued}<small>Previous request for {profileLabelForUid(queued.assignedUid)} · Check on the 3DS</small>{/if}
            {#if consoleCard && inventory.manifest_exists && q.fileCount && q.totalBytes}
              <Button size="sm" disabled={blocked} onclick={()=>openRecovery(q)}>Assign snapshot</Button>
            {:else}<small>Review this save in Aura on the 3DS.</small>{/if}
          </div>
        {/each}
      </section>
    {/if}
    {#if !inventory.manifest_exists}<p>Aura uses a default owner until you save a profile on this card.</p>{/if}
    <div class="people">
      {#each inventory.items as item (item.profile.uid8)}
        {@const player = item.profile}
        <button class="person" aria-pressed={selected === item} onclick={() => {selectedUid = player.uid8;thisCardOnly=false}}>
          {#key pictureRevision}
            <PlayerFace id={player.avatarId} {...face(scope,player.uid8,item.portrait)} size={58}/>
          {/key}
          <span><strong>{player.displayName}</strong>
            <small>{player.isOwner ? 'Owner' : 'Player'}{inventory.manifest.activeUid === player.uid8 && inventory.manifest_exists ? ' · Active' : ''}</small>
          </span>
        </button>
      {/each}
    </div>
    {#if selected}
      <section>
        <div class="row">
          <h3 class="grow">{selected.profile.displayName}’s activity</h3>
          <Button disabled={blocked} onclick={() => openEditor(selected?.profile)}>Edit profile</Button>
        </div>
        {#key selected.profile.uid8}
          {#if link}
            <div class="row paired">
              <div class="grow"><strong>{thisCardOnly?'This card':'Aura + Aura Lite'}</strong>
                <small>Linked to {link.player.name} · Last synced {new Date(link.time).toLocaleString()}</small>
              </div>
              <Button size="sm" onclick={()=>thisCardOnly=!thisCardOnly}>{thisCardOnly?'Combined':'This card'}</Button>
              <Button size="sm" variant="ghost" onclick={()=>{unlink(scope,selected!.profile.uid8);linkedRevision++;thisCardOnly=false}}>Unlink</Button>
            </div>
          {/if}
          {#if stats.games.length}
            <div class="metrics">
              <div><small>Play time</small><strong>{duration(stats.minutes)}</strong></div>
              <div><small>Launches</small><strong>{stats.launches ?? '—'}</strong></div>
              <div><small>Titles played</small><strong>{stats.games.length}</strong></div>
            </div>
            <details open={stats.games.length <= 3}>
              <summary>{link&&!thisCardOnly?'Combined play history':'Play history in Aura'}</summary>
              {#each stats.games as row}
                <div class="row save">
                  <span class="cover">{#if row.game}<DisplayCover item={row.game}/>{:else}<Icon name="gamepad"/>{/if}</span>
                  <div class="grow"><strong>{row.label}</strong><small>{row.game?.caption || (row.label === row.id ? '' : row.id)}</small></div>
                  {#if stats.launches !== null}<span>{row.playCount} {row.playCount === 1 ? 'launch' : 'launches'}</span>{/if}
                  <strong class="status">{duration(row.playMinutes)}</strong>
                </div>
              {/each}
            </details>
            {#if !stats.minutes}<p>Aura has recorded launches but no play time yet.</p>{/if}
            {#if stats.launches === null}<p>This older history only records minutes played.</p>{/if}
          {:else}<p>No play history recorded by Aura for this profile yet.</p>{/if}
        {/key}
      </section>
      <section>
        <div class="row"><h3 class="grow">{selected.profile.displayName}’s saves</h3>
          {#if backupPaths.length>1}<CopySave source={{cardPath}} paths={backupPaths} encrypted={linkedArchives.size>0} bind:busy disabled={blocked||loadingCard} label={`Back up ${backupPaths.length} saves to Mac…`}/>{/if}
        </div>
        <details>
          <summary>How profile saves work</summary>
          <p>Back up to Mac keeps a separate copy. Copy gives another player their own progress. Move transfers the save after verification. The two profiles won’t sync.</p>
          <p>For DS games the owner’s save usually sits beside the game. Aura gives other players their own save files on this card.</p>
          {#if consoleCard}<p>3DS games have one live save per title. Start supported games through Aura so it can switch snapshots. Some titles share progress. A saved snapshot can be older than the live game.</p>
          <p>Profile backups include matched DS saves, stored snapshots and encrypted archives linked to this player. Use Browse saves to find unassigned files. For portable copies of recent progress, use Checkpoint on the 3DS. Encrypted archives depend on the original system.</p>{/if}
        </details>
        {#if loadingCard}<p role="status">Matching saves to games…</p>{/if}
        {#if error}<div class="notice warn">{error}<Button onclick={onChanged}>Try again</Button></div>{/if}
        {#if titles.length}<h4>Nintendo 3DS</h4>{/if}
        {#each titles as title}
          {@const item = items.find(i => i.id === title.id)}
          {@const livePath = linkedArchives.get(title.id)}
          {@const stored = selected.ctr_3ds_title_ids.find(id => titleId(id) === title.id)}
          <div class="row save">
            <span class="cover">{#if item}<DisplayCover {item}/>{:else}<Icon name="save"/>{/if}</span>
            <div class="grow"><strong>{item?.name ?? '3DS save'}</strong><small>{item?.caption || title.id}</small></div>
            <span class="status">{title.active ? title.copy ? 'Live + saved copy' : 'Live on console' : 'Saved copy'}</span>
            {#if stored}
              <CopySave source={{cardPath}} paths={['_aura/p/'+selected.profile.uid8+'/3ds/'+stored]} label="Back up snapshot…" bind:busy disabled={blocked}/>
              {#if stored.length===16 && profileCount>1}<Button disabled={blocked} onclick={()=>startTransfer(item,stored)}>Copy or move…</Button>{/if}
            {/if}
            {#if livePath}
              <CopySave source={{cardPath}} paths={[livePath]} encrypted label={stored?"Archive live save…":"Archive to Mac…"} bind:busy disabled={blocked}/>
            {/if}
          </div>
        {/each}
        {#if titles.length}<p>Archives are encrypted and tied to this console. Use Checkpoint on the 3DS for a portable backup. Only stored Aura snapshots can transfer between profiles.</p>{/if}
        {#if dsGames.length || ds.length || selected.nds_save_count}
          <div class="row"><h4 class="grow">Nintendo DS</h4>
            {#if dsGames.length}
              {#key JSON.stringify([cardPath, selected.profile.uid8])}
                <SaveHistory {cardPath} uid={selected.profile.uid8} player={selected.profile.displayName}
                  games={dsGames} initial={ds.find(f=>f.game)?.game?.path} bind:busy disabled={blocked||loadingCard}
                  onChanged={()=>{void reloadProfiles();onChanged?.()}}/>
              {/key}
            {/if}
          </div>
        {/if}
        {#each ds as file}
          <div class="row save">
            <span class="cover">{#if file.game}<DisplayCover item={file.game}/>{:else}<Icon name="save"/>{/if}</span>
            <div class="grow"><strong>{file.game?.name ?? file.path.split('/').pop()}</strong><small>{file.path}</small></div>
            <CopySave source={{cardPath}} paths={[file.path]} bind:busy disabled={blocked || loadingCard}/>
            {#if file.game && profileCount > 1}
              <Button disabled={blocked || loadingCard} onclick={() => startTransfer(file.game)}>Copy or move…</Button>
            {/if}
          </div>
        {/each}
        {#if selected.nds_save_count > ds.length && !loadingCard}<p>{selected.nds_save_count} DS files recorded in the profile. Some couldn’t be matched.</p>{/if}
        {#if selected.ctr_save_count}<p>{selected.ctr_save_count} additional CTR save files in this profile.</p>{/if}
        {#if !titles.length && !ds.length && !selected.nds_save_count && !selected.ctr_save_count && !loadingCard && !error}
          <div class="empty"><Icon name="save"/>No saves linked to this player yet.</div>
        {/if}
        {#if profileCount > 1 && (ds.length || selected.nds_save_count || items.some(i => i.platform === 'NDS'))}
          <Button variant="ghost" size="sm" disabled={blocked || loadingCard} onclick={() => startTransfer()}>Transfer a DS save by path…</Button>
        {/if}
      </section>
    {/if}
    {#each unmatched as owner}<p>No matching player for 3DS save {owner.titleIdHex}. Check ownership in Aura on your console.</p>{/each}
  {/if}
  <details class="archive">
    <summary>Card backups &amp; other save files</summary>
    {@render archive(saves.paired)}
  </details>
</div>

<Modal open={!!draft} locked={busy || decoding} title={draft?.uid8 ? 'Edit profile' : 'New player'} onclose={() => draft = null}>
  {#if draft}
    <div class="editor">
      <div class="row identity">
        <PlayerFace id={draft.avatarId} set={pickedSet} {photo} size={86}/>
        <label class="grow">Player name<input maxlength="24" placeholder="Enter a name" bind:value={draft.displayName}/>{#if new TextEncoder().encode(draft.displayName.trim()).length > 24}<small>The card stores the first 24 bytes of this name. Shorten it to keep the full spelling.</small>{/if}</label>
        <input hidden type="file" accept="image/png,image/jpeg,image/webp" bind:this={photoInput} onchange={event => upload(event.currentTarget)}/>
        <Button disabled={decoding || busy} onclick={() => photoInput?.click()}>{photo ? 'Change photo…' : 'Upload photo…'}</Button>
      </div>
      <section class="chooser">
        <div class="row">
          <div class="grow"><strong>Profile picture</strong><small>Set {browsingSet + 1} of {portraitSets.length}</small></div>
          <button class="arrow" aria-label="Previous picture set" onclick={() => browsingSet = (browsingSet + portraitSets.length - 1) % portraitSets.length}>‹</button>
          <select aria-label="Picture set" bind:value={browsingSet}>
            {#each portraitSets as collection, index}<option value={index}>{collection.name}</option>{/each}
          </select>
          <button class="arrow" aria-label="Next picture set" onclick={() => browsingSet = (browsingSet + 1) % portraitSets.length}>›</button>
        </div>
        <div class="grid" role="group" aria-label={sheet.name}>
          {#each sheet.labels as label, id}
            <button class="choice" title={label} aria-label={label} aria-pressed={!photo && pickedSet === sheet.id && id === draft.avatarId}
              disabled={busy || decoding} onclick={() => { if (draft) draft.avatarId = id; pickedSet = sheet.id; photo = ''; errorMsg = null; }}>
              <PlayerFace {id} set={sheet.id} size={68}/>
            </button>
          {/each}
        </div>
        <p>This picture stays on this Mac until you choose to copy it in Profile Sync. The card stores your avatar slot and colour.</p>
      </section>
      <details>
        <summary>Console theme &amp; button PIN</summary>
        <div class="row">
          <label class="grow">Theme<select bind:value={draft.themeId}>
            {#each THEMES as theme}<option value={theme.id}>{theme.label}</option>{/each}
          </select></label>
          <label class="grow">Backdrop<select bind:value={draft.backdropFxId}>
            {#each BACKDROP_FX as fx}<option value={fx.id}>{fx.label}</option>{/each}
          </select></label>
        </div>
        <div class="row pin">
          <label>Button PIN<input type="password" autocomplete="off" placeholder="Optional" maxlength="4" bind:value={draft.pinCombo}/></label>
          {#each PIN_BUTTONS as key}
            <Button size="xs" disabled={draft.pinCombo.length >= 4} onclick={() => { if (draft) draft.pinCombo = appendPinButton(draft.pinCombo,key); }}>{key}</Button>
          {/each}
          <Button variant="ghost" onclick={() => { if (draft) draft.pinCombo = ''; }}>Clear</Button>
        </div>
        <p>Use four buttons or leave blank. U, D, L and R are directions.</p>
      </details>
      {#if errorMsg}<div class="notice danger" role="alert">{errorMsg}</div>{/if}
      <footer class="row">
        {#if draft.uid8 && !draft.isOwner}
          <Button variant="danger" disabled={busy || decoding} onclick={() => { confirmDeleteUid = draft!.uid8; draft = null; errorMsg = null; }}>Delete player…</Button>
        {/if}
        <span class="grow"></span>
        <Button disabled={busy || decoding} onclick={() => draft = null}>Cancel</Button>
        <Button variant="primary" disabled={blocked || decoding || !draft.displayName.trim()} loading={busy} onclick={savePlayer}>
          {draft.uid8 ? 'Save changes' : 'Create player'}
        </Button>
      </footer>
    </div>
  {/if}
</Modal>

<Modal open={transferOpen} locked={busy} title={snapshot?"Transfer 3DS snapshot":"Transfer DS save"} onclose={() => transferOpen = false}>
  {#if transferOpen && inventory}
    <div class="editor">
      <div class="row">
        <label class="grow">From<input disabled value={selected?.profile.displayName}/></label>
        <label class="grow">To<select bind:value={txToUid8}>
          {#each eligible as i}<option value={i.profile.uid8}>{i.profile.displayName}</option>{/each}
        </select></label>
      </div>
      {#if txName}<strong>{txName}</strong>{/if}
      {#if snapshot}
        <p>Only the stored snapshot will be transferred. It may be older than the live save. The live game stays on the console.</p>
        {#if !eligible.length}<p class="notice warn">No empty profile slot available. Check who owns the live save in Aura. Existing 3DS saves cannot be overwritten here.</p>{/if}
      {:else}
      <details open={!txName}><summary>Game details</summary>
      <label>DS game path on this card<input placeholder="Games/MyGame.nds" bind:value={txRomRelPath}/></label>
      <label>Game code<input placeholder="AMCE" maxlength="8" bind:value={txGameCode}/></label>
      </details>
      {/if}
      <label class="check"><input type="radio" bind:group={txMoveFile} value={false}/> Copy · Keep the original with this player</label>
      <label class="check"><input type="radio" bind:group={txMoveFile} value={true} disabled={!!snapshot&&liveUid===txFromUid8}/> Move · Remove from the source profile after verification</label>
      {#if snapshot}
        <p>{liveUid===txFromUid8?'The current live player’s snapshot can only be copied.':'A move retains an archived copy on the card.'}</p>
      {:else}
      <p>Lens archives any different save the receiving player already has before replacing it.</p>
      {/if}
      {#if errorMsg}<div class="notice danger" role="alert">{errorMsg}</div>{/if}
      <footer class="row"><span class="grow"></span><Button disabled={busy} onclick={() => transferOpen = false}>Cancel</Button>
        <Button variant={txMoveFile ? 'danger' : 'primary'} disabled={blocked || (!snapshot&&(!txRomRelPath||!txGameCode)) || !txToUid8} onclick={snapshot?sendSnapshot:handleTransferSave}>{txMoveFile ? 'Move save' : 'Copy save'}</Button>
      </footer>
    </div>
  {/if}
</Modal>

<Modal open={!!recovered} locked={busy} title="Assign a recovered snapshot" onclose={()=>openRecovery(null)}>
  {#if inventory && recovered}
    <div class="editor">
      <div>
        <strong>{items.find(i=>i.id===recovered?.titleIdHex.toUpperCase())?.name ?? recovered.titleIdHex}</strong>
        <p>{recovered.timestamp} · {formatBytes(recovered.totalBytes)} · {recovered.fileCount} files</p>
      </div>
      {#if recoveryReview}
        <p>Player · <strong>{recoveryReview.player}</strong></p>
        {#if recoveryReview.resuming}<div class="notice warn">An earlier copy stopped before completion. Lens checked the backup and will resume from the last verified step. Finish before using this card on the 3DS.</div>{/if}
        {#if matching}
          <div class="notice success">This player already has the same snapshot. No changes are needed.</div>
        {:else if recoveryReview.previous}
          <div class="notice warn"><strong>This player already has a different snapshot</strong>
            <p>Current · {formatBytes(recoveryReview.previous.totalBytes)} · {recoveryReview.previous.sha256.slice(0,10)}</p>
            <p>Recovered · {formatBytes(recoveryReview.source.totalBytes)} · {recoveryReview.source.sha256.slice(0,10)}</p>
          </div>
          <label class="row"><input type="checkbox" disabled={busy} bind:checked={confirmedReplace}/>
            Archive the current snapshot on this card and replace it with the recovered copy.</label>
        {/if}
        {#if !matching}<p>Lens verifies a backup on this Mac before changing the card. Both versions are preserved when replacing a snapshot.</p>{/if}
      {:else}
        <label>Save to player
          <select disabled={busy} bind:value={recipient}>
            <option value="">Choose a player</option>
            {#each inventory.items as item}<option value={item.profile.uid8}>{item.profile.displayName}</option>{/each}
          </select>
        </label>
      {/if}
      <p>The recovered original stays on the card. Only Aura on the 3DS can verify and assign the live save.</p>
      {#if recoveryError}<div class="notice danger" role="alert">{recoveryError}</div>{/if}
      <footer class="row">
        <Button disabled={busy} onclick={()=>openRecovery(null)}>{matching?'Done':recoveryReview?.resuming?'Close for now':conflict?'Keep current':'Cancel'}</Button>
        <span class="grow"></span>
        {#if recoveryReview && !recoveryReview.resuming}<Button disabled={busy} variant="ghost" onclick={()=>openRecovery(recovered)}>Change player</Button>{/if}
        {#if !matching}<Button variant="primary" disabled={blocked || !recipient || conflict&&!confirmedReplace} loading={busy} onclick={assignRecovered}>
          {recoveryReview?.resuming?'Resume assignment':recoveryReview?'Save snapshot':'Review snapshot'}</Button>{/if}
      </footer>
    </div>
  {/if}
</Modal>

<Modal open={!!confirmDeleteUid} locked={busy} title="Delete player?" onclose={() => confirmDeleteUid = null}>
  {#if deleteTargetItem}
    <div class="editor">
      <p>Remove <strong>{deleteTargetItem.profile.displayName}</strong> from this card? Aura moves their profile folder into quarantine. Their local picture will be removed from this Mac.</p>
      {#if errorMsg}<div class="notice danger" role="alert">{errorMsg}</div>{/if}
      <footer class="row"><span class="grow"></span><Button disabled={busy} onclick={() => confirmDeleteUid = null}>Cancel</Button>
        <Button variant="danger" disabled={blocked || deleteTargetItem.profile.isOwner} onclick={handleConfirmDelete}>Delete player</Button>
      </footer>
    </div>
  {/if}
</Modal>
<style>
  .metrics {display:grid;grid-template-columns:repeat(3,1fr);margin:12px 0 2px;padding:14px 0;background:color-mix(in srgb,var(--accent) 6%,var(--paper));border-radius:14px}
  .metrics div {padding:0 20px;border-left:1px solid var(--rule)}
  .metrics div:first-child {border-left:0}
  .metrics small {margin:0 0 3px}
  .metrics strong {font-size:23px;letter-spacing:-.04em;font-variant-numeric:tabular-nums}

  .players,.editor {display:grid;gap:20px;min-width:0;font-size:14px;overflow-wrap:anywhere}
  .players {padding-bottom:30px}
  .row,.person,.empty,.check {display:flex;align-items:center;gap:12px}
  header {justify-content:space-between;flex-wrap:wrap}
  .paired{margin-top:14px;flex-wrap:wrap}
  h2,h3,h4 {margin:0;letter-spacing:-.025em}
  h2 {font-size:22px}
  h3 {font-size:19px}
  h4 {font-size:14px;color:var(--note);margin-top:20px}
  p,small {display:block;margin:4px 0 0;color:var(--note);font-size:13px;line-height:1.45}
  .grow {flex:1;min-width:0}
  .people {display:grid;grid-template-columns:repeat(auto-fill,minmax(min(204px,100%),1fr));gap:12px}
  .person,.choice,.arrow {font:inherit;color:inherit;cursor:pointer;background:var(--paper);border:1px solid var(--rule)}
  .person {padding:14px;text-align:left;border-radius:16px;font-size:16px}
  .person:hover,.choice:hover,.arrow:hover {border-color:var(--accent)}
  .person[aria-pressed=true],.choice[aria-pressed=true] {border-color:var(--accent);box-shadow:0 0 0 1px var(--accent);background:color-mix(in srgb,var(--accent) 8%,var(--paper))}
  .person[aria-pressed=true] small,.status {color:var(--accent);font-weight:600}
  .save {flex-wrap:wrap;border-bottom:1px solid var(--rule);padding:11px 0}
  .save .grow {min-width:125px}
  .save small {font:12px ui-monospace,Menlo,monospace}
  .cover {display:grid;place-items:center;width:44px;height:44px;border-radius:7px;flex-shrink:0;background:var(--rail)}
  .status {font-size:13px}
  .empty {padding:24px;color:var(--note);background:var(--rail);border-radius:12px;margin:12px 0}
  summary {cursor:pointer;font-size:14px;font-weight:600;padding:10px 0}
  .archive {padding:6px 16px;border:1px solid var(--rule);border-radius:12px}
  .archive[open] summary {margin-bottom:16px}
  .editor {gap:14px}
  .identity {padding:0 6px}
  label {display:grid;gap:6px;font-size:13px;font-weight:600}
  input:not([type=checkbox],[type=radio],[hidden]),select {font:inherit;font-weight:500;min-width:0;border-radius:8px;color:inherit;background:var(--paper);border:1px solid var(--rule);padding:8px 10px;height:38px}
  input[hidden] {display:none}
  .chooser {background:color-mix(in srgb,var(--rail) 67%,var(--paper));border-radius:16px;padding:14px 18px}
  .chooser .row {gap:6px}
  .chooser select {width:180px}
  .arrow {font:22px/1 system-ui;width:36px;height:36px;border-radius:9px}
  .grid {display:grid;grid-template-columns:repeat(6,1fr);justify-items:center;gap:10px 2px;margin:14px 0}
  .choice {border-radius:50%;display:grid;padding:3px}
  .choice[aria-pressed=true] {box-shadow:0 0 0 2px var(--accent)}
  .pin {margin:10px 0;align-items:end;flex-wrap:wrap}
  .pin input {width:110px}
  footer {border-top:1px solid var(--rule);padding-top:14px}
  @media(max-width:680px){.grid{grid-template-columns:repeat(4,1fr)}.row{flex-wrap:wrap}.grow{min-width:130px}}
</style>
