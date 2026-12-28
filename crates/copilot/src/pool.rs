//! The agents' processes between questions: one started at the first question there is, taken up again by the next that asks the same model with the same system prompt, and let go after a rest.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::agent::{Agent, House, Offer};
use crate::talk::{held, Answer, Ask, Failure, Stop, Talk};

/// How long a process is kept with nothing asked of it.
pub const REST: Duration = Duration::from_secs(180);

/// What a process was started for. Claude Code's has its model and its system prompt from its command line, Antigravity's its system prompt; the rest is told with each question.
type Kind = (Agent, Option<String>, String, bool);

fn kind_of(ask: &Ask) -> Kind {
    match ask.agent {
        Agent::Claude => (ask.agent, ask.model.clone(), ask.system.clone(), ask.think),
        Agent::Codex => (ask.agent, None, String::new(), false),
        Agent::Antigravity => (ask.agent, None, ask.system.clone(), false),
    }
}

enum State {
    /// Ready for a question.
    Rests(Talk),
    /// Starting with no question waiting for it, or putting its last one behind it: ready in a moment.
    Comes,
    /// A question is being asked of it.
    Works,
}

struct Kept {
    kind: Kind,
    state: State,
    since: Instant,
    id: u64,
}

impl Kept {
    fn rests(&self) -> bool {
        matches!(self.state, State::Rests(_))
    }
}

#[derive(Default)]
struct Shelf {
    kept: Vec<Kept>,
    offers: HashMap<Agent, Offer>,
    /// A thread waits for the next one to have rested.
    watched: bool,
    next: u64,
}

pub struct Pool {
    house: House,
    rest: Duration,
    shelf: Mutex<Shelf>,
    turned: Condvar,
    me: Weak<Pool>,
}

impl Pool {
    pub fn new(house: House) -> Arc<Pool> {
        Pool::resting(house, REST)
    }

    /// With a rest of its own, for a test.
    pub fn resting(house: House, rest: Duration) -> Arc<Pool> {
        Arc::new_cyclic(|me| Pool { house, rest, shelf: Mutex::default(), turned: Condvar::new(), me: me.clone() })
    }

    /// Whether an agent's program is on this machine.
    pub fn has(&self, agent: Agent) -> bool {
        (self.house.program)(agent).is_some()
    }

    /// The answer to a question, asked on the thread that calls. A process at rest is taken, one still putting its last question behind it is waited for, and with neither there is a new one: questions asked at once each have their own.
    pub fn ask(&self, ask: &Ask, stop: &Stop, wait: Duration, heard: &mut dyn FnMut(&str) -> bool) -> Result<Answer, Failure> {
        // A process that ended while nothing was asked of it is found out by the question, which a second one then answers.
        for last in [false, true] {
            let (mut talk, id) = match self.take(&kind_of(ask)) {
                Some((talk, id)) => (talk, id),
                None => {
                    let id = self.enter(kind_of(ask), State::Works);
                    match Talk::start(&self.house, ask) {
                        Ok(talk) => (talk, id),
                        Err(e) => {
                            self.gone(id);
                            return Err(e);
                        }
                    }
                }
            };
            held(&self.shelf).offers.entry(ask.agent).and_modify(|o| o.signed_in = talk.offer.signed_in).or_insert_with(|| talk.offer.clone());
            let said = if stop.is_on() { Err(Failure::Stopped) } else { talk.ask(ask, stop, wait, heard) };
            match said {
                Err(Failure::Ended) if !last => self.gone(id),
                Err(Failure::Ended | Failure::SignedOut | Failure::Old) => {
                    self.gone(id);
                    return said;
                }
                _ => {
                    self.settle(talk, id);
                    return said;
                }
            }
        }
        Err(Failure::Ended)
    }

    /// A process started and kept for a question to come, on a thread of its own.
    pub fn warm(&self, ask: &Ask) {
        let kind = kind_of(ask);
        if held(&self.shelf).kept.iter().any(|k| k.kind == kind) {
            return;
        }
        let id = self.enter(kind, State::Comes);
        let (Some(me), ask) = (self.me.upgrade(), ask.clone()) else { return };
        let begun = std::thread::Builder::new().name("copilot-warm".into()).spawn(move || match Talk::start(&me.house, &ask) {
            Ok(talk) if talk.offer.signed_in => me.put(talk, id),
            _ => me.gone(id),
        });
        if begun.is_err() {
            self.gone(id);
        }
    }

