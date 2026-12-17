<script lang="ts">
  import { copySaves, type SaveSource, type Receipt } from '../consoleSaves';
  import { formatBytes } from '../types';
  import { revealInFinder } from '../api';
  import Button from './Button.svelte';
  import Modal from './Modal.svelte';
  let {source,paths,busy=$bindable(false),disabled=false,encrypted=false,label=''}:{
    source:SaveSource; paths:string[];busy?:boolean;disabled?:boolean;encrypted?:boolean;label?:string;
  }=$props();
  let receipt=$state<Receipt|null>(null);
  let error=$state('');
  let opened=$state(false);
  async function copy() {
    if (disabled || busy || !paths.length) return;
    busy=true; error=''; receipt=null;
    try {
      receipt=await copySaves(source,paths);
      opened=!!receipt;
    } catch(e) {error=String(e);opened=true;}
    finally {busy=false;}
  }
</script>
<Button disabled={disabled || busy || !paths.length} onclick={copy}>
  {label||(paths.length>1 ? 'Back up '+paths.length+' to Mac…' : 'Back up to Mac…')}
</Button>
<Modal open={opened} title={receipt?'Backup verified':'Couldn’t copy saves'} onclose={() => opened=false}>
  {#if receipt}
    <p>{receipt.files} {receipt.files===1?'file':'files'} · {formatBytes(receipt.bytes)} · SHA-256 checked</p>
    <p>{source.address ? 'Secure Air Sync left your saves on the console.' : 'The original stays on the card.'} Changes won’t sync to this backup.</p>
    <p class="path">{receipt.folder}</p>
    {#if encrypted}<p>Encrypted 3DS saves depend on the original system. Keep a full card backup too.</p>{/if}
    <Button onclick={async () => {try {await revealInFinder(receipt!.folder);} catch(e){error=String(e);}}}>Show in Finder</Button>
  {/if}
  {#if error}<p class="notice danger" role="alert">{error}</p>{/if}
</Modal>
<style>.path {overflow-wrap:anywhere;font-family:ui-monospace,monospace}</style>
