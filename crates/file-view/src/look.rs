//! What a file's page and its code are colored with, the fades at a
//! scroller's ends and the plate of a list's row. The palette and the accent
//! are the product's theme.

use gpui::App;
use gpui_component::theme::Theme;

/// The inks code is written in, one set an appearance: everything that
/// colors code or a terminal takes them from here, by the names the theme
/// file gives them ("@l-blue", "@d-rose"). The light hues are Rosé Pine's
/// (pine, iris, gold, rose, foam, love) with a sage green beside them, each
/// taken darker until it reads at 4.5 to 1 or more on the window's page,
/// the gray for comments a step quieter. The dark ones are GitHub Dark's,
/// the VS Code theme's, as its grounds are (`themes/dark.json` in
/// github/github-vscode-theme, MIT).
pub struct Inks {
    pub blue: u32,
    pub violet: u32,
    pub gold: u32,
    pub rose: u32,
    pub teal: u32,
    pub green: u32,
    pub red: u32,
    pub gray: u32,
    /// Two pale blues, for a string and for a pattern in the dark.
    pub sky: u32,
    pub ice: u32,
}

pub const INKS_LIGHT: Inks = Inks { blue: 0x286983, violet: 0x7A6398, gold: 0x8A6A1E, rose: 0xA3566F, teal: 0x357783, green: 0x4C7B58, red: 0xB0505F, gray: 0x85818F, sky: 0x286983, ice: 0x357783 };
pub const INKS_DARK: Inks = Inks { blue: 0x79B8FF, violet: 0xB392F0, gold: 0xFFAB70, rose: 0xFDAEB7, teal: 0x56D4DD, green: 0x85E89D, red: 0xF97583, gray: 0x6A737D, sky: 0x9ECBFF, ice: 0xDBEDFF };

/// The sheet a file stands on, light and dark: a step off the card it is
/// laid on, so the page is a page: the ground the code editor paints itself,
/// which the product's theme file names (`editor.background`), or these.
const SHEET: (u32, u32) = (0xffffff, 0x24292E);

pub fn sheet_ground(theme: &Theme) -> gpui::Hsla {
    theme.highlight_theme.style.editor_background.unwrap_or_else(|| gpui::rgb(if theme.mode.is_dark() { SHEET.1 } else { SHEET.0 }).into())
}

/// The grounds a window's parts stand on, told apart by a shade: what is round
/// the file (the tabs, the row under them and the foot), what lies between that
/// and the file (Office's tools, the list of pages beside it), and the desk a
/// page lies on. The page itself is the lightest of
/// them by day, and what is written on is what the eye goes to. Each is the
/// product's page with a little of its ink and a breath of its accent in it, so
/// they are of one family in any product, any accent and either appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layers {
    pub chrome: gpui::Hsla,
    pub tools: gpui::Hsla,
    pub desk: gpui::Hsla,
}

pub fn layers(theme: &Theme) -> Layers {
    let dark = theme.mode.is_dark();
    let shade = |ink: f32, accent: f32| {
        // By night what is lower is darker, and the tools stand up from it.
        let ink = if ink < 0. { gpui::black().opacity(-ink) } else { theme.foreground.opacity(ink) };
        theme.background.blend(ink).blend(theme.primary.opacity(accent))
    };
    if dark {
        Layers { chrome: shade(-0.16, 0.035), tools: shade(0.035, 0.015), desk: shade(-0.32, 0.015) }
    } else {
        Layers { chrome: shade(0.012, 0.085), tools: shade(0., 0.012), desk: shade(0.1, 0.) }
    }
}

/// The theme for what stands on the chrome: its quiet ink a step nearer the
/// full one by day, since the ground there is a step darker than the page the
/// ink was chosen on, and words read at 4.5 to 1 on whatever they stand.
pub fn on_chrome(theme: &Theme) -> Theme {
    let mut theme = theme.clone();
    if !theme.mode.is_dark() {
        theme.muted_foreground = crate::widgets::mix(theme.muted_foreground, theme.foreground, 0.22);
    }
    theme
}

/// How tall a scroller's edge fade stands.
pub const FADE_H: f32 = 28.;
/// How far from the end of a scroll its edge's fade is whole.
const FADE_ROOM: f32 = 56.;

