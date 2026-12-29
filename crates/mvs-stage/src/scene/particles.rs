//! Continuous stage emitters. A scene's maximum live count fixes the size of the renderer's sprite batch.
use serde::Deserialize;

pub const MAX_PARTICLES: usize = 1024;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    Glow,
    Spark,
    Smoke,
    Streak,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Emitter {
    pub shape: Shape,
    pub at: [f32; 3],
    #[serde(default)]
    pub spread: [f32; 3],
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default)]
    pub jitter: [f32; 3],
    #[serde(default)]
    pub acceleration: [f32; 3],
    pub rate: f32,
    pub lifetime: f32,
    /// The diameter at birth and at death, in cm.
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub end_color: Option<[f32; 4]>,
    #[serde(default)]
    pub seed: u32,
    pub object: Option<String>,
    pub phase: Option<i32>,
}

impl Emitter {
    pub fn capacity(&self) -> usize {
        (self.rate * self.lifetime).ceil() as usize
    }
}

fn tint([r, g, b, a]: [f32; 4]) -> bool {
    [r, g, b].into_iter().all(|v| (0.0..=16.0).contains(&v)) && (0.0..=1.0).contains(&a)
}

pub(super) fn validate(emitters: &[Emitter]) -> Result<(), String> {
    if emitters.len() > 32 {
        return Err("a scene can have at most 32 particle emitters".into());
    }
    let mut total = 0;
    for (i, e) in emitters.iter().enumerate() {
        if !super::valid(e.at) || !e.spread.into_iter().all(|v| (0.0..=1_000_000.0).contains(&v)) {
            return Err(format!("particle emitter {i} needs a finite position and nonnegative spread"));
        }
        if !e.velocity.into_iter().chain(e.acceleration).all(|v| v.abs() <= 10_000.)
            || !e.jitter.into_iter().all(|v| (0.0..=10_000.0).contains(&v))
        {
            return Err(format!(
                "particle emitter {i} needs velocity and acceleration within +/-10000 and jitter in 0..10000"
            ));
        }
        if !(0.1..=1024.0).contains(&e.rate) || !(0.01..=60.0).contains(&e.lifetime) {
            return Err(format!("particle emitter {i} needs rate 0.1..1024 and lifetime 0.01..60 seconds"));
        }
        if !e.size.into_iter().all(|v| (0.0..=500.0).contains(&v)) || e.size == [0.; 2] {
            return Err(format!("particle emitter {i} needs diameters 0..500 cm with at least one above zero"));
        }
        if !tint(e.color) || e.end_color.is_some_and(|c| !tint(c)) {
            return Err(format!("particle emitter {i} needs RGB in 0..16 and alpha in 0..1"));
        }
        total += e.capacity();
        if total > MAX_PARTICLES {
            return Err(format!("particle emitter {i} exceeds the scene budget of {MAX_PARTICLES} live particles"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::scene::Scene;

    #[test]
    fn emitters_share_one_budget_even_across_phases() {
        let mut scene: Scene = serde_json::from_str(
            r#"{"version":1,"particles":[
                {"shape":"glow","at":[0,0,0],"rate":511.5,"lifetime":1,"size":[3,0],"color":[1,2,3,1],"phase":1},
                {"shape":"smoke","at":[0,0,0],"rate":512,"lifetime":1,"size":[0,8],"color":[1,0,0,1],"phase":2}
            ]}"#,
        )
        .unwrap();
        let check = |s: &mut Scene| s.check_and_index(&Default::default());
        check(&mut scene).unwrap();
        scene.particles[0].rate = 512.1;
        assert!(check(&mut scene).unwrap_err().contains("1024"));
        scene.particles[0].rate = 1.;
        scene.particles[0].end_color = Some([0., 0., 0., 1.1]);
        assert!(check(&mut scene).unwrap_err().contains("alpha"));
        scene.particles[0].end_color = None;
        scene.particles[0].object = Some("missing".into());
        assert!(scene.check_bindings(None).unwrap_err().contains("missing"));
    }
}
