//! Delayed Serve and Volley have identical damage. Only Volley earns points.
use super::{
    build, press, read, replay,
    spark::{self, RALLY, RALLY_WASM},
    special,
};
use mvs_sim::{InputState, World};

fn swing(w: &mut World, up: bool) {
    for tick in 0..32 {
        let input = InputState { attack: tick == 0, y: if up { 1. } else { 0. }, ..Default::default() };
        replay(w, |w| press(w, input));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn event_overlap() {
    let mut w = build(3, RALLY, RALLY_WASM);
    spark::in_range(&mut w);
    let c = w.players[2];
    let floor = w.fighter(w.players[0]).body.y;
    // Default alternating teams put the third player on the server's side.
    w.fighter_mut(c).team.team = w.fighter(w.players[1]).team.team;
    let body = &mut w.fighter_mut(c).body;
    body.x = 280.;
    body.prev_x = 280.;
    body.y = floor;
    body.prev_y = floor;
    let step = |w: &mut World, input| {
        w.step(&[input, InputState::default(), InputState::default()]);
        w.events.clear();
    };
    step(&mut w, special());
    let serve = w.fighter(w.players[0]).montages.montage.as_ref().unwrap().montage.uid.cast_signed();
    for tick in 1..24 {
        let input = InputState { attack: tick == 12, ..Default::default() };
        let old = [read(&w).words[1], read(&w).words[8]];
        replay(&mut w, |w| step(w, input));
        let r = read(&w);
        if r.words[1] == 1 && r.words[8] == 2 {
            assert_eq!(old, [0, 0]);
            assert_eq!(tick, 16);
            assert_eq!(r.words[3], r.words[5]);
            assert_ne!(r.words[5], serve);
            assert_eq!(r.words[6], 1);
            assert_eq!(r.words[7], serve);
            assert_eq!(&r.words[10..], &[0, 0]);
            return;
        }
    }
    panic!("expected both hits on the same step");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn event_misses_and_finishers() {
    for up in [false, true] {
        let mut w = build(2, RALLY, RALLY_WASM);
        press(&mut w, special());
        for _ in 0..35 {
            press(&mut w, InputState::default());
        }
        for i in 1..=2 {
            if up {
                spark::in_range(&mut w);
            }
            swing(&mut w, up);
            assert_eq!(read(&w).words[..3], [i, if up { i } else { 0 }, 1]);
        }
        let mut finished = false;
        for tick in 0..32 {
            let input = InputState { attack: tick == 0, y: if up { 1. } else { 0. }, ..Default::default() };
            replay(&mut w, |w| press(w, input));
            if let Some(m) = &w.fighter(w.players[0]).montages.montage {
                let name = w.names.str(m.montage.name);
                finished |= name.ends_with(if up { ".Lob" } else { ".Drive" });
            }
        }
        assert!(finished, "{:?} {:?}", read(&w).words, read(&w).notice);
        assert_eq!(read(&w).words[..3], [0, 0, 0]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn event_reflection_keeps_creator_and_cast() {
    // Give the stationary serve forward motion so the return reaches its creator.
    let moves = RALLY
        .1
        .replace("[280, 0]", "[30, 0]")
        .replace("velocity = [0, 0]", "velocity = [1000, 0]")
        .replace("delay = 15", "delay = 0")
        .replace("frames = 30", "frames = 60");
    reflected_serve(&moves);
    let curved =
        moves.replace("gravity = 0", "gravity = 0, curve = [{ age = 50, speed_percent = 75, size_percent = 125 }]");
    assert_ne!(moves, curved);
    reflected_serve(&curved);
}

fn reflected_serve(moves: &str) {
    let mut w = super::matchup(2, (RALLY.0, moves), RALLY_WASM, true);
    spark::in_range(&mut w);
    let b = w.players[1];
    w.fighter_mut(b).body.x = 260.;
    w.fighter_mut(b).body.prev_x = 260.;
    let guard = InputState { y: -1., ..Default::default() };
    super::step_pair(&mut w, special(), guard);
    let cast = w.fighter(w.players[0]).montages.montage.as_ref().unwrap().montage.uid.cast_signed();
    let mut seq = None;
    for _ in 0..55 {
        super::step_pair(&mut w, InputState::default(), guard);
        if let Some((_, shot)) = w.actors.projectiles.iter().next() {
            seq.get_or_insert(shot.seq);
        }
        if read(&w).words[11] == 1 {
            break;
        }
    }
    assert_eq!(read(&w).words[7..], [cast, 0, seq.unwrap(), 0, 1]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn event_stance_and_stock() {
    let mut w = build(2, RALLY, RALLY_WASM);
    let toggle = |w: &mut World| {
        replay(w, |w| press(w, special()));
        for _ in 0..32 {
            press(w, InputState::default());
        }
    };
    toggle(&mut w);
    spark::in_range(&mut w);
    swing(&mut w, false);
    assert_eq!(read(&w).words[..3], [1, 1, 1]);
    toggle(&mut w);
    assert_eq!(read(&w).words[..3], [0, 1, 0]);
    toggle(&mut w);
    assert_eq!(read(&w).words[..3], [0, 1, 1]);
    let a = w.players[0];
    replay(&mut w, |w| {
        w.fighter_mut(a).body.x = 100000.;
        super::blast::check_blast(w, a);
    });
    replay(&mut w, |w| super::flow::respawn(w, a));
    assert_eq!(read(&w).words, &[0; 12]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn event_one_point_for_two_targets() {
    let mut w = build(3, RALLY, RALLY_WASM);
    let step = |w: &mut World, input| {
        w.step(&[input, InputState::default(), InputState::default()]);
        w.events.clear();
    };
    step(&mut w, special());
    for _ in 0..35 {
        step(&mut w, InputState::default());
    }
    spark::in_range(&mut w);
    let [b, c] = [w.players[1], w.players[2]];
    w.fighter_mut(c).team.team = w.fighter(b).team.team;
    let floor = w.fighter(b).body.y;
    let body = &mut w.fighter_mut(c).body;
    body.x = 130.;
    body.prev_x = 130.;
    body.y = floor;
    body.prev_y = floor;
    w.fighter_mut(c).stats.damage = 0.;
    for tick in 0..12 {
        replay(&mut w, |w| step(w, InputState { attack: tick == 0, ..Default::default() }));
    }
    assert!(w.fighter(b).stats.damage > 0. && w.fighter(c).stats.damage > 0.);
    assert_eq!(read(&w).words[1], 1);
}
