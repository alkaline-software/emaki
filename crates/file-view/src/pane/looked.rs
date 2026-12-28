//! A file only to be looked at, in a tab of its own (`Pane::look_at`): for a
//! product that keeps files beside its notes and is no editor of them. A Word
//! document and a deck are the pages they would be printed on, a workbook its
//! sheets as tables, a film and a sound their player, a picture itself, and
//! every other kind what it is in a tab. Nothing in it can be changed, it has no
//! tools, and it is read again as the file is written.

use super::*;

/// The rows and columns of a table that is looked at.
const TABLE_MOST: (usize, usize) = (2000, 60);
/// How large a picture is made, as a share of its own size, and a step of it.
const ENLARGED: (f32, f32) = (0.05, 16.);
const STEP: f32 = 1.25;
/// The room round a picture.
const ROUND: f32 = 24.;

/// What it is shown as.
pub(super) fn read(path: &Path) -> FileView {
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let made = std::panic::catch_unwind(|| made_of(path)).unwrap_or_else(|_| Some(Err(t("This document could not be read.").into())));
    let view = match made {
        Some(Ok(view)) => view,
        Some(Err(why)) => FileView { path: path.to_path_buf(), mtime, body: FileBody::None(why), source: None, coding: Default::default() },
        None => read_file_safe(path),
    };
    FileView { mtime, ..view }
}

/// Its line, in the middle of the page.
fn film_or_sound(name: &str) -> String {
    file_core::notes::picture_markup(name, "", None, file_core::notes::Across::Center, true)
}

/// None for a kind that is itself in a tab.
fn made_of(path: &Path) -> Option<Result<FileView, String>> {
    let ext = framed::ext_of(path);
    let view = |body: FileBody| FileView { path: path.to_path_buf(), mtime: None, body, source: None, coding: Default::default() };
    if is_picture(path) {
        use crate::pictures::{dims, drawable, svg_dims};
        let drawn = drawable(path).and_then(|from| dims(&from).or_else(|| svg_dims(&from)).map(|size| (size, from)));
        return Some(match drawn {
            Some(((w, h), from)) if w > 0 && h > 0 => Ok(view(FileBody::Picture((w as f32, h as f32), from.into()))),
            _ => Err(t("This picture could not be read.").into()),
        });
    }
    if file_core::kinds::is_media(path) {
        let name = path.file_name()?.to_string_lossy().to_string();
        return Some(Ok(framed::words(path, None, film_or_sound(&name)).view));
    }
    if crate::sheet::opens(&ext).is_some() {
        return Some(framed::as_table(path, TABLE_MOST).map(|table| framed::words(path, None, table).view));
    }
    if crate::word::opens(&ext).is_some() || crate::deck::opens(&ext).is_some() {
        return Some(framed::read(path, None).map(|read| read.view));
    }
    None
}

impl Pane {
    /// A pane with a file to be looked at and not written in.
    pub fn look_at(path: &Path, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut me = Self::new(path, scrollers, window, cx);
        (me.looked, me.reading_only, me.raw) = (true, true, false);
        me.read(path, cx);
        me
    }

    /// Whether it is only looked at.
    pub fn looks(&self) -> bool {
        self.looked
    }

    /// How large the picture that shows is, for the row's percent.
    pub(super) fn picture_size(&self) -> Option<f32> {
        match self.view.as_ref().map(|v| &v.body) {
            Some(FileBody::Picture(own, _)) => Some(self.picture_share(*own, self.room)),
            _ => None,
        }
    }

    /// The picture so large, of its own size. False for any other kind.
    pub(super) fn picture_to(&mut self, share: f32, cx: &mut Context<Self>) -> bool {
        let own = match self.view.as_ref().map(|v| &v.body) {
            Some(FileBody::Picture(own, _)) => *own,
            _ => return false,
        };
        self.enlarge(own, Some(share), None, cx);
        true
    }

    /// How large a picture stands in this much room: as large as it was made, or
    /// whole, and never past its own size.
    fn picture_share(&self, own: (f32, f32), room: (f32, f32)) -> f32 {
        self.enlarged.unwrap_or_else(|| ((room.0 - ROUND * 2.) / own.0).min((room.1 - ROUND * 2.) / own.1).clamp(ENLARGED.0, 1.))
    }

