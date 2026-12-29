//! A markdown or Quarto file written in as it reads (`docs/panels.md`,
//! Writing in a file as it reads).
//!
//! The whole file is one editor, the composer's (`live/`, the note editor's canvas),
//! kept for as long as the file shows: the text drawn as it reads, the
//! marks shown where the caret or the selection is. What the editor does
//! not draw (a picture, a formula, a callout, a chunk, the YAML header's
//! band) the reading view draws over its lines (`live::Piece`), as the note editor
//! draws a picture or a file's frame over its row. What is typed goes at
//! once into the file's editor, so saving and the dot are the editor's
//! either way.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use crate::live::{self, EditorEvent};
use gpui_component::input::Input;
use file_core::doc_edit::{self as text, Map};
use file_core::math::Dialect;
use file_core::check::Kind;
use gpui_component::text::{KeptViews, TextViewState, TextWaves};

use super::*;

/// The longest file written in as it reads. A letter costs what the whole text
/// does to read, some twenty milliseconds in this much of it. A library's notes
/// are written in whatever their length: they show no other way there.
pub(crate) fn most() -> usize {
    if crate::notes().library() { 16 << 20 } else { 1 << 20 }
}

/// The room around a markdown file as it reads, across and down.
pub(crate) const DOC_PAD: (f32, f32) = (18., 16.);

/// The file showing as one editor.
pub(crate) struct DocCanvas {
    pub(crate) path: PathBuf,
    pub(crate) editor: Entity<live::Editor>,
    /// The text last handed to the file's editor or taken from it.
    pub(crate) held: Held,
    /// The reading view's state for each piece, by the piece's key.
    pub(crate) states: HashMap<u64, Entity<TextViewState>>,
    pub(crate) kept: KeptViews,
    /// The marks of each piece, which draws its own words, by the piece's key.
    pub(crate) waves: HashMap<u64, TextWaves>,
    /// What the pieces were made from: the editor's count of readings and
    /// the look.
    pub(crate) made: Option<(u64, u64)>,
    /// The formulas among its words being set, and for which reading and
    /// selection they were looked for.
    formulas: HashSet<String>,
    formulas_for: Option<(u64, Range<usize>)>,
    /// What a notebook's cells printed, by the names their lines go by
    /// (`file_core::notebook`). None for any other text.
    pub(crate) printed: Option<file_core::notebook::Kept>,
    /// What each cell printed as it is drawn, by its name (`Drawn`).
    drawn: HashMap<String, Drawn>,
    /// The cells of the text, of which reading.
    cells: Option<(u64, Rc<Vec<file_core::notebook::Cell>>)>,
    /// The reading of the rendered editor whose text the file's has: with
    /// nothing typed since there is nothing to carry over.
    synced: Option<u64>,
    /// Where what the text names leads, and the lines that are one thing
    /// (`pane/things.rs`).
    pub(crate) names: things::Names,
    pub(crate) _subs: Vec<Subscription>,
}

impl Pane {
    /// Whether a notebook is one its cells can be written in: told once a
    /// reading of the file.
    fn notebook_writes(&self, v: &FileView) -> bool {
        let Some(source) = v.source.as_ref().filter(|s| s.len() <= file_core::notebook::MOST) else { return false };
        let of = Arc::as_ptr(source) as *const u8 as usize;
        if self.book_reads.get().0 != of {
            self.book_reads.set((of, file_core::notebook::read(source).is_some()));
        }
        self.book_reads.get().1
    }

    /// Whether the file showing is written in as it reads: markdown or
    /// Quarto the pane holds whole, with its editor.
    pub(crate) fn doc_editable(&self) -> bool {
        !self.raw && self.doc_writable()
    }

    /// Whether the file showing is written in as it reads when it is shown
    /// rendered: its rendered side is the rendered editor.
    pub(crate) fn doc_writable(&self) -> bool {
        self.view.as_ref().is_some_and(|v| {
            let short = match &v.body {
                FileBody::Markdown(text) => text.len() <= most(),
                FileBody::Notebook(_) => self.notebook_writes(v),
                _ => false,
            };
            short && v.source.is_some() && self.editor.as_ref().is_some_and(|ed| ed.path == v.path && ed.saved.is_some())
        })
    }

