//! `styles.xml`: reading cell formats and differential formats into model styles, and writing
//! the workbook's style table.

use std::collections::HashMap;
use std::fmt::Write as _;

use gridcraft_model::style::Protection;
use gridcraft_model::{
    Alignment, BorderLine, BorderStyle, Borders, Color, Face, Fill, Font, FontScheme, HAlign, NumFmt, PatternType, Style, Underline, VAlign, VertAlign, Workbook,
};

use crate::tables::{INDEXED, builtin_format, builtin_id};
use crate::xml::{El, esc_attr, num};

// ---------------------------------------------------------------- reading

/// Styles read from a file.
#[derive(Debug, Default)]
pub struct StylesIn {
    /// Cell formats (`cellXfs`) in file order.
    pub xfs: Vec<Style>,
    /// Differential formats (`dxfs`) in file order.
    pub dxfs: Vec<Style>,
    pub palette: Vec<u32>,
    /// Named cell styles (`cellStyles` with their `cellStyleXfs`).
    pub named: Vec<(String, Style)>,
    /// Custom number formats (`numFmts`) by id.
    pub num_fmts: HashMap<u32, String>,
}

/// What a file's styles say beside what the model holds, for the writer: the differential formats as they are and in their order, which what is kept of a table or a chart numbers them by, the numbers of its own number formats, the named styles' own words, its styles of tables, its colors. (Studio addition.)
#[derive(Default)]
pub struct Kept {
    pub dxfs: Vec<(Style, String)>,
    num_fmts: Vec<(u32, String)>,
    /// By the name: what else its `cellStyle` and its format say.
    named: HashMap<String, (String, String)>,
    order: Vec<String>,
    /// What an Excel in another language calls the style every cell begins with.
    normal: Option<String>,
    table_styles: Option<String>,
    colors: Option<String>,
    ext: Option<String>,
}

impl Kept {
    pub fn of(wb: &Workbook) -> Kept {
        let Some(raw) = crate::whole::part(wb.preserved.as_deref(), crate::whole::STYLES) else { return Kept::default() };
        let Ok(root) = crate::xml::parse(raw.as_bytes()) else { return Kept::default() };
        let all = read_styles(&root, &[]);
        let raws = crate::kept::children(raw).unwrap_or_default();
        let one = |name: &str| raws.iter().find(|(n, _)| n == name).map(|(_, x)| crate::whole::bare(x));
        let dxfs = one("dxfs").and_then(|x| crate::kept::children(&x)).unwrap_or_default();
        let mut num_fmts: Vec<(u32, String)> = all.num_fmts.into_iter().filter(|(id, _)| *id >= 164).collect();
        num_fmts.sort();
        let xfs: Vec<&El> = root.child("cellStyleXfs").map(|x| x.kids("xf").collect()).unwrap_or_default();
        let (mut named, mut order, mut normal) = (HashMap::new(), vec![], None);
        for c in root.child("cellStyles").into_iter().flat_map(|x| x.kids("cellStyle")) {
            let Some(name) = c.attr("name") else { continue };
            if c.attr("builtinId") == Some("0") && normal.is_none() {
                normal = Some(name.to_string());
            }
            let xf = c.attr_u32("xfId").and_then(|i| xfs.get(i as usize));
            let applies = xf.map(|x| crate::whole::but(x, &["numFmtId", "fontId", "fillId", "borderId", "xfId"])).unwrap_or_default();
            order.push(name.to_string());
            named.insert(name.to_string(), (crate::whole::but(c, &["name", "xfId", "uid"]), applies));
        }
        let dxfs = if dxfs.len() == all.dxfs.len() { all.dxfs.into_iter().zip(dxfs.into_iter().map(|(_, x)| x)).collect() } else { vec![] };
        Kept { dxfs, num_fmts, named, order, normal, table_styles: one("tableStyles"), colors: one("colors"), ext: one("extLst") }
    }
}

pub fn read_color(e: &El, palette: &[u32]) -> Color {
    if e.flag("auto", false) {
        return Color::Auto;
    }
    if let Some(rgb) = e.attr("rgb") {
        return Color::from_hex(rgb).unwrap_or(Color::Auto);
    }
    if let Some(t) = e.attr_u32("theme") {
        if t > 11 {
            return Color::Auto;
        }
        let tint = e.attr_f64("tint").map(|v| (v * 1000.0).round().clamp(-1000.0, 1000.0) as i16).unwrap_or(0);
        return Color::Theme(t as u8, tint);
    }
    if let Some(i) = e.attr_u32("indexed") {
        return palette.get(i as usize).map(|&c| Color::Rgb(c)).unwrap_or(Color::Auto);
    }
    Color::Auto
}

fn opt_color(e: Option<&El>, palette: &[u32]) -> Color {
    e.map(|e| read_color(e, palette)).unwrap_or(Color::Auto)
}

