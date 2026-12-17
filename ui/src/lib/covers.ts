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
const pending = new Map<string,Promise<string | null>>();
const queue: (() => void)[] = [];
let running = 0;
export function displayCover(item: LibraryItem,mode:CoverMode=coverMode(item)): Promise<string | null> {
  const system = item.platform === 'NDS' ? 'ds' : '3ds';
  const code = (system === 'ds' ? item.code : item.catalogName || /^KTR-[PN]-/.test(item.code) ? item.code.slice(-4) : '').toUpperCase();
  if (!isTauriRuntime() || item.group !== 'games' || !/^[A-Z0-9]{4}$/.test(code) ||
    ['####','XXXX','PASS','HBRE'].includes(code)) return Promise.resolve(null);
  if(mode==='icon')return Promise.resolve(null);
  const key = system + code+mode;
  const existing = pending.get(key);
  if (existing) return existing;
  const promise = (async () => {
    if (running >= 3) await new Promise<void>(resolve => queue.push(resolve));
    running++;
    try {
      if(mode==='auto'&&isShop(item)) {
        const art=await invoke<string>('eshop_cover',{code:item.code}).catch(()=>null);
        if(art||item.icon)return art;
      }
      return await invoke<string | null>('display_cover', {system,code});
    }
    catch { return null; }
    finally { running--; queue.shift()?.(); }
  })();
  pending.set(key,promise);
  void promise.finally(() => pending.delete(key));
  return promise;
}
