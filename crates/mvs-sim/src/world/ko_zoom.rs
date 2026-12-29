//! (The port's own.) A predicted final hit (in the Lab, any predicted ring-out) stretches time between
//! ticks. Only the step counter in the zoom and the buffered controls change on a hold. Both travel with
//! a rollback snapshot.

use super::{World, blast, flow, own_rules, spawned_platform::BlockKind};
use crate::combat::{
    buffs,
    hit::{
        knockback::{cumulative_di, di_angle, fixed_spike, ground_di_range, vertical_launch_mod},
        launch::{Flight, keep_knockback_axis},
    },
};
use crate::consts::{DT, HITPAUSE_DILATION};
use crate::fighter::FighterId;
use crate::input::InputState;
use crate::setup::KoZoomRule;
use crate::{Real, State, fighter, math};

#[derive(State, Copy, Debug)]
pub struct KoZoom {
    pub victim: FighterId,
    pub hitter: Option<FighterId>,
    pub hitter_point: Option<(Real, Real)>,
    pub at_tick: i32,
    pub age: u32,
    pub x: Real,
    pub y: Real,
    di_window: u32,
    pub(crate) di: Option<(Real, Real)>,
}

/// An idle zoom contributes no words to the desync hash, preserving existing matches' hashes.
#[derive(Clone, Debug, Default)]
pub struct ZoomState {
    pub ko_zoom: Option<KoZoom>,
    pub(super) inputs: Vec<InputState>,
}

impl crate::state::StateHash for ZoomState {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        if let Some(zoom) = &self.ko_zoom {
            zoom.hash_state(h);
            self.inputs.hash_state(h);
        }
    }
}

// The contact frame counts toward the hold. Let the original hit pause run out inside it so
// attacks with different hit pauses release on the same beat. No attack ticks are discarded.
fn extra_hold(pause: u32) -> u32 {
    (KoZoom::CONTACT - 1).saturating_sub(pause)
}

fn holds(age: u32, pause: u32) -> bool {
    if age < extra_hold(pause) {
        return true;
    }
    let next = age + 1;
    (KoZoom::CONTACT..KoZoom::RELEASE).contains(&next) && !(next - KoZoom::CONTACT).is_multiple_of(4)
}

impl KoZoom {
    /// Real steps at 60 Hz. Hold the hit for 50, show two advancing ticks over eight, then pull out.
    pub const CONTACT: u32 = 50;
    pub const RELEASE: u32 = Self::CONTACT + 8;
    pub const END: u32 = Self::RELEASE + 12;

    /// Interpolate between two poses only once, including when a step spans four display frames.
    pub fn alpha(self, fraction: Real) -> Real {
        if self.age <= extra_hold(self.di_window) {
            return 1.0;
        }
        if (Self::CONTACT..Self::RELEASE).contains(&self.age) {
            return (crate::real((self.age - Self::CONTACT) % 4) + fraction) * 0.25;
        }
        fraction
    }
}

impl World {
    pub fn ko_zoom(&self) -> Option<KoZoom> {
        self.zoom.ko_zoom
    }

    /// The next step consumes input but no game time. Bot drivers can skip thinking.
    pub fn holding(&self) -> bool {
        self.zoom.ko_zoom.is_some_and(|z| holds(z.age, z.di_window))
    }
}

/// Keep taps in press order and sample the sticks on the advancing step.
pub(super) fn latch(next: &mut InputState, prior: InputState) {
    next.carry_edges(&prior);
    next.attack |= prior.attack;
    next.special |= prior.special;
    next.jump |= prior.jump;
    next.dodge |= prior.dodge;
    next.item |= prior.item;
    next.jump_local |= prior.jump_local;
    next.neutral_evade |= prior.neutral_evade;
    next.taunt = next.taunt.or(prior.taunt);
    next.atk_dir = next.atk_dir.or(prior.atk_dir);
}

pub(super) fn hold(w: &mut World, inputs: &[InputState]) -> bool {
    let Some(z) = &mut w.zoom.ko_zoom else { return false };
    let held = holds(z.age, z.di_window);
    z.age += 1;
    // Sample DI over the original hit pause in real steps, independent of the stretched game clock.
    if z.age <= z.di_window
        && let Some(slot) = w.players.iter().position(|&f| f == z.victim)
        && let Some(i) = inputs.get(slot)
    {
        z.di = Some((i.x, i.y));
    }
    if z.age >= KoZoom::END {
        w.zoom.ko_zoom = None;
    }
    if held {
        w.zoom.inputs.resize(inputs.len(), InputState::default());
        for (saved, i) in w.zoom.inputs.iter_mut().zip(inputs) {
            let old = *saved;
            *saved = *i;
            latch(saved, old);
        }
    }
    held
}

