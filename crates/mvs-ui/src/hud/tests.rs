//! The HUD's tests (`hud.rs`).

use super::*;

/// The same GPU draw for a scenery widget on transparent black or a full HUD preview on a solid background.
pub(super) fn pixels(
    fonts: &mut Fonts,
    list: &ElementList,
    [w, h]: [u32; 2],
    clear: [u8; 4],
    time: f64,
) -> Option<Vec<u8>> {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};

    let Ok(gpu) = Gpu::new(None, false) else {
        eprintln!("no GPU: skipped");
        return None;
    };
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let assets = mvs_render::Assets::open(store, &gpu).unwrap();
    let mut ui = crate::element::Ui::new(&gpu, &assets).unwrap();
    ui.time = Some(time);
    let background = clear.repeat((w * h) as usize);
    let desc = TexDesc {
        kind: TexKind::D2,
        size: [w, h, 1],
        mips: 1,
        format: DXGI_FORMAT_R8G8B8A8_UNORM,
        views: TexViews { srv: true, rtv: true, ..Default::default() },
    };
    let data = Subresource { data: &background, row_pitch: w * 4, slice_pitch: 0 };
    let target = gpu.texture(&desc, &[data]).unwrap();
    ui.draw(&gpu, &assets, fonts, list, &target).unwrap();
    Some(gpu.read_texture(&target).unwrap())
}

fn setup(mode: u8, teams: &[u8], bots: &[bool]) -> HudSetup {
    HudSetup {
        mode,
        me: 0,
        players: teams.iter().zip(bots).map(|(&team, &bot)| HudPlayer { team, bot, ..HudPlayer::default() }).collect(),
        max_score: 2,
        ..HudSetup::default()
    }
}

#[test]
fn palettes() {
    let s = setup(1, &[0, 1], &[false, false]);
    assert_eq!(team_palette(&s, 0), 0);
    assert_eq!(team_palette(&s, 1), 1);
    // two humans: the team index
    assert_eq!(player_palette(&s, 0), 0);
    let s = setup(1, &[0, 1], &[false, true]);
    assert_eq!(player_palette(&s, 0), 4);
    assert_eq!(player_palette(&s, 1), 1);
    let s = setup(3, &[1, 0, 2, 3], &[false, true, true, true]);
    assert_eq!(team_palette(&s, 1), 0);
    assert_eq!(team_palette(&s, 0), 1);
    assert_eq!(team_palette(&s, 2), 2);
    assert_eq!(team_palette(&s, 3), 3);
    // online, P2 local in 2v2: IsMe 4, the ally 0, the others 1
    let mut s = setup(2, &[0, 1, 1, 0], &[false, false, false, false]);
    s.online = true;
    s.me = 1;
    assert_eq!(player_palette(&s, 1), 4);
    assert_eq!(player_palette(&s, 2), 0);
    assert_eq!(player_palette(&s, 0), 1);
    assert_eq!(player_palette(&s, 3), 1);
}

/// An arcade round's stage lines from the player's Game.locres, and the countdown's form of them (needs the
/// dev store: skipped without it).
#[test]
fn arcade_stage_lines() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(b)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    let a = HudArcade { round: 2, levels: 5 };
    assert_eq!(arcade_stage(&text, MI_ARCADE_STAGE, "{Number}", a), "Stage 2 of 5");
    let line = arcade_stage(&text, CD_ARCADE_STAGE, "{Round}", a);
    assert_eq!(line, "Stage 2 of 5");
    let c = Countdown::new(&b, &text, 0, 3, false, false, Some(&line));
    let win = c.t.find("WinCondition");
    assert_eq!(c.t.widget(win).text, "Stage 2 of 5");
    assert_eq!(c.t.widget(win).vis, crate::slate::Vis::SelfHitTestInvisible);
    let sc = c.t.find("ScoreContainer");
    assert_eq!(c.t.widget(sc).vis, crate::slate::Vis::Hidden);
}

#[test]
fn the_lab_holds_the_cooldown_ring_until_the_slot_resumes() {
    use mvs_sim::fighter::control;
    use mvs_sim::sandbox::{self, combat};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("skip: no store at {}", mvs_store::dev_store_dir().display());
        return;
    };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("batman"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    sandbox::enable(&mut h.w);
    let b = Bundle::load(&store, "hud").unwrap();
    let text = GameText::load(&store).unwrap();
    let mut hud = Hud::new(&b, &text, &h.w, &setup(1, &[0, 1], &[false, true])).unwrap();
    let f = h.fighter(0);
    control::set_ability_cooldown_on_authority(&mut h.w, f, 0, 10.0, 5.0, false);
    combat::ability(&mut h.w, f, 0, 1.0, None, true).unwrap();
    let mut ring = |w: &World, now: f64| {
        hud.observe(w, &[], now, now);
        hud.huds[0].tick(&hud.res, now, now, false);
        let t = &hud.huds[0].t;
        let slot = t.find_in(t.find("UI_IGv3_Cooldowns"), "UI_IGv3_Cooldown0");
        let timer = t.widget(t.find_in(slot, "timer")).mid.as_ref().unwrap();
        timer.scalars.iter().find(|(k, _)| k == "Percentage").unwrap().1
    };
    let start = ring(&h.w, 1.0);
    assert!((0.4..0.6).contains(&start));
    assert_eq!(ring(&h.w, 3.0), start);
    combat::ability(&mut h.w, f, 0, 1.0, None, false).unwrap();
    for _ in 0..60 {
        control::tick_abilities(&mut h.w, f);
    }
    assert!(ring(&h.w, 4.0) > start);
}

/// Rick's and Velma's input label texts from the player's Game.locres (needs the dev store: skipped without it).
#[test]
fn char_label_texts() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let Ok(text) = GameText::load(&store) else { return };
    let t = Texts::new(&text);
    assert_eq!(t.teleport, "Teleport");
    assert_eq!(t.solve_mystery, "Solve the Mystery!");
    assert_eq!(t.down_prefix, "DOWN + ");
    assert_eq!(t.neutral_prefix, "NEUTRAL + ");
    assert_eq!((t.chew.as_str(), t.spit.as_str()), ("Chew", "Spit"));
}

/// Taz's TeamFightCloud label (a 2v2: Taz 0 with the perk, his mate 2 walks into his up special's cloud, then
/// presses a neutral attack): "NEUTRAL + " and the attack's key over a human mate while he is in the cloud, gone
/// at his press; none over a bot mate (needs the dev store).
/// Taz's eat labels (a 1v1, his BPI_SetEatUI calls as the sim sends them): Chew and Spit on the ground, Spit alone
/// in the air and added to the ones shown, all taken off at the inactive call; none for a bot's Taz (needs the
/// dev store).
#[test]
fn tazs_eat_labels_show_chew_and_spit() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(bundle)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    for bot in [false, true] {
        let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
        let ms = MatchSetup { players: vec![player("taz"), player("shaggy")], ..MatchSetup::default() };
        let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
        let s = setup(1, &[0, 1], &[bot, false]);
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        let taz = h.w.fighter(h.w.players[0]).id;
        let texts = |hud: &Hud| -> Vec<String> {
            hud.inputs
                .labels()
                .map(|l| l.t.widget(l.t.find_in(l.t.find("UI_InputLabel"), "textLabel")).text.clone())
                .collect()
        };
        let mut t = 1.0;
        let mut send = |hud: &mut Hud, h: &mut mvs_sim_trace::harness::Harness, on: bool, on_ground: bool| {
            h.step(&[mvs_sim::InputState::default(); 2]);
            let mut ev = std::mem::take(&mut h.w.events);
            ev.push(Event::EatUi { fighter: taz, on, on_ground });
            t += 1.0 / 60.0;
            hud.observe(&h.w, &ev, t, t);
        };
        send(&mut hud, &mut h, true, true);
        if bot {
            assert!(texts(&hud).is_empty(), "no label for a bot's Taz");
            continue;
        }
        assert_eq!(texts(&hud), vec!["Chew".to_owned(), "Spit".to_owned()]);
        send(&mut hud, &mut h, true, false);
        assert_eq!(texts(&hud).len(), 3, "a second call adds its Spit label");
        send(&mut hud, &mut h, false, false);
        assert!(hud.eat_labels.is_empty(), "the inactive call exits every label");
    }
}

