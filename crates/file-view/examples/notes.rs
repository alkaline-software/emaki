//! A notes app at its least, over the folder beside this file: every link by
//! name, frames, cards, a note that writes itself down, its name over its
//! words, and the text as it is written beside it.
//!
//!     cargo run --locked -p file-view --example notes -- [folder or note]
//!
//! With no folder the one here is copied to a place of the system's and shown
//! from there. `NOTES_GO` has a script's steps, as `one_file` has them, and
//! three more: `beside`, `open=<name>`, `caret=<byte>`; `type=<words>` types.
//! `NOTES_PLAIN=1` leaves the folder out: each file is one on its own.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use file_view::notes::{beside, Notes, Offer};
use file_view::pane::{Pane, PaneEvent};
use file_view::scroll::{router, Scrollers};
use file_view::{Asked, Choice, Host, Kept, Navigation, Page, Settings, Viewer, ViewerEvent};
use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Root};

/// The folder as a library of notes.
struct Folder(PathBuf);

impl Folder {
    fn files(&self) -> Vec<PathBuf> {
        let (mut found, mut folders) = (Vec::new(), vec![self.0.clone()]);
        while let Some(dir) = folders.pop() {
            for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
                if path.is_dir() {
                    folders.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        found.sort();
        found
    }
}

fn is_note(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "md")
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn name(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

impl Notes for Folder {
    fn library(&self) -> bool {
        true
    }

    fn find(&self, from: &Path, wanted: &str) -> Option<PathBuf> {
        beside(from, wanted).or_else(|| self.files().into_iter().find(|f| name(f) == wanted || (is_note(f) && stem(f).eq_ignore_ascii_case(wanted))))
    }

    fn offers(&self, from: &Path, typed: &str, frame: bool) -> Vec<Offer> {
        let all = self.files().into_iter().filter(|f| f != from && (frame || is_note(f))).map(|f| {
            let called = if is_note(&f) { stem(&f) } else { name(&f) };
            let folder = f.parent().and_then(|p| p.strip_prefix(&self.0).ok()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            Offer { write: called.clone(), name: called, detail: folder, file: Some(f) }
        });
        file_view::notes::ranked(all, typed)
    }

    fn keep(&self, _: &Path, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        file_view::notes::beside_as(&self.0.join("kept"), "picture", ext, bytes).map_err(|e| e.to_string())
    }

    fn bring(&self, _: &Path, file: &Path) -> Result<PathBuf, String> {
        if file.starts_with(&self.0) {
            return Ok(file.to_path_buf());
        }
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        let ext = file.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        file_view::notes::beside_as(&self.0.join("kept"), &stem(file), &ext, &bytes).map_err(|e| e.to_string())
    }

    fn reference(&self, _: &Path, file: &Path) -> Option<String> {
        Some(if is_note(file) { format!("[[{}]]", stem(file)) } else { format!("![[{}]]", name(file)) })
    }

    fn renames(&self, file: &Path) -> bool {
        file.starts_with(&self.0)
    }
}

struct Here {
    kept: RefCell<Kept>,
    notes: Option<Arc<Folder>>,
    window: RefCell<Option<WeakEntity<Window1>>>,
    /// `NOTES_ROUND`: the corners of the sheet, as a product that rounds it.
    round: f32,
}

impl Host for Here {
    fn kept(&self) -> Kept {
        self.kept.borrow().clone()
    }

    fn keep(&self, kept: Kept) {
        *self.kept.borrow_mut() = kept;
    }

    fn notes(&self) -> Arc<dyn Notes> {
        match &self.notes {
            Some(folder) => folder.clone(),
            None => Arc::new(file_view::notes::Beside),
        }
    }

    fn page(&self) -> Page {
        if self.notes.is_none() {
            return Page::default();
        }
        Page { words: 720., saves: Some(Duration::from_secs(2)), capitals: true, corners: Corners::all(px(self.round)), bar: self.round, ..Default::default() }
    }

    fn choices_here(&self, _: &Path) -> Vec<Choice> {
        vec![Choice { id: "own", icon: "icons/file-export.svg", words: "Export…".into() }]
    }

    fn over_words(&self, pane: &Entity<Pane>, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.notes.as_ref()?;
        let called = stem(&pane.read(cx).path);
        let theme = cx.theme();
        Some(div().w_full().pb(px(8.)).mb(px(12.)).border_b_1().border_color(theme.border).text_size(px(30.)).line_height(relative(1.25)).font_weight(FontWeight::BOLD).child(called).into_any_element())
    }

    fn navigation(&self) -> Navigation {
        if self.draws_tools() { Navigation::Apart } else { Navigation::Beside }
    }

    /// `NOTES_TOOLS`: as a product that draws them itself has it, with the headings
    /// in a place of its own.
    fn draws_tools(&self) -> bool {
        std::env::var_os("NOTES_TOOLS").is_some()
    }

    fn asked(&self, what: Asked, cx: &mut App) {
        let Some(window) = self.window.borrow().as_ref().and_then(WeakEntity::upgrade) else { return };
        match what {
            Asked::Make { from, name } => {
                let path = from.with_file_name(format!("{name}.md"));
                if let Err(e) = std::fs::write(&path, "") {
                    eprintln!("{e}");
                }
                file_view::notes_changed(cx);
                window.update(cx, |w, cx| w.next(path, cx));
            }
            Asked::Rename { file, name, .. } => {
                if let Err(e) = std::fs::rename(&file, file.with_file_name(&name)) {
                    return eprintln!("{e}");
                }
                // The links to it are the product's to change, in every note: in
                // an open one as it is typed, in the rest on the disk. Here only
                // those by its whole name are.
                let was = file.file_name().unwrap_or_default().to_string_lossy().to_string();
                let open = window.read(cx).open.clone();
                for pane in open.values() {
                    pane.update(cx, |p, cx| {
                        let text = p.text(cx).unwrap_or_default();
                        p.edit(text.match_indices(&was).map(|(at, w)| (at..at + w.len(), name.clone())).collect(), cx);
                    });
                }
                for note in self.notes.iter().flat_map(|n| n.files()).filter(|f| is_note(f) && !open.contains_key(f)) {
                    let Ok(text) = std::fs::read_to_string(&note) else { continue };
                    if text.contains(&was) {
                        let _ = std::fs::write(note, text.replace(&was, &name));
                    }
                }
                file_view::notes_changed(cx);
            }
            Asked::Written { file } => eprintln!("written {}", file.display()),
            Asked::Joined { file } => eprintln!("joined {}", file.display()),
            // The file worked in now, for a list of them to mark.
            Asked::Pressed { .. } => {}
            Asked::Choice { id, .. } => eprintln!("chosen {id}"),
        }
    }
}

impl file_browser::Host for Here {
    fn app(&self) -> &'static str {
        "Notes"
    }

    fn language(&self) -> &'static str {
        file_view::i18n::lang()
    }

    fn hold(&self) -> PathBuf {
        home().join("held")
    }

    fn trash(&self, _: &Path) -> Result<(), String> {
        Err("nothing is thrown away here".into())
    }

    fn reveal(&self, path: &Path) {
        file_view::sys::reveal(path);
    }

    fn kept(&self) -> file_browser::Kept {
        Default::default()
    }

    fn keep(&self, _: file_browser::Kept, _: &mut App) {}
}

fn home() -> PathBuf {
    std::env::var_os("NOTES_HOME").map_or_else(|| std::env::temp_dir().join("file-view-notes"), PathBuf::from)
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(file_view::load(path).or_else(|| icons::load(path)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(icons::list(path).into_iter().map(Into::into).collect())
    }
}

struct Window1 {
    viewer: Entity<Viewer>,
    scrollers: Rc<Scrollers>,
    focus: FocusHandle,
    pane: Option<Entity<Pane>>,
    /// Every note there was a turn to, as an app's tabs are.
    open: HashMap<PathBuf, Entity<Pane>>,
    /// Another note, to be shown at the next draw.
    next: Option<PathBuf>,
    beside: bool,
    /// Words to be shown in the note turned to.
    place: Option<String>,
    sought: Option<String>,
    /// The same note in a window of its own, a menu bar's say.
    twin: Option<(AnyWindowHandle, Entity<Window1>)>,
    /// The next file is only looked at.
    looks: bool,
}

impl Window1 {
    fn new(file: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scrollers = Rc::new(Scrollers::default());
        let viewer = cx.new(|cx| Viewer::new(scrollers.clone(), window, cx));
        cx.observe(&viewer, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&viewer, |_, _, ev: &ViewerEvent, _| {
            if let ViewerEvent::Bad(words) = ev {
                eprintln!("{words}");
            }
        })
        .detach();
        // What is still to be written is, before the app is gone.
        cx.on_app_quit(|this, cx| {
            for pane in this.open.values() {
                if let Err(why) = pane.update(cx, |p, cx| p.write(cx)) {
                    eprintln!("not written: {why}");
                }
            }
            async {}
        })
        .detach();
        Self { viewer, scrollers, focus: cx.focus_handle(), pane: None, open: HashMap::new(), next: Some(file), beside: false, place: None, sought: None, twin: None, looks: false }
    }

    fn next(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.next = Some(path);
        cx.notify();
    }

    fn turn_to(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let scrollers = self.scrollers.clone();
        let at = std::time::Instant::now();
        // How long a note takes to be drawn, for a script that asks.
        if std::env::var_os("NOTES_TIME").is_some() {
            window.on_next_frame(move |_, _| eprintln!("opened in {:.1} ms", at.elapsed().as_secs_f64() * 1000.));
        }
        if let Some(pane) = self.open.get(path).cloned() {
            return self.turned_to(pane, window, cx);
        }
        let looks = std::mem::take(&mut self.looks);
        let pane = cx.new(|cx| if looks { Pane::look_at(path, scrollers, window, cx) } else { Pane::open(path, scrollers, None, window, cx) });
        self.open.insert(path.to_path_buf(), pane.clone());
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&pane, |this, _, ev: &PaneEvent, cx| match ev {
            PaneEvent::Bad(words) => eprintln!("{words}"),
            PaneEvent::Open(path) => this.next(path.clone(), cx),
            _ => {}
        })
        .detach();
        pane.update(cx, |p, cx| p.set_beside(self.beside, cx));
        self.turned_to(pane, window, cx);
    }

    fn turned_to(&mut self, pane: Entity<Pane>, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer.update(cx, |v, cx| v.show(Some(pane.clone()), window, cx));
        self.pane = Some(pane);
        if let Some(words) = self.place.take() {
            self.show(&words, cx);
        }
        if let (Some(words), Some(pane)) = (self.sought.take(), &self.pane) {
            pane.update(cx, |p, cx| p.find_words(&words, cx));
        }
    }

    fn show(&self, words: &str, cx: &mut Context<Self>) {
        let Some(pane) = &self.pane else { return };
        pane.update(cx, |p, cx| {
            if let Some(at) = p.text(cx).unwrap_or_default().find(words) {
                p.show_place(at..at + words.len(), cx);
            }
        });
    }

    /// A script's step: the text beside, another note, files held over a place
    /// (`held=x,y`) and let go there (`drop=x,y,a file`); words put in place of
    /// others in a note by its name (`change=Plan.md,was,with`), a place shown
    /// (`place=words`), a link put by a sheet (`link=words,address`), and what
    /// there is of the note said (`say`).
    fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.pane.clone() else { return false };
        match what {
            "beside" => {
                self.beside = !self.beside;
                pane.update(cx, |p, cx| p.set_beside(self.beside, cx));
            }
            "open" => {
                if let Some(path) = beside(&pane.read(cx).path, with) {
                    self.next(path, cx);
                }
            }
            "held" | "drop" => {
                let mut of = with.splitn(3, ',');
                let mut n = || of.next().and_then(|n| n.trim().parse().ok()).unwrap_or(0.);
                let at = point(px(n()), px(n()));
                let file = of.next().map(PathBuf::from);
                pane.update(cx, |p, cx| match file {
                    Some(file) => p.files_dropped(&[file], at, window, cx),
                    None => p.files_held(Some(at), cx),
                });
            }
            "change" => {
                let of: Vec<&str> = with.splitn(3, ',').collect();
                if let [name, was, with] = of[..] {
                    for (_, pane) in self.open.iter().filter(|(p, _)| p.ends_with(name)) {
                        pane.update(cx, |p, cx| {
                            let text = p.text(cx).unwrap_or_default();
                            p.edit(text.match_indices(was).map(|(at, w)| (at..at + w.len(), with.to_string())).collect(), cx)
                        });
                    }
                }
            }
            "place" if self.next.is_some() => self.place = Some(with.to_string()),
            "place" => self.show(with, cx),
            "link" => pane.update(cx, |p, cx| {
                let ask = p.link_ask(cx);
                eprintln!("{ask:?}");
                if let (Some(ask), Some((words, href))) = (ask, with.split_once(',')) {
                    p.put_link(&ask, words, href, window, cx);
                }
            }),
            "say" => {
                for (path, pane) in &self.open {
                    let p = pane.read(cx);
                    eprintln!("{}: {}{:?}", path.file_name().unwrap_or_default().to_string_lossy(), if p.dirty(cx) { "changed " } else { "" }, p.text(cx).unwrap_or_default());
                }
            }
            // A file only looked at, the keyboard to the other side, and the
            // note in a second window, whose steps begin with `2.`.
            "look" => {
                if let Some(path) = beside(&pane.read(cx).path, with) {
                    self.looks = true;
                    self.next(path, cx);
                }
            }
            "hand" => pane.update(cx, |p, cx| {
                use file_view::pane::Side;
                let to = if p.keyboard(window, cx) == Some(Side::Words) { Side::Written } else { Side::Words };
                p.turn_hand(to, window, cx);
                eprintln!("the keyboard is in {:?}", p.keyboard(window, cx));
            }),
            "putaway" => pane.update(cx, |p, cx| p.let_go(window, cx)),
            "covered" => pane.update(cx, |p, cx| p.set_covered(with.parse().unwrap_or(0.), cx)),
            "twin" => {
                let (path, me) = (pane.read(cx).path.clone(), cx.weak_entity());
                cx.defer(move |cx| {
                    let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(560.), px(600.)), cx))), ..Default::default() };
                    let mut twin = None;
                    let opened = cx.open_window_sync(options, |window, cx| {
                        let view = cx.new(|cx| Window1::new(path, window, cx));
                        twin = Some((window.window_handle(), view.clone()));
                        cx.new(|cx| Root::new(view, window, cx))
                    });
                    if let Err(e) = opened {
                        eprintln!("the window did not open: {e}");
                    }
                    let _ = me.update(cx, |w, _| w.twin = twin);
                });
            }
            // The product's own bar and tools: words looked for (`words=`), the
            // next one, the one before (`next=back`) or an end of it, and what
            // the caret stands in.
            "words" if self.next.is_some() => self.sought = Some(with.to_string()),
            "words" => pane.update(cx, |p, cx| p.find_words(with, cx)),
            "next" => pane.update(cx, |p, cx| p.find_step(with != "back", cx)),
            "ends" => pane.update(cx, |p, cx| p.find_ends(cx)),
            "here" => pane.update(cx, |p, cx| eprintln!("{:?} found {:?}", p.here(cx), p.found(cx))),
            "make" => {
                use file_view::live::{Listed, Make};
                let make = match with {
                    "bold" => Make::Bold,
                    "tasks" => Make::List(Listed::Tasks),
                    "table" => Make::Table,
                    "redo" => Make::Redo,
                    _ => Make::Undo,
                };
                pane.update(cx, |p, cx| p.make(make, window, cx));
            }
            "reading" => pane.update(cx, |p, cx| p.set_reading(!p.reads(), cx)),
            "size" => {
                let size: Vec<f32> = with.split(',').filter_map(|n| n.parse().ok()).collect();
                pane.update(cx, |p, cx| p.set_size((size.len() == 2).then(|| (size[0], size[1])), cx));
            }
            "learn" => {
                if let Err(e) = file_view::proof::learn(with, cx) {
                    eprintln!("{e}");
                }
            }
            "letgo" => pane.update(cx, |p, cx| p.let_changes_go(cx)),
            _ => return false,
        }
        cx.notify();
        true
    }

    fn go(&self, steps: String, window: &Window, cx: &mut Context<Self>) {
        file_view::sys::keep_on_top(window);
        let viewer = self.viewer.clone();
        cx.spawn_in(window, async move |this, cx| {
            for step in steps.split(';').map(str::to_string) {
                let (what, with) = step.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((step, String::new()));
                if what == "wait" {
                    cx.background_executor().timer(Duration::from_millis(with.parse().unwrap_or(200))).await;
                    continue;
                }
                let twin = what.strip_prefix("2.").map(str::to_string);
                let other = twin.is_some().then(|| this.read_with(cx, |w, cx| w.twin.as_ref().map(|(h, w)| (*h, w.downgrade(), w.read(cx).viewer.clone()))).ok().flatten()).flatten();
                let what = twin.unwrap_or(what);
                let (viewer, this) = (viewer.clone(), this.clone());
                let _ = cx.update(move |window, cx| {
                    let (handle, this, viewer) = other.unwrap_or((window.window_handle(), this, viewer));
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| match what.as_str() {
                            "quit" => cx.quit(),
                            "shot" => {
                                if let Err(e) = file_view::sys::shoot_window(window, with.as_ref()) {
                                    eprintln!("{e}");
                                }
                            }
                            "key" | "type" => {
                                let os = cx.platform_info().os;
                                let strokes: Vec<String> = if what == "key" { with.split(' ').map(str::to_string).collect() } else { with.chars().map(|c| if c == ' ' { "space".into() } else if c.is_uppercase() { format!("shift-{}", c.to_lowercase()) } else { c.to_string() }).collect() };
                                for (k, c) in strokes.iter().zip(with.chars().map(Some).chain(std::iter::repeat(None))) {
                                    let Ok(mut stroke) = Keystroke::parse_with_os(k, os) else { continue };
                                    if what == "type" {
                                        stroke.key_char = c.map(String::from);
                                    }
                                    window.dispatch_keystroke(stroke, cx);
                                }
                            }
                            _ if this.update(cx, |w, cx| w.step(&what, &with, window, cx)).unwrap_or(false) => {}
                            _ if viewer.update(cx, |v, cx| v.step(&what, &with, window, cx)) => {}
                            _ if viewer.read(cx).pane().cloned().is_some_and(|p| p.update(cx, |p, cx| p.step(&what, &with, window, cx))) => {}
                            _ => file_view::press(&what, &with.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<f32>>(), window, cx),
                        });
                    });
                });
            }
        })
        .detach();
    }
}

