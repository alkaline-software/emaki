//! Writing a workbook as an XLSX package.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use gridcraft_core::RangeRef;
use gridcraft_formula::quote_sheet;
use gridcraft_model::{CalcMode, CalcSettings, Style, Visibility, Workbook};

use crate::package::ZipOut;
use crate::xml::{esc, esc_attr};
use crate::{IoError, XlsxKind};

pub const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

pub const CT_WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
pub const CT_CHARTSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml";
pub const CT_DRAWING: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
pub const CT_CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
pub const CT_TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
pub const CT_COMMENTS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
pub const CT_VBA: &str = "application/vnd.ms-office.vbaProject";
pub const CT_THREADED_COMMENTS: &str = "application/vnd.ms-excel.threadedcomments+xml";
pub const CT_PERSONS: &str = "application/vnd.ms-excel.person+xml";
pub const REL_THREADED_COMMENT: &str = "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
pub const REL_PERSON: &str = "http://schemas.microsoft.com/office/2017/10/relationships/person";
/// Namespace of the threaded comments and persons parts ([MS-XLSX]).
pub const NS_THREADED: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";

/// A part's relationships.
#[derive(Default)]
pub struct Rels {
    items: Vec<(String, String, String, bool)>,
}

impl Rels {
    /// Adds a relationship of type `kind` (last segment, e.g. `worksheet`); returns its id.
    pub fn add(&mut self, kind: &str, target: &str) -> String {
        let id = self.next();
        let ty = match kind {
            "core-properties" => "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties".to_string(),
            // The VBA project relationship lives in the Microsoft-documented namespace, not the
            // OpenXML one; Excel rejects the file if this type is wrong.
            "vbaProject" => "http://schemas.microsoft.com/office/2006/relationships/vbaProject".to_string(),
            k => format!("{NS_REL}/{k}"),
        };
        self.items.push((id.clone(), ty, target.to_string(), false));
        id
    }
    pub fn add_external(&mut self, kind: &str, target: &str) -> String {
        let id = self.next();
        self.items.push((id.clone(), format!("{NS_REL}/{kind}"), target.to_string(), true));
        id
    }
    /// Adds a Microsoft extension relationship with its complete namespace URI.
    pub fn add_uri(&mut self, ty: &str, target: &str) -> String {
        let id = self.next();
        self.items.push((id.clone(), ty.to_string(), target.to_string(), false));
        id
    }
    /// Adds a relationship with its complete type URI, internal or external (kept content).
    pub fn add_raw(&mut self, ty: &str, target: &str, external: bool) -> String {
        let id = self.next();
        self.items.push((id.clone(), crate::xml::esc_attr(ty), target.to_string(), external));
        id
    }
    /// Adds one under the id it had, before any other is added: what refers to it says that id. (Studio addition.)
    pub fn add_kept(&mut self, id: &str, ty: &str, target: &str, external: bool) {
        self.items.push((crate::xml::esc_attr(id), crate::xml::esc_attr(ty), target.to_string(), external));
    }
    /// An id none has. (Studio change: upstream's was the count alone.)
    fn next(&self) -> String {
        (self.items.len() + 1..).map(|n| format!("rId{n}")).find(|id| !self.items.iter().any(|(i, ..)| i == id)).unwrap_or_default()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn xml(&self) -> String {
        let mut s = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (id, ty, target, ext) in &self.items {
            let _ = write!(
                s,
                "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"{}/>",
                esc_attr(target),
                if *ext { " TargetMode=\"External\"" } else { "" }
            );
        }
        s.push_str("</Relationships>");
        s
    }
}

/// Shared string table being built.
#[derive(Default)]
pub struct Sst {
    list: Vec<String>,
    map: HashMap<String, u32>,
    raw: HashMap<String, u32>,
    pub count: u64,
}

impl Sst {
    /// One written as it is, with the looks of its runs. (Studio addition.)
    pub fn index_raw(&mut self, raw: &str) -> u32 {
        self.count += 1;
        if let Some(&i) = self.raw.get(raw) {
            return i;
        }
        let i = self.list.len() as u32;
        self.list.push(String::new());
        self.raw.insert(raw.to_string(), i);
        i
    }

