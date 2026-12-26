//! The Draw page: the tools of it as a ribbon has them, the same for Word, Excel and PowerPoint, each with what Office's has. A host's `Ribbon::sets` hands over `sets`, and what its menus are answered with goes through `chose`.

use gpui::{Context, Window};

use super::hand::{clear, open_card, place_seen, take, to_shape, to_text, turn, turn_pad, InkHost, Tool as InHand};
use super::pens::{self, Eraser, Pen, MOST};
use super::stroke::Kind;
use super::{paint, words};
use crate::i18n::{phrase, t};
use crate::menu::Entry;
use crate::ribbon::{call, menu, set, Act, Do, Face, Hue, Ribbon, Set};

/// Which of the three the page is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum For {
    Word,
    Excel,
    PowerPoint,
}

/// The page's name and icon, for `Ribbon::PAGES`. It stands after Insert.
pub const PAGE: (&str, &str) = ("icons/paintbrush.svg", phrase("Draw"));

const PENS: [&str; MOST] = ["ink-pen-1", "ink-pen-2", "ink-pen-3", "ink-pen-4", "ink-pen-5", "ink-pen-6", "ink-pen-7", "ink-pen-8", "ink-pen-9", "ink-pen-10", "ink-pen-11", "ink-pen-12"];
const CARDS: [&str; MOST] = ["ink-look-1", "ink-look-2", "ink-look-3", "ink-look-4", "ink-look-5", "ink-look-6", "ink-look-7", "ink-look-8", "ink-look-9", "ink-look-10", "ink-look-11", "ink-look-12"];

fn pen<V: InkHost, const N: usize>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    take(v, InHand::Pen(N), window, cx);
}

fn look<V: InkHost + Ribbon, const N: usize>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let under = v.anchors().borrow().get(CARDS[N]).copied();
    if let Some(under) = under {
        open_card(v, N, under, window, cx);
    }
}

/// What a press on each pen does, and on the part after it: a tool carries no number, so there is one of these for each.
fn each<V: InkHost + Ribbon>() -> [(Act<V>, Act<V>); MOST] {
    macro_rules! all { ($($n:literal)*) => { [$((pen::<V, $n> as Act<V>, look::<V, $n> as Act<V>)),*] }; }
    all!(0 1 2 3 4 5 6 7 8 9 10 11)
}

/// Words made for a tool, kept for as long as the app runs: each once, however often it is drawn.
fn kept(words: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static ALL: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_default();
    if let Some(has) = all.get(words.as_str()) {
        return has;
    }
    let new: &'static str = Box::leak(words.into_boxed_str());
    all.insert(new);
    new
}

