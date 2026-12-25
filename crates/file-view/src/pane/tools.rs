//! The tools of a file: which there are for its kind, which have
//! something to act on, which are lit, and what a press of one does. The
//! row draws them (`pane/bar.rs`).
//!
//! A markdown, Quarto, LaTeX or Typst file has the same tools whichever
//! way it shows. As it reads, the rendered editor does what is asked. As
//! it is written, a rendered editor made for the one press does it to the
//! same text at the same selection, and the stretch that changed goes into
//! the code editor as one step of its undo, so the two ways cannot differ.

use super::*;
use crate::live::{Here, Listed, Make};
use crate::sublime;

/// One of the tools.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Tool {
    Undo,
    Redo,
    Heading(usize),
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Link,
    Bullets,
    Numbers,
    Tasks,
    Quote,
    Outdent,
    Indent,
    Table,
    Picture,
    // -- code's
    Comment,
    MoveUp,
    MoveDown,
    Duplicate,
}

/// Which tools a file has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ToolSet {
    /// Words with headings, lists and links in them.
    Prose,
    /// A text with none of those.
    Code,
    /// A table as a grid: its cells are written where they stand.
    Grid,
    /// A Word document's or a deck's, which its own strip draws.
    Word,
    /// A PDF's, which its reader's strip draws.
    Pages,
    /// A file nothing is written in.
    None,
}

/// What the tools last lit by, and of which text and selection.
#[derive(Default)]
pub(crate) struct HereKept(std::cell::RefCell<Option<(ropey::Rope, std::ops::Range<usize>, Here)>>);

/// The longest text read again at each move of the caret as it is written,
/// for the tools to light by.
const LIT_MOST: usize = 64 * 1024;

impl Pane {
    pub(crate) fn tool_set(&self) -> ToolSet {
        let Some(v) = self.view.as_ref() else { return ToolSet::None };
        match &v.body {
            FileBody::Word | FileBody::Deck => ToolSet::Word,
            FileBody::Grid(_) if !self.raw => ToolSet::Grid,
            FileBody::Pdf => ToolSet::Pages,
            _ if v.source.is_none() => ToolSet::None,
            // Longer than the rendered editor takes, it reads as it reads
            // and is written as it is written.
            FileBody::Markdown(_) if self.raw || self.doc_writable() => ToolSet::Prose,
            FileBody::Markdown(_) => ToolSet::None,
            FileBody::Code(..) => ToolSet::Code,
            _ if self.raw => ToolSet::Code,
            _ => ToolSet::None,
        }
    }

