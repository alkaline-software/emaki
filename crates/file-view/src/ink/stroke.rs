//! Ink as it is held: a stroke of a brush through points on a page, and the drawing that so many strokes are. Nothing here is drawn or read; lengths are points of the page, right and down.

use std::sync::Arc;

pub use file_core::pdf_marks::Spot;

/// A page, a slide or a sheet, by the number its host gives it.
pub type Place = u64;
/// A drawing on a page, by the number its host gives it. None has 0.
pub type Id = u64;

/// Points in a centimeter and in a millimeter.
pub const CM: f64 = 72. / 2.54;
pub const MM: f64 = CM / 10.;

/// The way a brush is told by its look.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Pen,
    Pencil,
    Highlighter,
}

/// What a brush is filled with in place of one color: Office's own, by the names a file has for them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    #[default]
    None,
    Pencil,
    Rainbow,
    Galaxy,
    Lava,
    Ocean,
    RoseGold,
    Gold,
    Silver,
    Bronze,
}

impl Effect {
    /// Those a pen can be given, in the order Office lists them.
    pub const ALL: [Effect; 8] = [Effect::Rainbow, Effect::Galaxy, Effect::Lava, Effect::Ocean, Effect::RoseGold, Effect::Gold, Effect::Silver, Effect::Bronze];

    /// Its name in a file.
    pub fn token(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Pencil => "pencil",
            Effect::Rainbow => "rainbow",
            Effect::Galaxy => "galaxy",
            Effect::Lava => "lava",
            Effect::Ocean => "ocean",
            Effect::RoseGold => "rosegold",
            Effect::Gold => "gold",
            Effect::Silver => "silver",
            Effect::Bronze => "bronze",
        }
    }

    pub fn of(token: &str) -> Option<Effect> {
        Self::ALL.into_iter().chain([Effect::None, Effect::Pencil]).find(|e| e.token() == token)
    }

    /// The colors it goes through and back again, none for one of a single color.
    pub fn colors(self) -> &'static [u32] {
        match self {
            Effect::None | Effect::Pencil => &[],
            Effect::Rainbow => &[0xE8443A, 0xF39A2E, 0xF7D93B, 0x5DBB4B, 0x3A8FDB, 0x7A4CC2],
            Effect::Galaxy => &[0x1B1140, 0x4A1F78, 0xAE198D, 0x5A3FB5, 0x1E3C8C, 0x130B2E],
            Effect::Lava => &[0x5A0F0A, 0xB3200E, 0xEE5A16, 0xF9A825, 0xD13A10, 0x7A150B],
            Effect::Ocean => &[0x0B3C6E, 0x1471A8, 0x2BB3C9, 0x8ADFE0, 0x1D8DB8, 0x0E5488],
            Effect::RoseGold => &[0xB76E79, 0xE0A899, 0xF6D5CB, 0xD9958C, 0xA85C66],
            Effect::Gold => &[0x9C6F14, 0xD4A32A, 0xFBE38E, 0xE0B53C, 0xA97B18],
            Effect::Silver => &[0x7D8287, 0xB4B9BE, 0xF1F3F5, 0xC2C7CB, 0x8B9095],
            Effect::Bronze => &[0x6E4420, 0xA8713A, 0xE0B07A, 0xB98046, 0x7C4F27],
        }
    }

    /// The color that stands in for it where a program knows no effects, which a file has beside it. Galaxy's is the one Office writes.
    pub fn plain(self) -> Option<u32> {
        Some(match self {
            Effect::None | Effect::Pencil => return None,
            Effect::Rainbow => 0x3A8FDB,
            Effect::Galaxy => 0xAE198D,
            Effect::Lava => 0xEE5A16,
            Effect::Ocean => 0x1471A8,
            Effect::RoseGold => 0xD9958C,
            Effect::Gold => 0xD4A32A,
            Effect::Silver => 0xB4B9BE,
            Effect::Bronze => 0xA8713A,
        })
    }
}

/// How far across a page an effect goes through its colors once.
const TURN: f64 = 150.;

