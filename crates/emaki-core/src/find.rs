//! Find inside one conversation: the ⌘F of the window.
//!
//! `search` answers "which sessions mention this" from the FTS index; this
//! answers "where in the one I am reading". It is a plain case-insensitive
//! substring match over the words every item of the conversation shows, each
//! place they stand a match of its own, and needs no index on disk.
//!
//! What an item shows is its reader's to say (`Reads`): the window draws
//! markdown, folds and cuts, and says the words as it draws them, so a match
//! here is a match it can light. The words are read once per session, off the
//! window's thread as the bar opens, and a letter typed costs one scan of
//! them.

use std::sync::Arc;

use crate::model::{Item, Round, Session, ToolCall};

/// One place a query stands: a round, the item in it, or the prompt when
/// `item` is `None`, the part of what that shows (`Doc::parts`), which of the
/// matches of that part it is, and where in its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hit {
    pub round: usize,
    pub item: Option<usize>,
    /// `None` where the words are the item's and nothing on the page has them
    /// (what a subagent's own tools gave back).
    pub part: Option<usize>,
    pub nth: usize,
    pub at: usize,
}

/// A text of an item's that the page draws by itself.
#[derive(Debug, Clone, Default)]
pub struct Part {
    /// What its reader calls it.
    pub name: String,
    /// Its words, folded as they are looked through, a line between two runs
    /// of them no match goes over.
    pub words: String,
}

/// What one prompt or item shows.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub parts: Vec<Part>,
    /// Its words the page has nowhere, folded.
    pub hidden: String,
    /// About how many lines of the page it takes, as it stands before
    /// anything of it is opened: how far one match is from another.
    pub lines: f32,
}

impl Doc {
    fn is_empty(&self) -> bool {
        self.hidden.trim().is_empty() && self.parts.iter().all(|p| p.words.trim().is_empty())
    }
}

/// How a conversation's words are read.
pub trait Reads: Sync {
    /// The prompt's (`item` is `None`) or an item's.
    fn read(&self, round: &Round, item: Option<usize>) -> Doc;
    /// A query, folded as the words are.
    fn fold(&self, query: &str) -> String {
        query.to_lowercase()
    }
}

/// Every text as it is written in the transcript.
pub struct AsWritten;

impl Reads for AsWritten {
    fn read(&self, round: &Round, item: Option<usize>) -> Doc {
        let words = match item.map(|jx| &round.items[jx]) {
            None => round.prompt.to_lowercase(),
            Some(Item::Text { md, .. } | Item::Thinking { md, .. }) => md.to_lowercase(),
            Some(Item::Notice { text, variant, .. }) => variant.said(text).to_lowercase(),
            Some(Item::Tool(call)) => tool_text(call).to_lowercase(),
        };
        Doc { lines: 1. + words.len() as f32 / 80., parts: vec![Part { name: String::new(), words }], hidden: String::new() }
    }
}

struct Read {
    item: Option<usize>,
    /// Changes with the item.
    stamp: u64,
    doc: Arc<Doc>,
}

/// Every searchable piece of one session, ready to be scanned, each round's
/// with the round it was made from.
pub struct FindIndex {
    rounds: Vec<(Arc<Round>, Arc<Vec<Read>>)>,
}

impl FindIndex {
    pub fn build(session: &Session) -> Self {
        Self::of(&session.rounds, None, &AsWritten)
    }

    /// The same of these rounds, those that are in `was` taken from it: a
    /// session read again after a write is the same rounds but for the last,
    /// and of that one, which an hour's turn makes a thousand items long, the
    /// same items but for the last.
    pub fn of(rounds: &[Arc<Round>], was: Option<&FindIndex>, reads: &dyn Reads) -> Self {
        let mut known: Vec<Option<Arc<Vec<Read>>>> = Vec::with_capacity(rounds.len());
        let mut jobs: Vec<(usize, Option<usize>, u64, Option<Arc<Doc>>)> = Vec::new();
        for (ix, rnd) in rounds.iter().enumerate() {
            let old = was.and_then(|w| w.rounds.get(ix));
            if let Some((_, docs)) = old.filter(|(r, _)| Arc::ptr_eq(r, rnd)) {
                known.push(Some(Arc::clone(docs)));
                continue;
            }
            known.push(None);
            for item in std::iter::once(None).chain((0..rnd.items.len()).map(Some)) {
                let stamp = stamp_of(rnd, item);
                let kept = old.and_then(|(_, docs)| docs.get(item.map_or(0, |jx| jx + 1))).filter(|d| d.item == item && d.stamp == stamp).map(|d| Arc::clone(&d.doc));
                jobs.push((ix, item, stamp, kept));
            }
        }
        let read = crate::transcript::side_by_side(&jobs, |(ix, item, stamp, kept)| {
            let doc = kept.clone().unwrap_or_else(|| Arc::new(reads.read(&rounds[*ix], *item)));
            (*ix, Read { item: *item, stamp: *stamp, doc })
        });
        let mut read = read.into_iter().peekable();
        let rounds = rounds
            .iter()
            .zip(known)
            .enumerate()
            .map(|(ix, (rnd, known))| {
                let docs = known.unwrap_or_else(|| Arc::new(std::iter::from_fn(|| read.next_if(|(at, _)| *at == ix).map(|(_, d)| d)).collect()));
                (Arc::clone(rnd), docs)
            })
            .collect();
        Self { rounds }
    }

