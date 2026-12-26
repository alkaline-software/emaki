//! Cover pages: what a report begins with, drawn small in a card and put before the document as Word's gallery of them does. Each is grounds and boxes of words set by the page, in the colors of the document's theme, held in Word's own control for one (`w:docPartGallery` "Cover Pages"), so Word's Remove Current Cover Page finds it, and ours finds Word's.

use wordcraft_doc::connector::ShapeExtra;
use wordcraft_doc::control::{ContentControl, ControlKind};
use wordcraft_doc::para::{Anchor, Float, ShapeKind, Wrap};
use wordcraft_doc::props::{Align, Rgb, TextColor, VAlign};
use wordcraft_doc::{para_block, CharProps, Document, InlineObject, Paragraph, PartKind, StoryRef};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Selection, Session};

use super::*;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Look, Row};

/// Word's name for the gallery, in every language's file.
const GALLERY: &str = "Cover Pages";

/// A color of the page: the text's, the paper's, or an accent of the theme, as it is, darker or paler.
#[derive(Clone, Copy)]
pub(super) enum Ink {
    Text,
    Paper,
    Gray,
    Accent(usize),
    Deep(usize),
    Pale(usize),
}

/// What a box of words says.
#[derive(Clone, Copy, PartialEq)]
enum Says {
    Title,
    Subtitle,
    Author,
    Date,
}

