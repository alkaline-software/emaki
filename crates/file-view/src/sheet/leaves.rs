//! Page Layout: the sheet on the leaves of paper it is printed on, side by side, each with its margins, what stands at its top and its foot written where it stands, and rulers whose ends are the margins.

use gridcraft_engine::cmd::print::{self, HfContext};
use gridcraft_engine::paper::{PageGrid, PAGE_GAP};
use gridcraft_model::{HfPage, SheetViewMode, Workbook};
use serde_json::json;

use super::panes::Zone;
use super::*;
use crate::i18n::phrase;
use crate::ribbon::{call, does, named, Hue, Set};

/// How thick a ruler is.
pub(super) const RULE: f32 = 16.;
/// The letters at a leaf's top and foot, where they say no size of their own.
const LETTERS: f32 = 10.;
const CM: f64 = 72. / 2.54;

/// The leaves of a sheet, in points of the grid: the paper is as much larger as the print is smaller.
pub(super) struct Leaves {
    grid: PageGrid,
    page: (f64, f64),
    /// Left, right, top, bottom, and the header's and the footer's.
    margins: [f64; 6],
    gap: f64,
    scale: f64,
    /// The lines of each leaf, across and down.
    bands: [Vec<(u32, u32)>; 2],
    /// How much farther on a leaf's lines stand than they do in the sheet.
    more: [Vec<f64>; 2],
}

impl Leaves {
    /// Farther than the grid goes, for the last leaf to be a whole one.
    fn of(wb: &Workbook, ix: usize, geo: &Geo) -> Option<Leaves> {
        let grid = PageGrid::build(&ruled(wb, ix), ix, geo.n.0 + 300, geo.n.1 + 60)?;
        let scale = grid.scale.clamp(0.1, 4.) as f64;
        let page = (grid.paper_pt.0 as f64 / scale, grid.paper_pt.1 as f64 / scale);
        let margins = grid.margins.map(|m| m * fit::DOT as f64);
        let gap = PAGE_GAP as f64 * 0.9;
        let keep = |bands: &[(u32, u32)], data: usize, n: u32| -> Vec<(u32, u32)> {
            bands.iter().enumerate().take_while(|(j, b)| *j <= data || b.1 < n).map(|(_, b)| (b.0, b.1.min(n.saturating_sub(1)))).filter(|b| b.0 <= b.1).collect()
        };
        let bands = [keep(&grid.col_bands, grid.data_cols.1, geo.n.1), keep(&grid.row_bands, grid.data_rows.1, geo.n.0)];
        let more = [true, false].map(|col| {
            let (side, lead) = if col { (page.0, margins[0]) } else { (page.1, margins[2]) };
            bands[Leaves::at(col)].iter().enumerate().map(|(j, b)| gap + j as f64 * (side + gap) + lead - geo.line(col, b.0) / geo.k).collect()
        });
        Some(Leaves { grid, page, margins, gap, scale, bands, more })
    }

    fn at(col: bool) -> usize {
        usize::from(!col)
    }

    pub(super) fn long(&self, col: bool) -> f64 {
        self.gap + self.bands[Self::at(col)].len() as f64 * (self.side(col) + self.gap)
    }

    fn side(&self, col: bool) -> f64 {
        if col { self.page.0 } else { self.page.1 }
    }

    /// Where a leaf begins.
    fn start(&self, col: bool, j: usize) -> f64 {
        self.gap + j as f64 * (self.side(col) + self.gap)
    }

    pub(super) fn band(&self, col: bool, line: u32) -> usize {
        let all = &self.bands[Self::at(col)];
        all.partition_point(|b| b.1 < line).min(all.len().saturating_sub(1))
    }

    pub(super) fn band_near(&self, col: bool, at: f64) -> usize {
        let j = ((at - self.gap / 2.) / (self.side(col) + self.gap)).floor().max(0.) as usize;
        j.min(self.bands[Self::at(col)].len().saturating_sub(1))
    }

    pub(super) fn lines(&self, col: bool, j: usize) -> (u32, u32) {
        self.bands[Self::at(col)].get(j).copied().unwrap_or_default()
    }

    pub(super) fn more(&self, col: bool, j: usize) -> f64 {
        self.more[Self::at(col)].get(j).copied().unwrap_or(0.)
    }

