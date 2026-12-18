<script lang="ts">
  import {invoke,isTauriRuntime} from '../api';
  import {formatBytes} from '../types';
  import type {LibraryItem} from '../library';
  import Button from '../ui/Button.svelte';
  import Modal from '../ui/Modal.svelte';

  type Version = {
    id:string; time:number; origin:'manual'|'sync'|'restore'; size:number; digest:string
  };
  type Review = {
    path:string; code:string; modified:number|null; digest:string|null; size:number; versions:Version[]; token:string
  };
  const labels = {manual:'Saved manually',sync:'Before sync',restore:'Before restore'};
  let {cardPath, uid, player, games, initial, busy=$bindable(false), disabled, onChanged}:{
    cardPath:string; uid:string; player:string; games:LibraryItem[]; initial?:string;
    busy?:boolean; disabled:boolean; onChanged:()=>void
  }=$props();
  let open=$state(false), rom=$state(''), error=$state(''), notice=$state('');
  let review=$state.raw<Review|null>(null);
  let preview=$state.raw<Version|null>(null);
  const title=$derived(games.find(g=>g.path===rom)?.name);
  const when=(date:number)=>new Date(date).toLocaleString(undefined,{dateStyle:'medium',timeStyle:'medium'});

  async function load(action:'list'|'create'|'preview'|'restore', version?:Version) {
    if (busy || disabled) return;
    if (typeof window !== 'undefined' && !isTauriRuntime()) {
      notice='Open Aura Lens on your Mac with the card connected to save or restore a version.';
      return;
    }
    busy=true;
    error=notice='';
    const request={action,rom,uid,version:version?.id,token:review?.token};
    const root=cardPath;
    try {
      const result=await invoke<Review>('ds_save_history',{cardPath,request});
      if(root!==cardPath || uid!==request.uid || rom!==request.rom) return;
      review=result;
      preview=action==='preview' ? version??null : null;
      if(action==='create') notice='Version verified and saved on this Mac.';
      if(action==='restore') {
        notice='Restored and verified on the card.';
        onChanged();
      }
    } catch(e) {
      preview=review=null;
      error=String(e);
      if(action==='restore') onChanged();
    } finally { busy=false; }
  }

  function start() {
    rom=initial && games.some(g=>g.path===initial) ? initial : games[0].path;
    review=preview=null;
    open=true;
    void load('list');
  }
</script>

<Button size="sm" disabled={disabled || !games.length} onclick={start}>DS save history</Button>
<Modal {open} locked={busy} title={preview?'Review restore':'DS save history'} onclose={()=>open=false}>
  {#if open}
    <div class="history">
      {#if preview}
        <h3>{title} · {player}</h3>
      {:else}
        <label>{player}’s DS game
          <select value={rom} disabled={disabled} onchange={(e)=>{rom=e.currentTarget.value; review=null; void load('list')}}>
            {#each games as game}<option value={game.path}>{game.name} · {game.path}</option>{/each}
          </select>
        </label>
        <p>Keep this game closed. Lens stores versions of the main save on this Mac. Extra slots stay on the card.</p>
      {/if}

      {#if error}
        <p role="alert" class="notice danger">{error}</p>
        <Button disabled={disabled} onclick={()=>load('list')}>Reload history</Button>
      {/if}
      {#if notice}<p role="status">{notice}</p>{/if}
      {#if review}
        <div class="entry current">
          <div>
            <strong>On this card · {review.digest ? formatBytes(review.size) : 'No save yet'}</strong>
            <small>{review.code} · {review.path}</small>
            {#if review.modified}<small>Modified {when(review.modified)}</small>{/if}
            {#if review.digest}<small title={review.digest}>SHA-256 · {review.digest.slice(0,12)}</small>{/if}
          </div>
          {#if !preview && review.digest}
            <Button size="sm" variant="primary" disabled={disabled} onclick={()=>load('create')}>Save version</Button>
          {/if}
        </div>
        {#if preview}
          <div>
            <strong>Restore {when(preview.time)}</strong>
            <small>{labels[preview.origin]} · {formatBytes(preview.size)} · Verified SHA-256 · {preview.digest.slice(0,12)}</small>
          </div>
          <p>{review.digest ? 'Lens will save the current version on this Mac before replacing it. You can restore it later from this history.' : 'Lens will recreate the missing save for this player.'} No other games or profiles will change.</p>
          <footer>
            <Button disabled={disabled} onclick={()=>load('list')}>Cancel</Button>
            <Button variant="primary" disabled={disabled} onclick={()=>load('restore',preview!)}>Restore this version</Button>
          </footer>
        {:else}
          <h3>On this Mac · {review.versions.length}</h3>
          {#each review.versions as v (v.id)}
            <div class="entry version">
              <div>
                <strong>{when(v.time)}</strong>
                <small>{labels[v.origin]} · {formatBytes(v.size)}</small>
                <small title={v.digest}>SHA-256 · {v.digest.slice(0,12)}</small>
              </div>
              {#if review.digest===v.digest}
                <small>Matches card</small>
              {:else if review.size && review.size!==v.size}
                <small>Different size</small>
              {:else}
                <Button size="sm" disabled={disabled} onclick={()=>load('preview',v)}>Review restore</Button>
              {/if}
            </div>
          {:else}
            <p>No versions here yet. Save one manually or sync progress between Aura and Aura Lite. Lens keeps the previous save before replacing it.</p>
          {/each}
        {/if}
      {/if}
      {#if busy}<p role="status">Checking save data…</p>{/if}
    </div>
  {/if}
</Modal>
<style>
  .history,label{display:grid;min-width:0;gap:12px}
  .history{font-size:14px;line-height:1.45;overflow-wrap:anywhere}
  select{font:inherit;width:100%;min-width:0;max-width:100%;padding:9px;color:inherit;background:var(--paper);border:1px solid var(--rule);border-radius:8px}
  p,h3{margin:0}
  p,small{color:var(--note)}
  small{display:block;font-size:13px}
  .entry,footer{display:flex;align-items:center;gap:10px;justify-content:space-between;flex-wrap:wrap}
  .current{padding:14px;background:var(--rail);border-radius:12px}
  .version{border-top:1px solid var(--rule);padding-top:10px}
  footer{justify-content:flex-end}
</style>
