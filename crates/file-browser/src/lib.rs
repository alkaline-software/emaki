//! The studio's file panel: a window of its own wherever a product asks
//! for a folder, for files, or for a place to save, the same on every
//! system and in every product.
//!
//! A product gives it a `Host` once (`install`), which is what differs
//! from one to another: the computers that can be looked in, the folders
//! used last, the language, where its state is kept. Each time
//! it asks (`ask`), an `Ask` says what for: the title, the button's words,
//! a folder, files or a place to save, and which names may be chosen; the
//! rest are drawn pale and take no press. The answer comes on a channel,
//! as gpui's own prompts give theirs; none where the person let it be.
//!
//! The person may have the system's dialog in its place (`Host::system`).
//! What may not be chosen is pale in that one too, on a Mac.
//!
//! Its icons are the studio's (`icons`), which the product's asset source
//! serves.
//!
//! The crate is one source for every product, and depends on none.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{App, AppContext as _, Div, Entity, Global, Hsla, ImageSource, SharedString, Stateful, Window};
use serde::{Deserialize, Serialize};

mod cloud;
mod disk;
pub mod held;
pub mod names;
mod panel;
mod system;
mod widgets;
mod words;

pub use disk::{By, Entry, Listing, Order};
pub use panel::{key_bindings, Browser};

/// What the panel takes from the product it is in. All but the first few
/// have an answer already, that of a product that looks on this computer
/// alone.
pub trait Host: 'static {
    /// The app's name, for its window.
    fn app(&self) -> &'static str;

    /// The language in use, by its code (`en`, `zh-Hans`, `ja`, …).
    fn language(&self) -> &'static str;

    /// The asset path of the icon a file or a folder of this name wears.
    fn icon(&self, name: &str, dir: bool, open: bool, dark: bool) -> SharedString {
        if dir { icons::files::folder(name, open, dark) } else { icons::files::path(name, dark) }
    }

    /// The same icon's own file, for one drawn large.
    fn icon_file(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        icons::load(path)
    }

    /// What is thrown away waits here while it can be taken back.
    fn hold(&self) -> PathBuf;

    fn trash(&self, path: &Path) -> Result<(), String>;

    /// Whether what is deleted goes to the person's Trash as it is
    /// (`held`). A probe's copy leaves the Trash alone.
    fn trashes(&self) -> bool {
        true
    }

    fn reveal(&self, path: &Path);

    /// What the panel remembers from one launch to the next.
    fn kept(&self) -> Kept;

    fn keep(&self, kept: Kept, cx: &mut App);

    /// The person has the system's dialog in the panel's place.
    fn system(&self, _cx: &App) -> bool {
        false
    }

    /// The folders used last on a computer (none for this one), newest
    /// first.
    fn recent(&self, _computer: Option<&str>, _cx: &App) -> Vec<String> {
        Vec::new()
    }

    /// The other computers that can be looked in. With none, this one's
    /// card stands alone at the head of the sidebar; with some, it lists
    /// them.
    fn computers(&self, _cx: &App) -> Vec<Computer> {
        Vec::new()
    }

    /// What reads another computer's folders.
    fn remote(&self) -> Option<Arc<dyn Remote>> {
        None
    }

    /// What decodes the pictures one panel draws, and lets them go with it.
    /// With none, a picture wears its kind's icon.
    fn pictures(&self, _cx: &mut App) -> Option<Rc<dyn Pictures>> {
        None
    }

    /// A file or a folder of this computer went to another path by the
    /// panel, or away.
    fn moved(&self, _from: &Path, _to: Option<&Path>, _cx: &mut App) {}

    /// The panel's root, for the product's own actions that act on its
    /// window too: the one that closes a window is asked for from the menu
    /// bar.
    fn root(&self, panel: Stateful<Div>) -> Stateful<Div> {
        panel
    }

    /// Whether the app comes in front of the others as something is asked: not
    /// for a probe, whose person is at work in another.
    fn comes_forward(&self) -> bool {
        true
    }

    /// The panel's window opened: for a probe, which keeps it in front.
    fn opened(&self, _window: &mut Window) {}
}

/// Another computer whose folders can be looked in.
#[derive(Clone, Debug)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub icon: &'static str,
    /// Its icon's color, where it says how the computer is reached.
    pub tint: Option<Hsla>,
}

/// Reads another computer's folders. Asked off the main thread.
pub trait Remote: Send + Sync {
    /// A folder of it, its home for an empty path.
    fn list(&self, computer: &str, path: &str) -> Result<Listing, String>;

    fn make_folder(&self, computer: &str, path: &str, name: &str) -> Result<String, String>;
}

/// The pictures of one panel.
pub trait Pictures {
    /// Whether a file of this name can be drawn.
    fn draws(&self, name: &str) -> bool;

    /// The picture, its longer side at most `most` pixels (0 for all).
    fn source(&self, from: ImageSource, most: u32) -> ImageSource;

    /// Whether none was drawn yet.
    fn is_empty(&self, cx: &App) -> bool;
}

