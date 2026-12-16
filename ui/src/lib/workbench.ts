import { hardwareOptionForTarget, type ProposedPlan } from './plans';
import type { CardReport, DeviceTarget } from './types';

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

export function device(t: DeviceTarget): { role: string; title: string; art: keyof typeof illustrations } {
  switch (t) {
    case 'nintendo_3ds': return { role: 'Console SD', title: 'Nintendo 3DS', art: 'console' };
    case 'dspico_uf2': return { role: 'USB firmware', title: 'DSpico USB firmware', art: 'usb' };
    case 'unknown': return { role: 'SD card', title: 'Unidentified card', art: 'card' };
    default: return { role: 'DS flashcart', title: hardwareOptionForTarget(t)?.title ?? 'DS flashcart', art: 'flashcart' };
  }
}

export function overview(r: CardReport) {
  if (r.target === 'unknown') return {
    title: 'Which device uses this card?',
    description: 'Lens found no recognizable hardware markers. Review the files or back up this card before choosing a model.',
    action: 'Identify hardware',
  };
  if (r.target === 'dspico_uf2') return {
    title: 'USB bootloader', description: r.uf2_board_info || 'Check the board before choosing firmware.',
    action: 'Review firmware',
  };
  if (r.target === 'nintendo_3ds') {
    const tools = [r.luma_version || r.cfw === 'luma3ds' ? 'Luma3DS' : '',
      r.has_godmode9 ? 'GodMode9' : '', r.has_aura_3dsx || r.has_aura_cia_installed ? 'Aura' : '',
      r.has_reinand_files ? 'ReiNand' : '', r.has_menuhax_files ? 'MenuHax' : ''].filter(Boolean);
    return { title: tools.length ? 'Software detected' : 'Console software',
      description: tools.join(' · ') || 'Review this card’s software and setup options.',
      action: 'Review software' };
  }
  return { title: 'Startup menu', description: r.detected_kernels.join(' · ') || 'Check compatible menus for this flashcart.',
    action: 'Explore menus' };
}
