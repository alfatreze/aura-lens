// Run from ui with node tests/installations.mjs. No files on a card are opened.
import assert from 'node:assert/strict';
import {writeFile, rm} from 'node:fs/promises';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {svelte} from '@sveltejs/vite-plugin-svelte';
import {render} from 'svelte/server';
import {build} from 'vite';

const output=await build({
  configFile:false, logLevel:'error',
  plugins:[svelte({preprocess:{script({content,filename}) {
    if(filename.endsWith('/InstallationHistory.svelte')) return {code:content+`
      const fixture=(globalThis as any).__activity;
      open=true;
      rows=fixture.rows;
      filter=fixture.filter;
      confirming=fixture.confirming;
    `};
  }}})],
  build:{ssr:true,write:false,rollupOptions:{input:'src/lib/ui/InstallationHistory.svelte',output:{inlineDynamicImports:true}}}
});
const file=resolve('node_modules/.installations-'+process.pid+'.mjs');
await writeFile(file,output.output[0].code);
try {
  const {default:History}=await import(pathToFileURL(file));

  const row={scope:'1234567890'.repeat(6)+'1234',name:'Aura',route:'air',phase:'delivered',kind:'aura',at:10,changed:10,sha256:'ab'.repeat(32),build:5};
  const show=(rows=[],filter='',confirming=false)=>{
    globalThis.__activity={rows,filter,confirming};
    return render(History).body;
  };
  assert.match(show(),/No installations recorded/);
  const shipped=show([row]);
  assert.match(shipped,/Build 5.*Delivered.*Air Sync.*Device 12345678.*approve the update/s);
  assert.doesNotMatch(shipped,/Restart required|Running build confirmed/);
  for (const [phase,pattern] of Object.entries({
    restart:/Restart required.*Restart the 3DS/s,recovery:/Check installation.*recovery message/s,
    unconfirmed:/Delivery uncertain.*before resending/s,detected:/Matching receipt.*at least once/s,
    running:/Running build confirmed/
  }))assert.match(show([{...row,phase}]),pattern);
  assert.doesNotMatch(show([{...row,phase:'running'}, {...row,build:4,phase:'restart'},row]),/approve the update|Restart the 3DS/);
  const second={...row,kind:'cia',name:'Other',scope:'bb'.repeat(32)};
  assert.match(show([second]),/finish installation on your 3DS/);
  assert.doesNotMatch(show([row,second],row.scope),/Other/);
  assert.match(show([second], '',true),/Clear all records/);
  console.log('Installation history, delivery states, filters and confirmation passed');
}finally{
  delete globalThis.__activity;
  await rm(file,{force:true});
}