/// A brush: what a file's `inkml:brush` says, and what it says that is not understood here, kept to be written again.
#[derive(Clone, PartialEq, Debug)]
pub struct Brush {
    pub color: u32,
    /// How wide and how tall its tip is. A round tip is as tall as it is wide.
    pub wide: f64,
    pub tall: f64,
    /// A tip with corners, a highlighter's.
    pub flat: bool,
    /// What is under it is seen through it, as under a marker (`maskPen`).
    pub masks: bool,
    /// How much of it there is, 1 where it lets nothing through.
    pub there: f32,
    /// One width however hard it is pressed.
    pub steady: bool,
    /// Its points are joined by a curve and not by straight lines.
    pub curved: bool,
    pub effect: Effect,
    /// The properties of it that are none of the above: name, value, units.
    pub more: Vec<(String, String, Option<String>)>,
}

impl Default for Brush {
    fn default() -> Self {
        Brush { color: 0, wide: 0.53 * MM, tall: 0.53 * MM, flat: false, masks: false, there: 1., steady: false, curved: false, effect: Effect::None, more: Vec::new() }
    }
}

impl Brush {
    /// One as Office's pens make them, so many millimeters thick. A highlighter's thickness is its tip's height, and half of it its width.
    pub fn new(kind: Kind, color: u32, mm: f64, effect: Effect) -> Self {
        let tall = mm * MM;
        let of = Brush { color, wide: tall, tall, ..Default::default() };
        match kind {
            Kind::Pen => Brush { effect, color: effect.plain().unwrap_or(color), ..of },
            Kind::Pencil => Brush { effect: Effect::Pencil, ..of },
            Kind::Highlighter => Brush { wide: tall / 2., flat: true, masks: true, steady: true, ..of },
        }
    }

    pub fn kind(&self) -> Kind {
        if self.masks || self.flat {
            Kind::Highlighter
        } else if self.effect == Effect::Pencil {
            Kind::Pencil
        } else {
            Kind::Pen
        }
    }

    /// How much of its color it leaves. What a marker is over is seen through half of it, as PowerPoint's own PDF has it.
    pub fn strength(&self) -> f32 {
        let own = if self.masks { 0.5 } else { 1. };
        if self.effect == Effect::Pencil { (own * self.there).min(0.86) } else { own.min(self.there) }
    }

    /// How much wider it is drawn at a pressure from 0 to 1. The rule is that of Microsoft's own strokes: half of all there is draws it as wide as it says, and the three quarters a mouse is written with a third wider.
    pub fn swell(&self, press: f32) -> f64 {
        if self.steady { 1. } else { press as f64 * 1.5 + 0.25 }
    }

    /// The farthest from its middle it leaves ink.
    pub fn reach(&self, press: f32) -> f64 {
        if self.flat { self.wide.hypot(self.tall) / 2. } else { self.wide.max(self.tall) / 2. * self.swell(press) }
    }

    /// Its color at a place of the page: an effect's lies on the page, so strokes that cross have one color where they do.
    pub fn at(&self, p: Spot) -> [u8; 3] {
        let all = self.effect.colors();
        if all.is_empty() {
            return rgb(self.color);
        }
        let along = ((p[0] + p[1] * 0.6) / TURN).rem_euclid(1.) * all.len() as f64;
        let (n, t) = (along.floor() as usize % all.len(), along.fract());
        let (a, b) = (rgb(all[n]), rgb(all[(n + 1) % all.len()]));
        [0, 1, 2].map(|k| (a[k] as f64 + (b[k] as f64 - a[k] as f64) * t).round() as u8)
    }
}

pub(super) fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// A point a stroke goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dot {
    pub at: Spot,
    /// From 0 to 1.
    pub press: f32,
    /// Which point of the file's trace it was, `NEW` for one that was none.
    pub(super) of: u32,
}

pub(super) const NEW: u32 = u32::MAX;

impl Dot {
    pub fn new(at: Spot, press: f32) -> Self {
        Dot { at, press, of: NEW }
    }

