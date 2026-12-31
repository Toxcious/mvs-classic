//! The main menu's side parts and its match options in a menu view: the glossary, quests, promo ticker, social panel
//! and match options made, shown and painted, frames run over them. Needs the dev store; without one each test says
//! so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::widgets::controls::pips::PaginationPips;
use mvs_ui::menu::widgets::modals::show_modal_generic;
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::slate::{Vis, WidgetId};
use mvs_ui::text::{Fonts, GameText};

struct Env {
    bundle: Arc<Bundle>,
    text: Arc<GameText>,
    fonts: Fonts,
    prefs: Settings,
    bindings: Bindings,
    sink: NoSound,
    pointer: Pointer,
}

fn env() -> Option<Env> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = match Bundle::load(&store, "menu") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("no menu bundle ({e}): skipped");
            return None;
        }
    };
    let fonts = Fonts::new(&store, &bundle).unwrap();
    let text = GameText::load(&store).unwrap_or_default();
    Some(Env {
        bundle: Arc::new(bundle),
        text: Arc::new(text),
        fonts,
        prefs: Settings::default(),
        bindings: Bindings::default(),
        sink: NoSound,
        pointer: Pointer::default(),
    })
}

impl Env {
    fn run(&mut self) -> MenuRun<'_> {
        MenuRun {
            fonts: &mut self.fonts,
            prefs: &mut self.prefs,
            bindings: &mut self.bindings,
            sink: &mut self.sink,
            pointer: &mut self.pointer,
            lab: None,
            pause: None,
            tutorial: None,
        }
    }

    fn screen(&mut self) -> MenuScreen {
        let view = MenuView::new(self.bundle.clone(), self.text.clone(), [1600, 900]);
        MenuScreen::new(view, &mut self.run())
    }
}

/// Frames from `t0` for `secs` at 60 Hz; the element count of the last.
fn frames(e: &mut Env, s: &mut MenuScreen, t0: f64, secs: f64) -> usize {
    let n = (secs * 60.0) as usize;
    let mut last = 0;
    for f in 0..=n {
        let mut out = ElementList::default();
        s.frame(&mut e.run(), &[], t0 + f as f64 / 60.0, &mut out);
        last = out.elements.len();
    }
    last
}

#[test]
fn standings_paint_the_relay_page_and_local_record() {
    use mvs_protocol::standings::*;
    use mvs_ui::menu::online::OnlineCmd;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_Leaderboards", "leaderboards", "")).unwrap();
    let loading = frames(&mut e, &mut s, 1., 0.4);
    let id = s
        .view
        .take_online_cmds()
        .into_iter()
        .find_map(|cmd| match cmd {
            OnlineCmd::Standings(id, Query::Page { filter, page: Some(0) })
                if filter.mode == 1 && filter.fighter.is_empty() =>
            {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    let row = Row {
        name: "Example".into(),
        fighter: "shaggy".into(),
        rank: 1,
        stats: Stats {
            games: 6,
            wins: 4,
            elo: 1056,
            peak: 1072,
            recent: vec![true, false, true, true, true, false],
            ..Default::default()
        },
        ..Default::default()
    };
    let page = Page { rows: vec![row.clone()], total: 1, mine_index: Some(0), mine: Some(row), ..Default::default() };
    Arc::make_mut(&mut s.view.session.online.standings).push_back((id, Some(Reply::Page(Box::new(page)))));
    assert!(frames(&mut e, &mut s, 1.5, 0.3) > loading);
}

/// A class made and added to the viewport.
fn shown(e: &mut Env, s: &mut MenuScreen, cls: &str) -> WidgetId {
    s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, cls);
        MenuView::add_to_viewport(cx, w, 0);
        w
    })
}

