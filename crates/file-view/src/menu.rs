//! A menu of the app's own: at a right click, or dropped down from a
//! pill. A small card at the pointer, kept inside the window, over a
//! clear sheet any click or Escape puts away. Each choice has an icon
//! before its words, choices of one kind stand together with a line
//! between the groups, and the card is as wide as its longest choice.
//!
//! It comes in over `MENU_IN`, rising a few pixels into place as it fades
//! in, and goes out over `MENU_OUT`, fading where it was: what was closed
//! is kept for that moment and drawn once more, taking no click. Both are
//! drawn off the menu's own clock (`Menu::born`, `Menus::gone`), on the
//! card itself, so a row keeps its id from coming to going. The
//! toolkit's own popover has no way out but at once, which is why this
//! is the app's.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use crate::size::Fit;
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
            MenuDo::Page("cut") => "icons/scissors.svg",
            MenuDo::Page("paste") => "icons/clipboard.svg",
            MenuDo::Page(_) => "icons/select-all.svg",
            MenuDo::Deck(what) => crate::deck::menu_icon(what),
            MenuDo::Read(crate::reader::ReadDo::Copy, _) => "icons/copy.svg",
            MenuDo::Read(crate::reader::ReadDo::SelectAll, _) => "icons/select-all.svg",
            MenuDo::Read(crate::reader::ReadDo::Two, _) => "icons/book-open.svg",
            MenuDo::Read(crate::reader::ReadDo::Turn, _) => "icons/rotate-clockwise.svg",
            MenuDo::Read(crate::reader::ReadDo::Night, _) => "icons/moon.svg",
            MenuDo::Read(crate::reader::ReadDo::Size(Fit::Page), _) => "icons/focus-2.svg",
            MenuDo::Read(crate::reader::ReadDo::Size(Fit::Width), _) => "icons/width-wide.svg",
            MenuDo::Read(crate::reader::ReadDo::Size(Fit::Whole), _) => "icons/file.svg",
            MenuDo::Read(crate::reader::ReadDo::Size(Fit::At(_)), _) => "icons/search.svg",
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
                MenuDo::Table(_, _, chosen) => Entry::Choice { id: ix.to_string().into(), icon: what.icon(), label: (*label).into(), picture: false, chosen: *chosen },
                MenuDo::Read(_, chosen) => Entry::Choice { id: ix.to_string().into(), icon: what.icon(), label: (*label).into(), picture: false, chosen: *chosen },
                _ => Entry::choice(ix.to_string(), what.icon(), *label),
            })
            .collect()
    }
}

/// Draws a person's picture at a size.
pub type Face = std::rc::Rc<dyn Fn(f32, &gpui_component::Theme) -> AnyElement>;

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
    /// The person: their picture and their name.
    Person { id: SharedString, name: SharedString, face: Face },
    /// A word the menu says, which is no choice.
    Note(SharedString),
    /// The line between two groups.
    Rule,
}

impl Entry {
    pub fn choice(id: impl Into<SharedString>, icon: &'static str, label: impl Into<SharedString>) -> Self {
        Entry::Choice { id: id.into(), icon, label: label.into(), picture: false, chosen: false }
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
    pub entries: Vec<Entry>,
    /// When it was first drawn: its coming is drawn off this, from the
    /// frame it first shows, as an animation's would be.
    pub born: std::cell::Cell<Option<Instant>>,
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
        self.open = Some(Menu { what, at, least: None, entries, born: Default::default() });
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
            m.least = Some(under.size.width);
        }
    }

    /// Put the open menu away, keeping it for its going.
    pub fn close<V: 'static>(&mut self, cx: &mut Context<V>) {
        if let Some(m) = self.open.take() {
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
            return Some(card(m, None, &self.rows, pick, close, cx));
        }
        let (m, at) = self.gone.as_ref()?;
        (at.elapsed() < MENU_OUT).then(|| card(m, Some(at.elapsed()), &self.rows, pick, close, cx))
    }
}

