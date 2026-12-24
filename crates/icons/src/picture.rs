//! A file's icon, sharp at any size: drawn from its SVG at the pixels it
//! takes on the screen it is on.
//!
//! gpui draws an SVG given to `img` once, at twice the size the file says it
//! is, and stretches that. An icon of 16 points shown at 22 was 32 pixels
//! drawn over 44, and soft.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, DevicePixels, Img, ImageSource, Pixels, RenderImage, SharedString, Styled as _, SvgSize, Window, img, size};

thread_local! {
    /// Each icon drawn so far, by its asset path and its side in pixels.
    /// There are as many as the files met, and each is a few kilobytes.
    static DRAWN: RefCell<HashMap<(SharedString, i32), Option<Arc<RenderImage>>>> = RefCell::new(HashMap::new());
}

/// The icon at an asset path, `side` across.
pub fn icon(path: impl Into<SharedString>, side: Pixels) -> Img {
    let path = path.into();
    let source = ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| drawn(&path, pixels(side, window.scale_factor()), cx).map(Ok)));
    img(source).size(side)
}

/// How many pixels a side takes on a screen of this scale.
fn pixels(side: Pixels, scale: f32) -> i32 {
    (f32::from(side) * scale).round().max(1.) as i32
}

fn drawn(path: &SharedString, side: i32, cx: &App) -> Option<Arc<RenderImage>> {
    let key = (path.clone(), side);
    if let Some(had) = DRAWN.with_borrow(|d| d.get(&key).cloned()) {
        return had;
    }
    let renderer = cx.svg_renderer();
    let image = cx.asset_source().load(path).ok().flatten().and_then(|bytes| renderer.parse_svg(&bytes).ok()).and_then(|svg| renderer.render_parsed(&svg, SvgSize::Size(size(DevicePixels(side), DevicePixels(side)))).ok());
    DRAWN.with_borrow_mut(|d| d.insert(key, image.clone()));
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    /// An icon has a pixel for every pixel it takes, whatever the screen.
    #[test]
    fn an_icon_is_drawn_at_the_pixels_it_takes() {
        assert_eq!((pixels(px(22.), 2.), pixels(px(14.), 1.), pixels(px(18.), 1.5)), (44, 14, 27));
    }
}
