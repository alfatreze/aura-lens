<script lang="ts">
  import { tick } from 'svelte';
  import {pendingReceipt, acknowledgeReceipt, awaitReceipt} from '../receipt';
  import { discover3dsReceivers, pickFolder, pickPushFile, previewTransfer, pushEffectPackTo3ds, pushFileTo3ds } from '../api';
  import { labels, codeDigits, receiverAddress, transferIssue } from '../transfer';
  import { formatBytes, type Discovered3ds, type ProgressEvent, type PushReport, type TransferPreview } from '../types';
  import Icon from '../ui/Icon.svelte';
  import Shortcuts from './Shortcuts.svelte';
  import ProfileSync from './ProfileSync.svelte';
  import CommunityView from './CommunityView.svelte';
  import SoftwareArt from '../ui/SoftwareArt.svelte';
  import type {VolumeInfo} from '../types';
  import ConsoleSaves from './ConsoleSaves.svelte';
  import Spinner from '../ui/Spinner.svelte';

  type Step = 'choose' | 'console' | 'review' | 'sending' | 'failed' | 'complete';
  let store=$state(false),shortcuts=$state(false);
  let {volumes=[],onRefresh,onGames,onChanged, copying = $bindable(false), guided = $bindable(false), history = $bindable([]), progress = $bindable(null) }: {
    volumes?:VolumeInfo[]; onRefresh?:()=>void|Promise<void>; onGames?:()=>void; onChanged?:()=>void; copying?:boolean;
    guided?: boolean;
    history?: PushReport[];
    progress?: ProgressEvent | null;
  } = $props();

  let step = $state<Step>('choose');
  let heading = $state<HTMLElement>();
  let checking = $state(false);
  let fileError = $state('');
  let file = $state<(TransferPreview & { path: string; name: string }) | null>(null);
  let manual = $state(false);
  let address = $state('');
  let code = $state('');
  let finding = $state(false);
  let found = $state<Discovered3ds[] | null>(null);
  let searchError = $state('');
  let failure = $state('');
  let sent = $state<PushReport[]>([]);
  let searchId = 0;
  const endpoint = $derived(receiverAddress(address));
  const digits = $derived(codeDigits(code));
  const receiver = $derived(!manual && found?.find(d => d.ip + ':' + d.tcp_port === endpoint));
  const consoleName = $derived(receiver ? receiver.model : 'Nintendo 3DS');
  const current = $derived(step === 'sending' && progress?.kind === 'push' ? progress : null);
  const bytes = $derived(current?.bytes_done ?? 0);
  const total = $derived(current?.bytes_total ?? 0);
  const pct = $derived(total ? Math.min(100, Math.floor(100 * bytes / total)) : 0);
  const sprites = $derived(file?.effect?.sprite_paths ?? []);
  const storageKey = 'aura-lens:3ds-host-port';

  async function go(to: Step) {
    step = to;
    guided = to !== 'choose';
    await tick();
    heading?.closest('main')?.scrollTo({ top: 0 });
    heading?.focus({ preventScroll: true });
  }

  function leave() {
    if (step === 'sending' || checking) return;
    searchId++;
    finding = manual = false;
    address = code = searchError = failure = fileError = '';
    found = file = null;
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
      file = { ...preview, path, name: preview.effect?.name || path.split('/').pop() || path };
      void go('console');
    } catch (e) {
      fileError = e instanceof Error ? e.message : String(e);
    } finally {
      checking = false;
    }
  }

  function chooseReceiver(value: string) {
    address = value;
    code = '';
  }

  function useManual(value: boolean) {
    manual = value;
    chooseReceiver('');
    if (manual) {
      try { address = localStorage.getItem(storageKey) ?? ''; } catch { /* Optional preference. */ }
    }
  }

  async function discover() {
    if (finding || step !== 'console') return;
    const id = ++searchId;
    finding = true;
    found = null;
    searchError = '';
    useManual(false);
    try {
      const results = await discover3dsReceivers();
      if (id !== searchId) return;
      found = results.filter(d => receiverAddress(d.ip + ':' + d.tcp_port));
      if (found.length === 1) chooseReceiver(found[0].ip + ':' + found[0].tcp_port);
    } catch (e) {
      if (id === searchId) searchError = e instanceof Error ? e.message : String(e);
    } finally {
      if (id === searchId) finding = false;
    }
  }

  function review() {
    if (!$pendingReceipt && step === 'console' && endpoint && digits && !finding && file) void go('review');
  }

  async function send() {
    if ($pendingReceipt || step !== 'review' || !file || !endpoint || !digits) return;
    const dest = endpoint;
    const pairing = digits;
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
      try { localStorage.setItem(storageKey, dest); } catch { /* Optional preference. */ }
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
    <p>In Aura, go to <b>Installer → Receive → Receive games and artwork</b>. Keep that screen open.</p>
  </div>
{/snippet}

{#snippet fileSummary()}
  {#if file}
    <div class="item">
      <img src={file.effect ? '/devices/send-effects.svg' : '/devices/send-file.svg'} alt="" />
      <div>
        <strong title={file.path}>{file.name}</strong>
        <small>{labels[file.kind]} · {formatBytes(file.total_bytes)}</small>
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
      </div>
      <p>Sync players, manage homebrew or send files to your 3DS.</p>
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
            {@render instructions()}
            <p>Your Mac and 3DS need to be on the same Wi‑Fi network.</p>
          </section>
          <section>
            <h1 tabindex="-1" bind:this={heading}>Choose your 3DS</h1>
            {@render fileSummary()}
            {#if !manual}
              <button class:primary={!endpoint} class:secondary={!!endpoint} disabled={finding} onclick={discover}>
                {#if finding}<Spinner /> Looking for consoles…{:else}<Icon name="wifi" size={19}/> {found || searchError ? 'Search again' : 'Find my 3DS'}{/if}
              </button>
              <div role="status">
                {#if searchError}
                  <p class="warning">Couldn’t search the network. Check your connection or enter the address manually.</p>
                  <details><summary>Technical details</summary>{searchError}</details>
                {:else if found && !found.length}
                  <p class="warning">No 3DS found. Check the receive screen and Wi-Fi network, then search again.</p>
                {:else if found}
                  <p>{found.length === 1 ? 'One console found. Check its address.' : 'Choose the address shown on your console.'}</p>
                {/if}
              </div>
              {#each found ?? [] as console}
                {@const addr = console.ip + ':' + console.tcp_port}
                <button class="receiver" aria-pressed={address === addr} onclick={() => chooseReceiver(addr)}>
                  <strong>{console.model}</strong><small>{addr}</small>
                  {#if address === addr}<Icon name="check-circle" size={20}/>{/if}
                </button>
              {/each}
            {:else}
              <label for="address">Console address</label>
              <input id="address" type="text" autocomplete="off" spellcheck="false" placeholder="192.168.1.42:5000"
                bind:value={address} oninput={() => code = ''} aria-describedby="address-help" />
              <p id="address-help" class:warning={address && !endpoint}>{address && !endpoint ? 'Enter a valid address and optional port.' : 'Use the address shown in Aura. The default port is 5000.'}</p>
            {/if}
            <button class="link switch" disabled={finding} onclick={() => useManual(!manual)}>
              {manual ? 'Search over Wi-Fi instead' : 'Enter address manually'}
            </button>
            {#if endpoint}
              <form onsubmit={(e) => { e.preventDefault(); review(); }}>
                <label for="code">Six-digit pairing code</label>
                <div class="pair">
                  <input id="code" type="text" inputmode="numeric" spellcheck="false" autocomplete="off"
                    placeholder="000 000" bind:value={code} aria-describedby="code-help" />
                  <button type="submit" class="primary" disabled={!digits}>Review <Icon name="arrow-right" /></button>
                </div>
                <p id="code-help" class:warning={code.length >= 6 && !digits}>{code.length >= 6 && !digits ? 'Enter all six digits shown on your 3DS.' : 'Find this code below the address on your 3DS.'}</p>
              </form>
            {/if}
          </section>
        {:else if step === 'review'}
          <section class="left">
            <img class="console" src="/devices/console.svg" alt="" />
            <h2>Accept on your 3DS</h2>
            <p>After you send, check the filename and size on your console, then tap <b>Accept</b>.</p>
            {#if file.kind === 'cia'}<p>You’ll confirm installation separately on the console.</p>{/if}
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
              <div><strong>{consoleName}</strong><small>{endpoint}</small></div>
            </div>
            <div class="actions">
              <button class="link" onclick={() => go('console')}><Icon name="arrow-left" />Back</button>
              <button class="primary" disabled={!!$pendingReceipt} onclick={send}>Send to 3DS <Icon name="arrow-right" /></button>
            </div>
          </section>
        {:else}
          <section class="outcome">
            {#if step === 'sending'}
              <div class="symbol"><Spinner size={34} /></div>
              <h1 tabindex="-1" bind:this={heading} aria-live="polite">{!total ? 'Preparing transfer' : bytes < total ? 'Sending to your 3DS' : 'Waiting for confirmation'}</h1>
              <p>{file.name} → {consoleName} · {endpoint}</p>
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
              <p>{file.name} → {consoleName} · {endpoint}</p>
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
              <p>{consoleName} confirmed receipt of <b>{file.name}</b>.</p>
              <small>{sent.length} {sent.length === 1 ? 'file' : 'files'} · {formatBytes(sent.reduce((sum, r) => sum + r.bytes_sent, 0))} · {endpoint}</small>
              {#if file.kind === 'cia'}<p>Confirm installation on your 3DS when ready.</p>{/if}
              <button class="primary" onclick={leave}>Send another <Icon name="arrow-right" /></button>
            {/if}
          </section>
        {/if}
      </div>
    {/key}
  </div>
{/if}

<style>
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
  .inline,.tip,.history summary,.item,.flow header,.flow header small,.actions,.pair,.flow li {display:flex;align-items:center;gap:12px}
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
  .primary,.secondary,.receiver {min-height:46px;padding:11px 20px;border-radius:10px;font-size:15px}
  .primary {background:var(--accent-solid);color:var(--accent-on-solid)}
  .secondary {background:var(--bg-btn)}
  .receiver {width:100%;margin:4px 0;justify-content:start;border:1px solid var(--border);font-size:14px;text-align:left;flex-wrap:wrap}
  .receiver strong {flex:1;min-width:100px;font-size:15px}
  .receiver small {margin-top:0}
  .receiver[aria-pressed=true] {border-color:var(--accent);background:var(--accent-soft-bg);color:var(--accent)}
  .primary:hover:not(:disabled) {background:#d6ffe5}
  .secondary:hover:not(:disabled),.receiver:hover {background:var(--bg-hover)}
  .switch {display:flex;margin-top:6px;font-size:14px;color:var(--text-secondary)}
  .flow details {color:var(--text-secondary);margin:8px 0 22px}
  .flow details summary {font-weight:600}
  .flow label {font-weight:600;font-size:15px;display:block;margin:12px 0 10px}
  .flow input {width:100%;min-width:0;height:48px;color:white;font:500 16px ui-monospace,Menlo,monospace;border-radius:9px;padding:0 15px;border-color:#78968d}
  .flow input::placeholder {color:#93aaa2}
  .flow .pair input {font-size:20px;letter-spacing:.14em;flex:1 1 152px;width:auto}
  .pair button {flex:none;white-space:nowrap;min-height:48px}
  .pair {flex-wrap:wrap}
  .flow form p,#address-help {font-size:14px}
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
    .shelf,.stage {grid-template-columns:1fr;gap:18px}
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
</style>
