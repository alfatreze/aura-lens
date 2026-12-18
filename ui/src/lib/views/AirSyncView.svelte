<script lang="ts">
  import InstallationHistory from '../ui/InstallationHistory.svelte';
  import { tick } from 'svelte';
  import {pendingReceipt, acknowledgeReceipt, awaitReceipt} from '../receipt';
  import { auraVersion, auraBuild } from '../auraUpdate';
  import { invoke, pickFolder, pickPushFile, previewTransfer, pushEffectPackTo3ds, pushFileTo3ds } from '../api';
  import { labels, validSecureKey, secureAddress, transferIssue } from '../transfer';
  import { formatBytes, type ProgressEvent, type PushReport, type TransferPreview } from '../types';
  import {sharedAir,clearAir,useAir} from '../airSession';
  import AirPairing from '../ui/AirPairing.svelte';
  import Icon from '../ui/Icon.svelte';
  import Shortcuts from './Shortcuts.svelte';
  import ProfileSync from './ProfileSync.svelte';
  import CommunityView from './CommunityView.svelte';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  import type {VolumeInfo} from '../types';
  import ConsoleSaves from './ConsoleSaves.svelte';
  import Spinner from '../ui/Spinner.svelte';

  type Step = 'choose' | 'console' | 'review' | 'sending' | 'failed' | 'complete';
  let pairOpen=$state(false),pairHost=$state(''),pairKey=$state('');
  let store=$state(false),shortcuts=$state(false);
  let {volumes=[],onRefresh,onGames,onChanged, copying = $bindable(false), guided = $bindable(false), history = $bindable([]), progress = $bindable(null) }: {
    volumes?:VolumeInfo[]; onRefresh?:()=>void|Promise<void>; onGames?:()=>void; onChanged?:()=>void; copying?:boolean;
    guided?: boolean;
    history?: PushReport[];
    progress?: ProgressEvent | null;
  } = $props();

  $effect(()=>{if($sharedAir||step!=='choose'||store||shortcuts){pairKey='';pairOpen=false}});
  let step = $state<Step>('choose');
  let heading = $state<HTMLElement>();
  let checking = $state(false);
  const remoteBuild=$derived($sharedAir?.auraBuild);
  let updateMessage=$state(''), updateError=$state(''), sendingUpdate=$state(false);
  $effect(()=>{ $sharedAir; updateMessage=updateError=''; });
  async function sendUpdate(){
    const pair=useAir();
    if(!pair||!pair.auraBuild||pair.auraBuild>=auraBuild||copying||checking||$pendingReceipt)return;
    const dest=pair.host;
    updateMessage=updateError='';
    sendingUpdate=copying=true;
    try{
      await awaitReceipt('file',async()=>{
        await invoke<void>('send_aura_update',{hostPort:dest,pairingCode:pair.key});
        return true;
      });
      if(useAir()===pair)updateMessage='Delivered to '+dest+'. Close Air Sync on the 3DS and review the update in Aura.';
    }catch(e){if(useAir()===pair)updateError=String(e)}
    finally{sendingUpdate=copying=false}
  }
  let fileError = $state('');
  let file = $state<(TransferPreview & { path: string; name: string }) | null>(null);
  let address = $state('');
  let code = $state('');
  let failure = $state('');
  let sent = $state<PushReport[]>([]);
  const endpoint = $derived(secureAddress(address));
  const paired = $derived(!!endpoint && validSecureKey(code));
  const current = $derived(step === 'sending' && progress?.kind === 'push' ? progress : null);
  const bytes = $derived(current?.bytes_done ?? 0);
  const total = $derived(current?.bytes_total ?? 0);
  const pct = $derived(total ? Math.min(100, Math.floor(100 * bytes / total)) : 0);
  const sprites = $derived(file?.effect?.sprite_paths ?? []);

  async function go(to: Step) {
    step = to;
    guided = to !== 'choose';
    await tick();
    heading?.closest('main')?.scrollTo({ top: 0 });
    heading?.focus({ preventScroll: true });
  }

  function leave() {
    if (step === 'sending' || checking) return;
    address = code = failure = fileError = '';
    file = null;
    sent = [];
    void go('choose');
  }

  async function choose(pack: boolean) {
    if ($pendingReceipt || copying || checking || step !== 'choose') return;
    checking = true;
    fileError = '';
    try {
      const path = pack ? await pickFolder('Choose the effect folder containing effect.json') : await pickPushFile();
      if (!path) return;
      const preview = await previewTransfer(path);
      if(preview.kind==='effect_sprite'&&!/^.+__.+\.png$/i.test(path.split('/').pop()||'')){
        fileError='Choose the whole effect folder or use the filename effect_id__sprite.png.';return;
      }
      file = { ...preview, path, name: preview.effect?.name || path.split('/').pop() || path };
      void go('console');
    } catch (e) {
      fileError = e instanceof Error ? e.message : String(e);
    } finally {
      checking = false;
    }
  }

  function review() {
    if (!$pendingReceipt && step === 'console' && paired && file) void go('review');
  }

  async function send() {
    if ($pendingReceipt || step !== 'review' || !file || !endpoint || !paired) return;
    const dest = endpoint;
    const pairing = code;
    code = failure = '';
    progress = null;
    void go('sending');
    try {
      const selection = file;
      const reports = selection.effect
        ? await awaitReceipt('pack', () => pushEffectPackTo3ds(dest, pairing, selection.path))
        : [await awaitReceipt('file', () => pushFileTo3ds(dest, pairing, selection.path))];
      sent = reports;
      history = [...reports, ...history].slice(0, 8);
      void go('complete');
    } catch (e) {
      failure = e instanceof Error ? e.message : String(e);
      void go('failed');
    }
  }
