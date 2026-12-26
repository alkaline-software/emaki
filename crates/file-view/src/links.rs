//! What a link's address is, and what a right click on one offers.

use std::path::PathBuf;

use gpui::{div, prelude::*, AnyElement, App, Bounds, ClickEvent, ElementId, MouseButton, Pixels, SharedString, Window};
use gpui_component::tooltip::ManagedTooltipExt as _;

use crate::i18n::phrase;
use crate::menu::MenuDo;

/// Where an address leads.
#[derive(Debug, PartialEq)]
pub enum Target {
    /// The system's to open.
    Url(String),
    /// A file or a folder, from the file the link is in, and the place in it
    /// after its `#`.
    Path(PathBuf, String),
    /// A place in this file.
    Here(String),
}

/// Whether a press was let go of where it began. A press on a link follows
/// it then, and one that went on is a selection.
pub(crate) fn stayed(from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>) -> bool {
    (from - to).magnitude() < 4.
}

/// What a link says of itself while the pointer rests on it.
pub(crate) use gpui_component::text::link_said as said;

/// A box over the words of the link under the pointer, in a view that draws
/// its own words: nothing to see, and the label every control has comes from
/// it (`said`, or a page's or a slide's name). Every press goes on to the view.
/// `key` is the same for as long as the link is.
pub(crate) fn label(key: impl Into<ElementId>, at: Bounds<Pixels>, words: SharedString) -> AnyElement {
    div()
        .id(key)
        .absolute()
        .left(at.origin.x)
        .top(at.origin.y)
        .w(at.size.width)
        .h(at.size.height)
        .managed_tooltip(move |window, cx| crate::widgets::tip(words.clone(), window, cx))
        .into_any_element()
}

/// What a link's address is. A scheme is two or more letters before a
/// colon, so a Windows drive (`C:\`) is a path; `file:` is a path too,
/// with its host and its percent signs undone.
pub fn target(url: &str) -> Target {
    let url = url.trim();
    let part = |s: &str| s.split_once('#').map(|(_, part)| decoded(part)).unwrap_or_default();
    if url.is_empty() || url.starts_with('#') {
        return Target::Here(part(url));
    }
    let scheme = url.split_once(':').map(|(s, _)| s).filter(|s| s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')));
    let bare = |s: &str| PathBuf::from(decoded(s.split(['#', '?']).next().unwrap_or(s)));
    match scheme {
        Some(s) if s.eq_ignore_ascii_case("file") => {
            let rest = &url["file:".len()..];
            Target::Path(bare(rest.strip_prefix("//localhost").or_else(|| rest.strip_prefix("//")).unwrap_or(rest)), part(rest))
        }
        Some(_) => Target::Url(url.to_string()),
        None => Target::Path(bare(url), part(url)),
    }
}

/// `%20` and its kind undone; a `%` that begins no such pair stays.
fn decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let pair = (bytes[i] == b'%' && i + 2 < bytes.len()).then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match pair {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A click on a link in a file as it reads, from the markdown view
/// (`prose::md_view_in`): the window opens it.
pub fn clicked(url: &SharedString, ev: &ClickEvent, window: &mut Window, cx: &mut App) {
    let opens = match ev {
        ClickEvent::Mouse(c) => matches!(c.up.button, MouseButton::Left | MouseButton::Middle),
        ClickEvent::Keyboard(_) => true,
        ClickEvent::Touch(c) => !c.long_press,
    };
    if opens && !crate::viewer::follow(url, window, cx) {
        crate::sys::go(url, cx);
    }
}

/// The link under the last right click, as a menu's choices.
pub fn under_the_press() -> Option<Vec<(&'static str, MenuDo)>> {
    let (link, words) = gpui_component::text::right_clicked_link()?;
    Some(items(&link.url, &words, link.raw.as_deref().unwrap_or("")))
}

/// What a right click on a link offers: its address, the words it shows,
/// and the markdown as written, each only where it copies something the
/// ones before it do not.
pub fn items(url: &str, words: &str, raw: &str) -> Vec<(&'static str, MenuDo)> {
    let mut items = vec![(phrase("Copy Link"), MenuDo::CopyAs("icons/link.svg", url.to_string()))];
    let (words, raw) = (words.trim(), raw.trim());
    let bare = |s: &str| s.trim_start_matches('<').trim_end_matches('>') == url;
    if !words.is_empty() && !bare(words) {
        items.push((phrase("Copy Text"), MenuDo::CopyAs("icons/copy.svg", words.to_string())));
    }
    if !raw.is_empty() && !bare(raw) && raw != words {
        items.push((phrase("Copy Markdown"), MenuDo::CopyAs("icons/code.svg", raw.to_string())));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_address_keeps_its_host_and_its_end() {
        assert_eq!(said(" https://a.b/c "), "https://a.b/c");
        let long = format!("https://a.b/{}/标题.html", "x".repeat(200));
        let said = said(&long);
        assert!(said.starts_with("https://a.b/x") && said.ends_with("x/标题.html") && said.chars().count() == 89);
    }

    #[test]
    fn an_address_leads_where_it_says() {
        assert_eq!(target("https://a.b/c"), Target::Url("https://a.b/c".into()));
        assert_eq!(target("#part"), Target::Here("part".into()));
        assert_eq!(target("#%E6%A0%87%E9%A2%98"), Target::Here("标题".into()));
        assert_eq!(target("a%20b.md#part"), Target::Path("a b.md".into(), "part".into()));
        assert_eq!(target(r"C:\a"), Target::Path(r"C:\a".into(), String::new()));
    }
}
