//! The commands whose keys a person may change: those of a file as it shows
//! and of the file editor, which Sublime Text gave it, and the product's
//! window's own (`install`). Each has its name, the keys it has to begin
//! with and the action they run; the keys chosen in place of those are the
//! product's to keep (`set_chosen`); and the key bindings are made from them
//! here. The
//! keys everyone knows (copy, paste, select all, find, undo, save,
//! close, quit) and the editor's other Sublime keys
//! (`sublime::bindings`) are not here and do not change (`Window::taken`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::RwLock;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, Keystroke, Modifiers};

use crate::i18n::phrase;
use crate::reader;
use crate::sublime;

/// A command whose keys may change.
pub struct Command {
    /// What `config.json` names it by.
    pub id: &'static str,
    pub name: &'static str,
    /// Its keys to begin with, as gpui writes them; a chord's strokes
    /// apart by a space (`cmd-k cmd-u`).
    pub keys: &'static str,
    /// Other keys it answers to while its own are the ones it began with,
    /// named nowhere.
    pub aliases: &'static [&'static str],
    /// The file editor's, bound where its text has the keyboard; the
    /// window's otherwise.
    pub editor: bool,
    pub action: fn() -> Box<dyn Action>,
}

/// The keys on a Mac, or off one.
const fn os(mac: &'static str, pc: &'static str) -> &'static str {
    if cfg!(any(target_os = "macos", target_os = "ios")) { mac } else { pc }
}

/// A group of commands as Settings shows it: its name and its commands.
pub type Group = (&'static str, &'static [Command]);

/// The file showing made into another, and printed, for a product's list of
/// what is done with files.
pub const EXPORT: Command = Command { id: "export", name: phrase("Export…"), keys: "secondary-shift-e", aliases: &[], editor: false, action: || Box::new(crate::viewer::Export) };
pub const PRINT: Command = Command { id: "print", name: phrase("Print…"), keys: "secondary-p", aliases: &[], editor: false, action: || Box::new(crate::viewer::Print) };

/// What is done to a file as it shows, whichever it is, for a product's list
/// of its window's commands.
pub const VIEW: Group = (
    phrase("View"),
    &[
        Command { id: "raw", name: phrase("Rendered or Raw"), keys: "secondary-alt-s", aliases: &[], editor: false, action: || Box::new(crate::viewer::ToggleRaw) },
        Command { id: "contents", name: phrase("Navigation"), keys: "secondary-shift-o", aliases: &[], editor: false, action: || Box::new(crate::viewer::ToggleContents) },
        Command { id: "wrap", name: phrase("Wrap Lines"), keys: "alt-z", aliases: &[], editor: false, action: || Box::new(crate::viewer::ToggleWrap) },
        Command { id: "zoom-in", name: phrase("Zoom In"), keys: "secondary-=", aliases: &["secondary-+"], editor: false, action: || Box::new(crate::viewer::ZoomIn) },
        Command { id: "zoom-out", name: phrase("Zoom Out"), keys: "secondary--", aliases: &[], editor: false, action: || Box::new(crate::viewer::ZoomOut) },
        Command { id: "zoom-reset", name: phrase("Reset Zoom"), keys: "secondary-0", aliases: &[], editor: false, action: || Box::new(crate::viewer::ZoomReset) },
    ],
);

