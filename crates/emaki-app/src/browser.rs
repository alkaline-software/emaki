//! The file browser: the panel that asks for a folder, for files and for a
//! picture, the studio's own (`crates/file-browser`, one source for every
//! product), with what is Emaki's of it: the computers it can look in, the
//! projects worked in last, and what becomes of what is chosen. The person may
//! have the system's in its place (Settings, Files), for this computer's
//! files: another computer's are only in this one.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use file_browser::{Ask, Computer, Entry, Host, Kept, Listing, Pictures, Remote, Want};
use gpui::{App, AsyncApp, Context, Div, Entity, ImageSource, InteractiveElement as _, Stateful, WeakEntity, Window};
use gpui_component::ActiveTheme as _;

use crate::i18n::t;
use crate::pictures;
use crate::ui_state::UiState;
use crate::workbench::{Workbench, ADD_PLACE, OPEN_TITLE};

/// `file_browser` in the settings, for the system's.
pub const SYSTEM: &str = "system";

thread_local! {
    /// What the panel remembers, in `ui.json` with the window's own.
    static KEPT: std::cell::RefCell<Option<Kept>> = const { std::cell::RefCell::new(None) };
}

/// What the panel remembers now, for the window's state file.
pub fn kept() -> Kept {
    KEPT.with_borrow_mut(|k| {
        k.get_or_insert_with(|| {
            let ui = UiState::load();
            Kept { view: ui.panel_view, columns: ui.panel_cols, places: ui.panel_places, order: ui.panel_order, given: ui.panel_given }
        })
        .clone()
    })
}

struct Emaki(WeakEntity<Workbench>);

impl Host for Emaki {
    fn app(&self) -> &'static str {
        "Emaki"
    }

    fn language(&self) -> &'static str {
        crate::i18n::lang()
    }

    /// Apart from where the files panel holds what it removed: each empties
    /// its own as it can no longer be put back.
    fn hold(&self) -> PathBuf {
        emaki_core::paths::state_dir().join("held-browser")
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        crate::sys::trash_path(path)
    }

    fn reveal(&self, path: &Path) {
        crate::sys::reveal_path(path);
    }

    fn kept(&self) -> Kept {
        kept()
    }

    fn keep(&self, kept: Kept, cx: &mut App) {
        KEPT.set(Some(kept));
        let workbench = self.0.clone();
        cx.defer(move |cx| {
            let _ = workbench.update(cx, |w, _| w.save_ui(true));
        });
    }

    fn system(&self, cx: &App) -> bool {
        self.0.upgrade().is_some_and(|w| w.read(cx).cfg.app.file_browser == SYSTEM)
    }

    /// The projects worked in last on that computer.
    fn recent(&self, computer: Option<&str>, cx: &App) -> Vec<String> {
        let Some(w) = self.0.upgrade() else { return Vec::new() };
        w.read(cx).home_projects_on(computer).into_iter().map(|cwd| emaki_core::remote::split(&cwd).map(|(_, p)| p.to_string()).unwrap_or(cwd)).collect()
    }

    fn computers(&self, cx: &App) -> Vec<Computer> {
        let Some(w) = self.0.upgrade() else { return Vec::new() };
        let w = w.read(cx);
        let places = w.side_places().into_iter().filter_map(|(id, name): (Option<String>, String)| Some((id?, name))).filter(|(id, _)| id.as_str() != ADD_PLACE);
        places
            .map(|(id, name)| {
                let (icon, _, tint) = w.place_look(Some(&id), cx.theme());
                Computer { id, name, icon, tint }
            })
            .collect()
    }

    fn remote(&self) -> Option<Arc<dyn Remote>> {
        Some(Arc::new(There))
    }

    fn pictures(&self, cx: &mut App) -> Option<Rc<dyn Pictures>> {
        Some(Rc::new(Drawn(pictures::Kept::new(cx))))
    }

    /// What the window has open under it goes along, or goes with it.
    fn moved(&self, from: &Path, to: Option<&Path>, cx: &mut App) {
        let (workbench, from, to) = (self.0.clone(), from.to_path_buf(), to.map(Path::to_path_buf));
        cx.defer(move |cx| {
            let _ = workbench.update(cx, |w, cx| match to {
                Some(to) => w.tree_follow(&from, &to, cx),
                None => w.tree_forget(&from, cx),
            });
        });
    }

    fn root(&self, panel: Stateful<Div>) -> Stateful<Div> {
        panel.on_action(|_: &crate::CloseWindow, window, _| window.remove_window()).on_action(|_: &crate::CloseTab, window, _| window.remove_window())
    }

    fn comes_forward(&self) -> bool {
        !crate::sys::behind()
    }

    fn opened(&self, window: &mut Window) {
        crate::a11y::install_window_focus_forwarder(window);
        if std::env::var_os("EMAKI_GO").is_some() || std::env::var_os("EMAKI_LIVE").is_some() {
            crate::sys::keep_on_top(window);
        }
    }
}

