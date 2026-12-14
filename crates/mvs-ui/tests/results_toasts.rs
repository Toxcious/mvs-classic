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
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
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

/// Free for all of eight humans, you the winner: the podium's three others have their buttons under their name plates
/// and the four in the standings theirs on their cards; your own none. The pad's focus goes along the cards' row and
/// along the podium's row, each left to right, and between the rows.
#[test]
fn the_pad_reaches_every_toast_button_row_by_row() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1920, 1080]);
    let mut s = MenuScreen::new(view, &mut e.run());
    // scores 7 down to 1: the podium's others are players 1, 2, 3, the standings 4 to 7 in that order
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
    // the cards' row: up, then all the way left, then right along it
    for _ in 0..3 {
        r.key("Gamepad_DPad_Up");
    }
    for _ in 0..5 {
        r.key("Gamepad_DPad_Left");
    }
    let mut cards = vec![r.key("Gamepad_DPad_Left")];
    for _ in 0..4 {
        cards.push(r.key("Gamepad_DPad_Right"));
    }
    cards.dedup();
    assert_eq!(cards, [Some(4), Some(5), Some(6), Some(7)], "the cards left to right");
    // the podium's row: down, all the way left, then right along it (your own banner has no button; past the
    // last, NEXT)
    r.key("Gamepad_DPad_Down");
    for _ in 0..4 {
        r.key("Gamepad_DPad_Left");
    }
    let mut podium = vec![r.key("Gamepad_DPad_Left")];
    for _ in 0..2 {
        podium.push(r.key("Gamepad_DPad_Right"));
    }
    podium.dedup();
    assert_eq!(podium, [Some(1), Some(2), Some(3)], "the podium's buttons left to right");
    // and back up to the cards
    assert!(matches!(r.key("Gamepad_DPad_Up"), Some(4..=7)), "up from the podium to a card");
}
