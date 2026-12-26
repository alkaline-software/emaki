//! InkML as Office writes it and reads it: the part of a file with a drawing's strokes in it.
//!
//! A part that was read is kept as its text, and a change is made in that text: a stroke that was not touched keeps its trace letter for letter, with the channels, times and notes there are of it, and so does everything between the traces that is not understood here. Moved or made larger as a whole nothing in it changes at all, for where it lies and how large it is are said by the object round it.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use super::stroke::{far, onto, Brush, Dot, Drawing, Effect, Frame, Spot, Stroke, CM, NEW};

const NS: &str = "http://www.w3.org/2003/InkML";
/// How many units of a trace Office has in a centimeter.
const UNITS: f64 = 1000.;
/// A pressure of all there is.
const FULL: f64 = 32767.;
/// The longest part read, and the most points of one.
const BYTES: usize = 64 << 20;
const POINTS: usize = 2_000_000;

/// A part of a file as it was read.
#[derive(Debug)]
pub struct Part {
    text: String,
    /// What its elements' names begin with.
    pre: String,
    traces: Vec<Trace>,
    sources: Vec<Channels>,
    brushes: Vec<(String, Arc<Brush>)>,
    /// Where another definition goes, and another trace.
    defs: Option<usize>,
    end: usize,
    /// Where its upper left lay on the page and in the part's own centimeters, and how many points of the page one of those is, each way.
    corner: Spot,
    low: Spot,
    k: Spot,
    frame: Frame,
}

impl PartialEq for Part {
    fn eq(&self, o: &Self) -> bool {
        self.text == o.text
    }
}

#[derive(Debug)]
struct Trace {
    range: Range<usize>,
    source: usize,
    brush: Arc<Brush>,
    /// Its attributes as they stand.
    attrs: Vec<(String, String)>,
    /// What each point has in each channel.
    rows: Vec<Vec<f64>>,
    dots: Arc<Vec<Dot>>,
}

/// A context's channels, in the order a point has them.
#[derive(Debug, Clone, PartialEq)]
struct Channels {
    id: String,
    names: Vec<String>,
    whole: Vec<bool>,
    /// How many units are a centimeter, across and down.
    per_cm: Spot,
    /// The most each can say, where it is said.
    most: Vec<Option<(f64, f64)>>,
}

impl Channels {
    fn plain() -> Self {
        Channels { id: String::new(), names: vec!["X".into(), "Y".into()], whole: vec![false; 2], per_cm: [UNITS; 2], most: vec![None; 2] }
    }

