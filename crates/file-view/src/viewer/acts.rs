//! What is done to the file as a whole: it is saved and undone, looked
//! through, and turned from as it reads to as it is written. By default these
//! stand at the ends of the tools' row (`viewer/tools.rs`). A product with a
//! head of its own over the file asks here which of them the file has and
//! draws each where it wants it (`Acts::Apart`).

use super::*;
use crate::office_ui::{by_rows, strip_button, Lit};
use crate::pane::shows_two_ways;
use crate::ribbon::{self, Ribbon as _};
use crate::sheet::SheetPane;
use crate::widgets::{chosen, hover_layer, lit, mix, next_frame, turned};

/// Which of them the file showing has, and which would do something now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActsHere {
    /// It is written in, so it is saved and undone.
    pub writes: bool,
    pub dirty: bool,
    pub undo: bool,
    pub redo: bool,
    /// It is seen two ways: whether as it is written.
    pub raw: Option<bool>,
    pub finds: bool,
    pub finding: bool,
    /// It can be made into another file, and printed.
    pub exports: bool,
}

/// What the file showing is written in.
pub(super) enum Written {
    Word(crate::written::Office<crate::word::WordPane>),
    Deck(crate::written::Office<crate::deck::DeckPane>),
    Sheet(crate::written::Office<SheetPane>),
    Text(Entity<Pane>),
}

/// The same asked of each, whatever it is.
/// The menu of what the row's left end folds away.
pub(super) const FILE_REST: &str = "tool-file-rest";

macro_rules! of {
    ($what:expr, $v:ident => $does:expr) => {
        match $what {
            Written::Word($v) => $does,
            Written::Deck($v) => $does,
            Written::Sheet($v) => $does,
            Written::Text($v) => $does,
        }
    };
}

