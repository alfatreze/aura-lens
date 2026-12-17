<script lang="ts">
  import {supportSnapshot,saveSupportFile,supportDestination,previewPrivateReport,submitPrivateReport,deletePrivateReport} from '../api';
  import {dualRoute,decodeProbe,probeAdvice,mayContainPrivateDetails} from '../support';
  import Button from '../ui/Button.svelte';
  import Modal from '../ui/Modal.svelte';
  import Icon from '../ui/Icon.svelte';

  let {close,path,channel,screen}:{close:()=>void;path:string|null;channel:boolean;screen:string}=$props();
  let step=$state<'details'|'test'|'review'|'send'|'delete'|'sent'|'deleted'>('details');
  import {onMount,untrack} from 'svelte';
  let origin=$state<string|null>(null), privateJson=$state(''), invite=$state(''), reference=$state('');
  let agreed=$state(false);
  onMount(()=>{void supportDestination().then(value=>{origin=value}).catch(()=>{origin=null})});
  const topics:Record<string,string>={browse:'Library',profiles:'Profiles & saves',software:'Software',push3ds:'Air Sync',overview:'Card detection',switcher:'Startup'};
  let category=$state(untrack(()=>topics[screen]??'Other')),frequency=$state('Unknown'),notes=$state('');
  let history=$state(true),card=$state(false),loading=$state(false);
  const ready=$derived(!loading && agreed && /^[a-f0-9]{64}$/.test(invite.trim()));
  let codes=$state(['','']),message=$state(''),error=$state(''),json=$state('');
  const tests=$derived(codes.map(decodeProbe));
  const privacyHint=$derived(mayContainPrivateDetails(notes));
  const invalid=$derived(codes.some((c,i)=>c.trim()&&!tests[i]));
  function go(to:typeof step){
    step=to;message='';error='';agreed=false;invite='';
  }
  async function review(){
    if(loading||invalid)return;
    loading=true;error='';
    try{
      const data=await supportSnapshot(card?path:null,history);
      json=JSON.stringify({schema:'aura.support.v1',screen,category,frequency,
        ...(notes.trim()?{user_description:notes.trim()}:{}),
        ...data,storage_tests:tests.filter(Boolean)},null,2);
      go('review');
    }catch(e){error=String(e)}finally{loading=false}
  }
  async function preparePrivate(){
    if(!origin||loading||step!=='review')return;
    loading=true;error='';
    try{
      privateJson=await previewPrivateReport(json);
      go('send');
    }catch(e){error=String(e)}finally{loading=false}
  }
  async function confirmAction(){
    if(!origin||!ready||!['send','delete'].includes(step))return;
    loading=true;error='';
    try{
      if(step==='send'){
        reference=await submitPrivateReport(origin,invite.trim(),privateJson,agreed);
        go('sent');
      }else{
        await deletePrivateReport(origin,invite.trim(),agreed);
        go('deleted');
      }
    }catch(e){error=String(e);agreed=false}finally{loading=false}
  }
  async function save(probe:boolean){
    loading=true;error='';message='';
    try{
      if(await saveSupportFile(probe?null:json))
        message=probe?'Test app saved. Eject the card before using it.':'Report saved locally. Attach it to your support request when ready.';
    }catch(e){error=String(e)}finally{loading=false}
  }
</script>

