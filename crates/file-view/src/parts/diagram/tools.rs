//! The page of tools of a diagram, as Office's SmartArt Design page has
//! them: what is added and moved, how it is set out, its colors and its
//! style, and what is made of it. The page is data, for any host's rows.

use gpui::*;
use serde_json::{json, Value};

use super::card::Of;
use super::{Add, Diagram, DiagramCard, TextPane};
use crate::i18n::{phrase, t};
use crate::menu::Entry;
use crate::parts::Theme;
use crate::ribbon::{call, does, menu, named, row, set, Hue, Ribbon, Set};

/// What of the diagram chosen its tools show: made by the host from
/// `Diagram` and `TextPane::here` as either changes, since a page of tools is
/// made with no window at hand.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Now {
    pub items: usize,
    /// The level of the item the tools are for, and whether one is before it to go under.
    pub level: u8,
    pub under: bool,
    pub up: bool,
    pub down: bool,
    pub reversed: bool,
    pub helpers: bool,
    /// Whether the text pane is out.
    pub pane: bool,
}

impl Now {
    pub fn of(d: &Diagram, at: usize, pane: bool) -> Now {
        let items = d.items();
        let Some(item) = items.get(at) else { return Now { items: items.len(), pane, ..Default::default() } };
        let (mut up, mut down, mut low) = (d.clone(), d.clone(), d.clone());
        Now { items: items.len(), level: item.level, under: low.demote(at), up: up.shift(at, true).is_some(), down: down.shift(at, false).is_some(), reversed: d.is_reversed(), helpers: d.layout().id.ends_with("orgChart1") || d.layout().id.ends_with("HorizontalOrganizationChart"), pane }
    }
}

/// A view with diagrams in it.
pub trait Draws: Ribbon {
    fn diagram_card(&self) -> &Entity<DiagramCard>;
    fn text_pane(&self) -> &Entity<TextPane>;
    /// The diagram chosen, and the colors and faces of the document it is in.
    fn diagram(&self, cx: &App) -> Option<(Diagram, Theme)>;
}

/// Whether a command is the diagram's: the host's `Ribbon::command` gives it to `run`.
pub fn owns(cmd: &str) -> bool {
    cmd.starts_with("diagram.")
}

/// What a command does to a diagram, the item at `at` in hand. The place of
/// the item in hand after, and none where nothing was done.
/// `diagram.shapes` is the host's own: it has the frame.
pub fn run(d: &mut Diagram, at: usize, cmd: &str, with: &Value) -> Option<usize> {
    match cmd {
        "diagram.add" => {
            let how = match with["how"].as_str() {
                Some("before") => Add::Before,
                Some("above") => Add::Above,
                Some("below") => Add::Below,
                Some("helper") => Add::Helper,
                _ => Add::After,
            };
            d.add(Some(at), how)
        }
        "diagram.remove" => d.remove(at).then(|| at.saturating_sub(1)),
        "diagram.promote" => d.promote(at).then_some(at),
        "diagram.demote" => d.demote(at).then_some(at),
        "diagram.up" => d.shift(at, true),
        "diagram.down" => d.shift(at, false),
        "diagram.reverse" => {
            d.reverse();
            Some(at)
        }
        _ => None,
    }
}

/// The page of tools of the diagram chosen. `card` tools drop the gallery themselves, the pane's turns it, and the rest are commands for `run`.
pub fn page<V: Draws>(now: Now) -> Vec<Set<V>> {
    fn card<V: Draws>(v: &mut V, tool: &'static str, of: Of, window: &mut Window, cx: &mut Context<V>) {
        let Some(under) = v.anchors().borrow().get(tool).copied() else { return };
        let Some((diagram, theme)) = v.diagram(cx) else { return };
        v.diagram_card().clone().update(cx, |c, cx| c.open(of, Some(diagram), theme, under, window, cx));
    }
    let add = |how: &str, icon: &'static str, words: &'static str| row("diagram.add", json!({ "how": how }), icon, t(words));
    let mut kinds = vec![
        add("after", "icons/arrow-bar-to-right.svg", phrase("Add Shape After")),
        add("before", "icons/arrow-bar-to-left.svg", phrase("Add Shape Before")),
        add("above", "icons/arrow-up.svg", phrase("Add Shape Above")),
        add("below", "icons/arrow-bar-to-down.svg", phrase("Add Shape Below")),
    ];
    if now.helpers {
        kinds.extend([Entry::Rule, add("helper", "icons/user.svg", phrase("Add Assistant"))]);
    }
    vec![
        named(
            Hue::Put,
            vec![
                menu("part-dgm-add", "icons/plus.svg", phrase("Add Shape"), kinds),
                call("part-dgm-text", "icons/list-details.svg", phrase("Text Pane"), |v: &mut V, window, cx| v.text_pane().clone().update(cx, |p, cx| p.turn(window, cx))).lit(now.pane),
            ],
        ),
        set(
            Hue::Lay,
            vec![
                does("part-dgm-promote", "icons/arrow-left.svg", phrase("Promote"), "diagram.promote", json!({})).live(now.level > 0),
                does("part-dgm-demote", "icons/arrow-right.svg", phrase("Demote"), "diagram.demote", json!({})).live(now.under),
                does("part-dgm-up", "icons/arrow-up.svg", phrase("Move Up"), "diagram.up", json!({})).live(now.up),
                does("part-dgm-down", "icons/arrow-down.svg", phrase("Move Down"), "diagram.down", json!({})).live(now.down),
                does("part-dgm-turn", "icons/arrows-horizontal.svg", phrase("Right to Left"), "diagram.reverse", json!({})).lit(now.reversed),
            ],
        ),
        named(
            Hue::Look,
            vec![
                call("part-dgm-layout", "icons/sitemap.svg", phrase("Change Layout"), |v: &mut V, w, cx| card(v, "part-dgm-layout", Of::Layouts, w, cx)).short(phrase("Layout")),
                call("part-dgm-colors", "icons/palette.svg", phrase("Change Colors"), |v: &mut V, w, cx| card(v, "part-dgm-colors", Of::Colors, w, cx)).short(phrase("Colors")),
                call("part-dgm-style", "icons/sparkles.svg", phrase("SmartArt Styles"), |v: &mut V, w, cx| card(v, "part-dgm-style", Of::Styles, w, cx)).short(phrase("Styles")),
            ],
        ),
        named(Hue::Plain, vec![does("part-dgm-shapes", "icons/shapes.svg", phrase("Convert to Shapes"), "diagram.shapes", json!({}))]),
    ]
}

/// The tools the page's rows after the first begin with: it is one row.
pub fn breaks() -> &'static [&'static str] {
    &[]
}
