//! What the window remembers between launches: its bounds, whether the
//! sidebar was open, the page, the open tabs and the open folders.
//! `~/.alkaline/emaki/state/ui.json`, written when any of that changes and again at
//! quit, away from the window's thread (`later`). An unreadable file means
//! defaults, never a refusal to start.

use emaki_core::paths;
use serde::{Deserialize, Serialize};

/// Window bounds in screen pixels, as gpui reports them.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub window: Option<Rect>,
    pub sidebar_open: Option<bool>,
    /// How wide the sidebar was dragged to.
    pub sidebar_w: Option<f32>,
    /// Whether the files panel shows, on every tab, and how wide it was
    /// dragged to. The outline, the layout and the terminal panel are each
    /// tab's and are not kept past a launch (`Workbench::tab_views`).
    pub files_open: Option<bool>,
    pub panel_w: Option<f32>,
    /// How wide the comparison's list of changed files was dragged to.
    pub changes_w: Option<f32>,
    /// How wide the history's column of a commit's files was dragged to.
    pub history_files_w: Option<f32>,
    /// How wide the outline's drawer is.
    pub outline_w: Option<f32>,
    /// The list of branches in the order of their names, not by when
    /// each was last committed to.
    pub branches_by_name: Option<bool>,
    /// The shell terminal at the conversation's right: how wide it was
    /// dragged to.
    pub term_w: Option<f32>,
    /// How wide the file shown beside the conversation was dragged to.
    pub file_w: Option<f32>,
    /// The navigation at the files panel's foot: open or folded to its
    /// head, and how tall it was dragged to. Its names are from when it was
    /// the structure.
    #[serde(rename = "file_structure_open")]
    pub file_nav_open: Option<bool>,
    #[serde(rename = "file_structure_h")]
    pub file_nav_h: Option<f32>,
    /// How the file's panes were left: the panel beside a text, the rows of
    /// tools, a Word document's rulers, a deck's notes.
    pub file_tools: file_view::Kept,
    /// The agent a new session is begun with, and what a new Codex
    /// session starts in: its mode, model and effort.
    pub new_agent: Option<String>,
    pub codex_next: Option<[String; 3]>,
    /// The mode in `codex_next` was picked. Before 0.8.3 `workspace` was kept
    /// for Codex as it is set up too: kept from then, it is read as none.
    #[serde(default)]
    pub codex_mode_told: bool,
    /// And what a new Antigravity CLI session starts in.
    #[serde(default)]
    pub agy_next: Option<[String; 3]>,
    /// The mode in `agy_next` is one its sessions start in. Before 0.8.3
    /// `default` was kept and never told to the CLI, which started in auto:
    /// kept from then, it is read as that.
    #[serde(default)]
    pub agy_mode_told: bool,
    /// The mode each session of its was left in, where it is not auto.
    #[serde(default)]
    pub agy_modes: std::collections::BTreeMap<String, String>,
    /// And of Pi's and each harness's built on it, by its id.
    pub pi_next: std::collections::BTreeMap<String, [String; 3]>,
    /// The modes Claude Code's ⇧Tab goes round, as last seen to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_cycle: Option<Vec<String>>,
    /// `sessions`, `session` or `new`.
    pub page: String,
    /// Session keys (`<agent>:<id>`) with a tab, in tab order.
    pub tabs: Vec<String>,
    /// The tab that was showing, when the page was a session.
    pub active: Option<String>,
    /// The sidebar's folders showing their sessions; absent until one
    /// has been opened or closed.
    pub folders_open: Option<Vec<String>>,
    /// The folders that had a live session as the window last saw them,
    /// and those of them it opened for that and the person has not
    /// touched since: a launch goes on from these, so a folder the person
    /// shut stays shut though its session is still live.
    pub folders_live: Vec<String>,
    pub folders_auto: Vec<String>,
    /// The projects pinned to the head of the sidebar's list, in the
    /// order they stand there.
    pub pinned: Vec<String>,
    /// The projects put out of the sidebar's list, under "Hidden" at
    /// its foot.
    pub hidden: Vec<String>,
    /// The file panel's Places as the person made them, a computer's
    /// under its id ("" for this one); a computer absent has its own.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub panel_places: std::collections::BTreeMap<String, Vec<String>>,
    /// The computers whose Places were given Desktop and Downloads, once.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub panel_given: std::collections::BTreeSet<String>,
    /// What the file panel's lists go by, and which way.
    pub panel_order: file_browser::Order,
    /// The file panel's columns as dragged: Name (none fits it to the
    /// names), Size and Date Modified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_cols: Option<(Option<f32>, f32, f32)>,
    /// How the file panel shows a folder (`columns`, `icons`); none for
    /// its list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_view: Option<String>,
    /// The computer the sidebar shows, a saved device's id; none for
    /// this one. A launch opens on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side_place: Option<String>,
    /// The projects taken off the home page's recent ones, each by its
    /// folder with when (seconds since 1970): one is back once a session
    /// of it is newer.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub home_gone: std::collections::BTreeMap<String, f64>,
    /// The newest page published in a session that the person has seen on
    /// its card, by the session's id, and when this began to be kept:
    /// what was published before that is not new.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub artifacts_seen: std::collections::BTreeMap<String, String>,
    pub artifacts_from: Option<String>,
}

/// A panel beside another app remembers its own, a host and a folder
/// each: it runs beside the person's Emaki, and its tabs are not that
/// one's. The folder's path is in the name as a number, the same at every
/// launch.
fn file() -> std::path::PathBuf {
    paths::state_dir().join(match crate::beside::app() {
        Some(app) => {
            let folder = crate::beside::folder().unwrap_or_default();
            let n = folder.as_os_str().as_encoded_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
            format!("beside-{app}-{n:016x}.json")
        }
        None => "ui.json".into(),
    })
}

impl UiState {
    pub fn load() -> Self {
        let file = file();
        crate::later::now(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_else(|| paths::read_as(&file))
    }

    pub fn save(&self) {
        if let Ok(v) = serde_json::to_value(self) {
            crate::later::write(file(), v);
        }
    }
}
