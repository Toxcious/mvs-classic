//! (the port's own big matches) The toast buttons of a results screen of eight humans: the podium's under the name
//! plates and the standings cards', reached by the pad's focus row by row, left to right. Needs the dev store; without
//! one each test says so and passes.

use std::sync::Arc;

use mvs_render::menuscene::ScenePoint;
use mvs_render::menuscene::format::EventArg;
use mvs_settings::Settings;
use mvs_sim::world::flow::PodiumEntry;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::screens::results::{self, PodiumPoints, ResultsScreen};
use mvs_ui::menu::widgets::end_of_game::{OfflineRematch, QueueEnd};
use mvs_ui::menu::{MenuExit, MenuScreen, MenuView, NoSound};
use mvs_ui::results::{EndOfGame, EogPlayer};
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
}

/// The podium's banners as points on the screen: the free-for-all winner in the middle, the three losers' places
/// (actors 0, 2, 3) left, right of the middle and right; a world point is its own pixel.
struct Points;

impl PodiumPoints for Points {
    fn point(&self, p: ScenePoint) -> Option<[f64; 3]> {
        let (index, winner, y) = match p {
            ScenePoint::Nametag { index, winner } => (index, winner, 780.0),
            ScenePoint::ToastButton { index, winner } => (index, winner, 320.0),
            ScenePoint::Fighter { .. } => return None,
        };
        let x = if winner { [700.0].get(index)? } else { [380.0, 1100.0, 1450.0].get(index)? };
        Some([*x, y, 0.0])
    }

    fn screen_place(&self, at: [f64; 3]) -> Option<([f64; 2], f64)> {
        Some(([at[0], at[1]], 500.0))
    }
}

fn entry(i: i32, score: f32) -> PodiumEntry {
    PodiumEntry {
        player_index: i,
        team_index: i,
        ring_outs: 0,
        damage_dealt: mvs_sim::math::narrow(f64::from(10 * i)),
        falls: 0,
        score: mvs_sim::math::narrow(f64::from(score)),
        is_winner: i == 0,
        assists: 0,
        off_platform_ring_outs: 0,
        assisted: 0,
        doubles: 0,
        dodges: 0,
    }
}

struct Run {
    e: Env,
    s: MenuScreen,
    st: ResultsScreen,
    t: f64,
}

impl Run {
    fn frames(&mut self, n: usize, input: &[MenuInput]) {
        for _ in 0..n {
            self.st.animate_cards(&mut self.s, 1. / 60.);
            results::place_widgets(&mut self.s, &mut self.st, &Points);
            self.s.frame(&mut self.e.run(), input, self.t, &mut ElementList::default());
            self.t += 1.0 / 60.0;
        }
    }

    fn event(&mut self, call: &str, args: &[EventArg]) {
        results::podium_event(&mut self.s, &mut self.e.run(), &mut self.st, &Points, call, args);
    }

    fn key(&mut self, key: &'static str) -> Option<usize> {
        self.frames(2, &[MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(10, &[MenuInput::Key { key, down: false, repeat: false, player: 0, keyboard: 0 }]);
        results::focused_toast(&self.s, &self.st)
    }
}

/// Eight humans, local winner. The top left card has no toast button.
#[test]
fn the_pad_reaches_every_toast_button_row_by_row() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1920, 1080]);
    let mut s = MenuScreen::new(view, &mut e.run());
    // scores 7 down to 1: the top row has players 0 to 3, the bottom row 4 to 7
    let players: Vec<PodiumEntry> = (0..8).map(|i| entry(i, if i == 0 { 9.0 } else { 8.0 - i as f32 })).collect();
    let eog = EndOfGame {
        team_style: 2,
        me: 0,
        names: (0..8).map(|i| format!("P{i}")).collect(),
        info: (0..8).map(|_| EogPlayer { character: "shaggy".into(), ..EogPlayer::default() }).collect(),
        players,
        ..EndOfGame::default()
    };
    let st = results::show(&mut s, &mut e.run(), &eog, None);
    let mut r = Run { e, s, st, t: 1.0 };
    r.frames(30, &[]);
    r.event("PodiumEvent", &[EventArg::Str("ShowUI".into())]);
    r.event("ShowNametag", &[EventArg::Num(0.0), EventArg::Bool(true)]);
    for i in 0..3 {
        r.event("ShowNametag", &[EventArg::Num(f64::from(i)), EventArg::Bool(false)]);
    }
    r.frames(30, &[]);
    r.event("PodiumEvent", &[EventArg::Str("ShowStats".into())]);
    r.frames(600, &[]);
    let summary = r.s.view.tree().find_in(r.st.widget, "MatchSummary");
    assert!(r.s.view.tree().find_opt(summary, "PlacementBadge").is_some());
    // From Next, move to the bottom row and then the top right.
    assert_eq!(r.key("Gamepad_DPad_Up"), Some(7));
    assert_eq!(r.key("Gamepad_DPad_Up"), Some(3));
    for i in [2, 1] {
        assert_eq!(r.key("Gamepad_DPad_Left"), Some(i));
    }
    for i in [2, 3] {
        assert_eq!(r.key("Gamepad_DPad_Right"), Some(i));
    }
    assert_eq!(r.key("Gamepad_DPad_Down"), Some(7));
    for i in [6, 5, 4] {
        assert_eq!(r.key("Gamepad_DPad_Left"), Some(i));
    }
    for i in [5, 6, 7] {
        assert_eq!(r.key("Gamepad_DPad_Right"), Some(i));
    }
    assert_eq!(r.key("Gamepad_DPad_Up"), Some(3));
}

