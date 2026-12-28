//! What in a document somebody could not read, hear or find their way by: a
//! picture nobody described, a table with no header, pale words, a slide
//! without a title. The host says what its document has (`Checks`), the
//! rules are here, and each thing found is gone to by its id.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use crate::i18n::{phrase, t, tf};
use crate::office_ui::{button, icon_w, strip_button, Lit};
use crate::scroll::Scrollers;
use crate::widgets::{chosen, float_shadow, next_frame, row_button, swallow_click, Lights as _};

/// The tool of the Review page.
pub const REVIEW: (&str, &str) = ("icons/accessibility.svg", phrase("Check Accessibility"));

/// What a thing of a document is, as far as the rules ask.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A heading by its level, 1 the first.
    Heading(u8),
    /// Anything seen that is not words: a picture, a shape with no words in it, a chart, a diagram, a model.
    Picture,
    /// A table: whether its first row is marked as its header, and whether cells of it are joined.
    Table { header: bool, joined: bool },
    /// Words of one look: their ink and what they stand on as `RRGGBB`, their size in points.
    Words { ink: u32, ground: u32, size: f32, bold: bool },
    /// A slide, with its title's words where it has any.
    Slide { title: Option<String> },
    /// A sheet of a workbook, which `said` names, and whether that is the name it was made with.
    Sheet { untouched: bool },
    /// A link, which `said` has the words of.
    Link,
    /// A picture or a shape let out of the words, which a reader by ear meets where it is anchored.
    Floating,
    /// Empty paragraphs one after another where room was wanted.
    Blank,
    /// A row or a column of a table with nothing in it.
    BlankCells,
    /// The document itself, where it has no title of its own.
    Untitled,
}

/// One thing of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// What the host goes to it by: handed back in `AccessPaneEvent::Go`.
    pub id: String,
    pub kind: Kind,
    /// What it is called in the list: a picture's name, a heading's words.
    pub said: String,
    /// What a picture shows, in words, where it says so.
    pub alt: String,
    /// Marked as one that says nothing.
    pub decorative: bool,
}

impl Thing {
    pub fn new(id: impl Into<String>, kind: Kind, said: impl Into<String>) -> Thing {
        Thing { id: id.into(), kind, said: said.into(), alt: String::new(), decorative: false }
    }

    pub fn alt(mut self, words: impl Into<String>) -> Thing {
        self.alt = words.into();
        self
    }

    pub fn decorative(mut self, so: bool) -> Thing {
        self.decorative = so;
        self
    }
}

/// A document that can be looked through: everything in it the rules ask of, in the order it is read.
pub trait Checks {
    fn things(&self) -> Vec<Thing>;

    /// What puts right a thing that does not keep this rule: the icon and the words of a button at the end of its line. `AccessMend` says it was pressed.
    fn mends(&self, _rule: Rule) -> Option<(&'static str, &'static str)> {
        None
    }
}

/// How much a thing found is in the way, as Office has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    Error,
    Warning,
    Tip,
}

