//! The marks of a PDF in a list beside its pages: what each is, what it says or the words it lies on, and its page. A press goes to it.

use file_core::pdf_marks::{Kind, Mark};

use super::marks::Named;
use super::*;
use crate::widgets::Lights as _;
use crate::widgets::swallow_click;
use gpui_component::{h_flex, Icon, Sizable as _};

/// How tall a row is.
const ROW: f32 = 46.;
/// How much of what it says a row has.
const SAID: usize = 200;

#[derive(Clone)]
struct Line {
    of: Named,
    kind: Kind,
    ink: Option<[f32; 3]>,
    said: SharedString,
    /// A page marked to be found again, and nothing on it.
    marked: Option<usize>,
}

/// The list as it was last gathered.
#[derive(Default)]
pub(super) struct Listed {
    lines: Rc<Vec<Line>>,
    /// Something changed since.
    pub(super) stale: bool,
    known: bool,
    busy: bool,
}

pub(super) fn icon_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Highlight => "icons/highlight.svg",
        Kind::Underline => "icons/underline.svg",
        Kind::Strike => "icons/strikethrough.svg",
        Kind::Note => "icons/message.svg",
        Kind::Text => "icons/square-letter-a.svg",
        Kind::Ink => "icons/paintbrush.svg",
        Kind::Line => "icons/minus.svg",
        Kind::Box => "icons/square.svg",
        Kind::Oval => "icons/circle.svg",
        Kind::Polygon => "icons/hexagon.svg",
        Kind::Sign => "icons/signature.svg",
        Kind::Loupe => "icons/zoom-in-area.svg",
        Kind::Other => "icons/shapes.svg",
    }
}

/// What a kind is called, for one that says nothing.
fn name_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Highlight => t("Highlight"),
        Kind::Underline => t("Underline"),
        Kind::Strike => t("Strikethrough"),
        Kind::Note => t("Note"),
        Kind::Text => t("Text Box"),
        Kind::Ink => t("Drawing"),
        Kind::Line => t("Straight Line"),
        Kind::Box => t("Rectangle"),
        Kind::Oval => t("Oval"),
        Kind::Polygon => t("Shape"),
        Kind::Sign => t("Signature"),
        Kind::Loupe => t("Loupe"),
        Kind::Other => t("Stamp"),
    }
}

