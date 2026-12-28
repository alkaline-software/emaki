//! The few things the window asks the operating system for: open a file
//! with whatever the system keeps for it, show it in the file manager, and
//! the person's name for the sidebar footer. Everything here has a Windows
//! and a Linux answer, so nothing above it needs to know which it is on.

use std::path::Path;

use crate::i18n::{phrase, t, tf};

// Every function here that takes a session's pid answers for a hidden
// terminal of our own (`emaki_core::pty`), whose screen is in memory and
// whose keyboard is a write, on every platform. A session in a terminal
// app of the person's is not read, typed into or brought forward: no
// terminal app is asked anything, by its command line or by script, and
// none is ever started. The answer for such a session is `None` or the
// reason, and the thing is done in that terminal by the person.

/// Whether the session's process is on a hidden terminal of ours.
/// Returns the name shown for where it runs.
pub fn focus_terminal(pid: i32) -> Result<String, String> {
    if emaki_core::pty::for_pid(pid).is_some() {
        return Ok("Emaki".into());
    }
    Err(t("this session runs in a terminal of yours, which Emaki does not reach into").into())
}

/// What the session's hidden terminal is showing.
pub fn terminal_text(pid: i32) -> Option<String> {
    emaki_core::pty::for_pid(pid).map(|pty| pty.text())
}

/// The same screen with its colors.
pub fn terminal_styled(pid: i32) -> Option<String> {
    emaki_core::pty::for_pid(pid).map(|pty| pty.styled())
}

/// Type `text` into the session's hidden terminal and send it: the
/// slash command Claude Code only takes at its own prompt.
pub fn type_in_terminal(pid: i32, text: &str) -> Result<String, String> {
    if let Some(pty) = emaki_core::pty::for_pid(pid) {
        pty.write(format!("{text}\r").as_bytes());
        return Ok("Emaki".into());
    }
    Err(tf("this session runs in a terminal of yours: type {text} there", &[("text", &text)]))
}

/// A key Claude Code's terminal takes that is not text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKey {
    /// Stops the running turn.
    Escape,
    /// Steps to the next permission mode.
    ShiftTab,
}

impl TerminalKey {
    /// The key as a terminal sends it.
    fn bytes(self) -> &'static [u8] {
        match self {
            TerminalKey::Escape => b"\x1b",
            // Back-tab: ESC [ Z.
            TerminalKey::ShiftTab => b"\x1b[Z",
        }
    }

    fn name(self) -> &'static str {
        match self {
            TerminalKey::Escape => "Escape",
            TerminalKey::ShiftTab => "\u{21e7}Tab",
        }
    }
}

/// Press `key` in the session's hidden terminal.
pub fn key_in_terminal(pid: i32, key: TerminalKey) -> Result<String, String> {
    if let Some(pty) = emaki_core::pty::for_pid(pid) {
        pty.write(key.bytes());
        return Ok("Emaki".into());
    }
    Err(tf("this session runs in a terminal of yours: press {key} there", &[("key", &key.name())]))
}

/// Send `text` to the session's hidden terminal as keys, with nothing
/// added: a digit that picks a choice in a dialog, Tab, Return, or words
/// for its text field.
pub fn text_in_terminal(pid: i32, text: &str) -> Result<(), String> {
    if let Some(pty) = emaki_core::pty::for_pid(pid) {
        pty.write(text.as_bytes());
        return Ok(());
    }
    Err(t("this session runs in a terminal of yours: answer it there").into())
}

/// What the system would not take, on its way to the window (`Refused`).
static REFUSED: std::sync::OnceLock<Box<dyn Fn(Refused) + Send + Sync>> = std::sync::OnceLock::new();

/// Something handed to the system that went nowhere: said in the window, since
/// the system says it to nobody.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// No app takes an address, or a file, named here.
    NoApp(String),
    /// There is nothing at this path.
    Gone(String),
}

/// Hears of each (`Workbench::say_refused`), once as the app begins.
pub fn on_refused(tell: impl Fn(Refused) + Send + Sync + 'static) {
    let _ = REFUSED.set(Box::new(tell));
}

fn refuse(what: Refused) {
    if let Some(tell) = REFUSED.get() {
        tell(what);
    }
}

/// An address no app takes.
pub fn unopened(address: &str) {
    refuse(Refused::NoApp(address.to_string()));
}

/// An address handed to the app that takes it.
pub fn open_url(address: &str, cx: &gpui::App) {
    if file_view::sys::opens(address) {
        cx.open_url(address);
    } else {
        unopened(address);
    }
}

/// Open `path` with the application the system associates with it. The
/// system's own way is waited for, on a thread of its own.
pub fn open_path(path: &Path) {
    if !path.exists() {
        return refuse(Refused::Gone(path.display().to_string()));
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
    if !path.is_dir() && !file_view::sys::opens(&path.to_string_lossy()) {
        return refuse(Refused::NoApp(name));
    }
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        if opener::open(path).is_err() {
            refuse(Refused::NoApp(name));
        }
    });
}

/// The menu of that name is the system's Window menu, which lists the open
/// windows in it.
#[cfg(target_os = "macos")]
pub fn name_window_menu(name: &str) {
    if let Some((app, menu)) = menu_named(name) {
        app.setWindowsMenu(Some(&menu));
    }
}
#[cfg(not(target_os = "macos"))]
pub fn name_window_menu(_: &str) {}

/// The menu of that name is the system's Help menu, which has a search of every
/// menu at its head.
#[cfg(target_os = "macos")]
pub fn name_help_menu(name: &str) {
    if let Some((app, menu)) = menu_named(name) {
        app.setHelpMenu(Some(&menu));
    }
}
#[cfg(not(target_os = "macos"))]
pub fn name_help_menu(_: &str) {}

