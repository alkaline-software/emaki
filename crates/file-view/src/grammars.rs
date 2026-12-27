//! The languages whose grammars are fetched (`file_core::grammars`): put
//! into the highlighter's registry once they are here, and offered with a
//! pill at the code's corner while they are not. A grammar that is here is
//! compiled from WebAssembly on a thread of its own, at launch for those
//! fetched before and at once for one just come, and every tab showing its
//! language is colored then.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::ActiveTheme as _;
use file_core::grammars::{self, Grammar};

use crate::i18n::tf;
use crate::pane::{each, Pane, PaneEvent};
use crate::widgets::{choice_pill, Press};

/// Whether a grammar can be fetched and run here.
const HERE: bool = cfg!(feature = "languages");

/// The languages in the registry, and those on their way there.
static READY: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
static COMING: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

fn holds(set: &Mutex<Option<HashSet<&'static str>>>, key: &str) -> bool {
    set.lock().ok().and_then(|s| s.as_ref().map(|s| s.contains(key))).unwrap_or(false)
}

fn put(set: &Mutex<Option<HashSet<&'static str>>>, key: &'static str, on: bool) {
    if let Ok(mut s) = set.lock() {
        let s = s.get_or_insert_with(HashSet::new);
        if on {
            s.insert(key);
        } else {
            s.remove(key);
        }
    }
}

/// Whether a fetched language colors its code now.
pub fn ready(key: &str) -> bool {
    holds(&READY, key)
}

/// A language that is here, compiled and registered under its key. Slow:
/// never on the main thread.
#[cfg(feature = "languages")]
pub fn install(grammar: &'static Grammar) -> Result<(), String> {
    use gpui_component::highlighter::{load_wasm_language, LanguageConfig, LanguageRegistry};
    let here = grammars::read(grammar.key).ok_or("the grammar is not here")?;
    let language = load_wasm_language(grammar.symbol, &here.wasm).map_err(|e| e.to_string())?;
    // A query the grammar does not take leaves the code plain: said, and
    // the language kept out of the registry.
    let query = format!("{}{}{}", here.injections, here.locals, here.highlights);
    tree_sitter::Query::new(&language, &query).map_err(|e| e.to_string())?;
    LanguageRegistry::singleton().register(grammar.key, &LanguageConfig::new(grammar.key, language, vec![], &here.highlights, &here.injections, &here.locals));
    put(&READY, grammar.key, true);
    Ok(())
}

#[cfg(not(feature = "languages"))]
pub fn install(_: &'static Grammar) -> Result<(), String> {
    Err(String::new())
}

/// Every language fetched before, registered on a thread of its own as
/// the app starts: a code block of one in a markdown file is colored too.
pub fn install_here() {
    if !HERE {
        return;
    }
    let _ = std::thread::Builder::new().name("grammars".into()).spawn(|| {
        for grammar in grammars::here() {
            if let Err(e) = install(grammar) {
                eprintln!("files: {} could not be colored: {e}", grammar.key);
            }
        }
    });
}

/// A language's offer at the code's corner: its key, and how far its fetch
/// has come while it comes.
#[derive(Clone, Copy, PartialEq)]
pub struct Offer {
    pub key: &'static str,
    pub came: Option<f32>,
}

impl Pane {
    /// What the editor just made needs for its colors: nothing, its
    /// grammar compiled, or the offer to fetch it.
    pub fn grammar_check(&mut self, lang: &str, cx: &mut Context<Self>) {
        self.grammar_offer = None;
        let Some(grammar) = grammars::named(lang).filter(|_| HERE) else { return };
        // A language the editor colors another way already (a table's
        // columns) is not offered.
        if ready(grammar.key) || gpui_component::highlighter::LanguageRegistry::singleton().language(grammar.key).is_some() {
            return;
        }
        if grammars::has(grammar.key) {
            self.grammar_install(grammar, cx);
        } else {
            self.grammar_offer = Some(Offer { key: grammar.key, came: None });
        }
        cx.notify();
    }

