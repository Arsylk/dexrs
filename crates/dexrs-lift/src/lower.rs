//! From Dalvik instructions to IR operations, in one pass over the blocks in reverse
//! postorder.

use dexrs_format::{CallSiteIdx, Dex, FieldIdx, MethodHandleIdx, MethodIdx, ProtoIdx};
use dexrs_format::{StringIdx, TypeIdx};
use dexrs_insn::{CodeUnit, FillArrayData, Insn, Opcode, RefKind};
use dexrs_ir::{
    ArrayData, BinOp, BlockId, CallSiteId, CmpOp, Cond, ConstValue, EdgeKind, ElemKind,
    FieldTarget, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodHandleId, MethodIr, MethodMeta,
    NumKind, Op, SwitchCase, SwitchTable, Terminator, TypeHint, UnOp, ValueId,
};
use dexrs_model::TypeKind;
use dexrs_model::{
    DexId, DexMap, FieldId, MethodId, Prim, Program, ProtoId, ProtoSym, StringId, Symbols, TypeId,
};

use crate::bind::{Writes, bind_locals};
use crate::cfg::{Cfg, ends_block, is_move_result};
use crate::error::{Error, Result};
use crate::ssa::Ssa;

/// The steps of SSA construction one method may take: phi creation, state walking and
/// the operand scans of trivial-phi removal. Real methods take a few per instruction;
/// the bound keeps hostile ones from running for minutes. The walks that find the
/// values at local range starts have a bound of the same size of their own.
pub(crate) const SSA_BUDGET: u64 = 1 << 25;

/// What the lowering looks symbols up in.
pub(crate) struct Ctx<'p, 'a> {
    /// The program, for the class hierarchy the local bindings consult.
    pub program: &'p Program<'a>,
    pub symbols: &'p Symbols,
    pub map: &'p DexMap,
    pub dex: &'p Dex<'a>,
    pub dex_id: DexId,
    /// The code units of the method, little-endian.
    pub code: &'a [u8],
    /// The method's return type.
    pub ret: TypeId,
    /// `java.lang.String`, `java.lang.Class`, `java.lang.invoke.MethodHandle` and
    /// `java.lang.invoke.MethodType`, when the program interns them.
    pub string: Option<TypeId>,
    pub class: Option<TypeId>,
    pub method_handle: Option<TypeId>,
    pub method_type: Option<TypeId>,
    /// `java.lang.Throwable`, the type of a catch-all's exception.
    pub throwable: TypeId,
    /// The steps of SSA construction the method may take, and separately the steps of
    /// the walks of local binding.
    pub ssa_budget: u64,
}

/// How many registers a value of a type takes, and whether it is a reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    Void,
    Narrow,
    Wide,
    Reference,
    Invalid,
}

pub(crate) fn category(symbols: &Symbols, t: TypeId) -> Category {
    match symbols.type_kind(t) {
        Some(TypeKind::Primitive(Prim::Void)) => Category::Void,
        Some(TypeKind::Primitive(Prim::Long | Prim::Double)) => Category::Wide,
        Some(TypeKind::Primitive(_)) => Category::Narrow,
        Some(TypeKind::Class | TypeKind::Array) => Category::Reference,
        None => Category::Invalid,
    }
}

/// The category of the component type of array type `t`, `None` when `t` is no array.
fn component(symbols: &Symbols, t: TypeId) -> Option<(Category, u16)> {
    if !symbols.is_array(t) {
        return None;
    }
    let desc = symbols.get_string(symbols.get_type_string(t)?)?;
    Some(match desc.as_bytes().get(1) {
        Some(b'Z' | b'B') => (Category::Narrow, 1),
        Some(b'S' | b'C') => (Category::Narrow, 2),
        Some(b'I' | b'F') => (Category::Narrow, 4),
        Some(b'J' | b'D') => (Category::Wide, 8),
        Some(b'L' | b'[') => (Category::Reference, 0),
        _ => (Category::Invalid, 0),
    })
}

/// Lifts the blocks of `cfg` into a method, charging the work to `fuel`.
pub(crate) fn lower(
    ctx: &Ctx<'_, '_>,
    cfg: &Cfg,
    method: MethodId,
    meta: MethodMeta,
    this: Option<TypeId>,
    params: &[TypeId],
    fuel: &mut Fuel,
) -> Result<MethodIr> {
    let registers = meta.registers;
    let ins = meta.ins;
    let units = meta.units;
    let writes = Writes::new(!meta.locals.is_empty());
    let mut b = IrBuilder::new(method, meta);
    let n_insns = cfg.insns.len();
    b.reserve(
        cfg.blocks.len(),
        n_insns.saturating_mul(2),
        n_insns.saturating_mul(2).saturating_add(params.len() + 1),
    );
    for blk in &cfg.blocks {
        b.new_block(CodeUnit(blk.start));
    }
    for i in 0..cfg.blocks.len() {
        for &(ty, handler) in cfg.catches_of(i as u32) {
            b.add_catch(BlockId(i as u32), ty, BlockId(handler));
        }
    }
    let mut ssa = Ssa::new(cfg, registers, ctx.ssa_budget, fuel);
    let mut reg = registers.saturating_sub(ins);
    if let Some(t) = this {
        let v = b.new_param(TypeHint::Exact(t));
        ssa.param(0, reg, v, false, CodeUnit(0))?;
        reg = reg.saturating_add(1);
    }
    for &p in params {
        let wide = category(ctx.symbols, p) == Category::Wide;
        let v = b.new_param(TypeHint::Exact(p));
        ssa.param(0, reg, v, wide, CodeUnit(0))?;
        reg = reg.saturating_add(1 + u16::from(wide));
    }
    let mut l = Lower {
        ctx,
        cfg,
        b,
        ssa,
        regs: Vec::new(),
        vals: Vec::new(),
        zero: Vec::new(),
        data_budget: (units as usize).saturating_mul(4),
        writes,
        end: 0,
    };
    for &blk in &cfg.rpo {
        l.block(blk)?;
    }
    if !l.ssa.all_sealed() {
        return Err(bug("a block was never sealed"));
    }
    l.ssa.finish(&mut l.b, cfg.blocks.len(), ctx.symbols)?;
    // The bindings read what construction left; the fuel goes along and comes back.
    let writes = std::mem::take(&mut l.writes);
    let mut left = *l.ssa.fuel();
    let bound = bind_locals(
        ctx.program,
        cfg,
        &mut l.b,
        &l.ssa,
        writes,
        &mut left,
        ctx.ssa_budget,
    );
    *l.ssa.fuel() = left;
    bound?;
    // Phi operands follow the Cfg's predecessor order, and the builder derives its own
    // from the same edges by the same rule; `verify` cannot see a disagreement, which
    // would permute phi operands. Debug and test builds check it; release builds trust it.
    if cfg!(debug_assertions) {
        for i in 0..cfg.blocks.len() {
            let want = cfg.preds_of(i as u32);
            let have = l.b.preds(BlockId(i as u32));
            let same = want.len() == have.len()
                && want
                    .iter()
                    .zip(have)
                    .all(|(w, h)| h.block == BlockId(w.block) && h.edge == w.kind);
            if !same {
                return Err(bug("the builder ordered the predecessors differently"));
            }
        }
    }
    Ok(l.b.finish()?)
}

