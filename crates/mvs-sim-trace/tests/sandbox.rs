//! Sandbox commands have no input or trace representation. Exercise them in the same bound Lab
//! as an ordinary match, including forks, live actor limits and cleanup across fighter lifetimes.

use mvs_protocol::roster::CHARACTERS;
use mvs_sim::combat::buffs::buff_stacks;
use mvs_sim::input::NO_INPUT;
use mvs_sim::sandbox::{
    self, Behavior, Boundary, Command, Effect, Environment, Formation, Perk, Setting, Settings, Side, Spawn, SpawnKind,
    Target, crowd, mutators, powers, stream,
};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::state::hash_of;
use mvs_sim::{InputState, World};
use mvs_sim_trace::{TRACE_STAGE, harness};

const CLEAR: Command = Command::Clear { bots: true, items: true, shots: true };
const EXTRA: Target = Target::One(2);

fn lab() -> Option<World> {
    let player = |key: &str, team| MatchPlayer {
        character: Some(key.into()),
        team: Some(team),
        bot: team == 1,
        ..MatchPlayer::default()
    };
    let players = vec![player("shaggy", 0), player("batman", 1)];
    let mut w = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 17)?.w;
    step(&mut w, 15);
    Some(w)
}

fn step(w: &mut World, n: usize) {
    for _ in 0..n {
        w.step(&[NO_INPUT; 2]);
        w.events.clear();
    }
}

fn run(w: &mut World, cmd: Command) {
    sandbox::apply(w, &cmd).unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
}

fn bots(n: usize) -> Spawn {
    Spawn { count: n, behavior: Behavior::Idle, formation: Formation::Stack, ..Spawn::default() }
}

fn volley(n: usize) -> Spawn {
    Spawn { kind: SpawnKind::Projectile("Sandwich".into()), position: Some([0.0, 900.0]), ..bots(n) }
}

fn live(w: &World) -> (usize, usize) {
    let shots = w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count();
    let items = w.actors.items.iter().filter(|(_, i)| !i.dead).count();
    (shots, items)
}

#[test]
fn the_parked_lab_and_the_resumed_volley_keep_their_own_inputs() {
    let Some(mut parked) = lab() else { return };
    let mut normal = parked.clone();
    assert!(sandbox::apply(&mut parked, &Command::Spawn(bots(1))).is_err());
    let mut w = sandbox::fork(&parked);
    sandbox::enable(&mut w);
    let initial = sandbox::settings(&w, w.players[0]);
    run(&mut w, Command::Spawn(bots(1)));
    run(&mut w, Command::Set(EXTRA, Setting::Cooldown(0.0)));
    run(&mut w, Command::World(Environment { freeze_shots: true, ..Environment::default() }));
    run(&mut w, Command::Spawn(volley(1)));
    step(&mut w, 2);
    assert_eq!(live(&w).0, 1);
    let extra = crowd::extras(&w)[0];
    assert_eq!(sandbox::settings(&w, extra).cooldown, 0.0);
    assert_eq!(sandbox::settings(&w, w.players[0]), initial);
    let mut resumed = sandbox::fork(&w);
    for branch in [&mut w, &mut resumed] {
        run(branch, Command::World(Environment::default()));
        step(branch, 15);
    }
    assert_eq!(hash_of(&w), hash_of(&resumed));
    run(&mut w, CLEAR);
    assert_eq!(sandbox::fighters(&w), parked.players);
    assert_eq!(crowd::extras(&resumed), vec![extra]);
    assert!(parked.sandbox.is_none());
    let input = [InputState { attack: true, ..NO_INPUT }, NO_INPUT];
    parked.step(&input);
    normal.step(&input);
    assert_eq!(hash_of(&parked), hash_of(&normal));
}

#[test]
fn explicit_defaults_survive_group_edits_and_a_saved_setup() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Set(Target::All, Setting::Frozen(true)));
    run(&mut w, Command::Set(Target::Me, Setting::Frozen(false)));
    run(&mut w, Command::Set(Target::All, Setting::Frozen(true)));
    run(&mut w, Command::Set(Target::Bots, Setting::Speed(5.0)));
    run(&mut w, Command::Set(Target::Me, Setting::EmptyDodge(true)));
    run(&mut w, Command::Set(Target::All, Setting::InfiniteDodge(true)));
    let edits = sandbox::saved(&w);
    run(&mut w, Command::Restore(Target::All));
    for cmd in edits {
        run(&mut w, cmd);
    }
    run(&mut w, Command::Spawn(bots(1)));
    let f = crowd::extras(&w)[0];
    let me = sandbox::settings(&w, w.players[0]);
    assert!(me.empty_dodge && !me.infinite_dodge && !me.frozen);
    let extra = sandbox::settings(&w, f);
    assert!(extra.infinite_dodge && !extra.empty_dodge && extra.frozen);
    assert_eq!(extra.speed, 5.0);
    run(&mut w, Command::Restore(Target::Me));
    assert!(sandbox::settings(&w, w.players[0]).frozen);
}

