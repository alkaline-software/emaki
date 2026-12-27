use std::ops::Range;
use std::rc::Rc;

use gpui::{AppContext as _, ClipboardItem, Entity, EntityInputHandler as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div};

use super::super::cursor::CursorSelection;
use super::super::state::{Backspace, ColumnarPoint, Copy, Cut, Enter, Escape, Paste, Redo, Undo};
use super::*;
use crate::input::{AutoPairs, Editor, EditorState, NextLine};

struct Root(Entity<EditorState>);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(Editor::new(&self.0))
    }
}

/// A code editor in a window, and what is typed in it.
struct Held {
    editor: Entity<EditorState>,
    cx: VisualTestContext,
}

/// A text with its carets in it: `|` alone, and `<abc|>` or `<|abc>` with words
/// selected.
fn read(spec: &str) -> (String, Vec<(Range<usize>, bool)>) {
    let (mut text, mut carets, mut open) = (String::new(), Vec::new(), None);
    for c in spec.chars() {
        match c {
            '<' => open = Some((text.len(), None)),
            '|' => match &mut open {
                Some((_, head)) => *head = Some(text.len()),
                None => carets.push((text.len()..text.len(), false)),
            },
            '>' => {
                let (from, head) = open.take().unwrap();
                carets.push((from..text.len(), head == Some(from)));
            }
            c => text.push(c),
        }
    }
    (text, carets)
}

