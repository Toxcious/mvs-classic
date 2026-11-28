//! (the port's own) A replay's controls bar along the bottom of the screen: the state (the speed, or held, or at the
//! end), the clock of the spot played and the replay's length, the timeline with its played part and a knob at the
//! spot (a press on it seeks there), the controls' keys or a pad's buttons under it, and a note once the match is
//! no longer the one recorded. The beta has no replays, so
//! the bar is made here by hand, in the scoreboard clock's typeface and colours on the plates of the port's other HUD
//! overlays.

use super::custom_text::{
    REPLAY_DRIFTED, REPLAY_ENDED, REPLAY_KEYS, REPLAY_PAD, REPLAY_PAUSED, replay_clock, replay_seeking, replay_speed,
};
use crate::bundle::Rgba;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

/// The scoreboard clock's look the bar's words take (`Hud::clock_style`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarStyle {
    pub typeface: String,
    pub color: Rgba,
    pub outline: f64,
    pub outline_color: Rgba,
}

/// The playback as the bar shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarState {
    /// The ticks played and the replay's length, 60 a second.
    pub tick: u32,
    pub length: u32,
    pub paused: bool,
    pub ended: bool,
    pub speed: f64,
    /// The pointer's place on the timeline while it holds the knob (0 to 1): the knob and the clock show it.
    pub held: Option<f64>,
    /// A pad was the last used: its buttons are shown, not the keys.
    pub pad: bool,
    /// The match is no longer the one recorded (a replay of other match code): the note is shown.
    pub drifted: bool,
}

/// The bar's plate, its timeline and its knob, the sizes in pixels of a 1280 x 720 screen.
const PLATE_H: f64 = 74.0;
const MARGIN: f64 = 118.0;
const TRACK_H: f64 = 6.0;
const TRACK_FROM_BOTTOM: f64 = 42.0;
const KNOB: [f64; 2] = [6.0, 18.0];
/// How far above and below the track a press still takes it.
const REACH: f64 = 14.0;
const PLATE: Rgba = [0.04, 0.05, 0.12, 0.75];
/// A long seek's plate: its size, and its gap over the bar's plate.
const SEEK_PLATE: [f64; 2] = [220.0, 44.0];
const SEEK_GAP: f64 = 10.0;
const GROUND: Rgba = [1.0, 1.0, 1.0, 0.15];

/// One u: a pixel of a 1280 x 720 screen.
fn unit(size: [u32; 2]) -> f64 {
    (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0)
}

/// The timeline's track (x, y, w, h) on a canvas of `size` device pixels.
pub fn track(size: [u32; 2]) -> [f64; 4] {
    let u = unit(size);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    [MARGIN * u, h - TRACK_FROM_BOTTOM * u - TRACK_H * u / 2.0, (w - 2.0 * MARGIN * u).max(1.0), TRACK_H * u]
}

/// Where on the timeline (0 to 1) a press at `x`, `y` lands; None off it. `clamped`: a held knob's drag, whose height
/// and ends do not count.
pub fn on_track(size: [u32; 2], x: f64, y: f64, clamped: bool) -> Option<f64> {
    let [tx, ty, tw, th] = track(size);
    let reach = REACH * unit(size);
    let f = (x - tx) / tw;
    if clamped {
        return Some(f.clamp(0.0, 1.0));
    }
    let inside = (0.0..=1.0).contains(&f) && y >= ty - reach && y <= ty + th + reach;
    inside.then_some(f)
}

