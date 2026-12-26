//! A conversation made into a file (`docs/conversation.md`, Export): the sheet
//! every file is exported from (`file_view::export`), over the window, on the
//! conversation written down in markdown.

use std::sync::Arc;

use file_view::export::Words;
use file_view::Viewer;
use gpui::*;

use super::{is_key, Notice, Workbench};
use crate::i18n::tf;
use emaki_core::config::Config;
use emaki_core::model::Item;
use emaki_core::transcript::SessionRef;
use emaki_core::{adapters, redact, render_md, store};

/// How much of a title is the name of its file.
const NAME: usize = 80;

/// A text's headings under the one it stands in, `### Claude`, so that a page's
/// contents are the conversation's rounds and not what was written in them. A
/// line of code that begins with a number sign is none.
fn under_its_round(md: &str) -> String {
    let mut fence: Option<(char, usize)> = None;
    let lines = md.split('\n').map(|line| {
        let bare = line.trim_start();
        let mark = bare.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |m| bare.chars().take_while(|c| *c == m).count());
        match (fence, mark) {
            (Some((m, n)), Some(now)) if m == now && run >= n && bare.trim_end().chars().all(|c| c == m) => fence = None,
            (None, Some(now)) if run >= 3 => fence = Some((now, run)),
            (None, _) if line.len() - bare.len() < 4 => {
                let level = bare.chars().take_while(|c| *c == '#').count();
                if (1..=6).contains(&level) && bare[level..].starts_with([' ', '\t']) {
                    return format!("{}{}", "#".repeat((level + 2).clamp(4, 6)), &bare[level..]);
                }
            }
            _ => {}
        }
        line.to_string()
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// A conversation as it is read: what was said whole, each tool call the line
/// it is folded to in the window, and none of the thinking.
fn written(r: &SessionRef, cfg: &Config) -> String {
    let mut session = adapters::for_ref(r).load(r);
    store::annotate(&mut session);
    if !r.title.is_empty() {
        session.title = r.title.clone();
    }
    for round in session.rounds.iter_mut().map(Arc::make_mut) {
        round.prompt = under_its_round(&round.prompt);
        for item in &mut round.items {
            if let Item::Text { md, .. } = item {
                *md = under_its_round(md);
            }
        }
    }
    let mut cfg = cfg.clone();
    (cfg.markdown.tools, cfg.markdown.thinking) = ("summary".into(), false);
    render_md::render(&session, &cfg, &redact::Redactor::from_config(&cfg))
}

impl Workbench {
    /// The sheet on a session's conversation, read from its transcript off the
    /// window's thread. Asked again while it is out, it goes.
    pub(crate) fn export_talk(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_talk_export(window, cx) {
            return;
        }
        let Some(r) = self.refs.iter().find(|r| is_key(r, key)).filter(|r| !self.is_draft(&r.session_id)).cloned() else { return };
        let viewer = match &self.talk_viewer {
            Some(v) => v.clone(),
            None => {
                let v = cx.new(|cx| Viewer::new(self.file_scrollers.clone(), window, cx));
                cx.observe(&v, |_, _, cx| cx.notify()).detach();
                cx.subscribe(&v, Self::file_asked).detach();
                self.talk_viewer = Some(v.clone());
                v
            }
        };
        let title: String = r.title.lines().next().unwrap_or_default().trim().chars().take(NAME).collect();
        let title = if title.is_empty() { self.label(&r.project()) } else { title };
        let (cfg, name) = (self.cfg.clone(), title.clone());
        let task = cx.background_spawn(async move {
            let text = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| written(&r, &cfg))).ok();
            text.filter(|t| !t.trim().is_empty())
        });
        cx.spawn_in(window, async move |this, cx| {
            let text = task.await;
            let _ = crate::workbench::back_home(&this, cx, |this, window, cx| match text {
                Some(text) => viewer.update(cx, |v, cx| v.export_words(Words { title, text: Arc::from(text) }, window, cx)),
                None => {
                    this.notice = Some(Notice::error(tf("{name} could not be read", &[("name", &name)])));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The conversation showing, where no file is: File, Export… and Print…,
    /// and their keys.
    pub(crate) fn export_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.selected.clone().filter(|_| self.session_showing()) {
            self.export_talk(&key, window, cx);
        }
    }

    pub(crate) fn talk_exporting(&self, cx: &App) -> bool {
        self.talk_viewer.as_ref().is_some_and(|v| v.read(cx).exporting())
    }

    /// The sheet away, the keyboard where a message is written; whether it was
    /// out.
    pub(crate) fn close_talk_export(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.talk_exporting(cx) {
            return false;
        }
        if let Some(v) = self.talk_viewer.clone() {
            // A list dropped from the sheet goes first.
            v.update(cx, |v, cx| v.escape(window, cx));
        }
        true
    }

    /// What stands over the window for it. Once it has gone the keyboard is
    /// the composer's again, whichever way it was put away.
    pub(super) fn talk_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(viewer) = self.talk_viewer.clone() else { return Vec::new() };
        let out = viewer.read(cx).exporting();
        if std::mem::replace(&mut self.talk_out, out) && !out && self.session_showing() {
            self.focus_composer(window, cx);
        }
        viewer.update(cx, |v, cx| v.over(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{under_its_round, written};
    use emaki_core::config::Config;
    use emaki_core::model::AgentId;
    use emaki_core::transcript::SessionRef;

    #[test]
    fn a_replys_headings_stand_under_its_round() {
        assert_eq!(under_its_round("# One\nwords\n### Three\n#not one"), "#### One\nwords\n##### Three\n#not one");
        assert_eq!(under_its_round("```sh\n# a remark\n```\n## After"), "```sh\n# a remark\n```\n#### After");
        assert_eq!(under_its_round("```` \n```\n# in\n````\n###### Six"), "```` \n```\n# in\n````\n###### Six");
    }

    /// What was said is there whole and a call is one line: no output, no
    /// thinking, nothing a page would fold.
    #[test]
    fn a_conversation_reads_as_it_was_said() {
        let dir = std::env::temp_dir().join(format!("emaki-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("0b7c1a52-0000-4000-8000-000000000001.jsonl");
        let row = |v: serde_json::Value| format!("{v}\n");
        let rows = [
            serde_json::json!({ "type": "user", "uuid": "a", "timestamp": "2026-12-27T01:00:00Z", "cwd": "/tmp/x", "sessionId": "s", "message": { "role": "user", "content": "Count the files" } }),
            serde_json::json!({ "type": "assistant", "uuid": "b", "parentUuid": "a", "timestamp": "2026-12-27T01:00:01Z", "sessionId": "s", "message": { "id": "m", "role": "assistant", "model": "claude-x", "content": [{ "type": "thinking", "thinking": "hidden words" }, { "type": "tool_use", "id": "t", "name": "Bash", "input": { "command": "ls | wc -l" } }] } }),
            serde_json::json!({ "type": "user", "uuid": "c", "parentUuid": "b", "timestamp": "2026-12-27T01:00:02Z", "sessionId": "s", "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "forty two lines of output" }] } }),
            serde_json::json!({ "type": "assistant", "uuid": "d", "parentUuid": "c", "timestamp": "2026-12-27T01:00:03Z", "sessionId": "s", "message": { "id": "n", "role": "assistant", "model": "claude-x", "content": [{ "type": "text", "text": "There are **42**." }] } }),
        ];
        std::fs::write(&path, rows.into_iter().map(row).collect::<String>()).unwrap();
        let r = SessionRef { agent: AgentId::ClaudeCode, path, session_id: "s".into(), title: "Counting".into(), cwd: "/tmp/x".into(), ..Default::default() };
        let text = written(&r, &Config::default());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(text.starts_with("# Counting\n"), "{text}");
        assert!(text.contains("Count the files") && text.contains("There are **42**.") && text.contains("- **Bash** — `ls | wc -l`"), "{text}");
        assert!(!text.contains("hidden words") && !text.contains("lines of output") && !text.contains("<details>"), "{text}");
    }
}
