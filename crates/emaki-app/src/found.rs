//! What the find bar lights in a conversation (`docs/conversation.md`, Find): the texts each item shows, in the order the page has them, and the matches as they are painted.
//!
//! The words are read here as `transcript.rs` draws them, each text under the name its view goes by, so a match counted off the page is the one the view paints under the same number. A tool's body takes its texts from here (`tool_texts`), and so cannot show one that is not looked through.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use emaki_core::find::{Doc, Hit, Part, Reads};
use emaki_core::model::{questions_of, CallStatus, Item, NoticeVariant, Round, Source, ToolCall, ToolKind};
use emaki_core::render_md::{clip, command_text, lang_for_path, naive_diff, pretty_args, render_patch};
use gpui::{canvas, div, px, AnyElement, Bounds, HighlightStyle, IntoElement as _, ParentElement as _, Pixels, SharedString, Styled as _, StyledText};
use gpui_component::text::{find_folded, rendered_runs, TextFind, FOUND, FOUND_HERE};

use crate::transcript::{plan_of, CHAT_MARKDOWN, MAX_BODY, MAX_SUB_PROMPT, MAX_TASK_PROMPT};

/// Letters to a line of the conversation's column, about.
const LINE: f32 = 80.;

/// A text of a tool call's opened card, in a block of its own.
pub(crate) struct ToolText {
    pub name: &'static str,
    pub text: String,
    pub lang: &'static str,
}

/// The blocks of an opened call, one under another. The words between them ("stderr", "no output") are the card's.
pub(crate) fn tool_texts(call: &ToolCall) -> Vec<ToolText> {
    let data = &call.input;
    let of = |name: &'static str, text: String, lang: &'static str| (!text.trim().is_empty()).then_some(ToolText { name, text, lang });
    let path = data.get("file_path").and_then(|v| v.as_str()).unwrap_or("");
    let said = |key: &str| data.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let result = || call.result_text.clone();
    match call.tool_kind {
        ToolKind::Read if call.result_images > 0 => Vec::new(),
        ToolKind::Read => of("res", result(), lang_for_path(path)).into_iter().collect(),
        ToolKind::Bash => {
            let out = if call.stdout.trim().is_empty() { result() } else { call.stdout.clone() };
            [of("cmd", command_text(data), "bash"), of("out", out, "text"), of("err", call.stderr.clone(), "text")].into_iter().flatten().collect()
        }
        ToolKind::Edit => {
            let mut diff = render_patch(&call.patch, 12);
            if diff.is_empty() {
                diff = if call.old_string.is_empty() && call.new_string.is_empty() { said("patch") } else { naive_diff(&call.old_string, &call.new_string, 80) };
            }
            let failed = (call.status == CallStatus::Error).then(|| of("res", result(), "text")).flatten();
            [of("diff", diff, "diff"), failed].into_iter().flatten().collect()
        }
        ToolKind::Write => of("w", said("content"), lang_for_path(path)).into_iter().collect(),
        ToolKind::Task if call.subagent.is_empty() => of("res", result(), "text").into_iter().collect(),
        ToolKind::Task => Vec::new(),
        _ => [of("args", pretty_args(data, 3000), "json"), of("res", result(), "text")].into_iter().flatten().collect(),
    }
}

/// A shell command's output under its bubble.
pub(crate) fn is_shell(call: &ToolCall) -> bool {
    call.id.starts_with("shell-")
}

/// How the find bar reads a conversation.
#[derive(Clone, Copy)]
pub(crate) struct Shown {
    /// The lines in plain words can be opened on a call.
    pub explains: bool,
}

fn folded(text: &str) -> String {
    find_folded(text)
}

/// The words a markdown view draws of this, a line between its runs.
fn markdown(name: impl Into<String>, md: &str) -> Part {
    // Nothing in it that markdown reads: what is written is what is drawn.
    let words = rendered_runs(md, &CHAT_MARKDOWN).iter().map(|run| folded(run)).collect::<Vec<_>>().join("\n");
    Part { name: name.into(), words }
}

fn plain(name: impl Into<String>, text: &str) -> Part {
    Part { name: name.into(), words: folded(text) }
}

fn lines(text: &str) -> f32 {
    text.lines().map(|l| (l.len() as f32 / LINE).ceil().max(0.6)).sum()
}

