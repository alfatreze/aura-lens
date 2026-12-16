// Exercise the Svelte views without mounting disks or launching the native app.
import assert from 'node:assert/strict';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { build } from 'vite';
import { render } from 'svelte/server';
import { writeFile, rm } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';

const fixture = `
  const { card, override, view, task, step, done }: any = $props();
  volumes = card.volumes;
  selectedPath = card.path;
  report = card.report;
  inventory = card.inventory ?? null;
  targetOverride = override;
  activeTab = view;
  choosingSetup = view === 'setup';
  if (task) handleSelectPlan(task);
  if (step) handleSelectStep(step);
  if (done) backupReport = done;
  card.capture?.({
    selectCard, beginSetup, exitGuide, dismissVolume, handleOpenBrowse,
    state: () => ({report, inventory, selectedPath, choosingSetup, showShelf, dismissed, inspectError, canUseSwitcher})
  });
`;
const airFixture = `
  const test = (globalThis as any).__air;
  if (test) {
    step = test.step ?? 'choose';
    file = test.file ?? null;
    address = test.address ?? '';
    found = test.found ?? null;
    code = test.code ?? '';
    failure = test.failure ?? '';
    sent = test.sent ?? [];
    test.capture?.({ choose, discover, chooseReceiver, review, send, leave, useManual,
      enterCode: (value: string) => code = value,
      read: () => ({step, guided, file, found, address, code, digits, history, sent, failure}) });
  }
`;
const entry = 'virtual:workbench-tests';
const output = await build({
  logLevel: 'error',
  configFile: false,
  plugins: [svelte({ preprocess: { script({content,filename}) {
    if (filename.endsWith('/AirSyncView.svelte')) return {code:content + airFixture};
    if (filename.endsWith('/App.svelte')) return {code:content + fixture};
  } } }), {
    name: 'workbench-fixtures', enforce: 'pre',
    resolveId(id) { if (id === entry) return '\0' + entry; },
    load(id) {
      if (id === '\0' + entry) return [
        "export {default as LibraryArtwork} from '/src/lib/views/LibraryArtwork.svelte'",
        "export {inGroup, libraryItems} from '/src/lib/library.ts'",
        "export {default as AirSync} from '/src/lib/views/AirSyncView.svelte'",
        "export {receiverAddress, codeDigits, transferIssue} from '/src/lib/transfer.ts'",
        "export {default as App} from '/src/App.svelte'",
        "export {inspectCard, listVolumes, runBackupCard, browseCard} from '/src/lib/api.ts'",
        "export {backupTask, preferredVolume, device} from '/src/lib/workbench.ts'",
        "export {proposePlansForCard} from '/src/lib/plans.ts'",
      ].join(';');
    },
  }],
  build: { ssr: true, write: false, rollupOptions: {input: entry, output: {inlineDynamicImports:true}} },
});
const file = resolve('node_modules/.workbench-' + process.pid + '.mjs');
await writeFile(file, output.output[0].code);
try {
  const { App, LibraryArtwork, inGroup, libraryItems, AirSync, receiverAddress, codeDigits, transferIssue, inspectCard, browseCard, listVolumes, preferredVolume, device, backupTask, runBackupCard, proposePlansForCard } = await import(pathToFileURL(file));
  const volumes = await listVolumes();
  async function screen(name, view = 'browse', override = null, action = null, step = 0, completed = false) {
    const path = volumes.find(v => v.name === name).path;
    const deferred = volumes.find(v => v.path === path).detected_target === 'unknown' && !override && action !== 'inspect';
    const report = deferred ? null : await inspectCard(path, override);
    const task = action === 'backup' ? backupTask : action === 'setup' ? proposePlansForCard(report).find(p => p.steps.length) : null;
    const done = completed ? await runBackupCard(path, '/mock', 'full') : null;
    if (report?.is_uf2_bootloader) view = 'overview';
    const inventory = report && ['browse', 'files', 'saves'].includes(view) && report.detected_target !== 'unknown' ? await browseCard(path) : null;
    return render(App, { props: {card: {path, report, volumes, inventory}, view, override, task, step, done} }).body
      .replace(/<!--.*?-->/gs,'').replace(/<aside.*?<\/aside>/gs,'').replace(/<dialog.*?<\/dialog>/gs,'');
  }
  const external = volumes.find(v => v.name === 'EXTERNAL');
  assert.equal(preferredVolume([external]), undefined);
  assert.equal(preferredVolume([external, ...volumes]).name, 'N3DS');
  assert.equal(device('unknown', external.media_kind).role, 'External drive');
  assert.equal(device('unknown').role, 'Volume');
  assert.equal(device('unrecognized_type', 'sd').role, 'SD card');
  let actions;
  const {body} = render(App, {props:{card:{path:null, report:null, volumes, capture: a => actions = a}, view:'overview', override:null}});
  const sidebar = body.match(/<aside.*?<\/aside>/s)[0];
  assert.match(sidebar, /Other drives.*External drive.*EXTERNAL/s);
  assert.doesNotMatch(sidebar.match(/<nav.*?<\/nav>/s)[0], /EXTERNAL/);
  const path = name => volumes.find(v => v.name === name).path;
  await actions.selectCard(external.path);
  assert.equal(actions.state().selectedPath, null);
  await actions.selectCard(path('PICO'));
  assert.equal(actions.state().canUseSwitcher, true);
  await actions.selectCard(path('N3DS'));
  assert.equal(actions.state().report.target, 'nintendo_3ds');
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
  assert.equal(actions.state().choosingSetup, true);
  actions.exitGuide();
  assert.equal(actions.state().showShelf, true);
  assert.equal(actions.state().report, null);
  const consoleView = await screen('N3DS');
  assert.match(consoleView, /Nintendo 3DS/);
  assert.match(consoleView, /Console SD/);
  assert.doesNotMatch(consoleView, /flashcart|Startup menu/i);
  assert.match(consoleView, /Library.*Saves.*Profiles.*Software.*Files &amp; settings/s);
  assert.match(consoleView, /Mario Kart DS/);
  assert.equal((consoleView.match(/type="search"/g) ?? []).length, 1);
  assert.equal((consoleView.match(/<select/g) ?? []).length, 1);
  assert.doesNotMatch(consoleView, />Summary<|Game saves|GodMode9.firm|Configuration files/);
  assert.match(await screen('N3DS', 'saves'), /Game saves.*MarioKartDS.sav/s);
  assert.match(await screen('N3DS', 'files'), /Configuration files.*Luma3DS Configuration.*GodMode9.firm/s);
  assert.doesNotMatch(consoleView, /Lumen Switcher/);
  assert.match(await screen('PICO'), /Startup/);
  for (const name of ['UNTITLED', 'ARCHIVE']) {
    const shelf = await screen(name);
    assert.match(shelf, /What would you like to do/);
    assert.match(shelf, /Do nothing/);
    assert.match(shelf, /Set up a new card/);
    assert.match(shelf, /DS flashcart or linker/);
    assert.match(shelf, /<details(?![^>]*open)[^>]*>.*Advanced.*Identify card.*<\/details>/s);
    assert.doesNotMatch(shelf, />Summary<|Library|Card tools|Back up card|empty card/i);
    const inspected = await screen(name, 'overview', null, 'inspect');
    assert.match(inspected, /No supported setup found after inspection/);
    assert.doesNotMatch(inspected, /Card tools|Library/);
  }
  assert.match(await screen('ARCHIVE', 'setup', 'dspico_sd'), /Choose a startup menu/);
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
  const backup = await screen('N3DS','overview',null,'backup');
  assert.match(backup, /Save a copy on your Mac/);
  assert.doesNotMatch(backup, /already backed up/);
  assert.match(await screen('N3DS','overview',null,'backup',0,true), /Backup Complete/);
  const air = await screen('PICO', 'push3ds');
  assert.match(air, /Air Sync/);
  assert.match(air, /Single file/);
  assert.match(air, /Backdrop effect/);
  assert.match(air, /Open Receive Sheet/);
  assert.doesNotMatch(air, /SD card|Library artwork|3DS Address|pairing code|UDP|HMAC|Push v2/i);
  assert.match(consoleView, /Manage covers/);
  assert.doesNotMatch(consoleView, /Sync library covers|Create a custom cover/);
  assert.match(render(LibraryArtwork, {props:{cardPath:path('N3DS')}}).body, /Sync library covers.*Create a custom cover/s);
  const titles = libraryItems({ ...await browseCard(path('N3DS')),
    installed_paths: { '00112200': 'title/00112200', '00113300': 'title/00113300' },
    media: { 'title/00112200': { code: 'CTR-P-TEST', name: '', cover: 'data:image/png;base64,abc' } }
  });
  assert.equal(titles[0].caption, 'Product code');
  assert.equal(titles[0].name, 'CTR-P-TEST');
  const named = libraryItems({ games: [], homebrew: [], installed_paths: { '00112200': 'title/00112200' },
    media: { 'title/00112200': { code: 'CTR-P-TEST' } } }, { '0004000000112200': 'A local name' });
  assert.equal(named[0].name, 'A local name');
  assert.match(named[0].search, /ctr-p-test/);
  assert.equal(titles.filter(t => inGroup(t, 'installed')).length, 2);
  assert.equal(titles.filter(t => inGroup(t, 'missing')).length, titles.length - 1);
  assert.equal(titles.find(t => t.name === 'Mario Kart DS').save, 'Games/MarioKartDS.sav');
  assert.equal(titles.some(t => t.name === 'GodMode9.firm'), false);
  assert.equal(receiverAddress(' 192.168.1.13 '), '192.168.1.13:5000');
  assert.equal(receiverAddress('console.local:5123'), 'console.local:5123');
  for (const bad of ['', ':5000', '192.168.500.1', 'host:0', 'host:90000', 'http://example.test', 'host/path']) {
    assert.equal(receiverAddress(bad), null);
  }
  assert.equal(codeDigits('012 345'), '012345');
  assert.equal(codeDigits('1234567'), '');
  assert.equal(codeDigits('123x456'), '');
  assert.match(transferIssue('UnknownCommit', false).title, /before sending again/);
  function transfer(test, props = {}) {
    globalThis.__air = test;
    try { return render(AirSync, {props}).body.replace(/<!--.*?-->/gs,''); }
    finally { delete globalThis.__air; }
  }
  for (const pack of [false, true]) {
    let flow;
    transfer({capture: actions => flow = actions});
    await flow.choose(pack);
    assert.equal(flow.read().step, 'console');
    assert.equal(flow.read().guided, true);
    assert.equal(flow.read().file.kind, pack ? 'effect_json' : 'cia');
    flow.review();
    assert.equal(flow.read().step, 'console');
    assert.match(transfer({...flow.read(), found:[]}), /No 3DS found/);
    await flow.discover();
    assert.equal(flow.read().address, '192.168.1.42:5000');
    assert.match(transfer(flow.read()), /Six-digit pairing code/);
    flow.enterCode('123 456');
    flow.chooseReceiver('192.168.1.50:5000');
    assert.equal(flow.read().digits, '');
    flow.enterCode('012 345');
    flow.review();
    const review = transfer(flow.read());
    assert.match(review, /Review transfer/);
    assert.match(review, /192.168.1.50:5000/);
    assert.doesNotMatch(review, /012 345|012345/);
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
  console.log('Workbench, card shelf, setup, firmware, backup and Air Sync interaction checks passed');
} finally { await rm(file, {force:true}); }
