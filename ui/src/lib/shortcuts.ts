import {isDsFlashcartTarget,type CardReport,type SwitcherStatus,type VolumeInfo} from './types';
import {isStorageVolume} from './workbench';

// Reuse only a confirmed FTPD address during this app session. Never auto-connect.
export const ftpSession={host:''};
export type Scan={
  console:boolean;twilight:boolean;luma:boolean;rosalina:string|null;payloads:string[];
  bootstrap:boolean;nds_combo:string|null;lite:boolean;enhanced:boolean;
  quick:[string,number,boolean][];warnings:string[];
};
export const stages = ['At power-on', 'After startup', 'Launching DS software', 'Starting the flashcart', 'In a DS game'] as const;
export type Stage = typeof stages[number];
export type Shortcut = {
  stage:Stage; keys:string; action:string; instruction:string;
  origin:string; alternative?:string; hold?:boolean;
};
export type Guide={rows:Shortcut[];warnings:string[]};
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
export const standardConsole:Scan={
  console:true, twilight:false, luma:false, payloads:[], rosalina:null,
  bootstrap:false, nds_combo:null, lite:false, enhanced:false, quick:[], warnings:[]
};

export function describe(keys:string){
  return keys.split('+').map(k=>k.replace(/^CPad/,'Circle Pad ').replace(/^CStick/,'C Stick ')).join(' + ');
}

