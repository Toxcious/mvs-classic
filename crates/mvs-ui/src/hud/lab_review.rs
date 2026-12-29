//! The Lab's live attempt counter and replay timeline.
use super::{
    custom_text::{analysis as words, playback, replay_speed},
    replay_ui::{Button, GOLD, ICE, INK, PAPER, Paint, Prompts, TRACK},
};
use crate::{Bundle, bundle::Rgba, element::ElementList, text::Fonts};

/// Whose names a pad's buttons go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadNames {
    Xbox,
    PlayStation,
}

pub enum Overlay {
    Ready,
    Recording,
    Saved {
        hits: usize,
        damage: f64,
        frames: u32,
        key: Option<&'static str>,
        /// L3 is free for the replay and a pad is in.
        pad_free: bool,
        /// Player 1's last device, or None for the keyboard.
        pad: Option<PadNames>,
        compact: bool,
    },
    Empty,
    Review(Timeline),
}

pub struct Timeline {
    pub number: usize,
    pub count: usize,
    pub hits: usize,
    pub damage: f32,
    pub lo: u32,
    pub hi: u32,
    pub first: u32,
    pub last: u32,
    pub cursor: u32,
    pub ticks: Vec<u32>,
    /// Player 1's last device, or None for the keyboard.
    pub pad: Option<PadNames>,
    pub slow: bool,
    pub playing: bool,
    pub failed: bool,
}

const TAG: Rgba = [0.006, 0.012, 0.03, 0.93];

pub fn draw(overlay: Overlay, size: [u32; 2], menu: &Bundle, fonts: &mut Fonts, list: &mut ElementList) {
    if size.contains(&0) {
        return;
    }
    let pad = match &overlay {
        Overlay::Saved { pad, .. } => *pad,
        Overlay::Review(t) => t.pad,
        _ => None,
    };
    let mut p = Paint::new(size, i32::MAX - 10_000, menu, fonts, list, pad);
    let center = p.w / 2.;
    match overlay {
        Overlay::Ready => notice(&mut p, "ui_icons_beaker", words::ANALYSIS_READY, words::START_ATTEMPT),
        Overlay::Empty => notice(&mut p, "ui_icons_warning", words::NO_ATTEMPT, words::LAND_HIT),
        Overlay::Recording => {
            p.strip(center - 85., 43., 170., 42., TAG);
            p.dot(center - 64., 64.);
            p.label(center + 14., 64., 0.5, 22., words::RECORDING, PAPER);
        }
        Overlay::Saved { hits, damage, frames, key, pad_free, pad, compact } => {
            // Prefer the last input device, falling back to the other when its shortcut is taken.
            let button =
                if pad_free && (pad.is_some() || key.is_none()) { Some(Button::Pad(10)) } else { key.map(Button::Key) };
            if !compact {
                summary(&mut p, hits, damage, frames);
            }
            prompt(&mut p, hits, compact, button);
        }
        Overlay::Review(t) => review(&mut p, &t),
    }
}

fn notice(p: &mut Paint<'_>, icon: &str, title: &str, hint: &str) {
    let x = p.w / 2.;
    let width = p.width(20., hint) + 82.;
    let left = x - (p.width(23., title) + 36.) / 2.;
    p.wings(x, 33., width, 70.);
    p.icon(left + 13.5, 56., 27., icon, [1.; 4]);
    p.label(left + 36., 56., 0., 23., title, ICE);
    p.label(x, 84., 0.5, 20., hint, PAPER);
}

// Keep the score between the two stock portraits. A second digit gets a wider middle
// column, then the numbers shrink to fit without moving the dividers any farther out.
fn summary(p: &mut Paint<'_>, hits: usize, damage: f64, frames: u32) {
    let x = p.w / 2.;
    let (width, divider, offset) = if hits < 10 { (484., 81., 141.) } else { (492., 88., 153.) };
    p.wings(x, 36., width, 59.);
    for side in [-1., 1.] {
        p.strip(x + side * divider - 1., 50., 2., 35., [0.64, 0.92, 1., 0.4]);
    }

    let number = hits.to_string();
    let label = words::hit_label(hits);
    let suffix = p.width(32., label) + 7.;
    let space = 2. * divider - 24. - suffix;
    let size = 61. * (space / p.number_width(61., &number)).min(1.);
    let half = (p.number_width(size, &number) + suffix) / 2.;
    p.outlined(x - half, 62., 0., size, &number, GOLD, 3., true);
    p.outlined(x + half, 64., 1., 32., label, PAPER, 2.5, false);

    for (cx, value, caption) in
        [(x - offset, format!("{damage:.1}"), words::DAMAGE), (x + offset, frames.to_string(), words::frames(frames))]
    {
        let size = 30. * (98. / p.number_width(30., &value)).min(1.);
        p.outlined(cx, 54., 0.5, size, &value, PAPER, 1.5, true);
        p.label(cx, 81., 0.5, 19., caption, [0.85, 1., 0.99, 0.85]);
    }
}

