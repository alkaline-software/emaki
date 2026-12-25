//! PDF export.
//!
//! Each slide is what the DeckCraft renderer asks of its canvas (so the PDF looks exactly like the
//! slide, effects included), written as paths, pictures and real text with embedded font subsets,
//! so it is sharp at any size and the text can be searched, selected and copied (`vector.rs`).
//! Hyperlinks and shape actions become link annotations, slide titles become bookmarks.
//!
//! Layouts: one slide per page, notes pages (slide above its speaker notes) and handouts (1, 2, 3,
//! 4, 6 or 9 slides per page).

mod vector;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use deckcraft_fonts::FontDb;
use deckcraft_model::Presentation;
use deckcraft_model::text::Action as ClickAction;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::destination::XyzDestination;
use krilla::geom::{Point, Size, Transform};
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::{Font, TextDirection};
use kurbo::{Affine, Rect};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error("nothing to export (no slides in range)")]
    NoPages,
    /// It was told to end (`PdfOptions::go_on`). (Studio addition.)
    #[error("stopped")]
    Stopped,
    #[error("PDF writer: {0}")]
    Write(String),
}

pub type Result<T> = std::result::Result<T, PdfError>;

/// What each page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PageLayout {
    /// One slide per page at the slide size.
    #[default]
    Slides,
    /// Portrait page: the slide above its notes.
    Notes,
    /// Portrait page with `per_page` slides (1, 2, 3, 4, 6 or 9).
    Handouts { per_page: u8 },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PdfOptions {
    pub layout: PageLayout,
    /// Nothing goes by these two any more: a slide is written as shapes and text (`vector.rs`). The
    /// engine still sets them. (Studio change.)
    pub dpi: f64,
    pub text_layer: bool,
    /// Slide indices to export (0-based); `None` = all.
    pub slides: Option<Vec<usize>>,
    pub include_hidden: bool,
    /// Thin frame around each slide (notes/handouts).
    pub frame_slides: bool,
    /// Document title (defaults to the presentation title).
    pub title: Option<String>,
    /// Handout/notes page size in points (default US Letter portrait).
    pub paper: (f64, f64),
    /// Each slide's number at the foot of its page (notes/handouts). (Studio addition.)
    pub numbers: bool,
    /// The program that made it, as the file says; none, and it says nothing. (Studio addition.)
    pub creator: Option<String>,
    /// Asked before each page is drawn, with its place: false ends the writing. (Studio addition.)
    #[serde(skip)]
    pub go_on: Option<Arc<dyn Fn(usize) -> bool + Send + Sync>>,
}

impl Default for PdfOptions {
    fn default() -> Self {
        PdfOptions {
            layout: PageLayout::Slides,
            dpi: 200.0,
            text_layer: true,
            slides: None,
            include_hidden: false,
            frame_slides: true,
            title: None,
            paper: (612.0, 792.0),
            numbers: true,
            creator: None,
            go_on: None,
        }
    }
}

/// A page as it is planned: the slides on it with their boxes (page points), and the lines of notes
/// under them, or, where a slide has more than fit, on a page of their own.
#[derive(Default)]
struct Sheet {
    slides: Vec<(usize, Rect)>,
    notes: Vec<Vec<Piece>>,
}

/// A part of a line of notes in one face: from the line's left, its width.
struct Piece {
    text: String,
    face: Arc<deckcraft_fonts::FontFace>,
    x: f64,
    wide: f64,
}

/// The notes' size, and from one line's foot to the next.
const NOTES: f64 = 12.0;
const NOTES_LINE: f64 = NOTES * 1.4;

/// How many faces that cannot go in the file have their letters drawn before it is given up.
const MAX_OUTLINED_FONTS: usize = 32;

/// Export `pres` as PDF bytes.
pub fn export(pres: &Presentation, opts: &PdfOptions) -> Result<Vec<u8>> {
    // A face is cut down only as the file is finished, so one that cannot be fails the whole: its
    // letters are drawn as outlines then, and the file written again. (Studio addition.)
    let mut outlined = HashSet::new();
    loop {
        match write(pres, opts, &outlined)? {
            Ok(bytes) => return Ok(bytes),
            Err((id, why)) => {
                log::warn!("PDF: {why}; its text is drawn as outlines");
                if outlined.len() >= MAX_OUTLINED_FONTS || !outlined.insert(id) {
                    return Err(PdfError::Write(why));
                }
            }
        }
    }
}

