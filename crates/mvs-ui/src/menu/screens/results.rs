//! The results screen after a match: the podium level under the end-of-game
//! widgets (UI_CanvasProgressionContainer's steps), left for the main menu or the PreMatch level.
//!
//! The podium level is asked for through the scene commands (`SceneCmd::Level`, `SeqCmd::Podium`); what its sequence
//! tells (`MenuEvent::Podium`: PodiumEvent, ShowNametag, VictoryVO) comes back through `podium_event`, and the
//! program gives the places of the banners (`PodiumPoints`) each frame to `place_widgets`. The world space widgets
//! (the winner text, the stat sheets) are target widgets the program paints and hands to the scene
//! (`scene_widgets`).
//!
//! Not ported: VictoryVO (the winners' victory line posted at their preview actor: it needs the roster's VO tables),
//! the podium's ambience event (it has no stop key through `MenuSink`). A queue match's
//! session (its votes, the set, the rematch's pm.begin, the set ending in the rematch's wait) is the program's: it
//! hands the widgets what comes (`EOGRematchStatus`) and opens the level.

mod cards;
pub(crate) use cards::toast_stock;

pub(crate) fn result_map(d: &EndOfGame, view: &MenuView) -> Option<(String, String)> {
    let b = &view.bundle;
    let map = b.menu.as_ref()?.maps.values().find(|m| {
        m.levels.first().and_then(|l| b.stage_of_level(l)).is_some_and(|s| mvs_render::stage::stage_key(s) == d.stage)
    })?;
    Some((map.display_name.clone(), map.texture.clone()))
}

use mvs_render::menuscene::format::EventArg;
use mvs_render::menuscene::{MenuLevel, PodiumRecord, PodiumStart, ScenePoint, SceneWidget, SeqCmd};

use crate::menu::arcade::num_arcade_levels;
use crate::menu::controller::{Cx, MenuRun};
use crate::menu::manager::{Manager, TransitionParams};
use crate::menu::scene::SceneCmd;
use crate::menu::screen::MenuScreen;
use crate::menu::screens::results_list::{is_big, plate_place, podium_lists, show_standings};
use crate::menu::screens::results_next::{NextLine, NextNews};
use crate::menu::view::MenuView;
use crate::menu::widgets::controls::wd;
use crate::menu::widgets::end_of_game::{CanvasProgressionContainer, EOGNametag, EOGStatSheet, QueueEnd, StepList};
use crate::menu::widgets::toast_button::{ButtonToast, EOGToastButton, add_podium_toast_banner, reset_podium_toasts};
use crate::results::{EndOfGame, places, podium_order};
use crate::slate::WidgetId;

/// WBP_3dTeam's Small Text keys.
const TEAM_WINNER: &str = "A955A7E741E0BCEB3C250CAD0AE612A1";
const TEAM_FINAL_ROUND: &str = "B17EBE724C8A08E2A14242AE9D7598EF";
const TEAM_ROUND: &str = "0FF230AF4730F9CCD16B74A8DE4E5AAF";
const TEAM_ARCADE_STAGE: &str = "84F0AC594A2CF293331FED8FD87A401A";

/// The classes of the podium level's widgets (the asset's `text.widget` and `banner.*.widget`).
const WINNER_TEXT: &str = "WBP_3dTeam";
const NAMETAG: &str = "UI_EOG_Nametag";
const TOAST_BUTTON: &str = "UI_EOG_ToastButton";
const STAT_SHEET: &str = "UI_EOG_StatSheet";

/// What the program knows of the podium level: a banner's place in world space and where it stands on the screen.
pub trait PodiumPoints {
    /// `Renderer::menu_point`.
    fn point(&self, p: ScenePoint) -> Option<[f64; 3]>;
    /// `Renderer::menu_screen_place`: the projected point in pixels of the output and the distance from the view
    /// origin.
    fn screen_place(&self, at: [f64; 3]) -> Option<([f64; 2], f64)>;
}

/// (the port's own big matches) A standings card's toast button: hidden in place until the toast step shows it.
#[derive(Debug)]
struct CardToast {
    record: usize,
    widget: WidgetId,
    /// The visibility the toast step gives back.
    vis: crate::slate::Vis,
    shown: bool,
}

