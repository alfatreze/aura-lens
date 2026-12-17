import type { CardInventory, ProfileInventoryItem, ProfilesInventory } from './types';
import type { LibraryItem } from './library';

export const faces = ['Axolotl', 'Penguin', 'Frog', 'Kitten', 'Moth', 'Red panda', 'Robot', 'Dinosaur', 'Fox', 'Octopus', 'Wizard owl', 'Chick'];

const photoKey = (scope: string, uid: string) => 'lens.photo.v1.' + JSON.stringify([scope, uid]);
export function readPhoto(scope: string, uid: string) {
  try {
    const data = localStorage.getItem(photoKey(scope, uid));
    return data?.startsWith('data:image/jpeg;base64,') ? data : '';
  } catch { return ''; }
}
export function writePhoto(scope: string, uid: string, photo: string) {
  if (photo) localStorage.setItem(photoKey(scope, uid), photo);
  else localStorage.removeItem(photoKey(scope, uid));
}

// Read dimensions before asking WebKit to allocate a decoded image. Reject
// files whose size cannot be established inside the bounded header window.
export function pictureSize(header: ArrayBuffer, mime: string): [number, number] {
  const view = new DataView(header);
  const bytes = new Uint8Array(header);
  const signature = (offset: number, tag: string) =>
    [...tag].every((ch, i) => bytes[offset + i] === ch.charCodeAt(0));
  if (mime === 'image/png' && bytes.length >= 24 && signature(0, '\x89PNG\r\n\x1a\n') &&
      view.getUint32(8) === 13 && signature(12, 'IHDR')) {
    return [view.getUint32(16), view.getUint32(20)];
  }
  if (mime === 'image/jpeg' && bytes[0] === 255 && bytes[1] === 216) {
    let pos = 2;
    while (pos + 4 <= bytes.length && bytes[pos] === 255) {
      while (bytes[pos] === 255) pos++;
      const marker = bytes[pos++];
      if (pos + 2 > bytes.length || marker === 0xda || marker === 0xd9) break;
      const len = view.getUint16(pos);
      if (len < 2 || pos + len > bytes.length) break;
      if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker) && len >= 8) {
        return [view.getUint16(pos + 5), view.getUint16(pos + 3)];
      }
      pos += len;
    }
  }
  if (mime === 'image/webp' && bytes.length >= 30 && signature(0, 'RIFF') && signature(8, 'WEBP')) {
    if (signature(12, 'VP8X') && view.getUint32(16, true) === 10 && !(bytes[20] & 2)) {
      const uint24 = (pos: number) => view.getUint16(pos, true) + 65536 * bytes[pos + 2];
      return [uint24(24) + 1, uint24(27) + 1];
    }
    if (signature(12, 'VP8L') && bytes[20] === 0x2f) {
      const dims = view.getUint32(21, true);
      return [(dims & 0x3fff) + 1, ((dims >>> 14) & 0x3fff) + 1];
    }
    if (signature(12, 'VP8 ') && signature(23,'\x9d\x01\x2a')) {
      return [view.getUint16(26, true) & 0x3fff, view.getUint16(28, true) & 0x3fff];
    }
  }
  throw new Error('Cannot verify the picture size. Choose a still JPG, PNG or WebP.');
}

// Keep only a cropped thumbnail, never the source photo or its EXIF metadata.
export async function thumbnail(file: File) {
  if (file.size > 8 * 1024 * 1024 || !/^image\/(jpeg|png|webp)$/.test(file.type)) {
    throw new Error('Choose a JPG, PNG or WebP up to 8 MB.');
  }
  const [width, height] = pictureSize(await file.slice(0, 65536).arrayBuffer(), file.type);
  if (!width || !height || width * height > 40000000) {
    throw new Error('Choose a smaller picture up to 40 megapixels.');
  }
  const image = new Image();
  image.src = URL.createObjectURL(file);
  try {
    await image.decode();
    const w = image.naturalWidth, h = image.naturalHeight, side = Math.min(w,h);
    if (!side || w * h > 40000000) throw new Error('Unsupported resolution');
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 192;
    const c = canvas.getContext('2d')!;
    c.fillStyle = '#fff';
    c.fillRect(0,0,192,192);
    c.drawImage(image,(w-side)/2,(h-side)/2,side,side,0,0,192,192);
    return canvas.toDataURL('image/jpeg', 0.9);
  } catch {
    throw new Error('Cannot read this picture. Try a smaller JPG or PNG.');
  } finally { URL.revokeObjectURL(image.src); }
}

export function titleId(value: string) {
  const clean = value.replace(/^0x/i, '').toUpperCase();
  return clean.length === 8 ? '00040000' + clean : clean;
}
export function playerTitles(player: ProfileInventoryItem, inv: ProfilesInventory) {
  const owned = inv.active3dsOwners.filter(row => row.ownerUid === player.profile.uid8);
  const copies = player.ctr_3ds_title_ids.map(titleId);
  return [...new Set([...owned.map(row => titleId(row.titleIdHex)), ...copies])].map(id => ({
    id, copy: copies.includes(id), active: owned.find(row => titleId(row.titleIdHex) === id),
  }));
}

