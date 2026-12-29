//! Delivering a message straight into a running Claude Code session.
//!
//! Claude Code 2.1 gives every session an inbox: a Unix socket it registers
//! in `~/.claude/sessions/<pid>.json` next to a `<pid>.<hash>.key` file
//! holding the token a peer must present. A line of JSON on that socket
//! lands exactly as a prompt typed at the terminal: it starts a turn when
//! Claude is idle and waits its turn when Claude is busy. That makes it the
//! right channel for the composer when a terminal session is behind the
//! transcript: no hooks, no second writer, and the message reaches the
//! transcript as an ordinary user row.
//!
//! The wire is newline-delimited JSON, one connection per message:
//!
//! ```text
//! {"type": "auth", "token": "<peerToken from the .key file>"}
//! {"type": "user", "message": {"role": "user", "content": "..."}}
//! ```
//!
//! The content is wrapped in Claude Code's own `<cross-session-message>`
//! envelope, which is what makes the transcript row carry `origin.name` and
//! a clean `origin.body`. The envelope deliberately asserts no permission
//! mode: Claude Code holds a message that asserts none when the recipient
//! runs with permissions bypassed and asks in the terminal first. That check
//! stops a less trusted process from steering a more trusted session, and
//! Emaki is such a process as far as Claude Code can tell. The user's own
//! switch is `"crossSessionInbound": "accept"` in their settings.
//!
//! The token is read at send time and never stored or logged.
//!
//! The socket is a Unix socket, so the channel exists only on Unix. Elsewhere
//! `registry` is empty and `send` refuses, and the window falls through to
//! the driver: how Claude Code exposes an inbox on Windows is not known yet.

use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use serde_json::json;
use serde_json::Value;

use crate::paths;

#[cfg(unix)]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// How long to listen for a receipt after the message is written. The inbox
/// usually answers within milliseconds; silence is not failure.
#[cfg(unix)]
const REPLY_WAIT: Duration = Duration::from_millis(1500);

/// Whether this build can talk to an inbox at all.
pub fn available() -> bool {
    cfg!(unix)
}

/// The name the envelope carries. The builder keys on it (`origin.name`).
pub const SENDER_NAME: &str = "emaki";
const ENVELOPE_TAG: &str = "cross-session-message";
/// Permission modes under which Claude Code holds an inbound message for
/// approval in the terminal instead of delivering it straight away.
pub const HELD_MODES: &[&str] = &["bypassPermissions", "auto"];

/// A live session's inbox, as published in the registry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Peer {
    pub session_id: String,
    pub pid: i32,
    pub socket_path: String,
    pub cwd: String,
    pub kind: String,
    pub name: String,
    /// `idle` or `busy`, as Claude Code keeps it: whether a turn is running.
    pub status: String,
    /// When the status last changed, Unix seconds; 0 when the record has none.
    pub status_at: f64,
    /// When the process registered, Unix seconds; 0 when the record has none.
    pub started_at: f64,
    pub proc_start: String,
    pub key_path: String,
    /// A background session's job, as Claude Code's daemon names it
    /// (`jobId`); empty for any other.
    pub job: String,
    /// The job an interactive Claude Code is parked on (`parkedJobId`):
    /// its conversation went on in a background session, and this
    /// terminal shows that session. Empty for any other.
    pub parked: String,
}

