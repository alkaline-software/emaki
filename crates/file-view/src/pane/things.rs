//! The lines of a markdown file that are one thing (`figure.rs`): a picture, a
//! file in a frame, a card. Where each leads is found off the window's thread,
//! by the product (`file_core::notes::Notes`), and until it is known, and where
//! it leads nowhere, the line shows as any other. What is done to one is
//! written here, as one step of undo.

use std::collections::{HashMap, HashSet};

use file_core::notes::{self, Across, CardSize, Lone, Width, Written};

use super::doc::notebook;
use super::framed::Frames;
use super::*;
use crate::figure::{self, Figure, FigureEvent, Known, What};
use crate::i18n::phrase;
use crate::live;

/// A line that holds one thing and nothing else.
pub(crate) struct Lines {
    pub line: usize,
    pub lone: Lone,
}

/// Where a line's thing is, and what.
#[derive(Clone)]
struct Stand {
    file: Option<PathBuf>,
    /// When the file was written, as it was read: one that is as it was is not
    /// read again.
    mtime: Option<std::time::SystemTime>,
    known: Known,
}

/// What of a text's names is known: where each `[[name]]` leads, and what
/// stands on each line that is one thing.
#[derive(Default)]
pub(crate) struct Names {
    leads: HashMap<String, Option<PathBuf>>,
    stands: HashMap<String, Option<Stand>>,
    asked: HashSet<String>,
    /// Which asking an answer is of: one from before the files changed is let
    /// go where another was asked since.
    turn: u64,
    figures: HashMap<(String, usize), Kept>,
}

struct Kept {
    figure: Entity<Figure>,
    line: usize,
    _heard: Subscription,
}

/// The lines of a text that are one thing, those in code, a formula or a YAML
/// header left out.
pub(crate) fn lone_lines(source: &str) -> Vec<Lines> {
    let mut out = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let header = super::doc::header_whole(source).map_or(0, |r| r.end);
    let mut at = 0;
    for (line, text) in source.split('\n').enumerate() {
        let (start, t) = (at, text.trim_start());
        at += text.len() + 1;
        if start < header {
            continue;
        }
        if let Some(mark) = t.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let n = t.chars().take_while(|c| *c == mark).count();
            match fence {
                None if n >= 3 => fence = Some((mark, n)),
                Some((c, open)) if c == mark && n >= open && t[n..].trim().is_empty() => fence = None,
                _ => {}
            }
        }
        if fence.is_none() && (t.starts_with("![") || t.starts_with('<')) {
            out.extend(notes::lone(text, true).map(|lone| Lines { line, lone }));
        }
    }
    out
}

/// A text with those lines empty, each as long as it was, for what reads it in
/// blocks: a picture under a line of words is no part of their paragraph.
pub(crate) fn without(source: &str, lines: &HashSet<usize>) -> String {
    if lines.is_empty() {
        return source.to_string();
    }
    source.split('\n').enumerate().map(|(n, l)| if lines.contains(&n) { " ".repeat(l.len()) } else { l.to_string() }).collect::<Vec<_>>().join("\n")
}

fn key_of(lone: &Lone) -> String {
    format!("{}\u{1}{}\u{1}{}", lone.src, lone.part.as_deref().unwrap_or(""), lone.card.is_some())
}

/// The file a line's address leads to; none for a page of the web.
fn file_of(notes: &dyn notes::Notes, from: &Path, lone: &Lone) -> Option<PathBuf> {
    if lone.src.is_empty() {
        // `![[#Heading]]` is of the note itself.
        return lone.part.is_some().then(|| from.to_path_buf());
    }
    if file_core::link_card::is_web(&lone.src) || lone.src.starts_with("data:") {
        return None;
    }
    notes.find(from, &lone.src).filter(|f| notes.at_hand(f))
}

impl DocCanvas {
    pub(super) fn let_figures_go(&mut self) {
        self.names.figures.clear();
    }
}

