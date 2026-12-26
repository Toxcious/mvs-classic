//! Parse bounded external fighter trials. Authored ticks start at one.
//! Each input span supplies one player's entire state, with neutral gaps.
use mvs_sim::InputState;
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::Read,
    path::Path,
};

const MAX_BYTES: usize = 1 << 20;
const MAX_TICKS: usize = 36_000;

pub(super) struct Suite {
    pub fighter: String,
    pub revision: Option<String>,
    pub require_all_moves: bool,
    pub cases: Vec<Case>,
}

pub(super) struct Case {
    pub name: String,
    pub opponent: String,
    pub ticks: usize,
    pub inputs: Vec<[InputState; 2]>,
    pub expect: BTreeMap<usize, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    schema: u32,
    fighter: String,
    revision: Option<String>,
    #[serde(default = "require_all")]
    require_all_moves: bool,
    cases: Vec<Scene>,
}

fn require_all() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    name: String,
    #[serde(default = "shaggy")]
    opponent: String,
    ticks: usize,
    #[serde(default)]
    inputs: Vec<Span>,
    expect: Vec<Expected>,
}

fn shaggy() -> String {
    "shaggy".into()
}

fn one() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    tick: usize,
    #[serde(default = "one")]
    player: usize,
    #[serde(default = "one")]
    duration: usize,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    attack: bool,
    #[serde(default)]
    special: bool,
    #[serde(default)]
    jump: bool,
    #[serde(default)]
    dodge: bool,
    #[serde(default)]
    item: bool,
}

// A plain JSON object would silently overwrite a duplicate tick or assertion.
struct Expected(Map<String, Value>);

impl<'de> Deserialize<'de> for Expected {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Expected;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a tick and expected fields")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Expected, A::Error> {
                let mut row = Map::new();
                while let Some((key, value)) = map.next_entry()? {
                    if row.insert(key, value).is_some() {
                        return Err(Error::custom("duplicate expectation field"));
                    }
                }
                Ok(Expected(row))
            }
        }
        d.deserialize_map(Fields)
    }
}

impl Scene {
    fn expand(self) -> Result<Case, String> {
        let Self { name, opponent, ticks, inputs: spans, expect: rows } = self;
        if opponent.trim().is_empty() || opponent.len() > 128 {
            return Err(format!("{name}: invalid opponent"));
        }
        let mut inputs = vec![[InputState::default(); 2]; ticks];
        let mut used = vec![[false; 2]; ticks];
        for s in spans {
            if !(1..=2).contains(&s.player)
                || !(1..=ticks).contains(&s.tick)
                || !(1..=ticks - (s.tick - 1)).contains(&s.duration)
                || !(-1.0..=1.0).contains(&s.x)
                || !(-1.0..=1.0).contains(&s.y)
            {
                return Err(format!("{name}: invalid player, span or axis at tick {}", s.tick));
            }
            let player = s.player - 1;
            let state = InputState {
                x: s.x,
                y: s.y,
                attack: s.attack,
                special: s.special,
                jump: s.jump,
                dodge: s.dodge,
                item: s.item,
                ..Default::default()
            };
            let first = s.tick - 1;
            for i in first..first + s.duration {
                if used[i][player] {
                    return Err(format!("{name}: overlapping inputs for player {} at tick {}", s.player, i + 1));
                }
                used[i][player] = true;
                inputs[i][player] = state;
            }
        }
        if rows.is_empty() {
            return Err(format!("{name}: missing expectations"));
        }
        let mut expect = BTreeMap::new();
        for Expected(mut fields) in rows {
            let tick = fields
                .remove("tick")
                .and_then(|v| v.as_u64())
                .and_then(|t| usize::try_from(t).ok())
                .filter(|t| (1..=ticks).contains(t))
                .ok_or_else(|| format!("{name}: expected tick in 1..={ticks}"))?;
            if fields.is_empty() || expect.insert(tick, Value::Object(fields)).is_some() {
                return Err(format!("{name}: empty or repeated expectation at tick {tick}"));
            }
        }
        Ok(Case { name, opponent, ticks, inputs, expect })
    }
}

