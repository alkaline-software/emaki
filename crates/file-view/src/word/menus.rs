//! A Word document's menus, its pictures and its links.

use super::*;
use super::tools::Here;
use crate::ribbon::{command, row, Ribbon as _};
use crate::menu::Entry;

fn choice(id: &'static str, icon: &'static str, label: &'static str) -> Entry {
    Entry::choice(id, icon, t(label))
}

impl WordPane {
    /// Whether the caret stands in a table.
    pub(super) fn in_table(&self) -> bool {
        self.session.sel.focus.path.cell().is_some()
    }

    pub(super) fn right_press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        // A press on what is selected is about it; elsewhere the word there
        // is selected, or the caret goes there.
        if let Some((page, x, y)) = self.page_at(e.position) {
            let layout = self.session.layout();
            let on = self.lit_rects(&layout).iter().any(|(p, r)| *p == page && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h);
            if !on {
                self.session.close_typing();
                if self.place(page, x, y, false, cx) {
                    self.take_word(page, x, y);
                }
            }
        }
        // A mark's corrections stand before what else there is to do there.
        let mut list = self.page_at(e.position).and_then(|(page, x, y)| self.session.layout().hit(page, x, y, self.session.sel.focus.story)).map(|at| self.mark_here(&at)).unwrap_or_default();
        if !list.is_empty() {
            list.push(Entry::Rule);
        }
        list.extend(self.menu_here());
        self.menus.show("word", e.position, list);
        cx.notify();
    }

    /// The menu of what the caret is in.
    fn menu_here(&self) -> Vec<Entry> {
        let some = !self.session.sel.is_collapsed();
        let here = self.here();
        let tool = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(format!("tool:{id}"), icon, t(words));
        if here == Some(Here::Equation) {
            let display = self.equation_display();
            return vec![
                row("equation.display", json!({"value": !display}), if display { "icons/align-left.svg" } else { "icons/align-center.svg" }, if display { t("Change to Inline") } else { t("Change to Display") }),
                row("equation.convert", json!({"to": "professional"}), "icons/math-function.svg", t("Professional")),
                row("equation.convert", json!({"to": "linear"}), "icons/code.svg", t("Linear|equation")),
                row("equation.number", json!({}), "icons/number-123.svg", t("Equation Number")),
                Entry::Rule,
                choice("equation-gone", "icons/trash.svg", phrase("Delete Equation")),
            ];
        }
        let mut list = Vec::new();
        if some {
            list.extend([choice("cut", "icons/scissors.svg", phrase("Cut")), choice("copy", "icons/copy.svg", phrase("Copy"))]);
        }
        list.push(choice("paste", "icons/clipboard.svg", phrase("Paste")));
        if here.is_some_and(Here::drawn) {
            list.push(Entry::Rule);
            list.push(tool("word-wrap", "icons/text-wrap.svg", phrase("Wrap Text|picture")));
            list.extend([tool("word-pic-up", "icons/bring-front.svg", phrase("Bring Forward|tool")), tool("word-pic-down", "icons/send-back.svg", phrase("Send Backward|tool")), tool("word-group", "icons/group.svg", phrase("Group"))]);
            if self.sizes() {
                list.push(Entry::choice("ask:size", "icons/dimensions.svg", t("Size…")));
            }
            list.extend([
                Entry::choice("ask:alt", "icons/accessibility.svg", t("Alt Text…")),
                Entry::choice("ask:caption:Figure", "icons/text-caption.svg", t("Caption")),
                Entry::Rule,
                row("text.delete", json!({}), "icons/trash.svg", t("Delete")),
            ]);
            return list;
        }
        list.push(choice("paste-plain", "icons/clipboard-text.svg", phrase("Paste as Plain Text")));
        if self.in_toc() {
            list.push(Entry::Rule);
            if self.link_here().is_some() {
                list.push(choice("follow", "icons/arrow-right.svg", phrase("Go to Heading")));
            }
            list.extend([row("references.updateToc", json!({}), "icons/refresh.svg", t("Update Table of Contents")), row("references.removeToc", json!({}), "icons/trash.svg", t("Remove Table of Contents"))]);
        }
        if self.in_numbers() {
            list.extend([Entry::Rule, choice("para.restartNumbering", "icons/number-123.svg", phrase("Restart at 1")), choice("continue-numbers", "icons/list-numbers.svg", phrase("Continue Numbering"))]);
        }
        if here == Some(Here::Table) {
            list.push(Entry::Rule);
            list.extend([
                choice("table.insertRowAbove", "icons/row-insert-top.svg", phrase("Insert Row Above")),
                choice("table.insertRowBelow", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
                choice("table.insertColumnLeft", "icons/column-insert-left.svg", phrase("Insert Column Left")),
                choice("table.insertColumnRight", "icons/column-insert-right.svg", phrase("Insert Column Right")),
                choice("table.deleteRow", "icons/row-remove.svg", phrase("Delete Row")),
                choice("table.deleteColumn", "icons/column-remove.svg", phrase("Delete Column")),
                choice("table.merge", "icons/merge-cells.svg", phrase("Merge Cells")),
                choice("table.deleteTable", "icons/trash.svg", phrase("Delete Table")),
            ]);
        }
        if self.frame_here().is_some() {
            list.extend([
                Entry::Rule,
                Entry::choice("ask:frame-size", "icons/dimensions.svg", t("Size…")),
                Entry::choice("ask:frame-place", "icons/layout-grid.svg", t("Position…")),
                row("frame.remove", json!({}), "icons/trash.svg", t("Remove Frame")),
            ]);
        }
        list.push(Entry::Rule);
        match self.link_here().filter(|_| !self.in_toc()) {
            Some(_) => list.extend([
                choice("follow", "icons/external-link.svg", phrase("Open Link")),
                choice("link", "icons/pencil.svg", phrase("Edit Link…")),
                choice("unlink", "icons/unlink.svg", phrase("Remove Link")),
            ]),
            None => list.push(choice("link", "icons/link.svg", phrase("Link…"))),
        }
        if some {
            if self.session.sel.focus.story == wordcraft_doc::StoryRef::Body {
                list.push(Entry::choice("ask:comment", "icons/message-plus.svg", t("New Comment")));
            }
            list.push(choice("format.clear", "icons/text-clear.svg", phrase("Clear Formatting")));
        }
        list.push(choice("all", "icons/select-all.svg", phrase("Select All")));
        list
    }

    /// What a card of fields is asked for by, in a menu's row.
    fn asked_by(&self, id: &str) -> Option<ask::Asked> {
        use ask::Asked;
        let (kind, of) = id.split_once(':').unwrap_or((id, ""));
        Some(match kind {
            "source" => Asked::Source(of.parse().ok()),
            "caption" => Asked::Caption(["Table", "Equation"].into_iter().find(|l| *l == of).unwrap_or("Figure")),
            "margins" => Asked::Margins,
            "frame-size" => Asked::FrameSize,
            "frame-place" => Asked::FramePlace,
            "size" => Asked::Size,
            "alt" => Asked::Alt,
            "comment" => Asked::Comment,
            "style" => Asked::Style,
            "paragraph" => Asked::Paragraph,
            "tab" => Asked::Tab,
            "angle" => Asked::Angle,
            "cell-air" => Asked::CellAir,
            "table-alt" => Asked::TableAlt,
            "edges" => Asked::Edges,
            "watermark" => Asked::Watermark,
            "split" => Asked::Split,
            "name" => Asked::Name,
            "mail-range" => Asked::Records,
            "citation" => Asked::Citation(of.parse().unwrap_or(1)),
            "number" => Asked::Number(of.into()),
            "keep-words" => Asked::KeepWords,
            _ => return None,
        })
    }

    /// A row of a menu chosen; `what` is the control it dropped from.
    pub(super) fn menu_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.proof_act(id, cx) {
            return;
        }
        // One of the engine's commands and what it is given.
        if let Some((cmd, with)) = command(id) {
            return self.act(cmd, with, cx);
        }
        if crate::ink::chose(self, id, window, cx) {
            return;
        }
        if id == "put:picture" {
            return self.ask_picture(window, cx);
        }
        if let Some(whole) = crate::parts::screen::asked(id) {
            return crate::parts::screen::take(whole, |this: &mut Self, bytes, cx| this.put_picture(&bytes, t("Screenshot"), cx), cx);
        }
        if let Some(how) = Shown::ALL.iter().find(|s| id.strip_prefix("markup:") == Some(s.id())) {
            return self.show_changes(*how, cx);
        }
        if let Some(how) = id.strip_prefix("both:") {
            return self.ask_both(how == "combine", window, cx);
        }
        if self.kept_words_act(id, cx) || self.mail_act(what, id, window, cx) {
            return;
        }
        if let Some(by) = id.strip_prefix("line-by:") {
            return self.line_by(by, cx);
        }
        if let Some(at) = id.strip_prefix("hyphen:") {
            return self.hyphen_act(at, cx);
        }
        if let Some(pace) = id.strip_prefix("pace:").and_then(|p| p.parse().ok()) {
            return self.pace_aloud(pace, cx);
        }
        if let Some(asked) = id.strip_prefix("ask:").and_then(|id| self.asked_by(id)) {
            return self.ask(asked, Some(what), window, cx);
        }
        // A tool of a folded group drops its card from the group's button.
        if let Some(id) = id.strip_prefix("tool:") {
            return self.press_folded(what, id, window, cx);
        }
        match id {
            "cut" => self.copy(true, cx),
            "copy" => self.copy(false, cx),
            "paste" => self.paste(cx),
            "paste-plain" => self.paste_plain(cx),
            "all" => {
                self.run("select.all", json!({}), cx);
            }
            "link" => self.ask_link(window, cx),
            "unlink" => {
                self.take_link();
                self.run("insert.removeLink", json!({}), cx);
            }
            "follow" => {
                if let Some(link) = self.link_here() {
                    self.follow_link(&link, cx);
                }
            }
            "hyphens" => self.hyphen_next(None, cx),
            "table-pen" => self.take_pen(pens::Pen::Table, cx),
            "border-painter" => self.take_pen(pens::Pen::Painter, cx),
            "border-style" => self.drop_border_styles(window, cx),
            "watermark-ink" => self.drop_watermark_ink(window, cx),
            "continue-numbers" => self.continue_numbers(cx),
            "table-column" => self.take_column(cx),
            "header-gone" => self.remove_header(window, cx),
            "equation-gone" => {
                if self.run("equation.exit", json!({}), cx) {
                    self.run("text.backspace", json!({}), cx);
                }
            }
            "go-page" => self.ask_page(self.page_here.get(), window, cx),
            "zoom-in" => self.zoom_step(Some(true), cx),
            "zoom-out" => self.zoom_step(Some(false), cx),
            "fit" => self.zoom_to(Fit::Page, None, cx),
            "width" => self.zoom_to(Fit::Width, None, cx),
            "page" => self.zoom_to(Fit::Whole, None, cx),
            id if id.starts_with("zoom-") => {
                if let Ok(to) = id[5..].parse::<f32>() {
                    self.zoom_to(Fit::At(to / 100.), None, cx);
                }
            }
            id => self.act(id, json!({}), cx),
        }
    }

    /// The menu open, or going, and the card a tool dropped.
    pub fn over(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pick = Rc::new(|this: &mut Self, what: &'static str, id: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            this.menus.close(cx);
            this.menu_act(what, &id, window, cx);
        });
        let close = Rc::new(|this: &mut Self, cx: &mut Context<Self>| {
            this.menus.close(cx);
            cx.notify();
        });
        let mut out = vec![self.picker.clone().into_any_element()];
        // Over what else stands over the window (a filter's card, a comment's),
        // which is drawn after all that is not deferred.
        out.extend(self.menus.render(pick, close, cx).map(|m| deferred(m).with_priority(2).into_any_element()));
        out
    }

    /// The menu open put away. Whether there was one.
    pub fn close_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menus.open.is_some();
        if open {
            self.menus.close(cx);
            cx.notify();
        }
        open
    }

    /// What of it stands over the window, said to the window's router.
    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        if crate::ink::card(self, cx).1 {
            scrollers.over();
        }
        if self.is_over(cx) {
            scrollers.over();
        }
        self.name_things(scrollers, cx);
        if let Some(list) = self.tray.scroller() {
            scrollers.name(&list);
        }
        self.menus.name(scrollers);
        self.picker.read(cx).name(scrollers);
    }

    pub fn is_over(&self, cx: &App) -> bool {
        self.menus.open.is_some() || self.picker.read(cx).out().is_some()
    }

    /// Escape lets go of one thing. Whether there was anything.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if crate::ink::escape(self, cx) {
            return true;
        }
        // What a tool dropped goes before what is chosen under it: a card with no field in it has not the keyboard.
        if self.close_menu(cx) {
            return true;
        }
        if self.picker.read(cx).out().is_some() {
            self.picker.update(cx, |p, cx| p.close(window, cx));
            return true;
        }
        // The find's fields are in the pane, and the key is bound for all of
        // it: typed in them, it puts the find away before what it found.
        let finding = self.find.open && !self.focus.is_focused(window);
        if !finding && self.drop_gray(cx) {
            return true;
        }
        if !finding && self.let_go(cx) {
            return true;
        }
        let open = self.find.open;
        if open {
            self.find_close(window, cx);
        } else if self.alone {
            self.turn_alone(cx);
            return true;
        }
        open
    }

    pub(super) fn paste_plain(&mut self, cx: &mut Context<Self>) {
        self.paste_words(cx.read_from_clipboard().and_then(|i| i.text()), cx);
    }

    // -- pictures

    /// A picture put in at the caret.
    pub(super) fn put_picture(&mut self, bytes: &[u8], alt: &str, cx: &mut Context<Self>) {
        let data = gridcraft_engine::io::base64_encode(bytes);
        if !self.run("insert.picture", json!({"data": data, "alt": alt}), cx) {
            cx.emit(WordEvent::Said(t("This picture could not be put in.").into()));
        }
    }

    pub(super) fn ask_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = crate::ask::pictures(true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(files) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.put_files(&files, cx));
        })
        .detach();
    }

    /// Pictures let go on the document go in at the caret.
    pub fn put_files(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        let files: Vec<PathBuf> = files.iter().filter(|f| crate::pane::is_picture(f)).cloned().collect();
        let svg = cx.svg_renderer();
        // A photo of a phone takes a while to be turned the right way up (`bring.rs`).
        let ready = cx.background_executor().spawn(async move {
            files
                .iter()
                .map(|f| {
                    let bytes = std::fs::read(f).map_err(|e| e.to_string());
                    let named = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    (named, bytes.and_then(|b| crate::bring::ready(b, Some(f), &svg).ok_or_else(|| t("This picture could not be read.").to_string())))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let ready = ready.await;
            let _ = this.update(cx, |this, cx| {
                for (alt, picture) in ready {
                    match picture {
                        Ok(bytes) => this.put_picture(&bytes, &alt, cx),
                        Err(why) => cx.emit(WordEvent::Said(why)),
                    }
                }
            });
        })
        .detach();
    }

    // -- a link

    /// The address asked for over the words it is for: all of a link's own.
    pub(super) fn ask_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_link();
        self.ask(ask::Asked::Link, None, window, cx);
    }

    /// Where the caret is in the window, for what stands by it.
    pub(super) fn caret_spot(&mut self) -> Option<Bounds<Pixels>> {
        let layout = self.session.layout();
        let caret = layout.caret_on(&self.session.sel.ordered().0, self.session.page_hint)?;
        let zoom = self.zoom_on(&layout, caret.page);
        let page = *self.places.borrow().get(caret.page)?;
        Some(Bounds::new(page.origin + point(px(caret.x * zoom), px(caret.top * zoom)), size(px(1.), px(caret.height * zoom))))
    }
}
