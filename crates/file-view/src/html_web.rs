//! An HTML file shown by the system's own web view (WKWebView on a Mac,
//! WebView2 on Windows), set in the file's pane as a child of the window:
//! the page as a browser has it, scripts and all. A page that lays
//! itself out by script is nothing without one, and no engine of our own
//! runs them.
//!
//! On a Mac the view stands under what the window draws, which is left
//! open where the page shows (gpui's `NativeView`): a card, a menu and the
//! find stand over it as over anything else. On Windows it is drawn over
//! whatever gpui draws where it stands, so the window hides it while
//! anything of its own is open over the pane (`Pane::html_web_sync`).
//!
//! A page's files come through a scheme of ours and not `file:`, so the
//! page reads the session's folder and nothing else on the disk. What it
//! asks of the network it gets, as in a browser.
//!
//! A video or a sound in a page is read a range at a time, as its player
//! asks. A page of ours that holds the player alone (`Page::Media`) is kept
//! for the files that hold a video; no file opens as one.
//!
//! Linux has no web view that can be set in a gpui window (WebKitGTK
//! wants a GTK one), so there `open` gives none and the page is drawn by
//! Blitz (`html_shot.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Bounds, NativeView, Pixels, Window};

/// The scheme the page's own files are asked for under.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) const SCHEME: &str = "studiofile";

/// Where a file is, as the web view is told it. WebView2 has no schemes
/// of its own making and is given them as hosts.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn url_of(file: &Path) -> String {
    let mut path = String::new();
    for part in file.to_string_lossy().replace('\\', "/").split('/') {
        if !path.is_empty() || part.is_empty() {
            path.push('/');
        }
        for b in part.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => path.push(b as char),
                _ => path.push_str(&format!("%{b:02X}")),
            }
        }
    }
    let path = path.trim_start_matches('/');
    if cfg!(target_os = "windows") { format!("http://{SCHEME}.localhost/{path}") } else { format!("{SCHEME}://localhost/{path}") }
}

/// The file a request's path names: its escapes undone, and on Windows
/// the slash before the drive taken off.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn file_of(path: &str) -> PathBuf {
    let bytes = path.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push(hi * 16 + lo);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&out).into_owned();
    if cfg!(target_os = "windows") { PathBuf::from(text.trim_start_matches('/')) } else { PathBuf::from(text) }
}

/// A page's type with its encoding as the page has it: the one its own
/// `<meta charset>` names, else UTF-8 where it reads as UTF-8. A header
/// that named UTF-8 always would win over a Windows-1252 page's own word.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn page_mime(file: &Path, bytes: &[u8]) -> &'static str {
    let mime = mime_of(file);
    if !mime.starts_with("text/html") {
        return mime;
    }
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("xhtml")) && is_xhtml(bytes) {
        return "application/xhtml+xml";
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    let declared = head.contains("charset=") || head.contains("charset =");
    if !declared && std::str::from_utf8(bytes).is_ok() { "text/html; charset=utf-8" } else { "text/html" }
}

/// Whether a page is XHTML an XML parser takes whole. Read as HTML, what
/// ends itself there does not (`<script src="a.js"/>`), and the rest of the
/// page was the script's words: nothing showed. One that is not well formed
/// is read as HTML, which draws what it can where XML draws an error.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn is_xhtml(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(text.trim_start_matches('\u{FEFF}'), options).is_ok_and(|doc| doc.root_element().has_tag_name(("http://www.w3.org/1999/xhtml", "html")))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn mime_of(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" | "xhtml" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "aif" | "aiff" => "audio/aiff",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

/// Whether a file is a video (`Some(true)`) or a sound (`Some(false)`)
/// the system's player is given: what WKWebView and WebView2 both play.
#[allow(dead_code)] // Kept for media in a file: nothing calls it now.
pub fn media_kind(file: &Path) -> Option<bool> {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "mp4" | "m4v" | "mov" | "webm" | "ogv" => Some(true),
        "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "oga" | "opus" | "aif" | "aiff" => Some(false),
        _ => None,
    }
}

