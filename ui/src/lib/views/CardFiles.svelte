<script lang="ts">
  import {formatBytes,type CardInventory,type ConfigFileEntry,type ConfigSaveReport,type EditableSetting} from '../types';
  import {fileGroups,fileInfo,currentValue,editValue,settingInfo} from '../cardFiles';
  import Modal from '../ui/Modal.svelte';
  import Icon from '../ui/Icon.svelte';
  import Button from '../ui/Button.svelte';
  let {inventory,onReadConfig,onSaveConfig,onReveal,cardPath}:{
    inventory:CardInventory; cardPath:string; onReveal:(path:string)=>void;
    onReadConfig:(path:string)=>Promise<string>;onSaveConfig:(path:string,content:string)=>Promise<ConfigSaveReport>;
  }=$props();
  const groups=$derived(fileGroups(inventory));
  const controls=$derived(inventory.configs.filter(c=>c.settings.length));
  let active=$state<ConfigFileEntry|null>(null);
  let busy=$state(false);
  let text=$state('');
  let original=$state('');
  let ready=$state(false);
  let editing=$state(false);
  let confirm=$state(false);
  let error=$state('');
  let finderError=$state('');
  let saved=$state<ConfigSaveReport|null>(null);
  const title=(c:ConfigFileEntry)=>c.kind==='luma_ini'?'Luma3DS settings':c.kind==='ysmenu_ini'?'YSMenu settings':c.title;
  const advanced=$derived(active?.settings.filter(s=>settingInfo(s).advanced)??[]);
  const dirty=$derived(text!==original);
  const choices:Record<string,string>={'off':'Off','before payloads':'Before startup tools','after payloads':'After startup tools'};
  async function show(path:string){
    finderError='';
    try{await onReveal(path)}catch(e){finderError=String(e)}
  }
  async function open(cfg:ConfigFileEntry){
    active=cfg;ready=editing=confirm=false;busy=true;text=original=error=finderError='';saved=null;
    try{text=original=await onReadConfig(cfg.rel_path);ready=true}
    catch(e){error=String(e)}
    finally{busy=false}
  }
  function update(s:EditableSetting,value:string){
    try{text=editValue(text,s.key,value);saved=null;error=''}
    catch(e){error=String(e)}
  }
  async function save(){
    if(!active||!ready||busy||!dirty)return;
    const cfg=active;
    busy=true;error='';saved=null;
    try{
      if(cfg.kind==='json')JSON.parse(text);
      if(await onReadConfig(cfg.rel_path)!==original)throw Error('The original file has changed. Close this window and reopen settings to load it again.');
      saved=await onSaveConfig(cfg.rel_path,text);
      original=text;editing=false;
    }catch(e){error=String(e)}
    finally{busy=false}
  }
  function close(){if(busy)return;if(dirty)confirm=true;else active=null}
</script>

