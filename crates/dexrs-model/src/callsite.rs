//! Call sites and method handles in program terms, decoded on demand from
//! their entry through its [`DexMap`](crate::DexMap).

use dexrs_format::{MethodHandleKind, MethodHandleTarget};

use crate::decl::{ProgramValue, handle_id};
use crate::error::{Error, Result};
use crate::ids::{CallSiteId, DexId, FieldId, MethodHandleId, MethodId, ProtoId, StringId};
use crate::program::Program;

/// What a method handle refers to: a method for the invoke kinds, a field
/// for the accessor kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandleTarget {
    /// The method of an `invoke-*` handle.
    Method(MethodId),
    /// The field of a `static-get`, `static-put`, `instance-get` or
    /// `instance-put` handle.
    Field(FieldId),
}

/// A method handle in program terms, see [`Program::method_handle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MethodHandleSym {
    /// What the handle does; never [`MethodHandleKind::Unknown`].
    pub kind: MethodHandleKind,
    /// What it refers to.
    pub target: HandleTarget,
}

/// A call site in program terms, see [`Program::call_site`].
#[derive(Clone, Debug, PartialEq)]
pub struct CallSiteSym {
    /// The bootstrap method handle.
    pub bootstrap: MethodHandleId,
    /// The name of the method to link.
    pub name: StringId,
    /// The type of the method to link.
    pub proto: ProtoId,
    /// The extra arguments the bootstrap method takes, after the lookup,
    /// name and type.
    pub args: Box<[ProgramValue]>,
}

impl Program<'_> {
    /// The entry `dex`, or the error for a foreign one.
    fn entry(&self, dex: DexId) -> Result<(&dexrs_format::Dex<'_>, &crate::DexMap)> {
        match (self.get_dex(dex), self.dex_map(dex)) {
            (Some(d), Some(m)) => Ok((d, m)),
            _ => Err(Error::BadItem {
                dex,
                what: "DEX entry",
                index: u32::from(dex.0),
            }),
        }
    }

    fn format_error(&self, dex: DexId, source: dexrs_format::Error) -> Error {
        Error::Format {
            dex,
            name: self
                .dex_info(dex)
                .map_or_else(|| "?".into(), |i| i.name.clone()),
            source,
        }
    }

    /// Call site `id`: its bootstrap method handle, the name and type of the
    /// method it links and its extra arguments, decoded from its entry.
    ///
    /// Fails with [`Error::Format`] when the `call_site_item` cannot be read
    /// (its index past the table included) and with [`Error::BadItem`] when
    /// `id` names no entry of the program or an index the item holds lies
    /// past its table.
    pub fn call_site(&self, id: CallSiteId) -> Result<CallSiteSym> {
        let (dex, map) = self.entry(id.dex)?;
        let site = dex
            .call_site(id.index)
            .map_err(|e| self.format_error(id.dex, e))?;
        let bad = |what, index| Error::BadItem {
            dex: id.dex,
            what,
            index,
        };
        let bootstrap = handle_id(id.dex, dex, site.method_handle)?;
        let name = map
            .string(site.method_name)
            .ok_or_else(|| bad("string index", site.method_name.0))?;
        let proto = map
            .proto(site.proto)
            .ok_or_else(|| bad("proto index", site.proto.0))?;
        let mut args = Vec::new();
        for v in site.extra_args() {
            let v = v.map_err(|e| self.format_error(id.dex, e))?;
            args.push(self.encoded_value(id.dex, dex, map, v)?);
        }
        Ok(CallSiteSym {
            bootstrap,
            name,
            proto,
            args: args.into_boxed_slice(),
        })
    }

    /// Method handle `id`: its kind and the method or field it refers to.
    ///
    /// Fails with [`Error::Format`] when the `method_handle_item` cannot be
    /// read (its index past the table included) and with
    /// [`Error::BadItem`] when `id` names no entry of the program, the
    /// handle's kind is not one the format defines, or its target index lies
    /// past its table.
    pub fn method_handle(&self, id: MethodHandleId) -> Result<MethodHandleSym> {
        let (dex, map) = self.entry(id.dex)?;
        let item = dex
            .method_handle(id.index)
            .map_err(|e| self.format_error(id.dex, e))?;
        let bad = |what, index| Error::BadItem {
            dex: id.dex,
            what,
            index,
        };
        let target = match item.target() {
            MethodHandleTarget::Method(m) => {
                HandleTarget::Method(map.method(m).ok_or_else(|| bad("method index", m.0))?)
            }
            MethodHandleTarget::Field(f) => {
                HandleTarget::Field(map.field(f).ok_or_else(|| bad("field index", f.0))?)
            }
            MethodHandleTarget::Unknown(_) => {
                return Err(bad("method handle kind", u32::from(item.kind.code())));
            }
        };
        Ok(MethodHandleSym {
            kind: item.kind,
            target,
        })
    }
}
