<script lang="ts">
  import { HARDWARE_SETUP_OPTIONS, type HardwareSetupOption } from '../plans';
  import { isDsFlashcartTarget, type DeviceTarget } from '../types';
  import Icon from '../ui/Icon.svelte';

  let { allowSetup=false, usbReader=false, modelsOnly=false,onConfirm, onDismiss, onIdentify, inspected }: {
    allowSetup?:boolean;
    usbReader?:boolean;
    modelsOnly?:boolean;
    onConfirm: (target: DeviceTarget) => void;
    onDismiss: () => void;
    onIdentify: () => void;
    inspected: boolean;
  } = $props();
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
    {#if flashcart || modelsOnly}
      <ul>{#each choice.visualCues as cue}<li>{cue}</li>{/each}</ul>
    {:else}
      <p>Use this setup for a console that already has boot9strap. If you’re unsure, check the console before continuing.</p>
    {/if}
    {#if choice.safetyWarning}<p class="notice warn">{choice.safetyWarning}</p>{/if}
    <button class="primary" onclick={() => choice && onConfirm(choice.target)}>
      {flashcart || modelsOnly ? 'This is my flashcart' : 'My 3DS has boot9strap'} <Icon name="arrow-right" />
    </button>
  </section>
{:else if flashcart || modelsOnly}
  <section class="view-enter">
    <button class="back" onclick={() => { if(modelsOnly) onDismiss(); else {flashcart = false; filter = '';} }}>← {modelsOnly?'Card tools':'All choices'}</button>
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
    <h2>What would you like to do?</h2>
    <p>Lens didn’t recognize a setup here. Any files already on this volume are unchanged.</p>
    <div class="options">
      <button onclick={onDismiss}>
        <div class="icon"><Icon name="shield-check" size={80} /></div>
        <strong>Do nothing</strong>Leave everything as it is
        <span>Dismiss <Icon name="chevron-right" /></span>
      </button>
      {#if allowSetup}
      <button onclick={() => flashcart = true}>
        <img src="/devices/flashcart.svg" alt="" />
        <strong>Set up a new card</strong>For a DS flashcart or linker
        <span>Choose a model <Icon name="chevron-right" /></span>
      </button>
      {:else if usbReader}
        <p>Lens sees a USB reader but can’t confirm the card type. Use Advanced to check for an existing setup. To prepare a blank card, use a reader that reports SD media.</p>
      {:else}
        <p>To start a new setup, insert an empty SD card in a recognized SD reader. Existing files are left untouched.</p>
      {/if}
    </div>
    <details open={inspected}>
      <summary>Advanced</summary>
      {#if inspected}
        <p role="status">No supported setup found after inspection.</p>
      {:else}
        <button onclick={onIdentify}><Icon name="search" /> Identify card</button>
      {/if}
      {#if allowSetup}<button onclick={() => choice = HARDWARE_SETUP_OPTIONS.find(o => o.target === 'nintendo_3ds')}>
        Set up a Nintendo 3DS console SD
      </button>{/if}
    </details>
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
  .options button {display:flex;flex-direction:column;align-items:center;background:#e6eeea;color:#192321;padding:28px 16px;border-radius:20px;gap:6px}
  .options button+button {background:#ffe5d4}
  .options img,.icon {width:clamp(112px,17vh,166px);aspect-ratio:1;margin-bottom:10px}
  .icon {display:grid;place-items:center;color:#476357}
  details {color:var(--text-secondary);font-size:14px}
  summary {cursor:pointer;width:fit-content;margin:auto}
  details button {display:flex;align-items:center;gap:6px;margin:10px auto 0;padding:6px 12px}
  details button:hover {text-decoration:underline}
  .options strong {font-size:22px;letter-spacing:-.03em}
  span,.primary {display:flex;align-items:center;gap:14px;font-weight:600;margin-top:24px;color:#345b46}
  .options button+button span {color:#963d14}
  .options button:hover,.models button:hover {box-shadow:inset 0 0 0 2px var(--accent-solid)}
  .choice {max-width:580px}
  .choice img {margin:12px 0;border-radius:12px}
  .back,.kicker {color:var(--accent);padding:4px 0;font-weight:600}
  .back:hover {text-decoration:underline}
  .primary {background:var(--accent-solid);color:var(--accent-on-solid);padding:13px 22px}
  input {width:100%;padding:14px;background:var(--bg-subtle);border:1px solid var(--border)}
  .models button {background:var(--bg-subtle);padding:14px;text-align:left;font-weight:600}
  .models img {width:100%;display:block;margin-bottom:10px}
  @media (prefers-color-scheme: dark) {
    .options button {background:#203a32;color:#e5fff5}
    .options button+button {background:#412e24}
    .options span,.icon {color:#b3f4dc}
    .options button+button span {color:#ffc49c}
  }
</style>