impl Weight {
    fn words(self) -> &'static str {
        match self {
            Weight::Error => phrase("Errors"),
            Weight::Warning => phrase("Warnings"),
            Weight::Tip => phrase("Tips"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Description,
    Header,
    Title,
    Contrast,
    Joined,
    SameTitle,
    Levels,
    SheetName,
    LinkWords,
    Floating,
    Blank,
    BlankCells,
    Untitled,
}

impl Rule {
    const ALL: [Rule; 13] = [Rule::Description, Rule::Header, Rule::Title, Rule::Contrast, Rule::Joined, Rule::SameTitle, Rule::Levels, Rule::SheetName, Rule::LinkWords, Rule::Floating, Rule::Blank, Rule::BlankCells, Rule::Untitled];

    pub fn weight(self) -> Weight {
        match self {
            Rule::Description | Rule::Header | Rule::Title => Weight::Error,
            Rule::Contrast | Rule::Joined | Rule::Levels | Rule::Floating | Rule::Blank | Rule::BlankCells => Weight::Warning,
            Rule::SameTitle | Rule::SheetName | Rule::LinkWords | Rule::Untitled => Weight::Tip,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Rule::Description => phrase("Missing alternative text"),
            Rule::Header => phrase("Missing table header"),
            Rule::Title => phrase("Missing slide title"),
            Rule::Contrast => phrase("Hard-to-read text contrast"),
            Rule::Joined => phrase("Use of merged or split cells"),
            Rule::SameTitle => phrase("Duplicate slide title"),
            Rule::Levels => phrase("Skipped heading level"),
            Rule::SheetName => phrase("Default sheet name"),
            Rule::LinkWords => phrase("Unclear link text"),
            Rule::Floating => phrase("Image or object not inline"),
            Rule::Blank => phrase("Repeated blank characters"),
            Rule::BlankCells => phrase("Blank rows or columns in table"),
            Rule::Untitled => phrase("Missing document title"),
        }
    }
}

/// A rule not kept, and the things that do not keep it, by their ids and their names.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub rule: Rule,
    pub things: Vec<(String, String)>,
    /// What puts one right (`Checks::mends`).
    pub mend: Option<(&'static str, &'static str)>,
}

/// How far apart in lightness two colors are, from 1 to 21, as the web's
/// guidelines count it.
pub fn contrast(a: u32, b: u32) -> f32 {
    let light = |c: u32| {
        let of = |v: u32| {
            let v = (v & 0xFF) as f32 / 255.;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * of(c >> 16) + 0.7152 * of(c >> 8) + 0.0722 * of(c)
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What of a document does not keep the rules, the worst first.
pub fn check(document: &dyn Checks) -> Vec<Found> {
    let things = document.things();
    let mut titles: std::collections::HashMap<String, usize> = Default::default();
    for thing in &things {
        if let Kind::Slide { title: Some(title) } = &thing.kind {
            *titles.entry(title.trim().to_lowercase()).or_default() += 1;
        }
    }
    let mut level = 0;
    let mut found: Vec<Found> = Rule::ALL.map(|rule| Found { rule, things: Vec::new(), mend: document.mends(rule) }).into();
    for thing in &things {
        let mut say = |rule: Rule| {
            if let Some(f) = found.iter_mut().find(|f| f.rule == rule) {
                f.things.push((thing.id.clone(), thing.said.clone()));
            }
        };
        match &thing.kind {
            // The first heading may be of any level: a chapter of a larger work begins where it does.
            Kind::Heading(l) => {
                if level > 0 && *l > level + 1 {
                    say(Rule::Levels);
                }
                level = *l;
            }
            Kind::Picture if !thing.decorative && thing.alt.trim().is_empty() => say(Rule::Description),
            Kind::Picture => {}
            Kind::Table { header, joined } => {
                if !header {
                    say(Rule::Header);
                }
                if *joined {
                    say(Rule::Joined);
                }
            }
            Kind::Words { ink, ground, size, bold } => {
                let large = *size >= 18. || *bold && *size >= 14.;
                if contrast(*ink, *ground) < if large { 3. } else { 4.5 } {
                    say(Rule::Contrast);
                }
            }
            Kind::Slide { title } => match title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                None => say(Rule::Title),
                Some(title) if titles.get(&title.to_lowercase()).is_some_and(|n| *n > 1) => say(Rule::SameTitle),
                _ => {}
            },
            Kind::Sheet { untouched } => {
                if *untouched {
                    say(Rule::SheetName);
                }
            }
            Kind::Link => {
                let words = thing.said.trim().to_lowercase();
                const EMPTY: [&str; 12] = ["click here", "here", "link", "more", "read more", "this", "点击这里", "這裡", "这里", "ここ", "여기", "ici"];
                if words.is_empty() || EMPTY.contains(&words.as_str()) || words.starts_with("http://") || words.starts_with("https://") || words.starts_with("www.") {
                    say(Rule::LinkWords);
                }
            }
            Kind::Floating => say(Rule::Floating),
            Kind::Blank => say(Rule::Blank),
            Kind::BlankCells => say(Rule::BlankCells),
            Kind::Untitled => say(Rule::Untitled),
        }
    }
    found.retain(|f| !f.things.is_empty());
    found.sort_by_key(|f| f.rule.weight());
    found
}

pub enum AccessPaneEvent {
    /// The thing pressed, by its id: the host brings it into view and chooses it.
    Go(String),
    Gone,
}

/// The button at the end of a thing's line was pressed: the host puts it right.
pub struct AccessMend {
    pub rule: Rule,
    pub id: String,
}

/// The pane of what was found, beside the document.
pub struct AccessPane {
    found: Vec<Found>,
    out: bool,
    here: Option<String>,
    scroll: ScrollHandle,
}

impl EventEmitter<AccessPaneEvent> for AccessPane {}
impl EventEmitter<AccessMend> for AccessPane {}

const WIDE: f32 = 270.;

impl AccessPane {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        AccessPane { found: Vec::new(), out: false, here: None, scroll: ScrollHandle::new() }
    }

    pub fn is_out(&self) -> bool {
        self.out
    }

    /// Out with what `check` found, or away, for the tool that turns it.
    pub fn turn(&mut self, found: Vec<Found>, _: &mut Window, cx: &mut Context<Self>) {
        self.out = !self.out;
        if self.out {
            (self.found, self.here) = (found, None);
            self.scroll.set_offset(Point::default());
        }
        cx.notify();
    }

    /// What is found now, once the document changed: a thing put right leaves the list.
    pub fn set(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        if self.found != found {
            self.found = found;
            cx.notify();
        }
    }

    pub fn name(&self, scrollers: &Scrollers) {
        if self.out {
            scrollers.name(&self.scroll);
        }
    }
}

impl Render for AccessPane {
    /// A card `WIDE` across: the host lays it at a side of the document.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let there = chosen("part-access", self.out);
        if there <= 0. {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let tall = (f32::from(window.viewport_size().height) * 0.66).min(460.);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut weight = None;
        for found in &self.found {
            let now = found.rule.weight();
            if weight != Some(now) {
                weight = Some(now);
                let ink = match now {
                    Weight::Error => theme.danger,
                    Weight::Warning => theme.warning,
                    Weight::Tip => theme.link,
                };
                rows.push(
                    h_flex()
                        .pt(px(8.))
                        .pb(px(2.))
                        .px(px(8.))
                        .gap(px(6.))
                        .child(Icon::default().path(if now == Weight::Tip { "icons/info.svg" } else { "icons/triangle-alert.svg" }).with_size(px(14.)).text_color(ink))
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t(now.words())))
                        .into_any_element(),
                );
            }
            rows.push(div().px(px(8.)).pt(px(4.)).pb(px(1.)).font_weight(FontWeight::MEDIUM).child(tf("{rule} ({n})", &[("rule", &t(found.rule.words())), ("n", &found.things.len())])).into_any_element());
            for (k, (id, said)) in found.things.iter().enumerate() {
                let light = format!("part-access-{:?}-{k}", found.rule);
                let (go, here) = (id.clone(), self.here.as_ref() == Some(id));
                let mend = found.mend.map(|(icon, words)| {
                    let (rule, id) = (found.rule, id.clone());
                    row_button(format!("{light}-mend"), icon, t(words), (button(), icon_w()), true, &theme).on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        swallow_click(window, cx);
                        this.here = Some(id.clone());
                        cx.emit(AccessMend { rule, id: id.clone() });
                        cx.notify();
                    }))
                });
                rows.push(
                    h_flex()
                        .id(SharedString::from(light.clone()))
                        .min_h(px(26.))
                        .py(px(4.))
                        .pl(px(20.))
                        .pr(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .lights_or(light, here, theme.foreground.opacity(0.07), theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 }))
                        .child(div().flex_1().min_w_0().truncate().child(said.clone()))
                        .children(mend)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.here = Some(go.clone());
                            cx.emit(AccessPaneEvent::Go(go.clone()));
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        let good = self.found.is_empty();
        v_flex()
            .id("part-access")
            .occlude()
            .min_h_0()
            .w(px(WIDE))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(&theme))
            .opacity(there)
            .child(
                h_flex().h(px(34.)).flex_shrink_0().pl(px(12.)).pr(px(4.)).justify_between().child(div().font_weight(FontWeight::SEMIBOLD).child(t("Accessibility"))).child(strip_button("part-access-close", "icons/close.svg", t("Close"), Lit::Off, true, &theme).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.out = false;
                    cx.emit(AccessPaneEvent::Gone);
                    cx.notify();
                }))),
            )
            .child(
                // The last line in view is clear of the card's corners.
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .pb(px(6.))
                    .child(div()
                    .id("part-access-list")
                    .min_h_0()
                    .max_h(px(tall))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(4.))
                    .pb(px(2.))
                    .child(v_flex().children(rows))
                    .when(good, |d| d.child(h_flex().p(px(8.)).gap(px(8.)).child(Icon::default().path("icons/circle-check.svg").with_size(px(16.)).text_color(theme.success)).child(t("Looks good! No issues found.")))))
                    .vertical_scrollbar(&self.scroll),
            )
            .when(there < 1., |d| d.child(next_frame()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{check, contrast, Checks, Kind, Rule, Thing};

    struct Of(Vec<Thing>);
    impl Checks for Of {
        fn things(&self) -> Vec<Thing> {
            self.0.clone()
        }
    }

    fn rules(things: Vec<Thing>) -> Vec<(Rule, Vec<String>)> {
        check(&Of(things)).into_iter().map(|f| (f.rule, f.things.into_iter().map(|t| t.0).collect())).collect()
    }

    #[test]
    fn each_rule_finds_its_own_and_leaves_what_is_right() {
        let words = |ink, size, bold| Kind::Words { ink, ground: 0xFFFFFF, size, bold };
        let found = rules(vec![
            Thing::new("h1", Kind::Heading(2), "a"),
            Thing::new("h2", Kind::Heading(4), "b"),
            Thing::new("h3", Kind::Heading(1), "c"),
            Thing::new("h4", Kind::Heading(2), "d"),
            Thing::new("p1", Kind::Picture, "x"),
            Thing::new("p2", Kind::Picture, "x").alt("A map of the bay"),
            Thing::new("p3", Kind::Picture, "x").decorative(true),
            Thing::new("t1", Kind::Table { header: false, joined: true }, "x"),
            Thing::new("t2", Kind::Table { header: true, joined: false }, "x"),
            Thing::new("w1", words(0x999999, 12., false), "x"),
            Thing::new("w2", words(0x767676, 12., false), "x"),
            Thing::new("w3", words(0x8F8F8F, 14., true), "x"),
            Thing::new("w4", words(0x8F8F8F, 14., false), "x"),
            Thing::new("s1", Kind::Slide { title: Some("Plan".into()) }, "x"),
            Thing::new("s2", Kind::Slide { title: Some(" plan ".into()) }, "x"),
            Thing::new("s3", Kind::Slide { title: Some("  ".into()) }, "x"),
            Thing::new("n1", Kind::Sheet { untouched: true }, "Sheet1"),
            Thing::new("l1", Kind::Link, "Click here"),
            Thing::new("l2", Kind::Link, "The report of 2026"),
        ]);
        let of = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            found,
            vec![
                (Rule::Description, of(&["p1"])),
                (Rule::Header, of(&["t1"])),
                (Rule::Title, of(&["s3"])),
                (Rule::Contrast, of(&["w1", "w4"])),
                (Rule::Joined, of(&["t1"])),
                (Rule::Levels, of(&["h2"])),
                (Rule::SameTitle, of(&["s1", "s2"])),
                (Rule::SheetName, of(&["n1"])),
                (Rule::LinkWords, of(&["l1"])),
            ]
        );
        assert!(rules(vec![Thing::new("p", Kind::Heading(3), "x")]).is_empty());
    }

    #[test]
    fn contrast_is_counted_as_the_guidelines_do() {
        assert!((contrast(0, 0xFFFFFF) - 21.).abs() < 0.01);
        assert!((contrast(0x767676, 0xFFFFFF) - 4.54).abs() < 0.01);
    }
}
