//! The port's own starting values for a custom fighter. These are not beta defaults.
//! Missing manifest fields inherit individually. The compiler derives the inner capsule,
//! contact endpoints and animation rate from the same validated profile.
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub spot_dodge_frames: Option<u8>,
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
            spot_dodge_frames: None,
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
        // Preserve the movement and branch windows in the first 27 frames.
        if let Some(frames) = self.spot_dodge_frames
            && !(27..=120).contains(&frames)
        {
            return Err(format!("spot_dodge_frames {frames} must be in 27..=120"));
        }
        // Match the unsigned motion field range. A positive scale and capsule are
        // needed for divisions, and the inset must leave a real inner capsule.
        let max = f64::from(u16::MAX);
        for (field, v, lo, hi) in [
            ("speed", self.speed, 1., max),
            ("crouch_ratio", self.crouch_ratio, 0., max / self.speed),
            ("jump", self.jump, 0., max),
            ("jumps", f64::from(self.jumps), 0., f64::from(u8::MAX)),
            ("jump_height", self.jump_height, 1., max),
            ("double_jump_height", self.double_jump_height, 1., max),
            ("wall_jump_height", self.wall_jump_height, 1., max),
            ("terminal", self.terminal, 1., max),
            ("fast_fall", self.fast_fall, 1., max),
            ("throw_speed", self.throw_speed, 0., max),
            ("radius", self.radius, 1., max),
            ("half_height", self.half_height, self.radius, max),
            ("crouched_half", self.crouched_half, self.radius, self.half_height),
            ("inset", self.inset, 0., self.radius - 1.),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(format!("{field} {v} must be in {lo}..={hi}"));
            }
        }
        Ok(())
    }
}
