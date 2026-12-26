//! Project the existing view's socket transforms and blend nodes as ordinary
//! settings. The draw key identifies a static mesh in this fixture's own table.
use serde_json::{Value, json};

pub(super) fn project(d: &mvs_data::CharData, _store: &mvs_store::Store) -> Value {
    let tag = d.def.sub_meshes.iter().find(|t| t.as_str() == "rockmesh").unwrap();
    let clip = d.fighter.paths.clips.keys().find(|k| k.ends_with("_SandwichEquipPose")).unwrap();
    let wrist = "fml_un_R_wrist";
    // Same UE transforms as the two attachments in mvs-view's reference view.
    json!({
        "head":[{"bone":"fml_un_C_head","factor":1.0}],
        "charge_glow":true,
        "hold":{"clip":clip,"bone":wrist,"blend":0.1},
        "props":[{
            "tag":tag, "draw":"Sandwich", "bone":wrist, "scale":[1,1,1],
            "right":{
                "socket_location":[25.813492,28.431526,-30.903633],
                "socket_rotation":[73.69679,98.19702,43.3367],
                "location":[12.786961,41.10062,-19.221163],
                "rotation":[34.80478,-30.491438,-45.83111]
            },
            "left":{
                "attachment":{
                    "socket_location":[-11.206309,-19.18257,36.68803],
                    "socket_rotation":[-9.847083,151.51851,-107.495544],
                    "location":[-25.034094,-18.119926,-38.365807],
                    "rotation":[-22.031128,-6.207018,42.770645]
                },
                "flip":[-1,-1,-1]
            }
        }]
    })
}
