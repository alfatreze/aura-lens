<script lang="ts">
  import { portraitSets } from '../players';
  let { id, set = 'pixel', photo = '', size = 56 }: { id: number; set?: string; photo?: string; size?: number } = $props();
  const sheet = $derived(portraitSets.find(s => s.id === set) ?? portraitSets[0]);
  const slot = $derived(id % 12);
</script>
<span class="face" aria-hidden="true" style:width={size + 'px'} style:height={size + 'px'}>
  {#if photo}<img src={photo} alt="" />
  {:else}
    <span class="crop" style:background-image={'url(' + sheet.url + ')'} style:transform={sheet.id === 'pixel' ? 'translateY(-3%)' : 'none'} style:background-position={(slot % 4) * 100 / 3 + '% ' + Math.floor(slot / 4) * 50 + '%'}></span>
  {/if}
</span>
<style>
  .face {border-radius:50%;overflow:hidden;flex:none;display:inline-grid;place-items:center;background:white;box-shadow:0 0 0 1px #17211d10}
  .crop {display:block;width:90%;height:90%;background-size:400% 300%;background-repeat:no-repeat}
  img {width:100%;height:100%;object-fit:cover}
</style>
