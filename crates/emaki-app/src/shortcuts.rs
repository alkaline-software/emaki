//! The window's commands whose keys a person may change, in Settings,
//! Shortcuts, beside the files' own (`file_view::shortcuts`, which has how
//! they are kept, drawn and bound). The keys chosen are `config.json`'s
//! `app.shortcuts`. The keys everyone knows (copy, paste, select all, find,
//! undo, save, close, quit), the terminal's, and the editor's other Sublime
//! keys are not here and do not change (`TAKEN`).

use gpui::{App, Keystroke};

use crate::i18n::phrase;
use crate::workbench::*;
use file_view::reader;

pub(crate) use file_view::shortcuts::{caps, changed, command, groups, held, keyed, keys_of, recorded, same, set_chosen, signs, Command, Group};

/// The page of Settings, Shortcuts, a command is on: the editor's, else the
/// window's own, or a file's and a PDF's, which the four groups together did
/// not leave unscrolled.
pub(crate) fn page_of(c: &Command) -> &'static str {
    let of_window = |g: &Group| g.1.iter().any(|w| w.id == c.id);
    match () {
        _ if c.editor => "editor",
        _ if WINDOW[..OF_WINDOW].iter().any(of_window) => "window",
        _ => "file",
    }
}

/// The groups on a page of Settings, Shortcuts.
pub(crate) fn on_page(page: &str) -> &'static [Group] {
    match page {
        "editor" => groups(true),
        "file" => &groups(false)[OF_WINDOW..],
        _ => &groups(false)[..OF_WINDOW],
    }
}

/// How many of the window's groups are its own: the rest are a file's.
const OF_WINDOW: usize = 2;