{#snippet setting(s:EditableSetting)}
  {@const info=settingInfo(s)}
  {@const value=currentValue(text,s)}
  {@const yes=value!==null && /^(1|true|yes|on)$/i.test(value)}
  {@const toggle=s.kind.type==='boolean'||(s.kind.type==='choice'&&s.kind.options.includes('true'))}
  <div class="setting">
    <div><strong id={'label-'+s.key}>{info.label}</strong><small id={'help-'+s.key}>{info.help}</small></div>
    {#if value===null || (toggle&&!/^(1|0|on|off|true|false|yes|no)$/i.test(value))}
      <small>Check original file</small>
    {:else if toggle}
      <button role="switch" aria-checked={yes} aria-labelledby={'label-'+s.key} aria-describedby={'help-'+s.key}
        onclick={()=>update(s,/^[01]$/.test(value)?yes?'0':'1':/^(on|off)$/i.test(value)?yes?'off':'on':/^(yes|no)$/i.test(value)?yes?'no':'yes':yes?'false':'true')}></button>
    {:else if s.kind.type==='choice'}
      <select aria-labelledby={'label-'+s.key} aria-describedby={'help-'+s.key} {value} onchange={e=>update(s,e.currentTarget.value)}>
        {#each [...new Set([...s.kind.options,value])] as option}<option value={option}>{choices[option]||option}</option>{/each}
      </select>
    {:else}
      <input aria-labelledby={'label-'+s.key} aria-describedby={'help-'+s.key} {value} oninput={e=>update(s,e.currentTarget.value)}/>
    {/if}
  </div>
{/snippet}
<div class="files">
  <h2>Settings</h2>
  {#each controls as cfg}
    <button class="open" onclick={()=>open(cfg)} aria-haspopup="dialog">
      <span class="icon"><Icon name="sliders" size={22}/></span>
      <span><strong>{title(cfg)}</strong>
        <small>{cfg.kind==='luma_ini'?'Startup picture, game patches and system preferences':'Choose a startup game, reset shortcuts and game options'}</small>
      </span>
      <Icon name="chevron-right"/>
    </button>
  {:else}
    <p>No guided settings found on this card.</p>
  {/each}
  {#if groups.length}
    <h2>Files on this card</h2>
    <p>Expand a group to see what each file does. Finder selects the original without running or changing it.</p>
    {#if finderError && !active}<p class="notice danger" role="alert">{finderError}</p>{/if}
    {#each groups as group}
      <details class="group">
        <summary>
          <span class="icon"><Icon name={group.icon} size={20}/></span>
          <span><strong>{group.title}</strong><small>{group.note}</small></span>
          <span>{group.files.length}</span><span class="arrow"><Icon name="chevron-right"/></span>
        </summary>
        {#each group.files as file}
          {@const [name,note]=fileInfo(file)}
          {@const cfg=file.config}
          <div class="file">
            <div><strong>{name}</strong><small>{note}</small>
              <code>{file.rel_path} · {formatBytes(file.size_bytes)}</code>
            </div>
            {#if cfg}<Button onclick={()=>open(cfg)}>Inspect file</Button>{/if}
            <Button variant="ghost" onclick={()=>show(cardPath+'/'+file.rel_path)}>Show in Finder <Icon name="external-link" size={14}/></Button>
          </div>
        {/each}
      </details>
    {/each}
  {/if}
</div>

<Modal open={!!active} locked={busy||dirty} title={active?title(active):'Settings'} onclose={close}>
  {#if active}
    {@const cfg=active}
    {#if !ready && busy}<p>Reading settings…</p>
    {:else if ready}
      <div class="editor" inert={busy||confirm}>
        {#if !editing}
          {#each cfg.settings.filter(s=>!settingInfo(s).advanced) as s}{@render setting(s)}{/each}
          {#if advanced.length}
            <details><summary>Advanced startup options</summary>
              {#each advanced as s}{@render setting(s)}{/each}
            </details>
          {/if}
        {/if}
        <details open={!cfg.settings.length||editing}>
          <summary>{dirty?'Preview file':'Original file'}</summary>
          <code>{cfg.rel_path}</code>
          <textarea aria-label="Configuration text" readonly={!editing} value={text} oninput={e=>{text=e.currentTarget.value;saved=null}}></textarea>
          <footer>
            <Button variant="ghost" onclick={()=>show(cardPath+'/'+cfg.rel_path)}>Show in Finder</Button>
            <Button disabled={dirty&&!editing} onclick={()=>editing=!editing}>{editing?'Return to preview':'Edit text manually'}</Button>
          </footer>
        </details>
        {#if saved}
          <div class="notice success" role="status">Saved and verified on the card. <Button onclick={()=>show(saved!.backup_path)}>Show Mac backup</Button></div>
        {:else}
          <p>Lens backs up the original on this Mac before saving. Changes take effect when the console next reads these settings.</p>
        {/if}
      </div>
      {#if finderError}<p class="notice danger">{finderError}</p>{/if}
    {/if}
    {#if error}<p class="notice danger" role="alert">{error}</p>{/if}
    {#if confirm}
      <footer><strong>Discard unsaved changes?</strong><Button onclick={()=>confirm=false}>Keep editing</Button><Button variant="danger" onclick={()=>{confirm=false;active=null}}>Discard</Button></footer>
    {:else if ready}
      <footer>
        <Button disabled={busy} onclick={close}>{dirty?'Cancel':'Done'}</Button>
        <Button variant="primary" loading={busy} disabled={!dirty||!text.trim()} onclick={save}>Save to card</Button>
      </footer>
    {/if}
  {/if}
</Modal>
<style>
  .files,.editor {font-size:14px;line-height:1.45;overflow-wrap:anywhere}
  h2 {margin:20px 0 8px;font-size:20px;letter-spacing:-.03em}
  p,small,code {color:var(--note);display:block;font-size:13px;margin:3px 0}
  code {font-size:12px;margin-top:7px;overflow-wrap:anywhere}
  .open,summary,footer,.file,.setting {display:flex;align-items:center;gap:12px;padding:13px 0}
  .open,summary {font-weight:600;cursor:pointer}
  summary::-webkit-details-marker {display:none}
  .group[open] .arrow {transform:rotate(90deg)}
  .open {background:var(--rail);border:none;border-radius:13px;padding:14px;text-align:left;width:100%;font:inherit;color:inherit;margin-top:8px}
  .open:hover,summary:hover {color:var(--accent)}
  .icon {width:39px;height:39px;border-radius:11px;background:var(--accent-soft-bg);color:var(--accent);display:grid;place-items:center}
  .open span:nth-child(2),summary span:nth-child(2),.file>div,.setting>div {flex:1;min-width:0}
  .group, .setting {border-bottom:1px solid var(--rule)}
  .file {padding-left:50px;border-top:1px solid var(--rule)}
  strong {font-size:15px;letter-spacing:-.015em}
  small {font-weight:400}
  button[role=switch] {width:40px;height:24px;border:0;border-radius:14px;background:#787e82;cursor:pointer;padding:3px;flex:none}
  button[role=switch]:before {content:'';display:block;width:18px;height:18px;background:white;border-radius:50%}
  button[aria-checked=true] {background:var(--accent-solid)}
  button[aria-checked=true]:before {transform:translateX(16px);background:var(--accent-on-solid)}
  input,select,textarea {background:var(--paper);color:inherit;border:1px solid var(--rule);border-radius:8px;padding:8px;font-size:14px;max-width:45%}
  textarea {width:100%;max-width:100%;min-height:170px;font:12px/1.5 ui-monospace,monospace;resize:vertical}
  footer {justify-content:flex-end;flex-wrap:wrap;border-top:1px solid var(--rule);margin-top:14px;padding-bottom:0}
</style>