    pub fn index(&mut self, s: &str) -> u32 {
        self.count += 1;
        if let Some(&i) = self.map.get(s) {
            return i;
        }
        let i = self.list.len() as u32;
        self.list.push(s.to_string());
        self.map.insert(s.to_string(), i);
        i
    }
}

/// Package being assembled.
pub struct Out {
    parts: Vec<(String, Vec<u8>)>,
    overrides: Vec<(String, String)>,
    defaults: BTreeMap<String, String>,
    pub dxfs: Vec<Style>,
    pub sst: Sst,
    pub images: u32,
    pub charts: u32,
    /// References of chartex parts, defined as hidden `_xlchart.v1.N` names.
    pub chart_names: Vec<String>,
    pub drawings: u32,
    pub tables: u32,
    pub comments: u32,
    /// Authors of threaded comments, in first-use order; written to `xl/persons/person.xml`: the name shown, the id, and what else is written of each, the id with it. (Studio change.)
    pub persons: Vec<(String, String, String)>,
    pub table_id: u32,
    pub dynamic_arrays: bool,
    pub needs_calc: bool,
    /// The looks of words that have their own, by where the words are (`kept.rs`). (Studio addition.)
    pub rich: HashMap<usize, String>,
    pub rule_ids: crate::kept::Ids,
    pub cell_pictures: crate::richdata::PicturesOut,
    /// The caches of the slicers, how many of their parts are written, and the numbers the tables were given. (Studio addition.)
    pub slicers: crate::slicers::Plan,
    pub slicer_parts: u32,
    /// The what-if tables of the sheet being written, by the cell each begins at. (Studio addition.)
    pub what_if: HashMap<gridcraft_core::CellRef, String>,
    pub table_ids: HashMap<String, u32>,
    /// Kept (pass-through) parts written so far.
    pub kept: crate::passthrough::KeptOut,
}

impl Out {
    pub fn part(&mut self, name: &str, content_type: Option<&str>, data: Vec<u8>) {
        if let Some(ct) = content_type {
            self.overrides.push((format!("/{name}"), ct.to_string()));
        }
        self.parts.push((name.to_string(), data));
    }
    pub fn default_type(&mut self, ext: &str, ct: &str) {
        self.defaults.entry(ext.to_string()).or_insert_with(|| ct.to_string());
    }
}

/// Id of the i-th person of `xl/persons/person.xml`: a GUID-shaped, deterministic id (the
/// file only needs ids that are unique within it).
pub fn person_guid(i: usize) -> String {
    format!("{{00000000-0000-4000-8002-{:012X}}}", i as u64 & 0xFFFF_FFFF_FFFF)
}

/// `$A$1:$D$20` (or `$1:$3` / `$A:$C`).
pub fn abs_range(r: &RangeRef) -> String {
    let c = |col: u32| gridcraft_core::col_to_letters(col);
    if r.is_full_rows() && !r.is_full_cols() {
        return format!("${}:${}", r.start.row + 1, r.end.row + 1);
    }
    if r.is_full_cols() && !r.is_full_rows() {
        return format!("${}:${}", c(r.start.col), c(r.end.col));
    }
    if r.is_single() {
        return format!("${}${}", c(r.start.col), r.start.row + 1);
    }
    format!("${}${}:${}${}", c(r.start.col), r.start.row + 1, c(r.end.col), r.end.row + 1)
}

pub fn write_xlsx(wb: &Workbook, kind: XlsxKind) -> Result<Vec<u8>, IoError> {
    if wb.sheets.is_empty() {
        return Err(IoError::Format("a workbook needs at least one sheet".into()));
    }
    if wb.sheets.iter().any(|sheet| sheet.cell_pictures.keys().any(|c| sheet.cell(*c).is_some_and(|cell| cell.formula.is_some()))) {
        return Err(IoError::Format("a static cell picture cannot also contain a formula".into()));
    }
    // The file's own differential formats keep their numbers. (Studio addition.)
    let kept_styles = crate::styles::Kept::of(wb);
    let mut out = Out {
        parts: vec![],
        overrides: vec![],
        defaults: BTreeMap::new(),
        dxfs: kept_styles.dxfs.iter().map(|(s, _)| s.clone()).collect(),
        sst: Sst::default(),
        images: 0,
        charts: 0,
        chart_names: vec![],
        drawings: 0,
        tables: 0,
        comments: 0,
        persons: crate::whole::persons(wb),
        table_id: 0,
        dynamic_arrays: false,
        needs_calc: false,
        rich: crate::kept::rich(wb).into_iter().map(|(at, raw)| (at, raw.to_string())).collect(),
        rule_ids: Default::default(),
        cell_pictures: Default::default(),
        slicers: crate::slicers::plan(wb),
        slicer_parts: 0,
        what_if: HashMap::new(),
        table_ids: HashMap::new(),
        kept: Default::default(),
    };
    out.default_type("rels", "application/vnd.openxmlformats-package.relationships+xml");
    out.default_type("xml", "application/xml");

    // Which sheet is active (must be visible), and at least one visible sheet.
    let any_visible = wb.sheets.iter().any(|s| s.visibility == Visibility::Visible);
    let active = if wb.sheets.get(wb.active_sheet).is_some_and(|s| s.visibility == Visibility::Visible) {
        wb.active_sheet
    } else {
        wb.sheets.iter().position(|s| s.visibility == Visibility::Visible).unwrap_or(0)
    };

    let mut wb_rels = Rels::default();
    let mut pivots = crate::pivot::PivotWriter::new(wb);
    let mut sheets_xml = String::new();
    for (i, sheet) in wb.sheets.iter().enumerate() {
        // A sheet that is a chart goes back as one. (Studio addition.)
        let (kind, ct, xml, rels) = match crate::sheet_write::write_chartsheet(wb, i, &mut out) {
            Some((xml, rels)) => ("chartsheet", CT_CHARTSHEET, xml, rels),
            None => {
                let (xml, mut rels) = crate::sheet_write::write_sheet(wb, i, i == active, &mut out);
                pivots.add_sheet(wb, i, &mut out, &mut rels);
                ("worksheet", CT_WORKSHEET, xml, rels)
            }
        };
        out.part(&format!("xl/{kind}s/sheet{}.xml", i + 1), Some(ct), xml.into_bytes());
        if !rels.is_empty() {
            out.part(&format!("xl/{kind}s/_rels/sheet{}.xml.rels", i + 1), None, rels.xml().into_bytes());
        }
        let rid = wb_rels.add(kind, &format!("{kind}s/sheet{}.xml", i + 1));
        let state = match sheet.visibility {
            Visibility::Visible => "",
            _ if !any_visible && i == active => "",
            Visibility::Hidden => " state=\"hidden\"",
            Visibility::VeryHidden => " state=\"veryHidden\"",
        };
        let name: String = sheet.name.chars().take(31).collect();
        let _ = write!(sheets_xml, "<sheet name=\"{}\" sheetId=\"{}\"{state} r:id=\"{rid}\"/>", esc_attr(&name), i + 1);
    }

    // Defined names, then print areas and titles.
    let said_names: HashMap<&str, &str> = wb.preserved.iter().flat_map(|p| &p.elements).filter(|e| e.slot.starts_with("name:")).map(|e| (e.slot.as_str(), e.xml.as_str())).collect();
    let mut names = String::new();
    let mut seen = std::collections::HashSet::new();
    for n in &wb.names {
        if n.name.is_empty() || !seen.insert((n.name.to_ascii_lowercase(), n.scope)) {
            continue;
        }
        if let Some(sc) = n.scope
            && sc >= wb.sheets.len()
        {
            continue;
        }
        let _ = write!(names, "<definedName name=\"{}\"", esc_attr(&n.name));
        if let Some(sc) = n.scope {
            let _ = write!(names, " localSheetId=\"{sc}\"");
        }
        if n.hidden {
            names.push_str(" hidden=\"1\"");
        }
        if !n.comment.is_empty() {
            let _ = write!(names, " comment=\"{}\"", esc_attr(&n.comment));
        }
        if let Some(more) = said_names.get(format!("name:{n:?}@").as_str()) {
            names.push_str(more);
        }
        let _ = write!(names, ">{}</definedName>", esc(&crate::fmla::text_to_file(&n.formula)));
    }
    let (slicer_names, slicer_ext) = crate::slicers::write_caches(wb, &pivots, &mut out, &mut wb_rels);
    for n in &slicer_names {
        let _ = write!(names, "<definedName name=\"{}\">#N/A</definedName>", esc_attr(n));
    }
    for (i, f) in out.chart_names.iter().enumerate() {
        let _ = write!(
            names,
            "<definedName name=\"{}{i}\" hidden=\"1\">{}</definedName>",
            crate::chartex::NAME_PREFIX,
            esc(&crate::fmla::text_to_file(f))
        );
    }
    for (i, sheet) in wb.sheets.iter().enumerate() {
        let q = quote_sheet(&sheet.name);
        // Excel keeps the cells a filter is on as a name, which it needs to tell them for a filter. (Studio addition.)
        if let Some(af) = &sheet.autofilter {
            let _ = write!(names, "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"{i}\" hidden=\"1\">{}!{}</definedName>", esc(&q), abs_range(&af.range));
        }
        if let Some(pa) = &sheet.print.print_area {
            let more: String = crate::whole::Were::of(sheet).same("areas", pa, None).map(|x| x.split(',').map(|r| format!(",{}!{r}", esc(&q))).collect()).unwrap_or_default();
            let _ = write!(names, "<definedName name=\"_xlnm.Print_Area\" localSheetId=\"{i}\">{}!{}{more}</definedName>", esc(&q), abs_range(pa));
        }
        let mut titles = vec![];
        if let Some((c0, c1)) = sheet.print.title_cols {
            titles.push(format!("{q}!{}", abs_range(&RangeRef::cols(c0.min(c1), c0.max(c1)))));
        }
        if let Some((r0, r1)) = sheet.print.title_rows {
            titles.push(format!("{q}!{}", abs_range(&RangeRef::rows(r0.min(r1), r0.max(r1)))));
        }
        if !titles.is_empty() {
            let _ = write!(names, "<definedName name=\"_xlnm.Print_Titles\" localSheetId=\"{i}\">{}</definedName>", esc(&titles.join(",")));
        }
    }

    // What the file says of the workbook beside what the model holds. (Studio addition.)
    let said = crate::whole::Said::book(wb);
    let more = |way: &[&str], known: &[&str]| -> String {
        let at = said.as_ref().and_then(|x| x.child(way.first()?)).and_then(|e| e.path(way.get(1..)?));
        at.map(|e| crate::whole::but(e, known)).unwrap_or_default()
    };
    let as_it_was = |name: &str| said.as_ref().and_then(|x| x.raw(name)).unwrap_or_default();
    let mut w = format!("{XML_DECL}<workbook xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_REL}\">");
    for name in ["fileVersion", "fileSharing"] {
        w.push_str(&as_it_was(name));
    }
    let _ = write!(w, "<workbookPr{}{}/>", if wb.date_system == gridcraft_core::DateSystem::D1904 { " date1904=\"1\"" } else { "" }, more(&["workbookPr"], &["date1904"]));
    if wb.protected_structure {
        let pw = wb.structure_password.as_ref().map(|h| crate::sheet_write::password_attrs(h, "workbook")).unwrap_or_default();
        let _ = write!(w, "<workbookProtection{pw} lockStructure=\"1\"/>");
    }
    let first = more(&["bookViews", "workbookView"], &["activeTab", "firstSheet"]);
    let _ = write!(w, "<bookViews><workbookView{first} activeTab=\"{active}\"/></bookViews><sheets>{sheets_xml}</sheets>");
    w.push_str(&as_it_was("functionGroups"));
    w.push_str(&crate::passthrough::write_workbook(wb, &mut wb_rels, &mut out));
    if !names.is_empty() {
        let _ = write!(w, "<definedNames>{names}</definedNames>");
    }
    w.push_str("<calcPr calcId=\"191029\"");
    match wb.calc.mode {
        CalcMode::Automatic => {}
        CalcMode::Manual => w.push_str(" calcMode=\"manual\""),
        CalcMode::AutomaticExceptTables => w.push_str(" calcMode=\"autoNoTable\""),
    }
    // CT_CalcPr defaults: iterate off, 100 iterations, 0.001 maximum change. The limits are kept
    // while iteration is off, as Options keeps them.
    let calc = &wb.calc;
    if calc.iterative {
        w.push_str(" iterate=\"1\"");
    }
    if calc.iterative || calc.max_iterations != CalcSettings::DEFAULT_ITERATIONS {
        let _ = write!(w, " iterateCount=\"{}\"", calc.max_iterations);
    }
    if calc.iterative || calc.max_change != CalcSettings::DEFAULT_CHANGE {
        let _ = write!(w, " iterateDelta=\"{}\"", crate::xml::num(calc.max_change));
    }
    if wb.calc.precision_as_displayed {
        w.push_str(" fullPrecision=\"0\"");
    }
    if out.needs_calc {
        w.push_str(" fullCalcOnLoad=\"1\"");
    }
    w.push_str(&more(&["calcPr"], &["calcId", "calcMode", "iterate", "iterateCount", "iterateDelta", "fullPrecision", "fullCalcOnLoad", "calcCompleted"]));
    w.push_str("/>");
    w.push_str(&as_it_was("oleSize"));
    w.push_str(&as_it_was("customWorkbookViews"));
    w.push_str(&pivots.workbook_xml(&mut wb_rels));
    for name in ["webPublishing", "fileRecoveryPr", "webPublishObjects"] {
        w.push_str(&as_it_was(name));
    }
    let ext = slicer_ext + &crate::whole::book_exts(said.as_ref());
    if !ext.is_empty() {
        let _ = write!(w, "<extLst>{ext}</extLst>");
    }
    w.push_str("</workbook>");

    // Workbook-level parts.
    let (styles, fmt_ids) = crate::styles::write_styles(wb, &out.dxfs, &pivots.number_formats(wb), &kept_styles);
    pivots.finish(wb, &mut out, &|code: &str| crate::tables::builtin_id(code).or_else(|| fmt_ids.get(code).copied()));
    out.part("xl/styles.xml", Some("application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"), styles.into_bytes());
    wb_rels.add("styles", "styles.xml");
    if wb.styles.iter().any(|(_, st)| st.num_fmt.as_str() == "checkbox") {
        use crate::feature_bags as fpb;
        out.part(fpb::PART, Some(fpb::CONTENT_TYPE), fpb::checkbox_part().into_bytes());
        wb_rels.add_uri(fpb::REL, "featurePropertyBag/featurePropertyBag.xml");
    }
    out.part(
        "xl/theme/theme1.xml",
        Some("application/vnd.openxmlformats-officedocument.theme+xml"),
        crate::whole::theme(wb),
    );
    let theme_rels = crate::whole::theme_rels(wb);
    if !theme_rels.is_empty() {
        let xml = crate::passthrough::part_rels_xml(theme_rels, &out.kept.book);
        out.part("xl/theme/_rels/theme1.xml.rels", None, xml.into_bytes());
    }
    wb_rels.add("theme", "theme/theme1.xml");
    let mut sst = format!("{XML_DECL}<sst xmlns=\"{NS_MAIN}\" count=\"{}\" uniqueCount=\"{}\">", out.sst.count, out.sst.list.len());
    let raws: HashMap<u32, &String> = out.sst.raw.iter().map(|(raw, i)| (*i, raw)).collect();
    for (i, t) in out.sst.list.iter().enumerate() {
        match raws.get(&(i as u32)) {
            Some(raw) => sst.push_str(raw),
            None => {
                let _ = write!(sst, "<si>{}</si>", crate::xml::t_el(t));
            }
        }
    }
    sst.push_str("</sst>");
    out.part("xl/sharedStrings.xml", Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"), sst.into_bytes());
    wb_rels.add("sharedStrings", "sharedStrings.xml");
    if !out.cell_pictures.is_empty() {
        crate::richdata::write(&mut out, &mut wb_rels)?;
    } else if out.dynamic_arrays {
        out.part(
            "xl/metadata.xml",
            Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"),
            METADATA.as_bytes().to_vec(),
        );
        wb_rels.add("sheetMetadata", "metadata.xml");
    }
    if !out.persons.is_empty() {
        let mut x = format!("{XML_DECL}<personList xmlns=\"{NS_THREADED}\" xmlns:x=\"{NS_MAIN}\">");
        for (name, _, more) in &out.persons {
            let _ = write!(x, "<person displayName=\"{}\"{more}/>", esc_attr(name));
        }
        x.push_str("</personList>");
        out.part("xl/persons/person.xml", Some(CT_PERSONS), x.into_bytes());
        wb_rels.add_uri(REL_PERSON, "persons/person.xml");
    }
    out.part("xl/workbook.xml", Some(kind.main_content_type()), w.into_bytes());
    // A macro-free package can't hold a VBA project (Excel refuses such a file).
    if let Some(data) = wb.vba_project.as_ref().filter(|_| kind.is_macro_enabled()) {
        wb_rels.add("vbaProject", "vbaProject.bin");
        out.part("xl/vbaProject.bin", Some(CT_VBA), data.clone());
    }
    out.part("xl/_rels/workbook.xml.rels", None, wb_rels.xml().into_bytes());

    // Document properties.
    let p = &wb.props;
    let ours: Vec<(&str, String)> = [("dc:title", &p.title), ("dc:subject", &p.subject), ("dc:creator", &p.author), ("cp:keywords", &p.keywords), ("dc:description", &p.description)]
        .into_iter()
        .map(|(tag, v)| (tag, if v.is_empty() { String::new() } else { format!("<{tag}>{}</{tag}>", esc(v)) }))
        .collect();
    let mut core = format!(
        "{XML_DECL}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">"
    );
    for (tag, v) in [
        ("dc:title", &p.title),
        ("dc:subject", &p.subject),
        ("dc:creator", &p.author),
        ("cp:keywords", &p.keywords),
        ("dc:description", &p.description),
    ] {
        if !v.is_empty() {
            let _ = write!(core, "<{tag}>{}</{tag}>", esc(v));
        }
    }
    core.push_str("</cp:coreProperties>");
    // The file's own with ours in its place: who saved it last, when it was made. (Studio addition.)
    if let Some(x) = crate::whole::props(wb, crate::whole::CORE, &ours, &[]) {
        core = format!("{XML_DECL}{x}");
    }
    out.part("docProps/core.xml", Some("application/vnd.openxmlformats-package.core-properties+xml"), core.into_bytes());
    let mut app = String::from(XML_DECL);
    app.push_str("<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>GridCraft</Application>");
    if !p.company.is_empty() {
        let _ = write!(app, "<Company>{}</Company>", esc(&p.company));
    }
    app.push_str("</Properties>");
    let company = if p.company.is_empty() { String::new() } else { format!("<Company>{}</Company>", esc(&p.company)) };
    // The list of its sheets is what it was made with, and Excel makes it anew. (Studio addition.)
    if let Some(x) = crate::whole::props(wb, crate::whole::APP, &[("Company", company)], &["HeadingPairs", "TitlesOfParts"]) {
        app = format!("{XML_DECL}{x}");
    }
    out.part("docProps/app.xml", Some("application/vnd.openxmlformats-officedocument.extended-properties+xml"), app.into_bytes());
    let mut root = Rels::default();
    root.add("officeDocument", "xl/workbook.xml");
    root.add("core-properties", "docProps/core.xml");
    root.add("extended-properties", "docProps/app.xml");
    crate::passthrough::write_package_rels(&mut root, &mut out);
    out.part("_rels/.rels", None, root.xml().into_bytes());

    // Content types first, then the parts in creation order.
    let mut ct = format!("{XML_DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">");
    for (ext, t) in &out.defaults {
        // Kept parts bring their content types (and extensions) from the input file: escape them.
        let _ = write!(ct, "<Default Extension=\"{}\" ContentType=\"{}\"/>", esc_attr(ext), esc_attr(t));
    }
    for (part, t) in &out.overrides {
        let _ = write!(ct, "<Override PartName=\"{}\" ContentType=\"{}\"/>", esc_attr(part), esc_attr(t));
    }
    ct.push_str("</Types>");
    let mut zip = ZipOut::new();
    zip.add("[Content_Types].xml", ct.as_bytes())?;
    // Conventional order: rels, docProps, workbook, the rest.
    let rank = |n: &str| match n {
        "_rels/.rels" => 0,
        n if n.starts_with("docProps/") => 1,
        "xl/workbook.xml" => 2,
        "xl/_rels/workbook.xml.rels" => 3,
        _ => 4,
    };
    let mut parts = std::mem::take(&mut out.parts);
    parts.sort_by_key(|(n, _)| rank(n));
    for (name, data) in &parts {
        zip.add(name, data)?;
    }
    zip.finish()
}

/// Cell metadata declaring dynamic-array formulas (MS-XLSX `XLDAPR`).
const METADATA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<metadata xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\"><metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/></metadataTypes><futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst><ext uri=\"{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}\"><xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk></futureMetadata><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata></metadata>";
