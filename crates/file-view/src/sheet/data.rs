//! What a grid shows and changes: a text file's table
//! (`file_core::table`), or a workbook held by GridCraft's engine
//! (storytold/gridcraft), where every change is one of the engine's
//! commands run by its id. The grid asks both the same things by the rows
//! and columns it shows; a table's rows let through by a filter are
//! numbered here from the ones it has.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_engine::{display, DocState, Session};
use gridcraft_model::{LineInfo, Workbook};
use gridcraft_xlsx::Looks;
use file_core::coding::Coding;
use file_core::parquet_file::{self, Shape, Widened};
use file_core::table::query::{self, Cells, Filter, Kind};
use file_core::table::Table;
use serde_json::{json, Value};

use super::Rg;
use crate::i18n::{t, tf};

/// How tall a table's row is and how wide a column is at first, in points;
/// a point of the grid is `PX` of the window's at 100%.
pub const PX: f64 = 4. / 3.;
pub const ROW_PT: f32 = 19.5;
pub const COL_PT: f32 = 60.;

pub enum Data {
    Text(Box<TextData>),
    Book(Box<BookData>),
}

pub struct TextData {
    pub table: Table,
    pub coding: Coding,
    /// How many rows at the top are the columns' names.
    pub head: u32,
    pub cols: BTreeMap<u32, LineInfo>,
    pub kinds: Vec<Kind>,
    /// What a Parquet file says of itself beside its cells, for as long as
    /// it is open: a cell set right again has its column's type back.
    pub shape: Option<Arc<Shape>>,
    /// The columns its last save wrote in another type than the file had.
    pub wide: Vec<Widened>,
    /// The rows that show, where some do not.
    pub shown: Option<Arc<Vec<u32>>>,
    pub filters: Vec<Filter>,
    /// The least rows and columns the grid has: room to write in where the
    /// file began with nothing.
    pub spare: (u32, u32),
    /// Counts up as what shows changes.
    pub turn: u64,
    /// What was done to the columns or the names, by the table's `rev` after
    /// it: the widths, the filters and how many names there are stand beside
    /// the table, and go back and forth with it.
    shifts: BTreeMap<u64, Shift>,
}

struct Shift {
    /// Where each column that was there went.
    to: Vec<Option<u32>>,
    /// How many there were after it.
    after: u32,
    was: (BTreeMap<u32, LineInfo>, Vec<Filter>),
    now: BTreeMap<u32, LineInfo>,
    head: (u32, u32),
}

/// A workbook before work of several steps, for `BookData::gather`.
pub struct Mark {
    undo: Vec<gridcraft_engine::HistoryEntry>,
    wb: Arc<Workbook>,
    selection: gridcraft_engine::Selection,
}

pub struct BookData {
    pub session: Session,
    cf: RefCell<(u64, usize, gridcraft_engine::cf::CfCache)>,
    /// The numbers each small chart in a cell is drawn from.
    sparks: RefCell<(u64, usize, std::collections::HashMap<CellRef, Arc<Vec<Option<f64>>>>)>,
    /// How far there is something in the sheet, for the count of changes
    /// and the sheet it was looked for in.
    used: std::cell::Cell<Option<((u64, u64, usize), (u32, u32))>>,
    /// How far past the cells with something in them the grid goes.
    pub grown: (u32, u32),
    pub turn: u64,
}

/// What is read off the disk, off the main thread.
pub enum Read {
    /// The table, how it is written, what a Parquet file says beside its
    /// cells, and its text where it is one.
    Table(Table, Coding, Option<Arc<Shape>>, Option<Arc<str>>),
    Book(Box<DocState>, Vec<String>),
}

/// Whether a file of this extension (lowercase) opens here, and whether it
/// is saved back as it is.
pub fn opens(ext: &str) -> Option<bool> {
    match ext {
        "csv" | "tsv" | "tab" | "parquet" | "xlsx" | "xlsm" | "xltx" | "xltm" => Some(true),
        "xls" | "xlt" | "xlsb" | "ods" => Some(false),
        _ => None,
    }
}

pub fn is_book(ext: &str) -> bool {
    matches!(ext, "xlsx" | "xlsm" | "xltx" | "xltm" | "xls" | "xlt" | "xlsb" | "ods")
}

/// The most rows of a Parquet file, which is unpacked whole.
const PARQUET_ROWS: usize = 5_000_000;

pub fn read(path: &Path, password: Option<&str>) -> Result<Read, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "parquet" {
        let file = parquet_file::read(path, PARQUET_ROWS)?;
        return Ok(Read::Table(file.table, Coding::default(), Some(Arc::new(file.shape)), None));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if is_book(&ext) {
        as_the_region_has_it();
        crate::office_faces::bring(crate::office_faces::named_in(&bytes), crate::office_faces::For::Sheet);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (wb, warnings) = gridcraft_engine::io::open_bytes_with_password(&name, &bytes, password).map_err(|e| e.to_string())?;
        return Ok(Read::Book(Box::new(DocState::new(wb, Some(path.to_string_lossy().to_string()), name)), warnings));
    }
    let (coding, text) = match file_core::coding::decode(&bytes) {
        Some(read) => read,
        None => (Coding::default(), String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())),
    };
    Ok(of_text(text.into(), &ext, coding))
}

/// Tells the engine, once, how this machine writes a date. A test keeps to the engine's own.
fn as_the_region_has_it() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        if let Some(region) = crate::sys::sheet_region().filter(|_| !cfg!(test)) {
            gridcraft_numfmt::set_region(region);
        }
    });
}

/// A text as a table.
pub fn of_text(text: Arc<str>, ext: &str, coding: Coding) -> Read {
    let sep = file_core::table::sniff(&text, ext);
    Read::Table(Table::new(text.clone(), sep), coding, None, Some(text))
}

