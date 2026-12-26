//! A terminal of Emaki's own, with no window.
//!
//! Some things Claude Code takes only at its own prompt: ⇧Tab for the
//! mode, the `/model` and `/effort` pickers, a slash command, a dialog's
//! keys. For a session in the person's terminal the window reaches that
//! terminal. For a session with none, it used to open one. Now the
//! interactive `claude` runs here instead, on a pty this process owns,
//! and a screen model with no renderer keeps what it draws: `text` and
//! `styled` are that screen as the readers in `driver` take it
//! (`mode_on_screen`, `working_on_screen`, `dialog_on_screen`,
//! `suggestion_on_screen`), `rows` is the same screen as colored
//! stretches for the window to draw when the person has to see it, and
//! `write` is the keyboard.
//!
//! The child is an ordinary interactive session: it registers in Claude
//! Code's registry with an inbox, runs the status line, and writes the
//! same transcript `claude --resume` in any terminal would. One writer
//! per transcript still holds, so whoever starts one must know no other
//! process is behind the session, and must let this one go before the
//! session is taken up in a terminal of the person's.
//!
//! Every live one is found by its child's pid (`for_pid`), which is what
//! the registry names a session by, so the window's terminal functions
//! can ask here first and fall through to the person's terminal app.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::driver;
use crate::held;

/// The screen's size. Wide enough that Claude Code's pickers are not
/// cut, narrow enough to draw in the window's column.
pub const ROWS: u16 = 40;
pub const COLS: u16 = 96;
/// How many rows that have left the top of the screen are kept, for the
/// terminal panel to scroll back through.
pub const SCROLLBACK: usize = 5000;

/// A stretch of one row drawn the same way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    /// `0xRRGGBB`; None is the terminal's own ink or ground.
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    /// Which of the sixteen named colors the ink or the ground is, when
    /// the program named one: a terminal draws those in its own palette.
    pub fg_ix: Option<u8>,
    pub bg_ix: Option<u8>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    /// Where each of its cells begins in `text`, and how many columns it
    /// takes, as the screen model laid them out. A cell may hold more
    /// than one character (a letter and its accent, an emoji and its
    /// variation selector), and which are wide is the model's to say:
    /// counted again by a table of our own, an emoji the table did not
    /// have put everything after it a column off where the cursor was.
    pub cells: Vec<(usize, u8)>,
}

impl Span {
    /// Its cells, each what it holds and how many columns it takes. One
    /// made with no cells is a column a character.
    pub fn each_cell(&self) -> Vec<(&str, u8)> {
        if self.cells.is_empty() {
            return self.text.char_indices().map(|(at, c)| (&self.text[at..at + c.len_utf8()], 1)).collect();
        }
        (0..self.cells.len())
            .map(|i| {
                let (at, w) = self.cells[i];
                let end = self.cells.get(i + 1).map(|c| c.0).unwrap_or(self.text.len());
                (self.text.get(at..end).unwrap_or(""), w)
            })
            .collect()
    }

    fn same_look(&self, o: &Span) -> bool {
        self.fg == o.fg && self.bg == o.bg && self.fg_ix == o.fg_ix && self.bg_ix == o.bg_ix && self.bold == o.bold && self.dim == o.dim && self.italic == o.italic && self.underline == o.underline && self.inverse == o.inverse
    }
}

pub struct Pty {
    /// The child's pid: Claude Code's registry names the session by it.
    pub pid: i32,
    parser: Mutex<vt100::Parser>,
    /// Whether a resize reflows its lines (`reflow_on_resize`).
    reflows: std::sync::atomic::AtomicBool,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    alive: AtomicBool,
    started: Instant,
    last_output: Mutex<Instant>,
    /// Told whenever the screen may have changed, and when the program ends
    /// (`tell`).
    told: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// What the program last asked to have put on the clipboard (OSC
    /// 52), until the window takes it.
    copied: Mutex<Option<String>>,
    /// The process the child names as its own on another computer
    /// (`ANNOUNCE`), 0 until it has: a Claude Code there started over
    /// `ssh -tt`, whose registry record carries that pid, not this one.
    announced: std::sync::atomic::AtomicI32,
    /// What Claude Code's marks for a paste stand for ("Image #3", a
    /// picture's file here; "Pasted text #2", the words), for every paste
    /// noted (`note_paste`): its prompt shows the mark and never again
    /// what was pasted.
    noted: Mutex<std::collections::HashMap<String, String>>,
    /// How many times the screen changed, and its words as of one of them
    /// (`words`).
    drawn: std::sync::atomic::AtomicU64,
    words: Mutex<Option<(u64, Arc<str>)>>,
}

/// What one paste held, for `Pty::note_paste`: a picture by its file
/// here (pasted as its path, here or on another computer), or words.
#[derive(Debug, Clone)]
pub enum Pasted {
    Picture(String),
    Words(String),
}

static PASTE_MARK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\[(Image #(\d+)|Pasted text #(\d+))[^\]]*\]").unwrap());

/// The marks Claude Code shows for pastes in `text` ("Image #3",
/// "Pasted text #2"), each with its number.
pub fn paste_marks(text: &str) -> Vec<(String, u32)> {
    PASTE_MARK
        .captures_iter(text)
        .filter_map(|c| {
            let n = c.get(2).or(c.get(3))?.as_str().parse().ok()?;
            Some((c[1].to_string(), n))
        })
        .collect()
}

/// What a script started on another computer prints before it becomes
/// the program, so the terminal here learns the program's pid there:
/// `ESC ] 7337 ; emaki-pid=<pid> BEL`. A terminal reads it as a sequence
/// it does not know and shows nothing.
pub const ANNOUNCE: &str = "\\033]7337;emaki-pid=%s\\007";

/// The pid a script announced (`ANNOUNCE`) in `pending`, and `pending`
/// cut down to what may still be the start of one.
pub fn take_announced(pending: &mut Vec<u8>) -> Option<i32> {
    const START: &[u8] = b"\x1b]7337;emaki-pid=";
    let mut found = None;
    loop {
        let Some(at) = pending.windows(START.len()).position(|w| w == START) else {
            let keep = pending.len().saturating_sub(START.len() - 1);
            pending.drain(..keep);
            return found;
        };
        pending.drain(..at);
        let body = &pending[START.len()..];
        let Some(end) = body.iter().position(|b| *b == 0x07) else {
            if pending.len() > 64 {
                pending.clear();
            }
            return found;
        };
        found = std::str::from_utf8(&body[..end]).ok().and_then(|n| n.parse().ok()).or(found);
        pending.drain(..START.len() + end + 1);
    }
}

/// What a program hears of the mouse: a button let go, the pointer
/// moving with a button held, the pointer moving at all, and the form
/// the reports take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseWant {
    pub release: bool,
    pub drag: bool,
    pub motion: bool,
    pub form: MouseForm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseForm {
    /// `ESC [ M` and three bytes: nothing past column or row 223.
    Bytes,
    /// The same, each number a UTF-8 character.
    Utf8,
    /// `ESC [ < code ; column ; row` and `M`, or `m` for a button let go.
    Sgr,
}

/// One report of the mouse, as the bytes a terminal sends. `code` is the
/// button (0 left, 1 middle, 2 right; 64 and 65 the wheel up and down),
/// with 32 added while the pointer moves and 4, 8, 16 for Shift, Alt and
/// Control. The cell is counted from 0. Empty when the form cannot say it.
pub fn mouse_bytes(code: u8, col: u16, row: u16, press: bool, form: MouseForm) -> Vec<u8> {
    match form {
        MouseForm::Sgr => format!("\x1b[<{code};{};{}{}", col + 1, row + 1, if press { 'M' } else { 'm' }).into_bytes(),
        MouseForm::Bytes | MouseForm::Utf8 => {
            // A button let go is button 3 in these forms, the modifiers kept.
            let code = if press { code } else { code & !3 | 3 };
            let (b, x, y) = (32 + code as u32, 33 + col as u32, 33 + row as u32);
            let mut out = b"\x1b[M".to_vec();
            for v in [b, x, y] {
                if form == MouseForm::Utf8 {
                    let Some(c) = char::from_u32(v) else { return Vec::new() };
                    out.extend(c.to_string().as_bytes());
                } else if v <= 255 {
                    out.push(v as u8);
                } else {
                    return Vec::new();
                }
            }
            out
        }
    }
}

/// Every live one, for `for_pid`.
static LIVE: Mutex<Vec<Arc<Pty>>> = Mutex::new(Vec::new());

/// The hidden terminal whose child is `pid`, when there is one.
pub fn for_pid(pid: i32) -> Option<Arc<Pty>> {
    held(&LIVE).iter().find(|p| p.pid == pid && p.alive()).cloned()
}

/// The command for an interactive Claude Code on `session_id`: resumed,
/// or begun under that id in the mode, with the model and at the effort
/// level given ("" for Claude Code's own defaults).
pub fn claude_argv(session_id: &str, resume: bool, mode: &str, model: &str, effort: &str) -> Vec<String> {
    let bin = driver::claude_binary().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "claude".into());
    let mut argv = vec![bin, if resume { "--resume".into() } else { "--session-id".to_string() }, session_id.to_string()];
    if !resume {
        if !mode.is_empty() {
            argv.extend(["--permission-mode".to_string(), mode.to_string()]);
        }
        if !model.is_empty() && model != "default" {
            argv.extend(["--model".to_string(), model.to_string()]);
        }
        if !effort.is_empty() {
            argv.extend(["--effort".to_string(), effort.to_string()]);
        }
    }
    argv
}

/// The person's own shell, as a login shell, for the terminal panel: what
/// `SHELL` names, else `sh`. On Windows PowerShell, as Windows Terminal
/// opens: PowerShell 7 where it is installed, else the Windows PowerShell
/// every Windows has. The commands the agents page gives for Windows are
/// PowerShell's, and `cmd` answered the first of them "'irm' is not
/// recognized".
pub fn shell_argv() -> Vec<String> {
    if cfg!(windows) {
        static PWSH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let shell = PWSH.get_or_init(|| {
            let seven = std::env::var_os("ProgramFiles").map(|p| std::path::PathBuf::from(p).join("PowerShell").join("7"));
            let dirs = driver::windows_path_now().map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
            let five = std::env::var_os("SystemRoot").map(|r| std::path::PathBuf::from(r).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
            dirs.into_iter().chain(seven).map(|d| d.join("pwsh.exe")).find(|p| p.is_file()).or(five).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "powershell.exe".into())
        });
        return vec![shell.clone(), "-NoLogo".into()];
    }
    vec![std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into()), "-l".into()]
}

