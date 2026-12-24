//! The grammars fetched for the languages the app does not carry. A
//! language's grammar, compiled to WebAssembly, comes with its queries and
//! licenses as a pack, fetched the first time a file of it asks and kept in
//! `<home>/grammars/<key>/` from then on. The packs are the studio's, on a
//! release of its standards' repository (`grammar_packs.rs`), the same for
//! every product.
//!
//! - A pack is checked against the SHA-256 the app was built with, so only
//!   the grammar made for it is ever run.
//! - A pack is unpacked beside its folder and renamed into place, so a
//!   folder that is there is whole; `has` is all the window asks.
//! - A file is matched to a language by its whole name, then by the end
//!   of its name (`Dockerfile.dev`), then by its extension.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use crate::grammar_packs::GRAMMARS;
use crate::grammar_packs::RELEASE;
use crate::paths;

/// A language whose grammar is fetched: its key (the folder, the pack and
/// the name the highlighter knows it by), its name, the name its grammar
/// calls itself by, the files that are written in it, and the zip's size
/// and SHA-256.
pub struct Grammar {
    pub key: &'static str,
    pub name: &'static str,
    pub symbol: &'static str,
    pub extensions: &'static [&'static str],
    pub globs: &'static [&'static str],
    pub bytes: u64,
    pub sha256: &'static str,
}

/// What a language that is here is made of.
pub struct Here {
    pub wasm: Vec<u8>,
    pub highlights: String,
    pub injections: String,
    pub locals: String,
}

/// Where the packs are: the release the app was built with, or for a
/// script the address `STUDIO_GRAMMARS` names.
fn base() -> String {
    std::env::var("STUDIO_GRAMMARS").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| RELEASE.into())
}

/// The language a key names.
pub fn named(key: &str) -> Option<&'static Grammar> {
    GRAMMARS.iter().find(|g| g.key == key)
}

/// Extensions two languages have, and whose a file of it most likely is.
const SHARED: &[(&str, &str)] = &[("cl", "opencl"), ("fs", "fsharp")];

/// Whether a name is one a glob stands for, a star being any run of
/// letters wherever it is: `BUILD.*`, `*.blade.php`, `.*ignore`. Capitals
/// count: `BUILD.bazel` is Bazel's and `build.gradle` is not.
fn fits(glob: &str, name: &str) -> bool {
    let Some((start, rest)) = glob.split_once('*') else { return glob == name };
    let Some(mut left) = name.strip_prefix(start) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let end = parts.pop().unwrap_or("");
    for part in parts {
        let Some(at) = left.find(part) else { return false };
        left = &left[at + part.len()..];
    }
    left.len() >= end.len() && left.ends_with(end) && !(end.is_empty() && left.is_empty())
}

/// The language a file is written in, by its name.
pub fn for_path(path: &str) -> Option<&'static Grammar> {
    let name = Path::new(path).file_name()?.to_string_lossy().to_string();
    let lower = name.to_ascii_lowercase();
    // A whole name, then a name with a star in it (`BUILD.*`, `.*ignore`).
    let by_glob = |exact: bool| {
        GRAMMARS.iter().find(|g| {
            g.globs.iter().any(|glob| !glob.contains('/') && exact != glob.contains('*') && fits(glob, &name))
        })
    };
    if let Some(g) = by_glob(true).or_else(|| by_glob(false)) {
        return Some(g);
    }
    if let Some((_, key)) = SHARED.iter().find(|(ext, _)| lower.rsplit_once('.').is_some_and(|(_, e)| e == *ext)) {
        return named(key);
    }
    // The longest extension that is one: `.d.ts` before `.ts`.
    let mut best: Option<(&'static Grammar, usize)> = None;
    for g in GRAMMARS {
        for ext in g.extensions {
            let fits = lower.len() > ext.len() + 1 && lower.ends_with(ext) && lower.as_bytes()[lower.len() - ext.len() - 1] == b'.';
            if fits && best.is_none_or(|(_, n)| ext.len() > n) {
                best = Some((g, ext.len()));
            }
        }
    }
    best.map(|(g, _)| g)
}

/// The folder the fetched grammars are kept in.
pub fn dir() -> PathBuf {
    paths::root().join("grammars")
}

/// Whether a language's pack is here, whole.
pub fn has(key: &str) -> bool {
    dir().join(key).join("grammar.wasm").is_file()
}

/// Every language that is here.
pub fn here() -> Vec<&'static Grammar> {
    GRAMMARS.iter().filter(|g| has(g.key)).collect()
}