    /// The editor the file showing is drawn and written in, made when the
    /// file is another, and kept as the file's editor has it: a change
    /// made as it is written, an undo there, the disk read anew.
    pub(crate) fn doc_canvas_now(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<live::Editor>> {
        if !self.doc_editable() {
            return None;
        }
        let path = self.view.as_ref()?.path.clone();
        let state = self.editor.as_ref()?.state.clone();
        // The file's editor read whole only when its text is not what the
        // canvas holds: this runs at every frame the pane is drawn, and a
        // copy of the file at each was a quarter of a megabyte.
        let fresh = self.doc_canvas.as_ref().is_none_or(|c| c.path != path);
        let changed = fresh || self.doc_canvas.as_ref().is_some_and(|c| !c.held.is(state.read(cx).text()));
        let mut source = if changed { Held::of(state.read(cx).text()) } else { Held::default() };
        // A notebook's cells as a text of their own.
        let book = notebook(&path).then(|| if changed { file_core::notebook::read(&source) } else { Some(Default::default()) });
        let book = match book {
            Some(None) => return None,
            Some(book) => book,
            None => None,
        };
        let look = self.doc_look(cx);
        if fresh {
            let editor = cx.new(live::Editor::new);
            let scroll = self.scroll.clone();
            editor.update(cx, |e, cx| {
                e.set_look(look.clone(), cx);
                // A LaTeX or Typst file reads as its own markup; markdown
                // as markdown, its YAML header a header.
                let dialect = dialect_of(&path);
                e.set_dialect(dialect, cx);
                e.set_header(dialect.is_none() && book.is_none(), cx);
                e.set_wiki((dialect.is_none() && book.is_none()).then(things::wiki_from_the_first), cx);
                e.set_block_copy(true, cx);
                e.set_maths(dialect.is_none() && reads_as_quarto(&path).is_none(), cx);
                e.set_looks(dialect.is_none().then(|| {
                    let (path, notes, quarto) = (path.clone(), crate::notes(), reads_as_quarto(&path).is_some());
                    Rc::new(move |text: String, alone: bool| {
                        let (path, notes) = (path.clone(), notes.clone());
                        Box::new(move || file_core::export::clip::html(&text, &path, &crate::export::Named(notes), quarto, alone)) as Box<dyn FnOnce() -> String + Send>
                    }) as live::Looks
                }));
                e.set_suggests(book.is_none().then(|| path.clone()));
                e.set_notebook(book.as_ref().map(|_| file_core::notebook::lang_of(&source)));
                e.set_text(book.as_ref().map_or(&*source, |(text, _)| text), cx);
                e.scroll = scroll;
                // A press in the pane's margin beside the words or over
                // them is the editor's, as one in the composer's room is.
                // Under the last line it is the pane's (`doc_pane_pressed`).
                let page = crate::page();
                let (side, top) = (page.sides, page.top);
                // The caret stays clear of the fade at the pane's edges.
                e.set_scroll_margin(crate::look::FADE_H);
                e.set_press_room(Edges { top: px(top), right: px(side), bottom: px(0.), left: px(side) });
            });
            let subs = vec![cx.subscribe_in(&editor, window, |this, editor, ev: &EditorEvent, window, cx| match ev {
                EditorEvent::Changed => this.doc_changed(window, cx),
                // On a link, what the conversation offers on one.
                EditorEvent::Menu(at, menu) => match &menu.link {
                    Some(l) => {
                        let items = this.link_items(l, cx);
                        this.open_menu(*at, items, cx)
                    }
                    // On a mark, its corrections and nothing else, as in the
                    // editor of the file as it is written.
                    None => match &menu.issue {
                        Some(i) if !this.corrections_at(this.own_byte(i.range.start), cx).is_empty() => this.open_menu(*at, this.corrections_at(this.own_byte(i.range.start), cx), cx),
                        _ => this.doc_menu(editor, *at, menu.table.clone(), cx),
                    },
                },
                EditorEvent::RunCode(line) => this.run_line(*line, window, cx),
                EditorEvent::OpenLink(url) => this.open_link(&SharedString::from(url.clone()), window, cx),
                EditorEvent::Moved => cx.notify(),
                EditorEvent::Chose(choice, mark) => this.touch_chose(choice, mark.as_ref(), window, cx),
                _ => {}
            })];
            self.doc_canvas = Some(DocCanvas { path, editor, held: std::mem::take(&mut source), states: HashMap::new(), kept: KeptViews::default(), waves: HashMap::new(), made: None, formulas: HashSet::new(), formulas_for: None, printed: book.as_ref().map(|_| Default::default()), drawn: HashMap::new(), cells: None, synced: None, names: Default::default(), _subs: subs });
        }
        let foreign = changed && std::mem::take(&mut self.foreign_due);
        let canvas = self.doc_canvas.as_mut()?;
        if changed && !fresh {
            canvas.held = source;
            let held = canvas.held.whole();
            // One step of its undo, so what was typed here before a turn to
            // the file as written can still be taken back.
            let text = book.as_ref().map_or(&*held, |(text, _)| text);
            canvas.editor.update(cx, |e, cx| e.replace_text_quietly(text, foreign, cx));
        }
        if let (Some(kept), Some((_, more))) = (&mut canvas.printed, book) {
            kept.extend(more);
        }
        let editor = canvas.editor.clone();
        let capitals = crate::page().capitals.then(|| self.writes_english());
        let (reading, covered) = (self.reading_only, self.foot_covered);
        let language = self.told().and_then(|t| t.check).map_or_else(|| self.cfg.writing.clone().filter(|l| !crate::proof::is_auto(l)).unwrap_or_default(), str::to_string);
        let own = crate::touch::ON.then(|| crate::host().map(|h| h.choices_at_caret()).unwrap_or_default());
        editor.update(cx, |e, cx| {
            if *e.look() != look {
                e.set_look(look, cx);
            }
            e.set_capitals(capitals);
            e.set_foot_covered(covered);
            if let Some(own) = own {
                e.set_edit_menu(own, &language);
            }
            e.set_mode(if reading { live::Mode::Reading } else { live::Mode::Live }, cx);
        });
        self.doc_formulas(cx);
        self.doc_pieces(window, cx);
        if changed {
            self.mark_writing(cx);
        }
        Some(editor)
    }

    /// The formulas among the words that were never set are, off the window's
    /// thread; a few are there in the same frame.
    fn doc_formulas(&mut self, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let now = {
            let e = canvas.editor.read(cx);
            (e.version(), e.selection_bytes())
        };
        if canvas.formulas_for.as_ref() == Some(&now) {
            return;
        }
        canvas.formulas_for = Some(now);
        let due: Vec<String> = canvas.editor.read(cx).formulas_due().into_iter().filter(|src| canvas.formulas.insert(src.clone())).collect();
        if due.is_empty() {
            return;
        }
        let editor = canvas.editor.clone();
        let asked = due.clone();
        let task = cx.background_executor().spawn(async move {
            for src in asked {
                // Another's code, over what a person wrote.
                let _ = std::panic::catch_unwind(|| file_core::math::formula(&src, Dialect::Tex, false));
            }
        });
        match cx.foreground_executor().block_with_timeout(READ_WAIT, task) {
            Ok(()) => {
                canvas.formulas.retain(|src| file_core::math::known(src, Dialect::Tex, false).is_none());
                editor.update(cx, |e, cx| e.formulas_set(cx));
            }
            Err(rest) => cx
                .spawn(async move |this, cx| {
                    rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(canvas) = this.doc_canvas.as_mut() {
                            canvas.formulas.retain(|src| file_core::math::known(src, Dialect::Tex, false).is_none());
                            canvas.editor.update(cx, |e, cx| e.formulas_set(cx));
                        }
                    });
                })
                .detach(),
        }
    }

    /// The editor of the file as it reads, where that is what shows.
    pub(crate) fn rendered(&self) -> Option<Entity<live::Editor>> {
        self.doc_canvas.as_ref().filter(|c| !self.raw && self.doc_editable() && self.view.as_ref().is_some_and(|v| v.path == c.path)).map(|c| c.editor.clone())
    }

    /// What was typed goes into the file's editor: the stretch that
    /// differs and no more, a step of its undo.
    pub(crate) fn doc_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        // In a file that writes its line breaks several ways, each line the
        // change left alone keeps its own (the rendered editor has plain
        // ones); a file with one way is plain in both (`coding`).
        let version = canvas.editor.read(cx).version();
        if canvas.synced == Some(version) {
            return;
        }
        let now = canvas.editor.read(cx).text();
        let now = match &canvas.printed {
            Some(kept) => match file_core::notebook::write(&canvas.held, &now, kept) {
                Some(json) => json,
                None => return,
            },
            None => file_core::coding::keep_ends(&canvas.held, &now),
        };
        self.doc_put(now, window, cx);
        if let Some(canvas) = self.doc_canvas.as_mut() {
            canvas.synced = Some(version);
        }
    }

    /// The file's text as it is to be, put in its editor: the stretch that
    /// differs and no more, a step of its undo.
    pub(crate) fn doc_put(&mut self, now: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_mut().filter(|c| now != *c.held) else { return };
        let Some(state) = self.editor.as_ref().filter(|ed| ed.path == canvas.path).map(|ed| ed.state.clone()) else { return };
        let old = std::mem::replace(&mut canvas.held, Held::new(now.as_str()));
        let head = file_core::doc_edit::alike(old.as_bytes(), now.as_bytes());
        let head = (0..=head).rev().find(|n| old.is_char_boundary(*n) && now.is_char_boundary(*n)).unwrap_or(0);
        let most = old.len().min(now.len()) - head;
        let tail = file_core::doc_edit::alike_back(old.as_bytes(), now.as_bytes()).min(most);
        let tail = (0..=tail).rev().find(|n| old.is_char_boundary(old.len() - n) && now.is_char_boundary(now.len() - n)).unwrap_or(0);
        let span = head..old.len() - tail;
        let with = now[head..now.len() - tail].to_string();
        state.update(cx, |s, cx| {
            if old.is(s.text()) {
                s.carry_edit(span, &with, window, cx);
            }
        });
        self.writing_changed(&state, cx);
        cx.notify();
    }

    /// A byte of the rendered editor's text as one of the file's: another
    /// only in a file whose line breaks are written several ways.
    pub(crate) fn own_byte(&self, at: usize) -> usize {
        match self.doc_canvas.as_ref() {
            Some(c) if c.held.contains('\r') => file_core::coding::own_place(&c.held, at),
            _ => at,
        }
    }

    /// How the file is drawn: the conversation's face with its CJK face
    /// behind it, at the pane's size; the reading view's headings, tables,
    /// strong words and room between blocks.
    pub(crate) fn doc_look(&self, cx: &App) -> live::Look {
        let mut look = look_at(self.cfg.preview, cx);
        // The rooms round the words grow with them: a list's indent, a cell's, a plate's.
        look.k = self.larger;
        look
    }

    /// The lines the reading view draws, made again when the text or the
    /// look has changed.
    pub(crate) fn doc_pieces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_ref() else { return };
        let book = canvas.printed.is_some();
        let dark = cx.theme().mode.is_dark();
        let size = self.cfg.preview;
        let face = Some(crate::fonts::words_family(cx));
        let pad = DOC_PAD;
        let quarto = reads_as_quarto(&canvas.path);
        let look_key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (dark, size.to_bits(), &face, quarto.is_some()).hash(&mut h);
            h.finish()
        };
        let editor = canvas.editor.clone();
        // A cell at work prints with nothing typed.
        let made = (editor.read(cx).version(), look_key);
        let touched = self.runs.take_touched();
        let Some(canvas) = self.doc_canvas.as_ref() else { return };
        if canvas.made == Some(made) {
            if !touched.is_empty() {
                self.redraw_printed(touched, look_key, cx);
            }
            return;
        }
        let path = canvas.path.clone();
        // A LaTeX or Typst file, and a raw block of either: the runs of
        // the document's own code folded, drawn as one quiet row, as the
        // room they make, or as the picture they place. A LaTeX or Typst
        // file has the paragraphs with a formula in them besides, each
        // written as markdown by itself, so the whole is never laid against
        // its text here.
        let folds = editor.read(cx).folds();
        let mut fold_pieces = self.fold_pieces(&path, folds, look_key, cx);
        if let Some(written) = written_as(&path) {
            let source = editor.read(cx).text();
            let sets = DocSet { size, face, dialect: if written == Written::Latex { Dialect::Tex } else { Dialect::Typst } };
            let Some(canvas) = self.doc_canvas.as_mut() else { return };
            for (first, last, block) in formula_blocks(&source, written) {
                // What is folded inside it is drawn with it.
                fold_pieces.retain(|p| p.last < first || p.first > last);
                let words = match written {
                    Written::Latex => file_core::latex::to_markdown(block, &path),
                    Written::Typst => file_core::typst_doc::to_markdown(block, &path),
                };
                fold_pieces.push(sets.piece(first, last, words.trim().to_string(), look_key, canvas, cx));
            }
            fold_pieces.sort_by_key(|p| p.first);
            canvas.states.retain(|k, _| fold_pieces.iter().any(|p| p.key == *k));
            canvas.waves.retain(|k, _| fold_pieces.iter().any(|p| p.key == *k));
            canvas.made = Some(made);
            editor.update(cx, |e, cx| e.set_pieces(fold_pieces, cx));
            self.mark_pieces(cx);
            return;
        }
        let source = editor.read(cx).text();
        // The lines that are one thing are drawn by themselves, and the rest
        // is read as if they were empty.
        let things = if book || quarto.is_some() { Vec::new() } else { self.thing_pieces(&source, window, cx) };
        let made = (editor.read(cx).version(), look_key);
        let source = things::without(&source, &things.iter().map(|p| p.first).collect());
        let ranges = piece_ranges(&source, quarto.is_some());
        // The text as the reading view has it, and where each word of the one is
        // in the other: read for the pieces, and for no text that has none.
        let shown: Arc<str> = match ranges.is_empty() {
            true => "".into(),
            false => match edited_body(&path, &source) {
                FileBody::Markdown(shown) => shown,
                _ if book => pictures_from(&source, path.parent().unwrap_or(Path::new("")), None).into(),
                _ => source.as_str().into(),
            },
        };
        let map = Map::new(if ranges.is_empty() { "" } else { &source }, &shown);
        let formulas = |block: &str| (quarto.is_none() && has_formula(block)).then_some(Dialect::Tex);
        let header = header_whole(&source).filter(|_| !book);
        let notes = editor.read(cx).footnotes();
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let kept = canvas.kept.clone();
        let mut pieces = Vec::new();
        let mut used = std::collections::HashSet::new();
        // The lines before each piece, counted on from the one before it:
        // from the file's start each time, a long file with many pieces
        // took a tenth of a second a key.
        let (mut counted, mut lines_before) = (0, 0);
        for range in ranges {
            if range.start < counted {
                (counted, lines_before) = (0, 0);
            }
            lines_before += source.as_bytes()[counted..range.start].iter().filter(|b| **b == b'\n').count();
            counted = range.start;
            let first = lines_before;
            let body = source[range.clone()].trim_end_matches('\n');
            // A notebook's own lines are drawn as what they stand for.
            if canvas.printed.is_some() {
                if let Some(piece) = cell_line(body, first, canvas, &self.runs, &self.pictures, look_key, size) {
                    used.insert(piece.key);
                    pieces.push(piece);
                    continue;
                }
            }
            let last = first + body.matches('\n').count();
            let is_header = header.as_ref() == Some(&range);
            let words = if is_header {
                file_core::files::front_matter(&shown).map(|(fields, _)| file_core::files::front_matter_table(&fields)).unwrap_or_default()
            } else {
                let marks = notes.iter().filter(|n| range.start <= n.start && n.end <= range.end);
                match map.range_to_shown(range.clone()).and_then(|r| Some((r.start, shown.get(r)?))) {
                    Some((from, words)) => noted(words, marks.filter_map(|n| map.range_to_shown(n.clone())).filter_map(|n| Some(n.start.checked_sub(from)?..n.end - from))),
                    None => noted(body, marks.map(|n| n.start - range.start..n.end - range.start)),
                }
                .trim_end_matches('\n')
                .to_string()
            };
            let words = if quarto.is_none() && !is_header { alerted(words) } else { words };
            let key = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (&words, is_header, look_key).hash(&mut h);
                h.finish()
            };
            used.insert(key);
            let state = canvas.states.entry(key).or_insert_with(|| cx.new(|cx| TextViewState::markdown(&words, cx))).clone();
            let (kept, face, quarto) = (kept.clone(), face.clone(), quarto.or_else(|| formulas(&words)));
            // Where its words are painted, for the letter a press opens it at.
            let hits = gpui_component::text::TextHits::new();
            let waves = canvas.waves.entry(key).or_default().clone();
            let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = if is_header {
                Rc::new(move |_, cx| {
                    let theme = cx.theme();
                    let band = div()
                        .px(px(14.))
                        .py(px(6.))
                        .rounded(px(10.))
                        .bg(theme.muted.opacity(if theme.mode.is_dark() { 0.5 } else { 0.55 }))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(size))
                        .child(crate::prose::md_view_fields(state.clone(), words.clone(), kept.clone(), cx));
                    div().w_full().pt(px(6.)).pb(px(pad.1)).child(band).into_any_element()
                })
            } else {
                let hits = hits.clone();
                Rc::new(move |_, cx| {
                    div()
                        .w_full()
                        .text_size(px(size))
                        .line_height(relative(1.6))
                        .when_some(face.clone(), |d, face| crate::fonts::Faced::faced(d, face, cx))
                        .child(crate::prose::md_view_piece(state.clone(), words.clone(), quarto, kept.clone(), crate::fonts::code_px(size), Some(hits.clone()), waves.clone(), cx))
                        .into_any_element()
                })
            };
            pieces.push(live::Piece { hits: (!is_header).then_some(hits), ..live::Piece::new(first, last, key, draw) });
        }
        used.extend(fold_pieces.iter().map(|p| p.key));
        pieces.extend(fold_pieces);
        pieces.extend(things);
        pieces.sort_by_key(|p| p.first);
        canvas.states.retain(|k, _| used.contains(k));
        canvas.waves.retain(|k, _| used.contains(k));
        canvas.made = Some(made);
        editor.update(cx, |e, cx| e.set_pieces(pieces, cx));
        self.mark_pieces(cx);
    }

    /// What some cells printed drawn anew, with nothing typed: the text is not
    /// read again, and no other piece is made.
    fn redraw_printed(&mut self, names: HashSet<String>, look_key: u64, cx: &mut Context<Self>) {
        let Some(cells) = self.book_cells(cx) else { return };
        let size = self.cfg.preview;
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let editor = canvas.editor.clone();
        for cell in cells.iter() {
            let Some(name) = cell.output.as_ref().filter(|n| names.contains(*n)) else { continue };
            if let Some(piece) = cell_line(&file_core::notebook::output_line(name), cell.lines.end - 1, canvas, &self.runs, &self.pictures, look_key, size) {
                editor.update(cx, |e, cx| e.set_piece(piece, cx));
            }
        }
    }

    /// The cells of the notebook as it reads, cut up once a reading.
    pub(crate) fn book_cells(&mut self, cx: &App) -> Option<Rc<Vec<file_core::notebook::Cell>>> {
        let canvas = self.doc_canvas.as_mut().filter(|c| c.printed.is_some())?;
        let editor = canvas.editor.read(cx);
        let version = editor.version();
        if canvas.cells.as_ref().is_none_or(|(of, _)| *of != version) {
            canvas.cells = Some((version, Rc::new(file_core::notebook::cells(&editor.text()))));
        }
        canvas.cells.as_ref().map(|(_, cells)| cells.clone())
    }

    /// The marks of the pieces' own words (a paragraph with a formula, a
    /// callout, a footnote), which are drawn apart from the editor's lines. A
    /// piece knows its words and not their places in the file, so a mark of
    /// grammar is left out where its words are there twice.
    pub(crate) fn mark_pieces(&self, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_ref() else { return };
        let mut changed = false;
        {
            let e = canvas.editor.read(cx);
            for (key, words, issues) in e.piece_issues() {
                let Some(waves) = canvas.waves.get(&key) else { continue };
                let marks = issues.into_iter().filter(|(kind, said)| *kind == Kind::Spelling || words.split(|c: char| !c.is_alphanumeric()).filter(|w| *w == said).count() == 1).map(|(kind, said)| (said, crate::proof::ink(kind, cx)));
                changed |= waves.set(marks.collect());
            }
        }
        if changed {
            canvas.editor.update(cx, |_, cx| cx.notify());
        }
    }

    /// The folds of a document's own code as pieces (`live::Fold`): a run
    /// of code one quiet row, its icon, its first words worth reading and
    /// how many lines it holds; vertical spacing the room it makes; a
    /// picture's call the picture, drawn as a markdown picture is.
    pub(crate) fn fold_pieces(&mut self, path: &Path, folds: Vec<live::Fold>, look_key: u64, cx: &mut Context<Self>) -> Vec<live::Piece> {
        let size = self.cfg.preview;
        let quarto = reads_as_quarto(path);
        let icon = match written_as(path) {
            Some(Written::Latex) => "files/light/latex.svg",
            _ => "files/light/typst.svg",
        };
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let Some(canvas) = self.doc_canvas.as_mut() else { return Vec::new() };
        let kept = canvas.kept.clone();
        let mut out = Vec::new();
        for fold in folds {
            let key = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (format!("{:?}", fold.kind), fold.last - fold.first, look_key).hash(&mut h);
                h.finish()
            };
            let lines = fold.last - fold.first + 1;
            let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = match fold.kind {
                live::FoldKind::Code { summary } => Rc::new(move |_, cx| {
                    let theme = cx.theme();
                    div()
                        .w_full()
                        .py(px(3.))
                        .flex()
                        .child(
                            h_flex()
                                .max_w_full()
                                .min_w_0()
                                .gap(px(7.))
                                .px(px(9.))
                                .py(px(3.))
                                .rounded(px(7.))
                                .bg(theme.muted.opacity(0.55))
                                .text_size(px(crate::fonts::code_px(size)))
                                .text_color(theme.muted_foreground)
                                .child(svg().path(icon).size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground))
                                .child(div().min_w_0().truncate().font_family(theme.mono_font_family.clone()).child(summary.clone()))
                                .child(div().flex_shrink_0().opacity(0.8).child(count(lines, "{n} line", "{n} lines"))),
                        )
                        .into_any_element()
                }),
                live::FoldKind::Space(h) => Rc::new(move |_, _| div().w_full().h(px(h)).into_any_element()),
                live::FoldKind::Picture { path: pic, width } => {
                    let at = dir.join(&pic);
                    let words = format!("![](<{}>){}", at.display(), width.map(|w| format!("{{width={w}}}")).unwrap_or_default());
                    let state = canvas.states.entry(key).or_insert_with(|| cx.new(|cx| TextViewState::markdown(&words, cx))).clone();
                    let kept = kept.clone();
                    Rc::new(move |_, cx| div().w_full().text_size(px(size)).child(crate::prose::md_view_piece(state.clone(), words.clone(), quarto, kept.clone(), crate::fonts::code_px(size), None, Default::default(), cx)).into_any_element())
                }
            };
            out.push(live::Piece::new(fold.first, fold.last, key, draw));
        }
        out
    }

    /// A right click in the file: Cut and Copy for what is selected,
    /// Paste, Select All.
    pub(crate) fn doc_menu(&mut self, editor: &Entity<live::Editor>, at: Point<Pixels>, table: Option<(live::CellAt, live::Scope, live::TableFacts)>, cx: &mut Context<Self>) {
        let (selection, focus) = {
            let s = editor.read(cx);
            (s.has_selection(), s.focus_handle(cx))
        };
        let table = table.filter(|_| self.framed.is_none() && !self.reading_only);
        let mut items = Vec::new();
        // On a table's handle its row's or its column's; in a cell, the
        // table's after the words'.
        if let Some((cell, scope, facts)) = table.as_ref().filter(|(_, scope, _)| *scope != live::Scope::Cell) {
            return self.open_menu(at, table_items(*scope, facts, *cell), cx);
        }
        let locked = self.framed.is_some() || self.reading_only;
        if selection && !locked {
            items.push((crate::i18n::phrase("Cut"), MenuDo::Edit(crate::menu::EditDo::Cut, focus.clone())));
        }
        if selection {
            items.push((crate::i18n::phrase("Copy"), MenuDo::Edit(crate::menu::EditDo::Copy, focus.clone())));
        }
        if cx.clipboard_kinds().any() && !locked {
            items.push((crate::i18n::phrase("Paste"), MenuDo::Edit(crate::menu::EditDo::Paste, focus.clone())));
        }
        if !items.is_empty() {
            items.push(("", MenuDo::Rule));
        }
        items.push((crate::i18n::phrase("Select All"), MenuDo::Edit(crate::menu::EditDo::SelectAll, focus)));
        if let Some((cell, scope, facts)) = table {
            items.push(("", MenuDo::Rule));
            items.extend(table_items(scope, &facts, cell));
        }
        items.extend(self.choices_here());
        self.open_menu(at, items, cx);
    }

    /// A choice of the system's edit menu the words leave to the file: a marked
    /// word learnt or let be, and what is the product's own.
    fn touch_chose(&mut self, choice: &crate::touch::Choice, mark: Option<&live::MenuIssue>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::touch::Choice;
        let does = match (choice, mark) {
            (Choice::Own(own), _) => Some(MenuDo::Own(own.clone(), self.path.clone())),
            (Choice::Learn | Choice::Ignore, Some(mark)) => self.corrections_at(self.own_byte(mark.range.start), cx).into_iter().map(|(_, does)| does).find(|does| matches!((choice, does), (Choice::Learn, MenuDo::Learn(_)) | (Choice::Ignore, MenuDo::Ignore(..)))),
            _ => None,
        };
        if let Some(does) = does {
            self.do_it(does, window, cx);
        }
    }

    /// The product's own choices in the menu of the text (`Host::choices_here`).
    pub(super) fn choices_here(&self) -> Vec<(&'static str, MenuDo)> {
        if self.framed.is_some() || self.reading_only {
            return Vec::new();
        }
        let own = crate::host().map(|h| h.choices_here(&self.path)).unwrap_or_default();
        let rule = (!own.is_empty()).then_some(("", MenuDo::Rule));
        rule.into_iter().chain(own.into_iter().map(|c| ("", MenuDo::Own(c, self.path.clone())))).collect()
    }

    /// ⌘A with the keyboard in the pane: the keyboard to the file, all of
    /// it selected, where it stands.
    pub(crate) fn doc_select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.doc_canvas.as_ref().filter(|_| self.doc_editable()).map(|c| c.editor.clone()) else { return false };
        editor.update(cx, |e, cx| {
            window.focus(&e.focus_handle(cx), cx);
            e.select_whole(cx);
        });
        true
    }

    /// The file's words, where a point is under the last of them and they can
    /// be written in.
    pub(crate) fn doc_under(&self, at: Point<Pixels>, cx: &App) -> Option<Entity<live::Editor>> {
        let editor = self.doc_canvas.as_ref().filter(|_| self.doc_editable())?.editor.clone();
        editor.read(cx).foot().is_some_and(|foot| at.y > foot).then_some(editor)
    }

    /// A press on the pane under the file's last line: the caret at the
    /// file's end, as a press under a note's last line in the note editor.
    pub(crate) fn doc_pane_pressed(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.doc_under(at, cx) else { return };
        editor.update(cx, |e, cx| {
            window.focus(&e.focus_handle(cx), cx);
            e.move_to_end(cx);
            e.asks_for_keys(window);
        });
        // The press is the words': the pane, or what the product stands it in,
        // would take the keyboard back, and the caret went as it came.
        window.prevent_default();
        crate::widgets::swallow_click(window, cx);
    }

    /// Esc in the file: the keyboard goes back to the pane, and the file
    /// reads whole. False when the keyboard is not in the file.
    pub(crate) fn doc_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.doc_canvas.as_ref().map(|c| c.editor.clone()) else { return false };
        if !editor.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        window.focus(&self.focus, cx);
        true
    }

}

