//! The headings of a text, for the panel beside it: where each is,
//! which one the eye is under, and the glide to one chosen.

use super::*;

/// How long the file as it reads takes to glide to a heading chosen in
/// the structure.
pub(crate) const HEAD_GLIDE: Duration = Duration::from_millis(280);

/// A heading of the file shown, for the structure at the files panel's
/// foot: its level, its words, and its line in the file (from 0).
pub struct FileHead {
    pub level: u8,
    pub title: String,
    pub line: usize,
    /// The address it is given in the file (`{#id}`, `<label>`).
    pub(crate) id: Option<String>,
}

impl FileHead {
    /// Its words as GitHub makes an address of them: the letters, numbers,
    /// `-` and `_`, in small letters, a `-` for each space.
    fn github(&self) -> String {
        self.title.trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ')).map(|c| if c == ' ' { '-' } else { c }).collect()
    }

    /// As Pandoc and Quarto do: from the first letter on, a `.` kept, a run
    /// of spaces one `-`.
    fn pandoc(&self) -> String {
        let kept: String = self.title.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_' | '.')).collect();
        let joined = kept.split_whitespace().collect::<Vec<_>>().join("-");
        let from = joined.find(char::is_alphabetic).unwrap_or(joined.len());
        if from == joined.len() { "section".into() } else { joined[from..].to_string() }
    }
}

/// The heading an address leads to: one given it, else by GitHub's rule and
/// then by Pandoc's, the second heading of the same words being `words-1`.
pub(crate) fn head_of_part(heads: &[FileHead], part: &str) -> Option<usize> {
    if let Some(ix) = heads.iter().position(|h| h.id.as_deref() == Some(part)) {
        return Some(ix);
    }
    let part = part.to_lowercase();
    [FileHead::github as fn(&FileHead) -> String, FileHead::pandoc].into_iter().find_map(|slug| {
        let mut seen: HashMap<String, usize> = HashMap::new();
        heads.iter().position(|h| {
            let base = slug(h);
            let n = seen.entry(base.clone()).or_default();
            let own = if *n == 0 { base } else { format!("{base}-{n}") };
            *n += 1;
            own == part
        })
    })
    // A wikilink has the heading's own words.
    .or_else(|| file_core::notes::heading_of(&heads.iter().map(|h| (h.level as usize, h.title.as_str())).collect::<Vec<_>>(), &part))
}

thread_local! {
    /// The part to go to of a file a link opens, till its pane takes it.
    static ONCE_OPEN: std::cell::RefCell<Option<(PathBuf, String, std::time::Instant)>> = const { std::cell::RefCell::new(None) };
}

/// How long a part asked for is waited on: a file is read, its headings
/// worked out and its lines laid out in less.
pub(super) const PART_WAIT: Duration = Duration::from_secs(5);

/// The line a part names, from 0: `L42`, `L42-L50` and `L42C7` as GitHub and
/// the editors write them, or the bare `42` and `42:7` of a compiler.
fn line_of(part: &str) -> Option<usize> {
    let part = part.strip_prefix(['L', 'l']).unwrap_or(part);
    let digits = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
    let rest = &part[digits..];
    let more = |c: char| c.is_ascii_digit() || matches!(c, 'L' | 'l' | 'C' | 'c' | ':' | '-');
    let line: usize = part[..digits].parse().ok().filter(|_| rest.is_empty() || rest.starts_with([':', '-', 'C', 'c']) && rest.chars().all(more))?;
    Some(line.saturating_sub(1))
}

/// The file about to be opened is to show this part of itself: a heading, a
/// block's name or a line (`L42`).
pub fn go_once_open(file: &Path, part: String) {
    let whole = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    ONCE_OPEN.with(|o| *o.borrow_mut() = (!part.is_empty()).then(|| (whole(file), part, std::time::Instant::now())));
}

