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
const entry = 'virtual:workbench-tests';
const output = await build({
  logLevel: 'error',
  configFile: false,
  plugins: [svelte({ preprocess: { script({content,filename}) {
    if (filename.endsWith('/App.svelte')) return {code:content + fixture};
  } } }), {
    name: 'workbench-fixtures', enforce: 'pre',
    resolveId(id) { if (id === entry) return '\0' + entry; },
    load(id) {
      if (id === '\0' + entry) return [
        "export {default as App} from '/src/App.svelte'",
        "export {inspectCard, listVolumes, runBackupCard} from '/src/lib/api.ts'",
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
  const { App, inspectCard, listVolumes, preferredVolume, device, backupTask, runBackupCard, proposePlansForCard } = await import(pathToFileURL(file));
  const volumes = await listVolumes();
  async function screen(name, view = 'summary', override = null, action = null, step = 0, completed = false) {
    const path = volumes.find(v => v.name === name).path;
    const deferred = volumes.find(v => v.path === path).detected_target === 'unknown' && !override && action !== 'inspect';
    const report = deferred ? null : await inspectCard(path, override);
    const task = action === 'backup' ? backupTask : action === 'setup' ? proposePlansForCard(report).find(p => p.steps.length) : null;
    const done = completed ? await runBackupCard(path, '/mock', 'full') : null;
    return render(App, { props: {card: {path, report, volumes}, view, override, task, step, done} }).body
      .replace(/<!--.*?-->/gs,'').replace(/<aside.*?<\/aside>/gs,'').replace(/<dialog.*?<\/dialog>/gs,'');
  }
  const external = volumes.find(v => v.name === 'EXTERNAL');
  assert.equal(preferredVolume([external]), undefined);
  assert.equal(preferredVolume([external, ...volumes]).name, 'N3DS');
  assert.equal(device('unknown', external.media_kind).role, 'External drive');
  assert.equal(device('unknown').role, 'Volume');
  assert.equal(device('unrecognized_type', 'sd').role, 'SD card');
  let actions;
  const {body} = render(App, {props:{card:{path:null, report:null, volumes, capture: a => actions = a}, view:'summary', override:null}});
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
  assert.match(consoleView, /Software detected/);
  assert.match(consoleView, /Manage profiles/);
  assert.doesNotMatch(consoleView, /Lumen Switcher/);
  assert.match(await screen('PICO'), /Lumen Switcher/);
  for (const name of ['UNTITLED', 'ARCHIVE']) {
    const shelf = await screen(name);
    assert.match(shelf, /What would you like to do/);
    assert.match(shelf, /Do nothing/);
    assert.match(shelf, /Set up a new card/);
    assert.match(shelf, /DS flashcart or linker/);
    assert.match(shelf, /<details(?![^>]*open)[^>]*>.*Advanced.*Identify card.*<\/details>/s);
    assert.doesNotMatch(shelf, />Summary<|Library|Card tools|Back up card|empty card/i);
    const inspected = await screen(name, 'summary', null, 'inspect');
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
  const backup = await screen('N3DS','summary',null,'backup');
  assert.match(backup, /Save a copy on your Mac/);
  assert.doesNotMatch(backup, /already backed up/);
  assert.match(await screen('N3DS','summary',null,'backup',0,true), /Backup Complete/);
  assert.match(await screen('PICO','push3ds'), /Send via Wi-Fi/);

  console.log('Workbench, card shelf, setup, firmware, backup and Wi-Fi render checks passed');
} finally { await rm(file, {force:true}); }
