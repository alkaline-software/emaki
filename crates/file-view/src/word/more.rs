//! The rest of a Word document's tools: what Home has under its first row,
//! the document's design, how it is looked at, what a picture, a shape, a
//! chart and a diagram have of their own, and the libraries of bullets,
//! numbers and lines.

use wordcraft_doc::para::WrapText;
use wordcraft_doc::props::{Align, Rgb, TextVert, VAlign};
use wordcraft_doc::section::NumFormat;
use wordcraft_doc::{para::OBJ, InlineObject, StoryRef};
use wordcraft_engine::cmd::{chart, design, format, lists, objects, smart_art};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Colors, Entry as Typed, Face as Look, List, Row};
use crate::ribbon::{call, does, menu, named, row, row_on, set, Do, Face, Hue, Set, Tool};

/// The signs a list's lines begin with.
const BULLETS: [&str; 17] = ["•", "○", "■", "□", "◆", "◇", "▪", "➢", "➤", "→", "✓", "✗", "★", "☆", "–", "—", "※"];

/// How a list counts: its key, the format's name, and what stands round
/// the number. The first five are the engine's own.
const NUMBERS: [(&str, &str, &str); 14] = [
    ("numbered", "decimal", "%1."),
    ("numberedParen", "decimal", "%1)"),
    ("upperLetter", "upperLetter", "%1."),
    ("lowerLetter", "lowerLetter", "%1)"),
    ("lowerRoman", "lowerRoman", "%1."),
    ("roman", "upperRoman", "%1."),
    ("letterDot", "lowerLetter", "%1."),
    ("paren", "decimal", "(%1)"),
    ("zero", "decimalZero", "%1."),
    ("circle", "decimalEnclosedCircle", "%1"),
    ("chinese", "chineseCounting", "%1、"),
    ("chineseParen", "chineseCounting", "（%1）"),
    ("article", "chineseCounting", "第%1条"),
    ("chapter", "decimal", "第%1章"),
];

/// Lists of several levels, each level by its format and what is round it,
/// and whether the levels are the headings' own.
const LEVELS: [(&str, bool, &[(&str, &str)]); 8] = [
    ("letters", false, &[("decimal", "%1."), ("lowerLetter", "%2."), ("lowerRoman", "%3.")]),
    ("parens", false, &[("decimal", "%1)"), ("lowerLetter", "%2)"), ("lowerRoman", "%3)")]),
    ("legal", false, &[("decimal", "%1."), ("decimal", "%1.%2."), ("decimal", "%1.%2.%3.")]),
    ("outline", false, &[("upperRoman", "%1."), ("upperLetter", "%2."), ("decimal", "%3.")]),
    ("chinese", false, &[("chineseCounting", "%1、"), ("chineseCounting", "（%2）"), ("decimal", "%3.")]),
    ("headings", true, &[("decimal", "%1"), ("decimal", "%1.%2"), ("decimal", "%1.%2.%3")]),
    ("headingsRoman", true, &[("upperRoman", "%1."), ("upperLetter", "%2."), ("decimal", "%3.")]),
    ("headingsChinese", true, &[("decimal", "第%1章"), ("decimal", "%1.%2"), ("decimal", "%1.%2.%3")]),
];

/// Lines, by the names the engine has for them under words and round them.
const UNDERLINES: [(&str, &str, &str); 9] = [
    ("single", "single", phrase("Single")),
    ("words", "single", phrase("Words Only")),
    ("double", "double", phrase("Double")),
    ("thick", "thick", phrase("Thick")),
    ("dotted", "dotted", phrase("Dotted")),
    ("dash", "dashed", phrase("Dashed")),
    ("dotDash", "dotDash", phrase("Dot Dash")),
    ("dotDotDash", "dotDotDash", phrase("Dot Dot Dash")),
    ("wave", "wave", phrase("Wave")),
];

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

/// Faces that go together, for the headings and for the words.
const PAIRS: [(&str, &str); 10] = [
    ("Aptos Display", "Aptos"),
    ("Calibri Light", "Calibri"),
    ("Cambria", "Calibri"),
    ("Georgia", "Georgia"),
    ("Times New Roman", "Times New Roman"),
    ("Arial", "Arial"),
    ("Helvetica Neue", "Helvetica Neue"),
    ("Garamond", "Garamond"),
    ("Palatino", "Palatino"),
    ("Gill Sans", "Gill Sans"),
];

/// What a number is as its format counts.
fn counted(format: &str, text: &str, n: u32) -> String {
    let of = NumFormat::from_ooxml(format);
    (1..=3).fold(text.to_string(), |s, level| s.replace(&format!("%{level}"), &of.format(n)))
}

pub(super) fn levels_json(which: &str) -> Option<Value> {
    let (_, heads, levels) = LEVELS.iter().find(|l| l.0 == which)?;
    let levels: Vec<Value> = levels
        .iter()
        .enumerate()
        .map(|(i, (format, text))| {
            let mut level = json!({"format": format, "text": text});
            if *heads {
                level["style"] = json!(format!("Heading{}", i + 1));
                level["alignedAt"] = json!(0);
                level["indentAt"] = json!(0);
                level["follow"] = json!("space");
            }
            level
        })
        .collect();
    Some(json!({"levels": levels, "apply": !heads}))
}

/// The nine places in a box, a row of three after another: each by the
/// engine's name for it on a page, its icon and its words.
pub(super) const NINE: [(&str, &str, &str); 9] = [
    ("topLeft", "icons/align-box-left-top.svg", phrase("Top Left")),
    ("topCenter", "icons/align-box-center-top.svg", phrase("Top Center")),
    ("topRight", "icons/align-box-right-top.svg", phrase("Top Right")),
    ("middleLeft", "icons/align-box-left-middle.svg", phrase("Middle Left")),
    ("middleCenter", "icons/align-box-center-middle.svg", phrase("Middle Center")),
    ("middleRight", "icons/align-box-right-middle.svg", phrase("Middle Right")),
    ("bottomLeft", "icons/align-box-left-bottom.svg", phrase("Bottom Left")),
    ("bottomCenter", "icons/align-box-center-bottom.svg", phrase("Bottom Center")),
    ("bottomRight", "icons/align-box-right-bottom.svg", phrase("Bottom Right")),
];

/// The engine's names for the middle three in a cell are others.
pub(super) fn in_cell(place: &str) -> &str {
    match place {
        "middleLeft" => "centerLeft",
        "middleCenter" => "center",
        "middleRight" => "centerRight",
        place => place,
    }
}

/// One of the nine places drawn: two lines of words in a cell, or a picture
/// on a page.
fn place_in(at: usize, page: bool) -> crate::office_ui::Draw {
    Rc::new(move |b, ink, window| {
        let (across, down) = ((at % 3) as f32 / 2., (at / 3) as f32 / 2.);
        let round = |v: Pixels| px(f32::from(v).round());
        let b = Bounds::new(point(round(b.left()) + px(2.), round(b.top()) + px(2.)), size(round(b.size.width) - px(4.), round(b.size.height) - px(4.)));
        window.paint_quad(outline(b, ink.opacity(0.45), BorderStyle::Solid).corner_radii(px(3.)));
        let part = |w: f32, h: f32, y: f32, window: &mut Window| {
            let from = b.origin + point(px(5.) + (b.size.width - px(10. + w)) * across, px(5. + y));
            window.paint_quad(fill(Bounds::new(from, size(px(w), px(h))), ink).corner_radii(px(if page { 2. } else { 0.75 })));
        };
        let tall = f32::from(b.size.height) - 10.;
        if page {
            part(11., 9., (tall - 9.) * down, window);
        } else {
            let y = (tall - 6.) * down;
            part(16., 1.5, y, window);
            part(10., 1.5, y + 4.5, window);
        }
    })
}

/// Tables with something in them, and words made one.
pub(super) fn ready_tables() -> Vec<Entry> {
    vec![
        row("table.quick", json!({"kind": "calendar"}), "icons/calendar.svg", t("Calendar")),
        row("table.quick", json!({"kind": "tabular"}), "icons/list-details.svg", t("List")),
        row("table.quick", json!({"kind": "matrix"}), "icons/border-all.svg", t("Matrix")),
        Entry::Rule,
        row("table.fromText", json!({"separator": "tab"}), "icons/insert-table.svg", t("Convert Text to Table (Tabs)")),
        row("table.fromText", json!({"separator": "comma"}), "icons/insert-table.svg", t("Convert Text to Table (Commas)")),
    ]
}