fn proto_sym(symbols: &Symbols, p: ProtoId, at: CodeUnit) -> Result<&ProtoSym> {
    symbols.get_proto(p).ok_or(Error::BadReference {
        at,
        kind: RefKind::Proto,
        index: p.0,
    })
}

const fn bug(what: &'static str) -> Error {
    Error::Internal { what }
}

struct Lower<'c, 'p, 'a, 'f> {
    ctx: &'c Ctx<'p, 'a>,
    cfg: &'c Cfg,
    b: IrBuilder,
    ssa: Ssa<'f>,
    regs: Vec<u16>,
    vals: Vec<ValueId>,
    /// Per value: whether it is a `const` of 0, which a reference use makes `null`.
    zero: Vec<bool>,
    /// The payload bytes still allowed to be copied into the method.
    data_budget: usize,
    /// The instructions' writes to registers, for the local bindings.
    writes: Writes,
    /// The code unit after the instruction being lowered.
    end: u32,
}

/// The code unit after `insn`.
fn end_of(insn: &Insn) -> u32 {
    insn.next().map_or(insn.at().0, |n| n.0)
}

impl Lower<'_, '_, '_, '_> {
    fn block(&mut self, blk: u32) -> Result<()> {
        let cfg = self.cfg;
        let block = cfg.block(blk).ok_or(bug("unknown block"))?;
        let id = BlockId(blk);
        self.ssa.begin_block(blk);
        let insns = cfg.insns_of(blk);
        // One unit per instruction lowered; reads and phis are charged as they happen.
        self.ssa.charge(insns.len() as u64 + 1)?;
        let mut k = 0usize;
        if block.is_handler {
            let hint = self.exception_hint(blk);
            let exc = self.b.new_value(hint);
            self.b
                .push_inst(id, Op::Exception { dst: exc }, CodeUnit(block.start));
            if let Some(first) = insns.first() {
                if first.opcode() == Opcode::MoveException {
                    self.end = end_of(first);
                    self.write(first.va(), exc, false, first.at())?;
                    k = 1;
                }
            }
        }
        while let Some(insn) = insns.get(k) {
            if k + 1 == insns.len() && ends_block(insn) {
                self.terminator(blk, insn)?;
                break;
            }
            self.end = end_of(insn);
            k += self.insn(id, insn, insns.get(k + 1))?;
        }
        if block.falls_through {
            let target = cfg
                .succs_of(blk)
                .first()
                .ok_or(bug("a fallthrough without a successor"))?
                .block;
            self.b.set_term(id, Terminator::Goto(BlockId(target)), None);
        }
        self.ssa.end_block(&mut self.b, cfg)
    }

    /// The hint of the caught exception of handler block `blk`: the one type its catch
    /// edges catch, `java.lang.Throwable` when every one is a catch-all, else `ref`.
    fn exception_hint(&self, blk: u32) -> TypeHint {
        let mut first: Option<Option<TypeId>> = None;
        let mut single = true;
        for e in self.cfg.preds_of(blk) {
            if let EdgeKind::Catch(t) = e.kind {
                match first {
                    None => first = Some(t),
                    Some(f) if f != t => single = false,
                    Some(_) => {}
                }
            }
        }
        match (single, first) {
            (true, Some(Some(t))) => TypeHint::Exact(t),
            (true, Some(None)) => TypeHint::Exact(self.ctx.throwable),
            _ => TypeHint::Ref,
        }
    }

    // ---- registers and values ----

    fn read(&mut self, reg: u16, at: CodeUnit) -> Result<ValueId> {
        self.ssa.read(&mut self.b, self.cfg, reg, at)
    }

    fn read_wide(&mut self, reg: u16, at: CodeUnit) -> Result<ValueId> {
        self.ssa.read_wide(&mut self.b, self.cfg, reg, at)
    }

    fn read_as(&mut self, reg: u16, wide: bool, at: CodeUnit) -> Result<ValueId> {
        if wide {
            self.read_wide(reg, at)
        } else {
            self.read(reg, at)
        }
    }

    /// Writes `v` to `reg` (the pair from `reg` when `wide`) for the instruction at `at`,
    /// which ends at [`Self::end`].
    fn write(&mut self, reg: u16, v: ValueId, wide: bool, at: CodeUnit) -> Result<()> {
        self.ssa.write(reg, v, wide, at)?;
        self.writes.push(reg, wide, v, self.end);
        Ok(())
    }

    /// A new value defined by `op(dst)` at `at` in block `id`.
    fn def(
        &mut self,
        id: BlockId,
        hint: TypeHint,
        at: CodeUnit,
        op: impl FnOnce(ValueId) -> Op,
    ) -> ValueId {
        let v = self.b.new_value(hint);
        self.b.push_inst(id, op(v), at);
        v
    }

    fn konst(&mut self, id: BlockId, value: ConstValue, hint: TypeHint, at: CodeUnit) -> ValueId {
        self.def(id, hint, at, |dst| Op::Const { dst, value })
    }

    fn mark_zero(&mut self, v: ValueId) {
        if self.zero.len() <= v.index() {
            self.zero.resize(v.index() + 1, false);
        }
        if let Some(z) = self.zero.get_mut(v.index()) {
            *z = true;
        }
    }

    /// Records that `v` is used where Dalvik expects a reference: a `const 0` is `null`.
    fn ref_use(&mut self, v: ValueId) {
        if self.zero.get(v.index()) == Some(&true) {
            self.b.set_hint(v, TypeHint::Null);
        }
    }

