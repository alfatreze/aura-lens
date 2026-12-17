import { writable, get } from 'svelte/store';
import { secureAddress, validSecureKey } from './transfer';

const addressesKey = 'aura-lens:secure-addresses';
const lifetime = 15 * 60 * 1000;
type Session = { host:string; key:string; until:number; info:string; auraBuild?:number|null };
const session = writable<Session|null>(null);
export const sharedAir = { subscribe: session.subscribe };
let timeout:ReturnType<typeof setTimeout>|undefined;

export function clearAir() {
  clearTimeout(timeout);
  session.set(null);
}

export function useAir(address = '') {
  const saved = get(session);
  if (!saved) return null;
  if (Date.now() >= saved.until || Date.now() < saved.until - lifetime) {
    clearAir();
    return null;
  }
  return !address || secureAddress(address) === saved.host ? saved : null;
}

export function shareAir(input:string, key:string,info='',auraBuild?:number|null) {
  const host=secureAddress(input);
  if (!host || !validSecureKey(key)) return false;
  clearAir();
  session.set({host,key,info,auraBuild,until:Date.now()+lifetime});
  timeout=setTimeout(clearAir,lifetime);
  return true;
}

export function remembered():string[] {
  try {
    const data:unknown=JSON.parse(localStorage.getItem(addressesKey) || '[]');
    return Array.isArray(data) ? [...new Set(data.filter(x=>typeof x==='string' && secureAddress(x)===x))].slice(0,8) : [];
  } catch { return []; }
}

export function saveAddress(input:string,remove=false) {
  const host=secureAddress(input);
  if (!host) return false;
  const list=remembered().filter(x=>x!==host);
  if(!remove) list.unshift(host);
  try {
    localStorage.setItem(addressesKey,JSON.stringify(list.slice(0,8)));
    return true;
  } catch { return false; }
}