fn written(text: &str, mut carets: Vec<(Range<usize>, bool)>) -> String {
    carets.sort_by_key(|(range, _)| (range.start, range.end));
    let (mut out, mut at) = (String::new(), 0);
    for (range, back) in carets {
        out.push_str(&text[at..range.start]);
        out.push_str(&match (range.is_empty(), back) {
            (true, _) => "|".to_string(),
            (_, true) => format!("<|{}>", &text[range.clone()]),
            _ => format!("<{}|>", &text[range.clone()]),
        });
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

impl Held {
    fn new(cx: &mut TestAppContext, spec: &str) -> Self {
        let slot = Rc::new(std::cell::RefCell::new(None));
        let window = cx.update(|cx| {
            cx.set_global(crate::Theme::default());
            crate::input::init(cx);
            cx.open_window(Default::default(), {
                let slot = slot.clone();
                move |window, cx| {
                    let editor = cx.new(|cx| EditorState::new(window, cx).language("rust"));
                    *slot.borrow_mut() = Some(editor.clone());
                    cx.new(|_| Root(editor))
                }
            })
        });
        let window = cx.foreground_executor().block_test(window).unwrap();
        let mut held = Held { editor: slot.take().unwrap(), cx: VisualTestContext::from_window(window.into(), cx) };
        held.put(spec);
        held
    }

    fn put(&mut self, spec: &str) {
        let (text, carets) = read(spec);
        self.does(|s, window, cx| {
            s.set_value(&text, window, cx);
            s.set_selections(carets, cx);
        });
        self.cx.run_until_parked();
    }

    fn does<R>(&mut self, act: impl FnOnce(&mut EditorState, &mut Window, &mut Context<EditorState>) -> R) -> R {
        let editor = self.editor.clone();
        self.cx.update(|window, cx| editor.update(cx, |s, cx| act(s, window, cx)))
    }

    fn types(&mut self, words: &str) {
        for c in words.chars() {
            self.does(|s, window, cx| s.replace_text_in_range(None, &c.to_string(), window, cx));
        }
    }

    #[track_caller]
    fn is(&mut self, spec: &str) {
        let now = self.does(|s, _, _| written(&s.text().to_string(), s.selections()));
        assert_eq!(now, spec);
    }

    fn undo(&mut self) {
        self.does(|s, window, cx| s.undo(&Undo, window, cx));
    }

    fn redo(&mut self) {
        self.does(|s, window, cx| s.redo(&Redo, window, cx));
    }

    fn pairs(&mut self) {
        let both = vec![('(', ')'), ('{', '}'), ('"', '"')];
        self.does(|s, _, _| s.set_auto_pairs(AutoPairs { closing: both.clone(), surround: both }));
    }
}

fn edit(range: Range<usize>, with: &str, select: Range<usize>) -> Option<CaretEdit> {
    Some(CaretEdit::one(range, with.into(), select))
}

#[test]
fn changes_made_together_carry_each_others_carets() {
    // "ab cd ef": the first word written over, a caret with nothing to do, and
    // one that erases and stands past what it erased.
    let t = together(vec![(6..8, edit(6..7, "", 7..7)), (4..4, None), (0..2, edit(0..2, "xyz", 1..3))]);
    assert_eq!(t.edits, vec![(0..2, "xyz".to_string()), (6..7, String::new())]);
    assert_eq!(t.carets, vec![8..8, 5..5, 1..3]);
    // The same asked for twice is done once; two erased over each other go whole.
    let t = together(vec![(1..1, edit(5..5, "\nabcde", 7..7)), (3..3, edit(5..5, "\nabcde", 9..9))]);
    assert_eq!((t.edits.len(), t.carets), (1, vec![7..7, 9..9]));
    let t = together(vec![(3..3, edit(0..3, "", 0..0)), (5..5, edit(2..5, "", 2..2))]);
    assert_eq!((t.edits, t.carets), (vec![(0..5, String::new())], vec![0..0, 0..0]));
    // Of two that cannot both be, the later goes without and keeps its place.
    let t = together(vec![(0..4, edit(0..4, "x", 0..1)), (2..6, edit(2..6, "yy", 2..4))]);
    assert_eq!(t.edits, vec![(0..4, "x".to_string())]);
    assert_eq!(t.carets[1], 1..3);
    assert_eq!(together(Vec::new()), Together::default());
    // Marks round each one's words: "ab cd" as "*ab* *cd*".
    let round = |a: usize, b: usize| Some(CaretEdit { changes: vec![(a..a, "*".into()), (b..b, "*".into())], select: a + 1..b + 1 });
    let t = together(vec![(3..5, round(3, 5)), (0..2, round(0, 2))]);
    assert_eq!((t.edits.len(), t.carets), (4, vec![6..8, 1..3]));
}

#[test]
fn the_next_alike_is_past_those_taken_and_round_the_end() {
    let text = "foo food foo a_foo foo";
    assert_eq!(alike(text, "foo", true).collect::<Vec<_>>(), vec![0..3, 9..12, 19..22]);
    assert_eq!(alike(text, "foo", false).count(), 5);
    assert_eq!(alike(text, "", false).count(), 0);
    assert_eq!(next_alike(text, "foo", true, 12, &[9..12]), Some(19..22));
    assert_eq!(next_alike(text, "foo", true, 22, &[9..12, 19..22]), Some(0..3));
    assert_eq!(next_alike(text, "foo", true, 3, &[0..3, 9..12, 19..22]), None);
}

#[test]
fn pieces_of_several_carets_come_back_as_they_were() {
    let given = vec!["a\nb".to_string(), String::new(), "世界".to_string()];
    let (text, said) = pieced(&given);
    assert_eq!(text, "a\nb\n\n世界");
    assert_eq!(pieces(&text, Some(&said)), Some(given));
    assert_eq!(pieces("something else", Some(&said)), None);
    assert_eq!(pieces(&text, None), None);
}

#[test]
fn a_column_goes_by_cells() {
    // 世 takes two, a tab to the next stop.
    assert_eq!((cell_of("a世b", 4, 4), byte_at("a世b", 3, 4)), (3, 4));
    assert_eq!((cell_of("a\tb", 2, 4), byte_at("a\tb", 4, 4)), (4, 2));
    assert_eq!(byte_at("ab", 9, 4), 2);
}

#[gpui::test]
fn the_same_word_is_taken_one_at_a_time(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "let f|oo = food;\nfoo(foo)");
    let next = |e: &mut Held| e.does(|s, _, cx| s.select_next_alike(false, cx));
    assert!(next(&mut e));
    e.is("let <foo|> = food;\nfoo(foo)");
    next(&mut e);
    e.is("let <foo|> = food;\n<foo|>(foo)");
    next(&mut e);
    e.is("let <foo|> = food;\n<foo|>(<foo|>)");
    // Every one is taken, and there is no other.
    assert!(!next(&mut e));
    e.types("ab");
    e.is("let ab| = food;\nab|(ab|)");
    // The letter that took the words' place is a step, as with one caret.
    e.undo();
    e.undo();
    e.is("let <foo|> = food;\n<foo|>(<foo|>)");
    e.redo();
    e.redo();
    e.is("let ab| = food;\nab|(ab|)");
    // Words selected by hand are found in others.
    e.put("<foo|> food");
    next(&mut e);
    e.is("<foo|> <foo|>d");
}

#[gpui::test]
fn one_may_be_passed_over(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "<a|> a a");
    e.does(|s, _, cx| s.select_next_alike(false, cx));
    e.does(|s, _, cx| s.select_next_alike(true, cx));
    e.is("<a|> a <a|>");
    e.put("<a|> a a");
    e.does(|s, _, cx| s.select_next_alike(true, cx));
    e.is("a <a|> a");
}

