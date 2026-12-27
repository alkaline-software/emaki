//! Connected Devices (Settings): other computers whose sessions this window lists,
//! reads and runs, over ssh. Each is a `Remote` here. Nothing of Emaki's is installed there; it needs the
//! system's ssh server (Remote Login on a Mac), a key this computer signs
//! in with, and the agents themselves.
//!
//! A remote's folder is written `ssh://<remote>/<path>` wherever a
//! session's folder goes (`folder`, `split`), so a project there is a
//! project of its own beside one at the same path here, and whatever
//! starts an agent knows where.
//!
//! Its sessions are copied here as they are written (`Link`): every file
//! of Claude Code's projects and of Codex's sessions, into
//! `~/.alkaline/emaki/remote/<id>/`, a file's new bytes at a time. The copy is
//! read as the agents' own folders are, so a session there is listed,
//! rendered and searched as one here is. What Claude Code deletes there
//! after its thirty days stays here, as the archive keeps what it deletes
//! here. Codex deletes nothing by age, and its copy follows its files.
//!
//! An agent there runs as `ssh <remote> -- cd <path> && exec claude ...`
//! (`agent_command`): the same child on the same stdin and stdout as one
//! started here.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::paths;

/// How long a remote has to answer at all before it is taken as not there.
pub const REACH: Duration = Duration::from_secs(5);

/// What a link says of a computer that does not answer at all: asleep,
/// off, or on no network this one reaches (`out_of_reach`).
pub const UNREACHABLE: &str = "it could not be reached";
const NO_NAME: &str = "no computer has that name";
const DENIED: &str = "permission denied";
const REFUSED: &str = "it refused the connection: is Remote Login on?";
const SLOW: &str = "it did not answer in time";
const NO_ADDRESS: &str = "it has no address";
const NOT_UNIX: &str = "it answered, but not as a Mac or Linux does";

/// How long a knock waits for an answer (`knock`).
const KNOCK: Duration = Duration::from_secs(3);

/// How often a computer that does not answer is knocked on.
const KNOCK_EVERY: u64 = 5;

/// How a remote's folder begins.
pub const SCHEME: &str = "ssh://";

/// What is copied from a remote, under its home.
const CLAUDE_PROJECTS: &str = ".claude/projects";
const CODEX: &str = ".codex";
const CODEX_ROOTS: [&str; 2] = [".codex/sessions", ".codex/archived_sessions"];

/// One way to reach a computer: what ssh is given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    /// A name, a number, or a host of `~/.ssh/config`.
    pub host: String,
    /// The account signed in to; empty for ssh's own choice.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    /// 0 for ssh's own choice.
    #[serde(skip_serializing_if = "is_zero")]
    pub port: u16,
}

fn is_zero(n: &u16) -> bool {
    *n == 0
}

impl Way {
    /// Whether it reaches the computer on the network this one is on: a
    /// name the network gives (`.local`, `.lan`, `.home.arpa`) or a
    /// private address. Anything else reaches it from anywhere.
    pub fn local(&self) -> bool {
        let h = self.host.trim_end_matches('.').to_ascii_lowercase();
        if [".local", ".lan", ".home.arpa"].iter().any(|s| h.ends_with(s)) {
            return true;
        }
        match h.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(a)) => a.is_private() || a.is_link_local(),
            Ok(std::net::IpAddr::V6(a)) => (a.segments()[0] & 0xffc0) == 0xfe80 || (a.segments()[0] & 0xfe00) == 0xfc00,
            Err(_) => false,
        }
    }

    /// `user@host`, as ssh is given it and the window says it.
    pub fn address(&self) -> String {
        if self.user.is_empty() {
            self.host.clone()
        } else {
            format!("{}@{}", self.user, self.host)
        }
    }
}

/// A computer this window reaches over ssh.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Kept")]
pub struct Remote {
    /// The name its folders are written under: letters, digits and
    /// dashes, never changed once given.
    pub id: String,
    /// What the window calls it.
    pub name: String,
    /// The ways to it, in the order they were added: its name on the
    /// network at home, its name on a private network that reaches it from
    /// anywhere, any other.
    pub ways: Vec<Way>,
    /// The way the person connected it by, the one every command takes;
    /// none for the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub using: Option<Way>,
    /// Disconnected by the person: kept, with its sessions as they were
    /// copied, and nothing reached there until it is connected again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// A remote as `remotes.json` has it, of now or from before a computer
/// had more than one way, when its one way was its own.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Kept {
    id: String,
    name: String,
    ways: Vec<Way>,
    using: Option<Way>,
    host: String,
    user: String,
    port: u16,
    off: bool,
}

impl From<Kept> for Remote {
    fn from(k: Kept) -> Remote {
        let mut ways = k.ways;
        if ways.is_empty() && !k.host.is_empty() {
            ways.push(Way { host: k.host, user: k.user, port: k.port });
        }
        Remote { id: k.id, name: k.name, ways, using: k.using, off: k.off }
    }
}

impl Remote {
    /// The way it is reached by: the one the person connected it by, else
    /// the one it last answered by, else its first.
    pub fn way(&self) -> Way {
        self.using
            .clone()
            .filter(|w| self.ways.contains(w))
            .or_else(|| probed(&self.id).and_then(|p| p.way).filter(|w| self.ways.contains(w)))
            .or_else(|| self.ways.first().cloned())
            .unwrap_or_default()
    }

    /// The address of the way it is reached by.
    pub fn address(&self) -> String {
        self.way().address()
    }
}

fn remotes_file() -> PathBuf {
    paths::state_dir().join("remotes.json")
}

static LOCK: Mutex<()> = Mutex::new(());

/// How long a file read is trusted before the file is looked at again.
/// The window asks for the remotes many times a frame, a session row
/// at a time; what this process writes is in the cache at once (`save`,
/// `keep_probe`), and only another process's write waits this long.
const LOOK_AGAIN: Duration = Duration::from_millis(500);

type Stamp = (u64, std::time::SystemTime);

fn stamp_of(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
}

/// The remotes as last read: the file, its stamp, when it was looked at.
struct KeptList {
    path: PathBuf,
    stamp: Option<Stamp>,
    looked: Instant,
    list: Arc<Vec<Remote>>,
}

static KEPT: Mutex<Option<KeptList>> = Mutex::new(None);

/// The remotes, shared: read again only when the file changed, and looked
/// at no more than every `LOOK_AGAIN`.
fn kept() -> Arc<Vec<Remote>> {
    let path = remotes_file();
    let mut cache = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.as_mut().filter(|c| c.path == path) {
        if c.looked.elapsed() < LOOK_AGAIN {
            return Arc::clone(&c.list);
        }
        let stamp = stamp_of(&path);
        if stamp == c.stamp {
            c.looked = Instant::now();
            return Arc::clone(&c.list);
        }
    }
    let stamp = stamp_of(&path);
    let list: Vec<Remote> = stamp.and_then(|_| paths::read_json(&path)).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let list = Arc::new(list);
    *cache = Some(KeptList { path, stamp, looked: Instant::now(), list: Arc::clone(&list) });
    list
}

/// The remotes, in the order they were added.
pub fn remotes() -> Vec<Remote> {
    kept().as_ref().clone()
}

pub fn find(id: &str) -> Option<Remote> {
    kept().iter().find(|d| d.id == id).cloned()
}

fn save(list: &[Remote]) -> std::io::Result<()> {
    let path = remotes_file();
    paths::write_json(&path, &serde_json::to_value(list).unwrap_or_default())?;
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some(KeptList { stamp: stamp_of(&path), path, looked: Instant::now(), list: Arc::new(list.to_vec()) });
    Ok(())
}

/// The remote an address names, before it is kept: the one kept with
/// that address, or a new one with an id of its own made from its address,
/// the same for the same address again, so a remote removed and added back
/// finds its copied sessions. Either way it is reached by that address
/// alone. Nothing is written: a remote is kept only once it answers
/// (`settle`).
pub fn draft(host: &str, user: &str, port: u16) -> Remote {
    let list = remotes();
    let host = host.trim().to_string();
    let user = user.trim().to_string();
    let way = Way { host: host.clone(), user, port };
    // Typed with no account, it is the way kept with the account that
    // answered then (`settle`).
    let same = |w: &Way| w.host == way.host && w.port == way.port && (way.user.is_empty() || w.user == way.user);
    if let Some((d, w)) = list.iter().find_map(|d| d.ways.iter().find(|w| same(w)).map(|w| (d, w.clone()))) {
        return Remote { ways: vec![w.clone()], using: Some(w), ..d.clone() };
    }
    let base = {
        let from = if host.parse::<std::net::IpAddr>().is_ok() { host.as_str() } else { host.split('.').next().unwrap_or(&host) };
        let s = paths::slugify(from, 32);
        if s.is_empty() { "computer".to_string() } else { s }
    };
    let mut id = base.clone();
    let mut n = 2;
    while list.iter().any(|d| d.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    Remote { id, name: host, ways: vec![way.clone()], using: Some(way), off: false }
}

/// Keep a remote (`keep_in`).
pub fn keep(d: &Remote) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    keep_in(&mut list, d);
    save(&list)
}

/// Keep a remote with its ways. One kept already takes the ways beside
/// its own and keeps its name; disconnected, it is connected by the way
/// it is given, and connected by another way, it stays on that one: a
/// way is changed only by disconnecting first.
fn keep_in(list: &mut Vec<Remote>, d: &Remote) {
    match list.iter_mut().find(|k| k.id == d.id) {
        Some(k) => {
            for w in &d.ways {
                if !k.ways.contains(w) {
                    k.ways.push(w.clone());
                }
            }
            if k.off && !d.off {
                k.off = false;
                k.using = d.using.clone();
            }
        }
        None => list.push(d.clone()),
    }
}

/// Keep a remote that just answered with `p` (`keep_in`). When a computer
/// kept already is the one it reached, the way is kept as another way to
/// that one (`join`). The remote it is kept as.
pub fn settle(d: &Remote, p: &Probe) -> std::io::Result<Remote> {
    let mut d = d.clone();
    let mut p = p.clone();
    // A way typed with no account is kept with the account that answered,
    // so every way says whom it signs in as, and goes on doing so from a
    // computer whose own account is named otherwise.
    if !p.user.is_empty() {
        for w in d.ways.iter_mut().chain(d.using.iter_mut()).chain(p.way.iter_mut()) {
            if w.user.is_empty() {
                w.user = p.user.clone();
            }
        }
    }
    let (d, p) = (&d, &p);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    let new = !list.iter().any(|k| k.id == d.id);
    keep_in(&mut list, d);
    let id = join(&mut list, &d.id, p, false).map(|(id, ..)| id).or_else(|| if new { revive(&mut list, &d.id, p) } else { None }).unwrap_or_else(|| d.id.clone());
    save(&list)?;
    if new && id != d.id {
        // What its probe left under an id never kept.
        let _ = std::fs::remove_file(probe_file(&d.id));
        let _ = std::fs::remove_dir(mirror_dir(&d.id));
        if let Some(m) = PROBES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            m.remove(&d.id);
        }
    }
    Ok(list.into_iter().find(|k| k.id == id).unwrap_or_else(|| d.clone()))
}

/// A computer saved again after it was removed, by whatever way: the new
/// remote `id` takes the removed one's id, so its copy and its sessions
/// are found again, and the name it had. Known by the answer its copy
/// kept (`same_machine`). The id it takes.
fn revive(list: &mut [Remote], id: &str, p: &Probe) -> Option<String> {
    let kept: Vec<String> = list.iter().map(|k| k.id.clone()).collect();
    let mut old: Vec<String> = std::fs::read_dir(mirror_root()).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !kept.contains(n)).collect();
    old.sort();
    let was = old.into_iter().find(|n| probed(n).is_some_and(|q| same_machine(&q, p)))?;
    let k = list.iter_mut().find(|k| k.id == id)?;
    k.id = was.clone();
    if let Some(name) = std::fs::read_to_string(name_file(&was)).ok().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
        k.name = name;
    }
    keep_probe(&was, p);
    Some(was)
}

/// Make one of a computer kept twice, each by a way of its own, now that
/// `id` answered with `p`: the one kept first takes the other's ways and
/// stays, connected by the way that answered, and the other goes, its copy
/// left on disk unread. The id that stays, when there were two, and the
/// one that went with where it stood.
pub fn join_same(id: &str, p: &Probe) -> Option<(String, usize, Remote)> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    let joined = join(&mut list, id, p, true)?;
    save(&list).ok()?;
    Some(joined)
}

/// `switch`: the one that stays is connected by the way `p` came by even
/// when it was connected by another (`join_same`); otherwise only when it
/// was disconnected (`settle`, as `keep_in`).
fn join(list: &mut Vec<Remote>, id: &str, p: &Probe, switch: bool) -> Option<(String, usize, Remote)> {
    let me = list.iter().position(|k| k.id == id)?;
    let other = list.iter().position(|k| k.id != id && probed(&k.id).is_some_and(|q| same_machine(&q, p)))?;
    let at = me.max(other);
    let gone = list.remove(at);
    let left = gone.clone();
    let kept = &mut list[me.min(other)];
    for w in gone.ways {
        if !kept.ways.contains(&w) {
            kept.ways.push(w);
        }
    }
    if switch || kept.off {
        kept.using = p.way.clone();
    }
    kept.off = kept.off && gone.off;
    keep_probe(&kept.id, p);
    Some((kept.id.clone(), at, left))
}

/// A kept way with no account takes the account that answered by it
/// (`settle`), and is the way in use, having answered. Whether it changed.
pub fn fill_account(id: &str, p: &Probe) -> bool {
    let Some(way) = p.way.clone().filter(|w| w.user.is_empty() && !p.user.is_empty()) else { return false };
    let full = Way { user: p.user.clone(), ..way.clone() };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    let Some(d) = list.iter_mut().find(|d| d.id == id && d.ways.contains(&way)) else { return false };
    if d.ways.contains(&full) {
        d.ways.retain(|w| *w != way);
    } else {
        for w in d.ways.iter_mut().filter(|w| **w == way) {
            *w = full.clone();
        }
    }
    if d.using.is_none() || d.using.as_ref() == Some(&way) {
        d.using = Some(full.clone());
    }
    let mut p = p.clone();
    p.way = Some(full);
    keep_probe(id, &p);
    save(&list).is_ok()
}

/// Whether two answers came from one computer: its own id, as the system
/// gives it, the same. An answer from before the id was asked is matched
/// by the computer's name, home and system.
pub fn same_machine(a: &Probe, b: &Probe) -> bool {
    match (&a.machine, &b.machine) {
        (Some(x), Some(y)) => !x.is_empty() && x == y,
        _ => !a.hostname.is_empty() && a.hostname == b.hostname && a.home == b.home && a.os == b.os,
    }
}

/// Keep the remote an address names (`draft`, `keep`), named `name` when
/// one is given.
pub fn add(host: &str, user: &str, port: u16, name: &str) -> std::io::Result<Remote> {
    let mut d = draft(host, user, port);
    if !name.trim().is_empty() {
        d.name = name.trim().to_string();
    }
    keep(&d)?;
    Ok(d)
}

/// Disconnect a remote, or connect it again by the way it had
/// (`Remote::off`).
pub fn set_off(id: &str, off: bool) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    if let Some(d) = list.iter_mut().find(|d| d.id == id) {
        d.off = off;
    }
    save(&list)
}

/// Connect a remote by one of its ways.
pub fn connect_by(id: &str, way: &Way) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    if let Some(d) = list.iter_mut().find(|d| d.id == id && d.ways.contains(way)) {
        d.using = Some(way.clone());
        d.off = false;
    }
    save(&list)
}

/// Forget one way to a remote; with none left, the remote (`remove`).
pub fn remove_way(id: &str, way: &Way) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    if let Some(d) = list.iter_mut().find(|d| d.id == id) {
        d.ways.retain(|w| w != way);
        if d.using.as_ref() == Some(way) {
            d.using = None;
        }
    }
    let (gone, list): (Vec<Remote>, Vec<Remote>) = list.into_iter().partition(|d| d.ways.is_empty());
    gone.iter().for_each(remember);
    save(&list)
}

