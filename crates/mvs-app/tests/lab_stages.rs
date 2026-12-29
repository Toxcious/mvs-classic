//! A private stage selection, isolated because the game activates its library once per process.

use mvs_app::highlight::keep::Kept;
use mvs_app::lab_setup::{BotPool, LabInputs, LabRoll, first_config, lab_first_setup, lab_setup};
use mvs_app::match_lab::{LabControl, LabEffect, LabState, config_to_world};
use mvs_sim::ai::bt::{BtBot, LAB_BOTS};
use mvs_sim::input::NO_INPUT;
use mvs_sim::state::hash_of;
use mvs_sim::{InputState, World};
use mvs_stage::package;
use mvs_ui::menu::MenuView;
use mvs_ui::menu::screens::stage_select::places::{Board, Picked};
use mvs_ui::menu::training_config::LabSession;
use std::sync::Arc;

const COPY: &str = "map_stage_moonbridge_copy";
const YARD: &str = "map_stage_switchyard";

fn library() {
    let dir = std::env::temp_dir().join(format!(
        "mvs-lab-stages-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let copy = package::editable_copy(&dir, "moonbridge_copy").unwrap();
    let yard = dir.join("yard");
    mvs_stage::logic::make_switchyard(&yard, "switchyard", "Switchyard").unwrap();
    let hall = dir.join("hall");
    package::landing(&hall, "hall", "Hall").unwrap();
    let mut layout = package::load(&hall).unwrap().layout;
    layout.base = "m008".into();
    std::fs::write(hall.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
    let stages = vec![
        package::included().clone(),
        package::load(&copy).unwrap(),
        package::load(&yard).unwrap(),
        package::load(&hall).unwrap(),
    ];
    package::activate(stages, vec!["map_stage_off".into()]).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

fn step(state: &mut Kept, recorded: Option<[InputState; 2]>) -> [InputState; 2] {
    state.world.events.clear();
    let mut inputs = [NO_INPUT; 2];
    mvs_app::replay::play::think(&mut state.world, &mut state.bots, &mut inputs, false);
    state.world.step(&recorded.unwrap_or(inputs));
    state.tick += 1;
    inputs
}

#[test]
fn lab_stages_keep_the_selected_copy_and_restart_scripted_hazards_with_a_bot() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store, skipping Lab stages");
        return;
    };
    if store.version("ui").is_none() || store.version(mvs_data::KIND).is_none() {
        eprintln!("no menu or game data, skipping Lab stages");
        return;
    }
    library();
    let bundle = Arc::new(mvs_ui::Bundle::load(&store, "menu").unwrap());
    let view = MenuView::new(bundle, Arc::default(), [1600, 900]);
    let maps: Vec<_> = view.multiplayer_maps().iter().filter_map(|m| view.map(m)).collect();
    let mut board = Board::new(&maps, &[COPY.into()], false, &|m| m.stage.is_some());
    assert!(board.find("map_stage_off").is_none());
    assert_ne!(board.find(COPY).unwrap().0, board.find("map_custom_moonbridge").unwrap().0);
    assert_eq!(board.place().unwrap().variant().stage, COPY, "independent weather key");
    assert_eq!(board.pick(0.), Picked::One(COPY.into()));
    assert!(board.find(YARD).is_some());

    let mut settings = mvs_settings::Settings::default();
    // The old Hall took rain. The indoor replacement still accepts the chosen time.
    use mvs_protocol::weather::{SkyPick, TimePick, Weather};
    let rain = Weather::new(TimePick::Night, SkyPick::Rain);
    settings.weather.set("map_stage_hall", rain);
    let kind = mvs_app::app::MatchKind::Lab { carry: None };
    let weather = mvs_app::weather::pick_of(&kind, &settings.weather, "map_stage_hall");
    assert_eq!(weather, Weather::new(TimePick::Night, SkyPick::Default));
    assert_eq!(settings.weather.of("map_stage_hall"), rain);
    let fighters = indexmap::IndexMap::new();
    let mut rng = || 0.5;
    let mut inputs = LabInputs {
        settings: &settings,
        fighters: &fighters,
        pool: &BotPool::default(),
        random: &mut rng,
        first: [Some("shaggy".into()), Some("shaggy".into())],
    };
    let setup = lab_first_setup(&mut inputs, false, None);
    let mut lab = LabState::new(first_config(&fighters, &settings, &setup, "Me", true), None);
    lab.config.selected_map = COPY.into();
    lab.config.players.swap(1, 3);
    lab.config.instant_cooldowns = true;
    lab.set_analysis(true);
    for hazards in [false, true] {
        let mut control = LabControl::new(String::new(), LabRoll::default());
        control.set_pause(&lab, true, &mut inputs);
        let mut next = lab.config.clone();
        next.selected_map = YARD.into();
        next.allow_hazards = hazards;
        lab.request_config_update(next);
        let (config, roll) = control.map_ahead(&lab, &mut inputs).expect("a new stage or hazard setting");
        let setup = lab_setup(&mut inputs, &config, &roll);
        assert_eq!(control.set_pause(&lab, false, &mut inputs), [LabEffect::Paused(false), LabEffect::MapLoad(roll)]);
        assert!(lab.analysis_on() && setup.players[1].bot);
        let layout = mvs_stage::layout_of_map(&config.selected_map).unwrap();
        let mut data = mvs_data::GameData::load(&store, &["shaggy"], &layout.base).unwrap();
        mvs_stage::apply(&mut data, &layout, &|_| None).unwrap();
        let mut world = World::new(Arc::new(data), 17, &setup).unwrap();
        config_to_world(&mut world, &config);
        let initial = hash_of(&world.stage_logic);
        let trees = Arc::new(world.data.bot_trees.clone());
        world.bot_trees = Some(trees.clone());
        let bot = BtBot::lab_bot(12345, &trees, &LAB_BOTS[0]);
        let mut live = Kept { tick: 0, world, bots: vec![None, Some(bot)] };
        for _ in 0..330 {
            step(&mut live, None);
        }
        // Analysis Mode replays recorded inputs on a copy, including its own controller.
        let mut review = live.clone();
        for _ in 0..30 {
            let recorded = step(&mut live, None);
            step(&mut review, Some(recorded));
            assert_eq!(hash_of(&review.world), hash_of(&live.world));
        }
        let logic = live.world.stage_logic().unwrap();
        assert_eq!(logic.fault, None);
        assert_eq!(logic.signals.contains(&4), hazards, "Switchyard's sweep at tick 360");
        assert_eq!(logic.objects[4].active, hazards);
        mvs_sim::world::reset::reset(&mut live.world);
        config_to_world(&mut live.world, &config);
        live.bots[1].as_mut().unwrap().respawned();
        assert_eq!(hash_of(&live.world.stage_logic), initial);
        assert_eq!(review.world.stage_logic().unwrap().tick, 360);
        assert!(live.world.fighter(live.world.players[1]).abilities.instant_cooldowns);
        step(&mut live, None);
        assert_eq!(live.world.stage_logic().unwrap().tick, 1);
    }
}
