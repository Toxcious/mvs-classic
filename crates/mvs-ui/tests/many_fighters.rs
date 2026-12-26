//! The fighter selects with many custom fighters installed: the fighter select (matchmaking and custom games), the
//! Lab's selector and the Local Play board. Needs the dev store; without one each test says so and passes.
#![cfg(feature = "custom-fighters")]

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::bundle::{FighterInfo, RosterEntry};
use mvs_ui::element::{ElementList, LabAtlas};
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::local_play_match::{InputSource, set_last_menu_device};
use mvs_ui::menu::manager::Manager;
use mvs_ui::menu::screens::lab_selectors::{GridItemList, LabCharacterSelector};
use mvs_ui::menu::screens::pre_match::{self, setup::*};
use mvs_ui::menu::widgets::modals::show_modal_generic;
use mvs_ui::menu::{MenuInput, MenuScreen, MenuView, NoSound};
use mvs_ui::slate::WidgetId;
use mvs_ui::text::{Fonts, GameText};

use crate::lab_menu::{Fake, fake_as};

const SIZE: [u32; 2] = [1920, 1080];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Select {
    PreMatch,
    Lab,
    Local,
}

struct Screen {
    fonts: Fonts,
    prefs: Settings,
    bindings: Bindings,
    sink: NoSound,
    pointer: Pointer,
    lab: Fake,
    s: MenuScreen,
    root: WidgetId,
    t: f64,
    out: ElementList,
}

/// `n` custom fighters: every second one has a picture, the others show their name.
fn packages(view: &MenuView, n: usize) -> Vec<(RosterEntry, FighterInfo)> {
    let row = view.roster().iter().find(|r| r.fighter.as_deref() == Some("shaggy")).expect("Shaggy");
    (0..n)
        .map(|i| {
            let id = format!("mod.test.f{i:02}");
            let mut info = view.fighters()["shaggy"].clone();
            info.slug.clone_from(&id);
            info.display_name = format!("Fighter {i}");
            let row = RosterEntry {
                slug: id.clone(),
                fighter: Some(id.clone()),
                portrait: id.clone(),
                collections_portrait: (i % 2 == 0).then(|| id.clone()),
                display_name: format!("Fighter {i}"),
                ..row.clone()
            };
            (row, info)
        })
        .collect()
}

/// The select with `n` custom fighters in a window of `size`, `team` players a side.
fn open(select: Select, n: usize, size: [u32; 2], team: usize) -> Option<Screen> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = Arc::new(Bundle::load(&store, "menu").expect("the menu bundle"));
    let mut fonts = Fonts::new(&store, &bundle).expect("the menu fonts");
    let text = Arc::new(GameText::load(&store).unwrap_or_default());
    let mut lab = fake_as("shaggy");
    let (mut prefs, mut bindings, mut sink, mut pointer) =
        (Settings::default(), Bindings::default(), NoSound, Pointer::default());
    let mut run = MenuRun {
        fonts: &mut fonts,
        prefs: &mut prefs,
        bindings: &mut bindings,
        sink: &mut sink,
        pointer: &mut pointer,
        lab: Some(&mut lab),
        pause: None,
        tutorial: None,
    };
    set_last_menu_device(InputSource::Kbm);
    let mut s = MenuScreen::new(MenuView::new(bundle, text, size), &mut run);
    let rows = packages(&s.view, n);
    let roster: Vec<_> = rows.iter().map(|(r, _)| r.clone()).collect();
    s.view.set_packages(rows);
    let root = match select {
        Select::PreMatch => {
            let player = |id: &str, team: u8, is_bot: bool| PreMatchPlayer {
                account_id: id.into(),
                username: id.into(),
                team,
                is_bot,
                character: is_bot.then(|| "shaggy".into()),
                ..PreMatchPlayer::default()
            };
            let setup = PreMatchSetup {
                players: (0..team * 2)
                    .map(|i| match i {
                        0 => player("local", 0, false),
                        i => player(&format!("bot{i}"), (i % 2) as u8, true),
                    })
                    .collect(),
                leader: true,
                ..PreMatchSetup::default()
            };
            let pm = pre_match::show(&mut s, &mut run, PreMatchStart { setup, lobby: None });
            pm.set_level(&mut s, false);
            pm.widget
        }
        Select::Lab => s.with_cx(&mut run, |cx| {
            let m = Manager::show_modal(cx, "UI_LAB_CharacterSelector", "labCharacterSelector", "lab", "shaggy");
            let m = m.expect("the selector");
            cx.visit::<LabCharacterSelector, _>(m, |c, _| c.local_human = true);
            m
        }),
        Select::Local => {
            s.with_cx(&mut run, |cx| show_modal_generic(cx, false, "UI_LocalPlay", "localPlay", "")).unwrap()
        }
    };
    lab.packages = roster;
    let mut l = Screen { fonts, prefs, bindings, sink, pointer, lab, s, root, t: 1.0, out: ElementList::default() };
    l.frames(if select == Select::PreMatch { 400 } else { 90 });
    Some(l)
}

