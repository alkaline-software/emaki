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
    files: HashMap<PathBuf, Place>,
}

impl Default for Kept {
    fn default() -> Self {
        Kept { night: true, night_by_day: false, side: 200., deck: None, files: HashMap::new() }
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

impl Kept {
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
