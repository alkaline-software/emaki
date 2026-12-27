//! How a mark is drawn, written into the file with it, so that every reader shows the same: a small drawing in the page's own units, the mark's box its bounds.

use std::fmt::Write as _;

use hayro_syntax::object::{Rect, Stream};

use super::mark::{Dash, Kind, Mark, Rgb, Spot};
use super::typeset::{self, Faces};
use super::val::{name, num, nums, Dic, Id, Val};

/// A drawing being written down.
#[derive(Default)]
struct Pen(String);

impl Pen {
    fn put(&mut self, all: &[f64], op: &str) {
        all.iter().for_each(|v| _ = write!(self.0, "{} ", num(*v)));
        self.0 += op;
        self.0.push('\n');
    }
    fn ink(&mut self, c: Rgb, op: &str) {
        self.put(&c.map(|v| v as f64), op);
    }
    fn to(&mut self, p: Spot) {
        self.put(&p, "m");
    }
    fn line(&mut self, p: Spot) {
        self.put(&p, "l");
    }
    /// The width and the way of a line, with round ends.
    fn wide(&mut self, m: &Mark) {
        self.put(&[m.wide as f64], "w");
        self.0 += if m.dash == Dash::Dashed { "0 J 1 j\n" } else { "1 J 1 j\n" };
        if let Some([on, off]) = m.dash.steps(m.wide as f64) {
            _ = writeln!(self.0, "[{} {}] 0 d", num(on), num(off));
        }
    }
    fn round(&mut self, [x0, y0, x1, y1]: [f64; 4], r: f64) {
        let r = r.min((x1 - x0) / 2.).min((y1 - y0) / 2.).max(0.);
        let k = r * 0.4477;
        self.to([x0 + r, y0]);
        self.line([x1 - r, y0]);
        self.put(&[x1 - k, y0, x1, y0 + k, x1, y0 + r], "c");
        self.line([x1, y1 - r]);
        self.put(&[x1, y1 - k, x1 - k, y1, x1 - r, y1], "c");
        self.line([x0 + r, y1]);
        self.put(&[x0 + k, y1, x0, y1 - k, x0, y1 - r], "c");
        self.line([x0, y0 + r]);
        self.put(&[x0, y0 + k, x0 + k, y0, x0 + r, y0], "c");
    }
    fn oval(&mut self, [x0, y0, x1, y1]: [f64; 4]) {
        let (cx, cy, rx, ry) = ((x0 + x1) / 2., (y0 + y1) / 2., (x1 - x0) / 2., (y1 - y0) / 2.);
        let (kx, ky) = (rx * 0.5523, ry * 0.5523);
        self.to([x1, cy]);
        self.put(&[x1, cy + ky, cx + kx, y1, cx, y1], "c");
        self.put(&[cx - kx, y1, x0, cy + ky, x0, cy], "c");
        self.put(&[x0, cy - ky, cx - kx, y0, cx, y0], "c");
        self.put(&[cx + kx, y0, x1, cy - ky, x1, cy], "c");
        self.0 += "h\n";
    }
}

/// Which way a curve goes through `b` between the points beside it, a unit of its length: the nearer of the two has the more say, or a short step beside a long one would swing out past it.
fn way(a: Spot, b: Spot, c: Spot) -> Spot {
    let (u, v) = ((b[0] - a[0]).hypot(b[1] - a[1]), (c[0] - b[0]).hypot(c[1] - b[1]));
    let of = |n: usize| match (u > 1e-9, v > 1e-9) {
        (true, true) => ((b[n] - a[n]) / u * v + (c[n] - b[n]) / v * u) / (u + v),
        (true, false) => (b[n] - a[n]) / u,
        (false, true) => (c[n] - b[n]) / v,
        _ => 0.,
    };
    [of(0), of(1)]
}

