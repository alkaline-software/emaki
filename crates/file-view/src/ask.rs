//! A file asked for by a tool of a document, in the studio's file browser.

use std::path::PathBuf;

use file_browser::{Ask, Want};
use gpui::App;

use crate::i18n::t;

/// The files chosen; none where the person let it be.
async fn files(answer: file_browser::Answer) -> Option<Vec<PathBuf>> {
    Some(answer.await.ok()??.files()).filter(|f| !f.is_empty())
}

/// Pictures to put in a file, or one.
pub fn pictures(many: bool, cx: &mut App) -> impl std::future::Future<Output = Option<Vec<PathBuf>>> + use<> {
    files(file_browser::ask(Ask::new("picture", Want::Files { many }, t("Insert Picture"), "icons/photo.svg", t("Insert")).takes(crate::pictures::is_picture), cx))
}

/// A place for a new PDF, by this name to begin with, beside another file.
pub(crate) fn place(key: &'static str, title: &'static str, name: String, beside: Option<PathBuf>, cx: &mut App) -> impl std::future::Future<Output = Option<PathBuf>> + use<> {
    let takes = |name: &str| name.rsplit_once('.').is_none_or(|(_, e)| e.eq_ignore_ascii_case("pdf"));
    let asked = files(file_browser::ask(Ask::new(key, Want::Save { name }, title, "icons/device-floppy.svg", t("Save")).takes(takes).start(beside), cx));
    async move { asked.await?.into_iter().next() }
}

/// One file of these names, for a tool of a document.
pub fn one(key: &'static str, takes: fn(&str) -> bool, cx: &mut App) -> impl std::future::Future<Output = Option<PathBuf>> + use<> {
    let asked = files(file_browser::ask(Ask::new(key, Want::Files { many: false }, t("Open File"), "icons/folder-open.svg", t("Open")).takes(takes), cx));
    async move { asked.await?.into_iter().next() }
}