/// A part of a design, its place in hundredths of the page.
#[derive(Clone, Copy)]
enum Part {
    Ground([f32; 4], Ink, Option<&'static str>),
    Frame([f32; 4], Ink, f32),
    Words([f32; 4], Says, f32, Ink, Align, VAlign, bool),
}

use Align::{Center, Left, Right};
use Ink::*;
use Part::*;
use Says::*;
use VAlign::{Bottom, Center as Middle, Top};

const DESIGNS: [&[Part]; 12] = [
    // Words alone, with a line under the title.
    &[Words([12., 30., 76., 16.], Title, 40., Accent(1), Left, Bottom, false), Ground([13., 47., 30., 0.35], Accent(1), None), Words([12., 49., 76., 8.], Subtitle, 18., Gray, Left, Top, false), Words([12., 84., 50., 4.], Author, 13., Text, Left, Bottom, true), Words([12., 88., 50., 4.], Date, 12., Gray, Left, Top, false)],
    // A band across the middle.
    &[Ground([0., 32., 100., 26.], Accent(1), None), Words([10., 34., 80., 14.], Title, 38., Paper, Center, Bottom, false), Words([10., 49., 80., 7.], Subtitle, 16., Paper, Center, Top, false), Words([25., 84., 50., 4.], Author, 13., Text, Center, Bottom, true), Words([25., 88., 50., 4.], Date, 12., Gray, Center, Top, false)],
    // A column down the left.
    &[Ground([0., 0., 30., 100.], Accent(1), None), Ground([30., 0., 1.4, 100.], Deep(1), None), Words([36., 22., 56., 26.], Title, 40., Text, Left, Bottom, false), Words([36., 50., 56., 10.], Subtitle, 17., Gray, Left, Top, false), Words([3., 84., 24., 5.], Author, 13., Paper, Left, Bottom, true), Words([3., 89., 24., 4.], Date, 12., Paper, Left, Top, false)],
    // The whole page a dark ground.
    &[Ground([0., 0., 100., 100.], Deep(1), None), Ground([12., 52., 16., 0.6], Accent(2), None), Words([10., 26., 80., 25.], Title, 46., Paper, Left, Bottom, false), Words([10., 54., 80., 9.], Subtitle, 18., Pale(1), Left, Top, false), Words([10., 86., 50., 4.], Author, 13., Paper, Left, Bottom, true), Words([60., 86., 30., 4.], Date, 12., Paper, Right, Bottom, false)],
    // A frame round the page.
    &[Frame([5., 4., 90., 92.], Accent(1), 1.5), Frame([6.5, 5.2, 87., 89.6], Accent(1), 0.5), Words([14., 34., 72., 16.], Title, 38., Accent(1), Center, Bottom, false), Ground([42., 51.5, 16., 0.3], Accent(1), None), Words([14., 53., 72., 8.], Subtitle, 16., Gray, Center, Top, false), Words([14., 80., 72., 4.], Author, 13., Text, Center, Bottom, true), Words([14., 84., 72., 4.], Date, 12., Gray, Center, Top, false)],
    // A ground over the top two thirds.
    &[Ground([0., 0., 100., 62.], Accent(1), None), Ground([0., 62., 100., 1.2], Accent(2), None), Words([10., 34., 80., 24.], Title, 44., Paper, Left, Bottom, false), Words([10., 66., 80., 10.], Subtitle, 18., Text, Left, Top, false), Words([10., 88., 50., 4.], Author, 13., Gray, Left, Bottom, true), Words([60., 88., 30., 4.], Date, 12., Gray, Right, Bottom, false)],
    // Stripes at the foot.
    &[Words([10., 14., 80., 20.], Title, 42., Text, Left, Bottom, false), Words([10., 35., 80., 9.], Subtitle, 17., Accent(1), Left, Top, false), Ground([0., 72., 100., 7.], Pale(1), None), Ground([0., 79., 100., 9.], Accent(1), None), Ground([0., 88., 100., 12.], Deep(1), None), Words([10., 90., 50., 6.], Author, 13., Paper, Left, Middle, true), Words([60., 90., 30., 6.], Date, 12., Paper, Right, Middle, false)],
    // A corner cut from the top.
    &[Ground([45., 0., 55., 42.], Accent(1), Some("flowChartDelay")), Ground([72., 0., 28., 20.], Deep(1), Some("rect")), Words([10., 50., 80., 16.], Title, 42., Text, Left, Bottom, false), Words([10., 67., 80., 9.], Subtitle, 17., Gray, Left, Top, false), Words([10., 88., 50., 4.], Author, 13., Accent(1), Left, Bottom, true), Words([60., 88., 30., 4.], Date, 12., Gray, Right, Bottom, false)],
    // Two slopes over each other.
    &[Ground([0., 60., 100., 40.], Pale(1), Some("rtTriangle")), Ground([0., 72., 100., 28.], Accent(1), Some("rtTriangle")), Words([10., 16., 80., 20.], Title, 44., Accent(1), Left, Bottom, false), Words([10., 37., 80., 9.], Subtitle, 18., Gray, Left, Top, false), Words([5., 91., 50., 5.], Author, 13., Paper, Left, Middle, true), Words([60., 91., 32., 5.], Date, 12., Text, Right, Middle, false)],
    // A box of words on a pale ground.
    &[Ground([0., 0., 100., 100.], Pale(1), None), Ground([14., 24., 72., 42.], Paper, None), Ground([14., 24., 72., 1.2], Accent(1), None), Words([19., 29., 62., 18.], Title, 36., Text, Center, Bottom, false), Words([19., 49., 62., 12.], Subtitle, 16., Gray, Center, Top, false), Words([14., 84., 36., 5.], Author, 13., Text, Left, Middle, true), Words([50., 84., 36., 5.], Date, 12., Text, Right, Middle, false)],
    // Squares of the accents.
    &[Ground([8., 8., 18., 14.], Accent(1), None), Ground([28., 8., 18., 14.], Accent(2), None), Ground([8., 23.5, 18., 14.], Accent(4), None), Ground([28., 23.5, 18., 14.], Pale(1), None), Words([7., 44., 84., 18.], Title, 44., Text, Left, Bottom, false), Words([7., 63., 84., 9.], Subtitle, 17., Gray, Left, Top, false), Words([7., 88., 50., 4.], Author, 13., Text, Left, Bottom, true), Words([61., 88., 32., 4.], Date, 12., Gray, Right, Bottom, false)],
    // A line down the side.
    &[Ground([12., 12., 0.8, 76.], Accent(1), None), Words([16., 12., 74., 8.], Date, 14., Accent(1), Left, Top, false), Words([16., 34., 74., 20.], Title, 46., Text, Left, Bottom, false), Words([16., 55., 74., 9.], Subtitle, 18., Gray, Left, Top, false), Words([16., 82., 74., 6.], Author, 14., Text, Left, Bottom, true)],
];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.coverPage", "Cover Page", "Insert › Pages", |s, v| {
            let words = [("title", "Title"), ("subtitle", "Subtitle"), ("author", ""), ("date", "")].map(|(k, or)| p::str(v, k).unwrap_or(or).to_string());
            // One takes the other's place, as in Word.
            remove(s);
            put(&mut s.doc, p::u64(v, "design").unwrap_or(0) as usize, &words);
            s.touch();
            s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
            Ok(json!({}))
        })
        .params(r#"{"design"?: 0-11, "title"?, "subtitle"?, "author"?, "date"?}"#),
        CommandSpec::new("insert.removeCover", "Remove Current Cover Page", "Insert › Pages", |s, _| -> CmdResult {
            if !remove(s) {
                return Err(CmdError::Disabled("there is no cover page".into()));
            }
            s.touch();
            s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
            Ok(json!({}))
        }),
    ]
}