#[test]
fn invalid_commands_leave_the_current_fighter_usable() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    let before = hash_of(&w);
    let original = w.sandbox.as_ref().unwrap().clone();
    for cmd in [
        Command::Set(Target::Me, Setting::Size(f32::NAN)),
        Command::Set(Target::One(usize::MAX), Setting::Damage(2.0)),
        Command::Damage(Target::All, f32::INFINITY),
        Command::Spawn(Spawn { count: usize::MAX, ..bots(1) }),
        Command::Spawn(Spawn { position: Some([0.0, f32::NEG_INFINITY]), ..bots(1) }),
        Command::World(Environment { gravity: f32::NAN, ..Environment::default() }),
        Command::Launch { target: Target::All, position: None, velocity: Some([f32::NAN, 0.0]) },
        Command::Refill { target: Target::Me, slot: Some(usize::MAX), empty: true },
        Command::Stream(bots(1), 3601, 0),
        Command::Stream(bots(1), 1, 10_000),
    ] {
        assert!(sandbox::apply(&mut w, &cmd).is_err(), "accepted {cmd:?}");
        assert_eq!(before, hash_of(&w), "{cmd:?}");
        let s = w.sandbox.as_ref().unwrap();
        assert_eq!(s.environment, original.environment);
        assert_eq!(s.fighters, original.fighters);
        assert!(stream::saved_stream(&w).is_none());
    }
    run(&mut w, Command::Damage(Target::Me, 999.0));
    assert_eq!(w.fighter(w.players[0]).stats.damage, 999.0);
    step(&mut w, 1);
}

#[test]
fn guest_seats_keep_their_controls_through_group_edits_presets_and_body_swap() {
    let players = [(0, false), (1, false), (1, true), (0, false)]
        .into_iter()
        .map(|(team, bot)| MatchPlayer {
            character: Some("shaggy".into()),
            team: Some(team),
            bot,
            ..Default::default()
        })
        .collect();
    let Some(h) = harness::fresh(&MatchSetup { players, ..Default::default() }, 17) else { return };
    let mut w = h.w;
    sandbox::enable(&mut w);
    let [host, guest, bot, other] = [w.players[0], w.players[1], w.players[2], w.players[3]];
    run(&mut w, Command::Spawn(bots(1)));
    let extra = crowd::extras(&w)[0];
    assert_eq!(sandbox::targets(&w, Target::Bots), [bot, extra]);
    run(&mut w, Command::Behavior(Target::All, Behavior::Idle));
    assert_eq!(crowd::player_behavior(&w, host), Some(Behavior::Idle));
    assert_eq!(crowd::player_behavior(&w, bot), Some(Behavior::Idle));
    assert_eq!(crowd::describe(&w, extra).unwrap().behavior, Behavior::Idle);
    // A setup saved with a bot in seat two can still restore other edits to its new guest.
    run(&mut w, Command::Behavior(Target::One(1), Behavior::Fight));
    run(&mut w, Command::Damage(Target::All, 45.0));
    run(&mut w, Command::Set(Target::One(1), Setting::Speed(2.0)));
    assert_eq!(sandbox::settings(&w, guest).speed, 2.0);
    for f in [guest, other] {
        assert!(sandbox::guest(&w, f));
        assert!(crowd::behavior(&mut w, f, Behavior::Copy).is_err());
        assert_eq!(crowd::player_behavior(&w, f), None);
        assert_eq!(w.fighter(f).stats.damage, 45.0);
    }
    let saved = sandbox::saved(&w);
    assert!(!saved.iter().any(|cmd| matches!(cmd, Command::Behavior(Target::One(1 | 3), _))));
    run(&mut w, Command::Spin("Chaos_BodySwap".into()));
    assert_eq!(sandbox::targets(&w, Target::Me), [guest]);
    let copy = Target::One(w.players.len());
    run(&mut w, Command::Behavior(copy, Behavior::Copy));
    assert_eq!(crowd::describe(&w, extra).unwrap().behavior, Behavior::Copy);
    let mut inputs = [NO_INPUT; 4];
    inputs[0].x = 1.0;
    inputs[1].x = -1.0;
    w.step(&inputs);
    assert_eq!(crowd::input(&w, extra).unwrap().x, 1.0);
    assert!(w.players.iter().all(|&f| sandbox::guest_controlled(&w, f)));
    assert!(!sandbox::guest_controlled(&w, extra));
    run(&mut w, Command::Behavior(Target::All, Behavior::Jump));
    assert_eq!(crowd::describe(&w, extra).unwrap().behavior, Behavior::Jump);
    run(&mut w, Command::Spin("off".into()));
    assert_eq!(sandbox::targets(&w, Target::Me), [host]);
    assert!(!sandbox::guest_controlled(&w, bot));
    assert_eq!(crowd::player_behavior(&w, bot), Some(Behavior::Idle));
    assert_eq!(crowd::player_behavior(&w, host), Some(Behavior::Idle));
}