/// Whether a remote is kept and connected: not disconnected by the person.
pub fn is_on(id: &str) -> bool {
    kept().iter().any(|d| d.id == id && !d.off)
}

/// Forget a remote. Its copied sessions stay on disk, unread, and come
/// back with it.
pub fn remove(id: &str) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (gone, list): (Vec<Remote>, Vec<Remote>) = remotes().into_iter().partition(|d| d.id == id);
    gone.iter().for_each(remember);
    save(&list)
}

/// A remote removed is remembered beside its copy, which stays: the name
/// it had, so the same computer saved again by any way comes back as it
/// was (`revive`).
fn remember(d: &Remote) {
    let _ = std::fs::create_dir_all(mirror_dir(&d.id));
    let _ = std::fs::write(name_file(&d.id), &d.name);
}

fn name_file(id: &str) -> PathBuf {
    mirror_dir(id).join("name")
}

/// Rename a remote in the window.
pub fn rename(id: &str, name: &str) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = remotes();
    if let Some(d) = list.iter_mut().find(|d| d.id == id) {
        d.name = name.trim().to_string();
    }
    save(&list)
}

// ------------------------------------------------------------ folders

/// A remote's folder as a session's folder is written.
pub fn folder(remote: &str, path: &str) -> String {
    format!("{SCHEME}{remote}{path}")
}

/// The remote and the path of a remote's folder; none for a folder here.
pub fn split(folder: &str) -> Option<(&str, &str)> {
    let rest = folder.strip_prefix(SCHEME)?;
    match rest.find('/') {
        Some(i) => Some((&rest[..i], &rest[i..])),
        None => Some((rest, "")),
    }
}

pub fn is_remote(folder: &str) -> bool {
    folder.starts_with(SCHEME)
}

/// The path alone, the remote's or this computer's.
pub fn path_of(folder: &str) -> &str {
    split(folder).map(|(_, p)| p).unwrap_or(folder)
}

/// Where a remote's sessions are copied.
pub fn mirror_dir(remote: &str) -> PathBuf {
    paths::root().join("remote").join(paths::safe_component(remote))
}

pub fn mirror_root() -> PathBuf {
    paths::root().join("remote")
}

/// Claude Code's projects as copied from a remote.
pub fn claude_projects(remote: &str) -> PathBuf {
    mirror_dir(remote).join(CLAUDE_PROJECTS)
}

/// Codex's home as copied from a remote.
pub fn codex_home(remote: &str) -> PathBuf {
    mirror_dir(remote).join(CODEX)
}

/// The remote a copied file is of, by where it is.
pub fn remote_of_path(path: &Path) -> Option<String> {
    let rest = path.strip_prefix(mirror_root()).ok()?;
    rest.components().next().map(|c| c.as_os_str().to_string_lossy().to_string())
}

// ------------------------------------------------------------ ssh

/// A string as one word of a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// The socket a remote's connections share, so each command after the
/// first starts in milliseconds. Short: a socket's path is limited.
#[cfg(unix)]
fn control_path() -> String {
    let dir = paths::run_dir().join("ssh");
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("%C").to_string_lossy().to_string();
    if p.len() < 60 {
        p
    } else {
        "/tmp/emaki-ssh-%C".to_string()
    }
}

/// ssh to a remote, with what every connection here asks: no question
/// typed (`BatchMode`; a key signs in), a new remote's key taken the
/// first time and checked after (`accept-new`, shown in Settings), a
/// dead link noticed, and on Unix one connection shared.
pub fn ssh(d: &Remote, tty: bool) -> Command {
    ssh_at(&d.way(), tty)
}

/// `ssh` by one way to a computer.
fn ssh_at(d: &Way, tty: bool) -> Command {
    let mut cmd = crate::process::command("ssh");
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "StrictHostKeyChecking=accept-new", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "-o", "Compression=yes", "-o", "LogLevel=ERROR"]);
    // A terminal has a connection of its own: one that goes through the
    // shared connection never tells the remote of a new size, and a
    // program there kept drawing for the size it began at.
    where_args(&mut cmd, d, !tty);
    cmd.arg(if tty { "-tt" } else { "-T" });
    cmd.args(target_args(d)).arg("--");
    // Locale and terminal are sent as the system's ssh sends them.
    cmd
}

/// Where ssh connects for a way: to the address its last knock was
/// answered at, when there is one, with the computer's key checked under
/// the name it is kept by; and on Unix, when `shared`, through the
/// connection its commands share.
fn where_args(cmd: &mut Command, d: &Way, shared: bool) {
    if let Some((addr, alias)) = answered_at(d) {
        cmd.args(["-o", &format!("HostName={}", ssh_host_name(&addr)), "-o", &format!("HostKeyAlias={alias}")]);
    }
    #[cfg(unix)]
    if shared {
        cmd.args(["-o", "ControlMaster=auto", "-o", &format!("ControlPath={}", control_path()), "-o", "ControlPersist=600"]);
    }
    #[cfg(not(unix))]
    let _ = shared;
}

/// The port, account and host ssh is given for a way.
fn target_args(d: &Way) -> Vec<String> {
    let mut args = Vec::new();
    if d.port != 0 {
        args.extend(["-p".to_string(), d.port.to_string()]);
    }
    if !d.user.is_empty() {
        args.extend(["-l".to_string(), d.user.clone()]);
    }
    args.push(d.host.clone());
    args
}

/// An address as ssh's `HostName` takes it: a link-local IPv6 address
/// with its scope, whose `%` is doubled since ssh expands `%` there.
pub fn ssh_host_name(addr: &std::net::SocketAddr) -> String {
    match addr {
        std::net::SocketAddr::V6(a) if a.scope_id() != 0 => format!("{}%%{}", a.ip(), a.scope_id()),
        a => a.ip().to_string(),
    }
}

/// The address each way's last knock was answered at, with the name its
/// key is kept under (`knock`).
static ANSWERED: Mutex<Option<HashMap<Way, (std::net::SocketAddr, String)>>> = Mutex::new(None);

fn answered_at(d: &Way) -> Option<(std::net::SocketAddr, String)> {
    ANSWERED.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(d).cloned()
}

fn set_answered(d: &Way, at: Option<(std::net::SocketAddr, String)>) {
    let mut kept = ANSWERED.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashMap::new);
    match at {
        Some(at) => kept.insert(d.clone(), at),
        None => kept.remove(d),
    };
}

/// Let go of the connection a way's commands share, for new ones: its
/// master stops taking them (`-O stop`) and ends once the sessions it
/// carries end, so a session still running on it goes on, and the next
/// command opens a connection of its own, which the rest then share. For
/// a connection that may have died with this computer's sleep or with the
/// network it was made on: ssh learns that only from its keep-alives,
/// seconds later, and every command meanwhile waits on it.
#[cfg(unix)]
fn drop_shared(d: &Way) {
    let mut cmd = crate::process::command("ssh");
    cmd.args(["-o", "BatchMode=yes", "-o", "LogLevel=QUIET"]);
    where_args(&mut cmd, d, true);
    cmd.args(["-O", "stop"]).args(target_args(d));
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(c) = cmd.spawn() {
        let _ = wait_output(c, Duration::from_secs(2));
    }
}

/// Off Unix no connection is shared, and each command makes its own.
#[cfg(not(unix))]
fn drop_shared(_d: &Way) {}

/// ssh running `script` in a POSIX shell there, whatever the account's
/// own shell is.
pub fn command(d: &Remote, script: &str, tty: bool) -> Command {
    command_at(&d.way(), script, tty)
}

fn command_at(d: &Way, script: &str, tty: bool) -> Command {
    let mut cmd = ssh_at(d, tty);
    cmd.arg(format!("exec /bin/sh -c {}", sh_quote(script)));
    cmd
}

/// Run a script there and take what it printed, within `timeout`.
pub fn run(d: &Remote, script: &str, timeout: Duration) -> Result<String, String> {
    run_at(&d.way(), script, timeout)
}

fn run_at(d: &Way, script: &str, timeout: Duration) -> Result<String, String> {
    let mut cmd = command_at(d, script, false);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
    let out = wait_output(child, timeout)?;
    if out.0 == Some(0) {
        Ok(out.1)
    } else {
        Err(ssh_error(&out.2, out.0))
    }
}

/// A child's exit code, stdout and stderr, killed past `timeout`.
pub(crate) fn wait_output(mut child: Child, timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = stdout.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SLOW.into());
            }
        }
    };
    Ok((code, out_t.join().unwrap_or_default(), err_t.join().unwrap_or_default()))
}

/// Why a link failed when the computer at a way's address offers another
/// key than the one this computer kept for it (`known_hosts`): the
/// computer was set up again or replaced under the same name, or the
/// address now leads to another. ssh refuses it, and so does every retry,
/// until the person trusts the new key (`forget_host_key`).
pub const KEY_CHANGED: &str = "its key is not the one this computer knows";

/// Take what this computer kept of the key at a way's address out of
/// `~/.ssh/known_hosts`, so the next connection by it takes the key it is
/// offered as a new computer's (`accept-new`): when the computer is
/// removed, or when the person trusts a key that changed. Every name ssh
/// may have kept it under is taken: the address as written, the name a
/// `~/.ssh/config` host stands for and its key alias, each with its port
/// where that is not 22. Nothing is asked of the computer itself.
pub fn forget_host_key(w: &Way) {
    let mut names: Vec<String> = vec![w.host.clone()];
    let mut port = if w.port == 0 { 22 } else { w.port };
    if let Ok(out) = crate::process::command("ssh").args(["-G", &w.host]).output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            match line.split_once(' ') {
                Some(("hostname", v)) | Some(("hostkeyalias", v)) if !v.is_empty() && v != "none" => names.push(v.to_string()),
                Some(("port", v)) if w.port == 0 => port = v.trim().parse().unwrap_or(22),
                _ => {}
            }
        }
    }
    names.sort();
    names.dedup();
    for name in names {
        let key = if port == 22 { name } else { format!("[{name}]:{port}") };
        let _ = crate::process::command("ssh-keygen").args(["-R", &key]).output();
    }
}

/// What went wrong, in a line: ssh's own words where it said any.
pub fn ssh_error(stderr: &str, code: Option<i32>) -> String {
    let line = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("");
    let lower = stderr.to_lowercase();
    if lower.contains("permission denied") {
        return DENIED.into();
    }
    if lower.contains("host key verification failed") || lower.contains("remote host identification has changed") {
        return KEY_CHANGED.into();
    }
    if lower.contains("could not resolve hostname") {
        return NO_NAME.into();
    }
    if lower.contains("connection refused") {
        return REFUSED.into();
    }
    if lower.contains("timed out") || lower.contains("not responding") || lower.contains("no route to host") || lower.contains("network is unreachable") || lower.contains("host is down") {
        return UNREACHABLE.into();
    }
    if !line.is_empty() {
        return line.chars().take(200).collect();
    }
    match code {
        Some(c) => format!("ssh ended with {c}"),
        None => "ssh was stopped".into(),
    }
}

/// Whether a failure is the computer not answering at all, which its
/// waking puts right: a time-out, no route, and for a computer that
/// answered before (`known`) its name not found, which is how a Mac's
/// name on the local network reads while it sleeps.
pub fn out_of_reach(e: &str, known: bool) -> bool {
    e == UNREACHABLE || e == SLOW || (known && e == NO_NAME)
}

// ------------------------------------------------------------ the probe

/// What a remote said of itself when last reached.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Probe {
    /// The login shell's `PATH`: an agent installed for the account is
    /// found where a terminal there finds it.
    pub path: String,
    pub home: String,
    /// `Darwin`, `Linux`.
    pub os: String,
    pub arch: String,
    pub hostname: String,
    pub claude: String,
    pub claude_version: String,
    pub codex: String,
    pub codex_version: String,
    /// Whether Claude Code there is signed in, as it says over ssh (`claude
    /// auth status`); `None` when it did not say. A Mac's keychain is
    /// locked to an ssh session, so one signed in at its own screen can
    /// say no here (`login`).
    #[serde(default)]
    pub claude_signed_in: Option<bool>,
    /// The same of Codex (`codex login status`).
    #[serde(default)]
    pub codex_signed_in: Option<bool>,
    /// The Antigravity CLI there, empty when it has none, and its version.
    #[serde(default)]
    pub agy: String,
    #[serde(default)]
    pub agy_version: String,
    /// Whether it is signed in there, as `agy models` says over ssh; a
    /// Mac's keychain locked to ssh can make it say no, as Claude Code's.
    #[serde(default)]
    pub agy_signed_in: Option<bool>,
    /// GitHub's command-line tool there, empty when it has none.
    #[serde(default)]
    pub gh: String,
    /// Whether git there signs in to GitHub with no one at the screen:
    /// GitHub's tool there is signed in, as it says over ssh, and git
    /// takes its sign-in from it (`github_from`). `None` when it did not
    /// say.
    #[serde(default)]
    pub github_signed_in: Option<bool>,
    /// The computer's own id, as its system gives it (a Mac's hardware
    /// UUID, Linux's machine id): the same by every way to it, so one
    /// computer is kept once (`same_machine`). `None` from before it was
    /// asked, empty when the system gave none.
    #[serde(default)]
    pub machine: Option<String>,
    /// The way it answered by.
    #[serde(default)]
    pub way: Option<Way>,
    /// What the computer is called by its person: a Mac's Computer Name
    /// (System Settings, General, About); empty elsewhere. `None` from
    /// before it was asked.
    #[serde(default)]
    pub computer: Option<String>,
    /// The account that answered.
    #[serde(default)]
    pub user: String,
    /// Whether it runs on its battery, as it last said: a laptop on its
    /// battery sleeps where nothing from the network wakes it. `None`
    /// where it has none or did not say.
    #[serde(default)]
    pub on_battery: Option<bool>,
    /// Whether its lid is shut, as it last said; `None` with no lid.
    #[serde(default)]
    pub lid_closed: Option<bool>,
}

impl Probe {
    /// Asleep where nothing reaches it until its person wakes it: on its
    /// battery. Plugged in, a Mac asleep wakes for a connection.
    pub fn sleeps_unreached(&self) -> bool {
        self.on_battery == Some(true)
    }

    /// Its power as a watch line says it (`power=<battery> <lid>`, each
    /// 1, 0 or nothing).
    fn take_power(&mut self, v: &str) {
        let mut it = v.split(' ');
        let bit = |b: Option<&str>| match b.map(str::trim) {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        };
        self.on_battery = bit(it.next());
        self.lid_closed = bit(it.next());
    }

    /// The name a computer is kept under when it is first saved: its
    /// person's name for it, else its host's name without the network's
    /// part.
    pub fn name(&self) -> String {
        match self.computer.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => c.to_string(),
            None => host_name(&self.hostname),
        }
    }
}

/// A host's name without the network's part: `pingfan-mba.local` is
/// `pingfan-mba`.
fn host_name(hostname: &str) -> String {
    hostname.trim_end_matches(".local").split('.').next().unwrap_or("").to_string()
}

impl Probe {
    pub fn has(&self, agent: crate::model::AgentId) -> bool {
        match agent {
            crate::model::AgentId::ClaudeCode => !self.claude.is_empty(),
            crate::model::AgentId::Codex => !self.codex.is_empty(),
            crate::model::AgentId::Antigravity => !self.agy.is_empty(),
            // Not looked for on another computer yet.
            crate::model::AgentId::Pi(_) => false,
        }
    }

    /// Whether the agent there is signed in, as it last said; `None` when
    /// it did not say.
    pub fn signed_in(&self, agent: crate::model::AgentId) -> Option<bool> {
        match agent {
            crate::model::AgentId::ClaudeCode => self.claude_signed_in,
            crate::model::AgentId::Codex => self.codex_signed_in,
            crate::model::AgentId::Antigravity => self.agy_signed_in,
            crate::model::AgentId::Pi(_) => None,
        }
    }