impl Screen {
    fn step(&mut self, input: &[MenuInput]) {
        let mut run = MenuRun {
            fonts: &mut self.fonts,
            prefs: &mut self.prefs,
            bindings: &mut self.bindings,
            sink: &mut self.sink,
            pointer: &mut self.pointer,
            lab: Some(&mut self.lab),
            pause: None,
            tutorial: None,
        };
        self.out.clear();
        self.s.frame(&mut run, input, self.t, &mut self.out);
        self.s.view.take_scene_cmds();
        self.t += 1.0 / 60.0;
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step(&[]);
        }
    }

    /// The painted box of `w` on the screen: left, top, right, bottom.
    fn bounds(&self, w: WidgetId) -> [f64; 4] {
        let p = self.s.view.tree().painted(w).expect("painted");
        let [a, _, _, d, x, y] = p.transform;
        [x, y, x + a * p.size[0], y + d * p.size[1]]
    }

    fn tiles(&mut self) -> Vec<WidgetId> {
        let grid = self.s.view.tree().find_in(self.root, "CharacterGrid");
        self.s.view.controller::<GridItemList>(grid).expect("the grid").items()
    }
}

/// Every tile is on the screen, over no other tile, and no narrower than `min` pixels at 1080p.
fn check_tiles(l: &mut Screen, what: &str, n: usize, size: [u32; 2], min: f64) {
    let tiles = l.tiles();
    let stock = l.s.view.roster().len();
    assert!(tiles.len() >= stock + n, "{what}: {} tiles for {stock} + {n} fighters", tiles.len());
    let boxes: Vec<_> = tiles.iter().map(|&w| l.bounds(w)).collect();
    let unit = (f64::from(size[0]) / 1920.).min(f64::from(size[1]) / 1080.);
    for (i, a) in boxes.iter().enumerate() {
        let inside = a[0] >= 0. && a[1] >= 0. && a[2] <= f64::from(size[0]) && a[3] <= f64::from(size[1]);
        assert!(inside, "{what}: tile {i} leaves the screen: {a:.0?}");
        assert!((a[2] - a[0]) / unit >= min, "{what}: tile {i} is {:.0} wide", (a[2] - a[0]) / unit);
        for (j, b) in boxes.iter().enumerate().skip(i + 1) {
            let apart = a[2] <= b[0] + 0.5 || b[2] <= a[0] + 0.5 || a[3] <= b[1] + 0.5 || b[3] <= a[1] + 0.5;
            assert!(apart, "{what}: tiles {i} and {j} overlap: {a:.0?} {b:.0?}");
        }
        let label = l.s.view.tree().find_in(tiles[i], "MLevelLabel");
        if i >= stock && l.s.view.tree().painted(label).is_some() {
            let b = l.bounds(label);
            assert!(b[0] >= a[0] - 1. && b[2] <= a[2] + 1., "{what}: name {i} leaves its tile: {b:.0?} in {a:.0?}");
        }
    }
}

fn holds_many(select: Select, mins: [(usize, f64); 2]) {
    for (n, min) in mins {
        for (size, team) in [(SIZE, 1), (SIZE, 2), ([1280, 720], 1), ([1280, 1024], 1), ([2560, 1080], 1)] {
            let Some(mut l) = open(select, n, size, team) else { return };
            check_tiles(&mut l, &format!("{select:?} {n} at {size:?}, {team} a side"), n, size, min);
        }
    }
}

