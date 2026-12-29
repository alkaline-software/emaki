//! Where each PDF was left: its page, how far down it, how turned and laid
//! out, and what of it stood beside it, by the file's path;
//! a Word document's panel by its path too; and what holds for every file,
//! whether pages are dark and how wide the panel beside them is. `state/pages.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

/// How many files' places are kept.
const MOST: usize = 400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Beside {
    #[default]
    None,
    Pages,
    Contents,
    /// A PDF's marks.
    Marks,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Place {
    pub(crate) page: usize,
    /// How far down the page the view begins, of its height.
    pub(crate) down: f32,
    pub(crate) turn: u8,
    pub(crate) two: bool,
    pub(crate) beside: Beside,
    /// The pages marked to be found again, in their order.
    pub(crate) marks: Vec<usize>,
    /// Counted on at each change, the last changed the highest.
    pub(super) at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    /// Pages are dark in the dark appearance, and in the light one.
    pub(crate) night: bool,
    pub(crate) night_by_day: bool,
    /// How wide the panel beside a file is, a PDF's and any other's.
    pub(crate) side: f32,
    /// What stands beside the slides of a deck, none until it is changed.
    pub(crate) deck: Option<Beside>,
    /// What the next mark on a PDF is made with.
    pub(crate) kit: super::hand::Kit,
    /// The shape and width of the magnifier over a PDF.
    pub(crate) glass: super::glass::Glass,
    files: HashMap<PathBuf, Place>,
    /// Where the other kinds were left, each in its own words (`crate::left`),
    /// and when, as `Place::at` counts.
    left: HashMap<PathBuf, (u64, serde_json::Value)>,
}

impl Default for Kept {
    fn default() -> Self {
        Kept { night: true, night_by_day: false, side: 200., deck: None, kit: Default::default(), glass: Default::default(), files: HashMap::new(), left: HashMap::new() }
    }
}

fn file() -> PathBuf {
    file_core::paths::state_dir().join("pages.json")
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(|| Mutex::new(file_core::paths::read_json(&file()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()));

pub(crate) fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Written as it is now. Off the main thread.
pub(crate) fn write() {
    let now = serde_json::to_value(&*kept());
    if let Ok(v) = now {
        let _ = file_core::paths::write_json(&file(), &v);
    }
}

/// Where a file was left, by a pane that is no PDF's.
pub(crate) fn left(path: &Path) -> Option<serde_json::Value> {
    kept().left.get(path).map(|(_, at)| at.clone())
}

/// Whether the places are to be written down in a moment.
static DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where a file stands now: kept at once, and written down once it has rested.
pub(crate) fn leave(path: &Path, at: serde_json::Value, cx: &mut gpui::App) {
    use std::sync::atomic::Ordering::Relaxed;
    if !kept().leave(path, at) || DUE.swap(true, Relaxed) {
        return;
    }
    cx.background_executor()
        .spawn({
            let rest = cx.background_executor().timer(std::time::Duration::from_millis(800));
            async move {
                rest.await;
                if DUE.swap(false, Relaxed) {
                    write();
                }
            }
        })
        .detach();
}

/// Written here and now where it is due, as the app may be about to end.
pub(crate) fn settle() {
    if DUE.swap(false, std::sync::atomic::Ordering::Relaxed) {
        write();
    }
}

impl Kept {
    /// Whether it is another place than the one kept. A file never saved has
    /// none.
    fn leave(&mut self, path: &Path, at: serde_json::Value) -> bool {
        if self.left.get(path).is_some_and(|(_, was)| *was == at) || path.starts_with(file_core::paths::state_dir().join("untitled")) {
            return false;
        }
        let turn = self.left.values().map(|(n, _)| *n).max().unwrap_or(0);
        let own = self.left.get(path).map(|(n, _)| *n).filter(|n| *n == turn);
        self.left.insert(path.to_path_buf(), (own.unwrap_or(turn + 1), at));
        if self.left.len() > MOST {
            if let Some(old) = self.left.iter().min_by_key(|(_, (n, _))| *n).map(|(path, _)| path.clone()) {
                self.left.remove(&old);
            }
        }
        true
    }

    pub(crate) fn of(&self, path: &Path) -> Option<&Place> {
        self.files.get(path)
    }

    /// What stands beside a file that has no other place kept.
    pub(crate) fn put_beside(&mut self, path: &Path, beside: Beside) {
        let place = Place { beside, ..self.of(path).cloned().unwrap_or_default() };
        self.put(path, place);
    }

    /// A file's place. Whether it is another than the one kept.
    pub(crate) fn put(&mut self, path: &Path, mut place: Place) -> bool {
        let at = self.files.values().map(|p| p.at).max().unwrap_or(0);
        if let Some(was) = self.files.get(path) {
            place.at = was.at;
            if *was == place {
                return false;
            }
        }
        place.at = at + 1;
        self.files.insert(path.to_path_buf(), place);
        if self.files.len() > MOST {
            if let Some(old) = self.files.iter().min_by_key(|(_, p)| p.at).map(|(path, _)| path.clone()) {
                self.files.remove(&old);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_left_is_found_again_and_the_oldest_goes() {
        let mut kept = Kept::default();
        let at = |n: usize| serde_json::json!({"line": n});
        assert!(kept.leave(Path::new("/a.md"), at(3)) && !kept.leave(Path::new("/a.md"), at(3)));
        let back: Kept = serde_json::from_value(serde_json::to_value(&kept).unwrap()).unwrap();
        assert_eq!(back.left[Path::new("/a.md")].1, at(3));
        for n in 0..MOST {
            kept.leave(&PathBuf::from(format!("/{n}.md")), at(n));
        }
        assert!(!kept.left.contains_key(Path::new("/a.md")) && kept.left.len() == MOST);
    }

    #[test]
    fn a_place_is_kept_by_its_file_and_the_oldest_goes() {
        let mut kept = Kept::default();
        let place = Place { page: 7, down: 0.25, turn: 1, two: true, ..Default::default() };
        assert!(kept.put(Path::new("/a.pdf"), place.clone()));
        assert!(!kept.put(Path::new("/a.pdf"), place.clone()));
        let back: Kept = serde_json::from_value(serde_json::to_value(&kept).unwrap()).unwrap();
        assert_eq!(back, kept);
        assert_eq!(back.of(Path::new("/a.pdf")).unwrap().page, 7);
        for n in 0..MOST {
            kept.put(&PathBuf::from(format!("/{n}.pdf")), Place { page: n, ..Default::default() });
        }
        assert!(kept.of(Path::new("/a.pdf")).is_none() && kept.files.len() == MOST);
    }
}