/// `<b/>`-style boolean property elements: present means true unless `val` says otherwise.
fn bool_prop(e: &El, name: &str) -> bool {
    e.child(name).is_some_and(|c| c.flag("val", true))
}

pub fn read_font(e: &El, palette: &[u32]) -> Font {
    let mut f = Font::default();
    if let Some(n) = e.child("name").or_else(|| e.child("rFont")).and_then(|n| n.attr("val")) {
        f.name = n.to_string();
    }
    if let Some(sz) = e.child("sz").and_then(|s| s.attr_f64("val")) {
        f.size = sz.clamp(1.0, 409.0) as f32;
    }
    f.bold = bool_prop(e, "b");
    f.italic = bool_prop(e, "i");
    f.strike = bool_prop(e, "strike");
    if let Some(u) = e.child("u") {
        f.underline = match u.attr("val").unwrap_or("single") {
            "double" => Underline::Double,
            "singleAccounting" => Underline::SingleAccounting,
            "doubleAccounting" => Underline::DoubleAccounting,
            "none" => Underline::None,
            _ => Underline::Single,
        };
    }
    if let Some(v) = e.child_val("vertAlign") {
        f.vert = match v {
            "superscript" => VertAlign::Superscript,
            "subscript" => VertAlign::Subscript,
            _ => VertAlign::Baseline,
        };
    }
    f.color = opt_color(e.child("color"), palette);
    // Text 1 (dk1) is what "automatic" font colour means in practice.
    if f.color == Color::Theme(1, 0) {
        f.color = Color::Auto;
    }
    // (Studio addition.)
    if e.child("name").or_else(|| e.child("rFont")).is_some() {
        let small = |name: &str| e.child(name).and_then(|x| x.attr_u32("val")).map(|v| v.min(255) as u8);
        let face = Face {
            of: f.name.clone(),
            family: small("family"),
            charset: small("charset"),
            scheme: match e.child_val("scheme") {
                Some("major") => FontScheme::Major,
                Some("minor") => FontScheme::Minor,
                _ => FontScheme::None,
            },
            outline: bool_prop(e, "outline"),
            shadow: bool_prop(e, "shadow"),
        };
        // What every font here is written with says nothing.
        if face != (Face { of: f.name.clone(), family: Some(2), ..Default::default() }) {
            f.face = Some(Box::new(face));
        }
    }
    f
}

fn pattern_from(s: &str) -> PatternType {
    match s {
        "solid" => PatternType::Solid,
        "mediumGray" => PatternType::Gray50,
        "darkGray" => PatternType::Gray75,
        "lightGray" => PatternType::Gray25,
        "gray125" => PatternType::Gray125,
        "gray0625" => PatternType::Gray0625,
        "darkHorizontal" => PatternType::DarkHorizontal,
        "darkVertical" => PatternType::DarkVertical,
        "darkDown" => PatternType::DarkDown,
        "darkUp" => PatternType::DarkUp,
        "darkGrid" => PatternType::DarkGrid,
        "darkTrellis" => PatternType::DarkTrellis,
        "lightHorizontal" => PatternType::LightHorizontal,
        "lightVertical" => PatternType::LightVertical,
        "lightDown" => PatternType::LightDown,
        "lightUp" => PatternType::LightUp,
        "lightGrid" => PatternType::LightGrid,
        "lightTrellis" => PatternType::LightTrellis,
        _ => PatternType::None,
    }
}

fn pattern_name(p: PatternType) -> &'static str {
    match p {
        PatternType::None => "none",
        PatternType::Solid => "solid",
        PatternType::Gray50 => "mediumGray",
        PatternType::Gray75 => "darkGray",
        PatternType::Gray25 => "lightGray",
        PatternType::Gray125 => "gray125",
        PatternType::Gray0625 => "gray0625",
        PatternType::DarkHorizontal => "darkHorizontal",
        PatternType::DarkVertical => "darkVertical",
        PatternType::DarkDown => "darkDown",
        PatternType::DarkUp => "darkUp",
        PatternType::DarkGrid => "darkGrid",
        PatternType::DarkTrellis => "darkTrellis",
        PatternType::LightHorizontal => "lightHorizontal",
        PatternType::LightVertical => "lightVertical",
        PatternType::LightDown => "lightDown",
        PatternType::LightUp => "lightUp",
        PatternType::LightGrid => "lightGrid",
        PatternType::LightTrellis => "lightTrellis",
    }
}

/// A `<fill>`. In differential formats a solid fill's colour is the *background* colour and the
/// pattern type may be omitted.
pub fn read_fill(e: &El, palette: &[u32], dxf: bool) -> Fill {
    if let Some(p) = e.child("patternFill") {
        let fg = opt_color(p.child("fgColor"), palette);
        let bg = opt_color(p.child("bgColor"), palette);
        let pt = p.attr("patternType");
        if dxf && (pt.is_none() || pt == Some("solid")) {
            let c = if bg != Color::Auto { bg } else { fg };
            if c == Color::Auto && pt.is_none() {
                return Fill::default();
            }
            return Fill::solid(c);
        }
        let pattern = pattern_from(pt.unwrap_or("none"));
        if pattern == PatternType::None {
            return Fill::default();
        }
        return Fill { pattern, fg, bg };
    }
    if let Some(g) = e.child("gradientFill") {
        // Approximated by the first stop's colour.
        if let Some(c) = g.kids("stop").next().and_then(|s| s.child("color")) {
            return Fill::solid(read_color(c, palette));
        }
    }
    Fill::default()
}

