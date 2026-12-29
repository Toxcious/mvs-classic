//! Immediate confirmation for manual Lab Tools actions. Errors and partial results take precedence.
use crate::menu::custom_text::wheel_name;
use mvs_sim::{
    World,
    sandbox::{self, Command, Environment, Setting, SpawnKind, Target, crowd, powers},
};

// P numbers stay with the bot when an earlier bot is removed. Resolve them before the edit.
pub fn target(w: &World, t: Target) -> String {
    match t {
        Target::One(i) => {
            let n = sandbox::fighters(w)
                .get(i)
                .and_then(|&f| crowd::generation(w, f))
                .map_or_else(|| i.saturating_add(1), |g| w.players.len().saturating_add(g as usize));
            format!("P{n}")
        }
        Target::Me => "you".into(),
        Target::Allies => "your allies".into(),
        Target::Enemies => "your enemies".into(),
        Target::Team(_) => super::group(t),
        Target::All | Target::Bots => super::group(t).to_lowercase(),
    }
}

pub(super) fn batch(kind: &SpawnKind, count: usize) -> String {
    let noun = match kind {
        SpawnKind::Bot(_) => "bot",
        SpawnKind::Item(_) => "item",
        SpawnKind::Projectile(_) => "projectile",
    };
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

pub(super) fn duration(ticks: u32) -> String {
    let seconds = format!("{:.2}", f64::from(ticks) / 60.);
    let value = seconds.trim_end_matches('0').trim_end_matches('.');
    format!("{value} second{}", if ticks == 60 { "" } else { "s" })
}

/// Read the target and its available powers from the world before applying the command.
/// Numeric changes, ordinary checkboxes and tile counts already show their new values.
pub fn success(w: &World, command: &Command) -> Option<String> {
    use Command::*;
    let who = |t: &Target| target(w, *t);
    Some(match command {
        Power(t, i, true) => {
            let f = *sandbox::targets(w, *t).first()?;
            let key = powers::names(w, f).get(*i)?;
            super::powers::applied(key)?.into()
        }
        Refill { target, slot, empty } => {
            let which = slot.map_or_else(|| "all abilities".into(), |i| format!("ability {}", i.saturating_add(1)));
            let action = if *empty { "Emptied" } else { "Refilled" };
            format!("{action} {which} for {}.", who(target))
        }
        Ability { target, slot, seconds: Some(s), .. } => {
            let unit = if *s == 1. { "second" } else { "seconds" };
            format!("Set ability {} to {s} {unit} for {}.", slot.saturating_add(1), who(target))
        }
        Restore(t) => format!("Restored fighter settings for {}.", who(t)),
        Turn(t) => format!("Turned {} around.", who(t)),
        ToSpawn(t) => format!("Returned {} to spawn.", who(t)),
        Behavior(_, b) => format!("Set bot behavior to \"{}\".", super::BEHAVIORS.get(*b as usize)?),
        Set(t, Setting::Hold(true)) => format!("Held {} in place.", who(t)),
        Set(t, Setting::Hold(false)) => format!("Released {}.", who(t)),
        Launch { target, velocity, .. } => {
            let action = if velocity.is_some() { "Threw" } else { "Teleported" };
            format!("{action} {}.", who(target))
        }
        Spawn(s) => format!("Spawned {}.", batch(&s.kind, s.count)),
        Stream(_, 0, _) => "Stopped auto-spawn.".into(),
        Stream(_, ticks, _) => format!("Auto-spawn starts in {}.", duration(*ticks)),
        Remove(t) => match crowd::removable(w, *t).len() {
            0 => return None,
            1 => "Removed 1 extra bot".into(),
            n => format!("Removed {n} extra bots"),
        },
        Clear { bots, items, shots } => {
            let kinds = match (*bots, *items, *shots) {
                (true, true, true) => "extra bots, items and projectiles",
                (true, true, false) => "extra bots and items",
                (true, false, true) => "extra bots and projectiles",
                (false, true, true) => "items and projectiles",
                (true, false, false) => "extra bots",
                (false, true, false) => "items",
                (false, false, true) => "projectiles",
                (false, false, false) => return None,
            };
            format!("Cleared all {kinds}.")
        }
        World(env) => {
            let before = w.sandbox.as_ref()?.environment;
            if before.freeze_shots && *env == (Environment { freeze_shots: false, ..before }) {
                "Released all frozen projectiles.".into()
            } else if *env == before && *env == Environment::default() {
                "Physics is already at its default settings.".into()
            } else if *env == Environment::default() {
                "Restored the default physics settings.".into()
            } else {
                return None;
            }
        }
        Mutator(key, enabled) if key == "all" => {
            if *enabled {
                "Applied all compatible mutators.".into()
            } else {
                "Cleared all pinned mutators.".into()
            }
        }
        Mutator(key, _) if key == sandbox::mutators::SILLY => return None,
        Mutator(key, enabled) => format!("{} {}.", if *enabled { "Pinned" } else { "Unpinned" }, wheel_name(key)),
        Spin(key) => match key.as_str() {
            "off" => "Stopped the wheel.".into(),
            "random" => "Spun the wheel.".into(),
            _ => match key.strip_prefix("next:") {
                Some(next) => format!("The next spin will land on {}.", wheel_name(next)),
                None => format!("Activated {}.", wheel_name(key)),
            },
        },
        Reset => super::RESET_DONE.into(),
        Set(..)
        | Ability { seconds: None, .. }
        | Damage(..)
        | Effect(..)
        | Perk(..)
        | Power(_, _, false)
        | Defense(_)
        | Wheel(_)
        | UnderdogDraw(..)
        | WheelDamage { .. }
        | Build(_) => {
            return None;
        }
    })
}

/// Simulation diagnostics use internal terms. Give the player a short recovery step.
pub fn notice(message: &str) -> &str {
    match message {
        "Stream owner is gone" => "Auto-spawn stopped because its fighter left.",
        "Select a live owner"
        | "Select a fighter to spawn from"
        | "No matching fighters"
        | "Fighter unavailable"
        | "Fighter is gone" => "Choose a fighter on the stage.",
        "Object unavailable" => "Choose another item or projectile.",
        "One spawned Expert at a time" => "Remove the current Expert before adding another.",
        "No room for this fighter here" => "Choose a spot with more room.",
        "Already on. Unpin it before rolling" => "Unpin this mutator before applying it.",
        "Power unavailable" | "Power unavailable for this fighter" => "This fighter cannot use that power.",
        "Ability unavailable" | "No ability slots" => "This fighter has no matching ability.",
        "Perk blocked or unavailable on this fighter" => "This fighter cannot use that perk.",
        "Invalid cooldown" => "Choose a valid cooldown.",
        "Invalid bot settings" => "Check the bot settings.",
        "Invalid value" => "Choose a value within the allowed range.",
        _ => message,
    }
}
