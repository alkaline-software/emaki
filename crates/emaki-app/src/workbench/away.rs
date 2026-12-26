//! The person told while another app is in front (`docs/window.md`, Told while
//! away): a session of Emaki's own that is done, or that asks something, by a
//! notification of the system's where they asked for them, and by a number on
//! the Dock icon. Coming back to Emaki takes both away.

use std::collections::{BTreeSet, HashMap};

use gpui::{App, Context, SharedString, SystemNotification, SystemNotificationResponse};

use super::{is_key, key_of, Column, Workbench};
use crate::i18n::tf;
use emaki_core::config::Config;

/// How much of what a session said goes on a notification.
const SAID: usize = 180;

/// What the window knows of who was told what.
#[derive(Default)]
pub(crate) struct Away {
    /// The live sessions' dots as last looked at, none before the first look:
    /// what stood already at the launch is no news.
    were: Option<HashMap<String, Column>>,
    /// The sessions told of since the person was last here.
    told: BTreeSet<String>,
    /// The system gives no leave to notify.
    pub(crate) refused: bool,
}

/// Whether a dot that was `was` and is `now` is something to tell: a question,
/// or a turn that has come to its end.
fn is_news(was: Option<Column>, now: Column) -> bool {
    match now {
        Column::NeedsYou => was != Some(Column::NeedsYou),
        Column::YourTurn => matches!(was, Some(Column::Working | Column::Planning)),
        _ => false,
    }
}

/// The first line that says something, cut to what a notification shows.
fn first_line(text: &str) -> String {
    let line = text.lines().map(|l| l.trim().trim_start_matches(['#', '>', '*', '-', ' '])).find(|l| !l.is_empty()).unwrap_or_default();
    match line.char_indices().nth(SAID) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line.to_string(),
    }
}

impl Workbench {
    /// Looks at what changed since the last look, at each pass of the index and
    /// each second, and as a window of Emaki's comes to the front.
    pub(crate) fn tell_away(&mut self, cx: &mut Context<Self>) {
        if crate::beside::on() {
            return;
        }
        // One that runs in a terminal of the person's is told there.
        let ours: Vec<_> = self.refs.iter().filter(|r| self.driven(&r.session_id) || self.own_terminal(&r.session_id)).filter_map(|r| Some((key_of(r), r.session_id.clone(), self.dot_of(r)?))).collect();
        let now: HashMap<String, Column> = ours.iter().map(|(key, _, dot)| (key.clone(), *dot)).collect();
        let Some(were) = self.away.were.replace(now.clone()) else { return };
        if crate::sys::in_front(cx) {
            for key in std::mem::take(&mut self.away.told) {
                self.untell(&key, cx);
            }
            return self.count_away();
        }
        // Answered or gone on with from somewhere else: nothing waits there.
        let (keep, over): (BTreeSet<_>, BTreeSet<_>) = std::mem::take(&mut self.away.told).into_iter().partition(|key| matches!(now.get(key), Some(Column::NeedsYou | Column::YourTurn)));
        self.away.told = keep;
        over.iter().for_each(|key| self.untell(key, cx));
        for (key, _, dot) in ours.iter().filter(|(key, _, dot)| is_news(were.get(key).copied(), *dot)) {
            self.tell_of(key, *dot, cx);
        }
        self.count_away();
    }

    /// One session's news.
    fn tell_of(&mut self, key: &str, dot: Column, cx: &App) {
        let Some(r) = self.refs.iter().find(|r| is_key(r, key)) else { return };
        let card = self.card_for(r);
        // The person stopped it themself.
        if card.chip_kind == "stop" {
            return;
        }
        let (agent, project) = (r.agent.speaker(), self.label(&r.project()));
        let words = [("agent", &agent as &dyn std::fmt::Display), ("project", &project)];
        let what = if dot == Column::NeedsYou { tf("{agent} needs you in {project}", &words) } else { tf("{agent} is done in {project}", &words) };
        let said = first_line(&card.text);
        let body = if said.is_empty() { what } else { format!("{what}\n{said}") };
        self.notify_away(key, r.title.clone(), body, cx);
        self.away.told.insert(key.to_string());
    }

