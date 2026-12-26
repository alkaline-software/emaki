// The one-color icons, written from tables (docs/components.md of the standards,
// The icons).
//   npm pack kubai-icons@0.31.1, unpacked somewhere outside the repository, then
//   node crates/icons/draw/tools.mjs <the unpacked package>
// and for what one product alone draws, from tables of its own in the same form:
//   node crates/icons/draw/tools.mjs <the unpacked package> scripts/icons crates/<app>/assets/icons
//
// tools.tsv: the icons that are Kubai's (MIT), each under the name the window
// and the toolkit ask for it by, in outline or filled, and in `without` the parts
// of it that are left out. own.tsv: the ones Kubai has none of, or has one that
// does not look well at the size it is used, drawn here in its hand on 24 units:
// lines (own.mjs), dots, solid shapes, and a `tint`, a shape in a fifth of the ink
// under them. `on` is what is drawn on the shape its lines close, and is cut out
// of it where it is filled in; `fx` is for motion.mjs.
// on.txt: what a switch wears filled while it is on. A table that is not there
// has nothing in it. A name is in one table alone.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { STROKE, laid, taken, own } from './own.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const from = resolve(process.argv[2] ?? '.');
const tables = process.argv[3] ? resolve(process.argv[3]) : here;
const out = process.argv[4] ? resolve(process.argv[4]) : join(here, '../assets/icons');
const lines = (name) => (existsSync(join(tables, name)) ? readFileSync(join(tables, name), 'utf8').trim().split('\n') : []);
const rows = (name) => lines(name).slice(1).map((l) => l.split('\t'));
const load = async (path) => import(pathToFileURL(`${from}/dist/${path}`));
const { lineStill } = await load('line.js');
const kubai = async (name) => (await load(`line/icons/${name}.js`)).default;

const put = (icon, svg) => {
  mkdirSync(dirname(join(out, `${icon}.svg`)), { recursive: true });
  writeFileSync(join(out, `${icon}.svg`), svg + '\n');
};
let n = 0;
for (const [icon, name, variant, without] of rows('tools.tsv')) {
  put(icon, lineStill(taken((await kubai(name)).line, without), { s: STROKE, variant, id: 'i' }));
  n++;
}
const both = rows('own.tsv').map(([icon]) => icon).filter((icon) => rows('tools.tsv').some(([name]) => name === icon));
if (both.length) throw new Error(`in both tables: ${both.join(', ')}`);
const ours = Object.fromEntries(rows('own.tsv').map((row) => [row[0], own(row)]));
for (const { icon, under, drawing } of Object.values(ours)) {
  put(icon, laid(lineStill(drawing, { s: STROKE, variant: 'outline', id: 'i' }), under));
  n++;
}
// What a switch wears while it is on.
const on = lines('on.txt');
const table = Object.fromEntries(rows('tools.tsv').map(([icon, ...row]) => [icon, row]));
for (const icon of on) put(`on/${icon}`, lineStill(ours[icon]?.drawing ?? taken((await kubai(table[icon][0])).line, table[icon][2]), { s: STROKE, variant: 'fill', id: 'i' }));
console.log(`${n} icons, ${on.length} of them filled too`);