#[test]
fn removing_groups_and_clearing_streams_keeps_every_lab_slot() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    let slots = w.players.clone();
    for (i, &f) in slots.iter().enumerate() {
        assert!(crowd::remove(&mut w, f).is_err());
        assert!(sandbox::apply(&mut w, &Command::Remove(Target::One(i))).is_err());
    }
    // A copy of the Lab bot has its character and team but no Lab slot.
    for target in [Target::Bots, Target::Enemies, Target::All] {
        run(&mut w, Command::Spawn(Spawn { owner: Target::One(1), ..bots(1) }));
        step(&mut w, 1);
        let extras = crowd::extras(&w);
        assert_eq!(extras.len(), 1);
        assert_eq!(crowd::removable(&w, target), extras);
        run(&mut w, Command::Remove(target));
        assert!(w.sandbox.as_ref().unwrap().message.is_empty());
        assert_eq!(sandbox::fighters(&w), slots);
    }
    run(&mut w, Command::Stream(bots(1), 1, 0));
    run(&mut w, CLEAR);
    step(&mut w, 1);
    assert_eq!(sandbox::fighters(&w), slots);
    assert!(w.pawns.as_ref().is_some_and(|pawns| pawns.starts_with(&slots)));
    assert!(slots.iter().all(|&f| w.fighter(f).life.dead == 0.0));
}

#[test]
fn clearing_at_capacity_retires_owners_even_when_their_shots_are_frozen() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Set(Target::All, Setting::Speed(2.0)));
    let wave = |count| Spawn { side: Side::FreeForAll, ..bots(count) };
    run(&mut w, Command::Spawn(wave(1)));
    let first = crowd::extras(&w)[0];
    let birth = crowd::generation(&w, first).unwrap();
    assert_eq!(sandbox::settings(&w, first).speed, 2.0);
    run(&mut w, Command::Set(EXTRA, Setting::Invulnerable(true)));
    assert!(sandbox::apply(&mut w, &Command::Spawn(wave(sandbox::BATCH_LIMIT + 1))).is_err());
    run(&mut w, Command::Spawn(wave(sandbox::BATCH_LIMIT)));
    let last = sandbox::MAX_TARGETS - 1;
    let remaining = last - w.players.len() - sandbox::BATCH_LIMIT;
    assert_eq!(crowd::preview(&w, &wave(sandbox::BATCH_LIMIT)).len(), remaining);
    run(&mut w, Command::Spawn(wave(sandbox::BATCH_LIMIT)));
    let ids = sandbox::fighters(&w);
    assert_eq!(ids.len(), sandbox::MAX_TARGETS);
    for (i, &f) in ids.iter().enumerate().skip(w.players.len()) {
        let t = Target::Team(w.fighter(f).team.team);
        assert_eq!(sandbox::targets(&w, t), [f]);
        sandbox::validate(&Command::Spawn(crowd::describe(&w, f).unwrap())).unwrap();
        assert_eq!(sandbox::targets(&w, Target::One(i)), [f]);
    }
    run(&mut w, Command::Set(Target::One(last), Setting::Speed(0.5)));
    assert_eq!(sandbox::settings(&w, ids[last]).speed, 0.5);
    assert!(matches!(crowd::placement_count(&w, &bots(1)), Err(crowd::SpawnBlock::Full)));
    assert!(sandbox::apply(&mut w, &Command::Spawn(bots(1))).is_err());
    step(&mut w, 2);
    check_limits(&w);
    run(&mut w, Command::World(Environment { freeze_shots: true, ..Environment::default() }));
    run(&mut w, Command::Spawn(Spawn { owner: EXTRA, ..volley(5) }));
    assert!(w.actors.projectiles.iter().any(|(_, p)| !p.dead && p.owner == Some(first)));
    run(&mut w, Command::Clear { bots: true, items: false, shots: false });
    assert_eq!(sandbox::fighters(&w), w.players);
    assert!(
        w.actors.projectiles.iter().all(|(_, p)| p.dead || (p.owner != Some(first) && p.lookup_fighter != Some(first)))
    );
    run(&mut w, Command::Spawn(bots(1)));
    let next = crowd::extras(&w)[0];
    assert_ne!(crowd::generation(&w, next).unwrap(), birth);
    assert!(!sandbox::settings(&w, next).invulnerable);
    run(&mut w, Command::Restore(Target::All));
    assert_eq!(sandbox::settings(&w, next), Settings::default());
    step(&mut w, 4);
}

#[test]
fn endless_ring_out_restarts_the_same_controller_without_growing_the_arena() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Spawn(Spawn { endless: true, ..bots(1) }));
    let f = crowd::extras(&w)[0];
    let slots = w.fighters.len();
    let generation = crowd::generation(&w, f).unwrap();
    for _ in 0..3 {
        step(&mut w, 10);
        w.fighter_mut(f).body.x = 1.0e6;
        w.fighter_mut(f).life.blast_listed = true;
        mvs_sim::world::blast::check_blast(&mut w, f);
        assert!(w.fighter(f).life.dead > 0.0);
        step(&mut w, 240);
        assert_eq!(crowd::extras(&w), vec![f]);
        assert_eq!(crowd::generation(&w, f), Some(generation));
        assert_eq!(w.fighters.len(), slots);
        assert_eq!(w.fighter(f).life.dead, 0.0);
        assert!(w.fighter(f).body.x < w.stage.blast_outer.right);
    }
}

