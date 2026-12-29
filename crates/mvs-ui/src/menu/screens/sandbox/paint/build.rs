//! Build overlays the active rectangle and cursor on the stage. Committed blocks are stage geometry.
use super::{Rect, SandboxMenu, canvas::*, words};
use crate::menu::custom_text::sandbox::{build as label, feedback};

use mvs_sim::sandbox::build::Kind;

const RED: u32 = 0xff586c;

impl Canvas<'_> {
    pub(super) fn build_editor(&mut self, menu: &SandboxMenu) {
        let b = &menu.build;
        if let Some(kind) = b.picker {
            self.object_picker(menu, kind);
            return;
        }
        if let Some([x, y, w, h]) = b.first {
            let [l, t] = self.local([x, y]);
            let [r, bottom] = self.local([x + w, y + h]);
            if l < r && t < bottom && [l, r, t, bottom].into_iter().all(f64::is_finite) {
                let area = [l, t, r - l, bottom - t];
                self.fill(area, alpha(col(SUN), 0.18));
                self.frame(area, 2_f64.min((r - l).min(bottom - t) * 0.5), SUN);
                self.object_ghost(area, b.kind, b.first_turns);
            }
        }
        let color = if b.invalid { RED } else { MINT };
        if let Some([x, y, w, h]) = b.rect {
            let [l, t] = self.local([x, y]);
            let [r, bottom] = self.local([x + w, y + h]);
            if l < r && t < bottom && [l, r, t, bottom].into_iter().all(f64::is_finite) {
                self.build_block([l, t, r - l, bottom - t], color, menu);
            }
        }

        // Keep the measurements above the clock and clear of either team's portraits.
        let [_, top, width, height] = self.viewport();
        let size = if b.preview_kind == Kind::Block {
            label::dimensions(b.dims)
        } else {
            label::orientation(b.preview_kind, b.turns)
        };
        let count = label::placed(b.count);
        let w = self.width(30., &size);
        let n = self.width(22., &count);
        let x = 800. - (w + 24. + n) / 2.;
        self.stage_caption([x, top + 8., w, 44.], 30., &size, color);
        self.stage_caption([x + w + 24., top + 10., n, 44.], 22., &count, PAPER);
        let hints = top + height - if menu.hud_bottom { 178. } else { 83. };
        self.build_hints(menu, hints, width);
        if !menu.notice.is_empty() {
            let text = feedback::notice(&menu.notice);
            let y = hints - 41. + 5. * f64::from(menu.notice_pulse * menu.notice_pulse);
            self.stage_caption([250., y, 1100., 34.], 24., text, 0xff98a6);
        }

        // A hollow crosshair leaves the active edge or grid intersection visible beneath it.
        let [x, y] = self.local(b.cursor);
        if x.is_finite() && y.is_finite() {
            let cursor = if b.invalid {
                RED
            } else if b.dragging {
                SUN
            } else {
                PAPER
            };
            if b.preview_kind == Kind::Block || b.selected && !b.dragging && !b.turning {
                for (pad, tint) in [(2., INK), (0., cursor)] {
                    for d in [-16., 8.] {
                        self.rect(inset([x + d, y - 1.5, 8., 3.], -pad), tint);
                        self.rect(inset([x - 1.5, y + d, 3., 8.], -pad), tint);
                    }
                }
            }
            if b.erase_progress > 0. {
                self.erase_ring(x, y, f64::from(b.erase_progress.min(1.)));
            }
        }
    }

    fn build_block(&mut self, area: Rect, color: u32, menu: &SandboxMenu) {
        let [x, y, w, h] = area;
        let b = &menu.build;
        let thickness = (w.min(h) * 0.5).min(3.5);
        let opacity = if b.invalid {
            0.34
        } else if b.dragging || !b.selected {
            0.28
        } else {
            0.17
        };
        self.fill(area, alpha(col(color), opacity));
        self.frame(inset(area, -2.), 2., INK);
        self.frame(area, thickness, color);
        if b.preview_kind != Kind::Block {
            if !b.selected || b.dragging || b.turning {
                self.object_ghost(area, b.preview_kind, b.turns);
            }
            return;
        }
        if !b.selected || b.turning {
            return;
        }

        let [cx, cy] = [x + w / 2., y + h / 2.];
        let handles = [[x, cy], [cx, y], [x + w, cy], [cx, y + h]];
        let size = (w.min(h) * 0.4).clamp(5., 15.);
        for (i, [u, v]) in handles.into_iter().enumerate() {
            let active = Some(i) == b.edge;
            let grip = [u - size / 2., v - size / 2., size, size];
            if active {
                self.rect(inset(grip, -5.), PAPER);
            }
            self.rect(inset(grip, -2.5), INK);
            self.rect(grip, if b.invalid { RED } else { SUN });
        }
    }

    // One continuous strip with soft inner and outer edges. A clockwise fill marks the hold to erase.
    fn erase_ring(&mut self, x: f64, y: f64, fraction: f64) {
        const STEPS: usize = 96;
        let mut quads = Vec::with_capacity(STEPS * 7);
        let ink = col(INK);
        let clear = alpha(ink, 0.);
        let red = col(RED);
        let section = |i: usize| {
            let t = i as f64 / STEPS as f64;
            let (s, c) = (t * std::f64::consts::TAU).sin_cos();
            let a = ((fraction - t) * STEPS as f64 + 0.5).clamp(0., 1.);
            let fill = std::array::from_fn(|j| ink[j] * (1. - a) + red[j] * a);
            [(18., clear), (19.5, ink), (21., ink), (21.8, fill), (25., fill), (25.8, ink), (27., ink), (28.5, clear)]
                .map(|(r, tint)| self.vertex(x + r * s, y - r * c, tint))
        };
        let mut prev = section(0);
        for i in 1..=STEPS {
            let next = section(i);
            for j in 1..next.len() {
                quads.push([prev[j - 1], next[j - 1], prev[j], next[j]]);
            }
            prev = next;
        }
        self.mesh(quads);
    }

    fn build_hints(&mut self, menu: &SandboxMenu, y: f64, width: f64) {
        let b = &menu.build;
        let mut hints = Vec::with_capacity(10);
        let dpad = if self.sony { "PS_DualSense_Icon_DPad_All" } else { "XB-Icon-DPAD" };
        let pan = if self.sony { "PS-Icon-RIGHT-STICK" } else { "XB-Icon-RIGHT-STICK" };
        if b.turning {
            hints.push((label::PLACE, "LMB", "XB-Icon-A"));
            hints.push((label::NUDGE, "Arrows", dpad));
            hints.push((label::ROTATE, "R", "XB-Icon-RB"));
            hints.push((label::CANCEL, "Esc", "XB-Icon-B"));
        } else if b.dragging {
            hints.push((label::RELEASE, "LMB", "XB-Icon-A"));
            hints.push((label::CANCEL, "Esc", "XB-Icon-B"));
        } else {
            hints.push((label::OBJECTS, "Tab", "XB-Icon-VIEW"));
            if b.selected {
                hints.push((words::MOVE, "LMB", "XB-Icon-A"));
                if b.preview_kind == Kind::Block {
                    hints.push((label::EDGE, "X", "XB-Icon-X"));
                }
                hints.push((if b.edge.is_some() { label::RESIZE } else { label::NUDGE }, "Arrows", dpad));
                hints.push((label::ROTATE, "R", "XB-Icon-RB"));
                if !b.preview_kind.paired() {
                    hints.push((label::DUPLICATE, "Ctrl+D", "XB-Icon-Y"));
                }
                hints.push((if self.pad { label::HOLD_ERASE } else { label::ERASE }, "Del", "XB-Icon-X"));
            } else {
                if b.kind == Kind::Block {
                    hints.push((label::AIM, "Mouse", "XB-Icon-LEFT-STICK"));
                } else {
                    hints.push((label::ROTATE, "R", "XB-Icon-RB"));
                }
                let action = if b.pending {
                    label::SECOND
                } else if b.kind.paired() {
                    label::FIRST
                } else if b.kind == Kind::Block {
                    label::DRAW
                } else {
                    label::PLACE
                };
                hints.push((action, "LMB", "XB-Icon-A"));
                hints.push((label::NUDGE, "Arrows", dpad));
                hints.push((words::PAN, "WASD", pan));
                if !self.pad {
                    hints.push((words::ZOOM, "- / +", ""));
                }
                if b.count > 0 && !b.pending {
                    hints.push((label::NEXT, "Wheel", "XB-Icon-LB"));
                }
            }
            hints.push((if b.snap { label::SNAP_ON } else { label::SNAP_OFF }, "G", "XB-Icon-LEFT-STICK-BUTTON"));
            if b.can_undo && !b.pending {
                hints.push((words::UNDO, "Ctrl+Z", "XB-Icon-LT"));
            }
            if b.can_redo && !b.pending {
                hints.push((label::REDO, "Ctrl+Y", "XB-Icon-RT"));
            }
            hints.push((if b.pending { label::CANCEL } else { words::BACK }, "Esc", "XB-Icon-B"));
        }

        let size: f64 = if hints.len() > 9 {
            19.
        } else if hints.len() > 8 {
            21.
        } else {
            23.
        };
        let mut controls = Vec::with_capacity(hints.len());
        let mut total = 0.;
        for (text, key, icon) in hints {
            let (key, icon) = if !self.pad {
                (key, None)
            } else if self.picture(icon).is_some() {
                (key, Some(icon))
            } else if icon == dpad {
                (label::D_PAD, None)
            } else if icon == pan {
                (label::RIGHT_STICK, None)
            } else {
                (words::button_name(icon, self.sony), None)
            };
            let cap = if icon.is_some() { (size * 1.2).round() } else { (self.width(18., key) + 16.).clamp(28., 80.) };
            let w = self.width(size, text) + cap + 18.;
            total += w;
            controls.push((w, text, key, icon));
        }
        let count = controls.len() as f64;
        let gap = ((width - 72. - total) / count).clamp(0., 26.);
        let shrink = (total + 72. - width).max(0.) / count;
        let mut x = 800. - (total + count * (gap - shrink)) / 2.;
        for (w, text, key, icon) in controls {
            let span = w + gap - shrink;
            self.prompt([x, y, span, 46.], text, key, icon, size, Prompt::Stage);
            x += span;
        }
    }
}

