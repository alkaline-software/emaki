//! Files made by hand, marked, and read back by the parser; and files broken on purpose, which may be refused and never stop the app.

use std::collections::BTreeMap;
use std::sync::Arc;

use hayro_syntax::object::{Array, Dict, Name, Rect, Stream};
use hayro_syntax::Pdf;

use super::*;

/// A file of these objects, the first its catalog, its table of rows or a stream.
fn file_of(parts: &[String], stream: bool, more: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = Vec::new();
    for (ix, part) in parts.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{part}\nendobj\n", ix + 1).bytes());
    }
    let start = out.len();
    if stream {
        let mut rows = vec![0u8; 7];
        at.push(start);
        for a in &at {
            rows.push(1);
            rows.extend((*a as u32).to_be_bytes());
            rows.extend([0, 0]);
        }
        out.extend(format!("{} 0 obj\n<</Type/XRef/W[1 4 2]/Size {}/Root 1 0 R{more}/Length {}>>stream\n", at.len(), at.len() + 1, rows.len()).bytes());
        out.extend(rows);
        out.extend(format!("\nendstream\nendobj\nstartxref\n{start}\n%%EOF").bytes());
    } else {
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
        out.extend(at.iter().flat_map(|a| format!("{a:010} 00000 n \n").into_bytes()));
        out.extend(format!("trailer<</Size {}/Root 1 0 R{more}>>\nstartxref\n{start}\n%%EOF", at.len() + 1).bytes());
    }
    out
}

/// Three pages in two lists, what is over them inherited, the first with a mark of another reader's, its card, an answer to it, a link and a stamp; and a form.
fn made() -> Vec<String> {
    let ink = "BT /F 12 Tf 20 150 Td (own words) Tj ET";
    let look = "1 0 0 rg 0 0 10 10 re f";
    vec![
        "<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[14 0 R 15 0 R 16 0 R]/DA(/Helv 0 Tf 0 g)/XFA(x)>>>>".into(),
        "<</Type/Pages/Kids[3 0 R 13 0 R]/Count 3/MediaBox[0 0 200 200]/Resources<</Font<</F 6 0 R>>>>>>".into(),
        "<</Type/Pages/Parent 2 0 R/Kids[4 0 R 5 0 R]/Count 2/Rotate 90>>".into(),
        "<</Type/Page/Parent 3 0 R/Contents 7 0 R/Annots 8 0 R>>".into(),
        "<</Type/Page/Parent 3 0 R/Rotate 0/Contents[7 0 R 7 0 R]>>".into(),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        format!("<</Length {}>>stream\n{ink}\nendstream", ink.len()),
        "[9 0 R 10 0 R 11 0 R 12 0 R<</Type/Annot/Subtype/Link/Rect[0 0 9 9]/Dest[13 0 R/Fit]>>]".into(),
        "<</Type/Annot/Subtype/Highlight/Rect[20 145 80 165]/QuadPoints[20 165 80 165 20 145 80 145]/C[1 1 0]/Contents(said)/Popup 10 0 R/Custom 7/T(Someone)>>".into(),
        "<</Type/Annot/Subtype/Popup/Parent 9 0 R/Rect[0 0 50 50]>>".into(),
        "<</Type/Annot/Subtype/Text/IRT 9 0 R/Rect[0 0 5 5]/Contents(answer)>>".into(),
        format!("<</Type/Annot/Subtype/Stamp/Rect[100 100 140 140]/AP<</N 17 0 R>>/Name/Approved>>{}", ""),
        "<</Type/Page/Parent 2 0 R/Annots[14 0 R 15 0 R 18 0 R 19 0 R]>>".into(),
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/Rect[10 10 110 30]/MK<</BC[0 0 0]/BG[1 1 0.9]>>/F 4>>".into(),
        "<</Type/Annot/Subtype/Widget/FT/Ch/Ff 131072/T(town)/Opt[[(a)(Aachen)][(b)(Bern)]]/V(a)/Rect[10 40 110 60]/F 4>>".into(),
        "<</FT/Btn/Ff 32768/T(way)/Kids[18 0 R 19 0 R]/V/Off>>".into(),
        format!("<</Type/XObject/Subtype/Form/BBox[0 0 10 10]/Length {}>>stream\n{look}\nendstream", look.len()),
        "<</Type/Annot/Subtype/Widget/Parent 16 0 R/Rect[10 70 20 80]/AS/Off/AP<</N<</left 17 0 R/Off 17 0 R>>>>/F 4>>".into(),
        "<</Type/Annot/Subtype/Widget/Parent 16 0 R/Rect[30 70 40 80]/AS/Off/AP<</N<</right 17 0 R/Off 17 0 R>>>>/F 4>>".into(),
    ]
}

fn read(bytes: Vec<u8>) -> Base {
    Base::read(Arc::new(Pdf::new(bytes).unwrap_or_else(|_| panic!("it opens"))), "").unwrap()
}

/// What the file is once `edits` are written after it.
fn after(base: &Base, edits: &Edits) -> Base {
    let tail = base.tail(edits, &NoFaces, &How::default()).unwrap();
    let bytes = [base.bytes(), &tail].concat();
    assert!(bytes.starts_with(base.bytes()));
    read(bytes)
}

