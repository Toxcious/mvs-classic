//! Timers and declarative actions, followed by one transactional Wasm call.

use super::{Binding, MAX_EVENTS, StageLogic, World, slot};
use crate::math::to_int32;
use mvs_script::{Budget, Fault, WorldCommand, WorldView};
use mvs_stage::logic::{Action, Logic, Trigger};

/// Resolve layout names to stable indices once, when the stage binds.
#[derive(Debug)]
pub(super) struct Rule {
    source: i32,
    kind: i32,
    phase: Option<i32>,
    commands: Vec<WorldCommand>,
}

pub(super) fn compile(logic: &Logic) -> Vec<Rule> {
    let index = |name: &str| slot(logic.index(name).expect("a validated stage object"));
    logic
        .rules
        .iter()
        .map(|r| {
            let commands = r
                .actions
                .iter()
                .map(|a| match a {
                    Action::Move { object, to: [x, y] } => {
                        WorldCommand::Move { object: index(object).cast_unsigned(), x: *x, y: *y }
                    }
                    Action::Rotate { object, centidegrees } => {
                        WorldCommand::Rotate { object: index(object).cast_unsigned(), centidegrees: *centidegrees }
                    }
                    Action::Enable { object, active } => {
                        WorldCommand::Enable { object: index(object).cast_unsigned(), active: *active }
                    }
                    Action::Timer { object, ticks } => {
                        WorldCommand::Timer { object: index(object).cast_unsigned(), ticks: u32::from(*ticks) }
                    }
                    Action::Signal { value } => WorldCommand::Signal(*value),
                    Action::Phase { value } => WorldCommand::Phase(*value),
                })
                .collect();
            Rule { source: r.source.as_deref().map_or(-1, index), kind: r.when as i32, phase: r.phase, commands }
        })
        .collect()
}

fn apply(run: &mut StageLogic, command: WorldCommand) {
    match command {
        WorldCommand::Move { object, x, y } => {
            let state = &mut run.objects[object as usize];
            (state.x, state.y) = (x, y);
            // Explicit repositioning starts a projectile's next arc at the new launch point.
            state.flight = None;
        }
        WorldCommand::Rotate { object, centidegrees } => run.objects[object as usize].centidegrees = centidegrees,
        WorldCommand::Timer { object, ticks } => run.objects[object as usize].timer = ticks,
        WorldCommand::Enable { object, active } => run.objects[object as usize].set_active(active),
        WorldCommand::Phase(phase) => run.phase = phase,
        WorldCommand::Signal(value) => run.signals.push(value),
        _ => unreachable!("only the stage interface is linked"),
    }
}

fn view(w: &World, run: &StageLogic, draw: u32) -> WorldView {
    let mut snapshot = WorldView {
        tick: run.tick,
        seed: draw,
        phase: run.phase,
        hazards: w.setup.allow_hazards,
        events: run.events.clone(),
        ..WorldView::default()
    };
    for &f in &w.players {
        let fighter = w.fighter(f);
        let b = &fighter.body;
        snapshot.players.push([
            to_int32(b.x),
            to_int32(b.y),
            to_int32(b.vx),
            to_int32(b.vy),
            fighter.team.team,
            to_int32(fighter.stats.damage),
            i32::from(fighter.life.dead <= 0.0),
            fighter.stats.ring_outs,
        ]);
    }
    for o in &run.objects {
        snapshot.objects.push([
            o.x,
            o.y,
            o.centidegrees,
            i32::from(o.active),
            i32::from(o.health),
            o.timer.cast_signed(),
            o.occupants.cast_signed(),
            o.generation.cast_signed(),
        ]);
    }
    // Snapshot rows follow contact rows. An item or projectile has its own sequence number
    // and a location, even when it didn't cross any sensor.
    for (_, p) in w.actors.projectiles.iter().filter(|(_, p)| !p.dead) {
        if snapshot.events.len() >= MAX_EVENTS {
            break;
        }
        let owner = w.players.iter().position(|&id| Some(id) == p.owner).map_or(-1, slot);
        snapshot.events.push([-1, -1, p.seq, to_int32(p.x), to_int32(p.y), to_int32(p.vx), to_int32(p.vy), owner]);
    }
    for (_, it) in w.actors.items.iter().filter(|(_, it)| !it.dead && !it.pooled) {
        if snapshot.events.len() >= MAX_EVENTS {
            break;
        }
        snapshot.events.push([
            -2,
            -1,
            it.seq,
            to_int32(it.x),
            to_int32(it.y),
            to_int32(it.vx),
            to_int32(it.vy),
            it.holder,
        ]);
    }
    snapshot
}

