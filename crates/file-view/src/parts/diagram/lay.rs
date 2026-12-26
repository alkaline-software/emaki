//! Where a diagram's shapes stand: each layout's own sum, in points from
//! the diagram's corner. The layouts are the studio's drawings of Office's by
//! the same names, so one made here looks in Office as it does here, and
//! Office lays it out by its own when it is changed there.

use super::catalog::How;

/// What a shape is in a diagram, which its color and its edge go by. The
/// names are the style labels Office's colors and styles are written by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Role {
    /// A thing with words in it, and the first of all where there is one.
    Node,
    Lead,
    /// An arrow between two, and a line.
    Arrow,
    Line,
    /// A line between two of a row, thin and in the color.
    Path,
    /// A pale box for what is under a thing, and one of an edge alone.
    Pale,
    Edge,
    /// What the rest stands on.
    Ground,
    /// See-through, over its neighbors.
    Venn,
    /// Words with nothing round them.
    Bare,
    /// A place for a picture.
    Image,
}

impl Role {
    pub(super) const ALL: [Role; 11] = [Role::Node, Role::Lead, Role::Arrow, Role::Line, Role::Path, Role::Pale, Role::Edge, Role::Ground, Role::Venn, Role::Bare, Role::Image];

    pub(super) fn label(self) -> &'static str {
        match self {
            Role::Node => "node1",
            Role::Lead => "node0",
            Role::Arrow => "sibTrans2D1",
            Role::Line => "parChTrans1D2",
            Role::Path => "sibTrans1D1",
            Role::Pale => "alignAccFollowNode1",
            Role::Edge => "solidFgAcc1",
            Role::Ground => "bgShp",
            Role::Venn => "vennNode1",
            Role::Bare => "revTx",
            Role::Image => "fgImgPlace1",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Up {
    Top,
    Middle,
    Bottom,
}

/// An item and what is under it.
#[derive(Clone, Debug)]
pub(super) struct N {
    pub at: usize,
    pub kids: Vec<N>,
    pub helper: bool,
}

impl N {
    /// Its own words.
    fn head(&self) -> Vec<(usize, u8)> {
        vec![(self.at, 0)]
    }

    /// Those of all under it, by how deep.
    fn under(&self) -> Vec<(usize, u8)> {
        fn go(n: &N, deep: u8, out: &mut Vec<(usize, u8)>) {
            for k in &n.kids {
                out.push((k.at, deep));
                go(k, deep + 1, out);
            }
        }
        let mut out = Vec::new();
        go(self, 1, &mut out);
        out
    }

    fn whole(&self) -> Vec<(usize, u8)> {
        let mut out = self.head();
        out.extend(self.under());
        out
    }

    fn deep(&self) -> usize {
        1 + self.kids.iter().map(N::deep).max().unwrap_or(0)
    }

    fn leaves(&self) -> usize {
        self.kids.iter().map(N::leaves).sum::<usize>().max(1)
    }
}

/// A shape where it stands.
#[derive(Clone, Debug)]
pub(super) struct Sh {
    pub role: Role,
    pub prst: &'static str,
    pub b: [f32; 4],
    pub rot: f32,
    pub flip: bool,
    pub flip_v: bool,
    pub adj: Vec<(&'static str, i64)>,
    /// A line through these places of its box, in place of a preset.
    pub path: Vec<(f32, f32)>,
    /// Which of how many it is, for a color that goes from one to the last.
    pub nth: (usize, usize),
    /// The items it says, and how deep each is under the first.
    pub say: Vec<(usize, u8)>,
    /// Where its words go.
    pub tb: [f32; 4],
    pub up: Up,
    pub left: bool,
    /// Shapes of one number have letters of one size.
    pub fit: u8,
    /// A line with an arrow at its end.
    pub head: bool,
    /// Which way its words run, where they are turned: `vert` down the page, `vert270` up it.
    pub vert: &'static str,
    /// The item it stands for, for a press on it.
    pub item: Option<usize>,
    /// The item whose picture it shows.
    pub picture: Option<usize>,
}

fn sh(role: Role, prst: &'static str, b: [f32; 4], nth: (usize, usize)) -> Sh {
    Sh { role, prst, b, rot: 0., flip: false, flip_v: false, adj: Vec::new(), path: Vec::new(), nth, say: Vec::new(), tb: b, up: Up::Middle, left: false, fit: 0, head: false, vert: "", item: None, picture: None }
}

/// A rounded box as Office has them, less round than the preset.
fn round(role: Role, b: [f32; 4], nth: (usize, usize)) -> Sh {
    sh(role, "roundRect", b, nth).adj("adj", 10_000)
}

fn disc(role: Role, (x, y): (f32, f32), d: f32, nth: (usize, usize)) -> Sh {
    let b = [x - d / 2., y - d / 2., d, d];
    sh(role, "ellipse", b, nth).at(inset(b, 0.146, 0.146))
}

impl Sh {
    fn say(mut self, words: Vec<(usize, u8)>) -> Sh {
        self.item = words.first().map(|w| w.0);
        self.say = words;
        self
    }
    fn at(mut self, tb: [f32; 4]) -> Sh {
        self.tb = tb;
        self
    }
    fn adj(mut self, name: &'static str, v: impl Into<f64>) -> Sh {
        self.adj.push((name, v.into().round() as i64));
        self
    }
    fn fit(mut self, k: u8) -> Sh {
        self.fit = k;
        self
    }
    fn left(mut self) -> Sh {
        self.left = true;
        self
    }
    fn up(mut self, up: Up) -> Sh {
        self.up = up;
        self
    }
    fn turn(mut self, deg: f32) -> Sh {
        self.rot = deg.rem_euclid(360.);
        self
    }
    fn picture(mut self, of: usize) -> Sh {
        (self.picture, self.item) = (Some(of), Some(of));
        self
    }
}

/// A box with less at its sides and its top and foot, by parts of its own.
fn inset(b: [f32; 4], x: f32, y: f32) -> [f32; 4] {
    [b[0] + b[2] * x, b[1] + b[3] * y, b[2] * (1. - 2. * x), b[3] * (1. - 2. * y)]
}

fn middle(b: [f32; 4]) -> (f32, f32) {
    (b[0] + b[2] / 2., b[1] + b[3] / 2.)
}

/// A line through these places.
fn path(role: Role, points: &[(f32, f32)], nth: (usize, usize)) -> Sh {
    /// Room round it, or a level one has a box with no height.
    const PAD: f32 = 3.6;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in points {
        (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
    }
    let mut out = sh(role, "", [x0 - PAD, y0 - PAD, x1 - x0 + 2. * PAD, y1 - y0 + 2. * PAD], nth);
    out.path = points.iter().map(|(x, y)| (x - x0 + PAD, y - y0 + PAD)).collect();
    out
}

fn polar((cx, cy): (f32, f32), r: f32, deg: f32) -> (f32, f32) {
    let (s, c) = deg.to_radians().sin_cos();
    (cx + r * c, cy + r * s)
}

/// An angle as a preset has it.
fn ang(deg: f32) -> f64 {
    f64::from(deg.rem_euclid(360.)) * 60_000.
}

/// Boxes in rows, `tall` of their width high, as large as go, parted by
/// `gap` of their width; the last row in the middle.
fn grid(n: usize, w: f32, h: f32, tall: f32, gap: f32) -> Vec<[f32; 4]> {
    let n = n.max(1);
    let wide = |c: usize| {
        let r = n.div_ceil(c) as f32;
        let c = c as f32;
        (w / (c + (c - 1.) * gap)).min(h / (r * tall + (r - 1.) * gap))
    };
    let across = (1..=n).max_by(|a, b| wide(*a).total_cmp(&wide(*b))).unwrap_or(1);
    let (bw, g) = (wide(across), wide(across) * gap);
    let bh = bw * tall;
    let rows = n.div_ceil(across);
    let top = (h - rows as f32 * bh - (rows - 1) as f32 * g) / 2.;
    (0..n)
        .map(|k| {
            let (r, c) = (k / across, k % across);
            let here = if r + 1 == rows { n - r * across } else { across } as f32;
            let left = (w - here * bw - (here - 1.) * g) / 2.;
            [left + c as f32 * (bw + g), top + r as f32 * (bh + g), bw, bh]
        })
        .collect()
}

/// Bands one over another in all the height, `gap` of a band between two.
fn bands(n: usize, h: f32, gap: f32) -> Vec<(f32, f32)> {
    let n = n.max(1) as f32;
    let t = h / (n + (n - 1.) * gap);
    (0..n as usize).map(|k| (k as f32 * t * (1. + gap), t)).collect()
}

/// An arrow in the middle of the way from one place to another.
fn between(a: (f32, f32), b: (f32, f32), long: f32, thick: f32, nth: (usize, usize)) -> Sh {
    let (x, y) = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let deg = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    sh(Role::Arrow, "rightArrow", [x - long / 2., y - thick / 2., long, thick], nth).adj("adj1", 60_000).adj("adj2", 50_000).turn(deg)
}

/// The shapes of a diagram this large, those behind first.
pub(super) fn lay(how: How, tops: &[N], w: f32, h: f32) -> Vec<Sh> {
    if tops.is_empty() || !(w.is_finite() && h.is_finite()) || w < 4. || h < 4. {
        return Vec::new();
    }
    let n = tops.len();
    let nth = |k: usize| (k, n);
    let mut out: Vec<Sh> = Vec::new();
    match how {
        How::Blocks => {
            for (k, (t, b)) in tops.iter().zip(grid(n, w, h, 0.6, 0.1)).enumerate() {
                out.push(sh(Role::Node, "rect", b, nth(k)).say(t.whole()));
            }
        }
        How::Bullets => {
            // A bar for each, and under it what it has in words alone.
            let lines: f32 = tops.iter().map(|t| 1.35 + t.under().len() as f32 * 0.62).sum();
            let bar = (h / lines).min(h * 0.24);
            let mut y = (h - bar * lines) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let b = [0., y, w, bar * 1.1];
                out.push(sh(Role::Node, "roundRect", b, nth(k)).say(t.head()).left().at(inset(b, 0.02, 0.04)));
                y += bar * 1.2;
                let under = t.under();
                if !under.is_empty() {
                    let tall = bar * 0.62 * under.len() as f32;
                    out.push(sh(Role::Bare, "rect", [0., y, w, tall], nth(k)).say(under).left().fit(1).up(Up::Top).at([w * 0.032, y, w * 0.95, tall]));
                    y += tall;
                }
                y += bar * 0.15;
            }
        }
        How::Columns => {
            let gap = 0.14;
            let cw = w / (n as f32 + (n as f32 - 1.) * gap);
            let any = tops.iter().any(|t| !t.kids.is_empty());
            let head = (cw * 0.4).min(h * if any { 0.3 } else { 0.9 });
            let body = if any { (h - head).min(cw * 2.2).max(head) } else { 0. };
            let y = (h - head - body) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw * (1. + gap);
                out.push(sh(Role::Node, "rect", [x, y, cw, head], nth(k)).say(t.head()));
                if any {
                    let b = [x, y + head, cw, body];
                    out.push(sh(Role::Pale, "rect", b, nth(k)).say(t.under()).left().up(Up::Top).fit(1).at(inset(b, 0.03, 0.03)));
                    out.last_mut().unwrap().item = Some(t.at);
                }
            }
        }
        How::Boxes => {
            // Outlined boxes with a tab of the name over each one's edge.
            let rows: f32 = tops.iter().map(|t| 1.1 + t.under().len() as f32 * 0.55).sum::<f32>() + 0.4 * n as f32;
            let u = (h / rows).min(h * 0.2);
            let mut y = (h - rows * u) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let under = t.under();
                let tall = u * (0.7 + under.len() as f32 * 0.55);
                let b = [0., y + u * 0.45, w, tall];
                out.push(sh(Role::Edge, "rect", b, nth(k)).say(under).left().fit(1).up(Up::Bottom).at([w * 0.075, b[1] + u * 0.4, w * 0.9, (tall - u * 0.45).max(1.)]));
                out.last_mut().unwrap().item = Some(t.at);
                let tab = [w * 0.05, y, w * 0.7, u * 0.9];
                out.push(sh(Role::Node, "roundRect", tab, nth(k)).say(t.head()).left().at(inset(tab, 0.035, 0.05)));
                y += tall + u * 0.8;
            }
        }
        How::Blocklist | How::ArrowList => {
            for (k, (t, (y, tall))) in tops.iter().zip(bands(n, h, 0.08)).enumerate() {
                let any = !t.kids.is_empty() || how == How::ArrowList;
                let side = if how == How::ArrowList { 0.4 } else { 0.36 };
                if any {
                    let (x, bw) = (w * side, w * (1. - side));
                    let b = [x, y + tall * 0.1, bw, tall * 0.8];
                    let body = if how == How::ArrowList {
                        let head = (tall / bw * 50_000.).min(50_000.);
                        sh(Role::Pale, "rightArrow", [x, y, bw, tall], nth(k)).adj("adj1", 75_000).adj("adj2", head)
                    } else {
                        // Round at the right alone: one round at the top, turned.
                        let (mx, my) = middle(b);
                        sh(Role::Pale, "round2SameRect", [mx - b[3] / 2., my - b[2] / 2., b[3], b[2]], nth(k)).turn(90.)
                    };
                    out.push(body.say(t.under()).left().fit(1).at([x + bw * 0.03, y + tall * 0.16, bw * if how == How::ArrowList { 0.78 } else { 0.94 }, tall * 0.68]));
                    out.last_mut().unwrap().item = Some(t.at);
                }
                let b = [0., y, w * if any { side } else { 1. }, tall];
                out.push(sh(Role::Node, "roundRect", b, nth(k)).say(t.head()).at(inset(b, 0.05, 0.05)));
            }
        }
        How::ChevronsDown => {
            // Each a chevron pointing down, with what it has beside it.
            let t0 = h / (n as f32 * 0.92 + 0.38);
            let cw = (t0 * 0.9).min(w * 0.3);
            for (k, t) in tops.iter().enumerate() {
                let y = k as f32 * t0 * 0.92;
                let long = t0 * 1.3;
                let (mx, my) = (cw / 2., y + long / 2.);
                let b = [mx - long / 2., my - cw / 2., long, cw];
                out.push(sh(Role::Node, "chevron", b, nth(k)).adj("adj", 35_000).turn(90.).say(t.head()).at([cw * 0.04, y + long * 0.28, cw * 0.92, long * 0.44]));
                let side = [cw, y, w - cw, t0 * 0.84];
                let (sx, sy) = middle(side);
                out.push(sh(Role::Edge, "round2SameRect", [sx - side[3] / 2., sy - side[2] / 2., side[3], side[2]], nth(k)).turn(90.).say(t.under()).left().fit(1).at(inset(side, 0.02, 0.06)));
                out.last_mut().unwrap().item = Some(t.at);
            }
        }
        How::Grouped => {
            let gap = 0.075;
            let cw = w / (n as f32 + (n as f32 - 1.) * gap);
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw * (1. + gap);
                let b = [x, 0., cw, h];
                out.push(round(Role::Ground, b, nth(k)).say(t.head()).at([x + cw * 0.05, h * 0.02, cw * 0.9, h * 0.26]));
                let all = t.kids.len();
                let before: usize = tops[..k].iter().map(|t| t.kids.len()).sum();
                let of: usize = tops.iter().map(|t| t.kids.len()).sum();
                for (j, (kid, (y, tall))) in t.kids.iter().zip(bands(all, h * 0.65, 0.15)).enumerate() {
                    let b = [x + cw * 0.1, h * 0.3 + y, cw * 0.8, tall];
                    out.push(round(Role::Node, b, (before + j, of)).say(kid.whole()).fit(1).at(inset(b, 0.04, 0.04)));
                }
            }
        }
        How::Stacked => {
            // A disc for each, and its own set beneath it in boxes.
            let cw = w / n as f32;
            let d = (cw * 0.44).min(h * 0.3);
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw;
                let all = t.kids.len();
                for (kid, (y, tall)) in t.kids.iter().zip(bands(all, (h - d * 0.6).min(d * 1.1 * all as f32), 0.)) {
                    let b = [x + d * 0.62, d * 0.6 + y, cw - d * 0.75, tall];
                    out.push(sh(Role::Pale, "rect", b, nth(k)).say(kid.whole()).left().fit(1).at([b[0] + d * 0.44, b[1] + 1., b[2] - d * 0.48, b[3] - 2.]));
                }
                out.push(disc(Role::Node, (x + d * 0.56, d * 0.52), d, nth(k)).say(t.head()));
            }
        }
        How::Table => {
            // The first across the top, and what it has in columns under it.
            let lead = &tops[0];
            let kids: Vec<&N> = lead.kids.iter().chain(&tops[1..]).collect();
            let top = h * if kids.is_empty() { 0.94 } else { 0.3 };
            out.push(sh(Role::Ground, "rect", [0., 0., w, top], (0, 1)).say(lead.head()).at(inset([0., 0., w, top], 0.02, 0.05)));
            let foot = h * 0.07;
            let m = kids.len().max(1);
            let cw = w / m as f32;
            for (k, kid) in kids.iter().enumerate() {
                let b = [k as f32 * cw, top, cw, h - top - foot];
                out.push(sh(Role::Node, "rect", b, (k, m)).say(kid.whole()).fit(1).at(inset(b, 0.04, 0.03)));
            }
            out.push(sh(Role::Ground, "rect", [0., h - foot, w, foot], (0, 1)));
        }
        How::Trapezoids => {
            let gap = 0.075;
            let cw = w / (n as f32 + (n as f32 - 1.) * gap);
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw * (1. + gap);
                // One narrow at its foot, turned to be narrow at its right.
                let (mx, my) = (x + cw / 2., h / 2.);
                out.push(sh(Role::Node, "flowChartManualOperation", [mx - h / 2., my - cw / 2., h, cw], nth(k)).turn(270.).say(t.whole()).at([x + cw * 0.05, h * 0.21, cw * 0.9, h * 0.58]));
            }
        }
        How::Squares => {
            // A small square before each line, under a bar with its name.
            let gap = 0.06;
            let cw = w / (n as f32 + (n as f32 - 1.) * gap);
            let most = tops.iter().map(|t| t.kids.len()).max().unwrap_or(0) as f32;
            let u = (h / (1.6 + most)).min(h * 0.26);
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw * (1. + gap);
                let b = [x, 0., cw, u * 1.2];
                out.push(sh(Role::Bare, "rect", b, nth(k)).say(t.head()).left().up(Up::Bottom).at(inset(b, 0.02, 0.04)));
                out.push(sh(Role::Node, "rect", [x, u * 1.25, cw, u * 0.14], nth(k)));
                for (j, kid) in t.kids.iter().enumerate() {
                    let y = u * 1.6 + j as f32 * u;
                    let side = u * 0.3;
                    out.push(sh(Role::Edge, "rect", [x + cw * 0.02, y + u * 0.3, side, side], nth(k)));
                    out.push(sh(Role::Bare, "rect", [x + side * 2., y, cw - side * 2., u * 0.9], nth(k)).say(kid.whole()).left().fit(1));
                }
            }
        }
        How::Curve => {
            // Bars whose beginnings stand on an arc, a disc before each.
            let r = h * 0.94;
            let tall = h / (n as f32 * 1.5 + 0.5);
            // The first disc and the last, which stand furthest back, are inside.
            let back = r - (r * r - (h / 2. - tall).powi(2)).max(0.).sqrt();
            let c = (tall * 0.64 + back - r, h / 2.);
            let turn = |k: i32| polar(c, r, k as f32 * 2.5);
            let arc: Vec<(f32, f32)> = (-14..=14).map(turn).filter(|p| p.0 >= 0. && p.1 >= 0. && p.1 <= h).collect();
            if arc.len() > 1 {
                out.push(path(Role::Path, &arc, (0, 1)));
            }
            for (k, t) in tops.iter().enumerate() {
                let y = tall + k as f32 * tall * 1.5;
                let x = c.0 + (r * r - (y - c.1).powi(2)).max(0.).sqrt();
                let b = [x, y - tall / 2., w - x, tall];
                out.push(sh(Role::Node, "rect", b, nth(k)).say(t.whole()).left().at([x + tall * 0.75, b[1], (b[2] - tall * 0.8).max(1.), tall]));
                out.push(disc(Role::Edge, (x, y), tall * 1.25, nth(k)));
                out.last_mut().unwrap().item = Some(t.at);
            }
        }
        How::Lined => {
            // The name at the left, what it has at the right between lines.
            for (k, (t, (y, tall))) in tops.iter().zip(bands(n, h, 0.)).enumerate() {
                out.push(path(Role::Line, &[(0., y), (w, y)], nth(k)));
                let side = if t.kids.is_empty() { 1. } else { 0.24 };
                out.push(sh(Role::Bare, "rect", [0., y, w * side, tall], nth(k)).say(t.head()).left().up(Up::Top).at([w * 0.01, y + 2., w * (side - 0.02), tall - 4.]));
                let all = t.kids.len();
                for (j, (kid, (ky, kt))) in t.kids.iter().zip(bands(all, tall, 0.05)).enumerate() {
                    let b = [w * 0.26, y + ky, w * 0.74, kt];
                    out.push(sh(Role::Bare, "rect", b, nth(k)).say(kid.whole()).left().up(Up::Top).fit(1).at(inset(b, 0.01, 0.03)));
                    if j + 1 < all {
                        out.push(path(Role::Path, &[(w * 0.24, b[1] + kt), (w, b[1] + kt)], nth(k)));
                    }
                }
            }
        }
        How::Steps | How::StepsDown => {
            let (long, thick) = (0.212, 0.248);
            if how == How::Steps {
                let bw = (w / (n as f32 * 1.4 - 0.4)).min(h / 0.6);
                let (bh, left) = (bw * 0.6, (w - bw * (n as f32 * 1.4 - 0.4)) / 2.);
                // One with words under its own is taller, as far as there is room.
                let bh = if tops.iter().any(|t| !t.kids.is_empty()) { (bw * 1.1).min(h) } else { bh };
                let boxes: Vec<[f32; 4]> = (0..n).map(|k| [left + k as f32 * bw * 1.4, (h - bh) / 2., bw, bh]).collect();
                for (k, t) in tops.iter().enumerate() {
                    out.push(round(Role::Node, boxes[k], nth(k)).say(t.whole()).at(inset(boxes[k], 0.03, 0.03)));
                    if k + 1 < n {
                        out.push(between((boxes[k][0] + bw, h / 2.), (boxes[k + 1][0], h / 2.), bw * long, bw * thick, (k, n - 1)));
                    }
                }
            } else {
                let bh = h / (n as f32 * 1.5 - 0.5);
                let bw = (bh * 3.2).min(w);
                for (k, t) in tops.iter().enumerate() {
                    let b = [(w - bw) / 2., k as f32 * bh * 1.5, bw, bh];
                    out.push(round(Role::Node, b, nth(k)).say(t.whole()).at(inset(b, 0.03, 0.03)));
                    if k + 1 < n {
                        out.push(between((w / 2., b[1] + bh), (w / 2., b[1] + bh * 1.5), bh * 0.375, bh * 0.45, (k, n - 1)));
                    }
                }
            }
        }
        How::Accents => {
            // A name behind, and its words in a box before it.
            let bw = w / (n as f32 * 1.42 - 0.2);
            let bh = (bw * 0.95).min(h * 0.72);
            let top = (h - bh * 1.38) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * bw * 1.42;
                let back = [x, top, bw, bh];
                out.push(round(Role::Node, back, nth(k)).say(t.head()).left().up(Up::Top).at([x + bw * 0.04, top + bh * 0.03, bw * 0.92, bh * 0.32]));
                let front = [x + bw * 0.205, top + bh * 0.38, bw, bh];
                out.push(round(Role::Edge, front, nth(k)).say(t.under()).left().up(Up::Top).fit(1).at(inset(front, 0.05, 0.05)));
                out.last_mut().unwrap().item = Some(t.at);
                if k + 1 < n {
                    out.push(between((x + bw, top + bh * 0.18), (x + bw * 1.42, top + bh * 0.18), bw * 0.32, bw * 0.248, (k, n - 1)));
                }
            }
        }
        How::Flow => {
            // Names over and under by turns, joined by arrows that go round.
            let bw = w / (n as f32 * 1.22 - 0.1);
            let bh = (bw * 0.82).min(h * 0.6);
            let top = (h - bh) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * bw * 1.22;
                let b = [x, top, bw, bh];
                let over = k % 2 == 1;
                if k + 1 < n {
                    // From this one's side to the next one's, by way of the empty side.
                    let r = bw * 0.62;
                    let c = (x + bw * 1.05, if over { top + bh * 0.2 } else { top + bh * 0.8 });
                    let (from, to) = if over { (190., 350.) } else { (170., 10.) };
                    out.push(turn(c, r, from, to, !over, (k, n - 1)));
                }
                out.push(round(Role::Edge, b, nth(k)).say(t.under()).left().fit(1).up(if over { Up::Bottom } else { Up::Top }).at([x + bw * 0.04, top + bh * if over { 0.24 } else { 0.03 }, bw * 0.92, bh * 0.73]));
                out.last_mut().unwrap().item = Some(t.at);
                let name = [x + bw * 0.22, if over { top - bh * 0.2 } else { top + bh * 0.8 }, bw * 0.88, bh * 0.42];
                out.push(round(Role::Node, name, nth(k)).say(t.head()).at(inset(name, 0.04, 0.04)));
            }
        }
        How::OnArrow => {
            out.push(sh(Role::Ground, "rightArrow", [w * 0.075, 0., w * 0.85, h], (0, 1)));
            let gap = 0.05;
            let bw = (w * 0.96 / (n as f32 + (n as f32 - 1.) * gap)).min(w * 0.3);
            let left = (w - bw * (n as f32 + (n as f32 - 1.) * gap)) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let b = [left + k as f32 * bw * (1. + gap), h * 0.3, bw, h * 0.4];
                out.push(sh(Role::Node, "roundRect", b, nth(k)).say(t.whole()).at(inset(b, 0.05, 0.05)));
            }
        }
        How::Arrows => {
            let cw = w / (n as f32 * 1.12 - 0.12);
            let tall = (cw * 0.9).min(h);
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw * 1.12;
                let d = cw * 0.42;
                let b = [x + d / 2., (h - tall) / 2., cw - d / 2., tall];
                out.push(sh(Role::Pale, "rightArrow", b, nth(k)).adj("adj1", 70_000).adj("adj2", 50_000).say(t.under()).left().fit(1).at([b[0] + d * 0.55, b[1] + tall * 0.17, b[2] * 0.52, tall * 0.66]));
                out.last_mut().unwrap().item = Some(t.at);
                out.push(disc(Role::Node, (x + d / 2., h / 2.), d, nth(k)).say(t.head()));
            }
        }
        How::Timeline => {
            out.push(sh(Role::Ground, "notchedRightArrow", [0., h * 0.3, w, h * 0.4], (0, 1)));
            let cw = w * 0.9 / n as f32;
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * cw + cw * 0.025;
                let over = k % 2 == 0;
                let b = [x, if over { 0. } else { h * 0.6 }, cw * 0.95, h * 0.4];
                out.push(sh(Role::Bare, "rect", b, nth(k)).say(t.whole()).up(if over { Up::Bottom } else { Up::Top }));
                let d = h * 0.1;
                out.push(disc(Role::Node, (x + cw * 0.475, h / 2.), d, nth(k)));
                out.last_mut().unwrap().item = Some(t.at);
            }
        }
        How::Chevrons | How::Closed => {
            let over = if how == How::Closed { -0.2 } else { -0.1 };
            let any = tops.iter().any(|t| !t.kids.is_empty()) && how == How::Chevrons;
            let bw = (w / (n as f32 * (1. + over) - over)).min(h * if any { 1.6 } else { 2.5 });
            let bh = bw * 0.4;
            let left = (w - bw * (n as f32 * (1. + over) - over)) / 2.;
            let y = if any { (h - bh * 2.4).max(0.) / 2. } else { (h - bh) / 2. };
            for (k, t) in tops.iter().enumerate() {
                let b = [left + k as f32 * bw * (1. + over), y, bw, bh];
                let first = how == How::Closed && k == 0;
                let words = if any { t.head() } else { t.whole() };
                let cut = bh * 0.5;
                let tb = if first { [b[0] + bw * 0.02, y, bw - cut * 1.1, bh] } else { [b[0] + cut, y, bw - 2. * cut, bh] };
                out.push(sh(Role::Node, if first { "homePlate" } else { "chevron" }, b, nth(k)).adj("adj", 50_000).say(words).at(tb));
                if any {
                    out.push(sh(Role::Bare, "rect", [b[0], y + bh * 1.12, bw * 0.8, bh * 1.3], nth(k)).say(t.under()).left().up(Up::Top).fit(1));
                }
            }
        }
        How::ChevronRows => {
            let most = tops.iter().map(|t| t.kids.len()).max().unwrap_or(0) as f32;
            let bh = (h / (n as f32 * 1.14 - 0.14)).min(w / (2.5 + most * 2.075 * 0.86));
            let bw = bh * 2.5;
            let top = (h - bh * (n as f32 * 1.14 - 0.14)) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let y = top + k as f32 * bh * 1.14;
                let b = [0., y, bw, bh];
                out.push(sh(Role::Node, "chevron", b, nth(k)).adj("adj", 50_000).say(t.head()).at([bh * 0.5, y, bw - bh, bh]));
                let (kw, kh) = (bw * 0.83, bh * 0.83);
                for (j, kid) in t.kids.iter().enumerate() {
                    let x = bw * 0.87 + j as f32 * kw * 0.86;
                    let b = [x, y + (bh - kh) / 2., kw, kh];
                    out.push(sh(Role::Pale, "chevron", b, nth(k)).adj("adj", 50_000).say(kid.whole()).fit(1).at([x + kh * 0.5, b[1], kw - kh, kh]));
                }
            }
        }
        How::Staggered => {
            // Each a little lower and further on, an arrow down its end.
            let bw = w * if n > 1 { 0.77 } else { 1. };
            let step = if n > 1 { (w - bw) / (n as f32 - 1.) } else { 0. };
            let bh = h / (n as f32 * 1.14 - 0.14);
            for (k, t) in tops.iter().enumerate() {
                let b = [k as f32 * step, k as f32 * bh * 1.14, bw, bh];
                out.push(round(Role::Node, b, nth(k)).say(t.whole()).left().at([b[0] + bw * 0.03, b[1] + bh * 0.03, bw * 0.78, bh * 0.94]));
            }
            for k in 0..n.saturating_sub(1) {
                let d = bh * 0.65;
                let b = [k as f32 * step + bw - d, k as f32 * bh * 1.14 + bh * 0.76, d, d];
                out.push(sh(Role::Pale, "downArrow", b, (k, n - 1)).adj("adj1", 55_000).adj("adj2", 45_000));
            }
        }
        How::Segments => {
            let rows: Vec<f32> = tops.iter().map(|t| if t.kids.is_empty() { 0.72 } else { 1. }).collect();
            let u = h / (rows.iter().sum::<f32>() + 0.02 * n as f32);
            let mut y = 0.;
            for (k, t) in tops.iter().enumerate() {
                let last = k + 1 == n;
                let tall = u * rows[k] * if last { 1. } else { 1.12 };
                let b = [0., y, w, tall];
                let any = !t.kids.is_empty();
                let part = if any { 0.5 } else if last { 1. } else { 0.65 };
                let s = if last { sh(Role::Node, "rect", b, nth(k)) } else { sh(Role::Node, "downArrowCallout", b, nth(k)).adj("adj1", 25_000).adj("adj2", 25_000).adj("adj3", 25_000).adj("adj4", 64_977) };
                out.push(s.say(t.head()).at([w * 0.01, y, w * 0.98, tall * part * if any && !last { 0.7 } else { 1. }]));
                let m = t.kids.len();
                for (j, kid) in t.kids.iter().enumerate() {
                    let cw = w / m as f32;
                    let top = tall * if last { 0.52 } else { 0.35 };
                    let b = [j as f32 * cw, y + top, cw, tall * if last { 0.46 } else { 0.3 }];
                    out.push(sh(Role::Pale, "rect", b, nth(k)).say(kid.whole()).fit(1).at(inset(b, 0.02, 0.04)));
                }
                y += u * rows[k] + u * 0.02;
            }
        }
        How::Bends | How::BendsBack => {
            // Rows of steps: back the other way in every second, or each from the left again.
            let back = how == How::BendsBack;
            let (tall, gx, gy) = (0.6, 0.4, 0.4);
            let wide = |c: usize| {
                let r = n.div_ceil(c) as f32;
                let c = c as f32;
                (w / (c * (1. + gx) - gx)).min(h / (r * (tall + gy) - gy))
            };
            let across = (1..=n).max_by(|a, b| wide(*a).total_cmp(&wide(*b))).unwrap_or(1);
            let rows = n.div_ceil(across);
            let bw = wide(across);
            let bh = bw * tall;
            let left = (w - bw * (across as f32 * (1. + gx) - gx)) / 2.;
            let top = (h - bw * (rows as f32 * (tall + gy) - gy)) / 2.;
            let spot = |k: usize| {
                let (r, c) = (k / across, k % across);
                let c = if back && r % 2 == 1 { across - 1 - c } else { c };
                [left + c as f32 * bw * (1. + gx), top + r as f32 * bw * (tall + gy), bw, bh]
            };
            for (k, t) in tops.iter().enumerate() {
                let b = spot(k);
                if k + 1 < n {
                    let to = spot(k + 1);
                    let (a, z) = (middle(b), middle(to));
                    if (a.1 - z.1).abs() < 1. {
                        let side = if z.0 > a.0 { 1. } else { -1. };
                        if back {
                            out.push(between((a.0 + side * bw / 2., a.1), (z.0 - side * bw / 2., a.1), bw * 0.212, bw * 0.248, (k, n - 1)));
                        } else {
                            out.push(line_arrow(&[(a.0 + bw / 2., a.1), (z.0 - bw / 2., a.1)], (k, n - 1)));
                        }
                    } else if back {
                        out.push(between((a.0, a.1 + bh / 2.), (z.0, z.1 - bh / 2.), bw * 0.212, bw * 0.248, (k, n - 1)));
                    } else {
                        let y = (b[1] + bh + to[1]) / 2.;
                        out.push(line_arrow(&[(a.0, b[1] + bh), (a.0, y), (z.0, y), (z.0, to[1])], (k, n - 1)));
                    }
                }
                let s = if back { round(Role::Node, b, nth(k)) } else { sh(Role::Node, "rect", b, nth(k)) };
                out.push(s.say(t.whole()).at(inset(b, 0.03, 0.03)));
            }
        }
        How::StepsUp => {
            // A corner under each, each higher than the one before.
            let bw = w / (n as f32 * 1.06);
            let bh = (bw * 0.72).min(h * 0.55);
            let rise = if n > 1 { ((h - bh * 1.55) / (n as f32 - 1.)).min(bh * 0.62).max(0.) } else { 0. };
            for (k, t) in tops.iter().enumerate() {
                let x = k as f32 * bw * 1.06;
                let y = h - bh * 1.02 - k as f32 * rise - (h - bh * 1.55 - rise * (n as f32 - 1.)).max(0.) / 2.;
                let thick = bh * 0.16;
                // An L lying on its back, its corner up at the left.
                let (mx, my) = (x + bw * 0.48, y + bh * 0.22);
                let (lw, lh) = (bh * 0.6, bw * 0.92);
                out.push(sh(Role::Node, "corner", [mx - lw / 2., my - lh / 2., lw, lh], nth(k)).adj("adj1", thick / lw.min(lh) * 100_000.).adj("adj2", thick / lw.min(lh) * 100_000.).turn(90.));
                out.last_mut().unwrap().item = Some(t.at);
                let b = [x + thick * 1.2, y + thick * 1.05, bw * 0.98 - thick * 1.2, bh * 0.95];
                out.push(sh(Role::Bare, "rect", b, nth(k)).say(t.whole()).left().up(Up::Top));
                if k + 1 < n {
                    let d = bh * 0.2;
                    out.push(sh(Role::Arrow, "triangle", [x + bw * 0.94 - d * 0.9, y - d * 1.3, d, d], (k, n - 1)).adj("adj", 100_000));
                }
            }
        }
        How::StepsBent => {
            let bh = h / (n as f32 * 1.22 - 0.22);
            let bw = (bh * 1.43).min(w * 0.36);
            let step = if n > 1 { ((w - bw * 1.77) / (n as f32 - 1.)).clamp(0., bw * 0.95) } else { 0. };
            let any = tops.iter().any(|t| !t.kids.is_empty());
            let left = ((w - step * (n as f32 - 1.) - bw * if any { 1.77 } else { 1. }) / 2.).max(0.);
            for (k, t) in tops.iter().enumerate() {
                let (x, y) = (left + k as f32 * step, k as f32 * bh * 1.22);
                if k + 1 < n {
                    let (aw, ah) = (bh * 0.85, bh * 0.75);
                    let (mx, my) = (x + bw * 0.42, y + bh * 1.04 + aw * 0.42);
                    out.push(sh(Role::Arrow, "bentUpArrow", [mx - aw / 2., my - ah / 2., aw, ah], (k, n - 1)).adj("adj1", 32_840).adj("adj2", 25_000).adj("adj3", 35_780).turn(90.));
                }
                let b = [x, y, bw, bh];
                out.push(sh(Role::Node, "roundRect", b, nth(k)).adj("adj", 16_670).say(t.head()).at(inset(b, 0.05, 0.05)));
                if !t.kids.is_empty() {
                    out.push(sh(Role::Bare, "rect", [x + bw * 1.02, y, bw * 0.75, bh], nth(k)).say(t.under()).left().fit(1));
                }
            }
        }
        How::Swoosh => {
            let aw = w.min(h * 1.6);
            let ah = aw / 1.6;
            let (x0, y0) = ((w - aw) / 2., (h - ah) / 2.);
            out.push(sh(Role::Ground, "swooshArrow", [x0, y0, aw, ah], (0, 1)).adj("adj1", 25_000).adj("adj2", 25_000));
            for (k, t) in tops.iter().enumerate() {
                // Along the arrow, which rises less and less.
                let s = if n == 1 { 0.5 } else { 0.1 + 0.66 * k as f32 / (n as f32 - 1.) };
                let (x, y) = (x0 + aw * s, y0 + ah * (0.76 - 0.6 * (s * std::f32::consts::FRAC_PI_2).sin().powf(0.9)));
                let d = aw * (0.026 + 0.02 * s);
                out.push(disc(Role::Node, (x, y), d, nth(k)));
                out.last_mut().unwrap().item = Some(t.at);
                let bw = (aw * 0.86 / n as f32).min(aw * 0.24);
                out.push(sh(Role::Bare, "rect", [x, y + d * 0.2, bw, (y0 + ah - y).min(ah * 0.6)], nth(k)).say(t.whole()).left().up(Up::Top).at([x + d * 0.2, y + d * 0.5, bw, (y0 + ah - y).min(ah * 0.6)]));
            }
        }
        How::Funnel => {
            // Three in the funnel, and what comes of them under it.
            let fw = w.min(h * 0.9);
            let x0 = (w - fw) / 2.;
            let (last, first) = tops.split_last().unwrap_or((&tops[0], &[]));
            out.push(sh(Role::Pale, "ellipse", [x0 + fw * 0.1, h * 0.05, fw * 0.8, h * 0.23], (0, 1)));
            let d = fw * 0.36;
            for (k, (t, at)) in first.iter().zip([(0.52, 0.46), (0.33, 0.24), (0.62, 0.2), (0.47, 0.13)]).enumerate() {
                out.push(disc(Role::Node, (x0 + fw * at.0, h * at.1), d, nth(k)).say(t.whole()));
            }
            out.push(sh(Role::Arrow, "downArrow", [x0 + fw * 0.45, h * 0.74, fw * 0.1, h * 0.07], (0, 1)));
            out.push(sh(Role::Bare, "rect", [x0, h * 0.82, fw, h * 0.18], nth(n - 1)).say(last.whole()));
            out.push(sh(Role::Venn, "funnel", [x0 + fw * 0.05, h * 0.02, fw * 0.9, h * 0.7], (0, 1)));
        }
        How::Gears => {
            let s = w.min(h);
            let (x0, y0) = ((w - s) / 2., (h - s) / 2.);
            for (k, (t, (x, y, d, prst))) in tops.iter().zip([(0.45, 0.45, 0.55, "gear9"), (0.13, 0.32, 0.4, "gear6"), (0.35, 0.04, 0.36, "gear6")]).enumerate() {
                let b = [x0 + s * x, y0 + s * y, s * d, s * d];
                out.push(sh(Role::Node, prst, b, nth(k)).say(t.whole()).at(inset(b, 0.25, 0.25)));
            }
        }
        How::Sum => {
            // One and one, and what they come to.
            let d = (w / (n as f32 * 1.0 + (n as f32 - 1.) * 0.74)).min(h);
            let left = (w - d * (n as f32 + (n as f32 - 1.) * 0.74)) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let x = left + k as f32 * d * 1.74;
                out.push(disc(Role::Node, (x + d / 2., h / 2.), d, nth(k)).say(t.whole()));
                if k + 1 < n {
                    let s = d * 0.58;
                    out.push(sh(Role::Arrow, if k + 2 == n { "mathEqual" } else { "mathPlus" }, [x + d * 1.08, h / 2. - s / 2., s, s], (k, n - 1)));
                }
            }
        }
        How::Cycle | How::TextCycle | How::BlockCycle | How::PlainCycle | How::AllWays => {
            let c = (w / 2., h / 2.);
            let s = w.min(h);
            let step = if n > 1 { (std::f32::consts::PI / n as f32).sin() } else { 1. };
            let (bw_h, most) = match how {
                How::Cycle => (1., 0.34),
                How::TextCycle => (1., 0.3),
                How::AllWays => (0.5, 0.42),
                _ => (0.65, 0.34),
            };
            // As large as leaves the way between two.
            let mut bw = s * most;
            for _ in 0..4 {
                let r = (s - bw * bw_h) / 2.;
                bw = (s * most).min(2. * r * step * if how == How::Cycle { 0.68 } else { 0.78 });
            }
            if n == 1 {
                bw = s * 0.6;
            }
            let bh = bw * bw_h;
            let r = if n == 1 { 0. } else { (s - bh) / 2. };
            let deg = |k: usize| -90. + 360. * k as f32 / n as f32;
            let edge = ((bw.min(bh * 1.15)) * if how == How::TextCycle { 0.32 } else { 0.5 } / r.max(1.)).asin().to_degrees() + 4.;
            if n > 1 {
                for k in 0..n {
                    let (a, z) = (deg(k), deg(k) + 360. / n as f32);
                    match how {
                        How::Cycle => {
                            let chord = 2. * r * step;
                            out.push(between(polar(c, r, a), polar(c, r, z), ((chord - bw) * 0.8).min(bw * 0.27).max(2.), bw * 0.34, (k, n)));
                        }
                        How::AllWays => {
                            let (p, q) = (polar(c, r, a), polar(c, r, z));
                            let mut m = between(p, q, bw * 0.4, bw * 0.17, (k, n));
                            (m.prst, m.adj) = ("leftRightArrow", vec![("adj1", 60_000), ("adj2", 50_000)]);
                            out.push(m);
                        }
                        How::TextCycle => out.push(ring_arrow(c, r, bw * 0.16, a + edge, z - edge, (k, n))),
                        _ => {
                            let mut m = sh(Role::Path, "arc", [c.0 - r, c.1 - r, 2. * r, 2. * r], (k, n)).adj("adj1", ang(a + edge)).adj("adj2", ang(z - edge));
                            m.head = how == How::BlockCycle;
                            out.push(m);
                        }
                    }
                }
            }
            for (k, t) in tops.iter().enumerate() {
                let (x, y) = polar(c, r, deg(k));
                let b = [x - bw / 2., y - bh / 2., bw, bh];
                out.push(match how {
                    How::Cycle => disc(Role::Node, (x, y), bw, nth(k)).say(t.whole()),
                    How::TextCycle => sh(Role::Bare, "rect", b, nth(k)).say(t.whole()),
                    How::AllWays => round(Role::Node, b, nth(k)).say(t.whole()).at(inset(b, 0.03, 0.03)),
                    _ => sh(Role::Node, "roundRect", b, nth(k)).say(t.whole()).at(inset(b, 0.05, 0.05)),
                });
            }
        }
        How::Continuous => {
            let c = (w / 2., h / 2.);
            let s = w.min(h);
            let step = if n > 1 { (std::f32::consts::PI / n as f32).sin() } else { 1. };
            let bw = (s * 0.46).min(s * 0.82 * step * 0.82);
            let bh = bw * 0.5;
            let r = (s - bh) / 2.;
            out.push(ring_arrow(c, r, s * 0.05, -90. + 20., 270. - 24., (0, 1)));
            for (k, t) in tops.iter().enumerate() {
                let (x, y) = polar(c, r, -90. + 360. * k as f32 / n as f32);
                let b = [x - bw / 2., y - bh / 2., bw, bh];
                out.push(sh(Role::Node, "roundRect", b, nth(k)).say(t.whole()).at(inset(b, 0.05, 0.05)));
            }
        }
        How::Slices | How::Pie => {
            let s = w.min(h);
            let c = (w / 2., h / 2.);
            for (k, t) in tops.iter().enumerate() {
                let (a, z) = (-90. + 360. * k as f32 / n as f32, -90. + 360. * (k as f32 + 1.) / n as f32);
                let mid = (a + z) / 2.;
                // Each a little out from the middle.
                let r = s * 0.46;
                let o = if n > 1 { polar(c, s * 0.02, mid) } else { c };
                let b = [o.0 - r, o.1 - r, 2. * r, 2. * r];
                let part = (180. / n as f32).to_radians().sin().min(0.9);
                let (tx, ty) = polar(o, r * if n == 1 { 0. } else { 0.58 }, mid);
                let (tw, th) = ((r * 0.95 * part).max(r * 0.3), (r * 0.62 * part).max(r * 0.2));
                let s = if n == 1 { sh(Role::Node, "ellipse", b, nth(k)) } else { sh(Role::Node, "pie", b, nth(k)).adj("adj1", ang(a)).adj("adj2", ang(z)) };
                out.push(s.say(t.whole()).at([tx - tw / 2., ty - th / 2., tw, th]));
            }
            if how == How::Slices && n > 1 {
                for k in 0..n {
                    let (a, z) = (-90. + 360. * k as f32 / n as f32, -90. + 360. * (k as f32 + 1.) / n as f32);
                    out.push(ring_arrow(c, s * 0.475, s * 0.035, a + 3., z - 3., (k, n)));
                }
            }
        }
        How::CycleMatrix => {
            let s = (w * 0.62).min(h);
            let c = (w / 2., h / 2.);
            let q = s * 0.36;
            let (bw, bh) = ((w / 2. - q * 0.42).min(w * 0.44), h * 0.32);
            for (k, t) in tops.iter().take(4).enumerate() {
                let (right, low) = (k == 1 || k == 2, k >= 2);
                let b = [if right { w - bw } else { 0. }, if low { h - bh } else { 0. }, bw, bh];
                let inner = if right { [b[0] + bw * 0.32, b[1], bw * 0.66, bh] } else { [b[0] + bw * 0.02, b[1], bw * 0.66, bh] };
                let inner = if low { [inner[0], inner[1] + bh * 0.26, inner[2], bh * 0.72] } else { [inner[0], inner[1] + bh * 0.02, inner[2], bh * 0.72] };
                out.push(round(Role::Edge, b, nth(k)).say(t.under()).left().fit(1).up(if low { Up::Bottom } else { Up::Top }).at(inner));
                out.last_mut().unwrap().item = Some(t.at);
            }
            for (k, t) in tops.iter().take(4).enumerate() {
                let (right, low) = (k == 1 || k == 2, k >= 2);
                let g = s * 0.01;
                let b = [if right { c.0 + g } else { c.0 - q - g }, if low { c.1 + g } else { c.1 - q - g }, q, q];
                out.push(sh(Role::Node, "pieWedge", b, nth(k)).turn(90. * k as f32).say(t.head()).at([b[0] + q * if right { 0.02 } else { 0.27 }, b[1] + q * if low { 0.02 } else { 0.27 }, q * 0.71, q * 0.71]));
            }
        }
        How::RadialCycle | How::Radial | How::RadialOut | How::RadialIn | How::RadialVenn => {
            let c = (w / 2., h / 2.);
            let s = w.min(h);
            let lead = &tops[0];
            let round_: Vec<&N> = lead.kids.iter().chain(&tops[1..]).collect();
            let m = round_.len();
            let step = if m > 1 { (std::f32::consts::PI / m as f32).sin() } else { 1. };
            let (lead_d, most) = match how {
                How::RadialVenn => (0.5, 0.36),
                How::Radial => (0.3, 0.3),
                How::RadialCycle => (0.36, 0.26),
                How::RadialOut => (0.25, 0.27),
                _ => (0.26, 0.26),
            };
            let mut d = s * most;
            for _ in 0..4 {
                d = (s * most).min((s - d) * step * 0.92);
            }
            let r = (s - d) / 2.;
            let ld = if m == 0 { s * 0.6 } else { s * lead_d };
            let deg = |k: usize| -90. + 360. * k as f32 / m.max(1) as f32;
            for k in 0..m {
                let (a, p) = (deg(k), polar(c, r, deg(k)));
                match how {
                    How::Radial => out.push(path(Role::Line, &[polar(c, ld / 2., a), polar(c, r - d / 2., a)], (k, m))),
                    How::RadialOut => {
                        let way = r - d / 2. - ld / 2.;
                        out.push(between(polar(c, ld / 2., a), polar(c, r - d / 2., a), (way * 0.7).max(1.), s * 0.1, (k, m)));
                    }
                    How::RadialIn => {
                        let mut m_ = between(p, c, r - ld / 2. + d * 0.1, s * 0.085, (k, m));
                        let (x, y) = polar(c, (r + ld / 2.) / 2., a);
                        (m_.b[0], m_.b[1]) = (x - m_.b[2] / 2., y - m_.b[3] / 2.);
                        out.push(m_);
                    }
                    How::RadialCycle => {
                        let (a, z) = (a - 0.4, a + 360. / m as f32 + 0.4);
                        let out_r = r + s * 0.035;
                        out.push(sh(Role::Arrow, "blockArc", [c.0 - out_r, c.1 - out_r, 2. * out_r, 2. * out_r], (k, m)).adj("adj1", ang(a)).adj("adj2", ang(z)).adj("adj3", 4_640));
                    }
                    _ => {}
                }
            }
            let role = if how == How::RadialVenn { Role::Venn } else { Role::Lead };
            out.push(disc(role, c, ld, (0, m + 1)).say(lead.head()));
            for (k, kid) in round_.iter().enumerate() {
                let p = polar(c, r, deg(k));
                let nth = if how == How::RadialVenn { (k + 1, m + 1) } else { (k, m) };
                out.push(if how == How::RadialIn {
                    let b = [p.0 - d / 2., p.1 - d * 0.4, d, d * 0.8];
                    round(Role::Node, b, nth).say(kid.whole()).fit(1).at(inset(b, 0.03, 0.03))
                } else {
                    disc(if how == How::RadialVenn { Role::Venn } else { Role::Node }, p, d, nth).say(kid.whole()).fit(1)
                });
            }
        }
        How::Org | How::OrgAcross => {
            let across = how == How::OrgAcross;
            let mut all = Tree::default();
            let mut at = 0.;
            for t in tops {
                let part = org(t, 0);
                all.take(part, at, 0.);
                at = all.w + 0.21;
            }
            // Laid out down the page, and for one that goes across turned over its corner.
            let (tw, th) = if across { (all.h * 1.9, all.w * 0.55) } else { (all.w, all.h) };
            let u = (w / tw).min(h / th);
            let (x0, y0) = ((w - tw * u) / 2., (h - th * u) / 2.);
            let put = |x: f32, y: f32| if across { (x0 + y * 1.9 * u, y0 + x * 0.55 * u) } else { (x0 + x * u, y0 + y * u) };
            let m = all.boxes.len();
            for (k, line) in all.lines.iter().enumerate() {
                let line: Vec<(f32, f32)> = line.iter().map(|(x, y)| put(*x, *y)).collect();
                out.push(path(Role::Line, &line, (k, all.lines.len())));
            }
            for (k, (item, x, y, deep)) in all.boxes.iter().enumerate() {
                let p = put(*x, *y);
                let b = if across { [p.0, p.1, 0.5 * 1.9 * u, 0.55 * u * 0.9] } else { [p.0, p.1, u, 0.5 * u] };
                out.push(sh(if *deep == 0 { Role::Lead } else { Role::Node }, "rect", b, (k, m)).say(vec![(*item, 0)]).at(inset(b, 0.02, 0.02)));
            }
        }
        How::Tree | How::TreeAcross | How::TreeTall => tree(how, tops, w, h, &mut out),
        How::TreeList => {
            // A column for each, what it has hung from its side.
            let gap = 0.25;
            let cw = w / (n as f32 + (n as f32 - 1.) * gap);
            let most = tops.iter().map(|t| t.kids.len()).max().unwrap_or(0) as f32;
            let bh = (cw * 0.5).min(h / (1. + most * 1.25));
            let bw = bh * 2.;
            let top = (h - bh * (1. + most * 1.25)) / 2.;
            let left = (w - bw * (n as f32 + (n as f32 - 1.) * gap)) / 2.;
            let all: usize = tops.iter().map(|t| t.kids.len()).sum();
            let mut j = 0;
            for (k, t) in tops.iter().enumerate() {
                let x = left + k as f32 * bw * (1. + gap);
                for (i, kid) in t.kids.iter().enumerate() {
                    let y = top + bh * 1.25 * (i as f32 + 1.);
                    out.push(path(Role::Line, &[(x + bw * 0.1, top + bh), (x + bw * 0.1, y + bh / 2.), (x + bw * 0.2, y + bh / 2.)], (j, all)));
                    let b = [x + bw * 0.2, y, bw * 0.8, bh];
                    out.push(round(Role::Edge, b, (j, all)).say(kid.whole()).fit(1).at(inset(b, 0.04, 0.04)));
                    j += 1;
                }
                let b = [x, top, bw, bh];
                out.push(round(Role::Node, b, nth(k)).say(t.head()).at(inset(b, 0.03, 0.03)));
            }
        }
        How::TableTree => {
            let deep = tops.iter().map(N::deep).max().unwrap_or(1);
            let leaves: usize = tops.iter().map(N::leaves).sum();
            let gap = w * 0.012;
            let (cw, rh) = (w / leaves as f32, h / deep as f32);
            fn go(n: &N, deep: usize, x: usize, nth: (usize, usize), (cw, rh, gap): (f32, f32, f32), out: &mut Vec<Sh>) {
                let wide = n.leaves();
                let b = [x as f32 * cw + gap / 2., deep as f32 * rh + gap / 2., wide as f32 * cw - gap, rh - gap];
                out.push(round(if deep == 0 { Role::Lead } else { Role::Node }, b, nth).say(n.head()).at(inset(b, 0.03, 0.03)).fit(deep.min(4) as u8));
                let mut at = x;
                for (k, kid) in n.kids.iter().enumerate() {
                    go(kid, deep + 1, at, (k, n.kids.len()), (cw, rh, gap), out);
                    at += kid.leaves();
                }
            }
            let mut at = 0;
            for (k, t) in tops.iter().enumerate() {
                go(t, 0, at, nth(k), (cw, rh, gap), &mut out);
                at += t.leaves();
            }
        }
        How::Venn => {
            let s = w.min(h);
            let c = (w / 2., h / 2.);
            let (r, ring) = match n {
                1 => (s * 0.45, 0.),
                2 => (s * 0.36, s * 0.26),
                3 => (s * 0.3, s * 0.2),
                _ => (s * 0.26, s * 0.23),
            };
            let from = if n == 2 { 180. } else { -90. };
            for (k, t) in tops.iter().enumerate() {
                let deg = from + 360. * k as f32 / n as f32;
                let p = polar(c, ring, deg);
                let (tx, ty) = polar(p, if n == 1 { 0. } else { r * 0.3 }, deg);
                let (bw, bh) = (r * 1.15, r * if n > 4 { 0.6 } else { 0.85 });
                out.push(sh(Role::Venn, "ellipse", [p.0 - r, p.1 - r, 2. * r, 2. * r], nth(k)).say(t.whole()).at([tx - bw / 2., ty - bh / 2., bw, bh]));
            }
        }
        How::VennRow => {
            let d = (w / (n as f32 * 0.8 + 0.2)).min(h);
            let left = (w - d * (n as f32 * 0.8 + 0.2)) / 2.;
            for (k, t) in tops.iter().enumerate() {
                out.push(disc(Role::Venn, (left + d / 2. + k as f32 * d * 0.8, h / 2.), d, nth(k)).say(t.whole()));
            }
        }
        How::VennStack | How::Target => {
            // One in another: all on one foot, or about one middle with the names beside.
            let s = w.min(h);
            let names = how == How::Target;
            let c = if names { (s / 2. + (w - s * 1.5).max(0.) / 2., h / 2.) } else { (w / 2., h / 2.) };
            // The first is the middle one of a target, and the outermost of a stack.
            for k in 0..n {
                let (part, k) = if names { (1. - k as f32 / n as f32, n - 1 - k) } else { (1. - 0.8 * k as f32 / n as f32, k) };
                let d = s * part;
                let y = if names { c.1 } else { h / 2. + s / 2. - d / 2. };
                let mut one = disc(Role::Node, (c.0, y), d, nth(k));
                one.item = Some(tops[k].at);
                if !names {
                    let below = s * 0.8 / n as f32;
                    one = one.say(tops[k].whole()).at(if k + 1 == n { inset(one_box(c.0, y, d), 0.15, 0.25) } else { [c.0 - d * 0.22, y - d / 2. + below * 0.18, d * 0.44, below * 0.72] });
                }
                out.push(one);
            }
            if names {
                let bh = (h * 0.72 / n as f32).min(h * 0.24);
                for (k, t) in tops.iter().enumerate() {
                    let (x, y) = (c.0 + s * 0.62, h * 0.04 + k as f32 * bh * 1.08);
                    let r = s * (k as f32 + 0.6) / n as f32 / 2.;
                    let to = polar(c, r, -48.);
                    out.push(path(Role::Path, &[(x, y + bh / 2.), (x - s * 0.06, y + bh / 2.), to], nth(k)));
                    out.push(sh(Role::Bare, "rect", [x, y, (w - x).max(1.), bh], nth(k)).say(t.whole()).left());
                }
            }
        }
        How::Nested => {
            for (k, t) in tops.iter().enumerate() {
                let part = k as f32 / n as f32;
                let b = [w * 0.025 * k as f32, h * 0.86 * part, w * (1. - 0.05 * k as f32), h * (1. - 0.86 * part) - h * 0.04 * k as f32];
                let line = h * 0.86 / n as f32;
                let kids = t.kids.len();
                out.push(sh(Role::Node, "roundRect", b, nth(k)).adj("adj", 8_500).say(t.head()).left().at([b[0] + b[2] * 0.03, b[1] + line * 0.1, b[2] * if kids > 0 { 0.34 } else { 0.94 }, line * 0.76]));
                for (j, kid) in t.kids.iter().enumerate() {
                    let cw = b[2] * 0.6 / kids as f32;
                    let kb = [b[0] + b[2] * 0.38 + j as f32 * cw, b[1] + line * 0.16, cw * 0.94, line * 0.64];
                    out.push(round(Role::Edge, kb, (j, kids)).say(kid.whole()).fit(1).at(inset(kb, 0.04, 0.04)));
                }
            }
        }
        How::TargetList => {
            // Half of a target, a bar out of each ring.
            let s = h;
            let left = s / 2.;
            for (k, t) in tops.iter().enumerate() {
                let d = s * (1. - k as f32 / n as f32 * 0.86);
                let y = (s - d) * 0.86 / 2. * 1. + k as f32 * h * 0.0;
                let top = h * 0.86 * k as f32 / n as f32 * 0.5 + y * 0.42;
                out.push(sh(Role::Node, "pie", [left - d / 2., h / 2. - d / 2., d, d], nth(k)).adj("adj1", ang(90.)).adj("adj2", ang(270.)));
                out.last_mut().unwrap().item = Some(t.at);
                let _ = top;
                let b = [left, h / 2. - d / 2., w - left, d];
                let line = (h * 0.86 / 2. / n as f32).min(d);
                out.push(sh(Role::Edge, "rect", b, nth(k)).say(t.head()).at([left + w * 0.01, b[1] + line * 0.1, (w - left) * if t.kids.is_empty() { 0.97 } else { 0.46 }, line * 0.8]));
                if !t.kids.is_empty() {
                    out.push(sh(Role::Bare, "rect", [left + (w - left) / 2., b[1] + line * 0.05, (w - left) * 0.48, line * 0.9], nth(k)).say(t.under()).left().fit(1));
                }
            }
        }
        How::Balance => {
            let two = [&tops[0], tops.get(1).unwrap_or(&tops[0])];
            let s = w.min(h * 1.1);
            let x0 = (w - s) / 2.;
            let c = w / 2.;
            // It leans to the side with more on it.
            let (a, b) = (two[0].kids.len() as f32, if n > 1 { two[1].kids.len() } else { 0 } as f32);
            let lean = ((b - a) * 4.).clamp(-8., 8.);
            out.push(sh(Role::Ground, "triangle", [c - s * 0.09, h * 0.82, s * 0.18, h * 0.18], (0, 1)));
            out.push(sh(Role::Ground, "rect", [x0 + s * 0.08, h * 0.78, s * 0.84, h * 0.035], (0, 1)).turn(lean));
            for (k, t) in two.iter().enumerate().take(n.min(2)) {
                let side = if k == 0 { -1. } else { 1. };
                let x = c + side * s * 0.24;
                let drop = (side * s * 0.24) * lean.to_radians().tan();
                let name = [x - s * 0.17, h * 0.01, s * 0.34, h * 0.15];
                out.push(round(Role::Pale, name, (k, 2)).say(t.head()).at(inset(name, 0.04, 0.04)));
                let m = t.kids.len().max(1) as f32;
                let bh = (h * 0.56 / m).min(h * 0.17);
                for (j, kid) in t.kids.iter().enumerate() {
                    let y = h * 0.775 + drop - bh * 1.05 * (j as f32 + 1.);
                    let b = [x - s * 0.16, y, s * 0.32, bh * 0.98];
                    out.push(round(Role::Node, b, (j, t.kids.len())).say(kid.whole()).fit(1).at(inset(b, 0.03, 0.03)));
                }
            }
        }
        How::Ideas => {
            // Two boxes side by side with an arrow up and one down at their edges.
            let b = [w * 0.12, h * 0.16, w * 0.76, h * 0.68];
            out.push(round(Role::Edge, b, (0, 1)));
            out.push(path(Role::Path, &[(w / 2., h * 0.24), (w / 2., h * 0.76)], (0, 1)));
            for (k, t) in tops.iter().take(2).enumerate() {
                let x = if k == 0 { b[0] } else { w / 2. };
                out.push(sh(Role::Bare, "rect", [x, b[1], b[2] / 2., b[3]], (k, 2)).say(t.under()).left().fit(1).at(inset([x, b[1], b[2] / 2., b[3]], 0.05, 0.06)));
                let (aw, ah) = (w * 0.105, h * 0.74);
                let (mx, top) = if k == 0 { (w * 0.055, 0.) } else { (w - w * 0.055, h - ah) };
                let arrow = [mx - aw / 2., top, aw, ah];
                // Its words run up the first and down the second.
                let mut s = sh(Role::Node, if k == 0 { "upArrow" } else { "downArrow" }, arrow, (k, 2)).adj("adj1", 60_000).say(t.head()).at([mx - aw * 0.29, top + ah * if k == 0 { 0.14 } else { 0.02 }, aw * 0.58, ah * 0.84]);
                s.vert = if k == 0 { "vert270" } else { "vert" };
                out.push(s);
            }
        }
        How::PlusMinus => {
            let b = [w * 0.06, h * 0.1, w * 0.88, h * 0.86];
            out.push(sh(Role::Edge, "rect", b, (0, 1)));
            let s = (w * 0.13).min(h * 0.26);
            out.push(sh(Role::Node, "mathPlus", [b[0] - s * 0.4, b[1] - s * 0.4, s, s], (0, 2)));
            out.push(sh(Role::Node, "mathMinus", [b[0] + b[2] - s * 0.6, b[1] - s * 0.4, s, s], (1, 2)));
            out.push(path(Role::Path, &[(w / 2., h * 0.18), (w / 2., h * 0.88)], (0, 1)));
            for (k, t) in tops.iter().take(2).enumerate() {
                let x = b[0] + k as f32 * b[2] / 2.;
                out.push(sh(Role::Bare, "rect", [x, b[1], b[2] / 2., b[3]], (k, 2)).say(t.whole()).left().at(inset([x, b[1], b[2] / 2., b[3]], 0.07, 0.12)));
            }
        }
        How::Apart | How::Together => {
            // Arrows away from one another, or to one another.
            let half = w / 2.;
            let ah = h.min(half * 0.9);
            for (k, t) in tops.iter().take(2).enumerate() {
                let right = (k == 1) == (how == How::Apart);
                let x = if k == 0 { 0. } else { half * 1.02 };
                let b = [x, (h - ah) / 2., half * 0.98, ah];
                out.push(sh(Role::Node, if right { "rightArrow" } else { "leftArrow" }, b, (k, 2)).adj("adj1", 50_000).adj("adj2", 35_000).say(t.whole()).at([x + b[2] * if right { 0.03 } else { 0.18 }, b[1] + ah * 0.26, b[2] * 0.79, ah * 0.48]));
            }
        }
        How::Counter => {
            // Two arrows past each other, over a sloping line, a box at each.
            for (k, t) in tops.iter().take(2).enumerate() {
                let up = k == 0;
                let s = h * 0.4;
                let b = [if up { w * 0.12 } else { w * 0.88 - s * 0.8 }, if up { h * 0.02 } else { h * 0.58 }, s * 0.8, s];
                out.push(sh(Role::Node, if up { "downArrow" } else { "upArrow" }, b, (k, 2)));
                out.last_mut().unwrap().item = Some(t.at);
                let words = if up { [w * 0.48, h * 0.02, w * 0.5, s] } else { [w * 0.02, h * 0.58, w * 0.5, s] };
                out.push(sh(Role::Bare, "rect", words, (k, 2)).say(t.whole()));
            }
            out.push(sh(Role::Arrow, "mathMinus", [w * 0.02, h * 0.42, w * 0.96, h * 0.16], (0, 1)).turn(-6.));
        }
        How::Against => {
            // One up and one down, the second a little to the side, each with its words at its right.
            for (k, t) in tops.iter().take(2).enumerate() {
                let up = k == 0;
                let (x, y) = if up { (w * 0.03, 0.) } else { (w * 0.12, h * 0.52) };
                let (aw, ah) = (w * 0.3, h * 0.48);
                out.push(sh(Role::Node, if up { "upArrow" } else { "downArrow" }, [x, y, aw, ah], (k, 2)));
                out.last_mut().unwrap().item = Some(t.at);
                let from = x + aw + w * 0.03;
                out.push(sh(Role::Bare, "rect", [from, y, w - from, ah], (k, 2)).say(t.whole()).left());
            }
        }
        How::Ribbon => {
            let ah = (w * 0.4).min(h);
            let b = [0., (h - ah) / 2., w, ah];
            out.push(sh(Role::Node, "leftRightRibbon", b, (0, 1)));
            for (k, t) in tops.iter().take(2).enumerate() {
                let tb = if k == 0 { [w * 0.12, b[1] + ah * 0.175, w * 0.33, ah * 0.49] } else { [w * 0.5, b[1] + ah * 0.335, w * 0.39, ah * 0.49] };
                let mut s = sh(Role::Bare, "rect", tb, (k, 2)).say(t.whole());
                // Its words are on the ribbon.
                s.nth = (usize::MAX, 1);
                out.push(s);
            }
        }
        How::Matrix | How::TitledMatrix | How::GridMatrix => {
            let titled = how == How::TitledMatrix;
            let four: Vec<&N> = if titled { tops[0].kids.iter().chain(&tops[1..]).take(4).collect() } else { tops.iter().take(4).collect() };
            let s = w.min(h);
            let (x0, y0) = ((w - s) / 2., (h - s) / 2.);
            match how {
                How::Matrix => out.push(sh(Role::Ground, "diamond", [x0, y0, s, s], (0, 1))),
                How::GridMatrix => out.push(sh(Role::Ground, "quadArrow", [x0, y0, s, s], (0, 1)).adj("adj1", 2_000).adj("adj2", 4_000).adj("adj3", 5_000)),
                _ => {}
            }
            for (k, t) in four.iter().enumerate() {
                let (right, low) = (k % 2 == 1, k >= 2);
                if titled {
                    let (bw, bh) = (w / 2., h / 2.);
                    let b = [if right { bw } else { 0. }, if low { bh } else { 0. }, bw, bh];
                    let mut one = sh(Role::Node, "round1Rect", b, (k, 4));
                    (one.flip, one.flip_v) = (!right, low);
                    out.push(one.say(t.whole()).at([b[0] + bw * 0.04, b[1] + if low { bh * 0.26 } else { bh * 0.04 }, bw * 0.92, bh * 0.7]));
                } else {
                    let side = s * if how == How::Matrix { 0.39 } else { 0.4 };
                    let near = if how == How::Matrix { 0.095 } else { 0.065 };
                    let far = if how == How::Matrix { 0.515 } else { 0.535 };
                    let b = [x0 + s * if right { far } else { near }, y0 + s * if low { far } else { near }, side, side];
                    out.push(sh(Role::Node, "roundRect", b, (k, 4)).say(t.whole()).at(inset(b, 0.05, 0.05)));
                }
            }
            if titled {
                let b = [w * 0.35, h * 0.375, w * 0.3, h * 0.25];
                out.push(sh(Role::Pale, "roundRect", b, (0, 1)).say(tops[0].head()).fit(1).at(inset(b, 0.05, 0.05)));
            }
        }
        How::Pyramid | How::PyramidDown => {
            let down = how == How::PyramidDown;
            let any = tops.iter().any(|t| !t.kids.is_empty());
            // With words of their own the bands go to one side.
            let pw = if any { w * 0.62 } else { w };
            let bh = h / n as f32;
            for (k, t) in tops.iter().enumerate() {
                let from = if down { n - 1 - k } else { k } as f32;
                let (narrow, wide) = (pw * from / n as f32, pw * (from + 1.) / n as f32);
                let y = k as f32 * bh;
                let b = [(pw - wide) / 2., y, wide, bh];
                if any && !t.kids.is_empty() {
                    let x = (pw + narrow) / 2.;
                    out.push(sh(Role::Edge, "rect", [x, y, w - x, bh], nth(k)).say(t.under()).left().fit(1).at([pw / 2. + wide / 2. + 4., y + 2., (w - pw / 2. - wide / 2. - 8.).max(8.), bh - 4.]));
                    out.last_mut().unwrap().item = Some(t.at);
                }
                let mut one = sh(Role::Node, "trapezoid", b, nth(k)).adj("adj", f64::from((wide - narrow) / 2. / wide.min(bh).max(0.01)) * 100_000.);
                one.flip_v = down;
                let tw = if narrow < 1. { wide * 0.5 } else { (narrow + wide) / 2. * 0.78 };
                out.push(one.say(t.head()).at([(pw - tw) / 2., y + bh * if narrow < 1. { if down { 0.04 } else { 0.42 } } else { 0.06 }, tw, bh * if narrow < 1. { 0.54 } else { 0.88 }]));
            }
        }
        How::PyramidList => {
            let s = h.min(w * 0.72);
            out.push(sh(Role::Lead, "triangle", [w * 0.08, h - s, s, s], (0, 1)));
            for (k, (t, (y, tall))) in tops.iter().zip(bands(n, s * 0.72, 0.12)).enumerate() {
                let b = [w * 0.08 + s / 2., h - s + s * 0.1 + y, (s * 0.65).min(w * 0.92 - s / 2.), tall];
                out.push(sh(Role::Edge, "roundRect", b, nth(k)).say(t.whole()).at(inset(b, 0.05, 0.05)));
            }
        }
        How::PyramidParts => {
            // Rows of triangles, one more in each, the middle ones upside down.
            let rows = (1..).find(|r: &usize| r * r >= n).unwrap_or(1);
            let s = w.min(h);
            let (x0, y0) = ((w - s) / 2., (h - s) / 2.);
            let side = s / rows as f32;
            for (k, t) in tops.iter().enumerate() {
                let r = (0..rows).find(|r| k < (r + 1) * (r + 1)).unwrap_or(0);
                let j = k - r * r;
                let x = x0 + s / 2. - side * (r as f32 + 1.) / 2. + j as f32 * side / 2.;
                let b = [x, y0 + r as f32 * side, side, side];
                let over = j % 2 == 1;
                out.push(sh(Role::Node, "triangle", b, nth(k)).turn(if over { 180. } else { 0. }).say(t.whole()).at([x + side * 0.27, b[1] + side * if over { 0.04 } else { 0.5 }, side * 0.46, side * 0.44]));
            }
        }
        How::Captions | How::PictureGrid | How::Captioned | How::PictureBlocks => {
            let (tall, gap) = match how {
                How::Captions => (0.75, 0.1),
                How::PictureGrid => (1.13, 0.12),
                How::Captioned => (1.15, 0.12),
                _ => (0.8, 0.14),
            };
            for (k, (t, b)) in tops.iter().zip(grid(n, w, h, tall, gap)).enumerate() {
                let [x, y, bw, bh] = b;
                match how {
                    How::Captions => {
                        out.push(sh(Role::Image, "rect", [x, y, bw, bh * 0.77], nth(k)).picture(t.at));
                        out.push(sh(Role::Bare, "rect", [x, y + bh * 0.79, bw, bh * 0.21], nth(k)).say(t.whole()));
                    }
                    How::PictureGrid => {
                        out.push(sh(Role::Bare, "rect", [x, y, bw, bh * 0.12], nth(k)).say(t.whole()).left().up(Up::Bottom));
                        out.push(sh(Role::Image, "rect", [x, y + bh * 0.13, bw, bh * 0.87], nth(k)).picture(t.at));
                    }
                    How::Captioned => {
                        out.push(sh(Role::Edge, "rect", b, nth(k)));
                        out.last_mut().unwrap().item = Some(t.at);
                        out.push(sh(Role::Image, "rect", [x + bw * 0.05, y + bw * 0.05, bw * 0.9, bh * 0.66], nth(k)).picture(t.at));
                        let words = [x + bw * 0.05, y + bh * 0.74, bw * 0.9, bh * 0.22];
                        out.push(sh(Role::Bare, "rect", words, nth(k)).say(t.whole()));
                    }
                    _ => {
                        out.push(sh(Role::Image, "rect", [x + bw * 0.28, y, bw * 0.72, bh], nth(k)).picture(t.at));
                        let words = [x, y + bh * 0.4, bw * 0.42, bw * 0.42];
                        out.push(sh(Role::Node, "rect", words, nth(k)).say(t.whole()).at(inset(words, 0.05, 0.05)));
                    }
                }
            }
        }
        How::PictureColumns | How::PictureBand => {
            if how == How::PictureColumns {
                out.push(round(Role::Ground, [0., 0., w, h * 0.45], (0, 1)));
            }
            let gap = if how == How::PictureBand { 0.03 } else { 0.1 };
            let cw = (w * 0.96 / (n as f32 + (n as f32 - 1.) * gap)).min(h * 0.9);
            let left = (w - cw * (n as f32 + (n as f32 - 1.) * gap)) / 2.;
            for (k, t) in tops.iter().enumerate() {
                let x = left + k as f32 * cw * (1. + gap);
                if how == How::PictureBand {
                    let b = [x, 0., cw, h * 0.92];
                    out.push(round(Role::Node, b, nth(k)).say(t.whole()).at([x + cw * 0.05, h * 0.42, cw * 0.9, h * 0.36]));
                    let d = (h * 0.32).min(cw * 0.7);
                    out.push(disc(Role::Image, (x + cw / 2., h * 0.06 + d / 2.), d, nth(k)).picture(t.at));
                } else {
                    out.push(round(Role::Image, [x, h * 0.06, cw, h * 0.33], nth(k)).picture(t.at));
                    let (b, mut words) = ([x, h * 0.45, cw, h * 0.55], [x, h * 0.45, cw, h * 0.55]);
                    words = inset(words, 0.05, 0.04);
                    let mut one = sh(Role::Node, "round2SameRect", b, nth(k)).adj("adj1", 10_500).adj("adj2", 0.);
                    one.flip_v = true;
                    out.push(one.say(t.whole()).at(words).up(Up::Top));
                }
            }
            if how == How::PictureBand {
                out.push(sh(Role::Arrow, "leftRightArrow", [w * 0.04, h * 0.8, w * 0.92, h * 0.15], (0, 1)));
            }
        }
        How::PictureRows | How::PictureAccents | How::PictureStrips => {
            for (k, (t, (y, tall))) in tops.iter().zip(bands(n, h, if how == How::PictureRows { 0.1 } else { 0.25 })).enumerate() {
                match how {
                    How::PictureRows => {
                        let b = [0., y, w, tall];
                        let from = tall * 0.1 + (w * 0.2).max(8.) + w * 0.02;
                        out.push(round(Role::Node, b, nth(k)).say(t.whole()).left().at([from, y + tall * 0.05, (w * 0.98 - from).max(4.), tall * 0.9]));
                        out.push(round(Role::Image, [tall * 0.1, y + tall * 0.1, (w * 0.2).max(8.), tall * 0.8], nth(k)).picture(t.at));
                    }
                    How::PictureAccents => {
                        let b = [tall / 2., y, w - tall / 2., tall];
                        // One pointing right, turned to its picture.
                        let mut one = sh(Role::Node, "homePlate", b, nth(k)).adj("adj", 50_000);
                        one.flip = true;
                        out.push(one.say(t.whole()).at([tall * 1.06, y + tall * 0.04, w - tall * 1.2, tall * 0.92]));
                        out.push(disc(Role::Image, (tall / 2., y + tall / 2.), tall, nth(k)).picture(t.at));
                    }
                    _ => {
                        let b = [tall * 0.2, y + tall * 0.14, w - tall * 0.2, tall * 0.86];
                        out.push(sh(Role::Edge, "rect", b, nth(k)).say(t.whole()).left().at([tall * 0.95, b[1] + 2., w - tall * 1.05, b[3] - 4.]));
                        out.push(sh(Role::Image, "rect", [tall * 0.06, y, tall * 0.62, tall * 0.92], nth(k)).picture(t.at));
                    }
                }
            }
        }
        How::PictureNotes | How::PictureBends | How::PictureSteps => {
            let (tall, gap) = match how {
                How::PictureNotes => (1.1, 0.24),
                How::PictureBends => (0.98, 0.16),
                _ => (1.2, 0.5),
            };
            let boxes = if how == How::PictureSteps { row_of(n, w / 1.05, h, tall, gap) } else { grid(n, w, h, tall, gap) };
            for (k, (t, b)) in tops.iter().zip(boxes.iter().copied()).enumerate() {
                let [x, y, bw, bh] = b;
                match how {
                    How::PictureNotes => {
                        let body = [x + bw * 0.15, y + bh * 0.21, bw * 0.85, bh * 0.79];
                        out.push(sh(Role::Edge, "rect", body, nth(k)).say(t.under()).left().up(Up::Top).fit(1).at([body[0] + bw * 0.17, body[1] + bh * 0.03, body[2] - bw * 0.2, body[3] - bh * 0.05]));
                        out.last_mut().unwrap().item = Some(t.at);
                        out.push(sh(Role::Bare, "rect", [x + bw * 0.34, y, bw * 0.66, bh * 0.2], nth(k)).say(t.head()).left());
                        out.push(sh(Role::Image, "rect", [x, y, bw * 0.31, bw * 0.31], nth(k)).picture(t.at));
                    }
                    How::PictureBends => {
                        let any = !t.kids.is_empty();
                        let body = [x, y, bw, bh * 0.74];
                        let mut top = sh(Role::Edge, "round2SameRect", body, nth(k)).adj("adj1", 8_000).adj("adj2", 0.);
                        if any {
                            top = top.say(t.under()).left().up(Up::Top).fit(1).at(inset(body, 0.04, 0.04));
                        }
                        top.item = Some(t.at);
                        out.push(top);
                        let foot = [x, y + bh * 0.74, bw, bh * 0.26];
                        out.push(sh(Role::Node, "rect", foot, nth(k)).say(t.head()).left().at([x + bw * 0.03, foot[1], bw * 0.62, foot[3]]));
                        let d = bw * 0.3;
                        out.push(disc(Role::Image, (x + bw * 0.86, y + bh * 0.84), d, nth(k)).picture(t.at));
                    }
                    _ => {
                        out.push(round(Role::Image, [x, y, bw, bh * 0.66], nth(k)).picture(t.at));
                        let words = [x + bw * 0.16, y + bh * 0.5, bw, bh * 0.5];
                        out.push(round(Role::Node, words, nth(k)).say(t.whole()).at(inset(words, 0.04, 0.05)));
                        if k + 1 < n {
                            let ay = y + bh * 0.33;
                            out.push(between((x + bw, ay), (boxes[k + 1][0], ay), bw * 0.193, bw * 0.24, (k, n - 1)));
                        }
                    }
                }
            }
        }
    }
    out
}

