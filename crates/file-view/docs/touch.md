# A finger

What the panes have on an iPhone and an iPad that they have nowhere else: `touch.rs` with `touch/`, and the rendered editor's part, `live/editor/touch.rs`. `touch::ON` is false on every other system, and what asks it is left out as the crate is built, so a computer pays nothing for it and behaves as it did.

## Rules

- **What a finger does in words is what the system's own text views do**, with the system's own pieces: its edit menu (`UIEditMenuInteraction`), its loupe (`UITextLoupeSession`), its keyboard, its spelling checker (`UITextChecker`). gpui reads the finger and the editor places the selection.
- **The keyboard comes only for a press in the words.** gpui's backend brings it out for a handler that says it takes text (`accepts_text_input`, `wants_keys`), so a text that takes no change brings none, and neither does a link that is followed, a box that is ticked, or a picture, a frame or a card that is taken (`keep_quiet`). A press in the words asks for it again, since the system may put it away with the words still its owner (`call_keys`). The touch keyboard corrects words and offers others wherever the caret is in words (`in_words`): never in code, a formula, an address or a link's name still being written. A sentence's capital is its shift's, as everywhere else on the phone: changed after the letter is in, as at other keyboards, the word it began was never corrected. The editor's own is left for a list's item, where the keyboard sees no sentence, and that one word is not corrected. (Told no more of capitals from the first letter on, or for one word alone, UIKit kept what it had been told when the keyboard came out.) Curled quotes and long dashes stay off: markdown's marks are made of them (`plain_marks`).
- **Nothing comes and goes with a pointer.** A thing's bar is there while its line is the one selected, and a frame taller than the page shows keeps it in sight (`Figure::hidden`). A tap opens a picture and follows a card; a finger held on either gives its menu.
- **A frame scrolls only while it is selected.** One as wide as the page stood in the way of every pull up the text; not selected, the pull is the page's.
- **In a window as narrow as a phone's, what stands in a text is as wide as the words** (`touch::full_width`): a picture never past its own size, a file's pages, a large card. There is no width and no side to set, so the bar and the menu offer none.
- **What floats keeps clear of what the system keeps of the window**, the keyboard among it (`touch::margin`, `over_the_keys`, `no_taller`). gpui holds a menu inside the window, and the keyboard is part of the window.
- **What a finger presses lays `touch::light` first in itself**, or it is the one thing on the screen that does not answer.
- **A measure for a finger stands beside the pointer's** (`touch::by(24., 34.)`), where the pointer's is. Rows of tools have a set of their own (`Rows::Finger`).
- **The keyboard is told what it did not type** (`Editor::tell_keyboard`, asked as each frame's input settings are): a paste, an undo, a tap elsewhere. It goes on from the words it knows, and after a paste its next suggestion was the new letters joined to the old word.
- **What is being written stays over the bar** as a picture or a table over it is measured (`lay_out_pieces`): at the text's top nothing else holds the page.
- **A menu that offers Paste asks what kind of thing is there** (`App::clipboard_kinds`) and reads nothing, since iOS asks the person before an app may read.
- **Words keep their looks through the clipboard** as on a Mac (`sys::clipboard_looks`, `put_clipboard_looks`): HTML where an app gives it, as Safari does, and else its RTF, which the system turns into HTML. An iPhone's clipboard holds things, each in several forms, so the looks are written into the thing the words are.
- **A find's card has a finger's buttons and fields** (`widgets::FIND_STEP`, `find_input`).
- **A keyboard joined to an iPad has the Mac's keys**, ⌘ among them.

## Words

A double tap takes a word and a triple one a line. A finger is wide, and the marks round the caret come out at the first tap and move the words from under it, so the second tap goes where the first did (`first_tap`), and one on a space or a mark takes the nearest word (`word_near`).

A finger held on words picks up the caret, the loupe over it, and lets it go where it lifts; in a text that takes no change it takes the word and runs by words. The selection's two ends have handles (a bar as tall as the caret, a knob over the start and under the end) that a finger drags, a `TouchDragEvent` claimed as it begins so the page does not scroll; an end does not pass the other. One thing taken whole has none: its ring says it. The caret is not taken where a finger lands, as a handle is, since the second tap of a double one lands where the first put it. A finger held on a link, a box, a table's handle or what is drawn over its lines is the right button, which the product sends.

The edit menu comes at a double or a triple tap, at a hold or a handle let go, and at a tap on the caret where it stands (`tapped`, `settle_menu`). It follows what it stands over as the page scrolls and goes when the selection changes. What it offers is `choices`: Cut, Copy, Paste, Select and Select All as the words allow, a marked word's corrections with Learn Spelling and Ignore and nothing else, and at a caret what the product adds (`Host::choices_at_caret`), asked for as its other choices are (`Asked::Choice`). Cut and Copy are the toolkit's own actions, so what hears them before the words do still does. Paste is the system's own command (`paste:`), by which iOS lets the app read what another copied without asking the person; gpui's iOS platform takes it for the key it stands for, so a picture on the clipboard is heard first there too. Its word in the menu is the system's.

Several carets, a drag of what is selected and a table's handles are a pointer's and a keyboard's.

## A scroller past its end

gpui holds a scroller's offset to its ends at every frame. `touch::Stretches`, one a router (`scroll.rs`), keeps how far a finger went past an end; the scroller itself is moved by UIKit's curve of it (`stretches.of`, a relative top where it is laid out), and comes back as a spring once it is let go. A fling that reaches an end goes past it by its speed and comes back. `stretches.moving()` asks for the next frame, and `stretches.spent()` says that an event moved nothing, for a window that ends the fling there.

## Files

HEIC and a camera's own files are read by UIKit and kept as a PNG, as `sips` does on a Mac (`pictures::make`). There is no player of the system's: a film and a sound stand as a card, and a tap plays them in the product's viewer (`Host::open_elsewhere`), which is also where View on a frame's bar goes. A notebook's cells do not run (`file_core::jupyter::HERE`), and a page of HTML is drawn as a picture (`html_shot.rs`).

## What the product does

| | |
|---|---|
| As it begins to draw | `touch::set_window(height, what the system keeps, whether it is as narrow as a phone)` and `touch::set_finger(rests, down)` |
| A finger held | the right button, sent where nothing claimed it (`window.default_prevented()`) |
| `Host::rows` | `Rows::Finger` |
| `Host::choices_at_caret` | its own choices, last in the edit menu |
| `Host::covers(key, shown)` | an element laid in what a file has over the window (a menu, a picture), for a view of the system's that stands over gpui's to go under it |
| What `Viewer::over` gives | a child of the whole window, over what the system keeps of it too |
| The wheel | `Scrollers::hear`, then `owned_at`, `nowhere` and `stretches.spent()` for a press that gpui read as a pan |

## Checking

Onyx is the product a finger works (`docs/ios.md` there): its `scripts/touch.R` puts UIKit's own touches on a simulator, and `ONYX_GO` gpui's.
