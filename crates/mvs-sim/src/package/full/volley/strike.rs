//! The companion's swing uses its own dealer and attack id. The returned
//! shot keeps its projectile dealer, with the replacement damage values.
use super::{ActorId, ActorRef, Name, Real, World, entities};
use crate::{
    combat::{
        HitPacket,
        hits::{actor_hit_enemy, apply_projectile_hit, dealer, projectile_blocks},
        packet::{DataEnum, DataVec, VacuumInfo},
        phases::no_hit_by,
    },
    fighter::{
        actor_y,
        control::{attack_dodged, dodge_over},
        invulnerable,
        moves::V2,
        traces::{OBJ_PAWN, OBJ_PHYSICS_BODY, sphere_overlap_actors},
    },
    name,
    world::pawns::is_match_fighter,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Strike {
    pub(super) damage: Real,
    pub(super) base: Real,
    pub(super) scaling: Real,
    pub(super) direction: [Real; 2],
}

impl Strike {
    pub(super) fn valid(&self) -> bool {
        let [x, y] = self.direction;
        [self.damage, self.base, self.scaling].iter().all(|v| (0. ..=65535.).contains(v))
            && (0.0001..=4.).contains(&(x * x + y * y))
    }

    fn set(&self, hit: &mut HitPacket, x: Real) {
        hit.damage = Some(self.damage);
        hit.base_knock_back = Some(self.base);
        hit.knock_back_scaling = Some(self.scaling);
        hit.knock_back_direction_vector = Some(DataVec { x: Some(x), y: Some(self.direction[1]), z: None });
        hit.hit_stun_mult = Some(1.);
        hit.velocity_instead_of_facing = Some(false);
    }

    pub(super) fn upgrade(&self, hit: &mut HitPacket, audio: Option<Name>) {
        self.set(hit, self.direction[0]);
        hit.on_hit_audio = audio;
        hit.ignore_facing = Some(false);
        hit.hit_each_actor_only_once = Some(true);
    }

    fn packet(&self, id: i32, x: Real) -> HitPacket {
        let mut hit = HitPacket {
            sparse: true,
            attack_tag: Some(name!("None")),
            hit_reaction: Some(DataEnum::Value(2)),
            hit_pause_time: Some(0.),
            directional_knockback: Some(false),
            knock_back_mirror: Some(false),
            ignore_facing: Some(true),
            attack_id: Some(id),
            do_los_check: Some(false),
            force_knockback: Some(true),
            hit_only_one_fighter: Some(false),
            armor_pierce: Some(false),
            destroy_projectiles: Some(false),
            reflect_projectiles: Some(false),
            vacuum_knockback: Some(false),
            play_on_hit_effects: Some(true),
            apply_hit_pause_to_damage_dealer: Some(true),
            attack_decay_type: Some(DataEnum::Value(0)),
            attack_decay_name: Some(name!("None")),
            additive_kb_mode: Some(DataEnum::Value(0)),
            kb_scaling_starting_dmg: Some(0.),
            hit_each_actor_only_once: Some(false),
            account_for_velocity_with_vacuum_knockback: Some(true),
            ignore_kbi: Some(false),
            kbi_multiplier: Some(1.),
            vacuum_info: Some(VacuumInfo {
                use_vacuum_knock_back: Some(false),
                account_for_attacker_velocity: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        };
        self.set(&mut hit, x);
        hit
    }

    pub(super) fn apply(&self, w: &mut World, j: ActorId, z: Real, radius: Real) {
        let Some(owner) = w.actors.actors.get(j).map(|a| a.owner) else { return };
        let Some(b) = entities::body(w, j) else { return };
        let (id, x, y) = (b.attack_id, b.x, b.y + z);
        let source = ActorRef::Actor(j);
        let kinds = [crate::real(OBJ_PHYSICS_BODY), crate::real(OBJ_PAWN)];
        for a in sphere_overlap_actors(w, x, y, radius, &kinds, &[Some(source)], -1.) {
            let ActorRef::Fighter(v) = a else { continue };
            if !is_match_fighter(w, v)
                || w.fighter(v).team.team == w.fighter(owner).team.team
                || w.fighter(v).life.dead > 0.
                || no_hit_by(w, owner, v)
            {
                continue;
            }
            let Some(b) = entities::body(w, j) else { return };
            let kx = if w.fighter(v).body.x < b.x { self.direction[0] } else { -self.direction[0] };
            let hit = self.packet(id, kx);
            let mut d = dealer(w, source);
            d.attack_id = id;
            d.vx = 0.;
            d.vy = 0.;
            d.hit_velocity = None;
            d.has_elem = false;
            d.charged = false;
            d.inst = None;
            d.lookup_fighter = None;
            d.yaw_x = None;
            d.has_hit_a_fighter = false;
            d.age = 0;
            if projectile_blocks(w, &d, v) {
                continue;
            }
            if invulnerable(w, v) {
                attack_dodged(w, source, v, id, self.base, w.flow.tick, None, false);
                continue;
            }
            dodge_over(w, source, v);
            let at = V2 { x: w.fighter(v).body.x, y: actor_y(w, v) };
            let normal = V2 { x: -kx, y: self.direction[1] };
            if apply_projectile_hit(w, &d, v, &hit, &[], at, Some(normal), &[], 0.) {
                let real = dealer(w, source);
                actor_hit_enemy(w, &real, v);
            }
        }
    }
}
