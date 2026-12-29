//! The file showing in a window, whole: its tools in a row over it, the panel
//! beside it, the file, its foot, and over the window its menus and cards. A window
//! has one, whichever of its files shows (`Viewer::show`), and draws it in
//! two places: `draw` where the file goes, and `over` as the last thing in
//! the window but its own questions.
//!
//! What only the window can do is an event of the viewer (`ViewerEvent`) or
//! of the pane (`PaneEvent`: another file, a place to save).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use file_core::watch::Watch;

use crate::i18n::t;
use crate::menu::{EditDo, MenuDo, Menus};
use crate::pane::{FileBody, Pane, PaneEvent};
use crate::panel::{heads_by_level, Beside, Panel, Paneled};
use crate::scroll::Scrollers;
use crate::widgets::{swallow_click, tip, Fig};

mod acts;
mod foot;
mod probe;
mod tools;

pub use acts::{ways, ways_w, ActsHere};
pub(crate) use foot::{control as foot_control, folded as foot_folded, Form, PageAt, Press, SizeNow, BUTTON as FOOT_BUTTON, CONTROL_H as FOOT_CONTROL, FOLDED as FOOT_FOLDED, ROUND as FOOT_ROUND};
pub use probe::{lit, press};

actions!(files, [Save, ToggleRaw, ToggleContents, ZoomIn, ZoomOut, ZoomReset, FindHere, ReplaceHere, ToggleWrap, PastePlain, Export, Print]);

/// The room the tools' row keeps from its sides.
const SHEET_MARGIN: f32 = 12.;

/// What the viewer asks of the window it is in.
pub enum ViewerEvent {
    /// Something did not go: to be said over the page.
    Bad(String),
    /// Whether spelling and grammar are checked: a setting, the same for every
    /// file (`Settings::writing`). Which language a file is in is its own.
    Writing { check: bool },
    /// Where the file's pages and headings are listed is to open, or shut:
    /// asked of a product that has a place of its own for them
    /// (`Navigation::Apart`).
    Navigation,
    /// The file showing was made into another: said the same way, and a press
    /// on what is said shows the file (`sys::reveal`).
    Made { words: String, file: std::path::PathBuf },
}

impl EventEmitter<ViewerEvent> for Viewer {}