/// Whether a file is a Jupyter notebook.
pub(crate) fn notebook(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

/// What a cell printed as it is drawn, kept for as long as the notebook holds
/// the same of it: a cell is read, and its pictures taken out of it, once.
struct Drawn {
    /// The cell this was read from; none for one at work.
    raw: Option<Arc<str>>,
    ran: Option<u64>,
    what: What,
    /// What tells it from another, and the key of its piece.
    of: u64,
    key: u64,
}

type What = Rc<Vec<(file_core::notebook::Printed, Option<ImageSource>)>>;

impl DocCanvas {
    /// What a cell printed, read where it is another than was drawn last.
    fn drawn(&mut self, name: &str, runs: &running::Runs, pictures: &Entity<crate::pictures::Kept>) -> &mut Drawn {
        use file_core::notebook::{printed, shown, Printed};
        let live = runs.live(name).filter(|l| !l.old);
        let raw = self.printed.as_ref().and_then(|kept| kept.get(name)).filter(|_| live.is_none());
        let same = self.drawn.get(name).is_some_and(|d| live.is_none() && match (&d.raw, raw) {
            (Some(was), Some(raw)) => Arc::ptr_eq(was, raw) || was == raw,
            _ => false,
        });
        if !same {
            let (ran, what) = match live {
                Some(live) => (live.count, shown(&live.outputs)),
                None => printed(raw.map(|r| &**r).unwrap_or_default()),
            };
            let of = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                what.hash(&mut h);
                h.finish()
            };
            let was = self.drawn.get(name);
            // The same pictures stay the same ones: another of the same bytes would be read again.
            let what = match was.filter(|d| d.of == of) {
                Some(d) => d.what.clone(),
                None => Rc::new(what.into_iter().map(|p| match p {
                    Printed::Picture(kind, bytes) => {
                        let format = match kind {
                            "jpeg" => ImageFormat::Jpeg,
                            "gif" => ImageFormat::Gif,
                            "svg" => ImageFormat::Svg,
                            _ => ImageFormat::Png,
                        };
                        let picture = ImageSource::Image(Arc::new(Image::from_bytes(format, bytes)));
                        (Printed::Picture(kind, Vec::new()), Some(crate::pictures::through(pictures, picture, 0)))
                    }
                    other => (other, None),
                }).collect()),
            };
            let key = was.map_or(0, |d| d.key);
            self.drawn.insert(name.to_string(), Drawn { raw: raw.cloned(), ran, what, of, key });
        }
        self.drawn.get_mut(name).expect("it was put in just now")
    }
}

