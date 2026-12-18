// Run from ui with node tests/catalog.mjs. No card or network is needed.
import assert from 'node:assert/strict';
import { createServer } from 'vite';

const server = await createServer({
  configFile:false, server:{middlewareMode:true,hmr:false,watch:null}, optimizeDeps:{noDiscovery:true}
});
try {
  const {community,preferredBuild,matchesPlatform,compatible}=await server.ssrLoadModule('/src/lib/community.ts');
  const {libraryItems,inGroup}=await server.ssrLoadModule('/src/lib/library.ts');
  const report={target:'nintendo_3ds',installed_modern_titles:[]};
  const cart={target:'dspico_sd',installed_modern_titles:[]};
  const demo={slug:'demo',title:'Demo',systems:['DS','3DS'],ids:[12345],categories:[],
    files:['Demo.3dsx','Demo.nds','Demo-n3ds.3dsx','Demo-o3ds.3dsx'],
    requirements:{'Demo-n3ds.3dsx':'new','Demo-o3ds.3dsx':'old'}};
  const presence={installed:[],files:['3ds/Demo/Demo.3dsx'],menu:false};
  const app=community([demo],report,null,presence).find(a=>a.slug==='demo');
  assert.equal(preferredBuild(app,'new3ds','ds'),'Demo.nds');
  assert.equal(preferredBuild(app,'unknown','compatible'),'Demo.3dsx');
  assert.equal(preferredBuild(app,'new3ds','new3ds'),'Demo-n3ds.3dsx');
  assert.equal(preferredBuild(app,'old3ds','old3ds'),'Demo-o3ds.3dsx');
  assert.equal(preferredBuild(app,'old3ds','new3ds'),'Demo-n3ds.3dsx');
  assert.equal(compatible('new','old3ds'),false);
  assert.deepEqual(community([demo],cart,null)[0].rules,['ds']);
  const manual=community([{...demo,dsi_only:true,files:[],systems:['DS']}],cart,null)[0];
  assert.deepEqual(manual.rules,['dsi']);
  assert.equal(matchesPlatform('dsi','compatible','ds'),false);
  const onlyDS=community([{...demo,files:['Demo.nds']}],report,null).find(a=>a.slug==='demo');
  assert.deepEqual(onlyDS.rules,['ds']);
  const [game]=libraryItems({games:[{name:'Named game',platform:'NDS',format:'.nds',rel_path:'g.nds'}],
    media:{'g.nds':{name:'',code:'ABCD'}},homebrew:[]});
  assert.equal(game.name,'Named game');
  assert.equal(game.code,'ABCD');
  assert.ok(inGroup(game,'games'));
  assert.ok(game.search.includes('abcd'));
  console.log('Catalog platform, release selection and DS title fallback checks passed.');
} finally {
  await server.close();
}
