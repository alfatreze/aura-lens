<script lang="ts">
  import {invoke} from '../api';
  import {onMount,tick} from 'svelte';
  import {inspectSwitcher,isTauriRuntime} from '../api';
  import {secureAddress,validSecureKey} from '../transfer';
  import {guide,sources,stages,standardConsole,describe,type Guide,type Scan} from '../shortcuts';
  import {isDsFlashcartTarget,type CardReport,type VolumeInfo} from '../types';
  import Icon from '../ui/Icon.svelte';
  import ConsoleDiagram from '../ui/ConsoleDiagram.svelte';
  let {volumes,report,air=false,onRefresh}:{onRefresh?:()=>void|Promise<void>;volumes:VolumeInfo[];report?:CardReport;air?:boolean}=$props();
  type Source=ReturnType<typeof sources>[number] & {wifi?:string};
  type Result={source:Source;guide?:Guide;error?:string};
  let host=$state(''),linkKey=$state(''),remote=$state(''),showWifi=$state(false),filter=$state('');
  const ready=$derived(!!secureAddress(host)&&validSecureKey(linkKey));
  let results=$state<Result[]>([]),selected=$state(''),alternate=$state(false);
  let layout=$state<'new'|'original'|'lite'>();
  let generation=0;
  const local=$derived(sources(volumes,report));
  const loading=$derived(results.some(r=>!r.error&&!r.guide));
  async function rescan(){
    await onRefresh?.();
    await tick();
    refresh();
  }
  function refresh(){
    const id=++generation;
    const all:Source[]=[...local];
    if(remote)all.unshift({path:'secure:'+remote,target:'nintendo_3ds',name:remote,wifi:remote});
    filter='';selected='';alternate=false;
    results=all.map(source=>({source}));
    all.forEach(async(source,i)=>{
      try{
        const {target,path,wifi}=source;
        if(wifi&&!isTauriRuntime())throw Error('Use the desktop app to read a 3DS over Wi-Fi.');
        const consoleSD=target==='nintendo_3ds';
        const scan:Scan=isTauriRuntime()?await invoke<Scan>('shortcut_scan',{target,cardPath:path,wifi:wifi||null,linkKey:wifi?linkKey:null}):{
          ...standardConsole,console:consoleSD,luma:consoleSD,payloads:consoleSD?['GodMode9.firm']:[]
        };
        let sw;
        if(id!==generation)return;
        if(isDsFlashcartTarget(target)){
          try{sw=await inspectSwitcher(path,target)}catch{scan.warnings.push('Couldn’t read Lumen. Check Startup.')}
        }
        if(id!==generation)return;
        if(wifi)showWifi=false;
        results[i]={source,guide:guide(scan,sw)};
      }catch(e){if(id===generation)results[i]={source,error:String(e)}}
    });
  }
  onMount(()=>{showWifi=air;refresh();return ()=>{generation++}});
  const hasConsole=$derived(results.some(r=>r.source.target==='nintendo_3ds'));
  const consoleLayout=$derived(hasConsole ? (layout==='lite'?undefined:layout)??(report?.model==='old3ds'?'original':'new') : layout??(results.length?'lite':'new'));
  const available=$derived.by(()=>{
    const list=[...results];
    if(!hasConsole&&consoleLayout!=='lite'){
      list.unshift({source:{path:'standard',name:'Standard 3DS',target:'nintendo_3ds'},guide:guide(standardConsole)});
    }
    return list;
  });
  const subset=$derived(available.filter(r=>!filter||r.source.path===filter));
  const combined=$derived(subset.length>1);
  const groups=$derived(stages.map(stage=>({
    stage,rows:subset.flatMap(({guide,source})=>(guide?.rows??[]).filter(row=>row.stage===stage)
      .map(row=>({...row,source,id:JSON.stringify([source.path,stage,row.keys,row.action])})))
  })).filter(group=>group.rows.length));
  const rows=$derived(groups.flatMap(g=>g.rows));
  const current=$derived(rows.find(r=>r.id===selected)??rows.find(r=>r.action==='Open GodMode9'&&r.stage==='At power-on')??rows[0]);
  const kind=(s:Source)=>s.target==='nintendo_3ds'?'Console':'Flashcart';
  const sourceLabel=(s:Source)=>s.path==='standard'?s.name:kind(s)+' · '+s.name;
  function choose(path:string){
    filter=path; selected='';alternate=false;
  }
  function forget(){
    remote='';host='';linkKey='';showWifi=false;refresh();
  }
</script>