pub struct Viewer {
    pane: Option<Entity<Pane>>,
    told: Option<Subscription>,
    /// A text of the product's own that is exported with no file showing
    /// (`export_words`).
    pub(crate) words: Option<crate::export::Words>,
    pub(crate) scrollers: Rc<Scrollers>,
    pub(crate) menus: Menus,
    /// The sheet the file is exported from, and what goes on with no sheet
    /// out, with since when: a file written, or set for the printer
    /// (`export.rs`).
    pub(crate) export: Option<Box<crate::export::ExportSheet>>,
    pub(crate) making: Option<(&'static str, std::time::Instant)>,
    /// A picture of the text over the window (`lightbox.rs`).
    pub(crate) picture: Option<crate::lightbox::LightBox>,
    /// What each line of the file's own menu does, by its place, and whose.
    doing: Vec<(&'static str, MenuDo)>,
    doing_for: Option<WeakEntity<Pane>>,
    /// Where how the text is written was last drawn (`pane/written.rs`).
    written_at: crate::widgets::Anchors,
    /// The bar under the sheet (`foot.rs`).
    foot: foot::Foot,
    /// The headings of a text, beside it. A PDF, a Word document and a deck
    /// have a panel of their own, the same one (`panel.rs`).
    heads: Panel,
    /// The keyboard in the place a product lists them in (`navigation`).
    apart: FocusHandle,
    /// Whose headings the panel has.
    heads_of: Option<Rc<Vec<crate::pane::FileHead>>>,
    heads_fig: Rc<RefCell<Fig>>,
    /// How wide it was last drawn.
    wide: f32,
    /// How far the middle of the page is from the window's (`size.rs`): the
    /// tools stand over the page.
    aside: f32,
    /// Tells of a change to the file showing (`look`).
    watch: Option<Watch>,
    /// What the last file read could have done to it (`acts`).
    acts_were: ActsHere,
}

/// What a file has beside it, and the pane that draws it: none while the
/// file is still being read.
pub(super) enum BesideOf {
    Pdf(Option<Entity<crate::reader::Reader>>),
    Word(Option<crate::written::Office<crate::word::WordPane>>),
    Deck(Option<crate::written::Office<crate::deck::DeckPane>>),
    /// A text's headings, which the window draws.
    Text,
}

impl Viewer {
    /// The one of a window, with no file yet. `scrollers` is the window's
    /// router (`scroll::router`).
    pub fn new(scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| gpui_component::input::InputState::new(window, cx).placeholder(t("Filter")));
        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        let mut heads = Panel::new(Some(filter));
        heads.set(if crate::kept().contents.unwrap_or(false) { Beside::Contents } else { Beside::None });
        // The file showing changed on the disk, as the system says it.
        let (tell, mut told) = futures::channel::mpsc::unbounded::<()>();
        let watch = Watch::new(move || tell.unbounded_send(()).is_ok());
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while told.next().await.is_some() {
                if this.update(cx, |this, cx| this.look(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        // A change made on another machine's disk is told by nobody.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.look(cx);
            }
        })
        .detach();
        let handle = window.window_handle();
        let me = cx.weak_entity();
        VIEWERS.with(|v| {
            let mut v = v.borrow_mut();
            v.retain(|(_, w)| w.upgrade().is_some());
            v.push((handle, me));
        });
        Self {
            pane: None,
            told: None,
            words: None,
            scrollers,
            menus: Menus::default(),
            export: None,
            making: None,
            picture: None,
            doing: Vec::new(),
            doing_for: None,
            written_at: Default::default(),
            foot: Default::default(),
            heads,
            apart: cx.focus_handle(),
            heads_of: None,
            heads_fig: Default::default(),
            wide: 0.,
            aside: 0.,
            watch,
            acts_were: ActsHere::default(),
        }
    }

    // -- which file -------------------------------------------------------------

    pub fn pane(&self) -> Option<&Entity<Pane>> {
        self.pane.as_ref()
    }

    /// Another file showing, or none. The one that showed keeps its place,
    /// and what stands in the window for it (a page of HTML's own view) goes.
    pub fn show(&mut self, pane: Option<Entity<Pane>>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane != pane {
            self.foot_of_another();
            self.close_export(window, cx);
            if let Some(was) = self.pane.take() {
                was.update(cx, |p, cx| p.behind(window, cx));
            }
        }
        self.told = pane.as_ref().map(|p| cx.subscribe(p, Self::heard));
        self.pane = pane;
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| {
                p.shown = true;
                p.focus_due = true;
                p.tick(cx);
            });
        }
        self.watch_shown(cx);
        cx.notify();
    }

    /// What the file showing asks that is answered here; the rest is the
    /// window's, which hears the pane too.
    fn heard(&mut self, pane: Entity<Pane>, ev: &PaneEvent, cx: &mut Context<Self>) {
        match ev {
            PaneEvent::Menu(at, items) if !items.is_empty() => {
                self.menus.show("doing", *at, MenuDo::entries(items));
                self.doing = items.clone();
                self.doing_for = Some(pane.downgrade());
            }
            PaneEvent::Drop(what, under, rows) => {
                self.menus.show_under(what, *under, rows.clone());
                self.doing_for = Some(pane.downgrade());
            }
            PaneEvent::Moved { .. } | PaneEvent::Watch => self.watch_shown(cx),
            _ => {}
        }
        cx.notify();
    }

    /// The file showing looked at on the disk.
    fn look(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| p.tick(cx));
        }
    }

    /// Has the system tell of what the file showing is known by on the disk.
    fn watch_shown(&self, cx: &App) {
        if let Some(watch) = &self.watch {
            watch.on(self.pane.as_ref().map(|p| p.read(cx).watched()).unwrap_or_default());
        }
    }

    // -- what is done to it -----------------------------------------------------

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| p.save(window, cx));
        }
    }

    pub fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| p.find_key(replace, window, cx));
        }
    }

    /// The clipboard's words with none of their looks, where the keyboard is: in
    /// the file, or in a field over it, which has none to lose.
    pub fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.pane.as_ref().is_some_and(|pane| pane.update(cx, |p, cx| p.paste_plain(window, cx)));
        if !here {
            window.dispatch_action(Box::new(gpui_component::input::Paste), cx);
        }
    }

    pub fn toggle_raw(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| p.toggle_raw(cx));
        }
        cx.notify();
    }

    /// Whether the file showing is only looked at (`Pane::look_at`).
    pub(crate) fn looks(&self, cx: &App) -> bool {
        self.pane.as_ref().is_some_and(|p| p.read(cx).looks())
    }

    /// Long lines folded or not, in every file.
    pub fn turn_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::pane::written::turn_wrap(window, cx);
    }

    /// The panel beside the file out, or away.
    pub fn toggle_contents(&mut self, cx: &mut Context<Self>) {
        if crate::panel::is_apart() && !self.looks(cx) {
            return cx.emit(ViewerEvent::Navigation);
        }
        match self.beside(cx) {
            Some(BesideOf::Pdf(Some(reader))) => reader.update(cx, |r, cx| r.toggle_side(cx)),
            Some(BesideOf::Word(Some(word))) => word.update(cx, |w, cx| w.toggle_side(cx)),
            Some(BesideOf::Deck(Some(deck))) => deck.update(cx, |d, cx| d.toggle_side(cx)),
            Some(BesideOf::Text) => {
                self.heads.turn(if self.heads.is_out() { Beside::None } else { Beside::Contents });
                let out = self.heads.is_out();
                crate::on(|k| k.contents = Some(out));
            }
            _ => return,
        }
        cx.notify();
    }

    /// The file larger, smaller, or as it was (none), for as long as it is open.
    pub fn zoom(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let Some(pane) = &self.pane else { return };
        pane.update(cx, |p, cx| {
            p.zoom_step(closer, cx);
            cx.notify();
        });
    }

    /// Escape, where nothing that has the keyboard answers it: a menu goes,
    /// else what is chosen in the file is let go.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_menu(cx) || self.close_picture(window, cx) {
        } else if self.asks_page() {
            self.ask_page_no_more(window, cx);
        } else if self.export.is_some() {
            self.close_export(window, cx);
        } else {
            if let Some(pane) = &self.pane {
                pane.update(cx, |p, cx| {
                    if p.peek.take().is_none() {
                        p.unselect(window, cx);
                    }
                });
            }
        }
        cx.notify();
    }

    /// A menu that is open goes: whether there was one. A window asks it of
    /// every Escape before anything else hears the key.
    pub fn close_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(word) = self.pane.as_ref().and_then(|p| p.read(cx).word_here()) {
            if word.update(cx, |w, cx| w.close_menu(cx)) {
                return true;
            }
        }
        let open = self.menus.open.is_some();
        if open {
            self.menus.close(cx);
            cx.notify();
        }
        open
    }

    /// Every command of a file heard on `el`, the window's root, which has
    /// the key context the commands are bound in (`shortcuts::Window`).
    pub fn serve<E: InteractiveElement>(this: &Entity<Self>, el: E) -> E {
        fn on<A: Action>(this: &Entity<Viewer>, does: fn(&mut Viewer, &mut Window, &mut Context<Viewer>)) -> impl Fn(&A, &mut Window, &mut App) + 'static {
            let this = this.clone();
            move |_, window, cx| this.update(cx, |v, cx| does(v, window, cx))
        }
        el.on_action(on::<Save>(this, |v, window, cx| v.save(window, cx)))
            .on_action(on::<ToggleRaw>(this, |v, _, cx| v.toggle_raw(cx)))
            .on_action(on::<ToggleContents>(this, |v, _, cx| v.toggle_contents(cx)))
            .on_action(on::<ZoomIn>(this, |v, _, cx| v.zoom(Some(true), cx)))
            .on_action(on::<ZoomOut>(this, |v, _, cx| v.zoom(Some(false), cx)))
            .on_action(on::<ZoomReset>(this, |v, _, cx| v.zoom(None, cx)))
            .on_action(on::<PastePlain>(this, |v, window, cx| v.paste_plain(window, cx)))
            .on_action(on::<ToggleWrap>(this, |v, window, cx| v.turn_wrap(window, cx)))
            .on_action(on::<FindHere>(this, |v, window, cx| v.find(false, window, cx)))
            .on_action(on::<Export>(this, |v, window, cx| v.export(window, cx)))
            .on_action(on::<Print>(this, |v, window, cx| v.print(window, cx)))
            .on_action(on::<ReplaceHere>(this, |v, window, cx| v.find(true, window, cx)))
    }

    // -- beside the file --------------------------------------------------------

    /// What the file showing has beside it, by its kind.
    pub(super) fn beside(&self, cx: &App) -> Option<BesideOf> {
        use crate::pane::FileBody;
        let pane = self.pane.clone()?;
        let p = pane.read(cx);
        Some(match &p.view.as_ref()?.body {
            FileBody::Pdf => BesideOf::Pdf(p.reader.clone().filter(|r| r.read(cx).is_open())),
            FileBody::Word => BesideOf::Word(p.word.clone()),
            FileBody::Deck => BesideOf::Deck(p.deck().cloned()),
            FileBody::Markdown(_) => BesideOf::Text,
            _ => return None,
        })
    }

    /// The headings of the text showing, in the panel beside its sheet, the
    /// one the reader is under lit. A text with none yet keeps the panel's
    /// room, so the first one written moves nothing.
    fn render_heads(&mut self, h: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.heads.is_out() && self.heads.takes() <= 0. {
            return None;
        }
        let pane = self.pane.clone()?;
        let heads = pane.update(cx, |p, cx| p.heads_now(cx));
        let same = match (&self.heads_of, &heads) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let list = heads.iter().flat_map(|h| h.iter()).map(|h| (h.level as usize, h.title.clone()));
            self.heads.take_heads(heads_by_level(list), None);
            self.heads_of = heads.clone();
        }
        let theme = cx.theme().clone();
        let under = heads.as_ref().and_then(|h| pane.read(cx).head_at(h, cx));
        // Not read yet is not the same as none: nothing is said until it is.
        let none = heads.as_ref().is_some_and(|h| h.is_empty());
        let ground = crate::look::layers(&theme).tools;
        let nothing = none.then(|| crate::empty::nothing_in(&self.heads_fig, t("Headings go here…").into(), 1., ground, &theme, cx.entity_id()));
        let list = div().relative().size_full().children(nothing).child(self.heads.draw_heads(under, h, cx)).into_any_element();
        if let Some(list) = self.heads.scroller() {
            self.scrollers.name(&list);
        }
        self.heads.filter.as_ref()?;
        Some(self.heads.draw(false, Beside::Contents, list, None, cx))
    }

    /// The pages and the headings of the file showing, in a place of the
    /// product's own this wide and tall (`Navigation::Apart`): the lists the
    /// panel beside a file has, their field and their switch, with no edge of
    /// their own. `room` is none while that place is shut, so nothing is drawn
    /// for it. None for a kind of file that has neither, and until the file is
    /// read. What is round it leaves alone the keys typed in it (`navigating`).
    pub fn navigation(&mut self, room: Option<(f32, f32)>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.looks(cx) {
            return None;
        }
        let list = match self.beside(cx)? {
            BesideOf::Pdf(reader) => reader?.update(cx, |r, cx| r.navigation(room, cx)),
            BesideOf::Word(word) => word?.update(cx, |w, cx| w.navigation(room, window, cx)),
            BesideOf::Deck(deck) => deck?.update(cx, |d, cx| d.navigation(room, window, cx)),
            BesideOf::Text => {
                self.heads.stand(room);
                self.render_heads(room?.1, cx)
            }
        }?;
        Some(div().size_full().track_focus(&self.apart).child(list).into_any_element())
    }

    /// Whether the keyboard is in that place: in its field, or on its list. A
    /// key there is heard by what the place is in too, and stopped it would
    /// not be typed.
    pub fn navigating(&self, window: &Window, cx: &App) -> bool {
        self.apart.contains_focused(window, cx)
    }

    /// Whether the file showing is of a kind with pages or headings to list.
    pub fn navigates(&self, cx: &App) -> bool {
        !self.looks(cx) && self.beside(cx).is_some()
    }

    // -- the page -------------------------------------------------------------------

    /// The file on its sheet, under its tools, in this much room. `covered`
    /// is whether something of the window's own stands over it.
    pub fn draw(&mut self, w: f32, h: f32, covered: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        self.wide = w;
        let Some(pane) = self.pane.clone() else { return div().into_any_element() };
        crate::widgets::shows(pane.entity_id().as_u64());
        let _within = crate::widgets::within();
        self.heads.step(w);
        let beside = if matches!(self.beside(cx), Some(BesideOf::Text)) { self.heads.takes() } else { 0. };
        self.aside = pane.update(cx, |p, cx| p.aside(w, beside, cx));
        let bar = self.render_tools(w - SHEET_MARGIN * 2., cx);
        let (bar_h, sliding) = self.tools_h(cx);
        // The sheet fills the card under the strip and the tools, edge to
        // edge: a ring of the card round it was room that held nothing. Its
        // one line is the top, under the tabs or the tools.
        // Its foot goes under both, the window's whole width.
        let foot_h = if self.has_foot(cx) { foot::FOOT_H } else { 0. };
        let sheet_h = (h - bar_h - foot_h).max(80.).round();
        let text = matches!(self.beside(cx), Some(BesideOf::Text));
        let heads = (text && self.heads.takes() > 0.).then(|| self.render_heads(sheet_h - 1., cx)).flatten();
        let sheet_w = (w - if heads.is_some() { self.heads.takes() } else { 0. }).max(80.).round();
        let covered = covered || self.export.is_some() || self.menus.open.is_some() || pane.read(cx).peek.is_some() || pane.read(cx).asks_which();
        let made = |pane: &Entity<Pane>, cx: &App| {
            let p = pane.read(cx);
            (p.reader.is_some(), p.word.is_some(), p.deck().is_some(), p.grid().is_some())
        };
        let had = made(&pane, cx);
        pane.update(cx, |p, cx| {
            p.room = (sheet_w, sheet_h - 1.);
            p.beside = w - sheet_w;
            p.covered = covered;
            p.sync(window, cx);
        });
        // What the product stands over the words reads the pane, so it is made
        // while no one holds it.
        let over = crate::host().and_then(|h| h.over_words(&pane, window, cx));
        let body = pane.update(cx, |p, cx| {
            p.stand_over(over);
            p.draw(px(sheet_w), cx)
        });
        // What the file is read in was made in this very draw, after its
        // tools were asked of it: they are drawn in the next. A PDF with a
        // password, which says nothing more until it has one, stood under a
        // bare row.
        if made(&pane, cx) != had {
            let me = cx.weak_entity();
            cx.defer(move |cx| drop(me.update(cx, |_, cx| cx.notify())));
        }
        // After the file, which says how large it is as it is drawn.
        let foot = self.render_foot(w, cx);
        let ground = pane.read(cx).desk(sheet_w, cx).unwrap_or_else(|| pane.read(cx).stands_on(cx));
        // The sheet's own corners, where the product rounds them: those its
        // tools and its foot leave it.
        let mut c = crate::page().corners;
        if bar.is_some() {
            (c.top_left, c.top_right) = Default::default();
        }
        if foot.is_some() {
            (c.bottom_left, c.bottom_right) = Default::default();
        }
        let round = |d: Div| d.rounded_tl(c.top_left).rounded_tr(c.top_right).rounded_bl(c.bottom_left).rounded_br(c.bottom_right);
        // Its line is the tools' foot, or the edge of what the product has over
        // it: with neither there is none.
        let lined = bar.is_some() || sliding || !crate::host().is_some_and(|h| h.draws_tools());
        let sheet = round(div()).relative().w(px(sheet_w)).h_full().flex_shrink_0().bg(ground).overflow_hidden().child(body);
        v_flex()
            .size_full()
            .child(match sliding {
                true => div().w_full().h(px(bar_h)).flex_shrink_0().overflow_hidden().children(bar).child(crate::widgets::next_frame()),
                false => div().w_full().flex_shrink_0().children(bar),
            })
            .child(round(h_flex()).w_full().h(px(sheet_h)).flex_shrink_0().items_stretch().when(lined, |d| d.border_t_1().border_color(theme.border)).bg(ground).children(heads).child(sheet))
            .children(foot)
            .into_any_element()
    }

    /// What stands over the whole window for the file: what git has at a
    /// mark, the menus and the cards of a document, a table and a deck. Over
    /// them nothing under them scrolls. The children of the window's root,
    /// after everything the file is drawn in.
    pub fn over(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = Vec::new();
        if let Some(pane) = self.pane.clone() {
            if pane.read(cx).peek.is_some() {
                all.push(pane.update(cx, |p, cx| p.render_peek(window, cx)).into_any_element());
            }
            pane.read(cx).name_over(&self.scrollers, cx);
            let p = pane.read(cx);
            let (word, deck, grid, reader) = (p.word.clone(), p.deck().cloned(), p.grid().cloned(), p.reader.clone());
            if let Some(word) = &word {
                all.extend(word.update(cx, |w, cx| w.over(cx)));
            }
            if let Some(deck) = &deck {
                all.extend(deck.update(cx, |d, cx| d.over(window, cx)));
            }
            if let Some(grid) = &grid {
                all.extend(grid.update(cx, |s, cx| s.over(window, cx)));
            }
            all.extend(reader.map(|r| r.read(cx).over()));
            all.extend(pane.update(cx, |p, cx| p.draw_offers(window, cx)));
        }
        all.extend(self.render_picture(window, cx));
        all.extend(self.render_export(window, cx));
        let pick = Rc::new(|this: &mut Self, what: &'static str, id: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            this.menus.close(cx);
            cx.notify();
            match what {
                "doing" => {
                    if let Some((_, what)) = id.parse::<usize>().ok().and_then(|ix| this.doing.get(ix).cloned()) {
                        this.do_it(what, window, cx);
                    }
                }
                "written" => {
                    if let Some(pane) = this.doing_for.as_ref().and_then(|p| p.upgrade()) {
                        let under = this.written_at.borrow().get("written").copied();
                        pane.update(cx, |p, cx| p.written_pick(&id, under, window, cx));
                    }
                }
                acts::FILE => this.file_pick(&id, window, cx),
                foot::ZOOM | foot::LANGUAGE => this.foot_pick(what, &id, window, cx),
                what if what.starts_with("export-") => this.pick_export(what, &id, window, cx),
                // Under a tool of the file's row.
                what => {
                    if let Some(pane) = this.doing_for.as_ref().and_then(|p| p.upgrade()) {
                        pane.update(cx, |p, cx| p.bar_pick(what, &id, window, cx));
                    }
                }
            }
        });
        let close = Rc::new(|this: &mut Self, cx: &mut Context<Self>| {
            this.menus.close(cx);
            cx.notify();
        });
        self.menus.name(&self.scrollers);
        all.extend(self.menus.render(pick, close, cx));
        all.extend(self.pane.clone().and_then(|p| p.update(cx, |p, cx| p.draw_clash(window, cx))));
        all
    }

    /// A choice of the file's own menu.
    fn do_it(&mut self, what: MenuDo, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            MenuDo::CopyImage(path) => match crate::pictures::for_clipboard(&path) {
                Some(image) => cx.write_to_clipboard(ClipboardItem::new_image(&image)),
                None => cx.emit(ViewerEvent::Bad(t("This picture could not be read.").into())),
            },
            what => {
                if let Some(what) = what.anywhere(window, cx) {
                    if let Some(pane) = self.doing_for.as_ref().and_then(|p| p.upgrade()) {
                        pane.update(cx, |p, cx| p.do_it(what, window, cx));
                    }
                }
            }
        }
    }
}