/// The window's commands, in four groups.
static WINDOW: [Group; 4] = [
    (
        phrase("Sessions"),
        &[
            Command { id: "home", name: phrase("Home"), keys: "secondary-shift-h", aliases: &[], editor: false, action: || Box::new(GoHome) },
            Command { id: "search", name: phrase("Search"), keys: "secondary-k", aliases: &[], editor: false, action: || Box::new(ToggleSearch) },
            Command { id: "open-project", name: phrase("Open a Project"), keys: "secondary-o", aliases: &["secondary-n"], editor: false, action: || Box::new(OpenProject) },
            Command { id: "new-session-here", name: phrase("New Session Here"), keys: "secondary-t", aliases: &[], editor: false, action: || Box::new(NewSessionHere) },
            Command { id: "new-branch", name: phrase("New Branch…"), keys: "secondary-shift-n", aliases: &[], editor: false, action: || Box::new(NewBranch) },
            Command { id: "all-sessions", name: phrase("All Sessions"), keys: "secondary-l", aliases: &[], editor: false, action: || Box::new(GoSessions) },
            Command { id: "agents", name: phrase("Agents"), keys: "secondary-e", aliases: &[], editor: false, action: || Box::new(GoAgents) },
            Command { id: "usage", name: phrase("Usage"), keys: "secondary-shift-u", aliases: &[], editor: false, action: || Box::new(GoUsage) },
            Command { id: "reopen-tab", name: phrase("Reopen Tab"), keys: "secondary-shift-t", aliases: &[], editor: false, action: || Box::new(ReopenTab) },
            Command { id: "refresh", name: phrase("Refresh"), keys: "secondary-r", aliases: &[], editor: false, action: || Box::new(Refresh) },
        ],
    ),
    (
        phrase("Panels"),
        &[
            Command { id: "sidebar", name: phrase("Sidebar"), keys: "secondary-shift-b", aliases: &["secondary-b"], editor: false, action: || Box::new(ToggleSidebar) },
            Command { id: "files", name: phrase("Files"), keys: "secondary-shift-f", aliases: &[], editor: false, action: || Box::new(ToggleFiles) },
            Command { id: "terminal", name: phrase("Shell Terminal"), keys: "secondary-shift-s", aliases: &[], editor: false, action: || Box::new(ToggleShell) },
            Command { id: "outline", name: phrase("Outline"), keys: "secondary-shift-o", aliases: &[], editor: false, action: || Box::new(ToggleOutline) },
            Command { id: "layout", name: phrase("Layout Switch"), keys: "secondary-shift-l", aliases: &[], editor: false, action: || Box::new(ToggleAgent) },
            Command { id: "changes", name: phrase("Git Changes"), keys: "secondary-shift-g", aliases: &[], editor: false, action: || Box::new(ToggleChanges) },
            Command { id: "raw", name: phrase("Editor Switch"), keys: "secondary-alt-s", aliases: &[], editor: false, action: || Box::new(file_view::ToggleRaw) },
        ],
    ),
    (
        phrase("File"),
        &[
            // ⇧⌘S is the shell's here; these are the keys Apple's own apps have.
            Command { id: "save-as", name: phrase("Save As…"), keys: "secondary-alt-shift-s", aliases: &[], editor: false, action: || Box::new(SaveFileAs) },
            file_view::shortcuts::EXPORT,
            file_view::shortcuts::PRINT,
            Command { id: "contents", name: phrase("Navigation"), keys: "secondary-alt-n", aliases: &[], editor: false, action: || Box::new(file_view::ToggleContents) },
            Command { id: "wrap", name: phrase("Wrap Lines"), keys: "alt-z", aliases: &[], editor: false, action: || Box::new(file_view::ToggleWrap) },
            Command { id: "zoom-in", name: phrase("Zoom In"), keys: "secondary-=", aliases: &["secondary-+"], editor: false, action: || Box::new(file_view::ZoomIn) },
            Command { id: "zoom-out", name: phrase("Zoom Out"), keys: "secondary--", aliases: &[], editor: false, action: || Box::new(file_view::ZoomOut) },
            Command { id: "zoom-reset", name: phrase("Reset Zoom"), keys: "secondary-0", aliases: &[], editor: false, action: || Box::new(file_view::ZoomReset) },
        ],
    ),
    // Heard where a PDF has the keyboard.
    (
        phrase("PDF"),
        &[
            Command { id: "pdf-next", name: phrase("Next Page"), keys: "alt-down", aliases: &[], editor: false, action: || Box::new(reader::NextPage) },
            Command { id: "pdf-previous", name: phrase("Previous Page"), keys: "alt-up", aliases: &[], editor: false, action: || Box::new(reader::PreviousPage) },
            Command { id: "pdf-back", name: phrase("Back"), keys: "secondary-[", aliases: &[], editor: false, action: || Box::new(reader::GoBack) },
            Command { id: "pdf-forward", name: phrase("Forward"), keys: "secondary-]", aliases: &[], editor: false, action: || Box::new(reader::GoForward) },
            Command { id: "pdf-go", name: phrase("Go to Page"), keys: "secondary-alt-g", aliases: &[], editor: false, action: || Box::new(reader::GoToPage) },
            Command { id: "pdf-fit", name: phrase("Whole Page"), keys: "secondary-alt-0", aliases: &[], editor: false, action: || Box::new(reader::FitPage) },
            // ⌘L and ⌘R alone are the window's here.
            Command { id: "pdf-left", name: phrase("Rotate Left"), keys: "secondary-alt-l", aliases: &[], editor: false, action: || Box::new(reader::TurnLeft) },
            Command { id: "pdf-right", name: phrase("Rotate Right"), keys: "secondary-alt-r", aliases: &[], editor: false, action: || Box::new(reader::TurnRight) },
            Command { id: "pdf-two", name: phrase("Two Pages"), keys: "secondary-alt-2", aliases: &[], editor: false, action: || Box::new(reader::TwoPages) },
            Command { id: "pdf-bookmark", name: phrase("Bookmark This Page"), keys: "secondary-d", aliases: &[], editor: false, action: || Box::new(reader::MarkPage) },
            Command { id: "pdf-dark", name: phrase("Dark Pages"), keys: "secondary-alt-i", aliases: &[], editor: false, action: || Box::new(reader::DarkPages) },
            // ⇧⌘H is the window's Home here.
            Command { id: "pdf-mark", name: phrase("Mark Up"), keys: "secondary-shift-a", aliases: &[], editor: false, action: || Box::new(reader::MarkUp) },
            Command { id: "pdf-highlight", name: phrase("Highlight"), keys: "secondary-shift-y", aliases: &[], editor: false, action: || Box::new(reader::HighlightWords) },
            Command { id: "pdf-underline", name: phrase("Underline"), keys: "secondary-alt-u", aliases: &[], editor: false, action: || Box::new(reader::UnderlineWords) },
            Command { id: "pdf-strike", name: phrase("Strikethrough"), keys: "secondary-alt-x", aliases: &[], editor: false, action: || Box::new(reader::StrikeWords) },
        ],
    ),
];

