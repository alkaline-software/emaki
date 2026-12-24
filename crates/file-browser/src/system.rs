//! The system's own dialog in the panel's place, for this computer's
//! files, and the few calls the panel makes of the system. On a Mac what
//! may not be chosen is pale in the dialog, as in the panel; elsewhere
//! gpui's prompt has no way to say so, and what cannot be used is left out
//! of the answer.

use std::path::PathBuf;

use gpui::{App, PathPromptOptions, Window};

use crate::{Ask, Chosen, Want};

/// The system's dialog, asked; its answer as the panel gives one. An error
/// where there is none (a Linux desktop without its portal).
pub fn ask(ask: &Ask, cx: &mut App) -> futures::channel::oneshot::Receiver<Result<Option<Chosen>, String>> {
    let (tell, answer) = futures::channel::oneshot::channel();
    let chosen = |paths: Vec<PathBuf>| (!paths.is_empty()).then(|| Chosen { computer: None, paths: paths.iter().map(|p| p.to_string_lossy().to_string()).collect() });
    if let Want::Save { name } = &ask.want {
        let dir = ask.start.clone().unwrap_or_else(crate::disk::home);
        let asked = cx.prompt_for_new_path(&dir, Some(name));
        cx.spawn(async move |_| {
            let _ = tell.send(match asked.await {
                Ok(Ok(to)) => Ok(chosen(to.into_iter().collect())),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("it gave no answer".into()),
            });
        })
        .detach();
        return answer;
    }
    #[cfg(target_os = "macos")]
    if mac::open(ask, cx) {
        let asked = mac::answer();
        cx.spawn(async move |_| {
            let _ = tell.send(Ok(asked.await.ok().and_then(chosen)));
        })
        .detach();
        return answer;
    }
    let (takes, folder) = (ask.takes.clone(), ask.folder());
    let asked = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: ask.want == Want::Files { many: true }, prompt: Some(ask.word.clone()) });
    cx.spawn(async move |_| {
        let _ = tell.send(match asked.await {
            Ok(Ok(paths)) => Ok(chosen(paths.unwrap_or_default().into_iter().filter(|p| folder || p.file_name().is_some_and(|n| takes(&n.to_string_lossy()))).collect())),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("it gave no answer".into()),
        });
    })
    .detach();
    answer
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::sync::Arc;

    use futures::channel::oneshot;
    use gpui::App;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSOpenSavePanelDelegate, NSWorkspace};
    use objc2_foundation::{NSString, NSURL};

    use crate::{Ask, Want};

    type Takes = Arc<dyn Fn(&str) -> bool + Send + Sync>;

    define_class!(
        // SAFETY: NSObject asks nothing of what is made from it, and this
        // one has no Drop of its own.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "AlkalineFilePanelDelegate"]
        #[ivars = Takes]
        struct Pale;

        unsafe impl NSObjectProtocol for Pale {}

        unsafe impl NSOpenSavePanelDelegate for Pale {
            #[unsafe(method(panel:shouldEnableURL:))]
            fn enabled(&self, _panel: &AnyObject, url: &NSURL) -> bool {
                can_choose(url, self.ivars())
            }
        }
    );

    fn can_choose(url: &NSURL, takes: &Takes) -> bool {
        let Some(path) = url.path().map(|p| PathBuf::from(p.to_string())) else { return false };
        // A bundle is a folder on the disk and a file to the dialog: chosen
        // by its name, as a file is.
        if path.is_dir() && !NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(&path.to_string_lossy())) {
            return true;
        }
        path.file_name().is_some_and(|n| takes(&n.to_string_lossy()))
    }

    /// A folder is gone into whatever it is named, a file is chosen by its
    /// name, and what the asking does not take is pale.
    #[test]
    fn the_dialog_dims_what_is_not_taken() {
        let dir = std::env::temp_dir().join(format!("file-browser-dialog-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("films.mp4")).unwrap();
        let takes: Takes = Arc::new(|name| name.ends_with(".md"));
        let can = |name: &str| can_choose(&NSURL::fileURLWithPath(&NSString::from_str(&dir.join(name).to_string_lossy())), &takes);
        for (name, chosen) in [("notes.md", true), ("clip.mp4", false), ("films.mp4", true)] {
            assert_eq!(can(name), chosen, "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    thread_local! {
        /// The dialog that is up, with what makes names pale in it, which
        /// the dialog itself does not hold; and who waits for its answer.
        static UP: RefCell<Option<(Retained<NSOpenPanel>, Retained<Pale>)>> = const { RefCell::new(None) };
        static WAITING: RefCell<Option<oneshot::Receiver<Vec<PathBuf>>>> = const { RefCell::new(None) };
    }

    /// The system's dialog for files or a folder; no when one is up.
    pub fn open(ask: &Ask, _cx: &App) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        if UP.with(|u| u.borrow().is_some()) {
            return false;
        }
        let panel = NSOpenPanel::openPanel(mtm);
        let folder = ask.folder();
        panel.setCanChooseDirectories(folder);
        panel.setCanChooseFiles(!folder);
        panel.setAllowsMultipleSelection(ask.want == Want::Files { many: true });
        panel.setCanCreateDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(&ask.word)));
        if let Some(dir) = &ask.start {
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()))));
        }
        let pale = Pale::alloc(mtm).set_ivars(ask.takes.clone());
        let pale: Retained<Pale> = unsafe { msg_send![super(pale), init] };
        if !folder {
            // SAFETY: the delegate is kept in `UP` for as long as the
            // dialog is.
            unsafe { panel.setDelegate(Some(ProtocolObject::from_ref(&*pale))) };
        }
        let (tell, answer) = oneshot::channel();
        let tell = RefCell::new(Some(tell));
        let done = block2::RcBlock::new(move |said| {
            let Some((panel, _pale)) = UP.with(|u| u.borrow_mut().take()) else { return };
            unsafe { panel.setDelegate(None) };
            let paths = if said == NSModalResponseOK { panel.URLs().iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect() } else { Vec::new() };
            if let Some(tell) = tell.borrow_mut().take() {
                let _ = tell.send(paths);
            }
        });
        UP.with(|u| *u.borrow_mut() = Some((panel.clone(), pale)));
        WAITING.with(|w| *w.borrow_mut() = Some(answer));
        panel.beginWithCompletionHandler(&done);
        true
    }

    /// The answer of the dialog just opened.
    pub fn answer() -> oneshot::Receiver<Vec<PathBuf>> {
        WAITING.with(|w| w.borrow_mut().take()).unwrap_or_else(|| oneshot::channel().1)
    }
}

/// Bring the panel's window down to a close button: it is asked of and
/// answered, never put away in the Dock.
pub fn close_only(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSView, NSWindowButton};
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
        // SAFETY: gpui's own view, alive as long as the window it is of.
        let Some(view) = (unsafe { (handle.ns_view.as_ptr() as *const NSView).as_ref() }) else { return };
        let Some(ns) = view.window() else { return };
        for b in [NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
            if let Some(b) = ns.standardWindowButton(b) {
                b.setHidden(true);
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}
