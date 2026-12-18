import type { CardInventory, CardReport } from './types';
import { displayItems } from './library';

export interface Listing {
  hardware?:string;dsi_only?:boolean;requirements?:Record<string,string>;screenshots?:string[];banner?:string;
  slug:string; title:string; author:string; description:string; icon:string;
  systems:string[]; categories:string[]; ids:number[]; version:string; repo:string; files:string[]; page:string;
}
export interface Release {
  compatibility?:{rule:'3ds'|'new'|'old'|'ds'|'dsi';signed_match:boolean}|null;
  token:string; path:string; version:string; sha:string; published_hash:boolean; recovery?:boolean; available_bytes?:number|null;
  size:number; same:boolean; replacing:boolean; repo:string;
}
export const essentials = [
  ['checkpoint','Checkpoint','Back up or restore game saves, including saves on a DS cartridge.'],
  ['ftpd','FTPD','Browse the SD with an FTP client on a trusted network. FTP transfers are unencrypted.'],
  ['universal-updater','Universal-Updater','Find and update homebrew directly on your 3DS over Wi-Fi.'],
  ['anemone3ds','Anemone3DS','Change the HOME Menu theme, badges and startup images.'],
  ['fbi-nh','FBI','Install trusted .cia packages from your SD card onto the HOME Menu.'],
  ['homebrew_launcher_dummy','Homebrew Launcher','Browse .3dsx apps with 3ds-hbmenu. The HOME Menu shortcut opens it.'],
];
export const categories:Record<string,string> = {utility:'Utilities',app:'Apps',game:'Games',emulator:'Emulators',media:'Media','save-tool':'Save tools',plugin:'Plugins'};
const systemOf = (file:string) => file.endsWith('.nds')?'DS':'3DS';
export type Presence={id:string;installed:number[];files:string[];menu:boolean;observed_model?:'old3ds'|'new3ds'|'unknown'};
// Only a paired receiver reports live hardware. A log on the card can be stale.
export function targetModel(wireless:boolean,detected:string,declared:string,observed?:Presence['observed_model']){
  if(wireless)return observed==='old3ds'||observed==='new3ds'?observed:'unknown';
  return detected==='unknown'?declared:detected;
}
export const requirement=(a:Listing,f:string)=>a.requirements?.[f]||(f.endsWith('.nds')?(a.dsi_only?'dsi':'ds'):a.hardware??'3ds');
export function compatible(rule:string,model:string){
  return rule==='ds'||(rule==='3ds'||rule==='dsi')&&model!=='ds'||rule==='new'&&model==='new3ds'||rule==='old'&&model==='old3ds';
}
export const platformName=(rule:string)=>rule==='new'?'New 3DS only':rule==='old'?'Original 3DS only':rule==='dsi'?'DSi mode required':rule==='ds'?'DS':'3DS';
export function matchesPlatform(rule:string,platform:string,model:string){
  if(!platform)return true;
  if(platform==='compatible')return compatible(rule,model);
  if(platform==='3ds')return ['3ds','old','new'].includes(rule);
  return rule===(platform==='new3ds'?'new':platform==='old3ds'?'old':platform);
}

// Stay within the user's platform filter even when another build is already
// installed. An incompatible choice stays visible with installation blocked.
export function preferredBuild(app:CommunityApp,model:string,platform:string){
  const files=app.files.filter(f=>matchesPlatform(requirement(app,f),platform,model));
  const available=files.filter(f=>compatible(requirement(app,f),model));
  const ext=app.home?'.cia':model==='ds'?'.nds':'.3dsx';
  return available.find(f=>app.copies.some(p=>p.toLowerCase().endsWith('/'+f.toLowerCase())))||
    available.find(f=>f.toLowerCase()===app.title.toLowerCase()+ext)||
    available.find(f=>f.endsWith(ext))||available[0]||files[0]||'';
}

