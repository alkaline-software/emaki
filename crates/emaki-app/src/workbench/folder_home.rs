//! The page of a panel beside another app with nothing said in it yet: the
//! folder's sessions, over the composer a new one is begun in. It is the
//! panel's home, gone to by its one button, by ⌘T, and as the last tab is
//! closed, and stands where the conversation will (`render_detail`).
//! `docs/beside.md`, The home.
//!
//! What is chosen, asked and done is the sidebar's (`side_sessions`,
//! `side_session_more`, `side_session_menu`), which a panel does not draw.

use file_view::widgets::hover_layer;
use crate::look::{light, over};
use super::*;

/// A row, a session's or the line over those put away.
const ROW_H: f32 = 34.;
/// The room a row keeps at its ends, its mark's column, and the gap after.
const ROW_IN: f32 = 10.;
const MARK_W: f32 = 20.;
const ROW_GAP: f32 = 10.;
/// The room at a row's end for its day, which its buttons take the place
/// of under the pointer.
const END_W: f32 = 52.;
/// The plate with what is done to the sessions chosen, and the air over it.
const BAR_H: f32 = 44.;
const BAR_AIR: f32 = 8.;
/// The sections put away, as the sessions page counts them (`page_open`).
const ARCHIVED: usize = 1;
const TRASH: usize = 4;

impl Workbench {
    /// Whether the page showing is a panel's home: a session begun with
    /// nothing sent.
    pub(super) fn folder_home_up(&self) -> bool {
        crate::beside::on() && self.begun_showing().is_some()
    }

