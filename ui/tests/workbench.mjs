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
  selectedPath = card.report.card_path;
  report = card.report;
  targetOverride = override;
  activeTab = view;
  choosingSetup = view === 'setup';
  if (task) handleSelectPlan(task);
  if (step) handleSelectStep(step);
  if (done) backupReport = done;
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
        "export {backupTask} from '/src/lib/workbench.ts'",
        "export {proposePlansForCard} from '/src/lib/plans.ts'",
      ].join(';');
    },
  }],
  build: { ssr: true, write: false, rollupOptions: {input: entry, output: {inlineDynamicImports:true}} },
});
const file = resolve('node_modules/.workbench-' + process.pid + '.mjs');
await writeFile(file, output.output[0].code);
try {
  const { App, inspectCard, listVolumes, backupTask, runBackupCard, proposePlansForCard } = await import(pathToFileURL(file));
  const volumes = await listVolumes();
  async function screen(name, view = 'summary', override = null, action = null, step = 0, completed = false) {
    const path = volumes.find(v => v.name === name).path;
    const report = await inspectCard(path, override);
    const task = action === 'backup' ? backupTask : action === 'setup' ? proposePlansForCard(report).find(p => p.steps.length) : null;
    const done = completed ? await runBackupCard(path, '/mock', 'full') : null;
    return render(App, { props: {card: {report, volumes}, view, override, task, step, done} }).body
      .replace(/<!--.*?-->/gs,'').replace(/<aside.*?<\/aside>/gs,'').replace(/<dialog.*?<\/dialog>/gs,'');
  }
  const consoleView = await screen('N3DS');
  assert.match(consoleView, /Software detected/);
  assert.match(consoleView, /Manage profiles/);
  assert.doesNotMatch(consoleView, /Lumen Switcher/);
  assert.match(await screen('PICO'), /Lumen Switcher/);
  const empty = await screen('UNTITLED');
  assert.match(empty, /What would you like to set up/);
  assert.match(empty, /Prepare console SD/);
  assert.match(empty, /Choose a flashcart/);
  assert.doesNotMatch(empty, /Back up card/);
  const unknown = await screen('ARCHIVE');
  assert.match(unknown, /Identify hardware/);
  assert.doesNotMatch(unknown, /empty card/i);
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
  assert.match(await screen('ARCHIVE','overview'), /Choose Your Flashcart/);
  console.log('Workbench, card shelf, setup, firmware, backup and Wi-Fi render checks passed');
} finally { await rm(file, {force:true}); }