    /// Whether it is of these very rounds.
    pub fn is_of(&self, rounds: &[Arc<Round>]) -> bool {
        self.rounds.len() == rounds.len() && self.rounds.iter().zip(rounds).all(|((a, _), b)| Arc::ptr_eq(a, b))
    }

    /// Every place `query` stands, in reading order. An empty or blank
    /// query matches nothing.
    pub fn find(&self, query: &str) -> Vec<Hit> {
        self.find_by(query, &AsWritten)
    }

    pub fn find_by(&self, query: &str, reads: &dyn Reads) -> Vec<Hit> {
        let q = reads.fold(query.trim());
        let mut hits = Vec::new();
        if q.is_empty() {
            return hits;
        }
        for (round, (_, docs)) in self.rounds.iter().enumerate() {
            for Read { item, doc, .. } in docs.iter() {
                let before = hits.len();
                for (part, p) in doc.parts.iter().enumerate() {
                    hits.extend(p.words.match_indices(q.as_str()).enumerate().map(|(nth, (at, _))| Hit { round, item: *item, part: Some(part), nth, at }));
                }
                if hits.len() == before && doc.hidden.contains(&q) {
                    hits.push(Hit { round, item: *item, part: None, nth: 0, at: 0 });
                }
            }
        }
        hits
    }

    fn doc(&self, round: usize, item: Option<usize>) -> Option<&Doc> {
        self.rounds.get(round)?.1.get(item.map_or(0, |jx| jx + 1)).map(|d| &*d.doc)
    }

    /// What the part a match is in is called, and how many letters of it come
    /// before the match.
    pub fn part(&self, hit: &Hit) -> Option<&Part> {
        self.doc(hit.round, hit.item)?.parts.get(hit.part?)
    }

    /// Which part of an item goes by this name.
    pub fn part_named(&self, round: usize, item: Option<usize>, name: &str) -> Option<usize> {
        self.doc(round, item)?.parts.iter().position(|p| p.name == name)
    }

    /// How many lines down the conversation each of these matches stands,
    /// about, and each round begins, with where the last one ends after them.
    pub fn places(&self, hits: &[Hit]) -> (Vec<f32>, Vec<f32>) {
        let (mut rounds, mut places) = (Vec::with_capacity(self.rounds.len() + 1), Vec::with_capacity(hits.len()));
        let (mut line, mut hits) = (0f32, hits.iter().peekable());
        for (round, (_, docs)) in self.rounds.iter().enumerate() {
            rounds.push(line);
            for Read { item, doc, .. } in docs.iter() {
                // The words of an item one part after another, and how many
                // of them come before each part.
                let mut from = 0;
                let mut before = Vec::with_capacity(doc.parts.len());
                for part in &doc.parts {
                    before.push(from);
                    from += part.words.len();
                }
                while let Some(hit) = hits.next_if(|h| h.round == round && h.item == *item) {
                    let at = hit.part.and_then(|p| before.get(p)).map_or(0, |before| before + hit.at);
                    places.push(line + doc.lines * at as f32 / from.max(1) as f32);
                }
                line += doc.lines;
            }
        }
        rounds.push(line);
        (rounds, places)
    }

    pub fn is_empty(&self) -> bool {
        self.rounds.iter().all(|(_, docs)| docs.iter().all(|d| d.doc.is_empty()))
    }
}

