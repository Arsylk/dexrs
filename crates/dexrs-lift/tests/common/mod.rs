//! Shared helpers of the lifter's integration tests: loading an artifact into a program
//! and lifting every method of it with both verifiers.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use dexrs_container::{Artifact, DexEntry};
use dexrs_insn::{CodeUnit, Flags, Opcode, decode};
use dexrs_ir::{MethodIr, Op};
use dexrs_model::{ClassDef, ClassSet, MethodDef, Program, Role};

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A finished program of every entry, as primary code.
pub fn program<'a>(entries: &'a [DexEntry<'_>]) -> Program<'a> {
    program_with(entries, None)
}

/// [`program`] with the classes of `framework` as framework classes.
pub fn program_with<'a>(
    entries: &'a [DexEntry<'_>],
    framework: Option<&'a ClassSet>,
) -> Program<'a> {
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().unwrap();
    program
}

/// The descriptor of a method, `Lclass;->name(params)ret`.
pub fn name(program: &Program<'_>, method: &MethodDef) -> String {
    program.symbols().method_descriptor(method.id)
}

/// Checks the positions of a lifted method against its code: every instruction and
/// terminator sits at a Dalvik instruction that lifts to that operation.
pub fn check_positions(ir: &MethodIr, insns: &[u8]) -> Result<(), String> {
    let at = |at: CodeUnit| decode(insns, at).map_err(|e| format!("{at}: {e}"));
    for inst in &ir.insts {
        if inst.op.is_phi() || inst.op.is_exception() {
            continue;
        }
        let insn = at(inst.at)?;
        let byte = insn.opcode().byte();
        let ok = match inst.op {
            // const*, and the literal operand of the /lit8 and /lit16 forms.
            Op::Const { .. } => matches!(byte, 0x12..=0x1c | 0xd0..=0xe2 | 0xfe | 0xff),
            Op::Unary { .. } => matches!(byte, 0x7b..=0x8f),
            Op::Binary { .. } => matches!(byte, 0x90..=0xe2),
            Op::Compare { .. } => matches!(byte, 0x2d..=0x31),
            Op::ArrayGet { .. } => matches!(byte, 0x44..=0x4a),
            Op::ArrayPut { .. } => matches!(byte, 0x4b..=0x51),
            Op::InstanceGet { .. } => matches!(byte, 0x52..=0x58),
            Op::InstancePut { .. } => matches!(byte, 0x59..=0x5f),
            Op::StaticGet { .. } => matches!(byte, 0x60..=0x66),
            Op::StaticPut { .. } => matches!(byte, 0x67..=0x6d),
            Op::Invoke { .. } => insn.flags().contains(Flags::INVOKE),
            Op::FilledNewArray { .. } => matches!(byte, 0x24 | 0x25),
            Op::FillArrayData { .. } => byte == 0x26,
            Op::MonitorEnter { .. } => byte == 0x1d,
            Op::MonitorExit { .. } => byte == 0x1e,
            Op::CheckCast { .. } => byte == 0x1f,
            Op::InstanceOf { .. } => byte == 0x20,
            Op::ArrayLength { .. } => byte == 0x21,
            Op::NewInstance { .. } => byte == 0x22,
            Op::NewArray { .. } => byte == 0x23,
            Op::Phi { .. } | Op::Exception { .. } => true,
        };
        if !ok || insn.is_payload() {
            return Err(format!(
                "{}: {} lifted from {}",
                inst.at,
                inst.op.name(),
                insn.name()
            ));
        }
    }
    for b in &ir.blocks {
        if let Some(t) = b.term_at {
            let insn = at(t)?;
            let ends = insn
                .flags()
                .intersects(Flags::BRANCH | Flags::SWITCH | Flags::RETURN)
                || insn.opcode() == Opcode::Throw;
            if !ends {
                return Err(format!("{t}: a terminator lifted from {}", insn.name()));
            }
        }
    }
    Ok(())
}

/// The debug locals of lifted methods and their bindings (`docs/IR.md` §6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Locals {
    /// Local variable ranges.
    pub ranges: u64,
    /// Ranges whose debug info declares a type.
    pub typed: u64,
    /// Ranges with at least one binding.
    pub bound: u64,
    /// Ranges a write ended before their end.
    pub ended: u64,
    /// Bindings.
    pub bindings: u64,
}

impl Locals {
    /// The counts of one lifted method.
    pub fn of(ir: &MethodIr) -> Self {
        let mut bound = 0u64;
        let mut last = None;
        for b in &ir.local_bindings {
            if last != Some(b.local) {
                bound += 1;
                last = Some(b.local);
            }
        }
        Self {
            ranges: ir.meta.locals.len() as u64,
            typed: ir.meta.locals.iter().filter(|l| l.ty.is_some()).count() as u64,
            bound,
            ended: u64::from(ir.locals_ended),
            bindings: ir.local_bindings.len() as u64,
        }
    }

    /// Adds `other`'s counts.
    pub fn add(&mut self, other: Self) {
        self.ranges += other.ranges;
        self.typed += other.typed;
        self.bound += other.bound;
        self.ended += other.ended;
        self.bindings += other.bindings;
    }
}

impl std::fmt::Display for Locals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} local ranges ({} typed): {} bound, {} ended early, {} bindings",
            self.ranges, self.typed, self.bound, self.ended, self.bindings
        )
    }
}