/// A screen-space widget of a banner, at its projected place.
#[derive(Debug)]
struct Tag {
    loc: [f64; 3],
    /// The index of the widget in the view's world widgets.
    world: usize,
    shown: bool,
    /// The toast button's widget (its tag shows once the toast step has turned it on).
    toast: Option<WidgetId>,
    /// The record the banner shows.
    record: usize,
    /// Slate units from the projected point to the widget's centre (`podium_toast`).
    offset: [f64; 2],
}

/// (the port's own big matches) With the standings the podium's camera stands back and the banners' tops, where the
/// build's toast buttons sit (the banner's ToastButton component), come under the strip's cards: the build's button
/// stands under its banner's name plate instead, as wide as the plate's colour band and lined up with its left edge
/// (`podium_toast`). The plate's units: UI_EOG_Nametag is 500 wide, a winner's band 50 shorter (its diamond); the
/// button's box this high, its centre this far below the plate's point.
// Deviation: the build's ToastButton component is at the banner's top.
const PLATE_W: f64 = 500.0;
const WINNER_BAND_CUT: f64 = 50.0;
const UNDER_PLATE_H: f64 = 116.0;
const UNDER_PLATE_DROP: f64 = 96.0;

/// The results screen.
#[derive(Debug)]
pub struct ResultsScreen {
    /// UI_CanvasProgressionContainer.
    pub widget: WidgetId,
    /// The record indices by the podium's list, your own record first (SortPodiumDataResults); a big match's losers'
    /// list starts with the winners past the winner places (`podium_lists`).
    winners: Vec<usize>,
    losers: Vec<usize>,
    /// (the port's own big matches) The records the podium has no place for, in its order: the standings
    /// (`results_list`).
    rest: Vec<usize>,
    /// (the port's own big matches) Each record's place (`places`), by record index.
    places: Vec<Option<usize>>,
    /// (the port's own big matches) The standings cards' toast buttons (`results_list::pocket_toast`).
    card_toasts: Vec<CardToast>,
    tags: Vec<Tag>,
    /// WBP_3dTeam's target widget.
    winner_text: Option<WidgetId>,
    backdrop: Option<WidgetId>,
    /// The stat sheets' target widgets by banner (the sequence call's index and list).
    sheets: Vec<(WidgetId, usize, bool)>,
    /// "ShowStats" has shown the stat sheets.
    stats_shown: bool,
    entrance: cards::Entrance,
    sheet: Option<cards::Sheet>,
    pages: Vec<[WidgetId; 2]>,
    details: bool,
    view_down: bool,
    page_time: f64,
    /// (the port's own) Winner Stays On's next pair, shown with the stat sheets (`results_next`).
    next: NextLine,
}

