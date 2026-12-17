import type {LibraryItem} from './library';

// Short offline introductions. Credits are factual fields from the individual title pages.
type Facts={year:string;studio:string;director?:string;genre:string;about:string};
const featured:Record<string,Facts>={
  'Animal Crossing: New Leaf':{year:'2012',studio:'Nintendo EAD',director:'Isao Moro, Aya Kyogoku',genre:'Life simulation',about:'You arrive in a town expecting its new mayor and inherit the job. Set ordinances, fund public works and get to know your neighbours. The clock follows the real world, so even the insects you can catch change with the season.'},
  'New Super Mario Bros. 2':{year:'2012',studio:'Nintendo EAD',director:'Yusuke Amano',genre:'Platformer',about:'Every level doubles as a treasure hunt. Gold flowers turn blocks into coins, and Coin Rush challenges you to string three courses together on a single life.'},
  'Mario Kart 7':{year:'2011',studio:'Nintendo EAD, Retro Studios',director:'Kosuke Yabuki',genre:'Racing',about:'Pick a chassis, wheels and a glider, then see how the combination handles on land, underwater and in the air. Coins increase your top speed, making the richest line through a corner tempting even when it takes longer.'},
  'Bust-A-Move Universe':{year:'2011',studio:'Taito, Arika',genre:'Puzzle',about:'Bank shots off the walls to connect bubbles of the same colour. A well-placed shot can break the support for an entire cluster. Puzzle mode takes you from planet to planet, while Challenge mode tests your speed.'},
  'Code of Princess':{year:'2012',studio:'Studio Saizensen',genre:'Action RPG',about:'Princess Solange carries a sword nearly as tall as she is. Fights play out across three parallel lanes, so changing lanes to dodge a crowd matters as much as timing the next attack.'},
  'Mario Kart DS':{year:'2005',studio:'Nintendo EAD',director:'Makoto Wada, Yasuyuki Oyagi',genre:'Racing',about:'Alongside the Grand Prix cups, Mission Mode turns familiar tracks into driving puzzles. Collect coins, navigate gates or take on a boss while the lower screen shows where your rivals are.'}
};
export function offline(item:LibraryItem){return featured[item.catalogName||'']??(item.platform==='NDS'&&item.code?.startsWith('AMC')?featured['Mario Kart DS']:undefined)}
export interface Details{info:string;wikiImages:string[];lead:string;name:string;article:string;images:string[];link:string;snap:string;store?:{description:string;date:string;genres:string[];features:string[];languages:string[];region:string;count:number}}
export function plain(s:string){
  return s.replace(/<(style|script|sup)\b[^>]*>[\s\S]*?<\/\1>/gi,'').replace(/<!--.*?-->/gs,'')
    .replace(/<br\s*\/?>|<\/li>/gi,' · ').replace(/<[^>]+>/g,'').replace(/&amp;/g,'&').replace(/&nbsp;|&#160;/g,' ').replace(/&quot;/g,'"').replace(/&#0?39;|&apos;/g,"'")
    .replace(/\[[\da-z]+\]/gi,'').replace(/\s+/g,' ').replace(/^[\s·]+|[\s·]+$/g,'').trim()
}
export function gameInfo(data:Details|null,item:LibraryItem){
  const base=offline(item),shop=data?.store;
  const fields:Record<string,string>={};
  for(const row of data?.info.split(/<\/tr>/i)??[]){
    const k=plain(row.match(/<th\b[^>]*>([\s\S]*?)<\/th>/i)?.[1]??'').toLowerCase().replace(/\(s\)|s$/,'');
    const v=plain(row.match(/<td\b[^>]*>([\s\S]*?)<\/td>/i)?.[1]??'');
    if(k&&v)fields[k]=v.split(' · ').filter(part=>!/(?:hd remaster|switch version|remake|remastered|iOS version)/i.test(part)).join(' · ');
  }
  const platform=item.platform==='NDS'?'Nintendo DS':'Nintendo 3DS';
  const match=fields.platform?.includes(platform);
  const c=match?fields:{};
  const facts=[
    ['Studio',base?.studio||c.developer],['First release',base?.year||c.release?.match(/\b(?:19|20)\d\d\b/)?.[0]],
    ['Director',base?.director||c.director],['Genre',base?.genre||shop?.genres?.join(' · ')||c.genre],
    ['Producer',c.producer],['Music',c.composer],['Modes',c.mode],['Series',c.series],['Region',shop?.region],['eShop release',shop?.date],
    ['Languages',shop?.languages?.join(', ')],['Features',shop?.features?.join(' · ')]
  ].filter((f):f is [string,string]=>!!f[1]&&f[1].length<155);
  const summary=match?plain(data?.lead||''):'';
  const about=base?.about||plain(shop?.description||'')||summary;
  return {facts,about,article:match?data?.article:undefined};
}

// Same punctuation substitutions as the desktop artwork pipeline.
export function libretroName(title:string) {
  return title.trim().replace(/[&*\/:<>?\\|"]/g,'_');
}
