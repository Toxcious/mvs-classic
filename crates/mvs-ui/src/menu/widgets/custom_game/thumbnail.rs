//! WBP_CustomGameMapThumbnail.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- WBP_CustomGameMapThumbnail ----------

/// A map of the lobby's rotation: display only (no click handler). Construct loads the soft MapData: the thumbnail
/// (the label stays Collapsed as in the tree) and the name as the tip of its own UI_TooltipTarget, shown while the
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
}

impl Controller for CustomGameMapThumbnail {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let fc = find(cx, "UI_FocusedCommon");
        let i = find(cx, "UI_Interactor");
        focus_frame(cx, fc, i);
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        let label = find(cx, "mapLabel");
        let Some(m) = self.map_data.clone() else {
            let icon = find(cx, "mapIcon");
            wd(cx, icon).vis = Vis::Hidden;
            wd(cx, label).text.clone_from(&self.missing_name);
            wd(cx, label).vis = Vis::SelfHitTestInvisible;
            return;
        };
        wd(cx, label).text = m.data.display_name.clone();
        // @590-897: Offset (45, 45), Center
        let tt = find(cx, "UI_TooltipTarget");
        let name = weather_tip(&m.data.display_name, self.weather);
        cx.visit::<TooltipTarget, _>(tt, |t, _| t.params = tooltip_params(&name, true, 45.0, 45.0, 10));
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