fn border_style(s: &str) -> BorderStyle {
    match s {
        "thin" => BorderStyle::Thin,
        "medium" => BorderStyle::Medium,
        "thick" => BorderStyle::Thick,
        "dashed" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        "double" => BorderStyle::Double,
        "hair" => BorderStyle::Hair,
        "mediumDashed" => BorderStyle::MediumDashed,
        "dashDot" => BorderStyle::DashDot,
        "mediumDashDot" => BorderStyle::MediumDashDot,
        "dashDotDot" => BorderStyle::DashDotDot,
        "mediumDashDotDot" => BorderStyle::MediumDashDotDot,
        "slantDashDot" => BorderStyle::SlantDashDot,
        _ => BorderStyle::None,
    }
}

fn border_style_name(s: BorderStyle) -> &'static str {
    match s {
        BorderStyle::None => "none",
        BorderStyle::Thin => "thin",
        BorderStyle::Medium => "medium",
        BorderStyle::Thick => "thick",
        BorderStyle::Dashed => "dashed",
        BorderStyle::Dotted => "dotted",
        BorderStyle::Double => "double",
        BorderStyle::Hair => "hair",
        BorderStyle::MediumDashed => "mediumDashed",
        BorderStyle::DashDot => "dashDot",
        BorderStyle::MediumDashDot => "mediumDashDot",
        BorderStyle::DashDotDot => "dashDotDot",
        BorderStyle::MediumDashDotDot => "mediumDashDotDot",
        BorderStyle::SlantDashDot => "slantDashDot",
    }
}

fn read_line(e: Option<&El>, palette: &[u32]) -> BorderLine {
    let Some(e) = e else { return BorderLine::default() };
    let style = border_style(e.attr("style").unwrap_or("none"));
    if style == BorderStyle::None {
        return BorderLine::default();
    }
    BorderLine { style, color: opt_color(e.child("color"), palette) }
}

pub fn read_border(e: &El, palette: &[u32]) -> Borders {
    let diag = read_line(e.child("diagonal"), palette);
    Borders {
        left: read_line(e.child("left").or_else(|| e.child("start")), palette),
        right: read_line(e.child("right").or_else(|| e.child("end")), palette),
        top: read_line(e.child("top"), palette),
        bottom: read_line(e.child("bottom"), palette),
        diag_down: if e.flag("diagonalDown", false) { diag } else { BorderLine::default() },
        diag_up: if e.flag("diagonalUp", false) { diag } else { BorderLine::default() },
    }
}

fn read_alignment(a: &El) -> Alignment {
    let mut al = Alignment {
        h: match a.attr("horizontal").unwrap_or("general") {
            "left" => HAlign::Left,
            "center" => HAlign::Center,
            "right" => HAlign::Right,
            "fill" => HAlign::Fill,
            "justify" => HAlign::Justify,
            "centerContinuous" => HAlign::CenterAcross,
            "distributed" => HAlign::Distributed,
            _ => HAlign::General,
        },
        v: match a.attr("vertical").unwrap_or("bottom") {
            "top" => VAlign::Top,
            "center" => VAlign::Center,
            "justify" => VAlign::Justify,
            "distributed" => VAlign::Distributed,
            _ => VAlign::Bottom,
        },
        wrap: a.flag("wrapText", false),
        shrink: a.flag("shrinkToFit", false),
        indent: a.attr_u32("indent").unwrap_or(0).min(250) as u8,
        rotation: 0,
        reading: a.attr_u32("readingOrder").unwrap_or(0).min(2) as u8,
        justify_last: a.flag("justifyLastLine", false),
    };
    if let Some(r) = a.attr_i64("textRotation") {
        al.rotation = match r {
            0..=90 => r as i16,
            91..=180 => -((r - 90) as i16),
            255 => 255,
            _ => 0,
        };
    }
    al
}

fn read_protection(p: &El) -> Protection {
    Protection { locked: p.flag("locked", true), hidden: p.flag("hidden", false) }
}

fn num_fmt_code(id: u32, custom: &HashMap<u32, String>) -> NumFmt {
    if let Some(c) = custom.get(&id) {
        return NumFmt::new(c);
    }
    NumFmt::new(builtin_format(id).unwrap_or("General"))
}