/// A subagent's round's parts, named by which round it is: `render_subround`.
fn subround(k: usize, sub: &Round, parts: &mut Vec<Part>, hidden: &mut String) {
    if !sub.prompt.is_empty() {
        let (snippet, cut) = clip(&sub.prompt, MAX_SUB_PROMPT);
        parts.push(markdown(format!("sp|-{k}"), &snippet));
        if cut > 0 {
            hide(hidden, &sub.prompt);
        }
    }
    for (m, item) in sub.items.iter().enumerate() {
        match item {
            Item::Text { md, .. } => parts.push(markdown(format!("st|-{k}-{m}"), md)),
            Item::Tool(c) => {
                parts.push(plain(format!("ss|-{k}-{m}"), &c.subject));
                hide(hidden, &c.result_text);
                hide(hidden, &c.stdout);
                for deeper in &c.subagent {
                    subround(0, deeper, &mut Vec::new(), hidden);
                    for it in &deeper.items {
                        if let Item::Text { md, .. } = it {
                            hide(hidden, md);
                        }
                    }
                }
            }
            Item::Thinking { md, .. } => hide(hidden, md),
            Item::Notice { text, .. } => hide(hidden, text),
        }
    }
}

fn hide(hidden: &mut String, text: &str) {
    if !text.trim().is_empty() {
        hidden.push_str(&folded(text));
        hidden.push('\n');
    }
}

impl Reads for Shown {
    fn fold(&self, query: &str) -> String {
        folded(query)
    }

    fn read(&self, round: &Round, item: Option<usize>) -> Doc {
        let shell = round.source == Source::Shell;
        let Some(jx) = item else {
            if round.prompt.trim().is_empty() {
                return Doc { lines: 2., ..Default::default() };
            }
            let part = if shell { plain("sh", &format!("!{}", round.prompt)) } else { markdown("p", &round.prompt) };
            return Doc { parts: vec![part], hidden: String::new(), lines: 3. + lines(&round.prompt) };
        };
        let mut doc = Doc::default();
        match &round.items[jx] {
            Item::Text { md, .. } => {
                doc.lines = 1. + lines(md);
                doc.parts.push(markdown("t", md));
            }
            Item::Thinking { md, .. } => {
                doc.lines = 1.;
                doc.parts.push(markdown("tk", md));
            }
            Item::Notice { text, variant, .. } => {
                doc.lines = 1.5;
                doc.parts.push(plain("n", if *variant == NoticeVariant::Compact { crate::i18n::t(text) } else { text }));
            }
            Item::Tool(call) if is_shell(call) && shell => {
                doc.lines = 1. + lines(&call.stdout).min(20.);
                for (name, text) in [("shell-out", call.stdout.trim_end()), ("shell-err", call.stderr.trim_end())] {
                    if !text.is_empty() {
                        doc.parts.push(plain(name, text.trim_end_matches('\n')));
                    }
                }
            }
            Item::Tool(call) if call.tool_kind == ToolKind::Ask => {
                // One text a line of the card, as `render_question_call` has them.
                let texts = question_texts(call);
                doc.lines = 3. + texts.len() as f32;
                doc.parts = texts.iter().enumerate().map(|(k, text)| plain(format!("q|-{k}"), text)).collect();
            }
            Item::Tool(call) => {
                if let Some(plan) = plan_of(call) {
                    doc.lines = 4. + lines(plan);
                    doc.parts.push(markdown("plan", plan));
                    return doc;
                }
                doc.lines = 2.;
                doc.parts.push(plain("h", &call.subject));
                if self.explains && !call.explanation.is_empty() {
                    doc.parts.push(markdown("ex", &call.explanation));
                }
                if call.tool_kind == ToolKind::Task {
                    if let Some(asked) = call.input.get("prompt").or(call.input.get("description")).and_then(|v| v.as_str()) {
                        let (snippet, cut) = clip(asked, MAX_TASK_PROMPT);
                        doc.parts.push(markdown("tp", &snippet));
                        if cut > 0 {
                            hide(&mut doc.hidden, asked);
                        }
                    }
                }
                // The whole of a text the card cuts short: a match past the
                // cut has the card show it all (`Detail::whole_bodies`).
                doc.parts.extend(tool_texts(call).iter().map(|t| plain(t.name, t.text.trim_end_matches('\n'))));
                if !matches!(call.tool_kind, ToolKind::Read | ToolKind::Bash | ToolKind::Edit | ToolKind::Write | ToolKind::Task) {
                    let whole = serde_json::to_string_pretty(&call.input).unwrap_or_default();
                    if whole.chars().count() > 3000 {
                        hide(&mut doc.hidden, &whole);
                    }
                }
                for (k, sub) in call.subagent.iter().enumerate() {
                    subround(k, sub, &mut doc.parts, &mut doc.hidden);
                }
            }
        }
        doc
    }
}

/// The lines of a question's card, in the order they stand.
pub(crate) fn question_texts(call: &ToolCall) -> Vec<String> {
    let mut out = Vec::new();
    for q in questions_of(&call.input) {
        out.push(q.question.clone());
        for (label, detail) in &q.options {
            out.push(label.clone());
            out.push(detail.clone());
        }
        out.push(typed_answer(call, &q).unwrap_or_default());
    }
    out
}

