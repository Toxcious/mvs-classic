//! (the port's own) What a spectator that joined an online match under way shows while its game steps the match
//! from its start up to the players: a cover over the whole screen with how far it has come. The beta's spectators
//! join at the match's start, so it has no widget for this: it is drawn here over the HUD's place.

use super::custom_text::catching_up;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

/// Draws the cover on `layer` (its text on the next) over a canvas of `size` device pixels, `progress` 0 to 1.
pub fn draw(size: [u32; 2], layer: i32, progress: f64, fonts: &mut Fonts, list: &mut ElementList) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 ..= 100")]
    let percent = (progress.clamp(0.0, 1.0) * 100.0).floor() as u32;
    draw_line(size, layer, &catching_up(percent), progress, fonts, list);
}

/// The cover with `line` over its bar (a replay's seek draws it too).
pub fn draw_line(size: [u32; 2], layer: i32, line: &str, progress: f64, fonts: &mut Fonts, list: &mut ElementList) {
    let geometry = PaintGeometry { size: size.map(f64::from), transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    let el = BoxEl { geometry, tint: [0.02, 0.03, 0.08, 1.0], uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
    // (one u is a pixel of a 1280 x 720 screen)
    let u = (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0);
    let info = FontInfo { size: 26.0 * u, ..FontInfo::default() };
    let m = fonts.measure(&info, line, 1.0);
    let run = fonts.shape(&info, line, 1.0);
    let (cx, cy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) / 2.0);
    let geometry = PaintGeometry {
        size: [m.width, m.height],
        transform: [1.0, 0.0, 0.0, 1.0, cx - m.width / 2.0, cy - m.height / 2.0],
    };
    let el = TextEl { geometry, run, color: [1.0, 1.0, 1.0, 1.0], outline_color: [0.0, 0.0, 0.0, 0.0], material: None };
    list.push(layer + 1, None, DrawEffects::NONE, Element::Text(el));
    // (a bar under the line: its share filled)
    let (w, h) = (360.0 * u, 6.0 * u);
    let (x, y) = (cx - w / 2.0, cy + m.height / 2.0 + 18.0 * u);
    let bar = |list: &mut ElementList, l: i32, width: f64, tint| {
        let geometry = PaintGeometry { size: [width, h], transform: [1.0, 0.0, 0.0, 1.0, x, y] };
        let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
        list.push(l, None, DrawEffects::NONE, Element::Box(el));
    };
    bar(list, layer + 1, w, [1.0, 1.0, 1.0, 0.15]);
    bar(list, layer + 2, w * progress.clamp(0.0, 1.0), [1.0, 1.0, 1.0, 0.9]);
}