    /// The accounts it can be signed in to from here: each agent it has,
    /// and GitHub where GitHub's tool is there.
    pub fn accounts(&self) -> Vec<Account> {
        let mut out: Vec<Account> = crate::model::AgentId::all().into_iter().filter(|a| self.has(*a)).map(Account::Agent).collect();
        if !self.gh.is_empty() {
            out.push(Account::GitHub);
        }
        out
    }

    /// Whether it is signed in to `account`, as it last said.
    pub fn account_signed_in(&self, account: Account) -> Option<bool> {
        match account {
            Account::Agent(a) => self.signed_in(a),
            Account::GitHub => self.github_signed_in,
        }
    }
}

/// What a remote computer can be signed in to from Settings: one of its
/// agents, or GitHub, for git there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Account {
    Agent(crate::model::AgentId),
    GitHub,
}

impl Account {
    pub fn display_name(self) -> &'static str {
        match self {
            Account::Agent(a) => a.display_name(),
            Account::GitHub => "GitHub",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Account::Agent(a) => a.as_str(),
            Account::GitHub => "github",
        }
    }
}

fn probe_file(remote: &str) -> PathBuf {
    mirror_dir(remote).join("probe.json")
}

/// What each remote said when last reached, as `probed` last read it:
/// the file, its stamp, when it was looked at.
type KeptProbe = (PathBuf, Option<Stamp>, Instant, Option<Probe>);
static PROBES: Mutex<Option<HashMap<String, KeptProbe>>> = Mutex::new(None);

/// What the remote said when last reached, kept between launches. Read
/// again only when the file changed, looked at no more than every
/// `LOOK_AGAIN`: the window asks a session row at a time.
pub fn probed(remote: &str) -> Option<Probe> {
    let path = probe_file(remote);
    let mut cache = PROBES.lock().unwrap_or_else(|e| e.into_inner());
    let map = cache.get_or_insert_with(HashMap::new);
    if let Some((at, stamp, looked, p)) = map.get_mut(remote).filter(|(at, ..)| *at == path) {
        if looked.elapsed() < LOOK_AGAIN {
            return p.clone();
        }
        let now = stamp_of(at);
        if now == *stamp {
            *looked = Instant::now();
            return p.clone();
        }
    }
    let stamp = stamp_of(&path);
    let p: Option<Probe> = stamp.and_then(|_| paths::read_json(&path)).and_then(|v| serde_json::from_value(v).ok());
    map.insert(remote.to_string(), (path, stamp, Instant::now(), p.clone()));
    p
}

/// Keep what a remote said, on disk and in `probed`'s cache.
fn keep_probe(remote: &str, p: &Probe) {
    let path = probe_file(remote);
    let _ = std::fs::create_dir_all(mirror_dir(remote));
    let _ = paths::write_json(&path, &serde_json::to_value(p).unwrap_or_default());
    PROBES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(remote.to_string(), (path.clone(), stamp_of(&path), Instant::now(), Some(p.clone())));
}

/// The script that asks a remote what it has. The login shell is asked
/// for its `PATH` as a terminal there has it (interactive, so a `.zshrc`
/// that adds `~/.local/bin` counts), and the usual places an installer
/// puts an agent are added behind it.
const PROBE: &str = r#"
P=$("${SHELL:-/bin/sh}" -lic 'echo "__EMAKI__$PATH"' </dev/null 2>/dev/null | sed -n 's/^.*__EMAKI__//p' | tail -n 1)
case "$P" in *:*) ;; *\ *) P=$(printf %s "$P" | tr ' ' ':') ;; esac
[ -n "$P" ] || P="$PATH"
for d in "$HOME/.local/bin" "$HOME/.claude/local" "$HOME/.npm-global/bin" /opt/homebrew/bin /usr/local/bin; do
  case ":$P:" in *":$d:"*) ;; *) P="$P:$d" ;; esac
done
PATH="$P"; export PATH
echo "path=$P"
echo "home=$HOME"
echo "os=$(uname -s)"
echo "arch=$(uname -m)"
echo "hostname=$(hostname 2>/dev/null)"
m=$(ioreg -rd1 -c IOPlatformExpertDevice 2>/dev/null | sed -n 's/.*"IOPlatformUUID" = "\(.*\)".*/\1/p')
[ -n "$m" ] || m=$(cat /etc/machine-id /var/lib/dbus/machine-id 2>/dev/null | head -n 1)
echo "machine=$m"
echo "computer=$(scutil --get ComputerName 2>/dev/null)"
echo "user=$(id -un 2>/dev/null)"
c=$(command -v claude 2>/dev/null); echo "claude=$c"
[ -n "$c" ] && echo "claude_version=$(claude --version 2>/dev/null | head -n 1)"
x=$(command -v codex 2>/dev/null); echo "codex=$x"
[ -n "$x" ] && echo "codex_version=$(codex --version 2>/dev/null | head -n 1)"
a=$(command -v agy 2>/dev/null); echo "agy=$a"
[ -n "$a" ] && echo "agy_version=$(agy --version 2>/dev/null | head -n 1)"
g=$(command -v gh 2>/dev/null); echo "gh=$g"
"#;

/// A shell function that prints `power=<battery> <lid>`: 1 on its battery
/// or with its lid shut, 0 plugged in or open, nothing where it has no
/// battery or no lid. A Mac's from `pmset` and the IO registry; Linux's
/// from its power supplies and ACPI's lid. The watch asks it every
/// second: a Mac's lid, which only matters on its battery, is asked only
/// there, the search of the IO registry being most of what it costs.
const POWER: &str = r#"
emaki_power() {
  b=; l=
  if command -v pmset >/dev/null 2>&1; then
    case "$(pmset -g batt 2>/dev/null)" in *"Battery Power"*) b=1 ;; *"AC Power"*) b=0 ;; esac
    [ "$b" = 1 ] && case "$(ioreg -r -k AppleClamshellState -d 1 2>/dev/null)" in *'"AppleClamshellState" = Yes'*) l=1 ;; *'"AppleClamshellState" = No'*) l=0 ;; esac
  else
    for s in /sys/class/power_supply/*; do
      [ -r "$s/type" ] || continue
      case "$(cat "$s/type" 2>/dev/null)" in
        Mains|USB) [ "$(cat "$s/online" 2>/dev/null)" = 1 ] && b=0 ;;
        Battery) [ -z "$b" ] && b=1 ;;
      esac
    done
    for s in /proc/acpi/button/lid/*/state; do
      [ -r "$s" ] && case "$(cat "$s" 2>/dev/null)" in *closed*) l=1 ;; *open*) l=0 ;; esac
    done
  fi
  echo "power=$b $l"
}
"#;

/// What the agents there say of their sign-in, with `$c`, `$x`, `$a` and
/// `$g` the paths of Claude Code, Codex, the Antigravity CLI and GitHub's
/// tool. The Antigravity CLI has no command for it: its list of models,
/// which calls no model, is refused without a sign-in. Codex says it on
/// stderr. GitHub's is asked of GitHub itself, whose answer says whether
/// the sign-in it holds is good (the account's name) or why not, and of
/// git, which helper it takes GitHub's sign-in from.
const AUTH: &str = r#"
[ -n "$c" ] && echo "claude_auth=$(claude auth status 2>/dev/null | tr -d ' \t\n\r')"
[ -n "$x" ] && echo "codex_auth=$(codex login status 2>&1 | head -n 1)"
[ -n "$a" ] && echo "agy_auth=$(agy models 2>&1 | tail -n 1)"
if [ -n "$g" ]; then
  l=$(gh api user --hostname github.com --jq .login 2>&1); s=$?; echo "github_auth=$s:$(printf '%s\n' "$l" | tail -n 1)"
  echo "github_git=$(git config --get-urlmatch credential.helper https://github.com 2>/dev/null)"
fi
echo "end=1"
"#;

/// Ask a remote what it has, and keep the answer.
pub fn probe(d: &Remote) -> Result<Probe, String> {
    let way = reach(d)?;
    // The probe, its login shell started, may take longer than `REACH`.
    let out = run_at(&way, &format!("{PROBE}{POWER}emaki_power\n{AUTH}"), Duration::from_secs(30))?;
    let mut p = Probe { way: Some(way), ..Probe::default() };
    let mut ended = false;
    let mut github: (Option<String>, String) = (None, String::new());
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_string();
        match k {
            "path" => p.path = v,
            "home" => p.home = v,
            "os" => p.os = v,
            "arch" => p.arch = v,
            "hostname" => p.hostname = v,
            "machine" => p.machine = Some(v),
            "computer" => p.computer = Some(v),
            "user" => p.user = v,
            "claude" => p.claude = v,
            "claude_version" => p.claude_version = v.split_whitespace().next().unwrap_or("").to_string(),
            "codex" => p.codex = v,
            "codex_version" => p.codex_version = v.split_whitespace().last().unwrap_or("").to_string(),
            "claude_auth" => p.claude_signed_in = signed_in_from(&v),
            "codex_auth" => p.codex_signed_in = codex_signed_in_from(&v),
            "agy" => p.agy = v,
            "agy_version" => p.agy_version = v.split_whitespace().last().unwrap_or("").to_string(),
            "agy_auth" => p.agy_signed_in = agy_signed_in_from(&v),
            "gh" => p.gh = v,
            "github_auth" => github.0 = Some(v),
            "github_git" => github.1 = v,
            "power" => p.take_power(&v),
            "end" => ended = true,
            _ => {}
        }
    }
    if !ended || p.home.is_empty() {
        return Err(NOT_UNIX.into());
    }
    p.github_signed_in = github.0.and_then(|a| github_from(&a, &github.1));
    // Kept before its person's name for it was asked, under its host's
    // name, it takes the person's name now, once.
    if let Some(was) = probed(&d.id).filter(|o| o.computer.is_none()) {
        if find(&d.id).is_some_and(|k| k.name == host_name(&was.hostname)) && p.name() != host_name(&was.hostname) {
            let _ = rename(&d.id, &p.name());
        }
    }
    keep_probe(&d.id, &p);
    Ok(p)
}

/// The way a remote is connected by, when it answers within `REACH`. A
/// computer asleep, or one that took the connection and says nothing,
/// fails in a few seconds rather than being waited on: anything at all
/// and it is there.
pub fn reach(d: &Remote) -> Result<Way, String> {
    let way = d.way();
    if way.host.is_empty() {
        return Err(NO_ADDRESS.into());
    }
    run_at(&way, "echo emaki", REACH)?;
    Ok(way)
}

/// The command that starts `program` with `args` in a remote's folder,
/// on the remote: its login `PATH`, `env` set, in the folder or failing
/// with the folder named. `tty` gives it a terminal there.
pub fn agent_command(folder: &str, program: &str, args: &[String], env: &[(&str, &str)], tty: bool) -> Result<Command, String> {
    let (d, script) = agent_script(folder, program, args, env, Start::Exec)?;
    Ok(command(&d, &script, tty))
}

/// An interactive Claude Code in a remote's folder, on a terminal there,
/// as the argv of the `ssh -tt` that starts it: `args` are Claude Code's
/// own. Before it becomes Claude Code the script names its pid
/// (`pty::ANNOUNCE`), which Claude Code keeps, so its record in the
/// registry there is told from any other.
pub fn terminal_argv(folder: &str, args: &[String]) -> Result<Vec<String>, String> {
    let (d, script) = agent_script(folder, "claude", args, &[("COLORTERM", "truecolor")], Start::Announced)?;
    let cmd = command(&d, &script, true);
    let mut argv = vec![cmd.get_program().to_string_lossy().to_string()];
    argv.extend(cmd.get_args().map(|a| a.to_string_lossy().to_string()));
    Ok(argv)
}

/// How a script there starts its program.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    /// The script becomes the program.
    Exec,
    /// Its pid named first (`pty::ANNOUNCE`), then the script becomes it.
    Announced,
    /// With no terminal there a program does not hear its ssh end, and
    /// one that waits (a sign-in) would wait on after this computer let
    /// it go, cancelled or quit. So the script stays: it hands the
    /// program each line it is sent, through a pipe of its own, and when
    /// what it is sent ends, the connection gone for whatever reason, it
    /// ends the program. It ends with the program, as the program ended.
    Watched,
}

/// The watcher round a program (`Start::Watched`); `{cmd}` is the
/// program's own command. A job in the background reads nothing by
/// itself (its input is `/dev/null`), so the relay reads what the script
/// is sent from a copy kept first (4). The program is ended as well when
/// the script itself is (a hangup, a pipe gone), and killed outright if
/// it is still there two seconds after it was asked to end: a sign-in
/// left behind once outlived its script.
const WATCHED: &str = r#"exec 4<&0
f="${TMPDIR:-/tmp}/emaki-in-$$"; rm -f "$f"; mkfifo "$f" || exit 98
{cmd} <"$f" & p=$!
exec 3>"$f"; rm -f "$f"
end() { kill "$p" 2>/dev/null; ( sleep 2; kill -9 "$p" 2>/dev/null ) & }
trap 'end; exit 129' HUP TERM PIPE
( while IFS= read -r l; do printf '%s\n' "$l" >&3; done; end ) <&4 &
r=$!
wait "$p"; s=$?
kill "$r" 2>/dev/null
exit "$s""#;

fn agent_script(folder: &str, program: &str, args: &[String], env: &[(&str, &str)], start: Start) -> Result<(Remote, String), String> {
    let (id, path) = split(folder).ok_or_else(|| "not a remote computer's folder".to_string())?;
    let d = find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
    let probe = match probed(id) {
        Some(p) => p,
        None => probe(&d)?,
    };
    let mut script = String::new();
    if !probe.path.is_empty() {
        script.push_str(&format!("PATH={}; export PATH; ", sh_quote(&probe.path)));
    }
    if !path.is_empty() {
        script.push_str(&format!("cd {} || {{ echo {} >&2; exit 97; }}; ", sh_quote(path), sh_quote(&format!("the folder is not there: {path}"))));
    }
    if start == Start::Announced {
        script.push_str(&format!("printf '{}' \"$$\"; ", crate::pty::ANNOUNCE));
    }
    let mut cmd = String::new();
    if !env.is_empty() {
        cmd.push_str("env ");
        for (k, v) in env {
            cmd.push_str(&format!("{k}={} ", sh_quote(v)));
        }
    }
    cmd.push_str(&sh_quote(program));
    for a in args {
        cmd.push(' ');
        cmd.push_str(&sh_quote(a));
    }
    match start {
        Start::Watched => script.push_str(&format!("\n{}", WATCHED.replace("{cmd}", &cmd))),
        _ => script.push_str(&format!("exec {cmd}")),
    }
    Ok((d, script))
}

/// Whether `claude auth status` said it is signed in: its JSON, spaces
/// taken out.
fn signed_in_from(said: &str) -> Option<bool> {
    if said.contains("\"loggedIn\":true") {
        Some(true)
    } else if said.contains("\"loggedIn\":false") {
        Some(false)
    } else {
        None
    }
}

/// Whether `codex login status` said it is signed in: its first line.
fn codex_signed_in_from(said: &str) -> Option<bool> {
    if said.starts_with("Not logged in") {
        Some(false)
    } else if said.starts_with("Logged in") {
        Some(true)
    } else {
        None
    }
}

/// Whether the Antigravity CLI's list of models came, from its last line:
/// a model's slug and name, or the refusal of one not signed in.
fn agy_signed_in_from(said: &str) -> Option<bool> {
    if said.contains("sign in") {
        Some(false)
    } else if said.contains('\t') {
        Some(true)
    } else {
        None
    }
}

/// Whether git there signs in to GitHub with no one at the screen, from
/// what GitHub's tool said of its sign-in (`<exit>:<its last line>`,
/// the account's name when it is good) and the helper git takes GitHub's
/// sign-in from. A sign-in GitHub refused, or none, is no; a tool signed
/// in that git does not use is no as well, since git there is what a
/// push takes; an answer that is neither (no network) says nothing.
fn github_from(auth: &str, helper: &str) -> Option<bool> {
    let (code, said) = auth.split_once(':')?;
    if code == "0" && !said.trim().is_empty() {
        return Some(helper.contains("gh auth git-credential"));
    }
    let said = said.to_ascii_lowercase();
    ["401", "bad credentials", "gh auth login", "not logged", "no oauth token", "authentication"].iter().any(|w| said.contains(w)).then_some(false)
}

