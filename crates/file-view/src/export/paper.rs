//! Pages written as a PDF by hand, for what no engine sets on paper: a
//! workbook's cells and a file of code. Points, from a page's top left. Words
//! are real text, each letter in a face that has it, with only the letters
//! used put in the file.

use std::collections::HashMap;
use std::ops::Range;

use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use wordcraft_fonts::{FaceRef, FontDb};

pub(crate) type Ink = [u8; 3];
/// Left, top, wide and tall.
pub(crate) type Place = [f32; 4];

/// How a run of words is set.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Letters {
    pub family: String,
    /// In hundredths of a point.
    size: u32,
    pub bold: bool,
    pub italic: bool,
}

impl Letters {
    pub fn new(family: &str, size: f32, bold: bool, italic: bool) -> Self {
        Letters { family: family.into(), size: (size.clamp(0.1, 2000.) * 100.).round() as u32, bold, italic }
    }

    pub fn size(&self) -> f32 {
        self.size as f32 / 100.
    }

    pub fn sized(&self, size: f32) -> Self {
        Letters::new(&self.family, size, self.bold, self.italic)
    }
}

/// A face, and what of the style it is asked for it has not.
#[derive(Clone, Copy)]
struct Faced {
    face: FaceRef,
    bolder: bool,
    slanted: bool,
}

/// A part of a line in one face.
struct Part {
    faced: Faced,
    text: String,
    /// Each letter: which, how far on it goes, how far aside and up it is
    /// moved, and what of the text it says.
    glyphs: Vec<(u32, f32, f32, f32, Range<usize>)>,
    at: f32,
}

/// Words set on one line.
pub(crate) struct Line {
    parts: Vec<Part>,
    size: f32,
    pub wide: f32,
}

/// The faces the product carries, in a list of their own: in the engines' one
/// they would stand among those a document may be set in, and before the ones
/// its Chinese falls back on.
fn carried() -> &'static FontDb {
    static KEPT: std::sync::Mutex<Option<(usize, &'static FontDb)>> = std::sync::Mutex::new(None);
    let faces = file_core::export::set::faces();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    match *kept {
        Some((n, db)) if n == faces.len() => db,
        _ => {
            let db: &'static FontDb = Box::leak(Box::new(FontDb::with_font_dirs(Vec::new())));
            db.add_shared(faces.iter().map(|f| std::sync::Arc::new(*f) as wordcraft_fonts::FontData).collect());
            *kept = Some((faces.len(), db));
            db
        }
    }
}

/// The faces words are set in, remembered for one file.
#[derive(Default)]
pub(crate) struct Faces {
    known: HashMap<(String, bool, bool), Faced>,
    lent: HashMap<(char, u32, bool, bool), Option<FaceRef>>,
}

impl Faces {
    fn faced(&mut self, style: &Letters) -> Faced {
        *self.known.entry((style.family.clone(), style.bold, style.italic)).or_insert_with(|| match crate::office_faces::face(&style.family, style.bold, style.italic).or_else(|| {
            let named = ["Regular", "Italic", "Bold", "Bold Italic"][usize::from(style.bold) * 2 + usize::from(style.italic)];
            carried().has_family(&style.family).then(|| carried().face(&style.family, named))
        }) {
            Some(face) => Faced { face: FaceRef::of(&face), bolder: style.bold && face.weight < 600., slanted: style.italic && !face.italic },
            None => {
                let found = wordcraft_fonts::word::resolve(&style.family, style.bold, style.italic);
                Faced { face: found.face, bolder: found.synth_bold, slanted: found.synth_italic }
            }
        })
    }

