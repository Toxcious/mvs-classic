//! Rehearsal and checkpoint checks.

use super::*;
use mvs_sim::{
    World,
    input::{AttackBtn, Btn, Order},
    sandbox::{self, Behavior, Side, Spawn, Target, crowd},
    setup::{MatchPlayer, MatchSetup},
};

#[test]
fn track_keeps_button_order_and_rejects_bad_ticks() {
    let mut frame = NO_INPUT;
    frame.attack = true;
    frame.order = Some(Order {
        len: 2,
        btns: [Some(Btn::Jump), Some(Btn::Attack), None, None, None],
        repressed: Some(AttackBtn::Attack),
        ..Order::default()
    });
    let tick = mvs_net::codec::encode(&frame);
    assert_eq!(decode_tracks(vec![Vec::new(), vec![tick]]).unwrap()[1][0], frame);
    let mut bad = tick;
    bad[6..10].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode_tracks(vec![vec![tick, bad]]).is_err());
    assert!(decode_tracks(vec![vec![tick; TRACK_LENGTH + 1]]).is_err());
    assert!(decode_tracks(vec![Vec::new(); MAX_TRACKS + 1]).is_err());
}

// A checkpoint keeps the extra fighter's controller even after the live drill removes it.
#[test]
fn checkpoint_a_partner_drill_and_release_the_extra() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no local store, skipping Lab Tools team drill");
        return;
    };
    let mut setup = MatchSetup {
        players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; 2],
        ..Default::default()
    };
    setup.players[1].bot = true;
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let trees = Arc::new(data.bot_trees.clone());
    let mut original = World::new(Arc::new(data), 5, &setup).unwrap();
    original.bot_trees = Some(trees);
    for _ in 0..90 {
        original.events.clear();
        original.step(&[NO_INPUT; 2]);
    }
    let parked = hash_of(&original);
    let mut w = sandbox::fork(&original);
    sandbox::enable(&mut w);
    let spawn = Spawn { behavior: Behavior::Idle, side: Side::Ally, ..Default::default() };
    sandbox::apply(&mut w, &Command::Spawn(spawn)).unwrap();
    let ally = crowd::extras(&w)[0];
    let first = w.players[0];
    let team = w.fighter(first).team.team;
    let mut drill = Drill::new(&w);
    drill.possess(&mut w, ally);
    assert_eq!(sandbox::targets(&w, Target::Me), [ally]);
    assert_eq!(w.fighter(ally).team.team, team);
    let walk = InputState { x: 1., ..NO_INPUT };
    // Legacy tracks can start with neutral input. Playback should move on the
    // first tick, even on a loop, and still retain the deliberate pause after it.
    drill.bank[2] = Arc::new(vec![NO_INPUT, NO_INPUT, walk, NO_INPUT]);
    drill.opts.looping = true;
    drill.opts.mirror = true;
    drill.play(&mut w, 2, first);
    for i in 0..17 {
        let user = InputState { jump: i == 4, ..NO_INPUT };
        let mut input = [user, NO_INPUT];
        w.events.clear();
        drill.route(&mut w, &mut input);
        assert_eq!(input[0].x, if i % 2 == 0 { -1.0 } else { 0.0 });
        w.step(&input);
        assert_eq!(crowd::input(&w, ally), Some(user));
    }
    let mut delayed = drill.clone();
    let mut both = InputState { attack: true, special: true, ..walk };
    both.set_press_dir(AttackBtn::Attack, 2, true);
    both.set_press_dir(AttackBtn::Special, 3, false);
    delayed.bank[2] = Arc::new(vec![both]);
    delayed.opts.delay = 2;
    delayed.play(&mut w, 2, first);
    for expected in [0., 0., -1.] {
        let mut input = [NO_INPUT; 2];
        delayed.route(&mut w, &mut input);
        assert_eq!(input[0].x, expected);
        if expected != 0. {
            assert_eq!(input[0].press_dir(AttackBtn::Attack), Some((3, true)));
            assert_eq!(input[0].press_dir(AttackBtn::Special), Some((2, false)));
        }
    }
    let saved = Box::new(Checkpoint {
        state: Box::new(Kept { tick: 17, world: sandbox::fork(&w), bots: vec![None, None] }),
        cam: MatchCamera::new(&w, 16. / 9.),
        inputs: vec![NO_INPUT; 2],
        drill: drill.clone(),
    });
    let mut resumed = saved.fork();
    assert_eq!(hash_of(&w), hash_of(&resumed.state.world));
    crowd::remove(&mut w, ally).unwrap();
    drill.check(&mut w);
    assert_eq!(sandbox::targets(&w, Target::Me), [first]);
    let mut next = [walk, NO_INPUT];
    resumed.drill.route(&mut resumed.state.world, &mut next);
    assert_eq!(next[0], NO_INPUT, "the loop resumes on its second frame");
    resumed.state.world.step(&next);
    assert_eq!(crowd::input(&resumed.state.world, ally), Some(walk));
    // Playback and counterattacks are separate. A single random DI choice holds through
    // the hit pause. Dodging on free frame two delays the chosen attack until afterwards.
    let target = w.players[1];
    let opts = Training { random_di: true, dodge: 2, attack: 3, ..Training::default() };
    drill.react(&w, Target::One(1), opts).unwrap();
    w.fighter_mut(target).hit.hitstun = 2.;
    let mut read = |w: &mut World| {
        let mut input = [NO_INPUT; 2];
        drill.route(w, &mut input);
        input[1]
    };
    let di = read(&mut w);
    assert!(di.x != 0. || di.y != 0.);
    assert_eq!(di, read(&mut w));
    w.fighter_mut(target).hit.hitstun = 0.;
    assert_eq!(read(&mut w), NO_INPUT);
    assert!(read(&mut w).dodge);
    assert_eq!(read(&mut w).atk_dir, Some(mvs_sim::input::Dir::Up));
    assert_eq!(read(&mut w), NO_INPUT);
    assert_eq!(hash_of(&original), parked);
    assert!(original.sandbox.is_none());
    roster_change(&original, saved, &w);
}

