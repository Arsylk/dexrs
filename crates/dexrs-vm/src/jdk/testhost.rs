//! A [`Host`] for the emulations' unit tests: a heap, fuel and options, and no program.

use std::rc::Rc;

use dexrs_ir::Fuel;
use dexrs_plugin::WireValue;

use super::{Host, JdkMember, lookup};
use crate::options::DeobfOptions;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{EvalValue, Heap, ObjId, Origin};

/// A host without a program: scratch objects never exist, so their members refuse.
pub(crate) struct TestHost {
    pub heap: Heap,
    pub fuel: Fuel,
    pub opts: DeobfOptions,
}

impl TestHost {
    /// A host with `min-sdk` 24 and unlimited fuel.
    pub fn new() -> Self {
        Self::with_sdk(24)
    }

    /// A host with `min-sdk` `sdk`.
    pub fn with_sdk(sdk: u32) -> Self {
        Self {
            heap: Heap::new(),
            fuel: Fuel::unlimited(),
            opts: DeobfOptions {
                min_sdk: sdk,
                ..DeobfOptions::default()
            },
        }
    }

    /// A heap value from the value form.
    pub fn v(&mut self, w: &WireValue) -> EvalValue {
        self.heap.import_with(w, Origin::Fresh).unwrap()
    }

    /// A string value.
    pub fn s(&mut self, s: &str) -> EvalValue {
        self.v(&WireValue::string(s))
    }

    /// Calls the row of `class.name desc` over `args`.
    pub fn call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let row: &'static JdkMember =
            lookup(class, name, desc).unwrap_or_else(|| panic!("no row {class}.{name}{desc}"));
        super::call(self, row, args)
    }

    /// Calls a row and exports its result by the row's return type.
    pub fn eval(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<WireValue>> {
        let out = self.call(class, name, desc, args)?;
        let ret = desc.rsplit(')').next().unwrap_or("V");
        Ok(match out {
            None => None,
            Some(v) => Some(
                self.heap
                    .export(&v, ret)
                    .ok_or(Refusal::new(Reason::Unrepresentable, "test export"))?,
            ),
        })
    }

    /// The text of a string value.
    pub fn text(&self, v: &EvalValue) -> String {
        String::from_utf16(&self.heap.str_of(v).unwrap().unwrap()).unwrap()
    }
}

impl Host for TestHost {
    fn heap(&self) -> &Heap {
        &self.heap
    }

    fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }

    fn opts(&self) -> &DeobfOptions {
        &self.opts
    }

    fn charge(&mut self, units: u64) -> EvalResult<()> {
        self.fuel.consume(units).map_err(Refusal::from)
    }

    fn program_to_string(&mut self, _obj: ObjId) -> EvalResult<Rc<[u16]>> {
        refuse(Reason::Identity, "no program")
    }

    fn program_hash_code(&mut self, _obj: ObjId) -> EvalResult<i32> {
        refuse(Reason::Identity, "no program")
    }

    fn program_equals(&mut self, _obj: ObjId, _other: &EvalValue) -> EvalResult<bool> {
        refuse(Reason::Identity, "no program")
    }
}