<section class="shortcuts view-enter" aria-label="System shortcuts">
  <header>
    {#if available.length>1}
      <div class="scope" role="group" aria-label="Shortcut source">
        <button aria-pressed={!filter} onclick={()=>choose('')}>Together</button>
        {#each available as {source}}
          <button title={sourceLabel(source)} aria-pressed={filter===source.path} onclick={()=>choose(source.path)}>
            {available.filter(r=>kind(r.source)===kind(source)).length>1||source.path==='standard'?sourceLabel(source):kind(source)}
          </button>
        {/each}
      </div>
    {:else}
      <h2>System shortcuts</h2>
    {/if}
    <div class="actions">
      <button onclick={()=>showWifi=!showWifi} aria-expanded={showWifi}><Icon name="wifi"/>{remote?'Wi-Fi':'Add 3DS'}</button>
      <button aria-label="Refresh shortcuts" title="Refresh shortcuts" disabled={loading} onclick={rescan}><Icon name="refresh"/></button>
    </div>
  </header>
  {#if showWifi}
    <form onsubmit={e=>{e.preventDefault();if(!loading&&ready){remote=secureAddress(host)!;refresh()}}}>
      <strong>Read your 3DS settings over Wi-Fi</strong>
      <p>Open Secure Air Sync in Aura. To include a flashcart, connect its SD card to your Mac too.</p>
      <div class="actions">
        <input bind:value={host} aria-label="Console address and port" placeholder="192.168.1.20:5002" autocomplete="off" spellcheck="false" disabled={loading}/>
        <input type="password" bind:value={linkKey} maxlength="64" aria-label="Temporary pairing key" autocomplete="off" spellcheck="false" placeholder="26-character pairing key" disabled={loading}/>
        <button class="primary" disabled={!ready||loading}>{remote?'Read again':'Read shortcuts'}</button>
        {#if remote}<button type="button" onclick={forget}>Remove</button>{/if}
      </div>
    </form>
  {/if}
  {#each subset as {source,guide,error}}
    {#if error}
      <p class="notice warn" role="alert">{source.name} · {error}</p>
    {:else if !guide}
      <p role="status">Reading startup settings from {source.name}…</p>
    {:else}
      {#if source.path==='standard'}<p class="reference">Standard 3DS controls only. Add a console to read its custom shortcuts.</p>{/if}
      {#each guide.warnings as warning}<p class="notice warn">{source.name} · {warning}</p>{/each}
      {#if !guide.rows.length}
        <p class="notice">{source.name} · No supported flashcart shortcuts detected. Check the startup menu and loader in Startup.</p>
      {/if}
    {/if}
  {/each}
  <div class="work">
    <div class="preview">
      <div class="layout">
        <select aria-label="Illustrated button layout" value={consoleLayout} onchange={e=>{layout=e.currentTarget.value as 'new'|'original'|'lite';if(!hasConsole)choose('')}}>
          <option value="new">New 3DS layout</option>
          <option value="original">Original 3DS layout</option>
          {#if !hasConsole&&results.length}<option value="lite">DS Lite layout</option>{/if}
        </select>
      </div>
      {#if current}
        <div class="diagram"><ConsoleDiagram row={current} layout={consoleLayout} {alternate}/></div>
        <div aria-live="polite" aria-atomic="true" class="instruction">
          <strong>{current.action}</strong>
          <p>{current.instruction}</p>
          {#if current.alternative}
            <button class="other" onclick={()=>alternate=!alternate}>Show {alternate?current.keys:current.alternative} instead</button>
          {/if}
          <small>{current.source.name} · {current.origin}</small>
        </div>
      {:else if !loading}
        <p>Choose a 3DS layout for standard console controls, or add a console over Wi-Fi.</p>
      {/if}
    </div>
    <div class="options">
      {#each groups as group}
        <section>
          <h3>{group.stage}</h3>
          {#if group.stage==='At power-on'}<p>Hold the buttons shown, then tap Power.</p>
          {:else if group.stage==='Starting the flashcart'}<p>Use these when the cartridge starts, after console boot.</p>
          {:else if group.stage==='After startup'}<p>Use these on the HOME Menu.</p>
          {/if}
          <div class="rows">
            {#each group.rows as row (row.id)}
              <button aria-pressed={current?.id===row.id} onclick={()=>{selected=row.id;alternate=false}}>
                <span class="action">{row.action}
                  {#if combined||group.stage==='In a DS game'}
                    <small>{combined?sourceLabel(row.source):row.origin}{combined&&group.stage==='In a DS game'?' · '+row.origin:''}</small>
                  {/if}
                </span>
                <span class="keys" aria-label={describe(row.keys)+(row.alternative?' or '+row.alternative:'')}>
                  {#each row.keys.split('+') as key,i}{#if i}<span>+</span>{/if}<kbd>{describe(key)}</kbd>{/each}
                  {#if row.alternative}<span>or</span><kbd>{row.alternative}</kbd>{/if}
                </span>
              </button>
            {/each}
          </div>
        </section>
      {/each}
    </div>
  </div>
</section>
<style>
  .shortcuts{color:var(--ink);font-size:14px;min-width:0;container-type:inline-size}
  header,.actions,.scope,.rows button,.keys,.actions button{display:flex;align-items:center;gap:8px}
  header,.actions,.scope{flex-wrap:wrap}
  header{justify-content:space-between;margin-bottom:16px}
  h2,h3,p{margin:0}h2{font-size:21px;letter-spacing:-.03em}h3{font-size:16px;letter-spacing:-.02em}
  p,small{font-size:13px;color:var(--note);line-height:1.45}p{margin-top:3px}
  button,select,input{font:inherit;color:inherit;background:transparent;border:0}
  button,select{cursor:pointer;font-weight:600}
  .actions button,.actions input{border:1px solid var(--rule);background:var(--paper);border-radius:10px;padding:8px 11px;min-height:36px;font-size:13px}
  .scope{background:var(--rail);border-radius:12px;padding:4px;gap:2px}
  .scope button{padding:7px 12px;color:var(--note);font-size:13px;border-radius:9px;overflow-wrap:anywhere}
  .scope button[aria-pressed=true]{background:var(--paper);color:var(--ink);box-shadow:0 2px 6px #22232214}
  .actions button:hover{background:var(--rail)}button:disabled{opacity:.5;cursor:default}
  .actions .primary,.actions .primary:hover{color:var(--paper);background:var(--ink)}
  button:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:1px}
  form{padding:16px;background:var(--rail);border-radius:14px;margin-bottom:18px}form .actions{margin-top:12px}
  .reference{margin-bottom:14px}
  .work{display:grid;grid-template-columns: minmax(0,43%) minmax(0,1fr);gap:clamp(16px,3cqw,38px);align-items:start}
  .preview{position:sticky;top:0;background:linear-gradient(155deg,#eeefff,#e3e3f7 57%,#eeeffb);border-radius:20px;padding:14px 15px 18px;min-width:0}
  .layout{text-align:center}.layout select{cursor:pointer;color:#4e4e74;font-size:13px;letter-spacing:-.01em;padding:3px 4px;max-width:100%}
  .diagram{max-width:min(360px,44vh);margin:7px auto 10px}
  .instruction{padding:0 5px;text-align:left;overflow-wrap:anywhere}
  .instruction strong{font-size:17px;letter-spacing:-.025em;color:#20213c}
  .instruction p{font-size:14px;color:#3f435e;line-height:1.45;margin:6px 0}
  .instruction small{display:block;color:#575c7b;font-size:12px;margin-top:8px;font-weight:550}
  .other{color:#4337aa;padding:5px 0;font-size:13px}
  .options section+section{margin-top:22px}
  .rows{display:grid;gap:2px;margin-top:9px}
  .rows button{width:100%;text-align:left;justify-content:space-between;padding:11px 12px;min-height:47px;border-radius:11px;font-size:14px;font-weight:570;letter-spacing:-.01em}
  .rows button:hover{background:var(--rail)}
  .rows button[aria-pressed=true]{background:color-mix(in srgb,var(--accent) 10%,var(--paper));color:var(--accent);box-shadow:inset 3px 0 var(--accent)}
  .action{overflow-wrap:anywhere}.action small{display:block;font-size:11px;font-weight:450;margin-top:2px}
  .keys{gap:4px;flex-shrink:0;justify-content:flex-end;flex-wrap:wrap;max-width:60%;font-size:11px;font-weight:500;color:var(--note)}
  kbd{font:650 12px ui-monospace,Menlo,monospace;background:var(--paper);color:var(--ink);border:1px solid var(--rule);border-bottom-width:2px;border-radius:7px;padding:4px 7px;min-width:25px;text-align:center}
  [aria-pressed=true] kbd{background:var(--accent);border-color:var(--rule);color:var(--paper)}
  @container(max-width:680px){
    .work{grid-template-columns:minmax(0,41%) minmax(0,1fr);gap:13px}
    .preview{padding:9px}.rows button{padding:9px 8px;font-size:13px}
    kbd{padding:4px;min-width:21px;font-size:11px}.keys{gap:3px}
    .instruction p{font-size:13px}.instruction strong{font-size:15px}
  }
  @media(prefers-color-scheme:dark) {
    .preview{background:linear-gradient(155deg,#292644,#343053)}
    .layout select,.instruction p,.instruction small {color:#d8d5f8}
    .instruction strong {color:#fff}
    .other {color:#c6bfff}
  }
</style>
