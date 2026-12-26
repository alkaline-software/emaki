//! The outline beside the rows and over the columns: a bracket for each group with the button that shows or hides what is in it, and a button for each level.

use gridcraft_engine::outline::{self, OutlineGroup};
use gridcraft_model::LineInfo;
use serde_json::json;

use super::panes::Zone;
use super::*;

/// How wide a level is.
const STEP: f32 = 14.;
/// How large a button.
const SIDE: f32 = 11.;

/// What of the outline is pressed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Spot {
    /// Everything down to a level shows.
    Level { col: bool, n: u8 },
    /// A group, by its first line and its level: what is in it shows or hides.
    Group { col: bool, line: u32, level: u8, shut: bool },
}

/// The room of an outline with so many levels, and one more button than that.
pub(super) fn room(lines: &std::collections::BTreeMap<u32, LineInfo>) -> f32 {
    match outline::max_level(lines) {
        0 => 0.,
        n => (n as f32 + 1.) * STEP + 5.,
    }
}

impl SheetPane {
    pub(super) fn gutter_at(&self, p: Point<Pixels>) -> Option<Spot> {
        self.gutter.borrow().iter().find(|(b, _)| b.dilate(px(1.5)).contains(&p)).map(|s| s.1)
    }

    pub(super) fn gutter_press(&mut self, spot: Spot, cx: &mut Context<Self>) {
        match spot {
            Spot::Level { col, n } => self.run("data.showLevels", if col { json!({ "cols": n }) } else { json!({ "rows": n }) }, cx),
            Spot::Group { col, line, level, shut } => {
                let name = if col { gridcraft_core::col_to_letters(line) } else { (line + 1).to_string() };
                let mut with = json!({ "level": level });
                with[if col { "cols" } else { "rows" }] = json!(format!("{name}:{name}"));
                self.run(if shut { "data.showDetail" } else { "data.hideDetail" }, with, cx)
            }
        };
    }

