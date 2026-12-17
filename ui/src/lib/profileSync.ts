import {readPhoto,readSet,writePhoto,writeSet,titleId} from './players';
import type {ProfileInventoryItem} from './types';
import type {LibraryItem} from './library';

type Row = NonNullable<ProfileInventoryItem['playtime']>[number];
export type Player={name:string;avatar:number;uid:string;owner:boolean;playtime:Row[];minutes_only:boolean};
export type Game={code:string;name:string;aura:string;lite:string;aura_size:number;lite_size:number;same:boolean};
export type Pair={aura:Player[];lite:Player[];scope:string;token:string;games:Game[];players:Player[];skipped:number;backup:string|null};
export type Side='aura'|'lite';
export type Selection={aura:string;lite:string;identity:Side|'keep';games:boolean};
type RecordLink={key:string;peer:string;player:Player;name:string;time:number;aliases:Record<string,string>};
const storage='lens.pairs.v1';
function all():RecordLink[]{try{return JSON.parse(localStorage.getItem(storage)||'[]')}catch{return []}}
const key=(scope:string,uid:string)=>JSON.stringify([scope,uid]);
export function linkFor(scope:string,uid:string,name:string){
  return all().find(l=>l.key===key(scope,uid)&&l.name===name);
}
export function unlink(scope:string,uid:string){
  const id=key(scope,uid);
  localStorage.setItem(storage,JSON.stringify(all().filter(l=>l.key!==id&&l.peer!==id)));
}
export function remember(pair:Pair,lite:string,s:Selection){
  const players=pair.players;
  const scopes=[pair.scope,lite];
  const ids=players.map((p,i)=>key(scopes[i],p.uid));
  const links=all().filter(l=>!ids.includes(l.key)&&!ids.includes(l.peer));
  const aliases:Record<string,string>={};
  for(const g of pair.games){
    for(const path of [g.aura,g.lite])if(!path.startsWith('_aura/'))aliases[path.replace(/\.sav$/i,'.nds').toLowerCase()]=g.code;
  }
  for(const [i,p] of players.entries()){
    links.push({key:ids[i],peer:ids[1-i],player:players[1-i],name:p.name,time:Date.now(),aliases});
  }
  localStorage.setItem(storage,JSON.stringify(links));
  if(s.identity!=='keep'){
    const n=s.identity==='aura'?0:1;
    const dest=players[1-n].uid,src=players[n].uid;
    writeSet(scopes[1-n],dest,readSet(scopes[n],src));
    writePhoto(scopes[1-n],dest,readPhoto(scopes[n],src));
  }
}
// Always rebuild from two original histories. Never add a previous combined result.
export function combine(left:Row[],right:Row[],library:LibraryItem[]=[],aliases:Record<string,string>={}){
  const rows=new Map<string,Row>();
  const games=library.filter(g=>g.platform==='NDS'&&g.code);
  for(const item of [...left,...right]){
    const path=item.id.replace(/^(?:sdmc:|sd:|fat:)?\/*/i,'').toLowerCase();
    const code=games.find(g=>g.path.toLowerCase()===path)?.code||aliases[path];
    const id=code||(/^(?:0x)?(?:[a-f0-9]{8}|[a-f0-9]{16})$/i.test(path)?titleId(path):/^[a-z0-9]{4}$/i.test(path)?path.toUpperCase():item.id);
    const prev=rows.get(id);
    rows.set(id,{id,playMinutes:(prev?.playMinutes??0)+item.playMinutes,playCount:(prev?.playCount??0)+item.playCount});
  }
  return [...rows.values()];
}
