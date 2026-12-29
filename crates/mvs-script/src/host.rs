//! The only imports a guest can see. Work comes out of Wasmtime's live
//! fuel counter, even when the sim eventually refuses a staged request.
use crate::{Budget, Commands, Fault, Phase};
use wasmtime::{Caller, Linker, Result};

#[derive(Default)]
pub(super) struct Host {
    pub slots: Vec<crate::Helper>,
    pub words: Vec<i32>,
    pub commands: Commands,
    pub budget: Budget,
    pub fault: Option<Fault>,
    pub view: crate::View,
    pub phase: Option<Phase>,
    pub event: Option<crate::Event>,
    pub world: crate::WorldView,
    pub batch: Vec<crate::WorldCommand>,
}

pub(super) type Call<'a> = Caller<'a, Host>;

pub(super) fn fail<T>(call: &mut Call<'_>, fault: Fault) -> Result<T> {
    call.data_mut().fault = Some(fault);
    wasmtime::bail!("callback interrupted")
}

pub(super) enum Access {
    Scalar,
    Command,
    ActorChoice,
}

pub(super) fn charge(call: &mut Call<'_>, access: Access) -> Result<()> {
    let (left, cost) = match access {
        Access::Scalar => (&mut call.data_mut().budget.queries, 8),
        Access::Command | Access::ActorChoice => {
            // This also covers helper orders and imports such as impulse
            // that normally work in more than one phase.
            if matches!(call.data().phase, Some(Phase::TeamOutcome { .. })) {
                return fail(call, Fault::Invalid("team observations cannot issue commands"));
            }
            if matches!(access, Access::ActorChoice) != matches!(call.data().phase, Some(Phase::Actor { .. })) {
                return fail(call, Fault::Invalid("actor command phase"));
            }
            (&mut call.data_mut().budget.commands, 16)
        }
    };
    if *left == 0 {
        return fail(call, Fault::Overrun);
    }
    *left -= 1;
    let Some(balance) = call.get_fuel()?.checked_sub(cost) else {
        call.set_fuel(0)?;
        return fail(call, Fault::Overrun);
    };
    call.set_fuel(balance)
}

fn button(call: &mut Call<'_>, index: u32) -> Result<(u32, u32)> {
    let Some(Phase::BeforeControl { pressed, .. }) = call.data().phase else {
        return fail(call, Fault::Invalid("control phase"));
    };
    if index >= 5 {
        return fail(call, Fault::Invalid("button index"));
    }
    Ok((pressed, 1 << index))
}

pub(super) fn words(linker: &mut Linker<Host>, abi: &str) -> Result<()> {
    linker.func_wrap(abi, "read_i32", |mut c: Call<'_>, i: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().words.get(i as usize) {
            Some(&v) => Ok(v),
            None => fail(&mut c, Fault::Invalid("word index")),
        }
    })?;
    linker.func_wrap(abi, "write_i32", |mut c: Call<'_>, i: u32, value: i32| -> Result<()> {
        charge(&mut c, Access::Scalar)?;
        let Some(slot) = c.data_mut().words.get_mut(i as usize) else {
            return fail(&mut c, Fault::Invalid("word index"));
        };
        *slot = value;
        Ok(())
    })?;
    Ok(())
}

