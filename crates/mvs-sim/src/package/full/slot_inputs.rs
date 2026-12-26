//! Inputs for the shared slot graph walk. The graph lives in the bound
//! character data. Its timed blends and player clocks belong to each pawn.
use crate::{
    Real, World,
    chars::CharState,
    fighter::{
        FighterId,
        anim::{
            SlotMix,
            slot_blend::{has_players, slot_blend_reset, slot_players_reset},
        },
        moves::is_falling,
    },
    names::Name,
};
use mvs_data::CharData;

const INPUTS: &str = "@slot_inputs";

pub(super) fn initial(d: &CharData) -> Option<Box<SlotMix>> {
    d.fighter.pawn.get(INPUTS)?;
    Some(Box::new(SlotMix {
        slot_blend: Some(Default::default()),
        slot_players: has_players(&d.fighter.slot_holds.graph).then(Default::default),
        ..Default::default()
    }))
}

pub(super) fn slot_mix(w: &World, f: FighterId) -> Option<&SlotMix> {
    let CharState::Package(v) = &w.fighter(f).cs else { return None };
    v.mix.as_deref()
}

pub(super) fn slot_mix_mut(w: &mut World, f: FighterId) -> Option<&mut SlotMix> {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return None };
    v.mix.as_deref_mut()
}

/// A dead pawn stops posing. Its anim instance survives a stock loss.
pub(super) fn death(w: &mut World, f: FighterId) {
    if let Some(m) = slot_mix_mut(w, f) {
        m.slot_mix.clear();
    }
}

/// A new match starts a new anim instance, including every timed list.
pub(super) fn match_reset(w: &mut World, f: FighterId) {
    let Some(m) = slot_mix_mut(w, f) else { return };
    m.slot_mix.clear();
    if let Some(b) = &mut m.slot_blend {
        slot_blend_reset(b);
    }
    if let Some(p) = &mut m.slot_players {
        slot_players_reset(p);
    }
}

