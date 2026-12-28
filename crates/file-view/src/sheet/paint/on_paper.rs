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
    pub fn of(d: &crate::sheet::data::TextData, typed: Option<crate::sheet::data::Typed>) -> Shown {
        let mut table = d.table.clone();
        if let Some(crate::sheet::data::Typed { at: (r, c), words, .. }) = typed {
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
    /// The same for what the parts draw, with where in its box each stands.
    things: RefCell<std::collections::HashMap<u32, Option<(paper::Shot, [f32; 4])>>>,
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
            things: Default::default(),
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
    let notes: Vec<Vec<Vec<String>>> = layouts.iter().map(|l| ruled.sheet(l.sheet).filter(|s| s.print.comments == gridcraft_model::PrintComments::AtEnd).map_or_else(Vec::new, |s| notes_of(s, l))).collect();
    let all: usize = layouts.iter().map(|l| l.pages.len()).sum::<usize>() + notes.iter().map(Vec::len).sum::<usize>();
    let mut out = Paper::new(title);
    // The day and the hour here: the engine's own are Greenwich's.
    let now = gridcraft_core::Value::Number(gridcraft_core::date::serial_from_unix_ms(chrono::Local::now().naive_local().and_utc().timestamp_millis() as _));
    let short = crate::sys::sheet_region().map_or_else(|| "m/d/yyyy".to_string(), |r| r.short);
    let [date, time] = [short.as_str(), "h:mm AM/PM"].map(|code| gridcraft_engine::display::format(&now, code, wb).text);
    let mut n = 0;
    // The number on a page: the sheet's own first, or one more than the last sheet's.
    let mut said = 0;
    for (lay, notes) in layouts.iter().zip(&notes) {
        let Some(sheet) = ruled.sheet(lay.sheet) else { continue };
        let on = laid(&ruled, lay.sheet);
        if let Some(first) = sheet.print.first_page {
            said = (first as usize).saturating_sub(1);
        }
        for (first, page) in lay.pages.iter().map(Some).chain(notes.iter().map(|_| None)).enumerate() {
            if !go_on(n, all) {
                return Err(String::new());
            }
            n += 1;
            said += 1;
            let context = HfContext { page: said, pages: all, sheet: sheet.name.clone(), file: title.into(), path: path.parent().map(|p| format!("{}/", p.display())).unwrap_or_default(), date: date.clone(), time: time.clone() };
            out.page((lay.page_w, lay.page_h), |leaf| {
                match page {
                    Some(page) => on.page(leaf, lay, *page),
                    None => on.notes(leaf, lay, &notes[first - lay.pages.len()]),
                }
                on.ends(leaf, lay, first == 0, &context);
            });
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

    /// A page of the sheet's comments.
    fn notes(&self, leaf: &mut Leaf, lay: &SheetLayout, lines: &[String]) {
        let style = Letters::new(&self.book().wb().theme.minor_font, NOTE, false, false);
        for (i, line) in lines.iter().enumerate() {
            let set = self.faces.borrow_mut().line(line, &style);
            let stand = self.faces.borrow_mut().stand(&style, NOTE * 1.3);
            leaf.words(lay.margins[0], lay.margins[2] + NOTE * 1.3 * i as f32 + stand, &set, [0; 3]);
        }
    }

    fn page(&self, leaf: &mut Leaf, lay: &SheetLayout, (ri, ci): (usize, usize)) {
        let (Some(rows), Some(cols)) = (lay.row_bands.get(ri).copied(), lay.col_bands.get(ci).copied()) else { return };
        // The rows and columns said again on every page, then the page's own.
        let runs = |again: Option<(u32, u32)>, own: (u32, u32)| again.filter(|t| t.0 < own.0).map(|t| (t.0, t.1.min(own.0 - 1))).into_iter().chain([own]).collect::<Vec<_>>();
        let (down, across) = (runs(lay.title_rows, rows), runs(lay.title_cols, cols));
        let k = lay.scale;
        let wide = |s: &(u32, u32)| (self.x(s.1 + 1) - self.x(s.0)) * k;
        let tall = |s: &(u32, u32)| (self.y(s.1 + 1) - self.y(s.0)) * k;
        let (head_w, head_h) = (lay.heading_w * DOT * k, lay.heading_h * DOT * k);
        let [left, right, top, foot, ..] = lay.margins;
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
                    self.cells(leaf, &block, &lay.settings);
                    if i + 1 == down.len() && j + 1 == across.len() && !lay.settings.draft {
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
    }

    /// What stands at the top and the foot of a page.
    fn ends(&self, leaf: &mut Leaf, lay: &SheetLayout, first: bool, context: &HfContext) {
        let [left, right, _, _, over, under] = lay.margins;
        let which = lay.settings.hf_page(first, context.page);
        for (said, foot) in [(lay.settings.hf(which, false), false), (lay.settings.hf(which, true), true)] {
            for (i, part) in print::expand_header_footer(said, context).iter().enumerate().filter(|(_, p)| !p.text.trim().is_empty()) {
                // With the sheet's own size, unless that is turned off.
                let by = if lay.settings.hf_scale_with_doc { lay.scale } else { 1. };
                let style = Letters::new(&self.book().wb().theme.minor_font, part.size.unwrap_or(10.).clamp(4., 72.) * by, part.bold, part.italic);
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

    /// How a cell looks on this paper: without its colors, and with its error said as the sheet asks.
    fn printed(&self, r: u32, c: u32, how: &PrintSettings) -> Look {
        let mut look = SheetPane::look_of(&self.data, r, c, self.theme);
        if how.errors != gridcraft_model::PrintErrors::Displayed && self.book().sheet().value(CellRef::new(r, c)).as_error().is_some() {
            look.text = match how.errors {
                gridcraft_model::PrintErrors::Blank => "",
                gridcraft_model::PrintErrors::Dash => "--",
                _ => "#N/A",
            }
            .into();
        }
        if how.black_and_white {
            (look.fill, look.ink, look.bar) = (None, Some(gpui::black()), None);
            if let Some(lines) = look.lines.as_mut() {
                lines.iter_mut().for_each(|l| l.color = Color::rgb(0, 0, 0));
            }
        }
        look
    }

    fn cells(&self, leaf: &mut Leaf, b: &Block, how: &PrintSettings) {
        let lines = how.gridlines && !how.draft;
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
                        looks.push((m.start.row, m.start.col, place(m.start.row, m.start.col, m.end.row, m.end.col), self.printed(m.start.row, m.start.col, how)));
                    }
                    continue;
                }
                let look = self.printed(r, c, how);
                if c < c0 {
                    if look.over && !look.wrap {
                        looks.push((r, c, place(r, c, r, c), Look { fill: None, lines: None, ..look }));
                    }
                    continue;
                }
                looks.push((r, c, place(r, c, r, c), look));
            }
        }
        // The borders, by the grid's own rules, which count in its dots. A cell with one about it leans as its words do (`slant.rs`).
        let mut edges = Edges::default();
        let last = |r: u32, c: u32| merges.iter().find(|m| m.contains(CellRef::new(r, c))).map_or((r, c), |m| (m.end.row, m.end.col));
        for (r, c, _, look) in &looks {
            if let Some(lines) = &look.lines {
                edges.cell((*r, *c), last(*r, *c), lines);
            }
        }
        let lean: HashMap<(u32, u32), i16> = looks.iter().filter(|l| slant::slants(l.3.turn) && edges.about((l.0, l.1), last(l.0, l.1))).map(|l| ((l.0, l.1), l.3.turn)).collect();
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
                    let leans = lean.contains_key(&(r, c)) || c > c0 && lean.contains_key(&(r, c - 1));
                    if !leans && !within(r, c, true) && !over.iter().any(|(o, a, z)| *o == r && c > *a && c <= *z) {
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
        for (r, c, place, look) in &looks {
            if let Some(f) = look.fill.filter(|_| !lean.contains_key(&(*r, *c))) {
                leaf.fill(*place, ink_of(f), 1., 0.);
            }
            if let Some((share, color, fades)) = look.bar {
                let [x, y, w, h] = *place;
                let long = (w - 3. * k) * share.clamp(0., 1.);
                // One that fades is a run of thin parts, each paler than the one before.
                let n = if fades { 24 } else { 1 };
                for i in 0..n {
                    let part = long / n as f32;
                    let deep = if fades { 0.8 - 0.62 * i as f32 / n as f32 } else { 0.7 };
                    leaf.fill([x + 1.5 * k + part * i as f32, y + 1.5 * k, part, h - 3. * k], ink_of(color), deep, 0.);
                }
            }
        }
        // How a cell with a fill stands: 0 for an upright one.
        let stood: HashMap<(u32, u32), i16> = looks.iter().filter(|l| l.3.fill.is_some()).map(|l| ((l.0, l.1), lean.get(&(l.0, l.1)).copied().unwrap_or(0))).collect();
        for (r, c, place, look) in &looks {
            if let (Some(turn), Some(f)) = (lean.get(&(*r, *c)), look.fill) {
                let (before, after) = (c.checked_sub(1).and_then(|c| stood.get(&(*r, c))).copied(), stood.get(&(*r, last(*r, *c).1 + 1)).copied());
                leaf.shape(&slant::filled(*place, *turn, before, after), true, None, ink_of(f), 1.);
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
                self.words(leaf, *r, *c, place, look, lean.contains_key(&(*r, *c)), k);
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
        for (r, a, z) in &over {
            (*a..*z).for_each(|c| edges.clear(*r, c + 1));
        }
        let (gx, gy) = (|c: u32| (self.shown.start(c) - self.shown.start(c0)) as f32, |r: u32| (self.rows.start(r) - self.rows.start(r0)) as f32);
        for (r, c, place, _) in &looks {
            let Some(turn) = lean.get(&(*r, *c)) else { continue };
            let end = last(*r, *c);
            // In the grid's dots, as the others are.
            let by = DOT * k;
            let flat = [(place[0] - b.at.0) / by, (place[1] - b.at.1) / by, place[2] / by, place[3] / by];
            let on = |(x, y): (f32, f32)| (b.at.0 + (x + 0.5) * by, b.at.1 + (y + 0.5) * by);
            for (line, parts) in slant::lines(&mut edges, (*r, *c), end, flat, *turn, lean.contains_key(&(*r, end.1 + 1)), 1.) {
                let ink = plain_ink(&line.color, &book.wb().theme).map_or([0; 3], ink_of);
                for (from, to, wide) in parts {
                    leaf.shape(&[on(from), on(to)], false, Some((wide * by, false)), ink, 1.);
                }
            }
        }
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
        Letters::new(&look.family.as_deref().map(crate::office_faces::in_cells).unwrap_or_default(), size * k, look.bold, look.italic)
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
    #[allow(clippy::too_many_arguments)]
    fn words(&self, leaf: &mut Leaf, r: u32, c: u32, place: paper::Place, look: &Look, leans: bool, k: f32) {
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
        if !look.runs.is_empty() && look.turn == 0 && !look.shrink {
            return self.rich(leaf, r, c, place, look, &own, ink, k);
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
            let y = stands(room_h) + room_h / 2.;
            let middle = if leans { slant::middle(place, look.turn, look.side, high, y, pad) } else { (aside(room_w) + room_w / 2., y) };
            let more = room_w + if leans { slant::along(look.turn, tall).abs() } else { 0. };
            let cut = if look.turn.abs() < 90 { [left - more, top, wide + more * 2., tall] } else { place };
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

    /// Words of several looks: each run in its own letters, one after the other along its line.
    #[allow(clippy::too_many_arguments)]
    fn rich(&self, leaf: &mut Leaf, r: u32, c: u32, place: paper::Place, look: &Look, own: &fit::Face, ink: Ink, k: f32) {
        let [left, top, wide, tall] = place;
        let (pad, indent) = (fit::SIDES / 2. * k, look.indent * k);
        let wraps = look.wrap || look.text.contains('\n');
        // One line is as tall as its largest words, and so is each of several.
        let parts = look.broken(&look.text, own, if wraps && look.wrap { ((wide - indent) / k).round() } else { f32::MAX });
        let high = parts.iter().map(|p| p.1).sum::<f32>() * k;
        let mut y = match look.stand {
            0 => top + 0.75 * k,
            1 => top + (tall - high) / 2.,
            _ => top + tall - 0.75 * k - high,
        };
        let mut cut = place;
        for (part, each) in parts {
            let each = each * k;
            let from = part.start;
            let words = look.text[part].trim_end();
            let set: Vec<_> = look
                .runs_in(from..from + words.len())
                .into_iter()
                .map(|(at, font)| {
                    let small = |f: &gridcraft_model::Font| if f.vert == gridcraft_model::VertAlign::Baseline { 1. } else { 0.66 };
                    let style = font.map_or_else(|| self.style(look, k), |(f, _)| Letters::new(&f.name, f.size * small(f) * k, f.bold, f.italic));
                    let line = self.faces.borrow_mut().line(&words[at].replace('\n', " "), &style);
                    (line, style, font)
                })
                .collect();
            let long: f32 = set.iter().map(|s| s.0.wide).sum();
            let room = wide - pad * 2. - indent;
            if !wraps && look.over && long > room {
                let (a, z) = self.beside(r, c, (long - room) / k, look.side);
                let (more_left, more_right) = ((self.x(c) - self.x(a)) * k, (self.x(z + 1) - self.x(c + 1)) * k);
                cut = [left - more_left, top, wide + more_left + more_right, tall];
            }
            let mut x = match look.side {
                0 => left + pad + indent,
                1 => left + (wide - long) / 2.,
                _ => left + wide - pad - indent - long,
            };
            // They stand on the foot of the largest.
            let largest = set.iter().filter(|s| s.2.is_none_or(|(f, _)| f.vert == gridcraft_model::VertAlign::Baseline)).max_by(|a, b| a.1.size().total_cmp(&b.1.size())).map_or_else(|| self.style(look, k), |s| s.1.clone());
            let foot = y + self.faces.borrow_mut().stand(&largest, each);
            leaf.cut(cut, |leaf| {
                for (line, style, font) in &set {
                    let own = font.and_then(|f| f.1).map_or(ink, ink_of);
                    let (under, strike, lift) = font.map_or((look.under, look.strike, 0.), |(f, _)| {
                        let lift = match f.vert {
                            gridcraft_model::VertAlign::Superscript => f.size * 0.34 * k,
                            gridcraft_model::VertAlign::Subscript => -f.size * 0.12 * k,
                            _ => 0.,
                        };
                        (f.underline != gridcraft_model::Underline::None, f.strike, lift)
                    });
                    let thick = (style.size() * 0.06).max(0.3);
                    leaf.words(x, foot - lift, line, own);
                    if under {
                        leaf.fill([x, foot + style.size() * 0.12, line.wide, thick], own, 1., 0.);
                    }
                    if strike {
                        leaf.fill([x, foot - lift - style.size() * 0.28, line.wide, thick], own, 1., 0.);
                    }
                    x += line.wide;
                }
            });
            y += each;
        }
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
        for id in sheet.stack() {
            let tied = sheet.ties.iter().find(|t| t.of.contains(&id)).map(|t| t.id);
            if [Some(id), tied].into_iter().flatten().any(|id| sheet.tags.get(&id).is_some_and(|t| t.hidden)) {
                continue;
            }
            if let Some(c) = sheet.controls.iter().find(|x| x.id == id) {
                let p = self.stands(b, &c.anchor);
                if !c.unprinted && seen(&p) {
                    self.control(leaf, c, p, k);
                }
                continue;
            }
            // What the parts know, and ink, is drawn by them.
            let own = sheet.images.iter().find(|x| x.id == id).map(|x| &x.anchor).or_else(|| sheet.shapes.iter().find(|x| x.id == id).map(|x| &x.anchor));
            if let Some(p) = own.map(|a| self.stands(b, a)) {
                let make = || {
                    let (png, place) = super::super::things::printed(sheet, book.wb(), id, (p[2] / k, p[3] / k))?;
                    Some((paper::shot(&png)?, place))
                };
                if let Some((shot, [x, y, w, h])) = self.things.borrow_mut().entry(id).or_insert_with(make) {
                    if seen(&p) {
                        leaf.picture([p[0] + *x * k, p[1] + *y * k, *w * k, *h * k], shot);
                    }
                    continue;
                }
            }
            if let Some(image) = sheet.images.iter().find(|x| x.id == id) {
                let p = self.stands(b, &image.anchor);
                if seen(&around(p, image.look.place.angle)) {
                    self.picture(leaf, image, id, image.look.place, p, k);
                }
            } else if let Some(chart) = sheet.charts.iter().find(|x| x.id == id) {
                let p = self.stands(b, &chart.anchor);
                if seen(&p) {
                    self.chart(leaf, chart, p, k);
                }
            } else if let Some(shape) = sheet.shapes.iter().find(|x| x.id == id) {
                let p = self.stands(b, &shape.anchor);
                let [x, y, w, h] = around(p, shape.format.place.angle);
                if seen(&[x - 2., y - 2., w + 4., h + 4.]) {
                    self.shape(leaf, shape, shape.format.place, p, k);
                }
            } else if let Some(slicer) = sheet.slicers.iter().find(|x| x.id == id) {
                let p = self.stands(b, &slicer.anchor);
                if seen(&p) {
                    self.slicer(leaf, slicer, p, k);
                }
            }
        }
    }

    /// A form control, as it stands.
    fn control(&self, leaf: &mut Leaf, c: &gridcraft_model::Control, [x, y, w, h]: paper::Place, k: f32) {
        use super::super::controls::{in_lines, letters, pieces, rows_of, Piece, Tone, FACE, PAST, TALL};
        let book = self.book();
        let ink = |t: Tone| match t {
            Tone::Ground | Tone::OnAccent => ([255; 3], 1.),
            Tone::Ink => ([0x22; 3], 1.),
            Tone::Line => ([0x99; 3], 1.),
            Tone::Soft => ([0xEE; 3], 1.),
            Tone::Face => ([0xF4; 3], 1.),
            Tone::Shade => ([0xD6; 3], 1.),
            Tone::Accent => ([0x33; 3], 1.),
        };
        let family = c.face.as_deref().unwrap_or(FACE);
        let rows = rows_of(book.wb(), book.ix(), c);
        let (drawn, _) = pieces(c, book.wb().control_says(book.ix(), c), &rows, 0, (w / k, h / k));
        for piece in drawn {
            match piece {
                Piece::Block { at, round, ground, edge } => {
                    let at = [x + at[0] * k, y + at[1] * k, at[2] * k, at[3] * k];
                    if let Some((c, a)) = ground.map(ink) {
                        leaf.fill(at, c, a, round * k);
                    }
                    if let Some((c, a)) = edge.map(ink) {
                        leaf.edge(at, c, a, 0.75 * k, round * k);
                    }
                }
                Piece::Words { at, text, middle, tone } => {
                    let at = [x + at[0] * k, y + at[1] * k, at[2] * k, at[3] * k];
                    let size = letters(c) * k;
                    let style = Letters::new(family, size, false, false);
                    let tall = size * TALL;
                    let past = if matches!(c.kind, gridcraft_model::ControlKind::Check | gridcraft_model::ControlKind::Option) { PAST * k } else { 0. };
                    let at = [at[0], at[1], at[2] + past, at[3]];
                    let lines = in_lines(&text, at[2], tall, at[3], |line| self.faces.borrow_mut().line(line, &style).wide);
                    let stand = self.faces.borrow_mut().stand(&style, tall);
                    let first = if c.kind == gridcraft_model::ControlKind::Label { at[1] } else { at[1] + at[3] / 2. - tall * lines.len() as f32 / 2. };
                    for (i, line) in lines.iter().enumerate() {
                        let set = self.faces.borrow_mut().line(line, &style);
                        let top = first + tall * i as f32;
                        let left = if middle { at[0] + ((at[2] - set.wide) / 2.).max(0.) } else { at[0] };
                        leaf.cut(at, |leaf| {
                            if c.kind == gridcraft_model::ControlKind::Group && set.wide > 0. {
                                leaf.fill([left - 3. * k, at[1], set.wide + 6. * k, at[3]], [255; 3], 1., 0.);
                            }
                            leaf.words(left, top + stand, &set, ink(tone).0);
                        });
                    }
                }
                Piece::Drawn { points, wide, tone } => {
                    let points: Vec<_> = points.into_iter().map(|(a, b)| (x + a * k, y + b * k)).collect();
                    leaf.shape(&points, wide.is_none(), wide.map(|w| (w * k, false)), ink(tone).0, 1.);
                }
            }
        }
    }

    fn picture(&self, leaf: &mut Leaf, image: &gridcraft_model::Image, key: u32, turn: gridcraft_model::Turned, p: paper::Place, k: f32) {
        let [x, y, w, h] = p;
        if turn.angle != 0. {
            return leaf.turned((x + w / 2., y + h / 2.), turn.angle.to_radians(), |leaf| self.picture(leaf, image, key, gridcraft_model::Turned { angle: 0., ..turn }, [-w / 2., -h / 2., w, h], k));
        }
        let look = gridcraft_model::PictureLook { place: turn, ..image.look.clone() };
        let theme = &self.book().wb().theme;
        let make = || {
            if super::super::art::plain(&look) {
                return paper::shot(&image.data);
            }
            let mut png = std::io::Cursor::new(Vec::new());
            super::super::art::made(&image.data, &look, theme, (w, h))?.write_to(&mut png, image::ImageFormat::Png).ok()?;
            paper::shot(&png.into_inner())
        };
        if let Some(shot) = self.shots.borrow_mut().entry(key).or_insert_with(make) {
            leaf.picture(p, shot);
        }
        if let Some((c, wide)) = look.line.and_then(|(c, w)| Some((c.resolve(theme)?, w))) {
            leaf.edge(p, c, 1., wide * k, 0.);
        }
    }

    /// A slicer or a timeline as it stands: its name and its buttons.
    fn slicer(&self, leaf: &mut Leaf, s: &gridcraft_model::Slicer, p: paper::Place, k: f32) {
        let book = self.book();
        let theme = &book.wb().theme;
        let n: u8 = s.look.style.chars().rev().take_while(char::is_ascii_digit).last().and_then(|c| c.to_digit(10)).map_or(1, |n| n.clamp(1, 6) as u8);
        let accent = Color::Theme(3 + n, 0).resolve(theme).unwrap_or([0x44, 0x72, 0xC4]);
        let dark = s.look.style.contains("Dark");
        let [x, y, w, h] = p;
        leaf.fill(p, [255; 3], 1., 3. * k);
        leaf.edge(p, accent, 1., 0.75 * k, 3. * k);
        let put = |leaf: &mut Leaf, words: &str, at: paper::Place, size: f32, bold: bool, ink: Ink| {
            let style = Letters::new(&theme.minor_font, size * k, bold, false);
            let set = self.faces.borrow_mut().line(&words.replace('\n', " "), &style);
            let stand = self.faces.borrow_mut().stand(&style, at[3]);
            leaf.cut(at, |leaf| leaf.words(at[0], at[1] + stand, &set, ink));
        };
        let head = if s.look.header { 22. * k } else { 0. };
        if head > 0. {
            put(leaf, &s.caption, [x + 6. * k, y, w - 12. * k, head], 11., true, [0x22; 3]);
            leaf.fill([x + 5. * k, y + head, w - 10. * k, 0.75 * k], accent, 1., 0.);
        }
        if s.timeline.is_some() {
            return;
        }
        leaf.cut([x, y + head, w, h - head], |leaf| {
            let across = s.columns.max(1) as usize;
            let (tall, gap) = (s.look.row * DOT * k, 2. * k);
            let wide = (w - 10. * k - gap * (across - 1) as f32) / across as f32;
            for (i, tile) in gridcraft_engine::cmd::slicer::slicer_items(book.wb(), s).iter().enumerate() {
                let at = [x + 5. * k + (i % across) as f32 * (wide + gap), y + head + 4. * k + (i / across) as f32 * (tall + gap), wide, tall];
                if at[1] > y + h {
                    break;
                }
                let deep = if tile.live { 1. } else { 0.45 };
                match (tile.on, dark) {
                    (true, true) => leaf.fill(at, accent, deep, 2. * k),
                    (true, false) => leaf.fill(at, accent, 0.42 * deep, 2. * k),
                    (_, true) => leaf.fill(at, [0; 3], 0.16 * deep, 2. * k),
                    _ => {}
                }
                leaf.edge(at, if tile.on { accent } else { [0xCC; 3] }, 1., 0.6 * k, 2. * k);
                let ink = if tile.on && dark { [255; 3] } else if tile.live { [0x22; 3] } else { [0x99; 3] };
                put(leaf, &tile.value, [at[0] + 5. * k, at[1], at[2] - 7. * k, at[3]], 10., false, ink);
            }
        });
    }

    fn chart(&self, leaf: &mut Leaf, chart: &gridcraft_model::Chart, p: paper::Place, k: f32) {
            let book = self.book();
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

    fn shape(&self, leaf: &mut Leaf, shape: &gridcraft_model::Shape, turn: gridcraft_model::Turned, p: paper::Place, k: f32) {
        use gridcraft_model::{ShapeKind, ShapeTextAlign, ShapeTextAnchor};
        let [x, y, w, h] = p;
        let frame = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        if !shape.format.group.is_empty() {
            let whole = gridcraft_model::Shape { format: gridcraft_model::ShapeFormat { place: turn, ..shape.format.clone() }, ..shape.clone() };
            for (n, (b, turn, what)) in super::super::art::members(&whole, frame).enumerate() {
                let p = [b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into()];
                match what {
                    gridcraft_model::Member::Picture(i) => self.picture(leaf, i, (shape.id << 12) ^ (n as u32 + 1) ^ 0x8000_0000, turn, p, k),
                    gridcraft_model::Member::Shape(s) => self.shape(leaf, s, turn, p, k),
                }
            }
            return;
        }
        if turn.angle != 0. {
            return leaf.turned((x + w / 2., y + h / 2.), turn.angle.to_radians(), |leaf| self.shape(leaf, shape, gridcraft_model::Turned { angle: 0., ..turn }, [-w / 2., -h / 2., w, h], k));
        }
        let book = &self.book().wb().theme;
        let color = |c: &Color| c.resolve(book);
        let ground = color(&shape.fill);
        let line = color(&shape.line).filter(|_| !shape.format.no_line);
        let pen = shape.format.line_width.unwrap_or(0.75) * k;
        let dashed = shape.format.dash.is_some();
        match shape.kind {
            ShapeKind::Line | ShapeKind::Arrow => {
                let ink = line.or(ground).unwrap_or([0; 3]);
                let long = w.hypot(h).max(0.1);
                let (sx, sy) = (if turn.flip_h { -1. } else { 1. }, if turn.flip_v { -1. } else { 1. });
                let (ux, uy) = (w / long * sx, h / long * sy);
                let head = if shape.kind == ShapeKind::Arrow { (6. * k).max(pen * 4.).min(long) } else { 0. };
                let from = (if turn.flip_h { x + w } else { x }, if turn.flip_v { y + h } else { y });
                let to = (from.0 + w * sx, from.1 + h * sy);
                let neck = (to.0 - ux * head, to.1 - uy * head);
                leaf.shape(&[from, neck], false, Some((shape.format.line_width.map_or(1.1 * k, |_| pen), dashed)), ink, 1.);
                if head > 0. {
                    let half = head * 0.45;
                    leaf.shape(&[to, (neck.0 - uy * half, neck.1 + ux * half), (neck.0 + uy * half, neck.1 - ux * half)], true, None, ink, 1.);
                }
            }
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::TextBox | ShapeKind::Ellipse | ShapeKind::Triangle => {
                let flat = |pts: &[Point<Pixels>]| pts.iter().map(|q| (f32::from(q.x), f32::from(q.y))).collect::<Vec<_>>();
                for part in super::super::art::parts(super::super::art::outline_of(shape), &shape.format.adjust, turn, frame, k) {
                    if let Some((g, by)) = ground.zip(part.fill) {
                        let g = if by == 0. { g } else { ink_of(super::super::art::toward(rgb(g), by)) };
                        leaf.shape(&joined(&part.runs.iter().map(|r| flat(&r.0)).collect::<Vec<_>>()), true, None, g, 1.);
                    }
                    if let Some(l) = line.filter(|_| part.stroke) {
                        for (pts, shut) in &part.runs {
                            leaf.shape(&flat(pts), *shut, Some((pen, dashed)), l, 1.);
                        }
                    }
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

/// How large the words of the comments are.
const NOTE: f32 = 10.;

/// A sheet's comments as pages of lines, each with the cell it is of.
fn notes_of(sheet: &gridcraft_model::Sheet, lay: &SheetLayout) -> Vec<Vec<String>> {
    let [left, right, top, foot, ..] = lay.margins;
    let face = fit::Face::new("Helvetica", NOTE, false, false);
    let room = lay.page_w - left - right;
    let mut lines: Vec<String> = Vec::new();
    for (at, c) in sheet.comments.iter().filter(|(at, _)| lay.area.contains(**at)) {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{}: {}", crate::i18n::t("Cell"), at.a1()));
        let mut said = vec![(c.author.clone(), c.text.clone())];
        said.extend(c.replies.iter().cloned());
        for (who, words) in said {
            let whole = if who.is_empty() || words.starts_with(&format!("{who}:")) { words } else { format!("{who}: {words}") };
            lines.extend(face.broken(&whole, room).into_iter().map(|r| whole[r].trim_end().to_string()));
        }
    }
    let each = (((lay.page_h - top - foot) / (NOTE * 1.3)) as usize).max(1);
    lines.chunks(each).map(<[String]>::to_vec).collect()
}

/// The upright frame around one that is turned.
fn around(p: paper::Place, degrees: f32) -> paper::Place {
    let b = super::super::art::round(Bounds::new(point(px(p[0]), px(p[1])), size(px(p[2]), px(p[3]))), degrees);
    [b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into()]
}

/// The rings of an outline as one, each reached from the first and gone round the other way, so that what is in it stays open.
fn joined(rings: &[Vec<(f32, f32)>]) -> Vec<(f32, f32)> {
    let way = |r: &[(f32, f32)]| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>() > 0.;
    let Some((first, rest)) = rings.split_first() else { return Vec::new() };
    let mut out = first.clone();
    for r in rest {
        // One beside the first is no hole in it.
        let inside = |p: (f32, f32)| (0..first.len()).filter(|i| { let (a, b) = (first[*i], first[(i + 1) % first.len()]); (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 }).count() % 2 == 1;
        let mut r = r.clone();
        if inside(r[0]) == (way(&r) == way(first)) {
            r.reverse();
        }
        out.push(first[0]);
        out.push(r[0]);
        out.extend(r[1..].iter().copied());
        out.push(r[0]);
        out.push(first[0]);
    }
    out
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

    /// What a chart of Excel's says of its points, its labels and its axes is read: the line of a pair of kinds is on the first axis though its columns stand before it in the file, and a pie's parts have their own colors and say their names and their parts. And the words of a cell keep their several looks.
    #[test]
    fn a_file_of_excels_is_shown_as_it_says() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/sheet/charts.xlsx");
        let (wb, _) = gridcraft_engine::io::open_bytes("charts.xlsx", &std::fs::read(path).unwrap()).unwrap();
        let sheet = &wb.sheets[0];
        let chart = |title: &str| sheet.charts.iter().find(|c| c.title.as_deref().is_some_and(|t| t.starts_with(title))).unwrap();
        let pair = chart("Monthly");
        assert_eq!(pair.series.iter().map(|s| (s.name.clone().unwrap(), s.secondary)).collect::<Vec<_>>(), [("Orders".to_string(), true), ("Revenue".to_string(), false)]);
        let pie = chart("Revenue by category");
        let says = pie.more.labels.as_ref().unwrap();
        assert!(says.category && says.percent && !says.value);
        let data = gridcraft_chart::resolve(&wb, 0, pie);
        assert_eq!(data.ways.points[1], [0xF4, 0xB1, 0x83, 255]);
        let drawn = gridcraft_chart::render(pie, &data, 400., 300., &gridcraft_chart::ApproxMeasure);
        assert!(drawn.iter().any(|p| matches!(p, gridcraft_chart::Prim::Text { text, .. } if text == "49%")));
        let book = BookData::new(gridcraft_engine::DocState::new(wb.clone(), None, String::new()));
        let at = sheet.cells.iter().find(|(_, c)| matches!(&c.value, Value::Text(t) if t.starts_with("Rich text"))).unwrap().0;
        let runs = book.runs(at);
        assert!(runs.len() > 4 && runs.iter().any(|r| r.1.as_ref().is_some_and(|f| f.bold)) && runs.iter().any(|r| r.1.as_ref().is_some_and(|f| f.strike)));
    }

    /// The sheet left showing in each workbook of `FILE_VIEW_PRINT` (by `:`) as it is printed, in a PDF beside it, to be laid against Excel's own: `cargo test -p file-view what_a_workbook_prints -- --ignored`.
    #[test]
    #[ignore]
    fn what_a_workbook_prints() {
        for path in std::env::var("FILE_VIEW_PRINT").unwrap_or_default().split(':').filter(|p| !p.is_empty()) {
            let (wb, _) = gridcraft_engine::io::open_bytes(path, &std::fs::read(path).unwrap()).unwrap();
            let how = How::of(&wb.sheets[wb.active_sheet].print, file_core::export::paper_of_locale(&crate::sys::locale()));
            std::fs::write(Path::new(path).with_extension("ours.pdf"), pdf(&wb, &how, None, "t", Path::new(path), &go).unwrap()).unwrap();
        }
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
        let on = Sheets { data: Data::Book(Box::new(BookData::new(gridcraft_engine::DocState::new(wb.clone(), None, String::new())))), theme: &theme, faces: &faces, shown: LineIndex::new(&wb.sheets[0].cols, 60., MAX_COLS), filed: LineIndex::new(&wb.sheets[0].cols, 60., MAX_COLS), rows: LineIndex::new(&wb.sheets[0].rows, 20., MAX_ROWS), shots: Default::default(), things: Default::default() };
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