/// A PDF's, heard where one has the keyboard, for the same list.
pub const PAGES: Group = (
    phrase("PDF"),
    &[
        Command { id: "pdf-next", name: phrase("Next Page"), keys: "alt-down", aliases: &[], editor: false, action: || Box::new(reader::NextPage) },
        Command { id: "pdf-previous", name: phrase("Previous Page"), keys: "alt-up", aliases: &[], editor: false, action: || Box::new(reader::PreviousPage) },
        Command { id: "pdf-back", name: phrase("Back"), keys: "secondary-[", aliases: &[], editor: false, action: || Box::new(reader::GoBack) },
        Command { id: "pdf-forward", name: phrase("Forward"), keys: "secondary-]", aliases: &[], editor: false, action: || Box::new(reader::GoForward) },
        Command { id: "pdf-go", name: phrase("Go to Page"), keys: "secondary-alt-g", aliases: &[], editor: false, action: || Box::new(reader::GoToPage) },
        Command { id: "pdf-fit", name: phrase("Whole Page"), keys: "secondary-alt-0", aliases: &[], editor: false, action: || Box::new(reader::FitPage) },
        Command { id: "pdf-left", name: phrase("Rotate Left"), keys: "secondary-l", aliases: &[], editor: false, action: || Box::new(reader::TurnLeft) },
        Command { id: "pdf-right", name: phrase("Rotate Right"), keys: "secondary-r", aliases: &[], editor: false, action: || Box::new(reader::TurnRight) },
        Command { id: "pdf-two", name: phrase("Two Pages"), keys: "secondary-alt-2", aliases: &[], editor: false, action: || Box::new(reader::TwoPages) },
        Command { id: "pdf-contact", name: phrase("Contact Sheet"), keys: "secondary-alt-6", aliases: &[], editor: false, action: || Box::new(reader::ContactSheet) },
        Command { id: "pdf-bookmark", name: phrase("Bookmark This Page"), keys: "secondary-d", aliases: &[], editor: false, action: || Box::new(reader::MarkPage) },
        Command { id: "pdf-mark", name: phrase("Mark Up"), keys: "secondary-shift-a", aliases: &[], editor: false, action: || Box::new(reader::MarkUp) },
        Command { id: "pdf-highlight", name: phrase("Highlight"), keys: "secondary-shift-h", aliases: &[], editor: false, action: || Box::new(reader::HighlightWords) },
        Command { id: "pdf-underline", name: phrase("Underline"), keys: "secondary-shift-u", aliases: &[], editor: false, action: || Box::new(reader::UnderlineWords) },
        Command { id: "pdf-strike", name: phrase("Strikethrough"), keys: "secondary-shift-x", aliases: &[], editor: false, action: || Box::new(reader::StrikeWords) },
        Command { id: "pdf-dark", name: phrase("Dark Pages"), keys: "secondary-alt-i", aliases: &[], editor: false, action: || Box::new(reader::DarkPages) },
    ],
);