export function community(rows:Listing[],report:Pick<CardReport,'target'|'installed_modern_titles'>,inventory:CardInventory|null,presence:Presence|null=null) {
  const consoleSD=report.target==='nintendo_3ds';
  const installed=new Set(presence?.installed??Object.keys(inventory?.installed_paths??{}).map(id=>Number.parseInt(id,16)));
  const items=displayItems(inventory);
  const local=items.filter(i=>i.kind==='app' && !/^(_aura\/|3ds\/aura(?:\/|\.|$))/i.test(i.path));
  const matched=new Set<string>();
  const entries = new Map(rows.map(r=>[r.slug,r]));
  if(consoleSD) for(const [slug,title,description] of essentials) {
    if(!entries.has(slug))entries.set(slug,{slug,title,description,systems:['3DS'],files:[],ids:[],categories:['utility'],author:'',repo:'',version:'',icon:'',page:''});
  }
  const menu=entries.get('3ds-hbmenu');
  entries.delete('3ds-hbmenu');
  const visible = [...entries.values()].filter(r=>consoleSD||r.systems.includes('DS'));
  const names=new Map<string,number>();
  for(const entry of visible)for(const f of entry.files)names.set(f.toLowerCase(),1+(names.get(f.toLowerCase())??0));
  const apps=visible.map(entry=>{
    const key=consoleSD?essentials.findIndex(([slug])=>slug===entry.slug):-1;
    const [,title,description]=essentials[key]??['',entry.title,entry.description];
    const files=entry.files.filter(f=>entry.systems.includes(systemOf(f)) && (consoleSD||systemOf(f)==='DS'));
    const home=consoleSD && (((!presence || !entry.ids.length) && key>=0 && report.installed_modern_titles.includes(title)) || entry.ids.some(id=>installed.has(id*256)));
    const homeIcon=items.find(i=>i.kind==='installed' && i.icon && (i.name===title || entry.ids.some(id=>Number.parseInt(i.id.slice(-8),16)===id*256)))?.icon;
    const paths=local.filter(i=>{
      const exe=inventory?.media?.[i.path]?.executable||i.path;
      const filename=exe.split('/').pop()!.toLowerCase();
      return files.some(f=>f.toLowerCase()===filename && names.get(filename)===1 &&
        /^(3ds|homebrew)\//i.test(exe)) || (key>=0 && i.name.toLowerCase()===title.toLowerCase() && i.format==='.3dsx');
    });
    for(const i of paths)matched.add(i.path);
    const copies=Array.from(new Set([...paths.map(i=>inventory?.media?.[i.path]?.executable||i.path),...(presence?.files??[]).filter(p=>files.some(f=>!f.endsWith('.cia')&&names.get(f.toLowerCase())===1&&p.toLowerCase().endsWith('/'+f.toLowerCase())))]));
    const installers=(presence?.files??[]).filter(p=>files.some(f=>f.endsWith('.cia')&&([entry.slug+'-'+f,...(names.get(f.toLowerCase())===1?[f]:[])].some(n=>p.toLowerCase().endsWith('/'+n.toLowerCase())))));
    const launcher=entry.slug==='homebrew_launcher_dummy';
    const boot=launcher&&!!presence?.menu;
    const hardware=entry.hardware||'3ds';
    // A project may advertise more systems than its downloadable builds.
    // Only fall back to project-level labels for manual releases.
    const rules=Array.from(new Set(files.length?files.map(f=>requirement(entry,f)):
      entry.systems.filter(s=>consoleSD||s==='DS').map(s=>s==='DS'?(entry.dsi_only?'dsi':'ds'):hardware)));
    return {...entry,files,key,title,description,home,copies,installers,boot,menu:launcher?menu:undefined,rules,
      searchExtra:launcher?'3ds-hbmenu homebrew launcher wrapper boot.3dsx':'',icon:homeIcon||paths.find(i=>i.icon)?.icon||entry.icon,local:home||!!copies.length||boot};
  });
  for(const i of local) {
    if(matched.has(i.path)||i.format==='App folder')continue;
    const exe=inventory?.media?.[i.path]?.executable||i.path;
    if(consoleSD&&exe.toLowerCase()==='boot.3dsx')continue;
    apps.push({installers:[],menu:undefined,boot:false,rules:[i.format==='.nds'?'ds':'3ds'],searchExtra:'',slug:'local-'+i.path,title:i.name,description:'No unique release match. Check the original project before replacing this file.',
      author:'',systems:[i.format==='.nds'?'DS':'3DS'],icon:i.icon||'',repo:'',version:'',page:'',categories:[],ids:[],files:[],key:-1,home:false,
      copies:[inventory?.media?.[i.path]?.executable||i.path],local:true});
  }
  return apps.sort((a,b)=>(a.key<0?100:a.key)-(b.key<0?100:b.key)||a.title.localeCompare(b.title));
}
export type CommunityApp=ReturnType<typeof community>[number];
