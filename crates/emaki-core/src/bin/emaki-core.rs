//! A small CLI over the core: list the index, render one session, sweep the
//! archive, sync search. It exists so the core can be checked without a window
//! and driven from a shell or a scheduled task.

use std::path::PathBuf;

use emaki_core::{adapters, archive, config::Config, redact::Redactor, render_md, search, store};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let cfg = Config::load();
    match cmd {
        "list" => {
            let refs = adapters::index_all(200, &cfg.agents);
            for r in refs.iter().filter(|r| !r.blank) {
                println!(
                    "{:<12} {:<38} {:<9} {:>8} {:<10} {}{}",
                    r.agent.as_str(),
                    r.session_id,
                    if r.archived { "archived" } else { "live" },
                    r.size,
                    r.state.phase.as_str(),
                    r.title,
                    if r.continued_in.is_empty() { String::new() } else { format!("  (went on in {})", r.continued_in) }
                );
            }
            eprintln!("{} sessions", refs.len());
        }
        "render" => {
            let target = args.get(1).expect("render <session-id|path>");
            let path = resolve(target, &cfg);
            let (session, _) = (adapters::load_path(&path), ());
            let mut session = session;
            store::annotate(&mut session);
            let redactor = Redactor::from_config(&cfg);
            print!("{}", render_md::render(&session, &cfg, &redactor));
        }
        "json" => {
            let target = args.get(1).expect("json <session-id|path>");
            let path = resolve(target, &cfg);
            let session = adapters::load_path(&path);
            println!("{}", serde_json::to_string_pretty(&session).unwrap());
        }
        "build" => {
            let target = args.get(1).expect("build <session-id|path>");
            let path = resolve(target, &cfg);
            let redactor = Redactor::from_config(&cfg);
            let (session, written) = store::build_one(&path, &cfg, &redactor);
            println!("{} rounds -> {:?}", session.rounds.len(), written);
        }
        "shells" => {
            let target = args.get(1).expect("shells <session-id|path>");
            let session = emaki_core::build::build_from_path(&resolve(target, &cfg), "");
            for sh in &session.shells {
                println!("{}  {}  {}  {}  {}  {}", if sh.agent { "agent" } else { "command" }, sh.id, sh.started, if sh.ended.is_empty() { "running" } else { &sh.status }, sh.ended, if sh.description.is_empty() { &sh.command } else { &sh.description });
                if sh.agent {
                    let path = emaki_core::build::agent_transcript(&session.transcript_path, &sh.id);
                    println!("    last step: {}", emaki_core::build::agent_step(&path).unwrap_or_else(|| "nothing yet".into()));
                }
            }
        }
        "outline" => {
            let target = args.get(1).expect("outline <session-id|path>");
            let session = emaki_core::build::build_from_path(&resolve(target, &cfg), "");
            let entries = emaki_core::outline::of(&session);
            if args.get(2).map(String::as_str) == Some("--summarize") {
                // What the window would ask a small model, and how long it takes.
                let asked: Vec<(String, String)> = entries.iter().filter(|e| e.wants_summary()).map(|e| (e.prompt.clone(), e.reply.clone())).collect();
                let began = std::time::Instant::now();
                let lines = emaki_core::outline::summarize(&cfg.explain, session.agent, &asked);
                let took = began.elapsed();
                let mut lines = lines.into_iter();
                for e in &entries {
                    let line = if e.wants_summary() { lines.next().flatten().unwrap_or_else(|| format!("(nothing came back) {}", e.title)) } else { e.title.clone() };
                    println!("{:>4}  {}  {}", e.round + 1, if e.wants_summary() { "*" } else { " " }, line);
                }
                println!("{} of {} entries asked about, {:.1}s", asked.len(), entries.len(), took.as_secs_f32());
                return;
            }
            if args.get(2).map(String::as_str) == Some("--overview") {
                // The overview the window would make: in one go, or with
                // `--overview <n>`, the first n rounds and then the rest
                // on top of them, as an update does.
                let lines: Vec<(usize, String)> = entries.iter().map(|e| (e.round, emaki_core::outline::overview_line(e, None))).collect();
                let began = std::time::Instant::now();
                let first = args.get(3).and_then(|n| n.parse::<usize>().ok()).map(|n| emaki_core::outline::overview(&cfg.explain, session.agent, None, &lines[..n.min(lines.len())]));
                let made = emaki_core::outline::overview(&cfg.explain, session.agent, first.flatten(), &lines);
                match made {
                    Some(o) => {
                        println!("{}\n", o.summary);
                        for (round, title) in &o.sections {
                            println!("{:>4}  {title}", round + 1);
                        }
                        println!("covers {} of {} rounds, {:.1}s", o.covered, entries.len(), began.elapsed().as_secs_f32());
                    }
                    None => println!("nothing came back, {:.1}s", began.elapsed().as_secs_f32()),
                }
                return;
            }
            for e in entries {
                println!("{:>4}  {:?}  {}\n      {}", e.round + 1, e.kind, e.title, e.gist);
            }
        }
        "git" => {
            let folder = std::fs::canonicalize(args.get(1).expect("git <folder> [path...]")).expect("a folder");
            println!("{:?}", emaki_core::git::branches(&folder));
            match emaki_core::git::status(&folder) {
                None => println!("not in a repository{}", emaki_core::git::trouble(&folder).map(|t| format!(": {}{}", t.words, t.fix.map(|f| format!(" (run: {f})")).unwrap_or_default())).unwrap_or_default()),
                Some(st) => {
                    for p in &args[2..] {
                        let path = folder.join(p);
                        println!("{p}  {:?}", st.mark(&path, path.is_dir()));
                    }
                    if args.len() < 3 {
                        println!("{st:#?}");
                    }
                }
            }
        }
        "files" => {
            let folder = args.get(1).expect("files <folder> [typed]");
            let all = emaki_core::files::list(folder);
            let typed = args.get(2).map(String::as_str).unwrap_or("");
            for e in emaki_core::files::matches(&all, typed, 20) {
                println!("{}", e.path);
            }
            eprintln!("{} in all", all.len());
        }
        "archive" => {
            let refs = adapters::index_all(200, &cfg.agents);
            let stats = archive::sweep(&refs);
            println!("{}", serde_json::to_string(&stats).unwrap());
            // What the agents no longer have is packed, as the app does.
            println!("{{\"packed\":{}}}", archive::pack_stale(&refs));
            println!("{}", serde_json::to_string(&archive::summary()).unwrap());
        }
        "sync" => {
            let refs = adapters::index_all(200, &cfg.agents);
            let mut idx = search::SearchIndex::open().expect("open search index");
            let report = idx.sync(&refs, args.iter().any(|a| a == "--force"));
            println!("{}", serde_json::to_string(&report).unwrap());
        }
        "search" => {
            let q = args[1..].join(" ");
            let idx = search::SearchIndex::open().expect("open search index");
            let res = idx.search(&q, 300, 4);
            for s in &res.sessions {
                println!("{} {} [{}] {} hits: {}", s.agent, s.id, emaki_core::paths::name_of_slug(&s.project).unwrap_or_else(|| s.project.clone()), s.hits, s.title);
                for m in &s.matches {
                    println!("    r{} {} {}", m.round, m.kind, m.snippet.replace('\x02', "[").replace('\x03', "]").replace('\n', " "));
                }
            }
            eprintln!("{} hits in {} sessions", res.total, res.sessions.len());
        }
        "bench" => {
            // emaki-core bench [<session-id|path> ...]: where the time goes
            // when a session opens. With no argument, the five largest
            // transcripts on this machine. Each stage is timed on its own,
            // so a slow open can be blamed on parsing, building or rendering
            // instead of guessed at.
            let mut targets: Vec<PathBuf> = args[1..].iter().map(|t| resolve(t, &cfg)).collect();
            if targets.is_empty() {
                let mut refs = adapters::index_all(0, &cfg.agents);
                refs.sort_by(|a, b| b.size.cmp(&a.size));
                targets = refs.into_iter().take(5).map(|r| r.path).collect();
            }
            let redactor = Redactor::from_config(&cfg);
            println!("{:>9}  {:>7}  {:>7}  {:>7}  {:>7}  {:>6}  {}", "bytes", "read", "build", "render", "total", "rounds", "session");
            for path in targets {
                let t0 = std::time::Instant::now();
                let rows = emaki_core::transcript::read_all(&path);
                let t_read = t0.elapsed();
                let t1 = std::time::Instant::now();
                let mut session = adapters::load_path(&path);
                store::annotate(&mut session);
                let t_build = t1.elapsed();
                let t2 = std::time::Instant::now();
                let md = render_md::render(&session, &cfg, &redactor);
                let t_render = t2.elapsed();
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                println!(
                    "{:>9}  {:>6}ms  {:>6}ms  {:>6}ms  {:>6}ms  {:>6}  {} ({} rows, {} KB md)",
                    size,
                    t_read.as_millis(),
                    t_build.as_millis(),
                    t_render.as_millis(),
                    t0.elapsed().as_millis(),
                    session.rounds.len(),
                    path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                    rows.len(),
                    md.len() / 1024
                );
            }
        }
        "options" => {
            // What each agent says a session in this folder can be set to,
            // asked of the agent now: its modes, its models and the effort
            // levels each one takes.
            let cwd = args.get(1).cloned().unwrap_or_else(|| std::env::current_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
            for adapter in adapters::all() {
                let options = adapter.catalog(&cwd).options;
                // Kept for the app's next launch, as the app keeps it.
                options.remember(adapter.id());
                if options.is_empty() {
                    eprintln!("{}: nothing to choose", adapter.id().as_str());
                    continue;
                }
                println!("{}", adapter.id().as_str());
                println!("  modes");
                for m in &options.modes {
                    println!("    {:<20} {:<22} {}", m.key, m.label, m.detail);
                }
                println!("  models");
                for m in &options.models {
                    let efforts: Vec<&str> = m.efforts.iter().map(|e| e.key.as_str()).collect();
                    println!("    {:<20} {:<22} {:<28} {}", m.key, m.label, m.resolved, efforts.join(" "));
                }
                println!("  efforts");
                for e in &options.efforts {
                    println!("    {:<20} {:<22} {}", e.key, e.label, e.detail);
                }
            }
        }
        "agents" => {
            // Every agent the catalog knows, and what looking for it
            // here finds: where its program is, its version, and whether
            // a sign-in was seen.
            // `emaki-core agents --commands`: ask the network whether what
            // each install command fetches is still published.
            if args.get(1).is_some_and(|a| a == "--commands") {
                for a in emaki_core::agents::all().iter().chain(emaki_core::agents::tools()) {
                    for w in a.install {
                        println!("{:<12} {}", a.id, emaki_core::agents::source_of(w).unwrap_or_else(|| format!("(nothing to ask) {}", w.command)));
                    }
                }
                let stale = emaki_core::agents::stale_commands();
                println!("{} no longer published{}", stale.len(), stale.iter().map(|c| format!("\n  {c}")).collect::<String>());
                return;
            }
            // `emaki-core agents --updates`: the newest release of each
            // agent that does not update itself, whether the window updates
            // it by itself, and its update command.
            if args.get(1).is_some_and(|a| a == "--updates") {
                for (id, f) in emaki_core::agents::detect_all() {
                    let Some(a) = emaki_core::agents::by_id(&id) else { continue };
                    let Some(path) = f.path.as_deref() else { continue };
                    let Some(latest) = emaki_core::agents::latest_version(a, path) else { continue };
                    let command = emaki_core::agents::update_command(a, path).unwrap_or("");
                    let how = if emaki_core::agents::updates_unasked(a, path) { "by itself" } else { "at the button" };
                    println!("{id:<12} {} -> {latest}{}  {:?}, {how}  {command}", f.version, if emaki_core::agents::newer(&latest, &f.version) { " (newer)" } else { "" }, emaki_core::agents::installed_by(path));
                }
                return;
            }
            for (id, f) in emaki_core::agents::detect_all() {
                match &f.path {
                    Some(p) => println!("{id:<14} {:<10} {}  {}", if f.version.is_empty() { "?" } else { f.version.as_str() }, if f.signed { "signed in" } else { "no sign-in seen" }, p.display()),
                    None => println!("{id:<12} not installed{}", if f.home { " (its settings folder is here)" } else { "" }),
                }
            }
        }
        "peers" => {
            // Every session with an inbox right now, and whether a message
            // could be delivered to it.
            let mut peers: Vec<_> = emaki_core::peer::registry().into_values().collect();
            peers.sort_by(|a, b| a.session_id.cmp(&b.session_id));
            for p in &peers {
                println!("{:<38} pid {:<7} {:<10} {:<8} {}", p.session_id, p.pid, p.kind, p.status, p.cwd);
            }
            eprintln!("{} sessions with an inbox", peers.len());
        }
        "inbox" => {
            // emaki-core inbox <session-id> <message...>: deliver into a
            // running terminal session.
            let sid = args.get(1).expect("inbox <session-id> <message>").clone();
            // `--again` sends the words as a repeat of the last ones.
            let again = args.get(2).is_some_and(|a| a == "--again");
            let text = args[if again { 3 } else { 2 }..].join(" ");
            let peers = emaki_core::peer::registry();
            let p = peers.get(&sid).expect("no inbox for that session");
            match emaki_core::peer::send(p, &text, again) {
                Ok(d) => println!("delivered {} status={} receipts={}", d.msg_id, d.status, d.receipts.len()),
                Err(e) => println!("refused: {e}"),
            }
        }
        "screen" => {
            // emaki-core screen [agent] < text: what a terminal's screen,
            // piped in, says the session is doing or asking.
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
            let agent = args.get(1).and_then(|a| emaki_core::model::AgentId::parse(a)).unwrap_or_default();
            use emaki_core::cli;
            println!("working: {:?}", cli::working_on_screen(agent, &text));
            println!("suggestion: {:?}", emaki_core::driver::suggestion_on_screen(&text));
            println!("input: {:?} held: {:?} mode: {:?} model: {:?}", cli::prompt_words(agent, &text), cli::held_on_screen(agent, &text), cli::mode_on_screen(agent, &text, &[]), cli::model_on_screen(agent, &text));
            println!("dialog: {:#?}", cli::dialog_on_screen(agent, &text));
        }
        "format" => {
            // emaki-core format <file>: the file as a save would write
            // it with every language on, or why it was not formatted.
            let path = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_default());
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lang = emaki_core::render_md::lang_for_path(&path.to_string_lossy());
            match emaki_core::format::format(lang, &path, &text, &emaki_core::format::all_keys()) {
                Ok(Some(formed)) => print!("{formed}"),
                Ok(None) => eprintln!("(as it is)"),
                Err(why) => eprintln!("not formatted: {why}"),
            }
        }
        "explain" => {
            // emaki-core explain <command...>: put one shell command into
            // plain words the way a permission card does, cached by content.
            // A probe of the model call, which the tests never make.
            let command = args[1..].join(" ");
            let mut input = serde_json::Map::new();
            input.insert("command".into(), serde_json::Value::String(command));
            let (tx, rx) = std::sync::mpsc::channel::<String>();
            let ex = emaki_core::explain::Explainer::new(cfg.explain.clone(), std::sync::Arc::new(move |_: &str, text: &str| {
                let _ = tx.send(text.to_string());
            }));
            let cached = !ex.lookup("Bash", &input).is_empty();
            // As a Claude Code session would ask; `EMAKI_HELPER=codex`, as a
            // Codex one.
            let agent = if std::env::var("EMAKI_HELPER").is_ok_and(|v| v == "codex") { emaki_core::model::AgentId::Codex } else { emaki_core::model::AgentId::ClaudeCode };
            ex.request(agent, "probe", "Bash", &input, true);
            match rx.recv_timeout(std::time::Duration::from_secs(cfg.explain.timeout_s + 5)) {
                Ok(text) if !text.is_empty() => println!("{text}\n  ({})", if cached { "from the cache" } else { "from the model" }),
                Ok(_) => println!("no explanation: the model gave nothing usable (is `claude` logged in?)"),
                Err(_) => println!("no explanation: timed out"),
            }
        }
        "statusline" => {
            // emaki-core statusline [install|restore]: what Claude Code's
            // status line is, or make it Emaki's script and back.
            use emaki_core::statusline::{self, State};
            let result = match args.get(1).map(String::as_str) {
                Some("install") => statusline::install(),
                Some("restore") => statusline::restore(),
                Some(other) => Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("statusline install | restore, not {other}"))),
                None => Ok(()),
            };
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
            match statusline::state() {
                State::Emaki { current: true } => println!("Emaki's script: {}", statusline::script_path().display()),
                State::Emaki { current: false } => println!("Emaki's script at {}, older than this build (install again to refresh it)", statusline::script_path().display()),
                State::Other(cmd) => println!("another command: {cmd}"),
                State::None => println!("none set in {}", statusline::settings_file().display()),
            }
        }
        "update" if args.get(1).map(String::as_str) == Some("install") => {
            // emaki-core update install <version> [<bundle>]: fetch that
            // release's installer and put it in place, over the named
            // bundle (macOS) or the running one. The app's own Update
            // button, from a terminal, for trying the swap on a copy.
            let version = args.get(2).expect("update install <version> [<bundle>]").clone();
            let bundle = args.get(3).map(PathBuf::from);
            let file = match emaki_core::update::download(&version, &|done, total| {
                if let Some(t) = total {
                    eprint!("\r{done} of {t} bytes");
                }
            }) {
                Ok(f) => f,
                Err(e) => {
                    println!("download failed: {e}");
                    std::process::exit(1);
                }
            };
            eprintln!("\nfetched {}", file.display());
            match emaki_core::update::install_into(&file, bundle.as_deref()) {
                Ok(()) => println!("installed {version}; the new app is starting"),
                Err(e) => {
                    println!("install failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        "update" => {
            // emaki-core update: what the newest release is, against this
            // build. A probe of the check the app makes once a day.
            let current = emaki_core::update::current_version();
            match emaki_core::update::latest() {
                Ok(latest) if emaki_core::update::is_newer(&latest, current) => println!("{latest} is available (this is {current}): {}", emaki_core::update::release_page(&latest)),
                Ok(latest) => println!("{current} is the newest release (GitHub has {latest})"),
                Err(e) => println!("could not check: {e}"),
            }
        }
        "tty" => {
            // emaki-core tty <cwd> [--step <secs>:<keys>]... -- <argv>... :
            // any program on a pty with no window; each step waits that
            // long after the one before, sends its keys (\r, \t, \e, \Z
            // for ⇧Tab, \C for Ctrl+C) and prints the screen. A probe of
            // an agent's own terminal.
            let cwd = args.get(1).expect("tty <cwd> [--step <secs>:<keys>]... -- <argv>...").clone();
            let mut steps: Vec<(f64, String)> = Vec::new();
            let mut it = args[2..].iter();
            let mut argv: Vec<String> = Vec::new();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--step" => {
                        let s = it.next().cloned().unwrap_or_default();
                        let (secs, keys) = s.split_once(':').unwrap_or((&s, ""));
                        steps.push((secs.parse().unwrap_or(1.0), keys.replace("\\r", "\r").replace("\\t", "\t").replace("\\Z", "\x1b[Z").replace("\\C", "\x03").replace("\\e", "\x1b").replace("\\n", "\n")));
                    }
                    "--" => {
                        argv = it.by_ref().cloned().collect();
                    }
                    _ => {}
                }
            }
            let pty = emaki_core::pty::Pty::spawn(&argv, &cwd, std::sync::Arc::new(|| {})).expect("spawn");
            for (i, (secs, keys)) in steps.iter().enumerate() {
                std::thread::sleep(std::time::Duration::from_secs_f64(*secs));
                if !keys.is_empty() {
                    pty.write(keys.as_bytes());
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
                println!("===== step {i} after {secs}s keys {:?} alive {} caret {:?} shown {}", keys, pty.alive(), pty.caret(), pty.cursor().is_some());
                let screen = if std::env::var_os("EMAKI_TTY_STYLED").is_some() { pty.styled() } else { pty.text() };
                for line in screen.lines() {
                    if !line.trim().is_empty() {
                        println!("{line}");
                    }
                }
            }
            pty.kill();
        }
        "watch" => {
            // emaki-core watch <agent> <cwd> [--resume <id>] [--size <cols>x<rows>]
            // [--secs <n>] [--shots <folder>] [--say <words>]... : run an
            // agent's own CLI on a pty with no window, paste each `--say`
            // with its Return once the input is on the screen and empty
            // (a `+<secs>:` before the words waits that long after the one
            // before instead; `=` before them presses them as keys, with no
            // Return), and print each change in what the window reads off
            // the screen. `--shots` keeps the screen at each
            // change. A real model call for each `--say`.
            use emaki_core::cli;
            let agent = args.get(1).and_then(|a| emaki_core::model::AgentId::parse(a)).expect("watch <agent> <cwd>");
            let cwd = args.get(2).expect("watch <agent> <cwd>").clone();
            let (mut resume, mut secs, mut shots, mut say, mut size) = (None, 60.0, None, Vec::new(), (100u16, 40u16));
            let mut it = args[3..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--resume" => resume = it.next().cloned(),
                    "--secs" => secs = it.next().and_then(|s| s.parse().ok()).unwrap_or(secs),
                    "--shots" => shots = it.next().map(std::path::PathBuf::from),
                    "--size" => size = it.next().and_then(|s| s.split_once('x')).and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?))).unwrap_or(size),
                    "--say" => say.extend(it.next().map(|k| k.replace("\\n", "\n").replace("\\r", "\r").replace("\\e", "\x1b"))),
                    _ => {}
                }
            }
            let id = resume.clone().unwrap_or_else(uuid_v4);
            let argv = cli::argv(agent, &id, resume.is_some(), "", "", "");
            let started = std::time::Instant::now();
            let pty = emaki_core::pty::Pty::spawn(&argv, &cwd, std::sync::Arc::new(|| {})).expect("spawn");
            pty.resize(size.1, size.0);
            if let Some(dir) = &shots {
                std::fs::create_dir_all(dir).expect("shots");
            }
            let (mut said, mut n) = (String::new(), 0);
            let mut say = say.into_iter().peekable();
            let mut sent_at = std::time::Instant::now();
            while started.elapsed().as_secs_f64() < secs && pty.alive() {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let screen = pty.styled();
                let working = cli::working_on_screen(agent, &screen).is_some();
                let words = cli::prompt_words(agent, &screen);
                let line = format!("working {working} input {words:?} dialog {} held {:?}", cli::dialog_on_screen(agent, &screen).is_some(), cli::held_on_screen(agent, &screen));
                if line != said {
                    println!("{:>6.2}s #{n} {line}", started.elapsed().as_secs_f64());
                    if let Some(dir) = &shots {
                        let _ = std::fs::write(dir.join(format!("{n:03}.txt")), &screen);
                    }
                    n += 1;
                    said = line;
                }
                let (after, _) = say.peek().and_then(|w| w.strip_prefix('+')).and_then(|w| w.split_once(':')).and_then(|(s, w)| Some((s.parse::<f64>().ok(), w))).unwrap_or((None, ""));
                let due = match after {
                    Some(s) => sent_at.elapsed().as_secs_f64() > s,
                    None => words.as_deref() == Some("") && !working && sent_at.elapsed().as_secs_f64() > 2.0 && pty.quiet_for().as_millis() > 300,
                };
                if let Some(w) = due.then(|| say.next()).flatten() {
                    let w = if after.is_some() { w.split_once(':').map(|(_, w)| w.to_string()).unwrap_or(w) } else { w };
                    println!("{:>6.2}s say {w:?}", started.elapsed().as_secs_f64());
                    if let Some(keys) = w.strip_prefix('=') {
                        pty.write(keys.as_bytes());
                    } else {
                        pty.paste(&w);
                        std::thread::sleep(std::time::Duration::from_millis(400));
                        pty.write(b"\r");
                    }
                    sent_at = std::time::Instant::now();
                }
            }
            println!("---\n{}\n---", pty.text());
            pty.kill();
        }
        "pty" => {
            // emaki-core pty <cwd> [--resume <id>] [--secs <n>] [--keys <text>]... :
            // run an interactive Claude Code on a pty with no window,
            // send each `--keys` once the prompt is up (\r, \t, \e and
            // \Z for ⇧Tab are read), and print what the screen and the
            // registry say. A probe of the hidden terminal.
            let cwd = args.get(1).expect("pty <cwd> [--resume <id>] [--secs <n>] [--keys <text>]").clone();
            let mut resume = None;
            let mut secs = 12.0;
            let mut keys: Vec<String> = Vec::new();
            let mut it = args[2..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--resume" => resume = it.next().cloned(),
                    "--secs" => secs = it.next().and_then(|s| s.parse().ok()).unwrap_or(secs),
                    "--keys" => keys.extend(it.next().map(|k| k.replace("\\r", "\r").replace("\\t", "\t").replace("\\Z", "\x1b[Z").replace("\\e", "\x1b"))),
                    _ => {}
                }
            }
            let id = resume.clone().unwrap_or_else(uuid_v4);
            let argv = emaki_core::pty::claude_argv(&id, resume.is_some(), "", "", "");
            let started = std::time::Instant::now();
            let pty = emaki_core::pty::Pty::spawn(&argv, &cwd, std::sync::Arc::new(|| {})).expect("spawn");
            println!("session {id} pid {}", pty.pid);
            let modes = emaki_core::options::Options::cached(emaki_core::model::AgentId::ClaudeCode).modes;
            let mut said = String::new();
            let mut up = false;
            let mut sent_at = std::time::Instant::now();
            let mut keys = keys.into_iter();
            // How still the screen is: the longest stretch with no output,
            // and how many 100 ms looks found output in the last 10 s.
            let (mut longest, mut bursts, mut looks) = (std::time::Duration::ZERO, 0u32, 0u32);
            while started.elapsed().as_secs_f64() < secs && pty.alive() {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let q = pty.quiet_for();
                longest = longest.max(q);
                if started.elapsed().as_secs_f64() > secs - 10.0 {
                    looks += 1;
                    if q < std::time::Duration::from_millis(100) {
                        bursts += 1;
                    }
                }
                let peer = emaki_core::peer::registry_all().into_iter().find(|p| p.pid == pty.pid);
                let mode = emaki_core::driver::mode_on_screen(&pty.text(), &modes);
                let line = format!("registry {:?} mode {:?}", peer.as_ref().map(|p| p.status.clone()), mode);
                if line != said {
                    println!("{:>5.1}s {line}", started.elapsed().as_secs_f64());
                    said = line;
                }
                up |= mode.is_some() && peer.is_some();
                if up && sent_at.elapsed().as_millis() > 1500 {
                    if let Some(k) = keys.next() {
                        println!("{:>5.1}s keys {k:?}", started.elapsed().as_secs_f64());
                        pty.write(k.as_bytes());
                        sent_at = std::time::Instant::now();
                    }
                }
            }
            let styled = pty.styled();
            println!("---\n{}\n---", pty.text());
            println!("cover: {:?}", emaki_core::driver::cover_on_screen(&styled));
            println!("notes: {:?}", emaki_core::driver::notes_on_screen(&styled));
            println!("working: {:?}", emaki_core::driver::working_on_screen(&styled));
            println!("suggestion: {:?}", emaki_core::driver::suggestion_on_screen(&styled));
            println!("prompt: {:?}", emaki_core::driver::prompt_on_screen(&styled));
            println!("dialog: {:?}", emaki_core::driver::dialog_on_screen(&styled));
            println!("cursor: {:?} edits its line: {}", pty.cursor(), pty.edits_its_line());
            println!("quiet now: {:?} longest: {:?} output in {bursts} of the last {looks} looks", pty.quiet_for(), longest);
            pty.kill();
        }
        "drive" => {
            // emaki-core drive <cwd> <message...>: start a fresh headless
            // session, send one message, print events until the turn ends.
            let cwd = args.get(1).expect("drive <cwd> <message>").clone();
            let text = args[2..].join(" ");
            let id = format!("{}", uuid_v4());
            let (tx, rx) = std::sync::mpsc::channel();
            let started = std::time::Instant::now();
            let d = emaki_core::driver::Driver::start(&id, &cwd, false, "", "", tx).expect("start claude");
            println!("started {id} in {:.1}s; mode={} model={}", started.elapsed().as_secs_f64(), d.mode(), d.model());
            let caps = d.caps();
            println!("commands: {} slash: {} skills: {} tools: {}", caps.commands.len(), caps.slash_commands.len(), caps.skills.len(), caps.tools.len());
            d.send(&text, Vec::new()).expect("send");
            loop {
                match rx.recv_timeout(std::time::Duration::from_secs(180)) {
                    Ok(emaki_core::driver::Event::Permission(p)) => {
                        println!("permission: {} {}", p.tool_name, serde_json::to_string(&p.input).unwrap());
                        if p.is_question() {
                            // Answer every question with its first option, so the
                            // wire for answers can be checked from a terminal.
                            let mut answers = serde_json::Map::new();
                            for q in emaki_core::model::questions_of(&p.input) {
                                if let Some((label, _)) = q.options.first() {
                                    answers.insert(q.question.clone(), serde_json::Value::String(label.clone()));
                                }
                            }
                            println!("answering: {}", serde_json::to_string(&answers).unwrap());
                            d.answer_question(&p.request_id, answers);
                        } else {
                            d.answer_permission(&p.request_id, true, "");
                        }
                    }
                    Ok(emaki_core::driver::Event::Result(r)) => {
                        println!("result: {} error={} {}ms ${:.4}", r.subtype, r.is_error, r.duration_ms, r.cost_usd);
                        break;
                    }
                    Ok(emaki_core::driver::Event::Exit { code, error }) => {
                        println!("exit: {code:?} {error}");
                        break;
                    }
                    Ok(other) => println!("event: {other:?}"),
                    Err(_) => {
                        println!("timeout");
                        break;
                    }
                }
            }
            d.stop();
            let path = emaki_core::paths::projects_dir();
            let found = emaki_core::transcript::iter_transcripts(&path).into_iter().find(|p| p.file_stem().map(|s| s == id.as_str()).unwrap_or(false));
            println!("transcript: {found:?}");
            if let Some(p) = found {
                let s = adapters::load_path(&p);
                println!("rounds={} title={:?} state={:?}", s.rounds.len(), s.title, emaki_core::build::turn_state(&emaki_core::transcript::read_all(&p), "").phase);
            }
        }
        "remote" => {
            // emaki-core remote: the remote computers and what each said of
            // itself; `add <[user@]host[:port]> [--password <pw>]`,
            // `remove <id>`, `rename <id> <name>`, `link <id> [--secs <n>]` (copy its sessions
            // and follow them, printing how the link stands).
            use emaki_core::remote;
            match args.get(1).map(String::as_str) {
                Some("add") => {
                    let typed = args.get(2).expect("remote add <[user@]host[:port]>");
                    let password = args.iter().position(|a| a == "--password").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
                    let (user, rest) = typed.rsplit_once('@').map(|(u, h)| (u.to_string(), h.to_string())).unwrap_or((String::new(), typed.clone()));
                    let (host, port) = match rest.rsplit_once(':') {
                        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse().unwrap()),
                        _ => (rest.clone(), 0),
                    };
                    let d = remote::draft(&host, &user, port);
                    let mut got = remote::probe(&d);
                    if matches!(&got, Err(e) if e == "permission denied") && !password.is_empty() {
                        got = remote::install_key(&d, &password).and_then(|_| remote::probe(&d));
                    }
                    match got {
                        Ok(p) => {
                            let d = remote::settle(&d, &p).expect("keep");
                            println!("{} ({}): {:?}", d.id, d.address(), p)
                        }
                        Err(e) => {
                            eprintln!("could not reach it: {e}");
                            std::process::exit(1);
                        }
                    }
                }
                Some("remove") => remote::remove(args.get(2).expect("remote remove <id>")).expect("remove"),
                Some("rename") => remote::rename(args.get(2).expect("remote rename <id> <name>"), args.get(3).expect("remote rename <id> <name>")).expect("rename"),
                Some("link") => {
                    let id = args.get(2).expect("remote link <id>");
                    let secs: u64 = args.iter().position(|a| a == "--secs").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(30);
                    let d = remote::find(id).expect("no such remote");
                    // Each line with the seconds since the start, to time
                    // how soon a computer woken or put to sleep is told.
                    let t0 = std::time::Instant::now();
                    let link = remote::Link::start(d, std::sync::Arc::new(move |id: &str, st: remote::LinkStatus| println!("{:>7.1}s {id}: {:?}", t0.elapsed().as_secs_f32(), st.state)), std::sync::Arc::new(move || println!("{:>7.1}s copy changed", t0.elapsed().as_secs_f32())));
                    std::thread::sleep(std::time::Duration::from_secs(secs));
                    link.stop();
                }
                _ => {
                    for d in remote::remotes() {
                        println!("{:<16} {:<28} {:?}", d.id, d.address(), remote::probed(&d.id));
                    }
                }
            }
        }
        "codex" | "agy" => {
            // emaki-core codex options [cwd]: what a Codex session can be
            // set to and the commands it takes; no model call.
            // emaki-core codex drive <cwd> [--resume <id>] [--mode <m>]
            // [--model <m>] [--effort <e>] [--deny] [--stop <secs>] <message...>:
            // one turn through the app server (a real model call),
            // printing each event; leave is given, or with --deny refused,
            // and a question is answered with its first option.
            // `agy` in place of `codex` does the same with the Antigravity
            // CLI, whose leave is refused unless `--allow` says to give
            // it; `agy usage` prints the account's limits.
            use emaki_core::driver::Event;
            let agy = args[0] == "agy";
            let agent = if agy { emaki_core::model::AgentId::Antigravity } else { emaki_core::model::AgentId::Codex };
            match args.get(1).map(String::as_str) {
                Some("usage") if agy => match emaki_core::antigravity::usage() {
                    Ok(buckets) => println!("{}", serde_json::to_string_pretty(&buckets).unwrap()),
                    Err(e) => println!("error: {e}"),
                },
                Some("options") => {
                    let cwd = args.get(2).cloned().unwrap_or_default();
                    let catalog = if agy { emaki_core::antigravity::catalog(&cwd) } else { emaki_core::codex::catalog(&cwd) };
                    match catalog {
                        Ok(c) => {
                            println!("{}", serde_json::to_string_pretty(&c.options).unwrap());
                            for cmd in c.commands.iter().take(12) {
                                println!("/{}  {}", cmd.name, cmd.description.chars().take(70).collect::<String>());
                            }
                            println!("{} commands", c.commands.len());
                        }
                        Err(e) => println!("error: {e}"),
                    }
                }
                Some("drive") => {
                    let cwd = args.get(2).expect("codex drive <cwd> <message>").clone();
                    let mut rest: Vec<String> = args[3..].to_vec();
                    let mut take = |flag: &str| -> Option<String> {
                        let i = rest.iter().position(|a| a == flag)?;
                        rest.remove(i);
                        (i < rest.len()).then(|| rest.remove(i))
                    };
                    let (resume, mode, model, effort, stop) = (take("--resume"), take("--mode"), take("--model"), take("--effort"), take("--stop"));
                    // `--then <secs>:<message>`: a second message that many
                    // seconds in, sent as the window sends one mid-turn.
                    let mut then: Option<(std::time::Instant, String)> = take("--then").and_then(|t| t.split_once(':').and_then(|(secs, msg)| Some((std::time::Instant::now() + std::time::Duration::from_secs(secs.parse().ok()?), msg.to_string()))));
                    // A picture goes as the window sends one: base64 in a block.
                    let images: Vec<serde_json::Value> = take("--image").and_then(|p| emaki_core::driver::image_block(std::path::Path::new(&p), "image/png")).into_iter().collect();
                    let deny = rest.iter().position(|a| a == "--deny").map(|i| rest.remove(i)).is_some();
                    let allow = rest.iter().position(|a| a == "--allow").map(|i| rest.remove(i)).is_some();
                    let deny = deny || (agy && !allow);
                    let text = rest.join(" ");
                    let (tx, rx) = std::sync::mpsc::channel();
                    let started = std::time::Instant::now();
                    let d = match emaki_core::driver::start(agent, resume.as_deref().unwrap_or(""), &cwd, resume.is_some(), mode.as_deref().unwrap_or(""), model.as_deref().unwrap_or(""), tx) {
                        Ok(d) => d,
                        Err(e) => {
                            println!("could not start: {e}");
                            return;
                        }
                    };
                    println!("session {} in {:.1}s; mode={} model={} effort={}", d.session_id(), started.elapsed().as_secs_f64(), d.mode(), d.model(), d.effort());
                    if let Some(e) = effort {
                        println!("effort {e}: {:?}", d.set_effort(&e).map_err(|e| e.0));
                    }
                    println!("terminal: {}", d.attach().map(|a| a.join(" ")).unwrap_or_else(|| "none".into()));
                    println!("send: {:?}", d.send(&text, images).map_err(|e| e.0));
                    let stop_at = stop.and_then(|s| s.parse::<u64>().ok()).map(|s| std::time::Instant::now() + std::time::Duration::from_secs(s));
                    let mut plans = 0;
                    let mut stopped = false;
                    loop {
                        if !stopped && stop_at.is_some_and(|at| std::time::Instant::now() > at) {
                            stopped = true;
                            println!("{:.0}s interrupt: {:?} state={:?} queued={:?}", started.elapsed().as_secs_f64(), d.interrupt().map_err(|e| e.0), d.state(), d.queued());
                        }
                        if then.as_ref().is_some_and(|(at, _)| std::time::Instant::now() > *at) {
                            let (_, msg) = then.take().unwrap();
                            println!("{:.0}s then: {:?} state={:?}", started.elapsed().as_secs_f64(), d.send(&msg, Vec::new()).map_err(|e| e.0), d.state());
                        }
                        match rx.recv_timeout(std::time::Duration::from_secs(if stop_at.is_some() || then.is_some() { 1 } else { 240 })) {
                            Ok(Event::Permission(p)) => {
                                println!("asks: {} {}", p.tool_name, serde_json::to_string(&p.input).unwrap().chars().take(600).collect::<String>());
                                if p.is_question() {
                                    let mut answers = serde_json::Map::new();
                                    for q in emaki_core::model::questions_of(&p.input) {
                                        if let Some((label, _)) = q.options.first() {
                                            answers.insert(q.question.clone(), serde_json::Value::String(label.clone()));
                                        }
                                    }
                                    println!("answering: {}", serde_json::to_string(&answers).unwrap());
                                    d.answer_question(&p.request_id, answers);
                                } else {
                                    if p.tool_name == "ExitPlanMode" {
                                        plans += 1;
                                    }
                                    d.answer_permission(&p.request_id, !deny, "");
                                }
                            }
                            Ok(Event::Result(r)) => {
                                println!("{:.0}s result: {} error={} {}ms queued={} state={:?} mode={}", started.elapsed().as_secs_f64(), r.subtype, r.is_error, r.duration_ms, r.queued, d.state(), d.mode());
                                // A plan's go-ahead starts one more turn.
                                std::thread::sleep(std::time::Duration::from_millis(300));
                                if d.state() != emaki_core::driver::State::Running && d.pending_permissions().is_empty() && plans != 1 {
                                    break;
                                }
                                plans += 1;
                            }
                            Ok(Event::Exit { code, error }) => {
                                println!("exit: {code:?} {error}");
                                break;
                            }
                            Ok(Event::Init(c)) => println!("now: mode={} model={}", c.mode, c.model),
                            Ok(other) => println!("event: {other:?}"),
                            Err(_) if stop_at.is_some() || then.is_some() => {}
                            Err(_) => {
                                println!("timeout");
                                break;
                            }
                        }
                    }
                    let id = d.session_id();
                    d.stop();
                    println!("session {id}");
                }
                _ => eprintln!("usage: emaki-core codex options [cwd] | codex drive <cwd> [--resume <id>] [--mode <m>] [--model <m>] [--effort <e>] [--deny] [--stop <secs>] <message> | agy options [cwd] | agy usage | agy drive <cwd> [--resume <id>] [--mode <m>] [--model <m>] [--effort <e>] [--allow] [--stop <secs>] <message>"),
            }
        }
        // The tokens each project used and what they would cost, and with
        // --sessions each session.
        "usage" => {
            let refs = adapters::index_all(200, &cfg.agents);
            let began = std::time::Instant::now();
            let mut index = emaki_core::usage::Usage::open().expect("the index's database");
            index.sync(&refs);
            let took = began.elapsed();
            let keys: Vec<(String, &str)> = refs.iter().map(|r| (format!("{}:{}", r.agent.as_str(), r.session_id), r.folder())).collect();
            let all = emaki_core::usage::report(index.book(), keys.iter().map(|(k, f)| (k.as_str(), *f)), args.iter().find(|a| a.starts_with('/')).map(String::as_str), None);
            let line = |s: &emaki_core::usage::Sum, what: &str| {
                let t = &s.tokens;
                println!("{:>14} {:>12} {:>12} {:>12} {:>15} {:>10.2} {:>12}  {what}", t.total(), t.input, t.output, t.written(), t.read, s.dollars, s.unpriced);
            };
            println!("{:>14} {:>12} {:>12} {:>12} {:>15} {:>10} {:>12}", "tokens", "input", "output", "cache write", "cache read", "dollars", "unpriced");
            line(&all.sum, "all");
            all.models.iter().for_each(|(m, s)| line(s, m));
            all.folders.iter().for_each(|f| line(&f.sum, &format!("{}{}", f.folder, if f.own { " (itself)" } else { "" })));
            if args.iter().any(|a| a == "--sessions") {
                all.heavy.iter().for_each(|(k, s)| line(s, k));
            }
            eprintln!("{} sessions, {} days, {took:?}", all.sessions, all.days.len());
        }
        _ => {
            eprintln!("usage: emaki-core list | usage [<folder>] [--sessions] | render <id> | json <id> | build <id> | archive | sync [--force] | search <words> | bench [<id>...] | peers | inbox <id> <text> | explain <command> | update | statusline [install|restore] | drive <cwd> <text> | pty <cwd> [--resume <id>] [--secs <n>] [--keys <text>] | watch <agent> <cwd> [--say <text>] [--shots <folder>]");
        }
    }
}

fn uuid_v4() -> String {
    // Random enough for a session id: time, pid and a hash mixed into the v4 layout.
    let mut bytes = [0u8; 16];
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut x = t as u64 ^ ((t >> 64) as u64).rotate_left(17) ^ (std::process::id() as u64).rotate_left(32);
    for b in bytes.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}{}{}{}-{}{}-{}{}-{}{}-{}{}{}{}{}{}", h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15])
}

fn resolve(target: &str, cfg: &Config) -> PathBuf {
    let p = PathBuf::from(target);
    if p.exists() {
        return p;
    }
    adapters::index_all(0, &cfg.agents)
        .into_iter()
        .find(|r| r.session_id == target || r.session_id.starts_with(target))
        .map(|r| r.path)
        .unwrap_or_else(|| panic!("no session {target}"))
}