#[cfg(target_os = "macos")]
fn menu_named(name: &str) -> Option<(objc2::rc::Retained<objc2_app_kit::NSApplication>, objc2::rc::Retained<objc2_app_kit::NSMenu>)> {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new()?);
    let menu = app.mainMenu()?.itemWithTitle(&objc2_foundation::NSString::from_str(name))?.submenu()?;
    Some((app, menu))
}

/// The number on the Dock icon, and none at nothing.
#[cfg(target_os = "macos")]
pub fn set_dock_count(count: usize) {
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let label = (count > 0).then(|| objc2_foundation::NSString::from_str(&count.to_string()));
    objc2_app_kit::NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
}
#[cfg(not(target_os = "macos"))]
pub fn set_dock_count(_: usize) {}

/// What stands on it now, for a script.
#[cfg(target_os = "macos")]
pub fn dock_label() -> Option<String> {
    objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new()?).dockTile().badgeLabel().map(|l| l.to_string())
}
#[cfg(not(target_os = "macos"))]
pub fn dock_label() -> Option<String> {
    None
}

/// The system's leave to show notifications: asked for where nobody has said
/// (`ask`, at a press of the person's), or only looked at. The answer comes on
/// a thread of the system's. A copy a script drives, and one that is no bundle,
/// which the system would end for asking, are given none and ask nothing.
#[cfg(target_os = "macos")]
pub fn may_notify(ask: bool, then: impl Fn(bool) + Send + Sync + 'static) {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_user_notifications::{UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings, UNUserNotificationCenter};
    if scripted() || NSBundle::mainBundle().bundleIdentifier().is_none() {
        return then(false);
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    if ask {
        // The number on the Dock icon goes by the same leave once it is given.
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
        center.requestAuthorizationWithOptions_completionHandler(options, &RcBlock::new(move |granted: Bool, _: *mut NSError| then(granted.as_bool())));
    } else {
        center.getNotificationSettingsWithCompletionHandler(&RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            then(status == UNAuthorizationStatus::Authorized || status == UNAuthorizationStatus::Provisional);
        }));
    }
}
#[cfg(not(target_os = "macos"))]
pub fn may_notify(_ask: bool, then: impl Fn(bool) + Send + Sync + 'static) {
    then(true);
}

/// Where the system's settings have this app's notifications.
#[cfg(target_os = "macos")]
pub fn notifications_pane() -> String {
    let own = objc2_foundation::NSBundle::mainBundle().bundleIdentifier().map(|id| id.to_string()).unwrap_or_default();
    format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={own}")
}
/// Never refused there (`may_notify`), so never asked for.
#[cfg(not(target_os = "macos"))]
pub fn notifications_pane() -> String {
    String::new()
}

/// Whether Emaki is the app in front, a window of its open or not.
#[cfg(target_os = "macos")]
pub fn in_front(cx: &gpui::App) -> bool {
    match objc2::MainThreadMarker::new() {
        Some(mtm) => objc2_app_kit::NSApplication::sharedApplication(mtm).isActive(),
        None => cx.active_window().is_some(),
    }
}
#[cfg(not(target_os = "macos"))]
pub fn in_front(cx: &gpui::App) -> bool {
    cx.active_window().is_some()
}

/// Whether a script drives this copy (`docs/probing.md`).
pub fn scripted() -> bool {
    std::env::var_os("EMAKI_GO").is_some() || std::env::var_os("EMAKI_LIVE").is_some()
}

/// Show `path` selected in the file manager. macOS and Windows can select a
/// file; on Linux the folder opens, which is as close as xdg gets without a
/// D-Bus dependency.
pub fn reveal_path(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = emaki_core::process::command("open").arg("-R").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = emaki_core::process::command("explorer").arg(format!("/select,{}", path.display())).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(parent) = path.parent() {
            let _ = opener::open(parent);
        }
    }
}

/// What the reveal action is called where we are. These names are drawn
/// through `t` where they are shown.
pub const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    phrase("Reveal in Finder")
} else if cfg!(target_os = "windows") {
    phrase("Show in Explorer")
} else {
    phrase("Show in folder")
};

/// The same two things on a session's menu, where each has to say what
/// it shows: the folder the session ran in, and its transcript.
pub const OPEN_SESSION_FOLDER_LABEL: &str = if cfg!(target_os = "macos") {
    phrase("Open Folder in Finder")
} else if cfg!(target_os = "windows") {
    phrase("Open Folder in Explorer")
} else {
    phrase("Open Folder")
};
pub const REVEAL_SESSION_LABEL: &str = if cfg!(target_os = "macos") {
    phrase("Reveal Transcript in Finder")
} else if cfg!(target_os = "windows") {
    phrase("Show Transcript in Explorer")
} else {
    phrase("Show Transcript in Folder")
};

/// What moving a file to the trash is called where we are.
pub const TRASH_LABEL: &str = if cfg!(target_os = "windows") { phrase("Move to Recycle Bin") } else { phrase("Move to Trash") };

/// Put a file on the clipboard as a file, so the file manager and any
/// other app can paste it. False where that is not done (off a Mac, for
/// now), and the caller keeps the path itself.
#[cfg(target_os = "macos")]
pub fn copy_file(path: &Path) -> bool {
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let object: objc2::rc::Retained<ProtocolObject<dyn NSPasteboardWriting>> = ProtocolObject::from_retained(url);
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.writeObjects(&NSArray::from_retained_slice(&[object]))
}

#[cfg(not(target_os = "macos"))]
pub fn copy_file(_: &Path) -> bool {
    false
}

/// Move `path` to the system's trash, where it can be put back from. On
/// macOS through the file manager's own call: the crate's default asks
/// Finder by AppleScript, which needs the person's leave to automate it.
pub fn trash_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos as _};
        let mut ctx = trash::TrashContext::default();
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx.delete(path).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        trash::delete(path).map_err(|e| e.to_string())
    }
}

/// What opening a folder in the file manager is called where we are.
pub const OPEN_FOLDER_LABEL: &str = if cfg!(target_os = "macos") {
    phrase("Open in Finder")
} else if cfg!(target_os = "windows") {
    phrase("Open in Explorer")
} else {
    phrase("Open folder")
};

