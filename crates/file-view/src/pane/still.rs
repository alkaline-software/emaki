//! The top of a markdown file as the pane draws it, small: for a card or a sheet
//! that stands for it. The same reading, the same rows and the same views as the
//! pane's (`live/editor/still.rs`, `doc.rs`), at another size, so a list, a
//! table, code and a callout are here what they are there. It answers no
//! pointer: what it stands on is pressed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;
use std::rc::Rc;

use file_core::math::Dialect;
use file_core::notes::Width;
use gpui::*;
use gpui_component::text::TextViewState;

use super::doc::{alerted, has_formula, header_whole, look_at, piece_ranges};
use super::things::{lone_lines, wiki_from_the_first, without};
use crate::live;

/// How much of a file is read for it: enough for more than a sheet.
const BYTES: usize = 6000;
const LINES: usize = 90;
/// The size of words at which the rooms round them are their own.
const FULL: f32 = 16.;

/// What of a file stands on its sheet, read off the window's thread.
pub struct Top {
    pub text: String,
    /// Each picture alone on its line: the line, where it leads as written, and
    /// the width asked for it.
    pub pictures: Vec<(usize, String, Option<Width>)>,
    /// The lines that are one thing besides: a file in a frame, a card.
    others: Vec<usize>,
}

/// The top of a file's text: its YAML header and a first heading that is only
/// its `name` again left out.
pub fn top(text: &str, name: &str) -> Top {
    let body = &text[header_whole(text).map_or(0, |r| r.end)..];
    let mut end = body.len().min(BYTES);
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    let mut lines: Vec<&str> = body[..end].split('\n').skip_while(|l| l.trim().is_empty()).map(|l| l.trim_end_matches('\r')).take(LINES).collect();
    if lines.first().and_then(|l| l.strip_prefix('#')).is_some_and(|l| l.trim_start_matches('#').trim() == name.trim() && !name.trim().is_empty()) {
        lines.remove(0);
        let blank = lines.iter().take_while(|l| l.trim().is_empty()).count();
        lines.drain(..blank);
    }
    let text = lines.join("\n");
    let (mut pictures, mut others) = (Vec::new(), Vec::new());
    for l in lone_lines(&text) {
        if l.lone.card.is_none() && l.lone.part.is_none() && !l.lone.src.is_empty() {
            pictures.push((l.line, l.lone.src.clone(), l.lone.width));
        } else {
            others.push(l.line);
        }
    }
    Top { text, pictures, others }
}

/// A picture on it: how tall it is at a width, and what draws it.
pub struct Picture {
    pub tall: Rc<dyn Fn(f32) -> f32>,
    pub draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

/// A file's top, laid out once for each width and look it is drawn at.
pub struct Sheet {
    still: Rc<live::Still>,
    /// The lines the pane draws as views of their own, with their words.
    views: Vec<(usize, usize, String, bool)>,
    /// The lines not shown: files in frames, and pictures nobody draws.
    away: Vec<usize>,
    picture: Option<usize>,
    states: RefCell<HashMap<u64, Entity<TextViewState>>>,
    kept: gpui_component::text::KeptViews,
    asked: std::cell::Cell<bool>,
}

impl Sheet {
    /// Of `top`, with the picture on the line `picture` drawn, and no other.
    pub fn new(top: &Top, picture: Option<usize>) -> Self {
        let lone: std::collections::HashSet<usize> = top.pictures.iter().map(|p| p.0).chain(top.others.iter().copied()).collect();
        let bare = without(&top.text, &lone);
        let line_of = |at: usize| bare.as_bytes()[..at].iter().filter(|b| **b == b'\n').count();
        let views = piece_ranges(&bare, false)
            .into_iter()
            .map(|range: Range<usize>| {
                let words = bare[range.clone()].trim_end_matches('\n');
                let first = line_of(range.start);
                (first, first + words.matches('\n').count(), alerted(words.to_string()), has_formula(words))
            })
            .collect();
        Self {
            still: Rc::new(live::Still::new(&top.text, Some(&wiki_from_the_first()))),
            views,
            away: lone.into_iter().filter(|l| Some(*l) != picture).collect(),
            picture,
            states: Default::default(),
            kept: Default::default(),
            asked: Default::default(),
        }
    }