/// One try at it: the file, or the face that could not go in and why.
fn write(pres: &Presentation, opts: &PdfOptions, outlined: &HashSet<u32>) -> Result<std::result::Result<Vec<u8>, (u32, String)>> {
    let slides: Vec<usize> = match &opts.slides {
        Some(v) => v.iter().copied().filter(|i| *i < pres.slides.len()).collect(),
        None => (0..pres.slides.len()).filter(|i| opts.include_hidden || !pres.slides[*i].hidden).collect(),
    };
    if slides.is_empty() {
        return Err(PdfError::NoPages);
    }
    let mut pdf = krilla::Document::new();
    let title = opts.title.clone().unwrap_or_else(|| pres.props.title.clone());
    let mut meta = Metadata::new();
    if let Some(name) = &opts.creator {
        meta = meta.creator(name.clone()).producer(name.clone());
    }
    if !title.trim().is_empty() {
        meta = meta.title(title);
    }
    if !pres.props.author.trim().is_empty() {
        meta = meta.authors(vec![pres.props.author.clone()]);
    }
    pdf.set_metadata(meta);

    let (sw, sh) = (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0));
    let mut ex = Exporter { pres, opts, fonts: HashMap::new(), pictures: HashMap::new(), held: Vec::new(), outlined };
    let one = |slides: Vec<(usize, Rect)>| Sheet { slides, notes: Vec::new() };
    let pages: Vec<Sheet> = match opts.layout {
        PageLayout::Slides => slides.iter().map(|&i| one(vec![(i, Rect::new(0.0, 0.0, sw, sh))])).collect(),
        PageLayout::Notes => {
            let (pw, ph) = opts.paper;
            let w = pw - 2.0 * 72.0;
            let h = w * sh / sw;
            let fits = |top: f64| (((ph - 54.0 - top) / NOTES_LINE).floor().max(1.0)) as usize;
            // Notes longer than their page go on on the next. (Studio change: upstream left out what did not fit.)
            slides
                .iter()
                .flat_map(|&i| {
                    let mut lines = note_lines(&pres.slides[i].notes_text(), w).into_iter();
                    let first = Sheet { slides: vec![(i, Rect::new(72.0, 54.0, 72.0 + w, 54.0 + h))], notes: lines.by_ref().take(fits(54.0 + h + 36.0)).collect() };
                    let mut sheets = vec![first];
                    loop {
                        let more: Vec<_> = lines.by_ref().take(fits(54.0)).collect();
                        if more.is_empty() {
                            break sheets;
                        }
                        sheets.push(Sheet { slides: Vec::new(), notes: more });
                    }
                })
                .collect()
        }
        PageLayout::Handouts { per_page } => {
            let boxes = handout_boxes(per_page, opts.paper, sw / sh);
            slides.chunks(boxes.len()).map(|c| one(c.iter().zip(&boxes).map(|(i, b)| (*i, *b)).collect())).collect()
        }
    };
    // Bookmarks and slide → page lookup for internal links.
    let page_of: HashMap<usize, usize> = pages.iter().enumerate().flat_map(|(p, v)| v.slides.iter().map(move |(i, _)| (*i, p))).collect();
    let mut outline = Outline::new();
    for (p, v) in pages.iter().enumerate() {
        for (i, _) in &v.slides {
            let t = pres.slides[*i].title();
            let t = t.lines().next().unwrap_or("").trim().to_string();
            let label = if t.is_empty() { format!("Slide {}", i + 1) } else { format!("{}. {t}", i + 1) };
            outline.push_child(OutlineNode::new(label, XyzDestination::new(p, Point::from_xy(0.0, 0.0))));
        }
    }
    pdf.set_outline(outline);

    for (n, v) in pages.iter().enumerate() {
        if opts.go_on.as_ref().is_some_and(|go_on| !go_on(n)) {
            return Err(PdfError::Stopped);
        }
        let (pw, ph) = match opts.layout {
            PageLayout::Slides => (sw, sh),
            _ => opts.paper,
        };
        let size = Size::from_wh(pw as f32, ph as f32).ok_or(PdfError::NoPages)?;
        let mut page = pdf.start_page_with(PageSettings::new(size));
        let mut annots = Vec::new();
        {
            let mut s = page.surface();
            for (i, b) in &v.slides {
                ex.slide(&mut s, *i, *b);
                annots.extend(ex.links(*i, *b, &page_of));
            }
            match opts.layout {
                PageLayout::Notes => {
                    let top = v.slides.first().map_or(54.0, |(_, b)| b.y1 + 36.0);
                    for (k, line) in v.notes.iter().enumerate() {
                        ex.note_line(&mut s, line, 72.0, top + NOTES + k as f64 * NOTES_LINE);
                    }
                    ex.footer(&mut s, pw, ph, n + 1);
                }
                PageLayout::Handouts { per_page } => {
                    if per_page == 3 {
                        for (_, b) in &v.slides {
                            ex.note_lines(&mut s, Rect::new(b.x1 + 24.0, b.y0, pw - 54.0, b.y1));
                        }
                    }
                    ex.footer(&mut s, pw, ph, n + 1);
                }
                PageLayout::Slides => {}
            }
            s.finish();
        }
        for a in annots {
            page.add_annotation(a);
        }
        page.finish();
    }
    match pdf.finish() {
        Ok(bytes) => Ok(Ok(bytes)),
        Err(krilla::error::KrillaError::Font(font, why)) => match ex.fonts.iter().find(|(_, f)| f.as_ref() == Some(&font)) {
            Some((id, _)) => Ok(Err((*id, format!("a face could not be embedded ({why})")))),
            None => Err(PdfError::Write(format!("a face could not be embedded ({why})"))),
        },
        Err(e) => Err(PdfError::Write(format!("{e:?}"))),
    }
}

