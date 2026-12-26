//! The package can choose a built-in particle surface and its numeric settings.
//! The draw key contains the settings and revision-scoped texture references,
//! so two emitters using the same installed source cannot alias in the cache.

use super::{Cosmetics, Deserialize, Player, Serialize, sheet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Surface {
    Rgba {
        #[serde(default)]
        overlay: bool,
        extent: Option<[f32; 2]>,
        #[serde(default)]
        offset: [f32; 2],
    },
    Contact {
        speed: [f32; 2],
        falloff: f32,
        intensity: f32,
        depth: f32,
    },
    Arc {
        frequency: f32,
        speed: f32,
        distortion: f32,
        falloff: f32,
        scale: [f32; 2],
        shift: [f32; 2],
        intensity: f32,
        fade: f32,
        base: f32,
        strength: f32,
    },
    Spike {
        scale: f32,
        base: f32,
        strength: f32,
    },
    Sweep {
        scale: [f32; 2],
        falloff: f32,
        strength: f32,
        depth: Option<f32>,
    },
    DoubleSweep {
        scale: [f32; 2],
        distortion: f32,
        strength: f32,
    },
    Tiles {
        columns: u8,
        rows: u8,
    },
    Shadow {
        scale: [f32; 2],
        shift: [f32; 2],
        speed: [f32; 2],
        distortion: f32,
        intensity: f32,
        strength: f32,
        depth: f32,
    },
    Flame {
        #[serde(default)]
        local: bool,
        #[serde(default = "flame_gain")]
        gain: f32,
        scale: [f32; 2],
        speed: [f32; 2],
        scale2: [f32; 2],
        speed2: [f32; 2],
        distortion: f32,
        base: f32,
        strength: f32,
        depth: f32,
    },
    Fog {
        scale: [f32; 2],
        speed: [f32; 2],
        speed2: [f32; 2],
        depth: f32,
        base: f32,
        falloff: f32,
        strength: f32,
        distortion: f32,
    },
    Burst {
        scale: [f32; 2],
        speed: [f32; 2],
        speed2: [f32; 2],
        depth: f32,
    },
    Wispy {
        depth: f32,
        distortion: f32,
    },
    EdgeStreak {
        scale: [f32; 2],
        falloff: f32,
        strength: f32,
        offset: f32,
        base: f32,
    },
    SmokeDissolve {
        #[serde(default)]
        green: bool,
        #[serde(default)]
        tint: Option<[f32; 3]>,
        scale: [f32; 2],
        speed: [f32; 2],
        falloff: f32,
        strength: f32,
        depth: f32,
        base: f32,
    },
    MaskTint {
        base: f32,
        #[serde(default)]
        green: bool,
    },
    EdgeFade {
        scale: [f32; 2],
        falloff: f32,
        strength: f32,
    },
    ScrollDissolve {
        scale: [f32; 2],
        speed: [f32; 2],
        intensity: f32,
        falloff: f32,
        fade: f32,
        depth: f32,
    },
    MaskedTrail {
        noise_scale: [f32; 2],
        noise_speed: [f32; 2],
        noise_power: f32,
        cloud_scale: [f32; 2],
        cloud_speed: [f32; 2],
        fade: f32,
        bias: f32,
        tint: [f32; 3],
        strength: f32,
    },
}

fn flame_gain() -> f32 {
    2.
}

impl Surface {
    fn slots(self) -> usize {
        match self {
            Self::Rgba { .. }
            | Self::Spike { .. }
            | Self::Tiles { .. }
            | Self::MaskTint { .. }
            | Self::EdgeFade { .. }
            | Self::ScrollDissolve { .. } => 1,
            Self::SmokeDissolve { .. }
            | Self::EdgeStreak { .. }
            | Self::Shadow { .. }
            | Self::Sweep { .. }
            | Self::Arc { .. } => 2,
            Self::MaskedTrail { .. }
            | Self::Wispy { .. }
            | Self::Flame { .. }
            | Self::DoubleSweep { .. }
            | Self::Contact { .. } => 3,
            Self::Fog { .. } => 5,
            Self::Burst { .. } => 7,
        }
    }

    pub(super) fn check(self, mesh: bool, ribbon: bool, textures: &[Option<String>]) -> Result<(), String> {
        if textures.len() != self.slots() || textures.iter().any(Option::is_none) {
            return Err(format!("surface expects {} local textures", self.slots()));
        }
        let uv = |v: [f32; 2]| v.into_iter().all(|n| (-64.0..=64.0).contains(&n));
        let power = |n: f32| (0.01..=32.0).contains(&n);
        let light = |n: f32| (0.0..=32.0).contains(&n);
        let spray = |scale, speed, speed2, depth| {
            !mesh && !ribbon && uv(scale) && uv(speed) && uv(speed2) && (0.1..=10000.).contains(&depth)
        };
        let valid = match self {
            Self::Rgba { extent, offset, overlay } => {
                !mesh
                    && !ribbon
                    && match extent {
                        Some(size) => {
                            overlay
                                && size.into_iter().all(|n| (1.0..=512.0).contains(&n))
                                && offset.into_iter().all(|n| (-1024.0..=1024.).contains(&n))
                        }
                        None => offset == [0.; 2],
                    }
            }
            Self::Spike { scale, base, strength } => !mesh && !ribbon && light(scale) && light(base) && light(strength),
            Self::Contact { speed, falloff, intensity, depth } => {
                !mesh
                    && !ribbon
                    && uv(speed)
                    && power(falloff)
                    && (0.0..=128.).contains(&intensity)
                    && (0.1..=10000.).contains(&depth)
            }
            Self::Arc { frequency, speed, distortion, falloff, scale, shift, intensity, fade, base, strength } => {
                mesh && !ribbon
                    && uv([frequency, speed])
                    && uv(scale)
                    && uv(shift)
                    && power(falloff)
                    && power(fade)
                    && (-1.0..=1.0).contains(&distortion)
                    && (0.0..=128.).contains(&intensity)
                    && light(base)
                    && light(strength)
            }
            Self::Sweep { scale, falloff, strength, depth } => {
                mesh && !ribbon
                    && uv(scale)
                    && power(falloff)
                    && light(strength)
                    && depth.is_none_or(|d| (0.1..=10000.).contains(&d))
            }
            Self::DoubleSweep { scale, distortion, strength } => {
                mesh && !ribbon && uv(scale) && (-1.0..=1.0).contains(&distortion) && (0.0..=512.).contains(&strength)
            }
            Self::Tiles { columns, rows } => mesh && !ribbon && (1..=32).contains(&columns) && (1..=32).contains(&rows),
            Self::Shadow { scale, shift, speed, distortion, intensity, strength, depth } => {
                spray(scale, speed, shift, depth)
                    && light(intensity)
                    && light(strength)
                    && (-1.0..=1.0).contains(&distortion)
            }
            Self::Flame { scale, speed, scale2, speed2, distortion, base, strength, depth, gain, .. } => {
                spray(scale, speed, speed2, depth)
                    && light(gain)
                    && uv(scale2)
                    && light(base)
                    && (0.0..=128.).contains(&strength)
                    && (-1.0..=1.0).contains(&distortion)
            }
            Self::Fog { scale, speed, speed2, depth, base, falloff, strength, distortion } => {
                spray(scale, speed, speed2, depth)
                    && light(base)
                    && power(falloff)
                    && light(strength)
                    && (-1.0..=1.0).contains(&distortion)
            }
            Self::Burst { scale, speed, speed2, depth } => spray(scale, speed, speed2, depth),
            Self::Wispy { depth, distortion } => {
                !ribbon && !mesh && (0.1..=10000.).contains(&depth) && (-1.0..=1.0).contains(&distortion)
            }
            Self::EdgeStreak { scale, falloff, strength, offset, base } => {
                !ribbon
                    && mesh
                    && uv(scale)
                    && power(falloff)
                    && light(strength)
                    && (-64.0..=64.0).contains(&offset)
                    && light(base)
            }
            Self::SmokeDissolve { scale, speed, falloff, strength, depth, base, tint, .. } => {
                !ribbon
                    && !mesh
                    && tint.is_none_or(|rgb| rgb.into_iter().all(light))
                    && uv(scale)
                    && uv(speed)
                    && power(falloff)
                    && light(strength)
                    && (0.1..=10000.).contains(&depth)
                    && light(base)
            }
            Self::MaskTint { base, .. } => !ribbon && light(base),
            Self::EdgeFade { scale, falloff, strength } => {
                mesh && !ribbon && uv(scale) && power(falloff) && light(strength)
            }
            Self::ScrollDissolve { scale, speed, intensity, falloff, fade, depth } => {
                if !mesh || ribbon {
                    return Err("scroll_dissolve requires a mesh".into());
                }
                uv(scale)
                    && uv(speed)
                    && light(intensity)
                    && power(falloff)
                    && power(fade)
                    && (0.1..=10000.).contains(&depth)
            }
            Self::MaskedTrail {
                noise_scale,
                noise_speed,
                noise_power,
                cloud_scale,
                cloud_speed,
                fade,
                bias,
                tint,
                strength,
            } => {
                if !ribbon || mesh {
                    return Err("masked_trail requires a ribbon".into());
                }
                uv(noise_scale)
                    && uv(noise_speed)
                    && uv(cloud_scale)
                    && uv(cloud_speed)
                    && power(noise_power)
                    && power(fade)
                    && (-1.0..=1.0).contains(&bias)
                    && tint.into_iter().all(light)
                    && light(strength)
            }
        };
        if !valid {
            return Err("surface parameter out of range".into());
        }
        Ok(())
    }

    pub(super) fn bind(
        self,
        player: &Player,
        prefix: &str,
        draw: &str,
        textures: &[Option<String>],
    ) -> Result<String, String> {
        let (columns, rows) = match self {
            Self::Tiles { columns, rows } => (columns, rows),
            _ => (1, 1),
        };
        let keys = textures
            .iter()
            .flatten()
            .map(|name| sheet::texture_key(player, prefix, name, columns, rows))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.key(&keys, draw))
    }

    fn key(self, keys: &[String], draw: &str) -> String {
        let settings = serde_json::to_string(&self).expect("finite surface parameters");
        format!("@surface:{settings}|{}|{draw}", keys.join(","))
    }
}

