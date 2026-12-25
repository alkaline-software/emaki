//! A `.typ` file set by Typst itself, as `typst compile` sets it: its own
//! page, its own look. What it reads beside it (another `.typ`, a picture, a
//! table of data) is found from its root (`root_of`): the project's folder,
//! its own, or as far over it as it names. Nothing outside that is read, nor
//! what is hidden in it. A package is read where Typst keeps those it has
//! fetched, and is never fetched here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use typst::diag::{FileError, FileResult, PackageError, Severity};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook, FontInfo};
use typst::utils::LazyHash;
use typst::{Library, World, WorldExt};
use typst_layout::PagedDocument;

use super::set::{carried, library, machine, machine_face, STACK};
use super::Pages;

struct Project {
    root: PathBuf,
    main: Source,
    book: LazyHash<FontBook>,
    fonts: Vec<Slot>,
    read: Mutex<HashMap<FileId, FileResult<Bytes>>>,
}

/// A face Typst may ask for: one carried, or the machine's, read once it is
/// asked for.
enum Slot {
    Here(Font),
    At(PathBuf, u32),
}

/// What each of the machine's faces is, which Typst chooses one by. Reading
/// them all takes about a second, once.
fn infos() -> &'static [(PathBuf, u32, FontInfo)] {
    static KEPT: OnceLock<Vec<(PathBuf, u32, FontInfo)>> = OnceLock::new();
    KEPT.get_or_init(|| {
        let faces = machine().faces().filter_map(|f| match &f.source {
            fontdb::Source::File(path) => Some((path.clone(), f.index)),
            _ => None,
        });
        faces.filter_map(|(path, face)| Some((FontInfo::new(super::set::mapped(&path)?.as_slice(), face)?, path, face))).map(|(info, path, face)| (path, face, info)).collect()
    })
}

/// Where Typst keeps the packages it has fetched, and those a person put
/// there.
fn packages() -> Vec<PathBuf> {
    [dirs::data_dir(), dirs::cache_dir()].into_iter().flatten().map(|d| d.join("typst/packages")).collect()
}

impl Project {
    fn path_of(&self, id: FileId) -> FileResult<PathBuf> {
        let root = match id.root() {
            VirtualRoot::Project => self.root.clone(),
            VirtualRoot::Package(spec) => {
                let folder = format!("{}/{}/{}", spec.namespace, spec.name, spec.version);
                packages().into_iter().map(|p| p.join(&folder)).find(|p| p.is_dir()).ok_or_else(|| FileError::Package(PackageError::NotFound(spec.clone())))?
            }
        };
        // What is hidden outside the document's folder is not the document's.
        let path = id.vpath().realize(&root).map_err(|_| FileError::AccessDenied)?;
        let hidden = path.strip_prefix(&root).is_ok_and(|p| p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')));
        if hidden { Err(FileError::AccessDenied) } else { Ok(path) }
    }

    fn bytes(&self, id: FileId) -> FileResult<Bytes> {
        if let Some(known) = self.read.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
            return known.clone();
        }
        let read = self.path_of(id).and_then(|path| std::fs::read(&path).map(Bytes::new).map_err(|e| FileError::from_io(e, &path)));
        self.read.lock().unwrap_or_else(|e| e.into_inner()).insert(id, read.clone());
        read
    }
}

impl World for Project {
    fn library(&self) -> &LazyHash<Library> {
        library()
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            return Ok(self.main.clone());
        }
        let bytes = self.bytes(id)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| FileError::InvalidUtf8)?;
        Ok(Source::new(id, text.trim_start_matches('\u{feff}').to_string()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.bytes(id)
    }

    fn font(&self, index: usize) -> Option<Font> {
        match self.fonts.get(index)? {
            Slot::Here(font) => Some(font.clone()),
            Slot::At(path, face) => machine_face(path, *face),
        }
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        use chrono::{Datelike as _, Timelike as _};
        let now = match offset {
            None => chrono::Local::now().naive_local(),
            Some(offset) => chrono::Utc::now().naive_utc() + chrono::Duration::seconds(offset.seconds() as i64),
        };
        let _ = now.hour();
        Datetime::from_ymd(now.year(), now.month() as u8, now.day() as u8)
    }
}

