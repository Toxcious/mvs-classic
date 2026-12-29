//! Match-space objective and hazard warnings. Read the current world after each step so
//! rollback removes a prediction's warning on the very next observation.
use super::gauntlet::{rect, text};
use super::replay_bar::BarStyle;
use super::{ElementList, Fonts, HudFrame, Rgba, World, custom_text, project};
use mvs_sim::world::custom_rules::Marker;

#[derive(Default, Debug)]
pub(super) struct Markers {
    zone: Option<[i32; 4]>,
    control: Option<(Rgba, Option<f64>)>,
    falls: Vec<Marker>,
    faults: Vec<String>,
}

impl Markers {
    pub(super) fn observe(&mut self, w: &World, team_colors: &[Rgba]) {
        self.zone = None;
        self.control = None;
        self.falls.clear();
        self.faults.clear();
        if w.flow.match_over || (w.setup.flow && !w.flow.match_started) {
            return;
        }
        if w.stage_logic().is_some_and(|s| s.fault.is_some()) {
            let stage = mvs_stage::package::for_stage(&w.data.stage).map(|p| p.name.as_str());
            self.faults.push(custom_text::stage_script_stopped(stage));
        }
        if w.custom_rules.is_active() {
            self.zone = w.objective_zone();
            self.control = w.objective_control().map(|(team, fraction)| (team_colors[team], fraction.map(f64::from)));
            self.falls.extend(w.custom_rules.markers());
            self.faults.extend(w.custom_rules.faults().map(custom_text::rule_stopped));
        }
    }

    pub(super) fn visible(&self) -> bool {
        self.zone.is_some() || !self.falls.is_empty() || !self.faults.is_empty()
    }

    pub(super) fn draw(&self, frame: &HudFrame, style: &BarStyle, fonts: &mut Fonts, out: &mut ElementList) {
        let size = frame.size.map(f64::from);
        let unit = (size[1] / 1080.0).max(0.5);
        let at = |x: f64, y: f64| {
            project(frame.camera, size, [0.0, -x, y])
                .filter(|p| p[0].abs() < 5.0 * size[0] && p[1].abs() < 5.0 * size[1])
        };
        if let Some([l, b, r, t]) = self.zone
            && let Some([x0, y0]) = at(f64::from(l), f64::from(t))
            && let Some([x1, y1]) = at(f64::from(r), f64::from(b))
        {
            let (x, y) = (x0.min(x1), y0.min(y1));
            let (width, height) = ((x1 - x0).abs(), (y1 - y0).abs());
            let (edge, progress) = self.control.unwrap_or(([0.12, 1.0, 0.77, 0.94], None));
            let mut fill = edge;
            fill[3] = 0.14;
            rect(out, 0, [x, y, width, height], fill);
            if let Some(frac) = progress {
                rect(out, 0, [x, y, width, 5.0 * unit], [0.0, 0.02, 0.06, 0.8]);
                rect(out, 0, [x, y, width * frac, 5.0 * unit], edge);
            }
            for side in [x, x + width] {
                rect(out, 0, [side, y, 3.0 * unit, height], edge);
            }
            rect(out, 0, [x, y + height, width, 5.0 * unit], edge);
        }
        for f in &self.falls {
            let (x, y, r) = (f64::from(f.x), f64::from(f.floor), f64::from(f.radius));
            let (Some([left, floor]), Some([right, _]), Some([_, top])) =
                (at(x - r, y), at(x + r, y), at(x, y + 600.0))
            else {
                continue;
            };
            let width = (right - left).abs();
            let x0 = left.min(right);
            let edge = [1.0, 0.24, 0.04, 0.96];
            let hot = [1.0, 0.88, 0.36, 1.0];
            rect(out, 0, [x0, top.min(floor), width, (floor - top).abs()], [1.0, 0.29, 0.1, 0.13]);
            rect(out, 0, [x0, floor - 5.0 * unit, width, 6.0 * unit], edge);
            if let Some(h) = f.height {
                let Some([_, y]) = at(x, f64::from(h)) else { continue };
                for (scale, color) in [(1.0, edge), (0.66, hot)] {
                    let d = width * scale;
                    rect(out, 0, [x0 + (width - d) / 2.0, y - d / 2.0, d, d], color);
                }
            } else {
                let remaining = f64::from(f.warning) * width;
                rect(out, 0, [x0 + (width - remaining) / 2.0, floor - 6.0 * unit, remaining, 8.0 * unit], hot);
                let center = x0 + width / 2.0;
                for (y, height) in [(47.0, 22.0), (20.0, 7.0)] {
                    rect(out, 0, [center - 3.5 * unit, floor - y * unit, 7.0 * unit, height * unit], hot);
                }
            }
        }
        for (i, message) in self.faults.iter().enumerate() {
            let y = (145.0 + 26.0 * i as f64) * unit;
            text(out, fonts, 1, style, [size[0] / 2.0, y], 0.5, 18.0 * unit, message, style.color);
        }
    }
}
