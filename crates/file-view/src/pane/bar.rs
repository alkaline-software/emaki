//! The tools of a file that is no document of Office's: a text as it reads
//! and as it is written, code, a PDF, a page of HTML. They are drawn as
//! those of Word, Excel and PowerPoint are (`ribbon.rs`), in a row by itself
//! with the rest under it. What each does is the pane's (`pane/tools.rs`)
//! or the reader's. A table that is a text has its own (`sheet/strip.rs`).

use super::*;
use crate::i18n::phrase;
use crate::live::{Block, Dialect, Here, Listed, Make};
use crate::menu::Entry;
use crate::ribbon::{call, menu, row, set, named, Hue, Kept, Ribbon, Set, Tool as Button};
use crate::size::Fit;
use crate::sublime;
use crate::widgets::Anchors;

/// The narrowest row in which the button to the marking tools has its name.
const NAMED: f32 = 980.;
/// Which tools a file has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bar {
    /// Being read, or nothing that can be done.
    None,
    Prose,
    Code,
    Pdf,
    /// A PDF as it is marked: these tools in place of the reader's.
    Marks,
    /// Read and not written in: a page of HTML, a notebook, a text too
    /// large for the rendered editor.
    Read,
    /// No file has it: the page of a thing the caret is in.
    Own,
}

/// What the tools are drawn from, read as the row is about to be.
#[derive(Clone, Default)]
pub(crate) struct Now {
    here: Here,
    dirty: bool,
    dialect: Option<Dialect>,
    quarto: bool,
    /// The language has marks for a comment, folds, a formatter.
    comments: bool,
    forms: bool,
    /// A notebook whose cells can be run: whether the caret is in one, whether one is at work, whether its kernel is there, and the kernel's name.
    runs: Option<(bool, bool, bool, SharedString)>,
    pdf: crate::reader::Now,
}

/// A tool of the file's own words.
fn word(id: &'static str, icon: &'static str, words: &'static str, act: crate::ribbon::Act<Pane>) -> Button<Pane> {
    call(id, icon, words, act)
}

/// One that has its keys among the shortcuts, by its id there.
fn keyed(id: &'static str, icon: &'static str, words: &'static str, keys: &str, act: crate::ribbon::Act<Pane>) -> Button<Pane> {
    call(id, icon, words, act).keys(crate::shortcuts::signs(keys))
}

/// One of the code editor's own commands.
macro_rules! edit {
    ($id:literal, $icon:literal, $words:expr, $keys:literal, $act:expr) => {
        keyed($id, $icon, $words, $keys, |p: &mut Pane, window, cx| p.edit_do(Box::new($act), window, cx))
    };
}

/// One of the reader's.
macro_rules! read {
    ($id:literal, $icon:literal, $words:expr, $keys:literal, $does:expr) => {
        keyed($id, $icon, $words, $keys, |p: &mut Pane, window, cx| {
            if let Some(reader) = p.reader.clone() {
                let does: fn(&mut crate::reader::Reader, &mut Window, &mut Context<crate::reader::Reader>) = $does;
                reader.update(cx, |r, cx| does(r, window, cx));
            }
        })
        .reads()
    };
}

