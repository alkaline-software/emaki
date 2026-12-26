//! What is put on a slide or beside it from somewhere else: a part of the screen, slides of another deck, a file kept whole within this one, a slide seen small that goes to that slide; and what a press on a thing does in the show, or the pointer over it.

use deckcraft_model::text::{Action, Hyperlink};
use deckcraft_model::MediaId;

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Drawn, Row};
use crate::ribbon::{row, row_on};

/// What goes on at a press, or under the pointer, in PowerPoint's order.
const GOES: [(&str, &str, &str); 6] = [
    ("next", "icons/arrow-right.svg", phrase("Next Slide")),
    ("previous", "icons/arrow-left.svg", phrase("Previous Slide")),
    ("first", "icons/arrow-bar-to-left.svg", phrase("First Slide")),
    ("last", "icons/arrow-bar-to-right.svg", phrase("Last Slide")),
    ("viewed", "icons/arrow-back-up.svg", phrase("Last Slide Viewed")),
    ("end", "icons/close.svg", phrase("End Show")),
];

fn action_of(key: &str) -> Option<Action> {
    Some(match key {
        "next" => Action::NextSlide,
        "previous" => Action::PreviousSlide,
        "first" => Action::FirstSlide,
        "last" => Action::LastSlide,
        "viewed" => Action::LastViewed,
        "end" => Action::EndShow,
        _ => return key.strip_prefix("show:").map(|name| Action::CustomShow { name: name.into() }),
    })
}

/// A file that is a whole of Office's is kept as that, to be opened in its own app: what it is called in a deck, its kind, and its icon's color.
fn office(ext: &str) -> Option<(&'static str, &'static str, &'static str, u32)> {
    Some(match ext {
        "docx" => ("Word.Document.12", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "Document", 0x2B579A),
        "docm" => ("Word.DocumentMacroEnabled.12", "application/vnd.ms-word.document.macroEnabled.12", "Macro-Enabled Document", 0x2B579A),
        "xlsx" => ("Excel.Sheet.12", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "Worksheet", 0x217346),
        "xlsm" => ("Excel.SheetMacroEnabled.12", "application/vnd.ms-excel.sheet.macroEnabled.12", "Macro-Enabled Worksheet", 0x217346),
        "pptx" => ("PowerPoint.Show.12", "application/vnd.openxmlformats-officedocument.presentationml.presentation", "Presentation", 0xB7472A),
        _ => return None,
    })
}

/// Any other file as Windows' own packager keeps one: its name and its bytes in a compound file.
fn packed(name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    // Names there are of one byte a letter: another letter is an underscore.
    let plain: String = name.chars().map(|c| if c.is_ascii() && !c.is_control() { c } else { '_' }).collect();
    let mut body = Vec::new();
    body.extend(2u16.to_le_bytes());
    for _ in 0..2 {
        body.extend(plain.as_bytes());
        body.push(0);
    }
    body.extend([0, 0, 3, 0]);
    body.extend((plain.len() as u32 + 1).to_le_bytes());
    body.extend(plain.as_bytes());
    body.push(0);
    body.extend((bytes.len() as u32).to_le_bytes());
    body.extend(bytes);
    // The same names once more, in letters of two bytes.
    for _ in 0..3 {
        let wide: Vec<u16> = name.encode_utf16().collect();
        body.extend((wide.len() as u32).to_le_bytes());
        wide.iter().for_each(|u| body.extend(u.to_le_bytes()));
    }
    let mut file = cfb::CompoundFile::create_with_version(cfb::Version::V3, std::io::Cursor::new(Vec::new())).ok()?;
    file.set_storage_clsid("/", "0003000C-0000-0000-C000-000000000046".parse().ok()?).ok()?;
    let mut stream = file.create_stream("/\u{1}Ole10Native").ok()?;
    stream.write_all(&(body.len() as u32).to_le_bytes()).ok()?;
    stream.write_all(&body).ok()?;
    drop(stream);
    file.flush().ok()?;
    Some(file.into_inner().into_inner())
}