/// A workbook with nothing in it.
pub fn blank(path: &Path) -> Read {
    as_the_region_has_it();
    crate::office_faces::bring(["Calibri", "Cambria"], crate::office_faces::For::Sheet);
    Read::Book(Box::new(DocState::new(Workbook::new(), Some(path.to_string_lossy().to_string()), String::new())), Vec::new())
}

/// Whether the first row reads as the columns' names: something in every
/// cell that matters, and no figures among them.
fn has_head(table: &Table) -> bool {
    let first = table.row(0);
    !first.is_empty() && first.iter().any(|c| !c.trim().is_empty()) && !first.iter().any(|c| query::number(c).is_some())
}

impl TextData {
    pub fn new(table: Table, coding: Coding, shape: Option<Arc<Shape>>) -> Self {
        let head = u32::from(shape.is_some() || has_head(&table));
        let mut me = TextData { table, coding, head, cols: BTreeMap::new(), kinds: Vec::new(), shape, wide: Vec::new(), shown: None, filters: Vec::new(), spare: (0, 0), turn: 0, shifts: BTreeMap::new() };
        if me.table.rows() == 0 {
            me.spare = (40, 10);
        }
        me.measure(None);
        me.look_again();
        me
    }

    /// What a column of a Parquet file holds, in a word: as the file has
    /// it, or as its last save wrote it. None for a column it has not had.
    pub fn holds(&self, c: u32) -> Option<&str> {
        let shape = self.shape.as_ref()?;
        let of = self.table.origin(c as usize)?;
        let now = self.wide.iter().find(|w| w.of == Some(of)).map_or_else(|| shape.kind(of), |w| w.now.as_str());
        Some(now).filter(|k| !k.is_empty())
    }

    /// What is said of a file too long to be read whole, as it opens.
    pub fn cut(&self) -> Option<String> {
        let shape = self.shape.as_ref()?;
        let rows = self.table.rows().saturating_sub(self.head as usize);
        (shape.total > rows && !self.table.dirty()).then(|| tf("Only the first {n} of {all} rows are shown.", &[("n", &rows), ("all", &shape.total)]))
    }

    /// Written as a Parquet file. What a column could not hold is said,
    /// where the last save did not have it.
    pub fn as_parquet(&mut self) -> Result<(Vec<u8>, Option<String>), String> {
        let (bytes, wide) = parquet_file::write(&self.table, self.head > 0, self.shape.as_deref())?;
        let new: Vec<&Widened> = wide.iter().filter(|w| !self.wide.iter().any(|o| (o.of, &o.now) == (w.of, &w.now))).collect();
        let said = match new[..] {
            [] => None,
            [w] => Some(tf("The column {name} is now {now}: it was {was}, which cannot hold “{value}”.", &[("name", &w.name), ("now", &w.now), ("was", &w.was), ("value", &w.value)])),
            _ => Some(crate::i18n::count(new.len(), "{n} column changed its type to hold what is in it.", "{n} columns changed their types to hold what is in them.")),
        };
        self.wide = wide;
        Ok((bytes, said))
    }

    /// The table's row under a row of the grid.
    pub fn row(&self, r: u32) -> usize {
        match &self.shown {
            Some(shown) => shown.get(r as usize).map_or(usize::MAX - 1, |r| *r as usize),
            None => r as usize,
        }
    }

    pub fn rows(&self) -> u32 {
        self.shown.as_ref().map_or(self.table.rows(), |s| s.len()) as u32
    }

    /// The rows that hold data and show.
    pub fn body(&self) -> Vec<u32> {
        match &self.shown {
            Some(shown) => shown.iter().copied().filter(|r| *r >= self.head).collect(),
            None => (self.head..self.table.rows() as u32).collect(),
        }
    }

    /// What its columns hold, after the table changed in more than a cell.
    pub fn look_again(&mut self) {
        self.kinds = (0..self.table.cols()).map(|c| query::kind(&self.table, c, self.head as usize)).collect();
        self.turn += 1;
    }

    /// A column as wide as its longest cell up to a point, for those named
    /// or all that have no width yet.
    pub fn measure(&mut self, only: Option<&[u32]>) {
        let rows = self.table.rows();
        // The first rows, and some from all along the rest.
        let look: Vec<usize> = (0..rows.min(300)).chain((300..rows).step_by((rows / 200).max(1))).collect();
        let mut wide = vec![0usize; self.table.cols()];
        for row in look {
            for (c, cell) in self.table.row(row).iter().enumerate() {
                if let Some(w) = wide.get_mut(c) {
                    *w = (*w).max(width_of(cell.lines().next().unwrap_or("")));
                }
            }
        }
        for (c, w) in wide.into_iter().enumerate() {
            let c = c as u32;
            if only.map_or(!self.cols.contains_key(&c), |o| o.contains(&c)) {
                let w = w.max(self.holds(c).map_or(0, str::len));
                let most = if only.is_some() { 110 } else { 48 };
                let size = ((w.clamp(3, most) as f64 * 7.3 + 24.) / PX) as f32;
                self.cols.entry(c).or_default().size = Some(size);
            }
        }
    }

    /// A change that puts the columns elsewhere or takes the names out:
    /// `to(c)` is where the column that stood at `c` is after it, and `head`
    /// how many rows of names. Their widths and filters go with them, and
    /// come back with an undo.
    pub fn shift(&mut self, to: impl Fn(u32) -> Option<u32>, head: u32, change: impl FnOnce(&mut Table)) {
        let (rev, cols, was) = (self.table.rev(), self.table.cols() as u32, (self.cols.clone(), self.filters.clone()));
        change(&mut self.table);
        if self.table.rev() == rev {
            return;
        }
        self.cols = std::mem::take(&mut self.cols).into_iter().filter_map(|(c, i)| Some((to(c)?, i))).collect();
        self.filters = std::mem::take(&mut self.filters).into_iter().filter_map(|f| Some(Filter { col: to(f.col as u32)? as usize, ..f })).collect();
        self.measure(None);
        let heads = (self.head, head);
        self.head = head;
        self.shifts.insert(self.table.rev(), Shift { to: (0..cols).map(to).collect(), after: self.table.cols() as u32, was, now: self.cols.clone(), head: heads });
    }

