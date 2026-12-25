//! The rest of a deck's tools: the rows under the first of each page, the
//! pages asked for less (what is said about the slides, how they are looked
//! at), and the libraries of bullets, numbers, themes, gradients and looks.
//! Every command offered is in `keep.rs`'s test of what a save keeps.

use deckcraft_engine::cmd::shape::quick_style_for;
use deckcraft_model::{resolve::Ctx, theme::builtin_themes, ColorRef};
use gpui::{linear_color_stop, linear_gradient};
use wordcraft_doc::section::NumFormat;

use super::strip::{self, Look};
use super::tools::Asked;
use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Draw, Face as Drawn, Row};
use crate::ribbon::{call, does, menu, row, row_on, set, under, Hue, Set};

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

const ACTIONS: [(&str, &str, &str); 7] = [
    ("back", "icons/arrow-left.svg", phrase("Previous Slide")),
    ("forward", "icons/arrow-right.svg", phrase("Next Slide")),
    ("beginning", "icons/arrow-bar-to-left.svg", phrase("First Slide")),
    ("end", "icons/arrow-bar-to-right.svg", phrase("Last Slide")),
    ("home", "icons/home.svg", phrase("Start")),
    ("information", "icons/info-circle.svg", phrase("Information")),
    ("return", "icons/arrow-back-up.svg", phrase("Slide Seen Last")),
];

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

