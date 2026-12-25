//! Emaki beside another app: the conversation as a part of a window of one
//! of the studio's other apps (Onyx is the first), drawn by this Emaki
//! whatever that app's age. The protocol, the host's half and the traps
//! are in `docs/beside.md`.
//!
//! The host starts the app with `--beside <socket>` and listens there.
//! What is drawn is the same `Workbench`, with nothing round its card
//! (`on()`) and nothing in it but the host's folder (`folder()`). It has
//! no window on the screen: its frames go into graphics memory the host
//! draws as a part of its own window (`pane.rs`), and the host says what
//! the pointer and the keyboard do there.

#[cfg(target_os = "macos")]
mod pane;
#[cfg(target_os = "macos")]
mod platform;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use futures::StreamExt as _;
use gpui::*;
use serde::{Deserialize, Serialize};

/// What the host's first line says of itself.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Hello {
    /// The host's short name, `onyx`: what the panel remembers (its tabs)
    /// is kept apart by it.
    pub app: String,
    /// The folder the panel is for. Its sessions are all it has.
    pub folder: Option<PathBuf>,
    /// `light` or `dark`.
    pub look: Option<String>,
    /// The kinds of file the host opens itself, by extension: a link to
    /// one in its folder is handed over.
    pub opens: Vec<String>,
}

/// How large the host's place for the panel is, in points, and how many
/// pixels a point has there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Room {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

/// What the pointer did: `move`, `down`, `up`, or `out` as it leaves.
/// Places are in points from the panel's top left, and may be outside it
/// while a button pressed in it is held.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Mouse {
    pub does: String,
    pub x: f32,
    pub y: f32,
    /// The button pressed or let go, or the one held as it moves: `left`,
    /// `right`, `middle`.
    pub button: Option<String>,
    pub clicks: usize,
    pub mods: String,
}

/// The wheel or two fingers: by `lines`, or by points. `phase` is
/// `began`, `moved` or `ended`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub lines: bool,
    pub phase: String,
    pub mods: String,
}

/// A key that is no word of an input method's, `cmd-shift-t`, and the
/// character it types where it types one.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Key {
    pub key: String,
    pub types: Option<String>,
    pub held: bool,
}

/// Words an input method is composing, and what of them it has chosen,
/// counted in UTF-16.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub text: String,
    pub from: Option<usize>,
    pub to: Option<usize>,
}

/// Files held over the panel (`over`), let go in it (`drop`) or taken
/// away again (`out`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Files {
    pub does: String,
    pub x: f32,
    pub y: f32,
    pub paths: Vec<PathBuf>,
}

/// A line from the host. Any of these may be there, and what this Emaki
/// does not know is passed over: an older host and a newer one are both
/// understood.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Word {
    pub hello: Option<Hello>,
    pub room: Option<Room>,
    /// Whether the panel is to be seen: nothing is drawn while it is not.
    pub show: Option<bool>,
    /// Whether the keyboard is in the panel.
    pub focus: Option<bool>,
    pub folder: Option<PathBuf>,
    pub look: Option<String>,
    pub mouse: Option<Mouse>,
    pub wheel: Option<Wheel>,
    pub key: Option<Key>,
    pub key_up: Option<Key>,
    /// The modifiers held, as they change.
    pub mods: Option<String>,
    /// Words typed through an input method, dictated or pasted by it.
    pub text: Option<String>,
    pub mark: Option<Mark>,
    pub unmark: bool,
    pub files: Option<Files>,
    /// The files chosen, after `choose`.
    pub chosen: Option<Vec<PathBuf>>,
}

/// A line to the host, one thing said in each.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Say {
    /// The panel has been drawn: this Emaki's version and the protocol's.
    Ready { version: String, speaks: u32 },
    /// A frame: the surface it is in, by its number, and how many pixels
    /// a point has in it.
    Frame { surface: u32, scale: f32 },
    /// The pointer's shape, by CSS's name for it.
    Cursor(&'static str),
    /// Whether what has the keyboard takes words, and where its caret is.
    #[cfg(target_os = "macos")]
    Caret(pane::Caret),
    /// The panel asks for the keyboard.
    Focus(bool),
    /// The host is to put up the system's panel for choosing `files`, and
    /// answers with `chosen`.
    Choose(&'static str),
    /// Nothing is left in it to close.
    Away(bool),
    /// A file of the host's folder was followed.
    Open(PathBuf),
}

/// The protocol's number, which the bundle's `EmakiBeside` says too, so a
/// host knows before it starts one.
pub const SPEAKS: u32 = 1;

struct Host {
    hello: Hello,
    to: Mutex<Box<dyn Write + Send>>,
}

static HOST: OnceLock<Host> = OnceLock::new();

/// Whether this Emaki is a panel beside another app.
pub fn on() -> bool {
    HOST.get().is_some()
}

/// The host's short name, when there is one.
pub fn app() -> Option<&'static str> {
    HOST.get().map(|h| h.hello.app.as_str())
}

