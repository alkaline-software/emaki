//! What a card offers drawn small as it would come out: a page or a table made by the command that
//! is offered, laid out and drawn by the engine.

use super::*;

/// Words for a page drawn small, where what they say is not read.
pub(super) const LINES: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.";

/// A document's first page in a box of `size`, or so much of it from its top as is as wide as `size`
/// has it.
pub(super) fn pixels(doc: &wordcraft_doc::Document, (w, h): (f32, f32), scale: f32) -> Option<wordcraft_render::Rendered> {
    let laid = wordcraft_layout::layout(doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
    let page = laid.pages.first()?;
    let by = w / page.w.max(1.);
    Some(wordcraft_render::render_area(doc, page, 0., 0., page.w, h / by, by * scale, &wordcraft_render::RenderOptions { display: wordcraft_layout::display::DisplayOptions { dim_header: false, ..Default::default() }, ..Default::default() }))
}

fn drawn(doc: &wordcraft_doc::Document, size: (f32, f32), scale: f32) -> Option<Arc<RenderImage>> {
    let mut shot = pixels(doc, size, scale)?;
    crate::widgets::blue_first(&mut shot.pixels);
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(shot.width, shot.height, shot.pixels)?)])))
}

impl WordPane {
    /// Many of them at once, each by its key, on as many cores as there are: a hundred of them one
    /// after another held the window for a quarter of a second.
    pub(super) fn littles(&mut self, keys: Vec<String>, size: (f32, f32), window: &Window, make: impl Fn(usize) -> Option<wordcraft_doc::Document> + Sync) {
        let scale = window.scale_factor();
        let due: Vec<usize> = (0..keys.len()).filter(|ix| !self.maths.contains_key(&format!("little-{}", keys[*ix]))).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let made = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|threads| {
            for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).min(due.len()) {
                threads.spawn(|| {
                    while let Some(ix) = due.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let one = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drawn(&make(*ix)?, size, scale))).ok().flatten();
                        if let Ok(mut made) = made.lock() {
                            made.push((*ix, one));
                        }
                    }
                });
            }
        });
        for (ix, one) in made.into_inner().unwrap_or_default() {
            self.maths.insert(format!("little-{}", keys[ix]), one);
        }
    }

    pub(super) fn little_there(&self, key: &str) -> Option<Arc<RenderImage>> {
        self.maths.get(&format!("little-{key}")).cloned().flatten()
    }

    /// A small picture of what `make` makes, kept once it is made (with the equations' own).
    pub(super) fn little(&mut self, key: String, size: (f32, f32), window: &Window, make: impl FnOnce() -> Option<wordcraft_doc::Document>) -> Option<Arc<RenderImage>> {
        let scale = window.scale_factor();
        self.maths.entry(format!("little-{key}")).or_insert_with(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drawn(&make()?, size, scale))).ok().flatten()).clone()
    }
}

#[cfg(test)]
mod tests {
    /// A file's pages as they are drawn here, for a look beside Word's own: `FILE_VIEW_DRAW=<docx> FILE_VIEW_MADE=<folder> cargo test -p file-view a_file_as_pages -- --ignored`.
    #[test]
    #[ignore = "wants a file"]
    fn a_file_as_pages() {
        let path = std::env::var("FILE_VIEW_DRAW").expect("a file");
        let doc = wordcraft_docx::read(&std::fs::read(&path).unwrap()).unwrap();
        crate::office_faces::leave("again", "docx", &wordcraft_docx::write(&doc).unwrap());
        let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
        for (i, page) in laid.pages.iter().enumerate().take(8) {
            let shot = wordcraft_render::render_area(&doc, page, 0., 0., page.w, page.h, 60. / 72., &Default::default());
            crate::office_faces::leave(&format!("page {}", i + 1), "png", &shot.to_png());
        }
    }
    /// A folder's documents as PDFs, to be measured against Word's own: `FILE_VIEW_DRAW=<folder> FILE_VIEW_MADE=<folder> cargo test -p file-view a_folder_as_pdfs -- --ignored`.
    #[test]
    #[ignore = "wants a folder"]
    fn a_folder_as_pdfs() {
        for path in std::fs::read_dir(std::env::var("FILE_VIEW_DRAW").expect("a folder")).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")) {
            let doc = wordcraft_docx::read(&std::fs::read(&path).unwrap()).unwrap();
            crate::office_faces::leave(&path.file_stem().unwrap().to_string_lossy(), "pdf", &wordcraft_pdf::export(&doc, &Default::default()).unwrap());
        }
    }
    /// What of a document is another after another program saved it: `FILE_VIEW_BEFORE=<folder of ours> FILE_VIEW_AFTER=<the same, saved by Word> cargo test -p file-view saved_by_another -- --ignored --nocapture`.
    #[test]
    #[ignore = "wants two folders"]
    fn saved_by_another() {
        use wordcraft_doc::{InlineObject, StoryRef};
        let told = |path: &std::path::Path| -> Vec<String> {
            let doc = wordcraft_docx::read(&std::fs::read(path).unwrap()).unwrap();
            let mut out = vec![format!("text {}", doc.plain_text(StoryRef::Body)), format!("media {}", doc.media.len()), format!("merge {:?}", doc.settings.mail_merge.as_ref().map(|m| m.kind.clone())), format!("sections {}", doc.sections().len()), format!("revisions {}", doc.revisions.len().min(1)), format!("watermark {}", wordcraft_docx::watermark::of(&doc).is_some())];
            let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|k| StoryRef::Part(*k)));
            for story in stories {
                for path in doc.para_paths(story) {
                    for o in &doc.para(story, &path).unwrap().objects {
                        out.push(match o {
                            InlineObject::Shape { kind, w, h, fill, stroke, float, extra, .. } => format!("shape {kind:?} {:?} {w:.0}x{h:.0} {fill:?} {stroke:?} {:?} {:?} {} {} {:.0}", extra.preset, float.wrap, float.h_align, float.name, float.hidden, float.rot),
                            InlineObject::Image { w, h, float, crop, .. } => format!("picture {w:.0}x{h:.0} {:?} {:?} {} {} {crop:?}", float.wrap, float.h_align, float.name, float.hidden),
                            InlineObject::Graphic { w, h, float, graphic, .. } => format!("graphic {:?} {w:.0}x{h:.0} {:?} {:.0}", graphic.kind, float.wrap, float.rot),
                            InlineObject::Group { w, h, children, float, .. } => format!("group {w:.0}x{h:.0} {} {:?}", children.len(), float.wrap),
                            InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => format!("field {}", instr.trim()),
                            InlineObject::ControlStart { control } => format!("control {}", control.kind.name()),
                            InlineObject::NoteRef { kind, .. } => format!("note {kind:?}"),
                            _ => continue,
                        });
                    }
                }
            }
            out
        };
        let (before, after) = (std::env::var("FILE_VIEW_BEFORE").unwrap(), std::env::var("FILE_VIEW_AFTER").unwrap());
        for file in std::fs::read_dir(&after).unwrap().flatten() {
            let (a, b) = (told(&std::path::Path::new(&before).join(file.file_name())), told(&file.path()));
            let apart: Vec<String> = a.iter().filter(|x| !b.contains(x)).map(|x| format!("  - {x}")).chain(b.iter().filter(|x| !a.contains(x)).map(|x| format!("  + {x}"))).collect();
            println!("{:?}: {}", file.file_name(), if apart.is_empty() { "the same".into() } else { format!("\n{}", apart.join("\n")) });
        }
    }
}
