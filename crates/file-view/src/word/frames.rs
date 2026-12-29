//! Text frames (Word's Insert Frame and Format Frame) and drop caps, which are frames of one letter: put in, taken off, set by a page of tools and by the hand. Where a frame stands and how the words go round it is the engine's (`wordcraft_doc::frame`, `stand_frame` in `wordcraft-layout`).

use wordcraft_doc::frame::{Beside, Cap, Frame};
use wordcraft_doc::para::{Anchor, FloatAlign, OBJ};
use wordcraft_doc::props::{Border, Borders};
use wordcraft_doc::{Block, Document, PartKind, StoryRef};
use wordcraft_engine::{p, CmdError, CommandSpec, Selection, Session};
use wordcraft_geom::Rect;
use wordcraft_layout::{DocLayout, Placed};

use super::*;
use super::ask::Asked;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row_on, set, Hue, Set};

/// What a new one is before anything is said of it: two inches wide, a little room beside it, on the line of the text after it.
const NEW: Frame = Frame { width: Some(144.), height: None, h_space: 9., v_space: 0., beside: Beside::Around, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 0., y: 0., h_align: None, v_align: None };

/// The border Word draws round a frame it makes.
const EDGE: Border = Border { style: wordcraft_doc::props::BorderStyle::Single, width: 0.5, color: None, space: 4. };

/// How far its edge is drawn from its words.
const AWAY: f32 = 4.;

/// Which paragraphs of the story stand in one frame with this place, and the frame.
pub(super) fn run_at(doc: &Document, at: &Pos) -> Option<(usize, usize, Frame)> {
    if at.path.0.len() != 1 {
        return None;
    }
    let blocks = doc.story(at.story)?;
    let of = |i: usize| match blocks.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => doc.styles.resolve_para(&p.props).frame,
        _ => None,
    };
    let here = *at.path.0.first()? as usize;
    let frame = of(here)?;
    let from = (0..here).rev().take_while(|i| of(*i) == Some(frame)).last().unwrap_or(here);
    let to = (here + 1..blocks.len()).take_while(|i| of(*i) == Some(frame)).last().unwrap_or(here) + 1;
    Some((from, to, frame))
}

