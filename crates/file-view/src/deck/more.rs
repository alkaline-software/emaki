//! The rest of a deck's tools: the rows under the first of each page, the
//! pages asked for less (what is said about the slides, how they are looked
//! at), and the libraries of bullets, numbers, themes, gradients and looks.
//! Every command offered is in `keep.rs`'s test of what a save keeps.

use deckcraft_engine::cmd::shape::quick_style_for;
use deckcraft_color::SchemeSlot;
use deckcraft_model::anim::AnimClass;
use deckcraft_model::text::{Align, Anchor, AutoFit, Caps};
use deckcraft_model::{resolve::Ctx, theme::builtin_themes, ColorRef, Line};
use gpui::{linear_color_stop, linear_gradient};
use wordcraft_doc::section::NumFormat;

use super::strip::{self, Look};
use super::tools::Asked;
use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Draw, Face as Drawn, List, Lit, Row};
use crate::ribbon::{call, does, menu, named, row, row_on, set, Do, Face, Hue, Set};

const BULLETS: [&str; 17] = ["•", "○", "■", "□", "◆", "◇", "▪", "➢", "➤", "→", "✓", "✗", "★", "☆", "–", "—", "※"];

/// How a list counts: PowerPoint's name for it, the format, and what stands
/// round the number.
const NUMBERS: [(&str, &str, &str); 8] = [
    ("arabicPeriod", "decimal", "%1."),
    ("arabicParenR", "decimal", "%1)"),
    ("circleNumDbPlain", "decimalEnclosedCircle", "%1"),
    ("romanUcPeriod", "upperRoman", "%1."),
    ("romanLcPeriod", "lowerRoman", "%1."),
    ("alphaUcPeriod", "upperLetter", "%1."),
    ("alphaLcParenR", "lowerLetter", "%1)"),
    ("alphaLcPeriod", "lowerLetter", "%1."),
];

pub(super) const ACTIONS: [(&str, &str, &str); 7] = [
    ("back", "icons/arrow-left.svg", phrase("Previous Slide")),
    ("forward", "icons/arrow-right.svg", phrase("Next Slide")),
    ("beginning", "icons/arrow-bar-to-left.svg", phrase("First Slide")),
    ("end", "icons/arrow-bar-to-right.svg", phrase("Last Slide")),
    ("home", "icons/home.svg", phrase("Home|action")),
    ("information", "icons/info-circle.svg", phrase("Information")),
    ("return", "icons/arrow-back-up.svg", phrase("Return|action")),
];

/// The table styles offered, each in the six colors.
pub(super) const TABLES: [(&str, &str); 5] = [("medium2", phrase("Medium Style 2")), ("light1", phrase("Light Style 1")), ("light2", phrase("Light Style 2")), ("medium4", phrase("Medium Style 4")), ("dark1", phrase("Dark Style 1"))];

/// The ways a gradient goes, as the file counts them: down, across, and
/// from a corner.
const WAYS: [i32; 3] = [90, 0, 45];

fn counted(format: &str, text: &str, n: u32) -> String {
    text.replace("%1", &NumFormat::from_ooxml(format).format(n))
}

thread_local! {
    /// Whether the notes show under the slide, in every deck.
    static NOTES_OUT: Cell<Option<bool>> = const { Cell::new(None) };
}

/// The languages words can be read in, a document's too (`word/more.rs`).
const LANGUAGES: [(&str, &str); 14] = [
    ("en-US", "English (United States)"),
    ("en-GB", "English (United Kingdom)"),
    ("en-AU", "English (Australia)"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("fr-FR", "Français"),
    ("de-DE", "Deutsch"),
    ("es-ES", "Español"),
    ("it-IT", "Italiano"),
    ("pt-BR", "Português (Brasil)"),
    ("nl-NL", "Nederlands"),
    ("ru-RU", "Русский"),
];

pub(super) fn notes_out() -> bool {
    NOTES_OUT.with(|n| {
        let out = n.get().unwrap_or_else(|| crate::kept().notes.unwrap_or(true));
        n.set(Some(out));
        out
    })
}

/// The notes out or away, for every deck from now on.
pub(super) fn notes_turn<V: 'static>(to: bool, cx: &mut Context<V>) {
    NOTES_OUT.with(|n| n.set(Some(to)));
    crate::on(|ui| ui.notes = Some(to));
    cx.notify();
}

/// The notes brought out for something in them, which is not a choice to keep.
pub(super) fn bring_notes() {
    NOTES_OUT.with(|n| n.set(Some(true)));
}

/// How far the notes are out, from none to all.
pub(super) fn notes_shown() -> f32 {
    crate::widgets::chosen("deck-notes", notes_out())
}

/// The two ends of a gradient of one of the theme's accents.
fn mixed(accent: usize) -> [Value; 2] {
    let slot = format!("accent{accent}");
    [json!({"scheme": slot, "lumMod": 40000, "lumOff": 60000}), json!(slot)]
}

/// Words for a row of a menu: one line, whatever lines they were written in, and no wider than a menu is read.
fn one_line(words: &str) -> String {
    const MOST: usize = 64;
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() > MOST { words.chars().take(MOST - 1).chain(['…']).collect() } else { words }
}