#[test]
fn overlaid_cooldowns_statuses_and_perks_release_their_own_resources() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    let enemy = Target::One(1);
    let [a, b] = [w.players[0], w.players[1]];
    let timer = |w: &World| w.fighter(b).abilities.abilities[0].cd_frames;
    let lock = Command::Ability { target: enemy, slot: 0, scale: 1.0, seconds: Some(10.0), lock: true };
    run(&mut w, lock.clone());
    let remaining = timer(&w);
    assert!(remaining >= 600.0);
    step(&mut w, 10);
    assert_eq!(timer(&w), remaining);
    run(&mut w, Command::Restore(enemy));
    step(&mut w, 1);
    assert_eq!(timer(&w), remaining - 1.0);
    run(&mut w, lock);
    run(&mut w, Command::Refill { target: enemy, slot: Some(0), empty: false });
    assert_eq!(timer(&w), 0.0);

    let weakened = Effect { key: "weakened".into(), stacks: 5, ticks: 60, permanent: false, remove: false };
    let jump = w
        .data
        .perks
        .perks
        .iter()
        .find(|(_, v)| v.buffs.iter().any(|b| b == "Buff_Perk_JumpCount_C"))
        .unwrap()
        .0
        .clone();
    let perk = Perk { key: jump, copies: 2, remove: false };
    run(&mut w, Command::Effect(enemy, weakened.clone()));
    run(&mut w, Command::Perk(Target::Me, perk.clone()));
    assert_eq!(buff_stacks(&w, b, "Buff_Weakened_C"), 5.0);
    assert_eq!(buff_stacks(&w, a, "Buff_Weakened_C"), 0.0);
    assert_eq!(buff_stacks(&w, a, "Buff_Perk_JumpCount_C"), 2.0);
    run(&mut w, Command::Effect(enemy, Effect { remove: true, ..weakened }));
    run(&mut w, Command::Perk(Target::Me, Perk { remove: true, ..perk }));
    step(&mut w, 1);
    assert_eq!(buff_stacks(&w, b, "Buff_Weakened_C"), 0.0);
    assert_eq!(buff_stacks(&w, a, "Buff_Perk_JumpCount_C"), 0.0);
}

#[test]
fn streams_keep_the_remaining_quota_and_follow_the_original_owner() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Stream(bots(2), 2, 3));
    step(&mut w, 1);
    assert!(crowd::extras(&w).is_empty());
    step(&mut w, 1);
    assert_eq!(crowd::extras(&w).len(), 2);
    assert!(matches!(stream::saved_stream(&w), Some(Command::Stream(_, 2, 1))));
    step(&mut w, 2);
    assert_eq!(crowd::extras(&w).len(), 3);
    assert!(stream::saved_stream(&w).is_none());

    // Removing an earlier bot changes the owner's index. Its successor must not inherit a stream.
    let spawn = Spawn { owner: Target::One(3), ..bots(1) };
    run(&mut w, Command::Stream(spawn, 1, 0));
    run(&mut w, Command::Remove(EXTRA));
    assert!(matches!(stream::saved_stream(&w), Some(Command::Stream(Spawn { owner: EXTRA, .. }, 1, 0))));
    run(&mut w, Command::Remove(EXTRA));
    step(&mut w, 1);
    assert_eq!(crowd::extras(&w).len(), 1);
    assert!(stream::saved_stream(&w).is_none());
}

#[test]
fn rapid_safe_drops_do_not_accumulate_or_restart_after_saturation() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    roster(&mut w);
    let safe = Spawn { kind: SpawnKind::Projectile("Safe".into()), position: Some([0., 400.]), ..volley(1) };
    run(&mut w, Command::Stream(safe, 1, 0));
    let mut peak = 0;
    for _ in 0..360 {
        step(&mut w, 1);
        let (shots, items) = live(&w);
        peak = peak.max(shots + items);
        assert!(shots <= sandbox::shots::SHOT_LIMIT && items <= sandbox::shots::ITEM_LIMIT);
        if shots + items >= sandbox::BATCH_LIMIT {
            assert!(stream::saved_stream(&w).is_none());
        }
    }
    eprintln!("Rapid safes peaked at {peak} objects. Timer active: {}", stream::saved_stream(&w).is_some());
    assert!(peak > 0);
    run(&mut w, CLEAR);
    assert!(stream::saved_stream(&w).is_none());
}

#[test]
fn auto_spawn_stops_when_safes_fill_a_live_batch_and_does_not_restart() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    roster(&mut w);
    run(&mut w, Command::World(Environment { freeze_shots: true, ..Environment::default() }));
    let safe = Spawn { kind: SpawnKind::Projectile("Safe".into()), ..volley(1) };
    run(&mut w, Command::Stream(safe.clone(), 1, 0));
    for _ in 0..sandbox::BATCH_LIMIT {
        step(&mut w, 1);
        assert!(w.actors.projectiles.len() + w.actors.items.len() <= sandbox::BATCH_LIMIT);
    }
    assert!(stream::saved_stream(&w).is_none());
    assert_eq!(live(&w).0, sandbox::BATCH_LIMIT);
    step(&mut w, 65);
    assert_eq!(live(&w).0, sandbox::BATCH_LIMIT);
    // Regular attacks and deliberate placements can still use the remaining slots.
    run(&mut w, Command::Spawn(safe));
    assert_eq!(live(&w).0, sandbox::BATCH_LIMIT + 1);
}