impl Reader {
    /// The marks of every page read for the list, off the main thread, while the list is out and what it has is old.
    fn gather(&mut self, cx: &mut Context<Self>) {
        let (Some(doc), Some((_, base))) = (self.doc().cloned(), self.marking.base.clone()) else { return };
        if self.list.busy || self.list.known && !self.list.stale {
            return;
        }
        (self.list.busy, self.list.stale) = (true, false);
        let (edits, serial) = (self.marking.now.clone(), self.opening);
        cx.spawn(async move |this, cx| {
            let lines = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::new();
                    for leaf in edits.leaves.iter() {
                        let marks = leaf.marks.clone().unwrap_or_else(|| {
                            Arc::new(match &leaf.from {
                                file_core::pdf_marks::From::Page(n) | file_core::pdf_marks::From::Redrawn(_, n, _) => base.marks(*n),
                                file_core::pdf_marks::From::Other(other, n) => other.marks(*n),
                                _ => Vec::new(),
                            })
                        });
                        if marks.is_empty() {
                            continue;
                        }
                        let page = doc.place_of(leaf.key);
                        let mut words = None;
                        // As they stand down the page.
                        let mut marks: Vec<&Mark> = marks.iter().collect();
                        let up = page.and_then(|p| doc.pdf.pages().get(p)).map(|p| hayro::hayro_interpret::util::TransformExt::to_kurbo(&p.initial_transform(true)));
                        let top = |m: &Mark| up.map_or(0., |up| (up * hayro::kurbo::Point::new(m.rect[0], m.rect[3])).y);
                        marks.sort_by(|a, b| top(a).total_cmp(&top(b)));
                        for m in marks {
                            let mut said = m.words.split_whitespace().collect::<Vec<_>>().join(" ");
                            if let (true, true, Some(page)) = (said.is_empty(), m.kind.on_words(), page) {
                                let words = words.get_or_insert_with(|| doc.words(page));
                                said = super::hand::under(&doc, page, m, words);
                            }
                            out.push(Line { of: (leaf.key, m.id), kind: m.kind, ink: m.ink, said: said.chars().take(SAID).collect::<String>().into(), marked: None });
                        }
                    }
                    out
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.opening != serial {
                    return;
                }
                this.list.lines = Rc::new(lines);
                (this.list.busy, this.list.known) = (false, true);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn draw_marks(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.gather(cx);
        let Some(doc) = self.doc().cloned() else { return div().into_any_element() };
        let theme = cx.theme().clone();
        // The pages marked stand first, as they come in the file.
        let pages = self.kept.marks.iter().filter(|p| **p < doc.len()).map(|p| Line { of: (u32::MAX, *p as u64), kind: Kind::Other, ink: None, said: crate::i18n::tf("Page {n}", &[("n", &(p + 1))]).into(), marked: Some(*p) });
        let lines: Vec<Line> = pages.chain(self.list.lines.iter().cloned()).collect();
        let now = self.page_now();
        let tall = self.side.tall(self.room.1);
        let seen = self.side.rows_seen(ROW, tall, lines.len());
        let owner = cx.entity_id();
        let chosen = self.marking.chosen;
        let rows: Vec<AnyElement> = seen
            .map(|n| {
                let line = lines[n].clone();
                let of = line.of;
                let page = doc.place_of(of.0);
                let light = format!("panel-mark-{owner}-{}-{}", of.0, of.1);
                let said: SharedString = if line.said.is_empty() { name_of(line.kind).into() } else { line.said.clone() };
                let ink = line.ink.filter(|_| line.kind.on_words() || line.kind == Kind::Note);
                h_flex()
                    .id(("panel-mark", n))
                    .absolute()
                    .top(px(ROW * n as f32))
                    .left_0()
                    .right_0()
                    .h(px(ROW))
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .child(crate::look::row_plate(6., (false, false)).lights_or(light, chosen == Some(of) || line.marked == Some(now), theme.foreground.opacity(0.06), theme.primary.opacity(0.1)))
                    .child(
                        div()
                            .size(px(20.))
                            .flex_shrink_0()
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(ink, |d, c| d.bg(super::over::shown(c, 0.55, false)))
                            .child(Icon::default().path(if line.marked.is_some() { "icons/bookmark.svg" } else { icon_of(line.kind) }).with_size(px(13.)).text_color(theme.foreground.opacity(0.75))),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(12.)).line_height(px(16.)).line_clamp(2).text_ellipsis().text_color(theme.foreground).child(said))
                    .child(div().flex_shrink_0().text_size(px(10.5)).text_color(theme.muted_foreground).children(page.map(|p| (p + 1).to_string())))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        if let Some(page) = line.marked {
                            return this.go_page(page as i64, true, cx);
                        }
                        this.go_listed(of, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        self.side.scrolls(div().relative().w_full().h(px(ROW * lines.len() as f32)).children(rows))
    }

    /// A press on a mark of the list: it is chosen where it stands, and a second press lets it go.
    fn go_listed(&mut self, of: Named, window: &mut Window, cx: &mut Context<Self>) {
        self.put_down(window, cx);
        self.marking.card = None;
        if self.marking.chosen == Some(of) {
            self.marking.chosen = None;
            return cx.notify();
        }
        let Some(page) = self.doc().and_then(|d| d.place_of(of.0)) else { return };
        self.marks_read(std::iter::once(page), cx);
        self.marking.chosen = Some(of);
        self.sel = None;
        window.focus(&self.focus, cx);
        // Its page may not be read yet, and the list knows where it is no less.
        match self.marking.mark(of) {
            Some(mark) => self.go_mark(page, &mark, true, cx),
            None => {
                let base = self.marking.base.clone();
                let mark = base.and_then(|(_, b)| match self.marking.now.leaves.iter().find(|l| l.key == of.0).map(|l| l.from.clone()) {
                    Some(file_core::pdf_marks::From::Page(n) | file_core::pdf_marks::From::Redrawn(_, n, _)) => b.marks(n).into_iter().find(|m| m.id == of.1),
                    _ => None,
                });
                if let Some(mark) = mark {
                    self.go_mark(page, &mark, true, cx);
                }
            }
        }
        cx.notify();
    }

    /// Whether there is a list to show: a file with marks on it, or one being marked.
    pub(super) fn lists_marks(&mut self, cx: &mut Context<Self>) -> bool {
        if self.side.is_out() {
            self.gather(cx);
        }
        !self.list.lines.is_empty() || !self.kept.marks.is_empty() || self.marking.out
    }
}