    fn push(&mut self, id: BlockId, op: Op, at: CodeUnit) {
        self.b.push_inst(id, op, at);
    }

    // ---- symbols ----

    fn category(&self, t: TypeId) -> Category {
        category(self.ctx.symbols, t)
    }

    fn ty(&self, insn: &Insn) -> Result<TypeId> {
        let index = insn.raw_index();
        self.ctx.map.ty(TypeIdx(index)).ok_or(Error::BadReference {
            at: insn.at(),
            kind: RefKind::Type,
            index,
        })
    }

    fn string(&self, insn: &Insn) -> Result<StringId> {
        let index = insn.raw_index();
        self.ctx
            .map
            .string(StringIdx(index))
            .ok_or(Error::BadReference {
                at: insn.at(),
                kind: RefKind::String,
                index,
            })
    }

    fn field(&self, insn: &Insn) -> Result<(FieldId, TypeId)> {
        let index = insn.raw_index();
        let bad = Error::BadReference {
            at: insn.at(),
            kind: RefKind::Field,
            index,
        };
        let f = self.ctx.map.field(FieldIdx(index)).ok_or(bad.clone())?;
        let sym = self.ctx.symbols.get_field(f).ok_or(bad)?;
        Ok((f, sym.ty))
    }

    fn method(&self, index: u32, at: CodeUnit) -> Result<(MethodId, ProtoId)> {
        let bad = Error::BadReference {
            at,
            kind: RefKind::Method,
            index,
        };
        let m = self.ctx.map.method(MethodIdx(index)).ok_or(bad.clone())?;
        let sym = self.ctx.symbols.get_method(m).ok_or(bad)?;
        Ok((m, sym.proto))
    }

    fn proto(&self, index: u32, at: CodeUnit) -> Result<ProtoId> {
        self.ctx
            .map
            .proto(ProtoIdx(index))
            .ok_or(Error::BadReference {
                at,
                kind: RefKind::Proto,
                index,
            })
    }

    /// Maps an error reading item `index` of a table into a lift error: a bad index, or a
    /// file that cannot be read.
    fn table_error(e: dexrs_format::Error, at: CodeUnit, kind: RefKind, index: u32) -> Error {
        match e {
            dexrs_format::Error::IndexOutOfRange { .. } => Error::BadReference { at, kind, index },
            source => Error::Format {
                at: Some(at),
                source,
            },
        }
    }

    fn method_handle(&self, insn: &Insn) -> Result<MethodHandleId> {
        let at = insn.at();
        let index = insn.raw_index();
        let idx = MethodHandleIdx(index);
        self.ctx
            .dex
            .method_handle(idx)
            .map_err(|e| Self::table_error(e, at, RefKind::MethodHandle, index))?;
        Ok(MethodHandleId {
            dex: self.ctx.dex_id,
            index: idx,
        })
    }

    fn call_site(&self, insn: &Insn) -> Result<(CallSiteId, ProtoId)> {
        let at = insn.at();
        let index = insn.raw_index();
        let idx = CallSiteIdx(index);
        let site = self
            .ctx
            .dex
            .call_site(idx)
            .map_err(|e| Self::table_error(e, at, RefKind::CallSite, index))?;
        let proto = self.proto(site.proto.0, at)?;
        Ok((
            CallSiteId {
                dex: self.ctx.dex_id,
                index: idx,
            },
            proto,
        ))
    }

    /// Whether a value of type `t` fits an access of width `kind`.
    fn fits(&self, kind: ElemKind, t: TypeId) -> bool {
        match (kind, self.category(t)) {
            (ElemKind::Wide, c) => c == Category::Wide,
            (ElemKind::Object, c) => c == Category::Reference,
            (_, c) => c == Category::Narrow,
        }
    }

    // ---- terminators ----

    fn terminator(&mut self, blk: u32, insn: &Insn) -> Result<()> {
        let at = insn.at();
        let id = BlockId(blk);
        let succs = self.cfg.succs_of(blk);
        let target = |k: usize| -> Result<BlockId> {
            succs
                .get(k)
                .map(|e| BlockId(e.block))
                .ok_or(bug("a terminator without its successor"))
        };
        let op = insn.opcode();
        let term = match op {
            Opcode::Goto | Opcode::Goto16 | Opcode::Goto32 => Terminator::Goto(target(0)?),
            Opcode::IfEq
            | Opcode::IfNe
            | Opcode::IfLt
            | Opcode::IfGe
            | Opcode::IfGt
            | Opcode::IfLe => {
                let lhs = self.read(insn.va(), at)?;
                let rhs = self.read(insn.vb(), at)?;
                Terminator::If {
                    cond: cond(op),
                    lhs,
                    rhs: Some(rhs),
                    then_: target(0)?,
                    else_: target(1)?,
                }
            }
            Opcode::IfEqz
            | Opcode::IfNez
            | Opcode::IfLtz
            | Opcode::IfGez
            | Opcode::IfGtz
            | Opcode::IfLez => {
                let lhs = self.read(insn.va(), at)?;
                Terminator::If {
                    cond: cond(op),
                    lhs,
                    rhs: None,
                    then_: target(0)?,
                    else_: target(1)?,
                }
            }
            Opcode::PackedSwitch | Opcode::SparseSwitch => {
                let key = self.read(insn.va(), at)?;
                let cases: Vec<SwitchCase> = self
                    .cfg
                    .cases_of(blk)
                    .iter()
                    .map(|&(key, t)| SwitchCase {
                        key,
                        target: BlockId(t),
                    })
                    .collect();
                let default = target(cases.len())?;
                let table = self.b.add_switch_table(SwitchTable { cases });
                Terminator::Switch {
                    key,
                    table,
                    default,
                }
            }
            Opcode::ReturnVoid => {
                self.check_return(at, Category::Void)?;
                Terminator::Return(None)
            }
            Opcode::Return => {
                self.check_return(at, Category::Narrow)?;
                Terminator::Return(Some(self.read(insn.va(), at)?))
            }
            Opcode::ReturnWide => {
                self.check_return(at, Category::Wide)?;
                Terminator::Return(Some(self.read_wide(insn.va(), at)?))
            }
            Opcode::ReturnObject => {
                self.check_return(at, Category::Reference)?;
                let v = self.read(insn.va(), at)?;
                self.ref_use(v);
                Terminator::Return(Some(v))
            }
            Opcode::Throw => {
                let v = self.read(insn.va(), at)?;
                self.ref_use(v);
                Terminator::Throw(v)
            }
            _ => return Err(bug("an instruction that ends no block ends one")),
        };
        self.b.set_term(id, term, Some(at));
        Ok(())
    }