pub(super) fn imports(linker: &mut Linker<Host>) -> Result<()> {
    const ABI: &str = "mvs_v1";
    words(linker, ABI)?;
    linker.func_wrap(ABI, "clock_info", |mut c: Call<'_>, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().view.clock.get(field as usize) {
            Some(&v) => Ok(v),
            None => fail(&mut c, Fault::Invalid("clock query")),
        }
    })?;
    linker.func_wrap(
        ABI,
        "clock",
        |mut c: Call<'_>, target: i32, stock: i32, rate: u32, ticks: u32| -> Result<()> {
            charge(&mut c, Access::Command)?;
            if !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
                || c.data().commands.clock.is_some()
                || target < 0
                || stock < 0
                || rate > 65536
                || ticks > 600
            {
                return fail(&mut c, Fault::Invalid("clock order"));
            }
            c.data_mut().commands.clock =
                Some(crate::ClockOrder { target, stock, rate, ticks: u16::try_from(ticks).expect("bounded duration") });
            Ok(())
        },
    )?;
    linker.func_wrap(ABI, "history", |mut c: Call<'_>, age: u32, field: u32| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        let samples = &c.data().view.history;
        if age == 0 && field == 0 {
            return Ok(f32::from(u16::try_from(samples.len()).expect("bounded history")));
        }
        if age == 0 || age as usize > crate::HISTORY_LIMIT || field >= 5 {
            return fail(&mut c, Fault::Invalid("history query"));
        }
        let value = samples.get(age as usize - 1).map_or(0., |p| p[field as usize]);
        if !value.is_finite() {
            return fail(&mut c, Fault::Invalid("invalid sample"));
        }
        Ok(value)
    })?;
    linker.func_wrap(ABI, "rewind", |mut c: Call<'_>, age: u32, flags: i32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        if !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            || c.data().commands.rewind.is_some()
            || !(1..=crate::HISTORY_LIMIT).contains(&(age as usize))
            || !(0..=3).contains(&flags)
        {
            return fail(&mut c, Fault::Invalid("rewind order"));
        }
        c.data_mut().commands.rewind =
            Some(crate::RewindOrder { age: u16::try_from(age).expect("bounded age"), flags });
        Ok(())
    })?;
    linker.func_wrap(ABI, "portal", |mut c: Call<'_>, field: u32| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().view.portal.get(field as usize) {
            Some(&v) if v.is_finite() => Ok(v),
            _ => fail(&mut c, Fault::Invalid("portal query")),
        }
    })?;
    linker.func_wrap(
        ABI,
        "gate",
        |mut c: Call<'_>,
         generation: i32,
         op: i32,
         ax: f32,
         ay: f32,
         bx: f32,
         by: f32,
         radius: f32,
         ticks: u32,
         mask: i32|
         -> Result<()> {
            charge(&mut c, Access::Command)?;
            let Ok(ticks) = u16::try_from(ticks) else { return fail(&mut c, Fault::Invalid("portal duration")) };
            let valid = match op {
                1 => {
                    ticks > 0
                        && (1.0..=1000.).contains(&radius)
                        && (1..=15).contains(&mask)
                        && mask & 7 != 0
                        && [ax, ay, bx, by].into_iter().all(|v| v.abs() <= 65535.)
                }
                -1 => ticks == 0 && mask == 0 && [ax, ay, bx, by, radius] == [0.; 5],
                _ => false,
            };
            if !valid
                || c.data().commands.portal.is_some()
                || !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            {
                return fail(&mut c, Fault::Invalid("portal order"));
            }
            c.data_mut().commands.portal =
                Some(crate::PortalOrder { generation, op, a: [ax, ay], b: [bx, by], radius, ticks, mask });
            Ok(())
        },
    )?;
    linker.func_wrap(ABI, "body", |mut c: Call<'_>, slot: u32, field: u32| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().view.bodies.get(slot as usize).and_then(|v| v.get(field as usize)) {
            Some(&v) if v.is_finite() => Ok(v),
            _ => fail(&mut c, Fault::Invalid("body query")),
        }
    })?;
    linker.func_wrap(
        ABI,
        "puppet",
        |mut c: Call<'_>,
         slot: u32,
         generation: i32,
         op: i32,
         x: f32,
         y: f32,
         ticks: u32,
         horizontal: f32,
         vertical: f32,
         buttons: i32|
         -> Result<()> {
            charge(&mut c, Access::Command)?;
            let Ok(ticks) = u16::try_from(ticks) else { return fail(&mut c, Fault::Invalid("body duration")) };
            let valid = match op {
                1 => ticks > 0 && x.abs() <= 65535. && y.abs() <= 65535.,
                0 | -1 => {
                    ticks == 0
                        && x == 0.
                        && y == 0.
                        && (op == 0 || (horizontal == 0. && vertical == 0. && buttons == 0))
                }
                _ => false,
            };
            if !valid
                || !(horizontal.abs() <= 1. && vertical.abs() <= 1.)
                || !(0..=15).contains(&buttons)
                || !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            {
                return fail(&mut c, Fault::Invalid("body order"));
            }
            let Some(order @ None) = c.data_mut().commands.bodies.get_mut(slot as usize) else {
                return fail(&mut c, Fault::Invalid("duplicate or invalid body slot"));
            };
            *order = Some(crate::BodyOrder {
                start: None,
                generation,
                op,
                offset: [x, y],
                ticks,
                axes: [horizontal, vertical],
                buttons,
            });
            Ok(())
        },
    )?;
    linker.func_wrap(ABI, "body_move", |mut c: Call<'_>, slot: u32, generation: i32, index: u32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        if !matches!(c.data().phase, Some(Phase::BeforeControl { .. })) {
            return fail(&mut c, Fault::Invalid("body move phase"));
        }
        let Some(order @ None) = c.data_mut().commands.bodies.get_mut(slot as usize) else {
            return fail(&mut c, Fault::Invalid("duplicate or invalid body slot"));
        };
        *order = Some(crate::BodyOrder {
            start: Some(index),
            generation,
            op: 0,
            offset: [0.; 2],
            ticks: 0,
            axes: [0.; 2],
            buttons: 0,
        });
        Ok(())
    })?;
    linker.func_wrap(ABI, "fighter", |mut c: Call<'_>, side: u32, field: u32| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().view.fighters.get(side as usize).and_then(|v| v.get(field as usize)) {
            Some(&v) if v.is_finite() => Ok(v),
            _ => fail(&mut c, Fault::Invalid("fighter query")),
        }
    })?;
    linker.func_wrap(ABI, "read_state", |mut c: Call<'_>, key: i32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().view.state.iter().find(|r| r.0 == key && key != 0) {
            Some(&(_, v)) => Ok(v),
            _ => fail(&mut c, Fault::Invalid("state key")),
        }
    })?;
    linker.func_wrap(ABI, "has_perk", |mut c: Call<'_>, key: i32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        Ok(i32::from(key != 0 && c.data().view.perks.contains(&key)))
    })?;
    linker.func_wrap(ABI, "impulse", |mut c: Call<'_>, x: f32, y: f32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        if !(-65535.0..=65535.0).contains(&x)
            || !(-65535.0..=65535.0).contains(&y)
            || c.data_mut().commands.impulse.replace([x, y]).is_some()
        {
            return fail(&mut c, Fault::Invalid("impulse bounds or count"));
        }
        Ok(())
    })?;
    linker.func_wrap(ABI, "pressed", |mut c: Call<'_>, i: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        let (pressed, bit) = button(&mut c, i)?;
        Ok(i32::from(pressed & bit != 0))
    })?;
    linker.func_wrap(ABI, "consume", |mut c: Call<'_>, i: u32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        let (pressed, bit) = button(&mut c, i)?;
        if pressed & bit == 0 || c.data().commands.consume & bit != 0 {
            return fail(&mut c, Fault::Invalid("consume press"));
        }
        c.data_mut().commands.consume |= bit;
        Ok(())
    })?;
    linker.func_wrap(ABI, "input", |mut c: Call<'_>, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        let Some(Phase::BeforeControl { held, air, active, form, seed, link, touching, section, cast, .. }) =
            c.data().phase
        else {
            return fail(&mut c, Fault::Invalid("control phase"));
        };
        match field {
            0..=3 => Ok(i32::from(held & (1 << field) != 0)),
            4 => Ok(air.into()),
            5 => Ok(active),
            6 => Ok(form),
            7 => Ok(seed),
            8 => Ok(link),
            9 => Ok(touching.into()),
            10 => Ok(section),
            11 => Ok(cast),
            _ => fail(&mut c, Fault::Invalid("input field")),
        }
    })?;
    linker.func_wrap(ABI, "move_frame", |mut c: Call<'_>| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        let Some(Phase::BeforeControl { frame, .. }) = c.data().phase else {
            return fail(&mut c, Fault::Invalid("control phase"));
        };
        Ok(frame)
    })?;
    linker.func_wrap(ABI, "actor", |mut c: Call<'_>, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        if !matches!(c.data().phase, Some(Phase::Actor { .. })) {
            return fail(&mut c, Fault::Invalid("actor phase"));
        }
        match c.data().view.actor.as_ref().and_then(|v| v.get(field as usize)) {
            Some(&value) => Ok(value),
            None => fail(&mut c, Fault::Invalid("actor field")),
        }
    })?;
    linker.func_wrap(ABI, "act", |mut c: Call<'_>, index: u32| -> Result<()> {
        charge(&mut c, Access::ActorChoice)?;
        if index > 255 || c.data().commands.act.is_some() {
            return fail(&mut c, Fault::Invalid("actor choice or duplicate"));
        }
        c.data_mut().commands.act = Some(index);
        Ok(())
    })?;
    linker.func_wrap(ABI, "event", |mut c: Call<'_>, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        let Some(e) = c
            .data()
            .event
            .filter(|_| !matches!(c.data().phase, Some(Phase::BeforeControl { .. } | Phase::Actor { .. })))
        else {
            return fail(&mut c, Fault::Invalid("combat phase"));
        };
        match field {
            0 => Ok(e.owner),
            1 => Ok(e.victim),
            2 => Ok(e.creator),
            3 => Ok(e.kind),
            4 => Ok(e.action),
            5 => Ok(e.index),
            6 => Ok(e.cast),
            7 => Ok(e.projectile),
            8 => Ok(e.generation),
            9 => Ok(e.resolution),
            10 => Ok(e.owner_stock),
            11 => Ok(e.victim_stock),
            _ => fail(&mut c, Fault::Invalid("event field")),
        }
    })?;
    linker.func_wrap(ABI, "axis", |mut c: Call<'_>, index: u32| -> Result<f32> {
        charge(&mut c, Access::Scalar)?;
        let Some(Phase::BeforeControl { axes, .. }) = c.data().phase else {
            return fail(&mut c, Fault::Invalid("control phase"));
        };
        match axes.get(index as usize) {
            Some(&v) if v.is_finite() => Ok(v),
            _ => fail(&mut c, Fault::Invalid("axis")),
        }
    })?;
    linker.func_wrap(ABI, "helper", |mut c: Call<'_>, slot: u32, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        let Some(h) = c.data().slots.get(slot as usize) else {
            return fail(&mut c, Fault::Invalid("helper slot or phase"));
        };
        match field {
            0 => Ok(h.generation),
            1 => Ok(h.template),
            2 => Ok(h.age),
            3 => Ok(h.x),
            4 => Ok(h.y),
            5 => Ok(h.phase),
            6 => Ok(h.release),
            7 => Ok(h.new_owner),
            8 => Ok(h.sequence),
            9 => Ok(h.action),
            10 => Ok(h.cast),
            _ => fail(&mut c, Fault::Invalid("helper field")),
        }
    })?;
    linker.func_wrap(ABI, "mark", |mut c: Call<'_>, source: i32, slot: u32, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        if source < -1 || slot >= 8 || field >= 9 {
            return fail(&mut c, Fault::Invalid("mark query"));
        }
        let v = &c.data().view;
        let id = if source == -1 { v.owner_id } else { source };
        Ok(v.marks.iter().find(|r| r.0 == id).map_or(0, |r| r.1[slot as usize][field as usize]))
    })?;
    linker.func_wrap(
        ABI,
        "set_mark",
        |mut c: Call<'_>,
         slot: i32,
         generation: i32,
         target_id: i32,
         target_stock: i32,
         key: i32,
         stacks: i32,
         ticks: i32,
         helper_slot: i32,
         helper_generation: i32|
         -> Result<()> {
            charge(&mut c, Access::Command)?;
            let valid = if key == 0 {
                (target_id, target_stock, stacks, ticks, helper_slot, helper_generation) == (0, 0, 0, 0, -1, 0)
            } else {
                target_id >= 0
                    && target_stock >= 0
                    && (1..=65535).contains(&stacks)
                    && (1..=65535).contains(&ticks)
                    && (-1..32).contains(&helper_slot)
                    && (helper_slot != -1 || helper_generation == 0)
            };
            if !valid
                || !(0..8).contains(&slot)
                || c.data().commands.mark.is_some()
                || !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            {
                return fail(&mut c, Fault::Invalid("invalid or duplicate mark order"));
            }
            c.data_mut().commands.mark = Some(crate::MarkOrder {
                slot,
                generation,
                target_id,
                target_stock,
                key,
                stacks,
                ticks,
                helper_slot,
                helper_generation,
            });
            Ok(())
        },
    )?;
    for (name, bind) in [("direct", false), ("direct_cast", true)] {
        linker.func_wrap(
            ABI,
            name,
            move |mut c: Call<'_>, slot: u32, generation: i32, op: i32, x: f32, y: f32, on: u32| -> Result<()> {
                direct(&mut c, slot, generation, op, [x, y], on, if bind { Source::Cast } else { Source::Owner })
            },
        )?;
    }
    linker.func_wrap(
        ABI,
        "direct_from",
        |mut c: Call<'_>, slot: u32, generation: i32, op: i32, x: f32, y: f32, on: u32, source: i32, epoch: i32| {
            direct(&mut c, slot, generation, op, [x, y], on, Source::Helper(source, epoch))
        },
    )?;
    linker.func_wrap(ABI, "timeline", |mut c: Call<'_>, index: u32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        if !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            || c.data_mut().commands.timeline.replace(index).is_some()
        {
            return fail(&mut c, Fault::Invalid("timeline phase or duplicate"));
        }
        Ok(())
    })?;
    linker.func_wrap(ABI, "donor", |mut c: Call<'_>, side: u32, slot: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        if side >= 4 || !(1..=4).contains(&slot) {
            return fail(&mut c, Fault::Invalid("donor query"));
        }
        Ok(c.data().view.donors[side as usize][slot as usize - 1])
    })?;
    linker.func_wrap(
        ABI,
        "borrow_move",
        |mut c: Call<'_>, id: i32, stock: i32, slot: i32, fallback: u32| -> Result<()> {
            check_start(&mut c)?;
            if id < -1 || stock < -1 || !(1..=4).contains(&slot) || fallback >= 512 {
                return fail(&mut c, Fault::Invalid("borrow_move bounds"));
            }
            c.data_mut().commands.borrow = Some(crate::BorrowOrder { id, stock, slot, fallback });
            Ok(())
        },
    )?;
    for (name, branch) in [("start_move", false), ("branch_move", true)] {
        linker.func_wrap(ABI, name, move |mut c: Call<'_>, index: u32| -> Result<()> {
            check_start(&mut c)?;
            c.data_mut().commands.branch = branch;
            // The sim validates the index against this package's declared moves.
            c.data_mut().commands.start = Some(index);
            Ok(())
        })?;
    }
    linker.func_wrap(ABI, "link", |mut c: Call<'_>, op: u32, range: f32, x: f32, y: f32, ticks: u32| {
        link(&mut c, None, op, range, x, y, ticks)
    })?;
    linker.func_wrap(
        ABI,
        "link_to",
        |mut c: Call<'_>, id: i32, stock: i32, op: u32, range: f32, x: f32, y: f32, ticks: u32| {
            link(&mut c, Some([id, stock]), op, range, x, y, ticks)
        },
    )?;
    linker.func_wrap(ABI, "transform", |mut c: Call<'_>, form: u32, ticks: u32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        let Ok(duration) = u16::try_from(ticks) else { return fail(&mut c, Fault::Invalid("form ticks")) };
        let cmd = c.data().commands;
        if !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
            || cmd.link.is_some()
            || cmd.transform.is_some()
            || cmd.start.is_some()
            || cmd.borrow.is_some()
            || cmd.armor.is_some()
            || (form == 0) != (duration == 0)
        {
            return fail(&mut c, Fault::Invalid("form phase, duration or conflicting command"));
        }
        c.data_mut().commands.transform = Some((form, duration));
        Ok(())
    })?;
    linker.func_wrap(ABI, "armor", |mut c: Call<'_>, amount: f32, ticks: u32| -> Result<()> {
        charge(&mut c, Access::Command)?;
        let Ok(duration) = u16::try_from(ticks) else { return fail(&mut c, Fault::Invalid("armor ticks")) };
        if c.data().commands.transform.is_some()
            || c.data().commands.link.is_some()
            || duration == 0
            || !(amount > 0. && amount <= 65535.)
            || c.data_mut().commands.armor.replace((amount, duration)).is_some()
        {
            return fail(&mut c, Fault::Invalid("armor conflict, count or bounds"));
        }
        Ok(())
    })?;
    linker.func_wrap(ABI, "set_damage", |mut c: Call<'_>, value: f32| -> Result<()> {
        proposal(&mut c, false)?;
        if !(0.0..=65535.).contains(&value) || c.data_mut().commands.damage.replace(value).is_some() {
            return fail(&mut c, Fault::Invalid("damage must be unique and in 0..65535"));
        }
        Ok(())
    })?;
    linker.func_wrap(ABI, "set_pierce", |mut c: Call<'_>, value: u32| -> Result<()> {
        proposal(&mut c, false)?;
        if value > 1 || c.data_mut().commands.pierce.replace(value != 0).is_some() {
            return fail(&mut c, Fault::Invalid("pierce flag"));
        }
        Ok(())
    })?;
    linker.func_wrap(ABI, "counter", |mut c: Call<'_>, index: u32| -> Result<()> {
        proposal(&mut c, true)?;
        c.data_mut().commands.counter = true;
        c.data_mut().commands.start = Some(index);
        Ok(())
    })?;
    linker.func_wrap(ABI, "reflect", |mut c: Call<'_>| -> Result<()> {
        proposal(&mut c, true)?;
        c.data_mut().commands.reflect = true;
        Ok(())
    })?;
    Ok(())
}