impl Pane {
    /// The tools of what shows now, and what they are drawn from.
    pub(crate) fn bar_sync(&mut self, cx: &mut Context<Self>) {
        let to = match self.tool_set() {
            ToolSet::Prose => Bar::Prose,
            ToolSet::Code => Bar::Code,
            ToolSet::Pages if self.reader.as_ref().is_some_and(|r| r.read(cx).now(cx).marks.out) => Bar::Marks,
            ToolSet::Pages => Bar::Pdf,
            ToolSet::None if self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_) | FileBody::Notebook(_) | FileBody::Html(_))) => Bar::Read,
            _ => Bar::None,
        };
        // A file just read has its tools at once; turned over, one's go as
        // the other's come.
        if self.bar.on == Bar::None {
            self.bar = Kept::new(to);
        } else {
            self.bar.turn(to);
        }
        let written = matches!(to, Bar::Prose | Bar::Code);
        self.bar_now = Now {
            here: if written { self.here(cx) } else { Here::default() },
            dirty: self.dirty(cx),
            dialect: doc::dialect_of(&self.path),
            quarto: self.path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["qmd", "rmd"].contains(&e.to_ascii_lowercase().as_str())),
            comments: written && {
                let (line, block) = crate::editing::comment_marks(&self.path);
                line.is_some() || block.is_some()
            },
            forms: written && self.form_key().is_some(),
            runs: (to == Bar::Prose && self.runs_cells()).then(|| (self.canvas().is_some_and(|e| e.read(cx).in_code_cell()), self.runs.busy(), self.runs.there(), self.kernel_title().unwrap_or_else(|| t("Kernel").into()))),
            pdf: self.reader.as_ref().map(|r| r.read(cx).now(cx)).unwrap_or_default(),
        };
    }

    pub(crate) fn bar_dirty(&self) -> bool {
        self.bar_now.dirty
    }

    /// What a file read as text writes in, where it does.
    pub(crate) fn bar_writes(&self) -> bool {
        matches!(self.bar.on, Bar::Prose | Bar::Code | Bar::Pdf | Bar::Marks)
    }

    /// A choice of a menu the row dropped.
    pub(crate) fn bar_pick(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = id.strip_prefix("tool:") {
            return self.press_folded(what, id, window, cx);
        }
        if let Some((cmd, with)) = crate::ribbon::command(id) {
            self.command(cmd, with, cx);
        }
        if let Some(name) = self.runs.chosen.take() {
            self.choose_kernel(&name, window, cx);
        }
        if let Some(make) = self.bar_makes.take() {
            self.make(make, window, cx);
        }
    }

    /// A command of the code editor's, heard where the keyboard is once the
    /// editor has it.
    fn edit_do(&mut self, act: Box<dyn Action>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| s.focus(window, cx));
        let focus = state.read(cx).focus_handle(cx);
        window.defer(cx, move |window, cx| focus.dispatch_action(&*act, window, cx));
    }

    fn prose_tools(&self) -> Vec<Set<Self>> {
        let n = &self.bar_now;
        let h = &n.here;
        let md = n.dialect.is_none();
        let latex = n.dialect == Some(Dialect::Latex);
        // A line of a table or of code is no heading's and no list's.
        let line = !h.fixed;
        let mut lists = Vec::new();
        if !latex {
            lists.extend([
                word("tool-bullets", "icons/list-bullets.svg", phrase("Bulleted List"), |p, w, cx| p.tool(Tool::Bullets, w, cx)).lit(h.list == Some(Listed::Bullets)).live(line),
                word("tool-numbers", "icons/list-numbers.svg", phrase("Numbered List"), |p, w, cx| p.tool(Tool::Numbers, w, cx)).lit(h.list == Some(Listed::Numbers)).live(line),
            ]);
        }
        if md {
            lists.extend([
                word("tool-tasks", "icons/checkbox.svg", phrase("Task List"), |p, w, cx| p.tool(Tool::Tasks, w, cx)).lit(h.list == Some(Listed::Tasks)).live(line),
                word("tool-quote", "icons/blockquote.svg", phrase("Quote"), |p, w, cx| p.tool(Tool::Quote, w, cx)).lit(h.quote).live(line),
            ]);
        }
        if !latex {
            lists.extend([
                word("tool-outdent", "icons/indent-decrease.svg", phrase("Outdent"), |p, w, cx| p.tool(Tool::Outdent, w, cx)).live(line),
                word("tool-indent", "icons/indent-increase.svg", phrase("Indent"), |p, w, cx| p.tool(Tool::Indent, w, cx)).live(line),
            ]);
        }
        let mut puts = Vec::new();
        if md {
            puts.extend([
                word("tool-table", "icons/insert-table.svg", phrase("Insert Table"), |p, w, cx| p.tool(Tool::Table, w, cx)).live(line),
                word("tool-picture", "icons/photo.svg", phrase("Insert Picture…"), |p, w, cx| p.tool(Tool::Picture, w, cx)),
            ]);
        }
        // Among code's keys ⌘K begins a chord.
        let linked = crate::host::link_key() && !self.by_raw();
        let mut marks = vec![
            word("tool-bold", "icons/bold.svg", phrase("Bold (⌘B)"), |p, w, cx| p.tool(Tool::Bold, w, cx)).lit(h.bold),
            word("tool-italic", "icons/italic.svg", phrase("Italic (⌘I)"), |p, w, cx| p.tool(Tool::Italic, w, cx)).lit(h.italic),
            word("tool-underline", "icons/underline.svg", phrase("Underline (⌘U)"), |p, w, cx| p.tool(Tool::Underline, w, cx)).lit(h.underline),
            word("tool-strike", "icons/strikethrough.svg", phrase("Strikethrough"), |p, w, cx| p.tool(Tool::Strike, w, cx)).lit(h.strike).keys("⌘⇧X"),
            word("tool-link", "icons/link.svg", phrase("Link"), |p, w, cx| p.tool(Tool::Link, w, cx)).lit(h.link).keys(if linked { "⌘K" } else { "" }),
            word("tool-code", "icons/code.svg", phrase("Code"), |p, w, cx| p.tool(Tool::Code, w, cx)).lit(h.code).keys("⌘⇧C"),
        ];
        if md {
            marks.extend([
                word("tool-highlight", "icons/highlight.svg", phrase("Highlight"), |p, w, cx| p.make(Make::Highlight, w, cx)).lit(h.highlight),
                word("tool-sub", "icons/subscript.svg", phrase("Subscript"), |p, w, cx| p.make(Make::Subscript, w, cx)).lit(h.sub),
                word("tool-sup", "icons/superscript.svg", phrase("Superscript"), |p, w, cx| p.make(Make::Superscript, w, cx)).lit(h.sup),
            ]);
        }
        let mut more = vec![
            word("tool-code-block", "icons/braces.svg", phrase("Code Block"), |p, w, cx| p.make(Make::Block(Block::Code), w, cx)),
            word("tool-equation", "icons/equation.svg", phrase("Equation"), |p, w, cx| p.make(Make::Block(Block::Equation), w, cx)),
        ];
        if md {
            let kind = |id: &str, icon: &'static str, words: &'static str| row("callout", serde_json::json!(id), icon, t(words));
            more.extend([
                menu(
                    "tool-callout",
                    "icons/message.svg",
                    phrase("Callout Box"),
                    vec![
                        kind("note", "icons/callout/note.svg", phrase("Note")),
                        kind("tip", "icons/callout/tip.svg", phrase("Tip")),
                        kind("important", "icons/callout/important.svg", phrase("Important")),
                        kind("warning", "icons/callout/warning.svg", phrase("Warning")),
                        kind("caution", "icons/callout/caution.svg", phrase("Caution")),
                    ],
                ),
                word("tool-footnote", "icons/asterisk.svg", phrase("Footnote"), |p, w, cx| p.make(Make::Block(Block::Footnote), w, cx)),
                word("tool-rule", "icons/minus.svg", phrase("Horizontal Line"), |p, w, cx| p.make(Make::Block(Block::Rule), w, cx)),
            ]);
        }
        let runs = n.runs.as_ref().map(|(here, busy, there, kernel)| {
            named(Hue::Data, vec![
                word("tool-run", "icons/play.svg", phrase("Run Cell"), |p, w, cx| {
                    p.run_here(false, w, cx);
                })
                .short(phrase("Run"))
                .keys("⌘↩")
                .live(*here),
                word("tool-run-all", "icons/player-skip-forward.svg", phrase("Run All"), |p, w, cx| p.run_all(w, cx)),
                word("tool-interrupt", "icons/stop.svg", phrase("Interrupt"), |p, w, cx| p.interrupt(w, cx)).live(*busy),
                word("tool-restart", "icons/refresh-cw.svg", phrase("Restart Kernel"), |p, w, cx| p.restart_kernel(w, cx)).short(phrase("Restart")).live(*there),
                word("tool-kernel", "icons/cpu.svg", phrase("Kernel"), |p, _, cx| p.drop_kernels(cx)).face(crate::ribbon::Face::Words(kernel.to_string(), 150.)),
            ])
        });
        let mut sets = vec![
            set(Hue::Text, vec![
                word("tool-h1", "icons/h-1.svg", phrase("Heading 1"), |p, w, cx| p.tool(Tool::Heading(1), w, cx)).lit(h.heading == 1).live(line),
                word("tool-h2", "icons/h-2.svg", phrase("Heading 2"), |p, w, cx| p.tool(Tool::Heading(2), w, cx)).lit(h.heading == 2).live(line),
                word("tool-h3", "icons/h-3.svg", phrase("Heading 3"), |p, w, cx| p.tool(Tool::Heading(3), w, cx)).lit(h.heading == 3).live(line),
            ]),
            set(Hue::Text, marks),
            set(Hue::Lay, lists),
            set(Hue::Put, puts),
            named(Hue::Put, more),
        ];
        sets.push(named(Hue::Plain, self.find_tools(true)));
        // A notebook's first are those that run it.
        sets.splice(0..0, runs);
        if n.forms {
            sets.push(named(Hue::Look, vec![word("tool-form", "icons/wand.svg", phrase("Tidy Up"), |p, w, cx| p.form(w, cx))]));
        }
        sets.retain(|s| !s.tools.is_empty());
        sets
    }

    fn find_tools(&self, writes: bool) -> Vec<Button<Self>> {
        let mut all = vec![word("tool-find", "icons/search.svg", phrase("Find"), |p, w, cx| p.find_turn(false, w, cx)).keys("⌘F").reads()];
        if writes {
            all.push(word("tool-replace", "icons/replace.svg", phrase("Replace"), |p, w, cx| p.find_turn(true, w, cx)).keys("⌥⌘F"));
        }
        all
    }

    fn code_tools(&self) -> Vec<Set<Self>> {
        let n = &self.bar_now;
        let mut words = Vec::new();
        if n.comments {
            words.push(keyed("tool-comment", "icons/hash.svg", phrase("Toggle Comment"), "comment", |p, w, cx| p.tool(Tool::Comment, w, cx)).short(phrase("Comment Out")));
        }
        if n.forms {
            words.push(word("tool-form", "icons/wand.svg", phrase("Tidy Up"), |p, w, cx| p.form(w, cx)));
        }
        let mut sets = vec![
            named(Hue::Text, words),
            set(Hue::Lay, vec![
                word("tool-outdent", "icons/indent-decrease.svg", phrase("Outdent"), |p, w, cx| p.tool(Tool::Outdent, w, cx)),
                word("tool-indent", "icons/indent-increase.svg", phrase("Indent"), |p, w, cx| p.tool(Tool::Indent, w, cx)),
                keyed("tool-up", "icons/arrow-up.svg", phrase("Move Line Up"), "line-up", |p, w, cx| p.tool(Tool::MoveUp, w, cx)),
                keyed("tool-down", "icons/arrow-down.svg", phrase("Move Line Down"), "line-down", |p, w, cx| p.tool(Tool::MoveDown, w, cx)),
                keyed("tool-duplicate", "icons/copy-plus.svg", phrase("Duplicate Line"), "duplicate-line", |p, w, cx| p.tool(Tool::Duplicate, w, cx)),
                edit!("tool-line-gone", "icons/row-remove.svg", phrase("Delete Line"), "delete-line", sublime::DeleteLine),
            ]),
            named(Hue::Plain, self.find_tools(true)),
            named(Hue::Plain, vec![
                edit!("tool-next-match", "icons/list-search.svg", phrase("Select Next Match"), "next-match", sublime::FindUnderExpand).short(phrase("Next Match")),
                edit!("tool-bracket", "icons/target.svg", phrase("Jump to Bracket"), "jump-to-bracket", sublime::JumpToBracket).short(phrase("Bracket")),
            ]),
            named(Hue::Look, vec![
                edit!("tool-fold", "icons/fold.svg", phrase("Fold"), "fold", sublime::Fold),
                edit!("tool-unfold", "icons/unfold.svg", phrase("Unfold"), "unfold", sublime::Unfold),
            ]),
            named(Hue::Lay, vec![
                edit!("tool-join", "icons/arrows-join.svg", phrase("Join Lines"), "join-lines", sublime::JoinLines),
                edit!("tool-sort", "icons/sort-ascending.svg", phrase("Sort Lines"), "sort-lines", sublime::SortLines),
            ]),
            set(Hue::Text, vec![
                edit!("tool-upper", "icons/letter-case-upper.svg", phrase("UPPERCASE"), "upper-case", sublime::UpperCase),
                edit!("tool-lower", "icons/letter-case-lower.svg", phrase("lowercase"), "lower-case", sublime::LowerCase),
            ]),
        ];
        sets.retain(|s| !s.tools.is_empty());
        sets
    }

    fn pdf_tools(&self) -> Vec<Set<Self>> {
        let n = &self.bar_now.pdf;
        let live = n.live;
        let size = |tool: Button<Self>, fit: Fit| tool.lit(n.fit == fit && !n.contact);
        let mut sets = vec![
            set(Hue::Lay, vec![
                read!("pdf-two", "icons/book-open.svg", phrase("Two Pages"), "pdf-two", |r, _, cx| r.two_turn(cx)).lit(n.two),
                read!("pdf-left", "icons/rotate.svg", phrase("Rotate Left"), "pdf-left", |r, _, cx| r.turn_key(3, cx)),
                read!("pdf-turn", "icons/rotate-clockwise.svg", phrase("Rotate Right"), "pdf-right", |r, _, cx| r.turn_key(1, cx)),
                read!("pdf-contact", "icons/layout-grid.svg", phrase("Contact Sheet"), "pdf-contact", |r, _, cx| r.contact_turn(cx)).lit(n.contact),
            ]),
            set(Hue::Look, vec![read!("pdf-night", "icons/moon.svg", phrase("Dark Pages"), "pdf-dark", |r, _, cx| r.toggle_night(cx)).lit(n.night)]),
            set(Hue::Plain, vec![word("pdf-search", "icons/search.svg", phrase("Find"), |p, w, cx| {
                if let Some(reader) = p.reader.clone() {
                    reader.update(cx, |r, cx| if !r.find_close(w, cx) { r.find_open(w, cx) });
                }
            })
            .keys("⌘F")
            .lit(n.find)
            .reads()]),
            // The size chosen by hand is at the row's end, with these among it.
            set(Hue::Data, vec![
                size(word("pdf-page-fit", "icons/focus-2.svg", phrase("Fit Page"), |p, _, cx| p.pdf_size(Fit::Page, cx)).reads().keys(crate::shortcuts::signs("zoom-reset")), Fit::Page),
                size(word("pdf-page-wide", "icons/width-wide.svg", phrase("Fit Width"), |p, _, cx| p.pdf_size(Fit::Width, cx)).reads(), Fit::Width),
                size(word("pdf-page-whole", "icons/file.svg", phrase("Whole Page"), |p, _, cx| p.pdf_size(Fit::Whole, cx)).reads().keys(crate::shortcuts::signs("pdf-fit")), Fit::Whole),
                crate::reader::tools::magnifier(n.glass),
            ]),
            set(Hue::Plain, vec![
                read!("pdf-back", "icons/arrow-left.svg", phrase("Back"), "pdf-back", |r, _, cx| r.history(true, cx)).live(n.back),
                read!("pdf-forward", "icons/arrow-right.svg", phrase("Forward"), "pdf-forward", |r, _, cx| r.history(false, cx)).live(n.forward),
                read!("pdf-first", "icons/arrow-bar-to-left.svg", phrase("First Page"), "", |r, _, cx| r.go_page(0, true, cx)),
                read!("pdf-last", "icons/arrow-bar-to-right.svg", phrase("Last Page"), "", |r, _, cx| r.go_page(i64::MAX, true, cx)),
            ]),
            set(Hue::Put, vec![
                read!("pdf-bookmark", "icons/bookmark.svg", phrase("Bookmark This Page"), "pdf-bookmark", |r, _, cx| r.bookmark(r.page_now(), cx)).lit(n.marked),
                word("pdf-about", "icons/info-circle.svg", phrase("Document Information"), |p, w, cx| {
                    let under = p.anchors.borrow().get("pdf-about").copied();
                    if let (Some(reader), Some(under)) = (p.reader.clone(), under) {
                        reader.update(cx, |r, cx| r.about(under, w, cx));
                    }
                })
                .reads()
                .lit(n.about),
            ]),
        ];
        // Only looked at, it has those that change how it is seen: no bookmark is
        // kept, and what is said of the file is the product's to say.
        if self.looked {
            sets.truncate(5);
        }
        // Where a product has a head of its own there is no other place for it.
        if crate::host::acts_apart() && !self.looked {
            sets.insert(0, set(Hue::Put, vec![crate::reader::tools::mark_up(false, live)]));
        }
        for tool in sets.iter_mut().flat_map(|s| &mut s.tools) {
            tool.live &= live;
        }
        sets
    }

    /// The button to a PDF's marking tools, which stands at the row's left end: in the row it would move as the tools change under it.
    pub(crate) fn mark_up(&self, whole: f32, cx: &mut Context<Self>) -> Option<(AnyElement, f32)> {
        let now = self.reader.as_ref().filter(|_| !self.looked)?.read(cx).now(cx);
        Some(crate::ribbon::lone(self, &crate::reader::tools::mark_up(now.marks.out, now.live), Hue::Put, whole >= NAMED, cx))
    }

    fn pdf_size(&mut self, to: Fit, cx: &mut Context<Self>) {
        if let Some(reader) = &self.reader {
            reader.update(cx, |r, cx| r.set_size(to, cx));
        }
    }

    fn read_tools(&self) -> Vec<Set<Self>> {
        vec![
            set(Hue::Plain, self.find_tools(false).into_iter().map(|t| t.short(phrase("Find"))).collect()),
            named(Hue::Lay, vec![word("tool-elsewhere", "icons/external-link.svg", phrase("Open with default app"), |p, _, _| {
                if let Some(host) = crate::host() {
                    host.open_elsewhere(&p.path);
                }
            })
            .reads()]),
        ]
    }
}