pub(crate) fn consider(w: &mut World, victim: FighterId, vx: Real, mut vy: Real) {
    if w.zoom.ko_zoom.is_some() || w.flow.match_over || !w.players.contains(&victim) {
        return;
    }
    match w.setup.ko_zoom {
        KoZoomRule::Off => return,
        KoZoomRule::FinalKo if !flow::final_life(w, victim) => return,
        KoZoomRule::FinalKo | KoZoomRule::EveryKo => {}
    }
    let f = w.fighter(victim);
    if f.life.cant_die
        || f.life.dead != 0.0
        || f.moves.pull.is_some()
        || fighter::no_collision(w, victim)
        || buffs::survives_blast_jump_out(w, victim)
    {
        return;
    }
    vy = vertical_launch_mod(vy);
    let a = &f.attackers;
    let (x, y) = (f.body.x, fighter::actor_y(w, victim));
    let lethal = |mut dx, mut dy| {
        if a.hit_stunned_before_hit && (a.hit_by_multiple_attackers || a.force_additive_kb) && !a.zero_out_vel_for_kb {
            dx = keep_knockback_axis(dx, f.body.vx);
            dy = keep_knockback_axis(dy, f.body.vy);
        }
        predicts_exit(w, victim, x, y, dx, dy)
    };
    if !lethal(vx, vy) {
        return;
    }
    // CalculateDI either keeps the launch or turns it by a fixed angle to one side.
    let kbi = f.hit.launch.as_ref().map_or(1.0, |l| l.kbi);
    let kb = di_angle(vx, vy);
    let angle = cumulative_di(w, victim, kb) * kbi;
    if angle != 0.0 {
        // DI uses the floor at pause end. Keep both turns near a ledge or on a temporary base.
        let ground = w.stage.ground;
        let margin = fighter::cap_radius(w, victim) + f.body.vx.abs() * DT * HITPAUSE_DILATION * f.hit.hitpause;
        let on_ground = f.body.on_floor
            && f.platforms.base.is_none()
            && x > math::narrow(ground.left) + margin
            && x < math::narrow(ground.right) - margin
            && (y - fighter::capsule_half(w, victim) - math::narrow(ground.top)).abs()
                <= fighter::body::rest_gap(w, victim) + 0.1;
        let spike = !f.body.on_floor
            && fixed_spike(kb, f.hit.launch.as_ref().is_some_and(|l| l.wall))
            && (x < math::narrow(ground.left) - margin || x > math::narrow(ground.right) + margin);
        for sign in [-1.0, 1.0] {
            // For an upward ground launch inside the range, only sticks above it can turn it.
            // Their shortest turn is negative for a rightward hit, positive for a leftward hit.
            if spike || (on_ground && vy > 0.0 && ground_di_range(kb) && sign * vx > 0.0) {
                continue;
            }
            let turn = sign * angle;
            let [_, u, v] = math::ue::rotate_angle_axis([0.0, -vx, vy], turn, [1.0, 0.0, 0.0]);
            if !lethal(-u, v) {
                return;
            }
        }
    }
    let hitter = flow::player_attacker(w, a.most_recent_attacker);
    w.zoom.ko_zoom = Some(KoZoom {
        victim,
        hitter,
        hitter_point: hitter.map(|h| (w.fighter(h).body.x, fighter::actor_y(w, h))),
        age: 0,
        at_tick: w.flow.tick,
        x,
        y,
        di_window: u32::try_from(math::to_int32(f.hit.hitpause)).unwrap_or_default(),
        di: None,
    });
}