/// Another computer's folders, over ssh.
struct There;

impl Remote for There {
    fn list(&self, computer: &str, path: &str) -> Result<Listing, String> {
        let l = emaki_core::browse::list(Some(computer), path)?;
        let entries = l.entries.into_iter().map(|e| Entry { name: e.name, dir: e.dir, modified: e.modified, size: e.size }).collect();
        Ok(Listing { path: l.path, home: l.home, entries })
    }

    fn make_folder(&self, computer: &str, path: &str, name: &str) -> Result<String, String> {
        emaki_core::browse::make_folder(Some(computer), path, name)
    }
}

struct Drawn(Entity<pictures::Kept>);

impl Pictures for Drawn {
    fn draws(&self, name: &str) -> bool {
        pictures::drawn_as_is(name)
    }

    fn source(&self, from: ImageSource, most: u32) -> ImageSource {
        pictures::through(&self.0, from, most)
    }

    fn is_empty(&self, cx: &App) -> bool {
        self.0.read(cx).is_empty()
    }
}

/// The panel of this window. It is drawn again as the window is, for a
/// computer whose link changed while it stood open.
pub fn install(cx: &mut Context<Workbench>) {
    // A field of the studio's own (the file's find, a name in the panel) has
    // the window's menu at a right click, as every field here has.
    let workbench = cx.entity().downgrade();
    cx.set_global(gpui_component::input::FieldMenu(Rc::new(move |can, focus, at, window, cx| {
        if can.is_disabled() {
            return;
        }
        let (has, workbench) = ((can.has_selection(), !can.is_readonly()), workbench.clone());
        // Asked from inside the field's own update.
        window.defer(cx, move |window, cx| {
            // The panel is a window of its own, where no menu of this one's
            // is drawn.
            if file_browser::browser(cx).is_some_and(|b| b.read(cx).window() == Some(window.window_handle())) {
                return;
            }
            let _ = workbench.update(cx, |w, cx| {
                let in_settings = w.is_settings_window(window);
                w.field_menu(has, focus, at, in_settings, cx);
            });
        });
    })));
    file_browser::install(Rc::new(Emaki(cx.entity().downgrade())), cx);
    cx.observe_self(|_, cx| {
        if let Some(b) = file_browser::browser(cx).filter(|b| b.read(cx).window().is_some()) {
            b.update(cx, |_, cx| cx.notify());
        }
    })
    .detach();
}

/// Asks once the window is done with what it is at, since the panel reads the
/// window for its computers and projects, and hands over what was chosen.
fn ask(ask: Ask, cx: &mut Context<Workbench>, then: impl FnOnce(&mut Workbench, file_browser::Chosen, &mut Context<Workbench>) + 'static) {
    cx.spawn(async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| {
        let answer = cx.update(|cx| file_browser::ask(ask, cx));
        let Ok(Some(chosen)) = answer.await else { return };
        let _ = this.update(cx, |w, cx| {
            then(w, chosen, cx);
            cx.notify();
        });
    })
    .detach();
}

impl Workbench {
    /// Open a Project, on the computer the sidebar shows. The folder chosen
    /// opens as its plus opens a folder (`pending_new_in`, at the main
    /// window's next draw).
    pub(crate) fn picker_open(&mut self, cx: &mut Context<Self>) {
        // A panel beside another app has its project.
        if crate::beside::on() {
            return;
        }
        let place = self.side_place_now(&self.side_places());
        let project = Ask::new("project", Want::Folder, t(OPEN_TITLE), "icons/folder-open.svg", t("Open")).on(place);
        ask(project, cx, |w, chosen, _| {
            let Some(path) = chosen.paths.into_iter().next() else { return };
            w.pending_new_in = Some(match &chosen.computer {
                Some(id) => emaki_core::remote::folder(id, &path),
                None => path,
            });
        });
    }

    /// Files of this computer for the message.
    pub(crate) fn browse_attach(&mut self, cx: &mut Context<Self>) {
        ask(Ask::new("attach", Want::Files { many: true }, t("Attach"), "icons/plus.svg", t("Attach")), cx, |w, chosen, cx| {
            w.attach_paths(&chosen.files(), cx);
        });
    }

    /// A picture of this computer for the person's own.
    pub(crate) fn browse_picture(&mut self, cx: &mut Context<Self>) {
        ask(Ask::new("picture", Want::Files { many: false }, t("Choose"), "icons/image.svg", t("Choose")).takes(pictures::is_picture), cx, |w, chosen, cx| {
            if let Some(file) = chosen.files().into_iter().next() {
                w.set_picture(Some(file), cx);
            }
        });
    }
}
