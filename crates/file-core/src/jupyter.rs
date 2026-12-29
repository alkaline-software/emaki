//! A Jupyter kernel run for a notebook: its process, started with a file that
//! says where to listen (https://jupyter-client.readthedocs.io, Messaging in
//! Jupyter), and what is asked of it. What it says comes as `Said`, in order,
//! from threads of its own. Nothing here is started but by `Kernel::start`,
//! and a kernel is gone with its `Kernel`, or with the app (`end_all`).

mod specs;
mod wire;

use std::io::Read as _;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub use specs::{all, of, Spec};
use wire::{call, Message, Session};

use crate::held;

/// Whether a program can be started here at all.
pub const HERE: bool = !cfg!(any(target_os = "ios", target_os = "android", target_arch = "wasm32"));

/// How long a kernel has to say its first word: the first start of a new Python reads all of its packages.
const START: Duration = Duration::from_secs(60);
/// How long one has to end by itself once it is asked to.
const END: Duration = Duration::from_millis(1500);

/// What a kernel says. `of` is the request it is about, as `Kernel::run` gave it.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// It is there and can be asked: what it is written in (`language_info`).
    Ready(Value),
    /// The number a cell runs by.
    Count(String, u64),
    /// Something a cell printed, as a notebook keeps it.
    Printed(String, Value),
    /// What was printed is to go, at once or as the next thing comes.
    Clear(String, bool),
    /// One shown before is shown anew, by the name it was given.
    Again(String, Value),
    /// A cell waits for something to be typed (`Kernel::answer`): what it asks, and whether it is a secret.
    Asks(String, String, bool),
    /// A cell is over, and whether it went well.
    Over(String, bool),
    /// The process is gone, with the last words of its own.
    Gone(String),
}

type Tell = Arc<dyn Fn(Said) + Send + Sync>;

/// The process, known by its id for as long as that is its own.
struct Process {
    child: Mutex<Option<Child>>,
    gone: Condvar,
    /// The file that says where it listens, gone with it.
    place: PathBuf,
}

impl Process {
    /// The system's signal to it and all it started.
    #[cfg(unix)]
    fn signal(&self, signal: i32) {
        // Held while it is sent, so the id is not another's by then.
        if let Some(child) = held(&self.child).as_ref() {
            // SAFETY: the group was made for this child (`process_group`), which has not been reaped.
            unsafe { libc::killpg(child.id() as i32, signal) };
        }
    }

    fn kill(&self) {
        #[cfg(unix)]
        self.signal(libc::SIGKILL);
        #[cfg(not(unix))]
        if let Some(child) = held(&self.child).as_mut() {
            let _ = child.kill();
        }
    }

    /// Waits for it to end, and lets its id go.
    fn wait(&self) {
        #[cfg(unix)]
        {
            let Some(id) = held(&self.child).as_ref().map(Child::id) else { return };
            // Waited for and not reaped, so a signal sent meanwhile still finds it.
            loop {
                // SAFETY: the id is this child's, and `info` is ours.
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                let done = unsafe { libc::waitid(libc::P_PID, id as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) };
                if done == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    break;
                }
            }
        }
        // Elsewhere nothing tells of it but the wait itself, which would hold the child from who ends it.
        #[cfg(not(unix))]
        while matches!(held(&self.child).as_mut().map(Child::try_wait), Some(Ok(None))) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(mut child) = held(&self.child).take() {
            // What it started goes with it.
            #[cfg(unix)]
            unsafe {
                libc::killpg(child.id() as i32, libc::SIGKILL);
            }
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.place);
        self.gone.notify_all();
    }

    fn over(&self) -> bool {
        held(&self.child).is_none()
    }
}

/// Every kernel ended however the app ends, short of a crash.
fn end_with_the_app() {
    #[cfg(unix)]
    {
        extern "C" fn over() {
            end_all();
        }
        static ONCE: std::sync::Once = std::sync::Once::new();
        // SAFETY: what it calls is there for the life of the app and unwinds from nothing.
        ONCE.call_once(|| {
            unsafe { libc::atexit(over) };
        });
    }
}

/// The kernels there are, for the app's end.
static ALL: Mutex<Vec<Weak<Process>>> = Mutex::new(Vec::new());

/// Every kernel ended at once: the app is about to be gone.
pub fn end_all() {
    let all = std::mem::take(&mut *held(&ALL));
    for p in all.iter().filter_map(Weak::upgrade) {
        p.kill();
        // The thread that waits for it may have no time left to.
        let _ = std::fs::remove_file(&p.place);
    }
}

