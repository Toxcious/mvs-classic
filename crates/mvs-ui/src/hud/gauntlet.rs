//! (the port's own) A Gauntlet run's HUD: the wave and the quota's counter in the scoreboard's label, the run's clock in
//! its clock, and a plain line under the clock with the player's level, XP and gold. The full HUD (the XP bar, the
//! build strip, the event card) is a later slice. Also the drawing helpers the draft's overlay shares
//! (`menu::gauntlet`): a plate, a line of text in the scoreboard clock's typeface.

use super::replay_bar::BarStyle;
use crate::bundle::Rgba;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

/// A Gauntlet run as the HUD reads it each frame (`Hud::set_gauntlet`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GauntletHud {
    pub wave: u32,
    pub waves: u32,
    /// The ring-outs this wave and the count that clears it.
    pub rung_out: u32,
    pub quota: u32,
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub gold: u32,
    /// The picks banked for the next intermission.
    pub picks: u32,
    /// The run's clock, seconds.
    pub seconds: f64,
}

/// The scoreboard's counter: the wave, then the wave's quota.
pub fn counter(h: &GauntletHud) -> String {
    super::custom_text::gauntlet_counter(h.wave, h.waves, h.rung_out.min(h.quota), h.quota)
}

/// The line under the clock: level, XP toward the next, gold, and the picks banked when there are some.
pub fn line(h: &GauntletHud) -> String {
    super::custom_text::gauntlet_line(h.level, h.xp, h.xp_next, h.gold, h.picks)
}

/// One u: a pixel of a 1280 x 720 screen.
pub fn unit(size: [u32; 2]) -> f64 {
    (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0)
}

/// A filled rectangle (x, y, w, h) in device pixels.
pub fn rect(list: &mut ElementList, layer: i32, r: [f64; 4], tint: Rgba) {
    let geometry = PaintGeometry { size: [r[2], r[3]], transform: [1.0, 0.0, 0.0, 1.0, r[0], r[1]] };
    let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// A frame of `w` pixels around `r`, as four plates.
pub fn frame(list: &mut ElementList, layer: i32, r: [f64; 4], w: f64, tint: Rgba) {
    rect(list, layer, [r[0], r[1], r[2], w], tint);
    rect(list, layer, [r[0], r[1] + r[3] - w, r[2], w], tint);
    rect(list, layer, [r[0], r[1] + w, w, r[3] - 2.0 * w], tint);
    rect(list, layer, [r[0] + r[2] - w, r[1] + w, w, r[3] - 2.0 * w], tint);
}

/// A line of `size` pixels with its left (`align` 0), centre (0.5) or right (1) at `at.0` and its middle at `at.1`,
/// in the style's typeface; `color` over the style's.
#[allow(clippy::too_many_arguments)]
pub fn text(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    at: [f64; 2],
    align: f64,
    size: f64,
    s: &str,
    color: Rgba,
) {
    if s.is_empty() {
        return;
    }
    let info = FontInfo { typeface: style.typeface.clone(), size, outline: style.outline, ..FontInfo::default() };
    let m = fonts.measure(&info, s, 1.0);
    let run = fonts.shape(&info, s, 1.0);
    let geometry = PaintGeometry {
        size: [m.width, m.height],
        transform: [1.0, 0.0, 0.0, 1.0, at[0] - m.width * align, at[1] - m.height / 2.0],
    };
    let mut outline_color = style.outline_color;
    outline_color[3] *= color[3];
    let el = TextEl { geometry, run, color, outline_color, material: None };
    list.push(layer, None, DrawEffects::NONE, Element::Text(el));
}

/// The line of level, XP and gold under the clock (`clock`: the clock's rectangle in device pixels, if shown), or at
/// the top middle of a canvas of `size` while the scoreboard is not shown.
pub fn draw_line(
    h: &GauntletHud,
    clock: Option<[f64; 4]>,
    size: [u32; 2],
    layer: i32,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let u = unit(size);
    let at = match clock {
        Some(r) => [r[0] + r[2] / 2.0, r[1] + r[3] + 22.0 * u],
        None => [f64::from(size[0]) / 2.0, 120.0 * u],
    };
    text(list, fonts, layer, style, at, 0.5, 17.0 * u, &line(h), style.color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> GauntletHud {
        GauntletHud {
            wave: 3,
            waves: 10,
            rung_out: 2,
            quota: 7,
            level: 2,
            xp: 4,
            xp_next: 7,
            gold: 35,
            picks: 0,
            seconds: 61.0,
        }
    }

    #[test]
    fn the_counter_and_the_line_read_the_run() {
        assert_eq!(counter(&run()), "WAVE 3 / 10  RING-OUTS 2 / 7");
        assert_eq!(line(&run()), "LV 2  XP 4 / 7  GOLD 35");
        assert_eq!(line(&GauntletHud { picks: 2, ..run() }), "LV 2  XP 4 / 7  GOLD 35  PICKS 2");
        // (a count past the quota while the wave ends is shown as the quota)
        assert_eq!(counter(&GauntletHud { rung_out: 9, ..run() }), "WAVE 3 / 10  RING-OUTS 7 / 7");
    }
}