/// Shows the results: the podium's level asked through the scene commands, the end-of-game widgets
/// over it; `queue` a queue match's set (setEndOfGame's session; None: not a queue match) or a lobby match's vote. The
/// audio goes through the view's sink.
pub fn show(screen: &mut MenuScreen, run: &mut MenuRun<'_>, eog: &EndOfGame, queue: Option<QueueEnd>) -> ResultsScreen {
    screen.with_cx(run, |cx| {
        let matchmade = queue.as_ref().is_some_and(|q| !q.lobby);
        let vote = queue.as_ref().is_some_and(|q| q.lobby);
        cx.view.session.eog.set(Some(eog.clone()), queue);
        reset_podium_toasts(cx);
        // the match's end left the fader black
        cx.view.manager.fader = 1.0;
        // VictoryCelebrationActor Init New EOG UI (@16600..17226): the progression's root step (the canvas) is created
        // and added to the viewport, Update Context(NewGuid), SetRootContextForLevel(the root's Context),
        // SetHandleInput(false) (the waitforsequence step turns it on again at the podium's ShowUI), BPI Start.
        let ctx = cx.view.manager.new_guid();
        let root = MenuView::add(cx, "UI_CanvasProgressionContainer");
        // (an arcade round: the Arcade list, IsArcadeModeActive; a queue match: the Matchmade one; local play: the
        // Local list, BPI_GetIsLocalPlay)
        let arcade = eog.arcade.clone().or_else(|| cx.view.session.arcade.round_played().cloned());
        let list = if arcade.is_some() {
            StepList::Arcade
        } else if matchmade {
            StepList::Matchmade
        } else if vote {
            StepList::CustomVote
        } else if eog.local_play {
            StepList::Local
        } else {
            StepList::Custom
        };
        cx.visit::<CanvasProgressionContainer, _>(root, |c, _| {
            c.use_list(list);
            c.update_context(&ctx);
        });
        cx.view.manager.set_root_context_for_level(&ctx);
        cx.view.manager.set_handle_input(false);
        cx.visit::<CanvasProgressionContainer, _>(root, |c, cx| c.start(cx));

        // SortPodiumDataResults: your own record first in its list, the others in MatchData order.
        let order = podium_order(eog);
        let all_places = places(eog, &order);
        let (winners, losers): (Vec<usize>, Vec<usize>) =
            order.iter().copied().partition(|&i| eog.players[i].is_winner);
        // Deviation: past four players and in a match of more than two teams (the port's own big matches) the podium
        // stands the first four of its order, the winners first: the sequence's winner places take the first
        // winners, its losers' places the next records, winners or not; the others go to the standings
        // (`results_list`).
        let big = is_big(eog) && !eog.result_cards();
        let (on_w, on_l, rest, extra_winners) = if big {
            podium_lists(eog.team_style, &order, winners.len())
        } else {
            (winners.clone(), losers, Vec::new(), 0)
        };
        let mut by_record = vec![None; eog.players.len()];
        for (&i, &p) in order.iter().zip(&all_places) {
            by_record[i] = p;
        }
        if eog.players.get(eog.me).is_none() && !eog.spectator {
            return ResultsScreen::new(root, on_w, on_l, rest, by_record, None);
        }
        // A custom game's MatchFlowID is not LocalPlay and the local player is no spectator, so a banner's ColorType
        // is 1 on your team and 2 on another (Animate EOG Banner Entrance @104).
        let record = |i: usize| {
            let info = eog.info(i);
            PodiumRecord { key: info.character, skin: info.skin, color: eog.banner_colour(i), banner: info.banner }
        };
        // The level plays its sequences from its first frame; BPI_PodiumEvent goes to the UI steps.
        cx.scene(SceneCmd::Level(MenuLevel::Podium));
        cx.scene(SceneCmd::Sequence(SeqCmd::Podium(Box::new(PodiumStart {
            cards: eog.result_cards(),
            team_style: eog.team_style,
            winners: on_w.iter().map(|&i| record(i)).collect(),
            losers: on_l.iter().map(|&i| record(i)).collect(),
            // A spectator (TeamIndex 4) takes the planes by Winners[0].TeamIndex: 0 Blue, 1 Red (LB @1874, @2650).
            // Deviation: the build's team 2 / 3 sets (Team3 / Team4 materials) are not in the port's plane data;
            // those teams take the Red set.
            you_won: if eog.spectator {
                on_w.first().is_some_and(|&i| eog.players[i].team_index == 0)
            } else {
                eog.players[eog.me].is_winner
            },
            big,
            extra_winners,
            standings: !rest.is_empty(),
        }))));
        let mut entrance = cards::Entrance::default();
        let text = winner_text(cx, eog, &winners);
        let backdrop = eog.result_cards().then(|| cards::backdrop(cx, eog, &order, &mut entrance));
        // PodiumGameMode BeginPlay: PlayPodiumVictoryMusic = BPI_SetMusicMapState(5), the global switch
        // mus_map_state-mus_victory, and the state state_gameflow_victorypodium.
        cx.sink.set_switch("mus_map_state", "mus_victory");
        cx.sink.set_state("state_gameflow", "state_gameflow_victorypodium");
        cx.view.show_cursor(true);
        Manager::transition(
            cx,
            TransitionParams { next_level: String::new(), kind: 1, delay: 0.0, force: true, ..Default::default() },
        );
        let mut state = ResultsScreen::new(root, on_w, on_l, rest, by_record, Some(text));
        state.backdrop = backdrop;
        state.entrance = entrance;
        state
    })
}

