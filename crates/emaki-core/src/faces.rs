//! The faces fetched when the person asks for one. The app carries
//! only what a new install is drawn with: every other face its settings
//! offer is a pack, a zip of its files and its license, fetched at its
//! tile's press and kept in `<home>/fonts/<key>/` from then on. The packs
//! are the studio's, on a release of its standards' repository
//! (`packs.rs`), the same for every product.
//!
//! - A pack is checked against the SHA-256 the app was built with, so only
//!   the files made for it are ever read as a face.
//! - A pack is unpacked beside its folder and renamed into place, so a
//!   folder that is there is whole; `has` is all the window asks.
//! - Nothing is ever taken back out: the window maps a face's file for
//!   as long as it runs (`fonts::install`).

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use crate::packs::PACKS;
use crate::packs::RELEASE;
use crate::paths;

/// A face's pack: the key its tile has, the zip's size and its SHA-256.
pub struct Pack {
    pub key: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// Where the packs are: the release the app was built with, or for a
/// script the address `EMAKI_FONTS` names.
fn base() -> String {
    std::env::var("EMAKI_FONTS").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| RELEASE.into())
}

/// The pack of a face, if it is fetched rather than carried.
pub fn pack(key: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|p| p.key == key)
}

/// The folder the fetched faces are kept in.
pub fn dir() -> PathBuf {
    paths::root().join("fonts")
}

/// Whether a face's pack is here, whole.
pub fn has(key: &str) -> bool {
    dir().join(key).is_dir()
}

/// The font files of a face that is here, in name order.
pub fn files(key: &str) -> Vec<PathBuf> {
    files_in(&dir().join(key))
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut out: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| is_face(p)).collect();
    out.sort();
    out
}

/// Every face that is here, by key.
pub fn here() -> Vec<&'static str> {
    PACKS.iter().filter(|p| has(p.key)).map(|p| p.key).collect()
}

fn is_face(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
}

/// Fetch a face's pack, check it and unpack it into its folder,
/// reporting the bytes so far against the pack's size. Answers once the
/// folder is in place. A try that fails is tried again twice, a moment
/// apart: on a phone's network a pack of a dozen fetched at once failed
/// now and then, and came at the next press.
pub fn fetch(pack: &Pack, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let mut last = String::new();
    for wait in [0, 1, 3] {
        std::thread::sleep(std::time::Duration::from_secs(wait));
        match fetch_once(pack, progress) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The pack comes to a file beside the faces' folder, its sum taken as it
/// comes, and each face goes from the file to its own: nothing larger
/// than a buffer is held. Held whole, a pack of the faces of Chinese and
/// each face read out of it whole left the allocator keeping 97 MB it
/// had freed, for as long as the app ran (`docs/optimize.md`).
fn fetch_once(pack: &Pack, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let root = dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let zip_path = root.join(format!(".{}.zip", pack.key));
    let got = (|| {
        let url = format!("{}/{}.zip", base(), pack.key);
        let response = crate::update::agent(true).get(&url).call().map_err(crate::update::describe)?;
        let mut reader = response.into_reader().take(pack.bytes + 1);
        let mut file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut came = 0u64;
        progress(0, pack.bytes);
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
            came += n as u64;
            progress(came, pack.bytes);
        }
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if came != pack.bytes || sum != pack.sha256 {
            return Err("the file that came is not the one expected".to_string());
        }
        unpack(&root, pack.key, std::fs::File::open(&zip_path).map_err(|e| e.to_string())?)
    })();
    let _ = std::fs::remove_file(&zip_path);
    got
}

/// A checked pack's faces and license written into a folder beside the
/// face's, which is then renamed to it.
fn unpack(root: &Path, key: &str, zip: impl Read + std::io::Seek) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let part = root.join(format!(".{key}.part"));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(zip).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // Only a file's own name, never a path the zip names.
        let Some(name) = entry.enclosed_name().and_then(|p| p.file_name().map(PathBuf::from)) else { continue };
        let keep = is_face(&name) || name.extension().is_some_and(|e| e == "txt");
        if !entry.is_file() || !keep {
            continue;
        }
        let mut out = std::fs::File::create(part.join(name)).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    let dest = root.join(key);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_unpacks_its_faces_alone() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let mut made = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut made));
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [("deep/Face-Regular.ttf", "a"), ("Face-OFL.txt", "b"), ("script.sh", "c"), ("../Face-Bold.otf", "d")] {
                w.start_file(name, o).unwrap();
                std::io::Write::write_all(&mut w, body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        unpack(root, "face", std::io::Cursor::new(&made)).unwrap();
        let names: Vec<String> = std::fs::read_dir(root.join("face")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"Face-Regular.ttf".to_string()) && names.contains(&"Face-OFL.txt".to_string()));
        assert!(!names.iter().any(|n| n == "script.sh" || n == "Face-Bold.otf"));
        assert_eq!(files_in(&root.join("face")).len(), 1);
        assert!(!root.join(".face.part").exists());
    }

    #[test]
    fn every_pack_is_named_once_with_a_sum() {
        for (i, p) in PACKS.iter().enumerate() {
            assert!(PACKS[..i].iter().all(|q| q.key != p.key), "{} twice", p.key);
            assert_eq!(p.sha256.len(), 64, "{}", p.key);
            assert!(p.bytes > 0);
        }
    }
}