/// The account's first name, else the login name, capitalised.
pub fn user_first_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(account_first_name).clone()
}

fn account_first_name() -> String {
    let full = whoami::fallible::realname().unwrap_or_default();
    let name = full
        .split_whitespace()
        .next()
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .or_else(|| whoami::fallible::username().ok())
        .unwrap_or_default();
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The keyboard given back to the window's own view, when something
/// else in the window has it or nothing does. A web view set in the
/// window (`html_web.rs`) takes it at a click, and AppKit leaves it on
/// the window itself when that view is hidden or let go: letters then
/// reach nothing, while Return and Delete, which AppKit offers to every
/// view first, still worked. True when it had to be moved.
#[cfg(target_os = "macos")]
pub fn keys_to_window(window: &gpui::Window) -> bool {
    // `EMAKI_KEYS_STAY=1` leaves them where they are, for a probe that
    // looks at where that is.
    if keys_at_window(window) || std::env::var_os("EMAKI_KEYS_STAY").is_some() {
        return false;
    }
    let Some(view) = ns_view(window) else { return false };
    let Some(native) = view.window() else { return false };
    native.makeFirstResponder(Some(view));
    true
}
#[cfg(not(target_os = "macos"))]
pub fn keys_to_window(_: &gpui::Window) -> bool {
    false
}

/// Whether the keyboard is the window's own view's. True where the
/// question does not come up.
#[cfg(target_os = "macos")]
pub fn keys_at_window(window: &gpui::Window) -> bool {
    use objc2_app_kit::{NSResponder, NSView};
    let Some(view) = ns_view(window) else { return true };
    let Some(native) = view.window() else { return true };
    let ours = view as *const NSView as *const ();
    native.firstResponder().is_some_and(|first| std::ptr::eq(&*first as *const NSResponder as *const (), ours))
}
#[cfg(not(target_os = "macos"))]
pub fn keys_at_window(_: &gpui::Window) -> bool {
    true
}

/// The window's own view, which gpui draws in and takes its keys by.
#[cfg(target_os = "macos")]
fn ns_view(window: &gpui::Window) -> Option<&objc2_app_kit::NSView> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return None };
    unsafe { (handle.ns_view.as_ptr() as *const objc2_app_kit::NSView).as_ref() }
}

/// The window hears of the pointer only where the window is what the
/// pointer is over. AppKit sends every move to the active window, wherever
/// the pointer is, and what opens from another app's menu bar icon (a
/// calendar, a list) does not take that from it: with the pointer on such
/// a panel, what lay under it in the window lit up and showed its label.
/// The window server is asked which window is in front at that point, of
/// any app. When it is not this one the window is told once that the
/// pointer is far outside it, and nothing more until it is back. A move
/// with a button down is another event, and a drag goes on.
#[cfg(target_os = "macos")]
pub fn hover_only_in_sight() {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventType, NSWindow};
    use objc2_foundation::NSPoint;
    use std::ptr::NonNull;
    thread_local! {
        /// The window last told so, by its number.
        static TOLD: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    }
    let seen = block2::RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        let as_it_is = event.as_ptr();
        let Some(mtm) = objc2::MainThreadMarker::new() else { return as_it_is };
        let event = unsafe { event.as_ref() };
        let Some(window) = event.window(mtm) else { return as_it_is };
        let (ours, at) = (window.windowNumber(), window.convertPointToScreen(event.locationInWindow()));
        if NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, 0, mtm) == ours {
            TOLD.set(0);
            return as_it_is;
        }
        if TOLD.replace(ours) == ours {
            return std::ptr::null_mut();
        }
        let out = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::MouseMoved,
            NSPoint::new(-10000., -10000.),
            event.modifierFlags(),
            event.timestamp(),
            ours,
            None,
            0,
            0,
            0.,
        );
        out.map_or(as_it_is, Retained::autorelease_return)
    });
    // Kept for as long as the app runs.
    std::mem::forget(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::MouseMoved, &seen) });
}
#[cfg(not(target_os = "macos"))]
pub fn hover_only_in_sight() {}