fn prompt(p: &mut Paint<'_>, hits: usize, compact: bool, button: Option<Button<'_>>) {
    let center = p.w / 2.;
    let size = 22.;
    let width = match button {
        Some(b) => (p.hint_width(size, b, playback::REPLAY) + 38.).max(138.),
        None => (p.width(18., words::KEYS_IN_USE) + 38.).max(198.),
    };
    let (x, y) = if compact {
        let count = words::hits(hits);
        let score = p.width(22., &count) + 38.;
        let left = center - (score + width) / 2.;
        p.strip(left, 43., score + width, 42., TAG);
        p.strip(left + score, 43., width, 42., [0.019, 0.038, 0.082, 1.]);
        p.label(left + score / 2., 64., 0.5, 22., &count, GOLD);
        (center + score / 2., 64.)
    } else {
        p.strip(center - width / 2., 99., width, 32., [0.005, 0.009, 0.024, 0.85]);
        (center, 115.)
    };
    match button {
        Some(b) => p.hint(x, y, 0.5, size, b, playback::REPLAY, PAPER),
        None => p.label(x, y, 0.5, 18., words::KEYS_IN_USE, PAPER),
    }
}

const RAIL_WIDTH: f64 = 1216.;

fn review(p: &mut Paint<'_>, t: &Timeline) {
    let left = (p.w - RAIL_WIDTH) / 2.;
    let right = left + RAIL_WIDTH;
    p.backdrop(251.);
    header(p, t, left, right);
    rail(p, t, left);
    p.rect(left, p.h - 67., RAIL_WIDTH, 1., [0.14, 0.25, 0.37, 0.34]);
    controls(p, left, right, t.pad.is_some(), t.failed);
}

fn header(p: &mut Paint<'_>, t: &Timeline, left: f64, right: f64) {
    let y = p.h - 187.;
    let (prev, next) = if t.pad.is_some() { (Button::Pad(4), Button::Pad(5)) } else { (Button::Up, Button::Down) };
    let attempt = t.number.to_string();
    let count = t.count.to_string();
    let x = left + p.hint_width(21., prev, "") + 10.;
    p.hint(left, y, 0., 21., prev, "", PAPER);
    p.label(x, y, 0., 23., words::ATTEMPT, PAPER);
    let x = x + p.width(23., words::ATTEMPT) + 9.;
    p.label(x, y, 0., 23., &attempt, PAPER);
    let of = x + p.width(23., &attempt) + 8.;
    p.label(of, y + 1., 0., 18., words::OF, [0.4, 0.54, 0.65, 1.]);
    let end = of + p.width(18., words::OF) + 8.;
    p.label(end, y, 0., 23., &count, PAPER);
    let arrow = end + p.width(23., &count) + 10.;
    p.hint(arrow, y, 0., 21., next, "", PAPER);

    if t.failed {
        p.label(p.w / 2., y, 0.5, 21., words::FAILED, GOLD);
    } else {
        let status = if t.playing { playback::PLAYING } else { playback::PAUSED };
        let speed = replay_speed(if t.slow { 0.25 } else { 1. });
        let width = p.width(23., status) + p.width(23., &speed) + 52.;
        p.status((p.w - width) / 2., y, !t.playing, status, &speed, 23.);
    }

    let damage = words::bot_damage(t.damage);
    let bot = right - p.number_width(26., &damage) - 9.;
    p.number(right, y, 1., 26., &damage, PAPER);
    p.label(bot, y, 1., 21., words::BOT, [0.62, 0.87, 1., 1.]);
    let hits = words::hits(t.hits);
    let x = bot - p.width(21., words::BOT) - 28.;
    let diamond = x - p.width(26., &hits) - 17.;
    p.diamond(diamond, y, GOLD);
    p.label(x, y, 1., 26., &hits, GOLD);
}

