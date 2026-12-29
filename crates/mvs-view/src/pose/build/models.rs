//! Lab props have no fighter owner. Bind their original components and idles
//! to the prepared Lab cast, sharing a single pose per kind across all copies.
//! Particle-only pieces follow the layout in mvs-render.

use crate::actor_view::{IDENT, SkinnedActor, StaticView, Xform, comp_of, place_under};
use crate::actors::{ActorHost, mat_xform, xform_mat};
use crate::frame::{ActorPose, MeshPose};
use crate::skins::{Variant, skin_of};
use mvs_sim::World;
use mvs_sim::sandbox::build::{self, Kind};
use mvs_vfx::math::{compose_rows, rotation_rows};
use std::collections::BTreeMap;

const PAD: &str = "BouncePad_SpawnedActor_C.SkeletalMesh";

#[derive(Debug, Default)]
pub(crate) struct Models {
    models: BTreeMap<Kind, Option<Model>>,
    pub(crate) editing: bool,
}

#[derive(Debug, Default)]
struct Model {
    body: Option<SkinnedActor>,
    cheese: Option<(SkinnedActor, Xform)>,
    meshes: Vec<MeshPose>,
    sample: Option<(i32, Option<i32>)>,
}

fn skeletal(host: &ActorHost<'_>, key: &str, name: &str) -> Option<SkinnedActor> {
    let (path, slots) = host.draws.get(key)?.actor(name, Some("blue"))?;
    Some(SkinnedActor::new(host.mesh(&path)?, &slots))
}

impl Model {
    fn new(host: &ActorHost<'_>, w: &World, kind: Kind) -> Option<Self> {
        let mut model = Self::default();
        let yaw = rotation_rows(0., -std::f64::consts::FRAC_PI_2, 0.);
        let class = |key: &str, name: &str| w.data.chars.get(key)?.fighter.actors.as_ref()?.get(name);
        let half = f64::from(kind.size()[1]) * 0.5;
        let body = match kind {
            Kind::Portal => {
                let def = class("rick", "AutoTeleportPortal_C")?;
                let lay = crate::rick::portal_layout(&def.components)?;
                let mut portal = StaticView::of_char(host, "rick", "SM_C020Portal")?;
                if let Some(colour) = host.palette.get(1) {
                    portal.set_vector("Original", [colour[0], colour[1], colour[2], 1.]);
                }
                portal.set(&Xform { loc: lay.mesh_rel, rot: lay.mesh_rot, scale: lay.mesh_scale.map(|s| s * 0.5) });
                portal.draw(&mut model.meshes);
                return Some(model);
            }
            Kind::BouncePad => {
                let def = mvs_sim::world::flow::items_data_of(w)?.actors.get("BouncePad_SpawnedActor_C")?;
                let c = comp_of(&def.components, "SkeletalMesh")?;
                let mut pad = SkinnedActor::item(host, PAD)?;
                // The root is Box1. The bottom of its box sits on the floor.
                pad.set(&place_under(&c, &IDENT, 1., 0., 32. - half));
                pad
            }
            Kind::Ship => {
                let def = class("morty", "C019_Ship_C")?;
                let c = comp_of(&def.components, "Ship_Skelmesh")?;
                let mut ship = skeletal(host, "morty", "C019_Ship_C")?;
                // All six deck boxes are 568 cm below the root with a half
                // height of 24. Align their upper face with the Lab solid.
                ship.set(&place_under(&c, &yaw, 1., 0., half + 544.));
                for m in ship.mats.iter_mut().flatten() {
                    crate::pose::set_scalar(m, "Reveal", 0.);
                }
                ship.draw(&mut model.meshes);
                return Some(model);
            }
            Kind::ShieldWall | Kind::ShieldPlatform => {
                let name = if kind == Kind::ShieldWall { "Steven_ShieldActor_C" } else { "Steven_ShieldActor_Up_C" };
                let c = comp_of(&class("steven", name)?.components, "SkeletalMesh")?;
                let mut shield = skeletal(host, "steven", "Steven_SeparateShield_SkelMesh")?;
                shield.set(&Xform { loc: [0.; 3], rot: compose_rows(&c.rot, &yaw), scale: c.rs });
                shield
            }
            Kind::Jack => {
                let def = class("harley", "HarleyJackInTheBox_C")?;
                let c = comp_of(&def.components, "SkeletalMesh")?;
                let d = host.draws.get("harley")?;
                let (path, _) = d.actor("HarleyQuinn_JackInTheBox_SkelMesh", None)?;
                let info = host.mesh(&path)?;
                let skin = skin_of(&w.data.chars.get("harley")?.fighter, d, None).ok()?;
                let mut slots = d.set(&skin.name, "JackInTheBox", Variant::Blue).ok()?;
                d.pad_own(&mut slots, &info);
                let mut jack = SkinnedActor::new(info, &slots);
                jack.set(&Xform { loc: [0., 0., -half], rot: yaw, scale: c.rs });
                jack
            }
            Kind::Trap => {
                let def = class("tomandjerry", "MouseTrap_SpawnedActor_C")?;
                let c = comp_of(&def.components, "MouseTrapMesh")?;
                let mut trap = skeletal(host, "tomandjerry", "MouseTrap")?;
                // The mesh hangs below the trap actor's spawn point. Keep
                // its depth but put the base on the bottom of the selection.
                trap.set(&place_under(&c, &yaw, 1., 0., -half - c.rl[2]));
                let cheese = skeletal(host, "tomandjerry", "Cheese")?;
                let rel = comp_of(&def.components, "Cheese")?;
                model.cheese = Some((cheese, Xform { loc: rel.rl, rot: rel.rot, scale: rel.rs }));
                trap
            }
            _ => return None,
        };
        model.body = Some(body);
        Some(model)
    }