fn rect(list: &mut ElementList, layer: i32, r: [f64; 4], tint: Rgba) {
    let geometry = PaintGeometry { size: [r[2], r[3]], transform: [1.0, 0.0, 0.0, 1.0, r[0], r[1]] };
    let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// A line of `size` with its left (`align` 0), centre (0.5) or right (1) at `x` and its middle at `y`.
#[allow(clippy::too_many_arguments)]
fn text(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    at: [f64; 2],
    align: f64,
    size: f64,
    s: &str,
    alpha: f64,
) {
    let info = FontInfo { typeface: style.typeface.clone(), size, outline: style.outline, ..FontInfo::default() };
    let m = fonts.measure(&info, s, 1.0);
    let run = fonts.shape(&info, s, 1.0);
    let geometry = PaintGeometry {
        size: [m.width, m.height],
        transform: [1.0, 0.0, 0.0, 1.0, at[0] - m.width * align, at[1] - m.height / 2.0],
    };
    let mut color = style.color;
    color[3] *= alpha;
    let mut outline_color = style.outline_color;
    outline_color[3] *= alpha;
    let el = TextEl { geometry, run, color, outline_color, material: None };
    list.push(layer, None, DrawEffects::NONE, Element::Text(el));
}

/// The ticks as seconds.
fn seconds(ticks: u32) -> f64 {
    f64::from(ticks) / 60.0
}

/// Draws the bar on `layer` (its parts on the next two) over a canvas of `size` device pixels.
pub fn draw(size: [u32; 2], layer: i32, s: &BarState, style: &BarStyle, fonts: &mut Fonts, list: &mut ElementList) {
    let u = unit(size);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    rect(list, layer, [0.0, h - PLATE_H * u, w, PLATE_H * u], PLATE);
    let [tx, ty, tw, th] = track(size);
    let played = if s.length == 0 { 0.0 } else { (f64::from(s.tick) / f64::from(s.length)).clamp(0.0, 1.0) };
    let at = s.held.unwrap_or(played);
    rect(list, layer + 1, [tx, ty, tw, th], GROUND);
    rect(list, layer + 1, [tx, ty, tw * played, th], style.color);
    let (kw, kh) = (KNOB[0] * u, KNOB[1] * u);
    rect(list, layer + 2, [tx + tw * at - kw / 2.0, ty + th / 2.0 - kh / 2.0, kw, kh], style.color);
    // (the clock of the spot, or of the held knob's; the length; the state over the clock)
    let mid = ty + th / 2.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 ..= the length")]
    let shown = s.held.map_or(s.tick, |f| (f * f64::from(s.length)).round() as u32);
    text(list, fonts, layer + 2, style, [tx - 14.0 * u, mid], 1.0, 17.0 * u, &replay_clock(seconds(shown)), 1.0);
    text(
        list,
        fonts,
        layer + 2,
        style,
        [tx + tw + 14.0 * u, mid],
        0.0,
        17.0 * u,
        &replay_clock(seconds(s.length)),
        1.0,
    );
    let state = if s.ended {
        REPLAY_ENDED.to_owned()
    } else if s.paused {
        REPLAY_PAUSED.to_owned()
    } else {
        replay_speed(s.speed)
    };
    text(list, fonts, layer + 2, style, [tx, mid - 20.0 * u], 0.0, 14.0 * u, &state, 1.0);
    if s.drifted {
        text(list, fonts, layer + 2, style, [tx + tw, mid - 20.0 * u], 1.0, 12.0 * u, REPLAY_DRIFTED, 0.7);
    }
    let keys = if s.pad { REPLAY_PAD } else { REPLAY_KEYS };
    text(list, fonts, layer + 2, style, [w / 2.0, mid + 22.0 * u], 0.5, 11.0 * u, keys, 0.7);
}

/// A long seek's plate over the held picture, above the bar's place: how far the match has stepped to its spot,
/// `progress` 0 to 1, on `layer` and the next two.
pub fn draw_seeking(
    size: [u32; 2],
    layer: i32,
    progress: f64,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let progress = progress.clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 ..= 100")]
    let percent = (progress * 100.0).floor() as u32;
    let u = unit(size);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let (pw, ph) = (SEEK_PLATE[0] * u, SEEK_PLATE[1] * u);
    let (x, y) = ((w - pw) / 2.0, h - (PLATE_H + SEEK_GAP) * u - ph);
    rect(list, layer, [x, y, pw, ph], PLATE);
    text(list, fonts, layer + 1, style, [w / 2.0, y + 15.0 * u], 0.5, 14.0 * u, &replay_seeking(percent), 1.0);
    let (bw, bh) = (pw - 28.0 * u, 4.0 * u);
    let (bx, by) = ((w - bw) / 2.0, y + ph - 12.0 * u);
    rect(list, layer + 1, [bx, by, bw, bh], GROUND);
    rect(list, layer + 2, [bx, by, bw * progress, bh], style.color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_on_the_timeline_is_its_spot() {
        let size = [1920, 1080];
        let [tx, ty, tw, th] = track(size);
        let y = ty + th / 2.0;
        assert_eq!(on_track(size, tx, y, false), Some(0.0));
        assert_eq!(on_track(size, tx + tw / 4.0, y, false), Some(0.25));
        assert_eq!(on_track(size, tx + tw, y + 15.0, false), Some(1.0), "within reach under it");
        assert_eq!(on_track(size, tx - 1.0, y, false), None, "past its start");
        assert_eq!(on_track(size, tx + 10.0, y - 40.0, false), None, "over it");
        assert_eq!(on_track(size, tx - 50.0, 0.0, true), Some(0.0), "a held knob's drag");
        assert_eq!(on_track(size, tx + tw * 2.0, 0.0, true), Some(1.0));
    }
}