fn paragraphs(s: &mut Session, story: StoryRef, from: usize, to: usize, f: &dyn Fn(&mut wordcraft_doc::ParaProps)) -> Result<(), CmdError> {
    for i in from..to {
        let para = s.doc.para_mut(story, &wordcraft_doc::Path::top(i))?;
        f(&mut para.props);
        para.touch();
    }
    s.touch();
    Ok(())
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("frame.insert", "Insert Frame", "Insert › Text", |s, _| {
            let (a, b) = s.sel.ordered();
            if a.path.0.len() != 1 || b.path.0.len() != 1 || !matches!(a.story, StoryRef::Body) && !heads(&s.doc, a.story) {
                return Err(CmdError::Disabled("a frame goes in the main text, and in no table".into()));
            }
            let (from, to) = (a.path.0[0] as usize, b.path.0[0] as usize + 1);
            if (from..to).any(|i| !matches!(s.doc.story(a.story).and_then(|b| b.get(i)).map(|b| &**b), Some(Block::Para(_)))) {
                return Err(CmdError::Disabled("there is a table in what is chosen".into()));
            }
            // A drop cap is a frame of its own, and there is none in a frame.
            for i in from..to {
                uncap(s, &Pos { path: wordcraft_doc::Path::top(i), off: 0, ..a.clone() })?;
            }
            paragraphs(s, a.story, from, to, &|p| {
                p.frame = Some(NEW.written(None));
                p.borders.get_or_insert(Borders { top: Some(EDGE), left: Some(EDGE), bottom: Some(EDGE), right: Some(EDGE), ..Default::default() });
            })?;
            // The text it stands beside.
            if s.doc.story(a.story).is_some_and(|b| to >= b.len()) {
                s.doc.insert_block(a.story, &wordcraft_doc::Path::top(to), Block::Para(wordcraft_doc::Paragraph::new()))?;
                s.touch();
            }
            Ok(json!({}))
        }),
        CommandSpec::new("frame.format", "Format Frame", "Format › Frame", |s, v| {
            let at = s.sel.focus.clone();
            let (from, to, mut f) = run_at(&s.doc, &at).ok_or_else(|| CmdError::Disabled("the caret is in no frame".into()))?;
            change(&mut f, v);
            let lock = v.get("lock").and_then(Value::as_bool);
            paragraphs(s, at.story, from, to, &|p| {
                let mut said = f.written(p.frame.as_deref());
                if let Some(lock) = lock {
                    said = said.lines().filter(|l| !l.starts_with("w:anchorLock=")).chain(lock.then_some("w:anchorLock=1")).collect::<Vec<_>>().join("\n");
                }
                p.frame = Some(said);
            })?;
            Ok(json!({}))
        })
        .params(r#"{"width"?: pt|null, "height"?: pt|null, "exact"?: bool, "hSpace"?: pt, "vSpace"?: pt, "wrap"?: "around|notBeside|none", "x"?: pt, "y"?: pt, "xAlign"?: string, "yAlign"?: string, "hAnchor"?: "page|margin|text", "vAnchor"?: "page|margin|text", "lock"?: bool}"#),
        CommandSpec::new("frame.move", "Move Frame", "Format › Frame", |s, v| {
            let (x, y) = (v["x"].as_f64().unwrap_or(0.) as f32, v["y"].as_f64().unwrap_or(0.) as f32);
            put_at(s, p::u64(v, "page").map(|p| p as usize), x, y)?;
            Ok(json!({}))
        })
        .params(r#"{"x": pt, "y": pt, "page"?: n}"#),
        CommandSpec::new("frame.remove", "Remove Frame", "Format › Frame", |s, _| {
            let at = s.sel.focus.clone();
            let (from, to, _) = run_at(&s.doc, &at).ok_or_else(|| CmdError::Disabled("the caret is in no frame".into()))?;
            let own = Borders { top: Some(EDGE), left: Some(EDGE), bottom: Some(EDGE), right: Some(EDGE), ..Default::default() };
            paragraphs(s, at.story, from, to, &|p| {
                p.frame = None;
                // The border it was made with goes with it.
                if p.borders == Some(own) {
                    p.borders = None;
                }
            })?;
            if run_at(&s.doc, &at).is_some() {
                return Err(CmdError::Disabled("the frame is the style's".into()));
            }
            Ok(json!({}))
        }),
        CommandSpec::new("insert.dropCap", "Drop Cap", "Insert › Text", |s, v| {
            let lines = p::u64(v, "lines").unwrap_or(3).min(10) as u8;
            let margin = p::str(v, "kind") == Some("margin");
            let at = s.sel.focus.clone();
            uncap(s, &at)?;
            if lines > 0 {
                cap(s, &at, lines, margin)?;
            }
            s.touch();
            Ok(json!({}))
        })
        .params(r#"{"lines"?: n (0 = none), "kind"?: "dropped|margin"}"#),
    ]
}

fn heads(doc: &Document, story: StoryRef) -> bool {
    matches!(story, StoryRef::Part(id) if doc.parts.get(&id).is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)))
}

/// What a command says of a frame, in it.
fn change(f: &mut Frame, v: &Value) {
    let length = |key: &str| v.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
    let align = |key: &str| v.get(key).and_then(Value::as_str).and_then(|a| match a {
        "left" | "top" => Some(FloatAlign::Start),
        "center" => Some(FloatAlign::Center),
        "right" | "bottom" => Some(FloatAlign::End),
        "inside" => Some(FloatAlign::Inside),
        "outside" => Some(FloatAlign::Outside),
        _ => None,
    });
    if v.get("width").is_some() {
        f.width = length("width").filter(|w| *w > 0.).map(|w| w.clamp(7.2, 1584.));
    }
    let exact = v.get("exact").and_then(Value::as_bool).unwrap_or(f.height.is_some_and(|h| h.1));
    if v.get("height").is_some() {
        f.height = length("height").filter(|h| *h > 0.).map(|h| (h.min(1584.), exact));
    } else if let Some(h) = &mut f.height {
        h.1 = exact;
    }
    f.h_space = length("hSpace").map_or(f.h_space, |s| s.clamp(0., 1584.));
    f.v_space = length("vSpace").map_or(f.v_space, |s| s.clamp(0., 1584.));
    f.beside = match v.get("wrap").and_then(Value::as_str) {
        Some("around") => Beside::Around,
        Some("notBeside") => Beside::Not,
        Some("none") => Beside::Over,
        _ => f.beside,
    };
    let anchor = |key: &str, text: Anchor| v.get(key).and_then(Value::as_str).map(|a| match a { "page" => Anchor::Page, "margin" => Anchor::Margin, _ => text });
    f.h_rel = anchor("hAnchor", Anchor::Column).unwrap_or(f.h_rel);
    f.v_rel = anchor("vAnchor", Anchor::Paragraph).unwrap_or(f.v_rel);
    if let Some(x) = length("x") {
        (f.x, f.h_align) = (x, None);
    }
    if let Some(y) = length("y") {
        (f.y, f.v_align) = (y, None);
    }
    if let Some(a) = align("xAlign") {
        (f.x, f.h_align) = (0., Some(a));
    }
    if let Some(a) = align("yAlign") {
        (f.y, f.v_align) = (0., Some(a));
    }
}

