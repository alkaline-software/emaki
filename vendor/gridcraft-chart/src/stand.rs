//! Charts that stand in a box seen from a side: how the box is turned, its walls and what is written along its edges, and the columns, bars, lines and areas in it. (Studio addition.)
//!
//! Everything has its place in the box: across, up and back, each from 0 to 1. `Eye` says where that is on the page. Measured on Excel 16's own drawings of charts made for it.

use gridcraft_model::{Chart, ChartEye, ColumnShape};

use crate::axis::{Fmt, Scale};
use crate::deep::lit;
use crate::render::{on, Bx, Ctx, AXIS, GRID, LABEL_SIZE, TEXT};
use crate::{ChartData, HAlign, Prim, Rgba, VAlign};

type At = [f32; 3];

/// How a chart's box is seen. With right angles its front is drawn as it is and its depth goes off at a slant; without, it is turned and tilted, and what is far is smaller.
pub(crate) struct Eye {
    /// The sines and cosines of how far it is turned and tilted.
    turn: (f32, f32),
    tilt: (f32, f32),
    straight: bool,
    /// How far off the eye is, where what is far is smaller.
    far: Option<f32>,
    size: At,
    scale: f32,
    middle: (f32, f32),
    /// Where the eye is, by the box's own measure.
    pub cam: At,
}

impl Eye {
    /// The box in a room of the page. `back` is how deep it is by what its categories take, which go up where `lies`.
    pub fn new(view: &ChartEye, back: f32, lies: bool, room: Bx) -> Eye {
        let around = (f32::from(view.around) + 180.).rem_euclid(360.) - 180.;
        let up = f32::from(view.up).clamp(-90., 90.);
        let turn = if view.straight { around.clamp(-90., 90.) } else { around }.to_radians().sin_cos();
        let tilt = up.to_radians().sin_cos();
        let back = back * f32::from(view.deep.clamp(20, 2000)) / 100.;
        let high = view.high.map(|h| f32::from(h.clamp(5, 500)) / 100.);
        let (sx, sy) = (turn.0.abs(), tilt.0.abs());
        // As it stands with right angles, which is as large as its room lets it be, unless the chart says how high it is.
        let (mut w, mut h) = if lies {
            let h = room.h / (1. + back * sy);
            ((room.w - back * h * sx).max(room.w * 0.3), h)
        } else {
            let w = room.w / (1. + back * sx);
            (w, room.h - back * w * sy)
        };
        if !lies && h < room.h * 0.3 {
            (w, h) = (room.h * 0.7 / (back * sy).max(1e-3), room.h * 0.3);
        }
        if let Some(high) = high {
            let deep = back * if lies { high } else { 1. };
            w = (room.w / (1. + deep * sx)).min(room.h / (high + deep * sy));
            h = w * high;
        }
        let size = [w, h, back * if lies { h } else { w }];
        let round = size.iter().map(|s| s * s).sum::<f32>().sqrt() / 2.;
        let far = (!view.straight && view.lens > 0).then(|| round * (1. + 0.57 / (f32::from(view.lens.min(150)) / 2.).to_radians().tan()));
        let toward = if view.straight { [turn.0, tilt.0, -1.] } else { [tilt.1 * turn.0, tilt.0, -tilt.1 * turn.1] };
        let off = far.unwrap_or(round * 1e4);
        let cam = std::array::from_fn(|i| 0.5 + toward[i] * off / size[i].max(1e-3));
        let mut eye = Eye { turn, tilt, straight: view.straight, far, size, scale: 1., middle: (0., 0.), cam };
        let ends: Vec<(f32, f32)> = (0..8).map(|n| eye.seen([(n & 1) as f32, (n >> 1 & 1) as f32, (n >> 2) as f32])).collect();
        let span = |of: fn(&(f32, f32)) -> f32| ends.iter().map(of).fold((f32::MAX, f32::MIN), |(a, z), v| (a.min(v), z.max(v)));
        let (x, y) = (span(|p| p.0), span(|p| p.1));
        eye.scale = (room.w / (x.1 - x.0).max(1e-3)).min(room.h / (y.1 - y.0).max(1e-3));
        eye.middle = (room.cx() - (x.0 + x.1) / 2. * eye.scale, room.cy() - (y.0 + y.1) / 2. * eye.scale);
        eye
    }

    /// A place of the box as it is seen, before it is put on the page.
    fn seen(&self, at: At) -> (f32, f32) {
        let [x, y, z]: At = std::array::from_fn(|i| (at[i] - 0.5) * self.size[i]);
        if self.straight {
            return (x + z * self.turn.0, -(y + z * self.tilt.0));
        }
        let (x, z) = (x * self.turn.1 + z * self.turn.0, z * self.turn.1 - x * self.turn.0);
        let (y, z) = (y * self.tilt.1 + z * self.tilt.0, z * self.tilt.1 - y * self.tilt.0);
        let by = self.far.map_or(1., |f| f / (f + z).max(f * 0.05));
        (x * by, -y * by)
    }

