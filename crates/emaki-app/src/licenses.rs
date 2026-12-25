//! The notices of what Emaki is made with (`scripts/licenses.R` gathers
//! them), carried in the app and shown in the file's pane.

use gpui::App;

static NOTICES: &[u8] = include_bytes!("../assets/licenses.txt");

/// Show them in the main window, which comes forward. What the pane shows
/// is a file, so they are written down first, where nothing of the
/// person's is. The pane belongs to a project's page: with none open, or
/// with the main window closed, the system's app for the file has it.
pub fn show(cx: &mut App) {
    let path = emaki_core::paths::cache_dir().join("licenses.txt");
    let _ = emaki_core::paths::ensure_dirs();
    if std::fs::read(&path).ok().as_deref() != Some(NOTICES) && std::fs::write(&path, NOTICES).is_err() {
        return;
    }
    let main = cx.try_global::<crate::MainWorkbench>().and_then(|m| Some((m.0.upgrade()?, m.1)));
    let shown = main.is_some_and(|(workbench, window)| {
        window
            .update(cx, |_, window, cx| {
                let shown = workbench.update(cx, |w, cx| w.show_own_file(&path, window, cx));
                if shown {
                    window.activate_window();
                }
                shown
            })
            .unwrap_or(false)
    });
    if !shown {
        crate::sys::open_path(&path);
    }
}
