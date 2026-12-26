//! Drawings more than one at a time: chosen together with ⇧, carried, lined up, set apart evenly,
//! made one and let go of again; which lies over which; and the list of them all, where each is
//! found, named and hidden. The first chosen is the engine's selection, the rest its
//! `also_selected`.

use wordcraft_doc::para::{Anchor, Float, FloatAlign, Wrap, OBJ};
use wordcraft_doc::{InlineObject, StoryRef};
use wordcraft_engine::cmd::objects;
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Selection, Session};
use wordcraft_geom::Rect;

use super::tray::{Held, Line, Lists};
use super::*;
use crate::menu::Entry;
use crate::ribbon::{menu, row, Tool};

/// What drawings are lined up by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum By {
    Page,
    #[default]
    Margin,
    Each,
}

impl By {
    fn key(self) -> &'static str {
        match self { By::Page => "page", By::Margin => "margin", By::Each => "objects" }
    }
}

fn spec(id: &str) -> Option<CommandSpec> {
    static THEIRS: std::sync::LazyLock<wordcraft_engine::Registry> = std::sync::LazyLock::new(wordcraft_engine::cmd::registry);
    THEIRS.get(id).cloned()
}

/// The engine's own, for a chart and a diagram too: it held them in the words, as it once wrote
/// neither.
fn for_all(id: &'static str) -> Option<CommandSpec> {
    Some(CommandSpec { enabled: drawing_chosen, ..spec(id)? })
}

