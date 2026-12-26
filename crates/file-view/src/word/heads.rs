//! Headers and footers ready to take, drawn small in a card: the document's title, who wrote it, the day and the page's number, set along the line by its tabs, with a rule or a band in the theme's colors. Each is held in Word's own control for one (`w:docPartGallery` "Headers" and "Footers") and takes the place of what the header had; a watermark lives in the header too and stays.

use wordcraft_doc::control::{ContentControl, ControlKind};
use wordcraft_doc::para::{Anchor, Float, ShapeKind, Wrap};
use wordcraft_doc::props::{Border, BorderStyle, Borders, TabAlign, TabStop, TextColor};
use wordcraft_doc::{para_block, Blocks, CharProps, Document, InlineObject, Paragraph, PartKind, StoryRef};
use wordcraft_engine::{p, CmdError, CommandSpec, Selection};

use super::covers::{inks, Ink};
use super::*;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Look, Row};

/// A thing the line says.
#[derive(Clone, Copy, PartialEq)]
enum Says {
    Title,
    Author,
    Date,
    Page,
    /// The page, and of how many.
    Of,
}

use Ink::*;
use Says::*;

/// One of them: what stands at the left, in the middle and at the right, and what is drawn round it.
struct Design {
    at: [&'static [Says]; 3],
    ink: Ink,
    bold: bool,
    /// A rule between it and the text.
    rule: Option<(Ink, BorderStyle, f32)>,
    /// A band along the page's edge, how tall in points; at over 30 the words are on it.
    band: Option<(Ink, f32)>,
    /// The number on a ground of its own.
    chip: Option<Ink>,
}

const PLAIN: Design = Design { at: [&[], &[], &[]], ink: Gray, bold: false, rule: None, band: None, chip: None };

const DESIGNS: [Design; 10] = [
    Design { at: [&[Title], &[], &[Date]], ..PLAIN },
    Design { at: [&[Author], &[], &[Page]], ..PLAIN },
    Design { at: [&[], &[Of], &[]], ..PLAIN },
    Design { at: [&[Title], &[], &[Page]], ink: Text, rule: Some((Accent(1), BorderStyle::Single, 1.)), ..PLAIN },
    Design { at: [&[Author], &[Title], &[Date]], rule: Some((Gray, BorderStyle::Single, 0.5)), ..PLAIN },
    Design { at: [&[], &[Title], &[]], ink: Text, rule: Some((Text, BorderStyle::Double, 0.75)), ..PLAIN },
    Design { at: [&[Title], &[], &[Of]], ink: Accent(1), bold: true, band: Some((Accent(1), 9.)), ..PLAIN },
    Design { at: [&[Title], &[], &[Page]], ink: Paper, bold: true, band: Some((Accent(1), 62.)), ..PLAIN },
    Design { at: [&[Title], &[Date], &[Author]], ink: Text, band: Some((Pale(1), 62.)), ..PLAIN },
    Design { at: [&[Title, Author], &[], &[Page]], ink: Text, rule: Some((Accent(1), BorderStyle::Single, 2.25)), chip: Some(Accent(1)), ..PLAIN },
];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("insert.headerDesign", "Header", "Insert › Header & Footer", |s, v| {
        let StoryRef::Part(id) = s.sel.focus.story else { return Err(CmdError::Disabled("the caret is in no header".into())) };
        let kind = s.doc.parts.get(&id).map(|p| p.kind).filter(|k| matches!(k, PartKind::Header | PartKind::Footer)).ok_or_else(|| CmdError::Disabled("the caret is in no header".into()))?;
        let words = ["title", "author", "date"].map(|k| p::str(v, k).unwrap_or("").to_string());
        let design = p::u64(v, "design").unwrap_or(0) as usize;
        // The section whose header it is: how wide its text is.
        let of = |set: &wordcraft_doc::section::HeaderSet| [set.default, set.first, set.even].contains(&Some(id));
        let section = s.doc.sections().iter().find(|(_, x)| of(&x.headers) || of(&x.footers)).map_or_else(|| s.doc.last_section.clone(), |(_, x)| (*x).clone());
        let mut blocks = made(&s.doc, &section, kind == PartKind::Header, design, &words);
        keep_watermark(s.doc.parts.get(&id).map(|p| p.blocks.as_slice()).unwrap_or(&[]), &mut blocks);
        if let Some(part) = s.doc.parts.get_mut(&id) {
            part.blocks = blocks;
        }
        s.touch();
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Part(id)));
        Ok(json!({}))
    })
    .params(r#"{"design"?: 0-9, "title"?, "author"?, "date"?}"#)]
}

/// The watermarks of what the header had, in what it has now.
fn keep_watermark(had: &[Arc<wordcraft_doc::Block>], blocks: &mut Blocks) {
    let kept: Vec<InlineObject> = had.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter().filter(|o| o.is_watermark()).cloned()).collect();
    if let Some(wordcraft_doc::Block::Para(p)) = blocks.last_mut().map(Arc::make_mut) {
        for o in kept {
            let _ = p.insert_object(p.len(), o, &Default::default());
        }
    }
}