/// What lifting every method of a program gave.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Methods with code.
    pub methods: usize,
    /// Methods lifted and verified.
    pub lifted: usize,
    /// Code units lifted.
    pub units: u64,
    /// IR instructions and blocks of the lifted methods.
    pub insts: u64,
    pub blocks: u64,
    /// Lift errors: kind -> (count, first methods with their offsets).
    pub errors: BTreeMap<&'static str, (usize, Vec<String>)>,
    /// Every lift error: the method, the kind and the code unit.
    pub failed: Vec<(String, &'static str, Option<CodeUnit>)>,
    /// Verifier failures of `verify` or `verify_with` (must stay empty).
    pub verify_failures: Vec<String>,
    /// Position check failures (must stay empty).
    pub position_failures: Vec<String>,
    /// Total time spent lifting.
    pub time: Duration,
    /// The slowest lifts, slowest first.
    pub slowest: Vec<(Duration, String, u32)>,
    /// The debug locals of the lifted methods and their bindings.
    pub locals: Locals,
    /// The fuel all lifts consumed, and the most one method consumed with its name.
    pub fuel: u64,
    pub max_fuel: (u64, String),
}

impl Outcome {
    fn record_slow(&mut self, dt: Duration, name: impl FnOnce() -> String, units: u32) {
        const KEEP: usize = 5;
        if self.slowest.len() < KEEP || self.slowest.last().is_some_and(|s| dt > s.0) {
            self.slowest.push((dt, name(), units));
            self.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
            self.slowest.truncate(KEEP);
        }
    }

    /// Adds `other`'s counts to this one.
    pub fn merge(&mut self, other: Outcome) {
        self.methods += other.methods;
        self.lifted += other.lifted;
        self.units += other.units;
        self.insts += other.insts;
        self.blocks += other.blocks;
        for (kind, (n, first)) in other.errors {
            let slot = self.errors.entry(kind).or_default();
            slot.0 += n;
            for f in first {
                if slot.1.len() < 20 {
                    slot.1.push(f);
                }
            }
        }
        self.failed.extend(other.failed);
        self.verify_failures.extend(other.verify_failures);
        self.position_failures.extend(other.position_failures);
        self.time += other.time;
        for (dt, name, units) in other.slowest {
            self.record_slow(dt, || name, units);
        }
        self.locals.add(other.locals);
        self.fuel += other.fuel;
        if other.max_fuel.0 > self.max_fuel.0 {
            self.max_fuel = other.max_fuel;
        }
    }

    /// The lift errors as one line per kind.
    pub fn error_summary(&self) -> String {
        let mut out = String::new();
        for (kind, (n, first)) in &self.errors {
            let _ = writeln!(out, "  {kind}: {n}");
            for f in first {
                let _ = writeln!(out, "    {f}");
            }
        }
        out
    }
}

/// Lifts one method and checks it, recording the result in `out`.
pub fn lift_one(program: &Program<'_>, class: &ClassDef, method: &MethodDef, out: &mut Outcome) {
    let Some(off) = method.code else { return };
    out.methods += 1;
    let dex = program.dex(class.dex);
    let code = match dex.code(off) {
        Ok(code) => code,
        Err(e) => {
            let slot = out.errors.entry("code-item").or_default();
            slot.0 += 1;
            if slot.1.len() < 20 {
                slot.1.push(format!("{}: {e}", name(program, method)));
            }
            return;
        }
    };
    let start = Instant::now();
    let mut fuel = dexrs_ir::Fuel::unlimited();
    let result = dexrs_lift::lift(program, class.dex, class, method, &code, &mut fuel);
    let dt = start.elapsed();
    let used = u64::MAX - fuel.remaining();
    out.fuel += used;
    if used > out.max_fuel.0 {
        out.max_fuel = (used, name(program, method));
    }
    out.time += dt;
    out.record_slow(dt, || name(program, method), code.insns_size());
    let ir = match result {
        Ok(ir) => ir,
        Err(e) if e.is_bug() => {
            out.verify_failures
                .push(format!("{}: {e}", name(program, method)));
            return;
        }
        Err(e) => {
            let slot = out.errors.entry(e.kind()).or_default();
            slot.0 += 1;
            if slot.1.len() < 20 {
                slot.1.push(format!("{}: {e}", name(program, method)));
            }
            out.failed.push((name(program, method), e.kind(), e.at()));
            return;
        }
    };
    if let Err(e) = dexrs_ir::verify(&ir) {
        out.verify_failures
            .push(format!("{}: {e}", name(program, method)));
        return;
    }
    if let Err(e) = dexrs_ir::verify_with(&ir, program.symbols()) {
        out.verify_failures
            .push(format!("{}: {e}", name(program, method)));
        return;
    }
    if let Err(e) = check_positions(&ir, code.insns) {
        out.position_failures
            .push(format!("{}: {e}", name(program, method)));
        return;
    }
    out.lifted += 1;
    out.locals.add(Locals::of(&ir));
    out.units += u64::from(code.insns_size());
    out.insts += ir.insts.len() as u64;
    out.blocks += ir.blocks.len() as u64;
}

/// Lifts every method with code of every class definition of `program`, the shadowed
/// ones included.
pub fn lift_all(program: &Program<'_>) -> Outcome {
    let mut out = Outcome::default();
    for class in program.definitions() {
        for method in &class.methods {
            lift_one(program, class, method, &mut out);
        }
    }
    out
}
