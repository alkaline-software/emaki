//! What stands over a PDF's pages for its marks: one in the hand or on its way to its page, the frame and the handles of the one chosen, the words being typed where they will stand, a form's fields, and the card with what a mark says.

use file_core::pdf_marks::{self as pdf, Dash, Family, FieldKind, Kind, Mark, Rgb, Type};
use gpui_component::input::{Input, Textarea};
use gpui_component::{h_flex, v_flex, Sizable as _};
use hayro::kurbo::{Affine, Point as Place};

use super::hand::HANDLE;
use super::marks::What;
use super::*;
use crate::office_ui::{strip_button, Lit};
use crate::widgets::{swallow_click, Lights as _};

/// How wide a mark's card is, and how tall its words' room.
const CARD: f32 = 264.;
const CARD_WORDS: f32 = 92.;

/// Something painted over a page, from the view's corner.
pub(super) enum Drawn {
    /// This one from the window's.
    Line(gpui::Path, Hsla),
    Picture(Bounds<Pixels>, Arc<RenderImage>),
    /// A frame, and a handle.
    Frame(Bounds<Pixels>),
    Handle(Point<Pixels>),
    /// What turns a loupe, round, so it is no corner.
    Knob(Point<Pixels>),
    /// A field that can be filled in.
    Field(Bounds<Pixels>),
    /// The part of a page chosen.
    Area(Bounds<Pixels>),
    /// What a loupe shows.
    Glass(super::glass::Seen),
}

/// Whether the window draws such a mark itself while it is in the hand: the rest are carried as the picture their page has of them.
pub(super) fn draws(kind: Kind) -> bool {
    matches!(kind, Kind::Ink | Kind::Line | Kind::Box | Kind::Oval | Kind::Polygon | Kind::Sign | Kind::Loupe | Kind::Highlight | Kind::Underline | Kind::Strike)
}

/// A color of a mark as it shows: on a dark page as light as it was dark, as the engine draws it there.
pub(super) fn shown(c: Rgb, alpha: f32, night: bool) -> Hsla {
    let mut c = Hsla::from(Rgba { r: c[0], g: c[1], b: c[2], a: alpha });
    if night {
        c.l = 1. - c.l * 0.88;
    }
    c
}

