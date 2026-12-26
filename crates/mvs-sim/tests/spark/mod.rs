//! Same Spark files and real Tap contacts in the roster and rollback tests.
use mvs_sim::{
    InputState, World,
    package::{Definition, Guard, Profile, script},
};

pub const SQUALL_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/squall/fighter.wasm");
pub const SQUALL: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/squall/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/squall/moves/main.toml"),
);

pub const RALLY_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/rally/fighter.wasm");
pub const RALLY: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/rally/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/rally/moves/main.toml"),
);

pub const ECLIPSE_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/eclipse/fighter.wasm");
pub const ECLIPSE: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/eclipse/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/eclipse/moves/main.toml"),
);

pub const ORBIT_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/orbit/fighter.wasm");
pub const ORBIT: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/orbit/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/orbit/moves/main.toml"),
);

pub const WINCH_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/winch/fighter.wasm");
pub const WINCH: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/winch/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/winch/moves/main.toml"),
);

pub const PRISM_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/prism/fighter.wasm");
pub const PRISM: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/prism/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/prism/moves/main.toml"),
);

pub const RELAY_WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/relay/fighter.wasm");
pub const RELAY: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/relay/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/relay/moves/main.toml"),
);

pub const WASM: &[u8] = include_bytes!("../../../../examples/lab-fighters/spark/fighter.wasm");
pub const SPARK: (&str, &str) = (
    include_str!("../../../../examples/lab-fighters/spark/fighter.toml"),
    include_str!("../../../../examples/lab-fighters/spark/moves/main.toml"),
);

/// The manifest's id and its definition. The app's resolver owns the manifest's other fields.
pub fn package((manifest, moves): (&str, &str), wasm: &[u8]) -> (String, Definition) {
    let mut m: serde_json::Value =
        serde_json::from_slice(&mvs_fighter_format::author::header_text(manifest).unwrap()).unwrap();
    let fields = m.as_object_mut().unwrap();
    let id = fields["id"].as_str().unwrap().to_owned();
    let state = fields.remove("state").map_or_else(Vec::new, |g| serde_json::from_value(g).unwrap());
    let guards: Vec<Guard> = fields.remove("guards").map_or_else(Vec::new, |g| serde_json::from_value(g).unwrap());
    let config = fields.remove("script");
    for key in ["format", "id", "version", "name", "moves", "rig", "bindings"] {
        fields.remove(key);
    }
    let profile: Profile = serde_json::from_value(m).unwrap();
    let mut definition = Definition::new(&id, profile).unwrap().with_state(state, guards).unwrap();
    if let Some(config) = config {
        definition = definition.with_script(serde_json::from_value(config).unwrap(), wasm).unwrap();
    }
    // Helpers and timelines have source-only names. Resolve their slots exactly as in the Lab.
    let lowered;
    let moves = if moves == ORBIT.1 || moves == ECLIPSE.1 {
        let folder = if moves == ORBIT.1 { "orbit" } else { "eclipse" };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/lab-fighters")
            .join(folder)
            .join("fighter.toml");
        lowered = mvs_fighter_format::author::load(&path).unwrap().1;
        lowered.as_str()
    } else {
        moves
    };
    (id, definition.with_moves(moves).unwrap())
}

pub fn special() -> InputState {
    InputState { special: true, ..Default::default() }
}

pub fn burst(w: &World) {
    let a = w.players[0];
    let m = w.fighter(a).montages.montage.as_ref().unwrap();
    assert_eq!(w.names.str(m.montage.name), "@mod.example.spark.Burst");
    let r = script::inspect(w, a).unwrap();
    assert!(r.calls > 0 && !r.disabled);
    assert!(w.fighter(a).controls.prev.special, "activation consumes the edge");
    assert_eq!(r.words, &[0; 18]);
}

/// Stand the target back up in range after each launch. All damage comes from
/// the real attack. Wait for recovery before the next press.
pub fn in_range(w: &mut World) {
    let [a, b] = [w.players[0], w.players[1]];
    let floor = w.fighter(a).body.y;
    for (f, x, facing) in [(a, 0., 1.), (b, 94., -1.)] {
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
        body.y = floor;
        body.prev_y = floor;
        body.vx = 0.;
        body.vy = 0.;
        body.facing_dir = facing;
    }
    w.fighter_mut(b).stats.damage = 0.;
}

pub fn tap(w: &mut World, mut step: impl FnMut(&mut World, InputState)) {
    in_range(w);
    for i in 0..45 {
        step(w, InputState { attack: i == 0, ..Default::default() });
    }
}