#[derive(Default)]
struct Lines {
    shell: Option<TcpStream>,
    control: Option<TcpStream>,
    /// Where it asks for what is to be typed, and the head of what it asked last.
    asks: Option<TcpStream>,
    asked: Value,
    /// Hung up by us: what the reader finds then is no news.
    closed: bool,
}

pub struct Kernel {
    session: Session,
    process: Arc<Process>,
    lines: Arc<Mutex<Lines>>,
    by_message: bool,
}

impl Kernel {
    /// Starts one in a folder. It is spoken to once it has said `Ready`.
    pub fn start(spec: &Spec, folder: &Path, tell: impl Fn(Said) + Send + Sync + 'static) -> std::io::Result<Kernel> {
        let session = Session::new();
        // Five doors that are free now, all held till each is known.
        let doors = (0..5).map(|_| TcpListener::bind(("127.0.0.1", 0))).collect::<Result<Vec<_>, _>>()?;
        let ports = doors.iter().map(|d| d.local_addr().map(|a| a.port())).collect::<Result<Vec<_>, _>>()?;
        drop(doors);
        let said = json!({"shell_port": ports[0], "iopub_port": ports[1], "stdin_port": ports[2], "control_port": ports[3], "hb_port": ports[4], "ip": "127.0.0.1", "transport": "tcp", "signature_scheme": "hmac-sha256", "key": session.key, "kernel_name": spec.name});
        let place = std::env::temp_dir().join(format!("kernel-{}.json", session.name));
        write_own(&place, said.to_string().as_bytes())?;
        let mut cmd = crate::process::command(&spec.program);
        cmd.args(spec.args.iter().map(|a| a.replace("{connection_file}", &place.to_string_lossy()))).envs(&spec.env);
        // What the notebook starts by name is its own environment's first.
        if let Some(bin) = spec.program.parent().filter(|p| !p.as_os_str().is_empty()) {
            let more = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from).into_iter().filter(|p| p.is_dir());
            let path = std::env::var_os("PATH").unwrap_or_default();
            if let Ok(path) = std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path)).chain(more)) {
                cmd.env("PATH", path);
            }
        }
        // An app that is gone without a word takes its kernel with it: IPython looks for its parent by this.
        cmd.env("JPY_PARENT_PID", std::process::id().to_string());
        if folder.is_dir() {
            cmd.current_dir(folder);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().inspect_err(|_| drop(std::fs::remove_file(&place)))?;
        let words = child.stderr.take();
        let process = Arc::new(Process { child: Mutex::new(Some(child)), gone: Condvar::new(), place });
        end_with_the_app();
        {
            let mut all = held(&ALL);
            all.retain(|p| p.strong_count() > 0);
            all.push(Arc::downgrade(&process));
        }
        let tell: Tell = Arc::new(tell);
        let kernel = Kernel { session: session.clone(), process: process.clone(), lines: Default::default(), by_message: spec.by_message };
        // Its last words, for one that goes by itself.
        let last = Arc::new(Mutex::new(Vec::<u8>::new()));
        let heard = std::thread::Builder::new().name("kernel-words".into()).spawn({
            let last = last.clone();
            move || {
                let mut buf = [0u8; 4096];
                let Some(mut words) = words else { return };
                while let Ok(n @ 1..) = words.read(&mut buf) {
                    let mut last = held(&last);
                    last.extend_from_slice(&buf[..n]);
                    let over = last.len().saturating_sub(8192);
                    last.drain(..over);
                }
            }
        })?;
        std::thread::Builder::new().name("kernel-end".into()).spawn({
            let (tell, process, lines) = (tell.clone(), process.clone(), kernel.lines.clone());
            move || {
                process.wait();
                let _ = heard.join();
                if !held(&lines).closed {
                    tell(Said::Gone(String::from_utf8_lossy(&held(&last)).trim().to_string()));
                }
            }
        })?;
        std::thread::Builder::new().name("kernel".into()).spawn({
            let lines = kernel.lines.clone();
            move || {
                if speak(&session, &ports, &process, &lines, &tell).is_err() && !held(&lines).closed {
                    // One that cannot be spoken to is of no use, and its end says so.
                    process.kill();
                }
            }
        })?;
        Ok(kernel)
    }

    /// Code run, and what is said of it is under the name given back. None where it cannot be asked.
    pub fn run(&self, code: &str) -> Option<String> {
        let ask = json!({"code": code, "silent": false, "store_history": true, "user_expressions": {}, "allow_stdin": true, "stop_on_error": true});
        self.session.send(held(&self.lines).shell.as_mut()?, "execute_request", &ask).ok()
    }

    /// What was typed for the cell that asked.
    pub fn answer(&self, words: &str) {
        let mut lines = held(&self.lines);
        let head = lines.asked.take();
        if let Some(asks) = lines.asks.as_mut() {
            let _ = self.session.answer(asks, "input_reply", &json!({"value": words}), &head);
        }
    }

    /// Stops what it is at, as ⌃C does in a terminal.
    pub fn interrupt(&self) {
        if self.by_message || cfg!(not(unix)) {
            if let Some(control) = held(&self.lines).control.as_mut() {
                let _ = self.session.send(control, "interrupt_request", &json!({}));
            }
            return;
        }
        #[cfg(unix)]
        self.process.signal(libc::SIGINT);
    }
}