/// A frame as it stands on a page: the page, its room with its border, its room, and where the text's own offsets begin.
pub(super) struct Stands {
    pub(super) page: usize,
    pub(super) outer: Rect,
    pub(super) rect: Rect,
    pub(super) origin: (f32, f32),
}

/// Where the frame of a place stands.
pub(super) fn stands(doc: &Document, layout: &DocLayout, at: &Pos, hint: usize) -> Option<Stands> {
    let (first, ..) = run_at(doc, at)?;
    let found = |(n, page): (usize, &wordcraft_layout::Page)| {
        let (room, origin) = page.items.iter().chain(&page.header).chain(&page.footer).find_map(|i| match i {
            Placed::Frame { rect, story, from, origin, .. } if *story == at.story && *from == first => Some((*rect, (origin.x, origin.y))),
            _ => None,
        })?;
        let b = doc.story(at.story)?.get(first)?.as_para().and_then(|p| doc.styles.resolve_para(&p.props).borders).unwrap_or_default();
        let room_of = |b: Option<Border>| b.filter(Border::is_visible).map_or(0., |b| b.space + b.width + 1.5);
        // Its edge stands off the words, and goes round a border it has.
        let (l, r) = (room_of(b.left).max(AWAY), room_of(b.right).max(AWAY));
        Some(Stands { page: n, outer: Rect::new(room.x - l, room.y - AWAY / 2., room.w + l + r, room.h + AWAY), rect: room, origin })
    };
    // A header is on every page: the one the caret was put on first.
    layout.pages.get(hint).and_then(|p| found((hint, p))).or_else(|| layout.pages.iter().enumerate().find_map(found))
}

/// The frame of the caret with its corner at a point of a page, by what it is measured from. One that goes with the text goes to another page with it.
fn put_at(s: &mut Session, page: Option<usize>, x: f32, y: f32) -> Result<(), CmdError> {
    let none = || CmdError::Disabled("the caret is in no frame".into());
    let at = s.sel.focus.clone();
    let layout = s.layout();
    let now = stands(&s.doc, &layout, &at, s.page_hint).ok_or_else(none)?;
    let (from, to, mut f) = run_at(&s.doc, &at).ok_or_else(none)?;
    let page = page.unwrap_or(now.page);
    let Some(on) = layout.pages.get(page) else { return Err(none()) };
    let section = s.doc.sections().get(on.section).map(|(_, x)| (*x).clone()).unwrap_or_default();
    let mut origin = now.origin;
    // To another page the text it belongs to is another: the first that begins there over the frame's top, or the first there is.
    let mut moved = None;
    if page != now.page && at.story == StoryRef::Body && f.v_rel == Anchor::Paragraph {
        let begins = on.items.iter().filter_map(|i| match i {
            Placed::Lines { story: StoryRef::Body, path, l0: 0, x, y, .. } if path.0.len() == 1 && !(from..to).contains(&(path.0[0] as usize)) => Some((path.0[0] as usize, *x, *y)),
            _ => None,
        });
        let begins: Vec<_> = begins.filter(|(b, ..)| run_at(&s.doc, &Pos { path: wordcraft_doc::Path::top(*b), ..at.clone() }).is_none()).collect();
        let near = begins.iter().filter(|b| b.2 <= y + 0.5).max_by(|a, b| a.2.total_cmp(&b.2)).or_else(|| begins.iter().min_by(|a, b| a.2.total_cmp(&b.2)));
        let Some((block, x, y)) = near.copied() else { return Err(CmdError::Disabled("no paragraph begins there".into())) };
        origin = (x, y);
        moved = Some(block);
    }
    (f.x, f.h_align) = (x - match f.h_rel { Anchor::Page => 0., Anchor::Margin => section.margin_left + section.gutter, _ => origin.0 }, None);
    (f.y, f.v_align) = (y - match f.v_rel { Anchor::Page => 0., Anchor::Margin => section.margin_top, _ => origin.1 }, None);
    paragraphs(s, at.story, from, to, &|p| p.frame = Some(f.written(p.frame.as_deref())))?;
    if let Some(block) = moved {
        let blocks: Vec<_> = s.doc.body.drain(from..to).collect();
        let n = blocks.len();
        let to = if block > from { block - n } else { block };
        s.doc.body.splice(to..to, blocks);
        let shift = |p: &Pos| Pos { path: wordcraft_doc::Path::top(p.path.0[0] as usize - from + to), ..p.clone() };
        s.sel = Selection::caret(shift(&at));
        s.page_hint = page;
    }
    s.touch();
    // The text it stands by may have moved as the frame left its place: by how much is seen once it is laid out.
    if f.v_rel == Anchor::Paragraph {
        let (at, layout) = (s.sel.focus.clone(), s.layout());
        let off = stands(&s.doc, &layout, &at, page).filter(|n| n.page == page).map_or(0., |n| y - n.rect.y);
        if off.abs() > 0.5 {
            f.y += off;
            let (from, to, _) = run_at(&s.doc, &at).ok_or_else(none)?;
            paragraphs(s, at.story, from, to, &|p| p.frame = Some(f.written(p.frame.as_deref())))?;
        }
    }
    Ok(())
}