    pub fn put(&self, at: At) -> [f32; 2] {
        let (x, y) = self.seen(at);
        [self.middle.0 + x * self.scale, self.middle.1 + y * self.scale]
    }

    /// The end of the box that is nearer the eye, 0 or 1, one way through it.
    pub fn near(&self, way: usize) -> f32 {
        if self.cam[way] < 0.5 { 0. } else { 1. }
    }

    /// So many parts one way through it, the farthest from the eye first.
    pub fn order(&self, n: usize, way: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        let off = |i: &usize| ((*i as f32 + 0.5) / n as f32 - self.cam[way]).abs();
        all.sort_by(|a, b| off(b).total_cmp(&off(a)));
        all
    }
}

/// What is written along an edge of the box: how far along, and the words.
pub(crate) type Words = Vec<(f32, String)>;

/// Words along an edge, each beside its place and off the box, and no more of them than there is room for beside each other and what is `written` along the edges before, which a box turned far may bring to the same place.
fn along(ctx: &mut Ctx, eye: &Eye, a: At, b: At, words: &Words, most: f32, written: &mut Vec<[f32; 4]>) {
    let (pa, pb) = (eye.put(a), eye.put(b));
    let c = eye.put([0.5; 3]);
    let long = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
    if long < 1. {
        return;
    }
    let mut n = [-(pb[1] - pa[1]) / long, (pb[0] - pa[0]) / long];
    if (pa[0] + pb[0] - 2. * c[0]) * n[0] + (pa[1] + pb[1] - 2. * c[1]) * n[1] < 0. {
        n = [-n[0], -n[1]];
    }
    let h = if n[0] > 0.35 { HAlign::Left } else if n[0] < -0.35 { HAlign::Right } else { HAlign::Center };
    let v = if n[0].abs() > 0.35 { VAlign::Middle } else if n[1] > 0. { VAlign::Top } else { VAlign::Bottom };
    let off = if n[0].abs() > 0.35 && n[1].abs() > 0.35 { 8. } else { 4. };
    let words: Vec<(f32, String)> = words.iter().map(|(t, w)| (*t, ctx.fit(w, LABEL_SIZE, most))).collect();
    let wide = words.iter().map(|w| ctx.tw(&w.1, LABEL_SIZE)).fold(0., f32::max) + 6.;
    let mut last: Option<[f32; 2]> = None;
    for (t, w) in &words {
        let p = eye.put(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t));
        if last.is_some_and(|l| (p[0] - l[0]).abs() < wide && (p[1] - l[1]).abs() < LABEL_SIZE * 0.95) {
            continue;
        }
        let (x, y, long) = (p[0] + n[0] * off, p[1] + n[1] * off, ctx.tw(w, LABEL_SIZE));
        let left = match h { HAlign::Left => x, HAlign::Center => x - long / 2., HAlign::Right => x - long };
        let top = match v { VAlign::Top => y, VAlign::Middle => y - LABEL_SIZE / 2., VAlign::Bottom => y - LABEL_SIZE };
        let own = [left, top, left + long, top + LABEL_SIZE];
        if written.iter().any(|o| own[0] < o[2] + 2. && o[0] < own[2] + 2. && own[1] < o[3] && o[1] < own[3]) {
            continue;
        }
        written.push(own);
        last = Some(p);
        ctx.text(x, y, w, LABEL_SIZE, TEXT, h, v);
    }
}

/// The box a chart stands in, seen by an eye.
pub(crate) struct Walls<'a> {
    pub values: &'a Words,
    pub names: &'a Words,
    /// The series, where they stand one behind another.
    pub rows: &'a Words,
    pub lies: bool,
    pub grid: bool,
}

