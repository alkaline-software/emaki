//! What a file's panes ask of the system, one function a job with a body for
//! each system.

/// Open a file or a link with the app the system gives it.
pub fn open(target: &str) {
    let _ = opener::open(target);
}

/// Whether an app takes a link or a file: asked before it is opened, since
/// the system says nothing where none does.
#[cfg(target_os = "macos")]
pub fn opens(target: &str) -> bool {
    use objc2_foundation::{NSString, NSURL};
    let url = if target.starts_with('/') { Some(NSURL::fileURLWithPath(&NSString::from_str(target))) } else { NSURL::URLWithString(&NSString::from_str(target)) };
    url.is_some_and(|url| objc2_app_kit::NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url).is_some())
}
#[cfg(not(target_os = "macos"))]
pub fn opens(_: &str) -> bool {
    true
}

/// An address handed to the app that takes it, and the product told of one
/// that none does (`Host::unopened`).
pub fn go(address: &str, cx: &gpui::App) {
    if opens(address) {
        cx.open_url(address);
    } else if let Some(host) = crate::host::host() {
        host.unopened(address);
    }
}

/// Show `path` selected in the file manager. macOS and Windows can select
/// a file; on Linux the folder opens, as close as xdg gets without D-Bus.
pub fn reveal(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = file_core::process::command("open").arg("-R").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = file_core::process::command("explorer").arg(format!("/select,{}", path.display())).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(parent) = path.parent() {
            let _ = opener::open(parent);
        }
    }
}

/// A file as it is now, held open with no name: what is written over the
/// file after this is not in it. On a Mac's own disk it takes no time and no
/// room (a clone, whose blocks are the file's until one of the two changes);
/// where that cannot be done there is none, and the caller reads the file.
#[cfg(target_os = "macos")]
pub fn snapshot(path: &std::path::Path) -> Option<std::fs::File> {
    use std::os::unix::ffi::OsStrExt as _;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = format!("file-view-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let to = std::env::temp_dir().join(name);
    let (from_c, to_c) = (std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?, std::ffi::CString::new(to.as_os_str().as_bytes()).ok()?);
    // SAFETY: two paths that end in a zero, read by the call and no longer.
    if unsafe { libc::clonefile(from_c.as_ptr(), to_c.as_ptr(), 0) } != 0 {
        return None;
    }
    // A file that is only read is one that cannot be written to in its copy
    // either, until it is said that this may be.
    let _ = std::fs::metadata(&to).map(|m| {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&to, std::fs::Permissions::from_mode(m.permissions().mode() | 0o600))
    });
    let file = std::fs::File::options().read(true).write(true).open(&to).or_else(|_| std::fs::File::open(&to)).ok();
    let _ = std::fs::remove_file(&to);
    file
}

#[cfg(not(target_os = "macos"))]
pub fn snapshot(_: &std::path::Path) -> Option<std::fs::File> {
    None
}

/// Where Office for the Mac keeps its own faces: inside each of its apps, where no other app finds them. The first of them that is installed. On Windows Office installs them for everyone, and there is no Office elsewhere.
/// `FILE_VIEW_NO_OFFICE` hides it, for a look at a document as on a Mac without Office.
#[cfg(target_os = "macos")]
pub fn office_fonts() -> Option<std::path::PathBuf> {
    if std::env::var_os("FILE_VIEW_NO_OFFICE").is_some() {
        return None;
    }
    ["Word", "Excel", "PowerPoint"].iter().map(|app| std::path::PathBuf::from(format!("/Applications/Microsoft {app}.app/Contents/Resources/DFonts"))).find(|p| p.is_dir())
}

#[cfg(not(target_os = "macos"))]
pub fn office_fonts() -> Option<std::path::PathBuf> {
    None
}

/// Calls `then` on the main thread each time fonts are installed or taken out, for as long as the app runs. An app that is not in front is told as it comes to the front.
#[cfg(target_os = "macos")]
pub fn when_fonts_change(then: impl Fn() + 'static) {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    let name = objc2_foundation::NSString::from_str("CTFontManagerFontChangedNotification");
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<AnyObject>| then());
    // SAFETY: the center keeps the block, and what stands for the watch is kept for good; the block is called on the main queue alone.
    unsafe {
        let center: Option<Retained<AnyObject>> = objc2::msg_send![objc2::class!(NSDistributedNotificationCenter), defaultCenter];
        let queue: Option<Retained<AnyObject>> = objc2::msg_send![objc2::class!(NSOperationQueue), mainQueue];
        let Some(center) = center else { return };
        let watch: Option<Retained<AnyObject>> = objc2::msg_send![&*center, addObserverForName: &*name, object: std::ptr::null::<AnyObject>(), queue: queue.as_deref(), usingBlock: &*block];
        std::mem::forget(watch);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn when_fonts_change(_then: impl Fn() + 'static) {}

/// Whether the system has a font family of this name, asked for that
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

/// How the system's region writes a date and a time of day: a short date, a long one, the time, and the locale's name. Excel shows its own dates so.
#[cfg(target_os = "macos")]
fn region() -> Option<(String, String, String, String)> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSString;
    let pattern = |date: usize, time: usize| -> Option<String> {
        let f: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![objc2::class!(NSDateFormatter), new] };
        let f = f?;
        let said: Option<Retained<NSString>> = unsafe {
            let _: () = objc2::msg_send![&*f, setDateStyle: date];
            let _: () = objc2::msg_send![&*f, setTimeStyle: time];
            objc2::msg_send![&*f, dateFormat]
        };
        Some(said?.to_string())
    };
    let locale: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![objc2::class!(NSLocale), currentLocale] };
    let name: Option<Retained<NSString>> = unsafe { objc2::msg_send![&*locale?, localeIdentifier] };
    const SHORT: usize = 1;
    const FULL: usize = 4;
    Some((pattern(SHORT, 0)?, pattern(FULL, 0)?, pattern(0, SHORT)?, name?.to_string()))
}

