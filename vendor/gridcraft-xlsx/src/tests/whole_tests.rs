//! What a file says beside what the model holds is in the file a save makes. (Studio addition.)

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_model::{FontScheme, Workbook};

use super::make_zip;
use crate::{read_xlsx, write_xlsx};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const THEME: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Office Theme\"><a:themeElements><a:clrScheme name=\"Office\"><a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1><a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1><a:dk2><a:srgbClr val=\"1F497D\"/></a:dk2><a:lt2><a:srgbClr val=\"EEECE1\"/></a:lt2><a:accent1><a:srgbClr val=\"4F81BD\"/></a:accent1><a:accent2><a:srgbClr val=\"C0504D\"/></a:accent2><a:accent3><a:srgbClr val=\"9BBB59\"/></a:accent3><a:accent4><a:srgbClr val=\"8064A2\"/></a:accent4><a:accent5><a:srgbClr val=\"4BACC6\"/></a:accent5><a:accent6><a:srgbClr val=\"F79646\"/></a:accent6><a:hlink><a:srgbClr val=\"0000FF\"/></a:hlink><a:folHlink><a:srgbClr val=\"800080\"/></a:folHlink></a:clrScheme><a:fontScheme name=\"Office\"><a:majorFont><a:latin typeface=\"Cambria\" panose=\"02040503050406030204\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/><a:font script=\"Jpan\" typeface=\"ＭＳ Ｐゴシック\"/><a:font script=\"Hans\" typeface=\"宋体\"/></a:majorFont><a:minorFont><a:latin typeface=\"Calibri\" panose=\"020F0502020204030204\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/><a:font script=\"Hans\" typeface=\"宋体\"/></a:minorFont></a:fontScheme><a:fmtScheme name=\"Office\"><a:fillStyleLst><a:gradFill/></a:fillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>\n";

fn rels(items: &[(&str, &str, &str)]) -> String {
    let all: String = items.iter().map(|(id, kind, to)| format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"{to}\"/>", if kind.starts_with("http") { kind.to_string() } else { format!("{R}/{kind}") })).collect();
    format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{all}</Relationships>")
}

