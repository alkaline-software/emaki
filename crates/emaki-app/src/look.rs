//! The window's look, as `config.json` asks for it: which appearance to
//! draw (the system's, or light or dark pinned) and which accent color.
//!
//! The palette itself stays in `themes/emaki.json`, one config per
//! appearance. An accent is a substitution over the handful of keys that
//! carry it there (the primary button, the focus ring, links, the active
//! row's border, the drag border, the selection tint), applied to both
//! configs before they are handed to the toolkit, so `Theme::change`
//! keeps re-applying the chosen accent on every appearance switch with
//! nothing to patch afterwards.

use gpui::{App, Window};
use gpui_component::theme::{Theme, ThemeConfig, ThemeMode, ThemeSet};

use crate::i18n::phrase;

/// One accent: its name (drawn through `t`), and the color it paints in each appearance
/// (base, hover, active) plus the link color, which is darker in the light
/// palette and lighter in the dark one so text stays readable.
pub struct Accent {
    pub key: &'static str,
    pub name: &'static str,
    pub light: [&'static str; 3],
    pub dark: [&'static str; 3],
    pub link: [&'static str; 2],
}

/// Seven hues of one lightness and chroma in OKLCH, the first emaki.lol's
/// indigo: 0.52 and 0.13 in the light appearance, 0.74 and 0.105 in the
/// dark, the chroma eased for the hues that are loud at it and amber's
/// light shade a little lighter, where an orange at 0.52 is brown. They
/// go round the wheel in even steps and leave out Claude's red-orange
/// and the other blues (`docs/design.md`, The accents).
pub const ACCENTS: &[Accent] = &[
    Accent { key: "periwinkle", name: phrase("Periwinkle"), light: ["#5061B3", "#4A5BAC", "#4050A0"], dark: ["#94A7ED", "#A0B3FB", "#879AE0"], link: ["#4A5BAC", "#94A7ED"] },
    Accent { key: "orchid", name: phrase("Orchid"), light: ["#845293", "#7E4C8D", "#724181"], dark: ["#C498D2", "#D1A4DF", "#B78BC4"], link: ["#7E4C8D", "#C498D2"] },
    Accent { key: "rose", name: phrase("Rose"), light: ["#9C4A66", "#954360", "#893856"], dark: ["#DA93A9", "#E79FB5", "#CC879C"], link: ["#954360", "#DA93A9"] },
    Accent { key: "amber", name: phrase("Amber"), light: ["#A86003", "#A05B00", "#905203"], dark: ["#DD9B5F", "#EAA76B", "#CF8E52"], link: ["#A05B00", "#DD9B5F"] },
    Accent { key: "moss", name: phrase("Moss"), light: ["#5A723A", "#556C34", "#4A6129"], dark: ["#9CB67C", "#A7C288", "#8FA86F"], link: ["#556C34", "#9CB67C"] },
    Accent { key: "jade", name: phrase("Jade"), light: ["#327860", "#2B725A", "#1E6750"], dark: ["#77BCA1", "#83C8AD", "#6AAE95"], link: ["#2B725A", "#77BCA1"] },
    Accent { key: "teal", name: phrase("Teal"), light: ["#277580", "#1F6F79", "#0E646E"], dark: ["#6FB9C4", "#7BC5D0", "#61ACB7"], link: ["#1F6F79", "#6FB9C4"] },
];

/// What is drawn on an accent: white on the light appearance's shade,
/// the ink on the dark one's, each 5 to 1 or more on every accent.
const ON_LIGHT: &str = "#FFFFFF";
const ON_DARK: &str = "#1F1E1D";

/// The accent by its key. A key from before the seven was a color of
/// its own; the nearest of these stands for it, and the rest (terracotta,
/// graphite, blue) are the first.
pub fn accent(key: &str) -> &'static Accent {
    let key = match key {
        "violet" => "orchid",
        "green" => "jade",
        "brass" => "amber",
        k => k,
    };
    ACCENTS.iter().find(|a| a.key == key).unwrap_or(&ACCENTS[0])
}

/// The accent's base color in the appearance showing, for a swatch.
pub fn accent_hex(key: &str, dark: bool) -> &'static str {
    let a = accent(key);
    if dark { a.dark[0] } else { a.light[0] }
}

/// The accent installed last, for what stands on the window's frame.
static INSTALLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The accent as the frame wears it, base and the ink on it. The frame
/// is graphite beside a light page and lighter than a dark one, so it
/// takes the dark appearance's shade in both, as emaki.lol's navbar does:
/// the light one is 2 to 1 on graphite.
pub fn on_frame() -> (&'static str, &'static str) {
    let a = &ACCENTS[INSTALLED.load(std::sync::atomic::Ordering::Relaxed).min(ACCENTS.len() - 1)];
    (a.dark[0], ON_DARK)
}

/// The files panel's ground, which the structure at its foot shares:
/// the deepest of the three columns beside the sidebar, in both
/// appearances, as VS Code's explorer is darker than its editor. The
/// file's pane is a step lighter (`file_ground`) and the conversation's
/// page a step lighter again, in even steps.
pub fn files_ground(theme: &Theme) -> gpui::Hsla {
    let hex = if theme.mode.is_dark() { 0x171615 } else { 0xf1f0ed };
    gpui::rgb(hex).into()
}

/// The file's pane's ground: between the files panel's and the page the
/// conversation stands on, so the file reads as a sheet of its own beside
/// the conversation with no line needed between them.
pub fn file_ground(theme: &Theme) -> gpui::Hsla {
    gpui::rgb(if theme.mode.is_dark() { FILE_GROUND.1 } else { FILE_GROUND.0 }).into()
}

/// The file's pane's ground, light and dark. The theme file names it
/// too ("@l-file", "@d-file") as the ground of the code editor, which
/// paints its margin of line numbers itself: with the page's ground
/// there, the margin stood out of the pane as a lighter strip.
const FILE_GROUND: (u32, u32) = (0xf7f6f3, 0x1b1a19);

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
/// it, as Onyx's page does: what is cut says so. Set after the scroller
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
/// moves an edge of it where something else stands there (the tree's
/// held folders, the editor's ruler).
pub fn edge_fade(handle: &gpui::ScrollHandle, ground: gpui::Hsla, top: bool) -> gpui::Div {
    let handle = handle.clone();
    edge_fade_by(move |_| (-handle.offset().y, handle.max_offset().y), ground, top)
}

/// An edge's fade over what keeps its own offset (the conversation's
/// list, the code editor): `room` says how far it is scrolled down and
/// how far it can go.
pub fn edge_fade_by(room: impl Fn(&App) -> (gpui::Pixels, gpui::Pixels) + 'static, ground: gpui::Hsla, top: bool) -> gpui::Div {
    use gpui::{canvas, div, fill, linear_color_stop, linear_gradient, px, ParentElement as _, Styled as _};
    let paint = canvas(
        move |_, _, cx| {
            let (at, most) = room(cx);
            fade_strength(f32::from(if top { at } else { most - at }))
        },
        move |bounds, strength, window, _| {
            if strength <= 0. {
                return;
            }
            let (from, to) = if top { (ground.opacity(strength), ground.opacity(0.)) } else { (ground.opacity(0.), ground.opacity(strength)) };
            window.paint_quad(fill(bounds, linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.))));
        },
    )
    .size_full();
    let edge = div().absolute().left_0().right_0().h(px(FADE_H));
    if top { edge.top_0() } else { edge.bottom_0() }.child(paint)
}