#[test]
fn tazs_cloud_shows_its_mate_the_neutral_attack() {
    use mvs_sim::InputState;
    use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(bundle)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    for bot in [false, true] {
        let player = |c: &str, perks: &[&str]| MatchPlayer {
            character: Some(c.to_owned()),
            perks: perks.iter().map(|p| (*p).to_owned()).collect(),
            ..MatchPlayer::default()
        };
        let ms = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: vec![
                player("taz", &["Perk_C015_TeamFightCloud"]),
                player("shaggy", &[]),
                player("taz", &[]),
                player("shaggy", &[]),
            ],
            ..MatchSetup::default()
        };
        let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
        let s = setup(2, &[0, 1, 0, 1], &[false, false, bot, false]);
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        let i = InputState::default;
        let phases = [
            (10, i(), i()),
            (1, InputState { y: 1.0, special: true, ..i() }, InputState { x: 1.0, ..i() }),
            (11, i(), InputState { x: 1.0, ..i() }),
            (26, i(), i()),
            (1, i(), InputState { attack: true, ..i() }),
        ];
        let mut seen = Vec::new();
        let mut t = 1.0;
        for (n, a, b) in phases {
            for _ in 0..n {
                h.step(&[a, i(), b, i()]);
                let ev = std::mem::take(&mut h.w.events);
                t += 1.0 / 60.0;
                hud.observe(&h.w, &ev, t, t);
                let mods: Vec<String> = hud
                    .inputs
                    .labels()
                    .map(|l| l.t.widget(l.t.find_in(l.t.find("UI_InputLabel"), "modifierLabel")).text.clone())
                    .collect();
                seen.push(mods);
            }
        }
        // (the cloud is up with the mate in it at tick 45; his press is the last step)
        let before = &seen[seen.len() - 2];
        let after = seen.last().expect("a step");
        if bot {
            assert!(before.is_empty(), "no label over a bot");
        } else {
            assert_eq!(before, &vec!["NEUTRAL + ".to_owned()]);
        }
        assert!(after.is_empty(), "the press takes the label off");
    }
}

