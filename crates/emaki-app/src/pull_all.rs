//! Pull All Repos (`docs/panels.md`, Pulling every repository): the
//! sidebar's projects that are git repositories, each asked now and then
//! whether its remote has commits it lacks (`git::behind_remote`, one
//! small question that writes nothing), so the button on the computer's
//! band is pressable only while one has, the branch button in the files'
//! head wears a dot while the repository open there has, and a project's
//! menu offers Pull. Nothing is pulled but at a press.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::*;

use emaki_core::git::{self, PullStop, RemoteNow};

use crate::i18n::{t, tf};
use crate::workbench::Workbench;

/// How often every repository is asked again while Emaki is open.
const ROUND: Duration = Duration::from_secs(15 * 60);
/// Back in the window after this long, they are asked at once.
const BACK_AFTER: Duration = Duration::from_secs(5 * 60);
/// How many repositories are asked, or pulled, at once.
const AT_ONCE: usize = 4;
/// How long a pull's tick stands on its project's row.
pub(crate) const PULLED_FOR: Duration = Duration::from_secs(4);


/// What is known of each repository, by the folder asked.
#[derive(Default)]
pub(crate) struct Repos {
    /// The repositories Pull All Repos is for, worked out again only when
    /// what they come from changes (`stamp`): read at every draw.
    pub(crate) targets: Vec<(String, PathBuf)>,
    pub(crate) stamp: Option<(Option<String>, usize)>,
    now: HashMap<PathBuf, RemoteNow>,
    asking: HashSet<PathBuf>,
    round_at: Option<Instant>,
    pulling: HashSet<PathBuf>,
    /// What a pull the person asked for came to, and when.
    done: HashMap<PathBuf, (Result<(), String>, Instant)>,
}

/// How a project's row shows its repository just now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RowMark {
    Pulling,
    Pulled,
    Failed(String),
}

impl Repos {
    pub(crate) fn state(&self, dir: &PathBuf) -> Option<RemoteNow> {
        self.now.get(dir).copied()
    }

    pub(crate) fn behind(&self, dir: &PathBuf) -> bool {
        self.state(dir) == Some(RemoteNow::Behind)
    }

    /// Whether Pull means something for it: a repository with a remote
    /// to pull from, or one that could not be asked.
    pub(crate) fn pullable(&self, dir: &PathBuf) -> bool {
        matches!(self.state(dir), Some(RemoteNow::Behind | RemoteNow::Current | RemoteNow::Unknown))
    }

    pub(crate) fn pulling(&self, dir: &PathBuf) -> bool {
        self.pulling.contains(dir)
    }

    pub(crate) fn mark(&self, dir: &PathBuf) -> Option<RowMark> {
        if self.pulling.contains(dir) {
            return Some(RowMark::Pulling);
        }
        match self.done.get(dir) {
            Some((Ok(()), at)) if at.elapsed() < PULLED_FOR => Some(RowMark::Pulled),
            Some((Err(why), _)) => Some(RowMark::Failed(why.clone())),
            _ => None,
        }
    }

    /// What the files panel read of a repository's branches: with
    /// commits to pull as last fetched it is behind, known without asking;
    /// otherwise it is asked again, since a pull, a push or a switch there
    /// may have changed how it stands.
    pub(crate) fn branches_read(&mut self, dir: PathBuf, behind: usize) {
        if behind > 0 {
            self.now.insert(dir, RemoteNow::Behind);
        } else {
            self.now.remove(&dir);
        }
    }
}

/// A pull's failure in a few words, for a row's hover.
fn stop_words(stop: PullStop) -> String {
    match stop {
        PullStop::InTheWay(files) => tf("changes to {files} are not committed", &[("files", &files.join(", "))]),
        PullStop::Said(why) => why,
    }
}

