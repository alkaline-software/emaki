//! ↑ in an empty composer: what was sent in this session comes back, the last first, and ↑ and ↓ go through it (`docs/composer.md`, Messages sent before).

use emaki_core::model::{Round, Source};

use super::*;

/// The message of before the composer holds.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Recall {
    key: String,
    /// How many of the messages came after it.
    back: usize,
    /// As it was put there: once a word of it is another, or the caret has been moved in it, it is the person's own text and the arrows are the caret's.
    words: String,
}

/// A message the person sent, as they typed it.
fn typed(r: &Round) -> Option<String> {
    let words = r.prompt.trim();
    match r.source {
        _ if words.is_empty() => None,
        Source::User | Source::Web | Source::Command => Some(words.to_string()),
        Source::Shell => Some(format!("!{words}")),
        Source::Peer | Source::System => None,
    }
}

/// Which message an arrow goes to from the one `back` (none for the empty composer), of `n`: `Some(None)` is the empty composer again, and `None` is nowhere, the key being the caret's.
fn step(back: Option<usize>, up: bool, n: usize) -> Option<Option<usize>> {
    match (back, up) {
        (None, true) => (n > 0).then_some(Some(0)),
        (Some(b), true) => Some(Some((b + 1).min(n.saturating_sub(1)))),
        (Some(0), false) => Some(None),
        (Some(b), false) => Some(Some(b - 1)),
        (None, false) => None,
    }
}

impl Workbench {
    /// What was sent in the session showing, oldest first, one said twice in a row once, each with its round where it has one.
    fn sent_before(&self) -> Vec<(String, Option<Arc<Round>>)> {
        let mut out: Vec<(String, Option<Arc<Round>>)> = Vec::new();
        for r in self.shown_session().map(|s| s.rounds.as_slice()).unwrap_or_default() {
            if let Some(words) = typed(r).filter(|w| out.last().is_none_or(|(last, _)| last != w)) {
                out.push((words, Some(Arc::clone(r))));
            }
        }
        // A command that acts by itself is in no round.
        if let Some((_, words, _)) = self.last_sent.as_ref().filter(|(key, words, _)| Some(key) == self.selected.as_ref() && !words.is_empty()) {
            if !out.iter().rev().take(3).any(|(w, _)| w == words) {
                out.push((words.clone(), None));
            }
        }
        out
    }

    /// Whether a card of the session showing waits on an answer: its keys are Return and the arrows, on an empty composer.
    fn card_waits(&self) -> bool {
        let Some(r) = self.selected_ref() else { return false };
        self.term_open.is_some() || self.dialog_seen.as_ref().is_some_and(|(sid, _)| *sid == r.session_id) || self.permissions.iter().any(|(sid, _)| *sid == r.session_id)
    }

    /// ↑ or ↓ in the composer, once the slash list has not taken it. Says whether it was gone through what was sent.
    pub(super) fn recall_step(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.page != Page::Session || self.card_waits() {
            return false;
        }
        let (words, caret, chosen) = {
            let e = self.composer.read(cx);
            (e.value().to_string(), e.cursor(), !e.selected_range().is_empty())
        };
        let on = self.recall.clone().filter(|r| Some(&r.key) == self.selected.as_ref() && r.words == words && caret == words.len() && !chosen);
        if on.is_none() && !(words.is_empty() && self.attachments.is_empty()) {
            return false;
        }
        let sent = self.sent_before();
        let back = on.as_ref().map(|r| r.back);
        let Some(to) = step(back, up, sent.len()) else { return false };
        if to == back {
            // The oldest: there is none before it.
            return true;
        }
        self.attachments.clear();
        match to.and_then(|b| sent.len().checked_sub(b + 1)).and_then(|ix| sent.get(ix)).cloned() {
            Some((words, round)) => {
                self.set_composer(words.clone(), words.len(), window, cx);
                // The list of commands is for one being typed.
                self.slash_closed = true;
                self.recall = self.selected.clone().zip(to).map(|(key, back)| Recall { key, back, words });
                if let Some(round) = round {
                    self.attach_from_round(&round, cx);
                }
            }
            None => {
                self.recall = None;
                self.set_composer(String::new(), 0, window, cx);
            }
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    // Not all of it: `gpui::test` would stand in for the attribute.
    use super::{step, typed};
    use emaki_core::model::{Round, Source};

    #[test]
    fn the_arrows_go_through_what_was_sent() {
        // Up to the oldest and no further, down past the newest to nothing.
        assert_eq!(step(None, true, 3), Some(Some(0)));
        assert_eq!(step(Some(0), true, 3), Some(Some(1)));
        assert_eq!(step(Some(2), true, 3), Some(Some(2)));
        assert_eq!(step(Some(2), false, 3), Some(Some(1)));
        assert_eq!(step(Some(0), false, 3), Some(None));
        // Nothing sent yet, and ↓ with nothing brought back, are the caret's.
        assert_eq!((step(None, true, 0), step(None, false, 3)), (None, None));
    }

    #[test]
    fn a_message_is_what_the_person_typed() {
        let round = |source, prompt: &str| Round { source, prompt: prompt.into(), ..Default::default() };
        assert_eq!(typed(&round(Source::User, " go on ")).as_deref(), Some("go on"));
        assert_eq!(typed(&round(Source::Shell, "git status")).as_deref(), Some("!git status"));
        assert_eq!(typed(&round(Source::Peer, "from another")), None);
        assert_eq!(typed(&round(Source::User, "  ")), None);
    }
}
