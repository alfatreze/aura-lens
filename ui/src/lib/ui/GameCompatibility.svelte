<script lang="ts">
  import type {GameCompatibility} from '../batch';
  let {assessment,compact=false}:{
    assessment:GameCompatibility;compact?:boolean;
  }=$props();
</script>

<details class:compact open={!compact}>
  <summary class:attention={assessment.attention}>
    <span>Launch</span> {assessment.launch}
    <span class="second">Save</span> {#if assessment.player}{assessment.player} · {/if}{assessment.save_label ?? 'Check first'}
  </summary>
  <div>
    <p>{assessment.detail}</p>
    <p>{assessment.save}</p>
    {#if assessment.save_path}<code>/{assessment.save_path}</code>{/if}
  </div>
</details>

<style>
  details{margin-top:16px;border-radius:12px;padding:12px 16px;background:var(--rail);font-size:14px;line-height:1.55;overflow-wrap:anywhere}
  summary{cursor:pointer;color:var(--accent);font-weight:600}
  summary span{color:var(--note);font-weight:450;margin-right:3px}
  .second{margin-left:10px}
  div{display:grid;gap:4px;padding-top:6px}
  p{margin:0;color:inherit}
  code{font-size:.92em;white-space:pre-wrap}
  .compact{margin-top:3px;font-size:13px;background:none;padding:0}
  .compact summary span{color:var(--quiet)}
  .compact .attention{color:#ffdc95}
  .compact div{color:var(--quiet)}
</style>