    fn check_return(&self, at: CodeUnit, want: Category) -> Result<()> {
        if self.category(self.ctx.ret) == want {
            Ok(())
        } else {
            Err(Error::Malformed {
                at,
                what: "the return instruction does not fit the method's return type",
            })
        }
    }

    // ---- instructions ----

    /// Lowers `insn`, which does not end its block, into block `id`; returns how many
    /// instructions it consumed: 2 when `next` is the `move-result*` of its result.
    fn insn(&mut self, id: BlockId, insn: &Insn, next: Option<&Insn>) -> Result<usize> {
        let at = insn.at();
        let (va, vb, vc) = (insn.va(), insn.vb(), insn.vc());
        let op = insn.opcode();
        match op {
            Opcode::Nop => {}
            Opcode::Move
            | Opcode::MoveFrom16
            | Opcode::Move16
            | Opcode::MoveObject
            | Opcode::MoveObjectFrom16
            | Opcode::MoveObject16 => {
                // ART lets a one-register or reference copy move a width conflict.
                let v = self.ssa.read_copy(&mut self.b, self.cfg, vb, at)?;
                self.write(va, v, false, at)?;
            }
            Opcode::MoveWide | Opcode::MoveWideFrom16 | Opcode::MoveWide16 => {
                let v = self.read_wide(vb, at)?;
                self.write(va, v, true, at)?;
            }
            Opcode::Const4 | Opcode::Const16 | Opcode::Const | Opcode::ConstHigh16 => {
                let lit = insn.literal() as i32;
                let v = self.konst(id, ConstValue::I32(lit), TypeHint::Int32, at);
                if lit == 0 {
                    self.mark_zero(v);
                }
                self.write(va, v, false, at)?;
            }
            Opcode::ConstWide16
            | Opcode::ConstWide32
            | Opcode::ConstWide
            | Opcode::ConstWideHigh16 => {
                let v = self.konst(id, ConstValue::I64(insn.literal()), TypeHint::Wide, at);
                self.write(va, v, true, at)?;
            }
            Opcode::ConstString | Opcode::ConstStringJumbo => {
                let s = self.string(insn)?;
                let hint = self.ctx.string.map_or(TypeHint::Ref, TypeHint::Exact);
                let v = self.konst(id, ConstValue::String(s), hint, at);
                self.write(va, v, false, at)?;
            }
            Opcode::ConstClass => {
                let t = self.ty(insn)?;
                let hint = self.ctx.class.map_or(TypeHint::Ref, TypeHint::Exact);
                let v = self.konst(id, ConstValue::Class(t), hint, at);
                self.write(va, v, false, at)?;
            }
            Opcode::ConstMethodHandle => {
                let h = self.method_handle(insn)?;
                let hint = self
                    .ctx
                    .method_handle
                    .map_or(TypeHint::Ref, TypeHint::Exact);
                let v = self.konst(id, ConstValue::MethodHandle(h), hint, at);
                self.write(va, v, false, at)?;
            }
            Opcode::ConstMethodType => {
                let p = self.proto(insn.raw_index(), at)?;
                let hint = self.ctx.method_type.map_or(TypeHint::Ref, TypeHint::Exact);
                let v = self.konst(id, ConstValue::MethodType(p), hint, at);
                self.write(va, v, false, at)?;
            }
            Opcode::MonitorEnter | Opcode::MonitorExit => {
                let obj = self.read(va, at)?;
                self.ref_use(obj);
                let op = if op == Opcode::MonitorEnter {
                    Op::MonitorEnter { obj }
                } else {
                    Op::MonitorExit { obj }
                };
                self.push(id, op, at);
            }
            Opcode::CheckCast => {
                let ty = self.ty(insn)?;
                if self.category(ty) != Category::Reference {
                    return Err(Error::Malformed {
                        at,
                        what: "check-cast to a type that is not a reference type",
                    });
                }
                let obj = self.read(va, at)?;
                self.ref_use(obj);
                let dst = self.def(id, TypeHint::Exact(ty), at, |dst| Op::CheckCast {
                    dst,
                    obj,
                    ty,
                });
                self.write(va, dst, false, at)?;
            }
            Opcode::InstanceOf => {
                let ty = self.ty(insn)?;
                if self.category(ty) != Category::Reference {
                    return Err(Error::Malformed {
                        at,
                        what: "instance-of a type that is not a reference type",
                    });
                }
                let obj = self.read(vb, at)?;
                self.ref_use(obj);
                let dst = self.def(id, TypeHint::Prim(Prim::Boolean), at, |dst| {
                    Op::InstanceOf { dst, obj, ty }
                });
                self.write(va, dst, false, at)?;
            }
            Opcode::ArrayLength => {
                let array = self.read(vb, at)?;
                self.ref_use(array);
                let dst = self.def(id, TypeHint::Prim(Prim::Int), at, |dst| Op::ArrayLength {
                    dst,
                    array,
                });
                self.write(va, dst, false, at)?;
            }
            Opcode::NewInstance => {
                let ty = self.ty(insn)?;
                if !self.ctx.symbols.is_class(ty) {
                    return Err(Error::Malformed {
                        at,
                        what: "new-instance of a type that is not a class",
                    });
                }
                let dst = self.def(id, TypeHint::Exact(ty), at, |dst| Op::NewInstance {
                    dst,
                    ty,
                });
                self.write(va, dst, false, at)?;
            }
            Opcode::NewArray => {
                let ty = self.ty(insn)?;
                if !self.ctx.symbols.is_array(ty) {
                    return Err(Error::Malformed {
                        at,
                        what: "new-array of a type that is not an array type",
                    });
                }
                let len = self.read(vb, at)?;
                let dst = self.def(id, TypeHint::Exact(ty), at, |dst| Op::NewArray {
                    dst,
                    ty,
                    len,
                });
                self.write(va, dst, false, at)?;
            }
            Opcode::FilledNewArray | Opcode::FilledNewArrayRange => {
                return self.filled_new_array(id, insn, next);
            }
            Opcode::FillArrayData => self.fill_array_data(id, insn)?,
            Opcode::CmplFloat
            | Opcode::CmpgFloat
            | Opcode::CmplDouble
            | Opcode::CmpgDouble
            | Opcode::CmpLong => {
                let (cmp, wide) = match op {
                    Opcode::CmplFloat => (CmpOp::CmplFloat, false),
                    Opcode::CmpgFloat => (CmpOp::CmpgFloat, false),
                    Opcode::CmplDouble => (CmpOp::CmplDouble, true),
                    Opcode::CmpgDouble => (CmpOp::CmpgDouble, true),
                    _ => (CmpOp::CmpLong, true),
                };
                let lhs = self.read_as(vb, wide, at)?;
                let rhs = self.read_as(vc, wide, at)?;
                let dst = self.def(id, TypeHint::Prim(Prim::Int), at, |dst| Op::Compare {
                    dst,
                    op: cmp,
                    lhs,
                    rhs,
                });
                self.write(va, dst, false, at)?;
            }
            _ => {
                if let Some(kind) = access_kind(op) {
                    return self.access(id, insn, op, kind).map(|()| 1);
                }
                if InvokeKind::of(op).is_some() {
                    return self.invoke(id, insn, next);
                }
                if let Some(u) = unop(op) {
                    let src = self.read_as(vb, is_wide(u.operand()), at)?;
                    let wide = is_wide(u.result());
                    let hint = if is_conversion(u) {
                        TypeHint::Prim(u.result())
                    } else if wide {
                        TypeHint::Wide
                    } else {
                        TypeHint::Int32
                    };
                    let dst = self.def(id, hint, at, |dst| Op::Unary { dst, op: u, src });
                    self.write(va, dst, wide, at)?;
                    return Ok(1);
                }
                if let Some((bin, kind, form)) = binop(op) {
                    self.binary(id, insn, bin, kind, form)?;
                    return Ok(1);
                }
                return Err(Error::Malformed {
                    at,
                    what: "the instruction cannot appear here",
                });
            }
        }
        Ok(1)
    }

