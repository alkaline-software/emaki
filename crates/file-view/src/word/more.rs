//! The rest of a Word document's tools: the rows under the first of each
//! page, the pages that are asked for less (the document's design, how it
//! is looked at), what a shape, a chart and a diagram have of their own,
//! and the libraries of bullets, numbers and lines.

use wordcraft_doc::section::NumFormat;
use wordcraft_doc::{para::OBJ, InlineObject};
use wordcraft_engine::cmd::{chart, design, format, lists, objects, smart_art};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Colors, Entry as Typed, Face as Look, List, Row};
use crate::ribbon::{call, does, menu, row, row_on, set, under, Do, Face, Hue, Set, Tool};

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
    ("dotDash", "dotDash", phrase("Dot and Dash")),
    ("dotDotDash", "dotDotDash", phrase("Two Dots and a Dash")),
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

impl WordPane {
    fn para_now(&self) -> Option<wordcraft_doc::resolve::ResolvedPara> {
        self.session.doc.para_at(&self.session.sel.focus).map(|p| self.session.doc.styles.resolve_para(&p.props))
    }

    // -- the rows under each page's first

    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let st = format::state(&self.session);
        let on = |key: &str| st.get(key).and_then(Value::as_bool).unwrap_or(false);
        let p = self.para_now();
        let effect = |style: &str, words: &'static str| row("format.textEffects", json!({ "style": style }), "icons/letter-a.svg", t(words));
        let plain = |cmd: &str, key: &str, icon: &'static str, words: &'static str| row_on(cmd, json!({}), icon, t(words), on(key));
        let case = |mode: &str, icon: &'static str, words: &'static str| row("format.changeCase", json!({ "mode": mode }), icon, t(words));
        let edge = |kind: &str, icon: &'static str, words: &'static str| row("para.borders", json!({ "kind": kind }), icon, t(words));
        vec![
            under(Hue::Text, vec![
                does("word-larger", "icons/text-increase.svg", phrase("Larger"), "format.growFont", json!({})),
                does("word-smaller", "icons/text-decrease.svg", phrase("Smaller"), "format.shrinkFont", json!({})),
                menu(
                    "word-case",
                    "icons/letter-case.svg",
                    phrase("Case"),
                    vec![
                        case("sentence", "icons/letter-case.svg", phrase("Sentence case")),
                        case("lower", "icons/letter-case-lower.svg", phrase("lowercase")),
                        case("upper", "icons/letter-case-upper.svg", phrase("UPPERCASE")),
                        case("title", "icons/letter-case.svg", phrase("Capitalize Each Word")),
                        case("toggle", "icons/letter-case-toggle.svg", phrase("tOGGLE cASE")),
                        Entry::Rule,
                        plain("format.allCaps", "allCaps", "icons/letter-case-upper.svg", phrase("Shown in Capitals")),
                        plain("format.smallCaps", "smallCaps", "icons/letter-case.svg", phrase("Small Capitals")),
                    ],
                ),
                menu(
                    "word-effects",
                    "icons/letter-a.svg",
                    phrase("Text Effects"),
                    vec![
                        effect("outlined", phrase("Outlined")),
                        effect("hollow", phrase("Hollow")),
                        effect("gradient", phrase("Gradient")),
                        effect("shadowed", phrase("Shadowed")),
                        effect("glowing", phrase("Glowing")),
                        effect("reflected", phrase("Reflected")),
                        Entry::Rule,
                        plain("format.emboss", "emboss", "icons/letter-a.svg", phrase("Embossed")),
                        plain("format.engrave", "engrave", "icons/letter-a.svg", phrase("Engraved")),
                        plain("format.doubleStrikethrough", "doubleStrike", "icons/strikethrough.svg", phrase("Double Strikethrough")),
                        plain("format.hidden", "hidden", "icons/eye-off.svg", phrase("Hidden Text")),
                        Entry::Rule,
                        row("format.textEffects", json!({"clear": true}), "icons/eraser.svg", t("No Effects")),
                    ],
                ),
                menu(
                    "word-letters",
                    "icons/letter-spacing.svg",
                    phrase("Character Spacing"),
                    vec![
                        row("format.spacing", json!({"points": -0.5}), "icons/letter-spacing.svg", t("Tight")),
                        row("format.spacing", json!({"points": 0}), "icons/letter-spacing.svg", t("Normal")),
                        row("format.spacing", json!({"points": 1}), "icons/letter-spacing.svg", t("Loose")),
                        row("format.spacing", json!({"points": 3}), "icons/letter-spacing.svg", t("Very Loose")),
                        Entry::Rule,
                        row("format.scale", json!({"percent": 80}), "icons/arrows-horizontal.svg", t("Narrow Letters (80%)")),
                        row("format.scale", json!({"percent": 100}), "icons/arrows-horizontal.svg", t("Letters as They Are (100%)")),
                        row("format.scale", json!({"percent": 150}), "icons/arrows-horizontal.svg", t("Wide Letters (150%)")),
                        Entry::Rule,
                        row("format.position", json!({"points": 3}), "icons/arrow-up.svg", t("Raised")),
                        row("format.position", json!({"points": -3}), "icons/arrow-down.svg", t("Lowered")),
                        row("format.position", json!({"points": 0}), "icons/minus.svg", t("On the Line")),
                    ],
                ),
            ]),
            under(Hue::Text, vec![
                call("word-char-shade", "icons/background.svg", phrase("Text Shading"), |this: &mut Self, w, cx| this.drop_plain_colors("word-char-shade", w, cx)).face(Face::Color(None)).short(phrase("Shading")),
                does("word-char-edge", "icons/square-letter-a.svg", phrase("Character Border"), "format.border", json!({})).short(phrase("Frame")),
                menu(
                    "word-enclose",
                    "icons/circle-letter-a.svg",
                    phrase("Enclosed Character"),
                    [("circle", "icons/circle-letter-a.svg", phrase("Circle")), ("square", "icons/square-letter-a.svg", phrase("Square")), ("triangle", "icons/triangle.svg", phrase("Triangle")), ("diamond", "icons/square-rotated.svg", phrase("Diamond"))]
                        .into_iter()
                        .map(|(shape, icon, words)| row("format.enclose", json!({ "shape": shape }), icon, t(words)))
                        .chain([Entry::Rule, row("format.enclose", json!({ "shape": null }), "icons/ban.svg", t("None"))])
                        .collect(),
                )
                .short(phrase("Enclose")),
                call("word-ruby", "icons/text-ruby.svg", phrase("Phonetic Guide…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Ruby, Some("word-ruby"), w, cx)).short(phrase("Phonetic")).live(!self.session.sel.is_collapsed()),
            ]),
            under(Hue::Lay, vec![
                call("word-ground", "icons/paint-bucket.svg", phrase("Paragraph Shading"), |this: &mut Self, w, cx| this.drop_plain_colors("word-ground", w, cx)).face(Face::Color(p.as_ref().and_then(|p| p.shading).map(ink))).short(phrase("Fill")),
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
                    ],
                ),
                menu(
                    "word-para-sort",
                    "icons/sort-ascending.svg",
                    phrase("Sort"),
                    vec![row("para.sort", json!({}), "icons/sort-ascending.svg", t("Sort Ascending")), row("para.sort", json!({"descending": true}), "icons/sort-descending.svg", t("Sort Descending"))],
                ),
                does("word-spread", "icons/arrows-horizontal.svg", phrase("Distribute"), "para.distribute", json!({})),
                call("word-home-para", "icons/line-height.svg", phrase("Paragraph…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Paragraph, Some("word-home-para"), w, cx)).short(phrase("Paragraph")),
                call("word-tabs", "icons/arrow-bar-to-right.svg", phrase("Tab Stop…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Tab, Some("word-tabs"), w, cx)).short(phrase("Tab Stop")),
                self.marks_tool("word-marks"),
            ]),
            under(Hue::Look, vec![
                call("word-new-style", "icons/plus.svg", phrase("New Style from This…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Style, Some("word-new-style"), w, cx)).short(phrase("New Style")),
                does("word-match-style", "icons/refresh.svg", phrase("Make the Style Match This"), "styles.updateToMatch", json!({})).short(phrase("Update Style")),
            ]),
            under(Hue::Plain, vec![
                call("word-paste-plain", "icons/clipboard-text.svg", phrase("Paste as Plain Text"), |this: &mut Self, _, cx| this.paste_plain(cx)).short(phrase("Paste Text")),
                call("word-replace", "icons/replace.svg", phrase("Replace"), |this: &mut Self, w, cx| this.find_turn(true, w, cx)).lit(self.replacing()),
                does("word-all-of-it", "icons/select-all.svg", phrase("Select All"), "select.all", json!({})),
            ]),
        ]
    }

    fn marks_tool(&self, id: &'static str) -> Tool<Self> {
        does(id, "icons/pilcrow.svg", phrase("Formatting Marks"), "view.marks", json!({})).short(phrase("Marks")).lit(self.session.view.marks).reads()
    }

    pub(super) fn insert_more(&self) -> Vec<Set<Self>> {
        let field = |instr: &str, icon: &'static str, words: &'static str| row("insert.field", json!({ "instr": instr }), icon, t(words));
        let lone = |id: &str, icon: &'static str, words: &'static str| row(id, json!({}), icon, t(words));
        let art = |style: &str, words: &'static str| row("insert.wordArt", json!({"style": style, "text": t("Your Words Here")}), "icons/letter-a.svg", t(words));
        vec![
            under(Hue::Put, vec![
                does("word-cover", "icons/book.svg", phrase("Cover Page"), "insert.coverPage", json!({"title": t("Title"), "subtitle": t("Subtitle")})),
                does("word-blank", "icons/file-plus.svg", phrase("Blank Page"), "insert.blankPage", json!({})),
            ]),
            under(Hue::Data, vec![
                menu("word-chart", "icons/chart-pie.svg", phrase("Chart"), charts().map(|(kind, icon, words)| row("insert.chart", json!({"type": kind, "legend": "bottom"}), icon, t(words))).collect()),
                menu("word-diagram", "icons/sitemap.svg", phrase("Diagram"), diagrams().map(|(kind, icon, words)| row("insert.smartArt", json!({ "layout": kind }), icon, t(words))).collect()),
                menu(
                    "word-art",
                    "icons/letter-a.svg",
                    phrase("Word Art"),
                    vec![art("solid", phrase("Solid")), art("outlined", phrase("Outlined")), art("hollow", phrase("Hollow")), art("gradient", phrase("Gradient")), art("shadowed", phrase("Shadowed")), art("glowing", phrase("Glowing")), art("reflected", phrase("Reflected"))],
                ),
                menu(
                    "word-drop-cap",
                    "icons/text-wrap-column.svg",
                    phrase("Drop Cap"),
                    vec![row("insert.dropCap", json!({"lines": 2}), "icons/letter-a.svg", t("Two Lines")), row("insert.dropCap", json!({"lines": 3}), "icons/letter-a.svg", t("Three Lines")), row("insert.dropCap", json!({"lines": 4}), "icons/letter-a.svg", t("Four Lines")), Entry::Rule, row("insert.dropCap", json!({"lines": 0}), "icons/ban.svg", t("None"))],
                ),
            ]),
            under(Hue::Put, vec![
                menu(
                    "word-tables",
                    "icons/table-options.svg",
                    phrase("Ready-made Tables"),
                    vec![
                        row("table.quick", json!({"kind": "calendar"}), "icons/calendar.svg", t("Calendar")),
                        row("table.quick", json!({"kind": "tabular"}), "icons/list-details.svg", t("List")),
                        row("table.quick", json!({"kind": "matrix"}), "icons/border-all.svg", t("Matrix")),
                        Entry::Rule,
                        row("table.fromText", json!({"separator": "tab"}), "icons/arrow-bar-to-right.svg", t("Text at Tabs to a Table")),
                        row("table.fromText", json!({"separator": "comma"}), "icons/comma.svg", t("Text at Commas to a Table")),
                    ],
                )
                .short(phrase("Tables")),
                call("word-bookmark", "icons/bookmark.svg", phrase("Bookmark…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Bookmark, Some("word-bookmark"), w, cx)),
                menu(
                    "word-field",
                    "icons/braces.svg",
                    phrase("Field"),
                    vec![
                        field("PAGE", "icons/number-123.svg", phrase("Page Number")),
                        field("NUMPAGES", "icons/files.svg", phrase("Number of Pages")),
                        field("NUMWORDS", "icons/hash.svg", phrase("Number of Words")),
                        field("FILENAME", "icons/file-text.svg", phrase("File Name")),
                        Entry::Rule,
                        field("TITLE", "icons/heading.svg", phrase("Title")),
                        field("AUTHOR", "icons/user.svg", phrase("Author")),
                        field("DATE \\@ \"yyyy-MM-dd\"", "icons/calendar.svg", phrase("Date Kept Up to Date")),
                        field("TIME", "icons/stopwatch.svg", phrase("Time")),
                    ],
                ),
                menu(
                    "word-special",
                    "icons/space.svg",
                    phrase("Special Characters"),
                    vec![
                        lone("text.nbsp", "icons/space.svg", phrase("Space That Keeps a Line Together")),
                        lone("text.nbHyphen", "icons/minus.svg", phrase("Hyphen That Keeps a Line Together")),
                        lone("text.optionalHyphen", "icons/separator-vertical.svg", phrase("Hyphen Only Where a Line Breaks")),
                        lone("text.emDash", "icons/minus.svg", phrase("Long Dash")),
                        row("text.insert", json!({"text": "–"}), "icons/minus.svg", t("Short Dash")),
                        lone("text.lineBreak", "icons/arrow-back-up.svg", phrase("Line Break")),
                    ],
                ),
                call("word-from-file", "icons/file-import.svg", phrase("Text from a File…"), Self::ask_text_file).short(phrase("From File")),
            ]),
        ]
    }

    pub(super) fn design_page(&self) -> Vec<Set<Self>> {
        let paper = &self.session.doc.settings;
        let set_of = |name: &str, words: &'static str| row("design.styleSet", json!({ "name": name }), "icons/heading.svg", t(words));
        let air = |value: &str, words: &'static str| row("design.paragraphSpacing", json!({ "value": value }), "icons/line-height.svg", t(words));
        vec![
            set(Hue::Look, vec![
                call("word-theme", "icons/palette.svg", phrase("Theme"), |this: &mut Self, w, cx| this.drop_themes("word-theme", w, cx)),
                call("word-theme-ink", "icons/color-swatch.svg", phrase("Heading Colors"), |this: &mut Self, w, cx| this.drop_themes("word-theme-ink", w, cx)).short(phrase("Colors")),
                call("word-theme-fonts", "icons/typography.svg", phrase("Fonts"), Self::drop_pairs),
            ]),
            set(Hue::Text, vec![
                menu(
                    "word-style-set",
                    "icons/heading.svg",
                    phrase("Style Set"),
                    vec![
                        set_of("default", phrase("Default")),
                        set_of("basic", phrase("Basic")),
                        set_of("lines", phrase("Lines")),
                        set_of("shaded", phrase("Shaded")),
                        set_of("casual", phrase("Casual")),
                        set_of("centered", phrase("Centered")),
                        set_of("minimalist", phrase("Minimal")),
                        set_of("title", phrase("Large Titles")),
                    ],
                ),
                menu(
                    "word-air",
                    "icons/line-height.svg",
                    phrase("Paragraph Spacing"),
                    vec![air("default", phrase("Default")), air("none", phrase("None")), air("compact", phrase("Compact")), air("tight", phrase("Tight")), air("open", phrase("Open")), air("relaxed", phrase("Relaxed")), air("double", phrase("Double"))],
                )
                .short(phrase("Paragraph Spacing")),
            ]),
            set(Hue::Put, vec![
                call("word-paper-ink", "icons/paint-bucket.svg", phrase("Page Color"), Self::drop_paper_color).face(Face::Color(paper.page_color.map(ink))),
                call("word-frame", "icons/border-outer.svg", phrase("Page Border"), |this: &mut Self, w, cx| this.drop_lines("word-frame", w, cx)),
            ]),
        ]
    }

    pub(super) fn layout_more(&self) -> Vec<Set<Self>> {
        let p = self.para_now();
        let p = |f: fn(&wordcraft_doc::resolve::ResolvedPara) -> bool| p.as_ref().is_some_and(f);
        let s = &self.session.doc.settings;
        let grid = |kind: &str, icon: &'static str, words: &'static str| row("layout.documentGrid", json!({ "type": kind }), icon, t(words));
        vec![
            under(Hue::Text, vec![
                menu("word-hyphens", "icons/separator-vertical.svg", phrase("Hyphenation"), vec![row_on("layout.hyphenation", json!({"value": false}), "icons/ban.svg", t("None"), !s.auto_hyphenation), row_on("layout.hyphenation", json!({"value": true}), "icons/separator-vertical.svg", t("Automatic"), s.auto_hyphenation)]),
                menu(
                    "word-page-turn",
                    "icons/text-orientation.svg",
                    phrase("Text Direction"),
                    vec![row("layout.textDirection", json!({"value": "horizontal"}), "icons/text-direction-ltr.svg", t("Across")), row("layout.textDirection", json!({"value": "down"}), "icons/arrow-down.svg", t("Down the Page")), row("layout.textDirection", json!({"value": "up"}), "icons/arrow-up.svg", t("Up the Page"))],
                ),
                menu(
                    "word-page-stand",
                    "icons/layout-align-middle.svg",
                    phrase("Vertical Alignment"),
                    vec![row("layout.verticalAlign", json!({"value": "top"}), "icons/layout-align-top.svg", t("Top")), row("layout.verticalAlign", json!({"value": "center"}), "icons/layout-align-middle.svg", t("Center")), row("layout.verticalAlign", json!({"value": "bottom"}), "icons/layout-align-bottom.svg", t("Bottom"))],
                ),
                menu("word-grid", "icons/grid-4x4.svg", phrase("Document Grid"), vec![grid("none", "icons/ban.svg", phrase("None")), grid("lines", "icons/layout-rows.svg", phrase("Lines")), grid("linesAndChars", "icons/grid-4x4.svg", phrase("Lines and Characters"))]),
            ]),
            under(Hue::Lay, vec![
                does("word-keep-next", "icons/arrows-join.svg", phrase("Keep with the Next Paragraph"), "para.keepNext", json!({})).short(phrase("Keep with Next")).lit(p(|p| p.keep_next)),
                does("word-keep-lines", "icons/list-details.svg", phrase("Keep Lines on One Page"), "para.keepLines", json!({})).short(phrase("Keep Together")).lit(p(|p| p.keep_lines)),
                does("word-page-before", "icons/page-break.svg", phrase("Start on a New Page"), "para.pageBreakBefore", json!({})).short(phrase("New Page First")).lit(p(|p| p.page_break_before)),
                does("word-widows", "icons/shield.svg", phrase("No Lone Lines at a Page’s Edge"), "para.widowControl", json!({})).short(phrase("No Lone Lines")).lit(p(|p| p.widow_control)),
            ]),
        ]
    }

    pub(super) fn references_more(&self) -> Vec<Set<Self>> {
        let level = |n: u8| row("references.addText", json!({ "level": n }), "icons/list-tree.svg", if n == 0 { t("Leave Out of the Contents").to_string() } else { tf("Level {n}", &[("n", &n.to_string())]) });
        let numbers = |format: &str, said: &'static str| row("references.noteOptions", json!({"kind": "footnote", "numFmt": format}), "icons/number-123.svg", said);
        let turn = |to: &str, words: &'static str| row("references.convertNotes", json!({ "to": to }), "icons/refresh.svg", t(words));
        vec![
            under(Hue::Lay, vec![menu("word-add-text", "icons/text-plus.svg", phrase("In the Contents"), vec![level(1), level(2), level(3), Entry::Rule, level(0)])]),
            under(Hue::Text, vec![
                does("word-next-note", "icons/arrow-down.svg", phrase("Next Footnote"), "references.nextFootnote", json!({})).reads(),
                menu(
                    "word-notes-how",
                    "icons/asterisk.svg",
                    phrase("Footnote Options"),
                    vec![
                        numbers("decimal", "1, 2, 3"),
                        numbers("lowerLetter", "a, b, c"),
                        numbers("lowerRoman", "i, ii, iii"),
                        numbers("decimalEnclosedCircle", "①, ②, ③"),
                        Entry::Rule,
                        row("references.noteOptions", json!({"kind": "footnote", "numRestart": "continuous"}), "icons/number-123.svg", t("Numbered Throughout")),
                        row("references.noteOptions", json!({"kind": "footnote", "numRestart": "eachPage"}), "icons/file.svg", t("Restart Each Page")),
                        Entry::Rule,
                        row("references.noteOptions", json!({"kind": "footnote", "pos": "pageBottom"}), "icons/box-align-bottom.svg", t("At the Page’s Foot")),
                        row("references.noteOptions", json!({"kind": "footnote", "pos": "beneathText"}), "icons/line-height.svg", t("Under the Text")),
                        Entry::Rule,
                        turn("endnote", phrase("Footnotes to Endnotes")),
                        turn("footnote", phrase("Endnotes to Footnotes")),
                    ],
                ),
            ]),
            under(Hue::Look, vec![
                call("word-mark-entry", "icons/tag.svg", phrase("Mark Index Entry…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Entry, Some("word-mark-entry"), w, cx)).short(phrase("Mark Entry")),
                menu(
                    "word-index",
                    "icons/vocabulary.svg",
                    phrase("Index"),
                    vec![row("references.index", json!({"columns": 1}), "icons/file-text.svg", t("One Column")), row("references.index", json!({"columns": 2}), "icons/columns-2.svg", t("Two Columns")), row("references.index", json!({"columns": 2, "headings": true}), "icons/letter-a.svg", t("With Letters over Each Part")), Entry::Rule, row("references.updateIndex", json!({}), "icons/refresh.svg", t("Update Index"))],
                ),
            ]),
        ]
    }

    pub(super) fn review_more(&self) -> Vec<Set<Self>> {
        let kept = self.session.doc.settings.protection.clone().unwrap_or_else(|| "none".into());
        let only = |mode: &str, icon: &'static str, words: &'static str| row_on("review.restrict", json!({ "mode": mode }), icon, t(words), kept == mode);
        vec![
            under(Hue::Text, vec![
                menu(
                    "word-comments-gone",
                    "icons/message.svg",
                    phrase("Delete Comments"),
                    vec![row("review.deleteComment", json!({}), "icons/trash.svg", t("Delete This Comment")), row("review.deleteComment", json!({"all": true}), "icons/trash.svg", t("Delete All Comments"))],
                )
                .live(!self.session.doc.comments.is_empty()),
                call("word-language", "icons/language.svg", phrase("Language"), Self::drop_languages),
                does("word-no-proof", "icons/text-spellcheck.svg", phrase("Leave Unchecked"), "review.language", json!({"noProof": true})),
            ]),
            under(Hue::Plain, vec![
                call("word-compare", "icons/arrows-split.svg", phrase("Compare with a File…"), Self::ask_compare).short(phrase("Compare")),
                menu(
                    "word-restrict",
                    "icons/lock.svg",
                    phrase("Restrict Editing"),
                    vec![only("none", "icons/lock-open.svg", phrase("Anything Can Change")), only("readOnly", "icons/eye.svg", phrase("Reading Only")), only("comments", "icons/message.svg", phrase("Comments Only")), only("trackedChanges", "icons/git-diff.svg", phrase("Every Change Tracked"))],
                )
                .short(phrase("Restrict")),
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
            set(Hue::Lay, vec![
                call("word-ruler", "icons/ruler-2.svg", phrase("Ruler"), |_: &mut Self, _, cx| ruler::turn(cx)).lit(ruler::out()).reads(),
                self.marks_tool("word-view-marks"),
                call("word-navigate", "icons/layout-sidebar.svg", phrase("Navigation"), |this: &mut Self, _, cx| this.toggle_side(cx)).lit(self.side_out()).reads(),
                does("word-view-changes", "icons/eye.svg", phrase("Show Changes"), "review.markup", json!({})).lit(self.session.view.show_markup).reads(),
            ]),
            set(Hue::Data, vec![zoom("word-view-fit", "icons/focus-2.svg", phrase("Fit Page"), Fit::Page), zoom("word-view-whole", "icons/zoom-reset.svg", phrase("Actual Size"), Fit::At(1.)), zoom("word-view-wide", "icons/width-wide.svg", phrase("Fit Width"), Fit::Width), zoom("word-view-page", "icons/file.svg", phrase("Whole Page"), Fit::Whole)]),
            set(Hue::Plain, vec![call("word-view-find", "icons/search.svg", phrase("Find (⌘F)"), |this: &mut Self, w, cx| this.find_turn(false, w, cx)).short(phrase("Find")).lit(self.finding()).reads()]),
        ]
    }

    pub(super) fn table_more(&self) -> Vec<Set<Self>> {
        let stand = |align: &str, icon: &'static str, words: &'static str| row("table.properties", json!({ "align": align }), icon, t(words));
        let sum = |of: &str, icon: &'static str, words: &'static str| row("table.formula", json!({ "formula": of }), icon, t(words));
        let turn = |value: &str, icon: &'static str, words: &'static str| row("table.textDirection", json!({ "value": value }), icon, t(words));
        vec![
            under(Hue::Plain, vec![
                menu(
                    "word-table-take",
                    "icons/select-all.svg",
                    phrase("Select"),
                    vec![row("table.selectTable", json!({}), "icons/insert-table.svg", t("Table")), row("table.selectRow", json!({}), "icons/table-row.svg", t("Row")), row("table.selectCell", json!({}), "icons/square.svg", t("Cell"))],
                ),
                does("word-table-part", "icons/separator-horizontal.svg", phrase("Split Table"), "table.splitTable", json!({})),
                call("word-cell-size", "icons/dimensions.svg", phrase("Cell Size…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Cell, Some("word-cell-size"), w, cx)),
                call("word-cell-air", "icons/box-padding.svg", phrase("Cell Margins…"), |this: &mut Self, w, cx| this.ask(ask::Asked::CellAir, Some("word-cell-air"), w, cx)),
            ]),
            under(Hue::Lay, vec![
                menu("word-table-stand", "icons/align-center.svg", phrase("Table Alignment"), vec![stand("left", "icons/align-left.svg", phrase("Left")), stand("center", "icons/align-center.svg", phrase("Center")), stand("right", "icons/align-right.svg", phrase("Right"))]).short(phrase("Placement")),
                menu("word-cell-turn", "icons/text-orientation.svg", phrase("Text Direction"), vec![turn("horizontal", "icons/text-direction-ltr.svg", phrase("Across")), turn("down", "icons/arrow-down.svg", phrase("Down the Page")), turn("up", "icons/arrow-up.svg", phrase("Up the Page"))]),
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
                menu("word-table-text", "icons/text-wrap.svg", phrase("Table to Text"), vec![row("table.toText", json!({"separator": "tab"}), "icons/arrow-bar-to-right.svg", t("Tabs Between Cells")), row("table.toText", json!({"separator": "comma"}), "icons/comma.svg", t("Commas Between Cells"))]).short(phrase("To Text")),
            ]),
        ]
    }

    // -- things: pictures, shapes, charts and diagrams

    pub(super) fn picture_more(&self) -> Vec<Set<Self>> {
        let look = |cmd: &str, with: Value, icon: &'static str, words: &'static str| row(cmd, with, icon, t(words));
        vec![
            under(Hue::Put, vec![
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
                ),
                call("word-pic-edge", "icons/border-outer.svg", phrase("Picture Border"), |this: &mut Self, w, cx| this.drop_plain_colors("word-pic-edge", w, cx)).face(Face::Color(None)).short(phrase("Border")),
            ]),
            under(Hue::Look, vec![
                menu(
                    "word-pic-light",
                    "icons/brightness-up.svg",
                    phrase("Corrections"),
                    vec![
                        look("picture.corrections", json!({"brightness": 20}), "icons/brightness-up.svg", phrase("Brighter")),
                        look("picture.corrections", json!({"brightness": -20}), "icons/brightness-down.svg", phrase("Darker")),
                        look("picture.corrections", json!({"contrast": 20}), "icons/contrast-2.svg", phrase("More Contrast")),
                        look("picture.corrections", json!({"contrast": -20}), "icons/contrast-2.svg", phrase("Less Contrast")),
                        look("picture.corrections", json!({"sharpen": 40}), "icons/focus-2.svg", phrase("Sharper")),
                    ],
                ),
                menu(
                    "word-pic-ink",
                    "icons/color-swatch.svg",
                    phrase("Picture Color"),
                    vec![
                        look("picture.color", json!({"mode": "grayscale"}), "icons/circle-half.svg", phrase("Grayscale")),
                        look("picture.color", json!({"mode": "sepia"}), "icons/photo.svg", phrase("Sepia")),
                        look("picture.color", json!({"mode": "washout"}), "icons/droplet.svg", phrase("Washed Out")),
                        look("picture.color", json!({"mode": "blackAndWhite"}), "icons/contrast-2.svg", phrase("Black and White")),
                        look("picture.color", json!({"mode": "saturation", "saturation": 200}), "icons/palette.svg", phrase("Vivid")),
                    ],
                )
                .short(phrase("Color")),
                menu(
                    "word-pic-art",
                    "icons/wand.svg",
                    phrase("Picture Effects"),
                    vec![
                        look("picture.effects", json!({"effect": "blur"}), "icons/blur.svg", phrase("Blur")),
                        look("picture.effects", json!({"effect": "invert"}), "icons/contrast-2.svg", phrase("Invert")),
                        look("picture.effects", json!({"effect": "posterize"}), "icons/stack-2.svg", phrase("Few Colors")),
                        look("picture.effects", json!({"effect": "pixelate"}), "icons/grid-4x4.svg", phrase("Pixels")),
                    ],
                )
                .short(phrase("Effects")),
                menu("word-pic-clear", "icons/droplet-half.svg", phrase("Transparency"), [0, 20, 40, 60, 80].into_iter().map(|p| row("picture.transparency", json!({ "percent": p }), "icons/droplet-half.svg", format!("{p}%"))).collect()),
                does("word-pic-ground", "icons/background.svg", phrase("Remove Background"), "picture.removeBackground", json!({})),
                does("word-pic-reset", "icons/refresh.svg", phrase("Reset Picture"), "picture.reset", json!({})),
            ]),
            self.place_more(),
        ]
    }

    /// Where a thing stands, for all of them.
    pub(super) fn place_more(&self) -> Set<Self> {
        let at = |preset: &str, icon: &'static str, words: &'static str| row("arrange.position", json!({ "preset": preset }), icon, t(words));
        let side = |side: &str, icon: &'static str, words: &'static str| row("arrange.wrapText", json!({ "side": side }), icon, t(words));
        let free = self.wrap_here().is_some_and(|w| w != "inline");
        under(Hue::Lay, vec![
            menu(
                "word-pic-spot",
                "icons/layout-grid.svg",
                phrase("Position on the Page"),
                vec![
                    at("topLeft", "icons/align-box-left-top.svg", phrase("Top Left")),
                    at("topCenter", "icons/align-box-center-top.svg", phrase("Top Center")),
                    at("topRight", "icons/align-box-right-top.svg", phrase("Top Right")),
                    at("middleLeft", "icons/align-box-left-middle.svg", phrase("Middle Left")),
                    at("middleCenter", "icons/align-box-center-middle.svg", phrase("Middle Center")),
                    at("middleRight", "icons/align-box-right-middle.svg", phrase("Middle Right")),
                    at("bottomLeft", "icons/align-box-left-bottom.svg", phrase("Bottom Left")),
                    at("bottomCenter", "icons/align-box-center-bottom.svg", phrase("Bottom Center")),
                    at("bottomRight", "icons/align-box-right-bottom.svg", phrase("Bottom Right")),
                ],
            )
            .short(phrase("Position")),
            menu("word-pic-sides", "icons/text-wrap.svg", phrase("Text on Its Sides"), vec![side("bothSides", "icons/align-center.svg", phrase("Both Sides")), side("left", "icons/align-left.svg", phrase("Left Only")), side("right", "icons/align-right.svg", phrase("Right Only")), side("largest", "icons/text-wrap.svg", phrase("The Wider Side"))]).short(phrase("Sides")).live(free),
            call("word-pic-angle", "icons/angle.svg", phrase("Rotation…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Angle, Some("word-pic-angle"), w, cx)),
        ])
    }

    pub(super) fn shape_more(&self) -> Vec<Set<Self>> {
        let Some((_, InlineObject::Shape { fill, stroke, .. })) = objects::object_selection(&self.session) else { return vec![self.place_more()] };
        let become_ = |kind: &str, icon: &'static str, words: &'static str| row("shape.change", json!({ "kind": kind }), icon, t(words));
        let look = |with: Value, icon: &'static str, words: &'static str| row("shape.effects", with, icon, t(words));
        vec![
            set(Hue::Look, vec![
                call("word-shape-fill", "icons/paint-bucket.svg", phrase("Shape Fill"), |this: &mut Self, w, cx| this.drop_plain_colors("word-shape-fill", w, cx)).face(Face::Color(fill.map(ink))).short(phrase("Fill")),
                call("word-shape-edge", "icons/pencil.svg", phrase("Shape Outline"), |this: &mut Self, w, cx| this.drop_plain_colors("word-shape-edge", w, cx)).face(Face::Color(stroke.map(ink))).short(phrase("Outline")),
                menu(
                    "word-shape-look",
                    "icons/shadow.svg",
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
                menu(
                    "word-shape-change",
                    "icons/shapes.svg",
                    phrase("Change Shape"),
                    vec![
                        become_("rectangle", "icons/square.svg", phrase("Rectangle")),
                        become_("roundedRectangle", "icons/squircle.svg", phrase("Rounded Rectangle")),
                        become_("ellipse", "icons/circle.svg", phrase("Ellipse")),
                        become_("triangle", "icons/triangle.svg", phrase("Triangle")),
                        become_("diamond", "icons/square-rotated.svg", phrase("Diamond")),
                        become_("star", "icons/star.svg", phrase("Star")),
                        become_("heart", "icons/heart.svg", phrase("Heart")),
                    ],
                ),
            ]),
            self.place_more(),
        ]
    }

    pub(super) fn chart_more(&self) -> Vec<Set<Self>> {
        // One made in another program is shown and kept, and its numbers are its own.
        let Some(spec) = chart::selected_chart(&self.session) else { return vec![self.place_more()] };
        let now = serde_json::to_value(&*spec).unwrap_or_default();
        let is = |key: &str, v: &str| now[key].as_str() == Some(v);
        vec![
            set(Hue::Put, vec![
                menu("word-chart-kind", "icons/chart-bar.svg", phrase("Chart Type"), charts().map(|(kind, icon, words)| row_on("chart.type", json!({ "type": kind }), icon, t(words), is("type", kind) || is("kind", kind))).collect()),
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
                does("word-chart-labels", "icons/tag.svg", phrase("Data Labels"), "chart.dataLabels", json!({})).lit(now["dataLabels"].as_bool().unwrap_or(false)),
            ]),
            self.place_more(),
        ]
    }

    pub(super) fn diagram_more(&self) -> Vec<Set<Self>> {
        let Some(_) = smart_art::selected_smart_art(&self.session) else { return vec![self.place_more()] };
        let colors = |variant: &str, icon: &'static str, words: String| row("smartArt.colors", json!({ "variant": variant }), icon, words);
        vec![
            set(Hue::Put, vec![
                call("word-diagram-text", "icons/list-details.svg", phrase("Edit Items…"), |this: &mut Self, w, cx| this.ask(ask::Asked::Items, Some("word-diagram-text"), w, cx)),
                does("word-diagram-more", "icons/plus.svg", phrase("Add an Item"), "smartArt.addShape", json!({"text": t("New Item")})),
                menu("word-diagram-kind", "icons/sitemap.svg", phrase("Diagram Layout"), diagrams().map(|(kind, icon, words)| row("smartArt.layout", json!({ "layout": kind }), icon, t(words))).collect()).short(phrase("Layout")),
                menu("word-diagram-ink", "icons/palette.svg", phrase("Diagram Colors"), std::iter::once(colors("colorful", "icons/palette.svg", t("Colorful").into())).chain((1..=6).map(|n| colors(&format!("accent{n}"), "icons/droplet.svg", tf("Color {n}", &[("n", &n.to_string())])))).collect()).short(phrase("Colors")),
            ]),
            self.place_more(),
        ]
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
        let more = if now.is_some() || self.list_now().is_some() { vec![Row::new("restart", t("Restart at 1")), Row::new("continue", t("Continue Numbering")), Row::new("from", t("Start At…"))] } else { Vec::new() };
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
        let more = if matches!(what, "word-shape-edge" | "word-pic-edge") { [0.5, 1., 2., 4.].into_iter().map(|w| Row::new(format!("w{w}"), format!("{w} pt"))).collect() } else { Vec::new() };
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
        self.drop(what, Card::Cells(Cells { cells, across: 3, size: (104., 30.), named: true, chosen: None, more: Vec::new() }), window, cx);
    }

    fn drop_pairs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &self.session.doc.settings;
        let chosen = Some(format!("{}|{}", s.major_font, s.minor_font).into());
        let rows = PAIRS.iter().map(|(h, b)| Row { key: format!("{h}|{b}").into(), words: if h == b { (*h).into() } else { format!("{h}, {b}").into() }, face: crate::office_faces::family(&(*h).into(), window) }).collect();
        self.drop("word-theme-fonts", Card::List(List { rows, chosen, width: 240., entry: Typed::None }), window, cx);
    }

    fn drop_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = LANGUAGES.iter().map(|(key, words)| Row::new(*key, *words)).collect();
        self.drop("word-language", Card::List(List { rows, chosen: None, width: 230., entry: Typed::Filter }), window, cx);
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
            "word-frame" => ("design.pageBorders", if key == "off" { json!({"kind": "none"}) } else { json!({"kind": "box", "width": if key == "thick" { 2.25 } else { 0.75 }, "style": key}) }),
            "word-char-shade" => ("format.shading", json!({ "color": hex() })),
            "word-ground" => ("para.shading", json!({ "color": hex() })),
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
            "word-language" => ("review.language", json!({"lang": key, "noProof": false})),
            _ => return None,
        })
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

    fn ask_text_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn ask_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

/// What a document's words can be taken from: another document, or text.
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

fn is_document(name: &str) -> bool {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "txt" | "md" | "rtf" | "html" | "htm")
}

fn ink(c: wordcraft_doc::props::Rgb) -> Hsla {
    rgb(u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2)).into()
}

fn charts() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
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

fn diagrams() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    [
        ("basicList", "icons/list-details.svg", phrase("List")),
        ("process", "icons/arrow-right.svg", phrase("Process")),
        ("cycle", "icons/refresh.svg", phrase("Cycle")),
        ("hierarchy", "icons/sitemap.svg", phrase("Hierarchy")),
        ("pyramid", "icons/pyramid.svg", phrase("Pyramid")),
        ("radial", "icons/sun.svg", phrase("Radial")),
        ("matrix", "icons/layout-grid.svg", phrase("Matrix")),
        ("venn", "icons/blend-mode.svg", phrase("Overlapping Circles")),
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
