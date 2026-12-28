//! A text drawn as the editor draws it, and nothing more: laid out by the same
//! `Reader`, painted by the same rows, with no caret, no pointer and no
//! keyboard. A small picture of a note is made with it (`pane/still.rs`), so it
//! and the note can never read as two different things.

use std::collections::HashSet;
use std::sync::Mutex;

use super::super::layout::{Cache, Reader, Rhythm, Row};
use super::super::lines::Doc;
use super::super::markdown::{self, Analysis, SpanKind, Wiki};
use super::*;

pub struct Still {
    doc: Doc,
    analysis: Analysis,
    cache: RefCell<Cache>,
    /// What stands in place of some lines, and the height each was measured at
    /// by its key, with the width.
    pieces: RefCell<Vec<Piece>>,
    tall: RefCell<std::collections::HashMap<u64, (f32, f32)>>,
}

/// The languages whose grammars are ready, and those being made so.
static GRAMMARS: Mutex<(Option<HashSet<String>>, Option<HashSet<String>>)> = Mutex::new((None, None));

/// Whether a language's grammar is ready. One that is not is made so off the
/// window's thread, which takes long enough to be seen, and the windows are
/// drawn again.
fn grammar(lang: &str, cx: &mut App) -> bool {
    let mut held = GRAMMARS.lock().unwrap_or_else(|e| e.into_inner());
    if held.0.get_or_insert_default().contains(lang) {
        return true;
    }
    if !held.1.get_or_insert_default().insert(lang.to_string()) {
        return false;
    }
    let lang = lang.to_string();
    let work = cx.background_spawn({
        let lang = lang.clone();
        async move {
            let _ = std::panic::catch_unwind(|| drop(gpui_component::highlighter::SyntaxHighlighter::new(&lang)));
        }
    });
    cx.spawn(async move |cx| {
        work.await;
        GRAMMARS.lock().unwrap_or_else(|e| e.into_inner()).0.get_or_insert_default().insert(lang);
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    false
}

impl Still {
    pub fn new(text: &str, wiki: Option<&Wiki>) -> Self {
        Self { doc: Doc::from_text(text), analysis: markdown::analyze_among(text, false, wiki), cache: Default::default(), pieces: Default::default(), tall: Default::default() }
    }

    /// The lines of its blocks of raw HTML and the like, which the editor shows
    /// as they are written: first and last.
    pub fn raw(&self) -> Vec<(usize, usize)> {
        self.analysis.code_blocks.iter().filter(|b| b.markup.is_some()).map(|b| (b.first, b.last)).collect()
    }

    /// What is drawn in place of some of its lines, in their order.
    pub fn set_pieces(&self, pieces: Vec<Piece>) {
        self.pieces.replace(pieces);
    }

    /// The formulas among its words that were never set.
    pub fn formulas_due(&self, look: &Look) -> Vec<String> {
        let reader = self.reader(look, &[]);
        let due = self.analysis.spans.iter().filter(|s| s.kind == SpanKind::Math).filter_map(|s| reader.formula_source(s));
        due.filter(|src| file_core::math::known(src, file_core::math::Dialect::Tex, false).is_none()).map(str::to_string).collect()
    }

    fn reader<'a>(&'a self, look: &'a Look, shut: &'a [(usize, usize, f32)]) -> Reader<'a> {
        Reader { doc: &self.doc, analysis: &self.analysis, look, rhythm: Rhythm::of(look), mode: Mode::Reading, sel: None, others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: shut, maths: Some(0), version: 0 }
    }

    /// Laid out at a width: how tall it is.
    fn lay(&self, look: &Look, width: f32, window: &mut Window, cx: &mut App) -> f32 {
        let tall = self.tall.borrow();
        let shut: Vec<(usize, usize, f32)> = self.pieces.borrow().iter().map(|p| (p.first, p.last, p.tall.as_ref().map(|t| t(width)).or_else(|| tall.get(&p.key).filter(|(at, _)| (at - width).abs() < 0.5).map(|(_, h)| *h)).unwrap_or(0.))).collect();
        let waits: Vec<String> = self.analysis.code_blocks.iter().filter(|b| !b.lang.is_empty() && b.markup.is_none()).map(|b| b.lang.clone()).filter(|lang| !grammar(lang, cx)).collect();
        let mut cache = self.cache.borrow_mut();
        if cache.waits != waits {
            cache.waits = waits;
            cache.read = None;
        }
        self.reader(look, &shut).lay_out_note(&mut cache, width, window);
        cache.total
    }
}

