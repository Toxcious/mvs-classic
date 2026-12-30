//! Marks for camera angles and panel headings. Each stroke uses a 24-unit square.

use super::{Camera, Element, INK, Paint, Symbol};
use crate::element::{BoxEl, MeshEl, MeshVertex};

impl Paint<'_> {
    pub(super) fn symbol(&mut self, mark: Symbol, x: f64, y: f64, side: f64, color: u32, outline: bool) {
        let r = [x - side / 2., y - side / 2., side, side];
        if matches!(mark, Symbol::Check)
            && let Some(pic) = self.menu.textures.get("ui_icons_checkmark")
        {
            self.push(Element::Box(BoxEl {
                geometry: self.geometry(r, 0.),
                texture: Some(pic.entry().to_owned()),
                tint: self.tint(color),
                uv: [0., 0., 1., 1.],
                ..Default::default()
            }));
            return;
        }
        let paths: &[&[[f64; 2]]] = match mark {
            Symbol::Stats => {
                &[&[[1., 21.], [23., 21.]], &[[5., 16.], [5., 10.]], &[[12., 16.], [12., 3.]], &[[19., 16.], [19., 7.]]]
            }
            Symbol::Display => &[&[[3., 19.], [3., 5.], [21., 5.], [21., 19.], [3., 19.]], &[[3., 14.], [21., 14.]]],
            Symbol::Close => &[&[[6., 6.], [18., 18.]], &[[6., 18.], [18., 6.]]],
            Symbol::Check => &[&[[3., 12.], [10., 19.], [21., 5.]]],
            Symbol::Eye => &[
                &[[1., 12.], [6., 7.], [12., 5.], [18., 7.], [23., 12.], [18., 17.], [12., 19.], [6., 17.], [1., 12.]],
                &[[10., 12.], [14., 12.]],
            ],
            Symbol::Shot(Camera::Match | Camera::Ledge | Camera::Follow(_)) => &[
                &[[1., 6.], [15., 6.], [15., 18.], [1., 18.], [1., 6.]],
                &[[15., 10.], [22., 6.], [22., 18.], [15., 14.]],
            ],
            Symbol::Shot(Camera::Split) => &[
                &[[16., 1.], [8., 23.]],
                &[[10., 5.], [2., 5.], [2., 19.], [5., 19.]],
                &[[19., 5.], [22., 5.], [22., 19.], [14., 19.]],
            ],
            Symbol::Shot(Camera::Wide) => {
                &[&[[1., 12.], [23., 12.]], &[[6., 7.], [1., 12.], [6., 17.]], &[[18., 7.], [23., 12.], [18., 17.]]]
            }
            Symbol::Shot(Camera::Low) => &[&[[2., 18.], [21., 5.]], &[[12., 5.], [21., 5.], [21., 14.]]],
            Symbol::Shot(Camera::Sky) => &[&[[2., 5.], [21., 18.]], &[[12., 18.], [21., 18.], [21., 9.]]],
            Symbol::Shot(Camera::Free) => &[
                &[[1., 12.], [23., 12.]],
                &[[12., 1.], [12., 23.]],
                &[[5., 8.], [1., 12.], [5., 16.]],
                &[[19., 8.], [23., 12.], [19., 16.]],
                &[[8., 5.], [12., 1.], [16., 5.]],
                &[[8., 19.], [12., 23.], [16., 19.]],
            ],
        };
        let thick = if matches!(mark, Symbol::Stats | Symbol::Close | Symbol::Check) { 3.8 } else { 2.45 };
        // At 720p a glyph can be only 17 pixels wide. The line shader's wide feather
        // swallows its two-pixel core, so batch solid strokes and snap the straight edges.
        let scale = self.layout.scale * side / 24.;
        let [left, top, _, _] = r.map(|v| v * self.layout.scale);
        let mut quads = Vec::with_capacity(24);
        for rim in [true, false] {
            if rim && !outline {
                continue;
            }
            let tint = self.tint(if rim { INK } else { color });
            let half =
                (thick * scale).round().max(2.) / 2. + if rim { (2.1 * self.layout.scale).round().max(1.) } else { 0. };
            for path in paths {
                for edge in path.windows(2) {
                    let [x0, y0] = edge[0];
                    let [x1, y1] = edge[1];
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let size = half / dx.hypot(dy);
                    let (u, v) = (dx * size, dy * size);
                    let vertex = |x: f64, y: f64, end: f64, side: f64| {
                        let px = left + x * scale + u * end - v * side;
                        let py = top + y * scale + v * end + u * side;
                        let pos = if dx == 0. || dy == 0. { [px.round(), py.round()] } else { [px, py] };
                        MeshVertex { pos, color: tint, ..Default::default() }
                    };
                    quads.push([
                        vertex(x0, y0, -1., -1.),
                        vertex(x1, y1, 1., -1.),
                        vertex(x0, y0, -1., 1.),
                        vertex(x1, y1, 1., 1.),
                    ]);
                }
            }
        }
        self.push(Element::Mesh(MeshEl { tint: [1.; 4], quads: quads.into(), ..Default::default() }));
    }
}
