//! Watermarks: the ready ones, words of one's own, a picture, and how each stands. What is in the
//! file is the engine's (`wordcraft_docx::watermark`), as Word has it in the headers.

use serde_json::{json, Value};
use wordcraft_doc::props::{CharProps, Rgb};
use wordcraft_docx::watermark::{self, Watermark};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Session};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Look, Row};
use crate::ribbon::{call, row, row_on, Do, Tool};

/// What Word offers ready.
const READY: [&str; 6] = [phrase("CONFIDENTIAL"), phrase("DO NOT COPY"), phrase("DRAFT"), phrase("SAMPLE"), phrase("URGENT"), phrase("ASAP")];

pub(super) fn specs() -> [CommandSpec; 1] {
    [CommandSpec::new("design.watermark", "Watermark", "Design › Page Background", set)
        .params(r#"{"remove"?: bool, "text"?: string, "font"?: string, "size"?: pt | null, "color"?: "RRGGBB", "semitransparent"?: bool, "diagonal"?: bool, "data"?: base64, "washout"?: bool, "scale"?: percent | null}"#)]
}

fn words() -> Watermark {
    Watermark::Words { text: String::new(), font: String::new(), size: None, color: Rgb(0xC0, 0xC0, 0xC0), semitransparent: true, diagonal: true }
}

/// The room a watermark has: the narrower way of the first page's words.
fn room(doc: &wordcraft_doc::Document) -> f32 {
    let sections = doc.sections();
    let s = sections.first().map_or(&doc.last_section, |s| s.1);
    s.text_width().min(s.text_height()).max(72.)
}

/// How large words of a size are, as they are laid out.
fn measured(text: &str, font: &str, size: f32) -> (f32, f32) {
    let mut doc = wordcraft_doc::Document::new();
    (doc.last_section.page_w, doc.last_section.margin_left, doc.last_section.margin_right) = (4000., 0., 0.);
    let mut p = wordcraft_doc::Paragraph::with_text(text, CharProps { font: Some(font.into()), size: Some(size), ..Default::default() });
    (p.props.space_after, p.props.line_spacing) = (Some(0.), Some(wordcraft_doc::props::LineSpacing::Multiple(1.)));
    doc.body = vec![wordcraft_doc::para_block(p)];
    let layout = Session::new(doc.clone()).layout();
    // Their ink, which goes from edge to edge of the shape.
    let ink = layout.pages.first().and_then(|page| {
        let letters = wordcraft_layout::display::page_display(&doc, page, &Default::default()).into_iter().filter_map(|d| match d {
            wordcraft_layout::display::Draw::Glyphs { face, size, glyphs, synth_italic, .. } => wordcraft_layout::wordart::path_box(&wordcraft_layout::wordart::glyph_path(&face, size, &glyphs, synth_italic)),
            _ => None,
        });
        letters.reduce(|a, b| a.union(b)).map(|b| (b.width() as f32, b.height() as f32))
    });
    ink.unwrap_or((size * text.chars().count() as f32 * 0.5, size * 0.7))
}

/// The watermark there is, with what is asked changed in it.
fn set(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "remove") == Some(true) {
        return if watermark::remove(&mut s.doc) { Ok(json!({})) } else { Err(CmdError::Disabled("there is no watermark".into())) };
    }
    let was = watermark::of(&s.doc);
    let room = room(&s.doc);
    let data = p::str(v, "data").map(|d| wordcraft_engine::cmd::insert::base64_decode(d).ok_or_else(|| CmdError::Params("bad base64".into()))).transpose()?;
    let of_picture = data.is_some() || (p::str(v, "text").is_none() && matches!(was, Some((Watermark::Picture { .. }, _))));
    if of_picture {
        let washout = p::bool(v, "washout").unwrap_or(match was { Some((Watermark::Picture { washout }, _)) => washout, _ => true });
        let bytes = match data {
            Some(bytes) => bytes,
            None => watermark::picture(&s.doc).map(|(b, _)| b.to_vec()).ok_or_else(|| CmdError::Failed("the picture is not there".into()))?,
        };
        let ext = if bytes.starts_with(&[0xFF, 0xD8]) { "jpeg" } else { "png" };
        let (pw, ph) = wordcraft_render::image_size(&bytes).ok_or_else(|| CmdError::Failed("not a picture".into()))?;
        let (pw, ph) = (pw.max(1) as f32, ph.max(1) as f32);
        // Its own size is a dot to a point and a third; asked for none, as wide as the page's words.
        let size = match (p::f32(v, "scale"), &was) {
            (Some(percent), _) => (pw * 0.75 * percent / 100., ph * 0.75 * percent / 100.),
            (None, Some((Watermark::Picture { .. }, size))) if v.get("data").is_none() && v.get("scale").is_none() => *size,
            _ => { let by = (room / pw).min(room * 1.4 / ph); (pw * by, ph * by) }
        };
        let shown = if washout { washed(&bytes).unwrap_or_else(|| bytes.clone()) } else { bytes.clone() };
        let key = s.doc.add_media(shown, if washout { "png" } else { ext });
        watermark::set(&mut s.doc, &Watermark::Picture { washout }, size, Some((&bytes, ext, key)));
        return Ok(json!({}));
    }
    let mut mark = match was { Some((mark @ Watermark::Words { .. }, _)) => mark, _ => words() };
    if let Watermark::Words { text, font, size, color, semitransparent, diagonal } = &mut mark {
        if let Some(t) = p::str(v, "text") {
            *text = t.trim().chars().take(200).collect();
        }
        if let Some(f) = p::str(v, "font").filter(|f| !f.trim().is_empty()) {
            *font = f.trim().into();
        }
        if let Some(to) = v.get("size") {
            *size = to.as_f64().map(|n| (n as f32).clamp(1., 1638.));
        }
        *color = p::str(v, "color").and_then(Rgb::parse).unwrap_or(*color);
        *semitransparent = p::bool(v, "semitransparent").unwrap_or(*semitransparent);
        *diagonal = p::bool(v, "diagonal").unwrap_or(*diagonal);
        if text.is_empty() {
            return Err(CmdError::Params("`text` is empty".into()));
        }
        if font.is_empty() {
            *font = s.doc.styles.default_chr.font.clone().unwrap_or_else(|| s.doc.settings.minor_font.clone());
        }
        let stands = size.map_or_else(|| watermark::filling(text, room, *diagonal), |points| measured(text, font, points));
        watermark::set(&mut s.doc, &mark, stands, None);
    }
    Ok(json!({}))
}

/// A picture as pale as Word washes one out for a page's ground.
fn washed(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut img = image::load_from_memory(bytes).ok()?.to_rgba8();
    for px in img.pixels_mut() {
        for c in px.0.iter_mut().take(3) {
            *c = (178.5 + f32::from(*c) * 0.3).round() as u8;
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

/// The pictures of a file's watermarks that are washed out, made so: the file has them whole.
pub(super) fn wash(doc: &mut wordcraft_doc::Document) {
    for was in watermark::washed(doc) {
        if let Some(pale) = doc.media.get(&was).and_then(|b| washed(b)) {
            let now = doc.add_media(pale, "png");
            watermark::show(doc, &was, &now);
        }
    }
}

impl WordPane {
    /// The ready ones on small pages, and under them what else there is.
    pub(super) fn drop_watermarks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = watermark::of(&self.session.doc);
        let slanted = !matches!(&now, Some((Watermark::Words { diagonal: false, .. }, _)));
        let cells = READY
            .iter()
            .map(|words| {
                let words = t(words);
                let made = self.little(format!("watermark-{words}-{slanted}"), (84., 108.), window, || {
                    let mut doc = wordcraft_doc::Document::from_text(&format!("{}\n", little::LINES).repeat(9));
                    let s = own::session(std::mem::take(&mut doc));
                    let mut s = s;
                    s.run("design.watermark", &json!({"text": words, "diagonal": slanted, "semitransparent": false, "color": "8C8C8C"})).ok()?;
                    Some(s.doc)
                });
                PickCell { key: words.into(), words: words.into(), face: Look::Picture(made) }
            })
            .collect();
        let chosen = match &now { Some((Watermark::Words { text, .. }, _)) => Some(text.clone().into()), _ => None };
        let mut more = vec![Row::new("words", t("Custom Text…")), Row::new("picture", t("Select Picture…"))];
        if now.is_some() {
            more.push(Row::new("gone", t("Remove Watermark")));
        }
        self.drop("word-watermark", Card::Cells(Cells { cells, across: 3, size: (92., 112.), named: false, chosen, more }), window, cx);
    }

    /// How the one there is stands: what Word has beside each kind in its box.
    pub(super) fn watermark_rows(&self) -> Vec<Entry> {
        let on = |with: Value, icon: &'static str, words: &'static str, on: bool| row_on("design.watermark", with, icon, t(words), on);
        match watermark::of(&self.session.doc) {
            Some((Watermark::Words { semitransparent, diagonal, .. }, _)) => vec![
                on(json!({"diagonal": true}), "icons/angle.svg", phrase("Diagonal"), diagonal),
                on(json!({"diagonal": false}), "icons/text-direction-ltr.svg", phrase("Horizontal"), !diagonal),
                Entry::Rule,
                on(json!({"semitransparent": !semitransparent}), "icons/droplet-half.svg", phrase("Semitransparent"), semitransparent),
                Entry::choice("watermark-ink", "icons/text-color.svg", t("Font Color")),
                Entry::choice("ask:watermark", "icons/typography.svg", t("Text and Font…")),
            ],
            Some((Watermark::Picture { washout }, _)) => {
                let mut rows = vec![on(json!({"washout": !washout}), "icons/droplet.svg", phrase("Washout"), washout), Entry::Rule, Entry::Note(t("Scale|picture").into()), row("design.watermark", json!({"scale": null}), "icons/width-wide.svg", t("Auto|size"))];
                rows.extend([50, 100, 150, 200].map(|n| row("design.watermark", json!({ "scale": n }), "icons/dimensions.svg", format!("{n}%"))));
                rows
            }
            None => Vec::new(),
        }
    }

    pub(super) fn watermark_tool(&self) -> Tool<Self> {
        let tool = call("word-watermark", "icons/stamp.svg", phrase("Watermark"), Self::drop_watermarks);
        let rows = self.watermark_rows();
        if rows.is_empty() { tool } else { tool.lit(true).kinds("word-watermark-how", phrase("Watermark Options"), Do::Menu(rows)) }
    }

    /// The colors its words may have, under the tool.
    pub(super) fn drop_watermark_ink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_plain_colors("word-watermark-how", window, cx);
    }

    /// The text, the face and the size of the one there is, for the card that asks.
    pub(super) fn watermark_now(&self) -> (String, String, Option<f32>) {
        match watermark::of(&self.session.doc) {
            Some((Watermark::Words { text, font, size, .. }, _)) => (text, font, size),
            _ => Default::default(),
        }
    }

    pub(super) fn ask_watermark_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, svg) = (crate::ask::pictures(false, cx), cx.svg_renderer());
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = ask.await.and_then(|files| files.into_iter().next()) else { return };
            let ready = cx.background_executor().spawn(async move { std::fs::read(&file).ok().and_then(|b| crate::bring::ready(b, Some(&file), &svg)) }).await;
            let _ = this.update(cx, |this, cx| {
                let done = ready.is_some_and(|bytes| this.run("design.watermark", json!({"data": gridcraft_engine::io::base64_encode(&bytes)}), cx));
                if !done {
                    cx.emit(WordEvent::Said(t("This picture could not be read.").into()));
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_docx::watermark::{self, Watermark};

    fn again(s: &wordcraft_engine::Session, name: &str) -> wordcraft_doc::Document {
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave(name, "docx", &bytes);
        wordcraft_docx::read(&bytes).unwrap()
    }

    /// Words and a picture are in every header a page shows, are read again as they were put there, and one undo takes them all.
    #[test]
    fn a_watermark_is_in_the_file_and_on_the_page() {
        let mut s = own::session(wordcraft_doc::Document::from_text("Kilns\nThey are hot."));
        for (id, with) in [("caret.docEnd", json!({})), ("layout.break", json!({"kind": "nextPage"})), ("layout.differentFirstPage", json!({}))] {
            s.run(id, &with).unwrap();
        }
        let was = s.doc.clone();
        s.run("design.watermark", &json!({"text": "DRAFT"})).unwrap();
        let doc = again(&s, "watermark words");
        let (mark, size) = watermark::of(&doc).expect("a watermark");
        assert_eq!(mark, Watermark::Words { text: "DRAFT".into(), font: s.doc.settings.minor_font.clone(), size: None, color: wordcraft_doc::Rgb(0xC0, 0xC0, 0xC0), semitransparent: true, diagonal: true });
        // As large as Word makes it on the same page: 412.4 by 247.45 points.
        assert!((size.0 - 412.4).abs() < 1.5 && (size.1 - 247.45).abs() < 1.5, "{size:?}");
        let mut read = own::session(doc);
        for page in &read.layout().pages {
            assert!(page.header.iter().any(|i| matches!(i, wordcraft_layout::Placed::Object { text_box: Some(_), .. })), "a page has none");
        }
        // Changed in one thing, the rest stays; and it is one still.
        read.run("design.watermark", &json!({"diagonal": false, "color": "AA2200", "size": 60})).unwrap();
        let doc = again(&read, "watermark level");
        assert!(matches!(watermark::of(&doc), Some((Watermark::Words { text, diagonal: false, size: Some(size), color: wordcraft_doc::Rgb(0xAA, 0x22, 0), .. }, _)) if text == "DRAFT" && size == 60.));
        read.run("design.watermark", &json!({"remove": true})).unwrap();
        assert!(watermark::of(&again(&read, "watermark gone")).is_none());
        s.undo();
        assert_eq!(s.doc, was);

        let mut png = Vec::new();
        image::RgbaImage::from_fn(60, 40, |x, _| image::Rgba([if x < 30 { 0 } else { 200 }, 40, 90, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        s.run("design.watermark", &json!({"data": gridcraft_engine::io::base64_encode(&png)})).unwrap();
        let mut doc = again(&s, "watermark picture");
        assert!(matches!(watermark::of(&doc), Some((Watermark::Picture { washout: true }, _))));
        // The file has the picture as it is, and the page the pale one.
        assert_eq!(watermark::picture(&doc).unwrap().0.as_slice(), png.as_slice());
        super::wash(&mut doc);
        let shown = wordcraft_docx::watermark::washed(&doc);
        assert!(image::load_from_memory(&doc.media[&shown[0]]).unwrap().to_rgba8().pixels().all(|p| p.0[0] > 170));
    }

    /// Pictures of pages, to look at: `FILE_VIEW_LEAVE=<a folder>`.
    #[test]
    fn a_watermark_is_drawn_behind_the_words() {
        let mut s = own::session(wordcraft_doc::Document::from_text(&format!("{}\n", super::little::LINES).repeat(8)));
        let shot = |s: &mut wordcraft_engine::Session| {
            let layout = s.layout();
            let how = super::side::Look { body_pale: false, margins_pale: true, changes: true, simple: false, marks: false, apart: false, upright: None };
            wordcraft_render::render_page(&s.doc, &layout.pages[0], 1., &how.how())
        };
        let plain = shot(&mut s);
        s.run("design.watermark", &json!({"text": "DRAFT"})).unwrap();
        let marked = shot(&mut s);
        crate::office_faces::leave("watermark page", "png", &marked.to_png());
        // Gray on the page where it was white, and no word gone.
        let (mut gray, mut lost) = (0, 0);
        for (a, b) in plain.pixels.chunks_exact(4).zip(marked.pixels.chunks_exact(4)) {
            gray += (a[0] > 250 && (200..240).contains(&b[0])) as u32;
            lost += (a[0] < 100 && b[0] > 180) as u32;
        }
        assert!(gray > 9000 && lost == 0, "{gray} {lost}");
    }
}