export interface PlayerFile { path: string; game?: LibraryItem }
export function separateSaves(card: CardInventory | null, players: ProfilesInventory | null, items: LibraryItem[]) {
  const byPlayer = new Map<string,PlayerFile[]>();
  const paired = new Set<string>();
  const owner = players?.items.find(i => i.profile.isOwner)?.profile.uid8;
  const games = items.filter(t => t.kind === 'game' && t.platform === 'NDS');
  const keys = new Map<string, LibraryItem | undefined>();
  for (const game of games) {
    const key = game.saveKey?.toLowerCase();
    if (key) keys.set(key, keys.has(key) ? undefined : game);
    if (owner && game.save?.toLowerCase().endsWith('.sav')) add(owner,game.save,game);
  }
  function add(uid: string, path: string, game?: LibraryItem) {
    const files = byPlayer.get(uid) ?? [];
    files.push({path,game});
    paired.add(path);
    byPlayer.set(uid,files);
  }
  for (const file of card?.extras ?? []) {
    if (file.kind !== 'save') continue;
    const match = /^_aura\/p\/([^/]+)\/nds\/([^/]+\.sav[123]?)$/i.exec(file.rel_path);
    if (!match) continue;
    const player = players?.items.find(i => i.profile.uid8.toLowerCase() === match[1].toLowerCase());
    if (player) add(player.profile.uid8, file.rel_path, player.profile.isOwner ? undefined : keys.get(match[2].toLowerCase()));
  }
  return { byPlayer, paired };
}

export const portraitSets = [
  { id: 'pixel', name: 'Pixel pals', url: '/player-faces.png', labels: faces },
  { id: 'orbit', name: 'Space crew', url: '/portraits/orbit.png', labels: ['Astronaut','Alien','Saturn','Robot','Cyclops','Sun','Moon','Comet','Pilot','Star','Droid','Space pup'] },
  { id: 'folklore', name: 'Forest folklore', url: '/portraits/folklore.png', labels: ['Fox','Badger','Oak spirit','Leaf fairy','Mouse','Gnome','Owl','Bear','Otter','Deer','Hedgehog','Toad king'] },
  { id: 'arcade', name: 'Arcade rivals', url: '/portraits/arcade.png', labels: ['Blaze','Volt','Bass','Nova','Dash','Vega','Jet','Echo','Spike','Sunny','Frost','Groove'] },
  { id: 'feast', name: 'Breakfast club', url: '/portraits/feast.png', labels: ['Toast','Egg','Coffee','Croissant','Strawberry','Pancakes','Avocado','Cinnamon bun','Milk','Doughnut','Pear','Waffle'] },
  { id: 'tide', name: 'Paper ocean', url: '/portraits/tide.png', labels: ['Pufferfish','Jellyfish','Seal','Manta ray','Turtle','Orca','Hermit crab','Seahorse','Whale shark','Clownfish','Squid','Narwhal'] },
  { id: 'mecha', name: 'Mecha garage', url: '/portraits/mecha.png', labels: ['Falcon','Forklift','Hornet','Orbit','Shadow','Scout','Cobalt','Cyclops','Kraken','Halo','Hauler','Violet'] },
  { id: 'ink', name: 'Midnight ink', url: '/portraits/ink.png', labels: ['Raven','Dragon','Cat','Wolf','Bat','Jackalope','Moth','Owl','Serpent','Unicorn','Goat','Phoenix'] },
  { id: 'bloom', name: 'Garden party', url: '/portraits/bloom.png', labels: ['Daisy','Cherries','Monstera','Tulip','Cactus','Sunflower','Radish','Pansy','Ladybird','Snail','Bee','Butterfly'] },
  { id: 'relics', name: 'Fantasy guild', url: '/portraits/relics.png', labels: ['Knight','Elf','Wizard','Dwarf','Warrior','Rogue','Queen','Orc','Ice witch','Pirate','Alchemist','Paladin'] },
];

const setKey = (scope: string, uid: string) => 'lens.portraitSet.v1.' + JSON.stringify([scope, uid]);
export function readSet(scope: string, uid: string) {
  try {
    const id = localStorage.getItem(setKey(scope,uid));
    return portraitSets.find(set => set.id === id)?.id ?? 'pixel';
  } catch { return 'pixel'; }
}
export function hasLocalFace(scope: string, uid: string) {
  try { return !!readPhoto(scope,uid) || !!localStorage.getItem(setKey(scope,uid)); }
  catch { return false; }
}
export function writeSet(scope: string, uid: string, id: string, explicit = false) {
  if (id === 'pixel' && !explicit) localStorage.removeItem(setKey(scope,uid));
  else localStorage.setItem(setKey(scope,uid), id);
}

export function playStats(player: ProfileInventoryItem | undefined, library: LibraryItem[]) {
  const games = (player?.playtime ?? []).map(row => {
    const path = row.id.replace(/^(?:sdmc:|fat:|sd:)?\/*/i, '').toLowerCase();
    const id = titleId(row.id);
    const matches = library.filter(item => item.id === id || item.path.toLowerCase() === path ||
      (item.platform === 'NDS' && item.code && item.code.toLowerCase() === path));
    const game = matches.length === 1 ? matches[0] : undefined;
    const label = game?.name ?? row.id.split('/').pop() ?? row.id;
    return { ...row, game, label };
  }).sort((a,b) => b.playMinutes - a.playMinutes || b.playCount - a.playCount || a.label.localeCompare(b.label));
  return {
    games,
    minutes: games.reduce((sum, r) => sum + r.playMinutes, 0),
    launches: player?.minutes_only ? null : games.reduce((sum,r) => sum + r.playCount, 0),
  };
}
export function duration(minutes: number) {
  return minutes < 60 ? minutes + 'm' : Math.floor(minutes / 60) + 'h' + (minutes % 60 ? ' ' + minutes % 60 + 'm' : '');
}