/// A notebook's line that parts two cells, as a hairline, or that names what a
/// cell printed, as that, with the number it ran by at its right, or a mark
/// there while it is at work. None for any other.
fn cell_line(body: &str, line: usize, canvas: &mut DocCanvas, runs: &running::Runs, pictures: &Entity<crate::pictures::Kept>, look_key: u64, size: f32) -> Option<live::Piece> {
    use file_core::notebook::{output_of, Printed, CELL};
    let key_of = |what: u64, at_work: bool, asks: Option<&SharedString>| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (what, at_work, asks, look_key).hash(&mut h);
        h.finish()
    };
    let piece = |key: u64, stop, draw| live::Piece { stop: Some(stop), ..live::Piece::new(line, line, key, draw) };
    if body.trim() == CELL {
        let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = Rc::new(|_, cx| div().w_full().h(px(17.)).py(px(8.)).child(div().w_full().h(px(1.)).bg(cx.theme().border)).into_any_element());
        return Some(piece(key_of(0, false, None), live::Stop::Parts, draw));
    }
    let name = output_of(body)?;
    let state = runs.live(name).map(|live| (live.runs, live.old));
    let asks = runs.live(name).and_then(|live| live.asks.clone());
    // As it is in the notebook, or as it comes.
    let drawn = canvas.drawn(name, runs, pictures);
    // At work it may take more room than it needs (`Runs::tall`).
    let key = key_of(drawn.of, state.is_some(), asks.as_ref().map(|a| &a.words));
    // Another thing than before is laid out as tall as that was till it is measured.
    let was = Some(std::mem::replace(&mut drawn.key, key)).filter(|was| *was != key && *was != 0);
    let (ran, what) = (drawn.ran, drawn.what.clone());
    let (name, tall) = (name.to_string(), runs.tall());
    let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = Rc::new(move |_, cx| {
        let theme = cx.theme();
        let quiet = theme.muted_foreground;
        let code = crate::fonts::code_px(size);
        let left_out = |n: usize| div().text_color(quiet).child(format!("… {}", count(n, "{n} line", "{n} lines"))).into_any_element();
        // Of a loop that shows something at every turn the first and the last stand.
        let (first, last) = THINGS;
        let many = what.len() > first + last;
        let rows = what.iter().enumerate().filter(|(n, _)| !many || *n <= first || *n >= what.len() - last).map(|(n, (p, picture))| match (p, picture) {
            _ if many && n == first => div().text_color(quiet).child("…").into_any_element(),
            // Cornered and edged as a picture among words is.
            (_, Some(picture)) => div()
                .flex()
                .child(
                    div()
                        .relative()
                        .max_w_full()
                        .child(img(picture.clone()).max_w_full().rounded(px(crate::figure::ROUND)))
                        .child(div().absolute().inset_0().rounded(px(crate::figure::ROUND)).border_1().border_color(theme.border)),
                )
                .into_any_element(),
            (Printed::Error(words), _) => div().text_color(theme.danger).child(words.clone()).into_any_element(),
            (Printed::Words(words), _) => {
                let lines: Vec<&str> = words.trim_end().split('\n').collect();
                v_flex().children(cut(&lines, |l| div().child(l.join("\n")).into_any_element(), left_out)).into_any_element()
            }
            (Printed::Inked(lines), _) => v_flex().children(cut(lines, |l| div().child(inked(l, theme)).into_any_element(), left_out)).into_any_element(),
            _ => div().into_any_element(),
        });
        h_flex()
            .w_full()
            .items_start()
            .gap(px(12.))
            .px(px(8.))
            .py(px(6.))
            .font_family(theme.mono_font_family.clone())
            .text_size(px(code))
            .line_height(px(code * 1.5))
            .text_color(theme.foreground.opacity(0.8))
            .map(|d| match state {
                Some(_) => d.min_h(px(tall.borrow().get(&name).copied().unwrap_or(0.))),
                None => {
                    let (name, tall) = (name.clone(), tall.clone());
                    d.relative().child(gpui::canvas(move |b, _, _| {
                        tall.borrow_mut().insert(name, f32::from(b.size.height));
                    }, |_, _, _, _| ()).absolute().inset_0())
                }
            })
            // What is from the time before is on its way out.
            .child(v_flex().flex_1().min_w_0().min_h(px(code * 1.5)).gap(px(6.)).when(state.is_some_and(|(_, old)| old), |d| d.opacity(0.45)).children(rows).children(asks.as_ref().map(|a| asking(a, code, theme))))
            .map(|d| match state {
                Some((runs, _)) => d.child(at_work_mark(runs, code, theme)),
                None => d.children(ran.map(|n| div().flex_shrink_0().text_color(quiet).child(format!("[{n}]")))),
            })
            .into_any_element()
    });
    Some(live::Piece { was, ..piece(key, live::Stop::Kept, draw) })
}

