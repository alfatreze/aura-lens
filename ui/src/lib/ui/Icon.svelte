<script lang="ts">
  export type IconName =
    | 'wifi'
    | 'sd-card'
    | 'refresh'
    | 'folder'
    | 'eject'
    | 'shield-check'
    | 'warning'
    | 'info'
    | 'download'
    | 'check'
    | 'x'
    | 'package'
    | 'wrench'
    | 'arrow-right'
    | 'arrow-left'
    | 'chevron-down'
    | 'chevron-right'
    | 'search'
    | 'grid'
    | 'layers'
    | 'gamepad'
    | 'cpu'
    | 'sliders'
    | 'sparkles'
    | 'hard-drive'
    | 'swap'
    | 'external-link'
    | 'eye'
    | 'check-circle'
    | 'clock'
    | 'save'
    | 'trash'
    | 'users';

  interface Props {
    name: IconName;
    size?: number;
  }

  let { name, size = 16 }: Props = $props();

  const paths: Record<IconName, string> = {
    wifi: '<path d="M22 94a162 162 0 0 1 212 0M58 134a108 108 0 0 1 140 0M95 173a52 52 0 0 1 66 0" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/><circle cx="128" cy="210" r="13" fill="currentColor"/>',
    'sd-card':
      '<path d="M56 32h96l48 48v136a16 16 0 0 1-16 16H56a16 16 0 0 1-16-16V48a16 16 0 0 1 16-16Zm80 24v32m-28-32v32m-28-32v32" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    refresh:
      '<path d="M216 128a88 88 0 1 1-24-60.4M216 40v48h-48" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    folder:
      '<path d="M32 64a16 16 0 0 1 16-16h45l24 24h91a16 16 0 0 1 16 16v104a16 16 0 0 1-16 16H48a16 16 0 0 1-16-16V64Z" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    eject:
      '<path d="M44 152h168L128 56 44 152Zm0 40h168" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'shield-check':
      '<path d="M48 56l80-24 80 24v64c0 56-34 94-80 112-46-18-80-56-80-112V56Zm48 72 24 24 44-44" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    warning:
      '<path d="M128 36 24 212h208L128 36Zm0 68v48m0 32v4" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    info:
      '<circle cx="128" cy="128" r="96" fill="none" stroke="currentColor" stroke-width="18"/><path d="M128 116v56m0-88v4" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>',
    download:
      '<path d="M128 40v112m-44-44 44 44 44-44M44 196h168" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    check:
      '<path d="m48 136 52 52 108-116" fill="none" stroke="currentColor" stroke-width="20" stroke-linecap="round" stroke-linejoin="round"/>',
    x:
      '<path d="M56 56 200 200M200 56 56 200" fill="none" stroke="currentColor" stroke-width="20" stroke-linecap="round"/>',
    package:
      '<path d="m128 24 88 48v112l-88 48-88-48V72l88-48Zm0 104L40 80m88 48 88-48m-88 48v104" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    wrench:
      '<path d="M212 68a52 52 0 0 1-68 68L68 212a20 20 0 0 1-28-28l76-76a52 52 0 0 1 68-68l-28 28 28 28 28-28Z" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'arrow-right':
      '<path d="M44 128h168m-56-56 56 56-56 56" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'arrow-left':
      '<path d="M212 128H44m56-56-56 56 56 56" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'chevron-down':
      '<path d="m60 96 68 68 68-68" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'chevron-right':
      '<path d="m96 60 68 68-68 68" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    search:
      '<circle cx="112" cy="112" r="72" fill="none" stroke="currentColor" stroke-width="18"/><path d="m164 164 52 52" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>',
    grid:
      '<rect x="36" y="36" width="76" height="76" rx="14" fill="none" stroke="currentColor" stroke-width="18"/><rect x="144" y="36" width="76" height="76" rx="14" fill="none" stroke="currentColor" stroke-width="18"/><rect x="36" y="144" width="76" height="76" rx="14" fill="none" stroke="currentColor" stroke-width="18"/><rect x="144" y="144" width="76" height="76" rx="14" fill="none" stroke="currentColor" stroke-width="18"/>',
    layers:
      '<path d="m128 36 92 48-92 48-92-48 92-48Zm-92 92 92 48 92-48m-184 44 92 48 92-48" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    gamepad:
      '<path d="M68 72h120a44 44 0 0 1 43 54l-12 52a24 24 0 0 1-40 12l-27-26h-48l-27 26a24 24 0 0 1-40-12l-12-52A44 44 0 0 1 68 72Zm20 34v32m-16-16h32m64-8h.01m20 16h.01" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    cpu:
      '<rect x="64" y="64" width="128" height="128" rx="14" fill="none" stroke="currentColor" stroke-width="18"/><rect x="100" y="100" width="56" height="56" rx="6" fill="none" stroke="currentColor" stroke-width="18"/><path d="M96 36v28m64-28v28M96 192v28m64-28v28M36 96h28m-28 64h28M192 96h28m-28 64h28" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>',
    sliders:
      '<path d="M40 68h176M40 128h176M40 188h176" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/><circle cx="92" cy="68" r="18" fill="currentColor"/><circle cx="164" cy="128" r="18" fill="currentColor"/><circle cx="112" cy="188" r="18" fill="currentColor"/>',
    sparkles:
      '<path d="m144 36 16 52 52 16-52 16-16 52-16-52-52-16 52-16 16-52ZM64 164l8 24 24 8-24 8-8 24-8-24-24-8 24-8 8-24Z" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'hard-drive':
      '<rect x="32" y="136" width="192" height="72" rx="16" fill="none" stroke="currentColor" stroke-width="18"/><path d="M44 136 68 56a16 16 0 0 1 15-12h90a16 16 0 0 1 15 12l24 80M176 172h.01" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    swap:
      '<path d="M48 88h160m-40-40 40 40-40 40M208 168H48m40-40-40 40 40 40" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    'external-link':
      '<path d="M144 48h64v64m-92 28L208 48M192 144v48a16 16 0 0 1-16 16H64a16 16 0 0 1-16-16V80a16 16 0 0 1 16-16h48" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    eye:
      '<path d="M24 128s38-64 104-64 104 64 104 64-38 64-104 64-104-64-104-64Z" fill="none" stroke="currentColor" stroke-width="18" stroke-linejoin="round"/><circle cx="128" cy="128" r="28" fill="none" stroke="currentColor" stroke-width="18"/>',
    'check-circle':
      '<circle cx="128" cy="128" r="92" fill="none" stroke="currentColor" stroke-width="18"/><path d="m88 132 28 28 54-60" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    clock:
      '<circle cx="128" cy="128" r="92" fill="none" stroke="currentColor" stroke-width="18"/><path d="M128 76v56l36 20" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    save:
      '<path d="M48 40h128l32 32v136a12 12 0 0 1-12 12H48a12 12 0 0 1-12-12V52a12 12 0 0 1 12-12Zm32 0v48h80V40m-80 180v-72h96v72" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    trash:
      '<path d="M48 64h160M96 64V40h64v24m-96 0 12 144a12 12 0 0 0 12 12h80a12 12 0 0 0 12-12l12-144" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>',
    users:
      '<circle cx="96" cy="88" r="36" fill="none" stroke="currentColor" stroke-width="18"/><path d="M28 204c0-34 30-56 68-56s68 22 68 56" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/><circle cx="176" cy="96" r="26" fill="none" stroke="currentColor" stroke-width="18"/><path d="M180 150c28 4 48 22 48 50" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>',
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 256 256"
  aria-hidden="true"
  style="flex-shrink: 0; display: inline-block;"
>
  {@html paths[name]}
</svg>