impl Drop for Kernel {
    /// Asked to end, and ended where it does not in its time.
    fn drop(&mut self) {
        let mut lines = held(&self.lines);
        lines.closed = true;
        let asked = lines.control.as_mut().is_some_and(|c| self.session.send(c, "shutdown_request", &json!({"restart": false})).is_ok());
        let (process, lines) = (self.process.clone(), self.lines.clone());
        let end = move || {
            if asked {
                let _ = process.gone.wait_timeout_while(held(&process.child), END, |child| child.is_some());
            }
            process.kill();
            let mut lines = held(&lines);
            for s in [lines.shell.take(), lines.control.take(), lines.asks.take()].into_iter().flatten() {
                let _ = s.shutdown(Shutdown::Both);
            }
        };
        if std::thread::Builder::new().name("kernel-over".into()).spawn(end).is_err() {
            self.process.kill();
        }
    }
}

/// A file only the person can read: the key in it lets any program run code.
fn write_own(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        open.mode(0o600);
    }
    open.open(path)?.write_all(bytes)
}

/// Calls the kernel once it listens, and passes on what it says till it hangs up.
fn speak(session: &Session, ports: &[u16], process: &Process, lines: &Arc<Mutex<Lines>>, tell: &Tell) -> std::io::Result<()> {
    let until = Instant::now() + START;
    let calls = |port: u16, kind: &str| loop {
        match call(port, kind, &session.name) {
            Ok(s) => return Ok(s),
            // Not listening yet. There is nothing that would tell of it.
            Err(e) if process.over() || held(lines).closed || Instant::now() > until => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(60)),
        }
    };
    let mut shell = calls(ports[0], "DEALER")?;
    let told = calls(ports[1], "SUB")?;
    let control = calls(ports[3], "DEALER")?;
    let asks = calls(ports[2], "DEALER")?;
    let mut asking = asks.try_clone()?;
    // The kernel may not have heard yet that we listen, and what it says till then is lost: asked till it is heard.
    told.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut answer = shell.try_clone()?;
    answer.set_read_timeout(Some(START))?;
    session.send(&mut shell, "kernel_info_request", &json!({}))?;
    let about = loop {
        let m = session.read(&mut answer)?;
        if m.kind == "kernel_info_reply" {
            break m.content;
        }
    };
    while told.peek(&mut [0u8; 1]).is_err() {
        if Instant::now() > until || held(lines).closed || process.over() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        session.send(&mut shell, "kernel_info_request", &json!({}))?;
    }
    told.set_read_timeout(None)?;
    answer.set_read_timeout(None)?;
    {
        let mut lines = held(lines);
        if lines.closed {
            return Ok(());
        }
        (lines.shell, lines.control, lines.asks) = (Some(shell), Some(control), Some(asks));
    }
    tell(Said::Ready(about.get("language_info").cloned().unwrap_or_default()));
    // A cell is over when both have said so: its answer, and that no more of what it prints is on its way.
    let ends: Arc<Mutex<Vec<(String, Option<bool>, bool)>>> = Default::default();
    let end = {
        let (ends, tell) = (ends, tell.clone());
        Arc::new(move |of: &str, well: Option<bool>| {
            let mut all = held(&ends);
            let at = all.iter().position(|e| e.0 == of).unwrap_or_else(|| {
                all.push((of.to_string(), None, false));
                all.len() - 1
            });
            match well {
                Some(well) => all[at].1 = Some(well),
                None => all[at].2 = true,
            }
            if let (of, Some(well), true) = all[at].clone() {
                all.remove(at);
                drop(all);
                tell(Said::Over(of, well));
            }
        })
    };
    std::thread::Builder::new().name("kernel-answers".into()).spawn({
        let (session, end) = (session.clone(), end.clone());
        move || {
            while let Ok(m) = session.read(&mut answer) {
                if m.kind == "execute_reply" {
                    end(&m.of, Some(m.content.get("status").and_then(Value::as_str) == Some("ok")));
                }
            }
        }
    })?;
    std::thread::Builder::new().name("kernel-asks".into()).spawn({
        let (session, tell, lines) = (session.clone(), tell.clone(), lines.clone());
        move || {
            while let Ok(m) = session.read(&mut asking) {
                if m.kind == "input_request" {
                    held(&lines).asked = m.head;
                    let prompt = m.content.get("prompt").and_then(Value::as_str).unwrap_or_default().to_string();
                    tell(Said::Asks(m.of, prompt, m.content.get("password").and_then(Value::as_bool).unwrap_or(false)));
                }
            }
        }
    })?;
    // A message is a dozen small reads: they are met from what came at once.
    let mut told = std::io::BufReader::with_capacity(64 << 10, told);
    loop {
        let m = session.read(&mut told)?;
        if m.kind == "status" {
            // The first asked is `kernel_info`'s, whose end is no cell's.
            if m.content.get("execution_state").and_then(Value::as_str) == Some("idle") {
                end(&m.of, None);
            }
        } else if let Some(said) = said_by(m) {
            tell(said);
        }
    }
}