/// A mark's lines and grounds, by what takes its page to the window and how large the page is read.
fn paths(m: &Mark, to: Affine, zoom: f32, night: bool, out: &mut Vec<Drawn>) {
    let at = |p: [f64; 2]| {
        let p = to * Place::new(p[0], p[1]);
        point(px(p.x as f32), px(p.y as f32))
    };
    let wide = px((m.wide * zoom).max(0.5));
    let pen = || {
        let mut path = PathBuilder::stroke(wide);
        let cap = if m.dash == Dash::Dashed { LineCap::Butt } else { LineCap::Round };
        path.style = PathStyle::Stroke(StrokeOptions { line_width: wide.into(), line_cap: cap, line_join: LineJoin::Round, ..Default::default() });
        match m.dash.steps(m.wide as f64) {
            Some([on, off]) => path.dash_array(&[px(on as f32 * zoom), px(off as f32 * zoom)]),
            None => path,
        }
    };
    let ink = shown(m.ink.unwrap_or([0.; 3]), m.alpha, night);
    let mut put = |made: Option<gpui::Path>, ink: Hsla| out.extend(made.map(|path| Drawn::Line(path, ink)));
    match m.kind {
        Kind::Highlight => {
            let mut path = PathBuilder::fill();
            for [a, b, c, d] in &m.quads {
                path.add_polygon(&[at(*a), at(*b), at(*d), at(*c)], true);
            }
            put(path.build().ok(), shown(m.ink.unwrap_or([1., 0.9, 0.3]), 0.5, night));
        }
        Kind::Underline | Kind::Strike => {
            for q in &m.quads {
                let (a, b, tall) = pdf::line_on(q, m.kind);
                let mut path = PathBuilder::stroke(px((tall as f32 * 0.06 * zoom).max(0.5)));
                path.move_to(at(a));
                path.line_to(at(b));
                put(path.build().ok(), ink);
            }
        }
        Kind::Ink => {
            for stroke in m.strokes.iter().filter(|s| s.len() > 1) {
                let mut path = pen();
                path.move_to(at(stroke[0]));
                for [a, b, c] in pdf::curves(stroke) {
                    path.cubic_bezier_to(at(c), at(a), at(b));
                }
                put(path.build().ok(), ink);
            }
        }
        Kind::Line => {
            if let Some([a, .., b]) = m.strokes.first().map(|s| &s[..]) {
                let (a, b) = pdf::shaft(m, *a, *b);
                let mut path = pen();
                path.move_to(at(a));
                path.line_to(at(b));
                put(path.build().ok(), ink);
            }
            for head in [m.arrow(false), m.arrow(true)].into_iter().flatten() {
                let mut path = PathBuilder::fill();
                path.add_polygon(&head.map(at), true);
                put(path.build().ok(), ink);
            }
        }
        Kind::Sign => put(crate::ink::paint::path(&m.strokes, true, at), ink),
        Kind::Box | Kind::Oval | Kind::Polygon => {
            let [x0, y0, x1, y1] = m.rect;
            let half = (m.wide as f64 / 2.).min((x1 - x0) / 2.).min((y1 - y0) / 2.).max(0.);
            let [x0, y0, x1, y1] = [x0 + half, y0 + half, x1 - half, y1 - half];
            let go = |path: &mut PathBuilder| {
                if m.kind == Kind::Polygon {
                    path.add_polygon(&m.strokes.iter().flatten().map(|p| at(*p)).collect::<Vec<_>>(), true);
                    return;
                }
                let r = (m.round as f64 - half).min((x1 - x0) / 2.).min((y1 - y0) / 2.);
                if m.kind == Kind::Box && r > 0. {
                    let k = r * 0.4477;
                    path.move_to(at([x0 + r, y0]));
                    for [line, a, b, c] in [[[x1 - r, y0], [x1 - k, y0], [x1, y0 + k], [x1, y0 + r]], [[x1, y1 - r], [x1, y1 - k], [x1 - k, y1], [x1 - r, y1]], [[x0 + r, y1], [x0 + k, y1], [x0, y1 - k], [x0, y1 - r]], [[x0, y0 + r], [x0, y0 + k], [x0 + k, y0], [x0 + r, y0]]] {
                        path.line_to(at(line));
                        path.cubic_bezier_to(at(c), at(a), at(b));
                    }
                    path.close();
                    return;
                }
                if m.kind == Kind::Box {
                    path.add_polygon(&[at([x0, y0]), at([x1, y0]), at([x1, y1]), at([x0, y1])], true);
                    return;
                }
                let (cx, cy, rx, ry) = ((x0 + x1) / 2., (y0 + y1) / 2., (x1 - x0) / 2., (y1 - y0) / 2.);
                let (kx, ky) = (rx * 0.5523, ry * 0.5523);
                path.move_to(at([x1, cy]));
                for [a, b, c] in [[[x1, cy + ky], [cx + kx, y1], [cx, y1]], [[cx - kx, y1], [x0, cy + ky], [x0, cy]], [[x0, cy - ky], [cx - kx, y0], [cx, y0]], [[cx + kx, y0], [x1, cy - ky], [x1, cy]]] {
                    path.cubic_bezier_to(at(c), at(a), at(b));
                }
                path.close();
            };
            if let Some(fill) = m.fill {
                let mut path = PathBuilder::fill();
                go(&mut path);
                put(path.build().ok(), shown(fill, m.alpha, night));
            }
            if m.ink.is_some() && m.wide > 0. {
                let mut path = pen();
                go(&mut path);
                put(path.build().ok(), ink);
            }
        }
        _ => {}
    }
}

/// How a mark's words are set in the window.
/// How far under a line's middle its letters' foot is in a file, by their size.
const FOOT: f32 = 0.35;

fn font_of(face: &Type) -> Font {
    let family = match face.family {
        Family::Sans => "Helvetica",
        Family::Serif => "Times New Roman",
        Family::Mono => "Courier",
    };
    Font { weight: if face.bold { FontWeight::BOLD } else { FontWeight::NORMAL }, style: if face.italic { FontStyle::Italic } else { FontStyle::Normal }, ..font(family) }
}

fn bounds([x0, y0, x1, y1]: [f32; 4]) -> Bounds<Pixels> {
    Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0)))
}

