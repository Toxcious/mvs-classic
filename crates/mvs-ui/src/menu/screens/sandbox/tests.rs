//! Offline editor input ownership, safe recovery, and navigation on a bound Lab roster.
use super::*;
use mvs_sim::setup::{MatchPlayer, MatchSetup};

#[test]
fn reset_escapes_placement_and_typing() {
    let mut menu = SandboxMenu { open: true, ..Default::default() };
    menu.build.active = true;
    menu.build.can_undo = true;
    menu.display.hide_hud = true;
    menu.display.shapes.fill(true);
    menu.placing = true;
    menu.pending.push([0.75, 0.25]);
    menu.placing_command = Some(Command::Spawn(sim::Spawn::default()));
    menu.typing = Some(String::new());
    assert_eq!(menu.input(Input::Reset), Some(Action::Reset));
    menu.reset_editor();
    assert_eq!(menu.display, Display::default());
    assert!(menu.build.snap && !menu.build.active && !menu.build.can_undo);
    assert!(menu.placement_command().is_none() && menu.typing.is_none() && !menu.placing);
    assert!(menu.pending.is_empty());
    menu.open = false;
    assert_eq!(menu.request_exit(), Some(Action::Exit));
    menu.training.tracks[0] = 45;
    assert_eq!(menu.request_exit(), None);
    assert!(menu.open && menu.leave_prompt);
    menu.input(Input::Back);
    assert!(menu.open && !menu.leave_prompt);
    assert!(menu.request_exit().is_none());
    menu.input(Input::Toggle);
    assert!(!menu.open && !menu.leave_prompt);
}

#[test]
fn starting_a_drill_leaves_the_paused_editor_and_returns_to_the_track() {
    for command in [Train::Record(2), Train::Play(2, Target::Me), Train::Team(2, Target::Allies)] {
        let mut menu = SandboxMenu { open: true, frozen: true, ..Default::default() };
        assert!(!menu.start_drill(Train::Save(0)));
        assert!(menu.open && menu.frozen);
        assert!(menu.start_drill(command));
        assert!(!menu.open && !menu.frozen);
        assert_eq!((menu.page, menu.tabs[5], menu.draft.track), (5, 1, 2));
    }
}

#[test]
fn digits_never_send_nonfinite_or_out_of_range_edits() {
    let mut menu = SandboxMenu { open: true, focus: 0, ..Default::default() };
    menu.number(words::GRAVITY, 1., controls::Scale::Times(-10., 10.), controls::Number::Set(sim::Setting::Gravity));
    for input in ["9999999999999999", "-", "10.01", "--1", "."] {
        for c in input.chars() {
            assert_eq!(menu.input(Input::Text(c)), None);
        }
        assert_eq!(menu.input(Input::Accept), None);
        assert!(menu.typing.is_none());
    }
    for c in "-3.5".chars() {
        menu.input(Input::Text(c));
    }
    assert_eq!(menu.input(Input::Accept), Some(Action::Sim(Command::Set(Target::Me, sim::Setting::Gravity(-3.5)))));
    menu.input(Input::Text('5'));
    menu.input(Input::Back);
    assert!(menu.typing.is_none() && menu.open);
}

#[test]
fn holding_a_direction_does_not_toggle_a_switch_twice() {
    let mut menu = SandboxMenu { open: true, focus: 0, ..Default::default() };
    menu.check(words::FREEZE, true, Edit::App(Action::Freeze));
    assert_eq!(menu.input(Input::Right), None);
    assert_eq!(menu.input(Input::Left), Some(Action::Freeze));
    assert_eq!(menu.input(Input::Accept), Some(Action::Freeze));
}

fn lab_world(second_is_bot: bool) -> Option<(World, [(String, String); 2])> {
    let path = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&path) else {
        eprintln!("no store at {}: skipped", path.display());
        return None;
    };
    let fighters = ["shaggy", "batman"];
    let data = mvs_data::GameData::load(&store, &fighters, "trainingroomsmall").unwrap();
    let players = fighters
        .into_iter()
        .enumerate()
        .map(|(i, name)| MatchPlayer {
            character: Some(name.into()),
            bot: i == 1 && second_is_bot,
            ..Default::default()
        })
        .collect();
    let mut w = World::new(std::sync::Arc::new(data), 7, &MatchSetup { players, ..Default::default() }).unwrap();
    sim::enable(&mut w);
    Some((w, fighters.map(|id| (id.to_owned(), id.to_owned()))))
}

