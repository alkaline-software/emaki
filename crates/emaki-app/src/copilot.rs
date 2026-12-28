//! What comes next as a person writes in a file, from the AI they have: the studio's copilot (`crates/copilot`) set by the settings and handed to the files' panes (`file_view::suggest`). Its processes are those the explanations and the outline are asked of (`explain::pool`), and its model is the one chosen in Settings, Agents.

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use ::copilot::{Agent, Choice, Copilot};
use emaki_core::config::Config;
use emaki_core::explain;
use futures::channel::oneshot;

fn whole() -> &'static Copilot {
    static WHOLE: OnceLock<Copilot> = OnceLock::new();
    WHOLE.get_or_init(|| Copilot::new(explain::pool().clone()))
}

/// Whether an agent is ready, asked of it anew (`Copilot::look`). It waits
/// for the agent: off the window's thread.
pub fn look(agent: Agent) -> Result<::copilot::Offer, ::copilot::Failure> {
    whole().look(agent)
}

/// Why nothing came the last time something was asked, while that stands.
pub fn trouble() -> Option<::copilot::Failure> {
    whole().trouble()
}

pub fn agent_of(cfg: &Config) -> Agent {
    Agent::of(&cfg.app.suggest_from).unwrap_or(Agent::Claude)
}

/// The settings as they are now. Off, nothing of it is made.
pub fn take(cfg: &Config) {
    thread_local! {
        static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let on = cfg.app.suggest;
    if on {
        let agent = agent_of(cfg);
        whole().set(Some(Choice { agent, model: explain::helper_model(&cfg.explain, explain::window_agent(agent)) }));
    } else if ON.get() {
        whole().set(None);
    }
    if ON.replace(on) != on {
        file_view::suggest::set(on.then(|| Rc::new(Next(whole().clone())) as Rc<dyn file_view::suggest::Suggest>));
    }
}

struct Next(Copilot);

impl file_view::suggest::Suggest for Next {
    fn takes(&self, path: &Path, bytes: usize) -> bool {
        bytes <= ::copilot::FILE_MOST && ::copilot::sent(path)
    }

    fn next(&self, p: file_view::suggest::Place) -> oneshot::Receiver<Option<String>> {
        let (tell, said) = oneshot::channel();
        self.0.next(::copilot::Place { name: p.name, lang: p.lang, before: p.before, after: p.after }, move |found| {
            let _ = tell.send(found);
        });
        said
    }

    fn leave(&self) {
        self.0.cancel();
    }

    fn ready(&self) {
        self.0.warm();
    }
}