/// A drop cap taken off: its letter as those after it are.
fn uncap(s: &mut Session, at: &Pos) -> Result<(), CmdError> {
    let para = s.doc.para_mut(at.story, &at.path)?;
    if para.props.drop_cap.take().is_some() {
        para.props.frame = None;
        let n = para.text.chars().next().map_or(0, char::len_utf8);
        let next = para.props_of_char(n).clone();
        if n > 0 && n < para.len() {
            para.format(0, n, &|c| (c.size, c.position) = (next.size, next.position))?;
        }
        para.touch();
    }
    Ok(())
}

/// The first letter of a paragraph dropped through so many of its lines, as Word sets one: its ink as tall as from the top of the first line's type to the last line's foot, on a line exactly so many lines tall.
fn cap(s: &mut Session, at: &Pos, lines: u8, margin: bool) -> Result<(), CmdError> {
    let first = s.doc.para_at(at).and_then(|p| p.text.chars().next().filter(|c| p.text.len() > c.len_utf8() && !c.is_whitespace() && !c.is_control() && *c != OBJ));
    let Some(first) = first else { return Err(CmdError::Disabled("the paragraph begins with no letter".into())) };
    s.touch();
    let layout = s.layout();
    let laid = layout.index.get(&(at.story, at.path.clone())).and_then(|at| at.first()).and_then(|(page, item)| {
        let p = layout.pages.get(*page)?;
        p.items.get(*item).or_else(|| p.header.get(*item)).or_else(|| p.footer.get(*item))
    });
    let measured = || {
        let Some(Placed::Lines { para, .. }) = laid else { return None };
        let line = para.lines.first()?;
        let c = para.clusters.iter().find(|c| c.start == 0 && c.g1 > c.g0)?;
        let (glyph, style) = (para.glyphs.get(c.g0 as usize)?, para.styles.get(c.style as usize)?);
        let ink = wordcraft_fonts::FontDb::global().outline(&style.face, glyph.gid);
        let b = wordcraft_layout::kurbo::Shape::bounding_box(&*ink);
        let em = style.face.upem.max(1.) as f32;
        // How much of it stands over the line it is written on, and how much hangs under it, by its size.
        let (over, under) = (-(b.y0 as f32) / em, b.y1 as f32 / em);
        let n = f32::from(lines);
        let height = ((n * line.height * 20.) + 0.01).floor() / 20.;
        let size = ((n - 1.) * line.height + style.size - style.descent) / (over + under);
        let size = (size * 2.).round() / 2.;
        let foot = (n - 1.) * line.height + line.baseline - line.top;
        let position = ((height * 0.8 - foot + under * size) * 2.).round() / 2.;
        (size.is_finite() && over + under > 0.02).then_some((size.clamp(1., 1638.), position, height))
    };
    let Some((size, position, height)) = measured() else { return Err(CmdError::Disabled("the letter has no outline".into())) };
    let para = s.doc.para_mut(at.story, &at.path)?;
    para.format(0, first.len_utf8(), &|c| (c.size, c.position) = (Some(size), Some(position)))?;
    para.props.drop_cap = Some(lines);
    para.props.frame = Some(Cap { height, h_space: 3., margin }.written(lines));
    para.touch();
    Ok(())
}

impl WordPane {
    /// The frame the caret is in.
    pub(super) fn frame_here(&self) -> Option<Frame> {
        run_at(&self.session.doc, &self.session.sel.focus).map(|r| r.2)
    }

    pub(super) fn frame_stands(&self, layout: &DocLayout) -> Option<Stands> {
        stands(&self.session.doc, layout, &self.session.sel.focus, self.session.page_hint)
    }

    fn frame_locked(&self) -> bool {
        self.session.doc.para_at(&self.session.sel.focus).and_then(|p| p.props.framed("anchorLock")).is_some_and(|l| matches!(l, "1" | "true" | "on"))
    }