fn put(base: &Base, page: usize, change: impl FnOnce(&mut Vec<Mark>)) -> Edits {
    let mut edits = Edits::none(base.len());
    let mut marks = base.marks(page);
    change(&mut marks);
    Arc::make_mut(&mut edits.leaves)[page].marks = Some(Arc::new(marks));
    edits
}

/// One of each kind there is.
fn one_of_each() -> Vec<Mark> {
    let quad = [[20., 165.], [80., 165.], [20., 145.], [80., 145.]];
    let kinds = [Kind::Highlight, Kind::Underline, Kind::Strike, Kind::Note, Kind::Text, Kind::Ink, Kind::Line, Kind::Box, Kind::Oval, Kind::Polygon, Kind::Sign];
    kinds
        .into_iter()
        .enumerate()
        .map(|(n, kind)| {
            let mut m = Mark { rect: [10. + n as f64, 10., 60., 50.], ink: Some([1., 0., 0.]), words: format!("said \u{4f60} {n}"), by: "Me".into(), when: now(), alpha: 0.5, ..Mark::new(100 + n as u64, kind) };
            match kind {
                _ if kind.on_words() => m.quads = vec![quad],
                Kind::Ink => m.strokes = Arc::new(vec![vec![[10., 10.], [20., 30.], [40., 10.]], vec![[5., 5.]]]),
                Kind::Line => (m.strokes, m.heads) = (Arc::new(vec![vec![[10., 10.], [100., 90.]]]), (false, true)),
                Kind::Box => (m.fill, m.round, m.dash) = (Some([0., 1., 0.]), 6., Dash::Dashed),
                Kind::Oval => m.dash = Dash::Dotted,
                Kind::Polygon => m.strokes = Arc::new(vec![shapes::bubble([10., 20., 90., 60.], [20., 5.])]),
                Kind::Sign => (m.strokes, m.words) = (Arc::new(vec![vec![[10., 10.], [40., 12.], [30., 30.]], vec![[50., 10.], [80., 12.], [60., 30.], [52., 20.]]]), String::new()),
                Kind::Text => (m.ink, m.fill, m.face) = (None, Some([1., 1., 0.]), Type { family: Family::Serif, bold: true, size: 11., ink: [0., 0., 1.], ..Default::default() }),
                _ => {}
            }
            m.bound();
            m
        })
        .collect()
}

#[test]
fn every_kind_is_written_and_read_back() {
    for stream in [false, true] {
        let base = read(file_of(&made(), stream, ""));
        for page in 0..3 {
            let all = one_of_each();
            let was = base.marks(page).len();
            let back = after(&base, &put(&base, page, |marks| marks.extend(all.iter().cloned())));
            let got = back.marks(page);
            assert_eq!(got.len(), was + all.len());
            for (m, want) in got[was..].iter().zip(&all) {
                assert!(m.drawn, "{:?} is drawn", m.kind);
                let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
                assert!(near(&m.rect, &want.rect), "{:?} {:?}", m, want.rect);
                assert_eq!((m.kind, &m.words, &m.by, m.ink, m.fill, &m.face, m.heads, m.alpha, m.dash, m.round), (want.kind, &want.words, &want.by, want.ink, want.fill, &want.face, want.heads, want.alpha, want.dash, want.round));
                assert!(m.strokes.iter().flatten().zip(want.strokes.iter().flatten()).all(|(a, b)| near(a, b)), "{:?}", m.kind);
                assert_eq!((m.quads.len(), m.strokes.len()), (want.quads.len(), want.strokes.len()));
            }
            // The page's words are still its own, and the rest of the file is what it was.
            assert_eq!(back.pdf.pages()[page].page_stream().map(<[u8]>::to_vec), base.pdf.pages()[page].page_stream().map(<[u8]>::to_vec));
            assert_eq!(back.len(), 3);
            assert_eq!(back.paper(page), base.paper(page));
            // Marked again, it ends in one table more.
            let twice = after(&back, &put(&back, page, |marks| marks.truncate(was)));
            assert_eq!(twice.marks(page).len(), was);
        }
    }
}

