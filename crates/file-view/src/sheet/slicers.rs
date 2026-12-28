//! Slicers and timelines over the cells: how they are drawn, and what a press on one does. What is chosen is the engine's to keep, in the filter it sets.

use gridcraft_core::date::{datetime_from_serial, serial_from_ymd};
use gridcraft_core::DateSystem;
use gridcraft_engine::cmd::slicer::{self as engine, Tile};
use gridcraft_model::{Color, PivotRule, Slicer, TimeLevel};
use serde_json::json;

use super::dialogs::Topic;
use super::objects::{Object, What};
use super::paint::{light, rgb};
use super::pivots::LEVELS;
use super::*;
use crate::i18n::phrase;
use crate::office_ui::{Card, Cell as PickCell, Cells, Draw, Face as Drawn};
use crate::ribbon::{call, named, row_on, Hue, Set};

/// What of a slicer is under the pointer.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Touch {
    Tile(String),
    Clear,
    Several,
    Level,
    /// A span of time, by its number.
    Time(i64),
}

/// What is kept of the slicers between two drawings.
#[derive(Default)]
pub(super) struct Slicers {
    /// Where each part was drawn last.
    spots: RefCell<Vec<(u32, Bounds<Pixels>, Touch)>>,
    tiles: RefCell<HashMap<u32, ((u64, u64, usize), Rc<Vec<Tile>>)>>,
    /// How far one's buttons are scrolled, or the first span of a timeline.
    along: RefCell<HashMap<u32, f32>>,
    /// Those a press adds to, in place of choosing one alone.
    several: std::collections::HashSet<u32>,
    /// The spans of time being dragged over.
    pub(super) spanning: Option<(u32, i64, i64)>,
    /// The pointer is on something of one that is pressed.
    pub(super) over: bool,
}

const PAD: f32 = 6.;
const GAP: f32 = 2.;
const HEAD: f32 = 26.;
/// How wide a span of time is drawn.
const SPAN: f32 = 44.;

/// The number of the span of time a day is in.
fn span_of(level: TimeLevel, day: f64, sys: DateSystem) -> i64 {
    let Some(d) = datetime_from_serial(sys, day) else { return 0 };
    let (y, m) = (d.year as i64, d.month as i64 - 1);
    match level {
        TimeLevel::Years => y,
        TimeLevel::Quarters => y * 4 + m / 3,
        TimeLevel::Months => y * 12 + m,
        TimeLevel::Days => day.floor() as i64,
    }
}

/// Its first day and its last.
fn days_of(level: TimeLevel, n: i64, sys: DateSystem) -> (f64, f64) {
    let first = |n: i64| {
        let (y, m) = match level {
            TimeLevel::Years => (n, 0),
            TimeLevel::Quarters => (n.div_euclid(4), n.rem_euclid(4) * 3),
            _ => (n.div_euclid(12), n.rem_euclid(12)),
        };
        serial_from_ymd(sys, y, m + 1, 1).unwrap_or(1.)
    };
    if level == TimeLevel::Days { (n as f64, n as f64) } else { (first(n), first(n + 1) - 1.) }
}

fn month(m: i64) -> String {
    let n = m + 1;
    match crate::i18n::lang() {
        "zh-Hans" | "zh-Hant" | "ja" => return format!("{n}月"),
        "ko" => return format!("{n}월"),
        _ => {}
    }
    let all = [phrase("January"), phrase("February"), phrase("March"), phrase("April"), phrase("May"), phrase("June"), phrase("July"), phrase("August"), phrase("September"), phrase("October"), phrase("November"), phrase("December")];
    t(all[m.rem_euclid(12) as usize]).chars().take(3).collect::<String>().to_uppercase()
}

/// What stands over a span, and what the larger one it begins is called.
fn span_said(level: TimeLevel, n: i64, sys: DateSystem) -> (String, Option<String>) {
    let quarter = |q: i64| tf("Q{n}", &[("n", &(q + 1))]);
    match level {
        TimeLevel::Years => (n.to_string(), None),
        TimeLevel::Quarters => (quarter(n.rem_euclid(4)), (n.rem_euclid(4) == 0).then(|| n.div_euclid(4).to_string())),
        TimeLevel::Months => (month(n.rem_euclid(12)), (n.rem_euclid(12) == 0).then(|| n.div_euclid(12).to_string())),
        TimeLevel::Days => match datetime_from_serial(sys, n as f64) {
            Some(d) => (d.day.to_string(), (d.day == 1).then(|| format!("{} {}", month(d.month as i64 - 1), d.year))),
            None => (n.to_string(), None),
        },
    }
}

