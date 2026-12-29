//! WBP_CustomGameMapThumbnail.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- WBP_CustomGameMapThumbnail ----------

/// A map of the lobby's rotation: display only (no click handler). Construct loads the soft MapData: the thumbnail
/// and the name as the tip of its own UI_TooltipTarget, shown while the
/// mouse is on the thumbnail.
#[derive(Debug, Default)]
pub struct CustomGameMapThumbnail {
    pub map_data: Option<MapInfo>,
    pub missing_name: String,
    /// (the port's own) The leader's weather pick of the map: a second line of the tip (`weather_tip`).
    pub weather: Weather,
}

/// (the port's own) A thumbnail's tip: the map's name, and under it the leader's weather pick when it is not the
/// map's own.
pub fn weather_tip(name: &str, weather: Weather) -> String {
    let ix = |ids: &[&str], id: &str| ids.iter().position(|x| *x == id).unwrap_or(0);
    let time = ix(&TimePick::ALL.map(TimePick::id), weather.time.id());
    let sky = ix(&SkyPick::ALL.map(SkyPick::id), weather.sky.id());
    match custom_text::weather_line(time, sky) {
        line if line.is_empty() => name.to_string(),
        line => format!(
            "{name}
{line}"
        ),
    }
}

impl CustomGameMapThumbnail {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGameMapThumbnail::default())
    }

    /// Keep the name behind the picture so a missing or dimmed image still identifies the stage.
    /// The original SizeBox keeps long names from changing the number of tiles per row.
    fn add_backing(cx: &mut Cx<'_>) {
        let size = find(cx, "SizeBox_1");
        let picture = find(cx, "ScaleBox_0");
        let label = find(cx, "mapLabel");
        let stack = lobby_chat::plain(cx, "Overlay", "MapLayers", json!({}), json!({}), "SizeBoxSlot");
        let back = lobby_chat::plain(
            cx,
            "Border",
            "MapBacking",
            json!({"Background": {}, "BrushColor": lobby_chat::linear(lobby_chat::box_outline())}),
            json!({}),
            "OverlaySlot",
        );
        let fit = lobby_chat::plain(
            cx,
            "ScaleBox",
            "MapNameFit",
            json!({"StretchDirection": "EStretchDirection::DownOnly"}),
            json!({"Padding": {"Left": 10, "Right": 10}}),
            "OverlaySlot",
        );
        for child in [back, fit] {
            let w = wd(cx, child);
            (w.h_align, w.v_align) = (HAlign::Fill, VAlign::Fill);
        }
        let w = wd(cx, label);
        w.vis = Vis::HitTestInvisible;
        w.pad = Margin::default();
        w.v_align = VAlign::Center;
        let tree = cx.view.tree_mut();
        tree.add(stack, back);
        tree.add(stack, fit);
        tree.add(fit, label);
        tree.add(stack, picture);
        tree.add(size, stack);
    }

    /// Keep a skipped stage in its place. The reason can change as players swap seats.
    pub(super) fn set_availability(&self, cx: &mut Cx<'_>, problem: Option<&str>) {
        let name = self.map_data.as_ref().map_or(&self.missing_name, |m| &m.data.display_name);
        let mut tip = weather_tip(name, self.weather);
        if let Some(reason) = problem {
            tip.push('\n');
            tip.push_str(reason);
        }
        let icon = find(cx, "mapIcon");
        wd(cx, icon).opacity = if problem.is_some() { 0.18 } else { 1.0 };
        let label = find(cx, "mapLabel");
        wd(cx, label).color = if problem.is_some() { LINK_LOCAL } else { crate::menu::list_look::CREAM };
        let tt = find(cx, "UI_TooltipTarget");
        cx.visit::<TooltipTarget, _>(tt, |t, _| t.params = tooltip_params(&tip, true, 45.0, 45.0, 10));
    }
}

impl Controller for CustomGameMapThumbnail {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let fc = find(cx, "UI_FocusedCommon");
        let i = find(cx, "UI_Interactor");
        focus_frame(cx, fc, i);
        Self::add_backing(cx);
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        let label = find(cx, "mapLabel");
        self.set_availability(cx, None);
        let Some(m) = self.map_data.clone() else {
            let icon = find(cx, "mapIcon");
            wd(cx, icon).vis = Vis::Hidden;
            wd(cx, label).text.clone_from(&self.missing_name);
            return;
        };
        wd(cx, label).text = m.data.display_name.clone();
        // Downloaded pictures are held by the lobby until its rotation changes.
        if !m.name.starts_with(mvs_stage::package::MAP_PREFIX) {
            cx.view.load_texture(&m.data.texture);
        }
        let icon = find(cx, "mapIcon");
        let w = wd(cx, icon);
        w.tex = Some(m.data.texture.clone());
        w.vis = Vis::Visible;
    }
}
