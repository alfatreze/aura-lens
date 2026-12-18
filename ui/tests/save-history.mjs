// Run from ui with node tests/save-history.mjs. No files on a card are opened.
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
    if(filename.endsWith('/SaveHistory.svelte')) return {code:content
      .replace("invoke<Review>('ds_save_history',", "fixture.invoke('ds_save_history',")+ `
      const fixture=(globalThis as any).__save;
      open=true;
      rom=games[0].path;
      review=fixture.review;
      preview=fixture.preview;
      fixture.capture({load,read:()=>({review,preview,error})});
    `};
  }}})],
  build:{ssr:true,write:false,rollupOptions:{input:'src/lib/views/SaveHistory.svelte',output:{inlineDynamicImports:true}}}
});
const file=resolve('node_modules/.save-history-'+process.pid+'.mjs');
await writeFile(file,output.output[0].code);
try {
  const {default:History}=await import(pathToFileURL(file));
  const game={path:'Games/Star.nds',name:'Star'};
  const version={time:1700000000000,id:'older',origin:'sync',digest:'aa'.repeat(32),size:1024};
  const review={path:'Games/Star.sav',digest:'bb'.repeat(32),size:1024,token:'list-token',code:'AAAA',versions:[version]};
  let changed=0, state;
  const props={games:[game],cardPath:'/fixture',uid:'owner001',player:'Jun',disabled:false,onChanged:()=>changed++};
  const calls=[];
  globalThis.__save={
    capture:api=>state=api,review,preview:null,
    invoke:async (command,{cardPath,request})=>{
      calls.push({command,cardPath,request});
      return {...review,token:'preview-token'};
    },
  };
  const display=()=>render(History,{props}).body;
  assert.match(display(),/Before sync/);
  assert.match(display(),/Save version/);
  assert.doesNotMatch(display(),/Restore this version/);
  await state.load('preview',version);
  assert.equal(changed,0);
  assert.equal(calls.length,1);
  assert.deepEqual(calls[0],{command:'ds_save_history',cardPath:'/fixture',request:{
    action:'preview',rom:game.path,uid:props.uid,version:version.id,token:review.token
  }});
  globalThis.__save.preview=state.read().preview;
  globalThis.__save.review=state.read().review;
  const confirmation=display();
  assert.match(confirmation,/Star · Jun/);
  assert.match(confirmation,/Restore this version/);
  assert.match(confirmation,/save the current version/);
  assert.equal(calls.length,1);
  await state.load('restore',version);
  assert.equal(calls[1].request.token,'preview-token');
  assert.equal(changed,1);
  assert.equal(state.read().preview,null);
  globalThis.__save.preview=null;
  globalThis.__save.review={...review,digest:version.digest};
  assert.match(display(),/Matches card/);
  assert.doesNotMatch(display(),/Review restore/);
  globalThis.__save.invoke=async()=>{throw new Error('Card changed')};
  await state.load('preview',version);
  assert.match(state.read().error,/Card changed/);
  assert.equal(state.read().review,null);
  console.log('DS history selection, confirmation and stale review checks passed');
} finally {
  delete globalThis.__save;
  await rm(file,{force:true});
}