/// A choice: its mark, its words, and a tick on the one chosen.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn row<V: 'static>(what: &'static str, id: SharedString, mark: AnyElement, label: SharedString, chosen: bool, live: bool, pick: &std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, theme: &gpui_component::Theme, cx: &mut Context<V>) -> Stateful<Div> {
    let (pick, wash) = (pick.clone(), theme.foreground.opacity(0.07));
    h_flex()
        .id(ElementId::Name(format!("menu-{what}-{id}").into()))
        // More rows than the card has room for are scrolled to, never drawn
        // lower to fit.
        .h(px(28.))
        .flex_shrink_0()
        .px(px(10.))
        .gap(px(9.))
        .items_center()
        .rounded(px(6.))
        .text_size(px(13.))
        .text_color(theme.popover_foreground)
        .cursor_pointer()
        // In the dark appearance the palette's hover is a shade off the
        // card and cannot be seen: a wash of the ink is.
        // On a menu going too, so the row pressed goes as it was.
        .lights(format!("menu-{what}-{id}"), wash)
        .child(mark)
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(chosen, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(14.)).text_color(theme.primary)))
        .when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                pick(this, what, id.clone(), window, cx)
            }))
        })
}

#[allow(clippy::type_complexity)]
fn card<V: 'static>(m: &Menu, going: Option<Duration>, scroll: &ScrollHandle, pick: std::rc::Rc<dyn Fn(&mut V, &'static str, SharedString, &mut Window, &mut Context<V>)>, close: std::rc::Rc<dyn Fn(&mut V, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let what = m.what;
    let rows = m.entries.iter().map(|e| match e.clone() {
        Entry::Rule => div().h(px(1.)).flex_shrink_0().mx(px(8.)).my(px(4.)).bg(theme.border).into_any_element(),
        Entry::Note(words) => div().h(px(28.)).flex_shrink_0().px(px(10.)).flex().items_center().text_size(px(12.5)).text_color(theme.muted_foreground).child(words).into_any_element(),
        Entry::Choice { id, icon, label, picture, chosen } => {
            let mark = if picture {
                // A file's icon is square, a flag wide.
                let (w, h) = if icon.contains("flags/") { (17., 12.) } else { (15., 15.) };
                img(icon).w(px(w)).h(px(h)).flex_shrink_0().into_any_element()
            } else {
                Icon::default().path(icon).with_size(px(15.)).text_color(theme.muted_foreground).into_any_element()
            };
            row(what, id, mark, label, chosen, going.is_none(), &pick, &theme, cx).into_any_element()
        }
        Entry::Keyed { id, icon, label, keys } => {
            let mark = Icon::default().path(icon).with_size(px(15.)).text_color(theme.muted_foreground).into_any_element();
            row(what, id, mark, label, false, going.is_none(), &pick, &theme, cx).child(div().ml(px(18.)).child(crate::widgets::kbd_hint(&keys, &theme))).into_any_element()
        }
        Entry::Person { id, name, face } => row(what, id, face(28., &theme), name, false, going.is_none(), &pick, &theme, cx).h(px(42.)).px(px(8.)).max_w(px(280.)).into_any_element(),
        Entry::App { id, icon, label, chosen } => {
            let mark = match icon {
                Some(icon) => img(icon).size(px(18.)).flex_shrink_0().into_any_element(),
                None => Icon::default().path("icons/app-window.svg").with_size(px(15.)).text_color(theme.muted_foreground).into_any_element(),
            };
            row(what, id, mark, label, chosen, going.is_none(), &pick, &theme, cx).into_any_element()
        }
    });
    let body = v_flex()
        .min_w(m.least.unwrap_or(px(160.)).max(px(160.)))
        .p(px(5.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .shadow(float_shadow(&theme))
        .occlude()
        .child(v_flex().id("menu-rows").max_h(px(420.)).overflow_y_scroll().track_scroll(scroll).children(rows));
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
            body.opacity(t).mt(px(-4. * (1. - t))).when(moving, |d| d.child(crate::widgets::next_frame())).into_any_element()
        }
        Some(gone) => {
            let left = 1. - (gone.as_secs_f32() / MENU_OUT.as_secs_f32()).min(1.);
            body.opacity(crate::widgets::eased(left)).when(left > 0., |d| d.child(crate::widgets::next_frame())).into_any_element()
        }
    };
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
        .child(anchored().position(m.at).snap_to_window_with_margin(px(8.)).child(body))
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