    fn ix(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// Whether it is one Office would write today.
    fn ours(&self, pressed: bool) -> bool {
        let names: &[&str] = if pressed { &["X", "Y", "F"] } else { &["X", "Y"] };
        !self.id.is_empty() && self.names == names && self.per_cm == [UNITS; 2] && self.most[0].is_none_or(|m| m.0 < -1e9)
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// So many centimeters are one of these.
fn in_cm(units: &str) -> Option<f64> {
    Some(match units.trim().trim_start_matches("1/") {
        "cm" => 1.,
        "mm" => 0.1,
        "in" => 2.54,
        "pt" => 2.54 / 72.,
        "pc" => 2.54 / 6.,
        "m" => 100.,
        "himetric" => 0.001,
        _ => return None,
    })
}

fn channels(context: Option<roxmltree::Node<'_, '_>>) -> Channels {
    let Some(context) = context else { return Channels::plain() };
    let of = |name: &'static str| context.descendants().filter(move |n| n.tag_name().name() == name);
    let mut out = Channels { id: context.attribute(("http://www.w3.org/XML/1998/namespace", "id")).unwrap_or_default().to_string(), names: Vec::new(), whole: Vec::new(), per_cm: [UNITS; 2], most: Vec::new() };
    let mut units = [None, None];
    for c in of("channel") {
        let name = c.attribute("name").unwrap_or_default().to_string();
        let limit = |a: &str| c.attribute(a).and_then(number);
        if let Some(k) = ["X", "Y"].iter().position(|n| *n == name) {
            units[k] = c.attribute("units").and_then(in_cm);
        }
        out.names.push(name);
        out.whole.push(c.attribute("type") == Some("integer"));
        out.most.push(limit("max").map(|m| (limit("min").unwrap_or(0.), m)));
    }
    if out.ix("X").is_none() || out.ix("Y").is_none() {
        return Channels { id: out.id, ..Channels::plain() };
    }
    for (k, name) in ["X", "Y"].into_iter().enumerate() {
        let said = of("channelProperty").find(|p| p.attribute("channel") == Some(name) && p.attribute("name") == Some("resolution"));
        let by = said.and_then(|p| Some(p.attribute("value").and_then(number)? / in_cm(p.attribute("units").unwrap_or("1/cm")).or(units[k])?));
        out.per_cm[k] = by.filter(|v| *v > 1e-6).unwrap_or(UNITS);
    }
    out
}

fn brush(node: roxmltree::Node<'_, '_>) -> Brush {
    let mut b = Brush::default();
    let (mut wide, mut tall) = (None, None);
    for p in node.children().filter(|n| n.tag_name().name() == "brushProperty") {
        let (name, value, units) = (p.attribute("name").unwrap_or_default(), p.attribute("value").unwrap_or_default(), p.attribute("units"));
        let on = matches!(value, "1" | "true" | "True");
        let long = || number(value).filter(|v| *v >= 0.).map(|v| v * in_cm(units.unwrap_or("himetric")).unwrap_or(0.001) * CM);
        let known = match name {
            "width" => long().map(|v| wide = Some(v)).is_some(),
            "height" => long().map(|v| tall = Some(v)).is_some(),
            "color" => value.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).map(|c| b.color = c & 0xFFFFFF).is_some(),
            "tip" if value == "rectangle" => {
                b.flat = true;
                true
            }
            "rasterOp" if value == "maskPen" => {
                b.masks = true;
                true
            }
            // How much is let through, of 255. A part from elsewhere may say it of 1.
            "transparency" => number(value).map(|v| b.there = 1. - (if v > 1. { v / 255. } else { v }).clamp(0., 1.) as f32).is_some(),
            "ignorePressure" => {
                b.steady = on;
                true
            }
            "fitToCurve" => {
                b.curved = on;
                true
            }
            "inkEffects" => Effect::of(value).map(|e| b.effect = e).is_some(),
            _ => false,
        };
        if !known {
            b.more.push((name.to_string(), value.to_string(), units.map(str::to_string)));
        }
    }
    let (w, h) = (wide.or(tall).unwrap_or(b.wide), tall.or(wide).unwrap_or(b.tall));
    // Where a marker is seen through by its own word, half of it is not taken off again.
    if b.masks && b.there < 1. {
        b.there = b.there.max(0.5);
    }
    Brush { wide: w, tall: h, ..b }
}

/// The points of a trace, each with what it has in every channel.
fn rows(text: &str, count: usize) -> Vec<Vec<f64>> {
    let b = text.as_bytes();
    let mut out: Vec<Vec<f64>> = Vec::new();
    let (mut how, mut pace) = (vec![b'!'; count], vec![0f64; count]);
    for point in b.split(|c| *c == b',') {
        let (mut n, mut row) = (0, Vec::with_capacity(count));
        while row.len() < count {
            while point.get(n).is_some_and(u8::is_ascii_whitespace) {
                n += 1;
            }
            let k = row.len();
            if let Some(c @ (b'\'' | b'"' | b'!')) = point.get(n) {
                how[k] = *c;
                n += 1;
                while point.get(n).is_some_and(u8::is_ascii_whitespace) {
                    n += 1;
                }
            }
            let was = out.last().map(|r| r[k]);
            let Some(first) = point.get(n) else { break };
            let (read, same) = match first {
                b'T' | b'F' => {
                    n += 1;
                    (if *first == b'T' { 1. } else { 0. }, true)
                }
                b'*' | b'?' => {
                    n += 1;
                    (was.unwrap_or(0.), true)
                }
                _ => {
                    let from = n;
                    n += 1;
                    while let Some(c) = point.get(n) {
                        let more = c.is_ascii_digit() || *c == b'.' || matches!(c, b'e' | b'E') || (matches!(c, b'-' | b'+') && matches!(point[n - 1], b'e' | b'E'));
                        if !more {
                            break;
                        }
                        n += 1;
                    }
                    let Some(v) = std::str::from_utf8(&point[from..n]).ok().and_then(number) else { break };
                    (v, false)
                }
            };
            let v = match how[k] {
                _ if same => read,
                b'\'' => was.unwrap_or(0.) + read,
                b'"' => was.unwrap_or(0.) + pace[k] + read,
                _ => read,
            };
            pace[k] = was.map_or(0., |w| v - w);
            row.push(v);
        }
        // A channel left off at a point's end is as it was; one that cannot be read at all ends the trace.
        if row.len() < 2 {
            if row.is_empty() && point.iter().all(u8::is_ascii_whitespace) { continue } else { break }
        }
        while row.len() < count {
            row.push(out.last().map_or(0., |r| r[row.len()]));
        }
        out.push(row);
        if out.len() > POINTS {
            break;
        }
    }
    out
}

/// Numbers as Word writes them: the first point whole, the next by how far it is from that, and the rest by how much farther they went than the one before.
fn traced(rows: &[Vec<f64>], whole: &[bool]) -> String {
    let mut out = String::new();
    let says = |out: &mut String, k: usize, v: f64| {
        if whole.get(k).copied().unwrap_or(true) {
            let _ = write!(out, "{}", v.round() as i64);
        } else {
            let v = (v * 100.).round() / 100.;
            let _ = write!(out, "{}", if v == 0. { 0. } else { v });
        }
    };
    let snap = |row: &Vec<f64>| -> Vec<f64> { row.iter().enumerate().map(|(k, v)| if whole.get(k).copied().unwrap_or(true) { v.round() } else { (v * 100.).round() / 100. }).collect() };
    let rows: Vec<Vec<f64>> = rows.iter().map(snap).collect();
    for (n, row) in rows.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        for k in 0..row.len() {
            let v = match n {
                0 => row[k],
                1 => row[k] - rows[0][k],
                _ => row[k] - 2. * rows[n - 1][k] + rows[n - 2][k],
            };
            match n {
                1 => out.push('\''),
                2 => out.push('"'),
                _ if k > 0 => out.push(' '),
                _ => {}
            }
            says(&mut out, k, v);
        }
    }
    out
}

/// A part read: its strokes where they lie on the page. `frame` is the box its object has there, by which it is as large as it is; none, and it is as large as it says it was drawn, from the page's corner.
pub fn read(text: &str, frame: Option<Frame>) -> Option<(Vec<Stroke>, Part)> {
    if text.len() > BYTES {
        return None;
    }
    let text = text.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "ink" {
        return None;
    }
    let pre = text.get(root.range().start + 1..)?.split([' ', '>', '/', '\t', '\n', '\r']).next()?.strip_suffix("ink")?.to_string();
    let named = |tag: &'static str| root.descendants().filter(move |n| n.is_element() && n.tag_name().name() == tag);
    let id = |n: &roxmltree::Node<'_, '_>| n.attribute(("http://www.w3.org/XML/1998/namespace", "id")).unwrap_or_default().to_string();
    let mut sources: Vec<Channels> = named("context").map(|c| channels(Some(c))).collect();
    let bare = sources.len();
    sources.push(Channels::plain());
    let brushes: Vec<(String, Arc<Brush>)> = named("brush").map(|b| (id(&b), Arc::new(brush(b)))).collect();
    let none = Arc::new(Brush::default());
    // What a trace or a group round it goes by.
    let goes_by = |n: roxmltree::Node<'_, '_>, what: &str| n.ancestors().find_map(|a| a.attribute(what)).map(|r| r.trim().trim_start_matches('#').to_string());
    let mut traces = Vec::new();
    for n in named("trace").filter(|n| n.attribute("type") != Some("penUp")) {
        let said = goes_by(n, "contextRef");
        let source = said.and_then(|r| sources.iter().position(|s| s.id == r)).unwrap_or(if bare > 0 { 0 } else { bare });
        let with = goes_by(n, "brushRef").and_then(|r| brushes.iter().find(|b| b.0 == r)).map_or_else(|| none.clone(), |b| b.1.clone());
        let rows = rows(n.text().unwrap_or_default(), sources[source].names.len());
        if rows.is_empty() {
            continue;
        }
        let attrs = n.attributes().map(|a| (text[a.range()].split('=').next().unwrap_or_default().trim().to_string(), a.value().to_string())).collect();
        traces.push(Trace { range: n.range(), source, brush: with, attrs, rows, dots: Default::default() });
    }
    // Where each point is in centimeters of the part's own.
    let cm = |t: &Trace, row: &Vec<f64>| {
        let s = &sources[t.source];
        [row[s.ix("X").unwrap_or(0)] / s.per_cm[0], row[s.ix("Y").unwrap_or(1)] / s.per_cm[1]]
    };
    let all = Frame::round(traces.iter().flat_map(|t| t.rows.iter().map(|r| cm(t, r))))?;
    // An object is as large as its strokes and one unit more. One of any other size was made that size by hand.
    let (low, unit) = ([all.x0, all.y0], 1. / UNITS);
    let mut k = [CM; 2];
    if let Some(f) = frame {
        for (n, (has, is)) in [(f.wide(), all.wide()), (f.tall(), all.tall())].into_iter().enumerate() {
            if is > unit && (has - (is + unit) * CM).abs() > (2. / sources.iter().map(|s| s.per_cm[n]).fold(UNITS, f64::min)) * CM && has > 0. {
                k[n] = has / is;
            }
        }
    }
    let corner = frame.map_or([low[0] * CM, low[1] * CM], |f| [f.x0, f.y0]);
    for t in &mut traces {
        let f = sources[t.source].ix("F");
        let full = f.and_then(|f| sources[t.source].most[f]).map_or(FULL, |m| m.1.max(1.));
        let dots = t.rows.iter().enumerate().map(|(of, row)| {
            let p = cm(t, row);
            let press = f.map_or(0.5, |f| (row[f] / full).clamp(0., 1.) as f32);
            Dot { at: [corner[0] + (p[0] - low[0]) * k[0], corner[1] + (p[1] - low[1]) * k[1]], press, of: of as u32 }
        });
        t.dots = Arc::new(dots.collect());
    }
    // A pen with no pressure in its trace draws as wide as it says.
    let strokes: Vec<Stroke> = traces
        .iter()
        .enumerate()
        .map(|(n, t)| Stroke { brush: t.brush.clone(), dots: t.dots.clone(), of: Some(n as u32) })
        .collect();
    let defs = named("definitions").next().and_then(|d| text[d.range()].rfind("</").map(|at| d.range().start + at));
    let end = text[root.range()].rfind("</").map(|at| root.range().start + at)?;
    let frame = strokes.iter().map(Stroke::frame).reduce(Frame::and)?;
    let part = Part { text: text.to_string(), pre, traces, sources, brushes, defs, end, corner, low, k, frame };
    Some((strokes, part))
}

/// A drawing of a file: its part, and the box its object has on the page.
pub fn open(text: &str, frame: Option<Frame>, id: super::Id, place: super::Place) -> Option<Drawing> {
    let (strokes, part) = read(text, frame)?;
    Some(Drawing { id, place, strokes, from: Some(Arc::new(part)) })
}

/// How large its object is in EMU: its strokes from the first to the last and one unit more, as Office has it, so a point alone is not of no size.
pub fn extent(f: &Frame) -> (i64, i64) {
    let one = |v: f64| ((v / CM * UNITS).round() as i64 + 1) * 360;
    (one(f.wide()), one(f.tall()))
}

/// Whether a stroke is a trace of its part, all of it carried `by` so far.
fn carried(s: &Stroke, t: &Trace, by: Spot) -> bool {
    s.brush == t.brush && s.dots.len() == t.dots.len() && s.dots.iter().zip(t.dots.iter()).all(|(a, b)| a.of == b.of && far(a.at, [b.at[0] + by[0], b.at[1] + by[1]]) < 0.004)
}

/// The part of a drawing, to be written to a file.
pub fn write(d: &Drawing) -> String {
    match &d.from {
        Some(part) => part.with(&d.strokes),
        None => fresh(&d.strokes),
    }
}

/// A part with nothing in it but what is written into it.
fn fresh(strokes: &[Stroke]) -> String {
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<inkml:ink xmlns:inkml=\"{NS}\"><inkml:definitions></inkml:definitions></inkml:ink>");
    let low = strokes.iter().map(Stroke::frame).reduce(Frame::and).unwrap_or_default();
    let (defs, end) = (text.find("</inkml:definitions>"), text.rfind("</").unwrap_or(text.len()));
    let part = Part { pre: "inkml:".into(), traces: Vec::new(), sources: Vec::new(), brushes: Vec::new(), defs, end, corner: [low.x0, low.y0], low: [0.; 2], k: [CM; 2], frame: low, text };
    part.with(strokes)
}

