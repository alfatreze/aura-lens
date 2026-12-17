import {isDsFlashcartTarget,type CardReport,type SwitcherStatus,type VolumeInfo} from './types';
import {isStorageVolume} from './workbench';

// Reuse only a confirmed FTPD address during this app session. Never auto-connect.
export const ftpSession={host:''};
export type Scan={
  apps:string[];luma:boolean;rosalina:string|null;payloads:string[];
  bootstrap:boolean;nds_combo:string|null;lite:boolean;enhanced:boolean;
  quick:[string,number,boolean][];warnings:string[];
};
type Keys=[keys:string,action:string,context?:string];
export type Shortcut={keys:string;action:string;context:string;tool:string;configured:boolean};
export type Guide={rows:Shortcut[];unknown:string[];warnings:string[]};
export function sources(volumes:VolumeInfo[],report?:CardReport){
  const cards=volumes.filter(v=>!isStorageVolume(v) && (v.detected_target==='nintendo_3ds'||isDsFlashcartTarget(v.detected_target)))
    .map(v=>({path:v.path,name:v.name,target:v.detected_target}));
  if(report){
    const path=report.card_path;
    return [{path,name:volumes.find(v=>v.path===path)?.name||path.split('/').pop()||'Card',target:report.target},...cards.filter(v=>v.path!==path)];
  }
  return cards;
}

