//! A small model of the person's own AI subscription, reached through the command line they already have (Claude Code, Codex, Antigravity), and what is asked of it: what comes next in a text, and a question asked once.
//!
//! `talk.rs` is one process of an agent's, kept running and spoken to on its own wire; `antigravity.rs` is the home Antigravity is given, where nothing of a question can be kept; `pool.rs` keeps them between questions and lets them go after a rest; `place.rs` says what of a file is sent and reads the answer; `copilot.rs` asks what comes next, one question at a time. The crate has no window and names no product: a product says where the programs are and what they are given (`House`). Its rules are in `README.md` here.

mod agent;
mod antigravity;
mod copilot;
mod place;
mod pool;
mod talk;

pub use agent::{fast_model, light_of, Agent, House, Model, Offer, FAST_CLAUDE};
pub use copilot::{Choice, Copilot, A_MINUTE};
pub use place::{sent, Place, AFTER, BEFORE, FILE_MOST};
pub use pool::{Pool, REST};
pub use talk::{Answer, Ask, Failure, Stop, Used};
