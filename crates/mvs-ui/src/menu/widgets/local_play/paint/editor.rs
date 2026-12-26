//! Reuse the slot's own interactors and selection events in the two lobby dialogs.
use super::*;

const COSMETICS_BODY: Rect = [260., 220., 1400., 720.];
const NAME_BODY: Rect = [670., 430., 580., 310.];

pub(super) fn body(step: i32) -> Rect {
    if step == super::super::COSMETICS { COSMETICS_BODY } else { NAME_BODY }
}

// Keep every control under its original user widget so find_in, focus and
// event handlers still work. Both step roots are overlays.
pub(in super::super) fn arrange(cx: &mut Cx<'_>, slot: WidgetId, step: WidgetId, name: bool) {
    let background = cx.view.tree().find_in(slot, "background");
    let header = cx.view.tree().find_in(slot, "panelHeader");
    wd(cx, header).vis = Vis::Collapsed;
    wd(cx, background).vis = if name { Vis::Collapsed } else { Vis::HitTestInvisible };
    wd(cx, background).pad.l = 580.;
    // The full player card has a fixed portrait height. Both dialogs instead
    // fill their assigned rectangle, independent of the portrait's desired size.
    let actions = cx.view.tree().find_in(slot, "panelActions");
    wd(cx, actions).vis = Vis::Collapsed;
    for key in ["SizeBox_1", "stateContainer"] {
        let container = cx.view.tree().find_in(slot, key);
        wd(cx, container).fill = 1.;
        wd(cx, container).v_align = VAlign::Fill;
        wd(cx, container).pad = Margin::default();
    }
    wd(cx, step).v_align = VAlign::Fill;
    wd(cx, step).pad = Margin::default();
    let root = cx.view.tree().find_in(step, "Overlay_0");
    let [_, _, width, height] = if name { NAME_BODY } else { COSMETICS_BODY };
    let mut place = |key: &str, [x, y, w, h]: Rect| {
        let id = cx.view.tree().find_in(step, key);
        cx.view.tree_mut().add(root, id);
        let item = wd(cx, id);
        item.h_align = HAlign::Fill;
        item.v_align = VAlign::Fill;
        item.pad = Margin { l: x, t: y, r: width - x - w, b: height - y - h };
        id
    };
    if name {
        let glyphs = place("UI_GlyphEntries", [165., 36., 250., 139.]);
        place("buttonReady", [40., 214., 500., 64.]);
        wd(cx, glyphs).transform.scale = [1.25; 2];
        let old = cx.view.tree().find_in(step, "VerticalBox_92");
        wd(cx, old).vis = Vis::Collapsed;
    } else {
        place("equipperBanner", [90., 102., 140., 140.]);
        place("equipperRingout", [350., 102., 140., 140.]);
        for (i, key) in ["equipperTaunt1", "equipperTaunt2", "equipperTaunt3", "equipperTaunt4"].iter().enumerate() {
            place(key, [36. + i as f64 * 130., 368., 118., 118.]);
        }
        place("UI_ButtonMain", [36., 614., 508., 64.]);
        let chooser = place("UI_CollectionChooser", [580., 0., 820., 720.]);
        let old = cx.view.tree().find_in(step, "VerticalBox_48");
        wd(cx, old).vis = Vis::Collapsed;
        for key in ["primaryList", "secondaryList"] {
            let list = cx.view.tree().find_in(chooser, key);
            cx.view.tree_mut().set_prop(list, "Force Grid Columns", serde_json::json!(5));
        }
        let pointer = cx.view.tree().find_in(chooser, "Pointer");
        wd(cx, pointer).vis = Vis::Collapsed;
        let scroll = cx.view.tree().find_in(chooser, "ScrollSizeBox");
        wd(cx, scroll).pad.b = 64.;
    }
}

impl Frame<'_, '_> {
    pub(super) fn editor(&mut self, id: usize, step: i32) {
        let [x, y, w, h] = body(step);
        let cosmetics = step == super::super::COSMETICS;
        let title = if cosmetics { words::COSMETICS.to_owned() } else { self.beta(beta_text::NAME) };
        self.image(self.layout.backdrop(), None, alpha(col(NAVY), 0.84));
        self.shadow([x, y - 90., w, h + 90.]);
        self.image([x, y, w, h], None, col(0x101f46));
        self.image([x, y - 90., w, 90.], None, col(0x293968));
        self.plate([x + 22., y - 74., 84., 58.], player_color(id));
        self.label([x + 22., y - 74., 84., 58.], &words::player(id), 36., col(NAVY));
        self.label([x + 120., y - 90., w - 240., 90.], &title, 40., WHITE);
        if cosmetics {
            let [banner, ringout] = [beta_text::BANNER, beta_text::RINGOUT].map(|k| self.beta(k));
            self.label([x + 36., y + 36., 248., 50.], &banner, 31., WHITE);
            self.label([x + 296., y + 36., 248., 50.], &ringout, 31., WHITE);
            self.label([x + 36., y + 302., 508., 50.], words::TAUNTS, 31., WHITE);
        }
    }
}