fn one_box(x: f32, y: f32, d: f32) -> [f32; 4] {
    [x - d / 2., y - d / 2., d, d]
}

/// Boxes in one row, in its middle.
fn row_of(n: usize, w: f32, h: f32, tall: f32, gap: f32) -> Vec<[f32; 4]> {
    let m = n as f32 + (n as f32 - 1.) * gap;
    let bw = (w / m).min(h / tall);
    let left = (w - bw * m) / 2.;
    (0..n).map(|k| [left + k as f32 * bw * (1. + gap), (h - bw * tall) / 2., bw, bw * tall]).collect()
}

fn line_arrow(points: &[(f32, f32)], nth: (usize, usize)) -> Sh {
    let mut out = path(Role::Path, points, nth);
    out.head = true;
    out
}

/// An arrow round part of a ring of radius `r`, clockwise from one angle to another.
fn ring_arrow(c: (f32, f32), r: f32, thick: f32, from: f32, to: f32, nth: (usize, usize)) -> Sh {
    // The box is the ring's to the arrow's own outer edge.
    let half = r + thick;
    let part = |v: f32| f64::from(v / (2. * half)) * 100_000.;
    let head = (thick * 1.4 / r).to_degrees();
    sh(Role::Arrow, "circularArrow", [c.0 - half, c.1 - half, 2. * half, 2. * half], nth)
        .adj("adj1", part(thick))
        .adj("adj2", ang(head))
        .adj("adj3", ang(to - head))
        .adj("adj4", ang(from))
        .adj("adj5", part(thick * 1.1))
}

