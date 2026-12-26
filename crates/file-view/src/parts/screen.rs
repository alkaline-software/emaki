//! A picture of a part of the screen or of a window, put in a document: the kinds of picture the tool that inserts one has, and the taking, which is the system's own. The host says what is done with what was taken.

use gpui::{AppContext as _, Context};

use crate::i18n::t;
use crate::menu::Entry;

/// Where a picture may come from, for the menu of the tool that inserts one.
pub fn rows() -> Vec<Entry> {
    let mut rows = vec![Entry::choice("put:picture", "icons/folder-open.svg", t("Picture from File…"))];
    if cfg!(target_os = "macos") {
        rows.extend([Entry::Rule, Entry::choice("put:screen", "icons/crop.svg", t("Screen Clipping")), Entry::choice("put:window", "icons/app-window.svg", t("Window|screenshot"))]);
    }
    rows
}

/// One of those rows that takes a picture, by its id: a window's, or a part of the screen.
pub fn asked(id: &str) -> Option<bool> {
    match id {
        "put:screen" => Some(false),
        "put:window" => Some(true),
        _ => None,
    }
}

/// The system's own way of taking a part of the screen, or a window, and what was taken given to `put`. Escape takes nothing.
pub fn take<V: 'static>(window: bool, put: fn(&mut V, Vec<u8>, &mut Context<V>), cx: &mut Context<V>) {
    // A script takes no picture of the person's screen.
    if crate::env("GO").is_some() {
        return;
    }
    let taken = cx.background_spawn(async move {
        let to = std::env::temp_dir().join(format!("{}-screen-{}.png", crate::app().to_lowercase(), std::process::id()));
        let done = file_core::process::command("/usr/sbin/screencapture").arg(if window { "-iW" } else { "-is" }).arg("-x").arg(&to).status().is_ok_and(|s| s.success());
        let bytes = std::fs::read(&to).ok().filter(|_| done);
        let _ = std::fs::remove_file(&to);
        bytes
    });
    cx.spawn(async move |this, cx| {
        let bytes = taken.await;
        let _ = this.update(cx, |this, cx| {
            if let Some(bytes) = bytes {
                put(this, bytes, cx);
            }
        });
    })
    .detach();
}
