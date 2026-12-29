//! The background engine. No gpui here: threads, channels and the core.
//!
//! One scanner thread walks every agent, archives what it finds (copy first),
//! and hands the index to the window. A watcher wakes it early when a
//! transcript changes. A search thread keeps the FTS index in step. Drivers
//! (headless Claude Code children) live here too, so the window only ever
//! sees events.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use emaki_core::adapters;
use emaki_core::archive;
use emaki_core::config::Config;
use emaki_core::driver::{self, Drive};
use emaki_core::explain::Explainer;
use emaki_core::model::AgentId;
use emaki_core::options::Options;
use emaki_core::peer::{self, Peer};
use emaki_core::pty::Pty;
use emaki_core::search::{self, SearchIndex};
use emaki_core::transcript::SessionRef;
use emaki_core::update::{self, UpdateState};
use emaki_core::watcher::Watcher;

use crate::i18n::{t, tf};

/// A process behind a transcript is assumed for this long after its last write
/// when nothing else says so.
pub const LIVE_GRACE_S: f64 = 600.0;
/// The same for a Claude Code session whose transcript reads as working:
/// see `Hub::is_live`.
const WORKING_GRACE_S: f64 = 90.0;
/// How long a session still at work goes between two copies into the
/// archive. One whose turn is over is copied at once; this is for a turn
/// that runs on. The archive is for a file the agent deletes or rewrites,
/// which it does not do to one it is writing, so a copy every few seconds
/// bought nothing.
const ARCHIVE_EVERY: Duration = Duration::from_secs(300);
/// How often the sessions are listed with nothing said of a write: what the
/// system does not tell of (an agent's first session, a folder on another
/// machine's disk) is found by then.
const LIST_EVERY: Duration = Duration::from_secs(20);
/// How often the copies the agents no longer have are looked over for
/// packing, after the look at launch.
const PACK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// How often the trash is looked over for sessions past their days.
const PURGE_EVERY: Duration = Duration::from_secs(3600);
/// A message that has not reached the prompt in this long says what
/// holds it, once the screen has stood still that long.
const HELD_AFTER: Duration = Duration::from_millis(1200);
const HELD_STILL: Duration = Duration::from_millis(300);
/// What is in the prompt has stopped changing for this long: Claude Code
/// has taken in all of a paste. It is not waited on for ever.
const PROMPT_STILL: Duration = Duration::from_millis(220);
const PROMPT_STILL_MOST: Duration = Duration::from_secs(4);
/// The longest an input on the screen of a CLI that does not say it is
/// up is waited on (`cli::up_on_screen`).
const UP_MOST: Duration = Duration::from_secs(4);
/// An agent whose screen has shown its input this long has ended its turn,
/// though a row of it was written since the working line went.
const SCREEN_AT_REST: Duration = Duration::from_millis(900);
/// How long after its last write a Codex session none of our terminals is
/// on is watched by itself, in seconds (`watcher::Held`).
const HELD_OPEN_FOR: f64 = 3600.0;
/// How many times a list's command is typed into a CLI that refuses it as
/// it starts.
const REFUSED_TRIES: usize = 30;
/// Return is looked at for this long, and pressed this many times in all.
const RETURN_LOOK: Duration = Duration::from_millis(1500);
const RETURN_TRIES: usize = 3;

pub enum HubEvent {
    Index(Vec<SessionRef>),
    /// The sessions' folders that are gone (`moves::survey`), sent when
    /// that changes.
    Folders(emaki_core::moves::Survey),
    /// Folders found where they went and kept as moved, old path and new:
    /// their sessions are listed there from the index after this.
    Relocated(Vec<(String, String)>),
    /// How a remote's link stands (`emaki_core::remote::Link`).
    Remote(String, emaki_core::remote::LinkStatus),
    /// A remote kept twice was made one: the one that stays, and the one
    /// that went with where it stood in the list
    /// (`emaki_core::remote::join_same`).
    RemoteJoined(String, usize, emaki_core::remote::Remote),
    Changed(PathBuf),
    /// An agent built here was made, changed or taken away
    /// (`emaki_core::workshop`).
    Built,
    DriverStarted { session_id: String },
    /// A command typed into an agent's CLI was answered there
    /// (`Hub::command_in_terminal`).
    Answered { session_id: String, command: String },
    /// A mode picked in the window that the agent's CLI is in now, where
    /// its screen does not name it (`Hub::codex_mode`).
    ModeSet { session_id: String, mode: String },
    /// A new session's agent gave it an id of its own: what the window
    /// began under `from` is the session `to`.
    Adopted { agent: AgentId, from: String, to: String },
    /// The Claude Code in a hidden terminal of ours went on to another
    /// session (`/clear`, `/resume`): the terminal that was `from`'s is
    /// `to`'s, and `from` is a session with nothing behind it.
    Moved { from: String, to: String },
    DriverFailed { session_id: String, error: String },
    Driver { session_id: String, event: driver::Event },
    /// A message left through `via` ("driver" or "inbox").
    Sent { session_id: String, queued: bool, error: String },
    /// One line for the status row: what a background request came back with.
    Note(String),
    /// The same of a file, said over it where it shows.
    FileNote(String),
    /// An explanation landed for a tool call (empty when the model had
    /// nothing usable to say).
    Explained { call_id: String, text: String },
    /// The update check, the download and the install, as they go.
    Update(UpdateEvent),
    /// The tokens every session used, as they are counted.
    Tokens(Arc<emaki_core::usage::Book>),
    /// A folder's commands are in (`commands_for` answers now), and with
    /// them what the agent offers (`options_for`).
    Commands,
    /// A terminal's status line ran for this session and left what it was
    /// handed (`state/context/<session>.json`): the model, the effort or
    /// the mode there may have changed.
    Context(String),
    /// The screen of this session's hidden terminal changed.
    Screen(String),
    /// A message waits on this session's hidden terminal, which is
    /// showing something that is not its prompt: the person has to see it.
    TerminalNeeded(String),
    /// What keeps a message from this session's prompt, or that nothing
    /// does any more.
    Held { session_id: String, held: Option<driver::Held> },
    /// A `/rename` was typed into the session's hidden terminal, or was
    /// not, and why. The name is the session's only once its transcript
    /// says so.
    Renamed { session_id: String, error: String },
    /// The hidden terminal was taken to the rewind's question for a
    /// message (`rewind_in_terminal`), or could not be.
    RewindAsked { session_id: String, error: String },
}


#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Checking,
    UpToDate { latest: String },
    Available { latest: String },
    CheckFailed(String),
    Downloading { done: u64, total: Option<u64> },
    /// The installer is here, and waits to be put in place
    /// (`apply_update`).
    Fetched(PathBuf),
    Installing,
    /// The new app is running (or its installer is up); the window quits.
    Relaunch,
    InstallFailed(String),
}

pub struct Hub {
    /// Where events go: the window's. One hub serves the app while it
    /// runs, and a window opened again after the last was closed takes
    /// the events from then on (`attach`).
    tx: Arc<Mutex<UnboundedSender<HubEvent>>>,
    wake: Mutex<mpsc::Sender<()>>,
    /// What the scanner's next pass is for: a whole listing asked for, and
    /// the files the watcher says were written.
    asked: std::sync::atomic::AtomicBool,
    written: Mutex<HashSet<PathBuf>>,
    /// Look for where gone folders went at the next scan, whether or not
    /// the folders the sessions name changed (`look_for_moves`).
    look_again: std::sync::atomic::AtomicBool,
    search_tx: Mutex<mpsc::Sender<Vec<SessionRef>>>,
    drivers: Mutex<HashMap<String, Arc<dyn Drive>>>,
    /// Sessions a driver is being started on for a setting.
    starting: Mutex<HashSet<String>>,
    /// The terminals of our own, with no window, each running an
    /// agent's CLI on one session (`emaki_core::pty`, `emaki_core::cli`):
    /// the session itself, which the rendered layout types into and the
    /// CLI layout draws.
    terminals: Mutex<HashMap<String, Arc<Pty>>>,
    /// Each terminal's CLI by its process: the agent, and for an agent
    /// that keeps no registry of its own the record its screen gives
    /// (`cli_records`).
    clis: Mutex<HashMap<i32, CliTerm>>,
    /// The CLIs whose panel over the input is open for a moment by us,
    /// to read what it says (`peek_note`): not a question for the person.
    peeking: Mutex<HashSet<i32>>,
    /// The session showing in the window: its hidden terminal is kept
    /// for as long as it shows, however idle.
    showing: Mutex<Option<String>>,
    /// Hidden terminals whose child went away by itself, with the last
    /// thing on its screen: said once to whoever is looking.
    lost: Mutex<HashMap<String, String>>,
    /// The sessions whose hidden terminal is being typed into now.
    typing: Mutex<Vec<(u64, String)>>,
    /// The sessions whose terminal went on to another, and that one: what
    /// was sent to one before it had its name goes where its terminal is.
    moved: Mutex<HashMap<String, String>>,
    /// The mode an Antigravity CLI session was left in, where it is not
    /// the CLI's own (`leave_in_mode`).
    left_in: Mutex<HashMap<String, String>>,
    /// Sessions whose driver exited; a fresh mtime alone must not count as a
    /// process for them.
    ended: Mutex<HashMap<String, Instant>>,
    /// What started a registered process that is not ours (no parent,
    /// another Emaki, a terminal), by its pid, and when that was asked
    /// (`peer::parents_of`).
    adrift: Mutex<HashMap<i32, (peer::Parent, Instant)>>,
    /// Sessions whose hidden terminal is on its way: the Claude Code
    /// left adrift on it being ended first, off the window's thread.
    terminals_starting: Mutex<HashSet<String>>,
    /// The hidden terminals whose Claude Code runs on another computer,
    /// by the pid of their `ssh` here: which computer.
    remote_terminals: Mutex<HashMap<i32, String>>,
    /// Claude Code's own session registry: every terminal session with an
    /// inbox, refreshed on each scan.
    peers: Mutex<HashMap<String, Peer>>,
    /// What last went to each session's inbox, as it was sent, and when:
    /// the same words again inside Claude Code's window go as a repeat
    /// (`peer::send`).
    inbox_last: Mutex<HashMap<String, (String, std::time::Instant)>>,
    pub cfg: RwLock<Config>,
    /// The slash commands known in each folder asked about, for the list
    /// over the composer on a session no driver of ours is behind; an
    /// empty entry is a folder being asked about now.
    commands: Mutex<HashMap<(AgentId, String), Vec<driver::CommandInfo>>>,
    /// The agents' folders of sessions being watched.
    watched: Mutex<Vec<PathBuf>>,
    /// The sessions a CLI may be writing with their file held open.
    held_open: Option<emaki_core::watcher::Held>,
    /// What each agent said a session can be set to (its modes, models
    /// and effort levels), by folder as each is asked; under the empty
    /// folder, the last answer from anywhere, which at launch is the one
    /// kept from the last run.
    options: Mutex<HashMap<(AgentId, String), Options>>,
    /// Plain-English lines for opaque tool calls, asked of a small model
    /// on a thread; a permission card asks on arrival, a tool card on click.
    pub explainer: Arc<Explainer>,
    /// Each remote's link, copying its sessions as they are written
    /// (`emaki_core::remote`), by the remote's id.
    links: Mutex<HashMap<String, Arc<emaki_core::remote::Link>>>,
    /// What was last said of the things told only when they change, for a
    /// window opened after (`attach`).
    standing: Mutex<Standing>,
}

/// What stands now of what a window is told only when it changes. A
/// window opened again missed it, and drew a connected computer as
/// Connecting… until it was disconnected and connected by hand.
#[derive(Default)]
struct Standing {
    /// How each remote's link stands, by the remote's id, for as long as
    /// it has a link.
    links: HashMap<String, emaki_core::remote::LinkStatus>,
    /// The folders moved and gone.
    folders: Option<emaki_core::moves::Survey>,
    tokens: Option<Arc<emaki_core::usage::Book>>,
}

impl Hub {
    pub fn start(cfg: Config) -> (Arc<Hub>, UnboundedReceiver<HubEvent>) {
        let (tx, rx) = unbounded();
        let tx = Arc::new(Mutex::new(tx));
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let (search_tx, search_rx) = mpsc::channel::<Vec<SessionRef>>();
        let etx = Arc::clone(&tx);
        let explainer = Explainer::new(
            cfg.explain.clone(),
            Arc::new(move |call_id: &str, text: &str| {
                let _ = etx.lock().unwrap_or_else(|e| e.into_inner()).unbounded_send(HubEvent::Explained { call_id: call_id.to_string(), text: text.to_string() });
            }),
        );
        let hub = Arc::new(Hub {
            tx,
            wake: Mutex::new(wake_tx),
            asked: std::sync::atomic::AtomicBool::new(true),
            written: Mutex::new(HashSet::new()),
            look_again: std::sync::atomic::AtomicBool::new(false),
            search_tx: Mutex::new(search_tx),
            starting: Mutex::new(HashSet::new()),
            drivers: Mutex::new(HashMap::new()),
            terminals: Mutex::new(HashMap::new()),
            clis: Mutex::new(HashMap::new()),
            peeking: Mutex::new(HashSet::new()),
            showing: Mutex::new(None),
            lost: Mutex::new(HashMap::new()),
            typing: Mutex::new(Vec::new()),
            moved: Mutex::new(HashMap::new()),
            left_in: Mutex::new(HashMap::new()),
            ended: Mutex::new(HashMap::new()),
            adrift: Mutex::new(HashMap::new()),
            terminals_starting: Mutex::new(HashSet::new()),
            remote_terminals: Mutex::new(HashMap::new()),
            peers: Mutex::new(HashMap::new()),
            inbox_last: Mutex::new(HashMap::new()),
            cfg: RwLock::new(cfg),
            commands: Mutex::new(HashMap::new()),
            watched: Mutex::new(Vec::new()),
            held_open: emaki_core::watcher::Held::new(),
            options: Mutex::new(AgentId::all().into_iter().map(|a| ((a, String::new()), Options::cached(a))).filter(|(_, o)| !o.is_empty()).collect()),
            explainer,
            links: Mutex::new(HashMap::new()),
            standing: Mutex::default(),
        });
        let _ = emaki_core::paths::ensure_dirs();
        // Claude Code's status line is ours from the first launch on; the
        // limits row under the composer reads what it leaves.
        if let Err(e) = emaki_core::statusline::ensure() {
            eprintln!("emaki: could not install the status line: {e}");
        }
        thread::spawn(emaki_core::codex::learn_release);
        let told = Arc::downgrade(&hub);
        emaki_core::remote_files::on_trouble(move |trouble| {
            if let Some(hub) = told.upgrade() {
                hub.send(HubEvent::FileNote(trouble_words(&trouble)));
            }
        });
        hub.spawn_scanner(wake_rx);
        hub.spawn_search(search_rx);
        hub.spawn_watcher();
        hub.link_remotes();
        (hub, rx)
    }