impl Walls<'_> {
    /// The box in its area, with room left beside it for what is written along it.
    pub fn eye(&self, ctx: &Ctx, view: &ChartEye, back: f32, area: Bx) -> Eye {
        let most = |w: &Words| w.iter().map(|w| ctx.tw(&w.1, LABEL_SIZE)).fold(0f32, f32::max);
        let (up, foot) = if self.lies { (self.names, self.values) } else { (self.values, self.names) };
        let around = (f32::from(view.around) + 180.).rem_euclid(360.) - 180.;
        let front = view.straight || around.abs() < 90.;
        // What goes along the foot is beside it once it is turned far.
        let steep = if view.straight || around.to_radians().sin().abs() < 0.4 { 0. } else { most(foot) };
        let (a, b) = (most(up).max(steep), most(self.rows).max(steep));
        let ends = if self.lies { most(foot) / 2. } else { 0. };
        let of = |w: f32| if w > 0. { (w + 10.).min(area.w * 0.25) } else { 4. };
        let (left, right) = if front { (of(a), of(b).max(ends)) } else { (of(b).max(ends), of(a)) };
        let foot = LABEL_SIZE * 1.4 + 4.;
        Eye::new(view, back, self.lies, Bx { x: area.x + left, y: area.y + 5., w: (area.w - left - right).max(5.), h: (area.h - foot - 5.).max(5.) })
    }

    pub fn draw(&self, ctx: &mut Ctx, eye: &Eye, most: f32) {
        let (near, side) = (eye.near(2), eye.near(0));
        let (far, wall) = (1. - near, 1. - side);
        // The foot, and the values' lines on the walls that are behind.
        let foot = |x: f32, z: f32| eye.put([x, 0., z]);
        // Seen from under, its outer edges are the far ones.
        let (front, beside) = if eye.cam[1] < 0. { (far, wall) } else { (near, side) };
        ctx.line(vec![foot(wall, near), foot(wall, far), foot(side, far), foot(side, near)], GRID, 0.75);
        if self.grid {
            for (v, _) in self.values {
                let pts = if self.lies { vec![eye.put([*v, 0., near]), eye.put([*v, 0., far]), eye.put([*v, 1., far])] } else { vec![eye.put([wall, *v, near]), eye.put([wall, *v, far]), eye.put([side, *v, far])] };
                ctx.line(pts, GRID, 0.75);
            }
        }
        // What goes up is written at the outermost of the two edges where the categories begin.
        let (a, b) = (eye.put([0., 0., 0.])[0], eye.put([0., 0., 1.])[0]);
        let out = eye.put([0., 0., 0.5])[0] < eye.put([0.5, 0., 0.5])[0];
        let edge = if (a - b).abs() < 0.5 { near } else if (a < b) == out { 0. } else { 1. };
        let (up, along_foot) = if self.lies { (self.names, self.values) } else { (self.values, self.names) };
        ctx.line(vec![eye.put([0., 1., edge]), eye.put([0., 0., edge])], AXIS, 0.75);
        ctx.line(vec![foot(0., front), foot(1., front)], AXIS, 0.75);
        let mut written = vec![];
        along(ctx, eye, [0., 0., edge], [0., 1., edge], up, most, &mut written);
        along(ctx, eye, [0., 0., front], [1., 0., front], along_foot, most, &mut written);
        if !self.rows.is_empty() {
            ctx.line(vec![foot(beside, near), foot(beside, far)], AXIS, 0.75);
            along(ctx, eye, [beside, 0., 0.], [beside, 0., 1.], self.rows, most, &mut written);
        }
    }
}

/// What a series is in the box.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Part {
    /// A column, by which of its group it is.
    Column(usize),
    Line,
    Area,
}

pub(crate) struct Stand<'a> {
    pub data: &'a ChartData,
    pub chart: &'a Chart,
    pub parts: &'a [Part],
    /// From where to where each value goes.
    pub spans: &'a [Vec<Option<(f64, f64)>>],
    pub names: &'a [String],
    pub scale: Scale,
    pub fmt: &'a Fmt,
    pub lies: bool,
    /// How many columns a group has, the room between two groups by a column, and how far each is moved on from the one before.
    pub group: (usize, f32, f32),
}

/// Of a series' part of the depth, where what stands in it begins and ends: Excel leaves one and a half times as much as it takes.
const WITHIN: (f32, f32) = (0.3, 0.7);