/// The inks of a look by its name: the theme's color it is made of, and whether it is one of the dark ones.
fn inks(style: &str, theme: &gridcraft_model::Theme) -> (Hsla, bool) {
    let n: u8 = style.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().iter().rev().collect::<String>().parse().unwrap_or(1);
    let other = style.contains("Other");
    let slot = if other { 1 } else { 3 + n.clamp(1, 6) };
    let c = Color::Theme(slot, 0).resolve(theme).map(rgb).unwrap_or(gpui::black());
    (if other { gpui::rgb(0x808080).into() } else { c }, style.contains("Dark"))
}

impl SheetPane {
    fn tiles_of(&self, s: &Slicer) -> Rc<Vec<Tile>> {
        let key = self.data.key();
        if let Some((k, had)) = self.slicers.tiles.borrow().get(&s.id) {
            if *k == key {
                return had.clone();
            }
        }
        let made = Rc::new(self.data.book().map(|b| engine::slicer_items(b.wb(), s)).unwrap_or_default());
        self.slicers.tiles.borrow_mut().insert(s.id, (key, made.clone()));
        made
    }

    pub(super) fn slicers_begin(&self) {
        self.slicers.spots.borrow_mut().clear();
    }

    /// What of a slicer is at a point of the window.
    pub(super) fn slicer_touch(&self, o: Object, p: Point<Pixels>) -> Option<Touch> {
        (o.what == What::Slicer).then(|| self.slicers.spots.borrow().iter().rev().find(|(id, b, _)| *id == o.id && b.contains(&p)).map(|s| s.2.clone())).flatten()
    }

    /// The span of time nearest a point, as one is dragged over.
    pub(super) fn span_near(&self, id: u32, x: Pixels) -> Option<i64> {
        let spots = self.slicers.spots.borrow();
        let all = spots.iter().filter(|s| s.0 == id).filter_map(|(_, b, t)| if let Touch::Time(n) = t { Some((*n, (b.center().x - x).abs())) } else { None });
        all.min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map(|s| s.0)
    }

    /// A press on one of a slicer's parts. A span of time pressed may be dragged on.
    pub(super) fn slicer_press(&mut self, o: Object, touch: Touch, e: &MouseDownEvent, cx: &mut Context<Self>) -> Option<Grab> {
        let id = o.id;
        match touch {
            Touch::Tile(value) => {
                let several = self.slicers.several.contains(&id) || e.modifiers.secondary(cx) || e.modifiers.shift;
                self.run("slicer.toggle", json!({"slicer": id, "value": value, "multi": several}), cx);
            }
            Touch::Clear => {
                self.run("slicer.clear", json!({ "slicer": id }), cx);
            }
            Touch::Several => {
                if !self.slicers.several.remove(&id) {
                    self.slicers.several.insert(id);
                }
            }
            Touch::Level => {
                let now = self.slicer_here(id as usize)?.timeline?.level;
                let rows = LEVELS.iter().map(|(key, words, level)| row_on("slicer.set", json!({"slicer": id, "level": key}), "icons/calendar.svg", t(words), *level == now)).collect();
                let b = self.slicers.spots.borrow().iter().find(|s| s.0 == id && s.2 == Touch::Level).map(|s| s.1)?;
                self.slicers.along.borrow_mut().remove(&id);
                self.menus.show_under("sheet", b, rows);
            }
            Touch::Time(n) => {
                let from = if e.modifiers.shift { self.span_now(id).map_or(n, |s| if n < s.0 { s.1 } else { s.0 }) } else { n };
                self.slicers.spanning = Some((id, from, n));
                cx.notify();
                return Some(Grab::Span { it: o });
            }
        }
        cx.notify();
        None
    }