pub(super) fn specs() -> Vec<CommandSpec> {
    let mut all: Vec<CommandSpec> = ["arrange.wrap", "arrange.wrapText", "arrange.position", "arrange.moveWithText", "arrange.nudge"].into_iter().filter_map(for_all).collect();
    all.extend([
        CommandSpec::new("arrange.bounds", "Move or Resize", "Layout › Arrange", bounds).params(r#"{"width"?: pt, "height"?: pt, "x"?: pt, "y"?: pt, "page"?: n}"#).when(drawing_chosen),
        CommandSpec::new("arrange.align", "Align", "Layout › Arrange", align).params(r#"{"value": "left|center|right|top|middle|bottom", "to"?: "page|margin|objects"}"#).when(drawing_chosen),
        CommandSpec::new("arrange.distribute", "Distribute", "Layout › Arrange", distribute).params(r#"{"axis": "horizontal|vertical", "to"?: "page|margin|objects"}"#).when(several_chosen),
        CommandSpec::new("arrange.moveAll", "Move", "Layout › Arrange", move_all).params(r#"{"dx": pt, "dy": pt}"#).when(drawing_chosen),
        CommandSpec::new("arrange.order", "Order", "Layout › Arrange", order).params(r#"{"to": "front|back|forward|backward"}"#).when(drawing_chosen),
        CommandSpec::new("object.name", "Rename", "Layout › Arrange › Selection Pane", |s, v| {
            let name = p::req_str(v, "name")?.trim().chars().take(255).collect::<String>();
            on_float(s, v, |f| f.name = name.clone())
        })
        .params(r#"{"pos": Pos, "name": string}"#),
        CommandSpec::new("object.hide", "Hide", "Layout › Arrange › Selection Pane", |s, v| {
            let to = p::bool(v, "value").unwrap_or(true);
            on_float(s, v, |f| f.hidden = to)
        })
        .params(r#"{"pos": Pos, "value": bool}"#),
        CommandSpec::new("object.hideAll", "Hide All", "Layout › Arrange › Selection Pane", |s, v| {
            let to = p::bool(v, "value").unwrap_or(true);
            for pos in everything(s) {
                float_at(s, &pos, |f| f.hidden = to && f.wrap != Wrap::Inline)?;
            }
            Ok(json!({}))
        })
        .params(r#"{"value": bool}"#),
    ]);
    all
}

fn drawing_chosen(s: &Session) -> Option<&'static str> {
    if objects::selected(s).is_some() { None } else { Some("select a drawing first") }
}

fn several_chosen(s: &Session) -> Option<&'static str> {
    if objects::picked_objects(s).len() > 1 { None } else { Some("select two or more drawings first") }
}

/// The drawings chosen, or the one the caret is beside.
fn chosen(s: &Session) -> Vec<Pos> {
    let picks = objects::picked_objects(s);
    if picks.is_empty() { objects::selected(s).map(|(pos, _)| pos).into_iter().collect() } else { picks }
}

pub(super) fn at(s: &Session, pos: &Pos) -> Option<InlineObject> {
    s.doc.para_at(pos)?.object_at(pos.off).filter(|o| o.is_drawing()).cloned()
}

fn float_at(s: &mut Session, pos: &Pos, f: impl FnOnce(&mut Float)) -> Result<(), CmdError> {
    let p = s.doc.para_mut(pos.story, &pos.path)?;
    if let Some(float) = p.object_at_mut(pos.off).and_then(InlineObject::float_mut) {
        f(float);
    }
    p.touch();
    Ok(())
}

fn on_float(s: &mut Session, v: &Value, f: impl FnOnce(&mut Float)) -> CmdResult {
    let pos = wordcraft_engine::cmd::parse_pos(&v["pos"]).ok_or_else(|| CmdError::Params("`pos` is required".into()))?;
    float_at(s, &pos, f)?;
    Ok(json!({}))
}

pub(super) fn chosen_whole(pos: &Pos) -> Selection {
    Selection { anchor: pos.clone(), focus: Pos { off: pos.off + OBJ.len_utf8(), ..pos.clone() } }
}

/// Where a drawing stands on its page, turned as it is.
fn stands(s: &mut Session, pos: &Pos) -> Option<(usize, Rect)> {
    let hint = s.page_hint;
    s.layout().object(pos, hint).map(|o| (o.page, o.bounds()))
}

/// Moved and made larger; a chart and a diagram are laid out anew at their size.
fn bounds(s: &mut Session, v: &Value) -> CmdResult {
    let theirs = spec("arrange.bounds").ok_or_else(|| CmdError::Unknown("arrange.bounds".into()))?;
    let out = (theirs.run)(s, v)?;
    if let Some((pos, InlineObject::Graphic { .. })) = objects::object_selection(s).map(|(p, o)| (p, o.clone())) {
        let theme = s.doc.settings.theme_colors.clone();
        let p = s.doc.para_mut(pos.story, &pos.path)?;
        if let Some(o) = p.object_at_mut(pos.off) {
            wordcraft_engine::cmd::chart::redraw(o, &theme);
            wordcraft_engine::cmd::smart_art::redraw(o, &theme);
        }
        p.touch();
    }
    Ok(out)
}

/// Runs a command of the engine's on one drawing of several, the choice of them all kept.
fn on_one(s: &mut Session, id: &str, pos: &Pos, v: &Value) -> Result<(), CmdError> {
    let run = spec(id).ok_or_else(|| CmdError::Unknown(id.into()))?.run;
    let (sel, also) = (s.sel.clone(), std::mem::take(&mut s.also_selected));
    s.sel = chosen_whole(pos);
    let done = run(s, v).map(drop);
    (s.sel, s.also_selected) = (sel, also);
    done
}

/// Every drawing chosen by so much. One in the words stays in them.
fn move_all(s: &mut Session, v: &Value) -> CmdResult {
    let (dx, dy) = (p::f32(v, "dx").unwrap_or(0.), p::f32(v, "dy").unwrap_or(0.));
    for pos in chosen(s) {
        if at(s, &pos).is_some_and(|o| o.is_floating()) {
            on_one(s, "arrange.nudge", &pos, &json!({"dx": dx, "dy": dy}))?;
            s.touch();
        }
    }
    Ok(json!({}))
}

/// The page or its margins, on the page the first drawing stands on.
fn room(s: &mut Session, page: usize, to: &str) -> Rect {
    let layout = s.layout();
    let Some(p) = layout.pages.get(page) else { return Rect::new(0., 0., 612., 792.) };
    if to == "page" { Rect::new(0., 0., p.w, p.h) } else { p.body }
}

/// The drawings chosen that stand free of the words, with where they are.
fn free(s: &mut Session) -> Vec<(Pos, usize, Rect)> {
    let picks = chosen(s);
    let loose: Vec<Pos> = picks.into_iter().filter(|pos| at(s, pos).is_some_and(|o| o.is_floating())).collect();
    loose.into_iter().filter_map(|pos| stands(s, &pos).map(|(page, r)| (pos, page, r))).collect()
}

fn align(s: &mut Session, v: &Value) -> CmdResult {
    let value = p::str(v, "value").unwrap_or("center");
    let level = matches!(value, "left" | "center" | "right");
    if !level && !matches!(value, "top" | "middle" | "bottom") {
        return Err(CmdError::Params(format!("unknown `value` `{value}`")));
    }
    // One in the words is let out of them first, as Word does.
    for pos in chosen(s) {
        if at(s, &pos).is_some_and(|o| !o.is_floating()) {
            float_at(s, &pos, |f| (f.wrap, f.dist) = (Wrap::Square, if f.dist == 0. { 9. } else { f.dist }))?;
        }
    }
    s.touch();
    let all = free(s);
    let to = p::str(v, "to").unwrap_or(if all.len() > 1 { "objects" } else { "margin" });
    if to != "objects" || all.len() < 2 {
        // By the page or its margins, which the file says as such.
        let how = match value { "left" | "top" => FloatAlign::Start, "right" | "bottom" => FloatAlign::End, _ => FloatAlign::Center };
        let from = if to == "page" { Anchor::Page } else { Anchor::Margin };
        for (pos, ..) in all {
            float_at(s, &pos, |f| if level { (f.h_rel, f.h_align, f.x) = (from, Some(how), 0.) } else { (f.v_rel, f.v_align, f.y) = (from, Some(how), 0.) })?;
        }
        return Ok(json!({}));
    }
    let whole = all.iter().map(|a| a.2).reduce(|a, b| a.union(&b)).unwrap_or_default();
    for (pos, _, r) in all {
        let (dx, dy) = match value {
            "left" => (whole.x - r.x, 0.),
            "center" => (whole.x + whole.w / 2. - r.x - r.w / 2., 0.),
            "right" => (whole.x + whole.w - r.x - r.w, 0.),
            "top" => (0., whole.y - r.y),
            "middle" => (0., whole.y + whole.h / 2. - r.y - r.h / 2.),
            _ => (0., whole.y + whole.h - r.y - r.h),
        };
        on_one(s, "arrange.nudge", &pos, &json!({"dx": dx, "dy": dy}))?;
        s.touch();
    }
    Ok(json!({}))
}

/// The room between each two of them made the same.
fn distribute(s: &mut Session, v: &Value) -> CmdResult {
    let level = p::str(v, "axis").unwrap_or("horizontal") != "vertical";
    let mut all = free(s);
    let to = p::str(v, "to").unwrap_or("objects");
    if all.len() < if to == "objects" { 3 } else { 2 } {
        return Err(CmdError::Failed("three drawings or more are set apart evenly".into()));
    }
    let of = |r: &Rect| if level { (r.x, r.w) } else { (r.y, r.h) };
    all.sort_by(|a, b| of(&a.2).0.total_cmp(&of(&b.2).0));
    let page = all[0].1;
    let whole = if to == "objects" { all.iter().map(|a| a.2).reduce(|a, b| a.union(&b)).unwrap_or_default() } else { room(s, page, to) };
    let (from, long) = of(&whole);
    let gap = (long - all.iter().map(|a| of(&a.2).1).sum::<f32>()) / (all.len() - 1) as f32;
    let mut next = from;
    for (pos, _, r) in all {
        let by = next - of(&r).0;
        next += of(&r).1 + gap;
        on_one(s, "arrange.nudge", &pos, &if level { json!({"dx": by, "dy": 0}) } else { json!({"dx": 0, "dy": by}) })?;
        s.touch();
    }
    Ok(json!({}))
}

/// The drawings of the body, or of the header the caret is in, as they stand in the words.
pub(super) fn everything(s: &Session) -> Vec<Pos> {
    let host = match s.sel.focus.story {
        StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, wordcraft_doc::PartKind::Header | wordcraft_doc::PartKind::Footer)) => s.sel.focus.story,
        _ => StoryRef::Body,
    };
    s.doc.para_paths(host).into_iter().flat_map(|path| {
        let offs: Vec<usize> = s.doc.para(host, &path).map(|p| p.object_offsets().into_iter().filter(|off| p.object_at(*off).is_some_and(InlineObject::is_drawing)).collect()).unwrap_or_default();
        offs.into_iter().map(move |off| Pos { story: host, path: path.clone(), off })
    }).collect()
}

/// The same from the lowest up: those behind the words, those in them, and those before them.
fn from_below(s: &Session) -> Vec<Pos> {
    let mut all: Vec<(u8, i64, usize, Pos)> = everything(s).into_iter().enumerate().filter_map(|(ix, pos)| {
        let o = at(s, &pos)?;
        let f = o.frame()?.2;
        let layer = match f.wrap { Wrap::BehindText => 0, Wrap::Inline => 1, _ => 2 };
        Some((layer, if f.z > 0 { f.z } else { i64::MAX }, ix, pos))
    }).collect();
    all.sort();
    all.into_iter().map(|a| a.3).collect()
}

/// What is chosen over or under the others that stand free as it does.
fn order(s: &mut Session, v: &Value) -> CmdResult {
    let to = p::str(v, "to").unwrap_or("forward");
    let picks = chosen(s);
    let layer = |s: &Session, pos: &Pos| at(s, pos).and_then(|o| o.frame().map(|f| f.2.wrap)).filter(|w| *w != Wrap::Inline).map(|w| w == Wrap::BehindText);
    let under = picks.first().and_then(|pos| layer(s, pos)).ok_or_else(|| CmdError::Disabled("a drawing in the words lies in them".into()))?;
    let mut row: Vec<Pos> = from_below(s).into_iter().filter(|pos| layer(s, pos) == Some(under)).collect();
    let moved = |row: &mut Vec<Pos>, up: bool, whole: bool| {
        let mine: Vec<Pos> = row.iter().filter(|pos| picks.contains(pos)).cloned().collect();
        if whole {
            row.retain(|pos| !mine.contains(pos));
            let to = if up { row.len() } else { 0 };
            row.splice(to..to, mine);
            return;
        }
        let steps: Vec<usize> = if up { (0..row.len().saturating_sub(1)).rev().collect() } else { (1..row.len()).collect() };
        for i in steps {
            let j = if up { i + 1 } else { i - 1 };
            if mine.contains(&row[i]) && !mine.contains(&row[j]) {
                row.swap(i, j);
            }
        }
    };
    moved(&mut row, matches!(to, "front" | "forward"), matches!(to, "front" | "back"));
    // Word's own first number, and its step.
    for (i, pos) in row.iter().enumerate() {
        float_at(s, pos, |f| f.z = 251_659_264 + 1024 * i as i64)?;
    }
    Ok(json!({}))
}

impl WordPane {
    /// Every drawing chosen, the first of them first.
    pub(super) fn picks(&self) -> Vec<Pos> {
        objects::picked_objects(&self.session)
    }

    /// One more drawing chosen beside what is, or let go of. False where none is chosen yet.
    pub(super) fn pick_more(&mut self, at: &Pos, cx: &mut Context<Self>) -> bool {
        let picks = self.picks();
        if picks.is_empty() {
            return false;
        }
        if picks.first() == Some(at) {
            // The first let go of, the next is the first.
            let Some(next) = picks.get(1).cloned() else { return true };
            let rest = picks[2..].to_vec();
            self.session.sel = chosen_whole(&next);
            self.session.also_selected = rest;
        } else {
            let _ = self.session.run("select.addObject", &json!({ "pos": at }));
        }
        self.after_with(View::Stays, cx);
        true
    }

    /// A command on what is chosen where that is several drawings: on each, in one step of undo.
    pub(super) fn run_on_several(&mut self, id: &str, params: &Value) -> Option<bool> {
        let picks = self.picks();
        if picks.len() < 2 {
            return None;
        }
        if matches!(id, "text.delete" | "text.backspace") {
            let mut from_last = picks;
            from_last.sort();
            self.session.close_typing();
            self.session.checkpoint("Delete");
            for pos in from_last.iter().rev() {
                let _ = self.session.doc.delete_range(pos, &Pos { off: pos.off + OBJ.len_utf8(), ..pos.clone() });
            }
            self.session.also_selected.clear();
            self.session.sel = Selection::caret(self.session.doc.clamp(&from_last[0]));
            self.session.touch();
            return Some(true);
        }
        let each = (id.starts_with("shape.") && id != "shape.link") || id.starts_with("picture.") || matches!(id, "arrange.wrap" | "arrange.wrapText" | "arrange.rotate" | "arrange.rotation" | "arrange.moveWithText");
        if !each {
            // These choose for themselves what they are about.
            let keeps = matches!(id, "arrange.align" | "arrange.distribute" | "arrange.moveAll" | "arrange.order");
            let done = keeps.then(|| self.session.run(id, params).is_ok());
            if done == Some(true) {
                (self.session.sel, self.session.also_selected) = (chosen_whole(&picks[0]), picks[1..].to_vec());
            }
            return done;
        }
        let mut any = false;
        for pos in &picks {
            self.session.sel = chosen_whole(pos);
            if any {
                self.session.join_next_undo();
            }
            any |= self.session.run(id, params).is_ok();
        }
        (self.session.sel, self.session.also_selected) = (chosen_whole(&picks[0]), picks[1..].to_vec());
        Some(any)
    }

    // -- the tools

    pub(super) fn align_tool(&self, wrap: Option<&'static str>) -> Tool<Self> {
        let several = self.picks().len() > 1;
        let by = if several { self.lined_by.unwrap_or(By::Each) } else { self.lined_by.filter(|b| *b != By::Each).unwrap_or_default() };
        let line = |value: &'static str, icon: &'static str, words: &'static str| {
            // In the text a picture stands as its paragraph does.
            if wrap == Some("inline") && !several && matches!(value, "left" | "center" | "right") {
                return row("para.align", json!({ "value": value }), icon, t(words));
            }
            row("arrange.align", json!({"value": value, "to": by.key()}), icon, t(words))
        };
        let apart = |axis: &str, icon: &'static str, words: &'static str| row("arrange.distribute", json!({"axis": axis, "to": by.key()}), icon, t(words));
        let to = |of: By, icon: &'static str, words: &'static str| Entry::Choice { id: format!("line-by:{}", of.key()).into(), icon, label: t(words).into(), picture: false, chosen: by == of };
        let mut rows = vec![
            line("left", "icons/layout-align-left.svg", phrase("Align Left|objects")),
            line("center", "icons/layout-align-center.svg", phrase("Align Center|objects")),
            line("right", "icons/layout-align-right.svg", phrase("Align Right|objects")),
            Entry::Rule,
            line("top", "icons/layout-align-top.svg", phrase("Align Top|objects")),
            line("middle", "icons/layout-align-middle.svg", phrase("Align Middle|objects")),
            line("bottom", "icons/layout-align-bottom.svg", phrase("Align Bottom|objects")),
        ];
        if several {
            rows.extend([Entry::Rule, apart("horizontal", "icons/spacing-horizontal.svg", phrase("Distribute Horizontally")), apart("vertical", "icons/spacing-vertical.svg", phrase("Distribute Vertically"))]);
        }
        rows.extend([Entry::Rule, to(By::Page, "icons/file.svg", phrase("Align to Page")), to(By::Margin, "icons/box-margin.svg", phrase("Align to Margin"))]);
        if several {
            rows.push(to(By::Each, "icons/layers-intersect.svg", phrase("Align Selected Objects")));
        }
        menu("word-pic-align", "icons/layout-align-center.svg", phrase("Align"), rows)
    }

    /// Which lies over which, and several made one: after the rest of how a thing is set.
    pub(super) fn stack_tools(&self) -> Vec<Tool<Self>> {
        let up = |to: &str, icon: &'static str, words: &'static str| row("arrange.order", json!({ "to": to }), icon, t(words));
        let picks = self.picks();
        let float = self.wrap_here() != Some("inline");
        let grouped = matches!(objects::object_selection(&self.session), Some((_, InlineObject::Group { canvas: None, .. })));
        let joins = picks.len() > 1 && picks.iter().all(|pos| at(&self.session, pos).is_some_and(|o| o.is_floating() && !matches!(o, InlineObject::Graphic { .. })));
        let mut group = Vec::new();
        if joins {
            group.push(row("arrange.group", json!({}), "icons/group.svg", t("Group")));
        }
        if grouped {
            group.push(row("arrange.ungroup", json!({}), "icons/ungroup.svg", t("Ungroup")));
        }
        let live = !group.is_empty();
        vec![
            menu("word-pic-up", "icons/bring-front.svg", phrase("Bring Forward|tool"), vec![up("forward", "icons/arrow-up.svg", phrase("Bring Forward")), up("front", "icons/bring-front.svg", phrase("Bring to Front"))]).live(float),
            menu("word-pic-down", "icons/send-back.svg", phrase("Send Backward|tool"), vec![up("backward", "icons/arrow-down.svg", phrase("Send Backward")), up("back", "icons/send-back.svg", phrase("Send to Back"))]).live(float),
            menu("word-group", "icons/group.svg", phrase("Group"), group).live(live),
            self.things_tool("word-pic-things"),
        ]
    }

    pub(super) fn things_tool(&self, id: &'static str) -> Tool<Self> {
        crate::ribbon::call(id, "icons/stack-2.svg", phrase("Selection Pane"), |this: &mut Self, _, cx| this.turn_tray(Lists::Things, cx)).lit(self.tray.shows(&Lists::Things)).reads()
    }

    pub(super) fn line_by(&mut self, key: &str, cx: &mut Context<Self>) {
        self.lined_by = [By::Page, By::Margin, By::Each].into_iter().find(|b| b.key() == key);
        cx.notify();
    }

    // -- the list of them

    /// What a drawing is called: its own name, else what it is and which.
    pub(super) fn called(&self, o: &InlineObject, nth: usize) -> String {
        let f = o.frame().map(|f| f.2);
        if let Some(name) = f.map(|f| f.name.as_str()).filter(|n| !n.is_empty()) {
            return name.into();
        }
        format!("{} {nth}", t(self.sort_of(o).1))
    }

    /// The icon and the name of the kind of thing a drawing is.
    fn sort_of(&self, o: &InlineObject) -> (&'static str, &'static str) {
        match o {
            o if o.is_ink() => ("icons/paintbrush.svg", phrase("Ink")),
            o if o.other().is_some() => crate::parts::model3d::PAGE,
            InlineObject::Image { .. } if self.is_icon(o) => crate::parts::icons::PAGE,
            InlineObject::Image { .. } => ("icons/photo.svg", phrase("Picture")),
            InlineObject::Graphic { graphic, .. } if graphic.kind == wordcraft_doc::graphic::GraphicKind::Chart => ("icons/chart-pie.svg", phrase("Chart")),
            InlineObject::Graphic { .. } => ("icons/sitemap.svg", phrase("Diagram")),
            InlineObject::Group { .. } => ("icons/group.svg", phrase("Group")),
            InlineObject::Shape { story: Some(_), .. } => ("icons/square-letter-a.svg", phrase("Text Box")),
            _ => ("icons/shapes.svg", phrase("Shape")),
        }
    }

    /// Every drawing by its name, the highest first, as they lie.
    pub(super) fn things_listed(&self) -> Vec<Held> {
        let all = everything(&self.session);
        let picks = self.picks();
        let mut out: Vec<Held> = from_below(&self.session).into_iter().rev().filter_map(|pos| {
            let o = at(&self.session, &pos)?;
            let f = o.frame()?.2;
            let nth = all.iter().position(|a| *a == pos)? + 1;
            let mut line = Line::new(serde_json::to_string(&pos).ok()?, self.sort_of(&o).0, self.called(&o, nth));
            (line.on, line.pale) = (picks.contains(&pos), f.hidden);
            if o.is_floating() {
                line.acts.push(if f.hidden { ("show", "icons/eye-off.svg", phrase("Show")) } else { ("hide", "icons/eye.svg", phrase("Hide|object")) });
            }
            Some(Held::Line(line))
        }).collect();
        if out.len() > 1 {
            let hidden = out.iter().any(|h| matches!(h, Held::Line(l) if l.pale));
            out.push(Held::Line(if hidden { Line::new("show-all", "icons/eye.svg", t("Show All|objects")) } else { Line::new("hide-all", "icons/eye-off.svg", t("Hide All")) }));
        }
        out
    }

    pub(super) fn thing_act(&mut self, key: &str, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(key, "show-all" | "hide-all") {
            self.run_to("object.hideAll", json!({"value": key == "hide-all"}), Some(View::Stays), cx);
            return;
        }
        let Ok(pos) = serde_json::from_str::<Pos>(key) else { return };
        match act {
            "show" | "hide" => {
                self.run_to("object.hide", json!({"pos": pos, "value": act == "hide"}), Some(View::Stays), cx);
            }
            "twice" => {
                self.session.sel = chosen_whole(&pos);
                self.after_with(View::Stays, cx);
                self.ask(ask::Asked::Name, None, window, cx);
            }
            "more" if self.pick_more(&pos, cx) => {}
            _ => {
                self.session.also_selected.clear();
                self.session.sel = chosen_whole(&pos);
                let seen = self.chosen_in_view();
                self.after_with(if seen { View::Stays } else { View::Place }, cx);
            }
        }
    }

    /// The name of the drawing chosen, for the card that asks.
    pub(super) fn name_here(&self) -> String {
        let Some((pos, o)) = objects::object_selection(&self.session) else { return String::new() };
        let nth = everything(&self.session).iter().position(|a| *a == pos).map_or(1, |i| i + 1);
        self.called(o, nth)
    }

    /// Where the drawings chosen beside the first stand, for their frames.
    pub(super) fn others_chosen(&self, layout: &DocLayout) -> Vec<(usize, Rect)> {
        self.picks().iter().skip(1).filter_map(|pos| layout.object(pos, self.session.page_hint)).map(|o| (o.page, o.bounds())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use super::{at, chosen_whole, everything, from_below, stands, FloatAlign, InlineObject, Rect, Session};
    use serde_json::json;

    fn session(kinds: &[(&str, f32, f32)]) -> Session {
        let mut s = own::session(wordcraft_doc::Document::from_text("Kilns\nThey are hot.\nVery."));
        for (kind, x, y) in kinds {
            s.run("caret.docStart", &json!({})).unwrap();
            s.run("insert.shape", &json!({ "kind": kind })).unwrap();
            let at = everything(&s)[0].clone();
            s.sel = chosen_whole(&at);
            s.run("arrange.bounds", &json!({"x": x, "y": y, "width": 60, "height": 40, "page": 0})).unwrap();
        }
        s
    }

    fn take(s: &mut Session) -> Vec<Rect> {
        let all = everything(s);
        s.sel = chosen_whole(&all[0]);
        s.also_selected = all[1..].to_vec();
        rects(s)
    }

    /// Where they stand, by where they stand from the left.
    fn rects(s: &mut Session) -> Vec<Rect> {
        let mut out: Vec<Rect> = everything(s).iter().filter_map(|p| stands(s, p)).map(|r| r.1).collect();
        out.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        out
    }

    fn again(s: &Session, name: &str) -> Session {
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave(name, "docx", &bytes);
        own::session(wordcraft_docx::read(&bytes).unwrap())
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.6
    }

    #[test]
    fn several_are_lined_up_and_set_apart_in_the_file() {
        let mut s = session(&[("ellipse", 100., 200.), ("rectangle", 220., 260.), ("star", 400., 330.)]);
        take(&mut s);
        s.run("arrange.distribute", &json!({"axis": "horizontal"})).unwrap();
        let r = rects(&mut again(&s, "several apart"));
        assert!(near(r[1].x - r[0].x - 60., r[2].x - r[1].x - 60.), "{r:?}");
        take(&mut s);
        s.run("arrange.align", &json!({"value": "top"})).unwrap();
        assert!(rects(&mut again(&s, "several lined up")).iter().all(|r| near(r.y, 200.)));
        // By the page the file says so, and it holds whatever the size.
        take(&mut s);
        s.run("arrange.align", &json!({"value": "right", "to": "page"})).unwrap();
        let mut read = again(&s, "several at the edge");
        assert!(rects(&mut read).iter().all(|r| near(r.x + r.w, 612.)));
        assert!(everything(&read).iter().all(|p| at(&read, p).unwrap().frame().unwrap().2.h_align == Some(FloatAlign::End)));
        // One carried takes the others with it.
        let was = take(&mut s);
        s.run("arrange.moveAll", &json!({"dx": -30, "dy": 12})).unwrap();
        assert!(rects(&mut s).iter().zip(&was).all(|(a, b)| near(a.x, b.x - 30.) && near(a.y, b.y + 12.)));
    }

    #[test]
    fn several_are_made_one_and_let_go_of() {
        let mut s = session(&[("ellipse", 100., 200.), ("rectangle", 220., 260.)]);
        let was = take(&mut s);
        s.run("arrange.group", &json!({})).unwrap();
        let mut read = again(&s, "several grouped");
        assert_eq!(everything(&read).len(), 1);
        let whole = everything(&read)[0].clone();
        read.sel = chosen_whole(&whole);
        read.run("arrange.ungroup", &json!({})).unwrap();
        assert!(rects(&mut read).iter().zip(&was).all(|(a, b)| near(a.x, b.x) && near(a.y, b.y)));
    }

    /// Which lies over which is in the file, whatever order they are written in.
    #[test]
    fn a_drawing_goes_over_another_in_the_file() {
        let mut s = session(&[("ellipse", 100., 200.), ("rectangle", 120., 210.), ("star", 140., 220.)]);
        let kinds = |s: &Session| from_below(s).iter().map(|p| match at(s, p) { Some(InlineObject::Shape { kind, .. }) => format!("{kind:?}"), _ => String::new() }).collect::<Vec<_>>();
        let was = kinds(&s);
        let low = from_below(&s)[0].clone();
        s.sel = chosen_whole(&low);
        s.run("arrange.order", &json!({"to": "front"})).unwrap();
        let read = again(&s, "order");
        assert_eq!(kinds(&read), [was[1].clone(), was[2].clone(), was[0].clone()]);
        s.run("arrange.order", &json!({"to": "backward"})).unwrap();
        assert_eq!(kinds(&again(&s, "order back")), [was[1].clone(), was[0].clone(), was[2].clone()]);
    }

    /// A name and a hiding are the file's, and one hidden is on no page.
    #[test]
    fn a_drawing_is_named_and_hidden() {
        let mut s = session(&[("ellipse", 100., 200.), ("star", 300., 200.)]);
        let pos = everything(&s)[0].clone();
        s.run("object.name", &json!({"pos": pos, "name": "The kiln"})).unwrap();
        s.run("object.hide", &json!({"pos": pos, "value": true})).unwrap();
        let mut read = again(&s, "named and hidden");
        let f = at(&read, &everything(&read)[0]).unwrap().frame().unwrap().2.clone();
        assert_eq!((f.name.as_str(), f.hidden), ("The kiln", true));
        assert_eq!(rects(&mut read).len(), 1);
    }

    /// A chart and a diagram let out of the words, carried and made larger, in the file.
    #[test]
    fn a_chart_stands_free_of_the_words() {
        for (id, with) in [("insert.chart", json!({"type": "column"})), ("insert.smartArt", json!({"layout": "process"}))] {
            let mut s = own::session(wordcraft_doc::Document::from_text(&"They are hot and must be watched. ".repeat(40)));
            s.run(id, &with).unwrap();
            let pos = everything(&s)[0].clone();
            s.sel = chosen_whole(&pos);
            s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
            s.run("arrange.bounds", &json!({"x": 200, "y": 180, "width": 220, "height": 150, "page": 0})).unwrap();
            let mut read = again(&s, &format!("free {id}"));
            let pos = everything(&read)[0].clone();
            let (_, r) = stands(&mut read, &pos).unwrap();
            assert!(near(r.x, 200.) && near(r.y, 180.) && near(r.w, 220.) && near(r.h, 150.), "{id}: {r:?}");
        }
    }
}