fn made(doc: &Document, section: &wordcraft_doc::section::SectionProps, header: bool, design: usize, words: &[String; 3]) -> Blocks {
    let d = &DESIGNS[design.min(DESIGNS.len() - 1)];
    let ink = inks(doc);
    let wide = section.text_width();
    let mut para = Paragraph::new().styled(if header { "Header" } else { "Footer" });
    // The style has stops of its own, for a page of another width.
    let stop = |pos: f32, align: TabAlign| TabStop { pos, align, leader: Default::default() };
    let own = [stop(wide / 2., TabAlign::Center), stop(wide, TabAlign::Right)];
    let theirs = [234., 468.].into_iter().filter(|at| own.iter().all(|t| (t.pos - at).abs() > 0.5)).map(|at| stop(at, TabAlign::Clear));
    para.props.tabs = Some(theirs.chain(own).collect());
    if let Some((c, style, width)) = d.rule {
        let line = Some(Border { style, width, color: Some(ink(c)), space: 4. });
        para.props.borders = Some(if header { Borders { bottom: line, ..Default::default() } } else { Borders { top: line, ..Default::default() } });
    }
    let chars = CharProps { color: Some(TextColor::Rgb(ink(d.ink))), bold: d.bold.then_some(true), ..Default::default() };
    let gallery = if header { "Headers" } else { "Footers" };
    let mut put = |o: InlineObject, c: &CharProps| drop(para.insert_object(para.len(), o, c));
    put(InlineObject::ControlStart { control: Box::new(ContentControl::new(ControlKind::Gallery { list: false, gallery: gallery.into(), category: String::new(), unique: true })) }, &chars);
    if let Some((c, tall)) = d.band {
        let float = Float { wrap: Wrap::BehindText, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 0., y: if header { 0. } else { section.page_h - tall }, z: 251_500_000, ..Default::default() };
        put(InlineObject::Shape { kind: ShapeKind::Rectangle, w: section.page_w, h: tall, fill: Some(ink(c)), stroke: None, stroke_width: 0., float, story: None, freeform: None, effects: Default::default(), extra: Default::default() }, &chars);
    }
    let last = d.at.iter().rposition(|at| !at.is_empty()).unwrap_or(0);
    for (i, at) in d.at.iter().enumerate().take(last + 1) {
        if i > 0 {
            let _ = para.insert_text(para.len(), "\t", &chars);
        }
        let mut said = 0;
        for says in *at {
            let field = |instr: &str| InlineObject::Field { instr: format!(" {instr} "), result: "1".into(), locked: false, code: false };
            let text = match says {
                Title => words[0].as_str(),
                Author => words[1].as_str(),
                Date => words[2].as_str(),
                Page | Of => {
                    let chars = match d.chip { Some(c) => CharProps { color: Some(TextColor::Rgb(ink(Paper))), bold: Some(true), shading: Some(ink(c)), ..chars.clone() }, None => chars.clone() };
                    if d.chip.is_some() {
                        let _ = para.insert_text(para.len(), "\u{a0}\u{a0}", &chars);
                    }
                    let _ = para.insert_object(para.len(), field("PAGE"), &chars);
                    if *says == Of {
                        let _ = para.insert_text(para.len(), " / ", &chars);
                        let _ = para.insert_object(para.len(), field("NUMPAGES"), &chars);
                    }
                    if d.chip.is_some() {
                        let _ = para.insert_text(para.len(), "\u{a0}\u{a0}", &chars);
                    }
                    continue;
                }
            };
            if text.is_empty() {
                continue;
            }
            if said > 0 {
                let _ = para.insert_text(para.len(), " · ", &chars);
            }
            let _ = para.insert_text(para.len(), text, &chars);
            said += 1;
        }
    }
    let _ = para.insert_object(para.len(), InlineObject::ControlEnd, &Default::default());
    vec![para_block(para)]
}

impl WordPane {
    pub(super) fn drop_heads(&mut self, header: bool, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.head_words();
        // A page narrower than the document's, and no taller than its header: the words can be read.
        let (page_w, page_h) = (330., 66.);
        let mut section = self.session.doc.last_section.clone();
        (section.page_w, section.page_h, section.margin_left, section.margin_right, section.margin_top, section.margin_bottom, section.header, section.footer) = (page_w, page_h, 24., 24., 33., 32., 25., 25.);
        (section.headers, section.footers, section.title_page) = (Default::default(), Default::default(), false);
        let mut settings = self.session.doc.settings.clone();
        settings.even_odd_headers = false;
        let ground = Document { styles: self.session.doc.styles.clone(), settings, last_section: section.clone(), ..Document::new() };
        let colors = self.session.doc.settings.theme_colors.iter().map(|c| c.hex()).collect::<String>();
        // Two beside each other in whatever window there is.
        let wide = ((f32::from(window.viewport_size().width) - 64.) / 2.).clamp(120., 240.).round();
        let size = (wide, (wide * page_h / page_w).round());
        let keys: Vec<String> = (0..DESIGNS.len()).map(|i| format!("head-{header}-{i}-{wide}-{colors}-{}", words.join("|"))).collect();
        self.littles(keys.clone(), size, window, |i| {
            let mut doc = ground.clone();
            let part = doc.add_part(if header { PartKind::Header } else { PartKind::Footer }, made(&ground, &section, header, i, &words));
            *(if header { &mut doc.last_section.headers.default } else { &mut doc.last_section.footers.default }) = Some(part);
            Some(doc)
        });
        let name = t(if header { "Header" } else { "Footer" });
        let cells = keys.iter().enumerate().map(|(i, key)| PickCell { key: i.to_string().into(), words: format!("{name} {}", i + 1).into(), face: Look::Picture(self.little_there(key)) }).collect();
        let more = vec![Row::new("gone", t(if header { "Remove Header" } else { "Remove Footer" }))];
        self.drop(if header { "word-header-kinds" } else { "word-footer-kinds" }, Card::Cells(Cells { cells, across: 2, size: (size.0 + 8., size.1 + 8.), named: false, chosen: None, more }), window, cx);
    }

