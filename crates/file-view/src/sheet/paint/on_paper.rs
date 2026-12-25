//! A workbook on paper: its pages as the engine cuts them
//! (`gridcraft_engine::cmd::print`: the paper, the breaks, the rows and
//! columns said again on each page, the headers and footers), and on each
//! page the cells as the grid shows them, by the same looks and the same
//! rules of what fits, drawn as real text and lines. A table that is a text
//! is a workbook of its words here.

use std::cell::RefCell;

use gridcraft_engine::cmd::print::{self, HfContext, PrintOptions, SheetLayout};
use gridcraft_core::{MAX_COLS, MAX_ROWS};
use gridcraft_model::{LineIndex, LineInfo, Orientation, PrintSettings, Workbook};
use serde::{Deserialize, Serialize};

use super::*;
use crate::export::paper::{self, Faces, Ink, Leaf, Letters, Paper};
use crate::sheet::data::BookData;
use crate::sheet::fit;

/// How a workbook is put on paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct How {
    /// `sheet`, `all` or `chosen`.
    pub which: String,
    pub paper: String,
    pub landscape: bool,
    /// `small`, `normal` or `large`; empty, the sheet's own.
    pub margins: String,
    /// `width`, `page`, or empty for the sheet's own size.
    pub fit: String,
    pub lines: bool,
    pub heads: bool,
    /// The page's number at its foot, where the sheet has no foot of its own.
    pub numbers: bool,
}

impl Default for How {
    fn default() -> Self {
        How { which: "sheet".into(), paper: String::new(), landscape: false, margins: String::new(), fit: String::new(), lines: false, heads: false, numbers: false }
    }
}

impl How {
    /// As a sheet's own page setup has it.
    pub fn of(p: &PrintSettings, region: &str) -> How {
        let paper = p.paper.trim().to_ascii_lowercase();
        let known = file_core::export::PAPERS.iter().any(|k| k.0 == paper);
        How {
            paper: if known { paper } else { region.into() },
            landscape: p.orientation == Orientation::Landscape,
            fit: match p.fit_to {
                Some((1, 1)) => "page".into(),
                Some((1, _)) => "width".into(),
                _ => String::new(),
            },
            lines: p.gridlines,
            heads: p.headings,
            ..How::default()
        }
    }

    /// For another sheet than the one that shows: as its own setup has it, but
    /// for what was chosen otherwise than the sheet that shows has it.
    fn over(&self, shown: &How, own: How) -> How {
        let changed = |a: &String, b: &String, own: String| if a != b { a.clone() } else { own };
        let turned = |a: bool, b: bool, own: bool| if a != b { a } else { own };
        How {
            which: self.which.clone(),
            paper: changed(&self.paper, &shown.paper, own.paper),
            landscape: turned(self.landscape, shown.landscape, own.landscape),
            margins: changed(&self.margins, &shown.margins, own.margins),
            fit: changed(&self.fit, &shown.fit, own.fit),
            lines: turned(self.lines, shown.lines, own.lines),
            heads: turned(self.heads, shown.heads, own.heads),
            numbers: turned(self.numbers, shown.numbers, own.numbers),
        }
    }

    fn put_in(&self, p: &mut PrintSettings) {
        if self.paper != p.paper.trim().to_ascii_lowercase() {
            p.paper = self.paper.clone();
        }
        p.orientation = if self.landscape { Orientation::Landscape } else { Orientation::Portrait };
        match self.fit.as_str() {
            "width" if p.fit_to.is_none_or(|(w, _)| w != 1) || p.fit_to == Some((1, 1)) => p.fit_to = Some((1, 0)),
            "page" => p.fit_to = Some((1, 1)),
            "" if matches!(p.fit_to, Some((1, _))) => p.fit_to = None,
            _ => {}
        }
        let inch = |v: f32| [v, v, v, v, v / 2., v / 2.];
        match self.margins.as_str() {
            "small" => p.margins = inch(0.4),
            "normal" => p.margins = inch(0.75),
            "large" => p.margins = inch(1.2),
            _ => {}
        }
        (p.gridlines, p.headings) = (self.lines, self.heads);
        if self.numbers && [&p.footer, &p.header].iter().all(|s| s.is_empty()) {
            p.footer = "&C&P".into();
        }
    }
}

/// The most rows of a table put on paper: what the most pages hold.
const TABLE_ROWS: usize = 120_000;

/// A table that is a text as the grid shows it, taken from its pane.
pub(crate) struct Shown {
    pub table: file_core::table::Table,
    pub head: u32,
    pub kinds: Vec<Kind>,
    pub cols: std::collections::BTreeMap<u32, LineInfo>,
    /// The rows let through, where some are not.
    pub only: Option<Arc<Vec<u32>>>,
}

impl Shown {
    pub fn of(d: &crate::sheet::data::TextData, typed: Option<((u32, u32), String)>) -> Shown {
        let mut table = d.table.clone();
        if let Some(((r, c), words)) = typed {
            d.write_in(&mut table, vec![(r, c, words)]);
        }
        Shown { table, head: d.head, kinds: d.kinds.clone(), cols: d.cols.clone(), only: d.shown.clone() }
    }

    /// The rows of the table that show, in order.
    pub fn rows(&self) -> Vec<u32> {
        self.only.as_ref().map_or_else(|| (0..self.table.rows() as u32).collect(), |only| only.to_vec())
    }
}

/// A table that is a text as a workbook of its words, as the grid shows it:
/// the rows let through, each column as wide, its names on every page.
pub(crate) fn of_table(d: &Shown) -> Workbook {
    use gridcraft_core::Value;
    use gridcraft_model::{Alignment, BorderLine, BorderStyle, Cell, Font, Style};
    let mut wb = Workbook::new();
    let own = |bold: bool| Font { name: crate::export::sans(), size: 9., bold, ..Default::default() };
    let align = |right: bool| Alignment { h: if right { HAlign::Right } else { HAlign::Left }, v: VAlign::Center, ..Default::default() };
    let mut borders = gridcraft_model::Borders::default();
    borders.bottom = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0xB0, 0xB0, 0xB0) };
    let cols = d.table.cols();
    let looks: Vec<[gridcraft_model::style::StyleId; 2]> = (0..cols)
        .map(|c| {
            let right = d.kinds.get(c) == Some(&Kind::Number);
            [false, true].map(|head| wb.styles.intern(Style { font: own(head), align: align(right), borders: if head { borders.clone() } else { Default::default() }, ..Default::default() }))
        })
        .collect();
    let Some(sheet) = wb.sheet_mut(0) else { return wb };
    for (r, row) in d.rows().into_iter().take(TABLE_ROWS).enumerate() {
        let (r, row) = (r as u32, row as usize);
        for (c, look) in looks.iter().enumerate() {
            let text = d.table.cell(row, c);
            let line = text.split(['\n', '\r']).next().unwrap_or("");
            if !line.is_empty() || r < d.head {
                let said = if line.len() < text.len() { format!("{line}…") } else { line.to_string() };
                sheet.set_cell(CellRef::new(r, c as u32), Cell { value: Value::text(&*said), style: look[usize::from(r < d.head)], ..Default::default() });
            }
        }
    }
    for c in 0..cols as u32 {
        let wide = d.cols.get(&c).and_then(|i| i.size).unwrap_or(crate::sheet::data::COL_PT);
        sheet.cols.insert(c, LineInfo { size: Some(fit::kept(wide)), custom: true, ..Default::default() });
    }
    sheet.default_row_height = 22.;
    sheet.print.title_rows = (d.head > 0).then(|| (0, d.head - 1));
    wb
}