fn read_xf(xf: &El, fonts: &[Font], fills: &[Fill], borders: &[Borders], fmts: &HashMap<u32, String>, checkboxes: &[bool]) -> Style {
    let mut s = Style::default();
    if let Some(f) = xf.attr_u32("fontId").and_then(|i| fonts.get(i as usize)) {
        s.font = f.clone();
    } else if let Some(f) = fonts.first() {
        s.font = f.clone();
    }
    if let Some(f) = xf.attr_u32("fillId").and_then(|i| fills.get(i as usize)) {
        s.fill = *f;
    }
    if let Some(b) = xf.attr_u32("borderId").and_then(|i| borders.get(i as usize)) {
        s.borders = *b;
    }
    s.num_fmt = num_fmt_code(xf.attr_u32("numFmtId").unwrap_or(0), fmts);
    // A checkbox cell control (Insert › Checkbox) is a feature-property-bag complement on the xf.
    if crate::feature_bags::xf_is_checkbox(xf, checkboxes) {
        s.num_fmt = NumFmt::new("checkbox");
    }
    if let Some(a) = xf.child("alignment") {
        s.align = read_alignment(a);
    }
    if let Some(p) = xf.child("protection") {
        s.protection = read_protection(p);
    }
    if xf.flag("quotePrefix", false) {
        s.say(|m| m.quoted = true);
    }
    s
}

/// `checkboxes`: for each `xfComplement` index, whether it is a checkbox (see
/// [`crate::feature_bags::checkbox_complements`]); empty when the file has no feature property bags.
pub fn read_styles(root: &El, checkboxes: &[bool]) -> StylesIn {
    let mut palette: Vec<u32> = INDEXED.to_vec();
    if let Some(ix) = root.path(&["colors", "indexedColors"]) {
        let custom: Vec<u32> = ix
            .kids("rgbColor")
            .map(|c| match read_color(c, &INDEXED) {
                Color::Rgb(v) => v,
                _ => 0,
            })
            .collect();
        if !custom.is_empty() {
            palette = custom;
        }
    }
    let mut fmts = HashMap::new();
    if let Some(n) = root.child("numFmts") {
        for f in n.kids("numFmt") {
            if let (Some(id), Some(code)) = (f.attr_u32("numFmtId"), f.attr("formatCode")) {
                fmts.insert(id, code.to_string());
            }
        }
    }
    let fonts: Vec<Font> = root.child("fonts").map(|f| f.kids("font").map(|e| read_font(e, &palette)).collect()).unwrap_or_default();
    let fills: Vec<Fill> = root.child("fills").map(|f| f.kids("fill").map(|e| read_fill(e, &palette, false)).collect()).unwrap_or_default();
    let borders: Vec<Borders> = root.child("borders").map(|f| f.kids("border").map(|e| read_border(e, &palette)).collect()).unwrap_or_default();
    // The named style a format is of, and a fill of several colors as it is written. (Studio addition.)
    let styled: HashMap<u32, &str> = root
        .child("cellStyles")
        .into_iter()
        .flat_map(|c| c.kids("cellStyle"))
        .filter(|c| c.attr("builtinId") != Some("0") && c.attr("name") != Some("Normal"))
        .filter_map(|c| Some((c.attr_u32("xfId")?, c.attr("name")?)))
        .collect();
    let mut fades: HashMap<u32, String> = HashMap::new();
    for (i, f) in root.child("fills").into_iter().flat_map(|f| f.kids("fill")).enumerate() {
        if f.child("gradientFill").is_some() {
            fades.insert(i as u32, crate::kept::string_xml(f));
        }
    }
    let more = |xf: &El, mut s: Style| {
        if let Some(raw) = xf.attr_u32("fillId").and_then(|i| fades.get(&i)) {
            let fill = s.fill;
            s.say(|m| m.gradient = Some((fill, raw.clone())));
        }
        if let Some(name) = xf.attr_u32("xfId").and_then(|i| styled.get(&i)) {
            s.say(|m| m.named = Some(name.to_string()));
        }
        s
    };
    let xfs = root
        .child("cellXfs")
        .map(|x| x.kids("xf").map(|xf| more(xf, read_xf(xf, &fonts, &fills, &borders, &fmts, checkboxes))).collect())
        .unwrap_or_default();
    let style_xfs: Vec<Style> =
        root.child("cellStyleXfs").map(|x| x.kids("xf").map(|xf| read_xf(xf, &fonts, &fills, &borders, &fmts, &[])).collect()).unwrap_or_default();
    let mut named = Vec::new();
    if let Some(cs) = root.child("cellStyles") {
        for c in cs.kids("cellStyle") {
            if let (Some(name), Some(s)) = (c.attr("name"), c.attr_u32("xfId").and_then(|i| style_xfs.get(i as usize)))
                && name != "Normal"
                // Under another language's name it is the same one, and it was written twice. (Studio change.)
                && c.attr("builtinId") != Some("0")
            {
                named.push((name.to_string(), s.clone()));
            }
        }
    }
    let dxfs = root
        .child("dxfs")
        .map(|d| {
            d.kids("dxf")
                .map(|x| {
                    let mut s = Style::default();
                    if let Some(f) = x.child("font") {
                        let f = read_font(f, &palette);
                        // Differential fonts rarely name a face; keep the default face and size.
                        s.font = Font { name: s.font.name.clone(), size: s.font.size, face: None, ..f };
                    }
                    if let Some(n) = x.child("numFmt") {
                        if let Some(code) = n.attr("formatCode") {
                            s.num_fmt = NumFmt::new(code);
                        } else if let Some(id) = n.attr_u32("numFmtId") {
                            s.num_fmt = num_fmt_code(id, &fmts);
                        }
                    }
                    if let Some(f) = x.child("fill") {
                        s.fill = read_fill(f, &palette, true);
                    }
                    if let Some(b) = x.child("border") {
                        s.borders = read_border(b, &palette);
                    }
                    if let Some(a) = x.child("alignment") {
                        s.align = read_alignment(a);
                    }
                    if let Some(p) = x.child("protection") {
                        s.protection = read_protection(p);
                    }
                    s
                })
                .collect()
        })
        .unwrap_or_default();
    StylesIn { xfs, dxfs, palette, named, num_fmts: fmts }
}