#[test]
fn the_checkpoint_picker_sends_its_selection_before_save_or_load() {
    let Some((w, roster)) = lab_world(true) else { return };
    let mut menu = SandboxMenu { open: true, ..Default::default() };
    menu.set_page(5, 0);
    menu.training.checkpoints = [true, true, false, false];
    menu.training.checkpoint = 1;
    menu.refresh(&w, &roster);
    menu.input(Input::Down);
    assert_eq!(menu.input(Input::Left), Some(Action::Train(Train::SelectCheckpoint(0))));
    menu.training.checkpoint = 0;
    menu.refresh(&w, &roster);
    menu.input(Input::Down);
    assert_eq!(menu.input(Input::Accept), Some(Action::Train(Train::OnKo(true))));
}

#[test]
fn guest_keeps_input_while_the_editor_can_still_adjust_damage() {
    let Some((w, roster)) = lab_world(false) else { return };
    let mut menu = SandboxMenu { open: true, target: Target::One(1), ..Default::default() };
    menu.training.tracks[0] = 60;
    for (page, tab) in [(1, 0), (5, 1), (5, 2)] {
        menu.set_page(page, tab);
        menu.refresh(&w, &roster);
        for control in &menu.controls {
            if let Control::Buttons(edits) = control {
                assert!(!edits.iter().any(|e| matches!(
                    e,
                    Edit::App(
                        Action::Sim(Command::Behavior(..))
                            | Action::Train(
                                Train::Possess(..) | Train::Play(..) | Train::Team(..) | Train::RandomDi(..)
                            )
                    )
                )));
            }
        }
        if page == 1 {
            assert!(matches!(&menu.rows[0], Row::Hero { tag, .. } if tag == "P2  /  Guest"));
            menu.focus =
                menu.rows.iter().position(|row| matches!(row, Row::Step(name, _) if name == words::DAMAGE)).unwrap();
            assert!(matches!(menu.input(Input::Right), Some(Action::Sim(Command::Damage(Target::One(1), _)))));
        } else {
            assert!(menu.rows.iter().any(|r| matches!(r, Row::Text(text) if text == words::drill::GUEST)));
        }
    }
}

#[test]
fn removing_a_mixed_bot_group_counts_only_extra_bots() {
    let Some((mut w, roster)) = lab_world(true) else { return };
    let original = w.players[1];
    sim::apply(&mut w, &Command::Spawn(sim::Spawn { count: 2, ..Default::default() })).unwrap();
    let mut menu = SandboxMenu { open: true, target: Target::One(1), ..Default::default() };
    menu.set_page(1, 0);
    menu.refresh(&w, &roster);
    assert!(menu.remove_bot(&w).is_none());
    assert!(matches!(&menu.rows[0], Row::Hero { tag, .. } if tag == &words::fighter_tag(1, false, false)));

    menu.target = Target::One(2);
    menu.refresh(&w, &roster);
    assert!(matches!(&menu.rows[0], Row::Hero { tag, .. } if tag == &words::fighter_tag(2, false, true)));
    assert!(menu.remove_bot(&w).is_some());
    assert_eq!(words::feedback::success(&w, &Command::Remove(menu.target)).as_deref(), Some("Removed 1 extra bot"));

    menu.set_page(0, 0);
    menu.target = Target::Bots;
    menu.refresh(&w, &roster);
    assert_eq!(sim::targets(&w, menu.target).len(), 3);
    let Some((label, Edit::App(Action::Sim(remove)))) = menu.remove_bot(&w) else { panic!() };
    assert_eq!(label, "Remove 2 extra bots");
    assert!(menu.rows.iter().any(|r| matches!(r, Row::Buttons(labels, _) if labels.contains(&label))));
    assert_eq!(remove, Command::Remove(Target::Bots));
    assert_eq!(words::feedback::success(&w, &remove).as_deref(), Some("Removed 2 extra bots"));

    sim::apply(&mut w, &remove).unwrap();
    menu.refresh(&w, &roster);
    assert_eq!(sim::targets(&w, menu.target), [original]);
    assert!(menu.remove_bot(&w).is_none());
    assert!(words::feedback::success(&w, &remove).is_none());
}