    /// For a script: the session showing told of, as done or as asking, and
    /// what stands on the Dock icon then.
    pub(super) fn away_demo(&mut self, asks: bool, cx: &App) {
        if let Some(key) = self.selected.clone() {
            self.tell_of(&key, if asks { Column::NeedsYou } else { Column::YourTurn }, cx);
            self.count_away();
            eprintln!("emaki: on the Dock icon: {:?}", crate::sys::dock_label());
        }
    }

    fn notify_away(&self, key: &str, title: String, body: String, cx: &App) {
        if !self.cfg.app.notify {
            return;
        }
        // A script's copy asks the system for nothing: what would show is
        // written where the script reads.
        if crate::sys::scripted() {
            eprintln!("emaki: tells {title:?}: {body:?}");
            return;
        }
        cx.show_system_notification(SystemNotification { tag: SharedString::from(key.to_string()), title: title.into(), body: body.into(), actions: Vec::new() });
    }

    fn untell(&self, key: &str, cx: &App) {
        if self.cfg.app.notify && !crate::sys::scripted() {
            cx.dismiss_system_notification(key).detach();
        }
    }

    fn count_away(&self) {
        crate::sys::set_dock_count(if self.cfg.app.dock_count { self.away.told.len() } else { 0 });
    }

    /// The switch for notifications. The system is asked for its leave at this
    /// press and at no other time; where it gives none the switch goes back.
    pub(super) fn set_notify(&mut self, on: bool, cx: &mut Context<Self>) {
        self.keep_notify(on, cx);
        if on {
            self.ask_notify(true, cx);
        }
    }

    fn keep_notify(&mut self, on: bool, cx: &mut Context<Self>) {
        self.cfg.app.notify = on;
        let done = Config::edit(move |c| c.app.notify = on);
        self.kept(done);
        if on {
            answer_presses(cx);
        }
        cx.notify();
    }

    /// Whether the system lets Emaki notify, asked of the person where `ask`
    /// says so, else only looked at as the settings open.
    pub(super) fn ask_notify(&mut self, ask: bool, cx: &mut Context<Self>) {
        if crate::sys::scripted() || !(ask || self.cfg.app.notify) {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<bool>();
        crate::sys::may_notify(ask, move |may| {
            let _ = tx.unbounded_send(may);
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            let Some(may) = rx.next().await else { return };
            let _ = this.update(cx, |this, cx| this.notify_answered(may, cx));
        })
        .detach();
    }

    pub(super) fn notify_answered(&mut self, may: bool, cx: &mut Context<Self>) {
        self.away.refused = !may;
        if !may && self.cfg.app.notify {
            self.keep_notify(false, cx);
        }
        cx.notify();
    }

    pub(super) fn set_dock_count(&mut self, on: bool, cx: &mut Context<Self>) {
        self.cfg.app.dock_count = on;
        let done = Config::edit(move |c| c.app.dock_count = on);
        self.kept(done);
        self.count_away();
        cx.notify();
    }
}

/// A press on a notification brings its session forward. The system hands over
/// the press that opened the app too, so this is said at the launch of one that
/// notifies.
pub(crate) fn answer_presses(cx: &App) {
    if crate::sys::scripted() || crate::beside::on() {
        return;
    }
    cx.on_system_notification_response(|r: SystemNotificationResponse, cx| {
        let key = r.tag.to_string();
        crate::in_main(cx, move |w, window, cx| {
            if w.refs.iter().any(|r| is_key(r, &key)) {
                w.open_and_focus(&key, window, cx);
            } else {
                // The index of a launch is not read yet.
                w.pending_open = Some(key);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{first_line, is_news, Column::*};

    /// A question is told once, a turn's end when there was a turn, and what
    /// runs or rests is nobody's news.
    #[test]
    fn what_is_told() {
        assert!(is_news(None, NeedsYou) && is_news(Some(Working), NeedsYou) && !is_news(Some(NeedsYou), NeedsYou));
        assert!(is_news(Some(Working), YourTurn) && is_news(Some(Planning), YourTurn));
        assert!(!is_news(None, YourTurn) && !is_news(Some(YourTurn), YourTurn) && !is_news(Some(NeedsYou), YourTurn));
        assert!(!is_news(Some(YourTurn), Working));
    }

    #[test]
    fn a_reply_is_told_by_its_first_words() {
        assert_eq!(first_line("\n\n## Done\n\nAll of it."), "Done");
        assert_eq!(first_line(""), "");
        assert_eq!(first_line(&"字".repeat(400)).chars().count(), super::SAID + 1);
    }
}