impl Part {
    /// Its text with these strokes in it.
    fn with(&self, strokes: &[Stroke]) -> String {
        let mine = |n: usize| strokes.iter().filter(move |s| s.of == Some(n as u32));
        // As it was, or carried or made larger as a whole: nothing of it is another.
        let now = strokes.iter().map(Stroke::frame).reduce(Frame::and).unwrap_or_default();
        let whole = |(s, t): (&Stroke, &Trace)| s.brush == t.brush && s.dots.len() == t.dots.len() && s.dots.iter().zip(t.dots.iter()).all(|(a, b)| a.of == b.of && far(a.at, onto(b.at, self.frame, now)) < 0.02);
        if !self.traces.is_empty() && strokes.len() == self.traces.len() && strokes.iter().enumerate().all(|(n, s)| s.of == Some(n as u32)) && strokes.iter().zip(&self.traces).all(whole) {
            return self.text.clone();
        }
        // Carried as a whole and changed after, most of the strokes say how far it went. Of two answers as good the shorter one is taken.
        let went = strokes.iter().filter_map(|s| {
            let t = self.traces.get(s.of? as usize)?;
            let by = [s.dots.first()?.at[0] - t.dots.first()?.at[0], s.dots[0].at[1] - t.dots[0].at[1]];
            carried(s, t, by).then_some(by)
        });
        let went: Vec<Spot> = went.take(400).collect();
        let by = went.iter().map(|by| (went.iter().filter(|o| far(**o, *by) < 0.004).count(), by)).max_by(|(n, a), (m, b)| n.cmp(m).then(b[0].hypot(b[1]).total_cmp(&a[0].hypot(a[1])))).map_or([0.; 2], |b| *b.1);
        let corner = [self.corner[0] + by[0], self.corner[1] + by[1]];
        let cm = |p: Spot| [self.low[0] + (p[0] - corner[0]) / self.k[0], self.low[1] + (p[1] - corner[1]) / self.k[1]];

        let mut new = New { part: self, contexts: String::new(), defs: String::new(), sources: Vec::new(), brushes: Vec::new() };
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (n, t) in self.traces.iter().enumerate() {
            let left: Vec<&Stroke> = mine(n).collect();
            if left.len() == 1 && carried(left[0], t, by) {
                continue;
            }
            edits.push((t.range.clone(), left.into_iter().map(|s| new.trace(s, Some(t), &cm)).collect()));
        }
        let more: String = strokes.iter().filter(|s| s.of.is_none_or(|n| n as usize >= self.traces.len())).map(|s| new.trace(s, None, &cm)).collect();
        edits.push((self.end..self.end, more));
        // The contexts before the brushes, as in Office's own.
        let defs = [new.contexts, new.defs].concat();
        if !defs.is_empty() {
            let (at, words) = match self.defs {
                Some(at) => (at, defs),
                None => {
                    let at = self.text[..self.end].find(&format!("<{}ink", self.pre)).and_then(|a| self.text[a..].find('>').map(|b| a + b + 1)).unwrap_or(self.end);
                    (at, format!("<{0}definitions>{1}</{0}definitions>", self.pre, defs))
                }
            };
            edits.push((at..at, words));
        }
        // From the last to the first, so that none moves another.
        edits.sort_by_key(|e| std::cmp::Reverse((e.0.start, e.0.end)));
        let mut text = self.text.clone();
        for (range, words) in edits {
            text.replace_range(range, &words);
        }
        text
    }
}

