//! Developer proof only. Read the player's local look, giving each referenced asset a package name.

use super::*;
use crate::skins::{FighterDraws, Variant, filed};

impl Model {
    pub fn project(d: &CharData, draws: &FighterDraws, mut asset: impl FnMut(&str, &str) -> String) -> Self {
        let f = &d.fighter;
        let meshes = f.paths.meshes.iter().map(|(k, p)| (k.clone(), asset("mesh", p))).collect();
        let clips = f.paths.clips.iter().map(|(k, p)| (k.clone(), asset("animation", p))).collect();
        let mut slots = |materials: Vec<Option<String>>| {
            materials.into_iter().map(|m| asset("material", &m.expect("material slot"))).collect::<Vec<_>>()
        };
        let mut skins = Map::new();
        let mut armor = Map::new();
        let components = filed(f);
        for (id, s) in f.skins.as_ref().expect("skin table") {
            let look = draws.look(id).expect("skin draws");
            let mut mesh = |key: &str, name: &str| {
                let mut set = |v| slots(draws.set(id, key, v).expect("skin variant"));
                let local = set(Variant::Local);
                let skinned = draws.skin_slots[id][key]["skinned"]
                    .as_array()
                    .map(|v| v.iter().map(|b| b.as_bool().expect("skinned flag")).collect())
                    .unwrap_or_else(|| vec![false; local.len()]);
                Mesh {
                    mesh: name.into(),
                    materials: Materials {
                        red: set(Variant::Red),
                        blue: set(Variant::Blue),
                        menu: set(Variant::Menu),
                        local,
                        skinned,
                    },
                }
            };
            let mut parts = Map::new();
            for part in &look.sub_meshes {
                let key = &part.key;
                let (tags, _) = &components[&key.to_ascii_lowercase()];
                if tags.iter().any(|t| t == "PrimaryMesh") {
                    armor.insert(key.clone(), Armor::Primary);
                } else if tags.iter().any(|t| t == "RecieveArmor") {
                    armor.insert(key.clone(), Armor::Receive);
                }
                parts.insert(key.clone(), mesh(key, &part.mesh));
            }
            skins.insert(
                id.clone(),
                Costume {
                    body: mesh("", &look.mesh),
                    parts,
                    slug: Some(s.slug.clone()),
                    preview_idle: s.preview_idle.clone(),
                    homescreen_idle: s.homescreen_idle.clone(),
                    intro: s.intro_montage.clone(),
                    victory: s.victory_montage.clone(),
                    defeat: s.defeat_montage.clone(),
                    scale: s.scale.clone(),
                    character_scale: s.character_scale,
                    lighting: s.lighting.clone(),
                },
            );
        }
        let mut actors = Map::new();
        for (k, a) in draws.actors.as_object().into_iter().flatten() {
            let (path, materials) = draws.actor(k, None).expect("actor");
            let mesh = f.paths.meshes.iter().find(|(_, p)| **p == path).expect("actor mesh").0.clone();
            let materials = slots(materials);
            let variants = a
                .get("variants")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .flatten()
                .map(|(v, s)| (v.clone(), slots(draws.drawn(s))))
                .collect();
            actors.insert(k.clone(), Actor { mesh, materials, variants });
        }
        let virtual_bones = f
            .skeleton
            .virtual_bones
            .iter()
            .flatten()
            .filter_map(|(k, b)| {
                let changed = match (&b.constraint, b.modify.as_deref().unwrap_or_default()) {
                    (Some(c), []) => Follow::Constraint(c.clone()),
                    (None, [m]) => Follow::Modify(Box::new(m.clone())),
                    (None, []) => return None,
                    _ => panic!("unsupported virtual bone {k}"),
                };
                Some((k.clone(), changed))
            })
            .collect();
        Self {
            default: f.skin.name.clone(),
            meshes,
            clips,
            skins,
            actors,
            armor,
            virtual_bones,
            parameters: Map::new(),
        }
    }
}