    /// A link for each remote in Settings, and none for one removed:
    /// at launch, and whenever the remotes change.
    pub fn link_remotes(self: &Arc<Self>) {
        let remotes = emaki_core::remote::remotes();
        let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
        // A link for each remote kept and connected, none for one removed
        // or disconnected.
        let remotes: Vec<emaki_core::remote::Remote> = remotes.into_iter().filter(|d| !d.off).collect();
        links.retain(|id, link| {
            let keep = remotes.iter().any(|d| d.id == *id && *d == link.remote);
            if !keep {
                link.stop();
                self.standing.lock().unwrap_or_else(|e| e.into_inner()).links.remove(id);
            }
            keep
        });
        for d in remotes {
            if links.contains_key(&d.id) {
                continue;
            }
            let (status_hub, changed_hub) = (Arc::downgrade(self), Arc::downgrade(self));
            let link = emaki_core::remote::Link::start(
                d.clone(),
                Arc::new(move |id: &str, st: emaki_core::remote::LinkStatus| {
                    if let Some(h) = status_hub.upgrade() {
                        // One computer kept twice, each by a way of its
                        // own, is made one once it answers; the links
                        // follow the remotes as they are now.
                        let up = st.state == emaki_core::remote::LinkState::Connected;
                        let joined = if up { st.probe.as_ref().and_then(|p| emaki_core::remote::join_same(id, p)) } else { None };
                        let came = {
                            let mut standing = h.standing.lock().unwrap_or_else(|e| e.into_inner());
                            let was = standing.links.insert(id.to_string(), st.clone());
                            h.send(HubEvent::Remote(id.to_string(), st));
                            up && was.is_none_or(|w| w.state != emaki_core::remote::LinkState::Connected)
                        };
                        // Up, it is asked at the next pass which of its
                        // folders are gone.
                        if came {
                            h.refresh();
                        }
                        if let Some((kept, at, gone)) = joined {
                            h.send(HubEvent::RemoteJoined(kept, at, gone));
                            h.link_remotes();
                            h.refresh();
                        }
                    }
                }),
                Arc::new(move || {
                    if let Some(h) = changed_hub.upgrade() {
                        h.refresh();
                    }
                }),
            );
            links.insert(d.id.clone(), link);
        }
    }

