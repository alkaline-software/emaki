//! The find of a file as it reads, drawn by the markdown view.

use super::*;


impl Pane {
    /// Whether the find's card is the one drawn here: over what the markdown
    /// view reads, and over a web page.
    pub(crate) fn find_here(&self) -> bool {
        self.text_find_here() || self.page_here()
    }

    /// Whether the pane shows a file as it reads, drawn by the markdown
    /// view, which its find looks in. A file written in as it reads is
    /// the rendered editor's, with a find of its own (`doc_find_open`).
    pub(crate) fn text_find_here(&self) -> bool {
        self.showing()
            && self.view.as_ref().is_some_and(|v| match &v.body {
                FileBody::Markdown(_) => !self.raw && !self.doc_editable(),
                FileBody::Notebook(_) => true,
                _ => false,
            })
    }

    /// ⌘F with the keyboard in a file as it reads: its own find, with the
    /// caret in it. False when the keyboard is elsewhere or the file is
    /// drawn another way, and the find is someone else's.
    pub(crate) fn text_find_open_here(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.focus.contains_focused(window, cx) || self.find_input.read(cx).focus_handle(cx).is_focused(window);
        if here && self.showing() && self.doc_find_open(false, window, cx) {
            return true;
        }
        if !self.find_here() || !here {
            return false;
        }
        // A press in the page had given it the keyboard.
        if self.page_here() {
            crate::sys::keys_to_window(window);
        }
        self.text_find_open = true;
        self.find_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.text_find_run(cx);
        true
    }

    /// A file that is only read, selected whole. False where the file is
    /// drawn another way.
    pub(crate) fn read_select_all(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.text_find_here() {
            return false;
        }
        match self.reading_view.borrow().clone().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_)))) {
            Some(doc) => {
                let kept = doc.read(cx).kept.clone();
                kept.select_all(cx);
            }
            None => self.read_views.select_all(cx),
        }
        cx.notify();
        true
    }

    pub(crate) fn text_find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_find_open = false;
        self.text_find.set_query("", false);
        self.page_found = None;
        if let Some(web) = &self.html_web {
            web.find("");
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The field's words are what the view finds, from the first place.
    pub(crate) fn text_find_run(&mut self, cx: &mut Context<Self>) {
        let words = self.find_input.read(cx).value().to_string();
        if self.page_here() {
            if let Some(web) = &self.html_web {
                web.find(&words);
            }
            if words.trim().is_empty() {
                self.page_found = None;
            }
            cx.notify();
            return;
        }
        self.text_find.set_query(&words, false);
        self.text_find_due.set(true);
        cx.notify();
    }

    pub(crate) fn text_find_step(&mut self, by: i64, cx: &mut Context<Self>) {
        if let Some(web) = self.html_web.as_ref().filter(|_| self.page_here()) {
            web.find_step(by);
            return;
        }
        self.text_find.step(by);
        self.text_find_due.set(true);
        cx.notify();
    }

    /// The place the find is on, brought into view a little under the
    /// pane's top once the view has painted it there: the view says where
    /// it painted the current match, a frame after it is asked for.
    pub(crate) fn text_find_show(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.text_find_due.get() || !self.text_find_open {
            return;
        }
        let Some(b) = self.text_find.current_bounds() else {
            // Until the view has looked for these words. With none in it
            // there is nothing to wait for: asked for all the same, the
            // window was drawn at every frame for as long as the find was
            // open.
            if self.text_find.count() > 0 || !self.text_find.painted() && !self.text_find.query().is_empty() {
                let entity = cx.entity();
                window.on_next_frame(move |_, cx| entity.update(cx, |_, cx| cx.notify()));
            }
            return;
        };
        self.text_find_due.set(false);
        let view = self.scroll.bounds();
        if b.top() < view.top() + px(40.) || b.bottom() > view.bottom() - px(40.) {
            let at = self.scroll.offset();
            let to = at.y - (b.top() - view.top() - px(110.));
            self.scroll.set_offset(point(at.x, to.clamp(-self.scroll.max_offset().y, px(0.))));
            cx.notify();
        }
    }
}
