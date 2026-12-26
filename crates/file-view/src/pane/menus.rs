//! The pane's own menus, beside the file's: a marked word's, a web page's,
//! and what their choices do.

use super::*;
use crate::i18n::phrase;
use crate::menu::EditDo;

impl Pane {
    /// A choice of one of the pane's menus; what any pane would do alike is
    /// the window's (`Shell::do_it`).
    pub(crate) fn do_it(&mut self, what: MenuDo, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            MenuDo::Fix(range, with) => self.fix(range, with, window, cx),
            MenuDo::Page(what) => self.page_edit(what, cx),
            MenuDo::Thing(what, place, _) => self.thing_do(what, &place, window, cx),
            MenuDo::File(what, file) => self.file_do(what, &file, cx),
            MenuDo::Own(choice, file) => crate::ask_host(crate::Asked::Choice { from: self.path.clone(), file, id: choice.id }, cx),
            MenuDo::Deck(what) => {
                if let Some(deck) = self.deck() {
                    deck.update(cx, |d, cx| d.menu_do(what, window, cx));
                }
            }
            MenuDo::Learn(word) => {
                let kept = crate::proof::learn(&word, cx);
                self.word_kept(kept, cx);
            }
            MenuDo::Ignore(kind, rule, words) => {
                let kept = crate::proof::ignore(kind, &rule, &words, cx);
                self.word_kept(kept, cx);
            }
            MenuDo::Read(what, _) => {
                if let Some(reader) = self.reader.clone() {
                    reader.update(cx, |r, cx| r.do_it(what, window, cx));
                }
            }
            MenuDo::Table(what, at, _) => {
                if let Some(editor) = self.doc_canvas.as_ref().map(|c| c.editor.clone()) {
                    editor.update(cx, |e, cx| e.table_do(what, at, cx));
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

/// Cut, Copy and Paste where each has something to do, and Select All.
pub fn edit_items(selection: bool, focus: FocusHandle, cx: &App) -> Vec<(&'static str, MenuDo)> {
    let mut items = Vec::new();
    if selection {
        items.push((phrase("Cut"), MenuDo::Edit(EditDo::Cut, focus.clone())));
        items.push((phrase("Copy"), MenuDo::Edit(EditDo::Copy, focus.clone())));
    }
    if cx.read_from_clipboard().is_some() {
        items.push((phrase("Paste"), MenuDo::Edit(EditDo::Paste, focus.clone())));
    }
    if !items.is_empty() {
        items.push(("", MenuDo::Rule));
    }
    items.push((phrase("Select All"), MenuDo::Edit(EditDo::SelectAll, focus)));
    items
}