/// `edge_fade` at a side of what scrolls across (the file panel's
/// columns): the ground over what is cut there,
/// as strong as there is more to see that way.
pub fn side_fade(handle: &gpui::ScrollHandle, ground: gpui::Hsla, left: bool) -> gpui::Div {
    use gpui::{canvas, div, fill, linear_color_stop, linear_gradient, px, ParentElement as _, Styled as _};
    let handle = handle.clone();
    let paint = canvas(
        move |_, _, _| {
            let (at, most) = (-handle.offset().x, handle.max_offset().x);
            fade_strength(f32::from(if left { at } else { most - at }))
        },
        move |bounds, strength, window, _| {
            if strength <= 0. {
                return;
            }
            let (from, to) = if left { (ground.opacity(strength), ground.opacity(0.)) } else { (ground.opacity(0.), ground.opacity(strength)) };
            window.paint_quad(fill(bounds, linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))));
        },
    )
    .size_full();
    let edge = div().absolute().top_0().bottom_0().w(px(FADE_H));
    if left { edge.left_0() } else { edge.right_0() }.child(paint)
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

/// The colors of the agents' own marks, their makers': Claude's
/// terracotta, Codex's green and Google's blue for the Antigravity CLI,
/// whatever accent the window wears. Not accents: no window wears them.
pub fn agent_hex(agent: emaki_core::model::AgentId, dark: bool) -> &'static str {
    match agent {
        emaki_core::model::AgentId::ClaudeCode => "#D97757",
        emaki_core::model::AgentId::Codex => {
            if dark {
                "#79B487"
            } else {
                "#5F9E6E"
            }
        }
        // Google's blue, in its own shades for a light and a dark page.
        emaki_core::model::AgentId::Antigravity => {
            if dark {
                "#8AB4F8"
            } else {
                "#1A73E8"
            }
        }
        // The yellow of Pi's mark, which has a red near Claude's and a
        // blue near Google's, darker on a light page.
        emaki_core::model::AgentId::Pi(emaki_core::harness::Harness::PI) => {
            if dark {
                "#F1BE58"
            } else {
                "#A9770F"
            }
        }
        // A harness of the person's: the accent they gave it.
        emaki_core::model::AgentId::Pi(h) => h.read(|e| accent_hex(&e.accent, dark)),
    }
}