/// What a file kept within a deck is seen as: a page in its app's color with its kind, and its name under it.
fn seen_as(name: &str, ext: &str, color: u32) -> Option<Vec<u8>> {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).ok()?;
    s.execute("design.slideSize", &json!({"w": 144, "h": 108, "scale": "none"})).ok()?;
    s.execute("shape.insert", &json!({"preset": "snip1Rect", "rect": [48, 8, 48, 60]})).ok()?;
    s.execute("shape.fill", &json!({"color": format!("#{color:06X}")})).ok()?;
    s.execute("shape.line", &json!({"none": true})).ok()?;
    let mut put = |text: String, rect: [f64; 4], size: f64, ink: &str| -> Option<()> {
        s.execute("insert.textBox", &json!({"rect": rect, "text": text})).ok()?;
        for (id, with) in [("format.size", json!({ "size": size })), ("format.color", json!({ "color": ink })), ("format.alignCenter", json!({})), ("format.margins", json!({"left": 0, "right": 0, "top": 0, "bottom": 0})), ("format.font", json!({"family": "Arial"}))] {
            s.execute(id, &with).ok()?;
        }
        Some(())
    };
    put(ext.to_uppercase().chars().take(5).collect(), [44., 34., 56., 18.], 13., "#FFFFFF")?;
    let short: String = if name.chars().count() > 34 { name.chars().take(33).chain(['…']).collect() } else { name.into() };
    put(short, [2., 74., 140., 30.], 10., "#262626")?;
    // Seen on a slide of any color, so with no ground of its own: once on white and once on black say how much of each point is there.
    let mut on = |color: &str| -> Option<deckcraft_render::Image> {
        s.execute("design.background", &json!({ "color": color })).ok()?;
        Some(deckcraft_render::render_slide(&s.doc().ok()?.doc, 1, &deckcraft_render::RenderOpts { scale: 3., ..Default::default() }))
    };
    let (mut light, dark) = (on("#FFFFFF")?, on("#000000")?);
    for (l, d) in light.pixels.chunks_exact_mut(4).zip(dark.pixels.chunks_exact(4)) {
        let there = 255 - (0..3).map(|c| l[c].saturating_sub(d[c])).max().unwrap_or(0);
        for c in 0..3 {
            l[c] = if there == 0 { 0 } else { (u32::from(d[c]) * 255 / u32::from(there)).min(255) as u8 };
        }
        l[3] = there;
    }
    png_of(light)
}

fn png_of(shot: deckcraft_render::Image) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(shot.width, shot.height, shot.pixels)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Something of another program put on the slide showing: its own words with its files named in them (`studio:`, see the engine's `opaque`), and what it is seen as.
fn put_apart(s: &mut Session, name: &str, label: &str, size: (f64, f64), seen: Vec<u8>, xml: impl FnOnce(&mut Presentation, MediaId, ShapeId, &str) -> String) -> bool {
    s.edit(|deck, sel| {
        let all = deck.slide_size;
        let by = (all.width * 0.9 / size.0).min(all.height * 0.9 / size.1).min(1.);
        let (w, h) = (size.0 * by, size.1 * by);
        let x = deckcraft_engine::geom::Xfrm::new((all.width - w) / 2., (all.height - h) / 2., w, h);
        let preview = deck.add_media("preview.png", "image/png", seen);
        let id = ShapeId(deck.alloc_id());
        let emu = |v: f64| (v * 12700.).round() as i64;
        let frame = format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(x.x), emu(x.y), emu(x.w), emu(x.h));
        let xml = xml(deck, preview, id, &frame);
        if let Some(list) = deckcraft_engine::shapes_mut(deck, sel) {
            list.push(Shape { id, name: name.into(), xfrm: Some(x), kind: ShapeKind::Opaque { xml, preview: Some(preview), label: label.into() }, ..Default::default() });
        }
        (sel.shapes, sel.text, sel.cells) = (vec![id], None, None);
        Ok(())
    })
    .is_ok()
}

const SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

/// A file kept whole on the slide, seen as its icon.
pub(super) fn put_object(s: &mut Session, name: &str, bytes: Vec<u8>) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let own = office(&ext);
    let Some(seen) = seen_as(name, &ext, own.map_or(0x5F6B7A, |o| o.3)) else { return false };
    let (id_, kind, title, rel, file) = match own {
        Some((id, kind, title, _)) => (id, kind, title, "package", (format!("embedded.{ext}"), bytes)),
        None => {
            let Some(bytes) = packed(name, &bytes) else { return false };
            ("Package", "application/vnd.openxmlformats-officedocument.oleObject", "Packager Shell Object", "oleObject", ("oleObject.bin".to_string(), bytes))
        }
    };
    put_apart(s, name, id_, (144., 108.), seen, |deck, preview, id, frame| {
        let media = deck.add_media(&file.0, kind, file.1);
        let words = xml::escape(name);
        let (w, h) = (144 * 12700, 108 * 12700);
        let id = id.0;
        format!("<p:graphicFrame {SPACES}><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{words}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{frame}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/presentationml/2006/ole\"><p:oleObj name=\"{title}\" showAsIcon=\"1\" r:id=\"studio:{}:{rel}\" imgW=\"{w}\" imgH=\"{h}\" progId=\"{id_}\"><p:embed/><p:pic><p:nvPicPr><p:cNvPr id=\"0\" name=\"\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"studio:{}:image\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{frame}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:oleObj></a:graphicData></a:graphic></p:graphicFrame>", media.0, preview.0)
    })
}

