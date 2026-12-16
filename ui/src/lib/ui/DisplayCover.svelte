<script lang="ts">
  import { displayCover } from '../covers';
  import type { LibraryItem } from '../library';
  import Icon from './Icon.svelte';
  let { item }: {item: LibraryItem} = $props();
  let host = $state<HTMLSpanElement>();
  let high = $state<string | null>(null);
  $effect(() => {
    const current = item;
    high = null;
    if (!host) return;
    let cancelled = false;
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      void displayCover(current).then(data => { if (!cancelled) high = data; });
    }, {rootMargin:'320px'});
    observer.observe(host);
    return () => {cancelled = true; observer.disconnect();};
  });
</script>
<span class="image" bind:this={host}>
  {#if high || item.cover}
    <img src={high || item.cover || ''} alt="" title={high ? 'High-resolution cover · GameTDB' : 'Cover from card'} />
    {#if item.icon}<img class="inset" src={item.icon} alt="" />{/if}
  {:else if item.icon}<img class="native" src={item.icon} alt="" />
  {:else}<Icon name={item.kind === 'package' ? 'package' : item.kind === 'app' ? 'layers' : 'gamepad'} size={26}/>{/if}
</span>
<style>
  .image {display:grid;place-items:center;position:relative;width:100%;height:100%;overflow:hidden;aspect-ratio:1;background:color-mix(in srgb,var(--accent) 7%,var(--paper));color:var(--accent);border-radius:inherit}
  img {width:100%;height:100%;object-fit:contain;min-width:0;min-height:0}
  .native {width:60%;height:60%;image-rendering:pixelated}
  .inset {position:absolute;bottom:5%;right:5%;width:26%;height:26%;border-radius:15%;box-shadow:0 1px 4px #0006}
</style>