/// Notes in lines no wider than `room`, each character in a face that has it. (Studio addition:
/// upstream set them in one face, with a box for each letter of Chinese.)
fn note_lines(text: &str, room: f64) -> Vec<Vec<Piece>> {
    let db = FontDb::global();
    let own = db.face(deckcraft_fonts::DEFAULT_FAMILY, "Regular");
    let mut faces: HashMap<char, Arc<deckcraft_fonts::FontFace>> = HashMap::new();
    let mut face_of = |c: char| {
        let faced = faces.entry(c).or_insert_with(|| if own.glyph_for(c) != 0 || c.is_whitespace() { own.clone() } else { db.fallback_for(c, own.id()).unwrap_or_else(|| own.clone()) });
        faced.clone()
    };
    let mut out = Vec::new();
    for para in text.split(['\n', '\r', '\u{b}']) {
        let chars: Vec<(char, Arc<deckcraft_fonts::FontFace>, f64)> = para
            .chars()
            .map(|c| {
                let face = face_of(c);
                let wide = face.advance(face.glyph_for(c)) * NOTES / face.upem.max(1.0);
                (c, face, wide)
            })
            .collect();
        let (mut start, mut at, mut may) = (0, 0.0, None);
        let mut breaks = Vec::new();
        for (i, (c, _, wide)) in chars.iter().enumerate() {
            let alone = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}');
            let opens_line = "，。、；：？！）」』】》〉”’…".contains(*c);
            if i > start && !opens_line && (chars[i - 1].0 == ' ' || alone(*c) || alone(chars[i - 1].0)) {
                may = Some(i);
            }
            if *c != ' ' && at + wide > room && i > start {
                let cut = may.filter(|m| *m > start).unwrap_or(i);
                breaks.push(start..cut);
                (start, may) = (cut, None);
                at = chars[cut..i].iter().map(|c| c.2).sum();
            }
            at += wide;
        }
        breaks.push(start..chars.len());
        for line in breaks {
            let mut pieces: Vec<Piece> = Vec::new();
            let mut x = 0.0;
            for (c, face, wide) in &chars[line] {
                match pieces.last_mut().filter(|p| p.face.id() == face.id()) {
                    Some(p) => {
                        p.text.push(*c);
                        p.wide += wide;
                    }
                    None => pieces.push(Piece { text: c.to_string(), face: face.clone(), x, wide: *wide }),
                }
                x += wide;
            }
            out.push(pieces);
        }
    }
    while out.last().is_some_and(|l| l.iter().all(|p| p.text.trim().is_empty())) {
        out.pop();
    }
    out
}

