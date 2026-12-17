import type {Game,Pair,Selection} from './profileSync';
import {linkFor} from './profileSync';

export function isLinked(pair:Pair,lite:string,s:Selection) {
  const scopes=[pair.scope,lite];
  return (['aura','lite'] as const).every((side,i)=>{
    const player=pair[side].find(p=>p.uid===s[side]);
    const peer=pair[i?'aura':'lite'].find(p=>p.uid===(i?s.aura:s.lite));
    if(!player||!peer)return false;
    const link=linkFor(scopes[i],player.uid,player.name);
    return link?.peer===JSON.stringify([scopes[1-i],peer.uid])&&link.player.name===peer.name;
  });
}
export function automatic(g:Game) {
  if(!g.trackable || !g.tracked || g.same || !g.aura_size || g.aura_size!==g.lite_size)return '';
  if(g.suggested==='aura'&&g.state==='aura_changed')return 'aura';
  if(g.suggested==='lite'&&g.state==='lite_changed')return 'lite';
  return '';
}
export function planSaves(games:Game[],linked:boolean) {
  const choices:Record<string,string>={},tracked:Record<string,boolean>={};
  let conflicts=0;
  for(const g of games){
    tracked[g.code]=linked&&g.tracked;
    choices[g.code]=linked?automatic(g):'';
    if(tracked[g.code]&&!g.same&&!choices[g.code])conflicts++;
  }
  return {choices,tracked,conflicts};
}
export function saveReason(g:Game) {
  if(g.same)return 'Already identical';
  if(g.tracked&&(!g.aura_size||!g.lite_size))return 'Missing progress. Nothing will be deleted.';
  switch(g.state){
    case 'aura_changed':return 'Changed on Aura';
    case 'lite_changed':return 'Changed on Aura Lite';
    case 'conflict':return 'Both saves changed. Choose a copy or skip.';
    case 'size_mismatch':return 'Different sizes. Check compatibility before replacing.';
    case 'missing':return 'A previously synced save is missing. Check both cards.';
    case 'only_aura':return 'Only on Aura';
    case 'only_lite':return 'Only on Aura Lite';
    default:return 'No common save on record. Choose a copy or skip.';
  }
}
