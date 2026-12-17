<script lang="ts">
  import { proposePlansForCard, safetyNoticeForTarget, type ProposedPlan } from '../plans';
  import type { CardReport } from '../types';
  import Icon from '../ui/Icon.svelte';

  let { report, onPlan, onMore }: {
    report: CardReport;
    onPlan: (plan: ProposedPlan) => void;
    onMore: () => void;
  } = $props();

  const plans = $derived(proposePlansForCard(report).filter(p => p.steps.length > 0));
  const caution = $derived(safetyNoticeForTarget(report.target));
  const consoleSD = $derived(report.target === 'nintendo_3ds');
</script>

<section class="view-enter">
  <div>
    <h2>{consoleSD ? 'Prepare your console SD' : 'Choose a startup menu'}</h2>
    <p>{consoleSD ? 'For a console with boot9strap already installed.' : 'Choose what you want to open when the cartridge starts.'}</p>
    <p>You’ll review the files before Lens writes to this card.</p>
    {#if caution}<p class={`notice ${caution.severity}`}>{caution.body}</p>{/if}
  </div>
  <div>
    {#each plans as plan}
      <button onclick={() => onPlan(plan)}>
        <img src={plan.previewImage} alt="" />
        <span><strong>{plan.title}</strong><small>{plan.bestFor}</small></span>
        <Icon name="chevron-right" />
      </button>
    {:else}
      <p>There’s no guided install for this model. Check the hardware notes before continuing.</p>
    {/each}
    {#if report.detected_target!=='unknown'}<button class="more" onclick={onMore}>View software details <Icon name="arrow-right" /></button>{/if}
  </div>
</section>
<style>
  section {display:grid;grid-template-columns: 35% 1fr;gap:7%;align-items:center;margin:8vh auto;max-width:960px}
  h2 {font-size:clamp(28px,3.2vw,40px);line-height:1.16;letter-spacing:-.04em;margin:0}
  p {color:var(--text-muted);font-size:16px}
  button {display:flex;align-items:center;text-align:left;width:100%;gap:16px;background:none;border:0;border-bottom:1px solid var(--border);color:white;cursor:pointer;padding:22px 4px;font:inherit}
  button:hover {background:var(--bg-hover)}
  span {flex:1}
  strong {font-size:17px}
  small {display:block;margin-top:6px;color:var(--text-muted);font-size:14px}
  img {width:27%;border-radius:8px}
  .more {color:var(--accent);border:0}
</style>
