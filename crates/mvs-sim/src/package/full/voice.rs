//! Voice selection consumes the fighter's random stream. The order of the rows, including silent ones,
//! and the time a speaker stays busy belong to the simulation.

use mvs_data::{
    CharData, Value,
    def::Sfx,
    fighter::{Component, VoRow, VoTags},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Voice {
    tags: VoTags,
    rows: Option<Vec<VoRow>>,
    ability_cooldown_vo: Vec<String>,
    ability_cooldown_sfx: Vec<String>,
    sfx: Sfx,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pain: Option<String>,
}

const AUDIO: &str = "Comp_Actor_Audio_Container_GEN_VARIABLE";

// Each candidate in select_vo checks the list of earlier candidates. Bound even a table
// in which every row has the same alias, tags and priority.
const MAX_ROWS: usize = 2048;

fn name(s: &str) -> bool {
    s.len() <= 255 && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
}

impl Voice {
    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project(d: &CharData) -> Self {
        assert_eq!(d.def.vo_tag_enemy, d.fighter.vo_tags.enemy);
        assert_eq!(d.def.vo_tag_ally, d.fighter.vo_tags.ally);
        let components = &d.fighter.components;
        let pain = components
            .pawn
            .get(AUDIO)
            .or_else(|| components.base.get(AUDIO))
            .and_then(|c| c.p.as_obj()?.get("VO_Pain")?.as_str())
            .map(str::to_owned);
        Self {
            tags: d.fighter.vo_tags.clone(),
            rows: d.fighter.vo.clone(),
            ability_cooldown_vo: d.def.ability_cooldown_vo.clone(),
            ability_cooldown_sfx: d.def.ability_cooldown_sfx.clone(),
            sfx: d.def.sfx.clone(),
            pain,
        }
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        for (field, tag) in [("ally", &self.tags.ally), ("enemy", &self.tags.enemy)] {
            if !name(tag) {
                return Err(format!("voice.tags.{field} invalid tag"));
            }
        }
        let rows = self.rows.as_deref().unwrap_or_default();
        if rows.len() > MAX_ROWS {
            return Err(format!("voice.rows exceeds {MAX_ROWS} entries"));
        }
        for (i, (alias, tags, priority, event, duration)) in rows.iter().enumerate() {
            // An empty alias still participates in cooldown selection.
            if !name(alias) {
                return Err(format!("voice.rows[{i}].alias invalid name"));
            }
            // Spaces adjacent to a separator belong to the tag in select_vo. Validate
            // the individual names but leave the original text intact.
            if tags.len() > 1024
                || (!tags.is_empty()
                    && tags.split('|').any(|part| {
                        let part = part.trim_matches(' ');
                        part.is_empty() || !name(part)
                    }))
            {
                return Err(format!("voice.rows[{i}].tags expected names separated by |"));
            }
            if !priority.is_finite() || *priority < 0. {
                return Err(format!("voice.rows[{i}].priority must be finite and nonnegative"));
            }
            if event.as_ref().is_some_and(|ev| ev.is_empty() || !name(ev)) {
                return Err(format!("voice.rows[{i}].event invalid name"));
            }
            if let Some(t) = duration {
                if event.is_none() {
                    return Err(format!("voice.rows[{i}].duration needs an event"));
                }
                if !(0.0..=65535.).contains(t) || crate::math::narrow(*t) <= 0. {
                    return Err(format!("voice.rows[{i}].duration must be positive and at most 65535 seconds"));
                }
            }
        }
        for (field, entries) in
            [("ability_cooldown_vo", &self.ability_cooldown_vo), ("ability_cooldown_sfx", &self.ability_cooldown_sfx)]
        {
            if entries.len() > 256 {
                return Err(format!("voice.{field} exceeds 256 slots"));
            }
            for (i, value) in entries.iter().enumerate() {
                if !name(value) {
                    return Err(format!("voice.{field}[{i}] invalid name"));
                }
            }
        }
        let fx = &self.sfx;
        for (field, value) in [
            ("jump", &fx.jump),
            ("jumpDouble", &fx.jump_double),
            ("land", &fx.land),
            ("wallAttach", &fx.wall_attach),
            ("wallExit", &fx.wall_exit),
            ("wallJump", &fx.wall_jump),
            ("crouchEnter", &fx.crouch_enter),
            ("crouchExit", &fx.crouch_exit),
        ] {
            if !name(value) {
                return Err(format!("voice.sfx.{field} invalid event name"));
            }
        }
        for (field, value) in
            [("voJump", &fx.vo_jump), ("voLand", &fx.vo_land), ("voEvade", &fx.vo_evade), ("voDeath", &fx.vo_death)]
        {
            if value.as_ref().is_some_and(|v| v.is_empty() || !name(v)) {
                return Err(format!("voice.sfx.{field} invalid event name"));
            }
        }
        // The match audio player reads this entry on a damaging hit. It uses
        // the fighter's emitter without drawing another line from the VO table.
        if let Some(pain) = self.pain {
            if pain.is_empty() || !name(&pain) {
                return Err("voice.pain invalid event name".into());
            }
            let p = Value::Obj([("VO_Pain".into(), Value::Str(pain))].into());
            d.fighter
                .components
                .pawn
                .insert(AUDIO.into(), Component { ty: "Comp_Actor_Audio_Container_C".into(), p, socket: None });
        }
        d.def.vo_tag_enemy.clone_from(&self.tags.enemy);
        d.def.vo_tag_ally.clone_from(&self.tags.ally);
        d.fighter.vo_tags = self.tags;
        d.fighter.vo = self.rows;
        d.def.ability_cooldown_vo = self.ability_cooldown_vo;
        d.def.ability_cooldown_sfx = self.ability_cooldown_sfx;
        d.def.sfx = self.sfx;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fighter::match_side::select_vo;

    fn body() -> CharData {
        crate::package::body("mod.test.voice", Default::default())
    }

    #[test]
    fn pain_is_an_optional_direct_event() {
        let mut d = body();
        let mut voice = Voice::project(&d);
        assert!(voice.pain.is_none());
        voice.pain = Some("pkg_pain".into());
        voice.install(&mut d).unwrap();
        let mut bad = Voice::project(&d);
        assert_eq!(bad.pain.as_deref(), Some("pkg_pain"));
        assert!(d.fighter.vo.is_none());
        bad.pain = Some("../event".into());
        assert!(bad.install(&mut d).unwrap_err().contains("voice.pain"));
    }

    #[test]
    fn silent_rows_keep_their_index_and_take_their_draws() {
        let mut d = body();
        let mut voice = Voice::project(&d);
        voice.tags.enemy = "Enemy".into();
        voice.rows = Some(vec![
            (String::new(), String::new(), 0., None, None),
            ("intro".into(), "Friend | Team".into(), 1., Some("line".into()), Some(1.25)),
            ("intro".into(), "Friend|Team".into(), 1., Some("other".into()), Some(2.)),
        ]);
        let text = serde_json::to_string(&voice).unwrap();
        serde_json::from_str::<Voice>(&text).unwrap().install(&mut d).unwrap();
        assert_eq!(d.def.vo_tag_enemy, "Enemy");
        let rows = d.fighter.vo.as_deref().unwrap();
        let mut draws = 0;
        assert_eq!(
            select_vo(rows, "", &[], 0., |_| {
                draws += 1;
                0.
            }),
            0
        );
        assert_eq!(draws, 3);
        assert_eq!(select_vo(rows, "intro", &["friend", "team"], 0., |_| 0.), 2);
        assert_eq!(serde_json::to_string(&Voice::project(&d)).unwrap(), text);
    }

    #[test]
    fn invalid_line_reports_its_index_and_field() {
        let line: VoRow = ("intro".into(), "friend".into(), 1., Some("line".into()), Some(2.));
        let check = |field: &str, change: fn(&mut VoRow)| {
            let mut d = body();
            let mut voice = Voice::project(&d);
            let mut rows = vec![line.clone(); 2];
            change(&mut rows[1]);
            voice.rows = Some(rows);
            assert!(voice.install(&mut d).unwrap_err().contains(&format!("voice.rows[1].{field}")));
            assert!(d.fighter.vo.is_none());
        };
        check("priority", |row| row.2 = f64::NAN);
        check("tags", |row| row.1 = "friend||team".into());
        check("duration", |row| row.4 = Some(f64::INFINITY));
        check("duration", |row| row.3 = None);
        check("event", |row| row.3 = Some("../line".into()));
        let mut d = body();
        let mut voice = Voice::project(&d);
        voice.rows = Some(vec![line; MAX_ROWS + 1]);
        assert!(voice.install(&mut d).unwrap_err().contains("voice.rows"));
    }
}