impl Ribbon for Pane {
    type Page = Bar;
    const PAGES: &'static [(Bar, &'static str, &'static str)] = &[(Bar::Prose, "icons/pencil.svg", "Text"), (Bar::Code, "icons/code.svg", "Code"), (Bar::Pdf, "icons/file.svg", "PDF"), (Bar::Marks, "icons/pencil.svg", "Mark Up"), (Bar::Read, "icons/eye.svg", "Reading")];
    const OWN: Bar = Bar::Own;
    const THINGS: &'static [&'static str] = &[];
    const PAGED: bool = false;
    const MORE: &'static str = "tools-more";

    fn kept(&self) -> &Kept<Bar> {
        &self.bar
    }
    fn kept_mut(&mut self) -> &mut Kept<Bar> {
        &mut self.bar
    }
    fn thing(&self) -> Option<(&'static str, &'static str)> {
        None
    }
    fn sets(&self, page: Bar) -> Vec<Set<Self>> {
        match page {
            Bar::Prose => self.prose_tools(),
            Bar::Code => self.code_tools(),
            Bar::Pdf => self.pdf_tools(),
            Bar::Marks => crate::reader::tools::sets(&self.bar_now.pdf.marks, self.bar_now.pdf.live),
            Bar::Read => self.read_tools(),
            Bar::None | Bar::Own => Vec::new(),
        }
    }
    fn breaks(&self, page: Bar) -> &'static [&'static str] {
        match page {
            // LaTeX has few enough for one row.
            Bar::Prose if self.bar_now.dialect != Some(Dialect::Latex) => &["tool-code-block"],
            Bar::Code => &["tool-next-match"],
            _ => &[],
        }
    }
    fn history(&self) -> Set<Self> {
        if matches!(self.bar.on, Bar::Pdf | Bar::Marks) {
            let n = &self.bar_now.pdf.marks;
            return set(Hue::Plain, vec![
                read!("tool-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), "", |r, w, cx| r.step_back(false, w, cx)).live(n.undo),
                read!("tool-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), "", |r, w, cx| r.step_back(true, w, cx)).live(n.redo),
            ]);
        }
        set(Hue::Plain, vec![
            word("tool-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), |p, w, cx| p.tool(Tool::Undo, w, cx)).live(self.bar_now.here.undo),
            word("tool-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), |p, w, cx| p.tool(Tool::Redo, w, cx)).live(self.bar_now.here.redo),
        ])
    }
    fn lone_tools(&self) -> Vec<Button<Self>> {
        if matches!(self.bar.on, Bar::Pdf | Bar::Marks) { vec![crate::reader::tools::mark_up(self.bar.on == Bar::Marks, true)] } else { Vec::new() }
    }
    fn anchors(&self) -> &Anchors {
        &self.anchors
    }
    fn written(&self, id: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.reader.as_ref().is_some_and(|r| r.read(cx).writes_box(id, cx)).then(|| div().flex_1().into_any_element())
    }
    fn writes(&self) -> bool {
        self.bar_writes()
    }
    fn ready(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    fn command(&mut self, cmd: &str, with: serde_json::Value, _: &mut Context<Self>) {
        if let ("kernel", Some(name)) = (cmd, with.as_str()) {
            self.runs.chosen = Some(name.to_string());
        }
        const CALLOUTS: [&str; 5] = ["note", "tip", "important", "warning", "caution"];
        if let ("callout", Some(kind)) = (cmd, CALLOUTS.into_iter().find(|k| with == *k)) {
            self.bar_makes = Some(Make::Block(Block::Callout(kind, self.bar_now.quarto)));
        }
    }
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::Drop(id, under, rows));
    }
}