    pub(super) fn zones(&self, geo: &Geo, col: bool, at: f64, room: f64) -> Vec<Zone> {
        let bands = &self.bands[Self::at(col)];
        (0..bands.len())
            .filter_map(|j| {
                let off = at - self.more(col, j) * geo.k;
                let (from, to) = self.lines(col, j);
                let clip = ((geo.line(col, from) - off).max(0.), (geo.line(col, to + 1) - off).min(room));
                if clip.1 <= clip.0 {
                    return None;
                }
                let lines = geo.line_at(col, clip.0 + off).max(from)..(geo.line_at(col, clip.1 + off) + 1).min(to + 1);
                Some(Zone { lines, clip, off, still: false })
            })
            .collect()
    }

    /// A leaf in the room, from the first cell's corner.
    fn leaf(&self, geo: &Geo, at: (f64, f64), (i, j): (usize, usize)) -> [f64; 4] {
        [self.start(true, j) * geo.k - at.0, self.start(false, i) * geo.k - at.1, self.page.0 * geo.k, self.page.1 * geo.k]
    }
}

/// What stands at the top or the foot of a leaf, at its left, in its middle or at its right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct End {
    /// Down and across.
    pub leaf: (usize, usize),
    pub foot: bool,
    pub third: usize,
}

/// A margin at a ruler: across or down, and which of the two.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Margin {
    pub col: bool,
    pub last: bool,
    pub band: usize,
}

type Key = ((u64, u64, usize), u32);

/// What Page Layout keeps between two drawings.
#[derive(Default)]
pub(super) struct Paging {
    had: RefCell<Option<(Key, Option<Rc<Leaves>>)>>,
    /// What is written at the top or the foot of a leaf.
    pub writing: Option<crate::naming::Written<End>>,
    /// How what is written is set, by the codes the file has before it: the words have the look, and nobody has to see them.
    look: String,
    /// A margin dragged, in points of the paper.
    dragged: Option<(Margin, f64)>,
}

/// How much of a header is codes of how the rest is set, from its beginning: a face, a size, a color, bold and its like.
fn looks(words: &str) -> usize {
    let mut at = 0;
    while let Some(rest) = words[at..].strip_prefix('&') {
        let long = match rest.chars().next() {
            Some('"') => match rest[1..].find('"') { Some(end) => end + 2, None => break },
            Some('K') if rest.len() >= 7 && rest.as_bytes()[1..7].iter().all(|b| b.is_ascii_hexdigit() || matches!(b, b'+' | b'-')) => 7,
            Some('B' | 'I' | 'U' | 'E' | 'S' | 'X' | 'Y') => 1,
            Some(c) if c.is_ascii_digit() => rest.bytes().take(3).take_while(u8::is_ascii_digit).count(),
            _ => break,
        };
        at += 1 + long;
    }
    at
}

/// A workbook with the widths the window has, by which the paper is parted too.
pub(super) fn ruled(wb: &Workbook, ix: usize) -> Workbook {
    let mut wb = wb.clone();
    if let Some(sheet) = wb.sheets.get_mut(ix).map(Arc::make_mut) {
        sheet.default_col_width = fit::shown(sheet.default_col_width) / fit::DOT;
        for line in sheet.cols.values_mut() {
            line.size = line.size.map(|w| fit::shown(w) / fit::DOT);
        }
    }
    wb
}

impl SheetPane {
    /// Whether the sheet is seen on its leaves.
    pub(super) fn paging(&self) -> bool {
        self.data.book().is_some_and(|b| b.sheet().view == SheetViewMode::PageLayout)
    }

    pub(super) fn leaves(&self, geo: &Geo) -> Option<Rc<Leaves>> {
        let b = self.data.book().filter(|_| self.paging())?;
        let key = (self.data.key(), geo.n.0 ^ geo.n.1.rotate_left(16));
        if let Some((k, had)) = &*self.leaf.had.borrow() {
            if *k == key {
                return had.clone();
            }
        }
        let made = Leaves::of(b.wb(), b.ix(), geo).map(Rc::new);
        *self.leaf.had.borrow_mut() = Some((key, made.clone()));
        made
    }

    /// Whether the rulers show, and so have their room.
    pub(super) fn ruled(&self) -> bool {
        self.paging() && self.data.book().is_some_and(|b| b.sheet().show_ruler && b.sheet().show_headings)
    }

    /// A leaf's room for what stands at its top or foot, from the first cell's corner: a third of it.
    fn end_box(&self, geo: &Geo, l: &Leaves, e: End) -> [f64; 4] {
        let [x, y, w, h] = l.leaf(geo, self.at.get(), e.leaf);
        let m = l.margins.map(|m| m * geo.k);
        let wide = ((w - m[0] - m[1]) / 3.).max(12.);
        let tall = if e.foot { (m[3] - m[5]).max(LETTERS as f64 * 1.6 * geo.k) } else { (m[2] - m[4]).max(LETTERS as f64 * 1.6 * geo.k) };
        let top = if e.foot { y + h - m[5] - tall } else { y + m[4] };
        [x + m[0] + wide * e.third as f64, top, wide, tall]
    }

