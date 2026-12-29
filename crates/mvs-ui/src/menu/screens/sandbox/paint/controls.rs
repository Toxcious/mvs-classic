//! The section buttons, fighter cards and controls of the paused Sandbox.

use super::canvas::*;
use super::{BACK, BODY, Rect, Row, SandboxMenu, TOP, cells, page_button, tiles, words};

const ICONS: [&str; words::PAGES.len()] = [
    "ui_icons_botpc",
    "ui_icons_fighters",
    "ui_icons_perks",
    "ui_icons_sliders",
    "ui_icons_box",
    "ui_icons_controller",
    "ui_icons_star",
];

impl Canvas<'_> {
    pub fn panel(&mut self, menu: &SandboxMenu) {
        self.backdrop();
        for n in 0..10 {
            self.fill(inset([268., 71., 1064., 776.], -4. * f64::from(n)), alpha(col(0x03071d), 0.065));
        }
        self.rect([268., 62., 1064., 776.], 0x15192a);
        let edge = col(0x6470ff);
        self.quad([[268., 62.], [657., 62.], [268., 621.], [587., 621.]], edge);
        // Overlap the joins by two units so the soft edges do not expose a seam.
        self.quad([[268., 619.], [587., 619.], [268., 838.], [591., 838.]], edge);
        self.quad([[618., 590.], [618., 590.], [370., 838.], [591., 838.]], edge);
        // Two overlapping trapezoids give the rail its lightning-shaped cut.
        let (light, dark) = (col(0x343c88), col(0x212452));
        self.smooth_quad([
            self.vertex(268., 62., light),
            self.vertex(631., 62., col(0x2d3476)),
            self.vertex(268., 691., col(0x252962)),
            self.vertex(555., 691., dark),
        ]);
        self.smooth_quad([
            self.vertex(268., 652., col(0x262b64)),
            self.vertex(591., 652., dark),
            self.vertex(268., 838., col(0x252962)),
            self.vertex(569., 838., dark),
        ]);
        self.dots(
            [268., 62., 363., 776.],
            7.,
            |dy| if dy < 629. { 363. - 76. * dy / 629. } else { 323. - 22. * (dy - 590.) / 186. },
            |_, _| 0.33,
        );

        // Cut the lower point through the front face and its halftone.
        self.quad([[555., 691.], [591., 652.], [555., 691.], [589., 691.]], edge);
        self.icon([304., 109.5, 37., 37.], "ui_icons_beaker", 0xffffff);
        self.text([353., 89., 240., 78.], &words::TITLE.to_uppercase(), FACE, 51., PAPER, 0.);
        for (i, &label) in words::PAGES.iter().enumerate() {
            let selected = i == menu.page;
            let r = page_button(i, selected);
            let [x, y, w, h] = r;
            let (left, tint) = if selected {
                self.quad([[x, y], [x + w, y], [x, y + h], [x + w - 10., y + h]], col(SUN));
                if menu.rail && !menu.reset_focus {
                    self.focus(r)
                }
                (x + 28., 0x141932)
            } else {
                self.rect(r, 0x535ec9);
                self.frame(r, 2., 0x7787ff);
                (x + 20., 0xffffff)
            };
            self.icon([left, y + 14., 28., 28.], ICONS[i], tint);
            self.label([left + 44., y, 151., h], label, 23., tint, 0.);
        }
        self.button(BACK, words::RESET, false, menu.reset_focus);
    }

    fn secondary(&mut self, r: Rect, focused: bool) {
        self.rect(r, if focused { 0x43667d } else { ITEM });
        self.frame(r, 2., CYAN);
        if focused {
            self.focus(r)
        }
    }

    pub fn button(&mut self, r: Rect, title: &str, primary: bool, focused: bool) {
        let [x, y, w, h] = r;
        if primary {
            let (a, b) = (col(0xff990c), col(0xff7800));
            self.gradient(r, [a, a, b, b]);
            self.rect([x, y, w, 2.], 0xffc542);
            self.rect([x, y + h - 3., w, 3.], 0xdf6000);
            if focused {
                self.prompt(r, title, "Enter", Some("XB-Icon-A"), 23., Prompt::Primary);
                self.focus(r)
            } else {
                self.label([x + 4., y + 2., w - 8., h], title, 23., 0xc75b00, 0.5);
                self.label([x + 4., y, w - 8., h], title, 23., PAPER, 0.5);
            }
        } else {
            let r = [x, y + (h - 41.) / 2., w, 41.];
            self.secondary(r, focused);
            self.label(inset(r, 7.), title, 20., PAPER, 0.5);
        }
    }

    fn row_backing(&mut self, [x, y, w, h]: Rect) {
        let tint = col(0x394f69);
        let fade = alpha(tint, 0.);
        self.gradient([x, y, 106., h], [fade, tint, fade, tint]);
        self.fill([x + 106., y, w - 166., h], tint);
        self.gradient([x + w - 60., y, 60., h], [tint, fade, tint, fade]);
    }

    fn pick(&mut self, [x, y, w, h]: Rect, value: &str, focused: bool) {
        self.secondary([x, y, w, h], focused);
        self.label([x + 13., y, w - 43., h], value, 21., PAPER, 0.);
        self.icon([x + w - 25., y + h / 2. - 7.5, 15., 15.], "ui_icons_downarrow", 0xffffff);
    }

    fn stat(&mut self, r: Rect, row: &Row, focused: bool) {
        let [x, y, w, h] = r;
        let mid = y + h / 2.;
        let right = x + w;
        let label = |c: &mut Self, title: &str, space: f64| c.label([x, y, w - space, h], title, 22., 0xd7e1eb, 0.);
        match row {
            Row::Step(title, value) => {
                label(self, title, 206.);
                for (offset, sign) in [(192., "−"), (36., "+")] {
                    let button = [right - offset, mid - 18., 36., 36.];
                    self.secondary(button, focused && sign == "+");
                    self.text(button, sign, BOLD, 26., PAPER, 0.5);
                }
                self.text([right - 149., y, 106., h], &value.to_uppercase(), FACE_NAME, 23., SUN, 0.5);
            }
            Row::Pick(title, value) => {
                let (pw, ph) = (254., 41.);
                label(self, title, pw + 12.);
                self.pick([right - pw, mid - ph / 2., pw, ph], value, focused);
            }
            Row::Toggle(title, on, swatch) => {
                if let Some(color) = swatch {
                    self.slant([x + 2., mid - 7., 13., 14.], 1.4, *color);
                    self.label([x + 28., y, w - 76., h], title, 22., 0xd7e1eb, 0.);
                } else {
                    label(self, title, 48.);
                }
                let check = [right - 34., mid - 17., 34., 34.];
                self.secondary(check, focused);
                let d = col(0x7acbd0);
                let corners =
                    [[right - 34., mid - 15.], [right - 2., mid - 18.], [right, mid + 15.], [right - 33., mid + 18.]];
                for i in 0..4 {
                    let a = corners[i];
                    let b = corners[(i + 1) % 4];
                    let offset = if i % 2 == 0 { [0., 1.7] } else { [1.7, 0.] };
                    let next = |[x, y]: [f64; 2]| [x + offset[0], y + offset[1]];
                    self.quad([a, b, next(a), next(b)], d);
                }
                if *on {
                    self.icon([right - 31., mid - 13.5, 28., 27.], "ui_icons_checkmark", 0xffffff);
                }
            }
            _ => {}
        }
    }

    fn effect_cell(&mut self, tile: Rect, title: &str, icon: &str, state: mvs_sim::sandbox::effects::Readback) {
        let [x, y, w, h] = tile;
        let mid = y + h / 2.;
        let on = state.active || state.native;
        let accent = if state.mixed {
            SUN
        } else if on {
            MINT
        } else {
            0x7991a7
        };
        self.rect(
            tile,
            if state.mixed {
                0x4d4230
            } else if on {
                0x1b504f
            } else {
                0x253349
            },
        );
        if on || state.mixed {
            self.rect([x, y, 3., h], accent);
        }
        self.tile_icon([x + 10., mid - 13., 26., 26.], icon);
        let check = [x + w - 28., mid - 9., 18., 18.];
        if state.active {
            self.rect(check, MINT);
            self.icon([check[0] + 1., check[1] + 1., 16., 16.], "ui_icons_checkmark", INK);
        } else if state.mixed {
            self.rect([check[0], mid - 2., 18., 4.], SUN);
        } else if state.available {
            self.frame(check, 1.5, accent);
        }
        let info = words::effect_count(state);
        let extra = if info.is_empty() { 0. } else { self.width(16., &info) + 10. };
        let color = if !state.available {
            0x8394ae
        } else if on {
            MINT
        } else {
            PAPER
        };
        self.label([x + 45., y, w - 82. - extra, h], title, 18., color, 0.);
        if extra > 0. {
            self.label([x + w - 37. - extra, y, extra, h], &info, 16., accent, 1.);
        }
    }

    pub fn row(&mut self, menu: &SandboxMenu, index: usize, r: Rect) {
        let [x, y, w, h] = r;
        let row = &menu.rows[index];
        let focused = !menu.rail && !menu.reset_focus && !menu.free_scroll && index == menu.focus;
        let selected = |i| focused && i == menu.index;
        match row {
            Row::Hero { name, tag, fighter, enemy } => {
                self.hero(r, name, tag, fighter, *enemy);
                if focused {
                    self.focus(r)
                }
            }
            Row::Feature(tag, title, icon) => self.feature(r, tag, title, icon),
            Row::Heading(title) => {
                let title = title.to_uppercase();
                let width = self.width(20., &title).min(w - 26.);
                let mid = y + h / 2.;
                self.slant([x + 2., mid - 9., 6., 18.], 1.9, MINT);
                self.label([x + 18., y, w - 18., h], &title, 20., MINT, 0.);
                let line = width + 32.;
                if line < w {
                    let a = alpha(col(CYAN), 0.62);
                    let b = alpha(col(CYAN), 0.08);
                    self.gradient([x + line, mid - 1., w - line, 2.], [a, b, a, b]);
                }
            }
            Row::Tabs(tabs, which) => {
                for (i, (rect, title)) in cells(r, tabs.len(), 4.).zip(tabs).enumerate() {
                    let on = i == *which;
                    self.rect(rect, if on { 0x3d5979 } else { 0x2c3b55 });
                    self.frame(rect, 1., if on { MINT } else { 0x466982 });
                    if on {
                        self.rect([rect[0], y + h - 4., rect[2], 4.], MINT);
                    }
                    self.label(inset(rect, 6.), title, 21., if on { 0xffffff } else { 0xb1ccdc }, 0.5);
                    if selected(i) {
                        self.focus(rect)
                    }
                }
            }
            Row::Summary(parts) => self.summary(r, parts),
            Row::Text(text) => self.note(r, text, 19., 0.),
            Row::Buttons(names, primary) => {
                for (i, (rect, title)) in cells(r, names.len(), 9.).zip(names).enumerate() {
                    self.button(rect, title, *primary && i + 1 == names.len(), selected(i));
                }
            }
            Row::Grid(items, which) => {
                for (i, ([x, y, w, h], (title, icon))) in tiles(menu, r, items.len()).zip(items).enumerate() {
                    if y + h < TOP {
                        continue;
                    }
                    if y > TOP + BODY {
                        break;
                    }
                    let tile = [x, y, w, h];
                    let bundle = self.bundle;
                    let perk = bundle.menu.as_ref().and_then(|data| data.perks.get(icon));
                    let title = perk.map_or(title.as_str(), |p| p.name.as_str());
                    if let Some(effect) = menu.effect_tile(index, i) {
                        self.effect_cell(tile, title, icon, effect.status);
                    } else {
                        let on = i == *which;
                        self.rect(tile, if on { 0x385776 } else { ITEM });
                        self.frame(tile, if on { 2. } else { 1. }, if on { MINT } else { 0x465777 });
                        if menu.saving_preset {
                            self.tile_icon(inset(tile, 6.), icon);
                        } else {
                            self.tile_icon([x + 14., y + h / 2. - 18., 36., 36.], icon);
                            self.label([x + 62., y, w - 71., h], title, 21., PAPER, 0.);
                        }
                    }
                    if selected(i) {
                        self.focus(tile)
                    }
                }
            }
            Row::Step(..) | Row::Pick(..) | Row::Toggle(..) => {
                if focused {
                    self.row_backing(r)
                }
                if matches!(menu.rows.get(index + 1), Some(Row::Step(..) | Row::Pick(..) | Row::Toggle(..))) {
                    self.rect([x, y + h - 1., w, 1.], LINE);
                }
                self.stat(r, row, focused);
            }
            Row::Track(track, length) => {
                let t = &menu.training;
                let slot = track.checked_sub(1);
                let (frame, total) = if t.playing.is_some() && t.playing == slot {
                    (t.cursor.min(*length), *length)
                } else {
                    (*length, t.limit.max(*length))
                };
                self.label([x, y, 210., 34.], &words::track(*track), 19., PAPER, 0.);
                self.label([x + 210., y, w - 210., 34.], &words::frames(frame, total), 19., PAPER, 1.);
                let progress = (frame as f64 / total.max(1) as f64).min(1.);
                self.rect([x + 3., y + 37., w - 6., 3.], 0x647997);
                for (i, cell) in cells([x + 3., y + 47., w - 6., 18.], 24, 4.).enumerate() {
                    self.slant(cell, 1.8, if (i as f64) < progress * 24. { MINT } else { 0x38506a });
                }
                self.rect([x + 1. + (w - 6.) * progress, y + 31., 4., 40.], 0xffffff);
            }
        }
    }
}