impl Render for Window1 {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(path) = self.next.take() {
            self.turn_to(&path, window, cx);
        }
        file_view::widgets::drawing(window, cx);
        self.scrollers.begin();
        let room = window.viewport_size();
        let (w, h) = (f32::from(room.width), f32::from(room.height));
        let half = if self.beside { (w / 2.).round() } else { 0. };
        let file = self.viewer.update(cx, |v, cx| v.draw(w - half, h, false, window, cx));
        let written = self.pane.clone().filter(|_| self.beside).and_then(|p| p.update(cx, |p, cx| p.draw_written(cx)));
        let over = self.viewer.update(cx, |v, cx| v.over(window, cx));
        let theme = cx.theme().clone();
        Viewer::serve(&self.viewer, div().id("window"))
            .key_context("Window")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            // Files dragged here from another app.
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                if let Some(pane) = &this.pane {
                    pane.update(cx, |p, cx| p.files_held(Some(ev.event.position), cx));
                }
            }))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                let at = window.mouse_position();
                if let Some(pane) = &this.pane {
                    pane.update(cx, |p, cx| p.files_dropped(files.paths(), at, window, cx));
                }
            }))
            .child(router(&self.scrollers, cx.entity_id()))
            .child(h_flex().size_full().items_stretch().child(v_flex().w(px(w - half)).h_full().child(file)).children(written.map(|el| div().w(px(half)).h_full().border_l_1().border_color(theme.border).child(el))))
            .children(over)
    }
}

