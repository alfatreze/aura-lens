import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { isTauriRuntime } from './api';
import { isDsFlashcartTarget, type PushReport, type VolumeInfo } from './types';
import { isStorageVolume } from './workbench';

export type GameCompatibility = {
  launch:string; detail:string; save:string; player:string|null;
  save_path:string|null; save_label:string; attention:boolean;
};
export type GameFile = {
  source:string; name:string; destination:string; cia:boolean; bytes:number;
  title_id:string|null; issue:string|null; compatibility?:GameCompatibility|null;
};
export type GamePlan = {
  id:number; selected_card:string|null; receiver:string|null;
  available:number|null; ignored:number; items:GameFile[];
};
export type QueueItem = GameFile & {index:number;selected:boolean;done:boolean;error:string};
export const eligibleCards=(volumes:VolumeInfo[])=>volumes.filter(v=>!isStorageVolume(v) &&
  (v.detected_target==='nintendo_3ds'||isDsFlashcartTarget(v.detected_target)));
// A disconnected or unsupported card must never silently select another card.
export function initialDestination(cards:VolumeInfo[],preferred:string|null) {
  if(preferred==='air')return 'air';
  if(preferred)return cards.some(card=>card.path===preferred)?preferred:'';
  return cards.length===1?cards[0].path:cards.length?'':'air';
}
export const makeQueue=(plan:GamePlan):QueueItem[]=>plan.items.map((item,index)=>({
  ...item,index,selected:!item.issue,done:false,error:'',
})).sort((a,b)=>Number(!!a.issue)-Number(!!b.issue)||Number(a.cia)-Number(b.cia));
export function summary(rows:QueueItem[],available:number|null){
  const selected=rows.filter(r=>r.selected&&!r.issue);
  const pending=selected.filter(r=>!r.done);
  const bytes=selected.reduce((sum,r)=>sum+r.bytes,0);
  const remaining=pending.reduce((sum,r)=>sum+r.bytes,0);
  return {pending,bytes,remaining,count:selected.length,verified:selected.length-pending.length,
    packages:selected.filter(r=>r.cia).length,blocked:rows.filter(r=>r.issue).length,
    tooLarge:available!==null && bytes+128*1024*1024>available};
}
export function moveRow(rows:QueueItem[],index:number,direction:-1|1){
  const other=index+direction;
  if(!rows[other]||rows[other].done||rows[other].issue)return rows;
  const next=rows.slice();
  [next[index],next[other]]=[next[other],next[index]];
  return next;
}
export async function chooseSources(folder:boolean){
  if(!isTauriRuntime())throw Error('Open Aura Lens on your computer to choose games.');
  const selection=await open(folder?{title:'Choose a games folder',directory:true}:
    {title:'Choose games and installers',multiple:true,filters:[{name:'DS games and 3DS packages',extensions:['nds','cia','3ds','cci']}]});
  return !selection?[]:typeof selection==='string'?[selection]:selection;
}
export function reviewGames(paths:string[],selectedCard:string|null,receiver:string|null){
  return invoke<GamePlan>('review_games',{paths,selectedCard,receiver});
}
export function transferGame(id:number,index:number,code:string){
  return invoke<PushReport|null>('transfer_game',{id,index,code});
}