/// The folder a `.typ` file's own paths begin at: the project's, or its own,
/// or as far over it as its words go up (`../images/a.png`), which Typst's
/// command is told by hand (`--root`).
fn root_of(text: &str, path: &Path) -> PathBuf {
    let folder = path.parent().unwrap_or(Path::new("/"));
    let up = text.split('"').skip(1).step_by(2).map(|s| s.split('/').take_while(|p| *p == "..").count()).max().unwrap_or(0);
    let project = folder.ancestors().find(|d| d.join("typst.toml").is_file());
    let home = crate::paths::home();
    let over = folder.ancestors().take(up + 1).take_while(|d| *d == folder || (*d != home && home.parent() != Some(*d) && d.parent().is_some())).last();
    let roots = [project, over].into_iter().flatten().min_by_key(|d| d.components().count());
    roots.unwrap_or(folder).to_path_buf()
}

/// `text`, the document at `path`, set. Typst's own words where it refuses,
/// with the line they are about.
pub fn set(text: &str, path: &Path) -> Result<Pages, String> {
    std::thread::scope(|scope| {
        let work = || set_here(text, path);
        let worker = std::thread::Builder::new().name("typst".into()).stack_size(STACK).spawn_scoped(scope, work).map_err(|e| e.to_string())?;
        worker.join().map_err(|_| "Typst stopped on this file".to_string())?
    })
}

fn set_here(text: &str, path: &Path) -> Result<Pages, String> {
    let root = root_of(text, path);
    let within = VirtualPath::virtualize(&root, path).map_err(|_| "the file's place could not be read".to_string())?;
    let main = Source::new(RootedPath::new(VirtualRoot::Project, within).intern(), text.trim_start_matches('\u{feff}').to_string());
    let mut book = FontBook::new();
    let mut fonts = Vec::new();
    for font in carried().iter() {
        book.push(font.info().clone());
        fonts.push(Slot::Here(font.clone()));
    }
    for (path, face, info) in infos() {
        book.push(info.clone());
        fonts.push(Slot::At(path.clone(), *face));
    }
    let project = Project { root, main, book: LazyHash::new(book), fonts, read: Mutex::default() };
    let doc = typst::compile::<PagedDocument>(&project).output.map_err(|errors| {
        let Some(first) = errors.iter().find(|e| e.severity == Severity::Error) else { return "Typst refused it".to_string() };
        let line = first.span.id().filter(|id| *id == project.main()).and_then(|_| project.range(first.span)).and_then(|at| project.main.lines().byte_to_line(at.start));
        match line {
            Some(line) => format!("{}: {}", line + 1, first.message),
            None => first.message.to_string(),
        }
    })?;
    let bytes = typst_pdf::pdf(&doc, &typst_pdf::PdfOptions::default()).map_err(|errors| errors.first().map_or_else(|| "the file could not be made".to_string(), |e| e.message.to_string()))?;
    comemo::evict(8);
    Pages::made(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_set_by_typst_with_what_is_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("part.typ"), "#let said = [Said beside it]").unwrap();
        let main = dir.path().join("a.typ");
        let made = set("#import \"part.typ\": said\n#set page(width: 100pt, height: 50pt, margin: 5pt)\n#said\n#pagebreak()\nTwo", &main).unwrap();
        assert_eq!((made.len(), made.size(0)), (2, Some((100., 50.))));
        // What is over its folder is read where it is named, and nothing
        // hidden. What is wrong is said with its line.
        for name in ["out.txt", ".key"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        let inner = dir.path().join("in");
        std::fs::create_dir(&inner).unwrap();
        assert!(set("#read(\"../out.txt\")", &inner.join("b.typ")).is_ok());
        assert!(set("#read(\"../.key\")", &inner.join("b.typ")).is_err());
        let why = set("One\n\n#nothing()", &main).err().unwrap();
        assert!(why.starts_with("3: "), "{why}");
    }
}
