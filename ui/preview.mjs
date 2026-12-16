// Bundle the browser mock as a portable HTML review, with no server or native APIs.
import { readFile, writeFile, readdir } from 'node:fs/promises';
import { build } from 'vite';
import { strict as assert } from 'node:assert';

await build();
const read = file => readFile('dist/' + file, 'utf8');
let html = await read('index.html');
const jsFile = html.match(/src="\/(assets\/[^"]+\.js)"/)[1];
const cssFile = html.match(/href="\/(assets\/[^"]+\.css)"/)[1];
let js = await read(jsFile);
const entries = ['app-icon.png', 'player-faces.png'];
for (const dir of ['devices', 'previews', 'portraits']) {
  for (const file of await readdir('dist/' + dir)) {
    if (file.endsWith('.svg') || file.endsWith('.png')) entries.push(dir + '/' + file);
  }
}
for (const file of entries) {
  const mime = file.endsWith('.svg') ? 'image/svg+xml' : 'image/png';
  const data = 'data:' + mime + ';base64,' + (await readFile('dist/' + file)).toString('base64');
  js = js.replaceAll('/' + file, data);
  html = html.replaceAll('/' + file, data);
}
assert(!/\/(devices|previews|portraits)\//.test(js), 'Unresolved preview asset');
const css = await read(cssFile);
html = html.replace(/<script type="module"[^>]+><\/script>/, '')
  .replace(/<link rel="stylesheet"[^>]+>/, () => '<style>' + css + '</style>')
  .replace('</body>', () => '<script type="module">' + js.replaceAll('</script', '<\\/script') + '</script></body>');
await writeFile('dist/Aura-Lens-Workbench.html', html);