<Modal open locked={loading} title={step==='test'?'Test dual-card access':step==='review'?'Review report':step==='send'?'Review private report':step==='delete'?'Delete a private report':'Help & diagnostics'} onclose={close}>
  <div class="support" inert={loading}>
    {#if step==='details'}
      <h2>Report a problem</h2>
      <p>Prepare a local report for support. Nothing is sent automatically.</p>
      <div class="pair">
        <label>What went wrong?
          <select bind:value={category}>
            {#each ['DS games','Card detection','Air Sync','Transfers','Profiles & saves','Software','Library','Startup','Other'] as option}<option>{option}</option>{/each}
          </select>
        </label>
        <label>How often?
          <select bind:value={frequency}>
            {#each ['Unknown','Once','Sometimes','Every time'] as option}<option>{option}</option>{/each}
          </select>
        </label>
      </div>
      <label>What happened? <span>Optional</span>
        <textarea rows="4" maxlength="1600" bind:value={notes} placeholder="What did you do? What did you expect? What happened instead?"></textarea>
      </label>
      {#if privacyHint}
        <p role="alert">Your description may include a code, an address or a file path. Remove any private details before sharing.</p>
      {:else}
        <small>Your description is included as written. Leave out names, PINs, network addresses and file paths.</small>
      {/if}
      <section>
        <strong>Include in the report</strong>
        <p>Lens version, platform, screen and your answers</p>
        <label class="check"><input type="checkbox" bind:checked={history}/> Recent operations, timing and results from this session</label>
        {#if path}
          <label class="check"><input type="checkbox" bind:checked={card}/> Selected card type, setup checks and recognized log events</label>
        {/if}
        <small>Automatic checks exclude raw logs, game names, account IDs, profiles and saves.</small>
      </section>
      {#if channel}
        <button class="test" onclick={()=>go('test')} disabled={loading}>
          <img alt="" src="/devices/flashcart.svg" width="36" height="40"/>
          <span><strong>Test dual-card access</strong><small>{tests.filter(Boolean).length?tests.filter(Boolean).length+' test results included':'Optional · DSpico and console SD'}</small></span>
          <Icon name="arrow-right"/>
        </button>
      {/if}
      <footer>
        {#if origin}<Button disabled={loading} onclick={()=>go('delete')}>Delete a sent report…</Button>{/if}
        <Button variant="primary" loading={loading} disabled={invalid} onclick={review}>Preview report</Button>
      </footer>
    {:else if step==='test'}
      <h2>Can both cards be read?</h2>
      <p>Compare two ways of starting the same read-only check on a 3DS. Keep both cards inserted during each test.</p>
      <section>
        <strong>1 · Start from the flashcart</strong>
        <p>Save AuraProbe.nds to the flashcart, then launch it from Aura Lite or your DS menu. Use DSi mode if available.</p>
        <div><Button disabled={loading} onclick={()=>save(true)}><Icon name="download"/> Save AuraProbe.nds…</Button></div>
        {#if message}<p role="status">{message}</p>{/if}
      </section>
      <section>
        <strong>2 · Start from the console</strong>
        <p>Open the updated Aura TWL Bridge from the HOME Menu while holding X. If you have an older bridge, prepare the SD again in Software and reinstall the updated bridge first.</p>
      </section>
      <small>Saving the test app adds one file. The initial check reads boot files. With two verified DSpico volumes, press A to compare DS games and main saves. Both checks are read-only. Press START to exit.</small>
      {#each codes as _,i}
        {@const result=tests[i]}
        <label>Test code {i+1} <span>Optional</span>
          <input type="text" placeholder="D1-XXX-XX" bind:value={codes[i]} maxlength="9" spellcheck="false" autocomplete="off"/>
        </label>
        {#if result}
          <section>
            <strong>{result.source==='bridge'?'Bridge':'Standalone'} · {result.mode} · {result.driver}</strong>
            <p>{probeAdvice(result)}</p>
          </section>
        {:else if codes[i].trim()}
          <small role="alert">Check the code or clear this field.</small>
        {/if}
      {/each}
      {#if dualRoute(tests)}<section role="status"><strong>Using both cards</strong><p>{dualRoute(tests)}</p></section>{/if}
      <footer><Button disabled={invalid||loading} onclick={()=>go('details')}>Back to report</Button></footer>
    {:else if step==='send' || step==='delete'}
      <p class="origin">Private support at <strong>{origin}</strong></p>
      {#if step==='send'}
        <p>Only the JSON below goes into the report. Your written description stays on this Mac.</p>
        <textarea class="preview private" aria-label="Exact private report" readonly value={privateJson}></textarea>
        <small>Support keeps this report for up to seven days. Keep your original support code to delete it earlier.</small>
      {:else}
        <p>Use your original support code to permanently delete the report on this server. Your saved local files stay on this Mac.</p>
      {/if}
      <label>Private support code
        <input type="password" maxlength="64" autocomplete="off" spellcheck="false" bind:value={invite} oninput={()=>agreed=false}/>
      </label>
      <small>Use the 64-character code supplied by support. It travels separately to authorize this request. Never enter your console pairing code.</small>
      <label class="check">
        <input type="checkbox" bind:checked={agreed}/>
        {step==='send'?'I reviewed this JSON and agree to send it once to this address.':'I understand this permanently deletes the report.'}
      </label>
      <footer>
        <Button disabled={loading} onclick={()=>go(step==='send'?'review':'details')}>Cancel</Button>
        <Button variant="primary" disabled={!ready} loading={loading} onclick={confirmAction}>{step==='send'?'Send privately':'Delete report'}</Button>
      </footer>
    {:else if step==='sent' || step==='deleted'}
      {#if step==='sent'}
        <h2>Private report sent</h2>
        <p>Give support this reference <strong class="origin">{reference}</strong></p>
        <small>Keep the original private code if you want to delete this report before it expires in seven days.</small>
      {:else}
        <h2>Private report deleted</h2>
        <p>The report has been removed from the server.</p>
      {/if}
      <footer>
        {#if step==='sent'}<Button onclick={()=>go('delete')}>Delete report…</Button>{/if}
        <Button variant="primary" onclick={close}>Done</Button>
      </footer>
    {:else}
      <p>This is the entire file. Check your description before sharing it with support.</p>
      {#if privacyHint}<p role="alert">Choose Edit report to remove any private details before sharing.</p>{/if}
      <textarea class="preview" aria-label="Full report" readonly value={json}></textarea>
      {#if message}<p role="status">{message}</p>{/if}
      <footer>
        <Button disabled={loading} onclick={()=>go('details')}>Edit report</Button>
        {#if origin}<Button disabled={loading} onclick={preparePrivate}>Review for private support…</Button>{/if}
        <Button variant="primary" loading={loading} onclick={()=>save(false)}>Save report…</Button>
      </footer>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </div>
</Modal>

<style>
  .support,section{display:grid;gap:12px;line-height:1.45;font-size:14px;min-width:0}
  h2,p{margin:0}h2{font-size:21px;letter-spacing:-.03em}
  section,.test{padding:14px;border:1px solid var(--rule);border-radius:14px;gap:8px}
  .pair{display:grid;grid-template-columns:1fr 1fr;gap:12px}
  .check,.test,footer{display:flex;align-items:center;gap:10px}
  .test{font:inherit;text-align:left;background:var(--rail);color:inherit;cursor:pointer}
  .test span{flex:1}
  label{font-weight:600}.check{font-weight:400;cursor:pointer}
  small,label span,p{color:var(--text-muted);font-weight:400}
  small{display:block;font-size:13px}
  select,textarea,input[type=text],input[type=password]{display:block;margin-top:5px;width:100%;font:inherit;font-weight:400;border-radius:9px;border:1px solid var(--rule);background:var(--paper);color:inherit;padding:9px}
  input[type=text]{text-transform:uppercase;font-family:monospace}
  textarea{resize:vertical}
  footer{justify-content:flex-end;flex-wrap:wrap}
  .origin{overflow-wrap:anywhere}
  .preview.private{height:25vh}
  input[type=password]{font-family:monospace}
  .preview{background:var(--rail);height:44vh;max-height:48vh;min-width:0;white-space:pre-wrap;overflow-wrap:anywhere;overflow:auto;border-radius:12px;padding:12px;margin:0;font:12px/1.5 monospace}
  [role=status]{color:var(--accent)}
  [role=alert]{color:var(--danger, #ba582d)}
  @media(max-width:480px){.pair{grid-template-columns:1fr}footer{flex-wrap:wrap}}
</style>