/// Split the internal draw key after stripping the emitter context suffix.
pub fn surface_material(path: &str) -> Option<(Surface, &str, &str)> {
    let (settings, rest) = path.strip_prefix("@surface:")?.split_once('|')?;
    let (keys, draw) = rest.split_once('|')?;
    let surface: Surface = serde_json::from_str(settings).ok()?;
    let first = keys.split(',').next()?;
    let (_, name) = Cosmetics::split_path(first)?;
    let prefix = &first[..first.len() - name.len()];
    if keys.split(',').count() != surface.slots()
        || !keys.split(',').all(|s| Cosmetics::split_path(s).is_some() && s.starts_with(prefix))
    {
        return None;
    }
    Some((surface, keys, draw))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mesh_tiles_require_a_bounded_sheet() {
        let images = [Some("$asset/tiles".to_owned())];
        let tiles = Surface::Tiles { columns: 4, rows: 2 };
        assert!(tiles.check(true, false, &images).is_ok());
        assert!(tiles.check(false, false, &images).is_err());
        assert!(tiles.check(true, false, &[]).is_err());
        for rows in [0, 33] {
            assert!(Surface::Tiles { columns: 2, rows }.check(true, false, &images).is_err());
        }
    }

    #[test]
    fn checked_surface_keys_keep_draw_context_and_revision() {
        let mesh = Surface::ScrollDissolve {
            scale: [1.; 2],
            speed: [-1.; 2],
            intensity: 2.,
            falloff: 1.,
            fade: 1.,
            depth: 1.,
        };
        let slots = [Some("$asset/texture".to_owned())];
        assert!(mesh.check(true, false, &slots).is_ok());
        assert!(mesh.check(false, true, &slots).is_err());
        assert!(mesh.check(true, false, &[None]).is_err());
        let local = format!("/UserModel/mod.example.fire/{}/smoke", "ab".repeat(32));
        let draw = mesh.key(std::slice::from_ref(&local), "/Game/Smoke?ctx=overlay");
        let (_, keys, path) = surface_material(draw.split_once('?').unwrap().0).unwrap();
        assert_eq!(path, "/Game/Smoke");
        assert_eq!(keys, local);
        assert!(surface_material(&mesh.key(&["/Game/Foreign".into()], path)).is_none());
        let trail = Surface::MaskedTrail {
            noise_scale: [1.; 2],
            noise_speed: [0.; 2],
            noise_power: 0.5,
            cloud_scale: [1.; 2],
            cloud_speed: [0.; 2],
            fade: 1.,
            bias: 0.,
            tint: [1.; 3],
            strength: 1.,
        };
        let three = vec![slots[0].clone(); 3];
        assert!(trail.check(false, true, &three).is_ok());
        assert!(trail.check(false, true, &slots).is_err());
        let mut bad = trail;
        if let Surface::MaskedTrail { ref mut noise_power, .. } = bad {
            *noise_power = f32::NAN;
        }
        assert!(bad.check(false, true, &three).is_err());
    }
    #[test]
    fn surfaces_are_closed_and_preserve_atlas_and_palette_controls() {
        let mut row = serde_json::json!({
            "material":"cloud","duration":0.5,"lifetime":{"values":[0.2]},
            "size":{"values":[1,1,1]},"color":{"values":[1,1,1]},"alpha":{"values":[1]},
            "batches":[{"at":0,"count":1}],
            "surface":{"kind":"mask_tint","base":0.1,"green":true},
            "motion":{"atlas":{"columns":2,"rows":2,"method":"random","changes":3}},
            "textures":["$asset/cloud"],
            "parameters":[{"curve":{"values":[0.2]}},{"curve":{"values":[0.1]}},
                {"curve":{"values":[0.0]}},{"team":true,"curve":{"values":[0.5]}}]
        });
        let parse = |v: &serde_json::Value| {
            serde_json::from_value::<super::super::Emitter>(v.clone()).is_ok_and(|e| e.validate().is_ok())
        };
        assert!(parse(&row));
        row["surface"]["shader"] = "guest".into();
        assert!(!parse(&row));
        row["surface"] = serde_json::json!({"kind":"burst","scale":[1,2],"speed":[0,1],"speed2":[1,0],"depth":8});
        assert!(!parse(&row));
        row["textures"] = serde_json::json!(vec!["$asset/cloud"; 7]);
        assert!(parse(&row));
        row["surface"]["depth"] = 0.into();
        assert!(!parse(&row));
    }
}
