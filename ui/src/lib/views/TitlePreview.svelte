<script lang="ts">
  import {invoke} from '../api';
  import {onMount} from 'svelte';
  import {isTauriRuntime} from '../api';
  import type {LibraryItem} from '../library';
  import {gameInfo,libretroName,type Details} from '../gameDetails';
  import {essentials,type Listing} from '../community';
  import type {GameCompatibility as Assessment} from '../batch';
  import GameCompatibility from '../ui/GameCompatibility.svelte';
  import Gallery from '../ui/Gallery.svelte';
  let {item,cardPath=''}:{item:LibraryItem;cardPath?:string}=$props();
  let compatibility=$state.raw<Assessment|null>(null),compatibilityUnavailable=$state(false);
  $effect(()=>{
    compatibility=null;
    compatibilityUnavailable=false;
    if(!cardPath || item.kind!=='game' || item.format.toLowerCase()!=='.nds' || !isTauriRuntime())return;
    let current=true;
    void invoke<Assessment>('game_compatibility',{cardPath,rel:item.path}).then(result=>{
      if(current)compatibility=result;
    }).catch(()=>{if(current)compatibilityUnavailable=true});
    return ()=>{current=false};
  });
  let data=$state.raw<Details|null>(null),app=$state.raw<Listing|null>(null),images=$state<string[]>([]);
  let loading=$state(false),expanded=$state(false);
  let live=true;
  let linkError = $state('');
  async function openReference(event: MouseEvent) {
    if (!isTauriRuntime()) return;
    event.preventDefault();
    linkError = '';
    try {
      await invoke('open_attribution',{url:(event.currentTarget as HTMLAnchorElement).href});
    } catch { linkError = 'Could not open this reference. Copy the link into your browser.'; }
  }
  const info=$derived(gameInfo(data,item));
  async function load(){
    if(!isTauriRuntime())return;
    loading=true;
    try{
      if(item.group==='homebrew'){
        const {apps}=await invoke<{apps:Listing[]}>('community_apps',{force:false});
        const found=apps.filter(a=>item.id?a.ids.includes(parseInt(item.id.slice(-8),16)/256)||essentials.some(([id,name])=>id===a.slug&&name===item.name):
          a.files.some(f=>item.path.toLowerCase().endsWith('/'+f.toLowerCase()))||a.title.toLowerCase()===item.name.toLowerCase());
        if(found.length===1){app=found[0];images=app.screenshots??[]}
      }else if(item.group==='games'&&item.code&&(item.catalogName||item.platform==='NDS')){
        const sys=item.platform==='NDS'?'ds':'3ds';
        const d=await invoke<Details>('game_details',{system:sys,code:item.code,tid:item.id});
        if(!live)return;
        data=d;
        const urls=Array.from({length:d.store?.count??0},(_,i)=>'https://api.ghseshop.cc/'+item.id+'/screen/'+(i+1));
        if(d.snap)for(const kind of ['Snaps','Titles'])urls.push('https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_DS/master/Named_'+kind+'/'+encodeURIComponent(libretroName(d.snap))+'.png');
        if(!urls.length)urls.push(...d.images);
        if(gameInfo(d,item).article)urls.push(...d.wikiImages);
        for(let i=0;i<urls.length&&live;i+=3){
          const next=await Promise.all(urls.slice(i,i+3).map(url=>invoke<string>('game_picture',{url}).catch(()=>'')));
          if(live)images=[...images,...next.filter(Boolean)];
        }
      }
    }catch{ /* The local record and cover remain available offline. */ }
    finally{loading=false}
  }
  onMount(()=>{void load();return ()=>{live=false}});
</script>
{#if compatibility}
  <GameCompatibility assessment={compatibility}/>
{:else if compatibilityUnavailable}
  <p class="unavailable" role="status">Launch and save details unavailable. Check the card and game file, then reopen this game.</p>
{/if}
{#if info.facts.length||info.about||app||images.length||loading}
  <section class="preview">
    {#if app}<p>{essentials.find(([slug])=>slug===app?.slug)?.[2]||app.description}</p>
      <small>By {app.author} · {app.systems.join(' / ')} · Universal-DB</small>
    {/if}
    {#if info.about}
      <p>{expanded||info.about.length<=400?info.about:info.about.slice(0,400).replace(/\s+\S*$/,'')+'…'}</p>
      {#if info.about.length>400}<button onclick={()=>expanded=!expanded}>{expanded?'Show less':'Read more'}</button>{/if}
    {/if}
    {#if info.facts.length}
      <div class="facts">{#each info.facts as [label,value]}<div><small>{label}</small><strong>{value}</strong></div>{/each}</div>
    {/if}
    <Gallery {images} title={item.name} banner={app?.banner}/>
    {#if loading}<small role="status">Looking for details and screenshots…</small>{/if}
    {#if data}
      <small>{#if info.article}<a href={info.article} onclick={openReference} target="_blank" rel="noreferrer">Wikipedia contributors · {data.name}</a> · adapted under <a href="https://creativecommons.org/licenses/by-sa/4.0/" onclick={openReference} target="_blank" rel="noreferrer">CC BY-SA 4.0</a> {/if}
        {#if data.store} · 3DS eShop archive via 3DSDBAPI{/if}
        {#if !data.snap&&data.images.length&&!data.store?.count} · <a href={data.link} onclick={openReference} target="_blank" rel="noreferrer">Nintendo Life</a>{/if}
        {#if data.snap} · <a href="https://github.com/libretro-thumbnails/Nintendo_-_Nintendo_DS" onclick={openReference} target="_blank" rel="noreferrer">Libretro Thumbnails</a>{/if}</small>
      {#if linkError}<small role="alert">{linkError}</small>{/if}
    {/if}
  </section>
{/if}
<style>
  .unavailable{margin-top:16px;color:var(--note);font-size:14px}
  .preview{display:grid;gap:12px;margin:18px 0 0;line-height:1.55;font-size:14px}
  .facts{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:15px;padding:18px;border-radius:14px;background:var(--rail)}
  .facts div{display:grid;align-content:start}
  small{color:var(--note);font-size:12px}p{margin:0}
  button,a{font:inherit;background:none;border:0;padding:0;justify-self:start;color:var(--accent);cursor:pointer}
</style>
