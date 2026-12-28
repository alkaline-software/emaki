//! What a Word document's tools are, page by page: writing, putting things
//! in, the paper, what is referred to, what is said about it, and what is
//! done to a table, an equation and a header. The rest of them are in
//! `more.rs`, and `ribbon.rs` draws them.
//!
//! A page holds what Word's page of the same name does, the tools reached
//! for most before the others. What Word keeps in a box of its own is a menu
//! here.
//!
//! What is left out is left out on purpose: a program's own controls in a
//! page, and what the file cannot keep (docs/word.md).

use wordcraft_doc::props::{Align, TextDirection, VAlign};
use wordcraft_doc::section::{DocGridType, LineNumberRestart, NotePos, NoteRestart};
use wordcraft_doc::PartKind;
use wordcraft_engine::cmd::{format, lists, objects};

use super::more::{fields, ready_tables, special};
use super::*;
use crate::menu::Entry;
use crate::office_ui::Card;
use crate::ribbon::{call, does, menu, named, row, row_on, set, Do, Face, Hue, Kept, Ribbon, Set, Tool};

/// A page of the tools. The last is the thing's the caret is in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Home,
    Insert,
    Draw,
    Design,
    Layout,
    References,
    Mailings,
    Review,
    View,
    Here,
}

pub(super) const TABS: [(Tab, &str, &str); 9] = [
    (Tab::Home, "icons/pencil.svg", phrase("Home")),
    (Tab::Insert, "icons/insert.svg", phrase("Insert")),
    (Tab::Draw, crate::ink::PAGE.0, crate::ink::PAGE.1),
    (Tab::Design, "icons/palette.svg", phrase("Design")),
    (Tab::Layout, "icons/ruler-2.svg", phrase("Layout|page")),
    (Tab::References, "icons/quote.svg", phrase("References")),
    (Tab::Mailings, "icons/mail.svg", phrase("Mailings")),
    (Tab::Review, "icons/message.svg", phrase("Review")),
    (Tab::View, "icons/eye.svg", phrase("View|page")),
];

/// What the caret is in that has tools of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Here {
    Table,
    Equation,
    Header,
    Picture,
    Shape,
    Chart,
    Diagram,
    /// An icon, or another picture that is lines and not dots.
    Graphic,
    Model,
    Ink,
    /// Paragraphs in a text frame.
    Frame,
    /// The document is seen as its outline.
    Outline,
}

impl Here {
    /// One thing chosen whole, drawn larger and moved by its corners.
    pub(super) fn drawn(self) -> bool {
        matches!(self, Here::Picture | Here::Shape | Here::Chart | Here::Diagram | Here::Graphic | Here::Model | Here::Ink)
    }

    pub(super) fn looks(self) -> (&'static str, &'static str) {
        match self {
            Here::Table => ("icons/insert-table.svg", phrase("Table")),
            Here::Equation => ("icons/equation.svg", phrase("Equation")),
            Here::Header => ("icons/app-window.svg", phrase("Header")),
            Here::Picture => ("icons/photo.svg", phrase("Picture")),
            Here::Shape => ("icons/shapes.svg", phrase("Shape")),
            Here::Chart => ("icons/chart-pie.svg", phrase("Chart")),
            Here::Diagram => ("icons/sitemap.svg", phrase("Diagram")),
            Here::Graphic => crate::parts::icons::PAGE,
            Here::Model => crate::parts::model3d::PAGE,
            Here::Ink => ("icons/paintbrush.svg", phrase("Ink")),
            Here::Frame => ("icons/layout-template.svg", phrase("Frame")),
            Here::Outline => ("icons/list-details.svg", phrase("Outlining")),
        }
    }

    /// Its page is turned to as the caret goes in: nothing on the others
    /// is about it. A table and a frame are written in as the page is, so
    /// their page waits to be asked for.
    fn turns(self) -> bool {
        !matches!(self, Here::Table | Here::Frame)
    }
}

/// Whether two lengths in points are one.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.5
}

/// The papers offered, in points.
const PAPERS: [(&str, f32, f32); 6] = [("A4", 595.3, 841.9), ("Letter", 612., 792.), ("Legal", 612., 1008.), ("A3", 841.9, 1190.6), ("A5", 419.5, 595.3), ("B5", 498.9, 708.7)];

impl Ribbon for WordPane {
    type Page = Tab;
    const PAGES: &'static [(Tab, &'static str, &'static str)] = &TABS;
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Table"), phrase("Equation"), phrase("Header"), phrase("Footer"), phrase("Picture"), phrase("Shape"), phrase("Chart"), phrase("Diagram"), crate::parts::icons::PAGE.1, crate::parts::model3d::PAGE.1, phrase("Ink"), phrase("Frame"), phrase("Outlining")];
    const MORE: &'static str = "word-more";

