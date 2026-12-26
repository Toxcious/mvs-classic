//! Perk actions for a forward teleport and a temporary reprieve from a ring-out.
//! A pull carries a scoped class, so its completion still finds the grantor's
//! settings when the saved fighter belongs to a different package.
#[cfg(all(test, feature = "package-parity"))]
mod audio_tests;
mod step;
#[cfg(test)]
mod tests;
use super::status;
use crate::{
    Real, World,
    actors::ActorRef,
    chars::CharState,
    combat::{
        BuffClass, BuffExt, BuffRef,
        buffs::{Def, FighterBuff, buff, spawn_buff},
        holds::{pull_launch, pull_start, pull_time},
    },
    events::{Event, UiStateOp, UiStateParams},
    fighter::{
        FighterId, actor_y,
        common::{buff_def, sound_at_for},
    },
    math::ue::size2d,
    names::Name,
    registry::{
        BuffEntry, Registry, RegistryError,
        entries::{BuffHooks, NotifyHandler},
        props::{name_of, num},
    },
    world::pawns::match_fighters_iter,
};
use mvs_data::{CharData, Props, Value, fighter::Map, tables::PerkEntry};
use serde::{Deserialize, Serialize};

pub(super) const SAVE: &str = "@rescue";
pub(super) const STEP: &str = "@step_behind";
const SAVED: &str = "@saved";

