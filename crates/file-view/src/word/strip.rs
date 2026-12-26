//! What stands at the right end of a Word document's row of names, the
//! find, the place and the zoom, and the cards its tools drop, which are
//! the strips' own (`office_ui.rs`). The tools are said in `tools.rs` and
//! drawn by `ribbon.rs`.

use wordcraft_doc::props::LineSpacing;
use wordcraft_doc::{Block, StoryRef};
use wordcraft_engine::cmd::format;

use super::*;
use crate::office_ui::{divider, page_box, strip_button, view_one, view_row, view_rows, view_w, zoom_parts, Card, Colors, Entry, List, Lit, Row, Swatch, step, words_size};
use crate::widgets::swallow_click;

const SIZES: [f64; 18] = [8., 9., 10., 10.5, 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 60., 72.];

/// Word's highlighters, by the names the engine knows them by.
const MARKERS: [(&str, u32); 10] = [("yellow", 0xFFFF00), ("brightGreen", 0x00FF00), ("turquoise", 0x00FFFF), ("pink", 0xFF00FF), ("red", 0xFF0000), ("gray25", 0xC0C0C0), ("darkYellow", 0x808000), ("green", 0x008000), ("teal", 0x008080), ("violet", 0x800080)];

const SPACINGS: [f32; 7] = [1., 1.15, 1.25, 1.5, 1.75, 2., 3.];

pub(super) fn neat(v: f64) -> String {
    if v.fract() == 0. { format!("{v:.0}") } else { format!("{v}") }
}

/// Office's palette, each color from light to dark.
pub(super) fn office_palette() -> Vec<Vec<Swatch>> {
    [0x4472C4, 0xED7D31, 0xFFC000, 0x70AD47, 0x5B9BD5, 0x7030A0, 0xE64980, 0x808080u32]
        .into_iter()
        .map(|c| {
            let base: Hsla = rgb(c).into();
            [0.88, 0.72, 0.0, 0.36, 0.22]
                .into_iter()
                .map(|l| {
                    let mut c = base;
                    if l > 0. {
                        c.l = l;
                    }
                    let x = Rgba::from(c);
                    Swatch { key: format!("#{:02X}{:02X}{:02X}", (x.r * 255.).round() as u8, (x.g * 255.).round() as u8, (x.b * 255.).round() as u8).into(), color: c }
                })
                .collect()
        })
        .collect()
}

/// The paragraph styles a document offers: those it says are for choosing,
/// or in one that says so of none, all it shows.
fn offered(styles: &wordcraft_doc::styles::StyleSheet) -> Vec<&wordcraft_doc::styles::Style> {
    let lines = |st: &&wordcraft_doc::styles::Style| matches!(st.kind, wordcraft_doc::styles::StyleKind::Paragraph);
    let said: Vec<_> = styles.gallery().into_iter().filter(lines).collect();
    if said.is_empty() { styles.styles.iter().filter(lines).filter(|st| !st.hidden).collect() } else { said }
}

impl WordPane {
    pub(super) fn drop(&mut self, what: &'static str, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        swallow_click(window, cx);
        let Some(under) = self.anchors.borrow().get(what).copied() else { return };
        window.focus(&self.focus, cx);
        self.picker.update(cx, |p, cx| p.open(what, under, card, window, cx));
    }

    fn state(&self, key: &str) -> Option<SharedString> {
        match format::state(&self.session).get(key)? {
            Value::String(s) => Some(s.clone().into()),
            Value::Number(n) => n.as_f64().map(|n| neat(n).into()),
            _ => None,
        }
    }