/// A variant can use its base's preview. Neither that nor removing the mod changes
/// which fighter the player actually used. Absent maps keep their recorded ID too.
#[cfg(feature = "custom-fighters")]
#[test]
fn career_keeps_variant_identity_after_removal() {
    use mvs_protocol::profile::{MatchRecord, MatchRecordPlayer};
    use mvs_ui::menu::profile_rules::history_entry;
    use mvs_ui::menu::widgets::profile::{MatchBreakdownPlayer, MatchHistoryEntry, ProfileStats, ProfileValues};
    use mvs_ui::slate::{Geometry, layout_widget};

    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let key = "mod.example.comet";
    let mut variant = s.view.roster().iter().find(|r| r.fighter.as_deref() == Some("shaggy")).unwrap().clone();
    variant.variant_base = variant.fighter.replace(key.into());
    variant.slug = key.into();
    variant.display_name = "Comet".into();
    let info = s.view.fighters()["shaggy"].clone();
    s.view.set_packages(vec![(variant, info)]);
    let player = MatchRecordPlayer { name: "Player".into(), character: key.into(), ..Default::default() };
    let record =
        MatchRecord { players: vec![player.clone()], map: "map_stage_lost_arena".into(), ..Default::default() };
    let history = history_entry(&record, "");
    for (installed, expected) in [(true, "Comet"), (false, key)] {
        if !installed {
            s.view.set_packages(Vec::new());
        }
        let row = shown(&mut e, &mut s, "UI_MatchHistoryEntry");
        let line = shown(&mut e, &mut s, "UI_MatchBreakdownPlayer");
        let stats = shown(&mut e, &mut s, "UI_ProfileStats");
        s.with_cx(&mut e.run(), |cx| {
            cx.visit::<MatchHistoryEntry, _>(row, |c, cx| c.populate_data(cx, history.clone())).unwrap();
            cx.visit::<MatchBreakdownPlayer, _>(line, |c, cx| c.populate_data(cx, &player, &history, "")).unwrap();
            let values = ProfileValues { most_played_character_slug: key.into(), ..Default::default() };
            cx.visit::<ProfileStats, _>(stats, |c, cx| c.set_user(cx, &values, vec![])).unwrap();
        });
        for (root, width) in [(row, 820.), (line, 620.), (stats, 1000.)] {
            let area = Geometry { pos: [0.; 2], size: [width, 180.] };
            layout_widget(s.view.tree_mut(), &mut e.fonts, root, area, 1.);
        }
        let tree = s.view.tree();
        let text = |widget, name| tree.widget(tree.find_in(widget, name)).text.as_str();
        assert_eq!(text(row, "MapText"), "lost_arena");
        for root in [row, line] {
            let label = tree.find_in(root, "CareerFighter");
            let parent = tree.widget(label).parent.unwrap();
            let [_, _, width, height] = tree.arranged(parent);
            assert!(width > 0. && height > 0.);
            assert_eq!(tree.widget(label).text, expected);
        }
        assert_eq!(text(line, "UsernameText"), "Player");
        assert_eq!(text(tree.find_in(stats, "UI_ProfileStat_Character"), "labelValue"), expected);
        if !installed {
            assert!(tree.widget(tree.find_in(row, "CharacterPortrait")).tex.is_none());
        }
    }
}

#[test]
fn the_glossary_fills_its_lists_and_shows_the_modifiers() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_GlossaryTooltipContainer", "glossary", ""));
    let m = m.expect("the glossary is shown");
    assert!(frames(&mut e, &mut s, 1.0, 0.5) > 0);
    let t = s.view.tree();
    for (table, list) in [
        ("DT_GameplayGlossary", "GameplayVertBox"),
        ("DT_ModifierGlossary", "ModifiersVertBox"),
        ("DT_EconomyGlossary", "EconomyVertBox"),
    ] {
        let rows = s.view.glossary(table).len();
        assert!(rows > 0, "{table} has rows");
        let bx = t.find_in(m, list);
        assert_eq!(t.widget(bx).children.len(), rows, "{list} holds a row per entry");
        let second = t.widget(bx).children[1];
        let backing = t.find_in(second, "Backing");
        assert_eq!(t.widget(backing).vis, Vis::SelfHitTestInvisible, "row 1's backing shows");
    }
    let sw = t.find_in(m, "WidgetSwitcher_0");
    let active = t.widget(sw).children[t.widget(sw).active as usize];
    assert_eq!(t.widget(active).name, "ModifiersVertBox");
}

#[test]
fn the_quest_tabs_collapse_their_tabs_and_drop_the_designer_rows() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = shown(&mut e, &mut s, "UI_QuestTabs");
    assert!(frames(&mut e, &mut s, 1.0, 0.2) > 0);
    let t = s.view.tree();
    let daily = t.find_in(w, "UI_QuestsContainer_Daily");
    assert_eq!(t.widget(t.find_in(daily, "MissionsTitle")).vis, Vis::Collapsed);
    assert!(t.find_opt(daily, "Container").is_none_or(|c| t.widget(c).parent.is_none()), "the designer rows went");
}

#[test]
fn the_promo_ticker_shows_the_local_promotions() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = shown(&mut e, &mut s, "UI_PromoTickerSmall");
    assert!(frames(&mut e, &mut s, 1.0, 0.2) > 0);
    let list = mvs_ui::menu::widgets::promo::local_promotions(&e.bundle);
    let t = s.view.tree();
    let sc = t.find_in(w, "scrollContainer");
    assert_eq!(t.widget(sc).children.len(), list.len());
    let first = t.widget(sc).children[0];
    let label = t.find_in(first, "titleLabel");
    assert_eq!(t.widget(label).text, list[0].title_small, "the news' own title, not its page class's");
    assert_eq!(t.widget(t.find_in(first, "thumbnail")).vis, Vis::SelfHitTestInvisible);
}

#[test]
fn the_social_panel_hides_itself_offline() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    assert_eq!(s.view.tree().widget(w).vis, Vis::Hidden);
}

/// The shown texts under `w` (a Collapsed or Hidden widget hides all under it) that name friends: the port has none.
fn friends_shown(s: &MenuScreen, w: WidgetId) -> Vec<String> {
    let t = s.view.tree();
    let mut out = Vec::new();
    let mut todo = vec![w];
    while let Some(w) = todo.pop() {
        let wd = t.widget(w);
        if matches!(wd.vis, Vis::Collapsed | Vis::Hidden) {
            continue;
        }
        if wd.text.to_lowercase().contains("friend") {
            out.push(format!("{}: {}", wd.name, wd.text));
        }
        todo.extend(wd.children.iter().copied());
    }
    out
}