    fn binary(
        &mut self,
        id: BlockId,
        insn: &Insn,
        op: BinOp,
        kind: NumKind,
        form: Form,
    ) -> Result<()> {
        let at = insn.at();
        let (va, vb, vc) = (insn.va(), insn.vb(), insn.vc());
        let wide = matches!(kind, NumKind::Long | NumKind::Double);
        let rhs_wide = wide && !op.is_shift();
        let (lhs, rhs) = match form {
            Form::Three => (self.read_as(vb, wide, at)?, self.read_as(vc, rhs_wide, at)?),
            Form::TwoAddr => (self.read_as(va, wide, at)?, self.read_as(vb, rhs_wide, at)?),
            Form::Lit | Form::RsubLit => {
                let reg = self.read(vb, at)?;
                let lit = self.konst(
                    id,
                    ConstValue::I32(insn.literal() as i32),
                    TypeHint::Int32,
                    at,
                );
                if form == Form::RsubLit {
                    (lit, reg)
                } else {
                    (reg, lit)
                }
            }
        };
        let hint = if wide {
            TypeHint::Wide
        } else {
            TypeHint::Int32
        };
        let dst = self.def(id, hint, at, |dst| Op::Binary {
            dst,
            op,
            kind,
            lhs,
            rhs,
        });
        self.write(va, dst, wide, at)
    }

    /// An array or field access of width `kind`.
    fn access(&mut self, id: BlockId, insn: &Insn, op: Opcode, kind: ElemKind) -> Result<()> {
        let at = insn.at();
        let (va, vb, vc) = (insn.va(), insn.vb(), insn.vc());
        let wide = kind == ElemKind::Wide;
        let group = access_group(op);
        match group {
            Access::ArrayGet => {
                let array = self.read(vb, at)?;
                self.ref_use(array);
                let index = self.read(vc, at)?;
                let hint = match kind {
                    ElemKind::Wide => TypeHint::Wide,
                    ElemKind::Object => TypeHint::Ref,
                    _ => TypeHint::Int32,
                };
                let dst = self.def(id, hint, at, |dst| Op::ArrayGet {
                    dst,
                    kind,
                    array,
                    index,
                });
                self.write(va, dst, wide, at)
            }
            Access::ArrayPut => {
                let value = self.read_as(va, wide, at)?;
                let array = self.read(vb, at)?;
                self.ref_use(array);
                let index = self.read(vc, at)?;
                if kind == ElemKind::Object {
                    self.ref_use(value);
                }
                self.push(
                    id,
                    Op::ArrayPut {
                        kind,
                        array,
                        index,
                        value,
                    },
                    at,
                );
                Ok(())
            }
            Access::InstanceGet | Access::StaticGet => {
                let (field, ty) = self.field(insn)?;
                if !self.fits(kind, ty) {
                    return Err(Error::Malformed {
                        at,
                        what: "the field's type does not fit the access instruction",
                    });
                }
                let dst = if group == Access::InstanceGet {
                    let obj = self.read(vb, at)?;
                    self.ref_use(obj);
                    self.def(id, TypeHint::Exact(ty), at, |dst| Op::InstanceGet {
                        dst,
                        kind,
                        obj,
                        field,
                    })
                } else {
                    self.def(id, TypeHint::Exact(ty), at, |dst| Op::StaticGet {
                        dst,
                        kind,
                        field: FieldTarget::Field(field),
                    })
                };
                self.write(va, dst, wide, at)
            }
            Access::InstancePut | Access::StaticPut => {
                let (field, ty) = self.field(insn)?;
                if !self.fits(kind, ty) {
                    return Err(Error::Malformed {
                        at,
                        what: "the field's type does not fit the access instruction",
                    });
                }
                let value = self.read_as(va, wide, at)?;
                if kind == ElemKind::Object {
                    self.ref_use(value);
                }
                let op = if group == Access::InstancePut {
                    let obj = self.read(vb, at)?;
                    self.ref_use(obj);
                    Op::InstancePut {
                        kind,
                        obj,
                        field,
                        value,
                    }
                } else {
                    Op::StaticPut { kind, field, value }
                };
                self.push(id, op, at);
                Ok(())
            }
        }
    }