fn book() -> Vec<u8> {
    let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/></Types>";
    let workbook = format!("<workbook xmlns=\"{MAIN}\" xmlns:r=\"{R}\"><fileVersion appName=\"xl\" lastEdited=\"7\" lowestEdited=\"7\" rupBuild=\"27328\"/><fileSharing readOnlyRecommended=\"1\"/><workbookPr codeName=\"ThisWorkbook\" defaultThemeVersion=\"166925\"/><bookViews><workbookView xWindow=\"240\" yWindow=\"15\" windowWidth=\"16095\" windowHeight=\"9660\" tabRatio=\"700\"/></bookViews><sheets><sheet name=\"One\" sheetId=\"1\" r:id=\"rId1\"/></sheets><definedNames><definedName name=\"Tax\" description=\"what is paid\">0.2</definedName><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">One!$A$1:$C$9,One!$E$1:$F$9</definedName></definedNames><calcPr calcId=\"191029\" refMode=\"R1C1\"/><customWorkbookViews><customWorkbookView name=\"Mine\" guid=\"{{11111111-2222-4333-8444-555555555555}}\" windowWidth=\"100\" windowHeight=\"100\" activeSheetId=\"1\"/></customWorkbookViews></workbook>");
    let styles = format!("<styleSheet xmlns=\"{MAIN}\"><numFmts count=\"1\"><numFmt numFmtId=\"170\" formatCode=\"0.0000\"/></numFmts><fonts count=\"3\"><font><sz val=\"10\"/><color theme=\"1\"/><name val=\"Calibri\"/><family val=\"2\"/><charset val=\"134\"/><scheme val=\"minor\"/></font><font><b/><shadow/><sz val=\"14\"/><name val=\"Cambria\"/><family val=\"1\"/><scheme val=\"major\"/></font><font><sz val=\"10\"/><name val=\"Arial\"/><family val=\"2\"/></font></fonts><fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill><fill><gradientFill degree=\"90\"><stop position=\"0\"><color rgb=\"FFFF0000\"/></stop><stop position=\"1\"><color rgb=\"FF00FF00\"/></stop></gradientFill></fill></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" applyNumberFormat=\"0\"/></cellStyleXfs><cellXfs count=\"4\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"170\" fontId=\"1\" fillId=\"2\" borderId=\"0\" xfId=\"1\"><alignment horizontal=\"distributed\" readingOrder=\"2\" justifyLastLine=\"1\"/></xf><xf numFmtId=\"49\" fontId=\"2\" fillId=\"0\" borderId=\"0\" xfId=\"0\" quotePrefix=\"1\"/><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs><cellStyles count=\"2\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/><cellStyle name=\"Heading 1\" xfId=\"1\" builtinId=\"16\" customBuiltin=\"1\"/></cellStyles><dxfs count=\"2\"><dxf><font><color rgb=\"FF123456\"/></font><numFmt numFmtId=\"171\" formatCode=\"0.0\"/></dxf><dxf><fill><patternFill><bgColor rgb=\"FFABCDEF\"/></patternFill></fill></dxf></dxfs><tableStyles count=\"1\" defaultTableStyle=\"Ours\" defaultPivotStyle=\"PivotStyleLight16\"><tableStyle name=\"Ours\" pivot=\"0\" count=\"1\"><tableStyleElement type=\"headerRow\" dxfId=\"1\"/></tableStyle></tableStyles><colors><mruColors><color rgb=\"FF112233\"/></mruColors></colors></styleSheet>");
    let sheet = format!("<worksheet xmlns=\"{MAIN}\" xmlns:r=\"{R}\" xmlns:x14ac=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac\"><sheetPr codeName=\"Sheet1\"><outlinePr summaryBelow=\"0\"/><pageSetUpPr autoPageBreaks=\"0\"/></sheetPr><sheetViews><sheetView showRuler=\"0\" colorId=\"9\" defaultGridColor=\"0\" workbookViewId=\"0\"/></sheetViews><sheetFormatPr baseColWidth=\"12\" defaultRowHeight=\"15\" x14ac:dyDescent=\"0.25\"/><sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>1</v></c><c r=\"B1\" s=\"2\" t=\"str\"><v>007</v></c><c r=\"C1\"><f>INDEX(A1:A9,MATCH(1,A1:A9,0))</f><v>1</v></c></row><row r=\"2\"><c r=\"E2\" t=\"str\"><v>N</v></c></row><row r=\"3\"><c r=\"E3\"><v>4</v></c></row></sheetData><sheetProtection sheet=\"1\" formatCells=\"0\" insertHyperlinks=\"0\" pivotTables=\"0\"/><scenarios current=\"0\" show=\"0\"><scenario name=\"Best\" count=\"1\" user=\"Ann\" comment=\"c\"><inputCells r=\"A1\" val=\"5\"/></scenario></scenarios><autoFilter ref=\"A1:C9\"><filterColumn colId=\"0\" hiddenButton=\"1\"/></autoFilter><phoneticPr fontId=\"1\" type=\"noConversion\"/><dataValidations count=\"1\"><dataValidation type=\"whole\" imeMode=\"off\" allowBlank=\"1\" showInputMessage=\"1\" showErrorMessage=\"1\" sqref=\"A5\"><formula1>1</formula1><formula2>9</formula2></dataValidation></dataValidations><pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/><pageSetup paperSize=\"9\" firstPageNumber=\"4\" pageOrder=\"overThenDown\" blackAndWhite=\"1\" cellComments=\"atEnd\" errors=\"NA\" useFirstPageNumber=\"1\" horizontalDpi=\"300\" copies=\"3\"/><headerFooter><oddHeader>&amp;C&amp;G</oddHeader></headerFooter><ignoredErrors><ignoredError sqref=\"B1\" numberStoredAsText=\"1\"/></ignoredErrors><legacyDrawing r:id=\"rId1\"/><legacyDrawingHF r:id=\"rId2\"/><tableParts count=\"1\"><tablePart r:id=\"rId4\"/></tableParts><extLst><ext uri=\"{{AAAAAAAA-0000-4000-8000-000000000000}}\" xmlns:q=\"urn:q\"><q:what>kept</q:what></ext></extLst></worksheet>");
    let table = format!("<table xmlns=\"{MAIN}\" id=\"7\" name=\"T\" displayName=\"T\" ref=\"E2:E3\" totalsRowShown=\"0\" headerRowDxfId=\"1\" dataDxfId=\"0\" comment=\"said of it\"><tableColumns count=\"1\"><tableColumn id=\"1\" name=\"N\" dataDxfId=\"1\"/></tableColumns><tableStyleInfo name=\"Ours\" showFirstColumn=\"0\" showLastColumn=\"0\" showRowStripes=\"1\" showColumnStripes=\"0\"/></table>");
    let comments = format!("<comments xmlns=\"{MAIN}\"><authors><author>Ann</author></authors><commentList><comment ref=\"A2\" authorId=\"0\"><text><r><rPr><b/><sz val=\"9\"/><color indexed=\"81\"/><rFont val=\"Tahoma\"/><family val=\"2\"/></rPr><t>Ann:</t></r><r><rPr><sz val=\"9\"/><color indexed=\"81\"/><rFont val=\"Tahoma\"/><family val=\"2\"/></rPr><t xml:space=\"preserve\">\nlook</t></r></text></comment></commentList></comments>");
    let vml = "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"/><v:shape id=\"_x0000_s1025\" type=\"#_x0000_t202\" style='position:absolute;width:300pt;visibility:hidden' fillcolor=\"#abcdef\"><x:ClientData ObjectType=\"Note\"><x:Anchor>1, 5, 1, 6, 9, 7, 12, 8</x:Anchor><x:Row>1</x:Row><x:Column>0</x:Column></x:ClientData></v:shape></xml>";
    let header = "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\"><v:shape id=\"CH\" style=\"width:80pt\"><v:imagedata o:relid=\"rId1\" o:title=\"logo\"/></v:shape></xml>";
    let core = "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:creator>Ann</dc:creator><cp:lastModifiedBy>Bo</cp:lastModifiedBy><dcterms:created xsi:type=\"dcterms:W3CDTF\">2020-01-02T03:04:05Z</dcterms:created></cp:coreProperties>";
    let app = "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>Microsoft Excel</Application><TitlesOfParts><vt:vector size=\"1\" baseType=\"lpstr\"><vt:lpstr>One</vt:lpstr></vt:vector></TitlesOfParts><Manager>Cy</Manager><AppVersion>16.0300</AppVersion></Properties>";
    let root = rels(&[("rId1", "officeDocument", "xl/workbook.xml"), ("rId2", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml"), ("rId3", "extended-properties", "docProps/app.xml")]);
    let of_book = rels(&[("rId1", "worksheet", "worksheets/sheet1.xml"), ("rId2", "styles", "styles.xml"), ("rId3", "theme", "theme/theme1.xml")]);
    let of_sheet = rels(&[("rId1", "vmlDrawing", "../drawings/vmlDrawing1.vml"), ("rId2", "vmlDrawing", "../drawings/vmlDrawing2.vml"), ("rId3", "comments", "../comments1.xml"), ("rId4", "table", "../tables/table1.xml")]);
    let of_header = rels(&[("rId1", "image", "../media/image1.png")]);
    make_zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("docProps/core.xml", core.as_bytes()),
        ("docProps/app.xml", app.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", of_book.as_bytes()),
        ("xl/styles.xml", styles.as_bytes()),
        ("xl/theme/theme1.xml", THEME.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
        ("xl/worksheets/_rels/sheet1.xml.rels", of_sheet.as_bytes()),
        ("xl/tables/table1.xml", table.as_bytes()),
        ("xl/comments1.xml", comments.as_bytes()),
        ("xl/drawings/vmlDrawing1.vml", vml.as_bytes()),
        ("xl/drawings/vmlDrawing2.vml", header.as_bytes()),
        ("xl/drawings/_rels/vmlDrawing2.vml.rels", of_header.as_bytes()),
        ("xl/media/image1.png", b"a logo"),
    ])
}

fn parts(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            (f.name().to_string(), b)
        })
        .collect()
}

fn has(parts: &HashMap<String, Vec<u8>>, name: &str, all: &[&str]) {
    let x = String::from_utf8_lossy(parts.get(name).unwrap_or_else(|| panic!("no {name}")));
    for s in all {
        assert!(x.contains(s), "{name} has no {s}: {x}");
    }
}

fn read() -> Workbook {
    let (wb, report) = read_xlsx(&book()).unwrap();
    assert!(!report.warnings.iter().any(|w| w.starts_with(crate::LOST)), "{:?}", report.warnings);
    wb
}

#[test]
fn a_file_nobody_changed_says_all_it_said() {
    let wb = read();
    let now = parts(&write_xlsx(&wb).unwrap());
    assert_eq!(now["xl/theme/theme1.xml"], THEME.as_bytes(), "the theme is the same to the byte");
    has(&now, "xl/comments1.xml", &["<rFont val=\"Tahoma\"/>", "<b/><sz val=\"9\"/>", "<t>Ann:</t>"]);
    has(&now, "xl/drawings/vmlDrawing1.vml", &["fillcolor=\"#abcdef\"", "width:300pt", "<x:Anchor>1, 5, 1, 6, 9, 7, 12, 8</x:Anchor>"]);
    has(&now, "xl/workbook.xml", &["lastEdited=\"7\"", "readOnlyRecommended=\"1\"", "codeName=\"ThisWorkbook\"", "defaultThemeVersion=\"166925\"", "tabRatio=\"700\"", "description=\"what is paid\"", "One!$A$1:$C$9,One!$E$1:$F$9", "refMode=\"R1C1\"", "name=\"Mine\"", "_xlnm._FilterDatabase"]);
    has(
        &now,
        "xl/worksheets/sheet1.xml",
        &[
            "codeName=\"Sheet1\"",
            "<outlinePr summaryBelow=\"0\"/>",
            "autoPageBreaks=\"0\"",
            "showRuler=\"0\"",
            "colorId=\"9\"",
            "baseColWidth=\"12\"",
            "<c r=\"C1\"><f>INDEX(",
            "insertHyperlinks=\"0\"",
            "pivotTables=\"0\"",
            "formatCells=\"0\"",
            "<scenario name=\"Best\"",
            "hiddenButton=\"1\"",
            "<phoneticPr",
            "imeMode=\"off\"",
            "left=\"0.7\"",
            "firstPageNumber=\"4\" useFirstPageNumber=\"1\"",
            "overThenDown",
            "blackAndWhite=\"1\"",
            "cellComments=\"atEnd\"",
            "errors=\"NA\"",
            "copies=\"3\"",
            "numberStoredAsText=\"1\"",
            "<legacyDrawingHF ",
            "<q:what>kept</q:what>",
        ],
    );
    has(&now, "xl/tables/table1.xml", &["headerRowDxfId=\"1\"", "dataDxfId=\"0\"", "comment=\"said of it\"", "id=\"1\" name=\"T\""]);
    has(
        &now,
        "xl/styles.xml",
        &[
            "<charset val=\"134\"/><scheme val=\"minor\"/>",
            "<shadow/>",
            "<family val=\"1\"/><scheme val=\"major\"/>",
            "<gradientFill degree=\"90\">",
            "numFmtId=\"170\" formatCode=\"0.0000\"",
            "readingOrder=\"2\"",
            "justifyLastLine=\"1\"",
            "quotePrefix=\"1\"",
            "<cellStyle name=\"Heading 1\" xfId=\"1\" builtinId=\"16\" customBuiltin=\"1\"/>",
            "<numFmt numFmtId=\"171\" formatCode=\"0.0\"/>",
            "<tableStyle name=\"Ours\"",
            "<mruColors>",
        ],
    );
    has(&now, "docProps/core.xml", &["<cp:lastModifiedBy>Bo<", "2020-01-02T03:04:05Z", "<dc:creator>Ann<"]);
    has(&now, "docProps/app.xml", &["<Application>Microsoft Excel<", "<Manager>Cy<", "16.0300"]);
    assert!(!String::from_utf8_lossy(&now["docProps/app.xml"]).contains("TitlesOfParts"));
    let logo = now.iter().find(|(_, b)| b.as_slice() == b"a logo").expect("the picture of the header");
    let vml = now.iter().find(|(n, b)| n.ends_with(".vml") && String::from_utf8_lossy(b).contains("logo")).unwrap().0;
    let (dir, file) = vml.rsplit_once('/').unwrap();
    has(&now, &format!("{dir}/_rels/{file}.rels"), &[&format!("/{}", logo.0)]);
    // And what was written is read as it was, and written as it is.
    let again = parts(&write_xlsx(&read_xlsx(&write_xlsx(&wb).unwrap()).unwrap().0).unwrap());
    for (name, bytes) in &now {
        assert_eq!(String::from_utf8_lossy(&again[name]), String::from_utf8_lossy(bytes), "{name}");
    }
}

#[test]
fn the_files_own_look_is_that_of_a_bare_cell() {
    let wb = read();
    let plain = &wb.styles.get(gridcraft_model::StyleId::DEFAULT).font;
    assert_eq!((plain.name.as_str(), plain.size, plain.scheme()), ("Calibri", 10., FontScheme::Minor));
    assert_eq!(wb.styles.get(wb.sheet(0).unwrap().style_id(CellRef::new(0, 0))).named(), Some("Heading 1"));
}

#[test]
fn a_changed_theme_keeps_what_was_not_changed() {
    let mut wb = read();
    wb.theme.colors[5] = 0x00AA11;
    wb.theme.minor_font = "Verdana".into();
    let now = parts(&write_xlsx(&wb).unwrap());
    has(&now, "xl/theme/theme1.xml", &["<a:accent2><a:srgbClr val=\"00AA11\"/></a:accent2>", "<a:sysClr val=\"windowText\"", "typeface=\"宋体\"", "typeface=\"ＭＳ Ｐゴシック\"", "<a:latin typeface=\"Verdana\"/>", "<a:latin typeface=\"Cambria\" panose=\"02040503050406030204\"/>", "<a:gradFill/>"]);
    assert_eq!(read_xlsx(&write_xlsx(&wb).unwrap()).unwrap().0.theme.colors, wb.theme.colors);
}

#[test]
fn what_is_changed_is_written_anew_beside_what_is_not() {
    let mut wb = read();
    let s = Arc::make_mut(&mut wb.sheets[0]);
    // The note goes a row down, the filter is another, the table is named again.
    let note = s.comments.remove(&CellRef::new(1, 0)).unwrap();
    s.comments.insert(CellRef::new(4, 2), note);
    s.autofilter.as_mut().unwrap().range = RangeRef::parse("A1:C20").unwrap();
    s.tables[0].banded_rows = false;
    s.print.print_area = RangeRef::parse("A1:B2");
    let now = parts(&write_xlsx(&wb).unwrap());
    has(&now, "xl/drawings/vmlDrawing1.vml", &["<x:Anchor>3, 5, 4, 6, 11, 7, 15, 8</x:Anchor>", "<x:Row>4</x:Row>", "<x:Column>2</x:Column>", "fillcolor=\"#abcdef\""]);
    has(&now, "xl/comments1.xml", &["ref=\"C5\"", "<rFont val=\"Tahoma\"/>"]);
    has(&now, "xl/tables/table1.xml", &["showRowStripes=\"0\"", "headerRowDxfId=\"1\"", "name=\"N\" dataDxfId=\"1\"", "comment=\"said of it\""]);
    has(&now, "xl/worksheets/sheet1.xml", &["<autoFilter ref=\"A1:C20\"/>"]);
    has(&now, "xl/workbook.xml", &["<definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">One!$A$1:$B$2</definedName>"]);
}

/// A picture's look, a shape's outline and a group's things are read, and what is changed of them goes into the file's own words for them.
#[test]
fn a_changed_object_keeps_what_was_not_changed() {
    use gridcraft_model::{Color, Member, Recolor};
    let frame = |row: u32, what: &str| format!("<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{what}<xdr:clientData/></xdr:twoCellAnchor>", row + 4);
    let sp = |id: u32, prst: &str| format!("<xdr:sp macro=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"S{id}\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm rot=\"1800000\"><a:off x=\"100\" y=\"0\"/><a:ext cx=\"100\" cy=\"50\"/></a:xfrm><a:prstGeom prst=\"{prst}\"><a:avLst><a:gd name=\"adj\" fmla=\"val 25000\"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val=\"112233\"/></a:solidFill><a:effectLst><a:glow rad=\"100\"><a:srgbClr val=\"FF0000\"/></a:glow></a:effectLst></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:rPr b=\"1\"/><a:t>one</a:t></a:r><a:r><a:t> two</a:t></a:r></a:p></xdr:txBody></xdr:sp>");
    let pic = "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"2\" name=\"P\" descr=\"d\"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=\"rId1\"><a:lum bright=\"20000\"/></a:blip><a:srcRect l=\"10000\" b=\"5000\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:effectLst><a:softEdge rad=\"9\"/></a:effectLst></xdr:spPr></xdr:pic>";
    let grp = format!("<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"9\" name=\"G\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"400\" cy=\"100\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"200\" cy=\"50\"/></a:xfrm></xdr:grpSpPr>{}</xdr:grpSp>", sp(10, "heart"));
    let drawing = format!("<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{R}\">{}{}{}</xdr:wsDr>", frame(1, pic), frame(6, &sp(3, "star5")), frame(12, &grp));
    let rels = |inner: &str| format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{inner}</Relationships>");
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/></Types>".into()),
        ("_rels/.rels", rels(&format!("<Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"xl/workbook.xml\"/>"))),
        ("xl/workbook.xml", format!("<workbook xmlns=\"{MAIN}\" xmlns:r=\"{R}\"><sheets><sheet name=\"One\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>")),
        ("xl/_rels/workbook.xml.rels", rels(&format!("<Relationship Id=\"rId1\" Type=\"{R}/worksheet\" Target=\"worksheets/sheet1.xml\"/>"))),
        ("xl/worksheets/sheet1.xml", format!("<worksheet xmlns=\"{MAIN}\" xmlns:r=\"{R}\"><sheetData/><drawing r:id=\"rId1\"/></worksheet>")),
        ("xl/worksheets/_rels/sheet1.xml.rels", rels(&format!("<Relationship Id=\"rId1\" Type=\"{R}/drawing\" Target=\"../drawings/drawing1.xml\"/>"))),
        ("xl/drawings/drawing1.xml", drawing),
        ("xl/drawings/_rels/drawing1.xml.rels", rels(&format!("<Relationship Id=\"rId1\" Type=\"{R}/image\" Target=\"../media/image1.png\"/>"))),
        ("xl/media/image1.png", "not a picture".into()),
    ];
    let all: Vec<(&str, &[u8])> = parts.iter().map(|(n, x)| (*n, x.as_bytes())).collect();
    let bytes = make_zip(&all);
    let (mut wb, report) = read_xlsx(&bytes).unwrap();
    assert_eq!(report.warnings, ["no styles part"]);
    let read = |bytes: &[u8]| String::from_utf8(super::whole_tests::parts(bytes)["xl/drawings/drawing1.xml"].clone()).unwrap();
    // Nothing changed, nothing is different.
    let same = read(&write_xlsx(&wb).unwrap());
    assert!(same.contains("<a:lum bright=\"20000\"/>") && same.contains("prst=\"star5\"") && same.contains("chExt cx=\"200\""), "{same}");
    let s = wb.sheet_mut(0).unwrap();
    assert_eq!((s.images[0].look.bright, s.images[0].look.crop), (20, [0.1, 0., 0., 0.05]));
    assert_eq!((s.shapes[0].format.geom.as_deref(), s.shapes[0].format.adjust.as_slice(), s.shapes[0].format.place.angle), (Some("star5"), &[25000.][..], 30.));
    let Member::Shape(heart) = &s.shapes[1].format.group[0].what else { panic!() };
    assert_eq!((heart.format.geom.as_deref(), s.shapes[1].format.group[0].at), (Some("heart"), [0.5, 0., 0.5, 1.]));
    s.images[0].look.recolor = Recolor::Grayscale;
    s.images[0].look.place.angle = 90.;
    s.images[0].look.crop[2] = 0.25;
    s.shapes[0].line = Color::Rgb(0x00FF00);
    s.shapes[0].format.line_width = Some(3.);
    s.shapes[0].format.geom = Some("sun".into());
    s.shapes[0].format.adjust.clear();
    s.shapes[1].format.place.angle = 45.;
    let (images, shapes) = (s.images.clone(), s.shapes.clone());
    let out = write_xlsx(&wb).unwrap();
    let now = read(&out);
    for kept in ["<a:softEdge rad=\"9\"/>", "<a:glow rad=\"100\">", "<a:rPr b=\"1\"/>", "<a:t> two</a:t>", "name=\"P\"", "prst=\"heart\"", "chExt cx=\"200\""] {
        assert!(now.contains(kept), "{kept} in {now}");
    }
    let (wb, report) = read_xlsx(&out).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let s = wb.sheet(0).unwrap();
    assert_eq!(s.images[0].look, images[0].look);
    let near = |a: &gridcraft_model::Anchor, b: &gridcraft_model::Anchor| (a.width - b.width).abs() < 0.1 && (a.height - b.height).abs() < 0.1 && a.cell == b.cell;
    assert!(near(&s.images[0].anchor, &images[0].anchor) && near(&s.shapes[1].anchor, &shapes[1].anchor), "{:?} {:?}", s.images[0].anchor, images[0].anchor);
    assert_eq!((&s.shapes[0].format, s.shapes[0].line), (&shapes[0].format, shapes[0].line));
}

/// Objects put together are a group in the file, and taken apart they are what they were.
#[test]
fn a_group_is_made_and_taken_apart() {
    use gridcraft_model::{Anchor, Color, Image, Shape, ShapeKind};
    let mut wb = Workbook::new();
    let theme = wb.theme.clone();
    let s = wb.sheet_mut(0).unwrap();
    let at = |row: u32, w: f32| Anchor { cell: CellRef::new(row, 1), dx: 3., dy: 2., width: w, height: 40., ..Default::default() };
    s.images.push(Image { id: 1, anchor: at(1, 60.), data: b"one".to_vec(), mime: "image/png".into(), alt: "A".into(), look: Default::default() });
    s.images.push(Image { id: 2, anchor: at(6, 90.), data: b"two".to_vec(), mime: "image/png".into(), alt: "B".into(), look: Default::default() });
    s.shapes.push(Shape { id: 3, kind: ShapeKind::Ellipse, anchor: at(9, 30.), fill: Color::Rgb(0x112233), line: Color::Auto, text: "In it".into(), format: Default::default() });
    assert_eq!(crate::groups::group(s, &[1, 2], &[3], &theme, 9), Some(9));
    let out = write_xlsx(&wb).unwrap();
    let (mut again, report) = read_xlsx(&out).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let s = again.sheet_mut(0).unwrap();
    assert_eq!((s.images.len(), s.shapes.len(), s.shapes[0].format.group.len()), (0, 1, 3));
    let id = s.shapes[0].id;
    let all = crate::groups::ungroup(s, id, 50).unwrap();
    assert_eq!(all, [(true, 50), (true, 51), (false, 52)]);
    assert_eq!((s.images[1].data.as_slice(), s.images[1].anchor.cell, s.images[1].anchor.width.round(), s.shapes[0].text.as_str()), (&b"two"[..], CellRef::new(6, 1), 90., "In it"));
    let (back, report) = read_xlsx(&write_xlsx(&again).unwrap()).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let s = back.sheet(0).unwrap();
    assert_eq!((s.images.len(), s.shapes.len(), s.images[0].data.as_slice()), (2, 1, &b"one"[..]));
}

/// A chart whose title, legend or a color is changed keeps what else its file says of it.
#[test]
fn a_changed_chart_keeps_what_was_not_changed() {
    use gridcraft_model::{Chart, ChartKind, Color, LegendPos, Series};
    let mut wb = Workbook::new();
    let s = wb.sheet_mut(0).unwrap();
    let one = |v: &str, kind| Series { more: Default::default(), name: None, categories: Some("Sheet1!$A$1:$A$3".into()), values: format!("Sheet1!${v}$1:${v}$3"), bubble_sizes: None, color: None, secondary: kind == Some(ChartKind::Line), kind, smooth: false, trendlines: vec![] };
    s.charts.push(Chart { more: Default::default(), id: 1, kind: ChartKind::Combo, title: Some("Old".into()), series: vec![one("B", Some(ChartKind::AreaStacked)), one("C", Some(ChartKind::Line))], legend: LegendPos::Bottom, gridlines: true, anchor: Default::default(), data_labels: false, style: 2, x_title: None, y_title: None, source: None, by_rows: false, pivot: None });
    let mut wb = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap().0;
    let s = wb.sheet_mut(0).unwrap();
    assert_eq!(s.charts[0].series.iter().map(|x| (x.kind, x.secondary)).collect::<Vec<_>>(), [(Some(ChartKind::AreaStacked), false), (Some(ChartKind::Line), true)]);
    // As a file of Excel's says more of it.
    for e in Arc::make_mut(s.preserved.as_mut().unwrap()).elements.iter_mut().filter(|e| e.slot.starts_with("chart:")) {
        e.xml = e.xml.replace("<c:chart>", "<c:roundedCorners val=\"1\"/><c:chart>").replacen("</c:ser>", "<c:extLst><c:ext uri=\"mine\"/></c:extLst></c:ser>", 1);
    }
    let ch = &mut s.charts[0];
    (ch.title, ch.legend, ch.gridlines, ch.data_labels, ch.y_title) = (Some("New".into()), LegendPos::Right, false, true, Some("Up".into()));
    ch.series[1].color = Some(Color::Rgb(0xABCDEF));
    let want = ch.clone();
    let bytes = write_xlsx(&wb).unwrap();
    let xml = String::from_utf8(parts(&bytes)["xl/charts/chart1.xml"].clone()).unwrap();
    assert!(["roundedCorners val=\"1\"", "uri=\"mine\"", "ABCDEF", "New", "val=\"r\""].iter().all(|w| xml.contains(w)) && !xml.contains("majorGridlines"), "{xml}");
    let (again, report) = read_xlsx(&bytes).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let got = &again.sheet(0).unwrap().charts[0];
    assert_eq!((&got.title, got.legend, got.gridlines, got.data_labels, &got.y_title, got.series[1].color), (&want.title, want.legend, false, true, &want.y_title, want.series[1].color));
}