impl Reader {
    /// What is painted over the pages in view, in its order.
    pub(super) fn marks_over(&self, pages: &[usize]) -> Vec<Drawn> {
        let mut out = Vec::new();
        let Some(doc) = self.doc() else { return out };
        if self.marking.may().fill {
            for page in pages {
                for f in self.marking.fields.get(&doc.leaves[*page].0).into_iter().flat_map(|f| f.iter()) {
                    out.extend(self.box_in(*page, f.rect).map(|b| Drawn::Field(bounds(b))));
                }
            }
        }
        let writing = self.marking.writing.as_ref().and_then(|w| if let What::Mark(named) = w.what { Some(named) } else { None });
        for (leaf, mark) in &self.marking.over {
            let Some(page) = doc.place_of(*leaf).filter(|p| pages.contains(p)) else { continue };
            let Some(to) = self.onto(page) else { continue };
            let rim;
            let mark = if mark.kind == Kind::Loupe {
                out.extend(self.box_in(page, mark.rect).and_then(|b| self.held_glass(bounds(b))).map(Drawn::Glass));
                rim = Mark { kind: Kind::Oval, fill: None, ..mark.clone() };
                &rim
            } else {
                mark
            };
            if draws(mark.kind) {
                let corner = self.roll.0.view.get().origin;
                paths(mark, Affine::translate((f32::from(corner.x) as f64, f32::from(corner.y) as f64)) * to, self.layout.zoom(page), self.night, &mut out);
            } else if let (Some((image, _)), Some(b), false) = (self.marking.pictures.get(&(*leaf, mark.id)), self.box_in(page, mark.rect), writing == Some((*leaf, mark.id))) {
                out.push(Drawn::Picture(bounds(b), image.clone()));
            }
        }
        if let Some((named, mut mark)) = self.marking.chosen.and_then(|c| Some((c, self.marking.mark(c)?))) {
            // In the hand it is where the hand has it.
            if let Some((_, held)) = self.marking.over.iter().find(|(_, m)| m.id == mark.id) {
                mark = held.clone();
            }
            if let Some(page) = doc.place_of(named.0).filter(|p| pages.contains(p)) {
                if mark.kind.on_words() {
                    for q in &mark.quads {
                        let (x, y) = (q.map(|c| c[0]), q.map(|c| c[1]));
                        let least = |v: [f64; 4]| v.into_iter().fold(f64::MAX, f64::min);
                        let most = |v: [f64; 4]| v.into_iter().fold(f64::MIN, f64::max);
                        out.extend(self.box_in(page, [least(x), least(y), most(x), most(y)]).map(|b| Drawn::Frame(bounds(b))));
                    }
                } else if mark.kind != Kind::Line {
                    out.extend(self.box_in(page, mark.rect).map(|b| Drawn::Frame(bounds(b).dilate(px(1.)))));
                }
                if self.marking.over.iter().all(|(_, m)| m.id != mark.id) {
                    let knob = |n: usize| mark.kind == Kind::Loupe && n == super::hand::TIP;
                    out.extend(self.handles().into_iter().rev().map(|(n, p)| if knob(n) { Drawn::Knob(p) } else { Drawn::Handle(p) }));
                }
            }
        }
        if let Some((leaf, rect)) = self.marking.area {
            if let Some(page) = doc.place_of(leaf).filter(|p| pages.contains(p)) {
                out.extend(self.box_in(page, rect).map(|b| Drawn::Area(bounds(b))));
                if self.marking.grip.is_none() {
                    out.extend(self.handles().into_iter().map(|(_, p)| Drawn::Handle(p)));
                }
            }
        }
        out
    }