#[test]
fn missing_spawn_source_and_an_empty_team_have_distinct_controls() {
    let Some((mut w, roster)) = lab_world(true) else { return };
    let mut menu = SandboxMenu { open: true, target: Target::Allies, ..Default::default() };
    menu.draft.bot = roster.len();
    menu.set_page(0, 0);
    menu.refresh(&w, &roster);
    menu.focus = menu.rows.iter().position(|row| matches!(row, Row::Buttons(_, true))).unwrap();
    assert_eq!(menu.input(Input::Accept), Some(Action::SpawnBlocked(Some(words::drill::NO_TARGET))));

    let bot = sim::Spawn { side: sim::Side::Team(3), ..Default::default() };
    sim::apply(&mut w, &Command::Spawn(bot)).unwrap();
    menu.set_page(1, 0);
    menu.target = Target::Team(3);
    menu.refresh(&w, &roster);
    sim::apply(&mut w, &Command::Remove(menu.target)).unwrap();
    menu.refresh(&w, &roster);
    menu.input(Input::Accept);
    let selected = menu.dropdown.unwrap().cursor;
    for _ in 0..selected {
        menu.input(Input::Up);
    }
    menu.input(Input::Accept);
    assert_eq!(menu.target, Target::Me);
}

#[test]
fn effect_sections_keep_their_own_targets_across_headings() {
    let Some((w, roster)) = lab_world(true) else { return };
    let mut menu = SandboxMenu { open: true, ..Default::default() };
    menu.set_page(2, 0);
    menu.refresh(&w, &roster);
    let grids: Vec<_> = menu
        .rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match row {
            Row::Grid(items, _) => Some((i, items.len())),
            _ => None,
        })
        .collect();
    let [(debuffs, 8), (defense, 7), (boosts, 4)] = grids[..] else { panic!() };
    menu.focus = debuffs;
    menu.index = 7;
    assert_eq!(menu.input(Input::Down), None);
    assert_eq!((menu.focus, menu.index), (defense, 1));
    assert!(matches!(menu.input(Input::Accept), Some(Action::Sim(Command::Effect(_, e))) if e.key == "grey"));
    // The right column leads into the single tile on the last line, then into the next group.
    for _ in 0..3 {
        assert_eq!(menu.input(Input::Down), None);
    }
    assert_eq!((menu.focus, menu.index), (defense, 6));
    assert_eq!(menu.input(Input::Down), None);
    assert_eq!((menu.focus, menu.index), (boosts, 0));
    assert_eq!(menu.input(Input::Up), None);
    assert_eq!((menu.focus, menu.index), (defense, 6));
    let point = (94..810)
        .map(|y| [730., y as f32])
        .find(|&p| paint::hit(&menu, menu.size, p) == Some(paint::Hit::Row(defense, 0)))
        .unwrap();
    assert!(matches!(menu.input(Input::Click(point)), Some(Action::Sim(Command::Effect(_, e))) if e.key == "armor"));

    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let bundle = crate::Bundle::load(&store, "menu").unwrap();
    let text = crate::GameText::load(&store).unwrap();
    menu.prepare_display(&bundle, &text, [[0; 3]; 6]);
    menu.set_page(2, 1);
    menu.refresh(&w, &roster);
    let mut groups = Vec::new();
    for (row, entries) in menu.rows.iter().enumerate() {
        let Row::Grid(items, _) = entries else { continue };
        assert!(matches!(&menu.rows[row - 1], Row::Heading(title) if !title.is_empty()));
        let group = |id: &str| menu.display_labels.perks.get(id).copied().unwrap_or(4);
        let category = group(&items[0].1);
        groups.push(category);
        for (i, (_, key)) in items.iter().enumerate() {
            assert_eq!(group(key), category);
            let tile = menu.effect_tile(row, i).unwrap();
            assert!(matches!(&tile.toggle, Command::Perk(_, perk) if &perk.key == key));
        }
    }
    assert_eq!(groups, [3, 0, 1, 2, 4]);
    assert_eq!(menu.effect_tiles.len(), sim::effects::perk_keys(&w).len());
}