#[cfg(windows)]
fn region() -> Option<(String, String, String, String)> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoEx(name: *const u16, what: u32, into: *mut u16, room: i32) -> i32;
    }
    let ask = |what: u32| {
        let mut into = [0u16; 128];
        let n = unsafe { GetLocaleInfoEx(std::ptr::null(), what, into.as_mut_ptr(), into.len() as i32) };
        (n > 1).then(|| String::from_utf16_lossy(&into[..n as usize - 1]))
    };
    // LOCALE_SSHORTDATE, LOCALE_SLONGDATE, LOCALE_SSHORTTIME, LOCALE_SNAME.
    Some((ask(0x1f)?, ask(0x20)?, ask(0x79)?, ask(0x5c)?))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn region() -> Option<(String, String, String, String)> {
    let name = std::env::var("LC_ALL").or_else(|_| std::env::var("LC_TIME")).ok().or_else(sys_locale::get_locale)?;
    let short = match name.get(..2)? {
        "zh" | "ja" | "ko" => "yyyy/M/d",
        "en" if name.contains("US") => "M/d/yyyy",
        _ => "dd/MM/yyyy",
    };
    Some((short.into(), short.into(), if name.contains("US") { "h:mm a" } else { "HH:mm" }.into(), name))
}

/// Whether the system's Excel counts a column's width in points of a letter (`sheet/fit.rs`).
pub const COLUMNS_IN_POINTS: bool = cfg!(target_os = "macos");

/// Whether a line of a cell is as tall as Windows measures its face (`sheet/fit.rs`).
pub const ROWS_AS_WINDOWS: bool = cfg!(target_os = "windows");

/// The region as the workbook engine asks for it.
pub fn sheet_region() -> Option<gridcraft_numfmt::Region> {
    let (short, long, time, name) = region()?;
    let lang = match name.get(..2)? {
        "zh" if ["Hant", "TW", "HK", "MO"].iter().any(|w| name.contains(w)) => 0x404,
        "zh" => 0x804,
        "ja" => 0x411,
        "ko" => 0x412,
        "fr" => 0x40c,
        "de" => 0x407,
        "es" => 0xc0a,
        _ => 0x409,
    };
    Some(gridcraft_numfmt::Region { short: date_code(&short), long: date_code(&long), lang, two_digit_hour: time.contains("HH") })
}

/// A date's pattern, as macOS or Windows writes one, as a format code: `y年M月d日 EEEE` is `yyyy"年"m"月"d"日" dddd`.
fn date_code(pattern: &str) -> String {
    let (mut out, mut words) = (String::new(), String::new());
    let mut quoted = false;
    let cs: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        let n = cs[i..].iter().take_while(|d| **d == c).count();
        let part = match c {
            _ if quoted => None,
            'y' => Some("yyyy".to_string()),
            'M' | 'L' => Some("m".repeat(n)),
            'd' => Some("d".repeat(n)),
            'E' | 'c' => Some(if n < 4 { "ddd" } else { "dddd" }.into()),
            // The era, which Excel leaves out.
            'G' | 'g' => Some(String::new()),
            _ => None,
        };
        match part {
            Some(part) => {
                if !words.is_empty() {
                    out.push_str(&format!("\"{}\"", std::mem::take(&mut words)));
                }
                out.push_str(&part);
                i += n;
                continue;
            }
            None if c == '\'' => quoted = !quoted,
            None if c.is_alphabetic() => words.push(c),
            None => {
                if !words.is_empty() {
                    out.push_str(&format!("\"{}\"", std::mem::take(&mut words)));
                }
                out.push(c);
            }
        }
        i += 1;
    }
    if !words.is_empty() {
        out.push_str(&format!("\"{words}\""));
    }
    out.trim().to_string()
}

#[cfg(test)]
mod region_tests {
    #[test]
    fn a_pattern_of_the_systems_is_a_format_code() {
        for (pattern, code) in [("y/M/d", "yyyy/m/d"), ("M/d/yy", "m/d/yyyy"), ("y年M月d日 EEEE", "yyyy\"年\"m\"月\"d\"日\" dddd"), ("EEEE, d 'de' MMMM 'de' y", "dddd, d \"de\" mmmm \"de\" yyyy"), ("dd.MM.yy", "dd.mm.yyyy"), ("dddd, MMMM d, yyyy", "dddd, mmmm d, yyyy")] {
            assert_eq!(super::date_code(pattern), code);
        }
        #[cfg(any(target_os = "macos", windows))]
        assert!(super::sheet_region().is_some_and(|r| r.short.contains("yyyy") && r.long.contains('d')));
    }
}

#[cfg(target_os = "macos")]
pub fn ns_view(window: &gpui::Window) -> Option<&objc2_app_kit::NSView> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return None };
    unsafe { (handle.ns_view.as_ptr() as *const objc2_app_kit::NSView).as_ref() }
}

/// A picture of the app's own window, written to `path` as a PNG, for
/// looking at a state from a script (`<NAME>_SHOT`). A process may capture
/// its own windows without Screen Recording access, which the terminal
/// that runs a probe usually lacks. `CGWindowListCreateImage` is looked
/// up by name: newer SDKs mark it unavailable in favor of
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
        // `<NAME>_SHOT_FRAME=1` keeps what the system draws around the
        // window, its shadow and its rim.
        let framing = if crate::env("SHOT_FRAME").is_some() { 0 } else { 1 };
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

/// How often the clipboard was written, which tells one copy from the next.
#[cfg(target_os = "macos")]
pub fn clipboard_count() -> isize {
    objc2_app_kit::NSPasteboard::generalPasteboard().changeCount()
}