    fn grammar_install(&mut self, grammar: &'static Grammar, cx: &mut Context<Self>) {
        if holds(&COMING, grammar.key) {
            return;
        }
        put(&COMING, grammar.key, true);
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn(async move { install(grammar) }).await;
            put(&COMING, grammar.key, false);
            let _ = this.update(cx, |_, cx| match got {
                // Every file of it is colored, this one among them.
                Ok(()) => cx.defer(|cx| each(cx, |p, cx| p.grammar_ready(grammar.key, cx))),
                Err(e) => cx.emit(PaneEvent::Bad(tf("{lang} code could not be colored: {e}", &[("lang", &grammar.name), ("e", &e)]))),
            });
        })
        .detach();
    }

    /// The pill's press: the pack fetched, its line along the pill's foot
    /// as it comes, and compiled once it is here.
    fn grammar_fetch(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.grammar_offer.filter(|o| o.came.is_none()) else { return };
        let Some(grammar) = grammars::named(offer.key) else { return };
        self.grammar_offer = Some(Offer { came: Some(0.), ..offer });
        cx.notify();
        let came = Arc::new(AtomicU64::new(0));
        let fetch = {
            let came = came.clone();
            cx.background_spawn(async move { grammars::fetch(grammar, &|n, _| came.store(n, Ordering::Relaxed)) })
        };
        let ticking = Arc::new(AtomicBool::new(true));
        let ticks = ticking.clone();
        cx.spawn(async move |this, cx| {
            while ticks.load(Ordering::Relaxed) {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let ok = this.update(cx, |this, cx| {
                    if let Some(o) = this.grammar_offer.as_mut().filter(|o| o.key == grammar.key && o.came.is_some()) {
                        o.came = Some(came.load(Ordering::Relaxed) as f32 / grammar.bytes.max(1) as f32);
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let got = fetch.await;
            ticking.store(false, Ordering::Relaxed);
            let _ = this.update(cx, |this, cx| match got {
                Ok(()) => this.grammar_install(grammar, cx),
                Err(e) => {
                    this.grammar_offer = Some(Offer { key: grammar.key, came: None });
                    cx.emit(PaneEvent::Bad(tf("{lang} code could not be colored: {e}", &[("lang", &grammar.name), ("e", &e)])));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A language has come: its offer goes, and an editor of it is colored.
    pub fn grammar_ready(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if self.grammar_offer.is_some_and(|o| o.key == key) {
            self.grammar_offer = None;
        }
        if let Some(ed) = self.editor.as_ref().filter(|ed| crate::pane::editor_language(ed.lang) == key) {
            ed.state.update(cx, |s, cx| s.set_highlighter(key, cx));
        }
        cx.notify();
    }

    /// The pill at the code's corner, over the code: it takes no room, so
    /// nothing moves as it comes or goes.
    pub fn grammar_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = self.grammar_offer?;
        let grammar = grammars::named(offer.key)?;
        let theme = cx.theme().clone();
        let ground = crate::look::sheet_ground(&theme);
        let line = theme.primary;
        let pill = choice_pill("grammar-offer", "icons/palette.svg", tf("Color {lang} Code", &[("lang", &grammar.name)]), Press::Quiet, false, &theme)
            .relative()
            .overflow_hidden()
            // The window's face, over the editor's.
            .font_family(theme.font_family.clone())
            .bg(ground)
            // A press on it is its own, not the code's under it.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .shadow_sm()
            .when_some(offer.came, |d, came| d.cursor_default().child(div().absolute().left_0().bottom_0().h(px(2.)).w(relative(came.clamp(0.02, 1.))).bg(line)))
            .when(offer.came.is_none(), |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    crate::widgets::swallow_click(window, cx);
                    this.grammar_fetch(cx);
                }))
            });
        Some(div().absolute().right(px(crate::pane::EDITOR_RULER + 12.)).bottom(px(12.)).child(pill).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    /// Every pack of the list loads and its queries compile against its
    /// grammar. Run by hand on the packs as the standards made them:
    /// `FILE_VIEW_GRAMMAR_PACKS=<standards>/dist/grammars cargo test -p file-view every_fetched_grammar -- --ignored`.
    #[test]
    #[ignore]
    fn every_fetched_grammar_installs() {
        let packs = std::path::PathBuf::from(std::env::var("FILE_VIEW_GRAMMAR_PACKS").expect("FILE_VIEW_GRAMMAR_PACKS names the packs' folder"));
        let home = std::env::temp_dir().join(format!("file-view-grammars-{}", std::process::id()));
        // SAFETY: the one test that sets it, before anything reads it.
        static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        let _ = HOME.set(home.clone());
        file_core::install(file_core::Product { name: "Files", version: "0", root: || HOME.get().cloned().unwrap_or_default() });
        let mut failed = Vec::new();
        for g in file_core::grammars::GRAMMARS {
            let dest = file_core::grammars::dir().join(g.key);
            std::fs::create_dir_all(&dest).unwrap();
            let zip = std::fs::File::open(packs.join(format!("{}.zip", g.key))).unwrap();
            zip::ZipArchive::new(zip).unwrap().extract(&dest).unwrap();
            if let Err(e) = super::install(g) {
                failed.push(format!("{}: {e}", g.key));
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert!(failed.is_empty(), "{} of {} did not install:\n{}", failed.len(), file_core::grammars::GRAMMARS.len(), failed.join("\n"));
    }
}
