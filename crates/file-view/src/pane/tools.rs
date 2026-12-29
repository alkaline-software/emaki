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
            FileBody::Notebook(_) if self.doc_editable() => ToolSet::Prose,
            FileBody::Markdown(_) => ToolSet::None,
            FileBody::Code(..) => ToolSet::Code,
            _ if self.raw => ToolSet::Code,
            _ => ToolSet::None,
        }
    }

    /// The Word document showing.
    pub(crate) fn word_here(&self) -> Option<crate::written::Office<crate::word::WordPane>> {
        self.word.clone().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)))
    }

    /// Whether a picture let go on the file is put in its words.
    pub fn takes_pictures(&self) -> bool {
        matches!(self.tool_set(), ToolSet::Prose | ToolSet::Word) || self.book().is_some()
    }

    /// The grid of a workbook, which has pictures over its cells; a table that
    /// is a text has none.
    fn book(&self) -> Option<crate::written::Office<crate::sheet::SheetPane>> {
        let book = self.path.extension().is_some_and(|e| crate::sheet::data::is_book(&e.to_string_lossy().to_ascii_lowercase()));
        self.grid().filter(|_| book).cloned()
    }

    /// The canvas, when the file is written in as it reads.
    pub(super) fn canvas(&self) -> Option<Entity<crate::live::Editor>> {
        self.doc_canvas.as_ref().filter(|_| self.doc_editable() && !self.hand_beside).map(|c| c.editor.clone())
    }

    /// What the words at the caret have.
    pub fn here(&self, cx: &mut Context<Self>) -> Here {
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
        self.scratch_at(text, vec![(sel, false)], cx)
    }

    /// The same with every caret there is, the main one first.
    fn scratch_at(&self, text: &str, carets: Vec<(std::ops::Range<usize>, bool)>, cx: &mut Context<Self>) -> Entity<crate::live::Editor> {
        let dialect = doc::dialect_of(&self.path);
        cx.new(|cx| {
            let mut e = crate::live::Editor::new(cx);
            e.set_dialect(dialect, cx);
            e.set_header(dialect.is_none(), cx);
            e.set_text(text, cx);
            e.set_selections_bytes(carets, cx);
            e
        })
    }

    /// Something made of the words at the caret, or put in there, whichever
    /// way the file shows.
    pub fn make(&mut self, make: Make, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading_only {
            return;
        }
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
                self.raw_history(make == Make::Redo, window, cx);
            }
            _ => {
                self.by_scratch(&state, |e, cx| {
                    e.make(make, cx);
                    true
                }, window, cx);
            }
        }
        cx.notify();
    }

    /// The editor of the text as it is written, where the words' tools act on it.
    fn raw_words(&self) -> Option<Entity<gpui_component::input::EditorState>> {
        self.editor.as_ref().filter(|ed| ed.saved.is_some() && !self.reading_only && self.tool_set() == ToolSet::Prose).map(|ed| ed.state.clone())
    }

    /// Something asked of the words at the caret, whichever way the file shows.
    pub(super) fn asked_of_words<T>(&self, ask: impl FnOnce(&crate::live::Editor) -> Option<T>, cx: &mut Context<Self>) -> Option<T> {
        if let Some(editor) = self.canvas() {
            return ask(editor.read(cx));
        }
        let state = self.raw_words()?;
        let (text, sel) = {
            let s = state.read(cx);
            (s.value().to_string(), s.selected_range())
        };
        let editor = self.scratch(&text, crate::sublime::plain_range(&text, &sel), cx);
        ask(editor.read(cx))
    }

    /// Something done to them, with the keyboard back in the words.
    pub(super) fn done_to_words(&mut self, does: impl FnOnce(&mut crate::live::Editor, &mut Context<crate::live::Editor>), window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.canvas() {
            let focus = editor.read(cx).keyboard();
            window.focus(&focus, cx);
            editor.update(cx, does);
        } else if let Some(state) = self.raw_words() {
            state.update(cx, |s, cx| s.focus(window, cx));
            self.by_scratch(&state, |e, cx| {
                does(e, cx);
                true
            }, window, cx);
        }
        cx.notify();
    }

    /// `act` done by the rendered editor to the text as it is written, one step
    /// of undo. False where it did nothing.
    fn by_scratch(&mut self, state: &Entity<gpui_component::input::EditorState>, act: impl FnOnce(&mut crate::live::Editor, &mut Context<crate::live::Editor>) -> bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (text, carets) = {
            let s = state.read(cx);
            (s.value().to_string(), s.selections())
        };
        let several = carets.len() > 1;
        let carets = carets.into_iter().map(|(sel, back)| (crate::sublime::plain_range(&text, &sel), back && several)).collect();
        let scratch = self.scratch_at(&text, carets, cx);
        if !scratch.update(cx, act) {
            return false;
        }
        let (now, carets) = {
            let e = scratch.read(cx);
            let now = file_core::coding::keep_ends(&text, &e.text());
            let carets: Vec<_> = e.selections_bytes().into_iter().map(|(sel, back)| (crate::sublime::own_range(&now, &sel), back)).collect();
            (now, carets)
        };
        let sel = carets[0].0.clone();
        state.update(cx, |s, cx| {
            let edit = difference(&text, &now);
            if several {
                return match edit {
                    Some((range, with)) => s.change_to(range, &with, carets, window, cx),
                    None => s.set_selections(carets, cx),
                };
            }
            let edit = edit.map(|(range, with)| crate::sublime::Edit { range, with, select: sel.clone() });
            match edit {
                Some(edit) => crate::sublime::put(s, edit, window, cx),
                None => s.set_selected_range(sel, cx),
            }
        });
        true
    }

    /// ↩, ⇥ and ⇧⇥ in a list or a quote of a text as it is written, done as the
    /// rendered side does them; `lists` for a list alone. False anywhere else: the code editor's own.
    pub(crate) fn raw_item(&mut self, lists: bool, act: fn(&mut crate::live::Editor, &mut Context<crate::live::Editor>), window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.raw_prose() else { return false };
        // Told from the line alone first: the whole text is read for no other.
        let marked = {
            let s = state.read(cx);
            let text = s.text();
            s.selections().into_iter().any(|(sel, _)| {
                let line: String = text.line(text.byte_to_line_idx(sel.start, ropey::LineType::LF), ropey::LineType::LF).chars().take(200).collect();
                crate::live::begins_block(&line)
            })
        };
        marked && self.by_scratch(&state, |e, cx| {
            let here = e.in_item(lists);
            if here {
                act(e, cx);
            }
            here
        }, window, cx)
    }

    /// The editor of a text of words that shows as it is written and may be
    /// written in, where it is short enough to be read whole at a key.
    fn raw_prose(&self) -> Option<Entity<gpui_component::input::EditorState>> {
        (self.by_raw() && self.doc_writable() && !doc::notebook(&self.path)).then(|| self.editor.as_ref().map(|ed| ed.state.clone())).flatten()
    }

    /// An address pasted on words selected in a text as it is written is their
    /// link. False for any other paste.
    pub(crate) fn raw_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.raw_prose() else { return false };
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return false };
        if crate::live::address(&text).is_none() || state.read(cx).selected_range().is_empty() || state.read(cx).caret_count() > 1 {
            return false;
        }
        self.by_scratch(&state, |e, cx| e.link_to(&text, cx), window, cx)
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
            deck.update(cx, |d, cx| d.find_open_with(replace, window, cx));
            return;
        }
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.find_open(window, cx));
            return;
        }
        self.text_find_open(replace, window, cx);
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
        if let Some(deck) = self.deck() {
            return deck.read(cx).replacing();
        }
        self.text_find_replacing()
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
        self.text_find_held(window, cx)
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
        if let Some(reader) = &self.reader {
            return reader.read(cx).now(cx).find;
        }
        self.finder.open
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
        } else if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.find_close(window, cx));
        } else {
            self.text_find_close(window, cx);
        }
        true
    }

    /// Whether what shows is the code editor.
    pub(crate) fn writes_here(&self) -> bool {
        self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Code(..)) || (self.by_raw() && shows_two_ways(v)))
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
        if self.reading_only {
            return;
        }
        if let Some(word) = self.word_here() {
            return word.update(cx, |w, cx| w.put_files(files, cx));
        }
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, cx| d.put_files(files, cx));
            return;
        }
        if let Some(grid) = self.book() {
            return grid.update(cx, |g, cx| g.put_files(files, cx));
        }
        let (root, dialect) = (self.root(), doc::dialect_of(&self.path));
        // Where the product keeps what a note shows, and written as it writes
        // it: beside the file, and by its path, where it says nothing.
        let (notes, mut brought) = (crate::notes(), Vec::new());
        for file in files {
            match notes.bring(&self.path, file) {
                Ok(file) => brought.push(file),
                Err(e) => cx.emit(PaneEvent::Bad(tf("Could not read it: {e}", &[("e", &e)]))),
            }
        }
        let files = &brought[..];
        if files.is_empty() {
            return;
        }
        let words: Vec<String> = files.iter().map(|f| notes.reference(&self.path, f).filter(|_| dialect.is_none()).unwrap_or_else(|| file_words(f, &relative(f, &root), dialect))).collect();
        // Pictures are blocks of their own: in the words the caret was in,
        // one split the line.
        let words = words.join("\n\n");
        let blocks = dialect.is_none() && words.lines().all(|l| l.is_empty() || file_core::notes::lone(l, true).is_some());
        match (self.canvas().filter(|_| blocks), self.raw_prose().filter(|_| blocks)) {
            (Some(editor), _) => drop(editor.update(cx, |e, cx| e.put_block(&words, cx))),
            (None, Some(state)) => {
                self.by_scratch(&state, |e, cx| {
                    e.put_block(&words, cx);
                    true
                }, window, cx);
            }
            _ => self.type_in(&words, window, cx),
        }
    }

    /// What is on the clipboard put in a text of words, where it is a picture or
    /// files and no words: a picture is written beside the file, as a picture
    /// of its own, and named where the caret is. False for any other paste.
    pub(crate) fn paste_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.canvas().map(|e| e.read(cx).keyboard()).or_else(|| self.raw_prose().map(|s| s.read(cx).focus_handle(cx)));
        if self.reading_only || self.tool_set() != ToolSet::Prose || !here.is_some_and(|h| h.is_focused(window)) {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else { return false };
        let mut files = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::String(s) if !s.text().trim().is_empty() => return false,
                ClipboardEntry::ExternalPaths(paths) => files.extend(paths.paths().iter().cloned()),
                _ => {}
            }
        }
        let picture = item.entries().iter().find_map(|e| if let ClipboardEntry::Image(i) = e { Some(i.clone()) } else { None });
        if let (true, Some(picture)) = (files.is_empty(), picture) {
            if self.untitled.is_some() {
                cx.emit(PaneEvent::Bad(t("A picture is kept beside the file. Save the file first.").to_string()));
                return true;
            }
            match crate::notes().keep(&self.path, picture.format.extension(), &picture.bytes) {
                Ok(path) => files.push(path),
                Err(e) => {
                    cx.emit(PaneEvent::Bad(tf("The picture could not be written: {e}", &[("e", &e)])));
                    return true;
                }
            }
        }
        if files.is_empty() {
            return false;
        }
        self.put_files(&files, window, cx);
        true
    }

    /// ⇧⌘V: the clipboard's words with none of their looks, where the keyboard is
    /// in the file's own words. False with it in a field.
    pub(crate) fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(word) = self.word_here() {
            return word.update(cx, |w, cx| w.paste_plain_key(window, cx));
        }
        if let Some(deck) = self.deck().cloned() {
            return deck.update(cx, |d, cx| d.paste_plain_key(window, cx));
        }
        if let Some(grid) = self.grid().cloned() {
            return grid.update(cx, |s, cx| s.paste_plain_key(window, cx));
        }
        if let Some(editor) = self.canvas().filter(|e| e.read(cx).keyboard().is_focused(window)) {
            editor.update(cx, |e, cx| e.paste_plain(cx));
            return true;
        }
        let Some(state) = self.editor.as_ref().filter(|ed| ed.saved.is_some() && !self.reading_only).map(|ed| ed.state.clone()) else { return false };
        if !state.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        // Nothing is made of an address or a picture here, as Paste does before the
        // editor hears it (`paste_files`, `raw_link`).
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| !t.is_empty()) {
            state.update(cx, |s, cx| match s.caret_count() {
                1 => {
                    let at = s.selected_range();
                    s.replace_bytes(at.clone(), &text, at.start + text.len(), window, cx);
                }
                _ => EntityInputHandler::replace_text_in_range(s, None, &text, window, cx),
            });
        }
        true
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

