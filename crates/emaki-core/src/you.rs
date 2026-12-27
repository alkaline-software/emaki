//! The person: their name and picture, kept once for every app of the
//! studio in `~/.alkaline/you/`, so a name or a picture set in one app is
//! the one every app shows (`docs/you.md`).
//!
//! `you.json` holds the name and the picture's file; the picture is kept
//! square beside it, with a copy for each size an app draws it at. An app
//! reads it at launch and again when it comes to the front, so a change
//! made in another app is there the next time this one is looked at.
//!
//! A copy whose own folder is overridden (a test, a probe) keeps the
//! person in that folder (`<root>/you`), so it never touches theirs;
//! `ALKALINE_YOU` names another folder outright.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::json;

use crate::paths;

/// The sizes the picture is drawn at, in points, in any app: a sidebar's
/// foot and a rail, and a settings row. Each copy is twice the points
/// across, for a dense screen.
pub const SIZES: [u32; 2] = [28, 40];

/// The person as the studio's apps know them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct You {
    /// The name they gave; empty, an app shows the account's first name.
    pub name: String,
    /// The picture, whole (512 a side at most); none, an app shows the
    /// name's first letter on its accent.
    pub picture: Option<PathBuf>,
}

impl You {
    /// The picture's file for a size it is drawn at: the copy made for
    /// it, or the whole picture until that copy is there.
    pub fn picture_at(&self, size: u32) -> Option<PathBuf> {
        let master = self.picture.as_ref()?;
        let copy = sized(master, size);
        Some(if copy.is_file() { copy } else { master.clone() })
    }
}

/// The folder the person is kept in.
pub fn folder() -> PathBuf {
    if let Some(p) = std::env::var_os("ALKALINE_YOU").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let root = paths::root();
    if root.starts_with(paths::studio()) { paths::studio().join("you") } else { root.join("you") }
}

fn file() -> PathBuf {
    folder().join("you.json")
}

/// The person as last kept; nobody yet when nothing is.
pub fn read() -> You {
    let Some(v) = paths::read_json(&file()) else { return You::default() };
    let name = v.get("name").and_then(|n| n.as_str()).unwrap_or_default().trim().to_string();
    let picture = v.get("picture").and_then(|p| p.as_str()).filter(|p| !p.is_empty()).map(|p| folder().join(p)).filter(|p| p.is_file());
    You { name, picture }
}

/// Held from the reading to the writing: the picture is kept off the
/// window's thread, and a name typed meanwhile is not lost to it.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write(name: &str, picture: Option<&Path>) -> Result<(), String> {
    let picture = picture.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    paths::write_json(&file(), &json!({ "name": name.trim(), "picture": picture })).map_err(|e| e.to_string())
}

/// Keep that name; the picture stays.
pub fn set_name(name: &str) -> Result<(), String> {
    let _alone = alone();
    let now = read();
    write(name, now.picture.as_deref())
}

/// Keep the picture in that file as the person's, cut square at its
/// middle and turned the way its camera says, under a name of its own
/// each time (so an image cache never answers with the one before); none,
/// the picture goes. The files of the picture before go either way.
/// Slow for a large photograph: called off the window's thread.
pub fn set_picture(from: Option<&Path>) -> Result<You, String> {
    let kept = match from {
        Some(from) => {
            std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
            let to = folder().join(format!("{stamp}.png"));
            keep(from, &to)?;
            Some(to)
        }
        None => None,
    };
    let _alone = alone();
    let now = read();
    write(&now.name, kept.as_deref())?;
    if let Some(old) = now.picture.filter(|old| Some(old) != kept.as_ref()) {
        for size in SIZES {
            let _ = std::fs::remove_file(sized(&old, size));
        }
        let _ = std::fs::remove_file(old);
    }
    Ok(read())
}

/// For an app that kept a name and a picture of its own before: they
/// become the person's when the person has neither yet. The app forgets
/// its own after either way. True when they were taken.
pub fn adopt(name: &str, picture: Option<&Path>) -> bool {
    let now = read();
    if !now.name.is_empty() || now.picture.is_some() || (name.trim().is_empty() && picture.is_none()) {
        return false;
    }
    if !name.trim().is_empty() && set_name(name).is_err() {
        return false;
    }
    if let Some(p) = picture.filter(|p| p.is_file()) {
        return set_picture(Some(p)).is_ok();
    }
    true
}

/// Where the copy of the picture made for a size is: beside it,
/// `<name>@<size>.png`.
pub fn sized(master: &Path, size: u32) -> PathBuf {
    let stem = master.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    master.with_file_name(format!("{stem}@{size}.png"))
}

/// The picture at `from` kept at `to`: square, 512 a side at most, and a
/// copy for each size scaled down with a filter that averages. Handed the
/// whole picture, the GPU samples a few of its pixels for each one it
/// draws, and a photograph came out harsh on a small disc.
fn keep(from: &Path, to: &Path) -> Result<(), String> {
    use image::ImageDecoder as _;
    let err = |e: image::ImageError| e.to_string();
    let mut decoder = image::ImageReader::open(from).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(err)?;
    let turn = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(err)?;
    picture.apply_orientation(turn);
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side);
    let master = if side > 512 { square.resize_exact(512, 512, image::imageops::FilterType::Lanczos3) } else { square };
    master.save(to).map_err(err)?;
    for size in SIZES {
        let px = size * 2;
        master.resize_to_fill(px, px, image::imageops::FilterType::Lanczos3).save(sized(to, size)).map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: the folder is read from the environment, which tests
    // running side by side would share.
    #[test]
    fn the_person_is_kept_once_and_adopted_once() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("ALKALINE_YOU", dir.path().join("you"));
        assert_eq!(read(), You::default());

        let wide = dir.path().join("wide.png");
        image::RgbImage::from_pixel(300, 200, image::Rgb([200, 40, 90])).save(&wide).unwrap();
        // An app's own name and picture become the person's while they
        // have none.
        assert!(adopt("Ana", Some(&wide)));
        let you = read();
        assert_eq!(you.name, "Ana");
        let first = you.picture.clone().unwrap();
        assert_eq!(image::image_dimensions(&first).unwrap(), (200, 200));
        assert_eq!(image::image_dimensions(you.picture_at(28).unwrap()).unwrap(), (56, 56));
        assert_eq!(image::image_dimensions(you.picture_at(40).unwrap()).unwrap(), (80, 80));
        // Another app's, later, does not replace them.
        assert!(!adopt("Bo", None));

        set_name("  Ana Lee ").unwrap();
        assert_eq!(read().name, "Ana Lee");
        assert_eq!(read().picture, Some(first.clone()));

        // A new picture takes the old one's files away; none, it goes.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = set_picture(Some(&wide)).unwrap().picture.unwrap();
        assert_ne!(second, first);
        assert!(!first.exists() && !sized(&first, 28).exists());
        assert_eq!(set_picture(None).unwrap().picture, None);
        assert!(!second.exists());
        assert_eq!(read().name, "Ana Lee");

        assert!(set_picture(Some(&dir.path().join("missing.png"))).is_err());
        std::env::remove_var("ALKALINE_YOU");
    }
}