/// The file editor's, Sublime Text's keys on a Mac and off one: those of
/// its commands that are used most, in two groups. Its others keep
/// Sublime's keys (`sublime::bindings`).
pub static EDITOR: [Group; 2] = [
    (
        phrase("Lines"),
        &[
            Command { id: "delete-line", name: phrase("Delete Line"), keys: "ctrl-shift-k", aliases: &[], editor: true, action: || Box::new(sublime::DeleteLine) },
            Command { id: "duplicate-line", name: phrase("Duplicate Line"), keys: os("cmd-shift-d", "ctrl-shift-d"), aliases: &[], editor: true, action: || Box::new(sublime::DuplicateLine) },
            Command { id: "line-up", name: phrase("Move Line Up"), keys: os("ctrl-cmd-up", "ctrl-shift-up"), aliases: &[], editor: true, action: || Box::new(sublime::SwapLineUp) },
            Command { id: "line-down", name: phrase("Move Line Down"), keys: os("ctrl-cmd-down", "ctrl-shift-down"), aliases: &[], editor: true, action: || Box::new(sublime::SwapLineDown) },
            Command { id: "line-after", name: phrase("Insert Line After"), keys: os("cmd-enter", "ctrl-enter"), aliases: &[], editor: true, action: || Box::new(sublime::InsertLineAfter) },
            Command { id: "line-before", name: phrase("Insert Line Before"), keys: os("cmd-shift-enter", "ctrl-shift-enter"), aliases: &[], editor: true, action: || Box::new(sublime::InsertLineBefore) },
            Command { id: "join-lines", name: phrase("Join Lines"), keys: os("cmd-shift-j", "ctrl-shift-j"), aliases: &[], editor: true, action: || Box::new(sublime::JoinLines) },
            Command { id: "sort-lines", name: phrase("Sort Lines"), keys: os("f5", "f9"), aliases: &[], editor: true, action: || Box::new(sublime::SortLines) },
            Command { id: "expand-to-line", name: phrase("Expand to Line"), keys: os("cmd-l", "ctrl-l"), aliases: &[], editor: true, action: || Box::new(sublime::ExpandToLine) },
        ],
    ),
    (
        phrase("Text"),
        &[
            Command { id: "comment", name: phrase("Toggle Comment"), keys: os("cmd-/", "ctrl-/"), aliases: &[], editor: true, action: || Box::new(sublime::ToggleComment) },
            Command { id: "block-comment", name: phrase("Block Comment"), keys: os("cmd-alt-/", "ctrl-shift-/"), aliases: &[], editor: true, action: || Box::new(sublime::ToggleBlockComment) },
            Command { id: "upper-case", name: phrase("Upper Case"), keys: os("cmd-k cmd-u", "ctrl-k ctrl-u"), aliases: &[], editor: true, action: || Box::new(sublime::UpperCase) },
            Command { id: "lower-case", name: phrase("Lower Case"), keys: os("cmd-k cmd-l", "ctrl-k ctrl-l"), aliases: &[], editor: true, action: || Box::new(sublime::LowerCase) },
            Command { id: "next-match", name: phrase("Select Next Match"), keys: os("cmd-d", "ctrl-d"), aliases: &[], editor: true, action: || Box::new(sublime::FindUnderExpand) },
            Command { id: "all-matches", name: phrase("Select All Matches"), keys: os("cmd-shift-l", "ctrl-shift-l"), aliases: &[], editor: true, action: || Box::new(sublime::AllMatches) },
            Command { id: "caret-above", name: phrase("Add Caret Above"), keys: os("cmd-alt-up", "ctrl-alt-up"), aliases: &[], editor: true, action: || Box::new(sublime::CaretAbove) },
            Command { id: "caret-below", name: phrase("Add Caret Below"), keys: os("cmd-alt-down", "ctrl-alt-down"), aliases: &[], editor: true, action: || Box::new(sublime::CaretBelow) },
            Command { id: "find-selection", name: phrase("Use Selection for Find"), keys: os("cmd-e", "ctrl-e"), aliases: &[], editor: true, action: || Box::new(sublime::UseSelectionForFind) },
            Command { id: "go-to-line", name: phrase("Go to Line"), keys: "ctrl-g", aliases: &[], editor: true, action: || Box::new(sublime::GoToLine) },
            Command { id: "jump-to-bracket", name: phrase("Jump to Bracket"), keys: "ctrl-m", aliases: &[], editor: true, action: || Box::new(sublime::JumpToBracket) },
            Command { id: "fold", name: phrase("Fold"), keys: os("cmd-alt-[", "ctrl-shift-["), aliases: &[], editor: true, action: || Box::new(sublime::Fold) },
            Command { id: "unfold", name: phrase("Unfold"), keys: os("cmd-alt-]", "ctrl-shift-]"), aliases: &[], editor: true, action: || Box::new(sublime::Unfold) },
        ],
    ),
];

/// A product's own of the commands: its window's groups, `VIEW` and `PAGES`
/// among them where it shows files; the keys no command may take, each with
/// what it is; and the key context its window stands in.
pub struct Window {
    pub groups: &'static [Group],
    pub taken: &'static [(&'static str, &'static str)],
    pub context: &'static str,
}

static WINDOW: std::sync::OnceLock<Window> = std::sync::OnceLock::new();

/// The product's window, said once before a key is bound.
pub fn install(window: Window) {
    let _ = WINDOW.set(window);
}

fn window() -> &'static Window {
    static PLAIN: Window = Window { groups: &[(phrase("File"), &[EXPORT, PRINT]), VIEW, PAGES], taken: &[], context: "Window" };
    WINDOW.get().unwrap_or(&PLAIN)
}

/// The groups of the window's commands, or of the editor's.
pub fn groups(editor: bool) -> &'static [Group] {
    if editor { &EDITOR } else { window().groups }
}