/// What the panel remembers: how a folder shows, in what order, the list's
/// columns, and each computer's places as the person made them ("" for this
/// one).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub view: Option<String>,
    pub columns: Option<(Option<f32>, f32, f32)>,
    pub places: BTreeMap<String, Vec<String>>,
    pub order: Order,
    /// The computers whose places, made the person's own before Desktop and
    /// Downloads were among the first, were given the two: once, so one taken
    /// away stays away.
    pub given: BTreeSet<String>,
}

/// What is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Folder,
    /// One file, or as many as are chosen.
    Files { many: bool },
    /// A place for a new file, by this name to begin with.
    Save { name: String },
}

/// One asking.
#[derive(Clone)]
pub struct Ask {
    /// Which asking it is: each remembers the folder it was left in.
    pub key: &'static str,
    /// The window's title, and the button that answers: its icon and word.
    pub title: SharedString,
    pub icon: &'static str,
    pub word: SharedString,
    pub want: Want,
    /// Whether a file of this name can be chosen, or saved as.
    pub takes: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Where it begins, the first time, or each time for a place to save.
    pub start: Option<PathBuf>,
    /// What there is already of what is asked for: it begins each time in
    /// the folder this is in, with it chosen.
    pub choose: Option<PathBuf>,
    /// The name New Folder offers, while nothing here has it.
    pub fresh: Option<SharedString>,
    /// The computer it begins on, and whether the others can be chosen.
    pub computer: Option<String>,
    pub remote: bool,
}

impl Ask {
    pub fn new(key: &'static str, want: Want, title: impl Into<SharedString>, icon: &'static str, word: impl Into<SharedString>) -> Self {
        Ask { key, title: title.into(), icon, word: word.into(), want, takes: Arc::new(|_| true), start: None, choose: None, fresh: None, computer: None, remote: false }
    }

    /// Only files of these names can be chosen.
    pub fn takes(mut self, takes: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.takes = Arc::new(takes);
        self
    }

    pub fn start(mut self, folder: Option<PathBuf>) -> Self {
        self.start = folder;
        self
    }

    pub fn choose(mut self, path: Option<PathBuf>) -> Self {
        self.choose = path;
        self
    }

    pub fn fresh(mut self, name: impl Into<SharedString>) -> Self {
        self.fresh = Some(name.into());
        self
    }

    /// A folder of another computer can be chosen; it begins on this one
    /// of them.
    pub fn on(mut self, computer: Option<String>) -> Self {
        (self.computer, self.remote) = (computer, true);
        self
    }

    pub(crate) fn folder(&self) -> bool {
        self.want == Want::Folder
    }

    pub(crate) fn saves(&self) -> bool {
        matches!(self.want, Want::Save { .. })
    }

    /// Whether the panel can choose a file of this name.
    pub(crate) fn takes_file(&self, name: &str) -> bool {
        matches!(self.want, Want::Files { .. }) && (self.takes)(name)
    }
}

/// What was chosen: on which computer (none for this one), and the paths
/// as it names them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub computer: Option<String>,
    pub paths: Vec<String>,
}

impl Chosen {
    /// This computer's files.
    pub fn files(&self) -> Vec<PathBuf> {
        self.paths.iter().map(PathBuf::from).collect()
    }
}

/// Answers, or none where the person let it be.
pub type Answer = oneshot::Receiver<Option<Chosen>>;

struct Installed(Entity<Browser>);

impl Global for Installed {}

/// The product's panel, once at start.
pub fn install(host: Rc<dyn Host>, cx: &mut App) {
    let browser = cx.new(|cx| Browser::new(host, cx));
    cx.set_global(Installed(browser));
}

/// The product's panel, where there is one.
pub fn browser(cx: &App) -> Option<Entity<Browser>> {
    cx.try_global::<Installed>().map(|b| b.0.clone())
}

/// Ask for a folder, files or a place to save: in the panel, or in the
/// system's dialog where the person has that one. One asked while another
/// is open takes its place, and that one is let be.
pub fn ask(ask: Ask, cx: &mut App) -> Answer {
    let (tell, answer) = oneshot::channel();
    if let Some(browser) = browser(cx) {
        browser.update(cx, |b, cx| b.ask(ask, tell, cx));
    }
    answer
}

/// Whether the person has made any computer's places their own, and those
/// put back as they begin: for a product's settings.
pub fn places_made(cx: &App) -> bool {
    browser(cx).is_some_and(|b| b.read(cx).places_made())
}

pub fn places_reset(cx: &mut App) {
    if let Some(browser) = browser(cx) {
        browser.update(cx, |b, cx| b.places_reset(cx));
    }
}

#[cfg(test)]
mod tests {
    /// A button's icon moves under the pointer and a segment's as it is
    /// chosen: all of them, or the one that does not reads as broken.
    #[test]
    fn no_icon_stands_still_among_the_moving() {
        let still = icons::moving::unmoved(concat!(env!("CARGO_MANIFEST_DIR"), "/src"), &["choice_pill", "lively"], &["segmented"]);
        assert!(still.is_empty(), "nothing to play: {still:?}; name them in the icons' draw/motion.txt, and a segment's in on.txt too");
    }
}
