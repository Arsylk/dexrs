//! The debug tables of [`MethodMeta`](dexrs_ir::MethodMeta): lines and local variables.

use dexrs_format::{Code, Dex, EncodedMethod, LocalName, LocalVarTable};
use dexrs_ir::{LineEntry, LocalRange, VarName};
use dexrs_model::DexMap;

/// The line table of `code`'s debug info: one entry per position event, in the order
/// the state machine emits them. `None` when the debug info cannot be decoded.
pub(crate) fn lines(dex: &Dex<'_>, code: &Code<'_>) -> Option<Vec<LineEntry>> {
    let info = dex.debug_info(code.debug_info_off?).ok()?;
    let mut out = Vec::new();
    for event in info.positions() {
        let event = event.ok()?;
        out.push(LineEntry {
            at: event.address,
            line: event.line,
        });
    }
    Some(out)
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