/// What the keyboard or an input method does to the window, for a probe
/// (`EMAKI_GO`), by the calls AppKit makes: `key:<words>` presses each
/// letter's key (`key:return`, `key:left`, `key:backspace` those keys),
/// `mark:<words>` are letters being composed, `insert:<words>` what was
/// settled on, and `move:<x>:<y>` the pointer moved there, in points from
/// the window's top left. After the step, since each comes back into the app.
#[cfg(target_os = "macos")]
pub fn type_natively(window: &gpui::Window, what: &str) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSRange, NSString};
    use std::ffi::c_void;
    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }
    extern "C" fn run(job: *mut c_void) {
        // SAFETY: the box this step made, handed to this call alone.
        let (view, what) = *unsafe { Box::from_raw(job as *mut (objc2::rc::Retained<NSView>, String)) };
        let none = NSRange::new(objc2_foundation::NSNotFound as usize, 0);
        // SAFETY: gpui's view answers the calls of a text input client.
        unsafe {
            if let Some(words) = what.strip_prefix("mark:") {
                let at = NSRange::new(words.encode_utf16().count(), 0);
                let _: () = msg_send![&view, setMarkedText: &*NSString::from_str(words), selectedRange: at, replacementRange: none];
            } else if let Some(words) = what.strip_prefix("insert:") {
                let _: () = msg_send![&view, insertText: &*NSString::from_str(words), replacementRange: none];
            } else if let Some((x, y)) = what.strip_prefix("move:").and_then(|at| at.split_once(':')).and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))) {
                // Through the app's own queue, as the system's moves come.
                let (Some(native), Some(mtm)) = (view.window(), objc2::MainThreadMarker::new()) else { return };
                let at = objc2_foundation::NSPoint::new(x, view.bounds().size.height - y);
                let event = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                    objc2_app_kit::NSEventType::MouseMoved, at, objc2_app_kit::NSEventModifierFlags::empty(), 0., native.windowNumber(), None, 0, 0, 0.,
                );
                if let Some(event) = event {
                    objc2_app_kit::NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false);
                }
            } else if let Some(keys) = what.strip_prefix("key:") {
                let pressed: Vec<(u16, String)> = match keys {
                    "return" => vec![(36, "\r".into())],
                    "backspace" => vec![(51, "\u{7f}".into())],
                    "left" => vec![(123, "\u{f702}".into())],
                    _ => {
                        // Each letter's key on a US keyboard.
                        let codes = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
                        keys.chars().filter_map(|c| Some((if c == '_' { 49 } else { *codes.get((c as usize).checked_sub('a' as usize)?)? }, if c == '_' { " ".into() } else { c.to_string() }))).collect()
                    }
                };
                let Some(native) = view.window() else { return };
                for (code, letter) in pressed {
                    let letter = NSString::from_str(&letter);
                    let event: *mut AnyObject = msg_send![
                        objc2::class!(NSEvent), keyEventWithType: 10usize, location: objc2_foundation::NSPoint::new(0., 0.), modifierFlags: 0usize, timestamp: 0f64,
                        windowNumber: native.windowNumber(), context: std::ptr::null::<AnyObject>(), characters: &*letter, charactersIgnoringModifiers: &*letter, isARepeat: false, keyCode: code
                    ];
                    let _: () = msg_send![&view, keyDown: event];
                }
            }
        }
    }
    let Some(view) = ns_view(window) else { return };
    let job = Box::new((objc2::Message::retain(view), what.to_string()));
    // SAFETY: the main queue, which this is called on; `run` takes the box back.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(job) as *mut c_void, run) };
}

#[cfg(not(target_os = "macos"))]
pub fn type_natively(_window: &gpui::Window, _what: &str) {}