/// The keys chosen, as `config.json` has them, for the places that draw
/// a command's keys and have no workbench at hand (a hover's label).
static CHOSEN: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub fn commands() -> impl Iterator<Item = &'static Command> {
    window().groups.iter().chain(EDITOR.iter()).flat_map(|(_, list)| list.iter())
}

pub fn command(id: &str) -> Option<&'static Command> {
    commands().find(|c| c.id == id)
}

/// The keys chosen are these from now on (read at launch, and at each
/// change in Settings).
pub fn set_chosen(chosen: &BTreeMap<String, String>) {
    *CHOSEN.write().unwrap() = chosen.clone();
}

/// A command's keys now, as gpui writes them: those chosen, or its own.
pub fn keys_of(id: &str) -> String {
    let Some(c) = command(id) else { return String::new() };
    CHOSEN.read().unwrap().get(id).filter(|k| strokes(k).is_some()).cloned().unwrap_or_else(|| c.keys.to_string())
}

/// Whether a command has keys of its own choosing.
pub fn changed(id: &str) -> bool {
    command(id).is_some_and(|c| !same(&keys_of(id), c.keys))
}

/// The system this is built for, whose ⌘ or Ctrl a `secondary-` is.
pub(crate) const OS: gpui::OperatingSystem = if cfg!(any(target_os = "macos", target_os = "ios")) { gpui::OperatingSystem::Mac } else if cfg!(windows) { gpui::OperatingSystem::Windows } else { gpui::OperatingSystem::Linux };

/// The keystrokes of keys as gpui writes them, a chord's one by one;
/// none where one does not read.
fn strokes(keys: &str) -> Option<Vec<Keystroke>> {
    let all: Vec<Keystroke> = keys.split_whitespace().map(|k| Keystroke::parse_with_os(k, OS)).collect::<Result<_, _>>().ok()?;
    (!all.is_empty()).then_some(all)
}

/// Two keystrokes are one: the same key and the same modifiers.
fn one(a: &Keystroke, b: &Keystroke) -> bool {
    a.key == b.key && a.modifiers == b.modifiers
}

/// Two keys as gpui writes them are the same: the same strokes, however
/// written (`secondary` or `cmd`).
pub fn same(a: &str, b: &str) -> bool {
    match (strokes(a), strokes(b)) {
        (Some(a), Some(b)) => a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| one(a, b)),
        _ => false,
    }
}

/// Whether one keystroke pressed would be `keys`, or begin them, as ⌘K
/// begins ⌘K ⌘U.
pub fn clash(pressed: &str, keys: &str) -> bool {
    match (strokes(pressed), strokes(keys)) {
        (Some(p), Some(k)) => p.len() == 1 && one(&p[0], &k[0]),
        _ => false,
    }
}

/// What has these keys already, as its name: another command, in either
/// list, since a window's key the editor's text also has is dead there
/// and the other way round; one of the window's keys that do not change;
/// or, in the editor, a key Sublime Text has there. A command may always
/// go back to its own keys. None when they are free.
pub fn taken_by(keys: &str, but: &str) -> Option<&'static str> {
    let me = command(but)?;
    if same(keys, me.keys) {
        return None;
    }
    let editor = me.editor;
    let theirs = commands().filter(|c| c.id != but).find(|c| clash(keys, &keys_of(c.id)) || !changed(c.id) && c.aliases.iter().any(|a| clash(keys, a)));
    theirs
        .map(|c| c.name)
        .or_else(|| window().taken.iter().find(|(k, _)| same(k, keys)).map(|(_, n)| *n))
        .or_else(|| {
            let k = strokes(keys)?;
            // One key is taken by a chord it begins; a chord by itself.
            let hit = |b: &KeyBinding| match b.match_keystrokes(&k) {
                Some(pending) => k.len() == 1 || !pending,
                None => false,
            };
            (editor && sublime::bindings().iter().any(hit)).then_some(phrase("Sublime Text"))
        })
}