/// One launch direction without future stage motion. A solid in the way cancels the forecast, even if a bounce
/// might be lethal. Cap the lookahead to keep a custom rule from walking an indefinite hitstun.
fn predicts_exit(w: &World, id: FighterId, mut x: Real, mut y: Real, mut vx: Real, mut vy: Real) -> bool {
    let f = w.fighter(id);
    let drag = Flight::new(DT, crate::fighter::moves::gravity_scale(w, id));
    let water = own_rules::water_knock_keep(w, id, drag.h);
    let r = fighter::cap_radius(w, id);
    let hh = fighter::capsule_half(w, id);
    // A sweep counts the initial touch as a hit. Inset the collision probe by one millimetre
    // so an upward launch off the floor still gets a forecast. The blast check keeps the full capsule.
    let inset = math::min(r, 0.1);
    let mut solids = w.blocker_shapes_read(BlockKind::Pawn);
    solids.boxes.push(w.stage.ground);
    for tick in 0..180 {
        if crate::real(tick) >= f.hit.hitstun {
            break;
        }
        for _ in 0..2 {
            let (ax, ay) = (x, y);
            let (nx, ny) = drag.finish(vx * drag.brake, vy * drag.brake, water);
            x += 0.5 * (vx + nx) * drag.h;
            y += 0.5 * (vy + ny) * drag.h;
            (vx, vy) = (nx, ny);
            if solids.view().capsule_sweep_all(ax, ay, x, y, r - inset, hh - inset).is_some() {
                return false;
            }
        }
        if !blast::capsule_over(&w.stage.blast, x, y, r, math::max(hh - r, 0.0)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_discard_turns_that_cannot_happen_at_launch() {
        use crate::combat::hit::Launch;
        use crate::fighter::body::PlatformRef;
        use crate::setup::{MatchPlayer, MatchSetup};
        use std::sync::Arc;
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data"));
        let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup =
            MatchSetup { players: vec![player.clone(), player], ko_zoom: KoZoomRule::EveryKo, ..MatchSetup::default() };
        let w = World::new(data, 7, &setup).expect("bind");
        let id = w.players[0];
        let floor = math::narrow(w.stage.ground.top) + fighter::capsule_half(&w, id);
        for side in [-1.0, 1.0] {
            // An impossible downward turn would hit the floor. Keep it if the support can change.
            for (x, grounded, base, expected) in [
                (1800.0, true, None, true),
                (1800.0, false, None, false),
                (1800.0, true, Some(PlatformRef::Stage(0)), false),
                (1980.0, true, None, false),
            ] {
                let mut t = w.clone();
                let f = t.fighter_mut(id);
                f.body.x = side * x;
                // Start flush so the downward turn meets the floor before it clears the edge.
                f.body.y = floor;
                f.body.on_floor = grounded;
                f.platforms.base = base;
                f.hit.hitstun = 42.0;
                f.hit.hitpause = 8.0;
                consider(&mut t, id, side * 10200.0, 835.0);
                assert_eq!(t.ko_zoom().is_some(), expected, "{side} {x} {grounded} {base:?}");
            }
            // One turn would clip the stage, but only a wall bounce allows DI on this spike.
            for wall in [false, true] {
                let mut t = w.clone();
                let f = t.fighter_mut(id);
                f.body.x = side * 2100.0;
                f.body.y = floor + 350.0;
                f.body.on_floor = false;
                f.hit.hitstun = 36.0;
                f.hit.hitpause = 8.0;
                f.hit.launch = Some(Launch { vx: 0.0, vy: -9000.0, di: false, wall, kbi: 1.0 });
                consider(&mut t, id, 0.0, -9000.0);
                assert_eq!(t.ko_zoom().is_some(), !wall);
            }
        }
    }

    #[test]
    fn two_launch_ticks_over_eight_frames() {
        let ticks: Vec<_> = (0..KoZoom::RELEASE).filter(|&age| !holds(age, 0)).map(|age| age + 1).collect();
        assert_eq!(ticks, [50, 54, 58]);
        assert!((58..KoZoom::END).all(|age| !holds(age, 0)));
    }

    #[test]
    fn hit_pause_is_inside_the_contact_window() {
        for pause in [1, 4, 17, 20, 36, 49] {
            assert_eq!((0..49).filter(|&age| !holds(age, pause)).count(), pause as usize);
            assert!(!holds(49, pause));
            assert!((50..53).all(|age| holds(age, pause)));
            assert!(!holds(53, pause));
        }
    }

    #[test]
    fn disabled_hash_is_unchanged() {
        use crate::state::{StateHasher, hash_of};
        assert_eq!(hash_of(&ZoomState::default()), StateHasher::default().finish());
    }

    #[test]
    fn only_a_winning_launch_holds_and_rollback_restores_the_tap() {
        use crate::setup::{MatchPlayer, MatchSetup, Rules};
        use crate::snapshot::SnapshotRing;
        use crate::state::hash_of;
        use std::sync::Arc;
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data"));
        let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup = MatchSetup {
            players: vec![player.clone(), player],
            rules: Some(Rules { knockouts_to_win: 2.0, duration: 420.0, stocks: false }),
            ko_zoom: KoZoomRule::FinalKo,
            ..MatchSetup::default()
        };
        let mut w = World::new(data, 7, &setup).expect("bind");
        let victim = w.players[0];
        let right = w.stage.blast.right;
        let f = w.fighter_mut(victim);
        f.body.x = right - 100.0;
        f.body.y = 700.0;
        f.hit.hitstun = 12.0;
        f.hit.hitpause = 4.0;
        consider(&mut w, victim, 9000.0, 0.0);
        assert!(w.ko_zoom().is_none());
        w.flow.team_knockouts.fill(1.0);
        consider(&mut w, victim, 1.0, 0.0);
        assert!(w.ko_zoom().is_none());
        let floor = math::narrow(w.stage.ground.top) + fighter::capsule_half(&w, victim);
        assert!(predicts_exit(&w, victim, 0.0, floor, 0.0, 30000.0));
        assert!(!predicts_exit(&w, victim, 0.0, floor, 0.0, -30000.0));
        let tick = w.flow.tick;
        let mut ring = SnapshotRing::new(3, &w);
        ring.save(0, &w);
        consider(&mut w, victim, 9000.0, 0.0);
        assert!(w.holding());
        let hash = hash_of(&w);
        let tap = InputState { attack: true, x: -1.0, ..InputState::default() };
        w.step(&[tap, InputState::default()]);
        assert_ne!(hash, hash_of(&w));
        ring.save(1, &w);
        let held = hash_of(&w);
        assert!(ring.load(0, &mut w));
        assert!(w.ko_zoom().is_none());
        assert!(ring.load(1, &mut w));
        assert_eq!(held, hash_of(&w));
        assert!(w.zoom.inputs[0].attack);
        for _ in 1..extra_hold(4) {
            w.step(&[InputState::default(); 2]);
        }
        assert_eq!(tick, w.flow.tick);
        assert!(!w.holding());
        assert_eq!(w.ko_zoom().expect("active").di, Some((0.0, 0.0)));
        assert!(w.zoom.inputs[0].attack);
    }

    #[test]
    fn the_labs_rule_takes_any_ring_out() {
        use crate::setup::{MatchPlayer, MatchSetup};
        use std::sync::Arc;
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data"));
        let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        // (a Lab's set-up: no rules, so no ring-out wins a match)
        for (rule, zooms) in [(KoZoomRule::Off, false), (KoZoomRule::FinalKo, false), (KoZoomRule::EveryKo, true)] {
            let setup =
                MatchSetup { players: vec![player.clone(), player.clone()], ko_zoom: rule, ..MatchSetup::default() };
            let mut w = World::new(data.clone(), 7, &setup).expect("bind");
            let victim = w.players[0];
            let right = w.stage.blast.right;
            let f = w.fighter_mut(victim);
            f.body.x = right - 100.0;
            f.body.y = 700.0;
            f.hit.hitstun = 12.0;
            f.hit.hitpause = 4.0;
            consider(&mut w, victim, 9000.0, 0.0);
            assert_eq!(w.holding(), zooms, "{rule:?}");
            if zooms {
                let other = w.players[1];
                consider(&mut w, other, 9000.0, 0.0);
                assert_eq!(w.ko_zoom().expect("held").victim, victim, "one zoom at a time");
            }
        }
    }

    #[test]
    fn taps_survive_and_sticks_follow() {
        let prior = InputState { attack: true, x: -1.0, ..InputState::default() };
        let mut next = InputState { jump: true, x: 1.0, ..InputState::default() };
        latch(&mut next, prior);
        assert!(next.attack && next.jump);
        assert_eq!(next.x, 1.0);

        use crate::input::{AttackBtn, Btn, Order};
        let up = InputState { force_release: Some(AttackBtn::Attack), ..InputState::default() };
        let order = Order { btns: [Some(Btn::Attack), None, None, None, None], len: 1, ..Order::default() };
        let mut down = InputState { attack: true, order: Some(order), ..InputState::default() };
        latch(&mut down, up);
        assert!(down.force_release.is_none() && down.released(AttackBtn::Attack));
        latch(&mut down, InputState { force_release: Some(AttackBtn::Special), ..up });
        assert_eq!(down.force_release, Some(AttackBtn::Special));

        // Two releases span the pause. Only Special is pressed again on the advancing frame.
        let mut pair = InputState { force_release: Some(AttackBtn::Special), ..up };
        latch(&mut pair, up);
        assert!(pair.released_last(AttackBtn::Attack) && pair.released_last(AttackBtn::Special));
        let mut fresh = InputState { special: true, ..InputState::default() };
        fresh.set_press_dir(AttackBtn::Special, 4, false);
        latch(&mut fresh, pair);
        assert!(fresh.released_last(AttackBtn::Attack));
        assert!(fresh.released(AttackBtn::Special) && !fresh.released_last(AttackBtn::Special));
        let predicted = crate::input::held(&fresh);
        assert!(predicted.special && predicted.force_dir.is_none());
        assert!(!predicted.released(AttackBtn::Attack) && !predicted.released(AttackBtn::Special));
    }
}
