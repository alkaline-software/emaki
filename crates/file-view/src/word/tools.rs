//! What a Word document's tools are, page by page: writing, putting things
//! in, the paper, what is referred to, what is said about it, and what is
//! done to the thing the caret is in. The first row of each page is here,
//! what is asked for less is in `more.rs`, and `ribbon.rs` draws both.
//!
//! What is left out is left out on purpose: letters made from a list of
//! addresses, a program's own controls in a page, and what the file cannot
//! keep.

use wordcraft_doc::props::Align;
use wordcraft_doc::PartKind;
use wordcraft_engine::cmd::{format, lists, objects};

use super::*;
use crate::menu::Entry;
use crate::office_ui::Card;
use crate::ribbon::{call, does, menu, row, row_on, set, Face, Hue, Kept, Ribbon, Set};

/// A page of the tools. The last is the thing's the caret is in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Home,
    Insert,
    Design,
    Layout,
    References,
    Review,
    View,
    Here,
}

pub(super) const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Home, "icons/pencil.svg", phrase("Home")),
    (Tab::Insert, "icons/insert.svg", phrase("Insert")),
    (Tab::Design, "icons/palette.svg", phrase("Design")),
    (Tab::Layout, "icons/ruler-2.svg", phrase("Layout")),
    (Tab::References, "icons/quote.svg", phrase("References")),
    (Tab::Review, "icons/message.svg", phrase("Review")),
    (Tab::View, "icons/eye.svg", phrase("View")),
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
}