fn check_start(c: &mut Call<'_>) -> Result<()> {
    charge(c, Access::Command)?;
    if !matches!(c.data().phase, Some(Phase::BeforeControl { .. })) {
        return fail(c, Fault::Invalid("control phase"));
    }
    let cmd = &c.data().commands;
    if cmd.link.is_some() || cmd.transform.is_some() || cmd.start.is_some() || cmd.borrow.is_some() {
        return fail(c, Fault::Invalid("duplicate start_move"));
    }
    Ok(())
}

fn proposal(c: &mut Call<'_>, defense: bool) -> Result<()> {
    charge(c, Access::Command)?;
    let Some(Phase::Contact { defending, .. }) = c.data().phase else {
        return fail(c, Fault::Invalid("contact phase"));
    };
    let cmd = c.data().commands;
    if (defense && (!defending || cmd.damage.is_some() || cmd.pierce.is_some())) || cmd.counter || cmd.reflect {
        return fail(c, Fault::Invalid("conflicting contact response"));
    }
    Ok(())
}

fn link(c: &mut Call<'_>, target: Option<[i32; 2]>, op: u32, range: f32, x: f32, y: f32, ticks: u32) -> Result<()> {
    use crate::Link;
    charge(c, Access::Command)?;
    let cmd = c.data().commands;
    let Ok(ticks) = u16::try_from(ticks) else { return fail(c, Fault::Invalid("link duration")) };
    if !matches!(c.data().phase, Some(Phase::BeforeControl { .. }))
        || cmd.link.is_some()
        || cmd.start.is_some()
        || cmd.borrow.is_some()
        || cmd.transform.is_some()
        || cmd.armor.is_some()
        || !(0.0..=65535.).contains(&range)
        || !(x.abs() <= 65535. && y.abs() <= 65535.)
    {
        return fail(c, Fault::Invalid("link phase, bounds or conflicting command"));
    }
    let action = match op {
        0 if ticks == 0 => Link::Drop,
        1 if ticks > 0 && range > 0. && (x != 0. || y != 0.) => Link::Reel { speed: range, delta: [x, y], ticks },
        2 if ticks > 0 && x > 0. => Link::Pull { reach: range, speed: x, ticks },
        3 if ticks > 0 => Link::Grab { reach: range, offset: [x, y], ticks },
        4 if ticks == 0 => Link::Throw { velocity: [x, y] },
        5 if ticks == 0 => Link::Swap { reach: range },
        6 if target.is_some() && ticks > 0 => Link::Ride { reach: range, offset: [x, y], ticks },
        7 if target.is_some() && ticks == 0 && range == 0. => Link::Shift { offset: [x, y] },
        _ => return fail(c, Fault::Invalid("link operation or duration")),
    };
    if target.is_some()
        && !matches!(
            action,
            Link::Pull { .. } | Link::Grab { .. } | Link::Swap { .. } | Link::Ride { .. } | Link::Shift { .. }
        )
    {
        return fail(c, Fault::Invalid("unsupported target operation"));
    }
    c.data_mut().commands.link = Some(action);
    c.data_mut().commands.link_target = target;
    Ok(())
}