fn curve([a, b, c, d]: [Spot; 4]) -> [Spot; 3] {
    let (from, to, third) = (way(a, b, c), way(b, c, d), (c[0] - b[0]).hypot(c[1] - b[1]) / 3.);
    [[b[0] + from[0] * third, b[1] + from[1] * third], [c[0] - to[0] * third, c[1] - to[1] * third], c]
}

/// The curves through the points of a stroke, each its two handles and its end.
pub fn curves(stroke: &[Spot]) -> Vec<[Spot; 3]> {
    let at = |ix: isize| stroke[ix.clamp(0, stroke.len() as isize - 1) as usize];
    (0..stroke.len().saturating_sub(1) as isize).map(|ix| curve([ix - 1, ix, ix + 1, ix + 2].map(at))).collect()
}

/// The same through the points of a line that comes back to its beginning.
pub fn closed_curves(line: &[Spot]) -> Vec<[Spot; 3]> {
    let n = line.len();
    if n < 3 {
        return Vec::new();
    }
    (0..n).map(|ix| curve([ix + n - 1, ix, ix + 1, ix + 2].map(|ix| line[ix % n]))).collect()
}

/// What a signature's stamp is called in the file, by which it is known again.
pub(super) const SIGNED: &str = "Signature";
/// What a loupe's is.
pub(super) const LOUPE: &str = "Loupe";
/// The least and the most a loupe enlarges.
pub const ZOOMS: (f32, f32) = (1.25, 8.);
/// How far round its rim a loupe's knob goes from the least to the most, and where it begins, clockwise from the top.
const ROUND: (f64, f64) = (300., -150.);

/// What a loupe shows, as the file has it: the page's own drawing by itself, and those of the marks under it.
pub(super) struct Glass {
    pub(super) page: Id,
    pub(super) marks: Vec<Id>,
}

/// Where the knob is that says how far a loupe enlarges, on a page that stands turned by quarters.
pub fn knob(m: &Mark, turn: u8) -> Spot {
    let ([a, b, c, d, e, f], (w, h)) = upright(m.rect, turn);
    let (least, most) = ZOOMS;
    let part = ((m.zoom / least).ln() / (most / least).ln()).clamp(0., 1.) as f64;
    let (sin, cos) = (ROUND.1 + ROUND.0 * part).to_radians().sin_cos();
    let (x, y) = (w / 2. * (1. + sin), h / 2. * (1. + cos));
    [a * x + c * y + e, b * x + d * y + f]
}

/// How far a loupe enlarges with its knob at a point, or as near to it as it goes.
pub fn turned_to(m: &Mark, at: Spot, turn: u8) -> f32 {
    let ([a, b, c, d, e, f], (w, h)) = upright(m.rect, turn);
    // Back into the box standing upright: it is only turned and moved.
    let (dx, dy) = (at[0] - e, at[1] - f);
    let (x, y) = (a * dx + b * dy - w / 2., c * dx + d * dy - h / 2.);
    let angle = x.atan2(y).to_degrees();
    let part = ((angle - ROUND.1) / ROUND.0).clamp(0., 1.) as f32;
    ZOOMS.0 * (ZOOMS.1 / ZOOMS.0).powf(part)
}

/// How far a loupe enlarges, how wide its rim is and in what color, out of its drawing.
pub(super) fn enlarged(form: &Stream<'_>) -> Option<(f32, f32, Rgb)> {
    let drawn = form.decoded().ok()?;
    let drawn = std::str::from_utf8(&drawn).ok()?;
    let (mut nums, mut zoom, mut wide, mut ink) = (Vec::<f32>::new(), None, 0., [0.; 3]);
    for word in drawn.split_ascii_whitespace().take(400) {
        if let Ok(v) = word.parse::<f32>() {
            nums.push(v.is_finite().then_some(v)?);
            continue;
        }
        match (word, &nums[..]) {
            ("cm", [z, ..]) => zoom = zoom.or(Some(*z)),
            ("w", [w]) => wide = w.clamp(0., 200.),
            ("RG", [r, g, b]) => ink = [*r, *g, *b].map(|v| v.clamp(0., 1.)),
            _ => {}
        }
        nums.clear();
    }
    zoom.filter(|z| *z >= 1.).map(|z| (z.min(ZOOMS.1), wide, ink))
}