#[test]
fn the_social_panel_and_the_invite_modal_name_players_not_friends() {
    use mvs_ui::menu::widgets::social::SocialPanel;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    for (k, mode) in [0, 1, 2].into_iter().enumerate() {
        s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, mode, false, true)));
        frames(&mut e, &mut s, 1.3 + k as f64, 0.2);
        assert_eq!(friends_shown(&s, w), Vec::<String>::new(), "the social panel in mode {mode}");
    }
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_SocialInviteModal", "socialInvite", ""));
    let m = m.expect("the invite modal is shown");
    frames(&mut e, &mut s, 5.0, 0.3);
    assert_eq!(friends_shown(&s, m), Vec::<String>::new(), "the invite modal");
}

#[test]
fn a_social_player_row_is_made_and_painted() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    shown(&mut e, &mut s, "UI_SocialPlayer");
    assert!(frames(&mut e, &mut s, 1.0, 0.1) > 0);
}

#[test]
fn the_invite_modal_says_nobody_is_online() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_SocialInviteModal", "socialInvite", ""));
    let m = m.expect("the invite modal is shown");
    assert!(frames(&mut e, &mut s, 1.0, 0.3) > 0);
    let t = s.view.tree();
    assert_eq!(t.widget(t.find_in(m, "NoFriendsOnline")).vis, Vis::SelfHitTestInvisible);
    assert_eq!(t.widget(t.find_in(m, "scrollContainer")).vis, Vis::Hidden);
}

#[test]
fn match_options_open_on_the_normal_row() {
    use mvs_ui::menu::MenuInput;
    use mvs_ui::menu::custom_text;
    use mvs_ui::menu::widgets::match_options::{MATCH_OPTIONS_FIRST_CARDS, match_options_pictures};

    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""));
    let m = m.expect("match options are shown");
    assert!(frames(&mut e, &mut s, 1.0, 1.0) > 0);
    let t = s.view.tree();
    for (n, v) in
        [("2v2", true), ("FFA", true), ("1v1", true), ("Casual", true), ("CoopVsAI", false), ("TheLab", false)]
    {
        let w = t.find_in(m, &format!("WBP_GameModeCard_{n}"));
        assert_eq!(t.widget(w).shown(), v, "{n}");
    }
    let row = t.find_in(m, "modeCardsContainer");
    assert_eq!(t.widget(row).transform.translation[0], 160.0);
    let c = t.find_in(m, "Button_Confirm");
    let style = t.find_in(m, "UI_SectionBar_Style");
    let heading = t.find_in(m, "QueueHeading");
    assert!(!t.widget(style).shown() && t.widget(heading).shown());
    assert_eq!(t.widget(t.find_in(c, "label")).text, s.view.game_text("F684816F4C3EE54D3D8909886BC4AD12"));
    let confirm = t.find_in(c, "UI_Interactor");
    assert!(!s.view.manager.interactor(confirm).unwrap().get_interactable());
    assert_eq!(t.widget(t.find_in(m, "SelectedLabel")).vis, Vis::Collapsed);
    // Normal's XSmall cards at the port's width (the 2v2 card's ManualFocus came before the style's size)
    let card = t.find_in(m, "WBP_GameModeCard_2v2");
    assert_eq!(t.widget(t.find_in(card, "SizeBox_1")).h_override, 800.0);
    assert_eq!(t.widget(t.find_in(card, "SizeBox_1")).w_override, 550.0);

    // The prefetch and the actual card must agree on both layers, even before the
    // player visits Custom and loads Create Lobby's picture there.
    let pictures = match_options_pictures(&e.bundle, &MATCH_OPTIONS_FIRST_CARDS);
    let art = "MI_TextureColorBlend_CreateLobby";
    assert!(pictures.iter().any(|n| n == art) && pictures.iter().any(|n| n == "MapBG_M011"));
    let chaos = t.find_in(m, "WBP_GameModeCard_Casual");
    assert_eq!(t.widget(t.find_in(chaos, "Char1")).tex.as_deref(), e.bundle.material_path(art));
    let mut list = ElementList::default();
    s.frame(&mut e.run(), &[MenuInput::MouseMove { x: 960.0, y: 450.0 }], 2.1, &mut list);
    for (time, down) in [(2.14, true), (2.18, false)] {
        s.frame(&mut e.run(), &[MenuInput::MouseButton { button: 0, down }], time, &mut list);
    }
    frames(&mut e, &mut s, 2.2, 0.3);
    let t = s.view.tree();
    assert!(s.view.manager.interactor(confirm).unwrap().get_interactable());
    assert!(s.view.visible_in_hierarchy(t.find_in(chaos, "ChaosRule")));
    assert!(!s.view.visible_in_hierarchy(t.find_in(chaos, "groundDescription")));
    let modes = t.find_in(m, "ModesLabel");
    assert_eq!(t.widget(modes).text, custom_text::CHAOS_QUEUE_TITLE.to_uppercase());

    // Page left from Online to Waves, then return. The selection survives but
    // neither the heading nor the hidden style buttons follow us to Waves.
    for (key, time, online) in [("Q", 2.6, false), ("E", 3.3, true)] {
        for down in [true, false] {
            let input = MenuInput::Key { key, down, repeat: false, player: 0, keyboard: 0 };
            s.frame(&mut e.run(), &[input], time + if down { 0.0 } else { 0.03 }, &mut list);
        }
        frames(&mut e, &mut s, time + 0.05, 0.55);
        let t = s.view.tree();
        assert_eq!(t.widget(t.find_in(m, "WBP_GameModeCard_Waves100")).shown(), !online);
        assert_eq!(t.widget(heading).shown(), online);
        assert!(!t.widget(style).shown());
    }
    assert_eq!(s.view.tree().widget(modes).text, custom_text::CHAOS_QUEUE_TITLE.to_uppercase());
}

