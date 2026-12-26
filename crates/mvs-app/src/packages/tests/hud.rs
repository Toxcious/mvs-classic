//! Paint the match HUD on both sides of the presentation comparison. Every Slate
//! element, its order, and all sound posts must match, including the portraits.

use crate::prepare::Prepared;
use crate::run::{HudInputs, anchor, hud_setup, widget_z};
use mvs_store::Store;
use mvs_ui::{
    bundle::Bundle,
    element::ElementList,
    hud::{Hud, HudFrame},
    text::{Fonts, GameText},
};
use mvs_view::Camera;

const SIZE: [u32; 2] = [1920, 1080];
const STEP: f64 = 1.0 / 60.0;

struct Side {
    hud: Hud,
    fonts: Fonts,
    out: ElementList,
    heights: Vec<[f64; 2]>,
}

impl Side {
    fn new(store: &Store, text: &GameText, p: &Prepared) -> Box<Self> {
        let w = &p.world;
        let key = &p.key;
        let plan = &key.packages;
        let bundle = plan.hud_bundle(Bundle::load(store, "hud").unwrap());
        let inputs = HudInputs { lab: false, arcade: None, ui: Default::default() };
        let setup = hud_setup(&inputs, w, key.me, key.online, &[]);
        let mut hud = Hud::new(&bundle, text, w, &setup).unwrap();
        hud.start_card(0.0);
        let fonts = Fonts::new(store, &bundle).unwrap();
        let out = ElementList { lab_portraits: plan.portraits(), ..Default::default() };
        let heights = w
            .players
            .iter()
            .map(|&f| {
                let id = w.names.str(w.fighter(f).ch);
                plan.hud_anchors(id).unwrap_or_else(|| ["Bottom", "Top"].map(|which| widget_z(&w.data, id, which)))
            })
            .collect();
        Box::new(Self { hud, fonts, out, heights })
    }

    fn draw(&mut self, p: &Prepared, camera: &Camera, alpha: f32, time: f64) {
        let w = &p.world;
        self.hud.observe(w, &w.events, time, time);
        let (bottom, top): (Vec<_>, Vec<_>) = w
            .players
            .iter()
            .zip(&self.heights)
            .map(|(&f, z)| {
                let point = p.poser.hud_point(w, f, alpha);
                let [bottom, top] = z.map(|height| point.as_ref().map(|pt| anchor(camera, SIZE, pt, height)));
                (bottom, top)
            })
            .unzip();
        let items: Vec<_> = w
            .actors
            .items
            .iter()
            .map(|(_, it)| {
                let mix = |x: f32, y: f32| f64::from(x) + f64::from(y - x) * f64::from(alpha);
                (it.seq, [0.0, -mix(it.prev_x, it.x), mix(it.prev_y, it.y)])
            })
            .collect();
        let frame = HudFrame {
            size: SIZE,
            hud_time: time,
            real: time,
            bottom: &bottom,
            top: &top,
            camera,
            items: &items,
            ghosts: &[],
            skillshots: &[],
            round_time_remaining: f64::from(w.round_time_remaining()),
            hold: false,
        };
        self.out.clear();
        self.hud.draw(&frame, &mut self.fonts, &mut self.out);
    }
}

pub(super) struct Pair {
    native: Box<Side>,
    package: Box<Side>,
    time: f64,
}

impl Pair {
    pub(super) fn new(store: &Store, a: &Prepared, b: &Prepared) -> Self {
        let text = GameText::load(store).unwrap();
        let native = Side::new(store, &text, a);
        let package = Side::new(store, &text, b);
        assert_eq!(native.heights, package.heights, "HUD component offsets");
        Self { native, package, time: 0.0 }
    }

    pub(super) fn check(&mut self, a: &Prepared, b: &Prepared, camera: &Camera, alpha: f32) {
        self.time += STEP;
        self.native.draw(a, camera, alpha, self.time);
        self.package.draw(b, camera, alpha, self.time);
        let tick = a.world.flow.tick;
        assert_eq!(self.native.hud.take_sounds(), self.package.hud.take_sounds(), "HUD sounds at tick {tick}");
        let left = &self.native.out.elements;
        let right = &self.package.out.elements;
        assert_eq!(left.len(), right.len(), "HUD paint count at tick {tick}");
        for (index, (x, y)) in left.iter().zip(right).enumerate() {
            assert_eq!(x, y, "HUD element {index} at tick {tick}");
        }
    }
}

