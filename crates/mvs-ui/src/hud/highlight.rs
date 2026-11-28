//! (the port's own) What the match's end shows over the re-run of a highlight: the KO cam's corner tag, its skip
//! hint and the play of the match's card. The beta has no replay of a match, so no widget of the build holds them:
//! they are drawn here over the HUD, in the style of the other custom pieces (`away`, `catch_up`). Pure draws: the
//! caller passes the seconds since the piece started for its ease-in; nothing is kept between frames.

use super::custom_text::{KO_CAM, PLAY_OF_THE_MATCH, ko_cam_skip};
use crate::bundle::Rgba;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

/// Seconds a piece takes to ease in.
const EASE_IN: f64 = 0.3;

/// A 0 to 1 ease-out of `t` seconds into the piece.
fn ease(t: f64) -> f64 {
    let x = (t / EASE_IN).clamp(0.0, 1.0);
    1.0 - (1.0 - x) * (1.0 - x)
}

/// One u is a pixel of a 1280 x 720 screen.
fn unit(size: [u32; 2]) -> f64 {
    (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0)
}

fn rect(list: &mut ElementList, layer: i32, r: [f64; 4], tint: Rgba) {
    let geometry = PaintGeometry { size: [r[2], r[3]], transform: [1.0, 0.0, 0.0, 1.0, r[0], r[1]] };
    let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// Text of `size` px centred on (`cx`, `cy`).
fn text(list: &mut ElementList, fonts: &mut Fonts, layer: i32, c: [f64; 2], size: f64, s: &str, color: Rgba) {
    let info = FontInfo { size, ..FontInfo::default() };
    let m = fonts.measure(&info, s, 1.0);
    let run = fonts.shape(&info, s, 1.0);
    let geometry = PaintGeometry {
        size: [m.width, m.height],
        transform: [1.0, 0.0, 0.0, 1.0, c[0] - m.width / 2.0, c[1] - m.height / 2.0],
    };
    let el = TextEl { geometry, run, color, outline_color: [0.0, 0.0, 0.0, 0.0], material: None };
    list.push(layer, None, DrawEffects::NONE, Element::Text(el));
}

/// The "KO CAM" tag in the screen's upper left corner on `layer` (its text on the next); `t` is the seconds since the
/// re-run started: the tag slides in from the left edge.
pub fn draw_ko_cam_tag(size: [u32; 2], layer: i32, t: f64, fonts: &mut Fonts, list: &mut ElementList) {
    let (u, e) = (unit(size), ease(t));
    let (w, h) = (130.0 * u, 34.0 * u);
    let x = 28.0 * u - (1.0 - e) * (w + 28.0 * u);
    let y = 28.0 * u;
    rect(list, layer, [x, y, w, h], [0.04, 0.05, 0.12, 0.75 * e]);
    // (an accent bar on the tag's left edge)
    rect(list, layer, [x, y, 5.0 * u, h], [0.95, 0.25, 0.2, e]);
    text(list, fonts, layer + 1, [x + w / 2.0 + 2.0 * u, y + h / 2.0], 20.0 * u, KO_CAM, [1.0, 1.0, 1.0, e]);
}

/// The skip hint at the screen's bottom centre on `layer` (its text on the next); `button` is the name of the
/// device's button (None: "any button"); `t` is the seconds since the re-run started: the hint fades in.
pub fn draw_skip_hint(
    size: [u32; 2],
    layer: i32,
    t: f64,
    button: Option<&str>,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let (u, e) = (unit(size), ease(t));
    let line = ko_cam_skip(button);
    let (w, h) = (300.0 * u, 34.0 * u);
    let (cx, cy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) - 54.0 * u);
    rect(list, layer, [cx - w / 2.0, cy - h / 2.0, w, h], [0.04, 0.05, 0.12, 0.6 * e]);
    text(list, fonts, layer + 1, [cx, cy], 17.0 * u, &line, [1.0, 1.0, 1.0, 0.9 * e]);
}

/// The play of the match's card on `layer` (its text on the next): the label over the player's `name`, across the
/// screen's lower third; `t` is the seconds since the card started: it rises and fades in.
pub fn draw_play_card(size: [u32; 2], layer: i32, t: f64, name: &str, fonts: &mut Fonts, list: &mut ElementList) {
    let (u, e) = (unit(size), ease(t));
    let (w, h) = (460.0 * u, 92.0 * u);
    let (cx, cy) = (f64::from(size[0]) / 2.0, f64::from(size[1]) * 0.78 + (1.0 - e) * 24.0 * u);
    rect(list, layer, [cx - w / 2.0, cy - h / 2.0, w, h], [0.04, 0.05, 0.12, 0.8 * e]);
    rect(list, layer, [cx - w / 2.0, cy - h / 2.0, w, 4.0 * u], [0.95, 0.75, 0.2, e]);
    text(list, fonts, layer + 1, [cx, cy - 20.0 * u], 18.0 * u, PLAY_OF_THE_MATCH, [0.95, 0.75, 0.2, e]);
    text(list, fonts, layer + 1, [cx, cy + 16.0 * u], 30.0 * u, name, [1.0, 1.0, 1.0, e]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ease_runs_from_zero_to_one() {
        assert_eq!(ease(-1.0), 0.0);
        assert!(ease(0.1) > 0.0 && ease(0.1) < 1.0);
        assert_eq!(ease(5.0), 1.0);
    }
}