impl Here {
    /// One thing chosen whole, drawn larger and moved by its corners.
    pub(super) fn drawn(self) -> bool {
        matches!(self, Here::Picture | Here::Shape | Here::Chart | Here::Diagram)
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
        }
    }

    /// Its page is turned to as the caret goes in: nothing on the others
    /// is about it. A table is written in as the page is, so its page
    /// waits to be asked for.
    fn turns(self) -> bool {
        self != Here::Table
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
    const THINGS: &'static [&'static str] = &[phrase("Table"), phrase("Equation"), phrase("Header"), phrase("Footer"), phrase("Picture"), phrase("Shape"), phrase("Chart"), phrase("Diagram")];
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
            Tab::Home => and(self.home(), self.home_more()),
            Tab::Insert => and(self.insert(), self.insert_more()),
            Tab::Design => self.design_page(),
            Tab::Layout => and(self.layout_page(), self.layout_more()),
            Tab::References => and(self.references(), self.references_more()),
            Tab::Review => and(self.review(), self.review_more()),
            Tab::View => self.view_page(),
            Tab::Here => match self.here() {
                Some(Here::Table) => and(self.table_page(), self.table_more()),
                Some(Here::Equation) => self.equation_page(),
                Some(Here::Header) => self.header_page(),
                Some(Here::Picture) => and(self.picture_page(), self.picture_more()),
                Some(Here::Shape) => and(self.shape_more(), self.picture_page()),
                Some(Here::Chart) => and(self.chart_more(), self.picture_page()),
                Some(Here::Diagram) => and(self.diagram_more(), self.picture_page()),
                None => Vec::new(),
            },
        }
    }

    fn history(&self) -> Set<Self> {
        set(Hue::Plain, vec![
            does("word-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), "edit.undo", json!({})).live(self.session.can_undo()),
            does("word-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), "edit.redo", json!({})).live(self.session.can_redo()),
        ])
    }
}

fn and<V>(mut first: Vec<Set<V>>, then: Vec<Set<V>>) -> Vec<Set<V>> {
    first.extend(then);
    first
}

impl WordPane {
    pub(super) fn part_kind(&self) -> Option<PartKind> {
        self.kind_of(self.session.sel.focus.story)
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
                _ => Here::Picture,
            });
        }
        if self.in_table() {
            return Some(Here::Table);
        }
        self.in_header().then_some(Here::Header)
    }

    /// The page of tools goes with the caret: to an equation's, a header's
    /// or a picture's as it goes into one, and back as it leaves.
    pub(super) fn follow(&mut self) {
        let here = self.here();
        if here != self.was_here {
            self.was_here = here;
            let turns = self.turns_to_own(here.map(Here::turns));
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
                    call("word-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(words("font"), 104.)),
                    call("word-size", "icons/a-large-small.svg", phrase("Size"), Self::drop_sizes).face(Face::Words(size, 56.)),
                ]),
            set(Hue::Text, vec![
                    does("word-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "format.bold", json!({})).lit(on("bold")),
                    does("word-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "format.italic", json!({})).lit(on("italic")),
                    does("word-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "format.underline", json!({})).lit(on("underline")).kinds("word-underline-kinds", phrase("Kinds of Underline"), more::library(|this, w, cx| this.drop_lines("word-underline-kinds", w, cx))),
                    call("word-ink", "icons/text-color.svg", phrase("Text Color"), |this: &mut Self, w, cx| this.drop_colors(false, w, cx)).face(Face::Color(color("color").or(Some(gpui::black())))),
                    call("word-marker", "icons/highlight.svg", phrase("Highlight"), |this: &mut Self, w, cx| this.drop_colors(true, w, cx)).face(Face::Color(color("highlight"))),
                    does("word-strike", "icons/strikethrough.svg", phrase("Strikethrough"), "format.strikethrough", json!({})).lit(on("strike")),
                    does("word-super", "icons/superscript.svg", phrase("Superscript"), "format.superscript", json!({})).lit(on("superscript")),
                    does("word-sub", "icons/subscript.svg", phrase("Subscript"), "format.subscript", json!({})).lit(on("subscript")),
                    call("word-paint", "icons/brush.svg", phrase("Format Painter"), Self::take_brush).lit(self.session.painter.is_some()),
                    does("word-clear", "icons/eraser.svg", phrase("Clear Formatting"), "format.clear", json!({})),
                ]),
            set(Hue::Lay, vec![
                    does("word-left", "icons/align-left.svg", phrase("Align left (⌘L)"), "para.align", json!({"value": "left"})).lit(matches!(align, None | Some(Align::Left))),
                    does("word-center", "icons/align-center.svg", phrase("Center (⌘E)"), "para.align", json!({"value": "center"})).lit(align == Some(Align::Center)),
                    does("word-right", "icons/align-right.svg", phrase("Align right (⌘R)"), "para.align", json!({"value": "right"})).lit(align == Some(Align::Right)),
                    does("word-justify", "icons/align-justified.svg", phrase("Justify (⌘J)"), "para.align", json!({"value": "justify"})).lit(align == Some(Align::Justify)),
                    call("word-spacing", "icons/line-height.svg", phrase("Line Spacing"), Self::drop_spacing),
                ]),
            set(Hue::Lay, vec![
                    does("word-bullets", "icons/list-bullets.svg", phrase("Bullets"), "para.bullets", json!({})).lit(list == Some(true)).kinds("word-bullet-kinds", phrase("Kinds of Bullet"), more::library(Self::drop_bullets)),
                    does("word-numbers", "icons/list-numbers.svg", phrase("Numbering"), "para.numbering", json!({})).lit(list == Some(false)).kinds("word-number-kinds", phrase("Kinds of Number"), more::library(Self::drop_numbers)),
                    call("word-multilevel", "icons/list-tree.svg", phrase("Multilevel List"), Self::drop_levels),
                    does("word-outdent", "icons/indent-decrease.svg", phrase("Decrease indent"), "para.outdent", json!({})),
                    does("word-indent", "icons/indent-increase.svg", phrase("Increase indent"), "para.indent", json!({})),
                ]),
        ]
    }

    fn insert(&self) -> Vec<Set<Self>> {
        let shape = |kind: &str, icon: &'static str, words: &'static str| row("insert.shape", json!({"kind": kind}), icon, t(words));
        vec![
            set(Hue::Put, vec![
                call("word-table", "icons/insert-table.svg", phrase("Insert Table"), |this: &mut Self, w, cx| this.drop("word-table", Card::Table(8, 10), w, cx)).short(phrase("Table")),
                call("word-picture", "icons/photo.svg", phrase("Insert Picture"), Self::ask_picture).short(phrase("Picture")),
                does("word-box", "icons/square-letter-a.svg", phrase("Text Box"), "insert.textBox", json!({"text": "", "width": 160, "height": 60})),
                menu(
                    "word-shape",
                    "icons/shapes.svg",
                    phrase("Shape"),
                    vec![
                        shape("rectangle", "icons/square.svg", phrase("Rectangle")),
                        shape("roundedRectangle", "icons/squircle.svg", phrase("Rounded Rectangle")),
                        shape("ellipse", "icons/circle.svg", phrase("Ellipse")),
                        shape("triangle", "icons/triangle.svg", phrase("Triangle")),
                        shape("diamond", "icons/square-rotated.svg", phrase("Diamond")),
                        shape("star", "icons/star.svg", phrase("Star")),
                        shape("heart", "icons/heart.svg", phrase("Heart")),
                        shape("line", "icons/minus.svg", phrase("Line")),
                        shape("arrow", "icons/arrow-right.svg", phrase("Arrow")),
                    ],
                ),
                call("word-link", "icons/link.svg", phrase("Link (⌘K)"), Self::ask_link),
            ]),
            set(Hue::Data, vec![
                does("word-equation", "icons/equation.svg", phrase("Equation"), "insert.equation", json!({})),
                call("word-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols),
                menu("word-date", "icons/calendar.svg", phrase("Date"), dates()),
            ]),
            set(Hue::Lay, vec![
                does("word-header", "icons/app-window.svg", phrase("Header"), "insert.editHeader", json!({})),
                does("word-footer", "icons/panel-bottom.svg", phrase("Footer"), "insert.editFooter", json!({})),
                menu("word-number", "icons/number-123.svg", phrase("Page Number"), page_numbers()),
            ]),
            set(Hue::Look, vec![
                does("word-newpage", "icons/page-break.svg", phrase("Page Break"), "insert.pageBreak", json!({})),
                does("word-rule", "icons/minus.svg", phrase("Horizontal Line"), "insert.horizontalLine", json!({})),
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
        vec![
            set(Hue::Lay, vec![
                menu(
                    "word-margins",
                    "icons/box-margin.svg",
                    phrase("Margins"),
                    vec![
                        row_on("layout.margins", json!({"preset": "normal"}), "icons/width-middle.svg", t("Normal Margins"), margins("normal")),
                        row_on("layout.margins", json!({"preset": "narrow"}), "icons/width-wide.svg", t("Narrow Margins"), margins("narrow")),
                        row_on("layout.margins", json!({"preset": "moderate"}), "icons/width-middle.svg", t("Moderate Margins"), margins("moderate")),
                        row_on("layout.margins", json!({"preset": "wide"}), "icons/width-narrow.svg", t("Wide Margins"), margins("wide")),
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
                menu("word-paper", "icons/dimensions.svg", phrase("Paper Size"), PAPERS.iter().map(|(name, w, h)| row_on("layout.size", json!({"name": name}), "icons/file.svg", if *name == "Letter" { t("US Letter").to_string() } else { name.to_string() }, is(*w, *h))).collect()),
                menu(
                    "word-columns",
                    "icons/columns-2.svg",
                    phrase("Columns"),
                    vec![
                        row_on("layout.columns", json!({"count": 1}), "icons/file-text.svg", t("One Column"), columns == 1),
                        row_on("layout.columns", json!({"count": 2}), "icons/columns-2.svg", t("Two Columns"), columns == 2),
                        row_on("layout.columns", json!({"count": 3}), "icons/columns-3.svg", t("Three Columns"), columns == 3),
                        Entry::Rule,
                        row("layout.columns", json!({"count": 2, "preset": "left"}), "icons/layout-sidebar.svg", t("Narrow Left")),
                        row("layout.columns", json!({"count": 2, "preset": "right"}), "icons/layout-sidebar-right.svg", t("Narrow Right")),
                        row_on("layout.columns", json!({"count": columns.max(2), "separator": !s.is_some_and(|s| s.columns.separator)}), "icons/separator-vertical.svg", t("Line Between"), s.is_some_and(|s| s.columns.separator)),
                    ],
                ),
            ]),
            set(Hue::Text, vec![
                menu(
                    "word-breaks",
                    "icons/page-break.svg",
                    phrase("Breaks"),
                    vec![
                        row("layout.break", json!({"kind": "page"}), "icons/page-break.svg", t("Page Break")),
                        row("layout.break", json!({"kind": "column"}), "icons/columns-2.svg", t("Column Break")),
                        Entry::Rule,
                        row("layout.break", json!({"kind": "nextPage"}), "icons/section.svg", t("Section, Next Page")),
                        row("layout.break", json!({"kind": "continuous"}), "icons/section.svg", t("Section, Same Page")),
                        row("layout.break", json!({"kind": "evenPage"}), "icons/section.svg", t("Section, Next Even Page")),
                        row("layout.break", json!({"kind": "oddPage"}), "icons/section.svg", t("Section, Next Odd Page")),
                    ],
                ),
                call("word-para", "icons/line-height.svg", phrase("Paragraph…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Paragraph, Some("word-para"), w, cx)).short(phrase("Paragraph")),
                menu(
                    "word-lines",
                    "icons/list-numbers.svg",
                    phrase("Line Numbers"),
                    vec![
                        row("layout.lineNumbers", json!({"value": "none"}), "icons/ban.svg", t("None")),
                        row("layout.lineNumbers", json!({"value": "continuous"}), "icons/list-numbers.svg", t("Continuous")),
                        row("layout.lineNumbers", json!({"value": "restartPage"}), "icons/file.svg", t("Restart Each Page")),
                    ],
                )
                .short(phrase("Line Numbers")),
            ]),
        ]
    }

    fn references(&self) -> Vec<Set<Self>> {
        let toc = self.has_toc();
        let levels = |n: u8| row("references.toc", json!({"levels": n, "title": t("Contents")}), "icons/list-tree.svg", tf(if n == 1 { phrase("{n} level") } else { phrase("{n} levels") }, &[("n", &n.to_string())]));
        let mut contents = vec![levels(1), levels(2), levels(3), levels(4)];
        if toc {
            contents.insert(0, row("references.updateToc", json!({}), "icons/refresh.svg", t("Update Contents")));
            contents.insert(1, row("references.removeToc", json!({}), "icons/trash.svg", t("Remove Contents")));
            contents.insert(2, Entry::Rule);
        }
        let mut cite: Vec<Entry> = self.session.doc.sources.iter().map(|s| row("references.citation", json!({"tag": s.tag}), "icons/quote.svg", ask::source_name(s))).collect();
        if !cite.is_empty() {
            cite.push(Entry::Rule);
        }
        cite.push(Entry::choice("ask:source", "icons/plus.svg", t("New Source…")));
        let sources = self.session.doc.sources.iter().enumerate().map(|(i, s)| Entry::choice(format!("ask:source:{i}"), "icons/pencil.svg", ask::source_name(s))).collect::<Vec<_>>();
        let caption = |label: &'static str, words: &'static str, icon: &'static str| Entry::choice(format!("ask:caption:{label}"), icon, t(words));
        let figures = |label: &'static str, words: &'static str, icon: &'static str| row("references.tableOfFigures", json!({"label": label}), icon, t(words));
        vec![
            set(Hue::Lay, vec![menu("word-toc", "icons/list-tree.svg", phrase("Table of Contents"), contents).short(phrase("Contents"))]),
            set(Hue::Text, vec![
                does("word-footnote", "icons/asterisk.svg", phrase("Footnote"), "references.footnote", json!({})),
                does("word-endnote", "icons/notes.svg", phrase("Endnote"), "references.endnote", json!({})),
            ]),
            set(Hue::Put, vec![
                menu("word-cite", "icons/quote.svg", phrase("Citation"), cite),
                menu("word-sources", "icons/books.svg", phrase("Edit Sources"), sources).live(!self.session.doc.sources.is_empty()),
                call("word-cite-style", "icons/typography.svg", phrase("Citation Style"), Self::drop_cite_styles).face(Face::Words(self.session.bib_style.clone(), 104.)),
                does("word-bibliography", "icons/book-open.svg", phrase("Bibliography"), "references.bibliography", json!({"title": t("References")})).live(!self.session.doc.sources.is_empty()),
            ]),
            set(Hue::Data, vec![
                menu("word-caption", "icons/text-caption.svg", phrase("Caption"), vec![caption("Figure", phrase("Figure"), "icons/photo.svg"), caption("Table", phrase("Table"), "icons/insert-table.svg"), caption("Equation", phrase("Equation"), "icons/equation.svg")]),
                call("word-cross", "icons/arrow-ramp-right-2.svg", phrase("Cross-reference"), Self::drop_targets),
                menu("word-figures", "icons/list-details.svg", phrase("Table of Figures"), vec![figures("Figure", phrase("Figures"), "icons/photo.svg"), figures("Table", phrase("Tables"), "icons/insert-table.svg"), figures("Equation", phrase("Equations"), "icons/equation.svg")]),
            ]),
            set(Hue::Plain, vec![call("word-refresh", "icons/refresh.svg", phrase("Update All"), Self::update_all)]),
        ]
    }

    fn review(&self) -> Vec<Set<Self>> {
        let said = !self.session.doc.comments.is_empty();
        let mut out = vec![
            set(Hue::Put, vec![
                call("word-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(ask::Asked::Comment, None, w, cx)),
                call("word-comment-back", "icons/arrow-up.svg", phrase("Previous Comment"), |this: &mut Self, w, cx| this.step_comment(false, w, cx)).live(said),
                call("word-comment-on", "icons/arrow-down.svg", phrase("Next Comment"), |this: &mut Self, w, cx| this.step_comment(true, w, cx)).live(said),
            ]),
            set(Hue::Look, vec![
                does("word-track", "icons/git-diff.svg", phrase("Track Changes"), "review.trackChanges", json!({})).lit(self.session.doc.settings.track_changes),
                does("word-markup", "icons/eye.svg", phrase("Show Changes"), "review.markup", json!({})).lit(self.session.view.show_markup),
                does("word-change-back", "icons/chevron-up.svg", phrase("Previous Change"), "review.previousChange", json!({})),
                does("word-change-on", "icons/chevron-down.svg", phrase("Next Change"), "review.nextChange", json!({})),
            ]),
            set(Hue::Data, vec![
                does("word-accept", "icons/check.svg", phrase("Accept Change"), "review.accept", json!({})),
                does("word-reject", "icons/close.svg", phrase("Reject Change"), "review.reject", json!({})),
                menu(
                    "word-all",
                    "icons/checkbox.svg",
                    phrase("All Changes"),
                    vec![row("review.acceptAll", json!({}), "icons/check.svg", t("Accept All Changes")), row("review.rejectAll", json!({}), "icons/close.svg", t("Reject All Changes"))],
                ),
            ]),
        ];
        // How many words there are, where the row's end has no room for it.
        if !self.counted.get() {
            out.push(set(Hue::Plain, vec![menu("word-count", "icons/hash.svg", phrase("Word Count"), vec![Entry::Note(self.words_said().into())])]));
        }
        out
    }

    fn table_page(&self) -> Vec<Set<Self>> {
        let look = self.table_here().map(|t| t.props.look.clone()).unwrap_or_default();
        let border = |kind: &str, icon: &'static str, words: &'static str| row("table.borders", json!({"kind": kind}), icon, t(words));
        let align = |value: &str, icon: &'static str, words: &'static str| row("table.cellAlign", json!({"value": value}), icon, t(words));
        vec![
            set(Hue::Put, vec![
                    does("word-row-above", "icons/row-insert-top.svg", phrase("Insert Row Above"), "table.insertRowAbove", json!({})).short(phrase("Row Above")),
                    does("word-row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below"), "table.insertRowBelow", json!({})).short(phrase("Row Below")),
                    does("word-col-left", "icons/column-insert-left.svg", phrase("Insert Column Left"), "table.insertColumnLeft", json!({})).short(phrase("Column Left")),
                    does("word-col-right", "icons/column-insert-right.svg", phrase("Insert Column Right"), "table.insertColumnRight", json!({})).short(phrase("Column Right")),
                    does("word-row-gone", "icons/row-remove.svg", phrase("Delete Row"), "table.deleteRow", json!({})),
                    does("word-col-gone", "icons/column-remove.svg", phrase("Delete Column"), "table.deleteColumn", json!({})),
                ]),
            set(Hue::Lay, vec![
                does("word-merge", "icons/merge-cells.svg", phrase("Merge Cells"), "table.merge", json!({})),
                does("word-split", "icons/arrows-split.svg", phrase("Split Cell"), "table.split", json!({"columns": 2})),
            ]),
            set(Hue::Look, vec![
                call("word-table-style", "icons/palette.svg", phrase("Table Style"), Self::drop_table_styles),
                menu(
                    "word-look",
                    "icons/table-options.svg",
                    phrase("Style Options"),
                    vec![
                        row_on("table.look", json!({"headerRow": !look.header_row}), "icons/box-align-top.svg", t("Header Row"), look.header_row),
                        row_on("table.look", json!({"totalRow": !look.total_row}), "icons/box-align-bottom.svg", t("Total Row"), look.total_row),
                        row_on("table.look", json!({"bandedRows": !look.banded_rows}), "icons/layout-rows.svg", t("Banded Rows"), look.banded_rows),
                        row_on("table.look", json!({"firstColumn": !look.first_column}), "icons/panel-left.svg", t("First Column"), look.first_column),
                        Entry::Rule,
                        row("table.repeatHeader", json!({}), "icons/refresh.svg", t("Repeat Header on Each Page")),
                    ],
                ),
                call("word-shade", "icons/paint-bucket.svg", phrase("Shading"), Self::drop_shading).face(Face::Color(None)),
                menu(
                    "word-borders",
                    "icons/border-all.svg",
                    phrase("Borders"),
                    vec![
                        border("all", "icons/border-all.svg", phrase("All Borders")),
                        border("outside", "icons/border-outer.svg", phrase("Outside Borders")),
                        border("top", "icons/border-top.svg", phrase("Top Border")),
                        border("bottom", "icons/border-bottom.svg", phrase("Bottom Border")),
                        border("none", "icons/border-none.svg", phrase("No Borders")),
                    ],
                ),
            ]),
            set(Hue::Text, vec![
                menu(
                    "word-cell-align",
                    "icons/align-box-center-middle.svg",
                    phrase("Cell Alignment"),
                    vec![
                        align("topLeft", "icons/align-box-left-top.svg", phrase("Top Left")),
                        align("topCenter", "icons/align-box-center-top.svg", phrase("Top Center")),
                        align("topRight", "icons/align-box-right-top.svg", phrase("Top Right")),
                        align("middleLeft", "icons/align-box-left-middle.svg", phrase("Middle Left")),
                        align("middleCenter", "icons/align-box-center-middle.svg", phrase("Middle Center")),
                        align("middleRight", "icons/align-box-right-middle.svg", phrase("Middle Right")),
                        align("bottomLeft", "icons/align-box-left-bottom.svg", phrase("Bottom Left")),
                        align("bottomCenter", "icons/align-box-center-bottom.svg", phrase("Bottom Center")),
                        align("bottomRight", "icons/align-box-right-bottom.svg", phrase("Bottom Right")),
                    ],
                ),
                menu(
                    "word-fit",
                    "icons/arrow-autofit-width.svg",
                    phrase("Fit"),
                    vec![
                        row("table.autofit", json!({"mode": "contents"}), "icons/arrow-autofit-width.svg", t("Fit to Contents")),
                        row("table.autofit", json!({"mode": "window"}), "icons/width-wide.svg", t("Fit to Page")),
                        Entry::Rule,
                        row("table.distributeColumns", json!({}), "icons/arrows-horizontal.svg", t("Even Columns")),
                        row("table.distributeRows", json!({}), "icons/arrows-vertical.svg", t("Even Rows")),
                    ],
                ),
                menu(
                    "word-sort",
                    "icons/sort-ascending.svg",
                    phrase("Sort"),
                    vec![
                        row("table.sort", json!({"column": self.column_here(), "header": look.header_row}), "icons/sort-ascending.svg", t("Sort Ascending")),
                        row("table.sort", json!({"column": self.column_here(), "header": look.header_row, "descending": true}), "icons/sort-descending.svg", t("Sort Descending")),
                    ],
                ),
                does("word-table-gone", "icons/trash.svg", phrase("Delete Table"), "table.deleteTable", json!({})),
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
        vec![
            set(Hue::Put, parts![
                    ("word-eq-fraction", "math-x-divide-y", phrase("Fraction"), "fraction"),
                    ("word-eq-script", "superscript", phrase("Superscript and Subscript"), "script"),
                    ("word-eq-radical", "square-root-2", phrase("Radical"), "radical"),
                    ("word-eq-sum", "sum", phrase("Sums and Products"), "largeOperator"),
                    ("word-eq-integral", "math-integral", phrase("Integral"), "integral"),
                    ("word-eq-bracket", "brackets", phrase("Brackets"), "bracket"),
                    ("word-eq-matrix", "matrix", phrase("Matrix"), "matrix"),
                    ("word-eq-function", "math-sin", phrase("Function"), "function"),
                    ("word-eq-limit", "math-max", phrase("Limits and Logs"), "limitLog"),
                    ("word-eq-accent", "math-avg", phrase("Accents"), "accent"),
                    ("word-eq-operator", "math-equal-greater", phrase("Operators"), "operator"),
                ]),
            set(Hue::Text, vec![
                call("word-eq-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols),
                call("word-eq-ready", "icons/book-open.svg", phrase("Ready-made Equations"), Self::drop_ready),
            ]),
            set(Hue::Data, vec![
                menu(
                    "word-eq-display",
                    "icons/align-center.svg",
                    phrase("Placement"),
                    vec![
                        row_on("equation.display", json!({"value": true}), "icons/align-center.svg", t("On Its Own Line"), display),
                        row_on("equation.display", json!({"value": false}), "icons/align-left.svg", t("In the Text"), !display),
                    ],
                ),
                menu(
                    "word-eq-form",
                    "icons/code.svg",
                    phrase("Form"),
                    vec![
                        row("equation.convert", json!({"to": "professional"}), "icons/math-function.svg", t("As It Reads")),
                        row("equation.convert", json!({"to": "linear"}), "icons/code.svg", t("On One Line")),
                        Entry::Rule,
                        row_on("equation.inputFormat", json!({"format": "unicode"}), "icons/keyboard.svg", t("Type in Word’s Way"), !self.session.math_latex),
                        row_on("equation.inputFormat", json!({"format": "latex"}), "icons/keyboard.svg", t("Type in LaTeX"), self.session.math_latex),
                    ],
                ),
                does("word-eq-number", "icons/number-123.svg", phrase("Equation Number"), "equation.number", json!({})),
            ]),
            set(Hue::Plain, vec![does("word-eq-done", "icons/check.svg", phrase("Done (Esc)"), "equation.exit", json!({}))]),
        ]
    }

    fn header_page(&self) -> Vec<Set<Self>> {
        let footer = self.part_kind() == Some(PartKind::Footer);
        let first = self.section().is_some_and(|s| s.title_page);
        let odd = self.session.doc.settings.even_odd_headers;
        vec![
            set(Hue::Lay, vec![
                does("word-hf-header", "icons/app-window.svg", phrase("Header"), "insert.editHeader", json!({})).lit(!footer),
                does("word-hf-footer", "icons/panel-bottom.svg", phrase("Footer"), "insert.editFooter", json!({})).lit(footer),
            ]),
            set(Hue::Data, vec![
                menu(
                    "word-hf-number",
                    "icons/number-123.svg",
                    phrase("Page Number"),
                    vec![
                        row("insert.pageNumber", json!({"position": "current"}), "icons/number-123.svg", t("Page Number")),
                        row("insert.pageNumber", json!({"position": if footer { "bottom" } else { "top" }, "align": "center", "format": "x of y"}), "icons/number-123.svg", t("Page X of Y")),
                        Entry::Rule,
                        row("layout.pageNumberFormat", json!({"format": "decimal"}), "icons/number-123.svg", "1, 2, 3"),
                        row("layout.pageNumberFormat", json!({"format": "lowerRoman"}), "icons/number-123.svg", "i, ii, iii"),
                        row("layout.pageNumberFormat", json!({"format": "upperRoman"}), "icons/number-123.svg", "I, II, III"),
                        Entry::Rule,
                        row("layout.pageNumberFormat", json!({"start": 1}), "icons/refresh.svg", t("Start at 1")),
                    ],
                ),
                menu("word-hf-date", "icons/calendar.svg", phrase("Date"), dates()),
                call("word-hf-picture", "icons/photo.svg", phrase("Insert Picture"), Self::ask_picture).short(phrase("Picture")),
            ]),
            set(Hue::Data, vec![menu(
                "word-hf-pages",
                "icons/file.svg",
                phrase("Pages"),
                vec![
                    row_on("layout.differentFirstPage", json!({}), "icons/file.svg", t("Different First Page"), first),
                    row_on("layout.differentOddEven", json!({}), "icons/book-open.svg", t("Different Odd and Even Pages"), odd),
                    Entry::Rule,
                    row("layout.linkToPrevious", json!({"footer": footer}), "icons/link.svg", t("Same as Previous Section")),
                ],
            )]),
            set(Hue::Plain, vec![
                call("word-hf-gone", "icons/trash.svg", if footer { phrase("Remove Footer") } else { phrase("Remove Header") }, Self::remove_header),
                call("word-hf-done", "icons/check.svg", phrase("Done (Esc)"), |this, _, cx| this.leave_header(cx)),
            ]),
        ]
    }

    fn picture_page(&self) -> Vec<Set<Self>> {
        let wrap = self.wrap_here();
        let way = |value: &'static str, icon: &'static str, words: &'static str| row_on("arrange.wrap", json!({"wrap": value}), icon, t(words), wrap == Some(value));
        let align = |value: &'static str, icon: &'static str, words: &'static str| {
            // In the text a picture stands as its paragraph does.
            let (cmd, with) = if wrap == Some("inline") { ("para.align", json!({"value": value})) } else { ("arrange.align", json!({"value": value})) };
            row(cmd, with, icon, t(words))
        };
        vec![
            set(Hue::Lay, vec![
                menu(
                    "word-wrap",
                    "icons/text-wrap.svg",
                    phrase("Wrap Text"),
                    vec![
                        way("inline", "icons/align-left.svg", phrase("In the Text")),
                        way("square", "icons/text-wrap.svg", phrase("Square")),
                        way("topAndBottom", "icons/line-height.svg", phrase("Above and Below")),
                        way("behindText", "icons/send-back.svg", phrase("Behind the Text")),
                        way("inFrontOfText", "icons/bring-front.svg", phrase("In Front of the Text")),
                    ],
                ),
                menu("word-pic-align", "icons/align-center.svg", phrase("Alignment"), vec![align("left", "icons/align-left.svg", phrase("Align Left")), align("center", "icons/align-center.svg", phrase("Center")), align("right", "icons/align-right.svg", phrase("Align Right"))]),
                call("word-pic-size", "icons/dimensions.svg", phrase("Size…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Size, Some("word-pic-size"), w, cx)),
            ]),
            set(Hue::Look, vec![
                does("word-pic-turn", "icons/rotate-clockwise.svg", phrase("Rotate Right"), "arrange.rotate", json!({"direction": "right"})),
                does("word-pic-flip", "icons/flip-horizontal.svg", phrase("Flip Horizontal"), "arrange.rotate", json!({"direction": "flipHorizontal"})),
                does("word-pic-front", "icons/arrow-up.svg", phrase("Bring Forward"), "arrange.bringForward", json!({})).live(wrap != Some("inline")),
                does("word-pic-back", "icons/arrow-down.svg", phrase("Send Backward"), "arrange.sendBackward", json!({})).live(wrap != Some("inline")),
            ]),
            set(Hue::Text, vec![
                call("word-pic-caption", "icons/text-caption.svg", phrase("Caption"), |this: &mut Self, w, cx| this.ask(ask::Asked::Caption("Figure"), Some("word-pic-caption"), w, cx)),
                call("word-pic-alt", "icons/accessibility.svg", phrase("Description…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Alt, Some("word-pic-alt"), w, cx)),
            ]),
            set(Hue::Plain, vec![does("word-pic-gone", "icons/trash.svg", phrase("Delete"), "text.delete", json!({}))]),
        ]
    }
}

/// Today, in each way it is written.
fn dates() -> Vec<Entry> {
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
        row("insert.pageNumber", json!({"position": "current"}), "icons/number-123.svg", t("Here")),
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
        let session = Session::new(wordcraft_doc::Document::new());
        let mut seen = 0;
        for src in [include_str!("tools.rs"), include_str!("menus.rs"), include_str!("ask.rs"), include_str!("strip.rs"), include_str!("parts.rs"), include_str!("comments.rs"), include_str!("more.rs"), include_str!("ruler.rs")] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for word in src.split('"').skip(1).step_by(2) {
                let Some((of, name)) = word.split_once('.') else { continue };
                let one = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic());
                if one(of) && one(name) && !name.starts_with("svg") {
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
            (table, "table.cellAlign", json!({"value": "bottomRight"})),
            (table, "table.split", json!({"columns": 2})),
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
        let read = |s: &Session| serde_json::to_value(wordcraft_docx::read(&wordcraft_docx::write(&s.doc).expect("written")).expect("read")).expect("a value");
        let mut lost = Vec::new();
        for (before, id, with) in cases {
            let mut s = Session::new(wordcraft_doc::Document::from_text("Kilns\nThey are hot."));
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