/// The environment for the child: `driver::child_env`, as a terminal
/// that is nobody's in particular. The app may have been started from a
/// terminal app, and Claude Code reads that app's marks to decide which
/// keyboard protocol to speak; here it gets the plain one.
fn child_env() -> Vec<(String, String)> {
    const THEIRS: &[&str] = &["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "TERM_SESSION_ID", "LC_TERMINAL", "LC_TERMINAL_VERSION", "TMUX", "TMUX_PANE", "STY", "NO_COLOR", "FORCE_COLOR", "COLUMNS", "LINES", "__CFBundleIdentifier"];
    const THEIR_PREFIXES: &[&str] = &["WEZTERM_", "KITTY_", "ITERM_", "VSCODE_", "KAKU_", "GHOSTTY_", "ALACRITTY_", "KONSOLE_", "WT_"];
    let mut env: Vec<(String, String)> =
        driver::child_env().into_iter().filter(|(k, _)| !THEIRS.contains(&k.as_str()) && !THEIR_PREFIXES.iter().any(|p| k.starts_with(p))).collect();
    env.push(("TERM".into(), "xterm-256color".into()));
    env.push(("COLORTERM".into(), "truecolor".into()));
    // On Windows a program installed since the app started is on the
    // PATH Windows keeps, not on the app's: a new terminal gets the one
    // kept now, as Windows Terminal's new tab does.
    if let Some(path) = driver::windows_path_now() {
        env.retain(|(k, _)| !k.eq_ignore_ascii_case("PATH"));
        env.push(("PATH".into(), path));
    }
    env
}

/// The newest whole "set the clipboard" sequence in `pending` (OSC 52:
/// `ESC ] 52 ; <which> ; <base64>` ended by BEL or `ESC \`), decoded, and
/// `pending` cut down to what may still be the start of one. A program
/// run in a terminal copies this way when it draws its own selection,
/// as Claude Code does, and a terminal that ignores it leaves "copied"
/// on the screen and nothing on the clipboard. A question (`?`) asks
/// what the clipboard holds, and is not answered.
pub fn take_osc52(pending: &mut Vec<u8>) -> Option<String> {
    const START: &[u8] = b"\x1b]52;";
    const MOST: usize = 4 << 20;
    let mut found = None;
    loop {
        let Some(at) = pending.windows(START.len()).position(|w| w == START) else {
            // Nothing begun, but the last bytes may be the start of one.
            let keep = pending.len().saturating_sub(START.len() - 1);
            pending.drain(..keep);
            return found;
        };
        pending.drain(..at);
        let body = &pending[START.len()..];
        let Some(end) = body.iter().position(|b| *b == 0x07 || *b == 0x1b) else {
            if pending.len() > MOST {
                pending.clear();
            }
            return found;
        };
        let data = body[..end].splitn(2, |b| *b == b';').nth(1).unwrap_or(&[]);
        if let Some(text) = std::str::from_utf8(data).ok().filter(|d| *d != "?").and_then(driver::base64_decode).and_then(|b| String::from_utf8(b).ok()) {
            found = Some(text);
        }
        pending.drain(..START.len() + end + 1);
    }
}

/// The copy any live terminal of ours asked for, if one did.
pub fn take_copied() -> Option<String> {
    held(&LIVE).iter().filter_map(|p| p.take_copied()).last()
}

impl Pty {
    /// Start `argv` in `cwd` on a pty of its own. `on_output` is called
    /// from the reading thread whenever the screen changed, and once more
    /// when the child is gone.
    pub fn spawn(argv: &[String], cwd: &str, on_output: Arc<dyn Fn() + Send + Sync>) -> Result<Arc<Pty>, String> {
        Self::spawn_with(argv, &[], cwd, on_output)
    }

    /// `spawn`, with more in the child's environment (`shell_marks`).
    pub fn spawn_with(argv: &[String], more_env: &[(String, String)], cwd: &str, on_output: Arc<dyn Fn() + Send + Sync>) -> Result<Arc<Pty>, String> {
        let (bin, rest) = argv.split_first().ok_or("nothing to run")?;
        let pair = native_pty_system().openpty(PtySize { rows: ROWS, cols: COLS, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(bin);
        cmd.args(rest);
        cmd.cwd(cwd);
        cmd.env_clear();
        for (k, v) in child_env().into_iter().chain(more_env.iter().cloned()) {
            cmd.env(k, v);
        }
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let pid = child.process_id().ok_or("the child has no pid")? as i32;
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let pty = Arc::new(Pty {
            pid,
            parser: Mutex::new(vt100::Parser::new(ROWS, COLS, SCROLLBACK)),
            reflows: std::sync::atomic::AtomicBool::new(false),
            writer: Mutex::new(writer),
            master: Mutex::new(pair.master),
            killer: Mutex::new(child.clone_killer()),
            alive: AtomicBool::new(true),
            started: Instant::now(),
            last_output: Mutex::new(Instant::now()),
            told: Mutex::new(None),
            copied: Mutex::new(None),
            announced: std::sync::atomic::AtomicI32::new(0),
            noted: Mutex::new(std::collections::HashMap::new()),
            drawn: std::sync::atomic::AtomicU64::new(0),
            words: Mutex::new(None),
        });
        held(&LIVE).push(Arc::clone(&pty));
        let log = std::env::var_os("EMAKI_PTY_LOG").and_then(|p| std::fs::File::create(p).ok());
        let me = Arc::clone(&pty);
        std::thread::Builder::new()
            .name("emaki-pty".into())
            .spawn(move || {
                let mut log = log;
                let mut buf = [0u8; 8192];
                // What a query was cut off at, at the end of the last read.
                let mut tail: Vec<u8> = Vec::new();
                // A copy the program asks for, which may come in pieces.
                let mut osc: Vec<u8> = Vec::new();
                // The pid a script on another computer names, which comes
                // first and once.
                let mut said: Option<Vec<u8>> = Some(Vec::new());
                loop {
                    let n = match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    if let Some(f) = log.as_mut() {
                        let _ = f.write_all(&buf[..n]);
                    }
                    me.feed(&buf[..n]);
                    *held(&me.last_output) = Instant::now();
                    tail.extend_from_slice(&buf[..n]);
                    me.answer_queries(&tail);
                    osc.extend_from_slice(&buf[..n]);
                    if let Some(text) = take_osc52(&mut osc) {
                        *held(&me.copied) = Some(text);
                    }
                    if let Some(pending) = said.as_mut() {
                        pending.extend_from_slice(&buf[..n]);
                        if let Some(pid) = take_announced(pending) {
                            me.announced.store(pid, Ordering::SeqCst);
                            // `ssh` hears of a new size only once it is
                            // up, and the window sized the terminal the
                            // moment it began: the program there kept the
                            // size it began at, wider and taller than the
                            // screen here. Up it is now, as the program
                            // there is speaking, so the size goes again.
                            me.size_again();
                            said = None;
                        } else if me.started.elapsed() > std::time::Duration::from_secs(60) {
                            said = None;
                        }
                    }
                    let keep = tail.len().saturating_sub(8);
                    tail.drain(..keep);
                    // A sequence answered once is not kept to be answered again.
                    if tail.ends_with(b"n") || tail.ends_with(b"c") {
                        tail.clear();
                    }
                    on_output();
                    me.say();
                }
                me.alive.store(false, Ordering::SeqCst);
                held(&LIVE).retain(|p| !Arc::ptr_eq(p, &me));
                on_output();
                me.say();
            })
            .map_err(|e| e.to_string())?;
        // The child is waited for, so it leaves no zombie behind.
        let me = Arc::clone(&pty);
        std::thread::spawn(move || {
            let _ = child.wait();
            me.alive.store(false, Ordering::SeqCst);
            me.say();
        });
        Ok(pty)
    }

    /// What a program asks its terminal and waits on: where the cursor
    /// is (`ESC [ 6 n`) and what kind of terminal this is (`ESC [ c`).
    /// The screen model answers nothing by itself.
    fn answer_queries(&self, recent: &[u8]) {
        let has = |needle: &[u8]| recent.windows(needle.len()).any(|w| w == needle);
        if has(b"\x1b[6n") {
            let (row, col) = held(&self.parser).screen().cursor_position();
            self.write(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
        }
        if has(b"\x1b[c") || has(b"\x1b[0c") {
            self.write(b"\x1b[?62;c");
        }
    }

    /// The text the program asked to have copied since this was last
    /// asked, once. A terminal with no window has no clipboard of its
    /// own: the window puts it on the system's.
    pub fn take_copied(&self) -> Option<String> {
        held(&self.copied).take()
    }

    /// Have `f` called, from a thread of the terminal's, whenever its screen
    /// may have changed and when its program ends: who shows it draws then,
    /// and looks at nothing meanwhile. One listener at a time.
    pub fn tell(&self, f: impl Fn() + Send + 'static) {
        *held(&self.told) = Some(Box::new(f));
    }

    fn say(&self) {
        if let Some(f) = held(&self.told).as_ref() {
            f();
        }
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// The child's pid on the computer it runs on, when that is another
    /// (`ANNOUNCE`); `None` until it has said.
    pub fn announced(&self) -> Option<i32> {
        Some(self.announced.load(Ordering::SeqCst)).filter(|p| *p > 0)
    }

    /// How long ago the screen last changed.
    pub fn quiet_for(&self) -> std::time::Duration {
        held(&self.last_output).elapsed()
    }

    pub fn age(&self) -> std::time::Duration {
        self.started.elapsed()
    }

    /// Keys, as bytes.
    pub fn write(&self, bytes: &[u8]) {
        let mut w = held(&self.writer);
        let _ = w.write_all(bytes);
        let _ = w.flush();
    }

    /// Words put in the prompt the way a paste arrives, so new lines in
    /// them stay new lines and send nothing.
    pub fn paste(&self, text: &str) {
        self.write(&self.paste_bytes(text));
    }

    /// Notes what the marks a paste brings stand for, once Claude Code
    /// has drawn them: `before` is `paste_marks` of the screen before the
    /// paste. Pictures become "Image #n" in their order, and words long
    /// enough to fold become "Pasted text #n". Looked at on a thread of
    /// its own, for as long as Claude Code takes to fold a long paste.
    pub fn note_paste(self: &Arc<Self>, before: Vec<(String, u32)>, pasted: Vec<Pasted>) {
        let pty = Arc::clone(self);
        std::thread::spawn(move || {
            let pictures: Vec<String> = pasted.iter().filter_map(|p| if let Pasted::Picture(f) = p { Some(f.clone()) } else { None }).collect();
            let words: Option<String> = pasted.iter().rev().find_map(|p| if let Pasted::Words(w) = p { Some(w.clone()) } else { None });
            let started = Instant::now();
            while started.elapsed() < std::time::Duration::from_secs(3) && pty.alive() {
                std::thread::sleep(std::time::Duration::from_millis(60));
                let mut new: Vec<(String, u32)> = paste_marks(&pty.text()).into_iter().filter(|m| !before.contains(m)).collect();
                new.sort_by_key(|m| m.1);
                new.dedup();
                let images: Vec<&(String, u32)> = new.iter().filter(|m| m.0.starts_with("Image")).collect();
                let text = new.iter().find(|m| m.0.starts_with("Pasted text"));
                let mut noted = held(&pty.noted);
                for (mark, file) in images.iter().zip(&pictures) {
                    noted.insert(mark.0.clone(), file.clone());
                }
                if let (Some(mark), Some(w)) = (text, &words) {
                    noted.insert(mark.0.clone(), w.clone());
                }
                if images.len() >= pictures.len() && (words.is_none() || text.is_some()) {
                    return;
                }
            }
        });
    }

    /// What is typed in the prompt with each mark of a noted paste put
    /// back: words in their place, pictures taken out (with the space
    /// after the mark) and given by their files here. A mark nothing was
    /// noted for stays as Claude Code wrote it.
    pub fn unfold(&self, text: &str) -> (String, Vec<String>) {
        let noted = held(&self.noted).clone();
        let mut out = String::new();
        let mut pictures = Vec::new();
        let mut at = 0;
        for c in PASTE_MARK.captures_iter(text) {
            let whole = c.get(0).unwrap();
            let Some(stands) = noted.get(&c[1]) else { continue };
            out.push_str(&text[at..whole.start()]);
            at = whole.end();
            if c[1].starts_with("Image") {
                pictures.push(stands.clone());
                if text[at..].starts_with(' ') {
                    at += 1;
                }
            } else {
                out.push_str(stands);
            }
        }
        out.push_str(&text[at..]);
        (out, pictures)
    }

    /// What a paste's mark stands for, when it was noted.
    pub fn noted(&self, mark: &str) -> Option<String> {
        held(&self.noted).get(mark).cloned()
    }

    /// What `paste` sends for these words.
    pub fn paste_bytes(&self, text: &str) -> Vec<u8> {
        if held(&self.parser).screen().bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.replace('\n', " ").into_bytes()
        }
    }

    /// From now on a resize reflows the lines, as a terminal window's
    /// does: a shell's. The agent's terminal does not: Claude Code draws
    /// its whole input again at a resize, from as many rows up as it had
    /// drawn, and reflowed under it that left its rows twice.
    pub fn reflow_on_resize(&self) {
        self.reflows.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn resize(&self, rows: u16, cols: u16) {
        // Asked before the program hears of the new size.
        let keep = self.edits_its_line();
        let _ = held(&self.master).resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        let mut parser = held(&self.parser);
        let reflows = self.reflows.load(std::sync::atomic::Ordering::Relaxed);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if reflows { parser.screen_mut().set_size_reflowed(rows, cols, keep) } else { parser.screen_mut().set_size(rows, cols) })).is_err() {
            *parser = vt100::Parser::new(rows, cols, SCROLLBACK);
        }
        self.drawn.fetch_add(1, Ordering::Release);
    }

    /// The program's output to the screen. The screen model is another's
    /// (vt100), and a panic in it here, on the thread that reads the pty,
    /// left its lock poisoned and the window's next look at the screen
    /// aborted the app: a screen that panics is begun again at its size,
    /// and the program's next drawing fills it.
    fn feed(&self, bytes: &[u8]) {
        let mut parser = held(&self.parser);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parser.process(bytes))).is_err() {
            let (rows, cols) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parser.screen().size())).unwrap_or((ROWS, COLS));
            *parser = vt100::Parser::new(rows, cols, SCROLLBACK);
        }
        self.drawn.fetch_add(1, Ordering::Release);
    }

    /// The size said to the child again: a step wider and back, since a
    /// size the same as before is not told.
    fn size_again(&self) {
        let (rows, cols) = self.size();
        let master = held(&self.master);
        let _ = master.resize(PtySize { rows, cols: cols.saturating_add(1), pixel_width: 0, pixel_height: 0 });
        let _ = master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
    }

    /// The screen's size: rows, columns.
    pub fn size(&self) -> (u16, u16) {
        held(&self.parser).screen().size()
    }

    /// Where the cursor is, row and column, unless the program hid it.
    pub fn cursor(&self) -> Option<(u16, u16)> {
        let parser = held(&self.parser);
        let screen = parser.screen();
        (!screen.hide_cursor()).then(|| screen.cursor_position())
    }

    /// Where the cursor is, hidden or not: where what is typed goes, as
    /// near as a program that draws a cursor of its own lets it be told.
    pub fn caret(&self) -> (u16, u16) {
        held(&self.parser).screen().cursor_position()
    }

    /// Whether the program asked for the arrow keys in their application
    /// form (`ESC O A`), as a full-screen editor does.
    pub fn app_cursor(&self) -> bool {
        held(&self.parser).screen().application_cursor()
    }

    /// Whether the program reading the keys now edits its own line: a
    /// shell at its prompt, Claude Code, Python's or node's prompt, a
    /// program in the shell as much as the shell. Each takes the terminal
    /// out of its line-at-a-time mode and takes the arrow keys a click or
    /// a deletion is made of. A command that reads whole lines, or none,
    /// leaves that mode on, and would print them. Off Unix, always.
    pub fn edits_its_line(&self) -> bool {
        #[cfg(unix)]
        {
            let Some(fd) = held(&self.master).as_raw_fd() else { return true };
            // SAFETY: a termios is plain data, filled by the call.
            let mut t: libc::termios = unsafe { std::mem::zeroed() };
            if unsafe { libc::tcgetattr(fd, &mut t) } != 0 {
                return true;
            }
            t.c_lflag & libc::ICANON == 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    /// Where what is typed at the prompt begins, as the shell marked it
    /// (OSC 133 `B`, `shell_marks`): a line counted from the screen's top
    /// row, less than 0 for one that has left it, and a column.
    pub fn typing_start(&self) -> Option<(i64, u16)> {
        held(&self.parser).screen().typing_start()
    }

    /// Whether the program has the screen to itself (an editor, a
    /// pager), where there is nothing to scroll back to.
    pub fn alt_screen(&self) -> bool {
        held(&self.parser).screen().alternate_screen()
    }

    /// The screen as it was `back` rows ago, and how far back that
    /// really is (there may be fewer rows kept). The look is taken and
    /// the screen put back at once: the readers of `rows`, `text` and
    /// `styled` always see it as it is now.
    pub fn rows_back(&self, back: usize) -> (Vec<Vec<Span>>, usize) {
        let mut parser = held(&self.parser);
        parser.screen_mut().set_scrollback(back);
        let at = parser.screen().scrollback();
        let rows = rows_of(parser.screen());
        parser.screen_mut().set_scrollback(0);
        (rows, at)
    }

    /// Which rows of that look run on into the next, a long line and
    /// not two: copied, such rows are one line.
    pub fn wraps_back(&self, back: usize) -> Vec<bool> {
        let mut parser = held(&self.parser);
        parser.screen_mut().set_scrollback(back);
        let rows = parser.screen().size().0;
        let wraps = (0..rows).map(|r| parser.screen().row_wrapped(r)).collect();
        parser.screen_mut().set_scrollback(0);
        wraps
    }

    /// How many rows that have left the screen are kept, which is as far
    /// back as it scrolls.
    pub fn kept_back(&self) -> usize {
        let mut parser = held(&self.parser);
        parser.screen_mut().set_scrollback(usize::MAX);
        let kept = parser.screen().scrollback();
        parser.screen_mut().set_scrollback(0);
        kept
    }

    /// The lines from `from` to `to`, counted from the screen's top row
    /// as it is now and less than 0 for those that have left it, each
    /// with whether it runs on into the next. Held to the lines there
    /// are: the first is the line it begins at, `from` or the oldest kept.
    pub fn lines(&self, from: i64, to: i64) -> (i64, Vec<(Vec<Span>, bool)>) {
        lines_of(&mut held(&self.parser), from, to)
    }

    /// The screen and everything that has left it are forgotten, as a
    /// terminal's "clear" does, and what the program asked for (the
    /// mouse, pastes in brackets, the cursor) is kept. Not where a
    /// program has the screen to itself: `false` then, and nothing done.
    /// The program is not told; a redraw is the caller's to ask for.
    pub fn clear_all(&self) -> bool {
        use vt100::{MouseProtocolEncoding as E, MouseProtocolMode as M};
        let mut parser = held(&self.parser);
        let screen = parser.screen();
        if screen.alternate_screen() {
            return false;
        }
        let mut again: Vec<u8> = Vec::new();
        for (on, seq) in [
            (screen.bracketed_paste(), &b"\x1b[?2004h"[..]),
            (screen.application_cursor(), b"\x1b[?1h"),
            (screen.application_keypad(), b"\x1b="),
            (screen.hide_cursor(), b"\x1b[?25l"),
            (screen.mouse_protocol_mode() == M::Press, b"\x1b[?9h"),
            (screen.mouse_protocol_mode() == M::PressRelease, b"\x1b[?1000h"),
            (screen.mouse_protocol_mode() == M::ButtonMotion, b"\x1b[?1002h"),
            (screen.mouse_protocol_mode() == M::AnyMotion, b"\x1b[?1003h"),
            (screen.mouse_protocol_encoding() == E::Utf8, b"\x1b[?1005h"),
            (screen.mouse_protocol_encoding() == E::Sgr, b"\x1b[?1006h"),
        ] {
            if on {
                again.extend(seq);
            }
        }
        parser.process(b"\x1bc");
        parser.process(&again);
        true
    }

    /// What the program asked to be told of the mouse, when anything.
    pub fn mouse(&self) -> Option<MouseWant> {
        use vt100::{MouseProtocolEncoding as E, MouseProtocolMode as M};
        let parser = held(&self.parser);
        let screen = parser.screen();
        let mode = screen.mouse_protocol_mode();
        if mode == M::None {
            return None;
        }
        Some(MouseWant {
            release: mode != M::Press,
            drag: matches!(mode, M::ButtonMotion | M::AnyMotion),
            motion: mode == M::AnyMotion,
            form: match screen.mouse_protocol_encoding() {
                E::Sgr => MouseForm::Sgr,
                E::Utf8 => MouseForm::Utf8,
                E::Default => MouseForm::Bytes,
            },
        })
    }

    /// Let the child go, as closing a terminal's window does.
    pub fn kill(&self) {
        let _ = held(&self.killer).kill();
        self.alive.store(false, Ordering::SeqCst);
        held(&LIVE).retain(|p| p.pid != self.pid);
    }

    /// The screen as stretches of text, a row at a time.
    pub fn rows(&self) -> Vec<Vec<Span>> {
        rows_of(held(&self.parser).screen())
    }

    /// The screen as plain text, a line a row.
    pub fn text(&self) -> String {
        plain(&self.rows())
    }

    /// The same, kept until the screen changes, for what asks at every draw.
    pub fn words(&self) -> Arc<str> {
        let now = self.drawn.load(Ordering::Acquire);
        let mut kept = held(&self.words);
        match &*kept {
            Some((of, words)) if *of == now => Arc::clone(words),
            _ => {
                let words: Arc<str> = self.text().into();
                *kept = Some((now, Arc::clone(&words)));
                words
            }
        }
    }

    /// The screen with its colors written out as a terminal writes them,
    /// which is what `driver`'s readers take.
    pub fn styled(&self) -> String {
        styled(&self.rows())
    }
}

/// xterm's 256 colors.
fn indexed(i: u8) -> u32 {
    const BASE: [u32; 16] = [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    match i {
        0..=15 => BASE[i as usize],
        16..=231 => {
            let i = i as u32 - 16;
            let level = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
            level(i / 36) << 16 | level(i / 6 % 6) << 8 | level(i % 6)
        }
        _ => {
            let v = 8 + 10 * (i as u32 - 232);
            v << 16 | v << 8 | v
        }
    }
}

fn rgb(c: vt100::Color) -> Option<u32> {
    match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(i) => Some(indexed(i)),
        vt100::Color::Rgb(r, g, b) => Some((r as u32) << 16 | (g as u32) << 8 | b as u32),
    }
}

fn named(c: vt100::Color) -> Option<u8> {
    match c {
        vt100::Color::Idx(i) if i < 16 => Some(i),
        _ => None,
    }
}

/// `Pty::lines`, of a screen model.
fn lines_of(parser: &mut vt100::Parser, from: i64, to: i64) -> (i64, Vec<(Vec<Span>, bool)>) {
    let rows = parser.screen().size().0 as i64;
    parser.screen_mut().set_scrollback(usize::MAX);
    let kept = parser.screen().scrollback() as i64;
    let (mut at, to) = (from.max(-kept), to.min(rows - 1));
    let first = at;
    let mut out = Vec::new();
    while at <= to {
        // The look whose top row is `at`, or the screen itself, and of it
        // the rows asked for alone. Read whole, a line asked for cost a
        // screen, and a walk up a long run of output (`term_typing` where
        // the prompt has no mark) a screen a line.
        let back = (-at).max(0);
        parser.screen_mut().set_scrollback(back as usize);
        let top = at + back;
        let foot = (top + to - at).min(rows - 1);
        for (r, row) in (top..=foot).zip(rows_in(parser.screen(), top as u16..foot as u16 + 1)) {
            out.push((row, parser.screen().row_wrapped(r as u16)));
            at += 1;
        }
    }
    parser.screen_mut().set_scrollback(0);
    (first, out)
}

/// A screen as stretches of text, a row at a time, blank to the right
/// of the last thing written.
pub fn rows_of(screen: &vt100::Screen) -> Vec<Vec<Span>> {
    rows_in(screen, 0..screen.size().0)
}

/// `rows_of`, of those rows of the screen alone.
fn rows_in(screen: &vt100::Screen, rows: std::ops::Range<u16>) -> Vec<Vec<Span>> {
    let cols = screen.size().1;
    rows
        .map(|r| {
            let mut out: Vec<Span> = Vec::new();
            for c in 0..cols {
                let Some(cell) = screen.cell(r, c) else { continue };
                if cell.is_wide_continuation() {
                    continue;
                }
                let span = Span {
                    text: if cell.has_contents() { cell.contents().to_string() } else { " ".into() },
                    fg: rgb(cell.fgcolor()),
                    bg: rgb(cell.bgcolor()),
                    fg_ix: named(cell.fgcolor()),
                    bg_ix: named(cell.bgcolor()),
                    bold: cell.bold(),
                    dim: cell.dim(),
                    italic: cell.italic(),
                    underline: cell.underline(),
                    inverse: cell.inverse(),
                    cells: vec![(0, if cell.is_wide() { 2 } else { 1 })],
                };
                match out.last_mut() {
                    Some(last) if last.same_look(&span) => {
                        let base = last.text.len();
                        last.text.push_str(&span.text);
                        last.cells.push((base, span.cells[0].1));
                    }
                    _ => out.push(span),
                }
            }
            // Nothing drawn after the last mark: unstyled blanks go.
            while out.last().is_some_and(|s| s.bg.is_none() && !s.inverse && !s.underline && s.text.trim_end_matches(' ').is_empty()) {
                out.pop();
            }
            if let Some(last) = out.last_mut().filter(|s| s.bg.is_none() && !s.inverse && !s.underline) {
                let n = last.text.trim_end_matches(' ').len();
                last.text.truncate(n);
                last.cells.retain(|(at, _)| *at < n);
            }
            out
        })
        .collect()
}

/// What a screen of that size holds once `bytes` have been written to
/// it: the screen model without a pty, for a test or a recorded log.
pub fn rows_after(bytes: &[u8], rows: u16, cols: u16) -> Vec<Vec<Span>> {
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(bytes);
    rows_of(parser.screen())
}

/// The part of the screen worth drawing when the person has to see it.
/// Claude Code opens a picker (`/model`, `/effort`) under a line of
/// "▔" at the foot of the screen, with the conversation above it: only
/// the picker is kept. Any other screen is kept whole, without its blank
/// edges and with each run of blank rows as one.
/// Whether a picker is on the screen: the line of "▔" Claude Code opens
/// one under.
pub fn picker_up(rows: &[Vec<Span>]) -> bool {
    rows.iter().any(|row| row.iter().flat_map(|s| s.text.chars()).filter(|c| *c == '▔').count() >= 20)
}

pub fn panel_rows(rows: Vec<Vec<Span>>) -> Vec<Vec<Span>> {
    let kept = panel_kept(&rows);
    rows.into_iter().enumerate().filter(|(i, _)| kept.contains(i)).map(|(_, row)| row).collect()
}

/// Which rows of a screen `panel_rows` keeps, so a place on the screen is
/// found on the card.
pub fn panel_kept(rows: &[Vec<Span>]) -> Vec<usize> {
    let text = |row: &Vec<Span>| row.iter().map(|s| s.text.as_str()).collect::<String>();
    let blank = |row: &Vec<Span>| text(row).trim().is_empty();
    let edge = rows.iter().rposition(|row| text(row).chars().filter(|c| *c == '▔').count() >= 20);
    let mut out: Vec<usize> = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(edge.map(|e| e + 1).unwrap_or(0)) {
        if blank(row) && out.last().is_none_or(|last| blank(&rows[*last])) {
            continue;
        }
        out.push(i);
    }
    while out.last().is_some_and(|last| blank(&rows[*last])) {
        out.pop();
    }
    out
}

/// A stretch of a row the pointer can press, and the keys that press it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub row: usize,
    /// Where it starts and ends in the row, in characters.
    pub start: usize,
    pub end: usize,
    pub keys: Vec<u8>,
}