    /// The result of the instruction at `at` that the `move-result*` `next` moves, if it
    /// is one: its register and width, after checking that it fits a result of type
    /// `ret`.
    fn result_of(
        &self,
        next: Option<&Insn>,
        ret: TypeId,
    ) -> Result<Option<(u16, bool, CodeUnit, u32)>> {
        let Some(mr) = next.filter(|n| is_move_result(n.opcode())) else {
            return Ok(None);
        };
        let fits = matches!(
            (mr.opcode(), self.category(ret)),
            (Opcode::MoveResult, Category::Narrow)
                | (Opcode::MoveResultWide, Category::Wide)
                | (Opcode::MoveResultObject, Category::Reference)
        );
        if !fits {
            return Err(Error::Malformed {
                at: mr.at(),
                what: "the move-result* does not fit the type of the result",
            });
        }
        Ok(Some((
            mr.va(),
            mr.opcode() == Opcode::MoveResultWide,
            mr.at(),
            end_of(mr),
        )))
    }

    fn invoke(&mut self, id: BlockId, insn: &Insn, next: Option<&Insn>) -> Result<usize> {
        let at = insn.at();
        let op = insn.opcode();
        let kind = InvokeKind::of(op).ok_or(bug("an invoke without a kind"))?;
        let symbols = self.ctx.symbols;
        let raw = insn.raw_index();
        let (target, receiver, proto) = match kind {
            InvokeKind::Polymorphic => {
                let (method, _) = self.method(raw, at)?;
                let index = insn
                    .proto_index()
                    .ok_or(bug("invoke-polymorphic without a prototype"))?;
                let proto = self.proto(index, at)?;
                (InvokeTarget::Polymorphic { method, proto }, true, proto)
            }
            InvokeKind::Custom => {
                let (site, proto) = self.call_site(insn)?;
                (InvokeTarget::CallSite(site), false, proto)
            }
            _ => {
                let (method, proto) = self.method(raw, at)?;
                (
                    InvokeTarget::Method(method),
                    kind != InvokeKind::Static,
                    proto,
                )
            }
        };
        let proto = proto_sym(symbols, proto, at)?;
        self.regs.clear();
        self.regs.extend(insn.arg_regs());
        self.vals.clear();
        let mismatch = Error::Malformed {
            at,
            what: "the argument registers do not fit the prototype",
        };
        let mut k = 0usize;
        if receiver {
            let reg = self.regs.get(k).copied().ok_or(mismatch.clone())?;
            let v = self.read(reg, at)?;
            self.ref_use(v);
            self.vals.push(v);
            k += 1;
        }
        for &p in &proto.params {
            let reg = self.regs.get(k).copied().ok_or(mismatch.clone())?;
            let v = match self.category(p) {
                Category::Wide => {
                    let hi = self.regs.get(k + 1).copied();
                    if hi.is_none() || hi != reg.checked_add(1) {
                        return Err(Error::Malformed {
                            at,
                            what: "a wide argument is not in a register pair",
                        });
                    }
                    k += 2;
                    self.read_wide(reg, at)?
                }
                Category::Narrow => {
                    k += 1;
                    self.read(reg, at)?
                }
                Category::Reference => {
                    k += 1;
                    let v = self.read(reg, at)?;
                    self.ref_use(v);
                    v
                }
                Category::Void | Category::Invalid => {
                    return Err(Error::Malformed {
                        at,
                        what: "a parameter of the prototype has no register width",
                    });
                }
            };
            self.vals.push(v);
        }
        if k != self.regs.len() {
            return Err(mismatch);
        }
        let args = self.b.operands(&self.vals);
        let result = self.result_of(next, proto.ret)?;
        let dst = result.map(|_| self.b.new_value(TypeHint::Exact(proto.ret)));
        self.push(
            id,
            Op::Invoke {
                dst,
                kind,
                target,
                args,
            },
            at,
        );
        match (dst, result) {
            (Some(v), Some((reg, wide, mat, end))) => {
                self.end = end;
                self.write(reg, v, wide, mat)?;
                Ok(2)
            }
            _ => Ok(1),
        }
    }

    fn filled_new_array(&mut self, id: BlockId, insn: &Insn, next: Option<&Insn>) -> Result<usize> {
        let at = insn.at();
        let ty = self.ty(insn)?;
        let comp = match component(self.ctx.symbols, ty) {
            None => {
                return Err(Error::Malformed {
                    at,
                    what: "filled-new-array of a type that is not an array type",
                });
            }
            Some((c @ (Category::Narrow | Category::Reference), _)) => c,
            Some(_) => {
                return Err(Error::Malformed {
                    at,
                    what: "filled-new-array of an array of wide values",
                });
            }
        };
        self.regs.clear();
        self.regs.extend(insn.arg_regs());
        self.vals.clear();
        for k in 0..self.regs.len() {
            let reg = self.regs.get(k).copied().unwrap_or(0);
            let v = self.read(reg, at)?;
            if comp == Category::Reference {
                self.ref_use(v);
            }
            self.vals.push(v);
        }
        let elems = self.b.operands(&self.vals);
        let result = self.result_of(next, ty)?;
        let dst = result.map(|_| self.b.new_value(TypeHint::Exact(ty)));
        self.push(id, Op::FilledNewArray { dst, ty, elems }, at);
        match (dst, result) {
            (Some(v), Some((reg, wide, mat, end))) => {
                self.end = end;
                self.write(reg, v, wide, mat)?;
                Ok(2)
            }
            _ => Ok(1),
        }
    }

    fn fill_array_data(&mut self, id: BlockId, insn: &Insn) -> Result<()> {
        let at = insn.at();
        let array = self.read(insn.va(), at)?;
        self.ref_use(array);
        let payload = insn
            .payload_target()
            .ok_or(Error::TargetOutOfCode { at, target: None })?;
        let p = FillArrayData::parse(self.ctx.code, payload)
            .map_err(|source| Error::Payload { at, source })?;
        let width = p.element_width();
        if !matches!(width, 1 | 2 | 4 | 8) {
            return Err(Error::Malformed {
                at,
                what: "the element width of the fill-array-data payload is not 1, 2, 4 or 8",
            });
        }
        if let Some(TypeHint::Exact(t)) = self.b.hint(array) {
            match component(self.ctx.symbols, t) {
                Some((Category::Narrow | Category::Wide, w)) if w == width => {}
                Some((Category::Narrow | Category::Wide, _)) => {
                    return Err(Error::Malformed {
                        at,
                        what: "the element width of the payload does not fit the array type",
                    });
                }
                _ => {
                    return Err(Error::Malformed {
                        at,
                        what: "fill-array-data fills a value that is no array of primitives",
                    });
                }
            }
        }
        let data = p.data();
        self.data_budget = self
            .data_budget
            .checked_sub(data.len())
            .ok_or(Error::Malformed {
                at,
                what: "the fill-array-data payloads are shared beyond the size of the code",
            })?;
        let data = self.b.add_array_data(ArrayData {
            element_width: width,
            data: data.to_vec(),
        });
        self.push(id, Op::FillArrayData { array, data }, at);
        Ok(())
    }
}

