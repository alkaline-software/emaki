//! ⌘K: the search in every session (`docs/window.md`, The search). The arrows mark a result, and Return does what a click on it does.

use std::ops::Range;

use emaki_core::model::AgentId;
use emaki_core::search::{Match, SessionHits};
use file_view::widgets::hover_layer;

use super::*;
use crate::look::{light, over};

/// The most results listed.
const LISTED: usize = 40;
/// How many of a session's matches show under its name.
const MATCHES: usize = 3;

/// A match's words, and where in them what was looked for stands (`Match::snippet`).
fn snippet(m: &Match) -> (String, Vec<Range<usize>>) {
    let (mut text, mut found, mut open) = (String::new(), Vec::new(), None);
    for c in m.snippet.chars() {
        match c {
            '\x02' => open = Some(text.len()),
            '\x03' => found.extend(open.take().map(|from| from..text.len())),
            c => text.push(if c.is_whitespace() { ' ' } else { c }),
        }
    }
    (text, found)
}

/// Whose words a match is in, as the conversation has them: the person's, the agent's by its name, what it thought, a tool's.
fn whose(kind: &str, agent: &str) -> Option<String> {
    let (sub, kind) = kind.split_once(':').map_or((false, kind), |(_, kind)| (true, kind));
    let who = |who: &str| tf("{who}:", &[("who", &who)]);
    match kind {
        "tool" => Some(who(t("Tool call"))),
        "thinking" => Some(who(t("Thinking"))),
        "prompt" | "reply" if sub => Some(who(t("Subagent"))),
        "prompt" => Some(t("You:").to_string()),
        "reply" => AgentId::parse(agent).map(|a| who(a.speaker())),
        _ => None,
    }
}

/// The result ↑ or ↓ goes to: to either end and no further.
fn step(at: usize, by: isize, n: usize) -> usize {
    at.saturating_add_signed(by).min(n.saturating_sub(1))
}

