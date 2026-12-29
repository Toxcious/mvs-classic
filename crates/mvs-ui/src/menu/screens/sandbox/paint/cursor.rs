//! UI_Cursor's translucent circle over the custom editor, with soft edges at any scale.
use super::canvas::{Canvas, INK, MINT, PAPER, alpha, col};

impl Canvas<'_> {
    pub(super) fn pad_cursor(&mut self, point: [f32; 2], hover: bool) {
        let [x, y] = self.local(point);
        // Keep the row label readable through the ring and its centre unambiguous over small controls.
        let radius = if hover { 24. } else { 19. };
        let tint = col(if hover { MINT } else { PAPER });
        let fill = alpha(tint, 0.18);
        let edge = col(INK);
        let section = |i: usize| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / 80.).sin_cos();
            [
                (0., tint),
                (1.7, tint),
                (2.8, edge),
                (3.8, fill),
                (radius - 4.5, fill),
                (radius - 3.5, edge),
                (radius - 2., tint),
                (radius + 0.5, tint),
                (radius + 1.5, edge),
                (radius + 3., alpha(edge, 0.)),
            ]
            .map(|(r, color)| self.vertex(x + c * r, y + s * r, color))
        };
        let mut quads = Vec::with_capacity(80 * 9);
        let mut prev = section(0);
        for i in 1..=80 {
            let next = section(i);
            for j in 1..next.len() {
                quads.push([prev[j - 1], next[j - 1], prev[j], next[j]]);
            }
            prev = next;
        }
        self.mesh(quads);
    }
}