#[test]
fn the_two_pairs_keep_their_toasts_on_both_stat_pages() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1280, 720]);
    let mut s = MenuScreen::new(view, &mut e.run());
    let mut eog = EndOfGame {
        team_style: 1,
        me: 1,
        names: (0..4).map(|i| format!("Player {i}")).collect(),
        info: (0..4).map(|_| EogPlayer { character: "shaggy".into(), ..EogPlayer::default() }).collect(),
        players: (0..4).map(|i| PodiumEntry { team_index: i % 2, is_winner: i % 2 == 0, ..entry(i, 0.) }).collect(),
        ..EndOfGame::default()
    };
    assert!(eog.result_cards());
    eog.info[3].bot = true;
    let st = results::show(&mut s, &mut e.run(), &eog, None);
    let mut r = Run { e, s, st, t: 1. };
    r.frames(30, &[]);
    for _ in 0..4 {
        r.event("ShowFighter", &[]);
    }
    r.event("PodiumEvent", &[EventArg::Str("ShowUI".into())]);
    r.event("PodiumEvent", &[EventArg::Str("ShowStats".into())]);
    r.frames(600, &[]);
    let page = r.s.view.tree().find_in(r.st.widget, "MatchDetails");
    assert_eq!(r.s.view.tree().widget(page).vis, mvs_ui::slate::Vis::Hidden);
    let tab = MenuInput::Key { key: "Tab", down: true, repeat: false, player: 0, keyboard: 0 };
    r.st.card_input(&mut r.s, &[tab]);
    r.frames(2, &[]);
    assert_eq!(r.s.view.tree().widget(page).vis, mvs_ui::slate::Vis::HitTestInvisible);
    assert!(r.st.portraits_covered(&r.s));
    assert_eq!(r.s.view.tree().widget(page).opacity, 1.);
    assert!(r.s.view.tree().find_opt(page, "StatsInset").is_some());
    let row = r.s.view.tree().find_in(page, "Inspection");
    let mouse = MenuInput::MouseMove { x: 665., y: 548. };
    r.st.card_input(&mut r.s, &[mouse]);
    assert_eq!(r.s.view.tree().widget(row).vis, mvs_ui::slate::Vis::Hidden);
    let down = MenuInput::Key { key: "Down", down: true, repeat: false, player: 0, keyboard: 0 };
    let tree = r.s.view.tree();
    let labels: Vec<_> = tree.post_order(page).into_iter().map(|id| (id, tree.widget(id).text.clone())).collect();
    r.st.card_input(&mut r.s, &[down]);
    let tree = r.s.view.tree();
    // Navigation moves the focus without adding a readout to the footer.
    for (id, before) in labels {
        assert_eq!(tree.widget(id).text, before);
    }
    let first = tree.widget(row).offsets.t;
    assert!(first > 0.);
    r.st.card_input(&mut r.s, &[down]);
    assert!(r.s.view.tree().widget(row).offsets.t > first);
    r.st.card_input(&mut r.s, &[mouse]);
    assert_eq!(r.s.view.tree().widget(row).vis, mvs_ui::slate::Vis::Hidden);
    for i in [1, 3, 0, 2] {
        assert_eq!(results::press_toast(&mut r.s, &mut r.e.run(), &r.st, i), i % 2 == 0);
    }
    r.st.card_input(&mut r.s, &[tab]);
    assert_eq!(r.s.view.tree().widget(page).vis, mvs_ui::slate::Vis::Hidden);
    eog.team_style = 2;
    assert!(!eog.result_cards());
    eog.team_style = 1;
    eog.players.pop();
    assert!(eog.result_cards());
}