    /// Words on one line, each letter in the style's face or, where that
    /// lacks it, in the first that has it.
    pub fn line(&mut self, text: &str, style: &Letters) -> Line {
        let own = self.faced(style);
        let size = style.size();
        let mut parts: Vec<Part> = Vec::new();
        let mut at = 0.;
        for (range, rtl) in directions(text) {
            let mut runs: Vec<(Range<usize>, Faced)> = Vec::new();
            for (i, c) in text[range.clone()].char_indices() {
                let i = i + range.start;
                // What joins two letters, and a space, stands with the one before.
                let joins = c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{0300}'..='\u{036f}');
                let faced = match runs.last() {
                    Some((_, last)) if joins => *last,
                    _ if own.face.covers(c) || c.is_control() || joins => own,
                    _ => {
                        let key = (c, own.face.id(), style.bold, style.italic);
                        let lent = self.lent.entry(key).or_insert_with(|| {
                            // Excel's for a letter of East Asia, else the first that has it.
                            let theirs = crate::office_faces::east(c).then(|| wordcraft_fonts::word::lent(matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7a3}'), style.bold, style.italic)).flatten();
                            theirs.map(|r| r.face).filter(|f| f.covers(c)).or_else(|| FontDb::global().fallback_styled(c, own.face.id(), style.bold, style.italic).map(|f| FaceRef::of(&f)))
                        });
                        lent.map_or(own, |face| Faced { face, bolder: style.bold && face.weight < 600., slanted: style.italic && !face.italic })
                    }
                };
                match runs.last_mut() {
                    Some((r, last)) if last.face == faced.face => r.end = i + c.len_utf8(),
                    _ => runs.push((i..i + c.len_utf8(), faced)),
                }
            }
            if rtl {
                runs.reverse();
            }
            for (range, faced) in runs {
                let words = &text[range];
                let k = size / faced.face.upem.max(1.) as f32;
                let mut shaped = wordcraft_fonts::shape_run(&faced.face, words, &[], |c| if c == '\t' { ' ' } else { c }, rtl);
                let mut starts: Vec<usize> = shaped.iter().map(|g| g.cluster).chain([words.len()]).collect();
                starts.sort_unstable();
                starts.dedup();
                if rtl {
                    // From the text's order to the page's.
                    shaped.reverse();
                }
                let glyphs: Vec<_> = shaped
                    .iter()
                    .map(|g| {
                        let end = starts.iter().find(|s| **s > g.cluster).copied().unwrap_or(words.len());
                        (g.gid, g.x_advance as f32 * k, g.x_offset as f32 * k, g.y_offset as f32 * k, g.cluster..end)
                    })
                    .collect();
                let wide: f32 = glyphs.iter().map(|g| g.1).sum();
                parts.push(Part { faced, text: words.into(), glyphs, at });
                at += wide;
            }
        }
        Line { parts, size, wide: at }
    }

    /// From a line's top to the foot of its letters, and from there to its
    /// foot, for a line so tall.
    pub fn stand(&mut self, style: &Letters, tall: f32) -> f32 {
        let face = self.faced(style).face;
        let k = style.size() / face.upem.max(1.) as f32;
        let (up, down) = (face.ascent as f32 * k, face.descent.abs() as f32 * k);
        (tall - up - down) / 2. + up
    }
}

/// The parts of a line that run one way, as they stand from left to right.
fn directions(text: &str) -> Vec<(Range<usize>, bool)> {
    if !text.chars().any(wordcraft_fonts::is_rtl) {
        return vec![(0..text.len(), false)];
    }
    let info = unicode_bidi::BidiInfo::new(text, None);
    info.paragraphs
        .iter()
        .flat_map(|p| {
            let (levels, runs) = info.visual_runs(p, p.range.clone());
            runs.into_iter().map(move |r| (r.clone(), levels[r.start].is_rtl())).collect::<Vec<_>>()
        })
        .collect()
}

/// A picture to put on a page.
pub(crate) type Shot = krilla::image::Image;

/// A picture's bytes as the file takes them: a photo as it is, any other
/// pixel for pixel.
pub(crate) fn shot(bytes: &[u8]) -> Option<Shot> {
    std::panic::catch_unwind(|| {
        let kind = image::guess_format(bytes).ok()?;
        let read = image::load_from_memory_with_format(bytes, kind).ok()?;
        if kind == image::ImageFormat::Jpeg && matches!(read.color(), image::ColorType::L8 | image::ColorType::Rgb8) {
            return Shot::from_jpeg(bytes.to_vec().into(), true).ok();
        }
        let (w, h) = (read.width(), read.height());
        (w > 0 && h > 0).then(|| Shot::from_rgba8(read.into_rgba8().into_raw(), w, h))
    })
    .ok()
    .flatten()
}

pub(crate) struct Paper {
    pdf: krilla::Document,
    fonts: HashMap<u32, Option<Font>>,
}

impl Paper {
    pub fn new(title: &str) -> Self {
        let mut pdf = krilla::Document::new();
        pdf.set_metadata(Metadata::new().title(title.into()).creator(crate::app().into()).producer(crate::app().into()));
        Paper { pdf, fonts: HashMap::new() }
    }

