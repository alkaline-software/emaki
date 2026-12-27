//! A thesaurus, by the system's own dictionaries (`sys::thesaurus`): the
//! senses of a word, each with the words that say the same and those that
//! say the opposite. The Mac has one of English and one of Chinese; other
//! languages have none, and the tool for it is not offered there.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use super::card::{self, Drops, Shell};
use super::{sys, xml};
use crate::i18n::{phrase, t, tf};
use crate::scroll::Scrollers;
use crate::widgets::{swallow_click, tip, Lights as _};

/// One meaning of a word.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sense {
    /// What part of speech it is, in the thesaurus's own words: `adjective`.
    pub kind: String,
    /// A sentence with it, or what it means.
    pub said: String,
    pub same: Vec<String>,
    pub opposite: Vec<String>,
}

/// The tool of the Review page.
pub const REVIEW: (&str, &str) = ("icons/vocabulary.svg", phrase("Thesaurus"));

/// Whether there is a thesaurus of a language here: `en`, `en-GB`, `zh-Hans`.
pub fn has(language: &str) -> bool {
    cfg!(target_os = "macos") && (language.starts_with("en") || language.starts_with("zh"))
}

/// The language a word is in, for one whose text says none: `zh` for Chinese, and none for a script with no thesaurus here.
pub fn language_of(word: &str) -> &'static str {
    if word.chars().any(crate::fonts::is_cjk) { "zh" } else { "en" }
}

/// The senses of a word, off the main thread the first time: it opens a dictionary.
pub fn look_up(word: &str, language: &str) -> Vec<Sense> {
    let word = word.trim();
    if word.is_empty() || !has(language) {
        return Vec::new();
    }
    let find = |w: &str| sys::thesaurus(w, language).iter().flat_map(|page| senses(page)).collect::<Vec<_>>();
    let found = find(word);
    // At a sentence's beginning a word has a capital its entry has not.
    if found.is_empty() && word.chars().any(char::is_uppercase) { find(&word.to_lowercase()) } else { found }
}

/// Reads an entry's page: what it says is told by the classes of its spans.
fn senses(page: &str) -> Vec<Sense> {
    // What stands before the page's root is a document type, which the reader refuses.
    let Some(doc) = page.find("<html").and_then(|at| xml::parse(&page.as_bytes()[at..])) else { return Vec::new() };
    let class = |e: &xml::El, name: &str| e.attr("class").is_some_and(|c| c.split_whitespace().any(|c| c == name));
    /// The words in an element, less what is only punctuation between them (`gp`) and labels.
    fn words(e: &xml::El, out: &mut String) {
        for c in &e.children {
            match c {
                xml::Node::Raw(t) if !t.starts_with('<') => out.push_str(&xml::unescape(t)),
                xml::Node::El(e) if !e.attr("class").is_some_and(|c| c.split_whitespace().any(|c| c == "gp" || c == "lbl" || c == "pr" || c == "eg")) => words(e, out),
                _ => {}
            }
        }
    }
    let said = |e: &xml::El| {
        let mut out = String::new();
        words(e, &mut out);
        out.trim().to_string()
    };
    fn find<'a>(e: &'a xml::El, name: &str, out: &mut Vec<&'a xml::El>) {
        for c in e.els() {
            if c.attr("class").is_some_and(|k| k.split_whitespace().any(|k| k == name)) {
                out.push(c);
            } else {
                find(c, name, out);
            }
        }
    }
    let all = |e: &xml::El, name: &str| {
        let mut out = Vec::new();
        find(e, name, &mut out);
        out.iter().map(|e| said(e)).filter(|w| !w.is_empty()).collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    let mut parts = Vec::new();
    find(&doc.root, "se1", &mut parts);
    for part in parts {
        let mut kinds = Vec::new();
        find(part, "pos", &mut kinds);
        // Its own words are in the punctuation's class.
        let kind = kinds.first().map(|k| {
            let mut text = String::new();
            k.each(&mut |e| e.children.iter().for_each(|c| if let xml::Node::Raw(t) = c { text.push_str(t) }));
            text.trim().to_string()
        });
        let mut own = Vec::new();
        find(part, "se2", &mut own);
        let own = if own.is_empty() { vec![part] } else { own };
        for sense in own {
            let (mut same, mut opposite) = (all(sense, "syn"), all(sense, "ant"));
            let mut seen = std::collections::HashSet::new();
            same.retain(|w| seen.insert(w.clone()));
            opposite.retain(|w| seen.insert(w.clone()));
            if same.is_empty() && opposite.is_empty() {
                continue;
            }
            // Chinese says what it means, English a sentence with it.
            let mut told = Vec::new();
            find(sense, "msDict", &mut told);
            let meant = told.first().and_then(|d| all(d, "df").into_iter().next());
            let said = meant.or_else(|| {
                let mut lines = Vec::new();
                find(sense, "ex", &mut lines);
                lines.first().map(|e| said(e))
            });
            let _ = class;
            out.push(Sense { kind: kind.clone().unwrap_or_default(), said: said.unwrap_or_default(), same, opposite });
        }
    }
    out
}