#[test]
fn four_per_side_have_eight_cards_and_seven_toasts() {
    check_eight_cards(2);
}

#[test]
fn four_pairs_have_eight_cards_and_seven_toasts() {
    check_eight_cards(4);
}

fn check_eight_cards(teams: u8) {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1280, 720]);
    let mut s = MenuScreen::new(view, &mut e.run());
    let mut d = EndOfGame {
        team_style: 1,
        me: 1,
        names: (0..8).map(|i| format!("Player {i}")).collect(),
        info: (0..8).map(|_| EogPlayer { character: "shaggy".into(), ..Default::default() }).collect(),
        teams,
        players: (0..8)
            .map(|i| PodiumEntry {
                team_index: i % i32::from(teams),
                is_winner: i % i32::from(teams) == 0,
                ..entry(i, 0.)
            })
            .collect(),
        player_stats: vec![Default::default(); 8],
        ..Default::default()
    };
    assert!(d.result_cards());
    let st = results::show(&mut s, &mut e.run(), &d, None);
    let mut r = Run { e, s, st, t: 1. };
    r.event("ShowFighter", &[]);
    for name in ["ShowUI", "ShowStats"] {
        r.event("PodiumEvent", &[EventArg::Str(name.into())]);
    }
    r.frames(600, &[]);
    let page = r.s.view.tree().find_in(r.st.widget, "MatchDetails");
    let tab = MenuInput::Key { key: "Tab", down: true, repeat: false, player: 0, keyboard: 0 };
    let summary = r.s.view.tree().find_in(r.st.widget, "MatchSummary");
    assert!(r.s.view.tree().find_opt(summary, "PlacementBadge").is_none());
    assert!(r.s.view.tree().find_opt(page, "PlacementBadge").is_none());
    r.st.card_input(&mut r.s, std::slice::from_ref(&tab));
    assert_eq!(r.s.view.tree().widget(summary).vis, mvs_ui::slate::Vis::Hidden);
    assert_eq!(r.s.view.tree().widget(page).vis, mvs_ui::slate::Vis::HitTestInvisible);
    for i in 0..8 {
        assert_eq!(results::press_toast(&mut r.s, &mut r.e.run(), &r.st, i), i != d.me, "player {i}");
    }
    r.st.card_input(&mut r.s, &[tab]);
    assert_eq!(r.s.view.tree().widget(summary).vis, mvs_ui::slate::Vis::SelfHitTestInvisible);
    d.players[0].is_winner = false;
    assert!(!d.result_cards());
    d.players[0].is_winner = true;
    d.teams = 3;
    assert!(!d.result_cards());
}

#[test]
fn a_duel_with_the_cards_off_keeps_the_podium_and_its_headline() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1920, 1080]);
    let mut s = MenuScreen::new(view, &mut e.run());
    let mut d = EndOfGame {
        names: vec!["One".into(), "Two".into()],
        info: ["batman", "harley"].map(|key| EogPlayer { character: key.into(), ..Default::default() }).to_vec(),
        players: vec![entry(0, 3.), entry(1, 1.)],
        ..Default::default()
    };
    assert!(d.result_cards());
    d.cards_off = true;
    assert!(d.duel() && !d.result_cards());
    let st = results::show(&mut s, &mut e.run(), &d, None);
    let mut r = Run { e, s, st, t: 1. };
    r.event("ShowFighter", &[]);
    for name in ["ShowUI", "ShowStats"] {
        r.event("PodiumEvent", &[EventArg::Str(name.into())]);
    }
    r.frames(60, &[]);
    let tree = r.s.view.tree();
    let mut pending = vec![r.st.widget];
    let mut title = None;
    while let Some(id) = pending.pop() {
        let w = tree.widget(id);
        assert_ne!(w.name, "MatchSummary");
        if w.name == "teamLabel" {
            title = Some(w.text.clone());
        }
        pending.extend_from_slice(&w.children);
    }
    assert!(title.expect("winner title").contains("One"));
}

