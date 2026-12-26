//! Bind the fighter-specific parts of the charge component once, outside rollback state.
use super::Registry;
use crate::{
    Real, World,
    chars::{CharState, iron_giant, shaggy},
    fighter::{FighterId, anim::cond, match_side::sfx},
    world::pawns::match_fighters_iter,
};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rules {
    pub quick: Option<fn(&mut World, FighterId) -> bool>,
    pub sound: Option<fn(&mut World, FighterId, bool)>,
    pub hit: Option<fn(&mut World, FighterId, Real)>,
    pub enabled: Option<fn(&mut World, FighterId, &mvs_data::Props)>,
    pub full: Option<fn(&mut World, FighterId)>,
    pub end: Option<fn(&mut World, FighterId)>,
}

pub(super) fn bind(r: &mut Registry) {
    r.chars.map[iron_giant::KEY].rage.hit = Some(iron_giant::hover_rage_own_hit);
    r.chars.map[shaggy::KEY].rage = Rules {
        // GetRageThreshold @0-286. Check the perk first and reevaluate at every use.
        quick: Some(|w, f| {
            cond(w, f, crate::name!("IsExtraHungryPerk_C")) && cond(w, f, crate::name!("RockEquippedCondition_C"))
        }),
        full: Some(|w, f| {
            // @2115-2497: RockEquippedCondition and IsExtraHungryPerk again -> Comp_Spawner.UnequipObject(RockMesh).
            let (perk, rock) = (crate::name!("IsExtraHungryPerk_C"), crate::name!("RockEquippedCondition_C"));
            if cond(w, f, rock) && cond(w, f, perk) {
                let mesh = crate::name!("RockMesh");
                crate::fighter::unequip_object(w, f, mesh);
            }
        }),
        enabled: Some(|w, f, p| {
            scooby_snack(w, f, p.get("LastSnackSpawnTime").and_then(|v| v.as_f64()).map(crate::math::narrow))
        }),
        sound: Some(|w, f, on| {
            if on {
                sfx(w, f, Some(crate::name!("sfx_cha_shaggy_charge_loop")));
            } else {
                for _ in 0..3 {
                    sfx(w, f, Some(crate::name!("sfx_cha_shaggy_charge_loop_stop")));
                }
            }
        }),
        ..Default::default()
    };
}

#[cfg(feature = "custom-fighters")]
pub(crate) static PACKAGE: std::sync::LazyLock<super::CharHooks> = std::sync::LazyLock::new(|| {
    use crate::package::effects;
    super::CharHooks {
        rage: Rules {
            quick: Some(effects::quick_charge),
            enabled: Some(|w, f, _| {
                crate::combat::defense::end_rage_charge(w, f);
                effects::fire(w, f, effects::RAGE);
            }),
            end: Some(|w, f| effects::fire(w, f, effects::END)),
            ..Default::default()
        },
        montage_started: Some(crate::package::moves::air::started),
        montage_ended: Some(crate::package::actors::cast_finished),
        landed_on_solid_ground: Some(crate::package::actors::landed),
        ..Default::default()
    }
});

/// `scoobySnack`: ScoobySnack @8757 (authority): BPI_GetGameModeType != 4 (Tutorial) @8975
/// (a game mode without the interface: 0), then @2567-3322 for each player index i < GetPlayerCount,
/// GetByPlayerIndex(i)'s TeamIndex == GetByFighter(owner)'s -> NumTeammates + 1 (the owner counts; neither lookup's
/// Success is tested: no life, range or arena test), NumTeammates > 1 @3327 -> SpawnScoobySnack, NumTeammates = 0
/// @3389. SpawnScoobySnack @9424: GetGameTimeInSeconds - LastSnackSpawnTime > 1.0 @9499 -> LastSnackSpawnTime =
/// GetGameTimeInSeconds @9572, Comp_Spawner.CompSpawnActor(ScoobySnackBox_C, no attach, WorldTransforms,
/// MakeTransform(the owner's location, rot(0, 90, 0), scale 1), direction (0, 0, 0), InitialSpeed 0, MaxSpeed 0)
/// @9863. LastSnackSpawnTime starts at the component's data value (the Comp_Pawn_Rage CDO and the pawn's template:
/// -1.0). The players are matchFighters less the minions (no player data).
// Deviation: CompSpawnActor runs in the rage component's tick; the request is spawned in the world's spawn pass of
// the owner, later in the same frame (as a notify's spawn).
fn scooby_snack(w: &mut World, f: FighterId, data_last: Option<Real>) {
    let CharState::Shaggy(s) = &w.fighter(f).cs else { return };
    let last = s.last_snack_spawn;
    if crate::modes::tutorial::running(w) {
        return;
    }
    let team = w.fighter(f).team.team;
    let mut mates = 0;
    for x in match_fighters_iter(w) {
        let o = w.fighter(x);
        if !o.life.not_player_character && o.team.team == team {
            mates += 1;
        }
    }
    if mates <= 1 {
        return;
    }
    let now = w.fighter(f).clock.time;
    // The read is `s.lastSnackSpawn ?? p.LastSnackSpawnTime`: an absent data value is NaN in the subtraction.
    let from = last.or(data_last).unwrap_or(Real::NAN);
    #[allow(clippy::neg_cmp_op_on_partial_ord, reason = "the test !(x > 1.0) is kept: a NaN gap spawns nothing")]
    if !((now - from) > 1.0) {
        return;
    }
    if let CharState::Shaggy(s) = &mut w.fighter_mut(f).cs {
        s.last_snack_spawn = Some(now);
    }
    crate::chars::shaggy::snack_box::request_snack_box(w, f);
}
