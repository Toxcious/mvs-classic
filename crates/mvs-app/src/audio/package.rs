//! Bind the event references of a full fighter. Only the match's selected
//! events reach the normal post tape. This module never selects a VO row.
use super::{Index, Lists, scopes};
use mvs_data::{CharData, Props, Value};
use mvs_sim::World;
use std::borrow::Cow;

pub(super) fn full(d: &CharData) -> bool {
    mvs_data::is_package_key(&d.key) && d.fighter.pawn.contains_key("@simulation")
}

/// A pooled hit component or a stop action has no fighter emitter. Carry
/// the sample bank's owner separately from the emitter and the stop key.
pub(super) fn detached(owner: i32, event: &str) -> Cow<'_, str> {
    // Ally grants already carry the sending fighter's bank, including the
    // stop event. The physical recipient still supplies the stop key.
    if event.starts_with("pkg_") && !event.contains('#') {
        Cow::Owned(format!("pkg_{owner}#{event}"))
    } else {
        Cow::Borrowed(event)
    }
}

/// An event and its source field. Ignore aliases, tags and asset names:
/// they can have the spelling of an unrelated bank event.
pub(crate) fn references(d: &CharData) -> Vec<(&str, &str)> {
    let f = &d.fighter;
    let s = &d.def.sfx;
    let mut out: Vec<(&str, &str)> = vec![
        ("voice.sfx.jump", &s.jump),
        ("voice.sfx.jumpDouble", &s.jump_double),
        ("voice.sfx.land", &s.land),
        ("voice.sfx.wallAttach", &s.wall_attach),
        ("voice.sfx.wallExit", &s.wall_exit),
        ("voice.sfx.wallJump", &s.wall_jump),
        ("voice.sfx.crouchEnter", &s.crouch_enter),
        ("voice.sfx.crouchExit", &s.crouch_exit),
    ];
    for (field, event) in [
        ("voice.sfx.voJump", &s.vo_jump),
        ("voice.sfx.voLand", &s.vo_land),
        ("voice.sfx.voEvade", &s.vo_evade),
        ("voice.sfx.voDeath", &s.vo_death),
    ] {
        if let Some(name) = event {
            out.push((field, name));
        }
    }
    out.extend(d.def.ability_cooldown_sfx.iter().map(|name| ("voice.ability_cooldown_sfx", name.as_str())));
    out.extend(f.vo.iter().flatten().filter_map(|row| Some(("voice.rows", row.3.as_deref()?))));
    const AUDIO: &str = "Comp_Actor_Audio_Container_GEN_VARIABLE";
    if let Some(p) = f.components.pawn.get(AUDIO).and_then(|c| c.p.as_obj()) {
        fields(&mut out, p, &["VO_Pain"]);
    }
    if let Some(hooks) = f.pawn.get("@simulation").and_then(Value::as_obj) {
        fields(&mut out, hooks, &["charge_start"]);
        if let Some(stops) = hooks.get("charge_stop").and_then(Value::as_arr) {
            out.extend(stops.iter().filter_map(|v| Some(("charge_stop", v.as_str()?))));
        }
    }
    if let Some(cues) = object(&f.pawn, "@attachment").and_then(|a| object(a, "cues")) {
        fields(&mut out, cues, &["started", "complete"]);
    }
    if let Some(rules) = object(&f.pawn, "@decisions") {
        actor_events(&mut out, rules);
    }
    // Actor timelines may share a name with a pawn montage. Both can post.
    let notes = f
        .montages
        .values()
        .chain(f.actor_montages.iter().flat_map(|actors| actors.values()))
        .flat_map(|m| &m.notifies)
        .chain(d.def.seq_notifies.values().flatten());
    for n in notes {
        // Continuous handlers stop by key. AkEvent_End is not a second post.
        if let Some(event) = n.p.get("AkEvent").and_then(Value::as_str) {
            let continuous = matches!(n.cls.as_str(), "Ak_Continuous_C" | "Ak_VO_Effort_Continuous_C");
            out.push((if continuous { "Ak_Continuous" } else { "AkEvent" }, event));
        }
        fields(&mut out, &n.p, &["Ak Charge Sound", "OnHitSound"]);
        if let Some(hit) = object(&n.p, "Hit") {
            fields(&mut out, hit, &["OnHitSound", "OnHitAudio"]);
        }
    }
    for actor in f.actors.iter().flat_map(|actors| actors.values()) {
        fields(
            &mut out,
            &actor.p,
            &[
                "@flight",
                "@fuse_loop",
                "@fuse_bounce",
                "@fuse_impact",
                "@impact",
                "@activate",
                "@appear",
                "@collect",
                "@timeout",
                "@supply_hit",
                "@supply_impact",
                "@supply_return",
                "@supply_reflected",
                "@tether_end_audio",
                "@tether_impact_audio",
                "@tether_close_audio",
                "Ak Death Location",
                "SpawnSound",
                "EndSound",
                "BounceSound",
                "BounceLayer",
                "HomingLoop",
                "HomingStop",
                "FlightLoop",
                "FlightStop",
                "AK_Rock_Explosion",
                "SFX_Pickup",
                "SFX_Pickup_Area",
                "SFX_Drop",
                "SFX_Throw",
                "SFX_Destroy",
            ],
        );
        if let Some(damage) = actor.p.get("HitBoxDamage").and_then(Value::as_obj) {
            fields(&mut out, damage, &["OnHitAudio"]);
        }
        if let Some(blasts) = actor.p.get("@blasts").and_then(Value::as_arr) {
            for hit in blasts.iter().filter_map(Value::as_obj).filter_map(|b| object(b, "hit")) {
                fields(&mut out, hit, &["OnHitAudio"]);
            }
        }
    }
    for buff in f.buffs.iter().flat_map(|buffs| buffs.values()) {
        fields(
            &mut out,
            buff,
            &["@applied", "SFX_Loop_Start", "SFX_Loop_Stop", "SFX_Loop_End", "appear_sound", "vanish_sound"],
        );
        if let Some(hit) = object(buff, "@flight").and_then(|p| object(p, "hit")) {
            fields(&mut out, hit, &["OnHitSound", "OnHitAudio"]);
        }
    }
    out.retain(|(_, name)| !name.is_empty());
    out
}