    fn pose(&mut self, host: &mut ActorHost<'_>, kind: Kind, tick: i32, trigger: Option<i32>) {
        let Some(body) = &mut self.body else { return };
        // A placed object rearms instead of disappearing. Play the contact
        // motion, skipping the disappearing tail of Harley's explosion.
        let duration = match kind {
            Kind::BouncePad => 70,
            Kind::Trap => 28,
            Kind::Jack => 18,
            _ => 0,
        };
        let age = trigger.map(|t| tick.saturating_sub(t)).filter(|n| (0..duration).contains(n));
        if self.sample == Some((tick, age)) {
            return;
        }
        let active = age.is_some();
        let clip = match kind {
            Kind::BouncePad => {
                let name = if active { "BouncePad_01_Bounce" } else { "BouncePad_01_Idle" };
                host.item_clip(PAD, Some(name))
            }
            _ => {
                let (ch, name) = match kind {
                    Kind::ShieldWall => ("steven", "Steven_Shield_Idle"),
                    Kind::ShieldPlatform => ("steven", "Steven_Shield_Enter"),
                    Kind::Jack if active => ("harley", "JackInTheBox_Special_Explode"),
                    Kind::Jack => ("harley", "JackInTheBox_Special_Idle"),
                    Kind::Trap if active => ("tomandjerry", "MouseTrap_SnapFast"),
                    Kind::Trap => ("tomandjerry", "MouseTrap_Idle"),
                    _ => return,
                };
                host.clips.get_mut(ch).and_then(|clips| {
                    let i = clips.get(name)?;
                    Some((clips, i))
                })
            }
        };
        if let Some((clips, i)) = clip {
            // The up shield holds the final frame of Enter.
            let held = kind == Kind::ShieldPlatform;
            let t = if held { clips.clips[i].anim.length } else { f64::from(age.unwrap_or(tick)) / 60. };
            body.play(clips, i, t, !held && !active);
        }
        self.meshes.clear();
        body.draw(&mut self.meshes);
        if !active
            && let Some((cheese, rel)) = &mut self.cheese
            && let Some(root) = body.bone("Root").and_then(|i| body.bone_world(i))
        {
            cheese.set(&mat_xform(&crate::math::mul(&xform_mat(&root), &xform_mat(rel))));
            cheese.draw(&mut self.meshes);
        }
        self.sample = Some((tick, age));
    }
}

/// Turn every basis vector and the asset's own local offset before moving
/// the piece to its world centre. Each copy keeps the shared rig untouched.
fn place_mesh(m: &mut [f32; 12], b: build::Block) {
    if b.turns != 0 {
        for i in 4..8 {
            [m[i], m[i + 4]] = super::build_turn(b.turns, m[i], m[i + 4]);
        }
    }
    m[7] -= b.x;
    m[11] += b.y;
}

impl Models {
    pub(crate) fn present(
        &mut self,
        host: &mut ActorHost<'_>,
        w: &World,
        hidden: Option<usize>,
        actors: &mut Vec<ActorPose>,
    ) {
        for (i, b) in build::blocks(w).iter().enumerate() {
            if hidden == Some(i)
                || matches!(b.kind, Kind::Block | Kind::Accelerator | Kind::Tunnel | Kind::Ice | Kind::Electric)
            {
                continue;
            }
            let model = self.models.entry(b.kind).or_insert_with(|| {
                let m = Model::new(host, w, b.kind);
                if m.is_none() {
                    eprintln!("warning: Lab Tools: missing model for {:?}", b.kind);
                }
                m
            });
            let Some(model) = model else { continue };
            let trigger = if self.editing { None } else { build::triggered_at(w, i) };
            model.pose(host, b.kind, w.flow.tick, trigger);
            let mut meshes = model.meshes.clone();
            let b = if self.editing { *b } else { build::visible(w, i) };
            for m in &mut meshes {
                place_mesh(&mut m.to_world, b);
            }
            actors.push(ActorPose { meshes, build_bounds: Some([b.x, b.y, b.w, b.h]), ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_turns_the_basis_and_offset_about_the_piece_centre() {
        let local = [2., 0., 0., -40., 0., 3., 0., -15., 0., 0., 4., 25.];
        let cases = [
            ([3., 0., 0., 4.], [-15., 25.]),
            ([0., -4., 3., 0.], [-25., -15.]),
            ([-3., 0., 0., -4.], [15., -25.]),
            ([0., 4., -3., 0.], [25., 15.]),
        ];
        for (turns, (basis, offset)) in (0..4).zip(cases) {
            let b = build::Block { kind: Kind::Jack, turns, x: -300., y: 120., w: 100., h: 100. };
            let mut placed = local;
            place_mesh(&mut placed, b);
            assert_eq!(placed[..4], local[..4]);
            assert_eq!([placed[5], placed[6], placed[9], placed[10]], basis);
            assert_eq!([placed[7] + b.x, placed[11] - b.y], offset);
        }
    }
}
