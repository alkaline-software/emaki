//! Markdown as the window draws it: a file as it reads, a block of one
//! the rendered editor does not draw, a YAML header's fields. The options
//! are made once, since a set made anew is a new revision and the view
//! reads its text again at each.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::text::{MarkdownExtensions, TextView, TextViewStyle};
use gpui_component::ActiveTheme as _;
use file_core::math::Dialect;

use crate::i18n::t;

/// What of a text is read over plain markdown.
#[derive(Clone, Copy, PartialEq)]
enum Reads {
    /// Nothing but `==words==`.
    Words,
    /// Its formulas too: markdown that is not Quarto's.
    Formulas,
    /// Quarto's syntax (fenced divs, attributes, raw blocks, shortcodes), read
    /// by the vendored `format/quarto.rs`, its math in this dialect. Typst's is
    /// a Typst file's, read as Quarto (`file_core::typst_doc`).
    Quarto(Dialect),
}

/// The options for it, `==words==` on `marked`'s ground, each made once.
fn reads(what: Reads, marked: Option<Hsla>) -> MarkdownExtensions {
    static MADE: std::sync::Mutex<Vec<(Reads, Option<Hsla>, MarkdownExtensions)>> = std::sync::Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, _, e)) = made.iter().find(|(w, m, _)| (*w, *m) == (what, marked)) {
        return e.clone();
    }
    let plain = MarkdownExtensions::default();
    let e = match what {
        Reads::Words => plain,
        Reads::Formulas => plain.math(math_face(Dialect::Tex)),
        Reads::Quarto(dialect) => plain.quarto().math(math_face(dialect)),
    };
    let e = match marked {
        Some(color) => e.marked(color),
        None => e,
    };
    made.push((what, marked, e.clone()));
    e
}

/// A highlight's ground, as the rendered editor has it (`live/layout.rs`).
fn marked(cx: &App) -> Option<Hsla> {
    Some(cx.theme().warning.opacity(if cx.theme().mode.is_dark() { 0.35 } else { 0.4 }))
}

/// How much larger a formula is set than the words around it: New
/// Computer Modern's small letters are shorter than the window's faces'.
pub(crate) const MATH_SCALE: f32 = 1.1;

/// Formulas set by Typst (`file_core::math`), each once, in the face the
/// window carries for them; its two no-break spaces' widths are what the
/// room a formula takes in a line is made of.
fn math_face(dialect: Dialect) -> gpui_component::text::MathFace {
    gpui_component::text::MathFace {
        family: crate::fonts::math_family(),
        glue: file_core::math::glue(),
        set: std::sync::Arc::new(move |src, display| {
            file_core::math::formula(src, dialect, display).map(|f| gpui_component::text::MathPicture {
                svg: f.svg.clone(),
                width: f.width * MATH_SCALE,
                height: f.height * MATH_SCALE,
                baseline: f.baseline * MATH_SCALE,
            })
        }),
    }
}

/// `md_view`, with words found in it painted (`TextFind`): a file as it
/// reads, with its find open; and with where its headings are painted
/// kept, for the outline at the files panel's foot (`HeadingSpots`). It
/// is a notebook's cells, whose math is LaTeX's as Jupyter sets it.
pub fn md_view_find(id: String, text: String, find: Option<gpui_component::text::TextFind>, headings: Option<gpui_component::text::HeadingSpots>, kept: gpui_component::text::KeptViews, code_px: f32, cx: &App) -> impl IntoElement {
    md_view_in(id, text, crate::fonts::inline_mono_family(cx), Some(Dialect::Tex), false, find, headings, Some(kept), None, None, Some(code_px), cx)
}

/// A file's markdown as it reads: with `quarto`, Quarto's syntax read
/// too, its math written as that dialect writes it. Each Quarto or R
/// Markdown chunk folds by itself. It is drawn from `state`, which the
/// file's view keeps, and `kept` holds it for frames it is drawn from a
/// cache in (`panels::FileDoc`).
pub fn md_view_file(state: Entity<gpui_component::text::TextViewState>, text: String, quarto: Option<Dialect>, find: Option<gpui_component::text::TextFind>, headings: Option<gpui_component::text::HeadingSpots>, kept: gpui_component::text::KeptViews, slot: Option<gpui_component::text::EditSlot>, click: Option<std::sync::Arc<gpui_component::text::UnitClickFn>>, code_px: f32, cx: &App) -> impl IntoElement {
    // A file written in as it reads selects in the field, which a press
    // and a drag open (`doc_edit.rs`), not in the drawing.
    let selectable = click.is_none();
    let formulas = quarto.is_none() && crate::pane::has_formula(&text);
    md_view_in(String::new(), text, crate::fonts::inline_mono_family(cx), quarto, false, find, headings, Some(kept), Some(state), None, Some(code_px), cx).when(formulas, |v| v.markdown_extensions(reads(Reads::Formulas, marked(cx)))).selectable(selectable).edit_slot(slot).on_unit_click(click)
}

/// A block of a markdown file written in as it reads that the editor
/// does not draw (`panels/doc_edit.rs`): drawn as the file reads, from
/// `state`, which the file's editor keeps. It selects nothing of its
/// own: the editor's selection takes it whole.
pub fn md_view_piece(state: Entity<gpui_component::text::TextViewState>, text: String, quarto: Option<Dialect>, kept: gpui_component::text::KeptViews, code_px: f32, hits: Option<gpui_component::text::TextHits>, waves: gpui_component::text::TextWaves, cx: &App) -> impl IntoElement {
    md_view_in(String::new(), text, crate::fonts::inline_mono_family(cx), quarto, false, None, None, Some(kept), Some(state), None, Some(code_px), cx).selectable(false).hits(hits).waves(Some(waves))
}