/// What was typed in answer to a question in place of its choices.
pub(crate) fn typed_answer(call: &ToolCall, q: &emaki_core::model::Question) -> Option<String> {
    let answer = call.answers.iter().find(|(k, _)| *k == q.question).map(|(_, a)| a.clone()).filter(|a| !a.is_empty())?;
    let chose = |label: &str| answer == label || (q.multi && answer.contains(label));
    (!q.options.iter().any(|(l, _)| chose(l))).then(|| format!("↳ {answer}"))
}

/// The id the view of a part goes by: its name, whose it is, and what stands after a bar in the name.
pub(crate) fn view_id(name: &str, ix: usize, jx: Option<usize>) -> String {
    let (head, tail) = name.split_once('|').unwrap_or((name, ""));
    match jx.filter(|_| !head.starts_with("shell-")) {
        Some(jx) => format!("{head}-{ix}-{jx}{tail}"),
        None => format!("{head}-{ix}{tail}"),
    }
}

/// Where a match past a tool text's cut is asked for: `at` letters into the folded words of a text that shows `MAX_BODY` letters.
pub(crate) fn past_the_cut(words: &str, at: usize) -> bool {
    words.get(..at).is_none_or(|before| before.chars().count() + 200 > MAX_BODY) && words.chars().count() > MAX_BODY
}

#[derive(Default)]
struct Inner {
    /// Folded nowhere: as it was typed, less the room around it.
    query: RefCell<String>,
    /// The match stood on: its view's id and its number there, or the item's own (`ix`, `jx`) where no view has the words.
    here: RefCell<Here>,
    /// The views drawn in this frame, and those of the last.
    now: RefCell<HashMap<String, TextFind>>,
    last: RefCell<HashMap<String, TextFind>>,
    /// Where the matches of words drawn by no text view were painted, by the id of the words, in this frame; and the one stood on.
    plain: RefCell<HashMap<String, Vec<(usize, Bounds<Pixels>, bool)>>>,
    at: Cell<Option<Bounds<Pixels>>>,
}

#[derive(Default, Clone, PartialEq)]
pub(crate) enum Here {
    #[default]
    Nowhere,
    Text(String, usize),
    Item(usize, Option<usize>),
}

/// The words being found, as the conversation's views are handed them.
#[derive(Clone, Default)]
pub(crate) struct Finds(Rc<Inner>);

impl Finds {
    /// No words, or the ones to light.
    pub fn look_for(&self, query: &str) {
        *self.0.query.borrow_mut() = query.trim().to_string();
    }

    pub fn stand_on(&self, here: Here) {
        if *self.0.here.borrow() != here {
            self.0.at.set(None);
            *self.0.here.borrow_mut() = here;
        }
    }

    pub fn on(&self) -> bool {
        !self.0.query.borrow().is_empty()
    }

    /// The list is drawn afresh: its views are those handed out from here on.
    pub fn begin(&self) {
        let now = std::mem::take(&mut *self.0.now.borrow_mut());
        *self.0.last.borrow_mut() = now;
        self.0.plain.borrow_mut().clear();
    }

    /// What the view of this id is to light.
    pub fn of(&self, id: &str) -> Option<TextFind> {
        if !self.on() {
            return None;
        }
        let mut now = self.0.now.borrow_mut();
        let find = now.entry(id.to_string()).or_insert_with(|| self.0.last.borrow_mut().remove(id).unwrap_or_default());
        find.set_query(&self.0.query.borrow(), false);
        find.stand_on(match &*self.0.here.borrow() {
            Here::Text(at, nth) if at == id => Some(*nth),
            _ => None,
        });
        Some(find.clone())
    }

    /// Where the match stood on was painted last.
    pub fn here_at(&self) -> Option<Bounds<Pixels>> {
        match &*self.0.here.borrow() {
            Here::Nowhere => None,
            Here::Item(..) => self.0.at.get(),
            Here::Text(id, nth) => self.0.at.get().or_else(|| {
                let now = self.0.now.borrow();
                let find = now.get(id)?;
                // A text that has fewer than were counted in it (a picture
                // among its words broke one in two) is gone to at its last.
                find.current_bounds().or_else(|| find.spots().last().filter(|(ix, ..)| find.painted() && ix < nth).map(|(_, at, _)| *at))
            }),
        }
    }

    /// Every match in sight as last painted: its view, its number, its place.
    pub fn in_sight(&self) -> Vec<(String, usize, Bounds<Pixels>)> {
        let of = |id: &String, spots: Vec<(usize, Bounds<Pixels>, bool)>| spots.into_iter().filter(|(.., seen)| *seen).map(|(nth, at, _)| (id.clone(), nth, at)).collect::<Vec<_>>();
        let views: Vec<_> = self.0.now.borrow().iter().flat_map(|(id, find)| of(id, find.spots())).collect();
        views.into_iter().chain(self.0.plain.borrow().iter().flat_map(|(id, spots)| of(id, spots.clone())).collect::<Vec<_>>()).collect()
    }