#[test]
fn the_attack_multiplier_sets_the_montage_projectile_count() {
    use mvs_anim::montage::PROXY_NONE;
    use mvs_sim::fighter::anim::montages::start_montage;
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Set(Target::Me, Setting::Shots(5)));
    run(&mut w, Command::Set(Target::Me, Setting::Spread(60.0)));
    let f = w.players[0];
    let montage = w.lit("Shaggy_RockThrow_Ground_Montage");
    start_montage(&mut w, f, montage, &PROXY_NONE, None);
    for _ in 0..60 {
        step(&mut w, 1);
        if live(&w).0 != 0 {
            break;
        }
    }
    assert_eq!(live(&w).0, 5);
    let mut ids = Vec::new();
    for (_, p) in w.actors.projectiles.iter().filter(|(_, p)| !p.dead) {
        assert_eq!(p.owner, Some(f));
        assert!(!ids.contains(&p.seq));
        ids.push(p.seq);
    }
}

#[test]
fn a_frozen_volley_and_item_pile_obey_their_caps_and_clear_independently() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::World(Environment { freeze_shots: true, ..Environment::default() }));
    run(&mut w, Command::Set(Target::Me, Setting::Shots(20)));
    run(&mut w, Command::Spawn(volley(20)));
    assert_eq!(live(&w).0, 20);
    step(&mut w, 2);
    assert_eq!(live(&w).0, 20);
    for _ in 0..3 {
        let _ = sandbox::apply(&mut w, &Command::Spawn(volley(64)));
        assert!(live(&w).0 <= 128);
        step(&mut w, 1);
    }
    assert_eq!(live(&w).0, 128);
    assert!(sandbox::apply(&mut w, &Command::Spawn(volley(1))).is_err());
    let item = Spawn { kind: SpawnKind::Item("Snowball".into()), position: Some([0.0, 400.0]), ..bots(64) };
    run(&mut w, Command::Spawn(item));
    assert_eq!(live(&w), (128, 64));
    run(&mut w, Command::Clear { bots: false, items: false, shots: true });
    assert_eq!(live(&w), (0, 64));
    run(&mut w, CLEAR);
    run(&mut w, Command::World(Environment::default()));
    step(&mut w, 2);
    assert_eq!(live(&w), (0, 0));
}

#[test]
fn chaos_switches_are_reversible_with_a_live_crowd() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    run(&mut w, Command::Damage(Target::Me, 37.0));
    for on in [true, false] {
        run(&mut w, Command::Mutator("Mutator_InstantKill".into(), on));
    }
    assert_eq!(w.fighter(w.players[0]).stats.damage, 37.0);
    run(&mut w, Command::Damage(Target::Me, 0.0));
    run(&mut w, Command::Spawn(Spawn { behavior: Behavior::Fight, ..bots(3) }));
    for on in [true, false] {
        run(&mut w, Command::Mutator("all".to_owned(), on));
        assert_eq!(mutators::active(&w, "Chaos_MoonJump"), on);
        assert_eq!(mutators::active(&w, "Chaos_SeventhHeaven"), on);
        step(&mut w, 10);
    }
    // Silly is a permanent Lab rule, outside the wheel pool. A portable setup keeps
    // the chosen class and clearing the pin releases its claim on the item area.
    run(&mut w, Command::Mutator(mutators::SILLY.into(), true));
    assert!(mutators::pinned(&w, mutators::SILLY));
    let silly = mutators::commands(&w);
    let classes = mvs_sim::world::mutators::match_fighter_classes(&w);
    assert_eq!(classes.len(), 1);
    run(&mut w, Command::Mutator("all".into(), false));
    assert!(!mutators::pinned(&w, mutators::SILLY));
    assert!(mvs_sim::world::mutators::match_fighter_classes(&w).is_empty());
    for command in silly {
        run(&mut w, command);
    }
    assert_eq!(classes, mvs_sim::world::mutators::match_fighter_classes(&w));
    run(&mut w, Command::Mutator(mutators::SILLY.into(), false));
    assert!(mvs_sim::world::mutators::match_fighter_classes(&w).is_empty());
    for spin in ["Chaos_MoonJump", "Chaos_BodySwap", "off"] {
        run(&mut w, Command::Spin(spin.into()));
        step(&mut w, 4);
    }
    let queued = Command::Spin("next:Chaos_MoonJump".into());
    let pin = Command::Mutator("Chaos_Ghosts".into(), true);
    run(&mut w, queued.clone());
    run(&mut w, pin.clone());
    assert!(mvs_sim::world::wheel::status(&w).unwrap().next.is_some());
    let saved = mutators::commands(&w);
    assert!(saved.contains(&queued) && saved.contains(&pin));
    run(&mut w, CLEAR);
    assert_eq!(sandbox::fighters(&w), w.players);

    // Replacing the pool must discard the queued Moon Jump. The pinned Ghosts
    // survive both a timed double roll and a manual one from the new pool.
    let pair = ["Chaos_Featherweight", "Chaos_DodgeFrenzy"];
    let off = mvs_mutators::keys().enumerate().filter(|(_, key)| !pair.contains(key)).fold(0, |v, (i, _)| v | 1 << i);
    let options = mutators::WheelOptions { on: true, seconds: 10, warn: 5, two: true, off, ..Default::default() };
    let command = Command::Wheel(options);
    run(&mut w, command.clone());
    assert_eq!(mutators::options(&w), options);
    assert!(mutators::commands(&w).contains(&command));
    assert!(mvs_sim::world::wheel::status(&w).unwrap().next.is_none());
    step(&mut w, 300);
    let status = mvs_sim::world::wheel::status(&w).unwrap();
    assert_eq!(status.ticks_left, Some(300));
    assert!(status.next.is_some() && status.also_next.is_some());
    let reload = |w: &mut World| {
        let saved = mutators::commands(w);
        run(w, Command::Spin("off".into()));
        for cmd in saved {
            run(w, cmd);
        }
        mvs_sim::world::wheel::status(w).unwrap()
    };
    let restored = reload(&mut sandbox::fork(&w));
    assert_eq!((restored.next, restored.also_next), (status.next, status.also_next));
    step(&mut w, 300);
    assert!(pair.iter().all(|key| mutators::active(&w, key)));
    let restored = reload(&mut w);
    assert_eq!((restored.current, restored.also), (status.next, status.also_next));
    assert!(sandbox::apply(&mut w, &Command::Spin("Chaos_MoonJump#Chaos_MoonJump".into())).is_err());
    assert!(pair.iter().all(|key| mutators::active(&w, key)));
    run(&mut w, Command::Spin("off".into()));
    assert!(!mutators::options(&w).on);
    run(&mut w, Command::Spin("random".into()));
    assert!(pair.iter().all(|key| mutators::active(&w, key)));
    assert!(mutators::pinned(&w, "Chaos_Ghosts"));
    assert!(sandbox::apply(&mut w, &Command::Wheel(mutators::WheelOptions { off: u64::MAX, ..options })).is_err());
    assert_eq!(mutators::options(&w), options);
}