/// How a file is shown: as its own page, or as a video or a sound in a
/// page of ours with the player on the pane's own ground (as hex).
#[derive(Clone, PartialEq)]
pub enum Page {
    File,
    #[allow(dead_code)] // Kept for media in a file: nothing asks for it now.
    Media { video: bool, ground: String },
}

/// The address the view is given for a file shown as `page`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn page_url(file: &Path, page: &Page) -> String {
    match page {
        Page::File => url_of(file),
        Page::Media { video, ground } => format!("{}?play={}&ground={ground}", url_of(file), if *video { "video" } else { "audio" }),
    }
}

/// The page that holds the player: the file in the middle, as large as
/// the pane lets it be, on the pane's ground.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn player_page(src: &str, video: bool, ground: &str) -> Vec<u8> {
    let ground: String = ground.chars().filter(|c| c.is_ascii_hexdigit()).take(8).collect();
    // A video shows its first frame before it plays: WebKit paints none
    // for a video only its metadata is read of, and the pane was a play
    // button on the ground.
    let player = if video { format!(r#"<video src="{src}#t=0.001" controls playsinline preload="auto"></video>"#) } else { format!(r#"<audio src="{src}" controls preload="metadata"></audio>"#) };
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>html,body{{margin:0;height:100%;background:#{ground};}}body{{display:flex;align-items:center;justify-content:center;}}video{{max-width:100%;max-height:100%;}}audio{{width:min(520px,88%);}}</style></head><body>{player}</body></html>"#
    )
    .into_bytes()
}

/// The bytes a `Range` header asks for (`bytes=a-b`, `bytes=a-`,
/// `bytes=-n`), held to the file's length; None for the whole file.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn range_of(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
    /// The most one answer holds of a range left open at its end: a player
    /// asks again for what follows.
    const STEP: u64 = 4 << 20;
    let spec = header?.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (from, to) = match (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok()) {
        (Some(a), Some(b)) => (a, b.min(len.saturating_sub(1))),
        (Some(a), None) => (a, (a + STEP - 1).min(len.saturating_sub(1))),
        (None, Some(n)) => (len.saturating_sub(n), len.saturating_sub(1)),
        (None, None) => return None,
    };
    (from <= to && from < len).then_some((from, to))
}

/// A right click in the page, as `html_menu.js` tells it: where, from the
/// view's top left, the words selected, the link and the picture under it,
/// and whether it is in a field.
#[derive(serde::Deserialize, Debug, PartialEq)]
pub struct Pressed {
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub words: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub writes: bool,
}

impl Pressed {
    /// The page's own scripts can say anything here: what is no press is
    /// nothing.
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    fn read(said: &str) -> Option<Pressed> {
        let said: serde_json::Value = serde_json::from_str(said).ok()?;
        said.get("menu")?;
        serde_json::from_value::<Pressed>(said).ok().filter(|p| p.x.is_finite() && p.y.is_finite())
    }

    /// The picture's file, where it is one of this machine's.
    pub fn picture(&self) -> Option<PathBuf> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let ours = if cfg!(target_os = "windows") { format!("http://{SCHEME}.localhost") } else { format!("{SCHEME}://localhost") };
            let path = self.image.strip_prefix(&ours)?;
            Some(file_of(path.split(['?', '#']).next().unwrap_or(path)))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        None
    }
}

/// What a page tells the app.
#[derive(Debug, PartialEq)]
pub enum Said {
    Press(Pressed),
    /// How many of the words looked for it has, and which is gone to.
    Found { total: usize, at: usize },
    /// A pinch or the wheel with the zoom's key held, as `magnet.rs` counts.
    Zoom(f32),
    /// It has just been read, anew or for the first time.
    Ready,
}

impl Said {
    /// The page's own scripts can say anything here: what is none of these
    /// is nothing.
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    fn read(said: &str) -> Option<Said> {
        if let Some(press) = Pressed::read(said) {
            return Some(Said::Press(press));
        }
        let said: serde_json::Value = serde_json::from_str(said).ok()?;
        if let Some(found) = said.get("found") {
            let n = |key: &str| found.get(key)?.as_u64().map(|n| n as usize);
            return Some(Said::Found { total: n("total")?, at: n("at")? });
        }
        if let Some(by) = said.get("zoom") {
            return by.as_f64().map(|by| by as f32).filter(|by| by.is_finite()).map(Said::Zoom);
        }
        said.get("ready").is_some().then_some(Said::Ready)
    }
}