export function guide(scan:Scan,sw?:SwitcherStatus):Guide{
  const rows:Shortcut[]=[],warnings=[...scan.warnings];
  const [boot,home,dsLaunch,cart,game]=stages;
  function add(stage:Stage,keys:string,action:string,instruction:string,origin:string,alternative?:string){
    rows.push({stage,keys,action,instruction,origin,alternative,hold:stage===boot||stage===dsLaunch||stage===cart||/for (two|three) seconds/i.test(instruction)});
  }
  function power(keys:string,action:string,until:string,origin='Nintendo 3DS'){
    add(boot,keys,action,`With the console off, hold ${describe(keys)} and tap Power. ${until}`,origin);
  }
  if(scan.console){
    if(scan.luma){
      const label=(s:string)=>s.replace(/\.firm$/i,'').replace(/^(?:[abxyrl]|up|down|left|right)_/i,'');
      const files=scan.payloads;
      if(files.length===1){
        power('Start','Open '+label(files[0]),'Release Start when '+label(files[0])+' appears.','Luma3DS');
      }else if(files.length>1){
        const names=files.map(label);
        const first=names.find(n=>/^godmode9/i.test(n));
        power('Start','Choose a startup tool','Release Start at the Luma3DS menu. Select '+(first||'a tool')+' with the D-pad and press A.','Luma3DS · '+names.join(', '));
      }
      power('Select','Open Luma3DS settings','Release Select when the configuration screen appears.','Luma3DS');
      const used=new Set<string>();
      for(const file of files){
        const key=/^([abxyrl]|up|down|left|right)_/i.exec(file)?.[1];
        if(!key)continue;
        const button=combo(key);
        if(used.has(button))continue;
        used.add(button);
        if(files.filter(f=>f.toLowerCase().startsWith(key.toLowerCase()+'_')).length>1){
          warnings.push('Several startup files use '+button+'. Hold Start at power-on and choose a tool instead.');
        }else power(button,'Open '+label(file),'Release '+button+' when the tool opens.','Luma3DS · '+file);
      }
      const keys=combo(scan.rosalina??'L+Down+Select');
      if(keys)add(home,keys,'Open Rosalina',`On HOME or in a 3DS game, press ${describe(keys)} together. Use the D-pad for directions. This menu is unavailable in DS mode.`,scan.rosalina===null?'Luma3DS default':'Luma3DS · On card');
      else warnings.push('Check the Rosalina button combination in Luma3DS. Lens could not read an active shortcut.');
    }
    power('L+R+X','Calibrate the touch screen','Keep holding until touch calibration starts.');
    power('L+R+Y','Calibrate the Circle Pad','Keep holding until Circle Pad calibration starts.');
    power('L+R+Up+A','Open recovery mode','Hold until the system update prompt appears. Cancel to leave without updating.');
    add(home,'L+R','Open the camera','On the HOME Menu, press both shoulder buttons together.','HOME Menu');
    for(const [direction,area] of [['Right','both screens'],['Up','the top screen'],['Down','the touch screen']]){
      add(home,'Y+'+direction,'Capture '+area,'On the HOME Menu, hold Y and press '+direction+' on the D-pad. This captures '+area+' of the HOME Menu.','HOME Menu');
    }
    add(home,'Y+B','Calibrate motion sensors','On the HOME Menu, hold Y and B for three seconds. Place the console on a level surface.','HOME Menu');
    add(dsLaunch,'Start','Use original DS resolution','Hold Start or Select while opening a DS game or flashcart from HOME. Release once it starts. The image stays at its original size.','Nintendo 3DS','Select');
  }

  let lite=scan.lite,twilight=scan.twilight;
  if(!scan.console && sw?.switcher_installed){
    const used=new Set<string>();
    const valid=!sw.warnings.some(w=>w.includes('unreadable'));
    if(!valid)warnings.push('Lumen settings are unreadable. Check Startup for details.');
    for(const {entry,file_exists} of sw.shells){
      if(!valid||!entry.enabled)continue;
      if(!file_exists){
        if(entry.hotkey!=='none')warnings.push(entry.name+' is missing. Its '+describe(combo(entry.hotkey))+' shortcut is unavailable.');
        continue;
      }
      lite ||= entry.family==='aura_lite'||entry.family==='sakura_infinite';
      twilight ||= entry.family==='twilight_menu';
      if(entry.hotkey==='none')continue;
      const key=combo(entry.hotkey);
      if(!key)continue;
      if(used.has(key)){warnings.push('More than one menu uses '+key+'. Check Startup.');continue}
      used.add(key);
      add(cart,key,'Start '+entry.name,`Hold ${describe(key)} as the flashcart starts. Release when ${entry.name} opens.`,'Lumen · On card');
    }
    const picker=(key:string)=>add(cart,key,'Choose a flashcart menu',`Hold ${describe(key)} while the flashcart starts. Release when the Lumen picker appears.`,'Lumen');
    const menu=combo(sw.config.menu_hotkey);
    if(valid&&menu&&used.has(menu))warnings.push('A flashcart menu already uses '+describe(menu)+'. Touch the lower screen at launch to open Lumen.');
    if(valid&&menu&&!used.has(menu))picker(menu);
    if((!valid||menu!=='X')&&!used.has('X'))picker('X');
    add(cart,'Touch','Choose a flashcart menu','Touch and hold the lower screen as the flashcart starts. Release when the Lumen picker appears.','Lumen');
    if(lite)add(cart,'L+R+Select','Return to the menu picker','From the Aura Lite library, hold L and R, then press Select to reopen Lumen.','Aura Lite → Lumen');
  }
  if(twilight){
    const phase=scan.console?dsLaunch:cart;
    add(phase,'Select','Open TWiLight settings','Hold Select as TWiLight Menu++ starts. Release when settings appear.','TWiLight Menu++');
    add(phase,'B','Start the last DS game','Hold B as TWiLight Menu++ starts. Release when the game begins.','TWiLight Menu++');
  }
  if(!scan.console&&lite&&scan.enhanced){
    for(const [name,mask,active] of scan.quick){
      const keys=dsCombo(mask);
      if(active&&keys)add(game,keys,'Return to the launcher',`Save first. In a DS game started from Aura Lite, press ${describe(keys)} together. Requires Quick Return support.`,'Aura Lite · '+name);
    }
  }
  if(scan.bootstrap){
    const value=scan.nds_combo;
    const keys=value===null?'L+Down+Select':/^(?:0x)?[0-9a-f]{1,4}$/i.test(value)?dsCombo(parseInt(value,16)):'';
    if(keys)add(game,keys,'Open the DS game menu',`Press ${describe(keys)} in a game launched with nds-bootstrap. Individual games can override this shortcut.`,value===null?'nds-bootstrap default':'nds-bootstrap · On card');
    else warnings.push('Check the in-game menu shortcut in nds-bootstrap settings.');
    add(game,'L+R+Down+B','Return to the loader','Save first. Hold all four buttons for two seconds. Unavailable in B4DS mode.','nds-bootstrap');
    add(game,'L+R+Start+Select','Restart the game','Save first. Hold all four buttons for two seconds. Unavailable in B4DS mode.','nds-bootstrap');
  }
  return {rows,warnings};
}