    pub(super) fn frame_page(&self) -> Vec<Set<Self>> {
        let Some(f) = self.frame_here() else { return Vec::new() };
        let to = |with: Value, icon: &'static str, words: &'static str, on: bool| row_on("frame.format", with, icon, t(words), on);
        let across = |a: FloatAlign, key: &str, icon: &'static str, words: &'static str| to(json!({ "xAlign": key }), icon, words, f.h_align == Some(a));
        let down = |a: FloatAlign, key: &str, icon: &'static str, words: &'static str| to(json!({ "yAlign": key }), icon, words, f.v_align == Some(a));
        let tall = f.height.map(|h| h.1);
        let now = self.laid.borrow().as_ref().and_then(|l| self.frame_stands(l)).map_or(72., |s| s.rect.h);
        let high = f.height.map_or(now, |h| h.0);
        vec![
            named(Hue::Lay, vec![
                menu("word-frame-wrap", "icons/text-wrap.svg", phrase("Text Wrapping"), vec![
                    to(json!({"wrap": "around"}), "icons/text-wrap.svg", phrase("Around"), f.beside == Beside::Around),
                    to(json!({"wrap": "notBeside"}), "icons/line-height.svg", phrase("Top and Bottom"), f.beside == Beside::Not),
                    to(json!({"wrap": "none"}), "icons/ban.svg", phrase("None"), f.beside == Beside::Over),
                ]),
                menu("word-frame-across", "icons/arrows-horizontal.svg", phrase("Horizontal Position"), vec![
                    across(FloatAlign::Start, "left", "icons/align-box-left-middle.svg", phrase("Left")),
                    across(FloatAlign::Center, "center", "icons/align-box-center-middle.svg", phrase("Center")),
                    across(FloatAlign::End, "right", "icons/align-box-right-middle.svg", phrase("Right")),
                    across(FloatAlign::Inside, "inside", "icons/book-open.svg", phrase("Inside|page")),
                    across(FloatAlign::Outside, "outside", "icons/book.svg", phrase("Outside|page")),
                    Entry::Rule,
                    Entry::Note(t("Relative to").into()),
                    to(json!({"hAnchor": "margin"}), "icons/box-margin.svg", phrase("Margin"), f.h_rel == Anchor::Margin),
                    to(json!({"hAnchor": "page"}), "icons/file.svg", phrase("Page"), f.h_rel == Anchor::Page),
                    to(json!({"hAnchor": "text"}), "icons/columns-2.svg", phrase("Column|page"), f.h_rel == Anchor::Column),
                ]).short(phrase("Horizontal")),
                menu("word-frame-down", "icons/arrows-vertical.svg", phrase("Vertical Position"), vec![
                    down(FloatAlign::Start, "top", "icons/layout-align-top.svg", phrase("Top")),
                    down(FloatAlign::Center, "center", "icons/align-box-center-middle.svg", phrase("Center")),
                    down(FloatAlign::End, "bottom", "icons/layout-align-bottom.svg", phrase("Bottom")),
                    Entry::Rule,
                    Entry::Note(t("Relative to").into()),
                    to(json!({"vAnchor": "margin"}), "icons/box-margin.svg", phrase("Margin"), f.v_rel == Anchor::Margin),
                    to(json!({"vAnchor": "page"}), "icons/file.svg", phrase("Page"), f.v_rel == Anchor::Page),
                    to(json!({"vAnchor": "text"}), "icons/paragraph.svg", phrase("Paragraph"), f.v_rel == Anchor::Paragraph),
                ]).short(phrase("Vertical")),
                call("word-frame-place", "icons/layout-grid.svg", phrase("Position…"), |this: &mut Self, w, cx| this.ask(Asked::FramePlace, Some("word-frame-place"), w, cx)).short(phrase("Position")),
            ]),
            named(Hue::Data, vec![
                call("word-frame-size", "icons/dimensions.svg", phrase("Size…"), |this: &mut Self, w, cx| this.ask(Asked::FrameSize, Some("word-frame-size"), w, cx)).short(phrase("Size")),
                menu("word-frame-tall", "icons/arrow-autofit-height.svg", phrase("Height"), vec![
                    to(json!({"height": null}), "icons/arrow-autofit-height.svg", phrase("Auto|height"), tall.is_none()),
                    to(json!({"height": high, "exact": false}), "icons/arrow-down.svg", phrase("At Least"), tall == Some(false)),
                    to(json!({"height": high, "exact": true}), "icons/ruler-2.svg", phrase("Exactly"), tall == Some(true)),
                ]),
                call("word-frame-air", "icons/box-padding.svg", phrase("Distance from Text"), |this: &mut Self, w, cx| this.ask(Asked::FrameAir, Some("word-frame-air"), w, cx)),
            ]),
            set(Hue::Plain, vec![
                does("word-frame-lock", "icons/lock.svg", phrase("Lock Anchor"), "frame.format", json!({"lock": !self.frame_locked()})).lit(self.frame_locked()),
                does("word-frame-gone", "icons/trash.svg", phrase("Remove Frame"), "frame.remove", json!({})),
            ]),
        ]
    }

