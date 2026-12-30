//! A late spectator sees the stage and lineup while their game steps through the match so far.
//! The spectator's menu owns the card artwork and fonts. The HUD only clears the undrawn playfield.

use mvs_sim::World;
use mvs_sim::setup::{TeamStyle, player_team};

use super::custom_text::{JOINING_MATCH, catching_up};
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry};
use crate::menu::controller::Cx;
use crate::menu::custom_text::{MATCH_IN_PROGRESS, local};
use crate::menu::lineup::{Lineup, Phase, Player};
use crate::menu::screens::pre_match::header::{SCALE, line, place};
use crate::menu::screens::stage_select::tree::{FACE_NAME, col, flat, panel};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::color_for_team;
use crate::menu::widgets::controls::wd;
use crate::menu::widgets::spectate_pre_match;
use crate::slate::{HAlign, Vis, WidgetId};

/// The frame that enters catch-up can arrive after the spectator's menu was painted.
pub fn draw(size: [u32; 2], layer: i32, list: &mut ElementList) {
    let geometry = PaintGeometry { size: size.map(f64::from), transform: [1., 0., 0., 1., 0., 0.] };
    let el = BoxEl { geometry, tint: col(0x09152c), ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

#[derive(Debug, Default)]
pub struct Cover {
    board: Option<Board>,
}

impl Cover {
    /// Build the lineup once, then follow the session's actual catch-up fraction until it reaches live play.
    pub fn update(
        &mut self,
        cx: &mut Cx<'_>,
        progress: Option<f64>,
        world: &World,
        names: &[String],
        map: Option<&str>,
    ) {
        if let Some(value) = progress {
            let board = self.board.get_or_insert_with(|| Board::new(cx, world, names, map.unwrap_or_default()));
            board.advance(cx, value.clamp(0., 1.));
        } else if let Some(board) = self.board.take() {
            board.lineup.release(cx);
            MenuView::discard(cx, board.root);
        }
    }
}

#[derive(Debug)]
struct Board {
    root: WidgetId,
    lineup: Lineup,
    percent: WidgetId,
    fill: WidgetId,
    tip: WidgetId,
}

const WIDTH: f64 = 868.;
const HEIGHT: f64 = 15.;

impl Board {
    fn new(cx: &mut Cx<'_>, world: &World, names: &[String], map: &str) -> Self {
        let root = panel(cx, "Overlay", "CatchingUp");
        wd(cx, root).vis = Vis::HitTestInvisible;
        let board = spectate_pre_match::board(cx, root);
        spectate_pre_match::stage(cx, board, map);
        let players: Vec<_> = world
            .setup
            .players
            .iter()
            .enumerate()
            .map(|(sel, slot)| {
                let team = player_team(&world.setup, sel);
                Player {
                    sel,
                    team,
                    name: names.get(sel).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| local::player(sel)),
                    color: color_for_team(cx, i32::from(team), None),
                    bot: slot.bot,
                    level: None,
                    local: false,
                }
            })
            .collect();
        let ffa = world.setup.team_style == TeamStyle::FreeForAll;
        let heading = spectate_pre_match::header(cx, board, map, &players, ffa);
        heading.title(cx, MATCH_IN_PROGRESS, false);
        heading.hide_progress(cx);
        let mut lineup = Lineup::new(cx, board, &players, ffa, Phase::CatchUp);
        for (i, player) in world.setup.players.iter().enumerate() {
            let fighter = world
                .players
                .get(i)
                .map(|&f| {
                    #[cfg(feature = "custom-fighters")]
                    {
                        mvs_sim::package::roster_key(world, f)
                    }
                    #[cfg(not(feature = "custom-fighters"))]
                    {
                        world.names.str(world.fighter(f).ch)
                    }
                })
                .or(player.character.as_deref());
            let skin = mvs_sim::world::reset::cast_slot(world, i)
                .and_then(|slot| world.setup.players.get(slot))
                .and_then(|p| p.skin.as_deref());
            lineup.set_pick(cx, i, fighter, skin);
        }

        let caption = line(cx, board, [366., 762., 620., 50.], JOINING_MATCH, 34., col(0xffffff), HAlign::Left);
        wd(cx, caption).upper = true;
        let percent = line(cx, board, [1024., 762., 210., 50.], "", 36., col(0xffda25), HAlign::Right);
        wd(cx, percent).typeface = Some(FACE_NAME.into());

        let track = panel(cx, "CanvasPanel", "JoiningTrack");
        place(cx, board, track, [366., 825., WIDTH, HEIGHT]);
        wd(cx, track).transform.shear[0] = -11.;
        let rim = flat(cx, "TrackRim", [1.; 2], col(0x09152c));
        place(cx, track, rim, [-5., -5., WIDTH + 10., HEIGHT + 10.]);
        let base = flat(cx, "Track", [1.; 2], col(0x425c7e));
        place(cx, track, base, [0., 0., WIDTH, HEIGHT]);
        let fill = panel(cx, "CanvasPanel", "JoiningProgress");
        place(cx, track, fill, [0., 0., WIDTH, HEIGHT]);
        wd(cx, fill).clip = true;
        let bar = flat(cx, "Fill", [1.; 2], col(0xffcd0e));
        place(cx, fill, bar, [0., 0., WIDTH, HEIGHT]);
        for i in 0..29 {
            let stripe = flat(cx, "Stripe", [1.; 2], col(0xffde47));
            place(cx, fill, stripe, [16. + 30. * f64::from(i), 0., 12., HEIGHT]);
            wd(cx, stripe).transform.shear[0] = -15.;
        }
        let tip = flat(cx, "LeadingEdge", [1.; 2], col(0xffffff));
        place(cx, fill, tip, [0., 0., 6., HEIGHT]);
        // The live Exit prompt sits at the centre of either edge, directly over the progress bar
        // or the heading. Keep it behind the cover until the watcher reaches the match.
        MenuView::add_to_viewport(cx, root, 2);
        Self { root, lineup, percent, fill, tip }
    }

    fn advance(&self, cx: &mut Cx<'_>, progress: f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0..=100")]
        let percent = (progress * 100.).floor() as u32;
        wd(cx, self.percent).text = catching_up(percent);
        let filled = WIDTH * progress;
        wd(cx, self.fill).vis = if filled > 0. { Vis::HitTestInvisible } else { Vis::Collapsed };
        wd(cx, self.fill).offsets.r = filled * SCALE;
        wd(cx, self.tip).offsets.l = (filled - 6.).max(0.) * SCALE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::Bundle;
    use crate::menu::screens::spectator_hotkeys::add_spectator_hotkeys;
    use crate::menu::{MenuRun, MenuScreen, NoSound};
    use crate::text::{Fonts, GameText};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    const SIZE: [u32; 2] = [1600, 900];

    /// MVS_WATCH_JOIN_SHOT=<file> also writes the connection badges beside the requested picture.
    #[test]
    fn joining_leaves_the_match_uncovered() {
        let players = ["harley", "rick"].map(|c| MatchPlayer { character: Some(c.into()), ..Default::default() });
        let setup = MatchSetup { players: players.into(), ..Default::default() };
        let Some(h) = mvs_sim_trace::harness::fresh(&setup, 1) else { return };
        let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
        let Ok(bundle) = Bundle::load(&store, "menu") else {
            eprintln!("no menu bundle: skipped");
            return;
        };
        let map =
            bundle.menu.as_ref().unwrap().maps.keys().find(|k| k.to_ascii_lowercase().contains("batcave")).cloned();
        let mut run = MenuRun {
            fonts: &mut Fonts::new(&store, &bundle).unwrap(),
            prefs: &mut mvs_settings::Settings::default(),
            bindings: &mut crate::bindings::Bindings::default(),
            sink: &mut NoSound,
            pointer: &mut crate::menu::input::Pointer::default(),
            lab: None,
            pause: None,
            tutorial: None,
        };
        let view = MenuView::new(bundle.into(), GameText::load(&store).unwrap().into(), SIZE);
        let mut screen = MenuScreen::without_cursor(view);
        let label = add_spectator_hotkeys(&mut screen, &mut run);
        let mut cover = Cover::default();
        let mut list = ElementList::default();
        let names = ["Parker".to_owned(), "Riley".to_owned()];
        let frame =
            |cover: &mut Cover, screen: &mut MenuScreen, run: &mut MenuRun<'_>, list: &mut ElementList, t, p| {
                screen.with_cx(run, |cx| cover.update(cx, p, &h.w, &names, map.as_deref()));
                list.clear();
                screen.frame(run, &[], t, list);
            };
        frame(&mut cover, &mut screen, &mut run, &mut list, 1., Some(0.));
        let root = cover.board.as_ref().unwrap().root;
        frame(&mut cover, &mut screen, &mut run, &mut list, 1.1, Some(0.64));
        let board = cover.board.as_ref().unwrap();
        assert_eq!(board.root, root);
        let tree = screen.view.tree();
        assert_eq!(tree.widget(board.percent).text, catching_up(64));
        assert!(tree.painted(board.fill).is_some());
        if let Some(path) = std::env::var_os("MVS_WATCH_JOIN_SHOT") {
            let path = std::path::Path::new(&path);
            preview(path, run.fonts, &list);
            preview_away(&path.with_file_name("away-reconnect.png"), &screen.view.bundle, &store, &h.w, &names);
        }
        frame(&mut cover, &mut screen, &mut run, &mut list, 1.2, None);
        assert!(!screen.view.in_viewport(root));
        assert!(screen.view.in_viewport(label.root));
    }

    fn preview(out: &std::path::Path, fonts: &mut Fonts, frame: &ElementList) {
        if let Some(px) = crate::hud::tests::pixels(fonts, frame, SIZE, [84, 117, 177, 255], 2.) {
            mvs_render::image::write_png(out, SIZE[0], SIZE[1], &px).unwrap();
        }
    }

    fn preview_away(out: &std::path::Path, menu: &Bundle, store: &mvs_store::Store, world: &World, names: &[String]) {
        use crate::hud::{Hud, HudPlayer, HudSetup, away, dpi_scale};
        let b = Bundle::load(store, "hud").unwrap();
        let text = GameText::load(store).unwrap();
        let mut fonts = Fonts::new(store, &b).unwrap();
        let setup = HudSetup {
            mode: 1,
            max_score: 3,
            online: true,
            players: world
                .setup
                .players
                .iter()
                .enumerate()
                .map(|(i, p)| HudPlayer {
                    team: player_team(&world.setup, i),
                    username: names[i].clone(),
                    character: p.character.clone(),
                    bot: p.bot,
                })
                .collect(),
            ..HudSetup::default()
        };
        let mut hud = Hud::new(&b, &text, world, &setup).unwrap();
        let mut list = ElementList::default();
        // Let the scoreboard finish its entrance animation before anchoring the badges.
        for t in [8., 10.] {
            hud.scoreboard.tick(&hud.res, t, t, 57., &mut hud.sounds);
        }
        let [w, h] = SIZE.map(f64::from);
        hud.scoreboard.draw(&mut fonts, &mut list, w, h, dpi_scale(w, h));
        let o = away::AwayOverlay { size: SIZE, layer: 8000, menu, bottom: false, slot_rect: &|i| hud.away_rect(i) };
        away::draw(&o, &[0, 1], Some(18), &mut fonts, &mut list);
        preview(out, &mut fonts, &list);
    }
}