/// An arrow round from one side to the other, by the foot or by the top.
fn turn(c: (f32, f32), r: f32, from: f32, to: f32, low: bool, nth: (usize, usize)) -> Sh {
    if low {
        // Clockwise is over the top; by the foot it is the same one upside down.
        let mut out = ring_arrow(c, r, r * 0.14, -from, -to, nth);
        out.flip_v = true;
        out
    } else {
        ring_arrow(c, r, r * 0.14, from, to, nth)
    }
}

/// Boxes and the lines between them, in units of a box's width.
#[derive(Default)]
struct Tree {
    w: f32,
    h: f32,
    /// The item, its corner, and how deep it is.
    boxes: Vec<(usize, f32, f32, usize)>,
    lines: Vec<Vec<(f32, f32)>>,
}

impl Tree {
    fn take(&mut self, other: Tree, x: f32, y: f32) {
        self.boxes.extend(other.boxes.into_iter().map(|(i, bx, by, d)| (i, bx + x, by + y, d)));
        self.lines.extend(other.lines.into_iter().map(|l| l.into_iter().map(|(lx, ly)| (lx + x, ly + y)).collect()));
        (self.w, self.h) = (self.w.max(other.w + x), self.h.max(other.h + y));
    }
}

/// An organization chart: helpers at the sides of the way down, those with
/// people of their own in a row, and the last ones hung under their own.
fn org(n: &N, deep: usize) -> Tree {
    const TALL: f32 = 0.5;
    const GAP: f32 = 0.21;
    let mut out = Tree::default();
    let helpers: Vec<&N> = n.kids.iter().filter(|k| k.helper).collect();
    let kids: Vec<&N> = n.kids.iter().filter(|k| !k.helper).collect();
    let hung = deep > 0 && !kids.is_empty() && kids.iter().all(|k| k.kids.is_empty());
    let mut row = Tree::default();
    // Where each one's middle is, or its side where they hang.
    let mut tops = Vec::new();
    for k in &kids {
        let part = org(k, deep + 1);
        let at = part.boxes.iter().find(|b| b.0 == k.at).map_or(0., |b| b.1);
        if hung {
            let y = if row.h > 0. { row.h + GAP } else { 0. };
            tops.push(y + TALL / 2.);
            row.take(part, 0.25, y);
        } else {
            let x = if row.w > 0. { row.w + GAP } else { 0. };
            tops.push(x + at + 0.5);
            row.take(part, x, 0.);
        }
    }
    let pairs = helpers.len().div_ceil(2);
    let under = TALL + GAP + pairs as f32 * (TALL + GAP);
    // It stands over the middle of what it has.
    let mine = if hung || tops.is_empty() { 0. } else { (tops[0] + tops[tops.len() - 1]) / 2. - 0.5 };
    let sides = if helpers.is_empty() { 0. } else { 1. + GAP / 2. - 0.5 };
    let shift = (sides - mine).max(0.);
    let x = mine + shift;
    out.boxes.push((n.at, x, 0., deep));
    (out.w, out.h) = (x + 1., TALL);
    for (k, helper) in helpers.iter().enumerate() {
        let y = TALL + GAP + (k / 2) as f32 * (TALL + GAP);
        let left = k % 2 == 0;
        let bx = if left { x + 0.5 - GAP / 2. - 1. } else { x + 0.5 + GAP / 2. };
        out.lines.push(vec![(x + 0.5, TALL), (x + 0.5, y + TALL / 2.), (if left { bx + 1. } else { bx }, y + TALL / 2.)]);
        out.boxes.push((helper.at, bx, y, deep + 1));
        (out.w, out.h) = (out.w.max(bx + 1.), out.h.max(y + TALL));
    }
    for t in &tops {
        out.lines.push(if hung { vec![(x + 0.1, TALL), (x + 0.1, under + t), (x + 0.25, under + t)] } else { vec![(x + 0.5, TALL), (x + 0.5, under - GAP / 2.), (t + shift, under - GAP / 2.), (t + shift, under)] });
    }
    out.take(row, if hung { x } else { shift }, if kids.is_empty() { 0. } else { under });
    if kids.is_empty() {
        out.h = out.h.max(TALL);
    }
    out
}