/// Runs `job` on every one of `dirs`, `AT_ONCE` at a time, off the main
/// thread, and hands back what each came to.
fn each<T: Send + 'static>(dirs: Vec<PathBuf>, job: fn(&std::path::Path) -> T) -> Vec<(PathBuf, T)> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(dirs.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(dir) = dirs.get(i) else { break };
                let got = job(dir);
                out.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((dir.clone(), got));
            });
        }
    });
    out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Workbench {
    /// The folders asked about: the repositories of the computer the
    /// sidebar shows, and the one the files panel has open.
    fn repos_wanted(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.repos.targets.iter().map(|(_, d)| d.clone()).collect();
        if let Some(d) = self.git_dir() {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        dirs
    }

    /// From the window's tick: a folder never asked is asked; every one
    /// is asked again each `ROUND`.
    pub(crate) fn repos_tick(&mut self, cx: &mut Context<Self>) {
        if self.refs.is_empty() {
            return;
        }
        let round = self.repos.round_at.is_none_or(|at| at.elapsed() >= ROUND);
        self.pull_targets_refresh(round);
        let wanted = self.repos_wanted();
        let ask: Vec<PathBuf> = wanted.into_iter().filter(|d| !self.repos.asking.contains(d) && !self.repos.pulling.contains(d) && (round || !self.repos.now.contains_key(d))).collect();
        if round {
            self.repos.round_at = Some(Instant::now());
        }
        self.repos_ask(ask, cx);
    }

    /// Back in the window after a while: everything is asked again.
    pub(crate) fn repos_on_active(&mut self, cx: &mut Context<Self>) {
        if self.repos.round_at.is_some_and(|at| at.elapsed() >= BACK_AFTER) {
            self.repos.round_at = None;
            self.repos_tick(cx);
        }
    }

    fn repos_ask(&mut self, dirs: Vec<PathBuf>, cx: &mut Context<Self>) {
        if dirs.is_empty() {
            return;
        }
        self.repos.asking.extend(dirs.iter().cloned());
        let task = cx.background_spawn(async move { each(dirs, git::behind_remote) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                let mut changed = false;
                for (dir, now) in found {
                    this.repos.asking.remove(&dir);
                    // A pull asked for meanwhile has the last word.
                    if this.repos.pulling.contains(&dir) {
                        continue;
                    }
                    if now == RemoteNow::Current && matches!(this.repos.done.get(&dir), Some((Err(_), _))) {
                        this.repos.done.remove(&dir);
                        changed = true;
                    }
                    changed |= this.repos.now.insert(dir, now) != Some(now);
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether Pull All Repos can be pressed: a repository of the
    /// computer the sidebar shows is behind, and none is being pulled.
    pub(crate) fn pull_all_ready(&self) -> bool {
        let targets = &self.repos.targets;
        targets.iter().any(|(_, d)| self.repos.behind(d)) && !targets.iter().any(|(_, d)| self.repos.pulling(d))
    }

    /// Whether any of the computer's repositories is being pulled.
    pub(crate) fn pull_all_busy(&self) -> bool {
        self.repos.targets.iter().any(|(_, d)| self.repos.pulling(d))
    }

    /// Pull All Repos: every repository of the computer the sidebar shows
    /// that is behind.
    pub(crate) fn pull_all(&mut self, cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = self.repos.targets.iter().map(|(_, d)| d.clone()).filter(|d| self.repos.behind(d)).collect();
        self.repos_pull(dirs, cx);
    }

    /// Pull, from a project's menu: those of `projects` that are
    /// repositories, behind or not (it fetches, and says if nothing came).
    pub(crate) fn pull_projects(&mut self, projects: &[String], cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = projects.iter().filter_map(|p| self.project_git_dir(p)).collect();
        self.repos_pull(dirs, cx);
    }

    fn repos_pull(&mut self, dirs: Vec<PathBuf>, cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| !self.repos.pulling.contains(d)).collect();
        if dirs.is_empty() {
            return;
        }
        for d in &dirs {
            self.repos.pulling.insert(d.clone());
            self.repos.done.remove(d);
        }
        cx.notify();
        let task = cx.background_spawn(async move { each(dirs, |d| git::pull_now(d).map_err(stop_words)) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |this, cx| {
                let open = this.git_dir();
                for (dir, result) in done {
                    this.repos.pulling.remove(&dir);
                    if result.is_ok() {
                        this.repos.now.insert(dir.clone(), RemoteNow::Current);
                    }
                    // The files panel shows the repository pulled: its
                    // tree, changes and branches read again.
                    if open.as_ref() == Some(&dir) {
                        this.read_git(dir.clone(), cx);
                    }
                    this.repos.done.insert(dir, (result, Instant::now()));
                }
                cx.notify();
                // The ticks go after a few seconds; drawn once more then.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PULLED_FOR + Duration::from_millis(50)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            });
        })
        .detach();
    }

    /// A project's row's hover for its mark: what came of its pull.
    pub(crate) fn pull_mark_words(mark: &RowMark) -> String {
        match mark {
            RowMark::Pulling => t("Pulling…").to_string(),
            RowMark::Pulled => t("Pulled").to_string(),
            RowMark::Failed(why) => tf("Not pulled: {why}", &[("why", why)]),
        }
    }
}
