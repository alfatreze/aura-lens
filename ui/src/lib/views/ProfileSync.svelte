<script lang="ts">
  import CardComparison from '../ui/CardComparison.svelte';
  import AirPairing from '../ui/AirPairing.svelte';
  import {secureAddress,validSecureKey} from '../transfer';
  import {isLinked,planSaves,saveReason,automatic} from '../smartSaves';
  import {invoke} from '../api';
  import {pickFolder,revealInFinder} from '../api';
  import {face,cardFace,preparePicture} from '../portableIdentity';
  import {duration,hasLocalFace} from '../players';
  import {isDsFlashcartTarget,formatBytes,type VolumeInfo} from '../types';
  import {remember,combine,linkFor,type Pair,type Side,type Selection} from '../profileSync';
  import PlayerFace from '../ui/PlayerFace.svelte';
  import Modal from '../ui/Modal.svelte';
  import Button from '../ui/Button.svelte';
  let {volumes=[],path='',consoleCard=false,uid='',busy=$bindable(false),disabled=false,onChanged,air=false}:{
    volumes?:VolumeInfo[];path?:string;consoleCard?:boolean;uid?:string;busy?:boolean;disabled?:boolean;onChanged?:()=>void;air?:boolean
  }=$props();
  let open=$state(false),wifi=$state(false),aura=$state(''),lite=$state(''),host=$state(''),error=$state('');
  let key=$state('');
  let step=$state<'connect'|'players'|'saves'|'review'|'done'>('connect');
  let pair=$state.raw<Pair|null>(null);
  let sel=$state<Selection>({aura:'?',lite:'?',identity:'keep',games:false});
  let choices=$state<Record<string,string>>({});
  let tracked=$state<Record<string,boolean>>({});
  let quick=$state(false);
  let conflicts=$state(0);
  let checked=$state(0);
  const timestamp=(value?:number|null)=>value ? 'Modified '+new Date(value).toLocaleString() : 'Checked by Lens '+new Date(checked).toLocaleString();
  const following=$derived(pair?.games.filter(g=>tracked[g.code]&&(g.same||choices[g.code]||g.tracked))??[]);
  const sides:Side[]=['aura','lite'];
  const labels={aura:'Aura',lite:'Aura Lite'};
  const gameLanguages=['Japanese','English','French','German','Italian','Spanish'];
  const volumesFor=(side:Side)=>volumes.filter(v=>side==='aura'?v.detected_target==='nintendo_3ds':isDsFlashcartTarget(v.detected_target));
  const selected=$derived(pair?.games.filter(g=>choices[g.code])??[]);
  const liteScope=$derived(volumes.find(v=>v.path===lite)?.scope_id||lite);
  let sharePicture=$state(false);
  const sourceSide=$derived(sel.identity==='keep'?null:sel.identity);
  const origin=$derived(sourceSide ? pair?.[sourceSide].find(p=>p.uid===sel[sourceSide]) : undefined);
  const originScope=$derived(sourceSide==='lite'?liteScope:pair?.scope??'');
  function resetSharing(){
    sharePicture=false;
    sel.preferences=false;
    sel.portrait=null;
    quick=false;
  }
  const known=$derived(!!pair&&isLinked(pair,liteScope,sel));
  const records=$derived(pair?.players.length===2?combine(pair.players[0].playtime,pair.players[1].playtime,[],pair.aliases):[]);
  const connection=$derived({aura:wifi?secureAddress(host)||'':aura,lite,wifi,pairing_key:wifi?key:''});
  function start(){
    aura=path&&consoleCard?path:volumesFor('aura')[0]?.path||'';
    lite=path&&!consoleCard?path:volumesFor('lite')[0]?.path||'';
    key='';host='';tracked={};quick=false;conflicts=0;wifi=air||!aura;step='connect';error='';pair=null;choices={};open=true;
  }
  async function folder(side:Side){
    const p=await pickFolder('Choose the root of the '+labels[side]+' card');
    if(p){if(side==='aura')aura=p;else lite=p}
  }
  function change(){
    resetSharing();
    if(!sel.aura)sel.identity='lite';else if(!sel.lite)sel.identity='aura';else sel.identity='keep';
  }
  async function advance(){
    if(busy)return;
    if(!wifi && aura && aura===lite){error='Choose two different cards for Aura and Aura Lite.';return}
    if(step==='saves'){step='review';return}
    const apply=step==='review';
    const approval=apply?{token:pair!.token,tracked:sel.games?following.map(g=>g.code):undefined,choices:Object.fromEntries(Object.entries(choices).filter(([,v])=>v))}:null;
    busy=true;error='';
    try{
      if(step==='players'){
        if(!sourceSide) {sel.preferences=false;sel.portrait=null}
        else if(!origin) throw new Error('Choose a player to copy from.');
        else sel.portrait=await preparePicture(originScope,origin,sharePicture);
      }
      let data=await invoke<Pair>('sync_players',{connection,selection:step==='connect'?null:sel,approval});
      pair=data;if(apply)key='';
      if(step==='connect'){
        sel={aura:'?',lite:'?',identity:'keep',games:false};
        const side=consoleCard?'aura':'lite',other=consoleCard?'lite':'aura';
        const source=data[side].find(p=>p.uid===uid);
        if(source){
          sel[side]=source.uid;
          const link=linkFor(consoleCard?data.scope:liteScope,uid,source.name);
          if(link&&link.peer===JSON.stringify([consoleCard?liteScope:data.scope,link.player.uid])&&data[other].some(p=>p.uid===link.player.uid&&p.name===link.player.name))sel[other]=link.player.uid;
        }
        if(!source){
          const links=data.aura.flatMap(a=>data.lite.map(b=>({...sel,aura:a.uid,lite:b.uid}))).filter(s=>isLinked(data,liteScope,s));
          if(links.length===1)sel=links[0];
        }
        sel.games=isLinked(data,liteScope,sel);
        resetSharing();
        step='players';
      }else if(apply){
        step='done';
        try{remember(data,liteScope,sel)}catch{error='Card operations completed. Lens could not save the combined history or portrait on this Mac.'}
        onChanged?.();
      }else{
        checked=Date.now();
        const plan=planSaves(data.games,isLinked(data,liteScope,sel));
        choices=plan.choices;tracked=plan.tracked;conflicts=plan.conflicts;
        step=sel.games?'saves':'review';
        // Only a deliberate sync command for an existing pair can skip a second review.
        if(quick&&sel.identity==='keep'&&sel.games&&isLinked(data,liteScope,sel)&&!conflicts&&data.games.some(g=>g.tracked&&g.trackable)&&!data.games.some(g=>g.tracked&&!g.trackable)){
          const request={token:data.token,tracked:data.games.filter(g=>g.tracked).map(g=>g.code),choices:Object.fromEntries(Object.entries(plan.choices).filter(([,v])=>v))};
          step='review';
          try{data=await invoke<Pair>('sync_players',{connection,selection:sel,approval:request})}
          catch(e){step='connect';choices={};onChanged?.();throw e}
          pair=data;step='done';key='';
          try{remember(data,liteScope,sel)}catch{error='Sync completed. Could not update this Mac’s copy of the history.'}
          onChanged?.();
        }
      }
    }catch(e){error=String(e);if(apply){step='connect';choices={};onChanged?.()}}
    finally{busy=false}
  }