/// A slide seen small on another, that goes to it at a press, as PowerPoint has it (`pslz`), with a plain picture for a program that has none.
pub(super) fn put_zoom(s: &mut Session, to: usize) -> bool {
    let Some(deck) = s.active().map(|d| d.doc.clone()) else { return false };
    let Some(slide) = deck.slides.get(to).map(|s| s.id) else { return false };
    let all = deck.slide_size;
    let shot = deckcraft_render::render_slide(&deck, to, &deckcraft_render::RenderOpts { scale: 1280. / all.width.max(1.), ..Default::default() });
    let Some(seen) = png_of(shot) else { return false };
    let guid = keep::number(to);
    put_apart(s, &format!("Slide Zoom {}", to + 1), "Zoom", (all.width / 4., all.height / 4.), seen, |_, preview, id, frame| {
        let (id, ext) = (id.0, frame.split("<a:ext").nth(1).unwrap_or_default());
        let look = "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:ln w=\"3175\"><a:solidFill><a:prstClr val=\"ltGray\"/></a:solidFill></a:ln>";
        let fill = format!("<a:blip r:embed=\"studio:{}:image\"/><a:stretch><a:fillRect/></a:stretch>", preview.0);
        format!(
            "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" {SPACES}><mc:Choice xmlns:pslz=\"http://schemas.microsoft.com/office/powerpoint/2016/slidezoom\" Requires=\"pslz\"><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Slide Zoom {n}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{frame}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/powerpoint/2016/slidezoom\"><pslz:sldZm><pslz:sldZmObj sldId=\"0\" cId=\"0\"><pslz:zmPr id=\"{guid}\" transitionDur=\"1000\"><p166:blipFill xmlns:p166=\"http://schemas.microsoft.com/office/powerpoint/2016/6/main\">{fill}</p166:blipFill><p166:spPr xmlns:p166=\"http://schemas.microsoft.com/office/powerpoint/2016/6/main\"><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext{ext}</a:xfrm>{look}</p166:spPr></pslz:zmPr></pslz:sldZmObj></pslz:sldZm></a:graphicData></a:graphic></p:graphicFrame></mc:Choice><mc:Fallback><p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Slide Zoom {n}\"><a:hlinkClick r:id=\"studio:{to}:slide\" action=\"ppaction://hlinksldjump\"/></p:cNvPr><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill>{fill}</p:blipFill><p:spPr><a:xfrm>{frame}</a:xfrm>{look}</p:spPr></p:pic></mc:Fallback></mc:AlternateContent>",
            n = to + 1,
            to = slide.0,
        )
    }) && s
        .edit(|deck, sel| {
            // It is followed here as a link is.
            let id = sel.shapes.first().copied();
            if let Some(shape) = id.and_then(|id| deck.slides.get_mut(sel.slide).and_then(|x| Arc::make_mut(x).shape_mut(id))) {
                shape.click = Some(Hyperlink { action: Action::Slide { slide }, tooltip: String::new(), highlight_click: false });
            }
            Ok(())
        })
        .is_ok()
}

impl DeckPane {
    // -- a part of the screen -----------------------------------------------------------

    pub(super) fn picture_rows() -> Vec<Entry> {
        let mut rows = vec![Entry::choice("put:picture", "icons/folder-open.svg", t("Picture from File…"))];
        if cfg!(target_os = "macos") {
            rows.extend([Entry::Rule, Entry::choice("put:screen", "icons/crop.svg", t("Screen Clipping")), Entry::choice("put:window", "icons/app-window.svg", t("Window|screenshot"))]);
        }
        rows
    }

