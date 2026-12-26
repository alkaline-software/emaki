//! Find inside one conversation: the ⌘F of the window.
//!
//! `search` answers "which sessions mention this" from the FTS index; this
//! answers "where in the one I am reading". It is a plain case-insensitive
//! substring match over every item the transcript has (the prompt, each
//! reply, each thought, each tool call with its arguments and output, the
//! rounds of a subagent counted against the Task call that spawned it), so
//! the answer is exactly what the page shows and needs no index on disk.
//!
//! The text is lowered once per session, when the bar opens, so typing a
//! query costs one scan of a `Vec<String>`, not a re-render of the model.

use std::sync::Arc;

use crate::model::{Item, Round, Session, ToolCall};

/// One place a query matches: a round, and the item in it, or the prompt
/// when `item` is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub round: usize,
    pub item: Option<usize>,
}

struct Doc {
    item: Option<usize>,
    /// The searchable text, lower-cased once.
    text: String,
}

/// Every searchable piece of one session, ready to be scanned, each round's
/// with the round it was made from.
pub struct FindIndex {
    rounds: Vec<(Arc<Round>, Arc<Vec<Doc>>)>,
}

impl FindIndex {
    pub fn build(session: &Session) -> Self {
        Self::of(&session.rounds, None)
    }

    /// The same of these rounds, those that are in `was` taken from it: a
    /// session read again after a write is the same rounds but for the last.
    pub fn of(rounds: &[Arc<Round>], was: Option<&FindIndex>) -> Self {
        let rounds = crate::transcript::side_by_side(&rounds.iter().enumerate().collect::<Vec<_>>(), |(ix, rnd)| {
            let kept = was.and_then(|w| w.rounds.get(*ix)).filter(|(r, _)| Arc::ptr_eq(r, rnd));
            (Arc::clone(rnd), kept.map_or_else(|| Arc::new(docs_of(rnd)), |(_, docs)| Arc::clone(docs)))
        });
        Self { rounds }
    }

    /// Whether it is of these very rounds.
    pub fn is_of(&self, rounds: &[Arc<Round>]) -> bool {
        self.rounds.len() == rounds.len() && self.rounds.iter().zip(rounds).all(|((a, _), b)| Arc::ptr_eq(a, b))
    }

    /// Every place `query` occurs, in reading order. An empty or blank
    /// query matches nothing.
    pub fn find(&self, query: &str) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.rounds.iter().enumerate().flat_map(|(round, (_, docs))| docs.iter().filter(|d| d.text.contains(&q)).map(move |d| Hit { round, item: d.item })).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.rounds.iter().all(|(_, docs)| docs.is_empty())
    }
}

fn docs_of(rnd: &Round) -> Vec<Doc> {
    let mut docs = Vec::new();
    if !rnd.prompt.trim().is_empty() {
        docs.push(Doc { item: None, text: rnd.prompt.to_lowercase() });
    }
    for (jx, item) in rnd.items.iter().enumerate() {
        let text = match item {
            Item::Text { md, .. } | Item::Thinking { md, .. } => md.to_lowercase(),
            Item::Notice { text, variant, .. } => variant.said(text).to_lowercase(),
            Item::Tool(call) => tool_text(call).to_lowercase(),
        };
        if !text.trim().is_empty() {
            docs.push(Doc { item: Some(jx), text });
        }
    }
    docs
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