    /// The words being typed, over the box they are in.
    pub(super) fn draw_writing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.marking.writing.as_ref()?;
        let doc = self.doc()?;
        let paper = if self.night { view::color(hayro::NIGHT_PAPER) } else { view::color([255; 4]) };
        let (leaf, rect, face, ground, lines) = match w.what {
            What::Mark(named) => {
                let m = self.marking.mark(named)?;
                (named.0, m.rect, m.face.clone(), m.fill.map(|f| shown(f, 1., self.night)), true)
            }
            What::Field(leaf, ix) => {
                let f = self.marking.fields.get(&leaf)?.get(ix)?;
                let mut face = f.face.clone();
                if face.size < 1. {
                    face.size = if w.lines { 12. } else { ((f.rect[3] - f.rect[1]) / pdf::LINE).clamp(4., 144.) as f32 };
                }
                (leaf, f.rect, face, Some(paper.into()), w.lines)
            }
        };
        let page = doc.place_of(leaf)?;
        let zoom = self.layout.zoom(page);
        let mut b = self.box_in(page, rect)?;
        let field = matches!(w.what, What::Field(..));
        // Inside the line round it, which stays.
        let edge = if field { (1.2 * zoom).min((b[3] - b[1]) / 6.) } else { 0. };
        if field {
            b = [b[0] + edge, b[1] + edge, b[2] - edge, b[3] - edge];
        }
        let size = face.size * zoom;
        // A hair more room than its words have, so none is on another line here
        // than they are set at; the toolkit keeps ten points at a line's end.
        let more = if lines { 11.5 } else { 0. };
        let ink = shown(face.ink, 1., self.night);
        // On the line the file will have them on (`pdf_marks`' own setting): its foot is that much under the line's middle, where a window's is by its face.
        let own = font_of(&face);
        let of = cx.text_system().resolve_font(&own);
        let foot = (cx.text_system().ascent(of, px(size)) - cx.text_system().descent(of, px(size)).abs()) / 2.;
        let line = px(size * pdf::LINE as f32);
        let down = px(size * FOOT) - foot + if lines { (line - line.round()) / 2. } else { px(0.) };
        let inside = if lines {
            crate::naming::lines(&self.page_words, px(size), px(size * pdf::LINE as f32), ink).h(px((b[3] - b[1]).max(size * 1.2))).into_any_element()
        } else {
            Input::new(&self.field_words).in_place().into_any_element()
        };
        Some(
            div()
                .id("pdf-writing")
                .absolute()
                .left(px(b[0]))
                .top(px(b[1]))
                .w(px(b[2] - b[0] + more))
                .h(px((b[3] - b[1]).max(if field { 0. } else { size * 1.2 + 4. * zoom })))
                .px(px((2. * zoom - edge).max(0.)))
                .when(lines, |d| d.pt(px((2. * zoom - edge).max(0.))))
                .when(!lines, |d| d.flex().items_center())
                .overflow_hidden()
                .occlude()
                .when_some(ground, |d, g| d.bg(g))
                .font(own)
                .text_size(px(size))
                .line_height(line)
                .text_color(ink)
                .pointer(Cursor::Text)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        this.put_down(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .when(field, |d| d.key_context("PdfField"))
                .on_action(cx.listener(|this, _: &NextField, window, cx| this.next_field(false, window, cx)))
                .on_action(cx.listener(|this, _: &PreviousField, window, cx| this.next_field(true, window, cx)))
                .child(div().relative().top(down).w_full().child(inside))
                .into_any_element(),
        )
    }

    /// The card with what a mark says, beside it and inside the view.
    pub(super) fn draw_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.marking.card.as_ref()?;
        let mark = self.marking.mark(card.of)?;
        let page = self.doc()?.place_of(card.of.0)?;
        let b = self.box_in(page, mark.rect)?;
        let (w, h) = self.view_room();
        if b[3] < 0. || b[1] > h {
            return None;
        }
        let theme = cx.theme().clone();
        let (come, moving) = crate::widgets::run(card.born, crate::widgets::MENU_IN);
        let tall = CARD_WORDS + 46.;
        // At its right, else at its left, else over it, never off the view.
        let x = if b[2] + 10. + CARD <= w - 8. { b[2] + 10. } else if b[0] - 10. - CARD >= 8. { b[0] - 10. - CARD } else { (w - CARD - 8.).max(8.) };
        let y = b[1].min(h - tall - 8.).max(8.);
        let may = self.marking.may().mark && !mark.held;
        let when = day_of(&mark.when);
        let of = card.of;
        Some(
            v_flex()
                .id("pdf-card")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(CARD))
                .p(px(10.))
                .gap(px(6.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow(crate::widgets::float_shadow(&theme))
                .occlude()
                .opacity(come)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.marking.card = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }
                }))
                .child(
                    h_flex()
                        .h(px(20.))
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(mark.by.clone()))
                        .child(div().flex_1().flex_shrink_0().whitespace_nowrap().text_color(theme.muted_foreground).child(when))
                        .when(may, |d| {
                            d.child(strip_button("pdf-card-delete", "icons/trash.svg", t("Delete"), Lit::Off, true, &theme).on_click(cx.listener(move |this, _, window, cx| {
                                swallow_click(window, cx);
                                this.cut_mark(of, cx);
                                window.focus(&this.focus, cx);
                            })))
                        }),
                )
                .child(div().h(px(CARD_WORDS)).text_size(px(13.)).child(Textarea::new(&self.card_words).with_size(gpui_component::Size::Size(px(13. / 0.875))).appearance(false).bordered(false).readonly(!may).flush(true).h(px(CARD_WORDS))))
                .when(moving, |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }

    /// What is on a check box or a list of the form is said by the page itself; a press on one is the pages'. The hover of a field a person fills in lights it.
    pub(super) fn draw_fields(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(doc) = self.doc().filter(|_| self.marking.may().fill && self.marking.hand.is_none() && self.marking.area.is_none()) else { return Vec::new() };
        let (y, h) = (self.roll.at().1, self.view_room().1 as f64);
        let theme = cx.theme().clone();
        let mut out = Vec::new();
        for page in self.layout.between(y, y + h) {
            let leaf = doc.leaves[page].0;
            for (ix, f) in self.marking.fields.get(&leaf).into_iter().flat_map(|f| f.iter().enumerate()) {
                let Some(b) = self.box_in(page, f.rect).filter(|b| b[3] > 0. && b[1] < h as f32 && out.len() < 400) else { continue };
                let name: SharedString = f.name.clone().into();
                let round = if matches!(f.kind, FieldKind::Radio(_)) { (b[3] - b[1]) / 2. } else { 2. };
                out.push(
                    div()
                        .id(("pdf-field", (leaf as usize) << 14 | ix))
                        .absolute()
                        .left(px(b[0]))
                        .top(px(b[1]))
                        .w(px(b[2] - b[0]))
                        .h(px(b[3] - b[1]))
                        .rounded(px(round))
                        .lights(format!("pdf-field-{}-{leaf}-{ix}", cx.entity_id()), theme.primary.opacity(0.10))
                        .when(!name.is_empty(), |d| {
                            use gpui_component::tooltip::ManagedTooltipExt as _;
                            d.managed_tooltip(move |window, cx| crate::widgets::tip(name.clone(), window, cx))
                        })
                        .into_any_element(),
                );
            }
        }
        out
    }
}