    /// The system's own way of taking a part of the screen, or a window, and what was taken on the slide.
    fn take_screen(&mut self, window: bool, cx: &mut Context<Self>) {
        // A script takes no picture of the person's screen.
        if crate::env("GO").is_some() {
            return;
        }
        let taken = cx.background_spawn(async move {
            let to = std::env::temp_dir().join(format!("{}-screen-{}.png", crate::app().to_lowercase(), std::process::id()));
            let done = file_core::process::command("/usr/sbin/screencapture").arg(if window { "-iW" } else { "-is" }).arg("-x").arg(&to).status().is_ok_and(|s| s.success());
            let bytes = std::fs::read(&to).ok().filter(|_| done);
            let _ = std::fs::remove_file(&to);
            bytes
        });
        cx.spawn(async move |this, cx| {
            let bytes = taken.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(bytes) = bytes {
                    this.put_picture(&bytes, "Screenshot", None, 0, cx);
                }
            });
        })
        .detach();
    }

    // -- slides of another deck -----------------------------------------------------------

    /// Another deck asked for, and its slides shown to choose from.
    pub(super) fn ask_reuse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = crate::ask::one("deck-reuse", |name| name.rsplit_once('.').is_some_and(|(_, e)| opens(&e.to_ascii_lowercase()).is_some()), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = ask.await else { return };
            let read = cx.background_spawn(async move {
                let deck = read(&file).ok()?.deck;
                let scale = 240. / deck.slide_size.width.max(1.);
                let shots = (0..deck.slides.len()).map(|n| draw::image(deckcraft_render::render_slide(&deck, n, &deckcraft_render::RenderOpts { scale, ..Default::default() }))).collect::<Vec<_>>();
                Some((Arc::new(deck), shots))
            });
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some((deck, shots)) = read else { return cx.emit(DeckEvent::Said(t("This document could not be read.").into())) };
                this.reused = Some((deck, shots));
                this.stand_in("deck-reuse", "deck-new");
                this.drop_reused(window, cx);
            });
        })
        .detach();
    }

    fn drop_reused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((deck, shots)) = self.reused.as_ref() else { return };
        let cells = deck.slides.iter().zip(shots).enumerate().map(|(n, (s, p))| PickCell { key: n.to_string().into(), words: Some(s.title()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tf("Slide {n}", &[("n", &(n + 1))])).into(), face: Drawn::Picture(p.clone()) }).collect();
        let wide = 150.;
        let tall = ((wide - 8.) * (deck.slide_size.height / deck.slide_size.width.max(1.)) as f32 + 10.).clamp(50., 160.);
        let chosen = self.reuse_theirs.then(|| "theirs".into());
        self.drop("deck-reuse", Card::Cells(Cells { cells, across: 3, size: (wide, tall), named: true, chosen, more: vec![Row::new("all", t("All Slides")), Row::new("theirs", t("Keep Source Formatting"))] }), window, cx);
    }

    /// Slides of it put after the one showing, in this deck's design or in the one they had.
    pub(super) fn reuse(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, _)) = self.reused.clone() else { return };
        if key == "theirs" {
            // The same card again, whose slides come with their own looks.
            self.reuse_theirs = !self.reuse_theirs;
            return self.drop_reused(window, cx);
        }
        let all: Vec<usize> = key.parse().map_or_else(|_| (0..from.slides.len()).collect(), |n| vec![n]);
        let slides: Vec<deckcraft_model::Slide> = all.iter().filter_map(|n| from.slides.get(*n)).map(|s| (**s).clone()).collect();
        let layouts: Vec<LayoutType> = slides.iter().map(|s| from.layout(s.layout).map_or(LayoutType::TitleAndContent, |(_, l)| l.kind)).collect();
        let was = self.session.clipboard.clone();
        let clip = Clipboard { slides, media: from.media.clone(), ..Default::default() };
        if self.reuse_theirs {
            return self.bring_slides(clip, &from, cx);
        }
        if let Ok(st) = self.session.doc_mut() {
            self.session.clipboard = moved_in(Arc::make_mut(&mut st.doc), clip, &layouts);
        }
        self.run("edit.paste", json!({}), cx);
        self.session.clipboard = was;
        self.list_in_view();
    }

    // -- a file kept within the deck --------------------------------------------------------

    pub(super) fn ask_object(&mut self, cx: &mut Context<Self>) {
        let ask = crate::ask::one("deck-object", |_| true, cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let bytes = cx.background_spawn(async move { std::fs::read(file).ok() }).await;
            let _ = this.update(cx, |this, cx| {
                let done = bytes.is_some_and(|b| this.as_one("Object", |s| put_object(s, &name, b), cx));
                if !done {
                    cx.emit(DeckEvent::Said(t("This document could not be read.").into()));
                }
            });
        })
        .detach();
    }

    pub(super) fn drop_zooms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.deck().cloned() else { return };
        let cells = self.titles().into_iter().enumerate().map(|(n, title)| PickCell { key: n.to_string().into(), words: format!("{}. {title}", n + 1).into(), face: Drawn::Picture(self.shots.small(deck.slides[n].id).map(|s| s.image.clone())) }).collect();
        let wide = 130.;
        let tall = ((wide - 8.) * (deck.slide_size.height / deck.slide_size.width.max(1.)) as f32 + 10.).clamp(50., 160.);
        self.drop("deck-zoom-to", Card::Cells(Cells { cells, across: 4, size: (wide, tall), named: true, chosen: None, more: Vec::new() }), window, cx);
    }

    // -- what a press does, or the pointer --------------------------------------------------

    /// What drops for one of the two, with what is so ticked.
    pub(super) fn act_rows(&self, over: bool) -> Vec<Entry> {
        let Some(shape) = self.thing_shape() else { return Vec::new() };
        let now = if over { shape.hover.as_ref() } else { shape.click.as_ref() };
        let one = |key: &str, icon: &'static str, words: SharedString| row_on("act.set", json!({"over": over, "to": key}), icon, words, now.map(|l| Some(&l.action)) == action_of(key).as_ref().map(Some));
        let mut rows = vec![row_on("act.set", json!({"over": over, "to": "none"}), "icons/ban.svg", t("None"), now.is_none()), Entry::Rule];
        rows.extend(GOES.iter().map(|(key, icon, words)| one(key, icon, t(words).into())));
        let shows: Vec<String> = self.deck().map(|d| d.custom_shows.iter().map(|c| c.name.clone()).collect()).unwrap_or_default();
        if !shows.is_empty() {
            rows.push(Entry::Rule);
            rows.extend(shows.iter().map(|name| one(&format!("show:{name}"), "icons/playlist.svg", name.clone().into())));
        }
        if let Some(l) = now {
            rows.extend([Entry::Rule, row_on("act.lights", json!({ "over": over }), "icons/highlight.svg", t("Highlight Click"), l.highlight_click)]);
        }
        rows
    }

    /// One of these commands. Whether it was one.
    pub(super) fn put_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let over = with["over"] == json!(true);
        let Some(id) = self.thing_shape().map(|s| s.id).filter(|_| cmd.starts_with("act.")) else { return false };
        let to = with["to"].as_str().and_then(action_of);
        let lights = cmd == "act.lights";
        self.as_one("Action", |s| s.edit(|deck, sel| {
            let Some(shape) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)) else { return Ok(()) };
            let own = if over { &mut shape.hover } else { &mut shape.click };
            if lights {
                own.iter_mut().for_each(|l| l.highlight_click = !l.highlight_click);
            } else {
                *own = to.map(|action| Hyperlink { action, tooltip: String::new(), highlight_click: false });
            }
            Ok(())
        }).is_ok(), cx);
        true
    }

    /// A choice of those that ask for something. Whether it was one.
    pub(super) fn put_act(&mut self, what: &'static str, id: &str, cx: &mut Context<Self>) -> bool {
        match id {
            "put:picture" => self.ask_picture(cx),
            "put:screen" => self.take_screen(false, cx),
            "put:window" => self.take_screen(true, cx),
            "go:act-click" => self.drop_rows("deck-act-click", what, self.act_rows(false), cx),
            "go:act-over" => self.drop_rows("deck-act-over", what, self.act_rows(true), cx),
            _ => return false,
        }
        true
    }

    // -- the day, among the words -------------------------------------------------------------

    /// The ways today can be said, each a field that says the day it is read.
    pub(super) fn day_rows() -> Vec<Entry> {
        (1..=13).map(|n| (n, format!("datetime{n}"))).map(|(n, f)| (n, deckcraft_engine::cmd::design::date_field_text(&f), f)).filter(|(_, said, _)| !said.is_empty()).map(|(n, said, f)| row("insert.dateTime", json!({ "format": f }), if n > 9 { "icons/clock.svg" } else { "icons/calendar.svg" }, said)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    #[test]
    fn a_file_is_packed_with_its_name() {
        let made = packed("报告 1.txt", b"hello").unwrap();
        let mut file = cfb::CompoundFile::open(std::io::Cursor::new(made)).unwrap();
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut file.open_stream("/\u{1}Ole10Native").unwrap(), &mut out).unwrap();
        assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()) as usize, out.len() - 4);
        assert!(out.windows(9).any(|w| w == b"\x05\0\0\0hello"));
        assert!(out.windows(9).any(|w| w == b"__ 1.txt\0"));
    }
}