impl ResultsScreen {
    /// Only repaint the stage and banner target while its art is moving.
    pub fn animate_cards(&mut self, screen: &mut MenuScreen, dt: f64) -> bool {
        let moving = self.entrance.advance(screen, dt);
        if self.page_time < 0.2 {
            self.page_time = (self.page_time + dt).min(0.2);
            self.page_motion(screen);
        }
        moving
    }

    /// The comparison covers the actors once the fade finishes.
    pub fn portraits_covered(&self, _screen: &MenuScreen) -> bool {
        self.details && self.page_time >= 0.2
    }

    fn page_motion(&self, screen: &mut MenuScreen) {
        let t = (1. - self.page_time / 0.2).powi(3);
        for pair in &self.pages {
            let w = screen.view.tree_mut().widget_mut(pair[usize::from(self.details)]);
            w.opacity = 1. - 0.65 * t;
            w.transform.translation[1] = if self.details { 12. * t } else { -12. * t };
        }
    }

    /// Keep toast focus when switching the comparison or the team stat lines.
    pub fn card_input(&mut self, screen: &mut MenuScreen, input: &[crate::menu::input::MenuInput]) {
        use crate::menu::input::MenuInput;
        use crate::slate::Vis;
        // A new podium has no interaction history. Track the device even during
        // the celebration, without letting a connected idle pad hide Tab.
        for event in input {
            match event {
                MenuInput::Key { key, down: true, .. } => self.entrance.pad_hint = key.starts_with("Gamepad_"),
                MenuInput::Pad { state, .. } if state.buttons != 0 || state.axes.iter().any(|a| a.abs() > 0.5) => {
                    self.entrance.pad_hint = true;
                }
                MenuInput::MouseMove { .. } | MenuInput::MouseButton { .. } | MenuInput::Wheel { .. } => {
                    self.entrance.pad_hint = false;
                }
                _ => {}
            }
        }
        if self.pages.is_empty() {
            return;
        }
        let mut held = false;
        let mut toggle = false;
        for event in input {
            match event {
                MenuInput::Key { key: "Tab" | "Gamepad_Special_Left", down: true, repeat: false, .. } => toggle = true,
                MenuInput::Pad { state, .. } => {
                    held |= crate::bindings::PAD_BUTTONS
                        .iter()
                        .enumerate()
                        .any(|(i, &s)| s == "Gamepad_Special_Left" && state.buttons & (1 << i) != 0)
                }
                _ => {}
            }
        }
        toggle |= held && !self.view_down;
        self.view_down = held;
        if self.details
            && let Some(sheet) = &mut self.sheet
        {
            sheet.input(screen, input, toggle);
        }
        if !toggle {
            return;
        }
        self.details = !self.details;
        self.page_time = 0.;
        self.page_motion(screen);
        for pair in &self.pages {
            for (i, &w) in pair.iter().enumerate() {
                screen.view.tree_mut().widget_mut(w).vis = if i != usize::from(self.details) {
                    Vis::Hidden
                } else if self.details {
                    Vis::HitTestInvisible
                } else {
                    Vis::SelfHitTestInvisible
                };
            }
        }
    }

    fn new(
        widget: WidgetId,
        winners: Vec<usize>,
        losers: Vec<usize>,
        rest: Vec<usize>,
        places: Vec<Option<usize>>,
        winner_text: Option<WidgetId>,
    ) -> ResultsScreen {
        ResultsScreen {
            widget,
            winners,
            losers,
            rest,
            places,
            card_toasts: Vec::new(),
            tags: Vec::new(),
            winner_text,
            backdrop: None,
            sheets: Vec::new(),
            stats_shown: false,
            entrance: cards::Entrance::default(),
            sheet: None,
            pages: Vec::new(),
            details: false,
            view_down: false,
            page_time: 0.2,
            next: NextLine::default(),
        }
    }
}