/// The inks code is written in, one set an appearance: every place that
/// colors code or a terminal takes them from here. The editor in the
/// file's pane and a conversation's code blocks name them in
/// `themes/emaki.json` ("@l-blue", "@d-rose"), and the terminals' named
/// colors are these same ones (`term_panel::scheme`).
///
/// The hues are Rosé Pine's (pine, iris, gold, rose, foam, love), with a
/// sage green beside them for a terminal's "added", each taken darker or
/// lighter until it reads on the window's own grounds: 4.5 to 1 or more
/// against the page, and the gray, for comments, a step quieter.
pub struct Inks {
    pub blue: u32,
    pub violet: u32,
    pub gold: u32,
    pub rose: u32,
    pub teal: u32,
    pub green: u32,
    pub red: u32,
    pub gray: u32,
}

pub const INKS_LIGHT: Inks = Inks { blue: 0x286983, violet: 0x7A6398, gold: 0x8A6A1E, rose: 0xA3566F, teal: 0x357783, green: 0x4C7B58, red: 0xB0505F, gray: 0x85818F };
pub const INKS_DARK: Inks = Inks { blue: 0x7FB4D0, violet: 0xC4A7E7, gold: 0xE9C083, rose: 0xE8B0AE, teal: 0x9CCFD8, green: 0xA3CCA4, red: 0xEB8FA6, gray: 0x8F8BA0 };

/// The theme file with each ink's name replaced by its color, and the
/// file's pane's ground by its own.
fn inked(json: &str) -> String {
    let mut out = json.replace("\"@l-file\"", &format!("\"#{:06X}\"", FILE_GROUND.0)).replace("\"@d-file\"", &format!("\"#{:06X}\"", FILE_GROUND.1));
    for (p, inks) in [("l", &INKS_LIGHT), ("d", &INKS_DARK)] {
        for (name, c) in [("blue", inks.blue), ("violet", inks.violet), ("gold", inks.gold), ("rose", inks.rose), ("teal", inks.teal), ("green", inks.green), ("red", inks.red), ("gray", inks.gray)] {
            out = out.replace(&format!("\"@{p}-{name}\""), &format!("\"#{c:06X}\""));
        }
    }
    out
}