/// Moving and falling are live reads (as in the shared fighter graphs).
/// A visibility selector driving a linked anim set uses the set's sample
/// from before montage notifies, so both walks see the same branch.
pub(super) fn slot_input(w: &World, f: FighterId, input: Name) -> Real {
    let Some(source) =
        w.char_data(f).fighter.pawn.get(INPUTS).and_then(|v| v.as_obj()?.get(w.names.str(input))?.as_str())
    else {
        return Real::NAN;
    };
    let pawn = w.fighter(f);
    let flag = |on: bool| if on { 1. } else { 0. };
    match source {
        "true" => 1.,
        "false" => 0.,
        "moving" => flag(pawn.body.vx != 0.),
        "falling" => flag(is_falling(w, f)),
        "axis_x" => pawn.controls.inp.x,
        "axis_y" => pawn.controls.inp.y,
        "mirror_x" => -pawn.controls.inp.x,
        "mirror_y" => -pawn.controls.inp.y,
        "actor_aim" => super::equipment::aim(w, f),
        "actor_aim_inverse" => -super::equipment::aim(w, f),
        "actor_control" => flag(super::equipment::control(w, f)),
        "actor_mirror" => flag(super::equipment::mirror(w, f)),
        _ => {
            if let Some(tag) = source.strip_prefix("visible:") {
                return flag(super::motion::visible(w, f, tag));
            }
            if let Some(index) = source.strip_prefix("word:").and_then(|s| s.parse::<usize>().ok()) {
                let word = crate::package::script::word(w, f, index);
                return crate::math::narrow(f64::from(word));
            }
            Real::NAN
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{package::script::Values, state::hash_of};
    use mvs_data::{Value, fighter::SlotGraphNode};

    #[test]
    fn only_a_slot_graph_adds_blend_state_to_the_rollback_copy() {
        let mut d = crate::package::body("mod.test.slots", Default::default());
        assert!(initial(&d).is_none());
        d.fighter.pawn.insert(INPUTS.into(), Value::Obj(Default::default()));
        let m = initial(&d).unwrap();
        assert!(m.slot_blend.is_some() && m.slot_players.is_none());
        d.fighter.slot_holds.graph.nodes.push(SlotGraphNode::Seq {
            node: "rest".into(),
            anim: None,
            rate: 1.,
            start: 0.,
            looping: true,
            player: 0,
            ignore: None,
            opts: None,
        });
        let mut values = Values::default();
        values.mix = initial(&d);
        let saved = values.clone();
        let m = values.mix.as_mut().unwrap();
        m.slot_players.as_mut().unwrap().frame = 3;
        m.slot_blend.as_mut().unwrap().last.push(1);
        assert_ne!(hash_of(&values), hash_of(&saved));
        values.clone_from(&saved);
        assert_eq!(hash_of(&values), hash_of(&saved));
        assert_eq!(values.mix.unwrap().slot_players.unwrap().frame, 0);
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn slot_walk_reads_the_current_pawn_and_rewinds_timed_blends() {
        use crate::{
            MatchSetup,
            fighter::anim,
            package::{Definition, lab_world, reference_source},
            setup::MatchPlayer,
        };
        use std::sync::Arc;
        const ID: &str = "mod.test.walk";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
        let d = Arc::make_mut(&mut def.0);
        let keys =
            ["moving", "falling", "axis_x", "axis_y", "mirror_x", "mirror_y", "visible:rockmesh", "true", "false"];
        d.fighter.pawn.insert(INPUTS.into(), Value::Obj(keys.map(|s| (s.into(), Value::Str(s.into()))).into()));
        let g = &mut d.fighter.slot_holds.graph;
        g.root = 0;
        g.cached = None;
        g.nodes = vec![
            SlotGraphNode::Bool {
                node: "switch".into(),
                input: Some("moving".into()),
                value: false,
                blend: vec![0.1; 2],
                poses: vec![1, 2],
                opts: None,
            },
            SlotGraphNode::Src { node: "moving_pose".into(), kind: "base".into() },
            SlotGraphNode::Src { node: "still_pose".into(), kind: "base".into() },
        ];
        let setup = MatchSetup {
            players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        let (f, other) = (w.players[0], w.players[1]);
        let other_start = hash_of(slot_mix(&w, other).unwrap());
        let pawn = w.fighter_mut(f);
        pawn.controls.inp.x = 0.25;
        pawn.controls.inp.y = -0.75;
        pawn.body.vx = 0.;
        pawn.body.on_floor = false;
        pawn.life.dead = 0.;
        pawn.moves.move_none = false;
        pawn.vis.invisible = false;
        pawn.hit.kb_mode = true;
        let tag = w.lit("rockmesh");
        anim::set_sub_mesh(&mut w, f, tag, true);
        let inputs = |w: &World| keys.map(|key| slot_input(w, f, w.lit(key)));
        assert_eq!(inputs(&w), [0., 0., 0.25, -0.75, -0.25, 0.75, 1., 1., 0.]);
        w.fighter_mut(f).hit.kb_mode = false;
        anim::set_sub_mesh(&mut w, f, tag, false);
        assert_eq!(inputs(&w)[1], 1.);
        assert_eq!(inputs(&w)[6], 0.);
        anim::slot_graph_tick(&mut w, f, 1.);
        let weight = |w: &World| slot_mix(w, f).unwrap().slot_blend.as_ref().unwrap().w[0];
        assert_eq!(weight(&w), 0.);
        let saved = w.clone();
        w.fighter_mut(f).body.vx = -1.;
        anim::slot_graph_tick(&mut w, f, 1.);
        assert!(weight(&w) > 0. && weight(&w) < 1.);
        assert_eq!(hash_of(slot_mix(&w, other).unwrap()), other_start);
        let before = weight(&w);
        slot_mix_mut(&mut w, f).unwrap().slot_mix.push(Default::default());
        death(&mut w, f);
        assert!(slot_mix(&w, f).unwrap().slot_mix.is_empty());
        assert_eq!(weight(&w), before);
        match_reset(&mut w, f);
        assert!(slot_mix(&w, f).unwrap().slot_blend.as_ref().unwrap().w.is_empty());
        w.clone_from(&saved);
        assert_eq!(weight(&w), 0.);
    }
}