impl MenuDo {
    /// Does what needs no file, words to the clipboard and an edit where the
    /// focus is, and gives back what does.
    pub fn anywhere(self, window: &mut Window, cx: &mut App) -> Option<MenuDo> {
        use gpui_component::input::{Copy, Cut, Paste, SelectAll};
        match self {
            MenuDo::Copy(words) | MenuDo::CopyAs(_, words) => cx.write_to_clipboard(ClipboardItem::new_string(words)),
            MenuDo::Edit(what, focus) => match what {
                EditDo::Cut => focus.dispatch_action(&Cut, window, cx),
                EditDo::Copy => focus.dispatch_action(&Copy, window, cx),
                EditDo::Paste => focus.dispatch_action(&Paste, window, cx),
                EditDo::SelectAll => focus.dispatch_action(&SelectAll, window, cx),
            },
            MenuDo::Rule | MenuDo::Note(_) => {}
            what => return Some(what),
        }
        None
    }
}

impl Paneled for Viewer {
    fn panel(&mut self) -> &mut Panel {
        &mut self.heads
    }

    fn panel_room(&self) -> f32 {
        self.wide
    }

    fn panel_head(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| p.head_go(ix, window, cx));
        }
    }

    fn panel_page(&mut self, _: usize, _: &mut Window, _: &mut Context<Self>) {}
}

