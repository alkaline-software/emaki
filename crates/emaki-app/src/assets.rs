//! The pictures the window draws, from three places in turn.
//!
//! `Icon::new(IconName::…)` and `Icon::default().path(…)` resolve through
//! the app's `AssetSource`, and this one asks:
//!
//! - what Emaki carries itself, in `assets/`: `icon/`, its own icon, and
//!   `icons/`, the marks of others (`agents/`, `os/`, `ways/`, `claude.svg`)
//!   and what it alone draws (`home/`, `bubble-tail.svg`);
//! - the panes of files (`file_view`), whose tools have some of their own;
//! - the studio's icons (`icons`), the same in every product;
//! - the toolkit's own set.
//!
//! The folders are built in whole, so a file put there is served: no list
//! to keep beside them.

use std::borrow::Cow;

use gpui::{AssetSource, Img, Pixels, Result, SharedString};

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "icons/**"]
#[include = "icon/*.png"]
pub struct Own;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // The app's own icon by the size nearest its use: the 128 stretched
        // drew a hairline at the picture's right and foot.
        let path = match path {
            "icon/app.png" => "icon/icon-128.png",
            "icon/app-large.png" => "icon/icon-512.png",
            path => path,
        };
        if let Some(own) = Own::get(path).map(|f| f.data).or_else(|| file_view::load(path)).or_else(|| icons::load(path)) {
            return Ok(Some(own));
        }
        gpui_component_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut v = gpui_component_assets::Assets.list(path)?;
        v.extend(icons::list(path));
        v.extend(Own::iter().filter(|p| p.starts_with(path)).map(|p| SharedString::from(p.into_owned())));
        Ok(v)
    }
}

/// What a file of this name wears, in a list, a row or a tab.
pub fn file_icon(name: &str, dark: bool, side: Pixels) -> Img {
    icons::icon(icons::files::path(name, dark), side)
}

/// What a folder of this name wears, open or shut.
pub fn folder_icon(name: &str, open: bool, dark: bool, side: Pixels) -> Img {
    icons::icon(icons::files::folder(name, open, dark), side)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

    /// Every icon the window names by path is carried: one that is not
    /// draws nothing, and nothing says so.
    #[test]
    fn every_named_icon_is_carried() {
        let missing = icons::missing(SRC, |path| Assets.load(path).ok().flatten().is_some());
        assert!(missing.is_empty(), "carried by nothing: {missing:?}");
    }

    /// A button's icon moves under the pointer and a segment's as it is
    /// chosen: all of them, or the one that does not reads as broken. A mark
    /// that is somebody's stands as it is.
    #[test]
    fn no_icon_stands_still_among_the_moving() {
        let somebodys = |icon: &String| ["icons/agents/", "icons/ways/", "icons/os/", "icons/claude"].iter().any(|own| icon.starts_with(own));
        let still: Vec<_> = icons::moving::unmoved(SRC, &["choice_pill", "small_pill", "tray_pill", "lively"], &["toggle_button"]).into_iter().filter(|i| !somebodys(i)).collect();
        assert!(still.is_empty(), "nothing to play: {still:?}; name them in the icons' draw/motion.txt, and a switch's in on.txt too");
    }

    /// A segment's icon is filled in and moves as it is chosen.
    #[test]
    fn a_segments_icon_turns() {
        let choices = [("appearance", "light"), ("appearance", "dark"), ("appearance", "system"), ("harness-way", "terminal")];
        let still: Vec<_> = choices.iter().filter_map(|(control, key)| crate::agents_page::choice_icon(control, key)).filter(|icon| !icons::moving::turns(icon)).collect();
        assert!(still.is_empty(), "nothing to turn: {still:?}");
    }

    /// One thing has one icon, in every menu and every row. The names listed
    /// say two things.
    #[test]
    fn a_name_has_one_icon() {
        // Choose, an answer or a picture; Open, a project or a file in its own
        // app; Show, what is further down or what a note says.
        const SAID_OF_TWO: &[&str] = &["choose", "open", "show"];
        let apart: Vec<_> = icons::told_apart(SRC).into_iter().filter(|(name, _)| !SAID_OF_TWO.contains(&name.as_str())).collect();
        assert!(apart.is_empty(), "{apart:#?}");
    }

    /// A cursor is named for what a press does (`cursors::Cursor`).
    #[test]
    fn no_cursor_is_named_by_its_shape() {
        let found = cursors::by_shape(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        assert!(found.is_empty(), "name what a press there does: {found:#?}");
    }

    /// What the toolkit draws by itself is of the studio's set too.
    #[test]
    fn the_toolkits_icons_are_the_studios() {
        let theirs: Vec<_> = gpui_component_assets::Assets.list("icons/").unwrap().into_iter().filter(|p| p.ends_with(".svg") && icons::load(p).is_none()).collect();
        assert!(theirs.is_empty(), "the toolkit's own: {theirs:?}");
    }

    #[test]
    fn the_app_icon_is_carried() {
        for icon in ["icon/app.png", "icon/app-large.png"] {
            assert!(Assets.load(icon).unwrap().is_some(), "{icon}");
        }
    }
}
