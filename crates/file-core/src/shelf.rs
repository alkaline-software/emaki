//! Where the faces for Office's documents are kept, once for every app of the
//! studio: `~/.alkaline/office-fonts/`, a folder each. A copy with a folder
//! of its own (a test, a probe) keeps them there. What comes is held to a
//! checksum, and is unpacked beside its folder and renamed into place, so a
//! folder that is there is whole.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::paths;

pub fn shelf() -> PathBuf {
    let root = paths::root();
    if root.starts_with(paths::studio()) { paths::studio().join("office-fonts") } else { root.join("office-fonts") }
}

/// The folder of this name on it, where it is here.
pub fn folder(name: &str) -> Option<PathBuf> {
    Some(shelf().join(name)).filter(|d| d.is_dir())
}

/// A file fetched to `to` and checked, saying the bytes so far.
pub(crate) fn take(from: &str, bytes: u64, sha256: &str, to: &Path, progress: &dyn Fn(u64)) -> Result<(), String> {
    std::fs::create_dir_all(shelf()).map_err(|e| e.to_string())?;
    let response = crate::update::agent(true).get(from).call().map_err(crate::update::describe)?;
    let mut reader = response.into_reader().take(bytes + 1);
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut came = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
        came += n as u64;
        progress(came);
    }
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if came == bytes && sum == sha256 { Ok(()) } else { Err("the file that came is not the one expected".into()) }
}

/// The faces of a zip and its words (`words`, their extension) put in the folder of this name.
pub(crate) fn unpack(shelf: &Path, name: &str, words: &str, zip: impl Read + std::io::Seek) -> Result<PathBuf, String> {
    let part = shelf.join(format!(".{name}.part"));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(zip).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // Only a file's own name, never a path the zip names.
        let Some(file) = entry.enclosed_name().and_then(|p| p.file_name().map(PathBuf::from)) else { continue };
        let kept = file.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case(words));
        if !entry.is_file() || !kept {
            continue;
        }
        let mut out = std::fs::File::create(part.join(file)).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    let dest = shelf.join(name);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}
