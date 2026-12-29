//! In-fight prompts and projected placement markers.

use super::{SandboxMenu, canvas::*, spawn_icon, words};
use mvs_sim::sandbox::Command;

impl Canvas<'_> {
    pub fn notice(&mut self, message: &str, panel: bool, pulse: f32) {
        // A short lift marks another press even when the words have not changed.
        let mid = if panel { 868. } else { 745. } + 5. * f64::from(pulse * pulse);
        let size = if panel { 23. } else { 26. };
        let color = if pulse > 0.55 { MINT } else { PAPER };
        let line: String = message.chars().take(180).map(|c| if c.is_control() { ' ' } else { c }).collect();
        if self.width(size, &line) > 1060.
            && let Some((split, _)) = line.match_indices(' ').min_by_key(|(i, _)| i.abs_diff(line.len() / 2))
        {
            for (text, y) in [(&line[..split], mid - 27.), (&line[split + 1..], mid)] {
                self.stage_caption([240., y, 1120., 27.], 21., text, color);
            }
        } else {
            self.stage_caption([240., mid - 20., 1120., 40.], size, &line, color);
        }
    }

    fn frozen(&mut self, top: f64) {
        let mid = top + 28.;
        let width = self.width(34., words::PAUSED);
        let left = 800. - (width + 35.) / 2.;
        for x in [left, left + 13.] {
            self.slant([x - 3., mid - 15., 14., 32.], 3.2, INK);
            self.slant([x, mid - 12., 8., 24.], 2.4, SUN);
        }
        self.stage_caption([left + 35., top, width, 56.], 34., words::PAUSED, PAPER);
    }

    pub fn tools_prompt(&mut self, menu: &SandboxMenu) {
        let [left, top, width, height] = self.viewport();
        // Work inwards from the visible edge of the binding, including its two-unit outline.
        // Keep the prompt opposite the portraits even with a long custom binding.
        let margin = 36.;
        let right = left + width - margin;
        let icon = menu.open_button.filter(|_| menu.pad).map(words::pad_icon).filter(|icon| !icon.is_empty());
        let key = if menu.pad {
            icon.map_or("", |name| words::button_name(name, self.sony))
        } else {
            words::keycap(&menu.open_key)
        };
        let glyph = icon.filter(|name| self.picture(name).is_some());
        let radius = if glyph.is_some() { 16. } else { 15. };
        let mid = top + if menu.hud_bottom { margin + radius } else { height - margin - radius };
        let title_right = if let Some(name) = glyph {
            self.stage_button([right - 30., mid - 14., 28., 28.], name);
            right - 32. - 10.
        } else if !key.is_empty() {
            let cap = (self.width(18., key) + 16.).clamp(28., 80.);
            self.keycap([right - cap - 2., mid - 13., cap, 26.], key, false);
            right - cap - 4. - 10.
        } else {
            right
        };
        let title = words::TITLE.to_uppercase();
        let title_w = self.width(23., &title);
        let x = title_right - title_w;
        self.stage_icon([x - 34., mid - 14., 28., 28.], "ui_icons_beaker", SUN);
        self.stage_caption([x, mid - 22., title_w, 44.], 23., &title, PAPER);
        let t = &menu.training;
        let progress = if let Some(i) = t.recording
            && let Some(&frames) = t.tracks.get(i)
        {
            Some((if t.waiting { words::waiting(i) } else { words::recording(i, frames) }, 0xff8294))
        } else if let Some(i) = t.playing
            && let Some(&frames) = t.tracks.get(i)
        {
            Some((words::playing(i, t.cursor, frames), MINT))
        } else {
            None
        };
        if let Some((text, color)) = progress {
            let w = self.width(19., &text).min(360.);
            let progress_y = mid + if menu.hud_bottom { 13. } else { -45. };
            self.stage_caption([right - w, progress_y, w, 32.], 19., &text, color);
        }
        if menu.frozen {
            self.frozen(top + 31.)
        }
    }

    fn ghosts(&mut self, menu: &SandboxMenu, center: [f64; 2], image: &str, scale: f64) {
        let [left, top, width, height] = self.viewport();
        let [cx, cy] = center;
        let manual = matches!(menu.placement_command(), Some(Command::Spawn(_)));
        let full = manual && menu.pending.len() >= menu.placement_limit;
        let size = (92. * scale).clamp(26., 168.);
        let label_top = cy - size;
        // The last projection is the live cursor. Number the others so it is clear which
        // point Undo will remove, including when several points share a location.
        let cursor = menu.ghosts.len().saturating_sub(1);
        let mut visible = Vec::with_capacity(menu.ghosts.len());
        let radius = (size * 0.43).clamp(12., 60.);
        for i in 0..=cursor {
            let [x, y] = menu.ghosts.get(i).map_or(center, |&p| self.local(p));
            let marked = i < cursor;
            if !x.is_finite()
                || !y.is_finite()
                || x < left - size
                || x > left + width + size
                || y < top
                || y > top + height + size
                || (!marked && full)
            {
                continue;
            }
            // The cursor stays on a new mark until the next movement. Keep its gold ring visible.
            if !marked && visible.iter().any(|&(_, point)| point == [x, y]) {
                continue;
            }
            self.marker(x, y, radius, if marked { SUN } else { MINT });
            visible.push((i, [x, y]));
        }
        // Paint all rings first so even a neighbouring ring stays behind the legs.
        for &(i, [x, y]) in &visible {
            let area = [x - size / 2., y - size, size, size];
            if !self.package_portrait(area, &menu.placement_fighter) {
                let tint = if i < cursor { [1., 1., 1., 0.96] } else { [0.65, 1., 0.92, 0.68] };
                self.ghost_image(area, image, tint);
            }
        }
        for &(i, [x, y]) in &visible {
            if i < cursor {
                self.marker_number(x, y + 22., i + 1);
            }
        }
        let text = if manual {
            words::pending(&menu.placement_name, menu.pending.len(), menu.placement_limit)
        } else {
            menu.placement_name.to_uppercase()
        };
        let w = self.width(23., &text).min(590.);
        let near = (cx - w / 2.).clamp(left + 15., left + width - w - 15.);
        let ceiling = top + if menu.hud_bottom { 172. } else { 100. };
        // At capacity there is no cursor. Keep the count with PAUSED instead of
        // following an invisible pointer over the marked fighters.
        let mut x = 800. - w / 2.;
        let mut y = ceiling;
        if !full {
            for next in [label_top - 65., cy + 40.] {
                if next >= ceiling
                    && next <= top + height - 135.
                    && !visible.iter().any(|&(_, [px, py])| {
                        px + size / 2. > near && px - size / 2. < near + w && py + 36. > next && py - size < next + 36.
                    })
                {
                    x = near;
                    y = next;
                    break;
                }
            }
        }
        let color = if full && menu.notice_pulse > 0.55 {
            0xff8294
        } else if full {
            SUN
        } else {
            PAPER
        };
        self.stage_caption([x, y, w, 36.], 23., &text, color);
    }

    pub fn placement(&mut self, menu: &SandboxMenu) {
        let [left, top, width, height] = self.viewport();
        let x = left + width * f64::from(menu.placement[0]);
        let y = top + height * f64::from(menu.placement[1]);
        let mut prompts = Vec::with_capacity(4);
        if menu.free {
            prompts.push((words::PAN, "Arrows", "XB-Icon-LEFT-STICK"));
            prompts.push((
                words::ZOOM,
                if self.pad && menu.sony {
                    "L2 / R2"
                } else if self.pad {
                    "LT / RT"
                } else {
                    "− / +"
                },
                "",
            ));
        } else {
            prompts.push((words::MOVE, "Mouse", "XB-Icon-LEFT-STICK"));
            if let Some(Command::Spawn(spawn) | Command::Stream(spawn, ..)) = menu.placement_command() {
                let image = spawn_icon(&spawn.kind);
                self.ghosts(menu, [x, y], image, f64::from(spawn.size));
            } else {
                self.marker(x, y, 25., MINT);
                self.rect([x - 1.5, y - 20., 3., 40.], MINT);
                self.rect([x - 15., y - 1.5, 30., 3.], MINT);
            }
            if menu.pending.is_empty() || menu.pending.len() < menu.placement_limit {
                prompts.push((menu.placement_action, "Enter", "XB-Icon-A"));
            }
            if !menu.pending.is_empty() {
                prompts.push((words::UNDO, "Backspace", "XB-Icon-X"));
            }
        }
        let back = if menu.pending.is_empty() { words::BACK } else { words::FINISH };
        prompts.push((back, "Esc", "XB-Icon-B"));
        let mut total = 0.;
        let mut controls = Vec::new();
        for (label, key, icon) in prompts {
            let cap = if self.pad && !icon.is_empty() { 28. } else { (self.width(18., key) + 16.).max(28.) };
            let w = (self.width(23., &label.to_uppercase()) + cap + 41.).min(300.);
            total += w;
            controls.push((w, label, key, icon));
        }
        let mut x = 800. - total / 2.;
        let y = if menu.hud_bottom { top + 106. } else { top + height - 89. };
        for (w, label, key, icon) in controls {
            self.prompt([x, y, w, 54.], label, key, Some(icon), 23., Prompt::Stage);
            x += w;
        }
        self.frozen(top + 31.);
    }
}
