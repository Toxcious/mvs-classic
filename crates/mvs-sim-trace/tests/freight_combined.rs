//! A rollback while the stage and a guest fighter both own platforms and a custom mode is scoring.

use mvs_sim::World;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::package;
use mvs_sim::setup::{MATCH_START_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::custom_rules::{ActiveRules, Definition, Effect, Kind};

const ORBIT: &str = "mod.example.orbit";

fn orbit() -> package::Definition {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/orbit/fighter.toml");
    let (_, moves) = mvs_fighter_format::author::load(&path).unwrap();
    package::Definition::new(ORBIT, Default::default())
        .unwrap()
        .with_script(
            serde_json::from_str(r#"{"abi":1,"words":8,"reset":"stock"}"#).unwrap(),
            include_bytes!("../../../examples/lab-fighters/orbit/fighter.wasm"),
        )
        .unwrap()
        .with_moves(&moves)
        .unwrap()
}

fn rules() -> ActiveRules {
    let hold = Kind::Mode { zone: Some("switch".into()), hold: Some(45), target: 10 };
    let shower = Kind::Mutator {
        interval: Some(60),
        effects: vec![Effect { warning: 30, fall: 12, radius: 90, damage: 8, knockback: 1600 }],
    };
    ActiveRules::new(vec![
        Definition::compile("hold", "Hold", "1", &[], hold, None).unwrap(),
        Definition::compile("shower", "Shower", "1", &[], shower, None).unwrap(),
    ])
    .unwrap()
}

fn setup(n: usize) -> MatchSetup {
    let players = (0..n)
        .map(|i| {
            let key = match i {
                0 => "shaggy",
                1 => ORBIT,
                _ => "superman",
            };
            MatchPlayer { character: Some(key.into()), ..Default::default() }
        })
        .collect();
    MatchSetup {
        players,
        team_style: if n == 2 { TeamStyle::OneVsOne } else { TeamStyle::TwoVsTwo },
        allow_hazards: n != 2,
        flow: true,
        rules: Some(Rules { knockouts_to_win: 10.0, duration: 420.0, stocks: false }),
        ..Default::default()
    }
}

fn step(w: &mut World, tick: usize) {
    let mut inputs = [NO_INPUT; 8];
    if tick == 10 {
        inputs[1] = InputState { special: true, y: -1.0, axis: true, ..NO_INPUT };
    }
    if matches!(tick, 50 | 86) {
        inputs[0].attack = true;
    }
    w.step(&inputs[..w.players.len()]);
    w.events.clear();
}

#[test]
fn rollback_restores_lifts_guest_platform_score_and_falling_hazards() {
    let Some(base) = super::freight::switchyard() else { return };
    let fighters = [orbit()];
    for n in [2, 4, 8] {
        let mut w = package::lab_world((*base.data).clone(), 57, &setup(n), &fighters).unwrap();
        w.activate_rules(rules()).unwrap();
        assert!(w.objective_zone().is_some());
        let lifts = w.stage.stage_platforms.len();
        for _ in 0..MATCH_START_TICKS {
            step(&mut w, 0);
        }
        assert!(w.flow.match_started);
        let b = &mut w.fighter_mut(w.players[0]).body;
        b.x = -550.0;
        b.prev_x = b.x;
        b.facing_dir = 1.0;
        for tick in 0..75 {
            step(&mut w, tick);
        }
        assert_eq!(w.stage.stage_platforms.len(), lifts + 1, "{n} players, Orbit's platform");
        assert!(w.flow.team_knockouts[0] > 0.0, "{n} players, hold the switch");
        assert!(w.custom_rules.markers().any(|m| m.warning > 0.0));

        let mut saves = SnapshotRing::new(1, &w);
        saves.save(0, &w);
        let mut expected = Vec::new();
        let (mut folded, mut falling, mut sweep) = (false, false, false);
        for tick in 75..400 {
            step(&mut w, tick);
            assert!(w.custom_rules.faults().next().is_none());
            let stage = w.stage_logic().unwrap();
            assert_eq!(stage.fault, None);
            folded |= !stage.objects[0].active && w.stage.stage_platforms.len() == lifts + 1;
            falling |= w.custom_rules.markers().any(|m| m.height.is_some());
            sweep |= stage.signals.contains(&4);
            expected.push(hash_of(&w));
        }
        assert!(folded && falling, "{n} players, span folded {folded}, hazard fell {falling}");
        assert_eq!(sweep, w.setup.allow_hazards);
        assert_eq!(w.stage.stage_platforms.len(), lifts);
        assert!(saves.load(0, &mut w));
        for (tick, hash) in (75..).zip(expected) {
            step(&mut w, tick);
            assert_eq!(hash_of(&w), hash, "{n} players, step {tick}");
        }
    }
}
