//! What the window's foot says of a PDF: which page of how many, and how
//! large. What is done to its pages is in `pane/bar.rs`.

use super::*;

impl Reader {
    /// None of any while it is not open.
    pub(crate) fn which_page(&self) -> crate::viewer::PageAt {
        let all = if self.is_open() { self.doc().map_or(0, |d| d.len()) } else { 0 };
        crate::viewer::PageAt { here: if all > 0 { self.page_now() + 1 } else { 0 }, all }
    }

    pub(crate) fn size_now(&self) -> crate::viewer::SizeNow {
        crate::viewer::SizeNow { fit: self.fit, percent: self.layout.usual, fits: Some(crate::i18n::phrase("Fit Page")), wide: true, whole: Some(crate::i18n::phrase("Whole Page")) }
    }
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