    pub(super) fn drop_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = offered(&self.session.doc.styles).into_iter().map(|st| Row::new(st.id.clone(), st.name.clone())).collect();
        let chosen = self.state("style");
        self.drop("word-style", Card::List(List { rows, chosen, width: 210., entry: Entry::None }), window, cx);
    }

    /// The document's own faces, then every one this machine has.
    pub(super) fn drop_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut seen = std::collections::HashSet::new();
        let now = self.state("font");
        let mut names: Vec<String> = now.iter().map(|n| n.to_string()).collect();
        names.extend(["Calibri", "Cambria"].map(String::from));
        let mut all = wordcraft_fonts::FontDb::global().families();
        all.extend(crate::office_faces::families());
        all.retain(|f| !f.starts_with('.'));
        all.sort_by_key(|f| f.to_lowercase());
        names.extend(all);
        names.retain(|n| seen.insert(n.to_lowercase()));
        let rows = names.into_iter().map(|n| Row { key: n.clone().into(), face: crate::office_faces::family(&n.clone().into(), window), words: n.into() }).collect();
        self.drop("word-font", Card::List(List { rows, chosen: now, width: 250., entry: Entry::Filter }), window, cx);
    }

    pub(super) fn drop_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = SIZES.iter().map(|s| Row::new(neat(*s), neat(*s))).collect();
        let chosen = self.state("size");
        self.drop("word-size", Card::List(List { rows, chosen, width: 76., entry: Entry::Value }), window, cx);
    }

    pub(super) fn drop_colors(&mut self, marker: bool, window: &mut Window, cx: &mut Context<Self>) {
        let key = |c: &str| SharedString::from(format!("#{}", c.trim_start_matches('#').to_uppercase()));
        let card = if marker {
            let standard = MARKERS.iter().map(|(name, c)| Swatch { key: (*name).into(), color: rgb(*c).into() }).collect();
            Colors { theme: Vec::new(), standard, none: Some(Row::new("none", t("No Color"))), chosen: None, more: Vec::new() }
        } else {
            Colors { theme: office_palette(), standard: Colors::standard(), none: Some(Row::new("auto", t("Automatic"))), chosen: self.state("color").map(|c| key(&c)), more: Vec::new() }
        };
        self.drop(if marker { "word-marker" } else { "word-ink" }, Card::Colors(card), window, cx);
    }

    pub(super) fn drop_spacing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.session.doc.para_at(&self.session.sel.focus).map(|p| self.session.doc.styles.resolve_para(&p.props).line_spacing);
        let chosen = match now {
            Some(LineSpacing::Multiple(v)) => Some(SharedString::from(neat((v as f64 * 100.).round() / 100.))),
            _ => None,
        };
        let mut rows: Vec<Row> = SPACINGS.iter().map(|s| Row::new(neat((*s as f64 * 100.).round() / 100.), neat((*s as f64 * 100.).round() / 100.))).collect();
        rows.push(Row::new("before", t("Add Space Before Paragraph")));
        rows.push(Row::new("after", t("Add Space After Paragraph")));
        rows.push(Row::new("tight", t("Remove Space Before and After")));
        self.drop("word-spacing", Card::List(List { rows, chosen, width: 220., entry: Entry::None }), window, cx);
    }

    /// What was chosen in a card.
    pub(super) fn chose(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some((id, with)) = self.chose_more(what, key, window, cx) {
            return self.act(id, with, cx);
        }
        let hex = || json!(key.strip_prefix('#'));
        let (id, with) = match what {
            "word-paper-ink" => ("design.pageColor", json!({ "color": hex() })),
            "word-shade" => ("table.shading", json!({ "color": hex() })),
            "word-table-style" => ("table.style", json!({ "style": key })),
            "word-cite-style" => ("references.citationStyle", json!({ "style": key })),
            "word-symbol" => ("text.insert", json!({ "text": key })),
            "word-eq-symbol" => ("equation.insertSymbol", json!({ "char": key })),
            "word-eq-ready" => ("equation.insertStructure", json!({ "linear": key })),
            what if what.starts_with("word-eq-") => ("equation.insertStructure", json!({ "id": key })),
            "word-cross" if key.starts_with("bookmark:") => ("insert.crossReference", json!({"to": "bookmark", "target": &key[9..]})),
            "word-cross" => {
                let Some((kind, ix)) = key.split_once(':').and_then(|(k, i)| Some((k, i.parse::<usize>().ok()?))) else { return };
                let Some((_, target)) = self.marks().1.get(ix).cloned() else { return };
                ("insert.crossReference", json!({"to": kind, "target": target, "show": if kind == "heading" { "text" } else { "number" }}))
            }
            "word-style" => ("para.style", json!({ "style": key })),
            "word-font" => {
                crate::office_faces::bring([key], crate::office_faces::For::Word);
                ("format.font", json!({ "name": key }))
            }
            "word-size" => match key.trim().replace(',', ".").parse::<f64>() {
                Ok(size) => ("format.size", json!({"size": size.clamp(1., 1638.)})),
                Err(_) => return,
            },
            "word-ink" => ("format.color", json!({"color": key.trim_start_matches('#')})),
            "word-marker" if key.starts_with('#') => return,
            "word-marker" => ("format.highlight", json!({ "color": key })),
            "word-spacing" => match key {
                "before" => ("para.spacing", json!({"before": 12})),
                "after" => ("para.spacing", json!({"after": 12})),
                "tight" => ("para.spacing", json!({"before": 0, "after": 0})),
                v => ("para.lineSpacing", json!({"value": v.parse::<f64>().unwrap_or(1.)})),
            },
            "word-table" => {
                let Some((rows, cols)) = key.split_once(',').and_then(|(r, c)| Some((r.parse::<u32>().ok()?, c.parse::<u32>().ok()?))) else { return };
                ("insert.table", json!({"rows": rows, "cols": cols}))
            }
            _ => return,
        };
        self.run(id, with, cx);
    }

    /// Paper's colors: light ones, since words are read on it.
    pub(super) fn drop_paper_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.session.doc.settings.page_color.map(|c| format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2).into());
        self.drop("word-paper-ink", Card::Colors(Colors { theme: office_palette(), standard: Vec::new(), none: Some(Row::new("none", t("No Color"))), chosen: now, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_shading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cell = self.session.sel.focus.path.cell().and_then(|(_, r, c)| self.table_here()?.rows.get(r)?.cells.get(c));
        let chosen = cell.and_then(|c| c.props.shading).map(|c| format!("#{}", c.hex()).into());
        self.drop("word-shade", Card::Colors(Colors { theme: office_palette(), standard: Colors::standard(), none: Some(Row::new("none", t("No Color"))), chosen, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_table_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.session.doc.styles.styles.iter().filter(|s| s.kind == wordcraft_doc::styles::StyleKind::Table && !s.hidden).map(|s| Row::new(s.id.clone(), s.name.clone())).collect();
        let chosen = self.table_here().and_then(|t| t.props.style.clone()).map(Into::into);
        self.drop("word-table-style", Card::List(List { rows, chosen, width: 250., entry: Entry::Filter }), window, cx);
    }

    pub(super) fn drop_cite_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = wordcraft_engine::cmd::citations::STYLES.iter().map(|s| Row::new(s.name, s.name)).collect();
        let chosen = Some(self.session.bib_style.clone().into());
        self.drop("word-cite-style", Card::List(List { rows, chosen, width: 230., entry: Entry::None }), window, cx);
    }

    /// What can be pointed at: the headings, what has a caption, and the
    /// bookmarks.
    pub(super) fn drop_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows: Vec<Row> = self.marks().1.iter().enumerate().map(|(ix, (kind, words))| Row::new(format!("{kind}:{ix}"), words.clone())).collect();
        // Those a program puts there for itself begin with a line.
        rows.extend(self.session.doc.bookmarks().into_iter().filter(|(name, _)| !name.starts_with('_')).map(|(name, _)| Row::new(format!("bookmark:{name}"), name)));
        self.drop("word-cross", Card::List(List { rows, chosen: None, width: 300., entry: Entry::Filter }), window, cx);
    }

    /// The words there are, which page of how many, and how large: at the
    /// strip's right end, as every pane has its place and its zoom. Short
    /// of room the count of words is left out, and then the rest is one
    /// control (`office_ui::Zoom`).
    pub fn view_strip(&mut self, counted: bool, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let layout = self.session.layout();
        let zoom = self.scale(&layout).usual;
        let all = layout.pages.len();
        self.pages_n.set(all);
        let here = self.page_here.get().clamp(1, all.max(1));
        let inside = |here_too: bool| match &self.page_field {
            Some(field) if here_too => gpui_component::input::Input::new(field).appearance(false).bordered(false).px(px(0.)).with_size(gpui_component::Size::Size(px(words_size() / 0.875))).into_any_element(),
            _ => div().child(here.to_string()).into_any_element(),
        };
        let page = page_box("word-page", inside(share >= 0.), all, true, crate::shortcuts::keyed(t("Go to Page"), "pdf-go").into(), cx)
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation()
            })
            // Asked for no more, the keyboard is the document's again.
            .on_action(cx.listener(|this, _: &gpui_component::input::Escape, window, cx| {
                this.page_field = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.page_field.is_none() {
                    swallow_click(window, cx);
                    this.ask_page(here, window, cx);
                }
            }));
        let [out, how, closer] = zoom_parts(["word-zoom-out", "word-zoom", "word-zoom-in"], (self.fit, zoom / FULL, phrase("Whole Page")), true, &self.anchors, cx);
        let mut before = Vec::new();
        if counted {
            before.push(div().flex_shrink_0().pr(px(10.)).text_size(px(words_size())).text_color(theme.muted_foreground).child(self.words_said()).into_any_element());
        }
        before.extend((!crate::host::acts_apart()).then(|| {
            strip_button("word-find-tool", "icons/search.svg", t("Find (⌘F)"), if self.find.open { Lit::On } else { Lit::Off }, true, &theme)
                .on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.find_turn(false, window, cx)
                }))
                .into_any_element()
        }));
        let one = view_one("word-view", Some((inside(share < 0.), all)), self.fit.words(zoom / FULL, phrase("Whole Page")), true, &self.anchors, cx)
            .on_action(cx.listener(|this, _: &gpui_component::input::Escape, window, cx| {
                this.page_field = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                if this.page_field.is_none() {
                    this.drop_view("word-view", view_rows(Some(phrase("Go to Page"))), cx);
                }
            }));
        let mut parts = vec![page.into_any_element(), divider(&theme).into_any_element()];
        parts.extend([
            out.on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.zoom_step(Some(false), cx);
            }))
            .into_any_element(),
            how.on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.drop_view("word-zoom", Vec::new(), cx);
            }))
            .into_any_element(),
            closer
                .on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.zoom_step(Some(true), cx);
                }))
                .into_any_element(),
        ]);
        let wide = view_w(Some(all), share, cx);
        h_flex().flex_shrink_0().gap(px(2.)).children(before).child(view_row(parts, Some(one.into_any_element()), wide, share)).into_any_element()
    }

    /// The sizes there are, under the control that says which it is, after
    /// what else that one stands for.
    fn drop_view(&mut self, at: &'static str, mut list: Vec<crate::menu::Entry>, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(at).copied() else { return };
        let on = |z: Fit| self.fit == z;
        list.extend([
            crate::menu::Entry::Choice { id: "fit".into(), icon: "icons/focus-2.svg", label: t("Fit Page").into(), picture: false, chosen: on(Fit::Page) },
            crate::menu::Entry::Choice { id: "width".into(), icon: "icons/width-wide.svg", label: t("Fit Width").into(), picture: false, chosen: on(Fit::Width) },
            crate::menu::Entry::Choice { id: "page".into(), icon: "icons/file.svg", label: t("Whole Page").into(), picture: false, chosen: on(Fit::Whole) },
            crate::menu::Entry::Rule,
        ]);
        list.extend([50, 75, 100, 125, 150, 200].map(|z| crate::menu::Entry::Choice { id: format!("zoom-{z}").into(), icon: "icons/search.svg", label: format!("{z}%").into(), picture: false, chosen: on(Fit::At(z as f32 / 100.)) }));
        self.menus.show_under("word", under, list);
        cx.notify();
    }

    /// How many words there are, or are chosen of them.
    pub fn words_said(&self) -> String {
        let rev = self.session.rev();
        let total = self.words.get().filter(|(at, _)| *at == rev).map_or_else(|| self.tally.borrow_mut().count(&self.session), |(_, n)| n);
        self.words.set(Some((rev, total)));
        if !self.session.sel.is_collapsed() {
            let chosen = wordcraft_doc::Document::from_text(&self.session.selected_text()).word_count();
            tf("{n} of {all} words", &[("n", &crate::i18n::thousands(chosen)), ("all", &crate::i18n::thousands(total))])
        } else {
            tf(if total == 1 { phrase("{n} word") } else { phrase("{n} words") }, &[("n", &crate::i18n::thousands(total))])
        }
    }

    /// How wide the strip's right end stands, with the words counted or not.
    pub fn view_wide(&self, counted: bool, share: f32, cx: &App) -> f32 {
        let said = if counted { crate::ribbon::measure(&self.words_said(), words_size(), FontWeight::NORMAL, cx) + 12. } else { 0. };
        said + if crate::host::acts_apart() { 0. } else { step() } + view_w(Some(self.pages_n.get()), share, cx)
    }

    pub(super) fn ask_page(&mut self, here: usize, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::input::{InputEvent, InputState};
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(here.to_string(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.subscribe_in(&field, window, |this, field, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => {
                if let Ok(page) = field.read(cx).value().trim().parse::<u32>() {
                    this.turn_to(page.max(1) as usize - 1, cx);
                }
                this.page_field = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
            InputEvent::Blur => {
                this.page_field = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        self.page_field = Some(field);
        cx.notify();
    }
}

/// How many words each paragraph and table has, so that a key counts the one
/// written in again and the rest of a long document are only added up.
/// Holding the block keeps its place from being another's.
#[derive(Default)]
pub(super) struct Tally(HashMap<*const Block, (Arc<Block>, usize)>);

impl Tally {
    /// As many as `Session::word_count` has.
    pub(super) fn count(&mut self, session: &Session) -> usize {
        let doc = &session.doc;
        let stories = if session.prefs.count_notes { doc.counted_stories() } else { vec![StoryRef::Body] };
        let mut had = std::mem::take(&mut self.0);
        let mut all = 0;
        for block in stories.into_iter().filter_map(|s| doc.story(s)).flatten() {
            let at = Arc::as_ptr(block);
            let n = self.0.get(&at).map(|k| k.1).unwrap_or_else(|| {
                let kept = had.remove(&at).unwrap_or_else(|| (block.clone(), words_in(block, 0)));
                let n = kept.1;
                self.0.insert(at, kept);
                n
            });
            all += n;
        }
        all
    }
}

/// The words of a block; the engine reads a table in a table to this depth.
fn words_in(block: &Block, depth: usize) -> usize {
    match block {
        _ if depth > 16 => 0,
        Block::Para(p) => wordcraft_doc::count_words(&p.plain_text()),
        Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).map(|b| words_in(b, depth + 1)).sum(),
    }
}

#[cfg(test)]
mod tests {
    /// A file that marks none of its styles for choosing still offers them:
    /// the card came out empty.
    #[test]
    fn a_document_always_offers_its_styles() {
        let mut styles = wordcraft_doc::Document::new().styles;
        let said = super::offered(&styles).len();
        assert!(said > 3);
        styles.styles.iter_mut().for_each(|st| st.quick = false);
        assert!(super::offered(&styles).iter().any(|st| st.id == "Heading1"));
    }

    /// The words added up are those the engine counts, before a key and
    /// after it.
    #[test]
    fn words_are_added_up_as_the_engine_counts_them() {
        let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
        let mut read = 0;
        for file in std::fs::read_dir(samples).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")) {
            let Ok(doc) = crate::word::read(&file) else { continue };
            let (mut session, mut tally) = (wordcraft_engine::Session::new(doc), super::Tally::default());
            assert_eq!(tally.count(&session), session.word_count(), "{}", file.display());
            let _ = session.run("text.insert", &serde_json::json!({ "text": "two words " }));
            assert_eq!(tally.count(&session), session.word_count(), "{}", file.display());
            read += 1;
        }
        assert!(read > 3);
    }
}
