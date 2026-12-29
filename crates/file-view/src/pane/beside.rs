//! A text as it is written, in a place of the product's own beside the text as
//! it reads (`Pane::draw_written`): the same file and the same words, so what is
//! typed in either is in the other at once, each with its own caret, its own
//! place and its own steps of undo. The tools, the find and the keys are for
//! the side that was last written in.

use super::*;

impl Pane {
    /// Whether the file can be shown both ways at once: a text of words that is
    /// written in as it reads.
    pub fn has_beside(&self) -> bool {
        self.doc_editable() && self.editor.is_some()
    }

    /// The product shows the text as it is written beside it from now on, or no
    /// more.
    pub fn set_beside(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.beside_out != on {
            self.beside_out = on;
            self.hand_beside = false;
            cx.notify();
        }
    }

    /// Which side the keyboard was last in. A find's field or a tool leaves it
    /// as it was.
    pub(super) fn beside_sync(&mut self, window: &Window, cx: &App) {
        if !self.beside_out || !self.has_beside() {
            self.hand_beside = false;
            return;
        }
        let written = self.editor.as_ref().is_some_and(|ed| gpui::Focusable::focus_handle(ed.state.read(cx), cx).is_focused(window));
        if written {
            self.hand_beside = true;
        } else if self.doc_canvas.as_ref().is_some_and(|c| c.editor.read(cx).keyboard().is_focused(window)) {
            self.hand_beside = false;
        }
    }

    /// Whether what is done now is done to the text as it is written: it shows
    /// so, or stands beside and has the hand.
    pub(crate) fn by_raw(&self) -> bool {
        self.raw || self.hand_beside
    }

    /// The text as it is written, filling the room it is put in. The product
    /// draws the ground, the edge and what turns it on; the pane is drawn by
    /// `Viewer::draw` as ever. None where the file has no such side.
    pub fn draw_written(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.beside_out || !self.has_beside() {
            return None;
        }
        let theme = cx.theme().clone();
        let ed = self.editor.as_ref()?;
        let state = ed.state.downgrade();
        let zoom = self.words_wheel(cx);
        let wheel = move |e: &ScrollEvent, window: &mut Window, cx: &mut App| {
            if crate::scroll::command(&e.modifiers) {
                return zoom(e, window, cx);
            }
            let _ = state.update(cx, |s, cx| s.scroll_wheel(e, window, cx));
        };
        self.scrollers.name_own_zoom(self.beside_at.clone(), Rc::new(wheel));
        let editor = self.written_editor((0., 0.), cx)?;
        let fades = self.written_fades(crate::page().written.unwrap_or_else(|| crate::look::sheet_ground(&theme)), None, 0.);
        let at = self.beside_at.clone();
        let find = self.hand_beside.then(|| self.draw_find(f32::from(self.beside_at.get().size.width), cx)).flatten();
        Some(
            self.offers_keys(div().key_context(PANE_CONTEXT).relative().size_full(), cx)
                .id("file-beside")
                .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.words_pinched(e, cx)))
                .capture_any_mouse_down(cx.listener(|this, _, _, cx| crate::ask_host(crate::Asked::Pressed { file: this.path.clone() }, cx)))
                .child(canvas(move |b, _, _| at.set(b), |_, _, _, _| ()).absolute().inset_0())
                .capture_action(cx.listener(|this, _: &gpui_component::input::Paste, window, cx| {
                    if this.paste_files(window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .on_action(cx.listener(|this, _: &FindClose, window, cx| {
                    if this.text_card_out() {
                        this.text_find_close(window, cx);
                    } else {
                        cx.propagate();
                    }
                }))
                .on_action(cx.listener(|this, _: &FindNextHere, _, cx| this.find_step(true, cx)))
                .on_action(cx.listener(|this, _: &FindPreviousHere, _, cx| this.find_step(false, cx)))
                .font_family(theme.mono_font_family.clone())
                .text_size(px(12.5))
                .child(editor)
                .children(fades)
                .children(find)
                .into_any_element(),
        )
    }

    pub(crate) fn stand_over(&self, over: Option<AnyElement>) {
        *self.over_now.borrow_mut() = over;
    }

    // -- files held over the text ----------------------------------------------

    /// Files carried over the pane by another app, or by the product: where the
    /// pointer is, or none as they leave. A line stands where they would come
    /// in, and by an edge of the page the text goes by under them.
    pub fn files_held(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let at = at.filter(|p| self.canvas().is_some() && !self.reading_only && self.scroll.bounds().contains(p));
        if at != self.held_at {
            self.held_at = at;
            cx.notify();
        }
    }

    /// Files let go over the pane: put in where they were held.
    pub fn files_dropped(&mut self, files: &[PathBuf], at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.held_at = None;
        if let Some(editor) = self.canvas() {
            editor.update(cx, |e, cx| e.land(at, window, cx));
        }
        self.put_files(files, window, cx);
        cx.notify();
    }

    /// The line where they would come in, as wide as the words, and the text
    /// moved while they are held by an edge.
    pub(super) fn draw_held(&self, left: f32, wide: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        const NEAR: f32 = 56.;
        let at = self.held_at?;
        let room = self.scroll.bounds();
        let (over, under) = (f32::from(at.y - room.top()), f32::from(room.bottom() - at.y));
        let by = if over < NEAR { (NEAR - over) / 4. } else if under < NEAR { -(NEAR - under) / 4. } else { 0. };
        if by != 0. {
            let now = self.scroll.offset();
            self.scroll.set_offset(point(now.x, (now.y + px(by)).clamp(-self.scroll.max_offset().y.max(px(0.)), px(0.))));
        }
        let y = self.canvas()?.read(cx).lands_at(at)? - room.top();
        let ink = cx.theme().primary;
        Some(div().absolute().left(px(left)).w(px(wide)).top(y - px(1.)).h(px(2.)).rounded_full().bg(ink).when(by != 0., |d| d.child(crate::widgets::next_frame())).into_any_element())
    }
}