/// The headings of a markdown text, in order, as the view draws them: a
/// YAML header is a table there and no heading, and a heading inside a
/// block of code is code. Read by the live editor's parser, since this is
/// asked at every key.
pub(crate) fn heads_of(text: &str) -> Vec<FileHead> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let rest = file_core::files::front_matter(text).map_or(text, |(_, rest)| rest);
    // The mark some files begin with, which the parser takes for a letter.
    let rest = rest.strip_prefix('\u{feff}').unwrap_or(rest);
    let before = text.len() - rest.len();
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut heads = Vec::new();
    let mut open: Option<(u8, usize, String)> = None;
    // The lines before a place, counted on from the last one asked of.
    let (mut counted, mut line) = (0, 0);
    let mut pictures = 0;
    for (event, span) in Parser::new_ext(rest, opts).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let at = before + span.start;
                line += text.as_bytes()[counted..at].iter().filter(|b| **b == b'\n').count();
                counted = at;
                open = Some((level as u8, line, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                let Some((level, line, mut title)) = open.take() else { continue };
                // Quarto's attributes after the words (`## Title {.class}`)
                // are not the title.
                let mut id = None;
                if let Some(open) = title.trim_end().strip_suffix('}').and_then(|t| t.rfind('{')) {
                    if title[..open].ends_with(char::is_whitespace) {
                        id = title[open + 1..].trim_end().trim_end_matches('}').split_whitespace().find_map(|a| a.strip_prefix('#')).map(str::to_string);
                        title.truncate(open);
                    }
                }
                heads.push(FileHead { level, title: title.trim_end().to_string(), line, id });
            }
            Event::Start(Tag::Image { .. }) => pictures += 1,
            Event::End(TagEnd::Image) => pictures -= 1,
            Event::Text(words) | Event::Code(words) | Event::InlineHtml(words) if pictures == 0 => {
                if let Some((_, _, title)) = &mut open {
                    title.push_str(&words);
                }
            }
            Event::SoftBreak if pictures == 0 => {
                if let Some((_, _, title)) = &mut open {
                    title.push('\n');
                }
            }
            _ => {}
        }
    }
    heads
}

/// The headings of a LaTeX or Typst text as it is written, by the line
/// each is on: LaTeX's sectioning commands (a chapter is the first level
/// where the text has one, else a section) and Typst's `=` lines outside
/// raw blocks.
pub(crate) fn heads_written(text: &str, written: Written) -> Vec<FileHead> {
    static TEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*\\(part|chapter|section|subsection|subsubsection|paragraph)\*?(?:\[[^\]]*\])?\{(.*)\}").unwrap());
    static TYP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*(=+)\s+(.*?)\s*(<[^>]*>)?\s*$").unwrap());
    let mut heads = Vec::new();
    match written {
        Written::Latex => {
            let rank = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph"];
            let found: Vec<(usize, usize, String)> = text.lines().enumerate().filter_map(|(line, l)| {
                let l = l.split_once('%').map_or(l, |(a, _)| a);
                let c = TEX.captures(l)?;
                Some((line, rank.iter().position(|r| *r == &c[1])?, c[2].trim_end_matches('}').to_string()))
            }).collect();
            let top = found.iter().map(|f| f.1).min().unwrap_or(0);
            for (line, at, title) in found {
                heads.push(FileHead { level: (at - top + 1) as u8, title, line, id: None });
            }
        }
        Written::Typst => {
            let mut raw = false;
            for (line, l) in text.lines().enumerate() {
                if l.trim_start().starts_with("```") {
                    raw = !raw;
                    continue;
                }
                if let Some(c) = TYP.captures(l).filter(|_| !raw) {
                    heads.push(FileHead { level: c[1].len().min(6) as u8, title: c[2].to_string(), line, id: c.get(3).map(|l| l.as_str().trim_matches(['<', '>']).to_string()) });
                }
            }
        }
    }
    heads
}

/// How long the structure waits on a text's headings before drawing
/// without them (`file_heads_now`): it is worked out in a draw.
pub(crate) const HEADS_WAIT: std::time::Duration = std::time::Duration::from_millis(8);

/// The text headings were read from, held as it is: whether it is still the one is asked at every draw, and answered without reading it.
#[derive(Clone)]
pub(crate) enum HeadsOf {
    /// The file as it was read.
    Read(Arc<str>),
    /// What its editor holds.
    Written(ropey::Rope),
}

impl PartialEq for HeadsOf {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (HeadsOf::Read(a), HeadsOf::Read(b)) => Arc::ptr_eq(a, b),
            (HeadsOf::Written(a), HeadsOf::Written(b)) => doc::same_rope(a, b),
            _ => false,
        }
    }
}

