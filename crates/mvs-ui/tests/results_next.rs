//! (the port's own) Winner Stays On on the results screen: the next pair and the line show with the stat sheets, follow
//! the lobby's news and leave when the rotation ends. Needs the dev store; without one the test says so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::screens::results;
use mvs_ui::menu::screens::results_next::{NextName, NextNews, NextUp};
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::results::EndOfGame;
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

struct NoPoints;
impl results::PodiumPoints for NoPoints {
    fn point(&self, _: mvs_render::menuscene::ScenePoint) -> Option<[f64; 3]> {
        None
    }
    fn screen_place(&self, _: [f64; 3]) -> Option<([f64; 2], f64)> {
        None
    }
}

/// The texts of the shown widgets whose path holds `part` at frame `frame`.
fn texts(screen: &MenuScreen, frame: u32, part: &str) -> Vec<String> {
    let tape = screen.view.tape_frame(frame);
    tape.roots
        .iter()
        .flat_map(|r| r.widgets.iter())
        .filter(|w| w.vis != 1 && w.vis != 2 && w.path.contains(part))
        .filter_map(|w| w.text.clone())
        .collect()
}

fn name(n: &str, me: bool) -> NextName {
    NextName { name: n.into(), me }
}

#[test]
fn the_results_name_the_next_pair_until_the_rotation_ends() {
    let Some(mut e) = env() else { return };
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1920, 1080]);
    let mut s = MenuScreen::new(view, &mut e.run());
    let entry = |i: i32, winner: bool| mvs_sim::world::flow::PodiumEntry {
        player_index: i,
        team_index: i,
        ring_outs: 0,
        damage_dealt: mvs_sim::math::narrow(0.0),
        falls: 0,
        score: mvs_sim::math::narrow(0.0),
        is_winner: winner,
        assists: 0,
        off_platform_ring_outs: 0,
        assisted: 0,
        doubles: 0,
        dodges: 0,
    };
    // an online 1v1 the local player lost
    let eog = EndOfGame {
        me: 1,
        names: vec!["Ann".into(), "Bo".into()],
        players: vec![entry(0, true), entry(1, false)],
        ..EndOfGame::default()
    };
    let mut st = results::show(&mut s, &mut e.run(), &eog, None);
    let up = NextUp { pair: [name("Ann", false), name("Cy", false)], line: vec![name("Di", false), name("Bo", true)] };
    let mut t = 1.0;
    let mut frame = |s: &mut MenuScreen, e: &mut Env, n: u32| {
        for _ in 0..n {
            s.frame(&mut e.run(), &[], t, &mut ElementList::default());
            t += 1.0 / 60.0;
        }
    };
    // the news before the stat sheets: nothing yet
    results::next_up(&mut s, &mut e.run(), &mut st, NextNews::Show(up.clone()));
    frame(&mut s, &mut e, 10);
    assert!(texts(&s, 9, "RotationNext").is_empty(), "the line waits for the stat sheets");
    let arg = mvs_render::menuscene::format::EventArg::Str("ShowStats".into());
    results::podium_event(&mut s, &mut e.run(), &mut st, &NoPoints, "PodiumEvent", &[arg]);
    frame(&mut s, &mut e, 10);
    let shown = texts(&s, 19, "RotationNext");
    for want in ["Ann", "Cy", "Di", "Bo", "1", "2"] {
        assert!(shown.iter().any(|t| t == want), "{want:?} in {shown:?}");
    }
    assert_eq!(texts(&s, 19, "RotationNextYou"), [mvs_ui::menu::custom_text::seats::YOU]);
    assert!(shown.iter().any(|t| t.eq_ignore_ascii_case("next game")), "the header in {shown:?}");
    assert!(!texts(&s, 19, "UI_DetailedText_VS_PM").is_empty(), "the beta's VS between the pair");
    // no stop to read: as it was; a new pair: the new one
    results::next_up(&mut s, &mut e.run(), &mut st, NextNews::Keep);
    let new = NextUp { pair: [name("Ann", false), name("Bo", true)], line: vec![name("Di", false)] };
    results::next_up(&mut s, &mut e.run(), &mut st, NextNews::Show(new));
    frame(&mut s, &mut e, 2);
    let shown = texts(&s, 21, "RotationNext");
    assert!(shown.iter().any(|t| t == "Di") && !shown.iter().any(|t| t == "Cy"), "{shown:?}");
    assert!(texts(&s, 21, "RotationNextPlayer").iter().any(|t| t == mvs_ui::menu::custom_text::seats::YOU));
    // the rotation ends: no line
    results::next_up(&mut s, &mut e.run(), &mut st, NextNews::Hide);
    frame(&mut s, &mut e, 2);
    assert!(texts(&s, 23, "RotationNext").is_empty());
}
