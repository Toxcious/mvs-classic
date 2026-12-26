//! Share sample slots and validation between rig clips and the presentation
//! event map. A manifest can supply a local stem, never a path or extension.
use super::{BTreeMap, BTreeSet, Bank, Path, Pcm16, Plan, SAMPLES, Sha256, Sound, Trigger, World, wav};
use serde_json::Value;

const PRESENTATION_SAMPLES: u16 = 2048;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    event: String,
    #[serde(default)]
    fade_ms: u16,
}

fn stem(name: &str) -> bool {
    (1..=96).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub(super) fn valid(events: &BTreeMap<String, Sound>) -> bool {
    events.iter().all(|(name, s)| {
        name.starts_with("pkg_")
            && name.len() > 4
            && stem(name)
            && s.checked()
            && s.at == 0
            && s.on == Trigger::Frame
            && s.object.is_none()
            && s.until.is_none()
    })
}

fn visit(clips: &mut [Value], mut slot: impl FnMut(&mut Value) -> Result<(), String>) -> Result<(), String> {
    for clip in clips {
        if !clip.is_object() {
            return Err("animation extras must be an object".into());
        }
        let mut sound = |cue: &mut Value| -> Result<(), String> {
            slot(cue.get_mut("sample").ok_or("missing sample")?)?;
            if let Some(levels) = cue.get_mut("levels") {
                for row in levels.as_array_mut().ok_or("expected levels array")? {
                    slot(row.get_mut("sample").ok_or("missing level sample")?)?;
                }
            }
            if let Some(variants) = cue.get_mut("variants") {
                for v in variants.as_array_mut().ok_or("expected variants array")? {
                    slot(v)?;
                }
            }
            if let Some(by_surface) = cue.get_mut("surfaces") {
                for variants in by_surface.as_object_mut().ok_or("expected surfaces map")?.values_mut() {
                    for v in variants.as_array_mut().ok_or("expected surface samples array")? {
                        slot(v)?;
                    }
                }
            }
            Ok(())
        };
        if let Some(list) = clip.get_mut("sounds") {
            for (i, cue) in list.as_array_mut().ok_or("expected sounds array")?.iter_mut().enumerate() {
                sound(cue).map_err(|why| format!("sounds[{i}]: {why}"))?;
            }
        }
        if let Some(events) = clip.get_mut("audio_events") {
            for (name, cue) in events.as_object_mut().ok_or("expected audio event map")? {
                let obj = cue.as_object_mut().ok_or_else(|| format!("audio.{name}: expected event"))?;
                if ["at", "on", "object", "until"].iter().any(|k| obj.contains_key(*k)) {
                    return Err(format!("audio.{name}: clip timing belongs in sounds"));
                }
                sound(cue).map_err(|why| format!("audio.{name}: {why}"))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn resolve_samples(clips: &mut [Value]) -> Result<BTreeMap<u16, String>, String> {
    resolve_with(clips, SAMPLES)
}

fn resolve_with(clips: &mut [Value], limit: u16) -> Result<BTreeMap<u16, String>, String> {
    let mut used = BTreeSet::new();
    if clips.iter().any(|c| c.get("sound").is_some()) {
        used.insert(0);
    }
    let mut names = BTreeSet::new();
    visit(clips, |slot| {
        if let Some(name) = slot.as_str() {
            if !stem(name) {
                return Err("invalid sound name".into());
            }
            names.insert(name.to_owned());
            if names.len() > usize::from(limit) {
                return Err(format!("at most {limit} distinct WAV samples"));
            }
        } else {
            let id = slot
                .as_u64()
                .and_then(|i| u16::try_from(i).ok())
                .filter(|&i| i < limit)
                .ok_or("invalid sample index")?;
            used.insert(id);
        }
        Ok(())
    })?;
    let mut available = (0..limit).filter(|i| !used.contains(i));
    let mut samples = BTreeMap::new();
    let mut by_name = BTreeMap::new();
    for name in names {
        let i = available.next().ok_or_else(|| format!("at most {limit} distinct WAV samples"))?;
        by_name.insert(name.clone(), i);
        samples.insert(i, name);
    }
    visit(clips, |slot| {
        if let Some(name) = slot.as_str() {
            *slot = Value::from(by_name[name]);
        }
        Ok(())
    })?;
    for clip in clips {
        if let Some(map) = clip.get_mut("audio_events").and_then(Value::as_object_mut) {
            for cue in map.values_mut() {
                cue["at"] = Value::from(0);
            }
        }
    }
    Ok(samples)
}

pub(crate) fn load_audio(
    path: &Path,
    events: BTreeMap<String, Value>,
    hash: &mut Sha256,
    budget: &mut usize,
) -> Result<Bank, String> {
    let mut clips = Vec::new();
    let mut bank = mvs_audio::package::Bank::default();
    for (name, mut value) in events {
        if !name.starts_with("pkg_") || name.len() <= 4 || !stem(&name) {
            return Err(format!("audio.{name}: expected pkg_ event id"));
        }
        let obj = value.as_object_mut().ok_or_else(|| format!("audio.{name}: expected event"))?;
        if let Some(duration) = obj.remove("repeat_ms") {
            let ms = duration
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .filter(|v| (1..=15_000).contains(v))
                .ok_or_else(|| format!("audio.{name}.repeat_ms: expected 1 to 15000 ms"))?;
            bank.repeat_ms.insert(name.clone(), ms);
        }
        if let Some(action) = obj.remove("stop") {
            let Stop { event, fade_ms } =
                serde_json::from_value(action).map_err(|why| format!("audio.{name}.stop: {why}"))?;
            if event == name || fade_ms > 5000 {
                return Err(format!("audio.{name}.stop: expected another event and fade_ms up to 5000"));
            }
            bank.stops.insert(name.clone(), (event, fade_ms));
        }
        if obj.len() == 1 && obj.get("silent") == Some(&Value::Bool(true)) {
            bank.events.insert(name, vec![]);
            continue;
        }
        // Keep a single file namespace across all event layers. Clip metadata
        // still has its smaller slot limit and only one sample per post.
        let layers = match obj.remove("layers") {
            Some(Value::Array(rows)) if obj.is_empty() && (2..=4).contains(&rows.len()) => rows,
            Some(_) => return Err(format!("audio.{name}.layers: use only 2..4 one-shot layers")),
            None => vec![value],
        };
        for layer in layers {
            clips.push(serde_json::json!({"audio_events":{(name.clone()):layer}}));
        }
    }
    let names = resolve_with(&mut clips, PRESENTATION_SAMPLES)?;
    for mut clip in clips {
        for (name, value) in clip["audio_events"].as_object_mut().expect("local event map") {
            let cue: Sound = serde_json::from_value(value.take()).map_err(|why| format!("audio.{name}: {why}"))?;
            if !cue.checked_with(PRESENTATION_SAMPLES) {
                return Err(format!("audio.{name}: invalid sample, surface or mixing settings"));
            }
            bank.events.entry(name.clone()).or_default().push(cue.event());
        }
    }
    for (name, layers) in &bank.events {
        if layers.len() > 1 && layers.iter().any(|e| e.looping) {
            return Err(format!("audio.{name}.layers: only one-shot events can be layered"));
        }
    }
    for (name, (target, _)) in &bank.stops {
        if bank.events.get(target).is_none_or(Vec::is_empty) {
            return Err(format!("audio.{name}.stop: expected an audible event in this bank"));
        }
    }
    let targets: BTreeSet<_> = bank.stops.values().map(|(target, _)| target).collect();
    for name in bank.repeat_ms.keys() {
        let layers = bank.events[name].as_slice();
        if !matches!(layers, [e] if !e.voice && !e.looping) || !targets.contains(name) {
            return Err(format!("audio.{name}.repeat_ms: expected one effect with a declared stop action"));
        }
    }
    // PCM16 stays at its original width, so this also bounds decoded samples.
    let decoded = *budget;
    finish(path, bank, hash, budget, &names, 15, decoded)
}

pub(super) fn finish(
    path: &Path,
    mut bank: mvs_audio::package::Bank,
    hash: &mut Sha256,
    budget: &mut usize,
    names: &BTreeMap<u16, String>,
    seconds: usize,
    mut decoded: usize,
) -> Result<Bank, String> {
    // De-duplicate before hashing, always in slot order.
    let used: BTreeSet<_> = bank
        .events
        .values()
        .flatten()
        .chain(bank.clips.values())
        .flat_map(|ev| ev.variants.iter().chain(ev.surfaces.values().flatten()))
        .copied()
        .collect();
    let files = mvs_fighter_format::author::Files::read(path)?;
    for slot in used {
        let ext = if let Some(name) = names.get(&slot) {
            format!("{name}.wav")
        } else if slot == 0 {
            "wav".to_owned()
        } else {
            format!("{slot}.wav")
        };
        let pcm = wav(&super::super::read_mapped(&files, path, &ext, hash, budget)?, seconds)
            .ok_or_else(|| format!("expected 48 kHz mono/stereo PCM16 WAV up to {seconds} seconds for .{ext}"))?;
        let bytes = match pcm.as_ref() {
            Pcm16::Mono(data) => size_of_val(data.as_ref()),
            Pcm16::Stereo(data) => size_of_val(data.as_ref()),
        };
        decoded = decoded.checked_sub(bytes).ok_or("sounds exceed 96 MiB once decoded")?;
        bank.samples.insert(slot, (pcm, ext));
    }
    Ok(bank.into())
}

impl Plan {
    fn audio_bank(&self, key: &str, slot: usize) -> Option<&Bank> {
        let entry = self.0.iter().find(|e| e.id == key)?;
        entry.presentation.as_ref().map(|p| &p.bank).or_else(|| self.rig_for(key, slot).map(|r| &r.bank))
    }

    pub(crate) fn validate_audio(&self, world: &World) -> Result<(), String> {
        for (i, &id) in world.players.iter().enumerate() {
            let key = world.names.str(world.fighter(id).ch);
            if !self.contains(key) {
                continue;
            }
            let bank = self.audio_bank(key, i);
            for (field, name) in crate::audio::package::references(world.char_data(id)) {
                if !name.starts_with("pkg_") {
                    continue;
                }
                let Some(event) = bank.and_then(|b| b.events.get(name)) else {
                    return Err(format!("{key}.{field}: missing audio event {name}"));
                };
                validate_loop(field, name, event.iter().any(|layer| layer.looping))?;
                if field != "AkEvent" && bank.is_some_and(|b| b.repeat_ms.contains_key(name)) {
                    return Err(format!("{field}: audio.{name}.repeat_ms requires an unkeyed notify"));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn bind_audio(&self, world: &World, audio: &mut mvs_audio::Audio) {
        let banks = world.players.iter().enumerate().filter_map(|(i, &id)| {
            let f = world.fighter(id);
            let bank = self.audio_bank(world.names.str(f.ch), i)?;
            (!bank.is_empty() || !bank.events.is_empty()).then_some((f.id, bank))
        });
        audio.bind_packages(world.flow.tick.unsigned_abs(), banks);
    }
}

fn validate_loop(field: &str, name: &str, looping: bool) -> Result<(), String> {
    if looping
        && !matches!(
            field,
            "Ak_Continuous"
                | "Ak Charge Sound"
                | "SFX_Loop_Start"
                | "@flight"
                | "shot.looping"
                | "HomingLoop"
                | "FlightLoop"
        )
    {
        return Err(format!("{field}: audio.{name}.looping requires a matching stop"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::Digest;

    #[test]
    fn only_events_with_a_paired_stop_can_loop() {
        for field in [
            "Ak_Continuous",
            "Ak Charge Sound",
            "SFX_Loop_Start",
            "@flight",
            "shot.looping",
            "HomingLoop",
            "FlightLoop",
        ] {
            validate_loop(field, "pkg_charge", true).unwrap();
        }
        for field in [
            "AkEvent",
            "voice.rows",
            "charge_start",
            "charge_stop",
            "@applied",
            "shot.stop",
            "impact",
            "HomingStop",
            "FlightStop",
        ] {
            let err = validate_loop(field, "pkg_charge", true).unwrap_err();
            assert!(err.contains(field) && err.contains("pkg_charge.looping"));
            validate_loop(field, "pkg_charge", false).unwrap();
        }
    }

    #[test]
    fn one_namespace_for_clips_variants_and_surfaces() {
        let mut clips = [json!({
            "sound":0,
            "sounds":[{"at":1,"sample":"clang","variants":[1, "step"]}],
            "audio_events":{"pkg_land":{"sample":"step","surfaces":{"rock":["clang",2]}}}
        })];
        let names = resolve_samples(&mut clips).unwrap();
        assert_eq!(names, BTreeMap::from([(3, "clang".into()), (4, "step".into())]));
        assert_eq!(clips[0]["sounds"][0]["variants"], json!([1, 4]));
        assert_eq!(clips[0]["audio_events"]["pkg_land"]["surfaces"]["rock"], json!([3, 2]));
        let clip = serde_json::from_value(clips[0].take()).unwrap();
        assert!(super::super::valid(&clip, 3, 1, true));
        assert!(!super::super::valid(&clip, 3, 1, false));
    }

    #[test]
    fn trims_share_variant_slots_and_validate_before_opening_media() {
        let mut clips = [json!({"audio_events":{"pkg_hit":{
            "sample":"kick","variants":["tap"],"mix":"fighter","spatial":"fighter",
            "responses":["charge","opponent"],"send":"opponent",
            "levels":[{"sample":"tap","gain_db":-4.25,"limit":{"group":7,"count":3},
               "envelope":[[0,12],[720,0]]}]
        }}})];
        resolve_samples(&mut clips).unwrap();
        let value = &clips[0]["audio_events"]["pkg_hit"];
        let sound: Sound = serde_json::from_value(value.clone()).unwrap();
        assert!(sound.checked());
        let event = sound.event();
        let level = event.levels[&event.variants[1]];
        assert_eq!((level.gain_db, level.points, level.limit.unwrap().group), (-4.25, 2, 7));
        for field in [
            json!({"mix":"effort"}),
            json!({"responses":["impact","impact"]}),
            json!({"levels":[{"sample":1,"gain_db":13}]}),
            json!({"levels":[{"sample":1,"gain_db":0,"hpf":101}]}),
            json!({"levels":[{"sample":1,"gain_db":0,"lpf":101}]}),
            json!({"levels":[{"sample":1,"gain_db":0,"reverb_db":1}]}),
            json!({"levels":[{"sample":1,"gain_db":0,"limit":{"count":0,"group":0}}]}),
            json!({"levels":[{"sample":2,"gain_db":0}]}),
            json!({"levels":[{"sample":1,"gain_db":0,"envelope":[[0,0],[0,2]]}]}),
            json!({"delay_ms":5001}),
            json!({"distance":300}),
        ] {
            let mut bad = value.clone();
            bad.as_object_mut().unwrap().extend(field.as_object().unwrap().clone());
            assert!(!serde_json::from_value::<Sound>(bad).unwrap().checked(), "{field}");
        }
    }

    #[test]
    fn named_full_samples_can_cross_the_clip_slot_limit() {
        let mut clips = (0..257)
            .map(|id| json!({"audio_events":{(format!("pkg_hit{id}")):{"sample":format!("hit{id:03}")}}}))
            .collect::<Vec<_>>();
        assert!(resolve_samples(&mut clips).is_err());
        let names = resolve_with(&mut clips, PRESENTATION_SAMPLES).unwrap();
        assert_eq!(names.len(), 257);
        assert_eq!(names[&256], "hit256");
        let mut outside = [json!({"audio_events":{"pkg_x":{"sample":PRESENTATION_SAMPLES}}})];
        assert!(resolve_with(&mut outside, PRESENTATION_SAMPLES).is_err());
    }

    #[test]
    fn bounded_effects_need_an_explicit_stop_and_finite_duration() {
        let mut hash = Sha256::new();
        let mut budget = 1 << 20;
        for cue in [
            json!({"repeat_ms":0,"sample":0}),
            json!({"repeat_ms":15001,"sample":0}),
            json!({"repeat_ms":1.5,"sample":0}),
            json!({"repeat_ms":100,"sample":0,"looping":true}),
            json!({"repeat_ms":100,"sample":0,"voice":true}),
            json!({"repeat_ms":100,"layers":[{"sample":0},{"sample":1}]}),
        ] {
            let events = BTreeMap::from([
                ("pkg_cue".into(), cue),
                ("pkg_end".into(), json!({"silent":true,"stop":{"event":"pkg_cue"}})),
            ]);
            let why = load_audio(Path::new("presentation.json"), events, &mut hash, &mut budget).unwrap_err();
            assert!(why.contains("audio.pkg_cue.repeat_ms"), "{why}");
        }
        let missing = BTreeMap::from([("pkg_cue".into(), json!({"sample":0,"repeat_ms":1000}))]);
        let why = load_audio(Path::new("presentation.json"), missing, &mut hash, &mut budget).unwrap_err();
        assert!(why.contains("declared stop action"));
        assert_eq!(budget, 1 << 20);
    }

    #[test]
    fn silent_events_are_explicit_and_layers_are_bounded() {
        let mut hash = Sha256::new();
        let mut budget = 1 << 20;
        let mut load = |event| {
            load_audio(
                Path::new("presentation.json"),
                BTreeMap::from([("pkg_hit".into(), event)]),
                &mut hash,
                &mut budget,
            )
        };
        let bank = load(json!({"silent":true})).unwrap();
        assert!(bank.events["pkg_hit"].is_empty());
        for bad in [
            json!({"silent":false}),
            json!({"silent":true,"sample":0}),
            json!({"silent":true,"repeat_ms":100}),
            json!({"silent":true,"stop":{"event":"pkg_hit"}}),
            json!({"silent":true,"stop":{"event":"pkg_missing"}}),
            json!({"silent":true,"stop":{"event":"pkg_hit","fade_ms":5001}}),
            json!({"silent":true,"stop":{"event":"pkg_hit","unknown":true}}),
            json!({"layers":[]}),
            json!({"layers":[{"sample":0}]}),
            json!({"layers":[{"sample":0,"looping":true},{"sample":1}]}),
            json!({"layers":[{"sample":0},{"sample":1}],"voice":true}),
            json!({"layers":[{"sample":0},{"sample":1},{"sample":2},{"sample":3},{"sample":4}]}),
        ] {
            assert!(load(bad).unwrap_err().contains("audio.pkg_hit"));
        }
        assert_eq!(budget, 1 << 20);
    }

    #[test]
    fn invalid_events_fail_before_reading_media() {
        let mut hash = Sha256::new();
        let mut budget = 1 << 20;
        for extra in [
            json!({"variants":["../bad"]}),
            json!({"surfaces":{"rock":[2048]}}),
            json!({"variants":["sound"]}),
            json!({"surfaces":{"missing":[0]}}),
            json!({"chance_percent":101}),
            json!({"pitch_cents":-1200,"pitch_variation":1}),
            json!({"at":0}),
            json!({"unknown":1}),
        ] {
            let mut cue = json!({"sample":"sound"});
            cue.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let events = BTreeMap::from([("pkg_test".into(), cue)]);
            let why = load_audio(Path::new("presentation.json"), events, &mut hash, &mut budget).unwrap_err();
            assert!(why.contains("audio.pkg_test"), "{why}");
        }
    }
}
