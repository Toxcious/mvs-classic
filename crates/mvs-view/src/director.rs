//! (the port's own) The KO cam's director: a `FreeCam` driven along the path a dry run of the match's last seconds
//! found, laid over the match camera's rig (the rig keeps running underneath, so the build's shake and ring-out
//! anchor hold apply).
//!
//! The path's points are UE cm on the stage, its ticks the match's. The KO cam's H1 camera track fills `frame`;
//! the prep commit settles the shapes only.

use crate::free_cam::FreeCam;

/// One sampled tick of the dry run.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorKey {
    /// The match tick (fractional ticks interpolate between keys).
    pub tick: f64,
    /// The hitter's position, None where the ring-out had no recent attacker.
    pub hitter: Option<[f64; 3]>,
    /// The fighter rung out.
    pub victim: [f64; 3],
}

/// What the dry run found, in tick order.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorPath {
    pub keys: Vec<DirectorKey>,
    /// The tick of the match-winning ring-out.
    pub ko_tick: f64,
    /// Where the victim crossed the blast zone, UE cm.
    pub blast: [f64; 3],
    /// The game camera's distance from the stage's plane at the start of the path, cm.
    pub game_dist: f64,
}

/// The KO cam's camera over one path.
#[derive(Clone, Debug)]
pub struct Director {
    path: DirectorPath,
}

impl Director {
    pub fn new(path: DirectorPath) -> Director {
        Director { path }
    }

    pub fn path(&self) -> &DirectorPath {
        &self.path
    }

    /// The free camera at `tick` (fractional: the frame's alpha between two ticks).
    pub fn frame(&self, tick: f64) -> FreeCam {
        let _ = tick;
        FreeCam::new(0.0, 0.0, 1.0)
    }
}