    /// The fields of a frame's cards, in points; a length it has not is empty.
    pub(super) fn frame_lengths(&self, what: &Asked) -> [Option<f32>; 2] {
        let Some(f) = self.frame_here() else { return [None; 2] };
        match what {
            Asked::FrameSize => [f.width, f.height.map(|h| h.0)],
            Asked::FramePlace => [f.h_align.is_none().then_some(f.x), f.v_align.is_none().then_some(f.y)],
            _ => [Some(f.h_space), Some(f.v_space)],
        }
    }

    /// What was typed in one of them.
    pub(super) fn frame_said(&mut self, what: &Asked, a: Option<f64>, b: Option<f64>, cx: &mut Context<Self>) {
        let was = self.frame_lengths(what);
        let mut with = serde_json::Map::new();
        let keys = match what {
            Asked::FrameSize => ["width", "height"],
            Asked::FramePlace => ["x", "y"],
            _ => ["hSpace", "vSpace"],
        };
        for ((key, now), was) in keys.into_iter().zip([a, b]).zip(was) {
            let same = match (now, was) {
                (Some(n), Some(w)) => (n as f32 - w).abs() < 0.2,
                (None, None) => true,
                _ => false,
            };
            // A size taken out is as large as what is in it; a place taken out stays.
            if !same && (now.is_some() || matches!(what, Asked::FrameSize)) {
                with.insert(key.into(), json!(now));
            }
        }
        if !with.is_empty() {
            self.run("frame.format", Value::Object(with), cx);
        }
    }