/// What on a screen takes a click. Claude Code's own interface takes no
/// mouse, so a click is turned into the keys that do the same, for the
/// three things its pickers are made of: a numbered choice ("❯ 2. Opus
/// 5.5"), reached from the one the pointer is on with that many arrows up
/// or down; a level under a slider ("low medium high"), reached from the
/// one under the "▲" with arrows left or right; and a key the screen names
/// ("Enter to confirm", "s for this session only", "Esc to cancel", "Tab
/// to toggle"), which is that key. A click on a choice or a level also
/// confirms it, with Return after the arrows, so the one the pointer is
/// already on is Return alone; `s`, for the session only, stays a key
/// named at the foot.
pub fn hits(rows: &[Vec<Span>]) -> Vec<Hit> {
    let lines: Vec<Vec<char>> = rows.iter().map(|row| row.iter().flat_map(|s| s.text.chars()).collect()).collect();
    // A numbered choice: whether the pointer is on it, its number, and
    // where its text starts.
    let choice = |line: &[char]| -> Option<(bool, i64, usize)> {
        let start = line.iter().position(|c| !c.is_whitespace())?;
        let mut at = start;
        let pointed = line[at] == '❯';
        if matches!(line[at], '❯' | '↓' | '↑') {
            at += 1;
            while line.get(at).is_some_and(|c| c.is_whitespace()) {
                at += 1;
            }
        }
        let digits: String = line[at..].iter().take_while(|c| c.is_ascii_digit()).collect();
        let after = at + digits.len();
        (!digits.is_empty() && line.get(after) == Some(&'.') && line.get(after + 1).is_some_and(|c| c.is_whitespace())).then(|| (pointed, digits.parse().unwrap_or(0), start))
    };
    // To the choice, and Return on it: a click picks, as it does anywhere.
    // No list is longer than `MOST_STEPS`: a number read off another line
    // ("1730000000. done") asked for gigabytes of arrows.
    const MOST_STEPS: u64 = 99;
    let arrows = |steps: i64, back: &str, on: &str| -> Vec<u8> { format!("{}\r", (if steps < 0 { back } else { on }).repeat(steps.unsigned_abs().min(MOST_STEPS) as usize)).into_bytes() };
    let pointed = lines.iter().find_map(|l| choice(l).filter(|c| c.0).map(|c| c.1));
    let mut out = Vec::new();
    // Choices with no numbers ("❯ No, exit" over "Yes, I trust this
    // folder"): the rows above and below the pointed one that start in
    // its column, up to a blank row or another indent. Only on a screen
    // with no numbered choice, where "❯" is nothing else.
    let mut bare: Vec<usize> = Vec::new();
    if pointed.is_none() && !lines.iter().any(|l| choice(l).is_some()) {
        let at = |line: &[char]| -> Option<(bool, usize)> {
            let start = line.iter().position(|c| !c.is_whitespace())?;
            if line[start] != '❯' {
                return Some((false, start));
            }
            let text = (start + 1..line.len()).find(|ix| !line[*ix].is_whitespace())?;
            Some((true, text))
        };
        if let Some((on, col)) = lines.iter().enumerate().find_map(|(row, l)| at(l).filter(|a| a.0).map(|a| (row, a.1))) {
            let same = |row: usize| at(&lines[row]) == Some((false, col));
            let first = (0..on).rev().take_while(|row| same(*row)).last().unwrap_or(on);
            let last = (on + 1..lines.len()).take_while(|row| same(*row)).last().unwrap_or(on);
            if first != last {
                for row in first..=last {
                    out.push(Hit { row, start: col, end: lines[row].len(), keys: arrows(row as i64 - on as i64, "\x1b[A", "\x1b[B") });
                    bare.push(row);
                }
            }
        }
    }
    for (row, line) in lines.iter().enumerate() {
        if bare.contains(&row) {
            continue;
        }
        if let Some((_, n, start)) = choice(line) {
            if let Some(from) = pointed {
                let mut keys = arrows(n - from, "\x1b[A", "\x1b[B");
                // "Type something" is a field: the pointer goes there and
                // the person types. Return on it empty ended the question
                // unanswered.
                if line.iter().collect::<String>().contains("Type something") {
                    keys.pop();
                }
                out.push(Hit { row, start, end: line.len(), keys });
            }
            continue;
        }
        // The levels under a slider: the row above is the rule with its mark.
        let slider = row.checked_sub(1).map(|r| &lines[r]).and_then(|above| {
            let mark = above.iter().position(|c| *c == '▲')?;
            let from = above.iter().position(|c| matches!(c, '─' | '▲'))?;
            let to = above.iter().rposition(|c| matches!(c, '─' | '▲'))?;
            Some((mark, from, to))
        });
        // The row's pieces: what stands between runs of spaces or "·".
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        let mut begin = None;
        for at in 0..=line.len() {
            let gap = at == line.len() || line[at] == '·' || (line[at] == ' ' && (line.get(at + 1).is_none_or(|c| matches!(c, ' ' | '·')) || at.checked_sub(1).is_some_and(|b| matches!(line[b], ' ' | '·'))));
            match (gap, begin) {
                (false, None) => begin = Some(at),
                (true, Some(b)) => {
                    pieces.push((b, at));
                    begin = None;
                }
                _ => {}
            }
        }
        if let Some((mark, from, to)) = slider {
            // On a slider's row a level is one word.
            let mut words: Vec<(usize, usize)> = Vec::new();
            let mut begin = None;
            for at in 0..=line.len() {
                let gap = at == line.len() || line[at].is_whitespace();
                match (gap, begin) {
                    (false, None) => begin = Some(at),
                    (true, Some(b)) => {
                        words.push((b, at));
                        begin = None;
                    }
                    _ => {}
                }
            }
            let levels: Vec<(usize, usize)> = words.into_iter().filter(|(a, b)| *a + 1 >= from && *b <= to + 2).collect();
            let center = |(a, b): &(usize, usize)| (a + b) as i64;
            if let Some(on) = levels.iter().enumerate().min_by_key(|(_, l)| (center(l) - 2 * mark as i64 - 1).abs()).map(|(ix, _)| ix) {
                for (ix, (a, b)) in levels.iter().enumerate() {
                    out.push(Hit { row, start: *a, end: *b, keys: arrows(ix as i64 - on as i64, "\x1b[D", "\x1b[C") });
                }
                pieces.retain(|(a, _)| *a > to + 2);
            }
        }
        // A key the screen names: "<key> to …" or "<key> for …".
        for (a, b) in pieces {
            let text: String = line[a..b].iter().collect();
            let mut words = text.split_whitespace();
            let key: &[u8] = match words.next() {
                Some("Enter") => b"\r",
                Some("Esc") => b"\x1b",
                Some("Tab") => b"\t",
                Some("Space") => b" ",
                Some(k) if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => k.as_bytes(),
                _ => continue,
            };
            if matches!(words.next(), Some("to" | "for")) && words.next().is_some() {
                out.push(Hit { row, start: a, end: b, keys: key.to_vec() });
            }
        }
    }
    out
}

