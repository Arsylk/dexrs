//! The header, the map list, the id tables, the call sites, the method
//! handles and the hidden-API section header.

use std::io;

use dexrs_format::{ClassDefIdx, TypeDescriptor};

use super::Dumper;
use crate::commands::render::{JavaSpelling, Plain, Quoted};

impl Dumper<'_, '_, '_> {
    /// Every field of the `header_item`.
    pub(super) fn header(&mut self) -> io::Result<()> {
        let h = *self.dex.header();
        let computed = self.checksum;
        let out = &mut *self.out;
        writeln!(out, "header @{}: version {}", h.header_offset, h.version)?;
        writeln!(out, "  magic           : \"{}\"", h.magic.escape_ascii())?;
        write!(out, "  checksum        : {:#010x}", h.checksum)?;
        if computed == h.checksum {
            writeln!(out, " (ok)")?;
        } else {
            writeln!(out, " (MISMATCH: computed {computed:#010x})")?;
        }
        write!(out, "  signature       : ")?;
        for byte in h.signature {
            write!(out, "{byte:02x}")?;
        }
        writeln!(out)?;
        writeln!(out, "  file_size       : {}", h.file_size)?;
        writeln!(out, "  header_size     : {}", h.header_size)?;
        writeln!(out, "  endian_tag      : {:#010x}", h.endian_tag)?;
        writeln!(out, "  link_size       : {}", h.link_size)?;
        writeln!(out, "  link_off        : {}", h.link_off)?;
        writeln!(out, "  map_off         : {}", h.map_off)?;
        writeln!(out, "  string_ids_size : {}", h.string_ids_size)?;
        writeln!(out, "  string_ids_off  : {}", h.string_ids_off)?;
        writeln!(out, "  type_ids_size   : {}", h.type_ids_size)?;
        writeln!(out, "  type_ids_off    : {}", h.type_ids_off)?;
        writeln!(out, "  proto_ids_size  : {}", h.proto_ids_size)?;
        writeln!(out, "  proto_ids_off   : {}", h.proto_ids_off)?;
        writeln!(out, "  field_ids_size  : {}", h.field_ids_size)?;
        writeln!(out, "  field_ids_off   : {}", h.field_ids_off)?;
        writeln!(out, "  method_ids_size : {}", h.method_ids_size)?;
        writeln!(out, "  method_ids_off  : {}", h.method_ids_off)?;
        writeln!(out, "  class_defs_size : {}", h.class_defs_size)?;
        writeln!(out, "  class_defs_off  : {}", h.class_defs_off)?;
        writeln!(out, "  data_size       : {}", h.data_size)?;
        writeln!(out, "  data_off        : {}", h.data_off)?;
        if h.version.is_container() {
            writeln!(out, "  container_size  : {}", h.container_size)?;
            writeln!(out, "  header_offset   : {}", h.header_offset)?;
        }
        Ok(())
    }

    /// The `map_list`.
    pub(super) fn map(&mut self) -> io::Result<()> {
        let map = match self.dex.map_list() {
            Ok(map) => map,
            Err(e) => return self.report("", "map list", &e),
        };
        writeln!(self.out, "map_list @{}: {} items", map.offset(), map.len())?;
        for (i, item) in map.iter().enumerate() {
            writeln!(
                self.out,
                "  [{i}] {} ({:#06x}): {} item{} @{}",
                item.kind,
                item.kind.code(),
                item.size,
                if item.size == 1 { "" } else { "s" },
                item.offset
            )?;
        }
        Ok(())
    }

    /// `string_ids`, each string quoted.
    pub(super) fn strings(&mut self) -> io::Result<()> {
        let table = self.dex.string_ids();
        writeln!(self.out, "string_ids ({}):", table.len())?;
        for (idx, item) in table.entries() {
            match self.dex.string_data(item.data_off) {
                Ok(s) => writeln!(
                    self.out,
                    "  string_ids[{}] @{}: utf16 {} {}",
                    idx.raw(),
                    item.data_off,
                    s.utf16_len(),
                    Quoted(s)
                )?,
                Err(e) => {
                    write!(self.out, "  string_ids[{}] @{}: ", idx.raw(), item.data_off)?;
                    self.report("", "string", &e)?;
                }
            }
        }
        Ok(())
    }

    /// `type_ids`, each with its descriptor and Java spelling, both escaped
    /// as names are.
    pub(super) fn types(&mut self) -> io::Result<()> {
        let table = self.dex.type_ids();
        writeln!(self.out, "type_ids ({}):", table.len())?;
        for (idx, item) in table.entries() {
            write!(self.out, "  type_ids[{}]: ", idx.raw())?;
            match self.dex.string(item.descriptor) {
                Ok(s) => {
                    write!(self.out, "{}", Plain(s))?;
                    match TypeDescriptor::from_dex_str(s) {
                        Ok(desc) => writeln!(
                            self.out,
                            " // {} (string_ids[{}])",
                            JavaSpelling(desc),
                            item.descriptor.raw()
                        )?,
                        Err(_) => writeln!(
                            self.out,
                            " // not a valid descriptor (string_ids[{}])",
                            item.descriptor.raw()
                        )?,
                    }
                }
                Err(e) => self.report("", "descriptor", &e)?,
            }
        }
        Ok(())
    }

    /// `proto_ids`, each as `(params)ret` with its shorty.
    pub(super) fn protos(&mut self) -> io::Result<()> {
        let table = self.dex.proto_ids();
        let names = self.names;
        writeln!(self.out, "proto_ids ({}):", table.len())?;
        for (idx, item) in table.entries() {
            write!(self.out, "  proto_ids[{}]: ", idx.raw())?;
            match self.dex.proto(idx) {
                Ok(proto) => {
                    write!(
                        self.out,
                        "({}){} // shorty {}",
                        names.types(proto.params),
                        names.type_(proto.return_type),
                        Quoted(proto.shorty)
                    )?;
                    match item.parameters_off {
                        Some(off) => writeln!(self.out, ", parameters @{off}")?,
                        None => writeln!(self.out)?,
                    }
                }
                Err(e) => self.report("", "proto", &e)?,
            }
        }
        Ok(())
    }

    /// `field_ids`, each as `Lcls;->name:type`.
    pub(super) fn fields(&mut self) -> io::Result<()> {
        let table = self.dex.field_ids();
        let names = self.names;
        writeln!(self.out, "field_ids ({}):", table.len())?;
        for (idx, _) in table.entries() {
            writeln!(self.out, "  field_ids[{}]: {}", idx.raw(), names.field(idx))?;
        }
        Ok(())
    }

    /// `method_ids`, each as `Lcls;->name(params)ret`.
    pub(super) fn methods(&mut self) -> io::Result<()> {
        let table = self.dex.method_ids();
        let names = self.names;
        writeln!(self.out, "method_ids ({}):", table.len())?;
        for (idx, _) in table.entries() {
            writeln!(
                self.out,
                "  method_ids[{}]: {}",
                idx.raw(),
                names.method(idx)
            )?;
        }
        Ok(())
    }

    /// `call_site_ids`, each call site with its bootstrap handle, name,
    /// type and extra arguments.
    pub(super) fn call_sites(&mut self) -> io::Result<()> {
        let table = self.dex.call_site_ids();
        let names = self.names;
        writeln!(self.out, "call_site_ids ({}):", table.len())?;
        for (idx, item) in table.entries() {
            write!(
                self.out,
                "  call_site_ids[{}] @{}: ",
                idx.raw(),
                item.call_site_off
            )?;
            match self.dex.call_site(idx) {
                Ok(_) => writeln!(self.out, "{}", names.call_site(idx))?,
                Err(e) => self.report("", "call site", &e)?,
            }
        }
        Ok(())
    }

    /// `method_handles`, each with its kind and target.
    pub(super) fn method_handles(&mut self) -> io::Result<()> {
        let table = self.dex.method_handles();
        let names = self.names;
        writeln!(self.out, "method_handles ({}):", table.len())?;
        for (idx, _) in table.entries() {
            writeln!(
                self.out,
                "  method_handles[{}]: {}",
                idx.raw(),
                names.method_handle(idx)
            )?;
        }
        Ok(())
    }

    /// The header of the `hiddenapi_class_data_item`, if the file has one.
    pub(super) fn hiddenapi_section(&mut self) -> io::Result<()> {
        match self.dex.hiddenapi_data() {
            Ok(Some(data)) => {
                let mut with_flags = 0u32;
                for i in 0..data.class_count() {
                    if let Ok(Some(_)) = data.class_offset(ClassDefIdx(i)) {
                        with_flags += 1;
                    }
                }
                writeln!(
                    self.out,
                    "hiddenapi_class_data @{}: {} bytes, {} classes, {with_flags} with flags",
                    data.offset(),
                    data.size(),
                    data.class_count()
                )
            }
            Ok(None) => writeln!(self.out, "hiddenapi_class_data: none"),
            Err(e) => self.report("", "hiddenapi_class_data", &e),
        }
    }
}