impl Stand<'_> {
    pub fn draw(&self, ctx: &mut Ctx, view: &ChartEye, area: Bx) {
        let n = self.names.len().max(1);
        let series = self.data.series.len().min(self.parts.len()).max(1);
        let apart = self.chart.more.ranks || self.chart.kind == gridcraft_model::ChartKind::Area || self.parts.iter().all(|p| *p == Part::Line);
        let rows = if apart { series } else { 1 };
        // Its categories begin and end at the box's sides where nothing but areas stands in it.
        let edge = n > 1 && !self.lies && (self.data.ways.edge || self.parts.iter().all(|p| *p == Part::Area));
        let along = |j: usize| if edge { j as f32 / (n - 1) as f32 } else { (j as f32 + 0.5) / n as f32 };
        let (count, gap, on_by) = self.group;
        let count = if apart { 1 } else { count.max(1) };
        let across = 1. + (count - 1) as f32 * on_by;
        let one = 1. / (across + gap);
        // A column is as deep as it is wide, and a series that is none takes as much as a category.
        let deep = if self.parts.iter().any(|p| matches!(p, Part::Column(_))) { one / (WITHIN.1 - WITHIN.0) } else { 1. };
        let values: Words = self.scale.ticks().into_iter().map(|v| (self.scale.frac(v), self.fmt.format(v, Some(self.scale.step)))).collect();
        let names: Words = self.names.iter().enumerate().map(|(j, t)| (along(j), t.clone())).collect();
        let ranks: Words = if apart { self.data.series.iter().take(series).enumerate().map(|(i, s)| ((i as f32 + 0.5) / rows as f32, s.name.clone())).collect() } else { vec![] };
        let walls = Walls { values: &values, names: &names, rows: &ranks, lies: self.lies, grid: self.chart.gridlines };
        let eye = walls.eye(ctx, view, deep * rows as f32 / n as f32, area);
        walls.draw(ctx, &eye, area.w * 0.25);
        let mut said = vec![];
        // How far from their foot the values go together where they stand on one another, and the farthest there is.
        let zero = self.scale.frac(0.).clamp(0., 1.);
        let reach = |i: usize, j: usize| -> f32 {
            let own = |i: usize| self.spans[i].get(j).copied().flatten().map_or(0., |(_, t)| self.scale.frac(t) - zero);
            let mine = own(i);
            if !self.stacked() {
                return mine.abs();
            }
            (0..series).map(own).filter(|v| *v * mine > 0.).fold(0f32, |a, v| a.max(v.abs()))
        };
        let most = (0..series).filter(|i| matches!(self.parts[*i], Part::Column(_))).flat_map(|i| (0..n).map(move |j| (i, j))).map(|(i, j)| reach(i, j)).fold(0f32, f32::max);
        for row in eye.order(rows, 2) {
            let deep = [(row as f32 + WITHIN.0) / rows as f32, (row as f32 + WITHIN.1) / rows as f32];
            let here = |i: &usize| !apart || *i == row;
            for i in (0..series).filter(here).filter(|i| self.parts[*i] == Part::Area) {
                self.area(ctx, &eye, i, &along, deep);
            }
            let mut blocks = vec![];
            for i in (0..series).filter(here) {
                let Part::Column(slot) = self.parts[i] else { continue };
                let k = if apart { 0 } else { slot } as f32;
                for (j, span) in self.spans[i].iter().enumerate().take(n) {
                    let Some((b, t)) = span else { continue };
                    let (b, t) = (self.scale.frac(*b), self.scale.frac(*t));
                    let from = (j as f32 + 0.5 + (k * on_by - across / 2.) * one) / n as f32;
                    let wide = [from, from + one / n as f32];
                    let high = [b.min(t), b.max(t)];
                    let ink = self.data.ways.own.get(i).and_then(|o| o.iter().find(|p| p.0 == j)).map_or(self.data.series[i].color, |p| p.1);
                    let ways = if self.lies { [high, wide, deep] } else { [wide, high, deep] };
                    if let Some(words) = ctx.said(self.chart, self.data, i, j, self.data.series[i].values.get(j).copied().flatten(), None) {
                        said.push(self.label(&eye, i, ways, t < b, words));
                    }
                    let shape = self.chart.shape_of(i);
                    let end = match shape {
                        ColumnShape::Box | ColumnShape::Cylinder => f32::INFINITY,
                        ColumnShape::Cone | ColumnShape::Pyramid => reach(i, j),
                        ColumnShape::ConeToMax | ColumnShape::PyramidToMax => most,
                    };
                    let wide = |at: f32| if end.is_infinite() { 1. } else { (1. - (at - zero).abs() / end.max(1e-6)).clamp(0., 1.) };
                    blocks.push((ways, ink, shape, [wide(high[0]), wide(high[1])]));
                }
            }
            let off = |b: &[[f32; 2]; 3], way: usize| ((b[way][0] + b[way][1]) / 2. - eye.cam[way]).abs();
            blocks.sort_by(|a, b| off(&b.0, 0).total_cmp(&off(&a.0, 0)).then(off(&b.0, 1).total_cmp(&off(&a.0, 1))));
            for (ways, ink, shape, ends) in blocks {
                match shape {
                    ColumnShape::Box => block(ctx, &eye, ways, ink),
                    _ => solid(ctx, &eye, ways, usize::from(!self.lies), ends, matches!(shape, ColumnShape::Pyramid | ColumnShape::PyramidToMax), ink),
                }
            }
            for i in (0..series).filter(here).filter(|i| self.parts[*i] == Part::Line) {
                self.line(ctx, &eye, i, &along, deep);
                for (j, span) in self.spans[i].iter().enumerate().take(n) {
                    if let (Some((_, t)), Some(words)) = (span, ctx.said(self.chart, self.data, i, j, self.data.series[i].values.get(j).copied().flatten(), None)) {
                        let p = eye.put([along(j), self.scale.frac(*t), (deep[0] + deep[1]) / 2.]);
                        said.push(([p[0], p[1] - 5.], words, TEXT, HAlign::Center, VAlign::Bottom));
                    }
                }
            }
        }
        for (p, words, ink, h, v) in said {
            ctx.lines(p[0], p[1], &words, ink, h, v);
        }
    }

    /// Where a column's label is: over its end, and in the middle of its front where others stand on it.
    fn label(&self, eye: &Eye, i: usize, ways: [[f32; 2]; 3], down: bool, words: String) -> ([f32; 2], String, Rgba, HAlign, VAlign) {
        let mid = |w: [f32; 2]| (w[0] + w[1]) / 2.;
        let z = ways[2][eye.near(2) as usize];
        if self.spans[i].iter().flatten().any(|s| s.0 != 0.) || self.stacked() {
            return (eye.put([mid(ways[0]), mid(ways[1]), z]), words, on(self.data.series[i].color), HAlign::Center, VAlign::Middle);
        }
        let end = usize::from(!down);
        if self.lies {
            let p = eye.put([ways[0][end], mid(ways[1]), z]);
            return ([p[0] + if down { -3. } else { 3. }, p[1]], words, TEXT, if down { HAlign::Right } else { HAlign::Left }, VAlign::Middle);
        }
        let p = eye.put([mid(ways[0]), ways[1][end], mid(ways[2])]);
        ([p[0], p[1] + if down { 2. } else { -2. }], words, TEXT, HAlign::Center, if down { VAlign::Top } else { VAlign::Bottom })
    }

    fn stacked(&self) -> bool {
        use gridcraft_model::ChartKind::*;
        matches!(self.chart.kind, ColumnStacked | ColumnStacked100 | BarStacked | BarStacked100)
    }

    /// The points of a series that has one after another, each as how far along it is and how high from and to.
    fn runs(&self, i: usize, along: &dyn Fn(usize) -> f32) -> Vec<Vec<[f32; 3]>> {
        let step = (self.spans[i].len() / 2000).max(1);
        let all: Vec<Option<[f32; 3]>> = self.spans[i].iter().enumerate().step_by(step).map(|(j, s)| s.map(|(b, t)| [along(j), self.scale.frac(b), self.scale.frac(t)])).collect();
        all.split(|p| p.is_none()).map(|r| r.iter().flatten().copied().collect::<Vec<_>>()).filter(|r| !r.is_empty()).collect()
    }

    fn line(&self, ctx: &mut Ctx, eye: &Eye, i: usize, along: &dyn Fn(usize) -> f32, deep: [f32; 2]) {
        for run in self.runs(i, along) {
            ribbon(ctx, eye, &run.iter().map(|p| [p[0], p[2]]).collect::<Vec<_>>(), deep, self.data.series[i].color);
        }
    }

    fn area(&self, ctx: &mut Ctx, eye: &Eye, i: usize, along: &dyn Fn(usize) -> f32, deep: [f32; 2]) {
        let ink = self.data.series[i].color;
        for run in self.runs(i, along) {
            let (Some(first), Some(last)) = (run.first(), run.last()) else { continue };
            if eye.cam[1] < 0. {
                ribbon(ctx, eye, &run.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>(), deep, lit(ink, -0.3));
            }
            ribbon(ctx, eye, &run.iter().map(|p| [p[0], p[2]]).collect::<Vec<_>>(), deep, ink);
            let cap = |ctx: &mut Ctx, p: &[f32; 3]| {
                let at = |v: f32, z: f32| eye.put([p[0], v, z]);
                ctx.out.push(Prim::Polygon { pts: vec![at(p[1], deep[0]), at(p[2], deep[0]), at(p[2], deep[1]), at(p[1], deep[1])], fill: lit(ink, -0.38), stroke: Some((lit(ink, -0.38), 0.5)) });
            };
            if eye.cam[0] < first[0] {
                cap(ctx, first);
            }
            if eye.cam[0] > last[0] {
                cap(ctx, last);
            }
            let z = deep[eye.near(2) as usize];
            let mut pts: Vec<[f32; 2]> = run.iter().map(|p| eye.put([p[0], p[2], z])).collect();
            pts.extend(run.iter().rev().map(|p| eye.put([p[0], p[1], z])));
            if pts.len() > 2 {
                // Its own edge covers that of the band behind it.
                ctx.out.push(Prim::Polygon { pts, fill: ink, stroke: Some((ink, 0.75)) });
            }
        }
    }
}