/// An ordinary Lab slot's look-ahead must never invoke the spawned Expert's own
/// planner, including while an old candidate still holds a retired fighter.
#[test]
fn an_expert_can_plan_while_another_expert_is_replaced() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    let player = w.players[1];
    let mut expert = crowd::controller(&mut w, player, Behavior::Expert);
    let extra = Command::Spawn(Spawn { behavior: Behavior::Expert, side: Side::Ally, ..bots(1) });
    for _ in 0..2 {
        run(&mut w, extra.clone());
        assert!(sandbox::apply(&mut w, &extra).is_err());
        for _ in 0..35 {
            let input = expert.think(&mut w, player);
            w.step(&[NO_INPUT, input]);
            w.events.clear();
            check_limits(&w);
        }
        run(&mut w, CLEAR);
    }
    assert!(crowd::extras(&w).is_empty());
}

/// Live names, sampler and actor definition indices must survive extending a partly loaded Lab.
fn roster(w: &mut World) {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).expect("store used to make the Lab");
    let data = mvs_data::GameData::load(&store, &CHARACTERS, TRACE_STAGE).expect("roster data");
    let old_data = w.data.clone();
    let old_names = w.names.clone();
    sandbox::prepare::extend(w, data).expect("expand the Lab in place");
    for (i, key) in old_data.chars.keys().enumerate() {
        assert_eq!(w.data.chars.get_index_of(key), Some(i));
        assert_eq!(w.names.get(key), old_names.get(key));
    }
    for key in CHARACTERS {
        assert!(w.fixed.samplers.contains_key(&w.lit(key)), "{key}");
    }
}

#[test]
fn ice_breath_reaches_both_sides_of_an_iceproof_enemy() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    roster(&mut w);
    run(&mut w, Command::Spawn(Spawn { kind: SpawnKind::Bot("superman".into()), side: Side::Ally, ..bots(1) }));
    run(&mut w, Command::Spawn(bots(2)));
    let proof = Effect { key: "iceproof".into(), stacks: 1, ticks: 600, permanent: false, remove: false };
    run(&mut w, Command::Effect(Target::One(3), proof));
    run(&mut w, Command::Power(EXTRA, 0, true));
    let ids = sandbox::fighters(&w);
    let iced = |i: usize| sandbox::effects::effect_state(&w, &[ids[i]], "ice").active;
    assert!(iced(1) && !iced(3) && iced(4));
    assert!(!w.sandbox.as_ref().unwrap().message.is_empty());
}

