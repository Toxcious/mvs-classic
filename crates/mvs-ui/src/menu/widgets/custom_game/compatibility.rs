//! Custom lobby file checks. Stages unavailable to the current group stay in the rotation.

use std::collections::BTreeMap;

#[allow(clippy::wildcard_imports)]
use super::*;

type MapPick = (String, mvs_protocol::weather::Weather);

#[derive(Debug)]
pub(super) struct StageEdit {
    original: Vec<String>,
    hidden: Vec<(usize, MapPick)>,
}

impl CustomGame {
    /// A promoted leader may lack a stage, or a new team split may close it. The picker
    /// returns only open stages, so remember which ones the leader could never untick.
    pub(super) fn hidden_stages(&self, board: &stage_select::places::Board) -> Option<StageEdit> {
        let l = self.lobby();
        // An offline leader must be able to replace a rotation that lacks a required zone.
        if self.local() || !l.net().is_some_and(NetLobby::has_proposal) {
            return None;
        }
        let hidden: Vec<_> = l
            .enabled_maps()
            .iter()
            .enumerate()
            .filter(|(_, name)| !board.picked.contains(*name))
            .map(|(i, name)| (i, (name.clone(), l.weather_of(name))))
            .collect();
        (!hidden.is_empty()).then(|| StageEdit { original: l.enabled_maps().to_vec(), hidden })
    }

    pub(super) fn confirm_maps(&mut self, mut picks: Vec<MapPick>) {
        if let Some(edit) = self.stage_edit.take() {
            if !self.can_edit() || self.lobby().enabled_maps() != edit.original {
                return;
            }
            // At the limit, leave room for every explicit pick before restoring hidden stages in order.
            let room = mvs_protocol::agreement::MAX_STAGES.saturating_sub(picks.len());
            for (i, row) in edit.hidden.into_iter().take(room) {
                picks.insert(i.min(picks.len()), row);
            }
        }
        self.set_map_picks(&picks);
    }

    pub(super) fn waiting_to_watch(&self) -> bool {
        let l = self.lobby();
        self.busy() && l.rules().is_spectator(l.my_id())
    }

    pub(super) fn skipped_stages(&self) -> BTreeMap<String, String> {
        let Some(n) = self.lobby().net() else { return BTreeMap::new() };
        let off = n.disabled_mods().iter().filter(|k| k.kind == mvs_protocol::fighters::ModKind::Stage);
        self.lobby()
            .enabled_maps()
            .iter()
            .chain(off.map(|k| &k.id))
            .filter_map(|map| n.stage_problem(map).map(|why| (map.clone(), why)))
            .collect()
    }

    pub(super) fn refresh_compatibility(&self, cx: &mut Cx<'_>) {
        if self.lobby().net().is_none() {
            return;
        }
        let maps = self.lobby().enabled_maps();
        let skipped = self.skipped_stages();
        for (&w, map) in self.map_thumbs.iter().take(MAP_THUMBNAILS).zip(maps) {
            let why = skipped.get(map).map(String::as_str);
            cx.visit::<CustomGameMapThumbnail, _>(w, |t, cx| t.set_availability(cx, why));
        }
        if let Some(w) = cx.view.manager.get_modal(stage_select::MODAL_ID) {
            cx.visit::<StageSelect, _>(w, |m, cx| m.set_skipped(cx, skipped));
        }
    }
}
