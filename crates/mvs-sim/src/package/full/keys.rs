//! Source maps must not silently overwrite an earlier move or property.
//! Check keys before typed decoding. No value tree or sample data is copied.
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::collections::BTreeSet;
use std::fmt;

// Cap expanded collections before serde builds a Vec of typed entries. A
// short source element can be a large struct full of defaults in memory.
const VALUES: usize = 1_500_000;
const MEMBERS: usize = 32_768;
const LEVELS: usize = 48;

struct Checked<'a> {
    remaining: Option<&'a mut usize>,
    depth: usize,
    index: usize,
}

impl Checked<'_> {
    fn child(&mut self, index: usize) -> Checked<'_> {
        Checked { remaining: self.remaining.as_deref_mut(), depth: self.depth + 1, index }
    }
}

impl<'de> DeserializeSeed<'de> for Checked<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(mut self, d: D) -> Result<(), D::Error> {
        if let Some(left) = &mut self.remaining {
            if self.depth > LEVELS || self.index >= MEMBERS {
                return Err(D::Error::custom("simulation allows 48 levels and 32768 entries per array or object"));
            }
            **left = left.checked_sub(1).ok_or_else(|| D::Error::custom("simulation exceeds 1500000 values"))?;
        }
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Checked<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("simulation data with unique keys")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if key == "$f32" {
                return Err(A::Error::custom("use samples.bin for tracks"));
            }
            let index = keys.len();
            if keys.contains(&key) {
                return Err(A::Error::custom(format!("duplicate field {key}")));
            }
            keys.insert(key);
            map.next_value_seed(self.child(index))?;
        }
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        let mut index = 0;
        while seq.next_element_seed(self.child(index))?.is_some() {
            index += 1;
        }
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
}

pub(super) fn check(json: &[u8]) -> Result<(), String> {
    let mut remaining = VALUES;
    validate(json, "simulation.json", Some(&mut remaining))
}

/// Reject duplicate keys before decoding a simulation or presentation document.
pub fn check_package_json(json: &[u8], file: &str) -> Result<(), String> {
    validate(json, file, None)
}

fn validate(json: &[u8], file: &str, remaining: Option<&mut usize>) -> Result<(), String> {
    let mut de = serde_json::Deserializer::from_slice(json);
    let mut track = serde_path_to_error::Track::new();
    Checked { remaining, depth: 1, index: 0 }
        .deserialize(serde_path_to_error::Deserializer::new(&mut de, &mut track))
        .map_err(|why| format!("{file}: {}: {why}", track.path()))?;
    de.end().map_err(|why| format!("{file}: {why}"))
}

#[test]
fn simulation_checks_the_whole_tree_and_each_container_before_typed_decoding() {
    let root = br#"{"x":[1,2],"y":{"z":false}}"#;
    let mut left = 6;
    validate(root, "simulation.json", Some(&mut left)).unwrap();
    assert_eq!(left, 0);
    left = 5;
    let why = validate(root, "simulation.json", Some(&mut left)).unwrap_err();
    assert!(why.contains("y.z") && why.contains("values"), "{why}");

    let nested = format!("{}0{}", "[".repeat(LEVELS), "]".repeat(LEVELS));
    assert!(check(nested.as_bytes()).unwrap_err().contains("levels"));
    let wide = format!("[{}0]", "0,".repeat(MEMBERS));
    assert!(check(wide.as_bytes()).unwrap_err().contains("entries"));
    check_package_json(wide.as_bytes(), "presentation.json").unwrap();
    assert!(check_package_json(br#"{"a":1,"a":2}"#, "presentation.json").is_err());
}

#[test]
fn rejects_duplicate_properties_and_inline_tracks() {
    let e = check(br#"{"moves":[{"jab":1,"j\u0061b":2}]}"#).unwrap_err();
    assert!(e.contains("moves[0]") && e.contains("duplicate field jab"), "{e}");
    assert!(check(br#"{"$f32":[]}"#).unwrap_err().contains("samples.bin"));
}