#[test]
fn a_mark_of_anothers_keeps_what_is_not_changed() {
    let base = read(file_of(&made(), false, ""));
    let marks = base.marks(0);
    assert_eq!(marks.iter().map(|m| (m.kind, m.drawn)).collect::<Vec<_>>(), [(Kind::Highlight, false), (Kind::Other, true)]);
    assert!(base.undrawn(&marks));
    // Another color: drawn now, and the rest of it as it was.
    let back = after(&base, &put(&base, 0, |marks| marks[0].ink = Some([0., 1., 0.])));
    let a = back.dict((9, 0)).unwrap();
    assert_eq!((a.get::<i32>("Custom"), back.marks(0)[0].ink, back.marks(0)[0].drawn), (Some(7), Some([0., 1., 0.]), true));
    assert_eq!(back.marks(0)[0].words, "said");
    // A stamp moved is the same drawing at another place.
    let back = after(&base, &put(&base, 0, |marks| marks[1].move_by(-50., 10.)));
    let a = back.dict((12, 0)).unwrap();
    let r = a.get::<Rect>("Rect").unwrap();
    assert_eq!((r.x0, r.y1), (50., 150.));
    assert_eq!(a.get::<Dict<'_>>("AP").unwrap().get_ref("N").unwrap().obj_number, 17);
    // Taken out, its card and the answer to it go too, and the link stays.
    let back = after(&base, &put(&base, 0, |marks| drop(marks.remove(0))));
    let kinds: Vec<String> = back.pdf.pages()[0].raw().get::<Array<'_>>("Annots").unwrap().iter::<Dict<'_>>().map(|a| a.get::<Name<'_>>("Subtype").unwrap().as_str().to_string()).collect();
    assert_eq!(kinds, ["Stamp", "Link"]);
    // As it is seen, what the file does not draw is; as it is saved, nothing was asked.
    let how = How { dress: [0].into(), ..Default::default() };
    let seen = read([base.bytes(), &base.tail(&Edits::none(3), &NoFaces, &how).unwrap()].concat());
    assert!(seen.marks(0)[0].drawn);
}

#[test]
fn a_form_is_filled_in() {
    let base = read(file_of(&made(), false, ""));
    let fields = base.fields(2);
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[1].kind, FieldKind::Choice { all: vec![("a".into(), "Aachen".into()), ("b".into(), "Bern".into())], typed: false, listed: false });
    assert_eq!((fields[2].of, fields[3].of), ((16, 0), (16, 0)));
    let mut edits = Edits::none(3);
    edits.fields = Arc::new(BTreeMap::from([(fields[0].of, Filled::Words("Ada (the first)".into())), (fields[1].of, Filled::Words("b".into())), ((16, 0), Filled::On(Some("right".into())))]));
    let back = after(&base, &edits);
    let now = back.fields(2);
    assert_eq!(now.iter().map(|f| f.value.clone()).collect::<Vec<_>>(), [Filled::Words("Ada (the first)".into()), Filled::Words("b".into()), Filled::On(None), Filled::On(Some("right".into()))]);
    // What is seen of it is there too, and the form's second telling is gone.
    let look = back.dict((15, 0)).unwrap().get::<Dict<'_>>("AP").unwrap().get::<Stream<'_>>("N").unwrap();
    assert!(String::from_utf8_lossy(&look.decoded().unwrap()).contains("(Bern) Tj"));
    assert!(!back.dict((1, 0)).unwrap().get::<Dict<'_>>("AcroForm").unwrap().contains_key("XFA"));
}

fn sizes(base: &Base) -> Vec<(f32, f32, u8)> {
    (0..base.len()).map(|n| (base.pdf.pages()[n].render_dimensions(), base.paper(n).unwrap().1)).map(|((w, h), t)| (w, h, t)).collect()
}

#[test]
fn pages_are_turned_moved_taken_out_and_brought() {
    let base = read(file_of(&made(), false, ""));
    let mut parts = made();
    parts[1] = parts[1].replace("200 200", "300 100");
    let other = Arc::new(read(file_of(&parts, true, "")));
    // Turned alone, a page stays in its list.
    let mut edits = Edits::none(3);
    Arc::make_mut(&mut edits.leaves)[0].turn = 1;
    assert!(!base.anew(&edits));
    assert_eq!(sizes(&after(&base, &edits)), [(200., 200., 2), (200., 200., 0), (200., 200., 0)]);
    // The other way round, with a page of another file and a bare one between.
    let own = Edits::none(3).leaves;
    let leaf = |key, from| Leaf::new(key, from);
    let marks = Some(Arc::new(one_of_each()));
    edits.leaves = Arc::new(vec![own[2].clone(), Leaf { marks: marks.clone(), ..leaf(9, From::Other(other.clone(), 0)) }, Leaf { marks: marks.clone(), ..leaf(10, From::Blank(50., 60.)) }, own[1].clone(), own[0].clone()]);
    assert!(!base.anew(&edits));
    let back = after(&base, &edits);
    assert_eq!(sizes(&back), [(200., 200., 0), (100., 300., 1), (50., 60., 0), (200., 200., 0), (200., 200., 1)]);
    // Only the marks asked for are on the page brought, and its own link.
    assert_eq!((back.marks(1).len(), back.marks(2).len(), back.marks(4).len()), (one_of_each().len(), one_of_each().len(), 2));
    assert!(back.pdf.pages()[1].page_stream().is_some_and(|s| s.starts_with(b"BT")) && back.pdf.pages()[1].resources().fonts.contains_key("F"));
    // Brought as it is, it has its own.
    edits.leaves = Arc::new(own.iter().cloned().chain([leaf(9, From::Other(other, 0))]).collect());
    assert_eq!(after(&base, &edits).marks(3).len(), 2);
    // Taken out, a page is not in the file at all.
    edits.leaves = Arc::new(vec![own[2].clone(), own[1].clone()]);
    assert!(base.anew(&edits));
    let whole = base.whole(&edits, &NoFaces).unwrap();
    assert!(memchr::memmem::find(&whole, b"Custom").is_none());
    let back = read(whole);
    assert_eq!(sizes(&back), [(200., 200., 0), (200., 200., 0)]);
    assert_eq!(back.fields(0).len(), 4);
}

#[test]
fn a_page_is_cropped_and_let_out() {
    let base = read(file_of(&made(), false, ""));
    let mut edits = Edits::none(3);
    Arc::make_mut(&mut edits.leaves)[1].crop = Some([20., 30., 120., 90.]);
    let back = after(&base, &edits);
    assert_eq!((back.paper(1).unwrap().0, back.whole_paper(1)), ([20., 30., 120., 90.], [0., 0., 200., 200.]));
    assert_eq!(back.paper(0), base.paper(0));
}

/// What was drawn over is in no part of the file: not its words, not a link or a field there, not what that field held.
#[test]
fn what_is_drawn_over_is_gone() {
    let mut parts = made();
    parts[0] = parts[0].replace("/XFA(x)", "").replace("/AcroForm", "/StructTreeRoot 20 0 R/AcroForm");
    parts[12] = "<</Type/Page/Parent 2 0 R/Contents 7 0 R/Annots[14 0 R 15 0 R 18 0 R 19 0 R 21 0 R 22 0 R]>>".into();
    parts[13] = parts[13].replace("/T(name)", "/T(name)/V(hidden one)");
    parts.push("<</Type/StructTreeRoot/K<</S/P/Pg 13 0 R/ActualText(own words)>>>>".into());
    parts.push("<</Type/Annot/Subtype/Link/Rect[15 15 40 25]/A<</S/URI/URI(mailto:hidden)>>>>".into());
    parts.push("<</Type/Annot/Subtype/Link/Rect[150 150 190 190]/A<</S/URI/URI(https://stays)>>>>".into());
    let base = read(file_of(&parts, false, ""));
    let bare = "0.5 g 0 0 9 9 re f";
    let one = Arc::new(read(file_of(&["<</Type/Catalog/Pages 2 0 R>>".into(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R>>".into(), format!("<</Length {}>>stream\n{bare}\nendstream", bare.len())], false, "")));
    let mut edits = Edits::none(3);
    Arc::make_mut(&mut edits.leaves)[2].from = From::Redrawn(one, 2, Arc::new(vec![[0., 0., 120., 35.]]));
    assert!(base.anew(&edits));
    // Seen before it is saved, and saved.
    let seen = after(&base, &edits);
    let bytes = base.whole(&edits, &NoFaces).unwrap();
    let has = |what: &str| memchr::memmem::find(&bytes, what.as_bytes()).is_some();
    assert!(!has("hidden") && !has("ActualText") && has("https://stays") && has("0.5 g") && has("Aachen"));
    for back in [seen, read(bytes.clone())] {
        assert_eq!(back.len(), 3);
        assert_eq!(back.fields(2).iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["town", "way", "way"]);
        assert!(back.pdf.pages()[2].page_stream().unwrap().starts_with(bare.as_bytes()));
        assert_eq!(back.marks(0).len(), 2);
    }
}

/// A page saved by itself has nothing of the rest: no field of theirs, no heading.
#[test]
fn a_page_by_itself_leaves_the_rest_behind() {
    let mut parts = made();
    parts[0] = parts[0].replace("/XFA(x)", "").replace("/AcroForm", "/Outlines 20 0 R/AcroForm");
    parts[13] = parts[13].replace("/T(name)", "/T(name)/V(hidden one)");
    parts.push("<</Type/Outlines/First 21 0 R/Last 21 0 R/Count 1>>".into());
    parts.push("<</Title(hidden heading)/Parent 20 0 R/Dest[13 0 R/Fit]>>".into());
    let base = read(file_of(&parts, false, ""));
    let mut edits = Edits::none(3);
    Arc::make_mut(&mut edits.leaves).truncate(1);
    let has = |bytes: &[u8], what: &str| memchr::memmem::find(bytes, what.as_bytes()).is_some();
    let bytes = base.alone(&edits, &NoFaces).unwrap();
    assert!(!has(&bytes, "hidden") && !has(&bytes, "Aachen") && has(&bytes, "own words"));
    assert_eq!((read(bytes.clone()).len(), read(bytes).marks(0).len()), (1, 2));
    // Taken out of the file, a page takes its fields and the headings stay.
    let bytes = base.whole(&edits, &NoFaces).unwrap();
    assert!(has(&bytes, "hidden heading") && !has(&bytes, "hidden one"));
}

#[test]
fn a_page_of_a_picture_has_its_letters() {
    let shot = redrawn::Shot { paper: [10., 20., 110., 220.], turn: 1, size: (4, 2), rgb: [[9u8, 9, 9], [200, 9, 9]].concat().repeat(4), place: [100., 0., 0., 200., 10., 20.] };
    let letter = |text: &str, x: f64| redrawn::Stays { text: text.into(), place: [8., 0., 0., 12., x, 100.] };
    let base = read(redrawn::page(&shot, &[letter("a", 20.), letter("\u{4f60}", 28.), letter("a", 36.)]).unwrap());
    assert_eq!(base.paper(0), Some(([10., 20., 110., 220.], 1)));
    let drawn = base.pdf.pages()[0].page_stream().unwrap().to_vec();
    let drawn = String::from_utf8_lossy(&drawn);
    assert!(drawn.contains("100 0 0 200 10 20 cm") && drawn.matches("<0001> Tj").count() == 2 && drawn.matches("<0002> Tj").count() == 1);
}

#[test]
fn a_file_with_broken_tables_is_written_anew() {
    let mut bytes = b"something before it\n".to_vec();
    bytes.extend(file_of(&made(), false, ""));
    let base = read(bytes);
    let edits = put(&base, 0, |marks| marks.extend(one_of_each()));
    assert!(base.anew(&edits));
    let back = read(base.whole(&edits, &NoFaces).unwrap());
    assert!(back.end.is_some() && back.marks(0).len() == one_of_each().len() + 2 && back.len() == 3);
    // Seen meanwhile, it is written after.
    assert_eq!(after(&base, &edits).marks(0).len(), one_of_each().len() + 2);
}

/// Locked files of every kind, made with each kind's own rules by what is written here, and opened by the parser's.
#[test]
fn what_is_added_to_a_locked_file_is_locked_with_it() {
    let (plain, password) = (file_of(&made(), false, ""), "sekai");
    for (name, enc) in super::lock::tests::kinds(password) {
        let lock = &enc.1;
        let mut base = read(plain.clone());
        // The file written whole, with a lock put on it.
        base.lock = Some(lock.clone());
        base.crypt = Some(enc.0.clone());
        base.trailer.put("ID", super::val::Val::Arr(vec![super::val::Val::Str(b"0123456789abcdef".to_vec())]));
        let shut = base.whole(&Edits::none(3), &NoFaces).unwrap();
        assert!(memchr::memmem::find(&shut, b"own words").is_none());
        let open = |bytes: &[u8]| Base::read(Arc::new(Pdf::new_with_password(bytes.to_vec(), password).unwrap_or_else(|e| panic!("{name}: {e:?}"))), password).unwrap();
        assert!(Pdf::new(shut.clone()).is_err(), "{name}");
        let base = open(&shut);
        assert_eq!(base.marks(0)[0].words, "said", "{name}");
        let edits = put(&base, 0, |marks| marks.extend(one_of_each()));
        let tail = base.tail(&edits, &NoFaces, &How::default()).unwrap();
        let back = open(&[&shut[..], &tail].concat());
        assert_eq!(back.marks(0)[2].words, "said \u{4f60} 0", "{name}");
        assert_eq!(back.marks(0)[2..].iter().map(|m| m.kind).collect::<Vec<_>>(), one_of_each().iter().map(|m| m.kind).collect::<Vec<_>>());
        assert!(back.pdf.pages()[0].page_stream().is_some_and(|s| s.starts_with(b"BT")), "{name}");
        let look = back.dict((back.end.as_ref().unwrap().next - 1, 0)).unwrap();
        assert!(look.get::<Dict<'_>>("AP").is_some_and(|ap| ap.get::<Stream<'_>>("N").is_some_and(|s| s.decoded().is_ok())), "{name}");
    }
}

/// A loupe has the page's own drawing in it and the marks under it, is read back as it was made, shows what is there once it is carried, and never what was drawn over.
#[test]
fn a_loupe_shows_the_page_again() {
    let base = read(file_of(&made(), false, ""));
    let loupe = Mark { rect: [20., 120., 80., 180.], zoom: 3., wide: 1.5, ink: Some([0.5, 0.25, 1.]), ..Mark::new(90, Kind::Loupe) };
    let back = after(&base, &put(&base, 0, |m| m.push(loupe.clone())));
    let all = back.marks(0);
    let read = all.last().unwrap().clone();
    assert_eq!((read.kind, read.rect, read.zoom, read.wide, read.ink), (loupe.kind, loupe.rect, 3., 1.5, loupe.ink));
    let shows = |base: &Base, page: usize, n: usize| {
        let mark = base.pdf.pages()[page].raw().get::<Array<'_>>("Annots").unwrap().iter::<Dict<'_>>().nth(n).unwrap();
        let form = mark.get::<Dict<'_>>("AP").unwrap().get::<Stream<'_>>("N").unwrap();
        let of = form.dict().get::<Dict<'_>>("Resources").unwrap().get::<Dict<'_>>("XObject").unwrap();
        let paper = of.get::<Stream<'_>>("P").unwrap();
        assert!(paper.dict().get::<Dict<'_>>("Resources").is_some());
        (String::from_utf8(form.decoded().unwrap().to_vec()).unwrap(), String::from_utf8(paper.decoded().unwrap().to_vec()).unwrap(), of.keys().count())
    };
    let last = back.pdf.pages()[0].raw().get::<Array<'_>>("Annots").unwrap().iter::<Dict<'_>>().count() - 1;
    let (drawn, paper, things) = shows(&back, 0, last);
    // Larger about its own middle; the highlight before it is in it too.
    assert!(drawn.contains("3 0 0 3 -100 -300 cm") && paper.contains("own words") && things == 2, "{drawn}");
    let moved = after(&back, &put(&back, 0, |m| m.last_mut().unwrap().move_by(10., 0.)));
    assert!(shows(&moved, 0, last).0.contains("3 0 0 3 -120 -300 cm"));
    // Over nothing that is marked it has the page alone, and what two show is written once.
    let away = after(&back, &put(&back, 0, |m| { m.last_mut().unwrap().move_by(0., -110.); }));
    assert_eq!(shows(&away, 0, last).2, 1);
    let mut other = loupe.clone();
    (other.id, other.zoom) = (91, 2.);
    let two = put(&base, 0, |m| m.extend([loupe.clone(), other]));
    let one = base.tail(&put(&base, 0, |m| m.push(loupe.clone())), &NoFaces, &How::default()).unwrap();
    let both = base.tail(&two, &NoFaces, &How::default()).unwrap();
    let drawings = |b: &[u8]| memchr::memmem::find_iter(b, b"/Multiply").count();
    assert_eq!((drawings(&one), drawings(&both)), (1, 1));
    // The page drawn anew: the old words are nowhere in the file.
    let shot = redrawn::Shot { paper: [0., 0., 200., 200.], turn: 0, size: (1, 1), rgb: vec![9; 3], place: [200., 0., 0., 200., 0., 0.] };
    let new = Arc::new(self::read(redrawn::page(&shot, &[]).unwrap()));
    let mut edits = Edits::none(3);
    let leaf = &mut Arc::make_mut(&mut edits.leaves)[0];
    leaf.from = From::Redrawn(new, 0, Arc::new(vec![[0., 0., 5., 5.]]));
    leaf.marks = Some(Arc::new(back.marks(0)));
    let only = Edits { leaves: Arc::new(edits.leaves[..1].to_vec()), fields: Default::default() };
    let gone = self::read(back.whole(&only, &NoFaces).unwrap());
    let last = gone.pdf.pages()[0].raw().get::<Array<'_>>("Annots").unwrap().iter::<Dict<'_>>().count() - 1;
    assert!(!shows(&gone, 0, last).1.contains("own words"));
}

/// A lock made here opens with its password and its owner's, and with no other; what the rest may do is what was said; and one taken off is off.
#[test]
fn a_file_is_locked_and_let_out() {
    let base = read(file_of(&made(), false, ""));
    let open = |bytes: &[u8], password: &str| Pdf::new_with_password(bytes.to_vec(), password).ok().map(|pdf| Base::read(Arc::new(pdf), password).unwrap());
    let with = Protect { open: "\u{5f00} sesame".into(), owner: "owner".into(), print: false, copy: false, change: true };
    let shut = base.apart(&Edits::none(3), &NoFaces, Some(&with)).unwrap();
    assert!(!shut.windows(4).any(|w| w == b"said") && shut.windows(6).any(|w| w == b"/AESV3"));
    assert!(open(&shut, "").is_none() && open(&shut, "other").is_none());
    let user = open(&shut, "\u{5f00} sesame").unwrap();
    assert_eq!((user.may(), user.marks(0)[0].words.as_str()), (May { mark: true, fill: true, pages: true, print: false, copy: false }, "said"));
    let owner = open(&shut, "owner").unwrap();
    assert_eq!(owner.may(), May { mark: true, fill: true, pages: true, print: true, copy: true });
    // What is added to it is locked as the rest is.
    let tail = owner.tail(&put(&owner, 1, |m| m.push(one_of_each().remove(0))), &NoFaces, &How::default()).unwrap();
    assert_eq!(open(&[&shut[..], &tail].concat(), "owner").unwrap().marks(1).len(), 1);
    // Taken off, whole and of a page alone.
    let free = owner.apart(&Edits::none(3), &NoFaces, None).unwrap();
    assert!(!free.windows(8).any(|w| w == b"/Encrypt"));
    assert_eq!(read(free).marks(0)[0].words, "said");
    let mut one = Edits::none(3);
    Arc::make_mut(&mut one.leaves).truncate(1);
    assert_eq!(read(owner.apart(&one, &NoFaces, None).unwrap()).len(), 1);
    // With none to open it, anyone does; with none of its owner's nothing is forbidden.
    let held = open(&locked(base.bytes().to_vec(), &Protect { owner: "o".into(), change: false, ..Default::default() }).unwrap(), "").unwrap();
    assert_eq!(held.may(), May { mark: false, fill: false, pages: false, print: true, copy: true });
    let plain = open(&locked(base.bytes().to_vec(), &Protect { open: "p".into(), print: false, ..Default::default() }).unwrap(), "p").unwrap();
    assert!(plain.may().print && plain.locked());
}

#[test]
fn an_owner_says_what_may_be_done() {
    let may = |more: &str, parts: &[String]| read(file_of(parts, false, more)).may();
    assert_eq!(may("", &made()), May { mark: true, fill: true, pages: true, print: true, copy: true });
    // Certified: nothing but its form may change.
    let mut parts = made();
    parts[0] = parts[0].replace("/Pages 2 0 R", "/Pages 2 0 R/Perms<</DocMDP<</Type/Sig/Reference[<</TransformMethod/DocMDP/TransformParams<</P 2>>>>]>>>>");
    assert_eq!(may("", &parts), May { mark: false, fill: true, pages: false, print: true, copy: true });
}

/// Every kind of mark put on the first pages of the file named in `FILE_CORE_PDF`, its fields filled in, written to `FILE_CORE_PDF_TO`, for other readers to be asked what they see: `cargo test -p file-core marked_for_others -- --ignored`.
#[test]
#[ignore]
fn marked_for_others() {
    let (Some(from), Some(to)) = (std::env::var_os("FILE_CORE_PDF"), std::env::var_os("FILE_CORE_PDF_TO")) else { return };
    struct Song;
    impl Faces for Song {
        fn holding(&self, c: char, _: bool) -> Option<FaceFile> {
            ["/System/Library/Fonts/Hiragino Sans GB.ttc", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"].into_iter().find_map(|p| {
                let face = FaceFile { key: p.into(), data: Arc::new(std::fs::read(p).ok()?), index: 0 };
                face.has(c).then_some(face)
            })
        }
    }
    let password = std::env::var("FILE_CORE_PDF_PASSWORD").unwrap_or_default();
    let bytes = std::fs::read(from).unwrap();
    let began = std::time::Instant::now();
    let base = Base::read(Arc::new(Pdf::new_with_password(bytes, &password).unwrap_or_else(|_| panic!("it opens"))), &password).unwrap();
    println!("read {:?}, {:?}", began.elapsed(), base.may());
    let mut edits = Edits::none(base.len());
    for page in 0..base.len().min(3) {
        let (b, turn) = base.paper(page).unwrap();
        let at = |x: f64, y: f64| [b[0] + x, b[1] + y];
        let mut marks = base.marks(page);
        let mut put = |kind, change: &dyn Fn(&mut Mark)| {
            let mut m = Mark { ink: Some([0.88, 0.19, 0.19]), by: "Me".into(), when: now(), words: format!("{kind:?} \u{4f60}\u{597d}"), turn, ..Mark::new(1000 + marks.len() as u64, kind) };
            change(&mut m);
            m.bound();
            marks.push(m);
        };
        let quads = |y: f64| vec![[at(60., y + 14.), at(260., y + 14.), at(60., y), at(260., y)], [at(60., y - 2.), at(200., y - 2.), at(60., y - 16.), at(200., y - 16.)]];
        put(Kind::Highlight, &|m| (m.quads, m.ink) = (quads(400.), Some([1., 0.878, 0.4])));
        put(Kind::Underline, &|m| m.quads = quads(350.));
        put(Kind::Strike, &|m| m.quads = quads(300.));
        let boxed = |x: f64, y: f64, w: f64, h: f64| [b[0] + x, b[1] + y, b[0] + x + w, b[1] + y + h];
        put(Kind::Note, &|m| (m.rect, m.ink) = (boxed(20., 400., 20., 20.), Some([1., 0.878, 0.4])));
        put(Kind::Text, &|m| (m.rect, m.ink, m.words, m.face.size) = (boxed(60., 200., 180., 60.), None, "Typed here, caf\u{e9} \u{20ac}5, \u{4f60}\u{597d}\u{4e16}\u{754c}\u{3002} \u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} and more of it".into(), 13.));
        put(Kind::Ink, &|m| m.strokes = Arc::new(vec![(0..40).map(|n| at(60. + n as f64 * 4., 150. + (n as f64 / 4.).sin() * 20.)).collect()]));
        put(Kind::Line, &|m| m.strokes = Arc::new(vec![vec![at(260., 150.), at(320., 180.)]]));
        put(Kind::Line, &|m| (m.strokes, m.heads, m.wide) = (Arc::new(vec![vec![at(260., 120.), at(340., 150.)]]), (false, true), 3.));
        put(Kind::Box, &|m| (m.rect, m.fill, m.alpha) = (boxed(60., 60., 80., 40.), Some([0.7, 0.9, 1.]), 0.6));
        put(Kind::Oval, &|m| m.rect = boxed(160., 60., 80., 40.));
        put(Kind::Box, &|m| (m.rect, m.round, m.dash) = (boxed(360., 60., 80., 40.), 12., Dash::Dashed));
        put(Kind::Oval, &|m| (m.rect, m.dash, m.wide) = (boxed(360., 120., 80., 40.), Dash::Dotted, 3.));
        put(Kind::Polygon, &|m| m.strokes = Arc::new(vec![shapes::star(boxed(460., 60., 50., 50.))]));
        put(Kind::Polygon, &|m| (m.strokes, m.fill) = (Arc::new(vec![shapes::hexagon(boxed(460., 120., 50., 50.))]), Some([0.7, 0.9, 1.])));
        put(Kind::Polygon, &|m| m.strokes = Arc::new(vec![shapes::bubble(boxed(360., 200., 120., 50.), at(350., 180.))]));
        put(Kind::Sign, &|m| {
            let dots = |of: &dyn Fn(f64) -> [f64; 2]| (0..60).map(|n| n as f64 / 60.).map(|t| crate::signatures::Dot { at: of(t), when: t }).collect::<Vec<_>>();
            let ink = crate::signatures::drawn(&[dots(&|t| [360. + t * 120. + (t * 30.).cos() * 9., -(300. + (t * 30.).sin() * 18.)]), dots(&|t| [365. + t * 130., -276. - (t * 3.).sin() * 5.])]);
            (m.strokes, m.ink, m.words) = (Arc::new(ink.into_iter().map(|l| l.into_iter().map(|p| at(p[0], -p[1])).collect()).collect()), Some([0.05, 0.1, 0.45]), String::new());
        });
        Arc::make_mut(&mut edits.leaves)[page].marks = Some(Arc::new(marks));
        for f in base.fields(page) {
            let with = match &f.kind {
                FieldKind::Check(on) | FieldKind::Radio(on) => Filled::On(Some(on.clone())),
                FieldKind::Choice { all, .. } => Filled::Words(all.last().map(|a| a.0.clone()).unwrap_or_default()),
                FieldKind::Words { lines, .. } => Filled::Words(if *lines { "Several words\nin two lines \u{4e2d}\u{6587}".into() } else { "Ada Lovelace \u{738b}".into() }),
            };
            println!("{:?} {} {:?}", f.kind, f.name, with);
            Arc::make_mut(&mut edits.fields).insert(f.of, with);
        }
    }
    let began = std::time::Instant::now();
    let tail = base.tail(&edits, &Song, &How::default()).unwrap();
    println!("tail of {} bytes in {:?}", tail.len(), began.elapsed());
    std::fs::write(&to, [base.bytes(), &tail].concat()).unwrap();
    let mut out = std::path::PathBuf::from(&to);
    // The same with its pages the other way round, and with the first taken out.
    Arc::make_mut(&mut edits.leaves).reverse();
    out.set_extension("back.pdf");
    std::fs::write(&out, [base.bytes(), &base.tail(&edits, &Song, &How::default()).unwrap()].concat()).unwrap();
    if base.len() > 1 {
        Arc::make_mut(&mut edits.leaves).pop();
        out.set_extension("");
        out.set_extension("less.pdf");
        std::fs::write(&out, base.whole(&edits, &Song).unwrap()).unwrap();
    }
}

/// A file cut short, with bytes changed, or that leads round in circles, is read or refused, and never stops what reads it.
#[test]
fn a_strangers_file_stops_nothing() {
    let try_it = |bytes: Vec<u8>| {
        let Ok(Ok(pdf)) = std::panic::catch_unwind(|| Pdf::new(bytes)) else { return };
        let Ok(Ok(base)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Base::read(Arc::new(pdf), ""))) else { return };
        let mut edits = Edits::none(base.len());
        for page in 0..base.len().min(4) {
            let mut marks = base.marks(page);
            marks.iter_mut().for_each(|m| {
                m.move_by(3., 3.);
                m.fit([0., 0., 5., 5.]);
                m.words.push('x');
            });
            marks.extend(one_of_each());
            let fields = Arc::make_mut(&mut edits.fields);
            for f in base.fields(page) {
                fields.insert(f.of, if matches!(f.value, Filled::On(_)) { Filled::On(Some("left".into())) } else { Filled::Words("words\nin it".into()) });
            }
            Arc::make_mut(&mut edits.leaves)[page].marks = Some(Arc::new(marks));
        }
        let _ = base.tail(&edits, &NoFaces, &How::default());
        Arc::make_mut(&mut edits.leaves).reverse();
        let _ = base.tail(&edits, &NoFaces, &How::default());
        let _ = base.whole(&edits, &NoFaces);
    };
    let whole = [file_of(&made(), false, ""), file_of(&made(), true, "")];
    for bytes in &whole {
        for cut in (0..bytes.len()).step_by(61) {
            try_it(bytes[..cut].to_vec());
        }
        // The same changes at every run.
        let mut seed = 7u64;
        for _ in 0..1500 {
            let mut bad = bytes.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let at = (seed >> 33) as usize % bad.len();
                bad[at] = b"0123456789 /[]<>()R\0\xff-."[(seed >> 20) as usize % 23];
            }
            try_it(bad);
        }
    }
    let odd = |ix: usize, with: &str| {
        let mut parts = made();
        parts[ix] = with.into();
        file_of(&parts, false, "")
    };
    try_it(odd(8, "<</Type/Annot/Subtype/Ink/Rect[nan 0 1e99 -1]/InkList[[1][1 2 3][]]/Parent 9 0 R/Popup 9 0 R/IRT 9 0 R>>"));
    try_it(odd(8, "<</Type/Annot/Subtype/FreeText/Rect[0 0 0 0]/DA(/F 1e30 Tf 5 5 5 rg)/Contents(x)>>"));
    try_it(odd(8, "<</Type/Annot/Subtype/Line/Rect[0 0 9 9]/L[0 0]>>"));
    try_it(odd(8, &format!("<</Type/Annot/Subtype/FreeText/Rect[0 0 1 9]/Contents({})>>", "long ".repeat(50_000))));
    try_it(odd(7, "[8 0 R 8 0 R 9 0 R 9 0 R 4 0 R 2 0 R null 99 0 R]"));
    try_it(odd(2, "<</Type/Pages/Parent 3 0 R/Kids[3 0 R 2 0 R 4 0 R 4 0 R<</Type/Page>>]/Count 2>>"));
    try_it(odd(15, "<</FT/Btn/T(way)/Parent 16 0 R/Kids[16 0 R 18 0 R]>>"));
    try_it(odd(13, "<</Type/Annot/Subtype/Widget/FT/Tx/Ff 16777216/MaxLen 2000000000/T(name)/Rect[10 10 10 10]/DA(/Helv -5 Tf)>>"));
    try_it(odd(8, &format!("{}1{}", "[".repeat(3000), "]".repeat(3000))));
    try_it(file_of(&made(), false, "/Size 2147483647/Prev 9/XRefStm 9"));
    try_it(file_of(&made(), false, "/Encrypt 9 0 R"));
}