    /// What stands beside the table after a step back, or forward again,
    /// over the change that made it `rev`.
    fn turned(&mut self, rev: u64, forward: bool) {
        let Some(s) = self.shifts.get(&rev) else { return };
        let mut cols: BTreeMap<u32, LineInfo> = BTreeMap::new();
        let mut filters = Vec::new();
        for (was, now) in s.to.iter().enumerate() {
            let was = was as u32;
            // Where it stands now, and where it goes.
            let (Some(from), Some(to)) = (if forward { (Some(was), *now) } else { (*now, Some(was)) }) else {
                if !forward {
                    cols.extend(s.was.0.get(&was).map(|i| (was, i.clone())));
                    filters.extend(s.was.1.iter().filter(|f| f.col as u32 == was).cloned());
                }
                continue;
            };
            cols.extend(self.cols.get(&from).map(|i| (to, i.clone())));
            filters.extend(self.filters.iter().filter(|f| f.col as u32 == from).map(|f| Filter { col: to as usize, ..f.clone() }));
        }
        if forward {
            for c in (0..s.after).filter(|c| !s.to.contains(&Some(*c))) {
                cols.extend(s.now.get(&c).map(|i| (c, i.clone())));
            }
        }
        if s.head.0 != s.head.1 {
            self.head = if forward { s.head.1 } else { s.head.0 };
        }
        (self.cols, self.filters) = (cols, filters);
        self.measure(None);
    }

    /// Values put into the cells of a table by the rows that show. A row
    /// past the last is made. Answers the first it made, and how many.
    pub fn write_in(&self, table: &mut Table, cells: Vec<(u32, u32, String)>) -> (usize, u32) {
        let (have, end) = (self.rows(), table.rows());
        let more = cells.iter().map(|(r, ..)| r + 1).max().unwrap_or(0).saturating_sub(have);
        let at: Vec<(usize, usize, String)> = cells.into_iter().map(|(r, c, v)| (if r < have { self.row(r) } else { end + (r - have) as usize }, c as usize, v)).collect();
        table.together(|t| {
            if more > 0 {
                t.insert_rows(end, &vec![Vec::<String>::new(); more as usize]);
            }
            t.set(at);
        });
        (end, more)
    }

    /// Which rows show, by the filters as they are.
    pub fn refilter(&mut self) {
        self.shown = self.filters.iter().any(|f| f.on).then(|| {
            let head = self.head;
            Arc::new((0..head).chain(query::fits(&self.table, head as usize, &self.filters, false)).collect())
        });
        self.turn += 1;
    }
}

/// About how many letters wide: a letter of Chinese or Japanese is two.
pub fn width_of(text: &str) -> usize {
    text.chars().take(200).map(|c| if c as u32 >= 0x1100 { 2 } else { 1 }).sum()
}

impl BookData {
    pub fn new(mut doc: DocState) -> Self {
        stand(&mut doc);
        let mut session = Session::new();
        session.prefs.user_name = String::new();
        session.add_document(doc);
        BookData { session, cf: RefCell::new((u64::MAX, 0, Default::default())), sparks: RefCell::new((u64::MAX, 0, Default::default())), used: Default::default(), grown: (0, 0), turn: 0 }
    }

    pub fn doc(&self) -> &DocState {
        self.session.active().expect("a workbook pane holds its workbook")
    }

    pub fn wb(&self) -> &Arc<Workbook> {
        &self.doc().wb
    }

    pub fn ix(&self) -> usize {
        self.wb().active_sheet
    }

    pub fn sheet(&self) -> &gridcraft_model::Sheet {
        let wb = self.wb();
        &wb.sheets[wb.active_sheet.min(wb.sheets.len() - 1)]
    }

    /// How many rows and columns there are up to the last with something in
    /// it. Kept till something changes: it is a walk of every cell, and
    /// the grid asks at each draw.
    pub fn used(&self) -> (u32, u32) {
        let now = (self.doc().revision, self.turn, self.ix());
        if let Some((_, used)) = self.used.get().filter(|(of, _)| *of == now) {
            return used;
        }
        let used = self.sheet().used_range().map_or((0, 0), |u| (u.end.row + 1, u.end.col + 1));
        self.used.set(Some((now, used)));
        used
    }

    /// The same, up to where the last chart, picture or shape ends
    /// as well.
    fn reach(&self) -> (u32, u32) {
        let s = self.sheet();
        let (mut r, mut c) = self.used();
        for at in s.charts.iter().map(|x| &x.anchor).chain(s.images.iter().map(|x| &x.anchor)).chain(s.shapes.iter().map(|x| &x.anchor)) {
            r = r.max(at.cell.row + (at.height / s.default_row_height.max(1.)) as u32 + 2);
            c = c.max(at.cell.col + (at.width / s.default_col_width.max(1.)) as u32 + 2);
        }
        (r, c)
    }

