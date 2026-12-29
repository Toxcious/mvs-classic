//! The left stick uses the same pointer hit tests as a mouse in the full editor.
use super::{DPAD, Input, LEFT_STICK_DEAD_ZONE, MENU, SandboxMenu};
use mvs_ui::menu::screens::sandbox::paint::{Hit, hit};

#[derive(Default)]
pub(super) struct Cursor {
    pub speed: Option<f64>,
    velocity: [f64; 2],
    clicking: bool,
}

impl Cursor {
    pub(super) fn dismiss(&mut self, menu: &mut SandboxMenu, out: &mut Vec<Input>) {
        menu.pad_cursor = None;
        self.velocity = [0.; 2];
        if std::mem::take(&mut self.clicking) {
            out.push(Input::Release);
        }
    }

    pub(super) fn update(
        &mut self,
        menu: &mut SandboxMenu,
        pressed: u32,
        down: u32,
        axes: [f64; 4],
        dt: f64,
        out: &mut Vec<Input>,
    ) {
        // A D-pad or page command gives focus back to the rows until the stick moves again.
        if !menu.pad
            || !menu.open
            || menu.placing
            || menu.free
            || menu.typing.is_some()
            || down & DPAD != 0
            || pressed & (MENU | 2 | 0xf0) != 0
            || menu.size.iter().any(|d| !d.is_finite() || *d < 1.)
        {
            self.dismiss(menu, out);
            return;
        }
        let [w, h] = menu.size;
        let mut point = menu.pad_cursor.unwrap_or([w / 2., h / 2.]);
        let direction = [axes[0], axes[1]]
            .map(|v| if v.is_finite() && v.abs() > LEFT_STICK_DEAD_ZONE { v.clamp(-1., 1.) } else { 0. });
        if direction != [0.; 2] {
            // UI_Cursor's 60 Hz response, speed preference and hover friction.
            let dt = dt.clamp(0., 0.1);
            let keep = 0.5f64.powf(dt * 60.);
            let scale = f64::from((w / 1920.).min(h / 1080.));
            let hover = !matches!(hit(menu, menu.size, point), None | Some(Hit::Dismiss));
            let speed = 1100. * self.speed.unwrap_or(1.).clamp(0.5, 1.5) * if hover { 0.55 } else { 1. };
            for i in 0..2 {
                self.velocity[i] = direction[i] + (self.velocity[i] - direction[i]) * keep;
                let edge = 10f32.min(menu.size[i] / 2.);
                point[i] = (point[i] + (self.velocity[i] * speed * scale * dt) as f32).clamp(edge, menu.size[i] - edge);
            }
            menu.pad_cursor = Some(point);
            out.push(Input::Pointer(point));
        } else {
            // Stop exactly on a thumb or small +/- target when the stick springs back.
            self.velocity = [0.; 2];
        }
        if down & 1 == 0 && std::mem::take(&mut self.clicking) {
            out.push(Input::Release);
        }
        if pressed & 1 != 0 && menu.pad_cursor.is_some() {
            self.clicking = true;
            out.push(Input::Click(point));
        }
    }
}