/// What is defined anew for the strokes written.
struct New<'a> {
    part: &'a Part,
    contexts: String,
    defs: String,
    sources: Vec<Channels>,
    brushes: Vec<(String, Arc<Brush>)>,
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl New<'_> {
    /// A name with this beginning that nothing in the part has.
    fn name(&self, of: &str) -> String {
        (0..).map(|n| format!("{of}{n}")).find(|n| [&self.part.text, &self.contexts, &self.defs].iter().all(|t| !t.contains(&format!("\"{n}\"")))).unwrap_or_default()
    }

    /// A context of Office's kind, with the pressure or without.
    fn source(&mut self, pressed: bool) -> Channels {
        if let Some(s) = self.part.sources.iter().chain(&self.sources).find(|s| s.ours(pressed)) {
            return s.clone();
        }
        let p = &self.part.pre;
        let (ctx, src, ts) = (self.name("ctx"), self.name("inkSrc"), self.name("ts"));
        let wide = "min=\"-2.14748E9\" max=\"2.14748E9\"";
        let mut s = format!("<{p}context xml:id=\"{ctx}\"><{p}inkSource xml:id=\"{src}\"><{p}traceFormat>");
        for c in ["X", "Y"] {
            let _ = write!(s, "<{p}channel name=\"{c}\" type=\"integer\" {wide} units=\"cm\"/>");
        }
        if pressed {
            let _ = write!(s, "<{p}channel name=\"F\" type=\"integer\" max=\"32767\" units=\"dev\"/>");
        }
        let _ = write!(s, "</{p}traceFormat><{p}channelProperties>");
        for (c, v, u) in [("X", 1000, "1/cm"), ("Y", 1000, "1/cm"), ("F", 0, "1/dev")].into_iter().take(if pressed { 3 } else { 2 }) {
            let _ = write!(s, "<{p}channelProperty channel=\"{c}\" name=\"resolution\" value=\"{v}\" units=\"{u}\"/>");
        }
        let when = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3f");
        let _ = write!(s, "</{p}channelProperties></{p}inkSource><{p}timestamp xml:id=\"{ts}\" timeString=\"{when}\"/></{p}context>");
        self.contexts.push_str(&s);
        let names = ["X", "Y", "F"].into_iter().take(if pressed { 3 } else { 2 }).map(String::from).collect::<Vec<_>>();
        let count = names.len();
        let made = Channels { id: ctx, names, whole: vec![true; count], per_cm: [UNITS; 2], most: [Some((-2.14748e9, 2.14748e9)), Some((-2.14748e9, 2.14748e9)), Some((0., FULL))].into_iter().take(count).collect() };
        self.sources.push(made.clone());
        made
    }

    fn brush(&mut self, b: &Arc<Brush>) -> String {
        if let Some((id, _)) = self.part.brushes.iter().chain(&self.brushes).find(|(id, o)| o == b && !id.is_empty()) {
            return id.clone();
        }
        let id = self.name("br");
        let words = brush_words(b, &self.part.pre, &id);
        self.defs.push_str(&words);
        self.brushes.push((id.clone(), b.clone()));
        id
    }

    /// A stroke as a trace: with the attributes and the channels of the one it was, or new.
    fn trace(&mut self, s: &Stroke, was: Option<&Trace>, cm: &impl Fn(Spot) -> Spot) -> String {
        let p = self.part.pre.clone();
        let brush = was.filter(|t| t.brush == s.brush).and_then(|t| t.attrs.iter().find(|a| a.0 == "brushRef")).map(|a| a.1.clone()).unwrap_or_else(|| format!("#{}", self.brush(&s.brush)));
        let put = |of: &Channels, was: Option<&Trace>| -> Vec<Vec<f64>> {
            let (x, y, f) = (of.ix("X"), of.ix("Y"), of.ix("F"));
            let full = f.and_then(|f| of.most[f]).map_or(FULL, |m| m.1);
            s.dots
                .iter()
                .map(|d| {
                    let at = cm(d.at);
                    let own = was.and_then(|t| t.rows.get(d.of as usize).or(t.rows.last()));
                    (0..of.names.len()).map(|k| if Some(k) == x { at[0] * of.per_cm[0] } else if Some(k) == y { at[1] * of.per_cm[1] } else if Some(k) == f && (own.is_none() || d.of == NEW) { d.press as f64 * full } else { own.map_or(0., |r| r[k]) }).collect()
                })
                .collect()
        };
        // In its own context, where what it says now can be said there.
        if let Some(t) = was {
            let of = &self.part.sources[t.source];
            let rows = put(of, was);
            let fits = rows.iter().all(|r| r.iter().zip(&of.most).all(|(v, m)| m.is_none_or(|(a, b)| (a - 0.5..=b + 0.5).contains(v))));
            if fits {
                let mut out = format!("<{p}trace");
                let named = t.attrs.iter().any(|a| a.0 == "brushRef");
                for (name, value) in &t.attrs {
                    // A piece of one is not the trace another is told by.
                    if name != "xml:id" {
                        let _ = write!(out, " {name}=\"{}\"", escaped(if name == "brushRef" { &brush } else { value }));
                    }
                }
                if !named {
                    let _ = write!(out, " brushRef=\"{brush}\"");
                }
                let _ = write!(out, ">{}</{p}trace>", traced(&rows, &of.whole));
                return out;
            }
        }
        let of = self.source(!s.brush.steady);
        format!("<{p}trace contextRef=\"#{}\" brushRef=\"{brush}\">{}</{p}trace>", of.id, traced(&put(&of, None), &of.whole))
    }
}

