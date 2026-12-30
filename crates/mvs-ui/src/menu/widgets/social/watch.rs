//! The lobby's spectator invitation. Keep the SocialInviteModal's list, actions, focus and scroll handling.

use serde_json::json;

use super::{STATUS_LINE, SocialList};
use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text::seats;
use crate::menu::widgets::controls::{find, quad_color, wd};
use crate::menu::widgets::custom_game::CODE_SHOWN_ICON;
use crate::menu::widgets::lobby_chat::{linear, plain};
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

const GOLD: Rgba = [1.0, 0.74, 0.025, 1.0];
const AQUA: Rgba = [0.28, 0.77, 0.74, 1.0];
const CARD: Rgba = [0.026, 0.036, 0.089, 1.0];

/// Only an outgoing invite from a spectator seat carries the role. The receiving player sees an ordinary invite.
pub(super) fn picker(cx: &mut Cx<'_>) -> WidgetId {
    let panel = find(cx, "SizeBox_75");
    let w = wd(cx, panel);
    w.w_override = 1100.0;
    w.h_override = 1040.0;
    for (name, colour) in [
        ("panelBG", [0.009, 0.013, 0.032, 1.0]),
        ("WBP_Quadrilateral", [0.038, 0.042, 0.269, 1.0]),
        ("WBP_Quadrilateral_1", [0.066, 0.077, 0.535, 1.0]),
    ] {
        let part = find(cx, name);
        quad_color(cx, part, colour);
    }

    let column = find(cx, "VerticalBox_119");
    wd(cx, column).pad = Margin { l: 90.0, t: 38.0, r: 90.0, b: 126.0 };
    let head = plain(
        cx,
        "HorizontalBox",
        "WatchHeading",
        json!({}),
        json!({ "HorizontalAlignment": "HAlign_Center", "Padding": { "Bottom": 90 } }),
        "VerticalBoxSlot",
    );
    cx.view.tree_mut().insert(column, head, Some(0));
    let eye = plain(
        cx,
        "Image",
        "WatchEye",
        json!({ "Brush": { "ImageSize": { "X": 76, "Y": 76 } } }),
        json!({ "VerticalAlignment": "VAlign_Center", "Padding": { "Right": 22 } }),
        "HorizontalBoxSlot",
    );
    wd(cx, eye).tex = Some(CODE_SHOWN_ICON.to_owned());
    wd(cx, eye).color = GOLD;
    cx.view.tree_mut().add(head, eye);
    let title = find(cx, "TextBlock_219");
    let w = wd(cx, title);
    w.text = seats::INVITE_TO_WATCH.into();
    w.font_size = 56.0;
    w.shadow_color = [0.005, 0.01, 0.04, 1.0];
    w.shadow_offset = [0.0, 5.0];
    w.pad = Margin::default();
    w.v_align = VAlign::Center;
    cx.view.tree_mut().add(head, title);

    let actions = find(cx, "actionsContainer");
    let invite = find(cx, "buttonInvite");
    wd(cx, invite).pad = Margin { l: 28.0, ..Margin::default() };
    wd(cx, invite).fill = 1.65;
    cx.view.tree_mut().add(actions, invite);
    let list = find(cx, "UI_SocialList_friends");
    cx.visit::<SocialList, _>(list, |l, cx| l.set_header_text(cx, seats::ONLINE));
    let header = cx.view.tree().find_in(list, "HorizontalBox_1");
    wd(cx, header).pad = Margin::default();
    let label = cx.view.tree().find_in(list, "labelHeader");
    wd(cx, label).font_size = 24.0;
    wd(cx, label).color = [1.0; 4];
    let count = plain(
        cx,
        "TextBlock",
        "SpectatorsSelected",
        json!({
            "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": 24 },
            "ColorAndOpacity": { "SpecifiedColor": linear(AQUA) },
        }),
        json!({ "VerticalAlignment": "VAlign_Center" }),
        "HorizontalBoxSlot",
    );
    cx.view.tree_mut().add(header, count);
    count
}

fn backing(cx: &mut Cx<'_>, name: &str, colour: Rgba) -> WidgetId {
    let panel = plain(
        cx,
        "Border",
        name,
        json!({ "Background": {}, "BrushColor": linear(colour) }),
        json!({ "VerticalAlignment": "VAlign_Fill", "HorizontalAlignment": "HAlign_Fill" }),
        "OverlaySlot",
    );
    wd(cx, panel).vis = Vis::HitTestInvisible;
    panel
}

/// A selection square over the row's click target. The original checkmark still follows the selected account
/// when a list reply reuses this row.
pub(super) fn row(cx: &mut Cx<'_>) {
    let status = find(cx, STATUS_LINE);
    wd(cx, status).vis = Vis::Collapsed;
    if cx.view.tree().find_opt(cx.w, "WatchRow").is_some() {
        return;
    }
    let panel = find(cx, "mainPanel");
    let card = backing(cx, "WatchRow", CARD);
    cx.view.tree_mut().insert(panel, card, Some(0));
    let focus = find(cx, "UI_FocusedCommon");
    wd(cx, focus).vis = Vis::HitTestInvisible;
    let outline = cx.view.tree().find_in(focus, "Wobbler");
    quad_color(cx, outline, [1.0; 4]);
    let hover = find(cx, "WBP_Quadrilateral");
    wd(cx, hover).pad = Margin::default();
    let size = find(cx, "sizeContainer");
    wd(cx, size).h_override = 116.0;
    let row = cx.w;
    wd(cx, row).pad = Margin { b: 12.0, ..Margin::default() };
    let icon = find(cx, "icon");
    wd(cx, icon).brush_w = 104.0;
    wd(cx, icon).brush_h = 104.0;
    let name = find(cx, "username");
    wd(cx, name).font_size = 28.0;
    let content = find(cx, "HorizontalBox_30");
    wd(cx, content).pad = Margin { l: 6.0, r: 96.0, ..Margin::default() };

    let target = find(cx, "targetContent");
    let tick = find(cx, "selectedIndicator");
    let box_size = plain(
        cx,
        "SizeBox",
        "WatchCheck",
        json!({ "WidthOverride": 52, "HeightOverride": 52,
                "bOverride_WidthOverride": true, "bOverride_HeightOverride": true }),
        json!({ "HorizontalAlignment": "HAlign_Right", "VerticalAlignment": "VAlign_Center",
                "Padding": { "Right": 24 } }),
        "OverlaySlot",
    );
    wd(cx, box_size).vis = Vis::HitTestInvisible;
    cx.view.tree_mut().add(target, box_size);
    let layers = plain(cx, "Overlay", "WatchCheckLayers", json!({}), json!({}), "SizeBoxSlot");
    cx.view.tree_mut().add(box_size, layers);
    let edge = backing(cx, "WatchCheckEdge", AQUA);
    let inside = backing(cx, "WatchCheckInside", CARD);
    wd(cx, inside).pad = Margin { l: 3.0, t: 3.0, r: 3.0, b: 3.0 };
    wd(cx, tick).h_align = HAlign::Fill;
    wd(cx, tick).v_align = VAlign::Fill;
    for w in [edge, inside, tick] {
        cx.view.tree_mut().add(layers, w);
    }
    let gold = backing(cx, "WatchChecked", GOLD);
    cx.view.tree_mut().insert(tick, gold, Some(0));
    let icon = find(cx, "selectedicon");
    wd(cx, icon).color = [0.01, 0.02, 0.03, 1.0];
    wd(cx, icon).h_align = HAlign::Center;
    wd(cx, icon).v_align = VAlign::Center;
}
