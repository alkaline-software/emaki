//! A probe copy steered while it runs (`docs/probing.md`, A copy steered live). `EMAKI_LIVE` names a folder with a pipe `in`: each line written to it is a step, done as it comes, and what the window shows is written to `trace.jsonl` there whenever it changes, so a thing that shows for a moment (a message back in the composer, a turn read as over) is on record too.

use std::io::{BufRead, Write};

use futures::StreamExt;

use super::*;

/// How often the window is looked at for the trace. A probe's clock: nothing of it runs in a copy without `EMAKI_LIVE`.
const LOOK: Duration = Duration::from_millis(200);

/// The folder this copy is steered from. A pipe with a name is Unix's.
pub(super) fn folder() -> Option<PathBuf> {
    std::env::var_os("EMAKI_LIVE").filter(|_| cfg!(unix)).map(PathBuf::from)
}

fn cut(s: &str, most: usize) -> String {
    match s.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &s[..at]),
        None => s.to_string(),
    }
}

impl Workbench {
    pub(super) fn probe_live(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = folder() else { return };
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<String>();
        let pipe = dir.join("in");
        std::thread::spawn(move || loop {
            // Opening waits for a writer, and the read ends when it goes.
            let Ok(f) = std::fs::File::open(&pipe) else { return };
            for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                if tx.unbounded_send(line).is_err() {
                    return;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            while let Some(step) = rx.next().await {
                // As the person does it, and told to nothing: what a press
                // leaves undrawn stays so, for a picture to show.
                if let Some(what) = step.strip_prefix("real:") {
                    let _ = this.update(cx, |this, cx| this.probe_real(what, cx));
                    continue;
                }
                let _ = this.update(cx, |this, cx| {
                    match step.strip_prefix("tell:") {
                        // Words as they are, `\n` for a line's end.
                        Some(words) => this.send_probe = Some(words.replace("\\n", "\n")),
                        None => match step.strip_prefix("dump:") {
                            // The conversation showing, whole.
                            Some(path) => drop(std::fs::write(path, this.shown_session().and_then(|s| serde_json::to_string(s).ok()).unwrap_or_default())),
                            None => match step.strip_prefix("screen:") {
                                // Its CLI's screen, with its colors, for `emaki-core screen`.
                                Some(path) => drop(std::fs::write(path, this.selected_ref().and_then(|r| this.hub.terminal_for(&r.session_id)).map(|p| p.styled()).unwrap_or_default())),
                                None => match step.strip_prefix("keys:") {
                                    // Keys into its CLI, `\\r` and `\\e` for Return and Escape.
                                    Some(keys) => {
                                        if let Some(p) = this.selected_ref().and_then(|r| this.hub.terminal_for(&r.session_id)) {
                                            p.write(keys.replace("\\r", "\r").replace("\\e", "\x1b").as_bytes());
                                        }
                                    }
                                    None => this.probe_go(&step, cx),
                                },
                            },
                        },
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("trace.jsonl")) else { return };
            let mut last = serde_json::Value::Null;
            loop {
                cx.background_executor().timer(LOOK).await;
                let Ok(now) = this.update(cx, |this, cx| this.probe_state(cx)) else { return };
                if now != last {
                    let _ = writeln!(out, "{}", serde_json::json!({ "at": now_secs(), "state": now }));
                    last = now;
                }
            }
        })
        .detach();
    }

    /// A step done as the person's own hand does it, with no draw asked for
    /// (`docs/probing.md`, What a press leaves undrawn): `move`, `click`,
    /// `double`, `right` and `drag` at places in points, `key`, `shot` (a
    /// picture as the window stands), `fresh` (the window drawn anew), `size`,
    /// `cursor` (which one is under the pointer, printed with a label) and
    /// `in:settings`, `in:files` (the file browser) or `in:main`, whose window
    /// the rest are for.
    fn probe_real(&mut self, what: &str, cx: &mut Context<Self>) {
        let (how, rest) = what.split_once(':').unwrap_or((what, ""));
        if how == "in" {
            self.probe_in = rest.to_string();
            return;
        }
        let settings = self.settings_window;
        let files = file_browser::browser(cx).and_then(|b| b.read(cx).window());
        let main = cx.windows().into_iter().find(|w| Some(*w) != settings && Some(*w) != files);
        let of = match self.probe_in.as_str() {
            "settings" => settings,
            "files" => files,
            _ => main,
        };
        let Some(handle) = of else { return };
        let (how, rest) = (how.to_string(), rest.to_string());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                let at = |i: usize| point(px(n.get(i).copied().unwrap_or(0.)), px(n.get(i + 1).copied().unwrap_or(0.)));
                let to = |position, held, window: &mut Window, cx: &mut App| drop(window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: held, modifiers: Modifiers::default() }), cx));
                let press = |button, position, count, window: &mut Window, cx: &mut App| {
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers: Modifiers::default(), click_count: count, first_mouse: false }), cx);
                };
                let lift = |button, position, count, window: &mut Window, cx: &mut App| {
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers: Modifiers::default(), click_count: count }), cx);
                };
                match how.as_str() {
                    "move" => to(at(0), None, window, cx),
                    "click" | "double" | "right" => {
                        let button = if how == "right" { MouseButton::Right } else { MouseButton::Left };
                        to(at(0), None, window, cx);
                        for count in 1..=if how == "double" { 2 } else { 1 } {
                            press(button, at(0), count, window, cx);
                            lift(button, at(0), count, window, cx);
                        }
                    }
                    "drag" => {
                        to(at(0), None, window, cx);
                        press(MouseButton::Left, at(0), 1, window, cx);
                        for part in 1..=6 {
                            to(at(0) + (at(2) - at(0)) * (part as f32 / 6.), Some(MouseButton::Left), window, cx);
                        }
                        lift(MouseButton::Left, at(2), 1, window, cx);
                    }
                    // A link of the conversation's followed.
                    "link" => {
                        if let Some(w) = cx.try_global::<crate::MainWorkbench>().and_then(|m| m.0.upgrade()) {
                            w.update(cx, |w, cx| w.open_link(&rest, window, cx));
                        }
                    }
                    // Files let go at a place, or held there without that (`hold`).
                    "drop" | "hold" => {
                        let paths = rest.splitn(3, ':').nth(2).unwrap_or_default().split(',').map(PathBuf::from).collect::<Vec<_>>();
                        window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position: at(0), paths: ExternalPaths(paths.into()) }), cx);
                        window.dispatch_event(PlatformInput::FileDrop(if how == "drop" { FileDropEvent::Submit { position: at(0) } } else { FileDropEvent::Pending { position: at(0) } }), cx);
                    }
                    "key" => {
                        if let Ok(key) = Keystroke::parse(&rest) {
                            window.dispatch_keystroke(key, cx);
                        }
                    }
                    "shot" => {
                        if let Err(e) = crate::sys::shoot_window(window, &PathBuf::from(&rest)) {
                            eprintln!("emaki: shot: {e}");
                        }
                    }
                    "fresh" => window.refresh(),
                    // The window as large as a person drags it.
                    "size" => window.resize(size(at(0).x, at(0).y)),
                    // What the pointer looks like where `move` put it.
                    "cursor" => {
                        let style = window.cursor_style_now();
                        eprintln!("cursor {rest}: {}", Cursor::of(style).map_or(format!("{style:?}, the system's"), |c| format!("{c:?}")));
                    }
                    _ => {}
                }
            });
        });
    }

    /// What the window shows of the session showing, in words.
    fn probe_state(&self, cx: &App) -> serde_json::Value {
        let composer = self.composer.read(cx).value().to_string();
        let attached: Vec<&str> = self.attachments.iter().map(|a| a.name.as_str()).collect();
        let notice = self.notice.as_ref().filter(|n| now_secs() - n.at < NOTICE_SECS).map(|n| n.text.clone());
        let Some(r) = self.selected_ref().filter(|_| self.page == Page::Session) else {
            return serde_json::json!({ "page": "other", "composer": composer, "notice": notice });
        };
        let sid = &r.session_id;
        let card = self.card_for(r);
        let screen = self.hub.agent_screen(sid);
        let session = self.shown_session();
        let last = session.and_then(|s| s.rounds.last());
        let items: Vec<String> = last
            .map(|l| {
                l.items
                    .iter()
                    .map(|it| match it {
                        Item::Text { md, .. } => format!("text {}", cut(md, 60)),
                        Item::Thinking { .. } => "thinking".into(),
                        Item::Notice { variant, text, .. } => format!("notice {variant:?} {}", cut(text, 60)),
                        Item::Tool(c) => format!("{} {} {}", c.name, c.status.as_str(), cut(&c.subject, 40)),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let running = session.map(|s| self.shells_running(r, s)).unwrap_or_default();
        let dialog = self.dialog_seen.as_ref().filter(|(s, _)| s == sid).map(|(_, d)| {
            let options: Vec<String> = d.options.iter().map(|o| format!("{}{} {}", if o.cursor { ">" } else { "" }, o.n, o.label)).collect();
            serde_json::json!({ "tabs": d.tabs, "at": d.current, "body": d.body, "options": options, "multi": d.multi })
        });
        let sent = self.selected.as_ref().and_then(|k| self.outgoing.get(k)?.last()).map(|o| serde_json::json!({ "text": cut(&o.text, 60), "delivered": o.delivered, "queued": o.queued, "error": o.error }));
        serde_json::json!({
            "session": sid,
            "agent": r.agent.as_str(),
            "title": r.title,
            "column": format!("{:?}", card.column),
            "chip": card.chip,
            "working": self.working_seen.as_ref().filter(|(s, _, _)| s == sid).map(|(_, w, _)| w.verb.clone()),
            "registry": self.hub.peer_for(sid).map(|p| p.status),
            "composer": composer,
            "attached": attached,
            "notice": notice,
            "sent": sent,
            "held": self.held.get(sid).map(|h| format!("{h:?}")),
            "rounds": session.map_or(0, |s| s.rounds.len()),
            "prompt": last.map(|l| cut(&l.prompt, 80)),
            "queued": last.is_some_and(|l| l.queued),
            "items": items,
            "dialog": dialog,
            "asks": self.permissions.iter().filter(|(s, _)| s == sid).map(|(_, p)| p.tool_name.clone()).collect::<Vec<_>>(),
            "term_card": self.term_open.as_deref() == Some(sid.as_str()),
            "term_auto": self.term_auto,
            "input": screen.as_ref().and_then(|p| emaki_core::cli::prompt_words(r.agent, &p.styled())),
            "mode": self.current_mode(),
            "model": self.current_model(),
            "effort": self.current_effort(),
            "running": running.iter().map(|s| cut(if s.description.is_empty() { &s.command } else { &s.description }, 40)).collect::<Vec<_>>(),
            "pages": session.map(|s| s.artifacts.iter().map(|a| a.title.clone()).collect::<Vec<_>>()),
            "note": self.note_said(sid),
            "limits": self.limits_shown().map(|l| {
                let now = now_secs();
                let window = |(name, w): &(String, Option<emaki_core::limits::Window>)| match w.map(|w| w.at(now)) {
                    Some(w) => format!("{name} {}% ({})", (w.utilization * 100.0).round(), emaki_core::limits::until(w.resets_at, now)),
                    None => format!("{name} --"),
                };
                l.context.map(|c| format!("Context {c}%")).into_iter().chain(l.windows.iter().map(window)).chain(l.heads.iter().map(|h| h.1.clone())).collect::<Vec<_>>().join(" | ")
            }),
            "toggles": session.map(|s| self.toggles_said(r, s)),
        })
    }
}
