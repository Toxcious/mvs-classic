//! The port's own Gauntlet mode on a World of the dev store (`mvs_sim::modes::gauntlet`): a run's World starts on Sky
//! Arena as a crowd World and holds nothing while no draft is open. A bot holds the player's seat. With no store
//! the tests pass with a note.

use mvs_sim::modes::{crowd, gauntlet};
use mvs_sim::world::World;
use mvs_sim_trace::waves as run;

const CAST: [&str; 5] = ["shaggy", "batman", "superman", "wonderwoman", "taz"];

fn world(seed: i32) -> Option<World> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return None;
    };
    let player = mvs_sim::setup::MatchPlayer {
        character: Some("superman".to_owned()),
        difficulty: Some(mvs_sim::real(3)),
        ..mvs_sim::setup::MatchPlayer::default()
    };
    let mut setup = gauntlet::setup(player, CAST.map(String::from).into());
    setup.players[0].bot = true;
    let data = run::data_for(&store, &setup, gauntlet::STAGE).expect("the data");
    Some(run::world(&data, &setup, seed).expect("the World"))
}

#[test]
fn a_run_starts_as_a_crowd_world_and_holds_nothing_without_a_draft() {
    let Some(mut w) = world(7) else { return };
    assert!(crowd::on(&w) && gauntlet::on(&w));
    for _ in 0..600 {
        run::step(&mut w);
    }
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.wave, s.waves, s.phase), (1, 20, gauntlet::Phase::Fight));
    assert!(s.draft.is_none() && s.build.is_empty());
    assert!(!gauntlet::holds(&w), "no draft is open");
    assert!(!gauntlet::choose(&mut w, gauntlet::Choice::Pick(0)), "a choice with no draft open is ignored");
    let player = w.gauntlet.as_ref().and_then(|r| r.player).expect("the player");
    assert_eq!(w.fighter(player).life.slot, Some(0));
}
