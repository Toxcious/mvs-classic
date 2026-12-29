//! (the port's own) Saved replay controls. During a drag, one pin follows playback and a second
//! shows where the match will go on release. Long seeks show their progress in the speed tag.

use super::custom_text::{playback as words, replay_clock, replay_speed};
use super::lab_review::PadNames;
use super::replay_ui::{Button, GOLD, ICE, INK, PAPER, Paint, Prompts, TRACK, unit};
use crate::bundle::{Bundle, Rgba};
use crate::element::ElementList;
use crate::text::Fonts;

/// The scoreboard clock's look (`Hud::clock_style`), also used by the Gauntlet.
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
    /// The pointer's place on the timeline while it holds the knob (0 to 1).
    pub held: Option<f64>,
    /// The last pad used, or None for the keyboard.
    pub pad: Option<PadNames>,
    /// The match is no longer the one recorded (a replay of other match code).
    pub drifted: bool,
}

/// Room for the state and the duration at the ends of the rail, in a 1600 x 900 frame.
const MARGIN: f64 = 151.0;
const LEFT: f64 = MARGIN + 238.0;
const RIGHT: f64 = MARGIN + 118.0;

/// The painted track (x, y, w, h) in device pixels. A press at either end lands on that tick.
pub fn track(size: [u32; 2]) -> [f64; 4] {
    let u = unit(size);
    let [w, h] = size.map(f64::from);
    let x = (LEFT * u).round();
    [x, h - 90.0 * u, (w - x - (RIGHT * u).round()).max(1.0), 10.0 * u]
}

/// A press must land within the rail's 50-pixel band. Once held, a drag can go past either end or leave the band.
pub fn on_track(size: [u32; 2], x: f64, y: f64, clamped: bool) -> Option<f64> {
    let [tx, ty, tw, th] = track(size);
    let reach = 20.0 * unit(size);
    let f = (x - tx) / tw;
    if clamped {
        return Some(f.clamp(0.0, 1.0));
    }
    let inside = (0.0..=1.0).contains(&f) && y >= ty - reach && y <= ty + th + reach;
    inside.then_some(f)
}

fn clock(tick: u32) -> String {
    replay_clock(f64::from(tick) / 60.0)
}

fn status(p: &mut Paint<'_>, s: &BarState, y: f64, seeking: Option<f64>) {
    if s.held.is_some() {
        p.label(MARGIN, y, 0.0, 25.0, words::FROM, PAPER);
        let x = MARGIN + p.width(25.0, words::FROM) + 11.0;
        p.number(x, y, 0.0, 24.0, &clock(s.tick), PAPER);
    } else if let Some(progress) = seeking {
        p.label(MARGIN, y, 0.0, 25.0, words::SEEKING, GOLD);
        let x = MARGIN + p.width(25.0, words::SEEKING) + 11.0;
        p.rate(x, y, &words::progress(progress));
    } else if s.ended {
        p.rect(MARGIN, y - 9.0, 18.0, 18.0, GOLD);
        p.label(MARGIN + 29.0, y, 0.0, 25.0, words::END, GOLD);
    } else {
        let state = if s.paused { words::PAUSED } else { words::PLAYING };
        p.status(MARGIN, y, s.paused, state, &replay_speed(s.speed), 25.);
    }
    if !s.ended || s.held.is_some() {
        p.number(p.w - MARGIN, y, 1.0, 25.0, &clock(s.length), PAPER);
    }
}

fn timeline(p: &mut Paint<'_>, s: &BarState, [x, y, w, h]: [f64; 4]) {
    let played = f64::from(s.tick.min(s.length)) / f64::from(s.length.max(1));
    let at = x + w * played;
    let mid = y + h / 2.0;
    p.rect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, INK);
    p.rect(x, y, w, h, TRACK);
    p.rect(x, y, w * played, h, ICE);
    if let Some(f) = s.held {
        let to = x + w * f;
        // The stripes run between the pins in either direction.
        p.stripes(at, to, y, h);
        p.rect(at - 4.5, mid - 13.0, 9.0, 26.0, INK);
        p.rect(at - 2.5, mid - 11.0, 5.0, 22.0, PAPER);
        // The same nearest tick the seek will use on release.
        let time = replay_clock((f * f64::from(s.length)).round() / 60.0);
        p.time_marker(to, mid, &words::destination(&time), true);
    } else {
        p.time_marker(at, mid, &clock(s.tick), false);
    }
}

fn commands(p: &mut Paint<'_>, s: &BarState) {
    use Button::{DimLeft, DimPad, DimRight, Key, Left, Pad, Right, Vertical};
    let action = if s.ended {
        words::REPLAY
    } else if s.paused {
        words::RESUME
    } else {
        words::PAUSE
    };
    let (toggle, back, forward, hide, leave) = if s.pad.is_some() {
        (Pad(0), if s.tick == 0 { DimPad(4) } else { Pad(4) }, if s.ended { DimPad(5) } else { Pad(5) }, Pad(3), Pad(1))
    } else {
        (
            Key(words::SPACE),
            if s.tick == 0 { DimLeft } else { Left },
            if s.ended { DimRight } else { Right },
            Key(words::HIDE_KEY),
            Key(words::ESC),
        )
    };
    let right = p.w - 152.0;
    p.rect(152.0, p.h - 63.0, right - 152.0, 1.0, [0.30, 0.56, 0.80, 0.27]);
    p.commands(
        152.0,
        right,
        p.h - 35.5,
        [
            &[(toggle, action)],
            &[(back, words::BACK), (forward, words::FORWARD), (Vertical, words::SPEED)],
            &[(hide, words::HIDE), (leave, words::LEAVE)],
        ],
        Prompts::Match,
    );
}

/// Draw over the match, including its held frame while seeking. `seeking` is the fraction done on a long seek.
pub fn draw(
    size: [u32; 2],
    layer: i32,
    s: &BarState,
    seeking: Option<f64>,
    menu: &Bundle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    if size.contains(&0) {
        return;
    }
    let mut p = Paint::new(size, layer, menu, fonts, list, s.pad);
    p.backdrop(if s.drifted { 207.0 } else { 158.0 });
    if s.drifted {
        p.warning(p.w - 148.0, p.h - 158.5, words::DRIFTED);
    }
    let scale = unit(size);
    let rail = track(size).map(|v| v / scale);
    status(&mut p, s, rail[1] + rail[3] / 2.0, seeking);
    timeline(&mut p, s, rail);
    commands(&mut p, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_on_the_timeline_is_its_spot() {
        assert_eq!(track([1600, 900]), [389.0, 810.0, 942.0, 10.0]);
        assert_eq!(track([2100, 900]), [389.0, 810.0, 1442.0, 10.0]);
        let size = [1920, 1080];
        let [tx, ty, tw, th] = track(size);
        let y = ty + th / 2.0;
        assert_eq!(on_track(size, tx, y, false), Some(0.0));
        assert_eq!(on_track(size, tx + tw / 4.0, y, false), Some(0.25));
        assert_eq!(on_track(size, tx + tw, y + 15.0, false), Some(1.0), "within reach under it");
        assert_eq!(on_track(size, tx - 1.0, y, false), None, "past its start");
        assert_eq!(on_track(size, tx + 10.0, y - 40.0, false), None, "over it");
        assert_eq!(on_track(size, tx + 10.0, y + 60.0, false), None, "the controls below it");
        assert_eq!(on_track(size, tx - 50.0, 0.0, true), Some(0.0), "a held knob's drag");
        assert_eq!(on_track(size, tx + tw * 2.0, 0.0, true), Some(1.0));
    }
}