impl Pane {
    /// What the text names is looked for again: files came, went or moved.
    pub(crate) fn look_for_names(&mut self, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        canvas.names.asked.clear();
        canvas.names.turn += 1;
        canvas.made = None;
        cx.notify();
    }

    /// Where what the text names leads, asked for what is not known yet.
    fn ask_names(&mut self, things: &[Lines], cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let names: Vec<String> = canvas.editor.read(cx).names().iter().filter(|n| canvas.names.asked.insert(format!("\u{2}{n}"))).cloned().collect();
        let lones: Vec<Lone> = things.iter().filter(|l| canvas.names.asked.insert(key_of(&l.lone))).map(|l| l.lone.clone()).collect();
        if names.is_empty() && lones.is_empty() {
            return;
        }
        let (from, turn, all) = (canvas.path.clone(), canvas.names.turn, crate::notes());
        let framed = self.framed.is_some();
        let had = canvas.names.stands.clone();
        let finding = cx.background_executor().spawn(async move {
            let leads: Vec<(String, Option<PathBuf>)> = names.into_iter().map(|n| (n.clone(), all.find(&from, &n))).collect();
            let stands: Vec<(String, Option<Stand>)> = lones
                .into_iter()
                .map(|lone| {
                    let file = file_of(&*all, &from, &lone);
                    let mtime = file.as_deref().and_then(|f| std::fs::metadata(f).ok()?.modified().ok());
                    let key = key_of(&lone);
                    if let Some(Some(was)) = had.get(&key).filter(|w| w.as_ref().is_some_and(|w| w.file == file && w.mtime == mtime)) {
                        return (key, Some(was.clone()));
                    }
                    let known = figure::known(&lone, file.as_deref()).map(|mut known| {
                        // A note in a frame frames nothing: a file in it is a card.
                        if framed && matches!(known.what, What::Frame(_)) {
                            known.what = What::Card(CardSize::Small);
                        }
                        known
                    });
                    (key, known.map(|known| Stand { file, mtime, known }))
                })
                .collect();
            (leads, stands)
        });
        cx.spawn(async move |this, cx| {
            let (leads, stands) = finding.await;
            let _ = this.update(cx, |this, cx| {
                let Some(canvas) = this.doc_canvas.as_mut().filter(|c| c.names.turn == turn) else { return };
                canvas.names.leads.extend(leads);
                canvas.names.stands.extend(stands);
                canvas.made = None;
                let wiki = live::Wiki { all: crate::notes().library(), found: canvas.names.leads.iter().map(|(n, f)| (n.clone(), f.is_some())).collect() };
                canvas.editor.update(cx, |e, cx| {
                    e.set_wiki(Some(wiki), cx);
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The lines of the text that are one thing, each drawn by its figure, and
    /// what is still to be known asked for.
    pub(crate) fn thing_pieces(&mut self, source: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<live::Piece> {
        let things = lone_lines(source);
        self.ask_names(&things, cx);
        let (scrollers, changes, library) = (self.scrollers.clone(), self.framed.is_none() && !self.reading_only, crate::notes());
        let larger = self.larger;
        let Some(canvas) = self.doc_canvas.as_mut() else { return Vec::new() };
        let mut pieces = Vec::new();
        let mut nth: HashMap<String, usize> = HashMap::new();
        let mut used = HashSet::new();
        for Lines { line, lone } in things {
            let key = key_of(&lone);
            let Some(Some(stand)) = canvas.names.stands.get(&key).cloned() else { continue };
            // A note does not frame itself, but a part of it.
            if stand.file.as_deref() == Some(&*canvas.path) && lone.part.is_none() && matches!(stand.known.what, What::Frame(_)) {
                continue;
            }
            let n = nth.entry(key.clone()).or_default();
            let id = (key, *n);
            *n += 1;
            // Another file by the same name is another thing.
            let held = canvas.names.figures.get(&id).filter(|k| k.figure.read(cx).file == stand.file).map(|k| k.figure.clone());
            let figure = match held {
                Some(figure) => {
                    figure.update(cx, |f, cx| {
                        f.changes = changes;
                        f.set_lone(lone, cx);
                    });
                    if let Some(kept) = canvas.names.figures.get_mut(&id) {
                        kept.line = line;
                    }
                    figure
                }
                None => {
                    let renames = stand.file.as_deref().is_some_and(|f| library.renames(f));
                    let figure = cx.new(|cx| {
                        let mut f = Figure::new(lone, stand.file.clone(), stand.known.clone(), scrollers.clone(), window, cx);
                        (f.changes, f.renames) = (changes, renames);
                        f
                    });
                    let heard = cx.subscribe_in(&figure, window, Self::figure_said);
                    canvas.names.figures.insert(id.clone(), Kept { figure: figure.clone(), line, _heard: heard });
                    figure
                }
            };
            figure.update(cx, |f, cx| f.set_larger(larger, cx));
            let (tall, picked, copies) = {
                let f = figure.read(cx);
                (f.tall(), f.picked.clone(), f.file.clone().filter(|_| f.facts.what == What::Picture))
            };
            let id_key = {
                use std::hash::{Hash as _, Hasher as _};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (figure.entity_id().as_u64(), "figure").hash(&mut h);
                h.finish()
            };
            let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = Rc::new(move |_, _| figure.clone().into_any_element());
            pieces.push(live::Piece { stop: Some(live::Stop::Whole), tall: Some(tall), picked, copies, ..live::Piece::new(line, line, id_key, draw) });
            used.insert(id);
        }
        canvas.names.figures.retain(|id, _| used.contains(id));
        pieces
    }

    /// The figures there are, by their lines.
    pub(super) fn figures(&self) -> Vec<(usize, Entity<Figure>)> {
        let mut all: Vec<_> = self.doc_canvas.iter().flat_map(|c| c.names.figures.values()).map(|k| (k.line, k.figure.clone())).collect();
        all.sort_by_key(|(line, _)| *line);
        all
    }

    /// The files of the things looked at again: one written by another program
    /// is read anew.
    pub(crate) fn look_at_things(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (_, figure) in self.figures() {
            figure.update(cx, |f, cx| f.look(window, cx));
        }
    }

    /// Every frame of pages with a reader, in sight yet or not: a find looks
    /// through them all.
    pub(super) fn ready_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (_, figure) in self.figures() {
            let f = figure.read(cx);
            if let (What::Frame(Frames::Pages), Some(pane)) = (f.facts.what, f.pane().cloned()) {
                if pane.read(cx).reader.is_none() {
                    let place = f.facts.place(600.);
                    pane.update(cx, |p, cx| drop(p.frame_sync((place.w, place.h), window, cx)));
                }
            }
        }
    }

    /// The readers of the pages in the text's frames, by their lines, for its
    /// find.
    pub(crate) fn framed_pages(&self, cx: &App) -> Vec<(usize, Entity<crate::reader::Reader>)> {
        self.figures().into_iter().filter_map(|(line, f)| Some((line, f.read(cx).pane()?.read(cx).reader.clone()?))).collect()
    }

    fn line_of(&self, figure: &Entity<Figure>) -> Option<usize> {
        self.doc_canvas.as_ref()?.names.figures.values().find(|k| k.figure == *figure).map(|k| k.line)
    }

    fn figure_said(&mut self, figure: &Entity<Figure>, ev: &FigureEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(line), Some(editor)) = (self.line_of(figure), self.doc_canvas.as_ref().map(|c| c.editor.clone())) else { return };
        match ev {
            FigureEvent::Pick { keep } => {
                if self.framed.is_none() {
                    editor.update(cx, |e, cx| e.pick(line, *keep, window, cx));
                }
            }
            FigureEvent::Write(lone) => self.write_thing(line, lone, figure, cx),
            FigureEvent::Menu(at) => {
                let items = self.thing_items(line, figure, cx);
                self.open_menu(*at, items, cx);
            }
            FigureEvent::Inside(at, items, pane) => crate::viewer::menu(pane.clone(), *at, items.clone(), window, cx),
            FigureEvent::View(from) => self.view_picture(figure, *from, window, cx),
            FigureEvent::Open => self.open_thing(figure, window, cx),
            FigureEvent::Link(url, from) => self.open_from(url, from, window, cx),
            FigureEvent::Rename(name) => {
                if let Some(file) = figure.read(cx).file.clone() {
                    crate::ask_host(crate::Asked::Rename { from: self.path.clone(), file, name: name.clone() }, cx);
                }
            }
            FigureEvent::Bad(words) => cx.emit(PaneEvent::Bad(words.clone())),
            FigureEvent::Pinch(e) => return self.words_pinched(e, cx),
            FigureEvent::Measured => editor.update(cx, |_, cx| cx.notify()),
        }
        cx.notify();
    }

    /// The thing on a line written as it is to be.
    fn write_thing(&mut self, line: usize, lone: &Lone, figure: &Entity<Figure>, cx: &mut Context<Self>) {
        let (file, picture) = {
            let f = figure.read(cx);
            (f.file.clone(), f.facts.what == What::Picture)
        };
        // A name alone leads nowhere for another app: placed, the line is HTML
        // and says where the file is.
        let beside = file.filter(|_| lone.written == Written::Wiki).map(|f| super::tools::relative(&f, &self.root()));
        let with = lone.line(!picture, beside.as_deref());
        if let Some(canvas) = &self.doc_canvas {
            canvas.editor.update(cx, |e, cx| e.write_line(line, &with, cx));
        }
    }

    /// A link followed in a frame, from the file it is in.
    fn open_from(&mut self, url: &str, from: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((inside, _)) = live::wiki_of(url) {
            return self.open_named_from(inside, from.to_path_buf(), cx);
        }
        match crate::links::target(url) {
            crate::links::Target::Path(p, part) if p.is_relative() => {
                let found = from.parent().unwrap_or(Path::new("")).join(&p);
                if found.exists() {
                    super::heads::go_once_open(&found, part);
                    cx.emit(PaneEvent::Open(found));
                } else {
                    self.open_named_from(url, from.to_path_buf(), cx);
                }
            }
            crate::links::Target::Here(part) => {
                super::heads::go_once_open(from, part);
                cx.emit(PaneEvent::Open(from.to_path_buf()));
            }
            _ => self.open_link(url, window, cx),
        }
    }

    fn open_thing(&mut self, figure: &Entity<Figure>, window: &mut Window, cx: &mut Context<Self>) {
        let (file, lone) = {
            let f = figure.read(cx);
            (f.file.clone(), f.facts.lone.clone())
        };
        match file {
            // With no player here a clip plays in the system's own viewer, and a
            // file that shows as its card has nowhere else to be opened.
            Some(file) if file == self.path || crate::touch::ON && file_core::kinds::is_media(&file) => crate::host().into_iter().for_each(|h| h.open_elsewhere(&file)),
            Some(file) => {
                super::heads::go_once_open(&file, lone.part_shown().unwrap_or_default());
                cx.emit(PaneEvent::Open(file));
            }
            None => self.open_link(&lone.src, window, cx),
        }
    }

    /// The text's pictures over the window, from the one pressed.
    fn view_picture(&mut self, figure: &Entity<Figure>, from: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<_> = self.figures().into_iter().filter(|(_, f)| f.read(cx).facts.what == What::Picture).map(|(_, f)| f).collect();
        let at = all.iter().position(|f| f == figure).unwrap_or(0);
        let pictures = all.iter().filter_map(|f| {
            let f = f.read(cx);
            Some(crate::lightbox::Seen { path: f.file.clone()?, size: f.facts.own })
        });
        let pictures: Vec<_> = pictures.collect();
        crate::viewer::look_at(pictures, at, from, window, cx);
    }

    // -- the menu ---------------------------------------------------------------

    /// How a thing or a link can show, the way it does now chosen.
    fn shown_as(lone: Option<&Lone>, frames: bool, place: &str) -> Vec<(&'static str, MenuDo)> {
        let now = match lone {
            None => "link",
            Some(l) => match l.card {
                None => "whole",
                Some(CardSize::Large) => "large",
                Some(CardSize::Medium) => "medium",
                Some(CardSize::Small) => "small",
            },
        };
        let one = |label, what: &'static str| (label, MenuDo::Thing(what, place.to_string(), now == what));
        let mut items = vec![("", MenuDo::Note(t("Show As").into()))];
        if frames {
            items.push(one(phrase("Preview"), "whole"));
        }
        items.extend([one(phrase("Large Card"), "large"), one(phrase("Medium Card"), "medium"), one(phrase("Small Card"), "small"), one(phrase("Link"), "link")]);
        items
    }

    /// What a file offers wherever it is named: to be opened, here or with its
    /// app, shown in its folder, and what the product adds.
    fn file_items(file: &Path) -> Vec<(&'static str, MenuDo)> {
        let of = |what: &'static str| MenuDo::File(what, file.to_path_buf());
        let mut items = vec![(phrase("Open"), of("open"))];
        // An iPhone and an iPad have no app for a kind of file and no folder
        // to show it in.
        if !crate::touch::ON {
            items.push((phrase("Open with Default App"), of("elsewhere")));
            items.push((if cfg!(target_os = "macos") { phrase("Reveal in Finder") } else { phrase("Show in folder") }, of("reveal")));
        }
        items.extend([
            (phrase("Copy Path"), MenuDo::CopyAs("icons/copy.svg", file.to_string_lossy().to_string())),
        ]);
        let own = crate::host().map(|h| h.choices(file)).unwrap_or_default();
        items.extend(own.into_iter().map(|c| ("", MenuDo::Own(c, file.to_path_buf()))));
        items
    }

    fn thing_items(&mut self, line: usize, figure: &Entity<Figure>, cx: &mut Context<Self>) -> Vec<(&'static str, MenuDo)> {
        let f = figure.read(cx);
        let (lone, what) = (f.facts.lone.clone(), f.facts.what);
        let place = line.to_string();
        let one = |label, what: &'static str, on| (label, MenuDo::Thing(what, place.clone(), on));
        let across = lone.across.unwrap_or_default();
        let places = || [one(phrase("Align Left"), "left", across == Across::Start), one(phrase("Align Center"), "center", across == Across::Center), one(phrase("Align Right"), "right", across == Across::End)];
        let mut items = Vec::new();
        if what == What::Picture {
            items.push(one(phrase("View"), "view", false));
        }
        if f.changes {
            let sized = f.facts.sized();
            if sized {
                items.extend([one(phrase("Original Size"), "own", lone.width.is_none()), one(phrase("Full Width"), "full", lone.width == Some(Width::Share(100))), ("", MenuDo::Rule)]);
            }
            if f.facts.placed() {
                items.extend(places());
                items.push(("", MenuDo::Rule));
            }
            if what != What::Picture {
                items.extend(Self::shown_as(Some(&lone), f.file.is_some(), &place));
                items.push(("", MenuDo::Rule));
            }
        }
        match &f.file {
            Some(file) => items.extend(Self::file_items(file)),
            None => items.extend([(phrase("Open"), one(phrase("Open"), "open", false).1), (phrase("Copy Link"), MenuDo::CopyAs("icons/link.svg", lone.src.clone()))]),
        }
        if f.changes {
            items.extend([("", MenuDo::Rule), one(phrase("Delete"), "gone", false)]);
        }
        items
    }

    /// What a link among words offers besides its address: its file, and to
    /// stand on a line of its own as a card.
    pub(crate) fn link_items(&mut self, link: &live::MenuLink, cx: &mut Context<Self>) -> Vec<(&'static str, MenuDo)> {
        let mut items = crate::links::items(&link.url, &link.words, &link.raw);
        if notebook(&self.path) || written_as(&self.path).is_some() {
            return items;
        }
        let wiki = live::wiki_of(&link.url).map(|(inside, _)| notes::named(inside).file.to_string());
        let web = file_core::link_card::is_web(&link.url);
        let file = match &wiki {
            Some(name) => self.doc_canvas.as_ref().and_then(|c| c.names.leads.get(name).cloned().flatten()),
            None if web || link.url.starts_with('#') => None,
            None => match crate::links::target(&link.url) {
                crate::links::Target::Path(p, _) => Some(if p.is_absolute() { p } else { self.root().join(p) }).filter(|p| p.is_file()),
                _ => None,
            },
        };
        if self.framed.is_none() && !self.reading_only && (web || file.is_some()) {
            let place = format!("{}-{}", link.at.start, link.at.end);
            let frames = file.as_deref().is_some_and(|f| super::framed::frames(f).is_some() || is_picture(f));
            items.push(("", MenuDo::Rule));
            items.extend(Self::shown_as(None, frames, &place));
        }
        if let Some(file) = file {
            items.push(("", MenuDo::Rule));
            items.extend(Self::file_items(&file));
        }
        let _ = cx;
        items
    }

    /// A choice of a thing's menu, by its line, or of a link's, by its bytes.
    pub(crate) fn thing_do(&mut self, what: &'static str, place: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((from, to)) = place.split_once('-') {
            if let (Ok(from), Ok(to)) = (from.parse(), to.parse()) {
                self.hand_to_words(window, cx);
                self.link_as(what, from..to, cx);
            }
            return;
        }
        let Some((line, figure)) = place.parse::<usize>().ok().and_then(|line| self.figures().into_iter().find(|(l, _)| *l == line)) else { return };
        // The change is the text's, and so is ⌘Z after it.
        self.hand_to_words(window, cx);
        let across = match what {
            "left" => Some(Across::Start),
            "center" => Some(Across::Center),
            "right" => Some(Across::End),
            _ => None,
        };
        if let Some(across) = across {
            return figure.update(cx, |f, cx| f.put(across, cx));
        }
        match what {
            "own" | "full" => figure.update(cx, |f, cx| f.set_width(what == "full", cx)),
            "view" => {
                let from = figure.read(cx).stands();
                self.view_picture(&figure, from, window, cx);
            }
            "open" => self.open_thing(&figure, window, cx),
            "gone" => {
                if let Some(c) = &self.doc_canvas {
                    c.editor.update(cx, |e, cx| e.take_out(line, cx));
                }
            }
            _ => {
                let (lone, name) = {
                    let f = figure.read(cx);
                    (f.facts.lone.clone(), f.name())
                };
                let with = self.written_as_card(what, &lone, &name, figure.read(cx).file.as_deref());
                if let Some(c) = &self.doc_canvas {
                    c.editor.update(cx, |e, cx| e.write_line(line, &with, cx));
                }
            }
        }
    }

    fn hand_to_words(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = &self.doc_canvas {
            window.focus(&c.editor.read(cx).keyboard(), cx);
        }
    }

    /// A line's thing written to show another way: whole, as a card, a link.
    fn written_as_card(&self, what: &str, lone: &Lone, name: &str, file: Option<&Path>) -> String {
        let size = match what {
            "large" => Some(CardSize::Large),
            "medium" => Some(CardSize::Medium),
            "small" => Some(CardSize::Small),
            _ => None,
        };
        let stem = file.and_then(|f| f.file_stem()).map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string());
        let words = if lone.words.trim().is_empty() { stem } else { lone.words.clone() };
        // A name alone is a wikilink's; elsewhere a file is by its place.
        let wiki = lone.written == Written::Wiki;
        let src = match file {
            Some(file) if wiki && size.is_some() => super::tools::relative(file, &self.root()),
            _ => lone.src.clone(),
        };
        match (what, size) {
            (_, Some(size)) => notes::card_markup(&src, &words, size, lone.across.filter(|_| size == CardSize::Large).unwrap_or_default()),
            ("link", _) if wiki => format!("[[{}{}]]", lone.src, lone.part.as_ref().map(|p| format!("#{p}")).unwrap_or_default()),
            ("link", _) => notes::link_markup(&src, &words),
            _ => Lone { card: None, across: None, width: None, words: if wiki { String::new() } else { words }, written: if wiki { Written::Wiki } else { Written::Markdown }, ..lone.clone() }.line(false, None),
        }
    }

    /// A link among words brought onto a line of its own as a card, or whole:
    /// what stood before it and after it keep lines of their own.
    fn link_as(&mut self, what: &str, at: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let Some(editor) = self.doc_canvas.as_ref().map(|c| c.editor.clone()) else { return };
        let text = editor.read(cx).text();
        let Some(raw) = text.get(at.clone()).map(str::to_string) else { return };
        let link = raw.strip_prefix("[[").and_then(|r| r.strip_suffix("]]"));
        let lone = match link {
            Some(inside) => {
                let n = notes::named(inside);
                Lone { src: n.file.into(), part: n.part.map(str::to_string), words: n.words.unwrap_or("").into(), width: None, across: None, written: Written::Wiki, card: None }
            }
            None => match notes::lone(&format!("!{raw}"), false) {
                Some(lone) => lone,
                // An address written bare.
                None => Lone { src: raw.trim_matches(['<', '>']).to_string(), part: None, words: String::new(), width: None, across: None, written: Written::Markdown, card: None },
            },
        };
        let file = match link {
            Some(_) => self.doc_canvas.as_ref().and_then(|c| c.names.leads.get(&lone.src).cloned().flatten()),
            None => None,
        };
        let name = if file_core::link_card::is_web(&lone.src) { lone.src.clone() } else { Path::new(&lone.src).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
        let with = self.written_as_card(what, &lone, &name, file.as_deref());
        if what == "link" || with == raw {
            return;
        }
        let from = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
        let to = text[at.end..].find('\n').map_or(text.len(), |n| at.end + n);
        let (before, after) = (text[from..at.start].trim_end(), text[at.end..to].trim_start());
        let line = [before, &with, after].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        editor.update(cx, |e, cx| e.apply_edits(vec![(from..to, line)], cx));
    }

    /// What is done to a file by its menu.
    pub(crate) fn file_do(&mut self, what: &str, file: &Path, cx: &mut Context<Self>) {
        match what {
            "open" => cx.emit(PaneEvent::Open(file.to_path_buf())),
            "reveal" => crate::sys::reveal(file),
            _ => {
                if let Some(host) = crate::host() {
                    host.open_elsewhere(file);
                }
            }
        }
    }
}

/// Shared by every file until it has one of its own.
pub(crate) fn wiki_from_the_first() -> live::Wiki {
    live::Wiki { all: crate::notes().library(), found: HashMap::new() }
}


#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_line_that_is_one_thing_is_found_outside_code() {
        let text = "---\na: ![[x]]\n---\n![a](b.png)\nwords ![a](b.png)\n```\n![[c]]\n```\n<img src=\"d.png\">\n![[e#F]]";
        let found: Vec<(usize, String)> = lone_lines(text).into_iter().map(|l| (l.line, l.lone.src)).collect();
        assert_eq!(found, [(3, "b.png".to_string()), (8, "d.png".into()), (9, "e".into())]);
        let bare = without(text, &[3, 9].into());
        assert_eq!(bare.len(), text.len());
        assert!(!bare.contains("(b.png)\nwords") && bare.contains("words ![a](b.png)"));
    }
}
