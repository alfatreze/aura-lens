import type { CardInventory, CardReport } from './types';
import { displayItems } from './library';

export interface Listing {
  slug:string; title:string; author:string; description:string; icon:string;
  systems:string[]; categories:string[]; ids:number[]; version:string; repo:string; files:string[]; page:string;
}
export interface Release {
  token:string; path:string; version:string; sha:string; published_hash:boolean;
  size:number; same:boolean; replacing:boolean; repo:string;
}
export const essentials = [
  ['checkpoint','Checkpoint','Back up or restore game saves, including saves on a DS cartridge.'],
  ['ftpd','FTPD','Let Air Sync read saves over Wi-Fi while this app is open on your 3DS.'],
  ['universal-updater','Universal-Updater','Find and update homebrew directly on your 3DS over Wi-Fi.'],
  ['anemone3ds','Anemone3DS','Change the HOME Menu theme, badges and startup images.'],
  ['fbi-nh','FBI','Install trusted .cia packages from your SD card onto the HOME Menu.'],
  ['homebrew_launcher_dummy','Homebrew Launcher','Open .3dsx apps from the card without installing each one on the HOME Menu.'],
];
export const categories:Record<string,string> = {utility:'Utilities',app:'Apps',game:'Games',emulator:'Emulators',media:'Media','save-tool':'Save tools',plugin:'Plugins'};
const systemOf = (file:string) => file.endsWith('.nds')?'DS':'3DS';
export function community(rows:Listing[],report:CardReport,inventory:CardInventory|null) {
  const consoleSD=report.target==='nintendo_3ds';
  const installed=new Set(Object.keys(inventory?.installed_paths??{}).map(id=>Number.parseInt(id,16)));
  const items=displayItems(inventory);
  const local=items.filter(i=>i.kind==='app' && !/^(_aura\/|3ds\/aura(?:\/|\.|$))/i.test(i.path));
  const matched=new Set<string>();
  const entries = new Map(rows.map(r=>[r.slug,r]));
  if(consoleSD) for(const [slug,title,description] of essentials) {
    if(!entries.has(slug))entries.set(slug,{slug,title,description,systems:['3DS'],files:[],ids:[],categories:['utility'],author:'',repo:'',version:'',icon:'',page:''});
  }
  const visible = [...entries.values()].filter(r=>consoleSD||r.systems.includes('DS'));
  const names=new Map<string,number>();
  for(const entry of visible)for(const f of entry.files)names.set(f.toLowerCase(),1+(names.get(f.toLowerCase())??0));
  const apps=visible.map(entry=>{
    const key=consoleSD?essentials.findIndex(([slug])=>slug===entry.slug):-1;
    const [,title,description]=essentials[key]??['',entry.title,entry.description];
    const files=entry.files.filter(f=>entry.systems.includes(systemOf(f)) && (consoleSD||systemOf(f)==='DS'));
    const home=consoleSD && ((key>=0 && report.installed_modern_titles.includes(title)) || entry.ids.some(id=>installed.has(id*256)));
    const homeIcon=items.find(i=>i.kind==='installed' && i.icon && (i.name===title || entry.ids.some(id=>Number.parseInt(i.id.slice(-8),16)===id*256)))?.icon;
    const paths=local.filter(i=>{
      const exe=inventory?.media?.[i.path]?.executable||i.path;
      const filename=exe.split('/').pop()!.toLowerCase();
      return files.some(f=>f.toLowerCase()===filename && names.get(filename)===1 &&
        /^(3ds|homebrew)\//i.test(exe)) || (key>=0 && i.name.toLowerCase()===title.toLowerCase() && i.format==='.3dsx');
    });
    for(const i of paths)matched.add(i.path);
    const copies=paths.map(i=>inventory?.media?.[i.path]?.executable||i.path);
    return {...entry,files,key,title,description,home,copies,icon:homeIcon||paths.find(i=>i.icon)?.icon||entry.icon,local:home||!!copies.length};
  });
  for(const i of local) {
    if(matched.has(i.path)||i.format==='App folder')continue;
    apps.push({slug:'local-'+i.path,title:i.name,description:'No unique release match. Check the original project before replacing this file.',
      author:'',systems:[i.format==='.nds'?'DS':'3DS'],icon:i.icon||'',repo:'',version:'',page:'',categories:[],ids:[],files:[],key:-1,home:false,
      copies:[inventory?.media?.[i.path]?.executable||i.path],local:true});
  }
  return apps.sort((a,b)=>(a.key<0?100:a.key)-(b.key<0?100:b.key)||a.title.localeCompare(b.title));
}
export type CommunityApp=ReturnType<typeof community>[number];