/// A brush as Office writes one: what is as it always is goes unsaid.
fn brush_words(b: &Brush, p: &str, id: &str) -> String {
    let mut out = format!("<{p}brush xml:id=\"{id}\">");
    let mut say = |name: &str, value: &str, units: Option<&str>| {
        let units = units.map(|u| format!(" units=\"{}\"", escaped(u))).unwrap_or_default();
        let _ = write!(out, "<{p}brushProperty name=\"{}\" value=\"{}\"{units}/>", escaped(name), escaped(value));
    };
    let cm = |v: f64| format!("{}", (v / CM * 1e5).round() / 1e5);
    say("width", &cm(b.wide), Some("cm"));
    say("height", &cm(b.tall), Some("cm"));
    if b.color != 0 {
        say("color", &format!("#{:06X}", b.color), None);
    }
    if b.there < 1. {
        say("transparency", &format!("{}", ((1. - b.there) * 255.).round()), None);
    }
    if b.flat {
        say("tip", "rectangle", None);
    }
    if b.masks {
        say("rasterOp", "maskPen", None);
    }
    if b.steady {
        say("ignorePressure", "1", None);
    }
    if b.curved {
        say("fitToCurve", "1", None);
    }
    if b.effect != Effect::None {
        say("inkEffects", b.effect.token(), None);
        // Where its picture begins and how large it is, by what the format has for both where nothing is said.
        for (name, value) in [("anchorX", "0"), ("anchorY", "0"), ("scaleFactor", "0.5")] {
            if !b.more.iter().any(|m| m.0 == name) {
                say(name, value, None);
            }
        }
    }
    for (name, value, units) in &b.more {
        say(name, value, units.as_deref());
    }
    let _ = write!(out, "</{p}brush>");
    out
}