// ---------------------------------------------------------------- writing

pub fn color_attrs(c: &Color) -> String {
    match *c {
        Color::Auto => "auto=\"1\"".into(),
        Color::Rgb(v) => format!("rgb=\"FF{:06X}\"", v & 0xFFFFFF),
        Color::Theme(i, t) => {
            if t == 0 {
                format!("theme=\"{i}\"")
            } else {
                format!("theme=\"{i}\" tint=\"{}\"", num(t as f64 / 1000.0))
            }
        }
    }
}

pub(crate) fn font_xml(f: &Font, dxf: bool) -> String {
    let mut s = String::from("<font>");
    if f.bold {
        s.push_str("<b/>");
    }
    if f.italic {
        s.push_str("<i/>");
    }
    if f.strike {
        s.push_str("<strike/>");
    }
    // (Studio addition.)
    if f.face.as_ref().is_some_and(|x| x.outline) {
        s.push_str("<outline/>");
    }
    if f.face.as_ref().is_some_and(|x| x.shadow) {
        s.push_str("<shadow/>");
    }
    match f.underline {
        Underline::None => {}
        Underline::Single => s.push_str("<u/>"),
        Underline::Double => s.push_str("<u val=\"double\"/>"),
        Underline::SingleAccounting => s.push_str("<u val=\"singleAccounting\"/>"),
        Underline::DoubleAccounting => s.push_str("<u val=\"doubleAccounting\"/>"),
    }
    match f.vert {
        VertAlign::Baseline => {}
        VertAlign::Superscript => s.push_str("<vertAlign val=\"superscript\"/>"),
        VertAlign::Subscript => s.push_str("<vertAlign val=\"subscript\"/>"),
    }
    if !dxf {
        let _ = write!(s, "<sz val=\"{}\"/>", num(f.size as f64));
    }
    if f.color != Color::Auto {
        let _ = write!(s, "<color {}/>", color_attrs(&f.color));
    } else if !dxf {
        s.push_str("<color theme=\"1\"/>");
    }
    if !dxf {
        let _ = write!(s, "<name val=\"{}\"/>", esc_attr(&f.name));
        // What the file says of the face, which goes with its name. (Studio change: upstream's was `family` 2 for all.)
        match f.face() {
            Some(face) => {
                if let Some(n) = face.family {
                    let _ = write!(s, "<family val=\"{n}\"/>");
                }
                if let Some(n) = face.charset {
                    let _ = write!(s, "<charset val=\"{n}\"/>");
                }
                match face.scheme {
                    FontScheme::None => {}
                    FontScheme::Major => s.push_str("<scheme val=\"major\"/>"),
                    FontScheme::Minor => s.push_str("<scheme val=\"minor\"/>"),
                }
            }
            None => s.push_str("<family val=\"2\"/>"),
        }
    }
    s.push_str("</font>");
    s
}

fn fill_xml(f: &Fill, dxf: bool) -> String {
    if f.pattern == PatternType::None {
        return "<fill><patternFill patternType=\"none\"/></fill>".into();
    }
    if dxf && f.pattern == PatternType::Solid {
        let c = color_attrs(&f.fg);
        return format!("<fill><patternFill patternType=\"solid\"><fgColor {c}/><bgColor {c}/></patternFill></fill>");
    }
    let mut s = format!("<fill><patternFill patternType=\"{}\">", pattern_name(f.pattern));
    if f.fg != Color::Auto {
        let _ = write!(s, "<fgColor {}/>", color_attrs(&f.fg));
    } else if f.pattern != PatternType::Gray125 {
        s.push_str("<fgColor indexed=\"64\"/>");
    }
    if f.bg != Color::Auto {
        let _ = write!(s, "<bgColor {}/>", color_attrs(&f.bg));
    } else {
        s.push_str("<bgColor indexed=\"64\"/>");
    }
    s.push_str("</patternFill></fill>");
    s
}

