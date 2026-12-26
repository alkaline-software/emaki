//! Form controls made, set, tied together and taken away, as a file has them after. (Studio addition.)

use gridcraft_core::CellRef;
use gridcraft_model::{Anchor, AnchorMode, Control, ControlKind, ObjectTag, Shape, ShapeKind, Workbook};

use crate::{read_xlsx, write_xlsx};

fn control(id: u32, kind: ControlKind, row: u32) -> Control {
    Control { id, kind, name: format!("Mine {id}"), words: if matches!(kind, ControlKind::Check | ControlKind::Button) { format!("A & <b>\n{id}") } else { String::new() }, anchor: Anchor { cell: CellRef::new(row, 1), dx: 5., dy: 3., width: 100., height: 30., mode: AnchorMode::MoveOnly }, max: 100, step: 1, page: 10, lines: 8, face: Some("Arial".into()), size: Some(12.), ..Default::default() }
}

fn again(wb: &Workbook) -> Workbook {
    read_xlsx(&write_xlsx(wb).unwrap()).unwrap().0
}

/// Without the numbers a file gives them.
fn plain(all: &[Control]) -> Vec<Control> {
    all.iter().map(|c| Control { id: 0, file: 0, face: None, size: None, ..c.clone() }).collect()
}

fn book() -> Workbook {
    use ControlKind::*;
    let mut wb = Workbook::new();
    let sh = wb.sheet_mut(0).unwrap();
    let all = [Button, Check, Option, Option, Group, List, Drop, Spin, Scroll, Label];
    sh.controls = all.iter().enumerate().map(|(i, k)| control(i as u32 + 1, *k, i as u32 * 3)).collect();
    sh.controls[0].unprinted = true;
    sh.controls[0].macro_name = Some("Book!Go".into());
    sh.controls[1].value = 2;
    (sh.controls[2].link, sh.controls[2].first) = (Some("$K$1".into()), true);
    (sh.controls[5].several, sh.controls[5].picked, sh.controls[5].source) = (true, vec![1, 3], Some("$J$1:$J$4".into()));
    (sh.controls[6].lines, sh.controls[6].value) = (3, 2);
    (sh.controls[7].min, sh.controls[7].max, sh.controls[7].step, sh.controls[7].value) = (2, 9, 3, 5);
    (sh.controls[8].across, sh.controls[8].flat) = (true, true);
    wb
}

#[test]
fn controls_made_are_read_again_as_they_were() {
    let wb = book();
    let one = again(&wb);
    assert_eq!(plain(&one.sheets[0].controls), plain(&wb.sheets[0].controls));
    assert_eq!(one.sheets[0].stack().len(), 10);
    // A second time the pieces of the file are kept as they are.
    let two = again(&one);
    assert_eq!(two.sheets[0].controls, one.sheets[0].controls);
}

#[test]
fn a_control_changed_or_gone_is_so_in_every_piece() {
    let mut wb = again(&book());
    let sh = wb.sheet_mut(0).unwrap();
    sh.controls.remove(0);
    let c = &mut sh.controls[0];
    (c.words, c.name, c.value, c.link, c.unprinted, c.anchor.mode) = ("New\nwords".into(), "Said \"so\"".into(), 1, Some("$A$9".into()), true, AnchorMode::MoveAndSize);
    (c.anchor.cell, c.anchor.width) = (CellRef::new(2, 4), 210.);
    let spin = sh.controls.iter_mut().find(|c| c.kind == ControlKind::Spin).unwrap();
    (spin.min, spin.max, spin.step, spin.page) = (0, 50, 1, 7);
    let list = sh.controls.iter_mut().find(|c| c.kind == ControlKind::List).unwrap();
    (list.extend, list.picked) = (true, vec![2]);
    let hidden = sh.controls[3].id;
    sh.tags.insert(hidden, ObjectTag { name: String::new(), hidden: true });
    let mut other = control(900, ControlKind::Check, 40);
    other.value = 1;
    sh.controls.push(other);
    // The cell it is linked to says it.
    sh.cells.set(CellRef::new(8, 0), gridcraft_model::Cell { value: gridcraft_core::Value::Bool(true), ..Default::default() });
    let new = again(&wb);
    assert_eq!(plain(&new.sheets[0].controls), plain(&wb.sheets[0].controls));
    assert!(new.sheets[0].tags[&new.sheets[0].controls[3].id].hidden);
    let bytes = write_xlsx(&wb).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    assert_eq!(names.iter().filter(|n| n.contains("ctrlProps/")).count(), 10);
    for name in names.iter().filter(|n| n.ends_with(".vml") || n.contains("drawing1.xml") || n.contains("sheet1.xml")) {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
        assert!(!text.contains("_x0000_s1025\"") && !text.contains("shapeId=\"1025\"") && !text.contains("Mine 1\""), "{name}");
    }
    // All gone, nothing of them is left.
    wb.sheet_mut(0).unwrap().controls.clear();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(write_xlsx(&wb).unwrap())).unwrap();
    assert!(!zip.file_names().any(|n| n.contains("ctrlProps/") || n.ends_with(".vml")));
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut text).unwrap();
    assert!(!text.contains("control") && !text.contains("legacyDrawing"));
}