    /// Try a remote's link again now.
    pub fn retry_remote(&self, id: &str) {
        if let Some(l) = self.links.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            l.retry();
        }
    }

    fn send(&self, ev: HubEvent) {
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).unbounded_send(ev);
    }

    /// A window opened again takes the hub's events, with the settings
    /// as they are now, and a pass of the index follows at once. What
    /// went on while no window was open went on here: the hidden
    /// terminals, the drivers, the turns they run. What is told only when
    /// it changes is told first, as it stands (`Standing`), under the lock
    /// each change of it is said under, so none falls between the two.
    pub fn attach(&self, cfg: Config) -> UnboundedReceiver<HubEvent> {
        let (tx, rx) = unbounded();
        {
            let standing = self.standing.lock().unwrap_or_else(|e| e.into_inner());
            *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = tx;
            for (id, st) in &standing.links {
                self.send(HubEvent::Remote(id.clone(), st.clone()));
            }
            if let Some(survey) = &standing.folders {
                self.send(HubEvent::Folders(survey.clone()));
            }
            if let Some(book) = &standing.tokens {
                self.send(HubEvent::Tokens(book.clone()));
            }
        }
        *self.cfg.write().unwrap_or_else(|e| e.into_inner()) = cfg;
        self.refresh();
        rx
    }

    pub fn refresh(&self) {
        self.asked.store(true, std::sync::atomic::Ordering::Release);
        self.wake_scanner();
    }

    fn wake_scanner(&self) {
        if let Ok(w) = self.wake.lock() {
            let _ = w.send(());
        }
    }

    /// The watcher says this was written: a pass for it, which reads the one
    /// session where it is one's (`claude::written`). An agent at work
    /// writes several times a second.
    fn wrote(&self, path: PathBuf) {
        self.written.lock().unwrap().insert(path);
        self.wake_scanner();
    }

    /// Look for where gone folders went now: a session whose folder is
    /// gone was opened, and its folder may have moved since the last look.
    pub fn look_for_moves(&self) {
        self.look_again.store(true, std::sync::atomic::Ordering::Relaxed);
        self.refresh();
    }

    fn spawn_scanner(self: &Arc<Self>, wake_rx: mpsc::Receiver<()>) {
        let hub = Arc::clone(self);
        thread::Builder::new()
            .name("emaki-scan".into())
            .spawn(move || {
                let mut last_sig: Vec<(String, u64, f64)> = Vec::new();
                let mut last_folders: Option<std::collections::BTreeSet<String>> = None;
                // This computer's folders as last surveyed, and of each
                // remote, the folders its sessions name as it was last
                // asked of them and which of those were gone.
                let mut local_survey = emaki_core::moves::Survey::default();
                let mut remote_gone: HashMap<String, (std::collections::BTreeSet<String>, std::collections::HashSet<String>)> = HashMap::new();
                // What of each session the archive has, by its size and
                // time, and when it was taken.
                let mut taken: HashMap<String, (u64, f64, Instant)> = HashMap::new();
                let mut packed_at: Option<Instant> = None;
                let mut purged_at: Option<Instant> = None;
                // The sessions as last listed, when, and of which agents;
                // and what the window was last told, with who was behind
                // them then.
                let mut listed: Option<(Instant, Vec<String>, Vec<SessionRef>)> = None;
                let mut told: Option<(Vec<SessionRef>, HashMap<String, Peer>)> = None;
                // This build's guide to building an agent, where any can
                // read it.
                if let Err(e) = emaki_core::workshop::write_guide() {
                    eprintln!("emaki: the guide to building an agent: {e}");
                }
                loop {
                    let (interval, agents) = {
                        let cfg = hub.cfg.read().unwrap();
                        (cfg.scan_interval_ms, cfg.agents.clone())
                    };
                    // The registry first, the transcripts after: an idle
                    // read before the rows it follows would settle a turn
                    // that ended by itself as a stopped one.
                    hub.refresh_peers();
                    if emaki_core::harness::look() {
                        hub.send(HubEvent::Built);
                    }
                    // With nothing written since, they are as they were, and
                    // after a write all but that one are: the watcher says
                    // of each. With a session at work they are all looked at
                    // each time all the same, for one whose end nothing is
                    // written of.
                    let at_rest = |refs: &[SessionRef]| {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                        !refs.iter().any(|r| r.state.phase == emaki_core::build::Phase::Working && (now - r.active < WORKING_GRACE_S || hub.peer_for(&r.session_id).is_some()))
                    };
                    let written = std::mem::take(&mut *hub.written.lock().unwrap());
                    let asked = hub.asked.swap(false, std::sync::atomic::Ordering::AcqRel);
                    let kept = match &mut listed {
                        Some((at, of, refs)) if !asked && at.elapsed() < LIST_EVERY && *of == agents => {
                            let known = if written.is_empty() { at_rest(refs) } else { written.iter().all(|path| adapters::claude::written(refs, path)) };
                            known.then(|| refs.clone())
                        }
                        _ => None,
                    };
                    let (same_folders, still) = (kept.is_some(), kept.is_some() && written.is_empty());
                    let mut refs = kept.unwrap_or_else(|| {
                        let refs = adapters::index_all(200, &agents);
                        listed = Some((Instant::now(), agents.clone(), refs.clone()));
                        refs
                    });
                    hub.settle_stopped(&mut refs);
                    // Where gone folders went is looked for at launch, when
                    // the folders the sessions name change (a session begun
                    // in a folder renamed is how a rename shows), and when
                    // the window asks; never by the clock. What is found is
                    // kept and the sessions listed there, and what moved is
                    // looked at once more, for a folder that move says of.
                    let folders_now = |refs: &[SessionRef]| -> std::collections::BTreeSet<String> {
                        refs.iter().filter(|r| !r.is_remote()).map(|r| r.folder().to_string()).filter(|f| !f.is_empty() && !emaki_core::paths::is_temp_dir(f)).collect()
                    };
                    let asked = hub.look_again.swap(false, std::sync::atomic::Ordering::Relaxed);
                    let mut folders = if same_folders && !asked { Default::default() } else { folders_now(&refs) };
                    if asked || !same_folders && last_folders.as_ref() != Some(&folders) {
                        let mut survey = emaki_core::moves::survey(folders.iter().map(String::as_str));
                        for _ in 0..3 {
                            let found: Vec<(String, String)> = survey.to.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
                            let moved: Vec<(String, String)> = found
                                .into_iter()
                                .filter(|(from, to)| match emaki_core::moves::record(from, to) {
                                    Ok(()) => true,
                                    Err(e) => {
                                        eprintln!("emaki: the move of {from} to {to} could not be kept: {e}");
                                        false
                                    }
                                })
                                .collect();
                            if moved.is_empty() {
                                break;
                            }
                            refs = adapters::index_all(200, &agents);
                            hub.settle_stopped(&mut refs);
                            listed = None;
                            hub.send(HubEvent::Relocated(moved));
                            folders = folders_now(&refs);
                            survey = emaki_core::moves::survey(folders.iter().map(String::as_str));
                        }
                        last_folders = Some(folders);
                        local_survey = survey;
                    }
                    // A remote's folders are asked of it while its link is
                    // up, when those its sessions name change: left out,
                    // a project's old folder there stood beside the one it
                    // moved to as if both were there, and the two were
                    // named apart by the folders they are in.
                    let connected: HashSet<String> = hub.standing.lock().unwrap_or_else(|e| e.into_inner()).links.iter().filter(|(_, s)| s.state == emaki_core::remote::LinkState::Connected).map(|(id, _)| id.clone()).collect();
                    let mut of_remote: HashMap<String, std::collections::BTreeSet<String>> = HashMap::new();
                    for r in refs.iter().filter(|r| r.is_remote() && !emaki_core::paths::is_temp_dir(r.folder())) {
                        if let Some((id, _)) = emaki_core::remote::split(r.folder()).filter(|(id, _)| connected.contains(*id)) {
                            of_remote.entry(id.to_string()).or_default().insert(r.folder().to_string());
                        }
                    }
                    for (id, set) in of_remote {
                        if asked || remote_gone.get(&id).map(|(s, _)| s) != Some(&set) {
                            if let Ok(gone) = emaki_core::remote::gone_folders(&id, &set) {
                                remote_gone.insert(id, (set, gone));
                            }
                        }
                    }
                    let mut survey = local_survey.clone();
                    survey.gone.extend(remote_gone.values().flat_map(|(_, gone)| gone.iter().cloned()));
                    {
                        let mut standing = hub.standing.lock().unwrap_or_else(|e| e.into_inner());
                        if standing.folders.as_ref() != Some(&survey) {
                            standing.folders = Some(survey.clone());
                            hub.send(HubEvent::Folders(survey));
                        }
                    }
                    if let Some(held) = &hub.held_open {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                        held.keep(&refs.iter().filter(|r| r.agent == AgentId::Codex && !r.is_remote() && (now - r.mtime < HELD_OPEN_FOR || hub.terminal_for(&r.session_id).is_some())).map(|r| PathBuf::from(&r.path)).collect());
                    }
                    // The window draws the board from this: each time they
                    // were listed, when who is behind them is not as it was
                    // told, and for the clocks of a turn while one runs.
                    let peers = hub.peers.lock().unwrap().clone();
                    let resting = peers.values().all(|p| matches!(p.status.as_str(), "idle" | ""));
                    let as_told = still && resting && told.as_ref().is_some_and(|(r, p)| *r == refs && *p == peers);
                    if !as_told {
                        hub.send(HubEvent::Index(refs.clone()));
                        told = Some((refs.clone(), peers));
                    }
                    // Copy first, render second: at launch every session,
                    // after that a session when it has changed and its
                    // turn is over, and one still at work now and then.
                    // The counts are bookkeeping and go nowhere the
                    // person looks.
                    let due: Vec<SessionRef> = refs
                        .iter()
                        .filter(|r| !as_told && !r.kept && !r.is_remote())
                        .filter(|r| match taken.get(&format!("{}:{}", r.agent.as_str(), r.session_id)) {
                            None => true,
                            Some((size, mtime, _)) if *size == r.size && *mtime == r.mtime => false,
                            Some((_, _, at)) => r.state.phase != emaki_core::build::Phase::Working || at.elapsed() >= ARCHIVE_EVERY,
                        })
                        .cloned()
                        .collect();
                    if !due.is_empty() {
                        let _ = archive::sweep(&due);
                        for r in &due {
                            taken.insert(format!("{}:{}", r.agent.as_str(), r.session_id), (r.size, r.mtime, Instant::now()));
                        }
                    }
                    // The copies the agents no longer have are packed, in
                    // their own time: once after launch, then a few times
                    // a day.
                    if packed_at.is_none_or(|at| at.elapsed() >= PACK_EVERY) {
                        packed_at = Some(Instant::now());
                        let stale: Vec<SessionRef> = refs.iter().filter(|r| r.kept).cloned().collect();
                        let _ = thread::Builder::new().name("emaki-pack".into()).spawn(move || {
                            let _ = archive::pack_stale(&stale);
                        });
                    }
                    // The sessions deleted thirty days ago go for good:
                    // once after launch, then every hour.
                    if purged_at.is_none_or(|at| at.elapsed() >= PURGE_EVERY) {
                        purged_at = Some(Instant::now());
                        let _ = thread::Builder::new().name("emaki-purge".into()).spawn(emaki_core::trash::purge_due);
                    }
                    if !as_told {
                        let sig: Vec<(String, u64, f64)> = refs.iter().map(|r| (format!("{}:{}", r.agent.as_str(), r.session_id), r.size, r.mtime)).collect();
                        if sig != last_sig {
                            if let Ok(s) = hub.search_tx.lock() {
                                let _ = s.send(refs.clone());
                            }
                            last_sig = sig;
                        }
                    }
                    hub.reap_drivers();
                    hub.reap_terminals(&refs);
                    match wake_rx.recv_timeout(Duration::from_millis(interval.max(500))) {
                        Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    // Coalesce a burst of wakeups.
                    while wake_rx.try_recv().is_ok() {}
                }
            })
            .ok();
    }

    fn spawn_search(self: &Arc<Self>, rx: mpsc::Receiver<Vec<SessionRef>>) {
        let hub = Arc::clone(self);
        thread::Builder::new()
            .name("emaki-search".into())
            .spawn(move || {
                let Ok(mut index) = SearchIndex::open() else { return };
                // The tokens are counted on the same news, and first: only
                // what is new in a file is read for them, however busy its
                // session is.
                let mut usage = emaki_core::usage::Usage::open().ok();
                let told = |book: &emaki_core::usage::Book| {
                    let book = Arc::new(book.clone());
                    let mut standing = hub.standing.lock().unwrap_or_else(|e| e.into_inner());
                    standing.tokens = Some(book.clone());
                    hub.send(HubEvent::Tokens(book));
                };
                if let Some(u) = &usage {
                    told(u.book());
                }
                // A session still being written waits its turn
                // (`SearchIndex::sync_paced`); while one waits, the index
                // looks again every few seconds with no new request.
                let mut refs: Vec<SessionRef> = Vec::new();
                let mut waiting = false;
                // The same of what was counted and is not written down yet
                // (`Usage::settle`).
                let mut counted = false;
                loop {
                    let got = if waiting || counted {
                        match rx.recv_timeout(Duration::from_secs(5)) {
                            Ok(newest) => Some(newest),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(newest) => Some(newest),
                            Err(_) => break,
                        }
                    };
                    let news = got.is_some();
                    if let Some(newest) = got {
                        refs = newest;
                    }
                    // Only the newest request matters.
                    while let Ok(newer) = rx.try_recv() {
                        refs = newer;
                    }
                    if let Some(u) = usage.as_mut() {
                        if news && u.sync(&refs) {
                            told(u.book());
                        }
                        counted = u.settle();
                    }
                    if !news && !waiting {
                        continue;
                    }
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.);
                    waiting = index.sync_paced(&refs, now).deferred > 0;
                }
            })
            .ok();
    }

    fn spawn_watcher(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        if self.held_open.is_some() {
            let _ = thread::Builder::new().name("emaki-held".into()).spawn(move || {
                while let Some(held) = &hub.held_open {
                    for path in held.wait() {
                        hub.send(HubEvent::Changed(path));
                    }
                    hub.refresh();
                    // What is written meanwhile is told at the next wait.
                    thread::sleep(Duration::from_millis(250));
                }
            });
        }
        let hub = Arc::clone(self);
        thread::Builder::new()
            .name("emaki-watch".into())
            .spawn(move || {
                let mut roots: Vec<PathBuf> = Vec::new();
                for a in adapters::all() {
                    roots.extend(a.data_roots());
                }
                *hub.watched.lock().unwrap() = roots.clone();
                // What the status line leaves per session is watched too:
                // a model, an effort or a mode changed in a terminal reruns
                // it, and that file is the only word of it until the next
                // turn. It says nothing about any transcript, so no rescan.
                let context = emaki_core::paths::state_dir().join("context");
                roots.push(context.clone());
                // The remotes' sessions as they are copied in.
                roots.push(emaki_core::remote::mirror_root());
                let Ok(watcher) = Watcher::start(&roots, Duration::from_millis(250)) else { return };
                while let Ok(path) = watcher.events.recv() {
                    if path.starts_with(&context) {
                        if let Some(sid) = path.file_stem().filter(|_| path.extension().is_some_and(|e| e == "json")) {
                            hub.send(HubEvent::Context(sid.to_string_lossy().to_string()));
                        }
                        continue;
                    }
                    hub.send(HubEvent::Changed(path.clone()));
                    hub.wrote(path);
                }
            })
            .ok();
    }

    /// The harnesses the person added changed: what each offers is asked
    /// again, and a folder of sessions not yet watched is.
    pub fn harnesses_changed(self: &Arc<Self>) {
        self.commands.lock().unwrap().retain(|(a, _), _| !matches!(a, AgentId::Pi(_)));
        let added = |a: &AgentId| matches!(a, AgentId::Pi(h) if *h != emaki_core::harness::Harness::PI);
        self.options.lock().unwrap().retain(|(a, _), _| !added(a));
        let roots: Vec<PathBuf> = adapters::all().iter().flat_map(|a| a.data_roots()).filter(|r| r.is_dir() && !self.watched.lock().unwrap().contains(r)).collect();
        if !roots.is_empty() {
            self.watched.lock().unwrap().extend(roots.clone());
            let hub = Arc::clone(self);
            thread::spawn(move || {
                let Ok(watcher) = Watcher::start(&roots, Duration::from_millis(250)) else { return };
                while let Ok(path) = watcher.events.recv() {
                    hub.send(HubEvent::Changed(path));
                    hub.refresh();
                }
            });
        }
        self.refresh();
    }

    // -- presence ---------------------------------------------------------

    pub fn driver_for(&self, session_id: &str) -> Option<Arc<dyn Drive>> {
        self.drivers.lock().unwrap().get(session_id).cloned()
    }

    /// Nothing is behind this session, whatever its file's time says:
    /// one unarchived is dated now, and a turn it was cut off in would
    /// read as one at work.
    pub fn mark_ended(&self, session_id: &str) {
        self.ended.lock().unwrap().insert(session_id.to_string(), Instant::now());
    }

    pub fn has_ended(&self, session_id: &str) -> bool {
        self.ended.lock().unwrap().contains_key(session_id)
    }

    /// A session the registry calls idle is not working, whatever its
    /// transcript's tail reads as: see `TurnState::settle_idle`. One it
    /// calls busy since after its rows is (`TurnState::settle_busy`). Nor is
    /// one whose rows are older than the process behind it: a Claude Code
    /// killed part way through a turn leaves a tail that reads as working,
    /// and the hidden terminal started on it at the next launch is behind
    /// the session some seconds before its record says idle.
    fn settle_stopped(&self, refs: &mut [SessionRef]) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let born: HashMap<String, f64> =
            self.terminals.lock().unwrap().iter().filter(|(_, p)| p.alive()).map(|(sid, p)| (sid.clone(), now - p.age().as_secs_f64())).collect();
        let peers = self.peers.lock().unwrap();
        for r in refs.iter_mut() {
            let since = match peers.get(&r.session_id) {
                // A turn of this process's, its rows perhaps not written
                // yet: working, though they read as the turn before
                // (`/compact` writes nothing until it is over).
                Some(p) if matches!(p.status.as_str(), "busy" | "waiting") && r.agent != AgentId::ClaudeCode => {
                    r.state.settle_at_work();
                    None
                }
                Some(p) if p.status == "busy" => {
                    if p.status_at > 0.0 {
                        r.state.settle_busy(p.status_at);
                    }
                    None
                }
                // Idle by a screen is a reading and no word of the
                // agent's: where the transcript says when a turn is over,
                // it is asked (`cli::writes_turn_ends`).
                Some(p) if p.status == "idle" && !emaki_core::cli::writes_turn_ends(r.agent) => {
                    // A screen is read as it stands now: at rest for a
                    // moment, it is so after every row there is.
                    let at = if r.agent != AgentId::ClaudeCode && now - p.status_at > SCREEN_AT_REST.as_secs_f64() { now } else { p.status_at };
                    Some(at.max(p.started_at))
                }
                Some(p) => Some(p.started_at),
                None => born.get(&r.session_id).copied(),
            };
            if let Some(at) = since.filter(|at| *at > 0.0) {
                r.state.settle_idle(at);
            }
        }
    }

    /// Claude Code's registry: this computer's records, and the record
    /// of each hidden terminal of ours whose Claude Code runs on another
    /// computer, copied from there (`remote::registry_dir`). That one is
    /// found by the pid its script named (`Pty::announced`) and given
    /// the pid of its `ssh` here, so everything that follows a terminal
    /// by its process follows it, and its folder as the remote's.
    fn registry(&self) -> Vec<Peer> {
        let mut all = peer::registry_all();
        let remote: Vec<(i32, i32, String)> = {
            let terminals = self.terminals.lock().unwrap();
            let places = self.remote_terminals.lock().unwrap();
            terminals.values().filter(|p| p.alive()).filter_map(|p| Some((p.pid, p.announced()?, places.get(&p.pid)?.clone()))).collect()
        };
        for (here, there, id) in remote {
            if let Some(p) = peer::records_in(&emaki_core::remote::registry_dir(&id)).into_iter().find(|p| p.pid == there) {
                all.push(Peer { pid: here, cwd: emaki_core::remote::folder(&id, &p.cwd), ..p });
            }
        }
        all.extend(self.cli_records());
        all
    }

    /// The record of each terminal whose agent keeps no registry, as
    /// Claude Code's would read, from its screen: `busy` while its working
    /// line shows, `waiting` while it asks, `idle` at its input, and none
    /// until one of those has been seen (a CLI still starting has not
    /// registered). Its session is the one its CLI named, once a new
    /// session's has been found (`cli::found_session`), so the terminal
    /// follows it there as it follows Claude Code's `/clear`.
    fn cli_records(&self) -> Vec<Peer> {
        let ptys: Vec<(String, Arc<Pty>)> = self.terminals.lock().unwrap().iter().filter(|(_, p)| p.alive()).map(|(s, p)| (s.clone(), Arc::clone(p))).collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let mut out = Vec::new();
        let mut clis = self.clis.lock().unwrap();
        for (sid, pty) in ptys {
            let Some(term) = clis.get_mut(&pty.pid).filter(|t| t.agent != AgentId::ClaudeCode) else { continue };
            let screen = pty.styled();
            let agent = term.agent;
            let peeking = self.peeking.lock().unwrap().contains(&pty.pid);
            // Back in the list the window opened, from a question its choice
            // put and the person said no to: that list is not theirs to
            // answer, and is closed.
            let under = !peeking && term.list_under.as_ref().is_some_and(|(list, _)| emaki_core::cli::dialog_on_screen(agent, &screen).is_some_and(|d| same_list(&d, list)));
            if under && !term.list_under.as_mut().is_some_and(|(_, left)| std::mem::replace(left, true)) {
                pty.write(b"\x1b");
            }
            let status = if peeking {
                term.status.as_str()
            } else if under {
                "idle"
            } else if emaki_core::cli::working_on_screen(agent, &screen).is_some() {
                "busy"
            } else if emaki_core::cli::dialog_on_screen(agent, &screen).is_some() || emaki_core::cli::trust_on_screen(agent, &screen) || matches!(emaki_core::cli::held_on_screen(agent, &screen), driver::Held::Covered(_)) {
                // A question, or a panel over the input (Codex's
                // warnings): the CLI stands on it until the person
                // answers, and the terminal card shows it.
                "waiting"
            } else if emaki_core::cli::prompt_on_screen(agent, &screen).is_some() && (term.ready || emaki_core::cli::up_on_screen(agent, &screen) || now - term.born_at > UP_MOST.as_secs_f64()) {
                term.list_under = None;
                "idle"
            } else {
                term.status.as_str()
            };
            if status != term.status {
                // A turn over is in the lists at the next pass, which this
                // asks for: on the scanner's own clock the working line
                // stayed for seconds after the reply was there.
                if term.status == "busy" {
                    let wake = self.wake.lock().unwrap().clone();
                    thread::spawn(move || {
                        let _ = wake.send(());
                        thread::sleep(SCREEN_AT_REST + Duration::from_millis(100));
                        let _ = wake.send(());
                    });
                }
                term.status = status.to_string();
                term.status_at = now;
            }
            if term.status.is_empty() {
                continue;
            }
            if term.named.is_none() {
                term.named = emaki_core::cli::found_session(agent, pty.pid, &term.cwd, term.born, &term.known);
            }
            out.push(Peer {
                session_id: term.named.clone().unwrap_or(sid),
                pid: pty.pid,
                cwd: term.cwd.clone(),
                kind: "interactive".into(),
                status: term.status.clone(),
                status_at: term.status_at,
                started_at: term.born_at,
                ..Default::default()
            });
        }
        out
    }


    /// Keep the mode a session is in, for when its CLI is started on it
    /// again. Whether that is another than was kept.
    pub fn leave_in_mode(&self, session_id: &str, mode: &str) -> bool {
        let mut left = self.left_in.lock().unwrap();
        if matches!(mode, "" | "auto") {
            return left.remove(session_id).is_some();
        }
        left.insert(session_id.to_string(), mode.to_string()).as_deref() != Some(mode)
    }

    /// Every one kept, for `ui.json`.
    pub fn modes_left(&self) -> std::collections::BTreeMap<String, String> {
        self.left_in.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// Whether the CLI of a session begun here is still coming up or being
    /// set to what was picked for it (`cli::first_steps`): until then its
    /// screen says what it was before.
    pub fn getting_ready(&self, session_id: &str) -> bool {
        let Some(pid) = self.terminal_for(session_id).map(|p| p.pid) else { return self.terminal_starting(session_id) };
        self.clis.lock().unwrap().get(&pid).is_some_and(|t| !t.ready)
    }

    /// The size of a session's context window from the panel its CLI's `/context` opens, read and closed again: the Antigravity CLI says it nowhere else. Only at an empty input with nothing running or asked, in its place among what is typed there, so a message sent meanwhile waits for the panel to be gone. Blocking: off the window's thread. `Err` when it was not the moment, to be asked again.
    pub fn peek_window(&self, sid: &str) -> Result<Option<u64>, ()> {
        use emaki_core::cli;
        let pty = self.terminal_for(sid).ok_or(())?;
        let agent = self.agent_of(pty.pid);
        let ready = |s: &str| cli::prompt_words(agent, s).as_deref() == Some("") && cli::working_on_screen(agent, s).is_none() && cli::dialog_on_screen(agent, s).is_none();
        let turn = self.queue_typing(sid);
        self.wait_turn(turn, sid);
        let mut size = Err(());
        if ready(&pty.styled()) {
            size = Ok(None);
            self.peeking.lock().unwrap().insert(pty.pid);
            if self.type_message_now(sid, "/context", &[], false, true).is_ok() {
                let look = |done: &mut dyn FnMut(&str) -> bool| {
                    for _ in 0..40 {
                        if done(&pty.styled()) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                };
                look(&mut |s| {
                    size = Ok(cli::window_on_screen(agent, s));
                    size != Ok(None)
                });
                pty.write(b"\x1b");
                look(&mut |s| cli::window_on_screen(agent, s).is_none());
            }
            self.peeking.lock().unwrap().remove(&pty.pid);
        }
        self.typing.lock().unwrap().retain(|(t, _)| *t != turn);
        size
    }

    /// What a note says in full where the CLI shows only that there is
    /// one (Codex's "⚠ 1 warning · f2 to view"): the panel its key opens,
    /// read, and closed again by `k`, which keeps it. Only while its input
    /// is empty and nothing runs or asks, and `k` only once the panel is
    /// seen, so nothing is ever typed into the input. Blocking: off the
    /// window's thread. `Err` when it was not the moment, to be asked
    /// again; `Ok(None)` when the panel never came.
    pub fn peek_note(&self, pid: i32) -> Result<Option<driver::ScreenNote>, ()> {
        use emaki_core::cli;
        let pty = self.terminals.lock().unwrap().values().find(|p| p.pid == pid && p.alive()).cloned().ok_or(())?;
        let agent = self.agent_of(pid);
        let ready = |s: &str| cli::prompt_words(agent, s).as_deref() == Some("") && cli::working_on_screen(agent, s).is_none() && cli::dialog_on_screen(agent, s).is_none();
        let screen = pty.styled();
        let keys = cli::notes_on_screen(agent, &screen).into_iter().find_map(|n| n.view).filter(|_| ready(&screen)).ok_or(())?;
        self.peeking.lock().unwrap().insert(pid);
        pty.write(keys.as_bytes());
        let look = || std::thread::sleep(std::time::Duration::from_millis(50));
        let mut seen = None;
        for _ in 0..40 {
            look();
            seen = cli::notes_on_screen(agent, &pty.styled()).into_iter().find(|n| n.view.is_none());
            if seen.is_some() {
                break;
            }
        }
        if seen.is_some() {
            pty.write(b"k");
            for _ in 0..40 {
                look();
                if ready(&pty.styled()) {
                    break;
                }
            }
        }
        self.peeking.lock().unwrap().remove(&pid);
        Ok(seen)
    }

    /// The agent whose CLI is process `pid`, Claude Code's when it is no
    /// terminal of ours.
    pub fn agent_of(&self, pid: i32) -> AgentId {
        self.clis.lock().unwrap().get(&pid).map(|t| t.agent).unwrap_or(AgentId::ClaudeCode)
    }

    /// The registry read again, and which of its processes are adrift
    /// asked of the system (`peer::adrift_of`, a `ps`). Off the window's
    /// thread: the scanner, which does it at every pass and before the
    /// first index reaches the window, so a session can be started on
    /// only once it is known.
    pub fn refresh_peers(&self) {
        self.read_peers(true);
    }

    /// The registry read again for the window's thread, which waits on
    /// no process: whether one is adrift stays as the scanner last
    /// found it, no more than a pass and the ten seconds a pid behind.
    pub fn refresh_registry(&self) {
        self.read_peers(false);
    }

    fn read_peers(&self, ask_adrift: bool) {
        // A session may be in a hidden terminal of ours and in a terminal
        // of the person's at once, which is theirs to do: ours is the
        // record the window keeps.
        let all = self.registry();
        let moved = self.follow_terminals(&all);
        let ours: Vec<i32> = self.terminals.lock().unwrap().values().map(|p| p.pid).collect();
        // Which of the others has no parent: asked of the system, so
        // once a while for each and not on every look.
        // One `ps` for all that are due, and not with the lock held: the
        // window takes it to draw.
        let due: Vec<i32> = {
            let mut adrift = self.adrift.lock().unwrap();
            adrift.retain(|pid, _| all.iter().any(|p| p.pid == *pid));
            all.iter().filter(|p| p.kind == "interactive" && !ours.contains(&p.pid) && adrift.get(&p.pid).is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(10))).map(|p| p.pid).collect()
        };
        if ask_adrift && !due.is_empty() {
            let found = peer::parents_of(&due);
            let now = Instant::now();
            let mut adrift = self.adrift.lock().unwrap();
            for pid in due {
                adrift.insert(pid, (found.get(&pid).copied().unwrap_or(peer::Parent::Terminal), now));
            }
        }
        // Of several records on one session, ours first, then a job of
        // Claude Code's daemon, which runs the turns of a session it took
        // over: a terminal parked on the job (`peer::unpark`) names the
        // same session, and taken first, a window whose own terminal is
        // another view of the job had no record it would accept, and
        // showed neither the turn nor what ran in the background.
        let rank = |p: &Peer| if ours.contains(&p.pid) { 0 } else if !p.job.is_empty() { 1 } else { 2 };
        let mut fresh: HashMap<String, Peer> = HashMap::new();
        for p in all {
            if fresh.get(&p.session_id).is_none_or(|had| rank(&p) < rank(had)) {
                fresh.insert(p.session_id.clone(), p);
            }
        }
        // A process that was registered and no longer is has ended,
        // whatever its transcript's tail reads as: killed part way
        // through a turn, it left a prompt with no reply, which read as
        // working for as long as a recent write is taken for a process.
        let mut peers = self.peers.lock().unwrap();
        let mut ended = self.ended.lock().unwrap();
        for sid in peers.keys().filter(|sid| !fresh.contains_key(*sid)) {
            ended.insert(sid.clone(), Instant::now());
        }
        for sid in fresh.keys() {
            ended.remove(sid);
        }
        *peers = fresh;
        drop((peers, ended));
        for (from, to) in moved {
            self.send(HubEvent::Moved { from, to });
        }
    }

    /// A hidden terminal is kept under the session its Claude Code is
    /// on, and Claude Code can go on to another without ending: `/clear`
    /// begins a new session in the same process, `/resume` takes up an
    /// old one. The registry record of the process says which, so the
    /// terminal is moved to it. Left under the session it was started
    /// on, that session had a terminal with no record, nothing typed
    /// there was read back, and the conversation went dead.
    fn follow_terminals(&self, registry: &[Peer]) -> Vec<(String, String)> {
        let mut terminals = self.terminals.lock().unwrap();
        let mut moved = Vec::new();
        for p in registry.iter().filter(|p| !p.session_id.is_empty()) {
            let Some(from) = terminals.iter().find(|(sid, pty)| pty.pid == p.pid && pty.alive() && **sid != p.session_id).map(|(sid, _)| sid.clone()) else { continue };
            if terminals.contains_key(&p.session_id) {
                continue;
            }
            if let Some(pty) = terminals.remove(&from) {
                terminals.insert(p.session_id.clone(), pty);
                moved.push((from, p.session_id.clone()));
            }
        }
        drop(terminals);
        self.moved.lock().unwrap().extend(moved.iter().cloned());
        let mut showing = self.showing.lock().unwrap();
        for (from, to) in &moved {
            if showing.as_ref() == Some(from) {
                *showing = Some(to.clone());
            }
        }
        moved
    }

    /// The session a hidden terminal is behind now, by its process.
    fn terminal_session(&self, pid: i32) -> Option<String> {
        self.terminals.lock().unwrap().iter().find(|(_, pty)| pty.pid == pid).map(|(sid, _)| sid.clone())
    }

    /// The inbox of a terminal session, if Claude Code has one registered.
    /// The commands known in `cwd`, once read; asking starts the read on a
    /// thread the first time, and `HubEvent::Commands` says when it is in.
    pub fn commands_for(self: &Arc<Self>, agent: AgentId, cwd: &str) -> Option<Vec<driver::CommandInfo>> {
        let key = (agent, cwd.to_string());
        let mut g = self.commands.lock().unwrap();
        if let Some(list) = g.get(&key) {
            return (!list.is_empty()).then(|| list.clone());
        }
        g.insert(key.clone(), Vec::new());
        drop(g);
        let hub = Arc::clone(self);
        let cwd = cwd.to_string();
        thread::spawn(move || {
            let catalog = emaki_core::brief::during(|| adapters::for_agent(agent).catalog(&cwd));
            hub.learn_options(agent, &cwd, catalog.options);
            if catalog.commands.is_empty() {
                // Ask again next time rather than remember a failure.
                hub.commands.lock().unwrap().remove(&key);
                return;
            }
            hub.commands.lock().unwrap().insert(key, catalog.commands);
            hub.send(HubEvent::Commands);
        });
        None
    }

    /// The modes, models and effort levels `agent` offers a session in
    /// `cwd`: what it said for that folder when it has been asked
    /// (`commands_for` asks, and so does starting a driver there), else
    /// what it last said anywhere. Never starts a read, so the composer
    /// can ask on every draw. Empty for an agent that was never heard.
    pub fn options_for(&self, agent: AgentId, cwd: &str) -> Options {
        let g = self.options.lock().unwrap();
        g.get(&(agent, cwd.to_string())).or_else(|| g.get(&(agent, String::new()))).cloned().unwrap_or_default()
    }

    /// Keep what `agent` just said it offers, for this folder, as the
    /// last word from anywhere, and on disk for the next launch. An empty
    /// answer is an agent that did not answer.
    fn learn_options(&self, agent: AgentId, cwd: &str, options: Options) {
        if options.is_empty() {
            return;
        }
        {
            let mut g = self.options.lock().unwrap();
            g.insert((agent, cwd.to_string()), options.clone());
            // Another computer's settings are no other folder's.
            let mut anywhere = options.clone();
            if emaki_core::remote::is_remote(cwd) {
                anywhere.default_mode.clear();
            }
            g.insert((agent, String::new()), anywhere);
        }
        options.remember(agent);
        self.send(HubEvent::Commands);
    }

    /// Whether `/name` is a command: one that acts by itself, or one the
    /// folder's catalog lists, when it has been read. Never starts a
    /// read, so the conversation can ask on every draw.
    pub fn knows_command(&self, agent: AgentId, cwd: &str, name: &str) -> bool {
        (agent == AgentId::ClaudeCode && driver::acts_alone(name)) || self.commands.lock().unwrap().get(&(agent, cwd.to_string())).is_some_and(|list| list.iter().any(|c| c.name == name))
    }

    /// Have the window read a terminal session again, as when its status
    /// line runs: after a key sent there from here.
    pub fn look_at(&self, session_id: &str) {
        self.send(HubEvent::Context(session_id.to_string()));
    }

    /// One line for the row under the composer, from a thread.
    pub fn say(&self, text: String) {
        self.send(HubEvent::Note(text));
    }

    /// The session's record in Claude Code's registry. With a hidden
    /// terminal of ours behind the session it is that terminal's record
    /// or none yet, never the record of a terminal of the person's on
    /// the same session: nothing the window does goes there.
    pub fn peer_for(&self, session_id: &str) -> Option<Peer> {
        let peer = self.peers.lock().unwrap().get(session_id).cloned();
        match self.terminal_for(session_id) {
            // Ours, or the daemon's job our terminal is joined to: the
            // job runs the turns, and its record says busy or idle.
            Some(pty) => peer.filter(|p| p.pid == pty.pid || !p.job.is_empty()),
            None => peer,
        }
    }

    /// The Claude Code left behind on this session with no terminal: a
    /// hidden terminal's, from an Emaki that ended without ending it. It
    /// runs on and writes its transcript, and nothing can show its screen
    /// or answer what it asks.
    pub fn adrift_for(&self, session_id: &str) -> Option<i32> {
        if self.terminal_for(session_id).is_some() {
            return None;
        }
        let pid = self.peers.lock().unwrap().get(session_id)?.pid;
        self.adrift.lock().unwrap().get(&pid).is_some_and(|(is, _)| *is == peer::Parent::Adrift).then_some(pid)
    }

    /// The Claude Code another Emaki runs this session in, in its hidden
    /// terminal, and whether it is between turns. Its turn is that
    /// window's: a message typed here is not sent into it, where it would
    /// arrive as another session's words. Between turns the session is
    /// taken up here, and that one is ended first (`start_terminal`).
    pub fn elsewhere_for(&self, session_id: &str) -> Option<(i32, bool)> {
        if self.terminal_for(session_id).is_some() {
            return None;
        }
        // Asked at every draw: what is needed is read in place, the
        // record not copied.
        let (pid, job, idle) = self.peers.lock().unwrap().get(session_id).map(|p| (p.pid, !p.job.is_empty(), p.status == "idle"))?;
        if job {
            return None;
        }
        self.adrift.lock().unwrap().get(&pid).is_some_and(|(is, _)| *is == peer::Parent::Emaki).then_some((pid, idle))
    }

    /// Whether something is behind this session: our driver, a registered
    /// inbox, or a transcript written recently enough that a process is the
    /// likely explanation.
    pub fn is_live(&self, r: &SessionRef, now: f64) -> bool {
        if self.driver_for(&r.session_id).is_some() || self.terminal_for(&r.session_id).is_some() || self.peer_for(&r.session_id).is_some() {
            return true;
        }
        if self.has_ended(&r.session_id) {
            return false;
        }
        // An interactive Claude Code always registers, so one that reads
        // as working with no process registered is a headless run of
        // someone's, which writes as it goes, or a process that died part
        // way through a turn. A short quiet tells the two apart; the long
        // grace kept a killed session "working" with its clock running.
        let working = matches!(r.state.phase, emaki_core::build::Phase::Working);
        // From the newest row's time, not the file's: Claude Code writes a
        // session's state to it as a terminal of it closes, and that is
        // not the session doing anything.
        now - r.active < if working { WORKING_GRACE_S } else { LIVE_GRACE_S }
    }

    /// Which sessions `is_live` may say yes of, so it is asked of those alone: a walk of them all (5,000) asked four locks of each, several times a frame.
    pub fn may_live(&self, now: f64) -> impl Fn(&SessionRef) -> bool {
        let mut behind: HashSet<String> = self.drivers.lock().unwrap().keys().cloned().collect();
        behind.extend(self.terminals.lock().unwrap().keys().cloned());
        behind.extend(self.peers.lock().unwrap().keys().cloned());
        move |r| now - r.active < LIVE_GRACE_S || behind.contains(&r.session_id)
    }

    // -- hidden terminals ---------------------------------------------------

    /// The hidden terminal behind a session, while its child lives.
    pub fn terminal_for(&self, session_id: &str) -> Option<Arc<Pty>> {
        self.terminals.lock().unwrap().get(session_id).filter(|p| p.alive()).cloned()
    }

    /// The agent's terminal the panel draws for a session: its CLI.
    pub fn agent_screen(&self, session_id: &str) -> Option<Arc<Pty>> {
        self.terminal_for(session_id)
    }

    /// Which session the window shows, or none.
    pub fn show(&self, session_id: Option<String>) {
        *self.showing.lock().unwrap() = session_id;
    }

    /// Start an interactive Claude Code on the session, on a terminal
    /// with no window: resumed, or begun under that id in `mode` with
    /// `model`. Nothing happens when one is already there. The caller
    /// has made sure no other process is behind the session. The screen
    /// changing arrives as `HubEvent::Screen`, a moment after it does,
    /// so a burst of drawing is one event.
    pub fn start_terminal(self: &Arc<Self>, agent: AgentId, session_id: &str, cwd: &str, resume: bool, mode: &str, model: &str, effort: &str) -> Result<(), String> {
        self.begin_terminal(agent, session_id, cwd, resume, mode, model, effort, false)
    }

    /// The same for a session to be resumed that the person seems about to
    /// write to, on a thread of its own and with no word where it fails:
    /// starting a process takes some thirty milliseconds, and this comes
    /// with the first letter typed.
    pub fn warm_terminal(self: &Arc<Self>, agent: AgentId, session_id: &str, cwd: &str) {
        let _ = self.begin_terminal(agent, session_id, cwd, true, "", "", "", true);
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_terminal(self: &Arc<Self>, agent: AgentId, session_id: &str, cwd: &str, resume: bool, mode: &str, model: &str, effort: &str, ahead: bool) -> Result<(), String> {
        if self.terminal_for(session_id).is_some() || self.terminal_starting(session_id) {
            return Ok(());
        }
        // One writer: a Claude Code left on this session with no
        // terminal is ended before another is started on it. Ending it
        // waits on it to go, up to seconds, so it is done on a thread of
        // its own and the terminal started after; what types into the
        // terminal meanwhile waits on it (`type_message_now`).
        // So is another Emaki's between turns: two on one session, the
        // one not used would carry on from an old place when typed in.
        let other = self.adrift_for(session_id).or_else(|| self.elsewhere_for(session_id).filter(|&(_, idle)| idle).map(|(pid, _)| pid));
        if ahead || other.is_some() {
            self.terminals_starting.lock().unwrap().insert(session_id.to_string());
            let hub = Arc::clone(self);
            let (sid, cwd, mode, model, effort) = (session_id.to_string(), cwd.to_string(), mode.to_string(), model.to_string(), effort.to_string());
            thread::spawn(move || {
                if let Some(pid) = other {
                    peer::end(pid);
                    hub.adrift.lock().unwrap().remove(&pid);
                    hub.peers.lock().unwrap().remove(&sid);
                }
                let started = hub.spawn_terminal(agent, &sid, &cwd, resume, &mode, &model, &effort);
                hub.terminals_starting.lock().unwrap().remove(&sid);
                if let Some(e) = started.err().filter(|_| !ahead) {
                    hub.say(tf("could not start it: {e}", &[("e", &e)]));
                }
                hub.send(HubEvent::Screen(sid));
                hub.refresh();
            });
            return Ok(());
        }
        self.spawn_terminal(agent, session_id, cwd, resume, mode, model, effort)
    }

    /// Whether the session's hidden terminal is on its way
    /// (`start_terminal`).
    pub fn terminal_starting(&self, session_id: &str) -> bool {
        self.terminals_starting.lock().unwrap().contains(session_id)
    }

    /// The hidden terminal started, with nothing left adrift on its
    /// session.
    fn spawn_terminal(self: &Arc<Self>, agent: AgentId, session_id: &str, cwd: &str, resume: bool, mode: &str, model: &str, effort: &str) -> Result<(), String> {
        let (tx, rx) = mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        // Resumed, the Antigravity CLI is in its own mode, auto, whatever
        // the session was in: one left asking before every edit, its
        // terminal let go for being idle, asked no more.
        let left = self.left_in.lock().unwrap().get(session_id).cloned().filter(|_| resume && agent == AgentId::Antigravity).unwrap_or_default();
        let mode = if left.is_empty() { mode } else { left.as_str() };
        let argv = emaki_core::cli::argv(agent, session_id, resume, mode, model, effort);
        // On another computer, Claude Code there over `ssh -tt`, started
        // from home here.
        let place = emaki_core::remote::split(cwd).map(|(id, _)| id.to_string());
        if place.is_some() && agent != AgentId::ClaudeCode {
            return Err(tf("{agent} does not run on another computer from here yet", &[("agent", &agent.display_name())]));
        }
        let born = std::time::SystemTime::now();
        // The sessions the agent has before its CLI starts, for the one
        // it names to be told from them.
        let known = if resume || !emaki_core::cli::names_its_sessions(agent) { HashSet::new() } else { emaki_core::cli::known_sessions(agent) };
        let (argv, at) = match &place {
            Some(_) => (emaki_core::remote::terminal_argv(cwd, &argv[1..])?, emaki_core::paths::home().to_string_lossy().to_string()),
            None => (argv, cwd.to_string()),
        };
        let pty = Pty::spawn(&argv, &at, Arc::new(move || {
            let _ = tx.lock().map(|t| t.send(()));
        }))?;
        let pid = pty.pid;
        if let Some(id) = place {
            self.remote_terminals.lock().unwrap().insert(pid, id);
        }
        let born_at = born.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let named = (resume || !emaki_core::cli::names_its_sessions(agent)).then(|| session_id.to_string());
        self.clis.lock().unwrap().insert(pid, CliTerm { agent, cwd: cwd.to_string(), born, born_at, known, named, first: if resume && agent != AgentId::Antigravity { Vec::new() } else { emaki_core::cli::first_steps(agent, mode, model, effort) }, ready: resume && agent != AgentId::Antigravity, list_under: None, status: String::new(), status_at: 0.0 });
        self.terminals.lock().unwrap().insert(session_id.to_string(), pty);
        self.ended.lock().unwrap().remove(session_id);
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            // The session is asked for each time: the terminal may have
            // gone on to another (`follow_terminals`).
            while rx.recv().is_ok() {
                thread::sleep(Duration::from_millis(40));
                while rx.try_recv().is_ok() {}
                hub.send(HubEvent::Screen(hub.terminal_session(pid).unwrap_or_else(|| sid.clone())));
            }
            let sid = hub.terminal_session(pid).unwrap_or(sid);
            hub.remote_terminals.lock().unwrap().remove(&pid);
            hub.clis.lock().unwrap().remove(&pid);
            // The child is gone. Still held here, nobody let it go: it
            // went by itself, and the foot of its screen says why.
            if let Some(pty) = hub.terminals.lock().unwrap().remove(&sid) {
                let said = pty.text().lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
                hub.lost.lock().unwrap().insert(sid.clone(), said);
            }
            hub.ended.lock().unwrap().insert(sid.clone(), Instant::now());
            hub.refresh_peers();
            hub.send(HubEvent::Screen(sid));
            hub.refresh();
        });
        // What a new session's CLI is set to waits for its first message;
        // one resumed may be looked at, or typed in, with none sent.
        if resume && self.clis.lock().unwrap().get(&pid).is_some_and(|t| !t.ready) {
            self.set_input(session_id, String::new(), Vec::new());
        }
        self.refresh();
        Ok(())
    }

    /// Put a message in the hidden terminal's prompt and send it, as the
    /// person typing there would: each picture's path pasted first, which
    /// Claude Code takes as the picture, then the words, then Return.
    /// Nothing is typed before Claude Code has registered and its prompt
    /// is on the screen, and each step waits on the screen showing the
    /// one before it. A terminal that shows something else for a while
    /// (a login, a folder to trust) is put in front of the person
    /// (`HubEvent::TerminalNeeded`) and the message goes once they are
    /// through it. A turn that is running takes the message into its
    /// queue, as it does in any terminal.
    pub fn send_to_terminal(self: &Arc<Self>, session_id: &str, text: String, images: Vec<PathBuf>) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        let turn = self.queue_typing(session_id);
        thread::spawn(move || {
            let sent = hub.type_in_turn(turn, &sid, &text, &images, true, true);
            hub.send(HubEvent::Sent { session_id: sid, queued: false, error: sent.err().unwrap_or_default() });
            hub.refresh();
        });
    }

    /// Type `/rename <name>` at the hidden terminal's prompt, as a
    /// message is typed. The caller has seen the session between turns.
    /// A terminal that is not at its prompt is not put in front of the
    /// person for this: a name can wait.
    pub fn rename_in_terminal(self: &Arc<Self>, session_id: &str, name: &str) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        let text = format!("/rename {name}");
        thread::spawn(move || {
            let sent = hub.type_message(&sid, &text, &[], false, true);
            hub.send(HubEvent::Renamed { session_id: sid, error: sent.err().unwrap_or_default() });
            hub.refresh();
        });
    }

    /// What the composer holds, put in the hidden terminal's prompt in
    /// place of what is there, as a message is typed but with no Return:
    /// the two inputs agree when the layout is switched (`Workbench::
    /// input_to_terminal`). An empty composer empties the prompt.
    pub fn set_input(self: &Arc<Self>, session_id: &str, text: String, images: Vec<PathBuf>) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            if let Err(e) = hub.type_message(&sid, &text, &images, false, false) {
                hub.say(e);
            }
        });
    }

    /// Whether something is being typed into the session's hidden
    /// terminal now: a message, or the composer's words (`set_input`).
    pub fn typing_in(&self, session_id: &str) -> bool {
        let here = self.now_called(session_id);
        let typing = self.typing.lock().unwrap();
        typing.iter().any(|(_, sid)| self.now_called(sid) == here)
    }

    /// Take the hidden terminal to the question Claude Code's rewind asks
    /// about a message: `/rewind` typed as a command, then the list's
    /// pointer moved up one entry at a time, each once the screen shows
    /// the one before, to the entry that names the prompt
    /// (`driver::rewind_names`), then Return. An entry is cut short, so
    /// messages after this one that begin with the same words are named
    /// by theirs too: those of `later` the entry names are passed over
    /// first. What to do there is
    /// the person's, on the question's card. Nothing is chosen for them,
    /// and a message the list does not have (one from before the last
    /// compaction) leaves the list with Escape.
    pub fn rewind_in_terminal(self: &Arc<Self>, session_id: &str, prompt: &str, later: Vec<String>) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        let prompt = prompt.to_string();
        thread::spawn(move || {
            let asked = hub.type_message(&sid, "/rewind", &[], false, true).and_then(|_| hub.rewind_pick(&sid, &prompt, &later));
            hub.send(HubEvent::RewindAsked { session_id: sid, error: asked.err().unwrap_or_default() });
        });
    }

    fn rewind_pick(&self, sid: &str, prompt: &str, later: &[String]) -> Result<(), String> {
        let Some(pty) = self.terminal_for(sid) else { return Err(t("its CLI is not running; try again").into()) };
        let look = Duration::from_millis(60);
        // The screen as it stands once it has changed from `before`, or
        // as it is when it does not (the list's top, a key lost).
        let next = |before: &str| {
            for _ in 0..50 {
                let now = pty.styled();
                if now != before || !pty.alive() {
                    return now;
                }
                thread::sleep(look);
            }
            pty.styled()
        };
        let mut screen = pty.styled();
        for _ in 0..100 {
            if driver::rewind_on_screen(&screen).is_some() {
                break;
            }
            screen = next(&screen);
        }
        let mut found = 0;
        for _ in 0..2000 {
            match driver::rewind_on_screen(&screen) {
                Some(driver::RewindScreen::List { entries, at }) => {
                    if let Some(on) = at.and_then(|i| entries.get(i)) {
                        if driver::rewind_names(on, prompt) {
                            found += 1;
                            if found > later.iter().filter(|p| driver::rewind_names(on, p)).count() {
                                pty.write(b"\r");
                                let asked = next(&screen);
                                return match driver::rewind_on_screen(&asked) {
                                    Some(driver::RewindScreen::Confirm { .. }) => Ok(()),
                                    _ => Err(t("the rewind did not open; try it in the terminal").into()),
                                };
                            }
                        }
                    }
                    let was = (entries.clone(), at);
                    pty.write(b"\x1b[A");
                    screen = next(&screen);
                    // At the top: the pointer stayed where it was.
                    if let Some(driver::RewindScreen::List { entries, at }) = driver::rewind_on_screen(&screen) {
                        if (entries, at) == was {
                            pty.write(b"\x1b");
                            return Err(t("that message is from before the last compaction, which the rewind cannot reach").into());
                        }
                    }
                }
                _ => return Err(t("the rewind did not open; try it in the terminal").into()),
            }
        }
        pty.write(b"\x1b");
        Err(t("the rewind did not open; try it in the terminal").into())
    }

    /// Type a command at the hidden terminal's prompt and run it, as a
    /// message is typed: nothing goes in before the prompt is on the
    /// screen, and Return goes once the prompt shows the command. Claude
    /// Code keeps what is typed while it starts and makes a Return there
    /// a line break, so a command typed the moment it had registered sat
    /// in the prompt over an empty line, not run.
    pub fn command_in_terminal(self: &Arc<Self>, session_id: &str, command: &str) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        let text = command.to_string();
        let turn = self.queue_typing(session_id);
        thread::spawn(move || {
            match hub.type_in_turn(turn, &sid, &text, &[], true, true) {
                Ok(()) => hub.command_answered(&sid, &text),
                Err(e) => hub.say(e),
            }
            hub.refresh();
        });
    }

    /// Say when a command typed into an agent's CLI has been answered there:
    /// back at its input, its screen standing still. What it said may be on
    /// that screen alone.
    fn command_answered(&self, sid: &str, command: &str) {
        let Some(pty) = self.terminal_for(&self.now_called(sid)) else { return };
        let agent = self.agent_of(pty.pid);
        if agent == AgentId::ClaudeCode {
            return;
        }
        while pty.alive() && pty.quiet_for() < PROMPT_STILL * 4 {
            thread::sleep(Duration::from_millis(60));
        }
        let screen = pty.styled();
        if emaki_core::cli::prompt_on_screen(agent, &screen) == Some(true) && emaki_core::cli::working_on_screen(agent, &screen).is_none() {
            self.send(HubEvent::Answered { session_id: sid.to_string(), command: command.to_string() });
        }
    }

    /// Choose in the CLI's own lists what was picked in the window
    /// (`cli::ListPick`): its command typed, then in each list the pointer
    /// moved to the choice, a row at a time and each once the screen shows
    /// the one before, and taken. The session is not counted as waiting
    /// meanwhile, so no card comes up for a list nobody has to answer. A
    /// list without the choice is left open, and its card is the person's.
    pub fn pick_in_lists(self: &Arc<Self>, session_id: &str, pick: emaki_core::cli::ListPick) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            hub.pick_lists_now(&sid, &pick);
            hub.look_at(&sid);
            hub.send(HubEvent::Screen(sid));
        });
    }

    /// `pick_in_lists`, on a thread already.
    fn pick_lists_now(&self, sid: &str, pick: &emaki_core::cli::ListPick) {
        let Some(pid) = self.terminal_for(sid).map(|p| p.pid) else { return };
        self.peeking.lock().unwrap().insert(pid);
        let done = self.open_lists(sid, pick, || self.type_message(sid, pick.command, &[], false, true));
        self.peeking.lock().unwrap().remove(&pid);
        self.refresh();
        if let Err(e) = done {
            self.say(e);
        }
    }

    /// Codex put in a mode: into its plan mode and out of it by its ⇧Tab,
    /// each press once the screen shows the one before, and any other by
    /// its list of permissions, where that is asked for (`pick`).
    pub fn codex_mode(self: &Arc<Self>, session_id: &str, mode: &str, pick: Option<emaki_core::cli::ListPick>) {
        let hub = Arc::clone(self);
        let (sid, mode) = (session_id.to_string(), mode.to_string());
        thread::spawn(move || {
            let Some(pty) = hub.terminal_for(&sid) else { return };
            let agent = hub.agent_of(pty.pid);
            let plan = mode == emaki_core::codex::PLAN;
            let in_plan = || emaki_core::cli::mode_on_screen(agent, &pty.text(), &[]).map(|m| m == emaki_core::codex::PLAN);
            for _ in 0..4 {
                let Some(now) = in_plan() else { break };
                if now == plan {
                    break;
                }
                pty.write(b"\x1b[Z");
                for _ in 0..25 {
                    thread::sleep(Duration::from_millis(60));
                    if in_plan() == Some(!now) {
                        break;
                    }
                }
            }
            // A mode picked in the list is Codex's to say: it writes one
            // down once it is in it, and may ask first ("Enable full
            // access?").
            match pick {
                Some(pick) if in_plan() == Some(plan) => hub.pick_lists_now(&sid, &pick),
                None if in_plan() == Some(plan) => hub.send(HubEvent::ModeSet { session_id: sid.clone(), mode }),
                _ => {}
            }
            hub.look_at(&sid);
            hub.send(HubEvent::Screen(sid));
        });
    }

    /// The command that opens a list typed (`open`), and the list walked. A CLI still starting refuses the command (Codex's "Model selection is disabled until startup completes."), with its input up already: it is typed again until it is taken, or what was picked was lost and the session ran on Codex's own.
    fn open_lists(&self, sid: &str, pick: &emaki_core::cli::ListPick, open: impl Fn() -> Result<(), String>) -> Result<bool, String> {
        let Some(pty) = self.terminal_for(sid) else { return Ok(false) };
        let agent = self.agent_of(pty.pid);
        for _ in 0..REFUSED_TRIES {
            let before = emaki_core::cli::refused_as_it_starts(agent, &pty.text());
            open()?;
            let mut refused = false;
            for _ in 0..50 {
                refused = emaki_core::cli::refused_as_it_starts(agent, &pty.text()) > before;
                if refused || emaki_core::cli::dialog_on_screen(agent, &pty.styled()).is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(60));
            }
            if !refused {
                break;
            }
            thread::sleep(Duration::from_millis(300));
        }
        Ok(self.walk_lists(sid, pick))
    }

    /// Whether every list was answered.
    fn walk_lists(&self, sid: &str, pick: &emaki_core::cli::ListPick) -> bool {
        use emaki_core::cli;
        let Some(pty) = self.terminal_for(sid) else { return false };
        let agent = self.agent_of(pty.pid);
        // The list on the screen once it is another than `before`.
        let next = |before: Option<&driver::Dialog>| {
            let mut last = None;
            for _ in 0..50 {
                let now = cli::dialog_on_screen(agent, &pty.styled());
                // Read alike twice: a list may be drawn in parts.
                if now.is_some() && now.as_ref() != before && now == last {
                    return now;
                }
                last = now;
                thread::sleep(Duration::from_millis(60));
            }
            None
        };
        let mut before = None;
        let mut steps = pick.steps.iter();
        let mut step = steps.next();
        while let Some(want) = step {
            let mut taken = false;
            let Some(mut list) = next(before.as_ref()) else { return false };
            // Past the foot of what shows there may be more.
            for _ in 0..60 {
                let at = list.options.iter().position(|o| o.cursor);
                match (cli::listed(&list, want), at) {
                    (Some(to), Some(at)) if to == at => {
                        // `s` where the list has it: for this session, the
                        // person's default left as it is.
                        let here = pty.text().lines().any(|l| l.contains(" · s session"));
                        pty.write(if here { b"s" } else { b"\r" });
                        // A row that opens more of the same is no answer yet.
                        if !list.options[to].label.starts_with(cli::MORE) {
                            step = steps.next();
                        }
                        before = Some(list.clone());
                        taken = true;
                        break;
                    }
                    (to, at) => {
                        let up = to.zip(at).is_some_and(|(to, at)| to < at);
                        pty.write(if up { b"\x1b[A" } else { b"\x1b[B" });
                        match next(Some(&list)) {
                            Some(moved) => list = moved,
                            None => return false,
                        }
                    }
                }
            }
            if !taken {
                return false;
            }
        }
        // The last list is gone before the session is read as anything. In
        // its place may come a question of its own, the person's to answer.
        let mut asked = None;
        for _ in 0..50 {
            let screen = pty.styled();
            if cli::prompt_on_screen(agent, &screen).is_some() {
                break;
            }
            let now = cli::dialog_on_screen(agent, &screen).filter(|d| before.as_ref().is_some_and(|b| !same_list(d, b)));
            if now.is_some() && now == asked {
                if let Some(t) = self.clis.lock().unwrap().get_mut(&pty.pid) {
                    t.list_under = before.map(|b| (b, false));
                }
                break;
            }
            asked = now;
            thread::sleep(Duration::from_millis(60));
        }
        true
    }

    /// `ask` puts a terminal that is not at its prompt in front of the
    /// person. One message at a time is typed into a terminal: a second
    /// waits for the first to be sent, or the two arrive as one.
    /// `submit` presses Return once it is all there; without it the
    /// words and pictures are left in the prompt (`set_input`).
    fn type_message(&self, sid: &str, text: &str, images: &[PathBuf], ask: bool, submit: bool) -> Result<(), String> {
        let turn = self.queue_typing(sid);
        self.type_in_turn(turn, sid, text, images, ask, submit)
    }

    /// A place in the line of what is typed into a session's terminal,
    /// taken where the message is sent and not on the thread that types
    /// it: two sent one after the other arrive so.
    fn queue_typing(&self, sid: &str) -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let turn = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.typing.lock().unwrap().push((turn, sid.to_string()));
        turn
    }

    fn wait_turn(&self, turn: u64, sid: &str) {
        loop {
            let here = self.now_called(sid);
            let before = self.typing.lock().unwrap().iter().take_while(|(t, _)| *t != turn).any(|(_, s)| self.now_called(s) == here);
            if !before {
                break;
            }
            thread::sleep(Duration::from_millis(60));
        }
    }

    fn type_in_turn(&self, turn: u64, sid: &str, text: &str, images: &[PathBuf], ask: bool, submit: bool) -> Result<(), String> {
        self.wait_turn(turn, sid);
        let sent = self.type_message_now(sid, text, images, ask, submit);
        self.typing.lock().unwrap().retain(|(t, _)| *t != turn);
        sent
    }

    /// The session a terminal begun or found under this id is on now.
    fn now_called(&self, sid: &str) -> String {
        let moved = self.moved.lock().unwrap();
        let mut now = sid;
        for _ in 0..16 {
            match moved.get(now) {
                Some(next) if !self.terminals.lock().unwrap().contains_key(now) => now = next,
                _ => break,
            }
        }
        now.to_string()
    }

    /// Wait for the CLI to be up with its input on the screen. What
    /// stands in the way meanwhile is said, and after a while shown
    /// (`ask`).
    fn at_prompt(&self, sid: &str, pty: &Arc<Pty>, agent: AgentId, ask: bool) -> Result<(), String> {
        let look = Duration::from_millis(60);
        let started = Instant::now();
        let mut asked = false;
        // What the message has been said to wait on, so the person is
        // told once and told when it changes.
        let mut held: Option<driver::Held> = None;
        loop {
            if !pty.alive() {
                if held.is_some() {
                    self.send(HubEvent::Held { session_id: sid.to_string(), held: None });
                }
                return Err(tf("{agent} exited before it took the message", &[("agent", &agent.display_name())]));
            }
            // Claude Code up and registered: its own record, or, for a
            // session its daemon runs as a job, the job's, since a
            // terminal that joins a job (`claude attach`, which a resume
            // of one becomes) writes none and waited here for ever.
            let registered = (agent == AgentId::ClaudeCode && !peer::available()) || self.registry().iter().any(|p| p.pid == pty.pid || (!p.job.is_empty() && p.session_id == sid));
            let screen = pty.styled();
            // An input drawn before the CLI is up is waited past, a foot
            // the person has changed not for ever.
            let up = !self.getting_ready(sid) || emaki_core::cli::up_on_screen(agent, &screen) || started.elapsed() > UP_MOST;
            if registered && up && emaki_core::cli::prompt_on_screen(agent, &screen).is_some() {
                if held.is_some() {
                    self.send(HubEvent::Held { session_id: sid.to_string(), held: None });
                }
                return Ok(());
            }
            // Up and registered, standing still, and no prompt: something
            // is over it, a list opened in the terminal or a question.
            // The person is told at once, while the message waits. The
            // question whether to trust the folder comes before Claude
            // Code registers, and it waits on that too.
            if ask && (registered || emaki_core::cli::trust_on_screen(agent, &screen)) && started.elapsed() > HELD_AFTER && pty.quiet_for() > HELD_STILL && emaki_core::cli::prompt_on_screen(agent, &screen).is_none() {
                let now = emaki_core::cli::held_on_screen(agent, &screen);
                if held.as_ref() != Some(&now) {
                    held = Some(now.clone());
                    self.send(HubEvent::Held { session_id: sid.to_string(), held: Some(now) });
                }
            }
            if ask && !asked && started.elapsed() > Duration::from_secs(5) {
                asked = true;
                self.send(HubEvent::TerminalNeeded(sid.to_string()));
            }
            if started.elapsed() > Duration::from_secs(600) {
                return Err(tf("{agent} never came to its prompt", &[("agent", &agent.display_name())]));
            }
            thread::sleep(look);
        }
    }

    fn type_message_now(&self, sid: &str, text: &str, images: &[PathBuf], ask: bool, submit: bool) -> Result<(), String> {
        // A terminal on its way is waited for (`start_terminal`).
        while self.terminal_for(sid).is_none() && self.terminal_starting(sid) {
            thread::sleep(Duration::from_millis(60));
        }
        let Some(pty) = self.terminal_for(&self.now_called(sid)) else { return Err(t("its CLI is not running; try again").into()) };
        let agent = self.agent_of(pty.pid);
        let first = self.clis.lock().unwrap().get_mut(&pty.pid).map(|t| std::mem::take(&mut t.first)).unwrap_or_default();
        for step in first {
            match step {
                emaki_core::cli::First::Command(command) => self.type_message_now(sid, command, &[], ask, true)?,
                emaki_core::cli::First::Mode(mode) => {
                    self.at_prompt(sid, &pty, agent, ask)?;
                    step_to_mode(agent, &pty, &mode);
                }
                emaki_core::cli::First::Lists(pick) => {
                    // The folder's trust may be asked first, and is shown.
                    self.at_prompt(sid, &pty, agent, ask)?;
                    self.peeking.lock().unwrap().insert(pty.pid);
                    let done = self.open_lists(sid, &pick, || self.type_message_now(sid, pick.command, &[], false, true));
                    self.peeking.lock().unwrap().remove(&pty.pid);
                    done?;
                }
            }
        }
        let look = Duration::from_millis(60);
        // The words are in the input already, from before a question came
        // up over it.
        let mut typed = false;
        loop {
            self.at_prompt(sid, &pty, agent, ask)?;
            if !self.peeking.lock().unwrap().contains(&pty.pid) {
                if let Some(t) = self.clis.lock().unwrap().get_mut(&pty.pid) {
                    t.ready = true;
                }
            }
            // Back from a question that came up over the input with the words
            // still in it: they are not typed twice.
            if typed && emaki_core::cli::prompt_on_screen(agent, &pty.styled()) == Some(false) {
                match self.press_return(agent, &pty, text)? {
                    Pressed::Sent => return Ok(()),
                    // Looked at again a moment later, not as fast as it can be.
                    Pressed::Over => {
                        thread::sleep(look);
                        continue;
                    }
                }
            }
            // The screen follows a paste within a frame or two; looked at
            // until it has, and gone on from when it never does. A question
            // over the input is no answer to a paste.
            let until = |shown: &dyn Fn(&str) -> bool| {
                for _ in 0..80 {
                    if shown(&pty.styled()) || !pty.alive() {
                        break;
                    }
                    thread::sleep(look);
                }
            };
            // Each picture is on the screen before the next is pasted: one
            // more "[Image #" than there was. Counted from what the screen
            // already shows, since the conversation above the prompt names
            // the pictures of earlier messages; counted from nothing, the
            // wait was over before it began whenever one was in view, the
            // second path went in on top of the first, and one picture of
            // the two never arrived.
            // The prompt may hold words already: Claude Code puts a prompt
            // stopped at once back into its input, as the window puts it
            // back into the composer, and the message typed after it went
            // out with the old words in front, twice over after two stops.
            // What is there is taken out a line at a time (to the line's end,
            // back to its start, and the break before it) until the prompt
            // is empty, each step once the screen shows the one before.
            empty_input(agent, &pty);
            let marks = |screen: &str| emaki_core::cli::pictures_on_screen(agent, screen);
            // A Claude Code on another computer reads a path there: each
            // picture is put there first.
            let place = self.remote_terminals.lock().unwrap().get(&pty.pid).cloned();
            for local in images.iter() {
                let path = local;
                let path = match &place {
                    Some(id) => emaki_core::remote::put_file(id, path).map_err(|e| tf("could not send the picture: {e}", &[("e", &e)]))?,
                    None => path.to_string_lossy().to_string(),
                };
                let before = marks(&pty.styled());
                let noted = emaki_core::pty::paste_marks(&pty.text());
                // An agent that marks no picture it is handed takes its path
                // as words, with a space after it.
                if agent == AgentId::ClaudeCode {
                    pty.paste(&path);
                    pty.note_paste(noted, vec![emaki_core::pty::Pasted::Picture(local.to_string_lossy().to_string())]);
                    until(&|screen| marks(screen) > before);
                } else {
                    // Codex and the Antigravity CLI take a path for a
                    // picture as a terminal types a dropped file's, each
                    // space after a backslash, and show that they have it.
                    let takes = !matches!(agent, AgentId::Pi(_));
                    let words_before = emaki_core::cli::prompt_words(agent, &pty.styled());
                    pty.paste(&if takes { crate::term_panel::path_words(std::slice::from_ref(local)) } else { format!("{path} ") });
                    let there = |screen: &str| marks(screen) > before || emaki_core::cli::prompt_words(agent, screen) != words_before;
                    until(&there);
                    if takes && marks(&pty.styled()) == before {
                        // Its path stands there a moment before the mark does.
                        until(&|screen| marks(screen) > before);
                    }
                    if agent == AgentId::Codex && marks(&pty.styled()) > before {
                        pty.note_paste(noted, vec![emaki_core::pty::Pasted::Picture(local.to_string_lossy().to_string())]);
                    }
                }
            }
            // The prompt's shell mode runs what is typed as a command. A
            // command (`!ls`) pasted whole puts the prompt in it; one typed
            // while it is in it already goes without its mark, which the
            // shell would read as its own. Words for the agent leave it
            // first, with the one key that does.
            let mut words = text.trim();
            // One whose shell mode is a key's alone gets the key first.
            if emaki_core::cli::shell_by_key(agent) && images.is_empty() && crate::workbench::shell_command(words).is_some() && !emaki_core::cli::shell_on_screen(agent, &pty.styled()) {
                pty.write(b"!");
                until(&|screen| emaki_core::cli::shell_on_screen(agent, screen));
                if !emaki_core::cli::shell_on_screen(agent, &pty.styled()) {
                    return Err(tf("the message did not reach {agent}'s input", &[("agent", &agent.display_name())]));
                }
            }
            if emaki_core::cli::shell_on_screen(agent, &pty.styled()) {
                match words.strip_prefix('!') {
                    Some(command) => words = command.trim_start(),
                    None => {
                        pty.write(b"\x7f");
                        until(&|screen| !emaki_core::cli::shell_on_screen(agent, screen));
                    }
                }
            }
            // Words after pictures stand a space after their marks, as
            // Claude Code puts a picture pasted in its own prompt.
            let spaced;
            let words = if !images.is_empty() && !words.is_empty() && matches!(agent, AgentId::ClaudeCode | AgentId::Codex) {
                spaced = format!(" {words}");
                spaced.as_str()
            } else {
                words
            };
            if !words.is_empty() {
                let before = emaki_core::cli::prompt_words(agent, &pty.styled());
                let noted = emaki_core::pty::paste_marks(&pty.text());
                pty.paste(words);
                pty.note_paste(noted, vec![emaki_core::pty::Pasted::Words(words.trim_start().to_string())]);
                until(&|screen| emaki_core::cli::prompt_words(agent, screen) != before);
            }
            if !submit {
                return Ok(());
            }
            typed = true;
            until(&|screen| emaki_core::cli::prompt_on_screen(agent, screen) == Some(false) || over_input(agent, screen));
            // Claude Code takes a long paste in over a moment and folds it
            // ("[Pasted text #5 +15 lines]"), and a Return that comes in that
            // moment is a line of the paste, not a send: the words stayed in
            // the prompt with the window saying they had gone. With a picture
            // pasted first the prompt was not empty before the words came,
            // so nothing above had waited for them.
            let began = Instant::now();
            let mut last = emaki_core::cli::prompt_words(agent, &pty.styled());
            let mut still = Instant::now();
            while still.elapsed() < PROMPT_STILL && began.elapsed() < PROMPT_STILL_MOST && pty.alive() {
                thread::sleep(look);
                let now = emaki_core::cli::prompt_words(agent, &pty.styled());
                if now != last {
                    last = now;
                    still = Instant::now();
                }
            }
            match self.press_return(agent, &pty, text)? {
                Pressed::Sent => return Ok(()),
                Pressed::Over => {}
            }
        }
    }

    /// Return, and looking to see it was taken: the prompt empty, or
    /// gone for what the message started. Still holding the words after
    /// a moment, it is pressed again, and only then: on an empty prompt
    /// Return takes a suggested prompt. A message that will not leave
    /// says so; the window must never show as sent what is still there.
    /// Nothing is pressed on a question or a panel: Codex 0.180 shows its
    /// input for a moment as it starts and then asks over it whether to
    /// trust the folder, and the Return meant for the message answered
    /// that, with the message left in the input.
    fn press_return(&self, agent: AgentId, pty: &Pty, text: &str) -> Result<Pressed, String> {
        let look = Duration::from_millis(60);
        for tried in 0..RETURN_TRIES {
            let own = agent == AgentId::ClaudeCode || text.trim_start().starts_with('/');
            if over_input(agent, &pty.styled()) {
                // After a press it is what the message started: a command
                // slow to answer had its question ("Switch model?") taken
                // for one in its way, and was typed again behind it.
                let over = tried == 0 || !own && self.left_behind(agent, pty, text.trim());
                return Ok(if over { Pressed::Over } else { Pressed::Sent });
            }
            let words = emaki_core::cli::prompt_words(agent, &pty.styled());
            match emaki_core::cli::prompt_on_screen(agent, &pty.styled()) {
                // The paste never showed: there is nothing to send.
                Some(true) if tried == 0 => return Err(tf("the message did not reach {agent}'s input", &[("agent", &agent.display_name())])),
                Some(false) => {}
                // A prompt too tall for the screen reads as none, so the
                // first press does not go by that.
                _ if tried > 0 => return Ok(Pressed::Sent),
                _ => {}
            }
            pty.write(b"\r");
            let pressed = Instant::now();
            while pressed.elapsed() < RETURN_LOOK {
                if !pty.alive() {
                    return Err(tf("{agent} exited before it took the message", &[("agent", &agent.display_name())]));
                }
                let screen = pty.styled();
                if emaki_core::cli::prompt_on_screen(agent, &screen) != Some(false) {
                    // A question in the moment of the press is the turn's
                    // own, or one that came up over the words before they
                    // went: which of the two is seen once it is answered.
                    // A command opens a panel by itself.
                    let asked = !own && words.as_deref().is_some_and(|w| !w.is_empty()) && over_input(agent, &screen);
                    if asked && self.left_behind(agent, pty, words.as_deref().unwrap_or_default()) {
                        return Ok(Pressed::Over);
                    }
                    return Ok(Pressed::Sent);
                }
                thread::sleep(look);
            }
        }
        Err(tf("the message is still in {agent}'s input", &[("agent", &agent.display_name())]))
    }

    /// Whether the input, once what stands over it is gone, holds these
    /// words still.
    fn left_behind(&self, agent: AgentId, pty: &Pty, words: &str) -> bool {
        while pty.alive() {
            let screen = pty.styled();
            if emaki_core::cli::working_on_screen(agent, &screen).is_some() {
                return false;
            }
            if let Some(now) = emaki_core::cli::prompt_words(agent, &screen) {
                return now == words;
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// Back to Claude Code's prompt from whatever list or panel is over
    /// it, by Esc, once for each thing the screen says Esc closes: a
    /// panel opened from a list closes back to the list. Nothing else is
    /// pressed on: Esc on the prompt stops a turn, and on a question it
    /// answers it.
    pub fn back_to_prompt(self: &Arc<Self>, session_id: &str) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            let Some(pty) = hub.terminal_for(&sid) else { return };
            let agent = hub.agent_of(pty.pid);
            for _ in 0..6 {
                let screen = pty.styled();
                if !pty.alive() || !matches!(emaki_core::cli::held_on_screen(agent, &screen), driver::Held::Covered(_)) {
                    break;
                }
                pty.write(b"\x1b");
                for _ in 0..16 {
                    if pty.styled() != screen {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
            hub.send(HubEvent::Screen(sid));
        });
    }

    /// Why the session's hidden terminal went away by itself, once.
    pub fn take_lost(&self, session_id: &str) -> Option<String> {
        self.lost.lock().unwrap().remove(session_id)
    }

    /// Whether the hidden terminal is how sessions run here.
    pub fn hidden_terminals(&self) -> bool {
        self.cfg.read().unwrap().driver.hidden_terminal
    }

    /// Let a session's hidden terminal go.
    pub fn stop_terminal(&self, session_id: &str) {
        // Out of the lock before `peers` is taken: held through the
        // block, it stood against `reap_terminals`, which takes `peers`
        // first, and the two could wait on each other for good.
        let pty = self.terminals.lock().unwrap().remove(session_id);
        if let Some(pty) = pty {
            let pid = pty.pid;
            pty.kill();
            self.peers.lock().unwrap().retain(|_, p| p.pid != pid);
        }
    }

    /// Hidden terminals nobody needs: one whose child is gone, and one
    /// that is not showing and has been idle past the driver's limit.
    /// One with work of its agent's in the background is kept: a server or a
    /// subagent it started ends with it.
    fn reap_terminals(&self, refs: &[SessionRef]) {
        let limit = Duration::from_secs(self.cfg.read().unwrap().driver.idle_min.max(1) * 60);
        let showing = self.showing.lock().unwrap().clone();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let stale: Vec<String> = {
            let peers = self.peers.lock().unwrap();
            self.terminals
                .lock()
                .unwrap()
                .iter()
                .filter(|(sid, pty)| {
                    let idle = peers.get(*sid).is_some_and(|p| p.pid == pty.pid && p.status == "idle" && now - p.status_at > limit.as_secs_f64());
                    let at_work = || peers.get(*sid).is_some_and(|p| refs.iter().any(|r| r.session_id == **sid && r.state.background.iter().any(|b| b.runs_at(p.started_at, now))));
                    !pty.alive() || (idle && showing.as_ref() != Some(*sid) && pty.quiet_for() > limit && !at_work())
                })
                .map(|(sid, _)| sid.clone())
                .collect()
        };
        for sid in stale {
            self.stop_terminal(&sid);
        }
    }

    // -- drivers ----------------------------------------------------------

    /// Start a driver on a thread (initialization blocks for up to 15s), then
    /// deliver `first` through it. Events arrive as `HubEvent::Driver`.
    pub fn spawn_driver_and_send(
        self: &Arc<Self>,
        agent: AgentId,
        session_id: String,
        cwd: String,
        resume: bool,
        mode: String,
        model: String,
        effort: String,
        first: Option<(String, Vec<serde_json::Value>)>,
    ) {
        let hub = Arc::clone(self);
        thread::spawn(move || {
            let (ev_tx, ev_rx) = mpsc::channel::<driver::Event>();
            // The id events go out under: the one asked for, until an
            // agent that names its own sessions has said another.
            let named = Arc::new(Mutex::new(session_id.clone()));
            let named2 = Arc::clone(&named);
            let hub2 = Arc::clone(&hub);
            thread::spawn(move || {
                while let Ok(ev) = ev_rx.recv() {
                    let sid = named2.lock().unwrap().clone();
                    let exit = matches!(ev, driver::Event::Exit { .. });
                    // The explanation is asked for the moment the card
                    // exists: reading it while you decide is the point.
                    // What the card only sends to the terminal, and a page
                    // to open, are no call to explain.
                    if let driver::Event::Permission(p) = &ev {
                        if !p.in_terminal() && p.tool_name != driver::OPEN_URL_ASK {
                            let id = if p.tool_use_id.is_empty() { p.request_id.clone() } else { p.tool_use_id.clone() };
                            hub2.explainer.request(agent, &id, &p.tool_name, &p.input, false);
                        }
                    }
                    hub2.send(HubEvent::Driver { session_id: sid.clone(), event: ev });
                    if exit {
                        hub2.drivers.lock().unwrap().remove(&sid);
                        hub2.ended.lock().unwrap().insert(sid.clone(), Instant::now());
                        hub2.refresh();
                        break;
                    }
                }
            });
            match driver::start(agent, &session_id, &cwd, resume, &mode, &model, ev_tx) {
                Ok(d) => {
                    let asked = session_id.clone();
                    let session_id = d.session_id();
                    *named.lock().unwrap() = session_id.clone();
                    if session_id != asked {
                        hub.send(HubEvent::Adopted { agent, from: asked, to: session_id.clone() });
                    }
                    let caps = d.caps();
                    hub.learn_options(agent, &cwd, caps.options);
                    if !caps.commands.is_empty() {
                        hub.commands.lock().unwrap().insert((agent, cwd.clone()), caps.commands);
                    }
                    hub.drivers.lock().unwrap().insert(session_id.clone(), Arc::clone(&d));
                    hub.ended.lock().unwrap().remove(&session_id);
                    // A level chosen before the session existed.
                    if !effort.is_empty() {
                        let _ = d.set_effort(&effort);
                    }
                    hub.send(HubEvent::DriverStarted { session_id: session_id.clone() });
                    if let Some((text, images)) = first {
                        let r = d.send(&text, images);
                        hub.send(HubEvent::Sent {
                            session_id: session_id.clone(),
                            queued: r.as_ref().map(|q| *q).unwrap_or(false),
                            error: r.err().map(|e| e.0).unwrap_or_default(),
                        });
                    }
                    hub.refresh();
                }
                Err(e) => {
                    hub.starting.lock().unwrap().remove(&session_id);
                    hub.send(HubEvent::DriverFailed { session_id, error: e.0 })
                }
            }
        });
    }


    pub fn send_to_driver(self: &Arc<Self>, session_id: &str, text: String, images: Vec<serde_json::Value>) -> bool {
        let Some(d) = self.driver_for(session_id) else { return false };
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            let r = d.send(&text, images);
            hub.send(HubEvent::Sent {
                session_id: sid,
                queued: r.as_ref().map(|q| *q).unwrap_or(false),
                error: r.err().map(|e| e.0).unwrap_or_default(),
            });
        });
        true
    }

    /// Deliver into a terminal session's inbox on a thread. The registry is
    /// re-read first so a session that just ended is refused, not forked.
    pub fn send_to_inbox(self: &Arc<Self>, session_id: &str, text: String) {
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            hub.refresh_peers();
            let error = match hub.peer_for(&sid) {
                None => t("this session has no inbox any more").to_string(),
                Some(p) => {
                    let words = text.trim().to_string();
                    let again = hub.inbox_last.lock().unwrap().get(&sid).is_some_and(|(last, at)| *last == words && at.elapsed() < peer::REPEAT_WINDOW);
                    let sent = if again { format!("{words} ") } else { words };
                    hub.inbox_last.lock().unwrap().insert(sid.clone(), (sent, std::time::Instant::now()));
                    peer::send(&p, &text, again).err().unwrap_or_default()
                }
            };
            hub.send(HubEvent::Sent { session_id: sid, queued: false, error });
            hub.refresh();
        });
    }

    /// Ask a driver to change its permission mode, on a thread. The answer
    /// comes back as a `Driver` event either way: the mode Claude Code now
    /// holds, so a refused switch (auto mode not enabled here, bypass without
    /// the flag) puts the pill back and says why on the status row.
    pub fn set_driver_mode(self: &Arc<Self>, session_id: &str, mode: String) -> bool {
        let Some(d) = self.driver_for(session_id) else { return false };
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            let now = match d.set_mode(&mode) {
                Ok(now) => now,
                Err(e) => {
                    let name = hub.options_for(d.agent(), &d.cwd()).mode(&mode).map(|m| m.label.clone()).unwrap_or_else(|| mode.clone());
                    hub.send(HubEvent::Note(tf("could not switch to {name}: {error}", &[("name", &name), ("error", &e.0)])));
                    d.mode()
                }
            };
            hub.send(HubEvent::Driver { session_id: sid, event: driver::Event::Mode(now) });
        });
        true
    }

    /// The same for the model. The child's own `system/init` on the next
    /// turn confirms what it is actually running.
    pub fn set_driver_model(self: &Arc<Self>, session_id: &str, model: String) -> bool {
        let Some(d) = self.driver_for(session_id) else { return false };
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            if let Err(e) = d.set_model(&model) {
                let name = hub.options_for(d.agent(), &d.cwd()).model(&model).map(|m| m.label.clone()).unwrap_or_else(|| t(&driver::model_label(&model)).to_string());
                hub.send(HubEvent::Note(tf("could not switch to {name}: {error}", &[("name", &name), ("error", &e.0)])));
            }
            hub.send(HubEvent::Driver { session_id: sid, event: driver::Event::Init(d.caps()) });
        });
        true
    }

    /// Set a driver's effort level: a `/effort` turn, queued behind a
    /// running one like any message. The transcript records the result and
    /// the pill reads it from there.
    pub fn set_driver_effort(self: &Arc<Self>, session_id: &str, effort: String) -> bool {
        let Some(d) = self.driver_for(session_id) else { return false };
        let hub = Arc::clone(self);
        let sid = session_id.to_string();
        thread::spawn(move || {
            let r = d.set_effort(&effort);
            hub.send(HubEvent::Driver { session_id: sid.clone(), event: driver::Event::Init(d.caps()) });
            hub.send(HubEvent::Sent {
                session_id: sid,
                queued: r.as_ref().map(|q| *q).unwrap_or(false),
                error: r.err().map(|e| e.0).unwrap_or_default(),
            });
        });
        true
    }

    /// Ask GitHub for the newest release, on a thread. What it says comes
    /// back as `HubEvent::Update`, and the time and answer are kept in
    /// `state/update.json` so the daily check knows when it last ran.
    pub fn check_updates(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        thread::spawn(move || {
            hub.send(HubEvent::Update(UpdateEvent::Checking));
            match update::latest() {
                Ok(latest) => {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                    let _ = UpdateState { last_check: now, latest: latest.clone() }.save();
                    if update::is_newer(&latest, update::current_version()) {
                        hub.send(HubEvent::Update(UpdateEvent::Available { latest }));
                    } else {
                        hub.send(HubEvent::Update(UpdateEvent::UpToDate { latest }));
                    }
                }
                Err(e) => hub.send(HubEvent::Update(UpdateEvent::CheckFailed(e))),
            }
        });
    }

    /// Fetch `version`'s installer for this machine, on a thread, reporting as
    /// it goes. Ends in `Fetched` or `InstallFailed`.
    pub fn install_update(self: &Arc<Self>, version: String) {
        let hub = Arc::clone(self);
        thread::spawn(move || {
            let progress = |done: u64, total: Option<u64>| hub.send(HubEvent::Update(UpdateEvent::Downloading { done, total }));
            hub.send(HubEvent::Update(match update::download(&version, &progress) {
                Ok(file) => UpdateEvent::Fetched(file),
                Err(e) => UpdateEvent::InstallFailed(e),
            }));
        });
    }

    /// Put a fetched installer in place, on a thread. Ends in `Relaunch` or
    /// `InstallFailed`.
    pub fn apply_update(self: &Arc<Self>, file: PathBuf) {
        let hub = Arc::clone(self);
        thread::spawn(move || {
            hub.send(HubEvent::Update(UpdateEvent::Installing));
            match update::install(&file) {
                Ok(()) => hub.send(HubEvent::Update(UpdateEvent::Relaunch)),
                Err(e) => hub.send(HubEvent::Update(UpdateEvent::InstallFailed(e))),
            }
        });
    }


    pub fn stop_driver(&self, session_id: &str) {
        let d = self.drivers.lock().unwrap().remove(session_id);
        if let Some(d) = d {
            thread::spawn(move || d.stop());
        }
    }

    /// Every session as it is now goes into the archive: at quit, so what
    /// a turn still at work had written since its last copy is not left
    /// for the next launch.
    pub fn archive_all(&self) {
        let agents = self.cfg.read().unwrap().agents.clone();
        let _ = archive::sweep(&adapters::index_all(200, &agents));
    }

    /// Whether anything of ours runs behind a session.
    pub fn runs_any(&self) -> bool {
        self.drivers.lock().unwrap().values().any(|d| d.alive()) || self.terminals.lock().unwrap().values().any(|p| p.alive())
    }

    pub fn stop_all(&self) {
        // Those only being asked what they offer, too.
        emaki_core::brief::end_all();
        let all: Vec<Arc<dyn Drive>> = self.drivers.lock().unwrap().drain().map(|(_, d)| d).collect();
        for d in all {
            d.stop();
        }
        for (_, pty) in self.terminals.lock().unwrap().drain() {
            pty.kill();
        }
        for (_, link) in self.links.lock().unwrap_or_else(|e| e.into_inner()).drain() {
            link.stop();
        }
    }

    fn reap_drivers(&self) {
        let idle_min = self.cfg.read().unwrap().driver.idle_min;
        let limit = Duration::from_secs(idle_min.max(1) * 60);
        let stale: Vec<String> = self
            .drivers
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, d)| !d.alive() || d.idle_for() > limit)
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            self.stop_driver(&k);
        }
        // Within half an hour of the machine's start there is nothing so
        // old, and `Instant` cannot go back past it (Windows counts from
        // the boot).
        if let Some(cutoff) = Instant::now().checked_sub(Duration::from_secs(1800)) {
            self.ended.lock().unwrap().retain(|_, t| *t > cutoff);
        }
    }

    // -- search -----------------------------------------------------------

    pub fn search(&self, query: &str) -> search::Results {
        match SearchIndex::open() {
            Ok(idx) => idx.search(query, 300, 4),
            Err(e) => search::Results { query: query.into(), error: e.to_string(), ..Default::default() },
        }
    }
}