/// A file's YAML header as its fields: `text` is the header written as a
/// table (`files::front_matter_table`), drawn a field a row in the mono
/// face, for the band over the file.
pub fn md_view_fields(state: Entity<gpui_component::text::TextViewState>, text: String, kept: gpui_component::text::KeptViews, cx: &App) -> impl IntoElement {
    md_view_in(String::new(), text, cx.theme().mono_font_family.clone(), None, true, None, None, Some(kept), Some(state), None, None, cx)
}

/// `state`, when the caller keeps the view's state, is drawn from in
/// place of one kept by the view's `id` where it is drawn.
fn md_view_in(id: String, text: String, inline_mono: SharedString, quarto: Option<Dialect>, fields: bool, find: Option<gpui_component::text::TextFind>, headings: Option<gpui_component::text::HeadingSpots>, kept: Option<gpui_component::text::KeptViews>, state: Option<Entity<gpui_component::text::TextViewState>>, ground: Option<Hsla>, code_px: Option<f32>, cx: &App) -> TextView {
    let theme = cx.theme().clone();
    // A text the parser cannot take is shown by the view as it is, in a
    // block of code (the vendored `parse_content`).
    
    let dark = theme.mode.is_dark();
    let code_bg = theme.muted;
    let border = theme.border;
    // `==words==` is marked where a file is drawn; a chat's words and a
    // notebook's are left alone.
    let marked = marked(cx).filter(|_| state.is_some() && !fields);
    match state {
        Some(state) => TextView::new(&state).text(text),
        None => TextView::markdown(SharedString::from(format!("{id}-{}", if dark { "d" } else { "l" })), text),
    }
        .selectable(true)
        // A link to a file of the person's opens in the pane; an address
        // goes to the system (`links::clicked`).
        .on_link_click(|url, ev, window, cx| crate::links::clicked(url, ev, window, cx))
        .find(find)
        .headings(headings)
        .kept(kept)
        .when(quarto.is_some() || marked.is_some(), |v| v.markdown_extensions(reads(quarto.map_or(Reads::Words, Reads::Quarto), marked)))
        .style(
            TextViewStyle {
                // The headings' sizes go from the text's own where the view
                // stands (the vendored `node.rs`): set from a fixed size,
                // they stayed as they were when the text was made larger.
                heading_base_font_size: Pixels::ZERO,
                // The toolkit's sizes, but for the first level: twice
                // the text's was a poster's headline over a reply.
                heading_font_size: Some(std::sync::Arc::new(|level, base| {
                    base * match level {
                        1 => 1.7,
                        2 => 1.5,
                        3 => 1.25,
                        4 => 1.125,
                        _ => 1.,
                    }
                })),
                paragraph_gap: rems(0.6),
                // The window's own code colors, the same the file's
                // editor has (`look::Inks`).
                highlight_theme: theme.highlight_theme.clone(),
                // As the Claude app sets them: strong text at 600, not the
                // font's true Bold; inline code in the mono face. These and
                // the plate are the studio's additions to the vendored toolkit.
                strong_font_weight: Some(FontWeight::SEMIBOLD),
                inline_code_font_family: Some(inline_mono),
                // Inline code as the Claude app draws it, in the accent
                // config asks for: the readable shade of it for the
                // letters, a faint wash of it on a rounded plate behind.
                inline_code: HighlightStyle { color: Some(theme.link), ..Default::default() },
                inline_code_chip: Some((theme.primary.opacity(if dark { 0.16 } else { 0.10 }), theme.primary.opacity(if dark { 0.22 } else { 0.18 }))),
                front_matter: fields,
                // A chunk's head: its language's mark (the set from
                // pingfan.org's styles), and its fold button's labels.
                chunk_words: [t("Fold").into(), t("Unfold").into()],
                chunk_icons: crate::live::langs::ICONS.into(),
                callout_icons: "icons/callout".into(),
                table_ground: Some(ground.unwrap_or(theme.background)),
                ..Default::default()
            }
            .code_block({
                let block = StyleRefinement::default().bg(code_bg).border_1().border_color(border).rounded(px(10.)).px(px(12.)).py(px(10.));
                // A file's blocks of code go by the file's size.
                match code_px {
                    Some(size) => block.text_size(px(size)),
                    None => block,
                }
            })
            // A table keeps its columns wide enough to read, each down to
            // about two lines of its text and never under its longest
            // word, and scrolls sideways past that, fading into the ground
            // at a cut edge (the vendored `render_scroll_table`): fitted
            // to the room, a wide table was cut off at its right and its
            // columns wrapped a word a line.
            .table({
                let mut table = StyleRefinement::default();
                table.overflow.x = Some(Overflow::Scroll);
                table
            }),
        )
        // A block of code is copied whole with the button at its top
        // right, which shows under the pointer (the vendored `node.rs`).
        .code_block_actions(|block, _, _| {
            gpui_component::clipboard::Clipboard::new("copy").value(block.code()).on_copied(|_, window, cx| gpui_base::TextSelection::end(window, cx))
        })
}