thread_local! {
    /// The viewer of each window, for a link pressed in what it draws.
    static VIEWERS: RefCell<Vec<(AnyWindowHandle, WeakEntity<Viewer>)>> = const { RefCell::new(Vec::new()) };
}

/// A text's pictures over the window it is in, from the one that stands at
/// `from`.
pub(crate) fn look_at(pictures: Vec<crate::lightbox::Seen>, at: usize, from: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if let Some(viewer) = of(window) {
        viewer.update(cx, |v, cx| {
            v.picture = Some(crate::lightbox::LightBox::new(pictures, at, from, window, cx));
            cx.notify();
        });
    }
}

/// A menu whose choices are another pane's than the one showing: of what is in
/// a frame.
pub(crate) fn menu(pane: Entity<Pane>, at: Point<Pixels>, items: Vec<(&'static str, MenuDo)>, window: &mut Window, cx: &mut App) {
    if let Some(viewer) = of(window) {
        viewer.update(cx, |v, cx| v.heard(pane, &PaneEvent::Menu(at, items), cx));
    }
}

fn of(window: &Window) -> Option<Entity<Viewer>> {
    let here = window.window_handle();
    VIEWERS.with(|v| v.borrow().iter().rev().filter(|(w, _)| *w == here).find_map(|(_, v)| v.upgrade()))
}

/// The keyboard to where a page's number is typed, at the window's foot: once
/// what asks for it is let go of.
pub(crate) fn ask_page(window: &mut Window, cx: &mut App) {
    if let Some(viewer) = of(window) {
        window.defer(cx, move |window, cx| viewer.update(cx, |v, cx| v.ask_page(window, cx)));
    }
}

/// A link followed from the file showing in a window. False with no file to
/// follow it from.
pub(crate) fn follow(url: &str, window: &mut Window, cx: &mut App) -> bool {
    let Some(pane) = of(window).and_then(|v| v.read(cx).pane.clone()) else { return false };
    pane.update(cx, |p, cx| p.open_link(url, window, cx));
    true
}
