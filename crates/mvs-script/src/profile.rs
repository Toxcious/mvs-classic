//! Accepted Wasm subset. Check the whole module, including unused functions,
//! before asking Cranelift to compile it. Wasmtime also validates Wasm typing.
use crate::{Interface, world};
use wasmparser::{BlockType, DataKind, ExternalKind, Operator, Parser, Payload, TypeRef, ValType};

const IMPORTS: &[&str] = &[
    "read_i32",
    "write_i32",
    "pressed",
    "donor",
    "borrow_move",
    "start_move",
    "consume",
    "input",
    "event",
    "actor",
    "act",
    "move_frame",
    "axis",
    "branch_move",
    "armor",
    "impulse",
    "fighter",
    "read_state",
    "has_perk",
    "transform",
    "link",
    "link_to",
    "timeline",
    "helper",
    "direct",
    "direct_cast",
    "direct_from",
    "body",
    "gate",
    "clock",
    "clock_info",
    "history",
    "rewind",
    "portal",
    "puppet",
    "body_move",
    "mark",
    "set_mark",
    "set_damage",
    "set_pierce",
    "counter",
    "reflect",
];

fn scalar(ty: ValType) -> bool {
    matches!(ty, ValType::I32 | ValType::I64 | ValType::F32)
}

// Default-deny extensions, including writes to tables and passive segments.
// wasmparser groups the integer and floating point operators by proposal.
fn allowed(op: &Operator<'_>) -> bool {
    macro_rules! profile {
        ($( @$group:ident $op:ident $({ $($arg:ident: $ty:ty),* })? => $visit:ident ($($ann:tt)*))*) => {
            match op {
                $(Operator::$op $( { $($arg: _),* } )? => {
                    matches!(stringify!($group), "mvp" | "sign_extension" | "saturating_float_to_int")
                        && !stringify!($op).contains("F64")
                },)*
                _ => false,
            }
        };
    }
    wasmparser::for_each_operator!(profile)
}

// Reject recursion and bound the longest direct path, including unreachable
// code. This check is independent of the platform's native stack size.
fn height(i: usize, calls: &[Vec<usize>], memo: &mut [Option<usize>]) -> Result<usize, String> {
    match memo.get(i) {
        None => return Err("invalid call target".into()),
        Some(Some(0)) => return Err("recursive calls are unsupported".into()),
        Some(Some(h)) => return Ok(*h),
        _ => {}
    }
    memo[i] = Some(0);
    let mut h = 1;
    for &callee in &calls[i] {
        h = h.max(height(callee, calls, memo)? + 1);
        if h > 8 {
            return Err("call depth exceeds 8".into());
        }
    }
    memo[i] = Some(h);
    Ok(h)
}

const FIGHTER_CALLBACKS: &[&str] =
    &["before_control", "hit_given", "contact", "hit_taken", "outcome", "on_signal", "on_actor", "team_outcome"];

