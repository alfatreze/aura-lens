import type {Portrait} from './portableIdentity';
import {writePhoto,writeSet,titleId} from './players';
import type {ProfileInventoryItem} from './types';
import type {LibraryItem} from './library';

type Row = NonNullable<ProfileInventoryItem['playtime']>[number];
export type Player={portrait?:Portrait|null;theme:string;backdrop:string;language:number;name:string;avatar:number;uid:string;owner:boolean;playtime:Row[];minutes_only:boolean};
export type Game={code:string;name:string;aura:string;lite:string;aura_modified?:number|null;lite_modified?:number|null;aura_hash?:string|null;lite_hash?:string|null;last_sync?:number|null;aura_size:number;lite_size:number;same:boolean;trackable:boolean;tracked:boolean;state:string;suggested:Side|null};
type Aliases=[Record<string,string>,Record<string,string>];
export type DualInventory={matched:number;issues:{code:string;reason:'only_aura'|'only_lite'|'revision'|'duplicate';aura:string[];lite:string[]}[]};
export type Pair={inventory?:DualInventory;aliases:Aliases;aura:Player[];lite:Player[];scope:string;token:string;games:Game[];players:Player[];skipped:number;backup:string|null};
export type Side='aura'|'lite';
export type Selection={aura:string;lite:string;identity:Side|'keep';games:boolean;preferences?:boolean;portrait?:Portrait|null};
type RecordLink={key:string;peer:string;player:Player;name:string;time:number;aliases:Aliases|Record<string,string>};
const storage='lens.pairs.v1';
function all():RecordLink[]{try{return JSON.parse(localStorage.getItem(storage)||'[]')}catch{return []}}
const key=(scope:string,uid:string)=>JSON.stringify([scope,uid]);
export function linkFor(scope:string,uid:string,name:string){
  return all().find(l=>l.key===key(scope,uid)&&l.name===name);
}
export function renameLink(scope:string,uid:string,before:string,after:string) {
  const id=key(scope,uid);
  const links=all();
  const current=links.find(l=>l.key===id && l.name===before);
  if (!current) return;
  current.name=after;
  const peer=links.find(l=>l.key===current.peer && l.peer===id);
  if(peer) peer.player.name=after;
  localStorage.setItem(storage,JSON.stringify(links));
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
  for(const [i,p] of players.entries()){
    const {portrait: _private, ...peer} = players[1-i];
    links.push({key:ids[i],peer:ids[1-i],player:peer,name:p.name,time:Date.now(),aliases:[pair.aliases[i],pair.aliases[1-i]]});
  }
  localStorage.setItem(storage,JSON.stringify(links));
  // The receiving card is authoritative. Never cache its photo in link history.
  if(s.identity!=='keep' && s.portrait){
    const target=s.identity==='aura'?1:0;
    writeSet(scopes[target],players[target].uid,'pixel');
    writePhoto(scopes[target],players[target].uid,'');
  }
}
// Always rebuild from two original histories. Never add a previous combined result.
export function combine(left:Row[],right:Row[],library:LibraryItem[]=[],aliases:Aliases|Record<string,string>={}){
  const rows=new Map<string,Row>();
  const games=library.filter(g=>g.platform==='NDS'&&g.code);
  const normalize=(id:string)=>id.replaceAll('\\','/').replace(/^(?:sdmc:|sd:|fat:)?\/*/i,'').replace(/\/{2,}/g,'/').toLowerCase();
  for(const [index,history] of [left,right].entries()) for(const item of history){
    const path=normalize(item.id);
    const lookup=Array.isArray(aliases)?aliases[index]:aliases;
    const mapped=Object.prototype.hasOwnProperty.call(lookup,path)?lookup[path]:undefined;
    const code=(mapped || (!index && games.find(g=>normalize(g.path)===path)?.code) || '').toUpperCase().replace(/^NTR-/,'');
    const id=code||(/^(?:0x)?(?:[a-f0-9]{8}|[a-f0-9]{16})$/i.test(path)?titleId(path):/^[a-z0-9]{4}$/i.test(path)?path.toUpperCase():path);
    const prev=rows.get(id);
    rows.set(id,{id,playMinutes:(prev?.playMinutes??0)+item.playMinutes,playCount:(prev?.playCount??0)+item.playCount});
  }
  return [...rows.values()];
}