#[test]
fn every_bound_fighter_can_be_spawned_and_exercise_its_powers() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    roster(&mut w);
    for key in CHARACTERS {
        run(&mut w, Command::Spawn(Spawn { kind: SpawnKind::Bot(key.into()), ..bots(1) }));
        let f = crowd::extras(&w)[0];
        assert_eq!(w.names.str(w.fighter(f).ch), key);
        run(&mut w, Command::Perk(EXTRA, Perk { key: "all".into(), copies: 2, remove: false }));
        let names = powers::names(&w, f);
        assert!(!names.is_empty(), "{key}");
        for (index, name) in names.iter().enumerate() {
            run(&mut w, Command::Power(EXTRA, index, true));
            step(&mut w, 2);
            assert_eq!(powers::enabled(&w, f, index), !powers::instant(name), "{key} {name}");
            run(&mut w, Command::Power(EXTRA, index, false));
            assert!(!powers::enabled(&w, f, index), "{key} {name}");
        }
        run(&mut w, CLEAR);
        step(&mut w, 1);
        assert!(crowd::extras(&w).is_empty());
    }
}

fn extremes(w: &mut World) {
    for s in [
        Setting::Damage(100.0),
        Setting::DamageTaken(100.0),
        Setting::Knockback(100.0),
        Setting::KnockbackTaken(100.0),
        Setting::Hitstun(10.0),
        Setting::Weight(0.0),
        Setting::Jump(10.0),
        Setting::Speed(10.0),
        Setting::AttackSpeed(5.0),
        Setting::Cooldown(0.0),
        Setting::NoRecovery(true),
        Setting::Cancel(true),
        Setting::FullCharge(true),
        Setting::InfiniteAmmo(true),
        Setting::InfiniteAir(true),
        Setting::InfiniteDodge(true),
        Setting::UnlimitedObjects(true),
        Setting::Shots(20),
        Setting::Spread(360.0),
    ] {
        run(w, Command::Set(Target::All, s));
    }
    run(w, Command::Damage(Target::All, 9999.0));
    run(
        w,
        Command::World(Environment {
            gravity: -10.0,
            boundary: Boundary::Bounce,
            shot_speed: 10.0,
            bounce_shots: true,
            friendly_fire: true,
            ..Environment::default()
        }),
    );
}

fn check_limits(w: &World) {
    assert!(sandbox::fighters(w).len() <= sandbox::MAX_TARGETS);
    let (shots, items) = live(w);
    assert!(shots <= sandbox::shots::SHOT_LIMIT && items <= sandbox::shots::ITEM_LIMIT, "{shots} shots, {items} items");
    for f in sandbox::fighters(w) {
        let p = w.fighter(f);
        assert!(
            [p.body.x, p.body.y, p.body.vx, p.body.vy, p.stats.damage].into_iter().all(f32::is_finite),
            "tick {} fighter {}",
            w.flow.tick,
            p.id
        );
    }
}

#[test]
fn extreme_multipliers_survive_a_crowd_and_repeated_boundary_crossings() {
    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    let wave = Spawn { behavior: Behavior::AttackPlayer, side: Side::FreeForAll, ..bots(sandbox::BATCH_LIMIT) };
    run(&mut w, Command::Spawn(wave));
    extremes(&mut w);
    run(&mut w, Command::Set(Target::Me, Setting::Size(10.0)));
    run(&mut w, Command::Launch { target: Target::Me, position: None, velocity: Some([100_000., -100_000.]) });
    for tick in 0..60 {
        let input = InputState { attack: tick % 3 == 0, special: tick % 3 == 1, jump: tick % 3 == 2, ..NO_INPUT };
        w.step(&[input, NO_INPUT]);
        w.events.clear();
        check_limits(&w);
    }
    run(&mut w, CLEAR);
    run(&mut w, Command::Restore(Target::All));
    run(&mut w, Command::World(Environment::default()));
    step(&mut w, 2);
    assert_eq!(sandbox::fighters(&w), w.players);
}

#[test]
#[ignore = "full roster and object saturation, run alone to measure recovery"]
fn full_crowd_burst() {
    use std::time::Instant;

    let Some(mut w) = lab() else { return };
    sandbox::enable(&mut w);
    roster(&mut w);
    let wave = Spawn {
        kind: SpawnKind::Bot("random".into()),
        behavior: Behavior::Fight,
        side: Side::FreeForAll,
        formation: Formation::Scatter,
        endless: true,
        ..bots(sandbox::BATCH_LIMIT)
    };
    run(&mut w, Command::Spawn(wave.clone()));
    run(&mut w, Command::Spawn(wave));
    assert_eq!(sandbox::fighters(&w).len(), sandbox::MAX_TARGETS);
    run(&mut w, Command::World(Environment { freeze_shots: true, ..Environment::default() }));
    // Keep the frozen volley away from the scattered fighters during setup.
    // Freezing stops motion but still allows contacts.
    let shots = Spawn { position: Some([-1400., 900.]), ..volley(sandbox::BATCH_LIMIT) };
    for _ in 0..2 {
        run(&mut w, Command::Spawn(shots.clone()));
        step(&mut w, 1);
    }
    let items =
        Spawn { kind: SpawnKind::Item("Snowball".into()), position: Some([0., 400.]), ..bots(sandbox::BATCH_LIMIT) };
    run(&mut w, Command::Spawn(items));
    let peak = live(&w);
    assert!(peak.0 > 0 && peak.1 > 0, "live projectiles and items: {peak:?}");
    extremes(&mut w);
    let mut ticks = Vec::new();
    for _ in 0..120 {
        let start = Instant::now();
        step(&mut w, 1);
        ticks.push(start.elapsed());
        check_limits(&w);
    }
    let start = Instant::now();
    run(&mut w, CLEAR);
    let clear = start.elapsed();
    assert_eq!(sandbox::fighters(&w), w.players);
    assert_eq!(live(&w), (0, 0));
    step(&mut w, 2);
    ticks.sort_unstable();
    eprintln!(
        "Full crowd, initial shots/items {peak:?}, step median {:?}, max {:?}, clear {clear:?}, peak bytes {:?}",
        ticks[ticks.len() / 2],
        ticks.last().unwrap(),
        mvs_sim_trace::machine::peak_memory(),
    );
}

