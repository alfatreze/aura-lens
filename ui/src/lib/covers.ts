import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from './api';
import type { LibraryItem } from './library';

export type CoverMode='auto'|'standard'|'icon';
export const isShop=(item:LibraryItem)=>item.group==='games'&&!!item.catalogName&&/^(CTR|KTR)-N-/.test(item.code);
export function coverMode(item:LibraryItem):CoverMode{
  if(!isShop(item))return 'standard';
  try{const mode=localStorage.getItem('lens.cover.'+item.code);return mode==='standard'||mode==='icon'&&item.icon?mode:'auto'}catch{return 'auto'}
}
export function setCoverMode(item:LibraryItem,mode:CoverMode){
  if(!isShop(item))return;
  localStorage.setItem('lens.cover.'+item.code,mode);
  window.dispatchEvent(new CustomEvent('lens-cover',{detail:item.code}));
}
export type Cover = {src: string; source: 'Wikipedia' | 'GameTDB'};
const pending = new Map<string,Promise<Cover | null>>();
export function refreshCovers(source:string|null){
  if(source && !['game_tdb','wikipedia'].includes(source))return;
  pending.clear();
  window.dispatchEvent(new CustomEvent('lens-cover-refresh',{detail:source}));
}
const queue: (() => void)[] = [];
let running = 0;
export function displayCover(item: LibraryItem,mode:CoverMode=coverMode(item)): Promise<Cover | null> {
  const system = item.platform === 'NDS' ? 'ds' : '3ds';
  const code = (system === 'ds' ? item.code : item.catalogName || /^KTR-[PN]-/.test(item.code) ? item.code.slice(-4) : '').toUpperCase();
  if (!isTauriRuntime() || item.group !== 'games' || !/^[A-Z0-9]{4}$/.test(code) ||
    ['####','XXXX','PASS','HBRE'].includes(code)) return Promise.resolve(null);
  if(mode==='icon')return Promise.resolve(null);
  // A missing icon changes the auto fallback from card art to GameTDB.
  const key = [system,item.code,mode,!!item.icon].join(':');
  const existing = pending.get(key);
  if (existing) return existing;
  const promise = (async (): Promise<Cover | null> => {
    if (running >= 3) await new Promise<void>(resolve => queue.push(resolve));
    running++;
    try {
      if(mode==='auto'&&isShop(item)) {
        const art=await invoke<string>('eshop_cover',{code:item.code}).catch(()=>null);
        if(art)return {src:art,source:'Wikipedia'};
        if(item.icon)return null;
      }
      const src=await invoke<string | null>('display_cover', {system,code});
      return src?{src,source:'GameTDB'}:null;
    }
    catch { return null; }
    finally { running--; queue.shift()?.(); }
  })();
  pending.set(key,promise);
  void promise.finally(() => {if(pending.get(key)===promise)pending.delete(key)});
  return promise;
}