#[test]
fn body_swap_keeps_recording_on_the_pilot_and_reactions_on_the_bot() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("skip: no local store for Lab Tools Body Swap");
        return;
    };
    let players = [false, true].map(|bot| MatchPlayer { character: Some("shaggy".into()), bot, ..Default::default() });
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let mut w = World::new(Arc::new(data), 5, &MatchSetup { players: players.into(), ..Default::default() }).unwrap();
    sandbox::enable(&mut w);
    let mut drill = Drill::new(&w);
    let (bot, pilot) = (w.players[0], w.players[1]);
    sandbox::apply(&mut w, &Command::Spin("Chaos_BodySwap".into())).unwrap();
    assert_eq!(sandbox::targets(&w, Target::Me), [pilot]);
    assert_eq!(sandbox::targets(&w, Target::Bots), [bot]);
    let opts = Training { random_di: true, ..Default::default() };
    assert!(drill.react(&w, Target::Me, opts.clone()).is_err());
    drill.react(&w, Target::Bots, opts).unwrap();
    drill.prepare_recording(&mut w, 0).unwrap();
    assert_eq!(drill.pilot.fighter, pilot);
    assert_eq!(sandbox::targets(&w, Target::Bots), [bot]);
    w.fighter_mut(bot).hit.hitstun = 2.;
    let jump = InputState { jump: true, ..NO_INPUT };
    let mut input = [jump, NO_INPUT];
    drill.route(&mut w, &mut input);
    assert_eq!(input[0], jump);
    assert!(input[1].x != 0. || input[1].y != 0.);
}

#[test]
fn drills_keep_guest_inputs_and_body_swap_releases_their_new_fighter() {
    use mvs_sim::world::wheel::WheelState;

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no local store, skipping Lab Tools guest controls");
        return;
    };
    let setup = MatchSetup {
        players: [false, false, true, false]
            .map(|bot| MatchPlayer { character: Some("shaggy".into()), bot, ..Default::default() })
            .into(),
        ..Default::default()
    };
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let mut w = World::new(Arc::new(data), 5, &setup).unwrap();
    for _ in 0..90 {
        w.events.clear();
        w.step(&[NO_INPUT; 4]);
    }
    sandbox::enable(&mut w);
    let [host, p2, bot, p4] = std::array::from_fn(|i| w.players[i]);
    let command = Command::Behavior(Target::All, Behavior::Idle);
    sandbox::apply(&mut w, &command).unwrap();
    let mut bots = vec![None; 4];
    drivers::sync_bots(&mut w, &mut bots, &command);
    assert_eq!(bots.iter().map(Option::is_some).collect::<Vec<_>>(), [false, false, true, false]);

    let mut drill = Drill::new(&w);
    let playback = InputState { dodge: true, ..NO_INPUT };
    drill.bank[0] = Arc::new(vec![playback]);
    let opts = Training { random_di: true, looping: true, ..Default::default() };
    assert_eq!(drill.react(&w, Target::One(1), opts.clone()).unwrap_err(), words::GUEST);
    drill.react(&w, Target::All, opts).unwrap();
    for guest in [p2, p4] {
        w.fighter_mut(guest).hit.hitstun = 2.;
        drill.possess(&mut w, guest);
        drill.play(&mut w, 0, guest);
        assert_eq!(drill.pilot.fighter, host);
        assert!(drill.active().is_none());
    }
    drill.play(&mut w, 0, bot);
    let mut raw = [
        InputState { jump: true, ..NO_INPUT },
        InputState { x: -1., attack: true, ..NO_INPUT },
        NO_INPUT,
        InputState { x: 1., special: true, ..NO_INPUT },
    ];
    w.events.clear();
    crate::replay::play::think(&mut w, &mut bots, &mut raw, false);
    let mut input = raw;
    drill.route(&mut w, &mut input);
    assert_eq!(input, [raw[0], raw[1], playback, raw[3]]);
    w.step(&input);
    drill.check(&mut w);

    // P2 now drives the bot. Neither the old playback nor its Idle override can write P2's input.
    let swap = || Some(WheelState { swap: vec![0, 2, 1, 3], ..Default::default() });
    w.wheel = swap();
    let mut input = raw;
    drill.route(&mut w, &mut input);
    assert_eq!(input[1], raw[1]);
    assert!(drill.active().is_none());
    assert!(drill.opts.reactions.is_none());
    drill.possess(&mut w, bot);
    assert_eq!(drill.pilot.fighter, host);
    w.wheel = None;
    drill.possess(&mut w, bot);
    assert_eq!(drill.pilot.fighter, bot);
    w.wheel = swap();
    drill.route(&mut w, &mut input);
    assert_eq!(drill.pilot.fighter, host);
    assert_eq!(input[1], raw[1]);

    // Even the original host body can be driven by a guest.
    w.wheel = Some(WheelState { swap: vec![1, 0, 2, 3], ..Default::default() });
    drill.route(&mut w, &mut input);
    assert_eq!(input[1], raw[1]);
    assert!(w.sandbox.as_ref().unwrap().controlled.is_none());
}