/// Black Adam's up attack and neutral special start separate lightning clocks. A corrected frame
/// or replay seek can miss either start. A correction can remove the special, shorten the up
/// attack's timer and restore a charge while its separate reload is still running.
#[test]
fn black_adam_lightning_cooldowns_survive_a_missing_start_event() {
    use mvs_sim::fighter::control::{reset_ability, set_ability_cooldown, use_ability};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use mvs_sim::world::pawns::flush_events;

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(bundle)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("blackadam"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let mut s = setup(1, &[0, 1], &[false, false]);
    s.players[0].character = Some("blackadam".to_owned());
    s.online = true;
    s.ui.hud_show_cooldowns = true;
    let f = h.w.players[0];
    flush_events(&mut h.w, f);
    h.w.events.clear();
    use_ability(&mut h.w, f, 0);
    use_ability(&mut h.w, f, 3);
    flush_events(&mut h.w, f);
    let mut corrected = h.w.clone();
    set_ability_cooldown(&mut corrected, f, 0, 9.0);
    use_ability(&mut h.w, f, 3);
    use_ability(&mut h.w, f, 5);
    flush_events(&mut h.w, f);
    assert!(h.w.events.iter().any(|e| matches!(e, Event::UiAbility { n: 5, .. })));
    let tick = |hud: &mut Hud, now| {
        hud.huds[0].tick(&hud.res, now, now, false);
        hud.scoreboard.tick(&hud.res, now, now, 300.0, &mut hud.sounds);
    };
    let check = |hud: &Hud, special: bool, ammo: &str| {
        let attached = &hud.huds[0].t;
        let (fixed, _) = hud.scoreboard.slot_parts(0).expect("player on scoreboard");
        for (t, root) in [(attached, attached.root()), (&hud.scoreboard.t, fixed)] {
            let cds = t.find_in(root, "UI_IGv3_Cooldowns");
            assert!(t.widget(t.find_in(cds, "visibilityPreference")).shown());
            assert!(t.widget(t.find_in(cds, "cooldownContainer")).shown());
            let reload = t.find_in(cds, "UI_IGv3_Cooldown3");
            assert!(t.widget(t.find_in(reload, "visibilityContainer")).shown());
            assert_eq!(t.widget(t.find_in(reload, "ammoLabel")).text, ammo);
            for i in [0, 5] {
                let slot = t.find_in(cds, &format!("UI_IGv3_Cooldown{i}"));
                let v = t.widget(t.find_in(slot, "visibilityContainer"));
                assert_eq!(v.shown(), i == 0 || special, "slot {i}");
                if v.shown() {
                    assert!(v.opacity > 0.0);
                }
                let icon = t.widget(t.find_in(slot, "icon"));
                assert!(icon.tex.as_deref().is_some_and(|path| path.contains("UI_AbilityIcons_C021_")));
                if i == 0 && !special {
                    let timer = t.widget(t.find_in(slot, "timer")).mid.as_ref().expect("timer material");
                    let (_, fill) = timer.scalars.iter().find(|(k, _)| k == "Percentage").expect("fill");
                    assert!((0.49..0.51).contains(fill), "retimed slot {i} at {fill}");
                }
            }
        }
    };
    for events in [h.w.events.as_slice(), &[]] {
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        hud.observe(&h.w, events, 1.0, 1.0);
        tick(&mut hud, 1.5);
        check(&hud, true, "0");
        hud.observe(&corrected, &[], 1.6, 1.6);
        tick(&mut hud, 1.6);
        check(&hud, false, "1");
        assert!(!hud.take_sounds().iter().any(|s| s == "ui_ability_ready"));

        // A genuine recast can enter again, and a real reset still posts once per location.
        let mut recast = corrected.clone();
        recast.events.clear();
        use_ability(&mut recast, f, 5);
        flush_events(&mut recast, f);
        hud.observe(&recast, &recast.events, 1.7, 1.7);
        tick(&mut hud, 2.2);
        check(&hud, true, "1");
        recast.events.clear();
        reset_ability(&mut recast, f, 5);
        flush_events(&mut recast, f);
        hud.observe(&recast, &recast.events, 2.3, 2.3);
        assert_eq!(hud.take_sounds().iter().filter(|s| *s == "ui_ability_ready").count(), 2);
    }
}

/// The car's BPI_NonItemSetPickupIcon and BPI_NonItemHidePickupUI use the same event sequence as an item.
/// Each list can start at zero. Only the local player's approach should show a prompt.
#[test]
fn car_pickup_prompt_follows_the_car_independently_of_item_zero() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use std::cell::RefCell;

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(bundle)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("gizmo"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let mut hud = Hud::new(&bundle, &text, &h.w, &setup(1, &[0, 1], &[false, false])).expect("the HUD");
    h.step(&[mvs_sim::InputState::default(); 2]);
    let send = |fighter, actor, hide| Event::ItemUi { item: 0, fighter, hide, on_ground: actor, actor };
    let visible = |hud: &Hud| hud.inputs.labels().filter(|l| l.t.widget(l.t.root()).shown()).count();
    hud.observe(&h.w, &[send(1, true, false)], 1.0, 1.0);
    assert_eq!(visible(&hud), 0, "another player's prompt");
    let events = [
        Event::ItemUiCreate { item: 0, fighter: 0, action: 10, on_ground: true, actor: true },
        send(0, true, true),
        send(0, true, false),
        send(0, false, false),
    ];
    hud.observe(&h.w, &events, 1.1, 1.1);
    assert_eq!(visible(&hud), 2, "car and item with the same sequence number");
    let places = RefCell::new(Vec::new());
    let project = |p| {
        places.borrow_mut().push(p);
        Some([0.0, 0.0])
    };
    let anchors = [(0, [0.0, -25.0, 20.0]), (-1, [0.0, 40.0, 30.0])];
    hud.inputs.tick(&hud.res, 1.0, 1.1, &anchors, &[], &project);
    assert!(places.borrow().contains(&[0.0, 40.0, 130.0]), "ground prompt above the car");
    assert!(places.borrow().contains(&[0.0, -25.0, 20.0]), "air prompt at the item");
    hud.observe(&h.w, &[send(0, true, true)], 1.2, 1.2);
    assert_eq!(visible(&hud), 1, "boarding hides only the car prompt");
    hud.inputs.tick(&hud.res, 1.0, 1.2, &anchors[..1], &[], &project);
    assert_eq!(hud.inputs.labels().count(), 1, "a destroyed car has no exit event");
    assert_eq!(visible(&hud), 1);
}

#[test]
fn car_pickup_prompt_keeps_local_counts_and_corrects_online_events() {
    use mvs_sim::chars::gizmo::car::{CAR, car_of_mut};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use mvs_sim::world::spawning::comp_spawn_projectile;

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let (Ok(text), Ok(bundle)) = (GameText::load(&store), Bundle::load(&store, "hud")) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let mut gizmo = player("gizmo");
    gizmo.input.attack_picks_up_items = false;
    let ms = MatchSetup { players: vec![gizmo, player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let owner = h.fighter(0);
    let cls = h.w.lit(CAR);
    let id = comp_spawn_projectile(&mut h.w, owner, cls, 0.0, 900.0, [None; 3], 0.0, 0.0, None).expect("car");
    let p = h.w.actors.projectiles.get_mut(id).unwrap();
    let item = p.seq;
    (p.prev_x, p.x, p.prev_y, p.y) = (100.0, 200.0, 10.0, 30.0);
    car_of_mut(&mut p.ext).unwrap().input_ui = true;
    let send = |fighter, hide| Event::ItemUi { item, fighter, hide, on_ground: true, actor: true };
    let visible = |hud: &Hud| hud.inputs.labels().any(|l| l.t.widget(l.t.root()).shown());
    let mut s = setup(1, &[0, 1], &[false, false]);
    s.local_play = true;
    let mut local = Hud::new(&bundle, &text, &h.w, &s).expect("local HUD");
    // Both keyboards have Attack but neither has a dedicated pickup key. Only the second player uses Attack to pick up.
    let mut keyboards = ["J", "K"].map(|attack| {
        let mut input = LabelInput { kind: 1, ..LabelInput::default() };
        input.slots[0].k1 = Some(attack.into());
        input
    });
    let key = |hud: &Hud| {
        let t = &hud.inputs.labels().next().expect("car prompt").t;
        let label = t.find("UI_InputLabel");
        t.widget(t.find_in(label, "keyboardContainer"))
            .shown()
            .then(|| t.widget(t.find_in(label, "keyLabel")).text.clone())
    };
    local.set_label_input(&bundle, keyboards.to_vec());
    local.observe(&h.w, &[send(0, true), send(0, false)], 1.0, 1.0);
    assert!(visible(&local));
    assert_eq!(key(&local), None);
    // The build's shared counter lets a local enemy's unsuccessful approach hide the first prompt.
    local.observe(&h.w, &[send(1, true), send(1, true)], 1.1, 1.1);
    assert!(!visible(&local));
    local.observe(&h.w, &[send(1, false)], 1.2, 1.2);
    assert_eq!(key(&local).as_deref(), Some("K"));

    s.local_play = false;
    s.online = true;
    let mut online = Hud::new(&bundle, &text, &h.w, &s).expect("online HUD");
    let undo = Event::ItemUiExit { item, fighter: Some(0), actor: true };
    online.observe(&h.w, &[undo, send(0, false), send(0, false)], 1.2, 1.2);
    assert!(!visible(&online), "undoing two hides cannot make the car reachable");
    h.w.actors.reach[0].closest = Some(ActorRef::Projectile(id));
    online.observe(&h.w, &[], 1.3, 1.3);
    assert!(visible(&online), "corrected reach without a fresh show");
    assert_eq!(online.pickup_anchors(&h.w, 0.5), vec![(!item, [0.0, -150.0, 20.0])]);
    s.online = false;
    let mut seek = Hud::new(&bundle, &text, &h.w, &s).expect("rebuilt replay HUD");
    assert!(visible(&seek));
    seek.set_label_input(&bundle, keyboards.to_vec());
    assert_eq!(key(&seek), None, "the restored car must not keep the default key");
    keyboards[0].slots[4].k1 = Some("G".into());
    seek.set_label_input(&bundle, keyboards.to_vec());
    assert_eq!(key(&seek).as_deref(), Some("G"));
    h.w.actors.reach[0].closest = None;
    online.observe(&h.w, &[], 1.4, 1.4);
    assert!(!visible(&online), "corrected reach without a fresh hide");
    let p = h.w.actors.projectiles.get_mut(id).unwrap();
    car_of_mut(&mut p.ext).unwrap().input_ui = false;
    assert!(seek.pickup_anchors(&h.w, 0.5).is_empty(), "a reused number alone cannot keep an anchor");
}

/// A Waves run's words: the counter with and without a target, the clock with hundredths against the clock.
#[test]
fn waves_words() {
    assert_eq!(custom_text::waves_counter(12, Some(100)), "RING-OUTS 12 / 100");
    assert_eq!(custom_text::waves_counter(0, None), "RING-OUTS 0");
    assert_eq!(custom_text::waves_clock(65.256, true), "1:05.25");
    assert_eq!(custom_text::waves_clock(65.999, false), "1:05");
    assert_eq!(custom_text::waves_clock(3599.999, true), "59:59.99");
    assert_eq!(custom_text::waves_clock(-1.0, true), "0:00.00");
    assert_eq!(custom_text::waves_clock(f64::NAN, false), "0:00");
}

/// The match's World and a Waves HUD over it: the player and the enemies' slot, a bot (needs the dev store).
fn waves_hud() -> Option<(mvs_sim_trace::harness::Harness, Hud, Bundle)> {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return None;
    };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("shaggy"), player("shaggy")], ..MatchSetup::default() };
    let h = mvs_sim_trace::harness::fresh(&ms, 1)?;
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut s = setup(MODE_WAVES, &[0, 1], &[false, true]);
    s.max_score = -1;
    let hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
    Some((h, hud, bundle))
}

/// A Lab HUD with the Chaos Wheel (pool `[0, 3]`, Giant and Low Gravity) and one without it: the card under the
/// clock, the scoreboard where it is without the card, the roll's and the change's sounds with no text over the
/// screen, and the world mutators' texts (needs the dev store).
#[test]
fn a_body_swap_shows_each_fighter_under_its_driver() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup, Wheel};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup {
        players: vec![player("shaggy"), player("superman")],
        wheel: Some(Wheel { seconds: 10_000.0, ..Wheel::of(vec!["Chaos_BodySwap".to_owned()]) }),
        ..MatchSetup::default()
    };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut s = setup(1, &[0, 1], &[false, false]);
    s.players[0].username = "Alpha".to_owned();
    s.players[1].username = "Bravo".to_owned();
    let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
    let name = |hud: &Hud, k: usize| {
        let t = &hud.huds[k].t;
        t.widget(t.find_in(t.find("UI_IGv3_Username"), "nameLabel")).text.clone()
    };
    hud.observe(&h.w, &[], 1.0, 1.0);
    assert_eq!((name(&hud, 0), name(&hud, 1)), ("Alpha".to_owned(), "Bravo".to_owned()));
    mvs_sim::world::wheel::change_to(&mut h.w, Some(0));
    hud.observe(&h.w, &[], 2.0, 2.0);
    assert_eq!((name(&hud, 0), name(&hud, 1)), ("Bravo".to_owned(), "Alpha".to_owned()), "the drivers' names");
    mvs_sim::world::wheel::change_to(&mut h.w, None);
    hud.observe(&h.w, &[], 3.0, 3.0);
    assert_eq!((name(&hud, 0), name(&hud, 1)), ("Alpha".to_owned(), "Bravo".to_owned()), "back");
}