pub fn say(what: Say) {
    let Some(host) = HOST.get() else { return };
    let Ok(mut line) = serde_json::to_string(&what) else { return };
    line.push('\n');
    if let Ok(mut to) = host.to.lock() {
        let _ = to.write_all(line.as_bytes()).and_then(|_| to.flush());
    }
}

/// The words from the host, as they come; it ends when the host does.
pub type Words = UnboundedReceiver<Word>;

/// Join the host named on the command line, before the app starts. None
/// when there is none, which is Emaki as itself; an error when the host
/// named is not there, and the app has nothing to be.
pub fn join() -> Result<Option<Words>, String> {
    let mut args = std::env::args_os().skip(1);
    let Some(at) = args.find(|a| a == "--beside").and_then(|_| args.next()) else { return Ok(None) };
    let (from, to) = connect(Path::new(&at))?;
    let mut lines = BufReader::new(from).lines().map_while(Result::ok).filter_map(|l| read(&l));
    let hello = lines.next().and_then(|w| w.hello).ok_or("the host said nothing of itself")?;
    let hello = Hello { app: name_of(&hello.app), ..hello };
    let _ = HOST.set(Host { hello, to: Mutex::new(to) });
    let (tx, rx): (UnboundedSender<Word>, _) = unbounded();
    std::thread::spawn(move || {
        for word in lines {
            if tx.unbounded_send(word).is_err() {
                break;
            }
        }
    });
    Ok(Some(rx))
}

type Ends = (Box<dyn std::io::Read + Send>, Box<dyn Write + Send>);

#[cfg(unix)]
fn connect(at: &Path) -> Result<Ends, String> {
    let there = std::os::unix::net::UnixStream::connect(at).map_err(|e| e.to_string())?;
    let back = there.try_clone().map_err(|e| e.to_string())?;
    Ok((Box::new(there), Box::new(back)))
}
// Only a Mac has the panel so far (`sys::beside`).
#[cfg(not(unix))]
fn connect(_: &Path) -> Result<Ends, String> {
    Err("no panel beside another app on this system".into())
}

/// A line of the host's; one that is no word of ours is passed over.
fn read(line: &str) -> Option<Word> {
    serde_json::from_str(line).ok()
}

/// The host's name as a file can be called by it.
fn name_of(app: &str) -> String {
    let name: String = app.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect::<String>().to_lowercase();
    if name.is_empty() { "host".into() } else { name }
}

/// The folder and look the host began with.
pub fn hello() -> Option<&'static Hello> {
    HOST.get().map(|h| &h.hello)
}

/// The look the host last asked for, which stands over the settings'.
static LOOK: Mutex<Option<String>> = Mutex::new(None);

pub fn look() -> Option<String> {
    LOOK.lock().ok().and_then(|l| l.clone()).or_else(|| hello()?.look.clone())
}

static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The folder the panel is for now: none for Emaki as itself, which is
/// for every one.
pub fn folder() -> Option<PathBuf> {
    on().then(|| FOLDER.lock().ok().and_then(|f| f.clone()).or_else(|| hello()?.folder.clone())).flatten()
}

pub fn set_folder(folder: PathBuf) {
    if let Ok(mut f) = FOLDER.lock() {
        *f = Some(folder);
    }
}

/// The app a panel is: the Mac's, with the panel's window in place of one
/// on the screen.
#[cfg(target_os = "macos")]
pub fn application() -> Application {
    Application::with_platform(platform::Beside::new(gpui_platform::current_platform(false)))
}
#[cfg(not(target_os = "macos"))]
pub fn application() -> Application {
    gpui_platform::application()
}

/// Whether `path` is the host's to show, and then it is told.
pub fn open(path: &Path) -> bool {
    let Some(hello) = hello() else { return false };
    let its = takes(path, folder().as_deref(), &hello.opens);
    if its {
        say(Say::Open(path.to_path_buf()));
    }
    its
}

fn takes(path: &Path, folder: Option<&Path>, opens: &[String]) -> bool {
    folder.is_some_and(|f| path.starts_with(f)) && path.extension().is_some_and(|e| opens.iter().any(|o| e.eq_ignore_ascii_case(o.as_str())))
}

