// The large icons, in Kubai's layered style, for a page or a card with one thing
// to say.
//   node crates/icons/draw/scenes.mjs <the unpacked kubai-icons package> <kubai-icons-static, unpacked>
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const [from, still] = [resolve(process.argv[2]), resolve(process.argv[3])];
const { tint, rgb } = await import(pathToFileURL(`${from}/dist/color.js`));
const out = join(dirname(fileURLToPath(import.meta.url)), '../assets/scenes');
// Amber for what waits on the person, red for what went wrong, blue for the rest.
const SCENES = { locked: ['lock', '#B7791F'], unopened: ['file-x', '#C2413B'], unsaved: ['save', '#3F78B8'], discard: ['trash', '#B7791F'], signin: ['user-lock', '#B7791F'], branch: ['git-branch', '#3F78B8'], clean: ['circle-check', '#3F78B8'], nothing: ['search', '#3F78B8'], shelved: ['archive', '#3F78B8'] };
// The badge's own ink, and what a mask is written in, keep their colors.
const KEPT = /^#(000|fff|ffffff|33363d)$/i;
mkdirSync(out, { recursive: true });
for (const [name, [icon, color]] of Object.entries(SCENES)) {
  const shade = rgb(tint('#8AB6FF', rgb(color))).map((v) => (v / 255).toFixed(4));
  const svg = readFileSync(`${still}/svg/${icon}.svg`, 'utf8')
    .replace(/#[0-9a-f]{6}\b|#[0-9a-f]{3}\b/gi, (c) => (KEPT.test(c) ? c : tint(c, rgb(color))))
    .replace('0 0 0 0 0.5412 0 0 0 0 0.7137 0 0 0 0 1 ', `0 0 0 0 ${shade[0]} 0 0 0 0 ${shade[1]} 0 0 0 0 ${shade[2]} `);
  writeFileSync(`${out}/${name}.svg`, svg.trim() + '\n');
}
console.log(Object.keys(SCENES).length, 'scenes');
