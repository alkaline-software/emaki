//! Behavioral tests over the core, on temp directories.

use std::fs;
use std::path::PathBuf;

use emaki_core::adapters::codex::build_codex;
use emaki_core::archive;
use emaki_core::build::{build, strip_wrappers, tool_subject, turn_state, BuildInput, Phase};
use emaki_core::model::{AgentId, CallStatus, Item, Source};
use emaki_core::redact::Redactor;
use emaki_core::search::{fts_query, SearchIndex};
use emaki_core::transcript::{first_prompt_title, peek, read_all, SessionRef, TranscriptTail};
use serde_json::{json, Value};

struct Home {
    _dir: tempfile::TempDir,
}

/// Point EMAKI_HOME and CLAUDE_CONFIG_DIR at a temp tree. Tests that touch
/// disk run one at a time (`--test-threads=1` is set in CI; here we serialize
/// with a lock).
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn isolated() -> (Home, std::sync::MutexGuard<'static, ()>) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("EMAKI_HOME", dir.path().join("emaki"));
    std::env::set_var("CLAUDE_CONFIG_DIR", dir.path().join("claude"));
    std::env::set_var("CODEX_HOME", dir.path().join("codex"));
    std::env::set_var("ANTIGRAVITY_CLI_HOME", dir.path().join("antigravity-cli"));
    std::env::set_var("PI_CODING_AGENT_DIR", dir.path().join("pi"));
    std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
    emaki_core::harness::set(Vec::new());
    emaki_core::harness::look();
    (Home { _dir: dir }, guard)
}

fn row(v: Value) -> Value {
    v
}

fn user(text: &str, ts: &str) -> Value {
    row(json!({"type": "user", "uuid": format!("u-{ts}"), "timestamp": ts, "sessionId": "s1", "cwd": "/tmp/proj",
        "message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

fn assistant(blocks: Vec<Value>, stop: &str, ts: &str) -> Value {
    row(json!({"type": "assistant", "uuid": format!("a-{ts}"), "timestamp": ts, "sessionId": "s1",
        "message": {"role": "assistant", "model": "claude-x", "stop_reason": stop, "content": blocks,
                    "usage": {"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 1000}}}))
}

fn tool_result(id: &str, text: &str, ts: &str) -> Value {
    row(json!({"type": "user", "timestamp": ts, "sessionId": "s1",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": text}]},
        "toolUseResult": {"stdout": text, "stderr": ""}}))
}

#[test]
fn strip_wrappers_splits_commands_and_output() {
    let raw = "<command-name>/effort</command-name><command-args>high</command-args><local-command-stdout>ok</local-command-stdout>\nreal prompt";
    let (prompt, commands, outputs) = strip_wrappers(raw);
    assert_eq!(prompt, "real prompt");
    assert_eq!(commands, vec!["/effort high"]);
    assert_eq!(outputs, vec!["ok"]);
    // Text pasted into the terminal keeps its words and loses the tags.
    let (p, _, _) = strip_wrappers("see this\n<pasted_content id=\"02a2\">\nline one\nline two\n</pasted_content id=\"02a2\">\nthanks");
    assert_eq!(p, "see this\nline one\nline two\nthanks");
    let (p, _, _) = strip_wrappers("<system-reminder>ignore</system-reminder>hello");
    assert_eq!(p, "hello");
}

#[test]
fn builder_makes_rounds_and_closes_tool_calls() {
    let rows = vec![
        user("fix the bug", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "Looking."}), json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls -la"}})], "tool_use", "2026-01-01T10:00:02Z"),
        tool_result("t1", "a\nb\n", "2026-01-01T10:00:04Z"),
        assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:06Z"),
        user("thanks", "2026-01-01T10:01:00Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.id, "s1");
    assert_eq!(s.cwd, "/tmp/proj");
    assert_eq!(s.rounds.len(), 2);
    let r = &s.rounds[0];
    assert_eq!(r.prompt, "fix the bug");
    assert_eq!(r.tool_count(), 1);
    // The reply to copy is the text on both sides of the tool call.
    assert_eq!(r.reply_markdown(), "Looking.\n\nDone.");
    assert_eq!(s.rounds[1].reply_markdown(), "");
    let call = r.tool_calls().next().unwrap();
    assert_eq!(call.status, CallStatus::Ok);
    assert_eq!(call.stdout, "a\nb\n");
    assert_eq!(call.subject, "ls -la");
    assert_eq!(call.duration_ms, 2000);
    assert_eq!(s.usage.total(), 30);
    assert_eq!(s.usage.cache_read, 2000);
    assert_eq!(s.models, vec!["claude-x"]);
    assert_eq!(s.title, "fix the bug");
}

/// A command run in the terminal's shell mode (`!`) is written as two user
/// rows, the command and then what it printed, as Claude Code writes them:
/// a round of its own, not a prompt waited on or named after.
#[test]
fn a_shell_command_is_a_round_with_its_output() {
    let said = |text: &str, ts: &str| row(json!({"type": "user", "uuid": format!("u-{ts}"), "timestamp": ts, "sessionId": "s1", "cwd": "/tmp/proj", "message": {"role": "user", "content": text}}));
    let rows = vec![
        user("hello", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "Hi."})], "end_turn", "2026-01-01T10:00:02Z"),
        said("<bash-input> git status</bash-input>", "2026-01-01T10:01:00Z"),
        said("<bash-stdout>On branch main\u{1b}[0m\n</bash-stdout><bash-stderr>warning: x</bash-stderr>", "2026-01-01T10:01:01Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.len(), 2);
    let r = &s.rounds[1];
    assert_eq!((r.source, r.prompt.as_str()), (Source::Shell, " git status"), "as typed after the mark");
    let call = r.tool_calls().next().unwrap();
    assert_eq!((call.status, call.stdout.as_str(), call.stderr.as_str()), (CallStatus::Ok, "On branch main", "warning: x"));
    assert_eq!(turn_state(&rows, "").phase, Phase::YourTurn, "the command is no prompt waiting on a reply");
    assert_eq!(s.title, "hello");
    assert_eq!(strip_wrappers("<bash-input> ls</bash-input>").0, "");
    // A session of shell commands alone is named after its first.
    let alone = &rows[2..];
    assert_eq!(first_prompt_title(alone, 72), "! git status");
    assert_eq!(build(BuildInput { rows: alone, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false }).title, "! git status");
}

#[test]
fn turn_state_reads_the_tail() {
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z")];
    assert_eq!(turn_state(&rows, "").phase, Phase::Working);
    rows.push(assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "make"}})], "tool_use", "2026-01-01T10:00:01Z"));
    let st = turn_state(&rows, "");
    assert_eq!(st.phase, Phase::Working);
    assert_eq!(st.tool, "Bash");
    assert_eq!(st.activity, "make");
    rows.push(tool_result("t1", "ok", "2026-01-01T10:00:02Z"));
    assert_eq!(turn_state(&rows, "").phase, Phase::Working);
    rows.push(assistant(vec![json!({"type": "text", "text": "**All built.** Next?"})], "end_turn", "2026-01-01T10:00:03Z"));
    let st = turn_state(&rows, "");
    assert_eq!(st.phase, Phase::YourTurn);
    assert_eq!(st.reply, "All built. Next?");
    rows.push(assistant(vec![json!({"type": "tool_use", "id": "t2", "name": "AskUserQuestion", "input": {"questions": [{"question": "Which one?"}]}})], "tool_use", "2026-01-01T10:00:04Z"));
    let st = turn_state(&rows, "");
    assert_eq!(st.phase, Phase::NeedsYou);
    assert_eq!(st.activity, "Which one?");
    rows.push(row(json!({"type": "permission-mode", "permissionMode": "plan", "timestamp": "2026-01-01T10:00:05Z"})));
    assert_eq!(turn_state(&rows, "").mode, "plan");
    rows.push(user("[Request interrupted by user]", "2026-01-01T10:00:06Z"));
    let st = turn_state(&rows, "");
    assert_eq!(st.phase, Phase::YourTurn);
    assert_eq!(st.activity, "interrupted");
}

/// A question the agent asks is a tool call whose result carries the
/// answers in its sidecar; the model keeps them by question, and the
/// markdown draws the options as a checklist with the chosen one ticked.
#[test]
fn a_question_keeps_its_answers() {
    let input = json!({"questions": [{"question": "Tea or coffee?", "header": "Drink", "options": [{"label": "Tea", "description": "Hot"}, {"label": "Coffee", "description": "Hotter"}], "multiSelect": false}]});
    let qs = emaki_core::model::questions_of(input.as_object().unwrap());
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].header, "Drink");
    assert_eq!(qs[0].options, vec![("Tea".to_string(), "Hot".to_string()), ("Coffee".to_string(), "Hotter".to_string())]);
    let mut rows = vec![user("ask me", "2026-01-01T10:00:00Z")];
    rows.push(assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "AskUserQuestion", "input": input})], "tool_use", "2026-01-01T10:00:01Z"));
    let mut result = tool_result("t1", "Your questions have been answered: \"Tea or coffee?\"=\"Tea\".", "2026-01-01T10:00:02Z");
    result["toolUseResult"] = json!({"questions": input["questions"], "answers": {"Tea or coffee?": "Tea"}});
    rows.push(result);
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let call = s.rounds[0].tool_calls().next().unwrap();
    assert_eq!(call.answers, vec![("Tea or coffee?".to_string(), "Tea".to_string())]);
    let md = emaki_core::render_md::render(&s, &emaki_core::config::Config::default(), &Redactor::new(false, &[]));
    assert!(md.contains("- [x] Tea — Hot"), "{md}");
    assert!(md.contains("- [ ] Coffee — Hotter"), "{md}");

    // A label with a comma in it is matched whole, not split on the comma.
    let input = json!({"questions": [{"question": "Commit?", "header": "Commit", "options": [{"label": "Yes, commit and push", "description": ""}, {"label": "Not yet", "description": ""}], "multiSelect": false}]});
    let mut rows = vec![user("ask me", "2026-01-01T10:00:00Z")];
    rows.push(assistant(vec![json!({"type": "tool_use", "id": "t2", "name": "AskUserQuestion", "input": input})], "tool_use", "2026-01-01T10:00:01Z"));
    let mut result = tool_result("t2", "answered", "2026-01-01T10:00:02Z");
    result["toolUseResult"] = json!({"questions": input["questions"], "answers": {"Commit?": "Yes, commit and push"}});
    rows.push(result);
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let md = emaki_core::render_md::render(&s, &emaki_core::config::Config::default(), &Redactor::new(false, &[]));
    assert!(md.contains("- [x] Yes, commit and push"), "{md}");
    assert!(!md.contains("> Yes, commit"), "{md}");
}

/// A message sent while the agent is working is absorbed into the turn and
/// recorded as a `queued_command` attachment, never as a user row. It is a
/// prompt in its place: a round of its own, from the person or the peer
/// that sent it, with what the agent did next under it. It changes no
/// state: the turn it cut into is still running.
#[test]
fn a_message_sent_mid_turn_is_a_round_in_its_place() {
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z")];
    rows.push(assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "make"}})], "tool_use", "2026-01-01T10:00:01Z"));
    rows.push(tool_result("t1", "ok", "2026-01-01T10:00:02Z"));
    rows.push(row(json!({"type": "attachment", "uuid": "q1", "timestamp": "2026-01-01T10:00:03Z", "sessionId": "s1",
        "attachment": {"type": "queued_command", "commandMode": "prompt", "humanTurn": true, "origin": {"kind": "human"},
            "prompt": [{"type": "text", "text": "[Image #1] also check the tests"}, {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}]}})));
    rows.push(row(json!({"type": "attachment", "uuid": "q2", "timestamp": "2026-01-01T10:00:04Z", "sessionId": "s1",
        "attachment": {"type": "queued_command", "commandMode": "task-notification", "prompt": "<task-notification>done</task-notification>"}})));
    rows.push(row(json!({"type": "attachment", "uuid": "q3", "timestamp": "2026-01-01T10:00:05Z", "sessionId": "s1",
        "attachment": {"type": "queued_command", "commandMode": "prompt", "isMeta": true,
            "prompt": "<cross-session-message from-name=\"emaki\">\nand this\n</cross-session-message>",
            "origin": {"kind": "peer", "name": "emaki", "body": "and this"}}})));
    rows.push(assistant(vec![json!({"type": "text", "text": "Checked."})], "end_turn", "2026-01-01T10:00:06Z"));
    let st = turn_state(&rows[..4], "");
    assert_eq!(st.phase, Phase::Working, "the turn cut into is still running");
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let prompts: Vec<(&str, Source)> = s.rounds.iter().map(|r| (r.prompt.as_str(), r.source)).collect();
    assert_eq!(prompts, vec![("go", Source::User), ("also check the tests", Source::User), ("and this", Source::Web)], "the pasted-image label is stripped as it is on any prompt");
    assert_eq!(s.rounds[1].uuid, "q1");
    assert_eq!(s.rounds[1].images, 1);
    assert!(s.rounds[2].has_text(), "what the agent did next sits under the message that cut in");
}

/// `/compact` leaves a boundary and then the summary Claude Code hands the
/// model, as a user row flagged `isCompactSummary`. It is not a prompt:
/// nothing is waiting on a reply, and the conversation shows the boundary,
/// not a message the person never sent.
#[test]
fn compact_summary_is_not_a_prompt() {
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:01Z")];
    rows.push(user("/compact", "2026-01-01T10:00:02Z"));
    rows.push(row(json!({"type": "system", "subtype": "compact_boundary", "content": "Conversation compacted", "compactMetadata": {"preTokens": 523717, "postTokens": 11752}, "timestamp": "2026-01-01T10:00:03Z", "sessionId": "s1"})));
    let mut summary = user("This session is being continued from a previous conversation that ran out of context.", "2026-01-01T10:00:04Z");
    summary["isCompactSummary"] = json!(true);
    summary["isVisibleInTranscriptOnly"] = json!(true);
    rows.push(summary);
    rows.push(user("<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args></command-args>", "2026-01-01T10:00:05Z"));
    rows.push(user("<local-command-stdout>Compacted (ctrl+o to see full summary)</local-command-stdout>", "2026-01-01T10:00:05Z"));
    let st = turn_state(&rows, "");
    assert_eq!(st.phase, Phase::YourTurn, "a local command answers its own prompt; the turn before it still stands");
    assert_eq!(st.reply, "Done.");
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.len(), 2);
    assert_eq!(s.rounds[1].prompt, "/compact");
    let notices: Vec<&str> = s.rounds[1].items.iter().filter_map(|i| if let Item::Notice { text, .. } = i { Some(text.as_str()) } else { None }).collect();
    assert_eq!(notices, vec!["Context compacted, earlier messages summarized"], "no chip repeating the prompt, no terminal instruction");
    assert!(!s.rounds.iter().any(|r| r.prompt.starts_with("This session is being continued")));
    assert_eq!(first_prompt_title(&rows[2..], 72), "/compact");
    assert_eq!(s.context_tokens, 11752, "the context in use is the summary's size until the next turn");

    // A command run later in the same round keeps its output: the model it set.
    rows.push(user("<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args></command-args>", "2026-01-01T10:01:00Z"));
    rows.push(user("<local-command-stdout>Set model to `Opus 5.5`</local-command-stdout>", "2026-01-01T10:01:00Z"));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let notices: Vec<&str> = s.rounds[1].items.iter().filter_map(|i| if let Item::Notice { text, .. } = i { Some(text.as_str()) } else { None }).collect();
    assert_eq!(notices, vec!["Context compacted, earlier messages summarized", "Opus 5.5"]);

    let mut rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:01Z")];
    rows.push(user("/effort high", "2026-01-01T10:00:02Z"));
    rows.push(row(json!({"type": "system", "subtype": "local_command", "commandRun": {"command": "effort", "args": "high"}, "timestamp": "2026-01-01T10:00:03Z", "sessionId": "s1"})));
    assert_eq!(turn_state(&rows, "").phase, Phase::YourTurn);
    rows.push(user("/review this", "2026-01-01T10:00:04Z"));
    assert_eq!(turn_state(&rows, "").phase, Phase::Working, "a skill is a prompt like any other");
}

/// The effort is the one the last turn ran at, as Claude Code writes it
/// on its rows, for a session never sent `/effort` (one resumed at the
/// settings' level); a `/effort` after that turn is newer, until the next.
#[test]
fn the_effort_is_the_last_turns() {
    let ran = |effort: &str, ts: &str| {
        let mut r = assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", ts);
        r["effort"] = json!(effort);
        r
    };
    let build_of = |rows: &[Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:01Z")];
    assert_eq!(build_of(&rows).effort, "", "a transcript that says none");
    rows.push(user("again", "2026-01-01T10:00:02Z"));
    rows.push(ran("high", "2026-01-01T10:00:03Z"));
    assert_eq!(build_of(&rows).effort, "high");
    rows.push(user("/effort low", "2026-01-01T10:00:04Z"));
    rows.push(row(json!({"type": "system", "subtype": "local_command", "commandRun": {"command": "effort", "args": "low"}, "timestamp": "2026-01-01T10:00:05Z", "sessionId": "s1"})));
    assert_eq!(build_of(&rows).effort, "low", "set since the last turn");
    rows.push(user("and again", "2026-01-01T10:00:06Z"));
    rows.push(ran("max", "2026-01-01T10:00:07Z"));
    assert_eq!(build_of(&rows).effort, "max", "the turn after says what it ran at");
}

#[test]
fn tool_subjects_are_the_identifying_fragment() {
    let m = |v: Value| v.as_object().cloned().unwrap();
    assert_eq!(tool_subject("Read", &m(json!({"file_path": "/tmp/proj/src/a.rs"})), "/tmp/proj"), "src/a.rs");
    // Either separator style, on any OS: a transcript is read where it was
    // not written, and Windows does not count a POSIX path as absolute.
    assert_eq!(tool_subject("Read", &m(json!({"file_path": "C:\\Users\\jp\\proj\\src\\a.rs"})), "C:\\Users\\jp\\proj"), "src\\a.rs");
    assert_eq!(tool_subject("Read", &m(json!({"file_path": "/tmp/proj"})), "/tmp/proj/"), ".");
    assert_eq!(tool_subject("Grep", &m(json!({"pattern": "fn main", "path": "/tmp/proj"})), "/tmp/proj"), "fn main in .");
    assert_eq!(tool_subject("shell", &m(json!({"command": ["ls", "-la"]})), ""), "ls -la");
    assert_eq!(tool_subject("TodoWrite", &m(json!({"todos": [1, 2, 3]})), ""), "3 items");
}

#[test]
fn transcript_tail_restarts_on_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s.jsonl");
    fs::write(&p, "{\"type\":\"user\"}\n{\"type\":\"assis").unwrap();
    let mut tail = TranscriptTail::new(p.clone());
    assert_eq!(tail.read_new().len(), 1);
    fs::write(&p, "{\"type\":\"user\"}\n{\"type\":\"assistant\"}\n").unwrap();
    let rows = tail.read_new();
    assert!(!tail.restarted);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["type"], "assistant");
    fs::write(&p, "{\"type\":\"user\"}\n").unwrap();
    let rows = tail.read_new();
    assert!(tail.restarted);
    assert_eq!(rows.len(), 1);
}

#[test]
fn peek_finds_title_cwd_and_state() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("abc.jsonl");
    let mut text = String::new();
    for r in [user("first prompt here", "2026-01-01T10:00:00Z"), row(json!({"type": "ai-title", "aiTitle": "Fixing the bug"})), assistant(vec![json!({"type": "text", "text": "ok"})], "end_turn", "2026-01-01T10:00:03Z")] {
        text.push_str(&serde_json::to_string(&r).unwrap());
        text.push('\n');
    }
    fs::write(&p, text).unwrap();
    let r = peek(&p);
    assert_eq!(r.session_id, "s1");
    assert_eq!(r.cwd, "/tmp/proj");
    assert_eq!(r.title, "Fixing the bug");
    assert_eq!(r.state.phase, Phase::YourTurn);
    assert_eq!(r.started, "2026-01-01T10:00:00Z");
}

#[test]
fn archive_appends_and_rotates() {
    let (_home, _g) = isolated();
    let src_dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&src_dir).unwrap();
    let src = src_dir.join("sess.jsonl");
    fs::write(&src, "line1\n").unwrap();
    let r = SessionRef { agent: AgentId::ClaudeCode, session_id: "sess".into(), path: src.clone(), cwd: "/tmp/proj".into(), ..Default::default() };
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(stats.files, 1);
    let dst = archive::archive_dir().join("claude").join("proj").join("sess.jsonl");
    assert_eq!(fs::read_to_string(&dst).unwrap(), "line1\n");

    // Append: only the tail is copied.
    fs::write(&src, "line1\nline2\n").unwrap();
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(stats.files, 1);
    assert_eq!(stats.bytes, 6);
    assert_eq!(fs::read_to_string(&dst).unwrap(), "line1\nline2\n");

    // Unchanged: nothing copied.
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(stats.files, 0);

    // Rewritten shorter: the old copy is rotated, never overwritten.
    fs::write(&src, "new\n").unwrap();
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(stats.rotated, 1);
    assert_eq!(fs::read_to_string(&dst).unwrap(), "new\n");
    assert_eq!(fs::read_to_string(archive::archive_dir().join("claude").join("proj").join("sess.gen1.jsonl")).unwrap(), "line1\nline2\n");

    // The archived copy is listed as a peer source once the original is gone.
    fs::remove_file(&src).unwrap();
    let refs = emaki_core::adapters::index_all(0, &[]);
    let kept: Vec<&SessionRef> = refs.iter().filter(|x| x.archived).collect();
    assert_eq!(kept.len(), 2, "session and its generation file");
    // Feeding the archive its own file is a no-op.
    let again = archive::sweep(&refs);
    assert_eq!(again.files, 0);
    assert_eq!(again.rotated, 0);
}

#[test]
fn a_copy_set_aside_when_earlier_rows_changed() {
    let (_home, _g) = isolated();
    let src_dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&src_dir).unwrap();
    let src = src_dir.join("sess.jsonl");
    fs::write(&src, "line1\n").unwrap();
    let r = SessionRef { agent: AgentId::ClaudeCode, session_id: "sess".into(), path: src.clone(), cwd: "/tmp/proj".into(), ..Default::default() };
    archive::sweep(std::slice::from_ref(&r));
    // Longer, but not the same file grown: what was archived is kept.
    fs::write(&src, "LINE1\nline2\n").unwrap();
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(stats.rotated, 1);
    let dir = archive::archive_dir().join("claude").join("proj");
    assert_eq!(fs::read_to_string(dir.join("sess.jsonl")).unwrap(), "LINE1\nline2\n");
    assert_eq!(fs::read_to_string(dir.join("sess.gen1.jsonl")).unwrap(), "line1\n");
}

#[test]
fn a_copy_that_is_not_the_source_is_taken_again() {
    let (_home, _g) = isolated();
    let src_dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&src_dir).unwrap();
    let src = src_dir.join("sess.jsonl");
    fs::write(&src, "a\nb\nc\n").unwrap();
    let r = SessionRef { agent: AgentId::ClaudeCode, session_id: "sess".into(), path: src.clone(), cwd: "/tmp/proj".into(), ..Default::default() };
    archive::sweep(std::slice::from_ref(&r));
    let dir = archive::archive_dir().join("claude").join("proj");
    let dst = dir.join("sess.jsonl");
    // As an earlier Emaki left some: a row missing, a row twice, and its
    // record saying the copy is whole and was never looked at again.
    fs::write(&dst, "a\nc\nc\n").unwrap();
    let state = archive::archive_dir().join("state.json");
    let mut record: serde_json::Value = serde_json::from_str(&fs::read_to_string(&state).unwrap()).unwrap();
    for entry in record.as_object_mut().unwrap().values_mut() {
        entry["shared"] = false.into();
    }
    fs::write(&state, record.to_string()).unwrap();
    let stats = archive::sweep(std::slice::from_ref(&r));
    assert_eq!(fs::read_to_string(&dst).unwrap(), "a\nb\nc\n");
    assert_eq!(stats.rotated, 0, "it held nothing the source lacks");
    assert!(!dir.join("sess.gen1.jsonl").exists());
    // Looked at once: the next sweep has nothing to do.
    assert_eq!(archive::sweep(std::slice::from_ref(&r)).shared, 0);
}

#[test]
fn a_stale_copy_is_packed_and_reads_the_same() {
    let (_home, _g) = isolated();
    let dir = archive::archive_dir().join("claude").join("proj");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.jsonl");
    let text = "{\"type\":\"user\",\"message\":\"the same words over and over\"}\n".repeat(8000);
    fs::write(&path, &text).unwrap();
    let r = SessionRef { agent: AgentId::ClaudeCode, session_id: "old".into(), path: path.clone(), archived: true, kept: true, mtime: 1.0, ..Default::default() };
    // One the agent still has, and one only just gone, are left alone.
    let live = SessionRef { archived: false, kept: false, ..r.clone() };
    assert_eq!(archive::pack_stale(std::slice::from_ref(&live)), 0);
    let fresh = SessionRef { mtime: emaki_core::transcript::mtime_secs(&fs::metadata(&path).unwrap()), ..r.clone() };
    assert_eq!(archive::pack_stale(std::slice::from_ref(&fresh)), 0);

    let packed = archive::pack_stale(std::slice::from_ref(&r));
    assert_eq!(fs::read_to_string(&path).unwrap(), text, "the same bytes, packed or not");
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(packed, 1);
        let st = fs::metadata(&path).unwrap();
        assert!(st.blocks() * 512 < st.len() / 2, "it takes less room than it holds");
        // A second look finds nothing left to do.
        assert_eq!(archive::pack_stale(std::slice::from_ref(&r)), 0);
    }
    let _ = packed;
}

#[test]
fn search_indexes_and_groups_hits() {
    let (_home, _g) = isolated();
    let src_dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&src_dir).unwrap();
    let src = src_dir.join("s1.jsonl");
    let rows = vec![
        user("please fix the reveal.js fragment bug", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "The fragment bug is in slides.js"})], "end_turn", "2026-01-01T10:00:03Z"),
    ];
    let text: String = rows.iter().map(|r| serde_json::to_string(r).unwrap() + "\n").collect();
    fs::write(&src, text).unwrap();
    let refs = emaki_core::adapters::index_all(0, &[]);
    assert_eq!(refs.len(), 1);
    let mut idx = SearchIndex::open().unwrap();
    let report = idx.sync(&refs, false);
    assert_eq!(report.indexed, 1);
    assert_eq!(report.documents, 2);
    let res = idx.search("fragment bug", 100, 4);
    assert_eq!(res.sessions.len(), 1);
    assert_eq!(res.sessions[0].hits, 2);
    assert!(res.sessions[0].matches[0].snippet.contains('\x02'));
    let again = idx.sync(&refs, false);
    assert_eq!(again.skipped, 1);
    // Written again as an agent writes: left for later while the file is
    // still being written and was indexed a moment ago, taken once it has
    // been still.
    let more = vec![user("and the fragment test", "2026-01-01T10:01:00Z")];
    let mut f = fs::OpenOptions::new().append(true).open(&src).unwrap();
    use std::io::Write as _;
    f.write_all((serde_json::to_string(&more[0]).unwrap() + "\n").as_bytes()).unwrap();
    drop(f);
    let refs = emaki_core::adapters::index_all(0, &[]);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let busy = idx.sync_paced(&refs, now);
    assert_eq!((busy.indexed, busy.deferred), (0, 1));
    assert_eq!(idx.search("fragment", 100, 4).sessions[0].hits, 2);
    let quiet = idx.sync_paced(&refs, now + emaki_core::search::QUIET_AFTER + 1.);
    assert_eq!((quiet.indexed, quiet.deferred), (1, 0));
    assert_eq!(idx.search("fragment", 100, 4).sessions[0].hits, 3);
    assert_eq!(fts_query("rm -rf a:b \"exact phrase\" rev*"), "\"rm\" \"rf\" \"a b\" \"exact phrase\" \"rev\"*");
}

#[test]
fn a_growing_session_builds_as_a_whole_read_does() {
    let (_home, _g) = isolated();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s1.jsonl");
    let write = |rows: &[Value], append: bool| {
        use std::io::Write as _;
        let text: String = rows.iter().map(|r| serde_json::to_string(r).unwrap() + "\n").collect();
        let mut f = fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&path).unwrap();
        f.write_all(text.as_bytes()).unwrap();
    };
    let whole = |path: &std::path::Path| serde_json::to_value(emaki_core::build::build_from_path(path, "/tmp/proj")).unwrap();
    let mut live = emaki_core::build::LiveRows::new(&path);
    write(&[user("look at this", "2026-01-01T10:00:00Z")], false);
    assert_eq!(serde_json::to_value(live.build("/tmp/proj")).unwrap(), whole(&path));
    // Grown as an agent writes: a reply, a tool call and its result, and a
    // prompt with a picture, whose bytes neither build keeps.
    write(
        &[
            assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}})], "tool_use", "2026-01-01T10:00:02Z"),
            tool_result("t1", "a.txt", "2026-01-01T10:00:03Z"),
            assistant(vec![json!({"type": "text", "text": "One file."})], "end_turn", "2026-01-01T10:00:04Z"),
            json!({"type": "user", "uuid": "u-pic", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1", "cwd": "/tmp/proj",
                "message": {"role": "user", "content": [{"type": "text", "text": "[Image #1] and this"}, {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}]}}),
        ],
        true,
    );
    let grown = live.build("/tmp/proj");
    assert_eq!(serde_json::to_value(&grown).unwrap(), whole(&path));
    assert_eq!(grown.rounds.len(), 2);
    // Put in its place shorter (`--resume` writes a new file): read from
    // its start.
    std::fs::remove_file(&path).unwrap();
    write(&[user("fresh start", "2026-01-02T09:00:00Z")], false);
    let again = live.build("/tmp/proj");
    assert_eq!(serde_json::to_value(&again).unwrap(), whole(&path));
    assert_eq!(again.rounds.len(), 1);
}

/// Read after every row, a session is what it is read whole, whatever a row
/// says of those before it: a result of a call some rounds back, a stop that
/// takes the prompt out, a prompt taken back, a rewind, a message waiting in
/// the queue, and a subagent's file that comes, grows and goes.
#[test]
fn a_session_followed_row_by_row_is_the_one_read_whole() {
    let (_home, _g) = isolated();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s1.jsonl");
    let subs = dir.path().join("s1").join("subagents");
    fs::create_dir_all(&subs).unwrap();
    let text = |words: &str| json!([{"type": "text", "text": words}]);
    let mut n = 0;
    let mut row = |kind: &str, uuid: &str, parent: &str, content: Value, more: Value| {
        n += 1;
        let mut r = json!({"type": kind, "uuid": uuid, "parentUuid": parent, "timestamp": format!("2026-01-01T10:{:02}:{:02}Z", n / 60, n % 60), "sessionId": "s1", "cwd": "/tmp/proj",
            "message": {"role": kind, "model": "claude-opus-5-5", "content": content}});
        r.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        r
    };
    let typed = || json!({"promptSource": "typed"});
    let rows = vec![
        // A turn whose task's result comes a round later.
        row("user", "u1", "", text("begin"), typed()),
        row("assistant", "a1", "u1", json!([{"type": "tool_use", "id": "task", "name": "Task", "input": {"prompt": "look"}}]), json!({})),
        row("assistant", "a2", "a1", json!([{"type": "tool_use", "id": "late", "name": "Bash", "input": {"command": "sleep 9"}}]), json!({})),
        row("user", "u2", "a2", text("and another"), typed()),
        row("user", "r1", "u2", json!([{"type": "tool_result", "tool_use_id": "late", "content": "done"}]), json!({})),
        row("assistant", "a3", "r1", text("Both."), json!({})),
        // One stopped before anything was done with it: the round before
        // is the last again.
        row("user", "u3", "a3", text("no, wait"), typed()),
        row("user", "i1", "u3", text("[Request interrupted by user]"), json!({})),
        // One taken back at once, known by the next beside it.
        row("user", "u4", "a3", text("a slip"), typed()),
        row("user", "u5", "a3", text("what was meant"), typed()),
        row("assistant", "a5", "u5", text("Yes."), json!({})),
        // A message in the queue, and then taken up.
        json!({"type": "queue-operation", "operation": "enqueue", "content": "while you work", "timestamp": "2026-01-01T10:05:00Z", "sessionId": "s1"}),
        json!({"type": "queue-operation", "operation": "dequeue", "timestamp": "2026-01-01T10:05:01Z", "sessionId": "s1"}),
        row("user", "u6", "a5", text("while you work"), json!({"promptSource": "queued"})),
        row("assistant", "a6", "u6", text("Seen."), json!({})),
        json!({"type": "system", "subtype": "turn_duration", "uuid": "d1", "parentUuid": "a6", "durationMs": 61000, "timestamp": "2026-01-01T10:05:09Z", "sessionId": "s1"}),
        // A rewind to the fifth prompt's place.
        row("user", "u7", "a3", text("the other way"), typed()),
        row("assistant", "a7", "u7", text("That way, then."), json!({})),
    ];
    let of_task = |k: usize| -> String { (0..k).map(|i| json!({"type": if i % 2 == 0 { "user" } else { "assistant" }, "uuid": format!("t{i}"), "isSidechain": true, "timestamp": format!("2026-01-01T10:00:1{i}Z"), "message": {"role": "user", "content": format!("part {i}")}}).to_string() + "\n").collect() };
    let mut live = emaki_core::build::LiveRows::new(&path);
    let mut file = fs::File::create(&path).unwrap();
    let mut seen: Vec<Vec<String>> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        use std::io::Write as _;
        writeln!(file, "{row}").unwrap();
        match i {
            3 => fs::write(subs.join("agent-x.jsonl"), of_task(2)).unwrap(),
            4 => fs::write(subs.join("agent-x.meta.json"), r#"{"toolUseId": "task", "agentType": "Explore"}"#).unwrap(),
            6 => fs::write(subs.join("agent-x.jsonl"), of_task(4)).unwrap(),
            16 => fs::remove_file(subs.join("agent-x.jsonl")).unwrap(),
            _ => {}
        }
        let grown = live.build("");
        assert_eq!(serde_json::to_value(&grown).unwrap(), serde_json::to_value(emaki_core::build::build_from_path(&path, "")).unwrap(), "after row {i}");
        seen.push(grown.rounds.iter().map(|r| r.prompt.clone()).collect());
        let task = grown.rounds[0].tool_calls().next().map_or(0, |c| c.subagent.iter().map(|r| 1 + r.items.len()).sum());
        assert_eq!(task, match i { 0..=3 => 0, 4..=5 => 2, 6..=15 => 4, _ => 0 }, "after row {i}");
    }
    assert_eq!(seen[6], ["begin", "and another", "no, wait"]);
    assert_eq!(seen[7], ["begin", "and another"]);
    assert_eq!(seen[10], ["begin", "and another", "what was meant"]);
    assert_eq!(seen[11], ["begin", "and another", "what was meant", "while you work"]);
    assert_eq!(seen[17], ["begin", "and another", "the other way"]);
}

/// A round nothing was added to is the same round in the session read next,
/// and what the find bar and the outline made of it is kept.
#[test]
fn a_round_that_did_not_change_is_the_same_round() {
    use emaki_core::{find::FindIndex, outline::Outline};
    let (_home, _g) = isolated();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s1.jsonl");
    let mut text = String::new();
    let mut live = emaki_core::build::LiveRows::new(&path);
    let mut turn = |ask: &str, reply: &str, at: &str| {
        text += &format!("{}\n{}\n", user(ask, &format!("2026-01-01T10:{at}:00Z")), assistant(vec![json!({"type": "text", "text": reply})], "end_turn", &format!("2026-01-01T10:{at}:02Z")));
        fs::write(&path, &text).unwrap();
        live.build("")
    };
    let (first, mut outline) = (turn("One", "Uno", "01"), Outline::default());
    outline.of(&first.rounds);
    let index = FindIndex::build(&first);
    let then = turn("Two", "Dos", "02");
    assert!(std::sync::Arc::ptr_eq(&first.rounds[0], &then.rounds[0]));
    assert!(index.is_of(&first.rounds) && !index.is_of(&then.rounds));
    let hits = |index: &FindIndex, q: &str| index.find(q).iter().map(|h| (h.round, h.item)).collect::<Vec<_>>();
    let again = FindIndex::of(&then.rounds, Some(&index), &emaki_core::find::AsWritten);
    assert_eq!((hits(&again, "uno"), hits(&again, "dos"), hits(&again, "o")), (vec![(0, Some(0))], vec![(1, Some(0))], hits(&FindIndex::build(&then), "o")));
    assert_eq!(*outline.of(&then.rounds), emaki_core::outline::of(&then));
}

/// A write to a session listed is that one read again; a write to one that
/// is not, or that puts it in another folder, asks for the whole list.
#[test]
fn a_write_to_a_listed_session_reads_that_one() {
    use emaki_core::adapters::{claude::written, index_all};
    let (_home, _g) = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&dir).unwrap();
    let put = |id: &str, rows: &[Value]| {
        let file = dir.join(format!("{id}.jsonl"));
        fs::write(&file, rows.iter().map(|r| format!("{r}\n").replace("\"s1\"", &format!("\"{id}\""))).collect::<String>()).unwrap();
        file
    };
    let (ask, more) = (user("Begin", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-03T10:00:00Z"));
    let a = put("aaa", std::slice::from_ref(&ask));
    put("bbb", &[user("Begin", "2026-01-02T10:00:00Z")]);
    let mut refs = index_all(0, &[]);
    let ids = |refs: &[SessionRef]| refs.iter().map(|r| r.session_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&refs), ["bbb", "aaa"]);
    put("aaa", &[ask, more]);
    assert!(written(&mut refs, &a));
    assert_eq!(refs, index_all(0, &[]));
    assert_eq!(ids(&refs), ["aaa", "bbb"]);
    assert!(written(&mut refs, &dir.join("aaa").join("subagents").join("agent-1.jsonl")));
    assert!(!written(&mut refs, &put("ccc", &[user("New", "2026-01-04T10:00:00Z")])));
    assert!(!written(&mut refs, std::path::Path::new("/elsewhere/aaa.jsonl")));
}

#[test]
fn redactor_masks_secrets_and_skips_innocuous() {
    let r = Redactor::new(true, &[]);
    assert_eq!(r.scrub("key sk-ant-abcdefghijklmnopqrstuvwxyz1234 here"), "key [redacted] here");
    assert_eq!(r.scrub("DATABASE_PASSWORD=hunter22"), "DATABASE_PASSWORD=[redacted]");
    assert_eq!(r.scrub("password: ${SECRET}"), "password: ${SECRET}");
    assert_eq!(r.scrub("Authorization: Bearer abcdefghij"), "Authorization: Bearer [redacted]");
    assert_eq!(r.scrub("nothing to see"), "nothing to see");
}

#[test]
fn codex_rollout_becomes_rounds() {
    let rows: Vec<Value> = vec![
        json!({"timestamp": "2026-03-02T02:38:00Z", "type": "session_meta", "payload": {"id": "c1", "cwd": "/tmp/proj", "cli_version": "0.34.0", "git": {"branch": "main"}}}),
        json!({"timestamp": "2026-03-02T02:38:01Z", "type": "turn_context", "payload": {"model": "gpt-5-codex"}}),
        json!({"timestamp": "2026-03-02T02:38:02Z", "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<environment_context>\n<cwd>/tmp</cwd>\n</environment_context>\nlist files"}]}}),
        json!({"timestamp": "2026-03-02T02:38:03Z", "type": "response_item", "payload": {"type": "reasoning", "summary": [{"type": "summary_text", "text": "I should list."}]}}),
        json!({"timestamp": "2026-03-02T02:38:04Z", "type": "response_item", "payload": {"type": "function_call", "name": "shell", "call_id": "f1", "arguments": "{\"command\":[\"ls\",\"-la\"]}"}}),
        json!({"timestamp": "2026-03-02T02:38:05Z", "type": "response_item", "payload": {"type": "function_call_output", "call_id": "f1", "output": "a\nb"}}),
        json!({"timestamp": "2026-03-02T02:38:06Z", "type": "response_item", "payload": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Two files."}]}}),
    ];
    let s = build_codex(&rows, "");
    assert_eq!(s.agent, AgentId::Codex);
    assert_eq!(s.id, "c1");
    assert_eq!(s.cwd, "/tmp/proj");
    assert_eq!(s.git_branch, "main");
    assert_eq!(s.models, vec!["gpt-5-codex"]);
    assert_eq!(s.rounds.len(), 1);
    let r = &s.rounds[0];
    assert_eq!(r.prompt, "list files");
    assert_eq!(r.items.len(), 3);
    assert!(matches!(r.items[0], Item::Thinking { .. }));
    let call = r.tool_calls().next().unwrap();
    assert_eq!(call.subject, "ls -la");
    assert_eq!(call.stdout, "a\nb");
    assert_eq!(call.status, CallStatus::Ok);
    assert_eq!(s.title, "list files");
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!(st.phase, Phase::YourTurn);
    assert_eq!(st.reply, "Two files.");
}

#[test]
fn read_all_skips_bad_lines() {
    let dir = tempfile::tempdir().unwrap();
    let p: PathBuf = dir.path().join("x.jsonl");
    fs::write(&p, "{\"a\":1}\nnot json\n\n[1,2]\n{\"b\":2}\n").unwrap();
    assert_eq!(read_all(&p).len(), 2);
}

/// Claude Code's records of its requests are not read: a prompt and its
/// reply with one between them make the same conversation as without it.
#[test]
fn request_records_are_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let (plain, with) = (dir.path().join("plain.jsonl"), dir.path().join("with.jsonl"));
    let user = r#"{"type":"user","message":{"role":"user","content":"hello"},"uuid":"u1","parentUuid":null,"timestamp":"2026-10-15T10:00:00Z","sessionId":"s1","cwd":"/tmp/p"}"#;
    let reply = r#"{"type":"assistant","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"text","text":"Hi."}]},"uuid":"a1","parentUuid":"u1","timestamp":"2026-10-15T10:00:02Z","sessionId":"s1","cwd":"/tmp/p"}"#;
    let record = r#"{"type":"api-request-blob","sessionId":"s1","timestamp":"2026-10-15T10:00:01Z","body":{"messages":[{"role":"user","content":"hello"}]}}"#;
    fs::write(&plain, format!("{user}\n{reply}\n")).unwrap();
    fs::write(&with, format!("{user}\n{record}\n{reply}\n")).unwrap();
    assert_eq!(read_all(&with).len(), 2);
    let (a, b) = (emaki_core::adapters::load_path(&plain), emaki_core::adapters::load_path(&with));
    assert_eq!(serde_json::to_string(&a.rounds).unwrap(), serde_json::to_string(&b.rounds).unwrap());
    assert_eq!(b.rounds.len(), 1);
}

#[test]
fn model_label_reads_ids_and_aliases() {
    use emaki_core::driver::model_label;
    assert_eq!(model_label(""), "Default model");
    assert_eq!(model_label("default"), "Default model");
    assert_eq!(model_label("opus"), "Opus");
    assert_eq!(model_label("opus[1m]"), "Opus 1M");
    assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
    assert_eq!(model_label("claude-fable-5-1"), "Fable 5.1");
    assert_eq!(model_label("claude-haiku-4-5-20251001"), "Haiku 4.5");
    assert_eq!(model_label("claude-3-5-sonnet-20241022"), "Sonnet 3.5");
    assert_eq!(model_label("claude-sonnet-4-20250514"), "Sonnet 4");
}

/// The lists are the agent's: the models and their effort levels from an
/// `initialize` reply, the modes from `--help`. Both as 2.1.289 gives them.
#[test]
fn options_are_what_the_agent_lists() {
    use emaki_core::driver::{help_values, options_from};
    let help = "  --effort <level>                      Effort level for the current session\n                                        (low, medium, high, xhigh, max)\n  --environment <environment_id>        Create a new cloud session\n  --model <model>                       Model for the current session. Provide\n                                        an alias for the latest model (e.g.\n                                        'fable', 'opus', or 'sonnet') or a\n                                        model's full name.\n  --permission-mode <mode>              Permission mode to use for the session\n                                        (choices: \"acceptEdits\", \"auto\",\n                                        \"bypassPermissions\", \"manual\",\n                                        \"dontAsk\", \"plan\", \"sprint\")\n  --plugin-dir <path>                   Load a plugin\n";
    assert_eq!(help_values(help, "--effort"), ["low", "medium", "high", "xhigh", "max"]);
    // A sentence in brackets is not a list, and an option not there has none.
    assert!(help_values(help, "--model").is_empty());
    assert!(help_values(help, "--nothing").is_empty());

    let reply = json!({"models": [
        {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)", "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
        {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5", "description": "For complex work and everyday tasks", "supportsEffort": true, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
        {"value": "haiku", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5", "description": "Fastest for quick answers"},
        {"value": "claude-opus-4-6", "resolvedModel": "claude-opus-4-6", "displayName": "Opus 4.6", "description": "Best for everyday, complex tasks", "supportedEffortLevels": ["low", "medium", "high", "max"]},
    ]});
    let o = options_from(&reply, help);
    // The modes in the agent's order, under the names the wire takes:
    // `--help` says "manual" where the wire says "default".
    let modes: Vec<&str> = o.modes.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(modes, ["acceptEdits", "auto", "bypassPermissions", "default", "dontAsk", "plan", "sprint"]);
    assert_eq!(o.mode("default").unwrap().label, "Manual");
    assert_eq!(o.mode("acceptEdits").unwrap().label, "Accept edits");
    // A mode this build has never met is offered under its own name.
    assert_eq!(o.mode("sprint").unwrap().label, "Sprint");
    assert_eq!(o.mode("sprint").unwrap().detail, "");
    // Claude Code's own color for a mode it has one for, light then dark.
    assert_eq!(o.mode("plan").unwrap().color, Some([0x006666, 0x48968C]));
    assert_eq!(o.mode("sprint").unwrap().color, None);

    assert_eq!(o.models.len(), 4);
    assert_eq!(o.default_model, "default");
    // A session reports the id; the named model answers before the default's stand-in.
    assert_eq!(o.model("claude-opus-5-5").unwrap().label, "Opus 5.5");
    assert_eq!(o.model("default").unwrap().label, "Default (recommended)");
    assert_eq!(o.model("opus").unwrap().detail, "For complex work and everyday tasks");
    assert!(o.model("gpt-9").is_none());
    // Each model has its own levels; one that takes none has none, and a
    // model off the list gets the agent's levels at large.
    let keys = |model: &str| o.efforts_for(model).iter().map(|e| e.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys("claude-opus-4-6"), ["low", "medium", "high", "max"]);
    assert!(keys("haiku").is_empty());
    assert_eq!(keys("gpt-9"), ["low", "medium", "high", "xhigh", "max"]);
    assert_eq!(o.effort_label("opus", "xhigh"), "Extra high");
    // Claude Code's slider colors: one per level, and a rainbow for max.
    let level = |key: &str| o.efforts.iter().find(|e| e.key == key).unwrap();
    assert_eq!(level("low").color, Some([0x966C1E, 0xFFC107]));
    assert_eq!(level("high").color, Some([0x5769F7, 0xB1B9F9]));
    assert_eq!(level("max").color, None);
    assert_eq!(level("max").spectrum.len(), 7);
    assert_eq!(o.effort_label("opus", "turbo"), "Turbo");
    // No model says whether it has the automatic mode, as an older release's
    // do not; once one does, the rest have none.
    assert!(o.models.iter().all(|m| !m.no_auto));
    let o = options_from(&json!({"models": [{"value": "opus", "supportsAutoMode": true}, {"value": "haiku"}]}), help);
    assert_eq!(o.models.iter().map(|m| m.no_auto).collect::<Vec<_>>(), [false, true]);
    assert_eq!(emaki_core::options::humanize("readOnly-fast_mode"), "Read only fast mode");
}

#[test]
fn options_are_kept_for_the_next_launch() {
    use emaki_core::model::AgentId;
    use emaki_core::options::{Choice, Options};
    let (_home, _guard) = isolated();
    assert!(Options::cached(AgentId::ClaudeCode).is_empty());
    let o = Options { modes: vec![Choice { key: "plan".into(), label: "Plan".into(), ..Default::default() }], ..Default::default() };
    o.remember(AgentId::ClaudeCode);
    // An agent that did not answer does not wipe what is known.
    Options::default().remember(AgentId::ClaudeCode);
    assert_eq!(Options::cached(AgentId::ClaudeCode), o);
    assert!(Options::cached(AgentId::Codex).is_empty());
}

#[test]
fn a_terminal_color_is_answered_in_both_themes() {
    use emaki_core::driver::theme_pair;
    // The thinking yellow of the dark theme, and the light theme's own.
    assert_eq!(theme_pair(0xFFC107), Some([0x966C1E, 0xFFC107]));
    assert_eq!(theme_pair(0x966C1E), Some([0x966C1E, 0xFFC107]));
    // The mark's color is one shade in both.
    assert_eq!(theme_pair(0xD77757), Some([0xD77757, 0xD77757]));
    assert_eq!(theme_pair(0x123456), None);
}

/// The prompt in its shell mode is still the prompt: "!" where "❯" is.
#[test]
fn the_prompt_in_shell_mode_is_a_prompt() {
    use emaki_core::driver::{prompt_on_screen, shell_on_screen};
    let rule = "─".repeat(40);
    let screen = |line: &str| format!("{rule}\n{line}\n{rule}\n  ! for shell mode\n");
    assert_eq!((prompt_on_screen(&screen("! echo hi")), shell_on_screen(&screen("! echo hi"))), (Some(false), true));
    assert_eq!((prompt_on_screen(&screen("! \x1b[2mTry \"ls\"\x1b[22m")), shell_on_screen(&screen("!"))), (Some(true), true));
    assert_eq!((prompt_on_screen(&screen("❯ ")), shell_on_screen(&screen("❯ "))), (Some(true), false));
}

#[test]
fn working_on_screen_is_the_line_over_the_prompt() {
    use emaki_core::driver::working_on_screen;
    let foot = "\n\n────\n❯ \n────\n  Context 16% | 5h: 8% (3h33m)\n  ⏵⏵ auto mode on (shift+tab to cycle)\n";
    // As Kaku hands it over with colors, 2.1.289.
    let line = "\x1b[38:2::215:119:87m✽\x1b[39m \x1b[38:2::223:134:102mEmbellishing…\x1b[38:2::215:119:87m \x1b[38:2::153:153:153m(26s · ↓\x1b[39m \x1b[38:2::153:153:153m1.5k tokens)\r";
    let w = working_on_screen(&format!("⏺ Reading… the file\n\n{line}\n  ⎿  Tip: Connect Claude to your IDE · /ide{foot}")).unwrap();
    assert_eq!(w.verb, "Embellishing…");
    assert_eq!(w.color, Some(0xD77757));
    assert_eq!(w.detail, vec![("(26s · ↓ 1.5k tokens)".to_string(), Some(0x999999))]);
    let pulsing = "\x1b[38:2::215:119:87m✶\x1b[39m \x1b[38:2::215:119:87mBillowing… \x1b[38:2::153:153:153m(2m 50s · \x1b[38:2::185:185:185mthinking\x1b[38:2::153:153:153m)\r";
    assert_eq!(working_on_screen(&format!("{pulsing}{foot}")).unwrap().detail, vec![("(2m 50s · thinking)".to_string(), Some(0x999999))]);
    // A turn gone quiet: the mark in bold behind a character-set
    // sequence, the colors turning warm.
    let quiet = "\x1b(B\x1b[0;1m\x1b[38:2::235:156:47m✻\x1b(B\x1b[0m \x1b[38:2::235:156:47mBillowing… \x1b[38:2::153:153:153m(3m 5s)\r";
    let w = working_on_screen(&format!("{quiet}{foot}")).unwrap();
    assert_eq!((w.verb.as_str(), w.color), ("Billowing…", Some(0xEB9C2F)));
    // Plain, as Terminal and iTerm2 give it.
    let w = working_on_screen(&format!("· Embellishing… (3s · thinking with medium effort){foot}")).unwrap();
    assert_eq!((w.verb.as_str(), w.color), ("Embellishing…", None));
    assert_eq!(w.detail, vec![("(3s · thinking with medium effort)".to_string(), None)]);
    assert_eq!(working_on_screen(&format!("✳ Running the tests…{foot}")).unwrap().detail, vec![]);
    // A finished turn, a tool call and a quoted line are not it.
    assert_eq!(working_on_screen(&format!("✻ Brewed for 11s · done 9:44 PM{foot}")), None);
    assert_eq!(working_on_screen(&format!("⏺ Reading… something{foot}")), None);
    assert_eq!(working_on_screen(&format!("  · Embellishing… (3s){foot}")), None);
}

#[test]
fn dialog_on_screen_is_the_question_and_its_choices() {
    use emaki_core::driver::dialog_on_screen;
    let rule = "─".repeat(60);
    // Two questions, the first showing (2.1.289, read off a pty).
    let screen = format!("❯ ask me\n{rule}\n←  ☐ Fruit  ☒ Colors  ✔ Submit  →\nWhich fruit?\n❯ 1. Apple\n     Crisp and sweet,\n     red or green\n  2. Banana\n     Soft\n  3. Type something.\n{rule}\n  4. Chat about this\nEnter to select · Tab/Arrow keys to navigate · Esc to cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.tabs, vec![("Fruit".to_string(), false), ("Colors".to_string(), true), ("Submit".to_string(), false)]);
    assert_eq!(d.body, vec!["Which fruit?"]);
    assert_eq!(d.current, None);
    // With its colors, the tab showing is the one on a ground of its own.
    let lit = screen.replace("☒ Colors", "\x1b[48:2::177:185:249m\x1b[38:2::0:0:0m ☒ Colors \x1b[49m\x1b[39m");
    assert_eq!(dialog_on_screen(&lit).unwrap().current, Some(1));
    assert_eq!(d.options.iter().map(|o| (o.n, o.label.as_str())).collect::<Vec<_>>(), vec![(1, "Apple"), (2, "Banana"), (3, "Type something."), (4, "Chat about this")]);
    assert_eq!(d.options[0].detail, "Crisp and sweet, red or green");
    assert!(!d.multi);
    // One that takes several.
    let screen = format!("{rule}\n←  ☒ Fruit  ☐ Colors  ✔ Submit  →\nWhich colors?\n❯ 1. [✔] Red\n         Warm\n  2. [ ] Green\n  3. [ ] Type something\n     Submit\n{rule}\n  4. Chat about this\nEnter to select · Tab/Arrow keys to navigate · Esc to cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert!(d.multi);
    assert_eq!(d.options.iter().map(|o| o.checked).collect::<Vec<_>>(), vec![Some(true), Some(false), Some(false), None]);
    assert_eq!((d.options[0].label.as_str(), d.options[0].detail.as_str(), d.options[2].detail.as_str()), ("Red", "Warm", ""));
    // The review, and an approval.
    let screen = format!("{rule}\n←  ☒ Fruit  ☒ Colors  ✔ Submit  →\nReview your answers\n ● Which fruit?\n   → Banana\nReady to submit your answers?\n❯ 1. Submit answers\n  2. Cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.body, vec!["Review your answers", "Which fruit?", "→ Banana", "Ready to submit your answers?"]);
    assert_eq!(d.options.len(), 2);
    // The tabs and the review as 2.1.345 draws them: "Ask" a word of the
    // row's own, a tick after a tab answered, the one showing reversed;
    // each answer "Fruit:  Apple" under no heading.
    let screen = format!("{rule}\n  \x1b[1mAsk\x1b[0m  Fruit ✔  \x1b[1m\x1b[7m Color \x1b[0m  Submit\n  Which color do you prefer?\n  ❯ 1. Red\n       Red\n    2. Blue\n       Blue\n    3. Type something else\n  ↑/↓ to navigate · ←/→ to switch · enter to select · esc to cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.tabs, vec![("Fruit".to_string(), true), ("Color".to_string(), false), ("Submit".to_string(), false)]);
    assert_eq!(d.current, Some(1));
    assert_eq!(d.body, vec!["Which color do you prefer?"]);
    let screen = format!("{rule}\n  \x1b[1mAsk\x1b[0m  Fruit ✔   Color ✔  \x1b[1m\x1b[7m Submit \x1b[0m\n  \x1b[1mFruit:\x1b[0m  Apple\n  \x1b[1mColor:\x1b[0m  Red\n  ❯ 1. Submit answers\n    2. Cancel\n  ↑/↓ to navigate · ←/→ to switch · enter to select · esc to cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.current, Some(2));
    assert_eq!(d.body, vec!["Review your answers", "Fruit", "→ Apple", "Color", "→ Red"]);
    assert_eq!(d.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), vec!["Submit answers", "Cancel"]);
    let screen = format!("⏺ earlier\n{rule}\n❯ old\n{rule}\n Bash command\n{}\n │ touch x\n{}\n Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and always allow access to /tmp/a\n      from this project\n   3. No\n Esc to cancel · Tab to amend\n", "╌".repeat(40), "╌".repeat(40));
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.body, vec!["Bash command", "touch x", "Do you want to proceed?"]);
    // A choice of leave has no words under it but the rest of its own.
    assert_eq!((d.options[1].label.as_str(), d.options[1].detail.as_str()), ("Yes, and always allow access to /tmp/a from this project", ""));
    // The question a cold resume asks (2.1.312): its foot names Esc as
    // resume, not cancel, and is no choice's detail.
    let screen = format!("✻ Cogitated for 6m 44s · done 7:07 PM\n\n{rule}\n  Resume this conversation?\n\n  This conversation has been inactive for 1h 45m and is 777.1k tokens long.\n\n  ❯ 1. Resume\n    2. Start a new conversation  Claude can look this one up if you refer to it later\n\n  Enter to confirm · Esc to resume\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.body[0], "Resume this conversation?");
    assert_eq!(d.options.iter().map(|o| (o.n, o.detail.as_str(), o.cursor)).collect::<Vec<_>>(), vec![(1, "", true), (2, "", false)]);
    // The prompt is not a dialog.
    assert_eq!(dialog_on_screen(&format!("⏺ 1. one\n  2. two\n{rule}\n❯ \n{rule}\n  Context 16%\n  ⏵⏵ auto mode on\n")), None);
    // A named session has a rule under the dialog with its name on it,
    // which is not the dialog's; under the prompt it is still no dialog.
    let named = format!("{rule} v0.1.7 - File system ─");
    let screen = format!("❯ ask me\n{rule}\n←  ☒ Fruit  ☐ Colors  ✔ Submit  →\nWhich color?\n❯ 1. Red\n  2. Type something.\n{rule}\n  3. Chat about this\n\nEnter to select · Tab/Arrow keys to navigate · Esc to cancel\n{named}\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!((d.body, d.options.len(), d.tabs.len()), (vec!["Which color?".to_string()], 3, 3));
    assert_eq!(dialog_on_screen(&format!("{rule}\n⏺ 1. one\n  2. two\n{rule}\n❯ 3. typed\n{named}\n")), None);
    // A message with a list of its own in the prompt is words, not choices:
    // taken for a question, Return was never pressed on it (December 28, 2026).
    let typed = format!("⏺ Done.\n\n✻ Waiting for 1 background agent to finish\n\n{rule}\n❯ One more thing:\n  1. count the tokens\n  of every session\n  2. a button for the outline\n{rule}\n  Context 38% | 5h: 0%\n  ⏵⏵ auto mode on · 2 background tasks\n\n  ● main\n  ○ claude  Adding a function      22m 39s\n");
    assert_eq!(dialog_on_screen(&typed), None);
    assert_eq!(emaki_core::driver::held_on_screen(&typed), emaki_core::driver::Held::Other);
    assert_eq!(dialog_on_screen(&typed.replace("❯ One more", "! One more")), None);
    // One taller than the box: its mark is above what shows, which the rule over it says (2.1.358).
    let typed = format!("⏺ Done.\n\n─── ↑ 32 more {rule}\n  and more of the line before\n  33. thirty three\n  34. thirty four\n{rule}\n  ⏸ manual mode on\n");
    assert_eq!(dialog_on_screen(&typed), None);
    assert_eq!(emaki_core::driver::prompt_on_screen(&typed), Some(false));
    // A session's name on that rule is no such count.
    assert_eq!(emaki_core::driver::prompt_on_screen(&typed.replace("↑ 32 more", "↑ Two more")), None);
    // One that begins with its pictures, the list's first number on their line.
    let typed = format!("⏺ Done.\n\n{rule}\n❯ [Image #158] [Image #159] 1. Agreed, the swipe goes\n  back\n  2. The files no note uses stay together, for\n  example to be deleted in one go\n  3. Is it the records you mean? I looked\n  and liked them\n{rule}\n  Context 91% | 5h: -- | 7d: 10% (5d9h)\n  ⏵⏵ auto mode on (shift+tab to cycle) · ⧉ 7\n");
    assert_eq!(dialog_on_screen(&typed), None);
    assert_eq!(emaki_core::driver::held_on_screen(&typed), emaki_core::driver::Held::Other);
}

#[test]
fn suggestion_on_screen_is_the_dim_prompt() {
    use emaki_core::driver::suggestion_on_screen;
    let rule = format!("\x1b[38:2::136:136:136m{}\r", "─".repeat(60));
    let foot = "\x1b[39m  Context 33%\r\n  ⏸ manual mode on\r\n";
    // As Kaku hands it over, 2.1.289.
    let screen = |prompt: &str| format!("✻ Churned for 5s\r\n{rule}\n{prompt}\n{rule}\n{foot}");
    assert_eq!(suggestion_on_screen(&screen("\x1b[39m❯\u{a0}\x1b(B\x1b[0;2mbuild the app\r")).as_deref(), Some("build the app"));
    // A path in it is a link, whose sequences run into the rule below.
    let linked = format!("{rule}\n\x1b[39m❯\u{a0}\x1b(B\x1b[0;2mrun \x1b]8;;file://./x\x1b\\./x\r\n\x1b(B\x1b[0m\x1b[38:2::136:136:136m\x1b]8;;\x1b\\{}\r\n{foot}", "─".repeat(60));
    assert_eq!(suggestion_on_screen(&linked).as_deref(), Some("run ./x"));
    // Typed words, an empty prompt, and a plain screen are not one.
    assert_eq!(suggestion_on_screen(&screen("\x1b[39m❯\u{a0}build the app\r")), None);
    assert_eq!(suggestion_on_screen(&screen("\x1b[39m❯\u{a0}\r")), None);
    assert_eq!(suggestion_on_screen("────────────────────────\n❯ build the app\n────────────────────────\n  Context\n"), None);
}

/// Every agent as its list offers it, with its automatic mode.
fn offering(modes: &[&str]) -> emaki_core::options::Options {
    use emaki_core::options::{Choice, Options};
    Options { modes: modes.iter().map(|m| Choice { key: m.to_string(), label: m.to_string(), ..Default::default() }).collect(), ..Default::default() }
}

const CLAUDE_MODES: &[&str] = &["acceptEdits", "auto", "bypassPermissions", "default", "dontAsk", "plan"];
const CODEX_MODES: &[&str] = &["read-only", "workspace", "ask", "danger-full-access", "plan"];
const AGY_MODES: &[&str] = &["default", "accept-edits", "auto", "plan"];

/// With nothing chosen a new session begins in its agent's automatic mode,
/// and the CLI is told that one; Pi has none.
#[test]
fn a_new_session_begins_in_the_agents_automatic_mode() {
    use emaki_core::options::{begins_in, Begins, Options};
    let (_home, _g) = isolated();
    let pi = AgentId::Pi(emaki_core::harness::Harness::PI);
    for (agent, modes, auto) in [(AgentId::ClaudeCode, CLAUDE_MODES, "auto"), (AgentId::Codex, CODEX_MODES, "workspace"), (AgentId::Antigravity, AGY_MODES, "auto")] {
        assert_eq!(begins_in(agent, &offering(modes), "", "", "", true), Begins::chosen(auto), "{agent:?}");
        // One chosen in Settings goes before it, whichever it is.
        for kept in modes {
            assert_eq!(begins_in(agent, &offering(modes), kept, "", "", true), Begins::chosen(kept), "{agent:?}");
        }
        // Never heard of: nothing is told to it, and nothing said.
        assert_eq!(begins_in(agent, &Options::default(), "", "", "", true), Begins::default());
    }
    assert_eq!(begins_in(pi, &Options::default(), "", "", "", true), Begins::default());
    // What the CLIs are begun with for it.
    let told = |agent| emaki_core::cli::argv(agent, "s", false, emaki_core::options::automatic(agent), "", "").join(" ");
    assert!(told(AgentId::ClaudeCode).ends_with("--permission-mode auto"));
    let codex = told(AgentId::Codex);
    assert!(codex.contains("--approve-for-me") || codex.contains("--sandbox workspace-write --ask-for-approval on-request"), "{codex}");
    assert!(!told(AgentId::Antigravity).contains("--dangerously-skip-permissions"));
}

/// Where there is no automatic mode the CLI begins as it does by itself, and
/// the pill says that one.
#[test]
fn with_no_automatic_mode_a_session_begins_as_its_cli_does() {
    use emaki_core::options::{begins_in, Begins, ModelChoice};
    let by_itself = Begins { mode: "default".into(), told: String::new() };
    let old = offering(&["acceptEdits", "bypassPermissions", "default", "plan"]);
    let claude = AgentId::ClaudeCode;
    assert_eq!(begins_in(claude, &old, "", "", "", true), by_itself);
    // Offered, and turned off by its settings or missing there.
    assert_eq!(begins_in(claude, &offering(CLAUDE_MODES), "", "", "", false), by_itself);
    // Kept as the default from before, it is not said either.
    assert_eq!(begins_in(claude, &old, "auto", "", "", true), by_itself);
    // The model has none.
    let mut options = offering(CLAUDE_MODES);
    options.models = vec![ModelChoice { key: "opus".into(), ..Default::default() }, ModelChoice { key: "haiku".into(), no_auto: true, ..Default::default() }];
    assert_eq!(begins_in(claude, &options, "", "", "haiku", true), by_itself);
    assert_eq!(begins_in(claude, &options, "", "", "opus", true), Begins::chosen("auto"));
    // The Antigravity CLI before 1.6.
    assert_eq!(begins_in(AgentId::Antigravity, &offering(&["default", "accept-edits", "plan"]), "auto", "", "", true), by_itself);
    assert!(emaki_core::driver::has_auto("2.1.358") && !emaki_core::driver::has_auto("2.1.90") && !emaki_core::driver::has_auto(""));
}

/// A mode the person named in the agent's own config is a choice too, and
/// stays; one that lets everything through is never a default.
#[test]
fn the_agents_own_config_is_heard_and_never_lets_everything_through() {
    use emaki_core::options::{begins_in, Begins};
    let own = |mode: &str| Begins { mode: mode.into(), told: String::new() };
    for mode in ["plan", "default", "acceptEdits"] {
        assert_eq!(begins_in(AgentId::ClaudeCode, &offering(CLAUDE_MODES), "", mode, "", true), own(mode));
    }
    for mode in ["read-only", "ask", "workspace"] {
        assert_eq!(begins_in(AgentId::Codex, &offering(CODEX_MODES), "", mode, "", true), own(mode));
    }
    // Settings goes before it.
    assert_eq!(begins_in(AgentId::Codex, &offering(CODEX_MODES), "workspace", "read-only", "", true), Begins::chosen("workspace"));
    assert_eq!(begins_in(AgentId::ClaudeCode, &offering(CLAUDE_MODES), "", "bypassPermissions", "", true), Begins::chosen("auto"));
    assert_eq!(begins_in(AgentId::ClaudeCode, &offering(CLAUDE_MODES), "", "bypassPermissions", "", false), Begins::chosen("default"));
    assert_eq!(begins_in(AgentId::Codex, &offering(CODEX_MODES), "", "danger-full-access", "", true), Begins::chosen("workspace"));
}

/// Claude Code's settings files, in the order they win in.
#[test]
fn claude_codes_own_mode_is_read_from_its_settings() {
    use emaki_core::driver::{own_mode, own_mode_from};
    let mode = |m: &str| json!({"permissions": {"defaultMode": m}});
    assert_eq!(own_mode_from(&[]).mode, "");
    assert_eq!(own_mode_from(&[(false, mode("manual"))]).mode, "default");
    assert_eq!(own_mode_from(&[(true, mode("plan")), (false, mode("acceptEdits"))]).mode, "plan");
    // A folder's own may not name one that asks less.
    assert_eq!(own_mode_from(&[(true, mode("bypassPermissions")), (true, mode("auto")), (false, mode("plan"))]).mode, "plan");
    assert!(own_mode_from(&[(false, json!({"permissions": {"disableAutoMode": "disable"}}))]).no_auto);
    assert!(own_mode_from(&[(true, json!({"disableAutoMode": "disable"}))]).no_auto);
    assert!(!own_mode_from(&[(false, mode("auto"))]).no_auto);

    let (home, _g) = isolated();
    let folder = home._dir.path().join("proj");
    fs::create_dir_all(folder.join(".claude")).unwrap();
    fs::create_dir_all(emaki_core::paths::claude_home()).unwrap();
    fs::write(emaki_core::paths::claude_home().join("settings.json"), mode("acceptEdits").to_string()).unwrap();
    fs::write(folder.join(".claude/settings.json"), mode("plan").to_string()).unwrap();
    assert_eq!(own_mode("").mode, "acceptEdits");
    assert_eq!(own_mode(&folder.to_string_lossy()).mode, "plan");
}

/// A mode picked for one session is that session's: not the next one's, not
/// the one's beside it, and not the default's.
#[test]
fn a_mode_picked_is_one_sessions_alone() {
    use emaki_core::options::{begins_in, Begins, Picked};
    let (_home, _g) = isolated();
    let mut picked = Picked::default();
    let begins = |picked: &Picked, agent: AgentId, modes: &[&str], id: &str| match picked.of(agent, id) {
        Some(mode) => Begins::chosen(mode),
        None => begins_in(agent, &offering(modes), &emaki_core::config::Config::load().driver.default_mode, "", "", true),
    };
    for (agent, modes, one, other) in [(AgentId::ClaudeCode, CLAUDE_MODES, "plan", "acceptEdits"), (AgentId::Codex, CODEX_MODES, "danger-full-access", "read-only"), (AgentId::Antigravity, AGY_MODES, "plan", "default")] {
        picked.pick(agent, "a", one);
        picked.pick(agent, "b", other);
        assert_eq!(begins(&picked, agent, modes, "a"), Begins::chosen(one));
        assert_eq!(begins(&picked, agent, modes, "b"), Begins::chosen(other));
        assert_eq!(begins(&picked, agent, modes, "next"), begins(&Picked::default(), agent, modes, "next"));
        // Codex names its own sessions: the pick goes with it.
        picked.moved(agent, "a", "a2");
        assert_eq!((picked.of(agent, "a"), picked.of(agent, "a2")), (None, Some(one)));
        picked.forget("b");
        assert_eq!(picked.of(agent, "b"), None);
    }
    assert_eq!(begins(&picked, AgentId::ClaudeCode, CLAUDE_MODES, "next"), Begins::chosen("auto"));
    assert!(!emaki_core::paths::config_file().exists());
}

/// The default set in Settings is kept, Manual too, which was once kept as
/// nothing; and a config written whole for another setting chooses no mode.
#[test]
fn the_default_mode_of_settings_is_kept() {
    use emaki_core::options::{begins_in, Begins};
    let (_home, _g) = isolated();
    let begins = || begins_in(AgentId::ClaudeCode, &offering(CLAUDE_MODES), &emaki_core::config::Config::load().driver.default_mode, "", "", true);
    emaki_core::config::Config::edit(|c| c.app.send_key = "enter".into()).unwrap();
    assert!(fs::read_to_string(emaki_core::paths::config_file()).unwrap().contains("default_mode"));
    assert_eq!(begins(), Begins::chosen("auto"));
    for mode in ["default", "plan"] {
        emaki_core::config::Config::edit(|c| c.driver.default_mode = mode.into()).unwrap();
        emaki_core::config::Config::edit(|c| c.app.send_key = "cmd-enter".into()).unwrap();
        assert_eq!(begins(), Begins::chosen(mode));
    }
}

#[test]
fn mode_on_screen_reads_the_footer_only() {
    use emaki_core::driver::{mode_on_screen, options_from};
    let help = "  --permission-mode <mode>  Permission mode (choices: \"acceptEdits\", \"auto\", \"bypassPermissions\", \"manual\", \"dontAsk\", \"plan\")\n";
    let modes = options_from(&json!({}), help).modes;
    let seen = |text: &str| mode_on_screen(text, &modes);
    // The foot of a terminal session as Kaku hands it over, 2.1.288.
    let foot = |last: &str| format!("⏺ I left plan mode on for you.\n\n\n\n\n\n────\n❯ \n────\n  Context 0% | 5h: 14% (38m) | 7d: 49% (2d3h)\n  {last}\n\n");
    assert_eq!(seen(&foot("⏸ manual mode on · ← 1 agent")).as_deref(), Some("default"));
    assert_eq!(seen(&foot("⏵⏵ accept edits on (shift+tab to cycle)")).as_deref(), Some("acceptEdits"));
    assert_eq!(seen(&foot("⏸ plan mode on (shift+tab to cycle)")).as_deref(), Some("plan"));
    assert_eq!(seen(&foot("⏵⏵ auto mode on (shift+tab to cycle)")).as_deref(), Some("auto"));
    assert_eq!(seen(&foot("⏵⏵ bypass permissions on (shift+tab to cycle)")).as_deref(), Some("bypassPermissions"));
    assert_eq!(seen(&foot("⏵⏵ don't ask on (shift+tab to cycle)")).as_deref(), Some("dontAsk"));
    // A dialog over the prompt: no footer, and the reply's words are not one.
    assert_eq!(seen(&foot("Esc to cancel")), None);
    assert_eq!(seen(""), None);
    // With no list of modes there is nothing to look for.
    assert_eq!(mode_on_screen(&foot("⏸ plan mode on"), &[]), None);
}

/// `/model` and `/effort` answer with a sentence; the conversation keeps
/// what was set, in place of the command's chip. Rows as 2.1.289 writes
/// them for a pick made in the terminal's own picker.
#[test]
fn a_setting_command_says_only_what_it_set() {
    use emaki_core::model::NoticeVariant;
    let said = |name: &str, out: &str| {
        vec![
            row(json!({"type": "user", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1", "message": {"role": "user",
                "content": format!("<command-name>/{name}</command-name>\n            <command-message>{name}</command-message>\n            <command-args></command-args>")}})),
            row(json!({"type": "user", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1", "message": {"role": "user",
                "content": format!("<local-command-stdout>{out}</local-command-stdout>")}})),
        ]
    };
    let mut rows = vec![
        user("go", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:02Z"),
    ];
    rows.extend(said("effort", "Set effort level to xhigh (saved as your default for new sessions): Comprehensive implementation with extensive testing and documentation"));
    rows.extend(said("model", "Set model to `Fable 5.1` and saved as your default for new sessions"));
    rows.extend(said("model", "Kept model as `Fable 5.1`"));
    rows.extend(said("model", "Set model to `Opus 5 (1M context) (default)` for this session only"));
    rows.extend(said("status", "Version 2.1.289"));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let notices: Vec<(NoticeVariant, &str)> = s.rounds[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Notice { text, variant, .. } => Some((*variant, text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        notices,
        [
            (NoticeVariant::Effort, "Extra high"),
            // The picker closed with nothing changed leaves nothing, and of
            // two models set one after the other the last is kept.
            (NoticeVariant::Model, "Opus 5 (1M context) (default)"),
            // Any other command keeps its chip and its words.
            (NoticeVariant::Command, "/status"),
            (NoticeVariant::Info, "Version 2.1.289"),
        ]
    );
    assert_eq!(s.effort, "xhigh");
    assert_eq!(NoticeVariant::Effort.said("Extra high"), "Effort Extra high");

    // Toggled again and again, a setting keeps its last word only; one
    // of another kind in between keeps both sides of it.
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:02Z")];
    for (name, out) in [
        ("effort", "Set effort level to high (this session only): words"),
        ("effort", "Set effort level to medium (this session only): words"),
        ("effort", "Set effort level to high (this session only): words"),
        ("model", "Set model to `Fable 5.1`"),
        ("model", "Kept model as `Fable 5.1`"),
        ("model", "Set model to `Opus 5.5`"),
        ("effort", "Set effort level to low (this session only): words"),
    ] {
        rows.extend(said(name, out));
    }
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let notices: Vec<String> = s.rounds[0].items.iter().filter_map(|i| if let Item::Notice { text, variant, .. } = i { Some(variant.said(text)) } else { None }).collect();
    assert_eq!(notices, ["Effort High", "Model Opus 5.5", "Effort Low"]);
    // The ones folded away are set aside in order, for the window.
    let aside: Vec<String> = s.rounds[0].superseded.iter().filter_map(|i| if let Item::Notice { text, variant, .. } = i { Some(variant.said(text)) } else { None }).collect();
    assert_eq!(aside, ["Effort High", "Effort Medium", "Model Fable 5.1"]);
    assert_eq!(NoticeVariant::Info.said("Version 2.1.289"), "Version 2.1.289");
}

/// Claude Code writes nothing when the mode changes; the next prompt row
/// names the new mode, and a `permission-mode` row restates it whenever
/// rows are written. The change is said once, where the file first has it.
#[test]
fn a_change_of_mode_is_said_where_the_transcript_first_has_it() {
    use emaki_core::model::NoticeVariant;
    let prompt = |text: &str, mode: &str, ts: &str| {
        let mut u = user(text, ts);
        u["permissionMode"] = json!(mode);
        u
    };
    let restated = |mode: &str| row(json!({"type": "permission-mode", "permissionMode": mode, "sessionId": "s1"}));
    let rows = vec![
        restated("auto"),
        prompt("one", "auto", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:02Z"),
        restated("auto"),
        prompt("two", "plan", "2026-01-01T10:05:00Z"),
        assistant(vec![json!({"type": "text", "text": "A plan."})], "end_turn", "2026-01-01T10:05:02Z"),
        restated("plan"),
        restated("acceptEdits"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let modes = |ix: usize| -> Vec<&str> {
        s.rounds[ix]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Notice { text, variant: NoticeVariant::Mode, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    };
    // Where the session began is not a change; "plan" came with the
    // second prompt, so it is said at the foot of the first round.
    assert_eq!(modes(0), ["Plan"]);
    assert_eq!(modes(1), ["Accept edits"]);
    // Stepped through several before the next row: the last one.
    let mut more = rows.clone();
    more.extend([restated("plan"), restated("default")]);
    let stepped = build(BuildInput { rows: &more, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let last: Vec<String> = stepped.rounds[1].items.iter().filter_map(|i| if let Item::Notice { text, variant: NoticeVariant::Mode, .. } = i { Some(text.clone()) } else { None }).collect();
    assert_eq!(last, ["Manual"]);
    assert_eq!(s.mode, "acceptEdits");
    assert_eq!(s.rounds.len(), 2);
}

#[test]
fn find_index_locates_prompts_items_and_subagents() {
    use emaki_core::find::FindIndex;
    let rows = vec![
        user("Please refactor the Widget", "2026-01-01T00:00:00Z"),
        assistant(vec![json!({"type": "thinking", "thinking": "the widget needs a Gadget"})], "tool_use", "2026-01-01T00:00:01Z"),
        assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "grep -r Sprocket src"}})], "tool_use", "2026-01-01T00:00:02Z"),
        tool_result("t1", "src/a.rs: Sprocket::new()", "2026-01-01T00:00:03Z"),
        assistant(vec![json!({"type": "text", "text": "Done with the widget."})], "end_turn", "2026-01-01T00:00:04Z"),
        user("thanks", "2026-01-01T00:00:05Z"),
        assistant(vec![json!({"type": "text", "text": "Any time."})], "end_turn", "2026-01-01T00:00:06Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let idx = FindIndex::build(&s);
    // Case-insensitive, prompt and items alike, in reading order.
    let hits = idx.find("WIDGET");
    assert_eq!(hits.len(), 3);
    assert_eq!((hits[0].round, hits[0].item), (0, None));
    assert!(hits[1..].iter().all(|h| h.round == 0 && h.item.is_some()));
    // A tool call is found by its command and by what came back.
    let sprocket = idx.find("sprocket");
    assert!(!sprocket.is_empty() && sprocket.iter().all(|h| h.item == Some(1)));
    let back = idx.find("src/a.rs");
    assert!(!back.is_empty() && back.iter().all(|h| h.item == Some(1)));
    // The second round.
    assert_eq!(idx.find("any time").iter().map(|h| (h.round, h.item)).collect::<Vec<_>>(), [(1, Some(0))]);
    assert!(idx.find("   ").is_empty());
    assert!(idx.find("nothing here").is_empty());
}

#[test]
fn builder_records_context_and_effort() {
    let mut rows = vec![
        user("go", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:02Z"),
    ];
    rows.push(json!({"type": "user", "uuid": "u-cmd", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1",
        "message": {"role": "user", "content": "<command-name>/effort</command-name><command-args>max</command-args>"}}));
    rows.push(json!({"type": "system", "subtype": "local_command", "uuid": "s-cmd", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1",
        "content": "<local-command-stdout>Set effort level to max</local-command-stdout>", "commandRun": {"command": "effort", "args": "max"}}));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    // input 10 + cache read 1000 (the test assistant rows carry no cache creation).
    assert_eq!(s.context_tokens, 1010);
    assert_eq!(s.effort, "max");
}

/// "No response requested." is Claude Code's own row after a background task's notice, which its screen leaves out.
#[test]
fn a_turn_that_wanted_no_answer_says_nothing() {
    let mut own = assistant(vec![json!({"type": "text", "text": "No response requested."})], "end_turn", "2026-01-01T10:00:03Z");
    own["message"]["model"] = json!("<synthetic>");
    let rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "Done."})], "end_turn", "2026-01-01T10:00:02Z"), own];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert!(matches!(s.rounds[0].items.as_slice(), [Item::Text { md, .. }] if md == "Done."));
}

/// A message sent mid-turn shows the moment it is queued, and moves to
/// where it was taken up once the row that records it is written.
#[test]
fn a_queued_message_shows_before_it_is_absorbed() {
    let envelope = "<cross-session-message from-name=\"emaki\">\nand also this\n</cross-session-message>";
    let mut rows = vec![
        row(json!({"type": "queue-operation", "operation": "enqueue", "content": "first", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1"})),
        row(json!({"type": "queue-operation", "operation": "dequeue", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1"})),
        user("first", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "sleep 60"}})], "tool_use", "2026-01-01T10:00:01Z"),
        row(json!({"type": "queue-operation", "operation": "enqueue", "content": "<task-notification>\n<task-id>x</task-id>", "timestamp": "2026-01-01T10:00:02Z", "sessionId": "s1"})),
        row(json!({"type": "queue-operation", "operation": "enqueue", "content": envelope, "timestamp": "2026-01-01T10:00:05Z", "sessionId": "s1"})),
        row(json!({"type": "queue-operation", "operation": "enqueue", "content": "typed in the terminal", "timestamp": "2026-01-01T10:00:09Z", "sessionId": "s1"})),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let seen: Vec<(&str, bool)> = s.rounds.iter().map(|r| (r.prompt.as_str(), r.queued)).collect();
    assert_eq!(seen, vec![("first", false), ("and also this", true), ("typed in the terminal", true)]);
    assert_eq!(s.rounds[1].source, emaki_core::model::Source::Web, "the window's own message is the person's");
    assert_eq!(s.rounds[0].tool_count(), 1, "the running turn keeps its calls");

    // Taken into the turn: the queue empties and the attachment row is the round.
    rows.push(row(json!({"type": "queue-operation", "operation": "remove", "reason": "absorbed_mid_turn", "content": envelope, "timestamp": "2026-01-01T10:00:30Z", "sessionId": "s1"})));
    rows.push(row(json!({"type": "queue-operation", "operation": "remove", "reason": "absorbed_mid_turn", "content": "typed in the terminal", "timestamp": "2026-01-01T10:00:30Z", "sessionId": "s1"})));
    rows.push(row(json!({"type": "attachment", "uuid": "a1", "timestamp": "2026-01-01T10:00:05Z", "sessionId": "s1", "attachment": {"type": "queued_command", "commandMode": "prompt", "prompt": envelope, "origin": {"kind": "peer", "name": "emaki", "body": "and also this"}}})));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let seen: Vec<(&str, bool)> = s.rounds.iter().map(|r| (r.prompt.as_str(), r.queued)).collect();
    assert_eq!(seen, vec![("first", false), ("and also this", false)]);
}

/// Escape during `/compact` leaves the prompt and nothing after it; the
/// registry's idle, when it is newer than those rows, is what says stopped.
#[test]
fn the_registrys_idle_settles_a_turn_the_transcript_left_working() {
    use emaki_core::build::{turn_state, Phase};
    let rows = vec![user("hello", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z"), user("/compact", "2026-01-01T10:05:00Z")];
    let at = |ts: &str| emaki_core::build::parse_ts(ts).unwrap().timestamp() as f64;
    let mut st = turn_state(&rows, "/tmp/proj");
    assert_eq!(st.phase, Phase::Working);
    // Idle since the turn before: the registry has not caught up yet.
    assert!(!st.settle_idle(at("2026-01-01T10:00:03Z")));
    assert_eq!(st.phase, Phase::Working);
    assert!(st.settle_idle(at("2026-01-01T10:05:20Z")));
    assert_eq!((st.phase, st.activity_kind.as_str()), (Phase::YourTurn, "stop"));
    // A turn that ended on its own is left as it reads.
    let mut done = turn_state(&rows[..2], "/tmp/proj");
    assert!(!done.settle_idle(at("2026-01-01T10:09:00Z")));
    assert_eq!(done.phase, Phase::YourTurn);
    assert_ne!(done.activity_kind, "stop");
}

/// `/compact` writes nothing until it is over (2.1.322), so the rows
/// read as the turn before; the registry's busy, newer than them, is
/// what says a turn runs.
#[test]
fn the_registrys_busy_starts_a_turn_the_transcript_does_not_show() {
    use emaki_core::build::{turn_state, Phase};
    let rows = vec![user("hello", "2026-01-01T10:00:00Z"), assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z")];
    let at = |ts: &str| emaki_core::build::parse_ts(ts).unwrap().timestamp() as f64;
    let mut st = turn_state(&rows, "/tmp/proj");
    assert_eq!(st.phase, Phase::YourTurn);
    // Busy since the turn the rows show: the registry has not caught up with its end.
    assert!(!st.settle_busy(at("2026-01-01T10:00:00Z")));
    assert_eq!(st.phase, Phase::YourTurn);
    assert!(st.settle_busy(at("2026-01-01T10:05:00Z")));
    assert_eq!((st.phase, st.activity_kind.as_str()), (Phase::Working, "busy"));
    assert_eq!(emaki_core::build::parse_ts(&st.turn_started).map(|d| d.timestamp() as f64), Some(at("2026-01-01T10:05:00Z")), "the clock counts from the registry's busy");
    // A turn the rows already show as running is left as it reads.
    let mut running = turn_state(&[rows[0].clone()], "/tmp/proj");
    let before = running.clone();
    assert!(!running.settle_busy(at("2026-01-01T10:05:00Z")));
    assert_eq!(running, before);
}

/// Escape before the agent did anything withdraws the prompt; after it
/// did, the round stays and only the marker goes.
#[test]
fn a_prompt_stopped_untouched_is_withdrawn() {
    use emaki_core::build::turn_state;
    let mut rows = vec![
        user("hello", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z"),
        user("do the thing", "2026-01-01T10:01:00Z"),
        user("[Request interrupted by user]", "2026-01-01T10:01:03Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["hello"]);
    assert_eq!(s.withdrawn.as_ref().map(|r| r.prompt.as_str()), Some("do the thing"));
    assert_eq!(turn_state(&rows, "/tmp/proj").activity_kind, "stop");

    // The next prompt is a round as usual, and nothing is withdrawn any more.
    rows.push(user("do the other thing", "2026-01-01T10:02:00Z"));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.len(), 2);
    assert!(s.withdrawn.is_none());

    // Stopped after the agent had started: the round stays, and ends on
    // the stop in the marker's own words.
    let rows = vec![
        user("do the thing", "2026-01-01T10:01:00Z"),
        assistant(vec![json!({"type": "text", "text": "starting"})], "", "2026-01-01T10:01:02Z"),
        user("[Request interrupted by user]", "2026-01-01T10:01:03Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["do the thing"]);
    assert!(s.withdrawn.is_none());
    assert!(matches!(s.rounds[0].items.last(), Some(Item::Notice { text, variant: emaki_core::model::NoticeVariant::Interrupted, .. }) if text == "Request interrupted by user"));
}

/// Escape pressed at once leaves no marker: the prompt's row has nothing
/// under it and the next prompt is written beside it (2.1.293).
#[test]
fn a_prompt_taken_back_at_once_is_no_round() {
    let chained = |mut row: Value, uuid: &str, parent: &str| {
        row["uuid"] = json!(uuid);
        row["parentUuid"] = json!(parent);
        row
    };
    let rows = vec![
        chained(user("hello", "2026-01-01T10:00:00Z"), "u1", ""),
        chained(assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z"), "a1", "u1"),
        chained(user("try again", "2026-01-01T10:01:00Z"), "u2", "a1"),
        chained(user("try again, and also this", "2026-01-01T10:01:30Z"), "u3", "a1"),
        chained(assistant(vec![json!({"type": "text", "text": "on it"})], "end_turn", "2026-01-01T10:01:32Z"), "a2", "u3"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["hello", "try again, and also this"]);
    // Until the next prompt is written there is nothing to tell it by:
    // it is still the last round, for the window to hand back.
    let s = build(BuildInput { rows: &rows[..3], transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.len(), 2);
    // A prompt written beside one the agent answered is a rewind to it:
    // the conversation is the new prompt's, as the terminal shows it
    // (`a_rewound_branch_is_left_out`).
    let mut rows = rows;
    rows.push(chained(user("another way", "2026-01-01T10:03:00Z"), "u4", "a1"));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["hello", "another way"]);
    // A prompt sent with a picture has rows of its own under it, which
    // are not the agent's: it is taken back all the same, and its
    // picture is not left on the round before.
    let mut meta = chained(user("[Image: source: /x/shot.png]", "2026-01-01T10:04:00Z"), "m5", "u5");
    meta["isMeta"] = json!(true);
    rows.push(chained(user("[Image #1] look", "2026-01-01T10:04:00Z"), "u5", "a2"));
    rows.push(meta);
    rows.push(chained(json!({"type": "attachment", "timestamp": "2026-01-01T10:04:00Z", "attachment": {"type": "date"}}), "t5", "m5"));
    rows.push(chained(user("look here", "2026-01-01T10:04:20Z"), "u6", "a2"));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    // "another way" had no answer, and the conversation went on from the
    // reply before it: it was taken back too.
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["hello", "try again, and also this", "look here"]);
    assert!(s.rounds.iter().all(|r| r.attachments.is_empty()));

    // A local command run next writes an `isMeta` row first, beside the
    // prompt taken back, and the next prompt under that; a compaction
    // after a prompt taken back starts a chain of its own (2.1.337). Each
    // goes on without the prompt.
    let mut caveat = chained(user("<local-command-caveat>…</local-command-caveat>", "2026-01-01T10:06:00Z"), "m7", "a2");
    caveat["isMeta"] = json!(true);
    let rows = vec![
        chained(user("hello", "2026-01-01T10:00:00Z"), "u1", ""),
        chained(assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z"), "a2", "u1"),
        chained(user("a test", "2026-01-01T10:05:00Z"), "u7", "a2"),
        caveat,
        chained(user("then this", "2026-01-01T10:06:03Z"), "u8", "m7"),
        chained(json!({"type": "system", "subtype": "compact_boundary", "content": "Conversation compacted", "logicalParentUuid": "m7", "timestamp": "2026-01-01T10:08:00Z"}), "b9", ""),
        chained(user("after the summary", "2026-01-01T10:09:00Z"), "u9", "b9"),
        chained(assistant(vec![json!({"type": "text", "text": "sure"})], "end_turn", "2026-01-01T10:09:02Z"), "a9", "u9"),
    ];
    let prompts = |rows: &[Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false }).rounds.iter().map(|r| r.prompt.clone()).filter(|p| !p.is_empty()).collect::<Vec<_>>();
    let all = prompts(&rows);
    assert!(!all.iter().any(|p| p == "a test" || p == "then this"), "{all:?}");
    assert!(all.iter().any(|p| p == "after the summary"), "{all:?}");
    // With nothing written after it, the last prompt is still a round.
    assert_eq!(prompts(&rows[..3]).last().map(String::as_str), Some("a test"));

    // From 2.1.341 the prompt typed again hangs under the last attachment
    // of the one taken back, the first of a session here; one drained
    // from the queue hangs the same way and is the agent going on.
    let typed = |text: &str, uuid: &str, parent: &str, source: &str| {
        let mut row = chained(user(text, "2026-01-01T10:00:00Z"), uuid, parent);
        row["promptSource"] = json!(source);
        row
    };
    let attached = |uuid: &str, parent: &str| chained(json!({"type": "attachment", "timestamp": "2026-01-01T10:00:00Z", "attachment": {"type": "prompt_snapshot"}}), uuid, parent);
    let rows = vec![
        typed("smoother animation", "u1", "", "typed"),
        attached("t1", "u1"),
        attached("t2", "t1"),
        typed("smoother effect", "u2", "t2", "typed"),
        attached("t3", "u2"),
        chained(assistant(vec![json!({"type": "text", "text": "on it"})], "end_turn", "2026-01-01T10:00:05Z"), "a2", "t3"),
    ];
    assert_eq!(prompts(&rows), ["smoother effect"]);
    let rows = vec![
        typed("first", "u1", "", "typed"),
        attached("t1", "u1"),
        typed("second", "u2", "t1", "queued"),
        chained(assistant(vec![json!({"type": "text", "text": "both"})], "end_turn", "2026-01-01T10:00:05Z"), "a2", "u2"),
    ];
    assert_eq!(prompts(&rows), ["first", "second"]);
}

/// A rewind keeps every row: the next prompt is written beside the one
/// rewound to, and "Summarize from here" writes its boundary there. The
/// branch left goes, answers too, as the terminal leaves it (2.1.341).
#[test]
fn a_rewound_branch_is_left_out() {
    let chained = |mut row: Value, uuid: &str, parent: &str| {
        row["uuid"] = json!(uuid);
        row["parentUuid"] = if parent.is_empty() { Value::Null } else { json!(parent) };
        row
    };
    let typed = |text: &str, uuid: &str, parent: &str| {
        let mut row = chained(user(text, "2026-12-10T04:27:00Z"), uuid, parent);
        row["promptSource"] = json!("typed");
        row
    };
    let said = |text: &str, uuid: &str, parent: &str| chained(assistant(vec![json!({"type": "text", "text": text})], "end_turn", "2026-12-10T04:27:01Z"), uuid, parent);
    let ended = |uuid: &str, parent: &str| chained(json!({"type": "system", "subtype": "turn_duration", "durationMs": 1000, "timestamp": "2026-12-10T04:27:02Z"}), uuid, parent);
    let prompts = |rows: &[Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false }).rounds.iter().map(|r| r.prompt.clone()).filter(|p| !p.is_empty()).collect::<Vec<_>>();
    let mut rows = vec![
        typed("ONE", "u1", ""),
        said("one", "a1", "u1"),
        ended("s1", "a1"),
        typed("TWO", "u2", "s1"),
        said("two", "a2", "u2"),
        ended("s2", "a2"),
        typed("THREE", "u3", "s2"),
        said("three", "a3", "u3"),
        ended("s3", "a3"),
    ];
    // Until something is sent after the rewind, nothing says it.
    assert_eq!(prompts(&rows), ["ONE", "TWO", "THREE"]);
    // Rewound to TWO, and FOUR sent: written beside TWO.
    rows.extend([typed("FOUR", "u4", "s1"), said("four", "a4", "u4"), ended("s4", "a4")]);
    assert_eq!(prompts(&rows), ["ONE", "FOUR"]);
    // Rewound to the very first message: beside it, with no parent.
    let mut first = rows.clone();
    first.extend([typed("ZERO", "u0", ""), said("zero", "a0", "u0")]);
    assert_eq!(prompts(&first), ["ZERO"]);
    // FIVE, then "Summarize from here" on FOUR: the boundary hangs where
    // FOUR did, and FOUR and FIVE go into the summary.
    rows.extend([typed("FIVE", "u5", "s4"), said("five", "a5", "u5"), ended("s5", "a5")]);
    let boundary = |uuid: &str, logical: &str, tail: &str| {
        chained(json!({"type": "system", "subtype": "compact_boundary", "content": "Conversation compacted", "logicalParentUuid": logical, "timestamp": "2026-12-10T04:30:00Z", "compactMetadata": {"trigger": "manual", "postTokens": 100, "preservedSegment": {"headUuid": "u1", "anchorUuid": uuid, "tailUuid": tail}}}), uuid, "")
    };
    let summary = |uuid: &str, parent: &str| {
        let mut row = chained(user("This session is being continued from a previous conversation.", "2026-12-10T04:30:01Z"), uuid, parent);
        row["isCompactSummary"] = json!(true);
        row
    };
    rows.extend([boundary("b1", "s1", "s1"), summary("m1", "b1")]);
    assert_eq!(prompts(&rows), ["ONE"]);
    // SIX and SEVEN, then "Summarize up to here" on SIX: its boundary's
    // logical parent is in no row, and it goes on from the end of what it
    // kept, so nothing is left out.
    rows.extend([typed("SIX", "u6", "m1"), said("six", "a6", "u6"), ended("s6", "a6"), typed("SEVEN", "u7", "s6"), said("seven", "a7", "u7"), ended("s7", "a7")]);
    rows.extend([boundary("b2", "gone", "s7"), summary("m2", "b2")]);
    assert_eq!(prompts(&rows), ["ONE", "SIX", "SEVEN"]);
}

/// What is typed in Claude Code's prompt, read back off its screen with
/// its line breaks: a row ends in a break where the next row's first word
/// would have fit on it, and was wrapped where it would not, or cut where
/// one word is longer than a row (rows as 2.1.341 drew them in a box of
/// 96). The marks of pastes are read with their numbers.
#[test]
fn the_prompt_is_read_back_as_it_was_typed() {
    use emaki_core::driver::prompt_text;
    let rule = "─".repeat(96);
    let screen = [
        "⏺ The last reply.",
        &rule,
        "❯ First line that is long enough to wrap around the edge of the input box when the terminal is",
        "  only as wide as this one, so we can see where it breaks words.",
        "  A second line.",
        "",
        "  After a blank line, a word: supercalifragilisticexpialidocioussupercalifragilisticexpialidoc",
        "  ioussupercalifragilisticexpialidocious end.",
        &rule,
        "  ⏵⏵ auto mode on",
    ]
    .join("\n");
    let want = "First line that is long enough to wrap around the edge of the input box when the terminal is only as wide as this one, so we can see where it breaks words.\nA second line.\n\nAfter a blank line, a word: supercalifragilisticexpialidocioussupercalifragilisticexpialidocioussupercalifragilisticexpialidocious end.";
    assert_eq!(prompt_text(&screen), Some((want.to_string(), false)));
    let shell = [rule.as_str(), "! ls -la", rule.as_str()].join("\n");
    assert_eq!(prompt_text(&shell), Some(("ls -la".to_string(), true)));
    assert_eq!(emaki_core::pty::paste_marks("[Image #3] look [Pasted text #4 +15 lines] and [Image #12]"), vec![("Image #3".to_string(), 3), ("Pasted text #4".to_string(), 4), ("Image #12".to_string(), 12)]);
}

/// A message Claude Code puts back in its input (2.1.357): as it was, or
/// a long one as the mark of a paste, with its pictures under other
/// numbers.
#[test]
fn a_message_put_back_is_known_folded() {
    use emaki_core::driver::put_back;
    let long = (1..=7).map(|i| format!("paragraph {i}")).collect::<Vec<_>>().join("\n\n");
    assert!(put_back("Reply with just  ONE", "Reply with just ONE"));
    assert!(put_back("[Image #5] What color?", "What color?"));
    assert!(put_back("[Pasted text #2 +12 lines]", &long));
    assert!(put_back("[Image #5] [Pasted text #4 +12 lines]", &long));
    assert!(put_back("[Pasted text #4 +14 lines]", &long));
    assert!(put_back("[Pasted text #4]", "one very long line"));
    assert!(put_back("Look: [Pasted text #4 +12 lines] thanks", &format!("Look: {long} thanks")));
    assert!(put_back("Read this Attached file: /tmp/a.csv", "Read this"));
    assert!(!put_back("", &long));
    assert!(!put_back("", ""));
    assert!(!put_back("something else", "Reply with just ONE"));
    assert!(!put_back("[Pasted text #2 +40 lines]", &long));
    assert!(!put_back("[Pasted text #2]", &long));
    assert!(!put_back("Other words [Pasted text #4 +12 lines]", &long));
    assert!(!put_back("[Image #5]", &long));
}

/// The rewind's two screens, as Claude Code draws them (2.1.341): the
/// list, the pointer on a message or on "(current)", and the question
/// about the message chosen, whose choices are a dialog the window draws.
#[test]
fn the_rewind_is_read_off_the_screen() {
    use emaki_core::driver::{dialog_on_screen, rewind_names, rewind_on_screen, RewindScreen};
    let bar = "▔".repeat(60);
    let list = |at: Option<usize>| {
        let mut lines = vec!["❯ Reply with just the word THREE".to_string(), "⏺ THREE".into(), bar.clone(), "  Rewind".into(), "  Restore the code and/or conversation to the point before…".into()];
        for (i, m) in ["Reply with just the word ONE", "Reply with just the word TWO", "A long message that the list cuts…"].iter().enumerate() {
            lines.push(format!("  {}{m}", if at == Some(i) { "❯ " } else { "  " }));
            lines.push("    No code changes".into());
        }
        lines.push(format!("  {}(current)", if at.is_none() { "❯ " } else { "  " }));
        lines.push("  ↑/↓ to navigate · enter to continue · esc to cancel".into());
        lines.join("\n")
    };
    let entries: Vec<String> = ["Reply with just the word ONE", "Reply with just the word TWO", "A long message that the list cuts…"].iter().map(|s| s.to_string()).collect();
    assert_eq!(rewind_on_screen(&list(None)), Some(RewindScreen::List { entries: entries.clone(), at: None }));
    assert_eq!(rewind_on_screen(&list(Some(1))), Some(RewindScreen::List { entries: entries.clone(), at: Some(1) }));
    // Scrolled so the first line shown is a message's line about the code.
    let scrolled: String = list(Some(2)).lines().filter(|l| !l.contains("word ONE")).collect::<Vec<_>>().join("\n");
    assert_eq!(rewind_on_screen(&scrolled), Some(RewindScreen::List { entries: entries[1..].to_vec(), at: Some(1) }));
    assert!(rewind_names(&entries[2], "A long message that the list cuts short, with more after it"));
    assert!(!rewind_names(&entries[1], "Reply with just the word TWO, please"));

    // A picture's mark is Claude Code's, and a file is named at the end
    // (2.1.357); the transcript's prompt has neither.
    assert!(rewind_names("[Image #1] What color? One word.", "What color? One word."));
    assert!(rewind_names("[Image #2]  A long message that the list…", "A long message that the list cuts short"));
    assert!(rewind_names("Read this Attached file: /tmp/a.csv", "Read this"));
    assert!(rewind_names("Read this Attached fi…", "Read this"));
    assert!(!rewind_names("Read this again", "Read this"));
    assert!(!rewind_names("Read this again and…", "Read this"));
    assert!(!rewind_names("[Image #1]", ""));

    let confirm = [
        "❯ Reply with just the word THREE",
        &bar,
        "  Rewind",
        "  Restore to the point before you sent this message:",
        "  │ Reply with just the word TWO",
        "  │ (20s ago)",
        "  The conversation goes back to before this message.",
        "  The code will be unchanged.",
        "  ❯ 1. Restore conversation",
        "    2. Summarize from here",
        "    3. Summarize up to here",
        "    4. Never mind",
        "  enter to confirm · esc to go back",
    ]
    .join("\n");
    assert_eq!(rewind_on_screen(&confirm), Some(RewindScreen::Confirm { message: "Reply with just the word TWO".into() }));
    let d = dialog_on_screen(&confirm).expect("the question is a dialog");
    assert_eq!(d.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Restore conversation", "Summarize from here", "Summarize up to here", "Never mind"]);
    assert!(d.body.iter().any(|l| l == "Reply with just the word TWO"));
    assert!(rewind_on_screen("❯ \n  Context 5%").is_none());
}

/// A command run in Codex's shell is written twice, in either order, and
/// is one round of the person's (0.177).
#[test]
fn a_command_run_in_codexs_shell_is_a_round() {
    let row = |kind: &str, payload: Value| json!({"timestamp": "2026-12-13T06:01:35.000Z", "type": kind, "payload": payload});
    let event = |kind: &str| row("event_msg", json!({"type": kind, "reason": "interrupted"}));
    let item = |cmd: &str, out: &str, code: i64| row("event_msg", json!({"type": "item_completed", "item": {"type": "CommandExecution", "id": "i1", "command": ["/bin/zsh", "-lc", cmd], "source": "user_shell", "status": if code == 0 { "completed" } else { "failed" }, "aggregated_output": out, "exit_code": code}}));
    let told = |cmd: &str, out: &str, code: i64| row("response_item", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": format!("<user_shell_command>\n<command>\n{cmd}\n</command>\n<result>\nExit code: {code}\nDuration: 0.1 seconds\nOutput:\n{out}\n</result>\n</user_shell_command>")}]}));
    let rows = vec![
        row("session_meta", json!({"id": "s1", "cwd": "/tmp"})),
        event("task_started"), item("ls", "a\nb\n", 0), told("ls", "a\nb\n", 0), event("task_complete"),
        event("task_started"), told("sleep 9", "command aborted by user", -1), item("sleep 9", "command aborted by user", -1), event("turn_aborted"),
        event("task_started"), told("pwd", "/tmp", 0), event("task_complete"),
        event("task_started"), row("response_item", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]})), item("date", "now", 0), told("date", "now", 0),
    ];
    let s = build_codex(&rows, "");
    let said: Vec<_> = s.rounds.iter().map(|r| (r.prompt.as_str(), r.source, r.tool_calls().map(|c| (c.stdout.trim_end(), c.status)).collect::<Vec<_>>(), r.items.len())).collect();
    assert_eq!(said, [
        ("ls", Source::Shell, vec![("a\nb", CallStatus::Ok)], 1),
        ("sleep 9", Source::Shell, vec![("command aborted by user", CallStatus::Interrupted)], 1),
        ("pwd", Source::Shell, vec![("/tmp", CallStatus::Ok)], 1),
        ("hi", Source::User, vec![("now", CallStatus::Ok)], 1),
    ], "one run in a turn is a call of it");
    assert!(s.rounds[0].tool_calls().all(|c| c.id.starts_with("shell-")));
}

/// Codex says a stop twice, as an event and inside the next user row;
/// the round ends on it once, and reads as stopped, not working.
#[test]
fn a_codex_turn_stopped_says_so() {
    use emaki_core::model::NoticeVariant;
    let user = |text: &str, ts: &str| json!({"timestamp": ts, "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}});
    let mut rows = vec![
        user("list files", "2026-03-02T02:38:02Z"),
        json!({"timestamp": "2026-03-02T02:38:04Z", "type": "event_msg", "payload": {"type": "turn_aborted", "reason": "interrupted"}}),
    ];
    let s = build_codex(&rows, "");
    assert!(matches!(s.rounds[0].items.last(), Some(Item::Notice { text, variant: NoticeVariant::Interrupted, .. }) if text == "Interrupted"));
    assert_eq!(emaki_core::adapters::turn_state_from_session(&s).activity_kind, "stop");

    rows.push(user("<turn_aborted>\nThe user interrupted the previous turn on purpose. Any running unified exec processes may still be running in the background.\n</turn_aborted>", "2026-03-02T02:38:05Z"));
    rows.push(user("try again", "2026-03-02T02:38:09Z"));
    let s = build_codex(&rows, "");
    assert_eq!(s.rounds.len(), 2);
    assert_eq!(s.rounds[0].items.len(), 1);

    // The user row alone, as an older Codex wrote it.
    rows.remove(1);
    let s = build_codex(&rows, "");
    assert!(matches!(s.rounds[0].items.last(), Some(Item::Notice { text, variant: NoticeVariant::Interrupted, .. }) if text == "The user interrupted the previous turn on purpose."));
}

/// Rows of a Codex rollout as 0.162 writes them, for the tests below.
mod cx {
    use serde_json::{json, Value};

    pub fn ev(ts: &str, payload: Value) -> Value {
        json!({"timestamp": format!("2026-10-10T09:00:{ts}Z"), "type": "event_msg", "payload": payload})
    }
    pub fn item(ts: &str, item: Value) -> Value {
        ev(ts, json!({"type": "item_completed", "turn_id": "t", "item": item}))
    }
    pub fn resp(ts: &str, payload: Value) -> Value {
        json!({"timestamp": format!("2026-10-10T09:00:{ts}Z"), "type": "response_item", "payload": payload})
    }
    pub fn started(ts: &str) -> Value {
        ev(ts, json!({"type": "task_started", "turn_id": "t"}))
    }
    pub fn complete(ts: &str) -> Value {
        ev(ts, json!({"type": "task_complete", "turn_id": "t", "last_agent_message": null}))
    }
    /// A prompt, said twice as Codex says it: the row the model is sent,
    /// then the item.
    pub fn prompt(ts: &str, text: &str) -> [Value; 2] {
        [
            resp(ts, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]})),
            item(ts, json!({"type": "UserMessage", "id": format!("u-{ts}"), "content": [{"type": "text", "text": text, "text_elements": []}]})),
        ]
    }
    /// The agent's words, likewise: the item, then the row under the same id.
    pub fn says(ts: &str, text: &str, phase: &str) -> [Value; 2] {
        [
            item(ts, json!({"type": "AgentMessage", "id": format!("msg-{ts}"), "content": [{"type": "Text", "text": text}], "phase": phase})),
            resp(ts, json!({"type": "message", "id": format!("msg-{ts}"), "role": "assistant", "content": [{"type": "output_text", "text": text}], "phase": phase})),
        ]
    }
    pub fn script(ts: &str, id: &str, js: &str) -> Value {
        resp(ts, json!({"type": "custom_tool_call", "status": "completed", "call_id": id, "name": "exec", "input": js}))
    }
    pub fn script_out(ts: &str, id: &str, printed: &str) -> Value {
        resp(ts, json!({"type": "custom_tool_call_output", "call_id": id, "output": [{"type": "input_text", "text": "Script completed\nWall time 0.1 seconds\nOutput:\n"}, {"type": "input_text", "text": printed}]}))
    }
    pub fn command(ts: &str, id: &str, line: &str, output: &str, status: &str, code: i64) -> Value {
        item(ts, json!({"type": "CommandExecution", "id": id, "command": ["/bin/zsh", "-lc", line], "cwd": "file:///tmp/proj", "status": status, "aggregated_output": output, "exit_code": code, "duration": {"secs": 2, "nanos": 500000000}}))
    }
    pub fn context(ts: &str, payload: Value) -> Value {
        json!({"timestamp": format!("2026-10-10T09:00:{ts}Z"), "type": "turn_context", "payload": payload})
    }
}

/// Codex 0.162 runs tools from a script the model writes. The rollout
/// also says what the script ran, and that is what is shown: the command
/// as a `Bash` call, the wrapper gone, each thing said once.
#[test]
fn a_codex_script_is_shown_by_what_it_ran() {
    let mut rows = vec![json!({"timestamp": "2026-10-10T09:00:00Z", "type": "session_meta", "payload": {"id": "c2", "cwd": "/tmp/proj", "cli_version": "0.162.0"}}), cx::started("00")];
    rows.extend(cx::prompt("01", "say hello"));
    rows.extend(cx::says("02", "I will run it.", "commentary"));
    rows.push(cx::script("03", "call_1", "const r = await tools.exec_command({cmd:\"echo hello\",\"max_output_tokens\":200});\ntext(r.output);\n"));
    rows.push(cx::command("04", "exec-1", "echo hello", "", "completed", 0));
    rows.push(cx::script_out("04", "call_1", "hello\n"));
    rows.push(cx::ev("05", json!({"type": "token_count", "info": {"total_token_usage": {"input_tokens": 1000, "cached_input_tokens": 600, "output_tokens": 50}, "last_token_usage": {"input_tokens": 700, "cached_input_tokens": 600, "output_tokens": 20}, "model_context_window": 258400}, "rate_limits": {"primary": {"used_percent": 20.0, "window_minutes": 300, "resets_at": 1794215254}, "secondary": {"used_percent": 5.0, "window_minutes": 10080, "resets_at": 1794815254}}})));
    // Mid-turn: the words so far are commentary, and the turn is running.
    let s = build_codex(&rows, "");
    // The row under the composer: the window's size, and the account's
    // windows named by their own lengths.
    assert_eq!((s.context_tokens, s.context_window), (700, 258400));
    let shared = emaki_core::model::bucket_for(&s.usage_buckets, "gpt-5.5").unwrap();
    assert_eq!(shared.windows.iter().map(|w| (w.label(), w.used)).collect::<Vec<_>>(), vec![("5h".to_string(), 0.2), ("7d".to_string(), 0.05)]);
    assert!(shared.at > 0.0);
    assert_eq!(emaki_core::adapters::turn_state_from_session(&s).phase, Phase::Working);

    rows.extend(cx::says("06", "It printed hello.", "final_answer"));
    rows.push(cx::complete("07"));
    let s = build_codex(&rows, "");
    assert_eq!(s.rounds.len(), 1);
    let r = &s.rounds[0];
    assert_eq!(r.prompt, "say hello");
    assert_eq!(r.items.len(), 3, "commentary, the command, the answer");
    assert!(matches!(&r.items[0], Item::Text { md, .. } if md == "I will run it."));
    assert!(matches!(&r.items[2], Item::Text { md, .. } if md == "It printed hello."));
    let call = r.tool_calls().next().unwrap();
    assert_eq!((call.name.as_str(), call.tool_kind, call.status), ("Bash", emaki_core::model::ToolKind::Bash, CallStatus::Ok));
    assert_eq!(call.input["command"], "echo hello");
    assert_eq!(call.subject, "echo hello");
    // The command's own output was empty; the one thing the script
    // printed is it.
    assert_eq!(call.stdout, "hello\n");
    assert_eq!(call.duration_ms, 2500);
    // Cached tokens are inside input_tokens.
    assert_eq!((s.usage.input_tokens, s.usage.cache_read, s.usage.output_tokens), (400, 600, 50));
    assert_eq!(r.usage.output_tokens, 50);
    assert_eq!(s.context_tokens, 700);
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!((st.phase, st.activity_kind.as_str(), st.reply.as_str()), (Phase::YourTurn, "reply", "It printed hello."));

    // A script that printed the tool's whole return: the output is in it.
    let n = rows.iter().position(|r| r["payload"]["type"] == "custom_tool_call_output").unwrap();
    rows[n] = cx::script_out("04", "call_1", "{\"chunk_id\":\"a\",\"exit_code\":0,\"output\":\"hello\\n\"}");
    assert_eq!(build_codex(&rows, "").rounds[0].tool_calls().next().unwrap().stdout, "hello\n");
}

/// A script whose command left no item (the sandbox refused it) is still
/// a command; one that only computes is shown as the script it is, by its
/// first line. Neither is raw JSON under a tool named "exec".
#[test]
fn a_codex_script_with_no_item_is_one_call() {
    let mut rows = vec![cx::started("00")];
    rows.extend(cx::prompt("01", "make it"));
    rows.push(cx::script("02", "call_1", "const r = await tools.exec_command({cmd:\"cat > hi.sh <<'EOF'\\nhi\\nEOF\",max_output_tokens:1000});\ntext(r.output);\n"));
    rows.push(cx::script_out("03", "call_1", "zsh:1: operation not permitted: hi.sh\n"));
    rows.push(cx::script("04", "call_2", "// add them up\nconst n = [1, 2].reduce((a, b) => a + b);\ntext(String(n));\n"));
    rows.push(cx::script_out("05", "call_2", "3"));
    rows.push(cx::complete("06"));
    let s = build_codex(&rows, "");
    let calls: Vec<_> = s.rounds[0].tool_calls().collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "Bash");
    assert_eq!(calls[0].input["command"], "cat > hi.sh <<'EOF'\nhi\nEOF");
    assert_eq!(calls[0].stdout, "zsh:1: operation not permitted: hi.sh\n");
    assert_eq!(calls[1].name, "exec");
    assert_eq!(calls[1].subject, "const n = [1, 2].reduce((a, b) => a + b);");
    assert_eq!(calls[1].stdout, "3");
    assert_eq!(calls[1].status, CallStatus::Ok);
}

/// A patch is a call a file, with hunks in the shape Claude Code's
/// `structuredPatch` has, from the item of a new rollout and from the
/// `apply_patch` call of an old one.
#[test]
fn a_codex_patch_is_a_call_a_file() {
    use emaki_core::model::ToolKind;
    use emaki_core::render_md::{patch_stat, render_patch};
    let mut rows = vec![json!({"timestamp": "2026-10-10T09:00:00Z", "type": "session_meta", "payload": {"id": "c3", "cwd": "/tmp/proj"}}), cx::started("00")];
    rows.extend(cx::prompt("01", "patch them"));
    rows.push(cx::script("02", "call_1", "const p = await tools.apply_patch(\"*** Begin Patch\\n*** End Patch\");\ntext(p);\n"));
    rows.push(cx::item("03", json!({"type": "FileChange", "id": "exec-9", "status": "completed", "stdout": "Success.", "stderr": "", "changes": {
        "/tmp/proj/a.txt": {"type": "add", "content": "one\ntwo\n"},
        "/tmp/proj/b.txt": {"type": "update", "unified_diff": "--- a/b.txt\n+++ b/b.txt\n@@ -1,3 +1,3 @@\n keep\n-old\n+new\n keep\n", "move_path": null},
        "/tmp/proj/c.txt": {"type": "delete", "content": "gone\n"},
    }})));
    rows.push(cx::script_out("03", "call_1", "{}"));
    rows.push(cx::complete("04"));
    let s = build_codex(&rows, "");
    let calls: Vec<_> = s.rounds[0].tool_calls().collect();
    assert_eq!(calls.iter().map(|c| (c.name.as_str(), c.tool_kind, c.subject.as_str())).collect::<Vec<_>>(), [("Write", ToolKind::Write, "a.txt"), ("Edit", ToolKind::Edit, "b.txt"), ("Delete", ToolKind::Edit, "c.txt")]);
    assert_eq!(calls.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["exec-9", "exec-9:1", "exec-9:2"]);
    assert!(calls.iter().all(|c| c.status == CallStatus::Ok));
    assert_eq!(calls[0].input["content"], "one\ntwo\n");
    assert_eq!(calls[0].file_path, "/tmp/proj/a.txt");
    assert_eq!(calls[1].patch, vec![json!({"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 3, "lines": [" keep", "-old", "+new", " keep"]})]);
    assert_eq!(render_patch(&calls[1].patch, 12), "@@ -1,3 +1,3 @@\n keep\n-old\n+new\n keep");
    assert_eq!(patch_stat(&calls[2].patch), "+0 −1");

    // An older Codex: the patch is the call's argument, its result one row.
    let rows = vec![
        json!({"timestamp": "2026-03-02T02:38:02Z", "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "patch them"}]}}),
        json!({"timestamp": "2026-03-02T02:38:03Z", "type": "response_item", "payload": {"type": "custom_tool_call", "call_id": "p1", "name": "apply_patch",
            "input": "*** Begin Patch\n*** Add File: a.txt\n+one\n*** Update File: b.txt\n*** Move to: d.txt\n@@ fn main\n keep\n-old\n+new\n*** End Patch"}}),
        json!({"timestamp": "2026-03-02T02:38:04Z", "type": "response_item", "payload": {"type": "custom_tool_call_output", "call_id": "p1", "output": "{\"output\":\"Success.\",\"metadata\":{\"exit_code\":0}}"}}),
    ];
    let s = build_codex(&rows, "/tmp/proj");
    let calls: Vec<_> = s.rounds[0].tool_calls().collect();
    assert_eq!(calls.iter().map(|c| (c.name.as_str(), c.subject.as_str(), c.status)).collect::<Vec<_>>(), [("Write", "a.txt", CallStatus::Ok), ("Edit", "b.txt → d.txt", CallStatus::Ok)]);
    assert_eq!(calls[0].input["content"], "one\n");
    assert_eq!(patch_stat(&calls[1].patch), "+1 −1");
    assert_eq!(calls[1].result_text, "Success.");
}

/// The mode is one key, the first settings a session names are where it
/// began, and a later change is a line at the foot of the round before.
#[test]
fn a_codex_command_that_outlasts_its_scripts_wait_is_one_call() {
    // The script that starts it gives up waiting; a second script only
    // waits, and the command's item comes under that one.
    let mut rows = vec![cx::started("00")];
    rows.extend(cx::prompt("01", "sleep"));
    rows.push(cx::script("02", "c1", "const r = await tools.exec_command({cmd:\"sleep 12\"});\ntext(JSON.stringify(r));"));
    rows.push(cx::script_out("12", "c1", "{\"chunk_id\":\"a\",\"wall_time_seconds\":10.0}"));
    rows.push(cx::script("13", "c2", "const r = await tools.write_stdin({session_id:1,yield_time_ms:5000});\ntext(JSON.stringify(r));"));
    rows.push(cx::command("14", "exec-1", "sleep 12", "", "completed", 0));
    rows.push(cx::script_out("14", "c2", "{\"exit_code\":0}"));
    rows.extend(cx::says("15", "done", "final_answer"));
    rows.push(cx::complete("16"));
    let s = build_codex(&rows, "");
    let calls: Vec<&emaki_core::model::ToolCall> = s.rounds[0].items.iter().filter_map(|i| if let Item::Tool(c) = i { Some(c) } else { None }).collect();
    assert_eq!(calls.len(), 1, "{:?}", calls.iter().map(|c| (&c.name, &c.subject)).collect::<Vec<_>>());
    assert_eq!((calls[0].name.as_str(), calls[0].input.get("command").and_then(|c| c.as_str())), ("Bash", Some("sleep 12")));
    // It stands where the command began.
    assert_eq!(calls[0].ts, "2026-10-10T09:00:02Z");
}

#[test]
fn codex_settings_are_read_and_their_changes_said() {
    use emaki_core::model::NoticeVariant;
    let ctx = |ts: &str, extra: Value| {
        let mut p = json!({"cwd": "/tmp/proj", "model": "gpt-a", "effort": "low", "collaboration_mode": {"mode": "default", "settings": {"model": "gpt-a", "reasoning_effort": "low"}}});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        cx::context(ts, p)
    };
    let mut rows = vec![cx::started("00"), ctx("00", json!({"sandbox_policy": {"type": "read-only"}}))];
    rows.extend(cx::prompt("01", "one"));
    rows.extend(cx::says("02", "Done.", "final_answer"));
    rows.push(cx::complete("03"));
    let s = build_codex(&rows, "");
    assert_eq!((s.mode.as_str(), s.effort.as_str(), s.models.clone()), ("read-only", "low", vec!["gpt-a".to_string()]));
    assert_eq!(s.rounds[0].items.len(), 1, "where a session began is not a change");

    // Set between turns, twice: the same profile again, then another.
    rows.push(cx::ev("10", json!({"type": "thread_settings_applied", "thread_settings": {"model": "gpt-a", "reasoning_effort": "low", "active_permission_profile": {"id": ":read-only"}, "collaboration_mode": {"mode": "default"}}})));
    rows.push(cx::ev("11", json!({"type": "thread_settings_applied", "thread_settings": {"model": "gpt-a", "reasoning_effort": "low", "active_permission_profile": {"id": ":workspace"}, "collaboration_mode": {"mode": "default"}}})));
    rows.push(cx::started("12"));
    rows.push(ctx("12", json!({"sandbox_policy": {"type": "workspace-write"}, "active_permission_profile": {"id": ":workspace"}, "model": "gpt-b", "effort": "high"})));
    rows.extend(cx::prompt("13", "two"));
    let s = build_codex(&rows, "");
    assert_eq!((s.mode.as_str(), s.effort.as_str()), ("workspace", "high"));
    assert_eq!(s.models, ["gpt-a", "gpt-b"]);
    let said: Vec<(NoticeVariant, String)> = s.rounds[0].items.iter().filter_map(|i| if let Item::Notice { variant, text, .. } = i { Some((*variant, text.clone())) } else { None }).collect();
    assert_eq!(said, [(NoticeVariant::Mode, emaki_core::driver::mode_words("workspace").0), (NoticeVariant::Model, "GPT-B".into()), (NoticeVariant::Effort, emaki_core::driver::effort_words("high").0)]);
    // The change is not when the round before ended.
    assert_eq!(s.rounds[0].end_ts, "2026-10-10T09:00:02Z");

    // Plan mode wins over the profile; an old row has only the sandbox.
    for (extra, key) in [
        (json!({"active_permission_profile": {"id": ":workspace"}, "collaboration_mode": {"mode": "plan"}}), "plan"),
        (json!({"active_permission_profile": {"id": ":danger-full-access"}}), "danger-full-access"),
        (json!({"sandbox_policy": {"type": "workspace-write"}}), "workspace"),
        (json!({"sandbox_policy": {"type": "danger-full-access"}}), "danger-full-access"),
    ] {
        assert_eq!(build_codex(&[ctx("00", extra)], "").mode, key);
    }
}

/// A command Codex leaves running outlives its call and its turn: background work from the moment the agent goes on without it, until its item says it ended, under the call that began it.
#[test]
fn a_command_codex_leaves_running_is_background_work() {
    let out = |ts: &str, id: &str, said: Value| cx::resp(ts, json!({"type": "custom_tool_call_output", "call_id": id, "output": [{"type": "input_text", "text": "Script completed\nWall time 1.0 seconds\nOutput:\n"}, {"type": "input_text", "text": said.to_string()}]}));
    let mut rows = vec![cx::started("00")];
    rows.extend(cx::prompt("01", "serve it"));
    rows.push(cx::script("02", "call_1", "const r = await tools.exec_command({cmd:\"npm run dev\",yield_time_ms:1000});\ntext(JSON.stringify(r));\n"));
    rows.push(out("03", "call_1", json!({"chunk_id": "a", "wall_time_seconds": 1.0, "session_id": 52613, "output": "listening on 5173"})));
    rows.push(cx::resp("03", json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "<command_sessions>running 52613</command_sessions>"}]})));
    let open = |rows: &[Value]| build_codex(rows, "").shells.into_iter().filter(|s| s.ended.is_empty()).collect::<Vec<_>>();
    assert!(open(&rows).is_empty(), "the agent may be waiting for it");
    let mut waits = rows.clone();
    waits.push(cx::script("04", "call_2", "const r = await tools.write_stdin({session_id:52613,yield_time_ms:20000});\ntext(JSON.stringify(r));\n"));
    assert!(open(&waits).is_empty(), "it is");

    rows.extend(cx::says("04", "It is up.", "final_answer"));
    rows.push(cx::complete("05"));
    let left = open(&rows);
    assert_eq!(left.iter().map(|s| (s.id.as_str(), s.command.as_str(), s.events.clone())).collect::<Vec<_>>(), [("52613", "npm run dev", vec!["listening on 5173".to_string()])]);
    assert_eq!(emaki_core::adapters::turn_state_from_session(&build_codex(&rows, "")).background.len(), 1);

    let ends = cx::ev("13", json!({"type": "item_completed", "item": {"type": "CommandExecution", "id": "exec-1", "process_id": "52613", "command": ["/bin/zsh", "-lc", "npm run dev"], "source": "unified_exec_startup", "status": "completed", "aggregated_output": "bye", "exit_code": 0}}));
    let at_once = build_codex(&[rows.clone(), vec![ends]].concat(), "");
    assert!(matches!(at_once.rounds[0].items.as_slice(), [Item::Tool(c), Item::Text { .. }] if c.stdout == "bye"), "where it began, and not after the answer");
    rows.push(cx::started("10"));
    rows.extend(cx::prompt("11", "thanks"));
    rows.extend(cx::says("12", "Any time.", "final_answer"));
    rows.push(cx::ev("13", json!({"type": "item_completed", "item": {"type": "CommandExecution", "id": "exec-1", "process_id": "52613", "command": ["/bin/zsh", "-lc", "npm run dev"], "source": "unified_exec_startup", "status": "failed", "aggregated_output": "bye", "exit_code": 143}})));
    let s = build_codex(&rows, "");
    assert!(s.shells.iter().all(|s| s.status == "failed" && !s.ended.is_empty()));
    assert_eq!(s.rounds.iter().map(|r| r.tool_count()).collect::<Vec<_>>(), [1, 0], "its end is under its own call");
}

/// A turn that failed ends on the error, in the notice Claude Code's
/// errors use, and reads as over. A stop is said once, under the command
/// it cut short, which Codex writes after the stop.
#[test]
fn a_codex_turn_that_failed_or_was_stopped_says_so() {
    use emaki_core::model::NoticeVariant;
    let mut rows = vec![cx::started("00")];
    rows.extend(cx::prompt("01", "run it"));
    let s = build_codex(&rows, "");
    assert_eq!(emaki_core::adapters::turn_state_from_session(&s).phase, Phase::Working);

    let mut failed = rows.clone();
    failed.push(cx::ev("02", json!({"type": "task_complete", "turn_id": "t", "last_agent_message": null, "error": {"message": "{\"type\":\"error\",\"status\":400,\"error\":{\"type\":\"invalid_request_error\",\"message\":\"The 'gpt-5' model is not supported.\"}}", "codex_error_info": "other"}})));
    let s = build_codex(&failed, "");
    assert!(matches!(s.rounds[0].items.as_slice(), [Item::Notice { variant: NoticeVariant::Error, text, .. }] if text == "The 'gpt-5' model is not supported."));
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!((st.phase, st.activity.as_str()), (Phase::YourTurn, "failed"));

    rows.push(cx::script("02", "call_1", "const r = await tools.exec_command({cmd:\"sleep 30\"});\ntext(JSON.stringify(r));\n"));
    rows.push(cx::resp("03", json!({"type": "custom_tool_call_output", "call_id": "call_1", "output": "aborted by user after 0.2s"})));
    rows.push(cx::resp("03", json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "<turn_aborted>\nThe previous turn was interrupted on purpose.\n</turn_aborted>"}]})));
    rows.push(cx::ev("03", json!({"type": "turn_aborted", "turn_id": "t", "reason": "interrupted"})));
    rows.push(cx::command("03", "exec-1", "sleep 30", "", "failed", -1));
    let s = build_codex(&rows, "");
    let r = &s.rounds[0];
    assert_eq!(r.items.len(), 2);
    let call = r.tool_calls().next().unwrap();
    assert_eq!((call.name.as_str(), call.subject.as_str(), call.status), ("Bash", "sleep 30", CallStatus::Interrupted));
    assert!(matches!(r.items.last(), Some(Item::Notice { variant: NoticeVariant::Interrupted, text, .. }) if text == "Interrupted"));
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!((st.phase, st.activity_kind.as_str()), (Phase::YourTurn, "stop"));
}

/// A question and a plan are the calls the window already draws for
/// Claude Code. The plan, said as an item and again inside the reply's
/// row, is one call; it waits until the next prompt, which sent out of
/// plan mode is the go-ahead.
#[test]
fn a_codex_question_and_plan_are_drawn_as_claudes() {
    use emaki_core::model::{questions_of, ToolKind};
    let plan_mode = |ts: &str, mode: &str| cx::context(ts, json!({"model": "gpt-a", "collaboration_mode": {"mode": mode}, "active_permission_profile": {"id": ":workspace"}}));
    let mut rows = vec![cx::started("00"), plan_mode("00", "plan")];
    rows.extend(cx::prompt("01", "a greeting script"));
    rows.push(cx::resp("02", json!({"type": "function_call", "name": "request_user_input", "call_id": "q1",
        "arguments": "{\"questions\":[{\"header\":\"Language\",\"id\":\"lang\",\"question\":\"Which language?\",\"options\":[{\"label\":\"Python\",\"description\":\"No setup.\"},{\"label\":\"Shell\",\"description\":\"Minimal.\"}]}]}"})));
    let s = build_codex(&rows, "");
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!((st.phase, st.activity.as_str(), st.activity_kind.as_str()), (Phase::NeedsYou, "Which language?", "ask"));

    rows.push(cx::resp("03", json!({"type": "function_call_output", "call_id": "q1", "output": "{\"answers\":{\"lang\":{\"answers\":[\"Python\"]}}}"})));
    rows.push(cx::item("04", json!({"type": "Plan", "id": "t-plan", "text": "# Greeting\n\n- Create `hi.py`."})));
    rows.push(cx::resp("04", json!({"type": "message", "id": "msg-4", "role": "assistant", "phase": "final_answer", "content": [{"type": "output_text", "text": "<proposed_plan>\n# Greeting\n\n- Create `hi.py`.\n</proposed_plan>"}]})));
    rows.push(cx::complete("05"));
    let s = build_codex(&rows, "");
    assert_eq!(s.mode, "plan");
    let r = &s.rounds[0];
    assert_eq!(r.items.len(), 2, "the question and the plan, once each");
    let ask = r.tool_calls().next().unwrap();
    assert_eq!((ask.name.as_str(), ask.tool_kind, ask.status), ("AskUserQuestion", ToolKind::Ask, CallStatus::Ok));
    let qs = questions_of(&ask.input);
    assert_eq!((qs[0].question.as_str(), qs[0].header.as_str(), qs[0].options.len(), qs[0].multi), ("Which language?", "Language", 2, false));
    assert_eq!(ask.answers, [("Which language?".to_string(), "Python".to_string())]);
    let plan = r.tool_calls().nth(1).unwrap();
    assert_eq!((plan.name.as_str(), plan.tool_kind, plan.status), ("ExitPlanMode", ToolKind::Plan, CallStatus::Pending));
    assert_eq!(plan.input["plan"], "# Greeting\n\n- Create `hi.py`.");
    let st = emaki_core::adapters::turn_state_from_session(&s);
    assert_eq!((st.phase, st.activity_kind.as_str()), (Phase::YourTurn, "plan"));

    rows.push(cx::started("10"));
    rows.push(plan_mode("10", "default"));
    rows.extend(cx::prompt("11", "Implement the plan."));
    let s = build_codex(&rows, "");
    assert_eq!(s.rounds[0].tool_calls().nth(1).unwrap().status, CallStatus::Ok);
    assert_eq!(s.mode, "workspace");
}

/// A rollout moved up from an old Codex: the prompt's row comes before
/// the turn starts and its item after, a thought is written again each
/// time it grows, and rows repeat what the items said. Each is read once.
#[test]
fn a_codex_rollout_said_twice_is_read_once() {
    let (_home, _guard) = isolated();
    let picture = std::env::temp_dir().join("emaki-codex-shot.png");
    let thought = |parts: &[&str]| cx::item("03", json!({"type": "Reasoning", "id": "item-2", "summary_text": parts, "raw_content": []}));
    let rows = vec![
        cx::resp("01", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<environment_context>\n<cwd>/tmp</cwd>\n</environment_context>"}]})),
        cx::resp("02", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "is it true?"}, {"type": "input_image", "image_url": "data:image/png;base64,AAAA"}]})),
        cx::started("02"),
        cx::item("02", json!({"type": "UserMessage", "id": "item-1", "content": [{"type": "text", "text": "is it true?", "text_elements": []}, {"type": "localImage", "path": picture.to_string_lossy()}]})),
        thought(&["**One**"]),
        thought(&["**One**", "**Two**"]),
        cx::item("04", json!({"type": "AgentMessage", "id": "item-3", "content": [{"type": "Text", "text": "Not natively."}]})),
        cx::resp("04", json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": "**One**"}, {"type": "summary_text", "text": "**Two**"}], "content": null})),
        cx::resp("04", json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Not natively."}]})),
        cx::complete("05"),
    ];
    let s = build_codex(&rows, "");
    assert_eq!(s.rounds.len(), 1);
    let r = &s.rounds[0];
    assert_eq!((r.prompt.as_str(), r.images), ("is it true?", 1));
    assert_eq!(r.attachments.len(), 1);
    assert_eq!((r.attachments[0].kind.as_str(), r.attachments[0].name.as_str(), r.attachments[0].media_type.as_str()), ("image", "emaki-codex-shot.png", "image/png"));
    assert_eq!(r.items.len(), 2);
    assert!(matches!(&r.items[0], Item::Thinking { md, .. } if md == "**One**\n\n**Two**"));
    assert!(matches!(&r.items[1], Item::Text { md, .. } if md == "Not natively."));
}

/// A thread the person named is listed and opened under that name; one
/// they did not, under its first prompt.
#[test]
fn a_codex_thread_named_takes_the_name() {
    use emaki_core::adapters::{codex::CodexAdapter, Adapter};
    let (_home, _guard) = isolated();
    let home = PathBuf::from(std::env::var("CODEX_HOME").unwrap());
    let dir = home.join("sessions/2026/10/10");
    fs::create_dir_all(&dir).unwrap();
    let write = |id: &str| {
        let mut rows = vec![json!({"timestamp": "2026-10-10T09:00:00Z", "type": "session_meta", "payload": {"id": id, "cwd": "/tmp/proj"}}), cx::started("00")];
        rows.extend(cx::prompt("01", "run the trial"));
        rows.extend(cx::says("02", "Done.", "final_answer"));
        rows.push(cx::complete("03"));
        let path = dir.join(format!("rollout-2026-10-10T09-00-00-{id}.jsonl"));
        fs::write(&path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
        path
    };
    let (named, plain) = (write("aaaa"), write("bbbb"));
    fs::write(home.join("session_index.jsonl"), "{\"id\":\"aaaa\",\"thread_name\":\"First name\",\"updated_at\":\"2026-10-10T09:01:00Z\"}\n{\"id\":\"aaaa\",\"thread_name\":\"Wire trial\",\"updated_at\":\"2026-10-10T09:02:00Z\"}\n").unwrap();
    let a = CodexAdapter::new();
    let r = a.peek(&named);
    assert_eq!((r.title.as_str(), r.named.as_str(), r.state.phase), ("Wire trial", "Wire trial", Phase::YourTurn));
    assert_eq!(a.load_path(&named, "").title, "Wire trial");
    let r = a.peek(&plain);
    assert_eq!((r.title.as_str(), r.named.as_str()), ("run the trial", ""));
    assert_eq!(a.list(0).len(), 2);
}

/// `/plan` leaves no mode row until the next prompt; its output says it.
#[test]
fn plan_mode_is_read_from_the_commands_own_output() {
    use emaki_core::build::turn_state;
    let mut auto = user("hello", "2026-01-01T10:00:00Z");
    auto["permissionMode"] = json!("auto");
    let rows = vec![
        auto,
        assistant(vec![json!({"type": "text", "text": "hi"})], "end_turn", "2026-01-01T10:00:02Z"),
        row(json!({"type": "user", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1", "message": {"role": "user", "content": "<command-name>/plan</command-name>"}})),
        row(json!({"type": "user", "timestamp": "2026-01-01T10:01:00Z", "sessionId": "s1", "message": {"role": "user", "content": "<local-command-stdout>Enabled plan mode</local-command-stdout>"}})),
    ];
    assert_eq!(turn_state(&rows[..2], "/tmp/proj").mode, "auto");
    assert_eq!(turn_state(&rows, "/tmp/proj").mode, "plan");
}

#[test]
fn limits_absorb_the_wire_and_size_a_context() {
    use emaki_core::limits::{until, Limits};
    let mut l = Limits::default();
    let info = json!({"unifiedWindows": {"five_hour": {"utilization": 0.04, "resetsAt": 1790676000}, "seven_day": {"utilization": 0.07, "resetsAt": 1791205200}}});
    assert!(l.absorb_rate_limit(&info, 1790660000.0));
    assert_eq!(l.five_hour.unwrap().utilization, 0.04);
    assert_eq!(l.seven_day.unwrap().resets_at, 1791205200.0);
    assert_eq!(l.seen_at, 1790660000.0);
    assert!(!l.absorb_rate_limit(&json!({}), 1.0));
    assert!(l.absorb_model_usage(&json!({"claude-fable-5-1": {"contextWindow": 1000000}})));
    assert!(!l.absorb_model_usage(&json!({"claude-fable-5-1": {"contextWindow": 1000000}})));
    assert_eq!(l.context_window("claude-fable-5-1"), 1_000_000);
    assert_eq!(l.context_window("claude-opus-5-5"), 200_000);
    assert_eq!(l.context_window("opus[1m]"), 1_000_000);
    // A session's own window, as its status line named it, beats the
    // model's; one about another model does not; and a context larger
    // than its window means the window is the large one.
    use emaki_core::limits::SessionContext;
    let own = SessionContext { model: "claude-opus-5-5[1m]".into(), window: 1_000_000, used: 238_000, seen_at: 1.0, ..Default::default() };
    assert_eq!(l.window_for("claude-opus-5-5", 238_000, Some(&own)), 1_000_000);
    assert_eq!(l.window_for("claude-haiku-4-5", 50_000, Some(&own)), 200_000);
    assert_eq!(l.window_for("claude-opus-5-5", 90_000, None), 200_000);
    assert_eq!(l.window_for("claude-opus-5-5", 238_000, None), 1_000_000);
    assert!(l.learn_window(&own));
    assert!(!l.learn_window(&own));
    assert_eq!(l.window_for("claude-opus-5-5", 90_000, None), 1_000_000);
    assert_eq!(until(1790676000.0, 1790660000.0), "4h26m");
    assert_eq!(until(1791205200.0, 1790660000.0), "6d7h");
    assert_eq!(until(1790660100.0, 1790660000.0), "1m");
    assert_eq!(until(1.0, 2.0), "");
    assert_eq!(emaki_core::driver::effort_words("xhigh").0, "Extra high");
    assert_eq!(emaki_core::driver::effort_words("medium").0, "Medium");
    assert_eq!(emaki_core::driver::mode_words("default").0, "Manual");
}

#[test]
fn pasted_pictures_are_named_by_their_markers() {
    use emaki_core::build::attachments_of;
    let blocks = vec![json!({"type": "text", "text": "[Image #3] look [Image #4] here"}), json!({"type": "image", "source": {"media_type": "image/png"}}), json!({"type": "image", "source": {"media_type": "image/jpeg"}}), json!({"type": "image"})];
    let (prompt, found) = attachments_of("[Image #3] look [Image #4] here", &blocks, "u1");
    assert_eq!(prompt, "look here");
    let names: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, vec!["Image #3", "Image #4", ""]);
    assert_eq!(found[1].index, 2);
    // No marker, no change to the words.
    let (prompt, found) = attachments_of("plain words", &blocks[1..2], "u1");
    assert_eq!(prompt, "plain words");
    assert_eq!(found[0].name, "");
}

#[test]
fn text_sizes_are_a_preset_or_each_its_own() {
    use emaki_core::config::{AppConfig, TextSizes};
    // A config from before the sizes: its preset, Medium being the default.
    let old: AppConfig = serde_json::from_str(r#"{"chat_size": "large"}"#).unwrap();
    assert_eq!(old.text_sizes(), TextSizes::LARGE);
    assert_eq!(AppConfig::default().text_sizes(), TextSizes::MEDIUM);
    assert_eq!(AppConfig::default().chat_px(), 16.);
    // Custom reads the sizes kept, put on the steps and in range.
    let custom: AppConfig = serde_json::from_str(r#"{"chat_size": "custom", "sizes": {"conversation": 18.34, "terminal": 80}}"#).unwrap();
    let s = custom.text_sizes();
    assert_eq!((s.conversation, s.terminal, s.composer), (18.3, TextSizes::MOST, TextSizes::MEDIUM.composer));
    assert_eq!(TextSizes::SMALL.preset_name(), Some("small"));
    assert_eq!(s.preset_name(), None);
    // A preset keeps the person's own sizes for Custom.
    let back: AppConfig = serde_json::from_str(r#"{"chat_size": "small", "sizes": {"conversation": 21}}"#).unwrap();
    assert_eq!((back.text_sizes(), back.sizes.unwrap().conversation), (TextSizes::SMALL, 21.));
    // A step is a whole point; from a tenth, to the next whole one.
    assert_eq!((TextSizes::step(14.5, true), TextSizes::step(14.5, false), TextSizes::step(16., true)), (15., 14., 17.));
    assert_eq!((TextSizes::step(TextSizes::MOST, true), TextSizes::typed(13.26)), (TextSizes::MOST, 13.3));
    for p in [TextSizes::SMALL, TextSizes::MEDIUM, TextSizes::LARGE] {
        for v in [p.conversation, p.composer, p.preview, p.editor, p.terminal] {
            assert_eq!(v.fract(), 0.);
        }
    }
}

#[test]
fn every_attached_picture_kind_is_a_picture() {
    use emaki_core::build::attachments_of;
    let (_, found) = attachments_of("see\n\nAttached file: /x/shot.tiff\nAttached file: /x/phone.HEIC\nAttached file: /x/notes.pdf", &[], "u1");
    let kinds: Vec<(&str, &str)> = found.iter().map(|a| (a.kind.as_str(), a.media_type.as_str())).collect();
    assert_eq!(kinds, vec![("image", "image/tiff"), ("image", "image/heic"), ("file", "")]);
    // What is sent to a model as a picture is still the four it takes.
    assert!(!emaki_core::driver::IMAGE_TYPES.contains(&"image/tiff"));
}

#[test]
fn the_newest_version_is_read_off_the_release_redirect() {
    use emaki_core::update::{asset_name, asset_url, is_newer, version_from_location};
    assert_eq!(version_from_location("https://github.com/alkaline-software/emaki/releases/tag/v0.1.1").as_deref(), Some("0.1.1"));
    assert_eq!(version_from_location("/alkaline-software/emaki/releases/tag/0.2.0/").as_deref(), Some("0.2.0"));
    assert_eq!(version_from_location("https://github.com/alkaline-software/emaki/releases"), None);
    assert_eq!(version_from_location("https://github.com/alkaline-software/emaki/releases/tag/nightly"), None);
    assert!(is_newer("0.1.1", "0.1.0"));
    assert!(is_newer("0.2.0", "0.1.9"));
    assert!(!is_newer("0.1.1", "0.1.1"));
    assert!(!is_newer("0.1.0", "0.1.1"));
    // The installer is one of the release's stable names, and its URL
    // needs no API.
    let asset = asset_name().expect("an installer is built for the platform the tests run on");
    assert!(asset.starts_with("Emaki-"));
    assert_eq!(asset_url("0.1.1", "Emaki-mac-arm64.dmg"), "https://github.com/alkaline-software/emaki/releases/download/v0.1.1/Emaki-mac-arm64.dmg");
}

/// The account really asked: `cargo test -p emaki-core --test core the_account -- --ignored --nocapture`.
#[test]
#[ignore = "asks the account signed in to Claude Code here"]
fn the_account_says_what_it_has_spent() {
    // Emaki's folder is one of its own, and Claude Code's the person's: the account is signed in there.
    let home = std::env::temp_dir().join(format!("emaki-usage-{}", std::process::id()));
    std::env::set_var("EMAKI_HOME", &home);
    emaki_core::paths::ensure_dirs().unwrap();
    let mut l = emaki_core::limits::Limits::default();
    assert!(l.absorb_usage(&emaki_core::limits::account_usage().unwrap(), 1.0));
    eprintln!("{:?} {:?}", l.five_hour, l.seven_day);
    let _ = std::fs::remove_dir_all(home);
}

/// The account's own answer (Claude Code 2.1.358, `get_usage`), cut to what
/// is read of it.
#[test]
fn the_accounts_answer_is_taken_whole() {
    use emaki_core::limits::{Limits, Window};
    let mut l = Limits { five_hour: Some(Window { utilization: 0.13, resets_at: 9e9 }), seven_day: Some(Window { utilization: 0.31, resets_at: 9e9 }), seen_at: 50.0, ..Default::default() };
    let reply = json!({ "rate_limits_available": true, "rate_limits": {
        "five_hour": null,
        "seven_day": { "utilization": 90, "utilization_precise": 89.3, "resets_at": "2026-12-28T13:00:00+00:00" } } });
    assert!(l.absorb_usage(&reply, 100.0));
    // No five-hour window is running, so nothing of one is spent.
    assert_eq!(l.five_hour, Some(Window::default()));
    let seven = l.seven_day.unwrap();
    assert!((seven.utilization - 0.893).abs() < 1e-9);
    assert_eq!((seven.resets_at, l.seen_at), (1798462800.0, 100.0));
    // An account with no such limits, one not signed in, and no answer.
    for no in [json!({ "rate_limits_available": false, "rate_limits": {} }), json!({ "rate_limits_available": true, "rate_limits": null }), json!({})] {
        assert!(!l.absorb_usage(&no, 200.0));
    }
    assert_eq!(l.seen_at, 100.0);
}

#[test]
fn the_status_line_file_feeds_the_limits_when_newer() {
    use emaki_core::limits::{Limits, Window};
    let mut l = Limits::default();
    let v = json!({ "rate_limits": { "five_hour": { "used_percentage": 5, "resets_at": 1790000000 }, "seven_day": { "used_percentage": 11.4, "resets_at": 1790500000 } }, "seen_at": 1789990000.0 });
    assert!(l.absorb_statusline(&v));
    assert_eq!(l.five_hour.unwrap().utilization, 0.05);
    assert_eq!(l.seven_day.unwrap().resets_at, 1790500000.0);
    assert_eq!(l.seen_at, 1789990000.0);
    // The same file again, or an older one, changes nothing.
    assert!(!l.absorb_statusline(&v));
    let older = json!({ "rate_limits": { "five_hour": { "used_percentage": 99 } }, "seen_at": 1789980000.0 });
    assert!(!l.absorb_statusline(&older));
    assert_eq!(l.five_hour.unwrap().utilization, 0.05);
    // A window the terminal did not have keeps its old value.
    let partial = json!({ "rate_limits": { "seven_day": { "used_percentage": 12, "resets_at": 1790500000 } }, "seen_at": 1789995000.0 });
    assert!(l.absorb_statusline(&partial));
    assert_eq!(l.five_hour.unwrap().utilization, 0.05);
    assert_eq!(l.seven_day.unwrap().utilization, 0.12);
    assert!(!l.absorb_statusline(&json!({ "seen_at": 1799999999.0 })));
    // The value kept is the old window's: past its reset nothing of it is
    // spent, and the row says no time. The other window is as it was.
    let five = l.five_hour.unwrap();
    assert_eq!(five.at(1789999999.0), five);
    assert_eq!(five.at(1790000000.0), Window::default());
    assert_eq!(l.seven_day.unwrap().at(1790000000.0).utilization, 0.12);
    // A window with no reset named is never past it.
    let open = Window { utilization: 0.3, resets_at: 0.0 };
    assert_eq!(open.at(1790000000.0), open);
}

#[test]
fn installing_the_status_line_points_claude_code_at_our_script_and_restore_puts_it_back() {
    use emaki_core::statusline::{self, State};
    let (_home, _g) = isolated();
    // Nothing yet: no settings file at all.
    assert_eq!(statusline::state(), State::None);

    // Someone else's status line, and other settings that must survive.
    let settings = statusline::settings_file();
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, r#"{"model": "opus", "statusLine": {"type": "command", "command": "bash ~/.claude/statusline.sh"}}"#).unwrap();
    assert_eq!(statusline::state(), State::Other("bash ~/.claude/statusline.sh".into()));

    statusline::install().unwrap();
    assert_eq!(statusline::state(), State::Emaki { current: true });
    let script = statusline::script_path();
    assert_eq!(std::fs::read_to_string(&script).unwrap(), statusline::SCRIPT);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o111, 0o111);
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["model"], "opus", "other keys are kept");
    assert_eq!(v["statusLine"]["type"], "command");
    assert_eq!(v["statusLine"]["command"], statusline::command());
    assert!(statusline::command().ends_with("bin/statusline.sh"));
    assert_eq!(statusline::previous().unwrap()["command"], "bash ~/.claude/statusline.sh");

    // Installing again keeps the original previous value, not ours, and
    // the launch path writes nothing once the setting is ours and current.
    statusline::install().unwrap();
    assert_eq!(statusline::previous().unwrap()["command"], "bash ~/.claude/statusline.sh");
    assert!(!statusline::install_if_needed().unwrap());
    assert!(!statusline::ensure().unwrap(), "EMAKI_HOME is set here, so a launch leaves the settings alone");

    // An older copy of the script on disk reads as not current, and the
    // launch path refreshes it.
    std::fs::write(&script, "#!/bin/bash\necho old\n").unwrap();
    assert_eq!(statusline::state(), State::Emaki { current: false });
    assert!(statusline::install_if_needed().unwrap());
    assert_eq!(statusline::state(), State::Emaki { current: true });

    statusline::restore().unwrap();
    assert_eq!(statusline::state(), State::Other("bash ~/.claude/statusline.sh".into()));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["model"], "opus");
    assert!(statusline::previous().is_none());
    assert!(statusline::restore().is_err(), "nothing of ours to put back");

    // With no status line before, restore removes the key.
    std::fs::write(&settings, r#"{"model": "opus"}"#).unwrap();
    statusline::install().unwrap();
    assert!(statusline::previous().is_none());
    statusline::restore().unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert!(v.get("statusLine").is_none());
    assert_eq!(v["model"], "opus");

    // A settings file that does not parse is left alone.
    std::fs::write(&settings, "{not json").unwrap();
    assert!(statusline::install().is_err());
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{not json");
}

/// The script itself, run as Claude Code runs it: one JSON object on stdin.
/// It leaves the windows for the app and prints the terminal's line.
#[cfg(unix)]
#[test]
fn the_status_line_script_leaves_the_windows_for_the_app_and_never_fails() {
    use emaki_core::limits::Limits;
    use emaki_core::statusline;
    use std::io::Write;
    use std::process::{Command, Stdio};
    let (_home, _g) = isolated();
    if Command::new("jq").arg("--version").output().is_err() {
        eprintln!("jq is not installed; skipping");
        return;
    }
    let script = statusline::write_script().unwrap();
    let run = |stdin: &str| {
        let mut child = Command::new("bash")
            .arg(&script)
            .env("EMAKI_HOME", emaki_core::paths::root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "the script must never fail");
        assert!(out.stderr.is_empty(), "the script must never write to stderr");
        String::from_utf8(out.stdout).unwrap()
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let input = json!({
        "session_id": "abc-123",
        "model": { "id": "claude-opus-5-5[1m]" },
        "effort": { "level": "high" },
        "context_window": { "current_usage": { "input_tokens": 1000, "cache_read_input_tokens": 8000 }, "context_window_size": 100000 },
        "rate_limits": { "five_hour": { "used_percentage": 7.4, "resets_at": now + 13500.0 }, "seven_day": { "used_percentage": 15, "resets_at": now + 5.0 * 86400.0 + 1800.0 } }
    });

    // Before the app has made its state directory the script writes nothing.
    let line = run(&input.to_string());
    assert!(!Limits::statusline_path().exists());
    assert!(line.contains("Context"), "{line}");

    emaki_core::paths::ensure_dirs().unwrap();
    let line = run(&input.to_string());
    let plain: String = strip_ansi(&line);
    assert!(plain.starts_with("Context 9% | 5h: 7% (3h4"), "{plain}");
    // Half an hour past the day boundary, so the seconds the script takes
    // to run cannot tip the reading over to 4d23h.
    assert!(plain.contains("| 7d: 15% (5d0h)"), "{plain}");
    let mut l = Limits::default();
    assert!(l.refresh_from_statusline());
    assert!((l.five_hour.unwrap().utilization - 0.074).abs() < 1e-9);
    assert_eq!(l.seven_day.unwrap().utilization, 0.15);
    assert!(l.seen_at >= now.floor());
    // And the session's own context window, under its id.
    let c = emaki_core::limits::session_context("abc-123").expect("the script leaves the session's context");
    assert_eq!((c.model.as_str(), c.window, c.used), ("claude-opus-5-5[1m]", 100_000, 9_000));
    assert_eq!(c.effort, "high");
    assert!(emaki_core::limits::session_context("another").is_none());
    assert_eq!(emaki_core::limits::prune_contexts(now, 3600.0), 0);
    assert_eq!(emaki_core::limits::prune_contexts(now + 7200.0, 3600.0), 1);
    assert!(emaki_core::limits::session_context("abc-123").is_none());

    // The line drawn again with no answer since hands nothing on: its limits
    // are as old as its last answer, and another session's are newer.
    let of = |session: &str, api_ms: u64, seven: f64| {
        let mut v = input.clone();
        v["session_id"] = json!(session);
        v["cost"] = json!({ "total_api_duration_ms": api_ms });
        v["rate_limits"]["seven_day"]["used_percentage"] = json!(seven);
        v.to_string()
    };
    let held = || emaki_core::paths::read_json(&Limits::statusline_path()).unwrap()["rate_limits"]["seven_day"]["used_percentage"].as_f64().unwrap();
    run(&of("old", 100, 31.0));
    assert_eq!(held(), 31.0);
    run(&of("new", 500, 88.0));
    assert_eq!(held(), 88.0);
    run(&of("old", 100, 31.0));
    assert_eq!(held(), 88.0, "a line drawn again brings nothing new");
    run(&of("new", 900, 89.0));
    assert_eq!(held(), 89.0);
    // An answer to the old one does, lower than before though it is: what
    // the account may spend can be raised in the middle of a week.
    run(&of("old", 160, 45.0));
    assert_eq!(held(), 45.0);
    // A session just begun or cleared has had no answer to go by.
    let mut fresh: serde_json::Value = serde_json::from_str(&of("fresh", 160, 12.0)).unwrap();
    fresh["context_window"]["current_usage"] = serde_json::Value::Null;
    run(&fresh.to_string());
    assert_eq!(held(), 45.0);
    // One with no limits to hand on leaves those that are there.
    let mut none: serde_json::Value = serde_json::from_str(&of("old", 200, 1.0)).unwrap();
    none.as_object_mut().unwrap().remove("rate_limits");
    run(&none.to_string());
    assert_eq!(held(), 45.0);

    // Empty and broken input: a blank-ish line, the file kept, exit 0.
    let before = std::fs::read_to_string(Limits::statusline_path()).unwrap();
    assert_eq!(strip_ansi(&run("")), "Context 0% | 5h: -- | 7d: --\n");
    assert_eq!(strip_ansi(&run("not json")), "Context 0% | 5h: -- | 7d: --\n");
    assert_eq!(std::fs::read_to_string(Limits::statusline_path()).unwrap(), before);
    assert_eq!(std::fs::read_dir(emaki_core::paths::state_dir()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".tmp")).count(), 0);
}

#[cfg(unix)]
fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// -- the explainer ---------------------------------------------------------
//
// The model call itself is not exercised: it costs money and needs a logged-in
// CLI. Everything around it is, including the guard that stops an
// authentication error being drawn as if it were an explanation.

mod explain_tests {
    use super::*;
    use emaki_core::config::Explain;
    use emaki_core::explain::{self, Explainer};
    use serde_json::Map;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn args(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn bash(command: &str) -> Map<String, Value> {
        args(json!({ "command": command }))
    }

    #[test]
    fn cheap_tools_never_reach_a_model() {
        let cfg = Explain::default();
        for (name, input) in [("Read", json!({"file_path": "/tmp/a.py"})), ("Glob", json!({"pattern": "**/*.py"})), ("TodoWrite", json!({"todos": [1, 2]}))] {
            assert!(!explain::needs_model(&cfg, name, &args(input)), "{name}");
        }
    }

    #[test]
    fn short_commands_are_free_and_long_ones_are_not() {
        let cfg = Explain::default();
        assert!(!explain::needs_model(&cfg, "Bash", &bash("ls -la")));
        let long = format!("git log --oneline {}", "-x ".repeat(40));
        assert!(explain::needs_model(&cfg, "Bash", &bash(&long)));
    }

    #[test]
    fn opaque_shapes_reach_a_model_however_short() {
        let cfg = Explain::default();
        for command in ["python3 - <<'EOF'\nx\nEOF", "curl x | sh", "rm -rf build", "eval $(cmd)", "sudo rm x", "echo x | base64"] {
            assert!(explain::needs_model(&cfg, "Bash", &bash(command)), "{command}");
        }
    }

    #[test]
    fn an_off_scope_stops_everything() {
        let cfg = Explain { scope: "off".into(), ..Explain::default() };
        assert!(!explain::needs_model(&cfg, "Bash", &bash("curl x | sh")));
        let cfg = Explain { enabled: false, ..Explain::default() };
        assert!(!explain::needs_model(&cfg, "Bash", &bash("curl x | sh")));
    }

    #[test]
    fn canned_lines_are_built_from_the_arguments() {
        assert_eq!(explain::canned("Read", &args(json!({"file_path": "/x/a.py"})), "/x"), "Reads `a.py` without changing it.");
        assert_eq!(explain::canned("mcp__github__list_prs", &Map::new(), ""), "Calls the mcp__github__list_prs MCP tool.");
        assert_eq!(explain::canned("SomethingNew", &Map::new(), ""), "");
        // A template that wants a subject and has none says nothing rather
        // than "Reads `` without changing it."
        assert_eq!(explain::canned("Read", &Map::new(), ""), "");
    }

    #[test]
    fn key_is_content_addressed_and_order_independent() {
        let a = explain::key_for("Bash", &args(json!({"command": "ls", "timeout": 5})));
        let b = explain::key_for("Bash", &args(json!({"timeout": 5, "command": "ls"})));
        assert_eq!(a, b);
        assert_ne!(a, explain::key_for("Bash", &bash("ls -la")));
        assert_ne!(a, explain::key_for("Other", &args(json!({"command": "ls", "timeout": 5}))));
    }

    #[test]
    fn clean_strips_fences_quotes_and_newlines_and_drops_errors() {
        assert_eq!(explain::clean("```\nHello there.\n```"), "Hello there.");
        assert_eq!(explain::clean("\"Hello there.\""), "Hello there.");
        assert_eq!(explain::clean("Line one.\nLine two."), "Line one. Line two.");
        assert_eq!(explain::clean(""), "");
        for bad in ["Please run /login to continue", "Invalid API key provided", "Your credit balance is too low", "Usage limit reached"] {
            assert_eq!(explain::clean(bad), "", "{bad}");
        }
        assert!(explain::clean(&"word ".repeat(400)).chars().count() <= 600);
    }

    #[test]
    fn huge_arguments_are_truncated_before_the_child_sees_them() {
        assert!(explain::user_message("Bash", &bash("ls")).ends_with("ls"));
        assert!(explain::user_message("Bash", &bash(&"x".repeat(50_000))).len() < 5000);
    }

    #[test]
    fn lookup_never_spawns_and_survives_a_restart() {
        let (_home, _guard) = isolated();
        emaki_core::paths::ensure_dirs().unwrap();
        // A cache written by an earlier run is read back and folded into a
        // session by `attach`, with no model anywhere near.
        let key = explain::key_for("Bash", &bash("curl x | sh"));
        fs::write(explain::cache_file(), serde_json::to_vec(&json!({ key: "Downloads a script and runs it." })).unwrap()).unwrap();
        let landed = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen = Arc::clone(&landed);
        let ex = Explainer::new(Explain::default(), Arc::new(move |id: &str, text: &str| seen.lock().unwrap().push((id.into(), text.into()))));
        assert_eq!(ex.lookup("Bash", &bash("curl x | sh")), "Downloads a script and runs it.");
        assert_eq!(ex.lookup("Bash", &bash("ls")), "");
        assert!(!ex.in_flight("Bash", &bash("curl x | sh")));

        // A cached answer comes back through the callback at once.
        ex.request(emaki_core::model::AgentId::ClaudeCode, "toolu_1", "Bash", &bash("curl x | sh"), false);
        assert_eq!(landed.lock().unwrap().as_slice(), &[("toolu_1".to_string(), "Downloads a script and runs it.".to_string())]);

        // A cheap call is not asked about at all.
        ex.request(emaki_core::model::AgentId::ClaudeCode, "toolu_2", "Bash", &bash("ls"), false);
        assert_eq!(landed.lock().unwrap().len(), 1);
    }

    #[test]
    fn attach_fills_every_matching_call_including_subagents() {
        let (_home, _guard) = isolated();
        emaki_core::paths::ensure_dirs().unwrap();
        let key = explain::key_for("Bash", &bash("curl x | sh"));
        fs::write(explain::cache_file(), serde_json::to_vec(&json!({ key: "Downloads a script and runs it." })).unwrap()).unwrap();
        let ex = Explainer::new(Explain::default(), Arc::new(|_: &str, _: &str| {}));

        let mut inner = emaki_core::model::ToolCall::default();
        inner.name = "Bash".into();
        inner.input = bash("curl x | sh");
        let mut task = emaki_core::model::ToolCall::default();
        task.name = "Task".into();
        task.subagent = vec![emaki_core::model::Round { items: vec![Item::Tool(inner)], ..Default::default() }.into()];
        let mut plain = emaki_core::model::ToolCall::default();
        plain.name = "Bash".into();
        plain.input = bash("ls");
        let mut session = emaki_core::model::Session::default();
        session.rounds = vec![emaki_core::model::Round { items: vec![Item::Tool(task), Item::Tool(plain)], ..Default::default() }.into()];

        ex.attach(&mut session);
        let Item::Tool(task) = &session.rounds[0].items[0] else { panic!() };
        let Item::Tool(inner) = &task.subagent[0].items[0] else { panic!() };
        assert_eq!(inner.explanation, "Downloads a script and runs it.");
        let Item::Tool(plain) = &session.rounds[0].items[1] else { panic!() };
        assert_eq!(plain.explanation, "");
    }

    #[test]
    fn child_transcripts_are_pruned_but_a_fresh_one_is_left_alone() {
        let (_home, _guard) = isolated();
        // Each explanation runs a real `claude -p`, and Claude Code writes a
        // transcript for it; they would pile up in ~/.claude/projects forever.
        // In the folder Claude Code names: a dash for all but letters and
        // digits, the dot of the data folder's name and a drive's colon too.
        let folder = emaki_core::archive::claude_project_dir(&explain::workdir().to_string_lossy()).unwrap();
        assert!(!folder.file_name().unwrap().to_string_lossy().contains(['.', ':', '/']));
        fs::create_dir_all(&folder).unwrap();
        let old = folder.join("old.jsonl");
        let new = folder.join("new.jsonl");
        fs::write(&old, "{\"type\":\"user\"}\n").unwrap();
        fs::write(&new, "{\"type\":\"user\"}\n").unwrap();
        let two_hours_ago = std::time::SystemTime::now() - Duration::from_secs(7200);
        fs::File::options().write(true).open(&old).unwrap().set_modified(two_hours_ago).unwrap();

        assert_eq!(explain::prune_transcripts(Duration::from_secs(3600)), 1);
        assert!(!old.exists());
        assert!(new.exists(), "a child that may still be running is left alone");
    }

    #[test]
    fn the_scratch_workdir_is_one_the_index_drops() {
        let (_home, _guard) = isolated();
        // The child is a real Claude Code session and gets a transcript.
        // Running it under ~/.alkaline/emaki is what lets the index skip it.
        let wd = explain::workdir();
        let own = emaki_core::paths::root().to_string_lossy().to_string();
        assert!(emaki_core::paths::is_explainer_cwd(&wd.to_string_lossy(), &own));
    }
}

#[test]
fn terminal_script_quotes_and_resumes() {
    use emaki_core::terminal::{resume_argv, script, script_path, shell_quote, write_script};
    let (_home, _guard) = isolated();
    assert_eq!(shell_quote("plain-word_1.txt"), "plain-word_1.txt");
    assert_eq!(shell_quote("has space"), "'has space'");
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
    assert_eq!(shell_quote(""), "''");

    std::env::set_var("EMAKI_CLAUDE", "/opt/x/claude");
    let argv = resume_argv(AgentId::ClaudeCode, "abc-123");
    assert_eq!(argv, vec!["/opt/x/claude", "--resume", "abc-123"]);
    std::env::remove_var("EMAKI_CLAUDE");
    assert_eq!(resume_argv(AgentId::Codex, "abc-123"), vec!["codex", "resume", "abc-123"]);

    let text = script("/Users/me/My Project", &argv);
    assert_eq!(text, format!("#!/bin/bash\n{}\ncd '/Users/me/My Project' && exec /opt/x/claude --resume abc-123\n", emaki_core::terminal::UNSET_LINE));
    // The script really clears an inherited session mark, on this machine's bash.
    #[cfg(unix)]
    {
        let probe = script("/", &["/usr/bin/env".to_string()]);
        let probe_path = emaki_core::paths::run_dir().join("probe.sh");
        fs::create_dir_all(probe_path.parent().unwrap()).unwrap();
        fs::write(&probe_path, probe).unwrap();
        let out = std::process::Command::new("/bin/bash")
            .arg(&probe_path)
            .env("CLAUDE_CODE_CHILD_SESSION", "1")
            .env("CLAUDECODE", "1")
            .env("CLAUDE_CONFIG_DIR", "/keep")
            .env("EMAKI_DISABLE", "1")
            .output()
            .unwrap();
        let env = String::from_utf8_lossy(&out.stdout);
        assert!(env.contains("CLAUDE_CONFIG_DIR=/keep"), "{env}");
        assert!(!env.contains("CLAUDE_CODE_CHILD_SESSION"), "{env}");
        assert!(!env.contains("CLAUDECODE="), "{env}");
        assert!(!env.contains("EMAKI_DISABLE"), "{env}");
    }

    let path = write_script("abc-123", "/Users/me/My Project", &argv).unwrap();
    assert_eq!(path, script_path("abc-123"));
    assert!(path.starts_with(emaki_core::paths::run_dir()));
    assert_eq!(path.extension().unwrap(), "command");
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o111, 0);
    }
}

/// The Antigravity CLI comes back to its input by tab stops, and a card
/// made of part of a screen says which rows it kept.
#[test]
fn the_cursor_moves_by_tab_stops() {
    let caret = |bytes: &str| {
        let mut parser = vt100::Parser::new(4, 80, 0);
        parser.process(bytes.as_bytes());
        parser.screen().cursor_position().1
    };
    assert_eq!(caret("> \u{4f60}\u{597d}ab\x1b[9G\x1b[62C\x1b[8Z"), 8);
    assert_eq!(caret("abc\x1b[Z"), 0);
    assert_eq!(caret("12345678\x1b[Z"), 0);
    assert_eq!(caret("abc\x1b[2I"), 16);
    assert_eq!(caret("abc\x1b[999Z"), 0);

    let rows = emaki_core::pty::rows_after(b"\r\none\r\n\r\n\r\ntwo", 8, 20);
    assert_eq!(emaki_core::pty::panel_kept(&rows), [1, 2, 4]);
}

/// The hidden terminal's screen, written out, is what the screen readers
/// take: the mode's footer, an empty prompt, a suggestion in dim, the
/// working line with its color, and a picker cut out for the card.
#[test]
fn hidden_terminal_screen_feeds_the_readers() {
    use emaki_core::{driver, pty};
    let rule = "─".repeat(40);
    let idle = format!("\x1b[38;2;215;119;87m✻\x1b[0m Worked for 2s\r\n{rule}\r\n❯\u{a0}\x1b[2mrun the tests\x1b[0m\r\n{rule}\r\n  ⏵⏵ accept edits on (shift+tab to cycle)");
    let styled = pty::styled(&pty::rows_after(idle.as_bytes(), 12, 60));
    assert_eq!(driver::suggestion_on_screen(&styled).as_deref(), Some("run the tests"));
    assert_eq!(driver::prompt_on_screen(&styled), Some(true));
    assert_eq!(driver::working_on_screen(&styled), None);
    let modes = vec![emaki_core::options::Choice { key: "acceptEdits".into(), label: "Accept edits".into(), ..Default::default() }];
    assert_eq!(driver::mode_on_screen(&pty::plain(&pty::rows_after(idle.as_bytes(), 12, 60)), &modes).as_deref(), Some("acceptEdits"));

    // A session with a name of its own has it on the rule over the prompt.
    let named = format!("{} My session ─\r\n❯\u{a0}\x1b[2mrun the tests\x1b[0m\r\n{rule}\r\n  ⏵⏵ auto mode on", "─".repeat(30));
    let styled_named = pty::styled(&pty::rows_after(named.as_bytes(), 8, 60));
    assert_eq!(driver::prompt_on_screen(&styled_named), Some(true));
    assert_eq!(driver::suggestion_on_screen(&styled_named).as_deref(), Some("run the tests"));

    let typed = format!("{rule}\r\n❯ half a thought\r\n{rule}");
    assert_eq!(driver::prompt_on_screen(&pty::styled(&pty::rows_after(typed.as_bytes(), 8, 60))), Some(false));

    let busy = format!("\x1b[38;2;215;119;87m✳ Brewing…\x1b[0m \x1b[38;2;153;153;153m(3s)\x1b[0m\r\n{rule}\r\n❯ \r\n{rule}");
    let w = driver::working_on_screen(&pty::styled(&pty::rows_after(busy.as_bytes(), 8, 60))).expect("the working line");
    assert_eq!((w.verb.as_str(), w.color), ("Brewing…", Some(0xd77757)));

    // A picker opens under a line of "▔": the card shows it alone.
    let picker = format!("❯ earlier words\r\n\r\n\r\n{}\r\n   Effort\r\n\r\n\r\n   low  medium  high\r\n", "▔".repeat(40));
    let rows = pty::panel_rows(pty::rows_after(picker.as_bytes(), 12, 60));
    assert_eq!(pty::plain(&rows), "   Effort\n\n   low  medium  high");
    // No picker: a dialog is not the prompt.
    assert_eq!(driver::prompt_on_screen(&pty::styled(&pty::rows_after(picker.as_bytes(), 12, 60))), None);
}

/// A click on the hidden terminal's card becomes the keys that do the
/// same in Claude Code's pickers.
#[test]
fn hidden_terminal_clicks_become_keys() {
    use emaki_core::pty;
    let at = |screen: &str, word: &str| -> Option<Vec<u8>> {
        let rows = pty::rows_after(screen.replace('\n', "\r\n").as_bytes(), 16, 100);
        let lines: Vec<String> = pty::plain(&rows).lines().map(str::to_string).collect();
        let said = |h: &pty::Hit| lines[h.row].chars().skip(h.start).take(h.end - h.start).collect::<String>();
        let hits = pty::hits(&rows);
        // A level is its whole word ("high" is not "xhigh"); a row or a hint is found by a part of it.
        if matches!(word, "low" | "high" | "max") {
            return hits.into_iter().find(|h| said(h) == word).map(|h| h.keys);
        }
        hits.into_iter().find(|h| said(h).contains(word)).map(|h| h.keys)
    };
    let effort = "   Effort\n\n      Faster                Smarter\n      ───────────────▲─────────────      Ultracode  off\n      low  medium  high  xhigh  max      Tab to toggle\n\n   ←/→ to adjust · Enter to confirm · s for this session only · Esc to cancel";
    assert_eq!(at(effort, "low"), Some(b"\x1b[D\x1b[D\r".to_vec()));
    assert_eq!(at(effort, "max"), Some(b"\x1b[C\x1b[C\r".to_vec()));
    assert_eq!(at(effort, "high"), Some(b"\r".to_vec()));
    assert_eq!(at(effort, "Tab to toggle"), Some(b"\t".to_vec()));
    assert_eq!(at(effort, "Enter to confirm"), Some(b"\r".to_vec()));
    assert_eq!(at(effort, "session only"), Some(b"s".to_vec()));
    assert_eq!(at(effort, "Esc to cancel"), Some(b"\x1b".to_vec()));
    assert_eq!(at(effort, "adjust"), None);
    assert_eq!(at(effort, "Ultracode"), None);

    // "Type something" is gone to and not confirmed: it is a field.
    let ask = "   Which fruit?\n\n   ❯ 1. Apple\n     2. Banana\n     3. Type something.\n";
    assert_eq!(at(ask, "Banana"), Some(b"\x1b[B\r".to_vec()));
    assert_eq!(at(ask, "Type something"), Some(b"\x1b[B\x1b[B".to_vec()));

    // Choices with no numbers, as the question about a folder to trust
    // has them: arrows from the pointed one, and Return.
    let trust = " Accessing workspace:\n\n /Users/a/b\n\n Security guide\n\n ❯ No, exit\n   Yes, I trust this folder\n\n Enter to confirm · Esc to cancel\n";
    assert_eq!(at(trust, "Yes, I trust"), Some(b"\x1b[B\r".to_vec()));
    assert_eq!(at(trust, "No, exit"), Some(b"\r".to_vec()));
    assert_eq!(at(trust, "Security guide"), None);
    assert_eq!(at(trust, "Esc to cancel"), Some(b"\x1b".to_vec()));

    let model = "   Select model\n\n     1.  Default (recommended)  Opus 5.5 · Best for everyday tasks\n   ❯ 2.  Opus 5.5 ✔             For complex work\n     3.  Fable 5.1              For your toughest challenges\n   ↓ 4.  Sonnet 5.5             Most efficient\n\n   Enter to set as default · s to use this session only · Esc to cancel";
    assert_eq!(at(model, "Default"), Some(b"\x1b[A\r".to_vec()));
    assert_eq!(at(model, "Sonnet"), Some(b"\x1b[B\x1b[B\r".to_vec()));
    assert_eq!(at(model, "Opus 5.5 ✔"), Some(b"\r".to_vec()));
    assert_eq!(at(model, "use this session"), Some(b"s".to_vec()));
}

/// `/rename` writes the name as a `custom-title` row and again as an
/// `agent-name` row; it is the title, over any the agent wrote.
#[test]
fn a_name_the_person_gave_is_the_title() {
    use emaki_core::transcript::pick_title;
    let rows = vec![
        json!({"type": "ai-title", "aiTitle": "Embed terminal session headless"}),
        json!({"type": "custom-title", "customTitle": "v0.1.6 - Headless terminal session"}),
        json!({"type": "agent-name", "agentName": "v0.1.6 - Headless terminal session"}),
        json!({"type": "ai-title", "aiTitle": "Something the agent wrote later"}),
    ];
    assert_eq!(pick_title(&rows), "v0.1.6 - Headless terminal session");
    assert_eq!(pick_title(&rows[..1]), "Embed terminal session headless");
}

/// A name asked for is the session's once its transcript says it, and
/// gives way to a name the transcript took from elsewhere meanwhile.
#[test]
fn a_name_asked_for_lands_or_is_overruled() {
    use emaki_core::transcript::{custom_title, naming, Naming};
    let rows = vec![json!({"type": "ai-title", "aiTitle": "Written by the agent"})];
    assert_eq!(custom_title(&rows), "");
    assert_eq!(naming("", "", "Mine"), Naming::Waiting);
    assert_eq!(naming("Old", "Old", "Mine"), Naming::Waiting);
    assert_eq!(naming("Mine", "Old", "Mine"), Naming::Landed);
    assert_eq!(naming("Typed in a terminal", "Old", "Mine"), Naming::Overruled);
    // The old name's row out of the index's reach is not a new name.
    assert_eq!(naming("", "Old", "Mine"), Naming::Waiting);
    // Back to the name it had: nothing to ask for.
    assert_eq!(naming("Old", "Old", "Old"), Naming::Landed);
}

/// `/clear` starts a new transcript and carries the session's name into
/// it. Until something is said there it is not a conversation.
#[test]
fn a_cleared_session_is_blank_until_something_is_said() {
    let _guard = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-blank");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("blank-1.jsonl");
    let mut rows = vec![
        json!({"type": "custom-title", "customTitle": "Named before", "sessionId": "blank-1"}),
        json!({"type": "agent-name", "agentName": "Named before", "sessionId": "blank-1"}),
        json!({"type": "user", "isMeta": true, "uuid": "u0", "cwd": "/tmp/blank", "message": {"role": "user", "content": "<local-command-caveat>x</local-command-caveat>"}}),
        json!({"type": "user", "uuid": "u1", "cwd": "/tmp/blank", "message": {"role": "user", "content": "<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>"}}),
        json!({"type": "system", "subtype": "local_command", "content": "<local-command-stdout></local-command-stdout>", "commandRun": {"command": "clear", "args": ""}}),
    ];
    let write = |rows: &[serde_json::Value]| {
        let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(&path, text).unwrap();
    };
    write(&rows);
    let r = emaki_core::transcript::peek(&path);
    assert!(r.blank);
    assert_eq!(r.title, "Named before");

    rows.push(json!({"type": "user", "uuid": "u2", "cwd": "/tmp/blank", "message": {"role": "user", "content": "hello"}}));
    write(&rows);
    assert!(!emaki_core::transcript::peek(&path).blank);

    // A skill is a prompt, though it is written as a command.
    rows.pop();
    rows.push(json!({"type": "user", "uuid": "u3", "cwd": "/tmp/blank", "message": {"role": "user", "content": "<command-name>/code-review</command-name>\n<command-args></command-args>"}}));
    write(&rows);
    assert!(!emaki_core::transcript::peek(&path).blank);
}

/// The session `/clear` began opens with `/clear`, as its terminal does:
/// the command is the first message, and the first prompt comes after it.
/// It was kept as a chip and drawn under that prompt, in the reply.
#[test]
fn a_command_before_the_first_prompt_comes_first() {
    let clear = || {
        vec![
            json!({"type": "custom-title", "customTitle": "Named before", "sessionId": "s1"}),
            json!({"type": "mode", "mode": "normal", "sessionId": "s1"}),
            json!({"type": "user", "isMeta": true, "uuid": "u0", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1", "message": {"role": "user", "content": "<local-command-caveat>x</local-command-caveat>"}}),
            json!({"type": "user", "uuid": "u1", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1", "message": {"role": "user", "content": "<command-name>/clear</command-name>\n            <command-message>clear</command-message>\n            <command-args></command-args>"}}),
            json!({"type": "system", "subtype": "local_command", "content": "<local-command-stdout></local-command-stdout>", "commandRun": {"command": "clear", "args": ""}, "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1"}),
        ]
    };
    let built = |rows: &[Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let notices = |r: &emaki_core::model::Round| r.items.iter().filter_map(|i| if let Item::Notice { text, .. } = i { Some(text.clone()) } else { None }).collect::<Vec<_>>();

    // Nothing said yet: the command alone, and nobody is waited on.
    let mut rows = clear();
    let s = built(&rows);
    assert_eq!(s.rounds.iter().map(|r| (r.prompt.as_str(), r.source)).collect::<Vec<_>>(), vec![("/clear", Source::Command)]);
    assert!(notices(&s.rounds[0]).is_empty(), "no chip repeating it");
    assert_ne!(turn_state(&rows, "").phase, Phase::Working);

    rows.push(user("hello", "2026-01-01T10:03:00Z"));
    rows.push(assistant(vec![json!({"type": "text", "text": "Hi."})], "end_turn", "2026-01-01T10:03:01Z"));
    let s = built(&rows);
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["/clear", "hello"]);
    assert!(notices(&s.rounds[1]).is_empty(), "the command is not said again under the prompt");
    assert_eq!(first_prompt_title(&rows, 72), "hello", "the session is not named after the command");

    // What a command before the first prompt set is said with it; one
    // run after a prompt is a chip in that prompt's round, as before.
    let mut rows = vec![
        json!({"type": "system", "subtype": "local_command", "content": "<command-name>/effort</command-name>\n<command-args>high</command-args>", "commandRun": {"command": "effort", "args": "high"}, "timestamp": "2026-01-01T10:00:00Z", "uuid": "c1", "sessionId": "s1"}),
        json!({"type": "system", "subtype": "local_command", "content": "<local-command-stdout>Set effort level to high: more thinking</local-command-stdout>", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1"}),
        user("go", "2026-01-01T10:01:00Z"),
    ];
    rows.push(user("<command-name>/rename</command-name>\n<command-args>x</command-args>", "2026-01-01T10:02:00Z"));
    let s = built(&rows);
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["/effort high", "go"]);
    assert_eq!(notices(&s.rounds[0]), vec!["High"]);
    assert_eq!(notices(&s.rounds[1]), vec!["/rename x"]);
}

/// Archived at the person's word, a session leaves its agent's folder
/// only once the archive's copy is the same, and is then listed as
/// archived. Deleted, it is named whole: the agent's files, the
/// archive's, and what was made from them.
#[test]
fn a_session_is_archived_now_and_named_whole_for_deleting() {
    let _guard = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-kept");
    let side = dir.join("keep-1").join("subagents");
    std::fs::create_dir_all(&side).unwrap();
    let path = dir.join("keep-1.jsonl");
    let rows = [
        json!({"type": "user", "uuid": "u1", "sessionId": "keep-1", "cwd": "/tmp/kept", "timestamp": "2026-01-01T10:00:00Z", "message": {"role": "user", "content": "hello"}}),
        json!({"type": "assistant", "uuid": "a1", "sessionId": "keep-1", "cwd": "/tmp/kept", "timestamp": "2026-01-01T10:00:01Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "Hi."}]}}),
    ];
    let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(&path, &text).unwrap();
    std::fs::write(side.join("agent-x.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    // Something of the session's the archive does not keep.
    std::fs::write(dir.join("keep-1").join("note.txt"), "mine").unwrap();

    let live = |id: &str| emaki_core::adapters::index_all(0, &[]).into_iter().find(|r| r.session_id == id);
    let r = live("keep-1").unwrap();
    assert!(!r.archived);

    // Named whole before anything is done: both copies and the folder.
    emaki_core::archive::archive_one(&r);
    let all = emaki_core::archive::everything_of(&r);
    assert!(all.contains(&path) && all.contains(&dir.join("keep-1")));
    assert!(all.iter().any(|p| emaki_core::archive::is_inside_archive(p) && p.extension().is_some_and(|e| e == "jsonl")));
    assert!(all.iter().all(|p| p.exists()));

    emaki_core::archive::release(&r).unwrap();
    assert!(!path.exists(), "the agent's copy is let go");
    assert!(!side.exists(), "and its sidecars");
    assert_eq!(std::fs::read_to_string(dir.join("keep-1").join("note.txt")).unwrap(), "mine", "what the archive does not keep stays");
    let kept = live("keep-1").unwrap();
    assert!(kept.archived);
    assert_eq!(std::fs::read_to_string(&kept.path).unwrap(), text, "the archive's copy is the session, byte for byte");
    assert!(kept.path.with_extension("").join("subagents").join("agent-x.jsonl").is_file());
    emaki_core::archive::release(&kept).unwrap();
    assert!(kept.path.is_file(), "archiving an archived session does nothing");

    // Archived, it is named by the archive's files alone.
    let all = emaki_core::archive::everything_of(&kept);
    assert!(all.contains(&kept.path) && all.iter().all(|p| emaki_core::archive::is_inside_archive(p)));
    // A session with no id names nobody's uploads.
    std::fs::create_dir_all(emaki_core::paths::uploads_dir("")).unwrap();
    let nobody = emaki_core::transcript::SessionRef::default();
    assert!(emaki_core::archive::everything_of(&nobody).is_empty());
}

/// What the model says of its progress between tool calls is written as
/// a `thinking` block whose signature names it a narration. It is part
/// of the reply, as in the terminal, and not a thought to be unfolded.
#[test]
fn a_narration_is_part_of_the_reply() {
    // The first bytes of the two kinds of signature, as Claude Code 2.1.296 writes them.
    let narration = "CAQSuwYKEQgSGAI4AUIJbmFycmF0aW9uEgyuMP9glm1435/MykwaDEaTvGgMldpvRFYvMCIwTw8tOwPB";
    let thinking = "CAQSsgYKEAgSGAI4AUIIdGhpbmtpbmcSDNJTn0VznoPLV9/rCBoMOR1U/4BeZFzTkC6IIjDLJNsaxdcm";
    let rows = vec![
        user("go", "2026-01-01T10:00:00Z"),
        assistant(vec![json!({"type": "thinking", "thinking": "", "signature": thinking})], "", "2026-01-01T10:00:01Z"),
        assistant(vec![json!({"type": "thinking", "thinking": "Found the cause; fixing it now.", "signature": narration})], "", "2026-01-01T10:00:02Z"),
        assistant(vec![json!({"type": "thinking", "thinking": "A thought of the old kind.", "signature": thinking})], "", "2026-01-01T10:00:03Z"),
        assistant(vec![json!({"type": "thinking", "thinking": "One with no signature.", "signature": ""})], "", "2026-01-01T10:00:04Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let kinds: Vec<(&str, &str)> = s.rounds[0].items.iter().filter_map(|i| match i {
        Item::Text { md, .. } => Some(("text", md.as_str())),
        Item::Thinking { md, .. } => Some(("thought", md.as_str())),
        _ => None,
    }).collect();
    assert_eq!(kinds, vec![("text", "Found the cause; fixing it now."), ("thought", "A thought of the old kind."), ("thought", "One with no signature.")]);
}

/// A running command is said in the agent's own words for it, as the
/// terminal sets them over the command, and only while it runs.
#[test]
fn a_running_call_says_what_it_is_for() {
    let call = json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "grep -n one two", "description": "Finding how the rows are drawn"}});
    let mut rows = vec![user("go", "2026-01-01T10:00:00Z"), assistant(vec![call], "tool_use", "2026-01-01T10:00:01Z")];
    assert_eq!(turn_state(&rows, "").activity, "Finding how the rows are drawn");
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let said = |s: &emaki_core::model::Session| s.rounds[0].items.iter().find_map(|i| i.as_tool()).map(|c| (c.saying(), c.subject.clone())).unwrap();
    assert_eq!(said(&s), (Some("Finding how the rows are drawn".to_string()), "grep -n one two".to_string()));

    rows.push(row(json!({"type": "user", "uuid": "r1", "timestamp": "2026-01-01T10:00:02Z", "sessionId": "s1", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}})));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(said(&s).0, None, "once it has run the card is the command again");
}

#[test]
fn a_scratch_folder_is_known_for_one() {
    use emaki_core::paths::is_temp_dir;
    assert!(is_temp_dir("/private/tmp/claude-501/-Users-x/scratchpad/spike-cwd"));
    assert!(is_temp_dir("/tmp/x") && is_temp_dir("/var/folders/ab/T/x") && is_temp_dir("/tmp"));
    assert!(is_temp_dir(&std::env::temp_dir().join("x").to_string_lossy()));
    assert!(!is_temp_dir("/Users/x/Documents/tmp/project") && !is_temp_dir("/tmpfiles/x") && !is_temp_dir(""));
    // A remote computer's, by its path there.
    assert!(is_temp_dir("ssh://mac-mini/private/tmp/claude-501/-Users-x/d203e7a7/file_change_decline"));
    assert!(is_temp_dir("ssh://mac-mini/var/folders/84/T/x") && !is_temp_dir("ssh://mac-mini/Users/x/tmp/project") && !is_temp_dir("ssh://mac-mini"));
}

/// A command started in the background runs until Claude Code's
/// notification for its id, which is in the queue the moment it exits.
#[test]
fn background_shells_start_and_end() {
    let start = |id: &str, call: &str| {
        json!({"type": "user", "uuid": format!("r-{id}"), "timestamp": "2026-10-06T03:37:44.000Z", "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call,
                "content": format!("Command running in background with ID: {id}. Output is being written to: /tmp/tasks/{id}.output. You will be notified when it completes.")}]},
            "toolUseResult": {"stdout": "", "backgroundTaskId": id}})
    };
    let call = |call: &str, cmd: &str, what: &str| {
        json!({"type": "assistant", "uuid": format!("a-{call}"), "timestamp": "2026-10-06T03:37:43.000Z", "sessionId": "s1",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": call, "name": "Bash", "input": {"command": cmd, "description": what, "run_in_background": true}}]}})
    };
    let rows = vec![
        json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-06T03:37:40.000Z", "sessionId": "s1", "message": {"role": "user", "content": "build it"}}),
        call("t1", "cargo build --release", "Build the release"),
        start("bg1", "t1"),
        call("t2", "sleep 600", "Wait"),
        start("bg2", "t2"),
        json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-10-06T03:39:15.000Z", "sessionId": "s1",
            "content": "<task-notification>\n<task-id>bg1</task-id>\n<status>completed</status>\n<summary>Background command \"Build the release\" completed (exit code 0)</summary>\n</task-notification>"}),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.shells.len(), 2);
    assert_eq!((s.shells[0].id.as_str(), s.shells[0].status.as_str(), s.shells[0].ended.as_str()), ("bg1", "completed", "2026-10-06T03:39:15.000Z"));
    assert_eq!(s.shells[0].description, "Build the release");
    assert_eq!(s.shells[0].output_path, "/tmp/tasks/bg1.output");
    assert!(s.shells[0].summary.contains("exit code 0"));
    assert_eq!((s.shells[1].command.as_str(), s.shells[1].ended.as_str()), ("sleep 600", ""));
}

/// The index's state says what is still running in the background, so a
/// session that waits on a command keeps the display on as one at work
/// does; the command's notification takes it off the list.
#[test]
fn turn_state_lists_background_work_until_it_ends() {
    let call = json!({"type": "assistant", "uuid": "a-t1", "timestamp": "2026-10-06T03:37:43.000Z", "sessionId": "s1",
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "gh run watch 1", "run_in_background": true}}]}});
    let start = json!({"type": "user", "uuid": "r-bg1", "timestamp": "2026-10-06T03:37:44.000Z", "sessionId": "s1",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "Command running in background with ID: bg1."}]},
        "toolUseResult": {"stdout": "", "backgroundTaskId": "bg1"}});
    let reply = json!({"type": "assistant", "uuid": "a2", "timestamp": "2026-10-06T03:37:50.000Z", "sessionId": "s1",
        "message": {"role": "assistant", "stop_reason": "end_turn", "content": [{"type": "text", "text": "Watching the run."}]}});
    let mut rows = vec![call, start, reply];
    let state = emaki_core::build::turn_state(&rows, "");
    assert_eq!(state.background, vec![emaki_core::model::Running { started: "2026-10-06T03:37:44.000Z".into(), timeout_ms: 0 }]);
    rows.push(json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-10-06T03:50:00.000Z", "sessionId": "s1",
        "content": "<task-notification>\n<task-id>bg1</task-id>\n<status>completed</status>\n<summary>done</summary>\n</task-notification>"}));
    assert!(emaki_core::build::turn_state(&rows, "").background.is_empty());
}

/// A monitor whose time ran out leaves only a notice like any of its events, with no status, so the rows never end it. Its time does: past it, the sidebar's dot and the toggles take it as over, as they did not, and a session whose turn was long over turned and kept the display on until the next.
#[test]
fn a_monitor_past_its_time_is_not_running() {
    let call = json!({"type": "assistant", "uuid": "a1", "timestamp": "2026-12-15T00:57:58.000Z", "sessionId": "s1",
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Monitor", "input": {"command": "until done; do sleep 2; done", "description": "the comparison finishing", "timeout_ms": 300000}}]}});
    let start = json!({"type": "user", "uuid": "u1", "timestamp": "2026-12-15T00:57:58.913Z", "sessionId": "s1",
        "toolUseResult": {"taskId": "bm1", "timeoutMs": 300000, "persistent": false},
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "Monitor started"}]}});
    let expired = json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-15T01:02:58.915Z", "sessionId": "s1",
        "content": "<task-notification>\n<task-id>bm1</task-id>\n<summary>Monitor event: \"the comparison finishing\"</summary>\n<event>[Monitor expired after 5m with no events delivered. Re-arm it if you still need the watch.]</event>\n</task-notification>"});
    let reply = json!({"type": "assistant", "uuid": "a2", "timestamp": "2026-12-15T01:48:27.075Z", "sessionId": "s1",
        "message": {"role": "assistant", "stop_reason": "end_turn", "content": [{"type": "text", "text": "Done."}]}});
    let state = emaki_core::build::turn_state(&[call, start, expired, reply], "");
    assert_eq!(state.background, vec![emaki_core::model::Running { started: "2026-12-15T00:57:58.913Z".into(), timeout_ms: 300000 }]);
    let at = |ts: &str| emaki_core::build::parse_ts(ts).unwrap().timestamp_millis() as f64 / 1000.;
    let agent = at("2026-12-14T12:34:42Z");
    assert!(state.background[0].runs_at(agent, at("2026-12-15T01:00:00Z")), "within its time");
    assert!(!state.background[0].runs_at(agent, at("2026-12-15T07:37:00Z")), "past its time");
    // A command has no time of its own: it runs while the agent that started it does, and not one started before that agent.
    let command = emaki_core::model::Running { started: "2026-12-15T00:57:58.913Z".into(), timeout_ms: 0 };
    assert!(command.runs_at(agent, at("2026-12-15T07:37:00Z")));
    assert!(!command.runs_at(at("2026-12-15T02:00:00Z"), at("2026-12-15T07:37:00Z")));
    assert!(command.runs_at(0., at("2026-12-15T07:37:00Z")), "no agent known");
}

/// The index reads what runs in the background over the whole file: a
/// command started before the tail it reads, with a long turn after it,
/// is still running, until its notification is written.
#[test]
fn the_index_keeps_background_work_started_before_its_tail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s1.jsonl");
    let start = json!({"type": "user", "uuid": "r-bg1", "timestamp": "2026-10-06T03:37:44.000Z", "sessionId": "s1",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "Command running in background with ID: bg1."}]},
        "toolUseResult": {"stdout": "", "backgroundTaskId": "bg1"}});
    let mut text = format!("{start}\n");
    let said = "x".repeat(2000);
    for i in 0..400 {
        let row = json!({"type": "assistant", "uuid": format!("a{i}"), "timestamp": "2026-10-06T03:40:00.000Z", "sessionId": "s1",
            "message": {"role": "assistant", "stop_reason": "end_turn", "content": [{"type": "text", "text": said}]}});
        text.push_str(&format!("{row}\n"));
    }
    std::fs::write(&path, &text).unwrap();
    assert_eq!(emaki_core::transcript::peek(&path).state.background, vec![emaki_core::model::Running { started: "2026-10-06T03:37:44.000Z".into(), timeout_ms: 0 }]);
    let end = json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-10-06T03:50:00.000Z", "sessionId": "s1",
        "content": "<task-notification>\n<task-id>bg1</task-id>\n<status>completed</status>\n<summary>done</summary>\n</task-notification>"});
    text.push_str(&format!("{end}\n"));
    std::fs::write(&path, &text).unwrap();
    assert!(emaki_core::transcript::peek(&path).state.background.is_empty());
}

/// A subagent launched without waiting for it is a background task too:
/// it starts at the `Agent` result that says `isAsync`, ends at the
/// notification for its id, and what it is on is the end of its own
/// transcript.
#[test]
fn background_agents_start_and_end() {
    let launch = |id: &str, call: &str| {
        json!({"type": "user", "uuid": format!("r-{id}"), "timestamp": "2026-10-07T02:27:40.000Z", "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": [{"type": "text", "text": "Async agent launched successfully."}]}]},
            "toolUseResult": {"isAsync": true, "status": "async_launched", "agentId": id, "description": "From the sidecar"}})
    };
    let call = |call: &str, what: &str| {
        json!({"type": "assistant", "uuid": format!("a-{call}"), "timestamp": "2026-10-07T02:27:39.000Z", "sessionId": "s1",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": call, "name": "Agent", "input": {"description": what, "subagent_type": "general-purpose", "prompt": "do it"}}]}})
    };
    let rows = vec![
        json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-07T02:27:30.000Z", "sessionId": "s1", "message": {"role": "user", "content": "split it"}}),
        call("t1", "Trim window doc"),
        launch("ag1", "t1"),
        call("t2", "Trim channels doc"),
        launch("ag2", "t2"),
        // A foreground agent has a result and no `isAsync`: not a task.
        json!({"type": "user", "uuid": "r-fg", "timestamp": "2026-10-07T02:28:00.000Z", "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t9", "content": "done"}]}, "toolUseResult": {"status": "completed", "agentId": "fg"}}),
        json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-10-07T02:29:48.000Z", "sessionId": "s1",
            "content": "<task-notification>\n<task-id>ag1</task-id>\n<status>completed</status>\n<summary>Agent \"Trim window doc\" finished</summary>\n</task-notification>"}),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.shells.len(), 2);
    assert!(s.shells.iter().all(|sh| sh.agent && sh.command == "general-purpose"));
    assert_eq!((s.shells[0].description.as_str(), s.shells[0].status.as_str()), ("Trim window doc", "completed"));
    assert_eq!((s.shells[1].description.as_str(), s.shells[1].ended.as_str()), ("Trim channels doc", ""));

    let dir = tempfile::tempdir().unwrap();
    let transcript = dir.path().join("s1.jsonl");
    let path = emaki_core::build::agent_transcript(transcript.to_str().unwrap(), "ag2");
    assert!(path.ends_with("s1/subagents/agent-ag2.jsonl"));
    assert_eq!(emaki_core::build::agent_step(&path), None);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let lines = [
        json!({"type": "assistant", "cwd": "/repo", "message": {"role": "assistant", "content": [{"type": "text", "text": "\nReading the raw file first.\nThen the doc."}]}}),
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "x", "content": "ok"}]}}),
    ];
    std::fs::write(&path, lines.iter().map(|l| l.to_string() + "\n").collect::<String>()).unwrap();
    assert_eq!(emaki_core::build::agent_step(&path).as_deref(), Some("Reading the raw file first."));
    let more = json!({"type": "assistant", "cwd": "/repo", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "x2", "name": "Read", "input": {"file_path": "/repo/docs/window.md"}}]}});
    std::fs::write(&path, lines.iter().chain([&more]).map(|l| l.to_string() + "\n").collect::<String>()).unwrap();
    let step = emaki_core::build::agent_step(&path).unwrap();
    assert!(step.starts_with("read") && step.contains("window.md"), "{step}");
}

/// "@" in the composer: the folder's files, what answers the words typed,
/// and which "@" in a message names something that is there.
#[test]
fn at_names_files_under_the_folder() {
    use emaki_core::files;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src/deep")).unwrap();
    std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
    for f in ["README.md", "src/main.rs", "src/deep/mainframe.rs", "my file.txt", "node_modules/x/main.js"] {
        std::fs::write(root.join(f), "x").unwrap();
    }
    let cwd = root.to_string_lossy().to_string();
    let all = files::list(&cwd);
    let paths: Vec<&str> = all.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains(&"src/") && paths.contains(&"src/deep/") && paths.contains(&"src/main.rs"));
    assert!(!paths.iter().any(|p| p.starts_with("node_modules")));
    let top: Vec<&str> = files::matches(&all, "", 20).iter().map(|e| e.path.as_str()).collect();
    assert_eq!(top, ["src/", "my file.txt", "README.md"]);
    let hit: Vec<&str> = files::matches(&all, "main", 20).iter().map(|e| e.path.as_str()).collect();
    assert_eq!(hit, ["src/main.rs", "src/deep/mainframe.rs"]);
    let inside: Vec<&str> = files::matches(&all, "src/", 20).iter().map(|e| e.path.as_str()).collect();
    assert_eq!(inside, ["src/deep/", "src/main.rs", "src/deep/mainframe.rs"]);
    assert_eq!(files::matches(&all, "smr", 20)[0].path, "src/main.rs");
    // A folder whose name is longer in small letters (İ is two bytes, i̇
    // three): the name is found in the small form at its own place.
    std::fs::create_dir_all(root.join("İİ")).unwrap();
    std::fs::write(root.join("İİ/日本.md"), "x").unwrap();
    let all = files::list(&cwd);
    assert_eq!(files::matches(&all, "日本", 20)[0].path, "İİ/日本.md");
    // A hidden folder is named, not gone into, and offered for words
    // that start with its dot; it is read when a path goes into it.
    std::fs::create_dir_all(root.join(".tool/inner")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::write(root.join(".tool/conf.toml"), "x").unwrap();
    let all = files::list(&cwd);
    let paths: Vec<&str> = all.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains(&".tool/") && paths.contains(&"empty/") && !paths.contains(&".tool/conf.toml"), "{paths:?}");
    assert_eq!(files::matches(&all, ".to", 20)[0].path, ".tool/");
    assert!(!files::matches(&all, "", 20).iter().any(|e| e.path.starts_with('.')));
    assert_eq!(files::unread_folder(&all, ".tool/co").as_deref(), Some(".tool/"));
    assert_eq!(files::unread_folder(&all, "src/ma"), None);
    let all = files::with(&all, files::folder(&cwd, ".tool/"));
    let inside: Vec<&str> = files::matches(&all, ".tool/", 20).iter().map(|e| e.path.as_str()).collect();
    assert_eq!(inside, [".tool/inner/", ".tool/conf.toml"]);
    assert_eq!(files::unread_folder(&all, ".tool/co"), None);

    let text = "see @src/main.rs. and (@README.md) not a@b.com or @nope, @\"my file.txt\"";
    let toks: Vec<String> = files::at_tokens(text).into_iter().map(|(_, _, p)| p).collect();
    assert_eq!(toks, ["src/main.rs.", "README.md)", "nope,", "my file.txt"]);
    assert_eq!(files::named(&cwd, "src/main.rs."), Some("src/main.rs"));
    assert_eq!(files::named(&cwd, "nope,"), None);
    assert_eq!(files::mark_mentions(text, &cwd), "see `@src/main.rs`. and (`@README.md`) not a@b.com or @nope, `@\"my file.txt\"`");
    // A remote computer's folder: its "@"s are looked for in its list,
    // never on this disk, where its path may be another folder or none.
    let far = emaki_core::remote::folder("far", "/nowhere/proj");
    let set = files::path_set(&all);
    assert!(files::is_there(&far, "src/main.rs", Some(&set)) && files::is_there(&far, "src/deep/", Some(&set)));
    assert!(!files::is_there(&far, "src/main.rs", None));
    assert!(!files::is_there(&far, "../src/main.rs", Some(&set)) && !files::is_there(&far, "nope", Some(&set)));
    assert_eq!(files::mark_mentions_by("see @src/main.rs. or @nope", |p| files::is_there(&far, p, Some(&set))), "see `@src/main.rs`. or @nope");
    assert_eq!(files::at_token_at("look at @src/ma", 15), Some((8, 15, "src/ma".to_string())));
    assert_eq!(files::at_token_at("mail a@b", 8), None);
    assert_eq!(files::at_token_at("(@RE", 4), Some((1, 4, "RE".to_string())));
    assert_eq!(files::written("my file.txt"), "@\"my file.txt\"");
}

/// "@" looks under the folder and nowhere else: not at the rest of the
/// repository the folder is in, and not through a link out of it.
#[test]
fn at_lists_nothing_outside_the_folder() {
    use emaki_core::files;
    let dir = tempfile::tempdir().unwrap();
    let (repo, outside) = (dir.path().join("repo"), dir.path().join("outside"));
    for d in [repo.join("inner/deep"), repo.join("other"), outside.clone()] {
        std::fs::create_dir_all(d).unwrap();
    }
    for f in [repo.join("top.txt"), repo.join("other/o.txt"), repo.join("inner/i.txt"), repo.join("inner/deep/d.txt"), outside.join("secret.txt")] {
        std::fs::write(f, "x").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, repo.join("inner/link")).unwrap();
    let paths = |folder: &std::path::Path| files::list(&folder.to_string_lossy()).into_iter().map(|e| e.path).collect::<Vec<_>>();

    // A folder of its own, not a repository: walked.
    let walked = paths(&repo.join("inner"));
    assert!(walked.contains(&"deep/d.txt".to_string()) && walked.contains(&"i.txt".to_string()), "{walked:?}");
    assert!(!walked.iter().any(|p| p.contains("secret") || p.contains("top") || p.contains("o.txt")), "{walked:?}");

    // The same folder inside a repository: git's list, still the folder's.
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let listed = paths(&repo.join("inner"));
    assert!(listed.contains(&"deep/d.txt".to_string()) && listed.contains(&"i.txt".to_string()), "{listed:?}");
    assert!(!listed.iter().any(|p| p.contains("secret") || p.contains("top") || p.contains("o.txt")), "{listed:?}");
}

#[test]
fn outline_says_what_was_asked_and_what_came_of_it() {
    let rows = vec![
        user("[Image #1] **fix** the `tabs` please\nthey blink", "2026-10-06T03:00:00.000Z"),
        assistant(vec![json!({"type": "text", "text": "Looking."})], "tool_use", "2026-10-06T03:00:01.000Z"),
        assistant(vec![json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}})], "tool_use", "2026-10-06T03:00:02.000Z"),
        tool_result("t1", "ok", "2026-10-06T03:00:03.000Z"),
        assistant(vec![json!({"type": "text", "text": "## Done\n\nThe tabs no longer blink, see [the note](https://x.y).\n\nMore."})], "end_turn", "2026-10-06T03:00:04.000Z"),
        user("and the sidebar?", "2026-10-06T03:01:00.000Z"),
        assistant(vec![json!({"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "ls"}})], "tool_use", "2026-10-06T03:01:02.000Z"),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    let o = emaki_core::outline::of(&s);
    assert_eq!(o.len(), 2);
    assert_eq!((o[0].round, o[0].title.as_str(), o[0].gist.as_str(), o[0].tools), (0, "fix the tabs please they blink", "Done", 1));
    assert_eq!((o[1].title.as_str(), o[1].gist.as_str()), ("and the sidebar?", "1 tool call"));
    assert_eq!(emaki_core::outline::first_line("```\ncode\n```\n---\n- see [the note](https://x.y) now"), "see the note now");
    // A round with a reply is put to a model with the agent's last words,
    // under a name made from both; a short message with none is its own
    // line; a long one is put to a model alone; a command never is.
    assert!(o[0].wants_summary() && o[0].reply.starts_with("## Done The tabs no longer blink") && o[0].key == emaki_core::outline::key_for(&o[0].prompt, &o[0].reply));
    assert!(!o[1].wants_summary() && o[1].key.is_empty());
    let long = "please look at the sidebar again, the two cards scroll together and I would like each to scroll by itself\nAttached file: /x/a.png";
    let rows = vec![user(long, "2026-10-06T03:00:00.000Z"), user("/compact", "2026-10-06T03:01:00.000Z")];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s2.jsonl", cwd_hint: "", nested: false });
    let o = emaki_core::outline::of(&s);
    assert!(o[0].wants_summary() && !o[0].prompt.contains("Attached file") && o[0].reply.is_empty() && o[0].key == emaki_core::outline::key_for(&o[0].prompt, ""));
    assert!(!o[1].wants_summary());
    // The child's reply: a line a message behind its number.
    let got = emaki_core::outline::parse_summaries("1: Fix sidebar scrolling\n\n2. \"Rename the tabs.\"", 3);
    assert_eq!(got, vec![Some("Fix sidebar scrolling".to_string()), Some("Rename the tabs".to_string()), None]);
    // A reply that answers the messages is no label at all, numbered
    // list in it or not.
    let answered = "I don't see any project files here. You can:\n1. Copy or clone your project files into the working directory, or\n2. Tell me where they are";
    assert_eq!(emaki_core::outline::parse_summaries(answered, 2), vec![None, None]);
    assert_eq!(emaki_core::outline::parse_summaries("1: Fix it\n2: **If you have code to review**, I can help with that", 2), vec![None, None]);
    assert_eq!(emaki_core::outline::parse_summaries("1: Fix it\n9: out of range", 2), vec![None, None]);
    assert_eq!(emaki_core::outline::parse_summaries("Please run /login", 2), vec![None, None]);
    let message = emaki_core::outline::summary_message(&[("one", "did it"), ("two", "")]);
    assert!(message.contains("<round n=\"1\"><asked>one</asked><reply>did it</reply></round>\n<round n=\"2\"><asked>two</asked></round>"));
}

#[test]
fn an_overview_is_a_summary_and_sections_built_on_the_last() {
    use emaki_core::outline::{parse_overview, Overview};
    // The first: every section, each starting at a round it was given.
    let first = parse_overview("Summary:\n- Fixed the find bar.\n- Then made summaries a choice.\n1: Find scroll fix\n4: Settings for summaries", None, 0, 6).unwrap();
    assert_eq!(first, Overview { covered: 6, summary: "Fixed the find bar.\nThen made summaries a choice.".into(), sections: vec![(0, "Find scroll fix".into()), (3, "Settings for summaries".into())], hidden: false });
    // An update keeps the sections before and adds those among the new
    // rounds; one that carries on the last adds none.
    let next = parse_overview("Summary: All of it, again.\n9: Release", Some(&first), 6, 10).unwrap();
    assert_eq!((next.covered, next.sections.len(), next.sections[2].clone()), (10, 3, (8, "Release".to_string())));
    let same = parse_overview("Summary: More of the same.", Some(&first), 6, 8).unwrap();
    assert_eq!((same.covered, same.sections), (8, first.sections.clone()));
    // One put away stays put away when brought up to date, and one shown, shown.
    let hidden = Overview { hidden: true, ..first.clone() };
    assert!(parse_overview("Summary: More.", Some(&hidden), 6, 8).unwrap().hidden);
    assert!(!same.hidden);
    // A section from before said again is left as it was; one past the
    // new rounds, out of order, too long, or no summary at all, and
    // nothing is taken.
    assert_eq!(parse_overview("Summary: x\nRound 4: Renamed\nRound 9: Release", Some(&first), 6, 10).unwrap().sections, next.sections);
    assert_eq!(parse_overview("Summary: x\n11: Past the end", Some(&first), 6, 10), None);
    assert_eq!(parse_overview("Summary: x\n3: B\n2: A", None, 0, 5), None);
    assert_eq!(parse_overview("Summary: x\n1: a title that runs on for far more words than any heading has", None, 0, 5), None);
    assert_eq!(parse_overview("1: Find scroll fix", None, 0, 5), None);
    assert_eq!(parse_overview("Please run /login", None, 0, 5), None);
    // Bullets a line; a paragraph from before the bullets, a sentence each.
    assert_eq!(emaki_core::outline::summary_bullets(&first.summary), vec!["Fixed the find bar.", "Then made summaries a choice."]);
    assert_eq!(emaki_core::outline::summary_bullets("Fixed v0.4.2. Then 1.5x faster. Done"), vec!["Fixed v0.4.2.", "Then 1.5x faster.", "Done"]);
}

#[test]
fn git_marks_files_and_the_folders_that_hold_them() {
    use emaki_core::git::{self, State};
    let dir = tempfile::tempdir().unwrap();
    // Not canonical on purpose: on macOS the temp folder is behind a symlink.
    let root = dir.path().to_path_buf();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    assert!(git::status(&root).is_none(), "a folder in no repository has no status");
    // No checkout by its own files: nothing to explain. One whose `.git`
    // git will not take says why, in git's words; a real one says nothing.
    assert_eq!(git::trouble(&root), None);
    std::fs::create_dir(root.join(".git")).unwrap();
    assert!(git::status(&root).is_none());
    assert!(git::trouble(&root).is_some_and(|t| t.words.contains("not a git repository") && t.fix.is_none()), "{:?}", git::trouble(&root));
    // A command is offered for the Xcode license alone: Apple's own
    // message on a Mac, and nothing that only mentions Xcode or a license.
    let apple = "You have not agreed to the Xcode license agreements. Please run 'sudo xcodebuild -license' from within a Terminal window to review and agree to the Xcode and Apple SDKs license.";
    assert!(git::xcode_license(true, apple));
    assert!(!git::xcode_license(false, apple));
    assert!(!git::xcode_license(true, "xcrun: error: invalid active developer path, missing xcrun"));
    assert!(!git::xcode_license(true, "detected dubious ownership in repository at '/x/license'"));
    std::fs::remove_dir(root.join(".git")).unwrap();
    run(&["init", "-q"]);
    assert_eq!(git::trouble(&root), None);
    assert_eq!(git::base_text(&root.join("nothing.txt")), None, "a file git does not have has nothing to compare with");
    std::fs::create_dir_all(root.join("src/deep")).unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("src/deep/a.rs"), "a").unwrap();
    std::fs::write(root.join("src/b.rs"), "b").unwrap();
    std::fs::write(root.join("docs/gone.md"), "x").unwrap();
    std::fs::write(root.join("same.txt"), "same").unwrap();
    std::fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "first"]);

    std::fs::write(root.join("src/deep/a.rs"), "changed").unwrap();
    std::fs::write(root.join("src/new.rs"), "new").unwrap();
    std::fs::create_dir_all(root.join("fresh/inner")).unwrap();
    std::fs::write(root.join("fresh/inner/f.txt"), "f").unwrap();
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::write(root.join("target/debug/bin"), "x").unwrap();
    std::fs::write(root.join("out.log"), "x").unwrap();
    std::fs::remove_file(root.join("docs/gone.md")).unwrap();
    std::fs::write(root.join("staged.txt"), "s").unwrap();
    run(&["add", "staged.txt"]);

    let st = git::status(&root).unwrap();
    let state = |p: &str, dir: bool| st.mark(&root.join(p), dir).map(|m| (m.state, m.folder));
    assert_eq!(state("src/deep/a.rs", false), Some((State::Modified, false)));
    assert_eq!(state("src/new.rs", false), Some((State::Untracked, false)));
    assert_eq!(state("staged.txt", false), Some((State::Added, false)));
    assert_eq!(state("src/b.rs", false), None);
    assert_eq!(state("same.txt", false), None);
    // A folder wears the most pressing thing under it: new before changed.
    assert_eq!(state("src/deep", true), Some((State::Modified, true)));
    assert_eq!(state("src", true), Some((State::Untracked, true)));
    // A file that is gone still marks the folder it was in.
    assert_eq!(state("docs", true), Some((State::Deleted, true)));
    // Git names an untracked or ignored folder once; what is inside takes its state.
    assert_eq!(state("fresh", true), Some((State::Untracked, true)));
    assert_eq!(state("fresh/inner", true), Some((State::Untracked, true)));
    assert_eq!(state("fresh/inner/f.txt", false), Some((State::Untracked, false)));
    assert_eq!(state("target", true), Some((State::Ignored, true)));
    assert_eq!(state("target/debug/bin", false), Some((State::Ignored, false)));
    assert_eq!(state("out.log", false), Some((State::Ignored, false)));
    assert_eq!(State::Ignored.letter(), None);
    assert_eq!(State::Untracked.letter(), Some("U"));

    // What a commit would be asked about: every file by itself, nothing ignored.
    let changed: Vec<String> = st.changed().iter().map(|(p, _)| p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/")).collect();
    assert_eq!(changed, ["docs/gone.md", "fresh/inner/f.txt", "src/deep/a.rs", "src/new.rs", "staged.txt"]);
    assert_eq!(st.changed_count(), 5);

    // A changed file against the last commit, a new one as all new lines.
    use emaki_core::git::Row;
    let d = git::diff(&root, &root.join("src/deep/a.rs"), State::Modified);
    assert_eq!((d.added, d.removed), (1, 1));
    assert_eq!(d.rows[1], Row::Changed { left: Some((1, "a".into())), right: Some((1, "changed".into())) });
    let d = git::diff(&root, &root.join("src/new.rs"), State::Untracked);
    assert_eq!(d.rows, [Row::Changed { left: None, right: Some((1, "new".into())) }]);
    let d = git::diff(&root, &root.join("docs/gone.md"), State::Deleted);
    assert_eq!(d.rows[1], Row::Changed { left: Some((1, "x".into())), right: None });
    let d = git::diff(&root, &root.join("staged.txt"), State::Added);
    assert_eq!((d.added, d.removed), (1, 0));

    // Lines taken out and the lines put in after them sit side by side.
    let d = git::parse_diff("diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -3,5 +3,6 @@ fn main() {\n keep\n-one\n-two\n+uno\n+dos\n+tres\n same\n-gone\n\\ No newline at end of file\n");
    assert_eq!(
        d.rows,
        [
            Row::Hunk("@@ -3,5 +3,6 @@ fn main() {".into()),
            Row::Same { old: 3, new: 3, text: "keep".into() },
            Row::Changed { left: Some((4, "one".into())), right: Some((4, "uno".into())) },
            Row::Changed { left: Some((5, "two".into())), right: Some((5, "dos".into())) },
            Row::Changed { left: None, right: Some((6, "tres".into())) },
            Row::Same { old: 6, new: 7, text: "same".into() },
            Row::Changed { left: Some((7, "gone".into())), right: None },
        ]
    );
    // On a changed line, what stands between the start and the end it has
    // in common with the line beside it, by byte, one span a side; only in
    // a run with as many lines taken out as put in.
    // Two taken out and three put in: none marked.
    assert!(d.words.is_empty());
    let d = git::parse_diff("@@ -1,3 +1,3 @@\n keep\n-the old line\n-two\n+the new line\n+dos\n");
    assert_eq!((d.words.get(&2), d.words.get(&3)), (Some(&[vec![4..7], vec![4..7]]), Some(&[vec![0..3], vec![0..3]])));
    assert_eq!(git::word_changes("let a = foo(1, 2);", "let a = bar(1, 2);"), Some([vec![8..11], vec![8..11]]));
    assert_eq!(git::word_changes("keep this, drop that", "keep this."), Some([vec![9..20], vec![9..10]]));
    assert_eq!(git::word_changes("is open: the end. A new", "is open. A new"), Some([vec![7..16], vec![]]));
    assert_eq!(git::word_changes("same", "same"), None);
    let d = git::parse_diff("@@ -1,2 +1,3 @@\n-the old line\n+the new line\n+more\n");
    assert!(d.words.is_empty());
    assert!(git::parse_diff("diff --git a/p.png b/p.png\nBinary files a/p.png and b/p.png differ\n").binary);

    // A rename is followed by the path it came from, which is not an entry.
    let st = git::parse(std::path::Path::new("/r"), "R  new.txt\0old.txt\0 M old.txt\0UU both.txt\0");
    let at = |p: &str| st.mark(std::path::Path::new(p), false).map(|m| m.state);
    assert_eq!(at("/r/new.txt"), Some(State::Renamed));
    assert_eq!(at("/r/old.txt"), Some(State::Modified));
    assert_eq!(at("/r/both.txt"), Some(State::Conflict));
    assert_eq!(st.from(std::path::Path::new("/r/new.txt")), Some(std::path::Path::new("/r/old.txt")));
    // A rename edited after it was staged is still the rename, and so is
    // one git pairs in the work tree; a copy is a copy.
    let st = git::parse(std::path::Path::new("/r"), "RM docs/optimize.md\0docs/performance.md\0 R b.txt\0a.txt\0C  c.txt\0a.txt\0");
    let at = |p: &str| st.mark(std::path::Path::new(p), false).map(|m| m.state);
    assert_eq!((at("/r/docs/optimize.md"), at("/r/b.txt"), at("/r/c.txt")), (Some(State::Renamed), Some(State::Renamed), Some(State::Copied)));
    assert_eq!(st.from(std::path::Path::new("/r/docs/optimize.md")), Some(std::path::Path::new("/r/docs/performance.md")));
    assert_eq!(st.changed().len(), 3, "one entry a rename");
}

#[test]
fn git_changes_list_as_github_desktop_lists_them() {
    use emaki_core::git::{self, Lines, Row, State};
    use std::path::Path;
    let _home = isolated();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let lines = |n: usize, word: &str| (1..=n).map(|i| format!("{word} {i}\n")).collect::<String>();
    run(&["init", "-q", "-b", "main"]);
    // `git::commit` runs git as the person has it: a name to commit under
    // and no signing, in the repository itself, whatever this machine is set to.
    for (k, v) in [("core.autocrlf", "false"), ("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")] {
        run(&["config", k, v]);
    }
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/performance.md"), lines(100, "perf")).unwrap();
    std::fs::write(root.join("a.txt"), lines(40, "a")).unwrap();
    std::fs::write(root.join("gone.txt"), "one\ntwo\n").unwrap();
    std::fs::write(root.join("with space.txt"), "x\n").unwrap();
    std::fs::write(root.join("naïve 名前.txt"), "x\n").unwrap();
    std::fs::write(root.join("run.sh"), "echo hi\n").unwrap();
    std::fs::write(root.join("bin.dat"), b"\x00\x01\x02 bytes").unwrap();
    std::fs::write(root.join("endings.txt"), "one\ntwo\n").unwrap();
    std::fs::write(root.join("spaces.txt"), "let a = 1;\n").unwrap();
    std::fs::write(root.join("kind.txt"), "a file\n").unwrap();
    std::fs::write(root.join("conflict.txt"), "base\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "first"]);

    // Renamed through git, then a few words changed: one row, from the
    // old path, and only the changed line.
    run(&["mv", "docs/performance.md", "docs/optimize.md"]);
    std::fs::write(root.join("docs/optimize.md"), lines(100, "perf").replace("perf 3\n", "optimize 3\n")).unwrap();
    // Renamed in the work tree, not through git, and edited.
    std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
    std::fs::write(root.join("b.txt"), lines(40, "a").replace("a 20\n", "b 20\n")).unwrap();
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    std::fs::create_dir_all(root.join("fresh/inner")).unwrap();
    std::fs::write(root.join("fresh/inner/new.txt"), "new\n").unwrap();
    std::fs::write(root.join("with space.txt"), "y\n").unwrap();
    std::fs::write(root.join("naïve 名前.txt"), "y\n").unwrap();
    std::fs::write(root.join("bin.dat"), b"\x00\x09\x08 other bytes").unwrap();
    std::fs::write(root.join("endings.txt"), "one\r\ntwo\r\n").unwrap();
    std::fs::write(root.join("spaces.txt"), "let  a = 1;   \n").unwrap();

    let st = git::status(&root).unwrap();
    let rel = |p: &Path| p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
    let changed: Vec<(String, State)> = st.changed().iter().map(|(p, s)| (rel(p), *s)).collect();
    let names: Vec<&str> = changed.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(names, ["b.txt", "bin.dat", "docs/optimize.md", "endings.txt", "fresh/inner/new.txt", "gone.txt", "naïve 名前.txt", "spaces.txt", "with space.txt"], "the old paths are not rows of their own, and a new folder's file is listed by itself");
    let state = |p: &str| changed.iter().find(|(q, _)| q == p).map(|(_, s)| *s);
    assert_eq!((state("docs/optimize.md"), state("b.txt"), state("gone.txt"), state("fresh/inner/new.txt")), (Some(State::Renamed), Some(State::Renamed), Some(State::Deleted), Some(State::Untracked)));
    assert_eq!((state("with space.txt"), state("naïve 名前.txt")), (Some(State::Modified), Some(State::Modified)), "names are as they are, not quoted");
    assert_eq!(st.from(&root.join("docs/optimize.md")), Some(root.join("docs/performance.md").as_path()));
    assert_eq!(st.from(&root.join("b.txt")), Some(root.join("a.txt").as_path()));
    // The person's index is as it was: the work tree's rename is only seen.
    let said = std::process::Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain=v1"]).output().unwrap();
    let said = String::from_utf8_lossy(&said.stdout);
    assert!(said.contains(" D a.txt") && said.contains("?? b.txt"), "{said}");
    assert!(!std::fs::read_dir(root.join(".git")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("emaki-index")), "the spare index is gone");

    // Each rename's lines are only those that changed.
    let d = git::diff_in(&root, &root.join("docs/optimize.md"), State::Renamed, st.from(&root.join("docs/optimize.md")), Lines::default());
    assert!(matches!(&d.rows[0], Row::Hunk(h) if h.starts_with("@@ -1,6 +1,6 @@")), "{:?}", d.rows.first());
    assert_eq!((d.added, d.removed), (1, 1));
    let d = git::diff_in(&root, &root.join("b.txt"), State::Renamed, st.from(&root.join("b.txt")), Lines::default());
    assert_eq!((d.added, d.removed), (1, 1), "{:?}", d.rows);
    // Gone: every line taken out. Spaces and other letters in a name.
    let d = git::diff(&root, &root.join("gone.txt"), State::Deleted);
    assert_eq!((d.added, d.removed), (0, 2));
    let d = git::diff(&root, &root.join("naïve 名前.txt"), State::Modified);
    assert_eq!(d.rows[1], Row::Changed { left: Some((1, "x".into())), right: Some((1, "y".into())) });
    assert_eq!(git::diff(&root, &root.join("with space.txt"), State::Modified).added, 1);
    assert!(git::diff(&root, &root.join("bin.dat"), State::Modified).binary, "a binary file has no lines");
    let d = git::diff(&root, &root.join("endings.txt"), State::Modified);
    assert_eq!((d.endings, d.whitespace), (Some(["LF", "CRLF"]), false));
    let d = git::diff(&root, &root.join("spaces.txt"), State::Modified);
    assert!(d.whitespace && d.endings.is_none());
    assert!(!git::diff(&root, &root.join("with space.txt"), State::Modified).whitespace);

    // Committing the work tree's rename takes both paths: the history
    // then has it as one rename, from the old path.
    git::commit(&root, "move a", "", Some(&[root.join("b.txt"), root.join("a.txt")])).unwrap();
    let log = git::log(&root, 1);
    let files = git::commit_files(&root, &log[0].sha);
    assert_eq!(files, vec![git::CommitFile { path: "b.txt".into(), state: State::Renamed, from: Some("a.txt".into()) }]);
    let d = git::commit_diff_in(&root, &log[0].sha, "b.txt", Some("a.txt"), Lines::default());
    assert_eq!((d.added, d.removed), (1, 1));
    git::commit(&root, "the rest", "", None).unwrap();
    let files = git::commit_files(&root, &git::log(&root, 1)[0].sha);
    assert!(files.contains(&git::CommitFile { path: "docs/optimize.md".into(), state: State::Renamed, from: Some("docs/performance.md".into()) }), "{files:?}");

    // A rename taken back is taken back whole: the old file is back, and
    // the new one is left for the trash.
    std::fs::rename(root.join("b.txt"), root.join("c.txt")).unwrap();
    let st = git::status(&root).unwrap();
    assert_eq!(st.from(&root.join("c.txt")), Some(root.join("b.txt").as_path()));
    assert_eq!(git::discard(&root, &root.join("c.txt"), st.from(&root.join("c.txt"))), Ok(git::Discarded::New));
    assert!(root.join("b.txt").is_file());
    std::fs::remove_file(root.join("c.txt")).unwrap();

    // A copy, where git is set to find them.
    run(&["config", "status.renames", "copies"]);
    std::fs::copy(root.join("b.txt"), root.join("copy.txt")).unwrap();
    std::fs::write(root.join("b.txt"), lines(40, "a").replace("a 20\n", "b 20\n").replace("a 1\n", "z 1\n")).unwrap();
    run(&["add", "-A"]);
    let st = git::status(&root).unwrap();
    assert_eq!(st.mark(&root.join("copy.txt"), false).map(|m| m.state), Some(State::Copied));
    assert_eq!(st.from(&root.join("copy.txt")), Some(root.join("b.txt").as_path()));
    let d = git::diff_in(&root, &root.join("copy.txt"), State::Copied, st.from(&root.join("copy.txt")), Lines::default());
    assert_eq!((d.added, d.removed, d.rows.len()), (0, 0, 0), "a copy as it was has no lines changed");
    git::commit(&root, "copy", "", None).unwrap();
    run(&["config", "status.renames", "true"]);

    // The mode, and the kind: a file made a symbolic link.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let d = git::diff(&root, &root.join("run.sh"), State::Modified);
        assert_eq!(d.modes, Some(["100644".to_string(), "100755".to_string()]));
        assert!(d.rows.is_empty());
        std::fs::remove_file(root.join("kind.txt")).unwrap();
        std::os::unix::fs::symlink("run.sh", root.join("kind.txt")).unwrap();
        let st = git::status(&root).unwrap();
        assert_eq!(st.mark(&root.join("kind.txt"), false).map(|m| m.state), Some(State::TypeChanged));
        let d = git::diff(&root, &root.join("kind.txt"), State::TypeChanged);
        assert_eq!(d.modes, Some(["100644".to_string(), "120000".to_string()]));
        assert_eq!((d.added, d.removed), (1, 1), "{:?}", d.rows);
        git::commit(&root, "modes", "", None).unwrap();
    }

    // A repository inside, not yet a submodule: listed, at its commit.
    std::fs::create_dir_all(root.join("nested")).unwrap();
    let nested = root.join("nested");
    let in_nested = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&nested).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success());
    in_nested(&["init", "-q"]);
    std::fs::write(nested.join("n.txt"), "n").unwrap();
    in_nested(&["add", "."]);
    in_nested(&["commit", "-q", "-m", "n"]);
    let st = git::status(&root).unwrap();
    assert!(st.changed().iter().any(|(p, s)| *p == nested && *s == State::Untracked));
    let d = git::diff(&root, &nested, State::Untracked);
    assert!(d.submodule.as_ref().is_some_and(|s| s.from.is_none() && s.to.as_ref().is_some_and(|t| t.len() == 40)), "{:?}", d.submodule);
    std::fs::remove_dir_all(&nested).unwrap();
    // A submodule's lines are its commit.
    let d = git::parse_diff("diff --git a/sub b/sub\nindex 1111111..2222222 160000\n--- a/sub\n+++ b/sub\n@@ -1 +1 @@\n-Subproject commit 1111111111111111111111111111111111111111\n+Subproject commit 2222222222222222222222222222222222222222-dirty\n");
    assert_eq!(d.submodule, Some(git::Submodule { from: Some("1".repeat(40)), to: Some("2".repeat(40)), dirty: true }));

    // A long new file is cut, and all of it read when asked.
    std::fs::write(root.join("long.txt"), lines(6000, "l")).unwrap();
    let d = git::diff(&root, &root.join("long.txt"), State::Untracked);
    assert!(d.cut && d.rows.len() == 5000);
    let d = git::diff_in(&root, &root.join("long.txt"), State::Untracked, None, Lines { whole: false, all: true });
    assert!(!d.cut && d.rows.len() == 6000);
    std::fs::remove_file(root.join("long.txt")).unwrap();

    // A conflict: marked, its markers counted, and not committed while
    // they are in it.
    run(&["checkout", "-q", "-b", "theirs"]);
    std::fs::write(root.join("conflict.txt"), "theirs\n").unwrap();
    run(&["commit", "-q", "-am", "theirs"]);
    run(&["checkout", "-q", "main"]);
    std::fs::write(root.join("conflict.txt"), "ours\n").unwrap();
    run(&["commit", "-q", "-am", "ours"]);
    let merged = std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "theirs"]).output().unwrap();
    assert!(!merged.status.success());
    let st = git::status(&root).unwrap();
    assert_eq!(st.mark(&root.join("conflict.txt"), false).map(|m| m.state), Some(State::Conflict));
    assert_eq!(git::diff(&root, &root.join("conflict.txt"), State::Conflict).conflicts, Some(1));
    assert!(git::commit(&root, "merge", "", None).is_err_and(|why| why.contains("conflict.txt")));
    std::fs::write(root.join("conflict.txt"), "both\n").unwrap();
    assert_eq!(git::diff(&root, &root.join("conflict.txt"), State::Conflict).conflicts, Some(0));
    git::commit(&root, "merge", "", None).unwrap();
    assert!(git::status(&root).unwrap().changed().is_empty());
}

#[test]
fn a_folder_of_checkouts_shows_each_ones_changes() {
    use emaki_core::git::{self, State};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    for name in ["Beta", "alpha"] {
        let repo = root.join(name);
        std::fs::create_dir_all(&repo).unwrap();
        run(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "one").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-q", "-m", "first"]);
    }
    std::fs::create_dir_all(root.join("plain")).unwrap();
    std::fs::write(root.join("alpha/a.txt"), "two").unwrap();
    std::fs::write(root.join("Beta/new.txt"), "new").unwrap();
    // The folder is in no repository: its checkouts, by name, the plain
    // folder left out.
    assert!(git::status(&root).is_none());
    let repos = git::repos_under(&root);
    assert_eq!(repos, vec![root.join("alpha"), root.join("Beta")]);
    let mut all = git::Status::default();
    for repo in &repos {
        all.merge(git::status(repo).unwrap());
    }
    assert_eq!(all.changed(), vec![(root.join("Beta/new.txt"), State::Untracked), (root.join("alpha/a.txt"), State::Modified)]);
    assert_eq!(all.mark(&root.join("alpha"), true).map(|m| m.state), Some(State::Modified));
    // A checkout itself holds none.
    assert!(git::repos_under(&root.join("alpha")).is_empty());
}

#[test]
fn git_lists_branches_and_switches_between_them() {
    use emaki_core::git;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    assert!(git::branches(&root).is_none(), "a folder in no repository has no branches");
    let origin = root.join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    run(&origin, &["init", "-q"]);
    // Before the first commit the branch is there by name alone.
    let b = git::branches(&origin).unwrap();
    assert_eq!((b.current.as_deref(), b.head.as_str(), b.local.as_slice()), (Some("main"), "", &["main".to_string()][..]));
    std::fs::write(origin.join("a.txt"), "one").unwrap();
    run(&origin, &["add", "."]);
    run(&origin, &["commit", "-q", "-m", "first"]);
    run(&origin, &["branch", "theirs"]);

    let work = root.join("work");
    run(&root, &["clone", "-q", "origin", "work"]);
    run(&work, &["branch", "alpha"]);
    run(&work, &["branch", "zeta"]);
    let b = git::branches(&work).unwrap();
    assert_eq!(b.current.as_deref(), Some("main"));
    assert_eq!(b.default.as_deref(), Some("main"));
    // The default first, then by name; a remote's branch only when it is not here too.
    assert_eq!(b.local, ["main", "alpha", "zeta"]);
    assert_eq!(b.remote, ["theirs"]);
    assert_eq!(b.label(), "main");
    assert!(b.when["main"] > 1_600_000_000 && b.when.contains_key("theirs"));
    // By recency the branch committed to last comes straight after the
    // default one, whatever its name.
    run(&work, &["switch", "-q", "zeta"]);
    std::fs::write(work.join("z.txt"), "z").unwrap();
    run(&work, &["add", "."]);
    let later = std::process::Command::new("git").arg("-C").arg(&work).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "later"]).env("GIT_COMMITTER_DATE", "2030-01-01T00:00:00").output().unwrap();
    assert!(later.status.success());
    run(&work, &["switch", "-q", "main"]);
    let recent = git::branches(&work).unwrap().by_recency();
    assert_eq!((recent[0].0.as_str(), recent[1].0.as_str()), ("main", "zeta"));
    assert_eq!(recent.len(), 4);
    // Branches at one commit: the later name first, a number as a number.
    for name in ["v0.2.1-b", "v0.2.9-a", "v0.2.10-c"] {
        run(&work, &["branch", name, "main"]);
    }
    let recent: Vec<String> = git::branches(&work).unwrap().by_recency().into_iter().map(|(n, _)| n).filter(|n| n.starts_with('v')).collect();
    assert_eq!(recent, ["v0.2.10-c", "v0.2.9-a", "v0.2.1-b"]);
    for name in ["v0.2.1-b", "v0.2.9-a", "v0.2.10-c"] {
        run(&work, &["branch", "-D", name]);
    }
    // Made at different times, the one made later is first, whatever
    // the names say.
    for (name, date) in [("v9-older", "2001-01-01T00:00:00Z"), ("v1-newer", "2002-01-01T00:00:00Z")] {
        let made = std::process::Command::new("git").arg("-C").arg(&work).args(["-c", "user.name=t", "-c", "user.email=t@t", "branch", name, "main"]).env("GIT_COMMITTER_DATE", date).output().unwrap();
        assert!(made.status.success());
    }
    let recent: Vec<String> = git::branches(&work).unwrap().by_recency().into_iter().map(|(n, _)| n).filter(|n| n.starts_with('v')).collect();
    assert_eq!(recent, ["v1-newer", "v9-older"]);
    for name in ["v9-older", "v1-newer"] {
        run(&work, &["branch", "-D", name]);
    }

    git::switch(&work, "alpha").unwrap();
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("alpha"));
    // A branch only the remote has becomes a local one.
    git::switch(&work, "theirs").unwrap();
    let b = git::branches(&work).unwrap();
    assert_eq!(b.current.as_deref(), Some("theirs"));
    assert!(b.remote.is_empty() && b.local.contains(&"theirs".to_string()));
    git::create(&work, "fresh/idea").unwrap();
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("fresh/idea"));
    assert!(git::create(&work, "fresh/idea").is_err(), "a name already taken is refused");
    assert!(git::switch(&work, "no-such-branch").is_err());

    // A change the switch would write over is refused, in git's words, and kept.
    std::fs::write(work.join("a.txt"), "two").unwrap();
    run(&work, &["commit", "-q", "-am", "second"]);
    std::fs::write(work.join("a.txt"), "mine, not committed").unwrap();
    let why = git::switch(&work, "main").unwrap_err();
    assert!(why.contains("overwritten"), "{why}");
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "mine, not committed");
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("fresh/idea"));

    // Left behind: the other branch is as committed, and the changes,
    // a new file among them, wait on the branch they were made on.
    std::fs::write(work.join("new.txt"), "untracked").unwrap();
    assert!(git::dirty(&work));
    assert_eq!(git::switch_with(&work, "main", false, git::Carry::Leave), Ok(()));
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "one");
    assert!(!work.join("new.txt").exists() && !git::dirty(&work));
    assert_eq!(git::branches(&work).unwrap().stashed, 0, "nothing was left on main");
    assert!(git::restore(&work).is_err());
    git::switch(&work, "fresh/idea").unwrap();
    assert_eq!(git::branches(&work).unwrap().stashed, 1);
    git::restore(&work).unwrap();
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "mine, not committed");
    assert_eq!(std::fs::read_to_string(work.join("new.txt")).unwrap(), "untracked");
    assert_eq!(git::branches(&work).unwrap().stashed, 0);

    // Brought along: a change to a file the branches agree on goes by
    // itself, a new file with it.
    std::fs::write(work.join("a.txt"), "two").unwrap();
    assert!(git::misfits(&work, "alpha").is_empty());
    assert_eq!(git::switch_with(&work, "alpha", false, git::Carry::Bring), Ok(()));
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("alpha"));
    assert_eq!(std::fs::read_to_string(work.join("new.txt")).unwrap(), "untracked");
    // A change that would conflict there is seen beforehand, without a
    // file being touched, and the switch is refused whole: same branch,
    // same files, nothing stashed, no conflict left behind.
    std::fs::write(work.join("a.txt"), "mine on alpha").unwrap();
    assert_eq!(git::misfits(&work, "fresh/idea"), ["a.txt"]);
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "mine on alpha");
    let why = git::switch_with(&work, "fresh/idea", false, git::Carry::Bring).unwrap_err();
    assert!(why.contains("do not fit") && why.contains("a.txt"), "{why}");
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("alpha"));
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "mine on alpha");
    assert_eq!(std::fs::read_to_string(work.join("new.txt")).unwrap(), "untracked");
    assert!(git::unmerged(&work).is_empty());
    let stashes = std::process::Command::new("git").arg("-C").arg(&work).args(["stash", "list"]).output().unwrap();
    assert!(stashes.stdout.is_empty(), "{}", String::from_utf8_lossy(&stashes.stdout));
    // A new file the other branch has under the same name does not fit either.
    run(&work, &["checkout", "-q", "--", "a.txt"]);
    run(&work, &["switch", "-q", "-c", "has-new"]);
    run(&work, &["add", "new.txt"]);
    run(&work, &["commit", "-q", "-m", "new"]);
    run(&work, &["switch", "-q", "alpha"]);
    std::fs::write(work.join("new.txt"), "untracked again").unwrap();
    assert_eq!(git::misfits(&work, "has-new"), ["new.txt"]);
    // With a conflict already open, no switch is tried at all.
    run(&work, &["add", "new.txt"]);
    run(&work, &["commit", "-q", "-m", "mine"]);
    let merged = std::process::Command::new("git").arg("-C").arg(&work).args(["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "has-new"]).output().unwrap();
    assert!(!merged.status.success());
    assert_eq!(git::unmerged(&work), ["new.txt"]);
    let why = git::switch_with(&work, "main", false, git::Carry::Leave).unwrap_err();
    assert!(why.contains("conflict") && why.contains("new.txt"), "{why}");
    run(&work, &["merge", "--abort"]);
    run(&work, &["switch", "-q", "fresh/idea"]);
    // A switch that cannot be made puts the changes back.
    std::fs::write(work.join("a.txt"), "still mine").unwrap();
    assert!(git::switch_with(&work, "no-such-branch", false, git::Carry::Leave).is_err());
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "still mine");
    run(&work, &["checkout", "-q", "--", "a.txt"]);
    std::fs::remove_file(work.join("new.txt")).ok();

    // Detached, the place is the commit.
    run(&work, &["checkout", "-q", "--detach"]);
    let b = git::branches(&work).unwrap();
    assert!(b.current.is_none() && !b.head.is_empty() && b.label() == b.head);

    assert!(git::valid_name("v0.1.8-next") && git::valid_name("feature/x"));
    assert!(!git::valid_name("") && !git::valid_name("two words") && !git::valid_name("-b") && !git::valid_name("a..b"));
}

#[test]
fn git_commits_and_asks_the_remote_about_two_branches() {
    use emaki_core::git::{self, State};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let said = |at: &std::path::Path, args: &[&str]| String::from_utf8_lossy(&std::process::Command::new("git").arg("-C").arg(at).args(args).output().unwrap().stdout).trim().to_string();
    // `git::commit` runs git as the person has it: a name to commit
    // under and no signing, whatever this machine is set to.
    for (k, v) in [("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t"), ("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "commit.gpgsign"), ("GIT_CONFIG_VALUE_0", "false")] {
        std::env::set_var(k, v);
    }
    let origin = root.join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    run(&origin, &["init", "-q"]);
    std::fs::write(origin.join("a.txt"), "one").unwrap();
    run(&origin, &["add", "."]);
    run(&origin, &["commit", "-q", "-m", "first"]);
    run(&origin, &["branch", "other"]);
    // A push to the branch it has checked out is taken, for the test.
    run(&origin, &["config", "receive.denyCurrentBranch", "updateInstead"]);
    run(&root, &["clone", "-q", "origin", "work"]);
    let work = root.join("work");

    // Everything changed, new and gone files with it; then one file of two.
    std::fs::write(work.join("a.txt"), "two").unwrap();
    std::fs::write(work.join("new.txt"), "n").unwrap();
    assert!(git::commit(&work, "  ", "", None).is_err(), "no summary, no commit");
    git::commit(&work, "second", "why it was done", None).unwrap();
    assert_eq!(said(&work, &["log", "-1", "--format=%s|%b"]), "second|why it was done");
    assert!(!git::dirty(&work));
    std::fs::write(work.join("a.txt"), "three").unwrap();
    std::fs::remove_file(work.join("new.txt")).unwrap();
    git::commit(&work, "only the one", "", Some(&[work.join("new.txt")])).unwrap();
    assert_eq!(said(&work, &["show", "--name-status", "--format=", "HEAD"]), "D\tnew.txt");
    assert_eq!(said(&work, &["status", "--porcelain"]), "M a.txt", "the file not named is still changed and not staged");
    run(&work, &["checkout", "-q", "--", "a.txt"]);

    // Two commits here the remote lacks; then it gets one this has not.
    assert_eq!((git::branches(&work).unwrap().ahead, git::branches(&work).unwrap().behind), (2, 0));
    git::publish(&work, "main").unwrap();
    assert_eq!(git::branches(&work).unwrap().ahead, 0);
    std::fs::write(origin.join("b.txt"), "b").unwrap();
    run(&origin, &["add", "."]);
    run(&origin, &["commit", "-q", "-m", "theirs"]);
    run(&origin, &["checkout", "-q", "other"]);
    std::fs::write(origin.join("c.txt"), "c").unwrap();
    run(&origin, &["add", "."]);
    run(&origin, &["commit", "-q", "-m", "on other"]);
    run(&origin, &["branch", "later"]);
    run(&origin, &["checkout", "-q", "main"]);

    // A fetch asks about the branch checked out and the default one: main
    // is both here. The other branch is as it was, and one made on the
    // remote since is not heard of.
    let other_was = said(&work, &["rev-parse", "origin/other"]);
    assert_eq!(git::fetch_names(&work), vec!["main".to_string()]);
    git::fetch(&work).unwrap();
    assert_eq!((git::branches(&work).unwrap().ahead, git::branches(&work).unwrap().behind), (0, 1));
    assert_eq!(said(&work, &["rev-parse", "origin/other"]), other_was);
    assert!(!git::branches(&work).unwrap().has("later"));
    // One branch asked for by name is brought up.
    git::fetch_branch(&work, "other").unwrap();
    assert_ne!(said(&work, &["rev-parse", "origin/other"]), other_was);
    // On another branch the fetch is of both; one the remote has not is left out.
    git::switch(&work, "other").unwrap();
    assert_eq!(git::fetch_names(&work), vec!["other".to_string(), "main".to_string()]);
    git::create(&work, "mine").unwrap();
    assert_eq!(git::fetch_names(&work), vec!["main".to_string()]);
    git::fetch(&work).unwrap();
    // Pulling is a fast-forward of the branch checked out.
    git::switch(&work, "main").unwrap();
    git::fast_forward(&work, "main").unwrap();
    assert_eq!(git::branches(&work).unwrap().behind, 0);
    assert!(work.join("b.txt").exists());

    // The history: the newest first, what each changed, and which are
    // still to push.
    std::fs::write(work.join("a.txt"), "four\n").unwrap();
    std::fs::write(work.join("d.txt"), "d\n").unwrap();
    git::commit(&work, "fourth", "with a body", None).unwrap();
    run(&work, &["tag", "v9"]);
    let log = git::log(&work, 10);
    assert_eq!(log.iter().map(|c| c.summary.as_str()).collect::<Vec<_>>(), ["fourth", "theirs", "only the one", "second", "first"]);
    assert_eq!((log[0].body.as_str(), log[0].tags.as_slice(), log[0].local, log[1].local), ("with a body", &["v9".to_string()][..], true, false));
    let file = |path: &str, state: State| git::CommitFile { path: path.to_string(), state, from: None };
    assert_eq!(git::commit_files(&work, &log[0].sha), vec![file("a.txt", State::Modified), file("d.txt", State::Added)]);
    assert_eq!(git::commit_files(&work, &log[4].sha), vec![file("a.txt", State::Added)], "the first commit's files are all new");
    let d = git::commit_diff(&work, &log[0].sha, "a.txt");
    assert_eq!((d.added, d.removed), (1, 1));
    assert_eq!(git::commit_url(&work, "abc"), None, "a folder is no host");
    run(&work, &["remote", "set-url", "origin", "git@github.com:someone/thing.git"]);
    assert_eq!(git::commit_url(&work, "abc").as_deref(), Some("https://github.com/someone/thing/commit/abc"));
    assert_eq!(git::file_url(&work, "abc", "src/a.rs").as_deref(), Some("https://github.com/someone/thing/blob/abc/src/a.rs"));
    assert_eq!(git::top(&work).and_then(|t| t.canonicalize().ok()), work.canonicalize().ok());
    run(&work, &["remote", "set-url", "origin", origin.to_str().unwrap()]);

    // The last commit taken back: its changes are here again, staged,
    // and its words come back. One the remote has is not taken back.
    assert_eq!(git::undo_last(&work), Ok(("fourth".to_string(), "with a body".to_string())));
    assert_eq!(git::log(&work, 1)[0].summary, "theirs");
    assert_eq!(said(&work, &["status", "--porcelain"]), "M  a.txt\nA  d.txt");
    assert!(git::undo_last(&work).is_err());
    git::commit(&work, "fourth again", "", None).unwrap();
    // A revert is a commit of its own that takes one back.
    let fourth = git::log(&work, 1)[0].sha.clone();
    git::revert(&work, &fourth).unwrap();
    assert!(!work.join("d.txt").exists());
    assert!(git::log(&work, 1)[0].summary.starts_with("Revert"));
    // One that does not fit is given up whole.
    std::fs::write(work.join("a.txt"), "five\n").unwrap();
    git::commit(&work, "fifth", "", None).unwrap();
    assert!(git::revert(&work, &git::log(&work, 3)[2].sha).is_err());
    assert!(!git::dirty(&work), "nothing is left half reverted");
}

#[test]
fn mouse_reports_as_a_terminal_sends_them() {
    use emaki_core::pty::{mouse_bytes, MouseForm};
    assert_eq!(mouse_bytes(0, 4, 2, true, MouseForm::Sgr), b"\x1b[<0;5;3M");
    assert_eq!(mouse_bytes(0, 4, 2, false, MouseForm::Sgr), b"\x1b[<0;5;3m");
    assert_eq!(mouse_bytes(64, 0, 0, true, MouseForm::Sgr), b"\x1b[<64;1;1M");
    assert_eq!(mouse_bytes(0, 0, 0, true, MouseForm::Bytes), b"\x1b[M !!");
    // Let go is button 3, with the modifiers kept.
    assert_eq!(mouse_bytes(4, 1, 1, false, MouseForm::Bytes), [0x1b, b'[', b'M', 32 + 7, 34, 34]);
    // Past what a byte holds there is nothing to send.
    assert!(mouse_bytes(0, 300, 0, true, MouseForm::Bytes).is_empty());
    assert!(!mouse_bytes(0, 300, 0, true, MouseForm::Utf8).is_empty());
}

#[test]
fn a_sentence_typed_gets_its_capital() {
    use emaki_core::check::{capital, typed, Typed};
    let cap = |text: &str| capital(text, text.len(), true).map(|(r, s)| (r.start, s));
    assert_eq!(cap("h"), Some((0, "H".into())));
    assert_eq!(cap("Done. n"), Some((6, "N".into())));
    assert_eq!(cap("He said \"stop.\" n"), Some((16, "N".into())));
    assert_eq!(cap("first\nn"), Some((6, "N".into())));
    assert_eq!(cap("first n"), None);
    // A list item's first word starts a sentence, and so does a quote's.
    assert_eq!(cap("A list:\n- f"), Some((10, "F".into())));
    assert_eq!(cap("  * s"), Some((4, "S".into())));
    assert_eq!(cap("2) s"), Some((3, "S".into())));
    assert_eq!(cap("- [ ] t"), Some((6, "T".into())));
    assert_eq!(cap("> - q"), Some((4, "Q".into())));
    assert_eq!(cap("> q"), Some((2, "Q".into())));
    assert_eq!(cap("ls -f"), None);
    assert_eq!(cap("-f"), None);
    assert_eq!(cap("- [ ]t"), None);
    assert_eq!(emaki_core::check::capitals("Items:\n- first item\n- Second").len(), 1);
    assert_eq!(cap("Done.n"), None);
    assert_eq!(cap("e.g. n"), None);
    assert_eq!(cap("and so on... n"), None);
    assert_eq!(cap("run `cargo. b"), None);
    assert_eq!(cap("```\nl"), None);
    assert_eq!(cap("é"), Some((0, "É".into())));
    assert_eq!(cap("ß"), None);
    // A lone "i", in English only, and not the start of "i.e.".
    assert_eq!(cap("Then i "), Some((5, "I".into())));
    assert_eq!(cap("i'"), Some((0, "I".into())));
    assert_eq!(cap("Hi "), None);
    assert_eq!(cap("Then i."), None);
    assert_eq!(capital("Luego i ", 8, false), None);

    assert_eq!(typed("", "h", 1), Typed::In('h', 1));
    assert_eq!(typed("helo", "hello", 4), Typed::In('l', 4));
    assert_eq!(typed("hello", "hell", 4), Typed::Out(4));
    assert_eq!(typed("hello", "helo", 3), Typed::Out(3));
    assert_eq!(typed("a long message", "h", 1), Typed::Other);
    assert_eq!(typed("", "pasted", 6), Typed::Other);
    // A correction from the menu that adds one letter inside a word
    // leaves the caret at the word's end, past the letter: not a
    // keystroke, and once a panic.
    assert_eq!(typed("mispelled", "misspelled", 10), Typed::Other);
    assert_eq!(typed("a speling b", "a spelling b", 10), Typed::Other);
}

#[test]
fn only_prose_is_checked() {
    use emaki_core::check::{carry, english, keep, Kind};
    let said = |text: &str, british: bool, learned: &[&str]| -> Vec<(String, Kind)> {
        let learned = learned.iter().map(|w| w.to_string()).collect();
        keep(text, english(text, british), &learned, &Default::default()).into_iter().map(|i| (text[i.range].to_string(), i.kind)).collect()
    };
    let text = "I has went to the store and recieve a apple.";
    let found = said(text, false, &[]);
    assert!(found.contains(&("recieve".into(), Kind::Spelling)), "{found:?}");
    assert!(found.contains(&("a".into(), Kind::Grammar)), "{found:?}");
    assert!(found.iter().any(|(w, k)| w == "has" && *k == Kind::Grammar), "{found:?}");
    // Code, paths, commands, names out of code and taught words are not prose.
    let code = "Run `cargo bild` in crates/emaki-app/src/workbench.rs with --relase, see /code-reviw and @AGENTS.md, then HashMap and snake_case in emaki.";
    assert_eq!(said(code, false, &["emaki"]), vec![]);
    assert_eq!(said("Open emaki.", false, &[]).len(), 1);
    // A file's front matter is settings, not prose; the text after it is.
    let fronted = "---\ntitle: Teh Report\nformat: html\n---\n\nTeh report begins here.\n";
    assert_eq!(said(fronted, false, &[]), vec![("Teh".to_string(), Kind::Spelling)]);
    assert_eq!(emaki_core::check::not_prose(fronted)[0], 0..fronted.find("\n\n").unwrap() + 1);
    assert!(said("--- not front matter, teh line\n", false, &[]).iter().any(|(w, _)| w == "teh"), "no closing line");
    // One dialect's spelling is the other's mistake.
    assert!(said("The color is fine.", false, &[]).is_empty());
    assert!(said("The color is fine.", true, &[]).iter().any(|(w, _)| w == "color"));
    // A fix replaces the range it names.
    let issue = keep(text, english(text, false), &Default::default(), &Default::default()).into_iter().find(|i| &text[i.range.clone()] == "recieve").unwrap();
    assert_eq!(issue.fixes.first().map(String::as_str), Some("receive"));
    // Marks follow an edit until the next check.
    let old = "Teh cat and teh dog.";
    let issues = keep(old, english(old, false), &Default::default(), &Default::default());
    assert_eq!(issues.len(), 2, "{issues:?}");
    let new = "Teh big cat and teh dog.";
    let moved = carry(old, new, &issues);
    assert_eq!(moved.iter().map(|i| &new[i.range.clone()]).collect::<Vec<_>>(), vec!["Teh", "teh"]);
    assert_eq!(carry(old, "Tehx cat and teh dog.", &issues).len(), 1);
}

#[test]
fn a_question_with_previews_is_read_in_two_columns() {
    use emaki_core::driver::dialog_on_screen;
    let rule = "─".repeat(96);
    // Off 2.1.294, the pointer on the second choice.
    let screen = format!(
        "{rule}\n ☐ File view\n\nWhere should a file open?\n\n  1. In place of the              ┌──────────────────────────────────────────┐\n    conversation (Recommended)    │ +--------+---------------------+         │\n❯ 2. As its own tab               │ | side   | [chat] [AS ITS OWN  |         │\n  3. Beside the conversation      │ | bar    |         TAB]        |         │\n                                  │ +--------+---------------------+         │\n                                  └──────────────────────────────────────────┘\n\n                                  Notes: press n to add notes\n\n{rule}\n  Chat about this\n\nEnter to select · ↑/↓ to navigate · n to add notes · Esc to cancel\n"
    );
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.body, vec!["Where should a file open?"]);
    assert_eq!(d.options.iter().map(|o| (o.n, o.label.as_str(), o.detail.as_str(), o.cursor)).collect::<Vec<_>>(), vec![(1, "In place of the conversation (Recommended)", "", false), (2, "As its own tab", "", true), (3, "Beside the conversation", "", false)]);
    assert_eq!(d.preview.unwrap(), vec!["+--------+---------------------+", "| side   | [chat] [AS ITS OWN  |", "| bar    |         TAB]        |", "+--------+---------------------+"]);
}

#[test]
fn a_folder_inside_a_repository_is_asked_about_by_itself() {
    use emaki_core::git::{self, State};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    run(&["init", "-q"]);
    for d in ["app/src", "lib", "target/probe"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join(".gitignore"), "/target\n").unwrap();
    std::fs::write(root.join("app/src/main.rs"), "one\n").unwrap();
    std::fs::write(root.join("lib/lib.rs"), "one\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "first"]);
    // A change in each of two folders, and a new file in the ignored one.
    std::fs::write(root.join("app/src/main.rs"), "two\n").unwrap();
    std::fs::write(root.join("lib/lib.rs"), "two\n").unwrap();
    std::fs::write(root.join("lib/new.rs"), "new\n").unwrap();
    std::fs::write(root.join("target/probe/out.txt"), "x\n").unwrap();

    let whole = git::status(&root).unwrap();
    assert_eq!(whole.changed_count(), 3);
    // Part way down: the branch is the repository's, the changes are the folder's.
    let app = git::status(&root.join("app")).unwrap();
    assert_eq!(app.changed(), vec![(root.join("app/src/main.rs"), State::Modified)]);
    assert!(app.dirty);
    assert!(git::branches(&root.join("app")).is_some());
    assert_eq!(git::status(&root.join("lib")).unwrap().changed_count(), 2);
    // A clean folder beside changed ones counts none, and a switch still asks.
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/a.md"), "a\n").unwrap();
    run(&["add", "docs"]);
    run(&["commit", "-q", "-m", "docs", "--", "docs"]);
    let docs = git::status(&root.join("docs")).unwrap();
    assert_eq!(docs.changed_count(), 0);
    assert!(docs.dirty, "the repository has changes outside the folder");
    // A folder the repository ignores is in no repository.
    assert!(git::status(&root.join("target/probe")).is_none());
    assert!(git::branches(&root.join("target/probe")).is_none());
    assert!(git::status(&root.join("target")).is_none());
}

#[test]
fn a_mark_is_for_what_is_wrong_however_it_is_read() {
    use emaki_core::check::{english, ignore_key, keep};
    let marked = |text: &str, ignored: &[String]| -> Vec<String> {
        let ignored = ignored.iter().cloned().collect();
        keep(text, english(text, false), &Default::default(), &ignored).into_iter().map(|i| text[i.range].to_string()).collect()
    };
    // A guess at a part of speech, and one accepted way of writing over another.
    assert_eq!(marked("It is to the right of the file system; the single-click effect triggers and I opened it.", &[]), Vec::<String>::new());
    assert_eq!(marked("We set up the work flow on the back end of the web site.", &[]), Vec::<String>::new());
    // What is wrong however it is read is still marked.
    let found = marked("I could of done it, and he have a apple.", &[]);
    for wrong in ["could of", "have", "a"] {
        assert!(found.iter().any(|w| w == wrong), "{wrong} in {found:?}");
    }
    // A mark the person ignored is not made again, for that rule and those words.
    let text = "He have a plan.";
    let issue = keep(text, english(text, false), &Default::default(), &Default::default()).into_iter().find(|i| &text[i.range.clone()] == "have").unwrap();
    assert!(!marked(text, &[ignore_key(&issue.rule, "have")]).contains(&"have".to_string()));
}

#[test]
fn a_notebook_reads_as_markdown() {
    let nb = json!({"metadata": {"kernelspec": {"language": "python"}}, "cells": [
        {"cell_type": "markdown", "source": ["# Title\n", "Some words."]},
        {"cell_type": "code", "execution_count": 3, "source": "print('hi')\n", "outputs": [
            {"output_type": "stream", "text": ["hi\n"]},
            {"output_type": "execute_result", "data": {"text/plain": ["42"]}},
            {"output_type": "display_data", "data": {"image/png": "AAAA", "text/plain": "<Figure>"}}]},
        {"cell_type": "code", "execution_count": null, "source": [], "outputs": []}]});
    let md = file_core::files::notebook_markdown(&nb.to_string()).unwrap();
    assert!(md.starts_with("# Title\nSome words.\n\n**In [3]**\n\n```python\nprint('hi')\n```\n\n```text\nhi\n```\n\n```text\n42\n```\n\n*A picture."), "{md}");
    assert!(file_core::files::notebook_markdown("{\"a\": 1}").is_none());
    assert!(file_core::files::notebook_markdown("not json").is_none());
}

#[test]
fn changed_lines_are_marked_against_what_git_has() {
    use emaki_core::git::{self, line_marks, LineChange::*, LineMark};
    let base = "one\ntwo\nthree\nfour\nfive\n";
    assert_eq!(line_marks(base, base), vec![]);
    // Two lines put in after the first: lines 1 and 2 are new.
    assert_eq!(line_marks(base, "one\n\nnew\ntwo\nthree\nfour\nfive\n"), vec![LineMark { line: 1, lines: 2, kind: Added }]);
    // A line changed, and one taken out further down: the place it was
    // taken from is the top of the line now there.
    assert_eq!(line_marks(base, "one\nTWO\nthree\nfive\n"), vec![LineMark { line: 1, lines: 1, kind: Modified }, LineMark { line: 3, lines: 0, kind: Deleted }]);
    // Lines that stand where fewer stood: as many are changed as there
    // were, and the rest are new. Where more stood, the rest were taken
    // out, after the changed ones.
    assert_eq!(line_marks("a\n\nb\n", "A\n\nnew\n\nb\n"), vec![LineMark { line: 0, lines: 1, kind: Modified }, LineMark { line: 1, lines: 2, kind: Added }]);
    assert_eq!(line_marks("a\nb\nc\nd\n", "X\nd\n"), vec![LineMark { line: 0, lines: 1, kind: Modified }, LineMark { line: 1, lines: 0, kind: Deleted }]);
    // The last line taken out: the place is past the end.
    assert_eq!(line_marks(base, "one\ntwo\nthree\nfour\n"), vec![LineMark { line: 4, lines: 0, kind: Deleted }]);
    // A place is the lines on both sides, and those lines can be cut
    // out whole: what a revert puts back, and where.
    let now = "one\nTWO\nthree\nfive\n";
    let hunks = git::line_hunks(base, now);
    assert_eq!(hunks, vec![git::Hunk { old: 1..2, new: 1..2 }, git::Hunk { old: 3..4, new: 3..3 }]);
    assert_eq!(git::lines_of(base, &hunks[0].old), (4..8, "two\n".to_string()));
    assert_eq!(git::lines_of(now, &hunks[1].new), (14..14, String::new()));
    assert_eq!(git::lines_of(base, &hunks[1].old).1, "four\n");
    assert_eq!(git::lines_of("a\nb", &(1..2)), (2..3, "b".to_string()));
    assert_eq!(git::lines_of("a\n", &(5..6)), (2..2, String::new()));
    // What git has is the index: the commit's, then what is staged.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success());
    run(&["init", "-q"]);
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/a.txt"), base).unwrap();
    assert_eq!(git::base_text(&root.join("sub/a.txt")), None);
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "one"]);
    std::fs::write(root.join("sub/a.txt"), "changed\n").unwrap();
    assert_eq!(git::base_text(&root.join("sub/a.txt")).as_deref(), Some(base));
    run(&["add", "."]);
    assert_eq!(git::base_text(&root.join("sub/a.txt")).as_deref(), Some("changed\n"));
}

/// Chinese, Japanese and Korean stand against a Latin word with no space
/// between, and end it as a space would.
#[test]
fn a_latin_word_run_into_chinese_is_a_word_by_itself() {
    use emaki_core::check::{capital, capitals, english, keep, latin_of, Kind};
    let (none, marks) = (std::collections::HashSet::new(), |text: &str| {
        let mut found = english(text, false);
        found.extend(capitals(text));
        found
    });
    let seen = |text: &str| keep(text, marks(text), &none, &none).into_iter().map(|i| (text[i.range].to_string(), i.kind)).collect::<Vec<_>>();
    // A Chinese sentence that starts with a Latin word wants no capital,
    // and nothing of it is marked.
    assert_eq!(seen("嗯 我知道model + harness = agent\nmodel的事情随用户的喜好和财力选择 用户可以选择免费的"), []);
    assert_eq!(seen("agentの設定とagentの名前"), []);
    assert_eq!(seen("agent는 model과 harness로 이루어진다"), []);
    // Nor does the line after one, which is as likely Chinese.
    assert_eq!(seen("我们研究的就是这个\nmodel + harness"), []);
    // A misspelling is marked alone, wherever the characters stand.
    assert_eq!(seen("这个modle的事情"), [("modle".to_string(), Kind::Spelling)]);
    assert_eq!(seen("帮我看看definately这个词"), [("definately".to_string(), Kind::Spelling)]);
    // English with a name in it is English still.
    assert_eq!(seen("yesterday I met 张伟 at the station."), [("yesterday".to_string(), Kind::Grammar)]);
    // The capital given as a letter is typed goes by the same.
    assert_eq!(capital("我知道\nm", "我知道\nm".len(), true), None);
    assert_eq!(capital("I know\nm", 8, true).map(|c| c.1), Some("M".to_string()));
    // Each character is as wide as it was to whoever counts.
    let text = "𠮷model的";
    assert_eq!(latin_of(text, |_| 1).chars().count(), text.chars().count());
    assert_eq!(latin_of(text, char::len_utf16).encode_utf16().count(), text.encode_utf16().count());
}

#[test]
fn a_sentence_left_small_is_marked() {
    use emaki_core::check::{capitals, keep, Kind};
    let found = |text: &str| capitals(text).into_iter().map(|i| (text[i.range.clone()].to_string(), i.fixes)).collect::<Vec<_>>();
    // The start of the message, of a line, and after a full stop: each
    // word left small is marked, and the capital is what is offered.
    assert_eq!(found("solved. Now let's move on."), vec![("solved".to_string(), vec!["Solved".to_string()])]);
    assert_eq!(found("Done. now this.\nand this"), vec![("now".to_string(), vec!["Now".to_string()]), ("and".to_string(), vec!["And".to_string()])]);
    // Not where a sentence goes on, not in code, and not a word that
    // already has its capital.
    assert_eq!(found("Use e.g. apples, i.e. fruit... and so on"), vec![]);
    assert_eq!(found("Run `cargo build`. Then `x`."), vec![]);
    assert_eq!(found("```\nlet x = 1;\n```\n"), vec![]);
    // A list item's first word starts a sentence, as a line's does.
    assert_eq!(found("- one\n- Two"), vec![("one".to_string(), vec!["One".to_string()])]);
    assert_eq!(found("- `one`\n-two"), vec![]);
    // It is a grammar mark with a rule of its own, so Ignore keeps it
    // away, and a command or a path at a line's start is not prose.
    let all = capitals("solved. Now");
    assert!(all[0].kind == Kind::Grammar && all[0].rule == "SentenceCapital");
    let ignored: std::collections::HashSet<String> = [emaki_core::check::ignore_key("SentenceCapital", "solved")].into();
    assert!(keep("solved. Now", capitals("solved. Now"), &Default::default(), &ignored).is_empty());
    assert!(keep("src/main.rs is the file", capitals("src/main.rs is the file"), &Default::default(), &Default::default()).is_empty());
}

/// A `cd` in a command moves the `cwd` of every row after it. The
/// session's folder stays the one it was started in, which is where the
/// index files it and where it is resumed from.
#[test]
fn a_session_keeps_the_folder_it_started_in() {
    let _home = isolated();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sess.jsonl");
    let rows = [
        json!({"type": "user", "sessionId": "sess", "cwd": "/work/papers", "timestamp": "2026-01-01T00:00:00Z", "message": {"role": "user", "content": "hello"}}),
        json!({"type": "assistant", "sessionId": "sess", "cwd": "/work/papers/one/erl", "timestamp": "2026-01-01T00:00:01Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "hi"}]}}),
    ];
    std::fs::write(&path, rows.iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n") + "\n").unwrap();
    assert_eq!(emaki_core::transcript::peek(&path).cwd, "/work/papers");
    let session = build(BuildInput { rows: &rows, transcript_path: "/x/sess.jsonl", cwd_hint: "", nested: false });
    assert_eq!(session.cwd, "/work/papers");
}

/// A program in a terminal copies by asking the terminal to (OSC 52).
/// The sequence may arrive in pieces, ended by BEL or by `ESC \\`.
#[test]
fn a_terminal_copy_is_read_whole() {
    use emaki_core::pty::take_osc52;
    let mut pending = b"before \x1b]52;c;aGVsbG8gd29ybGQ=\x07 after".to_vec();
    assert_eq!(take_osc52(&mut pending).as_deref(), Some("hello world"));
    assert_eq!(take_osc52(&mut pending), None);
    // In two reads, with the other ending.
    let mut pending = b"x\x1b]5".to_vec();
    assert_eq!(take_osc52(&mut pending), None);
    pending.extend_from_slice(b"2;c;5L2g5aW9");
    assert_eq!(take_osc52(&mut pending), None);
    pending.extend_from_slice(b"\x1b\\");
    assert_eq!(take_osc52(&mut pending).as_deref(), Some("\u{4f60}\u{597d}"));
    // A question about the clipboard is not a copy.
    let mut pending = b"\x1b]52;c;?\x07".to_vec();
    assert_eq!(take_osc52(&mut pending), None);
}

/// The same through a terminal of ours: what a program there asks to
/// have copied is kept for the window to take, once.
#[cfg(unix)]
#[test]
fn a_program_in_our_terminal_copies() {
    use emaki_core::pty::Pty;
    let argv: Vec<String> = ["/bin/sh", "-c", "printf '\\033]52;c;aGk=\\007'; sleep 1"].iter().map(|s| s.to_string()).collect();
    let pty = Pty::spawn(&argv, "/", std::sync::Arc::new(|| {})).expect("a pty");
    let mut copied = None;
    for _ in 0..100 {
        copied = pty.take_copied();
        if copied.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(copied.as_deref(), Some("hi"));
    assert_eq!(pty.take_copied(), None);
}

/// A copy takes a free name beside what is there, a folder goes with
/// all it holds, and nothing is written over.
#[test]
fn a_copy_takes_a_free_name() {
    use emaki_core::files::{copy_into, copy_name};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("notes.md"), "one").unwrap();
    fs::create_dir_all(dir.join("src/deep")).unwrap();
    fs::write(dir.join("src/deep/a.rs"), "fn a() {}").unwrap();
    fs::write(dir.join(".env"), "x").unwrap();
    assert_eq!(copy_name(&dir.join("notes.md"), &dir.join("src")), dir.join("src/notes.md"));
    assert_eq!(copy_into(&dir.join("notes.md"), dir).unwrap(), dir.join("notes copy.md"));
    assert_eq!(copy_into(&dir.join("notes.md"), dir).unwrap(), dir.join("notes copy 2.md"));
    // A name that is all "kind" is not cut at its dot.
    assert_eq!(copy_into(&dir.join(".env"), dir).unwrap(), dir.join(".env copy"));
    let copy = copy_into(&dir.join("src"), dir).unwrap();
    assert_eq!(copy, dir.join("src copy"));
    assert_eq!(fs::read_to_string(copy.join("deep/a.rs")).unwrap(), "fn a() {}");
    assert_eq!(fs::read_to_string(dir.join("notes.md")).unwrap(), "one");
    assert!(copy_into(&dir.join("src"), &dir.join("src/deep")).is_err(), "a folder is not copied into itself");
    assert!(copy_into(&dir.join("gone"), dir).is_err());
}

/// Discarding puts a committed file back as the commit has it, staged
/// or not, and only unstages one the commit does not have.
#[test]
fn discarding_goes_back_to_the_last_commit() {
    use emaki_core::git::{discard, Discarded};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let run = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap().status.success(), "git {args:?}");
    run(&["init", "-q"]);
    run(&["config", "user.email", "t@example.com"]);
    run(&["config", "user.name", "t"]);
    run(&["config", "commit.gpgsign", "false"]);
    // Git for Windows turns line ends on checkout unless told not to.
    run(&["config", "core.autocrlf", "false"]);
    fs::write(dir.join("kept.txt"), "as committed\n").unwrap();
    fs::write(dir.join("gone.txt"), "here\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "one"]);
    // Changed and staged, deleted, and two new files, one of them staged.
    fs::write(dir.join("kept.txt"), "changed\n").unwrap();
    run(&["add", "kept.txt"]);
    fs::write(dir.join("kept.txt"), "changed again\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    fs::write(dir.join("new.txt"), "new\n").unwrap();
    fs::write(dir.join("staged.txt"), "new\n").unwrap();
    run(&["add", "staged.txt"]);
    assert_eq!(discard(&dir, &dir.join("kept.txt"), None), Ok(Discarded::Restored));
    assert_eq!(fs::read_to_string(dir.join("kept.txt")).unwrap(), "as committed\n");
    assert_eq!(discard(&dir, &dir.join("gone.txt"), None), Ok(Discarded::Restored));
    assert!(dir.join("gone.txt").exists());
    assert_eq!(discard(&dir, &dir.join("new.txt"), None), Ok(Discarded::New));
    assert_eq!(discard(&dir, &dir.join("staged.txt"), None), Ok(Discarded::New));
    assert!(dir.join("staged.txt").exists(), "a new file is left for the trash");
    let status = String::from_utf8(std::process::Command::new("git").arg("-C").arg(&dir).args(["status", "--porcelain"]).output().unwrap().stdout).unwrap();
    assert_eq!(status, "?? new.txt\n?? staged.txt\n");
}

/// Many files at once, as one at a time would leave them: more paths than a
/// command's arguments may hold on Windows, a rename, a name that is a pattern
/// to git, one in a folder, and a file gone.
#[test]
fn many_files_are_committed_and_discarded_in_one_go() {
    use emaki_core::git::{commit, discard_all, status, Discarded};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q"]);
    for (k, v) in [("user.email", "t@example.com"), ("user.name", "t"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git(&["config", k, v]);
    }
    let name = |i: usize| format!("a folder/number-{i:03}-with-a-name-long-enough-to-fill-the-arguments-of-a-command.txt");
    fs::create_dir(dir.join("a folder")).unwrap();
    for i in 0..300 {
        fs::write(dir.join(name(i)), format!("{i}\n")).unwrap();
    }
    fs::write(dir.join("old name.txt"), "a line\nand another\nand a third\n").unwrap();
    fs::write(dir.join("a[1].txt"), "pattern\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);

    for i in 0..300 {
        fs::write(dir.join(name(i)), "changed\n").unwrap();
    }
    fs::write(dir.join("a[1].txt"), "changed\n").unwrap();
    fs::write(dir.join("a1.txt"), "left out\n").unwrap();
    // All but the last ten and the file a pattern would have taken in.
    let mut some: Vec<std::path::PathBuf> = (0..290).map(|i| dir.join(name(i))).collect();
    some.push(dir.join("a[1].txt"));
    commit(&dir, "two", "", Some(&some)).unwrap();
    assert_eq!(git(&["show", "--name-only", "--format=", "HEAD"]).lines().count(), 291);
    assert_eq!(status(&dir).unwrap().changed().len(), 11);

    for i in 0..290 {
        fs::write(dir.join(name(i)), "again\n").unwrap();
    }
    fs::remove_file(dir.join(name(5))).unwrap();
    git(&["mv", "old name.txt", "new name.txt"]);
    fs::write(dir.join("staged.txt"), "new\n").unwrap();
    git(&["add", "staged.txt"]);
    let st = status(&dir).unwrap();
    let files: Vec<_> = st.changed().into_iter().map(|(p, _)| (p.clone(), st.from(&p).map(std::path::Path::to_path_buf))).collect();
    let done = discard_all(&dir, &files);
    for ((path, _), did) in files.iter().zip(&done) {
        let new = ["a1.txt", "new name.txt", "staged.txt"].iter().any(|n| path.ends_with(n));
        assert_eq!(*did, Ok(if new { Discarded::New } else { Discarded::Restored }), "{path:?}");
    }
    assert_eq!(fs::read_to_string(dir.join(name(5))).unwrap(), "changed\n");
    assert!(dir.join("old name.txt").exists());
    assert_eq!(git(&["status", "--porcelain"]), "?? a1.txt\n?? \"new name.txt\"\n?? staged.txt\n", "the new ones are left for the trash");
    // What a file held can still be had back.
    let held = std::process::Command::new("git").arg("-C").arg(&dir).args(["hash-object", "--stdin"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().and_then(|mut c| {
        std::io::Write::write_all(&mut c.stdin.take().unwrap(), b"again\n")?;
        c.wait_with_output()
    });
    git(&["cat-file", "-e", String::from_utf8(held.unwrap().stdout).unwrap().trim()]);
    // And from a folder part way down, whose paths git could take for ones from the top.
    let blob = |words: &str| {
        fs::write(tmp.path().join("words"), words).unwrap();
        git(&["hash-object", "--no-filters", "words"]).trim().to_string()
    };
    fs::write(dir.join(name(3)), "one alone\n").unwrap();
    assert_eq!(emaki_core::git::discard(&dir.join("a folder"), &dir.join(name(3)), None), Ok(Discarded::Restored));
    fs::write(dir.join(name(3)), "one of two\n").unwrap();
    fs::write(dir.join(name(4)), "the other\n").unwrap();
    discard_all(&dir.join("a folder"), &[(dir.join(name(3)), None), (dir.join(name(4)), None)]);
    for words in ["one alone\n", "one of two\n", "the other\n"] {
        git(&["cat-file", "-e", &blob(words)]);
    }

    // One that cannot be put back is said by itself, and the rest are done.
    fs::write(dir.join(name(1)), "once more\n").unwrap();
    fs::write(dir.join(name(2)), "once more\n").unwrap();
    let outside = tmp.path().parent().unwrap().join("not-in-it.txt");
    let done = discard_all(&dir, &[(dir.join(name(1)), None), (outside, None), (dir.join(name(2)), None)]);
    assert!(done[0].is_ok() && done[1].is_err() && done[2].is_ok(), "{done:?}");
}

/// A subagent's report, as 2.1.357 hands it back: no message of anyone's, and what its call came back with.
#[test]
fn a_subagents_report_is_no_message_of_the_persons() {
    let rows = [
        json!({"type": "user", "uuid": "u1", "timestamp": "2026-01-01T10:00:00Z", "sessionId": "s1", "message": {"role": "user", "content": "start one"}}),
        json!({"type": "assistant", "uuid": "a1", "parentUuid": "u1", "timestamp": "2026-01-01T10:00:01Z", "sessionId": "s1", "message": {"role": "assistant", "id": "m1", "content": [{"type": "tool_use", "id": "toolu_1", "name": "Agent", "input": {"description": "Run it", "prompt": "run it"}}]}}),
        json!({"type": "user", "uuid": "r1", "parentUuid": "a1", "timestamp": "2026-01-01T10:00:02Z", "sessionId": "s1", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "Async agent launched successfully."}]}, "toolUseResult": {"isAsync": true, "agentId": "ag1", "status": "async_launched"}}),
        json!({"type": "assistant", "uuid": "a2", "parentUuid": "r1", "timestamp": "2026-01-01T10:00:03Z", "sessionId": "s1", "message": {"role": "assistant", "id": "m2", "content": [{"type": "text", "text": "Started."}]}}),
        json!({"type": "user", "uuid": "h1", "parentUuid": "a2", "timestamp": "2026-01-01T10:00:09Z", "sessionId": "s1", "isMeta": true, "message": {"role": "user", "content": "Another Claude session sent a message:\n<agent-message from=\"ag1\">\n[Subagent hand-back] The text below is the final report\n  It printed hi.\n</agent-message>"}, "origin": {"kind": "peer", "from": "ag1", "body": "[Subagent hand-back] The text below is the final report\n  It printed hi.", "handback": true, "handbackReportText": "It printed hi.", "handbackToolUseId": "toolu_1"}}),
        json!({"type": "assistant", "uuid": "a3", "parentUuid": "h1", "timestamp": "2026-01-01T10:00:10Z", "sessionId": "s1", "message": {"role": "assistant", "id": "m3", "content": [{"type": "text", "text": "The subagent printed hi."}]}}),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.rounds.len(), 1);
    assert_eq!(s.rounds[0].tool_calls().next().unwrap().result_text, "It printed hi.");
    assert!(s.rounds[0].reply_markdown().ends_with("The subagent printed hi."));
}

/// A plan's dialog, as 2.1.296 draws it under a plan too long for the
/// screen: the question, the three choices, and the plan's file on the
/// last line, which is where the plan is read from.
#[test]
fn a_plans_dialog_names_its_file() {
    use emaki_core::driver::{dialog_on_screen, plan_file_on_dialog};
    let rule = "─".repeat(92);
    let screen = format!(
        "   - It has a decision with trade-offs, so there is a table.\n{}↓\n  {rule}\n   Claude has written up a plan and is ready to execute. Would you like to proceed?\n\n   ❯ 1. Yes, and use auto mode\n     2. Yes, manually approve edits\n     3. Tell Claude what to change\n        shift+tab to approve with this feedback\n\n   ctrl+g to edit in VS Code · ~/.claude/plans/peaceful-sprouting-moth.md\n",
        " ".repeat(94)
    );
    let d = dialog_on_screen(&screen).unwrap();
    assert_eq!(d.body, vec!["Claude has written up a plan and is ready to execute. Would you like to proceed?"]);
    assert_eq!(d.options.len(), 3);
    assert_eq!(plan_file_on_dialog(&d).as_deref(), Some("~/.claude/plans/peaceful-sprouting-moth.md"));
    assert!(d.asks_plan());
    // 2.1.357: the plan stands over the question, under a heading.
    let screen = format!("▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔\n   Ready to code?\n   Here is Claude's plan:\n  ╌╌╌╌╌╌╌╌╌╌╌╌╌╌\n   1. In calc.py, add subtract.\n  ╌╌╌╌╌╌╌╌╌╌╌╌╌╌\n\n  {rule}\n   Would you like to proceed?\n\n   ❯ 1. Yes, and use auto mode\n     2. Yes, manually approve edits\n     3. Tell Claude what to change\n        shift+tab to approve with this feedback\n\n   ctrl+g to edit in Vim · …dusk-of-25bf42d0.md · esc to cancel\n");
    let d = dialog_on_screen(&screen).unwrap();
    assert!(d.asks_plan() && !d.asks_leave());
    assert_eq!((d.options.len(), d.options[2].takes_words(), d.options[2].detail.as_str()), (3, true, ""));
    // A question is no plan, and names no file.
    let asked = dialog_on_screen(&format!("{rule}\nWhich fruit?\n❯ 1. Apple\n     Crisp and sweet\n  2. Banana\n{rule}\n  3. Chat about this\nEnter to select · Esc to cancel\n")).unwrap();
    assert_eq!(plan_file_on_dialog(&asked), None);
}

#[test]
fn the_catalog_of_agents_holds_together() {
    use emaki_core::agents::{self, Os};
    let all = agents::all();
    let mut ids = std::collections::HashSet::new();
    for a in all {
        assert!(ids.insert(a.id), "{} is listed twice", a.id);
        assert!(!a.bins.is_empty() && !a.name.is_empty() && !a.about.is_empty(), "{}", a.id);
        assert!(a.site.starts_with("https://") && a.docs.starts_with("https://"), "{}", a.id);
        assert!(!a.install.is_empty() && !a.sign_in.is_empty() && !a.plans.is_empty(), "{}", a.id);
        // Every agent can be installed on a Mac, and a way's command is
        // one line to paste.
        assert!(!a.ways(Os::Mac).is_empty(), "{}", a.id);
        assert!(a.install.iter().all(|w| !w.command.contains('\n') && !w.by.is_empty()), "{}", a.id);
    }
    // Where a way's command gets what it installs, for asking whether it
    // is still published; the test asks nothing of the network.
    let way = |command: &'static str| agents::Way { os: &[Os::Mac], by: "x", command };
    assert_eq!(agents::source_of(&way("curl -fsSL https://claude.ai/install.sh | bash")).as_deref(), Some("https://claude.ai/install.sh"));
    assert_eq!(agents::source_of(&way("powershell -ExecutionPolicy ByPass -c \"irm https://aider.chat/install.ps1 | iex\"")).as_deref(), Some("https://aider.chat/install.ps1"));
    assert_eq!(agents::source_of(&way("brew install --cask codex")).as_deref(), Some("https://formulae.brew.sh/api/cask/codex.json"));
    assert_eq!(agents::source_of(&way("brew install aider")).as_deref(), Some("https://formulae.brew.sh/api/formula/aider.json"));
    assert_eq!(agents::source_of(&way("brew install anomalyco/tap/opencode")), None);
    assert_eq!(agents::source_of(&way("npm install -g @qwen-code/qwen-code@latest")).as_deref(), Some("https://registry.npmjs.org/@qwen-code/qwen-code"));
    assert_eq!(agents::source_of(&way("npm install -g droid")).as_deref(), Some("https://registry.npmjs.org/droid"));
    assert_eq!(agents::source_of(&way("pipx install aider-chat")).as_deref(), Some("https://pypi.org/pypi/aider-chat/json"));
    assert_eq!(agents::source_of(&way("winget install GitHub.Copilot")), None);

    // Claude Code's PowerShell install on Windows, and no other way, is
    // followed by its documented PATH line: its installer leaves the PATH
    // as it is, and winget's and Codex's add their own.
    let after: Vec<_> = all.iter().flat_map(|a| a.install.iter().filter_map(move |w| agents::after_install(a, w).map(|_| (a.id, w.by)))).collect();
    assert_eq!(after, [("claude-code", "PowerShell")]);

    // Every agent whose sessions are read is in the catalog.
    for id in emaki_core::model::AgentId::all() {
        assert!(agents::of(id).is_some(), "{}", id.as_str());
    }

    // What stands beside the agents is in no list of agents, is found
    // by its id, and says what it is to Emaki and how it is got. A plan
    // it needs is said only when there is one.
    for t in agents::tools() {
        assert!(ids.insert(t.id) && all.iter().all(|a| a.id != t.id), "{}", t.id);
        assert!(agents::by_id(t.id).is_some() && t.reads.is_none(), "{}", t.id);
        assert!(!t.with_emaki.is_empty() && !t.accent.is_empty() && !t.sign_in_how.is_empty(), "{}", t.id);
        assert!(t.site.starts_with("https://") && t.docs.starts_with("https://"), "{}", t.id);
        assert!(t.install.iter().all(|w| !w.command.contains('\n') && !w.by.is_empty()), "{}", t.id);
    }
}

/// What installed an agent is told by where its program really is, and
/// says what updates it. Only Codex's own installer, following the
/// newest release, is updated with nobody asking whatever runs.
#[cfg(unix)]
#[test]
fn an_agent_is_updated_by_what_installed_it() {
    use emaki_core::agents::{self, InstalledBy};
    let codex = agents::by_id("codex").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    // A program at `real`, and the command on the PATH a link to it.
    let put = |link: &str, real: &str| {
        let (link, real) = (root.join(link), root.join(real));
        for p in [&link, &real] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        }
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        link
    };
    let script = put("local/bin/codex", ".codex/packages/standalone/releases/0.177.1-aarch64-apple-darwin/bin/codex");
    let nvm = put(".nvm/versions/node/v24/bin/codex", ".nvm/versions/node/v24/lib/node_modules/@openai/codex/bin/codex.js");
    // Homebrew's node puts npm's packages under Homebrew's folder.
    let brew_npm = put("homebrew/bin/codex", "homebrew/lib/node_modules/@openai/codex/bin/codex.js");
    let brew = put("usr/bin/codex", "homebrew/Caskroom/codex/0.177.1/codex");
    let bun = put(".bun/bin/codex", ".bun/install/global/node_modules/@openai/codex/bin/codex.js");
    let by_hand = put("opt/bin/codex", "opt/codex-build/codex");
    let cases = [
        (&script, InstalledBy::Script, "install.sh"),
        (&nvm, InstalledBy::Npm, "npm install"),
        (&brew_npm, InstalledBy::Npm, "npm install"),
        (&brew, InstalledBy::Homebrew, "brew upgrade"),
        (&by_hand, InstalledBy::Other, "install.sh"),
    ];
    for (path, by, command) in cases {
        assert_eq!(agents::installed_by(path), by, "{}", path.display());
        assert!(agents::update_command(codex, path).unwrap().contains(command), "{}", path.display());
    }
    assert!(agents::update_command(agents::by_id("claude-code").unwrap(), &script).is_none(), "it updates itself");

    // Never unasked: what nothing here installed, and what another
    // package manager keeps.
    assert!(!agents::updates_unasked(codex, &by_hand) && !agents::updates_unasked(codex, &bun));
    // Codex's installer names the release it chose as the newest. With no
    // such name, or another's, the person chose this one.
    let chosen = root.join(".codex/packages/standalone/auto-update-version");
    assert!(!agents::updates_unasked(codex, &script), "pinned");
    std::fs::write(&chosen, "0.177.1-aarch64-apple-darwin").unwrap();
    assert!(agents::updates_unasked(codex, &script));
    std::fs::write(&chosen, "0.176.1-aarch64-apple-darwin").unwrap();
    assert!(!agents::updates_unasked(codex, &script), "another release is chosen");

    // A Codex running, by itself or as npm's script.
    for line in ["codex", "/opt/homebrew/bin/codex resume 1", "node /usr/local/bin/codex --model x"] {
        assert!(agents::runs(line, codex.bins), "{line}");
    }
    for line in ["", "/usr/bin/ssh -T host codex", "codex-code-mode-host"] {
        assert!(!agents::runs(line, codex.bins), "{line}");
    }
}

/// An app with a window is found where it is installed, with no program
/// of its name on `PATH`, and is not run to be asked its version.
#[test]
fn an_app_is_found_where_it_is_installed() {
    use emaki_core::agents::{self, Agent};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("Pretend.app");
    let path: &'static str = Box::leak(app.to_string_lossy().into_owned().into_boxed_str());
    let a = Agent { id: "pretend", bins: &["pretend-nowhere"], apps: Box::leak(Box::new([path])), keychain: "", ..*agents::by_id("github").unwrap() };
    assert!(!agents::detect_in(&a, &[]).installed());
    std::fs::create_dir(&app).unwrap();
    let found = agents::detect_in(&a, &[]);
    assert_eq!(found.path.as_deref(), Some(app.as_path()));
    assert!(found.version.is_empty());
}

#[cfg(unix)]
#[test]
fn an_agent_is_found_by_its_program_and_asked_its_version() {
    use emaki_core::agents::{self, Agent};
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join("pretend");
    std::fs::write(&program, "#!/bin/sh\necho 'pretend-cli 1.4.2 (build 9)'\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let signed: &'static str = Box::leak(dir.path().join("auth.json").to_string_lossy().to_string().into_boxed_str());
    let home: &'static str = Box::leak(dir.path().to_string_lossy().to_string().into_boxed_str());
    let a = Agent { id: "pretend", bins: &["pretend"], key_env: &[], home, signed: Box::leak(Box::new([signed])), keychain: "", ..*agents::by_id("codex").unwrap() };
    let dirs = vec![std::path::PathBuf::from("/bin"), std::path::PathBuf::from("/usr/bin"), bin.clone()];

    let found = agents::detect_in(&a, &dirs);
    assert_eq!(found.path.as_deref(), Some(program.as_path()));
    assert_eq!(found.version, "1.4.2");
    assert!(found.home);
    assert!(!found.signed);
    std::fs::write(signed, "{}").unwrap();
    assert!(agents::detect_in(&a, &dirs).signed);

    // A settings folder with no program is not an installed agent.
    let none = agents::detect_in(&a, &[dir.path().join("nowhere")]);
    assert!(!none.installed() && none.home && !none.signed && none.version.is_empty());

    assert_eq!(agents::version_from("2.1.296 (Claude Code)"), "2.1.296");
    assert_eq!(agents::version_from("codex-cli 0.162.0"), "0.162.0");
    assert_eq!(agents::version_from("v1.4"), "1.4");
    assert_eq!(agents::version_from("no number here"), "");
}

#[test]
fn git_deletes_a_branch_here_and_on_the_remote() {
    use emaki_core::git;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main", "-c", "core.autocrlf=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let commit = |at: &std::path::Path, file: &str, text: &str| {
        std::fs::write(at.join(file), text).unwrap();
        run(at, &["add", "."]);
        run(at, &["commit", "-q", "-m", file]);
    };
    run(&root, &["init", "-q", "--bare", "origin.git"]);
    let work = root.join("work");
    run(&root, &["clone", "-q", "origin.git", "work"]);
    run(&work, &["config", "core.autocrlf", "false"]);
    commit(&work, "a.txt", "one\n");
    run(&work, &["push", "-q", "-u", "origin", "main"]);

    // A branch published, then deleted here: the checkout moves to the
    // default branch first, and the remote still has it.
    run(&work, &["switch", "-q", "-c", "mine"]);
    commit(&work, "b.txt", "two\n");
    git::publish(&work, "mine").unwrap();
    assert_eq!(git::delete_branch(&work, "mine"), Ok(()));
    let b = git::branches(&work).unwrap();
    assert_eq!(b.current.as_deref(), Some("main"));
    assert!(!b.local.iter().any(|n| n == "mine") && b.remote.iter().any(|n| n == "mine"));
    // Then taken off the remote, and gone from the list.
    assert_eq!(git::delete_remote_branch(&work, "mine"), Ok(()));
    assert!(!git::branches(&work).unwrap().has("mine"));

    // A change that would be written over stops the switch, and so the
    // deletion: nothing is changed.
    run(&work, &["switch", "-q", "-c", "other"]);
    commit(&work, "a.txt", "other's\n");
    std::fs::write(work.join("a.txt"), "typed\n").unwrap();
    assert!(git::delete_branch(&work, "other").is_err());
    let b = git::branches(&work).unwrap();
    assert!(b.current.as_deref() == Some("other") && b.local.iter().any(|n| n == "other"));
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "typed\n");
    // The default branch has nothing to switch to first.
    run(&work, &["checkout", "-q", "--", "a.txt"]);
    run(&work, &["switch", "-q", "main"]);
    assert!(git::delete_branch(&work, "main").is_err());
    assert!(git::branches(&work).unwrap().local.iter().any(|n| n == "main"));

    // The repository's page on the web, from the remote's address in
    // any of its forms; a folder has none.
    assert_eq!(git::web_of("git@github.com:someone/thing.git").as_deref(), Some("https://github.com/someone/thing"));
    assert_eq!(git::web_of("https://gitlab.com/a/b/").as_deref(), Some("https://gitlab.com/a/b"));
    assert_eq!(git::web_of("ssh://git@example.org:22/a/b.git").as_deref(), Some("https://example.org/a/b"));
    assert_eq!(git::web_of("/a/folder.git"), None);
    assert_eq!(git::branches(&work).unwrap().web, None, "a folder is no host");
    run(&work, &["remote", "set-url", "origin", "git@github.com:someone/thing.git"]);
    assert_eq!(git::branches(&work).unwrap().web.as_deref(), Some("https://github.com/someone/thing"));
    assert_eq!(git::commit_url(&work, "abc").as_deref(), Some("https://github.com/someone/thing/commit/abc"));
    assert_eq!((git::host_name("github.com"), git::host_name("example.org")), ("GitHub", "the Web"));
}

#[test]
fn git_publishes_fetches_and_branches_from_another_branch() {
    use emaki_core::git;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main", "-c", "core.autocrlf=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let commit = |at: &std::path::Path, file: &str, text: &str| {
        std::fs::write(at.join(file), text).unwrap();
        run(at, &["add", "."]);
        run(at, &["commit", "-q", "-m", file]);
    };
    // A remote with no checkout, a clone that works in it, and a second
    // clone standing in for somebody else.
    run(&root, &["init", "-q", "--bare", "origin.git"]);
    let (work, other) = (root.join("work"), root.join("other"));
    run(&root, &["clone", "-q", "origin.git", "work"]);
    // The commands under test run with the repository's own settings:
    // Git for Windows would hand their checkouts back with `\r\n`, and
    // a file would read as changed.
    run(&work, &["config", "core.autocrlf", "false"]);
    commit(&work, "a.txt", "one\n");
    run(&work, &["push", "-q", "-u", "origin", "main"]);
    run(&root, &["clone", "-q", "origin.git", "other"]);
    run(&other, &["config", "core.autocrlf", "false"]);

    // A branch made here is on no remote until it is published.
    run(&work, &["switch", "-q", "-c", "mine"]);
    commit(&work, "b.txt", "two\n");
    let b = git::branches(&work).unwrap();
    assert_eq!((b.origin.as_deref(), b.unpublished.as_slice()), (Some("origin"), &["mine".to_string()][..]));
    assert_eq!(git::publish(&work, "mine"), Ok(()));
    assert!(git::branches(&work).unwrap().unpublished.is_empty());
    assert_eq!(git::ahead_behind(&work, "mine"), Some((0, 0)));
    assert_eq!(git::reach(&work), Ok(()));

    // Somebody else pushes to main: a fetch from another branch brings
    // main up with it, as GitHub Desktop's does, and the checkout stays.
    commit(&other, "c.txt", "three\n");
    run(&other, &["push", "-q", "origin", "main"]);
    let theirs = String::from_utf8(std::process::Command::new("git").arg("-C").arg(&other).args(["rev-parse", "main"]).output().unwrap().stdout).unwrap();
    assert_eq!(git::fetch(&work), Ok(()));
    assert_eq!(git::ahead_behind(&work, "main"), Some((0, 0)));
    assert_eq!(String::from_utf8(std::process::Command::new("git").arg("-C").arg(&work).args(["rev-parse", "main"]).output().unwrap().stdout).unwrap(), theirs);
    assert_eq!(git::fast_forward(&work, "main"), Ok(()), "nothing left to bring up");
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("mine"), "the checkout did not move");

    // A new branch from main, not from the branch checked out: it has
    // main's file and lacks this branch's, and a change not committed
    // comes along when it fits there.
    std::fs::write(work.join("a.txt"), "one\nand more\n").unwrap();
    assert_eq!(git::create_from(&work, "from-main", "main", git::Carry::Bring), Ok(()));
    assert_eq!(git::branches(&work).unwrap().current.as_deref(), Some("from-main"));
    assert!(work.join("c.txt").exists() && !work.join("b.txt").exists());
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "one\nand more\n");
    run(&work, &["checkout", "-q", "--", "a.txt"]);

    // Left behind, the changes stay on the branch that was checked out.
    run(&work, &["switch", "-q", "mine"]);
    std::fs::write(work.join("b.txt"), "two, changed\n").unwrap();
    assert_eq!(git::create_from(&work, "from-main-2", "main", git::Carry::Leave), Ok(()));
    assert!(!work.join("b.txt").exists());
    run(&work, &["switch", "-q", "mine"]);
    assert_eq!(git::restore(&work), Ok(()));
    assert_eq!(std::fs::read_to_string(work.join("b.txt")).unwrap(), "two, changed\n");
    run(&work, &["checkout", "-q", "--", "b.txt"]);

    // A main with commits of its own cannot be brought up without a
    // merge, and is left as it is.
    run(&work, &["switch", "-q", "main"]);
    commit(&work, "d.txt", "mine alone\n");
    commit(&other, "e.txt", "theirs alone\n");
    run(&other, &["push", "-q", "origin", "main"]);
    git::fetch(&work).unwrap();
    assert_eq!(git::ahead_behind(&work, "main"), Some((1, 1)));
    assert!(git::fast_forward(&work, "main").is_err());
    assert!(work.join("d.txt").exists() && !work.join("e.txt").exists());
    // Nor does a fetch from another branch move it.
    run(&work, &["switch", "-q", "mine"]);
    commit(&other, "f.txt", "theirs again\n");
    run(&other, &["push", "-q", "origin", "main"]);
    git::fetch(&work).unwrap();
    assert_eq!(git::ahead_behind(&work, "main"), Some((1, 2)));
    run(&work, &["switch", "-q", "main"]);

    // A remote that is not there says so, and nothing waits on a prompt.
    run(&work, &["remote", "set-url", "origin", root.join("gone.git").to_str().unwrap()]);
    assert!(git::fetch(&work).is_err());

    // What git's words say went wrong.
    use git::NetTrouble::*;
    assert_eq!(git::why_net("unable to access 'https://github.com/a/b.git/': Could not resolve host: github.com"), Offline);
    assert_eq!(git::why_net("ssh: Could not resolve hostname github.com: nodename nor servname provided"), Offline);
    assert_eq!(git::why_net("could not read Username for 'https://github.com': terminal prompts disabled"), SignIn);
    assert_eq!(git::why_net("Authentication failed for 'https://github.com/a/b.git/'"), SignIn);
    assert_eq!(git::why_net("unable to access 'https://github.com/a/b.git/': The requested URL returned error: 403"), SignIn);
    assert_eq!(git::why_net("git@github.com: Permission denied (publickey)."), SignIn);
    assert_eq!(git::why_net("failed to push some refs to 'origin'"), Other);
    assert_eq!(git::host_of("https://github.com/a/b.git"), ("github.com".to_string(), false));
    assert_eq!(git::host_of("git@github.com:a/b.git"), ("github.com".to_string(), true));
    assert_eq!(git::host_of("ssh://git@example.org:22/a/b.git"), ("example.org".to_string(), true));
    assert_eq!(git::host_of("/a/local/folder.git"), (String::new(), false));
    assert_eq!(git::host_of("C:/Users/me/origin"), (String::new(), false), "a drive is no host");
    assert_eq!(git::host_of("D:\\repos\\origin.git"), (String::new(), false));
    assert_eq!(git::host_of("me@host:a/b.git"), ("host".to_string(), true));
}

/// An archive from before each agent had a folder: Claude Code's projects
/// at its top, one of them named as an agent is, and Codex under an
/// underscore. It is moved into today's shape and nothing in it is lost.
#[test]
fn an_archive_of_the_old_shape_is_moved_into_the_new() {
    let _g = isolated();
    let root = archive::archive_dir();
    let put = |rel: &str, text: &str| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    put("proj/a.jsonl", "a\n");
    put("proj/a/subagents/agent-1.jsonl", "sub\n");
    put("codex/b.jsonl", "b\n");
    put("_codex/work/rollout-1.jsonl", "c\n");
    put("state.json", "{}");
    assert!(archive::settle_layout());
    let read = |rel: &str| fs::read_to_string(root.join(rel)).unwrap_or_default();
    assert_eq!(read("claude/proj/a.jsonl"), "a\n");
    assert_eq!(read("claude/proj/a/subagents/agent-1.jsonl"), "sub\n");
    // A project of Claude Code's named "codex" is not taken for Codex's folder.
    assert_eq!(read("claude/codex/b.jsonl"), "b\n");
    assert_eq!(read("codex/work/rollout-1.jsonl"), "c\n");
    let top = |root: &std::path::Path| {
        let mut v: Vec<String> = fs::read_dir(root).unwrap().filter_map(Result::ok).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        v.sort();
        v
    };
    assert_eq!(top(&root), ["claude", "codex"]);
    assert_eq!(archive::iter_archived(AgentId::ClaudeCode).len(), 2);
    assert_eq!(archive::iter_archived(AgentId::Codex).len(), 1);
    // Again changes nothing, and a project an older Emaki leaves at the
    // top afterwards is taken in beside what is there.
    put("proj/a.jsonl", "a\n");
    put("proj/later.jsonl", "d\n");
    put("proj/a/subagents/agent-1.jsonl", "sub, rewritten\n");
    assert!(archive::settle_layout());
    assert_eq!(top(&root), ["claude", "codex"]);
    assert_eq!(read("claude/proj/later.jsonl"), "d\n");
    assert_eq!(read("claude/proj/a/subagents/agent-1.jsonl"), "sub\n");
    assert_eq!(read("claude/proj/a/subagents/agent-1.gen1.jsonl"), "sub, rewritten\n");
}

#[test]
fn the_helper_asks_codex_with_nothing_kept_and_its_light_model() {
    use emaki_core::explain::{codex_argv, light_of};
    // The model Codex itself calls fast, whatever it is named this year.
    let models = [("gpt-big", "Most capable for hard work."), ("gpt-small", "Fast and affordable model for easier tasks."), ("gpt-old", "Older fast and efficient model.")];
    assert_eq!(light_of(models.iter().copied()).as_deref(), Some("gpt-small"));
    assert_eq!(light_of([("gpt-big", "Most capable.")].iter().copied()), None);
    // One too old for the copilot's wire is run by itself: that leaves no
    // session, reads no config and writes nowhere.
    let argv = codex_argv("Say what it does.", "Tool: Bash", Some("gpt-small"), std::path::Path::new("/tmp/out.txt"));
    assert_eq!(argv[0], "exec");
    for flag in ["--ephemeral", "--ignore-user-config", "--ignore-rules", "--skip-git-repo-check"] {
        assert!(argv.iter().any(|a| a == flag), "{flag} is missing");
    }
    let after = |flag: &str| argv.iter().position(|a| a == flag).and_then(|i| argv.get(i + 1)).cloned();
    assert_eq!(after("--sandbox").as_deref(), Some("read-only"));
    assert_eq!(after("--model").as_deref(), Some("gpt-small"));
    assert_eq!(after("--output-last-message").as_deref(), Some("/tmp/out.txt"));
    let prompt = argv.last().unwrap();
    assert!(prompt.starts_with("Say what it does.") && prompt.ends_with("Tool: Bash"));
    // With no light model known, the choice is Codex's.
    assert!(!codex_argv("Say what it does.", "Tool: Bash", None, std::path::Path::new("/tmp/out.txt")).iter().any(|a| a == "--model"));
}

/// A prompt sent as the context is full: Claude Code compacts before it
/// answers, and the boundary goes on from the prompt's own last row (the
/// one that says where its picture came from, 2.1.357). The prompt is
/// answered and stays. A `/compact` typed after a prompt taken back has
/// the same shape and is the person's own (`trigger: "manual"`).
#[test]
fn a_prompt_the_context_was_compacted_for_stays() {
    let chained = |mut row: Value, uuid: &str, parent: &str| {
        row["uuid"] = json!(uuid);
        row["parentUuid"] = json!(parent);
        row
    };
    let rows = |trigger: &str| {
        let mut asked = chained(user("[Image #1] is there an easier way", "2026-12-23T06:33:38.423Z"), "u2", "a1");
        asked["promptSource"] = json!("typed");
        let mut meta = chained(user("[Image: source: /x/shot.png]", "2026-12-23T06:33:38.423Z"), "m2", "u2");
        meta["isMeta"] = json!(true);
        let mut summary = chained(user("This session is being continued…", "2026-12-23T06:33:38.600Z"), "s2", "b2");
        summary["isCompactSummary"] = json!(true);
        vec![
            chained(user("commit and push", "2026-12-23T06:32:00Z"), "u1", ""),
            chained(assistant(vec![json!({"type": "text", "text": "pushed"})], "end_turn", "2026-12-23T06:32:42Z"), "a1", "u1"),
            asked,
            meta,
            chained(json!({"type": "system", "subtype": "compact_boundary", "content": "Conversation compacted", "logicalParentUuid": "m2", "compactMetadata": {"trigger": trigger, "preTokens": 368000}, "timestamp": "2026-12-23T06:33:38.576Z"}), "b2", ""),
            summary,
            chained(assistant(vec![json!({"type": "text", "text": "looking"})], "end_turn", "2026-12-23T06:33:43Z"), "a2", "s2"),
        ]
    };
    let rounds = |rows: &[Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false }).rounds;
    let kept = rounds(&rows("auto"));
    assert_eq!(kept.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), vec!["commit and push", "is there an easier way"]);
    assert!(kept[1].items.iter().any(|i| matches!(i, Item::Text { md, .. } if md == "looking")), "its answer is under it");
    assert!(!rounds(&rows("manual")).iter().any(|r| r.prompt.contains("easier way")));
}

/// What the files tree does is taken back and done again as moves: a
/// file removed is held and comes back where it was, one made goes and
/// comes back, a move is undone the other way, and a thing that cannot
/// be taken back whole is not taken back at all.
#[test]
fn what_the_tree_does_is_taken_back_and_done_again() {
    use emaki_core::fsops::{move_path, Journal, Kind, Op};
    let dir = tempfile::tempdir().unwrap();
    let (root, hold) = (dir.path().join("proj"), dir.path().join("held"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    let mut journal = Journal::new(hold.clone());
    assert!(journal.undo().is_none() && journal.redo().is_none());

    // Removed: held, back at ⌘Z, held again at ⌘⇧Z.
    let a = root.join("a.txt");
    std::fs::write(&a, "words").unwrap();
    let slot = journal.slot(&a);
    move_path(&a, &slot).unwrap();
    assert!(journal.record(Op { kind: Kind::Removed, moves: vec![(a.clone(), slot.clone())] }).is_empty());
    assert!(!a.exists() && slot.exists());
    assert_eq!(journal.undo().unwrap().unwrap().kind, Kind::Removed);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "words");
    journal.redo().unwrap().unwrap();
    assert!(!a.exists() && slot.exists());
    journal.undo().unwrap().unwrap();

    // Moved with another, and back: both or neither.
    let b = root.join("b.txt");
    std::fs::write(&b, "b").unwrap();
    let (a2, b2) = (root.join("src/a.txt"), root.join("src/b.txt"));
    move_path(&a, &a2).unwrap();
    move_path(&b, &b2).unwrap();
    journal.record(Op { kind: Kind::Moved, moves: vec![(a.clone(), a2.clone()), (b.clone(), b2.clone())] });
    // A name taken where one of them stood: the move is not taken back,
    // and nothing of it is.
    std::fs::write(&a, "another").unwrap();
    let (why, _) = journal.undo().unwrap().unwrap_err();
    assert!(why.contains("already there"), "{why}");
    assert!(a2.exists() && b2.exists() && !b.exists(), "neither went back");
    assert!(journal.undo().is_none(), "what could not be taken back is forgotten");

    // Made: gone at ⌘Z to a place of its own, back at ⌘⇧Z; a new thing
    // done after a ⌘Z gives what that held up for the trash.
    let made = root.join("new.txt");
    std::fs::write(&made, "").unwrap();
    let slot = journal.slot(&made);
    journal.record(Op { kind: Kind::Made, moves: vec![(slot.clone(), made.clone())] });
    journal.undo().unwrap().unwrap();
    assert!(!made.exists() && slot.exists());
    journal.redo().unwrap().unwrap();
    assert!(made.exists() && !slot.exists());
    journal.undo().unwrap().unwrap();
    let dropped = journal.record(Op { kind: Kind::Renamed, moves: vec![(a2.clone(), a2.clone())] });
    assert_eq!(dropped, vec![slot.clone()], "it cannot be done again, so it is the trash's");
    assert_eq!(Journal::leftovers(&hold), vec![slot]);

    // Nothing is moved onto something, and nothing that is gone is moved.
    assert!(move_path(&a2, &b2).is_err() && move_path(&root.join("none"), &root.join("x")).is_err());
}

#[test]
fn a_markdown_header_is_read_apart_from_the_text() {
    use file_core::files::front_matter;
    let text = "---\nname: ph-app\ndescription: \"A skill: for apps\"\ntags: [a, 'b']\nsteps:\n  - one\n  - two\nnote: >\n  folded\n  words\nformat:\n  html:\n    toc: true\n# a comment\nlong: runs\n  on\n---\n\n# Skill\n";
    let (fields, rest) = front_matter(text).unwrap();
    let get = |k: &str| fields.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap();
    assert_eq!(fields.len(), 7);
    assert_eq!(get("name"), "ph-app");
    assert_eq!(get("description"), "A skill: for apps");
    assert_eq!(get("tags"), "a, b");
    assert_eq!(get("steps"), "one\ntwo");
    assert_eq!(get("note"), "folded words");
    assert_eq!(get("format"), "html:\n  toc: true");
    assert_eq!(get("long"), "runs on");
    assert_eq!(rest, "\n# Skill\n");
    // A rule over a paragraph, a header never closed, and plain text.
    assert!(front_matter("---\nSome words.\n---\nmore\n").is_none());
    assert!(front_matter("---\nname: a\n\n# Title\n").is_none());
    assert!(front_matter("# Title\n\n---\na: b\n---\n").is_none());
    assert!(front_matter("---\n---\ntext\n").is_none());
    assert_eq!(front_matter("---\r\ntitle: T\r\n---\r\nbody").unwrap(), (vec![("title".to_string(), "T".to_string())], "body"));
    // As a table: the first field is the head, and no mark is markdown's.
    let table = file_core::files::front_matter_table(&[("name".into(), "a|b *c*".into()), ("steps".into(), "one\n  two".into())]);
    assert_eq!(table, "| name | a\\|b \\*c\\* |\n|---|---|\n| steps | one<br>\u{a0}\u{a0}two |\n");
}

/// A process whose parent is gone is adrift, one with a parent is not,
/// and ending one waits until it is gone.
#[cfg(unix)]
#[test]
fn a_process_left_with_no_parent_is_adrift_and_can_be_ended() {
    use emaki_core::peer;
    let out = std::process::Command::new("sh").args(["-c", "sleep 60 >/dev/null 2>&1 & echo $!"]).output().unwrap();
    let pid: i32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    assert!(peer::adrift(pid), "its shell has ended, so it has no parent");
    assert!(!peer::adrift(std::process::id() as i32), "the test has a parent");
    peer::end(pid);
    assert!(unsafe { libc::kill(pid, 0) } != 0, "ended and gone");
}

/// The line that tells git who commits are by keeps a name with a quote
/// in it whole, in a shell's quoting and in PowerShell's.
#[test]
fn the_git_identity_line_quotes_for_each_shell() {
    use emaki_core::agents::{git_identity_command, Os};
    assert_eq!(git_identity_command("Ada Lovelace", "ada@example.com", Os::Mac), "git config --global user.name 'Ada Lovelace'; git config --global user.email 'ada@example.com'");
    assert_eq!(git_identity_command("Sinéad O'Brien", "s@x.ie", Os::Linux), "git config --global user.name 'Sinéad O'\\''Brien'; git config --global user.email 's@x.ie'");
    assert_eq!(git_identity_command("Sinéad O'Brien", "s@x.ie", Os::Windows), "git config --global user.name 'Sinéad O''Brien'; git config --global user.email 's@x.ie'");
}

/// A session the archive alone has goes back where its agent keeps it:
/// the transcript and its subagents, byte for byte, dated now so the
/// agent's thirty days start again, and listed as the agent's again.
#[test]
fn an_archived_session_is_put_back_for_its_agent() {
    let _guard = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-back-again");
    let side = dir.join("back-1").join("subagents");
    std::fs::create_dir_all(&side).unwrap();
    let path = dir.join("back-1.jsonl");
    let rows = [
        json!({"type": "user", "uuid": "u1", "sessionId": "back-1", "cwd": "/tmp/back.again", "timestamp": "2026-01-01T10:00:00Z", "message": {"role": "user", "content": "hello"}}),
        json!({"type": "assistant", "uuid": "a1", "sessionId": "back-1", "cwd": "/tmp/back.again", "timestamp": "2026-01-01T10:00:01Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "Hi."}]}}),
    ];
    let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(&path, &text).unwrap();
    std::fs::write(side.join("agent-x.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    let find = |id: &str| emaki_core::adapters::index_all(0, &[]).into_iter().find(|r| r.session_id == id);
    let r = find("back-1").unwrap();
    assert!(emaki_core::archive::restore(&r).is_err(), "its agent still has it");
    emaki_core::archive::release(&r).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let kept = find("back-1").unwrap();
    assert!(kept.archived);
    // Claude Code's name for the folder: every character but a letter or a digit a dash.
    let back = emaki_core::archive::restore(&kept).unwrap();
    assert_eq!(back, path);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert!(side.join("agent-x.jsonl").is_file(), "its subagents come back with it");
    let age = std::fs::metadata(&path).unwrap().modified().unwrap().elapsed().unwrap_or_default();
    assert!(age.as_secs() < 60, "dated now, not when it was written");
    let again = find("back-1").unwrap();
    assert!(!again.archived, "listed as its agent's again");
    assert!(emaki_core::archive::restore(&again).is_err(), "nothing is put back twice");
    assert!(emaki_core::archive::archive_one(&again).errors == 0, "and the archive takes it as it took it before");
}

/// Codex keeps a limit a family of models, and a rollout's row carries
/// whichever it heard of last. Each is kept by its id: a session on a
/// model with a limit of its own shows that one, any other the plan's
/// shared one, and the account keeps the newest of each.
#[test]
fn codex_limits_are_kept_by_their_id_and_shown_for_the_model() {
    let mut rows = vec![json!({"timestamp": "2026-10-10T09:00:00Z", "type": "session_meta", "payload": {"id": "c3", "cwd": "/tmp/proj", "cli_version": "0.162.1"}}), cx::started("00")];
    rows.extend(cx::prompt("01", "hello"));
    rows.push(cx::ev("02", json!({"type": "token_count", "info": null, "rate_limits": {"limit_id": "codex", "limit_name": null, "primary": {"used_percent": 12.0, "window_minutes": 300, "resets_at": 1794215254}, "secondary": {"used_percent": 40.0, "window_minutes": 10080, "resets_at": 1794815254}}})));
    // The last row is the other limit's, as Codex writes it.
    rows.push(cx::ev("03", json!({"type": "token_count", "info": null, "rate_limits": {"limit_id": "codex_bengalfox", "limit_name": "gpt-5.3-codex-spark", "primary": {"used_percent": 90.0, "window_minutes": 300, "resets_at": 1794215254}, "secondary": null}})));
    let s = build_codex(&rows, "");
    assert_eq!(s.usage_buckets.len(), 2);
    let pct = |b: Option<&emaki_core::model::UsageBucket>| b.map(|b| b.windows.iter().map(|w| (w.label(), (w.used * 100.0).round() as u64)).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(pct(emaki_core::model::bucket_for(&s.usage_buckets, "gpt-5.5")), vec![("5h".to_string(), 12), ("7d".to_string(), 40)], "an ordinary model shows the shared limit, not the last row's");
    assert_eq!(pct(emaki_core::model::bucket_for(&s.usage_buckets, "gpt-5.3-codex-spark")), vec![("5h".to_string(), 90)], "a model with its own limit shows that one");

    let mut limits = emaki_core::limits::Limits::default();
    assert!(limits.absorb_codex(&s.usage_buckets));
    assert!(!limits.absorb_codex(&s.usage_buckets), "nothing new the second time");
    let mut older = s.usage_buckets.clone();
    older[0].at -= 60.0;
    older[0].windows[0].used = 0.99;
    assert!(!limits.absorb_codex(&older), "an older reading of a limit does not replace a newer one");
    assert_eq!(pct(emaki_core::model::bucket_for(&limits.codex_limits, "gpt-5.5"))[0].1, 12);
}

/// Codex archives sessions itself and deletes none by age. One in its
/// `archived_sessions` is listed as archived and as Codex's own; Emaki
/// copies no Codex session, and a copy an earlier Emaki kept is not read.
#[test]
fn a_codex_session_is_archived_where_codex_keeps_it() {
    let (_home, _guard) = isolated();
    let home = PathBuf::from(std::env::var("CODEX_HOME").unwrap());
    let write = |dir: PathBuf, id: &str| {
        fs::create_dir_all(&dir).unwrap();
        let mut rows = vec![json!({"timestamp": "2026-10-10T09:00:00Z", "type": "session_meta", "payload": {"id": id, "cwd": "/tmp/proj"}}), cx::started("00")];
        rows.extend(cx::prompt("01", "run the trial"));
        rows.extend(cx::says("02", "Done.", "final_answer"));
        rows.push(cx::complete("03"));
        let path = dir.join(format!("rollout-2026-10-10T09-00-00-{id}.jsonl"));
        fs::write(&path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
        path
    };
    write(home.join("sessions/2026/10/10"), "live");
    let shelved = write(home.join("archived_sessions"), "shelved");
    write(archive::archive_dir().join("codex/proj"), "old-copy");
    let codex = ["codex".to_string()];
    let refs = emaki_core::adapters::index_all(0, &codex);
    let stats = archive::sweep(&refs);
    assert_eq!(stats.files, 0, "no Codex session is copied");
    let of = |id: &str| refs.iter().find(|r| r.session_id == id);
    assert!(!of("live").unwrap().archived);
    let s = of("shelved").unwrap();
    assert!(s.archived && !s.kept, "archived, and Codex's own");
    assert_eq!(s.path, shelved);
    assert!(of("old-copy").is_none(), "an earlier Emaki's copy is not read");
}

/// A session is as recent as its newest row says, not its file: Claude
/// Code writes its state to a session with no time on the rows (as a
/// terminal of it closes), and a session left the night before went to
/// the top of the sidebar and read as live. A file with no time in it
/// falls back to the file's.
#[test]
fn sessions_are_ordered_by_their_rows_not_their_files() {
    let (_home, _g) = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-proj");
    fs::create_dir_all(&dir).unwrap();
    let rows = |id: &str, ts: &str| -> String {
        [
            json!({"type": "user", "uuid": format!("u-{id}"), "timestamp": ts, "sessionId": id, "cwd": "/tmp/proj", "message": {"role": "user", "content": [{"type": "text", "text": "hello"}]}}),
            json!({"type": "assistant", "uuid": format!("a-{id}"), "timestamp": ts, "sessionId": id, "message": {"role": "assistant", "model": "claude-x", "stop_reason": "end_turn", "content": [{"type": "text", "text": "hi"}]}}),
        ]
        .iter()
        .map(|r| serde_json::to_string(r).unwrap() + "\n")
        .collect()
    };
    fs::write(dir.join("recent.jsonl"), rows("recent", "2026-10-15T09:30:00Z")).unwrap();
    // Written after, so its file is the newer: last night's session with
    // the rows Claude Code adds on its way out.
    let mut old = rows("old", "2026-10-14T14:03:38.737Z");
    for t in ["cost-state", "last-prompt", "permission-mode", "atis-latch"] {
        old.push_str(&(serde_json::to_string(&json!({"type": t, "sessionId": "old"})).unwrap() + "\n"));
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(dir.join("old.jsonl"), old).unwrap();

    let refs = emaki_core::adapters::index_all(0, &[]);
    let ids: Vec<&str> = refs.iter().map(|r| r.session_id.as_str()).collect();
    assert_eq!(ids, ["recent", "old"]);
    let old = &refs[1];
    assert!(old.mtime > refs[0].mtime, "the old one's file is the newer");
    assert_eq!(old.active, 1_791_986_618.737);

    let none = dir.join("none.jsonl");
    fs::write(&none, serde_json::to_string(&json!({"type": "summary", "summary": "x"})).unwrap() + "\n").unwrap();
    let r = peek(&none);
    assert_eq!(r.active, r.mtime);
}

/// A way of installing that needs Homebrew, npm or winget is offered only
/// where that program is: a script needs none.
#[cfg(unix)]
#[test]
fn a_way_needs_its_program_here() {
    use emaki_core::agents::{way_program, way_programs_in};
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(way_program("Homebrew"), Some("brew"));
    assert_eq!(way_program("npm (needs Node.js 22 or later)"), Some("npm"));
    assert_eq!(way_program("winget"), Some("winget"));
    assert_eq!(way_program("Script"), None);
    assert_eq!(way_program("PowerShell"), None);
    let dir = tempfile::tempdir().unwrap();
    assert!(way_programs_in(&[dir.path().to_path_buf()]).is_empty());
    let npm = dir.path().join("npm");
    std::fs::write(&npm, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&npm, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(way_programs_in(&[dir.path().to_path_buf()]), vec!["npm"]);
}

/// A changed picture is compared as two pictures, not as lines: the last
/// commit's bytes and the file's own, one side missing for a picture
/// added or deleted, and a commit's as its parent left it and as it did.
#[test]
fn a_changed_picture_is_its_two_sides() {
    use emaki_core::git::{self, State};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    run(&["init", "-q"]);
    std::fs::create_dir(root.join("art")).unwrap();
    std::fs::write(root.join("art/a.png"), b"\x89PNG old").unwrap();
    std::fs::write(root.join("art/gone.jpg"), b"\xff\xd8 jpeg").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "first"]);
    std::fs::write(root.join("art/a.png"), b"\x89PNG new").unwrap();
    std::fs::remove_file(root.join("art/gone.jpg")).unwrap();
    std::fs::write(root.join("art/new.webp"), b"RIFF webp").unwrap();

    let sides = |d: git::Diff| d.pictures.map(|p| (p.before.map(|b| b.to_vec()), p.after.map(|b| b.to_vec())));
    assert_eq!(sides(git::diff(&root, &root.join("art/a.png"), State::Modified)), Some((Some(b"\x89PNG old".to_vec()), Some(b"\x89PNG new".to_vec()))));
    assert_eq!(sides(git::diff(&root, &root.join("art/gone.jpg"), State::Deleted)), Some((Some(b"\xff\xd8 jpeg".to_vec()), None)));
    assert_eq!(sides(git::diff(&root, &root.join("art/new.webp"), State::Untracked)), Some((None, Some(b"RIFF webp".to_vec()))));
    assert!(git::diff(&root, &root.join("art/notes.txt"), State::Untracked).pictures.is_none(), "text is lines");

    run(&["add", "-A"]);
    run(&["commit", "-q", "-m", "second"]);
    let sha = git::log(&root, 1)[0].sha.clone();
    assert_eq!(sides(git::commit_diff(&root, &sha, "art/a.png")), Some((Some(b"\x89PNG old".to_vec()), Some(b"\x89PNG new".to_vec()))));
    assert_eq!(sides(git::commit_diff(&root, &sha, "art/new.webp")), Some((None, Some(b"RIFF webp".to_vec()))));
    assert_eq!(sides(git::commit_diff(&root, &sha, "art/gone.jpg")), Some((Some(b"\xff\xd8 jpeg".to_vec()), None)));
}

/// A background agent's `SendMessage` resume starts it again: one that
/// ended runs from the resume until its next notification, and one that
/// first ran in the foreground is a background task from its resume,
/// with the kind and the task of its own `Agent` call.
#[test]
fn a_resumed_agent_runs_again() {
    let at = |s: u32| format!("2026-10-16T13:{s:02}:00.000Z");
    let call = |call: &str, what: &str, s: u32| {
        json!({"type": "assistant", "uuid": format!("a-{call}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": call, "name": "Agent", "input": {"description": what, "subagent_type": "general-purpose", "prompt": "do it"}}]}})
    };
    let result = |call: &str, side: serde_json::Value, s: u32| {
        json!({"type": "user", "uuid": format!("r-{call}-{s}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]}, "toolUseResult": side})
    };
    let resume = |call: &str, id: &str, s: u32| {
        vec![
            json!({"type": "assistant", "uuid": format!("a-{call}"), "timestamp": at(s), "sessionId": "s1",
                "message": {"role": "assistant", "content": [{"type": "tool_use", "id": call, "name": "SendMessage", "input": {"to": id, "summary": "Again", "message": "more"}}]}}),
            result(call, json!({"success": true, "message": "Resuming agent", "resumedAgentId": id, "revivedAgentId": id}), s),
        ]
    };
    let done = |id: &str, s: u32| {
        json!({"type": "queue-operation", "operation": "enqueue", "timestamp": at(s), "sessionId": "s1",
            "content": format!("<task-notification>\n<task-id>{id}</task-id>\n<status>completed</status>\n<summary>Agent finished</summary>\n</task-notification>")})
    };
    let mut rows = vec![
        json!({"type": "user", "uuid": "u1", "timestamp": at(0), "sessionId": "s1", "message": {"role": "user", "content": "draw icons"}}),
        call("t1", "Draw the icons", 1),
        result("t1", json!({"isAsync": true, "status": "async_launched", "agentId": "bg"}), 1),
        done("bg", 2),
        call("t2", "Check the docs", 3),
        result("t2", json!({"status": "completed", "agentId": "fg"}), 4),
    ];
    let shells = |rows: &[serde_json::Value]| build(BuildInput { rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false }).shells;
    assert_eq!(shells(&rows).len(), 1, "a foreground agent is not a task");
    assert_eq!(shells(&rows)[0].status, "completed");

    rows.extend(resume("t3", "bg", 5));
    rows.extend(resume("t4", "fg", 6));
    let now = shells(&rows);
    assert_eq!(now.len(), 2);
    assert_eq!((now[0].id.as_str(), now[0].started.as_str(), now[0].ended.as_str(), now[0].status.as_str()), ("bg", at(5).as_str(), "", ""), "running again from the resume");
    assert!(now[1].agent && now[1].command == "general-purpose" && now[1].description == "Check the docs" && now[1].ended.is_empty());

    rows.push(done("bg", 7));
    rows.push(done("fg", 8));
    assert!(shells(&rows).iter().all(|sh| sh.status == "completed"));

    // One end is told in several rows, and some of them come after the resume
    // (2.1.358): taken for a new end, an agent at work for fifty minutes was
    // over, its session's dot went out and the display with it (December 28, 2026).
    let note = |call: &str, ms: u32| format!("<task-notification>\n<task-id>bg</task-id>\n<tool-use-id>{call}</tool-use-id>\n<status>completed</status>\n<summary>Agent finished</summary>\n<usage><duration_ms>{ms}</duration_ms></usage>\n</task-notification>");
    let queue = |operation: &str, call: &str, ms: u32, s: u32| json!({"type": "queue-operation", "operation": operation, "timestamp": at(s), "sessionId": "s1", "content": note(call, ms)});
    let given = |call: &str, ms: u32, s: u32| json!({"type": "attachment", "uuid": format!("n-{call}-{ms}"), "timestamp": at(s), "sessionId": "s1", "attachment": {"type": "queued_command", "prompt": note(call, ms)}});
    let mut rows = rows[..3].to_vec();
    rows.push(queue("enqueue", "t1", 302, 9));
    assert_eq!(shells(&rows)[0].status, "completed");
    rows.extend(resume("t5", "bg", 10));
    rows.extend([queue("remove", "t1", 302, 10), given("t1", 302, 9)]);
    assert_eq!((shells(&rows)[0].started.as_str(), shells(&rows)[0].ended.as_str()), (at(10).as_str(), ""), "the end before is not the end now");
    assert_eq!(emaki_core::build::background_started(&rows.iter().collect::<Vec<_>>()).len(), 1);
    rows.push(queue("enqueue", "t5", 4958, 11));
    assert_eq!(shells(&rows)[0].ended, at(11));
    assert!(emaki_core::build::background_started(&rows.iter().collect::<Vec<_>>()).is_empty());
}

/// A page published with the Artifact tool is the session's, once however
/// often it is published again, with its newest title; a read names a page
/// too and is not a publish.
#[test]
fn published_artifacts_are_the_sessions() {
    let at = |s: u32| format!("2026-10-16T08:{s:02}:00.000Z");
    let call = |id: &str, input: serde_json::Value, s: u32| {
        json!({"type": "assistant", "uuid": format!("a-{id}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Artifact", "input": input}]}})
    };
    let result = |id: &str, url: &str, title: &str, s: u32| {
        json!({"type": "user", "uuid": format!("r-{id}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": format!("Published at {url}")}]},
            "toolUseResult": {"url": url, "path": "/tmp/p/index.html", "artifact_id": "x", "title": title, "icon": "palette", "version": "1"}})
    };
    let rows = vec![
        json!({"type": "user", "uuid": "u1", "timestamp": at(0), "sessionId": "s1", "message": {"role": "user", "content": "show me"}}),
        call("t1", json!({"file_path": "/tmp/p/index.html", "icon": "palette"}), 1),
        result("t1", "https://claude.ai/artifact/AAA", "Icon Options", 1),
        call("t2", json!({"action": "read", "url": "https://claude.ai/artifact/BBB"}), 2),
        result("t2", "https://claude.ai/artifact/BBB", "Someone's Page", 2),
        call("t3", json!({"action": "publish", "file_path": "/tmp/p/index.html"}), 3),
        result("t3", "https://claude.ai/artifact/AAA", "Icon Options, Round Two", 3),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.artifacts.len(), 1, "{:?}", s.artifacts);
    let a = &s.artifacts[0];
    assert_eq!((a.url.as_str(), a.title.as_str(), a.icon.as_str(), a.times), ("https://claude.ai/artifact/AAA", "Icon Options, Round Two", "palette", 2));
    assert_eq!((a.first.as_str(), a.last.as_str()), (at(1).as_str(), at(3).as_str()));

    // Through the artifacts' MCP server: made, then published, its record
    // the JSON its result's text begins with; a list names pages and is
    // not one.
    let mcp = |id: &str, tool: &str, input: serde_json::Value, s: u32| {
        json!({"type": "assistant", "uuid": format!("a-{id}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": format!("mcp__claude-artifacts__{tool}"), "input": input}]}})
    };
    let said = |id: &str, text: &str, s: u32| {
        let blocks = json!([{"type": "text", "text": text}]);
        json!({"type": "user", "uuid": format!("r-{id}"), "timestamp": at(s), "sessionId": "s1",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": blocks.clone()}]},
            "toolUseResult": blocks})
    };
    let rows = vec![
        json!({"type": "user", "uuid": "u1", "timestamp": at(0), "sessionId": "s1", "message": {"role": "user", "content": "show me"}}),
        mcp("m1", "create_from_type", json!({"slug": "t", "title": "Band Options"}), 1),
        said("m1", r#"{"slug":"abc","title":"Band Options","url":"https://claude.ai/artifact/CCC","version":"1"}"#, 1),
        mcp("m2", "list_artifacts", json!({"type": "Design System"}), 2),
        said("m2", r#"{"artifacts":[],"url":"https://claude.ai/artifact/DDD"}"#, 2),
        mcp("m3", "publish_files", json!({"slug": "abc", "files": []}), 3),
        said("m3", r#"{"slug":"abc","url":"https://claude.ai/artifact/CCC","version":"2"}Once this session's watch connects…"#, 3),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.artifacts.len(), 1, "{:?}", s.artifacts);
    let a = &s.artifacts[0];
    assert_eq!((a.url.as_str(), a.title.as_str(), a.times), ("https://claude.ai/artifact/CCC", "Band Options", 2));
    assert_eq!((a.first.as_str(), a.last.as_str()), (at(1).as_str(), at(3).as_str()));
}

/// A page a subagent published is in the subagent's own transcript alone,
/// and is the session's all the same: there as soon as that file has it,
/// with the main one unchanged, and one page with what the conversation
/// published at the same address, the newest title whichever wrote it.
#[test]
fn a_subagents_artifacts_are_the_sessions() {
    let (_home, _g) = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-pages");
    let side = dir.join("pages-1").join("subagents");
    std::fs::create_dir_all(&side).unwrap();
    let at = |s: u32| format!("2026-12-11T23:{s:02}:00.000Z");
    let publish = |id: &str, title: &str, url: &str, sidechain: bool, s: u32| {
        let text = json!([{"type": "text", "text": json!({"slug": "abc", "title": title, "url": url, "version": "1"}).to_string()}]);
        let rows = [
            json!({"type": "assistant", "uuid": format!("a-{id}"), "timestamp": at(s), "sessionId": "pages-1", "isSidechain": sidechain,
                "message": {"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "mcp__claude-artifacts__publish_files", "input": {"title": title, "files": []}}]}}),
            json!({"type": "user", "uuid": format!("r-{id}"), "timestamp": at(s), "sessionId": "pages-1", "isSidechain": sidechain,
                "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": text.clone()}]}, "toolUseResult": text}),
        ];
        rows.iter().map(|r| format!("{r}\n")).collect::<String>()
    };
    let main = dir.join("pages-1.jsonl");
    let asked = json!({"type": "user", "uuid": "u1", "timestamp": at(0), "sessionId": "pages-1", "cwd": "/tmp/pages", "message": {"role": "user", "content": "design some bars"}});
    std::fs::write(&main, format!("{asked}\n")).unwrap();
    let mut live = emaki_core::build::LiveRows::new(&main);
    assert!(live.build("").artifacts.is_empty());

    // The subagent publishes: only its own file changes.
    let (bars, other) = ("https://claude.ai/artifact/BARS", "https://claude.ai/artifact/OTHER");
    std::fs::write(side.join("agent-x.jsonl"), publish("s1", "Onyx bars", bars, true, 10)).unwrap();
    let s = live.build("");
    assert_eq!(s.artifacts.iter().map(|a| (a.url.as_str(), a.title.as_str(), a.times)).collect::<Vec<_>>(), [(bars, "Onyx bars", 1)]);
    assert_eq!(s.artifacts, emaki_core::build::build_from_path(&main, "").artifacts);

    // The conversation published the page before and after it, and a
    // second subagent a page of its own in between.
    std::fs::write(&main, format!("{asked}\n{}{}", publish("m1", "First bars", bars, false, 5), publish("m2", "Bars, chosen", bars, false, 20))).unwrap();
    std::fs::write(side.join("agent-y.jsonl"), publish("s2", "Other", other, true, 15)).unwrap();
    let s = emaki_core::build::build_from_path(&main, "");
    assert_eq!(s.artifacts.iter().map(|a| (a.url.as_str(), a.title.as_str(), a.times)).collect::<Vec<_>>(), [(bars, "Bars, chosen", 3), (other, "Other", 1)]);
    assert_eq!((s.artifacts[0].first.as_str(), s.artifacts[0].last.as_str()), (at(5).as_str(), at(20).as_str()));

    // Published last by the subagent, the title is the subagent's.
    std::fs::write(side.join("agent-x.jsonl"), publish("s1", "Onyx bars", bars, true, 30)).unwrap();
    let s = emaki_core::build::build_from_path(&main, "");
    assert_eq!((s.artifacts[0].title.as_str(), s.artifacts[0].last.as_str()), ("Onyx bars", at(30).as_str()));
}

/// A transcript Claude Code moved into a background session says where
/// the conversation went on (`continued-in`), with its last rows after it.
#[test]
fn a_session_says_where_it_went_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b5a3.jsonl");
    let rows = [
        json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-16T10:00:00.000Z", "sessionId": "b5a3", "cwd": "/repo", "message": {"role": "user", "content": "hello"}}),
        json!({"type": "assistant", "uuid": "a1", "timestamp": "2026-10-16T10:00:05.000Z", "sessionId": "b5a3", "cwd": "/repo", "message": {"role": "assistant", "content": [{"type": "text", "text": "hi"}]}}),
        json!({"type": "continued-in", "timestamp": "2026-10-16T10:17:17.733Z", "sessionId": "b5a3", "continuedInSessionId": "f2b8"}),
        json!({"type": "cost-state", "sessionId": "b5a3", "totalCostUSD": 1.0}),
    ];
    std::fs::write(&path, rows.iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n") + "\n").unwrap();
    assert_eq!(peek(&path).continued_in, "f2b8");
    std::fs::write(&path, rows[..2].iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n") + "\n").unwrap();
    assert_eq!(peek(&path).continued_in, "");
}

/// Deleted, a session goes to the trash, archived so its agent lets it
/// go, with thirty days to run. Put back, it is its agent's again and
/// its days are forgotten: deleted again, they start over. Past them,
/// or deleted from the trash, every file of it is gone.
#[test]
fn a_deleted_session_waits_in_the_trash_and_comes_back_whole() {
    use emaki_core::trash;
    let _guard = isolated();
    let dir = emaki_core::paths::projects_dir().join("-tmp-trash-me");
    std::fs::create_dir_all(dir.join("bin-1").join("subagents")).unwrap();
    let path = dir.join("bin-1.jsonl");
    let rows = [
        json!({"type": "user", "uuid": "u1", "sessionId": "bin-1", "cwd": "/tmp/trash.me", "timestamp": "2026-01-01T10:00:00Z", "message": {"role": "user", "content": "hello"}}),
        json!({"type": "assistant", "uuid": "a1", "sessionId": "bin-1", "cwd": "/tmp/trash.me", "timestamp": "2026-01-01T10:00:01Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "Hi."}]}}),
    ];
    let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(&path, &text).unwrap();
    std::fs::write(dir.join("bin-1").join("subagents").join("agent-x.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    let find = |id: &str| emaki_core::adapters::index_all(0, &[]).into_iter().find(|r| r.session_id == id);

    let r = find("bin-1").unwrap();
    trash::put(&r).unwrap();
    let entry = trash::load().get(&trash::key(&r)).cloned().unwrap();
    assert!(entry.archived_here);
    assert_eq!(entry.days_left(trash::now()), 30);
    assert!(!path.exists(), "its agent lets it go");
    let kept = find("bin-1").unwrap();
    assert!(kept.archived, "Emaki keeps it");

    trash::put_back(&kept).unwrap();
    assert!(trash::load().is_empty(), "its days are forgotten");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "its agent has it again, byte for byte");
    assert!(!find("bin-1").unwrap().archived);

    // An archived session deleted stays archived when put back.
    let back = find("bin-1").unwrap();
    emaki_core::archive::release(&back).unwrap();
    let archived = find("bin-1").unwrap();
    trash::put(&archived).unwrap();
    assert!(!trash::load().get(&trash::key(&archived)).unwrap().archived_here);
    trash::put_back(&archived).unwrap();
    assert!(find("bin-1").unwrap().archived);

    trash::put(&archived).unwrap();
    let e = trash::load().get(&trash::key(&archived)).cloned().unwrap();
    assert_eq!(e.days_left(e.at + 29.5 * 86400.), 1, "one day left on its last");
    assert!(!e.due(e.at + 29.9 * 86400.) && e.due(e.at + 30. * 86400.));
    trash::purge(&archived).unwrap();
    assert!(find("bin-1").is_none(), "gone for good");
    assert!(emaki_core::archive::everything_of(&archived).is_empty());
    assert!(trash::load().is_empty());
}

/// A session copied before its first rows named a folder had a second
/// copy under its agent's folder name, which the index took for it: a
/// session deleted from the Trash came back from the other, archived.
/// One copy a session is left, the fullest; a copy with a row the
/// fullest lacks is kept beside it; and deleting removes every copy.
#[test]
fn a_session_has_one_copy_and_leaves_the_trash_whole() {
    use emaki_core::trash;
    let _guard = isolated();
    let claude = emaki_core::archive::archive_dir().join("claude");
    let stub = |id: &str| format!("{}\n", json!({"type": "permission-mode", "permissionMode": "auto", "sessionId": id}));
    let said = |id: &str, n: usize| -> String {
        (0..n).map(|i| format!("{}\n", json!({"type": "user", "uuid": format!("u{i}"), "sessionId": id, "cwd": "/tmp/web.site", "timestamp": format!("2026-01-01T10:00:0{i}Z"), "message": {"role": "user", "content": format!("message {i}")}}))).collect()
    };
    // A stub left in the agent's folder name, and the session in its own.
    std::fs::create_dir_all(claude.join("-tmp-web-site")).unwrap();
    std::fs::create_dir_all(claude.join("web.site")).unwrap();
    std::fs::write(emaki_core::archive::archive_dir().join(".layout"), "2\n").unwrap();
    std::fs::write(claude.join("-tmp-web-site/one.jsonl"), stub("one")).unwrap();
    std::fs::write(claude.join("web.site/one.jsonl"), format!("{}{}", stub("one"), said("one", 3))).unwrap();
    // One whose other copy holds a row the fuller one lacks.
    std::fs::write(claude.join("-tmp-web-site/two.jsonl"), format!("{}{}\n", said("two", 1), json!({"type": "user", "uuid": "lost", "sessionId": "two", "cwd": "/tmp/web.site", "message": {"role": "user", "content": "only here"}}))).unwrap();
    std::fs::write(claude.join("web.site/two.jsonl"), said("two", 4)).unwrap();

    let all = || emaki_core::adapters::index_all(0, &[]);
    let one = all().into_iter().find(|r| r.session_id == "one").unwrap();
    assert_eq!(one.path, claude.join("web.site/one.jsonl"), "the fullest copy stands for it");
    assert!(!claude.join("-tmp-web-site/one.jsonl").exists(), "a copy holding nothing more goes");
    assert!(claude.join("web.site/two.gen1.jsonl").exists(), "one holding more is kept beside it");
    assert_eq!(all().into_iter().find(|r| r.session_id == "two").unwrap().path, claude.join("web.site/two.jsonl"));

    for id in ["one", "two"] {
        let r = all().into_iter().find(|r| r.session_id == id).unwrap();
        trash::put(&r).unwrap();
        let r = all().into_iter().find(|r| r.session_id == id).unwrap();
        trash::purge(&r).unwrap();
        assert!(all().iter().all(|r| r.session_id != id), "{id} is gone for good, every copy of it");
    }
    assert!(trash::load().is_empty());

    // A live session's first rows name no folder: nothing is copied until
    // something is said, and then once, where its folder says.
    let dir = emaki_core::paths::projects_dir().join("-tmp-web-site");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("three.jsonl");
    std::fs::write(&path, stub("three")).unwrap();
    emaki_core::archive::sweep(&all());
    assert!(!claude.join("-tmp-web-site/three.jsonl").exists());
    // Its own records at both ends, the folder only between.
    let note = |i: usize| format!("{}\n", json!({"type": "file-history-snapshot", "messageId": format!("m{i}"), "snapshot": {"pad": "x".repeat(4000)}}));
    let text = format!("{}{}{}{}", stub("three"), (0..50).map(note).collect::<String>(), said("three", 2), (50..150).map(note).collect::<String>());
    std::fs::write(&path, text).unwrap();
    let r = all().into_iter().find(|r| r.session_id == "three").unwrap();
    assert_eq!(r.cwd, "/tmp/web.site", "the folder is read from between the ends");
    emaki_core::archive::sweep(&all());
    let slug = emaki_core::paths::project_slug("/tmp/web.site");
    assert!(claude.join(slug).join("three.jsonl").exists() && !claude.join("-tmp-web-site").join("three.jsonl").exists());
}

#[test]
fn quarto_includes_and_variables_are_pasted_in() {
    use file_core::quarto;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("_quarto.yml"), "project:\n  type: website\nwebsite:\n  title: Pingfan Hu\n").unwrap();
    fs::write(root.join("_variables.yml"), "sloan: \"[Sloan](https://sloan.org)\"\nemail:\n  info: info@x.org\n").unwrap();
    fs::create_dir_all(root.join("resources/chunks")).unwrap();
    fs::create_dir_all(root.join("posts")).unwrap();
    // An included file: its header is metadata, left out; its own include
    // is from the root; a cycle stops.
    fs::write(root.join("resources/chunks/research.qmd"), "---\ntitle: never shown\n---\n\n### Data {.about-title}\n\nFunded by {{< var sloan >}}.\n\n{{< include /resources/chunks/more.qmd >}}\n").unwrap();
    fs::write(root.join("resources/chunks/more.qmd"), "More, at {{< var email.info >}}.\n{{< include /resources/chunks/research.qmd >}}\n").unwrap();
    fs::write(root.join("posts/_aside.qmd"), "An aside.").unwrap();
    let main = root.join("posts/about.qmd");
    let text = "---\ntitle: \"About\"\nlabels:\n  kind: page\n---\n\nSite {{< meta website.title >}}, page {{< meta title >}} of kind {{< meta labels.kind >}}.\n\n{{< include /resources/chunks/research.qmd >}}\n\n{{< include _aside.qmd >}}\n\nShown: {{{< var sloan >}}}. Unknown: {{< var nope >}} {{< video https://x >}}.\n";
    let out = quarto::expand(text, &main);
    assert_eq!(quarto::project_root(&main).as_deref(), Some(root));
    assert!(out.contains("Site Pingfan Hu, page About of kind page."), "{out}");
    assert!(out.contains("### Data {.about-title}\n\nFunded by [Sloan](https://sloan.org).\n\nMore, at info@x.org."), "{out}");
    assert!(!out.contains("never shown"));
    // The cycle: the inner include of research.qmd stays as written.
    assert!(out.contains("{{< include /resources/chunks/research.qmd >}}"), "{out}");
    assert!(out.contains("An aside."));
    assert!(out.contains("Shown: {{< var sloan >}}."), "{out}");
    assert!(out.contains("Unknown: {{< var nope >}} {{< video https://x >}}."), "{out}");
    // Outside a project: no root, no variables, includes beside the file.
    let away = tempfile::tempdir().unwrap();
    fs::write(away.path().join("_aside.qmd"), "An aside.").unwrap();
    let lone = away.path().join("lone.qmd");
    assert_eq!(quarto::project_root(&lone), None);
    assert_eq!(quarto::expand("x {{< include _aside.qmd >}} {{< var sloan >}}", &lone), "x An aside. {{< var sloan >}}");
}

#[test]
fn quarto_cross_references_and_citations_resolve() {
    use file_core::quarto;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("refs.bib"), "@article{smith2020,\n  author = {Smith, John and Doe, Ann},\n  title = {{A Study}},\n  journal = {Journal of Things},\n  year = {2020},\n  volume = {4}, number = 2,\n  pages = {1--9}\n}\n@book{lee, author = \"Kim Lee and Bo Park and Cy Roe\", title = {Book}, publisher = {Press}, date = {2019-05-01}}\n").unwrap();
    let main = root.join("doc.qmd");
    let text = "---\ntitle: Doc\nbibliography: refs.bib\n---\n\n## Intro {#sec-intro}\n\nSee @fig-cat and @tbl-n, [@fig-cat; @fig-dog], and [-@fig-dog]. Also @eq-e, @sec-intro and @fig-none.\n\n![A cat](cat.png){#fig-cat width=\"50%\"}\n\n![A dog](dog.png){#fig-dog}\n\n| a |\n|---|\n| 1 |\n\n: Numbers {#tbl-n}\n\n$$\nE = mc^2\n$$ {#eq-e}\n\nAs @smith2020 found [see @lee, p. 3; -@smith2020], unlike [@nobody]. Mail a@b.com stays. `@fig-cat` in code stays.\n\n```{r}\n#| label: fig-plot\nx <- \"@fig-cat\"\n```\n\nThen @fig-plot.\n";
    let out = quarto::expand(text, &main);
    assert!(out.starts_with("---\ntitle: Doc\nbibliography: refs.bib\n---\n"), "{out}");
    assert!(out.contains("See Figure 1 and Table 1, Figure 1, Figure 2, and 2. Also Equation 1, Section “Intro” and **?@fig-none**."), "{out}");
    assert!(out.contains("![Figure 1: A cat](cat.png){#fig-cat width=\"50%\"}"), "{out}");
    assert!(out.contains("![Figure 2: A dog](dog.png){#fig-dog}"), "{out}");
    assert!(out.contains("*Table 1: Numbers*"), "{out}");
    assert!(out.contains("E = mc^2\n\\tag{1}\n$$\n"), "{out}");
    assert!(out.contains("As Smith and Doe (2020) found (see Lee et al. 2019, p. 3; 2020), unlike (**nobody?**)."), "{out}");
    assert!(out.contains("Mail a@b.com stays. `@fig-cat` in code stays."), "{out}");
    assert!(out.contains("x <- \"@fig-cat\""), "{out}");
    assert!(out.contains("Then Figure 3."), "{out}");
    assert!(out.contains("## References\n\nLee, K., Park, B., & Roe, C. (2019). Book. *Press*.\n\nSmith, J., & Doe, A. (2020). A Study. *Journal of Things*, 4(2), 1–9."), "{out}");
    // Numbered sections, the document's own words, and no bibliography:
    // an `@word` is no citation.
    let text = "---\nnumber-sections: true\ncrossref:\n  fig-title: Fig.\n---\n\n# One\n\n## Two {#sec-two}\n\n![x](x.png){#fig-x}\n\nIn @sec-two, @fig-x; ping @someone.\n";
    let out = quarto::expand(text, &main);
    assert!(out.contains("In Section 1.1, Fig. 1; ping @someone."), "{out}");
    assert!(!out.contains("References"));
    // The headings carry their numbers, an unnumbered one none and no
    // count; a theorem opens with its lead; a callout of a numbered kind
    // is titled by its number, from `title=`, its first heading, or alone.
    let text = "---\nnumber-sections: true\n---\n\n# One\n\n# Preface {.unnumbered}\n\n## Two {#sec-two}\n\n::: {#thm-main name=\"Main\"}\nEvery $x$ is fine.\n:::\n\n::: {#lem-small}\n\n- a list first\n:::\n\n::: {#tip-a .callout-tip title=\"Use it\"}\nBody.\n:::\n\n::: {#nte-b .callout-note}\n## Heads up\nBody.\n:::\n\n::: {#wrn-c .callout-warning}\nBody.\n:::\n\nSee @thm-main, @lem-small, @tip-a and @wrn-c.\n";
    let out = quarto::expand(text, &main);
    assert!(out.contains("# 1 One\n"), "{out}");
    assert!(out.contains("# Preface {.unnumbered}\n"), "{out}");
    assert!(out.contains("## 1.1 Two {#sec-two}\n"), "{out}");
    assert!(out.contains("::: {#thm-main name=\"Main\"}\n**Theorem 1 (Main)** Every $x$ is fine."), "{out}");
    assert!(out.contains("::: {#lem-small}\n\n**Lemma 1**\n\n- a list first"), "{out}");
    assert!(out.contains("title=\"Tip 1: Use it\""), "{out}");
    assert!(out.contains("## Note 1: Heads up\n"), "{out}");
    assert!(out.contains("::: {#wrn-c .callout-warning title=\"Warning 1\"}\nBody."), "{out}");
    assert!(out.contains("See Theorem 1, Lemma 1, Tip 1 and Warning 1."), "{out}");
    // An aside leaves its paragraph for a margin note just before it;
    // one in code stays.
    let text = "Words here [a *note* with [a link](u)]{.aside} and more.\n\n```\n[kept]{.aside}\n```\n";
    let out = quarto::expand(text, &main);
    assert!(out.starts_with("::: {.column-margin}\na *note* with [a link](u)\n:::\n\nWords here and more.\n"), "{out}");
    assert!(out.contains("[kept]{.aside}"), "{out}");
    // A caption with a link or a citation in it is still numbered.
    let out = quarto::expand("![A [map](m.html) after [@lee]](a.png){#fig-a}\n\nSee @fig-a.\n", &main);
    assert!(out.contains("![Figure 1: A [map](m.html) after [@lee]](a.png){#fig-a}"), "{out}");
    // A converted document's headings lose the ids it was given.
    assert_eq!(quarto::bare_headings("# One {#sec-one}\n\n## Two {#sec-two .unnumbered}\n\n```\n# kept {#x}\n```\nText {#y}\n"), "# One\n\n## Two\n\n```\n# kept {#x}\n```\nText {#y}\n");
}

#[test]
fn a_helper_runs_on_a_model_its_agent_still_lists() {
    use emaki_core::config::{Explain, FAST_CLAUDE};
    use emaki_core::explain::helper_model;
    use emaki_core::model::AgentId;
    use emaki_core::options::{ModelChoice, Options};
    let (_home, _g) = isolated();
    let model = |key: &str, detail: &str| ModelChoice { key: key.into(), label: key.into(), detail: detail.into(), resolved: key.into(), ..Default::default() };
    let chose = |claude: &str, codex: &str| Explain { model: claude.into(), codex_model: codex.into(), ..Explain::default() };
    // No list heard yet: the fast one Emaki knows, and what was chosen.
    assert_eq!(helper_model(&Explain::default(), AgentId::ClaudeCode).as_deref(), Some(FAST_CLAUDE));
    assert_eq!(helper_model(&chose("opus", ""), AgentId::ClaudeCode).as_deref(), Some("opus"));
    assert_eq!(helper_model(&Explain::default(), AgentId::Codex), None);
    // The list's own fast one, and a model chosen once and gone from it
    // falls back to that.
    Options { models: vec![model("opus", "For complex work"), model("haiku", "Fastest for quick answers")], ..Options::default() }.remember(AgentId::ClaudeCode);
    assert_eq!(helper_model(&Explain::default(), AgentId::ClaudeCode).as_deref(), Some("haiku"));
    assert_eq!(helper_model(&chose(FAST_CLAUDE, ""), AgentId::ClaudeCode).as_deref(), Some("haiku"));
    assert_eq!(helper_model(&chose("opus", ""), AgentId::ClaudeCode).as_deref(), Some("opus"));
    assert_eq!(helper_model(&chose("claude-opus-3", ""), AgentId::ClaudeCode).as_deref(), Some("haiku"));
    // Haiku 4.5, which every settings file had before there was a choice, is no choice.
    assert_eq!(helper_model(&chose("claude-haiku-4-5", ""), AgentId::ClaudeCode).as_deref(), Some(FAST_CLAUDE));
    // Codex: the first it calls fast, and a chosen one while listed.
    Options { models: vec![model("gpt-big", "Most capable"), model("gpt-small", "Fast and affordable")], ..Options::default() }.remember(AgentId::Codex);
    assert_eq!(helper_model(&Explain::default(), AgentId::Codex).as_deref(), Some("gpt-small"));
    assert_eq!(helper_model(&chose("", "gpt-big"), AgentId::Codex).as_deref(), Some("gpt-big"));
    assert_eq!(helper_model(&chose("", "gpt-retired"), AgentId::Codex).as_deref(), Some("gpt-small"));
    // The Antigravity CLI's list has names alone, and its choice is its own.
    let agy = |key: &str| Explain { model: "opus".into(), antigravity_model: key.into(), ..Explain::default() };
    assert_eq!(helper_model(&agy(""), AgentId::Antigravity), None);
    Options { models: vec![model("gemini-4-hydrogen", ""), model("gemini-helium", "")], ..Options::default() }.remember(AgentId::Antigravity);
    assert_eq!(helper_model(&agy(""), AgentId::Antigravity).as_deref(), Some("gemini-helium"));
    assert_eq!(helper_model(&agy("gemini-4-hydrogen"), AgentId::Antigravity).as_deref(), Some("gemini-4-hydrogen"));
    assert_eq!(helper_model(&agy("gemini-retired"), AgentId::Antigravity).as_deref(), Some("gemini-helium"));
}

#[test]
fn every_agent_the_copilot_asks_is_one_of_the_windows() {
    use emaki_core::explain::{explains, studio_agent, window_agent};
    for agent in copilot::Agent::ALL {
        let ours = window_agent(agent);
        assert_eq!(studio_agent(ours), Some(agent));
        // Settings goes to its page to install it and sign in.
        assert!(emaki_core::agents::by_id(ours.as_str()).is_some_and(|a| !a.sign_in.is_empty()));
    }
    // A session of the Antigravity CLI's has nobody to explain it yet.
    assert!(!explains(window_agent(copilot::Agent::Antigravity)));
}

#[test]
fn a_comparison_expanded_has_every_line() {
    use emaki_core::git::{self, Row, State};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&root).env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@t").output().unwrap().status.success());
    let lines = |changed: Option<usize>| (1..=30).map(|n| if Some(n) == changed { "changed".to_string() } else { format!("line {n}") }).collect::<Vec<_>>().join("\n") + "\n";
    git(&["init", "-q"]);
    std::fs::write(root.join("f.txt"), lines(None)).unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    std::fs::write(root.join("f.txt"), lines(Some(15))).unwrap();
    // As it is, the stretch around the change under its head.
    let d = git::diff(&root, &root.join("f.txt"), State::Modified);
    assert!(matches!(d.rows[0], Row::Hunk(_)) && d.rows.len() < 10, "{:?}", d.rows);
    // Expanded, every line and no head, the changed words where they are.
    let w = git::diff_in(&root, &root.join("f.txt"), State::Modified, None, git::Lines { whole: true, all: false });
    assert_eq!(w.rows.len(), 30);
    assert!(!w.rows.iter().any(|r| matches!(r, Row::Hunk(_))));
    assert_eq!(w.rows[0], Row::Same { old: 1, new: 1, text: "line 1".into() });
    assert_eq!(w.rows[14], Row::Changed { left: Some((15, "line 15".into())), right: Some((15, "changed".into())) });
    assert!(w.words.contains_key(&14), "{:?}", w.words);
    git(&["commit", "-q", "-am", "two"]);
    let sha = git::log(&root, 1)[0].sha.clone();
    assert_eq!(git::commit_diff_in(&root, &sha, "f.txt", None, git::Lines { whole: true, all: false }).rows, w.rows);
}

#[test]
fn a_monitor_runs_through_its_events_and_ends_at_its_status() {
    let mut rows = vec![
        json!({"type": "user", "uuid": "u1", "sessionId": "s1", "timestamp": "2026-01-01T10:00:00Z", "message": {"role": "user", "content": "watch it"}}),
        json!({"type": "assistant", "uuid": "a1", "parentUuid": "u1", "sessionId": "s1", "timestamp": "2026-01-01T10:00:01Z", "message": {"role": "assistant", "content": [
            {"type": "tool_use", "id": "t1", "name": "Monitor", "input": {"command": "until done; do sleep 3; done", "description": "the build finishing", "timeout_ms": 600000}}
        ]}}),
        json!({"type": "user", "uuid": "u2", "parentUuid": "a1", "sessionId": "s1", "timestamp": "2026-01-01T10:00:02Z",
            "toolUseResult": {"taskId": "bm1", "timeoutMs": 600000, "persistent": false},
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "Monitor started (task bm1, expires in 10m)"}]}}),
        json!({"type": "queue-operation", "operation": "enqueue", "sessionId": "s1", "timestamp": "2026-01-01T10:01:00Z",
            "content": "<task-notification>\n<task-id>bm1</task-id>\n<summary>Monitor event: \"the build finishing\"</summary>\n<event>step one passed</event>\n</task-notification>"}),
    ];
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.shells.len(), 1);
    let m = &s.shells[0];
    assert!(m.monitor && !m.agent);
    assert_eq!((m.description.as_str(), m.timeout_ms), ("the build finishing", 600000));
    assert!(m.ended.is_empty(), "an event does not end it");
    assert_eq!(m.events, vec!["step one passed".to_string()]);

    rows.push(json!({"type": "queue-operation", "operation": "enqueue", "sessionId": "s1", "timestamp": "2026-01-01T10:02:00Z",
        "content": "<task-notification>\n<task-id>bm1</task-id>\n<output-file>/tmp/bm1.output</output-file>\n<status>completed</status>\n<summary>Monitor \"the build finishing\" stream ended</summary>\n<event>all done</event>\n</task-notification>"}));
    let s = build(BuildInput { rows: &rows, transcript_path: "/x/s1.jsonl", cwd_hint: "", nested: false });
    assert_eq!(s.shells[0].status, "completed");
    assert!(!s.shells[0].ended.is_empty());
    assert_eq!(s.shells[0].events.last().map(String::as_str), Some("all done"));
}

#[test]
fn what_covers_the_prompt_is_named_and_says_what_esc_does() {
    use emaki_core::driver::{cover_on_screen, held_on_screen, prompt_words, Held};
    let rule = "─".repeat(70);
    let background = format!("  conversation above\n{rule}\n  Background\n  1 active shell\n\n  ❯ ● the speech and post-processing test run finishing   running\n\n  ↑/↓ to select · Enter to view · x to stop · Esc to close\n");
    assert_eq!(cover_on_screen(&background).as_deref(), Some("Background"));
    assert_eq!(held_on_screen(&background), Held::Covered("Background".into()));
    let details = format!("{rule}\n  Monitor details\n\n  Status:  running\n\n  ← to go back · Esc/Enter/Space to close\n");
    assert_eq!(cover_on_screen(&details).as_deref(), Some("Monitor details"));
    let prompt = format!("  hello\n{rule}\n❯ \n{rule}\n  auto mode on (shift+tab to cycle) · Esc to close\n");
    assert_eq!(cover_on_screen(&prompt), None, "a prompt on the screen is not covered");
    assert_eq!(held_on_screen("  something nobody has seen\n"), Held::Other);
    // The question whether to trust a folder (2.1.317) says what Esc does
    // at its foot, but Esc there is "No, exit": not a panel to close.
    let trust = format!("{rule}\n Accessing workspace:\n\n /tmp/new-repo\n\n Quick safety check: Is this a project you created or one you trust?\n\n Security guide\n\n ❯ No, exit\n   Yes, I trust this folder\n\n Enter to confirm · Esc to cancel\n");
    assert!(emaki_core::driver::trust_on_screen(&trust));
    assert_eq!(cover_on_screen(&trust), None);
    assert_eq!(held_on_screen(&trust), Held::Other);

    let typed = format!("{rule}\n❯ [Image #4][Pasted text #5 +15 lines]\n{rule}\n");
    assert_eq!(prompt_words(&typed).as_deref(), Some("[Image #4][Pasted text #5 +15 lines]"));
    assert_eq!(prompt_words(&prompt).as_deref(), Some(""));
    assert_eq!(prompt_words(&background), None);
}

#[test]
fn claude_codes_own_notes_are_told_from_the_conversation() {
    use emaki_core::driver::notes_on_screen;
    let rule = "─".repeat(90);
    let limit = format!("{:>90}", "You've used 90% of your Fable limit · resets Nov 3 at 12am (Australia/Melbourne)");
    let working = format!("* Catapulting… (3m 53s · ↓ 18.4k tokens)\n  ⎿  Tip: Use /btw to ask a quick side question\n{limit}\n{rule}\n❯ \n{rule}\n");
    let notes = notes_on_screen(&working);
    assert_eq!(notes.len(), 1, "a tip is left out");
    assert!(notes[0].text.starts_with("You've used 90%"));

    // The agent's own words over the prompt are the conversation.
    let plain = format!("● The row code is in place.\n\n{rule}\n❯ \n{rule}\n");
    assert!(notes_on_screen(&plain).is_empty());
    let indented = format!("      a line of a table the agent wrote\n{rule}\n❯ \n{rule}\n");
    assert!(notes_on_screen(&indented).is_empty(), "not set to the right");

    // What the composer's pills already show is not news.
    for setting in ["● high · /effort", "Max effort · Fable · /effort to change", "Opus 5.5 · /model", "auto mode on (shift+tab to cycle)"] {
        let screen = format!("{setting:>90}\n{rule}\n❯ \n{rule}\n");
        assert!(notes_on_screen(&screen).is_empty(), "{setting}");
    }
    let usage = format!("{:>90}\n{rule}\n❯ \n{rule}\n", "Approaching usage limit · resets Nov 3 · Run /usage-credits to raise the cap");
    assert_eq!(notes_on_screen(&usage).len(), 1, "a command named in news is still news");
}

#[test]
fn a_warning_under_the_prompt_is_read_whole() {
    use emaki_core::driver::warning_on_screen;
    let rule = "─".repeat(96);
    let (yellow, gray, reset) = ("\x1b[38;2;255;193;7m", "\x1b[38;2;153;153;153m", "\x1b[0m");
    // Wrapped at the width, as Claude Code 2.1.322 drew it, with the
    // status line and the mode's line under it.
    let screen = format!(
        "· Cooking… (8m 28s · ↓ 20.4k tokens)\n{rule}\n❯ \n{rule}\n  {yellow}⚠ Usage limit reached · wrapping up{reset}{gray} · limit resets 11:40pm · clau.de/wrap-up · /upgrade to{reset}\n  {gray}keep using Claude Code{reset}\n  Context 64% | 5h: 99% (1m) | 7d: 23% (5d0h)\n  ▸▸ auto mode on (shift+tab to cycle) · ← 2 agents\n"
    );
    let w = warning_on_screen(&screen).expect("the warning");
    assert_eq!(w.title, "Usage limit reached · wrapping up");
    assert_eq!(w.color, Some(0xFFC107));
    assert_eq!(w.detail, "limit resets 11:40pm · clau.de/wrap-up · /upgrade to keep using Claude Code");
    // Read without colors, it is told at its first "·".
    let plain = format!("{rule}\n❯ \n{rule}\n  ⚠ Usage limit reached · limit resets 11:40pm\n  Context 64% | 5h: 99% (1m)\n");
    let w = warning_on_screen(&plain).unwrap();
    assert_eq!((w.title.as_str(), w.detail.as_str()), ("Usage limit reached", "limit resets 11:40pm"));
    // None where the footer has none, and a "⚠" over the prompt is the
    // conversation's.
    assert_eq!(warning_on_screen(&format!("{rule}\n❯ \n{rule}\n  Context 64% | 5h: 40% (3h)\n")), None);
    assert_eq!(warning_on_screen(&format!("● ⚠ careful here\n{rule}\n❯ \n{rule}\n  Context 64%\n")), None);
}

#[test]
fn a_confirmed_move_is_where_a_gone_folder_is_now() {
    let (_home, _g) = isolated();
    let root = tempfile::tempdir().unwrap();
    let (old, new) = (root.path().join("software").join("emaki"), root.path().join("alkaline").join("emaki"));
    fs::create_dir_all(new.join("crates")).unwrap();
    let (old_s, new_s) = (old.to_string_lossy().to_string(), new.to_string_lossy().to_string());
    assert!(emaki_core::moves::load().now(&old_s).is_none(), "nothing confirmed, nothing moved");
    emaki_core::moves::record(&old_s, &new_s).unwrap();
    let moves = emaki_core::moves::load();
    assert_eq!(moves.now(&old_s).as_deref(), Some(new_s.as_str()));
    // A folder inside the one moved goes with it.
    assert_eq!(moves.now(&old.join("crates").to_string_lossy()).as_deref(), Some(new.join("crates").to_string_lossy().as_ref()));
    // A folder that only shares the start of the name is not inside it.
    assert!(moves.now(&format!("{old_s}-lol")).is_none());
    // One made again at the old path is its own.
    fs::create_dir_all(&old).unwrap();
    assert!(moves.now(&old_s).is_none());
}

#[test]
fn a_gone_folder_is_looked_for_where_its_parent_went() {
    let (_home, _g) = isolated();
    let root = tempfile::tempdir().unwrap();
    // Joined a part at a time, so the separators are the system's, as a
    // folder a session names has them: on Windows "\\", never a "/" inside.
    let at = |p: &str| p.split('/').fold(root.path().to_path_buf(), |a, c| a.join(c)).to_string_lossy().to_string();
    for p in ["alkaline/emaki", "alkaline/kotoba", "papers/emaki"] {
        fs::create_dir_all(root.path().join(p)).unwrap();
    }
    // `software` was renamed `alkaline`: one session has been begun in
    // the new `emaki`, none yet in the new `kotoba`.
    let survey = emaki_core::moves::survey([at("software/emaki"), at("software/kotoba"), at("alkaline/emaki")].iter().map(String::as_str));
    assert!(survey.gone.contains(&at("software/emaki")) && survey.gone.contains(&at("software/kotoba")));
    assert!(!survey.gone.contains(&at("alkaline/emaki")));
    // Two live folders named `emaki` would make the name no guide.
    let two = emaki_core::moves::survey([at("software/emaki"), at("alkaline/emaki"), at("papers/emaki")].iter().map(String::as_str));
    assert!(two.to.get(&at("software/emaki")).is_none(), "{:?}", two.to);
    assert_eq!(survey.to.get(&at("software/emaki")), Some(&at("alkaline/emaki")));
    assert_eq!(survey.to.get(&at("software/kotoba")), Some(&at("alkaline/kotoba")), "the parent's move says where");
    // A folder whose parent is still there is not taken for another of
    // its name.
    fs::create_dir_all(root.path().join("old")).unwrap();
    let kept = emaki_core::moves::survey([at("old/kotoba"), at("alkaline/kotoba")].iter().map(String::as_str));
    assert!(kept.to.is_empty(), "{:?}", kept.to);
    // Once a move is confirmed, its parent's move is offered for the rest.
    emaki_core::moves::record(&at("software/emaki"), &at("alkaline/emaki")).unwrap();
    let after = emaki_core::moves::survey([at("software/kotoba")].iter().map(String::as_str));
    assert_eq!(after.to.get(&at("software/kotoba")), Some(&at("alkaline/kotoba")));
}

#[cfg(unix)]
#[test]
fn a_renamed_folder_is_known_by_its_identity() {
    let (_home, _g) = isolated();
    let root = tempfile::tempdir().unwrap();
    let (old, new) = (root.path().join("emaki"), root.path().join("emaki-2"));
    fs::create_dir_all(&old).unwrap();
    let (old_s, new_s) = (old.to_string_lossy().to_string(), new.to_string_lossy().to_string());
    // Seen while it was there, then renamed in place: its parent is
    // still there and its name is not the same, so only its identity
    // says where it went.
    assert!(emaki_core::moves::survey([old_s.as_str()]).gone.is_empty());
    fs::rename(&old, &new).unwrap();
    let survey = emaki_core::moves::survey([old_s.as_str(), new_s.as_str()]);
    assert_eq!(survey.to.get(&old_s), Some(&new_s));
    // A Mac finds it with no session begun in the new folder.
    if cfg!(target_os = "macos") {
        let alone = emaki_core::moves::survey([old_s.as_str()]);
        let found = alone.to.get(&old_s).map(|p| fs::canonicalize(p).unwrap());
        assert_eq!(found, Some(fs::canonicalize(&new).unwrap()));
    }
}

#[test]
fn a_moved_session_is_listed_where_its_folder_went_and_archived_where_it_was() {
    let (_home, _g) = isolated();
    let root = tempfile::tempdir().unwrap();
    let (old, new) = (root.path().join("software").join("proj"), root.path().join("alkaline").join("proj"));
    fs::create_dir_all(&new).unwrap();
    let (old_s, new_s) = (old.to_string_lossy().to_string(), new.to_string_lossy().to_string());
    let dir = archive::claude_project_dir(&old_s).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let mut rows = user("hello", "2026-11-01T00:00:00Z");
    rows["cwd"] = json!(old_s);
    rows["sessionId"] = json!("moved-1");
    fs::write(dir.join("moved-1.jsonl"), format!("{rows}\n")).unwrap();
    let find = || emaki_core::adapters::index_all(0, &[]).into_iter().find(|r| r.session_id == "moved-1").unwrap();
    let before = find();
    assert!(before.moved.is_empty());
    assert_eq!(before.folder(), old_s);
    emaki_core::moves::record(&old_s, &new_s).unwrap();
    let after = find();
    assert_eq!(after.cwd, old_s, "the transcript's folder stands");
    assert_eq!(after.folder(), new_s);
    assert_eq!(after.project(), emaki_core::paths::project_slug(&new_s));
    // The archive keeps the copy in the old folder's project, where every
    // earlier sweep put it.
    archive::sweep(std::slice::from_ref(&after));
    let slug = emaki_core::paths::project_slug(&old_s);
    assert!(archive::archive_dir().join("claude").join(&slug).join("moved-1.jsonl").exists());
}

#[test]
fn a_move_taken_back_is_not_found_again() {
    let (_home, _g) = isolated();
    let root = tempfile::tempdir().unwrap();
    // Joined a part at a time, so the separators are the system's, as a
    // folder a session names has them: on Windows "\\", never a "/" inside.
    let at = |p: &str| p.split('/').fold(root.path().to_path_buf(), |a, c| a.join(c)).to_string_lossy().to_string();
    for p in ["alkaline/emaki", "alkaline/kotoba"] {
        fs::create_dir_all(root.path().join(p)).unwrap();
    }
    let folders = [at("software/emaki"), at("software/kotoba"), at("alkaline/emaki")];
    let survey = emaki_core::moves::survey(folders.iter().map(String::as_str));
    assert_eq!(survey.to.get(&at("software/emaki")), Some(&at("alkaline/emaki")));
    emaki_core::moves::record(&at("software/emaki"), &at("alkaline/emaki")).unwrap();
    emaki_core::moves::take_back(&at("software/emaki")).unwrap();
    let moves = emaki_core::moves::load();
    assert!(moves.now(&at("software/emaki")).is_none(), "listed where its transcript says again");
    let again = emaki_core::moves::survey(folders.iter().map(String::as_str));
    assert!(again.to.get(&at("software/emaki")).is_none(), "{:?}", again.to);
    assert!(again.gone.contains(&at("software/emaki")));
    // The one taken back says nothing of its parent's move.
    assert!(again.to.get(&at("software/kotoba")).is_none(), "{:?}", again.to);
}

#[test]
fn a_remote_session_is_listed_under_its_computer_and_never_archived_here() {
    let (_home, _g) = isolated();
    let d = emaki_core::remote::add("mac-mini.local", "me", 0, "").unwrap();
    assert_eq!(d.id, "mac-mini");
    let dir = emaki_core::remote::claude_projects(&d.id).join("-Users-me-proj");
    fs::create_dir_all(&dir).unwrap();
    let mut rows = user("hello there", "2026-11-01T00:00:00Z");
    rows["cwd"] = json!("/Users/me/proj");
    rows["sessionId"] = json!("dev-1");
    fs::write(dir.join("dev-1.jsonl"), format!("{rows}\n")).unwrap();
    let find = || emaki_core::adapters::index_all(0, &[]).into_iter().find(|r| r.session_id == "dev-1");
    let r = find().expect("the remote's session is listed");
    assert_eq!(r.cwd, "ssh://mac-mini/Users/me/proj");
    assert_eq!(r.remote_id(), Some("mac-mini"));
    assert!(!r.archived);
    // Its project is the remote's, apart from a folder of that path here.
    assert_ne!(r.project(), emaki_core::paths::project_slug("/Users/me/proj"));
    // The copy is its archive: nothing goes into Emaki's own.
    archive::sweep(std::slice::from_ref(&r));
    assert!(fs::read_dir(archive::archive_dir().join("claude")).map(|mut d| d.next().is_none()).unwrap_or(true));
    // A remote removed takes its sessions out of the lists, and back with it.
    emaki_core::remote::remove(&d.id).unwrap();
    assert!(find().is_none());
    emaki_core::remote::add("mac-mini.local", "me", 0, "").unwrap();
    assert!(find().is_some());
}

/// A link that fails to connect is never left at Connecting: a computer
/// that does not answer is knocked on, one whose knock was answered and
/// still did not let ssh through is tried by a new connection, and only
/// what ssh or its keys explain waits longer.
#[test]
fn a_link_that_cannot_connect_knows_what_to_do_next() {
    use emaki_core::remote::{retry_for, ssh_error, Retry, KEY_CHANGED, UNREACHABLE};
    let timed_out = ssh_error("ssh: connect to host air.local port 22: Operation timed out\n", Some(255));
    assert_eq!(timed_out, UNREACHABLE);
    // Asleep, off or away: knocked on.
    assert_eq!(retry_for(&timed_out, true, false), Retry::Knock);
    // Its port answered, and ssh's own way to it did not: a connection
    // shared from before, or an address that leads nowhere. Knocked on
    // again, the knock was answered at once, and so on for good.
    assert_eq!(retry_for(&timed_out, true, true), Retry::Afresh);
    // A connection cut, closed or broken is tried again soon, not after
    // two minutes.
    for said in ["Connection closed by 192.0.2.10 port 22\n", "kex_exchange_identification: read: Connection reset by peer\n", "mux_client_request_session: read from master failed: Broken pipe\n"] {
        assert_eq!(retry_for(&ssh_error(said, Some(255)), true, false), Retry::Afresh, "{said}");
    }
    // What the person has to put right waits longer, answered or not.
    for said in ["ssh: connect to host air.local port 22: Connection refused\n", "me@air.local: Permission denied (publickey,password).\n", "Host key verification failed.\n"] {
        assert_eq!(retry_for(&ssh_error(said, Some(255)), true, true), Retry::Later, "{said}");
    }
    assert_eq!(retry_for(KEY_CHANGED, true, false), Retry::Later);
    // A name never reached is a mistake; one reached before is asleep.
    let no_name = ssh_error("ssh: Could not resolve hostname air.local: nodename nor servname provided, or not known\n", Some(255));
    assert_eq!(retry_for(&no_name, false, false), Retry::Later);
    assert_eq!(retry_for(&no_name, true, false), Retry::Knock);
}

/// This computer's sleep is told by the wall's clock passing the steady
/// one, which stands still while it sleeps.
#[test]
fn this_computer_sleeping_is_told_by_its_clocks() {
    use emaki_core::remote::slept_between;
    use std::time::Duration;
    let s = Duration::from_secs;
    assert!(!slept_between(s(1), s(1)));
    assert!(!slept_between(s(1), s(3)), "a second's drift of the wall's clock is not a sleep");
    assert!(slept_between(s(1), s(600)));
    assert!(!slept_between(s(5), Duration::ZERO), "the wall's clock set back is not a sleep");
}

/// The address a knock was answered at is given to ssh as its `HostName`
/// takes it: a link-local address with its scope, the `%` doubled.
#[test]
fn an_address_is_written_as_ssh_takes_it() {
    use emaki_core::remote::ssh_host_name;
    use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6};
    assert_eq!(ssh_host_name(&"192.0.2.10:22".parse().unwrap()), "192.0.2.10");
    assert_eq!(ssh_host_name(&"[2001:db8::1]:22".parse().unwrap()), "2001:db8::1");
    let scoped = SocketAddr::V6(SocketAddrV6::new("fe80::1".parse::<Ipv6Addr>().unwrap(), 22, 0, 9));
    assert_eq!(ssh_host_name(&scoped), "fe80::1%%9");
}

/// A file another program moves, or whose folder it renames, is found
/// where it went through the handle kept open on it; and what moved is
/// the folder, not the file under it. Not on Windows, which refuses to
/// rename a folder over an open file, and where nothing is held.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn an_open_file_is_found_where_it_was_moved() {
    use emaki_core::fsops::{what_moved, where_now};
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let old = root.join("2026-11-05-unsw").join("README.md");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "x").unwrap();
    let file = std::fs::File::open(&old).unwrap();
    std::fs::rename(root.join("2026-11-05-unsw"), root.join("2026-11-06-unsw")).unwrap();
    let new = root.join("2026-11-06-unsw").join("README.md");
    assert_eq!(where_now(&file), Some(new.clone()));
    assert_eq!(what_moved(&old, &new), (root.join("2026-11-05-unsw"), root.join("2026-11-06-unsw")));
    assert_eq!(what_moved(&root.join("a.md"), &root.join("b.md")), (root.join("a.md"), root.join("b.md")));
}

#[test]
fn names_order_as_finder_has_them() {
    use emaki_core::files::name_order;
    let mut names = vec![
        "iShot_2026-11-27_18.06.09.png",
        "Shot 10.png",
        "iShot_2026-11-23_22.08.42.png",
        "shot 2.png",
        "iShot_2026-11-26_00.32.14.png",
        "Shot 1.png",
    ];
    names.sort_by_cached_key(|n| name_order(n));
    assert_eq!(names, ["iShot_2026-11-23_22.08.42.png", "iShot_2026-11-26_00.32.14.png", "iShot_2026-11-27_18.06.09.png", "Shot 1.png", "shot 2.png", "Shot 10.png"]);
}

/// A pull with files in the way goes through when they already are what
/// it brings (copied from another computer before they were committed
/// there), and leaves the checkout clean; with any other file in the
/// way it stops, naming it, and changes nothing.
#[test]
fn a_pull_takes_files_already_as_it_brings_them() {
    use emaki_core::git;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let run = |at: &std::path::Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main", "-c", "core.autocrlf=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let said = |at: &std::path::Path, args: &[&str]| String::from_utf8_lossy(&std::process::Command::new("git").arg("-C").arg(at).args(args).output().unwrap().stdout).trim().to_string();
    run(&root, &["init", "-q", "--bare", "origin.git"]);
    let (work, other) = (root.join("work"), root.join("other"));
    run(&root, &["clone", "-q", "origin.git", "other"]);
    run(&other, &["config", "core.autocrlf", "false"]);
    std::fs::write(other.join("a.txt"), "one\n").unwrap();
    std::fs::write(other.join("b.txt"), "two\n").unwrap();
    run(&other, &["add", "."]);
    run(&other, &["commit", "-q", "-m", "first"]);
    run(&other, &["push", "-q", "-u", "origin", "main"]);
    run(&root, &["clone", "-q", "origin.git", "work"]);
    run(&work, &["config", "core.autocrlf", "false"]);

    // The other computer changes a.txt, adds c.txt and commits; the same
    // files were copied here first. b.txt changes there too, untouched here.
    for at in [&other, &work] {
        std::fs::write(at.join("a.txt"), "one more\n").unwrap();
        std::fs::write(at.join("c.txt"), "three\n").unwrap();
    }
    std::fs::write(other.join("b.txt"), "two more\n").unwrap();
    run(&other, &["add", "."]);
    run(&other, &["commit", "-q", "-m", "second"]);
    run(&other, &["push", "-q", "origin", "main"]);
    assert_eq!(git::fetch(&work), Ok(()));
    assert_eq!(git::pull(&work, "main"), Ok(()));
    assert_eq!(said(&work, &["rev-parse", "main"]), said(&other, &["rev-parse", "main"]));
    assert_eq!(said(&work, &["status", "--porcelain"]), "", "nothing left changed");
    assert_eq!(std::fs::read_to_string(work.join("b.txt")).unwrap(), "two more\n");

    // A change here the pull does not bring stops it, named, and stays.
    std::fs::write(other.join("a.txt"), "theirs\n").unwrap();
    run(&other, &["commit", "-q", "-am", "third"]);
    run(&other, &["push", "-q", "origin", "main"]);
    std::fs::write(work.join("a.txt"), "mine\n").unwrap();
    assert_eq!(git::fetch(&work), Ok(()));
    let before = said(&work, &["rev-parse", "main"]);
    assert_eq!(git::pull(&work, "main"), Err(git::PullStop::InTheWay(vec!["a.txt".into()])));
    assert_eq!(said(&work, &["rev-parse", "main"]), before);
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "mine\n");

    // Stashed and continued, as GitHub Desktop offers: the pull goes,
    // and the change, a new file with it, waits in the stash of changes
    // left on the branch.
    run(&work, &["config", "user.name", "t"]);
    run(&work, &["config", "user.email", "t@t"]);
    std::fs::write(work.join("d.txt"), "new here\n").unwrap();
    assert_eq!(git::stash_pull(&work, "main"), Ok(()));
    assert_eq!(said(&work, &["rev-parse", "main"]), said(&other, &["rev-parse", "main"]));
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "theirs\n");
    assert!(!work.join("d.txt").exists());
    assert_eq!(said(&work, &["stash", "list", "--format=%gs"]), "On main: !!GitHub_Desktop<main>");
    assert_eq!(git::branches(&work).map(|b| b.stashed), Some(1));
}

#[test]
fn projects_of_one_name_are_told_apart_by_their_folders() {
    use emaki_core::paths::distinct_names;
    assert_eq!(distinct_names(&["/fruit/apple", "/fav/apple"]), ["fruit/apple", "fav/apple"]);
    assert_eq!(distinct_names(&["/fruit/today/apple", "/fav/today/apple"]), ["fruit/today/apple", "fav/today/apple"]);
    // Only as far as each needs.
    assert_eq!(distinct_names(&["/a/fruit/apple", "/b/fruit/apple", "/fav/apple"]), ["a/fruit/apple", "b/fruit/apple", "fav/apple"]);
    // A folder that holds another keeps the shorter name.
    let (outer, inner) = ("/Users/me/GitHub/surveydown", "/Users/me/GitHub/surveydown/surveydown");
    assert_eq!(distinct_names(&[outer, inner]), ["surveydown", "surveydown/surveydown"]);
    assert_eq!(distinct_names(&[inner, outer]), ["surveydown/surveydown", "surveydown"]);
    // Two that each hold one of their own.
    assert_eq!(distinct_names(&["/x/apple", "/y/apple", "/x/apple/apple", "/y/apple/apple"]), ["x/apple", "y/apple", "x/apple/apple", "y/apple/apple"]);
    // By their own names, two that differ in case alone being one name.
    assert_eq!(distinct_names(&["/a/日常", "/b/日常"]), ["a/日常", "b/日常"]);
    assert_eq!(distinct_names(&["/Documents/Website", "/me/website"]), ["Documents/Website", "me/website"]);
    // A remote's folder by its path there.
    assert_eq!(distinct_names(&["ssh://mini/fruit/apple", "ssh://mini/fav/apple"]), ["fruit/apple", "fav/apple"]);
}

// The Antigravity CLI: rows as its 1.5.28 writes them in
// `transcript_full.jsonl`, and the summaries database beside it.

fn agy_rows() -> Vec<Value> {
    vec![
        json!({"step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE", "created_at": "2026-12-10T08:31:23Z",
            "content": "<USER_REQUEST>\nRead notes.md, then run ls -la\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: 2026-12-10T19:31:23+11:00.\n</ADDITIONAL_METADATA>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from None to Gemini 4 Neon (High). No need to comment on this change.\n</USER_SETTINGS_CHANGE>"}),
        json!({"step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "created_at": "2026-12-10T08:31:23Z", "model": "gemini-4-neon-high",
            "input_tokens": 9222, "cache_read_tokens": 100, "output_tokens": 382, "thinking": "Read it first.\n\n",
            "tool_calls": [{"name": "read_file", "args": {"Path": "/w/notes.md"}}, {"name": "run_command", "args": {"CommandLine": "ls -la", "toolSummary": "List directory contents"}}]}),
        json!({"step_index": 2, "source": "MODEL", "type": "GENERIC", "status": "DONE", "created_at": "2026-12-10T08:31:29Z",
            "content": "Created At: 2026-12-10T19:31:29+11:00\nCompleted At: 2026-12-10T19:31:30+11:00\nShowing lines 1-2 of 2\n1: line one\n2: line two"}),
        json!({"step_index": 3, "source": "MODEL", "type": "GENERIC", "status": "ERROR", "error": "user denied permission to run command: ls -la", "created_at": "2026-12-10T08:31:29Z",
            "content": "Created At: 2026-12-10T19:31:29+11:00\nCompleted At: 2026-12-10T19:31:29+11:00\nEncountered error in step execution: user denied permission to run command: ls -la"}),
        json!({"step_index": 4, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "created_at": "2026-12-10T08:31:31Z", "model": "gemini-4-neon-high",
            "input_tokens": 2353, "cache_read_tokens": 7026, "output_tokens": 60, "content": "The first line is `line one`."}),
        json!({"step_index": 5, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE", "created_at": "2026-12-10T08:40:00Z",
            "content": "<USER_REQUEST>\nNow edit it\n</USER_REQUEST>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from Gemini 4 Neon (High) to Gemini 4 Carbon (Medium). No need to comment.\n</USER_SETTINGS_CHANGE>"}),
        json!({"step_index": 6, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "created_at": "2026-12-10T08:40:01Z", "model": "gemini-4-carbon-medium",
            "input_tokens": 100, "cache_read_tokens": 0, "output_tokens": 10,
            "tool_calls": [{"name": "replace_file_content", "args": {"TargetFile": "/w/notes.md", "TargetContent": "line two", "ReplacementContent": "line 2"}},
                           {"name": "write_to_file", "args": {"TargetFile": "/w/hello.py", "CodeContent": "print('hi')\n"}}]}),
    ]
}

#[test]
fn an_antigravity_transcript_is_rounds_of_the_calls_the_window_draws() {
    use emaki_core::adapters::antigravity::build_antigravity;
    let s = build_antigravity(&agy_rows(), "/w");
    assert_eq!(s.agent, AgentId::Antigravity);
    assert_eq!(s.rounds.len(), 2);
    let first = &s.rounds[0];
    // What the CLI put around the prompt is not the prompt.
    assert_eq!(first.prompt, "Read notes.md, then run ls -la");
    let calls: Vec<&emaki_core::model::ToolCall> = first.tool_calls().collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "Read");
    assert_eq!(calls[0].status, CallStatus::Ok);
    assert!(calls[0].result_text.starts_with("Showing lines 1-2"), "the time lines are dropped: {:?}", calls[0].result_text);
    assert_eq!(calls[0].duration_ms, 1000);
    assert_eq!(calls[1].name, "Bash");
    assert_eq!(calls[1].subject, "ls -la");
    assert_eq!(calls[1].status, CallStatus::Error);
    assert!(calls[1].result_text.contains("denied"));
    assert!(matches!(first.items.first(), Some(Item::Thinking { .. })));
    assert_eq!(first.reply_markdown(), "The first line is `line one`.");
    // The model changed before the second prompt: said at the first
    // round's foot, the first choice not at all.
    assert!(matches!(first.items.last(), Some(Item::Notice { variant: emaki_core::model::NoticeVariant::Model, text, .. }) if text == "Gemini 4 Carbon (Medium)"));
    let second: Vec<&emaki_core::model::ToolCall> = s.rounds[1].tool_calls().collect();
    assert_eq!(second[0].name, "Edit");
    assert_eq!((second[0].old_string.as_str(), second[0].new_string.as_str()), ("line two", "line 2"));
    assert_eq!(second[1].name, "Write");
    assert_eq!(second[1].file_path, "/w/hello.py");
    // Calls with no result yet are running.
    assert_eq!(second[0].status, CallStatus::Pending);
    assert_eq!(s.context_tokens, 100);
    assert_eq!(s.usage.output_tokens, 452);
}

#[test]
fn antigravity_conversations_are_listed_with_their_folder_and_title() {
    let _h = isolated();
    let home = PathBuf::from(std::env::var("ANTIGRAVITY_CLI_HOME").unwrap());
    let id = "d87a83ce-ebfa-4b4d-b9de-8eccec252378";
    let logs = home.join("brain").join(id).join(".system_generated").join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let text: String = agy_rows().iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(logs.join("transcript_full.jsonl"), text).unwrap();
    // A conversation made and never spoken in has no transcript.
    std::fs::create_dir_all(home.join("brain").join("2565d493-e1ba-46d4-8066-ef7a0273da8f")).unwrap();
    let db = rusqlite::Connection::open(home.join("conversation_summaries.db")).unwrap();
    db.execute_batch("create table conversation_summaries (conversation_id text, title text not null default '', workspace_uris text not null, status text not null default '', parent_conversation_id text not null default '', primary key (conversation_id));").unwrap();
    db.execute("insert into conversation_summaries values (?1, 'Read Notes File', '[\"file:///w/my%20project\"]', 'CASCADE_RUN_STATUS_IDLE', '')", [id]).unwrap();
    drop(db);
    let adapter = emaki_core::adapters::antigravity::AntigravityAdapter::new();
    use emaki_core::adapters::Adapter;
    let refs = adapter.list(0);
    assert_eq!(refs.len(), 1);
    let r = &refs[0];
    assert_eq!(r.session_id, id);
    assert_eq!(r.cwd, "/w/my project");
    assert_eq!(r.title, "Read Notes File");
    assert!(adapter.owns(&r.path));
    assert_eq!(emaki_core::adapters::agent_for_path(&r.path), AgentId::Antigravity);
    let s = adapter.load(r);
    assert_eq!(s.title, "Read Notes File");
    assert_eq!(s.turn_open, Some(false));
    assert_eq!(s.rounds.len(), 2);
}

#[test]
fn antigravity_tasks_subagents_questions_plans_and_stops_read_as_claude_codes() {
    use emaki_core::adapters::antigravity::build_antigravity;
    use emaki_core::model::{NoticeVariant, ToolKind};
    let t = |n: u32| format!("2026-12-10T10:{:02}:00Z", 30 + n);
    let res = |n: u32, body: &str| json!({"step_index": n, "source": "MODEL", "type": "GENERIC", "status": "DONE", "created_at": t(n), "content": format!("Created At: 2026-12-10T21:30:00+11:00\nCompleted At: 2026-12-10T21:30:01+11:00\n{body}")});
    let plan = |n: u32, calls: Value, said: &str| json!({"step_index": n, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "created_at": t(n), "model": "gemini-4-neon-high", "content": said, "tool_calls": calls});
    let user = |n: u32, words: &str| json!({"step_index": n, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE", "created_at": t(n), "content": format!("<USER_REQUEST>\n{words}\n</USER_REQUEST>")});
    let system = |n: u32, sender: &str, said: &str| json!({"step_index": n, "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "status": "DONE", "created_at": t(n), "content": format!("The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=x sender={sender} priority=MESSAGE_PRIORITY_HIGH content={said}\n</SYSTEM_MESSAGE>")});
    let rows = vec![
        user(0, "do it all"),
        plan(1, json!([{"name": "update_steps", "args": {"steps": [{"status": "done", "title": "List"}, {"status": "in_progress", "title": "Edit"}]}},
                       {"name": "write_file", "args": {"Path": "/w/todo.md", "Content": "a\n", "Overwrite": true}},
                       {"name": "edit_file", "args": {"Path": "/w/c.txt", "Edits": [{"Target": "name=old", "Replacement": "name=new"}, {"Target": "port=1", "Replacement": "port=2"}]}},
                       {"name": "run_command", "args": {"CommandLine": "echo hi && false", "toolSummary": "fail"}}]), ""),
        res(2, "OK"),
        res(3, "Created file."),
        res(4, "Applied 2 edits (2 replacements) in /w/c.txt (+2/-2 lines)."),
        res(5, "Command exited with code 1.\n\nCommand output:\nhi\r\n"),
        plan(6, json!([{"name": "run_command", "args": {"CommandLine": "sleep 20 && echo done", "toolSummary": "wait"}}]), ""),
        json!({"step_index": 7, "source": "MODEL", "type": "GENERIC", "status": "RUNNING", "created_at": t(7), "content": "Created At: x\nTool is running as a background task with task id: c1/task-7\nTask Description: sleep 20 && echo done\nTask logs are available at: file:///h/tasks/task-7.log"}),
        plan(8, json!([{"name": "invoke_subagent", "args": {"Prompt": "Count the lines", "Role": "Line Counter", "TypeName": "research"}}]), ""),
        res(9, "Created the following subagent:\n{\n  \"conversationId\":  \"8a92af3b-efb2-4f85-8980-ea64e2c59382\",\n  \"workspaceUris\":  []\n}"),
        system(10, "c1/task-7", "Task id \"c1/task-7\" finished with result:\nDuration: 20s\nCommand exited with code 0.\n\nCommand output:\ndone"),
        system(11, "8a92af3b-efb2-4f85-8980-ea64e2c59382", "notes.md has 3 lines."),
        plan(12, json!([{"name": "ask_question", "args": {"questions": [{"question": "Red or blue?", "options": ["Red", "Blue"], "is_multi_select": false}]}}]), ""),
        res(13, "A1: Red"),
        user(14, "/compact"),
        json!({"step_index": 15, "source": "SYSTEM", "type": "CHECKPOINT", "status": "DONE", "created_at": t(15), "output_tokens": 1658, "content": "# Resuming from a compaction"}),
        user(16, "/plan Plan a README"),
        plan(17, json!([{"name": "write_file", "args": {"Path": "/h/implementation_plan.md", "Content": "# Add README", "ArtifactMetadata": {"RequestFeedback": true}}},
                        {"name": "run_command", "args": {"CommandLine": "ls"}}, {"name": "read_file", "args": {"Path": "/w/a"}}]), ""),
        res(18, "Created file."),
        json!({"step_index": 19, "source": "MODEL", "type": "GENERIC", "status": "ERROR", "error": "user denied permission to run command: ls", "created_at": t(19), "content": "Created At: x\nCompleted At: x\nEncountered error"}),
        json!({"step_index": 20, "source": "MODEL", "type": "GENERIC", "status": "CANCELED", "created_at": t(20), "content": "Created At: x\nCompleted At: x\nStep was canceled"}),
        user(21, "run sleep 40"),
        plan(22, json!([{"name": "run_command", "args": {"CommandLine": "sleep 40"}}]), ""),
        json!({"step_index": 23, "source": "MODEL", "type": "GENERIC", "status": "CANCELED", "created_at": t(23), "content": "Created At: x\nCompleted At: x\nStep was canceled"}),
    ];
    let s = build_antigravity(&rows, "/w");
    let calls: Vec<&emaki_core::model::ToolCall> = s.rounds[0].tool_calls().collect();
    let names: Vec<&str> = calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["TodoWrite", "Write", "MultiEdit", "Bash", "Bash", "Agent", "AskUserQuestion"]);
    assert_eq!(calls[0].input["todos"][0]["status"], "completed");
    assert_eq!(calls[1].file_path, "/w/todo.md");
    assert_eq!(calls[2].patch.len(), 2, "a hunk a replacement");
    assert_eq!((calls[3].status, calls[3].stdout.as_str()), (CallStatus::Error, "hi"));
    assert!(calls[3].result_text.starts_with("Exit code 1"));
    // The background task, over when the CLI said it finished.
    let task = s.shells.iter().find(|sh| sh.id == "c1/task-7").expect("a background task");
    assert_eq!((task.command.as_str(), task.status.as_str(), task.output_path.as_str()), ("sleep 20 && echo done", "completed", "/h/tasks/task-7.log"));
    // The subagent: its report is its call's answer, and it is a task
    // that ended when it reported.
    assert_eq!(calls[5].result_text, "notes.md has 3 lines.");
    assert_eq!(calls[5].agent_name, "Line Counter");
    assert!(s.shells.iter().any(|sh| sh.agent && sh.ended == t(11)));
    assert_eq!(calls[6].answers, vec![("Red or blue?".to_string(), "Red".to_string())]);
    // A slash command is its own round; a compaction its notice.
    assert_eq!((s.rounds[1].prompt.as_str(), s.rounds[1].source), ("/compact", Source::Command));
    assert!(matches!(s.rounds[1].items.last(), Some(Item::Notice { variant: NoticeVariant::Compact, .. })));
    assert_eq!(s.context_tokens, 1658);
    // Plan mode: the words as typed, the plan waiting, and the calls a
    // refusal took down not a stop.
    let r = &s.rounds[2];
    assert_eq!(r.prompt, "Plan a README");
    let c: Vec<&emaki_core::model::ToolCall> = r.tool_calls().collect();
    assert_eq!((c[0].tool_kind, c[0].status), (ToolKind::Plan, CallStatus::Ok), "the next prompt settles it");
    assert_eq!(c[2].status, CallStatus::NoResult);
    assert!(!r.items.iter().any(|i| matches!(i, Item::Notice { variant: NoticeVariant::Interrupted, .. })));
    // A stop by the person.
    let last = s.rounds.last().unwrap();
    assert_eq!(last.tool_calls().next().unwrap().status, CallStatus::Interrupted);
    assert!(matches!(last.items.last(), Some(Item::Notice { variant: NoticeVariant::Interrupted, .. })));
}

#[test]
fn a_codex_subagent_is_an_agent_call_and_a_scripts_search_a_search() {
    use cx::*;
    let mut rows = vec![started("01")];
    rows.extend(prompt("01", "count the lines with a subagent"));
    rows.push(resp("02", json!({"type": "function_call", "name": "spawn_agent", "namespace": "collaboration", "arguments": "{\"task_name\":\"count_notes\",\"message\":\"gAAAA\"}", "call_id": "call_s"})));
    rows.push(item("03", json!({"type": "SubAgentActivity", "id": "call_s", "kind": "started", "agent_thread_id": "01a25fb1-eef7", "agent_path": "/root/count_notes"})));
    rows.push(resp("04", json!({"type": "function_call", "name": "wait_agent", "namespace": "collaboration", "arguments": "{\"timeout_ms\":60000}", "call_id": "call_w"})));
    rows.push(item("05", json!({"type": "SubAgentActivity", "id": "subagent-completed-x", "kind": "completed", "agent_thread_id": "01a25fb1-eef7", "agent_path": "/root/count_notes"})));
    rows.push(item("06", json!({"type": "CollabAgentToolCall", "id": "call_w", "tool": "wait", "status": "completed"})));
    rows.push(script("07", "x1", "const r = await tools.web__run({search_query:[{q:\"Rust 2024 edition release date\"}],response_length:\"short\"});\ntext(r);"));
    rows.push(script_out("08", "x1", "Announcing Rust 1.85.0 and Rust 2024"));
    rows.extend(says("09", "notes.md has 3 lines.", "final_answer"));
    rows.push(complete("10"));
    let s = build_codex(&rows, "");
    let calls: Vec<&emaki_core::model::ToolCall> = s.rounds[0].tool_calls().collect();
    let names: Vec<&str> = calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Agent", "WebSearch"], "the wait says nothing the card does not");
    assert_eq!(calls[0].input["thread_id"], "01a25fb1-eef7");
    assert_eq!(calls[0].agent_name, "Count notes");
    assert_eq!(calls[0].status, CallStatus::Ok);
    assert_eq!(calls[1].input["query"], "Rust 2024 edition release date");
}

// ------------------------------------------------------------------ Pi

/// A line of a Pi session: `kind` with its id, its parent and a time.
fn pi_line(id: &str, parent: &str, n: u32, kind: &str, more: Value) -> Value {
    let mut v = json!({"type": kind, "id": id, "parentId": if parent.is_empty() { Value::Null } else { parent.into() }, "timestamp": format!("2026-12-13T02:20:{n:02}.000Z")});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn pi_said(id: &str, parent: &str, n: u32, stop: &str, content: Value) -> Value {
    pi_line(id, parent, n, "message", json!({"message": {"role": "assistant", "content": content, "provider": "openai-codex", "model": "gpt-6-luna", "stopReason": stop,
        "usage": {"input": 200, "output": 20, "cacheRead": 1000, "cacheWrite": 0}, "errorMessage": if stop == "aborted" { "Operation aborted" } else { "" }}}))
}

fn pi_result(id: &str, parent: &str, n: u32, call: &str, text: &str, more: Value) -> Value {
    let mut m = json!({"role": "toolResult", "toolCallId": call, "content": [{"type": "text", "text": text}], "isError": false, "durationMs": 12});
    m.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    pi_line(id, parent, n, "message", json!({"message": m}))
}

fn pi_prompt(id: &str, parent: &str, n: u32, text: &str) -> Value {
    pi_line(id, parent, n, "message", json!({"message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

/// Pi's calls are the calls the window draws, its edits with the diff Pi
/// kept, and the conversation is the branch its last line ends.
#[test]
fn a_pi_session_is_read() {
    use emaki_core::adapters::pi::build_pi;
    use emaki_core::harness::Harness;
    let call = |id: &str, name: &str, args: Value| json!([{"type": "toolCall", "id": id, "name": name, "arguments": args}]);
    let rows = vec![
        json!({"type": "session", "version": 3, "id": "s1", "timestamp": "2026-12-13T02:20:00.000Z", "cwd": "/tmp/proj"}),
        pi_line("a", "", 1, "model_change", json!({"provider": "openai-codex", "modelId": "gpt-6-luna"})),
        pi_line("b", "a", 1, "thinking_level_change", json!({"thinkingLevel": "low"})),
        pi_line("c", "b", 2, "message", json!({"message": {"role": "system", "content": "", "sections": {"preamble": "You are"}}})),
        pi_prompt("d", "c", 2, "change two"),
        pi_said("e", "d", 3, "toolUse", call("c1", "edit", json!({"path": "a.txt", "edits": [{"oldText": "two", "newText": "TWO"}]}))),
        pi_result("f", "e", 4, "c1", "Successfully replaced 1 block(s)", json!({"details": {"patch": "--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n"}})),
        pi_said("g", "f", 5, "toolUse", call("c2", "bash", json!({"command": "ls nothere", "timeout": null}))),
        pi_result("h", "g", 6, "c2", "ls: nothere: No such file\n\nCommand exited with code 1", json!({"isError": true})),
        pi_said("i", "h", 7, "stop", json!([{"type": "thinking", "thinking": "hm"}, {"type": "text", "text": "done"}])),
        // A branch left: said, then gone back from.
        pi_prompt("x", "i", 8, "never mind this"),
        pi_said("y", "x", 9, "stop", json!([{"type": "text", "text": "minded"}])),
        pi_line("j", "i", 10, "model_change", json!({"provider": "openai-codex", "modelId": "gpt-5.6-luna"})),
        pi_line("k", "j", 10, "model_change", json!({"provider": "openai-codex", "modelId": "gpt-6-luna"})),
        pi_line("l", "k", 11, "message", json!({"message": {"role": "bashExecution", "command": "echo hi", "output": "hi\n", "exitCode": 0, "cancelled": false}})),
        pi_line("m", "l", 12, "session_info", json!({"name": "My name"})),
        pi_prompt("n", "m", 13, "sleep"),
        pi_said("o", "n", 14, "toolUse", call("c3", "bash", json!({"command": "sleep 12"}))),
        pi_result("p", "o", 15, "c3", "Command aborted", json!({"isError": true})),
        pi_said("q", "p", 15, "aborted", json!([])),
    ];
    let s = build_pi(&rows, Harness::PI, "");
    assert_eq!((s.id.as_str(), s.cwd.as_str(), s.title.as_str(), s.effort.as_str()), ("s1", "/tmp/proj", "My name", "low"));
    assert_eq!(s.rounds.iter().map(|r| r.prompt.as_str()).collect::<Vec<_>>(), ["change two", "echo hi", "sleep"], "the branch left is not in it");
    assert_eq!(s.models, ["openai-codex/gpt-5.6-luna", "openai-codex/gpt-6-luna"]);
    assert_eq!((s.context_tokens, s.turn_open), (1200, Some(false)));

    let calls: Vec<&emaki_core::model::ToolCall> = s.rounds.iter().flat_map(|r| r.tool_calls()).collect();
    assert_eq!(calls.iter().map(|c| (c.name.as_str(), c.status)).collect::<Vec<_>>(), [("Edit", CallStatus::Ok), ("Bash", CallStatus::Error), ("Bash", CallStatus::Ok), ("Bash", CallStatus::Interrupted)]);
    assert_eq!(calls[0].file_path, "/tmp/proj/a.txt", "the path whole");
    assert_eq!(calls[0].patch, [json!({"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 3, "lines": [" one", "-two", "+TWO", " three"]})]);
    assert_eq!(s.rounds[1].source, Source::Shell);
    // Two changes of the model straight after each other are one line.
    let notices: Vec<String> = s.rounds[0].items.iter().filter_map(|i| if let Item::Notice { text, variant, .. } = i { Some(variant.said(text)) } else { None }).collect();
    assert_eq!(notices, ["Model GPT-6-Luna"]);
    assert!(matches!(s.rounds[2].items.last(), Some(Item::Notice { variant: emaki_core::model::NoticeVariant::Interrupted, .. })));

    // Pictures are typed before the words, as their paths.
    let sent = |text: &str| {
        let r = build_pi(&[rows[0].clone(), pi_prompt("a", "", 1, text)], Harness::PI, "").rounds.remove(0);
        (r.prompt.clone(), r.attachments.iter().map(|a| a.path.clone()).collect::<Vec<_>>(), r.source)
    };
    assert_eq!(sent("/tmp/a b.png /tmp/c.JPG what is it"), ("what is it".into(), vec!["/tmp/a b.png".into(), "/tmp/c.JPG".into()], Source::User));
    assert_eq!(sent("/tmp/a.png"), (String::new(), vec!["/tmp/a.png".into()], Source::User));
    assert_eq!(sent("/compact").2, Source::Command);
    assert_eq!(sent("/tmp/notes.txt says what"), ("/tmp/notes.txt says what".into(), vec![], Source::User));

    // A call with no answer yet is a turn at work.
    let s = build_pi(&rows[..rows.len() - 2], Harness::PI, "");
    assert_eq!(s.turn_open, Some(true));
    assert_eq!(emaki_core::adapters::turn_state_from_session(&s).phase, Phase::Working);

    // What an extension adds is itself, and a question is Claude Code's.
    use emaki_core::adapters::pi::tool_call;
    let args = |v: Value| v.as_object().unwrap().clone();
    let c = tool_call("deploy", &args(json!({"query": "staging", "dry": true})), "", "1", "/tmp");
    assert_eq!((c.name.as_str(), c.tool_kind, c.subject.as_str()), ("deploy", emaki_core::model::ToolKind::Other, "staging"));
    let c = tool_call("question", &args(json!({"question": "Which?", "options": [{"label": "A", "description": "first"}]})), "", "1", "/tmp");
    assert_eq!(emaki_core::model::questions_of(&c.input)[0].options, [("A".to_string(), "first".to_string())]);
}

/// An agent built here is a folder, whoever wrote it, and is started with
/// what the folder has and no more.
#[test]
fn a_folder_with_a_card_is_an_agent() {
    use emaki_core::harness::{self, Harness};
    use emaki_core::workshop::{self, Wanted};
    let (_home, _guard) = isolated();
    let wanted = Wanted { name: "Paper Reviewer".into(), goal: "Check a draft against its journal's rules.\nIn plain words.".into(), done: "Every rule is marked.".into(), accent: "teal".into() };
    let id = harness::new_id(&wanted.name, &harness::added());
    let dir = workshop::begin(&id, &wanted).unwrap();
    assert!(workshop::begin(&id, &wanted).is_err(), "never over one that is there");
    assert!(harness::look() && !harness::look(), "seen once as a change");
    let e = harness::added().remove(0);
    assert_eq!((e.id.as_str(), e.name.as_str(), e.about.as_str(), e.accent.as_str()), ("pi-paper-reviewer", "Paper Reviewer", "Check a draft against its journal's rules.", "teal"));
    let h = Harness::of(&e.id).unwrap();
    assert!(h.is_pi());
    // The guide is where the folder's own note says it is.
    let note = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    assert!(note.contains(&workshop::guide_name()) && workshop::guide_file().is_file());
    let guide = std::fs::read_to_string(workshop::guide_file()).unwrap();
    assert!(!guide.contains("{agents}") && !guide.contains("{most}"));
    // The last step is there from the start, and counts once it checks.
    assert_eq!(workshop::args(&dir)[0], "--extension");
    assert!(!workshop::parts(&dir).check && workshop::parts(&dir).tools == 0);
    std::fs::write(dir.join("checks/check.sh"), "test -f out.md\n").unwrap();
    assert!(workshop::parts(&dir).check && guide.contains("agent_before_settle") && !guide.contains("{check}"));
    // With instructions alone Pi would not start on it as an extension.
    std::fs::remove_dir_all(dir.join("extensions")).unwrap();
    let system = dir.join("SYSTEM.md").to_string_lossy().into_owned();
    assert_eq!(workshop::args(&dir), ["--append-system-prompt", &system]);
    std::fs::create_dir_all(dir.join("skills/style")).unwrap();
    assert_eq!(workshop::args(&dir).len(), 2, "a folder with nothing in it is no skill");
    std::fs::write(dir.join("skills/style/SKILL.md"), "x").unwrap();
    let mut card = workshop::card(&dir).unwrap();
    card.model = "openai-codex/gpt-6-luna".into();
    card.args = vec!["--thinking".into(), "low".into()];
    card.more.insert("theirs".into(), json!(1));
    workshop::write_card(&dir, &card).unwrap();
    assert_eq!(workshop::args(&dir), ["--extension", &dir.to_string_lossy(), "--append-system-prompt", &system, "--model", "openai-codex/gpt-6-luna", "--thinking", "low"]);
    assert_eq!(workshop::card(&dir).unwrap().more["theirs"], 1, "what is not ours in the card is kept");
    assert_eq!((workshop::parts(&dir).skills, workshop::parts(&dir).instructions), (1, true));
    // What the page draws is what the last look found, and a look says so
    // when only a part came.
    emaki_core::harness::look();
    let skills = || emaki_core::harness::added().iter().find(|e| e.id == id).unwrap().parts.skills;
    assert!(!emaki_core::harness::look() && skills() == 1);
    std::fs::create_dir_all(dir.join("skills/more")).unwrap();
    std::fs::write(dir.join("skills/more/SKILL.md"), "x").unwrap();
    assert!(skills() == 1 && emaki_core::harness::look() && skills() == 2);
    std::fs::remove_dir_all(dir.join("skills/more")).unwrap();
    emaki_core::harness::look();
    // Nothing of it goes in the settings, and one gone is gone.
    assert!(harness::listed().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(harness::look() && harness::added().is_empty());
    // A folder with no card, or one that cannot be read, is none yet.
    std::fs::create_dir_all(workshop::dir().join("half")).unwrap();
    std::fs::write(workshop::dir().join("half/agent.json"), "{\"name\": ").unwrap();
    assert!(!harness::look());
}

/// A harness the person added keeps its sessions apart, under its own id in
/// the archive, and is still itself once off the list.
#[test]
fn a_harness_built_on_pi_is_an_agent_of_its_own() {
    use emaki_core::harness::{self, Entry, Harness};
    let (home, _guard) = isolated();
    let root = home._dir.path();
    let write = |dir: &std::path::Path, id: &str| {
        std::fs::create_dir_all(dir).unwrap();
        let rows = [json!({"type": "session", "version": 3, "id": id, "timestamp": "2026-12-13T02:20:00.000Z", "cwd": "/tmp/proj"}), pi_prompt("a", "", 1, "hello"), pi_said("b", "a", 2, "stop", json!([{"type": "text", "text": "hi"}]))];
        std::fs::write(dir.join(format!("2026-12-13T02-20-00-000Z_{id}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    };
    // Pi's folder a project, and another harness's with none between.
    write(&root.join("pi/sessions/--tmp-proj--"), "own");
    write(&root.join("mine"), "theirs");
    let list = vec![Entry { id: "pi-mine".into(), name: "Mine".into(), command: "mine --fast".into(), sessions: root.join("mine").to_string_lossy().into_owned(), accent: "jade".into(), ..Default::default() }];
    harness::set(list.clone());
    let mine = AgentId::parse("pi-mine").unwrap();
    assert_eq!(AgentId::all().last(), Some(&mine));
    assert_eq!((mine.display_name(), mine.as_str(), mine.archive_subdir()), ("Mine", "pi-mine", "pi-mine"));
    assert_eq!(serde_json::to_value(mine).unwrap(), json!("pi-mine"));
    assert_eq!(serde_json::from_value::<AgentId>(json!("codex")).unwrap(), AgentId::Codex);

    let refs = emaki_core::adapters::index_all(0, &[]);
    let mut got: Vec<(AgentId, &str)> = refs.iter().map(|r| (r.agent, r.session_id.as_str())).collect();
    got.sort();
    assert_eq!(got, [(AgentId::Pi(Harness::PI), "own"), (mine, "theirs")]);
    archive::sweep(&refs);
    assert!(archive::iter_archived(mine).len() == 1 && archive::iter_archived(AgentId::Pi(Harness::PI)).len() == 1);

    // Off the list: no agent to start, and its archive left where it is.
    harness::set(Vec::new());
    assert_eq!(AgentId::parse("pi-mine").unwrap(), mine);
    archive::sweep(&[]);
    assert_eq!(archive::iter_archived(mine).len(), 1);
    assert_eq!(AgentId::parse("pi-../x"), None);

    assert_eq!(harness::words_of("pi  --extension '~/my tools/x.ts' -q"), ["pi", "--extension", "~/my tools/x.ts", "-q"]);
    assert_eq!(harness::new_id("My Agent!", &list), "pi-my-agent");
    assert_eq!(harness::new_id("mine", &list), "pi-mine-2");
}

/// Pi's lists come from what it says for programs: each model under its
/// provider, with the levels it takes, the one a new session starts on
/// first.
#[test]
fn pi_says_its_models_and_commands() {
    let state = json!({"model": {"provider": "openai-codex", "id": "gpt-6-luna"}});
    let models = json!({"models": [
        {"id": "gemini", "name": "Gemini", "provider": "google", "reasoning": true, "contextWindow": 1000000, "type": "chat", "thinkingLevelMap": {"off": null}},
        {"id": "gpt-6-luna", "name": "GPT-6 Luna", "provider": "openai-codex", "reasoning": true, "contextWindow": 272000, "type": "chat", "thinkingLevelMap": {"xhigh": "xhigh"}},
        {"id": "plain", "name": "Plain", "provider": "google", "reasoning": false, "contextWindow": 8000},
        {"id": "jev", "name": "Jev", "provider": "x", "type": "classifier"}]});
    let o = emaki_core::pi::options_from(&state, &models);
    assert_eq!(o.models.iter().map(|m| (m.key.as_str(), m.label.as_str(), m.detail.as_str(), m.window)).collect::<Vec<_>>(), [("openai-codex/gpt-6-luna", "GPT-6 Luna", "openai-codex", 272000), ("google/gemini", "Gemini", "google", 1000000), ("google/plain", "Plain", "google", 8000)]);
    let levels = |m: &str| o.efforts_for(m).iter().map(|e| e.key.clone()).collect::<Vec<_>>();
    assert_eq!(levels("openai-codex/gpt-6-luna"), ["off", "minimal", "low", "medium", "high", "xhigh"]);
    assert_eq!(levels("google/gemini"), ["minimal", "low", "medium", "high"]);
    assert!(levels("google/plain").is_empty() && o.modes.is_empty());
    let c = emaki_core::pi::commands_from(&json!({"commands": [{"name": "fix-tests", "description": "Fix failing tests", "source": "prompt"}, {"name": "mcp", "sourceInfo": {"source": "builtin"}}]}));
    assert!(c.iter().any(|c| c.name == "compact" && c.builtin) && c.iter().any(|c| c.name == "fix-tests" && !c.builtin) && c.iter().any(|c| c.name == "mcp" && c.builtin));
}

/// A process another Emaki started reads as that Emaki's, one whose
/// parent is something else as a terminal's, and one with none as adrift.
#[cfg(unix)]
#[test]
fn a_process_started_by_another_emaki_is_told_apart() {
    use emaki_core::peer::{self, Parent};
    let dir = tempfile::tempdir().unwrap();
    let emaki = dir.path().join("Emaki");
    // A copy of bash named Emaki: the kernel names a process by its file,
    // a link's target, and a Mac's /bin/sh starts another shell in its
    // place. There a copy of a system program runs only signed again.
    // Its bytes alone: a copy with the file's attributes made codesign
    // fail now and then ("Attribute not found").
    std::fs::write(&emaki, std::fs::read("/bin/bash").unwrap()).unwrap();
    std::fs::set_permissions(&emaki, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    #[cfg(target_os = "macos")]
    {
        let signed = std::process::Command::new("codesign").args(["-s", "-", "-f"]).arg(&emaki).output().unwrap();
        assert!(signed.status.success(), "codesign: {}", String::from_utf8_lossy(&signed.stderr));
    }
    // A child of a program named as Emaki is, which waits on it.
    // On Linux a file just written is busy for a moment while another
    // test starts a process (ETXTBSY, 26): tried again then.
    let mut app = (0..50)
        .find_map(|_| match std::process::Command::new(&emaki).args(["-c", "sleep 60; :"]).spawn() {
            Err(e) if e.raw_os_error() == Some(26) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                None
            }
            started => Some(started.unwrap()),
        })
        .expect("the copy started");
    let app_pid = app.id() as i32;
    let mut child = None;
    for _ in 0..100 {
        let out = std::process::Command::new("pgrep").args(["-P", &app_pid.to_string()]).output().unwrap();
        child = String::from_utf8_lossy(&out.stdout).trim().parse::<i32>().ok();
        if child.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let child = child.expect("the program started its child");
    let mut plain = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let parents = peer::parents_of(&[child, plain.id() as i32]);
    assert_eq!(parents.get(&child), Some(&Parent::Emaki), "started by a program named Emaki");
    assert_eq!(parents.get(&(plain.id() as i32)), Some(&Parent::Terminal), "started by the test");
    assert!(peer::is_emaki("/Applications/Emaki.app/Contents/MacOS/Emaki") && !peer::is_emaki("/bin/zsh") && !peer::is_emaki("/usr/bin/emaki-core"));
    let _ = app.kill();
    let _ = plain.kill();
    unsafe { libc::kill(child, libc::SIGKILL) };
    let _ = app.wait();
    let _ = plain.wait();
}

#[test]
fn a_line_is_cut_where_its_letters_run_out() {
    use emaki_core::build::one_line;
    let whole = |text: &str, limit: usize| {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.chars().count() > limit { line.chars().take(limit).chain(['…']).collect() } else { line }
    };
    for text in ["", "  ", "one", " one \n two\tthree ", "一二 三四五", "a b c d e", "longword"] {
        for limit in 0..16 {
            assert_eq!(one_line(text, limit), whole(text, limit), "{text:?} at {limit}");
        }
    }
}
