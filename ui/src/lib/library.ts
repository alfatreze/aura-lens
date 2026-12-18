import catalog from './catalog/3ds.json';
import type { CardInventory } from './types';

export const groups = { all: 'All', games: 'Games', homebrew: 'Homebrew' };
export type Filter = keyof typeof groups;
type Kind = 'installed' | 'game' | 'app' | 'package';

const titles: Record<string, string> = catalog;
export const keyFor = (id: string) => 'aura-lens.title.' + id;

export function displayItems(inventory: CardInventory | null) {
  const names: Record<string, string> = {};
  if (typeof window !== 'undefined') {
    try {
      for (const low of Object.keys(inventory?.installed_paths ?? {})) {
        const id = '00040000' + low.toUpperCase();
        const name = window.localStorage.getItem(keyFor(id));
        if (name) names[id] = name;
      }
    } catch { /* Local names are optional. */ }
  }
  return libraryItems(inventory, names);
}

export function libraryItems(inventory: CardInventory | null, names: Record<string, string> = {}) {
  if (!inventory) return [];
  const media = inventory.media ?? {};
  function item(kind: Kind, path: string, fallback: string, platform: string, format: string,
    size = 0, save?: string | null, note = '', id = '') {
    const data = media[path];
    const code = data?.code && !['CTR-3DSX', 'NTR-NDS'].includes(data.code) ? data.code : '';
    // A banner-less DS title can still have a four-character product code.
    // Use its filename as the title and retain the serial for search and details.
    const native = data?.name?.trim();
    const nativeName = !id && (!native || native === code) ? fallback : native || code || fallback;
    const unnamed = !!id && (nativeName === id || (nativeName === code && /^[A-Z0-9]+-[A-Z0-9]+-/i.test(code)));
    const alias = unnamed ? names[id] || '' : '';
    // Match the complete serial including the region. A title ID alone
    // can collide with a completely different homebrew application.
    const catalogName = /^(?:CTR|KTR)-[PN]-[A-Z0-9]{4}$/i.test(code) ? titles[code.toUpperCase()] : '';
    const name = alias || (unnamed ? catalogName || 'Unknown title' : nativeName);
    const label = kind === 'installed' ? 'HOME Menu' : kind === 'app' ? 'Homebrew'
      : kind === 'package' ? 'CIA installer' : platform + ' game';
    const caption = code || (unnamed ? id : label);
    const recognizedUtility = !!id && ['Aura', 'Universal-Updater', 'Checkpoint', 'Anemone3DS', 'FTPD', 'Homebrew Launcher', 'FBI', 'BigBlueMenu'].includes(nativeName);
    const homebrew = kind === 'app' || recognizedUtility || (!!id && (/^CTR-HB?-/.test(code) || ['CTR-P-CFBI','CTR-P-ANEM','CTR-P-L33T','HWC-P-COIN'].includes(code)));
    const systemApp = ['CTR-N-JS7A','CTR-N-JFRP','CTR-N-JESP','CTR-N-KLTP','CTR-N-JYTP','CTR-N-JRVA'].includes(code);
    const group = homebrew ? 'homebrew' : kind === 'package' ? 'packages'
      : kind === 'game' || ((catalogName || /^KTR-[PN]-[A-Z0-9]{4}$/i.test(code)) && !systemApp) ? 'games' : 'other';
    const publisher = data?.publisher ?? '';
    return { kind, group, name, unnamed, alias, catalogName, saveKey: data?.save_key, platform, format, path, save, code, id, note, publisher, label, caption,
      size: size || data?.size_bytes || 0, cover: data?.cover, icon: data?.icon,
      image: data?.cover || data?.icon,
      search: [name, catalogName, fallback, code, id, publisher, platform, format, label, path, note].join(' ').toLowerCase() };
  }
  const installed = Object.entries(inventory.installed_paths ?? {}).map(([low, path]) => {
    const id = '00040000' + low.toUpperCase();
    return item('installed', path, id, 'Nintendo 3DS', 'Installed title', 0, null,
      '', id);
  });
  const games = inventory.games.map(game => {
    const cia = game.format.toLowerCase() === '.cia';
    return item(cia ? 'package' : 'game', game.rel_path, game.name, game.platform, game.format,
      game.size_bytes, game.save_rel_path, cia ? 'Installation file. Its presence does not confirm installation.' : game.internal_title ?? '');
  });
  const apps = inventory.homebrew.filter(app => ['ds_homebrew', '3ds_app'].includes(app.kind)).map(app => {
    const ds = app.kind === 'ds_homebrew';
    const exe = media[app.rel_path]?.executable;
    const format = ds ? '.nds' : exe || app.rel_path.toLowerCase().endsWith('.3dsx') ? '.3dsx' : 'App folder';
    const title = item('app', app.rel_path, app.name, ds ? 'Nintendo DS' : 'Nintendo 3DS', format, app.size_bytes, null, app.note);
    if (app.rel_path.toLowerCase() === '_aura/aura_twl_bridge.nds') {
      title.name = 'Aura TWL Bridge';
      title.caption = 'DS launcher';
    }
    if (format === 'App folder') title.caption = 'Homebrew folder';
    return title;
  });
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  return [...installed, ...games, ...apps].sort((a,b) =>
    Number(!!b.image) - Number(!!a.image) || collator.compare(a.name, b.name) || collator.compare(a.caption,b.caption));
}

export type LibraryItem = ReturnType<typeof libraryItems>[number];

export function inGroup(item: LibraryItem, filter: Filter) {
  return filter === 'all' || filter === item.group;
}