    pub(super) fn between(a: &Dot, b: &Dot, t: f64) -> Dot {
        Dot { at: [0, 1].map(|k| a.at[k] + (b.at[k] - a.at[k]) * t), press: a.press + (b.press - a.press) * t as f32, of: if t < 0.5 { a.of } else { b.of } }
    }
}

/// One movement of a brush.
#[derive(Clone, PartialEq, Debug)]
pub struct Stroke {
    pub brush: Arc<Brush>,
    pub dots: Arc<Vec<Dot>>,
    /// The trace of the file's part it was read from, by its place among them.
    pub(super) of: Option<u32>,
}

/// A box: left, top, right, bottom.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Frame {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Frame {
    pub const fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Frame { x0, y0, x1, y1 }
    }

    /// Round all of these, none where there is not one.
    pub fn round(all: impl IntoIterator<Item = Spot>) -> Option<Self> {
        all.into_iter().fold(None, |b: Option<Frame>, p| Some(b.map_or(Frame::new(p[0], p[1], p[0], p[1]), |b| b.with(p))))
    }

    fn with(self, p: Spot) -> Self {
        Frame::new(self.x0.min(p[0]), self.y0.min(p[1]), self.x1.max(p[0]), self.y1.max(p[1]))
    }

    pub fn and(self, o: Frame) -> Self {
        Frame::new(self.x0.min(o.x0), self.y0.min(o.y0), self.x1.max(o.x1), self.y1.max(o.y1))
    }

    pub fn wide(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn tall(&self) -> f64 {
        self.y1 - self.y0
    }

    pub fn middle(&self) -> Spot {
        [(self.x0 + self.x1) / 2., (self.y0 + self.y1) / 2.]
    }

    pub fn out(self, by: f64) -> Self {
        self.out_by(by, by)
    }

    pub fn out_by(self, x: f64, y: f64) -> Self {
        Frame::new(self.x0 - x, self.y0 - y, self.x1 + x, self.y1 + y)
    }

    pub fn moved(self, by: Spot) -> Self {
        Frame::new(self.x0 + by[0], self.y0 + by[1], self.x1 + by[0], self.y1 + by[1])
    }

    pub fn has(&self, p: Spot) -> bool {
        (self.x0..=self.x1).contains(&p[0]) && (self.y0..=self.y1).contains(&p[1])
    }

    pub fn meets(&self, o: &Frame) -> bool {
        self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1
    }
}

impl Stroke {
    pub fn new(brush: Arc<Brush>, dots: Vec<Dot>) -> Self {
        Stroke { brush, dots: Arc::new(dots), of: None }
    }

    /// The box its points fill, which is what a file says of it.
    pub fn frame(&self) -> Frame {
        Frame::round(self.dots.iter().map(|d| d.at)).unwrap_or_default()
    }

    /// The box its ink fills.
    pub fn inked(&self) -> Frame {
        let press = self.dots.iter().map(|d| d.press).fold(0., f32::max);
        if self.brush.flat { self.frame().out_by(self.brush.wide / 2., self.brush.tall / 2.) } else { self.frame().out(self.brush.reach(press)) }
    }

    pub fn long(&self) -> f64 {
        self.dots.windows(2).map(|w| far(w[0].at, w[1].at)).sum()
    }