/// Ask the agents there again whether they are signed in, and keep the
/// answers with the rest of what the remote said. Off the window's
/// thread.
pub fn check_sign_ins(remote: &str) -> Result<Probe, String> {
    let d = find(remote).ok_or_else(|| format!("{remote} is not one of the devices in Settings, Connected Devices"))?;
    let mut p = match probed(remote) {
        Some(p) if !p.path.is_empty() => p,
        _ => return probe(&d),
    };
    let script = format!("PATH={}; export PATH; c=$(command -v claude 2>/dev/null); x=$(command -v codex 2>/dev/null); a=$(command -v agy 2>/dev/null); g=$(command -v gh 2>/dev/null)\n{AUTH}", sh_quote(&p.path));
    let out = run(&d, &script, Duration::from_secs(30))?;
    let (mut claude, mut codex, mut agy) = (None, None, None);
    let mut github: (Option<String>, String) = (None, String::new());
    for line in out.lines() {
        match line.split_once('=') {
            Some(("claude_auth", v)) => claude = signed_in_from(v.trim()),
            Some(("codex_auth", v)) => codex = codex_signed_in_from(v.trim()),
            Some(("agy_auth", v)) => agy = agy_signed_in_from(v.trim()),
            Some(("github_auth", v)) => github.0 = Some(v.trim().to_string()),
            Some(("github_git", v)) => github.1 = v.trim().to_string(),
            _ => {}
        }
    }
    (p.claude_signed_in, p.codex_signed_in, p.agy_signed_in) = (claude, codex, agy);
    p.github_signed_in = github.0.and_then(|a| github_from(&a, &github.1));
    keep_probe(remote, &p);
    Ok(p)
}

/// An agent's own sign-in on a remote, done from here, with no terminal
/// there and nothing done at its screen. Claude Code's `claude auth
/// login` prints the page to sign in at and waits for the code that page
/// shows, typed in the window (`finish`); it keeps the sign-in where it
/// can: a Mac's keychain is locked to ssh, and then it writes
/// `~/.claude/.credentials.json`, which every later ssh session reads.
/// Codex's `codex login --device-auth` prints a page and a code to type
/// there, and ends once the page has it (`wait`). GitHub's is its tool's
/// `gh auth login`, the same way as Codex's: its sign-in written to the
/// tool's own file there (`--insecure-storage`), since the keychain a
/// Mac would keep it in is locked to ssh, and git there then told to take
/// GitHub's sign-in from the tool (`gh auth setup-git`), so a push there
/// by anyone, an agent or a terminal, signs in.
pub struct Login {
    child: Mutex<Child>,
    stdin: Mutex<Option<std::process::ChildStdin>>,
    said: Arc<Mutex<String>>,
    account: Account,
    remote: String,
}

/// Where a sign-in begun says to go: the page, and for Codex the code to
/// type on it.
pub struct LoginPage {
    pub url: String,
    pub code: Option<String>,
}

