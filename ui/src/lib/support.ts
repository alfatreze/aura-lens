export type Snapshot={
  version:string; channel:string; revision:string; aura_source_revision:string|null; os:string; arch:string;
  session: {operation:string;target_kind:string;result:string;elapsed_ms:number}[]|null;
  card: {target:string;files:string[];aura:Events;bridge:Events}|null;
};
type Events={status:string;boot:string|null;warnings:number;errors:number;recent:string[]};

// Keep the short transcription code compatible with ds-probe/source/probe.hpp.
export function decodeProbe(input:string) {
  const match=/^D1-?([0-3][0-9A-F]{2})-?([0-9A-F]{2})$/.exec(input.trim().toUpperCase());
  if(!match)return null;
  const bits=parseInt(match[1],16);
  let crc=0xd1;
  for(const byte of [bits>>8,bits&255]){
    crc^=byte;
    for(let i=0;i<8;i++)crc=((crc<<1)^((crc&128)?7:0))&255;
  }
  if(crc!==parseInt(match[2],16))return null;
  const flag=(mask:number)=>!!(bits&mask);
  if((flag(8)&&!flag(4))||(flag(16)&&!flag(2))||(flag(64)&&!flag(16))||
    (flag(128)&&!flag(32))||(flag(256)&&(bits&0x2f6)!==0x2f6))return null;
  return {code:'D1-'+match[1]+'-'+match[2],source:flag(1)?'bridge':'standalone',
    mode:flag(2)?'TWL':'NTR',driver:flag(8)?'DSpico':flag(4)?'Other':'Unknown',
    console:flag(64)?'firmware':flag(16)?'root':'unavailable',
    cart:flag(256)?'loader':flag(128)?'boot':flag(32)?'root':'unavailable',
    distinct:flag(256),stable:flag(512)};
}

export function probeAdvice(p:NonNullable<ReturnType<typeof decodeProbe>>){
  if(p.distinct)return 'Both cards returned different boot files on two reads. This confirms read access for this launch path only.';
  if(p.mode==='NTR')return 'Running in DS mode. Console SD access needs DSi mode. Try the bridge on your 3DS.';
  if(p.driver==='Unknown')return 'No Slot-1 driver detected. Try opening AuraProbe.nds from the flashcart.';
  if(p.console!=='firmware')return 'Couldn’t verify boot.firm on the console SD. Check which card was inserted.';
  if(p.cart==='boot')return 'A boot file was found. The probe could not confirm a separate Pico loader. Keep saves separate.';
  if(p.cart!=='loader')return 'Couldn’t read a Pico loader. Check the flashcart setup in Lens.';
  return 'The two sources could not be distinguished reliably. Keep saves separate.';
}

// A hint only. People can edit the exact text that goes into their local preview.
export function mayContainPrivateDetails(text:string):boolean {
  // Detect both an Aura session key (possibly grouped) and a private
  // invitation. Online reports omit notes, local exports preserve them.
  if (/\b[a-f\d]{64}\b|\b[A-Z0-9]{5}(?:[ -]?[A-Z0-9]{5}){3}[ -]?[A-Z0-9]{6}\b/i.test(text)) return true;
  return /(?:\/(?:Users|home|Volumes|private|var)\/|\b[a-z]:[\\/]|\b(?:\d{1,3}\.){3}\d{1,3}\b|\b\d{3}[ -]?\d{3}\b|\b(?:pin|password|pairing code|passcode|token)\s*[:=]?\s*\S{3,}|\b[^\s@]+@[^\s@]+\.[^\s@]+\b)/i.test(text);
}

export function dualRoute(results:ReturnType<typeof decodeProbe>[]) {
  const valid=results.filter(r=>r!==null);
  if(valid.length<2)return '';
  if(valid[0].source===valid[1].source)return 'Both codes came from the same launch path. Run the other test to compare.';
  const reads=valid.filter(r=>r.distinct&&r.stable&&r.driver==='DSpico'&&r.mode==='TWL');
  if(!reads.length)return 'Neither test verified two separate cards through DSpico. Use a Mac reader for the flashcart and Air Sync or a second reader for the console.';
  const route=reads.length===2?'either test':reads[0].source==='bridge'?'the console bridge':'AuraProbe on the flashcart';
  return 'Dual read available through '+route+'. Press A on that test screen to compare games and main saves. To sync a player, connect the flashcart to Lens and open Sync profiles.';
}