pub(super) fn local(key: &str) -> bool {
    matches!(key, SAVE | STEP | SAVED)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rescue {
    step: Option<step::Step>,
    window: Option<Window>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    duration: Real,
    pull_time: Real,
    #[serde(default)]
    team: bool,
    #[serde(default)]
    hidden: bool,
    appear_fx: Option<String>,
    vanish_fx: Option<String>,
    appear_sound: Option<String>,
    vanish_sound: Option<String>,
    icon: Option<String>,
    pop_text: Option<String>,
}

fn properties<T: Serialize>(v: &T) -> Result<Props, String> {
    serde_json::from_slice(&serde_json::to_vec(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

impl Rescue {
    pub(super) fn install(self, d: &mut CharData, rows: &mut Map<Props>, perks: &Map<PerkEntry>) -> Result<(), String> {
        let selected = |key: &str| perks.values().any(|row| row.buffs.iter().any(|s| s == key));
        if self.step.is_none() && self.window.is_none() {
            return Err("status.rescue requires a step or window".into());
        }
        if let Some(step) = self.step {
            if !selected(STEP) {
                return Err("status.rescue.step requires an @step_behind perk".into());
            }
            step.install(d)?;
            status::scope(d, STEP);
        }
        if let Some(window) = self.window {
            if !selected(SAVE) {
                return Err("status.rescue.window requires an @rescue perk".into());
            }
            if !(0.05..=600.).contains(&window.duration) || !(0.01..=10.).contains(&window.pull_time) {
                return Err("status.rescue.window needs duration 0.05..600 and pull_time 0.01..10 seconds".into());
            }
            if [
                &window.appear_sound,
                &window.vanish_sound,
                &window.appear_fx,
                &window.vanish_fx,
                &window.icon,
                &window.pop_text,
            ]
            .into_iter()
            .flatten()
            .any(|s| !super::equipment::cue_name(s))
                || (window.pop_text.is_some() && window.icon.is_none())
            {
                return Err("status.rescue.window needs valid cue names and an icon for pop_text".into());
            }
            let mut p = status::base();
            p.extend(properties(&window)?);
            p.insert("BuffDuration".into(), Value::Num(f64::from(window.duration)));
            status::grant_banks(&mut p);
            status::scope(d, SAVE);
            rows.insert(status::scope(d, SAVED), p);
        }
        Ok(())
    }
}

pub(super) fn marker(d: &CharData, key: &str) -> Option<String> {
    Some(d.fighter.pawn.get(key)?.as_str()?.to_owned())
}

pub(super) fn validate_links(d: &CharData) -> Result<(), String> {
    step::validate_links(d)
}

fn class(w: &World, f: FighterId, key: &str) -> Option<Name> {
    w.names.get(w.char_data(f).fighter.pawn.get(key)?.as_str()?)
}

// The passive can be reapplied by a perk manager. Only respawn grants
// another use, even if the previous save was spent on a teammate.
fn enable(w: &mut World, f: FighterId, b: BuffRef, _: Option<FighterId>, _: Option<Real>) {
    if let Some(cls) = class(w, f, SAVE)
        && buff(w, b).is_some_and(|x| x.cls == cls)
        && let CharState::Package(v) = &mut w.fighter_mut(f).cs
    {
        v.rescue.get_or_insert(false);
    }
}

pub(super) fn reset(w: &mut World, f: FighterId) {
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs
        && v.rescue.is_some()
    {
        v.rescue = Some(false);
    }
}

fn destination(w: &World) -> (Real, Real) {
    let b = w.stage.blast;
    let x = (b.left + b.right) / 2.;
    let points = &w.stage.respawns;
    let y = if points.is_empty() {
        (b.bottom + b.top) / 2.
    } else {
        points.iter().map(|p| p.y).sum::<Real>() / crate::real(i32::try_from(points.len()).unwrap_or(1))
    };
    (x, y)
}

fn usable(w: &World, f: FighterId) -> Option<(FighterId, Name, Real)> {
    let fighter = w.fighter(f);
    if w.mode.is_some()
        || fighter.life.is_minion
        || fighter.buffs.buffs.iter().any(|b| b.class == BuffClass::PackageSaved && b.frames > 0.)
    {
        return None;
    }
    match_fighters_iter(w).find_map(|owner| {
        let owner_f = w.fighter(owner);
        let CharState::Package(s) = &owner_f.cs else { return None };
        if owner_f.team.team != fighter.team.team || s.rescue != Some(false) {
            return None;
        }
        let cls = class(w, owner, SAVED)?;
        let p = buff_def(w, ActorRef::Fighter(owner), cls)?;
        if owner != f && p["team"].as_bool() != Some(true) {
            return None;
        }
        Some((owner, cls, num(p, "pull_time")?))
    })
}

pub(crate) fn save(w: &mut World, f: FighterId) -> bool {
    // An exit during the rescue is covered by the same save.
    if pulling(w, f) {
        return true;
    }
    let Some((owner, cls, cap)) = usable(w, f) else { return false };
    let CharState::Package(s) = &mut w.fighter_mut(owner).cs else { return false };
    s.rescue = Some(true);
    w.fighter_mut(f).life.blast_listed = false;
    cue(w, f, owner, cls, false);
    // A different move already in progress keeps its original
    // destination and end hook. Only detach for a new pull.
    if w.fighter(f).moves.pull.is_some() {
        return true;
    }
    super::capture::rescued(w, f);
    let (dx, dy) = destination(w);
    let t = pull_time(size2d([dx - w.fighter(f).body.x, dy - actor_y(w, f)]), cap, 1.);
    let by = w.fighter(owner).id;
    pull_start(w, f, dx, dy, t, cls, by);
    true
}

fn cue(w: &mut World, f: FighterId, owner: FighterId, cls: Name, appear: bool) {
    let Some(p) = buff_def(w, ActorRef::Fighter(f), cls) else { return };
    let (fx, audio) = if appear { ("appear_fx", "appear_sound") } else { ("vanish_fx", "vanish_sound") };
    let (x, y) = (w.fighter(f).body.x, actor_y(w, f));
    // Keep the recipient as emitter while selecting the perk owner's bank.
    let ev = status::sender_event(w, (owner != f).then_some(owner), Def::of(Some(p)), audio);
    if let Some(vfx) = name_of(w, p, fx) {
        w.events.push(Event::ItemFx { cls, item: -1, fighter: -1, vfx, x, y, scale: 1. });
    }
    if let Some(ev) = ev {
        sound_at_for(w, Some(f), ev, x, y);
    }
}

fn saved_class(w: &World, cls: Name) -> bool {
    let s = w.names.str(cls);
    s.starts_with("@status.") && BuffClass::registered(s) == Some(BuffClass::PackageSaved)
}

pub(super) fn pulling(w: &World, f: FighterId) -> bool {
    w.fighter(f).moves.pull.as_ref().is_some_and(|p| saved_class(w, p.end))
}

pub fn hidden(w: &World, f: FighterId) -> bool {
    super::travel::hidden(w, f)
        || w.fighter(f).moves.pull.as_ref().is_some_and(|p| {
            saved_class(w, p.end)
                && buff_def(w, ActorRef::Fighter(f), p.end).is_some_and(|row| row["hidden"].as_bool() == Some(true))
        })
}

pub(crate) fn pull_end(w: &mut World, f: FighterId, end: Name, by: i32) -> bool {
    if !saved_class(w, end) {
        return false;
    }
    pull_launch(w, f);
    let owner =
        w.by_id(by).filter(|&o| w.fighter(o).team.team == w.fighter(f).team.team && class(w, o, SAVED) == Some(end));
    let Some(owner) = owner else { return true };
    let Some(dur) = buff_def(w, ActorRef::Fighter(owner), end).and_then(|p| num(p, "BuffDuration")) else {
        return true;
    };
    cue(w, f, owner, end, true);
    spawn_buff(w, f, end, dur, None, Some(owner), false, None);
    true
}

fn expiring(w: &World, f: FighterId) -> Option<&FighterBuff> {
    w.fighter(f).buffs.buffs.iter().find(|b| b.class == BuffClass::PackageSaved && b.frames > 0. && b.frames <= 1.)
}

pub(crate) fn due(w: &World, f: FighterId) -> Option<Name> {
    expiring(w, f).map(|b| b.cls)
}

pub(crate) fn expire(w: &mut World, f: FighterId) -> bool {
    let Some(b) = expiring(w, f) else { return false };
    let owner = match b.ext {
        BuffExt::ScoobySnack { by: Some(owner) } => owner,
        _ => f,
    };
    let cls = b.cls;
    cue(w, f, owner, cls, false);
    true
}

fn begin(w: &mut World, f: FighterId, b: BuffRef, owner: Option<FighterId>, dur: Option<Real>) {
    status::remember(w, b, owner);
    let Some(cls) = buff(w, b).map(|v| v.cls) else { return };
    let Some(p) = buff_def(w, ActorRef::Fighter(f), cls) else { return };
    let Some(icon_material) = name_of(w, p, "icon") else { return };
    let pop_text = name_of(w, p, "pop_text").unwrap_or(Name::NONE);
    let timer = dur.or_else(|| num(p, "BuffDuration")).expect("checked duration");
    w.fighter_mut(f).controls.ui_state_ops.push(UiStateOp::Add(UiStateParams {
        id: cls,
        state_type: 1,
        display_type: 2,
        current_value: -1.,
        max_value: -1.,
        timer,
        icon_material,
        active: true,
        pop_text,
        auto_remove_time: -1.,
        subicon: None,
    }));
}

// check_blast runs after the buff tick. When temporary KO immunity
// blocked the previous check, keep the last frame for the next one.
// A defeat or reset can still remove the grant through the usual sweep.
fn tick(w: &mut World, _: FighterId, b: BuffRef) -> bool {
    if let Some(x) = crate::combat::buffs::buff_mut(w, b)
        && x.frames > 0.
        && x.frames <= 1.
    {
        x.frames += 1.;
    }
    false
}

fn end(w: &mut World, f: FighterId, b: BuffRef) {
    let Some(cls) = buff(w, b).map(|v| v.cls) else { return };
    if buff_def(w, ActorRef::Fighter(f), cls).and_then(|p| name_of(w, p, "icon")).is_some() {
        w.fighter_mut(f).controls.ui_state_ops.push(UiStateOp::Remove(cls));
    }
}

pub(super) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.buffs.enter(
        SAVE,
        BuffEntry::new(BuffClass::PackageRescue, BuffHooks { begin: Some(enable), ..Default::default() }),
    )?;
    r.buffs.enter(
        SAVED,
        BuffEntry::new(
            BuffClass::PackageSaved,
            BuffHooks { begin: Some(begin), tick: Some(tick), end: Some(end), ..Default::default() },
        ),
    )?;
    r.notifies.enter(STEP, NotifyHandler { begin: Some(|w, f, _, _| step::run(w, f)), ..Default::default() })?;
    Ok(())
}