fn line_xml(tag: &str, l: &BorderLine) -> String {
    if l.is_none() {
        return format!("<{tag}/>");
    }
    let color = if l.color == Color::Auto { "<color indexed=\"64\"/>".to_string() } else { format!("<color {}/>", color_attrs(&l.color)) };
    format!("<{tag} style=\"{}\">{color}</{tag}>", border_style_name(l.style))
}

fn border_xml(b: &Borders) -> String {
    let mut s = String::from("<border");
    if !b.diag_up.is_none() {
        s.push_str(" diagonalUp=\"1\"");
    }
    if !b.diag_down.is_none() {
        s.push_str(" diagonalDown=\"1\"");
    }
    s.push('>');
    s.push_str(&line_xml("left", &b.left));
    s.push_str(&line_xml("right", &b.right));
    s.push_str(&line_xml("top", &b.top));
    s.push_str(&line_xml("bottom", &b.bottom));
    let diag = if !b.diag_down.is_none() { b.diag_down } else { b.diag_up };
    s.push_str(&line_xml("diagonal", &diag));
    s.push_str("</border>");
    s
}

fn alignment_xml(a: &Alignment) -> Option<String> {
    if *a == Alignment::default() {
        return None;
    }
    let mut s = String::from("<alignment");
    let h = match a.h {
        HAlign::General => None,
        HAlign::Left => Some("left"),
        HAlign::Center => Some("center"),
        HAlign::Right => Some("right"),
        HAlign::Fill => Some("fill"),
        HAlign::Justify => Some("justify"),
        HAlign::CenterAcross => Some("centerContinuous"),
        HAlign::Distributed => Some("distributed"),
    };
    if let Some(h) = h {
        let _ = write!(s, " horizontal=\"{h}\"");
    }
    let v = match a.v {
        VAlign::Bottom => None,
        VAlign::Top => Some("top"),
        VAlign::Center => Some("center"),
        VAlign::Justify => Some("justify"),
        VAlign::Distributed => Some("distributed"),
    };
    if let Some(v) = v {
        let _ = write!(s, " vertical=\"{v}\"");
    }
    let rot = match a.rotation {
        255 => 255,
        r if (0..=90).contains(&r) => r,
        r if (-90..0).contains(&r) => 90 - r,
        _ => 0,
    };
    if rot != 0 {
        let _ = write!(s, " textRotation=\"{rot}\"");
    }
    if a.wrap {
        s.push_str(" wrapText=\"1\"");
    }
    if a.indent > 0 {
        let _ = write!(s, " indent=\"{}\"", a.indent);
    }
    if a.justify_last {
        s.push_str(" justifyLastLine=\"1\"");
    }
    if a.shrink {
        s.push_str(" shrinkToFit=\"1\"");
    }
    if a.reading > 0 {
        let _ = write!(s, " readingOrder=\"{}\"", a.reading);
    }
    s.push_str("/>");
    Some(s)
}

fn protection_xml(p: &Protection) -> Option<String> {
    if *p == Protection::default() {
        return None;
    }
    Some(format!("<protection locked=\"{}\" hidden=\"{}\"/>", p.locked as u8, p.hidden as u8))
}

/// Interns `items` into a deduplicated list, returning the index.
fn intern<T: Clone + Eq + std::hash::Hash>(list: &mut Vec<T>, map: &mut HashMap<T, u32>, item: &T) -> u32 {
    if let Some(&i) = map.get(item) {
        return i;
    }
    let i = list.len() as u32;
    list.push(item.clone());
    map.insert(item.clone(), i);
    i
}

/// Number format ids assigned while writing.
struct NumFmts {
    custom: Vec<(u32, String)>,
    map: HashMap<String, u32>,
}

impl NumFmts {
    fn id(&mut self, code: &str) -> u32 {
        if let Some(id) = builtin_id(code) {
            return id;
        }
        if let Some(&id) = self.map.get(code) {
            return id;
        }
        // After those the file has already. (Studio change.)
        let id = self.custom.iter().map(|(id, _)| id + 1).max().unwrap_or(164);
        self.custom.push((id, code.to_string()));
        self.map.insert(code.to_string(), id);
        id
    }
}