/// The Dock icon, for a bare binary run from `target/`. A bundle carries the
/// same picture as `Emaki.icns`; this makes a `cargo run` look the same.
#[cfg(target_os = "macos")]
pub fn install_dock_icon() {
    use objc2::{AllocAnyThread as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let data = NSData::with_bytes(include_bytes!("../assets/icon/icon-1024.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}
#[cfg(not(target_os = "macos"))]
pub fn install_dock_icon() {}

/// The native window's own ground, under everything the app draws. gpui
/// leaves it the system's, near white in the light appearance, and the
/// drawing can stop a fraction of a point short of the window's foot: a
/// window as tall as the screen showed a light line under a dark frame.
/// Set to the frame's color, whatever shows there is the frame.
#[cfg(target_os = "macos")]
pub fn set_window_ground(window: &gpui::Window, ground: gpui::Rgba) {
    use objc2_app_kit::{NSColor, NSView};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let Some(view) = (unsafe { (handle.ns_view.as_ptr() as *const NSView).as_ref() }) else { return };
    if let Some(native) = view.window() {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(ground.r as f64, ground.g as f64, ground.b as f64, 1.);
        native.setBackgroundColor(Some(&color));
    }
}
#[cfg(not(target_os = "macos"))]
pub fn set_window_ground(_window: &gpui::Window, _ground: gpui::Rgba) {}

/// A picture of the app's own window, written to `path` as a PNG, for
/// looking at a state from a script (`EMAKI_SHOT`). A process may capture
/// its own windows without Screen Recording access, which the terminal
/// that runs a probe usually lacks. `CGWindowListCreateImage` is looked
/// up by name: newer SDKs mark it unavailable in favour of
/// ScreenCaptureKit, which wants that access, while the function itself
/// is still there and still captures a window of the caller's own.
#[cfg(target_os = "macos")]
pub fn shoot_window(window: &gpui::Window, path: &std::path::Path) -> Result<(), String> {
    use std::ffi::{c_char, c_void, CString};
    use std::os::unix::ffi::OsStrExt;

    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    type Capture = unsafe extern "C" fn(Rect, u32, u32, u32) -> *mut c_void;
    #[link(name = "ImageIO", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, path: *const u8, len: isize, is_dir: u8) -> *mut c_void;
        fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> *mut c_void;
        fn CGImageDestinationCreateWithURL(url: *mut c_void, kind: *mut c_void, count: usize, options: *const c_void) -> *mut c_void;
        fn CGImageDestinationAddImage(dest: *mut c_void, image: *mut c_void, properties: *const c_void);
        fn CGImageDestinationFinalize(dest: *mut c_void) -> u8;
        fn CFRelease(obj: *mut c_void);
    }

    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return Err("not an AppKit window".into()) };
    let view = unsafe { (handle.ns_view.as_ptr() as *const NSView).as_ref() }.ok_or("no view")?;
    let number = view.window().ok_or("the view has no window")?.windowNumber();
    let bytes = path.as_os_str().as_bytes();
    unsafe {
        // RTLD_DEFAULT, then: no rectangle (the window's own bounds),
        // only this window, without its shadow.
        let capture = dlsym(-2isize as *mut c_void, c"CGWindowListCreateImage".as_ptr());
        if capture.is_null() {
            return Err("this system has no CGWindowListCreateImage".into());
        }
        let capture: Capture = std::mem::transmute(capture);
        let null = Rect { x: f64::INFINITY, y: f64::INFINITY, w: 0.0, h: 0.0 };
        // `EMAKI_SHOT_FRAME=1` keeps what the system draws around the
        // window, its shadow and its rim.
        let framing = if std::env::var_os("EMAKI_SHOT_FRAME").is_some() { 0 } else { 1 };
        let image = capture(null, 1 << 3, number as u32, framing);
        if image.is_null() {
            return Err("the window could not be captured".into());
        }
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
        let png = CString::new("public.png").unwrap();
        let kind = CFStringCreateWithCString(std::ptr::null(), png.as_ptr(), 0x0800_0100);
        let dest = CGImageDestinationCreateWithURL(url, kind, 1, std::ptr::null());
        let written = if dest.is_null() {
            false
        } else {
            CGImageDestinationAddImage(dest, image, std::ptr::null());
            let ok = CGImageDestinationFinalize(dest) != 0;
            CFRelease(dest);
            ok
        };
        CFRelease(kind);
        CFRelease(url);
        CFRelease(image);
        if written { Ok(()) } else { Err(format!("could not write {}", path.display())) }
    }
}
#[cfg(not(target_os = "macos"))]
pub fn shoot_window(_window: &gpui::Window, _path: &std::path::Path) -> Result<(), String> {
    Err("a picture of the window is only taken on macOS".into())
}

/// Whether the system checks spelling for the window: the languages
/// Harper does not know are the system's, where it has a checker.
pub const SYSTEM_SPELLING: bool = cfg!(target_os = "macos");

/// The words of `text` the system's checker does not know in `language`.
/// The system's checker is the Mac's (`NSSpellChecker`); Windows and
/// Linux mark nothing. Asked on the main thread and found off it, by the
/// checker's own request in the background: checked here, word by word
/// with what each would be, a long text held the window at every pause
/// in typing. What a word would be is asked when its menu opens
/// (`spelling_fixes`).
#[cfg(target_os = "macos")]
pub fn spelling(text: &str, language: &str) -> impl std::future::Future<Output = Vec<emaki_core::check::Issue>> + use<> {
    use emaki_core::check::{Issue, Kind};
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSSpellChecker, NSTextCheckingOrthographyKey};
    use objc2_foundation::{NSDictionary, NSOrthography, NSRange, NSString, NSTextCheckingResult, NSTextCheckingType};
    const MOST: usize = 60;
    let (tx, rx) = futures::channel::oneshot::channel::<Vec<(usize, usize)>>();
    let tx = std::sync::Mutex::new(Some(tx));
    let handler = block2::RcBlock::new(move |_: isize, found: std::ptr::NonNull<objc2_foundation::NSArray<NSTextCheckingResult>>, _: std::ptr::NonNull<NSOrthography>, _: isize| {
        // SAFETY: the checker hands the results it found, alive for the call.
        let found = unsafe { found.as_ref() };
        let ranges = found.iter().filter(|r| r.resultType() == NSTextCheckingType::Spelling).map(|r| r.range()).map(|r| (r.location, r.length)).take(MOST).collect();
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(ranges);
        }
    });
    // The Latin words of it, each by itself (`check::latin_of`): the
    // checker's count is of UTF-16 units, and stays the text's.
    let string = NSString::from_str(&emaki_core::check::latin_of(text, char::len_utf16));
    let orthography = NSOrthography::defaultOrthographyForLanguage(&NSString::from_str(language));
    // SAFETY: the key is AppKit's, and an orthography is what it takes.
    let options: objc2::rc::Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&[unsafe { NSTextCheckingOrthographyKey }], &[orthography.as_ref() as &AnyObject]);
    let length = text.encode_utf16().count();
    let checker = NSSpellChecker::sharedSpellChecker();
    // The language asked for and no other: left to tell the language
    // itself, the checker let a word pass that is one in another of the
    // person's languages ("tres", Spanish, in French). Emaki is the
    // only one in this process that asks it anything.
    checker.setAutomaticallyIdentifiesLanguages(false);
    checker.setLanguage(&NSString::from_str(language));
    // SAFETY: the options are the documented key with its type, and the
    // handler is called once, from any thread, which it is fit for.
    unsafe {
        checker.requestCheckingOfString_range_types_options_inSpellDocumentWithTag_completionHandler(&string, NSRange::new(0, length), NSTextCheckingType::Spelling.0, Some(&options), 0, Some(&handler));
    }
    // The checker counts UTF-16 units; the window counts bytes.
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for (i, c) in text.char_indices() {
        bytes.extend(std::iter::repeat_n(i, c.len_utf16()));
    }
    bytes.push(text.len());
    async move {
        let ranges = rx.await.unwrap_or_default();
        ranges
            .into_iter()
            .filter_map(|(at, len)| Some((*bytes.get(at)?, *bytes.get(at + len)?)))
            .filter(|(start, end)| start < end)
            .map(|(start, end)| Issue { range: start..end, kind: Kind::Spelling, message: String::new(), fixes: Vec::new(), rule: String::new() })
            .collect()
    }
}

#[cfg(not(target_os = "macos"))]
pub fn spelling(_text: &str, _language: &str) -> impl std::future::Future<Output = Vec<emaki_core::check::Issue>> + use<> {
    std::future::ready(Vec::new())
}

/// What the system's checker would put in place of `word`, in
/// `language`: the five it likes best. One word, as its menu opens.
#[cfg(target_os = "macos")]
pub fn spelling_fixes(word: &str, language: &str) -> Vec<String> {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};
    let checker = NSSpellChecker::sharedSpellChecker();
    let string = NSString::from_str(word);
    let range = NSRange::new(0, word.encode_utf16().count());
    checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &string, Some(&NSString::from_str(language)), 0).map(|guesses| guesses.iter().take(5).map(|g| g.to_string()).collect()).unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
pub fn spelling_fixes(_word: &str, _language: &str) -> Vec<String> {
    Vec::new()
}

/// Where gpui puts the traffic lights' row on the main window: the close
/// button's top left, from the window's top left (`main.rs`).
pub const LIGHTS_ROW: (f32, f32) = (17., 20.);

/// The main window's traffic lights between gpui's row (`k` 1) and a
/// column at the rail's head about `mid` (`k` 0), as the sidebar folds
/// (`render_rail`). gpui puts them back in its row at a resize, a change
/// of key window or of appearance and more, so each button and their
/// container are watched, and moved again whenever anything moves them.
#[cfg(target_os = "macos")]
pub fn fold_lights(window: &gpui::Window, k: f32, mid: f32) {
    let Some(native) = ns_view(window).and_then(|v| v.window()) else { return };
    lights::FOLD.set((k, mid));
    lights::watch(&native);
    lights::place(&native);
}
#[cfg(not(target_os = "macos"))]
pub fn fold_lights(_: &gpui::Window, _: f32, _: f32) {}