/// The world space widgets the scene shows this frame and their target widgets (the winner
/// text from the start, the stat sheets once "ShowStats" ran): the program paints each (`MenuView::paint_target`)
/// and hands the picture to `Renderer::menu_widget`.
pub fn scene_widgets(state: &ResultsScreen) -> Vec<(SceneWidget, WidgetId)> {
    let mut out: Vec<(SceneWidget, WidgetId)> =
        state.winner_text.map(|w| (SceneWidget::WinnerText, w)).into_iter().collect();
    out.extend(state.backdrop.map(|w| (SceneWidget::CardBackdrop, w)));
    if state.stats_shown {
        out.extend(state.sheets.iter().map(|&(w, index, winner)| (SceneWidget::StatSheet { index, winner }, w)));
    }
    out
}

// A bot in a played match may have no account name. Match the cards'
// fallback so its trophy plate and the solo winner title still identify it.
fn celebration_name(cx: &Cx<'_>, d: &EndOfGame, i: usize) -> String {
    let info = d.info(i);
    let name = info.local_name.as_deref().filter(|s| !s.is_empty()).unwrap_or_else(|| d.name(i));
    if !name.is_empty() {
        return name.to_owned();
    }
    crate::menu::widgets::profile::character_of(cx.view, &info.character).map_or(info.character, |r| r.display_name)
}

/// WBP_3dTeam (level Blueprint @3069, @3766; the widget's Small Text binding): the big text is the first winner's
/// name (your own record first), or "WINNER" in a team match; the small one "Winner" in free for all, else the round's
/// number: Small Text formats "Round {Number}" with the rounds played (EOGDataArray's length), "Winner" for a 1 vs 1
/// set won in two or at its third round, "Final Round" for a team set's third. A queue set's games take that rule as
/// it is.
/// Deviation: a custom game is one match and has no rounds: the build's "Round 1" is not shown. 1 vs 1 takes the
/// build's own set-end text "Winner", a team match (the big text is "WINNER" already) none: the line keeps its room.
/// The widget is a target widget the scene draws as `SceneWidget::WinnerText`.
fn winner_text(cx: &mut Cx<'_>, eog: &EndOfGame, winners: &[usize]) -> WidgetId {
    let n = cx.view.session.eog.cache.len();
    let queue = cx.view.session.eog.queue_set();
    let won_two = cx.view.session.eog.won_in_two_rounds();
    let t = |cx: &Cx<'_>, k: &str| cx.view.game_text(k).to_string();
    let set_text = |cx: &Cx<'_>| {
        if eog.local_play {
            String::new()
        } else if eog.team_style == 2 || (eog.team_style == 0 && (n == 3 || won_two)) {
            t(cx, TEAM_WINNER)
        } else if n == 3 && eog.team_style == 1 {
            t(cx, TEAM_FINAL_ROUND)
        } else {
            t(cx, TEAM_ROUND).replace("{Number}", &n.to_string())
        }
    };
    // WBP_3dTeam's arcade arm first (@1716-2365): "Stage {Number} of {NumRounds}", ArcadeRound and GetNumArcadeLevels
    let arcade = eog.arcade.clone().or_else(|| cx.view.session.arcade.round_played().cloned());
    // Deviation: a Teams match won by a side of one (a custom Versus lobby's 2v1) takes 1 vs 1's name and "Winner";
    // the build's Teams match always has two winners.
    let team = eog.team_style == 1 && winners.len() != 1;
    let small = if let Some(a) = arcade {
        t(cx, TEAM_ARCADE_STAGE)
            .replace("{Number}", &a.round.to_string())
            .replace("{NumRounds}", &num_arcade_levels(a.difficulty).to_string())
    } else if queue && n > 0 {
        set_text(cx)
    } else if team {
        " ".to_string()
    } else {
        t(cx, TEAM_WINNER)
    };
    // Unverified: "WINNER" is the port's own literal; the build's team name text is not read.
    let big = if team {
        "WINNER".to_string()
    } else {
        winners.first().map_or(String::new(), |&i| celebration_name(cx, eog, i))
    };
    let w = MenuView::create(cx, WINNER_TEXT);
    let b = cx.view.tree().find_in(w, "bigText");
    wd(cx, b).text = big;
    let s = cx.view.tree().find_in(w, "smallText");
    wd(cx, s).text = small;
    MenuView::add_target_widget(cx, w);
    w
}

