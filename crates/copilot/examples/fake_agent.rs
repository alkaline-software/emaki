//! A program that speaks as Claude Code's, Codex's and Antigravity's do on the wire this crate uses, and calls no model: for the crate's tests, and for a product's probes (`STUDIO_CLAUDE=<this>`, `STUDIO_CODEX=<this>`, `STUDIO_ANTIGRAVITY=<this>`). Its words are told by variables:
//!
//! - `FAKE_TABLE`: a file of JSON, `[["ends with", "answer"], …]`: the answer of the first whose end the caret's line has.
//! - `FAKE_SAYS`: the answer to everything else, as it goes over the wire.
//! - `FAKE_DELAY`: how long an answer takes, in milliseconds.
//! - `FAKE_LOG`: a file told, a line of JSON each, its command line and what it was sent.
//! - `FAKE_OUT`: nobody is signed in. `FAKE_LAPSED=<file>`: while that file is there, it says someone is and refuses every question for it. `FAKE_LIMIT`: the plan's limit is reached. `FAKE_DIES=<n>`: it ends at its nth question. `FAKE_KEEPS`: it is of a release that does not know `/clear`, or an isolated thread.

use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn say(v: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn log(v: Value) {
    let Some(path) = var("FAKE_LOG") else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(format!("{v}\n").as_bytes());
    }
}

fn answer(words: &str) -> String {
    let line = words.split("The caret's line up to it: `").nth(1).and_then(|w| w.split("`.").next()).unwrap_or("");
    let table = var("FAKE_TABLE").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Vec<(String, String)>>(&t).ok()).unwrap_or_default();
    match table.into_iter().find(|(end, _)| line.ends_with(end.as_str())) {
        Some((_, said)) => format!("<insert>{said}</insert>"),
        None => var("FAKE_SAYS").unwrap_or_else(|| "<insert></insert>".into()),
    }
}

/// Waits as long as an answer takes; true when it is told to stop meanwhile.
fn stopped(said: &Receiver<Value>, is_stop: impl Fn(&Value) -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(var("FAKE_DELAY").and_then(|d| d.parse().ok()).unwrap_or(20));
    loop {
        match said.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(v) if is_stop(&v) => return true,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log(json!({"pid": std::process::id(), "args": args, "cwd": std::env::current_dir().unwrap_or_default(), "claude": std::env::vars().filter(|(k, _)| k.starts_with("CLAUDE")).map(|(k, _)| k).collect::<Vec<_>>(), "think": var("MAX_THINKING_TOKENS")}));
    let (to, said) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                log(json!({"pid": std::process::id(), "said": v}));
                let _ = to.send(v);
            }
        }
    });
    if args.first().is_some_and(|a| a == "app-server") {
        codex(&said)
    } else if args.first().is_some_and(|a| a == "acp") {
        antigravity(&said, &args)
    } else {
        claude(&said)
    }
}

fn dies(asked: &mut u32) {
    *asked += 1;
    if var("FAKE_DIES").and_then(|n| n.parse().ok()) == Some(*asked) {
        std::process::exit(1);
    }
}

