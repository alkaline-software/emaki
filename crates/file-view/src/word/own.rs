//! The commands that are ours, beside the engine's: each is one of its `CommandSpec`s, so it is
//! run, undone and refused as the engine's are, and the tools name it the same way.

use std::sync::{Arc, LazyLock};

use wordcraft_doc::Document;
use wordcraft_engine::{CommandSpec, Registry, Session};

/// Every command there is, the engine's and ours. One of ours by the name of one of the engine's
/// stands in its place.
static ALL: LazyLock<Arc<Registry>> = LazyLock::new(|| {
    let ours: Vec<CommandSpec> = super::watermark::specs().into_iter().chain(super::pens::specs()).chain(super::several::specs()).chain(super::mail::specs()).chain(super::shapes::specs()).chain(super::cases::specs()).chain(super::covers::specs()).chain(super::heads::specs()).chain(super::frames::specs()).chain(super::both::specs()).chain(super::bits::specs()).collect();
    let theirs = wordcraft_engine::cmd::registry();
    let mut all: Vec<CommandSpec> = theirs.all().iter().filter(|spec| !ours.iter().any(|o| o.id == spec.id)).cloned().collect();
    all.extend(ours);
    Arc::new(Registry::new(all))
});

/// A session that knows them.
pub(crate) fn session(doc: Document) -> Session {
    let mut session = Session::new(doc);
    session.registry = ALL.clone();
    session
}
