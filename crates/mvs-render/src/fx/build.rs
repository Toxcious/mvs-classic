//! (the port's own) The Build palette uses the original abilities' standing
//! effects, without spawning fighters, projectiles or their gameplay timers.
use super::attach::{att, xyz};
use super::{FloorDecal, Fx, LAB_EFFECTS, PLAYER_RESERVE, STEP, chars};
use mvs_data::{Value, fighter::ActorDef};
use mvs_sim::World;
use mvs_sim::sandbox::build::{Block, Kind, blocks, visible};
use mvs_vfx::math::{IDENTITY, rotation_rows};
use mvs_vfx::{Attachment, Player, RandomStream, SystemId};
use mvs_view::build_turn;
use std::f64::consts::FRAC_PI_2;

#[derive(Default)]
pub(super) struct Pieces {
    hidden: Option<usize>,
    editing: bool,
    slots: Vec<Option<Effect>>,
}

struct Effect {
    anchor: Block,
    system: SystemId,
    decal: Option<FloorDecal>,
}

impl Fx {
    /// Switch the lift effect between its dock and moving platform before
    /// drawing. Recreate it so a paused transition never needs a sim step.
    pub fn editing_build(&mut self, editing: bool) {
        if self.build.editing != editing {
            self.build.editing = editing;
            for slot in &mut self.build.slots {
                if let Some(e) = slot
                    && e.anchor.kind == Kind::Ship
                {
                    self.player.release(e.system);
                    *slot = None;
                }
            }
        }
    }

    /// Match the poser's hidden original during an edit.
    pub fn hide_build_block(&mut self, index: Option<usize>) {
        self.build.hidden = index;
    }
}

impl Pieces {
    pub(super) fn clear(&mut self, player: &mut Player) {
        for effect in self.slots.drain(..).flatten() {
            player.release(effect.system);
        }
        self.hidden = None;
    }

    /// The editor changes the layout between ticks, even when the fight is frozen.
    pub(super) fn frame(&mut self, player: &mut Player, w: &World, decals: &mut Vec<FloorDecal>) {
        let layout = blocks(w);
        if layout.is_empty() {
            if !self.slots.is_empty() {
                self.clear(player);
            }
            return;
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Some(e) = slot
                && (layout.get(i) != Some(&e.anchor) || !player.alive(e.system))
            {
                player.release(e.system);
                *slot = None;
            }
        }
        self.slots.resize_with(layout.len(), || None);
        let previous = player.transient_limit;
        player.transient_limit = Some(LAB_EFFECTS - PLAYER_RESERVE);
        for (i, (&anchor, slot)) in layout.iter().zip(&mut self.slots).enumerate() {
            if slot.is_none() && !player.transient_full() {
                *slot = effect(player, w, i, anchor, self.editing);
            }
            if let Some(e) = slot {
                let shown = self.hidden != Some(i);
                player.set_visible(e.system, shown);
                if shown && let Some(decal) = &e.decal {
                    decals.push(decal.clone());
                }
            }
        }
        player.transient_limit = previous;
    }

    pub(super) fn lifts(&self, player: &mut Player, w: &World) {
        if self.editing {
            return;
        }
        let layout = blocks(w);
        for (i, slot) in self.slots.iter().enumerate() {
            if let Some(e) = slot
                && e.anchor.kind == Kind::Ship
                && layout.get(i) == Some(&e.anchor)
            {
                let piece = visible(w, i);
                if let Some(mut at) = rings(w, piece) {
                    orient(piece, &mut at.loc, &mut []);
                    player.attach(e.system, &at);
                }
            }
        }
    }
}

fn class<'a>(w: &'a World, owner: &str, name: &str) -> Option<&'a ActorDef> {
    w.data.chars.get(owner)?.fighter.actors.as_ref()?.get(name)
}