/// What a document writes of itself.
pub(super) fn fields() -> Vec<Entry> {
    let field = |instr: &str, icon: &'static str, words: &'static str| row("insert.field", json!({ "instr": instr }), icon, t(words));
    vec![
        field("PAGE", "icons/number-123.svg", phrase("Page Number")),
        field("NUMPAGES", "icons/files.svg", phrase("Number of Pages")),
        field("NUMWORDS", "icons/hash.svg", phrase("Number of Words")),
        field("FILENAME", "icons/file-text.svg", phrase("File Name")),
        Entry::Rule,
        field("TITLE", "icons/heading.svg", phrase("Title")),
        field("AUTHOR", "icons/user.svg", phrase("Author")),
        field("DATE \\@ \"yyyy-MM-dd\"", "icons/calendar.svg", phrase("Date, Updated Automatically")),
        field("TIME", "icons/stopwatch.svg", phrase("Time")),
    ]
}

pub(super) fn special() -> Vec<Entry> {
    let lone = |id: &str, icon: &'static str, words: &'static str| row(id, json!({}), icon, t(words));
    vec![
        lone("text.nbsp", "icons/space.svg", phrase("Nonbreaking Space")),
        lone("text.nbHyphen", "icons/minus.svg", phrase("Nonbreaking Hyphen")),
        lone("text.optionalHyphen", "icons/separator-vertical.svg", phrase("Optional Hyphen")),
        lone("text.emDash", "icons/minus.svg", phrase("Em Dash")),
        row("text.insert", json!({"text": "–"}), "icons/minus.svg", t("En Dash")),
        lone("text.lineBreak", "icons/arrow-back-up.svg", phrase("Manual Line Break")),
    ]
}

impl WordPane {
    pub(super) fn para_now(&self) -> Option<wordcraft_doc::resolve::ResolvedPara> {
        self.session.doc.para_at(&self.session.sel.focus).map(|p| self.session.doc.styles.resolve_para(&p.props))
    }

