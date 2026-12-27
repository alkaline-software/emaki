//! A page of HTML as a PDF, by the system's own web view, out of sight: the
//! page as a browser prints it, cut into sheets by its own rules for paper,
//! or as it stands on a screen, in one long page. Its files are read as the
//! pane's web view reads them (`html_web.rs`), from under its folder alone,
//! and what is in its editor stands for the file on the disk. A Mac's: no
//! other system here has a web view that writes a PDF.

use std::path::PathBuf;

/// What is made a PDF of.
#[derive(Clone)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum Page {
    /// A file, with the text its editor holds, and the folder it may read.
    File { path: PathBuf, text: std::sync::Arc<str>, root: PathBuf },
    /// A page that holds all it shows.
    Whole(String),
}

/// Whether a PDF of a page can be made here.
pub(crate) const HERE: bool = cfg!(target_os = "macos");

#[cfg(not(target_os = "macos"))]
pub(crate) async fn pdf(_: Page, _: Option<(f32, f32, f32)>, _: gpui::AnyWindowHandle, _: &mut gpui::AsyncApp) -> Result<Vec<u8>, String> {
    Err(crate::i18n::t("This could not be done.").into())
}

/// How long a page is waited for, its scripts and what it fetches with it.
#[cfg(target_os = "macos")]
const MOST: std::time::Duration = std::time::Duration::from_secs(20);

/// How wide the view is that a long page is made in, in points.
#[cfg(target_os = "macos")]
const WIDE: f64 = 900.;

/// The page's PDF: on sheets so wide and tall with so much margin, or, with
/// none, in one page as long as it is.
#[cfg(target_os = "macos")]
pub(crate) async fn pdf(page: Page, paper: Option<(f32, f32, f32)>, window: gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp) -> Result<Vec<u8>, String> {
    use futures::{FutureExt as _, StreamExt as _};
    let (tell, mut told) = futures::channel::mpsc::unbounded::<()>();
    let failed = || crate::i18n::t("This could not be done.").to_string();
    let view = window.update(cx, |_, window, _| open(window, &page, tell)).ok().flatten().ok_or_else(failed)?;
    let mut late = cx.background_executor().timer(MOST).fuse();
    // A page that never says it is whole is taken as it is by then.
    futures::select! { _ = told.next() => {}, _ = late => {} }
    let (done, made) = futures::channel::oneshot::channel();
    let begun = window.update(cx, |_, window, _| match paper {
        Some(paper) => mac::print(&view, window, paper, done),
        None => mac::long(&view, done),
    });
    begun.map_err(|_| failed())?;
    let mut late = cx.background_executor().timer(MOST).fuse();
    futures::select! {
        made = made.fuse() => made.unwrap_or_else(|_| Err(failed())),
        _ = late => Err(failed()),
    }
}

