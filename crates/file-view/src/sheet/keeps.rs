//! What a workbook has that is not shown here, or not all of it, is in its
//! file after a save: read, changed elsewhere, written and read again.

use std::io::{Read as _, Write as _};

use serde_json::json;

use super::data::BookData;
use gridcraft_engine::{io, DocState};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const PNG: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3];

fn rels(all: &[(&str, &str, &str)]) -> String {
    let one = |(id, kind, to): &(&str, &str, &str)| {
        let ty = if kind.starts_with("http") { kind.to_string() } else { format!("{REL}/{kind}") };
        format!(r#"<Relationship Id="{id}" Type="{ty}" Target="{to}"{}/>"#, if to.starts_with("file:") { r#" TargetMode="External""# } else { "" })
    };
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#, all.iter().map(one).collect::<String>())
}

fn anchor(row: u32, what: &str) -> String {
    format!("<xdr:twoCellAnchor><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{what}<xdr:clientData/></xdr:twoCellAnchor>", row + 3)
}

const CHART: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:roundedCorners val="1"/><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>Data!$A$1:$A$3</c:f></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;

/// A workbook with one of each thing that is not shown, or is more than is.
fn book() -> Vec<u8> {
    let frame = |rid: &str| format!(r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="9" name="Its own name"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#);
    let sp = |name: &str, geom: &str, text: &str| format!(r#"<xdr:sp macro=""><xdr:nvSpPr><xdr:cNvPr id="4" name="{name}"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="{geom}"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst></a:gradFill></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#);
    let drawing = |inner: String| format!(r#"<?xml version="1.0"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{REL}">{inner}</xdr:wsDr>"#);
    let objects = [
        anchor(1, &format!(r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="2" name="The group"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr/>{}</xdr:grpSp>"#, sp("In it", "rect", "grouped"))),
        anchor(5, r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="3" name="The diagram"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="rId5" r:lo="rId6"/></a:graphicData></a:graphic></xdr:graphicFrame>"#),
        anchor(9, r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="5" name="Linked"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:link="rId7"/></xdr:blipFill><xdr:spPr/></xdr:pic>"#),
        anchor(13, &sp("The star", "star5", "shining")),
        anchor(17, r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="6" name="Cropped" descr="A dot"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:srcRect l="25000"/><a:stretch/></xdr:blipFill><xdr:spPr/></xdr:pic>"#),
        anchor(21, &frame("rId2")),
    ];
    let looks = r#"<conditionalFormatting sqref="A1:A3"><cfRule type="dataBar" priority="1"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF63BE7B"/></dataBar><extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}"><x14:id>{DA7ABA51-0000-0000-0000-000000000001}</x14:id></ext></extLst></cfRule></conditionalFormatting>"#;
    let ext = r#"<extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{DA7ABA51-0000-0000-0000-000000000001}"><x14:dataBar gradient="0"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:negativeFillColor rgb="FFFF0000"/></x14:dataBar></x14:cfRule><xm:sqref>A1:A3</xm:sqref></x14:conditionalFormatting><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="iconSet" priority="2" id="{DA7ABA51-0000-0000-0000-000000000002}"><x14:iconSet iconSet="3Stars"><x14:cfvo type="percent"><xm:f>0</xm:f></x14:cfvo></x14:iconSet></x14:cfRule><xm:sqref>B1:B3</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}"><x14:sparklineGroups xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:sparklineGroup xmlns:xr2="http://schemas.microsoft.com/office/spreadsheetml/2015/revision2" high="1" xr2:uid="{00000000-0003-0000-0000-000000000000}" minAxisType="group"><x14:colorSeries rgb="FF376092"/><x14:colorHigh rgb="FFD00000"/><x14:sparklines><x14:sparkline><xm:f>Data!A1:A3</xm:f><xm:sqref>D1</xm:sqref></x14:sparkline><x14:sparkline><xm:f>Data!B1:B3</xm:f><xm:sqref>D2</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>"#;
    let rows = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="C1" t="s"><v>0</v></c></row><row r="2"><c r="A2"><v>-2</v></c><c r="C2" t="s"><v>1</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="C3" t="s"><v>2</v></c></row><row r="4"><c r="C4" t="s"><v>0</v></c></row></sheetData>"#;
    let styled = [("rId8", "http://schemas.microsoft.com/office/2011/relationships/chartStyle", "style1.xml")];
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/diagrams/data1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml"/></Types>"#.into()),
        ("_rels/.rels", rels(&[("rId1", "officeDocument", "xl/workbook.xml")])),
        ("xl/workbook.xml", format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView activeTab="1"/></bookViews><sheets><sheet name="Only a chart" sheetId="4" r:id="rId4"/><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="Mine" localSheetId="1">Data!$A$1</definedName></definedNames></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", rels(&[("rId1", "worksheet", "worksheets/sheet1.xml"), ("rId4", "chartsheet", "chartsheets/sheet1.xml"), ("rId3", "sharedStrings", "sharedStrings.xml")])),
        ("xl/sharedStrings.xml", format!(r#"<sst xmlns="{MAIN}"><si><r><t xml:space="preserve">plain and </t></r><r><rPr><b/><color rgb="FFFF0000"/></rPr><t>bold</t></r></si><si><t>words</t></si><si><r><t xml:space="preserve">plain </t></r><r><rPr><i/><sz val="9"/></rPr><t>and bold</t></r></si></sst>"#)),
        ("xl/worksheets/sheet1.xml", format!(r#"<worksheet xmlns="{MAIN}" xmlns:r="{REL}">{rows}{looks}<drawing r:id="rId1"/>{ext}</worksheet>"#)),
        ("xl/worksheets/_rels/sheet1.xml.rels", rels(&[("rId1", "drawing", "../drawings/drawing1.xml")])),
        ("xl/drawings/drawing1.xml", drawing(objects.concat())),
        ("xl/drawings/_rels/drawing1.xml.rels", rels(&[("rId1", "image", "../media/image1.png"), ("rId2", "chart", "../charts/chart1.xml"), ("rId5", "diagramData", "../diagrams/data1.xml"), ("rId6", "diagramLayout", "../diagrams/layout1.xml"), ("rId7", "image", "file:///pictures/far.png"), ("rId9", "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing", "../diagrams/drawing1.xml")])),
        ("xl/diagrams/data1.xml", r#"<dgm:dataModel xmlns:dgm="d"><ext relId="rId9"/></dgm:dataModel>"#.into()),
        ("xl/diagrams/layout1.xml", "<dgm:layoutDef xmlns:dgm=\"d\"/>".into()),
        ("xl/diagrams/drawing1.xml", "<dsp:drawing xmlns:dsp=\"d\"/>".into()),
        ("xl/charts/chart1.xml", CHART.into()),
        ("xl/charts/_rels/chart1.xml.rels", rels(&styled)),
        ("xl/charts/style1.xml", "<cs:chartStyle xmlns:cs=\"c\" id=\"201\"/>".into()),
        ("xl/chartsheets/sheet1.xml", format!(r#"<?xml version="1.0"?><chartsheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetViews><sheetView zoomScale="87" workbookViewId="0" zoomToFit="1"/></sheetViews><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><drawing r:id="rId1"/></chartsheet>"#)),
        ("xl/chartsheets/_rels/sheet1.xml.rels", rels(&[("rId1", "drawing", "../drawings/drawing2.xml")])),
        ("xl/drawings/drawing2.xml", drawing(format!(r#"<xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9308969" cy="6078219"/>{}<xdr:clientData/></xdr:absoluteAnchor>"#, frame("rId1")))),
        ("xl/drawings/_rels/drawing2.xml.rels", rels(&[("rId1", "chart", "../charts/chart2.xml")])),
        ("xl/charts/chart2.xml", CHART.into()),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, words) in &parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(words.as_bytes()).unwrap();
    }
    zip.start_file("xl/media/image1.png", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(PNG).unwrap();
    zip.finish().unwrap().into_inner()
}

fn open(bytes: &[u8]) -> (BookData, Vec<String>) {
    let (wb, warnings) = io::open_bytes("x.xlsx", bytes).unwrap();
    (BookData::new(DocState::new(wb, None, "x.xlsx".into())), warnings)
}

/// Every part of a package by its name.
fn unpacked(bytes: &[u8]) -> std::collections::BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut all = Vec::new();
            f.read_to_end(&mut all).unwrap();
            (f.name().to_string(), String::from_utf8_lossy(&all).into_owned())
        })
        .collect()
}

/// The part some other part refers to by an id, from its relationships.
fn target(parts: &std::collections::BTreeMap<String, String>, from: &str, id: &str) -> String {
    let (dir, file) = from.rsplit_once('/').unwrap();
    let all = &parts[&format!("{dir}/_rels/{file}.rels")];
    let one = all.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap_or_else(|| panic!("{from} has no {id}: {all}"));
    let to = one.split("Target=\"").nth(1).unwrap().split('"').next().unwrap();
    match to.strip_prefix('/') {
        Some(whole) => whole.to_string(),
        None => format!("{}/{}", dir.rsplit_once('/').map_or("", |d| d.0), to.trim_start_matches("../")),
    }
}

#[test]
fn what_is_not_shown_is_in_the_file_after_a_save() {
    let (mut b, warnings) = open(&book());
    assert!(!warnings.iter().any(|w| w.starts_with("not kept: ")), "{warnings:?}");
    assert_eq!(b.wb().sheets.iter().map(|s| (s.name.as_str(), s.charts.len())).collect::<Vec<_>>(), [("Only a chart", 1), ("Data", 1)]);
    b.run("cell.set", json!({"cell": "A9", "input": "7"})).unwrap();
    let out = unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    // Twice over: what was put back is read as what it was.
    let (again, warnings) = open(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    assert!(!warnings.iter().any(|w| w.starts_with("not kept: ")), "{warnings:?}");
    let twice = unpacked(&io::save_bytes(again.wb(), "x.xlsx").unwrap());
    for out in [&out, &twice] {
        let names = out.keys().map(String::as_str).collect::<Vec<_>>();
        // The sheet that is a chart is one, in its place.
        let book = &out["xl/workbook.xml"];
        assert!(book.find("Only a chart") < book.find("\"Data\"") && book.contains("activeTab=\"1\"") && book.contains("localSheetId=\"1\""), "{book}");
        let chartsheet = &out["xl/chartsheets/sheet1.xml"];
        assert!(chartsheet.contains("zoomToFit") && !names.contains(&"xl/worksheets/sheet1.xml"), "{names:?}");
        assert!(out["[Content_Types].xml"].contains("spreadsheetml.chartsheet+xml"));
        // The other sheet's drawing with all its objects.
        let sheet = &out["xl/worksheets/sheet2.xml"];
        let rid = sheet.split("<drawing r:id=\"").nth(1).unwrap().split('"').next().unwrap();
        let at = target(out, "xl/worksheets/sheet2.xml", rid);
        let drawing = &out[&at];
        for what in ["The group", "grouped", "The diagram", "rId5", "Linked", "The star", "star5", "gradFill", "srcRect", "Its own name"] {
            assert!(drawing.contains(what), "{what}: {drawing}");
        }
        assert!(out[&target(out, &at, "rId5")].contains("dataModel") && out[&target(out, &at, "rId9")].contains("dsp:drawing"));
        // The picture's file and the chart's, with the chart's style.
        let embed = drawing.split("r:embed=\"").nth(1).unwrap().split('"').next().unwrap();
        assert!(target(out, &at, embed).starts_with("xl/media/"));
        let chart = drawing.split("c:chart ").nth(1).unwrap().split("r:id=\"").nth(1).unwrap().split('"').next().unwrap();
        let chart = target(out, &at, chart);
        assert!(out[&chart].contains("roundedCorners") && out[&target(out, &chart, "rId8")].contains("chartStyle"), "{chart}");
        // The rules' newer looks and the small charts', and the words of two looks.
        for what in ["negativeFillColor", "3Stars", "colorHigh", "minAxisType=\"group\"", "<x14:id>{DA7ABA51"] {
            assert!(sheet.contains(what), "{what}: {sheet}");
        }
        assert!(sheet.matches("<x14:sparklineGroup ").count() == 1 && !sheet.contains("xr2:uid"));
        assert!(out["xl/sharedStrings.xml"].contains("<rPr><b"), "{}", out["xl/sharedStrings.xml"]);
    }
}

#[test]
fn an_object_that_was_changed_is_written_as_it_is_now() {
    let (mut b, _) = open(&book());
    let s = b.sheet();
    let (star, pic) = (s.shapes.iter().find(|x| x.text == "shining").unwrap().id, s.images[0].id);
    // Moved, it is the same star; with other words it is the model's.
    b.run("object.move", json!({"kind": "shape", "id": star, "at": "B40", "dx": 0, "dy": 0, "width": 60, "height": 60})).unwrap();
    b.run("object.delete", json!({"kind": "image", "id": pic})).unwrap();
    let write = |b: &BookData| unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    let drawing = |out: &std::collections::BTreeMap<String, String>| out.iter().find(|(n, w)| n.starts_with("xl/drawings/drawing") && w.contains("The group")).unwrap().1.clone();
    let now = drawing(&write(&b));
    assert!(now.contains("star5") && now.contains("<xdr:row>39</xdr:row>") && !now.contains("srcRect"), "{now}");
    b.change("Shape", |wb| {
        let s = std::sync::Arc::make_mut(&mut wb.sheets[1]);
        s.shapes.iter_mut().find(|x| x.id == star).unwrap().text = "dimmed".into();
        true
    });
    let now = drawing(&write(&b));
    assert!(now.contains("dimmed") && !now.contains("shining"));
    // No object written anew goes by the number of one put back.
    let ids: Vec<&str> = now.split("cNvPr id=\"").skip(1).map(|t| t.split('"').next().unwrap()).collect();
    assert!(ids.iter().enumerate().all(|(i, id)| *id == "4" || !ids[..i].contains(id)), "{ids:?}");
    // Words in the sheet that is a chart make it a sheet like any other.
    b.run("sheet.activate", json!({"sheet": 0})).unwrap();
    b.run("cell.set", json!({"cell": "A1", "input": "a note"})).unwrap();
    let out = write(&b);
    assert!(out.contains_key("xl/worksheets/sheet1.xml") && !out.keys().any(|n| n.starts_with("xl/chartsheets")));
    assert_eq!(open(&io::save_bytes(b.wb(), "x.xlsx").unwrap()).0.wb().sheets[0].charts.len(), 1);
}

/// What cannot be written back is said, so a save asks for another name.
#[test]
fn what_cannot_be_kept_is_said() {
    let mut parts = unpacked(&book());
    let rels = parts.get_mut("xl/worksheets/_rels/sheet1.xml.rels").unwrap();
    *rels = rels.replace("</Relationships>", r#"<Relationship Id="rId7" Type="http://schemas.microsoft.com/office/2007/relationships/slicer" Target="../slicers/slicer1.xml"/></Relationships>"#);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, words) in &parts {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(words.as_bytes()).unwrap();
    }
    let read = super::data::Read::Book(Box::new(DocState::new(gridcraft_model::Workbook::new(), None, String::new())), io::open_bytes("x.xlsx", &zip.finish().unwrap().into_inner()).unwrap().1);
    let (data, warnings) = super::Data::new(read);
    let (whole, words) = super::told(&data, &warnings);
    assert!(!whole && words.is_some());
    let (_, warnings) = open(&book());
    assert!(super::told(&data, &warnings).0 && super::told(&data, &warnings).1.is_some());
    assert_eq!(super::told(&data, &[]), (true, None));
}

/// A chart of the newer kinds goes by names for its cells, which the
/// workbook has: they are made again, and follow the cells.
#[test]
fn a_waterfall_nobody_touched_is_saved_as_it_was() {
    let mut b = BookData::new(DocState::new(gridcraft_model::Workbook::new(), None, String::new()));
    b.run("range.setValues", json!({"range": "A1", "values": [["k", "n"], ["a", 1], ["b", 2], ["c", 3]]})).unwrap();
    b.run("selection.set", json!({"range": "A1:B4"})).unwrap();
    b.run("insert.chart", json!({"type": "waterfall", "subtype": ""})).unwrap();
    let mut parts = unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    let (_, own) = parts.iter_mut().find(|(n, _)| n.starts_with("xl/charts/chartEx")).unwrap();
    *own = own.replacen("<cx:chart>", "<cx:chart><!-- its own -->", 1);
    assert!(own.contains("its own"), "{own}");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, words) in &parts {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(words.as_bytes()).unwrap();
    }
    let (mut b, _) = open(&zip.finish().unwrap().into_inner());
    b.run("home.insertRows", json!({"rows": "1:1"})).unwrap();
    let out = unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    let (name, chart) = out.iter().find(|(n, _)| n.starts_with("xl/charts/chartEx")).unwrap();
    assert!(chart.contains("its own") && chart.contains("_xlchart.v1."), "{chart}");
    assert!(out["xl/workbook.xml"].contains("$B$3:$B$5"), "{}", out["xl/workbook.xml"]);
    let rels = &out[&format!("xl/charts/_rels/{}.rels", name.rsplit('/').next().unwrap())];
    assert_eq!(rels.matches("<Relationship ").count(), 2);
    let again = open(&io::save_bytes(b.wb(), "x.xlsx").unwrap()).0;
    assert_eq!(again.sheet().charts[0].series[0].values, b.sheet().charts[0].series[0].values);
    // With another title it is written from what is known of it.
    let id = b.sheet().charts[0].id;
    b.run("chart.set", json!({"chart": id, "title": "Steps"})).unwrap();
    let out = unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    assert!(out.iter().any(|(n, w)| n.starts_with("xl/charts/chartEx") && w.contains("Steps") && !w.contains("its own")));
}

/// The string a cell of the second sheet says, as the file has it.
fn string_of(out: &std::collections::BTreeMap<String, String>, cell: &str) -> String {
    let c = out["xl/worksheets/sheet2.xml"].split("<c ").find(|c| c.starts_with(&format!("r=\"{cell}\""))).unwrap().to_string();
    let at: usize = c.split("<v>").nth(1).unwrap().split('<').next().unwrap().parse().unwrap();
    out["xl/sharedStrings.xml"].split("<si>").nth(at + 1).unwrap().split("</si>").next().unwrap().to_string()
}

/// Words of several looks in a cell given a look are given it in every run,
/// and other cells that say the same keep theirs, looks and all.
#[test]
fn a_look_given_to_a_cell_goes_to_all_its_words() {
    let (mut b, _) = open(&book());
    let write = |b: &BookData| unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    let first = write(&b);
    let (one, other) = (string_of(&first, "C1"), string_of(&first, "C3"));
    assert!(one.contains("<b/>") || one.contains("<b>"), "{one}");
    assert!(other.contains("<i") && one != other && string_of(&first, "C4") == one, "{other}");
    let run = |b: &mut BookData, id: &str, with: serde_json::Value| {
        b.run("selection.set", json!({"range": "C1"})).unwrap();
        b.run(id, with).unwrap();
    };
    // On and off again, it is off in all of them.
    run(&mut b, "home.bold", json!({}));
    run(&mut b, "home.bold", json!({}));
    let out = write(&b);
    let now = string_of(&out, "C1");
    assert!(!now.contains("<b") && now.contains("FFFF0000"), "{now}");
    assert_eq!((string_of(&out, "C3"), string_of(&out, "C4")), (other.clone(), one.clone()));
    b.run("edit.undo", json!({})).unwrap();
    assert!(string_of(&write(&b), "C1").contains("<b"));
    b.run("edit.undo", json!({})).unwrap();
    assert_eq!(string_of(&write(&b), "C1"), one);
    // Each of the others.
    run(&mut b, "home.fontColor", json!({"color": "#00FF00"}));
    run(&mut b, "home.fontSize", json!({"size": 18}));
    run(&mut b, "home.fontName", json!({"name": "Georgia"}));
    run(&mut b, "home.italic", json!({}));
    run(&mut b, "home.strikethrough", json!({}));
    run(&mut b, "home.doubleUnderline", json!({}));
    let now = string_of(&write(&b), "C1");
    for what in ["FF00FF00", "<sz val=\"18\"", "<rFont val=\"Georgia\"", "<i", "<strike", "<u val=\"double\"", "<b"] {
        assert!(now.contains(what), "{what}: {now}");
    }
    assert!(!now.contains("FFFF0000"));
    // Taken up and put on another, whose own words are given it.
    b.run("selection.set", json!({"range": "C1"})).unwrap();
    b.run("edit.formatPainter", json!({})).unwrap();
    b.run("edit.formatPainter", json!({"apply": "C3"})).unwrap();
    let now = string_of(&write(&b), "C3");
    assert!(now.contains("Georgia") && !now.contains("<sz val=\"9\""), "{now}");
    run(&mut b, "edit.clearFormats", json!({}));
    let out = write(&b);
    assert_eq!((string_of(&out, "C1"), string_of(&out, "C4")), ("<t>plain and bold</t>".into(), one.clone()));
    // Moved, it is the same cell.
    b.run("home.insertRows", json!({"rows": "1:1"})).unwrap();
    assert_eq!(string_of(&write(&b), "C5"), one);
}

/// Where an object of the second sheet begins and ends, by its name.
fn stands(out: &std::collections::BTreeMap<String, String>, name: &str) -> [u32; 4] {
    let drawing = out.iter().find(|(n, w)| n.starts_with("xl/drawings/drawing") && w.contains(name)).unwrap().1;
    let one = drawing.split("<xdr:twoCellAnchor").find(|a| a.contains(name)).unwrap();
    let at = |part: &str, line: &str| one.split(&format!("<xdr:{part}>")).nth(1).unwrap().split(&format!("<xdr:{line}>")).nth(1).unwrap().split('<').next().unwrap().parse().unwrap();
    [at("from", "row"), at("from", "col"), at("to", "row"), at("to", "col")]
}

#[test]
fn what_is_not_shown_goes_with_its_rows_and_columns() {
    let (mut b, _) = open(&book());
    let write = |b: &BookData| unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    let names = ["The group", "The diagram", "Linked", "The star"];
    let first = write(&b);
    let was: Vec<_> = names.iter().map(|n| stands(&first, n)).collect();
    assert_eq!(was[0], [1, 5, 4, 7]);
    // Each as the star, which is a shape the model knows.
    let mut each = |id: &str, with: serde_json::Value| {
        b.run(id, with).unwrap();
        let out = write(&b);
        let now: Vec<_> = names.iter().map(|n| stands(&out, n)).collect();
        b.run("edit.undo", json!({})).unwrap();
        let out = write(&b);
        assert_eq!(names.iter().map(|n| stands(&out, n)).collect::<Vec<_>>(), was);
        now
    };
    let by = |now: &[[u32; 4]], i: usize| [now[i][0] as i64 - was[i][0] as i64, now[i][1] as i64 - was[i][1] as i64, now[i][2] as i64 - was[i][2] as i64, now[i][3] as i64 - was[i][3] as i64];
    let now = each("home.insertRows", json!({"rows": "1:2"}));
    assert!((0..4).all(|i| by(&now, i) == [2, 0, 2, 0]), "{now:?}");
    let now = each("home.insertColumns", json!({"cols": "B:B"}));
    assert!((0..4).all(|i| by(&now, i) == [0, 1, 0, 1]), "{now:?}");
    let now = each("home.deleteColumns", json!({"cols": "A:B"}));
    assert!((0..4).all(|i| by(&now, i) == [0, -2, 0, -2]), "{now:?}");
    let now = each("home.deleteRows", json!({"rows": "1:1"}));
    assert!((0..4).all(|i| by(&now, i) == [-1, 0, -1, 0]), "{now:?}");
    // Rows above it of another height, or not shown, move none from its cells.
    let now = each("home.rowHeight", json!({"rows": "1:1", "height": 90}));
    assert!((0..4).all(|i| by(&now, i) == by(&now, 3)), "{now:?}");
    let now = each("home.hideRows", json!({"rows": "1:1"}));
    assert!((0..4).all(|i| by(&now, i) == by(&now, 3)), "{now:?}");
}

#[test]
fn a_copied_sheet_has_what_the_first_has() {
    let (mut b, _) = open(&book());
    b.run("sheet.move", json!({"sheet": 1, "to": 2, "copy": true})).unwrap();
    b.run("sheet.move", json!({"sheet": 0, "to": 1, "copy": true})).unwrap();
    assert!(!b.wb().sheets.iter().any(|s| gridcraft_xlsx::left_behind(s)));
    let bytes = io::save_bytes(b.wb(), "x.xlsx").unwrap();
    let out = unpacked(&bytes);
    let kinds: Vec<&str> = out["xl/_rels/workbook.xml.rels"].split("Target=\"").skip(1).map(|t| t.split('/').next().unwrap()).filter(|k| k.ends_with("sheets")).collect();
    assert_eq!(kinds, ["chartsheets", "chartsheets", "worksheets", "worksheets"]);
    let with = |name: &str| out.iter().filter(|(n, w)| n.starts_with("xl/drawings/drawing") && w.contains(name)).map(|(n, _)| n.clone()).collect::<Vec<_>>();
    for name in ["The group", "The diagram", "Linked", "The star", "srcRect"] {
        assert_eq!(with(name).len(), 2, "{name}");
    }
    // Each has files of its own behind it, and a rule its own number.
    let data: Vec<String> = with("The diagram").iter().map(|d| target(&out, d, "rId5")).collect();
    assert!(data[0] != data[1] && data.iter().all(|d| out[d].contains("dataModel")), "{data:?}");
    for n in ["1", "2"] {
        let id = format!("id=\"{{DA7ABA51-0000-0000-0000-00000000000{n}}}\"");
        assert_eq!(out.values().map(|w| w.matches(&id).count()).sum::<usize>(), 1, "{id}");
    }
    let (again, warnings) = open(&bytes);
    assert!(!warnings.iter().any(|w| w.starts_with("not kept: ")), "{warnings:?}");
    assert_eq!(again.wb().sheets.iter().map(|s| (s.charts.len(), s.shapes.len(), s.images.len())).collect::<Vec<_>>(), [(1, 0, 0), (1, 0, 0), (1, 4, 1), (1, 4, 1)]);
    b.run("edit.undo", json!({})).unwrap();
    assert_eq!(b.wb().sheets.len(), 3);
}

/// What belongs to one sheet alone is not in a copy, which says so.
#[test]
fn a_copied_sheet_without_a_part_of_the_first_says_so() {
    let mut parts = unpacked(&book());
    let rels = parts.get_mut("xl/worksheets/_rels/sheet1.xml.rels").unwrap();
    *rels = rels.replace("</Relationships>", &format!(r#"<Relationship Id="rId7" Type="{REL}/queryTable" Target="../queryTables/queryTable1.xml"/></Relationships>"#));
    parts.insert("xl/queryTables/queryTable1.xml".into(), format!(r#"<queryTable xmlns="{MAIN}" name="q" connectionId="1"/>"#));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, words) in &parts {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(words.as_bytes()).unwrap();
    }
    let (mut b, _) = open(&zip.finish().unwrap().into_inner());
    b.run("sheet.move", json!({"sheet": 1, "to": 2, "copy": true})).unwrap();
    assert_eq!(b.wb().sheets.iter().map(|s| gridcraft_xlsx::left_behind(s)).collect::<Vec<_>>(), [false, false, true]);
    let out = unpacked(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    assert_eq!(out.keys().filter(|n| n.starts_with("xl/queryTables/")).count(), 1);
}

/// A copied sheet has its tables too, under names of their own, and what its
/// formulas say of them is said of the copies.
#[test]
fn a_copied_sheet_has_its_tables() {
    let (mut b, _) = open(&book());
    b.run("home.insertSheet", json!({})).unwrap();
    for (cell, words) in [("A1", "n"), ("B1", "twice"), ("A2", "2"), ("A3", "5")] {
        b.run("cell.set", json!({"cell": cell, "input": words})).unwrap();
    }
    b.run("selection.set", json!({"range": "A1:B3"})).unwrap();
    b.run("insert.table", json!({"hasHeaders": true})).unwrap();
    let name = b.sheet().tables[0].name.clone();
    b.run("cell.set", json!({"cell": "B2", "input": "=[@n]*2"})).unwrap();
    b.run("cell.set", json!({"cell": "D1", "input": format!("=SUM({name}[n])")})).unwrap();
    let ix = b.ix();
    b.run("sheet.move", json!({"sheet": ix, "to": ix + 1, "copy": true})).unwrap();
    let (first, copy) = (b.wb().sheet(ix).unwrap(), b.wb().sheet(ix + 1).unwrap());
    let own = &copy.tables[0];
    assert!(own.name != name && own.id != first.tables[0].id && own.range == first.tables[0].range);
    let at = |a1: &str| copy.cells.get(gridcraft_core::CellRef::parse(a1).unwrap()).unwrap();
    assert_eq!((at("B2").value.clone(), at("D1").value.clone()), (first.cells.get(gridcraft_core::CellRef::parse("B2").unwrap()).unwrap().value.clone(), 7.0.into()));
    assert!(at("D1").formula.as_ref().unwrap().text.contains(&own.name));
    let (again, _) = open(&io::save_bytes(b.wb(), "x.xlsx").unwrap());
    assert_eq!(again.wb().sheets.iter().flat_map(|s| &s.tables).count(), 2);
}