#[test]
fn match_rules_edit_the_fork_and_keep_the_wheel_pool_nonempty() {
    use crate::menu::custom_text as text;

    let Some((mut w, roster)) = lab_world(true) else { return };
    let mut menu = SandboxMenu { open: true, ..Default::default() };
    let press = |menu: &mut SandboxMenu, w: &mut World, label: &str, input| {
        menu.refresh(w, &roster);
        menu.focus = menu
            .rows
            .iter()
            .position(|r| matches!(r, Row::Pick(name, _) | Row::Toggle(name, ..) if name == label))
            .unwrap_or_else(|| panic!("missing match setting {label}"));
        menu.index = 0;
        if let Some(Action::Sim(cmd)) = menu.input(input) {
            sim::apply(w, &cmd).unwrap();
        }
    };
    menu.set_page(3, 0);
    press(&mut menu, &mut w, text::PARRY, Input::Accept);
    press(&mut menu, &mut w, text::DODGE_METER, Input::Right);
    press(&mut menu, &mut w, text::DODGES, Input::Right);
    assert!(w.setup.parry);
    assert_eq!(w.setup.dodge.count, 16);

    menu.set_page(3, 2);
    let mutators = &mvs_protocol::lobby_rules::LOBBY_MUTATORS;
    assert_eq!(mutators[1], sim::mutators::SILLY);
    assert!(mutators[2..].iter().all(|&key| sim::mutators::keys().any(|k| k == key)));
    press(&mut menu, &mut w, text::KO_ZOOM, Input::Accept);
    assert_eq!(w.setup.ko_zoom, mvs_sim::setup::KoZoomRule::EveryKo);
    assert!(w.setup.parry && w.setup.dodge.count == 16);
    press(&mut menu, &mut w, words::sections::AUTO_SPIN, Input::Accept);
    press(&mut menu, &mut w, text::WHEEL_TIME, Input::Right);
    let wheel = sim::mutators::options(&w);
    assert!(wheel.on && wheel.seconds == 30);

    let all = mvs_mutators::ALL;
    press(&mut menu, &mut w, &words::sections::show_pool(all.len()), Input::Accept);
    let only_first = sim::mutators::WheelOptions { off: ((1u64 << all.len()) - 1) & !1, ..wheel };
    sim::apply(&mut w, &Command::Wheel(only_first)).unwrap();
    let label = |i: usize| words::sections::pool_entry(text::wheel_name(all[i].key), text::tier_name(all[i].tier));
    press(&mut menu, &mut w, &label(0), Input::Accept);
    assert_eq!(sim::mutators::options(&w), only_first);
    press(&mut menu, &mut w, &label(1), Input::Accept);
    press(&mut menu, &mut w, &label(0), Input::Accept);
    assert_eq!(sim::mutators::options(&w).off, only_first.off ^ 3);
}

