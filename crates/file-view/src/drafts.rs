//! What is typed and not saved, written down while the app runs so a crash
//! takes a second of it at the most: every pane's, whichever window it is
//! in, in one file (`pane/save.rs` has what a draft is and how the file is
//! written).
//!
//! Nothing here is asked for by a product but at the two ends: `load` before
//! the first window, whose drafts go back into their files' panes, and
//! `settle` as the app or a window may be about to end.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Entity, Global};

use crate::pane::{drafts_turn, write_drafts, Pane};

pub use crate::pane::{load_drafts as load, Draft};

#[derive(Default)]
struct Drafts {
    /// The drafts as last written, and the turn they were written in.
    last: (u64, HashMap<PathBuf, Draft>),
    /// They are to be written a moment from now.
    due: bool,
    /// They are being written, and something was typed meanwhile.
    writing: bool,
    again: bool,
    /// An Office file's next one waits for its rest to end.
    rest: bool,
}

impl Global for Drafts {}

/// What is typed and not saved is written down a second from now. Nothing
/// runs while nothing is typed. A pane says so itself at whatever it tells
/// its window; a window says it as it lets one go.
pub fn soon(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Drafts>().due, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let Some((turn, all)) = cx.update(now) else { return };
        let kept = all.clone();
        let wrote = cx.background_executor().spawn(async move { write_drafts(turn, &all) }).await;
        cx.update(|cx| {
            let d = cx.default_global::<Drafts>();
            d.writing = false;
            if wrote.is_ok() && turn > d.last.0 {
                d.last = (turn, kept);
            }
            // A full disk may have room again.
            if std::mem::take(&mut d.again) || wrote.is_err() {
                soon(cx);
            }
        });
    })
    .detach();
}

/// What is typed and not saved, in every pane.
fn all(cx: &App) -> HashMap<PathBuf, Draft> {
    let last = cx.try_global::<Drafts>().map(|d| &d.last.1);
    let of = |pane: Entity<Pane>| {
        let pane = pane.read(cx);
        Some((pane.path.clone(), pane.unsaved(last.and_then(|l| l.get(&pane.path)), cx)?))
    };
    crate::pane::all(cx).into_iter().filter_map(of).collect()
}

/// The drafts as they are, where they are not the ones written last. One
/// writing at a time, and an Office file that took a while to write stays as
/// it was written until its rest is over (`Office::settled`).
fn now(cx: &mut App) -> Option<(u64, HashMap<PathBuf, Draft>)> {
    let d = cx.default_global::<Drafts>();
    d.due = false;
    if d.writing {
        d.again = true;
        return None;
    }
    let mut all = all(cx);
    let d = cx.default_global::<Drafts>();
    let last = &d.last.1;
    let rest = all.iter_mut().filter_map(|(path, draft)| draft.held_by(last.get(path)?)).min();
    let same = all.len() == last.len() && all.iter().all(|(path, draft)| last.get(path).is_some_and(|k| k.is(draft)));
    d.writing = !same;
    // The rest is that file's alone: what is typed in another meanwhile is
    // written down as ever.
    if let Some(rest) = rest.filter(|_| !std::mem::replace(&mut d.rest, true)) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(rest).await;
            cx.update(|cx| {
                cx.default_global::<Drafts>().rest = false;
                soon(cx);
            });
        })
        .detach();
    }
    (!same).then(|| (drafts_turn(), all))
}

/// Written here and now, as the app may be about to end: an Office file not
/// written yet stays as it was last written, and is written again after
/// where the app goes on.
pub fn settle(cx: &mut App) {
    crate::reader::places::settle();
    let turn = drafts_turn();
    let mut left = all(cx);
    let d = cx.default_global::<Drafts>();
    left.retain(|path, draft| draft.written_or(d.last.1.get(path)));
    let _ = write_drafts(turn, &left);
    let again = !left.is_empty();
    d.last = (turn, left);
    if again {
        soon(cx);
    }
}