#[test]
fn lab_guest_keeps_the_panel_number_and_can_show_pickups() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let p = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![p; 2], ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else {
        eprintln!("skip: no store for Lab guest HUD");
        return;
    };
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let bundle = Bundle::load(&store, "hud").unwrap();
    let text = GameText::load(&store).unwrap();
    let mut s = setup(4, &[0, 1], &[false, false]);
    s.players[1].username = "Player 4".into();
    let mut hud = Hud::new(&bundle, &text, &h.w, &s).unwrap();
    hud.set_local_controllers(&[(0, 0), (1, 3)]);
    assert_eq!(hud.players[0].username, "");
    assert_eq!(hud.players[1].username, "Player 4");
    assert_eq!(custom_text::portrait_target(&hud.names, 1), "HIT P4");
    let attached = &hud.huds[1].t;
    let marker = attached.find("UI_IGv3_PlayerMarker");
    assert_eq!(attached.widget(attached.find_in(marker, "playerNumberLabelLarge")).text, "P4");
    let show = Event::ItemUi { item: 1, fighter: 1, hide: false, on_ground: true, actor: false };
    hud.observe(&h.w, std::slice::from_ref(&show), 1.0, 1.0);
    assert!(hud.inputs.labels().any(|label| label.t.widget(label.t.root()).shown()));
    s.players[1].bot = true;
    let mut bot = Hud::new(&bundle, &text, &h.w, &s).unwrap();
    bot.observe(&h.w, &[show], 1.0, 1.0);
    assert_eq!(bot.inputs.labels().count(), 0);
}

#[test]
fn local_play_hud_keeps_names_and_sparse_controller_numbers() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let p = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![p; 2], local_play: true, ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut s = setup(1, &[0, 1], &[false, false]);
    s.local_play = true;
    s.players[0].username = "SAM".into();
    let default = PlayerNumbers::new(&text).local_play_username(2).long;
    for (name, label) in [(&default[..], "P3"), ("LEX", "LEX")] {
        s.players[1].username = name.into();
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        hud.set_local_controllers(&[(0, 0), (1, 2)]);
        assert_eq!(hud.players[0].username, "SAM");
        assert_eq!(custom_text::portrait_target(&hud.names, 1), "HIT P3");
        let attached = &hud.huds[1].t;
        let marker = attached.find("UI_IGv3_PlayerMarker");
        let meter = attached.find_in(marker, "UI_IGv3_DodgeMeter");
        assert_eq!(attached.widget(attached.find_in(marker, "playerNumberLabelLarge")).text, "P3");
        assert_eq!(attached.widget(attached.find_in(meter, "label")).text, label);
        let fixed = &hud.scoreboard.t;
        let (slot, _) = hud.scoreboard.slot_parts(1).unwrap();
        let portrait = fixed.find_in(slot, "UI_IGv3_CharacterPortrait");
        assert_eq!(fixed.widget(fixed.find_in(portrait, "usernameLabel")).text, name);
    }
}

#[test]
fn a_wheel_card_stands_under_the_clock_and_shows_the_change() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("shaggy"), player("shaggy")], ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut fonts = Fonts::new(&store, &bundle).expect("the fonts");
    let mut s = setup(4, &[0, 1], &[false, true]);
    s.max_score = -1;
    let mut plain = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
    s.wheel = Some(vec![0, 3]);
    let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
    let id: mvs_view::M4 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    let cam = Camera { origin: [0.0; 3], translated_world_to_view: id, view_to_clip: id };
    let mut draw = |hud: &mut Hud, t: f64| {
        let f = HudFrame {
            size: [1920, 1080],
            hud_time: t,
            real: t,
            bottom: &[],
            top: &[],
            ghosts: &[],
            camera: &cam,
            items: &[],
            skillshots: &[],
            round_time_remaining: 0.0,
            hold: false,
        };
        hud.draw(&f, &mut fonts, &mut ElementList::default());
    };
    let status = |current, next, left| WheelHud {
        current,
        next,
        ticks_left: left,
        window_ticks: 1200,
        warn_ticks: 180,
        ..WheelHud::default()
    };
    let step = |hud: &mut Hud, w: Option<WheelHud>, t: f64| {
        hud.set_wheel(w);
        hud.observe(&h.w, &[], t, t);
    };
    // before the start: no card
    step(&mut hud, Some(status(None, None, None)), 2.0);
    step(&mut plain, None, 2.0);
    draw(&mut hud, 2.0);
    draw(&mut plain, 2.0);
    assert!(!hud.drawn.iter().any(|p| matches!(p, Part::Wheel)));
    // the plain first window: the rule's name under the clock, nothing of the scoreboard moved
    step(&mut hud, Some(status(None, None, Some(600))), 3.0);
    step(&mut plain, None, 3.0);
    draw(&mut hud, 3.0);
    draw(&mut plain, 3.0);
    assert!(hud.drawn.iter().any(|p| matches!(p, Part::Wheel)));
    let card = hud.wheel_card.as_ref().unwrap();
    let shown = |name: &str| card.t.widget(card.t.find(name)).text.clone();
    assert_eq!((shown("WheelLabel"), shown("WheelName")), ("GET READY".to_owned(), "CHAOS WHEEL".to_owned()));
    let (clock, _, _) = hud.scoreboard.clock_place().expect("the clock is painted");
    let name = card.t.painted(card.t.find("WheelName")).unwrap();
    assert!(name.transform[5] >= clock[1] + clock[3], "the card stands under the clock");
    let fill = card.t.widget(card.t.find("WheelBarFill")).transform.scale[0];
    assert_eq!(fill, 0.5);
    for p in 0..2 {
        assert_eq!(hud.slot_rect(p), plain.slot_rect(p));
    }
    assert_eq!(hud.scoreboard.clock_place(), plain.scoreboard.clock_place());
    hud.take_sounds();
    // the roll: its sound once
    step(&mut hud, Some(status(None, Some(3), Some(180))), 4.0);
    step(&mut hud, Some(status(None, Some(3), Some(179))), 4.1);
    assert_eq!(hud.take_sounds(), vec![wheel::ROLL_SOUND.to_owned()]);
    // the landing: its sounds once
    step(&mut hud, Some(status(None, Some(3), Some(90))), 4.5);
    step(&mut hud, Some(status(None, Some(3), Some(89))), 4.6);
    assert_eq!(hud.take_sounds(), vec![wheel::BELL_SOUND.to_owned(), wheel::land_sound(3).to_owned()]);
    // the change: its sound, the card's name and no text over the screen
    let before = hud.pops.pops().len();
    step(&mut hud, Some(status(Some(3), None, Some(1200))), 5.0);
    assert_eq!(hud.take_sounds(), vec![wheel::CHANGE_SOUND.to_owned()]);
    assert_eq!(hud.pops.pops().len(), before);
    draw(&mut hud, 5.0);
    let card = hud.wheel_card.as_ref().unwrap();
    assert_eq!(card.t.widget(card.t.find("WheelName")).text, "LOW GRAVITY");
    assert_eq!(card.t.widget(card.t.find("WheelHint")).text, custom_text::wheel_hint("Mutator_LowGravity"));
    // Both names get hints on a double draw. The reel itself never reveals the next hint.
    let mut double = status(None, Some(3), Some(160));
    double.also_next = Some(0);
    step(&mut hud, Some(double), 6.0);
    draw(&mut hud, 6.0);
    let card = hud.wheel_card.as_ref().unwrap();
    assert!(card.t.widget(card.t.find("WheelHint")).text.is_empty());
    assert!(card.t.widget(card.t.find("WheelAlsoHint")).text.is_empty());
    assert!(!card.t.widget(card.t.find("WheelAlso")).text.is_empty());
    double.ticks_left = Some(60);
    step(&mut hud, Some(double), 6.2);
    draw(&mut hud, 6.2);
    let card = hud.wheel_card.as_ref().unwrap();
    assert_eq!(card.t.widget(card.t.find("WheelHint")).text, custom_text::wheel_hint("Mutator_LowGravity"));
    assert_eq!(card.t.widget(card.t.find("WheelAlsoHint")).text, custom_text::wheel_hint("Mutator_Giant"));
    // the world mutators' texts: the shrink's line from the player's Game.locres, the selector's pick as sent
    let w = &h.w;
    let shrink = Event::MutatorPopText {
        cls: w.lit("Mutator_ShrinkBlastBoxLastPoint_C"),
        field: w.lit("ShrinkingPopText"),
        text: None,
    };
    let pick = Event::MutatorPopText {
        cls: w.lit("Mutator_RandomMutatorSelector_C"),
        field: w.lit("ModeText"),
        text: Some(w.lit("ModeText")),
    };
    hud.observe(w, &[shrink, pick], 7.0, 7.0);
    let pops = hud.pops.pops();
    let (a, b) = (&pops[pops.len() - 2].p, &pops[pops.len() - 1].p);
    assert!(!a.text.is_empty());
    assert_eq!((a.text_color, a.lifetime, a.place.clone()), ([0.701961, 0.0, 1.0, 1.0], 2.0, Place::Viewport));
    assert_eq!((b.text.as_str(), b.text_color, b.lifetime), ("ModeText", [1.0; 4], 5.0));
}