#[cfg(target_os = "macos")]
mod lights {
    use std::cell::{Cell, RefCell};
    use std::ptr::NonNull;

    use objc2::rc::{Retained, Weak};
    use objc2::runtime::ProtocolObject;
    use objc2::Message as _;
    use objc2_app_kit::{NSButton, NSView, NSViewFrameDidChangeNotification, NSWindow, NSWindowButton, NSWindowStyleMask};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize};

    thread_local! {
        pub(super) static FOLD: Cell<(f32, f32)> = const { Cell::new((1., 0.)) };
        /// The distance from one button to the next in the system's row,
        /// read while they stand in it.
        static PITCH: Cell<Option<f64>> = const { Cell::new(None) };
        /// Set while the lights are being moved here, so the moves they
        /// post are not answered.
        static MOVING: Cell<bool> = const { Cell::new(false) };
        static WATCHING: RefCell<(usize, Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>)> = const { RefCell::new((0, Vec::new())) };
    }

    fn buttons(native: &NSWindow) -> Option<[Retained<NSButton>; 3]> {
        Some([
            native.standardWindowButton(NSWindowButton::CloseButton)?,
            native.standardWindowButton(NSWindowButton::MiniaturizeButton)?,
            native.standardWindowButton(NSWindowButton::ZoomButton)?,
        ])
    }

    /// The view the buttons stand in, and the title bar's container
    /// around it, which gpui sizes to the row.
    fn holders(close: &NSButton) -> (Option<Retained<NSView>>, Option<Retained<NSView>>) {
        // SAFETY: the button is the window's own, from
        // `standardWindowButton`, and each view is returned retained.
        let view = unsafe { close.superview() };
        let container = view.as_ref().and_then(|v| unsafe { v.superview() });
        (view, container)
    }

    /// Each button and their container post their moves to `place`.
    /// AppKit can make the buttons anew, and new ones are watched then.
    pub(super) fn watch(native: &NSWindow) {
        let Some(b) = buttons(native) else { return };
        let key = Retained::as_ptr(&b[0]) as usize;
        if WATCHING.with_borrow(|w| w.0 == key) {
            return;
        }
        let center = NSNotificationCenter::defaultCenter();
        WATCHING.with_borrow_mut(|w| {
            for old in w.1.drain(..) {
                unsafe { center.removeObserver(AsRef::<objc2::runtime::AnyObject>::as_ref(&*old)) };
            }
        });
        let weak = Weak::from_retained(&native.retain());
        let block = block2::RcBlock::new(move |_: NonNull<NSNotification>| {
            if let Some(native) = weak.load() {
                place(&native);
            }
        });
        let container = holders(&b[0]).1;
        let views: Vec<Retained<NSView>> = b.iter().map(|b| Retained::into_super(Retained::into_super(b.clone()))).chain(container).collect();
        let tokens = views
            .iter()
            .map(|v| {
                v.setPostsFrameChangedNotifications(true);
                unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSViewFrameDidChangeNotification), Some(v), None, &block) }
            })
            .collect();
        WATCHING.set((key, tokens));
    }

    /// The buttons where the fold puts them. In full screen they are the
    /// system's, as gpui leaves them.
    pub(super) fn place(native: &NSWindow) {
        if MOVING.get() || native.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return;
        }
        let Some(b) = buttons(native) else { return };
        let (Some(view), Some(container)) = holders(&b[0]) else { return };
        let (close, mini) = (b[0].frame(), b[1].frame());
        if (close.origin.y - mini.origin.y).abs() < 0.01 && mini.origin.x > close.origin.x {
            PITCH.set(Some(mini.origin.x - close.origin.x));
        }
        let Some(pitch) = PITCH.get() else { return };
        let (k, mid) = FOLD.get();
        let (k, mid) = (k as f64, mid as f64);
        let (row_x, row_y) = (super::LIGHTS_ROW.0 as f64, super::LIGHTS_ROW.1 as f64);
        let (w, h) = (close.size.width, close.size.height);
        let col_x = mid - w / 2.;
        // Each button's left and its top under the window's top.
        let at = |i: f64| (col_x + (row_x + pitch * i - col_x) * k, row_y + pitch * i * (1. - k));
        // The container holds the buttons, which take a click only
        // inside it: as tall as the column. It stays the window's width,
        // as gpui leaves it: on some systems it draws the window's rim
        // and corner at its own edge, which narrower stood as a notch
        // and a line on the rail. A click on the card under it passes
        // through to the window, as it does under gpui's own row.
        let window = native.frame().size;
        let height = at(2.).1 + h + row_y;
        MOVING.set(true);
        let mut moved = false;
        let mut frame: NSRect = container.frame();
        if (frame.size.height - height).abs() > 0.01 || (frame.origin.y - (window.height - height)).abs() > 0.01 || (frame.size.width - window.width).abs() > 0.01 || frame.origin.x.abs() > 0.01 {
            frame.size = NSSize::new(window.width, height);
            frame.origin.x = 0.;
            frame.origin.y = window.height - height;
            container.setFrame(frame);
            moved = true;
        }
        let (flipped, inside) = (view.isFlipped(), view.bounds().size.height);
        for (i, button) in b.iter().enumerate() {
            let (x, y) = at(i as f64);
            let origin = NSPoint::new(x, if flipped { y } else { inside - y - h });
            let now = button.frame().origin;
            if (now.x - origin.x).abs() > 0.01 || (now.y - origin.y).abs() > 0.01 {
                button.setFrameOrigin(origin);
                button.updateTrackingAreas();
                moved = true;
            }
        }
        if moved {
            container.updateTrackingAreas();
        }
        MOVING.set(false);
    }
}