fn claude(said: &Receiver<Value>) {
    // The conversation so far, whose length is what a question costs: a token a letter.
    let (mut talk, mut asked) = (String::new(), 0);
    let result = |words: &str, error: bool, tokens: usize| say(json!({"type": "result", "subtype": "success", "is_error": error, "result": words, "usage": {"input_tokens": tokens, "output_tokens": words.len(), "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}));
    while let Ok(v) = said.recv() {
        if v["request"]["subtype"] == "initialize" {
            let account = if var("FAKE_OUT").is_some() { json!({"tokenSource": "none", "apiProvider": "firstParty"}) } else { json!({"subscriptionType": "a plan", "apiProvider": "firstParty"}) };
            let models = json!([{"value": "opus", "displayName": "Opus", "description": "For complex work", "resolvedModel": "claude-opus-5-6"}, {"value": "sonnet", "displayName": "Sonnet", "description": "Most efficient for simpler tasks", "resolvedModel": "claude-sonnet-5-6"}, {"value": "haiku", "displayName": "Haiku", "description": "Fastest for quick answers", "resolvedModel": "claude-haiku-4-5-20251001"}]);
            say(json!({"type": "control_response", "response": {"subtype": "success", "request_id": v["request_id"], "response": {"account": account, "models": models}}}));
        }
        let Some(words) = v["message"]["content"].as_str() else { continue };
        if words == "/clear" {
            if var("FAKE_KEEPS").is_none() {
                talk.clear();
                say(json!({"type": "conversation_reset", "trigger": "clear"}));
            }
            result("", false, 0);
            continue;
        }
        dies(&mut asked);
        if var("FAKE_LAPSED").is_some_and(|p| std::path::Path::new(&p).exists()) {
            result("Not logged in · Please run /login", true, 0);
            continue;
        }
        if var("FAKE_LIMIT").is_some() {
            result("You've hit your limit", true, 0);
            continue;
        }
        talk.push_str(words);
        if stopped(said, |v| v["request"]["subtype"] == "interrupt") {
            result("", true, 0);
            continue;
        }
        let words = answer(words);
        for part in words.split_inclusive(' ') {
            say(json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": part}}}));
        }
        result(&words, false, talk.chars().count());
        talk.push_str(&words);
    }
}

fn codex(said: &Receiver<Value>) {
    let mut asked = 0;
    while let Ok(v) = said.recv() {
        let reply = |r: Value| say(json!({"id": v["id"], "result": r}));
        match v["method"].as_str().unwrap_or("") {
            "initialize" => reply(json!({"userAgent": "fake/1"})),
            "account/read" => reply(json!({"account": if var("FAKE_OUT").is_some() { Value::Null } else { json!({"type": "chatgpt"}) }, "requiresOpenaiAuth": true})),
            "model/list" => reply(json!({"data": [{"id": "gpt-big", "displayName": "GPT Big", "description": "Our most capable model."}, {"id": "gpt-small", "displayName": "GPT Small", "description": "Fast, go-to model."}]})),
            "thread/start" => {
                let isolated = v["params"]["isolatedDynamicTools"] == true && var("FAKE_KEEPS").is_none();
                reply(json!({"thread": {"id": format!("t{}", asked + 1)}, "instructionSources": if isolated { json!([]) } else { json!(["AGENTS.md"]) }}));
            }
            "thread/unsubscribe" => reply(json!({})),
            "turn/start" => {
                dies(&mut asked);
                let thread = v["params"]["threadId"].clone();
                let words = v["params"]["input"][0]["text"].as_str().unwrap_or("").to_string();
                reply(json!({"turn": {"id": "u1"}}));
                let tell = |method: &str, mut p: Value| {
                    p["threadId"] = thread.clone();
                    say(json!({"method": method, "params": p}));
                };
                tell("turn/started", json!({"turn": {"id": "u1"}}));
                if var("FAKE_LIMIT").is_some() {
                    tell("turn/completed", json!({"turn": {"id": "u1", "status": "failed", "error": {"message": "You've hit your usage limit."}}}));
                    continue;
                }
                if stopped(said, |v| v["method"] == "turn/interrupt") {
                    tell("turn/completed", json!({"turn": {"id": "u1", "status": "interrupted"}}));
                    continue;
                }
                let answer = answer(&words);
                tell("item/agentMessage/delta", json!({"delta": answer}));
                tell("item/completed", json!({"item": {"type": "agentMessage", "text": answer}}));
                tell("thread/tokenUsage/updated", json!({"tokenUsage": {"last": {"inputTokens": words.chars().count(), "cachedInputTokens": 0, "outputTokens": answer.len()}}}));
                tell("turn/completed", json!({"turn": {"id": "u1", "status": "completed"}}));
            }
            _ => {}
        }
    }
}

/// It writes each conversation in its home, where it can, as the real one does.
fn antigravity(said: &Receiver<Value>, args: &[String]) {
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let home = after("--gemini-dir").unwrap_or_default().join("antigravity-cli");
    let (mut asked, mut begun, mut talks) = (0, 0, std::collections::HashMap::<String, String>::new());
    while let Ok(v) = said.recv() {
        let reply = |r: Value| say(json!({"jsonrpc": "2.0", "id": v["id"], "result": r}));
        let refuse = |code: i32, words: &str| say(json!({"jsonrpc": "2.0", "id": v["id"], "error": {"code": code, "message": words}}));
        let session = v["params"]["sessionId"].as_str().unwrap_or("").to_string();
        let options = json!([
            {"id": "model", "currentValue": "gemini-big", "options": [{"value": "gemini-big", "name": "Gemini Big"}, {"value": "gemini-flash", "name": "Gemini Flash"}]},
            {"id": "thought_level", "currentValue": "high", "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
        ]);
        match v["method"].as_str().unwrap_or("") {
            "initialize" => reply(json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1"}})),
            "session/new" if var("FAKE_OUT").is_some() => refuse(-32000, "Authentication required"),
            "session/new" => {
                begun += 1;
                talks.insert(format!("s{begun}"), String::new());
                reply(json!({"sessionId": format!("s{begun}"), "configOptions": options}));
            }
            "session/set_config_option" => reply(json!({"configOptions": options})),
            "session/close" => {
                talks.remove(&session);
                reply(json!({}));
            }
            "session/prompt" => {
                dies(&mut asked);
                if var("FAKE_LAPSED").is_some_and(|p| std::path::Path::new(&p).exists()) {
                    refuse(-32000, "Authentication required");
                    continue;
                }
                if var("FAKE_LIMIT").is_some() {
                    refuse(-32603, "You've hit your quota.");
                    continue;
                }
                let words = v["params"]["prompt"][0]["text"].as_str().unwrap_or("").to_string();
                let talk = talks.entry(session.clone()).or_default();
                talk.push_str(&words);
                for place in ["conversations", "brain", "annotations"] {
                    let _ = std::fs::create_dir_all(home.join(place)).and_then(|_| std::fs::write(home.join(place).join(&session), talk.as_str()));
                }
                if stopped(said, |v| v["method"] == "session/cancel") {
                    reply(json!({"stopReason": "cancelled"}));
                    continue;
                }
                let answer = answer(&words);
                for part in answer.split_inclusive(' ') {
                    say(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": part}}}}));
                }
                let (input, output) = (talk.chars().count(), answer.len());
                reply(json!({"stopReason": "end_turn", "usage": {"inputTokens": input, "outputTokens": output, "cachedReadTokens": 0, "totalTokens": input + output}}));
                talk.push_str(&answer);
            }
            _ => {}
        }
    }
}