/// What a cell asks to have typed, the field after its words. ↩ sends it.
fn asking(asks: &running::Asks, code: f32, theme: &gpui_component::Theme) -> AnyElement {
    let (over, words) = asks.words.rsplit_once('\n').map_or((None, asks.words.to_string()), |(over, last)| (Some(over.to_string()), last.to_string()));
    // What is typed stands where it does once it is sent: the field's ground goes round it and moves nothing.
    let near = if words.ends_with(' ') { 4. } else { 0. };
    let line = h_flex()
        .w_full()
        .min_h(px(code * 1.5))
        .child(div().max_w(relative(0.7)).child(words))
        // The field's own keys and presses are not the notebook's.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_action(|_: &live::Enter, _, _| {})
        .child(div().flex_1().min_w(px(80.)).h(px(code * 1.5 + 4.)).my(px(-2.)).ml(px(-near)).px(px(4.)).flex().items_center().rounded(px(6.)).bg(gpui_component::input::ground(theme)).cursor_text().child(Input::new(&asks.field).in_place()));
    v_flex().children(over.map(|o| div().child(o))).child(line).into_any_element()
}

/// The most lines drawn of one text a cell printed: its first and its last, and how many are between.
const LINES: (usize, usize) = (400, 100);

/// The most things drawn of one cell, its first and its last.
const THINGS: (usize, usize) = (100, 20);

/// Each stretch is one text, since a row a line would be made at every frame, those out of sight too.
fn cut<T>(lines: &[T], draw: impl Fn(&[T]) -> AnyElement, left_out: impl Fn(usize) -> AnyElement) -> Vec<AnyElement> {
    let (first, last) = LINES;
    if lines.len() <= first + last {
        return vec![draw(lines)];
    }
    let rest = lines.len() - last;
    vec![draw(&lines[..first]), left_out(rest - first), draw(&lines[rest..])]
}

/// Where a cell's number stands once it has run: a point between its brackets, breathing while the cell is at work and still while it waits.
fn at_work_mark(runs: bool, code: f32, theme: &gpui_component::Theme) -> Div {
    let (quiet, ink) = (theme.muted_foreground, theme.primary);
    let side = (code * 0.62).round();
    let mark = move |k: f32, ink: Hsla| div().size(px(side)).flex().items_center().justify_center().child(div().size(px(5.)).rounded_full().bg(ink.opacity(k)));
    h_flex()
        .flex_shrink_0()
        .items_center()
        .text_color(quiet)
        .child("[")
        .child(match runs {
            true => crate::ambient::live(move |_, _| mark(0.65 + 0.35 * (crate::ambient::phase(Duration::from_millis(1600)) * std::f32::consts::TAU).cos(), ink)).into_any_element(),
            false => mark(0.45, quiet).into_any_element(),
        })
        .child("]")
}

/// Lines in a terminal's colors, in the window's own inks.
fn inked(lines: &[Vec<(String, file_core::notebook::Ink)>], theme: &gpui_component::Theme) -> StyledText {
    use file_core::notebook::Hue;
    let inks = if theme.mode.is_dark() { crate::look::INKS_DARK } else { crate::look::INKS_LIGHT };
    let color = |hue: Hue| -> Option<Hsla> {
        Some(match hue {
            Hue::Plain => return None,
            Hue::Quiet => theme.muted_foreground,
            Hue::Red => theme.danger,
            Hue::Green => rgb(inks.green).into(),
            Hue::Yellow => rgb(inks.gold).into(),
            Hue::Blue => rgb(inks.blue).into(),
            Hue::Magenta => rgb(inks.violet).into(),
            Hue::Cyan => rgb(inks.teal).into(),
        })
    };
    let mut words = String::new();
    let mut looks = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            words.push('\n');
        }
        for (part, ink) in line {
            let from = words.len();
            words.push_str(part);
            let look = HighlightStyle { color: color(ink.hue), background_color: color(ink.ground).map(|c| c.opacity(0.18)), font_weight: ink.bold.then_some(FontWeight::SEMIBOLD), ..Default::default() };
            looks.push((from..words.len(), look));
        }
    }
    StyledText::new(words).with_highlights(looks)
}

