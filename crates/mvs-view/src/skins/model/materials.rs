//! A model can vary an imported surface's existing parameters. Only the normal
//! material instance reaches the renderer. Shader data stays in the player's store.

use super::{asset, budget, names};
use crate::frame::MaterialRef;
use mvs_data::fighter::Map;
use mvs_material::{Entry, TextureBind, material::TextureType};
use mvs_store::{Cosmetics, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Parameters {
    scalars: Map<f32>,
    vectors: Map<[f32; 4]>,
    textures: Map<String>,
}

impl Parameters {
    pub(super) fn validate(&self, path: &str) -> Result<(), String> {
        names("parameters.scalars", &self.scalars, 64)?;
        names("parameters.vectors", &self.vectors, 64)?;
        names("parameters.textures", &self.textures, 32)?;
        if !asset(path) || self.textures.values().any(|v| !asset(v)) {
            return Err(format!("model.parameters.{path} expected local material and texture references"));
        }
        if self.scalars.values().chain(self.vectors.values().flatten()).any(|x| !(x.abs() <= 65535.)) {
            return Err(format!("model.parameters.{path} value outside -65535..65535"));
        }
        if self.scalars.is_empty() && self.vectors.is_empty() && self.textures.is_empty() {
            return Err(format!("model.parameters.{path} empty override"));
        }
        Ok(())
    }

    fn check(&self, path: &str, m: &mvs_material::Material) -> Result<(), String> {
        for n in self.scalars.keys() {
            if !m.uniforms.scalars.iter().any(|s| &s.name == n) {
                return Err(format!("model.parameters.{path} unknown scalar {n}"));
            }
        }
        for n in self.vectors.keys() {
            if !m.uniforms.vectors.iter().any(|s| &s.name == n) {
                return Err(format!("model.parameters.{path} unknown vector {n}"));
            }
        }
        for n in self.textures.keys() {
            if !m.uniforms.textures.iter().find(|t| &t.name == n).is_some_and(|t| {
                t.texture_type == TextureType::Texture2d && !matches!(t.texture, TextureBind::RenderTarget { .. })
            }) {
                return Err(format!("model.parameters.{path} expected a 2D texture parameter {n}"));
            }
        }
        Ok(())
    }

    fn instance(self, path: &str) -> MaterialRef {
        MaterialRef {
            path: path.into(),
            scalars: self.scalars.into_iter().map(|(k, v)| (k.into(), v)).collect(),
            vectors: self.vectors.into_iter().map(|(k, v)| (k.into(), v)).collect(),
            textures: self.textures.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
        }
    }
}

pub(super) fn bind(
    parameters: &Map<Parameters>,
    paths: &BTreeSet<String>,
    store: &Store,
    assets: &Cosmetics,
) -> Result<Map<Parameters>, String> {
    budget(store, "material", paths, 64)?;
    let mut bound = Map::new();
    let mut textures = BTreeSet::new();
    for (name, p) in parameters {
        let path = assets.expand("material", name).map_err(|e| e.to_string())?;
        if !paths.contains(&path) {
            return Err(format!("model.parameters.{name} unused material"));
        }
        let mut p = p.clone();
        for s in p.textures.values_mut() {
            *s = assets.expand("texture", s).map_err(|e| e.to_string())?;
            textures.insert(s.clone());
        }
        bound.insert(path, p);
    }
    let pack = store.kind("material").map_err(|e| e.to_string())?;
    for path in paths {
        let Entry::Material(m) = mvs_material::read_entry(&pack, path).map_err(|e| e.to_string())? else {
            return Err(format!("model {path} is the global shader cache"));
        };
        if m.state.domain != "MD_Surface" {
            return Err(format!("model material {path} is not a surface"));
        }
        if let Some(p) = bound.get(path) {
            p.check(path, &m)?;
        }
    }
    if !textures.is_empty() {
        budget(store, "texture", &textures, 512)?;
        let pack = store.kind("texture").map_err(|e| e.to_string())?;
        for path in textures {
            let b = pack.bytes(&path).map_err(|e| e.to_string())?;
            // MVTX v1 kind, as in mvs-render assets::upload_texture.
            if b.len() < 18
                || !b.starts_with(b"MVTX\x01\x00")
                || b[7] & 2 != 0
                || u16::from_le_bytes([b[12], b[13]]) > 1
                || b[14] == 0
            {
                return Err(format!("model texture {path} is not a 2D texture"));
            }
        }
    }
    Ok(bound)
}

/// Read the typed, already resolved parameters from our generated fighter entry.
pub(crate) fn parameters(entry: &serde_json::Value) -> Result<Map<MaterialRef>, String> {
    let p: Map<Parameters> = serde_json::from_value(entry["parameters"].clone()).map_err(|e| e.to_string())?;
    Ok(p.into_iter()
        .map(|(path, v)| {
            let m = v.instance(&path);
            (path, m)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parameter_tables_accept_local_textures_and_bounded_values_only() {
        let mut p: Parameters = serde_json::from_value(json!({
            "scalars":{"Glow":2.5}, "vectors":{"Tint":[1,0,0,1]}, "textures":{"Albedo":"$asset/red"}
        }))
        .unwrap();
        p.validate("$asset/cloth").unwrap();
        assert!(p.validate("/Game/cloth").is_err());
        p.textures["Albedo"] = "/Game/not_local".into();
        assert!(p.validate("$asset/cloth").is_err());
        p.textures.clear();
        p.vectors["Tint"][0] = f32::NAN;
        assert!(p.validate("$asset/cloth").is_err());
        assert!(serde_json::from_value::<Parameters>(json!({"shader":"ignored"})).is_err());
    }

    #[test]
    fn view_instances_have_independent_parameters() {
        let p = parameters(&json!({"parameters":{
            "cloth":{"scalars":{"Glow":2.5},"vectors":{"Tint":[1,0,0,1]},"textures":{"Albedo":"red"}}
        }}))
        .unwrap();
        let mut m = p["cloth"].clone();
        crate::pose::set_scalar(&mut m, "Glow", 1.);
        assert_eq!(m.scalars[0].1, 1.);
        assert_eq!(p["cloth"].scalars[0].1, 2.5);
        assert_eq!(&*m.textures[0].1, "red");
        assert_eq!(m.vectors[0].1, [1., 0., 0., 1.]);
    }
}