#[test]
fn local_duel_spaces_scores_from_the_fitted_winner_name() {
    for name in ["Jo", "VeryLongPlayerName"] {
        let Some(mut e) = env() else { return };
        let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1920, 1080]);
        let mut s = MenuScreen::new(view, &mut e.run());
        let d = EndOfGame {
            local_play: true,
            names: vec![name.into(), "Two".into()],
            scores: vec!["3".into(), "1".into()],
            info: ["batman", "harley"].map(|key| EogPlayer { character: key.into(), ..Default::default() }).to_vec(),
            players: vec![entry(0, 3.), entry(1, 1.)],
            player_stats: vec![Default::default(); 2],
            ..Default::default()
        };
        let st = results::show(&mut s, &mut e.run(), &d, None);
        let mut r = Run { e, s, st, t: 1. };
        r.event("ShowFighter", &[]);
        r.event("PodiumEvent", &[EventArg::Str("ShowUI".into())]);
        r.frames(60, &[]);
        let tree = r.s.view.tree();
        let mut pending = vec![r.st.widget];
        let mut scores = Vec::new();
        let mut title = None;
        while let Some(id) = pending.pop() {
            let w = tree.widget(id);
            match w.name.as_str() {
                "TeamScore" => scores.push(w.offsets.l + w.offsets.r / 2.),
                "teamLabel" => title = Some(id),
                _ => {}
            }
            pending.extend_from_slice(&w.children);
        }
        scores.sort_by(f64::total_cmp);

        let title = title.expect("winner title");
        let scale = tree.widget(title).transform.scale[0];
        assert!(scale > 0. && scale <= 1.);
        let width = r.s.view.desired_size(&mut r.e.fonts, title)[0];
        let displayed = width * scale * 1920. / r.s.view.viewport_size()[0];
        assert!(displayed <= 561.);
        assert_eq!(scale < 1., name == "VeryLongPlayerName");
        let offset = displayed / 2. + 38. + 48.;
        assert_eq!(scores.len(), 2);
        assert!((scores[0] - (967. - offset)).abs() < 1., "{scores:?}, {displayed}");
        assert!((scores[1] - (967. + offset)).abs() < 1., "{scores:?}, {displayed}");
    }
}

#[test]
fn duel_banners_stop_and_toast_focus_survives_the_comparison() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1280, 720]);
    let mut s = MenuScreen::new(view, &mut e.run());
    let mut d = EndOfGame {
        me: 1,
        seconds: 120,
        names: vec!["One".into(), "Two".into()],
        info: ["batman", "harley"].map(|key| EogPlayer { character: key.into(), ..Default::default() }).to_vec(),
        players: vec![entry(0, 1.), entry(1, 1.)],
        duel_tiebreak: Some(mvs_ui::results::DuelTiebreak::LowerDamage),
        player_stats: vec![Default::default(); 2],
        ..EndOfGame::default()
    };
    assert!(d.duel());
    let st = results::show(&mut s, &mut e.run(), &d, None);
    let mut r = Run { e, s, st, t: 1. };
    r.event("ShowFighter", &[]);
    let note = r.s.view.tree().find_in(r.st.widget, "DuelTiebreak");
    let details = r.s.view.tree().find_in(r.st.widget, "MatchDetails");
    let summary = r.s.view.tree().find_in(r.st.widget, "MatchSummary");
    assert_eq!(r.s.view.tree().widget(details).vis, mvs_ui::slate::Vis::Hidden);
    // The full-size side panels identify both columns without a second header.
    let tree = r.s.view.tree();
    assert!(tree.find_opt(details, "StatsInset").is_none());
    let widgets = tree.post_order(details);
    for name in &d.names {
        assert_eq!(widgets.iter().filter(|&&id| tree.widget(id).text == *name).count(), 1);
    }
    assert!(widgets.iter().all(|&id| tree.widget(id).text != mvs_ui::menu::custom_text::DUEL_STATS));
    let card = r.s.view.tree().find_in(r.st.widget, "DuelCard");
    let row = r.s.view.tree().find_in(r.st.widget, "ComparisonRow");
    assert!(r.st.animate_cards(&mut r.s, 0.2));
    assert!(r.s.view.tree().widget(card).transform.translation[0] < 0.);
    assert_eq!(r.s.view.tree().widget(row).opacity, 0.);
    assert!(r.st.animate_cards(&mut r.s, 0.7));
    assert_eq!(r.s.view.tree().widget(card).transform.translation[0], 0.);
    assert!(!r.st.animate_cards(&mut r.s, 1.));
    assert_eq!(r.s.view.tree().widget(row).opacity, 1.);
    assert_eq!(r.s.view.tree().widget(note).opacity, 1.);
    r.event("PodiumEvent", &[EventArg::Str("ShowUI".into())]);
    r.event("PodiumEvent", &[EventArg::Str("ShowStats".into())]);
    r.frames(600, &[]);
    let tab = MenuInput::Key { key: "Tab", down: true, repeat: false, player: 0, keyboard: 0 };
    r.st.card_input(&mut r.s, std::slice::from_ref(&tab));
    r.frames(2, &[]);
    assert_eq!(r.s.view.tree().widget(details).vis, mvs_ui::slate::Vis::HitTestInvisible);
    assert_eq!(r.s.view.tree().widget(summary).vis, mvs_ui::slate::Vis::Hidden);
    r.st.card_input(&mut r.s, &[tab]);
    assert_eq!(r.s.view.tree().widget(details).vis, mvs_ui::slate::Vis::Hidden);
    assert_eq!(r.s.view.tree().widget(summary).vis, mvs_ui::slate::Vis::SelfHitTestInvisible);
    assert!(!results::press_toast(&mut r.s, &mut r.e.run(), &r.st, 1));
    assert!(results::press_toast(&mut r.s, &mut r.e.run(), &r.st, 0));
    d.players[0].is_winner = false;
    assert!(!d.result_cards());
    d.players[1].is_winner = true;
    d.team_style = 2;
    assert!(!d.duel());
    assert!(d.result_cards());
}