/// Run alone with --ignored --nocapture. Times include simulation work and commands, excluding
/// assertions. Memory is the process high-water mark, including the import and the parked Lab.
#[test]
#[ignore = "sustained Sandbox load, run alone to measure CPU and peak memory"]
fn sustained_mixed_load() {
    use std::time::Instant;

    let Some(mut parked) = lab() else { return };
    sandbox::enable(&mut parked);
    roster(&mut parked);
    for (count, behavior) in [
        (1, Behavior::Expert),
        (5, Behavior::Fight),
        (10, Behavior::Fight),
        (sandbox::BATCH_LIMIT, Behavior::Idle),
        (sandbox::BATCH_LIMIT, Behavior::Fight),
    ] {
        let mut w = sandbox::fork(&parked);
        run(
            &mut w,
            Command::Spawn(Spawn {
                kind: SpawnKind::Bot("random".into()),
                behavior,
                side: Side::FreeForAll,
                formation: Formation::Scatter,
                endless: true,
                ..bots(count)
            }),
        );
        assert_eq!(crowd::extras(&w).len(), count);
        let mut ticks = Vec::new();
        let mut peak = (0, 0);
        for tick in 0..1800 {
            if tick % 300 == 0 {
                eprintln!("Sandbox load {count} {behavior:?} tick {tick}");
            }
            let start = Instant::now();
            if tick == 900 {
                extremes(&mut w);
                let items = Spawn { kind: SpawnKind::Item("random".into()), formation: Formation::Above, ..bots(2) };
                run(&mut w, Command::Stream(items, 30, 0));
            }
            if tick % 60 == 0 {
                let _ = sandbox::apply(
                    &mut w,
                    &Command::Spawn(Spawn {
                        kind: SpawnKind::Projectile("random".into()),
                        formation: Formation::Arc,
                        ..volley(20)
                    }),
                );
            }
            let input = InputState { attack: tick % 5 == 0, special: tick % 5 == 2, jump: tick % 15 == 3, ..NO_INPUT };
            w.step(&[input, NO_INPUT]);
            w.events.clear();
            ticks.push(start.elapsed().as_micros());
            check_limits(&w);
            let (s, i) = live(&w);
            peak = (peak.0.max(s), peak.1.max(i));
        }
        let start = Instant::now();
        run(&mut w, CLEAR);
        let clear = start.elapsed();
        assert_eq!(sandbox::fighters(&w), w.players);
        assert_eq!(live(&w), (0, 0));
        assert!(peak.0 > 0);
        ticks.sort_unstable();
        let memory = mvs_sim_trace::machine::peak_memory();
        eprintln!(
            "{count} {behavior:?}, peak shots/items {peak:?}, step us median {} p99 {} max {}, clear {clear:?}, peak bytes {memory:?}",
            ticks[ticks.len() / 2],
            ticks[ticks.len() * 99 / 100],
            ticks.last().unwrap()
        );
    }

    // Repeated manual replacements consume new IDs. At capacity refuse more work
    // without leaking a slot into the next fork.
    let mut w = sandbox::fork(&parked);
    let mut retired = Vec::new();
    while retired.len() < crowd::MAX_LIFETIMES {
        let n = sandbox::BATCH_LIMIT.min(crowd::MAX_LIFETIMES - retired.len());
        run(&mut w, Command::Spawn(bots(n)));
        let extras = crowd::extras(&w);
        assert_eq!(extras.len(), n);
        for f in extras {
            let id = w.fighter(f).id;
            assert!(!retired.contains(&id));
            retired.push(id);
        }
        run(&mut w, CLEAR);
        step(&mut w, 1);
        assert!(crowd::extras(&w).is_empty());
    }
    assert!(matches!(crowd::placement_count(&w, &bots(1)), Err(crowd::SpawnBlock::Retired)));
    assert!(sandbox::apply(&mut w, &Command::Spawn(bots(1))).is_err());
    let mut reset = sandbox::fork(&parked);
    run(&mut reset, Command::Spawn(bots(1)));
    assert_eq!(crowd::extras(&reset).len(), 1);
    eprintln!("{} distinct retired owners before reset", retired.len());
}
