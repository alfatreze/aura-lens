import {hasLocalFace, portraitSets, readPhoto, readSet} from './players';

export type Portrait = {set: number; pixels: string};
const edge = 32, count = edge * edge;
function validate(set: number, valid: boolean) {
  if (!valid || (set !== 255 && !portraitSets[set])) throw new Error('Invalid player picture.');
}

// Both handhelds use opaque, little-endian RGB555 with red in the low bits.
export function encodePixels(rgba: Uint8ClampedArray, set: number): Portrait {
  validate(set, rgba.length === count * 4);
  const bytes = new Uint8Array(count * 2);
  const view = new DataView(bytes.buffer);
  for (let i=0; i<count; i++) {
    const n = i*4;
    view.setUint16(i*2, 0x8000 | (rgba[n]>>3) | ((rgba[n+1]>>3)<<5) | ((rgba[n+2]>>3)<<10), true);
  }
  return {set, pixels: btoa(String.fromCharCode(...bytes))};
}

export function decodePixels({set,pixels}: Portrait) {
  validate(set, pixels.length === 2732);
  const raw = atob(pixels);
  validate(set, raw.length === count*2);
  const rgba = new Uint8ClampedArray(count*4);
  for (let i=0; i<count; i++) {
    const bits = raw.charCodeAt(2*i) | (raw.charCodeAt(2*i+1)<<8);
    validate(set, !!(bits & 0x8000));
    for (let c=0; c<3; c++) rgba[i*4+c] = ((bits>>(5*c))&31)*255/31;
    rgba[i*4+3]=255;
  }
  return rgba;
}

function surface() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = edge;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Could not prepare this picture.');
  return ctx;
}
export function cardFace(p?: Portrait|null) {
  let photo = '';
  if (p?.set === 255 && typeof document !== 'undefined') {
    const ctx = surface(), image = ctx.createImageData(edge,edge);
    image.data.set(decodePixels(p));
    ctx.putImageData(image,0,0);
    photo = ctx.canvas.toDataURL('image/jpeg',0.94);
  }
  return {set: portraitSets[p?.set ?? 0]?.id ?? 'pixel', photo};
}
export function face(scope: string, uid: string, p?: Portrait|null) {
  return hasLocalFace(scope,uid) ? {set:readSet(scope,uid),photo:readPhoto(scope,uid)} : cardFace(p);
}

export async function preparePicture(scope: string, player: {uid:string;avatar:number;portrait?:Portrait|null}, consent: boolean) {
  if (!consent) return null;
  if (player.portrait && !hasLocalFace(scope,player.uid)) {
    decodePixels(player.portrait);
    return player.portrait;
  }
  const {set,photo} = face(scope,player.uid);
  const index = portraitSets.findIndex(s=>s.id===set);
  const slot = player.avatar;
  validate(index, Number.isInteger(slot) && slot>=0 && slot<12 && photo.length < 256*1024);
  const img = new Image();
  img.src = photo || portraitSets[index].url;
  await img.decode();
  const ctx = surface();
  ctx.fillStyle = '#fff';
  ctx.fillRect(0,0,edge,edge);
  const w = img.naturalWidth/(photo?1:4), h = img.naturalHeight/(photo?1:3);
  ctx.drawImage(img,photo?0:slot%4*w,photo?0:Math.floor(slot/4)*h,w,h,0,0,edge,edge);
  return encodePixels(ctx.getImageData(0,0,edge,edge).data, photo?255:index);
}