// The same strip is used for painting, pointing, and keyboard and pad navigation.
const PAGE: usize = 6;
const PITCH: f64 = 164.;

fn cards(kind: Kind, y: f64) -> impl Iterator<Item = (Kind, Rect)> {
    let index = Kind::ALL.iter().position(|&k| k == kind).unwrap_or_default();
    Kind::ALL.into_iter().skip(index / PAGE * PAGE).take(PAGE).enumerate().map(move |(i, k)| {
        let x = 800. + (i as f64 - PAGE as f64 / 2.) * PITCH + 7.;
        (k, [x, y - if kind == k { 8. } else { 0. }, PITCH - 14., 110.])
    })
}

fn arrows(y: f64) -> [(i32, Rect); 2] {
    [(-6, [237., y + 20., 60., 70.]), (6, [1303., y + 20., 60., 70.])]
}

impl SandboxMenu {
    fn cards_top(&self) -> f64 {
        let bottom = super::Frame::new(self.size).local(self.size)[1];
        bottom - if self.hud_bottom { 300. } else { 205. }
    }

    /// A click on a side arrow turns the page. A click on a card equips that object.
    pub fn build_hit(&self, cursor: [f32; 2]) -> Option<Kind> {
        let focus = self.build.picker?;
        let p = super::Frame::new(self.size).local(cursor);
        // Keep the full hit target when a hovered card lifts.
        cards(focus, self.cards_top())
            .find(|(k, [x, y, w, h])| super::contains([*x, *y, *w, *h + if focus == *k { 8. } else { 0. }], p))
            .map(|(kind, _)| kind)
    }