fn roster_change(lab: &World, saved: Box<Checkpoint>, next: &World) {
    let history = |initial: Box<Checkpoint>| History {
        parked: Parked {
            lab: Box::new(Kept { tick: 0, world: sandbox::fork(lab), bots: vec![None; lab.players.len()] }),
            cam: initial.cam.clone(),
            inputs: initial.inputs.clone(),
            elapsed: 0.,
            hash: hash_of(lab),
        },
        tick: initial.state.tick,
        drill: initial.drill.clone(),
        initial,
        saves: Default::default(),
        selected: 0,
        anchors: Default::default(),
        recording: None,
        restore_pending: false,
        reload_on_ko: false,
    };
    let mut old = history(saved);
    old.saves[0] = Some(old.initial.fork());
    old.saves[1] = Some(old.initial.fork());
    old.select_checkpoint(1).unwrap();
    old.drill.opts.on_ko = true;
    old.select_checkpoint(0).unwrap();
    assert_eq!(old.training().checkpoint, 0);
    assert!(old.training().on_ko);
    old.select_checkpoint(2).unwrap();
    assert!(!old.training().on_ko);
    assert_eq!(old.training().checkpoint, 2);
    assert!(old.select_checkpoint(4).is_err());
    let jump = InputState { jump: true, ..NO_INPUT };
    let mut recording = Recording { slot: 5, start: None, frames: Vec::new() };
    recording.capture(NO_INPUT, || panic!("idle ticks must not copy the world"));
    assert!(recording.start.is_none() && recording.frames.is_empty());
    recording.capture(jump, || old.initial.fork());
    recording.capture(NO_INPUT, || panic!("only the first active tick needs an anchor"));
    assert_eq!(recording.start.as_ref().unwrap().state.tick, 17);
    old.recording = Some(recording);
    let completed = old.drill.bank[2].clone();
    assert_eq!(old.training().playing, Some(2));
    let before = old.tracks();
    let mut fresh = history(Box::new(Checkpoint {
        state: Box::new(Kept { tick: 0, world: sandbox::fork(next), bots: vec![None; next.players.len()] }),
        cam: MatchCamera::new(next, 16. / 9.),
        inputs: vec![NO_INPUT; next.players.len()],
        drill: Drill::new(next),
    }));
    fresh.restore_tracks(old.take_tracks());
    let ui = fresh.training();
    assert_eq!(ui.tracks, [0, 0, 4, 0, 0, 2, 0, 0]);
    assert_eq!(fresh.tracks(), before);
    assert!(Arc::ptr_eq(&completed, &fresh.drill.bank[2]));
    assert_eq!(fresh.drill.bank[5].as_slice(), [jump, NO_INPUT]);
    assert!(ui.recording.is_none() && ui.playing.is_none());
    assert_eq!(ui.checkpoints, [false; 4]);
    assert!(fresh.anchors.iter().all(Option::is_none));
    assert_eq!(fresh.ticks(), 0);

    // Arming the same slot without entering an input never erases a finished take.
    fresh.recording = Some(Recording { slot: 5, start: None, frames: Vec::new() });
    assert_eq!(fresh.take_tracks().0[5].as_slice(), [jump, NO_INPUT]);
}