    /// What of the leaves is under a point that is on no cell.
    pub(super) fn end_at(&self, geo: &Geo, x: f64, y: f64) -> Option<End> {
        let l = self.leaves(geo)?;
        let at = self.at.get();
        let leaf = (l.band_near(false, (y + at.1) / geo.k), l.band_near(true, (x + at.0) / geo.k));
        if !l.grid.is_data_page(leaf.0, leaf.1) {
            return None;
        }
        [false, true].into_iter().flat_map(|foot| (0..3).map(move |third| End { leaf, foot, third })).find(|e| {
            let [a, b, w, h] = self.end_box(geo, &l, *e);
            x >= a && x < a + w && y >= b && y < b + h
        })
    }

    /// Which of a sheet's headers a leaf has: its first, those of even pages, or the one of all.
    fn kind_of(&self, l: &Leaves, leaf: (usize, usize)) -> HfPage {
        let Some(b) = self.data.book() else { return HfPage::Odd };
        let p = &b.sheet().print;
        let first = p.first_page.map_or(0, |n| (n as usize).saturating_sub(1));
        l.grid.page_number(leaf.0, leaf.1).map_or(HfPage::Odd, |(n, _)| p.hf_page(n == 1, n + first))
    }

    fn thirds_of(&self, l: &Leaves, e: End) -> [String; 3] {
        self.data.book().map(|b| print::split_header_footer(b.sheet().print.hf(self.kind_of(l, e.leaf), e.foot))).unwrap_or_default()
    }

    /// The sheet seen another way, with the first cell in sight where it was.
    pub(super) fn seen_as(&mut self, cmd: &str, cx: &mut Context<Self>) {
        let first = |me: &Self| {
            let geo = me.geo();
            [false, true].map(|col| geo.line_at(col, me.place_under(&geo, col, me.span(&geo, col).0 + 1.).0))
        };
        let [r, c] = first(self);
        self.run(cmd, json!({}), cx);
        self.table_w = None;
        let geo = self.geo();
        if self.paging() && (r, c) == (0, 0) {
            // With the leaf's own edge.
            self.at.set((0., 0.));
        } else {
            let at = self.at.get();
            let place = |col: bool, line: u32, at: f64| geo.line(col, line) - self.span(&geo, col).0 + at - self.off_of(&geo, col, line);
            self.scroll_to(place(true, c, at.0), place(false, r, at.1));
        }
        cx.notify();
    }

    // -- written where it stands

