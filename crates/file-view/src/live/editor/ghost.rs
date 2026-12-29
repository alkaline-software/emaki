//! What comes next, in gray after the caret of the rendered editor and not in the text yet: asked when typing rests, eaten into by the letters it begins with and put away by whatever moves the caret or changes the text (`crate::suggest::Grays`), taken by ⇥ whole and by ⌘→ a word at a time, put away by Escape. It is laid out by the toolkit's `Ghost`, as the raw editor's is.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{point, px, Context, Font, FontFeatures, FontStyle, FontWeight, Point, TextRun, Window};
use gpui_base::input::{Ghost, GhostRoom};

use super::super::layout::{Cache, Row, PLATE_X};
use super::super::lines::{Pos, Sel};
use super::super::markdown::LineKind;
use super::{Editor, Mode};
use crate::suggest::{Gray, Grays, Near};

/// The editor's suggestion: the words with the place and the count of changes they were made for, the file asked about (none, and nothing is asked), and the words as they are laid out: the line they stand in, how much taller that is by them, and themselves.
#[derive(Default)]
pub(super) struct Suggested {
    path: Option<PathBuf>,
    gray: Gray<(Pos, u64)>,
    drawn: Option<(usize, f32, Rc<Ghost>)>,
}

impl Grays for Editor {
    type At = (Pos, u64);

    fn gray(&self) -> &Gray<Self::At> {
        &self.ghost.gray
    }

    fn gray_mut(&mut self) -> &mut Gray<Self::At> {
        &mut self.ghost.gray
    }

    /// A table's cell has no room for one.
    fn gray_place(&self) -> Option<Self::At> {
        (self.focused && self.mode == Mode::Live && !self.locked() && self.marked.is_none() && self.sel.is_caret() && !self.is_many() && !self.in_cell()).then_some((self.sel.head, self.version))
    }

    fn gray_file(&self) -> Option<PathBuf> {
        self.ghost.path.clone()
    }

    fn gray_near(&self) -> Option<Near> {
        let text = self.text();
        let (before, after) = crate::suggest::near(&text, self.caret_byte());
        Some(Near { lang: None, bytes: text.len(), before, after })
    }
}

impl Editor {
    /// The file this editor's words are of, for what comes next to be asked about it.
    pub fn set_suggests(&mut self, path: Option<PathBuf>) {
        self.ghost = Suggested { path, ..Default::default() };
    }

    /// The suggestion put in the text, whole or its next word alone, one step of undo. False where none is in sight, and the key is what it is without one.
    pub(super) fn take_ghost(&mut self, whole: bool, cx: &mut Context<Self>) -> bool {
        let seen = self.ghost.drawn.is_some() && self.caret_in_view();
        let Some((words, rest)) = self.gray_taken(whole).filter(|_| seen) else { return false };
        self.doc.end_step();
        let end = self.doc.replace(self.sel.head, self.sel.head, &words, self.sel);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
        self.doc.end_step();
        if !rest.is_empty() {
            self.gray_stand(rest);
        }
        true
    }

    /// Escape: the suggestion put away, true where there was one.
    pub(super) fn drop_ghost(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.gray_words().is_some();
        self.gray_gone();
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
        // What it was for may have gone by some other way: it does not come back.
        self.gray_settle();
        let Some(words) = self.gray_words() else { return };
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
            right: Some(px(width - if code { PLATE_X * self.look.k } else { 0. })),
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
