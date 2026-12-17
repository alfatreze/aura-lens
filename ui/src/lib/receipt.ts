import {get, writable} from 'svelte/store';

// One unresolved Push receipt blocks both entry points. Keep only the kind of
// transfer on disk, never pairing details, IPs, titles or source paths.
type Origin = 'file' | 'pack' | 'game';
const key = 'aura-lens:unconfirmed-push-v1';
function restored(): Origin | null {
  try {
    const value = typeof window !== 'undefined' ? localStorage.getItem(key) : null;
    return value === 'file' || value === 'pack' ? value : value === null ? null : 'game';
  } catch { return null; }
}
export const pendingReceipt = writable<Origin | null>(restored());
let sending = false;
function record(origin: Origin | null) {
  if (typeof window !== 'undefined') {
    try {
      if (origin) localStorage.setItem(key, origin);
      else localStorage.removeItem(key);
    } catch {
      return false;
    }
  }
  return true;
}
export function acknowledgeReceipt() {
  if (sending) return false;
  if (!record(null)) return false;
  pendingReceipt.set(null);
  return true;
}

export function uncertainReceipt(detail: string) {
  return /UnknownCommit|ACK authentication|Timed out pushing|panicked|PartialPack/i.test(detail);
}

export async function awaitReceipt<T>(origin: Origin, send: () => Promise<T>):Promise<T> {
  if (sending || get(pendingReceipt)) throw Error('Check the last transfer on your 3DS first.');
  if (!record(origin)) throw Error('Lens could not save the recovery marker. Check storage on your Mac before sending.');
  sending = true;
  try {
    const result = await send();
    if (result == null || (Array.isArray(result) && !result.length)) throw Error('UnknownCommit');
    if (!record(null)) pendingReceipt.set(origin);
    return result;
  } catch (e) {
    if (uncertainReceipt(String(e)) || !record(null)) pendingReceipt.set(origin);
    throw e;
  } finally { sending = false; }
}