#[gpui::test]
fn every_one_at_once_and_every_match_of_a_find(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "foo food\nfo|o foo");
    assert_eq!(e.does(|s, _, cx| s.select_every_alike(cx)), 3);
    e.is("<foo|> food\n<foo|> <foo|>");
    // The one the caret was in is the one the view follows.
    assert_eq!(e.does(|s, _, _| s.selected_range()), 9..12);
    e.does(|s, window, cx| s.escape(&Escape, window, cx));
    e.is("foo food\n<foo|> foo");
    e.put("|a1 b22 c");
    let found = e.does(|s, _, cx| {
        s.set_search_options("[0-9]+", crate::input::SearchOptions { case_insensitive: true, whole_word: false, regex: true }, cx);
        s.close_search(cx);
        s.select_search_matches(cx)
    });
    assert_eq!(found, 2);
    e.is("a<1|> b<22|> c");
    // Two that touch are two.
    e.put("<ab|>ab");
    e.does(|s, _, cx| s.select_every_alike(cx));
    e.is("<ab|><ab|>");
    e.types("x");
    e.is("x|x|");
}

#[gpui::test]
fn a_press_puts_a_caret_and_takes_it_away(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "a|bc\ndef");
    e.does(|s, _, cx| s.toggle_caret_at(5, cx));
    e.is("a|bc\nd|ef");
    e.does(|s, _, cx| s.toggle_caret_at(1, cx));
    e.is("abc\nd|ef");
    // The last stays.
    e.does(|s, _, cx| s.toggle_caret_at(5, cx));
    e.is("abc\nd|ef");
}

#[gpui::test]
fn pairs_are_closed_at_every_caret(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "f|\ng|");
    e.pairs();
    e.types("(");
    e.is("f(|)\ng(|)");
    e.types("a");
    e.types(")");
    e.is("f(a)|\ng(a)|");
    e.put("f|\ng|");
    e.types("(");
    e.does(|s, window, cx| s.backspace(&Backspace, window, cx));
    e.is("f|\ng|");
    e.undo();
    e.is("f(|)\ng(|)");
    // Where one would not be closed, none is.
    e.put("f|\ng|x");
    e.types("(");
    e.is("f(|\ng(|x");
    e.put("<a|> <|b>");
    e.types("\"");
    e.is("\"<a|>\" \"<|b>\"");
}

#[gpui::test]
fn a_new_line_has_its_own_indent_at_each(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "  a|\nb{|}");
    e.does(|s, _, _| {
        s.set_next_line_indent(|line| {
            let own = line.before.len() - line.before.trim_start().len();
            let open = line.before.ends_with('{');
            Some(NextLine { indent: " ".repeat(own + if open { 4 } else { 0 }), close: open.then(String::new) })
        })
    });
    e.does(|s, window, cx| s.enter(&Enter { secondary: false, shift: false }, window, cx));
    e.is("  a\n  |\nb{\n    |\n}");
    e.undo();
    e.is("  a|\nb{|}");
}

#[gpui::test]
fn a_line_for_each_is_copied_and_put_back(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "<one\ntwo|>-<three|>\n");
    e.does(|s, window, cx| s.cut(&Cut, window, cx));
    e.is("|-|\n");
    e.does(|s, window, cx| s.paste(&Paste, window, cx));
    e.is("one\ntwo|-three|\n");
    // Fewer carets than pieces: all of it at each.
    e.put("|a\n");
    e.does(|s, window, cx| s.paste(&Paste, window, cx));
    e.is("one\ntwo\nthree|a\n");
    // Nothing selected takes each caret's line, once.
    e.put("a|a|\nb\nc|\n");
    e.does(|s, window, cx| s.copy(&Copy, window, cx));
    assert_eq!(e.cx.read_from_clipboard().and_then(|i| i.text()), Some("aa\nc\n".into()));
    e.does(|s, window, cx| s.cut(&Cut, window, cx));
    e.is("|b\n|");
    e.put("x|x\ny|y");
    e.does(|s, window, cx| s.paste(&Paste, window, cx));
    e.is("aa\nx|x\nc\ny|y");
    e.undo();
    e.is("x|x\ny|y");
    // Words from another app, as many lines as carets.
    e.cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("1\n2".into())));
    e.does(|s, window, cx| s.paste(&Paste, window, cx));
    e.is("x1|x\ny2|y");
}