/// Slide boxes for a handout page (portrait paper, half-inch-ish margins).
pub fn handout_boxes(per_page: u8, paper: (f64, f64), aspect: f64) -> Vec<Rect> {
    let (pw, ph) = paper;
    let (mx, top, bottom) = (54.0, 54.0, 54.0);
    let (cols, rows, notes) = match per_page {
        0 | 1 => (1, 1, false),
        2 => (1, 2, false),
        3 => (1, 3, true),
        4 => (2, 2, false),
        6 => (2, 3, false),
        _ => (3, 3, false),
    };
    let gap = 18.0;
    let aw = if notes { (pw - 2.0 * mx) * 0.5 } else { pw - 2.0 * mx };
    let ah = ph - top - bottom - 18.0;
    let cw = (aw - gap * (cols as f64 - 1.0)) / cols as f64;
    let ch = (ah - gap * (rows as f64 - 1.0)) / rows as f64;
    let (w, h) = if cw / ch > aspect { (ch * aspect, ch) } else { (cw, cw / aspect) };
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let cx = mx + c as f64 * (cw + gap) + (cw - w) / 2.0;
            let cy = top + r as f64 * (ch + gap) + (ch - h) / 2.0;
            let cx = if notes { mx } else { cx };
            out.push(Rect::new(cx, cy, cx + w, cy + h));
        }
    }
    out
}

/// A face as the file takes it: the machine's own copy, shared, and one whose styles are along an
/// axis at the place it was asked for. (Studio change: upstream copied it, and wrote every such
/// face at its default.)
fn font_of(face: &deckcraft_fonts::FontFace) -> Option<Font> {
    let data: krilla::Data = face.shared().into();
    if face.coords.is_empty() {
        return Font::new(data, face.index());
    }
    let coords: Vec<(krilla::text::Tag, f32)> = face.coords.iter().map(|(t, v)| (krilla::text::Tag::new(t), *v)).collect();
    Font::new_variable(data, face.index(), &coords)
}

struct Exporter<'a> {
    pres: &'a Presentation,
    opts: &'a PdfOptions,
    fonts: HashMap<u32, Option<Font>>,
    pictures: vector::Pictures,
    held: Vec<Arc<vello_cpu::Pixmap>>,
    outlined: &'a HashSet<u32>,
}

fn tf(a: Affine) -> Transform {
    let c = a.as_coeffs();
    Transform::from_row(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32, c[4] as f32, c[5] as f32)
}

fn grey(v: u8, opacity: f32) -> Fill {
    Fill {
        paint: krilla::color::rgb::Color::new(v, v, v).into(),
        opacity: NormalizedF32::new(opacity.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE),
        ..Default::default()
    }
}

