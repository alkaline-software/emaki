//! Where the keys take the caret that the engine has no way for: a screen
//! up or down, and a word of a script written with no spaces.

use gpui_base::words;

use super::*;

/// The line that stays in view from one screen to the next.
const STAYS: f32 = 40.;

/// Where a word before or after `off` begins or ends, in a run with a script
/// that puts no space between words: the engine takes all of it as one. None
/// where it holds no such letter and the engine's own rule is right.
pub(super) fn word_off(text: &str, off: usize, back: bool, engine: usize) -> Option<usize> {
    let (from, to) = if back { (engine, off) } else { (off, engine) };
    let run = text.get(from..to)?;
    if !run.chars().any(words::unspaced) {
        return None;
    }
    if back {
        let end = off - run.len() + run.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
        return Some(words::left(text, end)).filter(|at| (from..off).contains(at));
    }
    let end = words::right(text, off);
    let end = end + text[end..].len() - text[end..].trim_start_matches(' ').len();
    (off < end && end < to).then_some(end)
}

impl WordPane {
    /// A step over a word in Chinese, Japanese and the like, moving,
    /// selecting or deleting. Whether it was one.
    pub(super) fn word_key(&mut self, back: bool, extend: bool, deletes: bool, cx: &mut Context<Self>) -> bool {
        if self.session.math.is_some() || (deletes && !self.session.sel.is_collapsed()) {
            return false;
        }
        let at = self.session.sel.focus.clone();
        let Some(off) = self.session.doc.para_at(&at).and_then(|p| word_off(&p.text, at.off, back, if back { p.word_start(at.off) } else { p.word_end(at.off) })) else { return false };
        self.run("caret.set", json!({"pos": Pos { off, ..at }, "extend": extend || deletes}), cx);
        if deletes {
            self.run("text.delete", json!({}), cx);
        }
        true
    }

    /// A screen up or down, less a line, the caret keeping its place in the
    /// view. False where the caret is on no page.
    pub(super) fn page_key(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) -> bool {
        let layout = self.session.layout();
        let Some(caret) = layout.caret_on(&self.session.sel.focus, self.session.page_hint) else { return false };
        let (zoom, tops) = (self.zoom(&layout), Self::tops(&layout, self.zoom(&layout)));
        let view = f32::from(self.scroll.bounds().size.height);
        let step = (view - STAYS).max(STAYS) * if down { 1. } else { -1. };
        let x = self.session.goal_x.unwrap_or(caret.x);
        let to = tops[caret.page] + (caret.top + caret.height / 2.) * zoom + step;
        let page = tops.iter().rposition(|top| *top <= to).unwrap_or(0);
        let story = self.session.sel.focus.story;
        let Some(pos) = layout.hit(page, x, ((to - tops[page]) / zoom).clamp(0., layout.pages[page].h), story) else { return false };
        // The caret goes on, or to the end there is no more past.
        let on = if down { pos > self.session.sel.focus } else { pos < self.session.sel.focus };
        let pos = if on { pos } else if down { self.session.doc.end_of(story) } else { self.session.doc.start_of(story) };
        let off = self.scroll.offset();
        self.scroll.set_offset(point(off.x, (off.y - px(step)).clamp(-self.scroll.max_offset().y, px(0.))));
        self.session.page_hint = page;
        self.run("caret.set", json!({"pos": pos, "extend": extend}), cx);
        self.session.goal_x = Some(x);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::word_off;

    #[test]
    fn a_word_key_stops_at_each_chinese_word() {
        let text = "比较严重的问题。";
        // The engine's rule takes the sentence.
        let left = word_off(text, text.len(), true, 0).unwrap();
        assert_eq!(&text[left..], "问题。");
        let right = word_off(text, 0, false, text.len() - "。".len()).unwrap();
        assert_eq!(&text[..right], "比较");
        assert_eq!(word_off("one two", 7, true, 4), None);
    }
}
