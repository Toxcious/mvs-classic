//! Count live roles and interactions in the stepped native world. An equipped
//! split perk changes a projectile flag. These inputs do not hit the actual
//! three-way split or a reflected tennis ball.

use super::Case;
use mvs_sim::actors::{ProjectileClass as P, WorldActorClass as A, projectile::ProjectileExt};
use mvs_sim::chars::tom_and_jerry::{cheese::CHEESE, dynamite::DYNAMITE_SPLIT_BUFF, fishing::BAIT, tj};
use mvs_sim::combat::buffs::buff_of;
use mvs_sim::{InputState, World};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Coverage {
    counts: BTreeMap<&'static str, usize>,
    away: [bool; 4],
    returns: [usize; 4],
    specials: [usize; 4],
    perks: [(bool, bool); 4],
}

impl Coverage {
    fn count(&mut self, role: &'static str) {
        *self.counts.entry(role).or_default() += 1;
    }

    pub(super) fn observe(&mut self, case: &Case, w: &World, inputs: &[InputState]) {
        for &(i, _, _) in case.players {
            let f = w.players[i];
            let s = tj(w, f);
            self.specials[i] += usize::from(inputs[i].special);
            self.returns[i] += usize::from(self.away[i] && s.jerry_attached);
            self.away[i] = !s.jerry_attached;
            self.perks[i].0 |= buff_of(w, f, w.lit(BAIT)).is_some();
            self.perks[i].1 |= buff_of(w, f, w.lit(DYNAMITE_SPLIT_BUFF)).is_some();
            for (name, active) in [
                ("follow", s.follow.bound),
                ("cheese", buff_of(w, f, w.lit(CHEESE)).is_some()),
                ("rocket control", s.anim.rocket_control),
                ("cooldown", s.visible_cooldown),
                ("cork widget", s.champagne.widget_visible),
            ] {
                if active {
                    self.count(name);
                }
            }
        }
        for (_, a) in w.actors.actors.iter() {
            if !a.dead {
                self.count(a.class.name());
            }
        }
        for (_, p) in w.actors.projectiles.iter() {
            if p.dead {
                continue;
            }
            self.count(p.class.name());
            if let ProjectileExt::Lure(lure) = &p.ext {
                self.count(if lure.bait { "baited lure" } else { "plain lure" });
            }
            if p.class == P::DynamiteSpawnedActor
                && p.own_p.as_ref().and_then(|props| props.get("CanAimReflect")).and_then(|v| v.as_bool())
                    == Some(false)
            {
                self.count("split perk override");
            }
        }
    }

    pub(super) fn check(&self, case: &Case) {
        let name = case.name;
        eprintln!(
            "{name}: {} native ticks, special inputs {:?}, returns {:?}, observations {:?}",
            case.ticks, self.specials, self.returns, self.counts
        );
        for &(i, bait, split) in case.players {
            assert!(self.specials[i] > 0 && self.returns[i] > 0, "{name} slot {i}: missing special or reattachment");
            assert_eq!(self.perks[i], (bait, split), "{name} slot {i}: active buffs");
        }
        let require = |role: &str| assert!(self.counts.contains_key(role), "{name}: missing {role}");
        for role in [
            A::JerrySpawnedActor.name(),
            A::JerrySpawnedActorTempInvincibility.name(),
            A::TomAndJerrySlingShotAim02.name(),
            P::JerryCork.name(),
            P::TomAimRocket1.name(),
            P::JerryKickedRocket.name(),
            P::FishingLure.name(),
            P::DynamiteSpawnedActor.name(),
            "cooldown",
            "cork widget",
        ] {
            require(role);
        }
        if name != "tomandjerry-shaggy" {
            for role in [
                A::TomAndJerryNoJerrySlingShotAim.name(),
                A::MouseTrapSpawnedActor.name(),
                P::TomAndJerryTennisBall.name(),
                P::JerryRocket.name(),
                "rocket control",
            ] {
                require(role);
            }
        }
        if case.players.iter().any(|&(_, bait, _)| bait) {
            require("baited lure");
        }
        if case.players.iter().any(|&(_, _, split)| split) {
            require("split perk override");
        }
        if case.players.iter().any(|&(_, bait, _)| !bait) {
            require("plain lure");
        }
        if case.players.len() == 2 {
            require("follow");
            require("cheese");
        }
    }
}
