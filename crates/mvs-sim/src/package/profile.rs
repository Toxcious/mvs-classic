//! The port's own starting values for a custom fighter. These are not beta defaults.
//! Missing manifest fields inherit individually. The compiler derives the inner capsule,
//! contact endpoints and animation rate from the same validated profile.
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub speed: f64,
    pub crouch_ratio: f64,
    pub jump: f64,
    pub jumps: u8,
    pub jump_height: f64,
    pub double_jump_height: f64,
    pub wall_jump_height: f64,
    pub fast_fall: f64,
    pub terminal: f64,
    pub throw_speed: f64,
    pub radius: f64,
    pub half_height: f64,
    pub crouched_half: f64,
    pub inset: f64,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            speed: 700.,
            crouch_ratio: 0.5,
            jump: 1400.,
            jumps: 2,
            jump_height: 260.,
            double_jump_height: 240.,
            wall_jump_height: 240.,
            fast_fall: 2400.,
            terminal: 1800.,
            throw_speed: 1500.,
            radius: 40.,
            half_height: 90.,
            crouched_half: 60.,
            inset: 4.,
        }
    }
}

impl Profile {
    pub(super) fn validate(&self) -> Result<(), String> {
        for (field, v, lo, hi) in [
            ("speed", self.speed, 100., 2000.),
            ("crouch_ratio", self.crouch_ratio, 0.05, 1.),
            ("jump", self.jump, 100., 3000.),
            ("jumps", f64::from(self.jumps), 1., 8.),
            ("jump_height", self.jump_height, 1., 2000.),
            ("double_jump_height", self.double_jump_height, 1., 2000.),
            ("wall_jump_height", self.wall_jump_height, 1., 2000.),
            ("terminal", self.terminal, 100., 6000.),
            ("fast_fall", self.fast_fall, self.terminal, 8000.),
            ("throw_speed", self.throw_speed, 1., 6000.),
            ("radius", self.radius, 10., 120.),
            ("half_height", self.half_height, self.radius, 240.),
            ("crouched_half", self.crouched_half, self.radius, self.half_height),
            ("inset", self.inset, 0., self.radius - 1.),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(format!("{field} must be in {lo}..={hi}"));
            }
        }
        Ok(())
    }
}