enum Source {
    Owner,
    Cast,
    Helper(i32, i32),
}

fn direct(
    c: &mut Call<'_>,
    slot: u32,
    generation: i32,
    op: i32,
    [x, y]: [f32; 2],
    on: u32,
    source: Source,
) -> Result<()> {
    charge(c, Access::Command)?;
    let (origin, proxy) = match source {
        Source::Owner => (None, None),
        _ => {
            let Some(Phase::BeforeControl { active, cast, .. }) = c.data().phase else {
                return fail(c, Fault::Invalid("cast phase"));
            };
            let proxy = match source {
                Source::Helper(index, epoch) if (0..32).contains(&index) && index as u32 != slot => {
                    Some((index, epoch))
                }
                Source::Cast if active >= 0 => None,
                _ => return fail(c, Fault::Invalid("cast source")),
            };
            if op <= 0 {
                return fail(c, Fault::Invalid("cast requires a reservation"));
            }
            ((active >= 0).then_some((active, cast)), proxy)
        }
    };
    let Some(h) = c.data_mut().slots.get_mut(slot as usize) else {
        return fail(c, Fault::Invalid("helper slot or phase"));
    };
    if h.order.is_some() || !(-1..=32).contains(&op) || !(x.abs() <= 65535. && y.abs() <= 65535.) || on > 1 {
        return fail(c, Fault::Invalid("duplicate or invalid helper order"));
    }
    h.origin = origin;
    h.proxy = proxy;
    h.order = Some(crate::Order { generation, op, velocity: [x, y], active: on == 1 });
    Ok(())
}
