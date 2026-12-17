<script lang="ts">
  import {invoke,isTauriRuntime} from '../api';
  import {formatBytes} from '../types';
  import {onMount} from 'svelte';
  import {secureAddress, validSecureKey} from '../transfer';
  import {remembered,saveAddress,sharedAir,useAir,shareAir,clearAir} from '../airSession';

  let {address=$bindable(''),code=$bindable(''),disabled=false,lockedAddress=false,onedit}:{
    address?:string;code?:string;disabled?:boolean;lockedAddress?:boolean;onedit?:()=>void;
  }=$props();
  let addresses=$state<string[]>([]);
  let checking=$state(false);
  let error=$state('');
  let live=false;
  async function verify(){
    if(!host||!valid||checking)return;
    const dest=host,secret=code,previous=$sharedAir;
    error=''; checking=true;
    try{
      if(!isTauriRuntime()){error='Open Lens on your Mac to verify this session.';return}
      const [model,free,build]=await invoke<[string,number,number|null]>('verify_air',{address:dest,key:secret});
      if(!live||host!==dest||code!==secret||previous!==$sharedAir)return;
      const name=model==='new3ds'?'New 3DS family':model==='old3ds'?'Original 3DS family':'Nintendo 3DS';
      shareAir(dest,secret,name+' · '+formatBytes(free)+' free at pairing',build);
    }catch{error='Couldn’t verify this session. Check the key and make sure Aura is ready.'}
    finally{checking=false}
  }
  let problem=$state(false);
  const host=$derived(secureAddress(address));
  const saved=$derived(!!host&&addresses.includes(host));
  const valid=$derived(validSecureKey(code));
  const current=$derived($sharedAir && (!lockedAddress || $sharedAir.host===host) ? $sharedAir : null);
  const same=$derived(!!current && current.host===host && current.key===code);
  const count=$derived(code.replace(/[ -]/g,'').length);
  onMount(()=>{live=true;addresses=remembered();useAir();return ()=>{live=false}});
  function changeHost(value:string){
    error='';address=value; code='';problem=false;onedit?.();
  }
  function toggle(){
    problem=!saveAddress(address,saved);
    if(!problem)addresses=remembered();
  }
  function reuse(){
    const pair=useAir(lockedAddress?address:'');
    if(!pair)return;
    address=pair.host;code=pair.key;onedit?.();
  }
</script>
<div class="air">
  <small>On your 3DS, open Aura → Installer → Air Sync → Open Secure Air Sync. Keep that screen open.</small>
  {#if current && !same}
    <button class="reuse" type="button" {disabled} onclick={reuse}>Use session · {current.host}</button>
  {/if}
  {#if addresses.length&&!lockedAddress}
    <div class="saved">
      {#each addresses as item}
        <button type="button" {disabled} aria-pressed={item===host} onclick={()=>changeHost(item)}>{item.replace(/:5002$/,'')}</button>
      {/each}
    </div>
  {/if}
  <div class="fields">
    <label>Console address
      <input placeholder="192.168.1.20" autocomplete="off" disabled={disabled||lockedAddress} spellcheck="false" value={address} oninput={e=>changeHost(e.currentTarget.value)}/>
    </label>
    <label>Pairing key
      <input type="password" maxlength="64" {disabled} spellcheck="false" autocomplete="off" placeholder="26 letters and numbers" value={code} oninput={e=>{error='';code=e.currentTarget.value;onedit?.()}}/>
    </label>
  </div>
  {#if address&&!host}<small>Use the private IP address shown on your console.</small>{/if}
  {#if code&&!valid}<small>{count<26?count+' of 26 characters':'Check the key shown in Aura.'} Spaces and dashes are optional.</small>{/if}
  <div class="options">
    {#if host}<button type="button" {disabled} onclick={toggle}>{saved?'Forget address':'Remember address'}</button>{/if}
    {#if same}
      <button type="button" {disabled} onclick={()=>{clearAir();code='';onedit?.()}}>Clear shared key</button>
    {:else if valid&&host}
      <button type="button" disabled={disabled||checking} onclick={verify}>{checking?'Verifying…':'Verify and reuse key for up to 15 min'}</button>
    {/if}
  </div>
  {#if error}<small role="alert">{error}</small>{/if}
  {#if same&&current?.info}<small role="status">{current.info}</small>{/if}
  {#if problem}<small role="alert">Lens couldn’t update saved addresses on this Mac.</small>{/if}
  <small>Only addresses can be saved on this Mac. Lens keeps a shared key in memory for up to 15 minutes. Closing the receiver ends access.</small>
</div>
<style>
  .air{display:grid;min-width:0;gap:10px;flex:1 1 100%;width:100%;font-size:14px}
  .fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(158px,100%),1fr));gap:12px}
  label{display:grid;font-weight:600;gap:6px;min-width:0}
  input,button{font:inherit;color:inherit;background:transparent;border:0;text-align:left}
  input{font-weight:400;background:var(--paper);padding:10px;border:1px solid var(--rule);border-radius:8px;min-width:0;width:100%;color:var(--ink)}
  button{font-weight:650;cursor:pointer;padding:4px 0}
  button:disabled{opacity:.55;cursor:default}
  small{font-size:13px;line-height:1.45;opacity:.82}
  .saved,.options{display:flex;flex-wrap:wrap;gap:8px 14px;font-size:13px}
  .options:empty{display:none}
  .options button{text-decoration:underline;text-underline-offset:3px}
  .saved button,.reuse{border:1px solid currentColor;border-radius:9px;padding:8px 12px}
  .saved [aria-pressed=true],.reuse{background:var(--mint,#baf6d1);color:#163d2f}
</style>