/// A band as deep as a series, over a line: what rises is lighter than what falls.
fn ribbon(ctx: &mut Ctx, eye: &Eye, line: &[[f32; 2]], deep: [f32; 2], ink: Rgba) {
    for n in eye.order(line.len().saturating_sub(1), 0) {
        let (a, b) = (line[n], line[n + 1]);
        let fill = lit(ink, if b[1] > a[1] { -0.3 } else { -0.12 });
        let at = |p: [f32; 2], z: usize| eye.put([p[0], p[1], deep[z]]);
        ctx.out.push(Prim::Polygon { pts: vec![at(a, 0), at(a, 1), at(b, 1), at(b, 0)], fill, stroke: Some((lit(fill, -0.1), 0.5)) });
    }
}

/// A box in the box: the sides of it that are turned to the eye.
fn block(ctx: &mut Ctx, eye: &Eye, ways: [[f32; 2]; 3], ink: Rgba) {
    let mut side = |way: usize, end: usize, by: f32| {
        let (a, b) = ((way + 1) % 3, (way + 2) % 3);
        let pts = [(0, 0), (1, 0), (1, 1), (0, 1)]
            .iter()
            .map(|(i, j)| {
                let mut at = [0.; 3];
                (at[way], at[a], at[b]) = (ways[way][end], ways[a][*i], ways[b][*j]);
                eye.put(at)
            })
            .collect();
        ctx.out.push(Prim::Polygon { pts, fill: lit(ink, by), stroke: None });
    };
    // Its foot, its top, its two sides, and its front or its back, which is all in the light.
    for (way, dark) in [(1, [-0.6, -0.18]), (0, [-0.45, -0.38]), (2, [0., 0.])] {
        if eye.cam[way] < ways[way][0] {
            side(way, 0, dark[0]);
        } else if eye.cam[way] > ways[way][1] {
            side(way, 1, dark[1]);
        }
    }
}