/// `styles.xml` for the workbook: one cell format per model style, in `StyleId` order (so a
/// cell's `s` attribute is its style id), plus the given differential formats.
/// `extra_fmts` are number formats used outside cell styles (PivotTable value fields); the
/// returned map gives the id of every custom format written.
///
/// `kept` is what the file it was read from says beside them. (Studio change.)
pub fn write_styles(wb: &Workbook, dxfs: &[Style], extra_fmts: &[String], kept: &Kept) -> (String, HashMap<String, u32>) {
    let mut nf = NumFmts { custom: kept.num_fmts.clone(), map: kept.num_fmts.iter().rev().map(|(id, code)| (code.clone(), *id)).collect() };
    let mut fonts: Vec<Font> = vec![];
    let mut font_map = HashMap::new();
    // A fill by itself, or by the words of one of several colors. (Studio change.)
    type Filled = (Fill, String);
    let mut fills: Vec<Filled> = vec![(Fill::default(), String::new()), (Fill { pattern: PatternType::Gray125, fg: Color::Auto, bg: Color::Auto }, String::new())];
    let mut fill_map: HashMap<Filled, u32> = fills.iter().enumerate().map(|(i, f)| (f.clone(), i as u32)).collect();
    let filled = |st: &Style| -> Filled {
        let fades = st.more.as_ref().and_then(|m| m.gradient.as_ref()).filter(|(of, _)| *of == st.fill);
        (st.fill, fades.map(|(_, raw)| raw.clone()).unwrap_or_default())
    };
    // The named styles by their place, the file's own order first. (Studio addition.)
    let mut names: Vec<&(String, Style)> = wb.cell_styles.iter().filter(|(n, _)| !n.is_empty() && n != "Normal").collect();
    names.sort_by_key(|(n, _)| kept.order.iter().position(|o| o == n).unwrap_or(usize::MAX));
    let place: HashMap<&str, usize> = names.iter().enumerate().map(|(i, (n, _))| (n.as_str(), i + 1)).collect();
    let mut borders: Vec<Borders> = vec![Borders::default()];
    let mut border_map: HashMap<Borders, u32> = HashMap::from([(Borders::default(), 0)]);
    // The default style's font is font 0.
    intern(&mut fonts, &mut font_map, &wb.styles.get(gridcraft_model::StyleId::DEFAULT).font);

    let mut xfs = String::new();
    let mut count = 0;
    for (_, st) in wb.styles.iter() {
        let font = intern(&mut fonts, &mut font_map, &st.font);
        let fill = intern(&mut fills, &mut fill_map, &filled(st));
        let border = intern(&mut borders, &mut border_map, &st.borders);
        // A checkbox is General plus the feature-property-bag complement (see `feature_bags`).
        let checkbox = st.num_fmt.as_str() == "checkbox";
        let fmt = if checkbox { 0 } else { nf.id(st.num_fmt.as_str()) };
        let of = st.named().and_then(|n| place.get(n)).copied().unwrap_or(0);
        let _ = write!(xfs, "<xf numFmtId=\"{fmt}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"{of}\"");
        if st.more.as_ref().is_some_and(|m| m.quoted) {
            xfs.push_str(" quotePrefix=\"1\"");
        }
        if fmt != 0 {
            xfs.push_str(" applyNumberFormat=\"1\"");
        }
        if font != 0 {
            xfs.push_str(" applyFont=\"1\"");
        }
        if fill != 0 {
            xfs.push_str(" applyFill=\"1\"");
        }
        if border != 0 {
            xfs.push_str(" applyBorder=\"1\"");
        }
        let al = alignment_xml(&st.align);
        let pr = protection_xml(&st.protection);
        if al.is_some() {
            xfs.push_str(" applyAlignment=\"1\"");
        }
        if pr.is_some() {
            xfs.push_str(" applyProtection=\"1\"");
        }
        if al.is_none() && pr.is_none() && !checkbox {
            xfs.push_str("/>");
        } else {
            xfs.push('>');
            xfs.push_str(&al.unwrap_or_default());
            xfs.push_str(&pr.unwrap_or_default());
            if checkbox {
                xfs.push_str(&crate::feature_bags::checkbox_xf_ext());
            }
            xfs.push_str("</xf>");
        }
        count += 1;
    }

    // Named cell styles.
    let mut style_xfs = String::from("<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>");
    let mut cell_styles = format!("<cellStyle name=\"{}\" xfId=\"0\" builtinId=\"0\"/>", esc_attr(kept.normal.as_deref().unwrap_or("Normal")));
    let mut named = 1;
    for (name, st) in &names {
        let font = intern(&mut fonts, &mut font_map, &st.font);
        let fill = intern(&mut fills, &mut fill_map, &filled(st));
        let border = intern(&mut borders, &mut border_map, &st.borders);
        let fmt = nf.id(st.num_fmt.as_str());
        let had = kept.named.get(name.as_str());
        let _ = write!(style_xfs, "<xf numFmtId=\"{fmt}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\"{}", had.map_or("", |h| h.1.as_str()));
        let al = alignment_xml(&st.align);
        let pr = protection_xml(&st.protection);
        if al.is_none() && pr.is_none() {
            style_xfs.push_str("/>");
        } else {
            let _ = write!(style_xfs, ">{}{}</xf>", al.unwrap_or_default(), pr.unwrap_or_default());
        }
        let own = had.map(|h| h.0.clone()).or_else(|| builtin_style(name).map(|n| format!(" builtinId=\"{n}\""))).unwrap_or_default();
        let _ = write!(cell_styles, "<cellStyle name=\"{}\" xfId=\"{named}\"{own}/>", esc_attr(name));
        named += 1;
    }

    let mut dx = String::new();
    for (i, d) in dxfs.iter().enumerate() {
        // One of the file's own, as it is. (Studio addition.)
        if let Some((_, raw)) = kept.dxfs.get(i) {
            dx.push_str(raw);
            continue;
        }
        dx.push_str("<dxf>");
        let def = Style::default();
        if d.font.bold
            || d.font.italic
            || d.font.strike
            || d.font.underline != Underline::None
            || d.font.color != Color::Auto
            || d.font.vert != VertAlign::Baseline
        {
            dx.push_str(&font_xml(&d.font, true));
        }
        if d.num_fmt != def.num_fmt {
            let id = nf.id(d.num_fmt.as_str());
            let _ = write!(dx, "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", esc_attr(&gridcraft_numfmt::tidy(d.num_fmt.as_str())));
        }
        if d.fill != def.fill {
            dx.push_str(&fill_xml(&d.fill, true));
        }
        if let Some(a) = alignment_xml(&d.align) {
            dx.push_str(&a);
        }
        if d.borders != def.borders {
            dx.push_str(&border_xml(&d.borders));
        }
        dx.push_str("</dxf>");
    }
    for f in extra_fmts {
        nf.id(f);
    }

    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    if !nf.custom.is_empty() {
        let _ = write!(s, "<numFmts count=\"{}\">", nf.custom.len());
        for (id, code) in &nf.custom {
            // One letter out of place and Excel calls the whole file damaged. (Studio addition.)
            let _ = write!(s, "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", esc_attr(&gridcraft_numfmt::tidy(code)));
        }
        s.push_str("</numFmts>");
    }
    let _ = write!(s, "<fonts count=\"{}\">", fonts.len());
    for f in &fonts {
        s.push_str(&font_xml(f, false));
    }
    let _ = write!(s, "</fonts><fills count=\"{}\">", fills.len());
    for (f, raw) in &fills {
        s.push_str(&if raw.is_empty() { fill_xml(f, false) } else { raw.clone() });
    }
    let _ = write!(s, "</fills><borders count=\"{}\">", borders.len());
    for b in &borders {
        s.push_str(&border_xml(b));
    }
    let _ = write!(s, "</borders><cellStyleXfs count=\"{named}\">{style_xfs}</cellStyleXfs>");
    let _ = write!(s, "<cellXfs count=\"{count}\">{xfs}</cellXfs>");
    let _ = write!(s, "<cellStyles count=\"{named}\">{cell_styles}</cellStyles>");
    let _ = write!(s, "<dxfs count=\"{}\">{dx}</dxfs>", dxfs.len());
    s.push_str(kept.table_styles.as_deref().unwrap_or("<tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\"/>"));
    s.push_str(kept.colors.as_deref().unwrap_or_default());
    s.push_str(kept.ext.as_deref().unwrap_or_default());
    s.push_str("</styleSheet>");
    (s, nf.map)
}

