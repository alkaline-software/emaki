//! DrawingML spreadsheet drawings (`xl/drawings/drawingN.xml`): anchors, pictures, shapes and
//! chart frames.

use std::fmt::Write as _;

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS};
use gridcraft_model::{Anchor, AnchorMode, Color, Grouped, Image, Member, Shape, ShapeFormat, ShapeKind, ShapeTextAlign, ShapeTextAnchor, Sheet, Theme};

use crate::IoError;
use crate::read::Ctx;
use crate::tables::EMU_PER_PX;
use crate::xml::{El, esc, esc_attr};

// ---------------------------------------------------------------- reading

fn emu_px(v: Option<i64>) -> f32 {
    v.map(|e| (e as f64 / EMU_PER_PX).clamp(-1e7, 1e7) as f32).unwrap_or(0.0)
}

fn marker(e: &El) -> (CellRef, f32, f32) {
    let num = |n: &str| e.child(n).and_then(|c| c.text.trim().parse::<i64>().ok());
    let col = num("col").unwrap_or(0).clamp(0, MAX_COLS as i64 - 1) as u32;
    let row = num("row").unwrap_or(0).clamp(0, MAX_ROWS as i64 - 1) as u32;
    (CellRef::new(row, col), emu_px(num("colOff")).max(0.0), emu_px(num("rowOff")).max(0.0))
}

fn ext_px(e: Option<&El>) -> (f32, f32) {
    match e {
        Some(x) => (emu_px(x.attr_i64("cx")).max(0.0), emu_px(x.attr_i64("cy")).max(0.0)),
        None => (0.0, 0.0),
    }
}

pub(crate) fn read_anchor(a: &El, sheet: &Sheet) -> Option<Anchor> {
    match a.name.as_str() {
        "twoCellAnchor" => {
            let (cell, dx, dy) = marker(a.child("from")?);
            let (to, tdx, tdy) = a.child("to").map(marker).unwrap_or((cell, dx, dy));
            let x1 = sheet.col_left(cell.col) + dx as f64;
            let y1 = sheet.row_top(cell.row) + dy as f64;
            let x2 = sheet.col_left(to.col) + tdx as f64;
            let y2 = sheet.row_top(to.row) + tdy as f64;
            // Excel stores "Move and size with cells" as a plain twoCellAnchor, "Move but don't
            // size" as editAs="oneCell", and "Don't move or size" as editAs="absolute".
            let mode = match a.attr("editAs") {
                Some("absolute") => AnchorMode::Absolute,
                Some("oneCell") => AnchorMode::MoveOnly,
                _ => AnchorMode::MoveAndSize,
            };
            Some(Anchor { cell, dx, dy, width: (x2 - x1).max(0.0) as f32, height: (y2 - y1).max(0.0) as f32, mode })
        }
        "oneCellAnchor" => {
            let (cell, dx, dy) = marker(a.child("from")?);
            let (width, height) = ext_px(a.child("ext"));
            Some(Anchor { cell, dx, dy, width, height, mode: AnchorMode::MoveOnly })
        }
        "absoluteAnchor" => {
            let pos = a.child("pos");
            let x = emu_px(pos.and_then(|p| p.attr_i64("x"))).max(0.0) as f64;
            let y = emu_px(pos.and_then(|p| p.attr_i64("y"))).max(0.0) as f64;
            let col = sheet.col_at(x);
            let row = sheet.row_at(y);
            let (width, height) = ext_px(a.child("ext"));
            Some(Anchor {
                cell: CellRef::new(row, col),
                dx: (x - sheet.col_left(col)).max(0.0) as f32,
                dy: (y - sheet.row_top(row)).max(0.0) as f32,
                width,
                height,
                mode: AnchorMode::Absolute,
            })
        }
        _ => None,
    }
}

/// Colour of a DrawingML colour choice inside `e` (e.g. a `solidFill`).
pub fn dml_color(e: &El) -> Option<Color> {
    if let Some(c) = e.child("srgbClr").and_then(|c| c.attr("val")) {
        return Color::from_hex(c);
    }
    if let Some(c) = e.child("sysClr").and_then(|c| c.attr("lastClr")) {
        return Color::from_hex(c);
    }
    if let Some(c) = e.child("schemeClr").and_then(|c| c.attr("val")) {
        let i = match c {
            "bg1" | "lt1" => 0,
            "tx1" | "dk1" => 1,
            "bg2" | "lt2" => 2,
            "tx2" | "dk2" => 3,
            "accent1" => 4,
            "accent2" => 5,
            "accent3" => 6,
            "accent4" => 7,
            "accent5" => 8,
            "accent6" => 9,
            "hlink" => 10,
            "folHlink" => 11,
            _ => return None,
        };
        return Some(Color::Theme(i, 0));
    }
    None
}

fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