    // -- pages of tools

    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let st = format::state(&self.session);
        let on = |key: &str| st.get(key).and_then(Value::as_bool).unwrap_or(false);
        let p = self.para_now();
        let some = !self.session.sel.is_collapsed();
        let effect = |style: &str, words: &'static str| row("format.textEffects", json!({ "style": style }), "icons/letter-a.svg", t(words));
        let plain = |cmd: &str, key: &str, icon: &'static str, words: &'static str| row_on(cmd, json!({}), icon, t(words), on(key));
        let case = |mode: &str, icon: &'static str, words: &'static str| row("format.changeCase", json!({ "mode": mode }), icon, t(words));
        let edge = |kind: &str, icon: &'static str, words: &'static str| row("para.borders", json!({ "kind": kind }), icon, t(words));
        vec![
            set(Hue::Plain, vec![
                call("word-paste", "icons/clipboard.svg", phrase("Paste (⌘V)"), |this: &mut Self, _, cx| this.paste(cx)).kinds(
                    "word-paste-kinds",
                    phrase("Paste Options"),
                    Do::Menu(vec![Entry::choice("paste", "icons/clipboard.svg", t("Paste")), Entry::choice("paste-plain", "icons/clipboard-text.svg", t("Paste as Plain Text"))]),
                ),
                call("word-cut", "icons/scissors.svg", phrase("Cut (⌘X)"), |this: &mut Self, _, cx| this.copy(true, cx)).live(some),
                call("word-copy", "icons/copy.svg", phrase("Copy (⌘C)"), |this: &mut Self, _, cx| this.copy(false, cx)).live(some).reads(),
                call("word-paint", "icons/brush.svg", phrase("Format Painter"), Self::take_brush).lit(self.session.painter.is_some()),
            ]),
            set(Hue::Text, vec![
                does("word-larger", "icons/text-increase.svg", phrase("Increase Font Size"), "format.growFont", json!({})),
                does("word-smaller", "icons/text-decrease.svg", phrase("Decrease Font Size"), "format.shrinkFont", json!({})),
                menu(
                    "word-case",
                    "icons/letter-case.svg",
                    phrase("Change Case"),
                    vec![
                        case("sentence", "icons/letter-case.svg", phrase("Sentence case")),
                        case("lower", "icons/letter-case-lower.svg", phrase("lowercase")),
                        case("upper", "icons/letter-case-upper.svg", phrase("UPPERCASE")),
                        case("title", "icons/letter-case.svg", phrase("Capitalize Each Word")),
                        case("toggle", "icons/letter-case-toggle.svg", phrase("tOGGLE cASE")),
                        Entry::Rule,
                        plain("format.allCaps", "allCaps", "icons/letter-case-upper.svg", phrase("All Caps")),
                        plain("format.smallCaps", "smallCaps", "icons/letter-case.svg", phrase("Small Caps")),
                    ],
                ),
                does("word-strike", "icons/strikethrough.svg", phrase("Strikethrough"), "format.strikethrough", json!({})).lit(on("strike")),
                does("word-sub", "icons/subscript.svg", phrase("Subscript"), "format.subscript", json!({})).lit(on("subscript")),
                does("word-super", "icons/superscript.svg", phrase("Superscript"), "format.superscript", json!({})).lit(on("superscript")),
                menu(
                    "word-effects",
                    "icons/text-effects.svg",
                    phrase("Text Effects"),
                    vec![
                        effect("outlined", phrase("Outline|text")),
                        effect("hollow", phrase("Hollow")),
                        effect("gradient", phrase("Gradient Fill")),
                        effect("shadowed", phrase("Shadow")),
                        effect("glowing", phrase("Glow")),
                        effect("reflected", phrase("Reflection")),
                        Entry::Rule,
                        plain("format.emboss", "emboss", "icons/letter-a.svg", phrase("Emboss")),
                        plain("format.engrave", "engrave", "icons/letter-a.svg", phrase("Engrave")),
                        plain("format.doubleStrikethrough", "doubleStrike", "icons/strikethrough.svg", phrase("Double Strikethrough")),
                        plain("format.hidden", "hidden", "icons/eye-off.svg", phrase("Hidden Text")),
                        Entry::Rule,
                        row("format.textEffects", json!({"clear": true}), "icons/eraser.svg", t("No Effects")),
                    ],
                ),
                call("word-char-shade", "icons/text-shade.svg", phrase("Character Shading"), |this: &mut Self, w, cx| this.drop_plain_colors("word-char-shade", w, cx)),
                does("word-char-edge", "icons/text-frame.svg", phrase("Character Border"), "format.border", json!({})),
                menu(
                    "word-enclose",
                    "icons/circle-letter-a.svg",
                    phrase("Enclose Characters"),
                    [("circle", "icons/circle-letter-a.svg", phrase("Circle")), ("square", "icons/text-frame.svg", phrase("Square|shape")), ("triangle", "icons/triangle.svg", phrase("Triangle")), ("diamond", "icons/square-rotated.svg", phrase("Diamond"))]
                        .into_iter()
                        .map(|(shape, icon, words)| row("format.enclose", json!({ "shape": shape }), icon, t(words)))
                        .chain([Entry::Rule, row("format.enclose", json!({ "shape": null }), "icons/ban.svg", t("None"))])
                        .collect(),
                )
                .live(self.few_letters()),
                call("word-ruby", "icons/text-ruby.svg", phrase("Phonetic Guide…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Ruby, Some("word-ruby"), w, cx)).live(some),
                does("word-clear", "icons/text-clear.svg", phrase("Clear Formatting"), "format.clear", json!({})),
            ]),
            set(Hue::Lay, vec![
                does("word-spread", "icons/text-distribute.svg", phrase("Distributed"), "para.distribute", json!({})),
                menu(
                    "word-letters",
                    "icons/letter-spacing.svg",
                    phrase("Character Spacing"),
                    vec![
                        Entry::Note(t("Spacing|letters").into()),
                        row("format.spacing", json!({"points": -0.5}), "icons/letter-spacing.svg", tf("Condensed by {n} pt", &[("n", &0.5)])),
                        row("format.spacing", json!({"points": 0}), "icons/minus.svg", t("Normal")),
                        row("format.spacing", json!({"points": 1}), "icons/letter-spacing.svg", tf("Expanded by {n} pt", &[("n", &1)])),
                        row("format.spacing", json!({"points": 3}), "icons/letter-spacing.svg", tf("Expanded by {n} pt", &[("n", &3)])),
                        Entry::Rule,
                        Entry::Note(t("Scale|letters").into()),
                        row("format.scale", json!({"percent": 80}), "icons/arrows-horizontal.svg", "80%"),
                        row("format.scale", json!({"percent": 100}), "icons/arrows-horizontal.svg", "100%"),
                        row("format.scale", json!({"percent": 150}), "icons/arrows-horizontal.svg", "150%"),
                        Entry::Rule,
                        Entry::Note(t("Position").into()),
                        row("format.position", json!({"points": 3}), "icons/arrow-up.svg", t("Raised")),
                        row("format.position", json!({"points": -3}), "icons/arrow-down.svg", t("Lowered")),
                        row("format.position", json!({"points": 0}), "icons/minus.svg", t("Normal")),
                    ],
                ),
                menu(
                    "word-para-sort",
                    "icons/sort-ascending.svg",
                    phrase("Sort"),
                    vec![row("para.sort", json!({}), "icons/sort-ascending.svg", t("Sort Ascending")), row("para.sort", json!({"descending": true}), "icons/sort-descending.svg", t("Sort Descending"))],
                ),
                self.marks_tool("word-marks"),
                call("word-ground", "icons/paint-bucket.svg", phrase("Shading"), |this: &mut Self, w, cx| this.drop_plain_colors("word-ground", w, cx)).face(Face::Color(p.as_ref().and_then(|p| p.shading).map(ink))),
                menu(
                    "word-edges",
                    "icons/border-all.svg",
                    phrase("Borders"),
                    vec![
                        edge("bottom", "icons/border-bottom.svg", phrase("Bottom Border")),
                        edge("top", "icons/border-top.svg", phrase("Top Border")),
                        edge("left", "icons/border-left.svg", phrase("Left Border")),
                        edge("right", "icons/border-right.svg", phrase("Right Border")),
                        edge("outside", "icons/border-outer.svg", phrase("Outside Borders")),
                        edge("all", "icons/border-all.svg", phrase("All Borders")),
                        edge("none", "icons/border-none.svg", phrase("No Borders")),
                        Entry::Rule,
                        row("insert.horizontalLine", json!({}), "icons/minus.svg", t("Horizontal Line")),
                    ],
                ),
                menu("word-home-para", "icons/paragraph.svg", phrase("Paragraph"), vec![Entry::choice("ask:paragraph", "icons/paragraph.svg", t("Paragraph…")), Entry::choice("ask:tab", "icons/arrow-bar-to-right.svg", t("Tabs…"))]),
            ]),
            set(Hue::Look, vec![menu(
                "word-styles",
                "icons/text-style.svg",
                phrase("Styles"),
                vec![Entry::choice("ask:style", "icons/plus.svg", t("New Style…")), row("styles.updateToMatch", json!({}), "icons/refresh.svg", t("Update to Match Selection"))],
            )]),
            set(Hue::Plain, vec![
                call("word-replace", "icons/replace.svg", phrase("Replace"), |this: &mut Self, w, cx| this.find_turn(true, w, cx)).lit(self.replacing()),
                does("word-all-of-it", "icons/select-all.svg", phrase("Select All"), "select.all", json!({})).reads(),
            ]),
        ]
    }

    /// Whether one letter or two are chosen, all that a ring goes round.
    fn few_letters(&self) -> bool {
        let (a, b) = self.session.sel.ordered();
        a.path == b.path && self.session.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off)).is_some_and(|s| !s.contains(OBJ) && (1..=2).contains(&s.chars().take(3).count()))
    }

    fn marks_tool(&self, id: &'static str) -> Tool<Self> {
        does(id, "icons/pilcrow.svg", phrase("Formatting Marks"), "view.marks", json!({})).lit(self.session.view.marks).reads()
    }

    pub(super) fn design_page(&self) -> Vec<Set<Self>> {
        let doc = &self.session.doc;
        let set_of = |name: &str, words: &'static str| row("design.styleSet", json!({ "name": name }), "icons/heading.svg", t(words));
        let p = &doc.styles.default_para;
        let now = (p.space_after, p.line_spacing);
        let air = |value: &str, words: &'static str, after: f32, line: f32| row_on("design.paragraphSpacing", json!({ "value": value }), "icons/line-height.svg", t(words), now == (Some(after), Some(wordcraft_doc::props::LineSpacing::Multiple(line))));
        vec![
            named(Hue::Look, vec![
                call("word-theme", "icons/palette.svg", phrase("Theme"), |this: &mut Self, w, cx| this.drop_themes("word-theme", w, cx)),
                menu(
                    "word-style-set",
                    "icons/heading.svg",
                    phrase("Style Set"),
                    vec![
                        set_of("default", phrase("Default")),
                        set_of("basic", phrase("Basic")),
                        set_of("lines", phrase("Lines|style")),
                        set_of("shaded", phrase("Shaded")),
                        set_of("casual", phrase("Casual")),
                        set_of("centered", phrase("Centered")),
                        set_of("minimalist", phrase("Minimalist")),
                        set_of("title", phrase("Large Titles")),
                    ],
                ),
                call("word-theme-ink", "icons/color-swatch.svg", phrase("Theme Colors"), |this: &mut Self, w, cx| this.drop_themes("word-theme-ink", w, cx)),
                call("word-theme-fonts", "icons/typography.svg", phrase("Theme Fonts"), Self::drop_pairs),
                menu(
                    "word-air",
                    "icons/line-height.svg",
                    phrase("Paragraph Spacing"),
                    vec![air("default", phrase("Default"), 8., 1.15), air("none", phrase("No Paragraph Space"), 0., 1.), air("compact", phrase("Compact"), 4., 1.), air("tight", phrase("Tight|paragraph"), 6., 1.15), air("open", phrase("Open|paragraph"), 10., 1.15), air("relaxed", phrase("Relaxed"), 6., 1.5), air("double", phrase("Double|paragraph"), 8., 2.)],
                )
                .short(phrase("Spacing")),
            ]),
            named(Hue::Put, vec![
                call("word-paper-ink", "icons/paint-bucket.svg", phrase("Page Color"), Self::drop_paper_color).face(Face::Color(doc.settings.page_color.map(ink))),
                call("word-frame", "icons/border-outer.svg", phrase("Page Borders"), |this: &mut Self, w, cx| this.drop_lines("word-frame", w, cx)),
            ]),
        ]
    }


    pub(super) fn view_page(&self) -> Vec<Set<Self>> {
        let zoom = |id: &'static str, icon: &'static str, words: &'static str, to: Fit| Tool { lit: if self.fit == to { crate::office_ui::Lit::On } else { crate::office_ui::Lit::Off }, ..call(id, icon, words, match to {
            Fit::Page => |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.zoom_to(Fit::Page, None, cx),
            Fit::Width => |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.zoom_to(Fit::Width, None, cx),
            Fit::Whole => |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.zoom_to(Fit::Whole, None, cx),
            Fit::At(_) => |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.zoom_to(Fit::At(1.), None, cx),
        }) }
        .reads();
        vec![
            named(Hue::Lay, vec![
                call("word-navigate", "icons/layout-sidebar.svg", phrase("Navigation"), |this: &mut Self, _, cx| this.toggle_side(cx)).lit(self.side_out()).reads(),
                call("word-ruler", "icons/ruler-2.svg", phrase("Ruler"), |_: &mut Self, _, cx| ruler::turn(cx)).lit(ruler::out()).reads(),
                self.marks_tool("word-view-marks").short(phrase("Marks")),
            ]),
            named(Hue::Data, vec![zoom("word-view-fit", "icons/focus-2.svg", phrase("Fit Page"), Fit::Page), zoom("word-view-wide", "icons/width-wide.svg", phrase("Fit Width"), Fit::Width), zoom("word-view-page", "icons/file.svg", phrase("Whole Page"), Fit::Whole), zoom("word-view-whole", "icons/zoom-reset.svg", phrase("Actual Size"), Fit::At(1.))]),
        ]
    }

    // -- things: pictures, shapes, charts and diagrams

    pub(super) fn picture_page(&self) -> Vec<Set<Self>> {
        let look = |cmd: &str, with: Value, icon: &'static str, words: &'static str| row(cmd, with, icon, t(words));
        let mut sets = vec![
            named(Hue::Look, vec![
                call("word-crop", "icons/crop.svg", phrase("Crop…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Crop, Some("word-crop"), w, cx)),
                menu(
                    "word-pic-style",
                    "icons/frame.svg",
                    phrase("Picture Style"),
                    vec![
                        look("picture.style", json!({"style": "simpleFrame"}), "icons/square.svg", phrase("Thin Frame")),
                        look("picture.style", json!({"style": "thickFrame"}), "icons/frame.svg", phrase("Thick Frame")),
                        look("picture.style", json!({"style": "rounded"}), "icons/border-radius.svg", phrase("Rounded")),
                        look("picture.style", json!({"style": "softEdge"}), "icons/blur.svg", phrase("Soft Edges")),
                        look("picture.style", json!({"style": "shadow"}), "icons/shadow.svg", phrase("Shadow")),
                    ],
                )
                .short(phrase("Style")),
                call("word-pic-edge", "icons/pencil.svg", phrase("Picture Border"), |this: &mut Self, w, cx| this.drop_plain_colors("word-pic-edge", w, cx)).face(Face::Color(None)).short(phrase("Border")),
            ]),
            named(Hue::Look, vec![
                menu(
                    "word-pic-light",
                    "icons/brightness-up.svg",
                    phrase("Corrections"),
                    vec![
                        row("picture.corrections", json!({"brightness": 20}), "icons/brightness-up.svg", tf("Brightness: {n}", &[("n", &"+20%")])),
                        row("picture.corrections", json!({"brightness": -20}), "icons/brightness-down.svg", tf("Brightness: {n}", &[("n", &"-20%")])),
                        row("picture.corrections", json!({"contrast": 20}), "icons/contrast-2.svg", tf("Contrast: {n}", &[("n", &"+20%")])),
                        row("picture.corrections", json!({"contrast": -20}), "icons/contrast-2.svg", tf("Contrast: {n}", &[("n", &"-20%")])),
                        look("picture.corrections", json!({"sharpen": 40}), "icons/focus-2.svg", phrase("Sharpen")),
                        look("picture.corrections", json!({"sharpen": -40}), "icons/blur.svg", phrase("Soften")),
                    ],
                ),
                menu(
                    "word-pic-ink",
                    "icons/color-swatch.svg",
                    phrase("Picture Color"),
                    vec![
                        look("picture.color", json!({"mode": "grayscale"}), "icons/circle-half.svg", phrase("Grayscale")),
                        look("picture.color", json!({"mode": "sepia"}), "icons/photo.svg", phrase("Sepia")),
                        look("picture.color", json!({"mode": "washout"}), "icons/droplet.svg", phrase("Washout")),
                        look("picture.color", json!({"mode": "blackAndWhite"}), "icons/contrast-2.svg", phrase("Black and White")),
                        look("picture.color", json!({"mode": "saturation", "saturation": 200}), "icons/palette.svg", phrase("Saturation: 200%")),
                    ],
                )
                .short(phrase("Color")),
                menu(
                    "word-pic-art",
                    "icons/wand.svg",
                    phrase("Artistic Effects"),
                    vec![
                        look("picture.effects", json!({"effect": "blur"}), "icons/blur.svg", phrase("Blur")),
                        look("picture.effects", json!({"effect": "invert"}), "icons/contrast-2.svg", phrase("Invert")),
                        look("picture.effects", json!({"effect": "posterize"}), "icons/stack-2.svg", phrase("Posterize")),
                        look("picture.effects", json!({"effect": "pixelate"}), "icons/grid-4x4.svg", phrase("Pixelate")),
                    ],
                )
                .short(phrase("Effects")),
            ]),
            set(Hue::Put, vec![
                menu("word-pic-clear", "icons/droplet-half.svg", phrase("Transparency"), [0, 20, 40, 60, 80].into_iter().map(|p| row("picture.transparency", json!({ "percent": p }), "icons/droplet-half.svg", format!("{p}%"))).collect()),
                does("word-pic-ground", "icons/background.svg", phrase("Remove Background"), "picture.removeBackground", json!({})),
                call("word-pic-change", "icons/replace.svg", phrase("Change Picture…"), Self::ask_other_picture),
                does("word-pic-reset", "icons/refresh.svg", phrase("Reset Picture"), "picture.reset", json!({})),
            ]),
        ];
        sets.extend(self.arrange(true));
        sets
    }

    /// Where a thing stands and how large, the same for every kind of them.
    /// A chart and a diagram stand in the text, where the engine keeps them.
    fn arrange(&self, moves: bool) -> Vec<Set<Self>> {
        let wrap = self.wrap_here();
        let way = |value: &'static str, icon: &'static str, words: &'static str| row_on("arrange.wrap", json!({"wrap": value}), icon, t(words), wrap == Some(value));
        let align = |value: &'static str, icon: &'static str, words: &'static str| {
            // In the text a picture stands as its paragraph does.
            let (cmd, with) = if wrap == Some("inline") { ("para.align", json!({"value": value})) } else { ("arrange.align", json!({"value": value})) };
            row(cmd, with, icon, t(words))
        };
        let float = objects::object_selection(&self.session).and_then(|(_, o)| o.frame()).map(|(_, _, f)| f);
        let sides = float.map(|f| f.wrap_text).unwrap_or_default();
        let side = |of: &str, icon: &'static str, words: &'static str, on: WrapText| row_on("arrange.wrapText", json!({ "side": of }), icon, t(words), sides == on);
        // In front of the words or behind them is what bringing forward and sending back come to here.
        let mut ways = vec![
            way("inline", "icons/align-left.svg", phrase("In Line with Text")),
            way("square", "icons/text-wrap.svg", phrase("Square")),
            way("tight", "icons/shapes.svg", phrase("Tight|wrap")),
            way("topAndBottom", "icons/line-height.svg", phrase("Top and Bottom")),
            way("behindText", "icons/send-back.svg", phrase("Behind Text")),
            way("inFrontOfText", "icons/bring-front.svg", phrase("In Front of Text")),
        ];
        if matches!(wrap, Some("square" | "tight" | "through")) {
            ways.extend([
                Entry::Rule,
                side("bothSides", "icons/align-center.svg", phrase("Both Sides"), WrapText::BothSides),
                side("left", "icons/align-left.svg", phrase("Left Only"), WrapText::Left),
                side("right", "icons/align-right.svg", phrase("Right Only"), WrapText::Right),
                side("largest", "icons/text-wrap.svg", phrase("Largest Only"), WrapText::Largest),
            ]);
        }
        if let Some(f) = float.filter(|_| wrap != Some("inline")) {
            let with = objects::moves_with_text(f);
            ways.extend([Entry::Rule, row_on("arrange.moveWithText", json!({ "value": !with }), "icons/link.svg", t("Move with Text"), with)]);
        }
        let turn = |to: &str, icon: &'static str, words: &'static str| row("arrange.rotate", json!({ "direction": to }), icon, t(words));
        let mut lay = Vec::new();
        if moves {
            lay.extend([menu("word-wrap", "icons/text-wrap.svg", phrase("Wrap Text|picture"), ways), call("word-pic-spot", "icons/layout-grid.svg", phrase("Position"), Self::drop_spots)]);
        }
        lay.push(
            menu("word-pic-align", "icons/layout-align-center.svg", phrase("Align"), vec![align("left", "icons/layout-align-left.svg", phrase("Align Left|objects")), align("center", "icons/layout-align-center.svg", phrase("Align Center|objects")), align("right", "icons/layout-align-right.svg", phrase("Align Right|objects"))]),
        );
        if moves {
            lay.push(menu(
                "word-pic-turn",
                "icons/rotate-clockwise.svg",
                phrase("Rotate"),
                vec![
                    turn("right", "icons/rotate-clockwise.svg", phrase("Rotate Right")),
                    turn("left", "icons/rotate.svg", phrase("Rotate Left")),
                    turn("flipVertical", "icons/flip-vertical.svg", phrase("Flip Vertical")),
                    turn("flipHorizontal", "icons/flip-horizontal.svg", phrase("Flip Horizontal")),
                    Entry::Rule,
                    Entry::choice("ask:angle", "icons/angle.svg", t("Rotation…")),
                ],
            ));
        }
        lay.push(call("word-pic-size", "icons/dimensions.svg", phrase("Size…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Size, Some("word-pic-size"), w, cx)).live(self.sizes()));
        vec![
            set(Hue::Lay, lay),
            set(Hue::Text, vec![
                call("word-pic-caption", "icons/text-caption.svg", phrase("Caption"), |this: &mut Self, w, cx| this.ask(ask::Asked::Caption("Figure"), Some("word-pic-caption"), w, cx)),
                call("word-pic-alt", "icons/accessibility.svg", phrase("Alt Text…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Alt, Some("word-pic-alt"), w, cx)),
            ]),
            set(Hue::Plain, vec![does("word-pic-gone", "icons/trash.svg", phrase("Delete"), "text.delete", json!({}))]),
        ]
    }

    pub(super) fn shape_page(&self) -> Vec<Set<Self>> {
        let mut sets = match objects::object_selection(&self.session) {
            Some((_, InlineObject::Shape { fill, stroke, story, .. })) => self.shape_sets(*fill, *stroke, *story),
            Some((_, InlineObject::Group { .. })) => vec![named(Hue::Lay, vec![does("word-ungroup", "icons/ungroup.svg", phrase("Ungroup"), "arrange.ungroup", json!({}))])],
            _ => Vec::new(),
        };
        sets.extend(self.arrange(true));
        sets
    }

    fn shape_sets(&self, fill: Option<Rgb>, stroke: Option<Rgb>, story: Option<u32>) -> Vec<Set<Self>> {
        let become_ = |kind: &str, icon: &'static str, words: &'static str| row("shape.change", json!({ "kind": kind }), icon, t(words));
        let look = |with: Value, icon: &'static str, words: &'static str| row("shape.effects", with, icon, t(words));
        let mut own = vec![
            call("word-shape-fill", "icons/paint-bucket.svg", phrase("Shape Fill"), |this: &mut Self, w, cx| this.drop_plain_colors("word-shape-fill", w, cx)).face(Face::Color(fill.map(ink))).short(phrase("Fill")),
            call("word-shape-edge", "icons/pencil.svg", phrase("Shape Outline"), |this: &mut Self, w, cx| this.drop_plain_colors("word-shape-edge", w, cx)).face(Face::Color(stroke.map(ink))).short(phrase("Outline")),
            menu(
                "word-shape-look",
                "icons/blend-mode.svg",
                phrase("Shape Effects"),
                vec![
                    look(json!({"shadow": "offsetBottomRight"}), "icons/shadow.svg", phrase("Shadow")),
                    look(json!({"glow": 8}), "icons/sun.svg", phrase("Glow")),
                    look(json!({"softEdge": 5}), "icons/blur.svg", phrase("Soft Edges")),
                    Entry::Rule,
                    look(json!({"shadow": null, "glow": null, "softEdge": null}), "icons/ban.svg", phrase("None")),
                ],
            )
            .short(phrase("Effects")),
        ];
        let Some(body) = story.and_then(|id| self.session.doc.parts.get(&id)).map(|p| p.body) else {
            own.push(menu(
                "word-shape-change",
                "icons/shapes.svg",
                phrase("Change Shape"),
                vec![
                    become_("rectangle", "icons/square.svg", phrase("Rectangle")),
                    become_("roundedRectangle", "icons/squircle.svg", phrase("Rounded Rectangle")),
                    become_("ellipse", "icons/circle.svg", phrase("Oval")),
                    become_("triangle", "icons/triangle.svg", phrase("Triangle")),
                    become_("diamond", "icons/square-rotated.svg", phrase("Diamond")),
                    become_("star", "icons/star.svg", phrase("Star")),
                    become_("heart", "icons/heart.svg", phrase("Heart")),
                ],
            ));
            return vec![named(Hue::Look, own)];
        };
        // One with words in it has theirs too.
        let turn = |dir: &str, icon: &'static str, words: &'static str, on: TextVert| row_on("shape.textDirection", json!({ "dir": dir }), icon, t(words), body.vert == on);
        let stand = |anchor: &str, icon: &'static str, words: &'static str, on: VAlign| row_on("shape.alignText", json!({ "anchor": anchor }), icon, t(words), body.anchor == on);
        let art = |style: &str, words: &'static str| row("wordArt.style", json!({ "style": style }), "icons/text-effects.svg", t(words));
        let bend = |preset: &str, words: &'static str| row("wordArt.transform", json!({ "preset": preset }), "icons/wave-sine.svg", t(words));
        vec![
            named(Hue::Look, own),
            set(Hue::Text, vec![
                call("word-art-ink", "icons/text-color.svg", phrase("Text Fill"), |this: &mut Self, w, cx| this.drop_plain_colors("word-art-ink", w, cx)),
                call("word-art-edge", "icons/text-outline.svg", phrase("Text Outline"), |this: &mut Self, w, cx| this.drop_plain_colors("word-art-edge", w, cx)),
                menu(
                    "word-art-look",
                    "icons/text-effects.svg",
                    phrase("Text Effects"),
                    vec![
                        art("outlined", phrase("Outline|text")),
                        art("hollow", phrase("Hollow")),
                        art("gradient", phrase("Gradient Fill")),
                        art("shadowed", phrase("Shadow")),
                        art("glowing", phrase("Glow")),
                        art("reflected", phrase("Reflection")),
                        Entry::Rule,
                        row("format.textEffects", json!({"clear": true}), "icons/eraser.svg", t("No Effects")),
                    ],
                ),
                menu(
                    "word-art-bend",
                    "icons/wave-sine.svg",
                    phrase("Transform"),
                    vec![
                        bend("textArchUp", phrase("Arch")),
                        bend("textCircle", phrase("Circle")),
                        bend("textWave1", phrase("Wave")),
                        bend("textSlantUp", phrase("Slant Up")),
                        bend("textSlantDown", phrase("Slant Down")),
                        bend("textInflate", phrase("Inflate")),
                        Entry::Rule,
                        row("wordArt.transform", json!({"preset": "none"}), "icons/ban.svg", t("None")),
                    ],
                ),
                menu(
                    "word-box-turn",
                    "icons/text-orientation.svg",
                    phrase("Text Direction"),
                    vec![turn("horz", "icons/text-direction-ltr.svg", phrase("Horizontal"), TextVert::Horz), turn("vert", "icons/arrow-down.svg", phrase("Rotate All Text 90°"), TextVert::Vert), turn("vert270", "icons/arrow-up.svg", phrase("Rotate All Text 270°"), TextVert::Vert270), turn("wordArtVert", "icons/arrows-vertical.svg", phrase("Stacked|text"), TextVert::Stacked)],
                ),
                menu(
                    "word-box-stand",
                    "icons/layout-align-middle.svg",
                    phrase("Align Text"),
                    vec![stand("t", "icons/layout-align-top.svg", phrase("Top"), VAlign::Top), stand("ctr", "icons/layout-align-middle.svg", phrase("Center"), VAlign::Center), stand("b", "icons/layout-align-bottom.svg", phrase("Bottom"), VAlign::Bottom)],
                ),
            ]),
        ]
    }

    pub(super) fn chart_page(&self) -> Vec<Set<Self>> {
        // One made in another program is shown and kept, and its numbers are its own.
        let own = chart::selected_chart(&self.session).map(|spec| {
            let now = serde_json::to_value(&*spec).unwrap_or_default();
            let is = |key: &str, v: &str| now[key].as_str() == Some(v);
            let mut own = named(Hue::Put, vec![
                menu("word-chart-kind", "icons/chart-bar.svg", phrase("Change Chart Type"), charts().map(|(kind, icon, words)| row_on("chart.type", json!({ "type": kind }), icon, t(words), is("type", kind) || is("kind", kind))).collect()),
                call("word-chart-data", "icons/insert-table.svg", phrase("Edit Data"), |this: &mut Self, w, cx| {
                    let rows = chart::selected_chart(&this.session).map_or(1, |c| c.series.len());
                    this.ask(ask::Asked::ChartData(rows), Some("word-chart-data"), w, cx)
                }),
                call("word-chart-title", "icons/heading.svg", phrase("Chart Title"), |this: &mut Self, w, cx| this.ask(ask::Asked::ChartTitle, Some("word-chart-title"), w, cx)).short(phrase("Title")),
                menu(
                    "word-chart-legend",
                    "icons/list-details.svg",
                    phrase("Legend"),
                    [("right", "icons/layout-align-right.svg", phrase("Right")), ("bottom", "icons/layout-align-bottom.svg", phrase("Bottom")), ("top", "icons/layout-align-top.svg", phrase("Top")), ("left", "icons/layout-align-left.svg", phrase("Left")), ("none", "icons/ban.svg", phrase("None"))].into_iter().map(|(pos, icon, words)| row_on("chart.legend", json!({ "pos": pos }), icon, t(words), is("legend", pos))).collect(),
                ),
            ]);
            own.tools.push(does("word-chart-labels", "icons/tag.svg", phrase("Data Labels"), "chart.dataLabels", json!({})).lit(now["dataLabels"].as_bool().unwrap_or(false)));
            own
        });
        own.into_iter().chain(self.arrange(false)).collect()
    }

    pub(super) fn diagram_page(&self) -> Vec<Set<Self>> {
        let own = smart_art::selected_smart_art(&self.session).map(|now| {
            let colors = |variant: &str, icon: &'static str, words: String| row("smartArt.colors", json!({ "variant": variant }), icon, words);
            let layout = serde_json::to_value(&now.layout).unwrap_or_default();
            named(Hue::Put, vec![
                call("word-diagram-text", "icons/list-details.svg", phrase("Edit Items…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Items, Some("word-diagram-text"), w, cx)),
                does("word-diagram-more", "icons/plus.svg", phrase("Add Shape"), "smartArt.addShape", json!({"text": t("New Item")})),
                menu("word-diagram-kind", "icons/sitemap.svg", phrase("Diagram Layout"), diagrams().map(|(kind, icon, words)| row_on("smartArt.layout", json!({ "layout": kind }), icon, t(words), layout.as_str() == Some(kind))).collect()).short(phrase("Layout")),
                menu("word-diagram-ink", "icons/palette.svg", phrase("Change Colors"), std::iter::once(colors("colorful", "icons/palette.svg", t("Colorful").into())).chain((1..=6).map(|n| colors(&format!("accent{n}"), "icons/droplet.svg", tf("Accent {n}", &[("n", &n.to_string())])))).collect()).short(phrase("Colors")),
            ])
        });
        own.into_iter().chain(self.arrange(false)).collect()
    }

    // -- what a table's tools say and do

    /// How wide the table's lines are, and in what color: what the next one
    /// drawn is.
    pub(super) fn line_here(&self) -> (f32, Option<Rgb>) {
        let cell = self.session.sel.focus.path.cell().and_then(|(_, r, c)| self.table_here()?.rows.get(r)?.cells.get(c)?.props.borders);
        let of = cell.or_else(|| self.table_here()?.props.borders);
        let sides = |b: wordcraft_doc::props::Borders| [b.top, b.between, b.inside_v, b.bottom, b.left, b.right];
        let line = of.and_then(|b| sides(b).into_iter().flatten().find(|l| l.width > 0. && l.style != wordcraft_doc::props::BorderStyle::None));
        line.map_or((0.5, None), |l| (l.width, l.color))
    }

    /// Which lines the table has, by the name the engine has for the whole of
    /// them.
    fn lines_here(&self) -> &'static str {
        let Some(b) = self.table_here().and_then(|t| t.props.borders) else { return "all" };
        let on = |l: Option<wordcraft_doc::props::Border>| l.is_some_and(|l| l.width > 0. && l.style != wordcraft_doc::props::BorderStyle::None);
        match (on(b.top) && on(b.left), on(b.between) || on(b.inside_v)) {
            (true, false) => "outside",
            (false, true) => "inside",
            _ => "all",
        }
    }

    pub(super) fn drop_table_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_plain_colors("word-table-line", window, cx);
    }

    /// Where the words of the caret's cell stand in it, of the nine places.
    pub(super) fn cell_stands(&self) -> Option<usize> {
        let (_, row, column) = self.session.sel.focus.path.cell()?;
        let down = self.table_here()?.rows.get(row)?.cells.get(column)?.props.valign;
        let across = match self.para_now().map(|p| p.align) {
            Some(Align::Center) => 1,
            Some(Align::Right) => 2,
            _ => 0,
        };
        Some(across + 3 * match down {
            VAlign::Top => 0,
            VAlign::Center => 1,
            VAlign::Bottom => 2,
        })
    }

    pub(super) fn drop_cell_aligns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_nine("word-cell-align", self.cell_stands(), false, window, cx);
    }

    fn drop_spots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_nine("word-pic-spot", None, true, window, cx);
    }

    /// The nine places of a box, as they stand in it: lines of words, or a
    /// picture on a page.
    fn drop_nine(&mut self, what: &'static str, now: Option<usize>, page: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cells = NINE.iter().enumerate().map(|(at, (key, _, words))| PickCell { key: (*key).into(), words: t(words).into(), face: Look::Draw(place_in(at, page)) }).collect();
        let size = if page { (42., 50.) } else { (48., 38.) };
        self.drop(what, Card::Cells(Cells { cells, across: 3, size, named: false, chosen: now.map(|at| NINE[at].0.into()), more: Vec::new() }), window, cx);
    }

    /// The caret's column, all of it.
    pub(super) fn take_column(&mut self, cx: &mut Context<Self>) {
        let at = self.session.sel.focus.clone();
        let Some((table, row, column)) = at.path.cell() else { return };
        let doc = &self.session.doc;
        let Some(ends) = doc.table(at.story, &table).and_then(|t| cells::Cells::new(at.story, table.clone(), (0, t.rows.len().saturating_sub(1)), cells::over(t, row, column)).ends(doc)) else { return };
        self.session.sel = wordcraft_engine::Selection { anchor: ends.0, focus: ends.1 };
        self.after_with(View::Stays, cx);
    }

    /// What Word has in its box of the words' count.
    pub(super) fn drop_count(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("word-count").copied() else { return };
        let Ok(count) = self.session.run("review.wordCount", &json!({})) else { return };
        let n = |key: &str| crate::i18n::thousands(count[key].as_u64().unwrap_or(0) as usize);
        let line = |words: &'static str, key: &str| Entry::Note(tf(words, &[("n", &n(key))]).into());
        let rows = vec![line(phrase("Words: {n}"), "words"), line(phrase("Characters: {n}"), "charactersWithSpaces"), line(phrase("Characters, no spaces: {n}"), "characters"), line(phrase("Paragraphs: {n}"), "paragraphs"), line(phrase("Lines: {n}"), "lines"), line(phrase("Pages: {n}"), "pages")];
        self.menus.show_under("word-count", under, rows);
        cx.notify();
    }

    /// Another picture in the place of the one chosen, as wide as it is.
    fn ask_other_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, svg) = (crate::ask::pictures(false, cx), cx.svg_renderer());
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = ask.await.and_then(|files| files.into_iter().next()) else { return };
            let ready = cx.background_executor().spawn(async move { std::fs::read(&file).ok().and_then(|b| crate::bring::ready(b, Some(&file), &svg)) }).await;
            let _ = this.update(cx, |this, cx| {
                let done = ready.is_some_and(|bytes| {
                    let tall = image::load_from_memory(&bytes).ok().map(|i| i.height() as f32 / i.width().max(1) as f32);
                    let wide = this.size_here().map(|s| s.0);
                    let done = this.run("picture.change", json!({"data": gridcraft_engine::io::base64_encode(&bytes)}), cx);
                    if let (true, Some(w), Some(tall)) = (done, wide, tall) {
                        this.session.join_next_undo();
                        this.run("arrange.bounds", json!({"width": w, "height": w * tall}), cx);
                    }
                    done
                });
                if !done {
                    cx.emit(WordEvent::Said(t("This picture could not be read.").into()));
                }
            });
        })
        .detach();
    }

    // -- libraries

    /// The sign the list the caret is in begins its lines with, or how it
    /// counts.
    fn list_now(&self) -> Option<(String, String)> {
        let num = lists::caret_list(&self.session)?;
        let level = self.session.doc.para_at(&self.session.sel.focus).and_then(|p| p.props.numbering).map_or(0, |n| n.level);
        self.session.doc.numbering.level(num, level).map(|l| (l.format.ooxml().to_string(), l.text.clone()))
    }

    /// Whether the caret is in a list with numbers.
    pub(super) fn in_numbers(&self) -> bool {
        self.list_now().is_some_and(|(format, _)| format != "bullet")
    }

    /// The list the caret is in goes on from the one before it.
    pub(super) fn continue_numbers(&mut self, cx: &mut Context<Self>) {
        self.settle_composing();
        if continued(&mut self.session) {
            self.after(cx);
        }
    }

    pub(super) fn drop_bullets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.list_now().filter(|(f, _)| f == "bullet").map(|(_, text)| text.into());
        let mut cells = vec![PickCell { key: "off".into(), words: t("None").into(), face: Look::Letter(t("None").into()) }];
        cells.extend(BULLETS.iter().map(|b| PickCell { key: (*b).into(), words: (*b).into(), face: Look::Letter((*b).into()) }));
        let card = Cells { cells, across: 6, size: (44., 38.), named: false, chosen: now, more: Vec::new() };
        self.drop("word-bullet-kinds", Card::Cells(card), window, cx);
    }

    pub(super) fn drop_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.list_now().and_then(|(f, text)| NUMBERS.iter().find(|n| n.1 == f && n.2.replace("%1", "") == text.replace(|c: char| c == '%' || c.is_ascii_digit(), "")).map(|n| n.0.into()));
        let mut cells = vec![PickCell { key: "off".into(), words: t("None").into(), face: Look::Letter(t("None").into()) }];
        cells.extend(NUMBERS.iter().map(|(key, format, text)| PickCell { key: (*key).into(), words: (1..=3).map(|n| counted(format, text, n)).collect::<Vec<_>>().join(" ").into(), face: Look::Lines((1..=3).map(|n| (0., counted(format, text, n).into())).collect()) }));
        let more = if now.is_some() || self.list_now().is_some() { vec![Row::new("restart", t("Restart at 1")), Row::new("continue", t("Continue Numbering")), Row::new("from", t("Set Numbering Value…"))] } else { Vec::new() };
        let card = Cells { cells, across: 5, size: (76., 66.), named: false, chosen: now, more };
        self.drop("word-number-kinds", Card::Cells(card), window, cx);
    }

    pub(super) fn drop_levels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cells = LEVELS
            .iter()
            .map(|(key, heads, levels)| {
                let lines = levels.iter().enumerate().map(|(i, (format, text))| (if *heads { 0. } else { i as f32 * 9. }, if *heads { format!("{} {}", counted(format, text, 1), tf("Heading {n}", &[("n", &(i + 1).to_string())])) } else { counted(format, text, 1) }.into())).collect();
                PickCell { key: (*key).into(), words: if *heads { t("Numbers the Headings") } else { t("Numbers the Paragraphs") }.into(), face: Look::Lines(lines) }
            })
            .collect();
        self.drop("word-multilevel", Card::Cells(Cells { cells, across: 4, size: (112., 70.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_lines(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let edge = what == "word-frame";
        let mut cells: Vec<_> = UNDERLINES.iter().filter(|l| !edge || !matches!(l.0, "words" | "dotDotDash")).map(|(key, style, words)| PickCell { key: if edge { (*style).into() } else { (*key).into() }, words: t(words).into(), face: Look::Draw(crate::office_ui::stroke(style)) }).collect();
        cells.push(PickCell { key: "off".into(), words: t("None").into(), face: Look::Letter(t("None").into()) });
        self.drop(what, Card::Cells(Cells { cells, across: 2, size: (112., 26.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    fn drop_plain_colors(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let more = if matches!(what, "word-shape-edge" | "word-pic-edge" | "word-table-line" | "word-art-edge") { [0.5, 1., 2., 4.].into_iter().map(|w| Row::new(format!("w{w}"), format!("{w} pt"))).collect() } else { Vec::new() };
        self.drop(what, Card::Colors(Colors { theme: strip::office_palette(), standard: Colors::standard(), none: Some(Row::new("none", t("No Color"))), chosen: None, more }), window, cx);
    }

    fn drop_themes(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let cells = design::THEMES
            .iter()
            .map(|(name, _, _, colors)| {
                let colors = *colors;
                let draw = move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let w = b.size.width / colors.len() as f32;
                    for (i, c) in colors.iter().enumerate() {
                        let at = Bounds::new(b.origin + point(w * i as f32, px(0.)), size(w - px(2.), b.size.height));
                        window.paint_quad(fill(at, ink(*c)).corner_radii(px(3.)));
                    }
                };
                PickCell { key: (*name).into(), words: (*name).into(), face: Look::Draw(Rc::new(draw)) }
            })
            .collect();
        let now = &self.session.doc.settings;
        let chosen = design::THEMES.iter().find(|(name, _, _, colors)| if what == "word-theme" { now.theme_name == *name } else { now.theme_colors.get(4) == Some(&colors[0]) }).map(|t| t.0.into());
        self.drop(what, Card::Cells(Cells { cells, across: 3, size: (104., 30.), named: true, chosen, more: Vec::new() }), window, cx);
    }

    fn drop_pairs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &self.session.doc.settings;
        let chosen = Some(format!("{}|{}", s.major_font, s.minor_font).into());
        let rows = PAIRS.iter().map(|(h, b)| Row { key: format!("{h}|{b}").into(), words: if h == b { (*h).into() } else { format!("{h}, {b}").into() }, face: crate::office_faces::family(&(*h).into(), window) }).collect();
        self.drop("word-theme-fonts", Card::List(List { rows, chosen, width: 240., entry: Typed::None }), window, cx);
    }

    pub(super) fn drop_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows: Vec<Row> = LANGUAGES.iter().map(|(key, words)| Row::new(*key, *words)).collect();
        rows.push(Row::new("off", t("Do Not Check Spelling or Grammar")));
        let st = format::state(&self.session);
        let chosen = if st["noProof"].as_bool() == Some(true) { Some("off".into()) } else { st["lang"].as_str().map(|l| l.to_string().into()) };
        self.drop("word-language", Card::List(List { rows, chosen, width: 230., entry: Typed::Filter }), window, cx);
    }

    /// What was chosen in one of the cards here, as a command. Nothing where
    /// the card is none of them or the choice is done already.
    pub(super) fn chose_more(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<(&'static str, Value)> {
        let hex = || json!(key.strip_prefix('#'));
        let points = key.strip_prefix('w').and_then(|w| w.parse::<f64>().ok());
        Some(match what {
            "word-bullet-kinds" => ("para.bullets", if key == "off" { json!({"off": true}) } else { json!({ "kind": key }) }),
            "word-number-kinds" => match key {
                "off" => ("para.numbering", json!({"off": true})),
                "restart" => ("para.restartNumbering", json!({})),
                "continue" => {
                    self.continue_numbers(cx);
                    return None;
                }
                "from" => {
                    self.ask(ask::Asked::From, Some("word-number-kinds"), window, cx);
                    return None;
                }
                key => {
                    let at = NUMBERS.iter().position(|n| n.0 == key)?;
                    let (_, format, text) = NUMBERS[at];
                    if at < 5 { ("para.numbering", json!({ "kind": key })) } else { ("list.define", json!({"levels": [{"format": format, "text": text}]})) }
                }
            },
            "word-multilevel" => match key {
                "legal" | "outline" => ("para.multilevel", json!({ "kind": key })),
                key => ("list.define", levels_json(key)?),
            },
            "word-underline-kinds" => ("format.underline", if key == "off" { json!({"value": false}) } else { json!({ "style": key }) }),
            "word-frame" => ("design.pageBorders", if key == "off" { json!({"kind": "none", "applyTo": "document"}) } else { json!({"kind": "box", "width": if key == "thick" { 2.25 } else { 0.75 }, "style": key, "applyTo": "document"}) }),
            "word-char-shade" => ("format.shading", json!({ "color": hex() })),
            "word-ground" => ("para.shading", json!({ "color": hex() })),
            "word-cell-align" => ("table.cellAlign", json!({ "value": in_cell(key) })),
            "word-pic-spot" => ("arrange.position", json!({ "preset": key })),
            "word-table-line" => {
                let (width, color) = self.line_here();
                let color = if points.is_some() { json!(color.map(|c| c.hex())) } else { hex() };
                ("table.borders", json!({"kind": self.lines_here(), "width": points.unwrap_or(f64::from(width)), "color": color}))
            }
            "word-art-ink" => ("wordArt.textFill", json!({ "fill": key.strip_prefix('#').unwrap_or("none") })),
            "word-art-edge" => ("wordArt.textOutline", match points {
                Some(w) => json!({"color": self.letters_edge(), "width": w}),
                None if key == "none" => json!({"outline": "none"}),
                None => json!({ "color": hex() }),
            }),
            "word-shape-fill" => ("shape.fill", json!({ "color": hex() })),
            "word-shape-edge" => ("shape.outline", points.map_or_else(|| json!({ "color": hex() }), |w| json!({"color": self.stroke_now().unwrap_or_else(|| "000000".into()), "width": w}))),
            "word-pic-edge" => ("picture.border", points.map_or_else(|| json!({"color": hex(), "width": if key == "none" { 0 } else { 2 }}), |w| json!({"color": "000000", "width": w * 4. / 3.}))),
            "word-theme" => ("design.theme", json!({ "name": key })),
            "word-theme-ink" => ("design.themeColors", json!({ "name": key })),
            "word-theme-fonts" => {
                let (h, b) = key.split_once('|')?;
                crate::office_faces::bring([h, b], crate::office_faces::For::Word);
                ("design.themeFonts", json!({"heading": h, "body": b}))
            }
            "word-language" if key == "off" => ("review.language", json!({"noProof": true})),
            "word-language" => ("review.language", json!({"lang": key, "noProof": false})),
            _ => return None,
        })
    }

    /// The color round the letters of the box chosen.
    fn letters_edge(&self) -> String {
        let of = match objects::object_selection(&self.session) {
            Some((_, InlineObject::Shape { story: Some(id), .. })) => self.session.doc.para_at(&self.session.doc.start_of(StoryRef::Part(*id))).and_then(|p| p.props_at(0).text_effects.clone()).and_then(|e| e.outline).and_then(|o| o.color),
            _ => None,
        };
        of.map_or_else(|| "000000".into(), |c| c.hex())
    }

    fn stroke_now(&self) -> Option<String> {
        match objects::object_selection(&self.session)?.1 {
            InlineObject::Shape { stroke, .. } => stroke.map(|c| c.hex()),
            _ => None,
        }
    }

    // -- files

    fn ask_file(&mut self, done: impl FnOnce(&mut Self, &Path, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let ask = crate::ask::one("word-file", is_document, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = ask.await else { return };
            let _ = this.update_in(cx, |this, window, cx| done(this, &file, window, cx));
        })
        .detach();
    }

    pub(super) fn ask_text_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_file(
            |this, file, _, cx| {
                if !this.run("insert.textFromFile", json!({ "path": file }), cx) {
                    cx.emit(WordEvent::Said(t("The words of that file could not be put in.").into()));
                }
            },
            window,
            cx,
        );
    }

    pub(super) fn ask_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_file(
            |this, file, _, cx| {
                if !this.run("review.compare", json!({ "path": file }), cx) {
                    cx.emit(WordEvent::Said(t("The two could not be compared.").into()));
                }
            },
            window,
            cx,
        );
    }

    /// A chart, a diagram or a shape just put in is the thing chosen, so
    /// its own tools are there.
    pub(super) fn choose_put(&mut self, cx: &mut Context<Self>) {
        let Some((at, _)) = objects::selected(&self.session) else { return };
        let end = Pos { off: at.off + OBJ.len_utf8(), ..at.clone() };
        self.session.sel = wordcraft_engine::Selection { anchor: at, focus: end };
        self.after(cx);
    }
}

/// The numbers from the caret's paragraph on made the last list's before it with numbers. Whether there was one.
fn continued(s: &mut Session) -> bool {
    let at = s.sel.focus.clone();
    let paths = s.doc.para_paths(at.story);
    let list = |s: &Session, path: &wordcraft_doc::Path| s.doc.para(at.story, path).and_then(|p| p.props.numbering).filter(|n| n.num != 0);
    let Some(own) = list(s, &at.path) else { return false };
    let counts = |s: &Session, n: &wordcraft_doc::props::NumRef| s.doc.numbering.level(n.num, n.level).is_some_and(|l| !matches!(l.format, wordcraft_doc::section::NumFormat::Bullet));
    let Some(before) = paths.iter().rev().filter(|p| **p < at.path).filter_map(|p| list(s, p)).find(|n| n.num != own.num && counts(s, n)) else { return false };
    s.close_typing();
    s.checkpoint("Continue Numbering");
    for path in paths.iter().filter(|p| **p >= at.path) {
        if list(s, path).is_none_or(|n| n.num != own.num) {
            continue;
        }
        if let Ok(p) = s.doc.para_mut(at.story, path) {
            if let Some(n) = p.props.numbering.as_mut() {
                n.num = before.num;
            }
            p.touch();
        }
    }
    s.touch();
    true
}

/// What a document's words can be taken from: another document, or text.
fn is_document(name: &str) -> bool {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "txt" | "md" | "rtf" | "html" | "htm")
}

pub(super) fn ink(c: wordcraft_doc::props::Rgb) -> Hsla {
    rgb(u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2)).into()
}

pub(super) fn charts() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    [
        ("column", "icons/chart-bar.svg", phrase("Column")),
        ("columnStacked", "icons/chart-column-stacked.svg", phrase("Stacked Column")),
        ("bar", "icons/chart-bar-horizontal.svg", phrase("Bar")),
        ("barStacked", "icons/chart-bar-stacked.svg", phrase("Stacked Bar")),
        ("line", "icons/chart-line.svg", phrase("Line")),
        ("area", "icons/chart-area.svg", phrase("Area")),
        ("pie", "icons/chart-pie.svg", phrase("Pie")),
        ("doughnut", "icons/chart-donut.svg", phrase("Doughnut")),
        ("scatter", "icons/chart-dots.svg", phrase("Scatter")),
    ]
    .into_iter()
}

pub(super) fn diagrams() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    [
        ("basicList", "icons/list-details.svg", phrase("List")),
        ("process", "icons/arrow-right.svg", phrase("Process")),
        ("cycle", "icons/refresh.svg", phrase("Cycle")),
        ("hierarchy", "icons/sitemap.svg", phrase("Hierarchy")),
        ("pyramid", "icons/pyramid.svg", phrase("Pyramid")),
        ("radial", "icons/sun.svg", phrase("Radial")),
        ("matrix", "icons/layout-grid.svg", phrase("Matrix")),
        ("venn", "icons/blend-mode.svg", phrase("Venn Diagram")),
    ]
    .into_iter()
}