#[test]
fn the_fighter_select_holds_many() {
    holds_many(Select::PreMatch, [(20, 70.), (64, 50.)]);
}

#[test]
fn the_lab_holds_many() {
    holds_many(Select::Lab, [(20, 80.), (64, 50.)]);
}

/// The last custom fighter takes the pointer: nothing lies over the grown grid.
#[test]
fn the_last_fighter_is_reached() {
    for select in [Select::PreMatch, Select::Lab] {
        let Some(mut l) = open(select, 64, SIZE, 2) else { return };
        for w in l.tiles().into_iter().rev().take(6) {
            let b = l.bounds(w);
            let (x, y) = ((b[0] + b[2]) / 2., (b[1] + b[3]) / 2.);
            // The first point alone does not count as mouse movement.
            l.step(&[MenuInput::MouseMove { x: x - 5., y }]);
            l.step(&[MenuInput::MouseMove { x, y }]);
            l.frames(2);
            let i = l.s.view.tree().find_in(w, "UI_InteractorP0");
            let focused = l.s.view.manager.interactor(i).is_some_and(|st| st.is_focused);
            assert!(focused, "{select:?}: no focus at {x:.0}, {y:.0}");
        }
    }
}

/// Each select drawn to `<FIGHTERS_LOOK>/<select><team>_<count>.png` (cargo test ... draw_the_selects -- --ignored).
#[test]
#[ignore]
fn draw_the_selects() {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    let dir = std::env::var("FIGHTERS_LOOK").unwrap_or_else(|_| ".".into());
    let gpu = Gpu::new(None, false).unwrap();
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let assets = mvs_render::Assets::open(store, &gpu).unwrap();
    let px = |i: usize| -> Vec<u8> {
        let c = [(i * 67 % 200 + 55) as u8, (i * 131 % 200 + 55) as u8, (i * 29 % 200 + 55) as u8];
        (0..128 * 128)
            .flat_map(|p| {
                let (x, y) = ((p % 128) as f32 - 64.0, (p / 128) as f32 - 64.0);
                if (x * x + y * y).sqrt() < 40.0 { [255, 235, 190, 255] } else { [c[0], c[1], c[2], 255] }
            })
            .collect()
    };
    for (select, team) in [(Select::PreMatch, 1), (Select::PreMatch, 2), (Select::Lab, 1), (Select::Local, 1)] {
        for n in [0, 20, 64] {
            let Some(mut l) = open(select, n, SIZE, team) else { return };
            let atlases = (0..n).step_by(2).map(|i| {
                let id = [i as u8 + 1; 32];
                (format!("mod.test.f{i:02}"), Arc::new(LabAtlas::new(id, [128, 128], px(i)).unwrap()))
            });
            l.out.lab_portraits = Arc::new(atlases.collect());
            l.frames(2);
            if select != Select::Local {
                let grid = l.s.view.tree().find_in(l.root, "CharacterGrid");
                let tiles = l.tiles();
                let b = [l.bounds(tiles[0]), l.bounds(*tiles.last().unwrap()), l.bounds(grid)];
                eprintln!("{select:?} {n}: first, last, grid {b:.0?}");
            }
            let [w, h] = SIZE;
            let back = [40u8, 50, 90, 0xff].repeat((w * h) as usize);
            let desc = TexDesc {
                kind: TexKind::D2,
                size: [w, h, 1],
                mips: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                views: TexViews { srv: true, rtv: true, ..Default::default() },
            };
            let target = gpu.texture(&desc, &[Subresource { data: &back, row_pitch: w * 4, slice_pitch: 0 }]).unwrap();
            let mut ui = mvs_ui::element::Ui::new(&gpu, &assets).unwrap();
            ui.time = Some(l.t);
            ui.draw(&gpu, &assets, &mut l.fonts, &l.out, &target).unwrap();
            let px = gpu.read_texture(&target).unwrap();
            let file = format!("{dir}/{select:?}{team}_{n}.png");
            mvs_render::image::write_png(std::path::Path::new(&file), w, h, &px).unwrap();
        }
    }
}