#[test]
fn late_ratings_share_the_header_and_leave_card_stats_untouched() {
    use mvs_protocol::standings::Delta;
    for (teams, cards_off, size, rounds) in [
        (false, false, [1280, 720], 1),
        (true, false, [1920, 1080], 1),
        (false, true, [2560, 1080], 1),
        (true, true, [1280, 1024], 2),
        (false, false, [1024, 768], 2),
        (true, false, [1280, 1024], 3),
        (false, true, [1920, 1200], 3),
        (true, true, [1280, 720], 1),
    ] {
        let mut d = duel();
        d.cards_off = cards_off;
        d.me = 1;
        if teams {
            d.team_style = 1;
            d.names.extend(["Three".into(), "Four".into()]);
            d.info.extend_from_within(0..2);
            d.players.extend((2..4).map(|i| PodiumEntry { team_index: i % 2, is_winner: i == 2, ..entry(i, 0.) }));
            d.players[d.me].doubles = 1;
        }
        let queue = QueueEnd { set_wins: 2, team_style: usize::from(d.team_style), lobby: false };
        let Some(mut r) = at_prompt_size(d, Some(queue), OfflineRematch::Unavailable, size, rounds) else { return };
        r.event("PodiumEvent", &[EventArg::Str("ShowStats".into())]);
        let summary = r.s.view.tree().find_opt(r.st.widget, "MatchSummary");
        assert_eq!(summary.is_some(), !cards_off);
        assert!(r.s.view.tree().find_opt(r.st.widget, "ResultRanks").is_none());
        let delta = Delta { elo: 984, change: -16, rank: 12345, moved: Some(-2) };
        r.s.with_cx(&mut r.e.run(), |cx| r.st.show_rating(cx, [delta, Delta::default()]));
        let tree = r.s.view.tree();
        let row = tree.find_in(r.st.widget, "ResultRanks");
        assert!(summary.and_then(|s| tree.find_opt(s, "ResultRanks")).is_none());
        let panel = tree.widget(tree.find_in(row, "RatingPanel"));
        assert_eq!(panel.h_align, mvs_ui::slate::HAlign::Left);
        let [w, h] = r.s.view.viewport_size();
        let centre = if rounds > 1 { 448. } else { 312. };
        assert!(panel.pad.l > 150. && panel.transform.scale[0] > 0.35);
        assert!(panel.pad.l + 360. * panel.transform.scale[0] <= w / 2. - centre * (w / 1920.).min(h / 1080.) + 0.01);
        assert!(tree.post_order(row).into_iter().all(|id| !tree.widget(id).text.contains("984")));
        for value in ["#12345", "-16", "—"] {
            assert!(tree.post_order(row).into_iter().any(|id| tree.widget(id).text == value));
        }
        if teams && !cards_off {
            assert!(tree.find_opt(summary.unwrap(), "CardHighlight").is_some());
        }
    }
}