/// Context 6: no versus card (pausing from the start), the scoreboard with the player's slot alone, the run's
/// counter in modeLabel and its clock in the clock, by variant (needs the dev store).
#[test]
fn a_waves_hud_shows_the_player_alone_and_the_run() {
    let Some((h, mut hud, bundle)) = waves_hud() else { return };
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let mut fonts = Fonts::new(&store, &bundle).expect("the fonts");
    assert!(hud.countdown.is_none() && hud.countdown_finished());
    let id: mvs_view::M4 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    let cam = Camera { origin: [0.0; 3], translated_world_to_view: id, view_to_clip: id };
    let mut draw = |hud: &mut Hud, t: f64| {
        let f = HudFrame {
            size: [1920, 1080],
            hud_time: t,
            real: t,
            bottom: &[],
            top: &[],
            ghosts: &[],
            camera: &cam,
            items: &[],
            skillshots: &[],
            round_time_remaining: 0.0,
            hold: false,
        };
        hud.draw(&f, &mut fonts, &mut ElementList::default());
    };
    hud.observe(&h.w, &[], 2.0, 2.0);
    hud.set_waves(Some(WavesHud { ring_outs: 12, target: Some(100), seconds: 65.256 }));
    draw(&mut hud, 2.0);
    draw(&mut hud, 2.1);
    let text = |hud: &Hud, under: &str, name: &str| {
        let t = &hud.scoreboard.t;
        t.widget(t.find_in(t.find(under), name)).text.clone()
    };
    let (mode, clock) = (("UI_IGv3_MatchInfo", "modeLabel"), ("UI_IGv3_Clock", "timeLabel"));
    assert_eq!(text(&hud, mode.0, mode.1), "RING-OUTS 12 / 100");
    assert_eq!(text(&hud, clock.0, clock.1), "1:05.25");
    assert!(hud.slot_rect(0).is_some(), "the player's slot is painted");
    assert!(hud.slot_rect(1).is_none(), "the enemies' slot has none");
    hud.set_waves(Some(WavesHud { ring_outs: 3, target: None, seconds: 65.9 }));
    draw(&mut hud, 2.2);
    assert_eq!(text(&hud, mode.0, mode.1), "RING-OUTS 3");
    assert_eq!(text(&hud, clock.0, clock.1), "1:05");
}

/// Hundreds of enemies bound to one slot, coming and going (six alive at most, the pawns' ids wrapping): each
/// live one has its damage readout on the slot's broker, and the HUD's per-pawn lists keep no place for the gone
/// (needs the dev store).
#[test]
fn waves_enemies_attach_and_detach_on_one_slot() {
    use mvs_sim::modes::waves::ENEMY_SLOT;
    use mvs_sim::world::pawns::{self, FirstTicks, PawnSpawn};
    let Some((mut h, mut hud, _)) = waves_hud() else { return };
    let ch = h.w.fighter(h.fighter(1)).ch;
    let mut alive = VecDeque::new();
    let mut t = 1.0;
    for i in 0..1000 {
        let at = PawnSpawn { character: ch, x: 0.0, y: 0.0, facing_left: false, at: FirstTicks::Leftover };
        let m = pawns::spawn_pawn(&mut h.w, at);
        pawns::bind_slot(&mut h.w, m, ENEMY_SLOT);
        h.w.fighter_mut(m).stats.damage = 37.0;
        alive.push_back(m);
        if alive.len() > 6 {
            let gone = alive.pop_front().expect("a pawn");
            pawns::despawn_pawn(&mut h.w, gone, false);
        }
        let events = std::mem::take(&mut h.w.events);
        t += 0.1;
        hud.observe(&h.w, &events, t, t);
        let n = hud.players.len();
        let live: Vec<_> = (n..hud.pawns.len()).filter(|&k| hud.pawns[k].is_some()).collect();
        assert_eq!(live.len(), alive.len(), "spawn {i}");
        for &m in &alive {
            let k = hud.k_of(h.w.fighter(m).id).expect("an attached enemy");
            assert_eq!(hud.slot_of[k], 1);
            let t = &hud.huds[k].t;
            let digit = t.find_in(t.find("UI_IGv3_Percentage"), "digit1");
            assert_eq!(t.widget(digit).text, "7", "its damage readout");
            let cc = t.find_in(t.find("UI_IGv3_Cooldowns"), "cooldownContainer");
            assert_eq!(t.widget(cc).vis, crate::slate::Vis::Hidden, "no cooldowns on an enemy");
        }
    }
    assert!(hud.pawns.len() <= hud.players.len() + 7, "{} places", hud.pawns.len());
    assert_eq!(hud.huds.len(), hud.pawns.len());
    assert_eq!(hud.sent.len(), hud.pawns.len());
    assert!(hud.snacks.is_empty() && hud.passes.is_empty());
    // (the two players' and the live enemies' at most)
    assert!(hud.ui_ops.len() <= 8 && hud.ability_ops.len() <= 8);
}

/// A Waves run's player is a mode pawn bound to slot 0: it takes the player's own place, and the parts that look a
/// player up (`PlayerMap`) find it by its slot; the enemies' slot stands for none of them. Outside Waves the
/// players are found by their ids (needs the dev store).
#[test]
fn waves_player_found_by_its_slot() {
    use common::PlayerMap;
    use mvs_sim::world::pawns::{self, FirstTicks, PawnSpawn};
    let Some((mut h, mut hud, _)) = waves_hud() else { return };
    let ch = h.w.fighter(h.fighter(0)).ch;
    let spawn = |h: &mut mvs_sim_trace::harness::Harness, slot: i32| {
        let at = PawnSpawn { character: ch, x: 0.0, y: 0.0, facing_left: false, at: FirstTicks::Leftover };
        let m = pawns::spawn_pawn(&mut h.w, at);
        pawns::bind_slot(&mut h.w, m, slot);
        m
    };
    let me = spawn(&mut h, 0);
    let enemy = spawn(&mut h, 1);
    h.w.fighter_mut(me).body.x = 120.0;
    let events = std::mem::take(&mut h.w.events);
    hud.observe(&h.w, &events, 1.0, 1.0);
    let me_id = h.w.fighter(me).id;
    assert_eq!(hud.pawns()[0], Some(me_id), "the player's place");
    assert_eq!(hud.actors[0], Some([0.0, -120.0, f64::from(h.w.fighter(me).body.y)]));
    assert_eq!(hud.item_player(me_id), Some(0));
    assert_eq!(hud.item_player(h.w.fighter(enemy).id), Some(1));
    let waves = PlayerMap::of(&hud.setup);
    assert_eq!(waves.fighter(&h.w, 0), Some(me));
    assert_eq!(waves.fighter(&h.w, 1), None, "the enemies' slot");
    assert_eq!((waves.index(&h.w, me), waves.index(&h.w, enemy)), (Some(0), Some(1)));
    let versus = PlayerMap::of(&setup(1, &[0, 1], &[false, true]));
    assert_eq!(versus.fighter(&h.w, 1), Some(h.fighter(1)));
    assert_eq!(versus.index(&h.w, h.fighter(1)), Some(1));
    assert_eq!(versus.index(&h.w, me), usize::try_from(me_id).ok(), "a pawn's id, as before");
}