/// The most sides a round thing is drawn with; one that is narrow on the page has fewer.
const ROUND: usize = 40;

/// A cylinder, a cone or a pyramid in the box, `up` the way it goes and `ends` how wide it is where it begins and ends that way: the sides of it that are turned to the eye, and the end that is.
fn solid(ctx: &mut Ctx, eye: &Eye, ways: [[f32; 2]; 3], up: usize, ends: [f32; 2], square: bool, ink: Rgba) {
    let (a, b) = if up == 1 { (0, 2) } else { (1, 2) };
    let half = |w: usize| ((ways[w][0] + ways[w][1]) / 2., (ways[w][1] - ways[w][0]) / 2.);
    let ((ma, ha), (mb, hb)) = (half(a), half(b));
    let corner = |t: f32, end: usize| {
        let mut at = [0.; 3];
        (at[up], at[a], at[b]) = (ways[up][end], ma + ha * ends[end] * t.cos(), mb + hb * ends[end] * t.sin());
        at
    };
    let wide = {
        let ends: Vec<[f32; 2]> = [0., 0.25, 0.5, 0.75].map(|t: f32| eye.put(corner(t * std::f32::consts::TAU, usize::from(ends[1] > ends[0])))).to_vec();
        (ends[0][0] - ends[2][0]).hypot(ends[0][1] - ends[2][1]).max((ends[1][0] - ends[3][0]).hypot(ends[1][1] - ends[3][1]))
    };
    let n = if square { 4 } else { (wide * 1.2).clamp(12., ROUND as f32) as usize };
    // A square has its corners past the circle, on those of its foot.
    let by = if square { std::f32::consts::SQRT_2 } else { 1. };
    let of = |i: usize, end: usize| {
        let t = (i as f32 + if square { 0.5 } else { 0. }) / n as f32 * std::f32::consts::TAU;
        let mut at = corner(t, end);
        (at[a], at[b]) = (ma + (at[a] - ma) * by, mb + (at[b] - mb) * by);
        at
    };
    // Which side of a plane the eye is on, and the middle of the thing: a side is seen where they are apart.
    let mut middle = [0.; 3];
    (middle[up], middle[a], middle[b]) = ((ways[up][0] + ways[up][1]) / 2., ma, mb);
    let seen = |p: At, q: At, r: At| {
        let less = |x: At, y: At| -> At { std::array::from_fn(|i| x[i] - y[i]) };
        let (u, v) = (less(q, p), less(r, p));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let on = |x: At| { let d = less(x, p); n[0] * d[0] + n[1] * d[1] + n[2] * d[2] };
        on(eye.cam) * on(middle) < 0.
    };
    // The light is from where the eye is, a little to the left.
    let toward = {
        let (x, z) = ((eye.cam[a] - ma) * eye.size[a], (eye.cam[b] - mb) * eye.size[b]);
        z.atan2(x) + if up == 1 { if eye.cam[b] < mb { -0.45 } else { 0.45 } } else { 0. }
    };
    let wider = usize::from(ends[1] > ends[0]);
    let turned = |i: usize| seen(of(i, wider), of(i + 1, wider), of(i, 1 - wider)) || seen(of(i, wider), of(i + 1, wider), of(i + 1, 1 - wider));
    let first = (0..n).find(|i| turned(*i) && !turned((i + n - 1) % n)).unwrap_or(0);
    let last = (first..first + n).take_while(|i| turned(i % n)).count() + first;
    // Each is drawn on to the last of them and the next over it, so nothing shows through where two meet.
    for i in first..last {
        let t = (i as f32 + if square { 1. } else { 0.5 }) / n as f32 * std::f32::consts::TAU;
        let shade = if square {
            // As the sides of a box: its front in the light, the two beside it in shade.
            if t.sin().abs() > 0.5 { 0. } else { -0.38 }
        } else {
            -0.36 + 0.42 * (t - toward).cos()
        };
        let pts: Vec<[f32; 2]> = (i..=last).map(|i| eye.put(of(i, wider))).chain((i..=last).rev().map(|i| eye.put(of(i, 1 - wider)))).collect();
        ctx.out.push(Prim::Polygon { pts, fill: lit(ink, shade.clamp(-0.5, 0.12)), stroke: None });
    }
    let end = if eye.cam[up] > ways[up][1] { 1 } else if eye.cam[up] < ways[up][0] { 0 } else { return };
    if ends[end] > 1e-3 {
        let pts = (0..n).map(|i| eye.put(of(i, end))).collect();
        let dark = if up == 1 { [-0.6, -0.18] } else { [-0.45, -0.38] };
        ctx.out.push(Prim::Polygon { pts, fill: lit(ink, dark[end]), stroke: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye(up: i16, around: u16, straight: bool) -> Eye {
        Eye::new(&ChartEye { up, around, straight, ..Default::default() }, 0.5, false, Bx { x: 10., y: 20., w: 300., h: 200. })
    }

    #[test]
    fn a_box_fills_its_room_and_leaves_it_nowhere() {
        for straight in [true, false] {
            for (up, around) in [(15, 20), (-30, 40), (20, 150), (45, 220), (15, 340), (0, 0), (90, 0), (20, 90)] {
                let e = eye(up, around, straight);
                let all: Vec<[f32; 2]> = (0..8).map(|n| e.put([(n & 1) as f32, (n >> 1 & 1) as f32, (n >> 2) as f32])).collect();
                let span = |i: usize| all.iter().map(|p| p[i]).fold((f32::MAX, f32::MIN), |(a, z), v| (a.min(v), z.max(v)));
                let (x, y) = (span(0), span(1));
                assert!(x.0 > 9.9 && x.1 < 310.1 && y.0 > 19.9 && y.1 < 220.1, "{up} {around} {straight}: {x:?} {y:?}");
                assert!((x.1 - x.0) > 299. || (y.1 - y.0) > 199., "{up} {around} {straight}");
            }
        }
    }

    fn drawn(shape: ColumnShape, kind: gridcraft_model::ChartKind, values: &[&[f64]], eye: ChartEye) -> Vec<Prim> {
        let mut chart = Chart { kind, ..Default::default() };
        chart.more = gridcraft_model::ChartMore { deep: Some((eye.up, eye.around)), view: Some(eye), shape, ..Default::default() };
        let series = values.iter().map(|v| crate::SeriesData { values: v.iter().map(|v| Some(*v)).collect(), color: [200, 100, 50, 255], kind, ..Default::default() }).collect();
        let data = ChartData { series, categories: values[0].iter().map(|_| "a".to_string()).collect(), ..Default::default() };
        crate::render(&chart, &data, 400., 300., &crate::ApproxMeasure)
    }

    /// The solids' own polygons, whose ink is of a column's.
    fn solids(all: &[Prim]) -> Vec<&Vec<[f32; 2]>> {
        all.iter().filter_map(|p| if let Prim::Polygon { pts, fill, .. } = p { (fill[0] > fill[1] && fill[1] > fill[2]).then_some(pts) } else { None }).collect()
    }

    #[test]
    fn no_word_is_over_another_however_it_is_turned() {
        use gridcraft_model::ChartKind::*;
        for around in (0..360).step_by(15) {
            for up in [-60, -15, 0, 15, 50, 85] {
                for kind in [ColumnClustered, Surface, BarClustered] {
                    let all = drawn(ColumnShape::Box, kind, &[&[4., 8., 5.], &[2., 3., 9.], &[1., 7., 2.]], ChartEye { up, around, straight: false, ..Default::default() });
                    let boxes: Vec<[f32; 4]> = all
                        .iter()
                        .filter_map(|p| match p {
                            Prim::Text { x, y, text, size, align: h, valign: v, .. } => {
                                let w = crate::Measure::text_width(&crate::ApproxMeasure, text, *size, false);
                                let l = match h { HAlign::Left => *x, HAlign::Center => x - w / 2., HAlign::Right => x - w };
                                let t = match v { VAlign::Top => *y, VAlign::Middle => y - size / 2., VAlign::Bottom => y - size };
                                Some([l, t, l + w, t + size])
                            }
                            _ => None,
                        })
                        .collect();
                    for (i, a) in boxes.iter().enumerate() {
                        assert!(!boxes[i + 1..].iter().any(|b| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]), "{kind:?} {up} {around}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_column_is_of_its_shape() {
        use gridcraft_model::ChartKind::*;
        let wide = |p: &[[f32; 2]], y: (f32, f32)| {
            let of = p.iter().filter(|p| p[1] >= y.0 && p[1] <= y.1).map(|p| p[0]);
            of.clone().fold(f32::MIN, f32::max) - of.fold(f32::MAX, f32::min)
        };
        for eye in [ChartEye::default(), ChartEye { straight: false, up: 20, around: 200, ..Default::default() }, ChartEye { straight: false, up: -20, around: 40, ..Default::default() }] {
            for (shape, kind) in [(ColumnShape::Cylinder, ColumnClustered), (ColumnShape::Cone, ColumnClustered), (ColumnShape::Pyramid, ColumnClustered), (ColumnShape::PyramidToMax, BarClustered), (ColumnShape::ConeToMax, ColumnStacked)] {
                let all = drawn(shape, kind, &[&[4., 8.], &[2., 3.]], eye);
                assert!(!solids(&all).is_empty(), "{shape:?} {kind:?}");
                assert!(solids(&all).iter().flat_map(|p| p.iter()).all(|p| p[0].is_finite() && p[1].is_finite() && (-1. ..=401.).contains(&p[0]) && (-1. ..=301.).contains(&p[1])));
            }
        }
        // One column: as wide at its head as at its foot, or nothing there.
        let (box_, round, point) = (drawn(ColumnShape::Box, ColumnClustered, &[&[8.]], ChartEye::default()), drawn(ColumnShape::Cylinder, ColumnClustered, &[&[8.]], ChartEye::default()), drawn(ColumnShape::Cone, ColumnClustered, &[&[8.]], ChartEye::default()));
        let all = |p: &[Prim]| solids(p).into_iter().flatten().copied().collect::<Vec<_>>();
        let top = |p: &[[f32; 2]]| p.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        let (b, r, c) = (all(&box_), all(&round), all(&point));
        assert!(wide(&r, (top(&r), top(&r) + 12.)) > wide(&b, (top(&b), top(&b) + 12.)) * 0.5);
        assert!(wide(&c, (top(&c), top(&c) + 1.)) < 1., "{}", wide(&c, (top(&c), top(&c) + 1.)));
        // A cone cut where the largest ends: the small one has a head.
        let cut = all(&drawn(ColumnShape::ConeToMax, ColumnClustered, &[&[4., 8.]], ChartEye::default()));
        let small: Vec<[f32; 2]> = cut.iter().filter(|p| p[0] < 200.).copied().collect();
        assert!(wide(&small, (top(&small), top(&small) + 6.)) > 15., "{small:?}");
    }

    #[test]
    fn with_right_angles_its_front_stays_as_it_is() {
        let e = eye(15, 20, true);
        let at = |x, y, z| e.put([x, y, z]);
        assert!((at(0., 0., 0.)[1] - at(1., 0., 0.)[1]).abs() < 0.01 && (at(0., 0., 0.)[0] - at(0., 1., 0.)[0]).abs() < 0.01);
        // What is behind is up and to the right, and to the left when it is turned the other way.
        assert!(at(0., 0., 1.)[0] > at(0., 0., 0.)[0] && at(0., 0., 1.)[1] < at(0., 0., 0.)[1]);
        let e = eye(15, 340, true);
        assert!(e.put([0., 0., 1.])[0] < e.put([0., 0., 0.])[0]);
    }

    #[test]
    fn seen_from_behind_the_first_category_is_at_the_right() {
        let e = eye(20, 150, false);
        assert!(e.put([0., 0., 0.5])[0] > e.put([1., 0., 0.5])[0] && e.near(2) == 1.);
        // The nearest is painted last.
        assert_eq!(e.order(3, 2), [0, 1, 2]);
        assert_eq!(eye(20, 30, false).order(3, 2), [2, 1, 0]);
        // What is far is smaller.
        let e = eye(20, 40, false);
        let tall = |x: f32, z: f32| e.put([x, 0., z])[1] - e.put([x, 1., z])[1];
        assert!(tall(1., 0.) > tall(0., 1.) * 1.05);
    }
}
