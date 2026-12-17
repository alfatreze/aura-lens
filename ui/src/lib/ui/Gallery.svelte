<script lang="ts">
  let {images,title,banner=''}:{images:string[];title:string;banner?:string}=$props();
  let selected=$state('');
  let failed=$state<string[]>([]);
  const valid=$derived(images.filter(url=>url&&!failed.includes(url)));
  const current=$derived(valid.includes(selected)?selected:valid[0]);
</script>
{#if current}
  <section aria-label="Screenshots">
    <strong>Screenshots</strong>
    <div class="frame"><img src={current} alt={title+' screenshot '+(valid.indexOf(current)+1)} referrerpolicy="no-referrer" onerror={()=>failed=[...failed,current]}/></div>
    {#if valid.length>1}
      <div class="strip">
        {#each valid as src,i}
          <button aria-pressed={src===current} aria-label={'Screenshot '+(i+1)} onclick={()=>selected=src}>
            <img {src} alt="" referrerpolicy="no-referrer" onerror={()=>failed=[...failed,src]}/>
          </button>
        {/each}
      </div>
    {/if}
  </section>
{:else if banner&&!failed.includes(banner)}
  <img class="banner" src={banner} alt={title+' banner'} referrerpolicy="no-referrer" onerror={()=>failed=[...failed,banner]}/>
{/if}
<style>
  section{display:grid;gap:9px;min-width:0;margin:6px 0}
  .frame{border-radius:14px;overflow:hidden;background:var(--rail);display:grid;place-items:center}
  img{display:block;width:100%;height:100%;object-fit:contain}
  .frame img{max-height:304px;max-width:100%;width:auto;height:auto;min-width:0}
  .strip{display:flex;gap:8px;overflow:auto;padding-bottom:4px}
  button{border:2px solid transparent;flex:0 0 84px;height:60px;background:var(--rail);padding:3px;cursor:pointer;border-radius:9px}
  button[aria-pressed=true]{border-color:var(--accent)}
  .banner{background:var(--rail);max-height:145px;border-radius:12px}
</style>
