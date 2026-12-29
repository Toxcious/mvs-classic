//! Short captions for building directly on the stage.

use mvs_sim::sandbox::build::Kind;

pub const OBJECTS: &str = "OBJECTS";
pub const CHOOSE: &str = "CHOOSE";
pub const SELECT: &str = "SELECT";
pub const FIRST: &str = "PLACE FIRST";
pub const SECOND: &str = "PLACE SECOND";

pub fn object(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Block => ("BLOCK", "Drag to stretch a wall, floor or ceiling."),
        Kind::Portal => ("PORTALS", "Place two linked portals for fighters and projectiles."),
        Kind::Accelerator => ("ACCELERATOR", "Speed up projectiles that pass through."),
        Kind::BouncePad => ("BOUNCE PAD", "Launch fighters away from the pad."),
        Kind::Ship => ("SPACESHIP", "Ride a moving platform."),
        Kind::ShieldWall => ("SHIELD WALL", "Block fighters and stop projectiles."),
        Kind::ShieldPlatform => ("SHIELD PLATFORM", "Stand on a shield that stops projectiles."),
        Kind::Trap => ("MOUSETRAP", "Stun and damage fighters on contact."),
        Kind::Jack => ("JACK-IN-THE-BOX", "Damage fighters and launch them away."),
        Kind::Ice => ("ICE PATCH", "Build up ice on fighters in the patch."),
        Kind::Electric => ("ELECTRIC ZONE", "Shock fighters who enter the zone."),
        Kind::Tunnel => ("TUNNELS", "Launch fighters and projectiles out of the other tunnel."),
    }
}

pub const DRAW: &str = "DRAW";
pub const AIM: &str = "AIM";
pub const EDGE: &str = "NEXT EDGE";
pub const NUDGE: &str = "NUDGE";
pub const RESIZE: &str = "RESIZE";
pub const ROTATE: &str = "ROTATE";
pub const DUPLICATE: &str = "DUPLICATE";
pub const ERASE: &str = "ERASE";
pub const HOLD_ERASE: &str = "HOLD TO ERASE";
pub const REDO: &str = "REDO";
pub const NEXT: &str = "NEXT OBJECT";
pub const SNAP_ON: &str = "SNAP ON";
pub const SNAP_OFF: &str = "SNAP OFF";
pub const CANCEL: &str = "CANCEL";
pub const PLACE: &str = "PLACE";
pub const RELEASE: &str = "RELEASE TO PLACE";
pub const D_PAD: &str = "D-pad";
pub const RIGHT_STICK: &str = "Right stick";

pub fn orientation(kind: Kind, turns: u8) -> String {
    let name = object(kind).0;
    if turns == 0 { name.to_owned() } else { format!("{name} {}\u{b0}", u16::from(turns) * 90) }
}

pub fn dimensions(size: [f32; 2]) -> String {
    let [w, h] = size.map(|n| (n * 100.).round() / 100.);
    format!("BLOCK {w} \u{d7} {h}")
}

pub fn placed(count: usize) -> String {
    format!("{count} PLACED")
}
