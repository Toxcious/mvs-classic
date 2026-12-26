//! Small, rigid models for package shots and held items. Resolve against the
//! creator's rig so a reflected shot or stolen item keeps its appearance.
use super::{Color, Deserialize, DrawEffects, Element, Plan, Point, element, linear};
use mvs_ui::canvas::Canvas;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prop {
    vertices: Vec<Point>,
    triangles: Vec<([u16; 3], Color)>,
    orient: Orientation,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Orientation {
    Fixed,
    Velocity,
    Spin,
}

impl Prop {
    pub(super) fn valid(&self) -> bool {
        (3..=1024).contains(&self.vertices.len())
            && (1..=512).contains(&self.triangles.len())
            && self.vertices.iter().flatten().all(|n| n.abs() <= 2000.)
            && self.triangles.iter().all(|(tri, _)| tri.iter().all(|&i| usize::from(i) < self.vertices.len()))
    }

    fn pose(&self, [vx, vy]: [f32; 2], time: f64) -> Vec<Point> {
        let (s, c) = match self.orient {
            Orientation::Velocity => f64::from(vy).atan2(f64::from(vx)).sin_cos(),
            Orientation::Spin => (time * std::f64::consts::TAU / 30.).sin_cos(),
            Orientation::Fixed => (0., 1.),
        };
        self.vertices
            .iter()
            .map(|&[x, y, z]| match self.orient {
                Orientation::Spin => [x * c - z * s, y, z * c + x * s],
                _ => [x * c - y * s, y * c + x * s, z],
            })
            .collect()
    }
}

impl Plan {
    pub(in crate::packages) fn draw_prop(
        &self,
        c: &mut Canvas<'_>,
        p: &mvs_data::Props,
        [x, y]: [f64; 2],
        velocity: [f32; 2],
        time: f64,
    ) -> bool {
        let Some(model) = p.get("@model").and_then(mvs_data::Value::as_str) else { return false };
        if let Some(rig) = p.get("@package").and_then(mvs_data::Value::as_str).and_then(|k| self.rig(k))
            && rig.draw_object(c, model, [x, y], velocity, time)
        {
            return true;
        }
        let Some(prop) = p
            .get("@package")
            .and_then(mvs_data::Value::as_str)
            .and_then(|k| self.rig(k))
            .and_then(|r| r.props.get(model))
        else {
            return false;
        };
        let points = prop.pose(velocity, time);
        let screen: Vec<_> = points.iter().map(|&[u, v, z]| c.to(x + u, y + v, z)).collect();
        let mut faces = Vec::with_capacity(prop.triangles.len());
        for (tri, color) in &prop.triangles {
            let [a, b, d] = tri.map(usize::from);
            let [Some(u), Some(v), Some(z)] = [screen[a], screen[b], screen[d]] else { continue };
            let [r, g, b0] = color.map(linear);
            faces.push((
                points[a][2] + points[b][2] + points[d][2],
                [u, v, z, z].map(|pos| mvs_ui::element::MeshVertex { pos, color: [r, g, b0, 1.], uv: [0.; 2] }),
            ));
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mesh = element(faces.into_iter().map(|(_, q)| q).collect());
        c.list.push(c.layer, None, DrawEffects::NONE, Element::Mesh(mesh));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prop_tracks_velocity_and_checks_indices() {
        let mut model = Prop {
            vertices: vec![[1., 0., 0.], [0., 1., 0.], [0.; 3]],
            triangles: vec![([0, 1, 2], [255; 3])],
            orient: Orientation::Velocity,
        };
        assert!(model.valid());
        assert_eq!(model.pose([0., -1.], 0.)[0][1], -1.);
        model.triangles[0].0[2] = 3;
        assert!(!model.valid());
    }
}
