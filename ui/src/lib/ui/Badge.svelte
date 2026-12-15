<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    tone?: 'neutral' | 'accent' | 'warn' | 'danger' | 'info';
    children: Snippet;
  }

  let { tone = 'neutral', children }: Props = $props();
</script>

<span class={`badge ${tone}`}>
  {@render children()}
</span>

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    line-height: 1.4;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
  }

  .badge.accent {
    background: var(--accent-soft-bg);
    border-color: var(--accent-soft-border);
    color: var(--accent-soft-text);
  }

  .badge.warn {
    background: var(--warn-bg);
    border-color: var(--warn-border);
    color: var(--warn-text);
  }

  .badge.danger {
    background: var(--danger-bg);
    border-color: var(--danger-border);
    color: var(--danger-text);
  }

  .badge.info {
    background: var(--info-bg);
    border-color: var(--info-border);
    color: var(--info-text);
  }
</style>