/// A word as the one it takes the place of is written: with its first letter large, or all of them.
pub fn written_as(word: &str, was: &str) -> String {
    let upper = was.chars().any(char::is_alphabetic) && was.chars().all(|c| !c.is_lowercase()) && was.chars().any(char::is_uppercase);
    if upper && was.chars().count() > 1 {
        return word.to_uppercase();
    }
    if !was.starts_with(char::is_uppercase) {
        return word.into();
    }
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What a word means, by the first of the system's dictionaries that has it, in whichever language that is: there is one where there is no thesaurus.
#[cfg(target_os = "macos")]
pub fn means(word: &str) -> Vec<String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSRange, NSString};
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn DCSCopyTextDefinition(dictionary: *const AnyObject, text: *const NSString, range: NSRange) -> *mut NSString;
    }
    if word.trim().is_empty() {
        return Vec::new();
    }
    let text = NSString::from_str(word.trim());
    let range = NSRange { location: 0, length: text.length() };
    // SAFETY: a string and its whole range; what is copied is ours to let go of.
    let said = unsafe { Retained::from_raw(DCSCopyTextDefinition(std::ptr::null(), &*text, range)) };
    said.map(|s| meanings(&s.to_string())).unwrap_or_default()
}

/// No other system has dictionaries of its own.
#[cfg(not(target_os = "macos"))]
pub fn means(_: &str) -> Vec<String> {
    Vec::new()
}

/// What a definition says, a line a meaning.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn meanings(entry: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let all: Vec<char> = entry.chars().collect();
    for (i, c) in all.iter().enumerate() {
        let starts = ('①'..='⑳').contains(c) || (*c == '▸') || (c.is_ascii_digit() && i > 0 && all[i - 1] == ' ' && all.get(i + 1) == Some(&' '));
        if starts && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        if let Some(line) = lines.last_mut() {
            line.push(if *c == '\n' { ' ' } else { *c });
        }
    }
    lines.into_iter().map(|l| l.trim().trim_end_matches('|').trim().to_string()).filter(|l| !l.is_empty()).take(24).collect()
}

/// A word chosen, to stand where the one looked up does.
pub struct ThesaurusPicked {
    pub word: SharedString,
}

pub struct ThesaurusCard {
    shell: Shell,
    focus: FocusHandle,
    typed: Entity<InputState>,
    language: String,
    /// The word whose senses show, and none while they are looked for.
    of: String,
    senses: Option<Vec<Sense>>,
    /// What it means, in lines.
    means: Vec<String>,
    /// The word the arrows are on, counted through the senses.
    lit: Option<usize>,
    scroll: ScrollHandle,
    _typing: Subscription,
}

impl EventEmitter<ThesaurusPicked> for ThesaurusCard {}

