// The one-color icons, written from tables (docs/components.md of the standards,
// The icons).
//   npm pack kubai-icons@0.31.1, unpacked somewhere outside the repository, then
//   node crates/icons/draw/tools.mjs <the unpacked package>
// and for what one product alone draws, from tables of its own in the same form:
//   node crates/icons/draw/tools.mjs <the unpacked package> scripts/icons crates/<app>/assets/icons
//
// tools.tsv: the icons that are Kubai's (MIT), each under the name the window
// and the toolkit ask for it by, in outline or filled. own.tsv: the ones Kubai
// has none of, drawn here in its hand: lines, dots and solid shapes on 24 units.
// `on` is what is drawn on the shape its lines close, and is cut out of it where
// it is filled in; `fx` is for motion.mjs.
// on.txt: what a switch wears filled while it is on. A table that is not there
// has nothing in it. A drawing under a name Kubai has is refused: its own is
// taken instead, by a line in tools.tsv.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const STROKE = 1.75;
const here = dirname(fileURLToPath(import.meta.url));
const from = resolve(process.argv[2] ?? '.');
const tables = process.argv[3] ? resolve(process.argv[3]) : here;
const out = process.argv[4] ? resolve(process.argv[4]) : join(here, '../assets/icons');
const lines = (name) => (existsSync(join(tables, name)) ? readFileSync(join(tables, name), 'utf8').trim().split('\n') : []);
const rows = (name) => lines(name).slice(1).map((l) => l.split('\t'));
const load = async (path) => import(pathToFileURL(`${from}/dist/${path}`));
const { line, lineStill } = await load('line.js');
const kubai = async (name) => (await load(`line/icons/${name}.js`)).default;

// One of own.tsv as Kubai has its own: a shape, and what is drawn on it.
const shaped = (icon, lines, on) => {
  const parts = [{ d: lines, k: 'shell', key: 'lines', part: '#0' }, { d: on, k: 'line', key: 'on', part: '#1', on: 'lines' }];
  const drawn = { o: parts, f: parts, x: [], a: [] };
  return line(icon, { name: icon, w: { 2: drawn, 1.5: drawn, 2.5: drawn } }).line;
};
const put = (icon, svg) => {
  mkdirSync(dirname(join(out, `${icon}.svg`)), { recursive: true });
  writeFileSync(join(out, `${icon}.svg`), svg + '\n');
};
let n = 0;
for (const [icon, name, variant] of rows('tools.tsv')) {
  put(icon, lineStill((await kubai(name)).line, { s: STROKE, variant, id: 'i' }));
  n++;
}
const again = rows('own.tsv').map(([icon]) => icon).filter((icon) => existsSync(`${from}/dist/line/icons/${icon}.js`));
if (again.length) throw new Error(`Kubai has these, so they go in tools.tsv: ${again.join(', ')}`);
for (const [icon, lines, dots = '', solid = '', , on = ''] of rows('own.tsv')) {
  n++;
  if (on) {
    put(icon, lineStill(shaped(icon, lines, on), { s: STROKE, variant: 'outline', id: 'i' }));
    continue;
  }
  const shapes = [
    solid && `<path d="${solid}" fill="currentColor"/>`,
    lines && `<path d="${lines}" stroke="currentColor" stroke-width="${STROKE}" stroke-linecap="round" stroke-linejoin="round"/>`,
    ...dots.split(' ').filter(Boolean).map((d) => { const [x, y] = d.split(','); return `<circle cx="${x}" cy="${y}" r="1.05" fill="currentColor"/>`; }),
  ];
  put(icon, `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none">${shapes.filter(Boolean).join('')}</svg>`);
}
// What a switch wears while it is on.
const on = lines('on.txt');
const table = Object.fromEntries(rows('tools.tsv').map(([icon, name]) => [icon, name]));
const ours = Object.fromEntries(rows('own.tsv').filter((r) => r[5]).map(([icon, lines, , , , on]) => [icon, shaped(icon, lines, on)]));
for (const icon of on) put(`on/${icon}`, lineStill(ours[icon] ?? (await kubai(table[icon])).line, { s: STROKE, variant: 'fill', id: 'i' }));
console.log(`${n} icons, ${on.length} of them filled too`);