/// The number Excel knows one of its own named styles by. (Studio addition.)
fn builtin_style(name: &str) -> Option<u32> {
    const ALL: [(&str, u32); 22] = [
        ("Comma", 3),
        ("Currency", 4),
        ("Percent", 5),
        ("Comma [0]", 6),
        ("Currency [0]", 7),
        ("Hyperlink", 8),
        ("Followed Hyperlink", 9),
        ("Note", 10),
        ("Warning Text", 11),
        ("Title", 15),
        ("Heading 1", 16),
        ("Heading 2", 17),
        ("Heading 3", 18),
        ("Heading 4", 19),
        ("Input", 20),
        ("Output", 21),
        ("Calculation", 22),
        ("Check Cell", 23),
        ("Linked Cell", 24),
        ("Total", 25),
        ("Good", 26),
        ("Bad", 27),
    ];
    if let Some((_, n)) = ALL.iter().find(|(n, _)| *n == name) {
        return Some(*n);
    }
    match name {
        "Neutral" => return Some(28),
        "Explanatory Text" => return Some(53),
        _ => {}
    }
    let (part, rest) = name.split_once("% - ").unwrap_or(("", name));
    let accent: u32 = rest.strip_prefix("Accent")?.parse().ok().filter(|n| (1..=6).contains(n))?;
    let of = ["", "20", "40", "60"].iter().position(|p| *p == part)? as u32;
    Some(29 + (accent - 1) * 4 + of)
}

/// Index of a differential format, adding it when new.
pub fn dxf_id(dxfs: &mut Vec<Style>, s: &Style) -> u32 {
    if let Some(i) = dxfs.iter().position(|d| d == s) {
        return i as u32;
    }
    dxfs.push(s.clone());
    (dxfs.len() - 1) as u32
}