    /// The first and the last span chosen of a timeline.
    fn span_now(&self, id: u32) -> Option<(i64, i64)> {
        if let Some((_, a, z)) = self.slicers.spanning.filter(|s| s.0 == id) {
            return Some((a.min(z), a.max(z)));
        }
        let b = self.data.book()?;
        let s = self.slicer_here(id as usize)?;
        let level = s.timeline?.level;
        let (si, pi) = *engine::pivots_of(b.wb(), s).first()?;
        let rule = b.wb().sheet(si)?.pivots.get(pi)?.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&s.column))?.rule.clone()?;
        let PivotRule::Dates { from, to } = rule else { return None };
        let sys = b.wb().date_system;
        Some((span_of(level, from, sys), span_of(level, to, sys)))
    }

    /// The spans dragged over are the ones chosen.
    pub(super) fn span_done(&mut self, cx: &mut Context<Self>) {
        let Some((id, a, z)) = self.slicers.spanning.take() else { return };
        let Some((level, sys)) = self.slicer_here(id as usize).and_then(|s| s.timeline).map(|x| x.level).zip(self.data.book().map(|b| b.wb().date_system)) else { return };
        let (from, to) = (days_of(level, a.min(z), sys).0, days_of(level, a.max(z), sys).1);
        self.run("slicer.span", json!({"slicer": id, "from": from, "to": to}), cx);
    }

    /// A wheel over a slicer goes through its buttons, where there are more than it shows. Whether it did.
    pub(super) fn slicer_wheel(&mut self, o: Object, (dx, dy): (f32, f32), cx: &mut Context<Self>) -> bool {
        let Some(s) = self.slicer_here(o.id as usize) else { return false };
        let time = s.timeline.is_some();
        let geo = self.geo();
        let k = geo.k as f32;
        let Some(b) = self.object_box(&geo, o) else { return false };
        let most = if time { f32::MAX } else { (self.slicer_tall(s) * k - (f32::from(b.size.height) - (self.slicer_head(s) + PAD) * k)).max(0.) };
        if most <= 0. {
            return false;
        }
        let mut along = self.slicers.along.borrow_mut();
        let now = along.entry(o.id).or_insert(0.);
        let was = *now;
        *now = if time { *now - (if dx == 0. { dy } else { dx }) / (SPAN * k) } else { (*now - dy).clamp(0., most) };
        let moved = *now != was;
        drop(along);
        cx.notify();
        moved || time
    }

    fn slicer_head(&self, s: &Slicer) -> f32 {
        if s.look.header { HEAD } else { 0. }
    }

    /// How tall all its buttons are, in the grid's points.
    fn slicer_tall(&self, s: &Slicer) -> f32 {
        let rows = self.tiles_of(s).len().div_ceil(s.columns.max(1) as usize);
        rows as f32 * (s.look.row * super::fit::DOT + GAP) + PAD
    }

    pub(super) fn paint_slicer(&self, s: &Slicer, p: Bounds<Pixels>, k: f32, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let look = &b.wb().theme;
        let (accent, dark) = inks(&s.look.style, look);
        let (ground, ink) = (theme.background, theme.foreground);
        let accent = if (light(accent) - light(ground)).abs() < 0.2 { theme.muted_foreground } else { accent };
        let pointer = window.mouse_position();
        window.paint_quad(fill(p, ground).corner_radii(px(4. * k)).border_widths(px(1.)).border_color(accent));
        let family = crate::office_faces::family(&SharedString::from(look.minor_font.clone()), window).unwrap_or_else(|| theme.font_family.clone());
        let words = |text: String, size: f32, bold: bool, ink: Hsla, at: Bounds<Pixels>, align: TextAlign, window: &mut Window, cx: &mut Context<Self>| {
            let mut f = font(family.clone());
            f.weight = if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
            let run = TextRun { len: text.len(), font: f, color: ink, background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(text.replace('\n', " ").into(), px(size * k), &[run], None);
            let tall = px(size * k * 1.25);
            let x = match align {
                TextAlign::Center => at.center().x - line.width() / 2.,
                TextAlign::Right => at.right() - line.width(),
                _ => at.left(),
            };
            window.with_content_mask(Some(ContentMask { bounds: at }), |window| {
                let _ = line.paint(point(x.max(at.left()), at.center().y - tall / 2.), tall, TextAlign::Left, None, window, cx);
            });
            line.width()
        };
        let spot = |b: Bounds<Pixels>, t: Touch| self.slicers.spots.borrow_mut().push((s.id, b.intersect(&p), t));
        let picked = s.timeline.map_or_else(|| engine::chosen(b.wb(), s).is_some(), |_| self.span_now(s.id).is_some());
        let head = self.slicer_head(s) * k;
        if head > 0. {
            let bar = Bounds::new(p.origin, size(p.size.width, px(head)));
            let mut right = bar.right() - px(PAD * k);
            let mut button = |icon: &'static str, touch: Touch, on: bool, live: bool, window: &mut Window, cx: &mut Context<Self>| {
                let side = px(18. * k);
                let at = Bounds::new(point(right - side, bar.center().y - side / 2.), size(side, side));
                if live && at.contains(&pointer) || on {
                    window.paint_quad(fill(at, if on { accent.opacity(0.25) } else { ink.opacity(0.08) }).corner_radii(px(4. * k)));
                }
                let _ = window.paint_svg(at.dilate(px(-3. * k)), icon.into(), None, gpui::TransformationMatrix::unit(), if live { ink.opacity(0.75) } else { ink.opacity(0.28) }, cx);
                if live {
                    spot(at, touch);
                }
                right -= side + px(2. * k);
            };
            button("icons/filter-off.svg", Touch::Clear, false, picked, window, cx);
            if s.timeline.is_none() {
                button("icons/checkbox.svg", Touch::Several, self.slicers.several.contains(&s.id), true, window, cx);
            }
            let room = Bounds::from_corners(point(p.left() + px((PAD + 2.) * k), p.top()), point(right, bar.bottom()));
            words(s.caption.clone(), 11., true, ink, room, TextAlign::Left, window, cx);
            window.paint_quad(fill(Bounds::new(point(p.left() + px(PAD * k), bar.bottom() - px(1.)), size(p.size.width - px(PAD * 2. * k), px(1.))), accent));
        }
        let body = Bounds::from_corners(point(p.left() + px(PAD * k), p.top() + px(head)), point(p.right() - px(PAD * k), p.bottom() - px(1.)));
        if let Some(line) = s.timeline {
            let sys = b.wb().date_system;
            let Some((a, z)) = engine::time_ends(b.wb(), s) else { return };
            let now = self.span_now(s.id);
            // The first of the year of the first day to the last of the year of the last.
            let year = |d: f64| datetime_from_serial(sys, d).map_or(1900, |d| d.year as i64);
            let first = span_of(line.level, serial_from_ymd(sys, year(a), 1, 1).unwrap_or(a), sys);
            let last = span_of(line.level, serial_from_ymd(sys, year(z), 12, 31).unwrap_or(z), sys);
            let said = match now {
                None => t("All Periods").to_string(),
                Some((a, z)) => {
                    let one = |n: i64| {
                        let (w, _) = span_said(line.level, n, sys);
                        match line.level {
                            TimeLevel::Years => w,
                            TimeLevel::Quarters => format!("{w} {}", n.div_euclid(4)),
                            TimeLevel::Months => format!("{w} {}", n.div_euclid(12)),
                            TimeLevel::Days => datetime_from_serial(sys, n as f64).map_or(w, |d| format!("{}-{:02}-{:02}", d.year, d.month, d.day)),
                        }
                    };
                    if a == z { one(a) } else { format!("{} – {}", one(a), one(z)) }
                }
            };
            let row = Bounds::new(body.origin, size(body.size.width, px(24. * k)));
            words(said, 10.5, false, accent, row, TextAlign::Left, window, cx);
            let level = LEVELS.iter().find(|l| l.2 == line.level).map_or("", |l| t(l.1)).to_uppercase();
            let wide = px(74. * k);
            let at = Bounds::new(point(row.right() - wide, row.top()), size(wide, row.size.height));
            words(format!("{level} ▾"), 9., false, if at.contains(&pointer) { ink } else { theme.muted_foreground }, at, TextAlign::Right, window, cx);
            spot(at, Touch::Level);
            let step = px(SPAN * k);
            let fits = (body.size.width / step) as i64;
            let along = {
                let mut all = self.slicers.along.borrow_mut();
                let most = ((last - first + 1 - fits).max(0)) as f32;
                let at = all.entry(s.id).or_insert_with(|| (now.map_or(span_of(line.level, a, sys), |n| n.0) - first - 1).max(0) as f32);
                *at = at.clamp(0., most);
                *at
            };
            let (names, bars) = (row.bottom() + px(18. * k), row.bottom() + px(38. * k));
            window.with_content_mask(Some(ContentMask { bounds: body }), |window| {
                let from = first + along.floor() as i64;
                for (i, n) in (from..=(from + fits + 1).min(last)).enumerate() {
                    let x = body.left() + step * (i as f32 - along.fract());
                    let (w, over) = span_said(line.level, n, sys);
                    let over = over.or_else(|| (i == 0).then(|| match line.level {
                        TimeLevel::Quarters => n.div_euclid(4).to_string(),
                        TimeLevel::Months => n.div_euclid(12).to_string(),
                        TimeLevel::Days => datetime_from_serial(sys, n as f64).map_or(String::new(), |d| format!("{} {}", month(d.month as i64 - 1), d.year)),
                        TimeLevel::Years => String::new(),
                    }));
                    if let Some(over) = over.filter(|w| !w.is_empty()) {
                        words(over, 9., false, theme.muted_foreground, Bounds::new(point(x, row.bottom()), size(step * 2.4, px(16. * k))), TextAlign::Left, window, cx);
                    }
                    words(w, 9., false, theme.muted_foreground, Bounds::new(point(x, names - px(2. * k)), size(step, px(20. * k))), TextAlign::Left, window, cx);
                    let bar = Bounds::new(point(x, bars), size(step - px(1.), px(14. * k)));
                    let on = now.is_some_and(|(a, z)| (a..=z).contains(&n));
                    let ground = if on { accent.opacity(0.85) } else if bar.contains(&pointer) { ink.opacity(0.2) } else { ink.opacity(0.11) };
                    window.paint_quad(fill(bar, ground).corner_radii(px(2.)));
                    spot(Bounds::new(point(x, names), size(step, bar.bottom() - names + px(6. * k))), Touch::Time(n));
                }
            });
            let (all, room) = ((last - first + 1) as f32, f32::from(body.size.width));
            // Under the days, where the box is tall enough to have the room.
            let foot = p.bottom() - px(4.5);
            if all > fits as f32 && foot > bars + px(14.5 * k) {
                let part = (fits as f32 / all).min(1.);
                let long = (room * part).max(12.);
                let at = Bounds::new(point(body.left() + px((room - long) * along / (all - fits as f32)), foot), size(px(long), px(3.)));
                window.paint_quad(fill(at, theme.muted_foreground.opacity(0.45)).corner_radii(px(1.5)));
            }
            return;
        }
        let tiles = self.tiles_of(s);
        let across = s.columns.max(1) as usize;
        let tall = s.look.row * super::fit::DOT * k;
        let wide = (f32::from(body.size.width) - GAP * k * (across - 1) as f32) / across as f32;
        let whole = tiles.len().div_ceil(across) as f32 * (tall + GAP * k) + PAD * k;
        let along = {
            let mut all = self.slicers.along.borrow_mut();
            let at = all.entry(s.id).or_insert(0.);
            *at = at.clamp(0., (whole - f32::from(body.size.height)).max(0.));
            *at
        };
        window.with_content_mask(Some(ContentMask { bounds: body }), |window| {
            for (i, tile) in tiles.iter().enumerate() {
                let (r, c) = (i / across, i % across);
                let at = Bounds::new(point(body.left() + px(c as f32 * (wide + GAP * k)), body.top() + px(PAD / 2. * k + r as f32 * (tall + GAP * k) - along)), size(px(wide), px(tall)));
                if !at.intersects(&body) {
                    continue;
                }
                let over = at.contains(&pointer) && body.contains(&pointer);
                let mut ground = match (tile.on, dark) {
                    (true, true) => accent,
                    (true, false) => accent.opacity(0.42),
                    (false, true) => ink.opacity(0.16),
                    (false, false) => ground,
                };
                if !tile.live {
                    ground = ground.opacity(0.45);
                }
                window.paint_quad(fill(at, ground).corner_radii(px(3. * k)).border_widths(px(1.)).border_color(if tile.on { accent } else { theme.border }));
                if over {
                    window.paint_quad(fill(at, ink.opacity(0.08)).corner_radii(px(3. * k)));
                }
                let ink = if tile.on && dark { if light(accent) > 0.6 { gpui::black() } else { gpui::white() } } else { ink };
                words(tile.value.clone(), 11., false, if tile.live { ink } else { ink.opacity(0.4) }, at.dilate(px(-1.)).extend(gpui::Edges { left: px(-8. * k), right: px(-2.), top: px(0.), bottom: px(0.) }), TextAlign::Left, window, cx);
                spot(at.intersect(&body), Touch::Tile(tile.value.clone()));
            }
        });
        // How far through them it is.
        let room = f32::from(body.size.height);
        if whole > room + 1. {
            let part = room / whole;
            let at = Bounds::new(point(p.right() - px(5.), body.top() + px(along * part)), size(px(3.), px((room * part).max(12.))));
            window.paint_quad(fill(at, theme.muted_foreground.opacity(0.45)).corner_radii(px(1.5)));
        }
    }

    pub(super) fn slicer_page(&self) -> Vec<Set<Self>> {
        let Some(o) = self.object else { return Vec::new() };
        let Some(s) = self.slicer_here(o.id as usize) else { return Vec::new() };
        let id = o.id as usize;
        let _ = s;
        let mut all = vec![named(Hue::Look, vec![
            call("sheet-slicer-look", "icons/palette.svg", phrase("Slicer Styles"), Self::drop_slicer_looks).short(phrase("Style")),
            call("sheet-slicer-how", "icons/settings-2.svg", phrase("Slicer Settings"), move |this: &mut Self, w, cx| {
                if let Some(o) = this.object {
                    this.open_form(Topic::at("slicer", o.id as usize), "sheet-slicer-how", w, cx);
                }
            })
            .short(phrase("Settings|sheet")),
        ])];
        let _ = id;
        all.extend(self.arrange(o));
        all
    }

    fn drop_slicer_looks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.object.and_then(|o| self.slicer_here(o.id as usize)) else { return };
        let (time, now) = (s.timeline.is_some(), s.look.style.clone());
        let Some(theme) = self.data.book().map(|b| b.wb().theme.clone()) else { return };
        let mut cells = vec![];
        for (family, words) in [("Light", phrase("Light")), ("Dark", phrase("Dark"))] {
            for n in 1..=6 {
                let key = format!("{}Style{family}{n}", if time { "TimeSlicer" } else { "Slicer" });
                let (accent, dark) = inks(&key, &theme);
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.dilate(px(-4.));
                    window.paint_quad(fill(b, gpui::white()).corner_radii(px(3.)).border_widths(px(1.)).border_color(accent));
                    let tall = (b.size.height - px(8.)) / 3.;
                    for i in 0..3 {
                        let at = Bounds::new(point(b.left() + px(4.), b.top() + px(4.) + tall * i as f32), size(b.size.width - px(8.), tall - px(2.)));
                        let ground = match (i == 1, dark) {
                            (true, true) => accent,
                            (true, false) => accent.opacity(0.42),
                            (_, true) => gpui::black().opacity(0.16),
                            _ => gpui::black().opacity(0.04),
                        };
                        window.paint_quad(fill(at, ground).corner_radii(px(1.5)));
                    }
                });
                cells.push(PickCell { key: key.into(), words: format!("{} {n}", t(words)).into(), face: Drawn::Draw(face) });
            }
        }
        self.drop("sheet-slicer-look", Card::Cells(Cells { cells, across: 6, size: (52., 46.), named: false, chosen: Some(now.into()), more: Vec::new() }), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{days_of, span_of, DateSystem, TimeLevel};

    #[test]
    fn a_span_of_time_has_its_days() {
        let sys = DateSystem::default();
        for level in [TimeLevel::Years, TimeLevel::Quarters, TimeLevel::Months, TimeLevel::Days] {
            let n = span_of(level, 45_100., sys);
            let (a, z) = days_of(level, n, sys);
            assert!(a <= 45_100. && z >= 45_100.);
            assert_eq!((span_of(level, a, sys), span_of(level, z, sys)), (n, n));
            assert_eq!(span_of(level, z + 1., sys), n + 1);
        }
    }
}
