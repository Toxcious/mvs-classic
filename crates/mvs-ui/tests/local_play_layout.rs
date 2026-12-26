//! The shared Local Play board and mouse targets after a resize. Uses the menu
//! bundle from the dev store when available.
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::{Element, ElementList};
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::local_play_match::{InputSource, set_last_menu_device};
use mvs_ui::menu::widgets::modals::show_modal_generic;
use mvs_ui::menu::{MenuInput, MenuScreen, MenuView, NoSound};
use mvs_ui::text::{Fonts, GameText};
use std::sync::Arc;

/// Follow the painted portraits with the pointer. The card should change
/// below the grid while the tiles under the pointer keep their bounds.
#[cfg(feature = "custom-fighters")]
fn hover_custom_fighter(
    screen: &mut MenuScreen,
    board: mvs_ui::slate::WidgetId,
    mut step: impl FnMut(&mut MenuScreen, &[MenuInput]) -> ElementList,
) {
    let portraits = |s: &MenuScreen| {
        let tree = s.view.tree();
        let keys = [&s.view.roster()[0].portrait, &s.view.local_roster().last().unwrap().portrait];
        keys.map(|key| {
            let tile = tree.widget(board).children.iter().copied().find(|&w| {
                let widget = tree.widget(w);
                widget.shown() && widget.tex.as_ref() == Some(key)
            });
            tree.painted(tile.expect("a portrait tile")).unwrap()
        })
    };
    let original = portraits(screen);
    for i in [0, 1, 0] {
        let p = original[i];
        let [a, b, c, d, left, top] = p.transform;
        let [w, h] = p.size;
        let x = left + (a * w + c * h) / 2.;
        let y = top + (b * w + d * h) / 2.;
        step(screen, &[MenuInput::MouseMove { x, y }]);
        step(screen, &[]);
        assert_eq!(portraits(screen), original);
        let tree = screen.view.tree();
        let preview = tree.widget(board).children.iter().filter(|&&w| {
            let widget = tree.widget(w);
            widget.shown() && widget.tex.as_deref() == Some("mod.test.card")
        });
        assert_eq!(preview.count() > 1, i == 1, "the preview should follow the pointer");
    }
}