/// A terminal parked on a background session is on that session: its
/// record keeps the session it began with, and names the job. It takes
/// the job's session and status, since the job is what runs the turns,
/// and stays its own process. With no job of that name running, it is
/// left as it says.
pub fn unpark(peers: &mut [Peer]) {
    let jobs: Vec<(String, String, String, f64)> = peers.iter().filter(|p| !p.job.is_empty()).map(|p| (p.job.clone(), p.session_id.clone(), p.status.clone(), p.status_at)).collect();
    for p in peers.iter_mut().filter(|p| !p.parked.is_empty()) {
        if let Some((_, sid, status, at)) = jobs.iter().find(|(job, ..)| *job == p.parked) {
            p.session_id = sid.clone();
            p.status = status.clone();
            p.status_at = *at;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Delivery {
    pub msg_id: String,
    pub status: String,
    pub receipts: Vec<Value>,
}

/// Wrap `text` exactly as Claude Code's own sender would. The receiver
/// re-serializes what it parsed and compares byte for byte, so the attribute
/// order and the newlines are not negotiable. A closing tag inside the body
/// is defused the same way Claude Code does it.
pub fn envelope(text: &str) -> String {
    let clean: String = SENDER_NAME.chars().filter(|c| !matches!(c, '"' | '<' | '>')).collect();
    let head = if clean.trim().is_empty() { String::new() } else { format!(" from-name=\"{}\"", clean.trim()) };
    let body = text.replace(&format!("</{ENVELOPE_TAG}"), "<\\");
    format!("<{ENVELOPE_TAG}{head}>\n{body}\n</{ENVELOPE_TAG}>")
}

pub fn sessions_dir() -> PathBuf {
    paths::claude_home().join("sessions")
}

/// Whether a process with this id is running. Off Unix nothing can be
/// asked, and none is.
pub fn process_alive(pid: u32) -> bool {
    i32::try_from(pid).is_ok_and(alive)
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // Signal 0 probes without delivering. EPERM still means a process exists.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}
/// No inbox can be reached from here, so no record counts as live.
#[cfg(not(unix))]
fn alive(_pid: i32) -> bool {
    false
}

/// Every session on this machine that currently has an inbox, by id.
///
/// A record whose process is gone, whose socket is missing, or whose key
/// file's `procStart` disagrees with the record (a reused pid) is skipped:
/// delivering to the wrong process is worse than not delivering.
pub fn registry() -> HashMap<String, Peer> {
    registry_all().into_iter().map(|p| (p.session_id.clone(), p)).collect()
}

/// Whether a process has been left with no parent: the terminal or the
/// app that started it is gone and it runs on. An interactive Claude Code
/// like that has no terminal anyone can reach, which is what a hidden
/// terminal's becomes when Emaki ends without ending it.
pub fn adrift(pid: i32) -> bool {
    adrift_of(&[pid]).contains(&pid)
}

/// Which of these processes are adrift, asked of the system once for all
/// of them.
pub fn adrift_of(pids: &[i32]) -> HashSet<i32> {
    parents_of(pids).into_iter().filter(|(_, p)| *p == Parent::Adrift).map(|(pid, _)| pid).collect()
}

/// What started a Claude Code that is not this Emaki's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parent {
    /// A terminal of the person's, or anything else.
    Terminal,
    /// Nothing any more (`adrift`).
    Adrift,
    /// Another Emaki: a hidden terminal of a second copy, the installed
    /// app beside a build, with its own window on the session.
    Emaki,
}

/// What started each of these processes. A parent is another Emaki when
/// its name is Emaki's and it is not this one. Asked of the kernel where
/// it can say (`parent_and_name`), with no program started: `ps` took 1.4
/// ms a process, twice for one in a terminal, every ten seconds a Claude
/// Code not ours.
#[cfg(unix)]
pub fn parents_of(pids: &[i32]) -> HashMap<i32, Parent> {
    let me = std::process::id() as i32;
    pids.iter()
        .filter_map(|&pid| {
            let (ppid, _) = parent_and_name(pid)?;
            let parent = if ppid == 1 {
                Parent::Adrift
            } else if ppid != me && parent_and_name(ppid).is_some_and(|(_, name)| is_emaki(&name)) {
                Parent::Emaki
            } else {
                Parent::Terminal
            };
            Some((pid, parent))
        })
        .collect()
}

#[cfg(not(unix))]
pub fn parents_of(_pids: &[i32]) -> HashMap<i32, Parent> {
    HashMap::new()
}

/// Whether a process is one this one started and has not let go of.
#[cfg(unix)]
pub(crate) fn is_child(pid: i32) -> bool {
    parent_and_name(pid).is_some_and(|(parent, _)| parent == std::process::id() as i32)
}

/// A process's parent and its name (the name it was started by, a link's
/// own), or None when it is gone.
#[cfg(target_os = "macos")]
fn parent_and_name(pid: i32) -> Option<(i32, String)> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut libc::c_void, size) };
    if got != size {
        return None;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(info.pbi_comm.as_ptr()) }.to_string_lossy().into_owned();
    Some((info.pbi_ppid as i32, name))
}