fn paint(cfg: &mut ThemeConfig, a: &Accent) {
    let dark = cfg.mode.is_dark();
    let [base, hover, active] = if dark { a.dark } else { a.light };
    let link = if dark { a.link[1] } else { a.link[0] };
    let on = if dark { ON_DARK } else { ON_LIGHT };
    let c = &mut cfg.colors;
    c.primary = Some(base.into());
    c.primary_foreground = Some(on.into());
    c.sidebar_primary_foreground = Some(on.into());
    c.primary_hover = Some(hover.into());
    c.primary_active = Some(active.into());
    c.ring = Some(base.into());
    c.link = Some(link.into());
    c.link_hover = Some(active.into());
    c.link_active = Some(active.into());
    c.sidebar_primary = Some(base.into());
    c.list_active_border = Some(base.into());
    c.drag_border = Some(base.into());
    c.progress_bar = Some(base.into());
    c.slider_bar = Some(base.into());
    c.drop_target = Some(format!("{base}33").into());
    c.selection = Some(format!("{base}{}", if dark { "66" } else { "59" }).into());
}

/// Hand the toolkit both palettes with `accent_key` painted in and
/// `mono` (the choice `fonts::term_family` reads) as every monospace
/// face. Called at start and again whenever either changes; `apply` then
/// draws it.
pub fn install(accent_key: &str, mono: &str, cx: &mut App) {
    let set: ThemeSet = match serde_json::from_str(&inked(include_str!("../themes/emaki.json"))) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("emaki: theme file is invalid, using the default look: {e}");
            return;
        }
    };
    let a = accent(accent_key);
    INSTALLED.store(ACCENTS.iter().position(|x| std::ptr::eq(x, a)).unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    let code = crate::fonts::term_family(mono, cx);
    crate::fonts::cut_mono(&code, cx);
    let theme = Theme::global_mut(cx);
    for mut cfg in set.themes {
        paint(&mut cfg, a);
        // The face for code goes into the config, so `Theme::change` keeps
        // it through every appearance switch, as it does the accent.
        cfg.mono_font_family = Some(code.clone());
        let cfg = std::rc::Rc::new(cfg);
        if cfg.mode.is_dark() {
            theme.dark_theme = cfg;
        } else {
            theme.light_theme = cfg;
        }
    }
}

/// Draw the appearance `config.json` asks for: the system's when
/// `appearance` is `system`, otherwise the one named. Called at start, on
/// every system appearance change, and from the settings panel.
pub fn apply(appearance: &str, window: Option<&mut Window>, cx: &mut App) {
    match appearance {
        "light" => Theme::change(ThemeMode::Light, window, cx),
        "dark" => Theme::change(ThemeMode::Dark, window, cx),
        _ => Theme::sync_system_appearance(window, cx),
    }
    // The toolkit draws again only the window it is handed; the main
    // window and the settings window both wear the palette.
    cx.refresh_windows();
}

/// The grammars the toolkit does not carry. R is one: its own crate has
/// the grammar and the queries, and the toolkit's registry takes them
/// under the name `lang_for_path` gives an `.R` file.
pub fn install_languages() {
    use gpui_component::highlighter::{LanguageConfig, LanguageRegistry};
    LanguageRegistry::singleton().register("r", &LanguageConfig::new("r", tree_sitter_r::LANGUAGE.into(), vec![], tree_sitter_r::HIGHLIGHTS_QUERY, "", tree_sitter_r::LOCALS_QUERY));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_fade_grows_with_the_room_left() {
        assert_eq!(fade_strength(0.), 0.);
        assert_eq!(fade_strength(-40.), 0.);
        assert_eq!(fade_strength(FADE_ROOM), 1.);
        assert_eq!(fade_strength(FADE_ROOM * 4.), 1.);
        let steps: Vec<f32> = (0..=56).map(|r| fade_strength(r as f32 * FADE_ROOM / 56.)).collect();
        assert!(steps.windows(2).all(|w| w[1] > w[0]), "it rises at every step");
        assert!(steps.windows(2).all(|w| w[1] - w[0] < 0.05), "no step is a jump");
    }
}