fn rematch(lobby: bool) -> Option<Run> {
    rematch_with_roster(lobby, false)
}

fn rematch_with_roster(lobby: bool, modded: bool) -> Option<Run> {
    let queue = QueueEnd { set_wins: 2, team_style: 0, lobby };
    at_prompt(EndOfGame { modded, ..duel() }, Some(queue), OfflineRematch::Unavailable)
}

fn duel() -> EndOfGame {
    EndOfGame {
        stage: "treehouse".into(),
        seconds: 75,
        me: 0,
        names: vec!["One".into(), "Two".into()],
        info: ["batman", "shaggy"].map(|key| EogPlayer { character: key.into(), ..Default::default() }).to_vec(),
        players: vec![entry(0, 2.), entry(1, 1.)],
        ..Default::default()
    }
}

fn at_prompt(d: EndOfGame, queue: Option<QueueEnd>, offline: OfflineRematch) -> Option<Run> {
    at_prompt_size(d, queue, offline, [1280, 720], 1)
}

fn at_prompt_size(
    d: EndOfGame,
    queue: Option<QueueEnd>,
    offline: OfflineRematch,
    size: [u32; 2],
    rounds: usize,
) -> Option<Run> {
    let mut e = env()?;
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), size);
    let mut s = MenuScreen::new(view, &mut e.run());
    if queue.is_some() {
        s.view.session.eog.cache = [true, false, true][..rounds].to_vec();
    }
    let st = results::show(&mut s, &mut e.run(), &d, queue);
    s.view.session.eog.offline_rematch = offline;
    let mut r = Run { e, s, st, t: 1. };
    r.event("ShowFighter", &[]);
    r.frames(90, &[]);
    r.event("PodiumEvent", &[EventArg::Str("ShowUI".into())]);
    r.frames(120, &[]);
    Some(r)
}

fn expect_return(r: &mut Run, expected: OfflineRematch) {
    let exit = (0..180).find_map(|_| {
        r.t += 1. / 60.;
        r.s.frame(&mut r.e.run(), &[], r.t, &mut ElementList::default())
    });
    assert!(matches!(exit, Some(MenuExit::OpenLevel { level, .. }) if level == "New_MainMenu"));
    assert_eq!(r.s.view.session.eog.offline_rematch, expected);
    assert_eq!(r.s.view.session.eog.rematch_vote, None);
    results::finish(&mut r.s, &mut r.e.run());
    assert_eq!(r.s.view.session.eog.offline_rematch, OfflineRematch::Unavailable);
}

#[test]
fn only_the_organiser_can_choose_an_untimed_offline_rematch() {
    for local_play in [true, false] {
        for cards_off in [true, false] {
            let d = EndOfGame { local_play, cards_off, ..duel() };
            let Some(mut r) = at_prompt(d, None, OfflineRematch::Offered) else { return };
            let bar =
                r.s.view.tree().ids().find(|&w| r.s.view.tree().user_class(w) == Some("UI_EOG_RematchStatus")).unwrap();
            let fill = r.s.view.tree().find_in(bar, "timerFIll");
            assert_eq!(r.s.view.tree().widget(fill).vis, mvs_ui::slate::Vis::Hidden);
            let label = r.s.view.tree().find_in(bar, "StatusLabel");
            assert_eq!(r.s.view.tree().widget(label).color, [1.; 4]);
            for key in ["Gamepad_FaceButton_Left", "Gamepad_FaceButton_Right"] {
                for down in [true, false] {
                    r.frames(1, &[MenuInput::Key { key, down, repeat: false, player: 1, keyboard: 0 }]);
                }
            }
            // Even after the online vote would have timed out, either result style still accepts a choice.
            r.frames(740, &[]);
            assert_eq!(r.s.view.session.eog.offline_rematch, OfflineRematch::Offered);
            r.key(if cards_off { "Gamepad_FaceButton_Left" } else { "V" });
            assert_eq!(r.s.view.session.eog.offline_rematch, OfflineRematch::Requested);
            expect_return(&mut r, OfflineRematch::Requested);
        }
    }
}