impl Exporter<'_> {
    fn font(&mut self, face: &deckcraft_fonts::FontFace) -> Option<Font> {
        if self.outlined.contains(&face.id()) {
            return None;
        }
        self.fonts.entry(face.id()).or_insert_with(|| font_of(face)).clone()
    }

    /// Slide `i` drawn into `b` (page points).
    fn slide(&mut self, s: &mut Surface, i: usize, b: Rect) {
        let sw = self.pres.slide_size.width.max(1.0);
        let view = Affine::translate((b.x0, b.y0)) * Affine::scale(b.width() / sw);
        let edge = kurbo::Shape::to_path(&b, 0.1);
        // What stands past the slide's edge is not on it.
        if let Some(edge) = to_path(&edge) {
            s.push_clip_path(&edge, &krilla::paint::FillRule::NonZero);
            for op in [deckcraft_render::record_slide(self.pres, i)].into_iter().flatten() {
                self.ops(s, &op, view);
            }
            s.pop();
        }
        if self.opts.frame_slides && self.opts.layout != PageLayout::Slides {
            let p = kurbo::Shape::to_path(&b, 0.1);
            if let Some(path) = to_path(&p) {
                s.set_fill(None);
                s.set_stroke(Some(krilla::paint::Stroke {
                    paint: krilla::color::rgb::Color::new(0x80, 0x80, 0x80).into(),
                    width: 0.5,
                    ..Default::default()
                }));
                s.draw_path(&path);
                s.set_stroke(None);
            }
        }
    }

    fn links(&self, i: usize, b: Rect, page_of: &HashMap<usize, usize>) -> Vec<Annotation> {
        let pres = self.pres;
        let k = b.width() / pres.slide_size.width.max(1.0);
        let view = Affine::translate((b.x0, b.y0)) * Affine::scale(k);
        let mut out = Vec::new();
        for l in deckcraft_render::place_slide(pres, i).links {
            let r = view.transform_rect_bbox(l.rect).intersect(b);
            let Some(rect) = krilla::geom::Rect::from_ltrb(r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32) else { continue };
            let goto = |slide: Option<usize>| {
                slide.and_then(|s| page_of.get(&s)).map(|p| Target::Destination(XyzDestination::new(*p, Point::from_xy(0.0, 0.0)).into()))
            };
            let target = match &l.link.action {
                ClickAction::Url { url } => Some(Target::Action(Action::Link(LinkAction::new(url.clone())))),
                ClickAction::Slide { slide } => goto(pres.slides.iter().position(|x| x.id == *slide)),
                ClickAction::NextSlide => goto(Some(i + 1)),
                ClickAction::PreviousSlide => goto(i.checked_sub(1)),
                ClickAction::FirstSlide => goto(Some(0)),
                ClickAction::LastSlide => goto(pres.slides.len().checked_sub(1)),
                _ => None,
            };
            if let Some(t) = target {
                let alt = if l.link.tooltip.is_empty() { None } else { Some(l.link.tooltip.clone()) };
                out.push(Annotation::new_link(LinkAnnotation::new(rect, t), alt));
            }
        }
        out
    }

    fn ui_font(&mut self) -> Option<(Font, std::sync::Arc<deckcraft_fonts::FontFace>)> {
        let face = FontDb::global().face(deckcraft_fonts::DEFAULT_FAMILY, "Regular");
        let f = self.font(&face)?;
        Some((f, face))
    }

    /// A line of notes, its foot at `y`.
    fn note_line(&mut self, s: &mut Surface, line: &[Piece], x: f64, y: f64) {
        s.set_fill(Some(grey(0x20, 1.0)));
        for p in line {
            if let Some(font) = self.font(&p.face) {
                s.draw_text(Point::from_xy((x + p.x) as f32, y as f32), font, NOTES as f32, &p.text, false, TextDirection::Auto);
            }
        }
        s.set_fill(None);
    }

    /// Ruled lines for handwritten notes (3-per-page handouts).
    fn note_lines(&self, s: &mut Surface, r: Rect) {
        let mut y = r.y0 + 18.0;
        s.set_stroke(Some(krilla::paint::Stroke {
            paint: krilla::color::rgb::Color::new(0xB0, 0xB0, 0xB0).into(),
            width: 0.5,
            ..Default::default()
        }));
        while y <= r.y1 {
            let mut p = kurbo::BezPath::new();
            p.move_to((r.x0, y));
            p.line_to((r.x1, y));
            if let Some(path) = to_path(&p) {
                s.draw_path(&path);
            }
            y += 22.0;
        }
        s.set_stroke(None);
    }

    fn footer(&mut self, s: &mut Surface, pw: f64, ph: f64, n: usize) {
        if !self.opts.numbers {
            return;
        }
        let Some((font, _)) = self.ui_font() else { return };
        s.set_fill(Some(grey(0x60, 1.0)));
        s.draw_text(Point::from_xy((pw - 72.0) as f32, (ph - 30.0) as f32), font, 9.0, &n.to_string(), false, TextDirection::Auto);
        s.set_fill(None);
    }
}

fn to_path(bp: &kurbo::BezPath) -> Option<krilla::geom::Path> {
    use kurbo::PathEl;
    let mut pb = krilla::geom::PathBuilder::new();
    for el in bp.elements() {
        match *el {
            PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(a, p) => pb.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(a, b, p) => pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32),
            PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

#[cfg(test)]
mod tests;