</script>

{#if air}
  <button class="launch" disabled={disabled||busy} onclick={start}>
    <span class="faces"><PlayerFace id={0} size={38}/><PlayerFace id={2} size={38}/></span>
    <span><strong>Sync profiles</strong><small>Combine play history and choose DS saves across Aura and Aura Lite.</small></span><b>Start →</b>
  </button>
{:else}
  <Button disabled={busy||disabled} onclick={start}>Sync profiles</Button>
{/if}
<Modal {open} locked={busy} title="Sync profiles" onclose={()=>{key='';open=false}}>
  {#if open}
  <div class="flow">
    {#if step==='connect'}
      <h2>Connect both cards</h2>
      <p>Keep both games closed. You’ll choose one player on each device before anything changes.</p>
      <div class="mode">
        <button aria-pressed={!wifi} disabled={busy} onclick={()=>{wifi=false;key=''}}>Two card readers</button>
        <button aria-pressed={wifi} disabled={busy} onclick={()=>wifi=true}>3DS over Wi-Fi</button>
      </div>
      {#each sides as side}
        {@const current=side==='aura'?aura:lite}
        {@const list=volumesFor(side)}
        <div class="device"><img src={side==='aura'?'/devices/console.svg':'/devices/flashcart.svg'} alt=""/>
          {#if wifi&&side==='aura'}
            <AirPairing bind:address={host} bind:code={key} disabled={busy}/>
          {:else}
            <label>{labels[side]} · {side==='aura'?'Console SD':'Flashcart SD'}
              <select disabled={busy} value={current} onchange={e=>{if(side==='aura')aura=e.currentTarget.value;else lite=e.currentTarget.value}}>
                <option value="">Select a card</option>
                {#each list as v}<option value={v.path}>{list.filter(other=>other.name===v.name).length>1?v.path:v.name}</option>{/each}
                {#if current&&!list.some(v=>v.path===current)}<option value={current}>{current}</option>{/if}
              </select>
            </label>
            <Button disabled={busy} size="sm" onclick={()=>folder(side)}>Browse…</Button>
          {/if}
        </div>
      {/each}

    {:else if pair&&step==='players'}
      <h2>Match the same player</h2>
      <p>Lens combines playtime and launches on this Mac. Each device keeps its own history, PIN and active player.</p>
      {#each sides as side}
        {@const player=pair[side].find(p=>p.uid===sel[side])}
        {@const scope=side==='aura'?pair.scope:liteScope}
        <div class="device">
          {#if player}<PlayerFace id={player.avatar} {...face(scope,player.uid,player.portrait)} size={46}/>{/if}
          <label>{labels[side]}
            <select disabled={busy} bind:value={sel[side]} onchange={()=>queueMicrotask(change)}>
              <option value="?">Choose a player</option>
              {#each pair[side] as p}<option value={p.uid}>{p.name}{p.owner?' · Owner':''} · {duration(p.playtime.reduce((n,r)=>n+r.playMinutes,0))}</option>{/each}
              {#if pair[side].length<8}<option value="">Create a new player</option>{/if}
            </select>
          </label>
        </div>
      {/each}
      {#if sel.aura&&sel.lite}
        <label>Name, avatar slot and colour<select disabled={busy} onchange={resetSharing} bind:value={sel.identity}><option value="keep">Keep each player’s details</option><option value="aura">Use Aura’s details on both</option><option value="lite">Use Aura Lite’s details on both</option></select></label>
      {:else}<p>New players inherit the other player’s name, avatar slot and colour. They start without a PIN or owner privileges.</p>{/if}
      {#if origin && sourceSide}
        {@const picture=face(originScope,origin.uid,origin.portrait)}
        <label class="check"><input type="checkbox" disabled={busy} bind:checked={sharePicture}/>
          <PlayerFace id={origin.avatar} {...picture} size={34}/>
          Copy this {picture.photo || origin.portrait?.set===255 && !hasLocalFace(originScope,origin.uid)?'personal photo':'picture'} to both cards</label>
        <small>Replaces both card pictures with a 32 × 32 copy and clears the receiving player’s local picture on this Mac. Anyone with the cards or backups can see it.</small>
        <label class="check"><input type="checkbox" disabled={busy} bind:checked={sel.preferences}/>
          Use {labels[sourceSide]}’s theme, backdrop and language on both devices</label>
        <small>{origin.theme || 'Default theme'} · {origin.backdrop || 'Default backdrop'} · {gameLanguages[origin.language] ?? 'System language'}. PINs, shortcuts and ownership stay local.</small>
      {/if}
      <label class="check"><input type="checkbox" disabled={busy} onchange={()=>quick=false} bind:checked={sel.games}/> Compare DS saves for matching games</label>
      {#if sel.games&&known&&sel.identity==='keep'}
        <label class="check"><input type="checkbox" disabled={busy} bind:checked={quick}/> Sync tracked games automatically this time</label>
        <p>Only previously linked games with progress changed on one side will copy. Lens will pause for conflicts and back up files before replacing them.</p>
      {/if}
      <p>Only the main DS save is compared. Extra slots stay local. Select the matching player on each device before playing.</p>
    {:else if pair&&step==='saves'}
      <h2>Choose DS saves</h2>
      {#if pair.inventory}<CardComparison inventory={pair.inventory}/>{/if}
      <p>Track a game to sync future progress. Lens compares both copies to the last common save and backs up the destination on this Mac.</p>
      {#if conflicts}<p class="notice warn" role="status">{conflicts} tracked {conflicts===1?'game needs':'games need'} a decision. Skip to keep both copies unchanged.</p>{/if}
      <strong>{selected.length} to copy · {following.length} tracked</strong>
      {#each pair.games as g}
        <div class="save"><strong>{g.name}</strong><small>{g.code} · {saveReason(g)}</small>
          {#if !g.same&&(g.aura_size||g.lite_size)}
            {#if g.aura_size && g.lite_size}
              <div class="compare">
                <div><strong>Aura · {pair.aura.find(p=>p.uid===sel.aura)?.name??pair.players[0]?.name}</strong><small>{formatBytes(g.aura_size)}{g.aura_hash?' · SHA-256 '+g.aura_hash.slice(0,10):''}</small><small>{timestamp(g.aura_modified)}</small></div>
                <div><strong>Aura Lite · {pair.lite.find(p=>p.uid===sel.lite)?.name??pair.players[1]?.name}</strong><small>{formatBytes(g.lite_size)}{g.lite_hash?' · SHA-256 '+g.lite_hash.slice(0,10):''}</small><small>{timestamp(g.lite_modified)}</small></div>
              </div>
              <small>{g.last_sync?'Last verified sync · '+new Date(g.last_sync).toLocaleString():'No verified sync time recorded'}</small>
            {/if}
            <select disabled={busy} aria-label={'Save for '+g.name} bind:value={choices[g.code]}>
              <option value="">Skip this game</option>
              {#if g.aura_size}<option value="aura">Aura → Aura Lite · {formatBytes(g.aura_size)}</option>{/if}
              {#if g.lite_size}<option value="lite">Aura Lite → Aura · {formatBytes(g.lite_size)}</option>{/if}
            </select>
          {/if}
          {#if !g.trackable}
            <small>Manual transfer only. Lens couldn’t confirm a stable match for tracking.</small>
          {:else if g.same||choices[g.code]||g.tracked}
            <label class="check"><input type="checkbox" disabled={busy} checked={tracked[g.code]} onchange={e=>{
              tracked[g.code]=e.currentTarget.checked;
              if(!tracked[g.code]&&choices[g.code]===automatic(g))choices[g.code]='';
            }}/> Track this game for future syncs</label>
          {/if}
          <details><summary>Save locations</summary><p>Aura · {g.aura}</p><p>Aura Lite · {g.lite}</p></details>
        </div>
      {:else}<strong>No matching DS saves found</strong>{/each}
      <small>Lens compares standard .sav files for unique matching DS games in the card root, rom, roms, Games and nds.</small>
    {:else if pair}
      <h2>{step==='done'?'Profiles linked':'Review sync'}</h2>
      <div class="summary">
        {#each pair.players as p,i}
          <div><PlayerFace id={p.avatar} {...sel.portrait ? cardFace(sel.portrait) : face(i?liteScope:pair.scope,p.uid,p.portrait)} size={38}/><strong>{p.name}</strong><small>{i?'Aura Lite':'Aura'} · {duration(p.playtime.reduce((n,r)=>n+r.playMinutes,0))}</small></div>{/each}
      </div>
      <strong>{duration(records.reduce((n,r)=>n+r.playMinutes,0))} combined · {records.length} titles</strong>
      <p>{!sel.aura?'Create a player on Aura.':!sel.lite?'Create a player on Aura Lite.':sel.identity==='keep'?'No changes to names or portraits.':'Use '+labels[sel.identity]+'’s name, avatar slot and colour on both devices.'} Lens refreshes combined activity each time you sync. This replaces any previous pairing for these players.</p>
      {#if sel.portrait}<strong>Both cards · {sel.portrait.set===255?'Personal photo':'Illustrated picture'} · 32 × 32</strong>{/if}
      {#if sel.preferences && sourceSide}<small>Both devices will use {labels[sourceSide]}’s theme, backdrop and language.</small>{/if}
      {#each selected as g}
        <div class="save"><strong>{g.name}</strong><small>{choices[g.code]==='aura'?'Aura → Aura Lite':'Aura Lite → Aura'} · {g.aura_size&&g.lite_size?'Replace existing save':'New copy'}</small></div>
      {:else}<strong>No saves selected</strong>{/each}
      {#if sel.games}<small>{following.length} tracked for the next sync. Unselected games keep their separate saves. {pair.inventory?.issues.length?pair.inventory.issues.length+' unmatched or ambiguous games skipped.':''}</small>{/if}
      {#if selected.some(g=>g.aura_size && g.lite_size)}
        <p>Lens saves the previous version on this Mac before replacing it. Connect the receiving card and open Profiles → DS save history to restore it.</p>
      {/if}
      {#if step==='done'&&pair.backup}<Button onclick={()=>revealInFinder(pair!.backup!).catch(e=>error=String(e))}>Show previous files in Finder</Button>{/if}
    {/if}
    {#if error}<p class="notice danger" role="alert">{error}</p>{/if}
    <footer>
      {#if step!=='connect'&&step!=='done'}<Button disabled={busy} onclick={()=>{error='';step=step==='players'?'connect':step==='review'&&sel.games?'saves':'players'}}>Back</Button>{/if}
      {#if step==='done'}<Button variant="primary" onclick={()=>open=false}>Done</Button>
      {:else}<Button variant="primary" loading={busy} disabled={busy||(step==='connect'?(!connection.aura||!lite||wifi&&!validSecureKey(key)):step==='players'?(sel.aura==='?'||sel.lite==='?'||!sel.aura&&!sel.lite):false)} onclick={advance}>{busy?'Working…':step==='connect'?'Read players':step==='players'&&sel.games?(quick&&known&&sel.identity==='keep'?'Sync tracked games':'Compare saves'):step==='review'?'Sync profiles':'Review sync'}</Button>{/if}
    </footer>
  </div>
  {/if}
</Modal>
<style>
  .launch,.device,footer,.mode,.check,.summary,.faces{display:flex;align-items:center;gap:12px}
  .launch{font:inherit;text-align:left;background:var(--paper);color:inherit;border:1px solid var(--rule);border-radius:14px;padding:14px 18px;width:100%;margin-bottom:10px;cursor:pointer}
  .launch b{margin-left:auto;color:var(--accent);white-space:nowrap;font-size:14px}
  .launch:hover{border-color:var(--accent)}
  .faces{gap:0}.faces :global(.face+.face){margin-left:-9px}
  .flow,label:not(.check),.save{display:grid;gap:12px;min-width:0}
  .flow{font-size:14px;line-height:1.45;overflow-wrap:anywhere}
  h2,p{margin:0}h2{font-size:21px;letter-spacing:-.03em}
  p,small{color:var(--note)}small{display:block;font-size:13px;font-weight:450}
  .save,label:not(.check){gap:5px;flex:1}
  .compare{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(185px,100%),1fr));gap:10px;background:var(--rail);border-radius:10px;padding:10px}
  .save{border-top:1px solid var(--rule);padding:10px 0}
  .device img{width:50px;height:50px;object-fit:contain}
  select{background:var(--paper);color:inherit;border:1px solid var(--rule);padding:8px 10px;border-radius:8px;font:inherit;width:100%;min-width:0}
  select,summary,button,.check{cursor:pointer}
  .mode,.summary{padding:5px;background:var(--rail);border-radius:12px;gap:3px}
  .mode button,.summary>div{flex:1;padding:9px;text-align:center;border:0;background:transparent;color:inherit;font:inherit;font-weight:600;border-radius:8px}
  .summary strong{display:block}
  .mode button[aria-pressed=true]{background:var(--paper);box-shadow:0 1px 3px #0001}
  footer{justify-content:flex-end;margin-top:8px}
</style>
