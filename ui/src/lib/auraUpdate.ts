export type LauncherFile = {
  label:string;
  path:string;
  status:'same'|'different'|'older'|'newer'|'missing'|'unknown';
};
export const auraVersion='0.4.0-dev.1';
export const highlights='Encrypted Air Sync, shared profile pictures and direct DS game launching.';
export const fileLabels={
  same:'Matches bundle', older:'Earlier build', newer:'Newer installer on card',
  different:'Unrecognized build', missing:'Missing', unknown:'Unable to verify'
};
export function updateSummary(files:LauncherFile[]) {
  const has=(status:LauncherFile['status'])=>files.some(file=>file.status===status);
  const blocked=has('newer');
  const uncertain=has('different')||has('unknown');
  const available=!blocked&&!uncertain&&has('older');
  const matches=files.length>0&&files.every(f=>f.status==='same');
  const label=blocked?'Newer installer on card':uncertain?'Review version':
    available?'Update available':matches?'Matches bundle':!files.length?'Comparison unavailable':
    files.every(f=>f.status==='missing')?'Files missing':'Some files missing';
  return {available,blocked,uncertain,matches,label};
}
