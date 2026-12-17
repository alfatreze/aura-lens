<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    locked?: boolean;
    title: string;
    onclose: () => void;
    children: Snippet;
  }

  let { open, locked = false, title, onclose, children }: Props = $props();
  const titleId = $props.id();
  let dialogEl: HTMLDialogElement | undefined = $state();

  let trigger: HTMLElement | null = null;
  $effect(() => {
    if (!dialogEl) return;
    if (open && !dialogEl.open) {
      trigger = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      dialogEl.showModal();
    } else if (!open && dialogEl.open) {
      dialogEl.close();
    }
  });

  function handleClose() {
    if (dialogEl) {
      dialogEl.returnValue = '';
    }
    if (trigger?.isConnected) trigger.focus({preventScroll:true});
    trigger = null;
    if (open) onclose();
  }
</script>

<dialog bind:this={dialogEl} aria-labelledby={titleId} oncancel={(event) => { if (locked) event.preventDefault(); }} onclose={handleClose}>
  <div class="modal-shell">
    <header class="modal-header">
      <h2 id={titleId}>{title}</h2>
      <Button variant="ghost" size="xs" disabled={locked} onclick={() => dialogEl?.close()}>
        <Icon name="x" size={14} />
        Close
      </Button>
    </header>
    <div class="modal-body">
      {@render children()}
    </div>
  </div>
</dialog>

<style>
  .modal-shell {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 56px);
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .modal-header h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 650;
  }

  .modal-body {
    padding: 16px 18px;
    overflow: auto;
  }
</style>