/// A web address on a screen, with the stretch of each row it takes:
/// row, start and end in characters. A program draws a long one as rows,
/// cut at the screen's edge with no mark (Claude Code's sign-in page is
/// five), so an address that runs to the end of its row goes on with what
/// begins the next one.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkRun {
    pub url: String,
    pub parts: Vec<(usize, usize, usize)>,
}

/// Every web address on the screen (`LinkRun`).
pub fn links(rows: &[Vec<Span>]) -> Vec<LinkRun> {
    let texts: Vec<Vec<char>> = rows.iter().map(|row| row.iter().flat_map(|s| s.text.chars()).collect::<String>().trim_end().chars().collect()).collect();
    let url_char = |c: char| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c);
    let mut found = Vec::new();
    let mut r = 0;
    while r < texts.len() {
        let line = &texts[r];
        let mut i = 0;
        let mut next_row = r + 1;
        while i + 8 <= line.len() {
            let at: String = line[i..].iter().take(8).collect();
            if !(at.starts_with("https://") || at.starts_with("http://")) || (i > 0 && url_char(line[i - 1]) && line[i - 1] != '(') {
                i += 1;
                continue;
            }
            let end = line[i..].iter().position(|c| !url_char(*c)).map(|n| i + n).unwrap_or(line.len());
            let mut url: String = line[i..end].iter().collect();
            let mut parts = vec![(r, i, end)];
            // Run to its row's end: what begins the next row goes on with it.
            let (mut row, mut reached) = (r, end == line.len());
            while reached && row + 1 < texts.len() {
                let more = &texts[row + 1];
                let n = more.iter().position(|c| !url_char(*c)).unwrap_or(more.len());
                if n == 0 {
                    break;
                }
                row += 1;
                url.extend(more[..n].iter());
                parts.push((row, 0, n));
                reached = n == more.len();
            }
            // The stop after it is not part of it.
            while url.ends_with(['.', ',', ';', ':', '!', '?', ')', ']']) && !(url.ends_with(')') && url.contains('(')) {
                url.pop();
                if let Some(last) = parts.last_mut() {
                    last.2 -= 1;
                }
            }
            found.push(LinkRun { url, parts });
            if row > r {
                next_row = row + 1;
                break;
            }
            i = end;
        }
        r = next_row.max(r + 1);
    }
    found
}

