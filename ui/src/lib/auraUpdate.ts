export type LauncherFile = {
  label:string;
  path:string;
  status:'same'|'different'|'older'|'newer'|'missing'|'unknown';
  native?:{state:'running'|'restart'|'recovery';build:number;target:number};
};
export const auraVersion='0.4.0-dev.3';
export const auraBuild=3;
export const highlights='Signed HOME Menu updates from SD, Air Sync or Wi-Fi. Check your running version in System & Diagnostics.';
export const fileLabels={
  same:'Matches bundle', older:'Earlier build', newer:'Newer installer on card',
  different:'Unrecognized build', missing:'Missing', unknown:'Unable to verify'
};
export function updateSummary(files:LauncherFile[]) {
  const has=(status:LauncherFile['status'])=>files.some(file=>file.status===status);
  const native=files.find(f=>f.native)?.native;
  const blocked=has('newer')||!!native&&native.target>auraBuild;
  const uncertain=has('different')||has('unknown');
  const staged=files.some(f=>f.path==='_aura/update/card.aup'&&f.status==='same');
  const current=native?.state==='running'&&native.build===auraBuild;
  const matches=files.length>0&&files.every(f=>f.status==='same');
  const recovery=native?.state==='recovery';
  const restart=native?.state==='restart';
  const pending=!blocked&&!current&&!restart&&!recovery&&staged;
  const available=!blocked&&!uncertain&&!current&&!restart&&!pending&&!recovery&&
    (has('older')||!!native&&native.build<auraBuild);
  const attention=available||pending||restart||recovery;
  const label=blocked?(native&&native.target>auraBuild?'Newer console version':'Newer installer on card'):
    recovery?'Recovery required':restart?'Restart Aura':pending?(native?'Ready to install':'Confirm on 3DS'):
    uncertain?'Review version':available?'Update available':current?'HOME Menu up to date':
    matches?'Matches bundle':!files.length?'Comparison unavailable':
    files.every(f=>f.status==='missing')?'Files missing':'Some files missing';
  const detail=blocked?'Keep the newer build and check Lens releases.':
    recovery?'An installation was interrupted or could not be verified. Check Aura Installer for pending imports. If Aura cannot open, reinstall Aura.cia with FBI.':
    restart?'Open Aura from the HOME Menu to confirm the new version.':
    pending&&native?'Open Aura from the HOME Menu and review the update.':
    pending?'Open Aura from the HOME Menu. If no update appears, check the installed version and use FBI for the first upgrade.':
    current?'The HOME Menu app reported this build at its last successful launch.':
    available?highlights:'HOME Menu version unconfirmed.';
  return {available,blocked,uncertain,matches,label,detail,attention,pending,restart,recovery,current,native};
}
