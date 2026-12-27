//! What the window's foot says of a PDF: which page of how many, and how
//! large. What is done to its pages is in `pane/bar.rs`.

use super::*;

impl Reader {
    /// None of any while it is not open.
    pub(crate) fn which_page(&self) -> crate::viewer::PageAt {
        let all = if self.is_open() { self.doc().map_or(0, |d| d.len()) } else { 0 };
        crate::viewer::PageAt { here: if all > 0 { self.picked_at().filter(|_| self.contact.on).unwrap_or_else(|| self.page_now()) + 1 } else { 0 }, all }
    }

    /// The file its words are counted in, once it is open.
    pub(crate) fn to_count(&self) -> Option<Arc<super::file::Doc>> {
        self.is_open().then(|| self.doc().cloned()).flatten()
    }

    pub(crate) fn size_now(&self) -> crate::viewer::SizeNow {
        if self.contact.on {
            let percent = self.contact_percent();
            return crate::viewer::SizeNow { fit: crate::size::Fit::At(percent), percent, fits: Some(crate::i18n::phrase("Fit Page")), wide: true, whole: Some(crate::i18n::phrase("Whole Page")) };
        }
        crate::viewer::SizeNow { fit: self.fit, percent: self.layout.usual, fits: Some(crate::i18n::phrase("Fit Page")), wide: true, whole: Some(crate::i18n::phrase("Whole Page")) }
    }
}

/// The words of every page. None where the file was put away meanwhile: it is
/// held for one page at a time.
pub(crate) fn count_words(doc: &std::sync::Weak<super::file::Doc>) -> Option<usize> {
    let mut all = 0;
    for page in 0..doc.upgrade()?.len() {
        let doc = doc.upgrade()?;
        let words = match doc.words_now(page) {
            Some(words) => words,
            None => Arc::new(super::words::read(&doc, page, &hayro::hayro_interpret::InterpreterCache::new())),
        };
        all += wordcraft_doc::count_words(&words.text(0..usize::MAX));
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_of_the_strip_has_its_keys() {
        for id in ["pdf-go", "pdf-right", "pdf-left", "pdf-back", "pdf-forward", "pdf-next", "pdf-previous", "pdf-fit"] {
            assert!(!crate::shortcuts::signs(id).is_empty(), "{id}");
        }
    }
}