/// ⇧Tab until the CLI's screen names this mode, each press once it shows
/// what the one before did; not past where it began.
fn step_to_mode(agent: AgentId, pty: &Pty, to: &str) {
    let named = || emaki_core::cli::mode_on_screen(agent, &pty.text(), &[]);
    let Some(from) = named() else { return };
    let mut now = from.clone();
    while now != to {
        pty.write(b"\x1b[Z");
        let moved = (0..25).find_map(|_| {
            thread::sleep(Duration::from_millis(60));
            named().filter(|m| *m != now)
        });
        match moved {
            Some(m) if m != from => now = m,
            _ => return,
        }
    }
}

/// What became of a Return: the message went, or a question or a panel
/// stands over the input it is in.
enum Pressed {
    Sent,
    Over,
}

/// Whether a question or a panel stands where the input was. An input too
/// tall for the screen reads as none too, and is neither.
fn over_input(agent: AgentId, screen: &str) -> bool {
    use emaki_core::cli;
    cli::working_on_screen(agent, screen).is_none() && (cli::trust_on_screen(agent, screen) || cli::held_on_screen(agent, screen) != driver::Held::Other)
}

/// What the prompt holds, taken out a line at a time (to the line's end,
/// back to its start, and the break before it) until it is empty, each
/// step once the screen shows the one before. Nothing when the prompt is
/// not on the screen.
fn empty_input(agent: AgentId, pty: &Pty) {
    let look = Duration::from_millis(60);
    for _ in 0..400 {
        if emaki_core::cli::prompt_on_screen(agent, &pty.styled()) != Some(false) || !pty.alive() {
            break;
        }
        let before = pty.styled();
        pty.write(b"\x05\x15\x7f");
        let mut moved = false;
        for _ in 0..20 {
            if pty.styled() != before {
                moved = true;
                break;
            }
            thread::sleep(look);
        }
        // Keys its input does not take leave it as it was: not pressed
        // again for ever.
        if !moved {
            break;
        }
    }
}

