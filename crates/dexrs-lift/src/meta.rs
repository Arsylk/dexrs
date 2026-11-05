//! The debug tables of [`MethodMeta`](dexrs_ir::MethodMeta): lines and local variables.

use dexrs_format::{Code, DebugEventKind, Dex, EncodedMethod, LocalName, LocalVarTable};
use dexrs_ir::{Fuel, LineEntry, LocalRange, VarName};
use dexrs_model::DexMap;

use crate::error::Result;

/// The line table of `code`'s debug info, one entry per position event in the order the
/// state machine emits them, and the number of bytes of the item it decoded.
///
/// The bytes are charged to `fuel` as they are decoded: before each event is kept, the
/// bytes from the previous one up to its end, so the fuel bounds what is decoded and
/// stored ([`Error::Budget`](crate::Error::Budget) when it runs out). A run of opcodes
/// that emit nothing (`DBG_ADVANCE_PC`, `DBG_ADVANCE_LINE`) is decoded in one step and
/// charged when it ends. Debug info that cannot be decoded gives an empty table, with
/// the bytes decoded until the failure.
pub(crate) fn lines(
    dex: &Dex<'_>,
    code: &Code<'_>,
    fuel: &mut Fuel,
) -> Result<(Vec<LineEntry>, u64)> {
    let Some(at) = code.debug_info_off else {
        return Ok((Vec::new(), 0));
    };
    let Ok(info) = dex.debug_info(at) else {
        return Ok((Vec::new(), 0));
    };
    let start = u64::from(info.offset().0);
    let mut charged = start;
    let mut out = Vec::new();
    let mut events = info.events();
    loop {
        let event = events.next();
        let pos = u64::from(events.offset().0);
        fuel.consume(pos.saturating_sub(charged))?;
        charged = charged.max(pos);
        match event {
            None => break,
            Some(Err(_)) => {
                out.clear();
                break;
            }
            Some(Ok(e)) => {
                if e.kind == DebugEventKind::Position {
                    out.push(LineEntry {
                        at: e.address,
                        line: e.line,
                    });
                }
            }
        }
    }
    Ok((out, charged - start))
}

/// The local variables of `method`, whose code is `code`, as `dexrs-format` computes
/// them with ART's rules, translated to program-wide ids. `None` when the debug info
/// cannot be decoded, which leaves the table empty as ART's debugger then has none.
pub(crate) fn locals(
    dex: &Dex<'_>,
    map: &DexMap,
    method: &EncodedMethod,
    code: &Code<'_>,
) -> Option<Vec<LocalRange>> {
    let mut table = LocalVarTable::new();
    if !dex.local_variables(method, code, &mut table).ok()? {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(table.len());
    for var in table.vars() {
        let name = match var.name {
            LocalName::This => VarName::This,
            LocalName::Named(s) => VarName::Named(map.string(s)?),
            LocalName::Anonymous => VarName::Anonymous,
        };
        let ty = if var.type_.is_none() {
            None
        } else {
            Some(map.ty(var.type_)?)
        };
        let signature = if var.signature.is_none() {
            None
        } else {
            Some(map.string(var.signature)?)
        };
        out.push(LocalRange {
            reg: var.reg,
            name,
            ty,
            signature,
            start: var.start,
            end: var.end,
        });
    }
    Some(out)
}