/// The language a file's words are marked up in, where it is not markdown.
pub(crate) fn dialect_of(path: &Path) -> Option<live::Dialect> {
    written_as(path).map(|w| match w {
        Written::Latex => live::Dialect::Latex,
        Written::Typst => live::Dialect::Typst,
    })
}

/// A text an editor's is compared with at every draw: what its file holds,
/// what its marks were found in, what the rendered editor has. The editor's
/// rope as it was last compared is kept with the answer (a copy of it
/// shares its text), so a file of megabytes is read through once a change
/// and never once a frame.
#[derive(Default)]
pub(crate) struct Held {
    text: Arc<str>,
    seen: std::cell::RefCell<Option<(ropey::Rope, bool)>>,
}

impl Held {
    pub(crate) fn new(text: impl Into<Arc<str>>) -> Self {
        Self { text: text.into(), seen: Default::default() }
    }

    /// A text copied out of an editor just now, whose rope this is.
    pub(crate) fn of(rope: &ropey::Rope) -> Self {
        Self { text: rope.to_string().into(), seen: Some((rope.clone(), true)).into() }
    }

    /// An editor's text that nothing will read here, known by its rope and
    /// not copied.
    pub(crate) fn unread(rope: &ropey::Rope) -> Self {
        Self { text: Arc::default(), seen: Some((rope.clone(), true)).into() }
    }

    pub(crate) fn whole(&self) -> Arc<str> {
        self.text.clone()
    }

    /// Whether the editor's text is this one.
    pub(crate) fn is(&self, rope: &ropey::Rope) -> bool {
        let mut seen = self.seen.borrow_mut();
        match &*seen {
            Some((was, same)) if same_rope(was, rope) => *same,
            _ => {
                let same = same_text(rope, &self.text);
                *seen = Some((rope.clone(), same));
                same
            }
        }
    }
}

impl std::ops::Deref for Held {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

/// Whether two ropes are copies of one, neither changed since: asked in no
/// time, and never yes of two different texts.
pub(crate) fn same_rope(a: &ropey::Rope, b: &ropey::Rope) -> bool {
    ropey::extra::esoterica::ropes_are_instances(a, b)
}

/// Whether a rope holds `text`, read in its own pieces, with nothing
/// copied.
fn same_text(rope: &ropey::Rope, text: &str) -> bool {
    let mut at = 0;
    rope.len() == text.len()
        && rope.chunks().all(|c| {
            let same = text.as_bytes().get(at..at + c.len()) == Some(c.as_bytes());
            at += c.len();
            same
        })
}

/// How a markdown file is drawn with its words at a size (`Pane::doc_look`).
pub(super) fn look_at(size: f32, cx: &App) -> live::Look {
    let theme = cx.theme();
    let mut look = live::Look::of(theme);
    look.text_family = crate::fonts::words_family(cx);
    look.text_fallbacks = Some(crate::fonts::behind_words(cx));
    look.mono_family = theme.mono_font_family.clone();
    look.inline_family = Some(crate::fonts::inline_mono_family(cx));
    look.text_px = size;
    look.line_px = (size * 1.6).round();
    // A block of code goes by the file's size, a little under it.
    look.mono_px = crate::fonts::code_px(size);
    look.colors.plate = theme.muted;
    // What the words stand on is the file's pane, a step off the page:
    // a table wider than the pane fades into that at a cut side, and
    // its corners are cut in it.
    look.colors.ground = crate::page().ground.unwrap_or_else(|| crate::look::sheet_ground(theme));
    let h = |scale: f32| live::Heading { scale, line: 1.6, above: 0. };
    look.headings = Some([h(1.7), h(1.5), h(1.25), h(1.125), h(1.), h(1.)]);
    look.cells = Some((1., 1.4));
    look.plain_head = true;
    look.strong = FontWeight::SEMIBOLD;
    look
}

/// The blocks of a markdown text the editor does not draw, which the
/// reading view draws over their lines: the YAML header; a picture, a
/// footnote, a block of HTML, a formula, anything in a fenced div (`:::`);
/// and in a Quarto document a chunk, a shortcode, a reference or a
/// citation, a span's or a heading's attributes. Each is the bytes of
/// its block, in order.
pub(crate) fn piece_ranges(source: &str, quarto: bool) -> Vec<Range<usize>> {
    pieces_in(source, quarto, true)
}

/// A word that is read as a paragraph of its own where what is over it ended.
const SEEN: &str = "zq\n";

/// A text from `body` on, cut where a block begins at the margin under an empty line, as nothing over such a line says how it reads but a fence or a comment left open; and whether there may be a piece in each, or such a fence.
fn stretches(source: &str, body: usize, quarto: bool) -> Vec<(Range<usize>, bool)> {
    let mut out = Vec::new();
    let (mut from, mut at, mut blank, mut may) = (body, body, false, false);
    for line in source[body..].split_inclusive('\n') {
        let empty = line.trim().is_empty();
        if blank && !empty && !line.starts_with(|c: char| c.is_whitespace() || c == '>') && !live::begins_item(line.trim_end_matches('\n')) {
            out.push((from..at, may));
            (from, may) = (at, false);
        }
        may |= line.bytes().any(|b| matches!(b, b'<' | b'$' | b'`' | b'~' | b'!') || quarto && matches!(b, b'{' | b'}' | b'^' | b'@' | b'['));
        blank = empty;
        at += line.len();
    }
    out.push((from..source.len(), may));
    out
}

fn pieces_in(source: &str, quarto: bool, by_stretch: bool) -> Vec<Range<usize>> {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
    let mut out = Vec::new();
    let body = match header_whole(source) {
        Some(r) => {
            out.push(r.clone());
            r.end
        }
        None => 0,
    };
    // Fenced divs, which the parser does not know: from an opening line
    // to the closing one that matches it, outside code.
    let mut divs: Vec<Range<usize>> = Vec::new();
    let (mut depth, mut start, mut fence): (usize, usize, Option<&str>) = (0, 0, None);
    let mut at = body;
    for line in source[body..].split_inclusive('\n') {
        let t = line.trim();
        let mark = if t.starts_with("```") { Some("```") } else if t.starts_with("~~~") { Some("~~~") } else { None };
        match (fence, mark) {
            (Some(f), Some(m)) if f == m && t.trim_start_matches(|c| c == '`' || c == '~').is_empty() => fence = None,
            (None, Some(m)) => fence = Some(m),
            (None, None) if t.starts_with(":::") => {
                if t.trim_start_matches(':').trim().is_empty() {
                    if depth > 0 {
                        depth -= 1;
                        if depth == 0 {
                            divs.push(start..at + line.len());
                        }
                    }
                } else {
                    if depth == 0 {
                        start = at;
                    }
                    depth += 1;
                }
            }
            _ => {}
        }
        at += line.len();
    }
    if depth > 0 {
        divs.push(start..source.len());
    }
    let foreign = |block: &str| {
        let t = block.trim_start();
        t.starts_with('<')
            || shows_picture(block)
            || block.contains("<img")
            || has_formula(block) && (quarto || !formulas_in_lines(block))
            || (quarto && (block.contains("[^") || block.contains('$') || block.contains("{{<") || block.contains("]{") || (t.starts_with('#') && t.lines().next().is_some_and(|l| l.trim_end().ends_with('}'))) || has_reference(block)))
    };
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES);
    // The blocks of a stretch, those that are pieces to `out`; false where its last does not end with it, and nothing is said of it.
    let read = |stretch: &Range<usize>, out: &mut Vec<Range<usize>>| -> bool {
        let had = out.len();
        let whole = stretch.end == source.len();
        let words = &source[stretch.clone()];
        let ended = (!whole).then(|| format!("{words}{SEEN}"));
        let text = ended.as_deref().unwrap_or(words);
        let mut level = 0usize;
        let mut block: Option<(usize, bool)> = None;
        let mut seen = whole;
        // A picture in HTML ends its block, as the editor reads it.
        let parts = file_core::notes::parts(text, options);
        for (event, range) in parts.into_iter().flat_map(|part| Parser::new_ext(&text[part.clone()], options).into_offset_iter().map(move |(e, r)| (e, r.start + part.start..r.end + part.start))) {
            if range.start >= words.len() && !whole {
                seen |= level == 0 && matches!(event, Event::Start(Tag::Paragraph));
                continue;
            }
            let range = range.start + stretch.start..range.end + stretch.start;
            match event {
                Event::Start(tag) => {
                    if level == 0 {
                        let own = match &tag {
                            Tag::HtmlBlock => true,
                            Tag::FootnoteDefinition(_) => quarto,
                            // A chunk and a raw block are code the editor sets
                            // as written; raw HTML is drawn as the page it is.
                            Tag::CodeBlock(CodeBlockKind::Fenced(lang)) => quarto && lang.trim().replace(' ', "").eq_ignore_ascii_case("{=html}"),
                            Tag::CodeBlock(_) | Tag::Table(_) => false,
                            _ => foreign(&source[range.clone()]),
                        };
                        block = Some((range.start, own));
                    }
                    level += 1;
                }
                Event::End(_) => {
                    level = level.saturating_sub(1);
                    if level == 0 {
                        if let Some((from, true)) = block.take() {
                            out.push(from..range.end);
                        }
                    }
                }
                _ => {}
            }
        }
        if !seen {
            out.truncate(had);
        }
        seen
    };
    // Read where there may be a piece and nowhere else: this is asked of the whole text at every key.
    let stretches = if by_stretch { stretches(source, body, quarto) } else { vec![(body..source.len(), true)] };
    let mut n = 0;
    while n < stretches.len() {
        let (mut to, mut more) = (n + 1, 1);
        // One that a fence or a comment runs out of goes on into the next.
        while stretches[n].1 && !read(&(stretches[n].0.start..stretches[to - 1].0.end), &mut out) {
            to = (to + more).min(stretches.len());
            more *= 2;
        }
        n = to;
    }
    // A block inside a div is the div's.
    out.retain(|r| !divs.iter().any(|d| d.start < r.end && r.start < d.end));
    out.extend(divs);
    out.sort_by_key(|r| r.start);
    out
}