fn object<'a>(p: &'a Props, key: &str) -> Option<&'a Props> {
    p.get(key)?.as_obj()
}

/// Only inspect declared event slots. In particular, the first loop value
/// is a stop key tag and the explosion name is a particle resource.
fn actor_events<'a>(out: &mut Vec<(&'a str, &'a str)>, rules: &'a Props) {
    let rows = |key: &str| object(rules, key).into_iter().flat_map(Props::values).filter_map(Value::as_obj);
    for row in rows("pilot").chain(rows("relay")) {
        if let Some(fx) = object(row, "feedback") {
            fields(out, fx, &["launch", "impact"]);
            if let Some([_, Value::Str(start), Value::Str(stop)]) = fx.get("looping").and_then(Value::as_arr) {
                out.push(("shot.looping", start));
                out.push(("shot.stop", stop));
            }
        }
        if let Some(event) =
            row.get("reflect_sound").and_then(Value::as_arr).and_then(|a| a.first()).and_then(Value::as_str)
        {
            out.push(("reflect_sound", event));
        }
        for path in ["impact", "collision"] {
            if let Some(hit) = object(row, path).and_then(|c| object(c, "hit")) {
                fields(out, hit, &["OnHitAudio"]);
            }
        }
    }
    for row in rows("strike") {
        fields(out, row, &["bounce_sound", "land_sound"]);
    }
    for row in rows("volley") {
        fields(out, row, &["bounce_sound", "return_sound", "reflected_sound", "hit_sound"]);
    }
    for row in rows("hazard").filter_map(|r| object(r, "sounds")) {
        fields(out, row, &["contact", "timeout", "bait"]);
    }
    for row in rows("life") {
        if let Some(reaction) = object(row, "reaction") {
            fields(out, reaction, &["sound"]);
        }
        if let Some(defeat) = object(row, "defeat") {
            fields(out, defeat, &["voice", "sound"]);
        }
    }
    for strike in rows("tether").filter_map(|r| object(r, "impact")) {
        fields(out, strike, &["close_audio"]);
        for hit in ["hit", "pull_hit"].into_iter().filter_map(|key| object(strike, key)) {
            fields(out, hit, &["OnHitAudio"]);
        }
    }
}

fn fields<'a>(out: &mut Vec<(&'a str, &'a str)>, p: &'a Props, keys: &[&'static str]) {
    for &key in keys {
        if let Some(event) = p.get(key).and_then(Value::as_str) {
            out.push((key, event));
        }
    }
}

fn native(name: &str) -> bool {
    name.starts_with("sfx_") || name.starts_with("vo_") || name.starts_with("ui_")
}

