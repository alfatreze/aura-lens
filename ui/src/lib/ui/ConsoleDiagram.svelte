<script lang="ts">
  import {describe,type Shortcut} from '../shortcuts';
  let {row,layout,alternate=false}:{row:Shortcut; layout:'new'|'original'|'lite'; alternate?:boolean}=$props();
  const id=$props.id();
  const lite=$derived(layout==='lite');
  const modern=$derived(layout==='new');
  const power=$derived(row.stage==='At power-on');
  const keys=$derived(alternate&&row.alternative?row.alternative:row.keys);
  const lit=(key:string)=>keys.split('+').includes(key);
  const label=$derived(describe(keys));
  const pad=$derived(lite?280:333);
  const gold='#ffd476',mint='#84ffcd';
  const face=[['X',349,244,'#74aeff'],['A',377,272,'#ff838a'],['B',349,300,'#ffd956'],['Y',321,272,'#6de1a3']] as const;
  const dirs=['Up','Right','Down','Left'];
  const sky=(name:string)=>'url(#'+id+name+')';
</script>

<svg viewBox="0 0 432 414" role="img" aria-label={`Console diagram. ${power?'Hold ':''}${label}${power?', then tap Power':''}`}>
  <defs>
    <linearGradient id={id+'shell'} x2=".28" y2="1">
      <stop stop-color="#49547b"/><stop offset=".33" stop-color="#333d62"/><stop offset="1" stop-color="#222845"/>
    </linearGradient>
    <linearGradient id={id+'hinge'} x2="0" y2="1">
      <stop stop-color="#59678c"/><stop offset=".32" stop-color="#414c72"/><stop offset="1" stop-color="#181d34"/>
    </linearGradient>
    <linearGradient id={id+'sky'} x2="0" y2="1">
      <stop stop-color={power?'#524ebc':'#356dcf'}/><stop offset=".47" stop-color={power?'#c298ee':'#76ceff'}/>
      <stop offset=".77" stop-color={power?'#ffbf95':'#ffe6c1'}/><stop offset="1" stop-color="#a392ee"/>
    </linearGradient>
    <clipPath id={id+'display'}><rect x={lite?121:83} y="35" width={lite?190:266} height="144" rx="4"/></clipPath>
  </defs>
  <!-- Top shell and recessed LCD -->
  <rect x="22" y="12" width="388" height="202" rx="25" fill="#12172d"/>
  <rect x="22" y="7" width="388" height="202" rx="25" fill={sky('shell')} stroke="#29304e" stroke-width="2"/>
  <rect x="28" y="13" width="376" height="190" rx="20" fill="#111527" stroke="#586389" stroke-width="1.5"/>
  {#if !lite}
    <circle cx="216" cy="23" r="6" fill="#070d1d" stroke="#353d52"/><circle cx="217" cy="22" r="2" fill="#465382"/>
    <circle cx="196" cy="23" r="2.5" fill="#353c53"/>
  {/if}
  {#each [55,377] as x}
    {#each [0,1,2,3,4] as dy}
      {#each [-1,0,1] as dx}
        <circle cx={x+dx*6} cy={95+dy*6} r="1.8" fill="#434a63"/>
      {/each}
    {/each}
  {/each}
  <g clip-path={sky('display')}>
    <rect x="83" y="35" width="266" height="144" fill={sky('sky')}/>
    <circle cx="263" cy="109" r="38" fill="#fff3b7" opacity=".16"/>
    <circle cx="263" cy="109" r="27" fill="#fff2c6"/>
    <path d="M92 75h62m-20 6h44m114 7h57M213 60h34M119 107h69" stroke="#fff4e8" stroke-opacity=".38" stroke-width="4"/>
    {#each [[130,52],[287,63],[232,84],[107,94],[164,69],[201,53],[337,51]] as star}
      <path d="M-3 0H3M0-3V3" transform={'translate('+star.join(' ')+')'} stroke="white" opacity=".86" stroke-width="1.7"/>
    {/each}
    <path d="M82 142V90l35 18 27-16 19 8 25-26 60 51 24-12 17 6 46-37 24 6v60" fill="#7770cc"/>
    <path d="m161 102 27-28 34 29-20-10-6 3-9-11-8 12-4-4z" fill="#eee2ff"/>
    <path d="M75 91l44 16 24-1 48 25 36 6 70-12 57-31v72H75" fill="#494aaa"/>
    <path d="M80 138h280v46H80z" fill="#9c90ec"/>
    <path d="M163 144h125m-57 6h68m-84 6h47m-55 7h51m-22 8h34" stroke="#ffd8ac" stroke-width="3" opacity=".9"/>
    <path d="M76 104l82 27 59 10-49 6 58 13-65 20H80m277-70-80 32 39 5-48 18-51 15h148" fill="#2a3178"/>
    {#each [[98,135,1.3],[122,149,1.45],[142,154,1],[160,154,.77],[177,160,.48],[316,148,.85],[331,150,1.3],[290,167,1]] as tree}
      <path transform={'translate('+tree[0]+' '+tree[1]+') scale('+tree[2]+')'} d="M0-40l-9 19h5l-10 14h10L-17 5h34L4-7h10L4-21h5z" fill="#191f55"/>
    {/each}
    <path d="M82 134l81 29 62 17H82m267-37-64 22-13 15h77" fill="#141b44"/>
  </g>
  <!-- Bottom shell, hinges and the shoulder keys viewed from above -->
  <rect x="21" y="203" width="390" height="195" rx="25" fill="#161c33"/>
  <rect x="21" y="198" width="390" height="190" rx="25" fill={sky('shell')} stroke="#1b223d" stroke-width="2"/>
  <rect x="32" y="193" width="368" height="21" rx="8" fill={sky('hinge')} stroke="#181d36" stroke-width="2"/>
  {#each [0,1] as side}
    {@const key=side?'R':'L'}
    {@const x=side?374:58}
    <g transform={'translate('+x+' 200)'}>
      {#if lit(key)}<rect x="-36" y="-19" width="72" height="38" rx="13" fill={mint} opacity=".35"/>{/if}
      <rect x="-29" y="-13" width="58" height="26" rx="8" class:active={lit(key)} class="key"/>
      <text y="6" class:dark={lit(key)}>{key}</text>
    </g>
    {#if modern&&lit('Z'+key)}
      <g transform={'translate('+(side?308:124)+' 200)'}>
        <rect x="-26" y="-13" width="52" height="26" rx="8" class="key active"/><text y="6" class="dark">Z{key}</text>
      </g>
    {/if}
  {/each}
  <rect x="113" y="218" width="206" height="159" rx="8" fill="#101426" stroke="#505d84" stroke-width="2"/>
  <rect x="120" y="225" width="192" height="145" rx="4" fill="#202c4c" stroke={lit('Touch')?mint:'#0c1327'} stroke-width="4"/>
  <path d="M120 226h191v25l-191 88Z" fill="#fff" opacity=".024"/>
  {#if lit('Touch')}
    <circle cx="216" cy="296" r="36" stroke={mint} fill="none" stroke-width="3"/>
    <circle cx="216" cy="296" r="16" fill={mint}/>
  {:else}
    <text x="216" y={power?266:281} class="hint">{power||row.stage.includes('Starting')||row.stage.includes('Launching')?'HOLD':'PRESS'}</text>
    <text x="216" y={power?303:315} style:font-size={Math.min(26,270/label.length)+'px'} style:fill={mint}>{label}</text>
    {#if power}<text x="216" y="338" class="hint" style:fill={gold}>TAP POWER</text>{/if}
  {/if}
  {#if !lite}
    <circle cx="69" cy="259" r="34" fill="#191f39" stroke="#5b6685" stroke-width="2"/>
    <circle cx="69" cy="257" r="26" fill="#acb3cc" stroke="#dadeec" stroke-width="2"/>
    <circle cx="69" cy="257" r="21" fill="#8f9ab6"/>
    {#if modern}<circle cx="332" cy="228" r="9" fill="#afb6c8" stroke="#22273c" stroke-width="3"/>{/if}
  {/if}
  {#each dirs as direction,i}
    <g transform={'translate(69 '+pad+') rotate('+i*90+')'}>
      <path d="M-11 0v-30h22V0" fill="#161e36" stroke="#0f1426" stroke-width="3"/>
      <path d="M-10 0v-29h20V0" fill={lit(direction)?mint:'#232c4b'}/>
      <path d="M-5-17L0-23 5-17" stroke={lit(direction)?'#113c39':'#8790ab'} fill="none" stroke-width="2"/>
      {#if lit(direction)}<rect x="-13" y="-32" width="26" height="24" rx="6" fill="none" stroke={mint} stroke-width="3"/>{/if}
    </g>
    {#if lit('CPad'+direction)||lit('CStick'+direction)}
      <path transform={'translate('+(lit('CPad'+direction)?'69 257':'332 228')+') rotate('+i*90+')'} d="M-11 2L0-11 11 2M0-11V12" stroke={mint} stroke-width="7" fill="none"/>
    {/if}
  {/each}
  <rect x="59" y={pad-10} width="20" height="20" fill="#232c4b"/>
  {#each face as [key,x,y,col]}
    <g transform={'translate('+x+' '+(y+(modern?5:0))+')'}>
      {#if lit(key)}<circle r="21" fill={mint} opacity=".38"/>{/if}
      <circle r="15" class="key" class:active={lit(key)}/>
      <text y="6" style:fill={lit(key)?'#103e32':(modern?col:'#edf0ff')}>{key}</text>
    </g>
  {/each}
  {#each ['Start','Select'] as key,i}
    {#if layout==='original'}
      <g transform={'translate('+(i?150:282)+' 384)'}>
        <rect x="-32" y="-10" width="64" height="20" rx="6" class="key" class:active={lit(key)}/>
        <text y="5" class="tiny" class:dark={lit(key)}>{key}</text>
      </g>
    {:else}
      <g transform={'translate(347 '+(337+i*29)+')'}>
        {#if lit(key)}<rect x="-28" y="-16" width="84" height="32" rx="14" fill={mint} opacity=".2"/>{/if}
        <circle cx="-13" r="10" class="key" class:active={lit(key)}/>
        <text x="20" y="5" class="tiny" style:fill={lit(key)?mint:'#e1e4ff'}>{key}</text>
      </g>
    {/if}
  {/each}
  {#if !lite}
    <rect x="199" y="378" width="34" height="13" rx="6" class="key"/>
    <path d="M210 384l6-4 6 4v4h-12z" fill="#939ab6"/>
    <g transform={modern?'translate(356 394)':'translate(366 353)'}>
      {#if power}<rect x="-25" y="-10" width="50" height="20" rx="10" fill={gold} opacity=".38"/>{/if}
      <rect x="-17" y="-6" width="34" height="12" rx="6" fill={power?gold:'#191e39'} stroke={power?'#fff5b4':'#757e9c'} stroke-width="2"/>
    </g>
  {/if}
  <rect x="385" y="387" width="9" height="4" rx="2" fill="#81dbff"/>
</svg>

<style>
  svg{display:block;width:100%;height:auto;filter:drop-shadow(0 8px 8px #2c23641f)}
  text{text-anchor:middle;fill:#edf1ff;font:700 17px system-ui,sans-serif}
  .tiny{font-size:14px}.hint{font:700 15px ui-monospace,monospace;letter-spacing:1.6px;fill:#bdcbee}
  .key{fill:#1a213e;stroke:#0e142b;stroke-width:2}
  .key.active{fill:#84ffcd;stroke:#d9ffef;stroke-width:2.5}
  .dark{fill:#103e32}
</style>