fn parse(data: &[u8]) -> Result<Suite, String> {
    if data.len() > MAX_BYTES {
        return Err("suite exceeds 1 MiB".into());
    }
    let script: Script =
        serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).map_err(|e| e.to_string())?;
    if script.schema != 1 || !(1..=128).contains(&script.cases.len()) {
        return Err("expected schema 1 with 1..=128 cases".into());
    }
    if script.fighter.trim().is_empty() || script.fighter.len() > 128 {
        return Err("invalid fighter ID".into());
    }
    if let Some(rev) = &script.revision
        && (rev.len() != 12 || !rev.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    {
        return Err("expected 12 lowercase hex digits for revision".into());
    }
    let mut names = BTreeSet::new();
    let mut remaining = MAX_TICKS;
    for case in &script.cases {
        if case.name.trim().is_empty() || case.name.len() > 128 || !names.insert(&case.name) {
            return Err("expected distinct nonempty case names up to 128 bytes".into());
        }
        if case.ticks == 0 || case.ticks > remaining {
            return Err(format!("{}: expected positive ticks and at most {MAX_TICKS} total", case.name));
        }
        remaining -= case.ticks;
    }
    Ok(Suite {
        fighter: script.fighter,
        revision: script.revision,
        require_all_moves: script.require_all_moves,
        cases: script.cases.into_iter().map(Scene::expand).collect::<Result<_, _>>()?,
    })
}

pub(super) fn read(path: &Path) -> Result<Suite, String> {
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take((MAX_BYTES + 1) as u64).read_to_end(&mut data))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&data).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({"schema":1,"fighter":"mod.example.squall","cases":[{
            "name":"reach","ticks":4,
            "inputs":[{"tick":2,"duration":2,"attack":true,"x":1},{"tick":2,"player":2,"dodge":true}],
            "expect":[{"tick":4,"move":null},{"tick":2,"move":"Sweep"}]
        }]})
    }

    #[test]
    fn expands_both_players_and_leaves_neutral_gaps() {
        let suite = parse(format!("\u{feff}{}", sample()).as_bytes()).unwrap();
        assert!(suite.require_all_moves);
        let case = &suite.cases[0];
        assert_eq!(case.opponent, "shaggy");
        assert_eq!(case.inputs[0], [InputState::default(); 2]);
        assert!(case.inputs[1][0].attack && case.inputs[1][1].dodge);
        assert!(case.inputs[2][0].attack && !case.inputs[2][1].dodge);
        assert_eq!(case.inputs[3], case.inputs[0]);
        assert_eq!(case.expect[&2], json!({"move":"Sweep"}));
        assert_eq!(case.expect[&4], json!({"move":null}));
    }

    #[test]
    fn rejects_bad_spans_and_ambiguous_checks() {
        for row in [
            json!({"tick":0}),
            json!({"tick":4,"duration":2}),
            json!({"tick":2,"duration":0}),
            json!({"tick":1,"player":3}),
            json!({"tick":1,"y":1.1}),
            json!({"tick":1,"attak":true}),
            json!({"tick":2,"player":2}),
        ] {
            let mut s = sample();
            s["cases"][0]["inputs"][0] = row;
            assert!(parse(s.to_string().as_bytes()).is_err());
        }
        for checks in [
            json!([]),
            json!([{"tick":2}]),
            json!([{"tick":5,"move":"Gust"}]),
            json!([{"tick":2,"x":0},{"tick":2,"x":1}]),
        ] {
            let mut s = sample();
            s["cases"][0]["expect"] = checks;
            assert!(parse(s.to_string().as_bytes()).is_err());
        }
        let repeated = sample().to_string().replace("\"Sweep\"", "\"Sweep\",\"move\":null");
        assert!(parse(repeated.as_bytes()).is_err());
    }

    #[test]
    fn bounds_the_suite_before_expanding_inputs() {
        assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_err());
        let mut s = sample();
        let other = s["cases"][0].clone();
        s["cases"][0]["ticks"] = json!(MAX_TICKS);
        s["cases"][0]["name"] = json!("other");
        s["cases"].as_array_mut().unwrap().push(other);
        assert!(parse(s.to_string().as_bytes()).is_err());
    }
}