    /// Its points from one place to another, a point alone from itself to itself.
    pub(super) fn legs(&self) -> impl Iterator<Item = (Dot, Dot)> + '_ {
        let alone = (self.dots.len() == 1).then(|| (self.dots[0], self.dots[0]));
        alone.into_iter().chain(self.dots.windows(2).map(|w| (w[0], w[1])))
    }

    /// Whether its ink comes within `near` of a way from `a` to `b`.
    pub fn touched(&self, a: Spot, b: Spot, near: f64) -> bool {
        let way = Frame::round([a, b]).unwrap_or_default().out(near);
        self.inked().meets(&way) && self.legs().any(|(p, q)| apart((p.at, q.at), (a, b)) <= near + self.half(&p).max(self.half(&q)))
    }

    /// Half of how wide it is at a point, as an eraser meets it.
    fn half(&self, d: &Dot) -> f64 {
        if self.brush.flat { (self.brush.wide + self.brush.tall) / 4. } else { self.brush.reach(d.press) }
    }

    pub fn moved(&self, by: Spot) -> Self {
        self.put(|p| [p[0] + by[0], p[1] + by[1]])
    }

    /// Each of its points put somewhere else, its brush as it is.
    pub fn put(&self, to: impl Fn(Spot) -> Spot) -> Self {
        Stroke { dots: Arc::new(self.dots.iter().map(|d| Dot { at: to(d.at), ..*d }).collect()), ..self.clone() }
    }

    /// A part of it, as a stroke of its own of the same trace.
    fn part(&self, dots: Vec<Dot>) -> Self {
        Stroke { dots: Arc::new(dots), ..self.clone() }
    }

    /// What is left of it once an eraser so wide went from `a` to `b`: none where it was not touched, and no stroke where nothing is left.
    pub fn rubbed(&self, a: Spot, b: Spot, half: f64) -> Option<Vec<Stroke>> {
        if !self.touched(a, b, half) {
            return None;
        }
        let near = |d: &Dot| half + self.half(d) * 0.8;
        if self.dots.len() == 1 {
            return Some(Vec::new());
        }
        let (mut left, mut now, mut cut) = (Vec::new(), Vec::<Dot>::new(), false);
        for (p, q) in self.legs() {
            let at = |t: f64| Dot::between(&p, &q, t);
            let r = near(&p).max(near(&q));
            match gone(|t| to_way(at(t).at, a, b) - r) {
                None => {
                    if now.is_empty() {
                        now.push(p);
                    }
                    now.push(q);
                }
                Some((from, to)) => {
                    cut = true;
                    if from > 0. {
                        if now.is_empty() {
                            now.push(p);
                        }
                        now.push(at(from));
                    }
                    left.push(std::mem::take(&mut now));
                    if to < 1. {
                        now.extend([at(to), q]);
                    }
                }
            }
        }
        left.push(now);
        // A crumb no longer than it is wide is not left lying.
        let kept = |dots: &Vec<Dot>| dots.len() > 1 && dots.windows(2).map(|w| far(w[0].at, w[1].at)).sum::<f64>() > self.half(&dots[0]).max(0.4);
        cut.then(|| left.into_iter().filter(kept).map(|dots| self.part(dots)).collect())
    }

    /// What is left of it once the piece between two of the strokes it crosses was taken out at a place: all of it where it crosses none.
    pub fn snipped(&self, at: Spot, others: &[Stroke]) -> Vec<Stroke> {
        // How far along it a place is: the leg, and the part of that.
        let mut marks: Vec<f64> = Vec::new();
        for (n, (p, q)) in self.legs().enumerate() {
            let leg = Frame::round([p.at, q.at]).unwrap_or_default();
            for o in others.iter().filter(|o| o.frame().meets(&leg)) {
                marks.extend(o.legs().filter_map(|(a, b)| crossing((p.at, q.at), (a.at, b.at))).map(|t| n as f64 + t));
            }
        }
        let near = self.legs().enumerate().map(|(n, (p, q))| (n as f64 + nearest(at, p.at, q.at), to_way(at, p.at, q.at))).min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0., |n| n.0);
        let before = marks.iter().copied().filter(|m| *m < near).fold(f64::NAN, f64::max);
        let after = marks.iter().copied().filter(|m| *m > near).fold(f64::NAN, f64::min);
        let spot = |m: f64| {
            let n = (m.floor() as usize).min(self.dots.len().saturating_sub(2));
            Dot::between(&self.dots[n], &self.dots[(n + 1).min(self.dots.len() - 1)], m - n as f64)
        };
        let mut left = Vec::new();
        if before.is_finite() {
            left.push(self.dots.iter().take(before.floor() as usize + 1).copied().chain([spot(before)]).collect());
        }
        if after.is_finite() {
            left.push([spot(after)].into_iter().chain(self.dots.iter().skip(after.floor() as usize + 1).copied()).collect());
        }
        left.into_iter().map(|dots| self.part(dots)).filter(|s| s.long() > 0.4).collect()
    }

    /// How much of it is inside a closed line drawn round it, from 0 to 1.
    pub fn inside(&self, round: &[Spot]) -> f64 {
        let (mut all, mut held) = (0., 0.);
        for (p, q) in self.legs() {
            let long = far(p.at, q.at).max(0.01);
            all += long;
            held += if within([(p.at[0] + q.at[0]) / 2., (p.at[1] + q.at[1]) / 2.], round) { long } else { 0. };
        }
        held / all.max(0.01)
    }
}