/// Grid measures, 96 to the inch, in points.
const DOT: f32 = fit::DOT;

struct Sheets<'a> {
    data: Data,
    theme: &'a gpui_component::Theme,
    faces: &'a RefCell<Faces>,
    /// The columns as they are shown, and as the file gives them.
    shown: LineIndex,
    filed: LineIndex,
    rows: LineIndex,
    shots: RefCell<std::collections::HashMap<u32, Option<paper::Shot>>>,
}

/// A run of rows and columns on a page: where its corner is, and how many
/// points a point of the grid is.
struct Block {
    rows: std::ops::RangeInclusive<u32>,
    cols: std::ops::RangeInclusive<u32>,
    at: (f32, f32),
    k: f32,
}

fn ink_of(c: Hsla) -> Ink {
    let c = Rgba::from(c);
    [c.r, c.g, c.b].map(|v| (v * 255.).round().clamp(0., 255.) as u8)
}

/// A page's colors: the light appearance on white.
fn on_white() -> gpui_component::Theme {
    let mut theme = gpui_component::Theme::default();
    theme.mode = gpui_component::ThemeMode::Light;
    theme.background = gpui::white();
    theme.foreground = gpui::black();
    theme.muted_foreground = rgb([0x77, 0x74, 0x6B]);
    theme.border = rgb([0xDF, 0xDF, 0xDC]);
    theme.link = rgb([0x05, 0x63, 0xC1]);
    theme.primary = rgb([0x2B, 0x7C, 0xD3]);
    theme
}

/// The workbook's pages as a PDF. `go_on` is asked before each page, with how
/// far along it is, and ends the work where it says so.
pub(crate) fn pdf(wb: &Workbook, how: &How, chosen: Option<RangeRef>, title: &str, path: &Path, go_on: &dyn Fn(usize, usize) -> bool) -> Result<Vec<u8>, String> {
    let theme = on_white();
    let mut ruled = wb.clone();
    let region = file_core::export::paper_of_locale(&crate::sys::locale());
    let shown = wb.sheet(wb.active_sheet).map(|s| How::of(&s.print, region)).unwrap_or_default();
    for (n, sheet) in ruled.sheets.iter_mut().enumerate() {
        let sheet = Arc::make_mut(sheet);
        // The columns as wide as the grid has them, by which its words were
        // broken and its numbers rounded.
        sheet.default_col_width = fit::shown(sheet.default_col_width) / DOT;
        for line in sheet.cols.values_mut() {
            line.size = line.size.map(|w| fit::shown(w) / DOT);
        }
        if n == wb.active_sheet { how.clone() } else { how.over(&shown, How::of(&sheet.print, region)) }.put_in(&mut sheet.print);
    }
    let faces = RefCell::new(Faces::default());
    let laid = |ruled: &Workbook, which: usize| {
        let mut own = wb.clone();
        own.active_sheet = which;
        let mut book = BookData::new(gridcraft_engine::DocState::new(own, None, String::new()));
        book.turn = 1;
        let (sheet, filed) = (&ruled.sheets[which], &wb.sheets[which]);
        Sheets {
            data: Data::Book(Box::new(book)),
            theme: &theme,
            faces: &faces,
            shown: LineIndex::new(&sheet.cols, sheet.default_col_width, MAX_COLS),
            filed: LineIndex::new(&filed.cols, filed.default_col_width, MAX_COLS),
            rows: LineIndex::new(&sheet.rows, sheet.default_row_height, MAX_ROWS),
            shots: Default::default(),
        }
    };
    if how.which != "chosen" {
        for which in (0..ruled.sheets.len()).filter(|i| how.which == "all" || *i == ruled.active_sheet) {
            if ruled.sheets[which].print.print_area.is_some() {
                continue;
            }
            let Some(own) = print::print_range(&ruled.sheets[which]) else { continue };
            let last = laid(&ruled, which).reach(own);
            if last > own.end.col {
                let sheet = Arc::make_mut(&mut ruled.sheets[which]);
                sheet.print.print_area = Some(RangeRef::new(own.start, CellRef::new(own.end.row, last)));
            }
        }
    }
    let options = PrintOptions { all_sheets: how.which == "all", range: chosen.filter(|_| how.which == "chosen"), fit_to_page: None };
    let layouts = print::layouts(&ruled, &options);
    let all: usize = layouts.iter().map(|l| l.pages.len()).sum();
    let mut out = Paper::new(title);
    // The day and the hour here: the engine's own are Greenwich's.
    let now = gridcraft_core::Value::Number(gridcraft_core::date::serial_from_unix_ms(chrono::Local::now().naive_local().and_utc().timestamp_millis() as _));
    let short = crate::sys::sheet_region().map_or_else(|| "m/d/yyyy".to_string(), |r| r.short);
    let [date, time] = [short.as_str(), "h:mm AM/PM"].map(|code| gridcraft_engine::display::format(&now, code, wb).text);
    let mut n = 0;
    for lay in &layouts {
        let Some(sheet) = ruled.sheet(lay.sheet) else { continue };
        let on = laid(&ruled, lay.sheet);
        for (first, page) in lay.pages.iter().enumerate() {
            if !go_on(n, all) {
                return Err(String::new());
            }
            n += 1;
            let context = HfContext { page: n, pages: all, sheet: sheet.name.clone(), file: title.into(), path: path.to_string_lossy().into(), date: date.clone(), time: time.clone() };
            out.page((lay.page_w, lay.page_h), |leaf| on.page(leaf, lay, *page, first == 0, &context));
        }
    }
    if n == 0 {
        return Err(crate::i18n::t("There is nothing in it to export.").into());
    }
    out.done()
}

