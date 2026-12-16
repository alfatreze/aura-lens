import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from './api';
import type { LibraryItem } from './library';

const pending = new Map<string,Promise<string | null>>();
const queue: (() => void)[] = [];
let running = 0;
export function displayCover(item: LibraryItem): Promise<string | null> {
  const system = item.platform === 'NDS' ? 'ds' : '3ds';
  const code = (system === 'ds' ? item.code : item.catalogName ? item.code.slice(-4) : '').toUpperCase();
  if (!isTauriRuntime() || item.group !== 'games' || !/^[A-Z0-9]{4}$/.test(code) ||
    ['####','XXXX','PASS','HBRE'].includes(code)) return Promise.resolve(null);
  const key = system + code;
  const existing = pending.get(key);
  if (existing) return existing;
  const promise = (async () => {
    if (running >= 3) await new Promise<void>(resolve => queue.push(resolve));
    running++;
    try { return await invoke<string | null>('display_cover', {system,code}); }
    catch { return null; }
    finally { running--; queue.shift()?.(); }
  })();
  pending.set(key,promise);
  void promise.finally(() => pending.delete(key));
  return promise;
}
