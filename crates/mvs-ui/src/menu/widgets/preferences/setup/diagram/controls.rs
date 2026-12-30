//! Movable stick caps, digital buttons and analogue gauges.
use super::{Model, Preview, Style, art::*};

impl Preview<'_> {
    pub(super) fn shoulder(&mut self, i: usize, x: f64) {
        // Keep both rows visible above the case. The gauge shows travel before the button threshold.
        let level = self.look.target.map_or(self.look.axes[i + 4], |t| if t == 6 + i { 1. } else { 0. }).clamp(0., 1.);
        let tx = x + if i == 0 { -24. } else { 24. };
        self.art.plate([tx, 5.], [60., 5.], 2., RIM, DARK);
        let width = 60. * f64::from(level);
        if width > 0. {
            self.art.plate([tx - 30. + width / 2., 5.], [width, 5.], 0., MINT, MINT);
        }
        for (index, u) in [(6 + i, tx), (4 + i, 2. * x - tx)] {
            let held = self.down(index);
            let col = if held { YELLOW } else { RIM };
            self.art.plate([u, 30.], [46., 33.], 9., col, if held { YELLOW } else { DARK });
            self.legends[index] = Some(([u, 26.], 35., if held { INK } else { LIGHT }));
        }
    }

    pub(super) fn small(&mut self, i: usize, [x, y]: Point) {
        let pressed = self.down(i);
        let tint = if pressed { INK } else { LIGHT };
        self.art.disc([x, y], 13., INK, RIM);
        self.art.disc([x, y], 11., if pressed { YELLOW } else { DARK }, if pressed { YELLOW } else { INK });
        let menu = i == 9;
        if matches!(self.look.style, Style::Nintendo | Style::NintendoLetters) || !menu {
            self.art.line([x - 6., y], [x + 6., y], 3., tint);
            if menu && (self.look.model != Model::JoyLeft || self.look.target.is_some()) {
                self.art.line([x, y - 6.], [x, y + 6.], 3., tint);
            }
        } else {
            for dy in [-4., 0., 4.] {
                self.art.line([x - 5., y + dy], [x + 5., y + dy], 2., tint);
            }
        }
    }

    pub(super) fn stick(&mut self, i: usize, [x, y]: Point) {
        let [dx, dy] = match self.look.target {
            Some(step) if step == 16 + 2 * i => [1., 0.],
            Some(step) if step == 17 + 2 * i => [0., -1.],
            Some(_) => [0., 0.],
            None => [self.look.axes[2 * i], self.look.axes[2 * i + 1]],
        };
        let travel = 12. / f64::from(dx.hypot(dy).max(1.));
        let p = [x + travel * f64::from(dx), y - travel * f64::from(dy)];
        let pressed = self.down(10 + i);
        let target = self.look.target.is_some() && (dx != 0. || dy != 0.);
        let ring = if target || pressed { YELLOW } else { MINT };
        self.art.disc([x, y], 37., INK, INK);
        self.art.disc([x, y], 33., ring, ring);
        self.art.disc([x, y], 29., INK, DARK);
        self.art.disc(p, 24., INK, INK);
        if pressed {
            self.art.disc(p, 21., YELLOW, 0xee8f06);
        } else {
            self.art.disc(p, 21., RIM, 0x242b48);
            self.art.disc(p, 17., 0x29304c, 0x404c71);
        }
    }

    pub(super) fn dpad(&mut self, [x, y]: Point, pair: bool) {
        if !pair {
            for size in [[68., 26.], [26., 68.]] {
                self.art.plate([x, y], size, 5., INK, INK);
            }
            for size in [[61., 19.], [19., 61.]] {
                self.art.plate([x, y], size, 3., 0x505c7f, 0x414d6c);
            }
        }
        for (i, [a, b]) in [[0., -1.], [0., 1.], [-1., 0.], [1., 0.]].into_iter().enumerate() {
            let sideways = self.look.model == Model::JoyLeft && self.look.target.is_none();
            let pressed = self.down(if sideways { [3, 0, 2, 1][i] } else { 12 + i });
            let d = if pair { 25. } else { 20. };
            let p = [x + a * d, y + b * d];
            if pair {
                self.art.disc(p, 14., INK, INK);
                self.art.disc(p, 12., if pressed { YELLOW } else { 0x495576 }, if pressed { YELLOW } else { DARK });
            } else if pressed {
                self.art.plate(p, [20., 20.], 3., YELLOW, YELLOW);
            }
            let tint = if pressed { INK } else { LIGHT };
            for s in [-1., 1.] {
                self.art.line(
                    [p[0] + 3. * a, p[1] + 3. * b],
                    [p[0] - 2. * a + s * 5. * b, p[1] - 2. * b + s * 5. * a],
                    2.,
                    tint,
                );
            }
        }
    }

    pub(super) fn face(&mut self, [x, y]: Point) {
        let ps = matches!(self.look.style, Style::Ps4 | Style::Ps5 | Style::Ps4Back | Style::Ps5Back);
        let xbox = matches!(self.look.model, Model::Xbox | Model::Xbox360) && self.look.style == Style::Xbox;
        for (i, [dx, dy]) in [[0., 31.], [31., 0.], [-31., 0.], [0., -31.]].into_iter().enumerate() {
            let (u, v) = (x + dx, y + dy);
            let pressed = self.down(i);
            let symbol = self.look.letters.map_or(i, |l| l[i]);
            let tint = if pressed {
                INK
            } else if xbox {
                [0x90ee74, 0xff7064, 0x65baff, 0xffdf55][i]
            } else if ps && self.look.model == Model::Ps4 {
                [0x7dc7ff, 0xff818e, 0xffa4de, 0x65f4c6][i]
            } else {
                LIGHT
            };
            self.art.disc([u, v], 20., INK, INK);
            self.art.disc(
                [u, v],
                17.,
                if pressed { YELLOW } else { 0x3c4866 },
                if pressed { 0xffae0c } else { 0x14182b },
            );
            if !ps {
                self.legends[i] = Some(([u, v], 25., tint));
                continue;
            }
            let mut line = |a: f64, b: f64, c: f64, d: f64| self.art.line([u + a, v + b], [u + c, v + d], 2.7, tint);
            match symbol {
                0 => {
                    line(-7., -7., 7., 7.);
                    line(-7., 7., 7., -7.);
                }
                1 => {
                    self.art.disc([u, v], 9.5, tint, tint);
                    self.art.disc(
                        [u, v],
                        6.7,
                        if pressed { YELLOW } else { DARK },
                        if pressed { YELLOW } else { DARK },
                    );
                }
                2 => {
                    for z in [-7., 7.] {
                        line(z, -8., z, 8.);
                        line(-8., z, 8., z);
                    }
                }
                _ => {
                    line(-9., 7., 9., 7.);
                    line(-9., 8., 0., -9.);
                    line(9., 8., 0., -9.);
                }
            }
        }
    }
}