pub(super) fn check(bytes: &[u8], interface: Option<Interface>) -> Result<Vec<String>, String> {
    if bytes.len() > 1024 * 1024 {
        return Err("module exceeds 1 MiB".into());
    }
    let (abi, common, specific, callbacks) = match interface {
        None => ("mvs_v1", IMPORTS, &[][..], FIGHTER_CALLBACKS),
        Some(role) => (role.namespace(), world::COMMON, role.commands(), &["tick"][..]),
    };
    let max_imports = common.len() + specific.len();
    let mut calls = Vec::new();
    let mut imports = 0;
    let mut memories = 0;
    let mut exported = Vec::new();
    let mut changed = Vec::new();
    let bad = |e: wasmparser::BinaryReaderError| format!("invalid Wasm: {e}");
    for section in Parser::new(0).parse_all(bytes) {
        match section.map_err(bad)? {
            Payload::Version { .. } | Payload::CustomSection(_) | Payload::End(_) => {}
            Payload::TypeSection(types) => {
                if types.count() > 128 {
                    return Err("too many types".into());
                }
                for ty in types.into_iter_err_on_gc_types() {
                    let ty = ty.map_err(bad)?;
                    if ty.params().len() > 9
                        || ty.results().len() > 1
                        || !ty.params().iter().chain(ty.results()).copied().all(scalar)
                    {
                        return Err("expected scalar function types with up to 9 arguments and 1 result".into());
                    }
                }
            }
            Payload::ImportSection(list) => {
                for item in list.into_imports() {
                    let imp = item.map_err(bad)?;
                    imports += 1;
                    if imports as usize > max_imports {
                        return Err(format!("too many imports (maximum {max_imports})"));
                    }
                    if !matches!(imp.ty, TypeRef::Func(_))
                        || imp.module != abi
                        || !(common.contains(&imp.name) || specific.contains(&imp.name))
                    {
                        return Err(format!("expected only known {abi} function imports"));
                    }
                }
            }
            Payload::FunctionSection(list) if list.count() <= 128 => {}
            Payload::MemorySection(list) => {
                for m in list {
                    let m = m.map_err(bad)?;
                    memories += 1;
                    if m.initial != 1 || m.maximum != Some(1) || m.memory64 || m.shared || m.page_size_log2.is_some() {
                        return Err("expected a fixed unshared 64 KiB memory".into());
                    }
                }
            }
            // rust-lld may emit an unused, one-entry funcref table.
            Payload::TableSection(tables) if tables.count() <= 1 => {
                for t in tables {
                    let ty = t.map_err(bad)?.ty;
                    if !ty.element_type.is_func_ref() || ty.initial > 1 || ty.maximum != Some(ty.initial) {
                        return Err("expected an inert fixed table of at most one entry".into());
                    }
                }
            }
            Payload::GlobalSection(list) if list.count() <= 16 => {
                for g in list {
                    if !scalar(g.map_err(bad)?.ty.content_type) {
                        return Err("non-scalar global".into());
                    }
                }
            }
            Payload::ExportSection(list) if list.count() <= 20 => {
                for e in list {
                    let e = e.map_err(bad)?;
                    if e.name.len() > 128 {
                        return Err("export names must fit 128 bytes".into());
                    }
                    match e.kind {
                        ExternalKind::Global if e.name != "on_actor" => exported.push((e.index, e.name.to_owned())),
                        ExternalKind::Func if callbacks.contains(&e.name) && e.index >= imports => {}
                        ExternalKind::Memory if e.name == "memory" => {}
                        _ => return Err(format!("unsupported export {}", e.name)),
                    }
                }
            }
            Payload::StartSection { .. } => return Err("start functions are forbidden".into()),
            Payload::DataSection(list) if list.count() <= 64 => {
                for d in list {
                    if !matches!(d.map_err(bad)?.kind, DataKind::Active { .. }) {
                        return Err("passive data segments are forbidden".into());
                    }
                }
            }
            Payload::CodeSectionStart { count, .. } if count <= 128 => {}
            Payload::CodeSectionEntry(body) => {
                // Also bound variable-size operators such as br_table.
                if body.range().end - body.range().start > 65536 {
                    return Err("function body exceeds 64 KiB".into());
                }
                let mut locals = 0u32;
                for l in body.get_locals_reader().map_err(bad)? {
                    let (n, ty) = l.map_err(bad)?;
                    locals = locals.saturating_add(n);
                    if !scalar(ty) || locals > 256 {
                        return Err("expected up to 256 scalar locals".into());
                    }
                }
                let mut targets = Vec::new();
                for (i, op) in body.get_operators_reader().map_err(bad)?.into_iter().enumerate() {
                    if i >= 8192 {
                        return Err("function exceeds 8192 operators".into());
                    }
                    let op = op.map_err(bad)?;
                    if !allowed(&op) {
                        return Err("unsupported Wasm operator".into());
                    }
                    match op {
                        Operator::Block { blockty } | Operator::Loop { blockty } | Operator::If { blockty }
                            if !matches!(
                                blockty,
                                BlockType::Empty | BlockType::Type(ValType::I32 | ValType::I64 | ValType::F32)
                            ) =>
                        {
                            return Err("unsupported block type".into());
                        }
                        Operator::CallIndirect { .. } => return Err("indirect calls are forbidden".into()),
                        Operator::MemoryGrow { .. } => return Err("memory.grow is forbidden".into()),
                        Operator::Call { function_index } if function_index >= imports => {
                            targets.push((function_index - imports) as usize)
                        }
                        Operator::GlobalSet { global_index } => {
                            let Some((_, name)) = exported.iter().find(|(i, _)| *i == global_index) else {
                                return Err("written globals must be exported for reset".into());
                            };
                            if !changed.contains(name) {
                                changed.push(name.clone());
                            }
                        }
                        _ => {}
                    }
                }
                calls.push(targets);
            }
            _ => return Err("unsupported Wasm section or exceeded static limit".into()),
        }
    }
    if memories != 1 {
        return Err("expected one fixed 64 KiB memory".into());
    }
    let mut memo = vec![None; calls.len()];
    for i in 0..calls.len() {
        height(i, &calls, &mut memo)?;
    }
    Ok(changed)
}
