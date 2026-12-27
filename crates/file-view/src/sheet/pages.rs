//! Page Break Preview: where each page of the printed sheet ends, each to be dragged, and what is not printed under a shade. And the arrows from a formula to the cells it reads.

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_engine::cmd::print::{layout_sheet, PrintOptions};
use gridcraft_model::SheetViewMode;
use serde_json::json;

use super::*;
use crate::i18n::phrase;

/// The pages of a sheet as they are printed.
pub(super) struct Paged {
    area: RangeRef,
    rows: Vec<(u32, u32)>,
    cols: Vec<(u32, u32)>,
    pages: Vec<(usize, usize)>,
    /// The breaks that were set by hand.
    own: (Vec<u32>, Vec<u32>),
}

/// An end of a page: before a line, or an edge of all that is printed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Break {
    pub col: bool,
    /// The line the next page begins with, or the one after the last.
    pub line: u32,
    /// It is the first edge of the printed cells, or the last.
    pub edge: Option<bool>,
}

/// An arrow of a formula's: from the cells it reads to the cell, on one sheet.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Arrow {
    sheet: String,
    from: RangeRef,
    to: CellRef,
}

const BLUE: u32 = 0x2F6FDE;

/// A sheet's three ways, each with its command.
const WAYS: [(&str, &str, SheetViewMode, &str); 3] = [
    (phrase("Normal|view"), "view.normal", SheetViewMode::Normal, "icons/insert-table.svg"),
    (phrase("Page Break Preview"), "view.pageBreakPreview", SheetViewMode::PageBreakPreview, "icons/page-break.svg"),
    (phrase("Page Layout|view"), "view.pageLayout", SheetViewMode::PageLayout, "icons/page-layout.svg"),
];

impl SheetPane {
    pub(super) fn breaks_shown(&self) -> bool {
        self.data.book().is_some_and(|b| b.sheet().view == SheetViewMode::PageBreakPreview)
    }

    fn paged(&self) -> Option<Rc<Paged>> {
        let b = self.data.book().filter(|_| self.breaks_shown())?;
        let key = self.data.key();
        if let Some((k, had)) = &*self.paged.borrow() {
            if *k == key {
                return had.clone();
            }
        }
        let made = layout_sheet(&super::leaves::ruled(b.wb(), b.ix()), b.ix(), &PrintOptions::default(), None).map(|l| Rc::new(Paged { area: l.area, rows: l.row_bands, cols: l.col_bands, pages: l.pages, own: (b.sheet().print.row_breaks.clone(), b.sheet().print.col_breaks.clone()) }));
        *self.paged.borrow_mut() = Some((key, made.clone()));
        made
    }