#[test]
fn quick_play_only_reports_invalid_fighter_files_and_allows_a_retry() {
    use mvs_ui::menu::MenuInput;
    use mvs_ui::menu::custom_text;
    use mvs_ui::menu::online::{FighterPool, OnlineCmd};

    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""));
    let m = m.expect("match options are shown");
    frames(&mut e, &mut s, 1.0, 0.6);
    assert!(s.view.tree().find_opt(m, "QueueFightersButton").is_none());
    let card = s.view.tree().find_in(m, "WBP_GameModeCard_1v1");
    let p = s.view.tree().painted(card).expect("duel card");
    let [a, d, c, f, left, top] = p.transform;
    let x = left + (a * p.size[0] + c * p.size[1]) / 2.0;
    let y = top + (d * p.size[0] + f * p.size[1]) / 2.0;
    let mut out = ElementList::default();
    s.frame(&mut e.run(), &[MenuInput::MouseMove { x, y }], 1.61, &mut out);
    s.frame(&mut e.run(), &[MenuInput::MouseButton { button: 0, down: true }], 1.64, &mut out);
    s.frame(&mut e.run(), &[MenuInput::MouseButton { button: 0, down: false }], 1.68, &mut out);
    frames(&mut e, &mut s, 1.7, 0.3);
    assert!(s.view.manager.notifications_shown().is_empty());

    let mut confirm = |s: &mut MenuScreen, time| {
        for down in [true, false] {
            let key = MenuInput::Key { key: "V", down, repeat: false, player: 0, keyboard: 0 };
            s.frame(&mut e.run(), &[key], time + if down { 0.0 } else { 0.02 }, &mut out);
        }
        frames(&mut e, s, time + 0.04, 0.3);
    };
    s.view.session.online.fighter_pool = FighterPool::Invalid("Missing demo\n".repeat(30));
    confirm(&mut s, 2.1);
    confirm(&mut s, 2.5);
    assert!(s.view.take_online_cmds().is_empty());
    assert_eq!(s.view.manager.get_modal("matchoptions"), Some(m));
    let [note] = s.view.manager.notifications_shown() else { panic!("expected one file error") };
    let tree = s.view.tree();
    assert_eq!(tree.widget(tree.find_in(*note, "titleLabel")).text, custom_text::FIGHTERS_INVALID);
    let body = &tree.widget(tree.find_in(*note, "bodyLabel")).text;
    assert!(body.contains("Missing demo") && body.lines().count() == 1);

    s.view.session.online.fighter_pool = FighterPool::Ready(Vec::new());
    confirm(&mut s, 2.9);
    assert!(matches!(s.view.take_online_cmds().as_slice(), [OnlineCmd::Queue { .. }]));
}

/// A full party's leader opens the modes to queue together: the modal stays (OnPartyChanged dismisses it only when
/// the party changes while it shows); a party that fills while it shows still closes it.
#[test]
fn match_options_stay_open_for_a_full_partys_leader() {
    use mvs_net::service::api::{PartyMember, PartyView};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let member = |id: &str| PartyMember { id: id.into(), name: id.into(), icon: String::new() };
    s.view.session.online.party =
        Some(PartyView { leader: "me".into(), members: vec![member("me"), member("pal")], me: "me".into() });
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""));
    let m = m.expect("match options are shown");
    frames(&mut e, &mut s, 1.0, 1.0);
    assert!(s.view.tree().alive(m) && s.view.tree().widget(m).shown(), "a full party's leader keeps the modal");

    let mut s = e.screen();
    s.view.session.online.party = Some(PartyView { leader: "me".into(), members: vec![member("me")], me: "me".into() });
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""));
    let m = m.expect("match options are shown");
    frames(&mut e, &mut s, 1.0, 0.5);
    assert!(s.view.tree().alive(m) && s.view.tree().widget(m).shown(), "a party of one keeps the modal");
    s.view.session.online.party =
        Some(PartyView { leader: "me".into(), members: vec![member("me"), member("pal")], me: "me".into() });
    frames(&mut e, &mut s, 1.0, 1.0);
    assert!(!s.view.tree().alive(m) || !s.view.tree().widget(m).shown(), "the party filled while it showed: dismissed");
}