impl Drops for ThesaurusCard {
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

const ROW: f32 = 26.;

impl ThesaurusCard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx));
        let _typing = cx.subscribe_in(&typed, window, |this, field, e: &InputEvent, _, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                let word = field.read(cx).value().to_string();
                this.find(word, cx);
            }
        });
        ThesaurusCard { shell: Shell::default(), focus: cx.focus_handle(), typed, language: "en".into(), of: String::new(), senses: None, means: Vec::new(), lit: None, scroll: ScrollHandle::new(), _typing }
    }

    pub fn is_out(&self) -> bool {
        self.shell.is_out()
    }

    /// Drops it from under a tool or a word, for the word chosen, or puts it
    /// away. `language` is the text's, and `language_of` where it says none.
    pub fn open(&mut self, word: &str, language: &str, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !card::drop_card(self, under, window, cx) {
            return;
        }
        self.language = language.into();
        self.typed.update(cx, |s, cx| {
            s.set_placeholder(t("Find"), window, cx);
            s.set_value(word.trim().to_string(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find(word.trim().to_string(), cx);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        card::put_away(self, window, cx);
    }

    pub fn name(&self, scrollers: &Scrollers) {
        if self.is_out() {
            scrollers.name_over(&self.scroll);
        }
    }

    fn find(&mut self, word: String, cx: &mut Context<Self>) {
        (self.of, self.senses, self.lit) = (word.clone(), None, None);
        self.scroll.set_offset(Point::default());
        let language = self.language.clone();
        let work = cx.background_executor().spawn(async move {
            let found = look_up(&word, &language);
            let means = means(&word);
            (word, found, means)
        });
        cx.spawn(async move |this, cx| {
            let (word, found, means) = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.of == word {
                    (this.senses, this.means) = (Some(found), means);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The words that can be taken, as they stand down the card.
    fn all(&self) -> Vec<&String> {
        self.senses.iter().flatten().flat_map(|s| s.same.iter().chain(&s.opposite)).collect()
    }

    /// The arrows go down the words, and Return takes the one they are on.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        let last = self.all().len().checked_sub(1);
        let Some(last) = last.filter(|_| !(m.platform || m.control || m.alt || m.shift)) else { return };
        match (e.keystroke.key.as_str(), self.lit) {
            ("down", lit) => self.lit = Some(lit.map_or(0, |l| (l + 1).min(last))),
            ("up", Some(0) | None) => self.lit = None,
            ("up", Some(l)) => self.lit = Some(l - 1),
            ("enter", Some(l)) => {
                let word = self.all().get(l).map(|w| SharedString::from(w.to_string()));
                self.close(window, cx);
                if let Some(word) = word {
                    cx.emit(ThesaurusPicked { word });
                }
            }
            _ => return,
        }
        // Its line in the card: the heads and what is said over them are lines too.
        if let Some(l) = self.lit {
            let mut left = l;
            let mut line = 0;
            for s in self.senses.iter().flatten() {
                let (same, more) = (s.same.len(), s.opposite.len());
                if left < same + more {
                    line += 1 + left + usize::from(left >= same);
                    break;
                }
                left -= same + more;
                line += 1 + same + more + usize::from(more > 0);
            }
            self.scroll.scroll_to_item(if l == 0 { 0 } else { line });
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, id: (usize, usize), nth: usize, word: &str, pale: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let light = format!("part-word-{}-{}", id.0, id.1);
        let (put, seek): (SharedString, String) = (word.to_string().into(), word.into());
        h_flex()
            .id(SharedString::from(light.clone()))
            .h(px(ROW))
            .pl(px(18.))
            .pr(px(3.))
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .lights_or(light.clone(), self.lit == Some(nth), theme.foreground.opacity(0.07), theme.primary.opacity(0.12))
            .child(div().flex_1().min_w_0().truncate().when(pale, |d| d.text_color(theme.muted_foreground)).child(word.to_string()))
            .child(
                div()
                    .id(SharedString::from(format!("{light}-seek")))
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .lights(format!("{light}-seek"), theme.foreground.opacity(0.09))
                    .child(Icon::default().path("icons/chevron-right.svg").with_size(px(12.)).text_color(theme.muted_foreground))
                    .managed_tooltip({
                        let words: SharedString = tf("Look Up {word}", &[("word", &word)]).into();
                        move |window, cx| tip(words.clone(), window, cx)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        swallow_click(window, cx);
                        this.typed.update(cx, |s, cx| s.set_value(seek.clone(), window, cx));
                        this.find(seek.clone(), cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.close(window, cx);
                cx.emit(ThesaurusPicked { word: put.clone() });
            }))
            .into_any_element()
    }
}

impl Render for ThesaurusCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if card::away(self) {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let wide = card::width(300., window);
        let tall = card::height(self, 420., 220., window);
        let (mut rows, mut nth): (Vec<AnyElement>, usize) = (Vec::new(), 0);
        for (n, sense) in self.senses.clone().unwrap_or_default().iter().enumerate() {
            rows.push(
                v_flex()
                    .pt(px(if n == 0 { 2. } else { 10. }))
                    .pb(px(3.))
                    .px(px(8.))
                    .child(h_flex().gap(px(6.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(sense.kind.clone()))
                    .when(!sense.said.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(sense.said.clone())))
                    .into_any_element(),
            );
            for (k, word) in sense.same.iter().enumerate() {
                rows.push(self.row((n, k), nth, word, false, cx));
                nth += 1;
            }
            if !sense.opposite.is_empty() {
                rows.push(div().px(px(8.)).pt(px(5.)).pb(px(2.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Antonyms")).into_any_element());
                for (k, word) in sense.opposite.iter().enumerate() {
                    rows.push(self.row((n, 1000 + k), nth, word, true, cx));
                    nth += 1;
                }
            }
        }
        if self.senses.is_some() && !self.means.is_empty() {
            rows.push(div().px(px(8.)).pt(px(if rows.is_empty() { 2. } else { 10. })).pb(px(3.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Definition")).into_any_element());
            rows.extend(self.means.iter().map(|line| div().px(px(8.)).py(px(2.)).text_size(px(12.)).line_height(px(17.)).child(line.clone()).into_any_element()));
        }
        let empty = rows.is_empty();
        let none = !self.of.is_empty() && self.senses.as_ref().is_some_and(Vec::is_empty) && self.means.is_empty();
        let body = v_flex()
            .w(px(wide))
            .capture_key_down(cx.listener(Self::key))
            .child(div().p(px(8.)).when(!empty || none, |d| d.border_b_1().border_color(theme.border)).child(div().h(px(28.)).flex().items_center().rounded(px(6.)).bg(gpui_component::input::ground(&theme)).child(Input::new(&self.typed).appearance(false).bordered(false))))
            .children((!empty || none).then(|| div().relative().child(div().id("part-words").w_full().max_h(px(tall - 45.)).overflow_y_scroll().track_scroll(&self.scroll).p(px(6.)).children(rows).when(none, |d| d.child(div().p(px(8.)).text_color(theme.muted_foreground).child(t("No results"))))).vertical_scrollbar(&self.scroll)));
        let focus = self.focus.clone();
        card::render(self, &focus, body, window, cx)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_definition_has_a_line_a_meaning() {
        let lines = super::meanings("important | BrE ɪmˈpɔːtnt | adjective ① (of great significance) 重要的 ▸ an important point 要点");
        assert_eq!(lines.len(), 3, "{lines:?}");
    }

    #[test]
    fn a_word_is_written_as_the_one_before_it() {
        assert_eq!([("big", "Large"), ("big", "LARGE"), ("big", "large"), ("大", "巨")].map(|(w, was)| super::written_as(w, was)), ["Big", "BIG", "big", "大"]);
    }

    use super::{look_up, senses, Sense};

    #[test]
    fn a_page_is_read_by_what_its_spans_are() {
        let page = r#"<!DOCTYPE html><html xmlns:d="x"><body><span class="sg"><span class="se1 x"><span class="posg"><span class="pos"><span class="gp tg_pos">adjective </span></span></span><span class="se2 x"><span class="gp sn"> 1 </span><span class="msThes"><span class="eg"><span class="ex">a quick worker</span></span><span class="synList"><span class="synGroup"><span class="syn t_core">fast<d:def></d:def><span class="gp">, </span></span><span class="syn">swift &amp; sure</span></span><span class="synGroup"><span class="lg"><span class="reg">informal </span></span><span class="syn">fast</span></span></span><span class="antList"><span class="ant">slow<span class="gp">.</span></span></span></span></span></span></span></body></html>"#;
        assert_eq!(senses(page), vec![Sense { kind: "adjective".into(), said: "a quick worker".into(), same: vec!["fast".into(), "swift & sure".into()], opposite: vec!["slow".into()] }]);
    }

    /// The Mac's own, where it has them.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_macs_thesaurus_answers() {
        let found = look_up("Quick", "en-US");
        if let Some(first) = found.first() {
            assert!(first.same.iter().any(|w| w == "fast") && first.kind == "adjective" && !first.said.is_empty(), "{first:?}");
            assert!(found.iter().any(|s| s.opposite.iter().any(|w| w == "slow")), "{found:?}");
        }
        if let Some(first) = look_up("重要", "zh").first() {
            assert_eq!(first.same, ["主要"]);
            assert_eq!(first.opposite, ["一般"]);
        }
        assert!(look_up("schnell", "de").is_empty());
    }
}