#[test]
fn the_local_board_paints_to_the_corners_and_clicks_follow_it() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    if store.version("font").is_none() || store.version("ui").is_none() {
        eprintln!("no dev store with menu and fonts: skipped");
        return;
    }
    let bundle = Arc::new(Bundle::load(&store, "menu").unwrap());
    let text = Arc::new(GameText::load(&store).unwrap_or_default());
    let mut run = MenuRun {
        fonts: &mut Fonts::new(&store, &bundle).unwrap(),
        prefs: &mut Settings::default(),
        bindings: &mut Bindings::default(),
        sink: &mut NoSound,
        pointer: &mut Pointer::default(),
        lab: None,
        pause: None,
        tutorial: None,
    };
    set_last_menu_device(InputSource::Kbm);
    let mut screen = MenuScreen::new(MenuView::new(bundle, text, [1920, 1080]), &mut run);
    #[cfg(feature = "custom-fighters")]
    {
        let key = "mod.test.card";
        let row = mvs_ui::bundle::RosterEntry {
            slug: key.into(),
            fighter: Some(key.into()),
            portrait: key.into(),
            display_name: "Test".into(),
            ..Default::default()
        };
        screen.view.set_packages(vec![(row, Default::default())]);
    }
    let modal = screen.with_cx(&mut run, |cx| show_modal_generic(cx, false, "UI_LocalPlay", "localPlay", "")).unwrap();
    let mut tick = 0;
    let mut step = |screen: &mut MenuScreen, input: &[MenuInput]| {
        tick += 1;
        let mut out = ElementList::default();
        screen.frame(&mut run, input, 1. + f64::from(tick) / 60., &mut out);
        screen.view.take_scene_cmds();
        out
    };
    for size in [[1920, 1080], [1280, 720], [2560, 1080], [1280, 1024], [2560, 1440], [3840, 2160]] {
        screen.view.resize(size);
        for _ in 0..30 {
            step(&mut screen, &[]);
        }
        let out = step(&mut screen, &[]);
        let tree = screen.view.tree();
        let board = tree.find_in(modal, "LocalRoster");
        // The lobby handles its own arrows. Hover must stop here before reaching the currency tooltip below.
        let k = (f64::from(size[0]) / 1920.).min(f64::from(size[1]) / 1080.);
        let header = tree.find_in(board, "WBP_MenuHeader");
        let title = tree.painted(tree.find_in(header, "txt_PageTitle")).expect("Local Play title");
        let [_, _, _, d, _, top] = title.transform;
        let middle = top + title.size[1] * d / 2.;
        let expected = f64::from(size[1]) / 2. - 483. * k;
        assert!((middle - expected).abs() < 15. * k, "misaligned title at {size:?}: {middle} vs {expected}");
        assert!(!tree.widget(tree.find_in(modal, "WBP_GlobalNav_LocalPlay")).shown());
        let arrow_x = f64::from(size[0]) / 2. - 882. * k;
        let arrow_y = f64::from(size[1]) / 2. + 318. * k;
        assert_eq!(mvs_ui::slate::hit_test(tree, board, arrow_x, arrow_y), Some(board));
        let bg = tree.widget(board).children[0];
        let painted = tree.painted(bg).expect("lobby backdrop painted");
        let [a, _, _, d, x, y] = painted.transform;
        assert!(x.abs() < 1. && y.abs() < 1., "{painted:?}");
        assert!((a * painted.size[0] - f64::from(size[0])).abs() < 1., "{painted:?}");
        assert!((d * painted.size[1] - f64::from(size[1])).abs() < 1., "{painted:?}");

        // Use the rendered Match Settings label, not a second copy of its coordinates.
        let label = tree
            .widget(board)
            .children
            .iter()
            .flat_map(|&id| &tree.widget(id).children)
            .find(|&&id| tree.widget(id).text.eq_ignore_ascii_case("Match Settings") && tree.painted(id).is_some())
            .expect("Match Settings label");
        let label = *label;
        let painted = tree.painted(label).unwrap();
        let [a, _, _, d, l, t] = painted.transform;
        // The text atlas already contains glyphs at the size they occupy on
        // screen. Drawing them enlarged after layout makes even 1080p blurry.
        let glyphs = out
            .elements
            .iter()
            .find_map(|el| {
                let Element::Text(text) = &el.element else { return None };
                let [sx, _, _, sy, tx, ty] = text.geometry.transform;
                if (tx - l).abs() >= 2. || (ty - t).abs() >= 3. {
                    return None;
                }
                for g in &text.run.glyphs {
                    for p in [tx + g.x * sx, ty + g.y * sy] {
                        assert!((p.round() - p).abs() < 0.001, "fractional glyph at {size:?}: {p}");
                    }
                }
                Some([sx, sy])
            })
            .expect("settings glyphs at their label");
        for scale in glyphs {
            assert!((scale - 1.).abs() < 0.001, "resampled text at {size:?}: {glyphs:?}");
        }
        assert!((a - d).abs() < 0.001, "stretched label at {size:?}");
        let x = l + a * painted.size[0] * 0.5;
        let y = t + d * painted.size[1] * 0.5;
        let transform = painted.transform;
        #[cfg(feature = "custom-fighters")]
        hover_custom_fighter(&mut screen, board, &mut step);
        for (u, v) in [(x, y), (x, y), (0., 0.), (x, y)] {
            step(&mut screen, &[MenuInput::MouseMove { x: u, y: v }]);
            assert_eq!(
                screen.view.tree().painted(label).unwrap().transform,
                transform,
                "hover moved a label at {size:?}"
            );
        }
        step(&mut screen, &[MenuInput::MouseMove { x, y }, MenuInput::MouseButton { button: 0, down: true }]);
        step(&mut screen, &[MenuInput::MouseButton { button: 0, down: false }]);
        assert!(screen.view.manager.get_modal("localPlayMatchSettings").is_some(), "{size:?} at {x},{y}");
        for _ in 0..60 {
            step(&mut screen, &[]);
        }
        for down in [true, false] {
            step(&mut screen, &[MenuInput::Key { key: "Escape", down, repeat: false, player: 0, keyboard: 0 }]);
        }
        for _ in 0..60 {
            step(&mut screen, &[]);
        }
        assert!(screen.view.manager.get_modal("localPlayMatchSettings").is_none(), "{size:?}");
    }
}