/// How strong an edge's fade stands with this much left to scroll past
/// it: none at the end, whole once `FADE_ROOM` is left, so it comes and
/// goes with the scroll and does not snap on at the first pixel.
pub(crate) fn fade_strength(room: f32) -> f32 {
    let t = (room / FADE_ROOM).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A scroller's edge fading into its ground while there is more beyond
/// it, as the note editor's page does: what is cut says so. Set after the scroller
/// in the box it fills, and before its scrollbar, which stays on top. It
/// takes no press and no hover, so a row under it is still a row.
///
/// It reads the handle as it is placed, since a scroller's length is
/// known only once it is laid out: read in `render` it would be a frame
/// late, and missing from the first frame of a long file. `ground` is the
/// color the scroller stands on, whole: a ground that is a wash over
/// another is the two blended.
///
/// The box it comes in is across the scroller at that edge; a caller
/// moves an edge of it where something else stands there (the
/// editor's ruler).
pub fn edge_fade(handle: &gpui::ScrollHandle, ground: gpui::Hsla, top: bool) -> gpui::Div {
    let handle = handle.clone();
    edge_fade_by(move |_| (-handle.offset().y, handle.max_offset().y), ground, top, gpui::px(0.))
}

/// The same on a sheet with corners of its own, which the edge keeps.
pub fn edge_fade_in(handle: &gpui::ScrollHandle, ground: gpui::Hsla, top: bool, sheet: gpui::Corners<gpui::Pixels>) -> gpui::Div {
    let handle = handle.clone();
    let corners = match top {
        true => gpui::Corners { bottom_left: gpui::px(0.), bottom_right: gpui::px(0.), ..sheet },
        false => gpui::Corners { top_left: gpui::px(0.), top_right: gpui::px(0.), ..sheet },
    };
    fade(move |_| (-handle.offset().y, handle.max_offset().y), ground, top, corners)
}

/// The same at the foot of a card, whose corners it keeps.
pub fn foot_fade(handle: &gpui::ScrollHandle, ground: gpui::Hsla, round: gpui::Pixels) -> gpui::Div {
    let handle = handle.clone();
    edge_fade_by(move |_| (-handle.offset().y, handle.max_offset().y), ground, false, round)
}

/// An edge's fade over what keeps its own offset (the conversation's
/// list, the code editor): `room` says how far it is scrolled down and
/// how far it can go.
pub fn edge_fade_by(room: impl Fn(&App) -> (gpui::Pixels, gpui::Pixels) + 'static, ground: gpui::Hsla, top: bool, round: gpui::Pixels) -> gpui::Div {
    fade(room, ground, top, gpui::Corners { bottom_left: round, bottom_right: round, ..Default::default() })
}

fn fade(room: impl Fn(&App) -> (gpui::Pixels, gpui::Pixels) + 'static, ground: gpui::Hsla, top: bool, corners: gpui::Corners<gpui::Pixels>) -> gpui::Div {
    use gpui::{canvas, div, fill, linear_color_stop, linear_gradient, px, ParentElement as _, Styled as _};
    let paint = canvas(
        move |bounds, window, cx| {
            let (at, most) = room(cx);
            // As round as the box it is in, unasked; what the caller says
            // is for a shape gpui does not draw.
            let own = window.round_within(bounds);
            let corners = gpui::Corners {
                top_left: corners.top_left.max(own.top_left),
                top_right: corners.top_right.max(own.top_right),
                bottom_right: corners.bottom_right.max(own.bottom_right),
                bottom_left: corners.bottom_left.max(own.bottom_left),
            };
            (fade_strength(f32::from(if top { at } else { most - at })), corners)
        },
        move |bounds, (strength, corners), window, _| {
            if strength <= 0. {
                return;
            }
            let (from, to) = if top { (ground.opacity(strength), ground.opacity(0.)) } else { (ground.opacity(0.), ground.opacity(strength)) };
            window.paint_quad(fill(bounds, linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.))).corner_radii(corners));
        },
    )
    .size_full();
    let edge = div().absolute().left_0().right_0().h(px(FADE_H));
    if top { edge.top_0() } else { edge.bottom_0() }.child(paint)
}

/// The room between a list row's plate and its edge, at its top and foot.
pub const ROW_BREATH: f32 = 1.5;

/// What lights a row of a list: drawn as the row's first child, under
/// its content, a little in from its top and foot (`ROW_BREATH`) so two
/// lit rows stand apart. The row keeps its whole height for the pointer.
/// Where two chosen rows join into one block, `joined` takes the room
/// and the rounding away at that side. The caller gives it its ground,
/// lit (`bg`) or under the pointer (`group_hover` on the row's group).
pub fn row_plate(radius: f32, joined: (bool, bool)) -> gpui::Div {
    use gpui::{div, px, prelude::FluentBuilder, Styled};
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(if joined.0 { 0. } else { ROW_BREATH }))
        .bottom(px(if joined.1 { 0. } else { ROW_BREATH }))
        .rounded(px(radius))
        .when(joined.0, |d| d.rounded_t(px(0.)))
        .when(joined.1, |d| d.rounded_b(px(0.)))
}