#[cfg(test)]
mod tests {
    use super::super::stroke::{Kind, MM};
    use super::*;

    const HEAD: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<inkml:ink xmlns:inkml="http://www.w3.org/2003/InkML"><inkml:definitions><inkml:context xml:id="ctx0"><inkml:inkSource xml:id="inkSrc0"><inkml:traceFormat><inkml:channel name="X" type="integer" min="-2.14748E9" max="2.14748E9" units="cm"/><inkml:channel name="Y" type="integer" min="-2.14748E9" max="2.14748E9" units="cm"/><inkml:channel name="F" type="integer" max="32767" units="dev"/><inkml:channel name="OA" type="integer" max="360" units="deg"/></inkml:traceFormat><inkml:channelProperties><inkml:channelProperty channel="X" name="resolution" value="1000" units="1/cm"/><inkml:channelProperty channel="Y" name="resolution" value="1000" units="1/cm"/></inkml:channelProperties></inkml:inkSource><inkml:timestamp xml:id="ts0" timeString="2026-01-14T02:25:36.251"/></inkml:context><inkml:brush xml:id="br0"><inkml:brushProperty name="width" value="0.35" units="cm"/><inkml:brushProperty name="height" value="0.35" units="cm"/><inkml:brushProperty name="color" value="#AE198D"/><inkml:brushProperty name="inkEffects" value="galaxy"/><inkml:brushProperty name="anchorX" value="-7615.03906"/><inkml:brushProperty name="anchorY" value="-10833.03418"/><inkml:brushProperty name="scaleFactor" value="0.5"/><inkml:brushProperty name="sparkle" value="much"/></inkml:brush></inkml:definitions>"##;

