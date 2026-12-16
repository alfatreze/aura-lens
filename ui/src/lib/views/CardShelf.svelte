<script lang="ts">
  import { HARDWARE_SETUP_OPTIONS, type HardwareSetupOption } from '../plans';
  import { isDsFlashcartTarget, type DeviceTarget } from '../types';
  import Icon from '../ui/Icon.svelte';

  let { onConfirm }: { onConfirm: (target: DeviceTarget) => void } = $props();
  let flashcart = $state(false);
  let choice = $state<HardwareSetupOption | undefined>();
  let filter = $state('');
  const carts = HARDWARE_SETUP_OPTIONS.filter(o => isDsFlashcartTarget(o.target));
  const models = $derived(carts.filter(o => [o.title, ...o.labelDomains, ...o.visualCues]
    .join(' ').toLowerCase().includes(filter.trim().toLowerCase())));
</script>

{#if choice}
  <section class="choice view-enter">
    <button class="back" onclick={() => choice = undefined}>← Back</button>
    <p class="kicker">Confirm hardware</p>
    <h2>{choice.title}</h2>
    <img src={choice.previewImage} alt="" width="270" />
    <p>{choice.sdRequirement}</p>
    {#if flashcart}
      <ul>{#each choice.visualCues as cue}<li>{cue}</li>{/each}</ul>
    {:else}
      <p>Use this setup for a console that already has boot9strap. If you’re unsure, check the console before continuing.</p>
    {/if}
    {#if choice.safetyWarning}<p class="notice warn">{choice.safetyWarning}</p>{/if}
    <button class="primary" onclick={() => choice && onConfirm(choice.target)}>
      {flashcart ? 'This is my flashcart' : 'My 3DS has boot9strap'} <Icon name="arrow-right" />
    </button>
  </section>
{:else if flashcart}
  <section class="view-enter">
    <button class="back" onclick={() => { flashcart = false; filter = ''; }}>← All choices</button>
    <h2>Which flashcart do you have?</h2>
    <p>Match the label and revision on the cartridge.</p>
    <input type="search" aria-label="Find a flashcart" placeholder="Search by model or label website" bind:value={filter} />
    <div class="models">
      {#each models as option}
        <button onclick={() => choice = option}><img src={option.previewImage} alt="" />{option.title}</button>
      {:else}
        <p>No match. Check the label or try another search.</p>
      {/each}
    </div>
  </section>
{:else}
  <section class="shelf view-enter">
    <h2>What would you like to set up?</h2>
    <p>Choose where this empty card will go. Nothing will be written yet.</p>
    <div class="options">
      <button onclick={() => choice = HARDWARE_SETUP_OPTIONS.find(o => o.target === 'nintendo_3ds')}>
        <img src="/devices/console.svg" alt="" />
        <strong>Nintendo 3DS</strong>SD card inside the console
        <span>Prepare console SD <Icon name="chevron-right" /></span>
      </button>
      <button onclick={() => flashcart = true}>
        <img src="/devices/flashcart.svg" alt="" />
        <strong>DS flashcart</strong>microSD inside a cartridge
        <span>Choose a flashcart <Icon name="chevron-right" /></span>
      </button>
    </div>
  </section>
{/if}

<style>
  section {max-width:780px;margin:12px auto;color:var(--text)}
  .shelf {text-align:center;padding-top:clamp(8px,5vh,68px)}
  h2 {font-size:clamp(24px,2.7vw,34px);line-height:1.16;letter-spacing:-.04em;margin:12px 0}
  p {color:var(--text-secondary);font-size:16px}
  button,input {font:inherit;color:inherit;border:none;border-radius:12px}
  button {cursor:pointer;background:transparent}
  .options,.models {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:18px;margin:32px auto}
  .options button {display:flex;flex-direction:column;align-items:center;background:#eae8ff;color:#192321;padding:28px 16px;border-radius:20px;gap:6px}
  .options button+button {background:#ffe5d4}
  .options img {width:clamp(135px,21vh,197px);margin-bottom:10px}
  .options strong {font-size:22px;letter-spacing:-.03em}
  span,.primary {display:flex;align-items:center;gap:14px;font-weight:600;margin-top:24px;color:#4337aa}
  .options button+button span {color:#963d14}
  .options button:hover,.models button:hover {box-shadow:inset 0 0 0 2px var(--accent)}
  .choice {max-width:580px}
  .choice img {margin:12px 0;border-radius:12px}
  .back,.kicker {color:var(--accent);padding:4px 0;font-weight:600}
  .back:hover {text-decoration:underline}
  .primary {background:var(--accent-solid);color:var(--accent-on-solid);padding:13px 22px}
  input {width:100%;padding:14px;background:var(--bg-subtle);border:1px solid var(--border)}
  .models button {background:var(--bg-subtle);padding:14px;text-align:left;font-weight:600}
  .models img {width:100%;display:block;margin-bottom:10px}
</style>