/// The same question with the same choices, wherever its pointer is.
fn same_list(a: &driver::Dialog, b: &driver::Dialog) -> bool {
    a.body == b.body && a.options.iter().map(|o| &o.label).eq(b.options.iter().map(|o| &o.label))
}

/// A terminal's CLI, as the hub keeps it by its process.
struct CliTerm {
    agent: AgentId,
    cwd: String,
    /// When it was started, and the same in Unix seconds.
    born: std::time::SystemTime,
    born_at: f64,
    /// The agent's sessions before it started, for a new one's id.
    known: HashSet<String>,
    /// The session it is on, by the CLI's own id: the one it was resumed
    /// on, or the one it named once found.
    named: Option<String>,
    /// What is done in it before its first message (`cli::first_steps`).
    first: Vec<emaki_core::cli::First>,
    /// Those are done, and its screen says what it is set to.
    ready: bool,
    /// The list a pick of the window's was made in, while a question the
    /// choice put stands over it (`Hub::walk_lists`), and whether it has
    /// been closed since.
    list_under: Option<(driver::Dialog, bool)>,
    /// For an agent with no registry, what its screen last said
    /// (`Hub::cli_records`) and since when.
    status: String,
    status_at: f64,
}

/// What did not come to be on a remote computer, in the window's words.
fn trouble_words(trouble: &emaki_core::remote_files::Trouble) -> String {
    use emaki_core::remote_files::Trouble;
    let named = |remote: &str, path: &str| {
        let computer = emaki_core::remote::find(remote).map(|d| d.name).filter(|n| !n.is_empty()).unwrap_or_else(|| remote.to_string());
        (path.rsplit('/').next().unwrap_or(path).to_string(), computer)
    };
    match trouble {
        Trouble::Refused { remote, path, why } => {
            let (name, computer) = named(remote, path);
            // The reason alone: before it is the command there, with its own paths.
            let why = why.rsplit(": ").next().unwrap_or(why).to_string();
            tf("{name} was not written on {computer}: {why}", &[("name", &name), ("computer", &computer), ("why", &why)])
        }
        Trouble::Waits { remote, path } => {
            let (name, computer) = named(remote, path);
            tf("{computer} does not answer: {name} is kept here and goes there once it does", &[("computer", &computer), ("name", &name)])
        }
        Trouble::Changed { remote, path } => {
            let (name, computer) = named(remote, path);
            tf("{name} had changed on {computer}, and what is there was kept", &[("name", &name), ("computer", &computer)])
        }
    }
}
