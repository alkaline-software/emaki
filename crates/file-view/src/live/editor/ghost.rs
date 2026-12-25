//! What comes next, in gray after the caret of the rendered editor and not in the text yet: asked when typing rests (`crate::suggest`), eaten into by the letters it begins with, taken by ⇥ whole and by ⌘→ a word at a time, put away by Escape and by whatever moves the caret or changes the text. It is laid out by the toolkit's `Ghost`, as the raw editor's is.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{point, px, Context, Font, FontFeatures, FontStyle, FontWeight, Point, Task, TextRun, Window};
use gpui_base::input::{next_word, Ghost, GhostRoom};

use super::super::layout::{Cache, Row, PLATE_X};
use super::super::lines::{Pos, Sel};
use super::super::markdown::LineKind;
use super::{Editor, Mode};

/// The editor's suggestion, and what it was made for.
#[derive(Default)]
pub(super) struct Suggested {
    /// The file asked about; none, and nothing is asked.
    path: Option<PathBuf>,
    words: String,
    at: Pos,
    version: u64,
    task: Option<Task<()>>,
    /// As it is laid out: the line it stands in, how much taller that is by it, and the words.
    drawn: Option<(usize, f32, Rc<Ghost>)>,
}

impl Editor {
    /// The file this editor's words are of, for what comes next to be asked about it.
    pub fn set_suggests(&mut self, path: Option<PathBuf>) {
        self.ghost = Suggested { path, ..Default::default() };
    }

    /// Whether a suggestion may stand where the caret is: no selection, nothing composed, a text written in as it reads. A table's cell has no room for one.
    fn ghost_fits(&self) -> bool {
        self.focused && self.mode == Mode::Live && !self.locked() && self.marked.is_none() && self.sel.is_caret() && !self.in_cell()
    }

    fn ghost_words(&self) -> Option<&str> {
        let g = &self.ghost;
        (!g.words.is_empty() && g.at == self.sel.head && g.version == self.version && self.ghost_fits()).then_some(g.words.as_str())
    }

    /// The suggestion, and any on its way, put away.
    pub(super) fn ghost_gone(&mut self) {
        self.ghost.words.clear();
        self.ghost.task = None;
    }

    /// What is left of the suggestion once `typed` is in place of `a` to `b`, where it begins with it.
    pub(super) fn ghost_rest(&self, a: Pos, b: Pos, typed: &str) -> Option<String> {
        let rest = self.ghost_words().filter(|_| a == b && a == self.ghost.at && !typed.is_empty())?.strip_prefix(typed)?;
        (!rest.is_empty()).then(|| rest.to_string())
    }

    /// After words typed: the suggestion's rest where they were its own, else what comes next is asked when typing rests.
    pub(super) fn ghost_after(&mut self, rest: Option<String>, cx: &mut Context<Self>) {
        match rest {
            Some(rest) => (self.ghost.words, self.ghost.at, self.ghost.version) = (rest, self.sel.head, self.version),
            None => self.ask_next(cx),
        }
    }

