//! What is said about a document's words: a comment's card beside the
//! words it is on, with its replies, while the caret is in them.

use wordcraft_doc::{InlineObject, StoryRef};
use wordcraft_engine::cmd::review::comment_list;

use gpui_component::input::{Enter, Escape, InputEvent, TextareaState};

use super::*;
use crate::naming::{lines, Over, AFTER};
use crate::office_ui::{strip_button, Lit};
use crate::widgets::swallow_click;

pub(super) struct Said {
    id: u32,
    born: Instant,
    lines: ScrollHandle,
    /// Its words being written over where they are read.
    writing: Option<(Entity<TextareaState>, Subscription)>,
}

/// How tall a line of a comment is: whole points, which a field's line has.
const LINE: f32 = 21.;

impl WordPane {
    pub(super) fn comment_text(&self, id: u32) -> String {
        self.session.doc.comments.get(&id).map(|c| self.session.doc.plain_text(StoryRef::Part(c.part))).unwrap_or_default()
    }

    /// A comment on what is selected, or a reply to one, dated by the clock
    /// on the wall as Word's are; the engine's own date is Greenwich's.
    pub(super) fn comment(&mut self, words: &str, to: Option<u32>, cx: &mut Context<Self>) {
        let was = self.session.doc.comments.keys().copied().collect::<Vec<_>>();
        let sel = self.session.sel.clone();
        let done = match to {
            Some(id) => self.run("review.reply", json!({"id": id, "text": words}), cx),
            None => self.run("review.newComment", json!({ "text": words }), cx),
        };
        if !done {
            return;
        }
        let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        for (_, c) in self.session.doc.comments.iter_mut().filter(|(id, _)| !was.contains(id)) {
            c.date = now.clone();
        }
        // Its mark went in before the words, which stay the ones selected.
        if to.is_none() && self.session.sel == sel && !sel.is_collapsed() {
            let mark = wordcraft_doc::para::OBJ.len_utf8();
            let from = sel.ordered().0;
            let on = |p: Pos| if p.path == from.path { Pos { off: p.off + mark, ..p } } else { p };
            self.session.sel = wordcraft_engine::Selection { anchor: on(sel.anchor), focus: on(sel.focus) };
        }
        self.after(cx);
    }

    /// The comment whose words the caret is in.
    fn comment_here(&self) -> Option<u32> {
        let at = &self.session.sel.focus;
        if self.session.doc.comments.is_empty() || at.story != StoryRef::Body {
            return None;
        }
        let mut open: Vec<u32> = Vec::new();
        for path in self.session.doc.para_paths(StoryRef::Body) {
            let p = self.session.doc.para(StoryRef::Body, &path)?;
            let here = path == at.path;
            for off in p.object_offsets() {
                if here && off >= at.off {
                    break;
                }
                match p.object_at(off) {
                    Some(InlineObject::CommentStart { id }) => open.push(*id),
                    Some(InlineObject::CommentEnd { id }) => open.retain(|x| x != id),
                    _ => {}
                }
            }
            if here {
                break;
            }
        }
        // A reply is on its comment's words and is shown in its card.
        open.into_iter().rev().find(|id| self.session.doc.comments.get(id).is_some_and(|c| c.parent.is_none()))
    }

    /// The card follows the caret: out in a comment's words, away off them.
    pub(super) fn show_comment(&mut self) {
        // One being written stays till it is.
        if self.said.as_ref().is_some_and(|s| s.writing.is_some()) {
            return;
        }
        let here = (self.session.view.show_markup || self.simple).then(|| self.comment_here()).flatten();
        if self.said.as_ref().map(|s| s.id) != here {
            self.said = here.map(|id| Said { id, born: Instant::now(), lines: ScrollHandle::new(), writing: None });
        }
    }