pub fn read_drawing(cx: &mut Ctx<'_>, part: &str, sheet: &mut Sheet) -> Result<(), IoError> {
    let Some(x) = cx.optional_xml(part)? else { return Ok(()) };
    let rels = cx.pkg.rels(part)?;
    // Each anchor as it is written, to be put back so where nothing of it changes. (Studio addition.)
    let text = cx.pkg.read(part)?.and_then(|b| String::from_utf8(crate::xml::to_utf8(&b).into_owned()).ok());
    let raws = text.and_then(|t| crate::kept::children(&t)).filter(|r| r.len() == x.children.len());
    let whole = crate::passthrough::raw_rels(cx, part).unwrap_or_default();
    // A group with form controls in it is read as what it is of, which is tied together again after. (Studio addition.)
    let mut entries: Vec<(std::borrow::Cow<'_, El>, Option<std::borrow::Cow<'_, str>>, Option<u32>)> = vec![];
    for (at, a) in x.children.iter().enumerate() {
        let raw = raws.as_ref().and_then(|r| r.get(at)).map(|r| r.1.as_str());
        if let Some((name, hidden, parts)) = raw.filter(|r| crate::groups::is_tied(r)).and_then(|r| crate::groups::parted(r, sheet)) {
            let id = cx.next_object_id();
            sheet.ties.push(gridcraft_model::Tie { id, of: vec![] });
            sheet.tags.insert(id, gridcraft_model::ObjectTag { name, hidden });
            for part in parts {
                if let Ok(el) = crate::xml::parse(part.as_bytes()) {
                    entries.push((std::borrow::Cow::Owned(el), Some(part.into()), Some(id)));
                }
            }
            continue;
        }
        entries.push((std::borrow::Cow::Borrowed(a), raw.map(Into::into), None));
    }
    for (a, raw_of, tie) in &entries {
        let a: &El = a;
        let raw_of = raw_of.as_deref();
        let begun = sheet.order.len();
        // How a form control is drawn. The control is read elsewhere, and this is kept beside it. (Studio addition.)
        if a.name == "AlternateContent"
            && let Some(raw) = raw_of
            && let Some(id) = crate::controls::drawn_id(raw)
        {
            if let Err(why) = crate::kept::object(cx, sheet, &whole, raw, None, crate::controls::slot(id)) {
                cx.lost(format!("how a control on \"{}\" is drawn: {why}", sheet.name));
            }
            sheet.order.push(crate::controls::IN_FILE | id);
            if let Some(tie) = tie.and_then(|t| sheet.ties.iter_mut().find(|x| x.id == t)) {
                tie.of.push(crate::controls::IN_FILE | id);
            }
            continue;
        }
        let Some(anchor) = read_anchor(a, sheet) else { continue };
        // A slicer is read from its own part, and only stands here. (Studio addition.)
        if let Some(name) = raw_of.and_then(crate::slicers::named_in) {
            cx.slicers.push((name, anchor));
            continue;
        }
        let before = cx.next_id;
        let mut main: Option<String> = None;
        let objs = objects(a);
        let any = !objs.is_empty() || a.child("AlternateContent").is_some();
        for obj in objs {
            match obj.name.as_str() {
                "pic" => {
                    let Some(rid) = obj.path(&["blipFill", "blip"]).and_then(|b| b.attr("embed")) else { continue };
                    let Some(rel) = rels.iter().find(|r| r.id == rid && !r.external) else {
                        cx.warn("a linked (not embedded) picture is not shown");
                        continue;
                    };
                    let target = rel.target.clone();
                    let Some(data) = cx.pkg.read(&target)? else {
                        cx.warn(format!("missing picture {target}"));
                        continue;
                    };
                    main = Some(rid.to_string());
                    let alt = obj.path(&["nvPicPr", "cNvPr"]).and_then(|c| c.attr("descr")).unwrap_or("").to_string();
                    let id = cx.next_object_id();
                    let look = crate::patch::read_look(obj);
                    let anchor = crate::patch::on_side(sheet, &anchor, look.place);
                    sheet.images.push(Image { id, anchor, data, mime: mime_for(&target).to_string(), alt, look });
                }
                "graphicFrame" => {
                    let Some(gd) = obj.path(&["graphic", "graphicData"]) else { continue };
                    let uri = gd.attr("uri").unwrap_or("");
                    if let Some(rid) = gd.child("chart").and_then(|c| c.attr("id")) {
                        let Some(rel) = rels.iter().find(|r| r.id == rid) else { continue };
                        let target = rel.target.clone();
                        if let Some(cx_xml) = cx.optional_xml(&target)? {
                            let chartex = uri.contains("chartex");
                            match if chartex { crate::chartex::read_chartex(&cx_xml) } else { crate::chart::read_chart(&cx_xml) } {
                                Some(mut ch) => {
                                    ch.id = cx.next_object_id();
                                    ch.anchor = anchor;
                                    main = Some(rid.to_string());
                                    let keep = if chartex { crate::chartex::keep } else { crate::chart::keep };
                                    keep(cx, &target, ch.id, sheet);
                                    sheet.charts.push(ch);
                                }
                                None => cx.warn(format!("chart {target} has no supported plot and is not shown")),
                            }
                        }
                    } else if uri.contains("chartex") || uri.contains("chartEx") {
                        cx.warn("a histogram, waterfall, treemap… chart without its chart part is not shown");
                    } else {
                        cx.warn("an embedded object (SmartArt, OLE…) is not shown");
                    }
                }
                "sp" | "cxnSp" => {
                    if let Some(s) = read_shape(obj, anchor) {
                        let id = cx.next_object_id();
                        let anchor = crate::patch::on_side(sheet, &anchor, s.format.place);
                        sheet.shapes.push(Shape { id, anchor, ..s });
                    }
                }
                // (Studio change: upstream showed none.)
                "grpSp" => {
                    let mut group = vec![];
                    let mut file = |id: &str| {
                        let Some(rel) = rels.iter().find(|r| r.id == id && !r.external) else { return Ok(None) };
                        Ok(cx.pkg.read(&rel.target)?.map(|data| (rel.target.clone(), data)))
                    };
                    read_group(&mut file, obj, [0., 0., 1., 1.], &mut group)?;
                    if !group.is_empty() {
                        let id = cx.next_object_id();
                        let place = crate::patch::read_place(obj.path(&["grpSpPr", "xfrm"]));
                        let anchor = crate::patch::on_side(sheet, &anchor, place);
                        sheet.shapes.push(Shape { id, kind: ShapeKind::Rectangle, anchor, fill: Color::Auto, line: Color::Auto, text: String::new(), format: ShapeFormat { no_line: true, group, place, ..Default::default() } });
                    }
                }
                _ => {}
            }
        }
        // (Studio addition.)
        let raw = raw_of;
        let kept = |slot: String, main: Option<&str>, cx: &mut Ctx<'_>, sheet: &mut Sheet| match raw {

            Some(raw) => crate::kept::object(cx, sheet, &whole, raw, main, slot),
            None => Err("its XML is damaged".into()),
        };
        match cx.next_id - before {
            0 if any => match kept(crate::kept::slot(before), None, cx, sheet) {
                Ok(()) => {
                    let id = cx.next_object_id();
                    sheet.order.push(id);
                    sheet.shapes.push(crate::kept::stranger(id, anchor));
                }
                Err(why) => cx.lost(format!("an object on \"{}\": {why}", sheet.name)),
            },
            // Written from the model where it cannot be kept.
            1 => {
                sheet.order.push(before);
                let words = |k: &str| objects(a).first().and_then(|o| o.children.iter().find(|c| c.name.starts_with("nv")).and_then(|n| n.child("cNvPr"))).and_then(|c| c.attr(k)).map(str::to_string);
                let (name, hidden) = (words("name").unwrap_or_default(), matches!(words("hidden").as_deref(), Some("1" | "true")));
                if !name.is_empty() || hidden {
                    sheet.tags.insert(before, gridcraft_model::ObjectTag { name, hidden });
                }
                if kept(crate::kept::slot(before), main.as_deref(), cx, sheet).is_ok() {
                    crate::kept::mark_file(sheet, before);
                }
            }
            _ => {}
        }
        if let Some(tie) = tie {
            let new = sheet.order[begun..].to_vec();
            if let Some(tie) = sheet.ties.iter_mut().find(|x| x.id == *tie) {
                tie.of.extend(new);
            }
        }
    }
    Ok(())
}