/// Whether words show a picture by markdown's own mark. One by its name
/// (`![[a.png]]`) among words is a link to it, which the editor draws.
fn shows_picture(block: &str) -> bool {
    block.match_indices("![").any(|(at, _)| !block[at + 2..].starts_with('['))
}

/// A GitHub alert's first line, `> [!NOTE]`, as its title for the reading view,
/// which knows none: a quote with a formula in it showed the mark as written.
pub(super) fn alerted(words: String) -> String {
    let Some((first, rest)) = words.split_once('\n') else { return words };
    let Some(at) = first.find("[!").filter(|at| first[..*at].contains('>') && first[..*at].trim_matches(['>', ' ']).is_empty()) else { return words };
    let (lead, mark) = (&first[..at], first[at..].trim());
    if !live::is_alert(mark) {
        return words;
    }
    let title = match live::alert_title(mark) {
        "" => mark[2..].split(']').next().unwrap_or(""),
        title => title,
    };
    format!("{lead}**{title}**\\\n{rest}")
}

/// A piece's words with its footnotes' marks (`at`, in order) as they read:
/// `[^1]` as *[1]*. A piece is read alone, and markdown takes a mark whose
/// note it cannot see for plain words. The joiners let the stars stand
/// against a letter and draw nothing.
fn noted(words: &str, at: impl Iterator<Item = Range<usize>>) -> String {
    let mut out = String::with_capacity(words.len());
    let mut done = 0;
    for r in at {
        let Some(id) = words.get(r.clone()).and_then(|m| m.strip_prefix("[^")?.strip_suffix(']')).filter(|_| r.start >= done) else { continue };
        out.push_str(&words[done..r.start]);
        out.push_str(&format!("*\u{2060}\\[{id}\\]\u{2060}*"));
        done = r.end;
    }
    out + &words[done..]
}

/// What a formula's paragraph is drawn with (`DocSet::piece`).
struct DocSet {
    size: f32,
    face: Option<SharedString>,
    dialect: Dialect,
}

impl DocSet {
    /// Lines drawn as `words` read, markdown with the file's own math.
    fn piece(&self, first: usize, last: usize, words: String, look_key: u64, canvas: &mut DocCanvas, cx: &mut App) -> live::Piece {
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (&words, "formula", look_key).hash(&mut h);
            h.finish()
        };
        let state = canvas.states.entry(key).or_insert_with(|| cx.new(|cx| TextViewState::markdown(&words, cx))).clone();
        let (kept, face, size, dialect) = (canvas.kept.clone(), self.face.clone(), self.size, self.dialect);
        let waves = canvas.waves.entry(key).or_default().clone();
        let hits = gpui_component::text::TextHits::new();
        let shown = hits.clone();
        let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = Rc::new(move |_, cx| {
            div()
                .w_full()
                .text_size(px(size))
                .line_height(relative(1.6))
                .when_some(face.clone(), |d, face| crate::fonts::Faced::faced(d, face, cx))
                .child(crate::prose::md_view_piece(state.clone(), words.clone(), Some(dialect), kept.clone(), crate::fonts::code_px(size), Some(shown.clone()), waves.clone(), cx))
                .into_any_element()
        });
        live::Piece { hits: Some(hits), ..live::Piece::new(first, last, key, draw) }
    }
}

/// Whether every formula of a block stands among the words of one line, where the
/// editor draws it. One on lines of its own is the reading view's.
fn formulas_in_lines(block: &str) -> bool {
    use pulldown_cmark::{Event, Options, Parser};
    !block.contains("$$") && Parser::new_ext(block, Options::ENABLE_MATH | Options::ENABLE_TABLES).into_offset_iter().all(|(e, r)| !matches!(e, Event::DisplayMath(_)) && !(matches!(e, Event::InlineMath(_)) && block[r].contains('\n')))
}

/// Whether words hold a formula between dollar signs, by Pandoc's rule: no
/// space after the first or before the last, and no digit after the last,
/// so `$5 and $10` is two prices.
pub(crate) fn has_formula(block: &str) -> bool {
    let b = block.as_bytes();
    let mut i = 0;
    let mut open: Option<usize> = None;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            // Code has dollars of its own.
            b'`' => {
                let ticks = b[i..].iter().take_while(|c| **c == b'`').count();
                match block[i + ticks..].find(&"`".repeat(ticks)) {
                    Some(to) => i += ticks + to + ticks - 1,
                    None => i += ticks - 1,
                }
            }
            b'$' if b.get(i + 1) == Some(&b'$') => {
                if block[i + 2..].contains("$$") {
                    return true;
                }
                i += 1;
            }
            b'$' => {
                let (before, after) = (i.checked_sub(1).map(|p| b[p]), b.get(i + 1));
                if open.is_some_and(|at| i > at + 1) && before.is_some_and(|c| !c.is_ascii_whitespace()) && after.is_none_or(|c| !c.is_ascii_digit()) {
                    return true;
                }
                open = after.is_some_and(|c| !c.is_ascii_whitespace()).then_some(i);
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// The paragraphs of a LaTeX or Typst text that hold a formula, by their
/// first and last line: lines together with none empty between them, an
/// environment whole, a heading's line by itself.
pub(crate) fn formula_blocks(source: &str, written: Written) -> Vec<(usize, usize, &str)> {
    let formula = |block: &str| match written {
        Written::Latex => has_formula(block) || block.contains("\\(") || block.contains("\\[") || ["equation", "align", "gather", "multline", "eqnarray", "math", "displaymath"].iter().any(|e| block.contains(&format!("\\begin{{{e}"))),
        Written::Typst => block.matches('$').count() >= 2 && !block.contains("```"),
    };
    let heading = |t: &str| match written {
        Written::Latex => ["\\part", "\\chapter", "\\section", "\\subsection", "\\subsubsection", "\\paragraph"].iter().any(|h| t.starts_with(h)),
        Written::Typst => t.starts_with('='),
    };
    let mut out = Vec::new();
    let (mut at, mut from, mut depth) = (0, None::<(usize, usize)>, 0i32);
    // LaTeX's words are between the document's own two lines.
    let mut inside = written == Written::Typst || !source.contains("\\begin{document}");
    for (line, l) in source.split_inclusive('\n').enumerate() {
        let t = l.trim();
        let end = t.is_empty() || heading(t) || t.starts_with("\\begin{document}") || t.starts_with("\\end{document}") || (written == Written::Typst && t.starts_with('#'));
        if end && depth <= 0 {
            if let Some((first, start)) = from.take() {
                let block = source[start..at].trim_end();
                if formula(block) {
                    out.push((first, line - 1, block));
                }
            }
            depth = 0;
            match t {
                "\\begin{document}" => inside = true,
                "\\end{document}" => inside = false,
                _ => {}
            }
        } else if inside {
            from.get_or_insert((line, at));
            if written == Written::Latex {
                depth += l.matches("\\begin{").count() as i32 - l.matches("\\end{").count() as i32;
            } else if l.matches('$').count() % 2 == 1 {
                // A formula over several lines.
                depth = 1 - depth;
            }
        }
        at += l.len();
    }
    if let Some((first, start)) = from.filter(|_| inside) {
        let block = source[start..].trim_end();
        if formula(block) {
            out.push((first, first + block.matches('\n').count(), block));
        }
    }
    out
}

/// A file's YAML header with its fences, from the file's start to the
/// end of its closing line.
pub(crate) fn header_whole(source: &str) -> Option<Range<usize>> {
    let fields = text::header_range(source)?;
    let close = source[fields.end..].split_inclusive('\n').take(2).map(str::len).sum::<usize>();
    Some(0..(fields.end + close).min(source.len()))
}

/// Whether words hold a Quarto reference or citation: `@` after no
/// letter, before one.
pub(crate) fn has_reference(block: &str) -> bool {
    let b = block.as_bytes();
    b.iter().enumerate().any(|(i, c)| *c == b'@' && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) && b.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic()))
}

