//! Snapshot the two trial slots after a simulation step. Use simulation
//! montage time for move coverage even if the rig has no matching clip.
use mvs_sim::{
    World, fighter,
    package::{Reading, debug::Moves, inspect, live_actor_count, script},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn observe(w: &World, moves: Option<&Moves>) -> Value {
    let (a, b) = (w.players[0], w.players[1]);
    let (pawn, foe) = (w.fighter(a), w.fighter(b));
    let mut movement = None;
    let mut frame = None;
    let mut section = None;
    let mut windows = Vec::new();
    let active = pawn.montages.montage.as_ref().filter(|m| !m.ended && !m.terminated);
    let dodge = active.and_then(|m| mvs_sim::package::dodge_clip(w.names.str(m.montage.name)));
    if let Some(m) = active
        && let Some((name, data)) = mvs_sim::package::debug::move_details(w, a, w.names.str(m.montage.name), moves)
    {
        movement = Some(name);
        // Match the inspector's first half-tick mark and clamp the final held pose.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            frame = Some(((m.pos * 60. - 0.5).floor() as u16).min(data.frames - 1));
        }
        for (key, &[start, end]) in &data.windows {
            if (start..end).contains(&m.pos) {
                windows.push(key);
            }
        }
    }
    if let Some(m) = active
        && let Some(md) = fighter::anim::montage_data(w, a, m.montage.name)
    {
        if movement.is_none() && mvs_sim::package::roster_key(w, a) != w.names.str(pawn.ch) {
            movement = Some(w.names.str(m.montage.name));
        }
        section =
            md.sections.get(m.section_index_at(md, m.pos)).map(|s| s.name.as_str()).filter(|name| *name != "Default");
    }

    let mut slots = BTreeMap::new();
    let mut guards = BTreeMap::new();
    for reading in inspect(w, a) {
        match reading {
            Reading::Slot { name, value, .. } => {
                slots.insert(name, value);
            }
            Reading::Guard { name, pass } => {
                guards.insert(name, pass);
            }
        }
    }
    let actors = live_actor_count(w, a);
    let projectiles = w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count();
    let solids = w.runtime_solids.iter().flatten().filter(|s| s.spec < 0 && !s.destroyed).count();
    let display = script::display(w, a);
    let guest = script::inspect(w, a);
    let mut row = json!({
        "items":w.actors.items.iter().filter(|(_,it)|!it.dead).count(),
        "holding_item":pawn.items.held_item.is_some(),
        "move": movement,
        "frame": frame,
        "section": section,
        "windows": windows,
        "slots": slots,
        "guards": guards,
        "damage": pawn.stats.damage,
        "opponent_damage": foe.stats.damage,
        "hitstun": fighter::in_hitstun(w, a),
        "opponent_hitstun": fighter::in_hitstun(w, b),
        "hit_pause": pawn.hit.hitpause > 0.,
        "opponent_hit_pause": foe.hit.hitpause > 0.,
        "dodge": dodge,
        "evading": pawn.evade.evading,
        "invulnerable": fighter::invulnerable(w, a),
        "air_dodges_used": pawn.air.air_evades,
        "grounded": fighter::grounded(w, a),
        "dead": pawn.life.dead > 0.,
        "opponent_dead": foe.life.dead > 0.,
        "facing": pawn.body.facing_dir,
        "form": script::active_form(w, a),
        "form_remaining": display.map(|s| s.remaining),
        "meter": display.map(|s| s.value),
        "actors": actors,
        "projectiles": projectiles,
        "solids": solids,
        "fuel": guest.as_ref().map_or(0, |s| s.fuel),
        "calls": guest.as_ref().map_or(0, |s| s.calls),
        "strikes": guest.as_ref().map_or(0, |s| s.strikes),
        "disabled": guest.as_ref().is_some_and(|s| s.disabled),
        "notice": guest.as_ref().and_then(|s| s.notice),
        "words": guest.as_ref().map(|s| s.words),
    });
    // Keep diagnostics bounded even in item-heavy matches. The count above
    // remains exact. Arena order is stable across a rollback.
    if row["items"] != 0 {
        let poses: Vec<_> = w
            .actors
            .items
            .iter()
            .filter(|(_, item)| !item.dead)
            .take(8)
            .map(|(_, item)| {
                json!({
                    "class":w.names.str(item.cls), "age":item.age,
                    "x":item.x, "y":item.y, "vx":item.vx, "vy":item.vy,
                    "pitch":item.pitch, "facing":item.facing,
                })
            })
            .collect();
        row["item_poses"] = Value::Array(poses);
    }
    let second = foe.montages.montage.as_ref().filter(|m| !m.ended && !m.terminated);
    let hold = pawn.charge.hold_charge.as_ref();
    let abilities: Vec<_> = pawn
        .abilities
        .abilities
        .iter()
        .map(|a| {
            json!({
                "cooldown":a.cooldown, "cd_frames":a.cd_frames,
                "ammo":a.ammo, "ammo_cooldown":a.ammo_cooldown, "ammo_frames":a.ammo_frames,
                "default_cd":a.default_cd, "active_cd":a.active_cd, "ammo_max":a.ammo_max,
            })
        })
        .collect();
    let resources = json!({
        "abilities":abilities,
        "equipped":pawn.pose.equipped.iter().map(|&name| w.names.str(name)).collect::<Vec<_>>(),
        "jumps":pawn.jump.jumps,
        "air_specials":pawn.air.air_specials,
        "air_attack_available":pawn.air.air_attack_available,
        "evade_count":pawn.evade.evade_count,
        "gravity_scale":pawn.moves.gravity_scale,
        "speed_mod":pawn.buffs.speed_mod,
        "charge_pct":pawn.charge.charge_pct,
        "charge_mult":pawn.charge.charge_mult,
        "charge_dmg_mult":pawn.charge.charge_dmg_mult,
        "hold_pack":hold.map(|h| &h.pack),
        "hold_full":hold.map(|h| h.at_max),
        "hold_timer":hold.map(|h| h.timer),
        "hold_ticks":hold.map(|h| h.timer_ticks),
    });
    let positions = json!({
        "montage":active.map(|m| w.names.str(m.montage.name)),
        "montage2":second.map(|m| w.names.str(m.montage.name)),
        "rng":pawn.rng.s,"rng2":foe.rng.s,"world_rng":w.rng.s,
        "time":active.map(|m| m.pos),
        "time2":second.map(|m| m.pos),
        "x":pawn.body.x,"y":pawn.body.y,"vx":pawn.body.vx,"vy":pawn.body.vy,
        "x2":foe.body.x,"y2":foe.body.y,"vx2":foe.body.vx,"vy2":foe.body.vy,
    });
    for group in [resources, positions] {
        if let Value::Object(fields) = group {
            row.as_object_mut().unwrap().extend(fields);
        }
    }
    row
}
