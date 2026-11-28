//! The Gauntlet's per-fighter seams into the port's own rules (`world::own_rules`): what a run's cards set on its
//! player in place of a rule on for everyone (Heavyweight and Featherweight as a share of the knockback taken, Moon
//! Jump, Dodge Frenzy; Vampire's is `apply::lifesteal`), and the bosses' ring-out floor (`director`). The rules'
//! readers ask here for one fighter; outside a run every answer is the rule's own (a share of 1, false). The port's
//! own: no line ports a Blueprint.

use crate::fighter::FighterId;
use crate::world::World;
use crate::{Real, State};

/// What the cards set on the run's player (`apply` writes them at a card's take).
#[derive(State, Debug)]
pub struct Seams {
    /// The share of the knockback the player takes (Anchor under 1, Featherweight Pact over), on top of the rules'.
    pub knockback: Real,
    /// The player jumps as under Moon Jump.
    pub moon_jump: bool,
    /// The player dodges as under Dodge Frenzy: no meter spent, air dodges never run out.
    pub dodge_frenzy: bool,
}

impl Default for Seams {
    fn default() -> Seams {
        Seams { knockback: 1.0, moon_jump: false, dodge_frenzy: false }
    }
}

/// The run's seams for `f`: the player's, None for another fighter or outside a run.
fn of(w: &World, f: FighterId) -> Option<&Seams> {
    w.gauntlet.as_deref().filter(|r| r.player == Some(f)).map(|r| &r.seams)
}

/// The share of the knockback `f` takes over the rules' own: the player's cards' (`Seams::knockback`), a boss's
/// ring-out floor (`director::taken_knockback`); 1 outside a run.
pub fn taken_knockback(w: &World, f: FighterId) -> Real {
    if w.gauntlet.is_none() {
        return 1.0;
    }
    of(w, f).map_or(1.0, |s| s.knockback) * super::director::taken_knockback(w, f)
}

/// Whether `f` jumps as under Moon Jump by a card.
pub fn moon_jump(w: &World, f: FighterId) -> bool {
    of(w, f).is_some_and(|s| s.moon_jump)
}

/// Whether `f` dodges as under Dodge Frenzy by a card.
pub fn dodge_frenzy(w: &World, f: FighterId) -> bool {
    of(w, f).is_some_and(|s| s.dodge_frenzy)
}
