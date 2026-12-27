//! Texts and changes of them for the tests that hold a reading of a part to a reading of the whole.

/// A number after another, the same every run.
pub(crate) struct Dice(pub u64);

impl Dice {
    pub fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

pub(crate) const PUT: &[&str] = &[
    "x", " ", "\n", "\n\n", "`", "```\n", "\n```\n", "~~~\n", "- ", "\n- a\n", "* ", "1. ", "\n2) b\n", "    ", "\t", "> ", "\n> [!NOTE]\n> q\n", "# ", "#", "\n===\n", "\n---\n", "---\n", "$", "$x$", "$$\n", "<div>", "\n<div>\n", "</div>\n", "<!--", "-->", "<br>", "<b>", "</b>", "<script>\n", "</script>",
    "[^1]", "\n[^1]: note\n", "[a]", "\n[a]: http://x.org\n", "[w](http://y.org)", "![](p.png)", "[[Note]]", "**", "*", "_", "~~", "==", "|", "\n| a | b |\n|---|---|\n| 1 | 2 |\n", ":::", "\n::: {.x}\n", "世界", "é", "\\", "http://z.org ", "^id", "+ ", "- [ ] ", "\n\n\n", "=", "  \n",
];

/// Texts with every kind of block in them.
pub(crate) fn texts() -> Vec<String> {
    let mut all = vec![include_str!("again_sample.md").to_string()];
    all.push(format!("---\ntitle: T\nx: 1\n---\n\n{}", all[0]));
    // Many blocks, each at the margin.
    all.push((0..60).map(|i| format!("Para {i} with **bold** and `code` {}\n\n", if i % 7 == 0 { "\n- one\n- two\n\n1. a\n2. b" } else { "" })).collect());
    all
}

/// The text with something put in or taken out somewhere.
pub(crate) fn changed_text(was: &str, dice: &mut Dice) -> String {
    let on_char = |at: usize| (0..=at.min(was.len())).rev().find(|i| was.is_char_boundary(*i)).unwrap_or(0);
    let from = on_char(dice.up_to(was.len() + 1));
    let to = if dice.up_to(3) == 0 { on_char(from + dice.up_to(12)).max(from) } else { from };
    let put = if to > from { "" } else { PUT[dice.up_to(PUT.len())] };
    format!("{}{put}{}", &was[..from], &was[to..])
}