    /// A step of its zoom, or whole again with none. False for any other kind.
    pub(super) fn picture_zoom(&mut self, closer: Option<bool>, cx: &mut Context<Self>) -> bool {
        let own = match self.view.as_ref().map(|v| &v.body) {
            Some(FileBody::Picture(own, _)) => *own,
            _ => return false,
        };
        let now = self.picture_share(own, self.room);
        self.enlarge(own, closer.map(|closer| if closer { now * STEP } else { now / STEP }), None, cx);
        true
    }

    /// The picture so large, the place under `at` kept where it is, or the
    /// middle of the view.
    fn enlarge(&mut self, own: (f32, f32), to: Option<f32>, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let was = self.picture_share(own, self.room);
        self.enlarged = to.map(|to| to.clamp(ENLARGED.0, ENLARGED.1));
        let now = self.picture_share(own, self.room);
        let view = self.scroll.bounds();
        let held = at.map_or(point(view.size.width / 2., view.size.height / 2.), |at| at - view.origin);
        // Where the picture's corner is, at a size: centered with room to spare.
        let corner = |share: f32, offset: Point<Pixels>| point(px(((self.room.0 - own.0 * share) / 2.).max(ROUND)) + offset.x, px(((self.room.1 - own.1 * share) / 2.).max(ROUND)) + offset.y);
        let from = held - corner(was, self.scroll.offset());
        let by = now / was;
        let to = held - point(from.x * by, from.y * by) - corner(now, Point::default());
        let most = |room: f32, size: f32| px((size * now + ROUND * 2. - room).max(0.));
        self.scroll.set_offset(point(to.x.clamp(-most(self.room.0, own.0), px(0.)), to.y.clamp(-most(self.room.1, own.1), px(0.))));
        cx.notify();
    }

    pub(super) fn draw_picture(&self, own: (f32, f32), from: &Path, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let room = (w, self.room.1);
        let share = self.picture_share(own, room);
        let (pw, ph) = ((own.0 * share).round(), (own.1 * share).round());
        let to = cx.weak_entity();
        self.scrollers.name_zoom(
            &self.scroll,
            Rc::new(move |e, _, cx| {
                let _ = to.update(cx, |p, cx| {
                    let now = p.picture_share(own, p.room);
                    p.enlarge(own, Some(now * crate::magnet::by_wheel(e).exp()), Some(e.position), cx);
                });
            }),
        );
        let to = cx.weak_entity();
        let whole = div()
            .id("file-picture")
            .size_full()
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .overflow_scroll()
            .on_pinch(move |e, _, cx| {
                let _ = to.update(cx, |p, cx| {
                    let now = p.picture_share(own, p.room);
                    p.enlarge(own, Some(now * crate::magnet::by_pinch(e.delta).exp()), Some(e.position), cx);
                });
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px((pw + ROUND * 2.).max(room.0)))
                    .h(px((ph + ROUND * 2.).max(room.1)))
                    .child(img(self.pane_picture(from.to_path_buf().into())).flex_shrink_0().w(px(pw)).h(px(ph))),
            );
        // Larger than the room, it runs under both: it has no edge there to keep them off.
        div().relative().size_full().child(whole).scrollbar(&self.scroll, gpui_component::scroll::ScrollbarAxis::Both).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_file_looked_at_is_shown_as_its_kind() {
        let dir = std::env::temp_dir().join(format!("looked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            read(&path)
        };
        let rows: String = (0..400).map(|n| format!("{n},b\n")).collect();
        let table = at("t.csv", format!("a,b\n{rows}").as_bytes());
        assert!(matches!(table.body, FileBody::Markdown(_)) && table.source.unwrap().contains("| 399 |"));
        assert!(matches!(at("c.rs", b"fn main() {}\n").body, FileBody::Code(..)));
        assert!(matches!(at("n.md", b"# A\n").body, FileBody::Markdown(_)));
        assert!(matches!(at("p.pdf", b"%PDF").body, FileBody::Pdf));
        assert!(at("s.mp3", b"ID3").source.unwrap().contains("s.mp3"));
        assert!(matches!(at("x.png", b"no picture").body, FileBody::None(_)));
        assert!(matches!(at("x.docx", b"no document").body, FileBody::None(_)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