impl Login {
    /// Start it, and wait for the page's address (and Codex's code).
    /// `BROWSER` is a program that does nothing, so no browser opens at
    /// the remote's screen.
    pub fn start(remote: &str, account: Account) -> Result<(Login, LoginPage), String> {
        // Codex and GitHub give a code to type on their page; Claude Code
        // a page that shows one to bring back.
        let codex = account != Account::Agent(crate::model::AgentId::ClaudeCode);
        let (program, args): (&str, Vec<String>) = match account {
            Account::Agent(crate::model::AgentId::ClaudeCode) => ("claude", vec!["auth".into(), "login".into()]),
            Account::Agent(crate::model::AgentId::Codex) => ("codex", vec!["login".into(), "--device-auth".into()]),
            Account::Agent(crate::model::AgentId::Antigravity) => return Err("the Antigravity CLI signs in on the remote's own screen".into()),
            Account::Agent(crate::model::AgentId::Pi(_)) => return Err("Pi signs in on the remote's own screen".into()),
            // The code is not put on the remote's clipboard: it is shown
            // and copied here.
            Account::GitHub => ("gh", ["auth", "login", "--hostname", "github.com", "--git-protocol", "https", "--web", "--clipboard=false", "--skip-ssh-key", "--insecure-storage"].map(String::from).to_vec()),
        };
        let name = account.display_name();
        // Watched there: a sign-in cancelled here, or left by a window
        // closed or an app quit, ends there with its connection.
        let (d, script) = agent_script(&folder(remote, ""), program, &args, &[("BROWSER", "true")], Start::Watched)?;
        let mut cmd = command(&d, &script, false);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
        let stdin = child.stdin.take();
        let said = Arc::new(Mutex::new(String::new()));
        for pipe in [child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn Read + Send>)].into_iter().flatten() {
            let said = Arc::clone(&said);
            std::thread::spawn(move || {
                let mut pipe = pipe;
                let mut buf = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    said.lock().unwrap_or_else(|e| e.into_inner()).push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            });
        }
        let login = Login { child: Mutex::new(child), stdin: Mutex::new(stdin), said, account, remote: remote.to_string() };
        let began = Instant::now();
        loop {
            let said = login.said();
            if let Some(url) = login_url(&said) {
                let code = device_code(&said);
                if !codex || code.is_some() {
                    return Ok((login, LoginPage { url, code }));
                }
            }
            if let Ok(Some(_)) = login.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait() {
                return Err(last_words(&login.said()).unwrap_or_else(|| format!("{name} there did not start its sign-in")));
            }
            if began.elapsed() > Duration::from_secs(40) {
                login.cancel();
                return Err(format!("{name} there did not answer in time"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn said(&self) -> String {
        self.said.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Hand it the code the page showed, and wait for it to end: `Ok`
    /// when it ended well, else its own last words.
    pub fn finish(&self, code: &str) -> Result<(), String> {
        let before = self.said().len();
        {
            let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
            let pipe = stdin.as_mut().ok_or("the sign-in has ended")?;
            pipe.write_all(format!("{}\n", code.trim()).as_bytes()).map_err(|e| e.to_string())?;
            let _ = pipe.flush();
        }
        let began = Instant::now();
        // A code it does not take, Claude Code says so and asks again,
        // still running: a line said after the code, with no end in a few
        // seconds, is why.
        let mut answered: Option<Instant> = None;
        loop {
            if let Ok(Some(st)) = self.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait() {
                let after = self.said();
                let tail = after.get(before..).unwrap_or("");
                return if st.success() { Ok(()) } else { Err(last_words(tail).or_else(|| last_words(&after)).unwrap_or_else(|| "the sign-in did not go through".into())) };
            }
            let tail = self.said().get(before..).unwrap_or("").to_string();
            if answered.is_none() && tail.contains('\n') && last_words(&tail).is_some() {
                answered = Some(Instant::now());
            }
            if answered.is_some_and(|at| at.elapsed() > Duration::from_secs(3)) {
                return Err(last_words(&tail).unwrap_or_else(|| "the sign-in did not go through".into()));
            }
            if began.elapsed() > Duration::from_secs(90) {
                self.cancel();
                return Err(format!("{} there did not answer in time", self.account.display_name()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Wait for a sign-in that ends by itself, Codex's once its page has
    /// the code: `Ok` when it ended well, else its own last words. Its
    /// code holds for fifteen minutes.
    pub fn wait(&self) -> Result<(), String> {
        let began = Instant::now();
        loop {
            if let Ok(Some(st)) = self.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait() {
                if !st.success() {
                    return Err(last_words(&plain(&self.said())).unwrap_or_else(|| "the sign-in did not go through".into()));
                }
                return if self.account == Account::GitHub { github_for_git(&self.remote) } else { Ok(()) };
            }
            if began.elapsed() > Duration::from_secs(16 * 60) {
                self.cancel();
                return Err("the code ran out".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// End it: its connection, and with it the agent there, which its
    /// script ends when what it is sent ends (`Start::Watched`).
    pub fn cancel(&self) {
        self.stdin.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Git there told to take GitHub's sign-in from GitHub's tool, signed in
/// just now: for github.com alone, the helpers it had before (a Mac's
/// keychain, locked to ssh) set aside there.
fn github_for_git(remote: &str) -> Result<(), String> {
    let d = find(remote).ok_or_else(|| format!("{remote} is not one of the devices in Settings, Connected Devices"))?;
    let path = probed(remote).map(|p| p.path).unwrap_or_default();
    let script = format!("{}gh auth setup-git --hostname github.com 2>&1", if path.is_empty() { String::new() } else { format!("PATH={}; export PATH; ", sh_quote(&path)) });
    run(&d, &script, Duration::from_secs(30)).map(|_| ())
}

impl Drop for Login {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The page `claude auth login` says to sign in at.
fn login_url(said: &str) -> Option<String> {
    let at = said.find("https://")?;
    let rest = &said[at..];
    let end = rest.find(|c: char| c.is_whitespace() || c == '\u{1b}' || c == '\u{7}').unwrap_or(rest.len());
    // Whole only once a line ends after it.
    (end < rest.len()).then(|| rest[..end].to_string())
}

/// What a program said, its colors taken out.
fn plain(said: &str) -> String {
    let mut out = String::with_capacity(said.len());
    let mut chars = said.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if c.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
                // An operating system command (a title, a pid named), to
                // its bell.
                Some(']') => for c in chars.by_ref() {
                    if c == '\u{7}' {
                        break;
                    }
                },
                _ => {}
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The code `codex login --device-auth` says to type on its page: the
/// first word after "one-time code" made of capitals and digits with a
/// hyphen in it.
fn device_code(said: &str) -> Option<String> {
    let text = plain(said);
    let rest = &text[text.to_ascii_lowercase().find("one-time code")?..];
    rest.split_whitespace().map(|w| w.trim_matches(|c: char| "().,:".contains(c))).find(|w| w.len() >= 6 && w.contains('-') && w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')).map(str::to_string)
}

/// The last line a program said that is not its prompt for the code.
fn last_words(said: &str) -> Option<String> {
    let said = plain(said);
    let line = said.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("Paste code")).last()?;
    let line = line.strip_prefix("Error:").unwrap_or(line).trim();
    Some(line.strip_prefix("Login failed:").unwrap_or(line).trim().to_string())
}

/// A file of this computer's put in the remote's temporary folder, for
/// an agent there to read: a picture pasted at its prompt, which names
/// a path there. Where it went, there. Off the window's thread.
pub fn put_file(remote: &str, file: &Path) -> Result<String, String> {
    let d = find(remote).ok_or_else(|| format!("{remote} is not one of the devices in Settings, Connected Devices"))?;
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let name: String = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '-' }).collect();
    let script = format!("d=\"${{TMPDIR:-/tmp}}\"; d=\"${{d%/}}/emaki-pasted\"; mkdir -p \"$d\" && f=\"$d/$$-{name}\" && cat > \"$f\" && printf '%s\\n' \"$f\"");
    let mut cmd = command(&d, &script, false);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    });
    let out = wait_output(child, Duration::from_secs(60))?;
    let _ = writer.join();
    match out {
        (Some(0), said, _) if !said.trim().is_empty() => Ok(said.trim().to_string()),
        (code, _, err) => Err(ssh_error(&err, code)),
    }
}

/// A shell in a remote's folder, on a terminal: the account's own login
/// shell, as a terminal there opens.
pub fn shell_argv(folder: &str) -> Option<Vec<String>> {
    let (id, path) = split(folder)?;
    let d = find(id)?;
    // Its pid named first (`pty::ANNOUNCE`), which tells the terminal
    // here that ssh is up and the size can be said again.
    let script = format!("cd {} 2>/dev/null; printf '{}' \"$$\"; exec \"${{SHELL:-/bin/sh}}\" -l", sh_quote(if path.is_empty() { "." } else { path }), crate::pty::ANNOUNCE);
    let cmd = command(&d, &script, true);
    let mut argv = vec![cmd.get_program().to_string_lossy().to_string()];
    argv.extend(cmd.get_args().map(|a| a.to_string_lossy().to_string()));
    Some(argv)
}

/// Whether a session's folder can be gone to: one here that is there, or
/// one of a remote in Settings, which is taken to be until the remote
/// says otherwise. Cheap, for the window as it draws.
pub fn is_there(folder: &str) -> bool {
    if folder.is_empty() {
        return false;
    }
    match split(folder) {
        Some((id, _)) => kept().iter().any(|d| d.id == id),
        None => Path::new(folder).is_dir(),
    }
}

/// Whether a folder is there on its remote. Asked of the remote, so off
/// the window's thread.
pub fn folder_on_remote(folder: &str) -> Result<bool, String> {
    let (id, path) = split(folder).ok_or_else(|| "not a remote computer's folder".to_string())?;
    let d = find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
    let out = run(&d, &format!("[ -d {} ] && echo yes || echo no", sh_quote(path)), Duration::from_secs(15))?;
    Ok(out.trim() == "yes")
}

/// Which of these folders of one remote (`ssh://<id>/<path>`) are not
/// there now, asked of it in one look: the window names a remote's
/// projects as it names this computer's, a folder that is gone giving
/// its name to the one that is there.
pub fn gone_folders(id: &str, folders: &std::collections::BTreeSet<String>) -> Result<HashSet<String>, String> {
    let d = find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
    let asked: Vec<(&String, &str)> = folders.iter().filter_map(|f| split(f).filter(|(of, p)| *of == id && !p.is_empty()).map(|(_, p)| (f, p))).collect();
    if asked.is_empty() {
        return Ok(HashSet::new());
    }
    let script: String = asked.iter().map(|(_, p)| format!("[ -d {q} ] || printf '%s\\n' {q}\n", q = sh_quote(p))).collect();
    let said = run(&d, &format!("{script}true"), Duration::from_secs(15))?;
    let missing: HashSet<&str> = said.lines().collect();
    Ok(asked.into_iter().filter(|(_, p)| missing.contains(p)).map(|(f, _)| f.clone()).collect())
}

/// The last `bytes` of each of these files on a remote, in one look: a
/// background command's output, which Claude Code writes there as the
/// command runs. A file that cannot be read is `None`.
pub fn tails(id: &str, paths: &[String], bytes: u64) -> Result<Vec<Option<String>>, String> {
    let d = find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    // Each file after a mark that says whether it was read.
    const MARK: &str = "\u{1e}emaki-tail\u{1e}";
    let script: String = paths.iter().map(|p| format!("if [ -r {q} ]; then printf '{MARK}1\\n'; tail -c {bytes} {q}; else printf '{MARK}0\\n'; fi\n", q = sh_quote(p))).collect();
    let said = run(&d, &format!("{script}true"), Duration::from_secs(10))?;
    let mut out: Vec<Option<String>> = said.split(MARK).skip(1).map(|part| part.strip_prefix("1\n").map(str::to_string)).collect();
    out.resize(paths.len(), None);
    Ok(out)
}

/// The folders in a remote's folder, for choosing one to start in: their
/// names, hidden ones left out, sorted. `~` and an empty path are home.
pub fn list_folders(remote: &str, path: &str) -> Result<(String, Vec<String>), String> {
    let d = self::find(remote).ok_or_else(|| format!("{remote} is not one of the devices in Settings, Connected Devices"))?;
    let at = if path.is_empty() || path == "~" { "\"$HOME\"".to_string() } else { sh_quote(path) };
    let script = format!("cd {at} || exit 3; pwd; for f in * ; do [ -d \"$f\" ] && printf '%s\\n' \"$f\"; done; true");
    let out = run(&d, &script, Duration::from_secs(15))?;
    let mut lines = out.lines();
    let here = lines.next().unwrap_or("").to_string();
    let mut names: Vec<String> = lines.filter(|l| !l.is_empty() && *l != "*").map(str::to_string).collect();
    names.sort_by_key(|n| n.to_lowercase());
    Ok((here, names))
}

// ------------------------------------------------------------ keys

/// This computer's public key, made when it has none: what a remote is
/// told to let in.
pub fn public_key() -> Result<String, String> {
    // A key the agent holds (1Password's, Secretive's) is the one ssh
    // signs in with first.
    if let Ok(o) = crate::process::command("ssh-add").arg("-L").stdin(Stdio::null()).output() {
        let listed = String::from_utf8_lossy(&o.stdout);
        if let Some(k) = listed.lines().find(|l| l.starts_with("ssh-") || l.starts_with("ecdsa-")).filter(|_| o.status.success()) {
            return Ok(k.trim().to_string());
        }
    }
    let ssh_dir = paths::home().join(".ssh");
    for name in ["id_ed25519.pub", "id_ecdsa.pub", "id_rsa.pub"] {
        if let Ok(k) = std::fs::read_to_string(ssh_dir.join(name)) {
            if !k.trim().is_empty() {
                return Ok(k.trim().to_string());
            }
        }
    }
    let _ = std::fs::create_dir_all(&ssh_dir);
    let key = ssh_dir.join("id_ed25519");
    let out = crate::process::command("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "emaki", "-f"])
        .arg(&key)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not make a key: {e}"))?;
    if !out.status.success() {
        return Err(format!("could not make a key: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    std::fs::read_to_string(ssh_dir.join("id_ed25519.pub")).map(|k| k.trim().to_string()).map_err(|e| e.to_string())
}

/// Let this computer in to a remote with the account's password, once:
/// its key added to the account's `authorized_keys` there, as
/// `ssh-copy-id` does. The password goes to ssh alone (`SSH_ASKPASS`)
/// and is kept nowhere.
#[cfg(unix)]
pub fn install_key(d: &Remote, password: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let key = public_key()?;
    let ask = paths::run_dir().join("askpass.sh");
    std::fs::write(&ask, "#!/bin/sh\nprintf '%s\\n' \"$EMAKI_SSH_PASSWORD\"\n").map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&ask, std::fs::Permissions::from_mode(0o700));
    let script = format!(
        "umask 077; mkdir -p \"$HOME/.ssh\" && touch \"$HOME/.ssh/authorized_keys\" && {{ grep -qxF {k} \"$HOME/.ssh/authorized_keys\" || printf '%s\\n' {k} >> \"$HOME/.ssh/authorized_keys\"; }}",
        k = sh_quote(&key)
    );
    let mut cmd = crate::process::command("ssh");
    let d = d.way();
    cmd.args(["-o", "StrictHostKeyChecking=accept-new", "-o", "ConnectTimeout=5", "-o", "PubkeyAuthentication=no", "-o", "PreferredAuthentications=keyboard-interactive,password", "-o", "NumberOfPasswordPrompts=1", "-o", "ControlMaster=no", "-o", "LogLevel=ERROR", "-T"]);
    if d.port != 0 {
        cmd.args(["-p", &d.port.to_string()]);
    }
    if !d.user.is_empty() {
        cmd.args(["-l", &d.user]);
    }
    cmd.arg(&d.host).arg("--").arg(format!("exec /bin/sh -c {}", sh_quote(&script)));
    cmd.env("SSH_ASKPASS", &ask).env("SSH_ASKPASS_REQUIRE", "force").env("DISPLAY", ":0").env("EMAKI_SSH_PASSWORD", password);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
    let (code, _, err) = wait_output(child, Duration::from_secs(30))?;
    if code == Some(0) {
        Ok(())
    } else {
        Err(ssh_error(&err, code))
    }
}

#[cfg(not(unix))]
pub fn install_key(_d: &Remote, _password: &str) -> Result<(), String> {
    Err("add this computer's key to the other computer by hand".into())
}

// ------------------------------------------------------------ this computer

/// What another computer needs to reach this one.
#[derive(Debug, Clone, Default)]
pub struct Here {
    /// Whether something answers on port 22: Remote Login is on.
    pub listening: bool,
    pub computer: String,
    pub address: String,
    pub account: String,
    /// Its ssh server's key, as ssh shows it the first time.
    pub host_key: String,
}

/// This computer as another one reaches it. Blocking for a moment.
pub fn here() -> Here {
    let listening = std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], 22)), Duration::from_millis(400)).is_ok();
    let computer = local_name();
    let address = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let account = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let host_key = ["/etc/ssh/ssh_host_ed25519_key.pub", "/etc/ssh/ssh_host_ecdsa_key.pub", "/etc/ssh/ssh_host_rsa_key.pub"]
        .iter()
        .find(|p| Path::new(p).exists())
        .and_then(|p| crate::process::command("ssh-keygen").args(["-l", "-f", p]).output().ok())
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1).map(str::to_string))
        .unwrap_or_default();
    Here { listening, computer, address, account, host_key }
}

fn local_name() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = crate::process::command("scutil").args(["--get", "LocalHostName"]).output() {
            let n = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !n.is_empty() {
                return format!("{n}.local");
            }
        }
    }
    crate::process::command("hostname").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

// ------------------------------------------------------------ the copy

/// A file there: its path under the remote's home, size and time.
#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

/// The `find` over what is copied, each file a line `size mtime path`,
/// as BSD's and GNU's `stat` each say it. `$N` is a `find` test that
/// comes first (`-newer` a mark), or nothing. Of Claude Code's registry
/// (`.claude/sessions`) only the records are copied, never the key
/// files beside them, which hold each inbox's token.
const FIND: &str = r#"
R=""; for r in .claude/projects .codex/sessions .codex/archived_sessions; do [ -d "$r" ] && R="$R $r"; done
[ -f .codex/session_index.jsonl ] && R="$R .codex/session_index.jsonl"
emaki_each() {
  if stat -c %s . >/dev/null 2>&1; then
    find "$@" -exec stat -c '%s %Y %n' {} + 2>/dev/null
  else
    find "$@" -exec stat -f '%z %m %N' {} + 2>/dev/null
  fi
}
emaki_find() {
  [ -n "$R" ] && emaki_each $R -type f $N
  [ -d .claude/sessions ] && emaki_each .claude/sessions -maxdepth 1 -type f -name '*.json' $N
  return 0
}
"#;

/// How much more than its size a record is asked for (`wants`).
const RECORD_ROOM: u64 = 1 << 16;

/// Where Claude Code's registry is copied, under a remote's copy.
const REGISTRY: &str = ".claude/sessions";

fn parse_stats(out: &str) -> Vec<Stat> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, ' ');
            let size = it.next()?.parse().ok()?;
            let mtime = it.next()?.parse().ok()?;
            let path = it.next()?.to_string();
            ok_path(&path).then_some(Stat { path, size, mtime })
        })
        .collect()
}

/// A path that stays inside what is copied.
fn ok_path(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.split('/').any(|c| c == "..") && (p.starts_with(".claude/projects/") || p.starts_with(".codex/") || is_record(p))
}

/// A record of the registry: `.claude/sessions/<pid>.json`.
fn is_record(p: &str) -> bool {
    p.strip_prefix(".claude/sessions/").and_then(|n| n.strip_suffix(".json")).is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// The remote's registry as copied here (`peer::records_in` reads it).
pub fn registry_dir(remote: &str) -> PathBuf {
    mirror_dir(remote).join(REGISTRY)
}

/// Every file that is copied, as it is there now.
pub fn list(d: &Remote) -> Result<Vec<Stat>, String> {
    let script = format!("cd \"$HOME\" || exit 1\nN=\n{FIND}\nemaki_find\n");
    run(d, &script, Duration::from_secs(120)).map(|o| parse_stats(&o))
}

/// What one look at a file asks for: from where, how much, and how far
/// back from there the copy is checked against the file.
struct Want {
    stat: Stat,
    from: u64,
    check: u64,
}

/// What a transcript is asked for: all it has when it is read, past the
/// size it had when it was looked at (`Want::asked`).
const TO_END: u64 = 1 << 40;

impl Want {
    /// How many bytes from `from` are asked for. A transcript is read to
    /// its end as it is then, after the records of the same fetch: the
    /// rows copied are never older than the record that says the turn
    /// is over. Read to the size it had a second before, the record came
    /// newer than the rows, and the window took a turn whose last rows
    /// had not come yet for one stopped, and put the message back.
    fn asked(&self) -> u64 {
        if self.stat.path.ends_with(".jsonl") { TO_END } else { self.stat.size - self.from }
    }
}

/// The bytes to ask for each file that changed: what was added to one
/// that grew, all of one that shrank or that is not a transcript.
fn wants(dir: &Path, there: &[Stat]) -> Vec<Want> {
    there
        .iter()
        .filter_map(|s| {
            let local = dir.join(&s.path);
            let meta = std::fs::metadata(&local).ok();
            let (len, mtime) = meta.map(|m| (m.len(), mtime_of(&m))).unwrap_or((0, i64::MIN));
            // A record is rewritten in place, its size and second often
            // the same, and is small: taken whole each time it is told.
            if is_record(&s.path) {
                // Asked for with room: rewritten as it is read, it may
                // have grown.
                return Some(Want { stat: Stat { size: s.size + RECORD_ROOM, ..s.clone() }, from: 0, check: 0 });
            }
            if len == s.size && (mtime == s.mtime || s.path.ends_with(".jsonl")) {
                return None;
            }
            // A transcript is written at its end: what was added is
            // asked for, with a little before it to check the copy
            // still begins as the file does.
            // The copy may be longer than the size looked at, read to
            // the end after the look (`Want::asked`): then the bytes
            // before that size are the check, and what the copy has past
            // them is checked too (`take_one`), not taken whole again.
            if s.path.ends_with(".jsonl") && len > 0 {
                let at = len.min(s.size);
                let check = at.min(256);
                return Some(Want { stat: s.clone(), from: at - check, check });
            }
            Some(Want { stat: s.clone(), from: 0, check: 0 })
        })
        .collect()
}

fn mtime_of(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// What comes after each file's bytes, so a file that was cut short as
/// it was read is told from one that was not.
const TRAILER: &[u8] = b"\n--emaki--\n";

/// The script that sends each file asked for on its stdin (`from len
/// path` a line): a line saying it with the length it has, its bytes,
/// and the trailer. A file that shrank or went since it was looked at
/// (a record of the registry, whose process ended) says how much it
/// has, which may be nothing.
const FETCH: &str = r#"
cd "$HOME" || exit 1
t="${TMPDIR:-/tmp}"; t="${t%/}/emaki-fetch-$$"
trap 'rm -f "$t"' EXIT
while IFS=' ' read -r from len p; do
  tail -c +$((from + 1)) "$p" 2>/dev/null | head -c "$len" > "$t"
  n=$(wc -c < "$t" | tr -d ' ')
  printf '%s %s %s\n' "$from" "$n" "$p"
  cat "$t"
  printf '\n--emaki--\n'
done
"#;

/// Copy what is asked for. Files whose copy no longer begins as they do
/// are named, to be copied whole.
fn fetch(d: &Remote, dir: &Path, wants: &[Want], records: &mut Vec<(String, Vec<u8>)>) -> Result<Vec<Stat>, String> {
    if wants.is_empty() {
        return Ok(Vec::new());
    }
    let mut cmd = command(d, FETCH, false);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let asks: String = wants.iter().map(|w| format!("{} {} {}\n", w.from, w.asked(), w.stat.path)).collect();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(asks.as_bytes());
    });
    let mut out = BufReader::with_capacity(1 << 20, child.stdout.take().ok_or("no stdout")?);
    let mut again = Vec::new();
    let mut result = Ok(());
    for w in wants {
        if let Err(e) = take_one(&mut out, dir, w, &mut again, records) {
            result = Err(e);
            break;
        }
    }
    let _ = writer.join();
    if result.is_err() {
        let _ = child.kill();
    }
    let err = child.stderr.take().map(|e| said_within(e, Duration::from_secs(2))).unwrap_or_default();
    let status = child.wait().ok();
    match result {
        Ok(()) => Ok(again),
        Err(_) if !err.trim().is_empty() => Err(ssh_error(&err, status.and_then(|s| s.code()))),
        Err(e) => Err(e),
    }
}

/// One file's answer, into its copy: written whole beside it and moved
/// in when asked for whole, else checked and added to its end. A record
/// of the registry is handed back in `records`, to be written once the
/// transcripts it speaks of are (`bring`).
fn take_one(out: &mut impl BufRead, dir: &Path, w: &Want, again: &mut Vec<Stat>, records: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut head = String::new();
    out.read_line(&mut head).map_err(|e| e.to_string())?;
    let mut it = head.trim_end_matches('\n').splitn(3, ' ');
    let (from, len, path) = (it.next().and_then(|s| s.parse::<u64>().ok()), it.next().and_then(|s| s.parse::<u64>().ok()), it.next().unwrap_or(""));
    let want = w.stat.size - w.from;
    let Some(len) = len.filter(|n| *n <= w.asked()) else { return Err("the remote computer's answer was not what was asked".into()) };
    if from != Some(w.from) || path != w.stat.path {
        return Err("the remote computer's answer was not what was asked".into());
    }
    let mut bytes = Vec::with_capacity(len.min(64 << 20) as usize);
    out.take(len).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut trailer = vec![0u8; TRAILER.len()];
    if bytes.len() as u64 != len || out.read_exact(&mut trailer).is_err() || trailer != TRAILER {
        return Err("the remote computer's answer was cut short".into());
    }
    // Shorter than it was when looked at: it changed or went as it was
    // read. Left as it is here; the watch tells of it again when it
    // changes.
    // A record is taken when it reads whole, as a rewrite caught part
    // way does not, and a broken record would read as its process gone.
    if is_record(path) {
        if len > 0 && len < want && serde_json::from_slice::<serde_json::Value>(&bytes).is_ok() {
            records.push((path.to_string(), bytes));
        }
        return Ok(());
    }
    if len < want {
        return Ok(());
    }
    let local = dir.join(&w.stat.path);
    if let Some(parent) = local.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Whole when asked for whole; one checked from its first byte (a
    // short copy, `wants`) is added to as any other.
    if w.check == 0 {
        paths::write_atomic(&local, &bytes).map_err(|e| e.to_string())?;
    } else {
        // The copy must hold what was fetched as far as both reach. It may
        // reach further: an Emaki without the lock (`copier`, before
        // 0.5.7) writes the same copy, and added some of the same rows
        // first. Only what lies past the copy's end is added then; taken
        // whole again instead, a long transcript crossed the network at
        // every change, and the conversation waited on it.
        let mut f = std::fs::OpenOptions::new().read(true).append(true).open(&local).map_err(|e| e.to_string())?;
        let have = f.metadata().map(|m| m.len()).unwrap_or(0);
        if have < w.from + w.check {
            again.push(w.stat.clone());
            return Ok(());
        }
        let held = (have.min(w.from + len) - w.from) as usize;
        let mut mine = vec![0u8; held];
        use std::io::Seek;
        let same = f.seek(std::io::SeekFrom::Start(w.from)).is_ok() && f.read_exact(&mut mine).is_ok() && mine == bytes[..held];
        if !same {
            again.push(w.stat.clone());
            return Ok(());
        }
        f.write_all(&bytes[held..]).map_err(|e| e.to_string())?;
    }
    if let Ok(f) = std::fs::File::options().write(true).open(&local) {
        let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(w.stat.mtime.max(0) as u64));
    }
    Ok(())
}

/// Bring the copy up to what the remote has, `files` of it, a batch at a
/// time so a first copy of a large history moves along. Codex's copy
/// follows its files out too (`prune`).
fn bring(d: &Remote, files: &[Stat], progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let dir = mirror_dir(&d.id);
    let mut todo = wants(&dir, files);
    // The records first, so the remote reads each before the transcripts
    // after it (`Want::asked`), and written last, once those are in.
    todo.sort_by_key(|w| !is_record(&w.stat.path));
    let mut records: Vec<(String, Vec<u8>)> = Vec::new();
    let total: u64 = todo.iter().map(|w| w.stat.size - w.from).sum();
    let mut done = 0u64;
    let mut rounds = 0;
    while !todo.is_empty() && rounds < 3 {
        rounds += 1;
        let mut again = Vec::new();
        let mut batch: Vec<Want> = Vec::new();
        let mut size = 0u64;
        let flush = |batch: &mut Vec<Want>, again: &mut Vec<Stat>, done: &mut u64, records: &mut Vec<(String, Vec<u8>)>| -> Result<(), String> {
            let n: u64 = batch.iter().map(|w| w.stat.size - w.from).sum();
            again.extend(fetch(d, &dir, batch, records)?);
            *done += n;
            progress(*done, total);
            batch.clear();
            Ok(())
        };
        for w in todo {
            size += w.stat.size - w.from;
            batch.push(w);
            if size > (48 << 20) || batch.len() >= 400 {
                flush(&mut batch, &mut again, &mut done, &mut records)?;
                size = 0;
            }
        }
        flush(&mut batch, &mut again, &mut done, &mut records)?;
        todo = again.into_iter().map(|stat| Want { stat, from: 0, check: 0 }).collect();
    }
    // A copy that failed part way writes none: the link starts again and
    // its catch-up brings every record anew.
    for (path, bytes) in records {
        let local = dir.join(&path);
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        paths::write_atomic(&local, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// One Emaki at a time writes a remote's copy: the copy is in
/// `~/.alkaline/emaki`, which the installed Emaki and a dev build beside it share,
/// and each has a link to the remote. Two writing it, one's append found
/// the copy changed under it and took the whole file again as it was a
/// second before, over the other's newer rows: the conversation's last
/// rows went and came back, and a long transcript crossed the network
/// again at every change. The lock is held while the link runs, and the
/// system lets it go with the process.
fn copier(dir: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(dir).ok()?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(".copier")).ok()?;
    f.try_lock().ok().map(|_| f)
}

/// Everything the remote has, brought into the copy.
fn catch_up(d: &Remote, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let files = list(d)?;
    bring(d, &files, progress)?;
    prune(d, &files);
    Ok(())
}

/// Codex's files gone from the remote go from the copy: Codex deletes
/// nothing by age, so one gone was moved (archived) or deleted there. So
/// do the registry's records of processes that have ended.
fn prune(d: &Remote, files: &[Stat]) {
    let dir = mirror_dir(&d.id);
    let there: std::collections::HashSet<&str> = files.iter().map(|s| s.path.as_str()).collect();
    let mut stack: Vec<PathBuf> = CODEX_ROOTS.iter().chain([&REGISTRY]).map(|r| dir.join(r)).collect();
    while let Some(p) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&p) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(&dir) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if !there.contains(rel.as_str()) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
}

/// How a remote's link stands, as the window says it.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum LinkState {
    #[default]
    Connecting,
    /// Copying what it has, so much of so much.
    Copying(u64, u64),
    Connected,
    /// Asleep where nothing reaches it, a laptop on its battery: it is
    /// knocked on until it wakes, and connected at once then.
    Asleep,
    /// Not answering at all, and not known to be asleep: off, or on a
    /// network this computer does not reach. Knocked on as one asleep.
    Unreachable,
    Failed(String),
}

impl LinkState {
    /// Down, and waiting on the computer itself to be back rather than
    /// on anything the person can change here.
    pub fn resting(&self) -> bool {
        matches!(self, LinkState::Asleep | LinkState::Unreachable)
    }
}

#[derive(Debug, Clone, Default)]
pub struct LinkStatus {
    pub state: LinkState,
    pub probe: Option<Probe>,
}

/// What a link does after an attempt to connect failed (`retry_for`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retry {
    /// The computer does not answer at all: it is knocked on until it
    /// does, and connected at once then.
    Knock,
    /// It answers, and ssh did not get through: the connection shared
    /// before is let go and it is tried at once by a new one, then every
    /// few seconds, saying why, with a knock before each.
    Afresh,
    /// ssh or its keys explain it (refused, a sign-in, a key, an answer
    /// that is not a Mac's or Linux's): said, and tried again after a
    /// wait that doubles to two minutes.
    Later,
}

/// What a link does after an attempt failed with `e`. `known`: the
/// computer answered once (`out_of_reach`). `answered`: its knock was
/// answered since the last time ssh got through, so a failure that reads
/// as no answer is ssh's own way to it, not the computer: a connection
/// shared from before that died with a sleep or a network, or an address
/// that leads nowhere. Knocked on again instead, the knock was answered
/// at once and the link stood at Connecting for good.
pub fn retry_for(e: &str, known: bool, answered: bool) -> Retry {
    let lasting = [DENIED, KEY_CHANGED, REFUSED, NO_ADDRESS, NOT_UNIX].contains(&e) || e.starts_with("could not start ssh") || (e == NO_NAME && !known);
    if lasting {
        Retry::Later
    } else if out_of_reach(e, known) && !answered {
        Retry::Knock
    } else {
        Retry::Afresh
    }
}

/// Whether this computer slept between two looks that were `steady`
/// apart on the steady clock and `wall` on the wall's: the steady clock
/// stands still while the computer sleeps.
pub fn slept_between(steady: Duration, wall: Duration) -> bool {
    wall > steady + Duration::from_secs(3)
}

/// The two clocks, to tell when this computer slept (`slept_between`).
struct Clocks {
    steady: Instant,
    wall: std::time::SystemTime,
}

impl Clocks {
    fn now() -> Clocks {
        Clocks { steady: Instant::now(), wall: std::time::SystemTime::now() }
    }

    /// Whether this computer slept since the last look, and look again.
    fn slept(&mut self) -> bool {
        let now = Clocks::now();
        let slept = slept_between(now.steady.duration_since(self.steady), now.wall.duration_since(self.wall).unwrap_or_default());
        *self = now;
        slept
    }
}

/// What a killed child said on stderr, waited on for `within` at most.
/// Through the shared connection the stream is held by ssh's master as
/// well, which closes it only once the remote closes the session: over a
/// connection that died, not until ssh's keep-alives end the master.
fn said_within(err: impl Read + Send + 'static, within: Duration) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut err = err;
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    rx.recv_timeout(within).unwrap_or_default()
}

/// The watch kept running on a remote while it is linked: once a second,
/// each file of the copied ones changed since the look before, as `FIND`
/// says it, its power as `POWER` says it when that changed (`@power=…`),
/// then a `.` so a link that broke is known by its silence and a watch
/// whose link broke ends at its next write. The mark it compares with is
/// a file of its own in the remote's temporary folder.
const WATCH: &str = r#"
cd "$HOME" || exit 1
m="${TMPDIR:-/tmp}/emaki-watch-$$"
: > "$m"
trap 'rm -f "$m" "$m.n"' EXIT
trap 'exit 0' INT TERM HUP PIPE
w=
while :; do
  : > "$m.n"
  N="-newer $m"
  emaki_find
  mv -f "$m.n" "$m"
  n=$(emaki_power)
  [ "$n" = "$w" ] || { echo "@$n"; w=$n; }
  echo .
  sleep 1
done
"#;

/// How a watch ended.
enum Ended {
    /// Stopped from here.
    Stopped,
    /// Gone to sleep where nothing reaches it: it said so itself, its lid
    /// shut on its battery, or its name left the network on its battery.
    Asleep,
    /// Gone quiet or cut off, as a computer asleep, off or away is.
    Silent,
    Failed(String),
}

/// A remote's link: its sessions copied and kept up to date for as long
/// as it runs, reconnecting after a break. `changed` is told each time
/// the copy changed; `status` how the link stands.
pub struct Link {
    pub remote: Remote,
    stop: Arc<AtomicBool>,
    poke: Arc<AtomicBool>,
    /// Rung with a stop or a poke, which are set under its lock, so a
    /// link resting wakes at once (`rest`).
    bell: Arc<(Mutex<()>, Condvar)>,
    /// Its computer's name left the local network (`nearby`).
    gone: Arc<AtomicBool>,
    /// This computer slept while the link rested (`rest`): the connection
    /// shared from before is let go before the next attempt.
    woke: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Link {
    pub fn start(remote: Remote, status: Arc<dyn Fn(&str, LinkStatus) + Send + Sync>, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Link> {
        let link = Arc::new(Link { remote, stop: Arc::new(AtomicBool::new(false)), poke: Arc::new(AtomicBool::new(false)), bell: Arc::default(), gone: Arc::new(AtomicBool::new(false)), woke: Arc::new(AtomicBool::new(false)), child: Arc::new(Mutex::new(None)) });
        nearby::follow(&link);
        let me = Arc::clone(&link);
        let _ = std::thread::Builder::new().name(format!("emaki-remote-{}", me.remote.id)).spawn(move || me.run(status, changed));
        link
    }

    /// Stop it for good: the remote was removed or the app quits.
    pub fn stop(&self) {
        self.ring(&self.stop);
        if let Some(mut c) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Try again now, not after the wait a failure set.
    pub fn retry(&self) {
        self.ring(&self.poke);
    }

    /// Set a flag `rest` wakes for, and wake it.
    fn ring(&self, flag: &AtomicBool) {
        let (lock, bell) = &*self.bell;
        let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
        flag.store(true, Ordering::Relaxed);
        bell.notify_all();
    }

    /// Wait `secs`, or less: until it is stopped, poked (at once, by the
    /// bell), or this computer itself slept, which the wall's clock
    /// passing the steady one shows (a steady clock stands still while
    /// the computer sleeps), looked at once a second. Woken, the network
    /// it is on may be another, and what was out of reach is asked again
    /// at once.
    fn rest(&self, secs: u64) {
        let until = Instant::now() + Duration::from_secs(secs);
        let mut clocks = Clocks::now();
        let (lock, bell) = &*self.bell;
        let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !self.stopped() && !self.poke.swap(false, Ordering::Relaxed) {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
            held = bell.wait_timeout(held, left.min(Duration::from_secs(1))).unwrap_or_else(|e| e.into_inner()).0;
            if clocks.slept() {
                self.woke.store(true, Ordering::Relaxed);
                break;
            }
        }
    }

    /// How a computer that does not answer stands: asleep where it is a
    /// laptop on its battery as it last said, else out of reach.
    fn resting_state(&self) -> LinkState {
        if probed(&self.remote.id).is_some_and(|p| p.sleeps_unreached()) { LinkState::Asleep } else { LinkState::Unreachable }
    }

    /// Knock until the computer answers, for as long as the link runs:
    /// at once, then every `KNOCK_EVERY` seconds, and at once again when
    /// poked (its name back on the network, this computer awake, the
    /// person's Connect). `state` is said once a knock has gone
    /// unanswered, or before the first when `sure` (it said it sleeps), so
    /// a link cut for a moment goes back up without a word. False once
    /// stopped.
    fn wait_awake(&self, state: LinkState, sure: bool, say: &dyn Fn(LinkState, Option<Probe>)) -> bool {
        // A poke from before (its name seen on the network while it was
        // linked) is not a sign it woke.
        self.poke.store(false, Ordering::Relaxed);
        if sure {
            say(state.clone(), probed(&self.remote.id));
            // It sleeps within seconds of saying so, and a knock before
            // then is answered.
            self.rest(KNOCK_EVERY);
        }
        let mut said = sure;
        // Answers while its lid is shut on its battery, one after another.
        let mut dozing = 0;
        while !self.stopped() {
            if knock(&self.remote.way()) {
                // Asleep, a Mac wakes in the background now and then for
                // a while (a dark wake) with its lid still shut, and goes
                // back to sleep: its power is asked, and only a lid opened
                // or a charger plugged in is woken. Answering for a minute
                // on end, it is kept awake by other means.
                if state != LinkState::Asleep || dozing >= 60 / KNOCK_EVERY || !self.doze() {
                    return !self.stopped();
                }
                dozing += 1;
            } else {
                dozing = 0;
            }
            if !said {
                say(state.clone(), probed(&self.remote.id));
                said = true;
            }
            self.rest(KNOCK_EVERY);
        }
        false
    }

    /// Whether the computer, answering, is shut on its battery as it was
    /// when it slept: asked in one short command, and kept.
    fn doze(&self) -> bool {
        let Ok(out) = run_at(&self.remote.way(), &format!("{POWER}emaki_power\n"), REACH) else { return false };
        let Some(v) = out.lines().find_map(|l| l.strip_prefix("power=")) else { return false };
        let Some(mut p) = probed(&self.remote.id) else { return false };
        p.take_power(v);
        keep_probe(&self.remote.id, &p);
        p.sleeps_unreached() && p.lid_closed == Some(true)
    }

    fn run(self: Arc<Self>, status: Arc<dyn Fn(&str, LinkStatus) + Send + Sync>, changed: Arc<dyn Fn() + Send + Sync>) {
        let id = self.remote.id.clone();
        // A link stopped says nothing more: one started in its place for
        // the same remote speaks for it, and a word from a probe this one
        // was still waiting on came after the new one's.
        let say = |state: LinkState, probe: Option<Probe>| {
            if !self.stopped() {
                status(&id, LinkStatus { state, probe })
            }
        };
        let known = || probed(&id).is_some();
        let mut wait = 5;
        // Set while the computer does not answer: knocked on until it
        // does, and whether it is known to sleep.
        let mut resting: Option<(LinkState, bool)> = None;
        // Its knock was answered since ssh last got through (`retry_for`).
        let mut answered = false;
        // Attempts by a new connection since ssh last got through.
        let mut afresh = 0u32;
        // After a failed attempt, what `retry_for` says done; a resting
        // state when it is to be knocked on.
        let failed = |e: String, known: bool, answered: bool, afresh: &mut u32, wait: &mut u64, probe: Option<Probe>| -> Option<(LinkState, bool)> {
            match retry_for(&e, known, answered) {
                Retry::Knock => Some((self.resting_state(), false)),
                Retry::Afresh => {
                    drop_shared(&self.remote.way());
                    *afresh += 1;
                    // The first at once, without a word: the connection
                    // let go is most often all that was wrong.
                    if *afresh == 1 {
                        return None;
                    }
                    say(LinkState::Failed(e), probe);
                    self.rest(KNOCK_EVERY);
                    Some((self.resting_state(), false))
                }
                Retry::Later => {
                    say(LinkState::Failed(e), probe);
                    self.rest(*wait);
                    *wait = (*wait * 2).min(120);
                    None
                }
            }
        };
        while !self.stopped() {
            if let Some((state, sure)) = resting.take() {
                if !self.wait_awake(state, sure, &say) {
                    return;
                }
                answered = true;
            }
            // This computer slept: the connection shared from before may
            // have died with it, and nothing waits on it to find out.
            if self.woke.swap(false, Ordering::Relaxed) {
                drop_shared(&self.remote.way());
            }
            say(LinkState::Connecting, probed(&id));
            let probe = match probe(&self.remote) {
                Ok(p) => {
                    fill_account(&id, &p);
                    p
                }
                Err(e) => {
                    resting = failed(e, known(), answered, &mut afresh, &mut wait, probed(&id));
                    continue;
                }
            };
            let mut copier = copier(&mirror_dir(&id));
            let copied = match copier {
                Some(_) => {
                    let p = probe.clone();
                    catch_up(&self.remote, &|done, total| {
                        if total > (8 << 20) {
                            say(LinkState::Copying(done, total), Some(p.clone()));
                        }
                    })
                }
                None => Ok(()),
            };
            match copied {
                Err(e) => {
                    resting = failed(e, true, answered, &mut afresh, &mut wait, Some(probe));
                    continue;
                }
                Ok(()) => {}
            }
            changed();
            say(LinkState::Connected, Some(probe.clone()));
            (wait, answered, afresh) = (5, false, 0);
            self.gone.store(false, Ordering::Relaxed);
            match self.watch(&changed, &mut copier) {
                Ended::Stopped => return,
                Ended::Asleep => resting = Some((LinkState::Asleep, true)),
                Ended::Silent => resting = Some((self.resting_state(), false)),
                Ended::Failed(e) => {
                    say(LinkState::Failed(e), Some(probe));
                    self.rest(wait);
                }
            }
        }
    }

    /// Follow the remote's files until the link breaks: each change
    /// copied as it is told, while this Emaki is the one that copies
    /// (`copier`); the other only follows, for how the link stands, and
    /// takes over at the first tick it can. How it ended.
    fn watch(&self, changed: &Arc<dyn Fn() + Send + Sync>, copier: &mut Option<std::fs::File>) -> Ended {
        let script = format!("{FIND}\n{POWER}\n{WATCH}");
        let mut cmd = command(&self.remote, &script, false);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return Ended::Failed(format!("could not start ssh: {e}")),
        };
        let out = child.stdout.take();
        let err = child.stderr.take();
        *self.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        let Some(out) = out else { return Ended::Failed("no answer".into()) };
        let last = Arc::new(Mutex::new(Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
        {
            let tx = tx.clone();
            let last = Arc::clone(&last);
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    *last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                    if tx.send(Some(line)).is_err() {
                        break;
                    }
                }
                let _ = tx.send(None);
            });
        }
        let id = &self.remote.id;
        let mut pending: HashMap<String, Stat> = HashMap::new();
        // The watch says its power first as it begins: shut on its battery
        // then, it is kept awake by other means, and only a change to
        // that is a sleep.
        let mut first_power = true;
        // A failure of a copy is the link's own when the computer stopped
        // answering under it.
        let broke = |e: String| if out_of_reach(&e, true) { Ended::Silent } else { Ended::Failed(e) };
        let mut clocks = Clocks::now();
        let ended = loop {
            if self.stopped() {
                break Ended::Stopped;
            }
            // This computer slept: what starts from now opens a connection
            // of its own, and the watch goes on while its lines do.
            if clocks.slept() {
                drop_shared(&self.remote.way());
            }
            // A line comes every second. Plugged in, a Mac asleep wakes
            // for each and the lines come in bursts, so fifteen seconds
            // without one is a link gone; on its battery nothing wakes it,
            // and six is.
            let battery = probed(id).is_some_and(|p| p.sleeps_unreached());
            if self.gone.swap(false, Ordering::Relaxed) && battery {
                break Ended::Asleep;
            }
            let quiet = Duration::from_secs(if battery { 6 } else { 15 });
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(Some(line)) if line == "." => {
                    if copier.is_none() {
                        pending.clear();
                        // The other Emaki let go: the copy is brought up
                        // to the remote's whole, as the link's start does.
                        if let Some(lock) = self::copier(&mirror_dir(id)) {
                            *copier = Some(lock);
                            match catch_up(&self.remote, &|_, _| {}) {
                                Ok(()) => changed(),
                                Err(e) => break broke(e),
                            }
                        }
                    } else if !pending.is_empty() {
                        let files: Vec<Stat> = pending.drain().map(|(_, s)| s).collect();
                        match bring(&self.remote, &files, &|_, _| {}) {
                            Ok(()) => changed(),
                            Err(e) => break broke(e),
                        }
                    }
                }
                Ok(Some(line)) if line.starts_with("@power=") => {
                    // Kept with what it said of itself, so a link made
                    // again later knows it as the computer last said.
                    if let Some(mut p) = probed(id) {
                        p.take_power(&line["@power=".len()..]);
                        keep_probe(id, &p);
                        // Shut on its battery, it sleeps in a moment.
                        if !std::mem::take(&mut first_power) && p.sleeps_unreached() && p.lid_closed == Some(true) {
                            break Ended::Asleep;
                        }
                    }
                }
                Ok(Some(line)) => {
                    for s in parse_stats(&line) {
                        pending.insert(s.path.clone(), s);
                    }
                }
                Ok(None) => break Ended::Silent,
                Err(_) if last.lock().unwrap_or_else(|e| e.into_inner()).elapsed() > quiet => break Ended::Silent,
                Err(_) => {}
            }
        };
        if let Some(mut c) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        // ssh's own word on why the connection closed: a refusal, a key
        // or a sign-in is a failure to show, anything else (a pipe broken,
        // a server not responding) the link gone quiet.
        if let (Ended::Silent, Some(e)) = (&ended, err) {
            let s = said_within(e, Duration::from_secs(1));
            let e = ssh_error(&s, None);
            if [KEY_CHANGED, DENIED, REFUSED].contains(&e.as_str()) {
                return Ended::Failed(e);
            }
        }
        ended
    }
}

/// Whether anything answers at a way's ssh port, without signing in or
/// running anything there: cheap enough to ask every few seconds of a
/// computer asleep, which on its battery does not wake for it. A refusal
/// is an answer (it is awake, its ssh server off), and the link's own
/// connection says why. A way that goes through another host
/// (`ProxyJump`, `ProxyCommand`) is asked by ssh itself.
///
/// The address that took the connection is kept, and ssh connects there
/// after (`where_args`): ssh tries a name's addresses one after another,
/// all within its one `ConnectTimeout`, and a Mac's name on the local
/// network has several (Wi-Fi, a cable between two Macs, AWDL), of which
/// some lead nowhere for a while after a wake. The knock, trying them all
/// at once, is answered while ssh by the name can spend its time on one
/// that leads nowhere.
pub fn knock(w: &Way) -> bool {
    let Some(((host, port), alias)) = knock_target(w) else {
        return match run_at(w, "echo emaki", REACH) {
            Ok(_) => true,
            Err(e) => !out_of_reach(&e, true),
        };
    };
    // What one address said: it took the connection, it refused it, or
    // nothing.
    enum Said {
        Took(std::net::SocketAddr),
        Refused,
        Nothing,
    }
    let (tx, rx) = std::sync::mpsc::channel::<Said>();
    // Names are looked up and every address tried at once.
    std::thread::spawn(move || {
        use std::net::ToSocketAddrs;
        let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else {
            let _ = tx.send(Said::Nothing);
            return;
        };
        for a in addrs {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let said = match std::net::TcpStream::connect_timeout(&a, KNOCK) {
                    Ok(_) => Said::Took(a),
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Said::Refused,
                    Err(_) => Said::Nothing,
                };
                let _ = tx.send(said);
            });
        }
    });
    let until = Instant::now() + KNOCK;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(Said::Took(a)) => {
                set_answered(w, Some((a, alias)));
                return true;
            }
            // Awake with its ssh server off: ssh, by the name, says so.
            Ok(Said::Refused) => {
                set_answered(w, None);
                return true;
            }
            Ok(Said::Nothing) => {}
            Err(_) => break,
        }
    }
    set_answered(w, None);
    false
}

/// Where a way's ssh connects to, as ssh's own settings make it (`ssh -G`:
/// a host of `~/.ssh/config`, its `HostName` and `Port`), and the name its
/// key is kept under there, kept a while; `None` for a way that goes
/// through another host.
type Target = ((String, u16), String);

fn knock_target(w: &Way) -> Option<Target> {
    static SEEN: Mutex<Option<HashMap<Way, (Instant, Option<Target>)>>> = Mutex::new(None);
    if let Some((at, t)) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(w) {
        if at.elapsed() < Duration::from_secs(600) {
            return t.clone();
        }
    }
    let mut cmd = crate::process::command("ssh");
    cmd.arg("-G");
    if w.port != 0 {
        cmd.args(["-p", &w.port.to_string()]);
    }
    if !w.user.is_empty() {
        cmd.args(["-l", &w.user]);
    }
    cmd.arg(&w.host).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let out = cmd.spawn().ok().and_then(|c| wait_output(c, Duration::from_secs(3)).ok()).map(|o| o.1).unwrap_or_default();
    let t = knock_target_from(&out, w).map(|t| {
        let alias = key_alias_from(&out, &t);
        (t, alias)
    });
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(w.clone(), (Instant::now(), t.clone()));
    t
}

/// The name ssh keeps a way's key under in `known_hosts`: its
/// `HostKeyAlias` where `~/.ssh/config` gives one, else the host it
/// connects to, with the port in brackets where that is not 22. Given to
/// ssh with an address in place of the name, so the key is checked as it
/// was by the name, never taken anew under the address.
fn key_alias_from(config: &str, (host, port): &(String, u16)) -> String {
    let given = config.lines().find_map(|l| l.strip_prefix("hostkeyalias ")).map(str::trim).filter(|v| !v.is_empty() && *v != "none");
    match given {
        Some(a) => a.to_string(),
        None if *port == 22 => host.clone(),
        None => format!("[{host}]:{port}"),
    }
}

fn knock_target_from(config: &str, w: &Way) -> Option<(String, u16)> {
    let (mut host, mut port) = (w.host.trim_matches(['[', ']']).to_string(), if w.port != 0 { w.port } else { 22 });
    for line in config.lines() {
        let Some((k, v)) = line.split_once(' ') else { continue };
        let v = v.trim();
        match k {
            "hostname" => host = v.trim_matches(['[', ']']).to_string(),
            "port" => port = v.parse().unwrap_or(port),
            "proxyjump" | "proxycommand" if !v.is_empty() && v != "none" => return None,
            _ => {}
        }
    }
    Some((host, port))
}

/// The computers on the local network, as they come and go: each one's
/// ssh service, which a Mac announces when it wakes and withdraws when it
/// sleeps (Bonjour; `dns-sd` on a Mac, Avahi's `avahi-browse` on Linux).
/// A link's computer coming is knocked on at once; one going while it is
/// on its battery is asleep, said before its link goes quiet. Nothing
/// else listens, so where neither program is there the links knock on
/// their own clock alone.
mod nearby {
    use super::*;
    use std::sync::Weak;