    pub fn build_page_hit(&self, cursor: [f32; 2]) -> Option<i32> {
        let p = super::Frame::new(self.size).local(cursor);
        arrows(self.cards_top()).into_iter().find(|(_, r)| super::contains(*r, p)).map(|(step, _)| step)
    }
}

impl Canvas<'_> {
    fn object_symbol(&mut self, r: Rect, kind: Kind, tint: u32) {
        let name = match kind {
            Kind::Block => "ui_icons_box",
            Kind::BouncePad => "Bounce pad",
            Kind::Portal => "UI_AbilityIcons_C020_Portal",
            Kind::Accelerator => "UI_AbilityIcons_C019_Portal",
            Kind::ShieldWall | Kind::ShieldPlatform => "UI_AbilityIcons_Steven_Shield",
            Kind::Ship => "UI_AbilityIcons_C019_Ship",
            Kind::Trap => "UI_AbilityIcons_TJ_Trap",
            Kind::Jack => "UI_AbilityIcons_Harley_JackInTheBox",
            Kind::Ice => "UI_AbilityIcons_Velma_Vial",
            Kind::Electric => "UI_AbilityIcons_Garnet_Shock",
            Kind::Tunnel => "UI_AbilityIcons_Bugs_Tunnel",
        };
        let [x, y, w, h] = r;
        let area = if kind == Kind::ShieldPlatform { [x, y + h * 0.23, w, h * 0.54] } else { r };
        self.symbol(area, name, col(tint));
    }

    fn object_ghost(&mut self, [x, y, w, h]: Rect, kind: Kind, turns: u8) {
        let size = (w.min(h) * 0.86).clamp(28., 64.);
        let r = [x + (w - size) * 0.5, y + (h - size) * 0.5, size, size];
        self.turned_icon(r, turns, |c| {
            c.object_symbol(inset(r, -2.), kind, INK);
            c.object_symbol(r, kind, PAPER);
        });
    }

    fn object_picker(&mut self, menu: &SandboxMenu, kind: Kind) {
        let y = menu.cards_top();
        self.stage_caption([210., y - 65., 1180., 44.], 23., label::object(kind).1, PAPER);
        for (k, [x, t, w, h]) in cards(kind, y) {
            let hot = k == kind;
            let card = [x, t, w, h];
            self.slant([x, t + 6., w, h], 5., INK);
            self.slant(inset(card, if hot { -4. } else { -2. }), 5., if hot { PAPER } else { 0x7787f9 });
            self.slant(card, 5., if hot { SUN } else { 0x464fb8 });
            if !hot {
                self.dots(inset(card, 5.), 6., |_| w - 10., |_, v| 0.33 * (1. - v));
            }
            let tint = if hot && matches!(k, Kind::Block | Kind::BouncePad) { INK } else { 0xffffff };
            self.object_symbol([x + (w - 56.) / 2. + 2., t + 10., 56., 56.], k, tint);
            self.label([x + 3., t + 68., w - 10., 32.], label::object(k).0, 20., if hot { INK } else { PAPER }, 0.5);
        }
        for (step, r) in arrows(y) {
            self.stage_caption(r, 42., if step < 0 { "<" } else { ">" }, PAPER);
        }
        let dpad = if self.sony { "PS_DualSense_Icon_DPad_All" } else { "XB-Icon-DPAD" };
        for (i, (caption, key, icon)) in
            [(label::CHOOSE, "Q / E", dpad), (label::SELECT, "Enter", "XB-Icon-A"), (words::BACK, "Esc", "XB-Icon-B")]
                .into_iter()
                .enumerate()
        {
            let (key, icon) = if self.pad && icon == dpad && self.picture(icon).is_none() {
                (label::D_PAD, None)
            } else {
                (key, Some(icon))
            };
            self.prompt([545. + i as f64 * 170., y + 133., 170., 46.], caption, key, icon, 22., Prompt::Stage);
        }
    }
}