/// `taken_by`, and any other binding in the keymap the keys are, or
/// begin: the text fields', a list's or a menu's. A
/// command's key that one of those has is dead where it is heard first.
pub fn conflict(keys: &str, but: &str, cx: &App) -> Option<&'static str> {
    if command(but).is_some_and(|c| same(keys, c.keys)) {
        return None;
    }
    taken_by(keys, but).or_else(|| {
        let k = strokes(keys).filter(|k| k.len() == 1)?;
        let ours = |b: &KeyBinding| commands().any(|c| b.action().partial_eq(&*(c.action)()));
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let b = keymap.bindings().find(|b| !ours(b) && b.match_keystrokes(&k).is_some())?;
        let context = b.predicate().map(|p| p.to_string()).unwrap_or_default();
        Some(if context.contains("FileEditor") {
            phrase("Sublime Text")
        } else if context.contains("Input") {
            phrase("Text fields")
        } else {
            crate::app()
        })
    })
}

/// Where a command's keys are heard: the window, a PDF's pages, or the
/// editor's text.
fn context_of(c: &Command) -> Option<Rc<KeyBindingContextPredicate>> {
    KeyBindingContextPredicate::parse(if c.editor { sublime::CONTEXT } else if c.id.starts_with("pdf-") { reader::READER_CONTEXT } else { window().context }).ok().map(Rc::new)
}

/// The editor's commands the rendered editor has too, by their ids.
const RENDERED: &[&str] = &["delete-line", "duplicate-line", "line-up", "line-down", "join-lines", "upper-case", "lower-case", "next-match", "all-matches", "caret-above", "caret-below", "find-selection"];

/// Whether keys are ⌘K or a chord it begins. In a text as it reads ⌘K is a
/// link's, or the window's (`Host::link_key`): a chord bound there held either
/// back for a second, to see whether more of it was coming.
fn begins_with_k(keys: &str) -> bool {
    clash("secondary-k", keys)
}

/// Everywhere a command's `keys` are heard.
fn contexts_of(c: &Command, keys: &str) -> Vec<Option<Rc<KeyBindingContextPredicate>>> {
    let at = |context: &str| KeyBindingContextPredicate::parse(context).ok().map(Rc::new);
    let rendered = (RENDERED.contains(&c.id) && !begins_with_k(keys)).then(|| at(crate::live::LIVE_CONTEXT));
    // In its own field, where the same key puts it away.
    let field = (c.id == "go-to-line").then(|| at(crate::pane::FIND_CONTEXT));
    std::iter::once(context_of(c)).chain(rendered).chain(field).collect()
}

/// The window's bindings of the commands, with the keys now chosen. They
/// stand first among the window's, so a binding of the same keys bound
/// after them (⌘⇧G's Find Previous over Changes and History) is asked
/// first and may pass the key on.
pub fn bindings(cx: &gpui::App) -> Vec<KeyBinding> {
    let bind = |keys: &str, c: &Command| -> Vec<KeyBinding> { contexts_of(c, keys).into_iter().filter_map(|at| KeyBinding::load(keys, (c.action)(), at, false, None, cx).ok()).collect() };
    let mut out = Vec::new();
    for c in commands() {
        let own = bind(&keys_of(c.id), c);
        out.extend(if own.is_empty() { bind(c.keys, c) } else { own });
        if !changed(c.id) {
            out.extend(c.aliases.iter().flat_map(|a| bind(a, c)));
        }
    }
    out
}