fn notes_out() -> bool {
    NOTES_OUT.with(|n| {
        let out = n.get().unwrap_or_else(|| crate::kept().notes.unwrap_or(true));
        n.set(Some(out));
        out
    })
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

impl DeckPane {
    fn act(id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str) -> crate::ribbon::Tool<Self> {
        does(id, icon, words, cmd, json!({}))
    }

    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let look = Look::of(self);
        let (words, any) = (look.words, self.state().is_some_and(|s| s.current_slide().is_some()));
        let case = |mode: &str, icon: &'static str, words: &'static str| row("format.case", json!({ "mode": mode }), icon, t(words));
        let apart = |pt: f64, words: &'static str| row("format.spacing", json!({ "pt": pt }), "icons/letter-spacing.svg", t(words));
        let way = |dir: &str, icon: &'static str, words: &'static str| row("format.direction", json!({ "dir": dir }), icon, t(words));
        let edge = |width: f64| row("format.textOutline", json!({"color": {"scheme": "accent1"}, "width": width}), "icons/letter-a.svg", tf("Outline, {n} pt", &[("n", &width)]));
        let fit = |mode: &str, icon: &'static str, words: &'static str| row("format.autofit", json!({ "mode": mode }), icon, t(words));
        vec![
            under(Hue::Text, vec![
                Self::act("deck-larger", "icons/text-increase.svg", phrase("Larger"), "format.grow").live(words),
                Self::act("deck-smaller", "icons/text-decrease.svg", phrase("Smaller"), "format.shrink").live(words),
                menu(
                    "deck-case",
                    "icons/letter-case.svg",
                    phrase("Case"),
                    vec![
                        case("sentence", "icons/letter-case.svg", phrase("Sentence case")),
                        case("lower", "icons/letter-case-lower.svg", phrase("lowercase")),
                        case("upper", "icons/letter-case-upper.svg", phrase("UPPERCASE")),
                        case("title", "icons/letter-case.svg", phrase("Capitalize Each Word")),
                        case("toggle", "icons/letter-case-toggle.svg", phrase("tOGGLE cASE")),
                    ],
                )
                .live(words),
                menu(
                    "deck-dress",
                    "icons/letter-a.svg",
                    phrase("Text Effects"),
                    vec![
                        row("format.textShadow", json!({}), "icons/shadow.svg", t("Shadow")),
                        row("format.caps", json!({"caps": "small"}), "icons/letter-case.svg", t("Small Capitals")),
                        row("format.caps", json!({"caps": "all"}), "icons/letter-case-upper.svg", t("Shown in Capitals")),
                        row("format.caps", json!({"caps": "none"}), "icons/letter-case-lower.svg", t("Capitals as Written")),
                        Entry::Rule,
                        edge(0.75),
                        edge(1.5),
                        row("format.textOutline", json!({}), "icons/ban.svg", t("No Outline")),
                    ],
                )
                .live(words),
                menu("deck-apart", "icons/letter-spacing.svg", phrase("Character Spacing"), vec![apart(-3., phrase("Very Tight")), apart(-1.5, phrase("Tight")), apart(0., phrase("Normal")), apart(3., phrase("Loose")), apart(6., phrase("Very Loose"))]).live(words),
            ]),
            under(Hue::Lay, vec![
                call("deck-bullet-ink", "icons/color-swatch.svg", phrase("Bullet Color"), |this: &mut Self, w, cx| this.drop_colors("deck-bullet-ink", w, cx)).live(words && look.list.as_ref().is_some_and(|l| l.0)),
                menu("deck-bullet-size", "icons/dimensions.svg", phrase("Bullet Size"), [50, 75, 100, 125, 150, 200].into_iter().map(|n| Entry::choice(format!("bullet-size:{n}"), "icons/dimensions.svg", format!("{n}%"))).collect()).live(words && look.list.as_ref().is_some_and(|l| l.0)),
                does("deck-distribute", "icons/arrows-horizontal.svg", phrase("Distribute"), "format.paragraph", json!({"align": "distributed"})).live(words),
                menu(
                    "deck-text-way",
                    "icons/text-orientation.svg",
                    phrase("Text Direction"),
                    vec![way("horizontal", "icons/text-direction-ltr.svg", phrase("Across")), way("rotate90", "icons/arrow-down.svg", phrase("Down the Page")), way("rotate270", "icons/arrow-up.svg", phrase("Up the Page")), way("stacked", "icons/arrows-vertical.svg", phrase("Letters Stacked"))],
                )
                .live(words),
                menu(
                    "deck-fit",
                    "icons/text-wrap-column.svg",
                    phrase("Text Fit"),
                    vec![
                        fit("none", "icons/minus.svg", phrase("Text Stays Its Size")),
                        fit("shrink", "icons/text-decrease.svg", phrase("Text Shrinks to Fit")),
                        fit("resize", "icons/dimensions.svg", phrase("Shape Grows with the Text")),
                        Entry::Rule,
                        row("format.wrap", json!({"on": true}), "icons/text-wrap.svg", t("Lines Break at the Edge")),
                        row("format.wrap", json!({"on": false}), "icons/arrow-right.svg", t("Lines Run On")),
                    ],
                )
                .live(words),
                call("deck-text-air", "icons/box-padding.svg", phrase("Text Margins…"), |this: &mut Self, w, cx| this.ask(Asked::Air, "deck-text-air", w, cx)).live(words),
            ]),
            under(Hue::Plain, vec![
                Self::act("deck-slide-twice", "icons/copy-plus.svg", phrase("Duplicate Slide"), "slide.duplicate").live(any),
                Self::act("deck-slide-gone", "icons/trash.svg", phrase("Delete Slide"), "slide.delete").live(any),
                Self::act("deck-take-all", "icons/select-all.svg", phrase("Select All"), "edit.selectAll").live(any),
            ]),
        ]
    }

    pub(super) fn insert_more(&self) -> Vec<Set<Self>> {
        let any = self.state().is_some_and(|s| s.current_slide().is_some());
        vec![
            under(Hue::Look, vec![
                does("deck-word-art", "icons/letter-a.svg", phrase("Word Art"), "insert.wordArt", json!({"text": t("Your Words Here"), "style": 1})).live(any),
                menu("deck-action", "icons/hand-finger.svg", phrase("Action Button"), ACTIONS.iter().map(|(kind, icon, words)| row("insert.actionButton", json!({ "kind": kind }), icon, t(words))).collect()).live(any),
            ]),
            under(Hue::Put, vec![call("deck-outline", "icons/file-import.svg", phrase("Slides from an Outline…"), Self::ask_outline)]),
        ]
    }

    pub(super) fn design_more(&self) -> Vec<Set<Self>> {
        let turned = self.deck().map(|d| d.slide_size).unwrap_or_default();
        vec![
            under(Hue::Put, vec![
                call("deck-ground-mix", "icons/background.svg", phrase("Background Gradient"), |this: &mut Self, w, cx| this.drop_mixes("deck-ground-mix", w, cx)),
                call("deck-ground-picture", "icons/photo.svg", phrase("Background Picture…"), |this: &mut Self, w, cx| this.ask_fill("design.background", w, cx)),
            ]),
            under(Hue::Lay, vec![
                does("deck-paper-turn", "icons/rotate.svg", phrase("Turn the Slides"), "design.slideSize", json!({"w": turned.height, "h": turned.width})),
            ]),
        ]
    }

    pub(super) fn motion_more(&self, also: Vec<Entry>) -> Vec<Set<Self>> {
        let chosen = self.thing_shape().is_some();
        let moves = self.slide_now().is_some_and(|s| !s.animations.is_empty());
        let has = self.moving().map(|(_, a)| a.delay_ms);
        vec![under(Hue::Data, vec![
            menu("deck-anim-also", "icons/plus.svg", phrase("Another Animation"), also).live(chosen),
            menu("deck-anim-wait", "icons/stopwatch.svg", phrase("Delay"), [0, 250, 500, 1000, 2000, 3000, 5000].map(|ms| row_on("animation.timing", json!({ "delay": ms }), "icons/stopwatch.svg", super::tools::secs(ms), has == Some(ms))).into()).live(has.is_some()),
            Self::act("deck-anim-none", "icons/eraser.svg", phrase("Remove All on This Slide"), "animation.clear").live(moves),
        ])]
    }

    pub(super) fn review_page(&self) -> Vec<Set<Self>> {
        let slide = self.slide_now();
        let writes = self.kept.takes_comments();
        vec![
            set(Hue::Put, vec![
                call("deck-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(Asked::Comment, "deck-comment", w, cx)).live(slide.is_some() && writes),
                menu("deck-comments", "icons/message.svg", phrase("Comments"), self.comment_rows(None)).live(slide.is_some_and(|s| !s.comments.is_empty())),
                does("deck-comments-gone", "icons/trash.svg", phrase("Delete All Comments"), "comment.delete", json!({"all": true})).live(writes && self.deck().is_some_and(|d| d.slides.iter().any(|s| !s.comments.is_empty()))),
            ]),
            set(Hue::Plain, vec![call("deck-find", "icons/search.svg", phrase("Find (⌘F)"), |this: &mut Self, w, cx| this.find_turn(w, cx)).short(phrase("Find")).lit(self.finding())]),
        ]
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
            rows.extend(std::iter::once(c).chain(&c.replies).map(|c| Entry::Note(if c.author.is_empty() { c.text.clone() } else { format!("{}: {}", c.author, c.text) }.into())));
            if self.kept.takes_comments() {
                rows.push(row("comment.delete", json!({ "index": i }), "icons/trash.svg", t("Delete Comment")));
            }
        }
        rows
    }

    pub(super) fn view_page(&self) -> Vec<Set<Self>> {
        let go = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str| Self::act(id, icon, words, cmd);
        vec![
            set(Hue::Lay, vec![
                call("deck-navigate", "icons/layout-sidebar.svg", phrase("Navigation"), |this: &mut Self, _, cx| this.toggle_side(cx)).lit(self.side_out()),
                call("deck-notes-out", "icons/notes.svg", phrase("Notes"), |_: &mut Self, _, cx| {
                    let to = !notes_out();
                    NOTES_OUT.with(|n| n.set(Some(to)));
                    crate::on(|ui| ui.notes = Some(to));
                    cx.notify();
                })
                .lit(notes_out()),
            ]),
            set(Hue::Data, vec![
                call("deck-view-fit", "icons/focus-2.svg", phrase("Fit Page"), |this: &mut Self, _, cx| this.zoom_to(Fit::Page, None, cx)).lit(self.fit == Fit::Page),
                call("deck-view-actual", "icons/zoom-reset.svg", phrase("Actual Size"), |this: &mut Self, _, cx| this.zoom_to(Fit::At(1.), None, cx)).lit(self.fit == Fit::At(1.)),
                call("deck-view-wide", "icons/width-wide.svg", phrase("Fit Width"), |this: &mut Self, _, cx| this.zoom_to(Fit::Width, None, cx)).lit(self.fit == Fit::Width),
                call("deck-view-whole", "icons/file.svg", phrase("Whole Slide"), |this: &mut Self, _, cx| this.zoom_to(Fit::Whole, None, cx)).lit(self.fit == Fit::Whole),
            ]),
            set(Hue::Lay, vec![go("deck-first", "icons/arrow-bar-to-left.svg", phrase("First Slide"), "slide.first"), go("deck-last", "icons/arrow-bar-to-right.svg", phrase("Last Slide"), "slide.last")]),
        ]
    }

    /// The tools a shape has besides.
    pub(super) fn shape_more(&self) -> Vec<Set<Self>> {
        let many = self.state().map_or(0, |s| s.selection.shapes.len()) > 1;
        let join = |op: &str, icon: &'static str, words: &'static str| row("shape.merge", json!({ "op": op }), icon, t(words));
        let clear = |n: i32| row("shape.fill", json!({"transparency": n as f64 / 100.}), "icons/droplet-half.svg", format!("{n}%"));
        vec![
            under(Hue::Look, vec![
                call("deck-quick", "icons/palette.svg", phrase("Shape Style"), Self::drop_looks),
                call("deck-mix", "icons/background.svg", phrase("Gradient"), |this: &mut Self, w, cx| this.drop_mixes("deck-mix", w, cx)),
                call("deck-fill-picture", "icons/photo.svg", phrase("Picture Fill…"), |this: &mut Self, w, cx| this.ask_fill("shape.fill", w, cx)),
                menu("deck-clear-fill", "icons/droplet-half.svg", phrase("Transparency"), [0, 15, 30, 50, 65, 80, 95].into_iter().map(clear).collect()),
            ]),
            under(Hue::Data, vec![
                menu(
                    "deck-merge",
                    "icons/layers-union.svg",
                    phrase("Merge Shapes"),
                    vec![
                        join("union", "icons/layers-union.svg", phrase("Union")),
                        join("combine", "icons/layers-difference.svg", phrase("Combine")),
                        join("fragment", "icons/layout-grid.svg", phrase("Fragment")),
                        join("intersect", "icons/layers-intersect.svg", phrase("Intersect")),
                        join("subtract", "icons/layers-subtract.svg", phrase("Subtract")),
                    ],
                )
                .live(many),
                call("deck-angle", "icons/angle.svg", phrase("Rotation…"), |this: &mut Self, w, cx| this.ask(Asked::Angle, "deck-angle", w, cx)),
            ]),
        ]
    }

    pub(super) fn picture_more(&self) -> Vec<Set<Self>> {
        vec![under(Hue::Put, vec![
            call("deck-change", "icons/transform.svg", phrase("Crop to Shape"), Self::drop_changes),
            call("deck-angle", "icons/angle.svg", phrase("Rotation…"), |this: &mut Self, w, cx| this.ask(Asked::Angle, "deck-angle", w, cx)),
        ])]
    }

    pub(super) fn table_more(&self) -> Vec<Set<Self>> {
        vec![under(Hue::Lay, vec![
            call("deck-cell-size", "icons/dimensions.svg", phrase("Cell Size…"), |this: &mut Self, w, cx| this.ask(Asked::Cell, "deck-cell-size", w, cx)).live(self.cell_now().is_some()),
            call("deck-cell-line", "icons/pencil-simple.svg", phrase("Table Without Shading"), |this: &mut Self, _, cx| {
                let Some(ShapeKind::Table(t)) = this.thing_shape().map(|s| &s.kind) else { return };
                let all: Vec<_> = (0..t.n_rows()).flat_map(|r| (0..t.n_cols()).map(move |c| [r, c])).collect();
                this.run("table.cellFill", json!({"none": true, "cells": all}), cx);
            }),
        ])]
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
        self.drop("deck-bullet-kinds", Card::Cells(Cells { cells, across: 6, size: (44., 38.), named: false, chosen: now, more: Vec::new() }), window, cx);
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

    fn drop_mixes(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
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
    fn drop_looks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// What was chosen in one of them, where it is one of these.
    pub(super) fn picked_more(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match what {
            "deck-bullet-kinds" => self.format("format.bullets", if key == "off" { json!({"on": false}) } else { json!({"on": true, "char": key}) }, cx),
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

    fn ask_fill(&mut self, cmd: &'static str, _: &mut Window, cx: &mut Context<Self>) {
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
    fn ask_outline(&mut self, _: &mut Window, cx: &mut Context<Self>) {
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