    pub fn page(&mut self, (w, h): (f32, f32), draw: impl FnOnce(&mut Leaf)) {
        let Some(size) = Size::from_wh(w.clamp(3., 14_400.), h.clamp(3., 14_400.)) else { return };
        let mut page = self.pdf.start_page_with(PageSettings::new(size));
        let mut links = Vec::new();
        {
            let mut leaf = Leaf { on: page.surface(), fonts: &mut self.fonts, links: &mut links };
            draw(&mut leaf);
            leaf.on.finish();
        }
        for (place, url) in links {
            use krilla::action::{Action, LinkAction};
            use krilla::annotation::{Annotation, LinkAnnotation, Target};
            if let Some(r) = rect(place) {
                page.add_annotation(Annotation::new_link(LinkAnnotation::new(r, Target::Action(Action::Link(LinkAction::new(url)))), None));
            }
        }
        page.finish();
    }

    pub fn done(self) -> Result<Vec<u8>, String> {
        self.pdf.finish().map_err(|e| format!("{e:?}"))
    }
}

fn rect([x, y, w, h]: Place) -> Option<Rect> {
    (w > 0. && h > 0. && [x, y, w, h].iter().all(|v| v.is_finite())).then(|| Rect::from_xywh(x, y, w, h)).flatten()
}

fn boxed(place: Place, round: f32) -> Option<krilla::geom::Path> {
    let r = rect(place)?;
    let mut path = PathBuilder::new();
    let [x, y, w, h] = place;
    let round = round.min(w / 2.).min(h / 2.);
    if round <= 0.05 {
        path.push_rect(r);
        return path.finish();
    }
    let k = round * 0.447_715_2;
    path.move_to(x + round, y);
    path.line_to(x + w - round, y);
    path.cubic_to(x + w - k, y, x + w, y + k, x + w, y + round);
    path.line_to(x + w, y + h - round);
    path.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - round, y + h);
    path.line_to(x + round, y + h);
    path.cubic_to(x + k, y + h, x, y + h - k, x, y + h - round);
    path.line_to(x, y + round);
    path.cubic_to(x, y + k, x + k, y, x + round, y);
    path.close();
    path.finish()
}

fn paint(ink: Ink, alpha: f32) -> Fill {
    Fill { paint: krilla::color::rgb::Color::new(ink[0], ink[1], ink[2]).into(), opacity: NormalizedF32::new(alpha.clamp(0., 1.)).unwrap_or(NormalizedF32::ONE), rule: FillRule::NonZero }
}

/// A page being drawn on.
pub(crate) struct Leaf<'a, 'b> {
    on: Surface<'a>,
    fonts: &'b mut HashMap<u32, Option<Font>>,
    links: &'b mut Vec<(Place, String)>,
}

impl Leaf<'_, '_> {
    pub fn fill(&mut self, place: Place, ink: Ink, alpha: f32, round: f32) {
        if let Some(path) = boxed(place, round) {
            self.on.set_stroke(None);
            self.on.set_fill(Some(paint(ink, alpha)));
            self.on.draw_path(&path);
            self.on.set_fill(None);
        }
    }

    pub fn edge(&mut self, [x, y, w, h]: Place, ink: Ink, alpha: f32, wide: f32, round: f32) {
        let half = wide / 2.;
        if let Some(path) = boxed([x + half, y + half, w - wide, h - wide], round) {
            self.pen(ink, alpha, wide, false);
            self.on.draw_path(&path);
            self.on.set_stroke(None);
        }
    }

    fn pen(&mut self, ink: Ink, alpha: f32, wide: f32, dash: bool) {
        self.on.set_fill(None);
        let paint = paint(ink, alpha);
        let dash = dash.then(|| StrokeDash { array: vec![3., 2.25], offset: 0. });
        self.on.set_stroke(Some(Stroke { paint: paint.paint, opacity: paint.opacity, width: wide.max(0.05), line_cap: LineCap::Butt, line_join: LineJoin::Round, dash, ..Default::default() }));
    }

    /// A shape by its points: filled, or drawn along by a pen so wide.
    pub fn shape(&mut self, points: &[(f32, f32)], closed: bool, pen: Option<(f32, bool)>, ink: Ink, alpha: f32) {
        let mut path = PathBuilder::new();
        for (i, (x, y)) in points.iter().filter(|(x, y)| x.is_finite() && y.is_finite()).enumerate() {
            if i == 0 { path.move_to(*x, *y) } else { path.line_to(*x, *y) }
        }
        if closed && points.len() > 1 {
            path.close();
        }
        let Some(path) = path.finish() else { return };
        match pen {
            Some((wide, dash)) => self.pen(ink, alpha, wide, dash),
            None => self.on.set_fill(Some(paint(ink, alpha))),
        }
        self.on.draw_path(&path);
        self.on.set_fill(None);
        self.on.set_stroke(None);
    }

