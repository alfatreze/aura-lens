// Exercise the Svelte views without mounting disks or launching the native app.
import assert from 'node:assert/strict';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { build } from 'vite';
import { render } from 'svelte/server';
import { readFile, writeFile, rm } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';

const fixture = `
  const { card, override, view, task, step, done }: any = $props();
  volumes = card.volumes;
  selectedPath = card.path;
  report = card.report;
  launchers = (globalThis as any).__updates?.files ?? [];
  inventory = card.inventory ?? null;
  targetOverride = override;
  activeTab = view;
  choosingSetup = view === 'setup';
  if (task) handleSelectPlan(task);
  if (step) handleSelectStep(step);
  if (done) backupReport = done;
  if (card.failedSetup) {
    builtPlan = {plan_id:'review',phase:task.steps[step].phase,console_steps:[],operations:[]} as any;
    execReport = {plan_id:'review',journal_path:'test-journal',records:[
      {status:'verified'}, {status:'failed',dest_rel:'loader.nds',detail:'Readback failed'}
    ]} as any;
  }
  card.capture?.({
    selectCard, refreshVolumes, beginSetup, exitGuide, dismissVolume, handleOpenBrowse,
    state: () => ({targetOverride, activeTab, report, inventory, selectedPath, choosingSetup, showShelf, dismissed, inspectError, canUseSwitcher})
  });
`;
const airFixture = `
  const test = (globalThis as any).__air;
  if (test) {
    step = test.step ?? 'choose';
    file = test.file ?? null;
    address = test.address ?? '';
    code = test.code ?? '';
    failure = test.failure ?? '';
    sent = test.sent ?? [];
    test.capture?.({ choose, review, send, leave, acknowledgeReceipt,
      enterAddress: (value: string) => address = value,
      enterCode: (value: string) => code = value,
      read: () => ({step, guided, file, address, code, paired, history, sent, failure}) });
  }
`;
const entry = 'virtual:workbench-tests';
const output = await build({
  logLevel: 'error',
  configFile: false,
  plugins: [svelte({ preprocess: { script({content,filename}) {
    if (filename.endsWith('/DsSupport.svelte')) return {code:content + `
      const test = (globalThis as any).__dsStatus;
      if (test) { status = test; route = test.route; open = true; }
    `};
    if (filename.endsWith('/Support.svelte')) return {code:content
      .replace('await submitPrivateReport(', 'await test.send(')
      .replace('await deletePrivateReport(', 'await test.remove(') + `
      const test=(globalThis as any).__supportFixture;
      if(test){
        notes=test.notes??'';
        origin=test.origin??null;
        step=test.step??'details';
        privateJson=test.body??'';
        invite=test.code??'';
        agreed=test.agreed??false;
        test.capture?.({review,confirmAction,read:()=>({json,error,step,agreed,invite})});
      }
    `};
    if (filename.endsWith('/Shortcuts.svelte')) return {code:content + `
      results=local.map(source=>({source,guide:guide(source.target==='nintendo_3ds'
        ?{...standardConsole,luma:true,payloads:['GodMode9.firm'],rosalina:'L+Down+Select'}
        :{...standardConsole,console:false,lite:true,enhanced:true,quick:[['Test',2944,true]]})}));
      const test=(globalThis as any).__shortcuts;
      if(test?.source)choose(local.find(s=>s.name===test.source)!.path);
      if(test?.action)selected=rows.find(r=>r.action===test.action)!.id;
    `};
    if (filename.endsWith('/GameTransfers.svelte')) return {code:content.replace('()=>transferGame(', '()=>(globalThis as any).__batchSend(') + `
      const test=(globalThis as any).__batch;
      if(test){
        plan=test.plan;target=plan!.selected_card??'air';address=test.address;code=test.code;
        rows=makeQueue(plan!);paths=rows.map(r=>r.source);
        test.capture?.({run,edit,read:()=>({rows,stats,finished,active,code,pause,message,history})});
      }
    `};
    if (filename.endsWith('/AirSyncView.svelte')) return {code:content.replace('() => pushFileTo3ds(', '() => ((globalThis as any).__singleSend || pushFileTo3ds)(').replace('() => pushEffectPackTo3ds(', '() => ((globalThis as any).__singleSend || pushEffectPackTo3ds)(') + airFixture};
    if (filename.endsWith('/ProfileSync.svelte')) return {code:content.replaceAll("invoke<Pair>('sync_players',", "test.invoke('sync_players',") + `
      const test=(globalThis as any).__sync;
      if(test){
        open=true;step='players';lite='lite';aura='console';
        sel={aura:'kid1',lite:'kid2',identity:'keep',games:true};
        pair=test.data;quick=true;
        if(test.details){sel={...sel,identity:'aura',games:false,preferences:true};sharePicture=test.consent;quick=false;}
        test.capture({advance,read:()=>({step,error,choices})});
      }
    `};
    if (filename.endsWith('/ProfilesView.svelte')) return {code:content + "inventory = (globalThis as any).__players; if ((globalThis as any).__recovery) {openRecovery(inventory!.quarantinedSaves[0]); recipient='owner001'; recoveryReview=(globalThis as any).__recovery;} if ((globalThis as any).__edit) { openEditor(inventory!.items[0].profile); browsingSet = (globalThis as any).__setIndex ?? 0; }"};
    if (filename.endsWith('/SoftwareView.svelte')) return {code:content + `
      page=(globalThis as any).__page||'main';
      const test=(globalThis as any).__updates;
      if(test){
        status=test.status??null;
        test.software=()=>({page,picked});
      }
    `};
    if (filename.endsWith('/CommunityView.svelte')) return {code:content
      .replace("invoke<Release>('review_homebrew',", "(globalThis as any).__updates.review(") + `
      const test=(globalThis as any).__updates;
      if(test&&detail)test.app={check,read:()=>({file,review,error})};
    `};
    if (filename.endsWith('/UpdateCentre.svelte')) return {code:content + `
      const test=(globalThis as any).__updates;
      if(test){
        presence=test.presence??null;rows=test.rows??[];
        if(test.slug)openApp(test.slug);
        test.centre={reviewLauncher,reviewSystem,showReleases,openApp,read:()=>detail};
      }
    `};
    if (filename.endsWith('/App.svelte')) return {code:content + fixture};
  } } }), {
    name: 'workbench-fixtures', enforce: 'pre',
    resolveId(id) { if (id === entry) return '\0' + entry; },
    load(id) {
      if (id === '\0' + entry) return [
        "export {guide,dsCombo,sources,standardConsole} from '/src/lib/shortcuts.ts'",
        "export {default as ProfileSync} from '/src/lib/views/ProfileSync.svelte'",
        "export {default as DsSupport} from '/src/lib/views/DsSupport.svelte'",
        "export {default as Support} from '/src/lib/views/Support.svelte'",
        "export {decodeProbe,probeAdvice} from '/src/lib/support.ts'",
        "export {combine,remember,linkFor,renameLink} from '/src/lib/profileSync.ts'",
        "export {gameInfo,libretroName} from '/src/lib/gameDetails.ts'",
        "export {community,compatible,targetModel} from '/src/lib/community.ts'",
        "export {editValue, currentValue} from '/src/lib/cardFiles.ts'",
        "export {default as LibraryArtwork} from '/src/lib/views/LibraryArtwork.svelte'",
        "export {pictureSize,thumbnail,playStats, duration, portraitSets, playerTitles, separateSaves, readSet, writeSet} from '/src/lib/players.ts'",
        "export {inGroup, libraryItems} from '/src/lib/library.ts'",
        "export {default as GameTransfers} from '/src/lib/views/GameTransfers.svelte'",
        "export {summary,moveRow,makeQueue,eligibleCards,initialDestination} from '/src/lib/batch.ts'",
        "export {default as AirSync} from '/src/lib/views/AirSyncView.svelte'",
        "export {acknowledgeReceipt,awaitReceipt} from '/src/lib/receipt.ts'",
        "export {mayContainPrivateDetails} from '/src/lib/support.ts'",
        "export {secureAddress, validSecureKey, receiverAddress, transferIssue} from '/src/lib/transfer.ts'",
        "export {default as App} from '/src/App.svelte'",
        "export {inspectProfiles, inspectCard, listVolumes, runBackupCard, browseCard} from '/src/lib/api.ts'",
        "export {backupTask, preferredVolume, device} from '/src/lib/workbench.ts'",
        "export {proposePlansForCard} from '/src/lib/plans.ts'",
      ].join(';');
    },
  }],
  build: { ssr: true, write: false, rollupOptions: {external: ['svelte'], input: entry, output: {inlineDynamicImports:true}} },
});
const file = resolve('node_modules/.workbench-' + process.pid + '.mjs');
await writeFile(file, output.output[0].code);
try {
  const { ProfileSync,acknowledgeReceipt,awaitReceipt,mayContainPrivateDetails,secureAddress,validSecureKey,DsSupport,Support,decodeProbe,probeAdvice,GameTransfers,makeQueue,moveRow,summary,eligibleCards,initialDestination,guide:shortcutsGuide, dsCombo, sources, standardConsole, combine, remember, linkFor, renameLink, pictureSize, thumbnail, gameInfo, libretroName, compatible, community, targetModel, editValue, currentValue, playStats, duration, portraitSets, playerTitles, separateSaves, readSet, writeSet, inspectProfiles, App, LibraryArtwork, inGroup, libraryItems, AirSync, receiverAddress, transferIssue, inspectCard, browseCard, listVolumes, preferredVolume, device, backupTask, runBackupCard, proposePlansForCard } = await import(pathToFileURL(file));
  assert.equal(decodeProbe('D1-3FE-64').distinct,true);
  assert.equal(decodeProbe('D1-3FE-64').cart,'loader');
  assert.equal(decodeProbe('D1-2FE-71').cart,'boot');
  assert.equal(decodeProbe('d13ff63').source,'bridge');
  assert.equal(decodeProbe('D1-3FE-63'),null);
  assert.equal(decodeProbe('D1-3FE-64 /Users/Alice'),null);
  assert.match(probeAdvice(decodeProbe('D1-253-3B')),/No Slot-1 driver/);
  const volumes = await listVolumes();
  async function screen(name, view = 'overview', override = null, action = null, step = 0, completed = false, failedSetup = false) {
    const path = volumes.find(v => v.name === name).path;
    const deferred = volumes.find(v => v.path === path).detected_target === 'unknown' && !override && action !== 'inspect';
    const report = deferred ? null : await inspectCard(path, override);
    const task = action === 'backup' ? backupTask : action === 'setup' ? proposePlansForCard(report).find(p => p.steps.length) : null;
    const done = completed ? await runBackupCard(path, '/mock', 'full') : null;
    if (report?.is_uf2_bootloader) view = 'overview';
    const inventory = report && ['overview', 'browse', 'files', 'profiles'].includes(view) && report.detected_target !== 'unknown' ? await browseCard(path) : null;
    return render(App, { props: {card: {path, report, volumes, inventory, failedSetup}, view, override, task, step, done} }).body
      .replace(/<!--.*?-->/gs,'').replace(/<aside.*?<\/aside>/gs,'').replace(/<dialog.*?<\/dialog>/gs,'');
  }
  {
    const scan={...standardConsole,luma:true,rosalina:'R + Up + X',payloads:['GodMode9.firm']};
    const sheet=shortcutsGuide(scan);
    assert.equal(sheet.rows.find(r=>r.action==='Open Rosalina').keys,'R+Up+X');
    assert.ok(sheet.rows.some(r=>r.action==='Open GodMode9'&&r.keys==='Start'&&r.stage==='At power-on'));
    assert.equal(sheet.rows.find(r=>r.action==='Open Rosalina').stage,'After startup');
    assert.ok(!shortcutsGuide(standardConsole).rows.some(r=>/GodMode9|Luma|Rosalina/.test(r.action)));
    const multiple=shortcutsGuide({...scan,payloads:['GodMode9.firm','x_Dump.firm']});
    assert.ok(multiple.rows.some(r=>r.action==='Choose a startup tool'&&r.keys==='Start'&&r.instruction.includes('GodMode9')));
    assert.ok(multiple.rows.some(r=>r.action==='Open Dump'&&r.keys==='X'));
    assert.ok(!multiple.rows.some(r=>r.action==='Open GodMode9'&&r.keys==='Start'));
    assert.equal(dsCombo(2944),'L+R+Down+Y');
    assert.equal(dsCombo(0x1000),'');
    const lite={...standardConsole,console:false,quick:[['Test',2944,true],['Other',516,false]],enhanced:true};
    const boot={switcher_installed:true,config:{menu_hotkey:'SELECT'},warnings:[],shells:[
      {file_exists:true,entry:{enabled:true,family:'aura_lite',name:'Aura Lite',hotkey:'A'}},
      {file_exists:false,entry:{enabled:true,name:'Missing',hotkey:'B'}},
      {file_exists:true,entry:{enabled:false,name:'Disabled',hotkey:'R'}}]};
    const cart=shortcutsGuide(lite,boot);
    assert.ok(cart.rows.some(r=>r.action==='Start Aura Lite'&&r.keys==='A'));
    assert.ok(cart.rows.some(r=>r.action==='Choose a flashcart menu'&&r.keys==='Select'));
    assert.ok(cart.rows.some(r=>r.stage==='In a DS game'&&r.origin.includes('Test')&&r.keys==='L+R+Down+Y'));
    assert.ok(!cart.rows.some(r=>/Disabled|Missing|Rosalina|Other/.test(r.action+r.origin)||r.stage==='At power-on'));
    assert.ok(cart.warnings.some(w=>w.includes('Missing')));
    assert.equal(shortcutsGuide({...lite,enhanced:false},boot).rows.some(r=>r.stage==='In a DS game'),false);
    assert.equal(shortcutsGuide({...scan,rosalina:'bad'}).rows.some(r=>r.action==='Open Rosalina'),false);
    assert.ok(sources(volumes).some(v=>v.name==='PICO')&&sources(volumes).some(v=>v.name==='N3DS'));
    assert.ok(!sources(volumes).some(v=>v.name==='EXTERNAL'));
    const together=await screen('N3DS','shortcuts');
    assert.match(together,/Together.*Console diagram. Hold Start, then tap Power.*At power-on.*After startup.*In a DS game/s);
    assert.doesNotMatch(together,/FBI|Checkpoint|Expand all/);
    try {
      globalThis.__shortcuts={source:'PICO'};
      const isolated=await screen('PICO','shortcuts');
      assert.match(isolated,/Return to the launcher/);
      assert.doesNotMatch(isolated,/Open GodMode9|Open Rosalina/);
      globalThis.__shortcuts={source:'N3DS',action:'Open Rosalina'};
      const consoleOnly=await screen('N3DS','shortcuts');
      assert.match(consoleOnly,/Console diagram. L \+ Down \+ Select/);
      assert.doesNotMatch(consoleOnly,/Return to the launcher/);
    } finally {delete globalThis.__shortcuts;}
  }
  const external = volumes.find(v => v.name === 'EXTERNAL');
  assert.equal(preferredVolume([external]), undefined);
  assert.equal(preferredVolume([external, ...volumes]).name, 'N3DS');
  assert.equal(device('unknown', external.media_kind).role, 'External drive');
  assert.equal(device('unknown').role, 'Volume');
  assert.equal(device('unknown','usb_reader').role, 'USB card reader');
  assert.equal(preferredVolume([{...external,media_kind:'usb_storage',detected_target:'nintendo_3ds'}]),undefined);
  assert.equal(preferredVolume([{...external,media_kind:'usb_reader',detected_target:'unknown'}]),undefined);
  assert.equal(preferredVolume([{...external,media_kind:'usb_reader',detected_target:'nintendo_3ds'}]).detected_target,'nintendo_3ds');
  assert.equal(device('unrecognized_type', 'sd').role, 'SD card');
  let actions;
  const {body} = render(App, {props:{card:{path:null, report:null, volumes, capture: a => actions = a}, view:'overview', override:null}});
  const sidebar = body.match(/<aside.*?<\/aside>/s)[0];
  assert.doesNotMatch(sidebar, /Pack manifests/);
  assert.match(sidebar, /Other drives.*External drive.*EXTERNAL/s);
  assert.doesNotMatch(sidebar.match(/<nav.*?<\/nav>/s)[0], /EXTERNAL/);
  const path = name => volumes.find(v => v.name === name).path;
  await actions.selectCard(external.path);
  assert.equal(actions.state().selectedPath, null);
  await actions.selectCard(path('PICO'), 'dspico_sd');
  await actions.refreshVolumes();
  assert.equal(actions.state().targetOverride, 'dspico_sd');
  assert.equal(actions.state().canUseSwitcher, true);
  let replacement;
  const previous = volumes.map(v=>v.name==='PICO'?{...v,root_token:'previous-device'}:v);
  render(App,{props:{card:{path:path('PICO'),volumes:previous,report:actions.state().report,capture:a=>replacement=a},view:'overview',override:'dspico_sd'}}).body;
  await replacement.refreshVolumes(false);
  assert.equal(replacement.state().targetOverride, null);
  assert.equal(replacement.state().selectedPath, null);
  assert.equal(replacement.state().report, null);
  await actions.selectCard(path('N3DS'));
  assert.equal(actions.state().report.target, 'nintendo_3ds');
  assert.equal(actions.state().activeTab, 'overview');
  assert.equal(actions.state().canUseSwitcher, false);
  await actions.selectCard(path('ARCHIVE'));
  assert.equal(actions.state().report, null);
  assert.equal(actions.state().showShelf, true);
  actions.handleOpenBrowse();
  assert.equal(actions.state().inventory, null);
  actions.dismissVolume();
  assert.equal(actions.state().selectedPath, null);
  assert.deepEqual(actions.state().dismissed, [path('ARCHIVE')]);
  await actions.selectCard(path('ARCHIVE'), null, true, true);
  assert.equal(actions.state().report.target, 'unknown');
  assert.equal(actions.state().showShelf, true);
  await actions.beginSetup('dspico_sd');
  assert.equal(actions.state().choosingSetup, false);
  await actions.selectCard(path('UNTITLED'));
  await actions.beginSetup('dspico_sd');
  assert.equal(actions.state().choosingSetup, true);
  actions.exitGuide();
  assert.equal(actions.state().showShelf, true);
  assert.equal(actions.state().report, null);
  const overview = await screen('N3DS');
  function dsPanel(overrides) {
    globalThis.__dsStatus = {route:'ask',cfw:true,available:true,boot:true,bridge:true,runtime:true,aura:false,token:'test',...overrides};
    try {
      return render(DsSupport,{props:{path:path('N3DS'),onChanged:()=>{}}}).body;
    } finally { delete globalThis.__dsStatus; }
  }
  const missingBundle = dsPanel({available:false});
  assert.match(missingBundle, /verify the included DS software/);
  assert.doesNotMatch(missingBundle, /Prepare SD &/);
  assert.doesNotMatch(dsPanel({cfw:false}), /Prepare SD &/);
  assert.match(dsPanel({}), /Prepare SD &/);
  const stagedBundle = dsPanel({aura:true});
  assert.match(stagedBundle, /000480044841554C/);
  assert.doesNotMatch(stagedBundle, /Prepare SD &/);
  let reportHarness;
  globalThis.__supportFixture={notes:"I used 123 456 on /Volumes/Card",capture:v=>reportHarness=v};
  const privacyHint=render(Support,{props:{close:()=>{},path:'/Volumes/Private',channel:false,screen:'profiles'}}).body;
  delete globalThis.__supportFixture;
  assert.match(privacyHint,/Remove any private details/);
  await reportHarness.review();
  const preview=reportHarness.read();
  assert.equal(preview.error,'');
  assert.equal(preview.step,'review');
  const snapshot=JSON.parse(preview.json);
  assert.equal(snapshot.schema,'aura.support.v1');
  assert.equal(snapshot.card,null);
  assert.equal(snapshot.channel,'preview');
  assert.doesNotMatch(preview.json,/Private/);
  const privateActions=[];
  const privatePanel=(agreed,step='send')=>{
    globalThis.__supportFixture={step,origin:'https://fixture.invalid',body:'{"schema":"aura.support.v1"}',
      code:'a'.repeat(64),agreed,capture:v=>reportHarness=v,
      send:(...args)=>{privateActions.push(args);return 'f'.repeat(24)},
      remove:(...args)=>{privateActions.push(args)}
    };
    const html=render(Support,{props:{close:()=>{},path:null,channel:false,screen:'profiles'}}).body;
    delete globalThis.__supportFixture;
    return html;
  };
  assert.match(privatePanel(false),/fixture.invalid.*Exact private report.*Send privately/s);
  await reportHarness.confirmAction();
  assert.equal(privateActions.length,0);
  privatePanel(true);
  await reportHarness.confirmAction();
  assert.deepEqual(privateActions,[['https://fixture.invalid','a'.repeat(64),'{"schema":"aura.support.v1"}',true]]);
  assert.equal(reportHarness.read().step,'sent');
  assert.equal(reportHarness.read().invite,'');
  assert.equal(reportHarness.read().agreed,false);
  privatePanel(false,'delete');
  await reportHarness.confirmAction();
  assert.equal(privateActions.length,1);
  privatePanel(true,'delete');
  await reportHarness.confirmAction();
  assert.equal(reportHarness.read().step,'deleted');
  assert.equal(privateActions.length,2);
  const supportPanel=render(Support,{props:{close:()=>{},path:'/Volumes/Private',channel:true,screen:'profiles'}}).body;
  assert.match(supportPanel,/Report a problem.*Test dual-card access.*Preview report/s);
  assert.doesNotMatch(supportPanel,/Volumes|Private|checked[^>]*> Selected card/);
  const offlinePanel=render(Support,{props:{close:()=>{},path:null,channel:false,screen:'overview'}}).body;
  assert.match(offlinePanel,/Preview report/);
  assert.doesNotMatch(offlinePanel,/Send privately|Delete a sent report/);
  assert.doesNotMatch(offlinePanel,/Selected card type|Test dual-card access/);
  assert.match(overview, /On this card.*Open library.*Profiles.*System software/s);
  assert.doesNotMatch(overview, /Filter library/);
  const consoleView = await screen('N3DS','browse');
  assert.match(consoleView, /Nintendo 3DS/);
  assert.match(consoleView, /Console SD/);
  assert.doesNotMatch(consoleView, /flashcart|Startup menu/i);
  assert.match(consoleView, /Overview.*Library.*Profiles.*Software.*Files &amp; settings/s);
  assert.match(consoleView, /Mario Kart DS/);
  assert.equal((consoleView.match(/type="search"/g) ?? []).length, 1);
  assert.equal((consoleView.match(/Filter library/g) ?? []).length, 1);
  assert.match(consoleView, />All<.*>Games<.*>Homebrew</s);
  assert.doesNotMatch(consoleView, />Summary<|Game saves|GodMode9.firm|Configuration files/);
  const profiles = globalThis.__players = await inspectProfiles(path('N3DS'));
  const playerView = await screen('N3DS', 'profiles');
  globalThis.__players={...profiles,manifest_exists:true,quarantinedSaves:[{titleIdHex:'00040000001B5000',dirName:'00040000001B5000_123',fileCount:1,timestamp:'123',totalBytes:8}]};
  const source={sha256:'incoming',totalBytes:8};
  globalThis.__recovery={source,previous:{sha256:'existing',totalBytes:6},player:'Owner',resuming:true};
  const showRecovery=async()=>render(App,{props:{card:{path:path('N3DS'),report:await inspectCard(path('N3DS')),volumes},view:'profiles'}}).body.replace(/<!--.*?-->/gs,'');
  const recoveryView=await showRecovery();
  assert.match(recoveryView,/Assign snapshot.*resume from the last verified step.*Archive the current snapshot.*Close for now/s);
  assert.match(recoveryView,/<button[^>]*disabled[^>]*>[^<]*Resume assignment/);
  globalThis.__recovery.resuming=false;
  assert.match(await showRecovery(),/Archive the current snapshot.*Keep current/s);
  globalThis.__recovery={source,previous:source,player:'Owner'};
  assert.match(await showRecovery(),/already has the same snapshot/);
  delete globalThis.__recovery;
  globalThis.__players=profiles;
  assert.match(playerView,/3DS saves.*Browse saves.*Owner’s activity.*2h 57m.*Launches.*8.*Titles played.*Mario Kart DS/s);
  assert.doesNotMatch(playerView,/Players &amp; saves/);
  const stats = playStats({playtime:[{id:'0004000000055200',playMinutes:0,playCount:1}]},[{id:'0004000000055200',name:'Game',path:'x'}]);
  assert.equal(stats.games[0].label,'Game');
  assert.equal(stats.launches,1);
  assert.equal(duration(stats.minutes),'0m');
  assert.equal(playStats({minutes_only:true,playtime:[{id:'ABCD',playMinutes:61,playCount:1}]},[]).launches,null);
  assert.match(playerView, /Owner’s saves.*Live \+ saved copy.*MarioKartDS.sav.*Card backups/s);
  assert.equal((playerView.match(/MarioKartDS.sav/g) ?? []).length, 1);
  assert.equal(portraitSets.length,10);
  assert.equal(new Set(portraitSets.map(s => s.url)).size, 10);
  for (const set of portraitSets) assert.equal(new Set(set.labels).size, 12);
  globalThis.__edit = true;
  const editor = render(App, {props:{card:{path:path('N3DS'),report:await inspectCard(path('N3DS')),volumes},view:'profiles'}}).body;
  assert.match(editor,/Upload photo.*Picture set.*Pixel pals.*Fantasy guild/s);
  assert.equal((editor.match(/class="choice/g) ?? []).length,12);
  for (const [index,set] of portraitSets.entries()) {
    globalThis.__setIndex = index;
    const sheet = render(App, {props:{card:{path:path('N3DS'),report:await inspectCard(path('N3DS')),volumes},view:'profiles'}}).body;
    assert.ok(sheet.includes('Set ' + (index + 1) + ' of 10'));
    assert.equal((sheet.match(/class="choice/g) ?? []).length,12);
    for (const label of set.labels) assert.ok(sheet.includes('aria-label="' + label + '"'));
    assert.ok(sheet.includes(set.url));
    const png = await readFile('public' + set.url);
    assert.equal(png.toString('ascii',1,4),'PNG');
    assert.ok(Math.abs(png.readUInt32BE(16) / png.readUInt32BE(20) - 4/3) < 0.02);
  }
  delete globalThis.__setIndex;
  delete globalThis.__edit;
  delete globalThis.__players;
  const storage = new Map();
  globalThis.localStorage = { getItem:k => storage.get(k), setItem:(k,v) => storage.set(k,v), removeItem:k => storage.delete(k) };
  writeSet('card','player','ink');
  assert.equal(readSet('card','player'),'ink');
  assert.equal(readSet('other','player'),'pixel');
  assert.equal(readSet('card','another'),'pixel');
  writeSet('card','player','pixel');
  assert.equal(storage.size,0);
  const guestA={uid:'kid1',name:'Alex',playtime:[{id:'AMCE',playMinutes:9,playCount:2}]};
  const guestB={uid:'kid2',name:'Al',playtime:[{id:'fat:/roms/nds/Kart.nds',playMinutes:12,playCount:1}]};
  const historyPair={scope:'console',players:[guestA,guestB],games:[],aliases:[{'games/kart.nds':'AMCE'},{'roms/nds/kart.nds':'AMCE'}]};
  remember(historyPair,'lite',{identity:'keep',games:false});
  for(const conflict of [true,false]){
    let flow;
    const calls=[];
    const data={...historyPair,token:'reviewed',aura:[guestA],lite:[guestB],games:[
      {name:'Race',code:'AMCE',trackable:true,tracked:true,same:false,state:conflict?'conflict':'lite_changed',suggested:conflict?null:'lite',aura_size:64,lite_size:64}]};
    globalThis.__sync={data,capture:f=>flow=f,invoke:async(method,args)=>{calls.push(args.approval);return data}};
    void render(ProfileSync).body;
    await flow.advance();
    assert.equal(flow.read().error,'');
    assert.equal(flow.read().step,conflict?'saves':'done');
    assert.equal(calls.length,conflict?1:2);
    if(!conflict)assert.deepEqual(calls[1],{token:'reviewed',tracked:['AMCE'],choices:{AMCE:'lite'}});
    delete globalThis.__sync;
  }
  for(const consent of [false,true]){
    let flow;
    const calls=[];
    const portrait={set:255,pixels:Buffer.alloc(2048,255).toString('base64')};
    const data={...historyPair,token:'matched',aura:[{...guestA,avatar:1,portrait}],lite:[guestB]};
    globalThis.__sync={data,details:true,consent,capture:f=>flow=f,invoke:async(method,args)=>{calls.push(structuredClone(args));return data}};
    assert.match(render(ProfileSync).body,/personal photo/);
    await flow.advance();
    assert.equal(flow.read().step,'review');
    assert.deepEqual(calls[0].selection.portrait,consent?portrait:null);
    assert.equal(calls[0].selection.preferences,true);
    await flow.advance();
    assert.equal(flow.read().step,'done');
    assert.deepEqual(calls[1].selection,calls[0].selection);
    assert.equal(calls[1].approval.token,'matched');
    assert(!JSON.stringify([...storage]).includes(portrait.pixels));
    delete globalThis.__sync;
  }
  const guestLink=linkFor('lite','kid2','Al');
  assert.deepEqual(combine(guestB.playtime,guestLink.player.playtime,[],guestLink.aliases),[{id:'AMCE',playMinutes:21,playCount:3}]);
  renameLink('lite','kid2','Al','遊び');
  assert.equal(linkFor('lite','kid2','遊び').peer,JSON.stringify(['console','kid1']));
  assert.equal(linkFor('console','kid1','Alex').player.name,'遊び');
  assert.equal(combine([{id:'fat:/DS/Game.nds',playMinutes:1,playCount:1}],[{id:'sdmc:\\DS\\GAME.nds',playMinutes:1,playCount:1}]).length,1);
  const png = Buffer.from('89504e470d0a1a0a0000000d494844520000753000007530','hex');
  const huge = new Blob([png],{type:'image/png'});
  assert.deepEqual(pictureSize(await huge.arrayBuffer(),huge.type),[30000,30000]);
  await assert.rejects(thumbnail(huge),/40 megapixels/);
  const jpg = new Blob([Buffer.from('ffd8ffe000040102ffc00008080009001001','hex')]);
  assert.deepEqual(pictureSize(await jpg.arrayBuffer(),'image/jpeg'),[16,9]);
  const webp = new Blob([Buffer.from('524946461600000057454250565038580a000000000000000f0000080000','hex')]);
  assert.deepEqual(pictureSize(await webp.arrayBuffer(),'image/webp'),[16,9]);
  delete globalThis.localStorage;
  assert.equal(playerTitles(profiles.items[0],profiles).length,1);
  const guest = {...profiles.items[0],profile:{uid8:'guest001',isOwner:false},ctr_3ds_title_ids:[]};
  const grouped = separateSaves({extras:[{kind:'save',rel_path:'_aura/p/guest001/nds/AMCE_abcdef12.sav'},
    {kind:'save',rel_path:'other.sav'}]}, {...profiles,items:[...profiles.items,guest]},
    [{kind:'game',platform:'NDS',saveKey:'AMCE_ABCDEF12.sav',save:'Game.sav',code:'AMCE'}]);
  assert.equal(grouped.byPlayer.get('guest001')[0].game.code,'AMCE');
  assert.equal(grouped.byPlayer.get('owner001')[0].path,'Game.sav');
  assert.equal(grouped.paired.has('other.sav'),false);
  const softwareReport = {...await inspectCard(path('N3DS')),root_token:'test-mount',cfw:'luma3ds',has_boot_firm:true,
    has_godmode9:true,luma_version:'13.1',godmode9_version:'2.1',likely_emunand_migrated:true,
    has_emunand_split:true,has_aura_3dsx:true,installed_modern_titles:['Checkpoint','FBI'],homebrew_apps:[]};
  const softScreen = view => render(App,{props:{card:{path:path('N3DS'),report:softwareReport,volumes},view}}).body
    .replace(/<!--.*?-->/gs,'').replace(/<dialog.*?<\/dialog>/gs,'');
  const software = softScreen('software');
  assert.match(software,/Update Centre/);
  {
    globalThis.__page='updates';
    const updates=globalThis.__updates={};
    const reopen=()=>softScreen('software');
    const page=reopen();
    assert.match(page,/Update Centre.*Aura Lens.*Releases.*Aura.*Luma3DS.*GodMode9.*Homebrew on this card.*Checkpoint.*FBI/s);
    assert.doesNotMatch(page,/Up to date|Update available|Install all/);
    const events=[];
    const priorWindow=globalThis.window;
    try {
      globalThis.window={dispatchEvent:event=>events.push(event.type)};
      updates.centre.showReleases();
      assert.deepEqual(events,['lens:releases']);
    } finally {if(priorWindow===undefined)delete globalThis.window;else globalThis.window=priorWindow}
    updates.centre.reviewLauncher();
    assert.equal(updates.software().picked,'aura-3ds-signature');
    reopen();updates.centre.reviewSystem();
    assert.match(updates.software().picked,/^(luma-quick-update|update-luma-keep-emunand)$/);
    const versions={cfw_state:'up_to_date',luma_installed_version:'13',luma_latest_version:'13',godmode9_installed_version:'2.1',godmode9_latest_version:'2.1',aura_outdated_files:[]};
    updates.status=versions;
    assert.match(reopen(),/Up to date/);
    updates.status={...versions,luma_latest_version:null};
    assert.doesNotMatch(reopen(),/Up to date/);
    updates.status={...versions,cfw_state:'update_available'};
    assert.match(reopen(),/Update available/);
    updates.status={...versions,cfw_state:'installed_offline'};
    assert.match(reopen(),/Offline/);
    updates.status=null;
    updates.files=[{label:'Installer',path:'cias/Aura.cia',status:'different'}];
    const differs=reopen();
    assert.match(differs,/Review version.*Installer.*cias\/Aura.cia/s);
    assert.doesNotMatch(differs,/Update available|Up to date/);
    updates.files=[{label:'Aura',path:'3ds/Aura/Aura.3dsx',status:'older'}];
    assert.match(reopen(),/Signed HOME Menu updates.*Update available.*Earlier build/s);
    globalThis.__page='main';
    assert.match(softScreen('overview'),/Aura update available.*0.4.0-dev.5.*Signed HOME Menu updates.*Review update/s);
    assert.match(reopen(),/Signed HOME Menu updates.*Update available.*Review update/s);
    updates.files.push({label:'Installer',path:'cias/Aura.cia',status:'newer'});
    assert.doesNotMatch(softScreen('overview'),/Aura update available/);
    assert.match(reopen(),/Newer installer on card/);
    globalThis.__page='updates';
    updates.files=[{label:'Aura',path:'3ds/Aura/Aura.3dsx',status:'same'}];
    assert.match(reopen(),/Matches bundle/);
    const signed={label:'Update',path:'_aura/update/card.aup',status:'same'};
    const receipt=(state,build,target)=>[{label:'CIA',path:'cias/Aura.cia',status:'same',native:{state,build,target}},signed];
    updates.files=[signed];
    assert.match(reopen(),/Confirm on 3DS/);
    updates.files=receipt('running',2,2);
    assert.match(reopen(),/Ready to install/);
    updates.files=receipt('restart',2,3);
    assert.match(reopen(),/Restart Aura/);
    updates.files=receipt('recovery',2,3);
    assert.match(reopen(),/Recovery required/);
    updates.files=receipt('running',5,5);
    assert.match(reopen(),/HOME Menu up to date/);
    updates.files.push({label:'Launcher',path:'3ds/Aura/Aura.3dsx',status:'older'});
    assert.match(reopen(),/HOME Menu app is current.*SD update available/s);
    updates.files=receipt('running',6,6);
    assert.match(reopen(),/Newer console version/);
    updates.files=[];
    const flashUpdates=await screen('PICO','software');
    assert.match(flashUpdates,/Update Centre.*Aura Lite.*Pico-Launcher.*DSpico.*USB bootloader/s);
    assert.doesNotMatch(flashUpdates,/Luma3DS|GodMode9/);
    updates.centre.reviewLauncher();
    assert.equal(updates.software().picked,'aura-lite-signature');
    const uf2=await screen('RPI-RP2');
    assert.match(uf2,/Update Centre.*DSpico firmware.*Review firmware/s);
    assert.doesNotMatch(uf2,/Homebrew on this card|Aura Lite|Luma3DS/);
    updates.centre.reviewSystem();
    assert.equal(updates.software().page,'main');
    updates.rows=[
      {title:'Example',slug:'installed',systems:['3DS'],ids:[12345],files:['Example.3dsx'],version:'1.2',categories:['utility']},
      {title:'Example',slug:'staged',systems:['3DS'],ids:[],files:['Extra.cia'],categories:['utility']},
    ];
    updates.presence={id:'reviewed-card',files:['cias/staged-Extra.cia'],installed:[12345*256],menu:false};
    const appList=reopen();
    assert.match(appList,/Example.*HOME Menu · Catalog 1.2.*Review release/s);
    updates.centre.openApp('staged');
    assert.equal(updates.centre.read(),null);
    updates.centre.openApp('installed');
    const active=updates.centre.read();
    assert.equal(active.app.slug,'installed');
    assert.equal(active.presence.id,'reviewed-card');
    active.onclose();
    assert.equal(updates.centre.read(),null);
    updates.slug='installed';
    const focused=render(App,{props:{card:{path:path('N3DS'),report:softwareReport,volumes},view:'software'}}).body;
    assert.match(focused,/Example.*Example.3dsx.*Check release &amp; review update/s);
    assert.doesNotMatch(focused,/Refresh catalog|Extra.cia|Back up &amp; replace file/);
    const requested=[];
    updates.review=async args=>{requested.push(args);return {same:true}};
    await updates.app.check();
    assert.equal(requested.length,1);
    assert.deepEqual(requested[0],{cardPath:softwareReport.card_path,wifi:null,linkKey:null,slug:'installed',
      file:'Example.3dsx',model:'unknown',expectedId:'test-mount'});
    updates.rows[0].requirements={'Example.3dsx':'new'};
    const modelSpecific=render(App,{props:{card:{path:path('N3DS'),report:softwareReport,volumes},view:'software'}}).body;
    assert.match(modelSpecific,/Target console model.*New 3DS only.*Choose your console model/s);
    await updates.app.check();
    assert.equal(requested.length,1);
    updates.presence=null;
    updates.slug='checkpoint';
    updates.rows.push({title:'Checkpoint',slug:'checkpoint',systems:['3DS'],files:['Checkpoint.3dsx'],ids:[56789],categories:['utility']});
    const offline=render(App,{props:{card:{path:path('N3DS'),report:softwareReport,volumes},view:'software'}}).body;
    assert.doesNotMatch(offline,/Check release &amp; review update/);
    assert.match(offline,/verify its identity/);
    await updates.app.check();
    assert.equal(requested.length,1);
    // DS flashcarts have no 3DS ID. A successful scan still permits a DS file review.
    updates.rows=[{title:'Cart utility',slug:'cart-util',systems:['DS'],ids:[],files:['Cart.nds'],categories:['utility']}];
    updates.presence={id:'',files:['Homebrew/Cart.nds'],installed:[],menu:false};
    updates.slug='cart-util';
    const cart=await screen('PICO','software');
    assert.match(cart,/Cart utility.*Homebrew\/Cart.nds.*Review release/s);
    await updates.app.check();
    assert.equal(requested.length,2);
    assert.equal(requested[1].slug,'cart-util');
    assert.equal(requested[1].file,'Cart.nds');
    assert.equal(requested[1].cardPath,path('PICO'));
    delete globalThis.__updates;
    delete globalThis.__page;
  }
  assert.match(software,/DS game support/);
  assert.doesNotMatch(await screen('PICO','software'),/DS game support/);
  assert.match(software,/Aura.*Homebrew.*2 of 6 essentials detected.*System setup/s);
  assert.doesNotMatch(software,/Compare|Re-run Move|Card diagnostics|Export PNG|Preview cleanup|GodMode9 v/);
  assert.equal((software.match(/class="choice /g)??[]).length,3);
  assert.match(softScreen('files'),/Card tools.*Check storage/s);
  assert.match(await screen('PICO','software'),/Homebrew.*Startup menus/s);
  globalThis.__page='system';
  assert.match(softScreen('software'),/Luma3DS v13.1 · GodMode9 v2.1.*Guided setup.*2 of 6 apps detected/s);
  assert.match(await screen('PICO','software'),/On this card.*Pico-Launcher.*Other startup menus.*AKMenu-Next/s);
  assert.match(await screen('N3DS','software'),/Guided setup/);
  globalThis.__page='apps';
  assert.match(softScreen('software'),/Essentials.*Checkpoint.*restore game saves.*FTPD.*Universal-Updater.*Anemone3DS.*FBI.*Homebrew Launcher/s);
  assert.doesNotMatch(softScreen('software'),/Luma3DS|GodMode9|Guided setup/);
  delete globalThis.__page;
  const demo={title:'Demo',slug:'demo',systems:['3DS','DS'],ids:[12345],files:['Demo.3dsx','Demo.nds'],categories:['utility']};
  const empty={homebrew:[],games:[],installed_paths:{'00303900':'p'}};
  assert.ok(community([demo],softwareReport,empty).find(a=>a.slug==='demo').home);
  const flashApps=community([demo],{target:'dspico_sd'},{...empty,homebrew:[{kind:'ds_homebrew',rel_path:'Homebrew/Demo.nds',name:'Demo'}]});
  assert.equal(flashApps.length,1);
  assert.deepEqual(flashApps[0].files,['Demo.nds']);
  assert.ok(flashApps[0].local&&!flashApps[0].home);
  const staged=community([{...demo,files:['Demo.cia']}],softwareReport,empty,{files:['cias/demo-Demo.cia'],installed:[],menu:true});
  assert.equal(staged.find(a=>a.slug==='demo').installers.length,1);
  assert.equal(staged.find(a=>a.slug==='demo').local,false);
  assert.ok(staged.find(a=>a.slug==='homebrew_launcher_dummy').boot);
  const offlineInstalled=community([],{...softwareReport, installed_modern_titles:['Checkpoint']},empty,{files:[],installed:[],menu:false});
  assert.ok(offlineInstalled.find(a=>a.slug==='checkpoint').home);
  assert.equal(targetModel(true,'new3ds','new3ds','old3ds'),'old3ds');
  assert.equal(targetModel(true,'new3ds','old3ds'),'unknown');
  assert.equal(targetModel(false,'unknown','unknown','new3ds'),'unknown');
  assert.equal(targetModel(false,'unknown','old3ds','new3ds'),'old3ds');
  assert.equal(compatible('new','unknown'),false);
  assert.equal(compatible('dsi','ds'),false);
  assert.equal(compatible('dsi','new3ds'),true);
  assert.equal(compatible('new','old3ds'),false);
  assert.equal(compatible('3ds','ds'),false);
  assert.equal(compatible('new','new3ds'),true);
  const left=[{id:'AMCE',playMinutes:35,playCount:2}],right=[{id:'amce',playMinutes:28,playCount:3}];
  const merged=[{id:'AMCE',playMinutes:63,playCount:5}];
  assert.deepEqual(combine(left,right),merged);
  assert.deepEqual(combine(left,right),merged);
  assert.deepEqual(combine([{...left[0],id:'sdmc:/Games/Kart.nds'}],right,[{code:'AMCE',platform:'NDS',path:'Games/Kart.nds'}]),merged);
  assert.equal(combine(left,[{...right[0],id:'AMCP'}]).length,2);
  assert.equal(gameInfo(null,{catalogName:'Animal Crossing: New Leaf'}).facts.find(([k])=>k==='Director')[1],'Isao Moro, Aya Kyogoku');
  assert.equal(gameInfo({info:'<tr><th>Platform</th><td>Nintendo Switch</td></tr><tr><th>Director</th><td>Other</td></tr>'},{platform:'NDS'}).facts.length,0);
  assert.match(playerView,/Sync profiles/);
  assert.match(await screen('N3DS', 'files'), /Settings.*Luma3DS settings.*Files on this card.*Recovery backups.*System memory backup.*GodMode9.firm/s);
  assert.match(playerView,/How profile saves work.*Back up snapshot/s);
  const ini='[boot]\r\nshow_nand = 1 ; keep this comment\r\n';
  assert.equal(editValue(ini,'show_nand','0'),ini.replace('= 1','= 0'));
  assert.equal(currentValue(ini,{key:'show_nand'}),'1');
  assert.throws(()=>editValue(ini+ini,'show_nand','0'));
  assert.throws(()=>editValue(ini,'unknown','1'));
  assert.doesNotMatch(consoleView, /Lumen Switcher/);
  assert.match(await screen('PICO'), /Startup/);
  for (const name of ['UNTITLED', 'ARCHIVE']) {
    const shelf = await screen(name);
    assert.match(shelf, /What would you like to do/);
    assert.match(shelf, /Do nothing/);
    if(name==='ARCHIVE')assert.match(shelf,/USB reader.*existing setup/s);
    if(name==='UNTITLED')assert.match(shelf,/Set up a new card.*DS flashcart or linker/s);
    else assert.doesNotMatch(shelf,/Set up a new card|Set up a Nintendo 3DS/);
    assert.match(shelf, /<details(?![^>]*open)[^>]*>.*Advanced.*Identify card.*<\/details>/s);
    assert.doesNotMatch(shelf, />Summary<|Library|Card tools|Back up card|empty card/i);
    const inspected = await screen(name, 'overview', null, 'inspect');
    assert.match(inspected, /No supported setup found after inspection/);
    assert.doesNotMatch(inspected, /Card tools|Library/);
  }
  assert.doesNotMatch(await screen('ARCHIVE','overview'),/Choose a startup menu/);
  const usb = await screen('RPI-RP2');
  assert.match(usb, /Review firmware/);
  assert.doesNotMatch(usb, /Back up card|Profiles|Lumen Switcher|Browse library/);
  assert.match(await screen('UNTITLED','setup','nintendo_3ds'), /Prepare Fresh Luma3DS/);
  const menu = await screen('UNTITLED','setup','dspico_sd');
  assert.match(menu,/AKMenu-Next/);
  assert.doesNotMatch(menu,/Flash DSpico Hybrid/);
  const guide = await screen('UNTITLED','overview','dspico_sd','setup');
  assert.match(guide, /GUIDED SETUP/);
  assert.match(guide, /UNTITLED · DS flashcart/);
  assert.match(guide, /Back Up Your SD Card/);
  assert.match(await screen('UNTITLED','overview','dspico_sd','setup',1,true), /Reviewed File Plan/);
  const partial = await screen('UNTITLED','overview','dspico_sd','setup',1,true,true);
  assert.match(partial,/Setup incomplete.*1 of 2 operations failed.*loader.nds.*Readback failed.*test-journal/s);
  assert.doesNotMatch(partial,/Lens checked the files it wrote/);
  const backup = await screen('N3DS','overview',null,'backup');
  assert.match(backup, /Save a copy on your Mac/);
  assert.doesNotMatch(backup, /already backed up/);
  assert.match(await screen('N3DS','overview',null,'backup',0,true), /Backup Complete/);
  const air = await screen('PICO', 'push3ds');
  assert.match(air, /Air Sync/);
  assert.match(air, /Add games.*whole folder/s);
  assert.match(air, /Send a single file/);
  assert.match(consoleView, /Add games/);
  assert.match(air, /Copy saves from a 3DS.*Secure Air Sync/s);
  assert.match(air, /Backdrop effect/);
  assert.match(air, /Open Secure Air Sync/);
  assert.doesNotMatch(air, /SD card|Library artwork|3DS Address|pairing code|UDP|HMAC|Push v2/i);
  assert.match(consoleView, /Manage covers/);
  assert.doesNotMatch(consoleView, /Sync library covers|Create a custom cover/);
  assert.match(render(LibraryArtwork, {props:{cardPath:path('N3DS')}}).body, /Sync library covers.*Create a custom cover/s);
  assert.equal(libretroName('Test: 1 & 2?'), 'Test_ 1 _ 2_');
  const titles = libraryItems({ ...await browseCard(path('N3DS')),
    installed_paths: { '00112200': 'title/00112200', '00113300': 'title/00113300' },
    media: { 'title/00112200': { code: 'CTR-P-TEST', name: '', cover: 'data:image/png;base64,abc' } }
  });
  assert.equal(titles[0].caption, 'CTR-P-TEST');
  assert.equal(titles[0].name, 'Unknown title');
  for (const [code,name] of [['KTR-P-CAFE','Xenoblade Chronicles 3D'],['CTR-P-ABBE','Bust-A-Move Universe'],['CTR-P-ABEP','New Super Mario Bros. 2'],['CTR-P-AC7E','Code of Princess']]) {
    const [game] = libraryItems({games:[], homebrew:[], installed_paths:{'00112200':'tile'}, media:{tile:{name:code,code}}});
    assert.equal(game.name,name);
    assert.equal(game.caption,code);
    assert.equal(game.group,'games');
  }
  const named = libraryItems({ games: [], homebrew: [], installed_paths: { '00112200': 'title/00112200' },
    media: { 'title/00112200': { code: 'CTR-P-TEST' } } }, { '0004000000112200': 'A local name' });
  assert.equal(named[0].name, 'A local name');
  assert.match(named[0].search, /ctr-p-test/);
  assert.equal(titles.filter(t => inGroup(t, 'all')).length,titles.length);
  assert.ok(titles.some(t => inGroup(t,'games')));
  assert.ok(titles.some(t => inGroup(t,'homebrew')));
  assert.ok(titles.every(t => !inGroup(t,'games') || !inGroup(t,'homebrew')));
  assert.equal(titles.find(t => t.name === 'Mario Kart DS').save, 'Games/MarioKartDS.sav');
  assert.equal(titles.some(t => t.name === 'GodMode9.firm'), false);
  assert.equal(receiverAddress(' 192.168.1.13 '), '192.168.1.13:5002');
  assert.equal(receiverAddress('169.254.1.1:5123'), '169.254.1.1:5123');
  for(const bad of ['console.local:5123','127.0.0.1:5000','1.2.3.4:5000','192.168.9.9:80','172.32.0.1:5000']) assert.equal(receiverAddress(bad),null);
  for (const bad of ['', ':5000', '192.168.500.1', 'host:0', 'host:90000', 'http://example.test', 'host/path']) {
    assert.equal(receiverAddress(bad), null);
  }
  assert.equal(secureAddress('192.168.1.13'), '192.168.1.13:5002');
  assert.equal(secureAddress('localhost'), null);
  const testSecret = '00000 00000 00000 00000 000000';
  assert.ok(validSecureKey(testSecret));
  assert.ok(validSecureKey(testSecret.toLowerCase().replaceAll(' ', '-')));
  assert.ok(!validSecureKey('012 345'));
  assert.ok(!validSecureKey(testSecret.slice(0,-1)+'1'));
  assert.ok(mayContainPrivateDetails(testSecret));
  assert.ok(mayContainPrivateDetails('a'.repeat(64)));
  assert.ok(!validSecureKey('123x456'));
  assert.ok(!validSecureKey(testSecret.replace('0','U')));
  assert.equal(secureAddress('192.168.1.50:5100'),'192.168.1.50:5100');
  assert.match(transferIssue('UnknownCommit', false).title, /before sending again/);
  {
  const files=['one.cia','two.nds','three.cia','four.nds','other.3ds'].map((name,index)=>({
    name,source:'/source/'+name,destination:'',bytes:4096,cia:name.endsWith('cia'),issue:index===4?'Cartridge image':null,
  }));
  files[1].compatibility={launch:'Check on 3DS',detail:'Air Sync cannot verify DS support on the receiving console.',
    save:'Check the player and save slot on the receiving 3DS.',player:null,save_path:null,attention:true};
  const airPlan={id:1,items:files,ignored:1,receiver:'192.168.1.12:5002',selected_card:null,available:null};
  const directPlan={...airPlan,receiver:null,selected_card:'/Volumes/N3DS',available:1e9};
  const q=makeQueue(directPlan);
  assert.deepEqual(q.map(r=>r.index),[1,3,0,2,4]);
  assert.equal(summary(q,128*1024*1024+16000).tooLarge,true);
  assert.equal(summary(q,null).count,4);
  assert.equal(summary(q,null).blocked,1);
  assert.equal(moveRow(q,0,1)[0].index,3);
  const destinations=[{path:'/console'},{path:'/flashcart'}];
  assert.equal(initialDestination(destinations,null),'');
  assert.equal(initialDestination(destinations,'/blank'),'');
  assert.equal(initialDestination(destinations,'/flashcart'),'/flashcart');
  assert.equal(initialDestination(destinations,'air'),'air');
  assert.equal(initialDestination(destinations.slice(0,1),'/missing'),'');
  assert.equal(initialDestination(destinations.slice(0,1),null),'/console');
  assert.equal(eligibleCards([{detected_target:'unknown'},{detected_target:'dspico_uf2'},
    {detected_target:'nintendo_3ds',media_kind:'nvme'},{detected_target:'dspico_sd'}]).length,1);
  let actions;
  function showBatch(plan,code=testSecret,address=plan.receiver??''){
    globalThis.__batch={plan,code,address,capture: value=>actions=value};
    try{return render(GameTransfers,{props:{volumes:[],visible:true}}).body;}
    finally{delete globalThis.__batch}
  }
  const batchReview=showBatch(airPlan,'');
  assert.match(batchReview,/4 selected.*1 skipped.*Pairing key.*Send games/s);
  assert.match(batchReview,/Launch.*Check on 3DS.*Save.*Check first/s);
  assert.doesNotMatch(batchReview,/Find 3DS|Pairing code|:5000/);
  const readyBatch=showBatch(airPlan);
  assert.match(readyBatch,/Change pairing key/);
  assert.ok(!readyBatch.includes(testSecret));
  assert.doesNotMatch(showBatch(directPlan),/Pairing key/);
  assert.match(showBatch(directPlan),/4 selected.*1 skipped.*Copy to card/s);
  const sent=[];
  let fail=true;
  const keys=[];
  globalThis.__batchSend=async(id,index,code)=>{
    assert.equal(id,1);sent.push(index);keys.push(code);
    if(fail&&index===3){fail=false;throw Error('Disconnected')}
    return code?{filename:files[index].name}:null;
  };
  await Promise.all([actions.run(),actions.run()]);
  assert.deepEqual(sent,[1,3]);
  assert.equal(actions.read().stats.verified,1);
  await actions.run();
  assert.deepEqual(sent,[1,3,3,0,2]);
  assert.ok(actions.read().finished);
  assert.ok(keys.every(key=>key===''));
  sent.length=keys.length=0;
  showBatch(airPlan,'123 456');
  await actions.run();
  showBatch(airPlan,testSecret,'192.168.1.22');
  await actions.run();
  assert.equal(sent.length,0);
  showBatch(airPlan,testSecret,'192.168.1.12');
  await actions.run();
  assert.equal(actions.read().pause,false);
  assert.deepEqual(sent,[1,3,0,2]);
  assert.equal(actions.read().history.length,4);
  assert.deepEqual(keys,Array(4).fill(testSecret));
  assert.equal(actions.read().code,'');
  globalThis.__batchSend=async()=>{throw Error('Timed out pushing')};
  showBatch(airPlan);
  await actions.run();
  assert.match(showBatch(airPlan),/I checked the destination/);
  assert.match(transfer({}),/I checked the destination/);
  assert.doesNotMatch(showBatch(directPlan),/I checked the destination/);
  assert.ok(acknowledgeReceipt());
  delete globalThis.__batchSend;
  }
  function transfer(test, props = {}) {
    globalThis.__air = test;
    try { return render(AirSync, {props}).body.replace(/<!--.*?-->/gs,''); }
    finally { delete globalThis.__air; }
  }
  assert.match(transfer({}),/Shortcuts/);
  for (const pack of [false, true]) {
    let flow;
    transfer({capture: actions => flow = actions});
    await flow.choose(pack);
    assert.equal(flow.read().step, 'console');
    assert.equal(flow.read().guided, true);
    assert.equal(flow.read().file.kind, pack ? 'effect_json' : 'cia');
    flow.review();
    assert.equal(flow.read().step, 'console');
    const consoleStep=transfer(flow.read());
    assert.match(consoleStep,/Secure Air Sync.*Console address.*Pairing key/s);
    assert.doesNotMatch(consoleStep,/Find my 3DS|Six-digit pairing code|:5000/);
    flow.enterAddress('192.168.1.50');
    flow.enterCode('123 456');
    flow.review();
    assert.equal(flow.read().step,'console');
    flow.enterCode(testSecret);
    flow.enterAddress('127.0.0.1');
    flow.review();
    assert.equal(flow.read().step,'console');
    flow.enterAddress('192.168.1.50');
    flow.review();
    const review = transfer(flow.read());
    assert.match(review, /Review transfer/);
    assert.match(review, /192.168.1.50:5002/);
    assert.ok(!review.includes(testSecret));
    const sending = {...flow.read(), step:'sending'};
    assert.match(transfer(sending), /Preparing transfer/);
    assert.match(transfer(sending, {progress:{kind:'push', bytes_done:1, bytes_total:2}}), /50%/);
    assert.match(transfer(sending, {progress:{kind:'push', bytes_done:2, bytes_total:2}}), /Waiting for confirmation/);
    assert.match(transfer({...sending, step:'failed', failure:'UnknownCommit'}), /Check your 3DS before sending again/);
    await Promise.all([flow.send(), flow.send()]);
    assert.equal(flow.read().step, 'complete');
    assert.equal(flow.read().code, '');
    assert.equal(flow.read().history.length, 1);
    assert.match(transfer(flow.read()), /Transfer verified/);
    flow.leave();
    assert.equal(flow.read().guided, false);
    assert.equal(flow.read().file, null);
    assert.match(transfer({}, {history:flow.read().history}), /Sent this session/);
  }
  for (const pack of [false,true]) {
    let single,attempts=0;
    let submitted;
    globalThis.__singleSend=async(host,key)=>{submitted=[host,key];attempts++;throw Error(pack?'PartialPack':'UnknownCommit')};
    transfer({capture:a=>single=a});
    await single.choose(pack);
    single.enterAddress('192.168.1.12:5100');
    single.enterCode(testSecret); single.review();
    await single.send();
    assert.deepEqual(submitted,['192.168.1.12:5100',testSecret]);
    assert.equal(single.read().step,'failed');
    assert.equal(single.read().code,'');
    assert.match(transfer(single.read()),/I checked the destination/);
    single.leave();
    // Remount the view to simulate leaving the guide and reopening Air Sync.
    assert.match(transfer({capture:a=>single=a}),/I checked the destination/);
    await single.choose(pack);
    assert.equal(single.read().step,'choose');
    assert.equal(attempts,1);
    assert.equal(single.acknowledgeReceipt(),true);
    assert.doesNotMatch(transfer({}),/I checked the destination/);
    delete globalThis.__singleSend;
  }
  // A crash during a send must leave a durable marker with no file or receiver identifiers.
  const markers = new Map();
  globalThis.window={};
  globalThis.localStorage={getItem:k=>markers.get(k)??null,setItem:(k,v)=>markers.set(k,v),removeItem:k=>markers.delete(k)};
  try {
    await assert.rejects(awaitReceipt('file',async()=>{
      assert.deepEqual([...markers.values()],['file']);
      assert.equal(acknowledgeReceipt(),false);
      throw Error('UnknownCommit');
    }), /UnknownCommit/);
    assert.deepEqual([...markers.values()],['file']);
    await assert.rejects(awaitReceipt('game',async()=>42),/last transfer/);
    assert.equal(acknowledgeReceipt(),true);
    assert.equal(markers.size,0);
    await assert.rejects(awaitReceipt('pack',async()=>{throw Error('declined by user')}), /declined/);
    assert.equal(markers.size,0);
    globalThis.localStorage.setItem=()=>{throw Error('quota')};
    let sent=false;
    await assert.rejects(awaitReceipt('file',async()=>{sent=true;return true}),/recovery marker/);
    assert.equal(sent,false);
  } finally {delete globalThis.window;delete globalThis.localStorage}
  console.log('Overview, library, 120 portraits, save ownership, card shelf, setup, firmware, backup and Air Sync interaction checks passed');
} finally { await rm(file, {force:true}); }
