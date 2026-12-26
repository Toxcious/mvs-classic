//! The port's own package views. Only the match loader's registered simulations use the native poser.
use std::sync::Arc;

use mvs_sim::World;
use mvs_sim::fighter::FighterId;

use super::{MeshMap, Presentations, Rec, ViewPoser};
use crate::anim::Clips;
use crate::presentation::Presentation;
use crate::skins::{self, FighterDraws};
use crate::{Error, Result};

impl ViewPoser {
    /// Like [`Self::new`], with this match's loaded package views.
    pub fn new_with_packages(store: &mvs_store::Store, world: &World, packages: &Presentations) -> Result<Self> {
        Self::new_local_with_packages(store, world, 0, false, &skins::ViewPrefs::default(), packages)
    }

    /// Like [`Self::new_local`]. A package without a registered view keeps its separate Lab drawing path.
    pub fn new_local_with_packages(
        store: &mvs_store::Store,
        world: &World,
        me: usize,
        online: bool,
        prefs: &skins::ViewPrefs,
        packages: &Presentations,
    ) -> Result<Self> {
        for key in packages.keys() {
            if !mvs_data::is_package_key(key)
                || !world.data.chars.get(key).is_some_and(|d| mvs_sim::package::has_simulation(d))
            {
                return Err(Error::Format { what: key.clone(), why: "no matching package simulation".into() });
            }
        }
        Self::make(store, world, me, online, prefs, packages.clone())
    }

    pub(super) fn separate_view(&self, w: &World, f: FighterId) -> bool {
        let key = w.names.str(w.fighter(f).ch);
        mvs_data::is_package_key(key) && !self.packages.contains_key(key)
    }
}

impl Rec {
    /// Bind the presentation to this skin's rig after its body, parts and clips have loaded.
    pub(crate) fn bind_package(
        &mut self,
        presentation: &Arc<Presentation>,
        cd: &mvs_data::CharData,
        clips: &mut Clips,
        draws: &FighterDraws,
        meshes: &MeshMap,
    ) -> Result<()> {
        presentation.check_tags(cd)?;
        if let Some(name) = mvs_sim::package::charge_clip(cd) {
            let clip = clips
                .get(name)
                .filter(|&i| clips.clips[i].additive && !self.view.rig.tracked(i).is_empty())
                .ok_or_else(|| Error::Format {
                    what: format!("{} charge animation", self.key),
                    why: format!("expected an additive sequence for {name} on this mesh"),
                })?;
            self.rage_shirt = Some(clip);
        }
        presentation.bind(self, clips, draws, meshes)?;
        self.presentation = Some(presentation.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::package::{Definition, lab_world};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn ghosts_and_blackout_follow_the_same_screen_for_separate_and_roster_views() {
        use crate::ghost::Ghost::{Hidden, Outline, Shown};
        use mvs_sim::world::own_rules::{GHOST_BEAT, GHOST_FLASH};

        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store: skipped");
            return;
        };
        let key = "mod.test.capsule";
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let setup = MatchSetup {
            players: [key, "shaggy"].map(|k| MatchPlayer { character: Some(k.into()), ..Default::default() }).into(),
            mutators: vec!["Chaos_Ghosts".into(), "Chaos_Blackout".into()],
            ..Default::default()
        };
        let def = Definition::new(key, Default::default()).unwrap();
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        for (me, online, expected) in [
            (0, true, [Outline, Hidden]),
            (1, true, [Hidden, Outline]),
            (2, true, [Hidden, Hidden]),
            (0, false, [Outline, Outline]),
        ] {
            let mut poser = ViewPoser::new_local(&store, &w, me, online, &skins::ViewPrefs::default()).unwrap();
            let states = |p: &ViewPoser, w: &World| [0, 1].map(|i| p.ghost(w, w.players[i]));
            w.flow.tick = GHOST_FLASH;
            poser.place(&w);
            assert_eq!(states(&poser, &w), expected);
            let pools = crate::blackout::blackout(&w, &poser, 1.).unwrap().pools;
            assert_eq!(pools.len(), expected.iter().filter(|&&g| g != Hidden).count());
            let mut bodies = Vec::new();
            poser.present(&w, 1., &mut bodies, &mut Vec::new());
            assert_eq!(bodies.len(), 1, "only the roster fighter has a native view");
            assert!(bodies[0].hidden);
            assert_eq!(bodies[0].outline, expected[1] == Outline);

            w.flow.tick = GHOST_BEAT;
            poser.place(&w);
            assert_eq!(states(&poser, &w), [Shown, Shown]);
            assert_eq!(crate::blackout::blackout(&w, &poser, 1.).unwrap().pools.len(), 2);
        }
    }

    #[test]
    fn a_registry_cannot_replace_a_roster_view_or_take_over_a_simple_package() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store: skipped");
            return;
        };
        let key = "mod.test.capsule";
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let players = [key, "shaggy"].map(|k| MatchPlayer { character: Some(k.into()), ..Default::default() });
        let setup = MatchSetup { players: players.to_vec(), ..Default::default() };
        let def = Definition::new(key, Default::default()).unwrap();
        let w = lab_world(data, 7, &setup, &[def]).unwrap();
        let poser = ViewPoser::new_with_packages(&store, &w, &Presentations::new()).unwrap();
        assert!(poser.rec_for(w.players[0]).is_none());
        assert_eq!(poser.rec_for(w.players[1]).unwrap().key, "shaggy");
        let point = poser.hud_point(&w, w.players[0], 1.).unwrap();
        assert_eq!(point.mesh_scale, f64::from(mvs_sim::fighter::capsule_half(&w, w.players[0])));
        for id in ["shaggy", key, "mod.test.absent"] {
            let packages = Presentations::from([(id.into(), Arc::new(Presentation::default()))]);
            let error = ViewPoser::new_with_packages(&store, &w, &packages).unwrap_err();
            assert!(matches!(error, Error::Format { what, .. } if what == id));
        }
    }
}