#[cfg(target_os = "ios")]
pub fn clipboard_count() -> isize {
    // SAFETY: a plain question of the pasteboard, which reads nothing on it.
    unsafe { objc2_ui_kit::UIPasteboard::generalPasteboard().changeCount() }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn clipboard_count() -> isize {
    0
}

/// What is on the clipboard written a second way and a third, as HTML and as
/// RTF, beside the words the toolkit put there. An empty one is left out.
#[cfg(target_os = "macos")]
pub fn put_clipboard_looks(html: &str, rtf: &str) {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeRTF};
    use objc2_foundation::{NSArray, NSData};
    let board = NSPasteboard::generalPasteboard();
    // SAFETY: the two names are constants of AppKit's.
    for (kind, text) in unsafe { [(NSPasteboardTypeHTML, html), (NSPasteboardTypeRTF, rtf)] } {
        if !text.is_empty() {
            unsafe { board.addTypes_owner(&NSArray::from_slice(&[kind]), None) };
            board.setData_forType(Some(&NSData::with_bytes(text.as_bytes())), kind);
        }
    }
}

/// The same on an iPhone, whose clipboard holds things, each in several forms:
/// one added by itself would be a second thing, pasted after the words. So the
/// one that was just put there is written again with these among its forms.
#[cfg(target_os = "ios")]
pub fn put_clipboard_looks(html: &str, rtf: &str) {
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
    let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
    let (mut kinds, mut forms): (Vec<Retained<NSString>>, Vec<Retained<AnyObject>>) = Default::default();
    // SAFETY: plain questions of the pasteboard on the main thread, where a copy is made.
    for kind in unsafe { board.pasteboardTypes() } {
        let name = kind.to_string();
        let form: Option<Retained<AnyObject>> = match name.as_str() {
            "public.html" | "public.rtf" => None,
            "public.utf8-plain-text" => unsafe { board.string() }.map(Into::into),
            _ => board.dataForPasteboardType(&kind).map(Into::into),
        };
        if let Some(form) = form {
            kinds.push(kind);
            forms.push(form);
        }
    }
    for (kind, text) in [("public.html", html), ("public.rtf", rtf)] {
        if !text.is_empty() {
            kinds.push(NSString::from_str(kind));
            forms.push(NSData::with_bytes(text.as_bytes()).into());
        }
    }
    let kinds: Vec<&NSString> = kinds.iter().map(|kind| &**kind).collect();
    // SAFETY: a dictionary of the forms by their names, as UIKit asks for it.
    unsafe { board.setItems(&NSArray::from_retained_slice(&[NSDictionary::from_retained_objects(&kinds, &forms)])) };
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn put_clipboard_looks(_html: &str, _rtf: &str) {}

/// The HTML and the RTF on the clipboard, by whichever app, empty where there
/// is none.
#[cfg(target_os = "macos")]
pub fn clipboard_looks() -> (String, String) {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeRTF};
    let board = NSPasteboard::generalPasteboard();
    let text = |kind| board.dataForType(kind).map(|d| String::from_utf8_lossy(&d.to_vec()).into_owned()).unwrap_or_default();
    // SAFETY: as above.
    unsafe { (text(NSPasteboardTypeHTML), text(NSPasteboardTypeRTF)) }
}

/// Read as the person pastes and at no other time: the system asks them before
/// an app may read what another copied.
#[cfg(target_os = "ios")]
pub fn clipboard_looks() -> (String, String) {
    use objc2_foundation::NSString;
    let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
    let data = |kind: &str| board.dataForPasteboardType(&NSString::from_str(kind));
    let html = data("public.html").map(|d| String::from_utf8_lossy(&d.to_vec()).into_owned()).unwrap_or_default();
    if !html.trim().is_empty() {
        return (html, String::new());
    }
    // An app that gives no HTML gives RTF, which the system reads.
    (data("public.rtf").and_then(|rtf| html_of(&rtf)).unwrap_or_default(), String::new())
}

