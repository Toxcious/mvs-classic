//! A single scoreboard and a single set of labels over a spectator's two cameras.
//! Each view keeps its own projection for widgets that occupy space in the level.

use mvs_render::renderer::Panel;
use mvs_view::Camera;

use super::{DrawEffects, Element, ElementList, PaintGeometry, project};
use crate::element::{LineEl, Zone};

/// Cameras projected onto the whole window, offset so their centres match the post pass.
pub struct Views<'a> {
    main: &'a Camera,
    pair: Option<[Camera; 2]>,
    size: [f64; 2],
}

impl<'a> Views<'a> {
    pub fn new(main: &'a Camera, right: Option<&Camera>, size: [u32; 2]) -> Self {
        let shift = |camera: &Camera, panel: Panel| {
            let mut camera = camera.clone();
            for row in &mut camera.view_to_clip {
                row[0] += 2.0 * panel.offset(1.0) * row[3];
            }
            camera
        };
        let pair = right.map(|r| [shift(main, Panel::Left), shift(r, Panel::Right)]);
        Self { main, pair, size: size.map(f64::from) }
    }

    pub fn panels(&self) -> impl Iterator<Item = (&Camera, Option<Panel>)> {
        let views = match &self.pair {
            Some([l, r]) => [Some((l, Some(Panel::Left))), Some((r, Some(Panel::Right)))],
            None => [Some((self.main, None)), None],
        };
        views.into_iter().flatten()
    }

    /// Keep a tracked fighter's name in their own half. Other targets use the camera that frames
    /// them closest to its centre. An off-screen target must never drift into the other picture.
    fn pick(&self, slot: Option<usize>, p: [f64; 3]) -> Option<(&Camera, [f64; 2])> {
        let [w, h] = self.size;
        let mut best = None;
        let mut distance = f64::INFINITY;
        for (index, (camera, panel)) in self.panels().enumerate() {
            let Some([x, y]) = project(camera, self.size, p) else { continue };
            if let Some(side) = panel {
                let edge = Panel::edge(self.size, y);
                if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) || (x < edge) != (side == Panel::Left) {
                    continue;
                }
                if slot == Some(index) {
                    return Some((camera, [x, y]));
                }
                let d = (x - 0.5 * w - side.offset(w)).powi(2) + (y - 0.5 * h).powi(2);
                if d >= distance {
                    continue;
                }
                distance = d;
            }
            best = Some((camera, [x, y]));
        }
        best
    }

    /// The camera for a fighter's two anchors at their shared world point.
    pub fn for_player(&self, slot: usize, p: [f64; 3]) -> Option<&Camera> {
        // Even a single lens can turn away from a fighter in free flight. Reject a point
        // behind the eye before its projected tag can reappear mirrored on the stage.
        self.pick(Some(slot), p).map(|t| t.0)
    }

    pub(super) fn project(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        if self.pair.is_none() {
            return project(self.main, self.size, p);
        }
        self.pick(None, p).map(|t| t.1)
    }

    pub(super) fn divider(&self, list: &mut ElementList) {
        if self.pair.is_none() {
            return;
        }
        let [_, h] = self.size;
        let point = |y| [Panel::edge(self.size, y), y];
        let geometry = PaintGeometry { size: self.size, transform: [1., 0., 0., 1., 0., 0.] };
        for (width, color) in [(12., [0.005, 0.019, 0.073, 1.]), (4., [0.65, 0.95, 1., 1.])] {
            let line =
                LineEl { geometry, points: vec![point(-12.), point(h + 12.)], color, thickness: width * h / 900. };
            list.push(0, None, DrawEffects::NONE, Element::Line(line));
        }
    }
}

/// Cut world-space elements added by one camera to its visible area.
pub fn clip(list: &mut ElementList, from: usize, panel: Option<Panel>, size: [u32; 2]) {
    let Some(side) = panel.filter(|_| from < list.elements.len()) else { return };
    let [a, b, c, d] = side.corners(size.map(f64::from));
    let zone = Zone::from([a, b, d, c]);
    for element in &mut list.elements[from..] {
        element.zone = Some(zone.clone());
    }
}