#[gpui::test]
fn what_is_composed_is_settled_at_every_caret(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "a|b\n<cd|>\ne|");
    for part in ["s", "sh", "shi"] {
        e.does(|s, window, cx| s.replace_and_mark_text_in_range(None, part, None, window, cx));
    }
    e.is("ashi|b\n<cd|>\ne|");
    e.does(|s, window, cx| s.replace_text_in_range(None, "世", window, cx));
    e.is("a世|b\n世|\ne世|");
    e.undo();
    e.is("a|b\n<cd|>\ne|");
    e.redo();
    e.is("a世|b\n世|\ne世|");
    // Let go of as it stands, and given up.
    e.put("a|\nb|");
    e.does(|s, window, cx| {
        s.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        s.unmark_text(window, cx);
    });
    e.is("ani|\nbni|");
    e.does(|s, window, cx| {
        s.replace_and_mark_text_in_range(None, "x", None, window, cx);
        s.replace_and_mark_text_in_range(None, "", None, window, cx);
    });
    e.is("ani|\nbni|");
    e.types("!");
    e.is("ani!|\nbni!|");
}

#[gpui::test]
fn what_stands_before_each_caret_is_written_over(cx: &mut TestAppContext) {
    // The accents a letter held offers.
    let mut e = Held::new(cx, "caf|e|\nbe|");
    e.put("cafe|\nbe|");
    e.does(|s, window, cx| s.replace_text_in_range(Some(3..4), "é", window, cx));
    e.is("café|\nbé|");
    // Where another letter stands before one, the main caret has it alone.
    e.put("cafe|\nba|");
    e.does(|s, window, cx| s.replace_text_in_range(Some(3..4), "é", window, cx));
    e.is("café|\nba");
}

#[gpui::test]
fn a_change_of_the_applications_is_one_step(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "<|one> two <three|>");
    e.does(|s, window, cx| {
        let edits = s.selections().into_iter().map(|(r, _)| edit(r.clone(), &s.text().slice(r.clone()).to_string().to_uppercase(), r)).collect();
        s.edit_carets(edits, window, cx);
    });
    e.is("<|ONE> two <THREE|>");
    e.undo();
    e.is("<|one> two <three|>");
    // With nothing asked for the step before keeps the carets it had.
    e.types("x");
    e.does(|s, window, cx| {
        s.set_selected_range(0..0, cx);
        s.edit_carets(vec![None], window, cx)
    });
    e.undo();
    e.redo();
    e.is("x| two x|");
}

#[gpui::test]
fn a_column_is_straight_over_chinese(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "|abcdef\n世界里\nabcdef");
    // From the third cell of the first row to the fifth of the last, and back.
    e.does(|s, _, cx| s.build_columnar_selection(ColumnarPoint::new(2, 0), ColumnarPoint::new(21, 0), cx));
    e.is("ab<cd|>ef\n世<界|>里\nab<cd|>ef");
    assert_eq!(e.does(|s, _, _| s.selected_range()), 2..4);
    e.does(|s, _, cx| s.build_columnar_selection(ColumnarPoint::new(21, 0), ColumnarPoint::new(2, 0), cx));
    e.is("ab<|cd>ef\n世<|界>里\nab<|cd>ef");
    assert_eq!(e.does(|s, _, _| s.selected_range()), 19..21);
}

#[gpui::test]
fn a_run_of_letters_at_many_carets_is_one_step(cx: &mut TestAppContext) {
    let mut e = Held::new(cx, "|");
    let text = "x\n".repeat(1500);
    e.does(|s, window, cx| {
        s.set_value(&text, window, cx);
        let carets = (0..1500).map(|n| CursorSelection::new(s.selections.generate_id(), n * 2, n * 2)).collect();
        s.selections.replace_all(carets);
    });
    e.types("ab");
    assert_eq!(e.does(|s, _, _| (s.caret_count(), s.undo_manager.undo_count())), (1500, 1));
    e.undo();
    assert_eq!(e.does(|s, _, _| (s.caret_count(), s.text().to_string() == text)), (1500, true));
}
