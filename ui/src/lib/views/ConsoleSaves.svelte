<script lang="ts">
  import {secureAddress, validSecureKey} from '../transfer';
  import { scanSaves, identifySave, type Save } from '../consoleSaves';
  import { formatBytes, type ProfilesInventory } from '../types';
  import { titleId } from '../players';
  import type { LibraryItem } from '../library';
  import Button from '../ui/Button.svelte';
  import Modal from '../ui/Modal.svelte';
  import CopySave from '../ui/CopySave.svelte';
  import DisplayCover from '../ui/DisplayCover.svelte';
  import Icon from '../ui/Icon.svelte';

  let {cardPath,saves=$bindable(null),items=[],profiles=null,busy=$bindable(false),disabled=false}:{
    cardPath?:string;saves?:Save[]|null;items?:LibraryItem[];profiles?:ProfilesInventory|null;busy?:boolean;disabled?:boolean;
  }=$props();
  let address=$state('');
  let pairingKey=$state('');
  const host=$derived(secureAddress(address));
  const ready=$derived(!!host && validSecureKey(pairingKey));
  let open=$state(false);
  let loading=$state(false);
  let error=$state('');

  let selected=$state<string[]>([]);
  let search=$state('');
  let generation=0;
  const rows=$derived((saves??[]).map(save=>identifySave(save,items)).sort((a,b)=>a.title.localeCompare(b.title)));
  const visible=$derived(rows.filter(row=>[row.title,row.path,row.code,row.item?.code,row.description].join(' ').toLowerCase().includes(search.trim().toLowerCase())));
  const all=$derived(visible.length>0 && visible.every(row=>selected.includes(row.path)));
  const encrypted=$derived(rows.some(row=>row.kind==='encrypted' && selected.includes(row.path)));
  function owner(row:Save) {
    if (!profiles || rows.filter(r=>r.title_id===row.title_id).length!==1) return '';
    const uid=profiles.active3dsOwners.find(r=>titleId(r.titleIdHex)===row.title_id)?.ownerUid;
    return profiles.items.find(i=>i.profile.uid8===uid)?.profile.displayName;
  }
  async function scan(path?:string) {
    if(!path && !ready) return;
    const id=++generation;
    loading=true;error='';saves=null;search='';selected=[];
    try {
      const result=await scanSaves(path?{cardPath:path}:{address:host!,pairingKey});
      if (id===generation) saves=result;
    } catch(e) {if(id===generation)error=String(e);}
    finally {if(id===generation)loading=false;}
  }
  $effect(()=>{if(cardPath) void scan(cardPath);});
  function clearSelection() {saves=null;selected=[];error='';}
  function close() {
    open=false;
    if(!cardPath){generation++;loading=false;pairingKey='';clearSelection();}
  }
</script>

<div class="source">
  <Icon name={cardPath?'save':'wifi'} size={22}/>
  <div>
    <strong>{cardPath ? '3DS saves' : 'Copy saves from a 3DS'}</strong>
    <p>{cardPath ? loading?'Checking console storage…':error?'Scan unavailable':(saves?.length??0)+' encrypted files on this card, including titles without a profile' : 'Back up selected saves to your Mac with Secure Air Sync.'}</p>
  </div>
  <Button disabled={busy || disabled} onclick={() => {open=true}}>{cardPath ? 'Browse saves' : 'Connect…'}</Button>
</div>

<Modal {open} locked={busy} title={cardPath?'3DS saves on this card':'Copy saves over Wi-Fi'} onclose={close}>
  {#if !cardPath}
    <p>Open Secure Air Sync in Aura on your 3DS. Keep that screen open until the backup finishes. Lens reads your saves over an encrypted connection and leaves the originals on the console.</p>
    <form onsubmit={event=>{event.preventDefault();if(!loading&&!busy&&ready)void scan();}}>
      <label>Console address
        <input placeholder="192.168.1.25:5002" autocomplete="off" spellcheck="false" bind:value={address} disabled={loading||busy} oninput={clearSelection}/>
      </label>
      <label>Pairing key
        <input type="password" placeholder="26 characters" autocomplete="off" spellcheck="false" bind:value={pairingKey} disabled={loading||busy} oninput={clearSelection}/>
      </label>
      <Button variant="primary" type="submit" disabled={!ready||busy||loading}>{saves?'Scan again':'Find saves'}</Button>
    </form>
  {/if}
  <p>For a portable backup or a DS cartridge save, run Checkpoint on the 3DS first. Encrypted files depend on the original system and are only useful as an archive.</p>
  {#if loading}<p role="status">Looking for saves…</p>
  {:else if error}<p class="notice danger" role="alert">{error}</p>
    {#if cardPath}<Button onclick={()=>scan(cardPath)}>Scan again</Button>{/if}
  {:else if saves}
    {#if rows.length}
      <div class="tools">
        <input type="search" aria-label="Search saves" placeholder="Search saves" bind:value={search} disabled={busy}/>
        <Button disabled={busy || !visible.length} onclick={()=>selected=all ? selected.filter(p=>!visible.some(row=>row.path===p)) : [...new Set([...selected,...visible.map(row=>row.path)])]}>{all?'Deselect':'Select'} {visible.length}</Button>
        <CopySave source={cardPath?{cardPath}:{address:host!,pairingKey}} paths={selected} bind:busy {encrypted} disabled={disabled}/>
      </div>
      {#if busy}<p role="status">Copying and verifying… Keep the source connected.</p>{/if}
      <div class="list">
        {#each visible as row (row.path)}
          {@const linked=owner(row)}
          <label title={row.path}>
            <input type="checkbox" disabled={busy} bind:group={selected} value={row.path}/>
            {#if row.item}<span class="cover"><DisplayCover item={row.item}/></span>{/if}
            <span class="name"><strong>{row.title}</strong>
              <small>{row.description}{row.item?.code||row.code?' · '+(row.item?.code||row.code):''}{linked?' · Last linked to '+linked:''}</small>
              {#if rows.some(r=>r.path!==row.path && r.title===row.title)}<small>{row.path}</small>{/if}
            </span>
            {#if row.bytes}<small>{formatBytes(row.bytes)}</small>{/if}
          </label>
        {:else}<p>No matching saves.</p>{/each}
      </div>
    {:else}<p>No supported saves found.</p>{/if}
  {/if}
</Modal>
<style>
  .source,form,.tools,label {display:flex;align-items:center;gap:12px;font-size:14px}
  .source {border:1px solid var(--rule);padding:16px;border-radius:14px;margin-bottom:4px}
  .source>div,.name,input:not([type=checkbox]) {flex:1;min-width:0}
  .source p,small {display:block;margin:3px 0 0;font-size:13px;color:var(--note);overflow-wrap:anywhere}
  p {line-height:1.45;font-size:14px;margin:6px 0 14px}
  input:not([type=checkbox]) {color:inherit;background:var(--paper);border:1px solid var(--rule);border-radius:8px;padding:9px 10px}
  input[type=checkbox] {width:17px;height:17px;accent-color:var(--accent)}
  .list {max-height:42vh;overflow:auto;margin-top:12px}
  form {align-items:end;flex-wrap:wrap;margin-bottom:16px}
  form label {display:grid;gap:6px;flex:1;min-width:145px}
  .list label {cursor:pointer;padding:9px 8px;border-top:1px solid var(--rule)}
  .list label:hover {background:var(--rail)}
  .cover {width:40px;height:40px;border-radius:6px}
</style>
