//! Beside a conversation: the files of its folder, and its outline.
//!
//! Two panels, one at a time, at the conversation's left: the pane's
//! whole height under the top strip, chosen with a two-segment control at
//! the strip's left end. The files are the session's folder as a tree, read from
//! disk a folder at a time as it is opened; a click on a file shows it
//! at the conversation's right, a right click offers what a file manager
//! would. The
//! outline is `emaki_core::outline`: a line on what each round asked and
//! a line on what came of it, the round in view marked, a click going
//! there.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chrono::Datelike as _;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};

use emaki_core::git;
use emaki_core::outline::{self, Kind};

mod doc_edit;
pub(crate) use doc_edit::DocCanvas;

use crate::format::clock;
use crate::i18n::{count, t, tf};
use crate::workbench::{choice_pill, float_shadow, Column, Press, swallow_click, MenuDo, Notice, Page, Workbench};

/// How wide the files panel is to begin with.
pub const PANEL_W: Pixels = px(264.);
/// The panel's edge is dragged between these; a double click on it asks
/// for no more than `PANEL_FIT_MAX`, and dragged narrower than
/// `PANEL_FOLD_AT` the panel is put away.
pub(crate) const PANEL_MIN: Pixels = px(200.);
const PANEL_MAX: Pixels = px(520.);
const PANEL_FIT_MAX: Pixels = px(380.);
const PANEL_FOLD_AT: Pixels = px(130.);
/// How wide the outline's drawer is, and the least and most it takes
/// where the pane is short of room or `ui.json` says another width.
pub(crate) const OUTLINE_W: Pixels = px(240.);
pub(crate) const OUTLINE_MIN: Pixels = px(180.);
const OUTLINE_MAX: Pixels = px(440.);
/// The seam at each edge of the conversation's column, in the margin:
/// the outline's at the left, the layout's at the right. The room it
/// keeps in the margin; how far it reaches out of the column and into
/// it, for the pointer; the room over the seams and the drawer, and
/// between a seam's end and the composer; and the knob's size.
pub(crate) const SEAM_ROOM: Pixels = px(20.);
const SEAM_OUT: f32 = 18.;
pub(crate) const SEAM_IN: f32 = 14.;
const SEAM_TOP: f32 = 10.;
const SEAM_GAP: f32 = 16.;
const KNOB: f32 = 28.;
/// How far into the column the pointer still shows a seam: as far as a
/// prompt or a reply can leave the column clear at that side, the
/// column's padding and the share of the rest a prompt keeps at its left
/// and a reply at its right (`REPLY_INSET`); and in that band, not within
/// `SEAM_CLEAR` of the words drawn there. The CLI layout's screen reaches
/// the padding on both sides, so there a seam shows over its own reach
/// into the column (`SEAM_IN`) and no further.
const SEAM_PAD: f32 = 24.;
pub(crate) const SEAM_CLEAR: f32 = 8.;
/// How far out from a seam, away from the column, the pointer still shows
/// it: further out it is in the margin for nothing.
const SEAM_NEAR: f32 = 96.;
/// The outline's drawer: its corners, and the room it leaves between its
/// edge and the column's, so it reads as a card set beside the column.
const DRAWER_R: f32 = 10.;
const DRAWER_GAP: f32 = 8.;
/// How long a margin's seam takes to fade in or out with the pointer.
const SEAM_FADE: Duration = Duration::from_millis(180);
/// How far past the outline's view, above and below, labels are asked
/// for, and how long its scroller rests before they are.
const LABEL_AHEAD: Pixels = px(320.);
const LABEL_REST: Duration = Duration::from_millis(300);
/// How long a label that has just landed takes to fade in.
const LABEL_FADE: Duration = Duration::from_millis(320);
/// The folds of a session's overview (`fold_state`): its parts, and the
/// head of each section by the round it starts at.
const OVERVIEW_FOLD: u8 = 7;
/// How far a long summary fades into the ground at an edge it is cut at.
const SUMMARY_FADE: f32 = 18.;

/// The most of the drawer, `drawer` tall, a summary takes before it
/// scrolls: a share of it, so the entries and the buttons keep their room
/// in a short window, and no more than a reading's worth in a tall one.
fn summary_most(drawer: f32) -> f32 {
    (drawer * 0.3).min(240.)
}
const SECTION_FOLD: u8 = 8;

/// A session's key as a fold's number.
fn outline_hash(key: &str) -> usize {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish() as usize
}
/// The room over the pinned day's words.
const PIN_LEAD: Pixels = px(10.);
/// A day's words, one line tall in the list and pinned alike, and the
/// pinned head's height: the room over its words, the line, and under.
const DAY_LINE: Pixels = px(14.);
const PIN_H: Pixels = px(30.);
/// The least the conversation keeps beside the panels at its sides: the
/// width at which the composer's row of pills and its send button still
/// fit inside the card.
pub(crate) const CONVERSATION_MIN: Pixels = px(480.);
/// How wide the strip at the panel's edge that takes the drag is.
pub(crate) const PANEL_GRIP: Pixels = px(8.);
/// The strip at the code editor's right edge that its scrollbar and its
/// marks run in (the vendored `RULER_WIDTH`): the editor's fades stop at
/// it.
const EDITOR_RULER: f32 = 12.;
/// In a folder of checkouts, the panel width from which the branch is
/// named in the head beside the checkout.
const NAMED_BRANCH_AT: Pixels = px(300.);
/// A panel's head is as tall as the folder's band beside it, so the two
/// read as one band across the pane.
const HEAD_H: Pixels = px(31.);
const TREE_ROW_H: Pixels = px(26.);
/// How long a row of the tree takes to come or go.
const TREE_ANIM: Duration = Duration::from_millis(200);
/// What the row a new name is typed in goes by among the rows' paths.
const TREE_EDIT_KEY: &str = "\0name";
/// The list of branches shows this many rows of this height and scrolls
/// for the rest.
const BRANCH_ROWS: usize = 10;
const BRANCH_ROW_H: Pixels = px(30.);
/// The column a branch's tag stands in, and the one its time does.
const BRANCH_TAG_W: Pixels = px(72.);
const BRANCH_WHEN_W: Pixels = px(100.);
/// What a file is set in from its pane's edges: at the sides, and at
/// the top and the foot. A table's grid has none.
pub(crate) const FILE_PAD: (f32, f32) = (18., 16.);
/// The comparison: how wide its list of files is, and how tall a row of
/// that list.
pub(crate) const CHANGES_LIST_W: Pixels = px(300.);
/// The list of changed files is dragged between these, and what is left
/// is the lines'.
pub(crate) const CHANGES_LIST_MIN: Pixels = px(200.);
pub(crate) const CHANGES_LINES_MIN: Pixels = px(320.);
/// What stands around a path on a changed file's row, between its
/// column's edges: the list's inset and the row's padding on both sides,
/// the icon, the gaps, the letter and the column's line. A row of the
/// comparison has its box and a gap more.
pub(crate) const PATH_CHROME: f32 = 12. + 16. + 16. + 12. + 12. + 1.;
const TICK_CHROME: f32 = 15. + 6.;

/// How wide words are drawn in a list's face, at a row's size.
pub(crate) fn list_words_w(text: &str, weight: FontWeight, window: &Window, cx: &App) -> f32 {
    let font = Font { weight, ..font(cx.theme().font_family.clone()) };
    let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(text.to_string().into(), px(12.5), &[run], None).width)
}

/// A changed file's folders and its name on a row. The folders give way
/// first and all the way, then the name itself ends in "…": neither runs
/// under the letter beside them.
pub(crate) fn path_words(folder: String, name: String, quiet: Hsla, ink: Hsla) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .when(!folder.is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .map(|mut d| {
                        d.style().flex_shrink = Some(1000.);
                        d
                    })
                    .truncate()
                    .text_color(quiet)
                    .child(folder),
            )
        })
        .child(div().min_w_0().truncate().text_color(ink).child(name))
}

/// A changed file's path from `root` as its row writes it, as folders
/// and a name (`path_words`): a rename or a copy from its old path to
/// its new, "docs/a.md → docs/b.md", as GitHub Desktop writes it, the
/// old path given way first with the new one's folders.
pub(crate) fn change_path(path: &str, from: Option<&str>) -> (String, String) {
    let (folder, name) = match path.rfind('/') {
        Some(cut) => (path[..=cut].to_string(), path[cut + 1..].to_string()),
        None => (String::new(), path.to_string()),
    };
    match from {
        Some(old) => (format!("{old} \u{2192} {folder}"), name),
        None => (folder, name),
    }
}

/// A file's mode or kind changed, in words, and whether it became or
/// stopped being a symbolic link.
fn mode_words(d: &git::Diff) -> Option<(bool, String)> {
    let [a, b] = d.modes.as_ref()?;
    let link = |m: &str| m == "120000";
    Some(match (link(a), link(b)) {
        (false, true) => (true, t("Changed from a file to a symbolic link.").to_string()),
        (true, false) => (true, t("Changed from a symbolic link to a file.").to_string()),
        _ => (false, tf("File mode changed from {from} to {to}.", &[("from", a), ("to", b)])),
    })
}

/// What is said over a comparison's lines of what they do not show: the
/// conflicts a file still has, its mode or kind changed, or lines that
/// changed only how they end or their spaces, which look the same.
fn diff_note(d: &git::Diff) -> Option<String> {
    let mut said = Vec::new();
    if let Some(n) = d.conflicts {
        said.push(if n == 0 { t("No conflict markers are left.").to_string() } else { count(n, "{n} conflict is left to resolve.", "{n} conflicts are left to resolve.") });
    }
    said.extend(mode_words(d).map(|(_, words)| words));
    if let Some([from, to]) = d.endings {
        said.push(tf("Line endings changed from {from} to {to}.", &[("from", &from), ("to", &to)]));
    } else if d.whitespace {
        said.push(t("Only whitespace changed.").to_string());
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// A submodule's change in words, and what more there is to say: its
/// own files changed and not committed there.
fn submodule_words(s: &git::Submodule) -> (String, String) {
    let short = |sha: &str| sha.chars().take(7).collect::<String>();
    let said = match (s.from.as_deref(), s.to.as_deref()) {
        (Some(a), Some(b)) if a != b => tf("The submodule moved from {from} to {to}.", &[("from", &short(a)), ("to", &short(b))]),
        (Some(_), Some(b)) => tf("The submodule is still at {to}.", &[("to", &short(b))]),
        (None, Some(b)) => tf("The submodule is new, at {to}.", &[("to", &short(b))]),
        (Some(a), None) => tf("The submodule is gone. It was at {from}.", &[("from", &short(a))]),
        (None, None) => t("The submodule is new.").to_string(),
    };
    let more = if s.dirty { t("Its own files have changes it has not committed.").to_string() } else { String::new() };
    (said, more)
}

/// `path` from `root`, with forward slashes, as rows write it.
pub(crate) fn rel_words(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// What stands in the lines' place when there are none: a mark and a
/// sentence in the middle of the canvas.
fn no_lines(icon: &'static str, said: String, more: String, theme: &gpui_component::Theme) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .p(px(32.))
        .child(div().size(px(56.)).rounded_full().bg(theme.muted).flex().items_center().justify_center().child(Icon::default().path(icon).with_size(px(24.)).text_color(theme.muted_foreground)))
        .child(div().max_w(px(420.)).text_center().text_size(px(13.)).text_color(theme.muted_foreground).child(said))
        .when(!more.is_empty(), |d| d.child(div().max_w(px(420.)).text_center().text_size(px(12.)).text_color(theme.muted_foreground).child(more)))
        .into_any_element()
}

/// How many times a picture that would not read is read again.
const PICTURE_TRIES: u32 = 12;
const CHANGE_ROW_H: Pixels = px(26.);
/// How long the comparison takes to go.
const CHANGES_OUT: Duration = Duration::from_millis(140);
/// The most entries one folder lists before "N more".
const DIR_MAX: usize = 400;
/// How often an open tree is read from disk again, in seconds.
const TREE_SECS: f64 = 2.0;
/// The most of a file a preview reads, and the most lines of code it sets.
const PREVIEW_BYTES: usize = 1_500_000;
const PREVIEW_LINES: usize = 20_000;

/// How often a move of the conversation toward an outline entry is
/// stepped, the most it may take, and its shape: how fast it runs while
/// it cannot yet tell how far the round is and for how many ticks, the
/// most of the way it draws once it can (the rest is skipped), how far
/// from a round above it starts when the run did not reach it, and the
/// time over which what is left falls away.
const GLIDE_TICK: Duration = Duration::from_millis(8);
const GLIDE_MOST: Duration = Duration::from_millis(900);
const GLIDE_RUN: f32 = 5200.;
const GLIDE_RUN_TICKS: u32 = 14;
const GLIDE_CAP: f32 = 700.;
const GLIDE_FROM: f32 = 260.;
const GLIDE_EASE: f32 = 0.07;

/// A move of the conversation's list toward a round, a tick at a time.
/// The list knows where a round is only once it has been laid out, so
/// the way there is felt out: with the round's place known, what is left
/// falls away smoothly; with it unknown (a round above, or one below that
/// was never drawn) the list runs that way a few ticks, which lays out
/// what it passes, and if the round is still not found it is gone to
/// directly.
#[derive(Default)]
struct Glide {
    blind: u32,
    jumped: bool,
    still: u32,
    last: Option<f32>,
}

impl Glide {
    /// One tick; whether the move is over.
    fn step(&mut self, list: &ListState, target: usize, dt: f32) -> bool {
        let top = list.logical_scroll_top();
        let left = if top.item_ix == target {
            Some(-f32::from(top.offset_in_item))
        } else if target > top.item_ix {
            list.bounds_for_item(target).map(|b| f32::from(b.top() - list.viewport_bounds().top()))
        } else {
            None
        };
        if std::env::var("EMAKI_GLIDE_DEBUG").is_ok() {
            eprintln!("glide to {target}: at {}+{:.0} left {left:?}", top.item_ix, f32::from(top.offset_in_item));
        }
        let Some(mut left) = left else {
            // Come down onto the list's end, which is where it holds
            // the view while it follows a reply: as near as it gets.
            if top.item_ix >= list.item_count() && self.last.is_some() {
                return true;
            }
            let up = target < top.item_ix;
            // Held at its end the list has no place to run from: a run
            // there moved nothing for its whole length.
            if top.item_ix >= list.item_count() {
                self.blind = GLIDE_RUN_TICKS;
            }
            self.blind += 1;
            if self.blind <= GLIDE_RUN_TICKS {
                list.scroll_by(px(GLIDE_RUN * dt.min(0.05) * if up { -1. } else { 1. }));
                return false;
            }
            if up && !std::mem::replace(&mut self.jumped, true) {
                // Inside the round, a little under its top, to come up
                // onto it.
                list.scroll_to(ListOffset { item_ix: target, offset_in_item: px(GLIDE_FROM) });
                return false;
            }
            return true;
        };
        if left.abs() < 1. {
            return true;
        }
        // The end of the list holds the view short of a last, short
        // round: no nearer after a few ticks is as near as it gets.
        if self.last.is_some_and(|was| (was - left).abs() < 0.5) {
            self.still += 1;
            if self.still >= 4 {
                return true;
            }
        } else {
            self.still = 0;
        }
        self.last = Some(left);
        if left.abs() > GLIDE_CAP {
            let skip = left - GLIDE_CAP * left.signum();
            list.scroll_by(px(skip));
            left -= skip;
        }
        let mut step = left * (1. - (-dt / GLIDE_EASE).exp());
        if step.abs() < 1.5 {
            step = left.abs().min(1.5) * left.signum();
        }
        list.scroll_by(px(step));
        false
    }
}

/// One file or folder in the tree.
#[derive(Clone, PartialEq, Eq)]
pub struct Node {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    /// A symbolic link, to a file or a folder: its icon wears the
    /// Finder's arrow (`tree_icon`).
    pub link: bool,
}

/// A row's icon in the tree. A symbolic link's wears an arrow at its
/// lower left, on a plate of the panel's ground, as the Finder marks an
/// alias: the icon is the one its name gives it, so `CLAUDE.md` linked to
/// `AGENTS.md` is still Claude's.
fn tree_icon(node: &Node, open: bool, theme: &gpui_component::Theme) -> Div {
    let dark = theme.mode.is_dark();
    div().relative().size(px(16.)).flex_shrink_0().child(img(crate::file_icons::path(&node.name, node.dir, open, dark)).size(px(16.))).when(node.link, |d| {
        d.child(
            div()
                .absolute()
                .left(px(-2.))
                .bottom(px(-2.))
                .size(px(9.))
                .rounded(px(2.5))
                .bg(theme.sidebar)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::default().path("icons/symlink.svg").with_size(px(7.)).text_color(theme.foreground)),
        )
    })
}

/// What a folder holds, as far as it is listed, and how many were left out.
type Listing = Rc<(Vec<Node>, usize)>;

/// A row of the tree as drawn.
enum Row {
    Node(Node, usize, bool),
    More(usize, usize),
    /// Where a new file or folder is being named: its depth, and
    /// whether it is a folder.
    Edit(usize, bool),
}

/// The folders held at the top of the tree (`render_files_panel`), as
/// VS Code's explorer holds them: each the folder that the row under its
/// place stands in, one a depth, from the top. Each is the row's index
/// and its top in the scroller's room; the last stands higher once its
/// folder's rows run out above it, pushed up by the next. Every row is
/// one height, so the rows are found by number. A third of the room at
/// most, five folders deep at most.
fn tree_sticky(rows: &[Row], scrolled: f32, room: f32) -> Vec<(usize, f32)> {
    let h = f32::from(TREE_ROW_H);
    let breath = crate::look::ROW_BREATH;
    let depth_of = |r: &Row| match r {
        Row::Node(_, d, _) | Row::More(_, d) | Row::Edit(d, _) => *d,
    };
    let open_folder = |r: &Row| matches!(r, Row::Node(n, _, true) if n.dir);
    let most = ((room / h / 3.).floor().max(0.) as usize).min(5);
    let mut out = Vec::new();
    for d in 0..most {
        let at = scrolled + d as f32 * h - breath;
        if at <= 0. {
            break;
        }
        let i = (at / h) as usize;
        let Some(row) = rows.get(i) else { break };
        let folder = if depth_of(row) > d { (0..i).rev().find(|&j| depth_of(&rows[j]) == d) } else { Some(i).filter(|_| depth_of(row) == d && rows.get(i + 1).is_some_and(|r| depth_of(r) > d)) };
        let Some(a) = folder.filter(|&a| open_folder(&rows[a])) else { break };
        // Where its last row ends, in the room.
        let end = (a + 1..rows.len()).find(|&j| depth_of(&rows[j]) <= d).unwrap_or(rows.len());
        let foot = breath + end as f32 * h - scrolled;
        let y = (d as f32 * h).min(foot - h);
        out.push((a, y));
        if y < d as f32 * h - 0.5 {
            break;
        }
    }
    out
}

/// A row of the tree as it was last drawn: its path, what it showed
/// (none for the row a name is typed in), its depth, and whether it
/// was an open folder.
type Seen = (PathBuf, Option<Node>, usize, bool);

/// A row that has just gone, drawn a moment more where it stood: under
/// the row `after`, or at the head.
struct TreeGhost {
    after: Option<PathBuf>,
    row: Seen,
    at: std::time::Instant,
}

/// The folders opened in the files panel and what each was last seen to
/// hold. Kept by absolute path, so two sessions of one folder share it.
#[derive(Default)]
pub struct Tree {
    open: HashSet<PathBuf>,
    /// The sessions' folders whose head row was closed. One is open
    /// until it is, so the tree shows at first.
    shut: HashSet<PathBuf>,
    /// The rows as last drawn and the folder they were of, the rows
    /// that have just come, and the ones that have just gone
    /// (`Tree::seen_now`).
    seen: Option<(PathBuf, Vec<Seen>)>,
    born: HashMap<PathBuf, std::time::Instant>,
    gone: Vec<TreeGhost>,
    kids: HashMap<PathBuf, Listing>,
    /// The file last shown, which its row marks.
    picked: Option<PathBuf>,
    /// The rows chosen together, by ⌘A or a rectangle dragged over them.
    marked: Vec<PathBuf>,
    read_at: f64,
    /// What git says of the folder it was last asked about, and whether
    /// it is being asked now.
    git: Option<(PathBuf, Rc<git::Status>)>,
    /// Every file with a change, by path, as the status last had them.
    changed: Rc<Vec<(PathBuf, git::State)>>,
    /// The branches of each repository by its folder: the folder's own,
    /// or each one a folder of checkouts holds. None in no repository.
    branches: Vec<(PathBuf, Rc<git::Branches>)>,
    /// The repositories a folder that is in none holds (`git::repos_under`),
    /// by name; empty for a folder in one.
    pub(crate) repos: Rc<Vec<PathBuf>>,
    /// Of those, the one git is asked of now (`git_dir`): the branch, the
    /// comparison's commit, history and push. It follows the file opened
    /// and the file picked in the comparison.
    pub(crate) repo: Option<PathBuf>,
    /// Why git says nothing of a folder that is a checkout
    /// (`git::trouble`), and the folder.
    git_trouble: Option<(PathBuf, git::Trouble)>,
    git_reading: bool,
    /// How many times the folders were listed here and now, and whether
    /// one listing is being made off the main thread (`list_later`): one
    /// that ends after a listing here is older than it and is let go.
    listed: u64,
    listing: bool,
}

/// The comparison showing over the window: which file of the changed
/// ones, and its lines against the last commit.
pub struct Changes {
    pub(crate) root: PathBuf,
    pub(crate) picked: Option<PathBuf>,
    /// The lines of `picked`, once read; in the history, of the commit's
    /// file, under the name `history_key` gives the two.
    pub(crate) diff: Option<(PathBuf, Rc<git::Diff>)>,
    /// A compared picture's two sides as gpui draws them, made when
    /// `diff` is: made at each draw they were hashed and copied each time.
    pub(crate) pictures: [Option<Arc<gpui::Image>>; 2],
    pub(crate) list: ListState,
    pub(crate) files: UniformListScrollHandle,
    pub(crate) reading: bool,
    /// The files chosen together, `picked` among them: what a menu or
    /// Discard is asked of. Chosen as the tree's rows are.
    pub(crate) marked: Vec<PathBuf>,
    /// Where ⇧ and a click reaches from.
    anchor: Option<PathBuf>,
    /// A rectangle being dragged over the files: where the press was
    /// and where the pointer is, and whether it has moved yet.
    band: Option<(Point<Pixels>, Point<Pixels>)>,
    band_live: bool,
    band_at: Option<std::time::Instant>,
    /// The files a commit leaves out: every other one changed goes in.
    pub(crate) left_out: HashSet<PathBuf>,
    /// Of a folder of checkouts, the commit's words typed for each one
    /// the comparison has left, put back in the fields on the way back.
    pub(crate) drafts: HashMap<PathBuf, (String, String)>,
    /// The history shows, not the changes: the branch's commits, the
    /// one picked by its hash, the files it changed (kept with the hash
    /// they are of), and the one of those whose lines show.
    pub(crate) history: bool,
    pub(crate) commits: Option<Rc<Vec<git::Commit>>>,
    pub(crate) commit: Option<String>,
    pub(crate) commit_files: Option<(String, Rc<Vec<git::CommitFile>>)>,
    pub(crate) commit_file: Option<String>,
    /// The repository's top folder, which a commit's paths are from.
    pub(crate) top: Option<PathBuf>,
    pub(crate) commits_scroll: ScrollHandle,
    pub(crate) cfiles_scroll: ScrollHandle,
    /// Since when the sheet has been going: it is drawn that moment
    /// more, fading, and takes no click.
    pub(crate) closing: Option<std::time::Instant>,
    /// The lines shown with every line of the file around the changes,
    /// by the name `diff` is kept under; any other file, as git cuts it.
    pub(crate) whole: Option<PathBuf>,
    /// The lines of a comparison too long to keep whole, asked for all
    /// by "Show All" under the beginning: by the name `diff` is kept under.
    pub(crate) all: Option<PathBuf>,
    /// The line to keep at the top once the lines expand or collapse:
    /// its number in the file as it is now.
    keep_line: Option<u32>,
    /// Words selected in the lines, and whether the keyboard's ⌘A and ⌘C
    /// are theirs: a press in the lines gives them to the lines, one in
    /// the files back to the files.
    pub(crate) sel: Option<DiffSel>,
    lines_active: bool,
}

/// Words selected in the comparison's lines: on one side (0 the last
/// commit's, 1 what is there now), from where the press was to where the
/// pointer is or a ⇧ press reached, each a row and a byte in its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffSel {
    pub side: usize,
    pub anchor: (usize, usize),
    pub head: (usize, usize),
}

impl DiffSel {
    fn span(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The bytes of row `ix`'s line, `len` long, the selection covers.
    fn on_row(&self, ix: usize, len: usize) -> Option<std::ops::Range<usize>> {
        let (a, b) = self.span();
        if ix < a.0 || ix > b.0 {
            return None;
        }
        let from = if ix == a.0 { a.1.min(len) } else { 0 };
        let to = if ix == b.0 { b.1.min(len) } else { len };
        (from < to).then_some(from..to)
    }
}

/// A row's place in the file as it is now, or as it was for a line taken
/// out.
fn row_line(row: &git::Row) -> Option<u32> {
    match row {
        git::Row::Same { new, .. } => Some(*new),
        git::Row::Changed { right: Some((n, _)), .. } | git::Row::Changed { left: Some((n, _)), .. } => Some(*n),
        _ => None,
    }
}

/// After the lines expand or collapse, the line that was at the top is
/// put there again, or the nearest after it the new lines have.
pub(crate) fn keep_line_at_top(c: &mut Changes, diff: &git::Diff) {
    let Some(line) = c.keep_line.take() else { return };
    if let Some(ix) = diff.rows.iter().position(|r| row_line(r).is_some_and(|n| n >= line)) {
        c.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
    }
}

/// A row's line on one side of the comparison: none on a stretch's head,
/// or where that side has no line.
fn side_text(row: &git::Row, side: usize) -> Option<&str> {
    match row {
        git::Row::Same { text, .. } => Some(text),
        git::Row::Changed { left, right } => if side == 0 { left } else { right }.as_ref().map(|(_, t)| t.as_str()),
        git::Row::Hunk(_) => None,
    }
}

/// The words a selection covers, a line each, as copied.
fn diff_sel_text(d: &git::Diff, s: &DiffSel) -> String {
    let (a, b) = s.span();
    (a.0..=b.0)
        .filter_map(|ix| {
            let t = side_text(d.rows.get(ix)?, s.side)?;
            let from = if ix == a.0 { a.1.min(t.len()) } else { 0 };
            let to = if ix == b.0 { b.1.min(t.len()) } else { t.len() };
            Some(t.get(from..to.max(from)).unwrap_or("").to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The word around byte `at` of `t`, as a double click takes it, or the
/// one other character there.
fn word_at(t: &str, at: usize) -> std::ops::Range<usize> {
    // The character at `at`, or the last one when `at` is the line's end.
    let Some((start, c)) = t.char_indices().filter(|(i, _)| *i <= at).last() else { return 0..0 };
    let word = gpui_base::words::around(t, start);
    if word.contains(&start) { word } else { start..start + c.len_utf8() }
}

/// A line's own marks with the selection laid over them: the selection's
/// ground where it is, the marks' around it, in order and apart.
fn with_selection(marks: Vec<(std::ops::Range<usize>, HighlightStyle)>, sel: Option<std::ops::Range<usize>>, color: Hsla) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let Some(sel) = sel else { return marks };
    let mut out = Vec::new();
    for (r, style) in marks {
        if r.end <= sel.start || r.start >= sel.end {
            out.push((r, style));
            continue;
        }
        if r.start < sel.start {
            out.push((r.start..sel.start, style));
        }
        if r.end > sel.end {
            out.push((sel.end..r.end, style));
        }
    }
    out.push((sel, HighlightStyle { background_color: Some(color), ..Default::default() }));
    out.sort_by_key(|(r, _)| r.start);
    out
}

/// Something asked of the comparison's lines, from their menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffDo {
    Copy,
    SelectAll,
    Expand,
    Collapse,
}

/// What git says of a folder: its status, its branches, the checkouts
/// it holds when it is in no repository (each one's status and branches
/// then, its files after the one before's), the files with a change in
/// that order, and why it says nothing of a checkout that is one.
type GitRead = (git::Status, Vec<(PathBuf, git::Branches)>, Vec<PathBuf>, Vec<(PathBuf, git::State)>, Option<git::Trouble>);

fn git_read(dir: &Path) -> GitRead {
    let (status, branches) = (git::status(dir), git::branches(dir));
    if status.is_some() || branches.is_some() {
        let status = status.unwrap_or_default();
        let changed = status.changed();
        return (status, branches.map(|b| vec![(dir.to_path_buf(), b)]).unwrap_or_default(), Vec::new(), changed, None);
    }
    let repos = git::repos_under(dir);
    let (mut all, mut each, mut changed) = (git::Status::default(), Vec::new(), Vec::new());
    for repo in &repos {
        if let Some(st) = git::status(repo) {
            changed.extend(st.changed());
            all.merge(st);
        }
        if let Some(b) = git::branches(repo) {
            each.push((repo.clone(), b));
        }
    }
    // Asked only of a folder git gave nothing for.
    let trouble = if repos.is_empty() { git::trouble(dir) } else { None };
    (all, each, repos, changed, trouble)
}

/// The file pane's find: the card's own height and the room around it.
const FIND_CARD_H: f32 = 6. + 4. + 40.;

/// Git's words as a sentence begins: the first letter a capital. Git
/// speaks the person's language, so the first letter may be more than a
/// byte, and a refusal may say nothing.
pub(crate) fn as_sentence(why: &str) -> String {
    let mut chars = why.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// VS Code's color for a git state, light then dark: the GitHub
/// theme's where it names one, else VS Code's own default.
fn git_rgb(state: git::State) -> (u32, u32) {
    use git::State::*;
    match state {
        Modified | TypeChanged => (0x005cc5, 0x79b8ff),
        Untracked | Added => (0x28a745, 0x34d058),
        Deleted => (0xd73a49, 0xea4a5a),
        Ignored => (0x959da5, 0x6a737d),
        Conflict => (0xe36209, 0xffab70),
        StagedModified => (0x895503, 0xe2c08d),
        StagedDeleted => (0xad0707, 0xc74e39),
        Renamed | Copied => (0x007100, 0x73c991),
    }
}

pub(crate) fn git_color(state: git::State, dark: bool) -> Hsla {
    let (light, night) = git_rgb(state);
    rgb(if dark { night } else { light }).into()
}

fn list_dir(dir: &Path) -> (Vec<Node>, usize) {
    // A remote computer's folder, copied here: copied from there and
    // followed from now on, as it is listed.
    emaki_core::remote_files::want(dir);
    let Ok(rd) = std::fs::read_dir(dir) else { return (Vec::new(), 0) };
    let mut nodes: Vec<Node> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if emaki_core::browse::left_out(&name) {
                return None;
            }
            let path = e.path();
            let kind = e.file_type().ok();
            let link = kind.is_some_and(|t| t.is_symlink());
            let dir = match kind {
                Some(_) if link => path.is_dir(),
                Some(t) => t.is_dir(),
                None => false,
            };
            Some(Node { path, name, dir, link })
        })
        .collect();
    // Each name made small once, not at every comparison: a folder of a
    // hundred thousand entries is listed again every few seconds.
    // By name as a person reads it, "file-2" before "file-10", as the
    // file panel orders a folder too.
    nodes.sort_by_cached_key(|n| (!n.dir, emaki_core::browse::natural_key(&n.name), n.name.clone()));
    let dropped = nodes.len().saturating_sub(DIR_MAX);
    nodes.truncate(DIR_MAX);
    (nodes, dropped)
}

impl Tree {
    fn listing(&mut self, dir: &Path) -> Listing {
        self.kids.entry(dir.to_path_buf()).or_insert_with(|| Rc::new(list_dir(dir))).clone()
    }

    /// Every row under `root` that is showing, in order.
    fn rows(&mut self, root: &Path) -> Vec<Row> {
        let mut out = Vec::new();
        if !self.shut.contains(root) {
            self.walk(root, 0, &mut out);
        }
        out
    }

    /// The rows about to be drawn against how they were last: one that
    /// was not there has just come and grows in, one that is no longer
    /// has just gone and is drawn a moment more, shrinking. That is a
    /// folder opened or closed, a file made or removed, on disk or
    /// here. A folder drawn for the first time plays nothing. Whether
    /// anything came or went.
    fn seen_now(&mut self, root: &Path, rows: &[Row]) -> bool {
        let edit = PathBuf::from(TREE_EDIT_KEY);
        let now: Vec<Seen> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Node(node, depth, open) => Some((node.path.clone(), Some(node.clone()), *depth, *open)),
                Row::Edit(depth, dir) => Some((edit.clone(), None, *depth, *dir)),
                Row::More(..) => None,
            })
            .collect();
        let at = std::time::Instant::now();
        let mut changed = false;
        match self.seen.take() {
            Some((of, was)) if of == root => {
                let here: HashSet<&PathBuf> = now.iter().map(|row| &row.0).collect();
                let there: HashSet<&PathBuf> = was.iter().map(|row| &row.0).collect();
                let born: Vec<PathBuf> = now.iter().filter(|row| !there.contains(&row.0)).map(|row| row.0.clone()).collect();
                // The name's row became the thing named: one takes the
                // other's place and neither moves.
                let named = there.contains(&edit) && !here.contains(&edit) && !born.is_empty();
                let mut after = None;
                for row in &was {
                    if here.contains(&row.0) {
                        after = Some(row.0.clone());
                    } else if !(named && row.0 == edit) {
                        self.born.remove(&row.0);
                        self.gone.push(TreeGhost { after: after.clone(), row: row.clone(), at });
                        changed = true;
                    }
                }
                for path in born.into_iter().filter(|_| !named) {
                    self.gone.retain(|ghost| ghost.row.0 != path);
                    self.born.insert(path, at);
                    changed = true;
                }
            }
            _ => {
                self.born.clear();
                self.gone.clear();
            }
        }
        self.seen = Some((root.to_path_buf(), now));
        self.born.retain(|_, at| at.elapsed() < TREE_ANIM);
        self.gone.retain(|ghost| ghost.at.elapsed() < TREE_ANIM);
        changed
    }

    fn walk(&mut self, dir: &Path, depth: usize, out: &mut Vec<Row>) {
        let listing = self.listing(dir);
        for node in &listing.0 {
            let open = node.dir && self.open.contains(&node.path);
            out.push(Row::Node(node.clone(), depth, open));
            if open {
                self.walk(&node.path, depth + 1, out);
            }
        }
        if listing.1 > 0 {
            out.push(Row::More(listing.1, depth));
        }
    }

    /// Read `root` and every folder open under it again; whether anything
    /// differs from what was drawn. Here and now, after something done in
    /// the tree, which shows at once.
    pub(crate) fn refresh(&mut self, root: &Path) -> bool {
        self.listed += 1;
        let listed = self.dirs_under(root).into_iter().map(|dir| {
            let now = list_dir(&dir);
            (dir, now)
        });
        self.take_listed(listed.collect())
    }

    /// `root` and every folder open under it, the ones a folder gone from
    /// the disk let go.
    fn dirs_under(&mut self, root: &Path) -> Vec<PathBuf> {
        self.open.retain(|p| !p.starts_with(root) || p.is_dir());
        std::iter::once(root.to_path_buf()).chain(self.open.iter().filter(|p| p.starts_with(root)).cloned()).collect()
    }

    /// Folders as just listed taken in; whether anything differs from
    /// what was drawn.
    fn take_listed(&mut self, listed: Vec<(PathBuf, (Vec<Node>, usize))>) -> bool {
        let mut changed = false;
        for (dir, now) in listed {
            if self.kids.get(&dir).is_none_or(|was| **was != now) {
                self.kids.insert(dir, Rc::new(now));
                changed = true;
            }
        }
        changed
    }
}

/// How many of a PDF's pages are drawn, how wide in pixels, and how
/// large a PDF is read at all.
const PDF_PAGES: usize = 40;
/// A page is drawn as wide in pixels as the pane shows it, between these.
/// How long the pages drawn before stay under the new ones.
const PDF_UNDER: Duration = Duration::from_millis(1500);
const PDF_W_LEAST: f32 = 600.;
const PDF_W_MOST: f32 = 2400.;
const PDF_BYTES: u64 = 120_000_000;
/// How much of a table is shown.
const TABLE_ROWS: usize = 500;
const TABLE_COLS: usize = 40;
/// The largest Office file the pane reads: it is read whole, at once.
const OFFICE_BYTES: usize = 40_000_000;
const TABLE_CELL: usize = 48;
/// How long the file's pane takes to come and to go.
pub(crate) const FILE_ANIM: Duration = Duration::from_millis(200);

/// A markdown file as it reads, in a view of its own that the window
/// keeps from one frame to the next. The window draws a frame whenever
/// anything in it moves (a session's spinner, a card coming up), and a
/// long document took longer to lay out than a frame lasts: a frame that
/// changes nothing in the file neither lays it out nor paints it again.
/// A kept view is laid out at the height it is given rather than
/// measured, so it is given the height it last had, and a change of that
/// is taken up the frame after. It is drawn afresh whenever what it is
/// drawn from changes, and while it fades in, which it does itself: what
/// is kept keeps the opacity it was painted at, and a fade above it,
/// which a tab change starts again (the pane is then at another place in
/// the window's tree), left a kept file blank.
///
/// It keeps its text views' states too, one for each appearance, which a
/// view keeps by its place otherwise: a change of tab parsed the whole
/// file again on the window's thread.
pub(crate) struct FileDoc {
    pub(crate) path: PathBuf,
    text: String,
    shown: Option<DocShown>,
    find: gpui_component::text::TextFind,
    spots: gpui_component::text::HeadingSpots,
    pub(crate) kept: gpui_component::text::KeptViews,
    /// The text's view and the YAML header's, light then dark.
    states: [Option<(Entity<gpui_component::text::TextViewState>, Entity<gpui_component::text::TextViewState>)>; 2],
    height: Rc<std::cell::Cell<Pixels>>,
    /// The serial of the fade the file came in with, and when it began.
    fade: (u64, std::time::Instant),
}

impl FileDoc {
    /// Still fading in, and so drawn afresh each frame.
    fn fading(&self) -> bool {
        self.fade.1.elapsed() < FILE_ANIM
    }
}

/// What a file's text is drawn with, besides the text.
#[derive(Clone, PartialEq)]
struct DocShown {
    quarto: Option<emaki_core::math::Dialect>,
    /// The words found, their case, and the current match, while the
    /// find bar is open.
    find: Option<(String, bool, usize)>,
    size: f32,
    /// The conversation's face, which a file as it reads is set in too.
    face: Option<SharedString>,
    pad: (f32, f32),
    look: (bool, Hsla, Hsla, Hsla),
}

impl Render for FileDoc {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(shown) = self.shown.clone() else { return div().into_any_element() };
        let (pad_x, pad_y) = shown.pad;
        let appearance = usize::from(theme.mode.is_dark());
        let (text_state, fields_state) = self.states[appearance].get_or_insert_with(|| (cx.new(|cx| gpui_component::text::TextViewState::markdown("", cx)), cx.new(|cx| gpui_component::text::TextViewState::markdown("", cx)))).clone();
        // A YAML header is the file's fields, not its first words
        // (markdown reads it as a rule and a heading): a band across the
        // pane's top, the page divided into the header and the text under
        // it. It stands inside the scroller, out to its edges by the
        // scroller's padding, and is drawn as a table in the same text, so
        // a selection runs through it as through the rest.
        let (band, rest) = match emaki_core::files::front_matter(&self.text) {
            Some((fields, rest)) => {
                let band = div()
                    .id("doc-header")
                    .mx(px(-pad_x))
                    .mt(px(-pad_y))
                    .mb(px(pad_y))
                    .px(px(pad_x))
                    .py(px(12.))
                    .bg(theme.muted.opacity(if theme.mode.is_dark() { 0.5 } else { 0.7 }))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(shown.size))
                    .child(crate::transcript::md_view_fields(fields_state, emaki_core::files::front_matter_table(&fields), self.kept.clone(), cx));
                (Some(band), rest.to_string())
            }
            None => (None, self.text.clone()),
        };
        let find = shown.find.is_some().then(|| self.find.clone());
        let view = crate::transcript::md_view_file(text_state, rest, shown.quarto, find, Some(self.spots.clone()), self.kept.clone(), None, None, crate::fonts::code_px(shown.size), cx);
        let height = self.height.clone();
        // It comes in as the pane's other contents do, over `FILE_ANIM`.
        let t = (self.fade.1.elapsed().as_secs_f32() / FILE_ANIM.as_secs_f32()).min(1.);
        if t < 1. {
            window.request_animation_frame();
        }
        v_flex()
            .w_full()
            .relative()
            .opacity(t)
            .children(band)
            .child(div().text_size(px(shown.size)).line_height(relative(1.6)).when_some(shown.face.clone(), |d, face| crate::fonts::Faced::faced(d, face, cx)).child(view))
            .child(
                canvas(
                    move |bounds, window, _| {
                        if (bounds.size.height - height.get()).abs() > px(0.5) {
                            height.set(bounds.size.height);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }
}
/// How long files dragged in are held over a closed folder before it
/// opens.
const TREE_SPRING: Duration = Duration::from_millis(650);
/// How wide the pane is to begin with, and the least it is dragged to.
pub(crate) const FILE_W: Pixels = px(460.);
/// The structure at the files panel's foot: how tall it stands open to
/// begin with, the least it is dragged to, and how long it takes to open
/// or fold to its head.
pub(crate) const STRUCTURE_H: Pixels = px(220.);
const STRUCTURE_MIN: Pixels = px(72.);
const STRUCTURE_FLIP: Duration = Duration::from_millis(200);
/// How long the file as it reads takes to glide to a heading chosen in
/// the structure.
const HEAD_GLIDE: Duration = Duration::from_millis(280);

/// A heading of the file shown, for the structure at the files panel's
/// foot: its level, its words, and its line in the file (from 0).
pub(crate) struct FileHead {
    pub(crate) level: u8,
    pub(crate) title: String,
    pub(crate) line: usize,
}

/// The headings of a markdown text, in order, as the view draws them: a
/// YAML header is a table there and no heading, and a heading inside a
/// block of code is code.
fn heads_of(text: &str) -> Vec<FileHead> {
    use markdown::mdast::Node;
    let (rest, before) = match emaki_core::files::front_matter(text) {
        Some((_, rest)) => (rest, text[..text.len() - rest.len()].matches('\n').count()),
        None => (text, 0),
    };
    // The parser panics on some inputs (the vendored `parse_content`).
    let opts = markdown::ParseOptions::gfm();
    let Ok(Ok(tree)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(rest, &opts))) else { return Vec::new() };
    let mut heads = Vec::new();
    let mut stack = vec![&tree];
    while let Some(node) = stack.pop() {
        if let Node::Heading(h) = node {
            let line = h.position.as_ref().map_or(0, |p| p.start.line.saturating_sub(1)) + before;
            // Quarto's attributes after the words (`## Title {.class}`)
            // are not the title.
            let mut title = node.to_string();
            if let Some(open) = title.trim_end().strip_suffix('}').and_then(|t| t.rfind('{')) {
                if title[..open].ends_with(char::is_whitespace) {
                    title.truncate(open);
                }
            }
            heads.push(FileHead { level: h.depth, title: title.trim_end().to_string(), line });
            continue;
        }
        if let Some(children) = node.children() {
            stack.extend(children.iter().rev());
        }
    }
    heads
}
/// The headings of a LaTeX or Typst text as it is written, by the line
/// each is on: LaTeX's sectioning commands (a chapter is the first level
/// where the text has one, else a section) and Typst's `=` lines outside
/// raw blocks.
fn heads_written(text: &str, written: Written) -> Vec<FileHead> {
    static TEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*\\(part|chapter|section|subsection|subsubsection|paragraph)\*?(?:\[[^\]]*\])?\{(.*)\}").unwrap());
    static TYP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*(=+)\s+(.*?)\s*(<[^>]*>)?\s*$").unwrap());
    let mut heads = Vec::new();
    match written {
        Written::Latex => {
            let rank = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph"];
            let found: Vec<(usize, usize, String)> = text.lines().enumerate().filter_map(|(line, l)| {
                let l = l.split_once('%').map_or(l, |(a, _)| a);
                let c = TEX.captures(l)?;
                Some((line, rank.iter().position(|r| *r == &c[1])?, c[2].trim_end_matches('}').to_string()))
            }).collect();
            let top = found.iter().map(|f| f.1).min().unwrap_or(0);
            for (line, at, title) in found {
                heads.push(FileHead { level: (at - top + 1) as u8, title, line });
            }
        }
        Written::Typst => {
            let mut raw = false;
            for (line, l) in text.lines().enumerate() {
                if l.trim_start().starts_with("```") {
                    raw = !raw;
                    continue;
                }
                if let Some(c) = TYP.captures(l).filter(|_| !raw) {
                    heads.push(FileHead { level: c[1].len().min(6) as u8, title: c[2].to_string(), line });
                }
            }
        }
    }
    heads
}

pub(crate) const FILE_MIN: Pixels = px(280.);
/// What the file pane's head keeps for the file's name before it folds
/// Open and Reveal into one More button, and Save into its icon.
const HEAD_NAME_ROOM: f32 = 110.;

/// A panel beside the conversation that gives its room up when the
/// window has too little: the file shown, the files panel at the left,
/// the outline at the left of the conversation's pane, and the shell
/// terminal at the right. The sidebar is not one: it
/// leaves the row first, for an overlay. Which goes is by their rank
/// (`Workbench::side_rank`), the one opened or used last at its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    File,
    Left,
    Outline,
    Term,
}

impl Side {
    /// The order before any is opened or used: the file, which was asked
    /// for to be read; the files panel it is found in; the terminal,
    /// which goes on running away and is one key from coming back; the
    /// outline, a way through the conversation it stands beside.
    pub(crate) const RANK: [Side; 4] = [Side::File, Side::Left, Side::Term, Side::Outline];

    /// The least it takes of the row.
    pub(crate) fn least(self) -> Pixels {
        match self {
            Side::File => FILE_MIN,
            Side::Left => PANEL_MIN,
            Side::Outline => OUTLINE_MIN,
            Side::Term => crate::term_panel::TERM_MIN,
        }
    }
}

/// One page of a PDF: its picture and that picture's size in pixels,
/// the page's own size in its units, and which of the document's glyphs
/// are on it.
#[derive(Clone)]
pub(crate) struct PdfPage {
    image: std::sync::Arc<gpui::Image>,
    /// The same page drawn small, for the list of pages: a large
    /// picture drawn small is jagged.
    thumb: std::sync::Arc<gpui::Image>,
    px: (u32, u32),
    unit: (f32, f32),
    glyphs: std::ops::Range<usize>,
}

/// A glyph of a PDF's text, where the page draws it, in the page's
/// units: the line it stands on and how far along it reaches. This is
/// what a selection is made of, since the page shown is a picture.
#[derive(Clone)]
pub(crate) struct PdfGlyph {
    x0: f32,
    x1: f32,
    base: f32,
    em: f32,
    text: String,
    /// What stands between it and the glyph before: nothing, a space,
    /// or a line break.
    gap: u8,
}

/// A PDF as the pane shows it: the pages drawn, how many the file has,
/// and the text in the order the file draws it.
pub(crate) struct PdfDoc {
    /// How wide in pixels its pages were asked for (`pdf_fit`).
    drawn_w: f32,
    pages: Vec<PdfPage>,
    total: usize,
    glyphs: Vec<PdfGlyph>,
    /// The file's own table of contents: each heading, the page it
    /// leads to when that could be told, and how deep it is.
    contents: Vec<(String, Option<usize>, usize)>,
}

impl PdfDoc {
    /// The words from one glyph to another, both taken in.
    fn text(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        for (ix, g) in self.glyphs.iter().enumerate().take(to + 1).skip(from) {
            if ix > from {
                match g.gap {
                    1 => out.push(' '),
                    2 => out.push('\n'),
                    _ => {}
                }
            }
            out.push_str(&g.text);
        }
        out
    }

    /// The glyph at a point of a page, or the nearest on that page: the
    /// nearest line first, then the nearest along it.
    fn glyph_at(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        self.glyph_near(page, x, y).map(|(ix, _)| ix)
    }

    /// The glyph a point of a page is on: a letter of a word, not the
    /// room between words or lines.
    fn glyph_on(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        self.pages.get(page)?.glyphs.clone().find(|&ix| {
            let g = &self.glyphs[ix];
            !g.text.trim().is_empty() && x >= g.x0 && x <= g.x1 && y >= g.base - g.em * 0.85 && y <= g.base + g.em * 0.3
        })
    }

    /// The nearest glyph to a point of a page, and how far it is (0 when
    /// the point is on it).
    fn glyph_near(&self, page: usize, x: f32, y: f32) -> Option<(usize, f32)> {
        let range = self.pages.get(page)?.glyphs.clone();
        let mut best: Option<(f32, usize)> = None;
        for ix in range {
            let g = &self.glyphs[ix];
            let (top, bottom) = (g.base - g.em * 0.85, g.base + g.em * 0.3);
            let dy = if y < top { top - y } else if y > bottom { y - bottom } else { 0. };
            let dx = if x < g.x0 { g.x0 - x } else if x > g.x1 { x - g.x1 } else { 0. };
            let far = dy * 8. + dx;
            if best.is_none_or(|(d, _)| far < d) {
                best = Some((far, ix));
            }
        }
        best.map(|(far, ix)| (ix, far))
    }

    /// The word a glyph is in, and the line it is on.
    fn word(&self, at: usize) -> (usize, usize) {
        let solid = |g: &PdfGlyph| !g.text.trim().is_empty();
        let (mut a, mut b) = (at, at);
        while a > 0 && self.glyphs[a].gap == 0 && solid(&self.glyphs[a - 1]) && solid(&self.glyphs[a]) {
            a -= 1;
        }
        while b + 1 < self.glyphs.len() && self.glyphs[b + 1].gap == 0 && solid(&self.glyphs[b + 1]) && solid(&self.glyphs[b]) {
            b += 1;
        }
        (a, b)
    }

    fn line(&self, at: usize) -> (usize, usize) {
        let (mut a, mut b) = (at, at);
        while a > 0 && self.glyphs[a].gap != 2 {
            a -= 1;
        }
        while b + 1 < self.glyphs.len() && self.glyphs[b + 1].gap != 2 {
            b += 1;
        }
        (a, b)
    }

    /// Every place the words are found, as glyphs from and to, whatever
    /// the case.
    fn find(&self, words: &str) -> Vec<(usize, usize)> {
        let needle = words.to_lowercase();
        if needle.trim().is_empty() {
            return Vec::new();
        }
        let mut text = String::new();
        // Where each glyph begins in the text searched.
        let mut starts = Vec::with_capacity(self.glyphs.len());
        for g in &self.glyphs {
            if g.gap != 0 {
                text.push(' ');
            }
            starts.push(text.len());
            text.push_str(&g.text.to_lowercase());
        }
        let glyph_of = |byte: usize| starts.partition_point(|s| *s <= byte).saturating_sub(1);
        text.match_indices(&needle).map(|(at, hit)| (glyph_of(at), glyph_of(at + hit.len() - 1))).collect()
    }
}

/// How wide the list beside a PDF's pages is, and a page in it.
const PDF_SIDE_W: f32 = 132.;
const PDF_THUMB_W: f32 = 240.;

/// A PDF's table of contents, read out of the file: the tree under
/// `/Outlines`, each heading with the page its destination names. A
/// destination is an array beginning with the page, or a name for one
/// kept in the catalog's `/Dests` or in the name tree under `/Names`,
/// which is how LaTeX writes them.
mod pdf_contents {
    use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Object};
    use hayro::hayro_syntax::Pdf;
    use std::collections::HashMap;

    type Pages = HashMap<(i32, i32), usize>;

    fn title(bytes: &[u8]) -> String {
        let text = if bytes.starts_with(&[0xfe, 0xff]) {
            String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<u16>>())
        } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
            String::from_utf8_lossy(&bytes[3..]).to_string()
        } else {
            bytes.iter().map(|b| *b as char).collect()
        };
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn named<'a>(node: &Dict<'a>, key: &[u8], depth: usize) -> Option<Object<'a>> {
        if depth > 12 {
            return None;
        }
        if let Some(names) = node.get::<Array<'_>>("Names") {
            let mut pairs = names.iter::<Object<'_>>();
            while let (Some(name), Some(value)) = (pairs.next(), pairs.next()) {
                if matches!(&name, Object::String(s) if s.as_bytes() == key) {
                    return Some(value);
                }
            }
        }
        node.get::<Array<'_>>("Kids")?.iter::<Dict<'_>>().find_map(|kid| named(&kid, key, depth + 1))
    }

    fn page_of<'a>(dest: Object<'a>, root: &Dict<'a>, pages: &Pages, depth: usize) -> Option<usize> {
        if depth > 4 {
            return None;
        }
        match dest {
            Object::Array(a) => match a.raw_iter().next()? {
                MaybeRef::Ref(r) => pages.get(&(r.obj_number, r.gen_number)).copied(),
                MaybeRef::NotRef(Object::Number(n)) => Some(n.as_f64() as usize),
                _ => None,
            },
            Object::Dict(d) => page_of(d.get::<Object<'_>>("D")?, root, pages, depth + 1),
            Object::String(s) => page_of(named(&root.get::<Dict<'_>>("Names")?.get::<Dict<'_>>("Dests")?, s.as_bytes(), 0)?, root, pages, depth + 1),
            Object::Name(n) => page_of(root.get::<Dict<'_>>("Dests")?.get::<Object<'_>>(&*n)?, root, pages, depth + 1),
            _ => None,
        }
    }

    fn walk<'a>(mut item: Option<Dict<'a>>, depth: usize, root: &Dict<'a>, pages: &Pages, out: &mut Vec<(String, Option<usize>, usize)>) {
        while let Some(it) = item {
            if out.len() >= 2000 || depth > 8 {
                return;
            }
            let name = it.get::<hayro::hayro_syntax::object::String<'_>>("Title").map(|s| title(s.as_bytes())).unwrap_or_default();
            let dest = it.get::<Object<'_>>("Dest").or_else(|| it.get::<Dict<'_>>("A").and_then(|a| a.get::<Object<'_>>("D")));
            if !name.is_empty() {
                out.push((name, dest.and_then(|d| page_of(d, root, pages, 0)), depth));
            }
            walk(it.get::<Dict<'_>>("First"), depth + 1, root, pages, out);
            item = it.get::<Dict<'_>>("Next");
        }
    }

    pub fn read(pdf: &Pdf) -> Vec<(String, Option<usize>, usize)> {
        let xref = pdf.xref();
        let Some(root) = xref.get::<Dict<'_>>(xref.root_id()) else { return Vec::new() };
        let pages: Pages = pdf.pages().iter().enumerate().filter_map(|(ix, page)| page.raw().obj_id().map(|id| ((id.obj_number, id.gen_number), ix))).collect();
        let mut out = Vec::new();
        walk(root.get::<Dict<'_>>("Outlines").and_then(|o| o.get::<Dict<'_>>("First")), 0, &root, &pages, &mut out);
        out
    }
}

/// What a right click on a PDF's page asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PdfDo {
    Copy,
    SelectAll,
}

/// How long a folder's file stays drawn while another folder's session
/// shows: back sooner, it is there as it was left; later, it is read and
/// drawn again, at the place it was left.
const FILE_KEEP: Duration = Duration::from_secs(15 * 60);

/// How long a file drawn again waits to be tall enough to be scrolled
/// back to where it was left, before it is scrolled as far as it goes.
const SCROLL_BACK_WAIT: Duration = Duration::from_secs(4);

/// A folder's file as it was left for another folder's session: which,
/// where it was scrolled to, and for `FILE_KEEP` what was drawn of it.
pub(crate) struct FileLeft {
    path: PathBuf,
    view: Option<FileView>,
    doc: Option<DocCanvas>,
    offset: Point<Pixels>,
    left: std::time::SystemTime,
}

/// A file shown at the conversation's right.
#[derive(Clone)]
pub struct FileView {
    pub path: PathBuf,
    /// Its path under the session's folder, which is how it is named.
    pub rel: String,
    pub size: u64,
    mtime: Option<std::time::SystemTime>,
    body: FileBody,
    /// The file's text exactly as it is on disk, when the pane holds all
    /// of it and it is UTF-8: what the editor may change and write back.
    /// A file cut for the preview, or one with bytes that are no text,
    /// has none and is read only.
    source: Option<Arc<str>>,
    /// What each column of a table holds, where the file says: a
    /// Parquet file's. Shown over the columns in place of their letters.
    kinds: Vec<String>,
    /// How many rows the file has, where it says without being read
    /// through.
    rows_all: Option<usize>,
}

/// What was typed into a file's editor and not saved, and the time on
/// the file it was typed over, so a save still knows a file that has
/// changed since.
#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    text: String,
    base: Option<std::time::SystemTime>,
}

fn drafts_path() -> PathBuf {
    emaki_core::paths::state_dir().join("file_drafts.json")
}

/// Whether a row of `state/file_drafts.json` is another Emaki's that is
/// running now: its drafts are its own, still being typed in, and
/// neither taken up here nor written over. A row with no writer is from
/// an Emaki from before rows had one: another Emaki's while one runs
/// (`others_running`), which may be that one, else no one's.
fn row_is_live_other(row: &serde_json::Value, own: u32, alive: &dyn Fn(u32) -> bool, others_running: bool) -> bool {
    match row.get("pid").and_then(|p| p.as_u64()) {
        Some(pid) => u32::try_from(pid).is_ok_and(|pid| pid != own && alive(pid)),
        None => others_running,
    }
}

/// Whether another Emaki is running on this machine now. `pgrep` leaves
/// out its own ancestors, this Emaki among them. Off Unix none is known.
fn other_emaki_running() -> bool {
    if cfg!(unix) {
        emaki_core::process::command("pgrep").args(["-x", "Emaki"]).output().is_ok_and(|o| o.status.success())
    } else {
        false
    }
}

/// The drafts this launch takes up: those of an Emaki that is no longer
/// running, which ended with no moment to ask (`keep_drafts`). Another
/// Emaki running now beside this one (the installed app beside a build)
/// writes to the same file, and its drafts are not left over: taken up,
/// a file saved there later showed here as not saved, with the older
/// words.
fn drafts_left(rows: &[serde_json::Value], own: u32, alive: &dyn Fn(u32) -> bool, others_running: bool) -> HashMap<PathBuf, Draft> {
    rows.iter()
        .filter(|row| !row_is_live_other(row, own, alive, others_running))
        .filter_map(|row| {
            let path = PathBuf::from(row.get("path")?.as_str()?);
            let text = row.get("text")?.as_str()?.to_string();
            let base = row.get("secs").and_then(|s| s.as_u64()).map(|secs| std::time::UNIX_EPOCH + Duration::new(secs, row.get("nanos").and_then(|n| n.as_u64()).unwrap_or(0) as u32));
            // One the file already holds is nothing to save: the app was
            // quit between the save and the next writing of this list.
            if std::fs::read_to_string(&path).is_ok_and(|on_disk| on_disk == text) {
                return None;
            }
            Some((path, Draft { text, base }))
        })
        .collect()
}

/// A row of the drafts file as who wrote it and the file it is for.
fn row_key(row: &serde_json::Value) -> (Option<u64>, Option<String>) {
    (row.get("pid").and_then(|p| p.as_u64()), row.get("path").and_then(|p| p.as_str()).map(str::to_string))
}

/// The rows this launch took up (`load_drafts`): written again as this
/// Emaki's, so they leave the file under their old writer.
static DRAFTS_TAKEN: std::sync::OnceLock<Vec<(Option<u64>, Option<String>)>> = std::sync::OnceLock::new();

/// The drafts kept from the last run (`keep_drafts`).
pub(crate) fn load_drafts() -> HashMap<PathBuf, Draft> {
    let Some(serde_json::Value::Array(rows)) = emaki_core::paths::read_json(&drafts_path()) else { return HashMap::new() };
    let (own, alive, others) = (std::process::id(), &emaki_core::peer::process_alive, other_emaki_running());
    let _ = DRAFTS_TAKEN.set(rows.iter().filter(|row| !row_is_live_other(row, own, alive, others)).map(row_key).collect());
    drafts_left(&rows, own, alive, others)
}

/// What `state/file_drafts.json` is written as: this Emaki's drafts, each
/// with its writer, and every other row but those this launch took up.
/// Another Emaki's are its own to change, and one that ended left its
/// own for its next launch: written over here, a build relaunched
/// beside the installed app lost what it had kept.
fn drafts_rows(all: &HashMap<PathBuf, Draft>, on_disk: &[serde_json::Value], own: u32, taken: &[(Option<u64>, Option<String>)]) -> Vec<serde_json::Value> {
    let mut rows: Vec<serde_json::Value> = on_disk.iter().filter(|row| row_key(row).0 != Some(own as u64) && !taken.contains(&row_key(row))).cloned().collect();
    rows.extend(all.iter().map(|(path, d)| {
        let since = d.base.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        serde_json::json!({ "path": path.to_string_lossy(), "text": d.text, "secs": since.map(|s| s.as_secs()), "nanos": since.map(|s| s.subsec_nanos()), "pid": own })
    }));
    rows
}

/// What was being done when a file with changes not saved stood in the
/// way, done once the question is answered.
#[derive(Clone, PartialEq)]
pub(crate) enum FileThen {
    /// The file's pane was being closed.
    Close,
    /// Another file was being shown in its place.
    Open(PathBuf),
    CloseWindow,
    Quit,
}

/// The question asked of a file with changes not saved: save them,
/// drop them, or do not do what was asked after all.
#[derive(Clone)]
pub(crate) struct FileAsk {
    path: PathBuf,
    then: FileThen,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum FileAnswer {
    Save,
    Discard,
    Cancel,
}

/// The dot on a file with changes not saved: orange, in both
/// appearances.
fn unsaved_dot() -> Hsla {
    gpui::rgb(0xF2802B).into()
}

/// How many editors of files not showing are kept with nothing to save
/// in them, for their undo histories.
const PARKED_CLEAN: usize = 8;

/// What `sync_file_editor` makes an editor from.
struct EditorWant {
    key: String,
    path: PathBuf,
    text: Arc<str>,
    lang: &'static str,
    saved: Option<Arc<str>>,
    mtime: Option<std::time::SystemTime>,
}

/// A table's cell: whose table, which row and column of what the pane
/// shows, and whether it is being written in. With `to`, the cells
/// chosen are the block from this one to that: this is where a drag or
/// a ⇧ click began, and stays the one that is written in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableAt {
    path: PathBuf,
    row: usize,
    col: usize,
    to: Option<(usize, usize)>,
    editing: bool,
}

/// A table's grid: a row's height, the head's, and the width of the
/// column of row numbers.
const GRID_ROW: f32 = 26.;
/// A grid pulled past an edge (`Workbench::grid_band`): the most its
/// cells and heads stand off; how long a pull holds after its last
/// step, and at the most after its first; how long it takes to come
/// back; and the pause that ends a stroke, after which a step pulls
/// again.
const GRID_BAND: f32 = 24.;
const GRID_HOLD: Duration = Duration::from_millis(40);
const GRID_HOLD_MOST: Duration = Duration::from_millis(120);
const GRID_BACK: Duration = Duration::from_millis(160);
const GRID_QUIET: Duration = Duration::from_millis(90);
/// How long fingers on the pad may hold a pull with no step before it
/// is let go all the same, should their lifting never be heard.
const GRID_HOLD_TOUCH: Duration = Duration::from_millis(1500);

/// A grid's pull past its edges (`Workbench::grid_push`): how far each
/// way, the first and last steps of the stroke, once let go when and
/// from where it comes back, and whether fingers are on the pad.
#[derive(Clone, Copy, Default)]
pub(crate) struct GridPull {
    x: f32,
    y: f32,
    first: Option<std::time::Instant>,
    last: Option<std::time::Instant>,
    back: Option<(std::time::Instant, (f32, f32))>,
    /// Fingers on the pad.
    touch: bool,
    /// When the timer set for a hold's end fires (`grid_wake`).
    wake: Option<std::time::Instant>,
}

/// What a pull past a grid's edge moves its cells by: all of a little,
/// less and less of more, never `GRID_BAND`.
fn band(pull: f32) -> f32 {
    pull * GRID_BAND / (pull.abs() + GRID_BAND)
}

/// The pull that moves a grid's cells by `b` (`band`'s inverse).
fn unband(b: f32) -> f32 {
    let b = b.clamp(-GRID_BAND * 0.99, GRID_BAND * 0.99);
    b * GRID_BAND / (GRID_BAND - b.abs())
}

const GRID_HEAD: f32 = 24.;
const GRID_NUM: f32 = 46.;

/// A column's width in the grid: as wide as its longest cell, up to a
/// point (`TABLE_CELL`).
fn table_col_w(chars: usize) -> f32 {
    chars as f32 * 7.8 + 22.
}

/// A column's name as a spreadsheet has it: A to Z, then AA.
fn column_name(mut n: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The editor in the file's pane, and what it needs to save.
pub(crate) struct FileEditor {
    /// A name for the file and what it held when the editor was made.
    key: String,
    pub(crate) path: PathBuf,
    /// The language, as `render_md::lang_for_path` names it.
    lang: &'static str,
    pub(crate) state: Entity<gpui_component::input::EditorState>,
    /// What the file held when it was read or last saved here, and when
    /// it was written; None when the file is read only.
    pub(crate) saved: Option<Arc<str>>,
    mtime: Option<std::time::SystemTime>,
    /// What git has of the file (`git::base_text`), which the marks in
    /// the margin compare the editor's text with; none for a file git
    /// does not track. Whether the marks are to be worked out again,
    /// and whether they are being.
    base: Option<std::sync::Arc<str>>,
    marks_due: bool,
    marks_busy: bool,
    /// The places the text differs from git's copy, as last worked out:
    /// a mark's `id` is its place here.
    hunks: Vec<git::Hunk>,
    /// What is marked as misspelled or ungrammatical in a file of prose
    /// (`spelling.rs`), the text it was found in, the count of checks
    /// asked for, and whether the word at the caret is marked yet.
    pub(crate) issues: Vec<emaki_core::check::Issue>,
    pub(crate) issues_for: String,
    pub(crate) check_serial: u64,
    pub(crate) check_at_caret: bool,
    /// The marks drawn under those, a collection of the editor's
    /// decorations, made at the first marks.
    pub(crate) spell_marks: Option<gpui_component::input::TextDecorationCollection>,
}

/// One change in the file's editor, opened from its mark in the margin:
/// the lines git has there and the lines there now, where the click
/// was, and where the lines now are in the text, to put git's back.
#[derive(Clone)]
pub(crate) struct FilePeek {
    old: String,
    new: String,
    bytes: std::ops::Range<usize>,
    at: Point<Pixels>,
    can_revert: bool,
}

impl FileEditor {
    /// Whether what is in the editor is not what the file holds.
    fn dirty(&self, cx: &App) -> bool {
        self.saved.as_ref().is_some_and(|saved| self.state.read(cx).value().as_ref() != saved.as_ref())
    }
}

#[derive(Clone)]
enum FileBody {
    /// Markdown, drawn as the conversation draws it.
    Markdown(String),
    /// Anything else that is text: its lines, the language they are
    /// in, and how many lines were left out.
    Code(String, &'static str, usize),
    /// A picture, with its size in pixels when its header says. An SVG
    /// the pane holds whole is drawn from its text and not its path: a
    /// picture read by path is kept by path, and one saved here would
    /// go on showing as it was.
    Picture(Option<(u32, u32)>, Option<std::sync::Arc<gpui::Image>>),
    /// A Jupyter notebook, as markdown made of its cells
    /// (`files::notebook_markdown`); the file itself is JSON.
    Notebook(String),
    /// A page of HTML, drawn as far as the toolkit's text view reads
    /// it: its words, headings, lists, tables, links and pictures. No
    /// style sheet and no script is run.
    Html(String),
    /// A PDF: its first pages and their text. None while they are being
    /// drawn.
    Pages(Option<std::sync::Arc<PdfDoc>>),
    /// A comma- or tab-separated file: rows of cells, the first the
    /// head, each column's width in characters, and whether the file
    /// has more rows than are shown.
    Table(Vec<Vec<String>>, Vec<usize>, bool),
    /// A Word document or a PowerPoint deck, read as markdown
    /// (`emaki_core::office`). It is shown and nothing more: the file
    /// is not text, so there is no way it is written to show.
    Doc(String),
    /// A Word document, written in by its own pane (`word.rs`).
    Word,
    /// A video (true) or a sound, played by the system's web view in a
    /// page of ours (`html_web::Page::Media`). Linux has none, and there
    /// such a file is one Emaki cannot show.
    Media(bool),
    /// An Excel workbook: each sheet's name and what a table has.
    Sheets(Vec<(String, Vec<Vec<String>>, Vec<usize>, bool)>),
    /// Not something the window shows, or not readable: why.
    None(String),
    /// Still being read off the main thread (`show_file`): nothing yet.
    Reading,
}

/// What a right click in the files panel can ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileDo {
    /// What the file holds against the last commit.
    Changes,
    Open,
    Reveal,
    Mention,
    CopyPath,
    CopyRel,
    /// The file or folder itself to the clipboard, and what the
    /// clipboard holds into this folder (or beside this file).
    Copy,
    /// To the clipboard, and moved by the paste that follows.
    Cut,
    Paste,
    /// A copy beside it, under a free name.
    Duplicate,
    Rename,
    NewFile,
    NewFolder,
    Trash,
    /// Every folder of the tree closed.
    Collapse,
}

/// A name being asked for in a field in the tree, where the row is or
/// will be: a new name for that path, or a file or folder to make
/// inside it.
#[derive(Clone)]
pub enum FilePrompt {
    Rename(PathBuf),
    NewFile(PathBuf),
    NewFolder(PathBuf),
}

fn is_picture(path: &Path) -> bool {
    crate::pictures::can_draw(&path.to_string_lossy())
}

/// A compared picture's sides as gpui draws them: before, then after.
pub(crate) fn picture_sides(path: &Path, d: &git::Diff) -> [Option<Arc<gpui::Image>>; 2] {
    use gpui::ImageFormat as F;
    let kind = match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("png") => F::Png,
        Some("jpg" | "jpeg") => F::Jpeg,
        Some("webp") => F::Webp,
        Some("gif") => F::Gif,
        Some("svg") => F::Svg,
        Some("bmp") => F::Bmp,
        Some("tif" | "tiff") => F::Tiff,
        Some("ico") => F::Ico,
        Some("pbm" | "pgm" | "ppm") => F::Pnm,
        _ => return [None, None],
    };
    let Some(p) = &d.pictures else { return [None, None] };
    let made = |b: &Option<Arc<[u8]>>| b.as_ref().map(|b| Arc::new(gpui::Image::from_bytes(kind, b.to_vec())));
    [made(&p.before), made(&p.after)]
}

/// A changed picture, as GitHub shows one: what it was beside what it is,
/// each on its own plate under a word for its side, its size in pixels
/// and in bytes. A picture added or deleted has the one side, the
/// width to itself. A large picture is brought down to its plate; a small
/// one keeps its size.
fn picture_compare(p: &git::Pictures, drawn: &[Option<Arc<gpui::Image>>; 2], kept: Option<&Entity<crate::pictures::Kept>>, theme: &gpui_component::Theme) -> AnyElement {
    let dark = theme.mode.is_dark();
    // GitHub's red and green, as the lines' numbers wear them.
    let (gone, put) = if dark { (rgb(0xf85149), rgb(0x3fb950)) } else { (rgb(0xcf222e), rgb(0x1a7f37)) };
    let both = p.before.is_some() && p.after.is_some();
    let side = |bytes: &Option<Arc<[u8]>>, image: &Option<Arc<gpui::Image>>, word: &'static str, mark: Rgba| {
        let (bytes, image) = (bytes.clone()?, image.clone()?);
        let size = match crate::workbench::image_dims(&bytes) {
            Some((w, h)) => format!("{w} × {h} · {}", human_size(bytes.len() as u64)),
            None => human_size(bytes.len() as u64),
        };
        Some(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .text_size(px(12.))
                        .child(div().size(px(7.)).rounded_full().bg(mark))
                        .child(div().font_weight(FontWeight::MEDIUM).child(word))
                        .child(div().min_w_0().truncate().text_color(theme.muted_foreground).child(size)),
                )
                .child(
                    // The picture's box is the plate's inside, laid over
                    // it, and the picture is drawn whole in that. As a
                    // child in the plate's flow it took the plate's
                    // width and the height its shape gives that width
                    // (gpui gives a picture its shape as an aspect
                    // ratio, and the flow hands it no height to keep),
                    // so a wide picture in a low sheet ran out under
                    // the plate and past the sheet's foot.
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(if dark { theme.sidebar } else { theme.muted.opacity(0.4) })
                        .overflow_hidden()
                        .child(
                            div().absolute().inset(px(16.)).child(
                                img(match kept {
                                    Some(kept) => crate::pictures::through(kept, ImageSource::Image(image), 0),
                                    None => ImageSource::Image(image),
                                })
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .object_fit(ObjectFit::ScaleDown),
                            ),
                        ),
                ),
        )
    };
    let (was, now) = if both { (t("Before"), t("After")) } else { (t("Deleted"), t("Added")) };
    h_flex()
        .size_full()
        .p(px(20.))
        .gap(px(16.))
        .items_stretch()
        .children(side(&p.before, &drawn[0], was, gone))
        .children(side(&p.after, &drawn[1], now, put))
        .into_any_element()
}

fn human_size(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1_000..=999_999 => format!("{:.1} kB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

/// `text` as its formatter writes it (`emaki_core::format`). The
/// formatters are other people's (Air, dprint) and run here, on the main
/// thread, where a panic aborts the app: one that panics is a file left
/// as typed, and said.
fn formatted(lang: &str, path: &Path, text: &str, on: &[String]) -> Result<Option<String>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| emaki_core::format::format(lang, path, text, on))).unwrap_or_else(|_| Err(t("its formatter could not read it").to_string()))
}

/// How long `show_file` waits on a file's reading before letting the
/// window go on: about a frame and a half at most, so a file read in that
/// time shows as soon as it is clicked.
const READ_WAIT: std::time::Duration = std::time::Duration::from_millis(24);
/// How long the structure waits on a text's headings before drawing
/// without them (`file_heads_now`): it is worked out in a draw.
const HEADS_WAIT: std::time::Duration = std::time::Duration::from_millis(8);

/// `read_file` off the main thread. The readers are other people's
/// (calamine, Parquet, the LaTeX and Typst converters, the markdown
/// parser), and a panic in a task of gpui's aborts the app, so a file
/// one of them cannot take is one Emaki cannot show.
fn read_file_safe(path: &Path, root: &Path) -> FileView {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_file(path, root))).unwrap_or_else(|_| FileView {
        path: path.to_path_buf(),
        rel: path.strip_prefix(root).unwrap_or(path).to_string_lossy().to_string(),
        size: 0,
        mtime: None,
        body: FileBody::None(t("This document could not be read.").into()),
        source: None,
        kinds: Vec::new(),
        rows_all: None,
    })
}

fn read_file(path: &Path, root: &Path) -> FileView {
    use std::io::Read as _;
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
    let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().to_string();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if is_picture(path) {
        // An SVG is text as well as a picture: it has a source to show
        // and to edit.
        let text = (ext == "svg" && size as usize <= PREVIEW_BYTES).then(|| std::fs::read_to_string(path).ok()).flatten();
        let picture = text.as_ref().map(|t| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, t.as_bytes().to_vec())));
        return FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::Picture(crate::pictures::dims(path), picture), source: text.map(Into::into), kinds: Vec::new(), rows_all: None };
    }
    if crate::word::opens(&ext).is_some() {
        return FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::Word, source: None, kinds: Vec::new(), rows_all: None };
    }
    if let Some(video) = crate::html_web::media_kind(path).filter(|_| cfg!(any(target_os = "macos", target_os = "windows"))) {
        return FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::Media(video), source: None, kinds: Vec::new(), rows_all: None };
    }
    if ext == "pdf" || ext == "pptx" {
        return FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::Pages(None), source: None, kinds: Vec::new(), rows_all: None };
    }
    // Word, PowerPoint and Excel files are read by `emaki_core::office`,
    // to look at: a document or a deck as markdown, a workbook as its
    // sheets.
    if emaki_core::office::reads(&ext) {
        let body = if size as usize > OFFICE_BYTES {
            FileBody::None(t("This file is too large to show here.").into())
        } else {
            match emaki_core::office::read(path, TABLE_ROWS) {
                Ok(emaki_core::office::Office::Markdown(text)) if text.trim().is_empty() => FileBody::None(t("There is no text in this file to show.").into()),
                Ok(emaki_core::office::Office::Markdown(text)) => FileBody::Doc(text),
                Ok(emaki_core::office::Office::Sheets(sheets)) => FileBody::Sheets(
                    sheets
                        .into_iter()
                        .map(|sheet| {
                            let (rows, widths) = table_shape(sheet.rows);
                            (sheet.name, rows, widths, sheet.more)
                        })
                        .collect(),
                ),
                Err(why) => FileBody::None(tf("Emaki cannot show this file: {why}.", &[("why", &why)])),
            }
        };
        return FileView { path: path.to_path_buf(), rel, size, mtime, body, source: None, kinds: Vec::new(), rows_all: None };
    }
    // A Parquet file is a table with its columns' names as the first
    // row, as a comma-separated file has them.
    if ext == "parquet" {
        return match emaki_core::parquet_file::read(path, TABLE_ROWS) {
            Ok(table) => {
                let (names, kinds): (Vec<String>, Vec<String>) = table.columns.into_iter().unzip();
                let more = table.total > table.rows.len();
                let (rows, mut widths) = table_shape(std::iter::once(names).chain(table.rows).collect());
                for (w, kind) in widths.iter_mut().zip(&kinds) {
                    *w = (*w).max(kind.chars().count());
                }
                FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::Sheets(vec![(String::new(), rows, widths, more)]), source: None, kinds, rows_all: Some(table.total) }
            }
            Err(why) => FileView { path: path.to_path_buf(), rel, size, mtime, body: FileBody::None(tf("Emaki cannot show this file: {why}.", &[("why", &why)])), source: None, kinds: Vec::new(), rows_all: None },
        };
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(PREVIEW_BYTES as u64 + 1).read_to_end(&mut bytes));
    let (body, source) = match read {
        Err(e) => (FileBody::None(tf("Could not read it: {e}", &[("e", &e)])), None),
        Ok(_) => body_of(path, bytes),
    };
    FileView { path: path.to_path_buf(), rel, size, mtime, body, source, kinds: Vec::new(), rows_all: None }
}

/// Rows as the grid shows them: every row as long as the longest, up to
/// `TABLE_COLS`, a cell one line, and each column's width in characters.
fn table_shape(mut rows: Vec<Vec<String>>) -> (Vec<Vec<String>>, Vec<usize>) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).min(TABLE_COLS);
    let mut widths = vec![3usize; cols];
    for row in rows.iter_mut() {
        row.resize(cols, String::new());
        for (cell, w) in row.iter_mut().zip(widths.iter_mut()) {
            // A cell is one line here; what it holds past that is the file's.
            if let Some(at) = cell.find('\n') {
                cell.truncate(at);
                cell.push('…');
            }
            *w = (*w).max(cell.chars().count()).min(TABLE_CELL);
        }
    }
    (rows, widths)
}

/// `text` with each picture it shows by a path relative to the file
/// given the whole path from `dir`, the file's folder, as GitHub reads a
/// README: the view reads a relative path from the app's own folder, and
/// found nothing. Pictures written as markdown (`![](docs/a.png)`) and as
/// HTML (`<img src="docs/a.png">`); a block of code is code, and keeps
/// its words. An address (`https://…`) is fetched as it is (`fetch.rs`).
fn pictures_from(text: &str, dir: &Path, root: Option<&Path>) -> String {
    use markdown::mdast::Node;
    static SRC: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?i)<img\b[^>]*?\ssrc\s*=\s*["']([^"']+)["']"#).unwrap());
    // A path from `/` is from the project's root where there is one
    // (Quarto's rule); elsewhere it is left alone.
    let relative = |url: &str| !url.is_empty() && !url.starts_with(['#', '\\']) && !url.contains("://") && !url.starts_with("data:") && !url.starts_with("mailto:") && (root.is_some() || !url.starts_with('/'));
    let whole = |url: &str| match (url.strip_prefix('/'), root) {
        (Some(rest), Some(root)) => format!("file://{}", root.join(rest).display()),
        _ => format!("file://{}", dir.join(url).display()),
    };
    // Only a picture's address or an `<img>`'s `src` is changed: a text
    // with neither is not read through the parser, a whole file's at every
    // key in the rendered editor.
    if !text.contains("![") && !text.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"<img")) {
        return text.to_string();
    }
    // The parser panics on some inputs (the vendored `parse_content`).
    let opts = markdown::ParseOptions::gfm();
    let Ok(Ok(tree)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(text, &opts))) else { return text.to_string() };
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut stack = vec![&tree];
    while let Some(node) = stack.pop() {
        let span = node.position().map(|p| p.start.offset..p.end.offset).filter(|r| r.end <= text.len());
        match (node, span) {
            (Node::Image(image), Some(span)) if relative(&image.url) => {
                // The address as written, the last of the node's words:
                // the words before it are the picture's alt text.
                if let Some(at) = text[span.clone()].rfind(image.url.as_str()) {
                    let at = span.start + at;
                    let bracketed = text[..at].ends_with('<');
                    let url = whole(&image.url);
                    let url = if url.contains(' ') && !bracketed { format!("<{url}>") } else { url };
                    edits.push((at..at + image.url.len(), url));
                }
            }
            // Raw HTML too: a block (```` ```{=html} ````) and a span
            // (`` `<img …>`{=html} ``), which the view draws as HTML.
            (Node::Html(_), Some(span)) | (Node::Code(_), Some(span)) | (Node::InlineCode(_), Some(span)) => {
                if matches!(node, Node::Code(c) if !c.lang.as_deref().is_some_and(|l| l.starts_with("{=html"))) || matches!(node, Node::InlineCode(_) if !text[span.end..].starts_with("{=html}")) {
                    continue;
                }
                for cap in SRC.captures_iter(&text[span.clone()]) {
                    let m = cap.get(1).unwrap();
                    if relative(m.as_str()) {
                        edits.push((span.start + m.start()..span.start + m.end(), whole(m.as_str())));
                    }
                }
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            stack.extend(children.iter());
        }
    }
    if edits.is_empty() {
        return text.to_string();
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = text.to_string();
    for (range, with) in edits {
        out.replace_range(range, &with);
    }
    out
}

/// What the pane shows for a file that holds `bytes`, and its source
/// when it can be edited. The bytes are the file's, or what its editor
/// holds when that is to be read before it is saved (`edited_body`).
fn body_of(path: &Path, mut bytes: Vec<u8>) -> (FileBody, Option<Arc<str>>) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // All of the file, and all of it text: it can be edited.
    let whole = bytes.len() <= PREVIEW_BYTES && std::str::from_utf8(&bytes).is_ok();
    let mut source: Option<Arc<str>> = None;
    let body = match () {
        () if bytes.iter().take(8192).any(|b| *b == 0) => FileBody::None(t("Emaki cannot show this kind of file.").into()),
        () if ext == "csv" || ext == "tsv" => {
            let cut = bytes.len() > PREVIEW_BYTES;
            bytes.truncate(PREVIEW_BYTES);
            let (rows, more) = emaki_core::files::table(&String::from_utf8_lossy(&bytes), if ext == "tsv" { '\t' } else { ',' }, TABLE_ROWS);
            let (rows, widths) = table_shape(rows);
            if whole && !more {
                source = Some(String::from_utf8_lossy(&bytes).into());
            }
            FileBody::Table(rows, widths, more || cut)
        }
        () => {
            let cut = bytes.len() > PREVIEW_BYTES;
            bytes.truncate(PREVIEW_BYTES);
            let text = String::from_utf8_lossy(&bytes).to_string();
            let lang = emaki_core::render_md::lang_for_path(&path.to_string_lossy());
            let notebook = (ext == "ipynb" && whole).then(|| emaki_core::files::notebook_markdown(&text)).flatten();
            if let Some(cells) = notebook {
                source = Some(text.as_str().into());
                FileBody::Notebook(cells)
            } else if (lang == "markdown" || written_as(path).is_some()) && !cut {
                if whole {
                    source = Some(text.as_str().into());
                }
                // A Quarto document is read with its includes pasted in
                // and its variables filled (`emaki_core::quarto`), and a
                // path from `/` is from its project's root. A LaTeX or a
                // Typst document is first written as one.
                let text = match written_as(path) {
                    Some(Written::Latex) => emaki_core::latex::to_markdown(&text, path),
                    Some(Written::Typst) => emaki_core::typst_doc::to_markdown(&text, path),
                    None => text,
                };
                let quarto = reads_as_quarto(path).is_some();
                let (text, root) = if quarto { (emaki_core::quarto::expand(&text, path), emaki_core::quarto::project_root(path)) } else { (text, None) };
                // The ids the conversion gave its headings are not the
                // file's words.
                let text = if written_as(path).is_some() { emaki_core::quarto::bare_headings(&text) } else { text };
                FileBody::Markdown(match path.parent() {
                    Some(dir) => pictures_from(&text, dir, root.as_deref()),
                    None => text,
                })
            } else if lang == "html" && !cut {
                if whole {
                    source = Some(text.as_str().into());
                }
                FileBody::Html(text)
            } else {
                let total = text.lines().count();
                if whole && total <= PREVIEW_LINES {
                    source = Some(text.as_str().into());
                }
                let kept: String = text.lines().take(PREVIEW_LINES).collect::<Vec<_>>().join("\n");
                // A file cut by size has more lines than were counted.
                let dropped = total.saturating_sub(PREVIEW_LINES) + usize::from(cut);
                FileBody::Code(kept, lang, dropped)
            }
        }
    };
    (body, source)
}

/// A document written in another language that the pane reads as Quarto
/// does, once it is written as Quarto's markdown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Written {
    Latex,
    Typst,
}

pub(crate) fn written_as(path: &Path) -> Option<Written> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "tex" | "latex" | "ltx" => Some(Written::Latex),
        "typ" => Some(Written::Typst),
        _ => None,
    }
}

/// Whether the file reads as Quarto's markdown, and whose math it writes:
/// a Quarto or R Markdown document, and a LaTeX or Typst one written as
/// one.
pub(crate) fn reads_as_quarto(path: &Path) -> Option<emaki_core::math::Dialect> {
    use emaki_core::math::Dialect;
    match written_as(path) {
        Some(Written::Latex) => Some(Dialect::Tex),
        Some(Written::Typst) => Some(Dialect::Typst),
        None => path.extension().and_then(|e| e.to_str()).filter(|e| ["qmd", "rmd"].contains(&e.to_ascii_lowercase().as_str())).map(|_| Dialect::Tex),
    }
}

/// The file as it would read with `text` in it: what the pane shows as
/// it reads while its editor holds changes not saved.
fn edited_body(path: &Path, text: &str) -> FileBody {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return FileBody::Picture(crate::workbench::file_image_dims(path), Some(std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, text.as_bytes().to_vec()))));
    }
    body_of(path, text.as_bytes().to_vec()).0
}


/// Collects a page's text as the interpreter draws it: each glyph
/// with its place on the page.
struct PdfText {
    out: Vec<PdfGlyph>,
}

impl<'a> hayro::hayro_interpret::Device<'a> for PdfText {
    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &hayro::hayro_interpret::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hayro::hayro_interpret::SoftMask<'a>>, _: hayro::hayro_interpret::BlendMode) {}
    fn draw_glyph_run(&mut self, run: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>, props: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {
        use hayro::hayro_interpret::font::Glyph;
        use hayro::hayro_interpret::hayro_cmap::BfString;
        use hayro::kurbo::Point;
        for glyph in run.glyphs() {
            let Some(unicode) = glyph.as_unicode() else { continue };
            let text = match unicode {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            // A glyph's own room is a thousand to the em.
            let place = props.transform * glyph.transform();
            let advance = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width().unwrap_or(500.) as f64,
                _ => 500.,
            };
            let (from, to, up) = (place * Point::new(0., 0.), place * Point::new(advance, 0.), place * Point::new(0., 1000.));
            let em = (up.y - from.y).abs().max((up.x - from.x).abs()) as f32;
            if em < 0.5 || !from.x.is_finite() || !from.y.is_finite() {
                continue;
            }
            let (x0, x1) = (from.x.min(to.x) as f32, from.x.max(to.x) as f32);
            self.out.push(PdfGlyph { x0, x1: x1.max(x0 + em * 0.2), base: from.y as f32, em, text, gap: 0 });
        }
    }
    fn draw_image(&mut self, _: hayro::hayro_interpret::Image<'a, '_>, _: hayro::hayro_interpret::ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Rows of the tree, dragged: their paths, none under another.
#[derive(Clone)]
pub(crate) struct TreeDrag(Vec<PathBuf>);

/// What follows the pointer while rows are dragged: a name, or how many.
struct TreeDragged(String);

impl Render for TreeDragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .h(px(24.))
            .px(px(9.))
            .gap(px(6.))
            .items_center()
            .rounded(px(7.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.primary.opacity(0.55))
            .shadow_md()
            .text_size(px(12.))
            .text_color(theme.foreground)
            .child(Icon::default().path("icons/file.svg").with_size(px(13.)).text_color(theme.muted_foreground))
            .child(div().max_w(px(200.)).truncate().child(self.0.clone()))
    }
}

/// Where what is out of the tree is held until it can no longer be
/// brought back (`emaki_core::fsops`).
pub(crate) fn fs_hold() -> PathBuf {
    emaki_core::paths::state_dir().join("held")
}

/// What is held and can no longer be reached goes to the system's
/// trash, and the places it stood in are removed.
pub(crate) fn fs_flush(held: Vec<PathBuf>) {
    for path in &held {
        let _ = crate::sys::trash_path(path);
    }
    if !held.is_empty() {
        emaki_core::fsops::Journal::tidy(&fs_hold());
    }
}

/// The journal a window starts with. What the window before it left
/// held, a quit or a crash ago, goes to the trash first: nothing knows
/// any more where it came from.
pub(crate) fn open_journal() -> emaki_core::fsops::Journal {
    let hold = fs_hold();
    fs_flush(emaki_core::fsops::Journal::leftovers(&hold));
    emaki_core::fsops::Journal::tidy(&hold);
    emaki_core::fsops::Journal::new(hold)
}

/// The paths that are under none of the others: a folder chosen takes
/// what is in it along.
pub(crate) fn tops_of(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| !paths.iter().any(|other| other != *p && p.starts_with(other))).cloned().collect()
}

pub(crate) fn path_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// What a move taken back or done again was, in words: of one file
/// by its name, of more by how many.
fn kind_words(kind: emaki_core::fsops::Kind, name: &str, n: usize) -> String {
    use emaki_core::fsops::Kind;
    match (kind, n) {
        (Kind::Made | Kind::Renamed, 1) => tf("making {name}", &[("name", &name)]),
        (Kind::Moved, 1) => tf("moving {name}", &[("name", &name)]),
        (Kind::Copied, 1) => tf("copying {name}", &[("name", &name)]),
        (Kind::Removed, 1) => tf("removing {name}", &[("name", &name)]),
        (Kind::Made | Kind::Renamed, n) => count(n, "making {n} item", "making {n} items"),
        (Kind::Moved, n) => count(n, "moving {n} item", "moving {n} items"),
        (Kind::Copied, n) => count(n, "copying {n} item", "copying {n} items"),
        (Kind::Removed, n) => count(n, "removing {n} item", "removing {n} items"),
    }
}

/// What an HTML file's pictures were drawn for: the file, its words (as
/// a hash), the width in points, and the screen's pixels to a point,
/// in hundredths.
pub(crate) type HtmlKey = (PathBuf, u64, u32, u32);

fn html_hash(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// A file shown as pages: a PDF's, or a Word document's.
fn drawn_pages(path: &Path, want_w: f32) -> Result<PdfDoc, String> {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("pptx") => pptx_pages(path, want_w),
        _ => pdf_pages(path, want_w),
    }
}

/// A PowerPoint deck's first slides as pictures, drawn by DeckCraft,
/// which is all Rust: a slide a page. Their words are not kept beside
/// them yet, so nothing on a slide is selected or found.
fn pptx_pages(path: &Path, want_w: f32) -> Result<PdfDoc, String> {
    use deckcraft_render::{render_slide, RenderOpts};
    let want_w = want_w.clamp(PDF_W_LEAST, PDF_W_MOST).round();
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > PDF_BYTES {
        return Err(t("This deck is too large to show here.").into());
    }
    let bytes = std::fs::read(path).map_err(|e| tf("Could not read it: {e}", &[("e", &e)]))?;
    let drawn = std::panic::catch_unwind(move || {
        let deck = deckcraft_pptx::import(&bytes).ok()?;
        let (w, h) = (deck.slide_size.width as f32, deck.slide_size.height as f32);
        let png = |shot: &deckcraft_render::Image| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, shot.to_png()));
        let mut pages = Vec::new();
        for ix in 0..deck.slides.len().min(PDF_PAGES) {
            let shot = render_slide(&deck, ix, &RenderOpts { scale: (want_w / w.max(1.)) as f64, ..Default::default() });
            let thumb = render_slide(&deck, ix, &RenderOpts { scale: (PDF_THUMB_W / w.max(1.)) as f64, ..Default::default() });
            pages.push(PdfPage { image: png(&shot), thumb: png(&thumb), px: (shot.width, shot.height), unit: (w, h), glyphs: 0..0 });
        }
        Some(PdfDoc { drawn_w: want_w, pages, total: deck.slides.len(), glyphs: Vec::new(), contents: Vec::new() })
    });
    match drawn {
        Ok(Some(doc)) if !doc.pages.is_empty() => Ok(doc),
        _ => Err(t("This deck could not be drawn.").into()),
    }
}

/// A PDF's first pages as pictures with their text, and how many pages
/// it has. Slow enough to be kept off the main thread. The renderer is
/// hayro, which is all Rust; a file it cannot read, or stops on, is
/// said so.
fn pdf_pages(path: &Path, want_w: f32) -> Result<PdfDoc, String> {
    let want_w = want_w.clamp(PDF_W_LEAST, PDF_W_MOST).round();
    use hayro::hayro_interpret::{interpret_page, Context, InterpreterCache, InterpreterSettings, TransformExt as _};
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > PDF_BYTES {
        return Err(t("This PDF is too large to show here.").into());
    }
    let bytes = std::fs::read(path).map_err(|e| tf("Could not read it: {e}", &[("e", &e)]))?;
    let drawn = std::panic::catch_unwind(move || {
        let pdf = Pdf::new(bytes).ok()?;
        let cache = hayro::RenderCache::new();
        let words = InterpreterCache::new();
        let all = pdf.pages();
        let (mut pages, mut glyphs) = (Vec::new(), Vec::<PdfGlyph>::new());
        for page in all.iter().take(PDF_PAGES) {
            let (w, h) = page.render_dimensions();
            let scale = (want_w / w.max(1.)).min(8.);
            let pixmap = hayro::render(page, &cache, &InterpreterSettings::default(), &hayro::RenderSettings::default(), &hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE });
            let px = (pixmap.width() as u32, pixmap.height() as u32);
            let png = pixmap.into_png().ok()?;
            let small = PDF_THUMB_W / w.max(1.);
            let thumb = hayro::render(page, &cache, &InterpreterSettings::default(), &hayro::RenderSettings::default(), &hayro::PixmapSettings { x_scale: small, y_scale: small, bg_color: WHITE }).into_png().ok()?;
            // The text, by the same reading of the page that drew it.
            let mut text = PdfText { out: Vec::new() };
            let mut context = Context::new(page.initial_transform(true).to_kurbo(), hayro::kurbo::Rect::new(0., 0., w as f64, h as f64), &words, page.xref(), InterpreterSettings::default());
            interpret_page(page, &mut context, &mut text);
            let from = glyphs.len();
            for (ix, mut g) in text.out.into_iter().enumerate() {
                // A new line where the baseline moves or the text goes
                // back; a space where there is room for one.
                g.gap = match glyphs.last().filter(|_| ix > 0) {
                    None => 2,
                    Some(was) if (g.base - was.base).abs() > was.em.max(g.em) * 0.5 || g.x0 < was.x0 - was.em => 2,
                    Some(was) if g.x0 - was.x1 > g.em * 0.18 => 1,
                    Some(_) => 0,
                };
                glyphs.push(g);
            }
            pages.push(PdfPage { image: std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png)), thumb: std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, thumb)), px, unit: (w, h), glyphs: from..glyphs.len() });
        }
        Some(PdfDoc { drawn_w: want_w, pages, total: all.len(), glyphs, contents: pdf_contents::read(&pdf) })
    });
    match drawn {
        Ok(Some(doc)) if !doc.pages.is_empty() => Ok(doc),
        _ => Err(t("This PDF could not be drawn.").into()),
    }
}

/// "Today", "Yesterday", or the date, for the outline's heads.
fn day_label(ts: &str) -> String {
    let Some(at) = emaki_core::build::parse_ts(ts) else { return String::new() };
    let d = at.with_timezone(&chrono::Local).date_naive();
    let today = chrono::Local::now().date_naive();
    if d == today {
        t("Today").into()
    } else if Some(d) == today.pred_opt() {
        t("Yesterday").into()
    } else {
        crate::format::date(&d, d.year() != today.year())
    }
}

/// A panel's head: its name, something straight after it, and something
/// at the right.
/// A change of branch that is waiting to be told where the changes not
/// yet committed go.
#[derive(Clone)]
pub(crate) struct BranchAsk {
    pub(crate) name: String,
    pub(crate) create: bool,
    /// The choice so far: leave them on the branch being left.
    pub(crate) leave: bool,
    /// The files whose changes would conflict on the branch gone to,
    /// once git has been asked; bringing them is offered only when
    /// there are none.
    pub(crate) fit: Option<Vec<String>>,
    /// Not a question but a refusal to read: its title and its words.
    pub(crate) stop: Option<(String, String)>,
    /// A new branch is made from this branch, not from the one checked
    /// out.
    pub(crate) base: Option<String>,
    /// That branch is brought up to the remote's first.
    pub(crate) update: bool,
    /// Of a pull refused: the files changed here that it would write
    /// over, listed under its words, with the stash offered.
    pub(crate) files: Vec<String>,
}

impl BranchAsk {
    pub(crate) fn stop(title: &str, words: String) -> Self {
        BranchAsk { name: String::new(), create: false, leave: false, fit: None, stop: Some((title.to_string(), words)), base: None, update: false, files: Vec::new() }
    }
}

/// The ground of a panel's row under the pointer. A panel is on the
/// sidebar's ground, and in a light window the theme's muted gray is all
/// but that same color, so the row takes a wash of the ink there.
/// Where the conversation's column stands in a pane `w` wide, with `a`
/// of room wanted at its left (the outline's handle, and as much of its
/// drawer as is out) and a seam's at its right: the column's left and
/// width, and the room the conversation's list leaves at its left and
/// right, inside which the column is centered. The column keeps the
/// pane's center while the margins hold what they must; past that it
/// moves right, then narrows.
pub(crate) fn column_in(w: f32, a: f32) -> (f32, f32, f32, f32) {
    let b = f32::from(SEAM_ROOM);
    let most = f32::from(crate::workbench::CONTENT_W);
    let c = most.min((w - a - b).max(0.));
    let left = ((w - c) / 2.).max(a).min((w - b - c).max(a));
    if w - a - b >= most {
        let h = left.min(w - left - c);
        (left, c, left - h, w - left - c - h)
    } else {
        (left, c, a, b)
    }
}

pub(crate) fn row_hover(theme: &gpui_component::Theme, dark: bool) -> Hsla {
    if dark {
        theme.foreground.opacity(0.08)
    } else {
        theme.foreground.opacity(0.07)
    }
}

fn panel_head(label: &'static str, after: Option<AnyElement>, right: Option<AnyElement>, theme: &gpui_component::Theme) -> impl IntoElement {
    h_flex()
        .h(HEAD_H)
        .flex_shrink_0()
        .px(px(14.))
        .items_center()
        .bg(theme.muted.opacity(0.3))
        .border_t_1()
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(11.))
        .gap(px(10.))
        .child(div().flex_shrink_0().font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(label))
        .children(after)
        .child(div().flex_1())
        .children(right)
}

impl Workbench {
    /// The folder whose files the panel shows: the session's own.
    /// A remote computer's folder is its copy here, which this starts
    /// (`remote_files`): the panel reads it as any folder, and what is
    /// done in it is done there.
    pub(crate) fn files_root(&self) -> Option<PathBuf> {
        let d = self.detail.as_ref()?;
        let cwd = match self.selected_ref().map(|r| r.folder().to_string()).filter(|f| !f.is_empty()) {
            Some(f) => f,
            None => d.session.cwd.clone(),
        };
        if emaki_core::remote::is_remote(&cwd) {
            return emaki_core::remote_files::open(&cwd);
        }
        (!cwd.is_empty()).then(|| PathBuf::from(cwd))
    }

    /// Which of the two panels is drawn: (files, outline). The files
    /// panel stands at the conversation's left, and the outline at the
    /// left of the conversation's own pane, in the rendered layout.
    pub(crate) fn panels_shown(&self) -> (bool, bool) {
        if self.page != Page::Session || self.detail.is_none() {
            return (false, false);
        }
        (self.files_on, self.outline_drawn())
    }

    /// Whether the outline is drawn on a conversation: asked for, and
    /// the layout the rendered one, whose rounds it is a list of. A panel
    /// beside another app has none.
    pub(crate) fn outline_drawn(&self) -> bool {
        self.outline_on && !self.cli_shown() && !crate::beside::on()
    }

    /// A panel's button or key was pressed: the files panel's, or the
    /// outline's. The one showing goes, and one away comes. The outline
    /// has nothing to show in the CLI layout, where its button is put away.
    pub(crate) fn toggle_panel(&mut self, files: bool, cx: &mut Context<Self>) {
        if files {
            self.panel_go(!self.files_on, cx);
        } else if !self.cli_shown() {
            self.outline_show(!self.outline_on, cx);
        }
    }

    /// Which of the side panels asked for do not fit beside the
    /// conversation in `room`, the content's width with the sidebar
    /// away: each from the top of the rank down takes its least while
    /// the conversation keeps its own (`CONVERSATION_MIN`), and those left over
    /// do not fit. The one at the top always fits: a panel asked for is
    /// shown, whatever else gives way, and in the narrowest window the
    /// conversation is what is left (`main::MIN_W` keeps that at least
    /// `CONVERSATION_MIN`). Beside a conversation only.
    ///
    /// Also the least the ones that fit take of the row together.
    pub(crate) fn sides_fit(&self, room: Pixels) -> (Vec<Side>, Pixels) {
        let (mut unfit, mut fits) = (Vec::new(), px(0.));
        if self.page != Page::Session || self.detail.is_none() {
            return (unfit, fits);
        }
        for side in self.side_rank.into_iter().filter(|s| self.side_wanted(*s)) {
            if fits == px(0.) || CONVERSATION_MIN + fits + side.least() <= room {
                fits += side.least();
            } else {
                unfit.push(side);
            }
        }
        (unfit, fits)
    }

    /// Whether a side panel is asked for, whether or not it fits.
    pub(crate) fn side_wanted(&self, side: Side) -> bool {
        match side {
            Side::File => self.file_view.is_some(),
            Side::Left => self.files_on,
            Side::Outline => self.outline_drawn(),
            Side::Term => self.side_term,
        }
    }

    /// A side panel was asked for: it is the last to give its room up,
    /// and the others that no longer fit beside it go.
    pub(crate) fn side_asked(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side_used(side);
        self.fit_sides(false, cx);
    }

    /// A side panel was opened or used: it is the last to give its room
    /// up.
    pub(crate) fn side_used(&mut self, side: Side) {
        if self.side_rank[0] != side {
            let mut rank = vec![side];
            rank.extend(self.side_rank.iter().copied().filter(|s| *s != side));
            self.side_rank.copy_from_slice(&rank);
        }
    }

    /// A press in a side panel: it is used, and keeps its room longest.
    /// What the press does is the panel's own; this only ranks it.
    pub(crate) fn side_pressed(&mut self, at: Point<Pixels>) {
        let (files, outline) = self.panels_shown();
        let side = if self.term_panel_bounds().is_some_and(|b| b.contains(&at)) {
            Side::Term
        } else if self.file_pane_bounds().is_some_and(|b| b.contains(&at)) {
            Side::File
        } else if files && self.files_scroll.bounds().contains(&at) {
            Side::Left
        } else if outline && self.outline_scroll.bounds().contains(&at) {
            Side::Outline
        } else {
            return;
        };
        self.side_used(side);
    }

    /// The side panels that do not fit go, by their rank: the files
    /// panel, the outline and the terminal are put away as their buttons
    /// put them away, and the file shown is only not drawn (`fold_file`),
    /// so what is not saved in it stays. `held`: put away for the
    /// window's width, so they come back when it is wide enough again
    /// (`side_away`).
    pub(crate) fn fit_sides(&mut self, held: bool, cx: &mut Context<Self>) {
        for side in self.sides_fit(self.view_w - crate::workbench::frame()).0 {
            match side {
                Side::Left => self.panel_go(false, cx),
                Side::Outline => self.outline_show(false, cx),
                Side::Term => self.term_go(false, cx),
                Side::File => continue,
            }
            if held {
                self.side_away.push(side);
            }
        }
    }

    /// Whether a side panel put away for the window's width fits again in
    /// `room`, `FOLD_SLACK` past its least: beside every side panel asked
    /// for, the file not drawn too, so what comes back is not put away
    /// again for one above it in the rank.
    pub(crate) fn sides_back(&self, room: Pixels) -> bool {
        if self.page != Page::Session || self.detail.is_none() {
            return false;
        }
        let wanted = self.side_rank.into_iter().filter(|s| self.side_wanted(*s)).fold(px(0.), |a, s| a + s.least());
        self.side_away.iter().any(|s| CONVERSATION_MIN + wanted + s.least() + crate::workbench::FOLD_SLACK <= room)
    }

    /// The side panels put away for the window's width that fit again in
    /// `room` come back, the highest in their rank first. Coming back is
    /// not a use: the rank stays as it was.
    pub(crate) fn side_away_back(&mut self, room: Pixels, cx: &mut Context<Self>) {
        let rank = self.side_rank;
        for side in rank {
            if !self.side_away.contains(&side) {
                continue;
            }
            let wanted = rank.into_iter().filter(|s| self.side_wanted(*s)).fold(px(0.), |a, s| a + s.least());
            if CONVERSATION_MIN + wanted + side.least() + crate::workbench::FOLD_SLACK > room {
                continue;
            }
            match side {
                Side::Left => self.panel_go(true, cx),
                Side::Outline => self.outline_show(true, cx),
                _ => self.term_go(true, cx),
            }
        }
        self.side_rank = rank;
    }

    /// The files panel comes or goes, and the change is drawn.
    pub(crate) fn panel_go(&mut self, to: bool, cx: &mut Context<Self>) {
        let from = self.files_on;
        if from == to {
            return;
        }
        self.side_away.retain(|s| *s != Side::Left);
        self.files_on = to;
        if to {
            self.side_asked(Side::Left, cx);
        }
        self.panel_anim = Some((from, to, std::time::Instant::now(), self.panel_anim.map(|(_, _, _, n)| n + 1).unwrap_or(0)));
        self.save_ui(true);
        cx.notify();
        if from {
            // The panel left is drawn while it goes: once more when it has.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(crate::workbench::PANEL_ANIM + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// The outline comes or goes, and the change is drawn.
    pub(crate) fn outline_show(&mut self, to: bool, cx: &mut Context<Self>) {
        if self.outline_on == to || crate::beside::on() {
            return;
        }
        self.side_away.retain(|s| *s != Side::Outline);
        let was = self.outline_drawn();
        self.outline_on = to;
        if to {
            self.side_asked(Side::Outline, cx);
        }
        self.outline_changed(was);
        self.save_ui(true);
        cx.notify();
    }

    /// Whether the outline is drawn may have changed, from `was`, by its
    /// button: the change is drawn, and what goes is drawn once more when
    /// it has.
    pub(crate) fn outline_changed(&mut self, was: bool) {
        let now = self.outline_drawn();
        if was == now {
            return;
        }
        self.outline_at = None;
        self.outline_anim = Some((was, now, std::time::Instant::now(), self.outline_anim.map(|(_, _, _, n)| n + 1).unwrap_or(0)));
    }

    /// The files panel's button at the top strip's left end: its icon
    /// alone, with the accent's line under it while the panel shows, as
    /// the shell terminal's is at the right end.
    pub(crate) fn panel_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // A panel beside another app with no room for the files has no
        // button for them.
        if crate::beside::on() && self.view_w < CONVERSATION_MIN + PANEL_MIN {
            return Vec::new();
        }
        let on = self.files_on;
        let (was, serial) = self.panel_anim.map(|(from, _, at, n)| (crate::workbench::pressed_from(from, on, at), n + 1)).unwrap_or((on, 0));
        vec![self.toggle_button("panel-files", "icons/tree-view.svg", &crate::shortcuts::keyed(t("Files (⌘⇧F)"), "files"), self.session_showing(), (was, on, serial), Rc::new(|this, _, cx| this.toggle_panel(true, cx)), cx)]
    }

    /// How far the outline's drawer is out, from 0 to 1, as it slides.
    pub(crate) fn outline_out(&self) -> f32 {
        match self.outline_anim {
            Some((from, to, at, _)) if from != to && at.elapsed() < crate::workbench::PANEL_ANIM => {
                let p = ease_out_quint()(at.elapsed().as_secs_f32() / crate::workbench::PANEL_ANIM.as_secs_f32());
                if to { p } else { 1. - p }
            }
            _ if self.outline_on && !crate::beside::on() => 1.,
            _ => 0.,
        }
    }

    /// The room the conversation's list leaves at its left and right in
    /// a pane `w` wide, so its column stands where `column_in` puts it
    /// beside the outline's drawer as far out as it is.
    pub(crate) fn conv_room(&self, w: f32) -> (f32, f32) {
        if w <= 0. {
            return (0., 0.);
        }
        let d = (f32::from(self.outline_w_now()) * self.outline_out()).round();
        let (_, _, s, r) = column_in(w, f32::from(SEAM_ROOM) + d);
        if self.outline_right() { (r, s) } else { (s, r) }
    }

    /// How much of a margin's seam shows, 0 to 1, as it fades with the
    /// pointer: the left margin's is `0`, the right's `1`.
    fn margin_seen(&self, side: usize) -> f32 {
        let (to, at, from) = self.margin_fade[side];
        let p = ease_out_quint()((at.elapsed().as_secs_f32() / SEAM_FADE.as_secs_f32()).min(1.));
        from + (if to { 1. } else { 0. } - from) * p
    }

    /// The pointer moved, anywhere in the window: a margin's seam fades in
    /// while it is over that margin, and out once it has left.
    pub(crate) fn margin_hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.margin_at = Some(at);
        self.bar_up_seen = self.bar_drawn();
        let b = self.conv_bounds.get();
        let inside = self.page == Page::Session && self.detail.is_some() && b.contains(&at);
        // The edges are the outline's side first: with the outline at the
        // right, the pointer is read across the pane mirrored.
        let x = f32::from(at.x - b.origin.x);
        let x = if self.outline_right() { f32::from(b.size.width) - x } else { x };
        let inside = inside && f32::from(at.y - b.origin.y) <= self.margin_foot;
        // While the conversation scrolls, by its bar held or by the
        // wheel, no seam shows, so none takes a press (`scrolling`).
        let inside = inside && !self.scrolling(at);
        let [l_far, l_seam, l_in] = self.margin_edges;
        let [r_in, r_seam, r_far] = self.margin_edges_r;
        // On the column's side of a seam, it shows where no words are drawn
        // near the pointer.
        let clear = !self.margin_words || !self.words_at.borrow().iter().any(|w| w.dilate(px(SEAM_CLEAR)).contains(&at));
        let over = [inside && x >= l_far && (x < l_seam || (x < l_in && clear)), inside && x <= r_far && (x > r_seam || (x > r_in && clear))];
        self.seams_show(over, cx);
    }

    /// The area whose right edge holds the scroll bar the seams keep
    /// away from: the conversation's list, or in the CLI layout the agent
    /// terminal's room, whose bar stands at the same edge of the pane.
    fn bar_room(&self) -> Bounds<Pixels> {
        if self.cli_shown() { self.agent_view.room.get() } else { self.list_bounds.get() }
    }

    /// Whether the conversation is being scrolled, or about to be, with
    /// the pointer at `at`: its scroll bar held, from the press on it
    /// until the button is let go wherever the pointer has gone
    /// (`bar_held`); the pointer on the bar while the bar shows, at the
    /// pane's right edge; or the wheel moving it. The seams keep away
    /// for all of it, so a press on the bar is the bar's: dragged, the
    /// pointer leaves the bar's strip, and the seam came back under it.
    /// A bar faded takes no press, and its strip shows a seam as any
    /// other place does.
    pub(crate) fn scrolling(&self, at: Point<Pixels>) -> bool {
        let list = self.bar_room();
        let on_bar = self.bar_drawn() && list.contains(&at) && at.x >= list.right() - gpui_base::SCROLLBAR_WIDTH;
        let wheeling = self.content_wheel_at.is_some_and(|t| t.elapsed() < crate::workbench::SCROLL_REST);
        self.bar_held || on_bar || wheeling
    }

    /// Whether the bar in use is drawn, as it said at its last paint:
    /// the agent terminal's in the CLI layout, else the conversation's.
    fn bar_drawn(&self) -> bool {
        if self.cli_shown() { self.term_bar_up.get() } else { self.list_bar_up.get() }
    }

    /// The pointer pressed: on the conversation's scroll bar, the bar is
    /// held until the button is let go, and the seams go.
    pub(crate) fn bar_press(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let list = self.bar_room();
        if self.page == Page::Session && list.contains(&at) && at.x >= list.right() - gpui_base::SCROLLBAR_WIDTH {
            self.bar_held = true;
            self.seams_show([false, false], cx);
        }
    }

    /// The button let go: a held bar is let go, and the seams are as the
    /// pointer has them now.
    pub(crate) fn bar_release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.bar_held) {
            self.margin_hover(at, cx);
        }
    }

    /// Each seam showing or not, fading to it from where it is.
    pub(crate) fn seams_show(&mut self, over: [bool; 2], cx: &mut Context<Self>) {
        for side in 0..2 {
            if self.margin_fade[side].0 != over[side] {
                let from = self.margin_seen(side);
                self.margin_fade[side] = (over[side], std::time::Instant::now(), from);
                cx.notify();
            }
        }
    }

    /// The conversation pane's margins, over a layout `w` wide and `h`
    /// tall that is `cli` of the way to the CLI layout, the rendered one
    /// `slide` off its place as the two trade places. At the column's
    /// left, in the rendered layout only, the outline in a drawer that
    /// slides out from behind the column, and its seam; at the column's
    /// right, the layout's seam, whose knob's icon is the layout it goes
    /// to. The two layouts' columns are one, so the right seam stays
    /// where it is at a change. Each seam shows while the pointer is in
    /// its margin, and ends above the composer, in the CLI layout too.
    pub(crate) fn render_margins(&mut self, w: f32, h: f32, cli: f32, slide: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if w <= 0. {
            return Vec::new();
        }
        let theme = cx.theme().clone();
        // The bar came or went under a pointer standing still: the seams
        // are looked at again, as a move of the pointer would.
        if self.bar_drawn() != self.bar_up_seen {
            if let Some(at) = self.margin_at {
                self.margin_hover(at, cx);
            }
        }
        let out = self.outline_out();
        let d = (f32::from(self.outline_w_now()) * out).round();
        // Worked out with the outline's margin at the left, and drawn
        // across the pane mirrored when it is at the right (`flip`).
        let mirrored = self.outline_right();
        let flip = |x: f32| if mirrored { w - x } else { x };
        let (left, c, _, _) = column_in(w, f32::from(SEAM_ROOM) + d);
        let right = left + c;
        let seam_l = left - d;
        // Where the pointer shows each seam: from `SEAM_NEAR` out from it
        // to as far into the column as words can stand off at that side;
        // with the drawer out, the outline's rows are words, and only the
        // seam's own reach is left on that side.
        let band = SEAM_PAD + crate::transcript::REPLY_INSET * (c - 2. * SEAM_PAD);
        let rendered = cli < 0.5;
        self.margin_words = rendered;
        self.margin_edges = if cli < 1. {
            let inner = if out > 0.5 { seam_l + SEAM_IN } else { left + band };
            [seam_l - SEAM_NEAR, seam_l, inner]
        } else {
            [-1.; 3]
        };
        // In the CLI layout, from the screen's side it shows where its own
        // reach begins, so it lights as it shows.
        self.margin_edges_r = [if rendered { right - band } else { right - SEAM_IN }, right, right + SEAM_NEAR];
        let seen = [self.margin_seen(0), self.margin_seen(1)];
        if (out > 0. && out < 1.) || self.margin_fade.iter().any(|(_, at, _)| at.elapsed() < SEAM_FADE) {
            window.request_animation_frame();
        }
        // Where the seams end: above the composer, as far up from the
        // pane's foot as it was last drawn.
        let end = (h - self.seam_foot - SEAM_GAP).max(SEAM_TOP + KNOB * 2.);
        self.margin_foot = end + SEAM_GAP;
        let mid = (SEAM_TOP + end) / 2.;
        let dark = theme.mode.is_dark();
        let accent = theme.primary;
        let mut els = Vec::new();

        // The outline, moving and fading with the rendered layout: a card
        // in the margin, rounded at every corner as the composer is, set a
        // little off the column, and ending where the seams do, above the
        // composer. It comes out from under its edge by the column.
        let shown = 1. - cli;
        if shown > 0. && d > DRAWER_GAP {
            self.outline_drawer_h = end - SEAM_TOP;
            let body = self.render_outline_panel(cx);
            els.push(
                div()
                    .absolute()
                    .top(px(SEAM_TOP + slide.1))
                    .h(px(end - SEAM_TOP))
                    .left(px(if mirrored { flip(left - DRAWER_GAP) } else { left - d } + slide.0))
                    .w(px(d - DRAWER_GAP))
                    .overflow_hidden()
                    // Its rows go with its outer edge, the right one when
                    // it is at the right.
                    .flex()
                    .when(mirrored, |d| d.justify_end())
                    .rounded(px(DRAWER_R))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .occlude()
                    .opacity(shown)
                    .child(body)
                    .into_any_element(),
            );
        }
        // A seam: a line down the column's edge that fades in at its top
        // and out at its foot, and a knob halfway down holding its icons,
        // both in the accent while the pointer is on it. `at_left` is the
        // outline's, whose reach out of the column is at its left.
        // `inset` draws its line in from both ends by that much: the
        // outline's, on the drawer's edge, keeps to the edge's straight
        // run between its rounded corners.
        // `live` is whether it is showing for the pointer: a seam that is
        // not takes no pointer and no press, so what is under it does.
        let live = [self.margin_fade[0].0, self.margin_fade[1].0];
        let seam = |id: &'static str, group: &'static str, words: &str, x: f32, at_left: bool, inset: f32, live: bool, icons: Vec<AnyElement>, cx: &mut Context<Self>| {
            let words: SharedString = words.to_string().into();
            let (reach_l, reach_r) = if at_left { (SEAM_OUT, SEAM_IN) } else { (SEAM_IN, SEAM_OUT) };
            let fade = |down: bool, len: f32| {
                let (a, b) = if down { (accent.opacity(0.), accent) } else { (accent, accent.opacity(0.)) };
                div().w_full().h(px(len)).flex_shrink_0().bg(linear_gradient(180., linear_color_stop(a, 0.), linear_color_stop(b, 1.)))
            };
            // The line stops at the knob and goes on under it: a fade's
            // opacity reaches each element by itself, so a line running
            // behind the knob showed through it while the two faded.
            let knob_top = mid - SEAM_TOP - KNOB / 2.;
            let piece = |top: f32, len: f32| v_flex().absolute().top(px(top)).h(px(len.max(0.))).left(px(reach_l - 1.)).w(px(2.)).overflow_hidden().opacity(0.4).group_hover(group, |s| s.opacity(0.85));
            let above = piece(inset, knob_top - inset).child(fade(true, 24.)).child(div().w_full().flex_1().bg(accent));
            let below = piece(knob_top + KNOB, end - SEAM_TOP - inset - knob_top - KNOB).child(div().w_full().flex_1().bg(accent)).child(fade(false, 40.));
            // The tooltip is the knob's, so it stands beside the knob and
            // not at the top of a seam the pane's height.
            let knob = div()
                .id(SharedString::from(format!("{id}-knob")))
                .absolute()
                .left(px(reach_l - KNOB / 2.))
                .top(px(knob_top))
                .size(px(KNOB))
                .rounded_full()
                .overflow_hidden()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .shadow(vec![BoxShadow { color: gpui::black().opacity(if dark { 0.35 } else { 0.08 }), offset: point(px(0.), px(1.)), blur_radius: px(4.), spread_radius: px(0.), inset: false }])
                .text_color(theme.muted_foreground)
                .group_hover(group, |s| s.border_color(accent).text_color(accent))
                .when(live, |d| d.managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx)))
                .children(icons);
            div()
                .id(id)
                .group(group)
                .absolute()
                .top(px(SEAM_TOP))
                .h(px(end - SEAM_TOP))
                .left(px(x - reach_l))
                .w(px(reach_l + reach_r))
                // The wheel goes through to the conversation under it.
                .when(live, |d| d.cursor_pointer().block_mouse_except_scroll().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.press_taken = true)))
                .child(above)
                .child(below)
                .child(knob)
        };
        // An icon in a knob, `dx` and `dy` from its place, and how much of
        // it shows: the two in a knob trade places as it turns.
        let icon = |icon: Icon, dx: f32, dy: f32, o: f32| div().absolute().left(px((KNOB - 2. - 14.) / 2. + dx)).top(px((KNOB - 2. - 14.) / 2. + dy)).opacity(o).child(icon.with_size(px(14.))).into_any_element();

        // The outline's, at the drawer's outer edge as it slides.
        if shown > 0. && !crate::beside::on() {
            let icons = vec![
                icon(Icon::default().path("icons/list-bullets.svg"), if mirrored { 6. } else { -6. } * out, 0., 1. - out),
                icon(Icon::new(if mirrored { IconName::ChevronLeft } else { IconName::ChevronRight }), if mirrored { -6. } else { 6. } * (1. - out), 0., out),
            ];
            els.push(
                seam("outline-seam", "outline-seam", &crate::shortcuts::keyed(t("Outline (⌘⇧O)"), "outline"), flip(seam_l) + slide.0, !mirrored, out * (DRAWER_R + 8.), live[0], icons, cx)
                    .mt(px(slide.1))
                    .opacity(seen[0] * shown)
                    .when(live[0], |el| el.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.toggle_panel(false, cx);
                    })))
                    .into_any_element(),
            );
        }

        // The layout's: at a change the icon leaves upward as the other
        // rises into its place.
        let possible = self.cli_possible();
        let icons = vec![
            icon(Icon::default().path("icons/square-terminal.svg"), 0., -8. * cli, 1. - cli),
            icon(Icon::default().path("icons/messages.svg"), 0., 8. * (1. - cli), cli),
        ];
        els.push(
            seam("layout-seam", "layout-seam", &crate::shortcuts::keyed(if cli < 0.5 { t("CLI Layout (⌘⇧L)") } else { t("Rendered Layout (⌘⇧L)") }, "layout"), flip(right), mirrored, 0., live[1], icons, cx)
                .opacity(seen[1] * if possible { 1. } else { 0.45 })
                .when(possible && live[1], |el| {
                    el.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.toggle_layout(window, cx);
                    }))
                })
                .into_any_element(),
        );
        els
    }

    /// Whether the files panel was showing until a moment ago and is
    /// now put away: drawn for the moment it takes to go.
    pub(crate) fn panel_leaving(&self) -> bool {
        if self.page != Page::Session || self.detail.is_none() {
            return false;
        }
        matches!(self.panel_anim, Some((true, false, at, _)) if at.elapsed() < crate::workbench::PANEL_ANIM)
    }

    /// Whether the outline was drawn until a moment ago and no longer is.
    pub(crate) fn outline_leaving(&self) -> bool {
        if self.page != Page::Session || self.detail.is_none() {
            return false;
        }
        matches!(self.outline_anim, Some((true, false, at, _)) if at.elapsed() < crate::workbench::PANEL_ANIM)
    }

    /// A panel as it arrives and as it goes: it widens from nothing and
    /// fades in, and put away it narrows and fades out. `anim` is the
    /// panel's last change and `w` its width. Drawn off the change's own
    /// clock on a box with no id: an animation inside the panel is kept by
    /// the ids above it, and one keyed on the change's number gave every
    /// element in the panel a new id at each change, so what plays once
    /// in it played again (`docs/design.md`, A motion keeps no id).
    fn panel_in(anim: Option<(bool, bool, std::time::Instant, u32)>, w: Pixels, el: Div) -> AnyElement {
        let play = anim.filter(|(from, to, at, _)| from != to && at.elapsed() < crate::workbench::PANEL_ANIM).map(|(_, to, at, _)| (to, at));
        let d = div().h_full().flex_shrink_0().overflow_hidden().child(el);
        match play {
            Some((comes, at)) => {
                let t = Workbench::amount_of(comes, crate::workbench::run(at, crate::workbench::PANEL_ANIM).0);
                d.w((w * t).round()).opacity(t).child(crate::workbench::next_frame()).into_any_element()
            }
            None => d.into_any_element(),
        }
    }

    // -- the panel's edge ---------------------------------------------------

    /// Where the panel begins: after the sidebar when that is beside the
    /// content.
    fn panel_left(&self) -> Pixels {
        self.content_left()
    }

    /// A place across the row of side panels as it is drawn, from one
    /// worked out with the files panel at the left: the row is mirrored
    /// when the files panel stands at the right. Its own inverse, so a
    /// pointer's place is read back the same way.
    pub(crate) fn row_x(&self, x: Pixels) -> Pixels {
        if self.files_right() { self.content_left() + self.view_w - crate::workbench::frame() - x } else { x }
    }

    /// The widest the panel may be dragged: the conversation keeps
    /// `CONVERSATION_MIN` beside it, and the other panels their least.
    fn panel_max(&self) -> Pixels {
        let term = if self.term_panel_shown() { crate::term_panel::TERM_MIN } else { px(0.) };
        PANEL_MAX.min(self.pane_w - CONVERSATION_MIN - term - self.file_pane_least() - self.outline_least()).max(PANEL_MIN)
    }

    /// What the files panel takes of the row as drawn, none when it is away.
    pub(crate) fn left_w(&self) -> Pixels {
        if self.panels_shown().0 { self.panel_w_now() } else { px(0.) }
    }

    /// The least the outline takes of the row, none when it is away.
    pub(crate) fn outline_least(&self) -> Pixels {
        if self.panels_shown().1 { OUTLINE_MIN } else { px(0.) }
    }

    /// Whether the file's pane is drawn.
    pub(crate) fn file_pane_shown(&self) -> bool {
        self.file_view.is_some() && self.page == Page::Session && self.detail.is_some() && !self.fold_file
    }

    /// The least the file's pane takes of the row, none when it is away.
    pub(crate) fn file_pane_least(&self) -> Pixels {
        if self.file_pane_shown() { FILE_MIN } else { px(0.) }
    }

    /// Where the file's pane begins: after the files panel.
    fn file_pane_left(&self) -> Pixels {
        self.panel_left() + self.left_w()
    }

    /// The pane's width as drawn: what it was dragged to, less when the
    /// conversation would be left with too little. It gives way before
    /// the terminal and the panel at its left do. Enlarged, it is the
    /// conversation's room as well, and on the way there or back it is
    /// between the two.
    pub(crate) fn file_pane_w(&self) -> Pixels {
        let term = if self.term_panel_shown() { self.term_panel_w() } else { px(0.) };
        let all = self.view_w - self.file_pane_left() - term;
        let own = self.file_w.min(all - CONVERSATION_MIN - self.outline_least()).max(FILE_MIN);
        let t = self.file_big_t();
        (own + (all.max(own) - own) * t).round()
    }

    /// How far the pane is toward the conversation's room: none as it
    /// usually stands, all of it enlarged.
    fn file_big_t(&self) -> f32 {
        let t = match self.file_big_at.map(|at| at.elapsed().as_secs_f32() / FILE_ANIM.as_secs_f32()) {
            Some(t) if t < 1. => ease_out_quint()(t),
            _ => 1.,
        };
        if self.file_big { t } else { 1. - t }
    }

    /// Whether the file has the conversation's room, all of it: the
    /// conversation is not drawn then.
    pub(crate) fn file_over(&self) -> bool {
        self.file_big && self.file_pane_shown() && self.file_big_t() >= 1.
    }

    /// The pane's enlarge button: the file takes the conversation's room,
    /// and gives it back at the next press or when it is closed.
    pub(crate) fn file_enlarge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_big = !self.file_big;
        self.file_big_at = Some(std::time::Instant::now());
        // The caret goes back to the composer with its room.
        if !self.file_big && self.file_focus.is_focused(window) {
            let composer = self.composer.read(cx).focus_handle(cx);
            window.focus(&composer, cx);
        }
        cx.notify();
    }

    /// The conversation beside the file's pane: as it is, or, while the
    /// pane is on its way over it or back, at the width it has beside the
    /// pane, cut by the pane's edge and fading, so nothing in it is laid
    /// out again a frame at a time. None under a pane that has its room.
    pub(crate) fn beside_file(&self, conversation: Div) -> Option<AnyElement> {
        let t = if self.file_pane_shown() { self.file_big_t() } else { 0. };
        if t <= 0. {
            return Some(conversation.into_any_element());
        }
        if t >= 1. {
            return None;
        }
        let term = if self.term_panel_shown() { self.term_panel_w() } else { px(0.) };
        let all = self.view_w - self.file_pane_left() - term;
        let own = self.file_w.min(all - CONVERSATION_MIN - self.outline_least()).max(FILE_MIN);
        Some(div().flex_1().min_w_0().h_full().overflow_hidden().opacity(1. - t).child(conversation.flex_none().w((all - own).max(px(0.)))).into_any_element())
    }

    /// The pane's edge follows the pointer while it is held.
    pub(crate) fn file_drag_to(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            if std::mem::take(&mut self.file_drag) {
                self.save_ui(true);
            }
            return;
        }
        let term = if self.term_panel_shown() { crate::term_panel::TERM_MIN } else { px(0.) };
        let left = self.file_pane_left();
        let w = (self.row_x(e.position.x) - left).clamp(FILE_MIN, (self.view_w - left - term - CONVERSATION_MIN - self.outline_least()).max(FILE_MIN));
        if w != self.file_w {
            self.file_w = w;
            cx.notify();
        }
    }

    /// The width of the changed files' column as drawn: what it was
    /// dragged to, less in a narrower sheet.
    pub(crate) fn changes_w_now(&self) -> Pixels {
        let most = (self.changes_sheet.get().size.width - CHANGES_LINES_MIN).max(CHANGES_LIST_MIN);
        self.changes_w.clamp(CHANGES_LIST_MIN, most)
    }

    /// The divider beside the changed files follows the pointer.
    pub(crate) fn changes_drag_to(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.changes_drag_end();
            cx.notify();
            return;
        }
        self.changes_w = e.position.x - self.changes_sheet.get().left();
        self.changes_w = self.changes_w_now();
        cx.notify();
    }

    pub(crate) fn changes_drag_end(&mut self) {
        if std::mem::take(&mut self.changes_drag) {
            self.save_ui(true);
        }
    }

    /// The divider beside the changed files, or the commits: where a
    /// drag and a double click are taken, as on every other divider.
    /// With it, what says where the sheet's columns stand.
    pub(crate) fn changes_grip(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let sheet = self.changes_sheet.clone();
        let place = canvas(move |b, _, _| sheet.set(b), |_, _, _, _| {}).absolute().size_full().into_any_element();
        let line = cx.theme().primary.opacity(0.55);
        let held = self.changes_drag;
        let grip = div()
            .id("changes-grip")
            .group("changes-grip")
            .absolute()
            .top_0()
            .bottom_0()
            .left(self.changes_w_now() - PANEL_GRIP / 2.)
            .w(PANEL_GRIP)
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    if ev.click_count == 2 {
                        this.changes_drag = false;
                        this.changes_fit_wanted = true;
                    } else {
                        this.changes_drag = true;
                    }
                    swallow_click(window, cx);
                    cx.notify();
                }),
            )
            .child(div().absolute().top_0().h_full().left(PANEL_GRIP / 2. - px(1.5)).w(px(2.)).when(held, |d| d.bg(line)).group_hover("changes-grip", move |s| s.bg(line)))
            .into_any_element();
        [place, grip]
    }

    /// The width a double click on that divider goes to: the longest
    /// path in the list, as it would be laid out, or as much of it as
    /// leaves the lines their room.
    pub(crate) fn changes_fit(&self, window: &Window, cx: &App) -> Pixels {
        let Some(c) = &self.changes else { return CHANGES_LIST_W };
        // What is around the words (`PATH_CHROME`), and a little air.
        let widest = if c.history {
            // The history's column is the commits', each row's inset and
            // padding on both sides; in a window where the commit's
            // files stand under them, theirs too.
            let commits = self.history_commits_w(window, cx) + 12. + 20. + 1. + 8.;
            let files = if self.history_wide() { 0. } else { self.history_paths_w(window, cx) + PATH_CHROME + 8. };
            commits.max(files)
        } else {
            self.change_rows().iter().filter_map(|i| self.tree.changed.get(*i)).map(|(p, _)| list_words_w(&self.change_words(p, &c.root), FontWeight::NORMAL, window, cx) + PATH_CHROME + TICK_CHROME + 8.).fold(0f32, f32::max)
        };
        let most = (self.changes_sheet.get().size.width * 0.6).max(CHANGES_LIST_MIN);
        px(widest.ceil()).clamp(CHANGES_LIST_MIN, most)
    }

    /// Where a divider's strip begins for its line at `x`: centered on
    /// the line, or beside a page the system's web view shows (`html_web`)
    /// where it would reach over it. The page is drawn over the window
    /// and takes a press there for itself: the half of the strip over it
    /// lit under the pointer and showed the arrows, and a drag from it
    /// selected the page's words and moved no edge.
    fn grip_left(&self, x: Pixels) -> Pixels {
        let left = x - PANEL_GRIP / 2.;
        let Some(page) = self.html_web.as_ref().and_then(|web| web.placed_at()).filter(|p| p.size.width > px(2.)) else { return left };
        if left < page.right() && x >= page.right() - px(1.) {
            page.right().max(left)
        } else if left + PANEL_GRIP > page.left() && x <= page.left() + px(1.) {
            (page.left() - PANEL_GRIP).min(left)
        } else {
            left
        }
    }

    /// The strip over the pane's right edge, lit under the pointer; a
    /// double click puts the width back.
    pub(crate) fn render_file_grip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.file_pane_shown() || self.file_big {
            return None;
        }
        let line = cx.theme().primary.opacity(0.55);
        let held = self.file_drag;
        let x = self.row_x(self.file_pane_left() + self.file_pane_w());
        Some(
            div()
                .id("file-grip")
                .group("file-grip")
                .absolute()
                .top(crate::workbench::TITLEBAR_H)
                .bottom(crate::workbench::frame())
                .left(self.grip_left(x))
                .w(PANEL_GRIP)
                .occlude()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        if ev.click_count == 2 {
                            this.file_drag = false;
                            this.file_w = FILE_W;
                            this.save_ui(true);
                        } else {
                            this.file_drag = true;
                        }
                        swallow_click(window, cx);
                        cx.notify();
                    }),
                )
                .child(div().absolute().top_0().h_full().left(x - self.grip_left(x) - px(1.5)).w(px(2.)).when(held, |d| d.bg(line)).group_hover("file-grip", move |s| s.bg(line))),
        )
    }

    /// The files panel's width as drawn: what it was dragged to, less
    /// when the conversation would be left with too little (the window
    /// narrowed, the terminal opened). The terminal gives way first, down
    /// to its least, then this panel.
    pub(crate) fn panel_w_now(&self) -> Pixels {
        self.panel_w.min(self.panel_max())
    }

    /// The files panel's edge follows the pointer while it is held,
    /// between the least and the most; well under the least the panel is
    /// put away, and brought back out in the same drag it is there again.
    /// As the sidebar's edge does it.
    pub(crate) fn panel_drag_to(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.panel_drag {
            return;
        }
        if e.pressed_button != Some(MouseButton::Left) {
            self.panel_drag_end();
            return;
        }
        let w = self.row_x(e.position.x) - self.panel_left();
        let open = w >= PANEL_FOLD_AT;
        if open != self.files_on {
            // The button's line follows; the panel itself is under the
            // pointer and does not play its arrival.
            let long_ago = std::time::Instant::now().checked_sub(crate::workbench::PANEL_ANIM).unwrap_or_else(std::time::Instant::now);
            self.panel_anim = Some((self.files_on, open, long_ago, self.panel_anim.map(|(_, _, _, n)| n + 1).unwrap_or(0)));
            self.files_on = open;
            cx.notify();
        }
        if open {
            let w = w.clamp(PANEL_MIN, self.panel_max());
            if w != self.panel_w {
                self.panel_w = w;
                cx.notify();
            }
        }
    }

    pub(crate) fn panel_drag_end(&mut self) {
        if std::mem::take(&mut self.panel_drag) {
            self.save_ui(true);
        }
    }

    /// The width a double click on the files panel's edge goes to: the
    /// widest row showing, as it would be laid out, and in a repository
    /// no less than its head needs (`head_fit`).
    pub(crate) fn panel_fit(&mut self, window: &Window, cx: &App) -> Pixels {
        let Some(root) = self.files_root() else { return PANEL_W };
        let font = font(cx.theme().font_family.clone());
        let measure = |text: &str| {
            let run = TextRun { len: text.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            f32::from(window.text_system().shape_line(text.to_string().into(), px(12.5), &[run], None).width)
        };
        let head = self.head_fit(window, cx);
        // Around a name: the scroller's padding on both sides and the
        // panel's edge (13), the row's indent, chevron, icon, gaps, the
        // git badge and right padding, and a little air.
        let widest = self
            .tree
            .rows(&root)
            .iter()
            .filter_map(|row| match row {
                Row::Node(node, depth, _) => Some(13. + 8. + 12. * (*depth + 1) as f32 + 10. + 5. + 16. + 5. + measure(&node.name) + 5. + 12. + 8. + 10.),
                Row::More(..) | Row::Edit(..) => None,
            })
            .fold(0f32, f32::max);
        px(widest.max(head).ceil()).clamp(PANEL_MIN, PANEL_FIT_MAX.min(self.panel_max()))
    }

    /// The width the panel's head needs in a repository, as it is laid
    /// out (`panel_head`, `git_pills`, `changes_pill`): "Files", the
    /// branch named whole on its button, and the count of changes. Fitted
    /// to the tree alone, a panel of short names cut the branch to its
    /// first letters. In a folder of checkouts the checkout's name is
    /// there too, and the width is one the branch is named at. None
    /// outside a repository.
    fn head_fit(&self, window: &Window, cx: &App) -> f32 {
        let Some(b) = self.branches() else { return 0. };
        let words = |text: &str, size: f32, weight: FontWeight| {
            let font = Font { weight, ..font(cx.theme().font_family.clone()) };
            let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            f32::from(window.text_system().shape_line(text.to_string().into(), px(size), &[run], None).width)
        };
        // A button: its edges, its padding, its icon, then what it says.
        let button = 2. + 14. + 12.;
        let named = |name: &str| button + 4. + words(name, 11.5, FontWeight::MEDIUM) + 4. + 9.;
        let repo = self.git_dir().filter(|d| self.repo_of(d).is_some()).map(|d| named(&Self::repo_name(&d)).min(150.) + 6.);
        let n = self.changes_count();
        let changes = button + if n > 0 { 5. + words(&crate::format::thousands(n), 11.5, FontWeight::MEDIUM) } else { 0. };
        // The head's padding, its three gaps, the panel's edge and a
        // little air.
        let all = 14. + words(&t("Files"), 11., FontWeight::SEMIBOLD) + 10. + repo.unwrap_or(0.) + named(&b.label()) + 10. + 10. + changes + 14. + 1. + 2.;
        if repo.is_some() { all.max(f32::from(NAMED_BRANCH_AT)) } else { all }
    }

    /// How many files have a change, as the head's button counts them:
    /// of a folder of checkouts, the one in use's.
    fn changes_count(&self) -> usize {
        let Some(root) = self.files_root() else { return 0 };
        self.tree.git.as_ref().filter(|(of, _)| *of == root).map_or(0, |_| match self.git_dir() {
            Some(d) if self.repo_of(&d).is_some() => self.repo_changes(&d),
            _ => self.tree.changed.len(),
        })
    }

    /// The picture showing as the pane keeps it (`file_pictures`), which
    /// holds what it read of a path, a failure too: a picture looked at
    /// while it was being written stayed blank, with its size read fine
    /// under it, and one written anew showed as it had been. So what it
    /// holds goes when the file is another than the one it read, and, a
    /// few times over, when reading it failed.
    fn picture_tick(&mut self, cx: &mut Context<Self>) {
        let shown = self.file_view.as_ref().filter(|v| matches!(v.body, FileBody::Picture(None, None) | FileBody::Picture(Some(_), None))).map(|v| (v.path.clone(), v.mtime));
        let failed = self.picture_failed.borrow_mut().take();
        let Some((path, mtime)) = shown else { return };
        let kept = self.file_pictures.clone();
        let forget = |path: &Path, cx: &mut Context<Self>| {
            kept.update(cx, |k, cx| k.forget(&gpui::Resource::Path(path.into()), cx));
            cx.notify();
        };
        match self.picture_read.get_mut(&path) {
            Some((at, tries)) if *at != mtime => {
                (*at, *tries) = (mtime, 0);
                forget(&path, cx);
            }
            Some((_, tries)) if failed.as_deref() == Some(path.as_path()) && *tries < PICTURE_TRIES => {
                *tries += 1;
                forget(&path, cx);
            }
            Some(_) => {}
            None => {
                self.picture_read.insert(path, (mtime, 0));
            }
        }
    }

    /// A strip over a panel's edge that takes the drag and the double
    /// click, lit under the pointer as the sidebar's is.
    fn grip(&self, id: &'static str, top: Pixels, x: Pixels, held: bool, press: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let line = cx.theme().primary.opacity(0.55);
        div()
            .id(id)
            .group(id)
            .absolute()
            .top(top)
            .bottom(crate::workbench::frame())
            .left(self.grip_left(x))
            .w(PANEL_GRIP)
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    press(this, ev.click_count == 2, window, cx);
                    swallow_click(window, cx);
                    cx.notify();
                }),
            )
            .child(div().absolute().top_0().h_full().left(x - self.grip_left(x) - px(1.5)).w(px(2.)).when(held, |d| d.bg(line)).group_hover(id, move |s| s.bg(line)))
            .into_any_element()
    }

    /// The files panel's edge.
    pub(crate) fn render_panel_grip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.panels_shown().0 {
            return None;
        }
        Some(self.grip("panel-grip", crate::workbench::TITLEBAR_H, self.row_x(self.panel_left() + self.panel_w_now()), self.panel_drag, |this, twice, window, cx| {
            if twice {
                this.panel_drag = false;
                this.panel_w = this.panel_fit(window, cx);
                this.save_ui(true);
            } else {
                this.panel_drag = true;
            }
        }, cx))
    }

    // -- the outline's edge -------------------------------------------------

    /// Where the outline begins: at the left of the conversation's pane,
    /// after the file shown when there is one.
    fn outline_left(&self) -> Pixels {
        self.file_pane_left() + if self.file_pane_shown() { self.file_pane_w() } else { px(0.) }
    }

    /// The widest the outline may be: the conversation keeps its least
    /// beside it in their pane.
    fn outline_max(&self) -> Pixels {
        let term = if self.term_panel_shown() { self.term_panel_w() } else { px(0.) };
        OUTLINE_MAX.min(self.view_w - self.outline_left() - term - CONVERSATION_MIN).max(OUTLINE_MIN)
    }

    /// The outline's width as drawn: what it was dragged to, less when
    /// the conversation would be left with too little. The panels beside
    /// the pane give way first, down to their least.
    pub(crate) fn outline_w_now(&self) -> Pixels {
        self.outline_w.min(self.outline_max())
    }

    // -- files ----------------------------------------------------------------

    /// Once a second: the tree read again when it is due, and the file
    /// showing read again when it has changed on disk.
    pub(crate) fn tick_files(&mut self, cx: &mut Context<Self>) {
        self.keep_drafts(cx);
        if let Some(v) = self.file_view.as_ref().filter(|_| !self.file_reading) {
            let path = v.path.clone();
            match std::fs::metadata(&path) {
                Ok(meta) => {
                    // The file showing is held open, so it can be found
                    // again if another program moves it.
                    if emaki_core::fsops::CAN_FOLLOW && self.file_held.as_ref().is_none_or(|(held, _)| *held != path) {
                        self.file_held = std::fs::File::open(&path).ok().map(|f| (path.clone(), f));
                    }
                    let now = meta.modified().ok();
                    if now.is_some() && now != v.mtime {
                        self.show_file(&path, cx);
                        cx.notify();
                    }
                }
                Err(_) => {
                    self.file_moved_away(&path, cx);
                    self.file_vanished(path, cx);
                }
            }
        } else {
            self.file_held = None;
        }
        self.picture_tick(cx);
        if (!self.panels_shown().0 && self.changes.is_none()) || self.now - self.tree.read_at < TREE_SECS {
            return;
        }
        self.tree.read_at = self.now;
        self.load_diff(cx);
        if let Some(root) = self.files_root() {
            self.list_later(&root, cx);
            self.read_git(root, cx);
        }
        if let Some(path) = self.file_editor.as_ref().map(|ed| ed.path.clone()) {
            self.read_file_base(path, cx);
        }
    }

    /// The tree's folders listed again off the main thread, every few
    /// seconds while it shows: a folder of a hundred thousand files took
    /// the window a moment each time, and a folder on a network share as
    /// long as the share took to answer.
    fn list_later(&mut self, root: &Path, cx: &mut Context<Self>) {
        if self.tree.listing {
            return;
        }
        self.tree.listing = true;
        let (dirs, listed) = (self.tree.dirs_under(root), self.tree.listed);
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn(async move { dirs.into_iter().map(|dir| { let now = list_dir(&dir); (dir, now) }).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |this, cx| {
                this.tree.listing = false;
                if this.tree.listed == listed && this.tree.take_listed(got) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Ask git about the folder, off the main thread, one asking at a
    /// time; the tree is drawn again when the answer differs.
    pub(crate) fn read_git(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        // Asked after an action in one of a folder's checkouts: the
        // folder's, every checkout's, or the others' marks went.
        let root = match self.files_root() {
            Some(folder) if root != folder && self.tree.repos.contains(&root) => folder,
            _ => root,
        };
        if self.tree.git_reading {
            return;
        }
        self.tree.git_reading = true;
        cx.spawn(async move |this, cx| {
            let dir = root.clone();
            let (status, branches, repos, changed, trouble) = cx
                .background_executor()
                .spawn(async move { git_read(&dir) })
                .await;
            // `EMAKI_GO=gitlicense`: the strip as a Mac whose Xcode
            // license has not been agreed to has it.
            let trouble = if std::env::var("EMAKI_GO").is_ok_and(|go| go == "gitlicense") {
                Some(git::Trouble::license())
            } else {
                trouble
            };
            this.update(cx, |this, cx| {
                this.tree.git_reading = false;
                if *this.tree.repos != repos {
                    this.tree.repos = Rc::new(repos);
                    // A comparison opened on a folder of checkouts before
                    // git had found them stood on the folder, which is in
                    // no repository: it goes to the one in use. Over ssh
                    // the finding takes seconds.
                    let folder = this.files_root();
                    let to = this.git_dir();
                    if let (Some(c), Some(to)) = (this.changes.as_mut(), to) {
                        if Some(&c.root) == folder.as_ref() && to != c.root {
                            c.root = to.clone();
                            this.tree.repo = Some(to);
                        }
                    }
                    cx.notify();
                }
                if this.tree.git.as_ref().is_none_or(|(was, st)| *was != root || **st != status) {
                    this.tree.changed = Rc::new(changed);
                    this.tree.git = Some((root.clone(), Rc::new(status)));
                    cx.notify();
                    // The comparison opened before git had answered
                    // (⌘⇧G with the files panel never shown) shows its
                    // first file now.
                    // And one whose file is no longer changed (it was
                    // committed, or discarded) lets it go: its lines
                    // stood there after a commit, beside an empty list.
                    // Of a folder of checkouts, the first left in the one
                    // the comparison is on: with none, it says so, and
                    // the others are in the list behind its button.
                    let on = this.changes.as_ref().map(|c| c.root.clone());
                    let first = on.as_ref().and_then(|r| this.repo_rows(r).first().and_then(|i| this.tree.changed.get(*i)).map(|(p, _)| p.clone()));
                    let still: HashSet<PathBuf> = this.tree.changed.iter().map(|(p, _)| p.clone()).collect();
                    if let Some(c) = this.changes.as_mut().filter(|c| c.root.starts_with(&root) && c.picked.as_ref().is_none_or(|p| !still.contains(p))) {
                        c.marked.retain(|p| still.contains(p));
                        c.left_out.retain(|p| still.contains(p));
                        c.picked = first.clone();
                        c.anchor = first.clone();
                        if c.marked.is_empty() {
                            c.marked = first.into_iter().collect();
                        }
                        if !c.history {
                            c.diff = None;
                            c.reading = false;
                            c.list.reset(0);
                            this.load_diff(cx);
                        }
                    }
                }
                let trouble = trouble.map(|t| (root.clone(), t));
                if this.tree.git_trouble != trouble {
                    this.tree.git_trouble = trouble;
                    cx.notify();
                }
                let branches: Vec<(PathBuf, Rc<git::Branches>)> = branches.into_iter().map(|(dir, b)| (dir, Rc::new(b))).collect();
                if branches.is_empty() && this.branch_new_wait.take().is_some() {
                    this.notice = Some(Notice::error(t("this folder is not in a git repository")));
                    cx.notify();
                }
                if this.tree.branches != branches {
                    // How each stands against its remote, for Pull All
                    // Repos and the branch button's dot (`pull_all.rs`).
                    for (dir, b) in &branches {
                        this.repos.branches_read(dir.clone(), b.behind);
                    }
                    this.tree.branches = branches;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn tree_toggle(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.tree.open.remove(path) {
            self.tree.open.insert(path.to_path_buf());
            // What it holds now, not what it held when last opened.
            self.tree.kids.remove(path);
        }
        cx.notify();
    }

    /// A click on a file in the tree shows it, or puts it away when it
    /// is the one showing.
    fn file_clicked(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_view.as_ref().is_some_and(|v| v.path == path) {
            self.tree.picked = Some(path.to_path_buf());
            if self.file_pane_shown() {
                self.close_file_view(cx);
            } else {
                // Folded for want of room: the click asks for it, and
                // what gives way is by the rank.
                self.side_asked(Side::File, cx);
                cx.notify();
            }
        } else {
            self.file_preview(path, window, cx);
        }
    }

    /// Shows a file between the tree and the conversation. The pane
    /// comes in motion when there was none; another file takes the place
    /// of the one showing.
    pub(crate) fn file_preview(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        // Beside another app, a file of its folder is its to show; any
        // other is the system's where the panel has no room for a pane.
        if crate::beside::open(path) {
            return;
        }
        if crate::beside::on() && self.view_w < CONVERSATION_MIN + FILE_MIN {
            crate::sys::open_path(path);
            return;
        }
        // Of a folder of checkouts, the one the file is in is the one in use.
        self.use_repo_of(path);
        // A file opened has the keyboard (`file_focus_due`), so ⌘F finds
        // in it with no click first.
        self.file_focus_due = true;
        if self.files_root().is_none() {
            return;
        }
        // One file shows at a time, so another takes this one's place:
        // not while this one has changes not saved.
        if self.file_view.as_ref().is_some_and(|v| v.path != path) && !self.file_guard(FileThen::Open(path.to_path_buf()), cx) {
            return;
        }
        self.tree.picked = Some(path.to_path_buf());
        let was = self.file_view.is_some();
        self.show_file(path, cx);
        self.file_view_scroll.set_offset(point(px(0.), px(0.)));
        self.file_serial += 1;
        self.pdf_reset();
        if !was {
            self.file_gone = None;
            self.file_anim = Some((true, std::time::Instant::now(), self.file_serial));
        }
        // The file is the last to give its room up, and the files it is
        // found in, when they are what shows at the left, are next: the
        // panels that no longer fit beside them go.
        if self.files_on {
            self.side_used(Side::Left);
        }
        self.side_asked(Side::File, cx);
        // A file opened from the tree leaves the keyboard in the tree: the
        // row is still what ⌘C and ⌘V are about, until a click in the
        // file's pane takes it there. Opened any other way, the keyboard
        // is the window's.
        if !self.tree_focus.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    /// A Word document is read off the main thread and given a pane of
    /// its own to be written in. One showing already stays, with what
    /// was written in it; when the file has changed on the disk and
    /// nothing here is unsaved, it is read again.
    fn show_word(&mut self, path: &Path, cx: &mut Context<Self>) {
        let on_disk = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        let have = self.word.as_ref().map(|w| w.read(cx)).filter(|w| w.path == path).map(|w| (w.dirty(), w.mtime));
        match have {
            Some((dirty, mtime)) if dirty || mtime == on_disk => return,
            Some(_) => {}
            None => {
                self.word = None;
                self.word_scroll = None;
            }
        }
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let got = cx.background_executor().spawn(async move { crate::word::read(&from) }).await;
            let _ = this.update(cx, |this, cx| {
                if !this.file_view.as_ref().is_some_and(|v| v.path == path) {
                    return;
                }
                match (got, this.word.clone().filter(|w| w.read(cx).path == path)) {
                    (Ok(doc), Some(pane)) => pane.update(cx, |pane, cx| pane.reload(doc, cx)),
                    (Ok(doc), None) => {
                        let pane = cx.new(|cx| crate::word::WordPane::new(&path, doc, cx));
                        cx.subscribe(&pane, |this, _, said: &crate::word::WordEvent, cx| {
                            if let crate::word::WordEvent::Said(words) = said {
                                this.notice = Some(crate::workbench::Notice::error(words.clone()));
                            }
                            cx.notify();
                        })
                        .detach();
                        this.word_scroll = Some(pane.read(cx).pages_scroll());
                        this.word = Some(pane);
                    }
                    (Err(why), _) => {
                        this.word = None;
                        this.word_scroll = None;
                        if let Some(v) = this.file_view.as_mut() {
                            v.body = FileBody::None(tf("Emaki cannot show this file: {why}.", &[("why", &why)]));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the file for the pane, off the main thread. One read in
    /// `READ_WAIT` shows at once, as if read here; a longer one (a large
    /// workbook, a long table in markdown, which its parser takes
    /// seconds over) shows when it is done, if it is still the last
    /// asked for, and the window goes on meanwhile: the file as it was
    /// stays, and a file not shown yet is a blank pane. Read here, it
    /// held the window, and again each second while an agent wrote the
    /// file.
    fn show_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        // A remote's large file stands empty until it is opened.
        emaki_core::remote_files::open_file(path);
        self.file_reads += 1;
        let serial = self.file_reads;
        let from = path.to_path_buf();
        let task = cx.background_executor().spawn(async move { read_file_safe(&from, &root) });
        match cx.foreground_executor().block_with_timeout(READ_WAIT, task) {
            Ok(view) => {
                self.file_reading = false;
                self.put_file(view, cx);
            }
            Err(rest) => {
                self.file_reading = true;
                if self.file_view.as_ref().is_none_or(|v| v.path != path) {
                    let rel = self.files_root().and_then(|r| path.strip_prefix(r).ok().map(|p| p.to_string_lossy().to_string())).unwrap_or_default();
                    self.file_view = Some(FileView { path: path.to_path_buf(), rel, size: 0, mtime: None, body: FileBody::Reading, source: None, kinds: Vec::new(), rows_all: None });
                }
                cx.spawn(async move |this, cx| {
                    let view = rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.file_reads != serial {
                            return;
                        }
                        this.file_reading = false;
                        // What shows fades in, as another file does.
                        if this.file_view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Reading)) {
                            this.file_serial += 1;
                        }
                        this.put_file(view, cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// The file read for the pane put there, as `show_file` reads it.
    fn put_file(&mut self, view: FileView, cx: &mut Context<Self>) {
        let path = view.path.clone();
        let path = path.as_path();
        let pdf = matches!(view.body, FileBody::Pages(None));
        // The pages drawn so far stay while a changed file is drawn again.
        let kept = self.file_view.take().filter(|was| pdf && was.path == path).map(|was| was.body);
        let word = matches!(view.body, FileBody::Word);
        self.file_view = Some(FileView { body: kept.unwrap_or(view.body.clone()), ..view });
        if word {
            self.show_word(path, cx);
        } else {
            self.word = None;
            self.word_scroll = None;
        }
        if !pdf {
            return;
        }
        let path = path.to_path_buf();
        let want = self.pdf_want_now();
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let got = cx.background_executor().spawn(async move { drawn_pages(&from, want) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = this.file_view.as_mut().filter(|v| v.path == path) {
                    v.body = match got {
                        Ok(doc) => FileBody::Pages(Some(std::sync::Arc::new(doc))),
                        Err(why) => FileBody::None(why),
                    };
                    this.pdf_sel = None;
                    this.pdf_find(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// An HTML file as it reads is the system's web view, set over the
    /// pane's room: made when one shows, told of another file or of this
    /// one changed on the disk, moved with the pane, put out of sight
    /// while the window draws over its pages, and let go with the file.
    /// It shows the file as saved, not as its editor has it. Called at
    /// every draw. Where the system has no web view to give, the page
    /// is `html_fit`'s to draw.
    pub(crate) fn html_web_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A page as it reads, or a video or a sound, which has no other
        // way to show.
        let ground = {
            let c = gpui::Rgba::from(cx.theme().background);
            format!("{:02x}{:02x}{:02x}", (c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8)
        };
        let shown_as = |v: &FileView, raw: bool| match v.body {
            FileBody::Html(_) if !raw => Some(crate::html_web::Page::File),
            FileBody::Media(video) => Some(crate::html_web::Page::Media { video, ground: ground.clone() }),
            _ => None,
        };
        let shows = self.file_pane_shown();
        let Some((path, page, mtime)) = self.file_view.as_ref().filter(|_| shows).and_then(|v| shown_as(v, self.file_raw).map(|page| (v.path.clone(), page, v.mtime))) else {
            // Let go, and the keyboard with it back to the window: a
            // click in the page had given it to the page.
            if let Some(mut web) = self.html_web.take() {
                if let Some(still) = web.let_go() {
                    window.defer(cx, move |window, _| drop(window.drop_image(still)));
                }
                crate::sys::keys_to_window(window);
            }
            return;
        };
        if self.html_web.is_none() && !self.html_web_none {
            let Some(root) = self.files_root() else { return };
            self.html_web = crate::html_web::Web::open(window, &path, page.clone(), mtime, &root);
            self.html_web_none = self.html_web.is_none();
        }
        let over = self.over_page();
        // Its lower corners are the card's where nothing stands between.
        let (files, outline) = self.panels_shown();
        let (left, right) = (!files && !outline, self.file_over() && !self.term_panel_shown());
        let Some(web) = self.html_web.as_mut() else { return };
        if web.file != path || web.page != page || web.mtime != mtime {
            web.load(&path, page, mtime);
        }
        web.round(left, right, f32::from(crate::workbench::CARD_R));
        // Where it stands is the pane's to say as it is laid out
        // (`Web::placer`, in `file_pane`). Out of sight, the keyboard is
        // not left with it. While the window draws over it, a picture of
        // the page as it was on the screen stands in its place
        // (`Web::shoot`, drawn under it in `file_pane`): put out of sight
        // with nothing there, it left the pane blank under a menu. The
        // picture is drawn a frame before the page goes and kept a frame
        // after it comes back, so no frame has neither.
        let placed = web.is_placed();
        let mut let_go = None;
        let shown = if !over || !placed {
            if web.is_shown() || !placed {
                let_go = web.let_go();
            } else if web.still().is_some() {
                window.request_animation_frame();
            }
            placed && !over
        } else if !web.shot() {
            web.shoot(window);
            if web.still().is_some() {
                window.request_animation_frame();
            }
            web.still().is_some() && web.is_shown()
        } else {
            false
        };
        web.show(shown);
        if let Some(still) = let_go {
            window.defer(cx, move |window, _| drop(window.drop_image(still)));
        }
        if !shown {
            crate::sys::keys_to_window(window);
        }
    }

    /// An HTML file is drawn as a page off the main thread
    /// (`html_shot::shoot`) and shown as pictures, so it is drawn again
    /// when what it was drawn for is no longer so: the words (the file
    /// changed, or its editor's text came back), the pane's width, the
    /// screen's pixels. New words are drawn at once; a width waits until
    /// it has stood still a moment. The last pictures show until the new
    /// are in, and before the first the page reads as plain words.
    /// Called at every draw.
    pub(crate) fn html_fit(&mut self, cx: &mut Context<Self>) {
        let Some((path, text)) = self.file_view.as_ref().filter(|_| !self.file_raw).and_then(|v| match &v.body {
            FileBody::Html(text) => Some((v.path.clone(), text.clone())),
            _ => None,
        }) else {
            self.html_fit_at = None;
            return;
        };
        // The web view shows it, where there is one.
        if self.html_web.is_some() || !self.html_web_none {
            return;
        }
        let want = self.html_want.get().round();
        if want <= 0. || self.html_busy {
            return;
        }
        let key: HtmlKey = (path.clone(), html_hash(&text), want as u32, (self.ui_scale * 100.) as u32);
        let have = self.html_shot.as_ref().map(|(k, _)| k);
        if have == Some(&key) {
            self.html_fit_at = None;
            return;
        }
        const STILL: Duration = Duration::from_millis(280);
        // Other words are drawn at once; a width, once it stands still.
        let fresh = have.is_none_or(|k| (&k.0, k.1) != (&key.0, key.1));
        let waited = matches!(&self.html_fit_at, Some((k, at)) if *k == key && at.elapsed() >= STILL);
        if fresh || waited {
            self.html_fit_at = None;
            self.html_busy = true;
            let scale = self.ui_scale;
            cx.spawn(async move |this, cx| {
                let from = path.clone();
                let got = cx.background_executor().spawn(async move { crate::html_shot::shoot(&text, &from, want, scale) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.html_busy = false;
                    if let Ok(shot) = got {
                        this.html_shot = Some((key, std::sync::Arc::new(shot)));
                    }
                    cx.notify();
                });
            })
            .detach();
        } else if !matches!(&self.html_fit_at, Some((k, _)) if *k == key) {
            self.html_fit_at = Some((key, std::time::Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STILL + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// The pages drawn before the ones showing are let go, and the
    /// pane's copies of their pictures with them.
    fn pdf_under_drop(&mut self, cx: &mut Context<Self>) {
        if self.pdf_under.take().is_some() {
            self.file_pictures.update(cx, |k, cx| k.sweep(cx));
        }
    }

    /// How wide in pixels a PDF's page is on the screen: what the pane
    /// last drew it at, or before it has, what its width leaves.
    fn pdf_want_now(&self) -> f32 {
        let want = self.pdf_want.get();
        if want > 0. { want } else { (f32::from(self.file_pane_w()) - 37.) * self.ui_scale }
    }

    /// A PDF's pages are pictures, sharp at one size: the pixels the
    /// pane shows them in. Drawn at a size of its own, a page was scaled
    /// on the way to the screen and its letters were soft. So when the
    /// page's width on the screen is no longer what the pictures were
    /// drawn for, and has stood still a moment, they are drawn again,
    /// the old ones showing until the new are in. Called at every draw.
    pub(crate) fn pdf_fit(&mut self, cx: &mut Context<Self>) {
        if self.pdf_under.as_ref().is_some_and(|(_, at)| at.elapsed() >= PDF_UNDER) {
            self.pdf_under_drop(cx);
        }
        let Some((path, drawn)) = self.file_view.as_ref().and_then(|v| match &v.body {
            FileBody::Pages(Some(doc)) => Some((v.path.clone(), doc.drawn_w)),
            _ => None,
        }) else {
            self.pdf_fit_at = None;
            return;
        };
        let want = self.pdf_want.get().clamp(PDF_W_LEAST, PDF_W_MOST).round();
        if self.pdf_want.get() <= 0. || (want - drawn).abs() <= 2. || self.pdf_fitting {
            self.pdf_fit_at = None;
            return;
        }
        const STILL: Duration = Duration::from_millis(280);
        match self.pdf_fit_at {
            Some((w, at)) if w == want && at.elapsed() >= STILL => {
                self.pdf_fit_at = None;
                self.pdf_fitting = true;
                cx.spawn(async move |this, cx| {
                    let from = path.clone();
                    let got = cx.background_executor().spawn(async move { drawn_pages(&from, want) }).await;
                    let _ = this.update(cx, |this, cx| {
                        this.pdf_fitting = false;
                        if let (Ok(doc), Some(v)) = (got, this.file_view.as_mut().filter(|v| v.path == path && matches!(v.body, FileBody::Pages(Some(_))))) {
                            // The pictures just made are read by the
                            // toolkit over the next frames, and a page
                            // is blank until its own is. The ones they
                            // take over from stay under them for that
                            // while, so the page does not blink.
                            if let FileBody::Pages(Some(old)) = std::mem::replace(&mut v.body, FileBody::Pages(Some(std::sync::Arc::new(doc)))) {
                                this.pdf_under_drop(cx);
                                this.pdf_under = Some((old, std::time::Instant::now()));
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(PDF_UNDER + Duration::from_millis(20)).await;
                                    let _ = this.update(cx, |_, cx| cx.notify());
                                })
                                .detach();
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Some((w, _)) if w == want => {}
            _ => {
                self.pdf_fit_at = Some((want, std::time::Instant::now()));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(STILL + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
    }

    /// The pane goes, in motion; drawn as it was for that moment.
    pub(crate) fn close_file_view(&mut self, cx: &mut Context<Self>) {
        if !self.file_guard(FileThen::Close, cx) {
            return;
        }
        self.shut_file_view(cx);
    }

    /// The pane goes in motion, nothing asked: closed, or its file gone.
    fn shut_file_view(&mut self, cx: &mut Context<Self>) {
        self.doc_canvas = None;
        if let Some(v) = self.file_view.take() {
            // The conversation has its room back at once, and the pane
            // goes from the width it has beside it.
            self.file_big = false;
            self.file_big_at = None;
            self.tree_focus_back = true;
            self.file_gone = Some(v);
            self.file_serial += 1;
            self.file_anim = Some((false, std::time::Instant::now(), self.file_serial));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FILE_ANIM + Duration::from_millis(20)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.file_view.is_none() && this.file_anim.is_some_and(|(_, at, _)| at.elapsed() >= FILE_ANIM) {
                        this.file_gone = None;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The folder showing changed: the file shown is that folder's own,
    /// kept while another folder's session shows and back when one of
    /// this folder's does, where it was scrolled to. Back within
    /// `FILE_KEEP` it is as it was drawn; later, what was drawn has been
    /// let go, and it is read and drawn again, then scrolled back to its
    /// place (`file_scroll_settle`). Nothing moves; the pane is another
    /// folder's. A file closed, or every tab of its folder closed, is
    /// forgotten, and opens at its top again.
    pub(crate) fn sync_file_root(&mut self, cx: &mut Context<Self>) {
        let root = self.files_root();
        if root == self.file_root {
            return;
        }
        match (self.file_root.take(), self.file_view.take()) {
            (Some(old), Some(v)) => {
                let doc = self.doc_canvas.take().filter(|d| d.path == v.path);
                let path = v.path.clone();
                let view = Some(v).filter(|v| !matches!(v.body, FileBody::Reading));
                self.file_for.insert(old.clone(), FileLeft { path, view, doc, offset: self.file_view_scroll.offset(), left: std::time::SystemTime::now() });
                // What was drawn is let go once it has been away long
                // enough, its place kept.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FILE_KEEP + Duration::from_secs(1)).await;
                    let _ = this.update(cx, |this, _| this.file_left_sweep());
                })
                .detach();
            }
            (Some(old), None) => {
                self.file_for.remove(&old);
            }
            _ => {}
        }
        (self.file_gone, self.file_anim) = (None, None);
        self.pdf_reset();
        self.file_root = root.clone();
        self.file_scroll_back = None;
        self.file_left_sweep();
        let Some(left) = root.and_then(|r| self.file_for.get_mut(&r)).filter(|l| l.path.is_file()) else { return };
        let (path, offset, view, doc) = (left.path.clone(), left.offset, left.view.take(), left.doc.take());
        self.tree.picked = Some(path.clone());
        match view {
            // As it was drawn and where it was; a change on disk since is
            // read again within a second (`tick_files`).
            Some(view) => {
                self.file_view = Some(view);
                self.doc_canvas = doc;
                self.file_view_scroll.set_offset(offset);
            }
            None => {
                self.file_view_scroll.set_offset(point(px(0.), px(0.)));
                self.show_file(&path, cx);
                self.file_scroll_back = Some((path, offset, std::time::Instant::now()));
            }
        }
    }

    /// What was drawn of a folder's file away for `FILE_KEEP` or more is
    /// let go; where it was scrolled to is kept. Asked by the wall's
    /// clock, so a night asleep counts.
    fn file_left_sweep(&mut self) {
        let now = std::time::SystemTime::now();
        for left in self.file_for.values_mut() {
            if now.duration_since(left.left).is_ok_and(|away| away >= FILE_KEEP) {
                left.view = None;
                left.doc = None;
            }
        }
    }

    /// A folder none of whose tabs is open any more: its file is
    /// forgotten, and opens at its top when the folder is opened again.
    pub(crate) fn file_left_forget(&mut self) {
        let roots: HashSet<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|k| self.refs.iter().find(|r| crate::workbench::key_of(r) == *k))
            .filter_map(|r| {
                let cwd = r.folder();
                if emaki_core::remote::is_remote(cwd) {
                    emaki_core::remote_files::copy_of(cwd)
                } else {
                    (!cwd.is_empty()).then(|| PathBuf::from(cwd))
                }
            })
            .collect();
        self.file_for.retain(|root, _| roots.contains(root));
    }

    /// A file drawn again after its drawing was let go is scrolled back
    /// to where it was left, once it is tall enough to be, or as far as
    /// it goes after `SCROLL_BACK_WAIT`. Another file shown first, or a
    /// scroll of the person's, ends the wait. Called at every draw.
    pub(crate) fn file_scroll_settle(&mut self, cx: &mut Context<Self>) {
        let Some((path, to, since)) = self.file_scroll_back.clone() else { return };
        let Some(v) = self.file_view.as_ref() else { return };
        if v.path != path || self.file_view_scroll.offset().y != px(0.) {
            self.file_scroll_back = None;
            return;
        }
        let drawn = !matches!(v.body, FileBody::Reading | FileBody::Pages(None));
        let most = self.file_view_scroll.max_offset().y;
        if drawn && (most >= -to.y || since.elapsed() >= SCROLL_BACK_WAIT) {
            self.file_view_scroll.set_offset(point(to.x, to.y.max(-most)));
            self.file_scroll_back = None;
            cx.notify();
            return;
        }
        // Looked at again shortly, while the file is drawn and laid out.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    // -- a PDF's text ---------------------------------------------------------

    fn pdf_doc(&self) -> Option<std::sync::Arc<PdfDoc>> {
        match &self.file_view.as_ref()?.body {
            FileBody::Pages(Some(doc)) => Some(doc.clone()),
            _ => None,
        }
    }

    /// Another file, or none: what was selected and found was the last one's.
    fn pdf_reset(&mut self) {
        (self.pdf_sel, self.pdf_drag, self.pdf_find_open, self.pdf_hit) = (None, None, false, 0);
        self.text_find_open = false;
        self.text_find.set_query("", false);
        self.pdf_hits.clear();
        self.pdf_bounds.borrow_mut().clear();
    }

    /// The glyph under a point of the window, on whichever page it is.
    fn pdf_glyph_at(&self, at: Point<Pixels>) -> Option<usize> {
        self.pdf_glyph(at, false)
    }

    /// The glyph under a point of the window, the nearest one, or with
    /// `on` only one the point is on.
    fn pdf_glyph(&self, at: Point<Pixels>, on: bool) -> Option<usize> {
        let doc = self.pdf_doc()?;
        let bounds = self.pdf_bounds.borrow();
        // The page under the point, or the nearest above or below it.
        let (page, b) = bounds.iter().enumerate().min_by_key(|(_, b)| if at.y < b.top() { f32::from(b.top() - at.y) as i64 } else if at.y > b.bottom() { f32::from(at.y - b.bottom()) as i64 } else { 0 })?;
        let unit = doc.pages.get(page)?.unit;
        let scale = unit.0 / f32::from(b.size.width).max(1.);
        let (x, y) = (f32::from(at.x - b.left()) * scale, f32::from(at.y - b.top()) * scale);
        if on { doc.glyph_on(page, x, y) } else { doc.glyph_at(page, x, y) }
    }

    /// The left button went down on a page: a selection begins there,
    /// by the letter, or is the word or the line on a second or third
    /// click. With ⇧ the one there reaches to the press.
    fn pdf_mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.file_focus, cx);
        let (Some(doc), Some(at)) = (self.pdf_doc(), self.pdf_glyph_at(e.position)) else { return };
        match (e.click_count, self.pdf_sel) {
            (2, _) => (self.pdf_sel, self.pdf_drag) = (Some(doc.word(at)), None),
            (n, _) if n >= 3 => (self.pdf_sel, self.pdf_drag) = (Some(doc.line(at)), None),
            (_, Some((from, _))) if e.modifiers.shift => (self.pdf_sel, self.pdf_drag) = (Some((from.min(at), from.max(at))), Some(from)),
            // A press alone selects nothing until the pointer moves.
            _ => (self.pdf_sel, self.pdf_drag) = (None, Some(at)),
        }
        cx.notify();
    }

    /// The pointer moved with the button held: the selection reaches it.
    fn pdf_mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(anchor) = self.pdf_drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.pdf_drag = None;
            return;
        }
        if let Some(at) = self.pdf_glyph_at(e.position) {
            let sel = Some((anchor.min(at), anchor.max(at)));
            if sel != self.pdf_sel {
                self.pdf_sel = sel;
                cx.notify();
            }
        }
    }

    /// A right click on a page: Copy for what is selected, and Select
    /// All. A right click on a word selects it first, as a double click
    /// does and as words as they read are, so the menu has something to
    /// copy; inside a selection, or off the words, it changes nothing.
    fn pdf_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.file_focus, cx);
        let Some(doc) = self.pdf_doc() else { return };
        if let Some(on) = self.pdf_glyph(at, true) {
            if !self.pdf_sel.is_some_and(|(from, to)| from <= on && on <= to) {
                (self.pdf_sel, self.pdf_drag) = (Some(doc.word(on)), None);
                cx.notify();
            }
        }
        let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
        if self.pdf_sel.is_some() {
            items.push((t("Copy"), MenuDo::Pdf(PdfDo::Copy)));
        }
        // A slide's words are not kept: there is nothing to select.
        if !doc.glyphs.is_empty() {
            items.push((t("Select All"), MenuDo::Pdf(PdfDo::SelectAll)));
        }
        self.file_pane_menu(items, at, cx);
    }

    /// Escape with the keyboard in the file's pane lets go of what is
    /// selected there, as an editor does: the editor's selection, words
    /// selected in a file as it reads, a block of a table's cells.
    /// Whether there was anything to let go.
    pub(crate) fn file_unselect(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.file_view.is_none() || !self.file_focus.contains_focused(window, cx) {
            return false;
        }
        // The file being written in as it reads is left.
        if self.doc_leave(window, cx) {
            return true;
        }
        if let Some(state) = self.file_editor.as_ref().map(|ed| ed.state.clone()).filter(|state| !state.read(cx).selected_range().is_empty()) {
            state.update(cx, |s, cx| {
                let caret = s.cursor();
                s.set_selected_range(caret..caret, cx);
            });
            return true;
        }
        if gpui_base::TextSelection::has_selection(window, cx) {
            gpui_base::TextSelection::clear(window, cx);
            cx.notify();
            return true;
        }
        if let Some(at) = self.table_at.as_mut().filter(|at| at.to.is_some()) {
            at.to = None;
            cx.notify();
            return true;
        }
        false
    }

    /// The pane's menu: what the place pressed offers, and nothing of
    /// the file's own. What is asked of the file (Add to Message, Open,
    /// Reveal, its paths) is on its row in the tree and in the pane's
    /// head; here it stood under a Copy that was about the words.
    fn file_pane_menu(&mut self, items: Vec<(&'static str, MenuDo)>, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.file_view.is_none() || items.is_empty() {
            return;
        }
        self.open_menu(at, items, cx);
    }

    /// A right click on a file that is not a PDF: Copy for the words
    /// selected, or the picture. The text
    /// under the pointer selects its word at the same press, so what is
    /// selected is asked once the press has been handed round.
    fn file_body_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let picture = self.file_view.as_ref().filter(|v| matches!(v.body, FileBody::Picture(..))).map(|v| v.path.clone());
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            let text = gpui_base::TextSelection::selected_text(window, cx);
            let link = crate::workbench::link_menu_items();
            this.update(cx, |this, cx| {
                let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
                match link {
                    Some(link) => items.extend(link),
                    None if !text.trim().is_empty() => items.push((t("Copy"), MenuDo::Copy(text))),
                    None => {}
                }
                if let Some(path) = picture {
                    items.push((t("Copy Image"), MenuDo::CopyImage(crate::workbench::Pic::File(path))));
                }
                this.file_pane_menu(items, at, cx);
            });
        });
    }

    /// One of the two buttons over a PDF: its list of pages, or its
    /// table of contents. The one showing goes at a second press.
    fn pdf_side_toggle(&mut self, pages: bool, cx: &mut Context<Self>) {
        let was = self.pdf_side;
        self.pdf_side = (was != Some(pages)).then_some(pages);
        self.pdf_side_anim = Some((was, std::time::Instant::now(), self.pdf_side_anim.map(|(_, _, n)| n + 1).unwrap_or(1)));
        self.save_ui(true);
        if was.is_some() {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FILE_ANIM + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        cx.notify();
    }

    /// The page at the top of the pane's view.
    fn pdf_page_now(&self) -> usize {
        let line = self.file_view_scroll.bounds().top() + px(90.);
        let bounds = self.pdf_bounds.borrow();
        bounds.iter().rposition(|b| b.size.height > px(0.) && b.top() <= line).unwrap_or(0)
    }

    /// Brings a page to the top of the pane.
    fn pdf_go_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(b) = self.pdf_bounds.borrow().get(page).copied() else { return };
        let (view, at) = (self.file_view_scroll.bounds(), self.file_view_scroll.offset());
        let to = at.y - (b.top() - view.top() - px(10.));
        self.file_view_scroll.set_offset(point(at.x, to.clamp(-self.file_view_scroll.max_offset().y, px(0.))));
        cx.notify();
    }

    pub(crate) fn pdf_do(&mut self, what: PdfDo, cx: &mut Context<Self>) {
        let Some(doc) = self.pdf_doc() else { return };
        match what {
            PdfDo::Copy => {
                if let Some((from, to)) = self.pdf_sel {
                    cx.write_to_clipboard(ClipboardItem::new_string(doc.text(from, to)));
                }
            }
            PdfDo::SelectAll => self.pdf_sel = (!doc.glyphs.is_empty()).then(|| (0, doc.glyphs.len() - 1)),
        }
        cx.notify();
    }

    /// A key in the pane with a PDF showing: ⌘C copies what is selected
    /// and ⌘A selects it all. Anything else is the window's.
    fn pdf_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.pdf_doc().is_none() || !e.keystroke.modifiers.secondary() {
            return;
        }
        match e.keystroke.key.as_str() {
            "c" if self.pdf_sel.is_some() => self.pdf_do(PdfDo::Copy, cx),
            "a" => self.pdf_do(PdfDo::SelectAll, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// ⌘F with the pane's PDF in hand: its own find row, with the caret
    /// in it. False when there is no PDF to find in or the keyboard is
    /// elsewhere, and the find is the conversation's.
    pub(crate) fn pdf_find_open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.file_focus.is_focused(window) || self.pdf_find_input.read(cx).focus_handle(cx).is_focused(window);
        if self.pdf_doc().is_none() || !self.file_pane_shown() || !here {
            return false;
        }
        self.pdf_find_open = true;
        self.pdf_find_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.pdf_find(cx);
        true
    }

    /// A file just opened or turned to has the keyboard
    /// (`file_focus_due`): its editor when it is drawn as written, else
    /// the pane as it reads.
    pub(crate) fn file_focus_land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.file_focus_due) || !self.file_pane_shown() {
            return;
        }
        let written = self.file_view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Code(..)) || (self.file_raw && matches!(v.body, FileBody::Markdown(_))));
        match self.file_editor.as_ref().filter(|_| written) {
            Some(ed) => {
                let handle = ed.state.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            None => window.focus(&self.file_focus, cx),
        }
    }

    /// Whether the pane shows a file as it reads, drawn by the markdown
    /// view, which its find looks in. A file written in as it reads is
    /// the rendered editor's, with a find of its own (`doc_find_open`).
    pub(crate) fn text_find_here(&self) -> bool {
        self.file_pane_shown()
            && self.file_view.as_ref().is_some_and(|v| match &v.body {
                FileBody::Markdown(_) => !self.file_raw && !self.doc_editable(),
                FileBody::Notebook(_) | FileBody::Doc(_) => true,
                _ => false,
            })
    }

    /// ⌘F with the keyboard in a file as it reads: its own find, with the
    /// caret in it. False when the keyboard is elsewhere or the file is
    /// drawn another way, and the find is someone else's.
    pub(crate) fn text_find_open_here(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.file_focus.contains_focused(window, cx) || self.pdf_find_input.read(cx).focus_handle(cx).is_focused(window);
        if here && self.file_pane_shown() && self.doc_find_open(false, window, cx) {
            return true;
        }
        if !self.text_find_here() || !here {
            return false;
        }
        self.text_find_open = true;
        self.pdf_find_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.text_find_run(cx);
        true
    }

    pub(crate) fn text_find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_find_open = false;
        self.text_find.set_query("", false);
        window.focus(&self.file_focus, cx);
        cx.notify();
    }

    /// The field's words are what the view finds, from the first place.
    pub(crate) fn text_find_run(&mut self, cx: &mut Context<Self>) {
        let words = self.pdf_find_input.read(cx).value().to_string();
        self.text_find.set_query(&words, false);
        self.text_find_due.set(true);
        cx.notify();
    }

    pub(crate) fn text_find_step(&mut self, by: i64, cx: &mut Context<Self>) {
        self.text_find.step(by);
        self.text_find_due.set(true);
        cx.notify();
    }

    /// The place the find is on, brought into view a little under the
    /// pane's top once the view has painted it there: the view says where
    /// it painted the current match, a frame after it is asked for.
    pub(crate) fn text_find_show(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.text_find_due.get() || !self.text_find_open {
            return;
        }
        let Some(b) = self.text_find.current_bounds() else {
            if self.text_find.count() > 0 || !self.text_find.query().is_empty() {
                let entity = cx.entity();
                window.on_next_frame(move |_, cx| entity.update(cx, |_, cx| cx.notify()));
            }
            return;
        };
        self.text_find_due.set(false);
        let view = self.file_view_scroll.bounds();
        if b.top() < view.top() + px(40.) || b.bottom() > view.bottom() - px(40.) {
            let at = self.file_view_scroll.offset();
            let to = at.y - (b.top() - view.top() - px(110.));
            self.file_view_scroll.set_offset(point(at.x, to.clamp(-self.file_view_scroll.max_offset().y, px(0.))));
            cx.notify();
        }
    }

    pub(crate) fn pdf_find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pdf_find_open = false;
        self.pdf_hits.clear();
        window.focus(&self.file_focus, cx);
        cx.notify();
    }

    /// Finds the row's words in the PDF and goes to the first place.
    pub(crate) fn pdf_find(&mut self, cx: &mut Context<Self>) {
        if !self.pdf_find_open {
            return;
        }
        let words = self.pdf_find_input.read(cx).value().to_string();
        self.pdf_hits = self.pdf_doc().map(|doc| doc.find(&words)).unwrap_or_default();
        self.pdf_hit = 0;
        self.pdf_find_show(cx);
    }

    /// To the next place the words are, or the one before, round the ends.
    pub(crate) fn pdf_find_step(&mut self, by: i64, cx: &mut Context<Self>) {
        let n = self.pdf_hits.len() as i64;
        if n > 0 {
            self.pdf_hit = ((self.pdf_hit as i64 + by).rem_euclid(n)) as usize;
            self.pdf_find_show(cx);
        }
    }

    /// Brings the place the find is on into view, a little under the
    /// pane's top.
    fn pdf_find_show(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let (Some(doc), Some((from, _))) = (self.pdf_doc(), self.pdf_hits.get(self.pdf_hit).copied()) else { return };
        let Some(page) = doc.pages.iter().position(|p| p.glyphs.contains(&from)) else { return };
        let Some(b) = self.pdf_bounds.borrow().get(page).copied() else { return };
        let y = b.top() + b.size.height * (doc.glyphs[from].base / doc.pages[page].unit.1.max(1.));
        let view = self.file_view_scroll.bounds();
        if y < view.top() + px(40.) || y > view.bottom() - px(40.) {
            let at = self.file_view_scroll.offset();
            let to = at.y - (y - view.top() - px(110.));
            self.file_view_scroll.set_offset(point(at.x, to.clamp(-self.file_view_scroll.max_offset().y, px(0.))));
        }
    }

    /// The toolkit's name for a language, or plain text where it has no
    /// grammar for it.
    fn editor_language(&self, lang: &str) -> &'static str {
        match lang {
            "jsx" => "javascript",
            "scss" => "css",
            "python" => "python",
            "r" => "r",
            "javascript" => "javascript",
            "typescript" => "typescript",
            "tsx" => "tsx",
            "json" => "json",
            "bash" => "bash",
            "yaml" => "yaml",
            "toml" => "toml",
            "markdown" => "markdown",
            "html" => "html",
            "css" => "css",
            "sql" => "sql",
            "go" => "go",
            "rust" => "rust",
            "c" => "c",
            "cpp" => "cpp",
            "java" => "java",
            "ruby" => "ruby",
            "swift" => "swift",
            "lua" => "lua",
            "csv" => "csv",
            "tsv" => "tsv",
            "csharp" => "csharp",
            "kotlin" => "kotlin",
            "php" => "php",
            "zig" => "zig",
            "scala" => "scala",
            "elixir" => "elixir",
            "proto" => "proto",
            "graphql" => "graphql",
            "cmake" => "cmake",
            "make" => "make",
            "diff" => "diff",
            "svelte" => "svelte",
            "astro" => "astro",
            _ => "text",
        }
    }

    /// The editor for the file showing, made when the file, or what it
    /// holds, is another: code, or markdown as it is written.
    pub(crate) fn sync_file_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_file_editor_only(window, cx);
        self.sync_file_marks(cx);
        // The file written in as it reads, kept as its editor has it.
        if self.doc_canvas_now(window, cx).is_none() && !self.doc_editable() {
            self.doc_canvas = None;
        }
    }

    fn sync_file_editor_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = self.file_editor_want();
        // The same file, changed in the editor and not saved: the editor
        // stays as it is whatever the disk now holds. Saving asks.
        if let (Some(want), Some(ed)) = (&want, &self.file_editor) {
            if ed.key == want.key || (ed.path == want.path && ed.dirty(cx)) {
                return;
            }
        }
        // The editor goes, or is another file's. It is kept, whole, for
        // when the file shows again: what was typed and not saved, and
        // the history ⌘Z walks back through. One with nothing to save is
        // kept for its history alone, a few of them.
        if let Some(ed) = self.file_editor.take() {
            self.file_parked.retain(|p| p.path != ed.path);
            self.file_parked.push(ed);
            let clean: Vec<PathBuf> = self.file_parked.iter().filter(|p| !p.dirty(cx)).map(|p| p.path.clone()).collect();
            if clean.len() > PARKED_CLEAN {
                let gone = &clean[..clean.len() - PARKED_CLEAN];
                self.file_parked.retain(|p| !gone.contains(&p.path));
            }
        }
        self.file_conflict = None;
        let Some(want) = want else { return };
        // The one kept for this file, if what it was made from is what
        // the file still holds, or it has changes of its own.
        if let Some(at) = self.file_parked.iter().position(|p| p.path == want.path) {
            let ed = self.file_parked.remove(at);
            if ed.key == want.key || ed.dirty(cx) {
                self.file_editor = Some(ed);
                return;
            }
        }
        let language = self.editor_language(want.lang);
        // What was typed and not saved is back, over the file it was
        // typed over.
        let draft = self.file_drafts.remove(&want.path).filter(|_| want.saved.is_some());
        let mtime = draft.as_ref().map(|d| d.base).unwrap_or(want.mtime);
        let text = draft.map(|d| d.text).unwrap_or_else(|| want.text.to_string());
        // One step of indent is the file's own, and a new line starts
        // where the language says (`emaki_core::indent`).
        let lang = want.lang;
        let (columns, tabs) = emaki_core::indent::unit(lang, &text);
        let step = if tabs { "\t".to_string() } else { " ".repeat(columns) };
        let state = cx.new(|cx| {
            let mut state = gpui_component::input::EditorState::new(window, cx).language(language).line_number(true).soft_wrap(true).tab_size(gpui_component::input::TabSize { tab_size: columns, hard_tabs: tabs });
            state.set_next_line_indent(move |before, above| Some(emaki_core::indent::after(lang, before, above, &step)));
            // A pair's close as its open is typed, and a pair around a
            // selection, as VS Code has them for the language.
            let (closing, surround) = emaki_core::pairs::for_lang(lang);
            state.set_auto_pairs(gpui_component::input::AutoPairs { closing, surround });
            state.set_value(text, window, cx);
            state
        });
        // A click on a mark in the margin opens that change.
        let opener = cx.entity().downgrade();
        state.update(cx, |s, _| {
            s.set_gutter_click(move |id, at, _, cx| {
                let _ = opener.update(cx, |this, cx| this.open_file_peek(id, at, cx));
            })
        });
        // The head says "not saved" from the first letter, and the
        // margin's marks follow what is typed.
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&state, |this, state, ev: &gpui_component::input::InputEvent, cx| {
            if let gpui_component::input::InputEvent::Change = ev {
                for ed in this.file_editor.iter_mut().chain(this.file_parked.iter_mut()).filter(|ed| ed.state == state) {
                    ed.marks_due = true;
                }
                this.file_writing_changed(&state, cx);
            }
        })
        .detach();
        let path = want.path.clone();
        self.file_editor = Some(FileEditor { key: want.key, path: want.path, lang, state, saved: want.saved, mtime, base: None, marks_due: false, marks_busy: false, hunks: Vec::new(), issues: Vec::new(), issues_for: String::new(), check_serial: 0, check_at_caret: true, spell_marks: None });
        self.read_file_base(path, cx);
        self.file_check_soon(cx);
    }

    /// Ask git for its copy of a file an editor holds, off the main
    /// thread: at the editor's making, after a save, and on the tree's
    /// clock, since a commit or a staging elsewhere changes it.
    fn read_file_base(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let asked = path.clone();
            let base = cx.background_executor().spawn(async move { git::base_text(&asked) }).await.map(std::sync::Arc::<str>::from);
            let _ = this.update(cx, |this, cx| {
                for ed in this.file_editor.iter_mut().chain(this.file_parked.iter_mut()).filter(|ed| ed.path == path) {
                    if ed.base != base {
                        ed.base = base.clone();
                        ed.marks_due = true;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// A click on a mark in the margin: the change it stands for, the
    /// lines git has beside the lines there now, on a card at the click
    /// (`render_file_peek`). Not while the marks are behind the text:
    /// the place would be another's.
    fn open_file_peek(&mut self, id: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(ed) = self.file_editor.as_ref().filter(|ed| !ed.marks_due && !ed.marks_busy) else { return };
        let (Some(hunk), Some(base)) = (ed.hunks.get(id), ed.base.as_ref()) else { return };
        let text = ed.state.read(cx).value().to_string();
        let (bytes, new) = git::lines_of(&text, &hunk.new);
        let old = git::lines_of(base, &hunk.old).1;
        self.file_peek = Some(FilePeek { old, new, bytes, at, can_revert: ed.saved.is_some() });
        self.file_peek_serial += 1;
        cx.notify();
    }

    /// Put git's lines back where the change showing is, as one step of
    /// undo, and put the card away.
    pub(crate) fn revert_file_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = self.file_peek.take() else { return };
        if let Some(ed) = self.file_editor.as_ref().filter(|ed| ed.saved.is_some()) {
            // Still the text the card was opened on.
            if ed.state.read(cx).value().get(peek.bytes.clone()) == Some(peek.new.as_str()) {
                ed.state.update(cx, |s, cx| {
                    s.replace_bytes(peek.bytes.clone(), &peek.old, peek.bytes.start, window, cx);
                    s.focus(window, cx);
                });
            }
        }
        cx.notify();
    }

    /// The card a mark in the margin opens, as VS Code's does in its
    /// own way: what git has there in red, what is there now in green,
    /// and Revert, which puts git's back. Over the file's pane, under
    /// the click or over it; a click off it or Escape puts it away.
    pub(crate) fn render_file_peek(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(peek) = self.file_peek.clone() else { return div().into_any_element() };
        let view = window.viewport_size();
        let pane = self.file_pane_bounds().unwrap_or(Bounds::new(point(px(0.), px(0.)), view));
        let card_w = (pane.size.width - px(24.)).min(px(620.)).max(px(220.));
        let left = (pane.left() + px(12.)).min(view.width - card_w - px(8.)).max(px(8.));
        let up = peek.at.y > view.height * 0.6;
        let (scroll, _) = self.kept_scroll(format!("file-peek-{}", self.file_peek_serial).into(), crate::workbench::Inner::Over);
        let (red, green) = (gpui::rgb(0xF85149), gpui::rgb(0x2EA043));
        let side = |text: &str, sign: &'static str, ink: gpui::Rgba| {
            let wash: Hsla = ink.into();
            v_flex().w_full().children(text.split_inclusive('\n').map(|line| {
                let line = line.trim_end_matches(['\n', '\r']);
                h_flex().w_full().items_start().bg(wash.opacity(0.13)).child(div().w(px(18.)).flex_shrink_0().text_center().text_color(wash).child(sign)).child(div().flex_1().min_w_0().child(if line.is_empty() { " ".to_string() } else { line.to_string() }))
            }))
        };
        let title = match (peek.old.is_empty(), peek.new.is_empty()) {
            (true, _) => t("Added, against git's copy"),
            (_, true) => t("Removed, against git's copy"),
            _ => t("Changed, against git's copy"),
        };
        let card = v_flex()
            .id(("file-peek", self.file_peek_serial as usize))
            .absolute()
            .left(left)
            .w(card_w)
            .map(|d| if up { d.bottom(view.height - peek.at.y + px(10.)) } else { d.top(peek.at.y + px(12.)) })
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .overflow_hidden()
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .px(px(10.))
                    .py(px(6.))
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.muted.opacity(0.4))
                    // A clip is a rectangle: the head's ground is rounded
                    // as the card is, the card's less its border.
                    .rounded_t(px(9.))
                    .child(div().flex_1().min_w_0().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(title))
                    .when(peek.can_revert, |d| {
                        d.child(crate::branches::small_pill("file-peek-revert", "icons/undo-2.svg", t("Revert"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.revert_file_peek(window, cx)
                        })))
                    })
                    .child(Button::new("file-peek-close").ghost().xsmall().icon(Icon::new(IconName::Close)).on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.file_peek = None;
                        cx.notify();
                    }))),
            )
            // Room under the lines, as deep as the card's corner, so a
            // line's ground never stands square past its curve.
            .child(
                v_flex().relative().w_full().pb(px(9.)).child(
                    v_flex()
                        .id(("file-peek-lines", self.file_peek_serial as usize))
                        .w_full()
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .when(!peek.old.is_empty(), |d| d.child(side(&peek.old, "−", red)))
                        .when(!peek.new.is_empty(), |d| d.child(side(&peek.new, "+", green))),
                )
                .vertical_scrollbar(&scroll),
            )
            .with_animation(ElementId::Name(format!("file-peek-in-{}", self.file_peek_serial).into()), Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), move |d, t| d.opacity(t).map(|d| if up { d.mb(px(-5. * (1. - t))) } else { d.mt(px(-5. * (1. - t))) }));
        div()
            .id("file-peek-sheet")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.file_peek = None;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    /// The marks in the editor's margin, as VS Code has them: a green
    /// bar beside lines git does not have, a blue one beside lines that
    /// differ, a red wedge where lines were taken out. They compare
    /// what the editor holds, saved or not, with git's copy of the file
    /// (`git::line_marks`), worked out off the main thread, one working
    /// at a time, again when the text or git's copy changes.
    fn sync_file_marks(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.file_editor.as_mut().filter(|ed| ed.marks_due && !ed.marks_busy) else { return };
        ed.marks_due = false;
        let (state, base) = (ed.state.clone(), ed.base.clone());
        let Some(base) = base else {
            state.update(cx, |s, cx| s.set_gutter_marks(Vec::new(), cx));
            return;
        };
        ed.marks_busy = true;
        let text = state.read(cx).value().to_string();
        cx.spawn(async move |this, cx| {
            let hunks = cx.background_executor().spawn(async move { git::line_hunks(&base, &text) }).await;
            let _ = this.update(cx, |this, cx| {
                let marks = git::hunk_marks(&hunks)
                    .iter()
                    .map(|(id, m)| {
                        let color: Hsla = match m.kind {
                            git::LineChange::Added => gpui::rgb(0x2EA043),
                            git::LineChange::Modified => gpui::rgb(0x0078D4),
                            git::LineChange::Deleted => gpui::rgb(0xF85149),
                        }
                        .into();
                        gpui_component::input::GutterMark { id: *id, lines: m.line..m.line + m.lines, color, gone: m.kind == git::LineChange::Deleted }
                    })
                    .collect();
                state.update(cx, |s, cx| s.set_gutter_marks(marks, cx));
                for ed in this.file_editor.iter_mut().chain(this.file_parked.iter_mut()).filter(|ed| ed.state == state) {
                    ed.marks_busy = false;
                    ed.hunks = hunks.clone();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Everything typed into a file and not saved, written to
    /// `state/file_drafts.json` on the clock when it differs from what
    /// was last written: the app is quit, or replaced by a new build,
    /// with no moment to ask, and what was typed is back at the next
    /// launch.
    pub(crate) fn keep_drafts(&mut self, cx: &mut Context<Self>) {
        let mut all = self.file_drafts.clone();
        for ed in self.file_editor.iter().chain(self.file_parked.iter()).filter(|ed| ed.dirty(cx)) {
            all.insert(ed.path.clone(), Draft { text: ed.state.read(cx).value().to_string(), base: ed.mtime });
        }
        if all == self.drafts_kept && all.is_empty() {
            return;
        }
        let on_disk = match emaki_core::paths::read_json(&drafts_path()) {
            Some(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        };
        // Nothing new, and the file still holds them: another Emaki
        // writing the file (one from before rows had a writer writes
        // its own and nothing else) can leave them out.
        let own = Some(std::process::id() as u64);
        if all == self.drafts_kept && all.keys().all(|p| on_disk.iter().any(|row| row_key(row) == (own, Some(p.to_string_lossy().to_string())))) {
            return;
        }
        let rows = drafts_rows(&all, &on_disk, std::process::id(), DRAFTS_TAKEN.get().map(Vec::as_slice).unwrap_or_default());
        if emaki_core::paths::write_json(&drafts_path(), &serde_json::Value::Array(rows)).is_ok() {
            self.drafts_kept = all;
        }
    }

    /// What the file's pane wants an editor for, if anything: code, or
    /// markdown or a table as it is written.
    fn file_editor_want(&self) -> Option<EditorWant> {
        let v = self.file_view.as_ref()?;
        let (text, lang): (Arc<str>, &'static str) = match &v.body {
            FileBody::Code(text, lang, _) => (v.source.clone().unwrap_or_else(|| text.as_str().into()), *lang),
            // A LaTeX or Typst file is its own words, not the markdown it
            // reads as.
            FileBody::Markdown(text) if self.file_raw => (v.source.clone().unwrap_or_else(|| text.as_str().into()), if written_as(&v.path).is_some() { emaki_core::render_md::lang_for_path(&v.path.to_string_lossy()) } else { "markdown" }),
            // Markdown the pane holds whole has its editor as it reads
            // too: what is written in a block there is written in the
            // editor's text (`doc_edit.rs`), as a table's cell is.
            FileBody::Markdown(text) if v.source.is_some() && text.len() <= doc_edit::DOC_MOST => (v.source.clone()?, if written_as(&v.path).is_some() { emaki_core::render_md::lang_for_path(&v.path.to_string_lossy()) } else { "markdown" }),
            FileBody::Html(text) if self.file_raw => (v.source.clone().unwrap_or_else(|| text.as_str().into()), "html"),
            FileBody::Notebook(_) if self.file_raw => (v.source.clone()?, "json"),
            // A table has its editor whichever way it shows: a cell
            // written in the grid is written in the editor's text, so
            // undo, the dot and saving are the editor's either way.
            FileBody::Table(..) => (v.source.clone()?, if v.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv")) { "tsv" } else { "csv" }),
            FileBody::Picture(..) if self.file_raw => (v.source.clone()?, "html"),
            _ => return None,
        };
        Some(EditorWant { key: format!("{}|{:?}|{}", v.path.display(), v.mtime, text.len()), path: v.path.clone(), text, lang, saved: v.source.clone(), mtime: v.mtime })
    }

    /// Whether the file showing has changes that are not saved: in its
    /// editor, or kept from when it last showed.
    pub(crate) fn file_dirty(&self, cx: &App) -> bool {
        let Some(v) = &self.file_view else { return false };
        self.unsaved(cx).contains(&v.path)
    }

    /// Every file with changes not saved: the one in the editor, those
    /// whose editors are kept, and those typed in a run before this one.
    fn unsaved(&self, cx: &App) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = self.file_editor.iter().chain(self.file_parked.iter()).filter(|ed| ed.dirty(cx)).map(|ed| ed.path.clone()).collect();
        all.extend(self.file_drafts.keys().filter(|p| !all.contains(p)).cloned().collect::<Vec<_>>());
        all.extend(self.word.as_ref().map(|w| w.read(cx)).filter(|w| w.dirty()).map(|w| w.path.clone()));
        all
    }

    /// Whether `then` may go ahead. With changes not saved in the way it
    /// may not, and the question is asked instead (`render_file_ask`):
    /// for closing a file or showing another, of the file showing; for
    /// closing the window or quitting, of every file there is, one at a
    /// time. This is what an editor does, and the reason is the same:
    /// nothing typed goes without the person saying so.
    pub(crate) fn file_guard(&mut self, then: FileThen, cx: &mut Context<Self>) -> bool {
        let unsaved = self.unsaved(cx);
        let path = match &then {
            FileThen::Close | FileThen::Open(_) => self.file_view.as_ref().map(|v| v.path.clone()).filter(|p| unsaved.contains(p)),
            FileThen::CloseWindow | FileThen::Quit => unsaved.into_iter().next(),
        };
        let Some(path) = path else { return true };
        self.file_ask = Some(FileAsk { path, then });
        self.file_ask_serial += 1;
        cx.notify();
        false
    }

    /// The question's answer, and then what was being done.
    pub(crate) fn file_answer(&mut self, answer: FileAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.file_ask.take() else { return };
        window.focus(&self.focus_handle, cx);
        cx.notify();
        let showing = self.file_editor.as_ref().is_some_and(|ed| ed.path == ask.path);
        match answer {
            FileAnswer::Cancel => return,
            FileAnswer::Save if self.word.as_ref().is_some_and(|w| w.read(cx).path == ask.path) => {
                if !self.save_word(cx) {
                    return;
                }
            }
            FileAnswer::Save if showing => {
                self.save_file(window, cx);
                // Not saved after all (the file changed on disk, or could
                // not be written): the row says why, and nothing goes on.
                if self.file_editor.as_ref().is_some_and(|ed| ed.dirty(cx)) {
                    return;
                }
            }
            FileAnswer::Save => {
                // A file not showing: its kept editor's text, or what was
                // typed in an earlier run.
                let kept = self.file_parked.iter().find(|p| p.path == ask.path).map(|p| (p.state.read(cx).value().to_string(), p.lang));
                let lang = emaki_core::render_md::lang_for_path(&ask.path.to_string_lossy());
                let Some((text, lang)) = kept.or_else(|| self.file_drafts.get(&ask.path).map(|d| (d.text.clone(), lang))) else { return };
                let text = if self.cfg.app.format_on_save { formatted(lang, &ask.path, &text, &self.cfg.app.format_langs).ok().flatten().unwrap_or(text) } else { text };
                if let Err(e) = std::fs::write(&ask.path, &text) {
                    let name = ask.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.notice = Some(Notice::error(tf("could not save {name}: {e}", &[("name", &name), ("e", &e)])));
                    return;
                }
                self.file_parked.retain(|p| p.path != ask.path);
                self.file_drafts.remove(&ask.path);
            }
            FileAnswer::Discard if self.word.as_ref().is_some_and(|w| w.read(cx).path == ask.path) => {
                self.word = None;
                self.word_scroll = None;
            }
            FileAnswer::Discard => {
                // The editor goes back to what the file holds, as one
                // step, so even this can be undone while it shows.
                if let Some(ed) = self.file_editor.as_ref().filter(|_| showing) {
                    if let Some(saved) = ed.saved.clone() {
                        ed.state.update(cx, |s, cx| {
                            let len = s.value().len();
                            s.replace_bytes(0..len, &saved, 0, window, cx);
                        });
                    }
                }
                self.file_parked.retain(|p| p.path != ask.path);
                self.file_drafts.remove(&ask.path);
            }
        }
        match ask.then {
            FileThen::Close => self.close_file_view(cx),
            FileThen::Open(path) => self.file_preview(&path, window, cx),
            FileThen::CloseWindow => self.close_window(window, cx),
            FileThen::Quit => self.quit(cx),
        }
    }

    /// Quit, once no file has changes not saved.
    pub(crate) fn quit(&mut self, cx: &mut Context<Self>) {
        if self.file_guard(FileThen::Quit, cx) {
            self.keep_drafts(cx);
            // What the tree removed and still held is the trash's now.
            fs_flush(self.fs_journal.close());
            cx.quit();
        }
    }

    /// Close the window, once no file has changes not saved.
    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Beside another app the window stays, and the host puts it away.
        if crate::beside::on() {
            crate::beside::say(crate::beside::Say::Away(true));
            return;
        }
        if self.file_guard(FileThen::CloseWindow, cx) {
            self.keep_composers(cx);
            self.close_settings(cx);
            self.save_ui_closing(window);
            window.remove_window();
        }
    }

    /// The question over the window, as an editor asks it, in the
    /// window's own card: ↩ saves, Escape cancels.
    pub(crate) fn render_file_ask(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(ask) = self.file_ask.clone() else { return div().into_any_element() };
        // The keyboard is the card's while it is up, not the editor's
        // under it.
        if !self.file_ask_focus.is_focused(window) {
            window.focus(&self.file_ask_focus, cx);
        }
        let name = ask.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // Over the file's pane when the file is the one showing: the
        // question is that pane's. Else in the middle of the window.
        let over = self.file_pane_bounds().filter(|b| self.file_view.as_ref().is_some_and(|v| v.path == ask.path) && b.size.width > px(120.));
        let card_w = over.map(|b| (b.size.width - px(24.)).min(px(420.))).unwrap_or(px(420.));
        // Three buttons in a row, or one under another where the card
        // is too narrow for the row: a row that wrapped put one alone
        // on a line of its own.
        let stack = Self::pills_stack(&[t("Don't Save"), t("Cancel"), t("Save")], card_w.min(self.card_room(420.)) - px(32.));
        let answer = |answer: FileAnswer| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.file_answer(answer, window, cx);
            })
        };
        div()
            .id("file-ask-overlay")
            .track_focus(&self.file_ask_focus)
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .when(over.is_none(), |d| d.flex().flex_col().items_center().pt(px(120.)))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    this.file_answer(FileAnswer::Save, window, cx);
                }
            }))
            .child(
                v_flex()
                    .id("file-ask")
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    .w(card_w)
                    .max_w(gpui::relative(0.94))
                    .map(|d| match over {
                        Some(b) => d.absolute().left(b.left() + (b.size.width - card_w) / 2.).top(b.top() + px(48.)),
                        None => d,
                    })
                    .p(px(16.))
                    .gap(px(10.))
                    .rounded(px(16.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(div().w_full().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(tf("Do you want to save the changes you made to {name}?", &[("name", &name)])))
                    .child(div().w_full().text_size(px(12.5)).line_height(px(19.)).text_color(theme.muted_foreground).child(t("Your changes will be lost if you don't save them.")))
                    .child({
                        let discard = choice_pill("file-ask-discard", "icons/trash.svg", t("Don't Save"), Press::Danger, false, &theme).on_click(answer(FileAnswer::Discard));
                        let cancel = choice_pill("file-ask-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(answer(FileAnswer::Cancel));
                        let save = choice_pill("file-ask-save", "icons/check.svg", t("Save"), Press::Primary, false, &theme).on_click(answer(FileAnswer::Save));
                        if stack {
                            v_flex().w_full().pt(px(2.)).gap(px(8.)).child(save.w_full().justify_center()).child(discard.w_full().justify_center()).child(cancel.w_full().justify_center()).into_any_element()
                        } else {
                            h_flex().w_full().pt(px(2.)).gap(px(8.)).child(discard).child(div().flex_1()).child(cancel).child(save).into_any_element()
                        }
                    })
                    .with_animation(ElementId::Name(format!("file-ask-in-{}", self.file_ask_serial).into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t).mt(px(-6. * (1. - t)))),
            )
            .into_any_element()
    }

    /// ⌘S: what is in the file's editor goes to the file. A file that
    /// was written by someone else since it was read here (the agent,
    /// most often) is not written over at the first asking: the row
    /// under the composer says so, and a second ⌘S does it.
    ///
    /// A language with a formatter is put in its form first
    /// (`emaki_core::format`: R, by Air), in the editor as one step of
    /// undo and then on disk. A file its formatter cannot read is saved
    /// as it is, and the row says why it was not formatted.
    /// The Word document showing is written to its file. Whether it was.
    fn save_word(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.word.clone() else { return false };
        let (path, mtime) = (pane.read(cx).path.clone(), pane.read(cx).mtime);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if on_disk != mtime && self.file_conflict != Some(on_disk) {
            self.file_conflict = Some(on_disk);
            self.notice = Some(Notice::error(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return false;
        }
        self.file_conflict = None;
        let saved = pane.update(cx, |pane, cx| pane.save(cx));
        if let Err(why) = &saved {
            self.notice = Some(Notice::error(tf("could not save {name}: {e}", &[("name", &name), ("e", why)])));
        }
        self.tree.read_at = 0.;
        cx.notify();
        saved.is_ok()
    }

    pub(crate) fn save_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.word.as_ref().is_some_and(|w| w.read(cx).dirty()) && self.file_view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)) {
            self.save_word(cx);
            return;
        }
        let Some(ed) = self.file_editor.as_ref().filter(|ed| ed.dirty(cx)) else { return };
        let (path, mut text) = (ed.path.clone(), ed.state.read(cx).value().to_string());
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut unformatted = None;
        // Off in Settings, a file is saved as typed.
        match if self.cfg.app.format_on_save { formatted(ed.lang, &path, &text, &self.cfg.app.format_langs) } else { Ok(None) } {
            Ok(Some(formed)) => {
                ed.state.update(cx, |s, cx| {
                    let caret = s.cursor().min(formed.len());
                    s.replace_bytes(0..text.len(), &formed, caret, window, cx);
                });
                text = formed;
            }
            Ok(None) => {}
            Err(why) => unformatted = Some(why),
        }
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if on_disk != ed.mtime && self.file_conflict != Some(on_disk) {
            self.file_conflict = Some(on_disk);
            self.notice = Some(Notice::error(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return;
        }
        // Written in place, so the file keeps its permissions.
        if let Err(e) = std::fs::write(&path, &text) {
            self.notice = Some(Notice::error(tf("could not save {name}: {e}", &[("name", &name), ("e", &e)])));
            cx.notify();
            return;
        }
        self.file_conflict = None;
        // Read here and now, not as `show_file` reads: what follows takes
        // the editor's key from the file as saved, and a key from before
        // it would make the editor again.
        if let Some(root) = self.files_root() {
            self.file_reads += 1;
            self.file_reading = false;
            self.put_file(read_file_safe(&path, &root), cx);
        }
        // The editor is the one for what the file now holds: it is not
        // made again, and the caret and the undo history stay.
        let want = self.file_editor_want();
        if let Some(ed) = self.file_editor.as_mut() {
            ed.saved = Some(text.as_str().into());
            ed.mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            if let Some(want) = want.filter(|w| w.path == ed.path) {
                ed.key = want.key;
            }
        }
        self.tree.read_at = 0.;
        self.read_file_base(path.clone(), cx);
        if let Some(why) = unformatted {
            self.notice = Some(Notice::error(tf("{name} is saved but not formatted: {why}.", &[("name", &name), ("why", &why)])));
        }
        cx.notify();
    }

    /// The editor of the table showing, when it can be written in.
    fn table_editor(&self) -> Option<&FileEditor> {
        let v = self.file_view.as_ref().filter(|v| matches!(v.body, FileBody::Table(..)))?;
        self.file_editor.as_ref().filter(|ed| ed.path == v.path && ed.saved.is_some())
    }

    fn table_sep(path: &Path) -> char {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv")) { '\t' } else { ',' }
    }

    /// The table reads as its editor has it.
    fn table_refresh(&mut self, cx: &mut Context<Self>) {
        let Some((path, text)) = self.table_editor().map(|ed| (ed.path.clone(), ed.state.read(cx).value().to_string())) else { return };
        if let Some(v) = self.file_view.as_mut() {
            v.body = edited_body(&path, &text);
        }
        for ed in self.file_editor.iter_mut() {
            ed.marks_due = true;
        }
        cx.notify();
    }

    /// The grid showing: a table's rows and widths, or those of the
    /// workbook's sheet that is chosen.
    fn grid_rows(&self) -> Option<(&Vec<Vec<String>>, &Vec<usize>)> {
        let v = self.file_view.as_ref()?;
        match &v.body {
            FileBody::Table(rows, widths, _) => Some((rows, widths)),
            FileBody::Sheets(sheets) => sheets.get(self.sheet_of(&v.path, sheets.len())).map(|(_, rows, widths, _)| (rows, widths)),
            _ => None,
        }
    }

    /// Which sheet of a workbook shows: the one chosen for that file,
    /// else the first.
    fn sheet_of(&self, path: &Path, sheets: usize) -> usize {
        self.sheet_at.as_ref().filter(|(p, _)| p == path).map(|(_, ix)| *ix).unwrap_or(0).min(sheets.saturating_sub(1))
    }

    /// The cell chosen in the table showing, kept inside what it has.
    fn table_cell(&self) -> Option<(usize, usize)> {
        let v = self.file_view.as_ref()?;
        let (rows, widths) = self.grid_rows()?;
        let at = self.table_at.as_ref().filter(|at| at.path == v.path)?;
        (at.row < rows.len() && at.col < widths.len()).then_some((at.row, at.col))
    }

    /// The block of cells chosen, from its top left to its bottom right,
    /// both inside what the table has: one cell, or the cells between
    /// the chosen one and where the choice was taken to.
    fn table_range(&self) -> Option<((usize, usize), (usize, usize))> {
        let (row, col) = self.table_cell()?;
        let (rows, widths) = self.grid_rows()?;
        let (to_row, to_col) = self.table_at.as_ref().and_then(|at| at.to).map(|(r, c)| (r.min(rows.len() - 1), c.min(widths.len() - 1))).unwrap_or((row, col));
        Some(((row.min(to_row), col.min(to_col)), (row.max(to_row), col.max(to_col))))
    }

    /// The chosen cells as text: a tab between cells and a line a row,
    /// as a spreadsheet copies them.
    fn table_range_text(&self) -> Option<String> {
        let ((r0, c0), (r1, c1)) = self.table_range()?;
        let (rows, _) = self.grid_rows()?;
        Some(rows[r0..=r1].iter().map(|row| row[c0..=c1.min(row.len().saturating_sub(1))].join("\t")).collect::<Vec<_>>().join("\n"))
    }

    /// A cell is chosen: what was being written in another is kept first.
    pub(crate) fn table_select(&mut self, row: usize, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.table_commit(None, window, cx);
        let Some(path) = self.file_view.as_ref().map(|v| v.path.clone()) else { return };
        self.table_at = Some(TableAt { path, row, col, to: None, editing: false });
        window.focus(&self.file_focus, cx);
        self.table_reveal();
        cx.notify();
    }

    /// The choice is taken from the chosen cell to this one: a drag over
    /// the cells, or a ⇧ click.
    fn table_extend(&mut self, row: usize, col: usize, cx: &mut Context<Self>) {
        let Some(at) = self.table_at.as_mut().filter(|at| !at.editing) else { return };
        let to = ((row, col) != (at.row, at.col)).then_some((row, col));
        if at.to != to {
            at.to = to;
            cx.notify();
        }
    }

    /// Where in a cell's words a point across the pane falls, as a count
    /// of bytes: the words are measured as the cell's field sets them.
    fn table_caret(&self, col: usize, words: &str, x: Pixels, window: &Window, cx: &App) -> usize {
        let Some((_, widths)) = self.grid_rows() else { return words.len() };
        let before: f32 = widths[..col.min(widths.len())].iter().map(|w| table_col_w(*w)).sum();
        let left = self.file_view_scroll.bounds().left() + self.file_view_scroll.offset().x + px(before + 8.);
        let run = TextRun { len: words.len(), font: font(cx.theme().font_family.clone()), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(words.to_string().into(), px(12.), &[run], None).closest_index_for_x(x - left)
    }

    /// The cell the choice was last taken to, else the chosen one, is
    /// brought into view.
    fn table_reveal(&self) {
        let Some((row, col)) = self.table_cell() else { return };
        let Some((rows, widths)) = self.grid_rows() else { return };
        let (row, col) = self.table_at.as_ref().and_then(|at| at.to).map(|(r, c)| (r.min(rows.len() - 1), c.min(widths.len() - 1))).unwrap_or((row, col));
        let view = self.file_view_scroll.bounds().size;
        let mut off = self.file_view_scroll.offset();
        let x: f32 = widths[..col].iter().map(|w| table_col_w(*w)).sum();
        let (w, y) = (table_col_w(widths[col]), row as f32 * GRID_ROW);
        let (left, top) = (-f32::from(off.x), -f32::from(off.y));
        // The two heads stand outside the scroller, so its room is the
        // cells' own.
        let (room_w, room_h) = (f32::from(view.width), f32::from(view.height));
        if x < left {
            off.x = px(-x);
        } else if x + w > left + room_w {
            off.x = px(-(x + w - room_w).max(0.).min(x));
        }
        if y < top {
            off.y = px(-y);
        } else if y + GRID_ROW > top + room_h {
            off.y = px(-(y + GRID_ROW - room_h).max(0.));
        }
        self.file_view_scroll.set_offset(off);
    }

    /// The chosen cell is opened for writing, with what it holds, or
    /// with `typed` in its place when a letter opened it.
    pub(crate) fn table_edit(&mut self, typed: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, col)) = self.table_cell() else { return };
        let Some(ed) = self.table_editor() else {
            self.notice = Some(Notice::error(t("this table cannot be changed here: it is a workbook, or a file shown in part")));
            cx.notify();
            return;
        };
        let text = ed.state.read(cx).value().to_string();
        let held = match emaki_core::files::cell_at(&text, Self::table_sep(&ed.path), row, col) {
            Some(emaki_core::files::CellAt::At(span)) => emaki_core::files::cell_value(&text[span]),
            Some(emaki_core::files::CellAt::Short { .. }) => String::new(),
            None => return,
        };
        let value = typed.map(str::to_string).unwrap_or(held);
        self.table_input.update(cx, |s, cx| {
            s.set_value(value, window, cx);
            s.focus(window, cx);
        });
        if let Some(at) = self.table_at.as_mut() {
            at.editing = true;
            at.to = None;
        }
        cx.notify();
    }

    /// What was written in the cell goes into the file's text, in that
    /// cell's place and nowhere else: the rest of the file keeps its
    /// quotes and its line ends. Then, with `step`, the cell that many
    /// rows and columns on is chosen.
    pub(crate) fn table_commit(&mut self, step: Option<(isize, isize)>, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.table_at.as_ref().is_some_and(|at| at.editing);
        if editing {
            if let Some(at) = self.table_at.as_mut() {
                at.editing = false;
            }
            let value = self.table_input.read(cx).value().to_string();
            self.table_write(&value, window, cx);
            window.focus(&self.file_focus, cx);
        }
        if let Some((rows, cols)) = step {
            self.table_step(rows, cols, false, cx);
        }
        cx.notify();
    }

    /// Leave the cell as it was.
    pub(crate) fn table_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.table_at.as_mut() {
            at.editing = false;
        }
        window.focus(&self.file_focus, cx);
        cx.notify();
    }

    /// Put `value` in the chosen cell, as one step of the editor's undo.
    fn table_write(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, col)) = self.table_cell() else { return };
        self.table_put(row, col, value, window, cx);
        self.table_refresh(cx);
    }

    /// Every chosen cell is emptied, the last first, so a cell's place
    /// in the text is still where it was read. A step of undo a cell.
    fn table_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(((r0, c0), (r1, c1))) = self.table_range() else { return };
        for row in (r0..=r1).rev() {
            for col in (c0..=c1).rev() {
                self.table_put(row, col, "", window, cx);
            }
        }
        self.table_refresh(cx);
    }

    /// `value` into the cell at `row` and `col` of the file's text. The
    /// grid is not read again here (`table_refresh`).
    fn table_put(&mut self, row: usize, col: usize, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.table_editor() else { return };
        let (state, sep) = (ed.state.clone(), Self::table_sep(&ed.path));
        let text = state.read(cx).value().to_string();
        let (span, written) = match emaki_core::files::cell_at(&text, sep, row, col) {
            Some(emaki_core::files::CellAt::At(span)) => {
                let was = &text[span.clone()];
                if emaki_core::files::cell_value(was) == value {
                    return;
                }
                let written = emaki_core::files::cell_written(value, sep, was.starts_with('"'));
                (span, written)
            }
            // A row that ends before this column is made long enough.
            Some(emaki_core::files::CellAt::Short { end, cells }) => {
                if value.is_empty() {
                    return;
                }
                (end..end, format!("{}{}", sep.to_string().repeat(col + 1 - cells), emaki_core::files::cell_written(value, sep, false)))
            }
            None => return,
        };
        let caret = span.start + written.len();
        state.update(cx, |s, cx| s.replace_bytes(span, &written, caret, window, cx));
    }

    /// The choice moves by rows and columns, and stops at the edges.
    /// With `extend` (⇧ and an arrow) the chosen cell stays and the far
    /// corner of the block moves.
    fn table_step(&mut self, rows: isize, cols: isize, extend: bool, cx: &mut Context<Self>) {
        let Some((all, widths)) = self.grid_rows() else { return };
        let (n_rows, n_cols) = (all.len() as isize, widths.len() as isize);
        let step = |(row, col): (usize, usize)| ((row as isize + rows).clamp(0, (n_rows - 1).max(0)) as usize, (col as isize + cols).clamp(0, (n_cols - 1).max(0)) as usize);
        if let Some(at) = self.table_at.as_mut() {
            if extend {
                let to = step(at.to.unwrap_or((at.row, at.col)));
                at.to = (to != (at.row, at.col)).then_some(to);
            } else {
                (at.row, at.col) = step((at.row, at.col));
                at.to = None;
            }
        }
        self.table_reveal();
        cx.notify();
    }

    /// `EMAKI_GO=cell:<row>,<col>` chooses a cell (from 0),
    /// `cell:to:<row>,<col>` takes the choice to another,
    /// `cell:type:<words>` writes in it and goes down a row,
    /// `cell:open` opens it and leaves the field up, `cell:undo` is ⌘Z.
    pub(crate) fn table_probe(&mut self, step: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(words) = step.strip_prefix("type:") {
            self.table_edit(Some(words), window, cx);
            self.table_commit(Some((1, 0)), window, cx);
        } else if let Some((row, col)) = step.strip_prefix("to:").and_then(|to| to.split_once(',')).and_then(|(r, c)| Some((r.parse().ok()?, c.parse().ok()?))) {
            self.table_extend(row, col, cx);
            self.table_reveal();
        } else if step == "open" {
            self.table_edit(None, window, cx);
        } else if step == "undo" {
            if let Some(state) = self.table_editor().map(|ed| ed.state.clone()) {
                state.update(cx, |s, cx| s.undo_step(window, cx));
                self.table_refresh(cx);
            }
        } else if let Some((row, col)) = step.split_once(',').and_then(|(r, c)| Some((r.parse().ok()?, c.parse().ok()?))) {
            self.table_select(row, col, window, cx);
        }
    }

    /// The table's keys, with a cell chosen and none being written in:
    /// the arrows and Tab move, ⇧ and an arrow takes the choice further,
    /// ↩ opens the cell, Delete empties what is chosen, ⌘C copies it, a
    /// letter opens the cell with that letter in place of what it held,
    /// and undo and redo are the editor's.
    fn table_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_raw || !self.file_focus.is_focused(window) || self.table_cell().is_none() || self.table_at.as_ref().is_some_and(|at| at.editing) {
            return;
        }
        let m = e.keystroke.modifiers;
        match e.keystroke.key.as_str() {
            "up" => self.table_step(-1, 0, m.shift, cx),
            "down" => self.table_step(1, 0, m.shift, cx),
            "left" => self.table_step(0, -1, m.shift, cx),
            "right" => self.table_step(0, 1, m.shift, cx),
            "tab" => self.table_step(0, if m.shift { -1 } else { 1 }, false, cx),
            "enter" => self.table_edit(None, window, cx),
            "backspace" | "delete" if self.table_editor().is_some() => self.table_clear(window, cx),
            "z" if m.secondary() => {
                let Some(state) = self.table_editor().map(|ed| ed.state.clone()) else { return };
                state.update(cx, |s, cx| if m.shift { s.redo_step(window, cx) } else { s.undo_step(window, cx) });
                self.table_refresh(cx);
            }
            "c" if m.secondary() => {
                let Some(text) = self.table_range_text() else { return };
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            _ => match e.keystroke.key_char.as_deref().filter(|c| !m.secondary() && !m.control && !c.chars().any(char::is_control)) {
                Some(typed) => {
                    let typed = typed.to_string();
                    self.table_edit(Some(&typed), window, cx)
                }
                None => return,
            },
        }
        cx.stop_propagation();
    }

    /// A table's cells: lines between them and every other row a shade
    /// darker; the chosen cell outlined, and the block chosen with it
    /// washed. A press chooses a cell, a drag or a ⇧ press takes the
    /// choice to another, and a second press opens the cell, in a field
    /// that stands in the cell's place, with the caret where the press
    /// was. The heads are `render_table_heads`.
    fn render_table(&self, v: &FileView, rows: &[Vec<String>], widths: &[usize], more: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let at = self.table_at.as_ref().filter(|at| at.path == v.path);
        let chosen = at.map(|at| (at.row, at.col));
        let editing = at.is_some_and(|at| at.editing);
        let block = at.and_then(|_| self.table_range());
        let total: f32 = widths.iter().map(|w| table_col_w(*w)).sum();
        let (line, stripe) = (theme.border, theme.foreground.opacity(if theme.mode.is_dark() { 0.035 } else { 0.03 }));
        let field_focus = self.table_input.read(cx).focus_handle(cx);
        let body = v_flex().text_size(px(12.)).children(rows.iter().enumerate().map(|(ix, row)| {
            h_flex()
                .h(px(GRID_ROW))
                .flex_shrink_0()
                .border_b_1()
                .border_color(line)
                .when(ix % 2 == 1, |d| d.bg(stripe))
                .when(ix == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                .children(row.iter().zip(widths).enumerate().map(|(col, (cell, chars))| {
                    let here = chosen == Some((ix, col));
                    let within = block.is_some_and(|((r0, c0), (r1, c1))| (r0..=r1).contains(&ix) && (c0..=c1).contains(&col));
                    let base = div().relative().w(px(table_col_w(*chars))).h_full().flex_shrink_0().border_r_1().border_color(line).flex().items_center();
                    if here && editing {
                        return base
                            .child(
                                div()
                                    .id("table-field")
                                    .key_context(crate::workbench::FIND_CONTEXT)
                                    .on_action(cx.listener(|this, _: &crate::workbench::Escape, window, cx| this.table_cancel(window, cx)))
                                    .track_focus(&field_focus)
                                    .role(Role::TextInput)
                                    .aria_label(t("Cell"))
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .bg(theme.background)
                                    .font_weight(FontWeight::NORMAL)
                                    .text_size(px(12.))
                                    .child(
                                        // A size of its own: the
                                        // toolkit's field then pads its
                                        // words as far as a cell pads
                                        // its, and sets them as large.
                                        gpui_component::input::Input::new(&self.table_input).with_size(gpui_component::Size::Size(px(12. / 0.875))).appearance(false).bordered(false).on_secondary_click(self.input_menu(&self.table_input, false, cx)),
                                    ),
                            )
                            // The outline is laid over the field, not
                            // set around it: as a border of the field
                            // it moved the words in from where the
                            // cell had them.
                            .child(div().absolute().inset_0().border_2().border_color(theme.primary))
                            .into_any_element();
                    }
                    base.px(px(8.))
                        .cursor_default()
                        .child(div().min_w_0().truncate().child(cell.clone()))
                        .when(within, |d| d.child(div().absolute().inset_0().bg(theme.primary.opacity(0.08))))
                        .when(here, |d| d.child(div().absolute().inset_0().border_2().border_color(theme.primary)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                if e.modifiers.shift && this.table_cell().is_some() {
                                    this.table_commit(None, window, cx);
                                    this.table_extend(ix, col, cx);
                                    return;
                                }
                                this.table_select(ix, col, window, cx);
                                this.table_drag = e.click_count < 2;
                                if e.click_count >= 2 {
                                    this.table_edit(None, window, cx);
                                    if this.table_at.as_ref().is_some_and(|at| at.editing) {
                                        // The caret goes where the press was.
                                        let words = this.table_input.read(cx).value().to_string();
                                        let caret = this.table_caret(col, &words, e.position.x, window, cx);
                                        this.table_input.update(cx, |s, cx| s.set_selected_range(caret..caret, cx));
                                        // The keyboard is the field's: the
                                        // pane takes it at every press in
                                        // it that is not said to be
                                        // someone's, and took it from the
                                        // field as it opened.
                                        window.prevent_default();
                                    }
                                }
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                            if this.table_drag && e.pressed_button == Some(MouseButton::Left) {
                                this.table_extend(ix, col, cx);
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                // A press on one of several chosen is
                                // about them all; elsewhere it chooses.
                                let several = this.table_at.as_ref().is_some_and(|at| at.to.is_some());
                                let inside = this.table_range().is_some_and(|((r0, c0), (r1, c1))| (r0..=r1).contains(&ix) && (c0..=c1).contains(&col));
                                if !(several && inside) {
                                    this.table_select(ix, col, window, cx);
                                }
                                let Some((rows, _)) = this.grid_rows() else { return };
                                let items = match this.table_range_text().filter(|_| several && inside) {
                                    Some(cells) => vec![(t("Copy Cells"), MenuDo::Copy(cells))],
                                    None => vec![(t("Copy Cell"), MenuDo::Copy(rows[ix][col].clone())), (t("Copy Row"), MenuDo::Copy(rows[ix].join("\t")))],
                                };
                                this.file_pane_menu(items, e.position, cx);
                            }),
                        )
                        .into_any_element()
                }))
        }));
        // The width is said outright: stretched across the scroller, the
        // grid was as wide as the pane and nothing scrolled sideways.
        v_flex()
            .w(px(total))
            .flex_shrink_0()
            .child(body)
            .when(more && v.rows_all.is_none(), |d| d.child(div().p(px(12.)).text_size(px(12.)).text_color(theme.muted_foreground).child(tf("Only the first {n} rows are shown. Open the file for the rest.", &[("n", &TABLE_ROWS)]))))
            // A file that says how many rows it has: that, whether or
            // not all of them are here. The first row is the names.
            .children(v.rows_all.map(|all| {
                let ncols = widths.len();
                let (rows, cols) = (count(all, "{n} row", "{n} rows"), count(ncols, "{n} column", "{n} columns"));
                div().p(px(12.)).text_size(px(12.)).text_color(theme.muted_foreground).child(if more { tf("{rows}, {cols}. The first {n} are shown.", &[("rows", &rows), ("cols", &cols), ("n", &crate::format::thousands(TABLE_ROWS))]) } else { tf("{rows}, {cols}.", &[("rows", &rows), ("cols", &cols)]) })
            }))
            .into_any_element()
    }

    /// A grid's two heads: the columns' letters in a row over the cells
    /// and the rows' numbers in a column at their left, the corner
    /// between them in the first. Neither is in the scroller. Each is a
    /// strip of its own that cuts what it holds, and what it holds is
    /// moved along the strip by the scroll the cells have that way, so
    /// the letters cannot go up or down and the numbers cannot go
    /// sideways. Laid over the cells in the scroller and moved against
    /// both scrolls, they shook, and stood off their place by whatever
    /// the scroller put around its content.
    fn render_table_heads(&self, v: &FileView, rows: usize, widths: &[usize], cx: &App) -> (AnyElement, AnyElement) {
        let theme = cx.theme().clone();
        // The offset held to the cells' room, as their layout holds it:
        // a wheel that reaches an edge pushes the handle's offset past it
        // (gpui's scroller adds each step and clamps only when it lays
        // its content out, which is after this is drawn), and read as it
        // was the heads ran past the cells by a step and sprang back at
        // every step of a scroll into the edge.
        let (off, max) = (self.file_view_scroll.offset(), self.file_view_scroll.max_offset());
        let band = self.grid_band();
        let off = point(off.x.clamp(-max.x.max(px(0.)), px(0.)) + px(band.0), off.y.clamp(-max.y.max(px(0.)), px(0.)) + px(band.1));
        let block = self.table_at.as_ref().filter(|at| at.path == v.path).and_then(|_| self.table_range());
        let (line, head_bg, lit) = (theme.border, theme.sidebar, theme.primary.opacity(0.16));
        let head = |here: bool, d: Div| d.flex_shrink_0().flex().items_center().justify_center().border_color(line).text_color(if here { theme.foreground } else { theme.muted_foreground }).when(here, |d| d.bg(lit));
        let letters = h_flex().relative().left(off.x).h_full().children(widths.iter().enumerate().map(|(col, chars)| {
            let here = block.is_some_and(|((_, c0), (_, c1))| (c0..=c1).contains(&col));
            head(here, div().w(px(table_col_w(*chars))).h_full().border_r_1()).child(v.kinds.get(col).cloned().unwrap_or_else(|| column_name(col)))
        }));
        let numbers = v_flex().relative().top(off.y).children((0..rows).map(|ix| {
            let here = block.is_some_and(|((r0, _), (r1, _))| (r0..=r1).contains(&ix));
            head(here, div().w_full().h(px(GRID_ROW)).border_b_1()).child((ix + 1).to_string())
        }));
        let top = h_flex()
            .h(px(GRID_HEAD))
            .flex_shrink_0()
            .bg(head_bg)
            .border_b_1()
            .border_color(line)
            .text_size(px(11.))
            .child(div().w(px(GRID_NUM)).h_full().flex_shrink_0().border_r_1().border_color(line))
            .child(div().flex_1().min_w_0().h_full().overflow_hidden().child(letters))
            .into_any_element();
        let side = div().w(px(GRID_NUM)).h_full().flex_shrink_0().overflow_hidden().bg(head_bg).border_r_1().border_color(line).text_size(px(11.)).child(numbers).into_any_element();
        (top, side)
    }

    /// A scroll step over a grid: what of it goes past an edge the cells
    /// stand at pulls them that way (`grid_pull`), as a Mac's lists
    /// stretch at their ends, in two parts. While fingers are on the pad
    /// (from `TouchPhase::Started` to `Ended`) the cells follow them out,
    /// for as long as they push; lifted, the cells come back over
    /// `GRID_BACK`. What has no fingers behind it (a mouse's wheel, the
    /// momentum after they lift) bounces by itself: let go `GRID_HOLD`
    /// after its last step or `GRID_HOLD_MOST` after its first, and the
    /// steps that go on pushing with no pause pull nothing more. A step
    /// the other way lets go at once.
    pub(crate) fn grid_push(&self, delta: Point<Pixels>, phase: TouchPhase) {
        if !self.file_view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Table(..) | FileBody::Sheets(..))) {
            return;
        }
        let (off, max) = (self.file_view_scroll.offset(), self.file_view_scroll.max_offset());
        // From the offset held to the room: the scroller's own step may
        // have run it past the edge already.
        let past = |at: Pixels, d: Pixels, max: Pixels| {
            let max = f32::from(max).max(0.);
            let (at, d) = (f32::from(at).clamp(-max, 0.), f32::from(d));
            let to = at + d;
            if to > 0. && d > 0. {
                to.min(d)
            } else if to < -max && d < 0. {
                (to + max).max(d)
            } else {
                0.
            }
        };
        let (dx, dy) = (past(off.x, delta.x, max.x), past(off.y, delta.y, max.y));
        let now = std::time::Instant::now();
        let mut g = self.grid_pull.get();
        let pushing = dx != 0. || dy != 0.;
        // Fingers put down begin a stroke of their own; lifted, what they
        // pulled comes back.
        match phase {
            TouchPhase::Started => {
                g.touch = true;
                g.last = None;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                g.touch = false;
                if g.back.is_none() && (g.x != 0. || g.y != 0.) {
                    g.back = Some((now, (band(g.x), band(g.y))));
                }
                g.last = Some(now);
                self.grid_pull.set(g);
                return;
            }
            TouchPhase::Moved => {}
        }
        let still = g.last.is_some_and(|l| now.duration_since(l) < GRID_QUIET);
        if g.back.is_some() {
            // Let go: what goes on pushing into the edge with no pause
            // and no fingers (a flick's momentum) pulls nothing. A step
            // that pushes nowhere ends that, and so does a pause or a
            // touch: the next push pulls anew, from where the cells
            // stand on their way back.
            if pushing && still && !g.touch {
                g.last = Some(now);
                self.grid_pull.set(g);
                return;
            }
            if !pushing {
                g.last = None;
                self.grid_pull.set(g);
                return;
            }
            let (bx, by) = self.grid_band();
            g = GridPull { x: unband(bx), y: unband(by), touch: g.touch, ..Default::default() };
        }
        let turned = |pull: f32, d: f32| pull != 0. && d != 0. && d.signum() == -pull.signum();
        if turned(g.x, f32::from(delta.x)) || turned(g.y, f32::from(delta.y)) {
            g.back = Some((now, (band(g.x), band(g.y))));
            g.last = Some(now);
            self.grid_pull.set(g);
            return;
        }
        if !pushing {
            self.grid_pull.set(g);
            return;
        }
        g.x += dx;
        g.y += dy;
        g.first.get_or_insert(now);
        g.last = Some(now);
        self.grid_pull.set(g);
    }

    /// Whether a grid's cells, standing off their place, are moving and
    /// want the next frame: only on their way back. Held, nothing moves
    /// until the hold ends, so a timer draws the window once then
    /// (`grid_band` lets go at that draw), and none is set again while
    /// one waits; one that fires before a hold moved on sets the next.
    pub(crate) fn grid_wake(&self, cx: &mut Context<Self>) -> bool {
        let mut g = self.grid_pull.get();
        if g.back.is_some() {
            return true;
        }
        let Some(last) = g.last else { return false };
        let now = std::time::Instant::now();
        let due = if g.touch { last + GRID_HOLD_TOUCH } else { (last + GRID_HOLD).min(g.first.map_or(last + GRID_HOLD, |f| f + GRID_HOLD_MOST)) };
        if g.wake.is_some_and(|w| w > now) {
            return false;
        }
        g.wake = Some(due);
        self.grid_pull.set(g);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(due.saturating_duration_since(std::time::Instant::now())).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        false
    }

    /// How far a grid's cells and heads stand off their place now: a
    /// little of the pull past its edges, never more than `GRID_BAND`,
    /// and once let go, that coming back to nothing over `GRID_BACK`,
    /// easing out. Held by fingers it waits for them, or for
    /// `GRID_HOLD_TOUCH` with no step, should their lifting go unseen.
    pub(crate) fn grid_band(&self) -> (f32, f32) {
        let mut g = self.grid_pull.get();
        let now = std::time::Instant::now();
        if g.back.is_none() && (g.x != 0. || g.y != 0.) {
            let since_last = g.last.map(|l| now.duration_since(l)).unwrap_or_default();
            let let_go = if g.touch { since_last >= GRID_HOLD_TOUCH } else { since_last >= GRID_HOLD || g.first.is_some_and(|f| now.duration_since(f) >= GRID_HOLD_MOST) };
            if let_go {
                g.back = Some((now, (band(g.x), band(g.y))));
                self.grid_pull.set(g);
            }
        }
        match g.back {
            Some((at, (bx, by))) => {
                let t = (now.duration_since(at).as_secs_f32() / GRID_BACK.as_secs_f32()).min(1.);
                if t >= 1. {
                    return (0., 0.);
                }
                // What is left of it: a cubic ease out, quick at first.
                let k = (1. - t).powi(3);
                (bx * k, by * k)
            }
            None => (band(g.x), band(g.y)),
        }
    }

    /// The file showing as it reads or as it is written, whichever it is
    /// not now: ⇧⌘V (`ToggleRaw`), wherever the keyboard is. False when
    /// no file that shows both ways is showing.
    pub(crate) fn toggle_file_raw(&mut self, cx: &mut Context<Self>) -> bool {
        let two = self.file_pane_shown() && self.file_view.as_ref().is_some_and(shows_two_ways);
        if two {
            self.set_file_raw(!self.file_raw, cx);
        }
        two
    }

    /// How files that show two ways open, from Settings: saved, and the
    /// file showing turned to it.
    pub(crate) fn set_file_view(&mut self, raw: bool, cx: &mut Context<Self>) {
        self.cfg.app.file_view = if raw { "raw" } else { "rendered" }.into();
        self.save_app_config();
        self.set_file_raw(raw, cx);
        cx.notify();
    }

    /// Markdown as it reads, or as it is written.
    fn set_file_raw(&mut self, raw: bool, cx: &mut Context<Self>) {
        if self.file_raw != raw {
            // As it reads, with changes not saved in its editor: it reads
            // as the editor has it, not as the disk does.
            if !raw {
                let edited = self.file_editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| (ed.path.clone(), ed.state.read(cx).value().to_string()));
                if let (Some((path, text)), Some(v)) = (edited, self.file_view.as_mut()) {
                    if v.path == path {
                        v.body = edited_body(&path, &text);
                    }
                }
            }
            self.file_raw = raw;
            // The keyboard to the view turned to.
            self.file_focus_due = true;
            self.file_mode_serial += 1;
            self.file_serial += 1;
            self.file_view_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    /// Where the wheel is over the file's pane.
    pub(crate) fn file_pane_bounds(&self) -> Option<Bounds<Pixels>> {
        self.file_pane_shown().then(|| self.file_scroller().bounds())
    }

    /// What scrolls in the file's pane: a Word document's pages while one
    /// shows, which are drawn by a view of their own, else the pane's own
    /// scroller. Read from the pane's alone, the router took a Word
    /// document for whatever its stale bounds had been.
    pub(crate) fn file_scroller(&self) -> ScrollHandle {
        match (&self.word_scroll, &self.file_view) {
            (Some(pages), Some(v)) if matches!(v.body, FileBody::Word) => pages.clone(),
            _ => self.file_view_scroll.clone(),
        }
    }

    fn file_menu(&mut self, node: Option<&Node>, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let item = |label: &'static str, what: FileDo, path: &Path| (label, MenuDo::File(what, path.to_path_buf()));
        let rule = || ("", MenuDo::Rule);
        // Paste is offered only with a file on the clipboard to paste.
        let paste = !self.clipboard_files(cx).is_empty();
        // In groups, a line between them: what opens it, what it gives
        // the message or the clipboard, what moves it on the clipboard,
        // and what changes it on disk, Move to Trash last.
        let mut items = match node {
            Some(n) if n.dir => vec![
                item(t(crate::sys::OPEN_FOLDER_LABEL), FileDo::Open, &n.path),
                rule(),
                item(t("New File"), FileDo::NewFile, &n.path),
                item(t("New Folder"), FileDo::NewFolder, &n.path),
                rule(),
                item(t("Add to Message"), FileDo::Mention, &n.path),
                item(t("Copy Path"), FileDo::CopyPath, &n.path),
                item(t("Copy Relative Path"), FileDo::CopyRel, &n.path),
                rule(),
                item(t("Cut"), FileDo::Cut, &n.path),
                item(t("Copy"), FileDo::Copy, &n.path),
                item(t("Duplicate"), FileDo::Duplicate, &n.path),
                rule(),
                item(t("Rename"), FileDo::Rename, &n.path),
                item(t(crate::sys::TRASH_LABEL), FileDo::Trash, &n.path),
            ],
            Some(n) => {
                let mut items = vec![item(t("Open"), FileDo::Open, &n.path), item(t(crate::sys::REVEAL_LABEL), FileDo::Reveal, &n.path)];
                if self.tree.changed.iter().any(|(p, _)| *p == n.path) {
                    items.push(item(t("Show Changes"), FileDo::Changes, &n.path));
                }
                items.extend([
                    rule(),
                    item(t("Add to Message"), FileDo::Mention, &n.path),
                    item(t("Copy Path"), FileDo::CopyPath, &n.path),
                    item(t("Copy Relative Path"), FileDo::CopyRel, &n.path),
                    rule(),
                    item(t("Cut"), FileDo::Cut, &n.path),
                    item(t("Copy"), FileDo::Copy, &n.path),
                    item(t("Duplicate"), FileDo::Duplicate, &n.path),
                    rule(),
                    item(t("Rename"), FileDo::Rename, &n.path),
                    item(t(crate::sys::TRASH_LABEL), FileDo::Trash, &n.path),
                ]);
                items
            }
            None => vec![
                item(t(crate::sys::OPEN_FOLDER_LABEL), FileDo::Open, &root),
                rule(),
                item(t("New File"), FileDo::NewFile, &root),
                item(t("New Folder"), FileDo::NewFolder, &root),
                rule(),
                item(t("Copy Path"), FileDo::CopyPath, &root),
                rule(),
                item(t("Collapse All Folders"), FileDo::Collapse, &root),
            ],
        };
        // After Copy, or on the folder's own menu after New Folder.
        if paste {
            let target = node.map(|n| n.path.clone()).unwrap_or(root);
            let after = items.iter().position(|(label, _)| *label == t("Copy") || (node.is_none() && *label == t("New Folder"))).map(|at| at + 1).unwrap_or(items.len());
            items.insert(after, item(t("Paste"), FileDo::Paste, &target));
        }
        self.open_menu(at, items, cx);
    }

    /// A choice from the files panel's menu.
    /// The rectangle follows the pointer, and the rows it lies over are
    /// the ones chosen. A press that has not moved a few points is still
    /// a click. Every row is one height and the list starts at the
    /// scroller's top, so a row's place is its number.
    fn tree_band_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((from, _)) = self.tree_band else { return };
        if !self.tree_band_live && (at.x - from.x).abs() < px(4.) && (at.y - from.y).abs() < px(4.) {
            return;
        }
        self.tree_band = Some((from, at));
        self.tree_band_live = true;
        let Some(root) = self.files_root() else { return };
        let top = self.files_scroll.bounds().top() + self.files_scroll.offset().y + px(crate::look::ROW_BREATH);
        let (first, last) = (from.y.min(at.y), from.y.max(at.y));
        self.tree.picked = None;
        self.tree.marked = self
            .tree
            .rows(&root)
            .into_iter()
            .enumerate()
            .filter_map(|(ix, row)| {
                let y = top + TREE_ROW_H * ix as f32;
                match row {
                    Row::Node(node, _, _) if y < last && y + TREE_ROW_H > first => Some(node.path),
                    _ => None,
                }
            })
            .collect();
        cx.notify();
    }

    fn tree_band_end(&mut self, cx: &mut Context<Self>) {
        if self.tree_band.take().is_some() {
            cx.notify();
        }
    }

    /// A right click on one of several rows chosen together: what can be
    /// asked of them all at once.
    fn files_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let paths = self.tree.marked.clone();
        let item = |label: &'static str, what: FileDo| (label, MenuDo::Files(what, paths.clone()));
        let items = vec![item(t("Add to Message"), FileDo::Mention), item(t("Copy Paths"), FileDo::CopyPath), item(t("Copy Relative Paths"), FileDo::CopyRel), ("", MenuDo::Rule), item(t("Cut"), FileDo::Cut), item(t("Duplicate"), FileDo::Duplicate), ("", MenuDo::Rule), item(t(crate::sys::TRASH_LABEL), FileDo::Trash)];
        self.open_menu(at, items, cx);
    }

    /// What `files_menu` offers, done to each: the paths go to the
    /// clipboard a line each, and the rest is `file_do` in turn.
    pub(crate) fn files_do(&mut self, what: FileDo, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        match what {
            FileDo::CopyPath | FileDo::CopyRel => {
                let lines: Vec<String> = paths.iter().map(|p| if what == FileDo::CopyRel { p.strip_prefix(&root).unwrap_or(p).to_string_lossy().to_string() } else { p.to_string_lossy().to_string() }).collect();
                cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
                self.notice = Some(Notice::said(t("copied")));
            }
            FileDo::Mention => {
                for path in tops_of(&paths) {
                    self.file_do(what, path, window, cx);
                }
            }
            FileDo::Trash => self.tree_trash(paths, cx),
            FileDo::Cut => self.tree_cut(paths, cx),
            FileDo::Duplicate => self.tree_duplicate(paths, cx),
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn file_do(&mut self, what: FileDo, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().to_string();
        let copy = |text: String, this: &mut Self, cx: &mut Context<Self>| {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            this.notice = Some(Notice::said(t("copied")));
        };
        match what {
            FileDo::Changes => self.open_changes(Some(path), cx),
            FileDo::Open => crate::sys::open_path(&path),
            FileDo::Reveal => crate::sys::reveal_path(&path),
            FileDo::CopyPath => copy(path.to_string_lossy().to_string(), self, cx),
            FileDo::CopyRel => copy(rel, self, cx),
            FileDo::Mention => self.file_mention(&path, window, cx),
            FileDo::Copy => self.tree_copy(&path, cx),
            FileDo::Cut => self.tree_cut(vec![path], cx),
            FileDo::Duplicate => self.tree_duplicate(vec![path], cx),
            FileDo::Paste => self.tree_paste(&path, cx),
            FileDo::Rename | FileDo::NewFile | FileDo::NewFolder => {
                let (prompt, value) = match what {
                    FileDo::Rename => (FilePrompt::Rename(path.clone()), path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                    FileDo::NewFile => (FilePrompt::NewFile(path), String::new()),
                    _ => (FilePrompt::NewFolder(path), String::new()),
                };
                // The folder a new one goes in is open, so its row is
                // where the name is typed.
                if let FilePrompt::NewFile(dir) | FilePrompt::NewFolder(dir) = &prompt {
                    self.tree.shut.remove(&root);
                    if *dir != root && self.tree.open.insert(dir.clone()) {
                        self.tree.kids.remove(dir);
                    }
                }
                // A rename begins with the name selected up to its
                // extension, as a file manager's does.
                let stem = match &prompt {
                    FilePrompt::Rename(path) if !path.is_dir() => Path::new(&value).file_stem().map(|s| s.len()).filter(|n| *n > 0).unwrap_or(value.len()),
                    _ => value.len(),
                };
                self.file_prompt = Some(prompt);
                self.tree_input.update(cx, |s, cx| {
                    s.set_value(value, window, cx);
                    s.focus(window, cx);
                    s.set_selected_range(0..stem, cx);
                });
            }
            FileDo::Collapse => self.tree_collapse(cx),
            FileDo::Trash => self.tree_trash(vec![path], cx),
        }
        cx.notify();
    }

    /// The files the clipboard holds: what the file manager or another
    /// app copied, else the one copied here when the clipboard still
    /// says so (where a file cannot be put on it as a file, its path is,
    /// and a copy made since of anything else is not pasted as that
    /// file).
    fn clipboard_files(&self, cx: &App) -> Vec<PathBuf> {
        let Some(item) = cx.read_from_clipboard() else { return Vec::new() };
        let files: Vec<PathBuf> = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        if !files.is_empty() {
            return files;
        }
        let text = item.text().unwrap_or_default();
        self.file_clip.iter().filter(|clip| clip.to_string_lossy() == text.trim()).cloned().collect()
    }

    /// ⌘C on a row, or Copy on its menu: the file itself goes to the
    /// clipboard, to be pasted here or in the file manager.
    pub(crate) fn tree_copy(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !crate::sys::copy_file(path) {
            cx.write_to_clipboard(ClipboardItem::new_string(path.to_string_lossy().to_string()));
        }
        self.file_clip = Some(path.to_path_buf());
        self.notice = Some(Notice::said(tf("{name} copied", &[("name", &path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())])));
        cx.notify();
    }

    /// ⌘V, or Paste: every file on the clipboard is copied into the
    /// folder `at` is, or the folder the file `at` is in, under a name
    /// that is free there. Nothing is written over.
    pub(crate) fn tree_paste(&mut self, at: &Path, cx: &mut Context<Self>) {
        // What was cut here is moved, while it is all still there.
        let cut = std::mem::take(&mut self.file_cut);
        if !cut.is_empty() && cut.iter().all(|p| p.exists()) {
            let Some(root) = self.files_root() else { return };
            let dir = if at.is_dir() { at.to_path_buf() } else { at.parent().map(Path::to_path_buf).unwrap_or(root) };
            return self.tree_move(cut, &dir, cx);
        }
        let files = self.clipboard_files(cx);
        if files.is_empty() {
            self.notice = Some(Notice::error(t("there is no file on the clipboard to paste")));
            cx.notify();
            return;
        }
        self.tree_put(&files, at, "pasted", cx);
    }

    /// Files copied into the folder `at` is, or the folder the file `at`
    /// is in, each under a name that is free there: what a paste and a
    /// drop from the file manager both do. `said` is the word for it.
    fn tree_put(&mut self, files: &[PathBuf], at: &Path, said: &str, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let dir = if at.is_dir() { at.to_path_buf() } else { at.parent().map(Path::to_path_buf).unwrap_or(root.clone()) };
        if !dir.starts_with(&root) {
            return;
        }
        let mut last = None;
        let mut made = Vec::new();
        for file in files {
            match emaki_core::files::copy_into(file, &dir) {
                Ok(to) => {
                    made.push(to.clone());
                    last = Some(to)
                }
                Err(why) => {
                    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let words = match said {
                        "pasted" => tf("{name} was not pasted: {why}", &[("name", &name), ("why", &why)]),
                        "copied in" => tf("{name} was not copied in: {why}", &[("name", &name), ("why", &why)]),
                        _ => tf("{name} was not copied: {why}", &[("name", &name), ("why", &why)]),
                    };
                    self.notice = Some(Notice::error(words));
                    last = None;
                    break;
                }
            }
        }
        // Taken back, the copies go; done again, they come back.
        if !made.is_empty() {
            let moves = made.iter().map(|to| (self.fs_journal.slot(to), to.clone())).collect();
            self.fs_done(emaki_core::fsops::Kind::Copied, moves);
        }
        // The folder put into is opened, and the copy is the row chosen.
        self.tree.shut.remove(&root);
        if dir != root {
            self.tree.open.insert(dir.clone());
        }
        self.tree.refresh(&root);
        self.tree.read_at = 0.;
        if let Some(to) = last {
            let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let words = match said {
                "pasted" => tf("pasted as {name}", &[("name", &name)]),
                "copied in" => tf("copied in as {name}", &[("name", &name)]),
                _ => tf("copied as {name}", &[("name", &name)]),
            };
            self.notice = Some(Notice::said(words));
            self.tree.picked = Some(to);
        }
        cx.notify();
    }

    /// Files dragged in from the file manager are over the tree at `at`:
    /// over `row` (its path, and whether it is a folder), or over the
    /// room around the rows. Where they would go is the folder under
    /// them, the folder of the file under them, or the session's folder,
    /// and is lit as it changes. A folder held over a moment opens, so
    /// what is in it can be reached, as a spring-loaded folder does.
    ///
    /// Every row and the panel hear every move, in no promised order, so
    /// the panel yields a move a row has already taken.
    fn tree_drop_over(&mut self, at: Point<Pixels>, row: Option<(&Path, bool)>, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        if row.is_none() && self.tree_drop_probe == Some((at, true)) {
            return;
        }
        self.tree_drop_probe = Some((at, row.is_some()));
        let dir = match row {
            Some((path, true)) => path.to_path_buf(),
            Some((path, false)) => path.parent().map(Path::to_path_buf).unwrap_or(root.clone()),
            None => root.clone(),
        };
        if self.tree_drop.as_ref().map(|(d, _)| d) == Some(&dir) {
            return;
        }
        self.tree_drop = Some((dir.clone(), std::time::Instant::now()));
        self.tree_drop_gone = None;
        let closed = row.is_some_and(|(_, folder)| folder) && !self.tree.open.contains(&dir);
        if closed {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TREE_SPRING).await;
                let _ = this.update(cx, |this, cx| {
                    // Still held over that folder, and still dragging.
                    if (cx.has_active_drag() || this.tree_drop_hold) && this.tree_drop.as_ref().is_some_and(|(d, at)| *d == dir && at.elapsed() >= TREE_SPRING) && this.tree.open.insert(dir.clone()) {
                        this.tree.kids.remove(&dir);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The files are over the tree no longer.
    fn tree_drop_off(&mut self, cx: &mut Context<Self>) {
        self.tree_drop_probe = None;
        if let Some((dir, _)) = self.tree_drop.take() {
            self.tree_drop_gone = Some((self.tree_drop_words(&dir), std::time::Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TREE_ANIM + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
            cx.notify();
        }
    }

    /// They are let go over the tree: copied into the folder lit, or,
    /// rows of the tree's own with no ⌥ held, moved there.
    fn tree_drop_done(&mut self, files: &[PathBuf], copy: bool, cx: &mut Context<Self>) {
        let Some(dir) = self.tree_drop.as_ref().map(|(dir, _)| dir.clone()).or_else(|| self.files_root()) else { return };
        self.tree_drop_off(cx);
        if copy {
            self.tree_put(files, &dir, "copied in", cx);
        } else {
            self.tree_move(files.to_vec(), &dir, cx);
        }
    }

    /// Whether what is dragged would be copied where it is let go: said
    /// again when ⌥ goes down or comes up on the way.
    fn tree_drop_kind(&mut self, copy: bool, cx: &mut Context<Self>) {
        if self.tree_drop_copy != copy {
            self.tree_drop_copy = copy;
            cx.notify();
        }
    }

    /// ⌘ and a click on a row, or ⇧ and one: the rows chosen together
    /// grow or shrink by it, as a file manager's list does.
    fn tree_click_more(&mut self, path: &Path, range: bool, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        // The one row chosen so far is the first of the several.
        if self.tree.marked.is_empty() {
            self.tree.marked.extend(self.tree.picked.clone());
        }
        if range {
            let rows: Vec<PathBuf> = self.tree.rows(&root).into_iter().filter_map(|row| match row {
                Row::Node(node, _, _) => Some(node.path),
                Row::More(..) | Row::Edit(..) => None,
            }).collect();
            let from = self.tree_anchor.clone().or(self.tree.marked.first().cloned()).and_then(|a| rows.iter().position(|r| *r == a)).unwrap_or(0);
            if let Some(to) = rows.iter().position(|r| r == path) {
                self.tree.marked = rows[from.min(to)..=from.max(to)].to_vec();
            }
        } else {
            if let Some(ix) = self.tree.marked.iter().position(|p| p == path) {
                self.tree.marked.remove(ix);
            } else {
                self.tree.marked.push(path.to_path_buf());
            }
            self.tree_anchor = Some(path.to_path_buf());
        }
        self.tree.picked = None;
        cx.notify();
    }

    /// Where a drop would go, in words: the folder as it is named under
    /// the session's.
    fn tree_drop_words(&self, dir: &Path) -> String {
        let root = self.files_root();
        let named = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = match root.as_ref().and_then(|r| dir.strip_prefix(r).ok()).filter(|rel| !rel.as_os_str().is_empty()) {
            Some(rel) => rel.to_string_lossy().replace('\\', "/"),
            None => root.as_deref().map(named).unwrap_or_default(),
        };
        if self.tree_drop_copy { tf("Copy into {folder}", &[("folder", &folder)]) } else { tf("Move into {folder}", &[("folder", &folder)]) }
    }

    /// The key that renames the row chosen, as the system's file manager
    /// has it: ↩ on a Mac, F2 elsewhere. Whether it was that key.
    fn tree_rename_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = if cfg!(target_os = "macos") { "enter" } else { "f2" };
        // With the keyboard on the tree itself: the ↩ that keeps a name
        // comes by here too, from the field.
        if !self.tree_focus.is_focused(window) || self.file_prompt.is_some() || e.keystroke.key != key || e.keystroke.modifiers.modified() || self.tree.marked.len() > 1 {
            return false;
        }
        let Some(path) = self.tree.picked.clone().filter(|p| p.exists()) else { return false };
        cx.stop_propagation();
        self.file_do(FileDo::Rename, path, window, cx);
        true
    }

    /// New File and New Folder at the tree's head: in the session's
    /// folder, whatever is chosen, as a folder row's two go in that
    /// folder.
    fn tree_new(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        self.file_do(if folder { FileDo::NewFolder } else { FileDo::NewFile }, root, window, cx);
    }

    /// New File and New Folder at the right end of a folder's row while
    /// the pointer is on it, in that folder, under the head row's two.
    /// They take the place of the row's git mark. `key` is the row's in
    /// `tree_hover`.
    fn tree_row_tools(&self, key: &str, folder: &Path, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tree_hover.as_deref() != Some(key) || cx.has_active_drag() {
            return None;
        }
        let tool = |id: &'static str, icon: &'static str, tip: &'static str, folder_kind: bool| {
            let dir = folder.to_path_buf();
            Button::new(id).ghost().small().icon(Icon::default().path(icon)).tooltip(tip).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.file_do(if folder_kind { FileDo::NewFolder } else { FileDo::NewFile }, dir.clone(), window, cx);
            }))
        };
        Some(
            h_flex()
                .gap(px(5.))
                .flex_shrink_0()
                // Out to the head row's column: a row's padding is 6
                // wider than the head row's.
                .mr(px(-6.))
                // A press on them is theirs: not the row's click, drag or
                // the start of a rectangle.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(tool("tree-row-new-file", "icons/file-plus.svg", t("New File"), false))
                .child(tool("tree-row-new-folder", "icons/folder-plus.svg", t("New Folder"), true))
                .into_any_element(),
        )
    }

    /// What a folder's row hears of the pointer, for its buttons
    /// (`tree_row_tools`).
    fn tree_row_hover(key: String, cx: &mut Context<Self>) -> Box<dyn Fn(&bool, &mut Window, &mut App) + 'static> {
        Box::new(cx.listener(move |this, over: &bool, _, cx| {
            if *over {
                this.tree_hover = Some(key.clone());
            } else if this.tree_hover.as_ref() == Some(&key) {
                this.tree_hover = None;
            } else {
                return;
            }
            cx.notify();
        }))
    }

    /// Every folder of the tree is closed.
    fn tree_collapse(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        self.tree.open.retain(|p| !p.starts_with(&root));
        cx.notify();
    }

    /// The name's field is put away and nothing is made.
    pub(crate) fn close_file_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_prompt.take().is_some() {
            window.focus(&self.tree_focus, cx);
        }
        cx.notify();
    }

    /// The keyboard has left the name's field: a name typed is kept, as
    /// an editor's explorer keeps it, and one that cannot be used is
    /// dropped with the reason said.
    pub(crate) fn file_prompt_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_prompt.is_none() {
            return;
        }
        self.commit_file_prompt(false, window, cx);
        if self.file_prompt.take().is_some() {
            cx.notify();
        }
    }

    /// The files panel's keys, as a file manager and VS Code's explorer
    /// have them. With ⌘: A every row, C copy, X cut, V paste (a cut is
    /// moved), D a copy beside it, Z take the last thing back, ⇧Z (and Y
    /// off a Mac) do it again, ⌫ remove. Alone: the arrows go from row to
    /// row and open and close folders, and Delete removes off a Mac.
    fn tree_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        // While a name is typed the keys are the field's.
        if self.file_prompt.is_some() {
            return;
        }
        let Some(root) = self.files_root() else { return };
        let (key, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        if !m.secondary() {
            if m.modified() {
                return;
            }
            match key {
                "up" => self.tree_step(-1, cx),
                "down" => self.tree_step(1, cx),
                "left" => self.tree_side(false, cx),
                "right" => self.tree_side(true, cx),
                "delete" if !cfg!(target_os = "macos") => {
                    let chosen = self.tree_chosen();
                    self.tree_trash(chosen, cx)
                }
                _ => return,
            }
            return cx.stop_propagation();
        }
        match key {
            // Every row showing, as a file manager's ⌘A has it.
            "a" => {
                self.tree.marked = self.tree.rows(&root).into_iter().filter_map(|row| match row {
                    Row::Node(node, _, _) => Some(node.path),
                    Row::More(..) | Row::Edit(..) => None,
                }).collect();
                self.tree.picked = None;
                cx.notify();
            }
            "c" => {
                let Some(path) = self.tree.picked.clone() else { return };
                self.tree_copy(&path, cx);
            }
            "x" => {
                let chosen = self.tree_chosen();
                self.tree_cut(chosen, cx)
            }
            "v" => {
                let at = self.tree.picked.clone().unwrap_or(root);
                self.tree_paste(&at, cx);
            }
            "d" => {
                let chosen = self.tree_chosen();
                self.tree_duplicate(chosen, cx)
            }
            "backspace" | "delete" => {
                let chosen = self.tree_chosen();
                self.tree_trash(chosen, cx)
            }
            "z" => self.tree_undo(m.shift, cx),
            "y" if !cfg!(target_os = "macos") => self.tree_undo(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The rows a key is about: the several chosen, or the one.
    fn tree_chosen(&self) -> Vec<PathBuf> {
        if self.tree.marked.is_empty() { self.tree.picked.iter().cloned().collect() } else { self.tree.marked.clone() }
    }

    /// ↑ and ↓: the row before or after the one chosen is, brought into
    /// view. With none chosen, the first or the last.
    fn tree_step(&mut self, by: i32, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let rows: Vec<PathBuf> = self.tree.rows(&root).into_iter().map(|row| match row {
            Row::Node(node, _, _) => node.path,
            Row::More(..) | Row::Edit(..) => PathBuf::new(),
        }).collect();
        let nodes: Vec<usize> = (0..rows.len()).filter(|ix| !rows[*ix].as_os_str().is_empty()).collect();
        let Some(&last) = nodes.last() else { return };
        let at = self.tree.picked.as_ref().or(self.tree.marked.last()).and_then(|p| rows.iter().position(|r| r == p));
        let to = match at {
            Some(at) if by < 0 => nodes.iter().rev().copied().find(|ix| *ix < at).unwrap_or(nodes[0]),
            Some(at) => nodes.iter().copied().find(|ix| *ix > at).unwrap_or(last),
            None if by < 0 => last,
            None => nodes[0],
        };
        self.tree.marked.clear();
        self.tree.picked = Some(rows[to].clone());
        self.tree_anchor = self.tree.picked.clone();
        // Into view, by its number: every row is one height.
        let (room, top) = (self.files_scroll.bounds().size.height, TREE_ROW_H * to as f32 + px(crate::look::ROW_BREATH));
        let off = -self.files_scroll.offset().y;
        if top < off {
            self.files_scroll.set_offset(point(px(0.), -(top - px(crate::look::ROW_BREATH))));
        } else if room > px(0.) && top + TREE_ROW_H > off + room {
            self.files_scroll.set_offset(point(px(0.), -(top + TREE_ROW_H - room + px(6.))));
        }
        cx.notify();
    }

    /// → opens the folder chosen, or goes into one already open; ←
    /// closes it, or goes up to the folder the row is in.
    fn tree_side(&mut self, open: bool, cx: &mut Context<Self>) {
        let (Some(root), Some(path)) = (self.files_root(), self.tree.picked.clone()) else { return };
        let is_open = self.tree.open.contains(&path);
        match (open, path.is_dir(), is_open) {
            (true, true, false) | (false, true, true) => self.tree_toggle(&path, cx),
            (true, true, true) => self.tree_step(1, cx),
            (false, _, _) => {
                if let Some(up) = path.parent().filter(|up| *up != root && up.starts_with(&root)) {
                    self.tree.picked = Some(up.to_path_buf());
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------ done, and taken back

    /// A thing done to the disk is written down, and what can no longer
    /// be taken back or done again goes to the system's trash.
    pub(crate) fn fs_done(&mut self, kind: emaki_core::fsops::Kind, moves: Vec<(PathBuf, PathBuf)>) {
        let out = self.fs_journal.record(emaki_core::fsops::Op { kind, moves });
        fs_flush(out);
    }

    /// The tree read again, after something else (the opening panel)
    /// changed the disk under it.
    pub(crate) fn tree_reread(&mut self) {
        if let Some(root) = self.files_root() {
            self.tree.refresh(&root);
            self.tree.read_at = 0.;
        }
    }

    /// What was open under a path that is gone goes with it.
    pub(crate) fn tree_forget(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.file_view.as_ref().is_some_and(|v| v.path.starts_with(path)) {
            self.shut_file_view(cx);
        }
        // What was typed in it and not saved goes with it.
        self.file_editor.take_if(|ed| ed.path.starts_with(path));
        self.file_parked.retain(|ed| !ed.path.starts_with(path));
        self.file_drafts.retain(|p, _| !p.starts_with(path));
        if self.tree.picked.as_ref().is_some_and(|p| p.starts_with(path)) {
            self.tree.picked = None;
        }
        self.tree.marked.retain(|p| !p.starts_with(path));
        self.file_cut.retain(|p| !p.starts_with(path));
    }

    /// The file showing is gone and not to a place in the folder the
    /// pane can follow it to: deleted, or put in the trash, by the agent
    /// or another program. The pane closes, as it does when the file is
    /// removed in the tree, unless something typed in it is not saved:
    /// that stays, and saving it writes the file again. Looked at again a
    /// moment later first, so a program that writes a file by deleting
    /// it and making it anew does not close it.
    fn file_vanished(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.file_view.as_ref().is_none_or(|v| v.path != path) || self.unsaved(cx).contains(&path) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update(cx, |this, cx| {
                if this.file_view.as_ref().is_some_and(|v| v.path == path) && !path.exists() && !this.unsaved(cx).contains(&path) {
                    this.file_held = None;
                    this.file_editor.take_if(|ed| ed.path == path);
                    this.shut_file_view(cx);
                }
            });
        })
        .detach();
    }

    /// The file showing is no longer where it was: the agent or the Finder
    /// renamed it, or a folder over it, or moved it. Where the handle held
    /// on it says it is now, inside the session's folder, everything under
    /// what moved follows it as after a rename in the tree (`tree_follow`):
    /// the pane's head, the folders open, what was typed and not saved. A
    /// file gone from the folder, or put in the trash, is not followed
    /// (`file_vanished`).
    fn file_moved_away(&mut self, old: &Path, cx: &mut Context<Self>) {
        let Some(real) = self.file_held.as_ref().filter(|(held, _)| held == old).and_then(|(_, f)| emaki_core::fsops::where_now(f)) else { return };
        let Some(root) = self.files_root() else { return };
        // The system names it by its real path; the tree, by the folder's
        // as the session has it.
        let Some(new) = std::fs::canonicalize(&root).ok().and_then(|r| real.strip_prefix(r).ok().map(|rest| root.join(rest))) else { return };
        if new == old || !new.exists() {
            return;
        }
        let (from, to) = emaki_core::fsops::what_moved(old, &new);
        self.file_held = None;
        self.tree_follow(&from, &to, cx);
        cx.notify();
    }

    /// What was at `from` is at `to`: the folders open under it, the
    /// file showing, and what was typed in any file under it and not
    /// saved, are under the new path.
    pub(crate) fn tree_follow(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let now = |p: &Path| p.strip_prefix(from).ok().map(|rest| if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
        let open: Vec<PathBuf> = self.tree.open.iter().filter(|p| p.starts_with(from)).cloned().collect();
        for p in open {
            self.tree.open.remove(&p);
            if let Some(new) = now(&p) {
                self.tree.open.insert(new);
            }
        }
        let shown = self.file_view.as_ref().and_then(|v| now(&v.path));
        for ed in self.file_editor.iter_mut().chain(self.file_parked.iter_mut()) {
            if let Some(new) = now(&ed.path) {
                ed.path = new;
            }
        }
        let drafts: Vec<PathBuf> = self.file_drafts.keys().filter(|p| p.starts_with(from)).cloned().collect();
        for old in drafts {
            if let (Some(draft), Some(new)) = (self.file_drafts.remove(&old), now(&old)) {
                self.file_drafts.insert(new, draft);
            }
        }
        for p in self.tree.picked.iter_mut().chain(self.tree.marked.iter_mut()).chain(self.file_cut.iter_mut()) {
            if let Some(new) = now(p) {
                *p = new;
            }
        }
        if let Some(new) = shown {
            // Shown again under its name; its editor is kept and found
            // by the path it now has.
            if let Some(ed) = self.file_editor.take() {
                self.file_parked.push(ed);
            }
            self.show_file(&new, cx);
        }
    }

    /// Remove: the rows go out of the tree and are held, so ⌘Z puts
    /// them back exactly. They reach the system's trash once that key
    /// can no longer bring them back (`fsops`). One on another volume
    /// than the holding folder cannot be held, and goes to the trash at
    /// once, which is said.
    pub(crate) fn tree_trash(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let tops: Vec<PathBuf> = tops_of(&paths).into_iter().filter(|p| *p != root && p.starts_with(&root)).collect();
        if tops.is_empty() {
            return;
        }
        let (mut moves, mut straight, mut failed) = (Vec::new(), 0, None);
        for path in &tops {
            let slot = self.fs_journal.slot(path);
            match emaki_core::fsops::move_path(path, &slot) {
                Ok(()) => moves.push((path.clone(), slot)),
                Err(_) => match crate::sys::trash_path(path) {
                    Ok(()) => straight += 1,
                    Err(e) => {
                        failed = Some(e);
                        continue;
                    }
                },
            }
            self.tree_forget(path, cx);
        }
        let held = moves.len();
        if !moves.is_empty() {
            self.fs_done(emaki_core::fsops::Kind::Removed, moves);
        }
        self.tree.marked.clear();
        self.tree.refresh(&root);
        self.tree.read_at = 0.;
        let what = match tops.as_slice() {
            [one] => path_name(one),
            many => {
                let n = many.len();
                count(n, "{n} item", "{n} items")
            }
        };
        self.notice = Some(match failed {
            Some(e) => Notice::error(tf("not removed: {e}", &[("e", &e)])),
            None if held == 0 && straight > 0 && cfg!(target_os = "windows") => Notice::said(tf("{what} moved to the Recycle Bin", &[("what", &what)])),
            None if held == 0 && straight > 0 => Notice::said(tf("{what} moved to the Trash", &[("what", &what)])),
            None => Notice::said(tf("{what} removed. {key} puts it back", &[("what", &what), ("key", &if cfg!(target_os = "macos") { "⌘Z" } else { "Ctrl+Z" })])),
        });
        cx.notify();
    }

    /// Move rows into a folder, as a drag or a cut and a paste does. One
    /// already in that folder stays; a folder is not moved into itself;
    /// a name taken there is not written over. What did move is one
    /// thing to take back.
    pub(crate) fn tree_move(&mut self, paths: Vec<PathBuf>, dir: &Path, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        if !dir.starts_with(&root) || !dir.is_dir() {
            return;
        }
        let (mut moves, mut refused) = (Vec::new(), None);
        for from in tops_of(&paths) {
            let to = dir.join(from.file_name().unwrap_or_default());
            if from.parent() == Some(dir) {
                continue;
            }
            if dir.starts_with(&from) {
                refused = Some(tf("{name} cannot be moved into itself", &[("name", &path_name(&from))]));
                continue;
            }
            match emaki_core::fsops::move_path(&from, &to) {
                Ok(()) => {
                    self.tree_follow(&from, &to, cx);
                    moves.push((from, to));
                }
                Err(why) => refused = Some(why),
            }
        }
        let moved: Vec<PathBuf> = moves.iter().map(|(_, to)| to.clone()).collect();
        if !moves.is_empty() {
            self.fs_done(emaki_core::fsops::Kind::Moved, moves);
            // The folder moved into is opened, and what moved is chosen.
            self.tree.shut.remove(&root);
            if dir != root {
                self.tree.open.insert(dir.to_path_buf());
                self.tree.kids.remove(dir);
            }
            self.tree.picked = moved.last().cloned();
            self.tree.marked = if moved.len() > 1 { moved.clone() } else { Vec::new() };
        }
        self.tree.refresh(&root);
        self.tree.read_at = 0.;
        self.notice = match (refused, moved.as_slice()) {
            (Some(why), _) => Some(Notice::error(why)),
            (None, []) => None,
            (None, [one]) => Some(Notice::said(tf("{name} moved", &[("name", &path_name(one))]))),
            (None, many) => {
                let n = many.len();
                Some(Notice::said(count(n, "{n} item moved", "{n} items moved")))
            }
        };
        cx.notify();
    }

    /// ⌘X: the rows are the ones the next paste moves, drawn faint
    /// until then. Nothing on the disk changes yet.
    pub(crate) fn tree_cut(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        self.file_cut = tops_of(&paths).into_iter().filter(|p| *p != root).collect();
        if !self.file_cut.is_empty() {
            self.notice = Some(Notice::said(t("cut. Paste moves it")));
        }
        cx.notify();
    }

    /// ⌘D: a copy of each beside it, under a free name.
    pub(crate) fn tree_duplicate(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in tops_of(&paths) {
            if let Some(dir) = path.parent().map(Path::to_path_buf) {
                self.tree_put(&[path], &dir, "copied", cx);
            }
        }
    }

    /// ⌘Z and ⌘⇧Z: the last thing done in the tree is taken back, or the
    /// last taken back is done again, and the window follows the files.
    pub(crate) fn tree_undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        use emaki_core::fsops::Kind;
        let Some(root) = self.files_root() else { return };
        let hold = fs_hold();
        let ran = if redo { self.fs_journal.redo() } else { self.fs_journal.undo() };
        let op = match ran {
            None => {
                self.notice = Some(Notice::said(if redo { t("nothing to do again") } else { t("nothing to take back") }));
                return cx.notify();
            }
            Some(Err((why, held))) => {
                fs_flush(held);
                self.notice = Some(Notice::error(if redo { tf("not done again: {why}", &[("why", &why)]) } else { tf("not taken back: {why}", &[("why", &why)]) }));
                return cx.notify();
            }
            Some(Ok(op)) => op,
        };
        // Each move as it just ran: from where the thing was to where it is.
        let mut here = None;
        for (before, after) in &op.moves {
            let (from, to) = if redo { (before, after) } else { (after, before) };
            match (from.starts_with(&hold), to.starts_with(&hold)) {
                (false, true) => self.tree_forget(from, cx),
                (true, false) => here = Some(to.clone()),
                _ => {
                    self.tree_follow(from, to, cx);
                    here = Some(to.clone());
                }
            }
        }
        // What came back, or moved, is seen and chosen.
        if let Some(at) = &here {
            self.tree.shut.remove(&root);
            let mut up = at.parent();
            while let Some(dir) = up.filter(|dir| *dir != root && dir.starts_with(&root)) {
                if self.tree.open.insert(dir.to_path_buf()) {
                    self.tree.kids.remove(dir);
                }
                up = dir.parent();
            }
            self.tree.marked.clear();
            self.tree.picked = Some(at.clone());
        }
        self.tree.refresh(&root);
        self.tree.read_at = 0.;
        let n = op.moves.len();
        let named = |ix: usize| op.moves.first().map(|(a, b)| path_name(if ix == 0 { a } else { b })).unwrap_or_default();
        let what = match (op.kind, n) {
            (Kind::Renamed, _) => tf("renaming {from} to {to}", &[("from", &named(0)), ("to", &named(1))]),
            (kind, 1) => kind_words(kind, &named(1 - (kind == Kind::Removed) as usize), 1),
            (kind, n) => kind_words(kind, "", n),
        };
        self.notice = Some(Notice::said(if redo { tf("done again: {what}", &[("what", &what)]) } else { tf("taken back: {what}", &[("what", &what)]) }));
        cx.notify();
    }

    /// Whether a card's buttons go one under another: when a row of them,
    /// by their words, is wider than the room the card has at this
    /// window width. Stacked, the one that does the thing is first and
    /// Cancel last, as the Mac stacks them.
    pub(crate) fn pills_stack(labels: &[&str], room: Pixels) -> bool {
        // A Chinese, Japanese or Korean character is about twice as wide
        // as a Latin letter.
        let row: f32 = labels.iter().map(|l| 43. + l.chars().map(|c| if c.len_utf8() >= 3 { 13. } else { 7. }).sum::<f32>()).sum::<f32>() + 8. * labels.len().saturating_sub(1) as f32;
        px(row) > room
    }

    /// How wide a card of `w` at most is in this window.
    pub(crate) fn card_room(&self, w: f32) -> Pixels {
        px(w).min(self.win_w * 0.94)
    }

    /// A question on the window's own card over everything: a line, a
    /// line under it, `extra` when the question has a choice to make
    /// (a tick), and its two buttons, which `labels` name.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask_card(&self, id: &'static str, serial: u32, title: String, detail: String, labels: [&str; 2], extra: Option<AnyElement>, no: Stateful<Div>, yes: Stateful<Div>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let stack = Self::pills_stack(&labels, self.card_room(420.) - px(32.));
        div()
            .id(SharedString::from(format!("{id}-overlay")))
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .flex()
            .flex_col()
            .items_center()
            .pt(px(120.))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .child(
                v_flex()
                    .id(id)
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    .w(px(420.))
                    .max_w(gpui::relative(0.94))
                    .p(px(16.))
                    .gap(px(10.))
                    .rounded(px(16.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(div().w_full().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(!detail.is_empty(), |d| d.child(div().w_full().text_size(px(12.5)).line_height(px(19.)).text_color(theme.muted_foreground).child(detail)))
                    .children(extra)
                    .child(if stack {
                        v_flex().w_full().pt(px(2.)).gap(px(8.)).child(yes.w_full().justify_center()).child(no.w_full().justify_center()).into_any_element()
                    } else {
                        h_flex().w_full().pt(px(2.)).gap(px(8.)).child(div().flex_1()).child(no).child(yes).into_any_element()
                    })
                    .with_animation(ElementId::Name(format!("{id}-in-{serial}").into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t).mt(px(-6. * (1. - t)))),
            )
            .into_any_element()
    }

    /// Discard, pressed in the comparison: the question first.
    pub(crate) fn ask_discard(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let serial = self.discard_ask.as_ref().map(|(_, n)| n + 1).unwrap_or(0);
        self.discard_ask = Some((paths, serial));
        cx.notify();
    }

    /// The question answered yes: the file is as the last commit has it
    /// (`git::discard`), or, when that commit has no such file, in the
    /// trash. What was typed in it here and not saved goes too. The
    /// comparison moves to the next changed file, or closes with none.
    fn discard_now(&mut self, cx: &mut Context<Self>) {
        let Some((paths, _)) = self.discard_ask.take() else { return };
        let Some(root) = self.changes.as_ref().map(|c| c.root.clone()) else { return };
        // Git and the trash are asked off the main thread, a file at a
        // time, and git's status read again after; then the window takes
        // what was done. Here, a repository of many files held the window
        // for each.
        // A rename is taken back whole: its old file comes back.
        let renamed = |p: &PathBuf| self.tree.changed.iter().any(|(q, s)| q == p && *s == git::State::Renamed);
        let asks: Vec<(PathBuf, PathBuf, Option<PathBuf>)> = paths.iter().map(|p| (p.clone(), self.repo_of(p).unwrap_or(root.clone()), self.changed_from(p).filter(|_| renamed(p)))).collect();
        let folder = self.files_root().unwrap_or(root.clone());
        cx.spawn(async move |this, cx| {
            let (done, read) = cx
                .background_executor()
                .spawn(async move {
                    let named = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let done: Vec<(PathBuf, Result<String, String>)> = asks
                        .into_iter()
                        .map(|(path, repo, from)| {
                            let name = named(&path);
                            let did = git::discard(&repo, &path, from.as_deref()).and_then(|did| match did {
                                git::Discarded::New if path.exists() => crate::sys::trash_path(&path).map(|_| if cfg!(target_os = "windows") { tf("{name} is in the Recycle Bin", &[("name", &name)]) } else { tf("{name} is in the Trash", &[("name", &name)]) }),
                                _ => Ok(tf("the changes to {name} are discarded", &[("name", &name)])),
                            });
                            (path, did)
                        })
                        .collect();
                    let read = done.iter().any(|(_, did)| did.is_ok()).then(|| (git_read(&folder), folder));
                    (done, read)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.discarded(done, read, cx));
        })
        .detach();
    }

    /// What Discard did, taken in: the editors and drafts of the files
    /// it put back let go, the tree and the comparison as git now says,
    /// and a word on it.
    fn discarded(&mut self, done: Vec<(PathBuf, Result<String, String>)>, read: Option<(GitRead, PathBuf)>, cx: &mut Context<Self>) {
        let named = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (mut said, mut failed, mut done_n) = (Vec::new(), Vec::new(), 0);
        for (path, did) in done {
            let path = &path;
            let name = named(path);
            match did {
                Ok(words) => {
                    done_n += 1;
                    said.push(words);
                    self.file_editor.take_if(|ed| ed.path == *path);
                    self.file_parked.retain(|ed| ed.path != *path);
                    self.file_drafts.remove(path);
                    if self.file_view.as_ref().is_some_and(|v| v.path == *path) {
                        if path.exists() { self.show_file(path, cx) } else { self.file_view = None }
                    }
                }
                Err(why) => failed.push(tf("{name} was not discarded: {why}", &[("name", &name), ("why", &why)])),
            }
        }
        if let Some(((status, _, _, changed, _), folder)) = read.filter(|(_, folder)| self.files_root().as_ref() == Some(folder)) {
            // Git's status read after the discard, so the list is right
            // at the next draw.
            self.tree.changed = Rc::new(changed);
            self.tree.git = Some((folder.clone(), Rc::new(status)));
            self.tree.refresh(&folder);
            self.tree.read_at = 0.;
            if self.tree.changed.is_empty() {
                self.changes = None;
            } else {
                self.open_changes(None, cx);
            }
        }
        let nfailed = failed.len();
        self.notice = Some(match (failed.first(), done_n) {
            (Some(why), _) if failed.len() == 1 => Notice::error(why.clone()),
            (Some(_), _) => Notice::error(count(nfailed, "{n} file was not discarded", "{n} files were not discarded")),
            (None, 1) => Notice::said(said.remove(0)),
            (None, n) => Notice::said(count(n, "the changes to {n} file are discarded", "the changes to {n} files are discarded")),
        });
        cx.notify();
    }

    /// The question Discard asks, on the window's own card over the
    /// comparison. Nothing answers it but its two buttons and Escape.
    pub(crate) fn render_discard_ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((paths, serial)) = self.discard_ask.clone() else { return div().into_any_element() };
        let name = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let new = paths.iter().filter(|path| self.tree.changed.iter().any(|(p, s)| p == *path && matches!(s, git::State::Untracked | git::State::Added | git::State::Renamed | git::State::Copied))).count();
        let npaths = paths.len();
        let (title, detail, yes) = if paths.len() > 1 {
            let win = cfg!(target_os = "windows");
            let detail = match new {
                0 => t("This can't be undone.").to_string(),
                n if n == paths.len() && win => t("They move to the Recycle Bin.").to_string(),
                n if n == paths.len() => t("They move to the Trash.").to_string(),
                _ if win => t("New files move to the Recycle Bin. The rest can't be undone.").to_string(),
                _ => t("New files move to the Trash. The rest can't be undone.").to_string(),
            };
            (count(npaths, "Discard the changes to {n} file?", "Discard the changes to {n} files?"), detail, t("Discard Changes"))
        } else if new == 1 {
            let title = if cfg!(target_os = "windows") { tf("Move {name} to the Recycle Bin?", &[("name", &name)]) } else { tf("Move {name} to the Trash?", &[("name", &name)]) };
            (title, String::new(), t(crate::sys::TRASH_LABEL))
        } else {
            (tf("Discard the changes to {name}?", &[("name", &name)]), t("This can't be undone.").to_string(), t("Discard Changes"))
        };
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| {
            swallow_click(window, cx);
            this.discard_ask = None;
            cx.notify();
        });
        let go = cx.listener(|this, _: &ClickEvent, window, cx| {
            swallow_click(window, cx);
            this.discard_now(cx);
        });
        let no = choice_pill("discard-ask-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, cx.theme()).on_click(cancel);
        let yes_el = choice_pill("discard-ask-yes", if new > 0 && new == paths.len() { "icons/trash.svg" } else { "icons/undo-2.svg" }, yes, Press::Danger, false, cx.theme()).on_click(go);
        self.ask_card("discard-ask", serial, title, detail, [t("Cancel"), yes], None, no, yes_el, cx)
    }

    /// "@path" at the end of what is typed, as the composer's own "@"
    /// writes it, with the caret after it.
    pub(crate) fn file_mention(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        let mut rel = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            rel.push('/');
        }
        let mut text = self.composer.read(cx).value().to_string();
        if !text.is_empty() && !text.ends_with([' ', '\n']) {
            text.push(' ');
        }
        text.push_str(&emaki_core::files::written(&rel));
        text.push(' ');
        let caret = text.len();
        self.set_composer(text, caret, window, cx);
        let handle = self.composer.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// ↩ in the tree's field: the rename, or the new file or folder, is
    /// made and its row chosen; a name that cannot be used says why and
    /// leaves the field up.
    ///
    /// `refocus` is whether the keyboard goes back to the tree: it does
    /// after ↩, and not when the field was left for somewhere else.
    pub(crate) fn commit_file_prompt(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.file_prompt.clone() else { return };
        let name = self.tree_input.read(cx).value().trim().to_string();
        let done = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if refocus {
                this.close_file_prompt(window, cx);
            } else {
                this.file_prompt = None;
                cx.notify();
            }
        };
        if name.is_empty() {
            return done(self, window, cx);
        }
        let made = (|| -> Result<Option<PathBuf>, String> {
            // A name, or for something new a path under the folder; never
            // a way out of it.
            let nested = !matches!(prompt, FilePrompt::Rename(_));
            let parts: Vec<Component> = Path::new(&name).components().collect();
            if parts.iter().any(|c| !matches!(c, Component::Normal(_))) || (!nested && parts.len() != 1) {
                return Err(t("that is not a name").into());
            }
            match &prompt {
                FilePrompt::Rename(from) => {
                    let to = from.with_file_name(&name);
                    if to == *from {
                        return Ok(Some(to));
                    }
                    if to.exists() {
                        return Err(tf("{name} is already there", &[("name", &name)]));
                    }
                    emaki_core::fsops::move_path(from, &to)?;
                    // What was open under the old name is open under the
                    // new, and the rename is one thing to take back.
                    self.tree_follow(from, &to, cx);
                    self.fs_done(emaki_core::fsops::Kind::Renamed, vec![(from.clone(), to.clone())]);
                    Ok(Some(to))
                }
                FilePrompt::NewFile(dir) | FilePrompt::NewFolder(dir) => {
                    let to = dir.join(&name);
                    if to.exists() {
                        return Err(tf("{name} is already there", &[("name", &name)]));
                    }
                    let file = matches!(prompt, FilePrompt::NewFile(_));
                    let folder = if file { to.parent().unwrap_or(dir).to_path_buf() } else { to.clone() };
                    // What is made is everything from the first folder
                    // that was not there: taken back, all of it goes.
                    let top = to.ancestors().take_while(|p| p.starts_with(dir) && *p != dir.as_path()).filter(|p| !p.exists()).last().map(Path::to_path_buf).unwrap_or(to.clone());
                    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    if file {
                        std::fs::OpenOptions::new().write(true).create_new(true).open(&to).map_err(|e| e.to_string())?;
                    }
                    let slot = self.fs_journal.slot(&top);
                    self.fs_done(emaki_core::fsops::Kind::Made, vec![(slot, top)]);
                    // Every folder down to it is opened, so it is seen.
                    let mut up = to.parent();
                    while let Some(p) = up.filter(|p| p.starts_with(dir)) {
                        self.tree.open.insert(p.to_path_buf());
                        up = p.parent();
                    }
                    Ok(Some(to))
                }
            }
        })();
        match made {
            Ok(picked) => {
                if let Some(p) = picked {
                    self.tree.picked = Some(p);
                }
                if let Some(root) = self.files_root() {
                    self.tree.refresh(&root);
                }
                done(self, window, cx);
            }
            Err(why) => {
                self.notice = Some(Notice::error(why));
                cx.notify();
            }
        }
    }

    pub(crate) fn render_files_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let root = self.files_root();
        let exists = root.as_ref().is_some_and(|r| r.is_dir());
        let mut rows = match &root {
            Some(r) if exists => self.tree.rows(r),
            _ => Vec::new(),
        };
        let dark = theme.mode.is_dark();
        // A name being typed has a row of its own where the new file or
        // folder will stand: a folder first in its folder, a file after
        // the folders there, as the list is sorted.
        let prompt = self.file_prompt.clone();
        if let (Some(r), Some(FilePrompt::NewFile(dir) | FilePrompt::NewFolder(dir))) = (&root, &prompt) {
            let folder = matches!(prompt, Some(FilePrompt::NewFolder(_)));
            let at = if dir == r {
                Some((0, 0))
            } else {
                rows.iter().enumerate().find_map(|(ix, row)| match row {
                    Row::Node(n, depth, _) if n.path == *dir => Some((ix + 1, depth + 1)),
                    _ => None,
                })
            };
            if let Some((mut ix, depth)) = at {
                while !folder {
                    match rows.get(ix) {
                        Some(Row::Node(n, d, _)) if *d > depth || (*d == depth && n.dir) => ix += 1,
                        Some(Row::More(_, d)) if *d > depth => ix += 1,
                        _ => break,
                    }
                }
                rows.insert(ix, Row::Edit(depth, folder));
            }
        }
        // The field itself, made once: one row has it. Its icon is the
        // one the name typed so far would get.
        let typed = self.tree_input.read(cx).value().to_string();
        let mut field = prompt.is_some().then(|| self.name_field("tree-field", &self.tree_input, 12.5, t("Name"), |this, window, cx| this.close_file_prompt(window, cx), cx).into_any_element());
        let pad = |depth: usize| px(8. + 12. * (depth + 1) as f32);
        let chevron = |open: bool| Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).with_size(px(10.)).text_color(theme.muted_foreground);
        // The row a name is typed in: the row's own shape, with the
        // field where the name stands. Its clicks are its own.
        let edit_row = |depth: usize, dir: bool, open: bool, field: AnyElement| {
            h_flex()
                .id("tree-edit")
                .h(TREE_ROW_H)
                .flex_shrink_0()
                .pl(pad(depth))
                .pr(px(8.))
                .gap(px(5.))
                .items_center()
                .on_click(|_, window, cx| swallow_click(window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(div().w(px(10.)).flex_shrink_0().flex().justify_center().when(dir, |d| d.child(chevron(open))))
                .child(img(crate::file_icons::path(typed.trim(), dir, open, dark)).size(px(16.)).flex_shrink_0())
                .child(field)
        };
        // Git's word on the folder; asked for at once when there is none
        // for it yet, so the colors do not wait for the clock.
        let status = self.tree.git.as_ref().filter(|(of, _)| Some(of) == root.as_ref()).map(|(_, st)| st.clone());
        if status.is_none() && exists {
            if let Some(r) = root.clone() {
                self.read_git(r, cx);
            }
        }
        let picked = self.tree.picked.clone();
        let marked = self.tree.marked.clone();
        // Where files dragged in from the file manager would go. A drag
        // that left the window says nothing as it goes, so what it lit
        // is put out here.
        if self.tree_drop.is_some() && !cx.has_active_drag() && !self.tree_drop_hold {
            self.tree_drop_off(cx);
        }
        let drop_dir = self.tree_drop.as_ref().map(|(dir, _)| dir.clone());
        let drop_root = drop_dir.is_some() && drop_dir == root;
        // What came and what went since the last draw, each in motion.
        if let Some(r) = root.as_ref().filter(|_| exists) {
            if self.tree.seen_now(r, &rows) {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TREE_ANIM + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        let born: HashMap<PathBuf, std::time::Instant> = self.tree.born.clone();
        let mut ghosts: HashMap<Option<PathBuf>, Vec<Seen>> = HashMap::new();
        for ghost in &self.tree.gone {
            ghosts.entry(ghost.after.clone()).or_default().push(ghost.row.clone());
        }
        // The rows gone from under `key`, each as it was, shrinking.
        let gone_under = |ghosts: &mut HashMap<Option<PathBuf>, Vec<Seen>>, key: Option<&PathBuf>| -> Vec<AnyElement> {
            ghosts
                .remove(&key.cloned())
                .unwrap_or_default()
                .into_iter()
                .map(|(path, node, depth, open)| {
                    let row = h_flex().h(TREE_ROW_H).flex_shrink_0().pl(pad(depth)).pr(px(8.)).gap(px(5.)).items_center().children(node.map(|node| {
                        let tint = status.as_ref().and_then(|st| st.mark(&node.path, node.dir)).map(|m| git_color(m.state, dark));
                        [
                            div().w(px(10.)).flex_shrink_0().flex().justify_center().when(node.dir, |d| d.child(chevron(open))).into_any_element(),
                            tree_icon(&node, open, &theme).into_any_element(),
                            div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(tint.unwrap_or(theme.foreground)).child(node.name.clone()).into_any_element(),
                        ]
                    }).into_iter().flatten());
                    div()
                        .overflow_hidden()
                        .flex_shrink_0()
                        .child(row)
                        .with_animation(ElementId::Name(format!("tree-out-{}", path.display()).into()), Animation::new(TREE_ANIM).with_easing(ease_out_quint()), |d, t| d.h(TREE_ROW_H * (1. - t)).opacity(1. - t))
                        .into_any_element()
                })
                .collect()
        };
        // A row goes in the list: growing when it has just come, and
        // with what has just gone from under it after it.
        let put = |list: Div, ghosts: &mut HashMap<Option<PathBuf>, Vec<Seen>>, key: Option<PathBuf>, row: AnyElement| -> Div {
            let row = match &key {
                // Off its own clock on a box with no id, so the row keeps its
                // id as it comes to rest (`docs/design.md`, A motion keeps no id).
                Some(path) if born.get(path).is_some_and(|at| at.elapsed() < TREE_ANIM) => {
                    let t = crate::workbench::run(born[path], TREE_ANIM).0;
                    div().overflow_hidden().flex_shrink_0().h(TREE_ROW_H * t).opacity(t).child(row).child(crate::workbench::next_frame()).into_any_element()
                }
                _ => row,
            };
            let list = list.child(row);
            match &key {
                Some(path) => list.children(gone_under(ghosts, Some(path))),
                None => list,
            }
        };
        let mut list = v_flex().w_full().children(gone_under(&mut ghosts, None));
        // Which rows are lit, known before any is drawn: rows lit one
        // under another are one block, round at its two ends alone.
        let lit: Vec<bool> = rows.iter().map(|row| matches!(row, Row::Node(node, _, _) if picked.as_ref() == Some(&node.path) || marked.contains(&node.path))).collect();
        // The folders the rows at the top stand in, held at the top while
        // what they hold scrolls under them, as VS Code's explorer holds
        // them; the last pushed up by the folder after it.
        let sticky = if exists { tree_sticky(&rows, f32::from(-self.files_scroll.offset().y), f32::from(self.files_scroll.bounds().size.height)) } else { Vec::new() };
        // Where the held folders end, which is where the rows are cut and
        // the tree's top fade begins.
        let held_foot = sticky.iter().map(|(_, y)| y + f32::from(TREE_ROW_H)).fold(0f32, f32::max);
        let sticky = (!sticky.is_empty()).then(|| {
            let ground = crate::look::files_ground(&theme);
            let last = sticky.len() - 1;
            let mut held = div().absolute().top_0().left_0().right_0();
            for (n, (ix, y)) in sticky.into_iter().enumerate() {
                let Some(Row::Node(node, depth, _)) = rows.get(ix) else { continue };
                let ink = status.as_ref().and_then(|st| st.mark(&node.path, true)).map(|m| git_color(m.state, dark)).unwrap_or(theme.foreground);
                // A click brings the folder's own row to where it is held;
                // with the row there already, the held row is that row,
                // and a click closes the folder as a click on it does.
                let to = -px(crate::look::ROW_BREATH + ix as f32 * f32::from(TREE_ROW_H) - n as f32 * f32::from(TREE_ROW_H)).max(px(0.));
                let menu = node.clone();
                let folder = node.path.clone();
                let hover_key = format!("held:{}", node.path.to_string_lossy());
                let tools = self.tree_row_tools(&hover_key, &node.path, cx);
                held = held.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .h(TREE_ROW_H)
                        .bg(ground)
                        // The rows under it take no press, and a wheel
                        // still scrolls them.
                        .block_mouse_except_scroll()
                        .when(n == last, |d| d.border_b_1().border_color(theme.border))
                        .child(
                            h_flex()
                                .id(("tree-held", ix))
                                .mx(px(6.))
                                .h(TREE_ROW_H)
                                .pl(pad(*depth))
                                .pr(px(8.))
                                .gap(px(5.))
                                .items_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .relative()
                                .group("tree-held")
                                .on_hover(Self::tree_row_hover(hover_key, cx))
                                .child(crate::look::row_plate(6., (false, false)).group_hover("tree-held", |s| s.bg(row_hover(&theme, dark))))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    swallow_click(window, cx);
                                    window.focus(&this.tree_focus, cx);
                                    let from = this.files_scroll.offset().y;
                                    if (from - to).abs() < px(1.) {
                                        this.tree_anchor = Some(folder.clone());
                                        this.tree.marked.clear();
                                        this.tree.picked = Some(folder.clone());
                                        this.tree_toggle(&folder, cx);
                                        return;
                                    }
                                    this.file_glide_to(from, to, |this, y, _| this.files_scroll.set_offset(point(px(0.), y)), cx);
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.tree.marked.clear();
                                        this.tree.picked = Some(menu.path.clone());
                                        this.file_menu(Some(&menu), ev.position, cx)
                                    }),
                                )
                                .child(div().w(px(10.)).flex_shrink_0().flex().justify_center().child(chevron(true)))
                                .child(tree_icon(node, true, &theme))
                                .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(ink).child(node.name.clone()))
                                .children(tools),
                        ),
                );
            }
            held.into_any_element()
        });
        for (ix, row) in rows.into_iter().enumerate() {
            match row {
                Row::Edit(depth, dir) => {
                    if let Some(field) = field.take() {
                        list = put(list, &mut ghosts, Some(PathBuf::from(TREE_EDIT_KEY)), edit_row(depth, dir, false, field).into_any_element());
                    }
                }
                Row::Node(node, depth, open) if matches!(&prompt, Some(FilePrompt::Rename(p)) if *p == node.path) => {
                    if let Some(field) = field.take() {
                        list = put(list, &mut ghosts, Some(node.path.clone()), edit_row(depth, node.dir, open, field).into_any_element());
                    }
                }
                Row::More(n, depth) => {
                    list = list.child(h_flex().h(TREE_ROW_H).flex_shrink_0().pl(pad(depth) + px(15.)).text_size(px(11.5)).text_color(theme.muted_foreground).child(count(n, "{n} more", "{n} more")));
                }
                Row::Node(node, depth, open) => {
                    let chosen = lit[ix];
                    let (above, below) = (ix > 0 && lit[ix - 1], lit.get(ix + 1).copied().unwrap_or(false));
                    let mark = status.as_ref().and_then(|st| st.mark(&node.path, node.dir));
                    let tint = mark.map(|m| git_color(m.state, dark));
                    let ink = tint.unwrap_or(theme.foreground);
                    // At the row's right, as VS Code has it: a file's
                    // letter, a dot on a folder holding a change, and
                    // nothing on what is ignored.
                    let badge = mark.filter(|m| m.state != git::State::Ignored).zip(tint).map(|(m, tint)| match m.state.letter() {
                        Some(letter) if !m.folder => div().w(px(12.)).flex_shrink_0().flex().justify_center().text_size(px(11.)).text_color(tint).child(letter).into_any_element(),
                        _ => div().w(px(12.)).flex_shrink_0().flex().justify_center().child(div().size(px(5.)).rounded_full().bg(tint.opacity(0.8))).into_any_element(),
                    });
                    let (click, menu, over) = (node.clone(), node.clone(), node.clone());
                    let icon = tree_icon(&node, open, &theme);
                    // Files dragged in: the folder they would go into is
                    // lit, and what it holds under it more faintly, so
                    // the whole of where they land reads as one place.
                    // What a drag of this row takes: the rows chosen with
                    // it, or itself.
                    let dragged = TreeDrag(if marked.len() > 1 && marked.contains(&node.path) { tops_of(&marked) } else { vec![node.path.clone()] });
                    let cut = self.file_cut.iter().any(|c| node.path.starts_with(c));
                    let drop_here = !drop_root && node.dir && drop_dir.as_ref() == Some(&node.path);
                    let drop_in = !drop_root && !drop_here && drop_dir.as_ref().is_some_and(|d| node.path.starts_with(d));
                    let hover_key = node.path.to_string_lossy().to_string();
                    let tools = if node.dir { self.tree_row_tools(&hover_key, &node.path, cx) } else { None };
                    list = put(
                        list,
                        &mut ghosts,
                        Some(node.path.clone()),
                        h_flex()
                            .id(("tree-row", ix))
                            .h(TREE_ROW_H)
                            .flex_shrink_0()
                            .pl(pad(depth))
                            .pr(px(8.))
                            .gap(px(5.))
                            .items_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .relative()
                            .group("tree-row")
                            .child(crate::look::row_plate(6., (chosen && above, chosen && below)).map(|d| if chosen { d.bg(theme.primary.opacity(0.12)) } else { d.group_hover("tree-row", |s| s.bg(row_hover(&theme, dark))) }))
                            .when(drop_here, |d| d.bg(theme.primary.opacity(0.22)).rounded_b(px(0.)))
                            .when(drop_in, |d| d.bg(theme.primary.opacity(0.08)).rounded(px(0.)))
                            .when(cut, |d| d.opacity(0.45))
                            .when(node.dir, |d| d.on_hover(Self::tree_row_hover(hover_key, cx)))
                            // A press on a row is the row's: a click, or
                            // the start of its drag, never a rectangle.
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.tree_press_row = true))
                            // Dragged, the row (with the others chosen)
                            // is moved where it is let go, or copied
                            // there with ⌥ held.
                            .on_drag(dragged, |drag, _, _, cx| {
                                let label = match drag.0.as_slice() {
                                    [one] => path_name(one),
                                    many => {
                                        let n = many.len();
                                        count(n, "{n} item", "{n} items")
                                    }
                                };
                                cx.new(|_| TreeDragged(label))
                            })
                            .on_drag_move::<ExternalPaths>(cx.listener({
                                let over = over.clone();
                                move |this, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                                    if e.bounds.contains(&e.event.position) {
                                        this.tree_drop_copy = true;
                                        this.tree_drop_over(e.event.position, Some((&over.path, over.dir)), cx);
                                    }
                                }
                            }))
                            .on_drag_move::<TreeDrag>(cx.listener(move |this, e: &DragMoveEvent<TreeDrag>, _, cx| {
                                if e.bounds.contains(&e.event.position) {
                                    this.tree_drop_kind(e.event.modifiers.alt, cx);
                                    this.tree_drop_over(e.event.position, Some((&over.path, over.dir)), cx);
                                }
                            }))
                            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                                // The click is the row's: the room around
                                // the rows takes one as "choose nothing".
                                swallow_click(window, cx);
                                // The keyboard is the panel's from here:
                                // ⌘C and ⌘V are this row's.
                                window.focus(&this.tree_focus, cx);
                                // The end of a rectangle's drag is not
                                // a click on the row it ended over.
                                if std::mem::take(&mut this.tree_band_live) {
                                    return;
                                }
                                // ⌘ and a click adds the row to those
                                // chosen or takes it out; ⇧ and a click
                                // chooses from the row last clicked to
                                // this one. Neither opens anything.
                                let keys = ev.modifiers();
                                if keys.secondary() || keys.shift {
                                    return this.tree_click_more(&click.path, keys.shift, cx);
                                }
                                this.tree_anchor = Some(click.path.clone());
                                this.tree.marked.clear();
                                if click.dir {
                                    this.tree.picked = Some(click.path.clone());
                                    this.tree_toggle(&click.path, cx)
                                } else {
                                    this.file_clicked(&click.path, window, cx);
                                    this.tree.picked = Some(click.path.clone());
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    // The row asked about is the one lit:
                                    // itself, or with the others chosen
                                    // when it is one of them.
                                    if this.tree.marked.len() > 1 && this.tree.marked.contains(&menu.path) {
                                        return this.files_menu(ev.position, cx);
                                    }
                                    this.tree.marked.clear();
                                    this.tree.picked = Some(menu.path.clone());
                                    this.file_menu(Some(&menu), ev.position, cx)
                                }),
                            )
                            .child(div().w(px(10.)).flex_shrink_0().flex().justify_center().when(node.dir, |d| d.child(chevron(open))))
                            .child(icon)
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(ink).child(node.name.clone()))
                            .children(if tools.is_some() { tools } else { badge })
                            .into_any_element(),
                    );
                }
            }
        }
        // Files dragged in, over the session's folder itself: a line
        // round the whole panel. And at its foot, where they would go,
        // in words, coming up as they arrive and fading as they leave.
        let ring = drop_root.then(|| {
            div()
                .absolute()
                .inset(px(3.))
                .rounded(px(8.))
                .border_1()
                .border_color(theme.primary.opacity(0.75))
                .bg(theme.primary.opacity(0.06))
                .with_animation("tree-drop-ring", Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()), |d, t| d.opacity(t))
        });
        let words = |text: String| {
            h_flex()
                .h(px(26.))
                .px(px(10.))
                .gap(px(6.))
                .items_center()
                .rounded_full()
                .bg(theme.popover)
                .border_1()
                .border_color(theme.primary.opacity(0.6))
                .shadow_md()
                .text_size(px(12.))
                .text_color(theme.foreground)
                .child(Icon::default().path(if self.tree_drop_copy { "icons/copy.svg" } else { "icons/arrow-right.svg" }).with_size(px(13.)).text_color(theme.primary))
                .child(div().max_w(px(220.)).truncate().child(text))
        };
        let drop_words = match (&drop_dir, &self.tree_drop_gone) {
            (Some(dir), _) => Some(h_flex().absolute().left_0().right_0().bottom(px(12.)).justify_center().child(words(self.tree_drop_words(dir))).with_animation("tree-drop-words-in", Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t).bottom(px(4. + 8. * t))).into_any_element()),
            (None, Some((text, at))) if at.elapsed() < TREE_ANIM => {
                Some(h_flex().absolute().left_0().right_0().bottom(px(12.)).justify_center().child(words(text.clone())).with_animation("tree-drop-words-out", Animation::new(TREE_ANIM), |d, t| d.opacity(1. - t)).into_any_element())
            }
            _ => None,
        };
        let body = if exists {
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                // Files from the file manager, anywhere over the panel:
                // the rows say which folder, the room around them is
                // the session's own.
                .on_drag_move::<ExternalPaths>(cx.listener(|this, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if e.bounds.contains(&e.event.position) {
                        this.tree_drop_copy = true;
                        this.tree_drop_over(e.event.position, None, cx);
                    } else {
                        this.tree_drop_off(cx);
                    }
                }))
                .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.tree_drop_done(files.paths(), true, cx)))
                // Rows of the tree itself, dragged: moved, or copied
                // with ⌥ held as they are let go.
                .on_drag_move::<TreeDrag>(cx.listener(|this, e: &DragMoveEvent<TreeDrag>, _, cx| {
                    if e.bounds.contains(&e.event.position) {
                        this.tree_drop_kind(e.event.modifiers.alt, cx);
                        this.tree_drop_over(e.event.position, None, cx);
                    } else {
                        this.tree_drop_off(cx);
                    }
                }))
                .on_drop(cx.listener(|this, rows: &TreeDrag, window, cx| this.tree_drop_done(&rows.0, window.modifiers().alt, cx)))
                .children(ring)
                .child(
                    v_flex()
                        .id("files-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.files_scroll)
                        .px(px(6.))
                        .pt(px(crate::look::ROW_BREATH))
                        .pb(px(6.))
                        .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| this.file_menu(None, ev.position, cx)))
                        // A press anywhere in the panel may become a
                        // rectangle dragged over the rows (`tree_band_to`).
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, _| {
                                // A row took the press: it is its click
                                // or its drag.
                                if std::mem::take(&mut this.tree_press_row) {
                                    return;
                                }
                                this.tree_band = Some((ev.position, ev.position));
                                this.tree_band_live = false;
                            }),
                        )
                        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                            if ev.pressed_button == Some(MouseButton::Left) {
                                this.tree_band_to(ev.position, cx);
                                if this.tree_band_live {
                                    window.focus(&this.tree_focus, cx);
                                }
                            }
                        }))
                        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.tree_band_end(cx)))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.tree_band_end(cx)))
                        // A click on the panel's empty room lets what
                        // is chosen go.
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.tree_focus, cx);
                            if std::mem::take(&mut this.tree_band_live) {
                                return;
                            }
                            this.tree.marked.clear();
                            this.tree.picked = None;
                            cx.notify();
                        }))
                        .child(list),
                )
                // What is cut says so: the rows fade into the panel at an
                // edge with more past it, the top one from under the
                // folders held there.
                .child(crate::look::edge_fade(&self.files_scroll, crate::look::files_ground(&theme), true).top(px(held_foot)))
                .child(crate::look::edge_fade(&self.files_scroll, crate::look::files_ground(&theme), false))
                .children(sticky)
                .children(drop_words)
                // The rectangle, over the rows, cut to the panel.
                .children(self.tree_band.filter(|_| self.tree_band_live).map(|(a, b)| {
                    let room = self.files_scroll.bounds();
                    let (left, top) = (a.x.min(b.x).max(room.left()), a.y.min(b.y).max(room.top()));
                    let (right, bottom) = (a.x.max(b.x).min(room.right()), a.y.max(b.y).min(room.bottom()));
                    div().absolute().left(left - room.left()).top(top - room.top()).w((right - left).max(px(0.))).h((bottom - top).max(px(0.))).rounded(px(3.)).border_1().border_color(theme.primary.opacity(0.7)).bg(theme.primary.opacity(0.10))
                }))
                .vertical_scrollbar(&self.files_scroll)
                .into_any_element()
        } else {
            let coming = root.as_deref().and_then(emaki_core::remote_files::coming);
            let computer = self.selected_ref().and_then(|r| crate::workbench::remote_name(r.folder())).unwrap_or_default();
            let words = match coming {
                Some(emaki_core::remote_files::Coming::Bringing) => tf("Bringing the files from {computer}…", &[("computer", &computer)]),
                Some(emaki_core::remote_files::Coming::Failed(e)) => tf("Could not reach {computer}: {e}", &[("computer", &computer), ("e", &e)]),
                None => t("The session's folder is gone.").to_string(),
            };
            div().p(px(14.)).text_size(px(12.)).text_color(theme.muted_foreground).child(words).into_any_element()
        };
        // The session's folder heads the tree, open to begin with: a row
        // that does not scroll away, with what is asked of the whole
        // tree at its right. A click opens or closes it and chooses
        // nothing.
        let root_row = root.as_ref().filter(|_| exists).map(|r| {
            let (open, toggled) = (!self.tree.shut.contains(r), r.clone());
            // Collapse All Folders, as the sidebar's Collapse All Projects:
            // pale and taking no press with no folder under it open.
            let any_open = self.tree.open.iter().any(|p| p.starts_with(r) && p != r);
            let name = r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| r.to_string_lossy().to_string());
            let tool = |id: &'static str, icon: &'static str, tip: &'static str| Button::new(id).ghost().small().icon(Icon::default().path(icon)).tooltip(tip);
            h_flex()
                .id("tree-root")
                .h(TREE_ROW_H)
                .flex_shrink_0()
                .mx(px(6.))
                .mt(px(6.))
                .pl(px(8.))
                .pr(px(2.))
                .gap(px(5.))
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    window.focus(&this.tree_focus, cx);
                    this.tree.marked.clear();
                    this.tree.picked = None;
                    if !this.tree.shut.remove(&toggled) {
                        this.tree.shut.insert(toggled.clone());
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.file_menu(None, ev.position, cx)
                    }),
                )
                .child(div().w(px(10.)).flex_shrink_0().flex().justify_center().child(chevron(open)))
                .child(img(crate::file_icons::path(&name, true, open, dark)).size(px(16.)).flex_shrink_0())
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(name))
                .child(gpui_component::Disableable::disabled(tool("tree-collapse", "icons/fold.svg", t("Collapse All Folders")), !any_open).when(any_open, |b| {
                    b.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.tree_collapse(cx);
                    }))
                }))
                .child(tool("tree-new-file", "icons/file-plus.svg", t("New File")).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.tree_new(false, window, cx);
                })))
                .child(tool("tree-new-folder", "icons/folder-plus.svg", t("New Folder")).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.tree_new(true, window, cx);
                })))
        });
        let el = v_flex().track_focus(&self.tree_focus).on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if !this.tree_rename_key(e, window, cx) {
                this.tree_key(e, cx);
            }
        })).w(self.panel_w_now()).h_full().flex_shrink_0().map(|d| if self.files_right() { d.border_l_1() } else { d.border_r_1() }).border_color(theme.border).bg(crate::look::files_ground(&theme)).child(panel_head(t("Files"), self.git_pills(cx), self.changes_pill(cx), &theme)).children(self.git_trouble_strip(cx)).children(self.stash_strip(cx)).children(self.publish_strip(cx)).children(self.sync_strip(cx)).children(root_row).child(body).children(exists.then(|| self.render_file_structure(cx)).flatten());
        // The structure's edge, held: the pointer anywhere over the panel
        // sets its height, and a release anywhere lets it go.
        let el = el
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some((y, h)) = this.file_structure_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.file_structure_let_go();
                        return;
                    }
                    let most = (this.files_scroll.bounds().size.height + this.file_structure_h - px(120.)).max(STRUCTURE_MIN);
                    this.file_structure_h = (h + y - ev.position.y).clamp(STRUCTURE_MIN, most);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.file_structure_let_go()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.file_structure_let_go()));
        Self::panel_in(self.panel_anim, self.panel_w_now(), el)
    }

    fn file_structure_let_go(&mut self) {
        if self.file_structure_drag.take().is_some() {
            self.save_ui(true);
        }
    }

    /// The headings of the file shown, when it is markdown: of what its
    /// editor holds when there is one for it (as written, or with changes
    /// not saved), else of the file as read. Made once a text.
    fn file_heads_now(&mut self, cx: &mut Context<Self>) -> Option<Rc<Vec<FileHead>>> {
        use std::hash::{Hash, Hasher};
        let v = self.file_view.as_ref()?;
        let FileBody::Markdown(read) = &v.body else { return None };
        // As it reads, the structure is the read text's: a Quarto file
        // reads with its includes pasted in, more headings than it has
        // as written, and the view's headings are counted in that order.
        // Written in as it reads, its lines are the editor's lines too.
        let canvas = self.doc_canvas.as_ref().is_some_and(|c| c.path == v.path) && self.doc_editable();
        let editing = self.file_editor.as_ref().filter(|ed| ed.path == v.path && (self.file_raw || canvas));
        let text = match editing {
            Some(ed) => ed.state.read(cx).value().to_string(),
            None => read.clone(),
        };
        // A LaTeX or Typst file as it is written has headings of its own.
        let written = written_as(&v.path).filter(|_| editing.is_some());
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        let key = h.finish();
        if let Some((k, heads)) = &self.file_heads {
            if *k == key {
                return Some(heads.clone());
            }
        }
        // Worked out off the main thread: markdown's parser takes seconds
        // over a long table, and this ran at every key typed. A text read
        // in `HEADS_WAIT` is shown at once; a longer one keeps the
        // headings it had until its own are in.
        let path = v.path.clone();
        let asked = Some((key, path.clone()));
        if self.file_heads_asked == asked {
            return self.file_heads.as_ref().filter(|_| self.file_heads_of.as_ref() == Some(&path)).map(|(_, h)| h.clone());
        }
        self.file_heads_asked = asked.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match written {
                Some(w) => heads_written(&text, w),
                None => heads_of(&text),
            }))
            .unwrap_or_default()
        });
        match cx.foreground_executor().block_with_timeout(HEADS_WAIT, task) {
            Ok(heads) => {
                let heads = Rc::new(heads);
                self.file_heads = Some((key, heads.clone()));
                self.file_heads_of = Some(path);
                Some(heads)
            }
            Err(rest) => {
                cx.spawn(async move |this, cx| {
                    let heads = rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.file_heads_asked == asked {
                            this.file_heads = Some((key, Rc::new(heads)));
                            this.file_heads_of = asked.map(|(_, p)| p);
                            cx.notify();
                        }
                    });
                })
                .detach();
                self.file_heads.as_ref().filter(|_| self.file_heads_of.as_ref() == Some(&path)).map(|(_, h)| h.clone())
            }
        }
    }

    /// Where the reader is in the file, as the structure marks it: the last
    /// heading at or above the caret in the file as written, or above the
    /// top of the pane as it reads. None before the first.
    fn file_head_at(&self, heads: &[FileHead], cx: &App) -> Option<usize> {
        if self.file_raw {
            let state = self.file_editor.as_ref()?.state.read(cx);
            let value = state.value();
            let line = value.get(..state.cursor().min(value.len()))?.matches('\n').count();
            heads.iter().rposition(|h| h.line <= line)
        } else {
            // A heading just clicked, while the file is where the click
            // put it.
            if let (Some((path, ix, glide)), Some(v)) = (&self.file_structure_pick, &self.file_view) {
                if *path == v.path && *glide == self.file_glide && *ix < heads.len() {
                    return Some(*ix);
                }
            }
            let top = self.file_view_scroll.bounds().top() + px(24.);
            // Written in as it reads: where the editor draws each line.
            if let Some(editor) = self.doc_canvas.as_ref().filter(|_| self.doc_editable()).map(|c| c.editor.read(cx)) {
                return heads.iter().rposition(|h| editor.line_top(h.line).is_some_and(|y| y <= top));
            }
            let spots = self.file_heads_spots.spots();
            if spots.len() != heads.len() {
                return None;
            }
            spots.iter().rposition(|(_, b)| b.top() <= top)
        }
    }

    /// Goes to a heading chosen in the structure: the caret to its line in
    /// the file as written, or the heading marked as it reads. A heading
    /// out of view glides to a third of the way down the pane, as VS Code
    /// shows a symbol picked in its outline: on the page with the start of
    /// its section under it, not on the pane's last line. One in view
    /// stays where it is.
    pub(crate) fn file_head_go(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, heads)) = self.file_heads.clone() else { return };
        let Some(head) = heads.get(ix) else { return };
        if self.file_raw {
            let Some(state) = self.file_editor.as_ref().map(|ed| ed.state.clone()) else { return };
            let (at, to) = {
                let s = state.read(cx);
                let at = s.scroll_offset();
                let to = s.line_top(head.line).zip(s.line_height()).and_then(|((top, view), line)| {
                    let shown = top + at.y >= px(0.) && top + at.y + line <= view;
                    (!shown).then(|| (view / 3. - top).min(px(0.)))
                });
                (at, to)
            };
            let line = head.line as u32;
            state.update(cx, |s, cx| {
                s.set_cursor_position(gpui_component::input::Position::new(line, 0), window, cx);
                // The caret's own scroll would show the line at the
                // pane's foot at once; the glide below takes it instead.
                if to.is_some() {
                    s.set_scroll_offset(at, cx);
                }
            });
            if let Some(to) = to {
                self.file_glide_to(at.y, to, |this, y, cx| {
                    if let Some(state) = this.file_editor.as_ref().map(|ed| ed.state.clone()) {
                        state.update(cx, |s, cx| {
                            let x = s.scroll_offset().x;
                            s.set_scroll_offset(point(x, y), cx);
                        });
                    }
                }, cx);
            }
        } else {
            self.file_head_glide(ix, cx);
        }
        cx.notify();
    }

    /// The file as it reads glides till that heading stands a third of the
    /// way down, when it is out of view; the heading is lit either way.
    fn file_head_glide(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(path) = self.file_view.as_ref().map(|v| v.path.clone()) else { return };
        let canvas = self.doc_canvas.as_ref().filter(|_| self.doc_editable()).and_then(|c| {
            let head = self.file_heads.as_ref()?.1.get(ix)?;
            let y = c.editor.read(cx).line_top(head.line)?;
            Some(Bounds::new(point(px(0.), y), size(px(1.), px(1.))))
        });
        if let Some(b) = canvas.or_else(|| self.file_heads_spots.spots().get(ix).map(|(_, b)| *b)) {
            let b = &b;
            let (view, at) = (self.file_view_scroll.bounds(), self.file_view_scroll.offset());
            if b.top() < view.top() || b.bottom() > view.bottom() {
                let to = (at.y - (b.top() - view.top() - view.size.height / 3.)).clamp(-self.file_view_scroll.max_offset().y, px(0.));
                self.file_view_glide(to, cx);
            }
            self.file_structure_pick = Some((path, ix, self.file_glide));
        }
    }

    /// The file's pane scrolled to `to` over `HEAD_GLIDE`, easing out, a
    /// frame at a time: a scroll a click starts is drawn. A newer glide
    /// takes over, and a wheel in the pane ends it.
    pub(crate) fn file_view_glide(&mut self, to: Pixels, cx: &mut Context<Self>) {
        let from = self.file_view_scroll.offset().y;
        self.file_glide_to(from, to, |this, y, _| {
            let x = this.file_view_scroll.offset().x;
            this.file_view_scroll.set_offset(point(x, y));
        }, cx);
    }

    /// A glide of the file's pane from `from` to `to`, `set` putting each
    /// frame's offset where it goes: the file as it reads or as written.
    fn file_glide_to(&mut self, from: Pixels, to: Pixels, set: fn(&mut Self, Pixels, &mut Context<Self>), cx: &mut Context<Self>) {
        self.file_glide += 1;
        let serial = self.file_glide;
        cx.spawn(async move |this, cx| {
            let start = std::time::Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(8)).await;
                let t = (start.elapsed().as_secs_f32() / HEAD_GLIDE.as_secs_f32()).min(1.);
                let eased = 1. - (1. - t).powi(3);
                let going = this.update(cx, |this, cx| {
                    if this.file_glide != serial {
                        return false;
                    }
                    set(this, from + (to - from) * eased, cx);
                    cx.notify();
                    t < 1.
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The structure at the files panel's foot, as VS Code's explorer has
    /// one: a head that folds it to itself, and under it the headings of
    /// the file shown, each a click to go to, the one where the reader is
    /// lit. Its top edge is dragged to make it taller. Always there, folded
    /// to its head to begin with.
    fn render_file_structure(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let (open, h) = (self.file_structure_open, self.file_structure_h);
        let quiet = |words: &'static str| div().px(px(16.)).py(px(8.)).text_size(px(12.)).text_color(theme.muted_foreground).child(words).into_any_element();
        let heads = self.file_heads_now(cx);
        let body: AnyElement = match (&self.file_view, heads) {
            (None, _) => quiet(t("No file is open.")),
            (Some(_), None) => quiet(t("No structure for this kind of file.")),
            (Some(_), Some(heads)) if heads.is_empty() => quiet(t("No headings in this file.")),
            (Some(_), Some(heads)) => {
                let at = self.file_head_at(&heads, cx);
                // The heading marked stays in the list's view as the
                // reader goes on.
                if at != self.file_structure_at {
                    self.file_structure_at = at;
                    if let Some(ix) = at {
                        self.file_structure_scroll.scroll_to_item(ix);
                    }
                }
                let least = heads.iter().map(|h| h.level).min().unwrap_or(1);
                let rows = heads.iter().enumerate().map(|(ix, head)| {
                    let lit = at == Some(ix);
                    h_flex()
                        .id(("file-head", ix))
                        .h(TREE_ROW_H)
                        .flex_shrink_0()
                        .mx(px(6.))
                        .pl(px(8. + 12. * f32::from(head.level - least)))
                        .pr(px(8.))
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .relative()
                        .group("file-head")
                        .child(crate::look::row_plate(6., (false, false)).map(|d| if lit { d.bg(theme.primary.opacity(0.12)) } else { d.group_hover("file-head", |s| s.bg(row_hover(&theme, dark))) }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.file_head_go(ix, window, cx);
                        }))
                        // As many signs as the heading has in markdown.
                        .child(div().flex_shrink_0().text_size(px(12.)).text_color(theme.muted_foreground).child("#".repeat(head.level as usize)))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(theme.foreground).child(head.title.clone()))
                });
                self.inner_scroller(&self.file_structure_scroll, crate::workbench::Inner::Held);
                v_flex()
                    .id("file-structure-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.file_structure_scroll)
                    .py(px(4.))
                    .children(rows)
                    .vertical_scrollbar(&self.file_structure_scroll)
                    .into_any_element()
            }
        };
        let chevron = Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).with_size(px(10.)).text_color(theme.muted_foreground);
        let head = h_flex()
            .id("file-structure-head")
            .relative()
            .h(HEAD_H)
            .flex_shrink_0()
            .px(px(14.))
            .gap(px(6.))
            .items_center()
            .bg(theme.muted.opacity(0.3))
            .border_t_1()
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.file_structure_open = !this.file_structure_open;
                this.file_structure_flip = Some(std::time::Instant::now());
                this.save_ui(true);
                cx.notify();
            }))
            .child(chevron)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Structure")))
            // Its top edge, held to make the structure taller or shorter.
            .when(open, |d| {
                d.child(
                    div()
                        .id("file-structure-edge")
                        .absolute()
                        .top(px(-3.))
                        .left_0()
                        .right_0()
                        .h(px(6.))
                        .cursor(CursorStyle::ResizeRow)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.file_structure_drag = Some((ev.position.y, this.file_structure_h));
                            }),
                        )
                        .on_click(|_, window, cx| swallow_click(window, cx)),
                )
            });
        // The list opens and folds over a moment, from and to the head.
        let list = div().overflow_hidden().flex_shrink_0().child(div().h(h).child(body));
        // Off the turn's own clock on the box itself, with no id: keyed on
        // the turn's number, its headings had new ids at every turn
        // (`docs/design.md`, A motion keeps no id).
        let list = match self.file_structure_flip.map(|at| crate::workbench::run(at, STRUCTURE_FLIP)).filter(|(_, runs)| *runs) {
            Some((t, _)) => list.h(h * Workbench::amount_of(open, t)).child(crate::workbench::next_frame()).into_any_element(),
            None => list.h(if open { h } else { px(0.) }).into_any_element(),
        };
        Some(v_flex().flex_shrink_0().child(head).child(list).into_any_element())
    }

    // -- branches -------------------------------------------------------------

    /// The folder's branches, when it is in a repository.
    /// How many files git says have a change in the folder showing; 0
    /// until it has been asked.
    pub(crate) fn panel_changes(&self) -> usize {
        self.files_root().filter(|root| self.tree.git.as_ref().is_some_and(|(of, _)| of == root)).map_or(0, |_| self.tree.changed.len())
    }

    /// Every file with a change, as git last had them.
    pub(crate) fn changed_files(&self) -> Rc<Vec<(PathBuf, git::State)>> {
        self.tree.changed.clone()
    }

    /// Where a changed file was renamed or copied from, as git last had it.
    pub(crate) fn changed_from(&self, path: &Path) -> Option<PathBuf> {
        self.tree.git.as_ref().and_then(|(_, st)| st.from(path)).map(Path::to_path_buf)
    }

    /// A changed file's path from `root` as its row writes it, whole.
    pub(crate) fn change_words(&self, path: &Path, root: &Path) -> String {
        let from = self.changed_from(path).map(|f| rel_words(&f, root));
        let (folder, name) = change_path(&rel_words(path, root), from.as_deref());
        format!("{folder}{name}")
    }

    pub(crate) fn branches(&self) -> Option<Rc<git::Branches>> {
        let dir = self.git_dir()?;
        self.tree.branches.iter().find(|(of, _)| *of == dir).map(|(_, b)| b.clone())
    }

    /// The repositories the session's folder holds, when it is in none
    /// and holds them (`Tree::repos`); empty otherwise.
    pub(crate) fn folder_repos(&self) -> Vec<PathBuf> {
        let Some(root) = self.files_root() else { return Vec::new() };
        self.tree.repos.iter().filter(|r| r.parent() == Some(root.as_path())).cloned().collect()
    }

    /// Which of the folder's checkouts `path` is in, when it holds them.
    pub(crate) fn repo_of(&self, path: &Path) -> Option<PathBuf> {
        self.folder_repos().into_iter().find(|r| path.starts_with(r))
    }

    /// The folder git is asked of: the session's folder, or of a folder
    /// of checkouts the one in use (`Tree::repo`), else the first with a
    /// change, else the first.
    pub(crate) fn git_dir(&self) -> Option<PathBuf> {
        let root = self.files_root()?;
        let repos = self.folder_repos();
        if repos.is_empty() {
            return Some(root);
        }
        self.tree
            .repo
            .clone()
            .filter(|r| repos.contains(r))
            .or_else(|| self.tree.changed.first().and_then(|(p, _)| repos.iter().find(|r| p.starts_with(r)).cloned()))
            .or_else(|| repos.first().cloned())
    }

    /// The comparison's rows: the changed files of the checkout it is
    /// on, by their place in `Tree::changed`.
    pub(crate) fn change_rows(&self) -> Vec<usize> {
        self.changes.as_ref().map(|c| self.repo_rows(&c.root)).unwrap_or_default()
    }

    /// The changed files under `root`, by their place in `Tree::changed`:
    /// every one in a folder that is a repository, and in a folder of
    /// checkouts that checkout's own.
    pub(crate) fn repo_rows(&self, root: &Path) -> Vec<usize> {
        let one_of = self.repo_of(root).is_some();
        self.tree.changed.iter().enumerate().filter(|(_, (p, _))| !one_of || p.starts_with(root)).map(|(i, _)| i).collect()
    }

    /// How many files have a change in the checkout at `dir`.
    pub(crate) fn repo_changes(&self, dir: &Path) -> usize {
        self.tree.changed.iter().filter(|(p, _)| p.starts_with(dir)).count()
    }

    /// A checkout's name: its folder's.
    pub(crate) fn repo_name(dir: &Path) -> String {
        dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// Where a commit or a push went, for the notice line: the branch,
    /// and in a folder of checkouts the checkout's name before it.
    pub(crate) fn git_where(&self) -> String {
        let branch = self.branches().map(|b| b.label()).unwrap_or_default();
        match self.git_dir().filter(|d| self.repo_of(d).is_some()) {
            Some(d) => format!("{} / {branch}", Self::repo_name(&d)),
            None => branch,
        }
    }

    /// The comparison taken to another checkout of the folder: its
    /// files, its commit, its history and its branch. The words typed
    /// for a commit here are kept for the way back, and any typed there
    /// before are put in the fields.
    pub(crate) fn change_repo(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.repo_rows(&dir).first().and_then(|i| self.tree.changed.get(*i)).map(|(p, _)| p.clone());
        let (summary, body) = (self.commit_summary.read(cx).value().to_string(), self.commit_body.read(cx).value().to_string());
        let Some(c) = &mut self.changes else { return };
        if c.root == dir {
            return;
        }
        let was = std::mem::replace(&mut c.root, dir.clone());
        c.drafts.insert(was, (summary, body));
        let (summary, body) = c.drafts.remove(&dir).unwrap_or_default();
        c.marked = first.iter().cloned().collect();
        c.anchor = first.clone();
        c.picked = first;
        c.diff = None;
        c.reading = false;
        c.list.reset(0);
        c.commits = None;
        c.commit = None;
        c.commit_files = None;
        c.commit_file = None;
        c.top = None;
        c.files.scroll_to_item(0, ScrollStrategy::Top);
        let history = c.history;
        self.tree.repo = Some(dir);
        self.commit_summary.update(cx, |s, cx| s.set_value(summary, window, cx));
        self.commit_body.update(cx, |s, cx| s.set_value(body, window, cx));
        self.branch_fetch(false, cx);
        if history {
            self.history_load(cx);
        } else {
            self.load_diff(cx);
        }
        cx.notify();
    }

    /// Whether anything in the repository at `root` is not committed: the
    /// folder's status says, or for one of a folder's checkouts, its files.
    pub(crate) fn repo_dirty(&self, root: &Path) -> bool {
        match &self.tree.git {
            Some((of, st)) if of == root => st.dirty,
            Some(_) if self.repo_of(root).is_some() => self.tree.changed.iter().any(|(p, _)| p.starts_with(root)),
            _ => false,
        }
    }

    /// The checkout in use is the one `path` is in, in a folder of them.
    pub(crate) fn use_repo_of(&mut self, path: &Path) {
        if let Some(repo) = self.repo_of(path) {
            self.tree.repo = Some(repo);
        }
    }

    /// At the right of the files' head: the branch checked out, on a
    /// button that opens the list of them. Without `named` it is the
    /// icon alone, the name its hover label: a folder of checkouts in a
    /// narrow panel, where the checkout's name is the one that matters.
    fn branch_pill(&self, named: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let b = self.branches()?;
        let open = self.branch_menu.is_some();
        let label = b.label();
        // The remote has commits this branch lacks: a dot in GitHub's
        // purple on the button's corner (`pull_all.rs`).
        let behind = self.git_dir().is_some_and(|d| self.repos.behind(&d));
        let purple = crate::workbench::github_ink(&theme);
        Some(
            h_flex()
                .id("branch-pill")
                .relative()
                .when(behind, |d| d.child(div().absolute().top(px(-3.)).right(px(-3.)).size(px(7.)).rounded_full().bg(purple).border_1().border_color(theme.background)))
                .min_w_0()
                .h(px(21.))
                .px(px(7.))
                .gap(px(4.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(if open { theme.muted } else { theme.background.opacity(0.6) })
                .hover(|s| s.bg(theme.muted))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(theme.foreground)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.branch_menu_toggle(ev.position(), window, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener({
                        let name = b.label();
                        move |this, ev: &MouseDownEvent, _, cx| {
                            let items = this.branch_menu_items(&name);
                            this.open_menu(ev.position, items, cx)
                        }
                    }),
                )
                .when(!named, |d| d.flex_shrink_0().managed_tooltip(move |window, cx| crate::workbench::tip(label.clone(), window, cx)))
                .child(Icon::default().path("icons/git-branch.svg").with_size(px(12.)).text_color(theme.muted_foreground).flex_shrink_0())
                .when(named, |d| d.child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(b.label())))
                .child(Icon::new(IconName::ChevronDown).with_size(px(9.)).text_color(theme.muted_foreground).flex_shrink_0())
                .into_any_element(),
        )
    }

    /// Before the branch, in a folder of checkouts: which one, on a
    /// button that opens the list of them. `id` tells the head's from
    /// the comparison's.
    pub(crate) fn repo_pill(&self, id: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let dir = self.git_dir().filter(|d| self.repo_of(d).is_some())?;
        let open = self.repo_menu.is_some();
        Some(
            h_flex()
                .id(id)
                .min_w_0()
                .max_w(px(150.))
                .h(px(21.))
                .px(px(7.))
                .gap(px(4.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(if open { theme.muted } else { theme.background.opacity(0.6) })
                .hover(|s| s.bg(theme.muted))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(theme.foreground)
                .managed_tooltip(|window, cx| crate::workbench::tip(t("Switch repositories"), window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.repo_menu_toggle(ev.position(), window, cx)))
                .child(Icon::default().path("icons/folder.svg").with_size(px(12.)).text_color(theme.muted_foreground).flex_shrink_0())
                .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(Self::repo_name(&dir)))
                .child(Icon::new(IconName::ChevronDown).with_size(px(9.)).text_color(theme.muted_foreground).flex_shrink_0())
                .into_any_element(),
        )
    }

    /// The head's git buttons: the repository, in a folder of checkouts,
    /// then the branch. None outside a repository. With both, the
    /// branch's name goes under `NAMED_BRANCH_AT`: at the panel's own
    /// width the two names and the count do not fit beside "Files".
    fn git_pills(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let repo = self.repo_pill("repo-pill", cx);
        let branch = self.branch_pill(repo.is_none() || self.panel_w_now() >= NAMED_BRANCH_AT, cx)?;
        Some(h_flex().min_w_0().gap(px(6.)).items_center().children(repo).child(branch).into_any_element())
    }

    pub(crate) fn repo_menu_toggle(&mut self, at: Point<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        if self.repo_menu.take().is_none() {
            self.repo_menu = Some(at);
            // The counts as they are now, not as the clock last read them.
            if let Some(root) = self.files_root() {
                self.read_git(root, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn close_repo_menu(&mut self, cx: &mut Context<Self>) {
        self.repo_menu = None;
        cx.notify();
    }

    /// A checkout chosen in the list: git is asked of it from here, and
    /// the comparison, while it is up, goes to it.
    pub(crate) fn repo_pick(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.repo_menu = None;
        self.tree.repo = Some(dir.clone());
        if self.changes.is_some() {
            self.change_repo(dir, window, cx);
        } else {
            self.branch_fetch(false, cx);
        }
        cx.notify();
    }

    /// The folder's checkouts, as VS Code's Repositories view lists
    /// them: each one's name, its branch, how it stands against the
    /// remote's as last fetched, and how many of its files have a
    /// change; the one in use ticked. A click takes git, and the
    /// comparison, to it.
    pub(crate) fn render_repo_menu(&self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let using = self.git_dir();
        let view = window.viewport_size();
        let w = px(380.).min(view.width - px(16.));
        let x = (at.x - px(40.)).min(view.width - w - px(8.)).max(px(8.));
        let y = (at.y + px(16.)).min(view.height - px(200.)).max(px(8.));
        let mut list = v_flex().w_full();
        for (ix, dir) in self.folder_repos().into_iter().enumerate() {
            let here = using.as_ref() == Some(&dir);
            let b = self.tree.branches.iter().find(|(of, _)| *of == dir).map(|(_, b)| b.clone());
            let n = self.repo_changes(&dir);
            let to = dir.clone();
            list = list.child(
                h_flex()
                    .id(("repo-row", ix))
                    .h(BRANCH_ROW_H)
                    .flex_shrink_0()
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .relative()
                    .group("list-row")
                    .child(crate::look::row_plate(6., (false, false)).group_hover("list-row", |s| s.bg(theme.sidebar_accent)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.repo_pick(to.clone(), window, cx)
                    }))
                    .child(div().w(px(14.)).flex_shrink_0().when(here, |d| d.child(Icon::new(IconName::Check).with_size(px(13.)))))
                    .child(div().flex_shrink_0().max_w(px(150.)).truncate().when(here, |d| d.font_weight(FontWeight::MEDIUM)).child(Self::repo_name(&dir)))
                    .child(
                        h_flex().flex_1().min_w_0().gap(px(3.)).items_center().text_size(px(11.5)).text_color(theme.muted_foreground).children(b.as_ref().map(|b| {
                            [Icon::default().path("icons/git-branch.svg").with_size(px(11.)).flex_shrink_0().into_any_element(), div().min_w_0().truncate().child(b.label()).into_any_element()]
                        }).into_iter().flatten()),
                    )
                    // Against the remote's, as last fetched: up with
                    // commits to push, down with commits to pull.
                    .children(b.as_ref().filter(|b| b.ahead > 0 || b.behind > 0).map(|b| {
                        h_flex()
                            .flex_shrink_0()
                            .gap(px(4.))
                            .items_center()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .when(b.ahead > 0, |d| d.child(h_flex().gap(px(1.)).items_center().child(Icon::new(IconName::ArrowUp).with_size(px(10.))).child(b.ahead.to_string())))
                            .when(b.behind > 0, |d| d.child(h_flex().gap(px(1.)).items_center().child(Icon::new(IconName::ArrowDown).with_size(px(10.))).child(b.behind.to_string())))
                    }))
                    .child(div().w(px(26.)).flex_shrink_0().text_right().text_size(px(11.5)).text_color(theme.foreground).when(n > 0, |d| d.child(crate::format::thousands(n)))),
            );
        }
        let card = v_flex()
            .id("repo-card")
            .absolute()
            .left(x)
            .top(y)
            .w(w)
            .max_h(view.height - y - px(8.))
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, window, cx| swallow_click(window, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .pl(px(14.))
                    .pr(px(8.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(t("Repositories")))
                    .child(Button::new("repo-close").ghost().xsmall().icon(IconName::Close).on_click(cx.listener(|this, _, _, cx| this.close_repo_menu(cx)))),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .pb(px(2.))
                    .child(v_flex().id("repo-scroll").max_h(BRANCH_ROW_H * 10. + px(10.)).overflow_y_scroll().track_scroll(&self.repo_scroll).p(px(5.)).child(list))
                    .vertical_scrollbar(&self.repo_scroll),
            );
        let shut = |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| this.close_repo_menu(cx);
        div().id("repo-sheet").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)).child(card).into_any_element()
    }

    pub(crate) fn branch_menu_toggle(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.branch_menu.take().is_none() {
            self.branch_menu = Some(at);
            self.branch_input.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
            // The list as it is now, not as the clock last read it, and
            // as the remote has it now, not as it was last fetched.
            if let Some(root) = self.files_root() {
                self.read_git(root, cx);
            }
            self.branch_fetch(false, cx);
        } else {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    pub(crate) fn close_branch_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.branch_menu = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// The branches the field's words leave, local ones first, and
    /// whether the words name none of them and could name a new one.
    fn branch_matches(&self, cx: &App) -> (Vec<(String, bool)>, Option<String>) {
        let Some(b) = self.branches() else { return (Vec::new(), None) };
        let typed = self.branch_input.read(cx).value().trim().to_string();
        let low = typed.to_lowercase();
        // By when each was last committed to, the newest first, or as git
        // names them: the default, the rest by name, then a remote's own.
        let all: Vec<(String, bool)> = if self.branch_by_name { b.local.iter().map(|n| (n.clone(), false)).chain(b.remote.iter().map(|n| (n.clone(), true))).collect() } else { b.by_recency() };
        let rows: Vec<(String, bool)> = all.into_iter().filter(|(n, _)| n.to_lowercase().contains(&low)).collect();
        let fresh = (!typed.is_empty() && !b.has(&typed)).then_some(typed);
        (rows, fresh)
    }

    /// ↩ in the field: the branch the words name, else the first they
    /// leave, else a new one of that name.
    pub(crate) fn branch_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, fresh) = self.branch_matches(cx);
        let typed = self.branch_input.read(cx).value().trim().to_string();
        match (rows.iter().find(|(n, _)| *n == typed).or(rows.first()), fresh) {
            (Some((name, _)), _) => self.branch_go(name.clone(), false, window, cx),
            (None, Some(name)) => self.branch_new_open(Some(name), window, cx),
            _ => {}
        }
    }

    /// Check a branch out, or make one and check it out. Git does it
    /// and git may refuse; nothing is forced. An agent at work in the
    /// folder is no reason to wait: git is the person's to run.
    pub(crate) fn branch_go(&mut self, name: String, create: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.branch_begin(name, create, None, false, window, cx);
    }

    /// `branch_go`, for a new branch that may start from `base`, a
    /// branch other than the one checked out, brought up to the
    /// remote's first when `update`.
    pub(crate) fn branch_begin(&mut self, name: String, create: bool, base: Option<String>, update: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_branch_menu(window, cx);
        let Some(root) = self.git_dir() else { return };
        if self.branches().is_some_and(|b| b.current.as_deref() == Some(name.as_str())) || self.branch_busy {
            return;
        }
        if create && !git::valid_name(&name) {
            self.notice = Some(Notice::error(tf("“{name}” is not a name git takes for a branch", &[("name", &name)])));
            return;
        }
        // With changes not yet committed the person says where they go,
        // as GitHub Desktop asks it. A detached head has no branch to
        // leave them on.
        // The changes are the repository's, not only this folder's: a
        // switch moves all of them.
        if self.repo_dirty(&root) {
            // A conflict still open is resolved before anything else: git
            // switches nowhere with one, and a stash cannot hold it.
            let open: Vec<String> = self.tree.changed.iter().filter(|(p, st)| *st == git::State::Conflict && p.starts_with(&root)).map(|(p, _)| p.strip_prefix(&root).unwrap_or(p).to_string_lossy().to_string()).collect();
            if !open.is_empty() {
                let nopen = open.len();
                self.branch_ask = Some(BranchAsk::stop(t("Resolve the conflicts first"), count(nopen, "{n} file on this branch has a conflict git is waiting to have resolved: {files}. Resolve and commit, or undo the merge, then switch.", "{n} files on this branch have a conflict git is waiting to have resolved: {files}. Resolve and commit, or undo the merge, then switch.").replace("{files}", &git::name_some(&open))));
                cx.notify();
                return;
            }
            // Whether the changes would fit on the other branch is asked
            // of git while the question is up; a new branch starts from
            // here, so they always do.
            self.branch_ask = Some(BranchAsk { name: name.clone(), create, leave: true, fit: (create && base.is_none()).then(Vec::new), stop: None, base: base.clone(), update, files: Vec::new() });
            if !create || base.is_some() {
                cx.spawn(async move |this, cx| {
                    // Where the changes have to fit: the branch gone to,
                    // or the one a new branch starts from.
                    let (dir, to) = (root.clone(), base.clone().unwrap_or_else(|| name.clone()));
                    let bad = cx.background_executor().spawn(async move { git::misfits(&dir, &to) }).await;
                    this.update(cx, |this, cx| {
                        if let Some(a) = this.branch_ask.as_mut().filter(|a| a.name == name && a.stop.is_none()) {
                            a.fit = Some(bad);
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            cx.notify();
            return;
        }
        self.branch_run_from(name, create, base, update, git::Carry::Bring, cx);
    }

    /// The switch itself, off the main thread, with the changes going
    /// where `carry` says.
    pub(crate) fn branch_run(&mut self, name: String, create: bool, carry: git::Carry, cx: &mut Context<Self>) {
        let (base, update) = self.branch_ask.as_ref().map(|a| (a.base.clone(), a.update)).unwrap_or_default();
        self.branch_run_from(name, create, base, update, carry, cx);
    }

    fn branch_run_from(&mut self, name: String, create: bool, base: Option<String>, update: bool, carry: git::Carry, cx: &mut Context<Self>) {
        self.branch_ask = None;
        let Some(root) = self.git_dir() else { return };
        if self.branch_busy {
            return;
        }
        let from = self.branches().map(|b| b.label()).unwrap_or_default();
        let origin = self.branches().and_then(|b| b.origin.clone()).unwrap_or_else(|| "origin".into());
        // A branch only the remote has is asked for again first: what
        // is checked out is then what the remote has now, not what it
        // had at the last fetch.
        let theirs = !create && self.branches().is_some_and(|b| b.remote.contains(&name));
        self.branch_busy = true;
        cx.spawn(async move |this, cx| {
            let (dir, to, start) = (root.clone(), name.clone(), base.clone());
            let done = cx
                .background_executor()
                .spawn(async move {
                    let was_dirty = git::dirty(&dir);
                    let stale = if theirs { git::fetch_branch(&dir, &to).err() } else { None };
                    // The branch a new one starts from, brought up to the
                    // remote's: refused, nothing is made.
                    if let (true, Some(b)) = (update, &start) {
                        if let Err(why) = git::fetch(&dir).and_then(|_| git::fast_forward(&dir, b)) {
                            return (was_dirty, Err(why), stale, true);
                        }
                    }
                    let went = match (&start, create) {
                        (Some(b), true) => git::create_from(&dir, &to, b, carry),
                        _ => git::switch_with(&dir, &to, create, carry),
                    };
                    (was_dirty, went, stale, false)
                })
                .await;
            this.update(cx, |this, cx| {
                this.branch_busy = false;
                let (was_dirty, went, stale, at_update) = done;
                // 0: no changes to carry; 1: left on the branch left; 2: brought.
                let carried = match (was_dirty, carry) {
                    (false, _) => 0,
                    (true, git::Carry::Leave) => 1,
                    (true, _) => 2,
                };
                let start = base.clone().unwrap_or_default();
                let v: &[(&str, &dyn std::fmt::Display)] = &[("name", &name), ("base", &start), ("from", &from)];
                this.notice = Some(match &went {
                    Err(why) => Notice::error(tf("not switched: {why}", &[("why", why)])),
                    Ok(()) => Notice::said(match (create, base.is_some(), carried) {
                        (true, true, 0) => tf("made {name} from {base} and switched to it", v),
                        (true, true, 1) => tf("made {name} from {base} and switched to it; your changes stay on {from}", v),
                        (true, true, _) => tf("made {name} from {base} and switched to it, with your changes", v),
                        (true, false, 0) => tf("made {name} and switched to it", v),
                        (true, false, 1) => tf("made {name} and switched to it; your changes stay on {from}", v),
                        (true, false, _) => tf("made {name} and switched to it, with your changes", v),
                        (false, _, 0) => tf("switched to {name}", v),
                        (false, _, 1) => tf("switched to {name}; your changes stay on {from}", v),
                        (false, _, _) => tf("switched to {name}, with your changes", v),
                    }),
                });
                match went {
                    // The branch was checked out as last fetched, and the
                    // remote was not reached: said, since what is here
                    // may be behind.
                    Ok(()) => {
                        if let Some(why) = stale {
                            this.notice = Some(Notice::error(tf("switched to {name} as it was last fetched; {origin} could not be asked: {why}", &[("name", &name), ("origin", &origin), ("why", &why)])));
                            if git::why_net(&why) == git::NetTrouble::SignIn {
                                this.open_gate(tf("{host} did not take this machine's sign-in, so Emaki could not fetch {branch}. Nothing was changed.", &[("branch", &name)]), why, cx);
                            }
                        }
                    }
                    Err(why) if at_update => {
                        let b = base.clone().unwrap_or_default();
                        match git::why_net(&why) {
                            git::NetTrouble::Other => this.branch_ask = Some(BranchAsk::stop(t("Not created"), tf("{base} could not be brought up to {origin}, so no branch was made and nothing was changed. Git said: {why}.", &[("base", &b), ("origin", &origin), ("why", &why)]))),
                            _ => this.net_failed(t("Not created"), tf("{host} did not take this machine's sign-in, so Emaki could not update {branch}. Nothing was changed.", &[("branch", &b)]), why, cx),
                        }
                    }
                    // A refusal is also said where it cannot be missed: the
                    // row under the composer may be under a sheet.
                    Err(why) => {
                        let why = as_sentence(&why);
                        this.branch_ask = Some(BranchAsk::stop(if create { t("Not created") } else { t("Not switched") }, tf("Nothing was changed. {why}.", &[("why", &why)])));
                    }
                }
                // The files are another branch's now.
                this.tree.refresh(&root);
                this.read_git(root, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Put back the changes left on this branch at an earlier switch.
    /// Git refuses, and keeps them, when they would write over a change
    /// made here since.
    fn branch_restore(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git_dir() else { return };
        if self.branch_busy {
            return;
        }
        self.branch_busy = true;
        cx.spawn(async move |this, cx| {
            let dir = root.clone();
            let done = cx.background_executor().spawn(async move { git::restore(&dir) }).await;
            this.update(cx, |this, cx| {
                this.branch_busy = false;
                this.notice = Some(match done {
                    Ok(()) => Notice::said(t("your changes are back")),
                    Err(why) => Notice::error(tf("not put back: {why}", &[("why", &why)])),
                });
                this.tree.refresh(&root);
                this.read_git(root, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Under the files' head, in a checkout git says nothing of: why, in
    /// git's own words, wrapped and not cut, since the words are what to
    /// do about it. Without it such a folder only lacked its branch and
    /// its marks, and nothing said so.
    fn git_trouble_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let root = self.files_root()?;
        let trouble = self.tree.git_trouble.as_ref().filter(|(of, _)| *of == root).map(|(_, trouble)| trouble.clone())?;
        // The command that puts it right, on a line of its own with a
        // copy button: only for a trouble known for certain
        // (`git::xcode_license`).
        let fix = trouble.fix.map(|command| {
            let key = SharedString::from("git-trouble-fix");
            let done = self.copied.as_ref() == Some(&key);
            let hover_bg = theme.muted;
            h_flex()
                .mt(px(5.))
                .pl(px(8.))
                .pr(px(3.))
                .py(px(2.))
                .gap(px(6.))
                .items_center()
                .rounded(px(6.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.border.opacity(0.6))
                .child(div().flex_1().min_w_0().font_family(theme.mono_font_family.clone()).text_size(px(11.)).text_color(theme.foreground).child(command))
                .child(
                    div()
                        .id(key.clone())
                        .size(px(20.))
                        .flex_shrink_0()
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .managed_tooltip(move |window, cx| crate::workbench::tip(if done { t("Copied") } else { t("Copy") }, window, cx))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.copy_text(key.clone(), command.to_string(), cx);
                        }))
                        .child(Icon::new(if done { IconName::Check } else { IconName::Copy }).with_size(px(12.)).text_color(theme.muted_foreground)),
                )
        });
        // Git's or the system's own words, but for the few the core writes.
        let words = t(&trouble.words).to_string();
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .px(px(12.))
                .py(px(7.))
                .gap(px(8.))
                .items_start()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.warning.opacity(0.10))
                .text_size(px(11.5))
                .line_height(px(16.))
                .child(div().h(px(16.)).flex().items_center().flex_shrink_0().child(Icon::default().path("icons/git-branch.svg").with_size(px(12.)).text_color(theme.warning)))
                .child(v_flex().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).text_color(theme.foreground).child(t("Git did not answer for this folder"))).child(div().text_color(theme.muted_foreground).child(words)).children(fix))
                .with_animation("git-trouble-in", Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t))
                .into_any_element(),
        )
    }

    /// Under the files' head, on a branch that changes were left on:
    /// one line saying so, and the button that puts them back.
    fn stash_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let b = self.branches()?;
        if b.stashed == 0 {
            return None;
        }
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .px(px(12.))
                .py(px(7.))
                .gap(px(8.))
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.primary.opacity(0.07))
                .text_size(px(11.5))
                .child(Icon::default().path("icons/git-branch.svg").with_size(px(12.)).text_color(theme.link).flex_shrink_0())
                .child(div().flex_1().min_w_0().truncate().text_color(theme.foreground).child(t("Changes you left on this branch")))
                .child(crate::branches::small_pill("stash-restore", "icons/undo-2.svg", t("Restore"), Press::Quiet, self.branch_busy, &theme).when(!self.branch_busy, |d| {
                    d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.branch_restore(cx)
                    }))
                }))
                .into_any_element(),
        )
    }

    /// The question a switch asks when there are changes not yet
    /// committed, as GitHub Desktop asks it: leave them on the branch
    /// being left, or bring them along.
    pub(crate) fn render_branch_ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(ask) = self.branch_ask.clone() else { return div().into_any_element() };
        let from = self.branches().map(|b| b.label()).unwrap_or_default();
        let can_leave = self.branches().is_some_and(|b| b.current.is_some());
        // A refusal: its words and one button.
        if let Some((title, words)) = ask.stop.clone() {
            return div()
                .id("branch-ask-overlay")
                .absolute()
                .inset_0()
                .occlude()
                .bg(theme.overlay)
                .flex()
                .flex_col()
                .items_center()
                .pt(px(120.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.branch_ask = None;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("branch-ask")
                        .occlude()
                        .on_click(|_, window, cx| swallow_click(window, cx))
                        .w(px(440.))
                        .max_w(gpui::relative(0.94))
                        .p(px(16.))
                        .gap(px(12.))
                        .rounded(px(16.))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow(float_shadow(&theme))
                        .child(h_flex().gap(px(8.)).items_center().child(Icon::new(IconName::TriangleAlert).with_size(px(15.)).text_color(theme.danger)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title)))
                        .child(div().text_size(px(12.5)).line_height(px(19.)).text_color(theme.foreground).child(words))
                        // The files, a line each, folders quiet and the
                        // name in ink, as GitHub Desktop lists them; past
                        // a few lines they scroll.
                        .when(!ask.files.is_empty(), |d| {
                            let (scroll, _) = self.kept_scroll("pull-files".into(), crate::workbench::Inner::Over);
                            d.child(
                                v_flex()
                                    .id("pull-files")
                                    .max_h(px(160.))
                                    .overflow_y_scroll()
                                    .track_scroll(&scroll)
                                    .font_family(theme.mono_font_family.clone())
                                    .text_size(px(12.))
                                    .line_height(px(19.))
                                    .children(ask.files.iter().map(|f| {
                                        let (folder, name) = change_path(f, None);
                                        h_flex().w_full().child(path_words(folder, name, theme.muted_foreground, theme.foreground))
                                    })),
                            )
                            .child(div().text_size(px(12.5)).line_height(px(19.)).text_color(theme.foreground).child(t("Stash them now to pull, and put them back afterwards.")))
                        })
                        .child({
                            let close = choice_pill("ask-close", "icons/close.svg", t("Close"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                                swallow_click(window, cx);
                                this.branch_ask = None;
                                cx.notify();
                            }));
                            if ask.files.is_empty() {
                                h_flex().w_full().justify_end().child(close).into_any_element()
                            } else {
                                let stash = choice_pill("ask-stash", "icons/archive.svg", t("Stash Changes and Continue"), Press::Primary, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                                    swallow_click(window, cx);
                                    this.branch_ask = None;
                                    this.sync_go(true, true, cx);
                                }));
                                if Self::pills_stack(&[t("Close"), t("Stash Changes and Continue")], self.card_room(440.) - px(32.)) {
                                    v_flex().w_full().gap(px(8.)).child(stash.w_full().justify_center()).child(close.w_full().justify_center()).into_any_element()
                                } else {
                                    h_flex().w_full().gap(px(8.)).child(div().flex_1()).child(close).child(stash).into_any_element()
                                }
                            }
                        }),
                )
                .into_any_element();
        }
        // Bringing is offered once git has said the changes fit there.
        let fits = ask.fit.as_ref().is_some_and(Vec::is_empty);
        // An option says more than its name only when it cannot be
        // taken yet, or at all.
        let bring_line = match &ask.fit {
            None => Some(t("Checking…").to_string()),
            Some(bad) if bad.is_empty() => None,
            Some(bad) => {
                let n = bad.len();
                Some(count(n, "{n} file would conflict there ({files}).", "{n} files would conflict there ({files}).").replace("{files}", &git::name_some(bad)))
            }
        };
        let option = |id: &'static str, on: bool, enabled: bool, title: String, line: Option<String>| {
            h_flex()
                .id(id)
                .w_full()
                .px(px(12.))
                .py(px(10.))
                .gap(px(10.))
                .map(|d| if line.is_some() { d.items_start() } else { d.items_center() })
                .when(on, |d| d.bg(theme.primary.opacity(0.07)))
                .when(enabled && !on, |d| d.cursor_pointer().hover(|s| s.bg(theme.muted.opacity(0.6))))
                // Rounded where the box is, the first at its top and the
                // second at its foot: a clip is a rectangle.
                .map(|d| if id == "ask-leave" { d.rounded_t(px(9.)) } else { d.rounded_b(px(9.)) })
                .when(!enabled, |d| d.opacity(0.45))
                .child(
                    div().when(line.is_some(), |d| d.mt(px(2.))).size(px(14.)).flex_shrink_0().rounded_full().border_1().border_color(if on { theme.primary } else { theme.muted_foreground.opacity(0.6) }).flex().items_center().justify_center().when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(theme.primary))),
                )
                .child(v_flex().flex_1().min_w_0().gap(px(2.)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title)).children(line.map(|line| div().text_size(px(12.)).text_color(theme.muted_foreground).child(line))))
        };
        let pick = |leave: bool| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                let can_leave = this.branches().is_some_and(|b| b.current.is_some());
                if let Some(a) = this.branch_ask.as_mut() {
                    let fits = a.fit.as_ref().is_some_and(Vec::is_empty);
                    // A choice that is not on offer is not taken.
                    if (leave && can_leave) || (!leave && fits) {
                        a.leave = leave;
                    }
                }
                cx.notify();
            })
        };
        // Leaving is the choice to begin with, as in GitHub Desktop, where
        // there is a branch to leave them on.
        let (name, create, leave) = (ask.name.clone(), ask.create, ask.leave && can_leave);
        let go_label = if create { t("Create branch") } else { t("Switch branch") };
        let stack = Self::pills_stack(&[t("Cancel"), go_label], self.card_room(440.) - px(32.));
        // With neither on offer (a detached head whose changes do not
        // fit) there is nothing to go ahead with.
        let ready = leave || fits;
        div()
            .id("branch-ask-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .flex()
            .flex_col()
            .items_center()
            .pt(px(120.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.branch_ask = None;
                cx.notify();
            }))
            .child(
                v_flex()
                    .id("branch-ask")
                    .occlude()
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    .w(px(440.))
                    .max_w(gpui::relative(0.94))
                    .p(px(16.))
                    .gap(px(12.))
                    .rounded(px(16.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(go_label))
                    .child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(t("You have uncommitted changes.")))
                    .child(
                        v_flex()
                            .w_full()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(theme.border)
                            .overflow_hidden()
                            .child(option("ask-leave", leave, can_leave, tf("Leave my changes on {branch}", &[("branch", &from)]), None).on_click(pick(true)))
                            .child(div().h(px(1.)).w_full().bg(theme.border))
                            .child(option("ask-bring", !leave && fits, fits, tf("Bring my changes to {branch}", &[("branch", &name)]), bring_line).on_click(pick(false))),
                    )
                    .child({
                        let cancel = choice_pill("ask-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.branch_ask = None;
                            cx.notify();
                        }));
                        let go = choice_pill("ask-go", "icons/git-branch.svg", go_label, Press::Primary, !ready, &theme).when(ready, |d| {
                            d.on_click(cx.listener(move |this, _, window, cx| {
                                swallow_click(window, cx);
                                this.branch_run(name.clone(), create, if leave { git::Carry::Leave } else { git::Carry::Bring }, cx);
                            }))
                        });
                        if stack {
                            v_flex().w_full().gap(px(8.)).child(go.w_full().justify_center()).child(cancel.w_full().justify_center()).into_any_element()
                        } else {
                            h_flex().w_full().justify_end().gap(px(8.)).child(cancel).child(go).into_any_element()
                        }
                    }),
            )
            .into_any_element()
    }

    /// The list of branches: a card under the button, over a clear
    /// sheet any click puts away, as GitHub's is laid out: a head, a
    /// field that narrows the list or names a new branch, the branches
    /// with a tick on the one checked out.
    pub(crate) fn render_branch_menu(&self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(b) = self.branches() else { return div().into_any_element() };
        let (rows, fresh) = self.branch_matches(cx);
        let focus = self.branch_input.read(cx).focus_handle(cx);
        let typed = self.branch_input.read(cx).value().to_string();
        let view = window.viewport_size();
        let w = px(420.).min(view.width - px(16.));
        let x = (at.x - px(40.)).min(view.width - w - px(8.)).max(px(8.));
        let y = (at.y + px(16.)).min(view.height - px(200.)).max(px(8.));
        // The outline is a thinned ink, not the border color: that is the
        // row's own ground under the pointer, and the pill went with it.
        let chip = |word: &'static str| div().flex_shrink_0().px(px(6.)).rounded_full().border_1().border_color(theme.muted_foreground.opacity(0.4)).text_size(px(10.5)).text_color(theme.muted_foreground).child(word);
        let there = self.push_where();
        let mut list = v_flex().w_full();
        for (ix, (name, remote)) in rows.iter().enumerate() {
            let here = b.current.as_deref() == Some(name.as_str());
            let to = name.clone();
            list = list.child(
                h_flex()
                    .id(("branch-row", ix))
                    .h(BRANCH_ROW_H)
                    .flex_shrink_0()
                    .px(px(8.))
                    .gap(px(6.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .relative()
                    .group("list-row")
                    .child(crate::look::row_plate(6., (false, false)).group_hover("list-row", |s| s.bg(theme.sidebar_accent)))
                    .on_click(cx.listener(move |this, _, window, cx| this.branch_go(to.clone(), false, window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener({
                            let name = name.clone();
                            move |this, ev: &MouseDownEvent, _, cx| {
                                // Not the sheet's own right click, which puts the list away.
                                cx.stop_propagation();
                                let items = this.branch_menu_items(&name);
                                this.open_menu(ev.position, items, cx);
                            }
                        }),
                    )
                    .child(div().w(px(14.)).flex_shrink_0().when(here, |d| d.child(Icon::new(IconName::Check).with_size(px(13.)))))
                    // The name, then a column of its own for the tag, each
                    // starting where the others do, and the time at the
                    // row's far end.
                    .child(div().flex_1().min_w_0().truncate().when(here, |d| d.font_weight(FontWeight::MEDIUM)).child(name.clone()))
                    .child(h_flex().min_w(BRANCH_TAG_W).flex_shrink_0().map(|d| {
                        if b.default.as_deref() == Some(name.as_str()) {
                            d.child(chip(t("default")))
                        } else if *remote {
                            d.child(chip(t("remote")))
                        } else if b.unpublished.contains(name) {
                            // Made here and on no remote yet: a tag that
                            // says so, as the others say what a branch is,
                            // and beside it the arrow that sends it there.
                            // Both in the accent, since it is the one row
                            // with something left to do.
                            let busy = self.branch_publishing.as_deref() == Some(name.as_str());
                            let (to, tip) = (name.clone(), if busy { tf("Pushing to {where}…", &[("where", &there)]) } else { tf("Push to {where}", &[("where", &there)]) });
                            d.gap(px(4.)).child(div().flex_shrink_0().px(px(6.)).rounded_full().border_1().border_color(theme.primary.opacity(0.6)).text_size(px(10.5)).text_color(theme.primary).child(t("local"))).child(
                                div()
                                    .id(("branch-publish", ix))
                                    .size(px(18.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(theme.primary.opacity(0.12))
                                    .when(!busy, |d| d.cursor_pointer().hover(|s| s.bg(theme.primary.opacity(0.28))))
                                    .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        // Not the row's own click, which switches.
                                        cx.stop_propagation();
                                        swallow_click(window, cx);
                                        this.branch_publish(to.clone(), cx);
                                    }))
                                    .child(if busy {
                                        Icon::new(IconName::LoaderCircle).with_size(px(11.)).text_color(theme.primary).rotate(gpui::Radians(crate::ambient::phase(Duration::from_millis(900)) * std::f32::consts::TAU)).into_any_element()
                                    } else {
                                        Icon::new(IconName::ArrowUp).with_size(px(11.)).text_color(theme.primary).into_any_element()
                                    }),
                            )
                        } else {
                            d
                        }
                    }))
                    .child(div().w(BRANCH_WHEN_W).flex_shrink_0().whitespace_nowrap().text_right().text_size(px(11.5)).text_color(theme.muted_foreground).children(b.when.get(name).filter(|at| **at > 0).map(|at| crate::format::ago(*at as f64, self.now)))),
            );
        }
        // Words that leave no branch: said, with the way to make one of
        // that name, as GitHub Desktop has it.
        if rows.is_empty() {
            let typed = self.branch_input.read(cx).value().trim().to_string();
            list = list.child(
                v_flex()
                    .w_full()
                    .px(px(16.))
                    .py(px(18.))
                    .gap(px(6.))
                    .items_center()
                    .child(div().size(px(36.)).rounded_full().bg(theme.primary.opacity(0.10)).flex().items_center().justify_center().child(Icon::default().path("icons/git-branch.svg").with_size(px(17.)).text_color(theme.primary)))
                    .child(div().pt(px(4.)).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Sorry, I can't find that branch")))
                    .child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(t("Do you want to create a new branch instead?")))
                    .child(div().pt(px(8.)).w_full().child(choice_pill("branch-make-new", "icons/git-branch.svg", t("Create New Branch"), Press::Primary, false, &theme).w_full().justify_center().on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.branch_new_open(Some(typed.clone()).filter(|t| !t.is_empty()), window, cx);
                    }))))
                    .child(div().pt(px(6.)).text_size(px(11.5)).text_color(theme.muted_foreground).child(crate::workbench::key_text_wrap(&crate::shortcuts::keyed(t("Press ⌘⇧N to create a branch from anywhere in the app"), "new-branch")).w_full().justify_center())),
            );
        }
        let fresh = fresh.filter(|_| !rows.is_empty());
        let fetch_line = self.branch_fetch_line(cx);
        // What is last in the card is rounded at its foot as the card is.
        let make_last = fetch_line.is_none();
        let list_last = fresh.is_none() && fetch_line.is_none();
        // Where the name stands in the words, for its weight.
        let make_at = t("Create branch {name}…").find("{name}").unwrap_or(0);
        let make = fresh.map(|name| {
            let to = name.clone();
            h_flex()
                .id("branch-make")
                .min_h(px(34.))
                .px(px(12.))
                .py(px(6.))
                .gap(px(7.))
                .items_center()
                .border_t_1()
                .border_color(theme.border)
                .cursor_pointer()
                .text_size(px(12.5))
                .when(make_last, |d| d.rounded_b(px(11.)))
                .hover(|s| s.bg(theme.sidebar_accent))
                .on_click(cx.listener(move |this, _, window, cx| this.branch_new_open(Some(to.clone()), window, cx)))
                .child(Icon::default().path("icons/git-branch.svg").with_size(px(13.)).text_color(theme.muted_foreground).flex_shrink_0())
                .child(div().min_w_0().child(StyledText::new(tf("Create branch {name}…", &[("name", &name)])).with_highlights([(make_at..make_at + name.len(), HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })])))
        });
        // How the list is ordered: the settings panel's segmented
        // control in a small size, its plate sliding to the choice.
        let sort = div().flex_shrink_0().mr(px(4.)).child(self.segmented_sized(
            "branch-sort",
            vec![("recent", t("Recent").to_string(), None), ("name", t("Name").to_string(), None)],
            if self.branch_by_name { "name" } else { "recent" },
            Rc::new(|this: &mut Self, key, window, cx| {
                swallow_click(window, cx);
                this.branch_by_name = key == "name";
                this.save_ui(true);
                cx.notify();
            }),
            true,
            cx,
        ));
        let card = v_flex()
            .id("branch-card")
            .key_context(crate::workbench::SEARCH_CONTEXT)
            .on_action(cx.listener(|this, _: &crate::workbench::Escape, window, cx| this.close_branch_menu(window, cx)))
            .absolute()
            .left(x)
            .top(y)
            .w(w)
            .max_h(view.height - y - px(8.))
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, window, cx| swallow_click(window, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .pl(px(14.))
                    .pr(px(8.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(t("Switch branches")))
                    .child(sort)
                    .child(Button::new("branch-close").ghost().xsmall().icon(IconName::Close).on_click(cx.listener(|this, _, window, cx| this.close_branch_menu(window, cx)))),
            )
            .child(h_flex().flex_shrink_0().mx(px(10.)).mb(px(10.)).gap(px(8.)).items_center().child(
                h_flex()
                    .id("branch-field")
                    .track_focus(&focus)
                    .role(Role::TextInput)
                    .aria_label(t("Find or create a branch"))
                    .aria_value(typed)
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .h(px(32.))
                    .gap(px(4.))
                    .items_center()
                    .rounded(px(8.))
                    .bg(theme.muted)
                    .text_size(px(13.))
                    .child(Icon::new(IconName::Search).with_size(px(13.)).text_color(theme.muted_foreground).flex_shrink_0())
                    .child(div().flex_1().min_w_0().child(gpui_component::input::Input::new(&self.branch_input).appearance(false).bordered(false).on_secondary_click(self.input_menu(&self.branch_input, false, cx)))),
            ).child(choice_pill("branch-new-button", "icons/plus.svg", t("New Branch"), Press::Quiet, false, &theme)
                .role(Role::Button)
                .aria_label(t("New Branch"))
                .managed_tooltip(|window, cx| crate::workbench::tip(crate::shortcuts::keyed(t("New Branch (⌘⇧N)"), "new-branch"), window, cx))
                // As tall as the field it stands beside.
                .h(px(32.))
                .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                let typed = this.branch_input.read(cx).value().trim().to_string();
                let fresh = this.branches().is_some_and(|b| !typed.is_empty() && !b.has(&typed));
                this.branch_new_open(fresh.then_some(typed), window, cx);
            }))))
            .when(true, |d| {
                d.child(
                    v_flex()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .border_t_1()
                        .border_color(theme.border)
                        .when(list_last, |d| d.pb(px(2.)))
                        .child(v_flex().id("branch-scroll").max_h(BRANCH_ROW_H * BRANCH_ROWS as f32 + px(10.)).overflow_y_scroll().track_scroll(&self.branch_scroll).p(px(5.)).child(list))
                        .vertical_scrollbar(&self.branch_scroll),
                )
            })
            .children(make)
            .children(fetch_line);
        let shut = |this: &mut Self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>| this.close_branch_menu(window, cx);
        div().id("branch-sheet").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)).child(card).into_any_element()
    }

    // -- the comparison -------------------------------------------------------

    /// At the right of the files' head: how many files have a change,
    /// on a button that opens the comparison.
    fn changes_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        self.files_root()?;
        // There in any repository, with nothing changed too: the sheet
        // it opens has the history as well, and Push.
        self.branches()?;
        let n = self.changes_count();
        // A button as the branch's is, lit while its sheet is up.
        let open = self.changes.is_some();
        let changes = crate::shortcuts::keyed(t("Changes and History (⌘⇧G)"), "changes");
        let tip = if n > 0 { format!("{} \u{b7} {}", count(n, "{n} changed file", "{n} changed files"), changes) } else { changes };
        Some(
            h_flex()
                .id("changes-pill")
                .flex_shrink_0()
                .h(px(21.))
                .px(px(7.))
                .gap(px(5.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(if open { theme.muted } else { theme.background.opacity(0.6) })
                .hover(|s| s.bg(theme.muted))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(theme.foreground)
                .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| this.open_changes(None, cx)))
                .child(Icon::default().path("icons/git-diff.svg").with_size(px(12.)).text_color(theme.muted_foreground).flex_shrink_0())
                .when(n > 0, |d| d.child(div().font_weight(FontWeight::MEDIUM).child(crate::format::thousands(n))))
                .into_any_element(),
        )
    }

    /// Show the comparison, on that file or on the first changed one.
    pub(crate) fn open_changes(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(folder) = self.files_root() else { return };
        // Of a folder of checkouts, the one the file named is in, else
        // the one in use; and with no file named, the one shown there
        // last while it is still changed, else its first change.
        let root = path.as_ref().and_then(|p| self.repo_of(p)).or_else(|| self.git_dir()).unwrap_or(folder);
        if self.repo_of(&root).is_some() {
            self.tree.repo = Some(root.clone());
        }
        let rows = self.repo_rows(&root);
        let changed = |p: &PathBuf| rows.iter().any(|i| self.tree.changed.get(*i).is_some_and(|(c, _)| c == p));
        let last = self.changes_last.get(&root).filter(|p| changed(p)).cloned();
        let picked = path.or(last).or_else(|| rows.first().and_then(|i| self.tree.changed.get(*i)).map(|(p, _)| p.clone()));
        let files = UniformListScrollHandle::new();
        if let Some(at) = picked.as_ref().and_then(|p| rows.iter().position(|i| self.tree.changed.get(*i).is_some_and(|(c, _)| c == p))) {
            files.scroll_to_item(at, ScrollStrategy::Center);
        }
        let marked: Vec<PathBuf> = picked.iter().cloned().collect();
        self.changes = Some(Changes { root, anchor: picked.clone(), marked, picked, diff: None, pictures: [None, None], list: ListState::new(0, ListAlignment::Top, px(600.)), files, reading: false, band: None, band_live: false, band_at: None, left_out: HashSet::new(), drafts: HashMap::new(), history: false, commits: None, commit: None, commit_files: None, commit_file: None, top: None, commits_scroll: ScrollHandle::new(), cfiles_scroll: ScrollHandle::new(), closing: None, whole: None, all: None, keep_line: None, sel: None, lines_active: false });
        self.changes_focus_due = true;
        // How the branch stands against the remote's, for the buttons
        // that push and pull.
        self.branch_fetch(false, cx);
        self.load_diff(cx);
        cx.notify();
    }

    /// ⌘⇧G: the comparison, shown or put away. Git is asked first when
    /// the files panel never was, so the sheet does not open empty on a
    /// folder with changes.
    pub(crate) fn toggle_changes(&mut self, cx: &mut Context<Self>) {
        if self.changes.as_ref().is_some_and(|c| c.closing.is_none()) {
            return self.close_changes(cx);
        }
        // Whether the folder is in a repository, or holds some, is asked
        // off the main thread: a folder of fifty checkouts was a hundred
        // calls to git before the comparison came.
        let root = self.files_root();
        cx.spawn(async move |this, cx| {
            let asked = root.clone();
            let found = cx.background_executor().spawn(async move { asked.filter(|r| git::inside(r) || !git::repos_under(r).is_empty()) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.files_root() != root || this.changes.as_ref().is_some_and(|c| c.closing.is_none()) {
                    return;
                }
                match found {
                    Some(root) => {
                        this.read_git(root, cx);
                        this.open_changes(None, cx);
                    }
                    None => this.notice = Some(Notice::error(t("open a session in a git repository to see its changes"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Put the comparison away: it fades where it is for a moment, then
    /// is gone.
    pub(crate) fn close_changes(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.changes.as_mut().filter(|c| c.closing.is_none()) else { return };
        c.closing = Some(std::time::Instant::now());
        if let Some(p) = c.picked.clone() {
            self.changes_last.insert(c.root.clone(), p);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHANGES_OUT).await;
            this.update(cx, |this, cx| {
                if this.changes.as_ref().is_some_and(|c| c.closing.is_some()) {
                    this.changes = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn pick_change(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(c) = &mut self.changes else { return };
        if c.picked.as_ref() != Some(&path) {
            c.picked = Some(path);
            c.reading = false;
            self.load_diff(cx);
            cx.notify();
        }
    }

    /// A click on a changed file. Alone it is the one chosen and shown;
    /// with ⌘ it joins or leaves the ones chosen; with ⇧ every file from
    /// the last one clicked to it is chosen. The file shown is one of
    /// them while any is chosen.
    fn change_click(&mut self, path: PathBuf, m: Modifiers, cx: &mut Context<Self>) {
        let order: Vec<PathBuf> = self.change_rows().iter().filter_map(|i| self.tree.changed.get(*i)).map(|(p, _)| p.clone()).collect();
        let Some(c) = &mut self.changes else { return };
        // The click that comes with letting a rectangle go is no click.
        if c.band_live || c.band_at.is_some_and(|at| at.elapsed() < Duration::from_millis(300)) {
            return;
        }
        let mut show = path.clone();
        if m.shift {
            let from = c.anchor.as_ref().or(c.picked.as_ref()).and_then(|a| order.iter().position(|p| p == a)).unwrap_or(0);
            if let Some(to) = order.iter().position(|p| *p == path) {
                c.marked = order[from.min(to)..=from.max(to)].to_vec();
            }
        } else if m.secondary() {
            match c.marked.iter().position(|p| *p == path) {
                Some(ix) => {
                    c.marked.remove(ix);
                    if c.picked.as_ref() == Some(&path) {
                        show = c.marked.last().cloned().unwrap_or(path.clone());
                    } else {
                        show = c.picked.clone().unwrap_or(path.clone());
                    }
                }
                None => c.marked.push(path.clone()),
            }
            c.anchor = Some(path);
        } else {
            c.marked = vec![path.clone()];
            c.anchor = Some(path);
        }
        self.pick_change(show, cx);
        cx.notify();
    }

    /// The rectangle follows the pointer, and the files its rows lie
    /// under are the ones chosen. A press that has not moved a few
    /// points is still a click. Every row is one height, so a row's
    /// place is its number.
    fn changes_band_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let changed = self.tree.changed.clone();
        let rows = self.change_rows();
        let Some(c) = &mut self.changes else { return };
        let Some((from, _)) = c.band else { return };
        if !c.band_live && (at.x - from.x).abs() < px(4.) && (at.y - from.y).abs() < px(4.) {
            return;
        }
        c.band = Some((from, at));
        c.band_live = true;
        let top = {
            let handle = &c.files.0.borrow().base_handle;
            handle.bounds().top() + handle.offset().y
        };
        let (first, last) = (from.y.min(at.y), from.y.max(at.y));
        c.marked = rows
            .iter()
            .enumerate()
            .filter(|(ix, _)| {
                let y = top + CHANGE_ROW_H * *ix as f32;
                y < last && y + CHANGE_ROW_H > first
            })
            .filter_map(|(_, i)| changed.get(*i).map(|(p, _)| p.clone()))
            .collect();
        cx.notify();
    }

    /// A click on the list's empty room lets what is chosen go. The
    /// file shown stays shown.
    fn changes_let_go(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.changes else { return };
        if c.band_live || c.band_at.is_some_and(|at| at.elapsed() < Duration::from_millis(300)) || c.marked.is_empty() {
            return;
        }
        c.marked.clear();
        c.anchor = None;
        cx.notify();
    }

    /// The press is over. The file shown is one of those chosen, when
    /// any is.
    fn changes_band_end(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.changes else { return };
        let was = c.band.take().is_some();
        if std::mem::take(&mut c.band_live) {
            c.band_at = Some(std::time::Instant::now());
            match c.marked.first().cloned() {
                Some(first) if c.picked.as_ref().is_none_or(|p| !c.marked.contains(p)) => {
                    c.anchor = Some(first.clone());
                    self.pick_change(first, cx);
                }
                _ => {}
            }
        }
        if was {
            cx.notify();
        }
    }

    /// A right click on a changed file: the menu of the several chosen
    /// when it is one of them, and else its own, which chooses it alone.
    fn changes_menu(&mut self, path: PathBuf, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(c) = &mut self.changes else { return };
        let several = c.marked.len() > 1 && c.marked.contains(&path);
        let items = if several {
            let paths = c.marked.clone();
            let item = |label: &'static str, what: FileDo| (label, MenuDo::Files(what, paths.clone()));
            vec![item(t("Add to Message"), FileDo::Mention), item(t("Copy Paths"), FileDo::CopyPath), item(t("Copy Relative Paths"), FileDo::CopyRel), ("", MenuDo::Rule), (t("Discard Changes"), MenuDo::Discard(paths.clone()))]
        } else {
            c.marked = vec![path.clone()];
            c.anchor = Some(path.clone());
            self.pick_change(path.clone(), cx);
            let item = |label: &'static str, what: FileDo| (label, MenuDo::File(what, path.clone()));
            let mut items = Vec::new();
            // A file taken out has nothing to open or to show.
            if path.exists() {
                items.extend([item(t("Open"), FileDo::Open), item(t(crate::sys::REVEAL_LABEL), FileDo::Reveal), ("", MenuDo::Rule), item(t("Add to Message"), FileDo::Mention)]);
            }
            items.extend([item(t("Copy Path"), FileDo::CopyPath), item(t("Copy Relative Path"), FileDo::CopyRel), ("", MenuDo::Rule), (t("Discard Changes"), MenuDo::Discard(vec![path.clone()]))]);
            items
        };
        self.open_menu(at, items, cx);
    }

    /// The lines showing in the comparison, and the name they are kept
    /// under.
    fn diff_shown(&self) -> Option<(PathBuf, Rc<git::Diff>)> {
        let c = self.changes.as_ref()?;
        let showing = if c.history { crate::branches::history_key(c) } else { c.picked.clone() };
        c.diff.clone().filter(|(of, _)| Some(of) == showing.as_ref())
    }

    /// A press on the comparison's lines, on row `ix` of side `side` at
    /// byte `at`: the selection starts there, or with ⇧ reaches there; a
    /// second press takes the word, a third the line. The keyboard's ⌘A
    /// and ⌘C are the lines' from here.
    pub(crate) fn diff_press(&mut self, ix: usize, side: usize, at: usize, clicks: usize, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.changes_focus, cx);
        let text = self.diff_shown().and_then(|(_, d)| d.rows.get(ix).and_then(|r| side_text(r, side)).map(str::to_string));
        let Some(c) = &mut self.changes else { return };
        c.lines_active = true;
        let Some(text) = text else { return };
        let at = at.min(text.len());
        c.sel = Some(match (clicks, c.sel) {
            (1, Some(s)) if shift && s.side == side => DiffSel { head: (ix, at), ..s },
            (2, _) => {
                let w = word_at(&text, at);
                DiffSel { side, anchor: (ix, w.start), head: (ix, w.end) }
            }
            (n, _) if n >= 3 => DiffSel { side, anchor: (ix, 0), head: (ix, text.len()) },
            _ => DiffSel { side, anchor: (ix, at), head: (ix, at) },
        });
        cx.notify();
    }

    /// The pointer moved with the button down over row `ix` of side
    /// `side`, at byte `at` there: the selection reaches it. Over the
    /// other side, it reaches the row's end going down, its start going up.
    pub(crate) fn diff_drag(&mut self, ix: usize, side: usize, at: usize, cx: &mut Context<Self>) {
        let len = self.diff_shown().and_then(|(_, d)| d.rows.get(ix).and_then(|r| self.changes.as_ref().and_then(|c| c.sel).and_then(|s| side_text(r, s.side))).map(str::len));
        let Some(s) = self.changes.as_mut().and_then(|c| c.sel.as_mut()) else { return };
        let at = if side == s.side { at } else if ix >= s.anchor.0 { usize::MAX } else { 0 };
        let head = (ix, at.min(len.unwrap_or(0)));
        if s.head != head {
            s.head = head;
            cx.notify();
        }
    }

    /// A right click on the lines: Copy for what is selected, Select All,
    /// and the whole file shown or cut back to the changes.
    pub(crate) fn diff_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.changes_focus, cx);
        let Some((of, d)) = self.diff_shown() else { return };
        let Some(c) = &mut self.changes else { return };
        c.lines_active = true;
        let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
        if c.sel.is_some_and(|s| !s.is_empty()) {
            items.push((t("Copy"), MenuDo::Diff(DiffDo::Copy)));
        }
        items.push((t("Select All"), MenuDo::Diff(DiffDo::SelectAll)));
        // A file whose lines all show has nothing to expand.
        let whole = c.whole.as_ref() == Some(&of);
        if whole {
            items.extend([("", MenuDo::Rule), (t("Collapse Expanded Lines"), MenuDo::Diff(DiffDo::Collapse))]);
        } else if d.rows.iter().any(|r| matches!(r, git::Row::Hunk(_))) {
            items.extend([("", MenuDo::Rule), (t("Expand Whole File"), MenuDo::Diff(DiffDo::Expand))]);
        }
        self.open_menu(at, items, cx);
    }

    pub(crate) fn diff_do(&mut self, what: DiffDo, cx: &mut Context<Self>) {
        let Some((of, d)) = self.diff_shown() else { return };
        let Some(c) = &mut self.changes else { return };
        match what {
            DiffDo::Copy => {
                if let Some(s) = c.sel.filter(|s| !s.is_empty()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(diff_sel_text(&d, &s)));
                }
            }
            // The side the selection is on, else what is there now; the
            // last commit's for a file that is gone.
            DiffDo::SelectAll => {
                let side = c.sel.map(|s| s.side).unwrap_or(if d.rows.iter().any(|r| side_text(r, 1).is_some()) { 1 } else { 0 });
                let lines: Vec<(usize, usize)> = d.rows.iter().enumerate().filter_map(|(ix, r)| side_text(r, side).map(|t| (ix, t.len()))).collect();
                if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
                    c.sel = Some(DiffSel { side, anchor: (first.0, 0), head: *last });
                }
            }
            DiffDo::Expand | DiffDo::Collapse => {
                // The line at the top stays there as the lines around it
                // come and go.
                let top = c.list.logical_scroll_top().item_ix;
                c.keep_line = d.rows.get(top..).and_then(|rows| rows.iter().find_map(row_line));
                c.whole = (what == DiffDo::Expand).then_some(of);
                c.sel = None;
                if c.history {
                    if let Some(file) = c.commit_file.clone() {
                        self.history_file(file, cx);
                    }
                } else {
                    self.load_diff(cx);
                }
            }
        }
        cx.notify();
    }

    /// "Show All" under a comparison cut short: every line of it, read
    /// again with the line at the top kept there.
    pub(crate) fn diff_show_all(&mut self, cx: &mut Context<Self>) {
        let Some((of, d)) = self.diff_shown() else { return };
        let Some(c) = &mut self.changes else { return };
        let top = c.list.logical_scroll_top().item_ix;
        c.keep_line = d.rows.get(top..).and_then(|rows| rows.iter().find_map(row_line));
        c.all = Some(of);
        c.sel = None;
        if c.history {
            if let Some(file) = c.commit_file.clone() {
                self.history_file(file, cx);
            }
        } else {
            self.load_diff(cx);
        }
        cx.notify();
    }

    /// Read the picked file's lines against the last commit, off the
    /// main thread. Run again on the clock while the comparison shows;
    /// the lines are replaced only when they differ, so reading on does
    /// not move the reader.
    pub(crate) fn load_diff(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.changes else { return };
        let Some(path) = c.picked.clone() else { return };
        // The history's lines are a commit's, read once: the clock's
        // reading of the picked file would take their place.
        if c.reading || c.history {
            return;
        }
        c.reading = true;
        let root = c.root.clone();
        let how = git::Lines { whole: c.whole.as_ref() == Some(&path), all: c.all.as_ref() == Some(&path) };
        let whole = how.whole;
        let state = self.tree.changed.iter().find(|(p, _)| *p == path).map(|(_, s)| *s).unwrap_or(git::State::Modified);
        let from = self.changed_from(&path);
        cx.spawn(async move |this, cx| {
            let of = path.clone();
            let diff = cx.background_executor().spawn(async move { git::diff_in(&root, &of, state, from.as_deref(), how) }).await;
            this.update(cx, |this, cx| {
                let Some(c) = &mut this.changes else { return };
                if c.picked.as_ref() != Some(&path) {
                    return;
                }
                c.reading = false;
                // Asked for before the history was turned to: the lines
                // showing are a commit's now, and these took their place,
                // so the history said "Reading…" until a file was clicked.
                if c.history {
                    return;
                }
                // Expanded, collapsed or shown all while this was read:
                // read again.
                if (c.whole.as_ref() == Some(&path)) != whole || (c.all.as_ref() == Some(&path)) != how.all {
                    this.load_diff(cx);
                    return;
                }
                if c.diff.as_ref().is_none_or(|(was, d)| *was != path || **d != diff) {
                    c.list.reset(diff.rows.len());
                    keep_line_at_top(c, &diff);
                    c.sel = None;
                    c.pictures = picture_sides(&path, &diff);
                    c.diff = Some((path, Rc::new(diff)));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The comparison: a sheet over the window, the changed files at
    /// its left and the picked one's lines at its right, what was beside
    /// what is, as GitHub Desktop sets them.
    pub(crate) fn render_changes(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(c) = &self.changes else { return div().into_any_element() };
        let dark = theme.mode.is_dark();
        let changed = self.tree.changed.clone();
        let root = c.root.clone();
        let picked = c.picked.clone();
        let entity = cx.weak_entity();
        let (hover, chosen_bg, ink, quiet, mono) = (row_hover(&theme, dark), theme.primary.opacity(if dark { 0.18 } else { 0.12 }), theme.foreground, theme.muted_foreground, theme.mono_font_family.clone());
        let marked: Rc<HashSet<PathBuf>> = Rc::new(c.marked.iter().cloned().collect());
        let left_out: Rc<HashSet<PathBuf>> = Rc::new(c.left_out.clone());
        let (accent, on_accent) = (theme.primary, theme.primary_foreground);
        let rows = Rc::new(self.change_rows());
        let nrows = rows.len();
        // Of a folder of checkouts, which one the comparison is on: its
        // name in what is said, and its button in the head.
        let repo_name = self.repo_of(&root).map(|d| Self::repo_name(&d));
        let repo_pill = self.repo_pill("changes-repo-pill", cx);
        let status = self.tree.git.as_ref().map(|(_, st)| st.clone());
        let files = uniform_list("changes-files", rows.len(), {
            let (changed, root, marked, rows) = (changed.clone(), root.clone(), marked.clone(), rows.clone());
            // The room a row has for its path.
            let path_room = f32::from(self.changes_w_now()) - PATH_CHROME - TICK_CHROME;
            move |range: std::ops::Range<usize>, window: &mut Window, cx: &mut App| {
                range
                    .map(|ix| {
                        let (at, fx) = (ix, rows[ix]);
                        let (path, state) = changed[fx].clone();
                        let ix = fx;
                        // A rename is one row, from the old path to the new.
                        let from = status.as_ref().and_then(|st| st.from(&path)).map(|f| rel_words(f, &root));
                        let (folder, name) = change_path(&rel_words(&path, &root), from.as_deref());
                        let rel = format!("{folder}{name}");
                        let tint = git_color(state, dark);
                        // Chosen rows one under another are one lit block.
                        let is = |at: Option<usize>| at.and_then(|at| rows.get(at)).is_some_and(|i| changed.get(*i).is_some_and(|(p, _)| marked.contains(p)));
                        let (chosen, above, below) = (marked.contains(&path), is(at.checked_sub(1)), is(Some(at + 1)));
                        let (entity, menu_entity, menu_path) = (entity.clone(), entity.clone(), path.clone());
                        // The box that says the file goes into the commit.
                        let taken = !left_out.contains(&path);
                        let (tick_entity, tick_path) = (entity.clone(), path.clone());
                        let tick = div()
                            .id(("change-tick", ix))
                            .flex_shrink_0()
                            .size(px(15.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if taken { accent } else { quiet.opacity(0.7) })
                            .when(taken, |d| d.bg(accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(taken, |d| d.child(Icon::new(IconName::Check).with_size(px(10.)).text_color(on_accent)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                swallow_click(window, cx);
                                tick_entity.update(cx, |this, cx| this.commit_tick(tick_path.clone(), cx)).ok();
                            });
                        let row = h_flex()
                            .id(("change-row", ix))
                            .w_full()
                            .h(CHANGE_ROW_H)
                            .px(px(8.))
                            .gap(px(6.))
                            .items_center()
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .relative()
                            .group("change-row")
                            .child(crate::look::row_plate(6., (chosen && above, chosen && below)).map(|d| if chosen { d.bg(chosen_bg) } else { d.group_hover("change-row", move |s| s.bg(hover)) }))
                            .on_click(move |e: &ClickEvent, window, cx| {
                                // Not the list's too, which lets go.
                                swallow_click(window, cx);
                                entity.update(cx, |this, cx| this.change_click(path.clone(), e.modifiers(), cx)).ok();
                            })
                            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                menu_entity.update(cx, |this, cx| this.changes_menu(menu_path.clone(), e.position, cx)).ok();
                            })
                            // A path that is cut is whole under the pointer.
                            .when(list_words_w(&rel, FontWeight::NORMAL, window, cx) > path_room, |d| {
                                let whole = rel.clone();
                                d.managed_tooltip(move |window, cx| crate::workbench::tip(whole.clone(), window, cx))
                            })
                            .child(tick)
                            .child(img(crate::file_icons::path(&name, false, false, dark)).size(px(16.)).flex_shrink_0())
                            .child(path_words(folder, name, quiet, ink))
                            .child(div().w(px(12.)).flex_shrink_0().flex().justify_center().text_size(px(11.)).text_color(tint).children(state.letter()));
                        // The list gives a row its whole width; the plate is inset from it.
                        div().w_full().h(CHANGE_ROW_H).px(px(6.)).child(row).into_any_element()
                    })
                    .collect::<Vec<_>>()
            }
        })
        .track_scroll(&c.files)
        .size_full();

        // Whose lines show: the picked file's, or in the history the
        // picked commit's file's.
        let showing = if c.history { crate::branches::history_key(c) } else { picked.clone() };
        let shown = c.diff.as_ref().filter(|(of, _)| Some(of) == showing.as_ref()).map(|(_, d)| d.clone());
        let rel = picked.as_ref().map(|p| p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/")).unwrap_or_default();
        // Over the lines a rename reads from its old path to its new.
        let head_words = picked.as_ref().map(|p| self.change_words(p, &root)).unwrap_or_default();
        // GitHub's own colors for a line put in and a line taken out:
        // the line's ground, a stronger one behind its number, and the
        // strongest behind the words that changed on it.
        let rgba_of = |hex: u32, a: f32| Hsla::from(rgb(hex)).opacity(a);
        let (add, add_no, del, del_no) = if dark { (rgba_of(0x2ea043, 0.16), rgba_of(0x3fb950, 0.30), rgba_of(0xf85149, 0.14), rgba_of(0xf85149, 0.30)) } else { (Hsla::from(rgb(0xe6ffec)), Hsla::from(rgb(0xccffd8)), Hsla::from(rgb(0xffebe9)), Hsla::from(rgb(0xffd7d5))) };
        let (add_word, del_word) = if dark { (rgba_of(0x2ea043, 0.40), rgba_of(0xf85149, 0.40)) } else { (Hsla::from(rgb(0xabf2bc)), rgba_of(0xff8182, 0.40)) };
        let binary = shown.as_ref().is_some_and(|d| d.binary && d.pictures.is_none());
        // How the file shown changed: a rename with no line changed says so.
        let shown_state = if c.history { c.commit_files.as_ref().and_then(|(_, f)| f.iter().find(|f| Some(&f.path) == c.commit_file.as_ref())).map(|f| f.state) } else { picked.as_ref().and_then(|p| changed.iter().find(|(q, _)| q == p)).map(|(_, s)| *s) };
        let body = match &shown {
            None if showing.is_none() && !c.history => no_lines("icons/circle-check.svg", match &repo_name { Some(r) => tf("Nothing has changed in {repo} since the last commit.", &[("repo", r)]), None => t("Nothing has changed since the last commit.").to_string() }, String::new(), &theme),
            None => div().p(px(20.)).text_size(px(12.5)).text_color(quiet).child(if showing.is_some() { t("Reading…").to_string() } else { String::new() }).into_any_element(),
            Some(d) if d.pictures.is_some() => picture_compare(d.pictures.as_ref().unwrap(), &c.pictures, self.changes_pictures.as_ref(), &theme),
            Some(_) if binary => {
                let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                v_flex().size_full().items_center().justify_center().gap(px(14.)).p(px(32.)).child(crate::pictures::kind_tile(&name, 72., dark)).child(v_flex().items_center().gap(px(6.)).max_w(px(420.)).child(div().max_w_full().truncate().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(ink).child(name)).child(div().text_center().text_size(px(12.5)).text_color(quiet).child(t("This file is not text, so there are no lines to compare.")))).into_any_element()
            }
            Some(d) if d.submodule.is_some() => {
                let (said, more) = submodule_words(d.submodule.as_ref().unwrap());
                no_lines("icons/git-branch.svg", said, more, &theme)
            }
            Some(d) if d.rows.is_empty() => {
                let (icon, said) = match (mode_words(d), shown_state) {
                    (Some((link, words)), _) => (if link { "icons/symlink.svg" } else { "icons/settings-2.svg" }, words),
                    (None, Some(git::State::Renamed)) => ("icons/check.svg", t("Renamed, with no lines changed.").to_string()),
                    (None, Some(git::State::Copied)) => ("icons/check.svg", t("Copied, with no lines changed.").to_string()),
                    _ => ("icons/check.svg", t("No lines differ (the file is empty, or only its mode changed).").to_string()),
                };
                no_lines(icon, said, String::new(), &theme)
            }
            Some(d) => {
                let note = diff_note(d);
                let conflicted = d.conflicts.is_some_and(|n| n > 0);
                let rows = d.clone();
                // A file that is all new, or all gone, has one side to
                // show, and gets the whole width for it.
                let lone = |pick: fn(&git::Row) -> bool| rows.rows.iter().all(pick);
                let (all_new, all_gone) = (lone(|r| matches!(r, git::Row::Changed { left: None, .. })), lone(|r| matches!(r, git::Row::Changed { right: None, .. })));
                let (border, band, mono) = (theme.border, theme.muted.opacity(0.5), mono.clone());
                let (sel, sel_color, entity) = (c.sel, theme.selection, cx.weak_entity());
                let lines = gpui::list(c.list.clone(), move |ix, _, _| {
                    let Some(row) = rows.rows.get(ix) else { return div().into_any_element() };
                    // The words that changed on each side of the row.
                    let changed = rows.words.get(&ix);
                    let words = |side: usize, color: Hsla| changed.map(|m| m[side].iter().map(|r| (r.clone(), HighlightStyle { background_color: Some(color), ..Default::default() })).collect::<Vec<_>>()).unwrap_or_default();
                    // One side of a row: the number on its ground, a mark,
                    // the words. A press anywhere on it selects in its
                    // words, as a drag over it does: the place is read off
                    // the words as they were laid out in this frame.
                    let side = |which: usize, cell: Option<(&u32, &str)>, mark: &'static str, ground: Option<(Hsla, Hsla)>, marks: Vec<(std::ops::Range<usize>, HighlightStyle)>| {
                        let text = cell.map(|(_, t)| {
                            let lit = sel.filter(|s| s.side == which).and_then(|s| s.on_row(ix, t.len()));
                            if t.is_empty() { StyledText::new(" ") } else { StyledText::new(t.to_string()).with_highlights(with_selection(marks, lit, sel_color)) }
                        });
                        let layout = text.as_ref().map(|s| s.layout().clone());
                        let place = move |at: Point<Pixels>| layout.as_ref().map_or(0, |l| l.index_for_position(at).unwrap_or_else(|i| i));
                        let (press_entity, drag_entity, menu_entity, drag_place) = (entity.clone(), entity.clone(), entity.clone(), place.clone());
                        h_flex()
                            .id(("diff-side", ix * 2 + which))
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .cursor_text()
                            .when_some(ground, |el, (bg, _)| el.bg(bg))
                            .when(cell.is_none(), |el| el.bg(band.opacity(0.35)))
                            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                                let at = place(e.position);
                                press_entity.update(cx, |this, cx| this.diff_press(ix, which, at, e.click_count, e.modifiers.shift, window, cx)).ok();
                            })
                            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                                if e.pressed_button == Some(MouseButton::Left) {
                                    let at = drag_place(e.position);
                                    drag_entity.update(cx, |this, cx| this.diff_drag(ix, which, at, cx)).ok();
                                }
                            })
                            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                menu_entity.update(cx, |this, cx| this.diff_menu(e.position, window, cx)).ok();
                            })
                            .child(div().w(px(46.)).h_full().flex_shrink_0().pr(px(8.)).text_right().text_color(quiet).when_some(ground, |el, (_, no)| el.bg(no)).children(cell.map(|(n, _)| n.to_string())))
                            .child(div().w(px(18.)).flex_shrink_0().text_center().text_color(quiet).child(if cell.is_some() { mark } else { "" }))
                            .child(div().flex_1().min_w_0().pr(px(8.)).text_color(ink).children(text))
                    };
                    let line = h_flex().w_full().items_stretch().font_family(mono.clone()).text_size(px(12.)).line_height(px(19.));
                    match row {
                        git::Row::Hunk(head) => h_flex().w_full().h(px(28.)).px(px(14.)).items_center().bg(band).border_t_1().border_b_1().border_color(border).font_family(mono.clone()).text_size(px(11.5)).text_color(quiet).child(div().truncate().child(head.clone())).into_any_element(),
                        git::Row::Same { old, new, text } => line.child(side(0, Some((old, text)), "", None, Vec::new())).child(div().w(px(1.)).flex_shrink_0().bg(border)).child(side(1, Some((new, text)), "", None, Vec::new())).into_any_element(),
                        git::Row::Changed { right: Some((n, t)), .. } if all_new => line.child(side(1, Some((n, t.as_str())), "+", Some((add, add_no)), Vec::new())).into_any_element(),
                        git::Row::Changed { left: Some((n, t)), .. } if all_gone => line.child(side(0, Some((n, t.as_str())), "-", Some((del, del_no)), Vec::new())).into_any_element(),
                        git::Row::Changed { left, right } => line
                            .child(side(0, left.as_ref().map(|(n, t)| (n, t.as_str())), "-", left.as_ref().map(|_| (del, del_no)), words(0, del_word)))
                            .child(div().w(px(1.)).flex_shrink_0().bg(border))
                            .child(side(1, right.as_ref().map(|(n, t)| (n, t.as_str())), "+", right.as_ref().map(|_| (add, add_no)), words(1, add_word)))
                            .into_any_element(),
                    }
                })
                .size_full();
                // Room under the lines as deep as the sheet's corner, so
                // a line's ground never stands square past its curve. The
                // note of a cut stands there instead when there is one,
                // with "Show All" until all has been asked for. What the
                // lines do not show of the file is said over them.
                let more = d.cut && c.all.as_ref() != showing.as_ref();
                v_flex()
                    .size_full()
                    .when(!d.cut, |el| el.pb(px(15.)))
                    .when_some(note, |el, note| el.child(div().flex_shrink_0().px(px(14.)).py(px(8.)).border_b_1().border_color(theme.border).text_size(px(12.)).text_color(if conflicted { git_color(git::State::Conflict, dark) } else { quiet }).child(note)))
                    .child(div().relative().flex_1().min_h_0().child(lines).vertical_scrollbar(&c.list))
                    .when(d.cut, |el| {
                        el.child(
                            h_flex()
                                .flex_shrink_0()
                                .min_h(px(36.))
                                .pl(px(14.))
                                .pr(px(14.))
                                .py(px(6.))
                                .gap(px(10.))
                                .items_center()
                                .border_t_1()
                                .border_color(theme.border)
                                .text_size(px(12.))
                                .text_color(quiet)
                                .child(div().flex_1().min_w_0().child(t("Only the beginning of this comparison is shown.")))
                                .when(more, |el| el.child(crate::branches::small_pill("diff-show-all", "icons/unfold.svg", t("Show All"), Press::Quiet, false, &theme).flex_shrink_0().on_click(cx.listener(|this, _, window, cx| {
                                    swallow_click(window, cx);
                                    this.diff_show_all(cx);
                                })))),
                        )
                    })
                    .into_any_element()
            }
        };
        // Discard is asked of every file chosen; Open and Reveal of the one shown.
        // With none chosen, all three are asked of the file shown.
        let (open, reveal, discard) = (picked.clone().filter(|_| c.marked.len() <= 1), picked.clone().filter(|_| c.marked.len() <= 1), if c.marked.is_empty() { picked.clone().map(|p| vec![p]) } else { Some(c.marked.clone()) });
        let discard_label: SharedString = if c.marked.len() > 1 { tf("Discard {n}", &[("n", &c.marked.len())]).into() } else { t("Discard").into() };
        // The rectangle, over the rows, cut to the list's room.
        let band = c.band.filter(|_| c.band_live).map(|(a, b)| {
            let room = c.files.0.borrow().base_handle.bounds();
            let (left, top) = (a.x.min(b.x).max(room.left()), a.y.min(b.y).max(room.top()));
            let (right, bottom) = (a.x.max(b.x).min(room.right()), a.y.max(b.y).min(room.bottom()));
            div().absolute().left(left - room.left()).top(top - room.top()).w((right - left).max(px(0.))).h((bottom - top).max(px(0.))).rounded(px(3.)).border_1().border_color(theme.primary.opacity(0.7)).bg(theme.primary.opacity(0.12))
        });
        let counts = shown.as_ref().filter(|d| !d.binary).map(|d| (d.added, d.removed));
        let branch = self.branches().map(|b| b.label());
        div()
            .id("changes-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .flex()
            .items_center()
            .justify_center()
            // The strip's height over and under the sheet, so it stays in
            // the window's middle: as a share of the height, a low
            // window put the sheet's head under its three buttons.
            .py(crate::workbench::TITLEBAR_H)
            // And beside it, where the traffic lights stand in a column
            // at the folded sidebar's head, lower than the strip.
            .px(self.lights_side(crate::workbench::TITLEBAR_H))
            .on_click(cx.listener(|this, _, _, cx| this.close_changes(cx)))
            .child(
                v_flex()
                    .id("changes-sheet")
                    .occlude()
                    // ⌘A chooses every file, while the sheet itself has
                    // the keyboard: in a field of the commit's it is
                    // the field's.
                    .track_focus(&self.changes_focus)
                    // ⌘↩ commits and ⌘P pushes, as in GitHub Desktop,
                    // wherever in the sheet the keyboard is. ⌘↩ is the
                    // window's Send, taken here before the composer's.
                    .on_action(cx.listener(|this, _: &crate::workbench::Send, window, cx| {
                        if this.changes.as_ref().is_some_and(|c| !c.history) {
                            this.commit_go(window, cx);
                        }
                    }))
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        let keys = &e.keystroke;
                        if keys.key == "p" && keys.modifiers.secondary() && !keys.modifiers.shift && !keys.modifiers.alt {
                            if this.sync_words().is_some_and(|(_, what)| what == Some(false)) {
                                this.sync_go(false, false, cx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        // After a press in the lines, ⌘A and ⌘C are theirs.
                        let lines = this.changes.as_ref().is_some_and(|c| c.lines_active) && this.changes_focus.is_focused(window);
                        let plain = keys.modifiers.secondary() && !keys.modifiers.shift && !keys.modifiers.alt;
                        if lines && plain && matches!(keys.key.as_str(), "a" | "c") {
                            this.diff_do(if keys.key == "a" { DiffDo::SelectAll } else { DiffDo::Copy }, cx);
                            cx.stop_propagation();
                            return;
                        }
                        if keys.key == "a" && keys.modifiers.secondary() && !keys.modifiers.shift && !keys.modifiers.alt && this.changes_focus.is_focused(window) {
                            let all: Vec<PathBuf> = this.change_rows().iter().filter_map(|i| this.tree.changed.get(*i)).map(|(p, _)| p.clone()).collect();
                            if let Some(c) = &mut this.changes {
                                c.anchor = all.first().cloned();
                                c.marked = all;
                            }
                            cx.stop_propagation();
                            cx.notify();
                        } else if matches!(keys.key.as_str(), "up" | "down") && !keys.modifiers.modified() && this.changes_focus.is_focused(window) && this.changes.as_ref().is_some_and(|c| c.history) {
                            this.history_step(keys.key == "down", cx);
                            cx.stop_propagation();
                        }
                    }))
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    .w(gpui::relative(0.96))
                    .h_full()
                    .rounded(px(16.))
                    .overflow_hidden()
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(
                        h_flex()
                            .h(px(48.))
                            .flex_shrink_0()
                            .pl(px(18.))
                            .pr(px(12.))
                            .gap(px(10.))
                            .items_center()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(Icon::default().path("icons/git-diff.svg").with_size(px(15.)).text_color(quiet).flex_shrink_0())
                            // The two things the sheet shows: what is not
                            // committed yet, and what has been.
                            .child(div().flex_shrink_0().child(self.segmented_sized(
                                "changes-tab",
                                vec![("changes", t("Changes").to_string(), None), ("history", t("History").to_string(), None)],
                                if c.history { "history" } else { "changes" },
                                Rc::new(|this: &mut Self, key, window, cx| {
                                    swallow_click(window, cx);
                                    this.history_show(key == "history", cx);
                                }),
                                true,
                                cx,
                            )))
                            .child(div().flex_shrink_0().text_size(px(12.)).text_color(quiet).child(if c.history { c.commits.as_ref().map(|l| {
                                let n = l.len();
                                count(n, "{n} commit", "{n} commits")
                            }).unwrap_or_default() } else { count(nrows, "{n} file", "{n} files") }))
                            // Of a folder of checkouts, the one the sheet
                            // is on stands before the branch, a button.
                            .when_some(branch, |el, b| {
                                let at = h_flex().min_w_0().gap(px(6.)).items_center().children(repo_pill).child(h_flex().min_w_0().gap(px(4.)).items_center().child(Icon::default().path("icons/git-branch.svg").with_size(px(12.)).flex_shrink_0()).child(div().min_w_0().truncate().text_color(ink).child(b)));
                                el.child(crate::i18n::weave(t("on {branch}"), vec![("branch", at.into_any_element())], h_flex().min_w_0().gap(px(6.)).items_center().text_size(px(12.)).text_color(quiet)))
                            })
                            .child(div().flex_1())
                            .child(Button::new("changes-close").ghost().small().icon(IconName::Close).on_click(cx.listener(|this, _, _, cx| this.close_changes(cx)))),
                    )
                    .child(if c.history {
                        self.render_history(body, counts, window, cx)
                    } else {
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .items_stretch()
                            // A clip is a rectangle, so the column's ground is
                            // rounded where the sheet's corner is: square, it
                            // showed past the sheet's own curve.
                            .relative()
                            .child(v_flex().w(self.changes_w_now()).flex_shrink_0().border_r_1().border_color(theme.border).bg(theme.sidebar).rounded_bl(px(15.)).child(
                                div()
                                    .id("changes-list")
                                    .relative()
                                    .w_full()
                                    .flex_1()
                                    .min_h_0()
                                    .py(px(6.))
                                    // A press anywhere in the list may become a
                                    // rectangle dragged over the files.
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &MouseDownEvent, _, _| {
                                            if let Some(c) = &mut this.changes {
                                                c.band = Some((e.position, e.position));
                                                c.band_live = false;
                                            }
                                        }),
                                    )
                                    // A press on the files gives the sheet the
                                    // keyboard back from a field of the commit's.
                                    .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                                        window.focus(&this.changes_focus, cx);
                                        if let Some(c) = &mut this.changes {
                                            c.lines_active = false;
                                        }
                                    }))
                                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                                        if e.pressed_button == Some(MouseButton::Left) {
                                            this.changes_band_to(e.position, cx);
                                        }
                                    }))
                                    .on_click(cx.listener(|this, _, _, cx| this.changes_let_go(cx)))
                                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.changes_band_end(cx)))
                                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.changes_band_end(cx)))
                                    .child(div().relative().size_full().child(files).children(band))
                                    .vertical_scrollbar(&c.files),
                            ).child(self.render_commit_box(cx)))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .h(px(38.))
                                            .flex_shrink_0()
                                            .px(px(14.))
                                            .gap(px(10.))
                                            .items_center()
                                            .border_b_1()
                                            .border_color(theme.border)
                                            .child(div().flex_1().min_w_0().truncate().font_family(theme.mono_font_family.clone()).text_size(px(12.)).child(head_words))
                                            .when_some(counts, |el, (a, r)| {
                                                el.child(div().flex_shrink_0().font_family(theme.mono_font_family.clone()).text_size(px(11.5)).text_color(git_color(git::State::Added, dark)).child(format!("+{a}")))
                                                    .child(div().flex_shrink_0().font_family(theme.mono_font_family.clone()).text_size(px(11.5)).text_color(git_color(git::State::Deleted, dark)).child(format!("\u{2212}{r}")))
                                            })
                                            .when_some(discard, |el, p| {
                                                let this = cx.entity().downgrade();
                                                el.child(crate::branches::small_pill("changes-discard", "icons/undo-2.svg", discard_label.clone(), Press::Danger, false, &theme).on_click(move |_, _, cx| {
                                                    let _ = this.update(cx, |this, cx| this.ask_discard(p.clone(), cx));
                                                }))
                                            })
                                            .when_some(open, |el, p| el.child(crate::branches::small_pill("changes-open", "icons/external-link.svg", t("Open"), Press::Quiet, false, &theme).on_click(move |_, _, _| crate::sys::open_path(&p))))
                                            .when_some(reveal, |el, p| el.child(crate::branches::small_pill("changes-reveal", "icons/folder-open.svg", t(crate::sys::REVEAL_LABEL), Press::Quiet, false, &theme).on_click(move |_, _, _| crate::sys::reveal_path(&p)))),
                                    )
                                    .child(div().flex_1().min_h_0().child(body)),
                            )
                            .children(self.changes_grip(cx))
                            .into_any_element()
                    }),
            )
            // Going, it fades where it is, off its own clock on the view
            // itself: an animation's box there only while it went gave
            // everything in it a new id as it began to go (`docs/design.md`,
            // A motion keeps no id).
            .map(|d| match c.closing {
                Some(at) => {
                    let left = 1. - (at.elapsed().as_secs_f32() / CHANGES_OUT.as_secs_f32()).min(1.);
                    d.opacity(left).when(left > 0., |d| d.child(crate::workbench::next_frame())).into_any_element()
                }
                None => d.into_any_element(),
            })
    }

    // -- the file shown -------------------------------------------------------

    /// The file the pane draws, and whether it is leaving: the one
    /// showing, or the one closed while the pane slides away with it.
    pub(crate) fn file_drawn(&self) -> Option<(&FileView, bool)> {
        let live = self.file_anim.filter(|(_, at, _)| at.elapsed() < FILE_ANIM);
        match (&self.file_view, &self.file_gone, live) {
            (Some(v), _, _) => Some((v, false)),
            (None, Some(v), Some((false, _, _))) => Some((v, true)),
            _ => None,
        }
    }

    /// A picture the pane shows, read through its pictures
    /// (`file_pictures`), which go when another file is shown.
    fn pane_picture(&self, source: ImageSource) -> ImageSource {
        crate::pictures::through(&self.file_pictures, source, 0)
    }

    /// The file's pane in the row beside the conversation, or none:
    /// between the tree and the conversation, widening in and narrowing
    /// out as the panels at its sides do.
    pub(crate) fn render_file_pane(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page != Page::Session || self.detail.is_none() || self.fold_file {
            return None;
        }
        let live = self.file_anim.filter(|(_, at, _)| at.elapsed() < FILE_ANIM);
        let (v, leaving) = self.file_drawn()?;
        let w = self.file_pane_w();
        let play = live.map(|(opening, at, _)| (opening, at));
        Some(
            div()
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                // A picture a markdown file shows is read through the
                // pane's pictures, and goes with them.
                .child(gpui::image_cache(self.file_pictures.clone()).h_full().child(gpui_base::ElementExt::text_selection_region(div().h_full().child(self.file_pane(v, w, leaving, cx)), crate::workbench::SELECT_FILE)))
                // Off the change's own clock with no id, as `panel_in`.
                .map(|d| match play {
                    Some((opening, at)) => {
                        let t = Workbench::amount_of(opening, crate::workbench::run(at, FILE_ANIM).0);
                        d.w((w * t).round()).opacity(t).child(crate::workbench::next_frame())
                    }
                    None => d,
                })
                .into_any_element(),
        )
    }

    /// The pane: a head naming the file, with what can be done with it,
    /// over the file as the window can show it.
    fn file_pane(&self, v: &FileView, w: Pixels, leaving: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let name = v.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = v.rel.strip_suffix(&name).unwrap_or("").trim_end_matches(['/', '\\']).to_string();
        let (open, open_too, reveal, more) = (v.path.clone(), v.path.clone(), v.path.clone(), v.path.clone());
        let big = self.file_big;
        // A table's grid runs to the pane's edges.
        let grid = (matches!(v.body, FileBody::Table(..)) && !self.file_raw) || matches!(v.body, FileBody::Sheets(_));
        let (pad_x, pad_y) = if grid { (0., 0.) } else { FILE_PAD };
        // A PDF's pages give the list beside them its room.
        let beside = if matches!(v.body, FileBody::Pages(Some(_))) && self.pdf_side.is_some() { PDF_SIDE_W } else { 0. };
        let room = (f32::from(w) - beside - 2. * pad_x - 1.).max(120.);
        if matches!(v.body, FileBody::Pages(_)) && !leaving {
            self.pdf_want.set(room * self.ui_scale);
        }
        let quiet = |words: String| div().text_size(px(12.)).text_color(theme.muted_foreground).child(words);
        let mut wide = false;
        let mut heads: Option<(AnyElement, AnyElement)> = None;
        let markdown = matches!(v.body, FileBody::Markdown(_));
        let pdf = matches!(v.body, FileBody::Pages(Some(_)));
        let body: AnyElement = match &v.body {
            // Code, and markdown as it is written, are the editor's.
            FileBody::Markdown(_) if self.file_raw => div().into_any_element(),
            // Written in as it reads: the whole file one editor
            // (`doc_edit.rs`).
            FileBody::Markdown(_) if !leaving && self.doc_editable() => match self.doc_canvas.as_ref().filter(|c| c.path == v.path) {
                Some(c) => div().w_full().child(c.editor.clone()).into_any_element(),
                None => div().into_any_element(),
            },
            FileBody::Code(..) => div().into_any_element(),
            FileBody::Markdown(text) => {
                let shown = DocShown {
                    quarto: reads_as_quarto(&v.path),
                    find: self.text_find_open.then(|| (self.text_find.query(), self.text_find.case_sensitive(), self.text_find.current())),
                    size: self.cfg.app.text_sizes().preview,
                    face: crate::fonts::chat_family(&self.cfg.app.chat_font, cx),
                    pad: (pad_x, pad_y),
                    look: (theme.mode.is_dark(), theme.primary, theme.background, theme.foreground),
                };
                let kept = self.file_doc.borrow().clone().filter(|d| d.read(cx).path == v.path);
                let doc = kept.unwrap_or_else(|| {
                    let doc = cx.new(|_| FileDoc { path: v.path.clone(), text: String::new(), shown: None, find: self.text_find.clone(), spots: self.file_heads_spots.clone(), kept: Default::default(), states: [None, None], height: Rc::new(std::cell::Cell::new(px(0.))), fade: (u64::MAX, std::time::Instant::now()) });
                    *self.file_doc.borrow_mut() = Some(doc.clone());
                    doc
                });
                let serial = self.file_serial;
                let (changed, height, fading) = doc.update(cx, |d, _| {
                    let mut changed = d.shown.as_ref() != Some(&shown);
                    if changed {
                        d.shown = Some(shown);
                    }
                    if d.text != *text {
                        d.text = text.clone();
                        changed = true;
                    }
                    if d.fade.0 != serial {
                        d.fade = (serial, std::time::Instant::now());
                    }
                    (changed, d.height.get(), d.fading())
                });
                let opening = self.file_anim.is_some_and(|(_, at, _)| at.elapsed() < FILE_ANIM);
                if !changed && !fading && !leaving && !opening {
                    // Nothing in a view drawn from the cache paints, so
                    // its text is kept in the window's selection here.
                    let kept = doc.read(cx).kept.clone();
                    div().w_full().relative().child(AnyView::from(doc).cached(StyleRefinement::default().w_full().h(height))).child(canvas(move |_, window, cx| kept.keep(window, cx), |_, _, _, _| {}).absolute().size_0()).into_any_element()
                } else {
                    doc.into_any_element()
                }
            }
            FileBody::Notebook(text) => div().text_size(px(self.cfg.app.text_sizes().preview)).line_height(relative(1.6)).child(crate::transcript::md_view_find(format!("file-{}", v.rel), text.clone(), self.text_find_open.then(|| self.text_find.clone()), None, crate::fonts::code_px(self.cfg.app.text_sizes().preview), cx)).into_any_element(),
            // The web view stands over the pane's room; nothing of the
            // page is drawn under it.
            FileBody::Html(_) if self.html_web.is_some() => div().into_any_element(),
            // So does a video or a sound, on the pane's whole room.
            FileBody::Media(_) => div().into_any_element(),
            FileBody::Html(text) => {
                if !leaving {
                    self.html_want.set(room);
                }
                match self.html_shot.as_ref().filter(|(key, _)| key.0 == v.path) {
                    // The page as drawn: its strips one under another
                    // with nothing between, and over them a place a
                    // link, which goes where a link out of the app goes.
                    Some((_, shot)) => {
                        let by = room / shot.css_w.max(1.);
                        let strips = shot.strips.iter().map(|(image, rows)| img(self.pane_picture(ImageSource::Image(image.clone()))).w(px(room)).h(px(room * *rows as f32 / shot.px_w.max(1) as f32)).flex_shrink_0());
                        let links = shot.links.iter().enumerate().filter(|(_, (href, _))| ["http://", "https://", "mailto:"].iter().any(|s| href.starts_with(s))).map(|(ix, (href, at))| {
                            let href = href.clone();
                            div().id(("html-link", ix)).absolute().left(px(at[0] * by)).top(px(at[1] * by)).w(px(at[2] * by)).h(px(at[3] * by)).cursor_pointer().on_click(move |_, window, cx| {
                                swallow_click(window, cx);
                                cx.open_url(&href)
                            })
                        });
                        v_flex()
                            .gap(px(10.))
                            .child(v_flex().relative().w(px(room)).bg(gpui::white()).border_1().border_color(theme.border).overflow_hidden().children(strips).children(links))
                            .when(shot.more, |d| d.child(quiet(t("The page goes on past here.").into())))
                            .into_any_element()
                    }
                    // Until it is drawn, its words as the toolkit reads
                    // them.
                    None => div().text_size(px(self.cfg.app.text_sizes().preview)).line_height(relative(1.6)).child(gpui_component::text::TextView::html(SharedString::from(format!("file-html-{}-{}", v.rel, self.file_serial)), text.clone()).selectable(true)).into_any_element(),
                }
            }
            FileBody::Picture(size, drawn) => {
                // A picture gpui does not read is drawn from the PNG made
                // of it, once there is one (`pictures::picture_source`).
                let from = if drawn.is_some() { None } else { self.picture_source(&v.path, cx) };
                let size = &size.or_else(|| from.as_deref().and_then(crate::pictures::dims));
                if drawn.is_none() && from.is_none() {
                    return v_flex().py(px(60.)).items_center().child(quiet(t("Drawing the picture…").into())).into_any_element();
                }
                // At its own size when that fits, never larger.
                let (pw, ph) = match size {
                    Some((iw, ih)) if *iw > 0 && *ih > 0 => {
                        let pw = room.min(*iw as f32);
                        (pw, pw * *ih as f32 / *iw as f32)
                    }
                    _ => (room, room * 0.75),
                };
                // One read while the file was still being written failed,
                // and gpui keeps that for the path: it is read again here
                // (`picture_tick`), and says so meanwhile.
                let failed = self.picture_failed.clone();
                let (shown, ink) = (v.path.clone(), theme.muted_foreground);
                let gave_up = self.picture_read.get(&v.path).is_some_and(|(_, tries)| *tries >= PICTURE_TRIES);
                let fallback = move || {
                    failed.borrow_mut().replace(shown.clone());
                    div().size_full().flex().items_center().justify_center().text_size(px(12.5)).text_color(ink).child(if gave_up { t("This picture could not be read.") } else { t("Reading the picture…") }).into_any_element()
                };
                v_flex().items_center().gap(px(8.)).child(img(self.pane_picture(match (drawn, from) { (Some(picture), _) => picture.clone().into(), (None, Some(from)) => from.into(), (None, None) => v.path.clone().into() })).w(px(pw)).h(px(ph)).object_fit(ObjectFit::Contain).rounded(px(6.)).with_fallback(fallback)).children(size.map(|(iw, ih)| quiet(format!("{iw} × {ih}")))).into_any_element()
            }
            // The document's own pane stands in the body's place.
            FileBody::Word if self.word.is_some() => div().into_any_element(),
            FileBody::Word => v_flex().py(px(60.)).items_center().child(quiet(t("Opening the document…").into())).into_any_element(),
            FileBody::Pages(None) => v_flex().py(px(60.)).items_center().child(quiet(t("Drawing the pages…").into())).into_any_element(),
            FileBody::Reading => div().into_any_element(),
            FileBody::Pages(Some(doc)) => {
                let (sel, hits, on) = (self.pdf_sel, std::rc::Rc::new(self.pdf_hits.clone()), self.pdf_hits.get(self.pdf_hit).copied());
                let showing = self.pdf_find_open;
                let under = self.pdf_under.as_ref().map(|(old, _)| old.clone());
                let (ink_sel, ink_hit, ink_on) = (gpui::rgba(0x2f7cf655), gpui::rgba(0xffd43b66), gpui::rgba(0xff922bb0));
                v_flex()
                    .gap(px(12.))
                    .items_center()
                    .children(doc.pages.iter().enumerate().map(|(ix, page)| {
                        let (doc, places, hits) = (doc.clone(), self.pdf_bounds.clone(), hits.clone());
                        let tall = room * page.px.1 as f32 / page.px.0.max(1) as f32;
                        div()
                            .id(("pdf-page", ix))
                            .relative()
                            .w(px(room))
                            .h(px(tall))
                            .flex_shrink_0()
                            .border_1()
                            .border_color(theme.border)
                            .bg(gpui::white())
                            .cursor(CursorStyle::IBeam)
                            .children(under.as_ref().and_then(|old| old.pages.get(ix)).map(|old| img(self.pane_picture(ImageSource::Image(old.image.clone()))).absolute().top_0().left_0().size_full()))
                            .child(img(self.pane_picture(ImageSource::Image(page.image.clone()))).absolute().top_0().left_0().size_full())
                            // Over the picture: where the page is, kept for
                            // the mouse, and the marks of what is selected
                            // and found, a line at a time.
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        let mut places = places.borrow_mut();
                                        if places.len() <= ix {
                                            places.resize(ix + 1, Bounds::default());
                                        }
                                        places[ix] = bounds;
                                    },
                                    move |bounds, _, window, _| {
                                        let page = &doc.pages[ix];
                                        let scale = f32::from(bounds.size.width) / page.unit.0.max(1.);
                                        let mut mark = |from: usize, to: usize, ink: gpui::Rgba| {
                                            let (from, to) = (from.max(page.glyphs.start), to.min(page.glyphs.end.saturating_sub(1)));
                                            if page.glyphs.is_empty() || from > to {
                                                return;
                                            }
                                            let mut run: Option<(f32, f32, f32, f32)> = None;
                                            let mut flush = |run: &mut Option<(f32, f32, f32, f32)>| {
                                                if let Some((x0, x1, base, em)) = run.take() {
                                                    let at = bounds.origin + point(px(x0 * scale), px((base - em * 0.85) * scale));
                                                    window.paint_quad(fill(Bounds::new(at, size(px((x1 - x0) * scale), px(em * 1.15 * scale))), ink));
                                                }
                                            };
                                            for g in &doc.glyphs[from..=to] {
                                                match &mut run {
                                                    Some((_, x1, base, em)) if g.gap != 2 && (g.base - *base).abs() < *em * 0.5 => {
                                                        *x1 = x1.max(g.x1);
                                                        *em = em.max(g.em);
                                                    }
                                                    _ => {
                                                        flush(&mut run);
                                                        run = Some((g.x0, g.x1, g.base, g.em));
                                                    }
                                                }
                                            }
                                            flush(&mut run);
                                        };
                                        if showing {
                                            for (from, to) in hits.iter() {
                                                mark(*from, *to, if on == Some((*from, *to)) { ink_on } else { ink_hit });
                                            }
                                        }
                                        if let Some((from, to)) = sel {
                                            mark(from, to, ink_sel);
                                        }
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                                    this.pdf_mouse_down(e, window, cx);
                                    swallow_click(window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.pdf_menu(e.position, window, cx);
                                }),
                            )
                    }))
                    .child(quiet(if doc.total > doc.pages.len() { tf("The first {n} of {total} pages. Open the file for the rest.", &[("n", &doc.pages.len()), ("total", &doc.total)]) } else { count(doc.total, "{n} page", "{n} pages") }))
                    .into_any_element()
            }
            FileBody::Table(rows, widths, more) => {
                wide = true;
                heads = Some(self.render_table_heads(v, rows.len(), widths, cx));
                self.render_table(v, rows, widths, *more, cx)
            }
            FileBody::Doc(text) => div().text_size(px(self.cfg.app.text_sizes().preview)).line_height(relative(1.6)).child(crate::transcript::md_view_find(format!("file-{}", v.rel), text.clone(), self.text_find_open.then(|| self.text_find.clone()), None, crate::fonts::code_px(self.cfg.app.text_sizes().preview), cx)).into_any_element(),
            FileBody::Sheets(sheets) => match sheets.get(self.sheet_of(&v.path, sheets.len())) {
                Some((_, rows, widths, more)) if !rows.is_empty() => {
                    wide = true;
                    heads = Some(self.render_table_heads(v, rows.len(), widths, cx));
                    self.render_table(v, rows, widths, *more, cx)
                }
                _ => div().p(px(18.)).child(quiet(t("This sheet is empty.").into())).into_any_element(),
            },
            FileBody::None(why) => v_flex()
                .py(px(60.))
                .gap(px(12.))
                .items_center()
                .text_color(theme.muted_foreground)
                .child(crate::pictures::kind_tile(&name, 56., theme.mode.is_dark()))
                .child(div().text_size(px(13.)).text_center().child(why.clone()))
                .child(choice_pill("file-open-default", "icons/external-link.svg", t("Open with default app"), Press::Quiet, false, &theme).on_click(move |_, _, _| crate::sys::open_path(&open_too)))
                .into_any_element(),
        };
        // Code, and markdown or a table as it is written: the toolkit's
        // editor, with line numbers and the language's colors. It
        // finds (⌘F), selects and copies by itself, and a file the pane
        // holds whole can be changed in it and saved (⌘S, `save_file`).
        // What shows two ways, as it reads and as it is written: markdown
        // and HTML, and a table or an SVG the pane holds whole.
        let table = matches!(v.body, FileBody::Table(..)) && v.source.is_some();
        let two_ways = shows_two_ways(v);
        let code = matches!(v.body, FileBody::Code(..)) || (two_ways && self.file_raw);
        let dirty = !leaving && self.file_dirty(cx);
        let editor = self.file_editor.as_ref().filter(|_| code && !leaving).map(|ed| {
            let (state, readonly) = (&ed.state, ed.saved.is_none());
            let menu = {
                let (this, state) = (cx.entity().downgrade(), state.clone());
                move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                    let (this, state) = (this.clone(), state.clone());
                    // Asked from inside the editor's own update.
                    window.defer(cx, move |window, cx| {
                        // With nothing selected, the word under the
                        // pointer is, as a conversation's is, so the
                        // menu has Copy for it.
                        let selection = state.update(cx, |s, cx| s.select_word_at(at, window, cx));
                        let focus = gpui::Focusable::focus_handle(state.read(cx), cx);
                        let _ = this.update(cx, |this, cx| {
                            // A marked word's corrections and nothing
                            // else, as in the composer.
                            let mut items: Vec<(&'static str, MenuDo)> = this.file_corrections(at, cx);
                            if items.is_empty() {
                                use crate::workbench::EditDo;
                                if selection {
                                    items.push((t("Cut"), MenuDo::Edit(EditDo::Cut, focus.clone())));
                                    items.push((t("Copy"), MenuDo::Edit(EditDo::Copy, focus.clone())));
                                }
                                if cx.read_from_clipboard().is_some() {
                                    items.push((t("Paste"), MenuDo::Edit(EditDo::Paste, focus.clone())));
                                }
                                if !items.is_empty() {
                                    items.push(("", MenuDo::Rule));
                                }
                                items.push((t("Select All"), MenuDo::Edit(EditDo::SelectAll, focus)));
                            }
                            // The text's own, as the composer's are, and no
                            // more: what is asked of the file is on its
                            // row's menu.
                            this.open_menu(at, items, cx);
                        });
                    });
                }
            };
            let editor = gpui_component::input::Editor::new(state).readonly(readonly).appearance(false).bordered(false).h_full().font_family(theme.mono_font_family.clone()).text_size(px(self.cfg.app.text_sizes().editor)).on_secondary_click(menu).into_any_element();
            self.sublime_wrap(editor, cx)
        });
        // The editor's own fades: it keeps its offset itself, and its
        // right edge is the strip its scrollbar and marks stand in.
        let editor_fades = self.file_editor.as_ref().filter(|_| editor.is_some()).map(|ed| {
            let ground = crate::look::file_ground(&theme);
            [true, false].map(|top| {
                let state = ed.state.downgrade();
                crate::look::edge_fade_by(move |cx| state.upgrade().map_or((px(0.), px(0.)), |s| s.read(cx).scroll_room()), ground, top).right(px(EDITOR_RULER))
            })
        });
        let editor_fades = editor_fades.into_iter().flatten();
        let word = self.word.as_ref().filter(|w| matches!(v.body, FileBody::Word) && !leaving && w.read(cx).path == v.path).map(|w| {
            // Its list over the pages keeps the gesture begun on it.
            if let Some(list) = w.read(cx).pick_scroll() {
                self.inner_scroller(&list, crate::workbench::Inner::Over);
            }
            w.clone().into_any_element()
        });
        let cut = match &v.body {
            FileBody::Code(_, _, dropped) if *dropped > 0 => Some(div().flex_shrink_0().px(px(pad_x)).py(px(8.)).border_t_1().border_color(theme.border).child(quiet(tf("Only the first {n} lines are shown. Open the file for the rest.", &[("n", &PREVIEW_LINES)])))),
            _ => None,
        };
        // What the file is drawn again as, so a new one fades in. Markdown
        // as it reads fades by itself (`FileDoc`).
        let body = if markdown && !self.file_raw { div().child(body).into_any_element() } else { div().child(body).with_animation(ElementId::Name(format!("file-body-{}", self.file_serial).into()), Animation::new(FILE_ANIM), |d, t| d.opacity(t)).into_any_element() };
        let tool = |id: &'static str, icon: Icon, tip: &'static str| Button::new(id).ghost().small().icon(icon).tooltip(tip);
        // Two segments in the head, as the files and the outline have
        // in the strip, smaller: for markdown how it shows, for a PDF
        // what stands beside its pages. `on` is the first segment, the
        // second, or neither; `was` what it was before the last press.
        let pair = |key: &'static str, on: Option<bool>, was: Option<bool>, serial: u64, first: (&'static str, String), second: (&'static str, String), press: fn(&mut Self, bool, &mut Context<Self>), cx: &mut Context<Self>| {
            let dark = theme.mode.is_dark();
            let (seg_w, seg_h, pad, gap) = (26., 20., 2., 2.);
            let x_of = |first: bool| pad + if first { 0. } else { seg_w + gap };
            let (from, to) = if serial == 0 { (on, on) } else { (was, on) };
            let plate = (from.is_some() || to.is_some()).then(|| {
                let (a, b) = (x_of(from.or(to).unwrap_or(true)), x_of(to.or(from).unwrap_or(true)));
                let (o_a, o_b) = (if from.is_some() { 1. } else { 0. }, if to.is_some() { 1. } else { 0. });
                div().absolute().top(px(pad)).w(px(seg_w)).h(px(seg_h)).rounded(px(6.)).bg(if dark { theme.secondary_active } else { theme.popover }).shadow_sm().with_animation(
                    ElementId::Name(format!("{key}-plate-{serial}").into()),
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                    move |d, t| d.left(px(a + (b - a) * t)).opacity(o_a + (o_b - o_a) * t),
                )
            });
            let mut row = h_flex().relative().flex_shrink_0().p(px(pad)).gap(px(gap)).rounded(px(8.)).bg(if dark { theme.tab_bar_segmented } else { theme.muted }).children(plate);
            for (which, (icon, tip)) in [(true, first), (false, second)] {
                let tip: SharedString = tip.into();
                row = row.child(
                    h_flex()
                        .id(SharedString::from(format!("{key}-{which}")))
                        .w(px(seg_w))
                        .h(px(seg_h))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(if on == Some(which) { theme.foreground } else { theme.muted_foreground })
                        .hover(|s| s.text_color(theme.foreground))
                        .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
                        .on_click(cx.listener(move |this, _, _, cx| press(this, which, cx)))
                        .child(Icon::default().path(icon).with_size(px(13.))),
                );
            }
            row
        };
        let modes = if leaving {
            None
        } else if two_ways {
            Some(pair("file-mode", Some(!self.file_raw), Some(self.file_raw), self.file_mode_serial, (if table { "icons/file-table.svg" } else { "icons/eye.svg" }, crate::shortcuts::keyed(if table { t("Table (⌘⇧V)") } else if self.doc_writable() { t("Rendered Editor (⌘⇧V)") } else { t("Rendered (⌘⇧V)") }, "raw")), ("icons/file-code.svg", crate::shortcuts::keyed(t("Raw Editor (⌘⇧V)"), "raw")), |this, first, cx| this.set_file_raw(!first, cx), cx))
        } else if pdf {
            let (was, serial) = self.pdf_side_anim.map(|(was, _, n)| (was, n)).unwrap_or((self.pdf_side, 0));
            Some(pair("pdf-side", self.pdf_side, was, serial, ("icons/gallery-vertical-end.svg", t("Pages").into()), ("icons/list-bullets.svg", t("Contents").into()), |this, first, cx| this.pdf_side_toggle(first, cx), cx))
        } else {
            None
        };
        // Whether the head's row is the narrow one: what its parts take
        // without the name (its padding, the file's icon, Save, the two
        // segments, four buttons of 24, the gaps of 7 between) leaves the
        // name less than `HEAD_NAME_ROOM`.
        let gap = 7.;
        let parts = |save: f32, buttons: f32| 12. + 6. + 15. + gap + if dirty { save + gap } else { 0. } + if modes.is_some() { 58. + gap } else { 0. } + buttons * (24. + gap);
        let compact = !leaving && f32::from(w) < parts(68., 4.) + HEAD_NAME_ROOM;
        // The size (a PDF's page) is said where it and the whole name fit
        // in the room the words share, and left out, never cut, where
        // they do not: the name comes first. Their widths are their
        // letters' at the head's sizes, a little over.
        let words_room = f32::from(w) - if compact { parts(24., 3.) } else { parts(68., 4.) };
        let size_text = match &v.body {
            FileBody::Pages(Some(doc)) => tf("page {n} of {total}", &[("n", &(self.pdf_page_now() + 1)), ("total", &doc.total)]),
            _ => human_size(v.size),
        };
        let size_said = words_room >= name.chars().count() as f32 * 7.4 + gap + size_text.chars().count() as f32 * 6.4;
        // Beside a PDF's pages: the pages small, or the file's table of
        // contents. A click goes to the page; the one in view is marked.
        let side_live = self.pdf_side_anim.filter(|(_, at, _)| at.elapsed() < FILE_ANIM);
        let side_what = self.pdf_side.or(side_live.and_then(|(was, _, _)| was));
        let side = match (&v.body, side_what) {
            (FileBody::Pages(Some(doc)), Some(pages)) if !leaving => {
                let now = self.pdf_page_now();
                let list: AnyElement = if pages {
                    v_flex()
                        .gap(px(10.))
                        .items_center()
                        .children(doc.pages.iter().enumerate().map(|(ix, page)| {
                            let w = PDF_SIDE_W - 36.;
                            v_flex()
                                .id(("pdf-thumb", ix))
                                .p(px(5.))
                                .gap(px(3.))
                                .items_center()
                                .rounded(px(8.))
                                .cursor_pointer()
                                .when(ix == now, |d| d.bg(theme.primary.opacity(0.16)))
                                .when(ix != now, |d| d.hover(|s| s.bg(theme.muted)))
                                .on_click(cx.listener(move |this, _, _, cx| this.pdf_go_page(ix, cx)))
                                .child(img(self.pane_picture(ImageSource::Image(page.thumb.clone()))).w(px(w)).h(px(w * page.px.1 as f32 / page.px.0.max(1) as f32)).rounded(px(3.)).border_1().border_color(theme.border).bg(gpui::white()))
                                .child(div().text_size(px(10.5)).text_color(if ix == now { theme.foreground } else { theme.muted_foreground }).child((ix + 1).to_string()))
                        }))
                        .into_any_element()
                } else if doc.contents.is_empty() {
                    div().px(px(10.)).py(px(14.)).text_size(px(11.5)).text_color(theme.muted_foreground).child(t("This file has no table of contents.")).into_any_element()
                } else {
                    // The heading the page in view is under: the last one at or before it.
                    let here = doc.contents.iter().rposition(|(_, page, _)| page.is_some_and(|p| p <= now));
                    v_flex()
                        .gap(px(1.))
                        .children(doc.contents.iter().enumerate().map(|(ix, (title, page, depth))| {
                            let page = *page;
                            div()
                                .id(("pdf-heading", ix))
                                .w_full()
                                .pl(px(8. + 9. * *depth as f32))
                                .pr(px(6.))
                                .py(px(4.))
                                .text_size(px(11.5))
                                .line_height(px(15.))
                                .text_color(if Some(ix) == here { theme.foreground } else { theme.muted_foreground })
                                .relative()
                                .group("pdf-heading")
                                .child(crate::look::row_plate(6., (false, false)).when(Some(ix) == here, |d| d.bg(theme.primary.opacity(0.16))).when(page.is_some() && Some(ix) != here, |d| d.group_hover("pdf-heading", |s| s.bg(theme.muted))))
                                .when(Some(ix) == here, |d| d.font_weight(FontWeight::MEDIUM))
                                .when(page.is_some(), |d| d.cursor_pointer().hover(|s| s.text_color(theme.foreground)))
                                .when_some(page, |d, page| d.on_click(cx.listener(move |this, _, _, cx| this.pdf_go_page(page, cx))))
                                .child(title.clone())
                        }))
                        .into_any_element()
                };
                // (widens or narrows, comes or goes)
                let play = side_live.map(|(was, at, _)| (was.is_none(), self.pdf_side.is_some(), at));
                self.inner_scroller(&self.pdf_side_scroll, crate::workbench::Inner::Held);
                Some(
                    div()
                        .h_full()
                        .flex_shrink_0()
                        .overflow_hidden()
                        .child(div().relative().h_full().child(div().id("pdf-side").w(px(PDF_SIDE_W)).h_full().border_r_1().border_color(theme.border).bg(theme.muted.opacity(0.25)).overflow_y_scroll().track_scroll(&self.pdf_side_scroll).px(px(6.)).py(px(8.)).child(list)).vertical_scrollbar(&self.pdf_side_scroll))
                        // Off the change's own clock with no id, as `panel_in`.
                        .map(|d| match play {
                            Some((wide, comes, at)) if wide || !comes => {
                                let t = Workbench::amount_of(comes, crate::workbench::run(at, FILE_ANIM).0);
                                d.w(px((PDF_SIDE_W * t).round())).opacity(t).child(crate::workbench::next_frame())
                            }
                            _ => d,
                        }),
                )
            }
            _ => None,
        };
        // The file's own find, under the head while it is asked for: a
        // PDF's, or a file's as it reads. A card as the code editor's
        // find is, without its replace, opening and closing in motion with
        // its room around it inside what is cut (`FIND_CARD_H`).
        let text_find = self.text_find_open && self.text_find_here();
        let find_open = !leaving && ((pdf && self.pdf_find_open) || text_find);
        let moving = self.presence("file-find", find_open, cx);
        let find = (find_open || moving.is_some()).then(|| {
            let focus = self.pdf_find_input.read(cx).focus_handle(cx);
            let value = self.pdf_find_input.read(cx).value().to_string();
            let (n, at) = if text_find { (self.text_find.count(), self.text_find.current()) } else { (self.pdf_hits.len(), self.pdf_hit) };
            let count = if value.trim().is_empty() { String::new() } else if n == 0 { t("no matches").into() } else { tf("{n} of {total}", &[("n", &(at + 1)), ("total", &n)]) };
            let hover = theme.foreground.opacity(0.07);
            let tool = |id: &'static str, icon: Icon, tip: &'static str, able: bool| {
                div()
                    .id(id)
                    .size(px(22.))
                    .flex_shrink_0()
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(able, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                    .managed_tooltip(move |window, cx| crate::workbench::tip(tip, window, cx))
                    .child(icon.with_size(px(14.)).text_color(if able { theme.muted_foreground } else { theme.muted_foreground.opacity(0.45) }))
            };
            let dark = theme.mode.is_dark();
            let card = h_flex()
                .id("file-find")
                .key_context(crate::workbench::FIND_CONTEXT)
                .flex_shrink_0()
                .h(px(40.))
                .px(px(6.))
                .gap(px(4.))
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_sm()
                .child(
                    div()
                        .id("file-find-field")
                        .track_focus(&focus)
                        .flex_1()
                        .min_w(px(64.))
                        .h(px(28.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .border_1()
                        .map(|d| if dark { d.bg(theme.muted).border_color(theme.transparent) } else { d.bg(theme.background).border_color(theme.input) })
                        .text_size(px(12.5))
                        .child(gpui_component::input::Input::new(&self.pdf_find_input).appearance(false).bordered(false).on_secondary_click(self.input_menu(&self.pdf_find_input, false, cx))),
                )
                .when(!count.is_empty(), |d| d.child(div().flex_shrink_0().px(px(2.)).text_size(px(11.5)).text_color(if n == 0 { theme.danger } else { theme.muted_foreground }).child(count)))
                .child(tool("file-find-prev", Icon::new(IconName::ChevronUp), t("Previous (⇧↩)"), n > 0).on_click(cx.listener(move |this, _, _, cx| if text_find { this.text_find_step(-1, cx) } else { this.pdf_find_step(-1, cx) })))
                .child(tool("file-find-next", Icon::new(IconName::ChevronDown), t("Next (↩)"), n > 0).on_click(cx.listener(move |this, _, _, cx| if text_find { this.text_find_step(1, cx) } else { this.pdf_find_step(1, cx) })))
                .child(tool("file-find-close", Icon::new(IconName::Close), t("Close (esc)"), true).on_click(cx.listener(move |this, _, window, cx| if text_find { this.text_find_close(window, cx) } else { this.pdf_find_close(window, cx) })));
            let shell = div().w_full().flex_shrink_0().overflow_hidden().child(div().w_full().flex_shrink_0().px(px(8.)).pt(px(6.)).pb(px(4.)).child(card));
            // Off the presence's clock on a box with no id, so its field and
            // buttons keep their ids as it comes to rest (`docs/design.md`,
            // A motion keeps no id).
            match moving {
                Some((coming, _)) => {
                    let k = Workbench::amount_of(coming, self.progress("file-find"));
                    shell.max_h(px(FIND_CARD_H * k)).opacity(k).child(crate::workbench::next_frame()).into_any_element()
                }
                None => shell.into_any_element(),
            }
        });
        // A workbook's sheets, by name, in a row over the grid: the one
        // showing on a plate, as a segment is.
        let sheets = match &v.body {
            FileBody::Sheets(all) if all.len() > 1 && !leaving => {
                let now = self.sheet_of(&v.path, all.len());
                Some(
                    h_flex()
                        .id("file-sheets")
                        .h(px(32.))
                        .flex_shrink_0()
                        .px(px(8.))
                        .gap(px(2.))
                        .items_center()
                        .border_b_1()
                        .border_color(theme.border)
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .children(all.iter().enumerate().map(|(ix, (name, ..))| {
                            let path = v.path.clone();
                            div()
                                .id(("file-sheet", ix))
                                .h(px(22.))
                                .px(px(9.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .when(ix == now, |d| d.bg(theme.muted).font_weight(FontWeight::MEDIUM).text_color(theme.foreground))
                                .when(ix != now, |d| d.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    swallow_click(window, cx);
                                    this.sheet_at = Some((path.clone(), ix));
                                    this.table_at = None;
                                    this.file_serial += 1;
                                    this.file_view_scroll.set_offset(point(px(0.), px(0.)));
                                    cx.notify();
                                }))
                                .child(name.clone())
                        }))
                        .with_animation(ElementId::Name(format!("file-sheets-{}", v.path.display()).into()), Animation::new(FILE_ANIM), |d, t| d.opacity(t)),
                )
            }
            _ => None,
        };
        let scroller = v_flex().id("file-body").flex_1().min_h_0().px(px(pad_x)).py(px(pad_y)).track_scroll(&self.file_view_scroll).when(!pdf && !leaving, |d| {
            // A PDF's pages and a table's cells have menus of their own.
            d.on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.file_body_menu(e.position, window, cx)))
                // A press under the file's last line puts the caret at its
                // end (`doc_edit.rs`).
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.doc_pane_pressed(e.position, window, cx)))
        });
        v_flex()
            .id("file-pane")
            .w(w)
            .h_full()
            .flex_shrink_0()
            .bg(crate::look::file_ground(&theme))
            // Its edge by the conversation's.
            .map(|d| if self.files_right() { d.border_l_1() } else { d.border_r_1() })
            .border_color(theme.border)
            .when(!leaving, |d| d.track_focus(&self.file_focus))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                this.pdf_key(e, cx);
                this.table_key(e, window, cx);
                // ⌘A with the keyboard in the pane: the whole file as it
                // reads, selected to write over (`doc_edit.rs`).
                if e.keystroke.key == "a" && e.keystroke.modifiers.secondary() && !e.keystroke.modifiers.shift && this.file_focus.is_focused(window) && this.doc_select_all(window, cx) {
                    cx.stop_propagation();
                }
            }))

            // A table's heads stay put: they are drawn where the scroll is.
            .when(grid, |d| d.on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify())))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.pdf_mouse_move(e, cx)))
            // A drag over a table's cells ends where the button is let go.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.table_drag = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.table_drag = false))
            // The page in view is said in the head and marked in the list.
            .when(pdf, |d| d.on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify())))
            .on_click(|_, window, cx| swallow_click(window, cx))
            // ⌥⌘F in a file written in as it reads: its find with the
            // replace row, as in the raw editor (`doc_edit.rs`).
            .on_action(cx.listener(|this, _: &gpui_component::input::Replace, window, cx| {
                if !this.doc_find_open(true, window, cx) {
                    cx.propagate();
                }
            }))
            .child(
                h_flex()
                    .h(HEAD_H)
                    .flex_shrink_0()
                    .pl(px(12.))
                    .pr(px(6.))
                    .gap(px(7.))
                    .items_center()
                    .bg(theme.muted.opacity(0.3))
                    .border_t_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(img(crate::file_icons::path(&name, false, false, theme.mode.is_dark())).size(px(15.)).flex_shrink_0())
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(7.))
                            .items_baseline()
                            // The name before the folder, which takes what
                            // is left; with no folder to say, all of it.
                            .child(div().flex_shrink_0().when(!folder.is_empty(), |d| d.max_w(relative(0.6))).max_w_full().truncate().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(name.clone()))

                            .child(div().min_w_0().truncate().font_family(theme.mono_font_family.clone()).text_size(px(10.5)).text_color(theme.muted_foreground).child(folder))
                            // The size is the file's on disk: not said of one
                            // with changes not saved, where Save stands instead.
                            .when(!dirty && size_said, |d| d.child(div().flex_shrink_0().text_size(px(10.5)).text_color(theme.muted_foreground).child(size_text))),
                    )
                    .when(dirty, |d| {
                        let save = |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                            swallow_click(window, cx);
                            this.save_file(window, cx)
                        };
                        let button = if compact {
                            Button::new("file-save").ghost().small().icon(Icon::default().path("icons/device-floppy.svg")).on_click(cx.listener(save)).into_any_element()
                        } else {
                            crate::branches::small_pill("file-save", "icons/device-floppy.svg", t("Save"), Press::Quiet, false, &theme).on_click(cx.listener(save)).into_any_element()
                        };
                        d.child(
                            div().id("file-save-tip").flex_shrink_0().managed_tooltip(|window, cx| crate::workbench::tip(t("Save (⌘S)"), window, cx)).child(button)
                            .with_animation(if compact { "file-save-in-compact" } else { "file-save-in" }, Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t)),
                        )
                    })
                    .children(modes)
                    .when(!leaving, |d| {
                        // In a narrow pane Open and Reveal are one More
                        // button's list, the two the file's row in the
                        // tree has; they fade in as they change places.
                        let ways = if compact {
                            let path = more.clone();
                            h_flex().child(tool("file-more", Icon::new(IconName::Ellipsis), t("More")).on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                swallow_click(window, cx);
                                this.open_menu(e.position(), vec![(t("Open"), MenuDo::File(FileDo::Open, path.clone())), (t(crate::sys::REVEAL_LABEL), MenuDo::File(FileDo::Reveal, path.clone()))], cx);
                            })))
                        } else {
                            h_flex()
                                .gap(px(7.))
                                .child(tool("file-open", Icon::default().path("icons/external-link.svg"), t("Open with default app")).on_click(move |_, _, _| crate::sys::open_path(&open)))
                                .child(tool("file-reveal", Icon::default().path("icons/folder-open.svg"), t(crate::sys::REVEAL_LABEL)).on_click(move |_, _, _| crate::sys::reveal_path(&reveal)))
                        };
                        d.child(ways.flex_shrink_0().with_animation(if compact { "file-ways-compact" } else { "file-ways" }, Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
                        .child(tool("file-enlarge", Icon::default().path(if big { "icons/minimize.svg" } else { "icons/maximize.svg" }), if big { t("Restore") } else { t("Enlarge") }).on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.file_enlarge(window, cx)
                        })))
                        // The close button, as an editor's tab has it: with
                        // changes not saved it is an orange dot, and the
                        // cross again under the pointer.
                        .child({
                            let hover_bg = theme.secondary_hover;
                            div()
                                .id("file-close")
                                .group("file-close")
                                .relative()
                                .size(px(24.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .managed_tooltip(move |window, cx| crate::workbench::tip(if dirty { t("Close (⌘W), not saved") } else { t("Close (⌘W)") }, window, cx))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    swallow_click(window, cx);
                                    this.close_file_view(cx)
                                }))
                                .child(div().flex().items_center().justify_center().when(dirty, |d| d.opacity(0.).group_hover("file-close", |s| s.opacity(1.))).child(Icon::new(IconName::Close).with_size(px(14.))))
                                .when(dirty, |d| {
                                    d.child(div().absolute().inset_0().flex().items_center().justify_center().group_hover("file-close", |s| s.opacity(0.)).child(
                                        div().size(px(8.)).rounded_full().bg(unsaved_dot()).with_animation("file-dirty-in", Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t)),
                                    ))
                                })
                        })
                    }),
            )
            .children(find)
            .children(self.doc_find_card(&v.path, leaving, cx))
            .children(sheets)
            .child(
                h_flex().flex_1().min_h_0().items_stretch().children(side).child(
                    v_flex()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        // The web view is put over this room as the room
                        // is laid out, so it moves in the frame the pane
                        // does.
                        .when_some(self.html_web.as_ref().filter(|_| !leaving && ((matches!(v.body, FileBody::Html(_)) && !self.file_raw) || matches!(v.body, FileBody::Media(_)))).map(|web| (web.placer(), web.still())), |d, (place, still)| {
                            d.child(canvas(move |bounds, _, _| place(bounds), |_, _, _, _| {}).absolute().inset_0())
                                // The page's picture, under it until it goes.
                                .when_some(still, |d, (still, at)| d.child(img(still).absolute().left(at.origin.x).top(at.origin.y).w(at.size.width).h(at.size.height).object_fit(gpui::ObjectFit::Fill)))
                        })
                        .map(|d| match (word, editor) {
                            // The document's pane scrolls itself too.
                            (Some(word), _) => d.child(div().flex_1().min_h_0().child(word)),
                            // The editor scrolls itself; the wrapper only
                            // says where the pane's body is.
                            // Its lines fade at an edge with more past
                            // it, by its own offset, up to the strip its
                            // scrollbar and marks stand in.
                            (None, Some(editor)) => d.child(div().id("file-body").flex_1().min_h_0().track_scroll(&self.file_view_scroll).pt(px(6.)).font_family(theme.mono_font_family.clone()).text_size(px(12.5)).child(div().relative().size_full().child(editor).children(editor_fades))).children(cut),
                            // What is wider than the pane keeps its own
                            // width: stretched across the scroller, as a
                            // column's child is, it was as wide as the
                            // pane to the scroller and never scrolled
                            // sideways.
                            (None, None) => match heads {
                                // A grid: the letters over the cells'
                                // scroller and the numbers at its left,
                                // outside it (`render_table_heads`).
                                // The cells stand off by what a pull
                                // past an edge has left (`grid_band`),
                                // as the heads do, and a step of the
                                // wheel past an edge pulls (`grid_push`).
                                Some((top, side)) => {
                                    let band = self.grid_band();
                                    let moving = band != (0., 0.) && self.grid_wake(cx);
                                    let cells = div().relative().left(px(band.0)).top(px(band.1)).child(body).when(moving, |d| d.child(crate::workbench::next_frame()));
                                    let scroller = scroller.items_start().overflow_scroll().on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                                        this.grid_push(e.delta.pixel_delta(px(20.)), e.touch_phase);
                                        cx.notify();
                                    }));
                                    d.child(top).child(h_flex().flex_1().min_h_0().items_stretch().child(side).child(v_flex().relative().flex_1().min_w_0().min_h_0().child(scroller.child(cells)).vertical_scrollbar(&self.file_view_scroll)))
                                }
                                // What is cut says so: the file fades into
                                // the pane at an edge with more past it.
                                None => d
                                    .child(if wide { scroller.items_start().overflow_scroll().child(body) } else { scroller.overflow_y_scroll().child(body) })
                                    .child(crate::look::edge_fade(&self.file_view_scroll, crate::look::file_ground(&theme), true))
                                    .child(crate::look::edge_fade(&self.file_view_scroll, crate::look::file_ground(&theme), false))
                                    .vertical_scrollbar(&self.file_view_scroll),
                            },
                        }),
                ),
            )
            .into_any_element()
    }

    // -- the outline ----------------------------------------------------------

    /// An entry was chosen, by a click: it is the one
    /// marked, and the conversation moves to its round, which ends at
    /// the top of the view. The move is drawn (`glide`), a step each
    /// tick until it is there; choosing another entry meanwhile takes
    /// the move over, and a wheel in the conversation ends it.
    pub(crate) fn outline_go(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.outline_pick = Some(ix);
        self.outline_pick_end = None;
        self.outline_glide += 1;
        let turn = self.outline_glide;
        cx.notify();
        let Some(list) = self.detail.as_ref().map(|d| d.list.clone()) else { return };
        // At the end and following it, the last round is already where
        // it can be.
        if list.is_following_tail() && ix + 1 >= list.item_count() {
            self.outline_gliding = false;
            return;
        }
        self.outline_gliding = true;
        cx.spawn(async move |this, cx| {
            let mut glide = Glide::default();
            let (began, mut last) = (std::time::Instant::now(), std::time::Instant::now());
            loop {
                cx.background_executor().timer(GLIDE_TICK).await;
                let over = this
                    .update(cx, |this, cx| {
                        if this.outline_glide != turn {
                            return true;
                        }
                        let now = std::time::Instant::now();
                        let done = glide.step(&list, ix, (now - last).as_secs_f32()) || began.elapsed() > GLIDE_MOST;
                        last = now;
                        if done {
                            // Ended on the list's end, the round is as near
                            // the top as it gets, and the list says its top
                            // is past the last round: the entry is kept on
                            // that word, and the list is left to follow.
                            if list.logical_scroll_top().item_ix >= list.item_count() {
                                this.outline_pick_end = Some(list.item_count());
                            } else if !list.is_following_tail() {
                                list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
                            }
                            this.outline_gliding = false;
                        }
                        cx.notify();
                        done
                    })
                    .unwrap_or(true);
                if over {
                    break;
                }
            }
        })
        .detach();
    }

    /// Ask a small model for a label on each of those entries (what was
    /// asked, the reply), off the main thread. What comes back is
    /// kept for good; what does not is left as the message's own words
    /// until the next launch.
    fn ask_labels(&mut self, asked: Vec<(String, (String, String))>, cx: &mut Context<Self>) {
        for (key, _) in &asked {
            self.outline_asking.insert(key.clone());
        }
        let cfg = self.hub.explainer.cfg();
        // The labels are the session's own agent's to write.
        let Some(agent) = self.detail.as_ref().map(|d| d.session.agent) else { return };
        cx.spawn(async move |this, cx| {
            let prompts: Vec<(String, String)> = asked.iter().map(|(_, p)| p.clone()).collect();
            let lines = cx.background_executor().spawn(async move { outline::summarize(&cfg, agent, &prompts) }).await;
            let saved = this
                .update(cx, |this, cx| {
                    for ((key, _), line) in asked.into_iter().zip(lines) {
                        this.outline_asking.remove(&key);
                        match line {
                            Some(line) => {
                                this.outline_fresh.insert(key.clone(), std::time::Instant::now());
                                this.outline_labels.insert(key, line.into());
                            }
                            None => {
                                this.outline_failed.insert(key);
                            }
                        }
                    }
                    cx.notify();
                    this.outline_labels.clone()
                })
                .ok();
            if let Some(mut labels) = saved {
                cx.background_executor().spawn(async move { outline::save_labels(&mut labels) }).await;
            }
        })
        .detach();
    }

    /// Whether the conversation showing has a turn running, or waiting
    /// on the person: its last round is still being written.
    fn outline_running(&self) -> bool {
        let Some(d) = self.detail.as_ref() else { return false };
        self.selected_ref().filter(|r| r.session_id == d.session.id).is_some_and(|r| matches!(self.card_for(r).column, Column::Working | Column::Planning | Column::NeedsYou))
    }

    /// How many of the entries are rounds that are over: not one still
    /// queued, nor the one a running turn is writing.
    fn outline_done(&self, entries: &[outline::Entry]) -> usize {
        let taken = entries.iter().position(|e| e.kind == Kind::Queued).unwrap_or(entries.len());
        if self.outline_running() { taken.saturating_sub(1) } else { taken }
    }

    /// Ask the session's own agent's small model for its overview, built
    /// on the one kept, from the rounds that are over: each what was
    /// asked and what came of it, by its label where it has one. Off the
    /// main thread; what comes opens into the outline.
    pub(crate) fn overview_go(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.detail.as_mut() else { return };
        let entries = d.outline.get_or_insert_with(|| Rc::new(outline::of(&d.session))).clone();
        let (key, agent) = (d.key.clone(), d.session.agent);
        let done = self.outline_done(&entries);
        if self.overview_asking.contains(&key) || self.overviews.get(&key).is_some_and(|o| o.covered >= done) {
            return;
        }
        let lines: Vec<(usize, String)> = entries[..done].iter().map(|e| (e.round, outline::overview_line(e, self.outline_labels.get(&e.key).and_then(|v| v.as_str())))).collect();
        let prev = self.overviews.get(&key).cloned();
        let cfg = self.hub.explainer.cfg();
        let h = outline_hash(&key);
        // The bars that breathe while it is made open where there was
        // nothing to update.
        if prev.is_none() {
            self.fold_arrive((OVERVIEW_FOLD, h, 0), cx);
            self.fold_arrive((OVERVIEW_FOLD, h, 5), cx);
        }
        self.overview_asking.insert(key.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { outline::overview(&cfg, agent, prev, &lines) }).await;
            let kept = this
                .update(cx, |this, cx| {
                    this.overview_asking.remove(&key);
                    cx.notify();
                    match made {
                        Some(mut o) => {
                            // Shown or put away as it is now, whatever it
                            // was when it was asked for.
                            o.hidden = this.overviews.get(&key).is_some_and(|k| k.hidden);
                            // The summary and each new section open as they come.
                            this.fold_arrive((OVERVIEW_FOLD, h, 1), cx);
                            for (round, _) in &o.sections {
                                this.fold_arrive((SECTION_FOLD, h, *round), cx);
                            }
                            this.overviews.insert(key, o);
                            Some(this.overviews.clone())
                        }
                        None => {
                            this.notice = Some(Notice::error(t("Could not summarize this session.").to_string()));
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            if let Some(all) = kept {
                cx.background_executor().spawn(async move { outline::save_overviews(&all) }).await;
            }
        })
        .detach();
    }

    /// A right click on the summary: Copy for the words selected, as in
    /// the conversation (the press has selected the word under it by
    /// the time it is asked), and Select All.
    fn summary_menu(&mut self, at: Point<Pixels>, state: Entity<gpui_component::text::TextViewState>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            let text = gpui_base::TextSelection::selected_text(window, cx);
            let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
            if !text.trim().is_empty() {
                items.push((crate::i18n::phrase("Copy"), MenuDo::Copy(text)));
            }
            items.push((crate::i18n::phrase("Select All"), MenuDo::SelectText(state)));
            this.update(cx, |this, cx| this.open_menu(at, items, cx));
        });
    }

    /// The overview put away, or brought back as it was: no call.
    fn overview_hide(&mut self, hidden: bool, cx: &mut Context<Self>) {
        let Some(key) = self.detail.as_ref().map(|d| d.key.clone()) else { return };
        let Some(o) = self.overviews.get_mut(&key) else { return };
        o.hidden = hidden;
        let all = self.overviews.clone();
        cx.background_executor().spawn(async move { outline::save_overviews(&all) }).detach();
        cx.notify();
    }

    /// Under the outline, over a hairline, the session's overview: its
    /// summary in bullets, selectable as the conversation's words are,
    /// over one row of buttons centered in the drawer, which stands in
    /// one place whatever it holds: Summarize session; then Hide, and
    /// Update once rounds have come since; put away, Show summary. Bars
    /// breathe in the summary's place while the first is made. The
    /// summary and the bars come and go as folds, the outline over them
    /// giving way.
    fn render_overview(&mut self, key: &str, done: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let h = outline_hash(key);
        let kept = self.overviews.get(key).cloned();
        let asking = self.overview_asking.contains(key);
        let shown = kept.as_ref().is_some_and(|o| !o.hidden);
        let stale = kept.as_ref().is_some_and(|o| o.covered < done);
        // Asked of the clock only where something breathes, or the window
        // would be drawn at the clock's rate while the outline is open.
        let breathe = || crate::ambient::pulse(0.35, 1.0, crate::ambient::phase(Duration::from_millis(1100)));
        // The summary's card: a shade lighter than the drawer, as a card
        // inside a card is on the website.
        let ground = if theme.mode.is_dark() { theme.sidebar.blend(theme.foreground.opacity(0.05)) } else { theme.sidebar.blend(theme.background.opacity(0.6)) };
        let mut parts: Vec<AnyElement> = Vec::new();
        if let Some(f) = self.fold_state((OVERVIEW_FOLD, h, 0), kept.is_none() && asking, cx) {
            let bar = |w: f32| div().h(px(8.)).w(relative(w)).rounded_full().bg(theme.muted_foreground.opacity(0.22));
            let bars = v_flex().py(px(12.)).gap(px(7.)).child(bar(0.94)).child(bar(0.88)).child(bar(0.52)).opacity(breathe());
            parts.push(self.fold_wrap(f, 0., bars.into_any_element(), cx));
        }
        if let Some(f) = self.fold_state((OVERVIEW_FOLD, h, 1), shown, cx) {
            let bullets = kept.as_ref().map(|o| outline::summary_bullets(&o.summary)).unwrap_or_default();
            let md: String = bullets.iter().map(|b| format!("- {}\n", b.replace('\n', " "))).collect();
            // A long summary scrolls in a third of the window or so, and
            // fades into the ground at an edge with more past it, the
            // fade growing as the scroll leaves that edge.
            let (scroll, _) = self.kept_scroll(format!("overview-scroll-{h}").into(), crate::workbench::Inner::Held);
            let state = self.overview_text.entry((key.to_string(), theme.mode.is_dark())).or_insert_with(|| cx.new(|cx| gpui_component::text::TextViewState::markdown("", cx))).clone();
            let (off, most) = (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y));
            let fade = |top: bool, k: f32| {
                let (from, to) = if top { (ground, ground.opacity(0.)) } else { (ground.opacity(0.), ground) };
                div().absolute().left_0().right_0().h(px(SUMMARY_FADE)).map(|d| if top { d.top_0() } else { d.bottom_0() }).opacity(k).bg(linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
            };
            let words = div()
                .relative()
                .my(px(8.))
                .text_size(px(12.5))
                .text_color(theme.foreground)
                .when(asking, |d| d.opacity(breathe()))
                .child(
                    div()
                        .id(SharedString::from(format!("overview-words-{h}")))
                        .max_h(px(summary_most(self.outline_drawer_h)))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(crate::transcript::md_view_state(state.clone(), md, cx)),
                )
                // Copy what is selected, or select it all.
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.summary_menu(e.position, state.clone(), window, cx);
                }))
                .child(fade(true, (off / SUMMARY_FADE).clamp(0., 1.)))
                .child(fade(false, ((most - off) / SUMMARY_FADE).clamp(0., 1.)))
                .vertical_scrollbar(&scroll);
            parts.push(self.fold_wrap(f, 0., words.into_any_element(), cx));
        }
        let pill = |id: &'static str, icon: &'static str, words: &'static str, off: bool| crate::branches::small_pill(id, icon, t(words), Press::Quiet, off, &theme);
        // One button in the middle: Hide, Show summary or Summarize
        // session. Update, a round button with its icon alone, stands
        // at the row's right end while rounds have come since.
        let (state, button) = if shown {
            let hide = pill("outline-summary-hide", "icons/eye-off.svg", crate::i18n::phrase("Hide"), false).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.overview_hide(true, cx);
            }));
            ("shown", hide)
        } else if kept.is_some() {
            let show = pill("outline-summary-show", "icons/eye.svg", crate::i18n::phrase("Show summary"), false).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.overview_hide(false, cx);
            }));
            ("hidden", show)
        } else {
            let ask = pill("outline-summarize", "icons/sparkles.svg", crate::i18n::phrase("Summarize session"), asking || done == 0).when(!asking && done > 0, |d| {
                d.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    swallow_click(window, cx);
                    this.overview_go(cx);
                }))
            });
            ("none", ask)
        };
        // Out of date, shown or put away, while a summary is kept.
        let due = kept.is_some() && (stale || asking);
        let moving = self.presence(&format!("overview-update-{h}"), due, cx);
        let update = (due || moving.is_some()).then(|| {
            // The pills' edge and hover, round, the icon alone in its middle.
            let ink = theme.foreground;
            let update = div()
                .id("outline-overview-update")
                .size(px(24.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(ink.opacity(0.16))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::default().path("icons/refresh.svg").with_size(px(13.)).text_color(ink))
                .managed_tooltip(|window, cx| crate::workbench::tip(t("Update summary"), window, cx))
                .map(|d| if asking { d.opacity(0.4) } else { d.cursor_pointer().hover(move |s| s.bg(ink.opacity(0.06))) })
                .when(!asking, |d| {
                    d.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        swallow_click(window, cx);
                        this.overview_go(cx);
                    }))
                });
            let at = div().absolute().right_0().top_0().bottom_0().flex().items_center().child(update);
            match moving {
                Some((coming, _)) => at.opacity(Workbench::amount_of(coming, self.progress(&format!("overview-update-{h}")))).child(crate::workbench::next_frame()).into_any_element(),
                None => at.into_any_element(),
            }
        });
        // What the middle holds fades in as it changes.
        let row = div()
            .relative()
            .py(px(10.))
            .child(h_flex().justify_center().child(button).with_animation(ElementId::Name(format!("overview-row-{h}-{state}").into()), Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
            .children(update);
        // The card stands while it holds the summary or the bars, its
        // height going with theirs; the buttons stand under it on the
        // drawer's own ground.
        let any = shown || (kept.is_none() && asking);
        let card = self.fold_state((OVERVIEW_FOLD, h, 5), any, cx).map(|f| {
            let card = v_flex().px(px(12.)).rounded(px(10.)).border_1().border_color(theme.border).bg(ground).children(parts);
            self.fold_wrap(f, 8., card.into_any_element(), cx)
        });
        v_flex()
            .flex_shrink_0()
            .w_full()
            .px(px(8.))
            .children(card)
            .child(row)
.into_any_element()
    }

    pub(crate) fn render_outline_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        // Turned off in Settings: no entries and no label asked for, and a
        // way to where it is turned on. Each state fades in as it comes.
        if !self.cfg.app.outline {
            let note = v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .px(px(16.))
                .child(div().text_size(px(12.5)).text_color(theme.muted_foreground).text_center().child(t("The outline is turned off.")))
                .child(choice_pill("outline-settings", "icons/settings.svg", t("Open Settings"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.open_settings(Some("conversation"), cx);
                })))
                .with_animation("outline-off", Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()), |d, t| d.opacity(t));
            return v_flex().w(self.outline_w_now() - px(DRAWER_GAP)).h_full().flex_shrink_0().child(note).into_any_element();
        }
        let summaries = self.cfg.app.outline_summaries;
        let running = self.outline_running();
        let Some(d) = self.detail.as_mut() else { return div().into_any_element() };
        let entries = d.outline.get_or_insert_with(|| Rc::new(outline::of(&d.session))).clone();
        let key = d.key.clone();
        // The round in view is the one at the top, or the last once the
        // conversation is at its end, where a short last round never
        // reaches the top. An entry just clicked is the one marked for as
        // long as the view is where the click put it.
        let top = d.list.logical_scroll_top().item_ix;
        let at_end = d.list.is_scrolled_to_end() != Some(false);
        let count = d.list.item_count();
        let held = top >= count && self.outline_pick_end == Some(count);
        if !self.outline_gliding && !held && self.outline_pick.is_some_and(|ix| !(top == ix || (at_end && top <= ix))) {
            self.outline_pick = None;
            self.outline_pick_end = None;
        }
        let current = self.outline_pick.unwrap_or(if at_end { entries.len().saturating_sub(1) } else { top }).min(entries.len().saturating_sub(1));

        // The entries with no label yet, and which child of the scroller
        // each is, for asking about the ones in sight.
        let mut unlabeled: Vec<(usize, usize, String, (String, String))> = Vec::new();
        // The day heads, and which child of the scroller each is.
        // with the room over its words.
        let mut heads: Vec<(usize, f32, String)> = Vec::new();

        let dark = theme.mode.is_dark();
        let mut rows: Vec<AnyElement> = Vec::new();
        // The session's overview stands over the entries, and its sections
        // head the rounds they start at.
        let h = outline_hash(&key);
        let sections: HashMap<usize, String> = if summaries { self.overviews.get(&key).map(|o| o.sections.iter().cloned().collect()).unwrap_or_default() } else { HashMap::new() };
        let footer = (summaries && !entries.is_empty()).then(|| {
            let done = self.outline_done(&entries);
            self.render_overview(&key, done, cx)
        });
        let mut current_child = 0;
        let mut day = String::new();
        for e in entries.iter() {
            let this_day = day_label(&e.ts);
            if this_day != day {
                day = this_day.clone();
                if !this_day.is_empty() {
                    let lead = if rows.is_empty() { 4. } else { 14. };
                    heads.push((rows.len(), lead, this_day.to_uppercase()));
                    rows.push(div().flex_shrink_0().px(px(10.)).pt(px(lead)).pb(px(4.)).text_size(px(10.5)).line_height(DAY_LINE).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground.opacity(0.8)).child(this_day.to_uppercase()).into_any_element());
                }
            }
            if let Some(f) = sections.get(&e.round).and_then(|_| self.fold_state((SECTION_FOLD, h, e.round), true, cx)) {
                let round = e.round;
                let head = div()
                    .id(("outline-section", round))
                    .px(px(10.))
                    .pt(px(8.))
                    .pb(px(3.))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.link))
                    .on_click(cx.listener(move |this, _, _, cx| this.outline_go(round, cx)))
                    .child(sections[&round].clone());
                // The scroller squeezes what may shrink, and a fold's box may.
                rows.push(div().flex_shrink_0().child(self.fold_wrap(f, 0., head.into_any_element(), cx)).into_any_element());
            }
            let is_current = e.round == current;
            if is_current {
                current_child = rows.len();
            }
            let quiet = matches!(e.kind, Kind::Command | Kind::Compact);
            // What the entry says: a command as it is, a short message
            // as it is, a long one by its label, or while that is being
            // made, two bars that breathe.
            // A round a running turn is still writing is labeled once it
            // is over, by the reply it ends with.
            let wants = summaries && e.wants_summary() && !(running && e.round + 1 == entries.len());
            let label = wants.then(|| self.outline_labels.get(&e.key).and_then(|v| v.as_str()).map(str::to_string)).flatten();
            let pending = wants && label.is_none() && !self.outline_failed.contains(&e.key);
            if pending && !self.outline_asking.contains(&e.key) {
                unlabeled.push((rows.len(), e.round, e.key.clone(), (e.prompt.clone(), e.reply.clone())));
            }
            let fresh = label.is_some() && self.outline_fresh.get(&e.key).is_some_and(|at| at.elapsed() < LABEL_FADE);
            let words = label.unwrap_or_else(|| e.title.clone());
            let said: AnyElement = if pending {
                let bar = |w: f32| div().h(px(8.)).w(relative(w)).rounded_full().bg(theme.muted_foreground.opacity(0.22));
                v_flex()
                    .py(px(4.))
                    .gap(px(7.))
                    .child(bar(0.92))
                    .child(bar(0.58))
                    .opacity(crate::ambient::pulse(0.35, 1.0, crate::ambient::phase(Duration::from_millis(1100))))
                    .into_any_element()
            } else {
                let text = div()
                    .text_size(px(12.5))
                    .line_height(relative(1.35))
                    .line_clamp(2)
                    .text_ellipsis()
                    .overflow_hidden()
                    .when(is_current, |d| d.font_weight(FontWeight::MEDIUM))
                    .text_color(if quiet { theme.muted_foreground } else { theme.foreground })
                    .when(quiet, |d| d.font_family(theme.mono_font_family.clone()).text_size(px(11.5)))
                    .child(words);
                if fresh {
                    text.with_animation(("outline-label", e.round), Animation::new(LABEL_FADE).with_easing(ease_out_quint()), |d, t| d.opacity(t)).into_any_element()
                } else {
                    text.into_any_element()
                }
            };
            // When it was said, on a small plate in front of the words.
            let when = clock(&e.ts);
            let stamp = div()
                .flex_shrink_0()
                .mt(px(1.))
                .h(px(16.))
                .px(px(5.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .font_family(theme.mono_font_family.clone())
                .text_size(px(10.))
                .map(|d| match (is_current, e.kind) {
                    (true, _) => d.bg(theme.primary.opacity(if dark { 0.26 } else { 0.16 })).text_color(theme.link),
                    (_, Kind::Queued) => d.border_1().border_color(theme.muted_foreground.opacity(0.4)).text_color(theme.muted_foreground),
                    _ => d.bg(theme.muted_foreground.opacity(if dark { 0.16 } else { 0.11 })).text_color(theme.muted_foreground),
                })
                .child(if e.kind == Kind::Queued && when.is_empty() { t("queued").to_string() } else { when });
            let round = e.round;
            rows.push(
                h_flex()
                    .id(("outline-row", round))
                    .flex_shrink_0()
                    .w_full()
                    .items_stretch()
                    .gap(px(9.))
                    .px(px(10.))
                    .cursor_pointer()
                    .relative()
                    .group("outline-row")
                    .child(crate::look::row_plate(8., (false, false)).map(|d| if is_current { d.bg(theme.primary.opacity(if dark { 0.16 } else { 0.10 })) } else { d.group_hover("outline-row", |s| s.bg(row_hover(&theme, dark))) }))
                    .on_click(cx.listener(move |this, _, _, cx| this.outline_go(round, cx)))
                    .child(h_flex().flex_1().min_w_0().py(px(7.)).gap(px(8.)).items_start().child(stamp).child(div().flex_1().min_w_0().child(said)))
                    .into_any_element(),
            );
        }
        // The entry in view is kept in sight as the conversation moves.
        let at = Some((key.clone(), current));
        // An outline at its foot stays there as it grows: a new entry, or
        // a label that takes a second line, would leave the last row cut
        // by the panel's edge, since the row is not laid out when the
        // scroller is asked to show it. The last entry is gone to the
        // same way, by the foot and not by its row.
        let (off, most) = (self.outline_scroll.offset().y, self.outline_scroll.max_offset().y);
        let at_foot = most > px(0.) && off <= px(1.) - most;
        // Going, by its button or with the rendered layout: drawn as it
        // is, asking for nothing.
        let leaving = self.outline_leaving() || self.cli_shown();
        let moved = !leaving && self.outline_at != at && !rows.is_empty();
        if moved {
            self.outline_at = at;
        }
        if at_foot || (moved && current + 1 >= entries.len()) {
            self.outline_scroll.scroll_to_bottom();
        } else if moved {
            self.outline_scroll.scroll_to_item(current_child);
        }
        // Labels are asked for where the person is looking and no
        // further: the entries in the scroller's view and `LABEL_AHEAD`
        // above and below it, once the scroller has rested `LABEL_REST`
        // and nothing is being asked already, so a scroll through a long
        // conversation asks about where it stops and not what it passes.
        if !unlabeled.is_empty() && !leaving {
            let y = f32::from(self.outline_scroll.offset().y);
            let rested = match &self.outline_rest {
                Some((k, at, since)) if *k == key && (*at - y).abs() < 0.5 => since.elapsed() >= LABEL_REST,
                _ => {
                    self.outline_rest = Some((key.clone(), y, std::time::Instant::now()));
                    false
                }
            };
            if !rested {
                // Look again once it has had the time to rest.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LABEL_REST + Duration::from_millis(30)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            } else if self.outline_asking.is_empty() {
                // A child's bounds are where it was laid out, before the
                // scroller's offset is taken: the offset is added here.
                let (view, off) = (self.outline_scroll.bounds(), self.outline_scroll.offset().y);
                let (top, bottom) = (view.top() - LABEL_AHEAD, view.bottom() + LABEL_AHEAD);
                let wanted: Vec<(String, (String, String))> = unlabeled
                    .into_iter()
                    .filter(|(child, round, _, _)| match self.outline_scroll.bounds_for_item(*child) {
                        Some(b) => b.bottom() + off >= top && b.top() + off <= bottom,
                        // Not laid out yet: the ones about the marked entry.
                        None => round.abs_diff(current) <= 8,
                    })
                    .map(|(_, _, key, prompt)| (key, prompt))
                    .collect();
                if !wanted.is_empty() {
                    self.ask_labels(wanted, cx);
                }
            }
        }
        // The day the entries at the top belong to stays at the top once
        // its own head has scrolled up to there: the last head whose
        // words have reached the place the pinned ones are drawn at
        // (`PIN_LEAD` under the view's top), so the two are in one place
        // at the change. The next day's head pushes it up and out as it
        // comes, the pinned head's room ahead of it, so at the change the
        // old one has just gone; its hairline comes in as its own head
        // goes under it. Both go by the scroll, with nothing timed.
        let pinned = {
            let (view, off) = (self.outline_scroll.bounds(), self.outline_scroll.offset().y);
            let words_y = |child: usize, lead: f32| self.outline_scroll.bounds_for_item(child).map(|b| b.top() + off + px(lead) - view.top());
            let at = heads.iter().rposition(|(child, lead, _)| words_y(*child, *lead).is_some_and(|y| y < PIN_LEAD - px(0.5)));
            at.map(|i| {
                let (child, lead, day) = &heads[i];
                let push = heads.get(i + 1).and_then(|(c, l, _)| words_y(*c, *l)).map_or(0., |y| f32::from(PIN_LEAD + PIN_H - y).clamp(0., f32::from(PIN_H)));
                let line = words_y(*child, *lead).map_or(1., |y| (f32::from(PIN_LEAD - y) / f32::from(PIN_H)).clamp(0., 1.));
                (day.clone(), push, line)
            })
        };
        let body = if rows.is_empty() {
            div().p(px(14.)).text_size(px(12.)).text_color(theme.muted_foreground).child(t("Nothing said yet.")).into_any_element()
        } else {
            // One a session: a tab's outline is another scroller, whose
            // bar starts from where it is and does not take the change of
            // tab for a scroll (the vendored `SETTLE`).
            v_flex()
                .id(SharedString::from(format!("outline-{key}")))
                .relative()
                .flex_1()
                .min_h_0()
                .child(v_flex().id("outline-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.outline_scroll).px(px(6.)).py(px(6.)).children(rows))
                .vertical_scrollbar(&self.outline_scroll)
                .when_some(pinned, |d, (day, push, line)| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(-push))
                            .h(PIN_H)
                            .left_0()
                            .right_0()
                            // The drawer's own corners: what is drawn in it
                            // is clipped square, not to its rounding.
                            .rounded_t(px(DRAWER_R - 1.))
                            .px(px(16.))
                            .pt(PIN_LEAD)
                            .pb(px(6.))
                            .bg(theme.sidebar)
                            .border_b_1()
                            .border_color(theme.border.opacity(0.6 * line))
                            .text_size(px(10.5))
                            .line_height(DAY_LINE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground.opacity(0.8))
                            .child(day),
                    )
                })
                .into_any_element()
        };
        // In its drawer, whose handle says what it is: no head of its
        // own. An entry waiting for its label breathes.
        v_flex().w(self.outline_w_now() - px(DRAWER_GAP)).h_full().flex_shrink_0().child(body).children(footer).into_any_element()
    }

    /// `EMAKI_GO` steps for the two panels; whether `step` was one.
    pub(crate) fn panel_probe(&mut self, step: &str, cx: &mut Context<Self>) -> bool {
        let root = self.files_root();
        let under = |rel: &str| root.as_ref().map(|r| r.join(rel));
        match step {
            "files" => self.toggle_panel(true, cx),
            // Where the file's pane is scrolled to, printed; and every
            // folder's file away as if for longer than `FILE_KEEP`.
            "fileoffset" => eprintln!("emaki: fileoffset {:?} of {:?}", self.file_view_scroll.offset(), self.file_view_scroll.max_offset()),
            "fileaged" => {
                for left in self.file_for.values_mut() {
                    left.left -= FILE_KEEP;
                }
                self.file_left_sweep();
            }
            // The branch button's click, and words typed in its field.
            "branches" => self.branch_probe = Some(String::new()),
            // The comparison, on the first changed file or on that one.
            "changes" => self.open_changes(None, cx),
            "changes:off" => self.close_changes(cx),
            // Of a folder of checkouts: the list of them, and one chosen
            // by its name.
            "repolist" => self.repo_menu = Some(point(px(80.), px(90.))),
            t if t.starts_with("repo:") => self.repo_probe = self.folder_repos().into_iter().find(|d| Self::repo_name(d) == t["repo:".len()..]),
            // The comparison's other side, and ↓ in it.
            "history" => self.history_show(true, cx),
            "history:down" => self.history_step(true, cx),
            // In the comparison: changeclick:<path> is a click on a file,
            // changeclick:cmd:<path> and changeclick:shift:<path> with
            // that key held, changeband:<y>:<y2> a rectangle dragged
            // down the list, changemenu:<path> a right click, and
            // changesel prints the files chosen and the one shown.
            t if t.starts_with("changeclick:") => {
                let rest = &t["changeclick:".len()..];
                let (m, path) = match rest.split_once(':') {
                    Some(("cmd", path)) => (Modifiers::secondary_key(), path),
                    Some(("shift", path)) => (Modifiers::shift(), path),
                    _ => (Modifiers::default(), rest),
                };
                if let Some(path) = under(path) {
                    self.change_click(path, m, cx);
                }
            }
            t if t.starts_with("changeband:") => {
                let mut ys = t["changeband:".len()..].split(':').filter_map(|y| y.parse::<f32>().ok());
                if let (Some(a), Some(b), Some(room)) = (ys.next(), ys.next(), self.changes.as_ref().map(|c| c.files.0.borrow().base_handle.bounds())) {
                    if let Some(c) = &mut self.changes {
                        c.band = Some((point(room.left() + px(30.), room.top() + px(a)), point(room.left() + px(30.), room.top() + px(a))));
                    }
                    self.changes_band_to(point(room.left() + px(170.), room.top() + px(b)), cx);
                }
            }
            "changeband" => self.changes_band_end(cx),
            // A click on the list's empty room.
            "changeoff" => self.changes_let_go(cx),
            t if t.starts_with("changemenu:") => {
                if let (Some(path), Some(room)) = (under(&t["changemenu:".len()..]), self.changes.as_ref().map(|c| c.files.0.borrow().base_handle.bounds())) {
                    self.changes_menu(path, room.origin + point(px(120.), px(60.)), cx);
                }
            }
            "changesel" => {
                let named = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                match &self.changes {
                    Some(c) => eprintln!("emaki: changes chosen {:?} shown {:?}", c.marked.iter().map(named).collect::<Vec<_>>(), c.picked.as_ref().map(named)),
                    None => eprintln!("emaki: changes closed"),
                }
            }
            t if t.starts_with("changes:") => self.open_changes(under(&t["changes:".len()..]), cx),
            // The question a switch asks with changes not committed.
            t if t.starts_with("branchask:") => {
                // Through the menu's own way in, so the check for a
                // conflict runs as it does at a click.
                let name = t["branchask:".len()..].to_string();
                if let Some(root) = self.files_root() {
                    self.read_git(root, cx);
                }
                self.branch_ask_probe = Some(name);
            }
            // Its answer: `branchgo:<name>:leave` or `:bring`; and the
            // strip's button.
            t if t.starts_with("branchgo:") => {
                let (name, how) = t["branchgo:".len()..].rsplit_once(':').unwrap_or((&t["branchgo:".len()..], "bring"));
                self.branch_run(name.to_string(), false, if how == "leave" { git::Carry::Leave } else { git::Carry::Bring }, cx)
            }
            "branchrestore" => self.branch_restore(cx),
            // A right click on a branch in the list; the question Delete
            // asks of one, `branchdel:<name>:remote` with its tick on, and
            // its Delete button.
            t if t.starts_with("branchmenu:") => {
                let items = self.branch_menu_items(&t["branchmenu:".len()..]);
                self.open_menu(point(px(260.), px(230.)), items, cx);
            }
            t if t.starts_with("branchdel:") => {
                let (name, tick) = t["branchdel:".len()..].rsplit_once(':').filter(|(_, t)| *t == "remote").map_or((&t["branchdel:".len()..], false), |(n, _)| (n, true));
                self.branch_delete_probe = Some((name.to_string(), tick));
            }
            "branchdelgo" => self.branch_delete_go(cx),
            // The sheet a branch is made on, with a name in its field;
            // and the sheet that says how to sign in, as after a remote
            // that refused.
            "branchnew" => self.branch_new_probe = Some(String::new()),
            t if t.starts_with("branchnew:") => self.branch_new_probe = Some(t["branchnew:".len()..].to_string()),
            "gitgate" => self.open_gate(tf("{host} did not take this machine's sign-in, so Emaki could not push {branch}. Nothing was changed.", &[("branch", &"v2")]), "could not read Username for 'https://github.com': terminal prompts disabled".into(), cx),
            "branchfetch" => self.branch_fetch(true, cx),
            // Create Branch on that sheet, and Publish on the branch
            // checked out.
            "branchnewgo" => self.branch_new_go_probe = true,
            "branchpublish" => {
                if let Some(cur) = self.branches().and_then(|b| b.current.clone()) {
                    self.branch_publish(cur, cx);
                }
            }
            t if t.starts_with("branchq:") => self.branch_probe = Some(t["branchq:".len()..].to_string()),
            t if t.starts_with("commitsay:") => {
                self.commit_probe = Some(t["commitsay:".len()..].to_string());
                cx.notify();
            }
            // The comparison's Commit button.
            "commitgo" => {
                self.commit_go_due = true;
                cx.notify();
            }
            "outline" => self.toggle_panel(false, cx),
            // The panel's edge dragged to that width and let go, and the
            // double click on it.
            // The divider beside the changed files: dragged to that width,
            // and double clicked.
            t if t.starts_with("changesw:") => {
                if let Ok(w) = t["changesw:".len()..].parse::<f32>() {
                    self.changes_w = px(w);
                    self.changes_w = self.changes_w_now();
                    self.save_ui(true);
                }
            }
            "changesfit" => self.changes_fit_wanted = true,
            // The same of the divider beside a commit's files, in the history.
            t if t.starts_with("historyw:") => {
                if let Ok(w) = t["historyw:".len()..].parse::<f32>() {
                    self.history_files_w = px(w);
                    self.history_files_w = self.history_files_w_now();
                    self.save_ui(true);
                }
            }
            "historyfit" => self.history_files_fit_wanted = true,
            t if t.starts_with("panelw:") => {
                if let (Ok(w), true) = (t["panelw:".len()..].parse::<f32>(), self.files_on) {
                    self.panel_drag = true;
                    let at = point(self.row_x(self.panel_left() + px(w)), px(300.));
                    self.panel_drag_to(&MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }, cx);
                    self.panel_drag_end();
                }
            }
            "panelfit" => self.panel_fit_wanted = true,
            t if t.starts_with("tree:") => {
                if let Some(p) = under(&t["tree:".len()..]) {
                    self.tree_toggle(&p, cx);
                }
            }
            "file:off" => self.close_file_view(cx),
            // Files dragged in from the file manager: held over a row or
            // over the panel's room (`treedrag`, `treedrag:<path>`), and
            // let go (`treedrop:<file>`).
            t if t.starts_with("treedrag") => {
                let row = t.strip_prefix("treedrag:").and_then(under);
                self.tree_drop_probe = None;
                self.tree_drop_hold = true;
                self.tree_drop_copy = true;
                self.tree_drop_over(point(px(0.), px(0.)), row.as_ref().map(|p| (p.as_path(), p.is_dir())), cx);
            }
            t if t.starts_with("treedrop:") => {
                self.tree_drop_hold = false;
                self.tree_drop_done(&[PathBuf::from(&t["treedrop:".len()..])], true, cx);
            }
            // A click in the page: the keyboard is the page's.
            "web:keys" => {
                if let Some(web) = &self.html_web {
                    web.take_keys();
                }
            }
            // How far the player in the page has read its file, printed.
            "web:media" => {
                if let Some(web) = &self.html_web {
                    web.print_media();
                }
            }
            // The pane's enlarge button.
            // In a Word document: word:type:<words> types, word:run:<id>
            // runs one of the engine's commands, word:end and word:all
            // move and select.
            step if step.starts_with("word:") => {
                if let Some(pane) = self.word.clone() {
                    pane.update(cx, |pane, cx| pane.probe(&step[5..], cx));
                }
            }
            "file:big" => {
                self.file_big = !self.file_big;
                self.file_big_at = Some(std::time::Instant::now());
                cx.notify();
            }
            // In the tree: copy a file or folder, paste at one (or at
            // the folder itself with no path). In the comparison: ask
            // to discard a file's changes, and say yes.
            t if t.starts_with("treecopy:") => {
                if let Some(p) = under(&t["treecopy:".len()..]) {
                    self.tree_copy(&p, cx);
                }
            }
            t if t.starts_with("treepaste") => {
                let at = t.strip_prefix("treepaste:").and_then(under).or_else(|| self.files_root());
                if let Some(at) = at {
                    self.tree_paste(&at, cx);
                }
            }
            "discard:yes" => self.discard_now(cx),
            "treefocus" => self.pending_tree_focus = true,
            // A key pressed as the keyboard presses it, through every
            // listener and binding on the way: press:shift-up.
            t if t.starts_with("press:") => self.pending_press.push(t["press:".len()..].to_string()),
            // The keyboard and an input method by AppKit's own calls:
            // native:key:ls, native:mark:ni_hao, native:insert:你好.
            t if t.starts_with("native:") => self.pending_native.push(t["native:".len()..].to_string()),
            // Settings, Shortcuts: a command's tile waiting for its keys,
            // as a press on it leaves it, and a key pressed in the settings
            // window as the keyboard presses it (shortcut:files,
            // shortcutkey:cmd-shift-e).
            t if t.starts_with("shortcut:") => {
                if let Some(c) = crate::shortcuts::command(&t["shortcut:".len()..]) {
                    self.open_settings(Some(if c.editor { "editor" } else { "window" }), cx);
                    self.shortcut_rec = Some(c.id);
                }
            }
            t if t.starts_with("shortcutkey:") => {
                if let (Ok(key), Some(h)) = (gpui::Keystroke::parse(&t["shortcutkey:".len()..]), self.settings_window) {
                    cx.defer(move |cx| {
                        let _ = h.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx));
                    });
                }
            }
            // Settings, Connected Devices: a saved computer's name written
            // in its row, as a double click on it begins (remotename:<id>);
            // shortcutkey: types in it.
            t if t.starts_with("remotename:") => {
                if let Some(h) = self.settings_window {
                    let (id, me) = (t["remotename:".len()..].to_string(), cx.entity().downgrade());
                    cx.defer(move |cx| {
                        let _ = h.update(cx, |_, window, cx| me.update(cx, |this, cx| this.remote_rename(&id, window, cx)));
                    });
                }
            }
            // Text Size's preset, or one place's size in points.
            t if t.starts_with("size:") => self.set_chat_size(&t["size:".len()..], cx),
            // Words typed in a place's field and ↩, as a hand types them.
            t if t.starts_with("sizetype:") => self.size_probe = t["sizetype:".len()..].split_once(':').map(|(a, b)| (a.to_string(), b.to_string())),
            t if t.starts_with("textsize:") => {
                if let Some((place, pt)) = t["textsize:".len()..].split_once(':') {
                    if let Ok(pt) = pt.parse::<f32>() {
                        let place = place.to_string();
                        self.set_text_size(
                            |s| match place.as_str() {
                                "conversation" => s.conversation = pt,
                                "composer" => s.composer = pt,
                                "preview" => s.preview = pt,
                                "editor" => s.editor = pt,
                                _ => s.terminal = pt,
                            },
                            cx,
                        );
                    }
                }
            }
            // A file put in the composer, as a drop does.
            t if t.starts_with("attach:") => self.attach_paths(&t["attach:".len()..].split(',').map(PathBuf::from).collect::<Vec<_>>(), cx),
            // The pointer moved there, in points from the window's top
            // left, as the mouse moves it: pointer:832:166; clickat: is
            // a press and a release there.
            // wheel:<x>:<y>:<dy> is a scroll of that many points there.
            t if t.starts_with("pointer:") || t.starts_with("clickat:") || t.starts_with("rightat:") || t.starts_with("wheel:") || t.starts_with("wheelend:") => {
                let mut at = t.splitn(2, ':').nth(1).unwrap_or("").split(':').filter_map(|v| v.parse::<f32>().ok());
                if let (Some(x), Some(y)) = (at.next(), at.next()) {
                    let how = if t.starts_with("clickat:") { Some(0.) } else if t.starts_with("rightat:") { Some(f32::INFINITY) } else if t.starts_with("wheelend:") { Some(f32::NEG_INFINITY) } else if t.starts_with("wheel:") { Some(at.next().unwrap_or(-200.)) } else { None };
                    self.pending_pointer.push((point(px(x), px(y)), how));
                    cx.notify();
                }
            }
            // wheelx:<x>:<y>:<dx> is a sideways stroke of that many points
            // there: less than none shows what lies to the right.
            t if t.starts_with("wheelx:") => {
                let n: Vec<f32> = t["wheelx:".len()..].split(':').filter_map(|v| v.parse().ok()).collect();
                if let [x, y, dx] = n[..] {
                    self.pending_sideways.push((point(px(x), px(y)), dx));
                    cx.notify();
                }
            }
            // A flick begun at one place, its momentum carried to
            // another: flick:<x>:<y>:<x2>:<y2>, toward the top, or with
            // :down toward the foot. It prints what moved.
            t if t.starts_with("flick:") => {
                let dir = if t.ends_with(":down") { -1. } else { 1. };
                let n: Vec<f32> = t["flick:".len()..].trim_end_matches(":down").split(':').filter_map(|v| v.parse().ok()).collect();
                if let [x, y, x2, y2] = n[..] {
                    self.pending_flick.push((point(px(x), px(y)), point(px(x2), px(y2)), dir));
                    cx.notify();
                }
            }
            // A drag with the left button, from one place to another:
            // dragat:<x>:<y>:<x2>:<y2>; seltext prints what is selected.
            t if t.starts_with("dragat:") || t.starts_with("holdat:") => {
                let n: Vec<f32> = t["dragat:".len()..].split(':').filter_map(|v| v.parse().ok()).collect();
                if let [x, y, x2, y2] = n[..] {
                    self.pending_drag.push((point(px(x), px(y)), point(px(x2), px(y2)), t.starts_with("dragat:")));
                    cx.notify();
                }
            }
            t if t.starts_with("letgo:") => {
                let n: Vec<f32> = t["letgo:".len()..].split(':').filter_map(|v| v.parse().ok()).collect();
                if let [x, y] = n[..] {
                    self.pending_drag.push((point(px(x), px(y)), point(px(x), px(y)), true));
                    cx.notify();
                }
            }
            "seltext" => {
                self.pending_seltext = true;
                cx.notify();
            }
            // What the composer holds and where its caret or selection is.
            "composercaret" => {
                let s = self.composer.read(cx);
                eprintln!("emaki: composer {:?} selection {:?}", s.value(), s.selected_range());
            }
            "treecaret" => {
                let s = self.tree_input.read(cx);
                eprintln!("emaki: tree field {:?} of {}", s.selected_range(), s.value().len());
            }
            "treecollapse" => self.tree_collapse(cx),
            // The name's field in the tree: treenew:file|folder|rename:<path>
            // opens it, and :<words> after the path types them.
            t if t.starts_with("treenew:") => {
                let mut parts = t["treenew:".len()..].splitn(3, ':');
                let what = match parts.next() {
                    Some("folder") => FileDo::NewFolder,
                    Some("rename") => FileDo::Rename,
                    _ => FileDo::NewFile,
                };
                let path = parts.next().filter(|p| !p.is_empty() && *p != ".").and_then(under).or_else(|| self.files_root());
                if let Some(path) = path {
                    self.pending_tree_do = Some((what, path, parts.next().map(str::to_string)));
                }
            }
            "treenew" => self.pending_tree_do = None,
            "treeundo" => self.tree_undo(false, cx),
            "treeredo" => self.tree_undo(true, cx),
            t if t.starts_with("treetrash:") => {
                if let Some(p) = under(&t["treetrash:".len()..]) {
                    self.tree_trash(vec![p], cx);
                }
            }
            t if t.starts_with("treemove:") => {
                if let Some((what, dir)) = t["treemove:".len()..].split_once(':') {
                    if let (Some(what), Some(dir)) = (under(what), if dir.is_empty() { self.files_root() } else { under(dir) }) {
                        self.tree_move(vec![what], &dir, cx);
                    }
                }
            }
            t if t.starts_with("discard:") => {
                if let Some(p) = under(&t["discard:".len()..]) {
                    self.open_changes(Some(p.clone()), cx);
                    self.ask_discard(vec![p], cx);
                }
            }
            "pdf:pages" => self.pdf_side_toggle(true, cx),
            "pdf:contents" => self.pdf_side_toggle(false, cx),
            t if t.starts_with("pdf:page:") => {
                if let Ok(page) = t["pdf:page:".len()..].parse::<usize>() {
                    self.pdf_go_page(page, cx);
                }
            }
            // A right click in the pane: on the first line's word when the
            // editor shows, which takes it as the mouse's (the window is
            // needed, so it is made at the next draw).
            "file:menu" if self.file_editor.is_some() => self.file_menu_probe = true,
            // What the file's editor has marked as misspelled or
            // ungrammatical, printed; and the first mark's menu.
            "file:spell" => {
                if let Some(ed) = &self.file_editor {
                    let said: Vec<String> = ed.issues.iter().map(|i| format!("{:?} {:?} -> {:?}", ed.issues_for.get(i.range.clone()).unwrap_or(""), i.kind, i.fixes)).collect();
                    eprintln!("emaki: spelling {said:?} (at caret {})", ed.check_at_caret);
                }
            }
            "file:spellmenu" => self.file_spell_menu_probe = true,
            "file:spellfix" => self.file_spell_fix_probe = true,
            // The structure at the files panel's foot: its head's click, and
            // a click on its nth heading in a file as it reads.
            "filehead:fold" => {
                self.file_structure_open = !self.file_structure_open;
                self.file_structure_flip = Some(std::time::Instant::now());
            }
            t if t.starts_with("filehead:") => {
                if let Ok(ix) = t["filehead:".len()..].parse::<usize>() {
                    self.file_head_probe = Some(ix);
                }
            }
            // ⌘A in the files tree, and a rectangle dragged down it from
            // one height to another, in points from the tree's top.
            "treeall" => self.tree_key(&KeyDownEvent { keystroke: Keystroke::parse("secondary-a").unwrap(), is_held: false, prefer_character_input: false }, cx),
            t if t.starts_with("treeband:") => {
                let mut ys = t["treeband:".len()..].split(':').filter_map(|y| y.parse::<f32>().ok());
                if let (Some(a), Some(b)) = (ys.next(), ys.next()) {
                    let room = self.files_scroll.bounds();
                    self.tree_band = Some((point(room.left() + px(30.), room.top() + px(a)), point(room.left() + px(30.), room.top() + px(a))));
                    self.tree_band_to(point(room.left() + px(170.), room.top() + px(b)), cx);
                }
            }
            "file:menu" => {
                let at = self.file_view_scroll.bounds().origin + point(px(40.), px(40.));
                self.file_pane_menu(vec![(t("Copy"), MenuDo::Copy(String::new()))], at, cx);
            }
            // Fold the section that line (from 1) of the file's editor heads.
            t if t.starts_with("file:fold:") => {
                if let (Some(ed), Ok(line)) = (&self.file_editor, t["file:fold:".len()..].parse::<usize>()) {
                    ed.state.update(cx, |s, cx| s.toggle_fold_at(line.saturating_sub(1), cx));
                }
            }
            // Put words at the start of the file's editor, as typing
            // does, and save what it holds.
            t if t.starts_with("file:type:") => {
                if let Some(ed) = self.file_editor.as_ref().filter(|ed| ed.saved.is_some()) {
                    let words = t["file:type:".len()..].to_string();
                    let at = words.len();
                    self.pending_edit = Some((ed.state.clone(), words, at));
                }
            }
            // The editor's text and what is selected in it, printed; and
            // the caret put at a byte of it.
            "file:dump" => {
                if let Some(ed) = self.file_editor.as_ref() {
                    let s = ed.state.read(cx);
                    eprintln!("emaki: editor {:?} sel {:?}", s.value().to_string(), s.selected_range());
                }
            }
            t if t.starts_with("file:caret:") => {
                if let (Some(ed), Ok(at)) = (self.file_editor.as_ref(), t["file:caret:".len()..].parse::<usize>()) {
                    ed.state.update(cx, |s, cx| s.set_selected_range(at..at, cx));
                }
            }
            "file:save" => self.pending_save = true,
            // In a table: choose a cell, write in the chosen one, take
            // the last step back.
            t if t.starts_with("cell:") => self.pending_cell = Some(t["cell:".len()..].to_string()),
            // Answer the question a file with changes not saved asks,
            // and press Quit.
            // Open the change at a mark (from 0) on a card, and revert it.
            t if t.starts_with("file:peek:") => {
                if let Ok(id) = t["file:peek:".len()..].parse::<usize>() {
                    let at = self.file_view_scroll.bounds().origin + point(px(40.), px(90.));
                    self.open_file_peek(id, at, cx);
                }
            }
            "file:revert" => self.pending_revert = true,
            "file:ask:save" => self.pending_answer = Some(FileAnswer::Save),
            "file:ask:discard" => self.pending_answer = Some(FileAnswer::Discard),
            "file:ask:cancel" => self.pending_answer = Some(FileAnswer::Cancel),
            "quit" => self.quit(cx),
            "doc:dump" => self.pending_doc = Some("\0dump".into()),
            // Words typed in the block being written in as the file
            // reads (`_` for a space, `\n` for a line end).
            t if t.starts_with("doc:type:") => self.pending_doc = Some(t["doc:type:".len()..].replace('_', " ").replace("\\n", "\n")),
            "file:raw" => self.set_file_raw(true, cx),
            "file:read" => self.set_file_raw(false, cx),
            // In the PDF showing: select everything, or glyphs from and
            // to; print what is selected; find words, and step on.
            "pdf:all" => self.pdf_do(PdfDo::SelectAll, cx),
            "pdf:text" => {
                if let (Some(doc), Some((from, to))) = (self.pdf_doc(), self.pdf_sel) {
                    eprintln!("emaki: pdf {:?}", doc.text(from, to));
                }
            }
            "pdf:next" => self.pdf_find_step(1, cx),
            t if t.starts_with("pdf:sel:") => {
                let n: Vec<usize> = t["pdf:sel:".len()..].split(',').filter_map(|v| v.parse().ok()).collect();
                if let [from, to] = n[..] {
                    self.pdf_sel = Some((from, to));
                    cx.notify();
                }
            }
            t if t.starts_with("pdf:find:") => {
                self.pdf_find_open = true;
                self.pdf_hits = self.pdf_doc().map(|doc| doc.find(&t["pdf:find:".len()..])).unwrap_or_default();
                self.pdf_hit = 0;
                eprintln!("emaki: pdf found {}", self.pdf_hits.len());
                self.pdf_find_show(cx);
            }
            t if t.starts_with("file:") => self.file_probe = under(&t["file:".len()..]),
            t if t.starts_with("filemenu:") => {
                if let Some(p) = under(&t["filemenu:".len()..]) {
                    let node = Node { name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), dir: p.is_dir(), link: p.is_symlink(), path: p };
                    self.file_menu(Some(&node), point(self.pane_w, px(200.)), cx);
                }
            }
            t if t.starts_with("outline:") => {
                if let Ok(n) = t["outline:".len()..].parse::<usize>() {
                    self.outline_go(n.saturating_sub(1), cx);
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod draft_tests {
    use super::{drafts_left, drafts_rows, row_key, Draft};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn row(path: &str, text: &str, pid: Option<u64>) -> serde_json::Value {
        match pid {
            Some(pid) => serde_json::json!({ "path": path, "text": text, "pid": pid }),
            None => serde_json::json!({ "path": path, "text": text }),
        }
    }

    const OWN: u32 = 100;
    const LIVE: u32 = 200;
    const GONE: u32 = 300;
    fn alive(pid: u32) -> bool {
        pid == LIVE
    }

    #[test]
    fn a_running_emakis_drafts_are_not_taken_up() {
        let rows = [row("/no/such/live.qmd", "typed there", Some(LIVE as u64))];
        assert!(drafts_left(&rows, OWN, &alive, false).is_empty());
    }

    #[test]
    fn an_ended_emakis_drafts_are_taken_up() {
        let rows = [row("/no/such/gone.qmd", "typed", Some(GONE as u64)), row("/no/such/old.qmd", "typed", None)];
        let left = drafts_left(&rows, OWN, &alive, false);
        assert!(left.contains_key(&PathBuf::from("/no/such/gone.qmd")));
        assert!(left.contains_key(&PathBuf::from("/no/such/old.qmd")), "a row from before rows had a writer is no one's with no other Emaki running");
    }

    #[test]
    fn a_row_with_no_writer_waits_while_another_emaki_runs() {
        // The installed app from before rows had a writer, typing now.
        let rows = [row("/no/such/old.qmd", "typed", None)];
        assert!(drafts_left(&rows, OWN, &alive, true).is_empty());
    }

    #[test]
    fn a_draft_the_file_already_holds_is_dropped() {
        let dir = std::env::temp_dir().join(format!("emaki-draft-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("same.md");
        std::fs::write(&path, "saved words").unwrap();
        let rows = [row(&path.to_string_lossy(), "saved words", Some(GONE as u64))];
        assert!(drafts_left(&rows, OWN, &alive, false).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_write_keeps_what_is_not_its_own() {
        let on_disk = [
            row("/a", "live other", Some(LIVE as u64)),
            row("/b", "ended other, not taken", Some(GONE as u64)),
            row("/c", "taken up here", Some(GONE as u64)),
            row("/d", "written here before", Some(OWN as u64)),
        ];
        let taken = vec![row_key(&on_disk[2])];
        let mine: HashMap<PathBuf, Draft> = [(PathBuf::from("/c"), Draft { text: "taken up here".into(), base: None })].into();
        let rows = drafts_rows(&mine, &on_disk, OWN, &taken);
        let keys: Vec<_> = rows.iter().map(row_key).collect();
        assert!(keys.contains(&(Some(LIVE as u64), Some("/a".into()))));
        assert!(keys.contains(&(Some(GONE as u64), Some("/b".into()))), "an ended Emaki's rows wait for its next launch");
        assert!(!keys.contains(&(Some(GONE as u64), Some("/c".into()))), "a row taken up leaves under its old writer");
        assert!(keys.contains(&(Some(OWN as u64), Some("/c".into()))), "and is written as this Emaki's");
        assert!(!keys.contains(&(Some(OWN as u64), Some("/d".into()))), "this Emaki's old rows are replaced by what it has now");
    }

    /// A picture by a relative path is read from the markdown file's
    /// folder, written as markdown or as HTML; code and addresses keep
    /// their words.
    #[test]
    fn pictures_are_read_from_the_files_folder() {
        let dir = std::path::Path::new("/home/a b/repo");
        let text = "![shot](docs/shot.png)\n\n<p><img src=\"assets/x.gif\" width=\"100%\"></p>\n\n```md\n![code](docs/shot.png)\n```\n\n![web](https://emaki.lol/a.gif) ![top](/abs/a.png)\n";
        let out = super::pictures_from(text, dir, None);
        assert!(out.contains("![shot](<file:///home/a b/repo/docs/shot.png>)"), "{out}");
        assert!(out.contains("<img src=\"file:///home/a b/repo/assets/x.gif\""), "{out}");
        assert!(out.contains("![code](docs/shot.png)"), "a block of code keeps its words: {out}");
        assert!(out.contains("![web](https://emaki.lol/a.gif)") && out.contains("![top](/abs/a.png)"), "{out}");
    }
}

/// Whether a file shows two ways, as it reads and as it is written:
/// markdown and HTML, a notebook, and a table or an SVG the pane holds
/// whole.
fn shows_two_ways(v: &FileView) -> bool {
    matches!(v.body, FileBody::Markdown(_) | FileBody::Html(_) | FileBody::Notebook(_)) || (matches!(v.body, FileBody::Table(..) | FileBody::Picture(..)) && v.source.is_some())
}

#[cfg(test)]
mod diff_selection_tests {
    use super::{diff_sel_text, with_selection, word_at, DiffSel};
    use emaki_core::git::{Diff, Row};
    use gpui::{HighlightStyle, Hsla};

    #[test]
    fn a_selection_copies_its_side_a_line_each() {
        let d = Diff {
            rows: vec![
                Row::Hunk("@@ -1,3 +1,3 @@".into()),
                Row::Same { old: 1, new: 1, text: "let a = 1;".into() },
                Row::Changed { left: Some((2, "let b = 2;".into())), right: Some((2, "let b = 20;".into())) },
                Row::Changed { left: Some((3, "gone();".into())), right: None },
                Row::Same { old: 4, new: 3, text: "end".into() },
            ],
            ..Default::default()
        };
        // From "a = 1;" to "e" of "end", on the new side: the line taken
        // out has no new side and is left out, as the head is.
        let s = DiffSel { side: 1, anchor: (1, 4), head: (4, 1) };
        assert_eq!(diff_sel_text(&d, &s), "a = 1;\nlet b = 20;\ne");
        // Made upward, the same; on the old side, its own lines.
        assert_eq!(diff_sel_text(&d, &DiffSel { anchor: (4, 1), head: (1, 4), ..s }), "a = 1;\nlet b = 20;\ne");
        assert_eq!(diff_sel_text(&d, &DiffSel { side: 0, anchor: (2, 0), head: (3, 4) }), "let b = 2;\ngone");
        assert_eq!(s.on_row(2, 11), Some(0..11));
        assert_eq!(s.on_row(4, 3), Some(0..1));
        assert_eq!(s.on_row(0, 5), None);
    }

    #[test]
    fn a_double_click_takes_a_word() {
        assert_eq!(word_at("let line_40 = x;", 6), 4..11);
        assert_eq!(word_at("let line_40 = x;", 12), 12..13);
        assert_eq!(word_at("let line_40 = x;", 16), 15..16);
        assert_eq!(word_at("caf\u{e9} au lait", 2), 0..5);
        assert_eq!(word_at("比较严重的问题", 9), 6..12);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn the_selection_lies_over_a_lines_marks() {
        let mark = HighlightStyle { background_color: Some(Hsla::red()), ..Default::default() };
        let out = with_selection(vec![(2..6, mark), (8..10, mark)], Some(4..9), Hsla::blue());
        let ranges: Vec<_> = out.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![2..4, 4..9, 9..10]);
        assert_eq!(out[1].1.background_color, Some(Hsla::blue()));
    }
}

#[cfg(test)]
mod sticky_tests {
    use super::{tree_sticky, Node, Row, TREE_ROW_H};
    use std::path::PathBuf;

    fn row(name: &str, depth: usize, dir: bool, open: bool) -> Row {
        Row::Node(Node { path: PathBuf::from(name), name: name.into(), dir, link: false }, depth, open)
    }

    #[test]
    fn the_folders_above_are_held_and_the_last_is_pushed_up() {
        // jobs / industry / ten files, then zz with ten notes.
        let mut rows = vec![row("jobs", 0, true, true), row("industry", 1, true, true)];
        rows.extend((0..10).map(|i| row(&format!("f{i}"), 2, false, false)));
        rows.push(row("zz", 0, true, true));
        rows.extend((0..10).map(|i| row(&format!("n{i}"), 1, false, false)));
        let h = f32::from(TREE_ROW_H);
        let b = crate::look::ROW_BREATH;
        // At the top, nothing is held.
        assert!(tree_sticky(&rows, 0., 600.).is_empty());
        // Three rows down: jobs and industry, in their places.
        assert_eq!(tree_sticky(&rows, b + 3. * h, 600.), vec![(0, 0.), (1, h)]);
        // industry's rows run out under the second place: it rises.
        let s = tree_sticky(&rows, b + 10. * h + 10., 600.);
        assert_eq!(s[0], (0, 0.));
        assert_eq!(s[1].0, 1);
        assert!(s[1].1 < h && s[1].1 > 0.);
        // jobs's rows run out under the first place: zz pushes it up.
        let s = tree_sticky(&rows, b + 11. * h + 10., 600.);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, 0);
        assert!(s[0].1 < 0.);
        // Then zz is held.
        assert_eq!(tree_sticky(&rows, b + 13. * h, 600.), vec![(12, 0.)]);
    }
}

#[cfg(test)]
mod highlight_tests {
    use gpui::Hsla;
    use gpui_component::highlighter::{HighlightTheme, SyntaxHighlighter};
    use ropey::Rope;

    /// The color `needle`'s first byte is drawn in.
    fn color_at(lang: &str, source: &str, needle: &str) -> Option<Hsla> {
        let rope = Rope::from_str(source);
        let mut highlighter = SyntaxHighlighter::new(lang);
        highlighter.update(None, &rope, None);
        let theme = HighlightTheme::default_dark();
        let at = source.find(needle).expect("needle in source");
        highlighter
            .styles(&(0..source.len()), theme.as_ref())
            .into_iter()
            .find(|(range, _)| range.start <= at && at < range.end)
            .and_then(|(_, style)| style.color)
    }

    /// Every language with a grammar colors its code:
    /// C++ had C's patterns missing, and Swift, C#, GraphQL, Protobuf and
    /// CMake had no patterns at all.
    #[test]
    fn every_language_colors_its_code() {
        let theme = HighlightTheme::default_dark();
        let color = |name: &str| theme.style(name).and_then(|style| style.color);
        let cpp = "#include <vector>\n// a note\nusing namespace arma;\nmat bar(int p) {\n  for (int i = 0; i < 3; i++) { x.col(i) = ones<vec>(p); }\n  return \"s\";\n}\n";
        let c = "/* a note */\nint add(int a) { return printf(\"%d\", a + 1); }\n";
        let cases: &[(&str, &str, &str, &str)] = &[
            ("cpp", cpp, "// a note", "comment"),
            ("cpp", cpp, "mat bar", "type"),
            ("cpp", cpp, "int p", "type"),
            ("cpp", cpp, "for (", "keyword"),
            ("cpp", cpp, "namespace", "keyword"),
            ("cpp", cpp, "bar(", "function"),
            ("cpp", cpp, "col(", "function"),
            ("cpp", cpp, "ones<", "function"),
            ("cpp", cpp, "\"s\"", "string"),
            ("cpp", cpp, "3;", "number"),
            ("c", c, "/* a note", "comment"),
            ("c", c, "int add", "type"),
            ("c", c, "add(", "function"),
            ("c", c, "printf", "function"),
            ("c", c, "return", "keyword"),
            ("swift", "// a note\nfunc greet(name: String) -> String { return \"hi\" }\n", "func", "keyword"),
            ("swift", "// a note\nfunc greet(name: String) -> String { return \"hi\" }\n", "// a note", "comment"),
            ("csharp", "// a note\npublic class Box { int size = 2; }\n", "class", "keyword"),
            ("csharp", "// a note\npublic class Box { int size = 2; }\n", "// a note", "comment"),
            ("graphql", "# a note\nquery Hero($id: ID!) { hero(id: $id) { name } }\n", "query", "keyword"),
            ("graphql", "# a note\nquery Hero($id: ID!) { hero(id: $id) { name } }\n", "# a note", "comment"),
            ("graphql", "# a note\nquery Hero($id: ID!) { hero(id: $id) { name } }\n", "ID!", "type"),
            ("proto", "// a note\nsyntax = \"proto3\";\nmessage Box { int32 size = 1; }\n", "message", "keyword"),
            ("proto", "// a note\nsyntax = \"proto3\";\nmessage Box { int32 size = 1; }\n", "// a note", "comment"),
            ("cmake", "# a note\nset(NAME \"value\")\n", "# a note", "comment"),
            ("cmake", "# a note\nset(NAME \"value\")\n", "set", "function"),
            // A Lua pattern of Neovim's, read as a regex.
            ("cmake", "message(STATUS \"value\")\n", "STATUS", "constant"),
        ];
        for (lang, source, needle, name) in cases {
            let want = color(name);
            assert!(want.is_some(), "the theme colors {name}");
            assert_eq!(color_at(lang, source, needle), want, "{lang}: {needle:?} as {name}");
        }
    }
}