    /// A comment's words written over in its card. Return keeps them, as leaving them does, and Escape has them as they were; with ⇧ it is a line more.
    fn write_comment(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.comment_text(id);
        let suggests = crate::suggest::Field::new(cx.weak_entity(), Self::near_comment);
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 40).submit_on_enter(true));
        field.update(cx, |s, cx| {
            let end = words.len();
            s.set_suggester(suggests);
            s.set_value(words, window, cx);
            s.focus(window, cx);
            s.set_selected_range(0..end, cx);
        });
        let sub = cx.subscribe_in(&field, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { shift: false, .. } => this.comment_written(Over::Done, window, cx),
            InputEvent::Blur if window.is_window_active() => this.comment_written(Over::Left, window, cx),
            _ => cx.notify(),
        });
        if let Some(said) = self.said.as_mut().filter(|s| s.id == id) {
            said.writing = Some((field, sub));
        }
        cx.notify();
    }

    fn comment_written(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, (field, _))) = self.said.as_mut().and_then(|s| Some((s.id, s.writing.take()?))) else { return };
        if over != Over::Left {
            window.focus(&self.focus, cx);
        }
        if over != Over::Undone {
            self.comment_is(id, field.read(cx).value().trim().to_string(), cx);
        }
        self.show_comment();
        cx.notify();
    }

    fn comment_is(&mut self, id: u32, words: String, cx: &mut Context<Self>) {
        if !words.is_empty() && words != self.comment_text(id) {
            self.run("review.editComment", json!({"id": id, "text": words}), cx);
        }
    }

    /// The comment being written, so far as it is, for a save: it goes on being written.
    pub(super) fn keep_comment(&mut self, cx: &mut Context<Self>) {
        if let Some((id, words)) = self.said.as_ref().and_then(|s| Some((s.id, s.writing.as_ref()?.0.read(cx).value().trim().to_string()))) {
            self.comment_is(id, words, cx);
        }
    }

    /// A comment's words, where its card has more of them than its room.
    pub(crate) fn comment_scroller(&self) -> Option<ScrollHandle> {
        self.said.as_ref().map(|s| s.lines.clone())
    }

    pub(super) fn step_comment(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let list: Vec<(u32, Pos)> = comment_list(&self.session).into_iter().filter_map(|(id, at)| Some((id, at?))).filter(|(id, _)| self.session.doc.comments.get(id).is_some_and(|c| c.parent.is_none())).collect();
        let now = self.said.as_ref().and_then(|s| list.iter().position(|(id, _)| *id == s.id));
        let after = list.iter().position(|(_, at)| *at > self.session.sel.focus);
        let n = list.len();
        if n == 0 {
            return;
        }
        let to = match (now, on) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => after.unwrap_or(0),
            (None, false) => (after.unwrap_or(n) + n - 1) % n,
        };
        // Past the mark, the caret is in the words.
        let mut at = list[to].1.clone();
        at.off += '\u{FFFC}'.len_utf8();
        self.run_to("caret.set", json!({ "pos": at }), Some(View::Place), cx);
    }

    pub(super) fn render_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, born, scroll) = self.said.as_ref().map(|s| (s.id, s.born, s.lines.clone())).filter(|_| self.asked.is_none())?;
        let whole = self.session.doc.comments.get(&id).cloned()?;
        let spot = self.caret_spot()?;
        let view = self.scroll.bounds();
        if spot.bottom() < view.top() || spot.top() > view.bottom() {
            return None;
        }
        let theme = cx.theme().clone();
        let (amount, moving) = crate::widgets::run(born, crate::widgets::MENU_IN);
        if moving {
            window.request_animation_frame();
        }
        let writing = self.said.as_ref().and_then(|s| s.writing.as_ref()).map(|w| w.0.clone());
        let line = |c: &wordcraft_doc::Comment, words: AnyElement| {
            v_flex()
                .gap(px(2.))
                .child(h_flex().gap(px(6.)).text_size(px(11.5)).child(div().font_weight(FontWeight::MEDIUM).child(c.author.clone())).child(div().text_color(theme.muted_foreground).child(c.date.chars().take(10).collect::<String>())))
                .child(div().text_size(px(13.)).line_height(px(LINE)).child(words))
        };
        let own = match &writing {
            // In the lines it had, with the room a field keeps after them outside the card's.
            Some(field) => div()
                .mr(-AFTER)
                .on_action(cx.listener(|this, _: &Escape, window, cx| this.comment_written(Over::Undone, window, cx)))
                .on_action(|_: &Enter, _, _| {})
                .child(lines(field, px(13.), px(LINE), theme.popover_foreground))
                .into_any_element(),
            None => self.comment_text(id).into_any_element(),
        };
        let mut all = vec![line(&whole, own)];
        all.extend(self.session.doc.comments.iter().filter(|(_, c)| c.parent == Some(id)).map(|(rid, c)| line(c, self.comment_text(*rid).into_any_element()).pl(px(10.)).border_l_2().border_color(theme.border)));
        let tool = |key: &'static str, icon: &'static str, words: &'static str, on: bool, act: fn(&mut Self, u32, &mut Window, &mut Context<Self>), cx: &mut Context<Self>| {
            strip_button(key, icon, t(words), if on { Lit::On } else { Lit::Off }, true, &theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                act(this, id, window, cx);
            }))
        };
        let card = v_flex()
            .id("word-comment-card")
            .w(px(300.))
            .p(px(12.))
            .gap(px(10.))
            .rounded(px(10.))
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .shadow(crate::widgets::float_shadow(&theme))
            .opacity(amount)
            .occlude()
            .child(div().relative().child(v_flex().id("word-comment-lines").max_h(px(260.)).overflow_y_scroll().track_scroll(&scroll).gap(px(10.)).children(all)).child(crate::widgets::bar_beside(&scroll, 12.)))
            .child(
                h_flex()
                    .gap(px(2.))
                    .mx(px(-4.))
                    .mb(px(-4.))
                    .child(tool("comment-reply", "icons/message-reply.svg", phrase("Reply"), false, |this, id, w, cx| this.ask(ask::Asked::Reply(id), None, w, cx), cx))
                    .child(tool("comment-edit", "icons/pencil.svg", phrase("Edit"), writing.is_some(), |this, id, w, cx| this.write_comment(id, w, cx), cx))
                    .child(tool("comment-done", "icons/message-check.svg", phrase("Resolved"), whole.resolved, |this, _, _, cx| {
                        this.run("review.resolveComment", json!({}), cx);
                    }, cx))
                    .child(div().flex_1())
                    .child(tool("comment-gone", "icons/trash.svg", phrase("Delete"), false, |this, id, _, cx| {
                        this.run("review.deleteComment", json!({ "id": id }), cx);
                        this.show_comment();
                    }, cx)),
            );
        Some(deferred(anchored().position(spot.bottom_left() + point(px(0.), px(8.))).snap_to_window_with_margin(px(8.)).child(card)).with_priority(1).into_any_element())
    }
}
