<script lang="ts">
  import type { Snippet } from 'svelte';
  import Spinner from './Spinner.svelte';

  interface Props {
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
    size?: 'xs' | 'sm' | 'md';
    disabled?: boolean;
    loading?: boolean;
    type?: 'button' | 'submit';
    ariaLabel?: string;
    onclick?: () => void;
    children: Snippet;
  }

  let {
    variant = 'secondary',
    size = 'sm',
    disabled = false,
    loading = false,
    type = 'button',
    ariaLabel,
    onclick,
    children,
  }: Props = $props();
</script>

<button
  {type}
  disabled={disabled || loading}
  aria-label={ariaLabel}
  aria-busy={loading ? 'true' : undefined}
  class={`btn ${variant} ${size}`}
  {onclick}
>
  {#if loading}
    <Spinner size={size === 'xs' ? 12 : 14} />
  {/if}
  {@render children()}
</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border-radius: var(--ctrl-radius);
    border: 1px solid var(--border);
    background: var(--bg-surface);
    color: var(--text);
    font: inherit;
    font-weight: 550;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease, opacity 120ms ease;
    white-space: nowrap;
  }

  .btn.xs {
    height: var(--ctrl-h-xs);
    padding: 0 10px;
    font-size: var(--ctrl-font-xs);
  }

  .btn.sm {
    height: var(--ctrl-h-sm);
    padding: 0 12px;
    font-size: var(--ctrl-font-sm);
  }

  .btn.md {
    height: var(--ctrl-h-md);
    padding: 0 16px;
    font-size: var(--ctrl-font-md);
  }

  .btn:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: var(--border-strong);
  }

  .btn.primary {
    background: var(--accent-solid);
    border-color: var(--accent-solid);
    color: var(--accent-on-solid);
  }

  .btn.primary:hover:not(:disabled) {
    filter: brightness(0.95);
  }

  .btn.ghost {
    background: transparent;
    border-color: transparent;
  }

  .btn.ghost:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: transparent;
  }

  .btn.danger {
    background: var(--danger-bg);
    border-color: var(--danger-border);
    color: var(--danger-text);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
