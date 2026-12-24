//! The marks beside the editor: where the text differs from git's copy,
//! and the card one opens.

use super::*;

/// One change in the file's editor, opened from its mark in the margin:
/// the lines git has there and the lines there now, where the click
/// was, and where the lines now are in the text, to put git's back.
#[derive(Clone)]
pub(crate) struct FilePeek {
    pub(crate) old: String,
    pub(crate) new: String,
    pub(crate) bytes: std::ops::Range<usize>,
    pub(crate) at: Point<Pixels>,
    pub(crate) can_revert: bool,
}

/// The repository's index as it was when git was last asked of a file.
#[derive(Clone, PartialEq)]
pub(crate) struct GitSeen {
    file: PathBuf,
    index: Option<PathBuf>,
    stamp: Option<(Option<std::time::SystemTime>, u64)>,
}

impl Pane {
    /// What on the disk this tab's file is known by, to be told of a change
    /// to while it shows.
    pub(crate) fn watched(&self) -> Vec<PathBuf> {
        if self.untitled.is_some() {
            return Vec::new();
        }
        let index = self.git_seen.as_ref().filter(|s| s.file == self.path).and_then(|s| s.index.clone());
        std::iter::once(self.path.clone()).chain(index).collect()
    }

    /// Ask git for its copy of a file an editor holds, off the main
    /// thread: at the editor's making, and as the file is looked at again,
    /// since a commit or a staging elsewhere changes it. Git is a process to
    /// run, so it is run only where its index is not as it was at the last
    /// asking, and never for a file in no repository.
    pub(crate) fn read_base(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.editor.as_ref().is_none_or(|ed| ed.path != path) {
            return;
        }
        let was = self.git_seen.clone();
        cx.spawn(async move |this, cx| {
            let asked = path.clone();
            let got = cx.background_executor().spawn(async move {
                let index = git::index_of(&asked);
                let stamp = index.as_ref().and_then(|i| std::fs::metadata(i).ok()).map(|m| (m.modified().ok(), m.len()));
                let seen = GitSeen { file: asked, index, stamp };
                if was.as_ref() == Some(&seen) {
                    return None;
                }
                let base = seen.stamp.and_then(|_| git::base_text(&seen.file)).map(std::sync::Arc::<str>::from);
                Some((seen, base))
            });
            let Some((seen, base)) = got.await else { return };
            let _ = this.update(cx, |this, cx| {
                let moved = this.git_seen.as_ref().map(|s| &s.index) != Some(&seen.index);
                this.git_seen = Some(seen);
                if moved {
                    cx.emit(PaneEvent::Watch);
                }
                for ed in this.editor.iter_mut().filter(|ed| ed.path == path) {
                    if ed.base != base {
                        ed.base = base.clone();
                        ed.marks_due = true;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// A click on a mark in the margin: the change it stands for, the
    /// lines git has beside the lines there now, on a card at the click
    /// (`render_file_peek`). Not while the marks are behind the text:
    /// the place would be another's.
    pub(crate) fn open_peek(&mut self, id: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_ref().filter(|ed| !ed.marks_due && !ed.marks_busy) else { return };
        let (Some(hunk), Some(base)) = (ed.hunks.get(id), ed.base.as_ref()) else { return };
        let text = ed.state.read(cx).value().to_string();
        let (bytes, new) = git::lines_of(&text, &hunk.new);
        let old = git::lines_of(base, &hunk.old).1;
        self.peek = Some(FilePeek { old, new, bytes, at, can_revert: ed.saved.is_some() });
        self.peek_serial += 1;
        cx.notify();
    }

    /// Put git's lines back where the change showing is, as one step of
    /// undo, and put the card away.
    pub(crate) fn revert_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = self.peek.take() else { return };
        if let Some(ed) = self.editor.as_ref().filter(|ed| ed.saved.is_some()) {
            // Still the text the card was opened on.
            if ed.state.read(cx).value().get(peek.bytes.clone()) == Some(peek.new.as_str()) {
                ed.state.update(cx, |s, cx| {
                    s.replace_bytes(peek.bytes.clone(), &peek.old, peek.bytes.start, window, cx);
                    s.focus(window, cx);
                });
            }
        }
        cx.notify();
    }

    /// The card a mark in the margin opens, as VS Code's does in its
    /// own way: what git has there in red, what is there now in green,
    /// and Revert, which puts git's back. Over the file's pane, under
    /// the click or over it; a click off it or Escape puts it away.
    pub(crate) fn render_peek(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(peek) = self.peek.clone() else { return div().into_any_element() };
        let view = window.viewport_size();
        let pane = if self.editor_at.get().size.width > px(0.) { self.editor_at.get() } else { Bounds::new(point(px(0.), px(0.)), view) };
        let card_w = (pane.size.width - px(24.)).min(px(620.)).max(px(220.));
        let left = (pane.left() + px(12.)).min(view.width - card_w - px(8.)).max(px(8.));
        let up = peek.at.y > view.height * 0.6;
        let scroll = self.peek_scroll.clone();
        self.scrollers.name_over(&scroll);
        let (red, green) = (gpui::rgb(0xF85149), gpui::rgb(0x2EA043));
        let side = |text: &str, sign: &'static str, ink: gpui::Rgba| {
            let wash: Hsla = ink.into();
            v_flex().w_full().children(text.split_inclusive('\n').map(|line| {
                let line = line.trim_end_matches(['\n', '\r']);
                h_flex().w_full().items_start().bg(wash.opacity(0.13)).child(div().w(px(18.)).flex_shrink_0().text_center().text_color(wash).child(sign)).child(div().flex_1().min_w_0().child(if line.is_empty() { " ".to_string() } else { line.to_string() }))
            }))
        };
        let title = match (peek.old.is_empty(), peek.new.is_empty()) {
            (true, _) => t("Added, against git's copy"),
            (_, true) => t("Removed, against git's copy"),
            _ => t("Changed, against git's copy"),
        };
        let card = v_flex()
            .id(("file-peek", self.peek_serial as usize))
            .absolute()
            .left(left)
            .w(card_w)
            .map(|d| if up { d.bottom(view.height - peek.at.y + px(10.)) } else { d.top(peek.at.y + px(12.)) })
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .overflow_hidden()
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .px(px(10.))
                    .py(px(6.))
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.muted.opacity(0.4))
                    // A clip is a rectangle: the head's ground is rounded
                    // as the card is, the card's less its border.
                    .rounded_t(px(9.))
                    .child(div().flex_1().min_w_0().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(title))
                    .when(peek.can_revert, |d| {
                        d.child(crate::widgets::small_pill("file-peek-revert", "icons/undo-2.svg", t("Revert"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.revert_peek(window, cx)
                        })))
                    })
                    .child(Button::new("file-peek-close").ghost().xsmall().icon(Icon::new(IconName::Close)).on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.peek = None;
                        cx.notify();
                    }))),
            )
            // Room under the lines, as deep as the card's corner, so a
            // line's ground never stands square past its curve.
            .child(
                v_flex().relative().w_full().pb(px(9.)).child(
                    v_flex()
                        .id(("file-peek-lines", self.peek_serial as usize))
                        .w_full()
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .when(!peek.old.is_empty(), |d| d.child(side(&peek.old, "−", red)))
                        .when(!peek.new.is_empty(), |d| d.child(side(&peek.new, "+", green))),
                )
                .vertical_scrollbar(&scroll),
            )
            .with_animation(ElementId::Name(format!("file-peek-in-{}", self.peek_serial).into()), Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), move |d, t| d.opacity(t).map(|d| if up { d.mb(px(-5. * (1. - t))) } else { d.mt(px(-5. * (1. - t))) }));
        div()
            .id("file-peek-sheet")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.peek = None;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    /// The marks in the editor's margin, as VS Code has them: a green
    /// bar beside lines git does not have, a blue one beside lines that
    /// differ, a red wedge where lines were taken out. They compare
    /// what the editor holds, saved or not, with git's copy of the file
    /// (`git::line_marks`), worked out off the main thread, one working
    /// at a time, again when the text or git's copy changes.
    pub(crate) fn sync_marks(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_mut().filter(|ed| ed.marks_due && !ed.marks_busy) else { return };
        ed.marks_due = false;
        let (state, base) = (ed.state.clone(), ed.base.clone());
        let Some(base) = base else {
            state.update(cx, |s, cx| s.set_gutter_marks(Vec::new(), cx));
            return;
        };
        ed.marks_busy = true;
        let text = state.read(cx).value().to_string();
        cx.spawn(async move |this, cx| {
            let hunks = cx.background_executor().spawn(async move { git::line_hunks(&base, &text) }).await;
            let _ = this.update(cx, |this, cx| {
                let marks = git::hunk_marks(&hunks)
                    .iter()
                    .map(|(id, m)| {
                        let color: Hsla = match m.kind {
                            git::LineChange::Added => gpui::rgb(0x2EA043),
                            git::LineChange::Modified => gpui::rgb(0x0078D4),
                            git::LineChange::Deleted => gpui::rgb(0xF85149),
                        }
                        .into();
                        gpui_component::input::GutterMark { id: *id, lines: m.line..m.line + m.lines, color, gone: m.kind == git::LineChange::Deleted }
                    })
                    .collect();
                state.update(cx, |s, cx| s.set_gutter_marks(marks, cx));
                for ed in this.editor.iter_mut().filter(|ed| ed.state == state) {
                    ed.marks_busy = false;
                    ed.hunks = hunks.clone();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