    /// Drawn with its words at a size on a ground, as wide as it is given and
    /// as tall as it comes to, `most` at the most.
    pub fn draw(&self, size: f32, ground: Hsla, most: f32, picture: Option<Picture>, cx: &mut App) -> impl IntoElement + use<> {
        let mut look = look_at(size, cx);
        // Half points, so code keeps its share of small words.
        look.mono_px = (size * crate::fonts::INLINE_SCALE * 2.).round() / 2.;
        look.k = size / FULL;
        look.colors.ground = ground;
        self.set_formulas(&look, cx);
        let nothing = |line: usize| live::Piece { tall: Some(Rc::new(|_| 0.)), ..live::Piece::new(line, line, 0, Rc::new(|_, _| div().into_any_element())) };
        let mut pieces: Vec<live::Piece> = self.away.iter().map(|l| nothing(*l)).collect();
        if let Some(line) = self.picture {
            pieces.push(match picture {
                Some(p) => live::Piece { tall: Some(p.tall), ..live::Piece::new(line, line, 1, p.draw) },
                None => nothing(line),
            });
        }
        let face = crate::fonts::words_family(cx);
        for (first, last, words, formula) in &self.views {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (words, size.to_bits(), look.colors.dark).hash(&mut h);
            let key = h.finish();
            let state = self.states.borrow_mut().entry(key).or_insert_with(|| cx.new(|cx| TextViewState::markdown(words, cx))).clone();
            let (words, kept, face, formula) = (words.clone(), self.kept.clone(), face.clone(), formula.then_some(Dialect::Tex));
            let draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement> = Rc::new(move |_, cx| {
                use crate::fonts::Faced as _;
                div().w_full().text_size(px(size)).line_height(relative(1.6)).faced(face.clone(), cx).child(crate::prose::md_view_piece(state.clone(), words.clone(), formula, kept.clone(), size * crate::fonts::INLINE_SCALE, None, Default::default(), cx)).into_any_element()
            });
            pieces.push(live::Piece::new(*first, *last, key, draw));
        }
        pieces.sort_by_key(|p| p.first);
        self.still.set_pieces(pieces);
        live::StillElement { still: self.still.clone(), look, most }
    }

    /// The formulas among its words, set off the window's thread the first time
    /// it is drawn.
    fn set_formulas(&self, look: &live::Look, cx: &mut App) {
        if self.asked.replace(true) {
            return;
        }
        let due = self.still.formulas_due(look);
        if due.is_empty() {
            return;
        }
        let work = cx.background_spawn(async move { due.iter().for_each(|src| drop(file_core::math::formula(src, Dialect::Tex, false))) });
        cx.spawn(async move |cx| {
            work.await;
            cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{top, Sheet, BYTES};

    #[test]
    fn a_files_top_begins_at_its_words() {
        let t = top("---\ntags: a\n---\n\n# Home\n\nWords\n\n![[a b.png|300]]\n\n![[other.pdf]]\n", "Home");
        assert!(t.text.starts_with("Words\n"));
        assert_eq!(t.pictures.iter().map(|p| (p.0, p.1.as_str())).collect::<Vec<_>>(), [(2, "a b.png"), (4, "other.pdf")]);
        assert_eq!(top("# Other\n\nx", "Home").text, "# Other\n\nx");
        assert_eq!(top("", "").text, "");
    }

    #[test]
    fn no_text_is_too_long_or_too_odd_to_be_a_sheet() {
        for odd in ["长".repeat(9000), "a\n".repeat(5000), "```r\nx".into(), "| a |\n|---|".into(), "> [!note] x\n> y\n\n$$\nx\n$$\n\n<div>z</div>".into(), "$x$ and `y`".into()] {
            let t = top(&odd, "n");
            assert!(t.text.len() <= BYTES);
            Sheet::new(&t, None);
        }
    }
}