</script>

{#snippet instructions()}
  <div class="instructions">
    <strong>On your 3DS</strong>
    <p>In Aura, go to <b>Installer → Air Sync → Open Secure Air Sync</b>. Keep that screen open.</p>
  </div>
{/snippet}

{#snippet fileSummary()}
  {#if file}
    <div class="item">
      <img src={file.effect ? '/devices/send-effects.svg' : '/devices/send-file.svg'} alt="" />
      <div>
        <strong title={file.path}>{file.name}</strong>
        <small>{labels[file.kind]} · {formatBytes(file.total_bytes)}</small>
        {#if file.kind==='effect_sprite'}<small>Temporary sprite. Send the matching effect before closing Air Sync.</small>{/if}
        {#if file.effect}<small>{file.effect.layer_count} layers · {sprites.length + 1} {sprites.length ? 'files' : 'file'}</small>{/if}
      </div>
    </div>
  {/if}
{/snippet}

{#if shortcuts}
  <div class="workbench view-enter">
    <button class="back" onclick={()=>shortcuts=false}><Icon name="arrow-left"/> Air Sync</button>
    <Shortcuts {volumes} {onRefresh} air/>
  </div>
{:else if store}
  <div class="workbench view-enter">
    <button class="back" disabled={copying} onclick={()=>store=false}><Icon name="arrow-left"/> Air Sync</button>
    <CommunityView wireless inventory={null} bind:busy={copying} onChanged={()=>{}}/>
  </div>
{:else if step === 'choose'}
  <div class="workbench view-enter">
    <header>
      <div class="quick"><h1 tabindex="-1" bind:this={heading}>Air Sync</h1>
        <button disabled={checking||copying} onclick={()=>shortcuts=true}><Icon name="gamepad" size={19}/> Shortcuts</button>
        <InstallationHistory/>
      </div>
      <p>Sync players, manage homebrew or send files to your 3DS.</p>
      {#if $sharedAir}
        <div class="quick"><span>{$sharedAir.info} · {$sharedAir.host}</span><button disabled={copying} onclick={clearAir}>Clear shared key</button></div>
      {:else}
        <button class="link" disabled={copying||checking} aria-expanded={pairOpen} onclick={()=>{pairOpen=!pairOpen;pairKey=''}}><Icon name="wifi"/>{pairOpen?'Close pairing':'Pair once for multiple tasks'}</button>
        {#if pairOpen}
          <AirPairing bind:address={pairHost} bind:code={pairKey} disabled={checking||copying}/>
        {/if}
      {/if}
    </header>
    {#if $pendingReceipt}
      <div class="notice warn" role="alert">
        <p>Check your 3DS before sending again. A previous {$pendingReceipt === 'pack' ? 'effect pack' : $pendingReceipt === 'game' ? 'game' : 'file'} may already be on the console. Wait for any transfer to finish first.</p>
        <button class="link" onclick={()=>{if(!acknowledgeReceipt())fileError='Could not clear the recovery marker. Check Mac storage.'}}>I checked the destination</button>
      </div>
    {/if}
    <section aria-label="What would you like to send?" class="shelf" aria-busy={checking}>
      <button disabled={checking||copying} onclick={onGames}>
        <img src="/devices/send-file.svg" alt="" />
        <strong>Add games</strong><span>Send files or a whole folder</span>
        <small>DS games · 3DS installers</small>
        <b>Choose games <Icon name="arrow-right"/></b>
      </button>
      <button class="store" disabled={checking||copying} onclick={()=>store=true}>
        <span class="software"><SoftwareArt kind="apps"/></span>
        <strong>Homebrew</strong><span>Install or update community apps</span><small>Secure Air Sync · 3DS</small>
        <b>Browse apps <Icon name="arrow-right"/></b>
      </button>
      <button disabled={checking||copying||!!$pendingReceipt} onclick={() => choose(true)}>
        <img src="/devices/send-effects.svg" alt="" />
        <strong>Backdrop effect</strong>
        <span>An Aura effect with all its sprites</span>
        <small>Folder with effect.json</small>
        <b>Choose a folder <Icon name="arrow-right" /></b>
      </button>
    </section>
    <div class="quick"><button disabled={checking||copying||!!$pendingReceipt} onclick={()=>choose(false)}><Icon name="folder"/> Send a single file · theme, cover or sprite</button></div>
    {#if checking}<p class="inline" role="status"><Spinner /> Checking selection…</p>{/if}
    {#if fileError}
      <div class="notice danger" role="alert">Couldn’t prepare this selection. {fileError}</div>
    {/if}
    <section class="update-row">
      <img src="/previews/aura-3ds.svg" width="48" height="48" alt=""/>
      <div><strong>Aura {auraVersion}</strong>
        {#if !updateMessage}<p>{!$sharedAir?'Pair to check the HOME Menu version.':
          remoteBuild==null?'This receiver cannot report its version. Check Aura on the SD card.':
          !remoteBuild?'Open Aura from the HOME Menu and pair again.':
          remoteBuild===auraBuild?'Up to date on this 3DS.':
          remoteBuild>auraBuild?'Your console has a newer build.':'Build '+remoteBuild+' is running. A signed update is available.'}</p>{/if}
        {#if updateMessage}<p role="status">{updateMessage}</p>{/if}
        {#if updateError}<p class="notice danger" role="alert">{updateError}</p>{/if}
      </div>
      {#if !$sharedAir || (!updateMessage && remoteBuild && remoteBuild<auraBuild)}
      <button disabled={checking||copying||!!$pendingReceipt} onclick={()=>{
        if($sharedAir)void sendUpdate();else{pairOpen=true;heading?.focus()}
      }}>{sendingUpdate?'Accept on 3DS…':$sharedAir?'Send update':'Pair to check'}</button>
      {/if}
    </section>
    <ProfileSync {volumes} air bind:busy={copying} disabled={checking} {onChanged}/>
    <ConsoleSaves bind:busy={copying}/>
    <div class="tip">
      <img src="/devices/console.svg" alt="" />
      {@render instructions()}
    </div>
    {#if history.length}
      <section class="history">
        <h2>Sent this session</h2>
        {#each history as report}
          <details>
            <summary><Icon name="check-circle" size={19} /><strong>{report.filename}</strong>
              <small>{formatBytes(report.bytes_sent)} · {report.host_port}</small><Icon name="chevron-down"/></summary>
            <p>{labels[report.kind]} {report.title_id ? ' · ' + report.title_id : ''}</p>
            <small>SHA-256 · {report.sha256_hex}</small>
          </details>
        {/each}
      </section>
    {/if}
  </div>
{:else if file}
  <div class="flow">
    <header>
      <button class="link" disabled={step === 'sending'} onclick={leave}>
        <Icon name="arrow-left" /> {step === 'complete' ? 'Done' : 'Leave guide'}
      </button>
      <strong>Air Sync</strong>
      <small><Icon name="wifi" /> Nintendo 3DS</small>
    </header>
    <ol aria-label="Transfer steps">
      {#each ['File', 'Console', 'Review', 'Transfer'] as label, i}
        {@const stage = step === 'console' ? 1 : step === 'review' ? 2 : 3}
        <li class:past={i < stage || step === 'complete'} aria-current={i === stage ? 'step' : undefined}>
          <span>{#if i < stage || step === 'complete'}<Icon name="check" size={14} />{:else}{i + 1}{/if}</span>{label}
        </li>
      {/each}
    </ol>

    {#key step}
      <div class="stage view-enter">
        {#if step === 'console'}
          <section class="left">
            <img class="console" src="/devices/console.svg" alt="" />
            <p>Your Mac and 3DS need to be on the same Wi‑Fi network.</p>
          </section>
          <section>
            <h1 tabindex="-1" bind:this={heading}>Pair your 3DS</h1>
            {@render fileSummary()}
            <AirPairing bind:address bind:code disabled={checking || !!$pendingReceipt}/>
            <div class="actions">
              <button class="primary" disabled={!paired || !!$pendingReceipt} onclick={review}>Review <Icon name="arrow-right" /></button>
            </div>
          </section>
        {:else if step === 'review'}
          <section class="left">
            <img class="console" src="/devices/console.svg" alt="" />
            <h2>Accept on your 3DS</h2>
            <p>After you send, check the filename and size on your console, then tap <b>Accept</b>.</p>
            {#if file.kind === 'cia'}<p>After the transfer, close Secure Air Sync and confirm installation in Aura.</p>{/if}
            {#if sprites.length}<p>Accept each sprite and the effect file as they arrive.</p>{/if}
          </section>
          <section>
            <h1 tabindex="-1" bind:this={heading}>Review transfer</h1>
            {@render fileSummary()}
            {#if file.effect}
              <details><summary>Files in this pack</summary>
                {#each sprites as sprite}<small>{sprite.split('/').pop()}</small>{/each}
                <small>effect.json</small>
              </details>
            {/if}
            <div class="item destination"><Icon name="wifi" size={26} />
              <div><strong>Nintendo 3DS</strong><small>{endpoint}</small></div>
            </div>
            <div class="actions">
              <button class="link" onclick={() => go('console')}><Icon name="arrow-left" />Back</button>
              <button class="primary" disabled={!paired || !!$pendingReceipt} onclick={send}>Send to 3DS <Icon name="arrow-right" /></button>
            </div>
          </section>
        {:else}
          <section class="outcome">
            {#if step === 'sending'}
              <div class="symbol"><Spinner size={34} /></div>
              <h1 tabindex="-1" bind:this={heading} aria-live="polite">{!total ? 'Preparing transfer' : bytes < total ? 'Sending to your 3DS' : 'Waiting for confirmation'}</h1>
              <p>{file.name} → Nintendo 3DS · {endpoint}</p>
              {#if total}
                <progress aria-label="Current file" value={bytes} max={total}></progress>
                <small>{formatBytes(bytes)} of {formatBytes(total)} · {pct}%</small>
              {/if}
              <p>{sprites.length ? 'Tap Accept for each file on your 3DS. Progress is shown per file.' : !total ? 'Tap Accept on your 3DS when prompted.' : 'Keep the receive screen open until the transfer is verified.'}</p>
            {:else if step === 'failed'}
              {@const issue = transferIssue(failure, !!file.effect)}
              <div class="symbol warning"><Icon name="warning" size={36}/></div>
              <h1 tabindex="-1" bind:this={heading}>{issue.title}</h1>
              <p role="alert">{issue.hint}</p>
              <p>{file.name} → Nintendo 3DS · {endpoint}</p>
              {#if sprites.length}<p>Some sprites may already have arrived. Check the console before retrying.</p>{/if}
              <details><summary>Technical details</summary>{failure}</details>
              <div class="actions">
                <button class="link" onclick={leave}>Choose another file</button>
                {#if $pendingReceipt}
                  <button class="primary" onclick={() => {if(acknowledgeReceipt())void go('console');else failure='Could not clear the recovery marker. Check Mac storage.'}}>I checked the destination</button>
                {:else}
                  <button class="primary" onclick={() => go('console')}>Review connection</button>
                {/if}
              </div>
            {:else}
              <div class="symbol"><Icon name="check-circle" size={44} /></div>
              <h1 tabindex="-1" bind:this={heading}>Transfer verified</h1>
              <p>Your 3DS confirmed receipt of <b>{file.name}</b>.</p>
              <small>{sent.length} {sent.length === 1 ? 'file' : 'files'} · {formatBytes(sent.reduce((sum, r) => sum + r.bytes_sent, 0))} · {endpoint}</small>
              {#if file.kind === 'cia'}<p>Close Secure Air Sync and confirm installation in Aura.</p>{/if}
              <button class="primary" onclick={leave}>Send another <Icon name="arrow-right" /></button>
            {/if}
          </section>
        {/if}
      </div>
    {/key}
  </div>
{/if}

<style>
  .update-row{display:flex;align-items:center;gap:14px;padding:16px;border:1px solid var(--rule);border-radius:16px}
  .update-row div{flex:1}
  .update-row p{margin:4px 0 0;color:var(--note);font-size:14px}
  .update-row button{color:var(--accent);font-weight:650}
  button {display:inline-flex;gap:10px;justify-content:center;align-items:center;font:inherit;background:none;border:0;color:inherit;padding:0;cursor:pointer;font-weight:600;min-height:42px}
  button:disabled {opacity:.55;cursor:default}
  h1,h2,p {margin:0}
  h1,h2 {line-height:1.15;letter-spacing:-.04em}
  h1 {font-size:clamp(28px,2.85vw,36px)}
  h1:focus {outline:0}
  h2 {font-size:21px}
  p {line-height:1.5;font-size:15px;overflow-wrap:anywhere}
  small,.workbench header p {font:500 13px/1.5 ui-monospace,Menlo,monospace;overflow-wrap:anywhere}
  strong {letter-spacing:-.02em}
  summary {cursor:pointer;padding:9px 0}
  details {overflow-wrap:anywhere}
  .quick{display:flex;align-items:center;justify-content:space-between;gap:16px}.quick button{display:flex;align-items:center;gap:7px;color:var(--accent);font-weight:650}
  .workbench {color:var(--ink);max-width:980px;margin-inline:auto}
  .workbench header p {color:var(--accent);margin-top:8px;font-weight:600}
  .shelf {display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:clamp(14px,2vw,24px);margin:clamp(22px,4vh,42px) 0}
  .shelf button {background:#ddf3e8;color:#182722;flex-direction:column;border-radius:20px;gap:5px;padding:clamp(18px,3.8vh,40px) 15px;justify-content:start;--action:#105941}
  .shelf button+button {background:#eae7ff;--action:#4337aa}
  .shelf button:nth-child(3){background:#ffe9d6;--action:#994313}
  .shelf .software{display:grid;place-items:center;width:130px;margin-bottom:10px}
  .shelf .software :global(svg){max-height:100%;max-width:100%}
  .back{margin-bottom:24px;color:var(--note)}
  .shelf img,.shelf .software {height:clamp(90px,13vh,126px);max-width:95%;margin-bottom:10px}
  .shelf strong {font-size:clamp(22px,2.25vw,30px);letter-spacing:-.04em}
  .shelf span {font-weight:450;font-size:15px;line-height:1.4;margin-bottom:3px}
  .shelf small {color:#465650;font-size:12px;margin-bottom:clamp(14px,2.5vh,28px)}
  .shelf b {display:flex;align-items:center;gap:12px;background:var(--action);color:white;margin-top:auto;padding:11px 20px;font-size:15px;font-weight:600;border-radius:10px}
  .shelf button:hover:not(:disabled) {box-shadow:inset 0 0 0 2px var(--action)}
  .inline,.tip,.history summary,.item,.flow header,.flow header small,.actions,.flow li {display:flex;align-items:center;gap:12px}
  .tip {gap:20px;padding:18px 0 26px}
  .tip img {width:86px}
  .instructions strong {font-size:19px}
  .instructions p {margin-top:4px}
  .tip p,.history small {color:var(--note)}
  .history {border-top:1px solid var(--rule);padding:22px 0}
  .history h2 {margin-bottom:10px}
  .history details {border-bottom:1px solid var(--rule);padding:6px 0}
  .history summary {color:var(--accent)}
  .history summary strong {flex:1;min-width:0;color:var(--ink)}
  .history summary::-webkit-details-marker {display:none}
  .history details[open] {padding-bottom:18px}
  .flow {max-width:960px;margin-inline:auto;color:var(--text);overflow-wrap:anywhere}
  .flow header {min-height:86px;justify-content:space-between;border-bottom:1px solid var(--border-subtle);gap:10px}
  .flow header>* {flex:1}
  .flow header strong {text-align:center;font-size:21px}
  .flow header small {justify-content:flex-end;color:var(--text-muted)}
  .link {color:var(--accent);justify-content:flex-start}
  .link:hover:not(:disabled) {text-decoration:underline}
  ol {display:flex;justify-content:center;gap:clamp(18px,5vw,64px);padding:0;margin:30px auto 0}
  .flow li {gap:8px;color:var(--text-muted);font-weight:500}
  .flow li span {display:grid;place-items:center;font-size:13px;border:1px solid var(--border);width:27px;height:27px;border-radius:50%}
  .flow li[aria-current] {font-weight:700;color:white}
  .flow li.past span {border-color:transparent;background:var(--accent-soft-bg);color:var(--accent)}
  .flow li[aria-current] span {color:var(--accent-on-solid);background:var(--accent);border-color:transparent}
  .stage {display:grid;grid-template-columns:minmax(0, .85fr) minmax(0,1.15fr);gap:9%;max-width:855px;margin:clamp(24px,5vh,72px) auto 0;align-items:start}
  .left {padding-top:8px}
  .console {width:clamp(142px,23vh,212px);display:block;margin:0 auto 24px}
  .flow p {margin:8px 0 16px;color:var(--text-muted)}
  .flow b {color:white}
  .flow small {display:block;color:var(--text-muted);margin-top:4px}
  .flow strong {font-size:17px}
  .item {padding:20px 0;border-bottom:1px solid var(--border-subtle);gap:16px;margin-bottom:20px}
  .item img {width:76px}
  .item div {min-width:0}
  .destination {padding-top:6px}
  .destination div {margin-left:8px}
  .primary {min-height:46px;padding:11px 20px;border-radius:10px;font-size:15px}
  .primary {background:var(--accent-solid);color:var(--accent-on-solid)}
  .primary:hover:not(:disabled) {background:#d6ffe5}
  .flow details {color:var(--text-secondary);margin:8px 0 22px}
  .flow details summary {font-weight:600}
  .flow .warning {color:#ffcb98}
  .actions {justify-content:space-between;margin-top:25px;flex-wrap:wrap}
  .outcome {grid-column:1/-1;width:min(100%,550px);text-align:center;margin:3vh auto}
  .outcome p {margin:18px 0}
  .outcome .primary {margin-top:22px}
  .actions .primary {margin-top:0}
  .symbol {display:grid;place-items:center;width:78px;height:78px;background:var(--bg-subtle);color:var(--accent);border-radius:50%;margin:0 auto 28px}
  progress {width:100%;accent-color:var(--accent)}
  @media(max-height:760px) {
    .flow header {min-height:72px}
    ol {margin-top:22px}
    .item {padding:15px 0;margin-bottom:16px}
    .flow p {margin-bottom:10px}
  }
  @container(max-width:980px) {
    .shelf span {font-size:14px;max-width:200px}
    .shelf small {font-size:11px}
    .stage {gap:6%}
  }
  @container(max-width:720px) {
    .stage {grid-template-columns:1fr;gap:18px}
    .shelf {gap:10px}
    .shelf button {padding:16px 9px}
    .shelf strong {font-size:18px}
    .shelf b {gap:6px;font-size:13px;padding:10px}
    .shelf img,.shelf .software {height:72px;margin-bottom:6px}
    .left {padding:0}
    .console {width:95px;float:left;margin:0 18px 10px 0}
    ol {gap:10px;flex-wrap:wrap}
    .flow li {font-size:12px;gap:4px}
    .flow header small {display:none}
    .flow header strong {text-align:right}
    .history summary {flex-wrap:wrap}
  }
  @media(prefers-color-scheme:dark) {
    .shelf button {background:#18392e;color:var(--ink);--action:#a2e8c1}
    .shelf button+button {background:#302c4b;--action:#c5bdff}
    .shelf button:nth-child(3){background:#432d20;--action:#ffc298}
    .shelf b {color:#121e1b}
    .shelf small {color:var(--note)}
  }
  @container(max-width:565px) {
    .shelf {grid-template-columns:1fr}
  }
</style>