    /// One of the engine's commands. A panic in it does nothing: it would
    /// take the app with it here, on the main thread.
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        let was = self.session.active().map(|d| (d.uid, d.wb.clone()));
        let (font, onto) = (font_of(id, &params), params["apply"].as_str().and_then(RangeRef::parse));
        // A sheet is copied without what its file has more of it.
        let copied = (id == "sheet.move" && params["copy"] == true).then(|| (params["sheet"].as_u64(), params["to"].as_u64()));
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.session.run(id, params))).unwrap_or_else(|_| Err(t("This could not be done.").into()));
        // Undone or done again, a workbook is as it was.
        if let Some(d) = self.session.active_mut().filter(|d| !id.ends_with(".undo") && !id.ends_with(".redo") && was.as_ref().is_some_and(|w| w.0 == d.uid && !Arc::ptr_eq(&w.1, &d.wb))) {
            if let Some((_, was)) = &was {
                super::fit::settle(&mut d.wb, was);
                let on = |c: CellRef| onto.map_or_else(|| d.selection.ranges.iter().any(|r| r.contains(c)), |r| r.contains(c));
                gridcraft_xlsx::restyle(&mut d.wb, was, font, on);
                if let Some((Some(from), Some(to))) = copied {
                    if let (Some(from), Some(to)) = (was.sheet(from as usize), Arc::make_mut(&mut d.wb).sheet_mut(to as usize)) {
                        gridcraft_xlsx::copy_to(from, to);
                    }
                    if let Some(from) = was.sheet(from as usize) {
                        gridcraft_xlsx::copy_tables(from, Arc::make_mut(&mut d.wb), to as usize);
                    }
                }
            }
        }
        // What the engine would ask with a dialog of its own is not asked.
        self.session.take_ui_requests();
        self.turn += 1;
        out
    }

    /// A change the engine has no command for, as one step of undo. Not
    /// made where `how` says nothing was changed.
    pub fn change(&mut self, label: &str, how: impl FnOnce(&mut Workbook) -> bool) -> bool {
        let Some(d) = self.session.active_mut() else { return false };
        let was = gridcraft_engine::HistoryEntry { label: label.into(), wb: d.wb.clone(), selection: d.selection.clone() };
        let mut wb = (*d.wb).clone();
        if !how(&mut wb) {
            return false;
        }
        d.wb = Arc::new(wb);
        d.undo.push(was);
        d.redo.clear();
        d.revision += 1;
        self.turn += 1;
        true
    }

    /// How a cell is dressed: its own style, over its table's.
    pub fn style_of(&self, at: CellRef) -> Cow<'_, gridcraft_model::Style> {
        let s = self.sheet();
        match s.table_at(at) {
            Some(table) => Cow::Owned(super::table::style(self.wb(), self.ix(), table, at)),
            None => Cow::Borrowed(self.wb().styles.get(s.style_id(at))),
        }
    }

    pub fn spark(&self, of: &gridcraft_model::Sparkline) -> Arc<Vec<Option<f64>>> {
        let mut kept = self.sparks.borrow_mut();
        let (rev, ix) = (self.doc().revision, self.ix());
        if (kept.0, kept.1) != (rev, ix) {
            *kept = (rev, ix, Default::default());
        }
        let read = || {
            Arc::new(match gridcraft_engine::calc::evaluate(self.wb(), ix, of.cell, &of.source) {
                gridcraft_core::Value::Array(a) => a.data.iter().map(gridcraft_core::Value::as_f64).collect(),
                v => vec![v.as_f64()],
            })
        };
        kept.2.entry(of.cell).or_insert_with(read).clone()
    }

    /// What the cell's list offers, where it takes one of a list.
    pub fn offers(&self, at: CellRef) -> Vec<String> {
        let s = self.sheet();
        let rule = s.validations.iter().find(|v| v.kind == gridcraft_model::ValidationKind::List && v.in_cell_dropdown && v.ranges.iter().any(|r| r.contains(at)));
        rule.map(|v| gridcraft_engine::cmd::data::list_items(self.wb(), self.ix(), v)).unwrap_or_default()
    }

    /// Whether a cell is a box to tick, and whether it is ticked.
    pub fn box_at(&self, at: CellRef) -> Option<bool> {
        let s = self.sheet();
        if s.show_formulas || self.wb().styles.get(s.style_id(at)).num_fmt.as_str() != "checkbox" {
            return None;
        }
        match s.value_ref(at) {
            Some(gridcraft_core::Value::Bool(on)) => Some(*on),
            None | Some(gridcraft_core::Value::Empty) => Some(false),
            _ => None,
        }
    }

    pub fn look_of(&self, c: CellRef) -> Option<gridcraft_engine::cf::CfLook> {
        if self.sheet().cond_formats.is_empty() {
            return None;
        }
        let mut cf = self.cf.borrow_mut();
        let (rev, ix) = (self.doc().revision, self.ix());
        if (cf.0, cf.1) != (rev, ix) {
            *cf = (rev, ix, gridcraft_engine::cf::CfCache::new());
        }
        cf.2.look(self.wb(), ix, c)
    }
}

/// Rows whose height no person chose are as tall as their words, which Excel works out as it opens a file, whatever height the file gives them. Nothing the person did: the workbook is not changed by it.
fn stand(doc: &mut DocState) {
    for ix in 0..doc.wb.sheets.len() {
        let sheet = doc.wb.sheets[ix].clone();
        let Some(used) = sheet.used_range() else { continue };
        if used.count() > 2_000_000 {
            continue;
        }
        let free = |r: &u32| sheet.rows.get(r).is_none_or(|i| !i.custom);
        let past = sheet.rows.iter().filter(|(r, i)| **r > used.end.row && i.size.is_some()).map(|(r, _)| *r);
        let tall = (0..=used.end.row).chain(past).filter(free).map(|r| (r, super::fit::row(&doc.wb, &sheet, r))).collect();
        super::fit::give(&mut doc.wb, ix, tall);
    }
    doc.saved = doc.wb.clone();
}