/// Where a scroller at `at` goes for a place from `top` to `bottom` of what it
/// scrolls, its room `room` tall (`sight::jump`): offsets, as a scroller has
/// them. None where the place is well in sight.
pub(crate) fn jumped(top: Pixels, bottom: Pixels, at: Pixels, room: Pixels) -> Option<Pixels> {
    let f = |p: Pixels| f64::from(f32::from(p));
    crate::sight::jump(f(top), f(bottom), -f(at), f(room)).map(|to| px(-to as f32))
}

impl Pane {
    /// The headings of the file shown, when it is markdown: of what its
    /// editor holds when there is one for it (as written, or with changes
    /// not saved), else of the file as read. Made once a text.
    pub(crate) fn heads_now(&mut self, cx: &mut Context<Self>) -> Option<Rc<Vec<FileHead>>> {
        let v = self.view.as_ref()?;
        let FileBody::Markdown(read) = &v.body else { return None };
        // As it reads, the structure is the read text's: a Quarto file
        // reads with its includes pasted in, more headings than it has
        // as written, and the view's headings are counted in that order.
        // Written in as it reads, its lines are the editor's lines too.
        let canvas = self.doc_canvas.as_ref().is_some_and(|c| c.path == v.path) && self.doc_editable();
        let editing = self.editor.as_ref().filter(|ed| ed.path == v.path && (self.raw || canvas));
        let key = match editing {
            Some(ed) => HeadsOf::Written(ed.state.read(cx).text().clone()),
            None => HeadsOf::Read(read.clone()),
        };
        // A LaTeX or Typst file as it is written has headings of its own.
        let written = written_as(&v.path).filter(|_| editing.is_some());
        if let Some((k, heads)) = &self.heads {
            if *k == key {
                return Some(heads.clone());
            }
        }
        // Worked out off the main thread: markdown's parser takes seconds
        // over a long table, and this ran at every key typed. A text read
        // in `HEADS_WAIT` is shown at once; a longer one keeps the
        // headings it had until its own are in.
        let path = v.path.clone();
        let asked = Some((key.clone(), path.clone()));
        if self.heads_asked == asked {
            return self.heads.as_ref().filter(|_| self.heads_for.as_ref() == Some(&path)).map(|(_, h)| h.clone());
        }
        self.heads_asked = asked.clone();
        let of = key.clone();
        let task = cx.background_executor().spawn(async move {
            let text: Arc<str> = match of {
                HeadsOf::Read(text) => text,
                HeadsOf::Written(rope) => rope.to_string().into(),
            };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match written {
                Some(w) => heads_written(&text, w),
                None => heads_of(&text),
            }))
            .unwrap_or_default()
        });
        match cx.foreground_executor().block_with_timeout(HEADS_WAIT, task) {
            Ok(heads) => {
                let heads = Rc::new(heads);
                self.heads = Some((key, heads.clone()));
                self.heads_for = Some(path);
                Some(heads)
            }
            Err(rest) => {
                cx.spawn(async move |this, cx| {
                    let heads = rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.heads_asked == asked {
                            this.heads = Some((key, Rc::new(heads)));
                            this.heads_for = asked.map(|(_, p)| p);
                            cx.notify();
                        }
                    });
                })
                .detach();
                self.heads.as_ref().filter(|_| self.heads_for.as_ref() == Some(&path)).map(|(_, h)| h.clone())
            }
        }
    }

    /// Goes to the part of the file a link asked for, once its headings are
    /// known and the one it leads to is laid out. Called at every draw.
    pub(crate) fn part_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mine = ONCE_OPEN.with(|o| {
            let mut o = o.borrow_mut();
            let mine = o.as_ref().is_some_and(|(file, ..)| self.showing() && (*file == self.path || self.path.canonicalize().is_ok_and(|p| p == *file)));
            if mine { o.take() } else { None }
        });
        if let Some((_, part, since)) = mine {
            self.part_due = Some((part, since));
        }
        let Some((part, since)) = self.part_due.clone() else { return };
        if since.elapsed() > PART_WAIT {
            self.part_due = None;
            return;
        }
        // A block by its name, which is no heading.
        if part.starts_with('^') {
            let Some(text) = self.editor.as_ref().map(|ed| ed.state.read(cx).text().to_string()) else { return window.request_animation_frame() };
            self.part_due = None;
            if let Some(at) = file_core::notes::part_of(&text, &part) {
                let line = text[..at.start].matches('\n').count();
                match self.rendered() {
                    Some(editor) => editor.update(cx, |e, cx| e.go_to_line(line, cx)),
                    None => {
                        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
                            state.update(cx, |s, cx| s.set_cursor_position(gpui_component::input::Position::new(line as u32, 0), window, cx));
                        }
                    }
                }
            }
            return;
        }
        // Still being read, or a kind with no headings to go to.
        let Some(heads) = self.heads_now(cx) else {
            match self.view.as_ref().map(|v| &v.body) {
                None | Some(FileBody::Reading | FileBody::Markdown(_)) => window.request_animation_frame(),
                _ => self.part_line(&part, window, cx),
            }
            return;
        };
        let Some(ix) = head_of_part(&heads, &part) else { return self.part_line(&part, window, cx) };
        if self.raw || self.head_stands(ix, cx).is_some() {
            self.part_due = None;
            self.head_go(ix, window, cx);
        } else {
            window.request_animation_frame();
        }
    }

    /// The part asked for as a line of the text, once the text is laid out.
    fn part_line(&mut self, part: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = line_of(part) else {
            self.part_due = None;
            return;
        };
        if let Some(editor) = self.canvas() {
            if editor.read(cx).line_top(line.min(editor.read(cx).text().matches('\n').count())).is_none() {
                return window.request_animation_frame();
            }
            self.part_due = None;
            return editor.update(cx, |e, cx| e.go_to_line(line, cx));
        }
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else {
            self.part_due = None;
            return;
        };
        let line = line.min(state.read(cx).text().to_string().matches('\n').count());
        if state.read(cx).line_top(line).is_none() {
            return window.request_animation_frame();
        }
        self.part_due = None;
        self.line_glide(line, window, cx);
        cx.notify();
    }

    /// Where a heading is drawn, in the window, as the file reads.
    fn head_stands(&self, ix: usize, cx: &App) -> Option<Bounds<Pixels>> {
        let canvas = self.doc_canvas.as_ref().filter(|_| self.doc_editable()).and_then(|c| {
            let head = self.heads.as_ref()?.1.get(ix)?;
            let y = c.editor.read(cx).line_top(head.line)?;
            Some(Bounds::new(point(px(0.), y), size(px(1.), px(1.))))
        });
        canvas.or_else(|| {
            let spots = self.heads_spots.spots();
            let all = self.heads.as_ref().is_some_and(|(_, heads)| heads.len() == spots.len());
            spots.get(ix).filter(|_| all).map(|(_, b)| *b)
        })
    }

    /// Where the reader is in the file, as the structure marks it: the last
    /// heading at or above the caret in the file as written, or above the
    /// top of the pane as it reads. None before the first.
    pub(crate) fn head_at(&self, heads: &[FileHead], cx: &App) -> Option<usize> {
        if self.raw {
            let state = self.editor.as_ref()?.state.read(cx);
            let line = state.cursor_position().line as usize;
            heads.iter().rposition(|h| h.line <= line)
        } else {
            // A heading just clicked, while the file is where the click
            // put it.
            if let (Some((path, ix, glide)), Some(v)) = (&self.head_pick, &self.view) {
                if *path == v.path && *glide == self.glide && *ix < heads.len() {
                    return Some(*ix);
                }
            }
            let top = self.scroll.bounds().top() + px(24.);
            // Written in as it reads: where the editor draws each line.
            if let Some(editor) = self.doc_canvas.as_ref().filter(|_| self.doc_editable()).map(|c| c.editor.read(cx)) {
                return heads.iter().rposition(|h| editor.line_top(h.line).is_some_and(|y| y <= top));
            }
            let spots = self.heads_spots.spots();
            if spots.len() != heads.len() {
                return None;
            }
            spots.iter().rposition(|(_, b)| b.top() <= top)
        }
    }

    /// Goes to a heading chosen in the structure: the caret to its line in
    /// the file as written, or the heading marked as it reads. It glides to
    /// where a place jumped to stands (`sight.rs`); one well in view stays
    /// where it is.
    pub(crate) fn head_go(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, heads)) = self.heads.clone() else { return };
        let Some(head) = heads.get(ix) else { return };
        if self.raw {
            self.line_glide(head.line, window, cx);
        } else {
            self.head_glide(ix, cx);
        }
        cx.notify();
    }

    /// The caret to a line of the file as written, which glides to where a
    /// place jumped to stands.
    fn line_glide(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        let (at, to) = {
            let s = state.read(cx);
            let at = s.scroll_offset();
            let to = s.line_top(line).zip(s.line_height()).and_then(|((top, view), line)| jumped(top, top + line, at.y, view));
            (at, to)
        };
        state.update(cx, |s, cx| {
            s.set_cursor_position(gpui_component::input::Position::new(line as u32, 0), window, cx);
            // The caret's own scroll would show the line at the
            // pane's foot at once; the glide below takes it instead.
            if to.is_some() {
                s.set_scroll_offset(at, cx);
            }
        });
        if let Some(to) = to {
            self.glide_to(at.y, to, |this, y, cx| {
                if let Some(state) = this.editor.as_ref().map(|ed| ed.state.clone()) {
                    state.update(cx, |s, cx| {
                        let x = s.scroll_offset().x;
                        s.set_scroll_offset(point(x, y), cx);
                    });
                }
            }, cx);
        }
    }

    /// The file as it reads glides till that heading stands where a place
    /// jumped to does; the heading is lit either way.
    pub(crate) fn head_glide(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(path) = self.view.as_ref().map(|v| v.path.clone()) else { return };
        if let Some(b) = self.head_stands(ix, cx) {
            let b = &b;
            let (view, at) = (self.scroll.bounds(), self.scroll.offset());
            let down = view.top() + at.y;
            if let Some(to) = jumped(b.top() - down, b.bottom() - down, at.y, view.size.height) {
                self.view_glide(to.clamp(-self.scroll.max_offset().y, px(0.)), cx);
            }
            self.head_pick = Some((path, ix, self.glide));
        }
    }

    /// The file's pane scrolled to `to` over `HEAD_GLIDE`, easing out, a
    /// frame at a time: a scroll a click starts is drawn. A newer glide
    /// takes over, and a wheel in the pane ends it.
    pub(crate) fn view_glide(&mut self, to: Pixels, cx: &mut Context<Self>) {
        let from = self.scroll.offset().y;
        self.glide_to(from, to, |this, y, _| {
            let x = this.scroll.offset().x;
            this.scroll.set_offset(point(x, y));
        }, cx);
    }

    /// A glide of the file's pane from `from` to `to`, `set` putting each
    /// frame's offset where it goes: the file as it reads or as written.
    pub(crate) fn glide_to(&mut self, from: Pixels, to: Pixels, set: fn(&mut Self, Pixels, &mut Context<Self>), cx: &mut Context<Self>) {
        self.glide += 1;
        let serial = self.glide;
        cx.spawn(async move |this, cx| {
            let way = crate::widgets::Glide::going(0., 1., HEAD_GLIDE).soft();
            loop {
                cx.background_executor().timer(Duration::from_millis(8)).await;
                let going = this.update(cx, |this, cx| {
                    if this.glide != serial {
                        return false;
                    }
                    set(this, from + (to - from) * way.now(), cx);
                    cx.notify();
                    !way.done()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{head_of_part, heads_of, heads_written, line_of, Written};

    #[test]
    fn a_part_names_a_line() {
        assert_eq!(["L42", "l42", "42", "42:7", "L42-L50", "L42C7", "42-50"].map(line_of), [Some(41); 7]);
        assert_eq!(["", "L", "set-up", "1-set-up", "42nd", "L4x"].map(line_of), [None; 6]);
        assert_eq!(line_of("0"), Some(0));
    }

    #[test]
    fn an_address_leads_to_its_heading() {
        let heads = heads_of("# Title & more\n\n## 1. Set up\n\n## Notes\n\n## Notes\n\n## 标题 one\n\n## Given {#my-Id .class}\n\n## `code` in it\n");
        let to = |part: &str| head_of_part(&heads, part);
        assert_eq!(to("title--more"), Some(0));
        // GitHub keeps the number, Quarto begins at the letters.
        assert_eq!((to("1-set-up"), to("set-up")), (Some(1), Some(1)));
        assert_eq!((to("notes"), to("notes-1"), to("Notes")), (Some(2), Some(3), Some(2)));
        assert_eq!(to("标题-one"), Some(4));
        assert_eq!((to("my-Id"), heads[5].title.as_str()), (Some(5), "Given"));
        assert_eq!(to("code-in-it"), Some(6));
        assert_eq!(to("nowhere"), None);
        let typst = heads_written("= One <first>\n== Two\n", Written::Typst);
        assert_eq!((head_of_part(&typst, "first"), head_of_part(&typst, "two")), (Some(0), Some(1)));
    }
}