impl Workbench {
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It finds in every project's sessions, and a panel beside
        // another app has one's.
        if crate::beside::on() {
            return;
        }
        self.search_open = true;
        self.search_from = window.focused(cx);
        // The words of the last search are there to be looked at again or
        // written over.
        self.search_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search_enter = false;
        let had = self.search_from.take();
        self.keys_back(had, window, cx);
        cx.notify();
    }

    /// The keyboard goes back to what had it before something came over the window: the composer mostly, which has it too where nothing is known to have. What is no longer drawn hands it on (`keep_focus`).
    pub(super) fn keys_back(&mut self, had: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Self>) {
        match had.filter(|h| *h != self.focus_handle) {
            Some(had) => window.focus(&had, cx),
            None if self.page == Page::Session && self.detail.is_some() && !self.file_over() => self.focus_composer(window, cx),
            None => window.focus(&self.focus_handle, cx),
        }
    }

    pub(super) fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_enter = false;
        let q = self.search_input.read(cx).value().to_string();
        if q.trim().is_empty() {
            self.search_task = None;
            self.search_results = None;
            cx.notify();
            return;
        }
        let hub = Arc::clone(&self.hub);
        let task = cx.background_spawn(async move { hub.search(&q) });
        self.search_task = Some(cx.spawn_in(window, async move |this, cx| {
            let mut res = task.await;
            back_home(&this, cx, |this, window, cx| {
                res.sessions.retain(|s| !this.trash.contains_key(&format!("{}:{}", s.agent, s.id)));
                res.sessions.truncate(LISTED);
                this.search_results = Some(res);
                this.search_at = 0;
                this.kept_scroll("search-results".into(), Inner::Over).0.set_offset(point(px(0.), px(0.)));
                if std::mem::take(&mut this.search_enter) {
                    this.search_go(window, cx);
                }
                cx.notify();
            });
        }));
    }

    fn search_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.search_results.as_ref().map_or(0, |r| r.sessions.len());
        self.search_at = step(self.search_at, by, n);
        self.kept_scroll("search-results".into(), Inner::Over).0.scroll_to_item(self.search_at);
        cx.notify();
    }

    /// Return: the result marked, once there is an answer to what is typed.
    pub(super) fn search_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.search_input.read(cx).value().trim().to_string();
        if typed.is_empty() {
            return;
        }
        match self.search_results.as_ref().filter(|r| r.query.trim() == typed) {
            Some(res) => {
                if let Some(s) = res.sessions.get(self.search_at).cloned() {
                    let query = res.query.clone();
                    self.search_take(&s, &query, window, cx);
                }
            }
            None => self.search_enter = true,
        }
    }

    /// A result opened: its session, at its best match, with the words in the find bar.
    fn search_take(&mut self, s: &SessionHits, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search(window, cx);
        let round = s.matches.first().map(|m| m.round.max(0) as usize);
        self.open_with_find(&format!("{}:{}", s.agent, s.id), query, round, window, cx);
    }

    fn render_result(&self, ix: usize, s: SessionHits, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let key = format!("hit-{}:{}", s.agent, s.id);
        let on = ix == self.search_at;
        let plate = crate::look::row_plate(10., (false, false));
        let (took, query) = (s.clone(), query.to_string());
        v_flex()
            .id(SharedString::from(key.clone()))
            .flex_shrink_0()
            .px(px(12.))
            .py(px(8.))
            .gap(px(3.))
            .cursor_pointer()
            .relative()
            .child(hover_layer(light(SharedString::from(key.clone()))))
            .child(if on { plate.bg(theme.foreground.opacity(0.08)) } else { plate.bg(theme.list_hover.opacity(over(SharedString::from(key)))) })
            .on_click(cx.listener(move |this, _, window, cx| this.search_take(&took, &query, window, cx)))
            .child(
                h_flex()
                    .relative()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(s.title.clone()))
                    .when(s.archived, |d| d.child(badge(t("archived"), theme.muted, theme.muted_foreground)))
                    .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(format!("{} · {}", self.label(&s.project), count(s.hits, "{n} hit", "{n} hits")))),
            )
            .children(s.matches.iter().take(MATCHES).map(|m| {
                let (text, found) = snippet(m);
                let mark = HighlightStyle { color: Some(theme.foreground), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
                h_flex()
                    .relative()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(theme.muted_foreground)
                    .children(whose(&m.kind, &s.agent).map(|who| div().flex_shrink_0().child(who)))
                    .child(div().flex_1().min_w_0().truncate().child(StyledText::new(text).with_highlights(found.into_iter().map(|r| (r, mark)))))
            }))
            .into_any_element()
    }

    pub(super) fn render_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (search_scroll, _) = self.kept_scroll("search-results".into(), Inner::Over);
        let theme = cx.theme().clone();
        let results = self.search_results.clone();
        let search_focus = self.search_input.read(cx).focus_handle(cx);
        let search_value = self.search_input.read(cx).value().to_string();
        // The scrim is a flex box and the palette its child, so the
        // palette sits in the middle of the window (an absolute panel with
        // auto margins stayed at the left edge).
        div()
            .id("search-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .flex()
            .flex_col()
            .items_center()
            .pt(px(80.))
            .on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx)))
            .child(
                v_flex()
                    .id("search-panel")
                    .occlude()
                    .key_context(SEARCH_CONTEXT)
                    .on_action(cx.listener(|this, _: &Escape, window, cx| this.close_search(window, cx)))
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    // Taken before the field, whose own ↑ and ↓ go to its
                    // start and end.
                    .capture_action(cx.listener(|this, _: &gpui_component::input::MoveUp, _, cx| {
                        this.search_step(-1, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &gpui_component::input::MoveDown, _, cx| {
                        this.search_step(1, cx);
                        cx.stop_propagation();
                    }))
                    .w(px(680.))
                    .max_w(gpui::relative(0.94))
                    // In a low window it ends above the window's foot.
                    .max_h(px(520.).min(self.view_h - px(80. + 24.)).max(px(160.)))
                    .rounded(px(18.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(
                        h_flex()
                            .px(px(16.))
                            .h(px(50.))
                            .gap(px(10.))
                            .items_center()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(Icon::new(IconName::Search).with_size(px(16.)).text_color(theme.muted_foreground))
                            // Tracks the editor's own focus handle, as the composer
                            // does, so keyboard focus set from code lands on a node
                            // the key bindings and assistive apps can see.
                            .child(
                                div()
                                    .id("search-field")
                                    .track_focus(&search_focus)
                                    .role(Role::TextInput)
                                    .aria_label(t("Search"))
                                    .aria_value(search_value)
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(14.))
                                    .child(Input::new(&self.search_input).appearance(false).bordered(false).on_secondary_click(self.input_menu(&self.search_input, false, cx))),
                            ),
                    )
                    .child(v_flex().relative().flex_1().min_h_0().pb(px(8.)).vertical_scrollbar(&search_scroll).child(v_flex().id("search-results").flex_1().min_h_0().overflow_y_scroll().track_scroll(&search_scroll).px(px(8.)).pt(px(8.)).map(|d| match results {
                        None => d,
                        Some(res) if !res.error.is_empty() => d.child(div().p(px(12.)).text_size(px(12.5)).text_color(theme.danger).child(res.error)),
                        Some(res) if res.sessions.is_empty() => d.child(div().p(px(12.)).text_size(px(12.5)).text_color(theme.muted_foreground).child(t("No matches."))),
                        Some(res) => {
                            let query = res.query.clone();
                            d.children(res.sessions.into_iter().enumerate().map(|(ix, s)| self.render_result(ix, s, &query, cx)).collect::<Vec<_>>())
                        }
                    })).child(crate::look::edge_fade(&search_scroll, theme.popover, true)).child(crate::look::edge_fade(&search_scroll, theme.popover, false))),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not all of it: `gpui::test` would stand in for the attribute.
    use super::{snippet, step};
    use emaki_core::search::Match;

    #[test]
    fn a_snippet_says_where_the_words_are() {
        let (text, found) = snippet(&Match { snippet: "…the \x02zebra\x03 and\nthe \x02斑马\x03".into(), ..Default::default() });
        assert_eq!(text, "…the zebra and the 斑马");
        assert_eq!(found.into_iter().map(|r| &text[r]).collect::<Vec<_>>(), ["zebra", "斑马"]);
    }

    #[test]
    fn the_arrows_stop_at_the_ends() {
        assert_eq!((step(0, -1, 3), step(0, 1, 3), step(2, 1, 3), step(0, 1, 0)), (0, 1, 2, 0));
    }
}