    fn kept(&self) -> &Kept<Tab> {
        &self.pages
    }
    fn kept_mut(&mut self) -> &mut Kept<Tab> {
        &mut self.pages
    }
    fn thing(&self) -> Option<(&'static str, &'static str)> {
        match self.here()? {
            Here::Header if self.part_kind() == Some(PartKind::Footer) => Some(("icons/panel-bottom.svg", phrase("Footer"))),
            here => Some(here.looks()),
        }
    }
    fn anchors(&self) -> &crate::widgets::Anchors {
        &self.anchors
    }
    fn written(&self, id: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.picker.read(cx).writes(id) {
            return Some(div().flex_1().into_any_element());
        }
        self.mail_at.as_ref().filter(|n| n.of == id).map(|n| n.draw(false, Self::mail_sought, cx))
    }
    fn writes(&self) -> bool {
        true
    }
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>) {
        self.act(cmd, with, cx);
    }
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.menus.show_under(id, under, rows);
        cx.notify();
    }

    fn sets(&self, tab: Tab) -> Vec<Set<Self>> {
        match tab {
            Tab::Home => self.home().into_iter().chain(self.home_more()).collect(),
            Tab::Insert => self.insert(),
            Tab::Draw => crate::ink::sets(self, crate::ink::For::Word),
            Tab::Design => self.design_page(),
            Tab::Layout => self.layout_page(),
            Tab::References => self.references(),
            Tab::Mailings => self.mail_page(),
            Tab::Review => self.review(),
            Tab::View => self.view_page(),
            Tab::Here => match self.here() {
                Some(Here::Table) => self.table_page(),
                Some(Here::Equation) => self.equation_page(),
                Some(Here::Header) => self.header_page(),
                Some(Here::Frame) => self.frame_page(),
                Some(Here::Picture) if self.is_cutting() => self.cut_sets(),
                Some(Here::Picture) => self.picture_page(),
                Some(Here::Graphic) => self.graphic_page(),
                Some(Here::Model) => crate::parts::model3d::page().into_iter().chain(self.arrange(false)).collect(),
                Some(Here::Ink) => self.arrange(false),
                Some(Here::Shape) => self.shape_page(),
                Some(Here::Chart) => self.chart_page(),
                Some(Here::Diagram) => self.diagram_page(),
                Some(Here::Outline) => self.outline_page(),
                None => Vec::new(),
            },
        }
    }

    fn breaks(&self, page: Tab) -> &'static [&'static str] {
        match page {
            Tab::Home => &["word-paste"],
            Tab::Insert => &["word-box"],
            Tab::Layout => &["word-para"],
            Tab::References => &["word-cite"],
            Tab::Mailings => &["word-mail-field"],
            Tab::Review => &["word-markup"],
            Tab::Here if matches!(self.here(), Some(Here::Picture)) && !self.is_cutting() => &["word-pic-clear"],
            Tab::View => &["word-view-print"],
            Tab::Design | Tab::Draw | Tab::Here => &[],
        }
    }

    fn history(&self) -> Set<Self> {
        set(Hue::Plain, vec![
            does("word-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), "edit.undo", json!({})).live(self.session.can_undo()),
            does("word-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), "edit.redo", json!({})).live(self.session.can_redo()),
        ])
    }
}

/// Tools with their names, and after them in the same group a few that are
/// known by their icons.
fn beside<V>(mut named: Set<V>, icons: Vec<Tool<V>>) -> Set<V> {
    named.tools.extend(icons);
    named
}

impl WordPane {
    /// Every command the tools now showing run and every row of their menus,
    /// tried on a copy of the document: what the engine refuses, for a
    /// script. Pressed, it does nothing and says nothing.
    pub(crate) fn refused(&self) -> Vec<String> {
        let mut said = Vec::new();
        let pages = TABS.iter().map(|(page, ..)| *page).chain(self.here().map(|_| Tab::Here));
        for tool in pages.flat_map(|page| self.sets(page)).flat_map(|set| set.tools).filter(|tool| tool.live) {
            for what in std::iter::once(tool.what).chain(tool.kinds.map(|k| k.2)) {
                let asked: Vec<(String, Value)> = match what {
                    Do::Run(cmd, with) => vec![(cmd.into(), with)],
                    Do::Menu(rows) => rows.iter().filter_map(|row| if let Entry::Choice { id, .. } = row { crate::ribbon::command(id).map(|(cmd, with)| (cmd.into(), with)) } else { None }).collect(),
                    Do::Call(_) => Vec::new(),
                };
                // What the shared parts run is the view's, and no command of the engine's (`things.rs`).
                let shared = |cmd: &str| crate::parts::diagram::owns(cmd) || crate::parts::model3d::owns(cmd) || crate::parts::cutout::owns(cmd);
                for (cmd, with) in asked.into_iter().filter(|(cmd, _)| !shared(cmd)) {
                    let mut copy = own::session(self.session.doc.clone());
                    copy.view = self.session.view.clone();
                    (copy.sel, copy.math) = (self.session.sel.clone(), self.session.math.clone());
                    if let Err(e) = copy.run(&cmd, &with) {
                        said.push(format!("{}: {cmd} {with}: {e}", tool.id));
                    }
                }
            }
        }
        said
    }

    pub(super) fn part_kind(&self) -> Option<PartKind> {
        self.kind_of(self.session.sel.focus.story)
    }

    /// Whether the caret is in the document's own text, in no table: a
    /// section and a list the document makes go nowhere else.
    pub(super) fn in_text(&self) -> bool {
        self.session.sel.focus.story == wordcraft_doc::StoryRef::Body && !self.in_table()
    }

    pub(super) fn here(&self) -> Option<Here> {
        if self.session.math.is_some() {
            return Some(Here::Equation);
        }
        if let Some((_, thing)) = objects::object_selection(&self.session) {
            use wordcraft_doc::{graphic::GraphicKind, InlineObject};
            return Some(match thing {
                InlineObject::Graphic { graphic, .. } if graphic.kind == GraphicKind::Chart => Here::Chart,
                InlineObject::Graphic { .. } => Here::Diagram,
                InlineObject::Shape { .. } | InlineObject::Group { .. } => Here::Shape,
                o if o.is_ink() => Here::Ink,
                o if o.other().is_some() => Here::Model,
                o if !self.is_cutting() && self.is_icon(o) => Here::Graphic,
                _ => Here::Picture,
            });
        }
        if self.outlined() {
            return Some(Here::Outline);
        }
        if self.in_table() {
            return Some(Here::Table);
        }
        if self.frame_here().is_some() && !self.as_sheet() && !self.in_header() {
            return Some(Here::Frame);
        }
        self.in_header().then_some(Here::Header)
    }

    /// The page of tools goes with the caret: to an equation's, a header's
    /// or a picture's as it goes into one, and back as it leaves.
    pub(super) fn follow(&mut self) {
        let here = self.here();
        if here != self.was_here {
            self.was_here = here;
            let turns = here.map(Here::turns);
            self.pages.follow(Tab::Here, turns);
        }
    }

    fn home(&self) -> Vec<Set<Self>> {
        let st = format::state(&self.session);
        let on = |key: &str| st.get(key).and_then(Value::as_bool).unwrap_or(false);
        let words = |key: &str| st.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let color = |key: &str| st.get(key).and_then(Value::as_str).and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(|c| Hsla::from(rgb(c)));
        let size = st.get("size").and_then(Value::as_f64).map(strip::neat).unwrap_or_default();
        let para = self.session.doc.para_at(&self.session.sel.focus);
        // As the paragraph is set, by its style or the document where it says nothing itself.
        let align = para.map(|p| self.session.doc.styles.resolve_para(&p.props).align);
        let list = lists::caret_list(&self.session).and_then(|num| self.session.doc.numbering.level(num, para.and_then(|p| p.props.numbering).map_or(0, |n| n.level)).map(|l| matches!(l.format, wordcraft_doc::section::NumFormat::Bullet)));
        vec![
            set(Hue::Text, vec![
                    call("word-style", "icons/heading.svg", phrase("Style"), Self::drop_styles).face(Face::Words(words("styleName"), 98.)),
                    call("word-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(crate::font_list::shown(&words("font")).to_string(), 104.)),
                    call("word-size", "icons/a-large-small.svg", phrase("Font Size"), Self::drop_sizes).face(Face::Words(size, 56.)),
                ]),
            set(Hue::Text, vec![
                    does("word-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "format.bold", json!({})).lit(on("bold")),
                    does("word-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "format.italic", json!({})).lit(on("italic")),
                    does("word-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "format.underline", json!({})).lit(on("underline")).kinds("word-underline-kinds", phrase("Underline Style"), more::library(|this, w, cx| this.drop_lines("word-underline-kinds", w, cx))),
                    call("word-ink", "icons/text-color.svg", phrase("Font Color"), |this: &mut Self, w, cx| this.drop_colors(false, w, cx)).face(Face::Color(color("color").or(Some(gpui::black())))),
                    call("word-marker", "icons/highlight.svg", phrase("Text Highlight Color"), |this: &mut Self, w, cx| this.drop_colors(true, w, cx)).face(Face::Color(color("highlight"))),
                ]),
            set(Hue::Lay, vec![
                    does("word-left", "icons/align-left.svg", phrase("Align Left (⌘L)"), "para.align", json!({"value": "left"})).lit(matches!(align, None | Some(Align::Left))),
                    does("word-center", "icons/align-center.svg", phrase("Center (⌘E)"), "para.align", json!({"value": "center"})).lit(align == Some(Align::Center)),
                    does("word-right", "icons/align-right.svg", phrase("Align Right (⌘R)"), "para.align", json!({"value": "right"})).lit(align == Some(Align::Right)),
                    does("word-justify", "icons/align-justified.svg", phrase("Justify (⌘J)"), "para.align", json!({"value": "justify"})).lit(align == Some(Align::Justify)),
                    call("word-spacing", "icons/line-height.svg", phrase("Line and Paragraph Spacing"), Self::drop_spacing),
                ]),
            set(Hue::Lay, vec![
                    does("word-bullets", "icons/list-bullets.svg", phrase("Bullets"), "para.bullets", json!({})).lit(list == Some(true)).kinds("word-bullet-kinds", phrase("Bullet Library"), more::library(Self::drop_bullets)),
                    does("word-numbers", "icons/list-numbers.svg", phrase("Numbering"), "para.numbering", json!({})).lit(list == Some(false)).kinds("word-number-kinds", phrase("Numbering Library"), more::library(Self::drop_numbers)),
                    call("word-multilevel", "icons/list-tree.svg", phrase("Multilevel List"), Self::drop_levels),
                    does("word-outdent", "icons/indent-decrease.svg", phrase("Decrease Indent"), "para.outdent", json!({})),
                    does("word-indent", "icons/indent-increase.svg", phrase("Increase Indent"), "para.indent", json!({})),
                ]),
        ]
    }

    fn insert(&self) -> Vec<Set<Self>> {
        let art = |style: &str, words: &'static str| row("insert.wordArt", json!({"style": style, "text": t("Your Text Here")}), "icons/letter-a.svg", t(words));
        let cap = |kind: &str, lines: u8, words: &'static str| row("insert.dropCap", json!({"kind": kind, "lines": lines}), "icons/text-initial.svg", t(words));
        vec![
            named(Hue::Put, vec![
                call("word-table", "icons/insert-table.svg", phrase("Insert Table"), |this: &mut Self, w, cx| this.drop("word-table", Card::Table(8, 10), w, cx)).short(phrase("Table")).kinds("word-tables", phrase("Quick Tables"), Do::Menu(ready_tables(self.pen == Some(pens::Pen::Table)))),
                call("word-picture", "icons/photo.svg", phrase("Insert Picture"), Self::ask_picture).short(phrase("Picture")).kinds("word-picture-kinds", phrase("Insert Picture From"), Do::Menu(crate::parts::screen::rows())),
                call("word-shape", "icons/shapes.svg", phrase("Shapes"), |this: &mut Self, w, cx| this.drop_shapes("word-shape", w, cx)),
                menu("word-chart", "icons/chart-pie.svg", phrase("Chart"), more::charts().map(|(kind, icon, words)| row("insert.chart", json!({"type": kind, "legend": "bottom"}), icon, t(words))).collect()),
                call("word-diagram", "icons/sitemap.svg", phrase("Diagram"), Self::drop_diagrams),
                call("word-icons", crate::parts::icons::INSERT.0, crate::parts::icons::INSERT.1, Self::drop_icons),
                call("word-model", crate::parts::model3d::INSERT.0, crate::parts::model3d::INSERT.1, Self::ask_model),
            ]),
            named(Hue::Look, vec![
                call("word-link", "icons/link.svg", phrase("Link (⌘K)"), Self::ask_link).short(phrase("Link")),
                call("word-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(ask::Asked::Comment, None, w, cx)).short(phrase("Comment")),
            ]),
            named(Hue::Lay, vec![
                does("word-header", "icons/app-window.svg", phrase("Header"), "insert.editHeader", json!({})).kinds("word-header-kinds", phrase("Header"), Do::Call(|this: &mut Self, w, cx| this.drop_heads(true, w, cx))),
                does("word-footer", "icons/panel-bottom.svg", phrase("Footer"), "insert.editFooter", json!({})).kinds("word-footer-kinds", phrase("Footer"), Do::Call(|this: &mut Self, w, cx| this.drop_heads(false, w, cx))),
                menu("word-number", "icons/number-123.svg", phrase("Page Number"), page_numbers()),
            ]),
            named(Hue::Text, vec![
                does("word-box", "icons/square-letter-a.svg", phrase("Text Box"), "insert.textBox", json!({"text": "", "width": 160, "height": 60})),
                menu(
                    "word-art",
                    "icons/letter-a.svg",
                    phrase("WordArt"),
                    vec![art("solid", phrase("Solid Fill")), art("outlined", phrase("Outline|text")), art("hollow", phrase("Hollow")), art("gradient", phrase("Gradient Fill")), art("shadowed", phrase("Shadow")), art("glowing", phrase("Glow")), art("reflected", phrase("Reflection"))],
                ),
                menu(
                    "word-drop-cap",
                    "icons/text-initial.svg",
                    phrase("Drop Cap"),
                    vec![cap("dropped", 2, phrase("Two Lines")), cap("dropped", 3, phrase("Three Lines")), cap("dropped", 4, phrase("Four Lines")), cap("margin", 3, phrase("In Margin")), Entry::Rule, row("insert.dropCap", json!({"lines": 0}), "icons/ban.svg", t("None")), Entry::Rule, row("frame.insert", json!({}), "icons/text-frame.svg", t("Insert Frame"))],
                ),
                menu("word-date", "icons/calendar.svg", phrase("Date & Time"), dates()),
                menu("word-field", "icons/braces.svg", phrase("Field"), fields()),
            ]),
            named(Hue::Data, vec![
                does("word-equation", "icons/equation.svg", phrase("Equation"), "insert.equation", json!({})),
                call("word-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols).kinds("word-special", phrase("Special Characters"), Do::Menu(special())),
                menu("word-a-number", "icons/number-123.svg", phrase("Number|insert"), self.number_ways()),
            ]),
            set(Hue::Look, vec![
                call("word-bookmark", "icons/bookmark.svg", phrase("Bookmark…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Bookmark, Some("word-bookmark"), w, cx)),
                call("word-cross", "icons/arrow-ramp-right-2.svg", phrase("Cross-reference"), Self::drop_targets),
                call("word-from-file", "icons/file-import.svg", phrase("Text from File…"), Self::ask_text_file),
                call("word-kept-words", "icons/text-recognition.svg", phrase("AutoText"), Self::drop_kept_words),
            ]),
            set(Hue::Lay, vec![
                does("word-newpage", "icons/page-break.svg", phrase("Page Break"), "insert.pageBreak", json!({})),
                does("word-blank", "icons/file-plus.svg", phrase("Blank Page"), "insert.blankPage", json!({})),
                call("word-cover", "icons/book.svg", phrase("Cover Page"), Self::drop_covers),
            ]),
        ]
    }

    /// The section the caret is in.
    pub(super) fn section(&self) -> Option<&wordcraft_doc::SectionProps> {
        let sections = self.session.doc.sections();
        let at = self.laid.borrow().as_ref().and_then(|l| l.pages.get(self.session.page_hint).map(|p| p.section)).unwrap_or(0);
        sections.get(at).or(sections.last()).map(|(_, s)| *s)
    }

    fn layout_page(&self) -> Vec<Set<Self>> {
        let s = self.section();
        let margins = |name: &str| s.is_some_and(|s| {
            let (tb, lr) = match name {
                "normal" => (72., 72.),
                "narrow" => (36., 36.),
                "moderate" => (72., 54.),
                _ => (72., 144.),
            };
            near(s.margin_top, tb) && near(s.margin_left, lr) && near(s.margin_right, lr)
        });
        let wide = s.is_some_and(|s| s.page_w > s.page_h);
        let is = |w: f32, h: f32| s.is_some_and(|s| near(s.page_w.min(s.page_h), w) && near(s.page_w.max(s.page_h), h));
        let columns = s.map_or(1, |s| s.columns.count);
        let parted = s.is_some_and(|s| s.columns.separator);
        let lines = s.and_then(|s| s.line_numbers.as_ref()).map(|l| l.restart);
        let lined = |value: &str, icon: &'static str, words: &'static str, on: Option<LineNumberRestart>| row_on("layout.lineNumbers", json!({ "value": value }), icon, t(words), lines == on);
        let turned = s.map(|s| s.text_direction).unwrap_or_default();
        let turn = |value: &str, icon: &'static str, words: &'static str, on: TextDirection| row_on("layout.textDirection", json!({ "value": value }), icon, t(words), turned == on);
        let stood = s.map(|s| s.valign).unwrap_or_default();
        let stand = |value: &str, icon: &'static str, words: &'static str, on: VAlign| row_on("layout.verticalAlign", json!({ "value": value }), icon, t(words), stood == on);
        let ruled = s.and_then(|s| s.doc_grid).map(|g| g.kind).unwrap_or_default();
        let grid = |kind: &str, icon: &'static str, words: &'static str, on: DocGridType| row_on("layout.documentGrid", json!({ "type": kind }), icon, t(words), ruled == on);
        let hyphens = self.session.doc.settings.auto_hyphenation;
        let brk = |kind: &str, icon: &'static str, words: &'static str| row("layout.break", json!({ "kind": kind }), icon, t(words));
        let mut breaks = vec![brk("page", "icons/page-break.svg", phrase("Page Break")), brk("column", "icons/columns-2.svg", phrase("Column Break"))];
        if self.in_text() {
            let section = "icons/section.svg";
            breaks.extend([Entry::Rule, Entry::Note(t("Section Breaks").into()), brk("nextPage", section, phrase("Next Page|section")), brk("continuous", section, phrase("Continuous")), brk("evenPage", section, phrase("Even Page")), brk("oddPage", section, phrase("Odd Page"))]);
        }
        let p = self.para_now();
        let kept = |cmd: &str, icon: &'static str, words: &'static str, on: fn(&wordcraft_doc::resolve::ResolvedPara) -> bool| row_on(cmd, json!({}), icon, t(words), p.as_ref().is_some_and(on));
        vec![
            named(Hue::Lay, vec![
                menu(
                    "word-margins",
                    "icons/box-margin.svg",
                    phrase("Margins"),
                    vec![
                        row_on("layout.margins", json!({"preset": "normal"}), "icons/width-middle.svg", t("Normal|margins"), margins("normal")),
                        row_on("layout.margins", json!({"preset": "narrow"}), "icons/width-wide.svg", t("Narrow|margins"), margins("narrow")),
                        row_on("layout.margins", json!({"preset": "moderate"}), "icons/width-middle.svg", t("Moderate"), margins("moderate")),
                        row_on("layout.margins", json!({"preset": "wide"}), "icons/width-narrow.svg", t("Wide|margins"), margins("wide")),
                        Entry::Rule,
                        Entry::choice("ask:margins", "icons/ruler-2.svg", t("Custom Margins…")),
                    ],
                ),
                menu(
                    "word-turn",
                    if wide { "icons/rectangle.svg" } else { "icons/rectangle-vertical.svg" },
                    phrase("Orientation"),
                    vec![
                        row_on("layout.orientation", json!({"value": "portrait"}), "icons/rectangle-vertical.svg", t("Portrait"), !wide),
                        row_on("layout.orientation", json!({"value": "landscape"}), "icons/rectangle.svg", t("Landscape"), wide),
                    ],
                ),
                menu("word-paper", "icons/dimensions.svg", phrase("Paper Size"), PAPERS.iter().map(|(name, w, h)| row_on("layout.size", json!({"width": w, "height": h}), "icons/file.svg", if *name == "Letter" { t("US Letter").to_string() } else { name.to_string() }, is(*w, *h))).collect()),
                menu(
                    "word-columns",
                    "icons/columns-2.svg",
                    phrase("Columns"),
                    vec![
                        row_on("layout.columns", json!({"count": 1}), "icons/file-text.svg", t("One Column"), columns == 1),
                        row_on("layout.columns", json!({"count": 2}), "icons/columns-2.svg", t("Two Columns"), columns == 2),
                        row_on("layout.columns", json!({"count": 3}), "icons/columns-3.svg", t("Three Columns"), columns == 3),
                        Entry::Rule,
                        row("layout.columns", json!({"count": 2, "preset": "left"}), "icons/layout-sidebar.svg", t("Left|columns")),
                        row("layout.columns", json!({"count": 2, "preset": "right"}), "icons/layout-sidebar-right.svg", t("Right|columns")),
                        row_on("layout.columns", json!({"count": columns.max(2), "separator": !parted}), "icons/separator-vertical.svg", t("Line Between"), parted),
                    ],
                ),
                menu(
                    "word-breaks",
                    "icons/page-break.svg",
                    phrase("Breaks"),
                    breaks,
                ),
                // What Word has in its box of the page's setup.
                menu(
                    "word-page-setup",
                    "icons/file-sliders.svg",
                    phrase("Page Setup"),
                    vec![
                        Entry::Note(t("Vertical Alignment").into()),
                        stand("top", "icons/layout-align-top.svg", phrase("Top"), VAlign::Top),
                        stand("center", "icons/layout-align-middle.svg", phrase("Center"), VAlign::Center),
                        stand("bottom", "icons/layout-align-bottom.svg", phrase("Bottom"), VAlign::Bottom),
                        Entry::Rule,
                        Entry::Note(t("Document Grid").into()),
                        grid("none", "icons/ban.svg", phrase("None"), DocGridType::Default),
                        grid("lines", "icons/layout-rows.svg", phrase("Line Grid"), DocGridType::Lines),
                        grid("linesAndChars", "icons/grid-4x4.svg", phrase("Line and Character Grid"), DocGridType::LinesAndChars),
                    ],
                ),
            ]),
            named(Hue::Text, vec![
                call("word-para", "icons/paragraph.svg", phrase("Paragraph…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Paragraph, Some("word-para"), w, cx)).short(phrase("Paragraph")),
                // What Word has on the second page of its paragraph's box.
                menu(
                    "word-para-breaks",
                    "icons/fold-vertical.svg",
                    phrase("Pagination"),
                    vec![
                        kept("para.widowControl", "icons/shield.svg", phrase("Widow/Orphan Control"), |p| p.widow_control),
                        kept("para.keepNext", "icons/arrows-join.svg", phrase("Keep with Next"), |p| p.keep_next),
                        kept("para.keepLines", "icons/list-details.svg", phrase("Keep Lines Together"), |p| p.keep_lines),
                        kept("para.pageBreakBefore", "icons/page-break.svg", phrase("Page Break Before"), |p| p.page_break_before),
                    ],
                ),
            ]),
            named(Hue::Data, vec![
                menu(
                    "word-lines",
                    "icons/list-numbers.svg",
                    phrase("Line Numbers"),
                    vec![
                        lined("none", "icons/ban.svg", phrase("None"), None),
                        lined("continuous", "icons/list-numbers.svg", phrase("Continuous"), Some(LineNumberRestart::Continuous)),
                        lined("restartPage", "icons/file.svg", phrase("Restart Each Page"), Some(LineNumberRestart::Page)),
                        lined("restartSection", "icons/section.svg", phrase("Restart Each Section"), Some(LineNumberRestart::Section)),
                    ],
                ),
                menu("word-hyphens", "icons/separator-vertical.svg", phrase("Hyphenation"), vec![row_on("layout.hyphenation", json!({"value": false}), "icons/ban.svg", t("None"), !hyphens), row_on("layout.hyphenation", json!({"value": true}), "icons/separator-vertical.svg", t("Automatic"), hyphens), Entry::choice("hyphens", "icons/minus.svg", t("Manual"))]),
                menu(
                    "word-page-turn",
                    "icons/text-orientation.svg",
                    phrase("Text Direction"),
                    vec![turn("horizontal", "icons/text-direction-ltr.svg", phrase("Horizontal"), TextDirection::Horizontal), turn("down", "icons/arrow-down.svg", phrase("Rotate All Text 90°"), TextDirection::Down), turn("up", "icons/arrow-up.svg", phrase("Rotate All Text 270°"), TextDirection::Up)],
                ),
            ]),
        ]
    }

    fn references(&self) -> Vec<Set<Self>> {
        let (toc, text) = (self.has_toc(), self.in_text());
        let levels = |n: u8| row("references.toc", json!({"levels": n, "title": t("Contents")}), "icons/list-contents.svg", tf(if n == 1 { phrase("{n} level") } else { phrase("{n} levels") }, &[("n", &n.to_string())]));
        let mut contents = vec![levels(1), levels(2), levels(3), levels(4)];
        if toc {
            contents.insert(0, row("references.updateToc", json!({}), "icons/refresh.svg", t("Update Table of Contents")));
            contents.insert(1, row("references.removeToc", json!({}), "icons/trash.svg", t("Remove Table of Contents")));
            contents.insert(2, Entry::Rule);
        }
        let level = |n: u8| row("references.addText", json!({ "level": n }), "icons/list-tree.svg", if n == 0 { t("Do Not Show in Table of Contents").to_string() } else { tf("Level {n}", &[("n", &n.to_string())]) });
        let mut cite: Vec<Entry> = self.session.doc.sources.iter().map(|s| row("references.citation", json!({"tag": s.tag}), "icons/quote.svg", ask::source_name(s))).collect();
        if !cite.is_empty() {
            cite.push(Entry::Rule);
        }
        cite.push(Entry::choice("ask:source", "icons/plus.svg", t("Add New Source…")));
        let sources = self.session.doc.sources.iter().enumerate().map(|(i, s)| Entry::choice(format!("ask:source:{i}"), "icons/pencil.svg", ask::source_name(s))).collect::<Vec<_>>();
        let caption = |label: &'static str, words: &'static str, icon: &'static str| Entry::choice(format!("ask:caption:{label}"), icon, t(words));
        let figures = |label: &'static str, words: &'static str, icon: &'static str| row("references.tableOfFigures", json!({"label": label}), icon, t(words));
        vec![
            named(Hue::Lay, vec![
                menu("word-toc", "icons/list-contents.svg", phrase("Table of Contents"), contents).short(phrase("Contents")),
                menu("word-add-text", "icons/text-plus.svg", phrase("Add Text"), vec![level(1), level(2), level(3), Entry::Rule, level(0)]),
            ]),
            named(Hue::Text, vec![
                does("word-footnote", "icons/asterisk.svg", phrase("Footnote"), "references.footnote", json!({})).kinds("word-notes-how", phrase("Footnote Options"), Do::Menu(self.note_rows(false))),
                does("word-endnote", "icons/notes.svg", phrase("Endnote"), "references.endnote", json!({})).kinds("word-ends-how", phrase("Endnote Options"), Do::Menu(self.note_rows(true))),
            ]),
            named(Hue::Data, vec![
                menu("word-caption", "icons/text-caption.svg", phrase("Caption"), vec![caption("Figure", phrase("Figure"), "icons/photo.svg"), caption("Table", phrase("Table"), "icons/insert-table.svg"), caption("Equation", phrase("Equation"), "icons/equation.svg")]),
                menu("word-figures", "icons/list-details.svg", phrase("Table of Figures"), vec![figures("Figure", phrase("Figures"), "icons/photo.svg"), figures("Table", phrase("Tables"), "icons/insert-table.svg"), figures("Equation", phrase("Equations"), "icons/equation.svg")]).short(phrase("Table of Figures|short")).live(text),
                call("word-cross", "icons/arrow-ramp-right-2.svg", phrase("Cross-reference"), Self::drop_targets),
            ]),
            named(Hue::Put, vec![
                menu("word-cite", "icons/quote.svg", phrase("Citation"), cite),
                call("word-cite-style", "icons/typography.svg", phrase("Citation Style"), Self::drop_cite_styles).face(Face::Words(self.session.bib_style.clone(), 104.)),
                menu("word-sources", "icons/books.svg", phrase("Manage Sources"), sources).short(phrase("Sources")).live(!self.session.doc.sources.is_empty()),
                does("word-bibliography", "icons/book-open.svg", phrase("Bibliography"), "references.bibliography", json!({"title": t("References")})).live(!self.session.doc.sources.is_empty()),
            ]),
            named(Hue::Look, vec![
                call("word-mark-entry", "icons/tag.svg", phrase("Mark Index Entry…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Entry, Some("word-mark-entry"), w, cx)).short(phrase("Mark Entry")),
                menu(
                    "word-index",
                    "icons/vocabulary.svg",
                    phrase("Index"),
                    vec![row("references.index", json!({"columns": 1}), "icons/file-text.svg", t("One Column")), row("references.index", json!({"columns": 2}), "icons/columns-2.svg", t("Two Columns")), row("references.index", json!({"columns": 2, "headings": true}), "icons/letter-a.svg", t("With Letter Headings")), Entry::Rule, row("references.updateIndex", json!({}), "icons/refresh.svg", t("Update Index"))],
                )
                .live(text),
            ]),
            self.authorities(),
            named(Hue::Plain, vec![call("word-refresh", "icons/refresh.svg", phrase("Update Fields"), Self::update_all)]),
        ]
    }

    /// What Word asks of the notes in a box: how they count, where they
    /// stand, and one kind made the other.
    fn note_rows(&self, ends: bool) -> Vec<Entry> {
        let (kind, settings) = (if ends { "endnote" } else { "footnote" }, &self.session.doc.settings);
        let now = if ends { &settings.endnote_pr } else { &settings.footnote_pr };
        let format = now.num_fmt.unwrap_or(if ends { settings.endnote_format } else { settings.footnote_format });
        let numbers = |of: &str, said: &'static str| row_on("references.noteOptions", json!({"kind": kind, "numFmt": of}), "icons/number-123.svg", said, format.ooxml() == of);
        let again = |to: &str, icon: &'static str, words: &'static str, on: NoteRestart| row_on("references.noteOptions", json!({"kind": kind, "numRestart": to}), icon, t(words), now.num_restart.unwrap_or_default() == on);
        let at = |pos: &str, icon: &'static str, words: &'static str, on: bool| row_on("references.noteOptions", json!({"kind": kind, "pos": pos}), icon, t(words), on);
        let turn = |to: &str, words: &'static str| row("references.convertNotes", json!({ "to": to }), "icons/refresh.svg", t(words));
        let mut rows = vec![numbers("decimal", "1, 2, 3"), numbers("lowerLetter", "a, b, c"), numbers("lowerRoman", "i, ii, iii"), numbers("decimalEnclosedCircle", "①, ②, ③"), Entry::Rule];
        if ends {
            rows.extend([
                at("docEnd", "icons/file-text.svg", phrase("End of Document"), now.pos != Some(NotePos::SectEnd)),
                at("sectEnd", "icons/section.svg", phrase("End of Section"), now.pos == Some(NotePos::SectEnd)),
                Entry::Rule,
                turn("footnote", phrase("Convert All Endnotes to Footnotes")),
            ]);
        } else {
            rows.splice(0..0, [row("references.nextFootnote", json!({}), "icons/arrow-down.svg", t("Next Footnote")), Entry::Rule]);
            rows.extend([
                again("continuous", "icons/list-numbers.svg", phrase("Continuous"), NoteRestart::Continuous),
                again("eachPage", "icons/file.svg", phrase("Restart Each Page"), NoteRestart::EachPage),
                again("eachSect", "icons/section.svg", phrase("Restart Each Section"), NoteRestart::EachSect),
                Entry::Rule,
                at("pageBottom", "icons/box-align-bottom.svg", phrase("Bottom of Page"), now.pos != Some(NotePos::BeneathText)),
                at("beneathText", "icons/line-height.svg", phrase("Below Text"), now.pos == Some(NotePos::BeneathText)),
                Entry::Rule,
                turn("endnote", phrase("Convert All Footnotes to Endnotes")),
            ]);
        }
        rows
    }

    fn review(&self) -> Vec<Set<Self>> {
        let said = !self.session.doc.comments.is_empty();
        let gone = self.said.is_some().then(|| row("review.deleteComment", json!({}), "icons/trash.svg", t("Delete This Comment"))).into_iter().chain([row("review.deleteComment", json!({"all": true}), "icons/trash.svg", t("Delete All Comments"))]).collect();
        let kept = self.session.doc.settings.protection.clone().unwrap_or_else(|| "none".into());
        let only = |mode: &str, icon: &'static str, words: &'static str| row_on("review.restrict", json!({ "mode": mode }), icon, t(words), kept == mode);
        vec![
            // On to the next and back are arrows beside what they step through, as Word has them.
            beside(named(Hue::Put, vec![
                call("word-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(ask::Asked::Comment, None, w, cx)).short(phrase("Comment")),
            ]), vec![
                call("word-comment-back", "icons/arrow-up.svg", phrase("Previous Comment"), |this: &mut Self, w, cx| this.step_comment(false, w, cx)).live(said).reads(),
                call("word-comment-on", "icons/arrow-down.svg", phrase("Next Comment"), |this: &mut Self, w, cx| this.step_comment(true, w, cx)).live(said).reads(),
                menu("word-comments-gone", "icons/trash.svg", phrase("Delete Comments"), gone).live(said),
            ]),
            beside(beside(named(Hue::Data, vec![does("word-track", "icons/git-diff.svg", phrase("Track Changes"), "review.trackChanges", json!({})).lit(self.session.doc.settings.track_changes)]), vec![
                does("word-change-back", "icons/chevron-up.svg", phrase("Previous Change"), "review.previousChange", json!({})).reads(),
                does("word-change-on", "icons/chevron-down.svg", phrase("Next Change"), "review.nextChange", json!({})).reads(),
            ]), named(Hue::Data, vec![
                does("word-accept", "icons/check.svg", phrase("Accept Change"), "review.accept", json!({})).short(phrase("Accept")).kinds("word-accept-all", phrase("Accept All Changes"), Do::Menu(vec![row("review.acceptAll", json!({}), "icons/check.svg", t("Accept All Changes"))])),
                does("word-reject", "icons/close.svg", phrase("Reject Change"), "review.reject", json!({})).short(phrase("Reject")).kinds("word-reject-all", phrase("Reject All Changes"), Do::Menu(vec![row("review.rejectAll", json!({}), "icons/close.svg", t("Reject All Changes"))])),
            ]).tools),
            named(Hue::Look, vec![
                call("word-markup", "icons/eye.svg", phrase("Show Markup"), |this: &mut Self, _, cx| this.show_changes(if this.shown() == Shown::None { Shown::All } else { Shown::None }, cx)).lit(self.shown() != Shown::None).reads().kinds("word-markup-how", phrase("Display for Review"), Do::Menu(Shown::ALL.map(|s| s.row(self.shown() == s)).into())),
                call("word-changes", "icons/list-details.svg", phrase("Reviewing Pane"), |this: &mut Self, _, cx| this.turn_tray(tray::Lists::Changes, cx)).lit(self.tray.shows(&tray::Lists::Changes)).reads(),
                call("word-ink-hide", "icons/eye-off.svg", phrase("Hide Ink"), |this: &mut Self, _, cx| this.turn_ink(cx)).lit(self.ink_hidden).live(self.ink_hidden || self.has_ink()).reads(),
                menu("word-compare", "icons/file-diff.svg", phrase("Compare|documents"), vec![Entry::choice("both:compare", "icons/file-diff.svg", t("Compare Documents…")), Entry::choice("both:combine", "icons/git-merge.svg", t("Combine Documents…"))]).short(phrase("Compare")),
            ]),
            named(Hue::Text, vec![
                call("word-language", "icons/language.svg", phrase("Language"), Self::drop_languages),
                call("word-count", "icons/hash.svg", phrase("Word Count"), Self::drop_count).reads(),
                call("word-thesaurus", "icons/vocabulary.svg", phrase("Thesaurus"), Self::drop_thesaurus).reads(),
                call("word-aloud-tool", "icons/volume.svg", phrase("Read Aloud"), Self::turn_aloud).lit(self.reads_aloud()).reads(),
                call("word-access", crate::parts::access::REVIEW.0, crate::parts::access::REVIEW.1, Self::turn_access).short(phrase("Accessibility")).reads(),
                call("word-spelling", crate::parts::spell::REVIEW.0, crate::parts::spell::REVIEW.1, |this: &mut Self, w, cx| crate::parts::spell::Spells::spell_turn(this, w, cx)).short(phrase("Spelling")),
            ].into_iter().chain(crate::parts::translate::ready().then(|| call("word-translate", crate::parts::translate::REVIEW.0, crate::parts::translate::REVIEW.1, |this: &mut Self, w, cx| {
                let under = this.anchors.borrow().get("word-translate").copied();
                crate::parts::translate::Translates::turn_words(this, under, w, cx)
            }).reads())).collect()),
            named(Hue::Plain, vec![
                menu(
                    "word-restrict",
                    "icons/lock.svg",
                    phrase("Restrict Editing"),
                    vec![only("none", "icons/lock-open.svg", phrase("No Restrictions")), only("readOnly", "icons/eye.svg", phrase("No Changes (Read Only)")), only("comments", "icons/message.svg", phrase("Comments")), only("trackedChanges", "icons/git-diff.svg", phrase("Tracked Changes"))],
                )
                .short(phrase("Restrict")),
            ]),
        ]
    }

    /// Word's two pages of a table's, how it looks and how it is laid, in one.
    fn table_page(&self) -> Vec<Set<Self>> {
        let table = self.table_here();
        let look = table.map(|t| t.props.look.clone()).unwrap_or_default();
        let line = self.table_line();
        let border = |kind: &str, icon: &'static str, words: &'static str| row("table.borders", json!({"kind": kind, "width": line.width, "color": line.color.map(|c| c.hex()), "style": line.style.ooxml()}), icon, t(words));
        let has = |key: &str, icon: &'static str, words: &'static str, on: bool| row_on("table.look", json!({ key: !on }), icon, t(words), on);
        let at = self.session.sel.focus.path.cell();
        let here = table.zip(at.as_ref()).and_then(|(t, (_, r, _))| t.rows.get(*r)).map(|r| &r.props);
        let cell = table.zip(at.as_ref()).and_then(|(t, (_, r, c))| t.rows.get(*r)?.cells.get(*c)).map(|c| &c.props);
        let stood = table.and_then(|t| t.props.align).unwrap_or(Align::Left);
        let stand = |to: &str, icon: &'static str, words: &'static str, on: Align| row_on("table.properties", json!({ "align": to }), icon, t(words), stood == on);
        let turned = cell.map(|c| c.text_direction).unwrap_or_default();
        let turn = |value: &str, icon: &'static str, words: &'static str, on: TextDirection| row_on("table.textDirection", json!({ "value": value }), icon, t(words), turned == on);
        let sum = |of: &str, icon: &'static str, words: &'static str| row("table.formula", json!({ "formula": of }), icon, t(words));
        let (header, whole) = (here.is_some_and(|r| r.header), here.is_some_and(|r| r.cant_split));
        vec![
            set(Hue::Put, vec![
                does("word-row-above", "icons/row-insert-top.svg", phrase("Insert Row Above"), "table.insertRowAbove", json!({})),
                does("word-row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below"), "table.insertRowBelow", json!({})),
                does("word-col-left", "icons/column-insert-left.svg", phrase("Insert Column Left"), "table.insertColumnLeft", json!({})),
                does("word-col-right", "icons/column-insert-right.svg", phrase("Insert Column Right"), "table.insertColumnRight", json!({})),
                menu(
                    "word-table-gone",
                    "icons/trash.svg",
                    phrase("Delete"),
                    vec![
                        row("table.deleteRow", json!({}), "icons/row-remove.svg", t("Delete Row")),
                        row("table.deleteColumn", json!({}), "icons/column-remove.svg", t("Delete Column")),
                        row("table.deleteCells", json!({}), "icons/square.svg", t("Delete Cell")),
                        Entry::Rule,
                        row("table.deleteTable", json!({}), "icons/trash.svg", t("Delete Table")),
                    ],
                ),
            ]),
            set(Hue::Lay, vec![
                does("word-merge", "icons/merge-cells.svg", phrase("Merge Cells"), "table.merge", json!({})).live(self.cells().is_some()),
                menu("word-split", "icons/split-cells.svg", phrase("Split Cells"), [(2, "icons/columns-2.svg"), (3, "icons/columns-3.svg"), (4, "icons/columns-4.svg")].map(|(n, icon)| row("table.split", json!({ "columns": n }), icon, tf("{n} columns", &[("n", &n)]))).into_iter().chain([Entry::Rule]).chain([2, 3].map(|n| row("table.split", json!({ "rows": n }), "icons/layout-rows.svg", tf("{n} rows", &[("n", &n)])))).chain([Entry::Rule, Entry::choice("ask:split", "icons/split-cells.svg", t("Split Cells…"))]).collect()),
                does("word-table-part", "icons/separator-horizontal.svg", phrase("Split Table"), "table.splitTable", json!({})).live(at.as_ref().is_some_and(|(_, r, _)| *r > 0)),
            ].into_iter().chain(self.pen_tools()).collect()),
            set(Hue::Look, vec![
                call("word-table-style", "icons/palette.svg", phrase("Table Style"), Self::drop_table_styles),
                menu(
                    "word-look",
                    "icons/table-options.svg",
                    phrase("Table Style Options"),
                    vec![
                        has("headerRow", "icons/box-align-top.svg", phrase("Header Row"), look.header_row),
                        has("totalRow", "icons/box-align-bottom.svg", phrase("Total Row"), look.total_row),
                        has("bandedRows", "icons/layout-rows.svg", phrase("Banded Rows"), look.banded_rows),
                        Entry::Rule,
                        has("firstColumn", "icons/panel-left.svg", phrase("First Column"), look.first_column),
                        has("lastColumn", "icons/panel-right.svg", phrase("Last Column"), look.last_column),
                        has("bandedColumns", "icons/layout-columns.svg", phrase("Banded Columns"), look.banded_columns),
                    ],
                ),
                call("word-shade", "icons/paint-bucket.svg", phrase("Shading"), Self::drop_shading).face(Face::Color(cell.and_then(|c| c.shading).map(more::ink))),
                menu(
                    "word-borders",
                    "icons/border-all.svg",
                    phrase("Borders"),
                    vec![
                        border("all", "icons/border-all.svg", phrase("All Borders")),
                        border("outside", "icons/border-outer.svg", phrase("Outside Borders")),
                        border("inside", "icons/border-inner.svg", phrase("Inside Borders")),
                        border("none", "icons/border-none.svg", phrase("No Borders")),
                        Entry::Rule,
                        border("top", "icons/border-top.svg", phrase("Top Border")),
                        border("bottom", "icons/border-bottom.svg", phrase("Bottom Border")),
                        border("left", "icons/border-left.svg", phrase("Left Border")),
                        border("right", "icons/border-right.svg", phrase("Right Border")),
                    ]
                    .into_iter()
                    .chain(self.border_rows())
                    .collect(),
                )
                .kinds("word-table-line", phrase("Border Color and Width"), more::library(Self::drop_table_line)),
            ]),
            set(Hue::Text, vec![
                call("word-cell-align", self.cell_stands().map_or("icons/align-box-left-top.svg", |at| more::NINE[at].1), phrase("Cell Alignment"), Self::drop_cell_aligns),
                menu("word-cell-turn", "icons/text-orientation.svg", phrase("Text Direction"), vec![turn("horizontal", "icons/text-direction-ltr.svg", phrase("Horizontal"), TextDirection::Horizontal), turn("down", "icons/arrow-down.svg", phrase("Rotate All Text 90°"), TextDirection::Down), turn("up", "icons/arrow-up.svg", phrase("Rotate All Text 270°"), TextDirection::Up)]),
                call("word-cell-size", "icons/dimensions.svg", phrase("Cell Size…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Cell, Some("word-cell-size"), w, cx)),
                menu(
                    "word-fit",
                    "icons/arrow-autofit-width.svg",
                    phrase("AutoFit"),
                    vec![
                        row("table.autofit", json!({"mode": "contents"}), "icons/arrow-autofit-width.svg", t("AutoFit Contents")),
                        row("table.autofit", json!({"mode": "window"}), "icons/width-wide.svg", t("AutoFit Window")),
                        Entry::Rule,
                        row("table.distributeRows", json!({}), "icons/arrows-vertical.svg", t("Distribute Rows")),
                        row("table.distributeColumns", json!({}), "icons/arrows-horizontal.svg", t("Distribute Columns")),
                    ],
                ),
            ]),
            set(Hue::Data, vec![
                menu(
                    "word-sort",
                    "icons/sort-ascending.svg",
                    phrase("Sort"),
                    vec![
                        row("table.sort", json!({"column": self.column_here(), "header": look.header_row}), "icons/sort-ascending.svg", t("Sort Ascending")),
                        row("table.sort", json!({"column": self.column_here(), "header": look.header_row, "descending": true}), "icons/sort-descending.svg", t("Sort Descending")),
                    ],
                ),
                menu(
                    "word-table-sum",
                    "icons/math-function.svg",
                    phrase("Formula"),
                    vec![
                        sum("=SUM(ABOVE)", "icons/sum.svg", phrase("Sum of the Cells Above")),
                        sum("=SUM(LEFT)", "icons/sum.svg", phrase("Sum of the Cells to the Left")),
                        sum("=AVERAGE(ABOVE)", "icons/math-avg.svg", phrase("Average of the Cells Above")),
                        sum("=COUNT(ABOVE)", "icons/hash.svg", phrase("Count of the Cells Above")),
                    ],
                ),
                menu("word-table-text", "icons/text-wrap.svg", phrase("Convert to Text"), vec![row("table.toText", json!({"separator": "tab"}), "icons/arrow-bar-to-right.svg", t("Tabs|separator")), row("table.toText", json!({"separator": "comma"}), "icons/comma.svg", t("Commas"))]),
            ]),
            set(Hue::Plain, vec![
                menu(
                    "word-table-take",
                    "icons/select-all.svg",
                    phrase("Select"),
                    vec![row("table.selectCell", json!({}), "icons/square.svg", t("Select Cell")), row("table.selectRow", json!({}), "icons/table-row.svg", t("Select Row")), Entry::choice("table-column", "icons/rectangle-vertical.svg", t("Select Column")), row("table.selectTable", json!({}), "icons/insert-table.svg", t("Select Table"))],
                ),
                // What Word has in its box of the table's properties.
                menu(
                    "word-table-props",
                    "icons/adjustments-horizontal.svg",
                    phrase("Table Properties"),
                    vec![
                        Entry::Note(t("Table Alignment").into()),
                        stand("left", "icons/align-left.svg", phrase("Left"), Align::Left),
                        stand("center", "icons/align-center.svg", phrase("Center"), Align::Center),
                        stand("right", "icons/align-right.svg", phrase("Right"), Align::Right),
                        Entry::Rule,
                        row_on("table.repeatHeader", json!({}), "icons/box-align-top.svg", t("Repeat Header Rows"), header),
                        row_on("table.properties", json!({ "allowBreak": whole }), "icons/fold-vertical.svg", t("Allow Row to Break Across Pages"), !whole),
                        row_on("table.viewGridlines", json!({}), "icons/border-all.svg", t("View Gridlines"), self.session.view.table_gridlines),
                        Entry::Rule,
                        Entry::choice("ask:cell-air", "icons/box-padding.svg", t("Cell Margins…")),
                        Entry::choice("ask:table-alt", "icons/accessibility.svg", t("Alt Text…")),
                    ],
                ),
            ]),
        ]
    }

    fn equation_page(&self) -> Vec<Set<Self>> {
        macro_rules! parts {
            ($(($id:literal, $icon:literal, $words:expr, $of:literal)),+ $(,)?) => {
                vec![$(call($id, concat!("icons/", $icon, ".svg"), $words, |this: &mut Self, w, cx| this.drop_structures($id, $of, w, cx))),+]
            };
        }
        let display = self.equation_display();
        let latex = self.session.math_latex;
        vec![
            set(Hue::Put, parts![
                    ("word-eq-fraction", "math-fraction", phrase("Fraction|equation"), "fraction"),
                    ("word-eq-script", "superscript", phrase("Script|equation"), "script"),
                    ("word-eq-radical", "square-root-2", phrase("Radical"), "radical"),
                    ("word-eq-integral", "math-integral", phrase("Integral"), "integral"),
                    ("word-eq-sum", "sum", phrase("Large Operator"), "largeOperator"),
                    ("word-eq-bracket", "brackets", phrase("Bracket|equation"), "bracket"),
                    ("word-eq-function", "math-sin", phrase("Function"), "function"),
                    ("word-eq-accent", "math-accent", phrase("Accent|equation"), "accent"),
                    ("word-eq-limit", "math-limit", phrase("Limit and Log"), "limitLog"),
                    ("word-eq-operator", "math-equal-greater", phrase("Operator"), "operator"),
                    ("word-eq-matrix", "matrix", phrase("Matrix"), "matrix"),
                ]),
            set(Hue::Text, vec![
                call("word-eq-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols),
                call("word-eq-ready", "icons/book-open.svg", phrase("Built-In Equations"), Self::drop_ready),
            ]),
            set(Hue::Data, vec![
                does("word-eq-plain", "icons/typography.svg", phrase("Normal Text"), "equation.normalText", json!({})).lit(self.session.math_normal_text),
                menu(
                    "word-eq-form",
                    "icons/code.svg",
                    phrase("Convert|equation"),
                    vec![
                        row("equation.convert", json!({"to": "professional"}), "icons/math-function.svg", t("Professional")),
                        row("equation.convert", json!({"to": "linear"}), "icons/code.svg", t("Linear|equation")),
                        Entry::Rule,
                        row_on("equation.inputFormat", json!({"format": "unicode"}), "icons/keyboard.svg", t("Unicode"), !latex),
                        row_on("equation.inputFormat", json!({"format": "latex"}), "icons/keyboard.svg", t("LaTeX"), latex),
                    ],
                ),
                does("word-eq-display", if display { "icons/align-left.svg" } else { "icons/align-center.svg" }, if display { phrase("Change to Inline") } else { phrase("Change to Display") }, "equation.display", json!({ "value": !display })),
                does("word-eq-number", "icons/number-123.svg", phrase("Equation Number"), "equation.number", json!({})),
            ]),
            named(Hue::Plain, vec![does("word-eq-done", "icons/check.svg", phrase("Done (Esc)"), "equation.exit", json!({})).short(phrase("Done"))]),
        ]
    }

    fn header_page(&self) -> Vec<Set<Self>> {
        let footer = self.part_kind() == Some(PartKind::Footer);
        let s = self.section();
        let odd = self.session.doc.settings.even_odd_headers;
        let first = self.session.doc.sections().len() < 2;
        // The engine takes a number to start at away with every other choice, so each goes with it.
        let start = s.and_then(|s| s.page_num_start);
        let format = s.map(|s| s.page_num_format).unwrap_or_default();
        let counts = |of: &str, said: &'static str| row_on("layout.pageNumberFormat", json!({"format": of, "start": start}), "icons/number-123.svg", said, format.ooxml() == of);
        vec![
            beside(named(Hue::Lay, vec![
                does("word-hf-header", "icons/app-window.svg", phrase("Header"), "insert.editHeader", json!({})).lit(!footer),
                does("word-hf-footer", "icons/panel-bottom.svg", phrase("Footer"), "insert.editFooter", json!({})).lit(footer),
            ]), vec![
                call("word-hf-back", "icons/arrow-up.svg", phrase("Previous Section"), |this: &mut Self, _, cx| this.step_section(false, cx)).live(!first).reads(),
                call("word-hf-on", "icons/arrow-down.svg", phrase("Next Section"), |this: &mut Self, _, cx| this.step_section(true, cx)).live(!first).reads(),
            ]),
            named(Hue::Data, vec![
                menu(
                    "word-hf-number",
                    "icons/number-123.svg",
                    phrase("Page Number"),
                    vec![
                        row("insert.pageNumber", json!({"position": "current"}), "icons/number-123.svg", t("Page Number")),
                        row("insert.pageNumber", json!({"position": if footer { "bottom" } else { "top" }, "align": "center", "format": "x of y"}), "icons/number-123.svg", t("Page X of Y")),
                        Entry::Rule,
                        counts("decimal", "1, 2, 3"),
                        counts("lowerLetter", "a, b, c"),
                        counts("lowerRoman", "i, ii, iii"),
                        counts("upperRoman", "I, II, III"),
                        Entry::Rule,
                        row_on("layout.pageNumberFormat", json!({"format": format.ooxml(), "start": if start == Some(1) { None } else { Some(1) }}), "icons/refresh.svg", t("Start at 1"), start == Some(1)),
                    ],
                ),
                menu("word-hf-date", "icons/calendar.svg", phrase("Date & Time"), dates()),
                menu("word-hf-field", "icons/braces.svg", phrase("Field"), fields()),
                call("word-hf-picture", "icons/photo.svg", phrase("Insert Picture"), Self::ask_picture).short(phrase("Picture")),
            ]),
            named(Hue::Look, vec![menu(
                "word-hf-pages",
                "icons/adjustments-horizontal.svg",
                phrase("Options"),
                [
                    row_on("layout.differentFirstPage", json!({}), "icons/file.svg", t("Different First Page"), s.is_some_and(|s| s.title_page)),
                    row_on("layout.differentOddEven", json!({}), "icons/book-open.svg", t("Different Odd & Even Pages"), odd),
                ]
                .into_iter()
                .chain((!first).then(|| row("layout.linkToPrevious", json!({"footer": footer}), "icons/link.svg", t("Link to Previous"))))
                .chain([
                    Entry::choice("ask:edges", "icons/dimensions.svg", t("Distance from Edge…")),
                    Entry::Rule,
                    Entry::choice("header-gone", "icons/trash.svg", if footer { t("Remove Footer") } else { t("Remove Header") }),
                ])
                .collect(),
            )]),
            named(Hue::Plain, vec![call("word-hf-done", "icons/check.svg", phrase("Close Header and Footer (Esc)"), |this: &mut Self, _, cx| this.leave_header(cx)).short(phrase("Close"))]),
        ]
    }

    /// Into the same header or footer of the section before or after.
    fn step_section(&mut self, on: bool, cx: &mut Context<Self>) {
        let header = self.part_kind() != Some(PartKind::Footer);
        let layout = self.session.layout();
        let now = self.session.page_hint.min(layout.pages.len().saturating_sub(1));
        let of = |page: usize| layout.pages.get(page).map(|p| p.section);
        let here = of(now);
        let to = if on { (now..layout.pages.len()).find(|p| of(*p) != here) } else { (0..now).rev().find(|p| of(*p) != here).and_then(|p| (0..=p).find(|q| of(*q) == of(p))) };
        let Some(page) = to else { return };
        // A header comes with its page's top, all of it in view.
        self.go_to(
            header.then_some((page, 0.)),
            |this, cx| {
                this.enter_header(page, header, None, cx);
                true
            },
            cx,
        );
    }
}

/// Today, in each way it is written.
pub(super) fn dates() -> Vec<Entry> {
    ["MMMM d, yyyy", "d MMMM yyyy", "yyyy-MM-dd", "yyyy年M月d日"].into_iter().map(|how| row("insert.dateTime", json!({"format": how}), "icons/calendar.svg", wordcraft_engine::cmd::insert::format_date(how))).collect()
}

/// Where a page's number can stand.
fn page_numbers() -> Vec<Entry> {
    let at = |position: &str, align: &str, icon: &'static str, words: &'static str| row("insert.pageNumber", json!({"position": position, "align": align}), icon, t(words));
    vec![
        at("bottom", "left", "icons/align-box-left-bottom.svg", phrase("Bottom Left")),
        at("bottom", "center", "icons/align-box-center-bottom.svg", phrase("Bottom Center")),
        at("bottom", "right", "icons/align-box-right-bottom.svg", phrase("Bottom Right")),
        Entry::Rule,
        at("top", "left", "icons/align-box-left-top.svg", phrase("Top Left")),
        at("top", "center", "icons/align-box-center-top.svg", phrase("Top Center")),
        at("top", "right", "icons/align-box-right-top.svg", phrase("Top Right")),
        Entry::Rule,
        row("insert.pageNumber", json!({"position": "current"}), "icons/number-123.svg", t("Current Position")),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more;
    use serde_json::json;
    use wordcraft_doc::StoryRef;
    use wordcraft_engine::Session;

    /// What a file holds that nothing here shows goes back into it: a macro project whole, each kind of border and underline by its name, and Word's switches for older documents.
    #[test]
    fn a_file_keeps_what_is_not_shown() {
        use wordcraft_doc::props::{Border, BorderStyle, Borders, Underline};
        let mut s = Session::new(wordcraft_doc::Document::from_text("kept"));
        let macros = std::sync::Arc::new(b"a project of macros".to_vec());
        s.doc.passthrough.insert("word/vbaProject.bin".into(), macros.clone());
        let bytes = wordcraft_engine::io::save_bytes("a.docm", &s.doc).unwrap();
        let mut doc = wordcraft_engine::io::open_bytes("a.docm", &bytes).unwrap();
        assert_eq!(doc.passthrough.get("word/vbaProject.bin"), Some(&macros));

        doc.settings.compat_on = vec!["w:balanceSingleByteDoubleByteWidth".into(), "w:useFELayout".into()];
        doc.settings.compat_set = vec![("enableOpenTypeFeatures".into(), "http://schemas.microsoft.com/office/word".into(), "1".into())];
        let at = wordcraft_doc::Pos::body(0, 0);
        for name in ["dashSmallGap", "dotDotDash", "thinThickSmallGap", "thinThickThinLargeGap", "threeDEmboss", "doubleWave", "inset"] {
            let style = BorderStyle::from_ooxml(name);
            assert_eq!(style.ooxml(), name);
            doc.format_paragraphs(&at, &at, &|p| p.borders = Some(Borders::box_(Border { style, width: 1.5, color: None, space: 4.0 }))).unwrap();
            let read = wordcraft_docx::read(&wordcraft_docx::write(&doc).unwrap()).unwrap();
            assert_eq!(read.para_at(&at).unwrap().props.borders.unwrap().top.unwrap().style, style, "{name}");
            assert_eq!((&read.settings.compat_on, &read.settings.compat_set), (&doc.settings.compat_on, &doc.settings.compat_set));
        }
        for line in [Underline::DottedHeavy, Underline::DashLong, Underline::DotDotDashHeavy, Underline::WaveHeavy] {
            doc.format_range(&at, &wordcraft_doc::Pos::body(0, 4), &|c| c.underline = Some(line)).unwrap();
            let read = wordcraft_docx::read(&wordcraft_docx::write(&doc).unwrap()).unwrap();
            assert_eq!(read.para_at(&at).unwrap().props_at(1).underline, Some(line));
        }
    }

    /// The equation tools' icons are put together from their names, where the search for icons by their path sees none: five of them were gone and drew nothing.
    #[test]
    fn every_equation_tool_has_its_icon() {
        let page = include_str!("tools.rs").split("fn equation_page").nth(1).and_then(|p| p.split("set(Hue::Text").next()).unwrap();
        let named: Vec<&str> = page.lines().filter_map(|l| l.trim().strip_prefix("(\"word-eq-")).filter_map(|l| l.split('"').nth(2)).collect();
        assert!(named.len() > 9, "{named:?}");
        for icon in named {
            let path = format!("icons/{icon}.svg");
            assert!(crate::host::load(&path).or_else(|| icons::load(&path)).is_some(), "{icon}");
        }
    }

    /// A command misspelled does nothing when its tool is pressed, and says
    /// nothing either.
    #[test]
    fn every_command_named_is_one_of_the_engines() {
        let session = super::super::own::session(wordcraft_doc::Document::new());
        let mut seen = 0;
        for src in [include_str!("tools.rs"), include_str!("menus.rs"), include_str!("ask.rs"), include_str!("strip.rs"), include_str!("parts.rs"), include_str!("comments.rs"), include_str!("more.rs"), include_str!("ruler.rs"), include_str!("watermark.rs"), include_str!("views.rs"), include_str!("pens.rs"), include_str!("looks.rs"), include_str!("several.rs"), include_str!("aids.rs"), include_str!("mail.rs"), include_str!("shapes.rs"), include_str!("cases.rs"), include_str!("covers.rs"), include_str!("heads.rs"), include_str!("frames.rs"), include_str!("both.rs"), include_str!("bits.rs")] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for word in src.split('"').skip(1).step_by(2) {
                let Some((of, name)) = word.split_once('.') else { continue };
                let one = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic());
                if one(of) && one(name) && !name.starts_with("svg") && !["cutout", "diagram"].contains(&of) {
                    assert!(session.registry.get(word).is_some(), "the engine has no `{word}`");
                    seen += 1;
                }
            }
        }
        assert!(seen > 80, "only {seen} were read");
    }

    /// What is put in is in the file, and is there when it is opened again.
    #[test]
    fn what_is_put_in_is_saved_and_read_again() {
        let mut s = Session::new(wordcraft_doc::Document::from_text("Kilns\nThey are hot."));
        let mut run = |id: &str, with: serde_json::Value| s.run(id, &with).unwrap_or_else(|e| panic!("{id}: {e}"));
        run("caret.docStart", json!({}));
        run("styles.apply", json!({"style": "Heading 1"}));
        run("caret.docEnd", json!({}));
        run("references.citation", json!({"source": {"tag": "Rivera2021", "kind": "book", "author": "Rivera, Alex", "title": "Shared Spaces", "year": "2021"}}));
        run("references.citationStyle", json!({"style": "IEEE"}));
        run("text.newParagraph", json!({}));
        run("insert.equation", json!({"linear": "a/b"}));
        run("equation.exit", json!({}));
        run("text.newParagraph", json!({}));
        run("references.caption", json!({"label": "Figure", "text": "A kiln", "position": "below"}));
        run("caret.docEnd", json!({}));
        run("insert.crossReference", json!({"to": "heading", "target": "Kilns", "show": "text"}));
        run("references.footnote", json!({"text": "Very hot."}));
        run("insert.closeHeader", json!({}));
        run("caret.docEnd", json!({}));
        run("text.newParagraph", json!({}));
        run("references.bibliography", json!({"title": "References"}));
        run("references.toc", json!({"levels": 2, "title": "Contents"}));
        run("insert.pageNumber", json!({"position": "bottom", "align": "center"}));
        run("insert.closeHeader", json!({}));
        run("select.text", json!({"text": "hot"}));
        run("review.newComment", json!({"text": "How hot?"}));

        let bytes = wordcraft_docx::write(&s.doc).expect("it is written");
        crate::office_faces::leave("w all", "docx", &bytes);
        let doc = wordcraft_docx::read(&bytes).expect("it is read");
        let words = doc.plain_text(StoryRef::Body);
        for said in ["Contents", "Figure 1", "A kiln", "Shared Spaces"] {
            assert!(words.contains(said), "{said} is not in {words}");
        }
        let objects: Vec<_> = doc.para_paths(StoryRef::Body).iter().filter_map(|p| doc.para(StoryRef::Body, p)).flat_map(|p| p.objects.iter()).collect();
        assert!(objects.iter().any(|o| matches!(&**o, wordcraft_doc::InlineObject::Equation { linear, .. } if linear == "a/b")), "no equation");
        assert_eq!(doc.sources.len(), 1);
        assert_eq!(doc.settings.bib_style.as_deref(), Some("IEEE"));
        assert!(doc.comments.values().any(|c| doc.plain_text(StoryRef::Part(c.part)) == "How hot?"));
        assert!(doc.last_section.footers.default.is_some(), "no page number");
        assert!(doc.parts.values().any(|p| p.kind == wordcraft_doc::PartKind::Footnote));
    }

    /// A tool whose work the file does not hold is worse than no tool: what
    /// was done shows on the page, and is gone when the file is opened again.
    /// Each command here is run on a document, and the file it leaves must
    /// read differently from the one before it.
    #[test]
    fn the_work_of_every_tool_is_in_the_file() {
        const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let words: &[(&str, serde_json::Value)] = &[("select.text", json!({"text": "hot"}))];
        let end: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({}))];
        let table: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.table", json!({"rows": 3, "cols": 3})), ("text.insert", json!({"text": "b"}))];
        let picture: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.picture", json!({"data": DOT, "width": 90, "alt": "a"}))];
        let floating: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.picture", json!({"data": DOT, "width": 90, "alt": "a"})), ("arrange.wrap", json!({"wrap": "square"}))];
        let tight: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.picture", json!({"data": DOT, "width": 90, "alt": "a"})), ("arrange.wrap", json!({"wrap": "tight"}))];
        let boxed: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.textBox", json!({"text": "in it"})), ("caret.docEnd", json!({})), ("caret.left", json!({}))];
        let bent: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.wordArt", json!({"text": "Kilns", "transform": "textArchUp"}))];
        let marked: &[(&str, serde_json::Value)] = &[("select.text", json!({"text": "hot"})), ("insert.bookmark", json!({"name": "here"})), ("caret.docEnd", json!({}))];
        let equation: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.equation", json!({"linear": "a/b"}))];
        let shape: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.shape", json!({"kind": "rectangle"}))];
        let chart: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.chart", json!({"type": "column"})), ("caret.left", json!({}))];
        let diagram: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.smartArt", json!({"layout": "process"})), ("caret.left", json!({}))];
        let whole: &[(&str, serde_json::Value)] = &[("select.all", json!({}))];
        let two: &[(&str, serde_json::Value)] = &[("select.text", json!({"text": "ho"}))];
        let numbered: &[(&str, serde_json::Value)] = &[("select.text", json!({"text": "hot"})), ("para.numbering", json!({}))];
        let noted: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("references.footnote", json!({"text": "n"})), ("caret.docEnd", json!({}))];
        let sorting: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("text.insert", json!({"text": "\na\nb\nc"})), ("select.all", json!({}))];
        let second: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.table", json!({"rows": 3, "cols": 3})), ("caret.down", json!({}))];
        let bright: &[(&str, serde_json::Value)] = &[("caret.docEnd", json!({})), ("insert.picture", json!({"data": DOT, "width": 90, "alt": "a"})), ("picture.corrections", json!({"brightness": 20}))];
        let comment: &[(&str, serde_json::Value)] = &[("select.text", json!({"text": "hot"})), ("review.newComment", json!({"text": "How?"}))];
        let cases: Vec<(&[(&str, serde_json::Value)], &str, serde_json::Value)> = vec![
            (words, "format.bold", json!({})),
            (words, "format.italic", json!({})),
            (words, "format.underline", json!({})),
            (words, "format.strikethrough", json!({})),
            (words, "format.superscript", json!({})),
            (words, "format.subscript", json!({})),
            (words, "format.color", json!({"color": "AA2200"})),
            (words, "format.highlight", json!({"color": "yellow"})),
            (words, "format.font", json!({"name": "Georgia"})),
            (words, "format.size", json!({"size": 20})),
            (words, "insert.link", json!({"url": "https://example.com"})),
            (words, "para.align", json!({"value": "center"})),
            (words, "para.bullets", json!({})),
            (words, "para.numbering", json!({})),
            (words, "para.multilevel", json!({"kind": "legal"})),
            (words, "para.indent", json!({})),
            (words, "para.indents", json!({"left": 20, "right": 10, "firstLine": 12})),
            (words, "para.spacing", json!({"before": 9, "after": 17})),
            (words, "para.lineSpacing", json!({"value": 2.})),
            (words, "styles.apply", json!({"style": "Heading 2"})),
            (end, "insert.shape", json!({"kind": "ellipse"})),
            (end, "insert.textBox", json!({"text": "in it", "width": 160, "height": 60})),
            (end, "insert.dateTime", json!({"format": "M/d/yyyy"})),
            (end, "insert.horizontalLine", json!({})),
            (end, "insert.pageBreak", json!({})),
            (end, "insert.pageNumber", json!({"position": "current"})),
            (end, "insert.pageNumber", json!({"position": "top", "align": "center", "format": "x of y"})),
            (end, "layout.break", json!({"kind": "nextPage"})),
            (end, "layout.break", json!({"kind": "continuous"})),
            (end, "layout.break", json!({"kind": "column"})),
            (end, "layout.columns", json!({"count": 2})),
            (end, "layout.margins", json!({"top": 40, "bottom": 41, "left": 42, "right": 43})),
            (end, "layout.orientation", json!({"value": "landscape"})),
            (end, "layout.size", json!({"name": "A4"})),
            (end, "layout.lineNumbers", json!({"value": "continuous"})),
            (end, "layout.lineNumbers", json!({"value": "restartPage"})),
            (end, "layout.differentFirstPage", json!({})),
            (end, "layout.differentOddEven", json!({})),
            (end, "layout.pageNumberFormat", json!({"format": "lowerRoman"})),
            (end, "layout.pageNumberFormat", json!({"start": 1})),
            (end, "design.pageColor", json!({"color": "FFEEDD"})),
            (end, "design.pageBorders", json!({"kind": "box", "width": 1})),
            (end, "references.endnote", json!({"text": "Later."})),
            (end, "references.sources", json!({"add": {"tag": "R", "kind": "book", "author": "Rivera, Alex", "title": "Shared Spaces", "year": "2021"}})),
            (end, "references.citationStyle", json!({"style": "IEEE"})),
            (end, "review.trackChanges", json!({})),
            (table, "table.style", json!({"style": "Plain Table 1"})),
            (table, "table.look", json!({"headerRow": false})),
            (table, "table.look", json!({"totalRow": true})),
            (table, "table.look", json!({"bandedRows": false})),
            (table, "table.look", json!({"firstColumn": false})),
            (table, "table.shading", json!({"color": "DDEEFF"})),
            (table, "table.borders", json!({"kind": "none"})),
            (table, "table.borders", json!({"kind": "inside", "width": 1.0, "color": "AA2200"})),
            (table, "table.borders", json!({"kind": "left", "width": 2.0, "color": null})),
            (table, "table.look", json!({"lastColumn": true})),
            (table, "table.look", json!({"bandedColumns": true})),
            (table, "table.split", json!({"columns": 4})),
            (table, "table.split", json!({"columns": 2})),
            (table, "table.split", json!({"rows": 2})),
            (table, "table.borders", json!({"kind": "all", "width": 1.0, "color": null, "style": "double"})),
            (table, "table.style", json!({"style": "GridTable4-Accent2"})),
            (end, "design.watermark", json!({"text": "DRAFT"})),
            (end, "design.watermark", json!({"data": DOT})),
            (chart, "arrange.wrap", json!({"wrap": "square"})),
            (chart, "arrange.position", json!({"preset": "topRight"})),
            (diagram, "arrange.wrap", json!({"wrap": "behindText"})),
            (floating, "arrange.align", json!({"value": "bottom", "to": "page"})),
            (floating, "arrange.order", json!({"to": "back"})),
            (table, "table.repeatHeader", json!({})),
            (table, "table.autofit", json!({"mode": "contents"})),
            (table, "table.insertRowBelow", json!({})),
            (table, "table.deleteColumn", json!({})),
            (picture, "object.altText", json!({"text": "A kiln at dusk"})),
            (picture, "arrange.bounds", json!({"width": 44, "height": 33})),
            (picture, "arrange.rotate", json!({"direction": "right"})),
            (picture, "arrange.rotate", json!({"direction": "flipHorizontal"})),
            (picture, "arrange.wrap", json!({"wrap": "square"})),
            (picture, "arrange.wrap", json!({"wrap": "topAndBottom"})),
            (picture, "arrange.wrap", json!({"wrap": "behindText"})),
            (picture, "arrange.wrap", json!({"wrap": "inFrontOfText"})),
            (floating, "arrange.align", json!({"value": "right"})),
            (floating, "arrange.bounds", json!({"x": 100, "y": 200})),
            (equation, "equation.display", json!({"value": true})),
            (equation, "equation.number", json!({})),
            (equation, "equation.convert", json!({"to": "linear"})),
            (equation, "equation.insertStructure", json!({"linear": "x^2"})),
            (equation, "equation.insertSymbol", json!({"char": "π"})),
            (comment, "review.reply", json!({"text": "Very."})),
            (comment, "review.resolveComment", json!({})),

            // The rows under the first.
            (words, "format.doubleUnderline", json!({})),
            (words, "format.underline", json!({"style": "wave"})),
            (words, "format.doubleStrikethrough", json!({})),
            (words, "format.allCaps", json!({})),
            (words, "format.smallCaps", json!({})),
            (words, "format.hidden", json!({})),
            (words, "format.growFont", json!({})),
            (words, "format.shrinkFont", json!({})),
            (words, "format.changeCase", json!({"mode": "upper"})),
            (words, "format.spacing", json!({"points": 1})),
            (words, "format.scale", json!({"percent": 150})),
            (words, "format.position", json!({"points": 3})),
            (words, "format.shading", json!({"color": "DDEEFF"})),
            (words, "format.border", json!({})),
            (words, "format.outline", json!({})),
            (words, "format.shadow", json!({})),
            (words, "format.emboss", json!({})),
            (words, "format.engrave", json!({})),
            (two, "format.enclose", json!({"shape": "circle"})),
            (words, "format.phonetic", json!({"ruby": "ho"})),
            (words, "format.textEffects", json!({"style": "outlined"})),
            (words, "format.textEffects", json!({"style": "gradient"})),
            (words, "format.textEffects", json!({"style": "shadowed"})),
            (words, "format.textEffects", json!({"style": "glowing"})),
            (words, "format.textEffects", json!({"style": "reflected"})),
            (words, "para.bullets", json!({"kind": "➢"})),
            (words, "para.numbering", json!({"kind": "upperLetter"})),
            (words, "para.numbering", json!({"kind": "numberedParen"})),
            (words, "para.numbering", json!({"kind": "lowerRoman"})),
            (words, "list.define", json!({"levels": [{"format": "upperRoman", "text": "%1."}]})),
            (words, "list.define", json!({"levels": [{"format": "chineseCounting", "text": "%1、"}]})),
            (words, "para.defineBullet", json!({"char": "✓"})),
            (words, "para.multilevel", json!({"kind": "outline"})),
            (words, "para.distribute", json!({})),
            (words, "para.hangingIndent", json!({})),
            (words, "para.rtl", json!({})),
            (words, "para.shading", json!({"color": "DDEEFF"})),
            (words, "para.borders", json!({"kind": "all"})),
            (words, "para.borders", json!({"kind": "bottom", "width": 1, "style": "double"})),
            (words, "para.borders", json!({"kind": "horizontalLine"})),
            (sorting, "para.sort", json!({"descending": true})),
            (whole, "list.define", more::levels_json("headings").unwrap()),
            (words, "para.keepNext", json!({})),
            (words, "para.keepLines", json!({})),
            (words, "para.pageBreakBefore", json!({})),
            (words, "para.widowControl", json!({})),
            (words, "para.tabs", json!({"set": [{"pos": 100, "align": "right", "leader": "dot"}]})),
            (words, "para.outlineLevel", json!({"level": 2})),
            (words, "para.moveUp", json!({})),
            (words, "styles.create", json!({"name": "Mine", "fromSelection": true})),
            (words, "styles.updateToMatch", json!({})),
            (end, "insert.blankPage", json!({})),
            (end, "insert.coverPage", json!({})),
            (end, "insert.bookmark", json!({"name": "here"})),
            (end, "insert.field", json!({"instr": "NUMPAGES"})),
            (end, "insert.field", json!({"instr": "AUTHOR"})),
            (end, "insert.dropCap", json!({})),
            (end, "insert.dropCap", json!({"kind": "margin"})),
            (end, "insert.wordArt", json!({"text": "Kilns", "style": "gradient"})),
            (end, "insert.chart", json!({"type": "bar"})),
            (end, "insert.smartArt", json!({"layout": "process"})),
            (end, "insert.smartArt", json!({"layout": "hierarchy"})),
            (end, "insert.docProperty", json!({"name": "title"})),
            (end, "insert.signatureLine", json!({})),
            (end, "table.quick", json!({"name": "calendar"})),
            (end, "text.nbsp", json!({})),
            (end, "text.nbHyphen", json!({})),
            (end, "text.optionalHyphen", json!({})),
            (end, "text.emDash", json!({})),
            (end, "design.theme", json!({"name": "Atelier"})),
            (end, "design.themeFonts", json!({"heading": "Georgia", "body": "Georgia"})),
            (end, "design.themeColors", json!({"name": "Atelier"})),
            (end, "design.styleSet", json!({"name": "lines"})),
            (end, "design.paragraphSpacing", json!({"value": "open"})),
            (end, "layout.hyphenation", json!({"value": true})),
            (end, "layout.verticalAlign", json!({"value": "center"})),
            (end, "layout.textDirection", json!({"value": "down"})),
            (end, "layout.documentGrid", json!({"type": "lines"})),
            (end, "layout.columns", json!({"preset": "left", "count": 2})),
            (end, "layout.columns", json!({"count": 2, "separator": true})),
            (end, "layout.break", json!({"kind": "evenPage"})),
            (end, "layout.break", json!({"kind": "oddPage"})),
            (words, "references.addText", json!({"level": 1})),
            (words, "references.markEntry", json!({"entry": "hot"})),
            (end, "references.index", json!({})),
            (end, "references.noteOptions", json!({"kind": "footnote", "numFmt": "lowerRoman"})),
            (end, "references.noteOptions", json!({"kind": "footnote", "pos": "beneathText"})),
            (words, "review.language", json!({"lang": "fr-FR"})),
            (words, "review.language", json!({"noProof": true})),
            (end, "review.restrict", json!({"mode": "readOnly"})),
            (table, "table.toText", json!({"separator": "tab"})),
            (words, "table.fromText", json!({"separator": "comma"})),
            (table, "table.formula", json!({"formula": "=SUM(ABOVE)"})),
            (table, "table.deleteCells", json!({})),
            (second, "table.splitTable", json!({})),
            (table, "table.textDirection", json!({})),
            (table, "table.columnWidth", json!({"width": 50})),
            (table, "table.rowHeight", json!({"height": 50})),
            (table, "table.cellMargins", json!({"top": 5, "left": 9, "bottom": 5, "right": 9})),
            (table, "table.properties", json!({"align": "center"})),
            (table, "table.properties", json!({"align": "right"})),
            (table, "table.properties", json!({"allowBreak": false})),
            (table, "table.altText", json!({"text": "a table"})),
            (tight, "arrange.moveWithText", json!({"value": false})),
            (picture, "arrange.wrap", json!({"wrap": "tight"})),
            (picture, "picture.corrections", json!({"sharpen": -40})),
            (picture, "picture.change", json!({"data": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQSlsFAAHgATONopnaAAAAAElFTkSuQmCC"})),
            (boxed, "shape.textDirection", json!({"dir": "wordArtVert"})),
            (boxed, "shape.alignText", json!({"anchor": "ctr"})),
            (boxed, "wordArt.style", json!({"style": "gradient"})),
            (boxed, "wordArt.textFill", json!({"fill": "AA2200"})),
            (boxed, "wordArt.textFill", json!({"fill": "none"})),
            (boxed, "wordArt.textOutline", json!({"color": "AA2200", "width": 2})),
            (boxed, "wordArt.textOutline", json!({"color": "AA2200"})),
            (bent, "wordArt.transform", json!({"preset": "none"})),
            (marked, "insert.crossReference", json!({"to": "bookmark", "target": "here"})),
            (end, "layout.lineNumbers", json!({"value": "restartSection"})),
            (end, "layout.pageNumberFormat", json!({"format": "lowerRoman", "start": 1})),
            (end, "design.pageBorders", json!({"kind": "box", "width": 0.75, "style": "double", "applyTo": "document"})),
            (end, "references.noteOptions", json!({"kind": "footnote", "numRestart": "eachSect"})),
            (end, "references.noteOptions", json!({"kind": "endnote", "numFmt": "decimal"})),
            (end, "references.noteOptions", json!({"kind": "endnote", "pos": "sectEnd"})),
            (picture, "picture.crop", json!({"left": 10, "top": 10})),
            (picture, "picture.corrections", json!({"brightness": 20})),
            (picture, "picture.color", json!({"mode": "grayscale"})),
            (picture, "picture.effects", json!({"effect": "blur"})),
            (picture, "picture.border", json!({"color": "AA2200", "width": 2})),
            (picture, "picture.style", json!({"style": "rounded"})),
            (picture, "picture.style", json!({"style": "shadow"})),
            (picture, "picture.style", json!({"style": "thickFrame"})),
            (bright, "picture.reset", json!({})),
            (floating, "arrange.position", json!({"preset": "topRight"})),
            (floating, "arrange.wrapText", json!({"side": "left"})),
            (shape, "shape.fill", json!({"color": "AA2200"})),
            (shape, "shape.outline", json!({"color": "AA2200", "width": 2})),
            (shape, "shape.effects", json!({"shadow": "offsetBottom"})),
            (shape, "shape.effects", json!({"glow": 8})),
            (shape, "shape.change", json!({"kind": "ellipse"})),
            (shape, "shape.change", json!({"kind": "cloudCallout"})),
            (shape, "shape.words", json!({})),
            (chart, "picture.size", json!({"width": 200, "height": 120})),
            (diagram, "picture.size", json!({"width": 200, "height": 120})),
            (picture, "picture.size", json!({"width": 44, "height": 33})),
            (end, "layout.size", json!({"width": 498.9, "height": 708.7})),
            (chart, "chart.type", json!({"type": "line"})),
            (chart, "chart.title", json!({"text": "Kilns"})),
            (chart, "chart.legend", json!({})),
            (chart, "chart.dataLabels", json!({})),
            (chart, "chart.editData", json!({"data": {"categories": ["a"], "series": [{"name": "s", "values": [1.]}]}})),
            (diagram, "smartArt.addShape", json!({"text": "n"})),
            (diagram, "smartArt.items", json!({"items": ["a", "b"]})),
            (diagram, "smartArt.layout", json!({"layout": "cycle"})),
            (diagram, "smartArt.colors", json!({"variant": "accent2"})),
            (end, "insert.shape", json!({"kind": "heart"})),
            (end, "insert.shape", json!({"kind": "star"})),
            (comment, "review.deleteComment", json!({"all": true})),
            (picture, "picture.transparency", json!({"percent": 40})),
            (picture, "picture.style", json!({"style": "softEdge"})),
            (picture, "arrange.rotation", json!({"degrees": 20})),
            (numbered, "para.setNumberingValue", json!({"value": 4})),
            (noted, "references.convertNotes", json!({"to": "endnote"})),
        ];
        // Every place of the nine in a cell and on a page, and every bend.
        let cases = cases.into_iter().chain(more::NINE.iter().flat_map(|(at, ..)| [(table, "table.cellAlign", json!({ "value": more::in_cell(at) })), (floating, "arrange.position", json!({ "preset": at }))])).chain(["textArchUp", "textCircle", "textWave1", "textSlantUp", "textSlantDown", "textInflate"].map(|bend| (boxed, "wordArt.transform", json!({ "preset": bend }))));
        let read = |s: &Session| serde_json::to_value(wordcraft_docx::read(&wordcraft_docx::write(&s.doc).expect("written")).expect("read")).expect("a value");
        let mut lost = Vec::new();
        for (before, id, with) in cases {
            let mut s = super::super::own::session(wordcraft_doc::Document::from_text("Kilns\nThey are hot."));
            for (id, with) in before {
                s.run(id, with).unwrap_or_else(|e| panic!("{id}: {e}"));
            }
            let (was, file) = (s.doc.clone(), read(&s));
            let mut with = with;
            if id == "review.reply" {
                with["id"] = json!(s.doc.comments.keys().next().expect("a comment"));
            }
            if let Err(e) = s.run(id, &with) {
                lost.push(format!("{id} {with}: {e}"));
            } else if s.doc == was {
                lost.push(format!("{id} {with}: does nothing"));
            } else if read(&s) == file {
                lost.push(format!("{id} {with}: is not in the file"));
            } else {
                crate::office_faces::leave(&format!("w {} {id} {with}", before.len()), "docx", &wordcraft_docx::write(&s.doc).unwrap());
            }
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    }
}