    fn two() -> String {
        format!(r##"{HEAD}<inkml:traceGroup><inkml:annotationXML><what is="this"/></inkml:annotationXML><inkml:trace contextRef="#ctx0" brushRef="#br0">100 200 24575 10,'10'0'0'5,"0"5"0"-1,-3-4 0 0</inkml:trace><inkml:trace contextRef="#ctx0" brushRef="#br0" timeOffset="484.13">400 220 16384 20,'0'50'0'0</inkml:trace></inkml:traceGroup></inkml:ink>"##)
    }

    #[test]
    fn a_trace_is_read_by_its_differences() {
        let all = rows("217 0 32,'-1'10'34,\"-12\"-1\"2,-1 7-2,!5!6!7,T F *", 3);
        assert_eq!(all[..5], [vec![217., 0., 32.], vec![216., 10., 66.], vec![203., 19., 102.], vec![189., 35., 136.], vec![5., 6., 7.]]);
        assert_eq!(rows("0 0,'2383'0,\"787\"0", 2), [vec![0., 0.], vec![2383., 0.], vec![5553., 0.]]);
        assert_eq!(rows("1.5 2.5e1, 2 -3", 2), [vec![1.5, 25.], vec![2., -3.]]);
        assert!(rows("", 2).is_empty() && rows("x", 2).is_empty());
    }

    #[test]
    fn what_is_written_is_read_the_same() {
        let all = vec![vec![3., -4.], vec![10., 5.], vec![9., 5.], vec![-30., 5.], vec![-30., 6.]];
        let text = traced(&all, &[true, true]);
        assert_eq!(text, "3 -4,'7'9,\"-8\"-9,-38 0,39 1");
        assert_eq!(rows(&text, 2), all);
    }

    #[test]
    fn an_object_nobody_touched_is_written_letter_for_letter() {
        let text = two();
        let d = open(&text, Some(Frame::new(50., 60., 50. + 301. * 0.0283465, 60. + 71. * 0.0283465)), 1, 0).unwrap();
        assert_eq!(write(&d), text);
        // Nor carried, nor made larger.
        assert_eq!(write(&d.fitted(d.frame().moved([30., 9.]))), text);
        let f = d.frame();
        assert_eq!(write(&d.fitted(Frame::new(0., 0., f.wide() * 2., f.tall() * 3.))), text);
    }

    #[test]
    fn a_change_leaves_the_rest_as_it_was() {
        let text = two();
        let mut d = open(&text, None, 1, 0).unwrap();
        let brush = Arc::new(Brush::new(Kind::Highlighter, 0xFFFC00, 6., Effect::None));
        let f = d.frame();
        d.strokes.push(Stroke::new(brush, vec![Dot::new([f.x0, f.y0], 0.5), Dot::new([f.x0 + 10. * MM, f.y0], 0.5)]));
        let out = write(&d);
        // All that was there still is, the note that means nothing here among it.
        for line in [r#"<what is="this"/>"#, r#"name="sparkle" value="much""#, r##"timeOffset="484.13">400 220 16384 20,'0'50'0'0</inkml:trace>"##, "100 200 24575 10,'10'0'0'5,\"0\"5\"0\"-1,-3-4 0 0"] {
            assert!(out.contains(line), "{line} is gone from {out}");
        }
        assert!(out.contains(r##"<inkml:brush xml:id="br1"><inkml:brushProperty name="width" value="0.3" units="cm"/><inkml:brushProperty name="height" value="0.6" units="cm"/><inkml:brushProperty name="color" value="#FFFC00"/><inkml:brushProperty name="tip" value="rectangle"/><inkml:brushProperty name="rasterOp" value="maskPen"/><inkml:brushProperty name="ignorePressure" value="1"/></inkml:brush>"##), "{out}");
        assert!(out.contains(r##"<inkml:trace contextRef="#ctx1" brushRef="#br1">100 200,'1000'0</inkml:trace></inkml:ink>"##), "{out}");
        let back = open(&out, None, 1, 0).unwrap();
        assert_eq!(back.strokes.len(), 3);
        for (a, b) in d.strokes.iter().zip(&back.strokes) {
            assert_eq!(a.brush, b.brush);
            assert!(a.dots.iter().zip(b.dots.iter()).all(|(a, b)| far(a.at, b.at) < 0.03));
        }
    }

    #[test]
    fn a_stroke_moved_or_cut_keeps_its_other_channels() {
        let mut d = open(&two(), None, 1, 0).unwrap();
        d.strokes[0] = d.strokes[0].moved([10. * MM, 0.]);
        let out = write(&d);
        assert!(out.contains("1100 200 24575 10,'10'0'0'5,\"0\"5\"0\"-1,-3 -4 0 0"), "{out}");
        assert!(out.contains("400 220 16384 20,'0'50'0'0"), "the other one is as it was: {out}");
        let mut d = open(&two(), None, 1, 0).unwrap();
        d.strokes.remove(0);
        let out = write(&d);
        assert_eq!(out.matches("<inkml:trace ").count(), 1);
        assert!(out.contains(r#"<what is="this"/>"#));
    }

    #[test]
    fn an_object_of_another_size_is_read_at_that_size() {
        let d = open(&two(), Some(Frame::new(10., 20., 110., 220.)), 1, 0).unwrap();
        let f = d.frame();
        assert!((f.x0 - 10.).abs() < 1e-9 && (f.x1 - 110.).abs() < 1e-6 && (f.y1 - 220.).abs() < 1e-6, "{f:?}");
    }

    #[test]
    fn what_is_made_here_is_as_word_writes_it() {
        let pen = Arc::new(Brush { steady: true, ..Brush::new(Kind::Pen, 0, 0.5, Effect::None) });
        let at = |x: f64, y: f64| Dot::new([100. + x / UNITS * CM, 50. + y / UNITS * CM], 0.5);
        let d = Drawing::new(0, vec![Stroke::new(pen, vec![at(0., 0.), at(208., 143.), at(484., 333.)])]);
        let out = write(&d);
        assert!(out.contains("<inkml:brush xml:id=\"br0\"><inkml:brushProperty name=\"width\" value=\"0.05\" units=\"cm\"/><inkml:brushProperty name=\"height\" value=\"0.05\" units=\"cm\"/><inkml:brushProperty name=\"ignorePressure\" value=\"1\"/></inkml:brush></inkml:definitions><inkml:trace contextRef=\"#ctx0\" brushRef=\"#br0\">0 0,'208'143,\"68\"47</inkml:trace></inkml:ink>"), "{out}");
        // Word's own file of these strokes says its object is this large.
        assert_eq!(extent(&d.frame()).0, 174600);
        let roxml = roxmltree::Document::parse(&out).unwrap();
        assert_eq!(roxml.root_element().tag_name().namespace(), Some(NS));
    }

    #[test]
    fn pressure_goes_with_a_pen_that_has_it() {
        let d = Drawing::new(0, vec![Stroke::new(Arc::new(Brush::default()), vec![Dot::new([0., 0.], 0.25), Dot::new([9., 0.], 1.)])]);
        let out = write(&d);
        assert!(out.contains("name=\"F\"") && !out.contains("ignorePressure"));
        let back = open(&out, None, 1, 0).unwrap();
        assert!((back.strokes[0].dots[0].press - 0.25).abs() < 1e-3 && back.strokes[0].dots[1].press == 1.);
    }
}
