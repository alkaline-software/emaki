//! How Review shows what was changed: all of it marked; Word's Simple Markup, which is the document as it reads with a red bar beside each line that has a change; or nothing said. A press on a bar goes from one of the first two to the other, as in Word.

use super::*;
use crate::menu::Entry;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shown {
    All,
    Simple,
    None,
}

impl Shown {
    pub(super) const ALL: [Shown; 3] = [Shown::Simple, Shown::All, Shown::None];

    pub(super) fn id(self) -> &'static str {
        match self {
            Shown::All => "all",
            Shown::Simple => "simple",
            Shown::None => "none",
        }
    }

    pub(super) fn row(self, on: bool) -> Entry {
        let (icon, words) = match self {
            Shown::All => ("icons/git-diff.svg", phrase("All Markup")),
            Shown::Simple => ("icons/blockquote.svg", phrase("Simple Markup")),
            Shown::None => ("icons/file-text.svg", phrase("No Markup")),
        };
        Entry::Choice { id: format!("markup:{}", self.id()).into(), icon, label: t(words).into(), picture: false, chosen: on }
    }
}

/// How near a bar a press is on it, in points of the page.
const NEAR: f32 = 5.;

impl WordPane {
    pub(super) fn shown(&self) -> Shown {
        match (self.session.view.show_markup, self.simple) {
            (true, _) => Shown::All,
            (_, true) => Shown::Simple,
            _ => Shown::None,
        }
    }

    pub(super) fn show_changes(&mut self, how: Shown, cx: &mut Context<Self>) {
        self.simple = how == Shown::Simple;
        self.run("review.markup", json!({ "value": if how == Shown::All { "allMarkup" } else { "noMarkup" } }), cx);
        self.show_comment();
        cx.notify();
    }

    /// Whether a bar beside a changed line is under a point of a page.
    pub(super) fn bar_at(&mut self, page: usize, x: f32, y: f32) -> bool {
        if self.shown() == Shown::None {
            return false;
        }
        let layout = self.session.layout();
        let Some(page) = layout.pages.get(page) else { return false };
        // The bars are off the words, in the margins: most points are nowhere near one.
        if x > page.body.x - 9. + NEAR && x < page.body.right() + 9. - NEAR {
            return false;
        }
        wordcraft_layout::display::changed_lines(&self.session.doc, page, &Default::default()).iter().any(|(at, top, foot)| (x - at).abs() <= NEAR && y >= *top && y <= *foot)
    }
}
