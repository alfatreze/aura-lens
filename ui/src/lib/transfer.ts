import {uncertainReceipt} from './receipt';
import type { PushKind } from './types';

export const labels: Record<PushKind, string> = {
  cia: '3DS package', nds_rom: 'DS game', cover_bmp: 'Cover artwork',
  theme_json: 'Aura theme', effect_json: 'Backdrop effect pack', effect_sprite: 'Effect sprite',
};

export function receiverAddress(raw: string): string | null {
  const match = raw.trim().match(/^([a-z0-9.-]+)(?::([0-9]{1,5}))?$/i);
  if (!match) return null;
  const host = match[1];
  const port = Number(match[2] ?? 5000);
  if (port < 1024 || port > 65535) return null;
  const parts = host.split('.');
  if (parts.length !== 4 || parts.some(p => !/^(0|[1-9]\d{0,2})$/.test(p) || +p > 255)) return null;
  const [a,b] = parts.map(Number);
  if (!(a===10 || a===172 && b>=16 && b<=31 || a===192 && b===168 || a===169 && b===254)) return null;
  return host + ':' + port;
}

export function codeDigits(raw: string) {
  const digits = raw.replace(/[ -]/g, '');
  return /^\d{6}$/.test(digits) ? digits : '';
}

export function transferIssue(detail: string, pack: boolean) {
  if (uncertainReceipt(detail)) {
    return { title: 'Check your 3DS before sending again',
      hint: 'Lens couldn’t confirm the result. The transfer may still be running or the files may already be on the console.' };
  }
  if (/authenticat|pairing|code|HMAC/i.test(detail)) {
    return { title: 'Check the pairing code', hint: 'Use the current six digits on the selected 3DS.' };
  }
  if (/declined by user/i.test(detail)) {
    return { title: 'Transfer declined', hint: 'To try again, keep the receive screen open and tap Accept when prompted.' };
  }
  if (/file not found|failed opening file|failed reopening|file size|invalid effect|filename/i.test(detail)) {
    return { title: 'Check your file', hint: 'Make sure the original file is still available on your Mac.' };
  }
  return { title: pack ? 'Pack transfer interrupted' : 'Transfer interrupted',
    hint: 'Check that both devices are on the same Wi-Fi network and the receive screen is still open.' };
}

export function secureAddress(raw:string):string|null {
  const value=raw.trim();
  return receiverAddress(value.includes(':')?value:value+':5002');
}
export function validSecureKey(raw:string):boolean {
  const key=raw.replace(/[ -]/g,'').toUpperCase().replace(/O/g,'0').replace(/[IL]/g,'1');
  return /^[0123456789ABCDEFGHJKMNPQRSTVWXYZ]{25}[048CGMRW]$/.test(key);
}
