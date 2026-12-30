//! Classic's online choices in WBP_MatchOptions and the artwork in WBP_GameModeCard.

use serde_json::Value;

use super::{CHECK_ON, GameModeCard};
use crate::menu::controller::Cx;
use crate::menu::custom_text::modes;
use crate::menu::list_look::{CREAM, TITLE_FACE, add, block, label, plain, sized};
use crate::menu::widgets::controls::{find, wd};
use crate::slate::{HAlign, Margin, VAlign, Vis};

/// One style is available. The game's multi-queue instruction goes in the style bar's place.
pub(super) fn heading(cx: &mut Cx<'_>) {
    let panel = find(cx, "CanvasPanel_0");
    let title = label(cx, "QueueHeading", TITLE_FACE, 38.0, CREAM);
    let title_text = cx.view.game_text("3D25F1534A58EF2302E5D29ECCA02C8E").to_owned();
    let w = wd(cx, title);
    w.text = title_text;
    w.anchors = [0.5, 0.0, 0.5, 0.0];
    w.align = [0.5, 0.5];
    w.auto_size = true;
    w.offsets.t = 190.0;
    w.vis = Vis::Collapsed;
    add(cx, panel, title);
    let footer = find(cx, "VerticalBox_0");
    wd(cx, footer).align[0] = 0.5;
    let selected = find(cx, "SelectedLabel");
    let w = wd(cx, selected);
    w.text = modes::SELECTED.to_owned();
    w.pad.r = 18.0;
}

/// Deviation: the playable Chaos queue uses Create Lobby's fighter artwork over Sky Arena
/// in place of the construction signs baked into Casual. Load and draw the same material.
pub(super) fn foreground(p: &Value) -> Option<&str> {
    if p.get("ModeOverride").and_then(Value::as_str) == Some("Casual") {
        Some("MI_TextureColorBlend_CreateLobby")
    } else {
        p.get("MaterialChar")?.as_str().filter(|s| !s.is_empty())
    }
}

/// Fit both faces inside each narrow card. The centre is relative to the card, the
/// height is relative to its current height, including the expansion on focus.
fn crop(p: &Value) -> Option<([f64; 2], f64, f64)> {
    Some(match p.get("MatchKey")?.as_str()? {
        "2v2shuffle" => ([0.44, 0.525], 0.99, 0.0),
        "1v1shuffle" => ([0.5, 0.52], 0.94, 0.0),
        "2v2casual" => ([0.485, 0.461], 0.99, 10.0),
        "ffashuffle" => ([0.44, 0.49], 0.96, 0.0),
        _ => return None,
    })
}

pub(super) fn fit_art(cx: &mut Cx<'_>, width: f64, height: f64) {
    let Some(([x, y], scale, angle)) = crop(cx.view.tree().props(cx.w)) else { return };
    let chars = find(cx, "CharTextures");
    let art = &mut wd(cx, chars).transform;
    art.scale = [scale * height / width, scale];
    art.translation = [(x - 0.5) * width, (y - 0.5) * height];
    art.angle = angle;
    if GameModeCard::mode_override(cx) == "Casual" {
        let bg = find(cx, "BackgroundArt");
        let map = &mut wd(cx, bg).transform;
        map.scale = [1.26 * height / width, 1.26];
        map.translation[1] = 0.12 * height;
    }
}

pub(super) fn setup_card(cx: &mut Cx<'_>, p: &Value) {
    if crop(p).is_none() {
        return;
    }
    // Keep cursor parallax on Char1. Its parent holds the crop so moving the cursor
    // never resets the framing. Do not apply the original material's crop as well.
    let chars = find(cx, "CharTextures");
    wd(cx, chars).pad = Margin::default();
    for (key, value) in [("XOffset", 0.0), ("YOffset", 0.0), ("Zoom", 1.0)] {
        GameModeCard::mat_scalar(cx, "Char1", key, value);
    }
    if GameModeCard::mode_override(cx) == "Casual" {
        let bg = find(cx, "BackgroundArt");
        wd(cx, bg).pad = Margin::default();
        chaos_rule(cx);
    }

    // Continue the selected card's gold top edge around the clipped picture. The
    // three sides share SelectedGroup's visibility and the card's existing shear.
    let group = find(cx, "SelectedGroup");
    for (h, v) in [(HAlign::Left, VAlign::Fill), (HAlign::Right, VAlign::Fill), (HAlign::Fill, VAlign::Bottom)] {
        let edge = sized(cx, "SelectedEdge", 8.0, 8.0);
        let w = wd(cx, edge);
        w.h_align = h;
        w.v_align = v;
        let color = block(cx, "Gold", CHECK_ON);
        add(cx, edge, color);
        add(cx, group, edge);
    }
}

fn chaos_rule(cx: &mut Cx<'_>) {
    let column = find(cx, "VerticalBox_0");
    let row = plain(cx, "HorizontalBox", "ChaosRule");
    wd(cx, row).h_align = HAlign::Center;
    for (name, text, color, gap) in
        [("Rule", modes::CHAOS_RULE, CREAM, 0.0), ("Interval", modes::CHAOS_INTERVAL, CHECK_ON, 6.0)]
    {
        let part = label(cx, name, TITLE_FACE, 24.0, color);
        let w = wd(cx, part);
        w.text = text.to_owned();
        w.pad.l = gap;
        w.shadow_offset = [2.0, 3.0];
        w.shadow_color = [0.0, 0.0, 0.0, 0.55];
        add(cx, row, part);
    }
    add(cx, column, row);
}
