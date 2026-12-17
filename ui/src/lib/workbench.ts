import { hardwareOptionForTarget, type ProposedPlan } from './plans';
import { isDsFlashcartTarget, type DeviceTarget, type MediaKind, type VolumeInfo } from './types';

export type Task = Pick<ProposedPlan, 'id' | 'title' | 'steps'>;
export const backupTask: Task = {
  id: 'backup-only', title: 'Back up card',
  steps: [{ id: 'copy', kind: 'backup', shortLabel: 'Back up',
    title: 'Save a copy on your Mac',
    subtitle: 'Choose a destination outside this card. You can also resume an earlier backup.' }],
};

export const illustrations = {
  card: '/devices/card.svg',
  console: '/devices/console.svg',
  flashcart: '/devices/flashcart.svg',
  usb: '/devices/usb.svg',
};

const mediaNames: Record<MediaKind, string> = {
  sd: 'SD card', nvme: 'NVMe SSD', ssd: 'SSD', hard_drive: 'Hard drive',
  external_drive: 'External drive', usb_reader: 'USB card reader', usb_bootloader: 'USB bootloader', usb_storage: 'USB storage', unknown: 'Volume',
};

export function isStorageVolume(v: VolumeInfo) {
  return v.detected_target !== 'dspico_uf2' && ['unknown', 'usb_storage', 'usb_bootloader', 'nvme', 'ssd', 'hard_drive', 'external_drive'].includes(v.media_kind);
}

export function preferredVolume(volumes: VolumeInfo[]) {
  const available = volumes.filter(v => !isStorageVolume(v));
  return available.find(v => v.detected_target !== 'unknown') ?? available.find(v => v.media_kind === 'sd');
}

export function device(t: DeviceTarget, kind: MediaKind = 'unknown'): { role: string; title: string; art: keyof typeof illustrations | null } {
  if (t === 'nintendo_3ds') return { role: 'Console SD', title: 'Nintendo 3DS', art: 'console' };
  if (t === 'dspico_uf2') return { role: 'USB firmware', title: 'DSpico USB firmware', art: 'usb' };
  if (isDsFlashcartTarget(t)) return { role: 'DS flashcart', title: hardwareOptionForTarget(t)?.title ?? 'DS flashcart', art: 'flashcart' };
  const label = mediaNames[kind] ?? 'Volume';
  return { role: label, title: label, art: kind === 'sd' ? 'card' : kind === 'usb_reader' ? 'usb' : null };
}