    /// Go to the panel's home.
    pub(super) fn folder_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.folder_home_up() {
            self.sessions_scroll.set_offset(point(px(0.), px(0.)));
        }
        if let Some(folder) = crate::beside::folder() {
            self.new_session_in(&folder.to_string_lossy(), window, cx);
        }
    }

    /// A session chosen on the home. It takes the home's tab, so going
    /// through the list leaves no empty tabs behind; one with words
    /// written in it stays, and is what the button goes back to.
    fn folder_home_open(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.side_sessions.clear();
        let empty = self.composer.read(cx).value().trim().is_empty() && self.attachments.is_empty();
        if let Some(home) = self.begun_showing().filter(|_| empty) {
            let old = key_of(&home);
            if let Some(ix) = self.tabs.iter().position(|t| *t == old) {
                if self.tabs.iter().any(|t| t == key) {
                    self.tabs.remove(ix);
                } else {
                    self.tabs[ix] = key.to_string();
                }
            }
            self.begun.retain(|d| d.session_id != home.session_id);
            self.refs.retain(|r| r.session_id != home.session_id);
            self.stashed.remove(&old);
        }
        self.open_and_focus(key, window, cx);
        self.beside_keys = true;
    }

    pub(super) fn render_folder_home(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        self.side_sess_drawn.borrow_mut().clear();
        let (gone, kept): (Vec<SessionRef>, Vec<SessionRef>) = self.refs.iter().filter(|r| !self.is_draft(&r.session_id)).cloned().partition(|r| r.archived);
        let mut list = v_flex().w_full().max_w(CONTENT_W);
        self.side_sess_drawn.borrow_mut().extend(kept.iter().map(key_of));
        let naming = |of: &[SessionRef]| of.iter().position(|r| self.rename_at == RenameAt::Side && self.renaming.as_deref() == Some(key_of(r).as_str()));
        if !kept.is_empty() {
            list = list.child(self.rows_placed("home", ROW_H, 0., kept.len(), naming(&kept), cx, |this, ix, cx| this.folder_home_row(&kept[ix], cx)));
        }
        if !kept.is_empty() && !(gone.is_empty() && self.trashed.is_empty()) {
            list = list.child(div().h(px(1.)).flex_shrink_0().mx(px(ROW_IN)).my(px(6.)).bg(theme.border));
        }
        if !gone.is_empty() {
            list = list.child(self.folder_home_fold(ARCHIVED, "icons/archive.svg", t("Archived"), gone.len(), cx));
            list = list.children(self.folder_home_held(ARCHIVED, gone.len(), cx, |this, cx| {
                this.side_sess_drawn.borrow_mut().extend(gone.iter().map(key_of));
                this.rows_placed("home-archived", ROW_H, 0., gone.len(), naming(&gone), cx, |this, ix, cx| this.folder_home_row(&gone[ix], cx))
            }));
        }
        if !self.trashed.is_empty() {
            list = list.child(self.folder_home_fold(TRASH, "icons/trash.svg", t("Trash"), self.trashed.len(), cx));
            list = list.children(self.folder_home_held(TRASH, self.trashed.len(), cx, |this, cx| this.rows_placed("home-trash", ROW_H, 0., this.trashed.len(), None, cx, |this, ix, cx| this.folder_home_trashed(&this.trashed[ix], cx))));
        }
        let scroll = &self.sessions_scroll;
        v_flex()
            .flex_1()
            .min_h_0()
            // The keyboard stays the composer's through every press here,
            // but for a name being written in a row.
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                if this.renaming.is_none() {
                    this.focus_composer(window, cx);
                    window.prevent_default();
                }
            }))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("folder-home")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .px(px(24.))
                            .pt(px(8.))
                            .pb(px(16.))
                            .items_center()
                            // A press on the room around the rows lets what is chosen go.
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.side_sessions.is_empty() {
                                    this.side_sessions.clear();
                                    cx.notify();
                                }
                            }))
                            .child(list),
                    )
                    .child(crate::look::edge_fade(scroll, theme.background, true))
                    .child(crate::look::edge_fade(scroll, theme.background, false))
                    .vertical_scrollbar(scroll),
            )
            .children(self.folder_home_bar(&kept, cx))
            .into_any_element()
    }

    /// What every row has: its box, its plate under the pointer or chosen,
    /// and the room its parts stand in.
    fn folder_home_line(&self, id: String, chosen: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        h_flex()
            .id(SharedString::from(id.clone()))
            .relative()
            .child(hover_layer(light(SharedString::from(id.clone()))))
            .w_full()
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(ROW_IN))
            .gap(px(ROW_GAP))
            .items_center()
            .child(if chosen { crate::look::row_plate(9., (false, false)).bg(theme.primary.opacity(if theme.mode.is_dark() { 0.22 } else { 0.12 })).into_any_element() } else { self.soft_plate(&id, cx) })
    }

    /// A small button at a row's end, there under the pointer.
    fn folder_home_do(&self, id: String, icon: &'static str, tip: &'static str, cx: &mut Context<Self>, on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let theme = cx.theme().clone();
        div()
            .id(SharedString::from(id.clone()))
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // On a row that lights, the ink alone (`Lights::inks`).
            .inks(light(SharedString::from(id.clone())), theme.muted_foreground, if icon == "icons/trash.svg" { theme.danger } else { theme.foreground })
            .managed_tooltip(move |window, cx| crate::workbench::tip(tip, window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                on(this, window, cx);
            }))
            .child(Icon::default().path(icon).with_size(px(15.)))
    }

    /// A row's end: what it says, and under the pointer its buttons there
    /// instead, in the same room.
    fn folder_home_end(row: SharedString, said: String, buttons: Vec<AnyElement>, theme: &gpui_component::Theme) -> Div {
        let quiet = buttons.is_empty();
        h_flex()
            .relative()
            .h(px(26.))
            .min_w(px(END_W))
            .flex_shrink_0()
            .justify_end()
            .child(div().text_size(px(12.)).text_color(theme.muted_foreground).when(!quiet, |d| d.opacity(1. - over(row.clone()))).child(said))
            .when(!quiet, |d| d.child(h_flex().absolute().right(px(-4.)).top_0().opacity(over(row)).children(buttons)))
    }

    fn folder_home_row(&self, r: &SessionRef, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let key = key_of(r);
        let many = !self.side_sessions.is_empty();
        let chosen = self.side_sessions.contains(&key);
        let dot = self.dot_of(r).map(|c| (c, self.column_color(c, cx)));
        let ink = if dot.is_some() { agent_color(r.agent, &theme) } else { theme.muted_foreground.opacity(0.75) };
        let naming = self.rename_at == RenameAt::Side && self.renaming.as_deref() == Some(key.as_str());
        // The agent's mark is also what chooses the row: a box under the
        // pointer, and on every row while any is chosen.
        let pick_key = key.clone();
        let mark = div()
            .id(SharedString::from(format!("home-pick-{key}")))
            .child(hover_layer(light(SharedString::from(format!("home-pick-{key}")))))
            .relative()
            .w(px(MARK_W))
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.side_session_more(&pick_key, ev.modifiers().shift && !this.side_sessions.is_empty(), cx);
            }))
            .when(!many, |d| d.child(div().flex().opacity(1. - over(SharedString::from(format!("home-pick-{key}")))).child(agent_glyph(r.agent, px(15.), ink, self.mark_turns(r)))))
            .child(div().absolute().inset_0().flex().items_center().justify_center().when(!many, |d| d.opacity(over(SharedString::from(format!("home-pick-{key}"))))).child(tick_box(chosen, &theme)));
        let (one, two) = (key.clone(), key.clone());
        let buttons = if many || naming || r.path.as_os_str().is_empty() {
            Vec::new()
        } else {
            let first = if r.archived {
                self.folder_home_do(format!("home-back-{key}"), "icons/undo-2.svg", t("Unarchive"), cx, move |this, window, cx| this.unarchive_sessions(vec![one.clone()], window, cx))
            } else {
                self.folder_home_do(format!("home-archive-{key}"), "icons/archive.svg", t("Archive"), cx, move |this, _, cx| this.manage_ask_of(ManageDo::Archive, vec![one.clone()], true, cx))
            };
            vec![first.into_any_element(), self.folder_home_do(format!("home-delete-{key}"), "icons/trash.svg", t("Delete"), cx, move |this, _, cx| this.manage_ask_of(ManageDo::Delete, vec![two.clone()], true, cx)).into_any_element()]
        };
        let (open_key, menu_key) = (key.clone(), key.clone());
        let name_ink = if r.archived { theme.muted_foreground } else { theme.foreground };
        self.folder_home_line(format!("home-{key}"), chosen, cx)
            .cursor_pointer()
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                let keys = ev.modifiers();
                if keys.secondary(cx) || keys.shift || !this.side_sessions.is_empty() {
                    this.side_session_more(&open_key, keys.shift, cx);
                } else {
                    this.folder_home_open(&open_key, window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.side_session_menu(&menu_key, ev.position, cx)))
            .child(mark)
            .map(|d| {
                if naming {
                    // The name is written here, in the row.
                    d.child(self.name_field("home-name", &self.rename_input, t("Session name"), |this, window, cx| this.close_rename(window, cx), cx).flex_1().text_size(px(14.)).text_color(name_ink).when(self.unnamed(r), |d| d.italic()).on_click(|_, window, cx| swallow_click(window, cx)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
                } else {
                    d.child(div().flex_1().min_w_0().truncate().text_size(px(14.)).text_color(name_ink).when(self.unnamed(r), |d| d.italic()).child(r.title.clone()))
                }
            })
            .children(self.rename_mark(r, "home", cx))
            .when_some(dot, |d, (column, color)| {
                d.child(
                    div()
                        .id(SharedString::from(format!("home-dot-{key}")))
                        .p(px(4.))
                        .mr(px(-6.))
                        .flex_shrink_0()
                        .managed_tooltip(move |window, cx| crate::workbench::tip(t(column.title()), window, cx))
                        .child(div().size(px(8.)).rounded_full().bg(color)),
                )
            })
            .child(Self::folder_home_end(SharedString::from(format!("home-{key}")), day(if r.active > 0. { r.active } else { r.mtime }), buttons, &theme))
            .into_any_element()
    }

    /// A session in the Trash: its days left, and the way back.
    fn folder_home_trashed(&self, r: &SessionRef, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let key = key_of(r);
        let days = self.trash.get(&key).map(|e| e.days_left(emaki_core::trash::now())).unwrap_or(emaki_core::trash::KEEP_DAYS as u32);
        let (back_key, menu_key) = (key.clone(), key.clone());
        let back = self.folder_home_do(format!("home-put-back-{key}"), "icons/undo-2.svg", t("Put Back"), cx, move |this, window, cx| this.manage_straight(ManageDo::PutBack, vec![back_key.clone()], window, cx));
        self.folder_home_line(format!("home-trash-{key}"), false, cx)
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.trash_menu(Some(&menu_key), ev.position, cx)))
            .child(div().w(px(MARK_W)).flex_shrink_0().flex().justify_center().child(agent_glyph(r.agent, px(15.), theme.muted_foreground.opacity(0.75), false)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).text_color(theme.muted_foreground).when(self.unnamed(r), |d| d.italic()).child(r.title.clone()))
            .child(Self::folder_home_end(SharedString::from(format!("home-trash-{key}")), crate::i18n::count(days as usize, "{n} day", "{n} days"), vec![back.into_any_element()], &theme))
            .into_any_element()
    }

    /// The line over what is put away, which opens onto it.
    fn folder_home_fold(&self, section: usize, icon: &'static str, name: &'static str, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (open, moving) = self.page_section(section, cx);
        let turned = match moving {
            Some((coming, _)) => Self::amount_of(coming, self.progress(&format!("page-section-{section}"))),
            None => open as u8 as f32,
        };
        self.folder_home_line(format!("home-fold-{section}"), false, cx)
            .cursor_pointer()
            .text_color(theme.muted_foreground)
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.page_open[section] = !this.page_open[section];
                cx.notify();
            }))
            .when(section == TRASH, |d| d.on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| this.trash_menu(None, ev.position, cx))))
            .child(div().w(px(MARK_W)).flex_shrink_0().flex().justify_center().child(Icon::default().path(icon).with_size(px(15.))))
            .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(name))
            .child(div().text_size(px(12.)).child(n.to_string()))
            .child(Icon::new(IconName::ChevronRight).with_size(px(13.)).rotate(gpui::radians(std::f32::consts::FRAC_PI_2 * turned)))
            .into_any_element()
    }

    /// What a line holds, opening and shutting under it, its foot kept in
    /// view as it opens.
    fn folder_home_held(&self, section: usize, n: usize, cx: &mut Context<Self>, rows: impl FnOnce(&Self, &mut Context<Self>) -> AnyElement) -> Option<AnyElement> {
        let (open, moving) = self.page_section(section, cx);
        if !open && moving.is_none() {
            return None;
        }
        let body = v_flex().w_full().flex_shrink_0().overflow_hidden().child(rows(self, cx));
        Some(match moving {
            Some((coming, _)) => {
                let t = Self::amount_of(coming, self.progress(&format!("page-section-{section}")));
                let h = n as f32 * ROW_H;
                let body = body.h(px(h * t)).opacity(t).child(next_frame());
                v_flex().w_full().flex_shrink_0().child(body).when(coming, |d| d.child(follow_foot(&self.sessions_scroll, h + ROW_H))).into_any_element()
            }
            None => body.into_any_element(),
        })
    }

    /// Over the composer while sessions are chosen: how many, what is done
    /// to them, and the way out.
    fn folder_home_bar(&self, kept: &[SessionRef], cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.side_sessions.len();
        let moving = self.presence("home-bar", n > 0, cx);
        if n == 0 && moving.is_none() {
            return None;
        }
        // Going, it says what it last said.
        if n > 0 {
            self.home_chosen.set(n);
        }
        let theme = cx.theme().clone();
        let said = tf("{n} selected", &[("n", &self.home_chosen.get())]);
        let every: Vec<String> = self.side_sess_drawn.borrow().clone();
        let whole = !every.is_empty() && every.iter().all(|k| self.side_sessions.contains(k));
        // Archive is for an active session: with only archived ones chosen
        // it is there, dimmed, so the plate does not move.
        let active = kept.iter().any(|r| self.side_sessions.contains(&key_of(r)));
        let busy = self.manage_busy || n == 0;
        // The buttons give up their words where those would not fit.
        let wide = |s: &str| s.chars().map(|c| if c as u32 > 0x2E7F { 13. } else { 7.2 }).sum::<f32>();
        let room = f32::from(self.conv_bounds.get().size.width) - 48. - 2. * self.seam_room();
        let worded = wide(&said) + wide(t("Archive")) + wide(t("Delete")) + 196. <= room.min(f32::from(CONTENT_W));
        let pill = |id: &'static str, icon: &'static str, word: &'static str, kind: Press, off: bool, what: ManageDo, cx: &mut Context<Self>| {
            choice_pill(id, icon, if worded { word } else { "" }, kind, off, &theme).when(!worded, |d| d.managed_tooltip(move |window, cx| crate::workbench::tip(word, window, cx))).when(!off, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.manage_ask_of(what, this.side_sessions.clone(), true, cx);
                }))
            })
        };
        let bar = h_flex()
            .w_full()
            .max_w(CONTENT_W)
            .h(px(BAR_H))
            .flex_shrink_0()
            .pl(px(ROW_IN + (MARK_W - 16.) / 2.))
            .pr(px(8.))
            .gap(px(8.))
            .items_center()
            .rounded(px(14.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .id("home-every")
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .managed_tooltip(|window, cx| crate::workbench::tip(t("Select all"), window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.side_sessions = if whole { Vec::new() } else { every.clone() };
                        cx.notify();
                    }))
                    .child(tick_box(whole, &theme))
                    .child(div().min_w_0().truncate().child(said)),
            )
            .child(pill("home-bar-archive", "icons/archive.svg", t("Archive"), Press::Quiet, busy || !active, ManageDo::Archive, cx))
            .child(pill("home-bar-delete", "icons/trash.svg", t("Delete"), Press::Danger, busy, ManageDo::Delete, cx))
            // The bar stays as it is under the pointer, so this one has a plate.
            .child(self.folder_home_do("home-bar-done".into(), "icons/close.svg", t("Done"), cx, |this, _, cx| {
                this.side_sessions.clear();
                cx.notify();
            }).rounded(px(7.)).bg(theme.foreground.opacity(0.08 * over("home-bar-done"))));
        let held = v_flex().w_full().flex_shrink_0().px(px(24.)).pt(px(BAR_AIR)).items_center().overflow_hidden();
        Some(match moving {
            Some((coming, _)) => {
                let t = Self::amount_of(coming, self.progress("home-bar"));
                held.h(px((BAR_H + BAR_AIR) * t)).opacity(t).child(bar).child(next_frame()).into_any_element()
            }
            None => held.child(bar).into_any_element(),
        })
    }
}

/// A box that is ticked or not, as the sessions page's rows have.
fn tick_box(on: bool, theme: &gpui_component::Theme) -> Div {
    div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(if on { theme.primary } else { theme.muted_foreground.opacity(0.6) })
        .when(on, |d| d.bg(theme.primary).child(Icon::new(IconName::Check).with_size(px(11.)).text_color(theme.primary_foreground)))
}