#[test]
fn declining_a_rematch_and_continuing_without_an_offer_leave_normally() {
    for (offer, key) in [
        (OfflineRematch::Offered, "Escape"),
        (OfflineRematch::Offered, "Gamepad_FaceButton_Right"),
        (OfflineRematch::Unavailable, "V"),
    ] {
        let Some(mut r) = at_prompt(duel(), None, offer) else { return };
        r.key(key);
        expect_return(&mut r, OfflineRematch::Unavailable);
    }
}

#[test]
fn results_label_the_admitted_roster_even_when_both_picks_are_built_in() {
    for lobby in [false, true] {
        for modded in [true, false] {
            let Some(r) = rematch_with_roster(lobby, modded) else { return };
            let tree = r.s.view.tree();
            let id = tree.ids().find(|&id| tree.widget(id).name == "ModeLabel_1").unwrap();
            let label = &tree.widget(id).text;
            assert_eq!(label.contains("Modded"), modded, "lobby={lobby}, label={label:?}");
        }
    }
}

fn click_rematch(r: &mut Run, yes: bool) {
    let tape = r.s.view.tape_frame(210);
    let suffix = if yes { "/buttonYes" } else { "/buttonNo" };
    let button = tape.roots.iter().flat_map(|r| &r.widgets).find(|w| w.path.ends_with(suffix)).unwrap();
    let [a, b, c, d, e, f] = button.matrix;
    let [x, y] = button.size.map(|v| v / 2.);
    let (x, y) = (a * x + c * y + e, b * x + d * y + f);
    assert!(x > 0. && x < 1280. && y > 640. && y < 720., "{x} {y}");
    r.frames(1, &[MenuInput::MouseMove { x: x - 3., y }]);
    r.frames(2, &[MenuInput::MouseMove { x, y }]);
    for down in [true, false] {
        r.frames(1, &[MenuInput::MouseButton { button: 0, down }]);
    }
}

#[test]
fn offline_rematch_buttons_leave_without_sending_votes() {
    for yes in [true, false] {
        let Some(mut r) = at_prompt(duel(), None, OfflineRematch::Offered) else { return };
        click_rematch(&mut r, yes);
        expect_return(&mut r, if yes { OfflineRematch::Requested } else { OfflineRematch::Unavailable });
    }
}

#[test]
fn a_guest_can_only_back_out_when_the_organisers_pad_is_missing() {
    use mvs_ui::menu::local_play_match::{
        Device, pad_connection_changed, set_local_player_devices, toggle_multi_input,
    };

    let d = EndOfGame { local_play: true, ..duel() };
    let Some(mut r) = at_prompt(d, None, OfflineRematch::Offered) else { return };
    set_local_player_devices(vec![Some(Device::Pad(0)), Some(Device::Kbm)]);
    pad_connection_changed(0, false, -1);
    let guest = |key| MenuInput::Key { key, down: true, repeat: false, player: 1, keyboard: 0 };
    r.frames(1, &[guest("V")]);
    assert_eq!(r.s.view.session.eog.offline_rematch, OfflineRematch::Offered);
    r.frames(1, &[guest("Escape")]);
    toggle_multi_input(false);
    expect_return(&mut r, OfflineRematch::Unavailable);
}

#[test]
fn rematch_clicks_vote_once_and_declining_releases_next() {
    for yes in [true, false] {
        let Some(mut r) = rematch(true) else { return };
        click_rematch(&mut r, yes);
        assert_eq!(r.s.view.session.eog.rematch_vote.take(), Some(yes));
        r.key("Gamepad_FaceButton_Left");
        assert_eq!(r.s.view.session.eog.rematch_vote, None);
        r.frames(140, &[]);
        assert_eq!(results::press_toast(&mut r.s, &mut r.e.run(), &r.st, 1), !yes);
    }
}

#[test]
fn queue_rematch_shortcut_and_timeout() {
    let Some(mut r) = rematch(false) else { return };
    r.key("Gamepad_FaceButton_Left");
    assert_eq!(r.s.view.session.eog.rematch_vote.take(), Some(true));
    r.key("Gamepad_FaceButton_Left");
    assert_eq!(r.s.view.session.eog.rematch_vote, None);
    let Some(mut r) = rematch(false) else { return };
    r.frames(740, &[]);
    assert_eq!(r.s.view.session.eog.rematch_vote, None);
    assert!(results::press_toast(&mut r.s, &mut r.e.run(), &r.st, 1));
}
