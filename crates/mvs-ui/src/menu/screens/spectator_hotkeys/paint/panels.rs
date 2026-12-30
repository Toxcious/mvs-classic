//! Camera shortcuts, match totals and display choices.

use super::super::placement::{Rect, camera_rows, players_in_order, settings, stat_header, stats_close, targets};
use super::{Action, Camera, Controls, GOLD, INK, MINT, PALE, Paint, Panel, Symbol, Type, WHITE, WatchPlayer, words};
use crate::menu::custom_text;

fn name(p: &WatchPlayer) -> std::borrow::Cow<'_, str> {
    if p.name.trim().is_empty() { words::number(p.slot).into() } else { p.name.as_str().into() }
}

fn value(player: &WatchPlayer, index: usize) -> Option<u32> {
    Some(match index {
        0 => player.ringouts,
        1 => player.damage,
        2 => player.stats?.hits,
        3 => player.stats?.biggest_hit.round() as u32,
        4 => player.stats?.combo.max(0) as u32,
        _ => player.dodges,
    })
}

impl Paint<'_> {
    pub(super) fn panels(&mut self, c: &Controls, players: &[WatchPlayer]) {
        let Some(r) = self.layout.panel else { return };
        if c.panel != Some(Panel::Stats) {
            self.sheet(r);
        }
        match c.panel {
            Some(Panel::Cameras) => self.cameras(r, c, players),
            Some(Panel::Display) => self.display(r, c),
            Some(Panel::Stats) => self.stats(r, c, players),
            None => return,
        }
        if let Some(strip) = self.layout.targets {
            self.strip(strip, c, players);
        }
    }

    fn sheet(&mut self, [x, y, w, h]: Rect) {
        self.rect([x, y + 3., w, h - 3.], 0x10213e, 0.96);
        self.rect([x, y, w, 3.], 0x83ece6, 1.);
    }

    fn heading(&mut self, [x, y, w, _]: Rect, mark: Symbol, title: &str) {
        self.symbol(mark, x + 34., y + 39., 27., MINT, false);
        self.label([x + 60., y + 37., w - 118.], title, 29., WHITE, 0.);
        let close = if self.hover == Some(Action::Back) { GOLD } else { MINT };
        self.symbol(Symbol::Close, x + w - 36., y + 38., 19., close, false);
    }

    fn line(&mut self, x: f64, y: f64, width: f64) {
        self.rect([x, y, width, 1.], 0xafd9ed, 0.22);
    }

    fn focus(&mut self, r: Rect, action: Action, focused: bool) -> bool {
        let highlight = self.hover == Some(action) || focused && self.hover.is_none();
        if focused && self.hover.is_some() && self.hover != Some(action) {
            self.rect([r[0], r[1] + 4., 3., r[3] - 8.], MINT, 0.9);
        }
        if highlight {
            self.rect(r, 0x8ad6ff, 0.1);
        }
        highlight
    }

    fn cameras(&mut self, r: Rect, c: &Controls, players: &[WatchPlayer]) {
        let [x, y, w, h] = r;
        self.heading(r, Symbol::Shot(Camera::Match), words::CAMERAS);
        for (i, camera, row, key) in camera_rows(r, c) {
            let [left, top, width, height] = row;
            let mid = top + height / 2.;
            self.line(left, top, w - 40.);
            let active = camera == c.camera;
            let focused = self.focus(row, Action::Camera(camera), c.focus == i && c.rebinding.is_none());
            let color = if active || focused { GOLD } else { WHITE };
            let name: std::borrow::Cow<'_, str> = if let Camera::Follow(slot) = camera {
                let Some(p) = players.iter().find(|p| p.slot == slot) else { continue };
                self.portrait(left + 21., mid, 32., p, slot == 1);
                name(p)
            } else {
                self.symbol(Symbol::Shot(camera), left + 21., mid, 27., MINT, false);
                words::camera(camera, true).into()
            };
            let end = if c.pad { 78. } else { 6. };
            let room = width - 52. - end - if active { 35. } else { 0. };
            self.label([left + 52., mid, room], &name, 23., color, 0.);
            if active {
                let check = left + 52. + self.width(&name, 23.).min(room) + 24.;
                self.symbol(Symbol::Check, check, mid, 21., GOLD, false);
            }
            if c.pad {
                let pad = [12, 14, 15, 13, 12, 14, 13, 15, 7][i];
                if (4..8).contains(&i) {
                    self.pad(x + w - 77., mid, 6, 34.);
                }
                self.pad(x + w - 38., mid, pad, 34.);
            } else if c.rebinding == Some(i) {
                self.rect([key[0] + 3., mid - 17., key[2] - 6., 34.], GOLD, 1.);
                self.label([key[0] + 7., mid, key[2] - 14.], words::LISTENING, 19., INK, 0.5);
            } else {
                let hot = self.hover == Some(Action::Bind(i));
                self.key(key[0] + key[2] / 2., mid, &c.keys[i].to_string(), 26., hot, false);
            }
        }
        if !c.pad {
            let (hint, title, action) = if c.rebinding.is_some() {
                (if c.bad_key { words::INVALID_KEY } else { words::SET_KEY }, words::CANCEL, Action::Back)
            } else {
                (words::SHORTCUTS, words::RESET, Action::ResetKeys)
            };
            self.line(x + 20., y + h - 55., w - 40.);
            self.text([x + 20., y + h - 30., w - 150.], hint, 20., PALE, 0., Type::Detail);
            let tint = if self.hover == Some(action) { GOLD } else { MINT };
            self.label([x + w - 125., y + h - 30., 105.], title, 20., tint, 1.);
        }
    }

    fn strip(&mut self, r: Rect, c: &Controls, players: &[WatchPlayer]) {
        self.sheet(r);
        for (camera, row) in targets(r, players) {
            let [x, y, w, h] = row;
            let focus = self.focus(row, Action::Camera(camera), c.focus == camera.index());
            let tint = if camera == c.camera || focus { GOLD } else { WHITE };
            if let Camera::Follow(slot) = camera
                && let Some(p) = players.iter().find(|p| p.slot == slot)
            {
                self.portrait(x + w / 2., y + 39., 49., p, false);
                self.label([x, y + 77., w], &words::number(slot), 19., tint, 0.5);
            } else {
                self.label([x, y + h / 2., w], words::ALL, 19., tint, 0.5);
            }
        }
    }

    fn display(&mut self, r: Rect, c: &Controls) {
        self.heading(r, Symbol::Display, words::DISPLAY_TITLE);
        let labels = [words::AUTO, words::PIN, words::HIDDEN, words::PROMPTS[usize::from(c.pad)]];
        for (i, action, row) in settings(r) {
            let [x, y, w, h] = row;
            let mid = y + h / 2.;
            self.line(x, y, w);
            let focused = self.focus(row, action, c.focus == i);
            let selected = action == Action::Display(c.display);
            let color = if selected || focused {
                GOLD
            } else if i == 3 {
                MINT
            } else {
                WHITE
            };
            if i == 0 {
                self.text([x + 117., mid, 50.], words::DELAY, 21., PALE, 0., Type::Detail);
            }
            self.label([x + 10., mid, w - 20.], labels[i], if i == 3 { 20. } else { 23. }, color, 0.);
            if selected {
                self.symbol(Symbol::Check, x + w - 20., mid, 23., GOLD, false);
            }
        }
    }

    fn stats(&mut self, r: Rect, c: &Controls, players: &[WatchPlayer]) {
        use crate::menu::screens::stage_select::tree::col;
        let [x, y, w, h] = r;
        let order = players_in_order(players);
        let duel = order.len() <= 2;
        let body = y + h - 216.;
        if duel {
            self.fill([x + 8., y + 1., 197., 39.], col(INK), 0.96, -0.19);
            self.fill([x + 8., y + 1., 5., 39.], col(MINT), 1., -0.19);
            self.symbol(Symbol::Stats, x + 34., y + 20., 21., MINT, false);
            self.label([x + 54., y + 20., 144.], custom_text::DUEL_STATS, 25., WHITE, 0.);
        }
        let close = self.hover == Some(Action::Back);
        let [tab, _, _, _] = stats_close(r, order.len());
        let cy = if duel { y + 20. } else { y + 24. };
        self.fill([tab + 4., cy - 19., 36., 38.], col(if close { MINT } else { INK }), 0.96, -0.19);
        self.symbol(Symbol::Close, tab + 22., cy, 20., if close { INK } else { WHITE }, false);

        let selected = match self.hover {
            Some(Action::Camera(Camera::Follow(slot))) => Some(slot),
            _ if c.keyboard_navigation || c.pad => Some(c.focus),
            _ => None,
        };
        if !duel {
            self.fill([x + 7., y + 5., 148., 67.], col(INK), 0.96, -0.14);
            self.fill([x + 7., y + 5., 5., 67.], col(MINT), 1., -0.14);
            self.label([x + 13., y + 52., 129.], custom_text::DUEL_STATS, 21., WHITE, 0.5);
            if let Some(p) = players.iter().find(|p| Some(p.slot) == selected && !p.name.trim().is_empty()) {
                self.label([x + 17., y + 25., 128.], &p.name, 20., MINT, 0.5);
            } else {
                self.symbol(Symbol::Stats, x + 82., y + 24., 20., MINT, false);
            }
        }
        for (i, p) in order.iter().enumerate() {
            let [l, top, width, header] = stat_header(r, order.len(), i);
            let active = selected == Some(p.slot);
            let plate = [l + 2., top + 5., width - 4., header - 9.];
            self.fill(plate, p.color, 1., -0.14);
            self.fill(plate, col(INK), if active { 0.05 } else { 0.21 }, -0.14);
            self.stat_dots(plate);
            if duel {
                let right = i > 0;
                let icon = if right { l + width - 34. } else { l + 34. };
                self.portrait(icon, top + 28., 58., p, right);
                self.text(
                    [l + if right { 12. } else { 69. }, top + 30., width - 81.],
                    &name(p),
                    23.,
                    WHITE,
                    i as f64,
                    Type::Prompt,
                );
            } else {
                self.portrait(l + width / 2., top + 27., 47., p, false);
                self.text([l, top + 59., width], &words::number(p.slot), 19., WHITE, 0.5, Type::Prompt);
            }
            if active {
                self.fill([l - 2., top + header - 7., width - 4., 4.], col(WHITE), 1., -0.14);
            }
        }

        // Each comparison runs across the same strip. Compress the ends toward the last row
        // without moving the digits underneath their portrait.
        for (row, label) in words::STATS_ROWS.iter().enumerate() {
            let top = body + row as f64 * 36.;
            let mid = top + 17.;
            let inset = 2. + row as f64 * 1.5;
            let base = if row % 2 == 0 { 0x101833 } else { 0x1b2b48 };
            self.fill([x + inset, top, w - inset * 2., 34.], col(base), 0.94, -0.15);
            if row + 1 < words::STATS_ROWS.len() {
                self.rect([x + inset + 2., top + 34., w - inset * 2. - 4., 2.], INK, 0.96);
            }
            let caption = if duel { [x + 87., mid, w - 174.] } else { [x + 18., mid, 134.] };
            self.label(caption, label, 19.5, 0xfff8e6, if duel { 0.5 } else { 0. });
            let best = order.iter().filter_map(|p| value(p, row)).max();
            let sole = best.is_some() && order.iter().filter(|p| value(p, row) == best).count() == 1;
            for (i, p) in order.iter().enumerate() {
                let [left, _, width, _] = stat_header(r, order.len(), i);
                let center = if duel { if i == 0 { x + 44. } else { x + w - 44. } } else { left + width / 2. };
                let n = value(p, row);
                let lead = sole && n == best;
                let span = if duel { 62. } else { width - 10. };
                let tint = if selected == Some(p.slot) { 0.25 } else { 0.1 };
                self.fill([center - span / 2., top, span, 34.], p.color, tint, -0.15);
                let caption = n.map_or_else(|| "–".to_owned(), |v| v.to_string());
                self.label([center - span / 2., mid, span], &caption, 23., if lead { GOLD } else { WHITE }, 0.5);
            }
        }
    }

    /// The banner fades to small dots like the results cards. Keep the numbers clear.
    fn stat_dots(&mut self, [x, y, w, h]: Rect) {
        use crate::element::{Element, MeshEl, MeshVertex};
        let scale = self.layout.scale;
        let mut quads = Vec::new();
        for row in 0..5 {
            let v = 5. + f64::from(row) * 5.;
            let radius = 1.6 - 0.24 * f64::from(row);
            let mut u = 6. + f64::from(row % 2) * 4.;
            while u < w - 3. {
                let left = x + u + (h * 0.5 - v) * 0.14;
                quads.push([[0., -radius], [radius, 0.], [-radius, 0.], [0., radius]].map(|[dx, dy]| MeshVertex {
                    pos: [(left + dx) * scale, (y + v + dy) * scale],
                    color: [1.; 4],
                    ..Default::default()
                }));
                u += 8.;
            }
        }
        self.push(Element::Mesh(MeshEl {
            tint: [1., 1., 1., 0.2 * self.alpha],
            quads: quads.into(),
            ..Default::default()
        }));
    }
}