impl Sheets<'_> {
    fn book(&self) -> &BookData {
        self.data.book().expect("a workbook is what is put on paper")
    }

    fn x(&self, c: u32) -> f32 {
        self.shown.start(c) as f32 * DOT
    }

    fn y(&self, r: u32) -> f32 {
        self.rows.start(r) as f32 * DOT
    }

    /// The last column that words reach: a long title in the last column goes
    /// on over the empty ones after it, and is on paper as it is there.
    fn reach(&self, own: RangeRef) -> u32 {
        let sheet = self.book().sheet();
        let mut last = own.end.col;
        for r in own.start.row..=own.end.row {
            // Whatever stands well inside is a table's, and reaches nothing.
            let Some(c) = (own.start.col..=own.end.col).rev().take(12).find(|c| self.data.is_filled(r, *c)) else { continue };
            if sheet.merges.iter().any(|m| m.contains(CellRef::new(r, c))) {
                continue;
            }
            let look = SheetPane::look_of(&self.data, r, c, self.theme);
            if !look.over || look.wrap || look.turn != 0 || look.text.is_empty() || look.text.contains('\n') {
                continue;
            }
            let need = self.set(&look, 1.).wide - (self.x(own.end.col + 1) - self.x(c) - fit::SIDES - look.indent);
            if need > 0. {
                last = last.max(self.beside(r, c, self.set(&look, 1.).wide - (self.x(c + 1) - self.x(c) - fit::SIDES - look.indent), look.side).1);
            }
        }
        last
    }

    fn page(&self, leaf: &mut Leaf, lay: &SheetLayout, (ri, ci): (usize, usize), first: bool, context: &HfContext) {
        let (Some(rows), Some(cols)) = (lay.row_bands.get(ri).copied(), lay.col_bands.get(ci).copied()) else { return };
        // The rows and columns said again on every page, then the page's own.
        let runs = |again: Option<(u32, u32)>, own: (u32, u32)| again.filter(|t| t.0 < own.0).map(|t| (t.0, t.1.min(own.0 - 1))).into_iter().chain([own]).collect::<Vec<_>>();
        let (down, across) = (runs(lay.title_rows, rows), runs(lay.title_cols, cols));
        let k = lay.scale;
        let wide = |s: &(u32, u32)| (self.x(s.1 + 1) - self.x(s.0)) * k;
        let tall = |s: &(u32, u32)| (self.y(s.1 + 1) - self.y(s.0)) * k;
        let (head_w, head_h) = (lay.heading_w * DOT * k, lay.heading_h * DOT * k);
        let [left, right, top, foot, over, under] = lay.margins;
        let (room_w, room_h) = (lay.page_w - left - right, lay.page_h - top - foot);
        let (whole_w, whole_h) = (head_w + across.iter().map(wide).sum::<f32>(), head_h + down.iter().map(tall).sum::<f32>());
        let x0 = left + if lay.settings.center_h { ((room_w - whole_w) / 2.).max(0.) } else { 0. };
        let y0 = top + if lay.settings.center_v { ((room_h - whole_h) / 2.).max(0.) } else { 0. };
        let mut y = y0 + head_h;
        for (i, r) in down.iter().enumerate() {
            let mut x = x0 + head_w;
            for (j, c) in across.iter().enumerate() {
                let block = Block { rows: r.0..=r.1, cols: c.0..=c.1, at: (x, y), k };
                let place = [x, y, wide(c), tall(r)];
                leaf.cut([place[0] - 1., place[1] - 1., place[2] + 2., place[3] + 2.], |leaf| {
                    self.cells(leaf, &block, lay.settings.gridlines);
                    if i + 1 == down.len() && j + 1 == across.len() {
                        self.objects(leaf, &block);
                    }
                });
                if lay.settings.headings {
                    if i == 0 {
                        for c in block.cols.clone() {
                            self.head(leaf, [x + (self.x(c) - self.x(*block.cols.start())) * k, y0, (self.x(c + 1) - self.x(c)) * k, head_h], &gridcraft_core::col_to_letters(c), k);
                        }
                    }
                    if j == 0 {
                        for r in block.rows.clone() {
                            self.head(leaf, [x0, y + (self.y(r) - self.y(*block.rows.start())) * k, head_w, (self.y(r + 1) - self.y(r)) * k], &(r + 1).to_string(), k);
                        }
                    }
                }
                x += wide(c);
            }
            y += tall(r);
        }
        if lay.settings.headings {
            self.head(leaf, [x0, y0, head_w, head_h], "", k);
        }
        let which = lay.settings.hf_page(first, context.page);
        for (said, foot) in [(lay.settings.hf(which, false), false), (lay.settings.hf(which, true), true)] {
            for (i, part) in print::expand_header_footer(said, context).iter().enumerate().filter(|(_, p)| !p.text.trim().is_empty()) {
                let style = Letters::new(&self.book().wb().theme.minor_font, part.size.unwrap_or(10.).clamp(4., 72.), part.bold, part.italic);
                let lines: Vec<&str> = part.text.split('\n').collect();
                let each = style.size() * 1.25;
                for (j, line) in lines.iter().enumerate() {
                    let set = self.faces.borrow_mut().line(line, &style);
                    let x = [left, (lay.page_w - set.wide) / 2., lay.page_w - right - set.wide][i.min(2)];
                    let y = if foot { lay.page_h - under - each * (lines.len() - j) as f32 } else { over + each * j as f32 };
                    let stand = self.faces.borrow_mut().stand(&style, each);
                    leaf.words(x, y + stand, &set, [0; 3]);
                }
            }
        }
    }

    fn head(&self, leaf: &mut Leaf, place: paper::Place, words: &str, k: f32) {
        if place[2] <= 0. || place[3] <= 0. {
            return;
        }
        leaf.fill(place, [0xF2, 0xF2, 0xF2], 1., 0.);
        leaf.edge(place, [0xC4, 0xC4, 0xC4], 1., 0.4, 0.);
        let style = Letters::new(&crate::export::sans(), 8.5 * k, false, false);
        let set = self.faces.borrow_mut().line(words, &style);
        let stand = self.faces.borrow_mut().stand(&style, place[3]);
        leaf.cut(place, |leaf| leaf.words(place[0] + (place[2] - set.wide) / 2., place[1] + stand, &set, [0x50; 3]));
    }

    fn cells(&self, leaf: &mut Leaf, b: &Block, lines: bool) {
        let (book, k) = (self.book(), b.k);
        let sheet = book.sheet();
        let (r0, c0) = (*b.rows.start(), *b.cols.start());
        let (r1, c1) = (*b.rows.end(), *b.cols.end());
        let x = |c: u32| b.at.0 + (self.x(c) - self.x(c0)) * k;
        let y = |r: u32| b.at.1 + (self.y(r) - self.y(r0)) * k;
        let seen = RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
        let merges: Vec<RangeRef> = sheet.merges.iter().filter(|m| m.intersects(&seen)).copied().collect();
        let place = |r0: u32, c0: u32, r1: u32, c1: u32| [x(c0), y(r0), x(c1 + 1) - x(c0), y(r1 + 1) - y(r0)];
        let mut looks: Vec<(u32, u32, paper::Place, Look)> = Vec::new();
        for r in b.rows.clone().filter(|r| self.y(r + 1) > self.y(*r)) {
            // Words that began on the page before go on over this one.
            let from = (c0.saturating_sub(12)..c0).rev().find(|c| self.data.is_filled(r, *c)).filter(|_| !self.data.is_filled(r, c0));
            for c in from.into_iter().chain(b.cols.clone()).filter(|c| self.x(c + 1) > self.x(*c)) {
                let merged = merges.iter().find(|m| m.contains(CellRef::new(r, c)));
                if let Some(m) = merged {
                    if (r, c) == (m.start.row.max(r0), m.start.col.max(c0)) {
                        looks.push((m.start.row, m.start.col, place(m.start.row, m.start.col, m.end.row, m.end.col), SheetPane::look_of(&self.data, m.start.row, m.start.col, self.theme)));
                    }
                    continue;
                }
                let look = SheetPane::look_of(&self.data, r, c, self.theme);
                if c < c0 {
                    if look.over && !look.wrap {
                        looks.push((r, c, place(r, c, r, c), Look { fill: None, lines: None, ..look }));
                    }
                    continue;
                }
                looks.push((r, c, place(r, c, r, c), look));
            }
        }
        // The lines between the cells, but where one cell's words go on over
        // the next, and inside cells made one.
        let mut over: Vec<(u32, u32, u32)> = Vec::new();
        for (r, c, place, look) in &looks {
            if look.over && !look.text.is_empty() && !look.wrap && look.turn == 0 && !look.text.contains('\n') && !merges.iter().any(|m| m.contains(CellRef::new(*r, *c))) {
                let need = self.set(look, k).wide - (place[2] - (fit::SIDES + look.indent) * k);
                if need > 0. {
                    let (a, z) = self.beside(*r, *c, need / k, look.side);
                    over.push((*r, a, z));
                }
            }
        }
        if lines {
            let gray = [0xC8, 0xC8, 0xC8];
            let mut line = |place| leaf.fill(place, gray, 1., 0.);
            const THIN: f32 = 0.35;
            let within = |r: u32, c: u32, down: bool| merges.iter().any(|m| m.contains(CellRef::new(r, c)) && if down { c > m.start.col } else { r > m.start.row });
            for r in b.rows.clone() {
                for c in b.cols.clone() {
                    if !within(r, c, true) && !over.iter().any(|(o, a, z)| *o == r && c > *a && c <= *z) {
                        line([x(c), y(r), THIN, y(r + 1) - y(r)]);
                    }
                    if !within(r, c, false) {
                        line([x(c), y(r), x(c + 1) - x(c), THIN]);
                    }
                }
            }
            line([x(c1 + 1) - THIN, y(r0), THIN, y(r1 + 1) - y(r0)]);
            line([x(c0), y(r1 + 1) - THIN, x(c1 + 1) - x(c0), THIN]);
        }
        for (_, _, place, look) in &looks {
            if let Some(f) = look.fill {
                leaf.fill(*place, ink_of(f), 1., 0.);
            }
            if let Some((share, color)) = look.bar {
                let [x, y, w, h] = *place;
                leaf.fill([x + 1.5 * k, y + 1.5 * k, (w - 3. * k) * share.clamp(0., 1.), h - 3. * k], ink_of(color), 0.55, 1.5 * k);
            }
        }
        for (r, c, place, look) in &looks {
            let mut place = *place;
            if let Some((set, at)) = &look.icon {
                let s = look.size * 1.15 * k;
                let top = match look.stand {
                    0 => place[1] + 1.5 * k,
                    1 => place[1] + (place[3] - s) / 2.,
                    _ => place[1] + place[3] - 2. * k - s,
                };
                mark(leaf, set, *at, [place[0] + 2.5 * k, top, s, s]);
                let room = ((look.size * 1.25 + 4.) * k).min(place[2]);
                (place[0], place[2]) = (place[0] + room, place[2] - room);
            }
            if !look.text.is_empty() {
                self.words(leaf, *r, *c, place, look, k);
            }
            if let Some(on) = look.tick {
                let s = (8. * k).min(place[3] - 2.).max(4.);
                let at = [place[0] + (place[2] - s) / 2., place[1] + (place[3] - s) / 2., s, s];
                let ink = look.ink.map_or([0x2B, 0x7C, 0xD3], ink_of);
                if on {
                    leaf.fill(at, ink, 1., s * 0.22);
                    let p = |x: f32, y: f32| (at[0] + s * x, at[1] + s * y);
                    leaf.shape(&[p(0.26, 0.52), p(0.43, 0.69), p(0.75, 0.33)], false, Some((s * 0.12, false)), [255; 3], 1.);
                } else {
                    leaf.edge(at, [0x77, 0x74, 0x6B], 1., 0.9 * k, s * 0.22);
                }
            }
        }
        // The borders, by the grid's own rules, which count in its dots.
        let mut edges = Edges::default();
        for (r, c, _, look) in &looks {
            if let Some(lines) = &look.lines {
                let end = merges.iter().find(|m| m.contains(CellRef::new(*r, *c))).map_or((*r, *c), |m| (m.end.row, m.end.col));
                edges.cell((*r, *c), end, lines);
            }
        }
        for (r, a, z) in &over {
            (*a..*z).for_each(|c| edges.clear(*r, c + 1));
        }
        let (gx, gy) = (|c: u32| (self.shown.start(c) - self.shown.start(c0)) as f32, |r: u32| (self.rows.start(r) - self.rows.start(r0)) as f32);
        let view = [-8., -8., gx(c1 + 1) + 16., gy(r1 + 1) + 16.];
        for (color, _, [left, top, wide, tall]) in edges.bars(&Grid { x: &gx, y: &gy, zoom: 1., view }) {
            let by = DOT * k;
            leaf.fill([b.at.0 + (left + 0.5) * by, b.at.1 + (top + 0.5) * by, wide * by, tall * by], plain_ink(&color, &book.wb().theme).map_or([0; 3], ink_of), 1., 0.);
        }
        for spark in sheet.sparklines.iter().filter(|s| b.rows.contains(&s.cell.row) && b.cols.contains(&s.cell.col)) {
            let (r, c) = (spark.cell.row, spark.cell.col);
            let [x, y, w, h] = place(r, c, r, c);
            let ink = spark.color.resolve(&book.wb().theme).unwrap_or([0x2B, 0x7C, 0xD3]);
            let (w, h) = (w - 3. * k, h - 3. * k);
            let prims = gridcraft_chart::render_sparkline(spark.kind, &book.spark(spark), [ink[0], ink[1], ink[2], 255], spark.markers, w / k, h / k);
            self.prims(leaf, &prims, [x + 1.5 * k, y + 1.5 * k, w, h], k, &crate::export::sans());
        }
    }

    fn style(&self, look: &Look, k: f32) -> Letters {
        let size = look.size * if look.over_line == 0 { 1. } else { 0.66 };
        Letters::new(look.family.as_deref().unwrap_or_default(), size * k, look.bold, look.italic)
    }

    fn set(&self, look: &Look, k: f32) -> paper::Line {
        let text: String = look.text.replace(['\n', '\r'], " ").chars().take(4000).collect();
        self.faces.borrow_mut().line(&text, &self.style(look, k))
    }

    /// The first and the last of the empty cells that words so much wider
    /// than their own go on over.
    fn beside(&self, r: u32, c: u32, need: f32, side: u8) -> (u32, u32) {
        let free = |c: u32| !self.data.is_filled(r, c) && self.book().sheet().merge_at(CellRef::new(r, c)).is_none();
        let wide = |c: u32| self.x(c + 1) - self.x(c);
        let (left, right) = match side {
            0 => (0., need),
            1 => (need / 2., need / 2.),
            _ => (need, 0.),
        };
        let (mut a, mut z, mut had, mut has) = (c, c, 0., 0.);
        while has < right && z - c < 60 && z + 1 < MAX_COLS && free(z + 1) {
            z += 1;
            has += wide(z);
        }
        while had < left && a > 0 && c - a < 60 && free(a - 1) {
            a -= 1;
            had += wide(a);
        }
        (a, z)
    }

    /// A cell's words, as the grid sets them (`paint_words`).
    fn words(&self, leaf: &mut Leaf, r: u32, c: u32, place: paper::Place, look: &Look, k: f32) {
        let [left, top, wide, tall] = place;
        let pad = fit::SIDES / 2. * k;
        let indent = look.indent * k;
        let mut style = self.style(look, k);
        let ink = if look.link { ink_of(readable(self.theme.link, look.fill.unwrap_or(self.theme.background))) } else { look.ink.map_or([0; 3], ink_of) };
        let own = fit::Face::new(look.family.as_deref().unwrap_or_default(), look.size, look.bold, look.italic);
        let link = self.book().sheet().hyperlinks.get(&CellRef::new(r, c)).map(|h| h.target.clone()).filter(|t| t.contains("://") || t.starts_with("mailto:"));
        if let Some(url) = link {
            leaf.link(place, &url);
        }
        let stands = |h: f32| match look.stand {
            0 => top + 0.75 * k,
            1 => top + (tall - h) / 2.,
            _ => top + tall - 0.75 * k - h,
        };
        let aside = |w: f32| match look.side {
            0 => left + pad + indent,
            1 => left + (wide - w) / 2.,
            _ => left + wide - pad - indent - w,
        };
        let under = |leaf: &mut Leaf, x: f32, y: f32, wide: f32, size: f32| {
            let thick = (size * 0.06).max(0.3);
            if look.under || look.link {
                leaf.fill([x, y + size * 0.12, wide, thick], ink, 1., 0.);
            }
            if look.double {
                leaf.fill([x, y + size * 0.12 + thick * 2.2, wide, thick], ink, 1., 0.);
            }
            if look.strike {
                leaf.fill([x, y - size * 0.28, wide, thick], ink, 1., 0.);
            }
        };
        if look.turn == STACKED {
            let each = look.size * 1.15 * k;
            let letters: Vec<char> = look.text.chars().filter(|c| !c.is_control()).take(200).collect();
            let mut y = stands(each * letters.len() as f32);
            leaf.cut(place, |leaf| {
                for c in letters {
                    let set = self.faces.borrow_mut().line(&c.to_string(), &style);
                    let stand = self.faces.borrow_mut().stand(&style, each);
                    leaf.words(aside(set.wide), y + stand, &set, ink);
                    y += each;
                }
            });
            return;
        }
        if look.turn != 0 {
            let set = self.set(look, k);
            let turn = -(look.turn as f32).to_radians();
            let (sin, cos) = turn.sin_cos();
            let high = style.size() * 1.2;
            let (room_w, room_h) = (set.wide * cos.abs() + high * sin.abs(), set.wide * sin.abs() + high * cos.abs());
            let middle = (aside(room_w) + room_w / 2., stands(room_h) + room_h / 2.);
            let cut = if look.turn.abs() < 90 { [left - room_w, top, wide + room_w * 2., tall] } else { place };
            let stand = self.faces.borrow_mut().stand(&style, high);
            leaf.cut(cut, |leaf| leaf.turned(middle, turn, |leaf| leaf.words(-set.wide / 2., stand - high / 2., &set, ink)));
            return;
        }
        if look.wrap || (look.text.contains('\n') && !look.figure) {
            let text = look.text.replace('\r', "");
            let each = own.line() * k;
            let room = if look.wrap { ((wide - indent) / k).round() } else { f32::MAX };
            let parts = own.broken(&text, room);
            let mut y = stands(each * parts.len() as f32).max(top);
            leaf.cut(place, |leaf| {
                for part in parts {
                    if y > top + tall {
                        break;
                    }
                    let set = self.faces.borrow_mut().line(text[part].trim_end(), &style);
                    let stand = self.faces.borrow_mut().stand(&style, each);
                    let x = aside(set.wide);
                    leaf.words(x, y + stand, &set, ink);
                    under(leaf, x, y + stand, set.wide, style.size());
                    y += each;
                }
            });
            return;
        }
        let room = wide - pad * 2. - indent;
        let mut set = self.set(look, k);
        if look.shrink && set.wide > room && room > 0. {
            style = style.sized(style.size() * (room / set.wide) * 0.99);
            set = self.faces.borrow_mut().line(&look.text, &style);
        }
        let measured = ((wide - indent) / k).round();
        let mut cut = place;
        let mut whole = true;
        if look.figure && !own.fits(&look.text, measured) {
            // Never in part: rounded to what fits, or a row of signs.
            let less = look.plain.and_then(|n| own.number(n, measured));
            set = self.faces.borrow_mut().line(&less.unwrap_or_else(|| "#".repeat(own.hashes(measured))), &style);
            whole = false;
        } else if look.over && set.wide > room {
            let (a, z) = self.beside(r, c, (set.wide - room) / k, look.side);
            let (more_left, more_right) = ((self.x(c) - self.x(a)) * k, (self.x(z + 1) - self.x(c + 1)) * k);
            cut = [left - more_left, top, wide + more_left + more_right, tall];
        }
        let line = look.size * 1.25 * k;
        let small = style.size() * 1.25;
        let lift = match look.over_line {
            0 => 0.,
            up => (line - small) / 2. * -(up as f32),
        };
        let y = stands(line) + (line - small) / 2. + lift + self.faces.borrow_mut().stand(&style, small);
        if let Some((with, at)) = look.spread.filter(|(_, at)| whole && look.text.is_char_boundary(*at)) {
            let line = |t: &str| self.faces.borrow_mut().line(t, &style);
            let (a, z, one) = (line(&look.text[..at]), line(&look.text[at..]), line(&with.to_string()));
            let (from, to) = (left + pad + indent + a.wide, left + wide - pad - z.wide);
            let filled = (with != ' ').then(|| line(&with.to_string().repeat(((to - from) / one.wide.max(0.5)).max(0.) as usize)));
            leaf.cut(cut, |leaf| {
                leaf.words(left + pad + indent, y, &a, ink);
                leaf.words(to, y, &z, ink);
                if let Some(filled) = &filled {
                    leaf.words(from, y, filled, ink);
                }
            });
            return;
        }
        let x = aside(set.wide);
        leaf.cut(cut, |leaf| {
            leaf.words(x, y, &set, ink);
            under(leaf, x, y, set.wide, style.size());
        });
    }

    /// Where something that stands over the cells is, in points of the page.
    fn stands(&self, b: &Block, a: &gridcraft_model::Anchor) -> paper::Place {
        // A place across the file's own columns, as far along the same one as
        // it is shown.
        let across = |x: f64| {
            let c = self.filed.at(x);
            let (from, to) = (self.filed.start(c), self.filed.start(c + 1));
            let part = if to > from { ((x - from) / (to - from)).min(1.) } else { 0. };
            self.shown.start(c) + part * (self.shown.start(c + 1) - self.shown.start(c))
        };
        let from = self.filed.start(a.cell.col) + a.dx as f64;
        let (left, right) = (across(from) as f32 * DOT, across(from + a.width.max(0.) as f64) as f32 * DOT);
        let top = self.y(a.cell.row) + a.dy * DOT;
        [b.at.0 + (left - self.x(*b.cols.start())) * b.k, b.at.1 + (top - self.y(*b.rows.start())) * b.k, (right - left) * b.k, a.height.max(0.) * DOT * b.k]
    }

    fn objects(&self, leaf: &mut Leaf, b: &Block) {
        let (book, k) = (self.book(), b.k);
        let sheet = book.sheet();
        let (w, h) = ((self.x(b.cols.end() + 1) - self.x(*b.cols.start())) * k, (self.y(b.rows.end() + 1) - self.y(*b.rows.start())) * k);
        let seen = |p: &paper::Place| p[0] < b.at.0 + w && p[0] + p[2] > b.at.0 && p[1] < b.at.1 + h && p[1] + p[3] > b.at.1;
        for image in &sheet.images {
            let p = self.stands(b, &image.anchor);
            if seen(&p) {
                let mut shots = self.shots.borrow_mut();
                if let Some(shot) = shots.entry(image.id).or_insert_with(|| paper::shot(&image.data)) {
                    leaf.picture(p, shot);
                }
            }
        }
        for chart in &sheet.charts {
            let p = self.stands(b, &chart.anchor);
            if !seen(&p) {
                continue;
            }
            leaf.fill(p, [255; 3], 1., 4.5 * k);
            leaf.edge(p, [0xDF, 0xDF, 0xDC], 1., 0.6 * k, 4.5 * k);
            struct Measured<'a>(&'a RefCell<Faces>, String);
            impl gridcraft_chart::Measure for Measured<'_> {
                fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
                    self.0.borrow_mut().line(&text.replace('\n', " "), &Letters::new(&self.1, size, bold, false)).wide
                }
            }
            let family = book.wb().theme.minor_font.clone();
            let data = gridcraft_chart::resolve(book.wb(), book.ix(), chart);
            let (wide, tall) = (p[2] / k, p[3] / k);
            let prims: Vec<_> = gridcraft_chart::render(chart, &data, wide, tall, &Measured(self.faces, family.clone())).into_iter().filter(|p| !matches!(p, gridcraft_chart::Prim::Rect { w, h, .. } if *w >= wide - 1. && *h >= tall - 1.)).collect();
            self.prims(leaf, &prims, p, k, &family);
        }
        for shape in &sheet.shapes {
            let p = self.stands(b, &shape.anchor);
            if seen(&[p[0] - 2., p[1] - 2., p[2] + 4., p[3] + 4.]) {
                self.shape(leaf, shape, p, k);
            }
        }
    }

    fn shape(&self, leaf: &mut Leaf, shape: &gridcraft_model::Shape, p: paper::Place, k: f32) {
        use gridcraft_model::{ShapeKind, ShapeTextAlign, ShapeTextAnchor};
        let book = &self.book().wb().theme;
        let color = |c: &Color| c.resolve(book);
        let ground = color(&shape.fill);
        let line = color(&shape.line).filter(|_| !shape.format.no_line);
        let [x, y, w, h] = p;
        let pen = 0.75 * k;
        let whole = |leaf: &mut Leaf, points: &[(f32, f32)]| {
            if let Some(g) = ground {
                leaf.shape(points, true, None, g, 1.);
            }
            if let Some(l) = line {
                leaf.shape(points, true, Some((pen, false)), l, 1.);
            }
        };
        match shape.kind {
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::TextBox => {
                let round = if shape.kind == ShapeKind::RoundedRectangle { w.min(h) / 6. } else { 0. };
                if let Some(g) = ground {
                    leaf.fill(p, g, 1., round);
                }
                if let Some(l) = line {
                    leaf.edge(p, l, 1., pen, round);
                }
            }
            ShapeKind::Ellipse => whole(leaf, &(0..96).map(|i| (i as f32 / 96. * std::f32::consts::TAU).sin_cos()).map(|(sin, cos)| (x + w / 2. * (1. + cos), y + h / 2. * (1. + sin))).collect::<Vec<_>>()),
            ShapeKind::Triangle => whole(leaf, &[(x + w / 2., y), (x + w, y + h), (x, y + h)]),
            ShapeKind::Line | ShapeKind::Arrow => {
                let ink = line.or(ground).unwrap_or([0; 3]);
                let long = w.hypot(h).max(0.1);
                let (ux, uy) = (w / long, h / long);
                let head = if shape.kind == ShapeKind::Arrow { (6. * k).min(long) } else { 0. };
                let neck = (x + w - ux * head, y + h - uy * head);
                leaf.shape(&[(x, y), neck], false, Some((1.1 * k, false)), ink, 1.);
                if head > 0. {
                    let half = head * 0.45;
                    leaf.shape(&[(x + w, y + h), (neck.0 - uy * half, neck.1 + ux * half), (neck.0 + uy * half, neck.1 - ux * half)], true, None, ink, 1.);
                }
            }
            ShapeKind::Ink => {
                let points: Vec<(f32, f32)> = gridcraft_engine::cmd::draw::ink_points(shape).iter().map(|[a, b]| (x + w * (a / shape.anchor.width.max(1.)), y + h * (b / shape.anchor.height.max(1.)))).collect();
                leaf.shape(&points, false, Some((gridcraft_engine::cmd::draw::ink_width(shape) * DOT * k, false)), line.unwrap_or([0; 3]), 1.);
            }
            ShapeKind::Icon => return,
        }
        if shape.text.is_empty() || matches!(shape.kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Ink) {
            return;
        }
        let (f, boxed) = (&shape.format, shape.kind == ShapeKind::TextBox);
        let family = f.font.clone().unwrap_or_else(|| book.minor_font.clone());
        let size = f.font_size.unwrap_or(11.);
        let style = Letters::new(&family, size * k, f.bold, f.italic);
        let ink = match (f.text_color.as_ref().and_then(color), ground) {
            (Some(own), _) => own,
            (None, None) => [0; 3],
            (None, Some(g)) if boxed && light(rgb(g)) > 0.5 => [0; 3],
            _ => [255; 3],
        };
        let pad = 3.75 * k;
        let text = shape.text.replace('\r', "");
        let parts = fit::Face::new(&family, size, f.bold, f.italic).broken(&text, (w - pad * 2.) / k + fit::SIDES);
        let each = style.size() * 1.25;
        let tall = each * parts.len() as f32;
        let mut at = match f.anchor.unwrap_or(if boxed { ShapeTextAnchor::Top } else { ShapeTextAnchor::Middle }) {
            ShapeTextAnchor::Top => y + pad,
            ShapeTextAnchor::Middle => y + (h - tall) / 2.,
            ShapeTextAnchor::Bottom => y + h - pad - tall,
        };
        let align = f.align.unwrap_or(if boxed { ShapeTextAlign::Left } else { ShapeTextAlign::Center });
        leaf.cut(p, |leaf| {
            for part in parts {
                let set = self.faces.borrow_mut().line(text[part].trim_end(), &style);
                let stand = self.faces.borrow_mut().stand(&style, each);
                let from = match align {
                    ShapeTextAlign::Left => x + pad,
                    ShapeTextAlign::Center => x + (w - set.wide) / 2.,
                    ShapeTextAlign::Right => x + w - pad - set.wide,
                };
                leaf.words(from, at + stand, &set, ink);
                at += each;
            }
        });
    }

    /// A chart's parts, in a frame of the page.
    fn prims(&self, leaf: &mut Leaf, prims: &[gridcraft_chart::Prim], p: paper::Place, k: f32, family: &str) {
        use gridcraft_chart::{HAlign as H, Prim, VAlign as V};
        let at = |x: f32, y: f32| (p[0] + x * k, p[1] + y * k);
        let ink = |c: &gridcraft_chart::Rgba| ([c[0], c[1], c[2]], c[3] as f32 / 255.);
        let all = |points: &[[f32; 2]]| points.iter().map(|q| at(q[0], q[1])).collect::<Vec<_>>();
        leaf.cut(p, |leaf| {
            for prim in prims {
                let mut area = |points: &[(f32, f32)], fill: Option<&gridcraft_chart::Rgba>, stroke: Option<&(gridcraft_chart::Rgba, f32)>| {
                    if let Some((c, a)) = fill.map(ink) {
                        leaf.shape(points, true, None, c, a);
                    }
                    if let Some((c, w)) = stroke {
                        let (c, a) = ink(c);
                        leaf.shape(points, true, Some((w * k, false)), c, a);
                    }
                };
                match prim {
                    Prim::Rect { x, y, w, h, fill, stroke, radius } => {
                        let (x, y) = at(*x, *y);
                        let place = [x, y, w * k, h * k];
                        if let Some((c, a)) = fill.as_ref().map(ink) {
                            leaf.fill(place, c, a, radius * k);
                        }
                        if let Some((c, w)) = stroke {
                            let (c, a) = ink(c);
                            leaf.edge(place, c, a, w * k, radius * k);
                        }
                    }
                    Prim::Line { pts, color, width, dash } => {
                        let (c, a) = ink(color);
                        leaf.shape(&all(pts), false, Some((width * k, *dash)), c, a);
                    }
                    Prim::Polygon { pts, fill, stroke } => area(&all(pts), Some(fill), stroke.as_ref()),
                    Prim::Wedge { cx, cy, r_outer, r_inner, a0, a1, fill, stroke } => {
                        let n = (((a1 - a0).abs() / 0.04).ceil() as usize).clamp(2, 180);
                        let on = |r: f32, i: usize| {
                            let a = a0 + (a1 - a0) * i as f32 / n as f32;
                            at(cx + r * a.sin(), cy - r * a.cos())
                        };
                        let mut points: Vec<_> = (0..=n).map(|i| on(*r_outer, i)).collect();
                        if *r_inner > 0. { points.extend((0..=n).rev().map(|i| on(*r_inner, i))) } else { points.push(at(*cx, *cy)) }
                        area(&points, Some(fill), stroke.as_ref());
                    }
                    Prim::Circle { cx, cy, r, fill, stroke } => {
                        let points: Vec<_> = (0..48).map(|i| (i as f32 / 48. * std::f32::consts::TAU).sin_cos()).map(|(sin, cos)| at(cx + r * cos, cy + r * sin)).collect();
                        area(&points, fill.as_ref(), stroke.as_ref());
                    }
                    Prim::Text { x, y, text, size, color, bold, align, valign, rotation } => {
                        let style = Letters::new(family, size * k, *bold, false);
                        let set = self.faces.borrow_mut().line(&text.replace('\n', " "), &style);
                        let tall = style.size() * 1.25;
                        let stand = self.faces.borrow_mut().stand(&style, tall);
                        let x0 = match align {
                            H::Left => 0.,
                            H::Center => -set.wide / 2.,
                            H::Right => -set.wide,
                        };
                        let y0 = match valign {
                            V::Top => 0.,
                            V::Middle => -tall / 2.,
                            V::Bottom => -tall,
                        };
                        leaf.turned(at(*x, *y), if rotation.abs() > 0.01 { *rotation } else { 0. }, |leaf| leaf.words(x0, y0 + stand, &set, ink(color).0));
                    }
                }
            }
        });
    }
}