impl DeckPane {
    /// The rows under the first of Home.
    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let look = Look::of(self);
        let words = look.words;
        let thing = self.thing_shape().is_some();
        let shape = matches!(self.here(), Some(super::tools::Here::Shape));
        // Slides chosen in the list are what is copied from there.
        let some = self.side == Side::List || if self.writing().is_some() { self.writing().is_some_and(|w| w.is_range()) } else { thing };
        let case = |mode: &str, icon: &'static str, words: &'static str| row("format.case", json!({ "mode": mode }), icon, t(words));
        let caps = |key: &str, is: Caps, icon: &'static str, words: &'static str| {
            let on = look.caps == Some(is);
            row_on("format.caps", json!({"caps": if on { "none" } else { key }}), icon, t(words), on)
        };
        let apart = |pt: f64, words: &'static str| row_on("format.spacing", json!({ "pt": pt }), "icons/letter-spacing.svg", t(words), look.words && look.apart == Some(pt));
        let columns = |n: u32, icon: &'static str, words: &'static str| row_on("format.columns", json!({"count": n}), icon, t(words), look.columns == n);
        let stand = |key: &str, icon: &'static str, words: &'static str, at: Anchor| row_on("format.anchor", json!({"anchor": key}), icon, t(words), look.anchor == Some(at));
        let fit = |mode: &str, icon: &'static str, words: &'static str, on: bool| row_on("format.autofit", json!({ "mode": mode }), icon, t(words), on);
        let mut stands = vec![
            stand("top", "icons/layout-align-top.svg", phrase("Align Top|objects"), Anchor::Top),
            stand("middle", "icons/layout-align-middle.svg", phrase("Align Middle|objects"), Anchor::Middle),
            stand("bottom", "icons/layout-align-bottom.svg", phrase("Align Bottom|objects"), Anchor::Bottom),
            Entry::Rule,
        ];
        if shape {
            stands.extend([
                fit("none", "icons/minus.svg", phrase("Do Not Autofit"), matches!(look.fit, Some(AutoFit::None))),
                fit("shrink", "icons/text-decrease.svg", phrase("Shrink Text on Overflow"), matches!(look.fit, Some(AutoFit::Shrink { .. }))),
                fit("resize", "icons/dimensions.svg", phrase("Resize Shape to Fit Text"), matches!(look.fit, Some(AutoFit::Shape))),
                Entry::Rule,
                row_on("format.wrap", json!({"on": !look.wraps}), "icons/text-wrap.svg", t("Wrap Text in Shape"), look.wraps),
            ]);
        }
        stands.push(Entry::choice("ask:air", "icons/box-padding.svg", t("Text Margins…")));
        let (fill, line) = self.shape_colors();
        let picture = matches!(self.here(), Some(super::tools::Here::Picture));
        vec![
            set(Hue::Plain, vec![
                call("deck-paste", "icons/clipboard.svg", phrase("Paste (⌘V)"), |this: &mut Self, w, cx| {
                    this.take_side(this.from, w, cx);
                    this.paste(false, cx)
                })
                .kinds("deck-paste-kinds", phrase("Paste Options"), Do::Menu(vec![Entry::choice("paste", "icons/clipboard.svg", t("Paste")), Entry::choice("paste-plain", "icons/clipboard-text.svg", t("Paste as Plain Text")), Entry::choice("paste-theirs", "icons/palette.svg", t("Keep Source Formatting"))])),
                call("deck-cut-out", "icons/scissors.svg", phrase("Cut (⌘X)"), |this: &mut Self, w, cx| {
                    this.take_side(this.from, w, cx);
                    this.copy(true, cx)
                })
                .live(some),
                call("deck-copy", "icons/copy.svg", phrase("Copy (⌘C)"), |this: &mut Self, w, cx| {
                    this.take_side(this.from, w, cx);
                    this.copy(false, cx)
                })
                .live(some),
                does("deck-paint", "icons/brush.svg", phrase("Format Painter"), "format.painter", json!({})).lit(self.session.painter.is_some()).live(thing),
            ]),
            set(Hue::Text, vec![
                does("deck-larger", "icons/text-increase.svg", phrase("Increase Font Size"), "format.grow", json!({})).live(words),
                does("deck-smaller", "icons/text-decrease.svg", phrase("Decrease Font Size"), "format.shrink", json!({})).live(words),
                menu(
                    "deck-case",
                    "icons/letter-case.svg",
                    phrase("Change Case"),
                    vec![
                        case("sentence", "icons/letter-case.svg", phrase("Sentence case")),
                        case("lower", "icons/letter-case-lower.svg", phrase("lowercase")),
                        case("upper", "icons/letter-case-upper.svg", phrase("UPPERCASE")),
                        case("title", "icons/letter-case.svg", phrase("Capitalize Each Word")),
                        case("toggle", "icons/letter-case-toggle.svg", phrase("tOGGLE cASE")),
                        Entry::Rule,
                        caps("all", Caps::All, "icons/letter-case-upper.svg", phrase("All Caps")),
                        caps("small", Caps::Small, "icons/letter-case.svg", phrase("Small Caps")),
                    ],
                )
                .live(words),
                does("deck-strike", "icons/strikethrough.svg", phrase("Strikethrough (⌘⇧X)"), "format.strikethrough", json!({})).part(look.strike).live(words),
                does("deck-sub", "icons/subscript.svg", phrase("Subscript"), "format.subscript", json!({"on": look.under != Lit::On})).part(look.under).live(words),
                does("deck-super", "icons/superscript.svg", phrase("Superscript"), "format.superscript", json!({"on": look.over != Lit::On})).part(look.over).live(words),
                menu("deck-apart", "icons/letter-spacing.svg", phrase("Character Spacing"), vec![apart(-3., phrase("Very Tight")), apart(-1.5, phrase("Tight")), apart(0., phrase("Normal")), apart(3., phrase("Loose")), apart(6., phrase("Very Loose"))]).live(words),
                does("deck-clear", "icons/text-clear.svg", phrase("Clear Formatting"), "format.clear", json!({})).live(words),
            ]),
            set(Hue::Lay, vec![
                does("deck-distribute", "icons/text-distribute.svg", phrase("Distributed"), "format.paragraph", json!({"align": "distributed"})).lit(words && look.align == Some(Align::Distributed)).live(words),
                menu("deck-columns", "icons/columns-2.svg", phrase("Columns"), vec![columns(1, "icons/file-text.svg", phrase("One Column")), columns(2, "icons/columns-2.svg", phrase("Two Columns")), columns(3, "icons/columns-3.svg", phrase("Three Columns"))]).live(words && shape),
                menu("deck-text-way", "icons/text-orientation.svg", phrase("Text Direction"), look.way_rows()).live(words),
                menu("deck-stand", "icons/layout-align-middle.svg", phrase("Align Text"), stands).live(words),
                    call("deck-to-smart", crate::parts::diagram::INSERT.0, phrase("Convert to SmartArt"), |this: &mut Self, w, cx| this.drop_layouts_of("deck-to-smart", true, w, cx)).live(self.turns_to_diagram()),
            ]),
            set(Hue::Look, vec![
                self.arrange_menu(),
                call("deck-home-quick", "icons/palette.svg", phrase("Shape Style"), |this: &mut Self, w, cx| {
                    this.stand_in("deck-quick", "deck-home-quick");
                    this.drop_looks(w, cx)
                })
                .live(shape),
                call("deck-home-fill", "icons/paint-bucket.svg", phrase("Shape Fill"), |this: &mut Self, w, cx| {
                    this.stand_in("deck-fill", "deck-home-fill");
                    this.drop_colors("deck-fill", w, cx)
                })
                .face(Face::Color(fill))
                .live(shape),
                call("deck-home-line", "icons/pencil.svg", phrase("Shape Outline"), |this: &mut Self, w, cx| {
                    this.stand_in("deck-line", "deck-home-line");
                    this.drop_colors("deck-line", w, cx)
                })
                .face(Face::Color(line))
                .live(shape || picture),
                menu("deck-home-effects", "icons/blend-mode.svg", phrase("Shape Effects"), self.effect_rows()).live(shape || picture),
            ]),
            set(Hue::Plain, vec![
                call("deck-find", "icons/search.svg", phrase("Find (⌘F)"), |this: &mut Self, w, cx| this.find_turn(w, cx)).lit(self.finding() && !self.replacing()),
                call("deck-replace", "icons/replace.svg", phrase("Replace"), |this: &mut Self, w, cx| if this.replacing() { this.find_close(w, cx) } else { this.find_open_with(true, w, cx) }).lit(self.replacing()),
                does("deck-take-all", "icons/select-all.svg", phrase("Select All"), "edit.selectAll", json!({})).live(self.slide_now().is_some()),
            ]),
        ]
    }

    pub(super) fn review_page(&self) -> Vec<Set<Self>> {
        let slide = self.slide_now();
        let here = slide.is_some_and(|s| !s.comments.is_empty());
        let at = self.slide();
        let elsewhere = self.deck().is_some_and(|d| d.slides.iter().enumerate().any(|(n, s)| n != at && !s.comments.is_empty()));
        vec![
            named(Hue::Put, vec![
                call("deck-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(Asked::Comment, "deck-comment", w, cx)).live(slide.is_some()),
                menu("deck-comments", "icons/message.svg", phrase("Comments"), self.comment_rows(None)).live(here),
                call("deck-comment-back", "icons/arrow-up.svg", phrase("Previous Comment"), |this: &mut Self, _, cx| this.step_comment(false, cx)).short(phrase("Previous|comment")).live(elsewhere),
                call("deck-comment-on", "icons/arrow-down.svg", phrase("Next Comment"), |this: &mut Self, _, cx| this.step_comment(true, cx)).short(phrase("Next|comment")).live(elsewhere),
                does("deck-comments-gone", "icons/trash.svg", phrase("Delete All Comments"), "comment.delete", json!({"all": true})).live(here || elsewhere),
            ]),
            named(Hue::Look, vec![
                call("deck-heard", crate::parts::access::REVIEW.0, crate::parts::access::REVIEW.1, Self::turn_access).live(slide.is_some()),
                call("deck-language", "icons/language.svg", phrase("Language"), Self::drop_languages).live(self.writing().is_some() || self.thing_shape().is_some()),
                    call("deck-thesaurus", crate::parts::thesaurus::REVIEW.0, crate::parts::thesaurus::REVIEW.1, Self::drop_thesaurus).live(self.has_thesaurus()),
                does("deck-read-only", "icons/lock.svg", phrase("Always Open Read-Only"), "show.readonly", json!({})).lit(self.deck().is_some_and(|d| d.show.read_only)),
                call("deck-ink-hide", "icons/eye-off.svg", phrase("Hide Ink"), Self::turn_ink).lit(self.inks.hidden).live(self.inks.hidden || self.has_ink()).reads(),
                call("deck-spelling", crate::parts::spell::REVIEW_SHORT.0, crate::parts::spell::REVIEW_SHORT.1, |this: &mut Self, w, cx| crate::parts::spell::Spells::spell_turn(this, w, cx)).short(phrase("Spelling")),
            ].into_iter().chain(crate::parts::translate::ready().then(|| call("deck-translate", crate::parts::translate::REVIEW.0, crate::parts::translate::REVIEW.1, |this: &mut Self, w, cx| {
                    let under = this.anchors.borrow().get("deck-translate").copied();
                    crate::parts::translate::Translates::turn_words(this, under, w, cx)
                }).reads())).collect()),
        ]
    }

    /// The languages the words chosen can be read in, or none of them.
    fn drop_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows: Vec<Row> = LANGUAGES.iter().map(|(key, words)| Row::new(*key, *words)).collect();
        rows.push(Row::new("off", t("Do Not Check Spelling or Grammar")));
        self.drop("deck-language", Card::List(List { rows, chosen: self.spoken(), width: 230., entry: crate::office_ui::Entry::Filter }), window, cx);
    }

    /// The language the words chosen say they are in, or `off` for ones not to
    /// be checked: with none chosen, the first words of the slide.
    pub(crate) fn tagged(&self) -> Option<String> {
        if self.writing().is_some() || self.thing_shape().is_some() {
            return self.spoken().map(|s| s.to_string());
        }
        fn first(shapes: &[Shape]) -> Option<&deckcraft_model::text::Run> {
            shapes.iter().find_map(|s| match &s.kind {
                ShapeKind::Group { children, .. } => first(children),
                _ => s.text.as_ref()?.paragraphs.iter().find_map(|p| p.runs.first()),
            })
        }
        let run = first(&self.slide_now()?.shapes)?;
        if run.props.no_proof == Some(true) { Some("off".into()) } else { run.props.lang.clone() }
    }

    /// The words chosen are in that language, or with none chosen those of
    /// every slide.
    pub(crate) fn tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        let of = |r: &mut deckcraft_model::text::RunProps| (r.lang, r.no_proof) = (Some(tag.to_string()), None);
        if self.writing().is_some() || self.thing_shape().is_some() {
            self.as_one("Language", |s| place::format_letters(s, &of), cx);
            return;
        }
        self.as_one("Language", |s| s.doc_mut().map(|st| each_word(std::sync::Arc::make_mut(&mut st.doc), &of)).is_ok(), cx);
    }

    fn spoken(&self) -> Option<SharedString> {
        let st = self.state()?;
        let (body, at) = match self.writing() {
            Some(sel) => (place::body(st, sel)?, sel.ordered().0 .0),
            None => (self.thing_shape()?.text.as_ref()?, 0),
        };
        let run = body.paragraphs.get(at)?.runs.first()?;
        if run.props.no_proof == Some(true) { Some("off".into()) } else { run.props.lang.clone().map(Into::into) }
    }

    /// To the next slide with something said of it, or the one before, round
    /// the ends.
    fn step_comment(&mut self, on: bool, cx: &mut Context<Self>) {
        let at = self.slide();
        let Some(deck) = self.deck() else { return };
        let n = deck.slides.len();
        let to = (1..n).map(|by| if on { (at + by) % n } else { (at + n - by) % n }).find(|k| !deck.slides[*k].comments.is_empty());
        if let Some(to) = to {
            self.go(to, cx);
            self.list_in_view();
        }
    }

    /// What is said about the slide, or the one said at a mark, with a way
    /// to take each away.
    pub(super) fn comment_rows(&self, one: Option<usize>) -> Vec<Entry> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let mut rows = Vec::new();
        for (i, c) in slide.comments.iter().enumerate().filter(|(i, _)| one.is_none_or(|o| o == *i)) {
            if !rows.is_empty() {
                rows.push(Entry::Rule);
            }
            let said = |c: &deckcraft_model::Comment| if c.author.is_empty() { c.text.clone() } else { format!("{}: {}", c.author, c.text) };
            rows.extend(std::iter::once(c).chain(&c.replies).map(|c| Entry::Note(one_line(&said(c)).into())));
            rows.push(Entry::choice(format!("ask:reply:{i}"), "icons/message-reply.svg", t("Reply")));
            if self.kept.settles_comments() {
                rows.push(row_on("comment.resolve", json!({ "index": i, "resolved": !c.resolved }), "icons/message-check.svg", t("Resolve"), c.resolved));
            }
            rows.push(row("comment.delete", json!({ "index": i }), "icons/trash.svg", t("Delete Comment")));
        }
        rows
    }

    /// What the second row of that page begins with.
    pub(super) fn outline_tool(&self, any: bool) -> crate::ribbon::Tool<Self> {
        call("deck-outline", "icons/list-tree.svg", phrase("Outline View"), |this: &mut Self, _, cx| this.outline_turn(cx)).lit(self.outlined && self.side_out()).live(any)
    }

    /// The first row of the page of looking: where in the deck, and how large.
    pub(super) fn view_first(&self) -> Vec<Set<Self>> {
        vec![
            named(Hue::Lay, vec![
                call("deck-navigate", "icons/layout-sidebar.svg", phrase("Navigation"), |this: &mut Self, _, cx| this.toggle_side(cx)).lit(self.side_out()).kinds(
                    "deck-go",
                    phrase("Go to Slide"),
                    Do::Menu(vec![
                        row("slide.first", json!({}), "icons/arrow-bar-to-left.svg", t("First Slide")),
                        row("slide.last", json!({}), "icons/arrow-bar-to-right.svg", t("Last Slide")),
                    ]),
                ),
                call("deck-notes-out", "icons/notes.svg", phrase("Notes"), |_: &mut Self, _, cx| notes_turn(!notes_out(), cx)).lit(notes_out()),
            ]),
            named(Hue::Data, vec![
                call("deck-view-fit", "icons/focus-2.svg", phrase("Fit Slide"), |this: &mut Self, _, cx| this.zoom_to(Fit::Page, None, cx)).lit(self.fit == Fit::Page),
                call("deck-view-actual", "icons/zoom-reset.svg", phrase("Actual Size"), |this: &mut Self, _, cx| this.zoom_to(Fit::At(1.), None, cx)).lit(self.fit == Fit::At(1.)),
                call("deck-view-wide", "icons/width-wide.svg", phrase("Fit Width"), |this: &mut Self, _, cx| this.zoom_to(Fit::Width, None, cx)).lit(self.fit == Fit::Width),
            ]),
        ]
    }

    pub(super) fn merge_rows() -> Vec<Entry> {
        let join = |op: &str, icon: &'static str, words: &'static str| row("shape.merge", json!({ "op": op }), icon, t(words));
        vec![
            join("union", "icons/layers-union.svg", phrase("Union")),
            join("combine", "icons/layers-difference.svg", phrase("Combine")),
            join("fragment", "icons/layout-grid.svg", phrase("Fragment")),
            join("intersect", "icons/layers-intersect.svg", phrase("Intersect")),
            join("subtract", "icons/layers-subtract.svg", phrase("Subtract")),
        ]
    }

    pub(super) fn clear_rows(&self) -> Vec<Entry> {
        [0, 15, 30, 50, 65, 80, 95].into_iter().map(|n| row("shape.fill", json!({"transparency": n as f64 / 100.}), "icons/droplet-half.svg", format!("{n}%"))).collect()
    }

    /// The cell written in, or the first of those chosen.
    pub(super) fn cell_now(&self) -> Option<(usize, usize)> {
        self.writing().and_then(|w| w.cell).or(self.cells_chosen().map(|c| c.1))
    }

    // -- the libraries

    pub(super) fn drop_bullets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Look::of(self).list.filter(|l| l.0).map(|l| l.1.into());
        let mut cells = vec![PickCell { key: "off".into(), words: t("None").into(), face: Drawn::Letter(t("None").into()) }];
        cells.extend(BULLETS.iter().map(|b| PickCell { key: (*b).into(), words: (*b).into(), face: Drawn::Letter((*b).into()) }));
        let more = if now.is_some() { vec![Row::new("go:ink", t("Bullet Color")), Row::new("go:size", t("Bullet Size"))] } else { Vec::new() };
        self.drop("deck-bullet-kinds", Card::Cells(Cells { cells, across: 6, size: (44., 38.), named: false, chosen: now, more }), window, cx);
    }

    pub(super) fn drop_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now: Option<SharedString> = Look::of(self).list.filter(|l| !l.0).map(|l| l.1.into());
        let mut cells = vec![PickCell { key: "off".into(), words: t("None").into(), face: Drawn::Letter(t("None").into()) }];
        cells.extend(NUMBERS.iter().map(|(key, format, text)| PickCell { key: (*key).into(), words: (1..=3).map(|n| counted(format, text, n)).collect::<Vec<_>>().join(" ").into(), face: Drawn::Lines((1..=3).map(|n| (0., counted(format, text, n).into())).collect()) }));
        let more = if now.is_some() { vec![Row::new("from", t("Start At…"))] } else { Vec::new() };
        self.drop("deck-number-kinds", Card::Cells(Cells { cells, across: 3, size: (76., 66.), named: false, chosen: now, more }), window, cx);
    }

    pub(super) fn drop_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.deck().and_then(|d| d.masters.first()).map(|m| m.theme.name.clone().into());
        let mut cells: Vec<PickCell> = builtin_themes()
            .into_iter()
            .filter(|th| th.name != "DeckCraft")
            .map(|th| {
                let all: Vec<Hsla> = th.colors.colors.iter().map(|c| strip::hsla(*c)).collect();
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    // The theme's own paper, with its dark over it and its
                    // accents along the foot.
                    window.paint_quad(gpui::fill(b, all[3]).corner_radii(px(4.)));
                    window.paint_quad(gpui::fill(Bounds::new(b.origin + point(px(8.), px(9.)), size(b.size.width * 0.5, px(6.))), all[2]).corner_radii(px(2.)));
                    let w = (f32::from(b.size.width) - 16. - 5. * 3.) / 6.;
                    for i in 0..6 {
                        window.paint_quad(gpui::fill(Bounds::new(b.origin + point(px(8. + i as f32 * (w + 3.)), b.size.height - px(16.)), size(px(w), px(8.))), all[4 + i]).corner_radii(px(2.)));
                    }
                });
                PickCell { key: th.name.clone().into(), words: th.name.into(), face: Drawn::Draw(face) }
            })
            .collect();
        cells.sort_by(|a, b| a.words.cmp(&b.words));
        self.drop("deck-theme", Card::Cells(Cells { cells, across: 4, size: (104., 56.), named: true, chosen: now, more: Vec::new() }), window, cx);
    }

    /// A color of the slide's theme, as it is drawn.
    fn ink_of(&self, all: &[Value]) -> Option<Vec<Hsla>> {
        let st = self.state()?;
        let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
        Some(all.iter().filter_map(|v| Some(strip::hsla(ctx.color(&strip::color_of(v)?, None)))).collect())
    }

    pub(super) fn drop_mixes(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let mut cells = Vec::new();
        for way in WAYS {
            for accent in 1..=6 {
                let Some(ink) = self.ink_of(&mixed(accent)) else { return };
                let [from, to] = ink[..] else { return };
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    window.paint_quad(gpui::fill(b, linear_gradient(way as f32 + 90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))).corner_radii(px(4.)));
                });
                cells.push(PickCell { key: format!("{accent},{way}").into(), words: tf("Accent {n}", &[("n", &accent)]).into(), face: Drawn::Draw(face) });
            }
        }
        self.drop(what, Card::Cells(Cells { cells, across: 6, size: (44., 34.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    /// PowerPoint's table of looks: a row a way of drawing a shape, a
    /// column a color of the theme's.
    pub(super) fn drop_looks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((st, ctx)) = self.state().and_then(|st| Some((st, Ctx::for_slide(&st.doc, st.current_slide()?)?))) else { return };
        let _ = st;
        let color = |c: &ColorRef| strip::hsla(ctx.color(c, None));
        let cells = (0..42)
            .map(|i| {
                let (style, _, _) = quick_style_for(i);
                let ground = (style.fill_ref.0 > 0).then(|| color(&style.fill_ref.1));
                let edge = (style.line_ref.0 > 0).then(|| color(&style.line_ref.1));
                let ink = style.font_ref.1.as_ref().map(color);
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.inset(px(3.));
                    let mut quad = gpui::fill(b, ground.unwrap_or(gpui::transparent_black())).corner_radii(px(4.));
                    if let Some(edge) = edge {
                        quad = quad.border_widths(px(1.5)).border_color(edge);
                    }
                    window.paint_quad(quad);
                    if let Some(ink) = ink {
                        window.paint_quad(gpui::fill(Bounds::centered_at(b.center(), size(b.size.width * 0.5, px(2.))), ink).corner_radii(px(1.)));
                    }
                });
                PickCell { key: i.to_string().into(), words: tf("Style {n}", &[("n", &(i + 1))]).into(), face: Drawn::Draw(face) }
            })
            .collect();
        self.drop("deck-quick", Card::Cells(Cells { cells, across: 7, size: (46., 34.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    /// The ways a table's style has of drawing it, a row each, in the
    /// theme's six colors.
    pub(super) fn drop_table_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ShapeKind::Table(table)) = self.thing_shape().map(|s| &s.kind) else { return };
        let now = Some(table.style.clone().into());
        let Some(ctx) = self.state().and_then(|st| Ctx::for_slide(&st.doc, st.current_slide()?)) else { return };
        let color = |c: &ColorRef| strip::hsla(ctx.color(c, None));
        let mut cells = Vec::new();
        for (key, words) in TABLES {
            for n in 1..=6 {
                let style = format!("{key}-accent{n}");
                let look = deckcraft_pptx::tables::look(&style);
                let fill = |part: usize| look.parts[part].fill.as_ref().map(color);
                let side = |part: usize, side: usize| match &look.parts[part].sides[side] {
                    Some(deckcraft_pptx::tables::Edge::Line { color: c, .. }) => Some(color(c)),
                    _ => None,
                };
                // The head, then two rows as they are told apart, twice over.
                let grounds = [fill(8).or(fill(0)), fill(1).or(fill(0)), fill(2).or(fill(0)), fill(1).or(fill(0))];
                let (outer, rows, columns, under) = (side(0, 2).or(side(0, 0)), side(0, 4), side(0, 5), side(8, 3));
                let sides = side(0, 0);
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.inset(px(3.));
                    let (w, h) = (b.size.width / 3., b.size.height / 4.);
                    for (i, ground) in grounds.iter().enumerate() {
                        if let Some(ground) = ground {
                            window.paint_quad(gpui::fill(Bounds::new(point(b.left(), b.top() + h * i as f32), size(b.size.width, h)), *ground));
                        }
                    }
                    let mut line = |at: Point<Pixels>, long: gpui::Size<Pixels>, ink: Option<Hsla>| {
                        if let Some(ink) = ink {
                            window.paint_quad(gpui::fill(Bounds::new(at, long), ink));
                        }
                    };
                    for i in 0..=4 {
                        let ink = if i == 0 || i == 4 { outer } else if i == 1 { under.or(rows) } else { rows };
                        line(point(b.left(), b.top() + h * i as f32 - px(0.5)), size(b.size.width, px(1.)), ink);
                    }
                    for i in 0..=3 {
                        line(point(b.left() + w * i as f32 - px(0.5), b.top()), size(px(1.), b.size.height), if i == 0 || i == 3 { sides } else { columns });
                    }
                });
                cells.push(PickCell { key: style.into(), words: format!("{} - {}", t(words), tf("Accent {n}", &[("n", &n)])).into(), face: Drawn::Draw(face) });
            }
        }
        let more = vec![Row::new("none", t("No Style, No Grid")), Row::new("grid", t("No Style, Table Grid"))];
        self.drop("deck-table-style", Card::Cells(Cells { cells, across: 6, size: (46., 36.), named: false, chosen: now, more }), window, cx);
    }

    /// The transitions, by their names.
    pub(super) fn drop_moves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.slide_now().and_then(|s| s.transition.as_ref()).map_or("none".into(), |t| t.kind.clone().into());
        let rows = std::iter::once(Row::new("none", t("None"))).chain(super::tools::MOVES.iter().map(|(id, words)| Row::new(*id, t(words)))).collect();
        self.drop("deck-turn", Card::List(List { rows, chosen: Some(now), width: 190., entry: crate::office_ui::Entry::Filter }), window, cx);
    }

    /// The animations of a kind, by their names.
    pub(super) fn drop_effects(&mut self, what: &'static str, class: AnimClass, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.moving().filter(|(_, a)| a.class == class && !super::tools::ADDS.iter().any(|(c, _)| *c == what)).map(|(_, a)| a.effect.clone().into());
        let own = (class == AnimClass::Path).then(|| Row::new("customPath", t("Custom Path")));
        let rows = super::tools::effects_of(class).iter().map(|(id, words)| Row::new(*id, t(words))).chain(own).collect();
        self.drop(what, Card::List(List { rows, chosen: now, width: 190., entry: crate::office_ui::Entry::None }), window, cx);
    }

    /// The slides, for a link to go to.
    pub(super) fn drop_slides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.titles().into_iter().enumerate().map(|(n, title)| Row::new(n.to_string(), format!("{}. {title}", n + 1))).collect();
        self.drop("deck-link-slide", Card::List(List { rows, chosen: None, width: 260., entry: crate::office_ui::Entry::Filter }), window, cx);
    }

    /// Words large and drawn, in the theme's colors.
    pub(super) fn drop_art(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ink) = self.ink_of(&[json!("tx1"), json!("accent1"), json!("accent2"), json!("accent4")]) else { return };
        let cells = ink
            .into_iter()
            .enumerate()
            .map(|(i, ink)| {
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let (w, h) = (b.size.height * 0.62, b.size.height * 0.62);
                    let at = |x: f32, y: f32| b.center() + point(w * (x - 0.5), h * (y - 0.5));
                    // An A, thick where the words will be.
                    let mut path = PathBuilder::stroke(px(if i % 2 == 1 { 4.5 } else { 2.5 }));
                    for line in [[(0., 1.), (0.5, 0.)], [(0.5, 0.), (1., 1.)], [(0.2, 0.66), (0.8, 0.66)]] {
                        path.move_to(at(line[0].0, line[0].1));
                        path.line_to(at(line[1].0, line[1].1));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, ink);
                    }
                });
                PickCell { key: i.to_string().into(), words: tf("Style {n}", &[("n", &(i + 1))]).into(), face: Drawn::Draw(face) }
            })
            .collect();
        self.drop("deck-word-art", Card::Cells(Cells { cells, across: 4, size: (46., 40.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    /// A line round the letters, in another color or width: what is not said
    /// stays as it is.
    pub(super) fn edge_letters(&mut self, color: Option<Value>, width: Option<f64>, cx: &mut Context<Self>) {
        let color = color.and_then(|c| strip::color_of(&c));
        let draw = move |s: &mut Session| {
            let color = color.clone();
            place::format_letters(s, &move |r| {
                let mut line = r.outline.clone().filter(|l| l.fill.as_ref().is_some_and(|f| !f.is_none())).unwrap_or_else(|| Line::solid(ColorRef::scheme(SchemeSlot::Tx1), 0.75));
                if let Some(color) = &color {
                    line.fill = Some(Fill::solid(color.clone()));
                }
                line.width = width.or(line.width);
                r.outline = Some(line);
            })
        };
        match self.cells_chosen() {
            Some(block) => self.as_one("Text Outline", |s| cells::each(s, block, &mut |s| draw(s)), cx),
            None => self.as_one("Text Outline", draw, cx),
        };
    }

    /// What was chosen in one of them, where it is one of these.
    pub(super) fn picked_more(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.photo_picked(what, key, cx) || self.ground_picked(what, key, cx) || self.table_effect_picked(what, key, cx) || self.thing_picked(what, key, cx) {
            return true;
        }
        match what {
            "deck-bullet-kinds" if key == "go:ink" => {
                self.stand_in("deck-bullet-ink", what);
                self.drop_colors("deck-bullet-ink", window, cx);
            }
            "deck-bullet-kinds" if key == "go:size" => {
                let rows = [50, 75, 100, 125, 150, 200].into_iter().map(|n| Entry::choice(format!("bullet-size:{n}"), "icons/dimensions.svg", format!("{n}%"))).collect();
                self.drop_rows("deck-bullet-size", what, rows, cx);
            }
            "deck-turn" => {
                self.run("transition.set", json!({ "kind": key }), cx);
                self.preview(true, cx);
            }
            "deck-path" | "deck-add-path" if key == "customPath" => self.path_begin(cx),
            "deck-move-ink" => self.move_ink(key, cx),
            "deck-comes" | "deck-stress" | "deck-goes" | "deck-path" => {
                let class = match what {
                    "deck-stress" => AnimClass::Emphasis,
                    "deck-goes" => AnimClass::Exit,
                    "deck-path" => AnimClass::Path,
                    _ => AnimClass::Entrance,
                };
                self.run("animation.set", json!({"effect": key, "class": class.xml()}), cx);
                self.preview(false, cx);
            }
            card if super::tools::ADDS.iter().any(|(c, _)| *c == card) => {
                let class = super::tools::ADDS.iter().find(|(c, _)| *c == card).map_or("entr", |(_, class)| class.xml());
                self.run("animation.add", json!({"effect": key, "class": class}), cx);
                self.preview(false, cx);
            }
            "deck-word-art" => {
                self.run("insert.wordArt", json!({"text": t("Your Text Here"), "style": key.parse::<u32>().unwrap_or(1)}), cx);
            }
            "deck-link-slide" => {
                if let Ok(n) = key.parse::<usize>() {
                    self.link_to(json!({ "slide": n }), cx);
                }
            }
            "deck-table-style" => {
                self.run("table.style", json!({ "style": key }), cx);
            }
            "deck-bullet-kinds" => self.format("format.bullets", if key == "off" { json!({"on": false}) } else { json!({"on": true, "char": key}) }, cx),
            "deck-language" => {
                let key = key.to_string();
                let set = move |s: &mut Session| place::format_letters(s, &|r| if key == "off" { r.no_proof = Some(true) } else { (r.lang, r.no_proof) = (Some(key.clone()), None) });
                match self.cells_chosen() {
                    Some(block) => self.as_one("Language", |s| cells::each(s, block, &mut |s| set(s)), cx),
                    None => self.as_one("Language", set, cx),
                };
            }
            "deck-number-kinds" if key == "from" => self.ask(Asked::From, "deck-number-kinds", window, cx),
            "deck-number-kinds" => self.format("format.numbering", if key == "off" { json!({"on": false}) } else { json!({"on": true, "scheme": key}) }, cx),
            "deck-bullet-ink" => {
                let ink = if key.starts_with(['{', '"']) { serde_json::from_str(key).unwrap_or(Value::Null) } else { json!(key) };
                self.bullet_as(json!({ "color": ink }), cx);
            }
            "deck-theme" => self.redress("design.theme", json!({ "name": key }), cx),
            "deck-quick" => {
                self.run("shape.quickStyle", json!({"index": key.parse::<u32>().unwrap_or(1)}), cx);
            }
            "deck-mix" | "deck-ground-mix" => {
                let Some((accent, way)) = key.split_once(',').and_then(|(a, w)| Some((a.parse().ok()?, w.parse::<i32>().ok()?))) else { return true };
                let [from, to] = mixed(accent);
                self.run(if what == "deck-mix" { "shape.fill" } else { "design.background" }, json!({"gradient": {"stops": [[0, from], [1, to]], "angle": way}}), cx);
            }
            _ => return false,
        }
        true
    }

    /// The bullets there are, in another color or size.
    pub(super) fn bullet_as(&mut self, mut with: Value, cx: &mut Context<Self>) {
        if let Some((true, sign)) = Look::of(self).list {
            (with["on"], with["char"]) = (json!(true), json!(sign));
            self.format("format.bullets", with, cx);
        }
    }

    // -- files

    fn ask_file(&mut self, takes: fn(&str) -> bool, then: impl FnOnce(&mut Self, Vec<u8>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let ask = crate::ask::one("deck-file", takes, cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let Some(bytes) = cx.background_spawn(async move { std::fs::read(file).ok() }).await else { return };
            let _ = this.update(cx, |this, cx| then(this, bytes, cx));
        })
        .detach();
    }

    pub(super) fn ask_fill(&mut self, cmd: &'static str, cx: &mut Context<Self>) {
        self.ask_file(
            crate::pictures::is_picture,
            move |this, bytes, cx| {
                if !this.run(cmd, json!({"picture": deckcraft_engine::cmd::base64_encode(&bytes)}), cx) {
                    cx.emit(DeckEvent::Said(t("This picture could not be read.").into()));
                }
            },
            cx,
        );
    }

    /// A slide for each line at the edge, with the lines under it.
    pub(super) fn ask_outline(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.ask_file(
            file_core::kinds::opens_name,
            |this, bytes, cx| {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if text.contains('\0') || text.trim().is_empty() || !this.run("slide.fromOutline", json!({ "text": text }), cx) {
                    cx.emit(DeckEvent::Said(t("The words of that file could not be put in.").into()));
                }
                this.list_in_view();
            },
            cx,
        );
    }
}

/// Every run of words on every slide, those of groups and tables among them,
/// and the ends of their paragraphs.
fn each_word(deck: &mut deckcraft_model::Presentation, of: &dyn Fn(&mut deckcraft_model::text::RunProps)) {
    use deckcraft_model::text::{RunProps, TextBody};
    fn body(text: &mut TextBody, of: &dyn Fn(&mut RunProps)) {
        for p in &mut text.paragraphs {
            p.runs.iter_mut().for_each(|r| of(&mut r.props));
            of(&mut p.end_props);
        }
    }
    fn each(shapes: &mut [Shape], of: &dyn Fn(&mut RunProps)) {
        for s in shapes {
            if let Some(text) = s.text.as_mut() {
                body(text, of);
            }
            match &mut s.kind {
                ShapeKind::Group { children, .. } => each(children, of),
                ShapeKind::Table(t) => t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| body(&mut c.text, of)),
                _ => {}
            }
        }
    }
    for slide in &mut deck.slides {
        each(&mut std::sync::Arc::make_mut(slide).shapes, of);
    }
}

#[cfg(test)]
mod tag_tests {
    use core::prelude::v1::test;

    #[test]
    fn a_language_reaches_every_word_of_a_deck() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/layout-check-powerpoint97.ppt");
        let mut deck = super::super::read(&path).unwrap().shown().clone();
        super::each_word(&mut deck, &|r| r.lang = Some("fr-FR".into()));
        let runs: Vec<_> = deck.slides.iter().flat_map(|s| &s.shapes).filter_map(|s| s.text.as_ref()).flat_map(|t| &t.paragraphs).flat_map(|p| &p.runs).collect();
        assert!(!runs.is_empty() && runs.iter().all(|r| r.props.lang.as_deref() == Some("fr-FR")));
    }
}