/// (the port's own) The lobby's news of Winner Stays On's next game (`results_next::news`), each frame: the line
/// follows it once the stat sheets show.
pub fn next_up(screen: &mut MenuScreen, run: &mut MenuRun<'_>, state: &mut ResultsScreen, news: NextNews) {
    if state.next.hear(news) && state.stats_shown {
        screen.with_cx(run, |cx| state.next.draw(cx, state.widget));
    }
}

fn register_buttons(cx: &mut Cx<'_>, state: &mut ResultsScreen, buttons: Vec<(usize, WidgetId)>) {
    for (record, widget) in buttons {
        let vis = std::mem::replace(&mut wd(cx, widget).vis, crate::slate::Vis::Hidden);
        state.card_toasts.push(CardToast { record, widget, vis, shown: false });
        add_podium_toast_banner(cx, widget);
    }
}

/// A podium event of the level's sequence director (`MenuEvent::Podium { call, args }`).
pub fn podium_event(
    screen: &mut MenuScreen,
    run: &mut MenuRun<'_>,
    state: &mut ResultsScreen,
    points: &dyn PodiumPoints,
    call: &str,
    args: &[EventArg],
) {
    screen.with_cx(run, |cx| match call {
        // Deviation: the plates enter with the actors. The regular
        // sequence still decides when to open a rematch vote.
        "ShowFighter" if state.pages.is_empty() => {
            if let Some(d) = cx.view.session.eog.data.clone().filter(|d| d.result_cards()) {
                for tag in &mut state.tags {
                    tag.shown = false;
                }
                let buttons =
                    cards::show(cx, state.widget, &d, &mut state.sheet, &mut state.pages, &mut state.entrance);
                register_buttons(cx, state, buttons);
            }
        }
        "PodiumEvent" => {
            let name = match args.first() {
                Some(EventArg::Str(s)) => s.clone(),
                Some(EventArg::Num(n)) => n.to_string(),
                _ => String::new(),
            };
            let root = state.widget;
            cx.visit::<CanvasProgressionContainer, _>(root, |c, cx| c.podium_event(cx, &name));
            // BP_Banner_PM BPI_PodiumEvent "ShowStats" (@5917): PopulateStats, then the Stat Sheet component is shown.
            if name == "ShowStats" {
                for &(sheet, ..) in &state.sheets {
                    cx.visit::<EOGStatSheet, _>(sheet, |s, cx| s.populate_stats(cx));
                }
                // (a big match: the standings of the others with them)
                if !state.stats_shown
                    && state.pages.is_empty()
                    && let Some(eog) = cx.view.session.eog.data.clone()
                {
                    let rest_places: Vec<Option<usize>> = state.rest.iter().map(|&i| state.places[i]).collect();
                    let buttons = if eog.result_cards() {
                        cards::show(cx, root, &eog, &mut state.sheet, &mut state.pages, &mut state.entrance)
                    } else {
                        show_standings(cx, root, &eog, &state.rest, &rest_places)
                    };
                    register_buttons(cx, state, buttons);
                }
                state.stats_shown = true;
                state.next.draw(cx, root);
            }
        }
        "ShowNametag" => {
            let (Some(EventArg::Num(i)), Some(EventArg::Bool(w))) = (args.first(), args.get(1)) else { return };
            show_nametag(cx, state, points, *i as usize, *w);
            if *w && *i == 1. && state.backdrop.is_some() {
                // The original sequence only calls two winner nameplates.
                for extra in 2..state.winners.len() {
                    show_nametag(cx, state, points, extra, true);
                }
            }
        }
        // Not ported: VictoryVO, the winners' victory line.
        _ => {}
    });
}