/// The drawing of a loupe: the page again, held to the glass, larger about its middle; every reader draws it as sharp as the page.
pub(super) fn loupe(m: &Mark, glass: &Glass) -> Val {
    let mut pen = Pen::default();
    let [x0, y0, x1, y1] = m.rect;
    let half = (m.wide as f64 / 2.).min((x1 - x0) / 4.).max(0.);
    let inside = [x0 + half, y0 + half, x1 - half, y1 - half];
    pen.0 += "q\n";
    pen.oval(inside);
    pen.0 += "W n\n";
    pen.ink([1.; 3], "rg");
    pen.put(&[x0, y0, x1 - x0, y1 - y0], "re");
    pen.0 += "f\n";
    let z = m.zoom as f64;
    pen.put(&[z, 0., 0., z, (x0 + x1) / 2. * (1. - z), (y0 + y1) / 2. * (1. - z)], "cm");
    pen.0 += "/P Do\n";
    let mut all = Dic::new([("P", Val::Ref(glass.page))]);
    for (n, id) in glass.marks.iter().enumerate() {
        all.put(&format!("M{n}"), Val::Ref(*id));
        _ = writeln!(pen.0, "/M{n} Do");
    }
    pen.0 += "Q\n";
    if m.wide > 0. {
        pen.ink(m.ink.unwrap_or([0.5; 3]), "RG");
        pen.put(&[m.wide as f64], "w");
        pen.oval(inside);
        pen.0 += "S\n";
    }
    form(m.rect, Dic::new([("XObject", Val::Dict(all))]), pen.0.as_bytes())
}

/// The most a signature's drawing is read of.
const INK_BYTES: usize = 8 << 20;

/// The outlines a signature is drawn as, with the bounds they stand in and their ink: read out of its own drawing, and none where that is anything but one ink filled.
pub(super) fn outlines(form: &Stream<'_>) -> Option<([f64; 4], Vec<Vec<Spot>>, Rgb)> {
    let bounds = form.dict().get::<Rect>("BBox")?;
    if form.dict().contains_key("Matrix") {
        return None;
    }
    let drawn = form.decoded().ok()?;
    let drawn = std::str::from_utf8(drawn.get(..drawn.len().min(INK_BYTES))?).ok()?;
    let (mut all, mut nums, mut ink) = (Vec::<Vec<Spot>>::new(), Vec::<f64>::new(), [0.; 3]);
    for word in drawn.split_ascii_whitespace() {
        if let Ok(v) = word.parse::<f64>() {
            nums.push(v.is_finite().then_some(v)?);
            continue;
        }
        match (word, &nums[..]) {
            ("rg", [r, g, b]) => ink = [*r as f32, *g as f32, *b as f32],
            ("m", [x, y]) => all.push(vec![[*x, *y]]),
            ("l", [x, y]) | ("c", [_, _, _, _, x, y]) => all.last_mut()?.push([*x, *y]),
            ("h" | "f" | "q" | "Q" | "/G" | "gs", []) => {}
            _ => return None,
        }
        nums.clear();
    }
    // Each comes back to where it began.
    for line in &mut all {
        if line.len() > 1 && line.first() == line.last() {
            line.pop();
        }
    }
    all.retain(|l| l.len() > 2);
    (!all.is_empty()).then_some(([bounds.x0, bounds.y0, bounds.x1, bounds.y1], all, ink))
}

