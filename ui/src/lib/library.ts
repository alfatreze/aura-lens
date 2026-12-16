import type { CardInventory } from './types';

export const groups = {
  all: 'All titles',
  installed: 'Installed titles',
  game: 'Game files',
  app: 'Homebrew',
  package: 'Installers',
  missing: 'Missing artwork',
};

export type Filter = keyof typeof groups;
type Kind = Exclude<Filter, 'all' | 'missing'>;

export function libraryItems(inventory: CardInventory | null, names: Record<string, string> = {}) {
  if (!inventory) return [];
  const media = inventory.media ?? {};
  function item(kind: Kind, path: string, fallback: string, platform: string, format: string,
    size = 0, save?: string | null, note = '', id = '') {
    const data = media[path];
    const code = data?.code && !['CTR-3DSX', 'NTR-NDS'].includes(data.code) ? data.code : '';
    const nativeName = data?.name || code || fallback;
    const unnamed = !!id && (nativeName === id || (nativeName === code && /^[A-Z0-9]+-[A-Z0-9]+-/i.test(code)));
    const alias = unnamed ? names[id] || '' : '';
    const name = alias || nativeName;
    const label = kind === 'installed' ? 'HOME Menu' : kind === 'app' ? 'Homebrew'
      : kind === 'package' ? 'CIA installer' : platform + ' game';
    const caption = unnamed && !alias ? (code ? 'Product code' : 'Title ID') : label;
    const publisher = data?.publisher ?? '';
    return { kind, name, unnamed, alias, platform, format, path, save, code, id, note, publisher, label, caption,
      size: size || data?.size_bytes || 0, cover: data?.cover, icon: data?.icon,
      image: data?.cover || data?.icon,
      search: [name, fallback, code, id, publisher, platform, format, label, path, note].join(' ').toLowerCase() };
  }
  const installed = Object.entries(inventory.installed_paths ?? {}).map(([low, path]) => {
    const id = '00040000' + low.toUpperCase();
    return item('installed', path, id, 'Nintendo 3DS', 'Installed title', 0, null,
      'Installed on the console SD card. Managed from the 3DS HOME Menu.', id);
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
  const sortName = (entry: ReturnType<typeof item>) => entry.unnamed && !entry.alias
    ? entry.name.replace(/^CTR-[NP]-/, '') : entry.name;
  return [...installed, ...games, ...apps].sort((a,b) =>
    Number(!!b.image) - Number(!!a.image) || sortName(a).localeCompare(sortName(b), undefined, { numeric: true }));
}

export type LibraryItem = ReturnType<typeof libraryItems>[number];

export function inGroup(item: LibraryItem, filter: Filter) {
  return filter === 'all' || (filter === 'missing' ? !item.image : item.kind === filter);
}