/// Follow the host from here on: its words done as they come, and the app
/// over when it goes.
pub fn follow(mut words: Words, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(first) = words.next().await {
            let mut waiting = vec![first];
            while let Ok(word) = words.try_recv() {
                waiting.push(word);
            }
            // A pointer that has moved on since, and a size that is no
            // more, are passed over: they come faster than frames.
            let late: Vec<bool> = (0..waiting.len()).map(|i| waiting.get(i + 1).is_some_and(|next| overtaken(&waiting[i], next))).collect();
            for (word, late) in waiting.into_iter().zip(late) {
                if !late {
                    heard(word, cx);
                }
            }
        }
        // The host has gone.
        cx.update(|cx| {
            let Some((workbench, _)) = main(cx) else { return cx.quit() };
            workbench.update(cx, |w, cx| w.beside_over(cx));
        });
    })
    .detach();
}

/// Whether `next` says again all that `word` did: both are moves of the
/// pointer, or both are sizes.
fn overtaken(word: &Word, next: &Word) -> bool {
    let moves = |w: &Word| w.mouse.as_ref().is_some_and(|m| m.does == "move");
    (moves(word) && moves(next)) || (word.room.is_some() && next.room.is_some())
}

fn main(cx: &App) -> Option<(Entity<crate::Workbench>, AnyWindowHandle)> {
    let main = cx.try_global::<crate::MainWorkbench>()?;
    Some((main.0.upgrade()?, main.1))
}

/// A word of the host's done: what is the page's inside an update, and
/// what is the window's between them, since gpui asks for one in turn.
#[cfg(target_os = "macos")]
fn heard(word: Word, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let Some((workbench, window)) = main(cx) else { return };
        if let Some(look) = &word.look {
            if let Ok(mut l) = LOOK.lock() {
                *l = Some(look.clone());
            }
            let _ = window.update(cx, |_, window, cx| crate::look::apply(look, Some(window), cx));
        }
        if let Some(folder) = word.folder {
            workbench.update(cx, |w, cx| w.beside_folder(folder, cx));
        }
        if let Some(paths) = word.chosen {
            workbench.update(cx, |w, cx| w.attach_paths(&paths, cx));
        }
    });
    if let Some(look) = word.look {
        pane::appearance(look == "dark");
    }
    if let Some(r) = word.room.filter(|r| r.w >= 1. && r.h >= 1.) {
        pane::resize(size(px(r.w), px(r.h)), if r.scale > 0. { r.scale } else { 2. });
    }
    if let Some(on) = word.show {
        pane::shown(on);
    }
    if let Some(on) = word.focus {
        pane::focus(on);
        if on {
            cx.update(|cx| {
                if let Some((workbench, window)) = main(cx) {
                    let _ = window.update(cx, |_, window, cx| workbench.update(cx, |w, cx| w.beside_focused(window, cx)));
                }
            });
        }
    }
    if let Some(m) = word.mods {
        pane::input(PlatformInput::ModifiersChanged(ModifiersChangedEvent { modifiers: modifiers(&m), capslock: Capslock::default() }));
    }
    if let Some(event) = word.mouse.and_then(mouse) {
        pane::input(event);
    }
    if let Some(w) = word.wheel {
        pane::input(wheel(w));
    }
    if let Some(f) = word.files {
        files(f).into_iter().for_each(|e| {
            pane::input(PlatformInput::FileDrop(e));
        });
    }
    if let Some(k) = word.key {
        if let Some(stroke) = keystroke(&k) {
            pane::key(stroke, k.held);
        }
    }
    if let Some(keystroke) = word.key_up.and_then(|k| keystroke(&k)) {
        pane::input(PlatformInput::KeyUp(KeyUpEvent { keystroke }));
    }
    if let Some(m) = word.mark {
        pane::mark(&m.text, m.from.zip(m.to).map(|(a, b)| a..b.max(a)));
    }
    if let Some(words) = word.text {
        pane::text(&words);
    }
    if word.unmark {
        pane::unmark();
    }
}
#[cfg(not(target_os = "macos"))]
fn heard(_: Word, _: &mut AsyncApp) {}

fn modifiers(held: &str) -> Modifiers {
    let has = |m: &str| held.split('-').any(|h| h == m);
    Modifiers { control: has("ctrl"), alt: has("alt"), shift: has("shift"), platform: has("cmd"), function: has("fn") }
}

fn keystroke(k: &Key) -> Option<Keystroke> {
    let mut stroke = Keystroke::parse(&k.key).ok()?;
    stroke.key_char = k.types.clone();
    Some(stroke)
}

fn mouse(m: Mouse) -> Option<PlatformInput> {
    let position = point(px(m.x), px(m.y));
    let modifiers = modifiers(&m.mods);
    let button = match m.button.as_deref() {
        Some("left") => Some(MouseButton::Left),
        Some("right") => Some(MouseButton::Right),
        Some("middle") => Some(MouseButton::Middle),
        _ => None,
    };
    let click_count = m.clicks.max(1);
    Some(match m.does.as_str() {
        "move" => PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: button, modifiers }),
        "down" => PlatformInput::MouseDown(MouseDownEvent { button: button?, position, modifiers, click_count, first_mouse: false }),
        "up" => PlatformInput::MouseUp(MouseUpEvent { button: button?, position, modifiers, click_count }),
        "out" => PlatformInput::MouseExited(MouseExitEvent { position, pressed_button: button, modifiers }),
        _ => return None,
    })
}