fn script(view: &WorldView, binding: &Binding, run: &mut StageLogic) -> Result<(), Fault> {
    let Some(program) = &binding.program else { return Ok(()) };
    let mut words = run.words.clone();
    let commands = program.tick(view, &mut words, &mut Budget::default())?;
    for &cmd in &commands {
        match cmd {
            WorldCommand::Rotate { object, .. } | WorldCommand::Enable { object, .. }
                if binding.logic.objects[object as usize].platform.is_some() =>
            {
                return Err(Fault::Invalid("a one-way platform may only translate"));
            }
            WorldCommand::Score { .. } | WorldCommand::Finish { .. } | WorldCommand::Effect { .. } => {
                return Err(Fault::Invalid("not a stage command"));
            }
            _ => {}
        }
    }
    run.words = words;
    for cmd in commands {
        apply(run, cmd);
    }
    Ok(())
}

pub(super) fn advance(w: &World, binding: &Binding, run: &mut StageLogic) {
    if run.fault.is_some() {
        run.events.clear();
        return;
    }
    let mut random = crate::rng::Rng::new(run.random);
    let draw = crate::math::to_uint32(random.next() * 16777216.0);
    run.random = random.s;
    for (i, spec) in binding.logic.objects.iter().enumerate() {
        if spec.hazard && !w.setup.allow_hazards {
            continue;
        }
        let object = &mut run.objects[i];
        if object.flight.as_ref().is_some_and(|f| f.spent) {
            object.set_active(false);
        }
        if spec.health != 0 && object.health == 0 && object.active {
            object.set_active(false);
        }
        if let Some(path) = spec.path {
            let period = u32::from(path.period);
            let cycle = run.tick % period;
            let k = i64::from(cycle.min(period - cycle)) * 2;
            let [x, y] = path.to.map(|d| i32::try_from(i64::from(d) * k / i64::from(period)).expect("a bounded path"));
            (object.x, object.y) = (x, y);
        }
        if object.timer != 0 {
            object.timer -= 1;
            if object.timer == 0 {
                run.event(Trigger::Timer, i, -1, 0, 0, 0);
            }
        }
    }
    // One firing per rule, even when several players hit its switch on the same tick.
    // Rule order is the order in the file, with the current phase checked at each rule.
    for rule in &binding.rules {
        if rule.phase.is_some_and(|p| run.phase != p)
            || !run.events.iter().any(|e| e[0] == rule.kind && e[1] == rule.source)
        {
            continue;
        }
        for &cmd in &rule.commands {
            apply(run, cmd);
        }
    }
    if binding.program.is_some()
        && let Err(fault) = script(&view(w, run, draw), binding, run)
    {
        if fault == Fault::Unavailable {
            w.script_failed.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // Keep the last safe terrain motionless. Leave no active damage volumes,
        // re-entrant events or pending rebuild from the failed guest.
        run.fault = Some(format!("{fault:?}"));
        for (spec, state) in binding.logic.objects.iter().zip(&mut run.objects) {
            state.waiting = false;
            if spec.hazard {
                state.set_active(false);
            }
        }
    }
    run.events.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{StateHasher, hash_of};
    use crate::world::stage_logic::ActiveStage;
    use mvs_script::{Interface, compile_world};

    #[test]
    fn stage_batch_rejects_all_writes_if_one_terrain_request_is_invalid() {
        assert_eq!(hash_of(&ActiveStage::default()), StateHasher::default().finish());
        let bytes = wat::parse_str(
            r#"(module
            (import "mvs_stage_v1" "write_i32" (func $word (param i32 i32)))
            (import "mvs_stage_v1" "move" (func $move (param i32 i32 i32)))
            (import "mvs_stage_v1" "enable" (func $enable (param i32 i32)))
            (memory (export "memory") 1 1)
            (func (export "tick")
                (call $word (i32.const 0) (i32.const 42))
                (call $move (i32.const 0) (i32.const 100) (i32.const 0))
                (call $enable (i32.const 1) (i32.const 0))))"#,
        )
        .unwrap();
        let logic = mvs_stage::logic::switchyard();
        let program = Some(compile_world(&bytes, Interface::Stage).unwrap());
        let binding = Binding { logic, program, rules: vec![], seed: 1 };
        let view = WorldView { objects: vec![[0; 8]; binding.logic.objects.len()], ..Default::default() };
        let mut run = StageLogic::new(&binding, false);
        let before = hash_of(&run);
        assert!(matches!(script(&view, &binding, &mut run), Err(Fault::Invalid(_))));
        assert_eq!(hash_of(&run), before);
    }
}