impl Viewer {
    /// None for a file that is only read.
    pub(super) fn written(&self, cx: &App) -> Option<Written> {
        let pane = self.pane.as_ref()?;
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            return Some(Written::Word(word));
        }
        if let Some(deck) = p.deck() {
            return Some(Written::Deck(deck.clone()));
        }
        if let Some(grid) = p.grid() {
            return Some(Written::Sheet(grid.clone()));
        }
        p.bar_writes().then(|| Written::Text(pane.clone()))
    }

    pub(super) fn is_dirty(&self, cx: &App) -> bool {
        match self.written(cx) {
            Some(Written::Word(v)) => v.read(cx).dirty(),
            Some(Written::Deck(v)) => v.read(cx).dirty(),
            Some(Written::Sheet(v)) => v.read(cx).dirty(cx),
            Some(Written::Text(v)) => v.read(cx).bar_dirty(),
            None => false,
        }
    }

    /// Asked after the file is drawn. One still being read has what the last
    /// had, so nothing in the head goes and comes back between two files.
    pub fn acts(&mut self, cx: &mut Context<Self>) -> ActsHere {
        let Some(pane) = self.pane.clone() else {
            self.acts_were = ActsHere::default();
            return self.acts_were;
        };
        if pane.read(cx).view.as_ref().is_none_or(|v| matches!(v.body, FileBody::Reading)) {
            return ActsHere { dirty: false, undo: false, redo: false, finding: false, ..self.acts_were };
        }
        // Its row does this, for a file that has one.
        if !self.has_row(cx) {
            pane.update(cx, |p, cx| p.bar_sync(cx));
        }
        let written = self.written(cx);
        let live: Vec<bool> = written.as_ref().map_or_else(Vec::new, |w| of!(w, v => v.read(cx).history().tools.iter().map(|t| t.live).collect()));
        let p = pane.read(cx);
        self.acts_were = ActsHere {
            writes: written.is_some(),
            dirty: self.is_dirty(cx),
            undo: live.first() == Some(&true),
            redo: live.get(1) == Some(&true),
            raw: p.view.as_ref().filter(|v| shows_two_ways(v)).map(|_| p.raw),
            finds: p.finds(),
            finding: p.finding(cx),
            exports: self.exports(cx),
        };
        self.acts_were
    }

    /// Undone, or done again.
    pub fn undo(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(written) = self.written(cx) else { return };
        of!(written, v => v.update(cx, |v, cx| {
            if let Some(tool) = v.history().tools.get(usize::from(again)).map(|t| t.id) {
                v.press_tool(tool, window, cx);
            }
        }));
        cx.notify();
    }

    /// What is in the file written to it, pale while there is nothing new.
    pub fn save_button(&self, dirty: bool, cx: &mut Context<Self>) -> AnyElement {
        strip_button("tool-save", "icons/device-floppy.svg", format!("{} (⌘S)", t("Save")), Lit::Off, dirty, cx.theme())
            .when(dirty, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.save(window, cx);
                }))
            })
            .into_any_element()
    }

    /// The file made into another: a press puts its sheet out.
    pub fn export_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let live = self.exports(cx);
        strip_button("tool-export", "icons/file-export.svg", crate::shortcuts::keyed(t("Export"), "export"), if self.export.is_some() { Lit::On } else { Lit::Off }, live, cx.theme())
            .when(live, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.export(window, cx);
                }))
            })
            .into_any_element()
    }

    /// Undo and redo, side by side.
    pub fn undo_buttons(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(of!(self.written(cx)?, v => v.update(cx, |v, cx| ribbon::history(v, cx))))
    }

    /// What a file is saved, exported, undone and done again with, at the
    /// row's left end, and how wide that is. `folded`, the last two of them are
    /// in a menu after the undo: a narrow row is for what the file is worked
    /// on with, and these have their keys.
    pub(super) fn file_ends(&self, dirty: bool, folded: bool, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let step = crate::office_ui::step();
        let folds = crate::widgets::chosen(&format!("{FILE_REST}:folded"), folded);
        let (save, export) = (self.save_button(dirty, cx), self.export_button(cx));
        let Some((undo, redo)) = self.written(cx).map(|on| of!(on, v => v.update(cx, |v, cx| ribbon::undo_and_redo(v, cx)))) else { return (export, step) };
        let part = |all: f32, there: f32, d: AnyElement| (there > 0.02).then(|| if there >= 1. { d } else { div().flex_shrink_0().w(px((all * there - 2.).max(0.))).overflow_hidden().opacity(there).child(d).into_any_element() });
        let rows = self.file_rows(cx);
        let live = !rows.is_empty();
        let theme = cx.theme().clone();
        let rest = crate::office_ui::kinds_button(FILE_REST, t("More"), live, &self.ends_at, &theme).when(live, |d| {
            d.on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                let under = this.ends_at.borrow().get(FILE_REST).copied();
                if let Some(under) = under {
                    this.menus.show_under(FILE_REST, under, this.file_rows(cx));
                    cx.notify();
                }
            }))
        });
        let rest_w = crate::office_ui::kinds_w();
        let row = h_flex()
            .gap(px(2.))
            .child(save)
            .children(part(step, 1. - folds, export))
            .child(h_flex().child(undo).children(part(rest_w + 2., folds, rest.into_any_element())))
            .children(part(step, 1. - folds, redo))
            .when(folds > 0. && folds < 1., |d| d.child(crate::widgets::next_frame()));
        (row.into_any_element(), step * (2. + 2. * (1. - folds)) + rest_w * folds)
    }

    /// The two of them that fold away, those that can be done now.
    fn file_rows(&self, cx: &App) -> Vec<crate::menu::Entry> {
        use crate::menu::Entry;
        let redo = self.written(cx).and_then(|on| of!(on, v => v.read(cx).history().tools.get(1).filter(|tool| tool.live).map(|tool| ribbon::plain(tool.words))));
        let mut rows = Vec::new();
        rows.extend(redo.map(|words| Entry::choice("redo", "icons/arrow-forward-up.svg", words)));
        rows.extend(self.exports(cx).then(|| Entry::choice("export", "icons/file-export.svg", t("Export"))));
        rows
    }

    pub(super) fn file_rest(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "export" => self.export(window, cx),
            _ => {
                let Some(on) = self.written(cx) else { return };
                of!(on, v => v.update(cx, |v, cx| {
                    let id = v.history().tools.get(1).map(|tool| tool.id);
                    if let Some(id) = id {
                        v.press_tool(id, window, cx);
                    }
                }))
            }
        }
    }

    /// The find's, lit while its card is out: a press puts it out and away.
    pub fn find_button(&self, finding: bool, cx: &mut Context<Self>) -> AnyElement {
        strip_button("tool-find-here", "icons/search.svg", format!("{} (⌘F)", t("Find")), if finding { Lit::On } else { Lit::Off }, true, cx.theme())
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                if let Some(pane) = &this.pane {
                    pane.update(cx, |p, cx| p.find_turn(false, window, cx));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The two ways the file is seen, for one that has them.
    pub fn ways_switch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane.clone()?;
        let raw = {
            let p = pane.read(cx);
            p.view.as_ref().filter(|v| shows_two_ways(v))?;
            p.raw
        };
        let me = cx.weak_entity();
        // Each file's own: another file's shown slides nothing.
        Some(ways(&format!("{}", pane.entity_id()), raw, move |_, cx| drop(me.update(cx, |this, cx| this.toggle_raw(cx))), cx))
    }
}