#[test]
fn controls_and_shapes_lie_and_are_tied_as_they_were() {
    let mut wb = book();
    let sh = wb.sheet_mut(0).unwrap();
    let shape = |id, row| Shape { id, kind: ShapeKind::Ellipse, anchor: Anchor { cell: CellRef::new(row, 4), width: 60., height: 40., ..Default::default() }, fill: gridcraft_model::Color::rgb(1, 2, 3), line: Default::default(), text: "Shape".into(), format: Default::default() };
    sh.shapes = vec![shape(20, 2), shape(21, 8)];
    assert!(crate::groups::tie(sh, &[3, 4, 20], 50));
    sh.tags.insert(50, ObjectTag { name: "Together".into(), hidden: false });
    // One over another: the second shape lies under a control.
    let order: Vec<u32> = [21, 1].into_iter().chain(sh.stack().into_iter().filter(|x| ![21, 1].contains(x))).collect();
    sh.order = order.clone();
    let spoken = |wb: &Workbook| {
        let sh = &wb.sheets[0];
        let name = |id: &u32| sh.controls.iter().find(|c| c.id == *id).map_or_else(|| sh.shapes.iter().find(|s| s.id == *id).map(|s| format!("{:?}", s.anchor.cell)).unwrap_or_default(), |c| c.name.clone());
        (sh.stack().iter().map(name).collect::<Vec<_>>(), sh.ties.iter().map(|t| (t.of.iter().map(name).collect::<Vec<_>>(), sh.tags[&t.id].name.clone())).collect::<Vec<_>>())
    };
    let one = again(&wb);
    assert_eq!(spoken(&one), spoken(&wb));
    assert_eq!(spoken(&one).1.len(), 1);
    let two = again(&one);
    assert_eq!(spoken(&two), spoken(&wb));
    let near = |a: &Anchor, b: &Anchor| a.cell == b.cell && [(a.dx, b.dx), (a.dy, b.dy), (a.width, b.width), (a.height, b.height)].iter().all(|(a, b)| (a - b).abs() < 0.01);
    assert!(two.sheets[0].controls.iter().zip(&wb.sheets[0].controls).all(|(a, b)| near(&a.anchor, &b.anchor)));
    assert!(two.sheets[0].shapes.iter().all(|s| wb.sheets[0].shapes.iter().any(|t| near(&s.anchor, &t.anchor) && s.fill == t.fill && s.text == t.text)));
    let mut free = two;
    let sh = free.sheet_mut(0).unwrap();
    let id = sh.ties[0].id;
    assert_eq!(crate::groups::untie(sh, id).unwrap().len(), 3);
    assert!(again(&free).sheets[0].ties.is_empty());
}

/// Excel 2007 wrote a control into the old drawing alone.
#[test]
fn a_control_of_the_old_drawing_alone_is_read_and_kept() {
    let wb = book();
    let bytes = write_xlsx(&wb).unwrap();
    let mut from = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut to = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for i in 0..from.len() {
        let mut f = from.by_index(i).unwrap();
        let name = f.name().to_string();
        let mut data = vec![];
        std::io::Read::read_to_end(&mut f, &mut data).unwrap();
        if name.contains("ctrlProps/") {
            continue;
        }
        if name.ends_with("sheet1.xml") || name.ends_with("sheet1.xml.rels") {
            let mut text = String::from_utf8(data).unwrap();
            if let (Some(a), Some(z)) = (text.find("<mc:AlternateContent"), text.rfind("</mc:AlternateContent>")) {
                text.replace_range(a..z + "</mc:AlternateContent>".len(), "");
            }
            while let Some(z) = text.find("ctrlProps/") {
                let a = text[..z].rfind("<Relationship ").unwrap();
                let end = z + text[z..].find("/>").unwrap() + 2;
                text.replace_range(a..end, "");
            }
            data = text.into_bytes();
        }
        to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut to, &data).unwrap();
    }
    let old = read_xlsx(&to.finish().unwrap().into_inner()).unwrap().0;
    let unnamed = |wb: &Workbook| plain(&wb.sheets[0].controls).into_iter().map(|c| Control { name: String::new(), ..c }).collect::<Vec<_>>();
    assert_eq!(unnamed(&old), unnamed(&wb));
    assert_eq!(unnamed(&again(&old)), unnamed(&wb));
}

/// A Chinese Excel calls the style every cell begins with 常规: it was written a second time beside `Normal`.
#[test]
fn the_first_style_keeps_its_name_and_is_one() {
    let wb = gridcraft_model::Workbook::new();
    let swap = |bytes: &[u8]| {
        let mut from = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut to = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for i in 0..from.len() {
            let mut f = from.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut text = vec![];
            std::io::Read::read_to_end(&mut f, &mut text).unwrap();
            if name == "xl/styles.xml" {
                text = String::from_utf8(text).unwrap().replace("name=\"Normal\"", "name=\"常规\"").into_bytes();
            }
            to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut to, &text).unwrap();
        }
        to.finish().unwrap().into_inner()
    };
    let file = swap(&write_xlsx(&wb).unwrap());
    let back = write_xlsx(&read_xlsx(&file).unwrap().0).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip::ZipArchive::new(std::io::Cursor::new(back)).unwrap().by_name("xl/styles.xml").unwrap(), &mut text).unwrap();
    assert!(text.contains("<cellStyles count=\"1\"><cellStyle name=\"常规\" xfId=\"0\" builtinId=\"0\"/>"), "{text}");
}