/// A table as a workbook, for a save as one. Its cells are cut as the grid
/// has them, whatever the file parts them with. A column with a code in it
/// (a nought before a number, more figures than a number keeps) is written
/// as its words.
pub fn as_book(table: &Table, head: u32, name: &str) -> Result<Workbook, String> {
    use file_core::table::export::{self, As};
    let (rows, cols) = ((0..table.rows() as u32).collect::<Vec<_>>(), (0..table.cols()).collect::<Vec<_>>());
    let named = Path::new(name).with_extension("tsv");
    let text = export::write(table, &rows, &cols, false, As::Tsv);
    let (mut wb, _) = gridcraft_engine::io::open_bytes(&named.to_string_lossy(), text.as_bytes()).map_err(|e| e.to_string())?;
    let codes: Vec<usize> = cols.into_iter().filter(|c| (head as usize..table.rows()).any(|r| is_code(&table.cell(r, *c)))).collect();
    if codes.is_empty() {
        return Ok(wb);
    }
    let words = wb.styles.intern(gridcraft_model::Style { num_fmt: gridcraft_model::NumFmt("@".into()), ..Default::default() });
    let sheet = wb.sheet_mut(0).ok_or("no sheet")?;
    for r in 0..table.rows() {
        for c in &codes {
            let cell = table.cell(r, *c);
            if !cell.is_empty() {
                sheet.set_cell(CellRef::new(r as u32, *c as u32), gridcraft_model::Cell { value: gridcraft_core::Value::text(&*cell), style: words, ..Default::default() });
            }
        }
    }
    Ok(wb)
}

/// Whether a cell's figures are a name and no amount: a number would not
/// keep them.
fn is_code(cell: &str) -> bool {
    let bare = cell.trim().trim_start_matches(['-', '+']);
    let (whole, part) = bare.split_once('.').unwrap_or((bare, ""));
    let all = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !all(whole) || !all(part) {
        return false;
    }
    (whole.len() > 1 && whole.starts_with('0')) || whole.len() + part.trim_end_matches('0').len() > 15
}

/// A sheet of a workbook as it reads, for what only asks (`query`).
pub struct BookCells(pub Arc<Workbook>, pub usize, pub u32, pub u32);

impl Cells for BookCells {
    fn rows(&self) -> usize {
        self.2 as usize
    }
    fn cols(&self) -> usize {
        self.3 as usize
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        self.0.sheet(self.1).map_or(Cow::Borrowed(""), |s| Cow::Owned(display::cell_text(&self.0, s, CellRef::new(row as u32, col as u32))))
    }
}

impl Data {
    pub fn new(read: Read) -> (Data, Vec<String>) {
        match read {
            Read::Table(table, coding, shape, _) => {
                (Data::Text(Box::new(TextData::new(table, coding, shape))), Vec::new())
            }
            Read::Book(doc, warnings) => (Data::Book(Box::new(BookData::new(*doc))), warnings),
        }
    }

    pub fn text(&self) -> Option<&TextData> {
        match self {
            Data::Text(t) => Some(t),
            Data::Book(_) => None,
        }
    }

    pub fn book(&self) -> Option<&BookData> {
        match self {
            Data::Book(b) => Some(b),
            Data::Text(_) => None,
        }
    }

