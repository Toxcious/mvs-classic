//! Project the drawn components of the reference into package-local roles.
use mvs_data::{CharData, Props, Value};
use serde_json::json;

fn vector(c: &Props, property: &str, fallback: f64) -> [f64; 3] {
    let value = c.get(property).and_then(Value::as_obj);
    ["X", "Y", "Z"].map(|k| value.and_then(|v| v.get(k)).and_then(Value::as_f64).unwrap_or(fallback))
}

pub(super) fn project(d: &CharData, _store: &mvs_store::Store) -> serde_json::Value {
    let actors = d.fighter.actors.as_ref().expect("reference actors");
    let component = |class: &str, key: &str| {
        let c = actors[class].components[key].as_obj().expect("mesh component");
        assert_eq!(c["StaticMesh"].as_str(), Some("Sandwich"));
        json!({
            "draw": c["StaticMesh"],
            "location": vector(c, "RelativeLocation", 0.),
            "scale": vector(c, "RelativeScale3D", 1.),
        })
    };
    let item = component("Item_Sandwich_C", "Geo");
    json!({
        "@throw": component("ShaggySandwichProjectile_C", "StaticMesh"),
        "@heavy": component("ShaggyRageSandwichProjectile_C", "StaticMesh"),
        "@held": item,
        "@drop": item,
    })
}