/// The blocks of the cover page: Word's own control round them.
fn cover(doc: &Document) -> Option<std::ops::RangeInclusive<usize>> {
    let one = doc.control_ranges(StoryRef::Body).into_iter().find(|r| matches!(&r.control.kind, ControlKind::Gallery { gallery, list: false, .. } if gallery == GALLERY))?;
    let at = |pos: &Pos| pos.path.0.first().map_or(0, |b| *b as usize);
    let (from, to) = (at(&one.start), at(&one.end));
    (from <= to && to < doc.body.len()).then_some(from..=to)
}

fn remove(s: &mut Session) -> bool {
    let Some(range) = cover(&s.doc) else { return false };
    s.doc.body.drain(range);
    s.doc.ensure_nonempty();
    true
}

/// What each of them is in this document.
pub(super) fn inks(doc: &Document) -> impl Fn(Ink) -> Rgb + use<> {
    let theme = doc.settings.theme_colors.clone();
    let of = move |at: usize, or: Rgb| theme.get(at).copied().unwrap_or(or);
    let (text, paper) = (of(0, Rgb::BLACK), of(1, Rgb::WHITE));
    let mix = |c: Rgb, to: Rgb, by: f32| { let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * by).round() as u8; Rgb(m(c.0, to.0), m(c.1, to.1), m(c.2, to.2)) };
    let accent = move |n: usize| of(3 + n, Rgb(0x15, 0x60, 0x82));
    move |i| match i {
        Text => text,
        Paper => paper,
        Gray => mix(text, paper, 0.4),
        Accent(n) => accent(n),
        Deep(n) => mix(accent(n), Rgb::BLACK, 0.45),
        Pale(n) => mix(accent(n), Rgb::WHITE, 0.8),
    }
}

fn put(doc: &mut Document, design: usize, words: &[String; 4]) {
    let ink = inks(doc);
    let first = doc.sections().first().map_or_else(|| doc.last_section.clone(), |(_, s)| (*s).clone());
    let (pw, ph) = (first.page_w, first.page_h);
    let place = |[x, y, ..]: [f32; 4], wrap: Wrap, z: i64| Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Page, x: x * pw / 100., y: y * ph / 100., z, ..Default::default() };
    let mut para = Paragraph::new().styled("NoSpacing");
    let mut put = |o: InlineObject| drop(para.insert_object(para.len(), o, &Default::default()));
    put(InlineObject::ControlStart { control: Box::new(ContentControl::new(ControlKind::Gallery { list: false, gallery: GALLERY.into(), category: String::new(), unique: true })) });
    for (i, part) in DESIGNS[design.min(DESIGNS.len() - 1)].iter().enumerate() {
        let z = 251_600_000 + i as i64 * 1024;
        match *part {
            Ground(r, c, name) => {
                let (kind, preset) = name.map_or((ShapeKind::Rectangle, None), |n| { let (kind, same) = wordcraft_docx::nearest_kind(n); (kind, (!same).then(|| wordcraft_doc::drawn::Preset::new(n))) });
                put(InlineObject::Shape { kind, w: r[2] * pw / 100., h: r[3] * ph / 100., fill: Some(ink(c)), stroke: None, stroke_width: 0., float: place(r, Wrap::BehindText, z), story: None, freeform: None, effects: Default::default(), extra: ShapeExtra { preset, ..Default::default() } });
            }
            Frame(r, c, wide) => put(InlineObject::Shape { kind: ShapeKind::Rectangle, w: r[2] * pw / 100., h: r[3] * ph / 100., fill: None, stroke: Some(ink(c)), stroke_width: wide, float: place(r, Wrap::BehindText, z), story: None, freeform: None, effects: Default::default(), extra: Default::default() }),
            Words(r, says, size, c, align, anchor, bold) => {
                let said = &words[says as usize];
                if said.is_empty() {
                    continue;
                }
                let chars = CharProps { size: Some(size * (pw / 612.).clamp(0.6, 1.4)), color: Some(TextColor::Rgb(ink(c))), bold: bold.then_some(true), ..Default::default() };
                let mut p = Paragraph::with_text(said, chars).styled("NoSpacing");
                p.props.align = Some(align);
                let story = doc.add_part(PartKind::TextBox, vec![para_block(p)]);
                if let Some(part) = doc.parts.get_mut(&story) {
                    part.body.anchor = anchor;
                }
                put(InlineObject::Shape { kind: ShapeKind::TextBox, w: r[2] * pw / 100., h: r[3] * ph / 100., fill: None, stroke: None, stroke_width: 0., float: place(r, Wrap::InFrontOfText, z), story: Some(story), freeform: None, effects: Default::default(), extra: Default::default() });
            }
        }
    }
    let mut end = Paragraph::with_text("\u{000C}", Default::default()).styled("NoSpacing");
    let _ = end.insert_object(end.len(), InlineObject::ControlEnd, &Default::default());
    doc.body.splice(0..0, [para_block(para), para_block(end)]);
}