    /// Beside the names and the numbers, in the room they leave (`Geo::gut`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_gutter(&self, b: Bounds<Pixels>, geo: &Geo, rows: &[Zone], cols: &[Zone], theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let mut spots = self.gutter.borrow_mut();
        spots.clear();
        let Some(book) = self.data.book().filter(|_| geo.gut != (geo.rule, geo.rule)) else { return };
        // It is after the rulers, and where a line stands is told from before them.
        let whole = b;
        let b = Bounds::from_corners(b.origin + point(px(geo.rule), px(geo.rule)), b.bottom_right());
        let s = book.sheet();
        let (ground, line, ink) = (theme.sidebar, theme.border, theme.muted_foreground);
        let (gw, gh) = (px(geo.gut.0 - geo.rule), px(geo.gut.1 - geo.rule));
        window.paint_quad(fill(Bounds::new(b.origin, size(b.size.width, gh)), ground));
        window.paint_quad(fill(Bounds::new(b.origin, size(gw, b.size.height)), ground));
        let pointer = window.mouse_position();
        let mut button = |at: Point<Pixels>, words: &str, spot: Spot, window: &mut Window, cx: &mut Context<Self>| {
            let box_ = Bounds::centered_at(at, size(px(SIDE), px(SIDE)));
            let over = box_.dilate(px(1.5)).contains(&pointer);
            window.paint_quad(fill(box_, if over { theme.primary.opacity(0.18) } else { theme.background }).corner_radii(px(2.5)).border_widths(px(1.)).border_color(if over { theme.primary } else { ink.opacity(0.55) }));
            let sign = if over { theme.primary } else { ink };
            match words {
                "-" | "+" => {
                    window.paint_quad(fill(Bounds::centered_at(at, size(px(5.), px(1.))), sign));
                    if words == "+" {
                        window.paint_quad(fill(Bounds::centered_at(at, size(px(1.), px(5.))), sign));
                    }
                }
                n => {
                    let run = TextRun { len: n.len(), font: font(theme.font_family.clone()), color: sign, background_color: None, underline: None, strikethrough: None };
                    let set = window.text_system().shape_line(n.to_string().into(), px(8.5), &[run], None);
                    let _ = set.paint(point(at.x - set.width() / 2., at.y - px(5.5)), px(11.), TextAlign::Left, None, window, cx);
                }
            }
            spots.push((box_, spot));
        };
        let bar = |from: Point<Pixels>, to: Point<Pixels>, window: &mut Window| window.paint_quad(fill(Bounds::from_corners(from, point(to.x.max(from.x + px(1.)), to.y.max(from.y + px(1.)))), ink.opacity(0.5)));
        let names = geo.head_h - geo.gut.1;
        for col in [false, true] {
            let (lines, after) = if col { (&s.cols, s.summary_right) } else { (&s.rows, s.summary_below) };
            let deep = outline::max_level(lines);
            if deep == 0 {
                continue;
            }
            // A button for each level, and one for all there is.
            for n in 0..=deep {
                let step = px(STEP * n as f32 + STEP / 2. + 2.);
                let at = if col { point(whole.left() + px(geo.num_w) - px(STEP / 2. + 3.), b.top() + step) } else { point(b.left() + step, b.top() + gh + px(names.max(16.) / 2.)) };
                button(at, &(n + 1).to_string(), Spot::Level { col, n: n + 1 }, window, cx);
            }
            let groups: Vec<OutlineGroup> = outline::groups_of(lines, after);
            let first = if col { whole.left() + px(geo.num_w) } else { whole.top() + px(geo.head_h) };
            for zone in if col { cols } else { rows } {
                let off = -zone.off as f32;
                let (from, upto) = (first + px(zone.clip.0 as f32), first + px(zone.clip.1 as f32));
                let clip = if col { Bounds::from_corners(point(from, b.top()), point(upto, b.top() + gh)) } else { Bounds::from_corners(point(b.left(), from), point(b.left() + gw, upto)) };
                if clip.size.width <= px(0.) || clip.size.height <= px(0.) {
                    continue;
                }
                let place = |l: u32| first + px((if col { geo.x(l) } else { geo.y(l) }) as f32 + off);
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    for g in &groups {
                        let across = px(STEP * (g.level as f32 - 1.) + STEP / 2. + 2.);
                        let mark = g.summary();
                        let (z0, z1) = (place(g.start), place(g.end + 1));
                        let middle = (place(mark) + place(mark + 1)) / 2.;
                        // A summary with no room of its own has no button.
                        let seen = place(mark + 1) > place(mark) && zone.lines.contains(&mark);
                        if !g.collapsed && z1 > z0 && (g.end < zone.lines.end || !zone.still) {
                            let (a, z) = if after { (z0 + px(4.), middle) } else { (middle, z1 - px(4.)) };
                            let end = if after { a } else { z };
                            if col {
                                bar(point(a, b.top() + across), point(z, b.top() + across), window);
                                bar(point(end, b.top() + across), point(end, b.top() + across + px(4.)), window);
                            } else {
                                bar(point(b.left() + across, a), point(b.left() + across, z), window);
                                bar(point(b.left() + across, end), point(b.left() + across + px(4.), end), window);
                            }
                        }
                        if seen {
                            let at = if col { point(middle, b.top() + across) } else { point(b.left() + across, middle) };
                            if clip.contains(&at) {
                                button(at, if g.collapsed { "+" } else { "-" }, Spot::Group { col, line: g.start, level: g.level, shut: g.collapsed }, window, cx);
                            }
                        }
                    }
                });
            }
        }
        if gh > px(0.) {
            window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + gh - px(1.)), size(b.size.width, px(1.))), line));
        }
        if gw > px(0.) {
            window.paint_quad(fill(Bounds::new(point(b.left() + gw - px(1.), b.top()), size(px(1.), b.size.height)), line));
        }
    }
}