/// The match a reader who sees the lines `from` to `to` of the conversation is
/// taken to first: the first of those in sight, else the nearest, and of two as
/// near the one above, which a conversation opened at its end has.
pub fn nearest(places: &[f32], from: f32, to: f32) -> Option<usize> {
    if let Some(seen) = places.iter().position(|at| *at >= from && *at < to) {
        return Some(seen);
    }
    let below = places.iter().position(|at| *at >= to);
    let above = below.unwrap_or(places.len()).checked_sub(1);
    match (above, below) {
        (Some(a), Some(b)) => Some(if from - places[a] <= places[b] - to { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// A number that changes with what the prompt or an item says.
fn stamp_of(round: &Round, item: Option<usize>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fn call(c: &ToolCall, h: &mut impl Hasher) {
        (&c.id, c.status.as_str(), &c.subject, c.result_text.len(), c.stdout.len(), c.stderr.len(), c.patch.len(), c.explanation.len(), c.answers.len(), c.input.len()).hash(h);
        for rnd in &c.subagent {
            (rnd.prompt.len(), rnd.items.len()).hash(h);
            rnd.items.iter().for_each(|it| of(it, h));
        }
    }
    fn of(item: &Item, h: &mut impl Hasher) {
        match item {
            Item::Text { md, .. } => (1, md).hash(h),
            Item::Thinking { md, .. } => (2, md).hash(h),
            Item::Notice { text, variant, .. } => (3, text, *variant as u8).hash(h),
            Item::Tool(c) => call(c, h),
        }
    }
    match item.map(|jx| &round.items[jx]) {
        None => (&round.prompt, round.items.first().map(|_| ())).hash(&mut h),
        Some(it) => of(it, &mut h),
    }
    h.finish()
}

/// What a tool call is searchable by: its name and subject, the arguments a
/// person would recognize, what came back, and the subagent it ran.
fn tool_text(call: &ToolCall) -> String {
    let mut parts = vec![call.name.clone(), call.subject.clone()];
    for key in ["command", "pattern", "query", "url", "description", "prompt", "file_path", "content", "new_string", "old_string"] {
        if let Some(v) = call.input.get(key).and_then(serde_json::Value::as_str) {
            if !v.trim().is_empty() {
                parts.push(v.to_string());
            }
        }
    }
    if !call.explanation.is_empty() {
        parts.push(call.explanation.clone());
    }
    for chunk in [&call.stdout, &call.stderr, &call.result_text] {
        if !chunk.trim().is_empty() {
            parts.push(chunk.clone());
        }
    }
    subagent_text(&call.subagent, &mut parts);
    parts.join("\n")
}

fn subagent_text(rounds: &[Arc<Round>], out: &mut Vec<String>) {
    for rnd in rounds {
        if !rnd.prompt.trim().is_empty() {
            out.push(rnd.prompt.clone());
        }
        for item in &rnd.items {
            match item {
                Item::Text { md, .. } | Item::Thinking { md, .. } => out.push(md.clone()),
                Item::Notice { text, variant, .. } => out.push(variant.said(text)),
                Item::Tool(c) => {
                    out.push(format!("{} {}", c.name, c.subject));
                    if !c.result_text.trim().is_empty() {
                        out.push(c.result_text.clone());
                    }
                    subagent_text(&c.subagent, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader in the middle is taken to what they see, else to the nearest either way; one at the end to the last above.
    #[test]
    fn the_first_match_is_the_nearest() {
        let places = [2., 40., 55., 90.];
        assert_eq!(nearest(&places, 38., 60.), Some(1));
        assert_eq!(nearest(&places, 44., 54.), Some(2));
        assert_eq!(nearest(&places, 60., 80.), Some(2));
        assert_eq!(nearest(&places, 95., 120.), Some(3));
        assert_eq!(nearest(&places, 0., 1.), Some(0));
        assert_eq!(nearest(&[], 0., 1.), None);
    }

    /// Words the page has nowhere are one match of their item, and only where nothing of it that shows has them.
    #[test]
    fn every_place_is_a_match_of_its_own() {
        struct Two;
        impl Reads for Two {
            fn read(&self, _: &Round, item: Option<usize>) -> Doc {
                match item {
                    None => Doc { parts: vec![Part { name: "a".into(), words: "cat\ncat cat".into() }, Part { name: "b".into(), words: "a cat".into() }], hidden: "cat dog".into(), lines: 10. },
                    Some(_) => Doc::default(),
                }
            }
        }
        let rounds = vec![Arc::new(Round::default()), Arc::new(Round::default())];
        let index = FindIndex::of(&rounds, None, &Two);
        let hits = index.find_by("Cat", &Two);
        assert_eq!(hits.iter().filter(|h| h.round == 0).map(|h| (h.part, h.nth, h.at)).collect::<Vec<_>>(), [(Some(0), 0, 0), (Some(0), 1, 4), (Some(0), 2, 8), (Some(1), 0, 2)]);
        assert_eq!(index.find_by("dog", &Two).iter().map(|h| (h.round, h.part)).collect::<Vec<_>>(), [(0, None), (1, None)]);
        let (rounds, places) = index.places(&hits);
        assert_eq!(rounds, [0., 10., 20.]);
        assert!(places.windows(2).all(|w| w[0] <= w[1]) && places[4] == 10., "{places:?}");
        assert_eq!((index.part(&hits[3]).map(|p| p.name.as_str()), index.part_named(1, None, "b")), (Some("b"), Some(1)));
    }
}