impl WordPane {
    pub(super) fn drop_covers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.cover_words();
        let first = self.session.doc.sections().first().map_or((612., 792.), |(_, s)| (s.page_w, s.page_h));
        let ground = Document { styles: self.session.doc.styles.clone(), settings: self.session.doc.settings.clone(), last_section: self.session.doc.sections().first().map_or_else(|| self.session.doc.last_section.clone(), |(_, s)| (*s).clone()), ..Document::new() };
        let colors = self.session.doc.settings.theme_colors.iter().map(|c| c.hex()).collect::<String>();
        let keys: Vec<String> = (0..DESIGNS.len()).map(|i| format!("cover-{i}-{}x{}-{colors}-{}", first.0, first.1, words.join("|"))).collect();
        let size = (84., 84. * first.1 / first.0.max(1.));
        self.littles(keys.clone(), size, window, |i| {
            let mut doc = ground.clone();
            put(&mut doc, i, &words);
            Some(doc)
        });
        let cells = keys.iter().enumerate().map(|(i, key)| PickCell { key: i.to_string().into(), words: format!("{} {}", t("Cover Page"), i + 1).into(), face: Look::Picture(self.little_there(key)) }).collect();
        let more = if cover(&self.session.doc).is_some() { vec![Row::new("gone", t("Remove Current Cover Page"))] } else { Vec::new() };
        self.drop("word-cover", Card::Cells(Cells { cells, across: side_by_side(4, size.0 + 8., window), size: (size.0 + 8., size.1 + 8.), named: false, chosen: None, more }), window, cx);
    }

    pub(super) fn cover_words(&self) -> [String; 4] {
        let core = &self.session.doc.core;
        let or = |said: &str, else_: &'static str| if said.trim().is_empty() { t(else_).to_string() } else { said.trim().to_string() };
        let author = if core.creator.trim().is_empty() { self.session.author.clone() } else { core.creator.clone() };
        [or(&core.title, phrase("Title")), or(&core.subject, phrase("Subtitle")), author, today()]
    }

    /// The design chosen, or the cover taken off.
    pub(super) fn covered(&self, key: &str) -> (&'static str, Value) {
        if key == "gone" {
            return ("insert.removeCover", json!({}));
        }
        let [title, subtitle, author, date] = self.cover_words();
        ("insert.coverPage", json!({"design": key.parse::<usize>().unwrap_or(0), "title": title, "subtitle": subtitle, "author": author, "date": date}))
    }
}

/// Today as a date is written in the language of the window.
fn today() -> String {
    let how = match crate::i18n::lang() {
        "zh-Hans" | "zh-Hant" | "ja" => "yyyy年M月d日",
        "ko" => "yyyy. M. d.",
        "de" => "d.M.yyyy",
        "fr" | "es" => "d/M/yyyy",
        _ => "MMMM d, yyyy",
    };
    wordcraft_engine::cmd::insert::format_date(how)
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use super::cover;
    use serde_json::json;

    /// Each is a page of its own before the document, is in the file as Word's own control has it, and goes whole.
    #[test]
    fn every_cover_goes_in_and_out() {
        for design in 0..super::DESIGNS.len() {
            let mut s = own::session(wordcraft_doc::Document::from_text("The first words."));
            s.run("insert.coverPage", &json!({"design": design, "title": "Kilns", "subtitle": "How they are fired", "author": "Ada", "date": "May 5"})).unwrap();
            let bytes = wordcraft_docx::write(&s.doc).unwrap();
            crate::office_faces::leave(&format!("cover {design}"), "docx", &bytes);
            let xml = { use std::io::Read as _; let mut t = String::new(); zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut t).unwrap(); t };
            assert!(xml.contains("<w:body><w:sdt><w:sdtPr>") && xml.contains("<w:docPartGallery w:val=\"Cover Pages\"/>"), "{design}");
            let mut again = own::session(wordcraft_docx::read(&bytes).unwrap());
            assert_eq!((cover(&again.doc), again.layout().pages.len()), (Some(0..=1), 2), "{design}");
            again.run("insert.coverPage", &json!({"design": 0, "title": "Other"})).unwrap();
            assert_eq!(again.layout().pages.len(), 2);
            again.run("insert.removeCover", &json!({})).unwrap();
            assert_eq!(again.doc.plain_text(wordcraft_doc::StoryRef::Body).trim(), "The first words.");
        }
    }
}
