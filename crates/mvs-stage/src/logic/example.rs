//! Switchyard's editable example. Its public scene nodes follow the same object names as the logic.

use crate::{BoxSpec, PlatformSpec, logic, package};
use serde_json::json;
use std::{fs, path::Path};

pub fn make_switchyard(folder: &Path, id: &str, name: &str) -> Result<(), String> {
    package::landing(folder, id, name)?;
    switchyard(folder).map_err(|e| format!("Switchyard: {e}"))?;
    package::load(folder).map(|_| ())
}

fn switchyard(folder: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut layout = package::load(folder)?.layout;
    // The first player can hit the switch from the ground in the sample trial.
    for start in &mut layout.spawns {
        if start.tag.as_deref() == Some("Player1") {
            start.loc[1] = 550.0;
            start.loc[2] = 110.0;
        }
    }
    layout.solids = vec![serde_json::from_value(json!({
        "id":0,"kind":"box","name":"span","center":[0,0,350],"halfExtent":[160,300,20],
        "flags":2043,"profile":"Floor"
    }))?];
    layout.platforms = [("leftLift", 600.0, 180.), ("rightLift", -600.0, 500.)]
        .into_iter()
        .map(|(name, y, z)| PlatformSpec {
            name: name.into(),
            bx: BoxSpec { center: Some([0., y, z]), half_extent: Some([160., 130., 16.]), ..Default::default() },
            moving: None,
            rise: None,
            drift: None,
        })
        .collect();
    let metal = "/Game/Panda_Main/Maps/M008/Materials/M008_MetalTrim_A_01_M.M008_MetalTrim_A_01_M";
    let gold = "/Game/Panda_Main/Maps/M008/Materials/M008_GoldTrim_A_01_M.M008_GoldTrim_A_01_M";
    let scene = json!({
        "version":1,
        "nodes":[
            {"id":"bridge","object":"span","half":[160,300,20],"at":[0,0,350],"material":metal},
            {"id":"liftA","object":"leftLift","half":[160,130,16],"at":[0,600,180],"material":gold},
            {"id":"liftB","object":"rightLift","half":[160,130,16],"at":[0,-600,500],"material":gold},
            {"id":"button","object":"switch","half":[30,60,100],"at":[-120,500,105],"material":gold},
            {"id":"ram","object":"sweep","half":[90,70,60],"at":[0,0,70],"material":metal}
        ],
        "lights":[
            {"at":[90,500,200],"radius":340,"color":[6.0,0.12,0.05],"phase":1,"object":"switch"},
            {"at":[120,0,350],"radius":480,"color":[6.0,0.12,0.05],"phase":1,"object":"span"},
            {"at":[90,0,120],"radius":300,"color":[4.0,0.45,0.02],"object":"sweep"}
        ]
    });
    let sound = json!({
        "layers":[{"event":"amb_map_m011_bed_wind","gain":-9}],
        "cues":[
            {"event":"sfx_cha_c021_thunderclap_hit","at":[0,500,105],"signal":1},
            {"event":"sfx_cha_garnet_hit_lightningbolt","at":[0,0,350],"signal":2},
            {"event":"sfx_cha_steven_emote_wipegem_sparkle","at":[0,0,350],"signal":3},
            {"event":"sfx_cha_c021_lightning_strike_preliminary_hit","at":[0,0,100],"signal":4}
        ]
    });
    let manifest = folder.join("stage.toml");
    let mut text = fs::read_to_string(&manifest)?;
    text.push_str(
        r#"
scene = "scene.json"
audio = "audio.json"
logic = "logic.json"

[script]
api = 1
module = "stage.wasm"
"#,
    );
    fs::write(folder.join("scene.json"), serde_json::to_vec_pretty(&scene)?)?;
    fs::write(folder.join("audio.json"), serde_json::to_vec_pretty(&sound)?)?;
    fs::write(folder.join("logic.json"), serde_json::to_vec_pretty(&logic::switchyard())?)?;
    fs::write(folder.join("stage.wat"), logic::SWITCHYARD_SCRIPT)?;
    fs::write(folder.join("stage.wasm"), logic::switchyard_script())?;
    fs::write(folder.join("layout.json"), serde_json::to_vec_pretty(&layout)?)?;
    fs::write(manifest, text)?;
    Ok(())
}