/// Whether a script's copy stays out of the person's way (`EMAKI_BEHIND`,
/// `docs/probing.md`): its windows past the screen's edge, no icon in the
/// Dock, and the keyboard left where it is.
pub fn behind() -> bool {
    std::env::var_os("EMAKI_BEHIND").is_some() && std::env::var_os("EMAKI_GO").is_some()
}

/// The window kept over every other app's, for a probe. Out of the person's
/// way, all of it but a strip a point wide is past the edge of the screen
/// farthest right: the system draws no window that is wholly out of sight.
#[cfg(target_os = "macos")]
pub fn keep_on_top(window: &gpui::Window) {
    let Some(native) = ns_view(window).and_then(|v| v.window()) else { return };
    native.setLevel(objc2_app_kit::NSFloatingWindowLevel);
    if !behind() {
        return;
    }
    let screens = objc2::MainThreadMarker::new().map(objc2_app_kit::NSScreen::screens);
    let far = screens.into_iter().flatten().map(|s| s.frame()).max_by(|a, b| (a.origin.x + a.size.width).total_cmp(&(b.origin.x + b.size.width)));
    if let Some(far) = far {
        native.setIgnoresMouseEvents(true);
        native.setFrameTopLeftPoint(objc2_foundation::NSPoint::new(far.origin.x + far.size.width - 1., far.origin.y + 1.));
    }
}
#[cfg(not(target_os = "macos"))]
pub fn keep_on_top(_window: &gpui::Window) {}

// The window's language. On a Mac an app's language is its own
// `AppleLanguages` in its defaults, which System Settings, Language &
// Region, Applications writes. Emaki's setting is the same one, as
// Kotoba's is.

#[cfg(target_os = "macos")]
mod languages {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSBundle, NSString, NSUserDefaults};

    const KEY: &str = "AppleLanguages";

    /// `AppleLanguages` as one domain of the defaults has it, alone: not
    /// the search list's, which falls back from the app's to the system's.
    fn list(domain: &str) -> Vec<String> {
        let defaults = NSUserDefaults::standardUserDefaults();
        let Some(dict) = defaults.persistentDomainForName(&NSString::from_str(domain)) else { return Vec::new() };
        let Some(value) = dict.objectForKey(&NSString::from_str(KEY)) else { return Vec::new() };
        let Ok(all) = value.downcast::<NSArray>() else { return Vec::new() };
        all.iter().filter_map(|o| o.downcast::<NSString>().ok().map(|s| s.to_string())).collect()
    }

    pub fn system() -> Vec<String> {
        list("NSGlobalDomain")
    }

    /// A bare executable (a probe, `cargo run`) has no bundle and so no
    /// domain of its own: it follows the system's.
    pub fn own() -> Option<String> {
        let id = NSBundle::mainBundle().bundleIdentifier()?;
        list(&id.to_string()).into_iter().next()
    }

    pub fn set_own(code: Option<&str>) {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return;
        }
        let defaults = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str(KEY);
        match code {
            Some(code) => {
                let one = NSArray::from_retained_slice(&[NSString::from_str(code)]);
                let one: &AnyObject = &one;
                unsafe { defaults.setObject_forKey(Some(one), &key) };
            }
            None => defaults.removeObjectForKey(&key),
        }
    }
}

/// The system's preferred languages, in its order, apart from any the
/// app was given of its own.
#[cfg(target_os = "macos")]
pub fn system_languages() -> Vec<String> {
    let all = languages::system();
    if all.is_empty() { sys_locale::get_locales().collect() } else { all }
}
#[cfg(not(target_os = "macos"))]
pub fn system_languages() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// The language the app was given of its own, if any: by Emaki's
/// setting or by System Settings.
#[cfg(target_os = "macos")]
pub fn own_language() -> Option<String> {
    languages::own()
}
#[cfg(not(target_os = "macos"))]
pub fn own_language() -> Option<String> {
    None
}

/// The app given a language of its own (a bundle's code, `zh-Hans`), or
/// none, to follow the system's.
#[cfg(target_os = "macos")]
pub fn set_own_language(code: Option<&str>) {
    languages::set_own(code);
}
#[cfg(not(target_os = "macos"))]
pub fn set_own_language(_code: Option<&str>) {}

/// Keep the display on, or let it sleep again: held while a session
/// works and the setting is on (`AppConfig::keep_display_on`), as a
/// video playing holds it. Asked of the system on the main thread, each
/// change once. On a Mac an IOKit assertion against idle display sleep;
/// on Windows the thread's execution state, which lasts while the main
/// thread does; on Linux `systemd-inhibit` holding off idleness for as
/// long as its child runs, and nothing where there is no systemd.
pub fn hold_display(on: bool) {
    use std::sync::Mutex;
    static HELD: Mutex<Option<display::Held>> = Mutex::new(None);
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    match (on, held.is_some()) {
        (true, false) => *held = display::hold(),
        (false, true) => {
            if let Some(h) = held.take() {
                display::release(h);
            }
        }
        _ => {}
    }
}

#[cfg(target_os = "macos")]
mod display {
    use std::ffi::{c_char, c_void};

    pub struct Held(u32);

    #[link(name = "IOKit", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(kind: *mut c_void, level: u32, name: *mut c_void, id: *mut u32) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
        fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> *mut c_void;
        fn CFRelease(obj: *mut c_void);
    }

    pub fn hold() -> Option<Held> {
        const UTF8: u32 = 0x0800_0100;
        const LEVEL_ON: u32 = 255;
        unsafe {
            let kind = CFStringCreateWithCString(std::ptr::null(), c"PreventUserIdleDisplaySleep".as_ptr(), UTF8);
            let name = CFStringCreateWithCString(std::ptr::null(), c"Emaki: a session is working".as_ptr(), UTF8);
            let mut id = 0u32;
            let done = !kind.is_null() && !name.is_null() && IOPMAssertionCreateWithName(kind, LEVEL_ON, name, &mut id) == 0;
            for s in [kind, name].into_iter().filter(|s| !s.is_null()) {
                CFRelease(s);
            }
            done.then_some(Held(id))
        }
    }

    pub fn release(h: Held) {
        unsafe {
            IOPMAssertionRelease(h.0);
        }
    }
}