/// The tools of the page. One row: `Ribbon::breaks` has none for it.
pub fn sets<V: InkHost + Ribbon>(v: &V, of: For) -> Vec<Set<V>> {
    let (ink, all) = (v.ink(), pens::pens());
    let (tool, chosen) = (ink.tool(), ink.chosen());
    ink.worded.set(of == For::PowerPoint);
    let mut first = vec![call("ink-draw", "icons/paintbrush.svg", phrase("Draw"), turn::<V>).short(phrase("Draw")).lit(tool.is_some()).live(tool.is_some() || !all.all.is_empty())];
    let mut rows: Vec<Entry> = Eraser::ALL.iter().map(|(e, icon, name)| Entry::Choice { id: format!("ink:eraser:{}", token(*e)).into(), icon, label: t(name).into(), picture: false, chosen: *e == all.eraser }).collect();
    if of == For::PowerPoint {
        rows.extend([Entry::Rule, Entry::choice("ink:clear", "icons/trash.svg", t("Erase All Ink on Slide"))]);
    }
    let rubs = call("ink-eraser", "icons/eraser.svg", phrase("Eraser"), |v: &mut V, window, cx| take(v, InHand::Eraser(pens::pens().eraser), window, cx));
    first.push(rubs.short(phrase("Eraser")).lit(matches!(tool, Some(InHand::Eraser(_)))).kinds("ink-erasers", phrase("Choose the eraser type."), Do::Menu(rows)));
    // Word's page has no lasso: what is drawn there is moved as any picture is.
    if of != For::Word {
        first.push(call("ink-lasso", "icons/lasso.svg", phrase("Lasso Select"), |v: &mut V, window, cx| take(v, InHand::Lasso, window, cx)).short(phrase("Lasso Select")).lit(tool == Some(InHand::Lasso)));
    }
    let mut row: Vec<_> = all
        .all
        .iter()
        .zip(each::<V>())
        .enumerate()
        .map(|(n, (p, (takes, looks)))| {
            let b = p.brush();
            let hue = paint::hue(b.at([40., 0.]), 1.);
            call(PENS[n], Pen::icon(p.kind), kept(p.said()), takes).face(Face::Color(Some(hue))).lit(tool == Some(InHand::Pen(n))).kinds(CARDS[n], phrase("Color & Thickness"), Do::Call(looks))
        })
        .collect();
    let adds = [Kind::Pen, Kind::Pencil, Kind::Highlighter].map(|k| Entry::choice(format!("ink:add:{}", kind(k)), Pen::icon(k), t(Pen::kind_name(k))));
    row.push(menu("ink-add", "icons/plus.svg", phrase("Add Pen"), adds.to_vec()).short(phrase("Add")).live(all.all.len() < MOST));
    let mut out = vec![set(Hue::Plain, first), set(Hue::Put, row)];
    if of == For::PowerPoint {
        let mut turns = Vec::new();
        if words::reads() {
            turns.push(call("ink-text", "icons/ink-text.svg", phrase("Ink to Text"), to_text::<V>).short(phrase("Ink to Text")).live(chosen && !ink.reading()));
        }
        turns.push(call("ink-shape", "icons/ink-shape.svg", phrase("Ink to Shape"), to_shape::<V>).short(phrase("Ink to Shape")).live(chosen));
        out.push(set(Hue::Look, turns));
    }
    if cfg!(target_os = "macos") {
        out.push(set(Hue::Plain, vec![call("ink-trackpad", "icons/trackpad.svg", phrase("Draw with Trackpad"), turn_pad::<V>).short(phrase("Draw with Trackpad")).lit(ink.on_trackpad()).live(ink.on_trackpad() || !all.all.is_empty())]));
    }
    out
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Pen => "pen",
        Kind::Pencil => "pencil",
        Kind::Highlighter => "highlighter",
    }
}

fn token(e: Eraser) -> &'static str {
    match e {
        Eraser::Stroke => "stroke",
        Eraser::Segment => "segment",
        Eraser::Small => "small",
        Eraser::Medium => "medium",
        Eraser::Large => "large",
    }
}

/// A row chosen in one of the page's menus, by its id. False for one that is none of them.
pub fn chose<V: InkHost>(v: &mut V, id: &str, window: &mut Window, cx: &mut Context<V>) -> bool {
    let Some(what) = id.strip_prefix("ink:") else { return false };
    if let Some(e) = what.strip_prefix("eraser:").and_then(|w| Eraser::ALL.iter().find(|e| token(e.0) == w)) {
        if v.ink().tool() == Some(InHand::Eraser(e.0)) {
            return true;
        }
        take(v, InHand::Eraser(e.0), window, cx);
    } else if let Some(k) = what.strip_prefix("add:").and_then(|w| [Kind::Pen, Kind::Pencil, Kind::Highlighter].into_iter().find(|k| kind(*k) == w)) {
        // The new one is in the hand, and its card says what it may be.
        if let Some(at) = pens::change(|p| p.add(k), cx) {
            super::hand::put_down(v, cx);
            take(v, InHand::Pen(at), window, cx);
        }
    } else if what == "clear" {
        if let Some(place) = place_seen(v) {
            clear(v, place, window, cx);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{kept, token, Eraser, CARDS, PAGE, PENS};

    #[test]
    fn the_pages_icon_is_filled_in_and_moves() {
        assert!(icons::moving::turns(PAGE.0), "{}", PAGE.0);
    }

    #[test]
    fn what_is_told_apart_by_name_has_names_of_its_own() {
        let mut all: Vec<&str> = PENS.iter().chain(&CARDS).copied().chain(Eraser::ALL.iter().map(|e| token(e.0))).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(std::ptr::eq(kept("Pen: Black, 0.35 mm".into()), kept("Pen: Black, 0.35 mm".into())), "a name is kept once");
    }
}
