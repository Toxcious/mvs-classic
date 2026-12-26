//! A buff that starts counting the recipient's hits after a delay. A direct
//! stack addition also advances the count, even before the hit binding.

use super::{BuffHooks, BuffRef, BuffSignal, BuffSignalArg, FighterId, Name, Real, World, buff, stack_buff};
use crate::events::{UiStateOp, UiStateParams};

pub(crate) trait Rules {
    fn begin(w: &mut World, f: FighterId, b: BuffRef, by: Option<FighterId>, seconds: Option<Real>);
    fn state(w: &mut World, b: BuffRef) -> Option<(&mut i32, &mut bool)>;
    fn limit(w: &World, b: BuffRef) -> Real;
    fn icon(w: &World, b: BuffRef) -> Option<(Name, Name)>;
    fn pop(w: &mut World, f: FighterId, b: BuffRef, hit: bool);
}

fn display<R: Rules>(w: &mut World, f: FighterId, b: BuffRef, show: bool) {
    let Some((id, icon_material)) = R::icon(w, b) else { return };
    let shown = show && buff(w, b).is_some_and(|x| x.frames > 0.0 && x.stacks >= 0.0);
    let ops = &mut w.fighter_mut(f).controls.ui_state_ops;
    if shown {
        ops.push(UiStateOp::Add(UiStateParams {
            id,
            state_type: 2,
            display_type: 0,
            current_value: -1.0,
            max_value: -1.0,
            timer: -1.0,
            icon_material,
            active: true,
            pop_text: Name::NONE,
            auto_remove_time: -1.0,
            subicon: None,
        }));
    } else {
        ops.push(UiStateOp::Remove(id));
    }
}

fn tick<R: Rules>(w: &mut World, f: FighterId, b: BuffRef) -> bool {
    let Some((delay, _)) = R::state(w, b) else { return false };
    if *delay <= 0 {
        return false;
    }
    *delay -= 1;
    if *delay == 0 {
        R::pop(w, f, b, false);
        display::<R>(w, f, b, true);
        if let Some((_, bound)) = R::state(w, b) {
            *bound = true;
        }
    }
    false
}

fn on<R: Rules>(w: &mut World, f: FighterId, b: BuffRef, s: BuffSignal, _: &BuffSignalArg) -> bool {
    if s == BuffSignal::HitEnemy && R::state(w, b).is_some_and(|(_, bound)| *bound) {
        stack_buff(w, f, b, 1.0);
        if buff(w, b).is_some_and(|x| x.frames > 0.0) {
            R::pop(w, f, b, true);
        }
    }
    false
}

fn stacks<R: Rules>(w: &mut World, f: FighterId, b: BuffRef, added: bool) -> bool {
    if !added {
        return false;
    }
    display::<R>(w, f, b, true);
    buff(w, b).is_some_and(|x| x.stacks >= R::limit(w, b))
}

pub(crate) fn hooks<R: Rules>() -> BuffHooks {
    BuffHooks {
        begin: Some(R::begin),
        tick: Some(tick::<R>),
        on: Some(on::<R>),
        stacks: Some(stacks::<R>),
        end: Some(|w, f, b| display::<R>(w, f, b, false)),
        ..BuffHooks::default()
    }
}