/// Load native references only. The authored event bank is local to the
/// player slot and does not add events to the shared soundbank index.
pub(crate) fn scope(d: &CharData, known: &Index) -> Lists {
    // The shared audio component posts these even if no character-specific
    // montage names them. Keep them loaded when both fighters are packages.
    use mvs_sim::consts as c;
    let shared = [
        c::SFX_FALL_WIND,
        c::SFX_BODY_FALL,
        c::SFX_EVADE,
        c::SFX_RUN_TRAIL,
        c::SFX_WALL_BOUNCE,
        c::SFX_WALL_SLIDE,
        "sfx_shared_combat_smoketrail_start",
        // The shared burn and electric damage handlers post these on the
        // victim even when the attacking package has no matching notify.
        "sfx_shared_combat_firewall_ignite",
        "sfx_cha_reindog_tether_hit",
    ];
    let announcer =
        d.fighter.vo.iter().flatten().map(|r| r.0.to_ascii_lowercase()).filter(|s| s.starts_with("vo_announcer_"));
    scopes::split(
        references(d)
            .into_iter()
            .map(|(_, name)| name.to_ascii_lowercase())
            .chain(shared.into_iter().map(str::to_owned))
            .chain(announcer)
            .filter(|name| native(name) && known.has(name)),
    )
}