fn cond(op: Opcode) -> Cond {
    match op {
        Opcode::IfEq | Opcode::IfEqz => Cond::Eq,
        Opcode::IfNe | Opcode::IfNez => Cond::Ne,
        Opcode::IfLt | Opcode::IfLtz => Cond::Lt,
        Opcode::IfGe | Opcode::IfGez => Cond::Ge,
        Opcode::IfGt | Opcode::IfGtz => Cond::Gt,
        _ => Cond::Le,
    }
}

const fn is_wide(p: Prim) -> bool {
    matches!(p, Prim::Long | Prim::Double)
}

/// Whether `u` converts between types, rather than negating or inverting.
const fn is_conversion(u: UnOp) -> bool {
    !matches!(
        u,
        UnOp::NegInt
            | UnOp::NotInt
            | UnOp::NegLong
            | UnOp::NotLong
            | UnOp::NegFloat
            | UnOp::NegDouble
    )
}

const fn unop(op: Opcode) -> Option<UnOp> {
    Some(match op {
        Opcode::NegInt => UnOp::NegInt,
        Opcode::NotInt => UnOp::NotInt,
        Opcode::NegLong => UnOp::NegLong,
        Opcode::NotLong => UnOp::NotLong,
        Opcode::NegFloat => UnOp::NegFloat,
        Opcode::NegDouble => UnOp::NegDouble,
        Opcode::IntToLong => UnOp::IntToLong,
        Opcode::IntToFloat => UnOp::IntToFloat,
        Opcode::IntToDouble => UnOp::IntToDouble,
        Opcode::LongToInt => UnOp::LongToInt,
        Opcode::LongToFloat => UnOp::LongToFloat,
        Opcode::LongToDouble => UnOp::LongToDouble,
        Opcode::FloatToInt => UnOp::FloatToInt,
        Opcode::FloatToLong => UnOp::FloatToLong,
        Opcode::FloatToDouble => UnOp::FloatToDouble,
        Opcode::DoubleToInt => UnOp::DoubleToInt,
        Opcode::DoubleToLong => UnOp::DoubleToLong,
        Opcode::DoubleToFloat => UnOp::DoubleToFloat,
        Opcode::IntToByte => UnOp::IntToByte,
        Opcode::IntToChar => UnOp::IntToChar,
        Opcode::IntToShort => UnOp::IntToShort,
        _ => return None,
    })
}

/// Where the operands of a binary instruction come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// `op vAA, vBB, vCC`.
    Three,
    /// `op/2addr vA, vB`: `vA = vA op vB`.
    TwoAddr,
    /// `op/lit16` and `op/lit8`: `vA = vB op #lit`.
    Lit,
    /// `rsub-int` and `rsub-int/lit8`: `vA = #lit - vB`.
    RsubLit,
}

const fn binop(op: Opcode) -> Option<(BinOp, NumKind, Form)> {
    use BinOp::{Add, And, Div, Mul, Or, Rem, Shl, Shr, Sub, Ushr, Xor};
    use Form::{Lit, RsubLit, Three, TwoAddr};
    use NumKind::{Double, Float, Int, Long};
    Some(match op {
        Opcode::AddInt => (Add, Int, Three),
        Opcode::SubInt => (Sub, Int, Three),
        Opcode::MulInt => (Mul, Int, Three),
        Opcode::DivInt => (Div, Int, Three),
        Opcode::RemInt => (Rem, Int, Three),
        Opcode::AndInt => (And, Int, Three),
        Opcode::OrInt => (Or, Int, Three),
        Opcode::XorInt => (Xor, Int, Three),
        Opcode::ShlInt => (Shl, Int, Three),
        Opcode::ShrInt => (Shr, Int, Three),
        Opcode::UshrInt => (Ushr, Int, Three),
        Opcode::AddLong => (Add, Long, Three),
        Opcode::SubLong => (Sub, Long, Three),
        Opcode::MulLong => (Mul, Long, Three),
        Opcode::DivLong => (Div, Long, Three),
        Opcode::RemLong => (Rem, Long, Three),
        Opcode::AndLong => (And, Long, Three),
        Opcode::OrLong => (Or, Long, Three),
        Opcode::XorLong => (Xor, Long, Three),
        Opcode::ShlLong => (Shl, Long, Three),
        Opcode::ShrLong => (Shr, Long, Three),
        Opcode::UshrLong => (Ushr, Long, Three),
        Opcode::AddFloat => (Add, Float, Three),
        Opcode::SubFloat => (Sub, Float, Three),
        Opcode::MulFloat => (Mul, Float, Three),
        Opcode::DivFloat => (Div, Float, Three),
        Opcode::RemFloat => (Rem, Float, Three),
        Opcode::AddDouble => (Add, Double, Three),
        Opcode::SubDouble => (Sub, Double, Three),
        Opcode::MulDouble => (Mul, Double, Three),
        Opcode::DivDouble => (Div, Double, Three),
        Opcode::RemDouble => (Rem, Double, Three),
        Opcode::AddInt2addr => (Add, Int, TwoAddr),
        Opcode::SubInt2addr => (Sub, Int, TwoAddr),
        Opcode::MulInt2addr => (Mul, Int, TwoAddr),
        Opcode::DivInt2addr => (Div, Int, TwoAddr),
        Opcode::RemInt2addr => (Rem, Int, TwoAddr),
        Opcode::AndInt2addr => (And, Int, TwoAddr),
        Opcode::OrInt2addr => (Or, Int, TwoAddr),
        Opcode::XorInt2addr => (Xor, Int, TwoAddr),
        Opcode::ShlInt2addr => (Shl, Int, TwoAddr),
        Opcode::ShrInt2addr => (Shr, Int, TwoAddr),
        Opcode::UshrInt2addr => (Ushr, Int, TwoAddr),
        Opcode::AddLong2addr => (Add, Long, TwoAddr),
        Opcode::SubLong2addr => (Sub, Long, TwoAddr),
        Opcode::MulLong2addr => (Mul, Long, TwoAddr),
        Opcode::DivLong2addr => (Div, Long, TwoAddr),
        Opcode::RemLong2addr => (Rem, Long, TwoAddr),
        Opcode::AndLong2addr => (And, Long, TwoAddr),
        Opcode::OrLong2addr => (Or, Long, TwoAddr),
        Opcode::XorLong2addr => (Xor, Long, TwoAddr),
        Opcode::ShlLong2addr => (Shl, Long, TwoAddr),
        Opcode::ShrLong2addr => (Shr, Long, TwoAddr),
        Opcode::UshrLong2addr => (Ushr, Long, TwoAddr),
        Opcode::AddFloat2addr => (Add, Float, TwoAddr),
        Opcode::SubFloat2addr => (Sub, Float, TwoAddr),
        Opcode::MulFloat2addr => (Mul, Float, TwoAddr),
        Opcode::DivFloat2addr => (Div, Float, TwoAddr),
        Opcode::RemFloat2addr => (Rem, Float, TwoAddr),
        Opcode::AddDouble2addr => (Add, Double, TwoAddr),
        Opcode::SubDouble2addr => (Sub, Double, TwoAddr),
        Opcode::MulDouble2addr => (Mul, Double, TwoAddr),
        Opcode::DivDouble2addr => (Div, Double, TwoAddr),
        Opcode::RemDouble2addr => (Rem, Double, TwoAddr),
        Opcode::AddIntLit16 | Opcode::AddIntLit8 => (Add, Int, Lit),
        Opcode::RsubInt | Opcode::RsubIntLit8 => (Sub, Int, RsubLit),
        Opcode::MulIntLit16 | Opcode::MulIntLit8 => (Mul, Int, Lit),
        Opcode::DivIntLit16 | Opcode::DivIntLit8 => (Div, Int, Lit),
        Opcode::RemIntLit16 | Opcode::RemIntLit8 => (Rem, Int, Lit),
        Opcode::AndIntLit16 | Opcode::AndIntLit8 => (And, Int, Lit),
        Opcode::OrIntLit16 | Opcode::OrIntLit8 => (Or, Int, Lit),
        Opcode::XorIntLit16 | Opcode::XorIntLit8 => (Xor, Int, Lit),
        Opcode::ShlIntLit8 => (Shl, Int, Lit),
        Opcode::ShrIntLit8 => (Shr, Int, Lit),
        Opcode::UshrIntLit8 => (Ushr, Int, Lit),
        _ => return None,
    })
}

