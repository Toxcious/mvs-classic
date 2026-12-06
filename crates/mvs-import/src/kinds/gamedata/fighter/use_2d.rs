//! A pawn's BPI_Use2DHitboxes: what GetHitBoxes asks before it looks a tag up as tag + "2D". Every pawn of the build
//! overrides it with one statement, `Use2D_Hitboxes = <a bool member of the class>` (`Use 2D Hitboxes` on all but
//! Pawn_Finn, whose member is `Use2D_Hitboxes`); BaseFighter's returns false. The member is read from the function's
//! own script, so a pawn whose flag has another name is not missed.

use std::sync::Arc;

use mvs_data::FighterData;
use mvs_uasset::package::Package;
use mvs_uasset::package::Resolved;

use super::bag::{some, truthy};
use super::body::body_sources;
use crate::kind::{Cx, KindError};
use crate::kinds::literals::script_bytes;

// EExprToken (UE 4.26 Script.h)
const EX_INSTANCE_VARIABLE: u8 = 0x01;
const EX_LET_BOOL: u8 = 0x14;
const EX_TRUE: u8 = 0x27;
const EX_FALSE: u8 = 0x28;
const EX_LOCAL_OUT_VARIABLE: u8 = 0x48;

/// What a BPI_Use2DHitboxes returns.
#[derive(Debug, PartialEq, Eq)]
enum Returns {
    Member(String),
    Const(bool),
}

/// A cooked script's FField pointer (an FFieldPath: a TArray of FNames, then its owner's package index) from `p`:
/// the last name, `p` moved past it.
fn field_name(pkg: &Package, s: &[u8], p: &mut usize) -> Result<String, String> {
    let mut int = || -> Result<i32, String> {
        let b = s.get(*p..*p + 4).ok_or("an FFieldPath runs past the end of the script")?;
        *p += 4;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let n = int()?;
    if !(1..=8).contains(&n) {
        return Err(format!("an FFieldPath of {n} names"));
    }
    let mut last = String::new();
    for _ in 0..n {
        let (index, number) = (int()?, int()?);
        last = pkg.name_text(index, number).map_err(|e| e.to_string())?;
    }
    int()?;
    Ok(last)
}

/// The function's first statement, `<out> = <member or constant>` (EX_LetBool of an EX_LocalOutVariable).
fn returns(pkg: &Package, s: &[u8]) -> Result<Returns, String> {
    if s.first() != Some(&EX_LET_BOOL) || s.get(1) != Some(&EX_LOCAL_OUT_VARIABLE) {
        return Err(format!(
            "the script starts {:02x?}, not EX_LetBool of an EX_LocalOutVariable",
            &s[..s.len().min(2)]
        ));
    }
    let mut p = 2;
    field_name(pkg, s, &mut p)?;
    let op = s.get(p).copied().ok_or("the script ends after the out parameter")?;
    p += 1;
    match op {
        EX_INSTANCE_VARIABLE => field_name(pkg, s, &mut p).map(Returns::Member),
        EX_TRUE => Ok(Returns::Const(true)),
        EX_FALSE => Ok(Returns::Const(false)),
        _ => Err(format!("the value is op 0x{op:x}, not a member or a constant")),
    }
}

/// The pawn class's BPI_Use2DHitboxes (its own, else the nearest parent's): what it returns.
fn bpi_returns(cx: &Cx<'_>, pawn: &str) -> Result<Returns, KindError> {
    let (pkg, top) = cx.read(pawn)?;
    let mut class = Resolved::Export { pkg, index: top };
    loop {
        let (pkg, index): (&Arc<Package>, usize) =
            class.as_export().ok_or_else(|| KindError::Failed(format!("{pawn}: a parent class is not in the paks")))?;
        let outer = i32::try_from(index + 1).map_err(|e| KindError::Failed(e.to_string()))?;
        if let Some(fi) = pkg.child_export(outer, "BPI_Use2DHitboxes") {
            let obj = cx.cache.object(pkg, fi);
            let script = script_bytes(pkg, &obj)?;
            return returns(pkg, script)
                .map_err(|m| KindError::Failed(format!("{} BPI_Use2DHitboxes: {m}", pkg.exports[index].object_name)));
        }
        class = class
            .super_struct(cx.cache)
            .ok_or_else(|| KindError::Failed(format!("{pawn}: no class of its chain has BPI_Use2DHitboxes")))?;
    }
}

/// The pawn's BPI_Use2DHitboxes: the member it returns, read from the pawn's class defaults or BaseFighter's (unset:
/// false), or its constant.
pub fn use_2d_hitboxes(cx: &Cx<'_>, key: &str, fd: &FighterData) -> Result<bool, KindError> {
    let pawn = body_sources(cx, key)?.pawn;
    Ok(match bpi_returns(cx, &pawn)? {
        Returns::Const(b) => b,
        Returns::Member(m) => truthy(some(fd.pawn.get(&m)).or_else(|| some(fd.base.get(&m)))),
    })
}