/// A tool's narrow part that drops one of the libraries here.
pub(super) fn library(drop: fn(&mut WordPane, &mut Window, &mut Context<WordPane>)) -> Do<WordPane> {
    Do::Call(drop)
}

#[cfg(test)]
mod tests {
    use super::{counted, levels_json, BULLETS, NUMBERS};
    use serde_json::json;
    use wordcraft_engine::Session;

    /// A library shows what it makes: each kind of number counts as its
    /// format does, and the levels the headings are numbered by are saved
    /// with them.
    /// Two lists with words between: the second counts on, and one undo has it from 1 again.
    #[test]
    fn a_list_goes_on_from_the_one_before() {
        let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::new());
        s.run("document.setText", &serde_json::json!({"text": "a\nb\nbetween\nc\nd"})).unwrap();
        for (from, to) in [(0, 1), (3, 4)] {
            s.sel = wordcraft_engine::Selection { anchor: wordcraft_doc::Pos::body(from, 0), focus: wordcraft_doc::Pos::body(to, 1) };
            s.run("para.numbering", &serde_json::json!({})).unwrap();
        }
        let num = |s: &wordcraft_engine::Session, at: usize| s.doc.para_at(&wordcraft_doc::Pos::body(at, 0)).unwrap().props.numbering.unwrap().num;
        s.sel = wordcraft_engine::Selection::caret(wordcraft_doc::Pos::body(3, 0));
        if num(&s, 3) == num(&s, 0) {
            s.run("para.restartNumbering", &serde_json::json!({})).unwrap();
        }
        assert_ne!(num(&s, 3), num(&s, 1));
        assert!(super::continued(&mut s));
        assert_eq!((num(&s, 3), num(&s, 4)), (num(&s, 0), num(&s, 0)));
        s.undo();
        assert_ne!(num(&s, 4), num(&s, 1));
        s.sel = wordcraft_engine::Selection::caret(wordcraft_doc::Pos::body(0, 0));
        assert!(!super::continued(&mut s));
    }

    #[test]
    fn the_libraries_make_what_they_show() {
        assert_eq!(counted("decimal", "%1)", 2), "2)");
        assert_eq!(counted("upperRoman", "%1.", 3), "III.");
        assert_eq!(counted("chineseCounting", "第%1条", 2), "第二条");
        let label = |doc: wordcraft_doc::Document| {
            let mut s = Session::new(doc);
            s.layout().pages.iter().flat_map(|p| &p.items).filter_map(|i| if let wordcraft_layout::Placed::Lines { para, l0: 0, .. } = i { para.label.as_ref().map(|l| l.text.clone()) } else { None }).collect::<Vec<_>>()
        };
        let again = |doc: &wordcraft_doc::Document| wordcraft_docx::read(&wordcraft_docx::write(doc).unwrap()).unwrap();
        for (key, format, text) in &NUMBERS[5..] {
            let mut s = Session::new(wordcraft_doc::Document::from_text("a\nb"));
            s.run("select.all", &json!({})).unwrap();
            s.run("list.define", &json!({"levels": [{"format": format, "text": text}]})).unwrap();
            assert_eq!(label(again(&s.doc)), [counted(format, text, 1), counted(format, text, 2)], "{key}");
        }
        for bullet in BULLETS {
            let mut s = Session::new(wordcraft_doc::Document::from_text("a"));
            s.run("para.bullets", &json!({ "kind": bullet })).unwrap();
            assert_eq!(label(again(&s.doc)), [bullet]);
        }
        let mut s = Session::new(wordcraft_doc::Document::from_text("a\nb"));
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("para.style", &json!({"style": "Heading1"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("para.style", &json!({"style": "Heading2"})).unwrap();
        s.run("list.define", &levels_json("headings").unwrap()).unwrap();
        assert_eq!(label(again(&s.doc)), ["1", "1.1"]);
    }
}
