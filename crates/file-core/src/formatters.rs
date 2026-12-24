//! The studio's formatters that are programs, fetched for a person who
//! does not have one: from the program's own release, the file for this
//! system that the standards name with its SHA-256 (`formatter_packs.rs`),
//! kept in `~/.alkaline/formatters/<key>/<version>/` for every app of the
//! studio. A formatter that comes with a language's tools or needs another
//! program (rustfmt, gofmt, Prettier) is not fetched: the entry says what
//! it comes with and how it is had (`docs/grammars.md`, Editing).
//!
//! - A file is checked against the sum the app was built with, so only the
//!   program the standards name is ever run.
//! - The program is unpacked beside its folder and renamed into place, so a
//!   folder that is there is whole.
//! - A program on the person's own path is theirs and comes first
//!   (`editing::find_program`); the one fetched here is found after it.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use crate::formatter_packs::PROGRAMS;
use crate::paths;

/// A formatter that is a program: its key, its name, the program, its
/// version, its license and its project's page, the file of it for each
/// system it is fetched for, and, for one that is not fetched, what it
/// comes with.
pub struct Program {
    pub key: &'static str,
    pub name: &'static str,
    pub program: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    pub home: &'static str,
    pub sources: &'static [Source],
    pub needs: Option<Needs>,
}

/// The file of a formatter for one system (`macos-aarch64`, as Rust's
/// `std::env::consts` name the system and the processor), on its own
/// release, with its SHA-256 and size.
pub struct Source {
    pub system: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

/// What a formatter that is not fetched comes with, and the line that
/// installs it where there is one.
pub struct Needs {
    pub program: &'static str,
    pub how: &'static str,
}

/// The formatter a program is.
pub fn named(program: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|f| f.program == program)
}

/// This system, as the sources name it.
pub fn system() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

impl Program {
    /// The file of it for this system, where it is fetched for it.
    pub fn source(&self) -> Option<&'static Source> {
        let system = system();
        self.sources.iter().find(|s| s.system == system)
    }
}

/// The folder the fetched formatters are kept in, one for every app of the
/// studio: a copy whose own folder is overridden (`<APP>_HOME`) keeps its
/// own, and `ALKALINE_FORMATTERS` names another outright.
pub fn dir() -> PathBuf {
    if let Some(p) = std::env::var_os("ALKALINE_FORMATTERS").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let root = paths::root();
    if root.starts_with(paths::studio()) { paths::studio().join("formatters") } else { root.join("formatters") }
}

fn file_name(program: &str) -> String {
    if cfg!(windows) { format!("{program}.exe") } else { program.to_string() }
}

/// The fetched program, when it is here at the version the app names.
pub fn here(program: &str) -> Option<PathBuf> {
    let f = named(program)?;
    let path = dir().join(f.key).join(f.version).join(file_name(f.program));
    path.is_file().then_some(path)
}