pub fn plain(rows: &[Vec<Span>]) -> String {
    rows.iter().map(|row| row.iter().map(|s| s.text.as_str()).collect::<String>().trim_end_matches(' ').to_string()).collect::<Vec<_>>().join("\n")
}

/// The rows with each stretch's look written before it, one sequence an
/// attribute, which is the form every reader in `driver` takes.
pub fn styled(rows: &[Vec<Span>]) -> String {
    let mut out = String::new();
    for (ix, row) in rows.iter().enumerate() {
        if ix > 0 {
            out.push('\n');
        }
        let mut styled = false;
        for s in row {
            let plain = s.fg.is_none() && s.bg.is_none() && !(s.bold || s.dim || s.italic || s.underline || s.inverse);
            if styled || !plain {
                out.push_str("\x1b[0m");
            }
            styled = !plain;
            for (on, code) in [(s.bold, 1), (s.dim, 2), (s.italic, 3), (s.underline, 4), (s.inverse, 7)] {
                if on {
                    out.push_str(&format!("\x1b[{code}m"));
                }
            }
            for (color, code) in [(s.bg, 48), (s.fg, 38)] {
                if let Some(c) = color {
                    out.push_str(&format!("\x1b[{code};2;{};{};{}m", c >> 16 & 0xff, c >> 8 & 0xff, c & 0xff));
                }
            }
            out.push_str(&s.text);
        }
        if styled {
            out.push_str("\x1b[0m");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_cut_into_rows_is_read_whole() {
        let row = |t: &str| vec![Span { text: t.to_string(), ..Span::default() }];
        let rows = vec![
            row("  Browser didn't open? Use the url below to sign in (c to copy)"),
            row(""),
            row("https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c"),
            row("&state=wAdPX1    "),
            row("  Paste code here if prompted > see https://a.io."),
        ];
        let got = links(&rows);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].url, "https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c&state=wAdPX1");
        assert_eq!(got[0].parts, vec![(2, 0, 63), (3, 0, 13)]);
        assert_eq!(got[1].url, "https://a.io");
        assert_eq!(got[1].parts, vec![(4, 36, 48)]);
    }

    #[test]
    fn the_pid_a_script_there_names_is_read_across_reads() {
        let mut pending = b"Last login\r\n\x1b]7337;emaki-p".to_vec();
        assert_eq!(take_announced(&mut pending), None);
        pending.extend_from_slice(b"id=4242\x07\x1b[?25l");
        assert_eq!(take_announced(&mut pending), Some(4242));
        // What the format in the script prints is what is read.
        let printed = ANNOUNCE.replace("\\033", "\x1b").replace("\\007", "\x07").replace("%s", "77");
        assert_eq!(take_announced(&mut printed.into_bytes()), Some(77));
        let mut none = b"plain output".to_vec();
        assert_eq!(take_announced(&mut none), None);
        assert!(none.len() < 20);
    }

    /// The screen's rows and the scrollback above them, as text.
    fn everything(p: &mut vt100::Parser) -> Vec<String> {
        let (_, cols) = p.screen().size();
        p.screen_mut().set_scrollback(usize::MAX);
        let back = p.screen().scrollback();
        let mut out = Vec::new();
        for b in (1..=back).rev() {
            p.screen_mut().set_scrollback(b);
            out.push(p.screen().rows(0, cols).next().unwrap_or_default());
        }
        p.screen_mut().set_scrollback(0);
        out.extend(p.screen().rows(0, cols));
        while out.last().is_some_and(|r| r.is_empty()) {
            out.pop();
        }
        out
    }

    #[test]
    fn a_wrapped_line_joins_up_when_the_screen_widens() {
        let mut p = vt100::Parser::new(4, 10, 100);
        p.process(b"0123456789abcde\r\n$ ");
        assert_eq!(everything(&mut p), vec!["0123456789", "abcde", "$ "]);
        p.screen_mut().set_size_reflowed(4, 20, false);
        assert_eq!(everything(&mut p), vec!["0123456789abcde", "$ "]);
        assert_eq!(p.screen().cursor_position(), (1, 2));
        // And it wraps again when it narrows, with nothing cut.
        p.screen_mut().set_size_reflowed(4, 6, false);
        assert_eq!(everything(&mut p), vec!["012345", "6789ab", "cde", "$ "]);
        assert_eq!(p.screen().cursor_position(), (3, 2));
        p.screen_mut().set_size_reflowed(4, 10, false);
        assert_eq!(everything(&mut p), vec!["0123456789", "abcde", "$ "]);
        // What is typed after the resize goes where the cursor is.
        p.process(b"ls");
        assert_eq!(everything(&mut p).last().map(String::as_str), Some("$ ls"));
    }

    #[test]
    fn the_line_being_typed_keeps_its_rows_for_the_shell() {
        // Output above reflows; the prompt's line, wrapped over two rows,
        // keeps them, cut to the new width, for the shell to draw again
        // from its first row.
        let mut p = vt100::Parser::new(5, 10, 100);
        p.process(b"0123456789abc\r\n$ echo 1234567");
        assert_eq!(everything(&mut p), vec!["0123456789", "abc", "$ echo 123", "4567"]);
        p.screen_mut().set_size_reflowed(5, 6, true);
        assert_eq!(everything(&mut p), vec!["012345", "6789ab", "c", "$ echo", "4567"]);
        assert_eq!(p.screen().cursor_position(), (4, 4));
    }

    #[test]
    fn the_prompts_marks_keep_their_rows() {
        let mut p = vt100::Parser::new(3, 10, 100);
        p.process(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n");
        assert_eq!(p.screen().typing_start(), Some((0, 2)));
        // A command begun lets them go.
        p.process(b"\x1b]133;C\x07a\r\nb\r\nc\r\n");
        assert_eq!(p.screen().typing_start(), None);
        // Marked again, and the screen scrolls under it.
        p.process(b"\x1b]133;A\x07$ \x1b]133;B\x07one\r\ntwo");
        assert_eq!(p.screen().typing_start(), Some((1, 2)));
        p.process(b"\r\nthree");
        assert_eq!(p.screen().typing_start(), Some((0, 2)));
        p.process(b"\r\nfour");
        assert_eq!(p.screen().typing_start(), Some((-1, 2)));
    }

    #[test]
    fn what_is_typed_keeps_its_rows_from_the_prompts_mark() {
        // Two paragraphs typed at a marked prompt keep their rows; the
        // output above reflows.
        let mut p = vt100::Parser::new(6, 10, 100);
        p.process(b"0123456789abc\r\n\x1b]133;A\x07$ \x1b]133;B\x07first\r\nsecond");
        p.screen_mut().set_size_reflowed(6, 20, true);
        assert_eq!(everything(&mut p), vec!["0123456789abc", "$ first", "second"]);
        assert_eq!(p.screen().typing_start(), Some((1, 2)));
        assert_eq!(p.screen().cursor_position(), (2, 6));
    }

    #[test]
    fn a_shorter_screen_keeps_its_foot() {
        let mut p = vt100::Parser::new(4, 10, 100);
        p.process(b"one\r\ntwo\r\nthree\r\n$ ");
        p.screen_mut().set_size_reflowed(2, 10, false);
        let rows: Vec<String> = p.screen().rows(0, 10).collect();
        assert_eq!(rows, vec!["three", "$ "]);
        assert_eq!(p.screen().cursor_position(), (1, 2));
        assert_eq!(everything(&mut p), vec!["one", "two", "three", "$ "]);
    }

    #[test]
    fn a_wide_letter_is_not_split_by_a_reflow() {
        // Written wide, then narrowed so the wide letter meets the edge:
        // it goes to the next row whole, and comes back up whole.
        let mut p = vt100::Parser::new(4, 10, 100);
        p.process("abcde\u{4e2d}x".as_bytes());
        p.screen_mut().set_size_reflowed(4, 6, false);
        assert_eq!(everything(&mut p), vec!["abcde", "\u{4e2d}x"]);
        p.screen_mut().set_size_reflowed(4, 10, false);
        assert_eq!(everything(&mut p), vec!["abcde\u{4e2d}x"]);
    }

    #[test]
    fn a_full_screen_program_is_not_reflowed() {
        let mut p = vt100::Parser::new(4, 10, 100);
        p.process(b"\x1b[?1049h0123456789abc");
        p.screen_mut().set_size_reflowed(4, 20, false);
        let rows: Vec<String> = p.screen().rows(0, 20).collect();
        assert_eq!(&rows[..2], &["0123456789".to_string(), "abc".to_string()]);
    }

    #[test]
    fn a_row_carries_the_screen_models_own_cells() {
        // 🚀 is two columns to the model, and a letter with its accent
        // mark is one cell: a table of our own had 🚀 as one.
        let rows = rows_after("\u{1f680} e\u{301}x$".as_bytes(), 2, 20);
        let cells: Vec<(String, u8)> = rows[0].iter().flat_map(|s| s.each_cell()).map(|(c, w)| (c.to_string(), w)).collect();
        assert_eq!(cells, vec![("\u{1f680}".into(), 2), (" ".into(), 1), ("e\u{301}".into(), 1), ("x".into(), 1), ("$".into(), 1)]);
        let p = {
            let mut p = vt100::Parser::new(2, 20, 0);
            p.process("\u{1f680} e\u{301}x$".as_bytes());
            p
        };
        assert_eq!(p.screen().cursor_position(), (0, 6));
    }

    /// A picture of several characters is two columns, as the programs
    /// that draw a screen count it; letters joined are not.
    #[test]
    fn a_picture_joined_of_several_is_two_columns() {
        for (picture, wide) in [("👩\u{200d}💻", 2), ("👨\u{200d}👩\u{200d}👧\u{200d}👦", 2), ("👍🏽", 2), ("🏃\u{200d}♂\u{fe0f}", 2), ("👩💻", 4), ("a\u{200d}b", 2), ("中\u{200d}", 2)] {
            let mut p = vt100::Parser::new(2, 20, 0);
            p.process(format!("{picture}|").as_bytes());
            assert_eq!(p.screen().cursor_position(), (0, wide + 1), "{picture:?}");
            assert_eq!(p.screen().cell(0, wide).unwrap().contents(), "|");
        }
        // One whose joiner was the last thing before the cursor went is not.
        let mut p = vt100::Parser::new(2, 20, 0);
        p.process("👩\u{200d}\x1b[2;1H💻".as_bytes());
        assert_eq!(p.screen().cursor_position(), (1, 2));
    }

    #[test]
    fn a_wide_character_cut_by_a_narrower_screen_is_no_crash() {
        // A CJK character in the last two columns, the screen made a
        // column narrower, then a letter written in that column: vt100
        // 0.16.2 as published panicked here (`vendor/vt100/UPSTREAM.md`).
        let mut p = vt100::Parser::new(10, 20, 1000);
        p.process("\x1b[1;19H日".as_bytes());
        p.screen_mut().set_size(10, 19);
        p.process(b"\x1b[1;19Hx");
        assert_eq!(p.screen().cell(0, 18).map(|c| c.contents()), Some("x"));
        // Its alternate screen too.
        let mut p = vt100::Parser::new(10, 20, 1000);
        p.process("\x1b[?1049h\x1b[1;19H中".as_bytes());
        p.screen_mut().set_size(10, 19);
        p.process(b"\x1b[1;19Hy");
    }

    #[test]
    fn the_agents_shorter_screen_keeps_its_foot() {
        // Claude Code's prompt between its rules and a line under them, at
        // the foot of ten rows, the cursor on the prompt's line: made
        // three rows shorter (the CLI layout's panel), the rows go from
        // the top, as a terminal window's do, and the prompt stays whole.
        let mut p = vt100::Parser::new(10, 20, 100);
        let rows: String = (0..6).map(|n| format!("said {n}\r\n")).collect();
        p.process(format!("{rows}───────────\r\n❯ hi\r\n───────────\r\nContext 0%\x1b[8;5H").as_bytes());
        p.screen_mut().set_size(7, 20);
        let screen = p.screen().contents();
        assert_eq!(screen.lines().last(), Some("Context 0%"), "{screen}");
        assert_eq!(screen.lines().next(), Some("said 3"));
        assert_eq!(p.screen().cursor_position(), (4, 4));
        // What left the top is in the scrollback.
        p.screen_mut().set_scrollback(3);
        assert_eq!(p.screen().contents().lines().next(), Some("said 0"));
        // Empty rows at the foot go first.
        let mut p = vt100::Parser::new(10, 20, 100);
        p.process(b"one\r\ntwo\r\nthree");
        p.screen_mut().set_size(4, 20);
        assert_eq!(p.screen().contents().lines().next(), Some("one"));
        assert_eq!(p.screen().cursor_position(), (2, 5));
    }

    #[test]
    fn lines_reach_back_past_the_screen() {
        let mut parser = vt100::Parser::new(4, 20, 100);
        let text: String = (0..10).map(|n| format!("line {n}\r\n")).collect();
        parser.process(text.as_bytes());
        let words = |(first, got): (i64, Vec<(Vec<Span>, bool)>)| (first, got.iter().map(|(r, _)| plain(&[r.clone()])).collect::<Vec<_>>());
        // Ten lines and the empty one under them: four show, seven are kept.
        assert_eq!(words(lines_of(&mut parser, -2, 1)), (-2, vec!["line 5".into(), "line 6".into(), "line 7".into(), "line 8".into()]));
        assert_eq!(words(lines_of(&mut parser, -100, -6)).0, -7);
        assert_eq!(words(lines_of(&mut parser, -100, -6)).1, vec!["line 0", "line 1"]);
        assert_eq!(words(lines_of(&mut parser, 3, 9)), (3, vec![String::new()]));
        assert_eq!(parser.screen().scrollback(), 0);
    }
}