    /// What is drawn is cut to a place.
    pub fn cut(&mut self, place: Place, draw: impl FnOnce(&mut Self)) {
        let Some(path) = boxed(place, 0.) else { return };
        self.on.push_clip_path(&path, &FillRule::NonZero);
        draw(self);
        self.on.pop();
    }

    /// What is drawn is turned about a point, which is its corner then.
    pub fn turned(&mut self, (x, y): (f32, f32), by: f32, draw: impl FnOnce(&mut Self)) {
        let (sin, cos) = by.sin_cos();
        self.on.push_transform(&Transform::from_row(cos, sin, -sin, cos, x, y));
        draw(self);
        self.on.pop();
    }

    pub fn picture(&mut self, [x, y, w, h]: Place, shot: &Shot) {
        if let Some(size) = Size::from_wh(w, h).filter(|_| w > 0. && h > 0.) {
            self.on.push_transform(&Transform::from_translate(x, y));
            self.on.draw_image(shot.clone(), size);
            self.on.pop();
        }
    }

    pub fn link(&mut self, place: Place, url: &str) {
        self.links.push((place, url.into()));
    }

    /// A line of words, the foot of its letters at `y`.
    pub fn words(&mut self, x: f32, y: f32, line: &Line, ink: Ink) {
        for part in &line.parts {
            let face = part.faced.face;
            let font = self.fonts.entry(face.id()).or_insert_with(|| {
                let data: krilla::Data = face.shared().into();
                if !face.is_variable() {
                    return Font::new(data, face.index());
                }
                let coords: Vec<(krilla::text::Tag, f32)> = face.coords.iter().map(|(t, v)| (krilla::text::Tag::new(t), *v)).collect();
                Font::new_variable(data, face.index(), &coords)
            });
            let Some(font) = font.clone() else { continue };
            let size = line.size;
            let glyphs: Vec<KrillaGlyph> = part.glyphs.iter().map(|(g, on, aside, up, says)| KrillaGlyph::new(GlyphId::new(*g), on / size, aside / size, up / size, 0., says.clone(), None)).collect();
            let at = x + part.at;
            if part.faced.slanted {
                self.on.push_transform(&Transform::from_row(1., 0., -0.21, 1., 0.21 * y, 0.));
            }
            self.on.set_fill(Some(paint(ink, 1.)));
            if part.faced.bolder {
                let fill = paint(ink, 1.);
                self.on.set_stroke(Some(Stroke { paint: fill.paint, width: size * 0.03, ..Default::default() }));
            }
            self.on.draw_glyphs(Point::from_xy(at, y), &glyphs, font, &part.text, size, false);
            self.on.set_fill(None);
            self.on.set_stroke(None);
            if part.faced.slanted {
                self.on.pop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_a_face_lacks_is_set_in_another() {
        let mut faces = Faces::default();
        let style = Letters::new("Carlito", 11., false, false);
        let line = faces.line("Total 合计 7", &style);
        assert!(line.parts.len() >= 3 || !cfg!(target_os = "macos"));
        let said: String = line.parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(said, "Total 合计 7");
        assert!(line.parts.windows(2).all(|p| p[0].at < p[1].at) && line.wide > line.parts.last().unwrap().at);
    }

    #[test]
    fn what_runs_from_right_to_left_stands_so() {
        let runs = directions("abc שלום def");
        assert_eq!(runs.iter().map(|r| r.1).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(directions("שלום abc")[0].1, false);
    }

    #[test]
    fn a_page_is_written_with_its_words_in_it() {
        let mut faces = Faces::default();
        let line = faces.line("Said here", &Letters::new("Carlito", 12., true, false));
        let mut paper = Paper::new("T");
        paper.page((200., 100.), |leaf| {
            leaf.fill([10., 10., 50., 20.], [200, 220, 240], 1., 4.);
            leaf.words(10., 60., &line, [0, 0, 0]);
        });
        let made = file_core::export::Pages::made(paper.done().unwrap()).unwrap();
        assert_eq!((made.len(), made.size(0)), (1, Some((200., 100.))));
        let drawn = made.draw(0, 2.).unwrap();
        assert_eq!((drawn.width, drawn.height), (400, 200));
        let at = |x: usize, y: usize| &drawn.rgba[(y * 400 + x) * 4..][..3];
        assert_eq!((at(60, 40), at(390, 190)), (&[200, 220, 240][..], &[255, 255, 255][..]));
    }
}
