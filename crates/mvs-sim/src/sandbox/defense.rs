//! Offline Lab defense rules. The parked match keeps its original setup.
use std::sync::Arc;

use crate::World;
use crate::setup::{BETA_DODGES, BETA_RECHARGE, DodgeRules, KoZoomRule};
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defense {
    pub parry: bool,
    pub ko_zoom: bool,
    /// Keep the custom values while the beta's dodge meter is selected.
    pub on: bool,
    pub count: u8,
    pub recharge: u8,
    pub on_hits: bool,
    pub steady: bool,
}

impl Default for Defense {
    fn default() -> Self {
        Self {
            parry: false,
            ko_zoom: false,
            on: false,
            count: BETA_DODGES,
            recharge: BETA_RECHARGE,
            on_hits: false,
            steady: false,
        }
    }
}

impl Defense {
    /// The same choices as the lobby's DodgeOptions. Zero allows unlimited dodges.
    pub fn valid(&self) -> bool {
        matches!(self.count, 0 | 4 | 6 | 8 | BETA_DODGES | 16 | 24) && self.recharge < 5
    }
}

pub fn options(w: &World) -> Defense {
    if let Some(selected) = w.sandbox.as_ref().and_then(|s| s.defense) {
        return selected;
    }
    let dodge = w.setup.dodge;
    Defense {
        parry: w.setup.parry,
        ko_zoom: w.setup.ko_zoom.on(),
        on: dodge != DodgeRules::default(),
        count: dodge.count,
        recharge: dodge.recharge,
        on_hits: dodge.on_hits,
        steady: dodge.steady,
    }
}

pub fn configure(w: &mut World, selected: Defense) -> Result<(), String> {
    if !selected.valid() {
        return Err("Invalid value".into());
    }
    w.sandbox.as_mut().ok_or("Lab Tools are off")?.defense = Some(selected);

    // Parry's tick stops when the rule is off. Release only its own invulnerability
    // count, and discard pending reflects and punishments before another enable.
    if w.setup.parry && !selected.parry {
        for f in crate::world::pawns::match_fighters(w) {
            let active = std::mem::take(&mut w.fighter_mut(f).evade.parry);
            if active.invuln_tick.is_some() {
                crate::fighter::control::enable_invulnerability(w, f, false, false);
            }
            if active.bar_tick.is_some() && !w.fighter(f).buffs.buff_stunned {
                crate::combat::holds::struggle_ui(w, f, 0.0, false);
            }
        }
    }
    if !selected.ko_zoom {
        // The next advancing step still consumes any taps buffered during the hold.
        w.zoom.ko_zoom = None;
    }
    let setup = Arc::make_mut(&mut w.setup);
    setup.parry = selected.parry;
    setup.ko_zoom = if selected.ko_zoom { KoZoomRule::EveryKo } else { KoZoomRule::Off };
    setup.dodge = if selected.on {
        DodgeRules {
            count: selected.count,
            recharge: selected.recharge,
            on_hits: selected.on_hits,
            steady: selected.steady,
        }
    } else {
        DodgeRules::default()
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actors::ActorRef;
    use crate::combat::parry;
    use crate::sandbox::{self, Command};
    use crate::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn only_listed_dodge_options_can_be_saved_even_while_off() {
        let d = Defense::default();
        for count in [0, 4, 6, 8, 12, 16, 24] {
            for recharge in 0..5 {
                assert!(sandbox::validate(&Command::Defense(Defense { count, recharge, ..d })).is_ok());
            }
        }
        assert!(sandbox::validate(&Command::Defense(Defense { count: 5, ..d })).is_err());
        assert!(sandbox::validate(&Command::Defense(Defense { recharge: 5, ..d })).is_err());
    }

    #[test]
    fn switching_off_during_a_parry_and_zoom_releases_their_holds() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
        let lab = World::new(data.into(), 7, &setup).expect("bind");
        let mut w = sandbox::fork(&lab);
        sandbox::enable(&mut w);
        let custom =
            Defense { on: true, count: 4, recharge: 3, steady: true, on_hits: true, parry: true, ko_zoom: true };
        sandbox::apply(&mut w, &Command::Defense(custom)).unwrap();
        assert_eq!(w.setup.dodge, DodgeRules { count: 4, recharge: 3, steady: true, on_hits: true });
        assert_eq!(options(&lab), Defense::default());

        let [a, b] = [w.players[0], w.players[1]];
        let invuln = w.fighter(a).invuln.invuln_count;
        parry::evade_started(&mut w, a, true);
        let me = w.fighter_mut(a);
        me.clock.tick += parry::WINDOW.0;
        me.evade.evading = true;
        assert!(parry::dodged(&mut w, a, ActorRef::Fighter(b)));
        assert_eq!(w.fighter(a).invuln.invuln_count, invuln + 1);
        let right = w.stage.blast.right;
        let victim = w.fighter_mut(b);
        victim.body.x = right - 100.0;
        victim.body.y = 700.0;
        victim.hit.hitstun = 12.0;
        victim.hit.hitpause = 4.0;
        crate::world::ko_zoom::consider(&mut w, b, 9000.0, 0.0);
        assert!(w.holding());

        let off = Defense { on: false, parry: false, ko_zoom: false, ..custom };
        sandbox::apply(&mut w, &Command::Defense(off)).unwrap();
        assert_eq!(w.fighter(a).invuln.invuln_count, invuln);
        assert!(parry::parrying(&w).is_empty());
        assert!(!w.holding());
        assert_eq!(w.setup.dodge, DodgeRules::default());
        assert_eq!(options(&w), off);
        assert!(sandbox::saved(&w).contains(&Command::Defense(off)));
    }
}