    fn head_words(&self) -> [String; 3] {
        let [title, _, author, date] = self.cover_words();
        [title, author, date]
    }

    /// The one chosen, in the header of the page the caret is on, which is open then.
    pub(super) fn headed(&mut self, header: bool, key: &str, cx: &mut Context<Self>) -> Option<(&'static str, Value)> {
        if key == "gone" {
            return Some((if header { "insert.removeHeader" } else { "insert.removeFooter" }, json!({})));
        }
        self.act(if header { "insert.editHeader" } else { "insert.editFooter" }, json!({}), cx);
        let [title, author, date] = self.head_words();
        Some(("insert.headerDesign", json!({"design": key.parse::<usize>().unwrap_or(0), "title": title, "author": author, "date": date})))
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::{Document, StoryRef};

    /// Each is in the file as Word's own control has it, shows the page's number, takes the last one's place, and leaves a watermark where it is.
    #[test]
    fn every_header_takes_the_last_ones_place() {
        for (n, header) in (0..super::DESIGNS.len()).flat_map(|n| [(n, true), (n, false)]) {
            let mut s = own::session(Document::from_text("The first words."));
            s.run("design.watermark", &json!({"text": "DRAFT"})).unwrap();
            s.run(if header { "insert.editHeader" } else { "insert.editFooter" }, &json!({})).unwrap();
            let marked = |s: &wordcraft_engine::Session| wordcraft_docx::watermark::of(&s.doc).is_some();
            assert!(marked(&s));
            for design in [(n + 1) % super::DESIGNS.len(), n] {
                s.run("insert.headerDesign", &json!({"design": design, "title": "Kilns", "author": "Ada", "date": "May 5"})).unwrap();
            }
            assert!(marked(&s), "{n}: the watermark is gone");
            let again = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
            let set = if header { again.last_section.headers.default } else { again.last_section.footers.default };
            let story = StoryRef::Part(set.expect("a header"));
            let controls = again.control_ranges(story);
            let gallery = if header { "Headers" } else { "Footers" };
            assert!(controls.len() == 1 && matches!(&controls[0].control.kind, wordcraft_doc::control::ControlKind::Gallery { gallery: g, .. } if g == gallery), "{n}: {controls:?}");
            let text = again.plain_text(story);
            assert!(super::DESIGNS[n].at.iter().flat_map(|a| a.iter()).any(|x| *x == super::Says::Title) == text.contains("Kilns"), "{n}: {text}");
            crate::office_faces::leave(&format!("{} {n}", if header { "header" } else { "footer" }), "docx", &wordcraft_docx::write(&s.doc).unwrap());
        }
    }

    /// The page's number as Word's own Insert Page Number has it: in a frame at the right of the line, which a save keeps.
    #[test]
    fn a_number_in_a_frame_stands_on_the_line_after_it() {
        let mut s = own::session(Document::from_text("The first words."));
        s.run("insert.editFooter", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "7"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Kilns"})).unwrap();
        let story = s.sel.focus.story;
        s.doc.para_mut(story, &wordcraft_doc::Path::top(0)).unwrap().props.frame = Some("w:wrap=around\nw:vAnchor=text\nw:hAnchor=margin\nw:xAlign=right\nw:y=1".into());
        let read = |doc: &Document| wordcraft_docx::read(&wordcraft_docx::write(doc).unwrap()).unwrap();
        let again = read(&read(&s.doc));
        let story = StoryRef::Part(again.last_section.footers.default.unwrap());
        let frame = |n: usize| again.para(story, &wordcraft_doc::Path::top(n)).unwrap().props.framed("xAlign").map(String::from);
        assert_eq!((frame(0).as_deref(), frame(1)), (Some("right"), None));
        let laid = wordcraft_layout::layout(&again, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
        let at = |n: usize| laid.caret_on(&wordcraft_doc::Pos { story, path: wordcraft_doc::Path::top(n), off: 0 }, 0).unwrap();
        let (number, words) = (at(0), at(1));
        assert!((number.top - words.top).abs() < 1. && number.x > 500. && words.x < 80., "{number:?} {words:?}");
    }
}