    pub fn book_mut(&mut self) -> Option<&mut BookData> {
        match self {
            Data::Book(b) => Some(b),
            Data::Text(_) => None,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut TextData> {
        match self {
            Data::Text(t) => Some(t),
            Data::Book(_) => None,
        }
    }

    /// How many rows and columns the grid has.
    pub fn dims(&self) -> (u32, u32) {
        match self {
            Data::Text(d) => (d.rows().max(d.spare.0), (d.table.cols() as u32).max(d.spare.1)),
            Data::Book(b) => {
                let used = b.reach();
                let most = |n: u32, least: u32, grown: u32, all: u32| (n + grown).max(least).min(all);
                (most(used.0 + 40, 100, b.grown.0, gridcraft_core::MAX_ROWS), most(used.1 + 4, 26, b.grown.1, gridcraft_core::MAX_COLS))
            }
        }
    }

    /// How far there is anything to copy, sum or find.
    pub fn filled(&self) -> (u32, u32) {
        match self {
            Data::Text(d) => (d.rows(), d.table.cols() as u32),
            Data::Book(b) => b.used(),
        }
    }

    /// What is different means something to draw again.
    pub fn key(&self) -> (u64, u64, usize) {
        match self {
            Data::Text(d) => (d.table.rev(), d.turn, 0),
            Data::Book(b) => (b.doc().revision, b.turn, b.ix()),
        }
    }

    pub fn dirty(&self) -> bool {
        match self {
            Data::Text(d) => d.table.dirty(),
            Data::Book(b) => b.doc().is_dirty(),
        }
    }

    /// What a cell shows.
    pub fn says(&self, r: u32, c: u32) -> String {
        match self {
            Data::Text(d) => d.table.cell(d.row(r), c as usize).into_owned(),
            Data::Book(b) => display::cell_text(b.wb(), b.sheet(), CellRef::new(r, c)),
        }
    }

    /// What is written in it, to be written in again: a formula and not
    /// what it comes to.
    pub fn holds(&self, r: u32, c: u32) -> String {
        match self {
            Data::Text(_) => self.says(r, c),
            Data::Book(b) if display::formula_hidden(b.wb(), b.sheet(), CellRef::new(r, c)) => String::new(),
            Data::Book(b) => display::edit_text(b.wb(), b.sheet(), CellRef::new(r, c)),
        }
    }

    /// Whether anything is in a cell.
    pub fn is_filled(&self, r: u32, c: u32) -> bool {
        match self {
            Data::Text(d) => !d.table.cell(d.row(r), c as usize).is_empty(),
            Data::Book(b) => b.sheet().value_ref(CellRef::new(r, c)).is_some_and(|v| !matches!(v, gridcraft_core::Value::Empty)) || b.sheet().cell(CellRef::new(r, c)).is_some_and(|x| x.formula.is_some()),
        }
    }

    /// Values into cells, as one step of undo. A row past a table's last is
    /// made.
    pub fn put(&mut self, cells: Vec<(u32, u32, String)>) -> Result<(), String> {
        match self {
            Data::Text(d) => {
                let cols = d.table.cols();
                let mut table = d.table.clone();
                let (end, more) = d.write_in(&mut table, cells);
                d.table = table;
                if more > 0 {
                    if let Some(shown) = d.shown.as_mut() {
                        Arc::make_mut(shown).extend(end as u32..end as u32 + more);
                    }
                }
                if d.table.cols() != cols {
                    d.measure(None);
                    d.look_again();
                }
                Ok(())
            }
            Data::Book(b) => {
                if let [(r, c, v)] = &cells[..] {
                    return b.run("cell.set", json!({"cell": CellRef::new(*r, *c).a1(), "input": v})).map(|_| ());
                }
                // Cells that make a block go in as one paste, which is one
                // step; others one by one, gathered into one step.
                let mark = b.mark();
                let mut out = Ok(());
                for (r, c, v) in cells {
                    if let Err(why) = b.run("cell.set", json!({"cell": CellRef::new(r, c).a1(), "input": v})) {
                        out = out.and(Err(why));
                    }
                }
                b.gather(mark);
                out
            }
        }
    }

    pub fn undo(&mut self, forward: bool) -> Option<(u32, u32)> {
        match self {
            Data::Text(d) => {
                let (cols, rev) = (d.table.cols(), d.table.rev());
                let at = if forward { d.table.redo() } else { d.table.undo() }?;
                d.turned(if forward { d.table.rev() } else { rev }, forward);
                if d.table.cols() != cols {
                    d.measure(None);
                }
                d.look_again();
                d.refilter();
                let row = match &d.shown {
                    Some(shown) => shown.partition_point(|r| (*r as usize) < at.0),
                    None => at.0,
                };
                Some((row as u32, at.1 as u32))
            }
            Data::Book(b) => {
                b.run(if forward { "edit.redo" } else { "edit.undo" }, json!({})).ok()?;
                let at = b.doc().selection.active;
                Some((at.row, at.col))
            }
        }
    }

    pub fn can(&self) -> (bool, bool) {
        match self {
            Data::Text(d) => (d.table.can_undo(), d.table.can_redo()),
            Data::Book(b) => (!b.doc().undo.is_empty(), !b.doc().redo.is_empty()),
        }
    }
}

impl BookData {
    /// Where it is left is in the file, and makes no change of its own.
    pub fn left_at(&mut self, top: CellRef) {
        let ix = self.ix();
        if let Some(d) = self.session.active_mut() {
            d.store_view(&[(ix, top)]);
        }
    }

    /// The workbook as it stands, before work that takes several steps.
    pub fn mark(&self) -> Mark {
        let d = self.doc();
        Mark { undo: d.undo.clone(), wb: d.wb.clone(), selection: d.selection.clone() }
    }

    /// The steps made since are one. The engine keeps a hundred of them, so
    /// how many there are says nothing: the ones there were are put back,
    /// with the workbook as it was then after them.
    pub fn gather(&mut self, since: Mark) {
        let Some(d) = self.session.active_mut().filter(|d| !Arc::ptr_eq(&d.wb, &since.wb)) else { return };
        let label = d.undo.last().map(|h| h.label.clone()).unwrap_or_default();
        d.undo = since.undo;
        if d.undo.len() >= STEPS {
            d.undo.remove(0);
        }
        d.undo.push(gridcraft_engine::HistoryEntry { label, wb: since.wb, selection: since.selection });
    }
}

/// What a command gives the font of the chosen cells, whatever they had: the
/// words with looks of their own in them are given it too.
fn font_of(id: &str, params: &Value) -> Looks {
    let none = Looks::default();
    match id {
        "home.bold" => Looks { bold: true, ..none },
        "home.italic" => Looks { italic: true, ..none },
        "home.underline" | "home.doubleUnderline" => Looks { underline: true, ..none },
        "home.strikethrough" => Looks { strike: true, ..none },
        "home.superscript" | "home.subscript" => Looks { vert: true, ..none },
        "home.fontName" => Looks { name: true, ..none },
        "home.fontSize" | "home.increaseFontSize" | "home.decreaseFontSize" => Looks { size: true, ..none },
        "home.fontColor" => Looks { color: true, ..none },
        "home.cellStyle" => Looks::ALL,
        "edit.formatPainter" if params["apply"].is_string() => Looks::ALL,
        "edit.clearFormats" => Looks { plain: true, ..none },
        _ => none,
    }
}

/// The most steps the engine takes back.
const STEPS: usize = 100;

/// A workbook with words in a cell that are still being written, for its
/// draft: as they would go in, or as they are typed where they are no
/// formula yet.
pub fn with_words(wb: &Workbook, at: (u32, u32), words: &str) -> Arc<Workbook> {
    let mut session = Session::new();
    session.add_document(DocState::new(wb.clone(), None, String::new()));
    let cell = CellRef::new(at.0, at.1).a1();
    if session.run("cell.set", json!({"cell": cell, "input": words})).is_err() {
        let _ = session.run("cell.set", json!({"cell": cell, "input": format!("'{words}")}));
    }
    session.active().map_or_else(|| Arc::new(wb.clone()), |d| d.wb.clone())
}

/// A block of the grid as the engine names it. One that runs to the grid's
/// end is whole rows or columns.
pub fn a1(rg: Rg) -> String {
    let end = CellRef::new(rg.r1.min(gridcraft_core::MAX_ROWS - 1), rg.c1.min(gridcraft_core::MAX_COLS - 1));
    RangeRef { start: CellRef::new(rg.r0, rg.c0), end }.a1()
}

#[cfg(test)]
mod tests {
    use file_core::coding::Coding;
    use file_core::table::query::{Filter, Rule};
    use serde_json::json;

    use super::{blank, of_text, Data};

    fn text(t: &str) -> Data {
        Data::new(of_text(t.into(), "csv", Coding::default())).0
    }

    fn column(d: &Data, c: u32) -> Vec<String> {
        (0..d.dims().0).map(|r| d.says(r, c)).collect()
    }

    #[test]
    fn a_filter_shows_some_rows_and_what_is_written_goes_to_them() {
        let mut d = text("name,n\na,1\nb,2\na,3\n");
        let t = d.text_mut().unwrap();
        assert_eq!(t.head, 1);
        t.filters = vec![Filter { col: 0, rule: Rule::Is("a".into()), on: true }];
        t.refilter();
        assert_eq!(column(&d, 1), ["n", "1", "3"]);
        d.put(vec![(2, 1, "30".into())]).unwrap();
        // One past the last row makes a row, which shows.
        d.put(vec![(3, 0, "new".into())]).unwrap();
        assert_eq!(column(&d, 0), ["name", "a", "a", "new"]);
        assert_eq!(d.text().unwrap().table.text(), "name,n\na,1\nb,2\na,30\nnew,\n");
        d.undo(false);
        d.undo(false);
        assert_eq!(d.text().unwrap().table.text(), "name,n\na,1\nb,2\na,3\n");
        assert!(!d.dirty());
    }

    /// The names, the widths and the filters stand beside the table, and
    /// come back with what was done to it.
    #[test]
    fn an_undo_takes_back_what_stands_beside_the_table() {
        let mut d = text("name,city,n\nann,oslo,3\nbob,rome,1\n");
        let state = |d: &Data| { let t = d.text().unwrap(); (t.head, t.cols.clone(), t.filters.clone(), t.table.text()) };
        let t = d.text_mut().unwrap();
        t.cols.get_mut(&1).unwrap().size = Some(200.);
        t.filters = vec![Filter { col: 1, rule: Rule::Is("oslo".into()), on: true }];
        t.refilter();
        let first = state(&d);
        type Change = fn(&mut super::TextData);
        let changes: &[Change] = &[
            |t| t.shift(|c| Some(c + 1), t.head, |t| t.insert_cols(0, 1, |_| Vec::new())),
            |t| t.shift(|c| (c != 1).then(|| c - u32::from(c > 1)), t.head, |t| t.delete_cols(&[1])),
            |t| t.shift(|c| Some(2 - c), t.head, |t| t.reorder_cols(&[2, 1, 0])),
            |t| t.shift(Some, 0, |t| t.delete_rows(&[0])),
            |t| t.shift(|_| None, t.head, |t| t.replace_all(&[vec!["x"]])),
        ];
        for change in changes {
            let t = d.text_mut().unwrap();
            change(t);
            t.refilter();
            let after = state(&d);
            assert_ne!(after, first);
            d.undo(false).unwrap();
            assert_eq!(state(&d), first);
            assert_eq!(column(&d, 0), ["name", "ann"]);
            d.undo(true).unwrap();
            assert_eq!(state(&d), after);
            d.undo(false).unwrap();
        }
        // What was done to them since stays.
        let t = d.text_mut().unwrap();
        t.shift(|c| Some(c + 1), t.head, |t| t.insert_cols(0, 1, |_| Vec::new()));
        t.cols.get_mut(&3).unwrap().size = Some(99.);
        d.undo(false).unwrap();
        assert_eq!(d.text().unwrap().cols[&2].size, Some(99.));
    }

    #[test]
    fn a_workbook_opens_where_it_was_left() {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        d.put(vec![(40, 3, "x".into())]).unwrap();
        let b = d.book_mut().unwrap();
        b.run("selection.set", json!({"cell": "D41"})).unwrap();
        b.left_at(gridcraft_core::CellRef::new(30, 1));
        let bytes = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap();
        let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap();
        let s = wb.sheet(0).unwrap();
        assert_eq!((s.view_active.a1(), s.view_top_left.a1()), ("D41".into(), "B31".into()));
    }

    #[test]
    fn how_far_a_sheet_goes_follows_what_is_written() {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        assert_eq!(d.filled(), (0, 0));
        d.put(vec![(40, 3, "x".into())]).unwrap();
        assert_eq!(d.filled(), (41, 4));
        d.book_mut().unwrap().run("sheet.move", json!({"sheet": 0, "to": 1, "copy": true})).unwrap();
        d.book_mut().unwrap().run("sheet.activate", json!({"sheet": 1})).unwrap();
        d.put(vec![(60, 5, "y".into())]).unwrap();
        assert_eq!(d.filled(), (61, 6));
        d.book_mut().unwrap().run("sheet.activate", json!({"sheet": 0})).unwrap();
        assert_eq!(d.filled(), (41, 4), "another sheet is showing");
        d.book_mut().unwrap().run("sheet.activate", json!({"sheet": 1})).unwrap();
        d.undo(false).unwrap();
        assert_eq!(d.filled(), (41, 4));
    }

    #[test]
    fn many_cells_are_one_step_after_a_hundred_others() {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        for r in 0..104 {
            d.put(vec![(r, 0, r.to_string())]).unwrap();
        }
        d.put((0..5).map(|r| (r, 1, "x".to_string())).collect()).unwrap();
        d.undo(false).unwrap();
        assert_eq!((d.says(0, 1), d.says(4, 1), d.says(103, 0)), (String::new(), String::new(), "103".into()));
        d.undo(false).unwrap();
        assert_eq!((d.says(102, 0), d.says(103, 0)), ("102".into(), String::new()));
        d.undo(true).unwrap();
        d.undo(true).unwrap();
        assert_eq!((d.says(0, 1), d.says(4, 1)), ("x".into(), "x".into()));
    }

    /// Words still being written are in the draft, a formula that is none
    /// yet as its words.
    #[test]
    fn a_draft_has_the_words_being_written() {
        let d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        let wb = d.book().unwrap().wb().clone();
        let says = |words: &str| { let wb = super::with_words(&wb, (1, 1), words); gridcraft_engine::display::cell_text(&wb, wb.sheet(0).unwrap(), gridcraft_core::CellRef::new(1, 1)) };
        assert_eq!((says("=1+2"), says("=SUM("), says("half")), ("3".into(), "=SUM(".into(), "half".into()));
        assert!(!d.dirty());
    }

    #[test]
    fn a_table_saved_as_a_workbook_keeps_its_figures() {
        let table = file_core::table::Table::new("zip|id|n|say\n02134|12345678901234567|1.5|a,b\n10001|7|2|\"c\td\"\n", '|');
        let bytes = gridcraft_engine::io::save_bytes(&super::as_book(&table, 1, "x.xlsx").unwrap(), "x.xlsx").unwrap();
        let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap();
        let s = wb.sheet(0).unwrap();
        let at = |r, c| s.value(gridcraft_core::CellRef::new(r, c));
        let words = |w: &str| gridcraft_core::Value::text(w);
        assert_eq!([at(1, 0), at(2, 0), at(1, 1), at(2, 1)], [words("02134"), words("10001"), words("12345678901234567"), words("7")]);
        assert_eq!((at(1, 2), at(1, 3), at(2, 3)), (gridcraft_core::Value::Number(1.5), words("a,b"), words("c\td")));
        assert_eq!(s.used_range().unwrap().end.col, 3);
    }

    #[test]
    fn a_file_with_nothing_in_it_has_room_to_write_in() {
        let mut d = text("");
        assert_eq!(d.dims(), (40, 10));
        d.put(vec![(1, 2, "x".into())]).unwrap();
        let t = d.text().unwrap();
        assert_eq!((t.table.rows(), t.table.cell(1, 2).into_owned()), (2, "x".to_string()));
        assert_eq!(file_core::table::Table::new(t.table.text(), ',').row(1), ["", "", "x"]);
    }

    /// A Parquet file is written over as one, its columns in the types they
    /// had. A column moved keeps its type, and one that has to take another
    /// is said once.
    #[test]
    fn a_parquet_file_is_changed_like_a_csv() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/every-type-snappy.parquet");
        let mut d = Data::new(super::read(path.as_ref(), None).unwrap()).0;
        let t = d.text_mut().unwrap();
        assert_eq!((t.head, t.holds(0), t.cut()), (1, Some("int8"), None));
        t.table.reorder_cols(&(0..t.table.cols()).rev().collect::<Vec<_>>());
        let last = t.table.cols() as u32 - 1;
        assert_eq!(t.holds(last), Some("int8"));
        assert_eq!(t.as_parquet().unwrap().1, None);
        d.put(vec![(1, last, "400".into())]).unwrap();
        let t = d.text_mut().unwrap();
        let (bytes, said) = t.as_parquet().unwrap();
        assert!(said.is_some_and(|w| w.contains("400")));
        assert_eq!(t.holds(last), Some("int64"));
        assert_eq!(t.as_parquet().unwrap().1, None);
        // A cell emptied has no value, and its column keeps its type.
        d.put(vec![(2, last - 3, String::new())]).unwrap();
        let bytes = { drop(bytes); d.text_mut().unwrap().as_parquet().unwrap().0 };
        let to = std::env::temp_dir().join(format!("file-view-grid-{}.parquet", std::process::id()));
        std::fs::write(&to, bytes).unwrap();
        let again = Data::new(super::read(&to, None).unwrap()).0;
        let _ = std::fs::remove_file(&to);
        assert_eq!(again.text().unwrap().table.text(), d.text().unwrap().table.text());
        assert_eq!((again.says(2, last - 3), again.text().unwrap().holds(last - 3)), (String::new(), Some("int64")));
    }

    #[test]
    fn a_workbook_is_calculated_and_many_cells_are_one_step() {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        d.put(vec![(0, 0, "2".into()), (1, 0, "3".into()), (2, 0, "=SUM(A1:A2)".into())]).unwrap();
        assert_eq!((d.says(2, 0), d.holds(2, 0)), ("5".into(), "=SUM(A1:A2)".into()));
        assert!(d.dirty());
        d.undo(false).unwrap();
        assert_eq!((d.says(0, 0), d.says(2, 0), d.can().0), (String::new(), String::new(), false));
        d.undo(true).unwrap();
        assert_eq!(d.says(2, 0), "5");
    }

    #[test]
    fn a_workbook_keeps_what_it_has_through_a_save() {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        d.put(vec![(0, 0, "京都".into()), (0, 1, "=A1&\"!\"".into())]).unwrap();
        let b = d.book_mut().unwrap();
        b.run("selection.set", json!({"range": "A1"})).unwrap();
        b.run("home.bold", json!({})).unwrap();
        b.run("home.columnWidth", json!({"cols": "A:A", "width": 123.0})).unwrap();
        let bytes = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap();
        let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap();
        let s = wb.sheet(0).unwrap();
        let a1 = gridcraft_core::CellRef::new(0, 0);
        assert!(wb.styles.get(s.style_id(a1)).font.bold);
        assert!((s.col_width(0) - 123.).abs() < 1.);
        assert_eq!(gridcraft_engine::display::cell_text(&wb, s, gridcraft_core::CellRef::new(0, 1)), "京都!");
    }
}