/// A file named in a text's language, at `at` from the text's folder: a picture
/// as one, any other as a link.
fn file_words(file: &Path, at: &str, dialect: Option<crate::live::Dialect>) -> String {
    let (name, picture) = (file.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), is_picture(file));
    match dialect {
        None => {
            let at = if at.contains([' ', '(', ')']) { format!("<{at}>") } else { at.to_string() };
            format!("{}[{name}]({at})", if picture { "!" } else { "" })
        }
        Some(crate::live::Dialect::Typst) if picture => format!("#image(\"{at}\")"),
        Some(crate::live::Dialect::Typst) => format!("#link(\"{at}\")[{name}]"),
        Some(crate::live::Dialect::Latex) if picture => format!("\\includegraphics{{{at}}}"),
        Some(crate::live::Dialect::Latex) => format!("\\href{{{at}}}{{{name}}}"),
    }
}

/// A file's path from a folder, with `..` where it stands beside it, or
/// whole where the two share nothing.
pub(super) fn relative(file: &Path, from: &Path) -> String {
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
    use file_core::notes::beside_as;
    use super::{file_words, relative};
    use crate::live::Dialect;
    use std::path::Path;

    #[test]
    fn a_picture_pasted_takes_no_files_name() {
        let dir = std::env::temp_dir().join(format!("beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names: Vec<_> = (0..3).map(|_| beside_as(&dir, "image", "png", b"x").unwrap().file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["image.png", "image-1.png", "image-2.png"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_is_named_in_the_texts_language() {
        let of = |file: &str, d| file_words(Path::new(file), file, d);
        assert_eq!(of("a b.png", None), "![a b](<a b.png>)");
        assert_eq!(of("a.pdf", None), "[a](a.pdf)");
        assert_eq!(of("a.png", Some(Dialect::Typst)), "#image(\"a.png\")");
        assert_eq!(of("a.png", Some(Dialect::Latex)), "\\includegraphics{a.png}");
    }

    #[test]
    fn a_picture_is_named_from_the_files_folder() {
        let r = |f: &str, d: &str| relative(Path::new(f), Path::new(d));
        assert_eq!(r("/home/a/notes/pic.png", "/home/a/notes"), "pic.png");
        assert_eq!(r("/home/a/img/pic.png", "/home/a/notes"), "../img/pic.png");
        assert_eq!(r("/var/pic.png", "/home/a"), "/var/pic.png");
    }
}