#[cfg(target_os = "linux")]
fn parent_and_name(pid: i32) -> Option<(i32, String)> {
    // The parent is the second field after the name's closing
    // parenthesis, which may itself hold spaces and parentheses.
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let ppid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim_end().to_string();
    Some((ppid, name))
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn parent_and_name(pid: i32) -> Option<(i32, String)> {
    let out = crate::process::command("ps").args(["-o", "ppid=,comm=", "-p", &pid.to_string()]).output().ok()?;
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let (ppid, comm) = line.split_once(char::is_whitespace)?;
    Some((ppid.parse().ok()?, comm.trim().to_string()))
}

/// Whether a program's name or path is Emaki's: the app's, a build's.
pub fn is_emaki(path: &str) -> bool {
    std::path::Path::new(path).file_name().is_some_and(|n| n == "Emaki" || n == "Emaki.exe")
}

/// End a process left adrift, and wait until it is gone: asked first,
/// and made to after a moment, so nothing else is started on its session
/// while it can still write.
#[cfg(unix)]
pub fn end(pid: i32) {
    unsafe { libc::kill(pid, libc::SIGTERM) };
    for n in 0..60 {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return;
        }
        if n == 40 {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(not(unix))]
pub fn end(_pid: i32) {}

/// The same records one by one: a session resumed in a second process
/// while the first still runs has two, and `registry` keeps one of them.
pub fn registry_all() -> Vec<Peer> {
    let folder = sessions_dir();
    let mut peers = Vec::new();
    let Ok(entries) = std::fs::read_dir(&folder) else { return peers };
    let names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    let mut keys: HashMap<i32, String> = HashMap::new();
    for name in &names {
        if let Some(stem) = name.strip_suffix(".key") {
            if let Some((head, _)) = stem.split_once('.') {
                if let Ok(pid) = head.parse::<i32>() {
                    keys.insert(pid, folder.join(name).to_string_lossy().to_string());
                }
            }
        }
    }
    for name in names.iter().filter(|n| n.ends_with(".json")) {
        let Some(p) = record(&folder.join(name)) else { continue };
        if p.socket_path.is_empty() || !alive(p.pid) || !std::path::Path::new(&p.socket_path).exists() {
            continue;
        }
        peers.push(Peer { key_path: keys.get(&p.pid).cloned().unwrap_or_default(), ..p });
    }
    unpark(&mut peers);
    peers
}

/// The records of a registry copied from another computer
/// (`remote::registry_dir`), as they read: whose processes are running
/// is not for this computer to ask, and no inbox there can be reached
/// from here, so none has a socket or a key.
pub fn records_in(folder: &std::path::Path) -> Vec<Peer> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut peers: Vec<Peer> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
        .filter_map(|e| record(&e.path()))
        .map(|p| Peer { socket_path: String::new(), ..p })
        .collect();
    unpark(&mut peers);
    peers
}

/// One record of the registry, as it says; `None` with no session or pid.
fn record(path: &std::path::Path) -> Option<Peer> {
    let record = paths::read_json(path)?;
    let obj = record.as_object()?;
    let pid = obj.get("pid").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let sid = obj.get("sessionId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if sid.is_empty() || pid <= 0 {
        return None;
    }
    let s = |k: &str| obj.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    Some(Peer {
        session_id: sid,
        pid,
        socket_path: s("messagingSocketPath"),
        cwd: s("cwd"),
        kind: s("kind"),
        name: s("name"),
        status: s("status"),
        status_at: obj.get("statusUpdatedAt").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
        started_at: obj.get("startedAt").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
        proc_start: s("procStart"),
        key_path: String::new(),
        job: s("jobId"),
        parked: s("parkedJobId"),
    })
}

#[cfg(unix)]
fn token(peer: &Peer) -> String {
    if peer.key_path.is_empty() {
        return String::new();
    }
    let Some(data) = paths::read_json(std::path::Path::new(&peer.key_path)) else { return String::new() };
    let start = data.get("procStart").and_then(|v| v.as_str()).unwrap_or("");
    if !peer.proc_start.is_empty() && !start.is_empty() && start != peer.proc_start {
        return String::new();
    }
    data.get("peerToken").and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// How long Claude Code remembers a peer's last message to drop a repeat.
pub const REPEAT_WINDOW: std::time::Duration = std::time::Duration::from_secs(30);

/// Put `text` in front of the session. `Ok` means the inbox accepted the
/// connection and read the message; a refusal carries the reason the inbox
/// gave, or ours if it never got that far. `again` says the same words
/// went to this session a moment ago: Claude Code drops a peer's message
/// that is identical to that peer's last one within `REPEAT_WINDOW`
/// (2.1.289: `dedupWindowMs: 30000`, "Dropped a peer message … identical
/// to the previous message from this sender"), which is a guard against
/// two sessions echoing each other and also catches a person sending a
/// stopped message again. The words then go with a space after them,
/// which the envelope keeps (checked on 2.1.289: the row's `origin.body`
/// ends in the space and the message is still read as ours).
#[cfg(not(unix))]
pub fn send(_peer: &Peer, _text: &str, _again: bool) -> Result<Delivery, String> {
    Err("the inbox channel needs a Unix socket, which this platform does not have yet".into())
}

#[cfg(unix)]
pub fn send(peer: &Peer, text: &str, again: bool) -> Result<Delivery, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty message".into());
    }
    let text = if again { format!("{text} ") } else { text.to_string() };
    let text = text.as_str();
    let token = token(peer);
    if token.is_empty() {
        return Err("no inbox key for this session".into());
    }
    let msg_id = format!("cc-msg-{}", uuid_hex());
    let frames = [
        json!({"type": "auth", "token": token}),
        json!({"type": "user", "msg_id": msg_id, "session_id": peer.session_id, "message": {"role": "user", "content": envelope(text)}}),
    ];
    let mut payload = String::new();
    for f in &frames {
        payload.push_str(&f.to_string());
        payload.push('\n');
    }

    let mut sock = UnixStream::connect(&peer.socket_path).map_err(|e| format!("inbox unreachable: {e}"))?;
    sock.set_write_timeout(Some(CONNECT_TIMEOUT)).ok();
    sock.write_all(payload.as_bytes()).map_err(|e| format!("inbox unreachable: {e}"))?;
    let _ = sock.shutdown(std::net::Shutdown::Write);
    sock.set_read_timeout(Some(Duration::from_millis(250))).ok();

    let mut delivery = Delivery { msg_id, ..Default::default() };
    let deadline = Instant::now() + REPLY_WAIT;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 65536];
    while Instant::now() < deadline {
        match sock.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => break,
        }
    }
    for line in String::from_utf8_lossy(&buf).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(v) => delivery.receipts.push(v),
            Err(_) => delivery.receipts.push(json!({"raw": line.chars().take(200).collect::<String>()})),
        }
    }
    for frame in &delivery.receipts {
        if let Some(reason) = frame.get("drop_reason").or(frame.get("error")).and_then(|v| v.as_str()) {
            return Err(reason.to_string());
        }
        if let Some(status) = frame.get("status").and_then(|v| v.as_str()) {
            delivery.status = status.to_string();
        }
    }
    Ok(delivery)
}