fn eye() -> (f32, f32, f32) {
    (26., by_rows(22., 20.), by_rows(3., 2.))
}

/// How wide the switch between the two ways stands.
pub fn ways_w() -> f32 {
    let (w, _, pad) = eye();
    (w + pad) * 2.
}

/// As it reads, or as it is written: an eye and a page of code, the one
/// showing on a plate that slides between them. For a file seen both ways, and
/// for one of the product's own that is. `turn` is told of a press on the other.
pub fn ways(key: &str, raw: bool, turn: impl Fn(&mut Window, &mut App) + Clone + 'static, cx: &App) -> AnyElement {
    let theme = cx.theme().clone();
    let at = chosen(&format!("ways-{key}"), raw);
    let (w, h, pad) = eye();
    let (track, plate) = if theme.mode.is_dark() { (theme.tab_bar_segmented, theme.secondary_active) } else { (theme.muted, theme.popover) };
    let segment = |id: &'static str, icon: &'static str, words: &'static str, to_raw: bool| {
        let (words, turn) = (crate::shortcuts::keyed(words, "raw"), turn.clone());
        // The one come to moves; the one left does not.
        let here = raw == to_raw;
        let turning = turned(id, icon, here);
        let icon = if here { turning } else { icon.into() };
        div()
            .id(id)
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .text_color(mix(theme.muted_foreground, theme.foreground, lit(id).max(if to_raw { at } else { 1. - at })))
            .cursor_pointer()
            .child(hover_layer(id))
            .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
            .on_click(move |_, window, cx| {
                swallow_click(window, cx);
                if !here {
                    turn(window, cx);
                }
            })
            .child(Icon::default().path(icon).with_size(px(by_rows(14.5, 14.))))
    };
    h_flex()
        .id("ways")
        .relative()
        .flex_shrink_0()
        .p(px(pad))
        .rounded(px(8.))
        .bg(track)
        .child(div().absolute().top(px(pad)).left(px(pad + w * at)).w(px(w)).h(px(h)).rounded(px(8. - pad)).bg(plate).shadow_sm())
        .child(segment("way-read", "icons/eye.svg", t("Rendered"), false))
        .child(segment("way-raw", "icons/file-code.svg", t("Raw"), true))
        .when(at > 0. && at < 1., |d| d.child(next_frame()))
        .into_any_element()
}