#[test]
fn match_options_from_arcade_hide_the_type_bar() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", "Arcade"));
    let m = m.expect("match options are shown");
    assert!(frames(&mut e, &mut s, 1.0, 1.0) > 0);
    let t = s.view.tree();
    assert_eq!(t.widget(t.find_in(m, "UI_SectionBar_Type")).vis, Vis::Hidden);
    assert!(t.widget(t.find_in(m, "WBP_GameModeCard_ArcadeNormal")).shown());
    assert!(!t.widget(t.find_in(m, "WBP_GameModeCard_2v2")).shown());
}

#[test]
fn the_advanced_tutorials_fill_their_grid() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s.with_cx(&mut e.run(), |cx| {
        show_modal_generic(cx, true, "WBP_SubOptionModal", "SubOption", "advancedtutorial|")
    });
    let m = m.expect("the sub option modal is shown");
    assert!(frames(&mut e, &mut s, 1.0, 0.5) > 0);
    let t = s.view.tree();
    let panel = t.find_in(t.find_in(m, "UI_GridList"), "gridPanelBase");
    let tiles = t.widget(panel).children.clone();
    assert!(!tiles.is_empty(), "a tile per tutorial");
    let first = tiles[0];
    assert!(!t.widget(t.find_in(first, "TutorialType")).text.is_empty());
    let att = t.find_in(first, "UI_Attention");
    assert_eq!(t.widget(t.find_in(att, "MainContainer")).vis, Vis::Collapsed, "no badge (the user's choice)");
}

#[test]
fn the_ranked_help_and_server_prompt_are_made_and_painted() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let m = s
        .with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_RankedExplanationModal", "rankedExplanation", ""));
    let m = m.expect("the ranked help is shown");
    assert!(frames(&mut e, &mut s, 1.0, 0.5) > 0);
    let t = s.view.tree();
    assert_eq!(t.widget(t.find_in(m, "tiersContainer")).children.len(), 1);
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_ServerSettingsPrompt", "serverSettings", ""));
    let m = m.expect("the server prompt is shown");
    assert!(frames(&mut e, &mut s, 2.0, 0.5) > 0);
    let t = s.view.tree();
    assert_eq!(t.widget(t.find_in(m, "XBoxCrossplayWarning")).vis, Vis::Collapsed);
}

/// The ranked help's bullets: `<img id="BulletDiamond"/>` is its decorator's image (RichTextImageDecorator's
/// RichTextImages row: UI_perkItemBG), not the tag's text.
#[test]
fn the_ranked_help_draws_its_bullet_images() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.set_parts(
        Box::new(mvs_ui::menu::scroll::ScrollBars::new(e.bundle.clone())),
        Box::new(mvs_ui::menu::rich_text::RichTexts::new(e.bundle.clone())),
    );
    let m = s
        .with_cx(&mut e.run(), |cx| show_modal_generic(cx, true, "UI_RankedExplanationModal", "rankedExplanation", ""));
    let m = m.expect("the ranked help is shown");
    frames(&mut e, &mut s, 1.0, 0.5);
    let t = s.view.tree();
    let (mut images, mut tags) = (0, 0);
    let mut stack = vec![m];
    while let Some(w) = stack.pop() {
        let x = t.widget(w);
        images += usize::from(x.tex.as_deref() == Some("UI_perkItemBG") && x.brush_w > 0.0);
        tags += usize::from(x.name == "run" && x.text.contains("<img"));
        stack.extend(x.children.iter().copied());
    }
    assert!(images >= 3, "a bullet image per line ({images})");
    assert_eq!(tags, 0, "no run draws a tag's text");
}

/// The promo modal shows the clicked promotion's widget in ContentPanel, and a page change swaps it.
#[test]
fn the_large_promo_ticker_shows_the_promotion_of_its_page() {
    use mvs_ui::menu::widgets::promo::{PromoTickerLarge, bundle_promotions};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let list = bundle_promotions(&e.bundle);
    assert!(list.len() > 1, "the bundle's promotions");
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, false, "UI_PromoTickerLarge", "promoTicker", ""));
    let m = m.expect("the large ticker is shown");
    let l2 = list.clone();
    s.with_cx(&mut e.run(), |cx| cx.visit::<PromoTickerLarge, _>(m, |l, cx| l.init(cx, l2, 1)));
    frames(&mut e, &mut s, 1.0, 0.5);
    let shown = |s: &MenuScreen| {
        let t = s.view.tree();
        let panel = t.find_in(m, "ContentPanel");
        let c: Vec<_> = t.widget(panel).children.iter().filter(|&&c| t.user_class(c).is_some()).copied().collect();
        assert_eq!(c.len(), 1, "one promotion's widget (HydraData beside it is a plain widget)");
        t.user_class(c[0]).unwrap_or_default().to_string()
    };
    assert_eq!(shown(&s), list[1].pre_determined_widget);
    let t = s.view.tree();
    assert_eq!(t.widget(t.find_in(m, "UI_PaginationPips")).vis, Vis::SelfHitTestInvisible);
    s.with_cx(&mut e.run(), |cx| {
        let p = cx.view.tree().find_in(m, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(p, |p, cx| p.increment_page(cx, 1));
    });
    frames(&mut e, &mut s, 1.6, 0.2);
    assert_eq!(shown(&s), list[2 % list.len()].pre_determined_widget);
}

