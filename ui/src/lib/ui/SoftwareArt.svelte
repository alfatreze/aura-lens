<script lang="ts">
  import SoftwareArt from './SoftwareArt.svelte';
  // Native artwork takes priority. The small illustrated tiles also work offline on a blank card.
  let {kind, native, preview}: {kind:string; native?: string|null; preview?: string} = $props();
</script>

{#if kind==='apps'}
  <span class="folder" aria-hidden="true">
    <i class="back"></i>
    <i class="left"><SoftwareArt kind="Anemone3DS"/></i>
    <i class="right"><SoftwareArt kind="FTPD"/></i>
    <i class="front"><SoftwareArt kind="Checkpoint"/></i>
    <i class="pocket"></i>
  </span>
{:else if kind==='launcher'}
  <span class="launcher" aria-hidden="true">
    <img src="/devices/console.svg" alt=""/>
    {#if native}<img class="stamp" src={native} alt=""/>{/if}
  </span>
{:else if kind==='system'}
  <svg viewBox="0 0 140 96" aria-hidden="true">
    <g transform="rotate(-10 60 49)">
      <path d="M25 14h65v72H25z" fill="#874025"/>
      <path d="M32 6v83m12-83v83m12-83v83m12-83v83m12-83v83M14 24h84M14 36h84M14 48h84M14 60h84M14 72h84" stroke="#ef9a48" stroke-width="6" stroke-linecap="round"/>
      <rect x="18" y="12" width="76" height="76" rx="10" fill="#202040"/>
      <rect x="18" y="8" width="76" height="76" rx="10" fill="#494584"/>
      <rect x="26" y="16" width="60" height="60" rx="7" fill="#30285e"/>
      <path d="M51 25a22 22 0 1 0 25 27A21 21 0 0 1 51 25" fill="#ffdd80"/>
      <path d="m67 23 3 8 8 3-8 3-3 8-3-8-8-3 8-3Z" fill="#fff5c3"/>
    </g>
    <g transform="rotate(10 105 65)">
      <path d="m104 37 25 8v17q0 19-25 30-25-11-25-30V45Z" fill="#9d4929"/>
      <path d="m104 33 25 8v17q0 19-25 30-25-11-25-30V41Z" fill="#f88543"/>
      <path d="m92 59 8 8 16-18" fill="none" stroke="#fff9df" stroke-width="6" stroke-linejoin="round" stroke-linecap="round"/>
    </g>
  </svg>
{:else if native || preview}
  <img class:native={!!native} src={native||preview} alt=""/>
{:else}
  <svg viewBox="0 0 64 64" aria-hidden="true">
    {#if kind==='Checkpoint'}
      <rect width="64" height="64" rx="14" fill="#273966"/>
      <path fill="#90dbff" d="M14 12h28l9 9v32H14z"/>
      <path fill="#345389" d="M21 12h19v14H21zM20 33h25v20H20z"/>
      <path d="m26 42 5 5 9-10" stroke="#f6fffa" stroke-width="4" fill="none"/>
    {:else if kind==='Universal-Updater'}
      <rect width="64" height="64" rx="14" fill="#3c62ce"/>
      <circle cx="32" cy="32" r="23" fill="#739aff"/>
      <path d="M32 15v23m-10-9 10 10 10-10M17 43v6h30v-6" fill="none" stroke="white" stroke-width="5" stroke-linejoin="round"/>
    {:else if kind==='Anemone3DS'}
      <rect width="64" height="64" rx="14" fill="#613186"/>
      {#each [0,60,120,180,240,300] as angle}
        <ellipse cx="32" cy="18" rx="8" ry="11" fill={angle%120?'#ff8baf':'#ffc4df'} transform={'rotate('+angle+' 32 32)'}/>
      {/each}
      <circle cx="32" cy="32" r="9" fill="#ffdc74"/>
    {:else if kind==='FTPD'}
      <rect width="64" height="64" rx="14" fill="#116957"/>
      <path fill="#77ebbd" d="M9 29h18l5 6h23v18H9z"/>
      <path d="M14 19q18-17 36 0M22 26q10-9 20 0" stroke="#fffde1" fill="none" stroke-width="5" stroke-linecap="round"/>
    {:else if kind==='FBI'}
      <rect width="64" height="64" rx="14" fill="#e1efff"/>
      <path fill="#3870ce" d="m32 8 23 12v24L32 56 9 44V20z"/>
      <path fill="none" stroke="white" stroke-width="3" d="m9 20 23 12 23-12M32 32v24M21 14l22 12v10"/>
    {:else}
      <rect width="64" height="64" rx="14" fill="#0288bb"/>
      <path d="M0 37q12-8 32 0t32 0v15q0 12-14 12H14Q0 64 0 52Z" fill="#5edfe8"/>
      <path d="m11 30 21-18 21 18h-6v17H36V35h-8v12H17V30z" fill="white"/>
    {/if}
  </svg>
{/if}
<style>
  svg,img,.launcher,.folder {display:block;width:100%;height:100%;object-fit:contain}
  .launcher,.folder {position:relative}
  .launcher>img:first-child {transform:translateX(6%)}
  .stamp {position:absolute;bottom:2%;right:5%;width:auto;height:44%;border-radius:20%;box-shadow:0 2px 0 2px #332c62}
  .native,.stamp {image-rendering:pixelated}
  .native {border-radius:21%}
  .folder i {position:absolute;display:block}
  .back,.pocket {inset:30% 10% 6%;background:#167961;border-radius:9px;box-shadow:0 3px #145344}
  .back:before {content:'';position:absolute;top:-17%;left:0;background:inherit;width:46%;height:40%;border-radius:8px}
  .left,.right,.front {width:39%;height:auto;aspect-ratio:1;border-radius:24%;box-shadow:0 0 0 2px #effff7}
  .left {left:8%;top:19%;transform:rotate(-13deg)}
  .right {right:8%;top:17%;transform:rotate(14deg)}
  .front {left:30%;top:4%}
  .pocket {inset:52% 8% 6%;background:#61cca7;border-top:3px solid #a2f9ce}
  .pocket:after {content:'';position:absolute;inset:39% 37%;background:#14765d;border-radius:5px}
</style>
