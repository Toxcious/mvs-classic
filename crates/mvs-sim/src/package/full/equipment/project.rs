//! Developer-only conversion of the imported pawn's attachment settings.
use super::*;

pub(in crate::package::full) fn project(d: &CharData) -> Attachment {
    let pawn = &d.fighter.pawn;
    let pack = pawn["NoJerryTauntOverride"].as_obj().unwrap();
    let [row] = pack["Overrides"].as_arr().unwrap() else { panic!("expected one taunt override") };
    let row = row.as_obj().unwrap();
    Attachment {
        tag: "jerrymesh".into(),
        cooldown_slot: Some(4),
        taunt: Some(Taunt {
            priority: from_value(pack["Priority"].clone()).unwrap(),
            aerial: row["AerialMove"].as_bool().unwrap(),
            attack: from_value(row["Attack"].clone()).unwrap(),
        }),
        wall: Some(Wall {
            anchor: "socket:Jerry_Location_Socket".into(),
            probe: "socket:jerry_un_C_spine_d".into(),
            reach: pawn["JerryOffsetMax"].as_f64().unwrap(),
        }),
        cues: Some(Cues {
            socket: "socket:jerry_un_C_spine_a".into(),
            started: "sfx_cha_tomandjerry_slingshot_fall".into(),
            complete: "sfx_cha_tomandjerry_slingshot_reappear".into(),
            effect: Some("PS_TomJerryPoof00".into()),
            scale: Some(2.),
        }),
    }
}