/// What a message of the kernel's is to a notebook.
fn said_by(m: Message) -> Option<Said> {
    let Message { kind, of, content, .. } = m;
    let part = |name: &str| content.get(name).cloned().unwrap_or(Value::Null);
    let map = |name: &str| content.get(name).filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
    let shown = |mut out: Value| {
        // The name it can be shown anew by, which no notebook keeps.
        if let Some(name) = content.pointer("/transient/display_id") {
            out["transient"] = json!({"display_id": name});
        }
        out
    };
    Some(match kind.as_str() {
        "execute_input" => Said::Count(of, content.get("execution_count")?.as_u64()?),
        "stream" => Said::Printed(of, json!({"output_type": "stream", "name": part("name"), "text": part("text")})),
        "display_data" => Said::Printed(of, shown(json!({"output_type": "display_data", "data": map("data"), "metadata": map("metadata")}))),
        "execute_result" => Said::Printed(of, shown(json!({"output_type": "execute_result", "data": map("data"), "metadata": map("metadata"), "execution_count": part("execution_count")}))),
        "error" => Said::Printed(of, json!({"output_type": "error", "ename": part("ename"), "evalue": part("evalue"), "traceback": part("traceback")})),
        "update_display_data" => Said::Again(content.pointer("/transient/display_id")?.as_str()?.to_string(), json!({"data": map("data"), "metadata": map("metadata")})),
        "clear_output" => Said::Clear(of, content.get("wait").and_then(Value::as_bool).unwrap_or(false)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A kernel of this machine's own, where `FILE_CORE_KERNEL` names a folder with `kernels` in it: `FILE_CORE_KERNEL=<venv>/share/jupyter cargo test -p file-core a_kernel_runs -- --ignored`.
    #[cfg(unix)]
    #[test]
    #[ignore = "wants a Jupyter kernel"]
    fn a_kernel_runs_says_and_ends() {
        let folder = std::env::var_os("FILE_CORE_KERNEL").map(PathBuf::from).expect("a folder with kernels in it");
        std::env::set_var("JUPYTER_PATH", &folder);
        // What is run here is not to be in the person's own history.
        let own = tempfile::tempdir().unwrap();
        std::env::set_var("IPYTHONDIR", own.path());
        let spec = of(&all(Path::new("/tmp/x.ipynb")), None, "python").expect("a Python kernel");
        let (tx, rx) = mpsc::channel();
        let start = || {
            let tx = tx.clone();
            Kernel::start(&spec, &std::env::temp_dir(), move |s| drop(tx.send(s))).unwrap()
        };
        let next = || rx.recv_timeout(Duration::from_secs(40)).expect("the kernel says something");
        let kernel = start();
        assert!(matches!(next(), Said::Ready(info) if info["name"] == "python"));
        let id = held(&kernel.process.child).as_ref().unwrap().id() as i32;
        // All a cell says, to its end.
        let ran = |code: &str| {
            let of = kernel.run(code).unwrap();
            let mut all = Vec::new();
            loop {
                match next() {
                    Said::Over(o, well) if o == of => return (all, well),
                    // Its own words before the first cell are no cell's.
                    Said::Printed(o, _) if o != of => {}
                    Said::Over(..) => {}
                    said => all.push(said),
                }
            }
        };
        let (all, well) = ran("import sys\nprint('one'); print('two', file=sys.stderr)\n40 + 2");
        assert!(well);
        assert!(matches!(&all[0], Said::Count(_, 1)), "{all:?}");
        let printed: Vec<&Value> = all.iter().filter_map(|s| if let Said::Printed(_, v) = s { Some(v) } else { None }).collect();
        assert!(printed.iter().any(|v| v["name"] == "stdout" && v["text"] == "one\n") && printed.iter().any(|v| v["name"] == "stderr"));
        assert!(printed.iter().any(|v| v["output_type"] == "execute_result" && v["data"]["text/plain"] == "42"));
        let (all, well) = ran("1/0");
        assert!(!well && all.iter().any(|s| matches!(s, Said::Printed(_, v) if v["ename"] == "ZeroDivisionError" && v["traceback"].is_array())));
        // Stopped in the middle, and there after it.
        let of = kernel.run("import time\ntime.sleep(60)").unwrap();
        while !matches!(next(), Said::Count(..)) {}
        std::thread::sleep(Duration::from_millis(300));
        let at = Instant::now();
        kernel.interrupt();
        loop {
            if let Said::Over(o, well) = next() {
                assert!(o == of && !well);
                break;
            }
        }
        assert!(at.elapsed() < Duration::from_secs(10));
        // What it asks for is typed, twice over, the second a secret.
        let of = kernel.run("import getpass\nprint(input('Name? ') + getpass.getpass('Key? '))").unwrap();
        let mut asked = Vec::new();
        loop {
            match next() {
                Said::Asks(o, words, secret) if o == of => {
                    kernel.answer(if secret { "é" } else { "caf" });
                    asked.push((words, secret));
                }
                Said::Printed(o, v) if o == of => assert_eq!(v["text"], "café\n"),
                Said::Over(o, well) if o == of => {
                    assert!(well);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(asked, [("Name? ".to_string(), false), ("Key? ".to_string(), true)]);
        // A child of its own goes with it.
        let (all, _) = ran("import subprocess; print(subprocess.Popen(['sleep', '600']).pid)");
        let child: i32 = all.iter().find_map(|s| if let Said::Printed(_, v) = s { v["text"].as_str()?.trim().parse().ok() } else { None }).unwrap();
        drop(kernel);
        let gone = |id: i32| (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(25));
            (unsafe { libc::kill(id, 0) }) != 0
        });
        assert!(gone(id), "the kernel is gone");
        assert!(gone(child), "and what it started");
        assert!(rx.try_recv().is_err(), "one ended by us says nothing of it");
        // One that ends by itself says so.
        let kernel = start();
        assert!(matches!(next(), Said::Ready(_)));
        kernel.run("import os; os._exit(3)");
        while !matches!(next(), Said::Gone(_)) {}
        assert!(kernel.process.over());
        let kernel = start();
        assert!(matches!(next(), Said::Ready(_)));
        let id = held(&kernel.process.child).as_ref().unwrap().id() as i32;
        end_all();
        assert!(gone(id));
    }

    #[test]
    fn a_program_that_is_no_kernel_says_why() {
        if cfg!(windows) {
            return;
        }
        let spec = Spec { name: "x".into(), title: "X".into(), language: "x".into(), program: "/bin/sh".into(), args: vec!["-c".into(), "echo No module named ipykernel >&2; exit 1".into()], env: Default::default(), by_message: false, folder: "/".into() };
        let (tx, rx) = mpsc::channel();
        let kernel = Kernel::start(&spec, Path::new("/"), move |s| drop(tx.send(s))).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)), Ok(Said::Gone("No module named ipykernel".into())));
        assert_eq!(kernel.run("1"), None);
    }

    #[test]
    fn what_is_said_is_what_a_notebook_keeps() {
        let m = |kind: &str, content: Value| said_by(Message { kind: kind.into(), of: "a".into(), content, head: Value::Null });
        assert_eq!(m("stream", json!({"name": "stdout", "text": "x"})), Some(Said::Printed("a".into(), json!({"output_type": "stream", "name": "stdout", "text": "x"}))));
        assert_eq!(m("clear_output", json!({"wait": true})), Some(Said::Clear("a".into(), true)));
        assert_eq!(m("update_display_data", json!({"data": {"text/plain": "2"}, "transient": {"display_id": "d"}})), Some(Said::Again("d".into(), json!({"data": {"text/plain": "2"}, "metadata": {}}))));
        assert_eq!(m("comm_open", json!({})), None);
    }
}