    /// The end of a page near a point of the grid.
    pub(super) fn break_at(&self, geo: &Geo, gx: f64, gy: f64) -> Option<Break> {
        let p = self.paged()?;
        const NEAR: f64 = 4.;
        let inside_y = gy >= geo.y(p.area.start.row) - NEAR && gy <= geo.y(p.area.end.row + 1) + NEAR;
        let inside_x = gx >= geo.x(p.area.start.col) - NEAR && gx <= geo.x(p.area.end.col + 1) + NEAR;
        let near = |col: bool| {
            let (at, bands) = if col { (gx, &p.cols) } else { (gy, &p.rows) };
            let place = |l: u32| if col { geo.x(l) } else { geo.y(l) };
            let first = bands.first()?.0;
            let ends = std::iter::once((first, Some(true))).chain(bands.iter().enumerate().map(|(i, b)| (b.1 + 1, (i + 1 == bands.len()).then_some(false))));
            ends.map(|(line, edge)| (Break { col, line, edge }, (place(line) - at).abs())).filter(|x| x.1 <= NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
        };
        if inside_y {
            if let Some(b) = near(true) {
                return Some(b);
            }
        }
        if inside_x { near(false) } else { None }
    }

    /// A page's end let go before another line.
    pub(super) fn break_done(&mut self, b: Break, to: u32, cx: &mut Context<Self>) {
        let Some(p) = self.paged().filter(|_| to != b.line) else { return };
        let (first, last) = if b.col { (p.area.start.col, p.area.end.col) } else { (p.area.start.row, p.area.end.row) };
        let Some(book) = self.data.book() else { return };
        let ix = book.ix();
        // Drawn out past where the paper ends, the sheet is printed smaller until it fits.
        let mut scale = book.sheet().print.scale;
        if b.edge.is_none() && to > b.line && to <= last && book.sheet().print.fit_to.is_none() {
            let mut wb = book.wb().clone();
            while scale > 10 {
                let set = Arc::make_mut(&mut wb).sheet_mut(ix).map(|s| s.print.scale = scale);
                let fits = set.and_then(|_| layout_sheet(&wb, ix, &PrintOptions::default(), None)).is_some_and(|l| !(if b.col { &l.col_bands } else { &l.row_bands }).iter().any(|x| x.0 > first && x.0 < to && x.0 >= b.line));
                if fits {
                    break;
                }
                scale -= 1;
            }
        }
        self.mind();
        let area = p.area;
        let Some(book) = self.data.book_mut() else { return };
        book.change("Page Breaks", |wb| {
            let Some(pr) = wb.sheets.get_mut(ix).map(Arc::make_mut).map(|s| &mut s.print) else { return false };
            if let Some(start) = b.edge {
                let mut r = area;
                match (b.col, start) {
                    (true, true) => r.start.col = to.min(r.end.col),
                    (true, false) => r.end.col = to.saturating_sub(1).max(r.start.col),
                    (false, true) => r.start.row = to.min(r.end.row),
                    (false, false) => r.end.row = to.saturating_sub(1).max(r.start.row),
                }
                pr.print_area = Some(r);
                return true;
            }
            pr.scale = scale;
            let list = if b.col { &mut pr.col_breaks } else { &mut pr.row_breaks };
            list.retain(|l| *l != b.line);
            // Off the printed cells there is no break.
            if to > first && to <= last && !list.contains(&to) {
                list.push(to);
                list.sort_unstable();
            }
            true
        });
        self.after(cx);
    }

    /// Over the cells of one of the grid's parts, whose first cell is at `o`.
    pub(super) fn paint_breaks(&self, o: Point<Pixels>, clip: Bounds<Pixels>, geo: &Geo, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.paged() else { return };
        let (x, y) = (|c: u32| o.x + px(geo.x(c) as f32), |r: u32| o.y + px(geo.y(r) as f32));
        let all = Bounds::from_corners(point(x(p.area.start.col), y(p.area.start.row)), point(x(p.area.end.col + 1), y(p.area.end.row + 1)));
        let shade = theme.foreground.opacity(0.13);
        for part in [
            Bounds::from_corners(clip.origin, point(clip.right(), all.top())),
            Bounds::from_corners(point(clip.left(), all.bottom()), clip.bottom_right()),
            Bounds::from_corners(point(clip.left(), all.top()), point(all.left(), all.bottom())),
            Bounds::from_corners(point(all.right(), all.top()), point(clip.right(), all.bottom())),
        ] {
            let part = part.intersect(&clip);
            if part.size.width > px(0.) && part.size.height > px(0.) {
                window.paint_quad(fill(part, shade));
            }
        }
        let blue: Hsla = gpui::rgb(BLUE).into();
        for (n, (r, c)) in p.pages.iter().enumerate() {
            let (Some(r), Some(c)) = (p.rows.get(*r), p.cols.get(*c)) else { continue };
            let page = Bounds::from_corners(point(x(c.0), y(r.0)), point(x(c.1 + 1), y(r.1 + 1)));
            if !page.intersects(&clip) {
                continue;
            }
            let words = tf("Page {n}", &[("n", &(n + 1))]);
            let tall = (f32::from(page.size.height) * 0.3).min(f32::from(page.size.width) / 6.).clamp(10., 64.);
            let run = TextRun { len: words.len(), font: font(theme.font_family.clone()), color: theme.foreground.opacity(0.13), background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(words.into(), px(tall), &[run], None);
            let at = page.center();
            let _ = line.paint(point(at.x - line.width() / 2., at.y - px(tall * 0.62)), px(tall * 1.25), TextAlign::Left, None, window, cx);
        }
        let stroke = |a: Point<Pixels>, z: Point<Pixels>, dashed: bool, window: &mut Window| {
            let mut path = PathBuilder::stroke(px(2.));
            if dashed {
                path = path.dash_array(&[px(6.), px(4.)]);
            }
            path.move_to(a);
            path.line_to(z);
            if let Ok(path) = path.build() {
                window.paint_path(path, blue);
            }
        };
        for (i, (start, _)) in p.cols.iter().enumerate().skip(1) {
            let _ = i;
            stroke(point(x(*start), all.top()), point(x(*start), all.bottom()), !p.own.1.contains(start), window);
        }
        for (start, _) in p.rows.iter().skip(1) {
            stroke(point(all.left(), y(*start)), point(all.right(), y(*start)), !p.own.0.contains(start), window);
        }
        window.paint_quad(outline(all, blue, gpui::BorderStyle::Solid).border_widths(px(2.)));
        if let Some(Grab::Break { it, to: Some(to) }) = self.grab {
            let ground = blue.opacity(0.55);
            let at = if it.col { Bounds::from_corners(point(x(to) - px(2.), clip.top()), point(x(to) + px(2.), clip.bottom())) } else { Bounds::from_corners(point(clip.left(), y(to) - px(2.)), point(clip.right(), y(to) + px(2.))) };
            window.paint_quad(fill(at, ground));
        }
    }

    // -- what a formula reads, and what reads a cell

    /// Arrows to the chosen cell from the cells it reads, or from it to those that read it: a way farther at each press.
    pub(super) fn trace(&mut self, reads: bool, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let (here, ix) = (b.sheet().name.clone(), b.ix());
        // The cells the arrows have come to so far.
        let mut at = vec![self.at_now()];
        let mut seen = at.clone();
        let mut new: Vec<Arrow> = vec![];
        let mut far = 0;
        while let Some(c) = at.pop() {
            let mut found: Vec<Arrow> = vec![];
            if reads {
                for a in b.doc().calc.graph.precedents_of((ix, c)) {
                    if a.sheet == ix { found.push(Arrow { sheet: here.clone(), from: a.range, to: c }) } else { far += 1 }
                }
            } else {
                let mut deps = vec![];
                b.doc().calc.graph.dependents(ix, c, &mut deps);
                for (s, d) in deps {
                    if s == ix {
                        let from = b.doc().calc.graph.precedents_of((ix, d)).iter().find(|a| a.sheet == ix && a.range.contains(c)).map_or(RangeRef::cell(c), |a| a.range);
                        found.push(Arrow { sheet: here.clone(), from, to: d });
                    } else {
                        far += 1;
                    }
                }
            }
            for a in found {
                if self.arrows.contains(&a) {
                    let next: Vec<CellRef> = if reads { a.from.iter().take(200).collect() } else { vec![a.to] };
                    for n in next {
                        if !seen.contains(&n) && seen.len() < 2_000 {
                            seen.push(n);
                            at.push(n);
                        }
                    }
                } else if !new.contains(&a) && new.len() < 500 {
                    new.push(a);
                }
            }
        }
        if new.is_empty() {
            let words = if far > 0 { t("The other cells are on another sheet.") } else if reads { t("This cell reads no other.") } else { t("No other cell reads this one.") };
            if self.arrows.is_empty() || far > 0 {
                self.tell(words, cx);
            }
            return;
        }
        self.arrows.extend(new);
        cx.notify();
    }

    pub(super) fn paint_arrows(&self, o: Point<Pixels>, clip: Bounds<Pixels>, geo: &Geo, window: &mut Window) {
        let Some(b) = self.data.book().filter(|_| !self.arrows.is_empty()) else { return };
        let s = b.sheet();
        let n = geo.n;
        let middle = |c: CellRef| point(o.x + px(((geo.x(c.col) + geo.x((c.col + 1).min(n.1))) / 2.) as f32), o.y + px(((geo.y(c.row) + geo.y((c.row + 1).min(n.0))) / 2.) as f32));
        let _ = clip;
        for a in self.arrows.iter().filter(|a| a.sheet == s.name) {
            let wrong = s.value(a.from.start).as_error().is_some();
            let ink: Hsla = gpui::rgb(if wrong { 0xD13B2F } else { BLUE }).into();
            if !a.from.is_single() {
                let r = Bounds::from_corners(point(o.x + px(geo.x(a.from.start.col) as f32), o.y + px(geo.y(a.from.start.row) as f32)), point(o.x + px(geo.x((a.from.end.col + 1).min(n.1)) as f32), o.y + px(geo.y((a.from.end.row + 1).min(n.0)) as f32)));
                window.paint_quad(outline(r, ink, gpui::BorderStyle::Solid).border_widths(px(1.)));
            }
            let (from, to) = (middle(a.from.start), middle(a.to));
            window.paint_quad(fill(Bounds::centered_at(from, size(px(6.), px(6.))), ink).corner_radii(px(3.)));
            let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
            let long = dx.hypot(dy);
            if long < 2. {
                continue;
            }
            let (ux, uy) = (dx / long, dy / long);
            let neck = point(to.x - px(ux * 9.), to.y - px(uy * 9.));
            let mut path = PathBuilder::stroke(px(1.25));
            path.move_to(from);
            path.line_to(neck);
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            let mut head = PathBuilder::fill();
            head.move_to(to);
            head.line_to(point(neck.x - px(uy * 4.), neck.y + px(ux * 4.)));
            head.line_to(point(neck.x + px(uy * 4.), neck.y - px(ux * 4.)));
            head.close();
            if let Ok(path) = head.build() {
                window.paint_path(path, ink);
            }
        }
    }

    /// The ways a workbook's sheet is seen, for the foot.
    pub(crate) fn foot_ways(&self) -> Vec<crate::viewer::Press> {
        let Some(now) = self.data.book().map(|b| b.sheet().view) else { return Vec::new() };
        WAYS.map(|(words, id, of, icon)| crate::viewer::Press { id, icon, words, on: now == of }).to_vec()
    }

    /// How the sheet is seen: as cells, or by its pages.
    pub(super) fn views(&self) -> Vec<crate::menu::Entry> {
        use crate::menu::Entry;
        let kept = self.data.book().map(|b| gridcraft_xlsx::asides::views(b.wb())).unwrap_or_default();
        let now = self.data.book().map(|b| b.sheet().view).unwrap_or_default();
        let ruler = self.data.book().is_some_and(|b| b.sheet().show_ruler);
        WAYS.into_iter().map(|(words, cmd, mode, icon)| crate::ribbon::row_on(cmd, json!({}), icon, t(words), now == mode))
            .chain((now == SheetViewMode::PageLayout).then(|| crate::ribbon::row_on("view.ruler", json!({ "on": !ruler }), "icons/ruler-2.svg", t(phrase("Ruler")), ruler)))
            .chain(std::iter::once(Entry::Rule))
            .chain(kept.into_iter().map(|n| Entry::choice(format!("view {n}"), "icons/eye.svg", n)))
            .chain(std::iter::once(super::more::one("card:views", "icons/list-details.svg", phrase("Custom Views…"))))
            .collect()
    }
}