/// The folder beside this file, copied where it may be written in.
fn ours() -> PathBuf {
    fn copy(from: &Path, to: &Path) {
        let _ = std::fs::create_dir_all(to);
        for path in std::fs::read_dir(from).into_iter().flatten().flatten().map(|e| e.path()) {
            let to = to.join(path.file_name().unwrap_or_default());
            if path.is_dir() { copy(&path, &to) } else { drop(std::fs::copy(&path, &to)) }
        }
    }
    let to = home().join("vault");
    let _ = std::fs::remove_dir_all(&to);
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/vault"), &to);
    to
}

fn main() {
    let given = std::env::args().nth(1).map(PathBuf::from).and_then(|p| std::path::absolute(p).ok());
    let given = given.unwrap_or_else(ours);
    let (folder, file) = if given.is_dir() { (given.clone(), given.join("Home.md")) } else { (given.parent().unwrap_or(Path::new("/")).to_path_buf(), given) };
    file_core::install(file_core::Product { name: "Notes", version: "0", root: home });
    cursors::install();
    gpui_platform::application().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        if std::env::var_os("NOTES_DARK").is_some() {
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        }
        // A formula's room in its line is measured in the face it is set in.
        let _ = cx.text_system().add_fonts(vec![file_core::math::FACE.into()]);
        // Faces of a folder's, and the one words are set in.
        if let Ok(dir) = std::env::var("NOTES_FONTS") {
            let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "ttf" || e == "otf"));
            let _ = cx.text_system().add_fonts(files.filter_map(|p| std::fs::read(p).ok()).map(Into::into).collect());
            file_view::fonts::set(std::env::var("NOTES_FACE").unwrap_or_else(|_| "Inter".into()), FontFallbacks::from_fonts(vec!["PingFang SC".into()]), cx);
        }
        file_view::i18n::set(&std::env::var("NOTES_LANG").unwrap_or_default());
        let notes = std::env::var_os("NOTES_PLAIN").is_none().then(|| Arc::new(Folder(folder)));
        let here = Rc::new(Here { kept: Default::default(), notes, window: Default::default(), round: std::env::var("NOTES_ROUND").ok().and_then(|n| n.parse().ok()).unwrap_or(0.) });
        file_browser::install(here.clone(), cx);
        cx.bind_keys(file_browser::key_bindings());
        file_view::install(here.clone(), cx);
        file_view::pane::set(Settings::default(), cx);
        let keys = file_view::shortcuts::bindings(cx);
        cx.bind_keys(keys);
        cx.bind_keys([KeyBinding::new("secondary-s", file_view::Save, None), KeyBinding::new("secondary-f", file_view::FindHere, None)]);
        cx.bind_keys(file_view::key_bindings());
        let wide: Vec<f32> = std::env::var("NOTES_SIZE").unwrap_or_default().split(',').filter_map(|n| n.parse().ok()).collect();
        let wide = if wide.len() == 2 { size(px(wide[0]), px(wide[1])) } else { size(px(1100.), px(820.)) };
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, wide, cx))), ..Default::default() };
        let opened = cx.open_window_sync(options, |window, cx| {
            let view = cx.new(|cx| Window1::new(file, window, cx));
            *here.window.borrow_mut() = Some(view.downgrade());
            if let Ok(steps) = std::env::var("NOTES_GO") {
                view.update(cx, |v, cx| v.go(steps, window, cx));
            }
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("the window did not open: {e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(false);
    });
}