    /// The Word document showing.
    pub(crate) fn word_here(&self) -> Option<Entity<crate::word::WordPane>> {
        self.word.clone().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)))
    }

    /// Whether a picture let go on the file is put in its words.
    pub fn takes_pictures(&self) -> bool {
        matches!(self.tool_set(), ToolSet::Prose | ToolSet::Word)
    }

    /// The canvas, when the file is written in as it reads.
    fn canvas(&self) -> Option<Entity<crate::live::Editor>> {
        self.doc_canvas.as_ref().filter(|_| self.doc_editable()).map(|c| c.editor.clone())
    }

    /// What the words at the caret have.
    pub(crate) fn here(&self, cx: &mut Context<Self>) -> Here {
        if let Some(editor) = self.canvas() {
            return editor.read(cx).here();
        }
        let Some(ed) = self.editor.as_ref() else { return Here::default() };
        let (undo, redo) = ed.state.read(cx).history();
        if self.tool_set() != ToolSet::Prose {
            return Here { undo, redo, ..Default::default() };
        }
        let state = ed.state.read(cx);
        let (sel, len) = (state.selected_range(), state.text().len());
        if len > LIT_MOST {
            return Here { undo, redo, ..Default::default() };
        }
        let rope = state.text().clone();
        if let Some((was, s, here)) = &*self.here.0.borrow() {
            if super::same_rope(was, &rope) && *s == sel {
                return Here { undo, redo, ..*here };
            }
        }
        let text = rope.to_string();
        let editor = self.scratch(&text, crate::sublime::plain_range(&text, &sel), cx);
        let here = editor.read(cx).here();
        *self.here.0.borrow_mut() = Some((rope, sel, here));
        Here { undo, redo, ..here }
    }

    /// A rendered editor holding the text as it is written, for one press.
    fn scratch(&self, text: &str, sel: std::ops::Range<usize>, cx: &mut Context<Self>) -> Entity<crate::live::Editor> {
        let dialect = doc::dialect_of(&self.path);
        cx.new(|cx| {
            let mut e = crate::live::Editor::new(cx);
            e.set_dialect(dialect, cx);
            e.set_header(dialect.is_none(), cx);
            e.set_text(text, cx);
            e.set_selection_bytes(sel, cx);
            e
        })
    }

    /// Something made of the words at the caret, or put in there, whichever
    /// way the file shows.
    pub(crate) fn make(&mut self, make: Make, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.canvas() {
            let focus = editor.read(cx).keyboard();
            window.focus(&focus, cx);
            editor.update(cx, |e, cx| e.make(make, cx));
            cx.notify();
            return;
        }
        let Some(state) = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| s.focus(window, cx));
        match make {
            Make::Undo | Make::Redo => {
                state.update(cx, |s, cx| if make == Make::Redo { s.redo_step(window, cx) } else { s.undo_step(window, cx) });
            }
            _ => {
                let (text, sel) = {
                    let s = state.read(cx);
                    (s.value().to_string(), s.selected_range())
                };
                let scratch = self.scratch(&text, crate::sublime::plain_range(&text, &sel), cx);
                scratch.update(cx, |e, cx| e.make(make, cx));
                let (now, sel) = {
                    let e = scratch.read(cx);
                    let now = file_core::coding::keep_ends(&text, &e.text());
                    let sel = crate::sublime::own_range(&now, &e.selection_bytes());
                    (now, sel)
                };
                state.update(cx, |s, cx| {
                    if let Some((span, with)) = difference(&text, &now) {
                        s.replace_bytes(span, &with, sel.end, window, cx);
                    }
                    s.set_selected_range(sel, cx);
                });
            }
        }
        cx.notify();
    }

    /// A tool pressed. The words take the keyboard first.
    pub(crate) fn tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let make = match tool {
            Tool::Undo => Make::Undo,
            Tool::Redo => Make::Redo,
            Tool::Heading(n) => Make::Heading(n),
            Tool::Bold => Make::Bold,
            Tool::Italic => Make::Italic,
            Tool::Underline => Make::Underline,
            Tool::Strike => Make::Strike,
            Tool::Code => Make::Code,
            Tool::Link => Make::Link,
            Tool::Bullets => Make::List(Listed::Bullets),
            Tool::Numbers => Make::List(Listed::Numbers),
            Tool::Tasks => Make::List(Listed::Tasks),
            Tool::Quote => Make::Quote,
            Tool::Outdent => Make::Outdent,
            Tool::Indent => Make::Indent,
            Tool::Table => Make::Table,
            Tool::Picture => return self.bring_picture(window, cx),
            Tool::Comment | Tool::MoveUp | Tool::MoveDown | Tool::Duplicate => return self.code_tool(tool, window, cx),
        };
        if matches!(make, Make::Indent | Make::Outdent) && self.canvas().is_none() && self.tool_set() == ToolSet::Code {
            return self.code_tool(tool, window, cx);
        }
        self.make(make, window, cx);
    }

    /// One of the code editor's own.
    fn code_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| s.focus(window, cx));
        let focus = state.read(cx).focus_handle(cx);
        let act: Box<dyn Action> = match tool {
            Tool::Comment => {
                if crate::editing::comment_marks(&self.path).0.is_some() { Box::new(sublime::ToggleComment) } else { Box::new(sublime::ToggleBlockComment) }
            }
            Tool::MoveUp => Box::new(sublime::SwapLineUp),
            Tool::MoveDown => Box::new(sublime::SwapLineDown),
            Tool::Duplicate => Box::new(sublime::DuplicateLine),
            Tool::Indent => Box::new(gpui_component::input::Indent),
            Tool::Outdent => Box::new(gpui_component::input::Outdent),
            _ => return,
        };
        // Once the editor has the keyboard: its actions are heard there.
        window.defer(cx, move |window, cx| focus.dispatch_action(&*act, window, cx));
    }

    /// ⌘F, and ⌥⌘F with the replace row, for whatever shows.
    pub(crate) fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(grid) = self.grid().cloned() {
            grid.update(cx, |s, cx| s.find_open(replace, window, cx));
            return;
        }
        if let Some(word) = self.word_here() {
            word.update(cx, |w, cx| w.find_open(replace, window, cx));
            return;
        }
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, cx| d.find_open(window, cx));
            return;
        }
        if self.canvas().is_some() {
            self.doc_find_open(replace, window, cx);
            return;
        }
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.find_open(window, cx));
            return;
        }
        if let Some(state) = self.editor.as_ref().filter(|_| self.writes_here()).map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| s.focus(window, cx));
            let focus = state.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| if replace { focus.dispatch_action(&gpui_component::input::Replace, window, cx) } else { focus.dispatch_action(&gpui_component::input::Search, window, cx) });
            return;
        }
        window.focus(&self.focus, cx);
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.text_find_open_here(window, cx);
                cx.notify();
            });
        });
    }

    /// A press on a Find or a Replace button: the find out, or, out already,
    /// away. Replace with the find out and no replace row puts the row out.
    pub(crate) fn find_turn(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if (replace && !self.replacing(cx)) || !self.find_shut(window, cx) {
            self.find(replace, window, cx);
        }
    }

    /// ⌘F and ⌥⌘F: as the buttons, once the keyboard is in the find's own
    /// field; from the file, the keyboard goes there first.
    pub(crate) fn find_key(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding(cx) && self.find_held(window, cx) {
            self.find_turn(replace, window, cx);
        } else {
            self.find(replace, window, cx);
        }
    }

    /// Whether the find out has its replace row.
    fn replacing(&self, cx: &App) -> bool {
        if let Some(grid) = self.grid() {
            return grid.read(cx).replacing();
        }
        if let Some(word) = self.word_here() {
            return word.read(cx).replacing();
        }
        if self.canvas().is_some() {
            return self.doc_canvas.as_ref().is_some_and(|c| c.find.read(cx).is_replacing());
        }
        self.editor.as_ref().filter(|_| self.writes_here()).is_some_and(|ed| {
            let state = ed.state.read(cx);
            let find = state.search_session();
            find.open && find.replace_mode
        })
    }

    /// Whether the find's field has the keyboard, where the find is this
    /// crate's own: the toolkit's card hears its keys itself.
    fn find_held(&self, window: &Window, cx: &App) -> bool {
        if let Some(grid) = self.grid() {
            return grid.read(cx).find_held(window, cx);
        }
        if let Some(word) = self.word_here() {
            return word.read(cx).find_held(window, cx);
        }
        if let Some(deck) = self.deck() {
            return deck.read(cx).find_held(window, cx);
        }
        if let Some(reader) = &self.reader {
            return reader.read(cx).find_held(window, cx);
        }
        self.find_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Whether there are words here to look through.
    pub(crate) fn finds(&self) -> bool {
        !matches!(self.tool_set(), ToolSet::None) || self.find_here()
    }

    /// Whether the find is out.
    pub(crate) fn finding(&self, cx: &App) -> bool {
        if let Some(grid) = self.grid() {
            return grid.read(cx).finding();
        }
        if let Some(word) = self.word_here() {
            return word.read(cx).finding();
        }
        if let Some(deck) = self.deck() {
            return deck.read(cx).finding();
        }
        if self.canvas().is_some() {
            return self.doc_canvas.as_ref().is_some_and(|c| c.find.read(cx).is_open());
        }
        if let Some(reader) = &self.reader {
            return reader.read(cx).now().find;
        }
        if let Some(ed) = self.editor.as_ref().filter(|_| self.writes_here()) {
            return ed.state.read(cx).search_session().open;
        }
        self.text_find_open
    }

    /// The find put away: whether it was out.
    pub(crate) fn find_shut(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.finding(cx) {
            return false;
        }
        if let Some(grid) = self.grid().cloned() {
            grid.update(cx, |s, cx| s.find_close(window, cx));
        } else if let Some(word) = self.word_here() {
            word.update(cx, |w, cx| w.find_close(window, cx));
        } else if let Some(deck) = self.deck().cloned() {
            deck.update(cx, |d, cx| d.find_close(window, cx));
        } else if let Some(find) = self.canvas().and(self.doc_canvas.as_ref()).map(|c| c.find.clone()) {
            find.update(cx, |f, cx| f.hide(window, cx));
        } else if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.find_close(window, cx));
        } else if let Some(state) = self.editor.as_ref().filter(|_| self.writes_here()).map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| {
                s.close_search(cx);
                s.focus(window, cx);
            });
        } else {
            self.text_find_close(window, cx);
        }
        true
    }

    /// Whether what shows is the code editor.
    pub(crate) fn writes_here(&self) -> bool {
        self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Code(..)) || (self.raw && shows_two_ways(v)))
    }

    /// Pictures chosen and put in at the caret, by their paths from the
    /// file's folder.
    fn bring_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = crate::ask::pictures(true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(files) = ask.await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.put_files(&files, window, cx));
        })
        .detach();
    }

    /// Files put in at the caret as links, a picture as a picture.
    pub fn put_files(&mut self, files: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if let Some(word) = self.word_here() {
            return word.update(cx, |w, cx| w.put_files(files, cx));
        }
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, cx| d.put_files(files, cx));
            return;
        }
        let root = self.root();
        let words: Vec<String> = files
            .iter()
            .map(|f| {
                let at = relative(f, &root);
                let at = if at.contains([' ', '(', ')']) { format!("<{at}>") } else { at };
                let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                format!("{}[{name}]({at})", if is_picture(f) { "!" } else { "" })
            })
            .collect();
        // Pictures are blocks of their own: in the words the caret was in,
        // one split the line.
        let words = words.join("\n\n");
        match self.canvas().filter(|_| files.iter().all(|f| is_picture(f)) && doc::dialect_of(&self.path).is_none()) {
            Some(editor) => drop(editor.update(cx, |e, cx| e.put_block(&words, cx))),
            None => self.type_in(&words, window, cx),
        }
    }

    /// Words put in at the caret, whichever way the file shows.
    pub(crate) fn type_in(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(grid) = self.grid().cloned() {
            return grid.update(cx, |s, cx| s.type_in(words, window, cx));
        }
        if let Some(word) = self.word_here() {
            return word.update(cx, |w, cx| EntityInputHandler::replace_text_in_range(w, None, words, window, cx));
        }
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, cx| d.type_in(words, cx));
            return;
        }
        if let Some(editor) = self.canvas() {
            editor.update(cx, |e, cx| EntityInputHandler::replace_text_in_range(e, None, words, window, cx));
        } else if let Some(state) = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| EntityInputHandler::replace_text_in_range(s, None, words, window, cx));
        }
    }
}

/// A file's path from a folder, with `..` where it stands beside it, or
/// whole where the two share nothing.
fn relative(file: &Path, from: &Path) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (file.components().collect(), from.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same < 2 {
        return file.to_string_lossy().to_string();
    }
    let up = std::iter::repeat_n("..".to_string(), b.len() - same);
    up.chain(a[same..].iter().map(|c| c.as_os_str().to_string_lossy().to_string())).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::relative;
    use std::path::Path;

    #[test]
    fn a_picture_is_named_from_the_files_folder() {
        let r = |f: &str, d: &str| relative(Path::new(f), Path::new(d));
        assert_eq!(r("/home/a/notes/pic.png", "/home/a/notes"), "pic.png");
        assert_eq!(r("/home/a/img/pic.png", "/home/a/notes"), "../img/pic.png");
        assert_eq!(r("/var/pic.png", "/home/a"), "/var/pic.png");
    }
}