#[cfg(unix)]
fn uuid_hex() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut h = sha1_smol::Sha1::new();
    h.update(nanos.to_string().as_bytes());
    h.update(std::process::id().to_string().as_bytes());
    h.digest().to_string()[..32].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_copied_from_another_computer_are_read_as_they_say() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("812.json"), r#"{"pid":812,"sessionId":"s1","cwd":"/Users/me/x","kind":"interactive","status":"busy","statusUpdatedAt":2000,"messagingSocketPath":"/tmp/cc-socks/812.sock"}"#).unwrap();
        std::fs::write(dir.path().join("9.json"), r#"{"pid":9}"#).unwrap();
        std::fs::write(dir.path().join("812.abc.key"), "{}").unwrap();
        let got = records_in(dir.path());
        assert_eq!(got.len(), 1);
        let p = &got[0];
        assert_eq!((p.pid, p.session_id.as_str(), p.status.as_str(), p.status_at), (812, "s1", "busy", 2.0));
        // No inbox there can be reached from here.
        assert!(p.socket_path.is_empty() && p.key_path.is_empty());
    }

    /// A stand-in inbox: checks the auth frame and the envelope, answers
    /// with a receipt, so the wire is tested without Claude Code.
    #[cfg(unix)]
    #[test]
    fn send_speaks_the_inbox_wire() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixListener;
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("inbox.sock");
        let key = dir.path().join("1234.abcd.key");
        std::fs::write(&key, r#"{"peerToken":"tok-1","procStart":"s1"}"#).unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = Vec::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                lines.push(line.unwrap());
            }
            stream.write_all(b"{\"status\":\"delivered\"}\n").unwrap();
            lines
        });
        let peer = Peer { session_id: "sid".into(), pid: 1234, socket_path: sock.to_string_lossy().into(), proc_start: "s1".into(), key_path: key.to_string_lossy().into(), ..Default::default() };
        let d = send(&peer, "hello there", false).unwrap();
        assert_eq!(d.status, "delivered");
        let lines = server.join().unwrap();
        assert_eq!(lines.len(), 2);
        let auth: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(auth["type"], "auth");
        assert_eq!(auth["token"], "tok-1");
        let user: Value = serde_json::from_str(&lines[1]).unwrap();
        assert_eq!(user["type"], "user");
        assert_eq!(user["session_id"], "sid");
        assert_eq!(user["message"]["content"], envelope("hello there"));

        // A reused pid: the key's procStart disagrees, so no token, no send.
        let stale = Peer { proc_start: "other".into(), ..peer.clone() };
        assert!(send(&stale, "x", false).is_err());
    }

    /// A terminal parked on a background job is on the job's session,
    /// busy or idle as the job is; one whose job is gone stays put.
    #[test]
    fn a_parked_terminal_is_on_its_jobs_session() {
        let mut peers = vec![
            Peer { session_id: "old".into(), pid: 10, kind: "interactive".into(), status: "idle".into(), parked: "f2b83e78".into(), ..Default::default() },
            Peer { session_id: "f2b83e78-f9ad".into(), pid: 20, kind: "bg".into(), status: "busy".into(), status_at: 5.0, job: "f2b83e78".into(), ..Default::default() },
            Peer { session_id: "other".into(), pid: 30, kind: "interactive".into(), status: "idle".into(), parked: "gone".into(), ..Default::default() },
        ];
        unpark(&mut peers);
        assert_eq!((peers[0].session_id.as_str(), peers[0].status.as_str(), peers[0].status_at, peers[0].pid), ("f2b83e78-f9ad", "busy", 5.0, 10));
        assert_eq!(peers[2].session_id, "other");
    }

    #[test]
    fn envelope_matches_claude_codes_own() {
        let e = envelope("hello");
        assert_eq!(e, "<cross-session-message from-name=\"emaki\">\nhello\n</cross-session-message>");
        assert!(envelope("a </cross-session-message> b").contains("a <\\> b"));
    }
}
