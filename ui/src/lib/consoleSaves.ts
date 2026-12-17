import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime, pickFolder } from './api';
import type { LibraryItem } from './library';
import catalog from './catalog/3ds.json';

export type SaveSource = { cardPath: string; address?: never; pairingKey?: never } | { address: string; pairingKey: string; cardPath?: never };
export type Save = { path: string; kind: 'encrypted'|'checkpoint'|'ds'|'profile'|'slot'; name: string; code: string; title_id: string; bytes: number };
export type Receipt = { folder: string; files: number; bytes: number };
export async function scanSaves(source: SaveSource): Promise<Save[]> {
  if (isTauriRuntime()) return invoke('scan_console_saves',source);
  return [{path:'Nintendo 3DS/demo/unit/title/00040000/001b5000/data/00000001.sav',kind:'encrypted',name:'Demo game',code:'',title_id:'00040000001B5000',bytes:524288}];
}
export async function copySaves(source: SaveSource,paths: string[]):Promise<Receipt|null> {
  const dest = await pickFolder('Choose a Mac folder for a new copy of the selected saves');
  if (!dest) return null;
  if (!isTauriRuntime()) return {folder:dest+'/Demo',files:paths.length,bytes:524288};
  return invoke('copy_console_saves',{...source,paths,dest});
}
export function identifySave(save:Save,items:LibraryItem[]) {
  const item = items.find(i=>i.id && i.id === save.title_id);
  const parts=save.path.split('/');
  const title = save.title_id ? item?.name || (save.name && save.name!==save.code ? save.name : '') ||
    (catalog as Record<string,string>)[save.code] || 'Title ' + save.title_id.slice(-8) :
    save.kind === 'ds' ? parts.at(-1)! : parts.slice(-2).join(' · ');
  const info = { encrypted:'Encrypted 3DS save', ds:'DS save', profile:'Aura profile copy', checkpoint:'Checkpoint backup',slot:'Aura slot' };
  return { ...save,item,title,description: info[save.kind] };
}