fn wheel(w: Wheel) -> PlatformInput {
    let delta = if w.lines { ScrollDelta::Lines(point(w.dx, w.dy)) } else { ScrollDelta::Pixels(point(px(w.dx), px(w.dy))) };
    let touch_phase = match w.phase.as_str() {
        "began" => TouchPhase::Started,
        "ended" => TouchPhase::Ended,
        _ => TouchPhase::Moved,
    };
    PlatformInput::Scroll(ScrollEvent { position: point(px(w.x), px(w.y)), delta, modifiers: modifiers(&w.mods), touch_phase, ..Default::default() })
}

fn files(f: Files) -> Vec<FileDropEvent> {
    let position = point(px(f.x), px(f.y));
    match f.does.as_str() {
        "over" => vec![FileDropEvent::Entered { position, paths: ExternalPaths(f.paths.into()) }, FileDropEvent::Pending { position }],
        "drop" => vec![FileDropEvent::Entered { position, paths: ExternalPaths(f.paths.into()) }, FileDropEvent::Submit { position }],
        _ => vec![FileDropEvent::Exited],
    }
}

#[cfg(test)]
mod tests {
    use super::{keystroke, modifiers, mouse, name_of, overtaken, read, takes, Key, Room, Say};
    use gpui::{Modifiers, MouseButton, PlatformInput};
    use std::path::Path;

    #[test]
    fn a_host_newer_or_older_is_understood() {
        let w = read(r#"{"room":{"w":480,"h":700.5,"scale":2,"tilt":3},"sparkle":true}"#).unwrap();
        assert_eq!(w.room, Some(Room { w: 480., h: 700.5, scale: 2. }));
        assert!(w.show.is_none() && !w.unmark);
        assert!(read("not a word").is_none());
        let h = read(r#"{"hello":{"app":"Onyx"}}"#).unwrap().hello.unwrap();
        assert_eq!((h.app.as_str(), h.folder, h.opens.len()), ("Onyx", None, 0));
    }

    #[test]
    fn what_is_said_is_a_line_each() {
        let line = |s: Say| serde_json::to_string(&s).unwrap();
        assert_eq!(line(Say::Away(true)), r#"{"away":true}"#);
        assert_eq!(line(Say::Cursor("text")), r#"{"cursor":"text"}"#);
        assert_eq!(line(Say::Frame { surface: 7, scale: 2. }), r#"{"frame":{"surface":7,"scale":2.0}}"#);
        assert_eq!(line(Say::Ready { version: "1".into(), speaks: 1 }), r#"{"ready":{"version":"1","speaks":1}}"#);
    }

    #[test]
    fn the_pointer_and_the_keys_are_gpuis() {
        let w = read(r#"{"mouse":{"does":"down","x":3,"y":4,"button":"right","clicks":2,"mods":"cmd-shift"}}"#).unwrap();
        let Some(PlatformInput::MouseDown(e)) = mouse(w.mouse.unwrap()) else { panic!("a press") };
        assert_eq!((e.button, e.click_count, e.modifiers), (MouseButton::Right, 2, Modifiers { platform: true, shift: true, ..Default::default() }));
        assert_eq!(modifiers(""), Modifiers::default());
        let k = keystroke(&Key { key: "a".into(), types: Some("å".into()), held: false }).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_deref()), ("a", Some("å")));
    }

    #[test]
    fn a_move_overtaken_is_passed_over_and_a_press_is_not() {
        let word = |l: &str| read(l).unwrap();
        let (moved, down) = (word(r#"{"mouse":{"does":"move"}}"#), word(r#"{"mouse":{"does":"down","button":"left"}}"#));
        assert!(overtaken(&moved, &moved));
        assert!(!overtaken(&moved, &down) && !overtaken(&down, &moved));
    }

    #[test]
    fn only_the_hosts_own_files_are_its_to_open() {
        let opens = vec!["md".to_string()];
        let vault = Some(Path::new("/v/Garden"));
        assert!(takes(Path::new("/v/Garden/a/Note.MD"), vault, &opens));
        assert!(!takes(Path::new("/v/Garden/a.rs"), vault, &opens));
        assert!(!takes(Path::new("/v/Other/Note.md"), vault, &opens));
        assert!(!takes(Path::new("/v/Garden/Note.md"), None, &opens));
    }

    #[test]
    fn a_hosts_name_is_a_files() {
        assert_eq!(name_of("Onyx"), "onyx");
        assert_eq!(name_of("../x y"), "xy");
        assert_eq!(name_of(""), "host");
    }
}
