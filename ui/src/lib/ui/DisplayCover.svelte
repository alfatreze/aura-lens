<script lang="ts">
  import { type Cover, displayCover, coverMode, isShop } from '../covers';
  import type { LibraryItem } from '../library';
  import Icon from './Icon.svelte';
  let { item }: {item: LibraryItem} = $props();
  let host = $state<HTMLSpanElement>();
  let revision=$state(0);
  const mode=$derived.by(()=>{void revision;return coverMode(item)});

  $effect(()=>{
    const code=item.code;
    if(!isShop(item))return;
    const onCover=(e:Event)=>{if((e as CustomEvent).detail===code)revision++};
    window.addEventListener('lens-cover',onCover);
    return ()=>window.removeEventListener('lens-cover',onCover);
  });
  $effect(()=>{
    const current=item;
    if(current.group!=='games')return;
    const refresh=(e:Event)=>{
      if((e as CustomEvent).detail!=='wikipedia'||isShop(current))revision++;
    };
    window.addEventListener('lens-cover-refresh',refresh);
    return ()=>window.removeEventListener('lens-cover-refresh',refresh);
  });
  let high = $state<Cover | null>(null);
  const alternate=$derived(mode!=='standard'&&isShop(item)&&high?.source!=='GameTDB');
  $effect(() => {
    void revision;
    const current = item, option=mode;
    high = null;
    if (!host) return;
    let cancelled = false;
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      void displayCover(current,option).then(data => { if (!cancelled) high = data; });
    }, {rootMargin:'320px'});
    observer.observe(host);
    return () => {cancelled = true; observer.disconnect();};
  });
</script>
<span class="image" bind:this={host}>
  {#if alternate&&(high||item.icon)}
    {@const art=high?.src||item.icon||''}
    <img class="wash" src={art} alt=""/>
    <img class="key" class:small={!high} src={art} alt="" title={high?'Game artwork via Wikipedia':'Original icon from card'}/>
  {:else if high || item.cover}
    <img src={high?.src || item.cover || ''} alt="" title={high ? 'High-resolution cover · GameTDB' : 'Cover from card'} />
    {#if item.icon}<img class="inset" src={item.icon} alt="" />{/if}
  {:else if item.icon}<img class="native" src={item.icon} alt="" />
  {:else}<Icon name={item.kind === 'package' ? 'package' : item.kind === 'app' ? 'layers' : 'gamepad'} size={26}/>{/if}
</span>
<style>
  .image {display:grid;place-items:center;position:relative;width:100%;height:100%;overflow:hidden;aspect-ratio:1;background:color-mix(in srgb,var(--accent) 7%,var(--paper));color:var(--accent);border-radius:inherit}
  img {width:100%;height:100%;object-fit:contain;min-width:0;min-height:0}
  .wash{position:absolute;inset:0;object-fit:cover;filter:blur(13px) saturate(1.3);transform:scale(1.4)}
  .key{position:absolute;inset:0;object-fit:contain;filter:drop-shadow(0 1px 5px #0003)}
  .key.small{inset:15%;width:70%;height:70%;border-radius:16%;box-shadow:0 3px 10px #0003}
  .native {width:60%;height:60%;image-rendering:pixelated}
  .inset {position:absolute;bottom:5%;right:5%;width:26%;height:26%;border-radius:15%;box-shadow:0 1px 4px #0006}
</style>