fn rail(p: &mut Paint<'_>, t: &Timeline, left: f64) {
    let y = p.h - 112.;
    let step = RAIL_WIDTH / f64::from((t.last - t.first).max(1));
    let pos = |tick: u32| left + step * f64::from(tick - t.first);
    let (start, end) = (pos(t.lo), pos(t.hi));
    p.rect(left - 3., y - 8., RAIL_WIDTH + 6., 16., INK);
    p.rect(left, y - 5., RAIL_WIDTH, 10., TRACK);
    p.rect(start, y - 5., (end - start).max(1.), 10., ICE);
    for x in [start, end] {
        p.rect(x - 2.5, y - 12., 5., 24., ICE);
    }

    // When trimming to a few frames, the two handles share a caption.
    let (lo, hi) = (t.lo - t.first, t.hi - t.first);
    let (a, b) = (lo.to_string(), hi.to_string());
    let gap = end - start - (p.width(18., &a) + p.width(18., &b)) / 2.;
    if gap < 8. {
        p.label((start + end) / 2., y + 24., 0.5, 18., &words::range(lo, hi), ICE);
    } else {
        p.label(start, y + 24., 0.5, 18., &a, ICE);
        p.label(end, y + 24., 0.5, 18., &b, ICE);
    }
    for &tick in &t.ticks {
        // Keep the other hits visible for trimming. Only gold marks count toward the selection.
        let color = if (t.lo..=t.hi).contains(&tick) { GOLD } else { [0.19, 0.29, 0.4, 1.] };
        p.diamond(pos(tick), y, color);
    }
    p.frame_marker(pos(t.cursor), y, words::FRAME, &(t.cursor - t.first).to_string());
}

fn controls(p: &mut Paint<'_>, left: f64, right: f64, pad: bool, failed: bool) {
    let command = |index, (key, label)| (if pad { Button::Pad(index) } else { Button::Key(key) }, label);
    let (back, name) = command(1, words::BACK);
    let y = p.h - 40.;
    if failed {
        // Only attempt switching and Back are available once playback diverges.
        p.hint(right, y, 1., 21., back, name, PAPER);
        return;
    }
    let watch =
        [command(0, words::PLAY), command(2, words::RESTART), command(3, words::FIRST), command(10, words::SPEED)];
    let trim = [
        (Button::Horizontal, words::STEP),
        command(6, words::SET_START),
        command(7, words::SET_END),
        command(11, words::RESET),
    ];
    p.commands(left, right, y, [&watch, &trim, &[(back, name)]], Prompts::Lab);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Element;

    #[test]
    fn the_controls_fit_the_rail_and_show_the_buttons() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no local store, skipping the review's hints");
            return;
        };
        let menu = Bundle::load(&store, "menu").unwrap();
        let mut fonts = Fonts::new(&store, &menu).unwrap();
        let textures = store.kind("texture").unwrap();
        for size in [[1280, 720], [1600, 900], [1920, 1080]] {
            let scale = f64::from(size[0]) / 1600.;
            for pad in [None, Some(PadNames::Xbox), Some(PadNames::PlayStation)] {
                let mut list = ElementList::default();
                let mut p = Paint::new(size, 0, &menu, &mut fonts, &mut list, pad);
                let left = (p.w - RAIL_WIDTH) / 2.;
                let right = left + RAIL_WIDTH;
                controls(&mut p, left, right, pad.is_some(), false);
                let mut labels = 0;
                let mut icons = 0;
                for item in &list.elements {
                    if let Element::Text(text) = &item.element {
                        let x = text.geometry.transform[4];
                        let end = x + text.geometry.size[0] * text.geometry.transform[0];
                        assert!(x >= left * scale - 1. && end <= right * scale + 1., "{pad:?} {size:?} {x}..{end}");
                        labels += 1;
                    } else if let Element::Box(b) = &item.element
                        && let Some(path) = &b.texture
                    {
                        assert!(textures.has(path), "{pad:?} {path}");
                        icons += 1;
                    }
                }
                assert!(labels >= 9);
                // Nine actions, with two pictures for the two directions of Step.
                assert_eq!(icons, if pad.is_some() { 10 } else { 0 });

                // A failed attempt can only be switched or closed. The switch is in the header.
                list.clear();
                let mut p = Paint::new(size, 0, &menu, &mut fonts, &mut list, pad);
                controls(&mut p, left, right, pad.is_some(), true);
                let labels = list.elements.iter().filter(|e| matches!(e.element, Element::Text(_))).count();
                assert_eq!(labels, if pad.is_some() { 1 } else { 2 });
            }
        }
    }
}