    /// To the header of the first page, in the view that has the pages, as Excel's own tool goes.
    pub(super) fn write_heads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.paging() {
            self.seen_as("view.pageLayout", cx);
        }
        self.at.set((0., 0.));
        self.write_end(End { leaf: (0, 0), foot: false, third: 1 }, window, cx);
    }

    pub(super) fn write_end(&mut self, e: End, window: &mut Window, cx: &mut Context<Self>) {
        self.end_done(false, window, cx);
        let geo = self.geo();
        let Some(l) = self.leaves(&geo) else { return };
        if self.data.book().is_some_and(|b| b.sheet().is_protected()) {
            return self.say(t("This sheet is protected."), cx);
        }
        let words = print::codes_to_fields(&self.thirds_of(&l, e)[e.third]);
        let (look, words) = words.split_at(looks(&words));
        self.leaf.look = look.into();
        let written = crate::naming::Written::lines(e, words, false, Self::end_over, window, cx);
        self.choose_object(None, cx);
        self.leaf.writing = Some(written);
        self.follow();
        self.pages.follow(tools::Tab::Here, Some(true));
        cx.notify();
    }

    fn end_over(&mut self, over: crate::naming::Over, window: &mut Window, cx: &mut Context<Self>) {
        self.end_done(over != crate::naming::Over::Left, window, cx);
    }

    /// What is written is the sheet's. With `back` the keyboard is the grid's again.
    pub(super) fn end_done(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(written) = self.leaf.writing.take() else { return };
        let e = written.of;
        self.follow();
        if back {
            window.focus(&self.focus_handle(cx), cx);
        }
        let geo = self.geo();
        let Some(l) = self.leaves(&geo) else { return cx.notify() };
        let words = written.typed(cx);
        let words = if words.is_empty() { words } else { format!("{}{words}", std::mem::take(&mut self.leaf.look)) };
        if words != print::codes_to_fields(&self.thirds_of(&l, e)[e.third]) {
            let page = self.kind_of(&l, e.leaf).id();
            let third = ["left", "center", "right"][e.third.min(2)];
            self.run("pageLayout.headerFooter", json!({"page": page, "part": if e.foot { "footer" } else { "header" }, "section": third, "text": words}), cx);
        }
        cx.notify();
    }

    /// A key while one is written. Whether it was taken.
    pub(super) fn end_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(e) = self.leaf.writing.as_ref().map(|w| w.of) else { return false };
        match k.key.as_str() {
            "escape" => self.end_done(true, window, cx),
            // From the left to the right, from the top to the foot.
            "tab" => {
                let at = usize::from(e.foot) * 3 + e.third;
                let to = (at + if k.modifiers.shift { 5 } else { 1 }) % 6;
                self.write_end(End { foot: to > 2, third: to % 3, ..e }, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn end_put(&mut self, field: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(crate::naming::Field::Many(f)) = self.leaf.writing.as_ref().map(|w| w.field.clone()) else { return };
        f.update(cx, |s, cx| {
            s.insert(field, window, cx);
            s.focus(window, cx);
        });
    }

    pub(super) fn end_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let p = &b.sheet().print;
        let turn = |id, icon, words, key: &'static str, on: bool| does(id, icon, words, "end-turn", json!({ "key": key, "on": !on })).lit(on);
        vec![
            named(Hue::Data, vec![
                call("sheet-end-page", "icons/number-123.svg", phrase("Page Number"), |this: &mut Self, w, cx| this.end_put("&[Page]", w, cx)),
                call("sheet-end-pages", "icons/files.svg", phrase("Number of Pages"), |this: &mut Self, w, cx| this.end_put("&[Pages]", w, cx)),
                call("sheet-end-date", "icons/calendar.svg", phrase("Current Date"), |this: &mut Self, w, cx| this.end_put("&[Date]", w, cx)),
                call("sheet-end-time", "icons/clock.svg", phrase("Current Time"), |this: &mut Self, w, cx| this.end_put("&[Time]", w, cx)),
                call("sheet-end-path", "icons/folder.svg", phrase("File Path"), |this: &mut Self, w, cx| this.end_put("&[Path]&[File]", w, cx)),
                call("sheet-end-file", "icons/file-text.svg", phrase("File Name"), |this: &mut Self, w, cx| this.end_put("&[File]", w, cx)),
                call("sheet-end-tab", "icons/insert-table.svg", phrase("Sheet Name"), |this: &mut Self, w, cx| this.end_put("&[Tab]", w, cx)),
            ]),
            named(Hue::Look, vec![
                turn("sheet-end-first", "icons/file.svg", phrase("Different First Page"), "differentFirst", p.different_first),
                turn("sheet-end-even", "icons/book-open.svg", phrase("Different Odd & Even Pages"), "differentOddEven", p.different_odd_even),
                turn("sheet-end-scale", "icons/zoom-in-area.svg", phrase("Scale with Document"), "scaleWithDoc", p.hf_scale_with_doc),
                turn("sheet-end-align", "icons/layout-align-left.svg", phrase("Align with Page Margins"), "alignWithMargins", p.hf_align_with_margins),
            ]),
            named(Hue::Plain, vec![call("sheet-end-done", "icons/check.svg", phrase("Done (Esc)"), |this: &mut Self, w, cx| this.end_done(true, w, cx)).short(phrase("Done"))]),
        ]
    }

    /// One of how the headers go. What is being written stays open.
    pub(super) fn end_turn(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        match key {
            "scaleWithDoc" | "alignWithMargins" => {
                self.mind();
                let Some(b) = self.data.book_mut() else { return };
                let ix = b.ix();
                b.change("Header & Footer", |wb| {
                    let Some(p) = wb.sheets.get_mut(ix).map(Arc::make_mut).map(|s| &mut s.print) else { return false };
                    *(if key == "scaleWithDoc" { &mut p.hf_scale_with_doc } else { &mut p.hf_align_with_margins }) = on;
                    true
                });
                self.after(cx);
            }
            key => {
                self.run("pageLayout.headerFooter", json!({ key: on }), cx);
            }
        }
    }

    /// What takes the presses and the keys while a header is written: it is painted where it is read (`paint_leaves`).
    pub(super) fn render_end(&self, geo: &Geo, cx: &mut Context<Self>) -> Option<AnyElement> {
        let written = self.leaf.writing.as_ref()?;
        let l = self.leaves(geo)?;
        let [x, y, w, h] = self.end_box(geo, &l, written.of).map(|v| px(v as f32));
        let words = px(self.letters_of(&l) * geo.k as f32);
        let layer = written.layer(Bounds::new(point(x, y), size(w, h)), words, words * 1.25, Self::end_over, cx);
        Some(div().absolute().left(px(geo.num_w)).top(px(geo.head_h)).right_0().bottom_0().overflow_hidden().child(layer).into_any_element())
    }

    /// How large the letters of a header are: with the sheet's print, or by themselves.
    fn letters_of(&self, l: &Leaves) -> f32 {
        let with = self.data.book().is_none_or(|b| b.sheet().print.hf_scale_with_doc);
        if with { LETTERS } else { LETTERS / l.scale as f32 }
    }

    // -- the drawing

    /// The desk and the leaves on it, under the cells.
    pub(super) fn paint_leaves(&self, b: Bounds<Pixels>, geo: &Geo, band: (f32, f32), theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(l), Some(book)) = (self.leaves(geo), self.data.book()) else { return };
        let room = Bounds::from_corners(b.origin + point(px(geo.num_w), px(geo.head_h)), b.bottom_right());
        window.paint_quad(fill(room, theme.background.blend(theme.foreground.opacity(0.07))));
        let at = self.at.get();
        let at = (at.0 - band.0 as f64, at.1 - band.1 as f64);
        let place = |[x, y, w, h]: [f64; 4]| Bounds::new(room.origin + point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32)));
        let now = gridcraft_core::Value::Number(gridcraft_core::date::serial_from_unix_ms(chrono::Local::now().naive_local().and_utc().timestamp_millis() as _));
        let short = crate::sys::sheet_region().map_or_else(|| "m/d/yyyy".to_string(), |r| r.short);
        let [date, time] = [short.as_str(), "h:mm AM/PM"].map(|code| gridcraft_engine::display::format(&now, code, book.wb()).text);
        let sheet = book.sheet();
        let family = crate::office_faces::family(&SharedString::from(book.wb().theme.minor_font.clone()), window).unwrap_or_else(|| theme.font_family.clone());
        let more = sheet.print.first_page.map_or(0, |n| (n as usize).saturating_sub(1));
        window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
            for i in 0..l.bands[1].len() {
                for j in 0..l.bands[0].len() {
                    let p = place(l.leaf(geo, at, (i, j)));
                    if !p.intersects(&room) {
                        continue;
                    }
                    let shadow = theme.foreground.opacity(0.16);
                    window.paint_quad(fill(p, theme.background).border_widths(px(1.)).border_color(shadow));
                    let Some((n, all)) = l.grid.page_number(i, j) else { continue };
                    let context = HfContext { page: n + more, pages: all, sheet: sheet.name.clone(), file: self.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), path: self.path.parent().map(|f| format!("{}/", f.display())).unwrap_or_default(), date: date.clone(), time: time.clone() };
                    let kind = self.kind_of(&l, (i, j));
                    for foot in [false, true] {
                        for (third, part) in print::expand_header_footer(sheet.print.hf(kind, foot), &context).iter().enumerate() {
                            let e = End { leaf: (i, j), foot, third };
                            // One being written has its fields by their names, on the lines it is read on.
                            let written = self.leaf.writing.as_ref().filter(|w| w.of == e);
                            let text = written.map_or_else(|| part.text.clone(), |w| w.typed(cx));
                            if written.is_none() && text.trim().is_empty() {
                                continue;
                            }
                            let [x, y, w, h] = self.end_box(geo, &l, e);
                            let own = place([x + band.0 as f64, y + band.1 as f64, w, h]);
                            let tall = px(self.letters_of(&l) * part.size.unwrap_or(LETTERS).clamp(4., 72.) / LETTERS * geo.k as f32);
                            let mut face = font(family.clone());
                            face.weight = if part.bold { FontWeight::BOLD } else { FontWeight::NORMAL };
                            face.style = if part.italic { FontStyle::Italic } else { FontStyle::Normal };
                            let lines: Vec<&str> = text.split('\n').collect();
                            if let Some(written) = written {
                                written.anew();
                                window.paint_quad(outline(own.dilate(px(1.)), theme.primary, gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(px(3.)));
                            }
                            let mut from = 0;
                            let each = tall * 1.25;
                            for (n, line) in lines.iter().enumerate() {
                                let run = TextRun { len: line.len(), font: face.clone(), color: theme.foreground, background_color: None, underline: None, strikethrough: None };
                                let set = window.text_system().shape_line(line.to_string().into(), tall, &[run], None);
                                let x = match third {
                                    0 => own.left(),
                                    1 => own.center().x - set.width() / 2.,
                                    _ => own.right() - set.width(),
                                };
                                let y = if foot { own.bottom() - each * (lines.len() - n) as f32 } else { own.top() + each * n as f32 };
                                let _ = set.paint(point(x, y), each, TextAlign::Left, None, window, cx);
                                if let Some(written) = written {
                                    written.put(crate::naming::Row::new(from, line, point(x, y), 0., each.into(), tall.into(), |i| set.x_for_index(i).into()));
                                }
                                from += line.len() + 1;
                            }
                            if let Some(written) = written {
                                written.paint(theme.foreground, window, cx);
                            }
                        }
                    }
                    if let (None, Hit::End(e)) = (self.grab, self.hit) {
                        if e.leaf == (i, j) && self.leaf.writing.as_ref().is_none_or(|w| w.of != e) {
                            window.paint_quad(fill(place(self.end_box(geo, &l, e)), theme.primary.opacity(0.09)).corner_radii(px(3.)));
                        }
                    }
                }
            }
        });
    }

    /// Over the cells: the leaves that are not printed are pale, and a margin dragged has its line.
    pub(super) fn paint_unprinted(&self, b: Bounds<Pixels>, geo: &Geo, band: (f32, f32), theme: &gpui_component::Theme, window: &mut Window) {
        let Some(l) = self.leaves(geo) else { return };
        let room = Bounds::from_corners(b.origin + point(px(geo.num_w), px(geo.head_h)), b.bottom_right());
        let at = self.at.get();
        let at = (at.0 - band.0 as f64, at.1 - band.1 as f64);
        window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
            for i in 0..l.bands[1].len() {
                for j in 0..l.bands[0].len() {
                    let [x, y, w, h] = l.leaf(geo, at, (i, j));
                    let p = Bounds::new(room.origin + point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32)));
                    if !l.grid.is_data_page(i, j) && p.intersects(&room) {
                        window.paint_quad(fill(p, theme.background.blend(theme.foreground.opacity(0.07)).opacity(0.6)));
                    }
                }
            }
            if let Some((m, v)) = self.leaf.dragged {
                let from = l.start(m.col, m.band);
                let v = v / l.scale;
                let at_ = if m.last { from + l.side(m.col) - v } else { from + v } * geo.k - if m.col { at.0 } else { at.1 };
                let line = if m.col { Bounds::new(point(room.left() + px(at_ as f32), room.top()), size(px(1.), room.size.height)) } else { Bounds::new(point(room.left(), room.top() + px(at_ as f32)), size(room.size.width, px(1.))) };
                window.paint_quad(fill(line, theme.primary));
            }
        });
    }

    /// The rulers over the names and beside the numbers: centimeters from each leaf's margin, white between the margins.
    pub(super) fn paint_rulers(&self, b: Bounds<Pixels>, geo: &Geo, band: (f32, f32), theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.leaves(geo).filter(|_| geo.rule > 0.) else { return };
        let at = self.at.get();
        let (ground, ink) = (theme.background.blend(theme.foreground.opacity(0.07)), theme.muted_foreground);
        window.paint_quad(fill(Bounds::new(b.origin, size(b.size.width, px(RULE))), ground));
        window.paint_quad(fill(Bounds::new(b.origin, size(px(RULE), b.size.height)), ground));
        for col in [true, false] {
            let (first, at) = if col { (b.left() + px(geo.num_w), at.0 - band.0 as f64) } else { (b.top() + px(geo.head_h), at.1 - band.1 as f64) };
            let end = if col { b.right() } else { b.bottom() };
            let clip = if col { Bounds::from_corners(point(first, b.top()), point(end, b.top() + px(RULE))) } else { Bounds::from_corners(point(b.left(), first), point(b.left() + px(RULE), end)) };
            let bar = |from: Pixels, to: Pixels, a: f32, z: f32| if col { Bounds::from_corners(point(from, b.top() + px(a)), point(to, b.top() + px(z))) } else { Bounds::from_corners(point(b.left() + px(a), from), point(b.left() + px(z), to)) };
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                for j in 0..l.bands[Leaves::at(col)].len() {
                    let place = |v: f64| first + px(((l.start(col, j) + v) * geo.k - at) as f32);
                    let (from, to) = (place(0.), place(l.side(col)));
                    if to < first || from > end {
                        continue;
                    }
                    let mut lead = if col { (l.margins[0], l.margins[1]) } else { (l.margins[2], l.margins[3]) };
                    if let Some((m, v)) = self.leaf.dragged.filter(|d| d.0.col == col) {
                        *(if m.last { &mut lead.1 } else { &mut lead.0 }) = v / l.scale;
                    }
                    window.paint_quad(fill(bar(from, to, 2., RULE - 2.), theme.foreground.opacity(0.1)));
                    let (a, z) = (lead.0, l.side(col) - lead.1);
                    window.paint_quad(fill(bar(place(a), place(z), 2., RULE - 2.), theme.background));
                    let step = CM / l.scale;
                    let near = step * geo.k;
                    let every = [1, 2, 5, 10, 20].into_iter().find(|n| near * *n as f64 > 22.).unwrap_or(50);
                    let mut n = ((from - place(a)) / px(near as f32)).ceil() as i32;
                    while place(a + n as f64 * step) < to {
                        let x = place(a + n as f64 * step);
                        if n % every != 0 {
                            window.paint_quad(fill(bar(x, x + px(1.), RULE / 2. - 1.5, RULE / 2. + 1.5), ink.opacity(0.7)));
                        } else if n != 0 {
                            let words = n.abs().to_string();
                            let run = TextRun { len: words.len(), font: font(theme.font_family.clone()), color: ink, background_color: None, underline: None, strikethrough: None };
                            let set = window.text_system().shape_line(words.into(), px(8.5), &[run], None);
                            let o = if col { point(x - set.width() / 2., b.top() + px((RULE - 11.) / 2.)) } else { point(b.left() + (px(RULE) - set.width()) / 2., x - px(5.5)) };
                            let _ = set.paint(o, px(11.), TextAlign::Left, None, window, cx);
                        }
                        n += 1;
                    }
                    for (last, v) in [(false, a), (true, z)] {
                        let lit = matches!((self.grab, self.hit), (None, Hit::Margin(m)) if m == Margin { col, last, band: j }) || self.leaf.dragged.is_some_and(|d| d.0 == Margin { col, last, band: j });
                        window.paint_quad(fill(bar(place(v) - px(1.), place(v) + px(1.), 1., RULE - 1.), if lit { theme.primary } else { ink.opacity(0.55) }));
                    }
                }
            });
        }
        window.paint_quad(fill(Bounds::new(b.origin, size(px(RULE), px(RULE))), ground));
    }

    /// The margin at a ruler a point is on, from the drawing's corner.
    pub(super) fn margin_at(&self, geo: &Geo, x: f32, y: f32) -> Option<Margin> {
        let l = self.leaves(geo).filter(|_| geo.rule > 0.)?;
        let col = if y < RULE && x > geo.num_w {
            true
        } else if x < RULE && y > geo.head_h {
            false
        } else {
            return None;
        };
        let at = self.at.get();
        let pos = if col { (x - geo.num_w) as f64 + at.0 } else { (y - geo.head_h) as f64 + at.1 } / geo.k;
        let band = l.band_near(col, pos);
        let within = pos - l.start(col, band);
        let lead = if col { (l.margins[0], l.margins[1]) } else { (l.margins[2], l.margins[3]) };
        let near = 4. / geo.k;
        [(false, lead.0), (true, l.side(col) - lead.1)].into_iter().find(|(_, v)| (within - v).abs() <= near).map(|(last, _)| Margin { col, last, band })
    }

    pub(super) fn margin_to(&mut self, m: Margin, p: Point<Pixels>) {
        let (geo, b) = (self.geo(), self.frame.get());
        let Some(l) = self.leaves(&geo) else { return };
        let at = self.at.get();
        let pos = if m.col { (f32::from(p.x - b.left()) - geo.num_w) as f64 + at.0 } else { (f32::from(p.y - b.top()) - geo.head_h) as f64 + at.1 } / geo.k;
        let within = (pos - l.start(m.col, m.band)) * l.scale;
        let side = l.side(m.col) * l.scale;
        let other = l.margins[match (m.col, m.last) { (true, true) => 0, (true, false) => 1, (false, true) => 2, (false, false) => 3 }] * l.scale;
        let v = if m.last { side - within } else { within };
        // To a tenth of a centimeter, with an inch left to print on.
        let tenth = CM / 10.;
        self.leaf.dragged = Some((m, ((v / tenth).round() * tenth).clamp(0., (side - other - 72.).max(0.))));
    }

    pub(super) fn margin_done(&mut self, cx: &mut Context<Self>) {
        let Some((m, v)) = self.leaf.dragged.take() else { return };
        let key = match (m.col, m.last) {
            (true, false) => "left",
            (true, true) => "right",
            (false, false) => "top",
            (false, true) => "bottom",
        };
        self.run("pageLayout.margins", json!({ key: v / 72. }), cx);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    /// A header is written over by its words, whose look stays before them.
    #[test]
    fn a_headers_look_is_no_part_of_its_words() {
        for (words, look) in [("&\"Calibri,Bold\"Northwind", "&\"Calibri,Bold\""), ("&\"-,Bold Italic\"&14&KFF0000Report", "&\"-,Bold Italic\"&14&KFF0000"), ("&B&I2026", "&B&I"), ("&[Page] of &[Pages]", ""), ("Plain", ""), ("&&Sons", ""), ("&\"open", "")] {
            assert_eq!(&words[..looks(words)], look, "{words}");
        }
    }

    /// Each leaf has its own lines and no other's, one after the other with nothing between, inside its margins; where a line stands on one is where it is found.
    #[test]
    fn every_line_is_on_one_leaf() {
        let mut wb = Workbook::new();
        let sheet = Arc::make_mut(&mut wb.sheets[0]);
        sheet.cells.set(gridcraft_core::CellRef::new(120, 14), gridcraft_model::Cell { value: gridcraft_core::Value::Number(1.), ..Default::default() });
        sheet.print.row_breaks = vec![10];
        for scale in [100, 60] {
            Arc::make_mut(&mut wb.sheets[0]).print.scale = scale;
            let ruled = ruled(&wb, 0);
            let s = &ruled.sheets[0];
            let k = 1.5;
            let n = (170, 26);
            let geo = Geo { rows: LineIndex::new(&s.rows, s.default_row_height * fit::DOT, n.0), cols: LineIndex::new(&s.cols, s.default_col_width * fit::DOT, n.1), filed: None, n, held: (0, 0), k, num_w: 40., head_h: 20., gut: (0., 0.), rule: 0. };
            let l = Leaves::of(&wb, 0, &geo).unwrap();
            for col in [true, false] {
                let bands = &l.bands[Leaves::at(col)];
                assert!(bands.len() > usize::from(scale == 100) && bands[0].0 == 0);
                assert!(bands.windows(2).all(|b| b[0].1 + 1 == b[1].0), "{bands:?}");
                let (lead, tail) = if col { (l.margins[0], l.margins[1]) } else { (l.margins[2], l.margins[3]) };
                for (j, b) in bands.iter().enumerate() {
                    let on = |line: u32| geo.line(col, line) / geo.k + l.more(col, j) - l.start(col, j);
                    assert!((on(b.0) - lead).abs() < 0.01 && on(b.1 + 1) <= l.side(col) - tail + 0.5, "{col} {j}: {} {}", on(b.0), on(b.1 + 1));
                    for line in b.0..=b.1 {
                        assert_eq!(l.band(col, line), j);
                        assert_eq!(l.band_near(col, on(line) + l.start(col, j) + 1.), j);
                    }
                }
                // What is in the room is what of the leaves it cuts, each line once.
                let zones = l.zones(&geo, col, 300., 700.);
                assert!(zones.iter().all(|z| z.clip.0 >= 0. && z.clip.1 <= 700. && !z.lines.is_empty()));
                assert!(zones.windows(2).all(|z| z[0].clip.1 <= z[1].clip.0 && z[0].lines.end <= z[1].lines.start));
            }
            assert_eq!(l.bands[1][0], (0, 9));
        }
    }

    /// A window parted in panes is in the file as it is here, with the first cell of each and the pane in hand, and freezing it ends that.
    #[test]
    fn a_window_stays_parted_in_the_file() {
        let mut s = gridcraft_engine::Session::default();
        s.new_workbook();
        s.execute("view.split", json!({"x": 3640, "y": 2540, "cell": "D8"})).unwrap();
        let wb = s.active().unwrap().wb.clone();
        let was = wb.sheets[0].split.unwrap();
        assert_eq!((was.x, was.y, was.cell.a1().as_str(), was.hand), (3640., 2540., "D8", (true, true)));
        let again = |wb: &Workbook| gridcraft_engine::io::open_bytes("x.xlsx", &gridcraft_engine::io::save_bytes(wb, "x.xlsx").unwrap()).unwrap().0;
        assert_eq!(again(&wb).sheets[0].split, Some(was));
        let mut left = (*wb).clone();
        let new = gridcraft_model::Split { x: 0., hand: (false, false), ..was };
        let sheet = Arc::make_mut(&mut left.sheets[0]);
        (sheet.split, sheet.show_ruler) = (Some(new), false);
        assert_eq!((again(&left).sheets[0].split, again(&left).sheets[0].show_ruler), (Some(new), false));
        s.execute("view.freezePanes", json!({"cell": "B2"})).unwrap();
        assert!(s.active().unwrap().wb.sheets[0].split.is_none());
        s.execute("view.split", json!({"y": 900})).unwrap();
        assert!(s.active().unwrap().wb.sheets[0].freeze.is_none());
    }
}