/// The day a time of the file's says, as the person's language writes it.
pub(super) fn day_of(when: &str) -> String {
    let digits: String = when.trim_start_matches("D:").chars().take_while(char::is_ascii_digit).collect();
    let part = |from: usize, to: usize| digits.get(from..to).and_then(|d| d.parse::<u32>().ok());
    let Some(day) = part(0, 4).and_then(|y| chrono::NaiveDate::from_ymd_opt(y as i32, part(4, 6)?, part(6, 8)?)) else { return String::new() };
    match crate::i18n::lang() {
        "zh-Hans" | "zh-Hant" | "ja" => day.format("%Y年%-m月%-d日").to_string(),
        "ko" => day.format("%Y년 %-m월 %-d일").to_string(),
        "de" => day.format("%-d.%-m.%Y").to_string(),
        "fr" | "es" => day.format("%-d/%-m/%Y").to_string(),
        _ => day.format("%b %-d, %Y").to_string(),
    }
}

/// Paints one of them, the view's corner at `origin`.
pub(super) fn paint(drawn: Drawn, origin: Point<Pixels>, accent: Hsla, window: &mut Window) {
    let at = |b: Bounds<Pixels>| Bounds::new(b.origin + origin, b.size);
    match drawn {
        Drawn::Line(path, ink) => window.paint_path(path, ink),
        Drawn::Picture(b, image) => {
            let _ = window.paint_image(at(b), at(b), Corners::default(), image, 0, false);
        }
        Drawn::Glass(seen) => {
            if let Some(image) = seen.image {
                let _ = window.paint_image(at(seen.at), at(seen.at), Corners::all(seen.round), image, 0, false);
            }
        }
        Drawn::Field(b) => window.paint_quad(fill(at(b), accent.opacity(0.06))),
        Drawn::Area(b) => {
            window.paint_quad(quad(at(b), px(1.), accent.opacity(0.07), px(1.5), accent, BorderStyle::Dashed));
        }
        Drawn::Frame(b) => window.paint_quad(quad(at(b), px(2.), transparent_black(), px(1.), accent.opacity(0.7), BorderStyle::default())),
        Drawn::Knob(p) => {
            let side = px(HANDLE + 4.);
            window.paint_quad(quad(Bounds::new(p + origin - point(side / 2., side / 2.), size(side, side)), side / 2., accent, px(2.), white(), BorderStyle::default()));
        }
        Drawn::Handle(p) => {
            let side = px(HANDLE);
            let b = Bounds::new(p + origin - point(side / 2., side / 2.), size(side, side));
            window.paint_quad(quad(b, px(2.), white(), px(1.), accent, BorderStyle::default()));
        }
    }
}