/// The web view with a page in it: which file, how it is shown, and as
/// of when.
pub struct Web {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    view: std::rc::Rc<wry::WebView>,
    /// Its place under what the window draws, where the system has that. Let go of before the view is put anywhere else.
    under: Option<NativeView>,
    pub file: PathBuf,
    pub page: Page,
    pub mtime: Option<std::time::SystemTime>,
    placed: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Whether the page was told the window is dark.
    dark: Option<bool>,
    shown: bool,
    /// A picture of the page as it was on the screen, standing in its
    /// place while the window draws over it (`shoot`), and whether one
    /// was tried since the window last left the page alone.
    still: Option<(Arc<gpui::RenderImage>, Bounds<Pixels>)>,
    shot: bool,
}

impl Web {
    /// A web view in `window` showing `file`, which reads files under
    /// `root` and no others. None where the system has none to give.
    /// `told` hears what the page says.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn open(window: &mut Window, cx: &mut App, file: &Path, page: Page, mtime: Option<std::time::SystemTime>, root: &Path, told: impl Fn(Said) + 'static) -> Option<Web> {
        use std::borrow::Cow;
        use std::io::{Read as _, Seek as _};
        use wry::http::Response;
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let answer = |status: u16, kind: &str, body: Vec<u8>| Response::builder().status(status).header("Content-Type", kind).header("Cache-Control", "no-store").body(Cow::Owned(body)).unwrap_or_else(|_| Response::new(Cow::Owned(Vec::new())));
        let ours = if cfg!(target_os = "windows") { format!("http://{SCHEME}.localhost/") } else { format!("{SCHEME}://") };
        let view = wry::WebViewBuilder::new()
            .with_custom_protocol(SCHEME.to_string(), move |_, request| {
                let file = file_of(request.uri().path());
                // Under the session's folder, links followed: a page is
                // not handed the rest of the disk.
                let Some(real) = file.canonicalize().ok().filter(|real| real.starts_with(&root)) else { return answer(404, "text/plain", Vec::new()) };
                // A video or a sound: the page that plays it.
                let query = request.uri().query().unwrap_or("");
                let field = |name: &str| query.split('&').find_map(|kv| kv.strip_prefix(name).and_then(|v| v.strip_prefix('=')));
                if let Some(kind) = field("play") {
                    return answer(200, "text/html; charset=utf-8", player_page(&url_of(&file), kind == "video", field("ground").unwrap_or("000000")));
                }
                // A range of it, as a player asks: what it asks for and no
                // more is read, so a long video is never read whole.
                let Ok(mut f) = std::fs::File::open(&real) else { return answer(404, "text/plain", Vec::new()) };
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                let asked = request.headers().get("Range").and_then(|v| v.to_str().ok());
                match range_of(asked, len) {
                    Some((from, to)) => {
                        let mut bytes = vec![0; (to - from + 1) as usize];
                        if f.seek(std::io::SeekFrom::Start(from)).is_err() || f.read_exact(&mut bytes).is_err() {
                            return answer(416, "text/plain", Vec::new());
                        }
                        Response::builder()
                            .status(206)
                            .header("Content-Type", mime_of(&real))
                            .header("Accept-Ranges", "bytes")
                            .header("Content-Range", format!("bytes {from}-{to}/{len}"))
                            .header("Content-Length", bytes.len().to_string())
                            .header("Cache-Control", "no-store")
                            .body(Cow::Owned(bytes))
                            .unwrap_or_else(|_| Response::new(Cow::Owned(Vec::new())))
                    }
                    None => {
                        let mut bytes = Vec::new();
                        match f.read_to_end(&mut bytes) {
                            Ok(_) => answer(200, page_mime(&real, &bytes), bytes),
                            Err(_) => answer(404, "text/plain", Vec::new()),
                        }
                    }
                }
            })
            // A link out of the page's own files is the system
            // browser's; the pane stays on the file.
            .with_navigation_handler({
                let ours = ours.clone();
                move |url| {
                    if url.starts_with(&ours) || url.starts_with("about:") || url.starts_with("data:") || url.starts_with("blob:") {
                        return true;
                    }
                    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                        let _ = opener::open(&url);
                    }
                    false
                }
            })
            .with_new_window_req_handler(|url, _| {
                if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                    let _ = opener::open(&url);
                }
                wry::NewWindowResponse::Deny
            })
            .with_initialization_script_for_main_only(include_str!("html_menu.js"), false)
            .with_initialization_script_for_main_only(include_str!("html_page.js"), false)
            .with_initialization_script_for_main_only(cursors::for_web(), false)
            .with_ipc_handler(move |said| {
                if let Some(said) = Said::read(said.body()) {
                    told(said);
                }
            })
            .with_focused(false)
            .with_visible(false)
            .with_url(page_url(file, &page))
            .build_as_child(&*window)
            .ok()?;
        let under = Self::put_under(&view, window, cx);
        Some(Web { view: std::rc::Rc::new(view), under, file: file.to_path_buf(), page, mtime, placed: Default::default(), dark: None, shown: false, still: None, shot: false })
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub fn open(_: &mut Window, _: &mut App, _: &Path, _: Page, _: Option<std::time::SystemTime>, _: &Path, _: impl Fn(Said) + 'static) -> Option<Web> {
        None
    }

    /// The view given its place under what the window draws. None where the system has none, and the view stands over it all.
    #[cfg(target_os = "macos")]
    fn put_under(view: &wry::WebView, window: &mut Window, cx: &mut App) -> Option<NativeView> {
        use wry::WebViewExtMacOS as _;
        let own = view.webview();
        own.removeFromSuperview();
        // Whether it shows is said by the view it is put in.
        let _ = view.set_visible(true);
        let at = std::ptr::NonNull::new(objc2::rc::Retained::as_ptr(&own) as *mut std::ffi::c_void)?;
        // SAFETY: a live `NSView` that was just taken out of the window, and is nowhere else until the handle is let go of (`move_to`).
        unsafe { NativeView::new(at, window, cx) }.ok()
    }

    #[cfg(target_os = "windows")]
    fn put_under(_: &wry::WebView, _: &mut Window, _: &mut App) -> Option<NativeView> {
        None
    }

    /// What stands where the page shows, in a window that draws over it.
    pub fn under(&self) -> Option<NativeView> {
        self.under.clone()
    }

    /// Another file, the same one shown another way, or as it is now on
    /// the disk: read again where it stands then, as a browser does.
    pub fn load(&mut self, file: &Path, page: Page, mtime: Option<std::time::SystemTime>) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let url = page_url(file, &page);
            let here = self.view.url().is_ok_and(|now| now.split('#').next() == Some(url.as_str()));
            let _ = if here && self.file == file { self.view.reload() } else { self.view.load_url(&url) };
        }
        self.file = file.to_path_buf();
        self.page = page;
        self.mtime = mtime;
    }

    /// The page as it stands, scrolled and written in, put in another window:
    /// out of sight until the pane there says where it goes.
    pub fn move_to(&mut self, window: &mut Window, cx: &mut App) {
        #[cfg(target_os = "macos")]
        {
            // The other window lets it go first.
            self.under = None;
            self.under = Self::put_under(&self.view, window, cx);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
        #[cfg(target_os = "windows")]
        {
            use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use wry::WebViewExtWindows as _;
            if let Some(RawWindowHandle::Win32(home)) = HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()) {
                let _ = self.view.reparent(home.hwnd.get());
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = window;
        self.placed.set(None);
    }

    /// What puts it where the pane has its room, to be called as the
    /// pane is laid out: in that same frame, so it does not trail the
    /// pane by one.
    pub fn placer(&self) -> impl Fn(Bounds<Pixels>) + 'static {
        let placed = self.placed.clone();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let view = self.view.clone();
        // Under what the window draws it is placed with it.
        let under = self.under.is_some();
        move |at| {
            if placed.replace(Some(at)) == Some(at) || under {
                return;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                use wry::dpi::{LogicalPosition, LogicalSize};
                let _ = view.set_bounds(wry::Rect {
                    position: LogicalPosition::new(f32::from(at.origin.x) as f64, f32::from(at.origin.y) as f64).into(),
                    size: LogicalSize::new(f32::from(at.size.width).max(1.) as f64, f32::from(at.size.height).max(1.) as f64).into(),
                });
            }
        }
    }

    /// Where a place in the page is in the window, the page drawn `size`
    /// times as large.
    pub fn spot(&self, x: f32, y: f32, size: f32) -> gpui::Point<Pixels> {
        let at = self.placed.get().unwrap_or_default();
        at.origin + gpui::point(gpui::px(x * size), gpui::px(y * size))
    }

    /// The page drawn this many times as large.
    pub fn zoom(&self, size: f32) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.view.zoom(size as f64);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = size;
    }

    /// The words found in the page and marked, none for none. It answers
    /// with `Said::Found`.
    pub fn find(&self, words: &str) {
        self.run(&if words.trim().is_empty() { "window.__appPage?.clear()".to_string() } else { format!("window.__appPage?.find({})", serde_json::json!(words)) });
    }

    /// To the next of the words found, or the one before.
    pub fn find_step(&self, by: i64) {
        self.run(&format!("window.__appPage?.step({by})"));
    }

    fn run(&self, script: &str) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.view.evaluate_script(script);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = script;
    }

    /// One of the page's editing commands, on what is selected in it or in
    /// its field. The words pasted are this machine's clipboard's: a page
    /// is not let read it.
    pub fn edit(&self, what: &str, words: Option<&str>) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.view.evaluate_script(&format!("document.execCommand({}, false, {})", serde_json::json!(what), serde_json::json!(words)));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (what, words);
    }

    /// A right click at a place in the page, as its scripts see one.
    pub fn press_right(&self, x: f32, y: f32) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.view.evaluate_script(&format!("document.elementFromPoint({x},{y})?.dispatchEvent(new MouseEvent('contextmenu', {{bubbles: true, cancelable: true, composed: true, clientX: {x}, clientY: {y}}}))"));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (x, y);
    }

    /// Where it stands in the window, while it is seen.
    pub fn placed_at(&self) -> Option<Bounds<Pixels>> {
        self.placed.get().filter(|_| self.shown)
    }

    /// Whether it has been put anywhere yet.
    pub fn is_placed(&self) -> bool {
        self.placed.get().is_some_and(|at| at.size.width > gpui::px(2.) && at.size.height > gpui::px(2.))
    }

    /// Takes a picture of the page as it is on the screen now: its
    /// pixels, copied out of the window's own last frame, so the page is
    /// not drawn again for it and the picture is what was there, blurs
    /// and all. Tried once until `let_go`. WebKit's own snapshot draws
    /// the page anew, and that drawing stood off its place and left out
    /// what a backdrop filter blurs. A Mac's alone: on Windows the page
    /// is put out of sight with nothing in its place.
    pub fn shoot(&mut self, window: &Window) {
        if self.shot {
            return;
        }
        self.shot = true;
        #[cfg(target_os = "macos")]
        if let Some(at) = self.placed.get() {
            self.still = window_part(window, at, 1.);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    }

    /// The picture, while there is one, and where in the room it goes:
    /// on the whole pixels it was taken from, which reach past the room
    /// where the room's edges fall between two.
    pub fn still(&self) -> Option<(Arc<gpui::RenderImage>, Bounds<Pixels>)> {
        let (image, at) = self.still.clone()?;
        let room = self.placed.get()?;
        Some((image, Bounds::new(at.origin - room.origin, at.size)))
    }

    /// Whether a picture was tried.
    pub fn shot(&self) -> bool {
        self.shot
    }

    /// The picture let go, to be dropped from the window's sprites; the
    /// next cover takes a new one.
    pub fn let_go(&mut self) -> Option<Arc<gpui::RenderImage>> {
        self.shot = false;
        self.still.take().map(|(image, _)| image)
    }

    /// The page is in the window's appearance, light or dark, which may be
    /// another than the system's: a page with colors for both
    /// (`prefers-color-scheme`) and the player go by it. Asked at every draw.
    pub fn look(&mut self, dark: bool) {
        if self.dark.replace(dark) == Some(dark) {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            use objc2::runtime::AnyObject;
            use objc2::{class, msg_send};
            use objc2_foundation::NSString;
            use wry::WebViewExtMacOS as _;
            let view = self.view.webview();
            let name = NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
            // SAFETY: AppKit's own class and its views' own property, on the
            // main thread, where a web view is made.
            unsafe {
                let look: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: &*name];
                let _: () = msg_send![&*view, setAppearance: look];
            }
        }
        #[cfg(target_os = "windows")]
        {
            use wry::WebViewExtWindows as _;
            let _ = self.view.set_theme(if dark { wry::Theme::Dark } else { wry::Theme::Light });
        }
    }

    /// Whether the page is showing.
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Shown, or put out of sight while the window draws over the pane.
    pub fn show(&mut self, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            if self.under.is_some() {
                return;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            let _ = self.view.set_visible(shown);
        }
    }
}