/// A Waves run's World binds its player while it is made and the app clears those events before the first step:
/// the HUD still attaches the player at its place, with its damage on its readout and the scoreboard and its
/// abilities on the scoreboard's cooldowns, and the director's enemies on their slot (needs the dev store).
#[test]
fn a_waves_run_attaches_its_player_from_the_start() {
    use mvs_sim::setup::WavesVariant;
    use mvs_sim_trace::waves as run;
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    let cast = ["shaggy", "batman", "superman", "wonderwoman", "taz"].map(String::from).into();
    let ws = run::bot_setup(WavesVariant::Endless, "superman", 3, cast);
    let data = run::data_for(&store, &ws, "trainingroomsmall").expect("the data");
    let mut w = run::world(&data, &ws, 11).expect("the World");
    w.events.clear();
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut s = setup(MODE_WAVES, &[0, 1], &[false, true]);
    s.max_score = -1;
    let mut hud = Hud::new(&bundle, &text, &w, &s).expect("the HUD");
    let player = w.waves.as_ref().and_then(|r| r.player).expect("the player");
    let n = hud.players.len();
    let mut t = 0.0;
    let mut step = |w: &mut World, hud: &mut Hud| {
        run::step(w);
        let events = std::mem::take(&mut w.events);
        t += 1.0 / 60.0;
        hud.observe(w, &events, t, t);
    };
    for _ in 0..240 {
        step(&mut w, &mut hud);
    }
    assert_eq!(hud.pawns()[0], Some(w.fighter(player).id), "the player's place");
    assert!(hud.pawns()[n..].iter().any(Option::is_some), "an enemy attached");
    let (slot, cooldowns) = hud.scoreboard.slot_parts(0).expect("the player's slot");
    assert_eq!(cooldowns, abilities_of(&w, player, &hud.res).len());
    assert!(cooldowns > 0, "the player's abilities on the scoreboard");
    let own = &hud.huds[0].t;
    let cc = own.find_in(own.find("UI_IGv3_Cooldowns"), "cooldownContainer");
    assert_ne!(own.widget(cc).vis, crate::slate::Vis::Hidden, "the player's own cooldowns");
    // (set after the step: no hit moves it before the HUD reads it)
    w.fighter_mut(player).stats.damage = 37.0;
    hud.observe(&w, &[], t + 0.1, t + 0.1);
    let readout = &hud.huds[0].t;
    let digit = readout.find_in(readout.find("UI_IGv3_Percentage"), "digit1");
    assert_eq!(readout.widget(digit).text, "7", "the player's damage readout");
    let sb = &hud.scoreboard.t;
    let digit = sb.find_in(sb.find_in(slot, "UI_IGv3_Percentage"), "digit1");
    assert_eq!(sb.widget(digit).text, "7", "the player's scoreboard percentage");
}

#[test]
fn warning_layout() {
    let [a, b] = warning_pops("A", "B", [1.0, 0.0, 0.0, 1.0], [0.0; 4], None);
    assert_eq!((a.scale, a.location, a.lifetime), (2.25, [0.5, 0.2, 0.0], 3.0));
    assert_eq!((b.scale, b.location, b.lifetime, b.delay), (1.25, [0.5, 0.27, 0.0], 2.75, 0.25));
    assert_eq!(a.place, Place::Viewport);
    assert_eq!(b.team_color, None);
}

#[test]
fn stock_line() {
    assert_eq!(custom_text::stock_win_condition(0, 1), "Every player has 1 stock, last one standing wins");
    assert_eq!(custom_text::stock_win_condition(1, 3), "Every player has 3 stocks, last team standing wins");
}

#[test]
fn projection() {
    // view axes = world axes; a reversed-Z perspective with near 10 (clip z = near, clip w = view z)
    let id: mvs_view::M4 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    let mut p = [[0.0; 4]; 4];
    p[0][0] = 1.0;
    p[1][1] = 1.0;
    p[3][2] = 10.0;
    p[2][3] = 1.0;
    let cam = Camera { origin: [0.0, 0.0, -100.0], translated_world_to_view: id, view_to_clip: p };
    assert_eq!(project(&cam, [200.0, 100.0], [0.0, 0.0, 0.0]), Some([100.0, 50.0]));
    assert_eq!(project(&cam, [200.0, 100.0], [50.0, 50.0, 0.0]), Some([150.0, 25.0]));
    assert_eq!(project(&cam, [200.0, 100.0], [0.0, 0.0, -200.0]), None);

    // Fly past the fighter. Its tag must disappear as the camera crosses its plane.
    let single = split::Views::new(&cam, None, [200, 100]);
    assert!(single.for_player(0, [0., 0., 0.]).is_some());
    assert!(single.for_player(0, cam.origin).is_none());
    assert!(single.for_player(0, [0., 0., -200.]).is_none());

    // Both lenses see the same point during a close fight. Each tracked fighter's label must
    // remain in their own panel. A marker near only one fighter must never cross the cut.
    let views = split::Views::new(&cam, Some(&cam), [200, 100]);
    let at = [0.0; 3];
    let x = |k| project(views.for_player(k, at).unwrap(), [200., 100.], at).unwrap()[0];
    assert!((x(0) - 55.).abs() < 1e-6);
    assert!((x(1) - 145.).abs() < 1e-6);
    let right = Camera { origin: [200., 0., -100.], ..cam.clone() };
    let views = split::Views::new(&cam, Some(&right), [200, 100]);
    assert!(views.project([100., 0., 0.]).is_none());
    assert!((views.project([200., 0., 0.]).unwrap()[0] - 145.).abs() < 1e-6);
    assert!(views.project([0., 0., -200.]).is_none());
}

/// Finn's own texts from Game.locres: Speed Up x{n} with the boot and the focus colour, High Five!! at once, Going
/// Out Of Business! through the pawn's queue (needs the dev store).
#[test]
fn finn_pop_texts() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("finn"), player("shaggy")], ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let hud = Hud::new(&bundle, &text, &h.w, &setup(1, &[0, 1], &[false, false])).expect("the HUD");
    let pop = |kind, stacks| hud.pop_for(kind, stacks, None, 0, None).expect("a text");
    let (boots, q) = pop(PopKind::FinnBoots, 2.0);
    assert_eq!((boots.text.as_str(), q, boots.location), ("Speed Up x2", false, [0.0, 0.0, 300.0]));
    assert!(boots.icon_left.as_deref().is_some_and(|i| i.ends_with("Finn_Shop_Boot")));
    assert_eq!(boots.text_color, hud.broker(0).expect("a broker").focus);
    let (five, q) = pop(PopKind::FinnHighFive, 0.0);
    assert_eq!((five.text.as_str(), q, five.lifetime), ("High Five!!", false, 0.5));
    let (sale, q) = pop(PopKind::FinnSale, 0.0);
    assert_eq!((sale.text.as_str(), q, sale.lifetime), ("Going Out Of Business!", true, 1.0));
}

