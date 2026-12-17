import type {CardInventory,ConfigFileEntry,EditableSetting} from './types';
import type {IconName} from './ui/Icon.svelte';

const labels:Record<string,[string,string,boolean?]>={
  show_system_settings_string:['Show the active system','Add a label to the version number in System Settings so you can tell which system is running.'],
  show_gba_boot_screen:['Game Boy Advance animation','Play the original startup animation before a GBA game.'],
  enable_game_patching:['Game mods and translations','Apply patches already in the luma/titles folder when you start a game.'],
  splash_position:['Startup image','Choose when your custom picture appears. Requires a Luma splash image on the card.'],
  autoboot_emunand:['Start from EmuNAND','Use a separate system on the SD card. Leave this off unless you already use EmuNAND.',true],
  enable_external_firm_and_modules:['Custom system modules','Load additional system files at startup. Incompatible files can prevent the console from starting.',true],
  auto_boot:['Start a game automatically','Enter the game path on this card, or leave it empty to open the menu.'],
  dma:['Fast loading','Use direct memory access to load games. Turn this off if a game has trouble starting.'],
  reset:['Return to the menu','Press L + R + A + B + X + Y in a supported game. Save first.'],
  soft_reset:['In-game reset','Allow the reset shortcut in games that support it. Save first.'],
  cheat:['Use selected cheats','Apply codes you’ve selected for each game from the cheat database.'],
};
labels.show_nand=labels.show_system_settings_string;
labels.enable_loading_ext_firms_and_modules=labels.enable_external_firm_and_modules;

export function settingInfo(s:EditableSetting){
  const [label,help,advanced=false]=labels[s.key.toLowerCase()]??[s.label,s.description];
  return {label,help,advanced};
}
export function editValue(text:string,key:string,value:string){
  let count=0;
  const updated=text.split(/(\r?\n)/).map(line=>{
    const pair=line.match(/^([^=]+?=\s*)(.*?)(\s+[;#].*|\s*)$/);
    if(!pair||pair[1].split('=')[0].trim().toLowerCase()!==key.toLowerCase())return line;
    count++;
    return pair[1]+value+pair[3];
  });
  if(count!==1)throw Error('This setting is missing or appears more than once. Refresh the card before editing.');
  return updated.join('');
}
export function currentValue(text:string,s:EditableSetting){
  const lines=text.split(/\r?\n/).filter(l=>l.includes('=')&&l.split('=')[0].trim().toLowerCase()===s.key.toLowerCase());
  if(lines.length!==1)return null;
  return lines[0].slice(lines[0].indexOf('=')+1).replace(/\s+[;#].*$/,'').trim();
}

type Entry={name:string;rel_path:string;size_bytes:number;kind:string;config?:ConfigFileEntry};
export function fileInfo(f:Entry){
  const name=f.name.toLowerCase(),path=f.rel_path.toLowerCase();
  if(f.config){
    if(path==='game_config.txt')return ['Game compatibility','Per-game emulator settings. Leave these as they are unless a game needs a specific fix.'];
    if(path==='boot.cfg')return ['Startup preferences','Controls the boot menu. Changing it can prevent the menu from loading.'];
    if(path==='luma/customversion_sys.txt')return ['Custom system label','The text shown next to the version in System Settings.'];
    if(path==='_pico/config.json')return ['Pico-Launcher preferences','Controls your flashcart menu. Copy the file before changing advanced options.'];
    if(path.startsWith('_pico/themes/'))return [f.name,'Appearance settings for this Pico theme. Copy the whole theme folder to keep its images.'];
    return [f.name,'An app stores its preferences here. Use the app to change them unless you know the file format.'];
  }
  switch(f.kind){
    case 'media':return ['Camera photos and screenshots','Open the DCIM folder in Finder to browse pictures or copy them to your Mac.'];
    case 'theme':return path.startsWith('luma/')?['Startup image','Luma displays this picture at startup. Choose when it appears in settings.']:[f.name,'Copy this entire theme folder to keep its images and settings together.'];
    case 'cheat_db':return ['Cheat codes','Your flashcart menu reads these codes. Select cheats in the menu before starting a game.'];
    case 'bios':return ['Emulator startup file','Some emulators need this file to launch games. Keep it in its current folder.'];
    case 'firm_payload':return name==='godmode9.firm'?['GodMode9','The console uses this tool for recovery and backups. Update it through Software → System setup.']:['Startup tool','Runs on the console during startup. Leave it here unless you are changing the setup.'];
    case 'gm9_script':return name==='nandmanager.gm9'?['System backup manager','Runs in GodMode9 to manage internal storage backups. Restoring one can overwrite newer data.']:name==='gm9megascript.gm9'?['GodMode9 maintenance menu','System maintenance shortcuts that run inside GodMode9 on your 3DS.']:['GodMode9 script','Automates tasks on the 3DS. Check its source before running it in GodMode9.'];
    case 'nand_backup':
      if(name.endsWith('.sha'))return ['Backup checksum','Lets a tool check the matching backup for damage. Keep both files together.'];
      if(name.includes('sysnand'))return ['System memory backup','A recovery copy of internal storage. Copy the entire backups folder to your Mac, including its checksum.'];
      if(name.includes('essential'))return ['Console recovery data','Files unique to this console. Keep a private copy with your system backup.'];
      if(name==='otp.bin')return ['Console identity data','Private data unique to this 3DS. Store securely and never share it.'];
      if(/^boot(9|11)\.bin$/.test(name))return ['Startup memory copy','A copy of low-level startup code. Keep with the other recovery files.'];
      return ['Recovery file','Keep this file with the rest of the console backup.'];
    default:return [f.name,'Lens could not identify its purpose. Leave the file in place.'];
  }
}
export function fileGroups(inv:CardInventory){
  const groups:{title:string;note:string;icon:IconName;kinds:string[];files:Entry[]}[]=[
    {title:'Photos & themes',note:'Browse pictures and keep copies of custom themes.',icon:'sparkles',kinds:['media','theme'],files:[]},
    {title:'Recovery backups',note:'Keep a private copy on your Mac in case your console needs repair.',icon:'shield-check',kinds:['nand_backup'],files:[]},
    {title:'Startup & maintenance',note:'These tools run on your console. Leave them in place for normal use.',icon:'cpu',kinds:['gm9_script','firm_payload'],files:[]},
    {title:'Game support',note:'Files used by emulators and flashcart menus.',icon:'gamepad',kinds:['cheat_db','bios'],files:[]},
    {title:'Advanced files',note:'Inspect app preferences and other files that have no simple controls.',icon:'folder',kinds:[],files:[]}
  ];
  const entries:Entry[]=[...inv.homebrew.filter(a=>['gm9_script','firm_payload'].includes(a.kind)),
    ...inv.extras.filter(f=>f.kind!=='save'),
    ...inv.configs.filter(c=>!c.settings.length).map(c=>({...c,name:c.title,config:c}))];
  for(const entry of entries)(groups.find(g=>g.kinds.includes(entry.kind))??groups[4]).files.push(entry);
  return groups.filter(g=>g.files.length);
}