/// Which kind of access an `aget*`, `aput*`, `iget*`, `iput*`, `sget*` or `sput*` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    ArrayGet,
    ArrayPut,
    InstanceGet,
    InstancePut,
    StaticGet,
    StaticPut,
}

const fn access_group(op: Opcode) -> Access {
    match op.byte() {
        0x44..=0x4a => Access::ArrayGet,
        0x4b..=0x51 => Access::ArrayPut,
        0x52..=0x58 => Access::InstanceGet,
        0x59..=0x5f => Access::InstancePut,
        0x60..=0x66 => Access::StaticGet,
        _ => Access::StaticPut,
    }
}

/// The access width of an array or field instruction, `None` for any other opcode.
const fn access_kind(op: Opcode) -> Option<ElemKind> {
    if op.is_unused() || op.is_payload() {
        return None;
    }
    // Each group of seven runs: plain, wide, object, boolean, byte, char, short.
    let byte = op.byte();
    if byte < 0x44 || byte > 0x6d {
        return None;
    }
    Some(match (byte - 0x44) % 7 {
        0 => ElemKind::Int,
        1 => ElemKind::Wide,
        2 => ElemKind::Object,
        3 => ElemKind::Boolean,
        4 => ElemKind::Byte,
        5 => ElemKind::Char,
        _ => ElemKind::Short,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_opcodes_map_to_their_width_and_group() {
        assert_eq!(access_kind(Opcode::Aget), Some(ElemKind::Int));
        assert_eq!(access_kind(Opcode::AputWide), Some(ElemKind::Wide));
        assert_eq!(access_kind(Opcode::IgetObject), Some(ElemKind::Object));
        assert_eq!(access_kind(Opcode::IputBoolean), Some(ElemKind::Boolean));
        assert_eq!(access_kind(Opcode::SgetByte), Some(ElemKind::Byte));
        assert_eq!(access_kind(Opcode::SputChar), Some(ElemKind::Char));
        assert_eq!(access_kind(Opcode::SputShort), Some(ElemKind::Short));
        assert_eq!(access_kind(Opcode::InvokeVirtual), None);
        assert_eq!(access_kind(Opcode::IfLez), None);
        assert_eq!(access_group(Opcode::AgetShort), Access::ArrayGet);
        assert_eq!(access_group(Opcode::Aput), Access::ArrayPut);
        assert_eq!(access_group(Opcode::IgetWide), Access::InstanceGet);
        assert_eq!(access_group(Opcode::IputShort), Access::InstancePut);
        assert_eq!(access_group(Opcode::Sget), Access::StaticGet);
        assert_eq!(access_group(Opcode::SputObject), Access::StaticPut);
    }

    #[test]
    fn every_arithmetic_opcode_has_one_operation() {
        let mut binary = 0;
        let mut unary = 0;
        for byte in 0..=255u8 {
            let op = Opcode::from_byte(byte);
            if binop(op).is_some() {
                binary += 1;
                assert!(unop(op).is_none() && access_kind(op).is_none());
            }
            if unop(op).is_some() {
                unary += 1;
            }
        }
        // 0x90..=0xe2 minus nothing: 32 + 32 + 8 + 11 binary forms, 21 unary.
        assert_eq!(binary, 83);
        assert_eq!(unary, 21);
        assert_eq!(
            binop(Opcode::RsubIntLit8),
            Some((BinOp::Sub, NumKind::Int, Form::RsubLit))
        );
        assert_eq!(
            binop(Opcode::ShlLong2addr),
            Some((BinOp::Shl, NumKind::Long, Form::TwoAddr))
        );
        assert!(is_conversion(UnOp::IntToChar) && !is_conversion(UnOp::NegDouble));
    }
}