/// One of a set of small marks, as the grid draws it (`paint_icon`).
fn mark(leaf: &mut Leaf, set: &str, at: usize, p: paper::Place) {
    const RED: Ink = [0xD1, 0x3B, 0x2F];
    const YELLOW: Ink = [0xF2, 0xB8, 0x2E];
    const GREEN: Ink = [0x2E, 0x9E, 0x4F];
    const GRAY: Ink = [0x77, 0x74, 0x6B];
    const BLUE: Ink = [0x2B, 0x7C, 0xD3];
    const PALE: Ink = [0xD0, 0xCF, 0xCB];
    let n = gridcraft_engine::cf::icon_count(set).max(2);
    let at = at.min(n - 1);
    let part = at as f32 / (n - 1) as f32;
    let color = if set.contains("Gray") { GRAY } else if part < 0.2 { RED } else if part > 0.8 { GREEN } else { YELLOW };
    let to = |points: &[(f32, f32)]| points.iter().map(|(x, y)| (p[0] + p[2] * x, p[1] + p[3] * y)).collect::<Vec<_>>();
    let mut area = |points: &[(f32, f32)], ink: Ink| leaf.shape(&to(points), true, None, ink, 1.);
    let kind = set.trim_start_matches(|c: char| c.is_ascii_digit());
    match kind {
        k if k.starts_with("Arrows") => {
            let (sin, cos) = (std::f32::consts::PI * (1. - part)).sin_cos();
            let points: Vec<(f32, f32)> = [(0., -0.46), (0.38, -0.04), (0.14, -0.04), (0.14, 0.46), (-0.14, 0.46), (-0.14, -0.04), (-0.38, -0.04)].iter().map(|(x, y)| (0.5 + x * cos - y * sin, 0.5 + x * sin + y * cos)).collect();
            area(&points, color);
        }
        "Triangles" if at == 1 => area(&[(0.1, 0.4), (0.9, 0.4), (0.9, 0.6), (0.1, 0.6)], YELLOW),
        "Triangles" if at == 0 => area(&[(0.08, 0.25), (0.92, 0.25), (0.5, 0.8)], RED),
        "Triangles" => area(&[(0.08, 0.75), (0.92, 0.75), (0.5, 0.2)], GREEN),
        "Flags" => {
            area(&[(0.18, 0.05), (0.27, 0.05), (0.27, 0.97), (0.18, 0.97)], GRAY);
            area(&[(0.27, 0.06), (0.92, 0.3), (0.27, 0.56)], color);
        }
        "Symbols" | "Symbols2" => {
            let ink = if kind == "Symbols" {
                leaf.fill(p, color, 1., p[2] / 2.);
                [255; 3]
            } else {
                color
            };
            let lines: &[&[(f32, f32)]] = match at {
                0 => &[&[(0.31, 0.31), (0.69, 0.69)], &[(0.69, 0.31), (0.31, 0.69)]],
                1 => &[&[(0.5, 0.2), (0.5, 0.58)], &[(0.5, 0.7), (0.5, 0.82)]],
                _ => &[&[(0.27, 0.52), (0.43, 0.68), (0.74, 0.33)]],
            };
            lines.iter().for_each(|l| leaf.shape(&to(l), false, Some((p[2] * 0.12, false)), ink, 1.));
        }
        "Signs" if at == 0 => area(&[(0.5, 0.02), (0.98, 0.5), (0.5, 0.98), (0.02, 0.5)], RED),
        "Signs" if at == 1 => area(&[(0.5, 0.06), (0.98, 0.92), (0.02, 0.92)], YELLOW),
        "Stars" => {
            let star: Vec<(f32, f32)> = (0..10).map(|i| (i as f32 / 10. * std::f32::consts::TAU, if i % 2 == 0 { 0.5 } else { 0.21 })).map(|(a, r)| (0.5 + a.sin() * r, 0.52 - a.cos() * r)).collect();
            leaf.shape(&to(&star), true, None, YELLOW, [0.25, 0.6, 1.][at.min(2)]);
        }
        "Rating" => {
            for i in 0..4 {
                let (h, x) = (0.25 + 0.25 * i as f32, 0.02 + 0.25 * i as f32);
                let on = if n == 5 { i < at } else { i <= at };
                area(&[(x, 1. - h), (x + 0.19, 1. - h), (x + 0.19, 1.), (x, 1.)], if on { BLUE } else { PALE });
            }
        }
        "Boxes" => {
            for i in 0..4 {
                let (x, y) = ((i % 2) as f32 * 0.52, (1 - i / 2) as f32 * 0.52);
                area(&[(x, y), (x + 0.45, y), (x + 0.45, y + 0.45), (x, y + 0.45)], if i < at { BLUE } else { PALE });
            }
        }
        "Quarters" => {
            if at > 0 {
                let mut pie = vec![(0.5, 0.5)];
                pie.extend((0..=at * 8).map(|i| i as f32 / 32. * std::f32::consts::TAU).map(|a| (0.5 + a.sin() * 0.5, 0.5 - a.cos() * 0.5)));
                area(&pie, GRAY);
            }
            leaf.edge(p, GRAY, 1., p[2] * 0.08, p[2] / 2.);
        }
        "RedToBlack" => leaf.fill(p, [[0; 3], GRAY, [0xE9, 0x9C, 0x95], RED][at.min(3)], 1., p[2] / 2.),
        _ => leaf.fill(p, if n == 4 { [[0; 3], RED, YELLOW, GREEN][at.min(3)] } else { color }, 1., p[2] / 2.),
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test;

    use super::*;
    use crate::sheet::data::{of_text, Read, TextData};

    fn go(_: usize, _: usize) -> bool {
        true
    }

    #[test]
    fn a_table_is_put_on_as_many_pages_as_it_asks() {
        let csv: String = std::iter::once("Name,Amount\n".to_string()).chain((0..200).map(|i| format!("row {i},{i}.50\n"))).collect();
        let Read::Table(table, coding, shape, _) = of_text(csv.as_str().into(), "csv", Default::default()) else { panic!() };
        let wb = of_table(&Shown::of(&TextData::new(table, coding, shape), None));
        // What the file says is what is printed: no figure is made a number.
        assert_eq!(wb.sheets[0].value(CellRef::new(1, 1)), Value::text("0.50"));
        let how = How { paper: "a4".into(), numbers: true, ..Default::default() };
        let made = file_core::export::Pages::made(pdf(&wb, &how, None, "t", Path::new("t.csv"), &go).unwrap()).unwrap();
        assert!((4..8).contains(&made.len()), "{}", made.len());
        // Told to end, it ends.
        assert!(pdf(&wb, &how, None, "t", Path::new("t.csv"), &|n, _| n < 1).is_err());
        let wide = How { landscape: true, ..how };
        let made = file_core::export::Pages::made(pdf(&wb, &wide, None, "t", Path::new("t.csv"), &go).unwrap()).unwrap();
        let (w, h) = made.size(0).unwrap();
        assert!(w > h);
    }

    /// Words that go on past the last column are on paper whole.
    #[test]
    fn words_past_the_last_column_are_on_paper() {
        let mut wb = Workbook::new();
        let sheet = Arc::make_mut(&mut wb.sheets[0]);
        sheet.set_value(CellRef::new(0, 0), gridcraft_core::Value::Text("A title much longer than the one column it stands in, and all of it is read".into()));
        let theme = on_white();
        let faces = RefCell::new(Faces::default());
        let own = print::print_range(&wb.sheets[0]).unwrap();
        let on = Sheets { data: Data::Book(Box::new(BookData::new(gridcraft_engine::DocState::new(wb.clone(), None, String::new())))), theme: &theme, faces: &faces, shown: LineIndex::new(&wb.sheets[0].cols, 60., MAX_COLS), filed: LineIndex::new(&wb.sheets[0].cols, 60., MAX_COLS), rows: LineIndex::new(&wb.sheets[0].rows, 20., MAX_ROWS), shots: Default::default() };
        assert_eq!(own.end.col, 0);
        assert!(on.reach(own) > 3);
    }

    /// All the sheets keep their own setup, but for what was chosen anew.
    #[test]
    fn a_choice_goes_to_every_sheet_and_the_rest_stays_its_own() {
        let shown = How { paper: "a4".into(), landscape: true, fit: "width".into(), ..How::default() };
        let own = How { paper: "letter".into(), lines: true, ..How::default() };
        assert_eq!(shown.over(&shown, own.clone()), own);
        let asked = How { paper: "a3".into(), heads: true, ..shown.clone() };
        assert_eq!(asked.over(&shown, own.clone()), How { paper: "a3".into(), heads: true, ..own });
    }
}