#[cfg(windows)]
mod display {
    pub struct Held;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const DISPLAY_REQUIRED: u32 = 0x0000_0002;

    pub fn hold() -> Option<Held> {
        (unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM_REQUIRED | DISPLAY_REQUIRED) } != 0).then_some(Held)
    }

    pub fn release(_: Held) {
        unsafe {
            SetThreadExecutionState(CONTINUOUS);
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod display {
    pub struct Held(std::process::Child);

    pub fn hold() -> Option<Held> {
        emaki_core::process::command("systemd-inhibit")
            .args(["--what=idle", "--who=Emaki", "--why=A session is working", "--mode=block", "sleep", "infinity"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()
            .map(Held)
    }

    pub fn release(mut h: Held) {
        let _ = h.0.kill();
        let _ = h.0.wait();
    }
}

/// The panel beside another app (`beside.rs`): what a Mac is asked for
/// its process. Elsewhere there is none yet, and `beside::join` says so.
#[cfg(target_os = "macos")]
pub mod beside {
    use std::ffi::{c_char, c_void};

    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    fn symbol<F: Copy>(name: &std::ffi::CStr) -> Option<F> {
        // SAFETY: looked up among what is loaded (RTLD_DEFAULT); the type
        // is the function's own, at the call below.
        unsafe {
            let p = dlsym(-2isize as *mut c_void, name.as_ptr());
            (!p.is_null()).then(|| std::mem::transmute_copy::<*mut c_void, F>(&p))
        }
    }

    const OWN: &str = "EMAKI_BESIDE_OWN";

    /// Before anything else in a panel's process, twice. First it starts
    /// again in its own place, no longer in the host's name: the system
    /// lays what a child reads (the Documents folder, the Desktop) at the
    /// door of the app that started it, so the host would be asked about
    /// for every folder an agent works in, and what the person allowed
    /// Emaki would not count. Then, before there is an application, it is
    /// said to be one with no Dock icon: said later, the icon came and
    /// went as it started. Where the system has no such call it goes on as
    /// it was started.
    pub fn own() {
        use std::ffi::CString;
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        if std::env::var_os(OWN).is_some() {
            std::env::remove_var(OWN);
            let info = objc2_foundation::NSBundle::mainBundle().infoDictionary();
            if let Some(info) = info {
                let (key, yes) = (objc2_foundation::NSString::from_str("LSUIElement"), objc2_foundation::NSString::from_str("1"));
                // SAFETY: the bundle keeps its dictionary as one that can
                // be changed, which is asked first.
                unsafe {
                    let can: bool = msg_send![&*info, respondsToSelector: objc2::sel!(setObject:forKey:)];
                    if can {
                        let _: () = msg_send![&*info, setObject: &*yes, forKey: &*key];
                    }
                }
            }
            return;
        }
        type Disclaim = unsafe extern "C" fn(*mut *mut c_void, i32) -> i32;
        extern "C" {
            fn posix_spawnattr_init(attr: *mut *mut c_void) -> i32;
            fn posix_spawnattr_setflags(attr: *mut *mut c_void, flags: i16) -> i32;
            fn posix_spawn(pid: *mut i32, path: *const c_char, actions: *const c_void, attr: *const *mut c_void, argv: *const *const c_char, env: *const *const c_char) -> i32;
        }
        // In this process's own place, as `exec` is.
        const SET_EXEC: i16 = 0x0040;
        let (Ok(me), Some(disclaim)) = (std::env::current_exe(), symbol::<Disclaim>(c"responsibility_spawnattrs_setdisclaim")) else { return };
        let Ok(path) = CString::new(me.as_os_str().as_bytes()) else { return };
        let args: Vec<CString> = std::env::args_os().filter_map(|a| CString::new(a.into_vec()).ok()).collect();
        let env: Vec<CString> = std::env::vars_os()
            .chain([(OWN.into(), "1".into())])
            .filter_map(|(k, v)| CString::new([k.as_bytes(), b"=", v.as_bytes()].concat()).ok())
            .collect();
        let list = |of: &[CString]| of.iter().map(|s| s.as_ptr()).chain([std::ptr::null()]).collect::<Vec<_>>();
        // SAFETY: the lists end in a null and outlive the call, which
        // does not come back when it goes through.
        unsafe {
            let mut attr = std::ptr::null_mut();
            if posix_spawnattr_init(&mut attr) == 0 && posix_spawnattr_setflags(&mut attr, SET_EXEC) == 0 && disclaim(&mut attr, 1) == 0 {
                posix_spawn(std::ptr::null_mut(), path.as_ptr(), std::ptr::null(), &attr, list(&args).as_ptr(), list(&env).as_ptr());
            }
        }
    }

    /// No Dock icon and no place in ⌘-Tab: the host has both.
    pub fn no_dock() {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    }
}
#[cfg(not(target_os = "macos"))]
pub mod beside {
    pub fn own() {}
    pub fn no_dock() {}
}

/// Whether the system has a font family of this name, asked of it for that
/// family alone. On the main thread. Elsewhere it is not asked so, and
/// the caller lists the families.
#[cfg(target_os = "macos")]
pub fn has_font_family(name: &str) -> Option<bool> {
    let mtm = objc2::MainThreadMarker::new()?;
    let fonts = objc2_app_kit::NSFontManager::sharedFontManager(mtm);
    Some(fonts.availableMembersOfFontFamily(&objc2_foundation::NSString::from_str(name)).is_some())
}
#[cfg(not(target_os = "macos"))]
pub fn has_font_family(_name: &str) -> Option<bool> {
    None
}