/// A custom Versus lobby's 2v1 (Teams, three players, team = slot % 2): the scoreboard has no slot for a fourth
/// player, and the countdown says 2 VS 1 (needs the dev store).
#[test]
fn two_v_one_scoreboard_and_countdown() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let player = |t: u8| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(t), ..MatchPlayer::default() };
    let ms = MatchSetup {
        players: vec![player(0), player(1), player(0)],
        team_style: TeamStyle::TwoVsTwo,
        ..MatchSetup::default()
    };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut hud = Hud::new(&bundle, &text, &h.w, &setup(2, &[0, 1, 0], &[false, true, true])).expect("the HUD");
    assert!((0..3).all(|i| hud.scoreboard.slot_parts(i).is_some()), "the three players' slots");
    assert!(hud.scoreboard.slot_parts(3).is_none(), "no fourth slot");
    let numbers = |hud: &Hud| {
        let c = hud.countdown.as_ref().expect("the countdown");
        ["VS_Number_Left", "VS_Number_Right"].map(|n| {
            let w = c.t.find_in(c.t.find(n), "MainText");
            c.t.widget(w).text.clone()
        })
    };
    assert_eq!(numbers(&hud), ["2", "1"]);
    // Both edges start covered. Only the top edge carries the small countdown.
    assert!(hud.countdown_covers_edge(false) && hud.countdown_covers_edge(true));
    hud.start_card(1.);
    hud.countdown.as_mut().unwrap().tick(3.5, false, &mut hud.sounds);
    assert!(hud.countdown_covers_edge(false));
    hud.countdown.as_mut().unwrap().tick(4., false, &mut hud.sounds);
    assert!(!hud.countdown_covers_edge(false) && hud.countdown_covers_edge(true));
    // A full 2v2 keeps all four slots and "2" on both sides.
    let ms = MatchSetup { players: vec![player(0), player(1), player(0), player(1)], ..ms };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let s = setup(2, &[0, 1, 0, 1], &[false, true, true, true]);
    let hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
    assert!((0..4).all(|i| hud.scoreboard.slot_parts(i).is_some()), "the four slots");
    assert_eq!(numbers(&hud), ["2", "2"]);
    // Big matches: a 4v3 and a 4v4 have a slot per player and each side's count; a Free For All of eight a slot
    // per player, and no team colour past the fourth team is the player's own.
    for teams in [&[0, 1, 0, 1, 0, 1, 0][..], &[0, 1, 0, 1, 0, 1, 0, 1]] {
        let ms = MatchSetup { players: teams.iter().map(|&t| player(t)).collect(), ..ms.clone() };
        let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
        let bots: Vec<bool> = (0..teams.len()).map(|i| i > 0).collect();
        let hud = Hud::new(&bundle, &text, &h.w, &setup(2, teams, &bots)).expect("the HUD");
        assert!((0..teams.len()).all(|i| hud.scoreboard.slot_parts(i).is_some()), "a slot per player");
        let left = teams.iter().filter(|&&t| t == 0).count().to_string();
        let right = teams.iter().filter(|&&t| t == 1).count().to_string();
        assert_eq!(numbers(&hud), [left, right]);
    }
    let ffa: Vec<u8> = (0..8).collect();
    let ms = MatchSetup {
        players: ffa.iter().map(|_| MatchPlayer { team: None, ..player(0) }).collect(),
        team_style: TeamStyle::FreeForAll,
        ..ms
    };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bots: Vec<bool> = (0..8).map(|i| i > 0).collect();
    let hud = Hud::new(&bundle, &text, &h.w, &setup(3, &ffa, &bots)).expect("the HUD");
    assert!((0..8).all(|i| hud.scoreboard.slot_parts(i).is_some()), "a slot per player");
    assert!(hud.team_colors.len() == 8 && hud.team_colors[1..].iter().all(|&c| c != hud.team_colors[0]));
}

/// Velma's GlassesOff blur: up only in an online match (IsPlayingOnline) for a live local Velma whose
/// GlassesOffCount is above 0 (GlassesOff @2764 / GlassesOn @3081; needs the dev store). No trace runs an online
/// Velma match.
#[test]
fn velma_glasses_off_gate() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("velma"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let up_as = |h: &mvs_sim_trace::harness::Harness, online: bool, me: usize| {
        let mut s = setup(1, &[0, 1], &[false, false]);
        s.online = online;
        s.me = me;
        s.players[0].character = Some("velma".to_owned());
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        hud.observe(&h.w, &[], 0.0, 0.0);
        hud.chars.iter().any(CharHud::glasses_off)
    };
    let up = |h: &mvs_sim_trace::harness::Harness, online: bool| up_as(h, online, 0);
    let v = h.fighter(0);
    assert!(!up(&h, true), "a count of 0: no blur");
    mvs_sim::chars::velma::state::velma_mut(&mut h.w, v).expect("a Velma").glasses_off_count = 1;
    assert!(up(&h, true), "online, a live Velma with the glasses off: the blur");
    assert!(!up_as(&h, true, 1), "another machine's Velma: no blur on this screen");
    assert!(!up(&h, false), "an offline match: no blur");
    h.w.fighter_mut(v).life.dead = 1.0;
    assert!(!up(&h, true), "a dead Velma: no blur");
}

/// The pops the HUD had no text for: Turn Attack, REFLECT PROJECTILES, Tom and Jerry's cheese, the Free For All
/// score texts (needs the dev store).
#[test]
fn perk_and_ffa_pop_texts() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("shaggy"), player("shaggy")], ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let hud = Hud::new(&bundle, &text, &h.w, &setup(1, &[0, 1], &[false, false])).expect("the HUD");
    let pop = |kind, stacks| hud.pop_for(kind, stacks, None, 0, None).expect("a text");
    let cases = [
        (PopKind::TurnAttack, 0.0, "Turn Attack", false, 1.0),
        (PopKind::ReflectProjectiles, 0.0, "REFLECT PROJECTILES", true, 1.0),
        (PopKind::TjCheese, 0.0, "+ Damage", true, 0.5),
        (PopKind::TjCheese, 2.0, "+2", true, 0.5),
        (PopKind::FfaRingout, 2.0, "+2 Knock Out!", true, 0.75),
        (PopKind::FfaAssist, 1.0, "+1 Assist!", true, 0.75),
        (PopKind::FfaRungout, 0.0, "-1 Rungout!", true, 0.75),
    ];
    for (kind, stacks, want, queued, lifetime) in cases {
        let (p, q) = pop(kind, stacks);
        assert_eq!((p.text.as_str(), q, p.lifetime), (want, queued, lifetime), "{kind:?}");
    }
    assert_eq!(hud.texts.enraged, "Enraged");
}

/// Arya's kill pie: its "Arya's Pie" from Game.locres at the pie's first sight, on the pie, and only once (needs
/// the dev store and the Rust baseline's arya-combat).
#[test]
fn a_kill_pie_pops_its_text_on_the_pie() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    // Start one step before the first pie appears, even when a new recording moves the ring-out.
    let Some(mut h) = mvs_sim_trace::harness::at_baseline_where("arya-combat", 0, |w| {
        w.fighter(w.players[0]).requests.spawn_requests.iter().any(|r| w.names.get("AryaKillPie_C") == Some(r.cls))
    }) else {
        return;
    };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut hud = Hud::new(&bundle, &text, &h.w, &setup(1, &[0, 1], &[false, false])).expect("the HUD");
    assert_eq!(hud.texts.arya_pie, "Arya's Pie");
    let pies = |hud: &Hud| -> Vec<(Place, u64)> {
        hud.pops.pops().iter().filter(|t| t.p.text == hud.texts.arya_pie).map(|t| (t.p.place.clone(), t.id)).collect()
    };
    hud.observe(&h.w, &[], 1.0, 1.0);
    assert!(pies(&hud).is_empty());
    h.step_recorded();
    let pie = |w: &World| {
        w.actors.actors.iter().find_map(|(_, a)| match &a.state {
            WorldActorState::KillPie(d) if !a.dead => Some([0.0, f64::from(-d.x), f64::from(d.y)]),
            _ => None,
        })
    };
    let at = pie(&h.w).expect("the pie after its spawn request");
    hud.observe(&h.w, &[], 1.1, 1.1);
    let made = pies(&hud);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].0, Place::Actor(at));
    h.step_recorded();
    hud.observe(&h.w, &[], 1.2, 1.2);
    let next = pies(&hud);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0], (Place::Actor(pie(&h.w).expect("the pie")), made[0].1));
}

/// LeBron's pass buff on a pawn: one "Pass Received" from Game.locres when it comes, none while it stays (needs
/// the dev store).
#[test]
fn a_pass_buff_pops_pass_received_once() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player("lebron"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut hud = Hud::new(&bundle, &text, &h.w, &setup(1, &[0, 1], &[false, false])).expect("the HUD");
    let pass = |hud: &Hud| hud.pops.pops().iter().filter(|t| t.p.text == hud.texts.pass_received).count();
    assert_eq!(hud.texts.pass_received, "Pass Received");
    hud.observe(&h.w, &[], 1.0, 1.0);
    assert_eq!(pass(&hud), 0);
    // (the buff on the second fighter: its class is LeBron's, bound for the match)
    let (f, cls) = (h.w.players[1], h.w.lit("Buff_BasketballPass_C"));
    mvs_sim::combat::buffs::spawn_buff(&mut h.w, f, cls, 20.0, Some(0), Some(f), true, None);
    hud.observe(&h.w, &[], 1.5, 1.5);
    assert_eq!(pass(&hud), 1);
    let p = hud.pops.pops().iter().find(|t| t.p.text == hud.texts.pass_received).expect("the pass text");
    assert_eq!((p.p.fighter, p.p.location, p.p.lifetime), (1, [0.0, 0.0, 250.0], 1.0));
    // still on: no second text
    hud.observe(&h.w, &[], 1.6, 1.6);
    assert_eq!(pass(&hud), 1);
}