/// Points of a stroke that say nothing the rest do not, taken out: those within `off` of the line between their neighbors.
pub fn thinned(stroke: &[Spot], off: f64) -> Vec<Spot> {
    stroke.iter().zip(thinly(stroke, off)).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Which of a stroke's points those are.
pub fn thinly(stroke: &[Spot], off: f64) -> Vec<bool> {
    if stroke.len() < 3 {
        return vec![true; stroke.len()];
    }
    let mut keep = vec![false; stroke.len()];
    (keep[0], keep[stroke.len() - 1]) = (true, true);
    let mut due = vec![(0, stroke.len() - 1)];
    while let Some((a, b)) = due.pop() {
        let ([ax, ay], [bx, by]) = (stroke[a], stroke[b]);
        let (dx, dy) = (bx - ax, by - ay);
        let long = dx.hypot(dy);
        let far = |p: &Spot| if long < 1e-9 { (p[0] - ax).hypot(p[1] - ay) } else { ((p[0] - ax) * dy - (p[1] - ay) * dx).abs() / long };
        let most = (a + 1..b).map(|n| (n, far(&stroke[n]))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((n, _)) = most.filter(|m| m.1 > off) {
            keep[n] = true;
            due.extend([(a, n), (n, b)]);
        }
    }
    keep
}

/// What turns a box standing upright on a page the file turns into the page's own units: words run by it.
pub fn upright([x0, y0, x1, y1]: [f64; 4], turn: u8) -> ([f64; 6], (f64, f64)) {
    let (w, h) = (x1 - x0, y1 - y0);
    match turn % 4 {
        0 => ([1., 0., 0., 1., x0, y0], (w, h)),
        1 => ([0., 1., -1., 0., x1, y0], (h, w)),
        2 => ([-1., 0., 0., -1., x1, y1], (w, h)),
        _ => ([0., -1., 1., 0., x0, y1], (h, w)),
    }
}

/// How large a box a mark's words take, its page as it is read, in lines `wide` at most.
pub fn text_box(m: &Mark, wide: Option<f64>, faces: &dyn Faces) -> (f64, f64) {
    let set = typeset::set(&m.words, &m.face, wide.map(|w| w - 2. * typeset::PAD), faces);
    let size = m.face.size as f64;
    (set.wide() * size + 2. * typeset::PAD + 0.5, set.lines() as f64 * size * typeset::LINE + 2. * typeset::PAD)
}

/// The drawing of a mark, and in `make` the objects it needs besides.
pub(super) fn draw(m: &Mark, faces: &dyn Faces, make: &mut dyn FnMut(Val) -> Id) -> Val {
    let (mut pen, mut res) = (Pen::default(), Dic::default());
    let [x0, y0, x1, y1] = m.rect;
    let ink = m.ink.unwrap_or([0.; 3]);
    let wide = m.wide as f64;
    if m.alpha < 1. || m.kind == Kind::Highlight {
        let mut gs = Dic::new([("Type", name("ExtGState")), ("ca", Val::Real(m.alpha as f64)), ("CA", Val::Real(m.alpha as f64))]);
        if m.kind == Kind::Highlight {
            gs.put("BM", name("Multiply"));
        }
        res.put("ExtGState", Val::Dict(Dic::new([("G", Val::Dict(gs))])));
        pen.0 += "/G gs\n";
    }
    match m.kind {
        Kind::Highlight => {
            pen.ink(m.ink.unwrap_or([1., 0.9, 0.3]), "rg");
            for [a, b, c, d] in &m.quads {
                pen.to(*a);
                pen.line(*b);
                pen.line(*d);
                pen.line(*c);
                pen.0 += "h\n";
            }
            pen.0 += "f\n";
        }
        Kind::Underline | Kind::Strike => {
            pen.ink(ink, "RG");
            for q in &m.quads {
                let (a, b, tall) = line_on(q, m.kind);
                pen.put(&[(tall * 0.06).max(0.5)], "w");
                pen.to(a);
                pen.line(b);
                pen.0 += "S\n";
            }
        }
        Kind::Ink => {
            pen.ink(ink, "RG");
            pen.wide(m);
            for stroke in m.strokes.iter().filter(|s| !s.is_empty()) {
                pen.to(stroke[0]);
                if stroke.len() == 1 {
                    pen.line([stroke[0][0] + 0.01, stroke[0][1]]);
                }
                for [a, b, c] in curves(stroke) {
                    pen.put(&[a[0], a[1], b[0], b[1], c[0], c[1]], "c");
                }
                pen.0 += "S\n";
            }
        }
        Kind::Line => {
            pen.ink(ink, "RG");
            pen.ink(ink, "rg");
            pen.wide(m);
            if let Some([a, .., b]) = m.strokes.first().map(|s| &s[..]) {
                let (a, b) = shaft(m, *a, *b);
                pen.to(a);
                pen.line(b);
                pen.0 += "S\n";
            }
            for head in [m.arrow(false), m.arrow(true)].into_iter().flatten() {
                pen.to(head[0]);
                pen.line(head[1]);
                pen.line(head[2]);
                pen.0 += "h f\n";
            }
        }
        Kind::Sign => {
            pen.ink(ink, "rg");
            for line in m.strokes.iter().filter(|l| l.len() > 2) {
                pen.to(line[0]);
                for [a, b, c] in closed_curves(line) {
                    pen.put(&[a[0], a[1], b[0], b[1], c[0], c[1]], "c");
                }
                pen.0 += "h\n";
            }
            pen.0 += "f\n";
        }
        Kind::Box | Kind::Oval | Kind::Polygon => {
            if let Some(fill) = m.fill {
                pen.ink(fill, "rg");
            }
            if wide > 0. && m.ink.is_some() {
                pen.ink(ink, "RG");
                if m.dash == Dash::None && m.kind != Kind::Polygon { pen.put(&[wide], "w") } else { pen.wide(m) }
            }
            let half = if m.ink.is_some() { wide / 2. } else { 0. }.min((x1 - x0) / 2.).min((y1 - y0) / 2.);
            let b = [x0 + half, y0 + half, x1 - half, y1 - half];
            match m.kind {
                Kind::Polygon => {
                    for (n, p) in m.strokes.iter().flatten().enumerate() {
                        if n == 0 { pen.to(*p) } else { pen.line(*p) }
                    }
                    pen.0 += "h\n";
                }
                Kind::Oval => pen.oval(b),
                _ if m.round > 0. => {
                    pen.round(b, m.round as f64 - half);
                    pen.0 += "h\n";
                }
                _ => pen.put(&[b[0], b[1], b[2] - b[0], b[3] - b[1]], "re"),
            }
            pen.0 += match (m.fill.is_some(), m.ink.is_some() && wide > 0.) {
                (true, true) => "B\n",
                (true, false) => "f\n",
                (false, true) => "S\n",
                _ => "n\n",
            };
        }
        Kind::Note => {
            let paper = m.ink.unwrap_or([1., 0.85, 0.3]);
            let dark = paper.map(|v| v * 0.62);
            pen.ink(paper, "rg");
            pen.ink(dark, "RG");
            let (w, h) = (x1 - x0, y1 - y0);
            let line = w.min(h) / 18.;
            pen.put(&[line], "w");
            pen.round([x0 + line, y0 + line, x1 - line, y1 - line], w.min(h) * 0.18);
            pen.0 += "h B\n1 J\n";
            for (at, to) in [(0.68, 0.74), (0.5, 0.74), (0.32, 0.56)] {
                pen.to([x0 + w * 0.27, y0 + h * at]);
                pen.line([x0 + w * to, y0 + h * at]);
            }
            pen.0 += "S\n";
        }
        Kind::Text => {
            if let Some(fill) = m.fill {
                pen.ink(fill, "rg");
                pen.put(&[x0, y0, x1 - x0, y1 - y0], "re");
                pen.0 += "f\n";
            }
            let (to, (w, h)) = upright(m.rect, m.turn);
            let set = typeset::set(&m.words, &m.face, Some(w - 2. * typeset::PAD), faces);
            pen.0 += "q\n";
            pen.put(&to, "cm");
            pen.0 += &String::from_utf8_lossy(&set.draw(&m.face, (w, h), false, None, &mut res, make));
            pen.0 += "Q\n";
        }
        // Drawn with what is under it (`loupe`).
        Kind::Loupe | Kind::Other => {}
    }
    form(m.rect, res, pen.0.as_bytes())
}

/// A drawing with its bounds and what it uses.
pub(super) fn form(bounds: [f64; 4], res: Dic, drawn: &[u8]) -> Val {
    let mut form = typeset::squeezed(drawn);
    if let Val::Stream(d, _) = &mut form {
        d.put("Type", name("XObject"));
        d.put("Subtype", name("Form"));
        d.put("BBox", nums(bounds));
        d.put("Resources", Val::Dict(res));
    }
    form
}

/// A line drawn on words, under them or through them, and how tall they are.
pub fn line_on([a, b, c, d]: &[Spot; 4], kind: Kind) -> (Spot, Spot, f64) {
    let part = if kind == Kind::Strike { 0.43 } else { 0.08 };
    let on = |foot: &Spot, top: &Spot| [foot[0] + (top[0] - foot[0]) * part, foot[1] + (top[1] - foot[1]) * part];
    (on(c, a), on(d, b), (a[0] - c[0]).hypot(a[1] - c[1]))
}

/// A line's two ends, short of its arrows' points, which are sharper than it is wide.
pub fn shaft(m: &Mark, a: Spot, b: Spot) -> (Spot, Spot) {
    let back = |head: Option<[Spot; 3]>, end: Spot| head.map_or(end, |[to, l, r]| [(l[0] + r[0]) / 2. * 0.7 + to[0] * 0.3, (l[1] + r[1]) / 2. * 0.7 + to[1] * 0.3]);
    (back(m.arrow(false), a), back(m.arrow(true), b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_keeps_its_shape_with_fewer_points() {
        let round: Vec<Spot> = (0..=200).map(|n| (n as f64 / 200. * std::f64::consts::TAU).sin_cos()).map(|(s, c)| [c * 50., s * 50.]).collect();
        let thin = thinned(&round, 0.3);
        assert!(thin.len() < 50 && thin.len() > 10 && thin[0] == round[0] && thin.last() == round.last(), "{}", thin.len());
        assert_eq!(thinned(&[[0., 0.], [1., 0.], [2., 0.]], 0.1), [[0., 0.], [2., 0.]]);
        assert_eq!(curves(&thin).len(), thin.len() - 1);
        assert!(curves(&[[1., 1.]]).is_empty() && curves(&[]).is_empty());
    }

    #[test]
    fn a_loupes_knob_says_how_far_it_enlarges() {
        for turn in 0..4 {
            for zoom in [1.25, 2., 5., 8.] {
                let m = Mark { rect: [10., 20., 110., 120.], zoom, ..Mark::new(1, Kind::Loupe) };
                let at = knob(&m, turn);
                assert!(((at[0] - 60.).hypot(at[1] - 70.) - 50.).abs() < 1e-6);
                assert!((turned_to(&m, at, turn) - zoom).abs() < 1e-3, "{turn} {zoom}");
            }
        }
    }

    #[test]
    fn words_stand_upright_on_a_turned_page() {
        let rect = [10., 20., 110., 60.];
        for turn in 0..4 {
            let ([a, b, c, d, e, f], (w, h)) = upright(rect, turn);
            // All four corners of the upright box are corners of the mark's.
            for (x, y) in [(0., 0.), (w, 0.), (0., h), (w, h)] {
                let (x, y) = (a * x + c * y + e, b * x + d * y + f);
                assert!([10., 110.].contains(&x) && [20., 60.].contains(&y), "turn {turn}: {x} {y}");
            }
        }
    }
}