/// What an anchor holds. In markup-compatibility blocks: the first choice (chartex frames), else the fallback.
fn objects(a: &El) -> Vec<&El> {
    a.children
        .iter()
        .flat_map(|o| match o.name.as_str() {
            "AlternateContent" => {
                o.child("Choice").filter(|c| c.child("graphicFrame").is_some()).or_else(|| o.child("Fallback")).map(|c| c.children.iter().collect()).unwrap_or_default()
            }
            "from" | "to" | "pos" | "ext" | "clientData" => vec![],
            _ => vec![o],
        })
        .collect()
}

/// A file an object names, by its relationship: what it is called, and its bytes.
pub(crate) type Files<'a> = dyn FnMut(&str) -> Result<Option<(String, Vec<u8>)>, IoError> + 'a;

/// What a group holds, each at its part of the outermost frame. (Studio addition.)
pub(crate) fn read_group(file: &mut Files<'_>, g: &El, frame: [f32; 4], out: &mut Vec<Grouped>) -> Result<(), IoError> {
    let own = g.path(&["grpSpPr", "xfrm"]);
    let pair = |e: Option<&El>, a: &str, b: &str| e.and_then(|e| Some((e.attr_f64(a)?, e.attr_f64(b)?)));
    let within = |n: &str| own.and_then(|x| x.child(n));
    let (off, ext) = (pair(within("chOff").or(within("off")), "x", "y").unwrap_or((0., 0.)), pair(within("chExt").or(within("ext")), "cx", "cy").unwrap_or((1., 1.)));
    for c in &g.children {
        let x = match c.name.as_str() {
            "grpSp" => c.path(&["grpSpPr", "xfrm"]),
            "sp" | "cxnSp" | "pic" => c.path(&["spPr", "xfrm"]),
            _ => continue,
        };
        let (Some(o), Some(e)) = (pair(x.and_then(|x| x.child("off")), "x", "y"), pair(x.and_then(|x| x.child("ext")), "cx", "cy")) else { continue };
        let part = |v: f64, of: f64| if of > 0. { (v / of) as f32 } else { 0. };
        let at = [frame[0] + part(o.0 - off.0, ext.0) * frame[2], frame[1] + part(o.1 - off.1, ext.1) * frame[3], part(e.0, ext.0) * frame[2], part(e.1, ext.1) * frame[3]];
        match c.name.as_str() {
            "grpSp" => read_group(file, c, at, out)?,
            "pic" => {
                let Some(id) = c.path(&["blipFill", "blip"]).and_then(|b| b.attr("embed")) else { continue };
                let Some((target, data)) = file(id)? else { continue };
                let alt = c.path(&["nvPicPr", "cNvPr"]).and_then(|c| c.attr("descr")).unwrap_or("").to_string();
                out.push(Grouped { at, what: Member::Picture(std::sync::Arc::new(Image { id: 0, anchor: Anchor::default(), data, mime: mime_for(&target).to_string(), alt, look: crate::patch::read_look(c) })) });
            }
            _ => {
                if let Some(s) = read_shape(c, Anchor::default()) {
                    out.push(Grouped { at, what: Member::Shape(Box::new(s)) });
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn read_shape(obj: &El, anchor: Anchor) -> Option<Shape> {
    let sp = obj.child("spPr")?;
    let prst = sp.child("prstGeom").and_then(|g| g.attr("prst")).unwrap_or("rect");
    let tx_box = obj.path(&["nvSpPr", "cNvSpPr"]).is_some_and(|c| c.flag("txBox", false));
    let ln = sp.child("ln");
    let arrow = ln.is_some_and(|l| l.child("tailEnd").or_else(|| l.child("headEnd")).is_some_and(|t| t.attr("type").is_some_and(|v| v != "none")));
    let kind = match prst {
        _ if tx_box => ShapeKind::TextBox,
        "roundRect" => ShapeKind::RoundedRectangle,
        "ellipse" => ShapeKind::Ellipse,
        "triangle" => ShapeKind::Triangle,
        "line" | "straightConnector1" if arrow => ShapeKind::Arrow,
        "line" | "straightConnector1" => ShapeKind::Line,
        "rightArrow" => ShapeKind::Arrow,
        _ => ShapeKind::Rectangle,
    };
    // What the shape does not say of itself is in its style, where Excel leaves the colors of a new one. (Studio addition.)
    let styled = |name: &str| obj.child("style").and_then(|s| s.child(name)).filter(|r| r.attr("idx") != Some("0")).and_then(dml_color);
    let says = |of: Option<&El>| of.is_some_and(|e| ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"].iter().any(|n| e.child(n).is_some()));
    let fill = sp.child("solidFill").and_then(dml_color).or_else(|| styled("fillRef").filter(|_| !says(Some(sp)))).unwrap_or_default();
    let line = ln.and_then(|l| l.child("solidFill")).and_then(dml_color).or_else(|| styled("lnRef").filter(|_| !says(ln))).unwrap_or_default();
    let text = obj
        .child("txBody")
        .map(|tb| {
            tb.kids("p").map(|p| p.kids("r").filter_map(|r| r.child("t")).map(|t| t.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
        })
        .unwrap_or_default();
    let mut format = read_text_format(obj.child("txBody"));
    if format.text_color.is_none() {
        let white = |r: &&El| r.child("schemeClr").is_some_and(|c| matches!(c.attr("val"), Some("lt1" | "bg1")));
        format.text_color = obj.child("style").and_then(|s| s.child("fontRef")).filter(|r| !white(r)).and_then(dml_color);
    }
    format.no_line = ln.is_some_and(|l| l.child("noFill").is_some());
    // (Studio addition: the outlines, the turns and the line's own look.)
    let known = matches!(prst, "rect" | "roundRect" | "ellipse" | "triangle" | "line" | "straightConnector1");
    let adjust: Vec<f64> = sp.path(&["prstGeom", "avLst"]).into_iter().flat_map(|l| l.kids("gd")).filter_map(|g| g.attr("fmla")?.strip_prefix("val ")?.trim().parse().ok()).collect();
    if !known || !adjust.is_empty() {
        (format.geom, format.adjust) = (Some(prst.to_string()), adjust);
    }
    format.place = crate::patch::read_place(sp.child("xfrm"));
    format.line_width = ln.and_then(|l| l.attr_f64("w")).map(|w| (w / 12700.) as f32).filter(|w| *w != 0.75);
    format.dash = ln.and_then(|l| l.child("prstDash")).and_then(|d| d.attr("val")).filter(|d| *d != "solid").map(str::to_string);
    Some(Shape { id: 0, kind, anchor, fill, line, text, format })
}

/// A shape's text formatting: vertical anchor (`a:bodyPr anchor`), the first paragraph's
/// alignment (`a:pPr algn`) and the first run's properties (`a:rPr`: size, bold, italic, fill,
/// outline, `a:latin` typeface).
fn read_text_format(body: Option<&El>) -> ShapeFormat {
    let mut f = ShapeFormat::default();
    let Some(body) = body else { return f };
    f.anchor = body.child("bodyPr").and_then(|b| b.attr("anchor")).map(|a| match a {
        "ctr" => ShapeTextAnchor::Middle,
        "b" => ShapeTextAnchor::Bottom,
        _ => ShapeTextAnchor::Top,
    });
    let first_p = body.kids("p").next();
    f.align = first_p.and_then(|p| p.child("pPr")).and_then(|p| p.attr("algn")).map(|a| match a {
        "ctr" => ShapeTextAlign::Center,
        "r" => ShapeTextAlign::Right,
        _ => ShapeTextAlign::Left,
    });
    let rpr = body.kids("p").flat_map(|p| p.kids("r")).find_map(|r| r.child("rPr"));
    if let Some(r) = rpr {
        // `sz` is in hundredths of a point (100..=400000 in the schema).
        f.font_size = r.attr_f64("sz").filter(|v| v.is_finite()).map(|v| (v / 100.0).clamp(1.0, 4000.0) as f32);
        f.bold = r.flag("b", false);
        f.italic = r.flag("i", false);
        f.font = r.child("latin").and_then(|l| l.attr("typeface")).filter(|t| !t.is_empty() && !t.starts_with('+')).map(str::to_string);
        f.text_color = r.child("solidFill").and_then(dml_color);
        f.text_outline = r.child("ln").and_then(|l| {
            let c = l.child("solidFill").and_then(dml_color)?;
            // Width in EMU (12700 per point); Excel's default hairline is 0.75 pt.
            let w = l.attr_f64("w").filter(|w| w.is_finite()).map_or(0.75, |w| (w / 12700.0).clamp(0.0, 100.0)) as f32;
            Some((c, w))
        });
    }
    f
}

// ---------------------------------------------------------------- writing

/// The opening `<xdr:twoCellAnchor>` for a model anchor, carrying Excel's `editAs` when the mode
/// is not the default: omitted for "Move and size with cells", `editAs="oneCell"` for "Move but
/// don't size", `editAs="absolute"` for "Don't move or size". (Excel writes pictures this way;
/// the standalone `oneCellAnchor`/`absoluteAnchor` elements are read on import but not written.)
/// Returns the opening tag and the matching closing tag. In a sheet that is a chart (`still`) an
/// object stands at a place of the page. (Studio change.)
pub(crate) fn anchor_open(sheet: &Sheet, a: &Anchor, still: bool) -> (String, &'static str) {
    let px = |v: f64| ((v.max(0.0)) * EMU_PER_PX).round() as i64;
    let x1 = sheet.col_left(a.cell.col) + a.dx as f64;
    let y1 = sheet.row_top(a.cell.row) + a.dy as f64;
    if still {
        let (w, h) = (px(a.width as f64), px(a.height as f64));
        return (format!("<xdr:absoluteAnchor><xdr:pos x=\"{}\" y=\"{}\"/><xdr:ext cx=\"{w}\" cy=\"{h}\"/>", px(x1), px(y1)), "</xdr:absoluteAnchor>");
    }
    let x2 = x1 + a.width.max(0.0) as f64;
    let y2 = y1 + a.height.max(0.0) as f64;
    let tc = sheet.col_at(x2);
    let tr = sheet.row_at(y2);
    let tdx = x2 - sheet.col_left(tc);
    let tdy = y2 - sheet.row_top(tr);
    let edit = match a.mode {
        AnchorMode::MoveAndSize => "",
        AnchorMode::MoveOnly => " editAs=\"oneCell\"",
        AnchorMode::Absolute => " editAs=\"absolute\"",
    };
    let open = format!(
        "<xdr:twoCellAnchor{edit}><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:to><xdr:col>{tc}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{tr}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:to>",
        a.cell.col,
        px(a.dx as f64),
        a.cell.row,
        px(a.dy as f64),
        px(tdx),
        px(tdy)
    );
    (open, "</xdr:twoCellAnchor>")
}

pub(crate) fn xfrm(a: &Anchor, tag: &str) -> String {
    let e = |v: f32| ((v.max(0.0) as f64) * EMU_PER_PX).round() as i64;
    format!("<{tag}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}>", e(a.width), e(a.height))
}

pub fn srgb(c: &Color, theme: &Theme) -> Option<String> {
    let [r, g, b] = c.resolve(theme)?;
    Some(format!("<a:srgbClr val=\"{r:02X}{g:02X}{b:02X}\"/>"))
}

/// One drawing object to write.
pub enum Obj<'a> {
    Image(&'a Image, String),
    Chart(&'a gridcraft_model::Chart, String),
    Shape(&'a Shape),
    /// Its kind and what is said where it is not known. (Studio addition.)
    Slicer(u8, &'a gridcraft_model::Slicer),
    /// A form control by its number, already written. (Studio addition.)
    Control(u32, String),
}

impl Obj<'_> {
    /// (Studio addition.)
    pub fn id(&self) -> u32 {
        match self {
            Obj::Image(i, _) => i.id,
            Obj::Chart(c, _) => c.id,
            Obj::Shape(s) => s.id,
            Obj::Slicer(_, s) => s.id,
            Obj::Control(id, _) => *id,
        }
    }
    /// The object as its file has it, at the place it has now, where nothing else of it was changed. (Studio addition.)
    fn again(&self, sheet: &Sheet, theme: &Theme, still: bool) -> Option<String> {
        let (id, anchor) = match self {
            Obj::Image(i, _) => (i.id, &i.anchor),
            Obj::Chart(c, _) => (c.id, &c.anchor),
            Obj::Shape(s) => (s.id, &s.anchor),
            Obj::Slicer(..) => return None,
            Obj::Control(_, raw) => return Some(raw.clone()),
        };
        let raw = crate::kept::raw(sheet, id)?;
        let el = crate::xml::parse(raw.as_bytes()).ok()?;
        let obj = objects(&el);
        let mut body = std::borrow::Cow::Borrowed(raw);
        let mut turned = (gridcraft_model::Turned::default(), gridcraft_model::Turned::default());
        let none = El::default();
        let main = match (self, obj.first().copied().unwrap_or(&none)) {
            (Obj::Image(img, rid), pic) => {
                // The same picture drawn finer beside it would show the old one.
                if !crate::kept::same_file(sheet, img) {
                    return None;
                }
                if pic.path(&["nvPicPr", "cNvPr"]).and_then(|c| c.attr("descr")).unwrap_or("") != img.alt {
                    body = std::borrow::Cow::Owned(crate::kept::said(raw, &img.alt)?);
                }
                let look = crate::patch::read_look(pic);
                turned = (look.place, img.look.place);
                if look != img.look {
                    body = std::borrow::Cow::Owned(crate::patch::picture(&body, &look, img, theme)?);
                }
                Some((pic.path(&["blipFill", "blip"])?.attr("embed")?, rid.as_str()))
            }
            (Obj::Chart(ch, rid), frame) => {
                if crate::chartex::is_chartex(ch.kind) {
                    crate::chartex::kept(sheet, ch, &mut vec![])?;
                } else {
                    crate::chart::kept(sheet, ch, theme)?;
                }
                Some((frame.path(&["graphic", "graphicData", "chart"])?.attr("id")?, rid.as_str()))
            }
            (Obj::Shape(sh), _) if crate::kept::is_stranger(sh) => None,
            (Obj::Shape(sh), obj) if !sh.format.group.is_empty() => {
                let was = crate::patch::read_place(obj.path(&["grpSpPr", "xfrm"]));
                turned = (was, sh.format.place);
                if was != sh.format.place {
                    body = std::borrow::Cow::Owned(crate::patch::group(&body, sh)?);
                }
                None
            }
            (Obj::Shape(sh), obj) => {
                let was = Shape { id, ..read_shape(obj, sh.anchor)? };
                turned = (was.format.place, sh.format.place);
                if was != **sh {
                    body = std::borrow::Cow::Owned(crate::patch::shape(&body, &obj.name, &was, sh, theme)?);
                }
                None
            }
            (Obj::Slicer(..) | Obj::Control(..), _) => return None,
        };
        let was = crate::patch::on_side(sheet, &read_anchor(&el, sheet)?, turned.0);
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        if (was.cell, was.mode) != (anchor.cell, anchor.mode) || ![(was.dx, anchor.dx), (was.dy, anchor.dy), (was.width, anchor.width), (was.height, anchor.height)].iter().all(|(a, b)| near(*a, *b)) {
            let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, anchor, turned.1), still);
            body = std::borrow::Cow::Owned(crate::kept::moved(&body, &open, close)?);
        } else if turned.0.on_side() != turned.1.on_side() {
            let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, anchor, turned.1), still);
            body = std::borrow::Cow::Owned(crate::kept::moved(&body, &open, close)?);
        }
        crate::kept::again(sheet, &body, main)
    }
}

/// The drawing part for a sheet's objects (relationship ids already assigned).
pub fn write_drawing(sheet: &Sheet, theme: &Theme, objs: &[Obj<'_>], still: bool) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">",
    );
    let mut again: Vec<Option<String>> = objs.iter().map(|o| o.again(sheet, theme, still)).collect();
    // The form controls' own numbers begin past a thousand, and the others go on as if they were not there.
    let first = crate::kept::last_id(objs.iter().zip(&again).filter(|(o, _)| !matches!(o, Obj::Control(..))).filter_map(|(_, raw)| raw.as_deref())).max(1) + 1;
    let mut begun: Vec<(usize, u32)> = vec![];
    for (i, o) in objs.iter().enumerate() {
        begun.push((s.len(), o.id()));
        if let Some(raw) = again.get_mut(i).and_then(Option::take) {
            s.push_str(&raw);
            continue;
        }
        if matches!(o, Obj::Shape(s) if crate::kept::is_stranger(s)) {
            continue;
        }
        let id = i + first;
        let close_tag;
        match o {
            Obj::Image(img, rid) => {
                let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, &img.anchor, img.look.place), still);
                close_tag = close;
                s.push_str(&open);
                let _ = write!(
                    s,
                    "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"Picture {}\" descr=\"{}\"/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill>{}{}<a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{}</xdr:spPr></xdr:pic>",
                    id - 1,
                    esc_attr(&img.alt),
                    crate::patch::blip(rid, &img.look, theme),
                    crate::patch::cut(&img.look),
                    crate::patch::xfrm(&img.anchor, img.look.place),
                    crate::patch::line(img.look.line.map(|l| l.0), img.look.line.map(|l| l.1), None, theme)
                );
            }
            Obj::Chart(ch, rid) if crate::chartex::is_chartex(ch.kind) => {
                // Chartex frames come with a fallback for readers that don't know them.
                let (open, close) = anchor_open(sheet, &ch.anchor, still);
                close_tag = close;
                s.push_str(&open);
                let (prefix, ns) = crate::chartex::requires(ch.kind);
                let _ = write!(
                    s,
                    "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:{prefix}=\"{ns}\" Requires=\"{prefix}\"><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"Chart {}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"><cx:chart xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr><a:spLocks noTextEdit=\"1\"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>This chart type can't be shown by this application.</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>",
                    id - 1,
                    xfrm(&ch.anchor, "xdr:xfrm"),
                    xfrm(&ch.anchor, "a:xfrm")
                );
            }
            Obj::Chart(ch, rid) => {
                let (open, close) = anchor_open(sheet, &ch.anchor, still);
                close_tag = close;
                s.push_str(&open);
                let _ = write!(
                    s,
                    "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"Chart {}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame>",
                    id - 1,
                    xfrm(&ch.anchor, "xdr:xfrm")
                );
            }
            Obj::Control(..) => continue,
            Obj::Slicer(kind, sl) => {
                let (open, close) = anchor_open(sheet, &sl.anchor, still);
                close_tag = close;
                s.push_str(&open);
                s.push_str(&crate::slicers::frame(*kind, sl, id, &sl.caption));
            }
            Obj::Shape(sh) => {
                let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, &sh.anchor, sh.format.place), still);
                close_tag = close;
                s.push_str(&open);
                let (prst, tx) = match sh.kind {
                    ShapeKind::Rectangle => ("rect", false),
                    ShapeKind::RoundedRectangle => ("roundRect", false),
                    ShapeKind::Ellipse => ("ellipse", false),
                    ShapeKind::Triangle => ("triangle", false),
                    ShapeKind::Line | ShapeKind::Arrow => ("line", false),
                    ShapeKind::TextBox => ("rect", true),
                    ShapeKind::Icon | ShapeKind::Ink => ("rect", false),
                };
                let prst = sh.format.geom.as_deref().unwrap_or(prst);
                let handles: String = crate::patch::handles(prst, &sh.format.adjust);
                let _ = write!(
                    s,
                    "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"Shape {}\"/><xdr:cNvSpPr{}/></xdr:nvSpPr><xdr:spPr>{}<a:prstGeom prst=\"{prst}\"><a:avLst>{handles}</a:avLst></a:prstGeom>",
                    id - 1,
                    if tx { " txBox=\"1\"" } else { "" },
                    crate::patch::xfrm(&sh.anchor, sh.format.place)
                );
                if let Some(c) = srgb(&sh.fill, theme) {
                    let _ = write!(s, "<a:solidFill>{c}</a:solidFill>");
                }
                let line_c = srgb(&sh.line, theme);
                if sh.format.no_line {
                    s.push_str("<a:ln><a:noFill/></a:ln>");
                } else if line_c.is_some() || sh.kind == ShapeKind::Arrow {
                    let _ = write!(s, "<a:ln w=\"{}\">", (f64::from(sh.format.line_width.unwrap_or(0.75)) * 12700.).round() as i64);
                    match line_c {
                        Some(c) => {
                            let _ = write!(s, "<a:solidFill>{c}</a:solidFill>");
                        }
                        None => s.push_str("<a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill>"),
                    }
                    if let Some(d) = &sh.format.dash {
                        let _ = write!(s, "<a:prstDash val=\"{}\"/>", esc_attr(d));
                    }
                    if sh.kind == ShapeKind::Arrow {
                        s.push_str("<a:tailEnd type=\"triangle\"/>");
                    }
                    s.push_str("</a:ln>");
                }
                s.push_str("</xdr:spPr>");
                // White words on a shape with no color of their own: its style says so, as in a file of Excel's. (Studio addition.)
                if sh.kind != ShapeKind::TextBox && sh.format.text_color.is_none() && sh.fill != Color::Auto {
                    s.push_str("<xdr:style><a:lnRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:lnRef><a:fillRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:fillRef><a:effectRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:effectRef><a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/></a:fontRef></xdr:style>");
                }
                s.push_str(&words_xml(sh, theme));
                s.push_str("</xdr:sp>");
            }
        }
        s.push_str("<xdr:clientData/>");
        s.push_str(close_tag);
    }

    // What each is called, and whether it is hidden: a control says it in its own piece. Then those that are one group. (Studio addition.)
    let mut pieces: Vec<(u32, String)> = vec![];
    for (at, id) in begun.into_iter().rev() {
        let piece = s.split_off(at);
        let tag = sheet.tags.get(&id).filter(|_| !sheet.controls.iter().any(|c| c.id == id));
        pieces.push((id, tag.and_then(|t| tagged(&piece, t)).unwrap_or(piece)));
    }
    pieces.reverse();
    if !sheet.ties.is_empty() {
        pieces = crate::groups::tied(sheet, pieces);
    }
    pieces.iter().for_each(|p| s.push_str(&p.1));
    s.push_str("</xdr:wsDr>");
    s
}

/// The first object of a run with a name of its own. (Studio addition.)
fn tagged(xml: &str, tag: &gridcraft_model::ObjectTag) -> Option<String> {
    let a = xml.find("cNvPr ")? + 5;
    let z = a + xml[a..].find('>')?;
    let mut words = xml[a..z].to_string();
    let shut = words.ends_with('/');
    if shut {
        words.pop();
    }
    for (key, value) in [("name", Some(tag.name.clone()).filter(|n| !n.is_empty())), ("hidden", tag.hidden.then(|| "1".to_string()))] {
        if key == "name" && value.is_none() {
            continue;
        }
        if let Some(x) = words.find(&format!(" {key}=\"")) {
            let y = x + key.len() + 3 + words[x + key.len() + 3..].find('"')? + 1;
            words.replace_range(x..y, "");
        }
        if let Some(v) = value {
            let _ = write!(words, " {key}=\"{}\"", esc_attr(&v));
        }
    }
    Some(format!("{}{words}{}{}", &xml[..a], if shut { "/" } else { "" }, &xml[z..]))
}

/// A shape's words. (Studio change: upstream wrote them in `write_drawing`.)
pub(crate) fn words_xml(sh: &Shape, theme: &Theme) -> String {
    let mut s = String::new();
                if !sh.text.is_empty() {
                    let f = &sh.format;
                    let anchor = match f.anchor {
                        Some(ShapeTextAnchor::Top) => " anchor=\"t\"",
                        Some(ShapeTextAnchor::Middle) => " anchor=\"ctr\"",
                        Some(ShapeTextAnchor::Bottom) => " anchor=\"b\"",
                        None if sh.kind == ShapeKind::TextBox => " anchor=\"t\"",
                        // A shape's words are in its middle, as Excel puts them in a new one. (Studio addition.)
                        None => " anchor=\"ctr\"",
                    };
                    let _ = write!(s, "<xdr:txBody><a:bodyPr wrap=\"square\" rtlCol=\"0\"{anchor}/><a:lstStyle/>");
                    let ppr = match f.align {
                        None if sh.kind != ShapeKind::TextBox => "<a:pPr algn=\"ctr\"/>",
                        None => "",
                        Some(ShapeTextAlign::Left) => "<a:pPr algn=\"l\"/>",
                        Some(ShapeTextAlign::Center) => "<a:pPr algn=\"ctr\"/>",
                        Some(ShapeTextAlign::Right) => "<a:pPr algn=\"r\"/>",
                    };
                    let (rpr_attrs, rpr_body) = run_props(f, theme);
                    for line in sh.text.split('\n') {
                        if line.is_empty() {
                            let _ = write!(s, "<a:p>{ppr}<a:endParaRPr lang=\"en-US\"{rpr_attrs}/></a:p>");
                        } else if rpr_body.is_empty() {
                            let _ = write!(s, "<a:p>{ppr}<a:r><a:rPr lang=\"en-US\"{rpr_attrs}/><a:t>{}</a:t></a:r></a:p>", esc(line));
                        } else {
                            let _ =
                                write!(s, "<a:p>{ppr}<a:r><a:rPr lang=\"en-US\"{rpr_attrs}>{rpr_body}</a:rPr><a:t>{}</a:t></a:r></a:p>", esc(line));
                        }
                    }
                    s.push_str("</xdr:txBody>");
                }
    s
}

/// A text run's `a:rPr` attributes (size, bold, italic) and children in schema order (outline,
/// fill, typeface).
fn run_props(f: &ShapeFormat, theme: &Theme) -> (String, String) {
    let mut attrs = String::new();
    if let Some(sz) = f.font_size.filter(|v| v.is_finite()) {
        let _ = write!(attrs, " sz=\"{}\"", (sz.clamp(1.0, 4000.0) * 100.0).round() as u32);
    }
    if f.bold {
        attrs.push_str(" b=\"1\"");
    }
    if f.italic {
        attrs.push_str(" i=\"1\"");
    }
    let mut body = String::new();
    if let Some((c, w)) = &f.text_outline
        && let Some(c) = srgb(c, theme)
    {
        let emu = (w.clamp(0.0, 100.0) * 12700.0).round() as u32;
        let _ = write!(body, "<a:ln w=\"{emu}\"><a:solidFill>{c}</a:solidFill></a:ln>");
    }
    if let Some(c) = f.text_color.as_ref().and_then(|c| srgb(c, theme)) {
        let _ = write!(body, "<a:solidFill>{c}</a:solidFill>");
    }
    if let Some(font) = &f.font {
        let _ = write!(body, "<a:latin typeface=\"{}\"/>", esc(font));
    }
    (attrs, body)
}

/// File extension for an image MIME type.
pub fn image_ext(mime: &str, data: &[u8]) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpeg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        "image/x-emf" => "emf",
        "image/x-wmf" => "wmf",
        "image/webp" => "webp",
        _ => {
            if data.starts_with(b"\x89PNG") {
                "png"
            } else if data.starts_with(&[0xFF, 0xD8]) {
                "jpeg"
            } else if data.starts_with(b"GIF8") {
                "gif"
            } else {
                "png"
            }
        }
    }
}

pub fn image_content_type(ext: &str) -> &'static str {
    match ext {
        "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "webp" => "image/webp",
        _ => "image/png",
    }
}