/// Keys no command may take, and what they are: the ones everyone knows,
/// and the window's own that are not offered for a change. ⌘↩ is the
/// composer's Send, and the editor's own in its text.
const TAKEN: &[(&str, &str)] = &[
    ("secondary-c", phrase("Copy")),
    ("secondary-v", phrase("Paste")),
    ("secondary-shift-v", phrase("Paste as Plain Text")),
    ("secondary-x", phrase("Cut")),
    ("secondary-a", phrase("Select All")),
    ("secondary-z", phrase("Undo")),
    ("secondary-shift-z", phrase("Redo")),
    ("secondary-f", phrase("Find in Conversation")),
    ("secondary-g", phrase("Find Next")),
    ("secondary-s", phrase("Save File")),
    ("secondary-w", phrase("Close Tab")),
    ("secondary-q", phrase("Quit Emaki")),
    ("secondary-,", phrase("Settings…")),
    ("secondary-enter", phrase("Send")),
    ("secondary-h", phrase("Hide Emaki")),
    ("secondary-alt-h", phrase("Hide Others")),
    ("secondary-m", phrase("Minimize")),
    ("ctrl-secondary-f", phrase("Toggle Full Screen")),
    ("secondary-1", phrase("Tabs")),
    ("secondary-2", phrase("Tabs")),
    ("secondary-3", phrase("Tabs")),
    ("secondary-4", phrase("Tabs")),
    ("secondary-5", phrase("Tabs")),
    ("secondary-6", phrase("Tabs")),
    ("secondary-7", phrase("Tabs")),
    ("secondary-8", phrase("Tabs")),
    ("secondary-9", phrase("Tabs")),
];

/// Said to the files' crate before a key is bound.
pub(crate) fn install() {
    file_view::shortcuts::install(file_view::shortcuts::Window { groups: &WINDOW, taken: TAKEN, context: KEY_CONTEXT });
}

/// The bindings of the commands, the window's and the editor's, with the
/// keys now chosen.
pub(crate) fn bindings(cx: &gpui::App) -> Vec<gpui::KeyBinding> {
    file_view::shortcuts::bindings(cx)
}

/// What has these keys already, as its name (`file_view::shortcuts`), and for
/// a command of the window's the terminal too, which reads some by itself.
pub(crate) fn conflict(keys: &str, but: &str, cx: &App) -> Option<&'static str> {
    file_view::shortcuts::conflict(keys, but, cx).or_else(|| {
        let c = command(but).filter(|c| !c.editor && !same(keys, c.keys))?;
        let mut strokes = keys.split_whitespace();
        let one = strokes.next().filter(|_| strokes.next().is_none()).and_then(|k| Keystroke::parse(k).ok())?;
        (!c.id.starts_with("pdf-") && terminal_reads(&one)).then_some(phrase("Terminal"))
    })
}

/// Keys the terminal reads for itself, not through a binding
/// (`term_panel_key`): a window's command on one would take it from the
/// terminal. On a Mac, ⌃ and a key (the shell's ^C, ^R), ⌘ with an arrow,
/// Backspace, Delete, Return or a page key, ⌘⇧[ and ⌘⇧], and a function
/// key without ⌘; off one, Alt and a key, Ctrl or Shift with those keys,
/// and a function key without Ctrl.
fn terminal_reads(k: &Keystroke) -> bool {
    let m = &k.modifiers;
    let moves = matches!(k.key.as_str(), "left" | "right" | "up" | "down" | "backspace" | "delete" | "enter" | "home" | "end" | "pageup" | "pagedown" | "tab" | "insert");
    let function_key = k.key.len() > 1 && k.key.starts_with('f') && k.key[1..].chars().all(|c| c.is_ascii_digit());
    let tabs = m.shift && matches!(k.key.as_str(), "[" | "]" | "{" | "}");
    if cfg!(target_os = "macos") {
        m.control && !m.platform || m.platform && (moves || tabs) || function_key && !m.platform
    } else {
        m.alt && !m.control || (m.control || m.shift) && moves || function_key && !m.control
    }
}

/// The key bindings made again with the keys now chosen, and the menus for
/// the keys they show.
pub(crate) fn rebind(cx: &mut App) {
    file_view::shortcuts::rebind(cx);
    crate::set_menus(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use file_view::shortcuts::{clash, commands};

    /// In its own list no command has another's keys, or begins with them. A
    /// PDF's are heard where one has the keyboard, and are none of the
    /// window's all the same.
    #[test]
    fn every_command_has_keys_of_its_own() {
        install();
        for c in commands() {
            assert!(!caps(c.keys).is_empty(), "{}", c.id);
            let other = commands().filter(|o| o.id != c.id && o.editor == c.editor).find(|o| clash(c.keys, o.keys) || clash(o.keys, c.keys));
            assert!(other.is_none(), "{} begins with keys {} has", c.id, other.map(|o| o.id).unwrap_or(""));
        }
    }

    #[test]
    fn the_terminals_keys_are_the_terminals() {
        let reads = |k: &str| terminal_reads(&Keystroke::parse(k).unwrap());
        if cfg!(target_os = "macos") {
            assert!(reads("ctrl-r") && reads("cmd-left") && reads("f5"));
            assert!(!reads("cmd-shift-y"));
        } else {
            assert!(reads("alt-b") && reads("ctrl-left"));
        }
    }
}