/// So many strokes as one thing on a page: one ink object of a file.
#[derive(Clone, PartialEq, Debug)]
pub struct Drawing {
    pub id: Id,
    pub place: Place,
    pub strokes: Vec<Stroke>,
    /// The file's own part, for one that was read: what is written after a change is that with the change in it.
    pub(super) from: Option<Arc<super::inkml::Part>>,
}

impl Drawing {
    pub fn new(place: Place, strokes: Vec<Stroke>) -> Self {
        Drawing { id: 0, place, strokes, from: None }
    }

    /// The box the points of its strokes fill: the size a file says the object has.
    pub fn frame(&self) -> Frame {
        self.strokes.iter().map(Stroke::frame).reduce(Frame::and).unwrap_or_default()
    }

    /// The box its ink fills: the fallback picture's.
    pub fn inked(&self) -> Frame {
        self.strokes.iter().map(Stroke::inked).reduce(Frame::and).unwrap_or_default()
    }

    /// Carried to another place on its page, and made another size, so that its box is this one.
    pub fn fitted(&self, to: Frame) -> Self {
        let was = self.frame();
        Drawing { strokes: self.strokes.iter().map(|s| s.put(|p| onto(p, was, to))).collect(), ..self.clone() }
    }
}

/// A place in one box, at the same place in another. A box of no width is only moved.
pub(super) fn onto(p: Spot, was: Frame, to: Frame) -> Spot {
    let one = |v: f64, a: f64, long: f64, b: f64, now: f64| if long.abs() < 1e-9 { b + (v - a) } else { b + (v - a) / long * now };
    [one(p[0], was.x0, was.wide(), to.x0, to.wide()), one(p[1], was.y0, was.tall(), to.y0, to.tall())]
}

// -- where things are -----------------------------------------------------------------

pub(super) fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far along the way from `a` to `b` a place is nearest, from 0 to 1.
fn nearest(p: Spot, a: Spot, b: Spot) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dy * dy;
    if long < 1e-12 { 0. } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0., 1.) }
}

/// How far a place is from the way between two.
pub(super) fn to_way(p: Spot, a: Spot, b: Spot) -> f64 {
    let t = nearest(p, a, b);
    far(p, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
}

/// Where along the first of two ways the second crosses it.
fn crossing((a, b): (Spot, Spot), (c, d): (Spot, Spot)) -> Option<f64> {
    let (r, s, q) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]], [c[0] - a[0], c[1] - a[1]]);
    let cross = |a: Spot, b: Spot| a[0] * b[1] - a[1] * b[0];
    let by = cross(r, s);
    if by.abs() < 1e-12 {
        return None;
    }
    let (t, u) = (cross(q, s) / by, cross(q, r) / by);
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&u)).then_some(t)
}

/// How near two ways come to each other.
fn apart(one: (Spot, Spot), two: (Spot, Spot)) -> f64 {
    if crossing(one, two).is_some() {
        return 0.;
    }
    to_way(one.0, two.0, two.1).min(to_way(one.1, two.0, two.1)).min(to_way(two.0, one.0, one.1)).min(to_way(two.1, one.0, one.1))
}