/// The reference has no ability slots. Add one through the real full-package
/// loader so an empty cooldown strip cannot satisfy this check.
#[test]
#[ignore = "needs MVS_STORE"]
fn presentation_hud_widgets() {
    use super::A;
    use mvs_sim::{
        combat::buffs::spawn_buff,
        fighter::control::{reset_ability, use_ability},
        package::{Definition, lab_world, reference_source},
        setup::{MatchPlayer, MatchSetup, TeamStyle},
        world::pawns::flush_events,
    };
    use mvs_ui::hud::{Anchor, PackageHud};
    use serde_json::{Value, json};

    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (source, samples) = reference_source(&data.chars["shaggy"]);
    let mut source: Value = serde_json::from_slice(&source).unwrap();
    source["motion"]["abilities"] = json!([{
        "Icon":"test_slot", "Cooldown":2, "MaxCount":3, "StartCount":3, "CountCooldown":4,
        "CountSpentPerTrigger":1, "CountRefreshedPerCooldown":1, "CooldownAlwaysVisible":false,
        "AllyCooldownVisible":false, "FoeCooldownVisible":false, "StaticAbilityCooldown":false,
        "StaticAmmoCooldown":false, "RefreshCooldownOnRespawn":true
    }]);
    source["status"]["markers"] = json!({"@mark:0":{}, "@mark:1":{}});
    let definition = Definition::new(A, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
        .unwrap();
    let player = |id: &str, team| MatchPlayer { character: Some(id.into()), team: Some(team), ..Default::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player(A, 0), player("shaggy", 0), player("shaggy", 1), player("shaggy", 1)],
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[definition]).unwrap();
    let mut bundle = Bundle::load(&store, "hud").unwrap();
    let config: PackageHud = serde_json::from_value(json!({
        "icons":{"test_slot":"pulse"}, "meter":"portrait", "enraged":true
    }))
    .unwrap();
    config.validate().unwrap();
    bundle.set_package_hud(A, &config);
    let text = GameText::load(&store).unwrap();
    let inputs = HudInputs { lab: false, arcade: None, ui: Default::default() };
    let setup = hud_setup(&inputs, &w, 0, false, &[]);
    let mut hud = Hud::new(&bundle, &text, &w, &setup).unwrap();
    let mut fonts = Fonts::new(&store, &bundle).unwrap();
    let (f, ally) = (w.players[0], w.players[1]);
    let owner = format!("AttachedBottom[{}]", w.fighter(f).id);
    // These calls happen outside World::step. Drain the setup events first,
    // then forward the pawns' queued UI events as the step does.
    flush_events(&mut w, f);
    flush_events(&mut w, ally);
    w.events.clear();
    use_ability(&mut w, f, 0);
    let start = w.fighter(f).clock.time - 0.5;
    w.fighter_mut(f).charge.set_charge_ui((start, 1.0));
    w.fighter_mut(f).rage.rage = mvs_sim::consts::RAGE_THRESHOLD * 0.5;
    let buff = w.lit(&format!("@status.{A}.#on_hit"));
    spawn_buff(&mut w, ally, buff, 1.0, Some(2), Some(f), true, None).unwrap();
    flush_events(&mut w, f);
    flush_events(&mut w, ally);
    hud.observe(&w, &w.events, 1.0, 1.0);
    let mut camera = mvs_view::MatchCamera::new(&w, 16.0 / 9.0);
    camera.step(&w);
    let camera = camera.camera(1.0);
    let anchors = [Some(Anchor { x: 450, y: 450, dist: 50.0 }); 4];
    let frame = HudFrame {
        size: SIZE,
        hud_time: 1.25,
        real: 1.25,
        camera: &camera,
        bottom: &anchors,
        top: &anchors,
        ghosts: &[],
        items: &[],
        skillshots: &[],
        round_time_remaining: 0.0,
        hold: false,
    };
    hud.draw(&frame, &mut fonts, &mut ElementList::default());
    let painted = hud.painted();
    let (_, t) = painted.iter().find(|(name, _)| name == &owner).expect("package's attached widgets");
    let slot = t.find_in(t.find("UI_IGv3_Cooldowns"), "UI_IGv3_Cooldown0");
    let icon = format!("{A}#pulse");
    assert_eq!(t.widget(t.find_in(slot, "icon")).tex.as_deref(), Some(icon.as_str()));
    assert_eq!(t.widget(t.find_in(slot, "ammoLabel")).text, "2");
    assert!(t.widget(t.find_in(slot, "visibilityContainer")).shown());
    let percentage = |parent, child: &str| {
        let mid = t.widget(t.find_in(parent, child)).mid.as_ref().unwrap();
        mid.scalars.iter().find(|(k, _)| k == "Percentage").unwrap().1
    };
    assert!(percentage(slot, "timer") > 0.0 && percentage(slot, "timer") < 1.0);
    assert!(percentage(slot, "ammoFill") > 0.0 && percentage(slot, "ammoFill") < 1.0);
    let charge = t.find("UI_IGv3_Charge");
    assert_eq!(percentage(charge, "Meter"), 0.8);
    let custom = t.ids().find(|&id| t.widget(id).name == "ThisUI IronGiant Hover").expect("meter widget");
    assert_eq!(percentage(custom, "WBP_QuadProgress"), 0.5);
    assert_eq!(t.widget(t.find_in(custom, "LeftSideIcon")).tex.as_deref(), Some(A));
    let enraged = text.get("", "13E6807641BB9335474E83BB40D9FF6F").unwrap();
    assert!(painted.iter().any(|(name, tree)| name == "PopText" && tree.widget(tree.find("Label")).text == enraged));
    let _ = hud.take_sounds();
    w.events.clear();
    reset_ability(&mut w, f, 0);
    flush_events(&mut w, f);
    hud.observe(&w, &w.events, 1.5, 1.5);
    assert_eq!(hud.take_sounds().iter().filter(|s| *s == "ui_ability_ready").count(), 2);

    // Package indicators and the bar read independent conditions. An icon
    // name on the widget alone can still leave an empty backing at paint.
    let config: PackageHud = serde_json::from_value(json!({
        "meter":"portrait",
        "levels":[{"conditions":["@has:0"], "fraction":0.75}],
        "indicators":[
            {"conditions":["@has:0","@lacks:1"], "icon":"ready", "opacity":1.0},
            {"conditions":["@has:0","@has:1"], "icon":"ready", "opacity":0.4}
        ]
    }))
    .unwrap();
    config.validate().unwrap();
    bundle.set_package_hud(A, &config);
    let mut hud = Hud::new(&bundle, &text, &w, &setup).unwrap();
    let mut out = ElementList::default();
    let picture = std::sync::Arc::new(mvs_ui::element::LabAtlas::new([2; 32], [1; 2], vec![255; 4]).unwrap());
    std::sync::Arc::make_mut(&mut out.lab_portraits).insert(format!("{A}#ready"), picture.clone());
    let [ready, wait] = ["@mark:0", "@mark:1"].map(|s| w.lit(s));
    spawn_buff(&mut w, f, ready, 0., None, Some(f), false, None).unwrap();
    let mut check = |w: &mvs_sim::World, now: f64, opacity: f64| {
        out.clear();
        hud.observe(w, &[], now, now);
        hud.draw(&frame, &mut fonts, &mut out);
        let widget = hud.painted();
        let (_, t) = widget.iter().find(|(name, _)| name == &owner).unwrap();
        let root = t.ids().find(|&id| t.widget(id).name == "ThisUI IronGiant Hover").unwrap();
        let bar = t.widget(t.find_in(root, "WBP_QuadProgress")).mid.as_ref().unwrap();
        assert_eq!(bar.scalars.iter().find(|(k, _)| k == "Percentage").unwrap().1, 0.75);
        let left = t.widget(t.find_in(root, "LeftSideIcon"));
        assert_eq!(left.opacity, opacity);
        assert!(out.elements.iter().any(|e| matches!(&e.element, mvs_ui::element::Element::Mesh(m)
            if m.tint[3] > 0. && m.lab_atlas.as_ref().is_some_and(|p| std::sync::Arc::ptr_eq(p, &picture)))));
    };
    check(&w, 1.0, 1.0);
    let waiting = spawn_buff(&mut w, f, wait, 5., None, Some(f), false, None).unwrap();
    check(&w, 1.1, 0.4);
    mvs_sim::combat::buffs::end_buff(&mut w, f, waiting);
    check(&w, 1.2, 1.0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn hud_only_picture_is_required_scoped_and_hashed() {
    use serde_json::{Value, json};
    use std::fs;
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = super::fixture::presented("meter-picture", &store);
    let path = dir.0.join("a/presentation.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["hud"]["meter"] = json!("1");
    fs::write(path, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(dir.read().unwrap_err().contains("unknown HUD picture 1"));
    let icon = dir.0.join("a/fighter.1.png");
    fs::write(&icon, b"bad").unwrap();
    assert!(dir.read().unwrap_err().contains("unknown HUD picture 1"));
    let write = |shade| {
        let mut png = png::Encoder::new(fs::File::create(&icon).unwrap(), 1, 1);
        png.set_color(png::ColorType::Rgba);
        png.write_header().unwrap().write_image_data(&[shade; 4]).unwrap();
    };
    write(32);
    let before = dir.read().unwrap();
    write(96);
    let after = dir.read().unwrap();
    let id = format!("{}#1", super::A);
    // The pause menu's lightweight catalog omits HUD-only art.
    assert!(!super::discover(&dir).portraits().contains_key(&id));
    assert_ne!(before.portraits()[&id], after.portraits()[&id]);
    assert_eq!(before.0[0].play, after.0[0].play);
    assert_ne!(before.0[0].visual, after.0[0].visual);
}
