//! Exercise the two selectors that share the character grid and information panel.

use mvs_ui::bundle::{FighterInfo, RosterEntry};
use mvs_ui::element::{Element, ElementList, LabAtlas};
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::MenuInput;
use mvs_ui::menu::screens::lab_selectors::GridItemList;
use mvs_ui::menu::{MenuScreen, MenuView};
use mvs_ui::slate::{Vis, WidgetId};

pub fn packages(view: &mut MenuView) -> Vec<RosterEntry> {
    let mut rows = ["mod.test.first", "mod.test.second"].map(|id| RosterEntry {
        slug: id.into(),
        display_name: id.rsplit('.').next().unwrap().into(),
        fighter: Some(id.into()),
        portrait: id.into(),
        collections_portrait: Some(id.into()),
        difficulty: "Medium".into(),
        ..Default::default()
    });
    rows[0].class = "Mage".into();
    rows[0].property = "Sample".into();
    rows[0].kind = "Hybrid".into();
    rows[0].experimental = true;
    rows[0].difficulty = "Low".into();
    view.set_packages(rows.iter().map(|r| (r.clone(), FighterInfo::default())).collect());
    rows.to_vec()
}

pub fn check_focus(s: &mut MenuScreen, run: &mut MenuRun<'_>, root: WidgetId, panel: &str, mut now: f64) {
    let tree = s.view.tree();
    let grid = tree.find_in(root, "CharacterGrid");
    let ty = tree.find_in(tree.find_in(root, panel), "UI_CharacterTypeInfo");
    let tiles = s.view.controller::<GridItemList>(grid).unwrap().items();
    let mut baseline = None;
    let portrait = std::sync::Arc::new(LabAtlas::new([1; 32], [1; 2], vec![255; 4]).unwrap());
    let mut out = ElementList::default();
    std::sync::Arc::make_mut(&mut out.lab_portraits).insert("mod.test.first".into(), portrait.clone());
    // The Lab harness ticks its widgets without painting them.
    s.frame(run, &[], now, &mut out);
    let mut idle = None;
    for key in ["shaggy", "mod.test.first", "mod.test.second", "shaggy"] {
        // A grid's focus_index emits a selection event even in cursor mode, when the
        // tile itself never gets focus. Hover the painted tile as a player would.
        let list = s.view.controller::<GridItemList>(grid).unwrap();
        let tile = tiles[list.index_for_data(|d| d.roster().and_then(|r| r.fighter.as_deref()) == Some(key)).unwrap()];
        let tree = s.view.tree();
        let i = tree.find_in(tile, "UI_InteractorP0");
        let paint = tree.painted(tile).expect("a painted tile");
        let [a, b, c, d, e, f] = paint.transform;
        let [w, h] = paint.size;
        let x = e + 0.5 * (w * a + h * c);
        let y = f + 0.5 * (w * b + h * d);
        // The first point alone does not count as mouse movement.
        for input in [Some(MenuInput::MouseMove { x: x - 10., y }), Some(MenuInput::MouseMove { x, y }), None, None] {
            now += 1. / 60.;
            out.clear();
            s.frame(run, input.as_slice(), now, &mut out);
        }
        assert!(s.view.manager.interactor(i).is_some_and(|st| st.is_focused), "failed to hover {key}");
        let color = out
            .elements
            .iter()
            .find_map(|e| {
                let Element::Material(tile) = &e.element else { return None };
                let atlas = tile.material.lab_portrait.as_ref()?;
                if !std::sync::Arc::ptr_eq(atlas, &portrait) {
                    return None;
                }
                tile.material.vectors.iter().find(|(k, _)| k == "QuadColor").map(|(_, v)| *v)
            })
            .expect("the custom portrait uses a character tile material");
        if key == "mod.test.first" {
            assert_ne!(idle.unwrap(), color, "focus kept the inactive backing");
        } else {
            assert_eq!(*idle.get_or_insert(color), color, "focus left a stale backing");
        }
        let tree = s.view.tree();
        // The highlight inside an individual tile can animate on focus.
        let panel = tree.find_in(grid, "gridPanelBase");
        let paint = tree.painted(panel).expect("a painted character grid");
        let cells: Vec<_> = tiles.iter().map(|&tile| tree.arranged(tile)).collect();
        let (original, rects) = baseline.get_or_insert_with(|| (paint, cells.clone()));
        assert_eq!(*original, paint, "the grid moved on {key}");
        assert_eq!(*rects, cells, "the tiles moved on {key}");
        let vis = if key == "mod.test.second" { Vis::Hidden } else { Vis::Visible };
        assert_eq!(tree.widget(ty).vis, vis, "the class line on {key}");
    }
}