#[test]
fn stage_markers_commit_together_and_every_page_is_reachable() {
    let Some((w, roster)) = lab_world(true) else { return };
    let mut menu = SandboxMenu { open: true, ..Default::default() };
    let press = |m: &mut SandboxMenu, input| {
        let action = m.input(input);
        m.refresh(&w, &roster);
        action
    };
    menu.set_page(1, 0);
    menu.refresh(&w, &roster);
    let target = menu.target;
    press(&mut menu, Input::Pad(true));
    press(&mut menu, Input::Accept);
    assert!(menu.dropdown.is_some());
    press(&mut menu, Input::Down);
    assert_eq!(menu.target, target);
    press(&mut menu, Input::Accept);
    assert!(menu.dropdown.is_none() && menu.target == Target::One(1));
    // Both former arrow zones now open the same list. Cancel leaves the selection alone.
    for x in [690., 1260.] {
        press(&mut menu, Input::Click([x, 155.]));
        assert!(menu.dropdown.is_some() && menu.target == Target::One(1));
        press(&mut menu, Input::Back);
    }
    press(&mut menu, Input::Pad(false));
    press(&mut menu, Input::Click([930., 155.]));
    press(&mut menu, Input::Click([930., 250.]));
    assert!(menu.dropdown.is_none() && menu.target == target);
    press(&mut menu, Input::Subtab(-1));
    assert_eq!(menu.tabs[1], 2);
    press(&mut menu, Input::Subtab(1));
    assert_eq!(menu.tabs[1], 0);
    // Activating a status is one press. Focus, changing tabs and scrolling never apply it.
    menu.set_page(2, 0);
    menu.refresh(&w, &roster);
    let status_grid = menu.rows.iter().position(|row| matches!(row, Row::Grid(..))).unwrap();
    assert_eq!(menu.effect_tiles.len(), sim::effects::STATUSES.len());
    menu.focus = status_grid;
    menu.index = 0;
    assert_eq!(menu.input(Input::Right), None);
    assert_eq!(menu.input(Input::Left), None);
    let Some(Action::Sim(cmd @ Command::Effect(..))) = menu.input(Input::Accept) else { panic!() };
    assert!(matches!(&cmd, Command::Effect(_, e) if !e.remove));
    assert!(words::feedback::success(&w, &cmd).is_none());
    let mut trial = sim::fork(&w);
    sim::apply(&mut trial, &cmd).unwrap();
    menu.refresh(&trial, &roster);
    assert!(menu.effect_tiles[0].status.active);
    assert!(matches!(menu.input(Input::Accept), Some(Action::Sim(Command::Effect(_, e))) if e.remove));
    menu.set_page(3, 3);
    menu.refresh(&w, &roster);
    for i in 0..6 {
        press(&mut menu, Input::Down);
        let Some(Action::Display(display)) = press(&mut menu, Input::Accept) else { panic!() };
        menu.display = display;
        assert_eq!(display.shapes, std::array::from_fn(|j| j <= i));
    }
    menu.set_page(0, 0);
    menu.refresh(&w, &roster);
    assert!(matches!(&menu.rows[menu.focus], Row::Hero { .. }));
    for tab in 0..3 {
        menu.set_page(0, tab);
        menu.refresh(&w, &roster);
        assert!(menu.rows.iter().all(|row| !matches!(row, Row::Step(label, _) if label == words::COUNT)));
        for _ in 0..menu.rows.len() {
            if matches!(menu.rows[menu.focus], Row::Buttons(_, true)) {
                break;
            }
            press(&mut menu, Input::Down);
        }
        let place = menu.focus;
        if tab == 0 {
            assert!(matches!(&menu.rows[place + 1], Row::Heading(name) if name == words::sections::CLEANUP));
        }
        menu.placement_limit = 0;
        assert_eq!(press(&mut menu, Input::Accept), Some(Action::SpawnBlocked(Some(words::NO_SLOTS))));
        assert!(menu.open && !menu.placing && menu.focus == place);
        assert_eq!(press(&mut menu, Input::Accept), None);
        assert!(menu.placing);
        assert_eq!(press(&mut menu, Input::Back), None);
        assert!(!menu.placing && menu.focus == place);
        press(&mut menu, Input::Accept);
        for input in [Input::Click([1200., 450.]), Input::Click([400., 225.])] {
            assert_eq!(press(&mut menu, input), None);
            assert!(menu.placing);
        }
        menu.placement_limit = 2;
        for input in [Input::Accept, Input::Click([400., 225.])] {
            assert_eq!(menu.input(input), Some(Action::SpawnBlocked(None)));
            assert!(menu.placing && menu.pending.len() == 2);
        }
        assert_eq!(menu.input(Input::Delete), None);
        assert_eq!(menu.pending.len(), 1);
        assert_eq!(menu.input(Input::Accept), None);
        let Some(Action::FinishPlacement(points, spawn)) = press(&mut menu, Input::Back) else { panic!() };
        assert_eq!(points, [[0.75, 0.5], [0.25, 0.25]]);
        assert_eq!(spawn.count, 1);
        assert!(!menu.placing && menu.pending.is_empty());
    }
    menu.set_page(0, 0);
    menu.refresh(&w, &roster);
    press(&mut menu, Input::Down);
    assert!(matches!(&menu.rows[menu.focus], Row::Pick(title, _) if title == words::MODE));
    press(&mut menu, Input::Right);
    menu.focus = menu.rows.iter().position(|row| matches!(row, Row::Buttons(_, true))).unwrap();
    press(&mut menu, Input::Accept);
    let Some(Action::Place(cmd @ Command::Stream(_, 60, 0), uv)) = press(&mut menu, Input::Click([1200., 450.])) else {
        panic!()
    };
    assert_eq!(uv, [0.75, 0.5]);
    assert!(words::feedback::success(&w, &cmd).unwrap().contains("1 sec"));
    assert!(!menu.placing);
    assert_eq!(press(&mut menu, Input::Click([20., 20.])), None);
    for (page, tabs) in [3, 3, 2, 4, 1, 3, 1].into_iter().enumerate() {
        for tab in 0..tabs {
            menu.set_page(page, tab);
            menu.refresh(&w, &roster);
            let start = menu.focus;
            let mut last = 0;
            for _ in 0..64 {
                assert_eq!(menu.controls.len(), menu.rows.len());
                assert!(menu.scroll >= 0. && menu.focus < menu.rows.len());
                last = last.max(menu.focus);
                assert_eq!(press(&mut menu, Input::Down), None);
                if menu.focus == start {
                    break;
                }
            }
            assert_eq!(menu.focus, start);
            let end = menu.controls.iter().rposition(|c| !matches!(c, Control::Passive)).unwrap();
            assert_eq!(last, end, "section {page}, tab {tab}");
        }
        press(&mut menu, Input::Next);
        assert_eq!(menu.page, (page + 1) % words::paint::PAGES.len());
    }
}

#[test]
fn direct_keys_work_without_entering_the_editor() {
    let mut menu = SandboxMenu::default();
    assert_eq!(menu.input(Input::Freeze), Some(Action::Freeze));
    assert!(matches!(menu.input(Input::Spawn), Some(Action::Sim(Command::Spawn(_)))));
    assert!(matches!(menu.input(Input::Refill), Some(Action::Sim(Command::Refill { .. }))));
    assert!(!menu.placing && !menu.open);
}
