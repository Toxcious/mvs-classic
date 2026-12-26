//! Lab attempt notification and replay timeline in the HUD's font.
use super::custom_text as words;
use crate::{
    bundle::Rgba,
    element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl},
    text::{FontInfo, Fonts},
};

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
        /// Player 1's last input came from a pad.
        using_pad: bool,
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
    /// The pad player 1's last input came from; None: the keyboard.
    pub pad: Option<PadNames>,
    pub slow: bool,
    pub playing: bool,
    pub failed: bool,
}
const INK: Rgba = [0.009, 0.017, 0.039, 0.96];
const BLUE: Rgba = [0.039, 0.084, 0.135, 1.];
const ICE: Rgba = [0.38, 1., 0.87, 1.];
const GOLD: Rgba = [1., 0.78, 0.07, 1.];
const PAPER: Rgba = [0.91, 0.98, 1., 1.];
struct Panel<'a> {
    scale: f64,
    width: f64,
    height: f64,
    list: &'a mut ElementList,
    fonts: &'a mut Fonts,
    z: i32,
}
impl Panel<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, tint: Rgba) {
        let s = self.scale;
        let geometry = PaintGeometry { size: [w * s, h * s], transform: [1., 0., 0., 1., x * s, y * s] };
        self.list.push(
            self.z,
            None,
            DrawEffects::NONE,
            Element::Box(BoxEl { geometry, tint, uv: [0., 0., 1., 1.], ..Default::default() }),
        );
        self.z += 1;
    }
    fn label(&mut self, x: f64, y: f64, sz: f64, text: &str, color: Rgba) {
        let info = FontInfo { typeface: "Title".into(), size: sz * self.scale, ..Default::default() };
        let m = self.fonts.measure(&info, text, 1.);
        let run = self.fonts.shape(&info, text, 1.);
        let geometry = PaintGeometry {
            size: [m.width, m.height],
            transform: [1., 0., 0., 1., x * self.scale, y * self.scale - m.height / 2.],
        };
        self.list.push(
            self.z,
            None,
            DrawEffects::NONE,
            Element::Text(TextEl { geometry, run, color, outline_color: [0.; 4], material: None }),
        );
        self.z += 1;
    }
    fn strip(&mut self, x: f64, y: f64, w: f64, h: f64, color: Rgba) {
        let s = self.scale;
        let geometry = PaintGeometry { size: [w * s, h * s], transform: [1., 0., -0.16, 1., x * s, y * s] };
        self.list.push(
            self.z,
            None,
            DrawEffects::NONE,
            Element::Box(BoxEl { geometry, tint: color, uv: [0., 0., 1., 1.], ..Default::default() }),
        );
        self.z += 1;
    }
    fn center(&mut self, x: f64, y: f64, sz: f64, text: &str, color: Rgba) {
        let info = FontInfo { typeface: "Title".into(), size: sz * self.scale, ..Default::default() };
        let width = self.fonts.measure(&info, text, 1.).width / self.scale;
        self.label(x - width / 2., y, sz, text, color);
    }
    fn review(&mut self, t: &Timeline) {
        let x = (self.width - 1220.) * 0.5;
        let y = self.height - 172.;
        self.rect(x, y, 1220., 150., INK);
        self.rect(x, y, 6., 150., ICE);
        self.label(x + 27., y + 26., 21., &words::review_title(t.number, t.count), ICE);
        self.label(x + 371., y + 26., 17., &words::review_status(t), if t.failed { GOLD } else { PAPER });
        let pos = |n: u32| x + 28. + 1164. * f64::from(n - t.first) / f64::from((t.last - t.first).max(1));
        self.rect(x + 28., y + 58., 1164., 10., BLUE);
        self.rect(pos(t.lo), y + 58., (pos(t.hi) - pos(t.lo)).max(2.), 10., ICE);
        for &n in &[t.lo, t.hi] {
            self.rect(pos(n) - 2., y + 52., 4., 22., ICE)
        }
        for &n in &t.ticks {
            self.rect(pos(n) - 4., y + 54., 8., 18., GOLD)
        }
        self.rect(pos(t.cursor) - 2., y + 46., 4., 33., PAPER);
        self.label(x + 1034., y + 26., 16., &words::review_damage(t.damage), GOLD);
        let hints = match t.pad {
            None => words::KEY_REVIEW,
            Some(PadNames::Xbox) => words::PAD_REVIEW,
            Some(PadNames::PlayStation) => words::PS_REVIEW,
        };
        for (i, s) in hints.iter().enumerate() {
            self.label(x + 27., y + 99. + i as f64 * 28., 15., s, if i == 0 { PAPER } else { ICE })
        }
    }
}
pub fn draw(overlay: Overlay, size: [u32; 2], fonts: &mut Fonts, list: &mut ElementList) {
    let [w, h] = size.map(f64::from);
    let scale = (w / 1600.).min(h / 900.).max(0.1);
    let mut p = Panel { scale, width: w / scale, height: h / scale, list, fonts, z: i32::MAX - 1000 };
    if let Overlay::Review(t) = overlay {
        return p.review(&t);
    }
    let x = p.width * 0.5;
    match overlay {
        Overlay::Saved { hits, damage, frames, key, pad_free, using_pad, compact } => {
            let hint = words::replay_hint(key, pad_free, using_pad);
            let count = words::attempt_saved(hits);
            if compact {
                p.strip(x - 144., 43., 294., 42., INK);
                p.strip(x - 144., 43., 5., 42., ICE);
                p.center(x - 85., 64., 15., &count, ICE);
                p.center(x + 49., 64., 14., &hint, PAPER);
            } else {
                p.strip(x - 231., 37., 470., 52., INK);
                p.strip(x - 231., 37., 121., 52., ICE);
                p.center(x - 175., 63., 19., &count, INK);
                p.center(x - 30., 63., 18., &words::attempt_damage(damage), PAPER);
                p.rect(x + 46., 48., 2., 30., BLUE);
                p.center(x + 139., 63., 17., &words::attempt_frames(frames), ICE);
                p.strip(x - 105., 92., 216., 38., INK);
                p.center(x, 111., 15., &hint, PAPER);
            }
        }
        Overlay::Ready => {
            p.strip(x - 226., 34., 464., 68., INK);
            p.center(x, 54., 17., words::ANALYSIS_READY, ICE);
            p.center(x, 83., 15., words::START_ATTEMPT, PAPER);
        }
        Overlay::Recording => {
            p.strip(x - 83., 43., 172., 42., INK);
            p.strip(x - 83., 43., 5., 42., ICE);
            p.center(x, 64., 15., words::RECORDING, ICE);
        }
        Overlay::Empty => {
            p.strip(x - 193., 34., 400., 68., INK);
            p.center(x, 54., 17., words::NO_ATTEMPT, ICE);
            p.center(x, 83., 14., words::LAND_HIT, PAPER);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_lines_fit_the_panel() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no local store, skipping the review's hints");
            return;
        };
        let bundle = crate::Bundle::load(&store, "menu").unwrap();
        let mut fonts = Fonts::new(&store, &bundle).unwrap();
        let info = FontInfo { typeface: "Title".into(), size: 15., ..Default::default() };
        for line in words::KEY_REVIEW.iter().chain(&words::PAD_REVIEW).chain(&words::PS_REVIEW) {
            let w = fonts.measure(&info, line, 1.).width;
            assert!(w <= 1220. - 2. * 27., "{w}: {line}");
        }
    }
}