/// A table's menu. In a cell, what it most often wants; on a row's or a
/// column's handle, all that row or column can do. What takes the table
/// apart comes last, after a line of its own.
fn table_items(scope: live::Scope, facts: &live::TableFacts, at: live::CellAt) -> Vec<(&'static str, MenuDo)> {
    use crate::i18n::phrase;
    use live::{Align, Scope};
    let it = |label: &'static str, what: &'static str| (label, MenuDo::Table(what, at, false));
    let rule = || ("", MenuDo::Rule);
    let aligns = [(phrase("Align Left"), "align-left", Align::Left), (phrase("Align Center"), "align-center", Align::Center), (phrase("Align Right"), "align-right", Align::Right)].map(|(label, what, a)| (label, MenuDo::Table(what, at, facts.align == a)));
    let mut items = Vec::new();
    if scope != Scope::Column {
        items.extend([it(phrase("Insert Row Above"), "row-above"), it(phrase("Insert Row Below"), "row-below")]);
    }
    if scope != Scope::Row {
        items.extend([it(phrase("Insert Column Left"), "col-left"), it(phrase("Insert Column Right"), "col-right")]);
    }
    match scope {
        Scope::Cell => {
            items.push(rule());
            items.extend(aligns);
            items.push(rule());
            if at.row > 0 {
                items.push(it(phrase("Delete Row"), "row-delete"));
            }
            items.extend([it(phrase("Delete Column"), "col-delete"), it(phrase("Delete Table"), "table-delete")]);
        }
        Scope::Row => {
            items.push(it(phrase("Duplicate Row"), "row-duplicate"));
            if facts.rows > 1 {
                items.push(rule());
                if at.row > 0 {
                    items.push(it(phrase("Move Row Up"), "row-up"));
                }
                if at.row + 1 < facts.rows {
                    items.push(it(phrase("Move Row Down"), "row-down"));
                }
            }
            if at.row > 0 {
                items.extend([rule(), it(phrase("Delete Row"), "row-delete")]);
            }
        }
        Scope::Column => {
            if facts.columns > 1 {
                items.push(rule());
                if at.col > 0 {
                    items.push(it(phrase("Move Column Left"), "col-move-left"));
                }
                if at.col + 1 < facts.columns {
                    items.push(it(phrase("Move Column Right"), "col-move-right"));
                }
            }
            items.push(rule());
            items.extend(aligns);
            items.extend([rule(), it(phrase("Sort A to Z"), "sort-up"), it(phrase("Sort Z to A"), "sort-down"), rule(), it(phrase("Delete Column"), "col-delete")]);
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::{noted, piece_ranges};

    #[test]
    pub(crate) fn a_footnotes_mark_reads_without_its_note() {
        assert_eq!(noted("Words[^1] and[^b].", [5..9, 13..17].into_iter()), "Words*\u{2060}\\[1\\]\u{2060}* and*\u{2060}\\[b\\]\u{2060}*.");
        assert_eq!(noted("None.", std::iter::empty()), "None.");
    }

    pub(crate) fn pieces(text: &str, quarto: bool) -> Vec<&str> {
        piece_ranges(text, quarto).into_iter().map(|r| text[r].trim_end()).collect()
    }

    #[test]
    pub(crate) fn what_the_editor_draws_is_no_piece() {
        assert!(pieces("# Title\n\nWords **bold** and `code`.\n\n- a\n- b\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```r\nx <- 1\n```\n", false).is_empty());
    }

    #[test]
    pub(crate) fn the_header_a_picture_and_a_div_are_pieces() {
        let text = "---\ntitle: A\n---\n\nWords.\n\n![a](b.png)\n\n::: {.callout-note}\nInside.\n\n```\n:::\n```\n:::\n\nAfter.\n";
        assert_eq!(pieces(text, true), vec!["---\ntitle: A\n---", "![a](b.png)", "::: {.callout-note}\nInside.\n\n```\n:::\n```\n:::"]);
    }

    /// Cut into stretches, a text has the pieces it has read whole, whatever is in it.
    #[test]
    pub(crate) fn pieces_are_those_of_the_text_read_whole() {
        use crate::live::trials::{changed_text, texts, Dice};
        // As they are, and with Windows's ends of lines.
        let all: Vec<String> = texts().into_iter().map(|t| t.to_string()).flat_map(|t| [t.replace("\r\n", "\n"), t.replace("\r\n", "\n").replace('\n', "\r\n")]).collect();
        for (t, text) in all.iter().enumerate() {
            let mut dice = Dice(77 + t as u64);
            let mut now = text.clone();
            for n in 0..400 {
                if n % 40 == 0 {
                    now = text.clone();
                }
                now = changed_text(&now, &mut dice);
                for quarto in [false, true] {
                    assert_eq!(super::pieces_in(&now, quarto, true), super::pieces_in(&now, quarto, false), "quarto {quarto}:\n{now}");
                }
            }
        }
    }

    #[test]
    pub(crate) fn quarto_has_more_than_markdown() {
        let text = "Cost $5 and $x^2$.\n\n```{r}\nx\n```\n\n```{=typst}\n#v(6pt)\n```\n\n```{=html}\n<b>x</b>\n```\n\nSee @fig-a.\n\nMail me@home.\n";
        // A formula among words is the editor's in any other markdown, and one
        // on lines of its own is not.
        assert!(pieces(text, false).is_empty());
        assert_eq!(pieces("So[^1] $x^2$.\n\n$$\nx\n$$\n\n> on $a\n> +b$\n\n[^1]: Its $y$.\n", false), vec!["$$\nx\n$$", "> on $a\n> +b$"]);
        assert_eq!(pieces(text, true), vec!["Cost $5 and $x^2$.", "```{=html}\n<b>x</b>\n```", "See @fig-a."]);
    }

    #[test]
    pub(crate) fn an_alert_with_a_formula_keeps_its_title() {
        assert_eq!(super::alerted("> [!NOTE]\n> So $x$.".into()), "> **NOTE**\\\n> So $x$.");
        for same in ["> [!x]\n> a", "a [!NOTE]\nb", "> quoted\n> on"] {
            assert_eq!(super::alerted(same.into()), same);
        }
        assert!(pieces("Words ![[a.png]] on.\n", false).is_empty());
    }

    #[test]
    pub(crate) fn a_formula_is_told_from_a_price() {
        use super::has_formula;
        assert!(has_formula("Euler's $e^{i\\pi}$ is"));
        assert!(has_formula("$$\nx\n$$"));
        assert!(!has_formula("It costs $5 and $10."));
        assert!(!has_formula("`$a$` is code, \\$ a sign"));
    }

    #[test]
    pub(crate) fn the_paragraphs_with_a_formula_are_found() {
        use super::{formula_blocks, Written};
        let tex = "\\title{$x$}\n\\begin{document}\n\\section{One}\nSo $x$.\nIt goes on.\n\nNo more.\n\\begin{align}\na &= b\n\n\\end{align}\n\\end{document}\n";
        let found: Vec<_> = formula_blocks(tex, Written::Latex).into_iter().map(|(a, b, _)| (a, b)).collect();
        assert_eq!(found, vec![(3, 4), (6, 10)]);
        let typ = "= One\nSo $x$.\n\n$ a\n= b $\n#set text()\n";
        let found: Vec<_> = formula_blocks(typ, Written::Typst).into_iter().map(|(a, b, _)| (a, b)).collect();
        assert_eq!(found, vec![(1, 1), (3, 4)]);
    }
}