    pub(super) fn ask_next(&mut self, cx: &mut Context<Self>) {
        self.ghost_gone();
        let (Some(who), Some(path)) = (crate::suggest::who(), self.ghost.path.clone()) else { return };
        if !self.ghost_fits() || !who.takes(&path, 0) {
            return;
        }
        who.ready();
        let (at, version) = (self.sel.head, self.version);
        self.ghost.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::suggest::REST).await;
            let asked = this.update(cx, |e, _| {
                if e.sel.head != at || e.version != version || !e.ghost_fits() {
                    return None;
                }
                let text = e.text();
                let (before, after) = crate::suggest::near(&text, e.caret_byte());
                crate::suggest::ask(&path, text.len(), before, after)
            });
            let Ok(Some(asked)) = asked else { return };
            let Some(words) = asked.said().await else { return };
            let _ = this.update(cx, |e, cx| {
                if e.sel.head == at && e.version == version && e.ghost_fits() {
                    (e.ghost.words, e.ghost.at, e.ghost.version) = (words, at, version);
                    cx.notify();
                }
            });
        }));
    }

    /// The suggestion put in the text, whole or its next word alone, one step of undo. False where none is in sight, and the key is what it is without one.
    pub(super) fn take_ghost(&mut self, whole: bool, cx: &mut Context<Self>) -> bool {
        let seen = self.ghost.drawn.is_some() && self.caret_in_view();
        let Some(words) = self.ghost_words().filter(|_| seen).map(str::to_string) else { return false };
        let at = if whole { words.len() } else { next_word(&words) };
        self.doc.end_step();
        let end = self.doc.replace(self.sel.head, self.sel.head, &words[..at], self.sel);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
        self.doc.end_step();
        if at < words.len() {
            self.ghost_after(Some(words[at..].to_string()), cx);
        }
        true
    }

    /// Escape: the suggestion put away, true where there was one.
    pub(super) fn drop_ghost(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.ghost_words().is_some();
        self.ghost_gone();
        if was {
            cx.notify();
        }
        was
    }

    fn caret_in_view(&self) -> bool {
        let (Some((view, _)), Some(at)) = (self.view, self.caret_at(self.sel.head)) else { return false };
        let top = self.origin.y + px(at.y);
        top + px(at.h) > view.top() && top < view.bottom()
    }

    /// The room a suggestion made in the layout taken back, before the text is laid out again.
    pub(super) fn ghost_lifted(&mut self) {
        if let Some((line, tall, _)) = self.ghost.drawn.take() {
            make_room(&mut self.cache.borrow_mut(), line, -tall);
        }
    }

    /// The suggestion laid out in its line, which grows by its rows, so that what is under it goes down and nothing over it moves.
    pub(super) fn lay_ghost(&mut self, width: f32, window: &Window) {
        let Some(words) = self.ghost_words() else {
            // What it was for has gone by some other way: it does not come back.
            self.ghost.words.clear();
            return;
        };
        let (at, inks) = (self.sel.head, self.look.colors);
        let mut cache = self.cache.borrow_mut();
        let Some(Row::Text(r)) = cache.entries.get(at.line).map(|e| &*e.row) else { return };
        let (x, y) = r.flow.caret(at.col);
        let line = self.doc.line(at.line);
        let after = !line[at.col.min(line.len())..].trim().is_empty();
        // The words after the caret, as far as its own row goes.
        let end = r.flow.boxes(at.col, line.len(), Point::default()).into_iter().filter(|b| (f32::from(b.origin.y) - y).abs() < 1.).map(|b| f32::from(b.right())).fold(x, f32::max);
        let code = matches!(self.analysis.lines.get(at.line).map(|i| &i.kind), Some(LineKind::Code));
        let shaped = r.flow.paras.iter().find(|p| at.col <= p.to).or(r.flow.paras.last()).and_then(|p| Some((window.text_system().get_font_for_id(p.line.runs().last()?.font_id)?, p.line.font_size())));
        let (font, size) = shaped.unwrap_or_else(|| {
            let (family, fallbacks, size) = if code { (&self.look.mono_family, &self.look.mono_fallbacks, self.look.mono_px) } else { (&self.look.text_family, &self.look.text_fallbacks, self.look.text_px) };
            (Font { family: family.clone(), features: FontFeatures::default(), fallbacks: fallbacks.clone(), weight: FontWeight::NORMAL, style: FontStyle::Normal }, px(size))
        });
        let room = GhostRoom {
            caret: point(px(r.inset + x), px(r.top_pad + y)),
            left: px(r.inset),
            hang: None,
            right: Some(px(width - if code { PLATE_X } else { 0. })),
            tail: px(if after { end - x } else { 0. }),
            line_height: px(r.flow.line_h),
        };
        let run = TextRun { len: 0, font, color: inks.muted.opacity(0.65), background_color: None, underline: None, strikethrough: None };
        let ghost = Ghost::new(words, room, size, run, &|_, runs| runs, window);
        let tall = r.flow.line_h * ghost.rows() as f32;
        make_room(&mut cache, at.line, tall);
        drop(cache);
        self.ghost.drawn = Some((at.line, tall, Rc::new(ghost)));
    }

    /// The line it stands in and how it is drawn.
    pub(super) fn drawn_ghost(&self) -> Option<(usize, Rc<Ghost>)> {
        self.ghost.drawn.as_ref().map(|(line, _, ghost)| (*line, ghost.clone()))
    }
}

/// The line `by` taller, and every line under it as much lower.
fn make_room(cache: &mut Cache, line: usize, by: f32) {
    if by == 0. || line >= cache.entries.len() {
        return;
    }
    cache.entries[line].height += by;
    for top in cache.tops.iter_mut().skip(line + 1) {
        *top += by;
    }
    cache.total += by;
}