/// The window's key bindings made again with the keys now chosen: every
/// binding of a command's action where it is heard is taken out (the
/// toolkit binds some of the editor's actions in every field too), and the commands' own are
/// put where the first of them stood, so every other binding keeps its
/// place and its rank. A product makes its menus again after it, for the
/// keys they show.
pub fn rebind(cx: &mut App) {
    let ours = |b: &KeyBinding| commands().any(|c| b.action().partial_eq(&*(c.action)()) && contexts_of(c, "").iter().any(|at| b.predicate().as_deref() == at.as_deref()));
    let old: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    let mut new = Vec::with_capacity(old.len());
    let mut placed = false;
    for b in old {
        if !ours(&b) {
            new.push(b);
        } else if !placed {
            new.extend(bindings(cx));
            placed = true;
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(new);
}

/// Keys as the signs and the key a person reads, in the order the
/// window writes them everywhere: ⌘, then ⌃, ⌥ and ⇧, and the key. Off a
/// Mac ⌘ is Ctrl's sign, as `key_cap` draws it, and ⌥ is Alt's. A
/// chord's strokes are parted by an empty one.
pub fn caps(keys: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, k) in strokes(keys).unwrap_or_default().iter().enumerate() {
        if i > 0 {
            out.push(String::new());
        }
        out.extend(stroke_caps(k));
    }
    out
}

fn stroke_caps(k: &Keystroke) -> Vec<String> {
    let m = &k.modifiers;
    let mac = cfg!(any(target_os = "macos", target_os = "ios"));
    let mut out: Vec<String> = Vec::new();
    if mac && m.platform || !mac && m.control {
        out.push("⌘".into());
    }
    if !mac && m.platform {
        out.push("Win".into());
    }
    if mac && m.control {
        out.push("⌃".into());
    }
    if m.alt {
        out.push("⌥".into());
    }
    if m.shift {
        out.push("⇧".into());
    }
    out.push(key_name(&k.key));
    out
}

/// The modifiers held, as their signs in the window's order (`caps`).
pub fn held(m: &Modifiers) -> Vec<String> {
    if !m.modified() {
        return Vec::new();
    }
    // A key no modifier names, to drop again.
    let mut out = caps(&Keystroke { modifiers: Modifiers { function: false, ..*m }, key: "a".into(), key_char: None }.unparse(OS));
    out.pop();
    out
}

/// A key's name on its cap.
fn key_name(key: &str) -> String {
    match key {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "enter" => "↩".into(),
        "tab" => "⇥".into(),
        "space" => "Space".into(),
        "escape" => "Esc".into(),
        "backspace" => "⌫".into(),
        "delete" => "⌦".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        // F1 and the like.
        k => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

/// A command's keys as words that name keys (`key_text`): "⌘⇧S".
pub fn signs(id: &str) -> String {
    caps(&keys_of(id)).concat()
}

/// A control's words with the keys that do the same after them, for its
/// tooltip: "Navigation (⌘⇧O)". Words that name the keys the command began
/// with ("New session here (⌘T in its project)") name those it has now, where
/// they are in the words.
pub fn keyed(words: &str, id: &str) -> String {
    let began = command(id).map(|c| caps(c.keys).concat()).filter(|began| !began.is_empty() && words.contains(began.as_str()));
    match began {
        Some(began) => words.replacen(&began, &signs(id), 1),
        None => format!("{words} ({})", signs(id)),
    }
}

/// What a shortcut needs that a key pressed without it lacks: ⌘ or ⌃ on
/// a Mac, Ctrl or Alt off one (`key_text` draws ⌘ and ⌥ so there).
const NEEDS: &str = if cfg!(target_os = "macos") { phrase("Add ⌘ or ⌃") } else { phrase("Add ⌘ or ⌥") };

/// What a keystroke pressed in Settings, Shortcuts, makes of a command's
/// keys, as gpui writes them: one modifier or several (⌘ or ⌃ among them,
/// Ctrl or Alt off a Mac) with a letter, a digit or a mark, or with an
/// arrow, Return, Tab, Space, Backspace, Delete or a page key; or a
/// function key, alone or not. A key that would be one but lacks ⌘ or ⌃
/// is what it needs (`NEEDS`). None for a modifier alone, which only
/// shows while it is held.
pub fn recorded(k: &Keystroke) -> Option<Result<String, &'static str>> {
    let m = k.modifiers;
    let held = if cfg!(any(target_os = "macos", target_os = "ios")) { m.platform || m.control } else { m.control || m.alt };
    let function_key = k.key.len() > 1 && k.key.starts_with('f') && k.key[1..].chars().all(|c| c.is_ascii_digit());
    let named = matches!(k.key.as_str(), "up" | "down" | "left" | "right" | "enter" | "tab" | "space" | "backspace" | "delete" | "home" | "end" | "pageup" | "pagedown");
    if !(k.key.chars().count() == 1 || named || function_key) {
        return None;
    }
    if !(held || function_key) {
        return Some(Err(NEEDS));
    }
    let modifiers = Modifiers { function: false, ..m };
    Some(Ok(Keystroke { modifiers, key: k.key.clone(), key_char: None }.unparse(OS)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tooltip names a command's keys once, whether its words have them
    /// or not.
    #[test]
    fn a_tooltip_names_its_keys_once() {
        let keys = signs("raw");
        assert_eq!(keyed("Raw", "raw"), format!("Raw ({keys})"));
        assert_eq!(keyed(&format!("Raw ({keys})"), "raw"), format!("Raw ({keys})"));
        assert_eq!(keyed(&format!("Raw ({keys} in a file)"), "raw"), format!("Raw ({keys} in a file)"));
    }

    #[test]
    fn keys_read_as_their_signs() {
        assert_eq!(caps("secondary-shift-s").concat(), "⌘⇧S");
        assert!(same("secondary-shift-s", if cfg!(target_os = "macos") { "cmd-shift-s" } else { "ctrl-shift-s" }));
        assert!(!same("secondary-s", "secondary-shift-s"));
        assert_eq!(caps("cmd-k cmd-u").len(), 5);
        assert!(clash("cmd-k", "cmd-k cmd-u") && !clash("cmd-u", "cmd-k cmd-u"));
    }

    #[test]
    fn every_command_has_keys_of_its_own() {
        for c in commands() {
            assert!(strokes(c.keys).is_some(), "{}", c.id);
            // In its own list no other has them, or begins with them.
            let other = commands().filter(|o| o.id != c.id && o.editor == c.editor).find(|o| clash(c.keys, o.keys) || clash(o.keys, c.keys));
            assert!(other.is_none(), "{} begins with keys {} has", c.id, other.map(|o| o.id).unwrap_or(""));
        }
    }

    #[test]
    fn a_shortcut_is_modifiers_and_a_key() {
        let press = |s: &str| recorded(&Keystroke::parse_with_os(s, OS).unwrap());
        let cmd = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        // One modifier or several, with a letter or a mark.
        assert_eq!(press(&format!("{cmd}-k")), Some(Ok(format!("{cmd}-k"))));
        assert!(matches!(press(&format!("{cmd}-alt-shift-k")), Some(Ok(k)) if same(&k, &format!("{cmd}-alt-shift-k"))));
        assert!(matches!(press(&format!("{cmd}-shift-/")), Some(Ok(_))));
        assert!(matches!(press(&format!("{cmd}-;")), Some(Ok(_))));
        // Without ⌘ or ⌃ it says what it needs; a modifier alone waits.
        assert_eq!(press("shift-k"), Some(Err(NEEDS)));
        assert_eq!(press("k"), Some(Err(NEEDS)));
        assert_eq!(press("shift"), None);
        assert!(matches!(press("f6"), Some(Ok(_))));
    }

    /// ⌘K in a text as it reads is a link's or the window's, and is heard at once:
    /// no chord there begins with it, whoever chose the keys.
    #[test]
    fn no_chord_begins_with_k_in_rendered_text() {
        let live = at_live();
        let there = |id: &str, keys: &str| contexts_of(command(id).unwrap(), keys).contains(&live);
        assert!(!there("upper-case", "secondary-k secondary-u") && there("upper-case", "f6") && there("delete-line", "ctrl-shift-k"));
        let k = Keystroke::parse_with_os("secondary-k", OS).unwrap();
        let begun: Vec<_> = crate::host::key_bindings().into_iter().filter(|b| b.predicate() == live && b.match_keystrokes(std::slice::from_ref(&k)).is_some()).collect();
        assert_eq!(begun.len(), 1);
        assert!(begun[0].action().partial_eq(&crate::live::Link));
    }

    fn at_live() -> Option<Rc<KeyBindingContextPredicate>> {
        KeyBindingContextPredicate::parse(crate::live::LIVE_CONTEXT).ok().map(Rc::new)
    }
}
