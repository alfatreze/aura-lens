export type LauncherFile = {
  label:string;
  path:string;
  review?:string;
  status:'same'|'different'|'older'|'newer'|'missing'|'unknown';
  native?:{state:'running'|'restart'|'recovery';build:number;target:number};
};
export const auraVersion='0.4.0-dev.4';
export const auraBuild=4;
export const highlights='Signed HOME Menu updates now recover from damaged downloads. This build also fixes game selection and cartridge history.';
export const fileLabels={
  same:'Matches bundle', older:'Earlier build', newer:'Newer installer on card',
  different:'Unrecognized build', missing:'Missing', unknown:'Unable to verify'
};
export function updateSummary(files:LauncherFile[]) {
  const has=(status:LauncherFile['status'])=>files.some(file=>file.status===status);
  const native=files.find(f=>f.native)?.native;
  const newerConsole=!!native && native.target>auraBuild;
  const blocked=has('newer')||newerConsole;
  const uncertain=has('different')||has('unknown');
  const staged=files.some(f=>f.path==='_aura/update/card.aup'&&f.status==='same');
  const current=native?.state==='running'&&native.build===auraBuild;
  const matches=files.length>0&&files.every(f=>f.status==='same');
  const recovery=native?.state==='recovery';
  const restart=native?.state==='restart';
  const pending=!blocked&&!current&&!restart&&!recovery&&staged;
  // Air Sync can update the native title without refreshing the SD launcher or bridge.
  const sdUpdate=current&&!blocked&&files.some(f=>f.status==='older' && f.path!=='_aura/update/card.aup');
  const available=!blocked&&!current&&!restart&&!pending&&!recovery&&
    (has('older')||!!native&&native.build<auraBuild);
  const attention=available||pending||restart||recovery||sdUpdate;
  const canCopy=!!files.length&&!has('unknown')&&!blocked&&!restart&&!recovery&&!pending&&!matches;
  const label=recovery?'Recovery required':restart?'Restart Aura':
    blocked?(newerConsole?'Newer console version':'Newer installer on card'):
    pending?(native?'Ready to install':'Confirm on 3DS'):sdUpdate?'SD update available':
    available?'Update available':uncertain?'Review version':current?'HOME Menu up to date':
    matches?'Matches bundle':!files.length?'Comparison unavailable':
    files.every(f=>f.status==='missing')?'Files missing':'Some files missing';
  const detail=recovery?'An installation was interrupted. Check Aura Installer for pending imports. If Aura cannot open, use FBI to reinstall the same or a newer build.':
    restart?'Open Aura from the HOME Menu to confirm the new version.':
    blocked?'Keep the newer build and check Lens releases.':
    pending&&native?'Open Aura from the HOME Menu and review the update.':
    pending?'Open Aura from the HOME Menu. If no update appears, check the installed version and use FBI for the first upgrade.':
    sdUpdate?'The HOME Menu app is current. Refresh the older files on the SD card.':
    available?highlights:
    uncertain?'Lens could not identify every file. Check for custom builds before replacing anything.':
    current?'The HOME Menu app reported this build at its last successful launch.':
    !files.length?'Check the card again in Software.':'HOME Menu version unconfirmed.';
  return {available,blocked,uncertain,matches,label,detail,attention,pending,restart,recovery,current,native,sdUpdate,canCopy};
}