/// The Lab's combo texts: each behind its toggle, a bot's hits left out, one widget per hit fighter given its
/// values again, placed by the hit fighter's PlayerIndex (needs the dev store).
#[test]
fn the_lab_combo_texts_follow_their_toggles() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    let player = |bot| MatchPlayer { character: Some("shaggy".to_owned()), bot, ..MatchPlayer::default() };
    let ms = MatchSetup { players: vec![player(false), player(true)], ..MatchSetup::default() };
    let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
    let w = &h.w;
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let mut hud = Hud::new(&bundle, &text, w, &setup(4, &[0, 1], &[false, true])).expect("the HUD");
    let id = |n: usize| w.fighter(w.players[n]).id;
    let hit = |victim: usize, by: usize, n: i32, d: f32| Event::ComboCounts {
        fighter: id(victim),
        juggler: id(by),
        juggle_count: n,
        juggle_damage: d,
        hitstun_count: n + 1,
        hitstun_damage: d + 1000.0,
    };
    let texts = |hud: &Hud| -> Vec<(String, [f64; 3])> {
        hud.pops.pops().iter().map(|t| (t.p.text.replace(['\r', '\n'], "|").replace("||", "|"), t.p.location)).collect()
    };
    // outside the Lab, and with both toggles off: none
    hud.observe(w, &[hit(1, 0, 1, 5.0)], 1.0, 1.0);
    hud.set_lab_combos(Some(LabCombos { juggle: false, hitstun: false, slot_of: vec![0, 1] }));
    hud.observe(w, &[hit(1, 0, 1, 5.0)], 1.0, 1.0);
    assert!(texts(&hud).is_empty());
    // the juggle text alone
    hud.set_lab_combos(Some(LabCombos { juggle: true, hitstun: false, slot_of: vec![0, 1] }));
    hud.observe(w, &[hit(1, 0, 1, 5.0)], 1.0, 1.0);
    assert_eq!(texts(&hud), [("Air Juggle x1|Combo Damage: 5".to_owned(), [0.7, 0.2, 0.0])]);
    // both: the juggle widget given its new values, the hitstun one below it; the bot's hit shows nothing
    hud.set_lab_combos(Some(LabCombos { juggle: true, hitstun: true, slot_of: vec![0, 1] }));
    hud.observe(w, &[hit(1, 0, 2, 1234.0), hit(0, 1, 1, 5.0)], 1.5, 1.5);
    assert_eq!(
        texts(&hud),
        [
            ("Air Juggle x2|Combo Damage: 1,234".to_owned(), [0.7, 0.2, 0.0]),
            ("Hitstun Combo x3|Combo Damage: 2,234".to_owned(), [0.7, 0.3, 0.0]),
        ]
    );
    // the hitstun text alone, at the first fighter's place by its slot
    hud.set_lab_combos(Some(LabCombos { juggle: false, hitstun: true, slot_of: vec![1, 0] }));
    hud.observe(w, &[hit(1, 0, 3, 7.0)], 2.0, 2.0);
    assert_eq!(texts(&hud)[1], ("Hitstun Combo x4|Combo Damage: 1,007".to_owned(), [0.3, 0.2, 0.0]));
    assert!(hud.pops.pops().iter().all(|t| t.p.place == Place::Viewport && t.p.lifetime == 1.5));
}

/// A custom Versus lobby's match of 3 or 4 teams (the team pools, two lives a team): a slot per player, no pips, each
/// member's badge with the team's lives, a team out faded, the countdown's counts of every team and the pools' win
/// line, the match point naming the team, and the teams' colours (my team the ally's, the others the opponent
/// palettes in team order; needs the dev store).
#[test]
fn more_teams_scoreboard_and_countdown() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let bundle = Bundle::load(&store, "hud").expect("the hud bundle");
    let text = GameText::load(&store).expect("the game text");
    let player = |t: u8| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(t), ..MatchPlayer::default() };
    let numbers = |hud: &Hud| {
        let c = hud.countdown.as_ref().expect("the countdown");
        ["VS_Number_Left", "VS_Number_Right"].map(|n| {
            let w = c.t.find_in(c.t.find(n), "MainText");
            c.t.widget(w).text.clone()
        })
    };
    for (count, teams) in [(3u8, &[0, 1, 2, 0, 1, 2][..]), (4, &[0, 1, 2, 3, 0, 1, 2, 3])] {
        let ms = MatchSetup {
            players: teams.iter().map(|&t| player(t)).collect(),
            team_style: TeamStyle::TwoVsTwo,
            teams: Some(count),
            rules: Some(Rules { knockouts_to_win: 2.0, duration: 0.0, stocks: false }),
            ..MatchSetup::default()
        };
        let Some(h) = mvs_sim_trace::harness::fresh(&ms, 1) else { return };
        let bots: Vec<bool> = (0..teams.len()).map(|i| i > 0).collect();
        let mut s = setup(2, teams, &bots);
        s.teams = count;
        let mut hud = Hud::new(&bundle, &text, &h.w, &s).expect("the HUD");
        let sb = &hud.scoreboard;
        assert!((0..teams.len()).all(|i| sb.slot_parts(i).is_some()), "a slot per player");
        assert!(!sb.pips_shown(), "no pip rows");
        assert!((0..teams.len()).all(|i| sb.slot_badge(i) == Some(("2".to_owned(), true, 1.0))), "two lives each");
        assert_eq!(numbers(&hud), ["", ""].map(str::to_owned));
        let c = hud.countdown.as_ref().expect("the countdown");
        let want = if count == 3 { "2 VS 2 VS 2" } else { "2 VS 2 VS 2 VS 2" };
        assert_eq!(c.t.widget(c.t.find("VS_Text")).text.to_uppercase(), want);
        let win = &c.t.widget(c.t.find("WinCondition")).text;
        assert!(win.starts_with("EACH TEAM HAS 2 LIVES"), "{win}");
        // Past four players the counts stand on plates of the teams' colours, VS_Text hidden.
        assert_eq!(c.t.widget(c.t.find("VS_Text")).vis, crate::slate::Vis::Hidden);
        for k in 0..usize::from(count) {
            let back = c.t.find(&format!("TeamPlateBack{k}"));
            assert_eq!(c.t.widget(back).color, hud.team_colors[k], "team {k}'s plate");
            assert_eq!(c.t.widget(c.t.find(&format!("TeamPlateCount{k}"))).text, "2");
        }
        // Team 1 loses a life; team 2's pool empties: out, its members faded.
        let ev = [Event::TeamScore { team: 1, score: 1.0, is_leader: false, tied: false }];
        hud.observe(&h.w, &ev, 1.0, 1.0);
        let ev = [Event::TeamScore { team: 2, score: 0.0, is_leader: false, tied: false }];
        hud.observe(&h.w, &ev, 1.1, 1.1);
        for (i, &t) in teams.iter().enumerate() {
            let (lives, opacity) = match t {
                1 => ("1", 1.0),
                2 => ("0", fixed::OUT_OPACITY),
                _ => ("2", 1.0),
            };
            assert_eq!(hud.scoreboard.slot_badge(i), Some((lives.to_owned(), true, opacity)), "player {i}");
        }
        // The colours: one a team, the team index's.
        assert_eq!(
            (0..count).map(|t| team_palette(&s, t)).collect::<Vec<_>>(),
            (0..usize::from(count)).collect::<Vec<_>>()
        );
        s.me = 2;
        // (whoever looks: a team keeps its lobby column's colour)
        assert_eq!(
            (0..count).map(|t| team_palette(&s, t)).collect::<Vec<_>>(),
            (0..usize::from(count)).collect::<Vec<_>>()
        );
    }
    // Two teams keep their pips, and the two-team colours.
    let s = setup(2, &[0, 1, 0, 1], &[false, true, true, true]);
    assert_eq!(team_palette(&s, 1), 1);
}