    static LINKS: Mutex<Vec<Weak<Link>>> = Mutex::new(Vec::new());
    static STARTED: AtomicBool = AtomicBool::new(false);

    pub(super) fn follow(link: &Arc<Link>) {
        let mut links = LINKS.lock().unwrap_or_else(|e| e.into_inner());
        links.retain(|l| l.strong_count() > 0);
        links.push(Arc::downgrade(link));
        drop(links);
        if !STARTED.swap(true, Ordering::Relaxed) {
            let _ = std::thread::Builder::new().name("emaki-nearby".into()).spawn(listen);
        }
    }

    /// A program that ends with Emaki, however Emaki ends: it runs beside a
    /// shell that waits on its input, which closes as Emaki goes. Started by
    /// itself it lived on, one more at every quit, until the network had
    /// something to say.
    pub(super) fn leashed(program: &str) -> Command {
        let mut c = crate::process::command("/bin/sh");
        c.args(["-c", r#""$@" & c=$!; exec >&-; read -r _; kill $c 2>/dev/null"#, "sh", program]);
        c
    }

    /// The browser to run, and how its lines read.
    fn browser() -> Option<(Command, fn(&str) -> Option<(bool, String)>)> {
        if cfg!(target_os = "macos") {
            let mut c = leashed("dns-sd");
            c.args(["-B", "_ssh._tcp", "local."]);
            Some((c, from_dns_sd))
        } else if cfg!(target_os = "linux") {
            let mut c = leashed("avahi-browse");
            c.args(["-p", "_ssh._tcp"]);
            Some((c, from_avahi))
        } else {
            None
        }
    }

    fn listen() {
        loop {
            let Some((mut cmd, read)) = browser() else { return };
            cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
            let Ok(mut child) = cmd.spawn() else { return };
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if let Some((came, name)) = read(&line) {
                        told(came, &name);
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            // Ended by itself (the system's service restarted): begun
            // again in a while.
            std::thread::sleep(Duration::from_secs(30));
        }
    }

    fn told(came: bool, name: &str) {
        let links: Vec<Arc<Link>> = LINKS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade).collect();
        for l in links {
            let Some(p) = probed(&l.remote.id) else { continue };
            let ours = [p.name(), host_name(&p.hostname)].iter().any(|n| !n.is_empty() && n.eq_ignore_ascii_case(name));
            if !ours {
                continue;
            }
            if came {
                l.retry();
            } else {
                l.gone.store(true, Ordering::Relaxed);
            }
        }
    }

    /// `12:05:20.553  Add  3  13 local.  _ssh._tcp.  Mac mini`: the
    /// instance's name is the rest of the line after six fields.
    pub(super) fn from_dns_sd(line: &str) -> Option<(bool, String)> {
        let mut rest = line.trim_start();
        let mut fields = Vec::new();
        for _ in 0..6 {
            let end = rest.find(char::is_whitespace)?;
            fields.push(&rest[..end]);
            rest = rest[end..].trim_start();
        }
        if fields[5] != "_ssh._tcp." || rest.is_empty() {
            return None;
        }
        match fields[1] {
            "Add" => Some((true, rest.trim_end().to_string())),
            "Rmv" => Some((false, rest.trim_end().to_string())),
            _ => None,
        }
    }

    /// `+;eth0;IPv4;my\032laptop;_ssh._tcp;local`, Avahi's parsable form,
    /// its names escaped as `\DDD`.
    pub(super) fn from_avahi(line: &str) -> Option<(bool, String)> {
        let f: Vec<&str> = line.split(';').collect();
        if f.len() < 6 || f[4] != "_ssh._tcp" {
            return None;
        }
        let came = match f[0] {
            "+" => true,
            "-" => false,
            _ => return None,
        };
        let mut name = Vec::new();
        let b = f[3].as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(u8::is_ascii_digit) {
                name.push(std::str::from_utf8(&b[i + 1..i + 4]).ok()?.parse::<u8>().ok()?);
                i += 4;
            } else if b[i] == b'\\' && i + 1 < b.len() {
                name.push(b[i + 1]);
                i += 2;
            } else {
                name.push(b[i]);
                i += 1;
            }
        }
        Some((came, String::from_utf8_lossy(&name).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link resting wakes the moment it is poked or stopped, not at its
    /// next look.
    #[test]
    fn a_link_resting_wakes_when_poked() {
        let link = Arc::new(Link { remote: Remote::default(), stop: Arc::default(), poke: Arc::default(), bell: Arc::default(), gone: Arc::default(), woke: Arc::default(), child: Arc::default() });
        for stop in [false, true] {
            let l = Arc::clone(&link);
            let began = Instant::now();
            let rested = std::thread::spawn(move || {
                l.rest(30);
                began.elapsed()
            });
            std::thread::sleep(Duration::from_millis(100));
            if stop { link.stop() } else { link.retry() }
            let took = rested.join().unwrap();
            assert!(took < Duration::from_millis(600), "rested {took:?}");
        }
    }

    #[test]
    fn a_computer_that_does_not_answer_is_told_from_one_that_refuses() {
        let reach = |e: &str| out_of_reach(&ssh_error(e, Some(255)), true);
        assert!(reach("ssh: connect to host far port 22: Operation timed out\n"));
        assert!(reach("ssh: connect to host far port 22: No route to host\n"));
        assert!(reach("ssh: connect to host far port 22: Host is down\n"));
        assert!(reach("Timeout, server far not responding.\n"));
        assert!(out_of_reach(SLOW, false));
        // A name gone from the network is asleep for a computer reached
        // before, and a mistake for one never reached.
        let gone = ssh_error("ssh: Could not resolve hostname far.local: nodename nor servname provided, or not known\n", Some(255));
        assert!(out_of_reach(&gone, true));
        assert!(!out_of_reach(&gone, false));
        assert!(!reach("ssh: connect to host far port 22: Connection refused\n"));
        assert!(!reach("x@far: Permission denied (publickey,password).\n"));
        assert!(!reach("Host key verification failed.\n"));
    }

    #[test]
    fn a_knock_is_answered_by_a_listener_and_by_a_refusal() {
        let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = open.local_addr().unwrap().port();
        let at = |port| Way { host: "127.0.0.1".into(), user: String::new(), port };
        assert!(knock(&at(port)));
        // Nothing listens there once it is closed: refused, so awake.
        drop(open);
        assert!(knock(&at(port)));
        // An address that leads nowhere is not answered, in a knock's time.
        let started = Instant::now();
        assert!(!knock(&Way { host: "192.0.2.1".into(), user: String::new(), port: 22 }));
        assert!(started.elapsed() < KNOCK + Duration::from_secs(2));
    }

    #[test]
    fn a_knock_goes_where_ssh_would() {
        let w = Way { host: "air".into(), user: String::new(), port: 0 };
        assert_eq!(knock_target_from("hostname air.local\nport 2222\nproxyjump none\n", &w), Some(("air.local".into(), 2222)));
        assert_eq!(knock_target_from("", &w), Some(("air".into(), 22)));
        assert_eq!(knock_target_from("hostname air.local\nproxyjump gate\n", &w), None);
        assert_eq!(knock_target_from("hostname fe80::1%en0\n", &Way { host: "[fe80::1%en0]".into(), user: String::new(), port: 0 }), Some(("fe80::1%en0".into(), 22)));
    }

    /// ssh is sent where the knock was answered, its key checked under the
    /// name `known_hosts` keeps it by; a knock unanswered sends it by the
    /// name again.
    #[test]
    fn ssh_goes_where_the_knock_was_answered() {
        assert_eq!(key_alias_from("hostname air.local\nport 22\nhostkeyalias none\n", &("air.local".into(), 22)), "air.local");
        assert_eq!(key_alias_from("", &("air.local".into(), 2222)), "[air.local]:2222");
        assert_eq!(key_alias_from("hostkeyalias air\n", &("air.local".into(), 2222)), "air");
        let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let w = Way { host: "127.0.0.1".into(), user: String::new(), port: open.local_addr().unwrap().port() };
        assert!(knock(&w));
        let (at, alias) = answered_at(&w).expect("kept where it answered");
        assert_eq!(at, open.local_addr().unwrap());
        assert!(alias.starts_with("[127.0.0.1]:"), "{alias}");
        let args: Vec<String> = ssh_at(&w, true).get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.contains(&"HostName=127.0.0.1".to_string()), "{args:?}");
        assert!(args.contains(&format!("HostKeyAlias={alias}")), "{args:?}");
        // Refused once it is closed: awake, and ssh by the name says why.
        // Another test may be given the port it leaves, and answer there:
        // tried on a few.
        drop(open);
        let refused = |w: &Way| knock(w) && answered_at(w).is_none();
        let another = || {
            let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let w = Way { port: open.local_addr().unwrap().port(), ..w.clone() };
            knock(&w);
            drop(open);
            refused(&w)
        };
        assert!(refused(&w) || (0..5).any(|_| another()));
    }

    #[cfg(unix)]
    #[test]
    fn what_listens_to_the_network_ends_with_emaki() {
        let mut child = nearby::leashed("sh").args(["-c", "echo $$; exec sleep 60"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let alive = || Command::new("kill").args(["-0", line.trim()]).stderr(Stdio::null()).status().unwrap().success();
        assert!(alive());
        // Emaki gone, its end of the pipe closes.
        drop(child.stdin.take());
        child.wait().unwrap();
        assert!((0..50).any(|_| !alive() || { std::thread::sleep(Duration::from_millis(20)); false }));
    }

    #[test]
    fn computers_coming_and_going_are_read_from_the_browsers() {
        assert_eq!(nearby::from_dns_sd("12:05:20.553  Add        3  13 local.               _ssh._tcp.           小茶壶的MacBook Air"), Some((true, "小茶壶的MacBook Air".into())));
        assert_eq!(nearby::from_dns_sd("12:05:25.587  Rmv        0  15 local.               _ssh._tcp.           Mac mini"), Some((false, "Mac mini".into())));
        assert_eq!(nearby::from_dns_sd("Timestamp     A/R    Flags  if Domain               Service Type         Instance Name"), None);
        assert_eq!(nearby::from_dns_sd("12:05:20.553  ...STARTING..."), None);
        assert_eq!(nearby::from_avahi("+;wlan0;IPv4;my\\032laptop;_ssh._tcp;local"), Some((true, "my laptop".into())));
        assert_eq!(nearby::from_avahi("-;wlan0;IPv6;box;_ssh._tcp;local"), Some((false, "box".into())));
        assert_eq!(nearby::from_avahi("=;wlan0;IPv4;box;_ssh._tcp;local;box.local;10.0.0.2;22;"), None);
    }

    #[test]
    fn a_laptop_on_its_battery_is_known_to_sleep_unreached() {
        let mut p = Probe::default();
        p.take_power("1 1");
        assert_eq!((p.on_battery, p.lid_closed), (Some(true), Some(true)));
        assert!(p.sleeps_unreached());
        p.take_power("0 1");
        assert!(!p.sleeps_unreached(), "plugged in, a Mac asleep wakes for a connection");
        p.take_power(" ");
        assert_eq!((p.on_battery, p.lid_closed), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn the_power_script_says_its_power() {
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(format!("{POWER}\nemaki_power")).output().unwrap();
        let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let v = line.strip_prefix("power=").unwrap_or_else(|| panic!("{line}"));
        let mut p = Probe::default();
        p.take_power(v);
        // Each is 1, 0 or nothing, never another word.
        assert!(v.split(' ').all(|b| ["", "0", "1"].contains(&b)), "{line}");
    }

    #[test]
    fn a_changed_key_is_told_from_other_failures() {
        let changed = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\nHost key verification failed.\n";
        assert_eq!(ssh_error(changed, Some(255)), KEY_CHANGED);
        assert_eq!(ssh_error("Host key verification failed.\n", Some(255)), KEY_CHANGED);
        assert_ne!(ssh_error("x@far: Permission denied (publickey,password).\n", Some(255)), KEY_CHANGED);
        assert_ne!(ssh_error("ssh: connect to host far port 22: Connection refused\n", Some(255)), KEY_CHANGED);
    }

    #[test]
    fn one_emaki_at_a_time_writes_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let first = copier(dir.path()).expect("the first takes the copy");
        assert!(copier(dir.path()).is_none(), "a second is refused while the first holds it");
        drop(first);
        // A child process started by another test in that moment holds
        // the lock until it has begun its program: the second takes it
        // a moment later, as the link's next tick does.
        let until = Instant::now() + Duration::from_secs(2);
        let mut second = copier(dir.path());
        while second.is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
            second = copier(dir.path());
        }
        assert!(second.is_some(), "the second takes over once the first lets go");
    }

    #[test]
    fn rows_another_emaki_added_first_are_not_fetched_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = "p/s.jsonl";
        std::fs::create_dir_all(dir.path().join("p")).unwrap();
        let there = "row one\nrow two\nrow three\n";
        let answer = |w: &Want| {
            // As the remote reads it: a transcript to its end.
            let end = if w.asked() == TO_END { there.len() } else { w.stat.size as usize };
            let bytes = &there.as_bytes()[w.from as usize..end];
            let mut out = format!("{} {} {}\n", w.from, bytes.len(), path).into_bytes();
            out.extend_from_slice(bytes);
            out.extend_from_slice(TRAILER);
            out
        };
        let take = |copy: &str| {
            std::fs::write(dir.path().join(path), copy).unwrap();
            let stat = Stat { path: path.into(), size: there.len() as u64, mtime: 0 };
            // Asked for from the end of "row one\n", checking its last bytes.
            let w = Want { stat, from: 4, check: 4 };
            let mut again = Vec::new();
            take_one(&mut std::io::Cursor::new(answer(&w)), dir.path(), &w, &mut again, &mut Vec::new()).unwrap();
            (std::fs::read_to_string(dir.path().join(path)).unwrap(), again.len())
        };
        // As it was asked for: what was added goes on its end.
        assert_eq!(take("row one\n"), (there.to_string(), 0));
        // The other Emaki added a row of it first: only the rest goes on.
        assert_eq!(take("row one\nrow two\n"), (there.to_string(), 0));
        // It added all of it: nothing goes on, and nothing is fetched again.
        assert_eq!(take(there), (there.to_string(), 0));
        // Read to its end after the look, the copy is longer than the size
        // looked at: what it has is checked, and nothing is taken again.
        let ahead = |copy: &str, looked: usize| {
            std::fs::write(dir.path().join(path), copy).unwrap();
            let w = wants(dir.path(), &[Stat { path: path.into(), size: looked as u64, mtime: 0 }]).remove(0);
            let mut again = Vec::new();
            take_one(&mut std::io::Cursor::new(answer(&w)), dir.path(), &w, &mut again, &mut Vec::new()).unwrap();
            (std::fs::read_to_string(dir.path().join(path)).unwrap(), again.len())
        };
        assert_eq!(ahead(there, "row one\n".len()), (there.to_string(), 0));
        assert_eq!(ahead("row one\nrow two\n", "row one\n".len()), (there.to_string(), 0));
        // A copy that is not the file's beginning is taken whole again.
        assert_eq!(take("row one\nrow 2!!\n").1, 1);
    }

    #[test]
    fn a_remote_folder_is_its_computer_and_its_path() {
        let f = folder("mac-mini", "/Users/me/emaki");
        assert_eq!(f, "ssh://mac-mini/Users/me/emaki");
        assert_eq!(split(&f), Some(("mac-mini", "/Users/me/emaki")));
        assert_eq!(path_of(&f), "/Users/me/emaki");
        assert_eq!(split("/Users/me/emaki"), None);
        assert_eq!(path_of("/Users/me/emaki"), "/Users/me/emaki");
    }

    #[test]
    fn a_computer_is_kept_once_with_every_way_to_it() {
        // Kept before a computer had ways: its one way is its own.
        let old: Remote = serde_json::from_str(r#"{"id":"mba","name":"mba","host":"mba.local","user":"me","port":0}"#).unwrap();
        assert_eq!(old.ways, vec![Way { host: "mba.local".into(), user: "me".into(), port: 0 }]);
        assert_eq!(serde_json::to_value(&old).unwrap(), serde_json::json!({"id":"mba","name":"mba","ways":[{"host":"mba.local","user":"me"}]}));
        // Kept again by another way, it has both.
        let mut list = vec![old.clone()];
        keep_in(&mut list, &Remote { ways: vec![Way { host: "macbook-air".into(), ..Way::default() }], ..old.clone() });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ways.iter().map(Way::address).collect::<Vec<_>>(), ["me@mba.local", "macbook-air"]);
        // Connected by one way, it stays on it when another is added;
        // disconnected, it is connected by the one added.
        let air = Way { host: "macbook-air".into(), ..Way::default() };
        list[0].using = Some(list[0].ways[0].clone());
        keep_in(&mut list, &Remote { ways: vec![air.clone()], using: Some(air.clone()), ..old.clone() });
        assert_eq!(list[0].way().host, "mba.local");
        list[0].off = true;
        keep_in(&mut list, &Remote { ways: vec![air.clone()], using: Some(air.clone()), ..old.clone() });
        assert_eq!((list[0].off, list[0].way()), (false, air.clone()));
        // Named as its person names it, else by its host.
        let named = |computer: Option<&str>| Probe { computer: computer.map(str::to_string), hostname: "pingfan-mba.local".into(), ..Probe::default() }.name();
        assert_eq!(named(Some("小茶壶的MacBook Air")), "小茶壶的MacBook Air");
        assert_eq!(named(Some("")), "pingfan-mba");
        assert_eq!(named(None), "pingfan-mba");
        // Which network a way is on.
        assert!(list[0].ways[0].local());
        assert!(!air.local());
        assert!(Way { host: "192.168.1.20".into(), ..Way::default() }.local());
        assert!(!Way { host: "100.113.189.88".into(), ..Way::default() }.local());
        // One computer by its own id, whatever its name.
        let p = |machine: Option<&str>, hostname: &str| Probe { machine: machine.map(str::to_string), hostname: hostname.into(), home: "/Users/me".into(), os: "Darwin".into(), ..Probe::default() };
        assert!(same_machine(&p(Some("A"), "x"), &p(Some("A"), "y")));
        assert!(!same_machine(&p(Some("A"), "x"), &p(Some("B"), "x")));
        assert!(!same_machine(&p(Some(""), "x"), &p(Some(""), "x")));
        // An answer from before the id was asked, by its name, home and system.
        assert!(same_machine(&p(None, "mba.local"), &p(Some("A"), "mba.local")));
        assert!(!same_machine(&p(None, "mba.local"), &p(Some("A"), "mini.local")));
    }

    #[test]
    fn a_word_is_quoted_for_the_shell() {
        assert_eq!(sh_quote("claude"), "claude");
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), "'it'\"'\"'s'");
        assert_eq!(sh_quote(""), "''");
    }

    #[test]
    fn the_sign_in_page_and_its_answer_are_read() {
        let said = "Opening browser to sign in…\nIf the browser didn't open, visit: https://claude.com/cai/oauth/authorize?code=true&state=x\nPaste code here if prompted > ";
        assert_eq!(login_url(said).as_deref(), Some("https://claude.com/cai/oauth/authorize?code=true&state=x"));
        assert_eq!(login_url("visit: https://claude.com/cai/oau"), None);
        assert_eq!(signed_in_from(r#"{"loggedIn":true,"authMethod":"claude.ai"}"#), Some(true));
        assert_eq!(signed_in_from(r#"{"loggedIn":false}"#), Some(false));
        assert_eq!(signed_in_from(""), None);
        assert_eq!(codex_signed_in_from("Logged in using ChatGPT"), Some(true));
        assert_eq!(codex_signed_in_from("Not logged in"), Some(false));
        assert_eq!(codex_signed_in_from("bash: codex: command not found"), None);
        assert_eq!(agy_signed_in_from("claude-sonnet-5-5-high\tClaude Sonnet 5.5 (High)"), Some(true));
        assert_eq!(agy_signed_in_from("Error: Please sign in to view available models. Launch the CLI without arguments to sign in."), Some(false));
        assert_eq!(agy_signed_in_from("Fetching available models..."), None);
        // GitHub: signed in and git taking it from the tool; signed in and
        // git not; refused; no network.
        assert_eq!(github_from("0:octocat", "!/opt/homebrew/bin/gh auth git-credential"), Some(true));
        assert_eq!(github_from("0:octocat", "osxkeychain"), Some(false));
        assert_eq!(github_from("1:gh: Requires authentication (HTTP 401)", "osxkeychain"), Some(false));
        assert_eq!(github_from("4:To get started with GitHub CLI, please run:  gh auth login", ""), Some(false));
        assert_eq!(github_from("1:error connecting to api.github.com", "osxkeychain"), None);
        assert_eq!(device_code("! First copy your one-time code: AB12-CD34\nOpen this URL"), Some("AB12-CD34".into()));
        assert_eq!(device_code("! One-time code (AB12-CD34) copied to clipboard"), Some("AB12-CD34".into()));
        let device = "Follow these steps:\n\n1. Open this link in your browser\n   \u{1b}[94mhttps://auth.openai.com/codex/device\u{1b}[0m\n\n2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)\u{1b}[0m\n   \u{1b}[94mZ5YI-NM22H\u{1b}[0m\n";
        assert_eq!(login_url(device).as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(device_code(device).as_deref(), Some("Z5YI-NM22H"));
        assert_eq!(device_code("2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)"), None);
        assert_eq!(last_words("\u{1b}]7337;emaki-pid=4242\u{7}Error: could not reach the server\n").as_deref(), Some("could not reach the server"));
        assert_eq!(last_words("Paste code here if prompted > \nError: Invalid code\n").as_deref(), Some("Invalid code"));
    }

    #[test]
    fn of_the_registry_only_records_are_copied() {
        assert!(is_record(".claude/sessions/71343.json"));
        assert!(!is_record(".claude/sessions/71343.abc.key"));
        assert!(!is_record(".claude/sessions/x.json"));
        assert!(!is_record(".claude/sessions/1/2.json"));
        let s = parse_stats("90 1 .claude/sessions/5.json\n9 1 .claude/sessions/5.k.key\n");
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn what_find_says_is_read_and_kept_inside_what_is_copied() {
        let out = "120 1700000000 .claude/projects/-a/x y.jsonl\n9 1 /etc/passwd\n9 1 .claude/projects/../../etc\nbad\n";
        let s = parse_stats(out);
        assert_eq!(s, vec![Stat { path: ".claude/projects/-a/x y.jsonl".into(), size: 120, mtime: 1_700_000_000 }]);
    }
}