/// RTF as the system writes it in HTML.
#[cfg(target_os = "ios")]
fn html_of(rtf: &objc2_foundation::NSData) -> Option<String> {
    use objc2::{runtime::AnyObject, AnyThread as _};
    use objc2_foundation::{NSAttributedString, NSDictionary, NSRange};
    use objc2_ui_kit::{NSAttributedStringDocumentFormats as _, NSDocumentTypeDocumentAttribute, NSDocumentTypeDocumentOption, NSHTMLTextDocumentType, NSRTFTextDocumentType};
    // SAFETY: the names are UIKit's constants, each kind of document given by its
    // own, and all of it on the main thread, where a paste is heard.
    unsafe {
        let from: &AnyObject = NSRTFTextDocumentType.as_ref();
        let read = NSAttributedString::initWithData_options_documentAttributes_error(NSAttributedString::alloc(), rtf, &NSDictionary::from_slices(&[NSDocumentTypeDocumentOption], &[from]), None).ok()?;
        let to: &AnyObject = NSHTMLTextDocumentType.as_ref();
        let made = read.dataFromRange_documentAttributes_error(NSRange::new(0, read.length()), &NSDictionary::from_slices(&[NSDocumentTypeDocumentAttribute], &[to])).ok()?;
        Some(String::from_utf8_lossy(&made.to_vec()).into_owned())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn clipboard_looks() -> (String, String) {
    Default::default()
}

/// The pointer is not drawn until it is moved again, over a show.
#[cfg(target_os = "macos")]
pub fn rest_pointer() {
    // SAFETY: a class method with a plain argument, called on the main
    // thread, where a window is drawn.
    let _: () = unsafe { objc2::msg_send![objc2::class!(NSCursor), setHiddenUntilMouseMoves: true] };
}

#[cfg(not(target_os = "macos"))]
pub fn rest_pointer() {}

/// A tap a hand on the trackpad feels, as a thing drawn onto a guide gives
/// one: a zoom has come onto a notch (`magnet.rs`). A mouse feels nothing.
#[cfg(target_os = "macos")]
pub fn tap() {
    // The pattern for an alignment, and at once.
    const ALIGNMENT: isize = 1;
    const NOW: usize = 1;
    // SAFETY: AppKit's own performer, there on every Mac, called on the
    // main thread, where events are heard.
    unsafe {
        let performer: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> = objc2::msg_send![objc2::class!(NSHapticFeedbackManager), defaultPerformer];
        if let Some(performer) = performer {
            let _: () = objc2::msg_send![&*performer, performFeedbackPattern: ALIGNMENT, performanceTime: NOW];
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn tap() {}

/// The window kept over every other app's, for a probe.
#[cfg(target_os = "macos")]
pub fn keep_on_top(window: &gpui::Window) {
    if let Some(native) = ns_view(window).and_then(|v| v.window()) {
        native.setLevel(objc2_app_kit::NSFloatingWindowLevel);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn keep_on_top(_window: &gpui::Window) {}

/// Whether the keyboard is the window's own view's.
#[cfg(target_os = "macos")]
pub fn keys_at_window(window: &gpui::Window) -> bool {
    use objc2_app_kit::{NSResponder, NSView};
    let Some(view) = ns_view(window) else { return true };
    let Some(native) = view.window() else { return true };
    let ours = view as *const NSView as *const ();
    native.firstResponder().is_some_and(|first| std::ptr::eq(&*first as *const NSResponder as *const (), ours))
}

/// The keyboard given back to the window's own view, when something
/// else in the window has it or nothing does. A web view set in the
/// window (`html_web.rs`) takes it at a click, and AppKit leaves it on
/// the window itself when that view is hidden or let go: letters then
/// reach nothing, while Return and Delete, which AppKit offers to every
/// view first, still worked. True when it had to be moved.
#[cfg(target_os = "macos")]
pub fn keys_to_window(window: &gpui::Window) -> bool {
    if keys_at_window(window) {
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

/// The words of `text` the system's checker does not know in `language`.
/// The system's checker is the Mac's (`NSSpellChecker`); Windows and
/// Linux mark nothing. Asked on the main thread and found off it, by the
/// checker's own request in the background: checked here, word by word
/// with what each would be, a long text held the window at every pause
/// in typing. What a word would be is asked when its menu opens
/// (`spelling_fixes`).
#[cfg(target_os = "macos")]
pub fn spelling(text: &str, language: &str) -> impl std::future::Future<Output = Vec<file_core::check::Issue>> + use<> {
    use file_core::check::{Issue, Kind};
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSSpellChecker, NSTextCheckingOrthographyKey};
    use objc2_foundation::{NSDictionary, NSOrthography, NSRange, NSString, NSTextCheckingResult, NSTextCheckingType};
    // Many blocks are asked about at once (`proof::read`).
    const MOST: usize = 20_000;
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
    let string = NSString::from_str(&file_core::check::latin_of(text, char::len_utf16));
    let orthography = NSOrthography::defaultOrthographyForLanguage(&NSString::from_str(language));
    // SAFETY: the key is AppKit's, and an orthography is what it takes.
    let options: objc2::rc::Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&[unsafe { NSTextCheckingOrthographyKey }], &[orthography.as_ref() as &AnyObject]);
    let length = text.encode_utf16().count();
    let checker = NSSpellChecker::sharedSpellChecker();
    // The language asked for and no other: left to tell the language
    // itself, the checker let a word pass that is one in another of the
    // person's languages ("tres", Spanish, in French). This is the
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

/// An iPhone's and an iPad's (`UITextChecker`) answers on the window's thread
/// alone and at once, so a text is asked about a few lines at a time, and the
/// window has its turn between them.
#[cfg(target_os = "ios")]
pub fn spelling(text: &str, language: &str) -> impl std::future::Future<Output = Vec<file_core::check::Issue>> + use<> {
    use file_core::check::{Issue, Kind};
    use objc2_foundation::{NSRange, NSString};
    use objc2_ui_kit::UITextChecker;
    const PIECE: usize = 1500;
    const TURN: std::time::Duration = std::time::Duration::from_millis(4);
    let (text, language) = (text.to_string(), language.to_string());
    async move {
        let mut found: Vec<Issue> = Vec::new();
        let (mut from, mut begun) = (0, std::time::Instant::now());
        while from < text.len() {
            // To the end of a line, so no word is cut in two.
            let to = text[from..].match_indices('\n').map(|(at, _)| from + at + 1).find(|to| to - from >= PIECE).unwrap_or(text.len());
            let piece = &text[from..to];
            let Some(mtm) = objc2::MainThreadMarker::new() else { return Vec::new() };
            let Some(language) = checker_language(&language, mtm) else { return Vec::new() };
            let (checker, string) = (UITextChecker::new(mtm), NSString::from_str(piece));
            // The checker counts UTF-16 units, and the window bytes.
            let bytes: Vec<usize> = piece.char_indices().flat_map(|(i, c)| std::iter::repeat_n(i, c.len_utf16())).chain([piece.len()]).collect();
            let (length, mut at) = (bytes.len() - 1, 0);
            while at < length {
                let r = checker.rangeOfMisspelledWordInString_range_startingAt_wrap_language(&string, NSRange::new(0, length), at as isize, false, &language);
                if r.length == 0 || r.location >= length {
                    break;
                }
                at = r.location + r.length;
                if let (Some(start), Some(end)) = (bytes.get(r.location), bytes.get(at)) {
                    found.push(Issue { range: from + start..from + end, kind: Kind::Spelling, message: String::new(), fixes: Vec::new(), rule: String::new() });
                }
            }
            from = to;
            if begun.elapsed() > TURN {
                turn().await;
                begun = std::time::Instant::now();
            }
        }
        found
    }
}

/// Everything else that waits for this thread, before what goes on here.
#[cfg(target_os = "ios")]
fn turn() -> impl std::future::Future<Output = ()> {
    let mut waited = false;
    std::future::poll_fn(move |cx| {
        if std::mem::replace(&mut waited, true) {
            return std::task::Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    })
}

/// UIKit's name for a language of the settings' (`es`, `fr`, `de`): its
/// own are a region's (`es_ES`).
#[cfg(target_os = "ios")]
fn checker_language(language: &str, mtm: objc2::MainThreadMarker) -> Option<objc2::rc::Retained<objc2_foundation::NSString>> {
    let known = objc2_ui_kit::UITextChecker::availableLanguages(mtm);
    let fits = |name: &str| name == language || name.strip_prefix(language).is_some_and(|rest| rest.starts_with(['_', '-']));
    known.iter().find(|l| fits(&l.to_string()))
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn spelling(_text: &str, _language: &str) -> impl std::future::Future<Output = Vec<file_core::check::Issue>> + use<> {
    std::future::ready(Vec::new())
}

/// The language some words are in, by its tag, and how sure the system is of it,
/// from 0 to 1. It may be asked on any thread.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn tongue_of(text: &str) -> Option<(String, f32)> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::msg_send;
    use objc2_foundation::NSString;

    #[link(name = "NaturalLanguage", kind = "framework")]
    unsafe extern "C" {}

    // One a thread, asked again: making it is most of what an answer costs.
    thread_local! {
        static TELLING: Option<Retained<AnyObject>> = AnyClass::get(c"NLLanguageRecognizer").map(|class| {
            // SAFETY: the class's own `new`.
            unsafe { msg_send![class, new] }
        });
    }
    let telling = TELLING.with(Clone::clone)?;
    autoreleasepool(|_| {
        // SAFETY: the recognizer's documented methods. It is used by this
        // thread alone, its answer is a dictionary of numbers by tag, or nil.
        unsafe {
            let _: () = msg_send![&*telling, reset];
            let _: () = msg_send![&*telling, processString: &*NSString::from_str(text)];
            let tag: Option<Retained<NSString>> = msg_send![&*telling, dominantLanguage];
            let tag = tag?;
            let sure: Option<Retained<AnyObject>> = msg_send![&*telling, languageHypothesesWithMaximum: 1usize];
            let sure: Option<Retained<AnyObject>> = sure.and_then(|all| msg_send![&*all, objectForKey: &*tag]);
            let sure: f64 = sure.map_or(0., |n| msg_send![&*n, doubleValue]);
            Some((tag.to_string(), sure as f32)).filter(|(tag, _)| tag != "und")
        }
    })
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn tongue_of(text: &str) -> Option<(String, f32)> {
    file_core::tongue::by_short_words(text)
}

/// A language's name in the window's own, by its tag: `Italian`, `意大利语`. None
/// where the system has none for it.
#[cfg(target_os = "macos")]
pub fn tongue_name(tag: &str) -> Option<String> {
    use objc2::rc::Retained;
    use objc2_foundation::{NSLocale, NSString};
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(crate::i18n::lang()));
    // SAFETY: `NSLocale`'s documented method, which answers nil for a tag it does
    // not know.
    let name: Option<Retained<NSString>> = unsafe { objc2::msg_send![&*locale, localizedStringForLocaleIdentifier: &*NSString::from_str(tag)] };
    // Some languages write their languages small, and here it stands by itself.
    let name = name?.to_string();
    let mut letters = name.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

#[cfg(not(target_os = "macos"))]
pub fn tongue_name(_tag: &str) -> Option<String> {
    None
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

#[cfg(target_os = "ios")]
pub fn spelling_fixes(word: &str, language: &str) -> Vec<String> {
    use objc2_foundation::{NSRange, NSString};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return Vec::new() };
    let Some(language) = checker_language(language, mtm) else { return Vec::new() };
    let checker = objc2_ui_kit::UITextChecker::new(mtm);
    let range = NSRange::new(0, word.encode_utf16().count());
    checker.guessesForWordRange_inString_language(range, &NSString::from_str(word), &language).map(|guesses| guesses.iter().take(5).map(|g| g.to_string()).collect()).unwrap_or_default()
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn spelling_fixes(_word: &str, _language: &str) -> Vec<String> {
    Vec::new()
}

/// The person's locale, `en-US`, for the paper a page begins on. Empty where
/// the system does not say.
pub fn locale() -> String {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string();
    #[cfg(not(target_os = "macos"))]
    sys_locale::get_locale().unwrap_or_default()
}

/// A PDF put through the system's printing, with its panel over the window:
/// the person's printers, pages and copies, and Save as PDF. The paper starts
/// as `page`, or as the file's own first page. False when it could not be
/// done.
#[cfg(target_os = "macos")]
pub fn print_pdf(window: &gpui::Window, bytes: &[u8], title: &str, page: Option<(f32, f32)>) -> bool {
    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_app_kit::{NSPrintInfo, NSPrintOperation, NSPrintPanelOptions};
    use objc2_foundation::{NSData, NSSize, NSString};

    #[link(name = "PDFKit", kind = "framework")]
    unsafe extern "C" {}
    /// PDFKit's `kPDFPrintPageScaleToFit`.
    const SCALE_TO_FIT: isize = 1;

    // For a script: how far a print came, with no panel put up.
    if let Some(to) = crate::env("PRINT_TO") {
        return std::fs::write(to, bytes).is_ok();
    }
    let Some(class) = AnyClass::get(c"PDFDocument") else { return false };
    let data = NSData::with_bytes(bytes);
    // SAFETY: `PDFDocument`'s documented initializer, handed the bytes it
    // reads; it answers nil for what it cannot read.
    let document: Option<Retained<AnyObject>> = unsafe {
        let made: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![made, initWithData: &*data]
    };
    let Some(document) = document else { return false };
    let info = NSPrintInfo::sharedPrintInfo();
    // SAFETY: a copy of the shared info, so the person's other printing
    // keeps its own paper.
    let info: Retained<NSPrintInfo> = unsafe { msg_send![&*info, copy] };
    if let Some((w, h)) = page {
        info.setPaperSize(NSSize::new(w as f64, h as f64));
    }
    info.setTopMargin(0.);
    info.setBottomMargin(0.);
    info.setLeftMargin(0.);
    info.setRightMargin(0.);
    info.setHorizontallyCentered(true);
    info.setVerticallyCentered(true);
    // SAFETY: PDFKit's documented call, with its documented arguments.
    let operation: Option<Retained<NSPrintOperation>> = unsafe { msg_send![&*document, printOperationForPrintInfo: &*info, scalingMode: SCALE_TO_FIT, autoRotate: true] };
    let Some(operation) = operation else { return false };
    operation.setJobTitle(Some(&NSString::from_str(title)));
    operation.setShowsPrintPanel(true);
    operation.setShowsProgressPanel(true);
    let panel = operation.printPanel();
    panel.setOptions(NSPrintPanelOptions::ShowsCopies | NSPrintPanelOptions::ShowsPageRange | NSPrintPanelOptions::ShowsPaperSize | NSPrintPanelOptions::ShowsOrientation | NSPrintPanelOptions::ShowsScaling | NSPrintPanelOptions::ShowsPreview);
    match ns_view(window).and_then(|v| v.window()) {
        // SAFETY: no delegate and no selector: the sheet runs and closes by
        // itself, and AppKit holds the operation while it does.
        Some(native) => unsafe { operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&native, None, None, std::ptr::null_mut()) },
        None => {
            operation.runOperation();
        }
    }
    true
}

/// Elsewhere the PDF opens in the system's viewer, which prints it.
#[cfg(not(target_os = "macos"))]
pub fn print_pdf(_window: &gpui::Window, bytes: &[u8], title: &str, _page: Option<(f32, f32)>) -> bool {
    let file = std::env::temp_dir().join(format!("{}.pdf", title.replace(['/', '\\'], "-")));
    if file_core::paths::write_atomic(&file, bytes).is_err() {
        return false;
    }
    open(&file.to_string_lossy());
    true
}

/// Where a finger is on the trackpad, each way from its upper left corner in parts of its height, and whether it still is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finger {
    pub at: (f32, f32),
    pub down: bool,
}

/// What a trackpad drawn on says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fingers {
    Finger(Finger),
    /// A key was pressed: the drawing is over.
    Key,
}

/// The trackpad taken as a sheet to draw on, for as long as this is kept: where the finger is on it is said to who asked, and the pointer stands still, out of sight. Let go of, all is as it was.
#[cfg(target_os = "macos")]
pub struct Trackpad {
    monitor: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
    view: objc2::rc::Retained<objc2_app_kit::NSView>,
    was: usize,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

/// `says` is called on the main thread, in the middle of an event: it is to hand on what it is told and no more.
#[cfg(target_os = "macos")]
pub fn trackpad(window: &gpui::Window, says: impl Fn(Fingers) + 'static) -> Option<Trackpad> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, Message as _};
    use objc2_foundation::{NSPoint, NSSize};
    // `NSTouchTypeMaskIndirect`: a finger on a trackpad.
    const INDIRECT: usize = 1 << 1;
    // `NSTouchPhase`: ended or taken away, and every one there is.
    const OVER: usize = 1 << 3 | 1 << 4;
    const ANY: usize = usize::MAX;
    // `NSEventType`, each a bit of the mask: the keys and what is held with them; the buttons, the moves, the drags and the wheel; and what fingers do.
    const KEYS: u64 = 1 << 10 | 1 << 12;
    const POINTER: u64 = 1 << 1 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 7 | 1 << 22;
    const TOUCHES: u64 = 1 << 18 | 1 << 19 | 1 << 20 | 1 << 29 | 1 << 30 | 1 << 31;
    // ⇧, ⌃, ⌥ and ⌘ in an event's flags: a key held with others says so at its coming up too, and that is no press.
    const HELD: usize = 0b1111 << 17;
    let view = ns_view(window)?;
    // The first finger down draws; a palm or a second one does not.
    let first = std::cell::Cell::new(None::<usize>);
    let heard = block2::RcBlock::new(move |event: std::ptr::NonNull<AnyObject>| -> *mut AnyObject {
        // SAFETY: the monitor hands a live `NSEvent` on the main thread, and each message is one that kind of event answers.
        unsafe {
            let event = event.as_ref();
            let kind: usize = msg_send![event, type];
            if 1u64 << kind & KEYS != 0 {
                let held: usize = msg_send![event, modifierFlags];
                if kind == 10 || held & HELD != 0 {
                    says(Fingers::Key);
                }
                return std::ptr::null_mut();
            }
            if 1u64 << kind & TOUCHES == 0 {
                return std::ptr::null_mut();
            }
            let touches: Option<Retained<AnyObject>> = msg_send![event, touchesMatchingPhase: ANY, inView: std::ptr::null::<AnyObject>()];
            let all: Option<Retained<AnyObject>> = touches.and_then(|t| msg_send![&*t, allObjects]);
            let Some(all) = all else { return std::ptr::null_mut() };
            let count: usize = msg_send![&*all, count];
            for n in 0..count {
                let touch: Retained<AnyObject> = msg_send![&*all, objectAtIndex: n];
                let who: Retained<AnyObject> = msg_send![&*touch, identity];
                let who: usize = msg_send![&*who, hash];
                let phase: usize = msg_send![&*touch, phase];
                let resting: bool = msg_send![&*touch, isResting];
                let over = phase & OVER != 0;
                if first.get().is_none() && !over && !resting {
                    first.set(Some(who));
                }
                if first.get() != Some(who) {
                    continue;
                }
                let at: NSPoint = msg_send![&*touch, normalizedPosition];
                let size: NSSize = msg_send![&*touch, deviceSize];
                let shape = if size.height > 1. { size.width / size.height } else { 1.6 };
                says(Fingers::Finger(Finger { at: ((at.x * shape) as f32, (1. - at.y) as f32), down: !over }));
                if over {
                    first.set(None);
                }
            }
        }
        std::ptr::null_mut()
    });
    // SAFETY: AppKit's own monitor with the block it asks for, and what the view and the pointer are told is undone as this is let go of. On the main thread, where a window is drawn.
    unsafe {
        let monitor: Option<Retained<AnyObject>> = msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: KEYS | POINTER | TOUCHES, handler: &*heard];
        let monitor = Some(monitor?);
        let was: usize = msg_send![view, allowedTouchTypes];
        let _: () = msg_send![view, setAllowedTouchTypes: was | INDIRECT];
        CGAssociateMouseAndMouseCursorPosition(0);
        let _: () = msg_send![class!(NSCursor), hide];
        Some(Trackpad { monitor, view: view.retain(), was })
    }
}

#[cfg(target_os = "macos")]
impl Drop for Trackpad {
    fn drop(&mut self) {
        // SAFETY: the monitor is the one that was put up, taken down once.
        unsafe {
            if let Some(monitor) = self.monitor.take() {
                let _: () = objc2::msg_send![objc2::class!(NSEvent), removeMonitor: &*monitor];
            }
            let _: () = objc2::msg_send![&*self.view, setAllowedTouchTypes: self.was];
            CGAssociateMouseAndMouseCursorPosition(1);
            let _: () = objc2::msg_send![objc2::class!(NSCursor), unhide];
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub struct Trackpad;

/// No other system says where a finger is on its trackpad.
#[cfg(not(target_os = "macos"))]
pub fn trackpad(_window: &gpui::Window, _says: impl Fn(Fingers) + 'static) -> Option<Trackpad> {
    None
}

#[cfg(target_os = "macos")]
thread_local! {
    /// The voice that reads aloud, made as it is first asked for.
    static VOICE: std::cell::RefCell<Option<objc2::rc::Retained<objc2::runtime::AnyObject>>> = const { std::cell::RefCell::new(None) };
}

/// Whether this run makes no sound: one a script drives (`<APP>_GO`), or that takes a picture of itself (`<APP>_SHOT`). A probe that pressed every tool read a report aloud in the night (December 29, 2026). `FILE_VIEW_SOUND` lets it be heard.
pub fn silent() -> bool {
    static SILENT: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let driven = |name: &str| name.ends_with("_GO") || name.ends_with("_SHOT");
        std::env::var_os("FILE_VIEW_SOUND").is_none() && std::env::vars_os().any(|(name, _)| name.to_str().is_some_and(driven))
    });
    *SILENT
}

/// Words read aloud by the voice the person has the system speak with; what was being read stops, and with no words that is all. On the main thread.
#[cfg(target_os = "macos")]
pub fn speak(words: &str) {
    use objc2::{class, msg_send};
    VOICE.with(|v| {
        let mut v = v.borrow_mut();
        if v.is_none() && !words.is_empty() {
            // SAFETY: AppKit's own class, there on every Mac.
            *v = unsafe { msg_send![class!(NSSpeechSynthesizer), new] };
            if let Some(voice) = v.as_ref().filter(|_| silent()) {
                // SAFETY: the synthesizer just made.
                let _: () = unsafe { msg_send![&**voice, setVolume: 0f32] };
            }
        }
        let Some(voice) = &*v else { return };
        // SAFETY: the synthesizer made above, used on the thread it was made on.
        unsafe {
            let _: () = msg_send![&**voice, stopSpeaking];
            if !words.is_empty() {
                let _: bool = msg_send![&**voice, startSpeakingString: &*objc2_foundation::NSString::from_str(words)];
            }
        }
    });
}

/// Whether something is being read aloud.
#[cfg(target_os = "macos")]
pub fn speaking() -> bool {
    // SAFETY: as above.
    VOICE.with(|v| v.borrow().as_ref().is_some_and(|voice| unsafe { objc2::msg_send![&**voice, isSpeaking] }))
}

#[cfg(not(target_os = "macos"))]
pub fn speak(_words: &str) {}

#[cfg(not(target_os = "macos"))]
pub fn speaking() -> bool {
    false
}

/// How the person has the system draw captions, for whatever writes what is said: the letters' color and face and how large they are beside the usual, and the ground under them.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionLook {
    pub ink: gpui::Hsla,
    pub ground: gpui::Hsla,
    pub size: f32,
    pub face: Option<gpui::SharedString>,
}

impl Default for CaptionLook {
    fn default() -> Self {
        CaptionLook { ink: gpui::white(), ground: gpui::black().opacity(0.72), size: 1., face: None }
    }
}

#[cfg(target_os = "macos")]
pub fn caption_look() -> CaptionLook {
    use std::ffi::c_void;
    #[link(name = "MediaAccessibility", kind = "framework")]
    extern "C" {
        fn MACaptionAppearanceCopyForegroundColor(domain: isize, behavior: *mut isize) -> *const c_void;
        fn MACaptionAppearanceCopyBackgroundColor(domain: isize, behavior: *mut isize) -> *const c_void;
        fn MACaptionAppearanceGetForegroundOpacity(domain: isize, behavior: *mut isize) -> f64;
        fn MACaptionAppearanceGetBackgroundOpacity(domain: isize, behavior: *mut isize) -> f64;
        fn MACaptionAppearanceGetRelativeCharacterSize(domain: isize, behavior: *mut isize) -> f64;
        fn MACaptionAppearanceCopyFontDescriptorForStyle(domain: isize, behavior: *mut isize, style: isize) -> *const c_void;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorGetNumberOfComponents(color: *const c_void) -> usize;
        fn CGColorGetComponents(color: *const c_void) -> *const f64;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(of: *mut c_void);
    }
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        static kCTFontFamilyNameAttribute: *const c_void;
        fn CTFontDescriptorCopyAttribute(of: *const c_void, what: *const c_void) -> *const c_void;
    }
    /// The person's own setting, over the system's.
    const USER: isize = 1;
    let none = std::ptr::null_mut();
    // SAFETY: each `Copy` gives one to be let go, or nothing, and the components live as long as their color.
    let color = |of: *const c_void, there: f64| -> Option<gpui::Hsla> {
        if of.is_null() {
            return None;
        }
        let all = unsafe { std::slice::from_raw_parts(CGColorGetComponents(of), CGColorGetNumberOfComponents(of)) }.to_vec();
        unsafe { CFRelease(of.cast_mut()) };
        let (r, g, b) = match all[..] {
            [v] | [v, _] => (v, v, v),
            [r, g, b, ..] => (r, g, b),
            _ => return None,
        };
        Some(gpui::Rgba { r: r as f32, g: g as f32, b: b as f32, a: there as f32 }.into())
    };
    let plain = CaptionLook::default();
    // SAFETY: the framework's own functions, which take no behavior where none is asked for.
    unsafe {
        let ink = color(MACaptionAppearanceCopyForegroundColor(USER, none), MACaptionAppearanceGetForegroundOpacity(USER, none));
        let ground = color(MACaptionAppearanceCopyBackgroundColor(USER, none), MACaptionAppearanceGetBackgroundOpacity(USER, none));
        let size = MACaptionAppearanceGetRelativeCharacterSize(USER, none) as f32;
        let face = MACaptionAppearanceCopyFontDescriptorForStyle(USER, none, 0);
        let family = (!face.is_null()).then(|| {
            // A name of the system's is a string of ours as it is, and this one is ours to let go.
            let name = CTFontDescriptorCopyAttribute(face, kCTFontFamilyNameAttribute);
            CFRelease(face.cast_mut());
            objc2::rc::Retained::from_raw(name.cast_mut().cast::<objc2_foundation::NSString>()).map(|n| n.to_string())
        });
        let family = family.flatten();
        CaptionLook {
            ink: ink.unwrap_or(plain.ink),
            // Letters with nothing under them cannot be read over a slide.
            ground: ground.filter(|g| g.a > 0.05).unwrap_or(plain.ground),
            size: if size.is_finite() && size > 0. { size.clamp(0.5, 3.) } else { 1. },
            // The system's own faces have names that no list of faces has.
            face: family.filter(|f| !f.starts_with('.')).map(Into::into),
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn caption_look() -> CaptionLook {
    CaptionLook::default()
}

/// A collection of faces of Font Book's: its name as the system says it, its families, and whether it is of every face with letters of one width.
pub struct FontSet {
    pub name: String,
    pub families: Vec<String>,
    pub fixed: bool,
}

/// The machine's collections and the person's own, as they are now: Font Book may have changed one since. On the main thread.
#[cfg(target_os = "macos")]
pub fn font_sets() -> Vec<FontSet> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSString};
    let class = objc2::class!(NSFontCollection);
    /// What the system calls letters of one width, among a face's traits.
    const FIXED: u32 = 1 << 10;
    // SAFETY: AppKit's own class and what it answers with: names, a collection, its descriptors, and of each its family and its traits.
    unsafe {
        let names: Option<Retained<NSArray<NSString>>> = objc2::msg_send![class, allFontCollectionNames];
        let (family, traits) = (NSString::from_str("NSFontFamilyAttribute"), NSString::from_str("NSCTFontTraitsAttribute"));
        let mut sets = Vec::new();
        for name in names.iter().flat_map(|n| n.iter()) {
            // All of them, the recent and the favorites are the system's own lists.
            if name.to_string().starts_with("com.apple.") {
                continue;
            }
            let set: Option<Retained<AnyObject>> = objc2::msg_send![class, fontCollectionWithName: &*name];
            let Some(set) = set else { continue };
            let faces: Option<Retained<NSArray<AnyObject>>> = objc2::msg_send![&*set, matchingDescriptors];
            let asked: Option<Retained<NSArray<AnyObject>>> = objc2::msg_send![&*set, queryDescriptors];
            let fixed = asked.iter().flat_map(|a| a.iter()).any(|one| {
                let attributes: Option<Retained<AnyObject>> = objc2::msg_send![&*one, fontAttributes];
                let named: Option<Retained<AnyObject>> = attributes.as_ref().and_then(|a| objc2::msg_send![&**a, objectForKey: &*family]);
                let of: Option<Retained<AnyObject>> = attributes.as_ref().and_then(|a| objc2::msg_send![&**a, objectForKey: &*traits]);
                let symbolic: Option<Retained<objc2_foundation::NSNumber>> = of.and_then(|of| objc2::msg_send![&*of, objectForKey: &*NSString::from_str("NSCTFontSymbolicTrait")]);
                named.is_none() && symbolic.is_some_and(|s| s.unsignedIntValue() == FIXED)
            });
            let mut families: Vec<String> = Vec::new();
            for face in faces.iter().flat_map(|f| f.iter()) {
                let family: Option<Retained<NSString>> = objc2::msg_send![&*face, objectForKey: &*family];
                families.extend(family.map(|f| f.to_string()));
            }
            families.sort();
            families.dedup();
            sets.push(FontSet { name: name.to_string(), families, fixed });
        }
        sets
    }
}

#[cfg(not(target_os = "macos"))]
pub fn font_sets() -> Vec<FontSet> {
    Vec::new()
}

/// The languages the system is set to, by their tags, the first first. The window may be in another: an app given a language of its own is told of that one alone where it asks for the person's.
pub fn languages() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSArray, NSLocale, NSString, NSUserDefaults};
        let system = NSUserDefaults::standardUserDefaults().persistentDomainForName(&NSString::from_str("NSGlobalDomain"));
        let all = system.and_then(|of| of.objectForKey(&NSString::from_str("AppleLanguages"))).and_then(|all| all.downcast::<NSArray>().ok());
        let all: Vec<String> = all.iter().flat_map(|all| all.iter()).filter_map(|l| l.downcast::<NSString>().ok().map(|l| l.to_string())).collect();
        if all.is_empty() { NSLocale::preferredLanguages().iter().map(|l| l.to_string()).collect() } else { all }
    }
    #[cfg(not(target_os = "macos"))]
    vec![a_language(&locale()).to_string()]
}

/// A system set up with no language of its own calls it C or POSIX (Ubuntu's
/// `C.UTF-8`), whose words are English: shown as it is, the spelling's
/// language read "C".
#[cfg(any(test, not(target_os = "macos")))]
fn a_language(locale: &str) -> &str {
    match locale.split(['.', '_', '-', '@']).next() {
        Some("C" | "POSIX" | "") | None => "en-US",
        _ => locale,
    }
}

#[cfg(test)]
mod languages_told {
    #[test]
    fn a_system_of_no_language_is_in_english() {
        for (of, is) in [("C.UTF-8", "en-US"), ("C", "en-US"), ("POSIX", "en-US"), ("", "en-US"), ("en_AU.UTF-8", "en_AU.UTF-8"), ("zh-Hans-CN", "zh-Hans-CN"), ("ca-ES", "ca-ES")] {
            assert_eq!(super::a_language(of), is);
        }
    }
}