    /// The frame let go of, moved or drawn another size.
    pub(super) fn frame_dropped(&mut self, page: usize, was: Rect, now: Rect, sized: bool, cx: &mut Context<Self>) {
        let layout = self.session.layout();
        let Some(st) = self.frame_stands(&layout) else { return };
        let ((dx, dw), (dy, dh)) = ((st.rect.x - st.outer.x, st.outer.w - st.rect.w), (st.rect.y - st.outer.y, st.outer.h - st.rect.h));
        if sized {
            let mut with = json!({ "width": (now.w - dw).max(7.2) });
            if (now.h - was.h).abs() > 0.5 {
                with["height"] = json!((now.h - dh).max(7.2));
            }
            self.run_to("frame.format", with, Some(View::Stays), cx);
            if (now.x, now.y) != (was.x, was.y) {
                self.session.join_next_undo();
                self.run_to("frame.move", json!({"x": now.x + dx, "y": now.y + dy, "page": page}), Some(View::Stays), cx);
            }
        } else {
            self.run_to("frame.move", json!({"x": now.x + dx, "y": now.y + dy, "page": page}), Some(View::Stays), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use super::{run_at, stands};
    use serde_json::json;
    use wordcraft_doc::frame::Beside;
    use wordcraft_doc::para::{Anchor, FloatAlign};
    use wordcraft_doc::{Document, Path, Pos};
    use wordcraft_engine::{Selection, Session};

    fn letter() -> Session {
        let words = "The kiln is hot and the wood is dry, and the pots stand in their rows. ".repeat(8);
        let mut s = own::session(Document::from_text(&format!("{words}\nA note in a frame.\n{words}\n{words}")));
        s.sel = Selection::caret(Pos::body(1, 3));
        s
    }

    /// Every word stands where Word put it, the frame's and those round it: `tests/files/frames` has a file for each kind of frame, and in `word.txt` the first word of every line of Word 16.118's own PDF of it (page, left edge, foot of the letters).
    #[test]
    fn frames_stand_where_word_has_them() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/frames");
        if !wordcraft_fonts::FontDb::global().has_family("Arial") {
            return;
        }
        let said = std::fs::read_to_string(folder.join("word.txt")).unwrap();
        let mut far = Vec::new();
        for one in said.split("# ").filter(|o| !o.trim().is_empty()) {
            let (name, lines) = one.split_once('\n').unwrap();
            let doc = wordcraft_docx::read(&std::fs::read(folder.join(format!("{name}.docx"))).unwrap()).unwrap();
            let layout = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
            let mut places = std::collections::HashMap::new();
            for path in doc.para_paths(wordcraft_doc::StoryRef::Body) {
                let text = &doc.para(wordcraft_doc::StoryRef::Body, &path).unwrap().text;
                for word in text.split(' ').filter(|w| !w.is_empty()) {
                    places.insert(word.to_string(), Pos { story: wordcraft_doc::StoryRef::Body, path: path.clone(), off: word.as_ptr() as usize - text.as_ptr() as usize });
                }
            }
            for line in lines.lines() {
                let [page, x, y, word] = line.split(' ').collect::<Vec<_>>()[..] else { continue };
                let Some(pos) = places.get(word) else { continue };
                let (page, x, y) = (page.parse::<usize>().unwrap() - 1, x.parse::<f32>().unwrap(), y.parse::<f32>().unwrap());
                match layout.caret_on(pos, page) {
                    Some(c) if c.page == page && (c.x - x).abs() < 1.6 && (c.top + c.height - y).abs() < 1.8 => {}
                    c => far.push(format!("{name}: {word} is at {page} {x} {y} in Word and here at {:?}", c.map(|c| (c.page, c.x, c.top + c.height)))),
                }
            }
        }
        assert!(far.is_empty(), "{} words are elsewhere:\n{}", far.len(), far.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    }

    /// Put in, set, moved and taken off, each a step of undo, and in the file as Word has it.
    #[test]
    fn a_frame_is_made_changed_and_taken_off() {
        let mut s = letter();
        let plain = s.doc.clone();
        s.run("frame.insert", &json!({})).unwrap();
        let at = s.sel.focus.clone();
        let layout = s.layout();
        let there = stands(&s.doc, &layout, &at, 0).expect("it stands on the page");
        assert!((there.rect.w - 144.).abs() < 0.1 && there.rect.h > 10.);
        // The text after it begins beside it.
        let beside = layout.caret_on(&Pos::body(2, 0), 0).unwrap();
        assert!(beside.x > there.rect.right() && (beside.top - there.rect.y).abs() < 1., "{} {:?}", beside.x, there.rect);
        s.run("frame.format", &json!({"width": 200, "height": 60, "exact": true, "hAnchor": "page", "vAnchor": "page", "xAlign": "right", "y": 300, "wrap": "notBeside", "vSpace": 6, "lock": true})).unwrap();
        let again = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
        let (from, to, f) = run_at(&again, &Pos::body(1, 0)).expect("a frame in the file");
        assert_eq!((from, to, f.width, f.height, f.beside), (1, 2, Some(200.), Some((60., true)), Beside::Not));
        assert_eq!((f.h_rel, f.v_rel, f.h_align, f.y, f.v_space), (Anchor::Page, Anchor::Page, Some(FloatAlign::End), 300., 6.));
        assert_eq!(again.para(wordcraft_doc::StoryRef::Body, &Path::top(1)).unwrap().props.framed("anchorLock"), Some("1"));
        // Its corner where it is put, by whatever it is measured from.
        for (h, v) in [("page", "page"), ("margin", "margin"), ("text", "text")] {
            s.run("frame.format", &json!({"hAnchor": h, "vAnchor": v})).unwrap();
            s.run("frame.move", &json!({"x": 250, "y": 200, "page": 0})).unwrap();
            let layout = s.layout();
            let r = stands(&s.doc, &layout, &s.sel.focus.clone(), 0).unwrap().rect;
            assert!((r.x - 250.).abs() < 0.6 && (r.y - 200.).abs() < 1., "{h} {v}: {r:?}");
        }
        s.run("frame.remove", &json!({})).unwrap();
        assert!(run_at(&s.doc, &at).is_none());
        assert_eq!(s.doc.para(wordcraft_doc::StoryRef::Body, &Path::top(1)).unwrap().props, plain.para(wordcraft_doc::StoryRef::Body, &Path::top(1)).unwrap().props);
        for _ in 0..12 {
            let _ = s.run("edit.undo", &json!({}));
        }
        assert_eq!(s.doc.body, plain.body);
    }

    /// Carried to another page it goes to the text there.
    #[test]
    fn a_frame_goes_to_another_page_with_the_text() {
        let mut s = letter();
        s.sel = Selection::caret(s.doc.end_of(wordcraft_doc::StoryRef::Body));
        for _ in 0..30 {
            s.run("text.newParagraph", &json!({})).unwrap();
            s.run("text.insert", &json!({"text": "More of the kiln and of its fire. ".repeat(9)})).unwrap();
        }
        s.sel = Selection::caret(Pos::body(1, 3));
        s.run("frame.insert", &json!({})).unwrap();
        s.run("frame.move", &json!({"x": 300, "y": 400, "page": 1})).unwrap();
        let (at, layout) = (s.sel.focus.clone(), s.layout());
        let st = stands(&s.doc, &layout, &at, 1).unwrap();
        assert_eq!((st.page, st.rect.x.round(), st.rect.y.round()), (1, 300., 400.));
        assert!(at.path.0[0] > 1 && s.doc.para_at(&at).unwrap().text.starts_with("A note"));
    }

    /// Words of several paragraphs in one frame, a word in it found, written in and chosen where it stands.
    #[test]
    fn a_frames_words_are_written_where_they_stand() {
        let mut s = letter();
        s.run("frame.insert", &json!({})).unwrap();
        s.run("frame.format", &json!({"xAlign": "right", "hAnchor": "margin"})).unwrap();
        s.sel = Selection::caret(s.doc.para_at(&Pos::body(1, 0)).map(|p| Pos::body(1, p.len())).unwrap());
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "And a second line of it."})).unwrap();
        assert_eq!(run_at(&s.doc, &s.sel.focus).map(|r| (r.0, r.1)), Some((1, 3)));
        let layout = s.layout();
        let room = stands(&s.doc, &layout, &s.sel.focus.clone(), 0).unwrap().rect;
        let caret = layout.caret_on(&s.sel.focus, 0).unwrap();
        assert!(room.contains(wordcraft_geom::Point::new(caret.x, caret.top + 2.)), "{room:?} {} {}", caret.x, caret.top);
        // A press there is on those words.
        let hit = layout.hit(0, caret.x - 2., caret.top + 5., wordcraft_doc::StoryRef::Body).unwrap();
        assert_eq!(hit.path, Path::top(2));
    }