/// The port's own news is drawn on the build's own pages: the promo modal shows the holidays on UI_Promo_Cromulons
/// and the mods on UI_Promo_BatmanDay, each with the port's words and picture, and a page change shows the next.
#[test]
fn the_large_promo_ticker_shows_the_news_on_the_build_pages() {
    use mvs_ui::menu::custom_text as t;
    use mvs_ui::menu::widgets::promo::{NewsPage, PromoTickerLarge, local_promotions};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let list = local_promotions(&e.bundle);
    let pages: Vec<_> = list.iter().map(|p| p.page).collect();
    assert_eq!(pages, [Some(NewsPage::Holidays), Some(NewsPage::Mods)]);
    let m = s.with_cx(&mut e.run(), |cx| show_modal_generic(cx, false, "UI_PromoTickerLarge", "promoTicker", ""));
    let m = m.expect("the large ticker is shown");
    let l2 = list.clone();
    s.with_cx(&mut e.run(), |cx| cx.visit::<PromoTickerLarge, _>(m, |l, cx| l.init(cx, l2, 0)));
    frames(&mut e, &mut s, 1.0, 0.5);
    // the page shown in ContentPanel, of `class`; its widget `n`
    let page = |s: &MenuScreen, class: &str| {
        let t = s.view.tree();
        assert_eq!(t.widget(t.find_in(m, "HydraData")).vis, Vis::Collapsed);
        let panel = t.find_in(m, "ContentPanel");
        let c: Vec<_> = t.widget(panel).children.iter().filter(|&&c| t.user_class(c).is_some()).copied().collect();
        assert_eq!(c.len(), 1, "one page");
        assert_eq!(t.user_class(c[0]), Some(class));
        c[0]
    };
    let p = page(&s, "UI_Promo_Cromulons");
    let tr = s.view.tree();
    let w = |n: &str| tr.widget(tr.find_in(p, n));
    assert_eq!(w("Header").text, t::NEWS_HOLIDAYS_HEADLINE);
    assert_eq!(w("RichTextBlock_328").text, t::NEWS_HOLIDAYS_NOTE);
    assert_eq!(w("BackingColor").tex.as_deref(), Some(mvs_render::map_pictures::NEWS_HOLIDAYS));
    assert_eq!(w("CromulonHead").vis, Vis::Collapsed);
    s.with_cx(&mut e.run(), |cx| {
        let p = cx.view.tree().find_in(m, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(p, |p, cx| p.increment_page(cx, 1));
    });
    frames(&mut e, &mut s, 1.6, 0.2);
    let p = page(&s, "UI_Promo_BatmanDay");
    let tr = s.view.tree();
    let w = |n: &str| tr.widget(tr.find_in(p, n));
    assert_eq!(w("TextBlock").text, t::NEWS_MODS_HEADLINE);
    assert_eq!(w("Icon").tex.as_deref(), Some(mvs_render::port_pictures::NEWS_MODS));
    assert_eq!(w("CapedCrusader").parent, Some(tr.find_in(p, "Overlay_1")), "the tile left the text's column");
}

#[test]
fn the_promo_ticker_scrolls_to_the_page_its_timer_turns() {
    use mvs_ui::menu::widgets::promo::{PromoTickerSmall, bundle_promotions};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.set_parts(
        Box::new(mvs_ui::menu::scroll::ScrollBars::new(e.bundle.clone())),
        Box::new(mvs_ui::menu::rich_text::RichTexts::new(e.bundle.clone())),
    );
    let w = shown(&mut e, &mut s, "UI_PromoTickerSmall");
    let list = bundle_promotions(&e.bundle);
    s.with_cx(&mut e.run(), |cx| cx.visit::<PromoTickerSmall, _>(w, |t, cx| t.populate(cx, list)));
    frames(&mut e, &mut s, 0.0, 0.2);
    s.with_cx(&mut e.run(), |cx| {
        let p = cx.view.tree().find_in(w, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(p, |p, cx| p.increment_page(cx, 1));
    });
    // the animated scroll (FInterpTo at 15) is there within a second
    frames(&mut e, &mut s, 0.3, 1.0);
    let t = s.view.tree();
    let sc = t.find_in(w, "scrollContainer");
    assert_eq!(t.widget(sc).scroll, 500.0, "the second item fills the box");
}

/// The sidebar's party member slot (UI_PartyMemberSlot, Party Member Index 1) is collapsed alone at Construct and
/// shows within Update Party Info's 2 s looping timer once a member arrives: the timer runs while it is collapsed.
#[test]
fn the_party_member_slot_shows_a_member_who_joins_later() {
    use mvs_net::service::api::{PartyMember, PartyView};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = shown(&mut e, &mut s, "WBP_PlayerDataNew");
    frames(&mut e, &mut s, 1.0, 0.5);
    let slot = s.view.tree().find_in(w, "UI_PartyMemberProfileIcon");
    assert_eq!(s.view.tree().widget(slot).vis, Vis::Collapsed, "alone at Construct");
    let member = |id: &str| PartyMember { id: id.into(), name: id.into(), icon: String::new() };
    s.view.session.online.party =
        Some(PartyView { leader: "me".into(), members: vec![member("me"), member("pal")], me: "me".into() });
    frames(&mut e, &mut s, 1.6, 2.1);
    assert_eq!(s.view.tree().widget(slot).vis, Vis::SelfHitTestInvisible, "the member shows");
}

/// The closed panel asks for the online list once the game is signed in, without being opened, and again at the
/// closed panel's slower rate; not before.
#[test]
fn the_closed_social_panel_asks_for_the_online_list() {
    use mvs_ui::menu::online::OnlineCmd;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    shown(&mut e, &mut s, "UI_SocialPanel");
    let asks = |s: &mut MenuScreen| s.view.take_online_cmds().iter().filter(|c| **c == OnlineCmd::Who).count();
    frames(&mut e, &mut s, 1.0, 0.5);
    assert_eq!(asks(&mut s), 0, "not signed in: nothing to ask");
    s.view.session.online.connected = true;
    frames(&mut e, &mut s, 1.5, 0.5);
    assert_eq!(asks(&mut s), 1, "asked as the game signs in");
    frames(&mut e, &mut s, 2.0, 25.0);
    assert_eq!(asks(&mut s), 0, "not at the open panel's rate");
    frames(&mut e, &mut s, 27.0, 10.0);
    assert_eq!(asks(&mut s), 1, "asked again while closed");
}

/// The online list that answers the panel's own ask arrives after the quick invite's click; its populate
/// keeps Quick Invite Mode, so the online rows keep their "+" (style 2).
#[test]
fn the_quick_invite_keeps_its_rows_plus_when_the_online_list_arrives() {
    use mvs_ui::menu::online::OnlinePlayer;
    use mvs_ui::menu::widgets::social::{SocialList, SocialPanel};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, 1, true, true)));
    frames(&mut e, &mut s, 1.3, 0.1);
    s.view.session.online.listed =
        vec![OnlinePlayer { id: "pal".into(), name: "pal".into(), present: true, ..Default::default() }];
    frames(&mut e, &mut s, 1.5, 0.2);
    let l = s.view.tree().find_in(w, "socialListOnline");
    let style = s.with_cx(&mut e.run(), |cx| cx.visit::<SocialList, _>(l, |l, _| (l.style, l.players.len())));
    assert_eq!(style, Some((2, 1)), "the online row is listed with the quick invite's style");
}

