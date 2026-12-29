//! A menu of the app's own: at a right click, or dropped down from a
//! pill. A small card at the pointer, kept inside the window, over a
//! clear sheet any click or Escape puts away. Each choice has an icon
//! before its words, choices of one kind stand together with a line
//! between the groups, and the card is as wide as its longest choice.
//!
//! It fades in over `MENU_IN` and out over `MENU_OUT`, where it stands: what was closed
//! is kept for that moment and drawn once more, taking no click. Both are
//! drawn off the menu's own clock (`Menu::born`, `Menus::gone`), on the
//! card itself, so a row keeps its id from coming to going. The
//! toolkit's own popover has no way out but at once, which is why this
//! is the app's.
//!
//! While it is open the keyboard is its own (`by_key`): the arrows, Home and
//! End go along its choices, a letter goes to the next that begins with it,
//! Return or Space takes the one lit and Escape puts it away. Nothing typed
//! reaches what is under it: Return went into the document (December 2026).

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use crate::i18n::t;
use crate::touch;
use crate::widgets::Lights as _;
use crate::widgets::{float_shadow, swallow_click, MENU_IN, MENU_OUT};

/// What a choice of a file's own menu does.
#[derive(Clone)]
pub enum MenuDo {
    /// These words to the clipboard.
    Copy(String),
    /// The same, with an icon that says what the words are.
    CopyAs(&'static str, String),
    /// A picture to the clipboard, from its file.
    CopyImage(std::path::PathBuf),
    /// Cut, copy, paste or select all in what has this focus.
    Edit(EditDo, FocusHandle),
    /// These words where the marked bytes are: a correction.
    Fix(std::ops::Range<usize>, String),
    /// Never mark this word as misspelled again.
    Learn(String),
    /// Leave these marked words alone: what marked them, by which rule, and
    /// the words.
    Ignore(file_core::check::Kind, String, String),
    /// What is done to a PDF's pages and words, and whether it is how they are now.
    Read(crate::reader::ReadDo, bool),
    /// A change to a table of the rendered editor, by its cell.
    Table(&'static str, crate::live::CellAt, bool),
    /// What is done to a line that is one thing, by its number, or to a link
    /// by its bytes (`pane/things.rs`), and whether it is so now.
    Thing(&'static str, String, bool),
    /// Something done with a file: opened, here or with its app, or shown in
    /// its folder.
    File(&'static str, std::path::PathBuf),
    /// A choice of the product's own for a file.
    Own(crate::Choice, std::path::PathBuf),
    /// An edit in the web page showing: `cut`, `paste` or `all`.
    Page(&'static str),
    /// A command of the deck showing (`deck::MENU_WORDS`).
    Deck(&'static str),
    /// Not a choice: a word the menu says.
    Note(String),
    /// Not a choice: a line between two groups.
    Rule,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditDo {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl MenuDo {
    pub fn icon(&self) -> &'static str {
        match self {
            MenuDo::Copy(_) | MenuDo::Edit(EditDo::Copy, _) => "icons/copy.svg",
            MenuDo::CopyAs(icon, _) => icon,
            MenuDo::CopyImage(_) => "icons/photo.svg",
            MenuDo::Edit(EditDo::Cut, _) => "icons/scissors.svg",
            MenuDo::Edit(EditDo::Paste, _) => "icons/clipboard.svg",
            MenuDo::Edit(EditDo::SelectAll, _) => "icons/select-all.svg",
            MenuDo::Fix(..) => "icons/check.svg",
            MenuDo::Learn(_) => "icons/plus.svg",
            MenuDo::Ignore(..) => "icons/eye-off.svg",
            MenuDo::Table(what, ..) => match *what {
                "row-above" => "icons/row-insert-top.svg",
                "row-below" => "icons/row-insert-bottom.svg",
                "col-left" => "icons/column-insert-left.svg",
                "col-right" => "icons/column-insert-right.svg",
                "row-duplicate" => "icons/copy-plus.svg",
                "row-up" => "icons/arrow-up.svg",
                "row-down" => "icons/arrow-down.svg",
                "col-move-left" => "icons/arrow-left.svg",
                "col-move-right" => "icons/arrow-right.svg",
                "row-delete" => "icons/row-remove.svg",
                "col-delete" => "icons/column-remove.svg",
                "align-left" => "icons/align-left.svg",
                "align-center" => "icons/align-center.svg",
                "align-right" => "icons/align-right.svg",
                "sort-up" => "icons/sort-ascending.svg",
                "sort-down" => "icons/sort-descending.svg",
                _ => "icons/trash.svg",
            },
            MenuDo::Thing(what, ..) => match *what {
                "view" => "icons/maximize.svg",
                "own" => "icons/picture-full.svg",
                "full" => "icons/arrow-autofit-width.svg",
                "left" => "icons/align-left.svg",
                "center" => "icons/align-center.svg",
                "right" => "icons/align-right.svg",
                "whole" => "icons/card-preview.svg",
                "large" => "icons/card-large.svg",
                "medium" => "icons/card-medium.svg",
                "small" => "icons/card-small.svg",
                "link" => "icons/link.svg",
                "open" => "icons/external-link.svg",
                _ => "icons/trash.svg",
            },
            MenuDo::File("open", _) => "icons/file.svg",
            MenuDo::File("elsewhere", _) => "icons/external-link.svg",
            MenuDo::File(..) => "icons/folder-open.svg",
            MenuDo::Own(c, _) => c.icon,
            MenuDo::Page("cut") => "icons/scissors.svg",
            MenuDo::Page("paste") => "icons/clipboard.svg",
            MenuDo::Page(_) => "icons/select-all.svg",
            MenuDo::Deck(what) => crate::deck::menu_icon(what),
            MenuDo::Read(what, _) => what.icon(),
            MenuDo::Note(_) | MenuDo::Rule => "",
        }
    }

    /// The choices of a file's menu as a menu's lines, each answered by its
    /// place among them.
    pub fn entries(items: &[(&'static str, MenuDo)]) -> Vec<Entry> {
        items
            .iter()
            .enumerate()
            .map(|(ix, (label, what))| match what {
                MenuDo::Rule => Entry::Rule,
                MenuDo::Note(words) => Entry::Note(words.clone().into()),
                MenuDo::Fix(_, with) => Entry::choice(ix.to_string(), what.icon(), crate::proof::said(with)),
                MenuDo::Table(_, _, chosen) => Entry::Choice { id: ix.to_string().into(), icon: what.icon(), label: t(label).into(), picture: false, chosen: *chosen },
                MenuDo::Thing(_, _, chosen) => Entry::Choice { id: ix.to_string().into(), icon: what.icon(), label: t(label).into(), picture: false, chosen: *chosen },
                MenuDo::Own(c, _) => Entry::choice(ix.to_string(), c.icon, c.words.clone()),
                MenuDo::Read(does, chosen) => Entry::Choice { id: ix.to_string().into(), icon: what.icon(), label: does.said().map_or_else(|| SharedString::from(t(label).to_string()), |s| s.to_string().into()), picture: false, chosen: *chosen },
                _ => Entry::choice(ix.to_string(), what.icon(), t(label)),
            })
            .collect()
    }
}

/// One line of a menu.
#[derive(Clone)]
pub enum Entry {
    /// A choice: what it is answered by, its icon, its words, and whether
    /// its icon is a picture in its own colors (a flag) rather than an
    /// icon in the ink.
    Choice { id: SharedString, icon: &'static str, label: SharedString, picture: bool, chosen: bool },
    /// An app of the machine's, with its own icon.
    App { id: SharedString, icon: Option<std::sync::Arc<RenderImage>>, label: SharedString, chosen: bool },
    /// A choice with the keys that do the same.
    Keyed { id: SharedString, icon: &'static str, label: SharedString, keys: SharedString },
    /// A word the menu says, which is no choice.
    Note(SharedString),
    /// The line between two groups.
    Rule,
}

impl Entry {
    pub fn choice(id: impl Into<SharedString>, icon: &'static str, label: impl Into<SharedString>) -> Self {
        Entry::Choice { id: id.into(), icon, label: label.into(), picture: false, chosen: false }
    }

    /// What it is answered by, for a line that is a choice.
    fn id(&self) -> Option<&SharedString> {
        match self {
            Entry::Choice { id, .. } | Entry::App { id, .. } | Entry::Keyed { id, .. } => Some(id),
            Entry::Note(_) | Entry::Rule => None,
        }
    }

    fn label(&self) -> Option<&SharedString> {
        match self {
            Entry::Choice { label, .. } | Entry::App { label, .. } | Entry::Keyed { label, .. } => Some(label),
            Entry::Note(_) | Entry::Rule => None,
        }
    }
}

#[derive(Clone)]
pub struct Menu {
    /// Which menu it is, for the view that answers its choices.
    pub what: &'static str,
    pub at: Point<Pixels>,
    /// Its least width, where it drops from a control: as wide as the
    /// control, or its rows' where they are wider.
    pub least: Option<Pixels>,
    /// That control's place, which the menu stands under, or over
    /// (`widgets::goes_up`).
    under: Option<Bounds<Pixels>>,
    /// What keeps it by that control, or by the one its point is at a corner of, wherever that goes.
    hung: Hung,
    pub entries: Vec<Entry>,
    /// How tall its lines may be together, where it shows no more than so many.
    room: Option<f32>,
    /// When it was first drawn: its coming is drawn off this, from the
    /// frame it first shows, as an animation's would be.
    pub born: std::cell::Cell<Option<Instant>>,
    /// Which of its lines the keys are on.
    lit: std::rc::Rc<std::cell::Cell<Option<usize>>>,
    /// What takes the keys, from its first draw until it is put away.
    keys: std::rc::Rc<std::cell::RefCell<Option<Subscription>>>,
}

impl Menu {
    /// What a card asked for by one of its choices stands by: the control it
    /// dropped from at the window's foot, else where it was itself.
    pub(crate) fn spot(&self) -> Bounds<Pixels> {
        self.control().filter(|under| crate::widgets::goes_up(*under, 60.)).unwrap_or(Bounds::new(self.hung.moved(self.at), Size::default()))
    }

    /// The control it dropped from, where that is now.
    fn control(&self) -> Option<Bounds<Pixels>> {
        self.under.map(|under| self.hung.bounds(under))
    }
}

/// What a key does in a menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Struck {
    /// The keys are on this line now.
    To(usize),
    Take(usize),
    Away,
    /// Nothing, and what is under the menu does not have it either.
    None,
    /// It is a shortcut of the app's: the menu goes, and the key does what it does.
    Past,
}

/// What a key does among a menu's lines, `lit` being the one it is on.
fn by_key(entries: &[Entry], lit: Option<usize>, key: &Keystroke) -> Struck {
    let m = &key.modifiers;
    if m.platform || m.control || m.function {
        return Struck::Past;
    }
    let choices: Vec<usize> = (0..entries.len()).filter(|ix| entries[*ix].id().is_some()).collect();
    let (Some(first), Some(last)) = (choices.first().copied(), choices.last().copied()) else {
        return if key.key == "escape" { Struck::Away } else { Struck::None };
    };
    match key.key.as_str() {
        "escape" => Struck::Away,
        "down" => Struck::To(choices.iter().copied().find(|ix| lit.is_none_or(|at| *ix > at)).unwrap_or(first)),
        "up" => Struck::To(choices.iter().rev().copied().find(|ix| lit.is_none_or(|at| *ix < at)).unwrap_or(last)),
        "tab" => by_key(entries, lit, &Keystroke { key: if m.shift { "up" } else { "down" }.into(), modifiers: Modifiers::default(), key_char: None }),
        "home" | "pageup" => Struck::To(first),
        "end" | "pagedown" => Struck::To(last),
        "enter" | "space" => lit.map_or(Struck::None, Struck::Take),
        _ => {
            let typed = key.key_char.as_deref().unwrap_or(&key.key).to_lowercase();
            let begins = |ix: &usize| typed.chars().count() == 1 && entries[*ix].label().is_some_and(|l| l.to_lowercase().starts_with(&typed));
            let after = choices.iter().filter(|ix| lit.is_some_and(|at| **ix > at)).chain(choices.iter()).copied().find(|ix| begins(ix));
            after.map_or(Struck::None, Struck::To)
        }
    }
}

/// A view's menu: the one open, and the one going out.
#[derive(Default)]
pub struct Menus {
    pub open: Option<Menu>,
    pub gone: Option<(Menu, Instant)>,
    /// Where its choices are scrolled to, where it has more than its room.
    rows: ScrollHandle,
}

impl Menus {
    pub fn show(&mut self, what: &'static str, at: Point<Pixels>, entries: Vec<Entry>) {
        self.open = Some(Menu { what, at, least: None, under: None, hung: Hung::default(), entries, room: None, born: Default::default(), lit: Default::default(), keys: Default::default() });
        self.rows = ScrollHandle::new();
    }

    /// Said to the window's router as it is drawn: while a menu is open
    /// nothing under it scrolls, and its choices do.
    pub fn name(&self, scrollers: &crate::scroll::Scrollers) {
        if self.open.is_some() {
            scrollers.name_over(&self.rows);
        }
    }

    /// The same, dropped from under a control that stands at `under`
    /// (`widgets::anchor`): its top left a little below the control's
    /// bottom left, as wide as the control at least. A list a control
    /// drops comes from the control, never from where the pointer pressed.
    pub fn show_under(&mut self, what: &'static str, under: Bounds<Pixels>, entries: Vec<Entry>) {
        self.show(what, point(under.origin.x, under.bottom() + px(4.)), entries);
        if let Some(m) = self.open.as_mut() {
            (m.least, m.under) = (Some(under.size.width), Some(under));
        }
    }

    /// The menu that is open shows so many of its lines at once, the one that
    /// is chosen among them.
    pub fn no_more_than(&mut self, lines: usize) {
        let Some(m) = self.open.as_mut().filter(|m| m.entries.len() > lines) else { return };
        m.room = Some(m.entries.iter().take(lines.max(1)).map(line_tall).sum());
        if let Some(ix) = m.entries.iter().position(|e| matches!(e, Entry::Choice { chosen: true, .. })) {
            self.rows.scroll_to_item(ix);
        }
    }

    /// Put the open menu away, keeping it for its going.
    pub fn close<V: 'static>(&mut self, cx: &mut Context<V>) {
        if let Some(m) = self.open.take() {
            m.keys.take();
            self.gone = Some((m, Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(MENU_OUT + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// What to draw over the view: the open menu, or the one going out.
    /// `pick` answers a choice with the menu's `what` and the choice's id.
    #[allow(clippy::type_complexity)]
    pub fn render<V: 'static>(&self, pick: std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, close: std::rc::Rc<dyn Fn(&mut V, &mut Context<V>)>, cx: &mut Context<V>) -> Option<AnyElement> {
        if let Some(m) = &self.open {
            if m.keys.borrow().is_none() {
                *m.keys.borrow_mut() = Some(take_keys(m, &self.rows, pick.clone(), close.clone(), cx));
            }
            return Some(card(m, None, &self.rows, pick, close, cx));
        }
        let (m, at) = self.gone.as_ref()?;
        (at.elapsed() < MENU_OUT).then(|| card(m, Some(at.elapsed()), &self.rows, pick, close, cx))
    }
}

/// The keys, while the menu is open: before anything under it has them.
#[allow(clippy::type_complexity)]
fn take_keys<V: 'static>(m: &Menu, rows: &ScrollHandle, pick: std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, close: std::rc::Rc<dyn Fn(&mut V, &mut Context<V>)>, cx: &mut Context<V>) -> Subscription {
    let (what, entries, lit, rows, this) = (m.what, m.entries.clone(), m.lit.clone(), rows.clone(), cx.weak_entity());
    let home = cx.active_window();
    cx.intercept_keystrokes(move |e, window, cx| {
        if home.is_some_and(|home| home != window.window_handle()) {
            return;
        }
        let struck = by_key(&entries, lit.get(), &e.keystroke);
        if struck != Struck::Past {
            cx.stop_propagation();
        }
        let _ = this.update(cx, |this, cx| {
            match struck {
                Struck::To(ix) => {
                    lit.set(Some(ix));
                    rows.scroll_to_item(ix);
                }
                Struck::Take(ix) => {
                    if let Some(id) = entries[ix].id() {
                        pick(this, what, id.clone(), window, cx);
                    }
                }
                Struck::Away | Struck::Past => close(this, cx),
                Struck::None => {}
            }
            cx.notify();
        });
    })
}

/// A row's height, its icon, its words, the room beside them and its corners;
/// and the card's.
const ROW: f32 = touch::by(28., 44.);
const MARK: f32 = touch::by(15., 18.5);
const WORDS: f32 = touch::by(13., 16.);
const BESIDE: (f32, f32) = (touch::by(10., 12.), touch::by(9., 11.));
const ROUND: (f32, f32) = (touch::by(6., 13.), touch::by(10., 18.));

/// A choice: its mark, its words, and a tick on the one chosen.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn row<V: 'static>(what: &'static str, id: SharedString, mark: AnyElement, label: SharedString, (chosen, lit): (bool, bool), live: bool, pick: &std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, theme: &gpui_component::Theme, cx: &mut Context<V>) -> Stateful<Div> {
    let (pick, wash) = (pick.clone(), theme.foreground.opacity(0.07));
    h_flex()
        .id(ElementId::Name(format!("menu-{what}-{id}").into()))
        // More rows than the card has room for are scrolled to, never drawn
        // lower to fit.
        .h(px(ROW))
        .flex_shrink_0()
        .px(px(BESIDE.0))
        .gap(px(BESIDE.1))
        .items_center()
        .rounded(px(ROUND.0))
        .children(touch::light(ROUND.0))
        .text_size(px(WORDS))
        .text_color(theme.popover_foreground)
        .cursor_pointer()
        // In the dark appearance the palette's hover is a shade off the
        // card and cannot be seen: a wash of the ink is.
        // On a menu going too, so the row pressed goes as it was.
        .lights_or(format!("menu-{what}-{id}"), lit, wash, wash)
        .child(mark)
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(chosen, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(touch::by(14., 17.))).text_color(theme.link)))
        .when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                pick(this, what, id.clone(), window, cx)
            }))
        })
}

/// How tall a line of a menu stands, with the room round it.
fn line_tall(e: &Entry) -> f32 {
    match e {
        Entry::Rule => 9.,
        _ => ROW,
    }
}

/// How much of a menu's lines shows at once: all of them, or as many as are
/// whole in `most`, for a line cut in two at the foot reads as a fault.
fn whole_lines(entries: &[Entry], most: f32) -> f32 {
    let mut down = 0.;
    for e in entries {
        if down + line_tall(e) > most {
            return down;
        }
        down += line_tall(e);
    }
    down
}

/// The same for the card: a finger has no pointer to find that there is more
/// with, and is shown half a line of it.
fn shows(entries: &[Entry], most: f32) -> f32 {
    let whole = whole_lines(entries, most);
    if touch::ON && whole < entries.iter().map(line_tall).sum() { whole_lines(entries, most - ROW / 2.) + ROW / 2. } else { whole }
}

#[allow(clippy::type_complexity)]
fn card<V: 'static>(m: &Menu, going: Option<Duration>, scroll: &ScrollHandle, pick: std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, close: std::rc::Rc<dyn Fn(&mut V, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let what = m.what;
    let rows = m.entries.iter().enumerate().map(|(ix, e)| (m.lit.get() == Some(ix), e)).map(|(lit, e)| match e.clone() {
        Entry::Rule => div().h(px(1.)).flex_shrink_0().mx(px(8.)).my(px(4.)).bg(theme.border).into_any_element(),
        Entry::Note(words) => div().h(px(ROW)).flex_shrink_0().px(px(BESIDE.0)).flex().items_center().text_size(px(touch::by(12.5, 14.))).text_color(theme.muted_foreground).child(words).into_any_element(),
        Entry::Choice { id, icon, label, picture, chosen } => {
            let mark = if picture {
                // A file's icon is square, a flag wide.
                let (w, h) = if icon.contains("flags/") { (17., 12.) } else { (MARK, MARK) };
                img(icon).w(px(w)).h(px(h)).flex_shrink_0().into_any_element()
            } else {
                Icon::default().path(icon).with_size(px(MARK)).text_color(theme.muted_foreground).into_any_element()
            };
            row(what, id, mark, label, (chosen, lit), going.is_none(), &pick, &theme, cx).into_any_element()
        }
        Entry::Keyed { id, icon, label, keys } => {
            let mark = Icon::default().path(icon).with_size(px(MARK)).text_color(theme.muted_foreground).into_any_element();
            row(what, id, mark, label, (false, lit), going.is_none(), &pick, &theme, cx).child(div().ml(px(18.)).child(crate::widgets::kbd_hint(&keys, &theme))).into_any_element()
        }
        Entry::App { id, icon, label, chosen } => {
            let mark = match icon {
                Some(icon) => img(icon).size(px(touch::by(18., 22.))).flex_shrink_0().into_any_element(),
                None => Icon::default().path("icons/app-window.svg").with_size(px(MARK)).text_color(theme.muted_foreground).into_any_element(),
            };
            row(what, id, mark, label, (chosen, lit), going.is_none(), &pick, &theme, cx).into_any_element()
        }
    });
    let tall = shows(&m.entries, crate::widgets::no_taller(m.room.unwrap_or(476.).min(476.)));
    let body = v_flex()
        .relative()
        .min_w(m.least.unwrap_or(px(160.)).max(px(160.)))
        .p(px(5.))
        .rounded(px(ROUND.1))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .shadow(float_shadow(&theme))
        .occlude()
        .children(crate::host().and_then(|h| h.covers("file-menu", 1. - going.map_or(0., |g| (g.as_secs_f32() / MENU_OUT.as_secs_f32()).min(1.)))))
        .child(v_flex().id("menu-rows").max_h(px(tall)).overflow_y_scroll().track_scroll(scroll).children(rows))
        .when(tall < m.entries.iter().map(line_tall).sum(), |d| d.child(div().absolute().inset_0().flashing_scrollbar(scroll)));
    let up = m.control().filter(|under| crate::widgets::goes_up(*under, tall + 12.));
    // Both ways drawn off the menu's own clock on the card, never in an
    // animation's box with an id, which would give every row a new id as
    // the menu came to rest or began to go (`docs/design.md`, A motion
    // keeps no id).
    let body = match going {
        None => {
            let born = m.born.get().unwrap_or_else(|| {
                let now = Instant::now();
                m.born.set(Some(now));
                now
            });
            let (t, moving) = crate::widgets::run(born, MENU_IN);
            body.opacity(t).when(moving, |d| d.child(crate::widgets::next_frame())).into_any_element()
        }
        Some(gone) => {
            let left = 1. - (gone.as_secs_f32() / MENU_OUT.as_secs_f32()).min(1.);
            body.opacity(crate::widgets::eased(left)).when(left > 0., |d| d.child(crate::widgets::next_frame())).into_any_element()
        }
    };
    let loose = close.clone();
    let sheet = div().absolute().inset_0();
    let sheet = match going {
        // A press anywhere off the card puts it away; the pointer's hover
        // beside the card is not taken (`widgets::press_off`).
        None => crate::widgets::press_off(sheet.id("menu-sheet"), cx.listener({
            let close = close.clone();
            move |this, _, _, cx| close(this, cx)
        }))
        .into_any_element(),
        Some(_) => sheet.into_any_element(),
    };
    div()
        .absolute()
        .inset_0()
        .child(sheet)
        // Kept inside the window, so the room at its right is the room at its left.
        .child(
            match up {
                Some(over) => anchored().anchor(Anchor::BottomLeft).position(point(over.left(), over.top() - px(4.))),
                None => anchored().position(touch::over_the_keys(m.hung.moved(m.at), tall + 12.)),
            }
            .hangs(&m.hung, m.under.map_or(Hook::Point(m.at), Hook::Control), crate::widgets::told(cx, move |this, _, cx| loose(this, cx)))
            .snap_to_window_with_margin(touch::margin(8.))
            .child(body),
        )
        .into_any_element()
}

/// The lines of a crate's sources that ask for a menu of the system's, for
/// its test: every right click is answered by a menu of the studio's own.
pub fn of_the_system(src: &str) -> Vec<String> {
    let (mut bad, mut folders) = (Vec::new(), vec![std::path::PathBuf::from(src)]);
    while let Some(dir) = folders.pop() {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                for (n, line) in std::fs::read_to_string(&path).unwrap_or_default().lines().enumerate() {
                    let code = line.trim_start();
                    // In two pieces, so that this list is not what it finds.
                    if !code.starts_with("//") && [concat!("Native", "Menu"), concat!("Popup", "Menu"), concat!(".context_", "menu("), concat!(".dropdown_", "menu(")].iter().any(|w| code.contains(w)) {
                        bad.push(format!("{}:{}: {code}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::{by_key, whole_lines, Entry, Keystroke, Struck};

    #[test]
    fn a_long_menu_ends_at_a_whole_line() {
        let line = || Entry::choice("a", "", "A");
        assert_eq!(whole_lines(&[line(), Entry::Rule, line()], 100.), 65.);
        assert_eq!(whole_lines(&[line(), Entry::Rule, line()], 60.), 37.);
        assert_eq!(crate::touch::no_taller(476.), 476.);
    }

    #[test]
    fn the_keys_go_along_the_choices() {
        let list = [Entry::Note("Said".into()), Entry::choice("a", "", "Apple"), Entry::Rule, Entry::choice("b", "", "Banana"), Entry::choice("c", "", "Avocado")];
        let key = |k: &str| Keystroke::parse(k).unwrap();
        let of = |lit, k: &str| by_key(&list, lit, &key(k));
        assert_eq!((of(None, "down"), of(Some(1), "down"), of(Some(4), "down")), (Struck::To(1), Struck::To(3), Struck::To(1)));
        assert_eq!((of(None, "up"), of(Some(3), "up"), of(Some(1), "up")), (Struck::To(4), Struck::To(1), Struck::To(4)));
        assert_eq!((of(None, "enter"), of(Some(3), "enter"), of(Some(3), "space")), (Struck::None, Struck::Take(3), Struck::Take(3)));
        assert_eq!((of(None, "a"), of(Some(1), "a"), of(Some(4), "a"), of(None, "x")), (Struck::To(1), Struck::To(4), Struck::To(1), Struck::None));
        assert_eq!((of(Some(3), "escape"), of(Some(3), "cmd-b")), (Struck::Away, Struck::Past));
        assert_eq!(by_key(&[Entry::Rule], None, &key("enter")), Struck::None);
    }
}