/// Validate only the selected presentation packages, against the same
/// imported index the mixer reads. Resolve samples separately by owner.
pub(crate) fn validate<'a>(
    world: &World,
    store: &mvs_store::Store,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), String> {
    let mut index = None;
    for id in ids {
        let Some(d) = world.data.chars.get(id).filter(|d| full(d)) else { continue };
        for (field, event) in references(d) {
            if event.starts_with("pkg_")
                && (5..=96).contains(&event.len())
                && event.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                continue;
            }
            if index.is_none() {
                index = Some(mvs_data::sound::load_init(store).map_err(|why| format!("{id} sound index: {why}"))?);
            }
            let name = event.to_ascii_lowercase();
            if !native(&name) || !index.as_ref().is_some_and(|bank| bank.events.contains_key(&name)) {
                return Err(format!("{id} {field}: unknown fighter sound event {event}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_feedback_checks_the_posted_events_only() {
        let rules: Props = serde_json::from_value(serde_json::json!({
            "pilot":{"1":{"feedback":{"launch":"sfx_launch","looping":["pkg_tag","pkg_air","pkg_cut"],
                "explosion":["pkg_fx",2]},"collision":{"hit":{"OnHitAudio":"pkg_contact"}}}},
            "relay":{"2":{"feedback":{"impact":"pkg_land"},"reflect_sound":["pkg_turn",3]}},
            "strike":{"0":{"bounce_sound":"pkg_bounce","land_sound":"pkg_arrive"}},
            "volley":{"3":{"return_sound":"pkg_return"}},
            "hazard":{"4":{"sounds":{"bait":"pkg_trap"}}},
            "life":{"5":{"reaction":{"sound":"pkg_hurt"},"defeat":{"voice":"vo_loss","sound":"pkg_fall"}}},
            "tether":{"6":{"impact":{"pull_hit":{"OnHitAudio":"pkg_pull"}}}}
        }))
        .unwrap();
        let mut events = Vec::new();
        actor_events(&mut events, &rules);
        assert_eq!(
            events,
            [
                ("launch", "sfx_launch"),
                ("shot.looping", "pkg_air"),
                ("shot.stop", "pkg_cut"),
                ("OnHitAudio", "pkg_contact"),
                ("impact", "pkg_land"),
                ("reflect_sound", "pkg_turn"),
                ("bounce_sound", "pkg_bounce"),
                ("land_sound", "pkg_arrive"),
                ("return_sound", "pkg_return"),
                ("bait", "pkg_trap"),
                ("sound", "pkg_hurt"),
                ("voice", "vo_loss"),
                ("sound", "pkg_fall"),
                ("OnHitAudio", "pkg_pull"),
            ]
        );
    }

    #[test]
    fn detached_events_keep_their_sample_bank_owner() {
        assert_eq!(detached(3, "pkg_strike"), "pkg_3#pkg_strike");
        assert_eq!(detached(1, "pkg_strike"), "pkg_1#pkg_strike");
        assert_eq!(detached(3, "pkg_1#pkg_stop"), "pkg_1#pkg_stop");
        assert!(matches!(detached(2, "sfx_shared_hit"), Cow::Borrowed("sfx_shared_hit")));
        assert!(!native("pkg_strike"));
        assert!(!native("mus_stage"));
        assert!(!native("mix_stop_all"));
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn actor_cues_share_the_scope_and_event_checks() {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let mut d = mvs_data::char_data(&store, "tomandjerry").unwrap();
        let d = std::sync::Arc::make_mut(&mut d);
        let actors = d.fighter.actor_montages.as_mut().unwrap();
        let mut count = 0;
        for n in actors.values_mut().flat_map(|m| &mut m.notifies) {
            if n.cls == "Ak_OneShot_C" {
                let event = if count == 0 { "pkg_actor_only" } else { "sfx_actor_only" };
                n.p.insert("AkEvent".into(), Value::Str(event.into()));
                count += 1;
            }
        }
        assert_eq!(count, 6);
        let events = references(d);
        assert!(events.contains(&("AkEvent", "pkg_actor_only")));
        assert_eq!(events.iter().filter(|(_, s)| *s == "sfx_actor_only").count(), 5);
        let known = Index::new([
            "sfx_actor_only".into(),
            "pkg_actor_only".into(),
            "sfx_shared_combat_firewall_ignite".into(),
            "sfx_cha_reindog_tether_hit".into(),
        ]);
        assert_eq!(
            scope(d, &known).keep,
            ["sfx_actor_only", "sfx_shared_combat_firewall_ignite", "sfx_cha_reindog_tether_hit"]
        );
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn surface_charge_and_pain_are_posted_once_across_rewind() {
        use crate::audio::{Call, MatchAudio};
        use mvs_sim::{
            Event, MatchSetup,
            events::SoundKey,
            package::{Definition, lab_world, reference_source},
            setup::MatchPlayer,
        };
        const ID: &str = "mod.test.sound";
        const CHARGE: &str = "sfx_cha_shaggy_charge_loop";
        const PAIN: &str = "vo_shaggy_eff_pain";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (source, samples) = reference_source(&data.chars["shaggy"]);
        let setup = MatchSetup {
            players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
            ..Default::default()
        };
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&source, &samples).unwrap();
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        validate(&w, &store, [ID]).unwrap();
        let d = w.char_data(w.players[0]);
        let land = d.def.sfx.land.clone();
        let known = Index::new(mvs_data::sound::load_init(&store).unwrap().events.into_keys());
        let mut lines = Vec::new();
        let mut player = MatchAudio::with_index(&w, known, &mut lines);
        assert!(lines.iter().any(|l| matches!(&l.call, Call::Scope { name, keep, lazy } if name == "match"
            && [CHARGE, PAIN, land.as_str()].into_iter().all(|e| keep.iter().any(|s| s == e))
            && lazy.iter().any(|name| name.starts_with("vo_shaggy_sys_")))));
        let key = SoundKey { tag: w.lit(":charge"), n: 1 };
        let events = [
            Event::Switch { fighter: 0, group: w.lit("physmat"), value: w.lit("flesh") },
            Event::Rtpc { fighter: 0, name: w.lit("cha_foley_land_intensity"), value: 0.5, interp_ms: 0. },
            Event::Sound { fighter: 0, ev: w.lit(&land), x: None, y: None, hit: None, pooled: false, key: None },
            Event::SoundStart { fighter: 0, ev: w.lit(CHARGE), key },
            Event::SoundStop { fighter: 0, ev: None, key, fade: Some(0.125), curve: None, cut: false },
            Event::PulseHit { fighter: 1, pain_damage: 3. },
        ];
        lines.clear();
        w.flow.tick = 5;
        player.tick(&w, &events, &mut lines);
        let calls: Vec<_> = lines.iter().map(|l| &l.call).collect();
        assert!(calls.windows(3).any(|window| matches!(window,
            [Call::SetSwitch { owner: 0, group, value }, Call::SetRtpc { owner: 0, name, .. },
             Call::Post { owner: Some(0), ev, .. }] if group == "physmat" && value == "flesh"
             && name == "cha_foley_land_intensity" && ev == &land)));
        assert!(calls.windows(2).any(|window| matches!(window,
            [Call::Post { owner: Some(0), ev, key: Some(k), .. }, Call::StopKey { key, fade, .. }]
                if ev == CHARGE && k == "0:charge1" && k == key && *fade == 0.125)));
        assert!(calls.iter().any(|c| matches!(c, Call::Post { owner: Some(1), ev, .. } if ev == PAIN)));
        lines.clear();
        for tick in [4, 5] {
            w.flow.tick = tick;
            player.tick(&w, &events, &mut lines);
            assert!(lines.is_empty());
        }
        player.lab_reset(0, &mut lines);
        lines.clear();
        w.flow.tick = 1;
        player.tick(&w, &events, &mut lines);
        assert!(lines.iter().any(|l| matches!(&l.call, Call::Post { ev, .. } if ev == CHARGE)));
    }
}