/// The part of a leg from 0 to 1 where `over` is below nothing. It falls and then rises, as how far a straight line is from another does.
fn gone(over: impl Fn(f64) -> f64) -> Option<(f64, f64)> {
    let (mut a, mut b) = (0., 1.);
    for _ in 0..40 {
        let (p, q) = (a + (b - a) / 3., b - (b - a) / 3.);
        if over(p) < over(q) { b = q } else { a = p }
    }
    let low = (a + b) / 2.;
    // The ends may be the lowest there is.
    let low = [0., low, 1.].into_iter().min_by(|a, b| over(*a).total_cmp(&over(*b)))?;
    if over(low) > 0. {
        return None;
    }
    let edge = |mut there: f64, mut not: f64| {
        if over(not) <= 0. {
            return not;
        }
        for _ in 0..30 {
            let half = (there + not) / 2.;
            if over(half) <= 0. { there = half } else { not = half }
        }
        there
    };
    Some((edge(low, 0.), edge(low, 1.)))
}

/// Whether a place is inside a closed line.
pub(super) fn within(p: Spot, round: &[Spot]) -> bool {
    let mut inside = false;
    for n in 0..round.len() {
        let (a, b) = (round[n], round[(n + 1) % round.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn line(all: &[Spot]) -> Stroke {
        Stroke::new(Arc::new(Brush::new(Kind::Pen, 0, 0.5, Effect::None)), all.iter().map(|p| Dot::new(*p, 0.5)).collect())
    }

    #[test]
    fn an_eraser_takes_out_what_it_went_over() {
        let s = line(&[[0., 0.], [100., 0.]]);
        assert!(s.rubbed([50., 30.], [50., 20.], 5.).is_none(), "it was not near");
        let left = s.rubbed([50., -20.], [50., 20.], 5.).unwrap();
        assert_eq!(left.len(), 2);
        let (a, b) = (left[0].frame(), left[1].frame());
        assert!(a.x0 == 0. && b.x1 == 100. && a.x1 > 43. && a.x1 < 45. && b.x0 > 55. && b.x0 < 57., "{a:?} {b:?}");
        // Over an end, and over all of it.
        assert_eq!(s.rubbed([0., 0.], [0., 0.], 5.).unwrap().len(), 1);
        assert_eq!(s.rubbed([-5., 0.], [105., 0.], 5.).unwrap().len(), 0);
        assert_eq!(line(&[[3., 3.]]).rubbed([3., 3.], [3., 3.], 1.).unwrap().len(), 0, "a point alone goes whole");
    }

    #[test]
    fn a_piece_is_taken_out_between_what_crosses_it() {
        let s = line(&[[0., 0.], [50., 0.], [100., 0.]]);
        let others = [line(&[[20., -10.], [20., 10.]]), line(&[[70., -10.], [70., 10.]])];
        let left = s.snipped([40., 1.], &others);
        assert_eq!(left.iter().map(|s| (s.frame().x0.round(), s.frame().x1.round())).collect::<Vec<_>>(), [(0., 20.), (70., 100.)]);
        let left = s.snipped([90., 1.], &others);
        assert_eq!(left.iter().map(|s| (s.frame().x0.round(), s.frame().x1.round())).collect::<Vec<_>>(), [(0., 70.)]);
        assert!(s.snipped([40., 0.], &[]).is_empty(), "one that crosses nothing goes whole");
    }

    #[test]
    fn a_lasso_holds_what_is_inside_it() {
        let round = [[-5., -5.], [60., -5.], [60., 5.], [-5., 5.]];
        assert!((line(&[[0., 0.], [100., 0.]]).inside(&round) - 0.6).abs() < 0.5);
        let fine: Vec<Spot> = (0..=100).map(|x| [x as f64, 0.]).collect();
        assert!((line(&fine).inside(&round) - 0.6).abs() < 0.01);
    }

    #[test]
    fn a_drawing_is_fitted_and_one_with_no_height_is_moved() {
        let d = Drawing::new(0, vec![line(&[[10., 10.], [30., 10.]])]);
        let f = d.fitted(Frame::new(0., 50., 40., 50.)).frame();
        assert_eq!(f, Frame::new(0., 50., 40., 50.));
    }

    #[test]
    fn an_effect_is_known_by_its_name_in_a_file() {
        for e in Effect::ALL.into_iter().chain([Effect::None, Effect::Pencil]) {
            assert_eq!(Effect::of(e.token()), Some(e));
        }
        assert_eq!(Effect::of("tinsel"), None);
    }
}