/// BPI_ShowNametag (level Blueprint @9368 -> the preview's banner): the banner's EOG Nametag component is shown and
/// its widget populated with the record, YourTeam (the record's TeamIndex is yours), IsMe (@10001: the record's
/// User.AccountID is yours and the match is not local play) and the banner's Spectator View (false): the plate takes
/// palette 0 / 1 by YourTeam and your own tag shows its "me" plate. The Stat Sheet's widget gets the record too
/// (shown by "ShowStats"), its highlight palette 0 / 1 the same way.
/// The banner's ToastButton widget gets Populate(record, YourTeam, IsMe) too (BAN @5703-5810); the component stays
/// hidden in game until the EOG step "toast" shows it (BPI_ShowToastButton).
/// The nametag and the toast button are in screen space: the widget sits at the component's projected location,
/// rounded to a pixel (`place_widgets`). The stat sheet is in world space: the scene shows its picture on the banner.
fn show_nametag(cx: &mut Cx<'_>, state: &mut ResultsScreen, points: &dyn PodiumPoints, index: usize, winner: bool) {
    let Some(eog) = cx.view.session.eog.data.clone() else { return };
    if eog.result_cards() && (!winner || !state.pages.is_empty()) {
        return;
    }
    let Some(loc) = points.point(ScenePoint::Nametag { index, winner }) else { return };
    let list = if winner { &state.winners } else { &state.losers };
    let Some(&i) = list.get(index) else { return };
    if state.tags.iter().any(|t| t.loc == loc) {
        return;
    }
    let mut p = eog.player(i);
    if eog.result_cards() {
        p.username = celebration_name(cx, &eog, i);
        p.info.local_name = None;
    }
    let your_team = eog.your_team(i);
    let is_me = !eog.spectator && i == eog.me;
    let w = MenuView::create(cx, NAMETAG);
    let world = MenuView::add_world_widget(cx, w);
    state.tags.push(Tag { loc, world, shown: true, toast: None, record: i, offset: [0.0; 2] });
    cx.visit::<EOGNametag, _>(w, |c, cx| c.populate(cx, &p, your_team, is_me));
    if eog.result_cards() {
        return;
    }
    // (the port's own big matches: a loser on the podium shows its place over its plate, as the standings do)
    if !p.entry.is_winner
        && let Some(n) = state.places.get(i).copied().flatten()
    {
        plate_place(cx, w, n);
    }
    // Deviation (the user's rule): a bot's banner has no toast button (the build's has one; a bot's toast reaches no
    // one and spends a toast)
    let under = !state.rest.is_empty();
    if !p.info.bot
        && let Some(tloc) = if under { Some(loc) } else { points.point(ScenePoint::ToastButton { index, winner }) }
    {
        let tw = MenuView::create(cx, TOAST_BUTTON);
        let (root, offset) = if under { podium_toast(cx, w, tw, p.entry.is_winner) } else { (tw, [0.0; 2]) };
        let world = MenuView::add_world_widget(cx, root);
        state.tags.push(Tag { loc: tloc, world, shown: false, toast: Some(tw), record: i, offset });
        cx.visit::<EOGToastButton, _>(tw, |c, cx| c.populate(cx, p.clone(), your_team, is_me));
        add_podium_toast_banner(cx, tw);
    }
    let sw = MenuView::create(cx, STAT_SHEET);
    MenuView::add_target_widget(cx, sw);
    cx.visit::<EOGStatSheet, _>(sw, |c, _| c.populate(i));
    state.sheets.push((sw, index, winner));
}

