//! The tokens as the window has them: the sessions listed by the agents'
//! adapters, counted, and summed by folder; and the setting beside them.

use std::path::Path;

use emaki_core::{adapters, config::Config, usage};
use serde_json::{json, Value};

fn write(path: &Path, rows: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
}

fn session(cwd: &str, id: &str, out: u64) -> [Value; 2] {
    let ts = "2026-12-01T12:00:00.000Z";
    [
        json!({"type": "user", "uuid": "u", "timestamp": ts, "sessionId": id, "cwd": cwd, "message": {"role": "user", "content": "Count the files in this folder, please"}}),
        json!({"type": "assistant", "uuid": "a", "timestamp": ts, "sessionId": id, "cwd": cwd, "requestId": id, "message": {"id": id, "role": "assistant", "model": "claude-opus-5-6", "stop_reason": "end_turn", "content": [{"type": "text", "text": "Three."}], "usage": {"input_tokens": 0, "output_tokens": out, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}}),
    ]
}

/// One test: the folders are the process's environment.
#[test]
fn a_folder_has_the_sum_of_its_sessions_and_the_setting_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let at = |p: &str| dir.path().join(p);
    for (var, p) in [("EMAKI_HOME", "emaki"), ("CLAUDE_CONFIG_DIR", "claude"), ("CODEX_HOME", "codex"), ("ANTIGRAVITY_CLI_HOME", "agy"), ("PI_CODING_AGENT_DIR", "pi")] {
        std::env::set_var(var, at(p));
    }
    std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
    write(&at("claude/projects/-w-studio/s1.jsonl"), &session("/w/studio", "s1", 1));
    write(&at("claude/projects/-w-studio-app/s2.jsonl"), &session("/w/studio/app", "s2", 10));
    write(&at("claude/projects/-w-other/s3.jsonl"), &session("/w/other", "s3", 100));
    let live = at("claude/projects/-w-studio-app/s4.jsonl");
    write(&live, &session("/w/studio/app", "s4", 1000));
    write(&at("claude/projects/-w-studio-app/s2/subagents/agent-1.jsonl"), &session("/w/studio/app", "sub", 10000));

    // What the archive alone has is counted too.
    emaki_core::archive::sweep(&adapters::index_all(0, &[]));
    std::fs::remove_file(live).unwrap();
    let refs = adapters::index_all(0, &[]);
    assert_eq!((refs.len(), refs.iter().filter(|r| r.kept).count()), (4, 1));
    let mut index = usage::Usage::open().unwrap();
    assert!(index.sync(&refs));
    let keys: Vec<(String, &str)> = refs.iter().map(|r| (format!("{}:{}", r.agent.as_str(), r.session_id), r.folder())).collect();
    let of = |scope: Option<&str>| usage::report(index.book(), keys.iter().map(|(k, f)| (k.as_str(), *f)), scope, None).sum.tokens.output;
    assert_eq!((of(Some("/w/studio")), of(Some("/w/studio/app")), of(None)), (11011, 11010, 11111));

    // The search index keeps the counts through a rebuild of its own.
    emaki_core::search::SearchIndex::open().unwrap().sync(&refs, true);
    assert_eq!(usage::Usage::open().unwrap().book(), index.book());

    assert_eq!(Config::load().app.margin_controls, "handles");
    Config::edit(|c| c.app.margin_controls = "buttons".into()).unwrap();
    Config::edit(|c| c.app.fold_runs = false).unwrap();
    let kept = Config::load();
    assert_eq!((kept.app.margin_controls.as_str(), kept.app.fold_runs), ("buttons", false));
}