/// A player who searches in every queue (busy, so the row has no "+"): the longest line under a name is whole and
/// inside the row's clipped panel.
#[test]
fn the_longest_queue_line_fits_the_row() {
    use mvs_protocol::queue_rules::QUEUE_MODES;
    use mvs_ui::menu::online::{OnlinePlayer, PresenceStatus};
    use mvs_ui::menu::widgets::social::{SocialList, SocialPanel};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, 1, true, true)));
    frames(&mut e, &mut s, 1.3, 0.1);
    s.view.session.online.listed = vec![OnlinePlayer {
        id: "pal".into(),
        name: "pal".into(),
        busy: true,
        present: true,
        status: Some(PresenceStatus::Queue),
        modes: QUEUE_MODES.to_vec(),
        ..Default::default()
    }];
    frames(&mut e, &mut s, 1.5, 1.5);
    let l = s.view.tree().find_in(w, "socialListOnline");
    let row =
        s.with_cx(&mut e.run(), |cx| cx.visit::<SocialList, _>(l, |l, cx| l.player_widgets(cx)[0])).expect("the row");
    let t = s.view.tree();
    let line = t.find_in(row, "PresenceStatusLine");
    assert_eq!(t.widget(line).text, "In Queue: 1v1, 2v2, FFA, Chaos");
    let p = t.painted(line).expect("the line is painted");
    let end = p.transform[4] + p.transform[0] * p.size[0];
    assert!(p.size[0] + 0.5 >= t.desired_size(line)[0], "the line has its full width");
    let c = t.painted(t.find_in(row, "mainPanel")).expect("the panel is painted");
    let right = c.transform[4] + c.transform[0] * c.size[0];
    assert!(p.transform[4] >= c.transform[4] && end <= right, "the line ends at {end}, the row at {right}");
}

/// A list that could not be asked says what the player can still do, and the Activity fold is not there: its zeros
/// would say that nobody plays.
#[test]
fn an_unavailable_online_list_says_so_and_shows_no_activity() {
    use mvs_net::service::api::{BrowseWhy, OffWhy};
    use mvs_ui::menu::custom_text::LIST_UNAVAILABLE;
    use mvs_ui::menu::online::BrowseNote;
    use mvs_ui::menu::widgets::social::SocialPanel;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, 2, false, true)));
    s.view.session.online.listed_why = Some(BrowseNote::Net(BrowseWhy::ListOff { why: OffWhy::NotOn }));
    frames(&mut e, &mut s, 1.3, 0.5);
    let activity = s.view.tree().find_in(w, "socialListRecent");
    let list = s.view.tree().find_in(w, "socialListOnline");
    let empty = s.view.tree().find_in(list, "labelEmpty");
    assert!(!s.view.visible_in_hierarchy(activity), "no counts without a list");
    assert_eq!(s.view.tree().widget(empty).text, LIST_UNAVAILABLE);
    assert!(s.view.visible_in_hierarchy(empty));
    s.view.session.online.listed_why = Some(BrowseNote::Net(BrowseWhy::All));
    frames(&mut e, &mut s, 2.0, 0.5);
    assert!(s.view.visible_in_hierarchy(activity), "the list is back, and the counts with it");
}

