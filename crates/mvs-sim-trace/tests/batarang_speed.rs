//! Batman_Attack_N_Montage launches Item_BatarangV2. Its creator can collect it on contact.

use mvs_sim::InputState;
use mvs_sim::actors::ActorRef;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::fighter::common::{actor_def, def_is_projectile};
use mvs_sim::fighter::control::has_ability_resources;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim_trace::harness;

#[test]
fn room_physics_scale_a_flying_items_step_without_speeding_up_its_age() {
    fn flight(percent: u16) -> Option<(f32, i32)> {
        let player = |team| MatchPlayer { character: Some("batman".into()), team: Some(team), ..Default::default() };
        let setup = MatchSetup {
            players: vec![player(0), player(1)],
            physics: mvs_mutators::Physics { projectile_speed: percent, ..Default::default() },
            ..Default::default()
        };
        let mut h = harness::fresh(&setup, 1)?;
        for _ in 0..90 {
            h.step(&[NO_INPUT; 2]);
        }
        let cls = h.w.lit("Item_BatarangV2_C");
        h.step(&[InputState { attack: true, ..NO_INPUT }, NO_INPUT]);
        for _ in 0..90 {
            let flying =
                h.w.actors.items.iter().find(|(_, i)| i.cls == cls && i.flying).map(|(id, i)| (id, i.x, i.age));
            if let Some((id, x, age)) = flying {
                h.step(&[NO_INPUT; 2]);
                let item = h.w.actors.items.get(id).unwrap();
                return Some(((item.x - x).abs(), item.age - age));
            }
            h.step(&[NO_INPUT; 2]);
        }
        panic!("no flying batarang");
    }
    let (Some((normal, age)), Some((fast, next))) = (flight(100), flight(200)) else { return };
    assert!(normal > 0.0 && fast > normal * 1.8);
    assert_eq!((age, next), (1, 1));
}

#[test]
fn the_projectile_speed_perk_scales_the_batarangs_launch_and_limit() {
    let batman = |team, perks| MatchPlayer {
        character: Some("batman".into()),
        team: Some(team),
        perks,
        ..MatchPlayer::default()
    };
    let players = vec![batman(0, vec![]), batman(1, vec!["Perk_General_ProjectileSpeed_Small".into()])];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
    for _ in 0..90 {
        h.step(&[NO_INPUT; 2]);
    }
    let cls = h.w.lit("Item_BatarangV2_C");
    assert!(actor_def(&h.w, ActorRef::Fighter(h.fighter(0)), cls).is_some_and(def_is_projectile));

    // Both Batmen tap neutral attack. Only the second owns the perk.
    h.step(&[InputState { attack: true, ..NO_INPUT }; 2]);
    for _ in 0..90 {
        if h.w.actors.items.iter().any(|(_, i)| i.cls == cls) {
            break;
        }
        h.step(&[NO_INPUT; 2]);
    }
    for (n, initial, limit) in [(0, 2100.0, 3000.0), (1, 2310.0, 3300.0)] {
        let owner = h.fighter(n);
        let (_, i) = h.w.actors.items.iter().find(|(_, i)| i.cls == cls && i.owner == Some(owner)).expect("a throw");
        let ItemExt::Batarang(b) = &i.ext else { panic!("a Batarang") };
        assert_eq!((b.initial_speed, i.vx.abs(), i.max_speed), (initial, initial, limit), "player {n}");
    }
}

#[test]
fn batman_can_collect_a_batarang_only_after_reindog_releases_him_in_range() {
    let player =
        |key: &str, team| MatchPlayer { character: Some(key.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player("batman", 0), player("taz", 1), player("creature", 0), player("superman", 1)],
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_800_904, "m011") else { return };
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    let batman = h.fighter(0);
    let start = h.w.clone();
    // Guide the Batarang into the floor. Reindog pulls Batman across it, stopping inside PickupArea or beyond it.
    for (walk_until, inside) in [(84, true), (90, false)] {
        h.w.clone_from(&start);
        let mut crossed = false;
        for t in 0..330 {
            let mut input = [NO_INPUT; 4];
            input[0].attack = t < 4;
            if (24..=44).contains(&t) {
                input[0].y = -1.0;
            }
            input[2].special = t == 6 || t == 164;
            if (35..=walk_until).contains(&t) {
                input[2].x = 1.0;
            }
            h.step(&input);
            let f = h.w.fighter(batman);
            if f.moves.pull.is_some() {
                let (i, b) =
                    h.w.actors
                        .items
                        .iter()
                        .find_map(|(_, i)| match &i.ext {
                            ItemExt::Batarang(b) if !i.dead => Some((i, b)),
                            _ => None,
                        })
                        .expect("no collection during a pull");
                assert!(b.idle && !b.in_ret && !b.in_area);
                crossed |= (f.body.x - i.pickup_x(i.def(&h.w.data))).abs() < 30.0;
            }
        }
        assert!(crossed && h.w.fighter(batman).moves.pull.is_none());
        assert_eq!(has_ability_resources(&h.w, batman, 0), inside, "walk through tick {walk_until}");
    }
}