/// The grammars the toolkit does not carry and the app does, each under
/// the name `lang_for_path` gives its files: R, and the languages met most
/// after the toolkit's. Each comes with its own crate's queries, or where
/// the crate has none, the queries in `queries/`: Julia's and MATLAB's from
/// their grammars' repositories, under their MIT licenses; HCL's from
/// Helix, under the MPL 2.0. Every other language is fetched (`grammars.rs`).
/// The largest are left out with the feature `languages`.
pub fn install_languages() {
    use gpui_component::highlighter::{LanguageConfig, LanguageRegistry};
    let add = |name: &str, language: tree_sitter::Language, highlights: &str, injections: &str, locals: &str| {
        LanguageRegistry::singleton().register(name, &LanguageConfig::new(name, language, vec![], highlights, injections, locals));
    };
    add("r", tree_sitter_r::LANGUAGE.into(), tree_sitter_r::HIGHLIGHTS_QUERY, "", tree_sitter_r::LOCALS_QUERY);
    add("dart", tree_sitter_dart::LANGUAGE.into(), tree_sitter_dart::HIGHLIGHTS_QUERY, "", tree_sitter_dart::LOCALS_QUERY);
    add("nix", tree_sitter_nix::LANGUAGE.into(), tree_sitter_nix::HIGHLIGHTS_QUERY, "", "");
    add("dockerfile", tree_sitter_containerfile::LANGUAGE.into(), tree_sitter_containerfile::HIGHLIGHTS_QUERY, "", "");
    add("powershell", tree_sitter_powershell::LANGUAGE.into(), tree_sitter_powershell::HIGHLIGHTS_QUERY, "", "");
    add("xml", tree_sitter_xml::LANGUAGE_XML.into(), tree_sitter_xml::XML_HIGHLIGHT_QUERY, "", "");
    add("ini", tree_sitter_ini::LANGUAGE.into(), tree_sitter_ini::HIGHLIGHTS_QUERY, "", "");
    add("hcl", tree_sitter_hcl::LANGUAGE.into(), include_str!("queries/hcl-highlights.scm"), "", "");
    add("matlab", tree_sitter_matlab::LANGUAGE.into(), include_str!("queries/matlab-highlights.scm"), "", "");
    #[cfg(feature = "languages")]
    {
        add("julia", tree_sitter_julia::LANGUAGE.into(), include_str!("queries/julia-highlights.scm"), "", "");
        add("haskell", tree_sitter_haskell::LANGUAGE.into(), tree_sitter_haskell::HIGHLIGHTS_QUERY, "", tree_sitter_haskell::LOCALS_QUERY);
        add("ocaml", tree_sitter_ocaml::LANGUAGE_OCAML.into(), tree_sitter_ocaml::HIGHLIGHTS_QUERY, "", tree_sitter_ocaml::LOCALS_QUERY);
        add("objc", tree_sitter_objc::LANGUAGE.into(), tree_sitter_objc::HIGHLIGHTS_QUERY, "", tree_sitter_objc::LOCALS_QUERY);
        add("fortran", tree_sitter_fortran::LANGUAGE.into(), tree_sitter_fortran::HIGHLIGHTS_QUERY, "", "");
    }
}

#[cfg(test)]
mod language_tests {
    /// Every language the app carries colors its code: its queries compile
    /// against its grammar, and a line of it comes out in more than one
    /// color. A query that does not compile leaves the file uncolored, and
    /// nothing says so.
    #[test]
    fn every_carried_language_colors_its_code() {
        use gpui_component::highlighter::{LanguageRegistry, SyntaxHighlighter};
        super::install_languages();
        // Every language `install_languages` registers.
        let samples = [
            ("r", "f <- function(x) { x + 1 } # sum"),
            ("julia", "function f(x)\n  return x + 1 # sum\nend"),
            ("haskell", "main :: IO ()\nmain = putStrLn \"hi\" -- greet"),
            ("dart", "void main() { print('hi'); } // greet"),
            ("nix", "{ pkgs ? import <nixpkgs> {} }: pkgs.hello # greet"),
            ("dockerfile", "FROM alpine:3.20\nRUN echo hi # greet"),
            ("ocaml", "let f x = x + 1 (* sum *)"),
            ("powershell", "$x = 1 # one\nWrite-Host \"hi\""),
            ("objc", "@interface A : NSObject\n@end // a"),
            ("xml", "<?xml version=\"1.0\"?>\n<a b=\"c\">d</a>"),
            ("ini", "[main]\n; a note\nkey = value"),
            ("hcl", "resource \"a\" \"b\" {\n  count = 1 # one\n}"),
            ("matlab", "function y = f(x)\n  y = x + 1; % sum\nend"),
            ("fortran", "program p\n  integer :: x = 1 ! one\nend program p"),
        ];
        for (lang, code) in samples {
            let config = LanguageRegistry::singleton().language(lang).unwrap_or_else(|| panic!("{lang} is not registered"));
            let grammar = config.language.clone().unwrap_or_else(|| panic!("{lang} has no grammar"));
            let query = format!("{}{}{}", config.injections, config.locals, config.highlights);
            if let Err(e) = tree_sitter::Query::new(&grammar, &query) {
                panic!("{lang}'s queries do not compile: {e}");
            }
            let mut h = SyntaxHighlighter::new(lang);
            h.update(None, &ropey::Rope::from(code), None);
            let theme = gpui_component::highlighter::HighlightTheme::default_dark();
            let colors: std::collections::HashSet<String> = h.styles(&(0..code.len()), &*theme).into_iter().map(|(_, s)| format!("{:?}", s.color)).collect();
            assert!(colors.len() > 1, "{lang} came out in one color");
        }
    }
}
