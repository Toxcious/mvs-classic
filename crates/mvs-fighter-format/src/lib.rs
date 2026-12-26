//! The source format shared by the picker, loader and headless fixtures.
#![forbid(unsafe_code)]
pub mod author;
mod bindings;

/// Compare the ordered names emitted by the guest library before admitting a module.
pub fn check_names(
    path: &std::path::Path,
    code: &[u8],
    expected: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    use wasmparser::{Parser, Payload};
    let mut names = None;
    for part in Parser::new(0).parse_all(code) {
        if let Payload::CustomSection(section) = part.map_err(|e| format!("Wasm: {e}"))?
            && section.name() == "mvs.names"
        {
            if names.is_some() {
                return Err("duplicate Wasm bindings".into());
            }
            names = Some(std::str::from_utf8(section.data()).map_err(|_| "invalid Wasm bindings")?);
        }
    }
    let names = names.ok_or("Wasm needs named bindings, rebuild with names!")?;
    let mut seen = std::collections::BTreeSet::new();
    for row in names.lines() {
        let key = row.split_once('=').ok_or("invalid Wasm bindings")?.0;
        if !seen.insert(key) || expected.get(key).map(String::as_str) != Some(row) {
            return Err(author::binding_error(path, key));
        }
    }
    if seen.len() != expected.len() {
        return Err("fighter.toml: incomplete Wasm bindings".into());
    }
    Ok(())
}