/// (the port's own big matches) The build's toast button `tw` under name plate `plate` (`UNDER_PLATE_DROP`): a box as
/// wide as the plate's colour band, the button scaled to fit it, at the plate's own render scale; the world widget's
/// root and its offset from the plate's point.
fn podium_toast(cx: &mut Cx<'_>, plate: WidgetId, tw: WidgetId, winner: bool) -> (WidgetId, [f64; 2]) {
    let band = if winner { PLATE_W - WINNER_BAND_CUT } else { PLATE_W };
    let size = crate::menu::widgets::lobby_chat::plain(
        cx,
        "SizeBox",
        "PodiumToastSize",
        serde_json::json!({
            "WidthOverride": band, "bOverride_WidthOverride": true,
            "HeightOverride": UNDER_PLATE_H, "bOverride_HeightOverride": true,
        }),
        serde_json::json!({}),
        "CanvasPanelSlot",
    );
    let scale = crate::menu::widgets::lobby_chat::plain(
        cx,
        "ScaleBox",
        "PodiumToastScale",
        serde_json::json!({ "Stretch": "EStretch::ScaleToFit" }),
        serde_json::json!({ "HorizontalAlignment": "HAlign_Fill", "VerticalAlignment": "VAlign_Fill" }),
        "SizeBoxSlot",
    );
    cx.view.tree_mut().add(size, scale);
    cx.view.tree_mut().add(scale, tw);
    let s = wd(cx, plate).transform.scale;
    wd(cx, size).transform.scale = s;
    // (the band's left edge is the plate's: its centre left of the plate's by the winner's cut)
    let offset = [-(PLATE_W - band) / 2.0 * s[0], UNDER_PLATE_DROP * s[1]];
    (size, offset)
}

/// The frame's part: the nametags and toast buttons at their banners' projected places (rounded
/// to a pixel; hidden off the screen or while a toast button waits for its step).
pub fn place_widgets(screen: &mut MenuScreen, state: &mut ResultsScreen, points: &dyn PodiumPoints) {
    let view = &mut screen.view;
    for w in view.session.podium_toasts.take_shown() {
        for t in &mut state.tags {
            if t.toast == Some(w) {
                t.shown = true;
            }
        }
        // (a standings card's button: shown in place)
        if let Some(c) = state.card_toasts.iter_mut().find(|c| c.widget == w) {
            c.shown = true;
            view.tree_mut().widget_mut(w).vis = c.vis;
        }
    }
    let dpi = view.dpi;
    for t in &state.tags {
        let at = if t.shown { points.screen_place(t.loc) } else { None };
        let at = at.map(|(p, d)| ([p[0] + t.offset[0] * dpi, p[1] + t.offset[1] * dpi], d));
        view.place_world_widget(t.world, at);
    }
}

/// (dev, `--results-test`'s `!`) Presses the toast button of record `record` once the toast step has shown it, as a
/// click does. True: pressed.
pub fn press_toast(screen: &mut MenuScreen, run: &mut MenuRun<'_>, state: &ResultsScreen, record: usize) -> bool {
    let podium = state.tags.iter().filter(|t| t.shown && t.record == record).find_map(|t| t.toast);
    let card = state.card_toasts.iter().find(|c| c.shown && c.record == record).map(|c| c.widget);
    let Some(tw) = podium.or(card) else {
        return false;
    };
    screen.with_cx(run, |cx| {
        let b = cx.view.tree().find_in(tw, "UI_ButtonToast_C_0");
        cx.visit::<ButtonToast, _>(b, |c, cx| c.press(cx));
    });
    true
}

/// The record whose toast button (a podium banner's or a standings card's) holds player 0's focus.
pub fn focused_toast(screen: &MenuScreen, state: &ResultsScreen) -> Option<usize> {
    let f = screen.view.manager.get_currently_focused(0)?;
    let tree = screen.view.tree();
    let podium = state.tags.iter().filter_map(|t| Some((t.record, t.toast?)));
    let cards = state.card_toasts.iter().map(|c| (c.record, c.widget));
    let interactor = |w| tree.find_in(tree.find_in(w, "UI_ButtonToast_C_0"), "UI_Interactor");
    podium.chain(cards).find(|&(_, w)| interactor(w) == f).map(|(r, _)| r)
}

/// The screen's removal: the widgets leave the toast service, the end-of-game state is
/// emptied.
pub fn finish(screen: &mut MenuScreen, run: &mut MenuRun<'_>) {
    screen.with_cx(run, |cx| {
        reset_podium_toasts(cx);
        for w in std::mem::take(&mut cx.view.session.eog.toast_owners) {
            let t = &mut cx.view.session.toasts;
            t.on_changed.remove_owner(w);
            t.on_decremented.remove_owner(w);
        }
        cx.view.session.eog.set(None, None);
    });
    screen.remove(run);
}