/// A tree with each over what is under it, down the page or across it.
fn tree(how: How, tops: &[N], w: f32, h: f32, out: &mut Vec<Sh>) {
    let deep = tops.iter().map(N::deep).max().unwrap_or(1) as f32;
    let leaves = tops.iter().map(N::leaves).sum::<usize>() as f32;
    let across = how != How::Tree;
    // A box, and the room to the next one beside it and below it, in its own width.
    let (tall, beside, below) = match how {
        How::Tree => (0.635, 0.22, 0.29),
        How::TreeAcross => (0.5, 0.075, 0.4),
        _ => (0.19, 0.06, 0.2),
    };
    let u = if across { (w / (deep + (deep - 1.) * below)).min(h / (leaves * (tall + beside) - beside)) } else { (w / (leaves * (1. + beside) - beside)).min(h / (deep * tall + (deep - 1.) * below + 0.06)) };
    let (whole_w, whole_h) = if across { (u * (deep + (deep - 1.) * below), u * (leaves * (tall + beside) - beside)) } else { (u * (leaves * (1. + beside) - beside), u * (deep * tall + (deep - 1.) * below)) };
    let (x0, y0) = ((w - whole_w) / 2., (h - whole_h) / 2.);
    struct Say<'a> {
        across: bool,
        shadow: bool,
        u: f32,
        tall: f32,
        beside: f32,
        below: f32,
        at: (f32, f32),
        lines: &'a mut Vec<Sh>,
        boxes: &'a mut Vec<Sh>,
        count: usize,
    }
    fn go(n: &N, deep: usize, first: f32, s: &mut Say, all: usize) -> [f32; 4] {
        let (u, d) = (s.u, deep as f32);
        let mid = first + n.leaves() as f32 / 2.;
        let b = if s.across { [s.at.0 + d * u * (1. + s.below), s.at.1 + (mid * (s.tall + s.beside) - (s.tall + s.beside) / 2.) * u, u, u * s.tall] } else { [s.at.0 + (mid * (1. + s.beside) - (1. + s.beside) / 2.) * u, s.at.1 + d * u * (s.tall + s.below), u, u * s.tall] };
        let nth = (s.count, all);
        s.count += 1;
        let role = if deep == 0 { Role::Lead } else { Role::Node };
        if s.shadow {
            // A plain card, and the words on one before it.
            let back = [b[0], b[1], b[2] * 0.9, b[3] * 0.9];
            s.boxes.push(round(role, back, nth));
            s.boxes.last_mut().unwrap().item = Some(n.at);
            let front = [b[0] + b[2] * 0.1, b[1] + b[3] * 0.15, b[2] * 0.9, b[3] * 0.9];
            s.boxes.push(round(Role::Edge, front, nth).say(n.head()).at(inset(front, 0.03, 0.03)));
        } else {
            let one = if s.tall < 0.4 { sh(role, "rect", b, nth) } else { round(role, b, nth) };
            s.boxes.push(one.say(n.head()).at(inset(b, 0.03, 0.03)));
        }
        let mut at = first;
        for k in &n.kids {
            let to = go(k, deep + 1, at, s, all);
            at += k.leaves() as f32;
            let way = if s.across {
                let (a, z) = ((b[0] + b[2], b[1] + b[3] / 2.), (to[0], to[1] + to[3] / 2.));
                let x = (a.0 + z.0) / 2.;
                vec![a, (x, a.1), (x, z.1), z]
            } else {
                let (a, z) = ((b[0] + b[2] * 0.45, b[1] + b[3] * 0.9), (to[0] + to[2] * 0.45, to[1]));
                let y = z.1 - (z.1 - a.1) * 0.35;
                vec![a, (a.0, y), (z.0, y), z]
            };
            let nth = (s.lines.len(), all);
            s.lines.push(path(Role::Line, &way, nth));
        }
        b
    }
    fn size(n: &N) -> usize {
        1 + n.kids.iter().map(size).sum::<usize>()
    }
    let all: usize = tops.iter().map(size).sum();
    let (mut lines, mut boxes) = (Vec::new(), Vec::new());
    let mut s = Say { across, shadow: how == How::Tree, u, tall, beside, below, at: (x0, y0), lines: &mut lines, boxes: &mut boxes, count: 0 };
    let mut at = 0.;
    for t in tops {
        go(t, 0, at, &mut s, all);
        at += t.leaves() as f32;
    }
    out.append(&mut lines);
    out.append(&mut boxes);
}

/// The same from right to left.
pub(super) fn mirrored(mut shapes: Vec<Sh>, w: f32) -> Vec<Sh> {
    for s in &mut shapes {
        s.b[0] = w - s.b[0] - s.b[2];
        s.tb[0] = w - s.tb[0] - s.tb[2];
        s.rot = (-s.rot).rem_euclid(360.);
        // One that says a direction turns with it.
        if !matches!(s.prst, "rect" | "roundRect" | "ellipse" | "") {
            s.flip = !s.flip;
        }
        let wide = s.b[2];
        s.path.iter_mut().for_each(|p| p.0 = wide - p.0);
    }
    shapes
}
