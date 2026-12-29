//! Offline Lab movement controls, fighter pins and blast-box variants.
//! The knobs multiply the live movement values, so ending a buff or a
//! custom form can never write the Sandbox multiplier back into the base.

use super::{Boundary, Environment, fighters, settings};
use crate::combat::{buffs, holds};
use crate::consts::MAX_EVADE_COUNT;
use crate::fighter::{self, FighterId, PlatformRef, body, moves, tick};
use crate::world::spawn_spot::fighter_teleport_to;
use crate::world::{BlastBounds, stage, stage::StageOwn, stage_logic};
use crate::{Real, World, math};
use indexmap::IndexMap;

#[derive(Clone, Debug, Default)]
pub struct State {
    pins: IndexMap<FighterId, Pins>,
    enclosure: Option<BlastBounds>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Pins {
    size: Option<Real>,
    hold: Option<[Real; 2]>,
    damage: Option<Real>,
    invulnerable: bool,
}

/// Some stages read AllowHazards only when their actors are created.
pub fn has_hazards(w: &World) -> bool {
    w.data.stage.sea.as_ref().is_some_and(|sea| !sea.vents.is_empty() || sea.period >= 2.0)
        || w.data.stage.winter.is_some()
        || stage_logic::has_hazards(w)
        || matches!(
            w.stage_run.as_ref().map(|r| &r.s),
            Some(
                StageOwn::TreeFort(_)
                    | StageOwn::Mansion(_)
                    | StageOwn::Batcave(_)
                    | StageOwn::ThroneRoom(_)
                    | StageOwn::Court(_)
            )
        )
}

pub(super) fn environment(w: &mut World, e: Environment) -> Result<(), String> {
    hazards(w, e.hazards)?;
    w.sandbox.as_mut().expect("active Sandbox").environment = e;
    enclosure(w);
    Ok(())
}

// The Lab has no tutorial geometry. Custom fighter helpers use negative spec IDs.
const EDGES: [i32; 4] = [1000, 1001, 1002, 1003];

/// Use the same Floor boxes as the tutorial walls. Character movement, floor traces,
/// wall jumps, items and projectiles all see the same four faces at the blast bounds.
fn enclosure(w: &mut World) {
    let Some(s) = &mut w.sandbox else { return };
    let next = (s.environment.boundary == Boundary::Disabled).then_some(w.stage.blast);
    if s.physics.enclosure == next {
        return;
    }
    let old = std::mem::replace(&mut s.physics.enclosure, next);
    if old.is_some() {
        for id in EDGES {
            stage::remove_runtime_solid(w, id);
        }
    }
    if let Some(b) = next {
        // Extend the rectangles through one another at the corners. The inside
        // faces line up with the original blast bounds in sim coordinates.
        let (x, y) = ((b.left + b.right) * 0.5, (b.bottom + b.top) * 0.5);
        let pad = 256.0;
        let width = (b.right - b.left) * 0.5 + pad;
        let height = (b.top - b.bottom) * 0.5 + pad;
        let boxes = [
            (x, b.bottom - pad, width, pad),
            (x, b.top + pad, width, pad),
            (b.left - pad, y, pad, height),
            (b.right + pad, y, pad, height),
        ];
        for (id, (x, y, dx, dy)) in EDGES.into_iter().zip(boxes) {
            let spec = stage::RuntimeSolidSpec {
                cls: "SandboxBoundary".into(),
                floor: true,
                center: [0.0, -x, y],
                half_extent: [pad, dx, dy],
                rot: None,
                component: crate::name!("Floor"),
                flags: None,
            };
            stage::add_runtime_solid(w, id, &spec);
        }
    }
    refresh_floors(w, &EDGES, if next.is_some() { &EDGES } else { &[] });
}

/// Paused teleports need the new platform list immediately. Keep riders on
/// surviving pieces and detach even frozen fighters from removed bases.
/// Removed specs are supplied in ascending order for large layout changes.
pub(super) fn refresh_floors(w: &mut World, removed: &[i32], added: &[i32]) {
    debug_assert!(removed.is_sorted());
    let removed_base = |p| matches!(p, PlatformRef::Runtime(id) if removed.binary_search(&id).is_ok());
    for f in w.all_ids() {
        if w.fighter(f).platforms.base.is_some_and(removed_base) {
            body::set_grounded(w, f, false);
        }
        let fi = w.fighter_mut(f);
        let p = &mut fi.platforms;
        if p.swept_hit.flatten().is_some_and(removed_base) {
            fi.body.floor_swept = 0.0;
            p.swept_hit = None;
        }
        p.walk_base.take_if(|b| removed_base(*b));
        p.swept_base.take_if(|b| removed_base(*b));
        p.platforms.retain(|&b| !removed_base(b));
        p.platforms.extend(added.iter().copied().map(PlatformRef::Runtime));
    }
}

fn hazards(w: &mut World, enabled: bool) -> Result<(), String> {
    if w.sandbox.is_none() {
        return Err("Lab Tools are off".into());
    }
    if w.setup.allow_hazards == enabled {
        return Ok(());
    }
    // Only the detached session sees this change. A map with no hazards
    // accepts the same portable preset as one with a hazard script.
    std::sync::Arc::make_mut(&mut w.setup).allow_hazards = enabled;
    stage_logic::sandbox_hazards(w, enabled);
    match w.stage_run.as_ref().map(|r| &r.s) {
        Some(StageOwn::Winter(_)) => crate::world::winter::winter_reset(w),
        Some(StageOwn::Court(court)) => {
            // End the ball and pickup through their own paths, then discard
            // their scheduled replacements. The shot clock stays live.
            let seq = court.script.ball.item;
            let ball = w
                .actors
                .items
                .ids()
                .find(|&it| seq >= 0 && w.actors.items.get(it).is_some_and(|a| !a.dead && a.seq == seq));
            if let Some(it) = ball {
                crate::world::items::destroy_item(w, it);
            }
            use crate::stages::the_court;
            the_court::pickups::reset(w);
            if let Some(r) = &mut w.stage_run {
                r.timers.retain(|t| t.owner != the_court::ids::LEVEL_OWNER);
            }
            the_court::own_mut(w).script = the_court::script::new();
            the_court::script::begin(w);
        }
        Some(StageOwn::TreeFort(_) | StageOwn::Mansion(_) | StageOwn::Batcave(_) | StageOwn::ThroneRoom(_)) => {
            if matches!(w.stage_run.as_ref().map(|r| &r.s), Some(StageOwn::Batcave(_))) {
                crate::stages::batcave::vents_training_level_change(w);
            }
            // Tree Fort removes its pillars and the mansion removes switches at
            // BeginPlay. Recreate the stage actors on the same layout, keeping
            // moving platforms and their delays so repeated edits never drift.
            let old = w.stage_run.take().expect("stage actors");
            w.scratch.solids = None;
            stage::make_stage_run(w);
            if let Some(r) = &mut w.stage_run {
                r.platforms = old.platforms;
                r.timers.retain(|t| !stage::is_platform_owner(t.owner));
                r.timers.extend(old.timers.into_iter().filter(|t| stage::is_platform_owner(t.owner)));
                for solid in &mut r.solids {
                    solid.fresh = solid.enabled;
                }
            }
            super::notice(w, "Stage hazards restarted");
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn frozen(w: &World, f: FighterId) -> bool {
    w.sandbox.as_ref().and_then(|s| s.fighters.get(&f)).is_some_and(|s| s.frozen) && w.fighter(f).life.dead == 0.0
}

pub(crate) fn gravity(w: &World, f: FighterId) -> Real {
    let Some(s) = &w.sandbox else { return 1.0 };
    let local = s.fighters.get(&f).map_or(1.0, |p| p.gravity);
    s.environment.gravity * local
}

pub(crate) fn size(w: &World, f: FighterId, base: Real) -> Real {
    let multiplier = settings(w, f).size;
    if multiplier == 1.0 { base } else { math::max(0.1, math::min(base * multiplier, 10.0)) }
}

pub(super) fn locked_damage(w: &World, f: FighterId) -> Option<Real> {
    w.sandbox.as_ref()?.physics.pins.get(&f)?.damage
}

/// An explicit edit moves the lock with the damage slider.
pub(super) fn set_damage(w: &mut World, f: FighterId, value: Real) {
    w.fighter_mut(f).stats.damage = value;
    if settings(w, f).lock_damage
        && let Some(s) = &mut w.sandbox
    {
        s.physics.pins.entry(f).or_default().damage = Some(value);
    }
}

/// Also runs after an editor command while the world clock is stopped.
pub(super) fn sync(w: &mut World, f: FighterId) {
    if w.sandbox.is_none() || !w.fighters.contains(f) {
        return;
    }
    let s = settings(w, f);
    super::effects::armor(w, f, s.armor);
    let current_damage = w.fighter(f).stats.damage;
    let Some(sandbox) = w.sandbox.as_mut() else { return };
    let pin = sandbox.physics.pins.entry(f).or_default();
    if !s.lock_damage {
        pin.damage = None;
    } else if pin.damage.is_none() {
        pin.damage = Some(current_damage);
    }
    let damage = pin.damage;
    let scale = (s.size != 1.0).then_some(s.size);
    let resize = pin.size != scale;
    pin.size = scale;
    let was_invulnerable = pin.invulnerable;
    pin.invulnerable = s.invulnerable;
    if resize {
        let base = buffs::size_manager_scale(w, f);
        buffs::set_size_scale_to(w, f, base);
    }
    let fi = w.fighter_mut(f);
    if let Some(value) = damage {
        fi.stats.damage = value;
    }
    // Own exactly one count so a live evade, perk or spawn window survives a restore.
    let count = &mut fi.invuln.invuln_count;
    if s.invulnerable && (!was_invulnerable || *count <= 0) {
        *count = (*count).max(0).saturating_add(1);
    } else if was_invulnerable && !s.invulnerable {
        *count = count.saturating_sub(1).max(0);
    }
    if s.infinite_air {
        fi.jump.jumps = 0;
        fi.air.air_evades = 0;
        fi.air.air_specials = 0;
        fi.air.air_attack_available = true;
        fi.air.desaturated = false;
    }
    if s.infinite_dodge {
        fi.evade.evade_count = 0.0;
    } else if s.empty_dodge {
        fi.evade.evade_count = MAX_EVADE_COUNT;
    }
    let at = [fi.body.x, fi.body.y];
    let alive = fi.life.dead == 0.0;
    let sandbox = w.sandbox.as_mut().expect("active Sandbox");
    let pin = sandbox.physics.pins.get_mut(&f).expect("registered fighter");
    if !alive || (!s.hold && !s.frozen) || resize {
        pin.hold = None;
    }
    if alive && (s.hold || s.frozen) {
        let [x, y] = *pin.hold.get_or_insert(at);
        let b = &mut w.fighter_mut(f).body;
        b.x = x;
        b.y = y;
        b.prev_x = x;
        b.prev_y = y;
        // A time stop suspends a launch. A position pin cancels its motion.
        if s.hold {
            b.vx = 0.0;
            b.vy = 0.0;
        }
    }
    if s.frozen || s.hold {
        w.zoom.ko_zoom.take_if(|z| z.victim == f);
    }
}

/// Called after the final sync has relinquished the scale and invulnerability overrides.
pub(super) fn forget(w: &mut World, f: FighterId) {
    if let Some(s) = &mut w.sandbox {
        s.physics.pins.shift_remove(&f);
    }
}

pub(super) fn before(w: &mut World) {
    // The stage can move its blast bounds before the fighters' movement pass.
    enclosure(w);
    let Some(sandbox) = w.sandbox.as_mut() else { return };
    sandbox.physics.pins.retain(|f, _| w.fighters.contains(*f));
    for f in fighters(w) {
        sync(w, f);
        if frozen(w, f) {
            // As for a skipped custom fighter clock, discard taps during the stop.
            let input = tick::device_input(w, f);
            let fi = w.fighter_mut(f);
            fi.controls.held_closed = input;
            fi.body.prev_x = fi.body.x;
            fi.body.prev_y = fi.body.y;
            fi.frame.hit_this_frame = false;
            fi.frame.moved = false;
        } else if w.fighter(f).body.on_floor && gravity(w, f) < 0.0 && !settings(w, f).hold {
            // Walking has no falling step. Lift off the base so reverse gravity
            // also affects someone who hasn't jumped.
            body::set_grounded(w, f, false);
        }
    }
}

pub(super) fn after(w: &mut World) {
    if w.sandbox.as_ref().is_some_and(|s| s.environment.boundary != Boundary::Normal) {
        w.zoom.ko_zoom = None;
    }
    for f in fighters(w) {
        sync(w, f);
    }
}

pub(crate) fn skip_rescue(w: &World, f: FighterId) -> bool {
    w.sandbox.as_ref().is_some_and(|s| s.environment.boundary != Boundary::Normal) || settings(w, f).hold
}

/// Resolve even a launch that crossed the entire stage several times in one
/// tick without stepping through each crossing. Disabled only needs this
/// fallback for moves that bypass the ordinary capsule sweep.
fn edge(mode: Boundary, p: Real, v: Real, lo: Real, hi: Real) -> (Real, Real) {
    if !p.is_finite() || !v.is_finite() || hi <= lo {
        return ((lo + hi) * 0.5, 0.0);
    }
    if (lo..=hi).contains(&p) {
        return (p, v);
    }
    let span = hi - lo;
    match mode {
        Boundary::Normal => (p, v),
        Boundary::Disabled => (math::max(lo, math::min(p, hi)), 0.0),
        Boundary::Wrap => {
            if p < lo {
                (hi - (lo - p) % span, v)
            } else {
                (lo + (p - hi) % span, v)
            }
        }
        Boundary::Bounce => {
            let period = 2.0 * span;
            let mut phase = (p - lo) % period;
            if phase < 0.0 {
                phase += period;
            }
            if phase < span { (lo + phase, v) } else { (hi - (phase - span), -v) }
        }
    }
}

/// Returns true to bypass the ordinary blast check and its ring-out effects.
pub(crate) fn boundary(w: &mut World, f: FighterId) -> bool {
    let Some(sandbox) = &w.sandbox else { return false };
    let mode = sandbox.environment.boundary;
    if frozen(w, f) || settings(w, f).hold {
        return true;
    }
    if mode == Boundary::Normal {
        return false;
    }
    let b = &w.fighter(f).body;
    let y = fighter::actor_y(w, f);
    let bounds = w.stage.blast;
    let (r, h) =
        if mode == Boundary::Disabled { (body::cap_radius(w, f), body::capsule_half(w, f)) } else { (0.0, 0.0) };
    let (nx, vx) = edge(mode, b.x, b.vx, bounds.left + r, bounds.right - r);
    let (ny, vy) = edge(mode, y, b.vy, bounds.bottom + h, bounds.top - h);
    if b.x != nx || y != ny || b.vx != vx || b.vy != vy {
        moves::recall_move(w, f, nx, ny);
        reposition(w, f, [vx, vy]);
    }
    // Return to Normal with a fresh inside -> outside transition, even if a
    // wrap happened during a jump-out grace period.
    let life = &mut w.fighter_mut(f).life;
    life.blast_in |= 3;
    life.blast_listed = false;
    true
}

fn reposition(w: &mut World, f: FighterId, [vx, vy]: [Real; 2]) {
    body::set_grounded(w, f, false);
    let fi = w.fighter_mut(f);
    fi.body.prev_x = fi.body.x;
    fi.body.prev_y = fi.body.y;
    fi.body.vx = vx;
    fi.body.vy = vy;
    fi.hit.base_vx = vx;
    fi.hit.base_vy = vy;
}

/// Use the same safe move and anchor update as placement. The fighter keeps its current life and effects.
pub(super) fn to_spawn(w: &mut World, f: FighterId) -> Result<(), String> {
    let (position, facing) = w
        .players
        .iter()
        .position(|&id| id == f)
        .and_then(|i| w.stage.spawns.get(i))
        .map(|p| ([p.x, p.y], p.facing))
        .or_else(|| super::crowd::start(w, f))
        .ok_or("No spawn point for this fighter")?;
    launch(w, f, Some(position), None)?;
    fighter::set_facing(w, f, facing);
    Ok(())
}

/// Targets are capsule centres in stage coordinates. Throwing releases an
/// editor pin, while moving a pinned dummy moves its anchor with it.
pub fn launch(w: &mut World, f: FighterId, pos: Option<[Real; 2]>, velocity: Option<[Real; 2]>) -> Result<(), String> {
    if velocity.is_some_and(|v| v.iter().any(|x| x.abs() > 100_000.)) {
        return Err("Throw velocity is out of range".into());
    }
    redirect(w, f, pos, velocity)
}

// A portal can redirect momentum from a hit above the editor's manual throw limit.
pub(super) fn redirect(
    w: &mut World,
    f: FighterId,
    pos: Option<[Real; 2]>,
    velocity: Option<[Real; 2]>,
) -> Result<(), String> {
    if w.sandbox.is_none() {
        return Err("Lab Tools are off".into());
    }
    if pos.is_none() && velocity.is_none() {
        return Err("Choose a destination or throw velocity".into());
    }
    let fi = w.fighters.get(f).ok_or("Fighter is gone")?;
    if fi.life.dead != 0.0 || fi.shapes.carried.is_some() || fi.moves.pull.is_some() || fi.buffs.grappled {
        return Err("Wait for the fighter to return or detach".into());
    }
    let speed = velocity.unwrap_or([0.0; 2]);
    if !speed.iter().all(|v| v.is_finite()) {
        return Err("Throw velocity is out of range".into());
    }
    if let Some([x, y]) = pos {
        let b = w.stage.blast;
        if !(b.left..=b.right).contains(&x) || !(b.bottom..=b.top).contains(&y) {
            return Err("Choose a point inside the arena".into());
        }
        if !fighter_teleport_to(w, f, x, y) {
            return Err("No room for this fighter here".into());
        }
    }
    if w.fighter(f).holds.hold.is_some() {
        holds::end_hold_buff(w, f);
    }
    if !w.fighter(f).holds.hold_victims.is_empty() {
        holds::holder_interrupted(w, f);
    }
    w.zoom.ko_zoom.take_if(|z| z.victim == f);
    moves::drop_impulses(w, f);
    reposition(w, f, speed);
    let fi = w.fighter_mut(f);
    if fi.hit.free_launch && fi.hit.hitstun <= 0.0 {
        fi.hit.launch = None;
    } else if let Some(l) = &mut fi.hit.launch {
        // Keep the stun clock but replace the pending hit's launch.
        l.di = true;
        [l.vx, l.vy] = speed;
    }
    let sandbox = w.sandbox.as_mut().expect("active Sandbox");
    if let Some(pin) = sandbox.physics.pins.get_mut(&f) {
        pin.hold = None;
    }
    if velocity.is_some()
        && let Some(s) = sandbox.fighters.get_mut(&f)
        && s.hold
    {
        s.hold = false;
        super::remember(&mut sandbox.individual, f, super::Setting::Hold(false));
    }
    sync(w, f);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        Boundary::{Bounce, Disabled, Wrap},
        edge,
    };

    use crate::fighter::{self, moves};
    use crate::input::NO_INPUT;
    use crate::sandbox::{self, Command, Setting, Target};
    use crate::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn editor_pins_survive_steps_and_return_the_original_scale_and_invulnerability() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
        let mut w = crate::World::new(data.into(), 7, &setup).expect("bind");
        sandbox::enable(&mut w);
        let [a, b] = [w.players[0], w.players[1]];
        let half = fighter::cap_half(&w, a);
        let jump = moves::jump_velocity(&w, a);
        let walk = fighter::max_walk(&w, a);
        let f = w.fighter_mut(a);
        f.invuln.invuln_count = 2;
        f.air.air_specials = 2;
        f.air.air_evades = 2;
        f.jump.jumps = 2;
        f.evade.evade_count = 80.0;
        for option in [
            Setting::Size(2.0),
            Setting::Size(2.0),
            Setting::Invulnerable(true),
            Setting::InfiniteAir(true),
            Setting::InfiniteDodge(true),
            Setting::Speed(2.0),
            Setting::Jump(0.0),
            Setting::Frozen(true),
        ] {
            sandbox::apply(&mut w, &Command::Set(Target::Me, option)).unwrap();
        }
        let tick = w.fighter(a).clock.tick;
        let other_tick = w.fighter(b).clock.tick;
        let inputs = &[NO_INPUT; 2];
        w.step(inputs);
        w.step(inputs);
        assert_eq!(w.fighter(a).clock.tick, tick);
        assert!(w.fighter(b).clock.tick > other_tick);
        assert_eq!(fighter::cap_half(&w, a), half * 2.0);
        assert_eq!(fighter::max_walk(&w, a), walk * 2.0);
        assert_eq!(moves::jump_velocity(&w, a), 0.0);
        assert_eq!(w.fighter(a).invuln.invuln_count, 3);
        assert_eq!(w.fighter(a).evade.evade_count, 0.0);
        assert_eq!(w.fighter(a).air.air_specials, 0);
        assert_eq!(w.fighter(a).air.air_evades, 0);
        assert_eq!(w.fighter(a).jump.jumps, 0);
        sandbox::apply(&mut w, &Command::Restore(Target::Me)).unwrap();
        assert_eq!(fighter::cap_half(&w, a), half);
        assert_eq!(fighter::max_walk(&w, a), walk);
        assert_eq!(moves::jump_velocity(&w, a), jump);
        assert_eq!(w.fighter(a).invuln.invuln_count, 2);

        sandbox::apply(&mut w, &Command::Set(Target::Me, Setting::Hold(true))).unwrap();
        let bounds = w.stage.blast;
        let point = [(bounds.left + bounds.right) * 0.5, bounds.top - 2.0 * half];
        super::launch(&mut w, a, Some(point), None).unwrap();
        let anchor = w.fighter(a).body.y;
        assert!(super::launch(&mut w, a, Some([point[0], bounds.top + 1.0]), None).is_err());
        w.step(inputs);
        assert_eq!(w.fighter(a).body.y, anchor);
        assert_eq!(w.fighter(a).body.vy, 0.0);
        assert!(w.fighter(a).clock.tick > tick);
        super::launch(&mut w, a, None, Some([0.0, -2000.0])).unwrap();
        assert!(!sandbox::settings(&w, a).hold);
        assert!(sandbox::saved(&w).contains(&Command::Set(Target::One(0), Setting::Hold(false))));
        w.step(inputs);
        assert!(w.fighter(a).body.y < anchor);
    }

    #[test]
    fn damage_and_spawn_pins_follow_the_fighter_through_turns_and_new_lives() {
        use crate::sandbox::{Behavior, Facing, Spawn, SpawnKind};

        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..Default::default() };
        let mut w =
            crate::World::new(data.into(), 7, &MatchSetup { players: vec![p.clone(), p], ..Default::default() })
                .unwrap();
        sandbox::enable(&mut w);
        let me = w.players[0];
        let other = w.players[1];
        let start = w.stage.spawns[0];
        let bounds = w.stage.blast;
        let home = [(bounds.left + bounds.right) * 0.5, bounds.top - 320.0];
        let spawn = Spawn {
            kind: SpawnKind::Bot("shaggy".into()),
            position: Some(home),
            behavior: Behavior::Idle,
            endless: true,
            damage: 23.0,
            facing: Facing::Left,
            ..Default::default()
        };
        // Existing fighters keep their own value. A later addition inherits the rule at its own damage.
        for command in [
            Command::Damage(Target::Me, 45.25),
            Command::Set(Target::All, Setting::LockDamage(true)),
            Command::Set(Target::One(1), Setting::LockDamage(false)),
            Command::Spawn(spawn),
        ] {
            sandbox::apply(&mut w, &command).unwrap();
        }
        let bot = sandbox::crowd::extras(&w)[0];
        let undo = sandbox::fork(&w);
        let old = fighter::facing(&w, me);
        sandbox::apply(&mut w, &Command::Turn(Target::All)).unwrap();
        assert_eq!(fighter::facing(&w, me), -old);
        assert_eq!(fighter::facing(&w, bot), 1.0);
        assert_eq!(fighter::facing(&undo, me), old);
        sandbox::apply(&mut w, &Command::Set(Target::All, Setting::Hold(true))).unwrap();
        sandbox::apply(&mut w, &Command::Damage(Target::One(2), 87.5)).unwrap();
        for f in [me, other, bot] {
            let fi = w.fighter_mut(f);
            fi.stats.damage = 10.0;
            fi.body.vx = 130.0;
            fi.body.x += 120.0;
        }
        sandbox::apply(&mut w, &Command::ToSpawn(Target::All)).unwrap();
        w.step(&[NO_INPUT; 2]);
        for (f, x, y, facing, locked) in
            [(me, start.x, start.y, start.facing, 45.25), (bot, home[0], home[1], -1.0, 87.5)]
        {
            let fi = w.fighter(f);
            assert_eq!([fi.body.x, fi.body.y, fi.body.prev_x, fi.body.prev_y], [x, y, x, y]);
            assert_eq!([fi.body.vx, fi.body.vy], [0.0, 0.0]);
            assert_eq!(fighter::facing(&w, f), facing);
            assert_eq!(fi.stats.damage, locked);
        }
        assert_eq!(w.fighter(other).stats.damage, 10.0);
        assert_eq!(undo.fighter(bot).stats.damage, 23.0);
        let saved = sandbox::saved(&w);
        w.fighter_mut(bot).life.dead = 1.0;
        sandbox::crowd::after(&mut w);
        sandbox::crowd::before(&mut w);
        assert_eq!(w.fighter(bot).life.dead, 0.0);
        assert_eq!(w.fighter(bot).stats.damage, 87.5);
        sandbox::apply(&mut w, &Command::Restore(Target::All)).unwrap();
        sandbox::apply(&mut w, &Command::Damage(Target::All, 0.0)).unwrap();
        for cmd in &saved {
            sandbox::apply(&mut w, cmd).unwrap();
        }
        assert_eq!(w.fighter(me).stats.damage, 45.25);
        assert_eq!(w.fighter(bot).stats.damage, 87.5);
        assert!(!sandbox::settings(&w, other).lock_damage);
        sandbox::apply(&mut w, &Command::Set(Target::One(2), Setting::LockDamage(false))).unwrap();
        w.fighter_mut(bot).stats.damage = 2.0;
        super::after(&mut w);
        assert_eq!(w.fighter(bot).stats.damage, 2.0);
    }

    #[test]
    fn switching_tree_fort_hazards_reinstalls_the_pillars_on_a_detached_stage() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "treehouse").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], allow_hazards: false, ..Default::default() };
        let parked = crate::World::new(data.into(), 7, &setup).expect("bind");
        let mut w = sandbox::fork(&parked);
        sandbox::enable(&mut w);
        assert!(super::has_hazards(&w));
        for enabled in [false, true, false, true] {
            let mut env = w.sandbox.as_ref().unwrap().environment;
            env.hazards = enabled;
            sandbox::apply(&mut w, &Command::World(env)).unwrap();
            w.step(&[NO_INPUT; 2]);
            let super::StageOwn::TreeFort(trees) = &w.stage_run.as_ref().unwrap().s else { panic!("Tree Fort") };
            assert_eq!(!trees.tick.is_empty(), enabled);
            assert_eq!(w.setup.allow_hazards, enabled);
            assert!(!parked.setup.allow_hazards);
        }
    }

    #[test]
    fn disabled_blast_zones_make_a_walkable_floor_and_recovery_walls() {
        use crate::input::InputState;
        use crate::sandbox::Boundary::Normal;

        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..Default::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
        let parked = crate::World::new(data.into(), 7, &setup).unwrap();
        let mut w = sandbox::fork(&parked);
        sandbox::enable(&mut w);
        let mode = |w: &mut crate::World, boundary| {
            let mut env = w.sandbox.as_ref().unwrap().environment;
            env.boundary = boundary;
            sandbox::apply(w, &Command::World(env)).unwrap();
        };
        let f = w.players[0];
        let b = w.stage.blast;
        let half = fighter::capsule_half(&w, f);
        let radius = fighter::cap_radius(&w, f);
        let x = b.left + 300.0;
        mode(&mut w, Disabled);
        super::launch(&mut w, f, Some([x, b.bottom + half + 150.0]), Some([0.0, -1800.0])).unwrap();
        let fi = w.fighter_mut(f);
        fi.jump.jumps = 2;
        fi.air.air_evades = 2;
        fi.air.air_specials = 2;
        for _ in 0..24 {
            w.step(&[NO_INPUT; 2]);
        }
        let landed = w.fighter(f);
        assert!(landed.body.on_floor);
        assert!((landed.body.y - half - b.bottom).abs() < 5.0);
        assert_eq!((landed.jump.jumps, landed.air.air_evades, landed.air.air_specials), (0, 0, 0));
        let floor_y = landed.body.y;
        let mut fork = sandbox::fork(&w);
        for _ in 0..8 {
            w.step(&[InputState { x: 1.0, ..NO_INPUT }, NO_INPUT]);
        }
        assert!(w.fighter(f).body.on_floor && w.fighter(f).body.x > x);
        for _ in 0..6 {
            w.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
        }
        assert!(!w.fighter(f).body.on_floor && w.fighter(f).body.y > floor_y);

        // A fork can remove its own base, then apply the saved rule on new bounds.
        let saved = Command::World(w.sandbox.as_ref().unwrap().environment);
        mode(&mut fork, Normal);
        assert!(!fork.fighter(f).body.on_floor);
        assert!(fork.fighter(f).platforms.base.is_none());
        assert!(fork.runtime_solids.is_none() && parked.runtime_solids.is_none());
        fork.step(&[NO_INPUT; 2]);
        assert!(fork.fighter(f).body.y < floor_y);
        fork.stage.blast.bottom -= 200.0;
        sandbox::apply(&mut fork, &saved).unwrap();
        let floor = crate::world::stage::runtime_floor_boxes(&fork).next().unwrap();
        assert_eq!(floor.t0, fork.stage.blast.bottom);
        fork.stage.blast.bottom -= 100.0;
        fork.step(&[NO_INPUT; 2]);
        let floor = crate::world::stage::runtime_floor_boxes(&fork).next().unwrap();
        assert_eq!(floor.t0, fork.stage.blast.bottom);
        assert_eq!(crate::world::stage::runtime_floor_boxes(&w).next().unwrap().t0, b.bottom);

        let mut wall = sandbox::fork(&w);
        super::launch(&mut wall, f, Some([b.left + radius + 40.0, b.bottom + 600.0]), Some([-3000.0, 0.0])).unwrap();
        wall.step(&[NO_INPUT; 2]);
        assert!(wall.fighter(f).body.x >= b.left + radius - 1.0);
        fighter::set_facing(&mut wall, f, -1.0);
        assert!(moves::wall_trace(&wall, f));
        assert!(moves::try_wall_jump(&mut wall, f));
        assert!(wall.fighter(f).moves.net.as_ref().is_some_and(|v| v.vx > 0.0 && v.vy > 0.0));

        super::launch(&mut w, f, Some([x, b.top - half - 40.0]), Some([0.0, 5000.0])).unwrap();
        w.step(&[NO_INPUT; 2]);
        assert!(fighter::actor_y(&w, f) + half <= b.top + 1.0);
        assert_eq!(w.fighter(f).life.dead, 0.0);
        for boundary in [Normal, Bounce, Wrap] {
            mode(&mut w, Disabled);
            mode(&mut w, Disabled);
            assert_eq!(crate::world::stage::runtime_floor_boxes(&w).count(), 4);
            mode(&mut w, boundary);
            assert!(w.runtime_solids.is_none());
        }
    }

    #[test]
    fn fast_launch_preserves_overshoot_and_direction() {
        assert_eq!(edge(Wrap, 107.0, 40.0, -10.0, 10.0), (7.0, 40.0));
        assert_eq!(edge(Wrap, -107.0, -40.0, -10.0, 10.0), (-7.0, -40.0));
        assert_eq!(edge(Bounce, 107.0, 40.0, -10.0, 10.0), (-7.0, -40.0));
        assert_eq!(edge(Bounce, -107.0, -40.0, -10.0, 10.0), (7.0, 40.0));
        assert_eq!(edge(Bounce, 47.0, 40.0, -10.0, 10.0), (7.0, 40.0));
        assert_eq!(edge(Disabled, -200.0, -50.0, -10.0, 10.0), (-10.0, 0.0));
        assert_eq!(edge(Wrap, -200.0, -50.0, 5.0, 5.0), (5.0, 0.0));
    }
}