    /// Over an item gone to whole: where it stands.
    pub fn item_mark(&self, ix: usize, jx: Option<usize>) -> Option<AnyElement> {
        (*self.0.here.borrow() == Here::Item(ix, jx)).then(|| {
            let this = self.clone();
            canvas(move |b, _, _| this.0.at.set(Some(Bounds::new(b.origin, gpui::size(b.size.width, px(20.))))), |_, _, _, _| {}).absolute().top_0().left_0().size_full().into_any_element()
        })
    }

    /// Whether the match stood on is in the text of this id.
    pub fn is_here(&self, id: &str) -> bool {
        matches!(&*self.0.here.borrow(), Here::Text(at, _) if at == id)
    }

    /// Words the page draws as they are, with no markdown view: lit where they match, none where nothing does.
    pub fn lit(&self, id: &str, text: &str) -> Option<AnyElement> {
        if !self.on() {
            return None;
        }
        let query = find_folded(&self.0.query.borrow());
        let fold = find_folded(text);
        // The ranges of a text whose letters change length are its own only
        // where none does.
        if fold.len() != text.len() || !fold.contains(&query) {
            return None;
        }
        let here = match &*self.0.here.borrow() {
            Here::Text(at, nth) if at == id => Some(*nth),
            _ => None,
        };
        let ranges: Vec<_> = fold.match_indices(&query).map(|(at, _)| at..at + query.len()).filter(|r| text.is_char_boundary(r.start) && text.is_char_boundary(r.end)).collect();
        let marks: Vec<_> = ranges.iter().enumerate().map(|(nth, r)| (r.clone(), HighlightStyle { background_color: Some(gpui::rgba(if here == Some(nth) { FOUND_HERE } else { FOUND }).into()), ..Default::default() })).collect();
        let words = StyledText::new(SharedString::from(text.to_string())).with_highlights(marks);
        let layout = words.layout().clone();
        let (this, id) = (self.clone(), id.to_string());
        Some(
            div()
                .relative()
                .min_w_0()
                .child(words)
                .child(
                    canvas(
                        move |b, window, _| {
                            let mut spots = Vec::new();
                            for (nth, r) in ranges.iter().enumerate() {
                                let Some(start) = layout.position_for_index(r.start) else { continue };
                                let at = Bounds::new(start, gpui::size(px(24.).min(b.size.width), layout.line_height()));
                                spots.push((nth, at, window.content_mask().bounds.intersects(&at)));
                                if here == Some(nth) {
                                    this.0.at.set(Some(at));
                                }
                            }
                            this.0.plain.borrow_mut().insert(id.clone(), spots);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .into_any_element(),
        )
    }
}

/// The view and number a match is painted under, given its part's name.
pub(crate) fn here_of(hit: &Hit, part: Option<&Part>) -> Here {
    match part {
        Some(p) => Here::Text(view_id(&p.name, hit.round, hit.item), hit.nth),
        None => Here::Item(hit.round, hit.item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(md: &str) -> String {
        markdown("t", md).words
    }

    /// What is looked through is what is read: no marks of markdown's, a link's words and not its address, a table cell by cell, code as it stands.
    #[test]
    fn a_text_is_looked_through_as_it_reads() {
        assert_eq!(words("A **Ze**bra and `cargo test` now"), "a zebra and cargo test now");
        assert_eq!(words("See [the Docs](https://zebra.example)"), "see the docs");
        assert_eq!(words("| A | B |\n|---|---|\n| one | **two** |"), "a\nb\none\ntwo");
        assert_eq!(words("- first\n- second\n\n```rust\nfn Main() {}\n```"), "first\nsecond\nfn main() {}");
        assert_eq!(words("line one\nline two"), "line one\nline two");
    }

    #[test]
    fn a_view_goes_by_whose_part_it_is() {
        assert_eq!(view_id("t", 3, Some(4)), "t-3-4");
        assert_eq!(view_id("st|-1-2", 3, Some(4)), "st-3-4-1-2");
        assert_eq!(view_id("p", 3, None), "p-3");
        assert_eq!(view_id("shell-out", 3, Some(0)), "shell-out-3");
    }

    #[test]
    fn a_match_past_the_cut_is_told() {
        let long = "x".repeat(MAX_BODY * 2);
        assert!(!past_the_cut(&long, 10));
        assert!(past_the_cut(&long, MAX_BODY + 1));
        assert!(!past_the_cut("short", 3));
    }
}