const bits=['A','B','Select','Start','Right','Left','Up','Down','R','L','X','Y'];
const order=[9,8,6,7,5,4,0,1,10,11,3,2];
export function dsCombo(mask:number){
  return Number.isInteger(mask)&&mask>0&&mask<=0xfff?order.filter(n=>mask&(1<<n)).map(n=>bits[n]).join('+'):'';
}
function combo(text:string){
  const names=[...bits,'ZL','ZR','Touch','CStickUp','CStickDown','CStickLeft','CStickRight','CPadUp','CPadDown','CPadLeft','CPadRight'];
  const keys=text.split('+').map(k=>names.find(n=>n.toLowerCase()===k.trim().toLowerCase()));
  return keys.every(Boolean)&&new Set(keys).size===keys.length?keys.join('+'):'';
}
const appKeys:Record<string,Keys[]>={
  'GodMode9':[['Home','Open the action menu'],['R+L','Capture a screenshot'],['R+Left','Previous pane'],['R+Right','Next pane'],['R+Down','Refresh files'],['Start','Reboot the console'],['R+Start','Power off']],
  'Aura':[['Y','Open game details'],['X','Toggle favourite'],['L','Change filter'],['R','Change theme'],['Select','Change layout'],['Start','Open Display Studio'],['L+R+Select','Toggle Guest Lock','Hold L and R, then press Select'],['L+R+B','Exit Aura','From the home grid'],['ZL','Change filter','New 3DS family'],['ZR','Change layout','New 3DS family'],['L','Previous page','Game Notes or Display Studio'],['R','Next page','Game Notes or Display Studio']],
  'Aura Lite':[['L+Select','Search games'],['L+X','Open game notes'],['L+A','Open activity log'],['L+Y','Change brightness'],['L+Up','Decrease grid zoom'],['L+Down','Increase grid zoom'],['R+X','Pick a random game'],['R+Y','Shuffle theme'],['L+R','Next music track','Release both buttons'],['L','Previous letter'],['R','Next letter'],['Y','Game options'],['X','Toggle favourite'],['Select','Change layout'],['Start','Display settings'],['L+R+Start','Toggle Kiosk Lock','Hold L and R, then press Start']],
  'Lumen':[['A','Launch the selected menu'],['Y','Try this menu once'],['X','Make this menu the default'],['Start','Show or hide details'],['L','Show or hide details'],['R','Show or hide details'],['Select','Change loader pack','Shows details if no packs are present'],['B','Close details or start the default menu']],
  'Checkpoint':[['A','Choose a title'],['L','Back up save','Choose New to keep previous backups'],['R','Restore selected backup','Replaces current progress after confirmation'],['B','Return to the title list']],
  'Anemone3DS':[['R','Open the QR scanner'],['Start','Finish and exit','Before returning to HOME']],
  'FTPD':[['Y','Toggle menu','Pro interface'],['Y+L','Focus previous window','Pro interface'],['Y+R','Focus next window','Pro interface'],['Y+D-pad','Resize window','Pro interface'],['X','Edit text','Pro interface'],['B','Close or cancel','Pro interface']],
  'Universal-Updater':[['A','Open download options','With an app highlighted'],['Touch','Search the catalog','Magnifying glass on the lower screen']],
  'FBI':[['A','Open a folder or show actions'],['B','Go back or cancel'],['Start','Exit FBI','From the main menu']],
  'Homebrew Launcher':[['Select','Star or unstar an app','In 3ds-hbmenu'],['Y','Start the 3dslink network loader','In 3ds-hbmenu'],['A','Launch selected app'],['B','Go up one folder']],
  'GameYob':[['R','Open emulator menu','During a game'],['Touch','Open emulator menu','During a game'],['L','Previous submenu'],['R','Next submenu','Inside the menu']],
  'CitrAGB':[['X','Return to the main menu','Classic build']],
  'Yeti3DS':[['A','Fire']],
  'TWiLight Menu++':[['Select','Open settings','Hold while starting TWiLight Menu++'],['B','Launch the last game','Hold while starting TWiLight Menu++'],['Y','Open game settings'],['X','Open cheats','Inside game settings'],['Select+X','Set default folder','DSi, 3DS, Saturn or Launcher theme'],['Select+Up','Switch between SD and flashcart','DSi, Saturn or Launcher theme. Release Select.']],
};
const normal=(s:string)=>s.toLowerCase().replace(/[^a-z0-9]/g,'');
const aliases=new Map(Object.keys(appKeys).map(name=>[normal(name),name]));
aliases.set('3dshbmenu','Homebrew Launcher');
aliases.set('ftpdpro','FTPD');
export function guide(scan:Scan,sw?:SwitcherStatus):Guide{
  const rows:Shortcut[]=[],warnings=[...scan.warnings];
  const apps=new Set<string>();
  const add=(tool:string,keys:string,action:string,context='',configured=false)=>rows.push({tool,keys,action,context,configured});
  for(const name of scan.apps){
    if(name==='boot.3dsx')continue;
    apps.add(aliases.get(normal(name))||name);
  }
  if(scan.apps.includes('boot.3dsx')&&!apps.has('Homebrew Launcher'))apps.add('boot.3dsx');
  if(scan.luma){
    add('Luma3DS','Select','Open Luma3DS settings','Hold while powering on');
    if(scan.payloads.length){
      const label=(s:string)=>s.replace(/\.firm$/i,'').replace(/^(?:[abxyrl]|up|down|left|right)_/i,'');
      add('Luma3DS','Start',scan.payloads.length===1?'Start '+label(scan.payloads[0]):'Choose a startup tool','Hold while powering on',true);
      for(const file of scan.payloads){
        const key=/^([abxyrl]|up|down|left|right)_/i.exec(file)?.[1];
        if(key)add('Luma3DS',combo(key),'Start '+label(file),'Hold while powering on',true);
        if(/^godmode9(?:$|[ ._-])/i.test(label(file)))apps.add('GodMode9');
        else apps.add(label(file));
      }
    }
    const keys=combo(scan.rosalina??'L+Down+Select');
    if(keys)add('Luma3DS',keys,'Open Rosalina','On HOME or in 3DS software',scan.rosalina!==null);
    else warnings.push('Rosalina has an unrecognized or disabled button combination.');
  }
  if(scan.bootstrap){
    const value=scan.nds_combo;
    const keys=value===null?'L+Down+Select':/^(?:0x)?[0-9a-f]{1,4}$/i.test(value)?dsCombo(parseInt(value,16)):'';
    if(keys)add('nds-bootstrap',keys,'Open the in-game menu','DS games only. Per-game overrides can apply.',value!==null);
    else warnings.push('Check the in-game menu shortcut in nds-bootstrap settings.');
    add('nds-bootstrap','L+R+Down+B','Return to loader','Hold 2 seconds. Save first. Unavailable in B4DS.');
    add('nds-bootstrap','L+R+Start+Select','Restart game','Hold 2 seconds. Save first. Unavailable in B4DS.');
  }
  if(scan.lite)apps.add('Aura Lite');
  if(sw?.switcher_installed){
    if(sw.warnings.some(w=>w.includes('unreadable')))warnings.push('Lumen settings are unreadable. Check Startup for details.');
    apps.add('Lumen');
    const used=new Set<string>();
    for(const {entry,file_exists} of sw.shells){
      if(!entry.enabled||!file_exists)continue;
      apps.add(entry.family==='aura_lite'||entry.family==='sakura_infinite'?'Aura Lite':entry.family==='twilight_menu'?'TWiLight Menu++':entry.name);
      if(entry.hotkey==='none')continue;
      if(used.has(entry.hotkey)){warnings.push('More than one menu uses '+entry.hotkey+'. Check Startup.');continue}
      used.add(entry.hotkey);
      add('Lumen',combo(entry.hotkey),'Start '+entry.name,'Hold as the flashcart starts',true);
    }
    const menu=sw.config.menu_hotkey;
    if(menu!=='none'&&!used.has(menu))add('Lumen',combo(menu),'Open the menu picker','Hold as the flashcart starts',true);
    if(menu!=='X'&&!used.has('X'))add('Lumen','X','Open the menu picker','Hold as the flashcart starts');
    add('Lumen','Touch','Open the menu picker','Touch the screen as the flashcart starts');
    if(apps.has('Aura Lite'))add('Aura Lite','L+R+Select','Return to Lumen','From the Aura Lite library');
  }
  if(apps.has('Aura Lite')&&scan.enhanced){
    for(const [name,mask,active] of scan.quick){
      const keys=dsCombo(mask);
      if(keys)add('Aura Lite',keys,'Quick return · '+name,(active?'Active player · ':'')+'In supported DS games. Save first.',name!=='Default player');
    }
  }
  const unknown:string[]=[];
  for(const name of [...apps].sort()){
    if(!Object.hasOwn(appKeys,name)){unknown.push(name);continue}
    for(const [keys,action,context] of appKeys[name])add(name,keys,action,context);
  }
  return {rows,unknown,warnings};
}
export function matches(row:Shortcut,query:string){
  const text=[row.tool,row.keys,row.action,row.context].join(' ').toLowerCase();
  const keys=row.keys.toLowerCase().split('+');
  if(query.includes('+'))return query.toLowerCase().split('+').every(key=>!key.trim()||keys.includes(key.trim()));
  return query.toLowerCase().split(/[ +]+/).every(t=>/^[ablrxy]$/.test(t)?keys.includes(t):text.includes(t));
}
