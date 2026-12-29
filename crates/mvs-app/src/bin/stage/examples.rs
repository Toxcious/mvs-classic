//! Editable example sources. The WAT and the trial stay beside the published files.

use std::{fs, path::Path};

use mvs_stage::{logic, package};
use serde_json::json;

use super::Result;

pub(super) fn create(folder: &Path, id: &str, name: &str, example: &str) -> Result<()> {
    match example {
        "moonbridge" => package::copy_moonbridge(folder, id, name)?,
        "blank" => package::blank(folder, id, name)?,
        "landing" => package::landing(folder, id, name)?,
        "switchyard" => logic::make_switchyard(folder, id, name)?,
        other => {
            return Err(format!("unknown --example {other}, choose blank, landing, moonbridge or switchyard").into());
        }
    }
    let mut test = json!({
        "ticks":600, "seed":7, "shape":"1v1",
        "inputs":[
            {"tick":1,"player":1,"keys":""}, {"tick":1,"player":2,"keys":""},
            {"tick":30,"player":1,"keys":"attack"}, {"tick":31,"player":1,"keys":""},
            {"tick":92,"player":1,"keys":"left"}, {"tick":110,"player":1,"keys":""}
        ]
    });
    if example == "switchyard" {
        test["expect"] = json!([
            {"phase":1,"signal":1},{"phase":2,"object":"span","centidegrees":4500},
            {"phase":3,"signal":2,"object":"span","active":false},
            {"signal":3,"object":"span","active":true},
            {"hazards":false,"tick":400,"object":"sweep","active":false},
            {"hazards":true,"tick":360,"signal":4,"object":"sweep","active":true}
        ]);
    }
    fs::write(folder.join("trial.json"), serde_json::to_vec_pretty(&test)?)?;
    Ok(())
}