    /// A drop cap is made by Word's own measures: these are the ones Word gave the same letters (`p3`, December 2026).
    #[test]
    fn a_drop_cap_is_as_word_makes_it() {
        for (face, size, lines, spacing, word) in [("Arial", 10., 3, None, (59.5, -5., 34.45)), ("Times New Roman", 12., 3, None, (80.5, -4.5, 41.35)), ("Times New Roman", 10., 3, Some(20.), (104., -6.5, 60.)), ("Arial", 12., 4, None, (98., -8.5, 55.15))] {
            // Word's numbers are those of its own faces.
            if !wordcraft_fonts::FontDb::global().has_family(face) {
                continue;
            }
            let mut s = own::session(Document::from_text(&"w and then the words of a paragraph that is long enough for it. ".repeat(6)));
            s.run("select.all", &json!({})).unwrap();
            s.run("format.font", &json!({ "name": face })).unwrap();
            s.run("format.size", &json!({ "size": size })).unwrap();
            s.run("para.lineSpacing", &json!({"value": 1.0})).unwrap();
            let para = s.doc.para_mut(wordcraft_doc::StoryRef::Body, &Path::top(0)).unwrap();
            para.props.line_spacing = Some(spacing.map_or(wordcraft_doc::props::LineSpacing::Multiple(1.), wordcraft_doc::props::LineSpacing::Exactly));
            para.touch();
            s.sel = Selection::caret(Pos::body(0, 5));
            let plain = s.doc.clone();
            s.run("insert.dropCap", &json!({ "lines": lines })).unwrap();
            let of = |d: &Document| {
                let p = d.para(wordcraft_doc::StoryRef::Body, &Path::top(0)).unwrap();
                let cap = wordcraft_doc::frame::Cap::of(&p.props).expect("a cap");
                (p.props_of_char(0).size.unwrap(), p.props_of_char(0).position.unwrap(), cap.height, cap.margin)
            };
            let near = |(a, b, c, _): (f32, f32, f32, bool)| (a - word.0).abs() <= 0.5 && (b - word.1).abs() <= 0.5 && (c - word.2).abs() <= 0.11;
            assert!(near(of(&s.doc)), "{face} {size} {lines}: {:?} is {word:?} in Word", of(&s.doc));
            // In the file, and whole again after it.
            let again = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
            assert_eq!(of(&again), of(&s.doc));
            s.run("insert.dropCap", &json!({"lines": 3, "kind": "margin"})).unwrap();
            assert!(of(&s.doc).3);
            // A frame round the paragraph takes it off.
            let capped = s.doc.clone();
            s.run("frame.insert", &json!({})).unwrap();
            let p = s.doc.para(wordcraft_doc::StoryRef::Body, &Path::top(0)).unwrap();
            assert_eq!((p.props.drop_cap, p.props_of_char(0).size), (None, p.props_of_char(1).size));
            s.doc = capped;
            s.run("insert.dropCap", &json!({"lines": 0})).unwrap();
            assert_eq!(s.doc.body[0].as_para().unwrap().props, plain.body[0].as_para().unwrap().props);
        }
    }
}
