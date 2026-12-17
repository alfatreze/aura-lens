export type Snapshot={
  version:string; channel:string; revision:string; aura_source_revision:string|null; os:string; arch:string;
  session: {operation:string;result:string;elapsed_ms:number}[]|null;
  card: {target:string;files:string[];aura:Events;bridge:Events}|null;
};
type Events={status:string;warnings:number;errors:number;recent:string[]};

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
    cart:flag(128)?'loader':flag(32)?'root':'unavailable',
    distinct:flag(256),stable:flag(512)};
}

export function probeAdvice(p:NonNullable<ReturnType<typeof decodeProbe>>){
  if(p.distinct)return 'Both cards returned different boot files on two reads. This confirms read access for this launch path only.';
  if(p.mode==='NTR')return 'Running in DS mode. Console SD access needs DSi mode. Try the bridge on your 3DS.';
  if(p.driver==='Unknown')return 'No Slot-1 driver detected. Try opening AuraProbe.nds from the flashcart.';
  if(p.console!=='firmware')return 'Couldn’t verify boot.firm on the console SD. Check which card was inserted.';
  if(p.cart!=='loader')return 'Couldn’t read a Pico loader. Check the flashcart setup in Lens.';
  return 'The two sources could not be distinguished reliably. Keep saves separate.';
}