/// Fetch a formatter's file for this system, check it and unpack its
/// program into its folder, reporting the bytes so far against the file's
/// size. Answers the program's path once it is in place. A try that fails
/// is tried again twice, a moment apart.
pub fn fetch(f: &Program, progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let source = f.source().ok_or_else(|| format!("{} is not fetched for this system", f.name))?;
    let mut last = String::new();
    for wait in [0, 1, 3] {
        std::thread::sleep(std::time::Duration::from_secs(wait));
        match fetch_once(f, source, progress) {
            Ok(path) => return Ok(path),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The file comes beside the formatters' folder, its sum taken as it
/// comes; nothing larger than a buffer is held.
fn fetch_once(f: &Program, source: &Source, progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let root = dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let file_path = root.join(format!(".{}.download", f.key));
    let got = (|| {
        let response = crate::update::agent(true).get(source.url).call().map_err(crate::update::describe)?;
        let mut reader = response.into_reader().take(source.bytes + 1);
        let mut file = std::fs::File::create(&file_path).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut came = 0u64;
        progress(0, source.bytes);
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
            came += n as u64;
            progress(came, source.bytes);
        }
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if came != source.bytes || sum != source.sha256 {
            return Err("the file that came is not the one expected".to_string());
        }
        unpack(&root, f, source.url, &file_path)
    })();
    let _ = std::fs::remove_file(&file_path);
    got
}

/// The program taken out of a checked file (a `.tar.gz`, a `.zip` or a
/// wheel, a `.gz` of the program alone, or the program itself), by its
/// name wherever the archive keeps it, into a folder beside its own that is
/// then renamed to it.
fn unpack(root: &Path, f: &Program, url: &str, file: &Path) -> Result<PathBuf, String> {
    let name = file_name(f.program);
    let part = root.join(format!(".{}.part", f.key));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let out = part.join(&name);
    let open = || std::fs::File::open(file).map_err(|e| e.to_string());
    let write = |from: &mut dyn Read| -> Result<(), String> {
        let mut to = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(from, &mut to).map(|_| ()).map_err(|e| e.to_string())
    };
    let named = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy() == name);
    if url.ends_with(".tar.gz") || url.ends_with(".tgz") {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(open()?));
        let mut found = false;
        for entry in archive.entries().map_err(|e| e.to_string())? {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path().map_err(|e| e.to_string())?.into_owned();
            if entry.header().entry_type().is_file() && named(&path) {
                write(&mut entry)?;
                found = true;
                break;
            }
        }
        if !found {
            return Err(format!("{name} is not in the file that came"));
        }
    } else if url.ends_with(".zip") || url.ends_with(".whl") {
        let mut archive = zip::ZipArchive::new(open()?).map_err(|e| e.to_string())?;
        let at = (0..archive.len()).find(|&i| archive.by_index(i).is_ok_and(|e| e.is_file() && e.enclosed_name().is_some_and(|p| named(&p))));
        let Some(at) = at else { return Err(format!("{name} is not in the file that came")) };
        write(&mut archive.by_index(at).map_err(|e| e.to_string())?)?;
    } else if url.ends_with(".gz") {
        write(&mut flate2::read::GzDecoder::new(open()?))?;
    } else {
        write(&mut open()?)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let dest = root.join(f.key).join(f.version);
    std::fs::create_dir_all(dest.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: Program = Program { key: "fmt", name: "Fmt", program: "fmt", version: "1.0", license: "MIT", home: "", sources: &[], needs: None };

    fn unpacked(url: &str, bytes: &[u8]) -> Vec<u8> {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("came");
        std::fs::write(&file, bytes).unwrap();
        let path = unpack(root.path(), &TEST, url, &file).unwrap();
        assert_eq!(path, root.path().join("fmt").join("1.0").join(file_name("fmt")));
        assert!(!root.path().join(".fmt.part").exists());
        std::fs::read(path).unwrap()
    }

    #[test]
    fn the_program_is_taken_out_of_each_kind_of_file() {
        let name = file_name("fmt");
        // A zip (and a wheel) with the program in a folder, beside another file.
        let mut zip_bytes = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("README.md", o).unwrap();
            std::io::Write::write_all(&mut w, b"readme").unwrap();
            w.start_file(format!("pkg/data/bin/{name}"), o).unwrap();
            std::io::Write::write_all(&mut w, b"zipped").unwrap();
            w.finish().unwrap();
        }
        assert_eq!(unpacked("https://x/fmt.zip", &zip_bytes), b"zipped");
        assert_eq!(unpacked("https://x/fmt.whl", &zip_bytes), b"zipped");
        // A tar.gz with the program in a folder.
        let mut tar_bytes = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tar_bytes, flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(5);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, format!("fmt-1.0/{name}"), &b"tared"[..]).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        assert_eq!(unpacked("https://x/fmt.tar.gz", &tar_bytes), b"tared");
        // A gz of the program alone, and the program itself.
        let mut gz_bytes = Vec::new();
        {
            let mut gz = flate2::write::GzEncoder::new(&mut gz_bytes, flate2::Compression::fast());
            std::io::Write::write_all(&mut gz, b"gzipped").unwrap();
            gz.finish().unwrap();
        }
        assert_eq!(unpacked("https://x/fmt-macos.gz", &gz_bytes), b"gzipped");
        assert_eq!(unpacked("https://x/fmt_v1_darwin_arm64", b"plain"), b"plain");
    }

    #[test]
    fn an_archive_without_the_program_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let mut zip_bytes = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            w.start_file("other", zip::write::SimpleFileOptions::default()).unwrap();
            w.finish().unwrap();
        }
        let file = root.path().join("came");
        std::fs::write(&file, zip_bytes).unwrap();
        assert!(unpack(root.path(), &TEST, "https://x/fmt.zip", &file).is_err());
        assert!(!root.path().join("fmt").exists());
    }

    #[test]
    fn every_formatter_is_named_once_and_each_program_has_an_entry() {
        let mut keys: Vec<&str> = PROGRAMS.iter().map(|f| f.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), PROGRAMS.len());
        for f in PROGRAMS {
            assert!(f.needs.is_some() || !f.sources.is_empty(), "{} is neither fetched nor said how to have", f.key);
            for s in f.sources {
                assert_eq!(s.sha256.len(), 64, "{} {}", f.key, s.system);
                assert!(s.url.starts_with("https://"), "{} {}", f.key, s.system);
            }
        }
        // Every program the studio formats with has its entry.
        for f in crate::editing::FORMATTERS {
            assert!(named(f.program).is_some(), "{} has no entry", f.program);
        }
    }
}