/// The Activity fold over the online list (the Large panel): open by default with its rows, its line in their place
/// once it folds, and gone in the Small strip.
#[test]
fn the_activity_fold_sums_matchmaking_and_folds() {
    use mvs_protocol::online::QueueMode;
    use mvs_ui::menu::online::{OnlinePlayer, PresenceStatus};
    use mvs_ui::menu::widgets::social::{SocialList, SocialPanel};
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.online.connected = true;
    let w = shown(&mut e, &mut s, "UI_SocialPanel");
    frames(&mut e, &mut s, 1.0, 0.2);
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, 2, false, true)));
    frames(&mut e, &mut s, 1.3, 0.1);
    let p = |id: &str, status, modes: &[QueueMode]| OnlinePlayer {
        id: id.into(),
        name: id.into(),
        present: true,
        status: Some(status),
        modes: modes.to_vec(),
        ..Default::default()
    };
    s.view.session.online.listed = vec![
        p("a", PresenceStatus::Queue, &[QueueMode::OneVOne, QueueMode::TwoVTwo]),
        p("b", PresenceStatus::OneVOne, &[QueueMode::OneVOne]),
        p("c", PresenceStatus::OneVOne, &[QueueMode::OneVOne]),
        p("d", PresenceStatus::TwoVTwo, &[]),
    ];
    frames(&mut e, &mut s, 1.5, 0.5);
    let l = s.view.tree().find_in(w, "socialListRecent");
    let t = s.view.tree();
    assert!(s.view.visible_in_hierarchy(l), "the fold shows in the Medium panel");
    assert!(!s.view.visible_in_hierarchy(t.find_in(l, "ActivityLine")), "open: the rows, not the line");
    let cell = |n: &str| t.widget(t.find_in(l, n)).text.clone();
    assert_eq!(cell("labelHeader"), "Queue activity");
    assert_eq!(
        [cell("ActivityMode0"), cell("ActivitySearching0"), cell("ActivityMatches0")],
        ["1v1", "1 searching", "2 playing"]
    );
    assert_eq!(
        [cell("ActivityMode3"), cell("ActivitySearching3"), cell("ActivityMatches3")],
        ["Chaos", "0 searching", "0 playing"]
    );
    assert!(t.painted(t.find_in(l, "ActivityMatches3")).is_some(), "the rows are painted");
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialList, _>(l, |l, cx| l.set_collapsed(cx, true)));
    frames(&mut e, &mut s, 2.1, 0.2);
    let t = s.view.tree();
    let line = t.find_in(l, "ActivityLine");
    assert_eq!(t.widget(line).text, "1 searching, 2 playing");
    assert!(s.view.visible_in_hierarchy(line), "folded: the line");
    assert!(!s.view.visible_in_hierarchy(t.find_in(l, "ActivitySearching1")), "folded: no rows");
    // A confirmed local search changes the fold without a new list or another request.
    s.view.take_online_cmds();
    s.view.session.online.own_activity = Some((PresenceStatus::Queue, vec![QueueMode::OneVOne, QueueMode::Chaos]));
    frames(&mut e, &mut s, 2.4, 0.1);
    let t = s.view.tree();
    let cell = |n: &str| t.widget(t.find_in(l, n)).text.clone();
    assert_eq!(cell("labelHeader"), "Queue activity (incl. you)");
    assert_eq!(cell("ActivitySearching0"), "2 searching");
    assert_eq!(cell("ActivitySearching1"), "1 searching");
    assert_eq!(cell("ActivitySearching3"), "1 searching");
    assert_eq!(t.widget(line).text, "2 searching, 2 playing");
    assert_eq!(s.view.session.online.listed.len(), 4);
    let asks = |s: &mut MenuScreen| {
        s.view.take_online_cmds().iter().filter(|c| **c == mvs_ui::menu::online::OnlineCmd::Who).count()
    };
    frames(&mut e, &mut s, 7.0, 0.1);
    assert_eq!(asks(&mut s), 0);
    frames(&mut e, &mut s, 7.5, 0.1);
    assert_eq!(asks(&mut s), 1);
    s.view.session.online.own_activity = None;
    frames(&mut e, &mut s, 7.7, 0.1);
    assert_eq!(s.view.tree().widget(line).text, "1 searching, 2 playing");
    assert_eq!(asks(&mut s), 0);
    s.with_cx(&mut e.run(), |cx| cx.visit::<SocialPanel, _>(w, |p, cx| p.set_mode(cx, 0, false, true)));
    frames(&mut e, &mut s, 7.9, 0.2);
    assert!(!s.view.visible_in_hierarchy(l), "the Small strip has no fold");
}