/// A language that is here, read.
pub fn read(key: &str) -> Option<Here> {
    let folder = dir().join(key);
    let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
    Some(Here { wasm: std::fs::read(folder.join("grammar.wasm")).ok()?, highlights: text("highlights.scm"), injections: text("injections.scm"), locals: text("locals.scm") })
}

/// Fetch a language's pack, check it and unpack it into its folder,
/// reporting the bytes so far against the pack's size. Answers once the
/// folder is in place. A try that fails is tried again twice, a moment
/// apart.
pub fn fetch(grammar: &Grammar, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let mut last = String::new();
    for wait in [0, 1, 3] {
        std::thread::sleep(std::time::Duration::from_secs(wait));
        match fetch_once(grammar, progress) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The pack comes to a file beside the grammars' folder, its sum taken as
/// it comes; nothing larger than a buffer is held.
fn fetch_once(grammar: &Grammar, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let root = dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let zip_path = root.join(format!(".{}.zip", grammar.key));
    let got = (|| {
        let url = format!("{}/{}.zip", base(), grammar.key);
        let response = crate::update::agent(true).get(&url).call().map_err(crate::update::describe)?;
        let mut reader = response.into_reader().take(grammar.bytes + 1);
        let mut file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut came = 0u64;
        progress(0, grammar.bytes);
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
            came += n as u64;
            progress(came, grammar.bytes);
        }
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if came != grammar.bytes || sum != grammar.sha256 {
            return Err("the file that came is not the one expected".to_string());
        }
        unpack(&root, grammar.key, std::fs::File::open(&zip_path).map_err(|e| e.to_string())?)
    })();
    let _ = std::fs::remove_file(&zip_path);
    got
}

/// Whether a pack's file is one a language is made of: its grammar, its
/// queries and its licenses.
fn kept(name: &Path) -> bool {
    let name = name.to_string_lossy();
    name == "grammar.wasm" || name.ends_with(".scm") || name.ends_with(".txt")
}

/// A checked pack's files written into a folder beside the language's,
/// which is then renamed to it.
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
        if !entry.is_file() || !kept(&name) {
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
    fn a_pack_unpacks_its_grammar_alone() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let mut made = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut made));
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [("grammar.wasm", "a"), ("highlights.scm", "b"), ("LICENSE.txt", "c"), ("script.sh", "d"), ("../other.scm", "e")] {
                w.start_file(name, o).unwrap();
                std::io::Write::write_all(&mut w, body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        unpack(root, "lang", std::io::Cursor::new(&made)).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(root.join("lang")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["LICENSE.txt", "grammar.wasm", "highlights.scm"]);
        assert!(!root.join(".lang.part").exists());
    }

    #[test]
    fn every_pack_is_named_once_with_a_sum() {
        for (i, g) in GRAMMARS.iter().enumerate() {
            assert!(GRAMMARS[..i].iter().all(|h| h.key != g.key), "{} twice", g.key);
            assert_eq!(g.sha256.len(), 64, "{}", g.key);
            assert!(g.bytes > 0 && !g.symbol.is_empty());
        }
    }

    #[test]
    fn a_file_finds_its_language_by_name_then_extension() {
        let key = |p: &str| for_path(p).map(|g| g.key);
        assert_eq!(key("/a/main.gleam"), Some("gleam"));
        assert_eq!(key("/a/git-rebase-todo"), Some("git-rebase"));
        assert_eq!(key("/a/.gitattributes"), Some("git-attributes"));
        // A star at the start of a name, at its end and in the middle.
        for ignore in [".gitignore", ".dockerignore", "/a/.prettierignore"] {
            assert_eq!(key(ignore), Some("git-ignore"), "{ignore}");
        }
        assert_eq!(key("/a/home.blade.php"), Some("blade"));
        assert_eq!(key("/a/BUILD.bazel"), Some("starlark"));
        assert_eq!((key("/a/build.gradle"), key("/a/build")), (None, None));
        assert_eq!((key("/a/main.fs"), key("/a/blur.cl")), (Some("fsharp"), Some("opencl")));
        assert_eq!(key("/a/ignore.unknown-kind"), None);
        assert_eq!(key("/a/notes.unknown-kind"), None);
    }

    #[test]
    fn a_file_of_each_extension_finds_a_language_that_has_it() {
        for g in GRAMMARS {
            for ext in g.extensions.iter().filter(|e| !e.contains('.')) {
                let found = for_path(&format!("/a/file.{ext}")).unwrap_or_else(|| panic!(".{ext} finds no language"));
                assert!(found.extensions.contains(ext), ".{ext} found {}", found.key);
            }
        }
    }
}