/// The part `at` of the window, in its points, as it is on the screen,
/// and where in the window that picture stands: `at` widened to whole
/// points, so drawn there each pixel is back on the one it came from. The
/// window server takes a part's place in whole points: a part at 306.5
/// came from 306 with its width kept, and the picture drawn at 306.5
/// stood a pixel to the right, the pane's edge doubled beside it.
/// The part is
/// that part of the window's last frame from the window server, which a
/// process may take of a window of its own without being let record the
/// screen (`sys::shoot_window`); the part alone, since the whole window
/// took 30 ms. Drawn by Core Graphics into
/// sRGB in gpui's order of bytes (blue, green, red, alpha). The window
/// server's picture is in the display's colors; read as sRGB, the page
/// came out warmer than it was.
/// `small` is how large the picture is to be, for one that is looked at
/// smaller than what it is of: 1 for each of the screen's pixels.
#[cfg(target_os = "macos")]
pub fn window_part(window: &Window, at: Bounds<Pixels>, small: f64) -> Option<(Arc<gpui::RenderImage>, Bounds<Pixels>)> {
    use std::ffi::{c_char, c_void};

    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    type Capture = unsafe extern "C" fn(Rect, u32, u32, u32) -> *mut c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: *const c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn CGImageGetWidth(image: *mut c_void) -> usize;
        fn CGImageGetHeight(image: *mut c_void) -> usize;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> Rect;
        fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut c_void;
        fn CGContextSetInterpolationQuality(context: *mut c_void, quality: i32);
        fn CGContextDrawImage(context: *mut c_void, rect: Rect, image: *mut c_void);
        fn CFRelease(obj: *mut c_void);
    }

    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return None };
    let view = unsafe { (handle.ns_view.as_ptr() as *const NSView).as_ref() }?;
    let ns_window = view.window()?;
    let number = ns_window.windowNumber();
    let frame = ns_window.frame();
    let (x0, y0) = ((f32::from(at.origin.x) as f64).floor(), (f32::from(at.origin.y) as f64).floor());
    let (x1, y1) = ((f32::from(at.right()) as f64).ceil(), (f32::from(at.bottom()) as f64).ceil());
    let whole = Bounds::new(gpui::point(gpui::px(x0 as f32), gpui::px(y0 as f32)), gpui::size(gpui::px((x1 - x0) as f32), gpui::px((y1 - y0) as f32)));
    unsafe {
        let capture = dlsym(-2isize as *mut c_void, c"CGWindowListCreateImage".as_ptr());
        if capture.is_null() {
            return None;
        }
        let capture: Capture = std::mem::transmute(capture);
        // The part on the screen, in the window server's points, which
        // run down from the main display's top; the window's frame runs
        // up from its foot. This window alone.
        let top = CGDisplayBounds(CGMainDisplayID()).h - (frame.origin.y + frame.size.height);
        let place = Rect { x: frame.origin.x + x0, y: top + y0, w: x1 - x0, h: y1 - y0 };
        if place.w < 1. || place.h < 1. {
            return None;
        }
        // This window (1 << 3) without its frame (1). A small picture is taken
        // a pixel to the point (1 << 4), a quarter of the work.
        let (how, small) = if small < 0.5 { (1 | 1 << 4, small * window.scale_factor() as f64) } else { (1, small) };
        let part = capture(place, 1 << 3, number as u32, how);
        if part.is_null() {
            return None;
        }
        let part_of = |n: usize| ((n as f64 * small).round() as usize).max(1);
        let (w, h) = (part_of(CGImageGetWidth(part)), part_of(CGImageGetHeight(part)));
        let mut bgra = vec![0u8; w * h * 4];
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        // Alpha first, premultiplied, the pixel's 32 bits little-endian:
        // blue, green, red, alpha in memory.
        let context = if space.is_null() { std::ptr::null_mut() } else { CGBitmapContextCreate(bgra.as_mut_ptr().cast(), w, h, 8, w * 4, space, 2 | 2 << 12) };
        if !context.is_null() {
            CGContextSetInterpolationQuality(context, 3);
            CGContextDrawImage(context, Rect { x: 0., y: 0., w: w as f64, h: h as f64 }, part);
            CFRelease(context);
        }
        if !space.is_null() {
            CFRelease(space);
        }
        CFRelease(part);
        if context.is_null() {
            return None;
        }
        let frame = image::RgbaImage::from_raw(w as u32, h as u32, bgra).map(image::Frame::new)?;
        Some((Arc::new(gpui::RenderImage::new(vec![frame])), whole))
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests {
    use super::{page_mime, Pressed, Said};
    use std::path::Path;

    #[test]
    fn a_page_keeps_the_encoding_it_names() {
        let page = Path::new("a.htm");
        // Windows-1252, as it says: "café" with é as one byte.
        let old = b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\"></head><body>caf\xe9</body></html>";
        assert_eq!(page_mime(page, old), "text/html");
        assert_eq!(page_mime(page, "<p>café</p>".as_bytes()), "text/html; charset=utf-8");
        assert_eq!(page_mime(Path::new("a.css"), b"p{}"), "text/css; charset=utf-8");
    }

    /// XHTML that is well formed is read as XML, and what only says it is
    /// XHTML as HTML.
    #[test]
    fn xhtml_is_read_as_what_it_is() {
        let page = Path::new("a.xhtml");
        let whole = br#"<?xml version="1.0"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml"><head><script src="a.js"/></head><body/></html>"#;
        assert_eq!(page_mime(page, whole), "application/xhtml+xml");
        assert_eq!(page_mime(page, b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><p>one<p>two</html>"), "text/html; charset=utf-8");
        assert_eq!(page_mime(page, b"<html><p>no name space</p></html>"), "text/html; charset=utf-8");
        assert_eq!(page_mime(Path::new("a.html"), whole), "text/html; charset=utf-8");
    }

    #[test]
    fn what_a_page_says_is_read() {
        assert_eq!(Said::read(r#"{"found":{"total":3,"at":1}}"#), Some(Said::Found { total: 3, at: 1 }));
        assert_eq!(Said::read(r#"{"zoom":0.25}"#), Some(Said::Zoom(0.25)));
        assert_eq!(Said::read(r#"{"ready":true}"#), Some(Said::Ready));
        for said in [r#"{"found":{"total":-1,"at":0}}"#, r#"{"found":7}"#, r#"{"zoom":"a"}"#, r#"{}"#, "x"] {
            assert_eq!(Said::read(said), None, "{said}");
        }
    }

    #[test]
    fn a_right_click_is_read_and_nothing_else_a_page_says() {
        let press = Pressed::read(r#"{"menu":true,"x":10,"y":20.5,"words":"word","link":"","name":"","image":"","writes":false}"#).unwrap();
        assert_eq!((press.x, press.y, press.words.as_str()), (10., 20.5, "word"));
        assert_eq!(press.picture(), None);
        for said in ["", "word", "[1]", r#"{"x":1,"y":2}"#, r#"{"menu":true,"x":"a","y":2}"#, r#"{"menu":true,"x":null,"y":2}"#] {
            assert_eq!(Pressed::read(said), None, "{said}");
        }
    }
}