#[cfg(target_os = "macos")]
fn open(window: &gpui::Window, page: &Page, tell: futures::channel::mpsc::UnboundedSender<()>) -> Option<wry::WebView> {
    use crate::html_web::{file_of, page_mime, url_of, SCHEME};
    use std::borrow::Cow;
    use wry::http::Response;
    // A page is never shorter than its view: one of a file may be laid out by
    // a window's height, one made here is as tall as its words.
    let tall = if matches!(page, Page::Whole(_)) { 240. } else { 1200. };
    let bounds = wry::Rect { position: wry::dpi::LogicalPosition::new(-20_000., 0.).into(), size: wry::dpi::LogicalSize::new(WIDE, tall).into() };
    // Its faces and pictures are in by the time it says so.
    const READY: &str = "window.addEventListener('load', () => (document.fonts ? document.fonts.ready : Promise.resolve()).then(() => setTimeout(() => window.ipc.postMessage('export-ready'), 120)));";
    let builder = wry::WebViewBuilder::new()
        .with_initialization_script_for_main_only(READY, false)
        .with_ipc_handler(move |said| {
            if said.body() == "export-ready" {
                let _ = tell.unbounded_send(());
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_focused(false)
        .with_visible(false)
        .with_bounds(bounds);
    let builder = match page {
        Page::Whole(html) => builder.with_html(html.clone()),
        Page::File { path, text, root } => {
            let (main, text) = (path.clone(), text.clone());
            let root = root.canonicalize().unwrap_or_else(|_| root.clone());
            builder
                .with_custom_protocol(SCHEME.to_string(), move |_, request| {
                    let answer = |status: u16, kind: &str, body: Vec<u8>| Response::builder().status(status).header("Content-Type", kind).body(Cow::Owned(body)).unwrap_or_else(|_| Response::new(Cow::Owned(Vec::new())));
                    let file = file_of(request.uri().path());
                    if file == main {
                        let xml = page_mime(&file, text.as_bytes()).starts_with("application/xhtml");
                        return answer(200, if xml { "application/xhtml+xml; charset=utf-8" } else { "text/html; charset=utf-8" }, text.as_bytes().to_vec());
                    }
                    let real = file.canonicalize().ok().filter(|real| real.starts_with(&root));
                    match real.and_then(|real| Some((page_mime(&real, &[]), std::fs::read(&real).ok()?))) {
                        Some((kind, bytes)) => answer(200, kind, bytes),
                        None => answer(404, "text/plain", Vec::new()),
                    }
                })
                .with_url(url_of(path))
        }
    };
    let view = builder.build_as_child(window).ok()?;
    mac::light(&view);
    Some(view)
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use futures::channel::oneshot::Sender;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{define_class, msg_send, sel, AnyThread as _, DefinedClass as _};
    use objc2_app_kit::{NSPrintInfo, NSPrintOperation, NSPrintSaveJob, NSPrintJobSavingURL, NSView};
    use objc2_foundation::{NSData, NSError, NSPoint, NSRect, NSSize, NSString, NSURL};
    use std::cell::RefCell;
    use wry::WebViewExtMacOS as _;

    type Done = Sender<Result<Vec<u8>, String>>;

    /// A page is made on white, whichever appearance the window has: words a
    /// page draws light in the dark one would be white on white.
    pub(super) fn light(view: &wry::WebView) {
        let web = view.webview();
        // SAFETY: AppKit's documented calls, on the main thread.
        unsafe {
            let aqua: Option<Retained<AnyObject>> = msg_send![objc2::class!(NSAppearance), appearanceNamed: &*NSString::from_str("NSAppearanceNameAqua")];
            let _: () = msg_send![&*web, setAppearance: aqua.as_deref()];
        }
    }

    /// The whole page as it stands on a screen.
    pub(super) fn long(view: &wry::WebView, done: Done) {
        let done = RefCell::new(Some(done));
        let tell = RcBlock::new(move |data: *mut NSData, error: *mut NSError| {
            // SAFETY: WebKit hands one of the two, alive for the call.
            let made = unsafe { data.as_ref() }.map(|d| d.to_vec()).ok_or_else(|| unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default());
            if let Some(done) = done.borrow_mut().take() {
                let _ = done.send(made);
            }
        });
        let web = view.webview();
        let none: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: WebKit's documented call, with no configuration, which is
        // the whole page, and a block it copies.
        let _: () = unsafe { msg_send![&*web, createPDFWithConfiguration: none, completionHandler: &*tell] };
    }

    struct Told {
        done: RefCell<Option<Done>>,
        file: std::path::PathBuf,
    }

    define_class!(
        // SAFETY: a plain object with no superclass of its own to mind.
        #[unsafe(super(NSObject))]
        #[ivars = Told]
        struct Printed;

        impl Printed {
            #[unsafe(method(printed:well:with:))]
            fn printed(&self, _operation: *mut AnyObject, well: bool, _with: *mut std::ffi::c_void) {
                let told = self.ivars();
                let made = if well { std::fs::read(&told.file).map_err(|e| e.to_string()) } else { Err(crate::i18n::t("This could not be done.").to_string()) };
                let _ = std::fs::remove_file(&told.file);
                if let Some(done) = told.done.borrow_mut().take() {
                    let _ = done.send(made);
                }
                // It was held for this one call.
                // SAFETY: the retain it is let go by is `print`'s own.
                unsafe { Retained::from_raw(self as *const Self as *mut Self) }.map(drop);
            }
        }
    );

    /// The page printed to a file, with no panel and no printer.
    pub(super) fn print(view: &wry::WebView, window: &gpui::Window, (w, h, margin): (f32, f32, f32), done: Done) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let file = std::env::temp_dir().join(format!("file-view-page-{}-{}.pdf", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let web = view.webview();
        let shared = NSPrintInfo::sharedPrintInfo();
        // SAFETY: a copy, so the person's own printing keeps its paper.
        let info: Retained<NSPrintInfo> = unsafe { msg_send![&*shared, copy] };
        info.setPaperSize(NSSize::new(w as f64, h as f64));
        let margin = margin as f64;
        info.setTopMargin(margin);
        info.setBottomMargin(margin);
        info.setLeftMargin(margin);
        info.setRightMargin(margin);
        info.setHorizontallyCentered(false);
        info.setVerticallyCentered(false);
        // SAFETY: AppKit's own constant and key, and a file's address for it.
        unsafe {
            info.setJobDisposition(NSPrintSaveJob);
            let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
            let dictionary = info.dictionary();
            let _: () = msg_send![&*dictionary, setObject: &*url, forKey: NSPrintJobSavingURL];
        }
        // The page's own grounds too: white words over a band of color are
        // not to be read without it.
        // SAFETY: WebKit's documented properties, there since macOS 13.3.
        unsafe {
            let config: Retained<AnyObject> = msg_send![&*web, configuration];
            let preferences: Retained<AnyObject> = msg_send![&*config, preferences];
            if msg_send![&*preferences, respondsToSelector: sel!(setShouldPrintBackgrounds:)] {
                let _: () = msg_send![&*preferences, setShouldPrintBackgrounds: true];
            }
        }
        // SAFETY: WebKit's documented call.
        let operation: Option<Retained<NSPrintOperation>> = unsafe { msg_send![&*web, printOperationWithPrintInfo: &*info] };
        let native = crate::sys::ns_view(window).and_then(|v| v.window());
        let (Some(operation), Some(native)) = (operation, native) else {
            let _ = done.send(Err(crate::i18n::t("This could not be done.").to_string()));
            return;
        };
        operation.setShowsPrintPanel(false);
        operation.setShowsProgressPanel(false);
        // Its view has no size till it is given one, and prints nothing.
        // SAFETY: the operation's own view, on the main thread.
        let printed: Option<Retained<NSView>> = unsafe { msg_send![&*operation, view] };
        if let Some(printed) = printed {
            printed.setFrame(NSRect::new(NSPoint::new(0., 0.), NSSize::new(w as f64, h as f64)));
        }
        let told = Printed::alloc().set_ivars(Told { done: RefCell::new(Some(done)), file });
        // SAFETY: `NSObject`'s own initializer.
        let told: Retained<Printed> = unsafe { msg_send![super(told), init] };
        let held = Retained::into_raw(told);
        // SAFETY: the object is held until it is told, and answers the
        // selector with AppKit's three arguments.
        unsafe {
            let delegate: &AnyObject = &*held.cast();
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&native, Some(delegate), Some(sel!(printed:well:with:)), std::ptr::null_mut());
        }
    }
}