    /// Whether the person is signed in to an agent and which models it lists, as it last said; `afresh` asks it again. No model is called.
    pub fn offer(&self, agent: Agent, afresh: bool) -> Result<Offer, Failure> {
        if !afresh {
            if let Some(o) = held(&self.shelf).offers.get(&agent).filter(|o| !o.models.is_empty()) {
                return Ok(o.clone());
            }
        }
        let mut talk = Talk::start(&self.house, &Ask { agent, model: None, system: String::new(), words: String::new(), think: false })?;
        if talk.offer.signed_in {
            talk.learn()?;
        }
        held(&self.shelf).offers.insert(agent, talk.offer.clone());
        Ok(talk.offer.clone())
    }

    /// Every process at rest let go now.
    pub fn let_go(&self) {
        let gone: Vec<Kept> = {
            let mut shelf = held(&self.shelf);
            let (rested, busy) = std::mem::take(&mut shelf.kept).into_iter().partition(Kept::rests);
            shelf.kept = busy;
            rested
        };
        drop(gone);
    }

    /// How many processes there are, at rest or at work.
    pub fn count(&self) -> usize {
        held(&self.shelf).kept.len()
    }

    /// One of that kind at rest, waited for while one is on its way there and none is.
    fn take(&self, kind: &Kind) -> Option<(Talk, u64)> {
        let mut shelf = held(&self.shelf);
        loop {
            if let Some(k) = shelf.kept.iter_mut().find(|k| k.kind == *kind && k.rests()) {
                let id = k.id;
                if let State::Rests(mut talk) = std::mem::replace(&mut k.state, State::Works) {
                    if talk.runs() {
                        return Some((talk, id));
                    }
                }
                shelf.kept.retain(|k| k.id != id);
                continue;
            }
            if !shelf.kept.iter().any(|k| k.kind == *kind && matches!(k.state, State::Comes)) {
                return None;
            }
            shelf = self.turned.wait(shelf).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn enter(&self, kind: Kind, state: State) -> u64 {
        let mut shelf = held(&self.shelf);
        shelf.next += 1;
        let id = shelf.next;
        shelf.kept.push(Kept { kind, state, since: Instant::now(), id });
        id
    }

    fn gone(&self, id: u64) {
        held(&self.shelf).kept.retain(|k| k.id != id);
        self.turned.notify_all();
    }

    /// The question put behind it on a thread of its own, so its answer does not wait for that.
    fn settle(&self, mut talk: Talk, id: u64) {
        let Some(me) = self.me.upgrade() else { return };
        if let Some(k) = held(&self.shelf).kept.iter_mut().find(|k| k.id == id) {
            k.state = State::Comes;
        }
        let begun = std::thread::Builder::new().name("copilot-settle".into()).spawn(move || if talk.settle() { me.put(talk, id) } else { me.gone(id) });
        if begun.is_err() {
            self.gone(id);
        }
    }

    /// Put at rest, unless one of its kind rests already.
    fn put(&self, talk: Talk, id: u64) {
        let spare = {
            let mut shelf = held(&self.shelf);
            let Some(kind) = shelf.kept.iter().find(|k| k.id == id).map(|k| k.kind.clone()) else { return };
            if shelf.kept.iter().any(|k| k.kind == kind && k.rests()) {
                shelf.kept.retain(|k| k.id != id);
                Some(talk)
            } else {
                if let Some(k) = shelf.kept.iter_mut().find(|k| k.id == id) {
                    (k.state, k.since) = (State::Rests(talk), Instant::now());
                }
                if !shelf.watched {
                    shelf.watched = self.watch();
                }
                None
            }
        };
        self.turned.notify_all();
        drop(spare);
    }

    /// A thread that sleeps until the one longest at rest has rested, lets it go, and ends with the last.
    fn watch(&self) -> bool {
        let me = self.me.clone();
        let rest = self.rest;
        std::thread::Builder::new()
            .name("copilot-rest".into())
            .spawn(move || {
                let mut nap = rest;
                loop {
                    std::thread::sleep(nap);
                    let Some(me) = me.upgrade() else { return };
                    let gone: Vec<Kept> = {
                        let mut shelf = held(&me.shelf);
                        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut shelf.kept).into_iter().partition(|k| k.rests() && k.since.elapsed() >= rest);
                        shelf.kept = kept;
                        match shelf.kept.iter().map(|k| k.since).min() {
                            // One at work is looked at again a whole rest on.
                            Some(first) => nap = rest.saturating_sub(first.elapsed()).max(rest / 20),
                            None => shelf.watched = false,
                        }
                        if !shelf.watched {
                            drop(shelf);
                            drop(gone);
                            return;
                        }
                        gone
                    };
                    drop(gone);
                }
            })
            .is_ok()
    }
}
