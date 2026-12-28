// The motions of the icons that move, taken from Kubai's own a sixtieth of a
// second apart, in a browser without a window. After tools.mjs, with the same
// arguments.
//   node crates/icons/draw/motion.mjs <the unpacked package> [<tables> <assets/icons>]
//
// motion.txt names them, by the names of tools.tsv or own.tsv; one that on.txt
// has too is taken filled as well. One of own.tsv says in its
// `fx` how it moves, as Kubai says it of the icon nearest to it (`fx` in its file).
// A file is the icon with {0}, {1} … where something
// changes, then a line a frame of what stands there, by tabs. The last frame is
// followed by the icon at rest.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { STROKE, own, taken } from './own.mjs';

const from = resolve(process.argv[2] ?? '.');
const here = dirname(fileURLToPath(import.meta.url));
const tables = process.argv[3] ? resolve(process.argv[3]) : here;
const out = join(process.argv[4] ? resolve(process.argv[4]) : join(here, '../assets/icons'), 'motion');
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const list = (name) => (existsSync(join(tables, name)) ? readFileSync(join(tables, name), 'utf8').trim().split('\n') : []);
const table = Object.fromEntries(list('tools.tsv').slice(1).map((l) => l.split('\t')));
const ours = Object.fromEntries(list('own.tsv').slice(1).map((l) => l.split('\t')).filter((row) => row[4]).map((row) => [row[0], own(row)]));
// The ones of Kubai's that are changed as they are taken.
for (const [icon, name, , without] of list('tools.tsv').slice(1).map((l) => l.split('\t'))) {
  const { line } = (await import(pathToFileURL(`${from}/dist/line/icons/${name}.js`))).default;
  if (!without && !Object.values(line.w).some((w) => w.o.some((part) => part.cut))) continue;
  ours[icon] = { icon, under: '', drawing: taken(line, without) };
  table[icon] = icon;
}
const filled = new Set(list('on.txt'));
const wanted = list('motion.txt').flatMap((icon) => [[icon, table[icon] ?? icon, 'outline'], ...(filled.has(icon) ? [[`on-${icon}`, table[icon] ?? icon, 'fill']] : [])]);
mkdirSync(out, { recursive: true });

const page = `<!doctype html><body><script type="module">
import { createIcon } from '/api.js'; import { attach } from '/line-motion.js';
window.take = async (name, variant) => {
  const icon = (await import('/line/icons/' + name + '.js')).default;
  const svg = createIcon(icon, { strokeWidth: ${STROKE}, variant, trigger: 'none', id: 'i' });
  document.body.replaceChildren(svg);
  const player = attach(svg, icon.line.fx), frames = [];
  for (let at = 1000 / 60; at < player.length; at += 1000 / 60) {
    player.at(at);
    const still = svg.cloneNode(true), live = svg.querySelectorAll('path');
    // A part of a line is said in the line's own length: pathLength is not
    // read by what draws these.
    still.querySelectorAll('path').forEach((p, i) => {
      const by = p.closest('[stroke-dasharray]');
      if (by && p.hasAttribute('pathLength')) { const long = live[i].getTotalLength(); p.setAttribute('stroke-dasharray', (parseFloat(by.getAttribute('stroke-dasharray')) * long).toFixed(2) + ' ' + (long + 9).toFixed(2)); }
      p.removeAttribute('pathLength');
    });
    still.querySelectorAll('g[stroke-dasharray]').forEach((g) => g.removeAttribute('stroke-dasharray'));
    still.querySelectorAll('*').forEach((e) => ['data-l', 'data-vc'].forEach((a) => e.removeAttribute(a)));
    frames.push(still.innerHTML.replace(/kl-clip-[a-z0-9]+/g, 'clip').replace(/var[(]--[a-z-]+, ?currentColor[)]/g, 'currentColor'));
  }
  return JSON.stringify(frames);
};
</script>`;
const types = { js: 'text/javascript', html: 'text/html' };
const server = createServer((q, a) => {
  if (q.url === '/') return a.writeHead(200, { 'content-type': types.html }).end(page);
  const mine = ours[q.url.match(/^\/line\/icons\/(.+)\.js$/)?.[1]];
  if (mine) return a.writeHead(200, { 'content-type': types.js }).end(`import{line}from'/line.js';export default line(${JSON.stringify(mine.icon)},${JSON.stringify(mine.drawing)})`);
  let file;
  try { file = readFileSync(join(from, 'dist', new URL(q.url, 'http://x').pathname)); } catch { return a.writeHead(404).end(); }
  a.writeHead(200, { 'content-type': types.js }).end(file);
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const profile = mkdtempSync(join(tmpdir(), 'icons-'));
const browser = spawn(chrome, ['--headless=new', `--user-data-dir=${profile}`, '--remote-debugging-port=0', `http://127.0.0.1:${server.address().port}/`], { stdio: ['ignore', 'ignore', 'pipe'] });
// It goes with this script, however that ends.
process.on('exit', () => browser.kill());
for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(s, () => process.exit(1));
try {
  const port = await new Promise((r, no) => { let s = ''; browser.stderr.on('data', (d) => { s += d; const m = s.match(/127\.0\.0\.1:(\d+)\/devtools/); if (m) r(m[1]); }); setTimeout(() => no(new Error('the browser did not start')), 15000); });
  let tab;
  for (let i = 0; i < 50 && !tab; i++) { tab = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page' && t.url.startsWith('http')); if (!tab) await new Promise((r) => setTimeout(r, 100)); }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const waits = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); waits.get(d.id)?.(d.result); };
  const ask = (expression) => new Promise((r) => { waits.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
  for (let i = 0; i < 50 && (await ask('typeof take')).result.value !== 'function'; i++) await new Promise((r) => setTimeout(r, 100));
  let bytes = 0;
  for (const [file, name, variant] of wanted) {
    const got = await ask(`take(${JSON.stringify(name)}, ${JSON.stringify(variant)})`);
    if (!got.result.value) throw new Error(`${name}: ${got.exceptionDetails?.exception?.description ?? 'nothing came'}`);
    const split = JSON.parse(got.result.value).map((f) => f.split('"'));
    if (split.some((f) => f.length !== split[0].length)) throw new Error(`${name}: its frames are not of one shape`);
    const change = split[0].map((_, i) => i).filter((i) => split.some((f) => f[i] !== split[0][i]));
    const base = split[0].map((part, i) => (change.includes(i) ? `{${change.indexOf(i)}}` : part)).join('"');
    const text = [`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none">${ours[name]?.under ?? ''}${base}</svg>`, ...split.map((f) => change.map((i) => f[i]).join('\t'))].join('\n') + '\n';
    writeFileSync(`${out}/${file}.txt`, text);
    bytes += text.length;
    console.log(file, split.length, 'frames,', change.length, 'changing,', text.length);
  }
  console.log(wanted.length, 'motions,', Math.round(bytes / 1024), 'KB');
} finally {
  const gone = new Promise((r) => browser.once('exit', r));
  browser.kill();
  await gone;
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  server.close();
}
process.exit(0);