/// A still text, as wide as it is given and as tall as it comes to, but no
/// taller than `most`.
pub struct StillElement {
    pub still: Rc<Still>,
    pub look: Look,
    pub most: f32,
}

impl Element for StillElement {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.flex_shrink = 0.;
        let (still, look, most) = (self.still.clone(), self.look.clone(), self.most);
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let width = f32::from(width.unwrap_or(px(200.))).max(40.);
            size(px(width), px(still.lay(&look, width, window, cx).min(most)))
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let still = self.still.clone();
        let width = f32::from(bounds.size.width);
        let mut out = Vec::new();
        let mut changed = false;
        for piece in still.pieces.borrow().iter() {
            let Some(top) = still.cache.borrow().tops.get(piece.first).copied() else { continue };
            // One that is known to take no room is a line that is not shown.
            if top > self.most || piece.tall.as_ref().is_some_and(|t| t(width) <= 0.) {
                continue;
            }
            let mut el = (piece.draw)(window, cx);
            let laid = el.layout_as_root(size(AvailableSpace::Definite(px(width)), AvailableSpace::MinContent), window, cx);
            if piece.tall.is_none() {
                let now = (width, f32::from(laid.height).max(1.));
                changed |= still.tall.borrow_mut().insert(piece.key, now).is_none_or(|was| (was.0 - now.0).abs() > 0.5 || (was.1 - now.1).abs() > 0.5);
            }
            el.prepaint_at(point(bounds.left(), bounds.top() + px(top)), window, cx);
            out.push(el);
        }
        if changed {
            still.cache.borrow_mut().read = None;
            window.request_animation_frame();
        }
        out
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), pieces: &mut Vec<AnyElement>, window: &mut Window, cx: &mut App) {
        let still = &self.still;
        let cache = still.cache.borrow();
        let over = Over { inks: self.look.colors, k: self.look.k, ..Over::default() };
        let (inks, k) = (over.inks, over.k);
        let (ox, oy) = (f32::from(bounds.left()), f32::from(bounds.top()));
        let shut = still.pieces.borrow();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for b in still.analysis.code_blocks.iter().filter(|b| b.markup.is_none() && !shut.iter().any(|p| p.first <= b.first && b.last <= p.last)) {
                let (Some(top), Some(last), Some(last_top), Some(info)) = (cache.tops.get(b.first), cache.entries.get(b.last), cache.tops.get(b.last), still.analysis.lines.get(b.first)) else { continue };
                let inset = still.reader(&self.look, &[]).column_of(info);
                paint_code_plate(Bounds::new(point(px(ox + inset), px(oy + top)), size(bounds.size.width - px(inset), px(last_top + last.height - top))), &inks, k, window);
            }
            let boxes: Vec<cells::TableBox> = still.analysis.tables.iter().filter_map(|t| cells::table_box(t, &cache)).collect();
            for (b, t) in boxes.iter().zip(&still.analysis.tables) {
                let Some(head) = cache.entries.get(t.first) else { continue };
                paint_plate(ox + b.left, oy + b.top, b.right - b.left, b.bottom - b.top, head.height, b.grid.slack() <= 0., &inks, k, window);
            }
            for (line, (entry, top)) in cache.entries.iter().zip(&cache.tops).enumerate() {
                if *top > f32::from(bounds.size.height) {
                    break;
                }
                if entry.height > 0. && !matches!(&*entry.row, Row::Hidden) {
                    paint_row(&entry.row, ox, oy + top, entry.height, bounds.size.width, line, &over, window, cx);
                }
            }
            for b in boxes.iter().filter(|b| b.grid.slack() > 0.) {
                paint_cut(Bounds::new(point(px(ox + b.left), px(oy + b.top)), size(px(b.right - b.left), px(b.bottom - b.top))), false, true, &inks, k, window);
            }
            for piece in pieces {
                piece.paint(window, cx);
            }
        });
    }
}
