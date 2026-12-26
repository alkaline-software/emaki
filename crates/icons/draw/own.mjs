// The icons of own.tsv, as Kubai has its own: parts in one order, each with a
// name (`key`) a motion can call. tools.mjs draws them and motion.mjs moves them.
//
// `lines` is a path, or where a part moves by itself or is drawn in another way,
// the parts in Kubai's own form (`o` in the package's files), as JSON: `key`, `d`
// and `k`, which is `line` where it is not said, `shell` for a line that is filled
// in where the icon is, `solid`, or `faint` for a line in a quarter of the ink
// that stays where it is, and `on` for what is drawn on a shell. A part named
// `slash` is Kubai's own stroke through an icon and needs no `d`.
export const STROKE = 1.75;
const GAP = 3.3;
const SLASH = { k: 'line', d: 'M4.207 4.207L19.793 19.793', cut: { d: 'M4.119 2.881L21.119 19.881', w: GAP } };
const round = (dots) => dots.split(' ').filter(Boolean).map((dot) => { const [x, y] = dot.split(',').map(Number); return `M${x - 1.05} ${y}A1.05 1.05 0 1 1 ${x + 1.05} ${y}A1.05 1.05 0 1 1 ${x - 1.05} ${y}Z`; }).join('');

// One row: its name, what stands under it and never moves, and what `line` of the
// package takes.
export const own = ([icon, lines = '', dots = '', solid = '', fx = '', on = '', tint = '']) => {
  const said = lines.startsWith('[') ? JSON.parse(lines) : [{ key: 'lines', k: on ? 'shell' : 'line', d: lines }].filter((part) => part.d);
  const under = (tint && `<path d="${tint}" fill="currentColor" fill-opacity="0.2"/>`) + said.filter((part) => part.k === 'faint').map((part) => `<path d="${part.d}" stroke="currentColor" stroke-opacity="0.28" stroke-width="${STROKE}" stroke-linecap="round" stroke-linejoin="round"/>`).join('');
  const parts = [...said.filter((part) => part.k !== 'faint'), { key: 'dots', k: 'solid', d: round(dots) }, { key: 'solid', k: 'solid', d: solid }, { key: 'on', on: 'lines', d: on }]
    .map((part, i) => ({ k: 'line', part: `#${i}`, ...(part.key === 'slash' && SLASH), ...part }))
    .filter((part) => part.d);
  const drawn = { o: parts, f: parts, x: [], a: [] };
  return { icon, under, drawing: { name: icon, w: { 2: drawn, 1.5: drawn, 2.5: drawn }, ...(fx && { fx: JSON.parse(fx) }) } };
};
// What stands under an icon goes before its first part.
export const laid = (svg, under) => (under ? svg.replace(/(<svg[^>]*>)/, (head) => head + under) : svg);

// One of Kubai's as it is drawn here: less the parts that are left out of it, and
// the gap a stroke through it opens beside it brought to our stroke. Kubai's is for
// a stroke of 2, and at 1.75 it left a hair of light on the stroke's other side.
export const taken = (line, without = '') => {
  const out = without.split(' ');
  const left = (parts) => parts.filter((part) => !out.includes(part.key)).map((part) => (part.cut ? { ...part, cut: { ...part.cut, w: GAP } } : part));
  return { ...line, w: Object.fromEntries(Object.entries(line.w).map(([s, w]) => [s, { ...w, o: left(w.o), f: left(w.f) }])) };
};