/// Turn the origin and each local axis together about the object's centre.
fn orient(b: Block, loc: &mut [f64; 3], rows: &mut [f64]) {
    if b.turns == 0 {
        return;
    }
    let (cy, cz) = (-f64::from(b.x), f64::from(b.y));
    let [y, z] = build_turn(b.turns, loc[1] - cy, loc[2] - cz);
    loc[1] = cy + y;
    loc[2] = cz + z;
    for axis in rows.as_chunks_mut::<3>().0 {
        [axis[1], axis[2]] = build_turn(b.turns, axis[1], axis[2]);
    }
}

fn rings(w: &World, b: Block) -> Option<Attachment> {
    let c = class(w, "morty", "C019_Ship_C")?;
    let mesh = mvs_view::actor_view::comp_of(&c.components, "Ship_Skelmesh")?;
    let right = rotation_rows(0., -FRAC_PI_2, 0.);
    // The top deck is 544 cm below the actor. Morty's rings follow the mesh.
    let top = f64::from(b.y + b.kind.size()[1] * 0.5);
    let mut loc = mvs_view::actor_view::place_under(&mesh, &right, 1., f64::from(b.x), top + 544.).loc;
    loc[2] += 105. * mesh.rs[2];
    Some(att(loc, &right, None))
}

fn effect(player: &mut Player, w: &World, i: usize, anchor: Block, editing: bool) -> Option<Effect> {
    let piece = if editing { anchor } else { visible(w, i) };
    let Block { x, y, kind, .. } = piece;
    let h = kind.size()[1];
    let (x, y, base) = (f64::from(x), f64::from(y), f64::from(y - h * 0.5));
    let at = |z, rot, scale| att([0., -x, z], rot, Some(scale));
    let right = rotation_rows(0., -FRAC_PI_2, 0.);
    let mut decal = None;
    let (name, mut place) = match kind {
        // Rick's opening burst expires. The portal mesh itself carries the looping material.
        Kind::Portal => return None,
        Kind::Accelerator => ("PS_C019_SPFAIR_Portal_Outro01_Looping", at(y, &right, [0.4, 0.4, 0.8])),
        Kind::Ship => ("PS_C019_ShipRings", rings(w, piece)?),
        Kind::Trap => {
            let trap = class(w, "tomandjerry", "MouseTrap_SpawnedActor_C")?;
            let mesh = mvs_view::actor_view::comp_of(&trap.components, "MouseTrapMesh")?;
            let mut loc = mvs_view::actor_view::place_under(&mesh, &right, 1., x, base - mesh.rl[2]).loc;
            loc[2] += 10. * mesh.rs[2];
            ("PS_TomJerryMouseTrapAura", att(loc, &right, Some(mesh.rs.map(|s| s * 0.75))))
        }
        Kind::Jack => ("PS_HarleyBalloons", at(y, &IDENTITY, [1.; 3])),
        Kind::Ice => {
            let dc = class(w, "velma", "SlowtoStunGrenade_C")?.components.get("Decal")?.as_obj()?;
            // The original actor places the decal 150 cm below its root and the fog 50 cm lower.
            decal = Some(chars::steven::zone_decal(
                dc,
                chars::velma::SLOW_DECAL,
                -1 - i as i32,
                1.,
                1.,
                (x, base + 150.),
                1.,
            ));
            ("PS_Velma_SlowImpact", at(base - 50., &IDENTITY, [1.; 3]))
        }
        Kind::Electric => {
            let vfx = class(w, "garnet", "GarnetElectricZone_C")?.components.get("VFX")?.as_obj()?;
            let name = vfx.get("Template").and_then(Value::as_str)?;
            (name, at(base, &IDENTITY, xyz(vfx.get("RelativeScale3D"), 1.)))
        }
        Kind::Tunnel => {
            let tunnel = class(w, "bugs", "BugsBunnyTunnelParent_C")?;
            let scale = xyz(tunnel.p.get("PortalVFXScale"), 1.).map(|v| v * 1.25);
            ("PS_BugsBunnyTunnel", at(base + 19., &rotation_rows(0., FRAC_PI_2, 0.), scale))
        }
        Kind::Block | Kind::BouncePad | Kind::ShieldWall | Kind::ShieldPlatform => return None,
    };
    orient(piece, &mut place.loc, &mut []);
    if let Some(d) = &mut decal {
        orient(piece, &mut d.loc, &mut d.rows);
    }
    let system = player.spawn_attached(name, &place, 1., &[("Team", 1.)])?;
    // Give only this new effect a head start. A paused placement must be visible
    // immediately without advancing the level, fighters or other placed pieces.
    if let Some(s) = player.system_mut(system) {
        s.lab_object = true;
        s.sys.lab_turns = piece.turns;
        let mut rng = RandomStream::new(1 + i as u32);
        // Skip the dirt kicked up by the dig.
        let warm = if kind == Kind::Tunnel { 90 } else { 24 };
        for _ in 0..warm {
            s.tick(STEP, None, &mut rng);
        }
    }
    Some(Effect { anchor, system, decal })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::sandbox::{self, Command};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn paused_build_replaces_effects_without_advancing_the_scene() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store: skipped");
            return;
        };
        let actors = ["shaggy", "rick", "bugs", "velma", "garnet", "morty", "harley", "tomandjerry"];
        let data = mvs_data::GameData::load(&store, &actors, "trainingroomsmall").expect("Lab data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], rules: None, ..MatchSetup::default() };
        let mut world = World::new(data.into(), 1, &setup).expect("Lab");
        sandbox::enable(&mut world);
        let mut fx = Fx::new(&store, 1).expect("particles");
        let top = world.stage.blast.top - 100.;
        let left = world.stage.blast.left + 100.;
        for kind in [Kind::Accelerator, Kind::Trap, Kind::Jack, Kind::Ship, Kind::Tunnel, Kind::Electric, Kind::Ice] {
            let [w, h] = kind.size();
            let b = Block { kind, turns: 0, x: left + w * 0.5, y: top - h * 0.5, w, h };
            let mut pieces = vec![b];
            if kind.paired() {
                pieces.push(Block { x: b.x + w + 100., ..b });
            }
            sandbox::apply(&mut world, &Command::Build(pieces)).unwrap();
            fx.frame(&world, 1.);
            let id = fx.build.slots[0].as_ref().unwrap_or_else(|| panic!("missing {kind:?}")).system;
            assert!(fx.player.alive(id), "{kind:?}");
            assert_eq!(fx.decals().len(), usize::from(kind == Kind::Ice));
            assert_eq!(fx.build_decals().len(), usize::from(kind == Kind::Ice));
            assert!(fx.player.system(id).unwrap().lab_object);
            if kind == Kind::Accelerator {
                fx.player.lab_objects_only = true;
                let mut draws = Vec::new();
                fx.player.draws([4000., 0., 500.], 1., &mut draws);
                assert!(!draws.is_empty());
                fx.player.lab_objects_only = false;
            }
            fx.hide_build_block(Some(0));
            fx.frame(&world, 1.);
            assert!(fx.player.system(id).unwrap().hidden);
            assert!(fx.decals().is_empty());
            sandbox::apply(&mut world, &Command::Build(Vec::new())).unwrap();
            fx.frame(&world, 1.);
            assert!(fx.player.system(id).is_none());
        }
        // The fog and the projection axis follow the same turn, even if the
        // rotated patch has a different height from its native 50 cm.
        let kind = Kind::Ice;
        let [w, h] = kind.size();
        let normals = [[0., 1.], [-1., 0.], [0., -1.], [1., 0.]];
        let mut b = Block { kind, turns: 0, x: 140., y: 210., w, h };
        for [dy, dz] in normals {
            let e = effect(&mut fx.player, &world, 0, b, true).unwrap();
            let d = e.decal.unwrap();
            assert_eq!(d.rows[..3], [0., dy, dz]);
            let system = fx.player.system(e.system).unwrap();
            let (loc, _, _) = system.follow.unwrap();
            assert_eq!(system.sys.lab_turns, b.turns);
            let distance = 50. + f64::from(h) * 0.5;
            assert_eq!(loc, [0., -140. - distance * dy, 210. - distance * dz]);
            fx.player.release(e.system);
            b = b.turned();
        }
        assert_eq!(fx.player.game_time(), 0.);
    }
}
