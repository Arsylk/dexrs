//! The per-class sections: every class definition with its class data and
//! static values, its annotations directory, its hidden-API flags, and the
//! methods whose code and debug info [`code`](super::code) prints.
//!
//! A class is one block. Its line names the class; under it come, as
//! selected, the definition, the annotations directory and then the members
//! in class-data order (static fields, instance fields, direct methods,
//! virtual methods). The members are walked once, so a member's static
//! value, hidden-API flag, code and debug info are printed together and an
//! unreadable member is reported once.

use std::fmt;
use std::io;

use dexrs_format::{
    AccessFlags, AnnotationSet, ClassData, ClassDefIdx, ClassDefItem, DeclKind, EncodedArray,
    EncodedMethod, HiddenApiData, HiddenApiFlag, HiddenApiFlags, Offset,
};

use super::Dumper;
use crate::commands::render::{Count, Safe};

/// Access flags as hex followed by the smali keywords that the format crate
/// prints for the declaration kind, and the bits the format does not define
/// for that kind: `0x0009 public static`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Access(pub AccessFlags, pub DeclKind);

impl fmt::Display for Access {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(flags, kind) = *self;
        write!(f, "{:#06x}", flags.bits())?;
        let keywords = flags.fmt_for(kind);
        if keywords.keywords().next().is_some() {
            write!(f, " {keywords}")?;
        }
        let unknown = flags.unknown_bits(kind);
        if unknown != 0 {
            write!(f, " (undefined bits {unknown:#x})")?;
        }
        Ok(())
    }
}

/// An optional offset as `@0x1234`, or `none`.
#[derive(Clone, Copy, Debug)]
pub(super) struct At(pub Option<Offset>);

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(at) => write!(f, "@{at}"),
            None => f.write_str("none"),
        }
    }
}

/// A member's hidden-API flag as a suffix of its line.
#[derive(Clone, Copy, Debug)]
struct FlagSuffix(Option<HiddenApiFlag>);

impl fmt::Display for FlagSuffix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(flag) => write!(f, " [hiddenapi: {flag} ({:#x})]", flag.bits()),
            None => Ok(()),
        }
    }
}

impl Dumper<'_, '_, '_> {
    /// Every class definition, or only the class `--class` names, with the
    /// selected per-class sections.
    pub(super) fn classes(&mut self) -> io::Result<()> {
        let dex = self.dex;
        let table = dex.class_defs();
        // A hidden-API section header that cannot be read has been reported
        // by `hiddenapi_section`, which runs first; the classes then show no
        // flags.
        let hiddenapi = if self.sel.hiddenapi {
            dex.hiddenapi_data().ok().flatten()
        } else {
            None
        };
        match self.descriptor {
            Some(descriptor) => writeln!(
                self.out,
                "class_defs ({}), only {}:",
                table.len(),
                Safe(descriptor)
            )?,
            None => writeln!(self.out, "class_defs ({}):", table.len())?,
        }
        for (idx, def) in table.entries() {
            if let Some(filter) = self.filter {
                let matches = dex
                    .type_desc(def.class)
                    .is_ok_and(|desc| desc.as_bytes() == filter);
                if !matches {
                    continue;
                }
            }
            self.class_found = true;
            self.counts.classes += 1;
            self.class(idx, &def, hiddenapi.as_ref())?;
        }
        Ok(())
    }

    /// One class block.
    fn class(
        &mut self,
        idx: ClassDefIdx,
        def: &ClassDefItem,
        hiddenapi: Option<&HiddenApiData<'_>>,
    ) -> io::Result<()> {
        let dex = self.dex;
        writeln!(
            self.out,
            "  class_defs[{}]: {}",
            idx.raw(),
            self.names.type_(def.class)
        )?;
        let sel = self.sel;
        let wants_members = sel.classes || sel.code || sel.debug || hiddenapi.is_some();
        let mut data_unreadable = false;
        let data = if wants_members {
            match dex.class_data(def) {
                Ok(data) => data,
                Err(e) => {
                    data_unreadable = true;
                    self.report("    ", "class data", &e)?;
                    None
                }
            }
        } else {
            None
        };
        let static_values = if sel.classes {
            match dex.static_values(def) {
                Ok(values) => values,
                Err(e) => {
                    self.report("    ", "static values", &e)?;
                    None
                }
            }
        } else {
            None
        };
        if sel.classes {
            self.class_def(def, data.as_ref(), static_values.as_ref())?;
        }
        if sel.annotations {
            self.annotations(def)?;
        }
        if let Some(data) = &data {
            let flags = match hiddenapi.map(|h| h.class_flags(idx, data)).transpose() {
                Ok(flags) => flags.flatten(),
                Err(e) => {
                    self.report("    ", "hiddenapi flags", &e)?;
                    None
                }
            };
            self.members(data, static_values.as_ref(), flags)?;
        } else if let Some(hiddenapi) = hiddenapi.filter(|_| !data_unreadable) {
            // Flags for a class without class data cannot be paired with
            // members, and the format does not allow them.
            match hiddenapi.class_offset(idx) {
                Ok(None) => {}
                Ok(Some(rel)) => self.report(
                    "    ",
                    "hiddenapi flags",
                    &format_args!("a class without class data has flags at +{rel:#x}"),
                )?,
                Err(e) => self.report("    ", "hiddenapi flags", &e)?,
            }
        }
        Ok(())
    }

    /// The fields of the `class_def_item`.
    fn class_def(
        &mut self,
        def: &ClassDefItem,
        data: Option<&ClassData<'_>>,
        static_values: Option<&EncodedArray<'_>>,
    ) -> io::Result<()> {
        let dex = self.dex;
        let names = self.names;
        writeln!(
            self.out,
            "    access        : {}",
            Access(def.access, DeclKind::Class)
        )?;
        if def.superclass.is_none() {
            writeln!(self.out, "    superclass    : none")?;
        } else {
            writeln!(
                self.out,
                "    superclass    : {}",
                names.type_(def.superclass)
            )?;
        }
        match def.interfaces_off {
            None => writeln!(self.out, "    interfaces    : none")?,
            Some(at) => match dex.type_list(at) {
                Ok(list) => {
                    write!(
                        self.out,
                        "    interfaces    : {} @{at}:",
                        Count(u64::from(list.len()), "interface")
                    )?;
                    for ty in &list {
                        write!(self.out, " {}", names.type_(ty))?;
                    }
                    writeln!(self.out)?;
                }
                Err(e) => self.report("    ", "interfaces", &e)?,
            },
        }
        if def.source_file.is_none() {
            writeln!(self.out, "    source_file   : none")?;
        } else {
            writeln!(
                self.out,
                "    source_file   : {}",
                names.string(def.source_file)
            )?;
        }
        writeln!(self.out, "    annotations   : {}", At(def.annotations_off))?;
        write!(self.out, "    class_data    : {}", At(def.class_data_off))?;
        if let Some(data) = data {
            write!(
                self.out,
                ": {}, {}, {}, {}",
                Count(u64::from(data.static_fields_size()), "static field"),
                Count(u64::from(data.instance_fields_size()), "instance field"),
                Count(u64::from(data.direct_methods_size()), "direct method"),
                Count(u64::from(data.virtual_methods_size()), "virtual method"),
            )?;
        }
        writeln!(self.out)?;
        write!(
            self.out,
            "    static_values : {}",
            At(def.static_values_off)
        )?;
        if let Some(values) = static_values {
            write!(self.out, ": {}", Count(u64::from(values.len()), "value"))?;
        }
        writeln!(self.out)
    }

    /// The members of a class in class-data order, each on one line with
    /// its static value and hidden-API flag, and each method with code
    /// followed by its code and debug info when those are selected.
    ///
    /// A field is printed when the class data or a flag is shown; a method
    /// also when its code or debug info is.
    fn members(
        &mut self,
        data: &ClassData<'_>,
        static_values: Option<&EncodedArray<'_>>,
        mut flags: Option<HiddenApiFlags<'_>>,
    ) -> io::Result<()> {
        let names = self.names;
        let sel = self.sel;
        let mut values = static_values.map(EncodedArray::iter);
        let mut values_used = 0u64;
        for (kind, list) in [
            ("static", data.static_fields()),
            ("instance", data.instance_fields()),
        ] {
            for field in list {
                let field = match field {
                    Ok(field) => field,
                    Err(e) => {
                        self.report("    ", "encoded field", &e)?;
                        // The flags of the members after it cannot be paired.
                        flags = None;
                        break;
                    }
                };
                let flag = self.next_flag(&mut flags)?;
                let value = if kind == "static" {
                    values.as_mut().and_then(Iterator::next)
                } else {
                    None
                };
                if value.is_some() {
                    values_used += 1;
                }
                if !sel.classes && flag.is_none() {
                    continue;
                }
                write!(
                    self.out,
                    "    {kind} field_ids[{}] {}: {}",
                    field.field_idx.raw(),
                    names.field(field.field_idx),
                    Access(field.access, DeclKind::Field)
                )?;
                match value {
                    Some(Ok(value)) => {
                        writeln!(self.out, " = {}{}", names.value(value), FlagSuffix(flag))?;
                    }
                    Some(Err(e)) => {
                        writeln!(self.out, "{}", FlagSuffix(flag))?;
                        self.report("      ", "static value", &e)?;
                    }
                    None => writeln!(self.out, "{}", FlagSuffix(flag))?,
                }
            }
        }
        // The format pairs values with static fields; a value beyond the
        // last static field has no field to initialise.
        if let Some(rest) = values {
            for value in rest {
                match value {
                    Ok(value) => writeln!(
                        self.out,
                        "    static value [{values_used}] without a field: {}",
                        names.value(value)
                    )?,
                    Err(e) => {
                        self.report("    ", "static value", &e)?;
                        break;
                    }
                }
                values_used += 1;
            }
        }
        for (kind, list) in [
            ("direct", data.direct_methods()),
            ("virtual", data.virtual_methods()),
        ] {
            for method in list {
                let method = match method {
                    Ok(method) => method,
                    Err(e) => {
                        self.report("    ", "encoded method", &e)?;
                        flags = None;
                        break;
                    }
                };
                let flag = self.next_flag(&mut flags)?;
                let body = (sel.code || sel.debug) && method.code_off.is_some();
                if !sel.classes && flag.is_none() && !body {
                    continue;
                }
                self.method_line(kind, &method, flag)?;
                if body {
                    self.method_body(&method)?;
                }
            }
        }
        Ok(())
    }

    /// The next member's hidden-API flag, `None` when the class has none
    /// (or no more). A flag that cannot be read is reported, and the class
    /// shows no further flags.
    fn next_flag(
        &mut self,
        flags: &mut Option<HiddenApiFlags<'_>>,
    ) -> io::Result<Option<HiddenApiFlag>> {
        match flags.as_mut().and_then(Iterator::next) {
            Some(Ok(flag)) => Ok(Some(flag)),
            Some(Err(e)) => {
                *flags = None;
                self.report("    ", "hiddenapi flag", &e)?;
                Ok(None)
            }
            None => Ok(None),
        }
    }

    /// The line of one method: kind, index, reference and access flags,
    /// with its code offset when the class data is shown.
    fn method_line(
        &mut self,
        kind: &str,
        method: &EncodedMethod,
        flag: Option<HiddenApiFlag>,
    ) -> io::Result<()> {
        write!(
            self.out,
            "    {kind} method_ids[{}] {}: {}",
            method.method_idx.raw(),
            self.names.method(method.method_idx),
            Access(method.access, DeclKind::Method)
        )?;
        if self.sel.classes {
            match method.code_off {
                Some(at) => write!(self.out, ", code @{at}")?,
                None => write!(self.out, ", no code")?,
            }
        }
        writeln!(self.out, "{}", FlagSuffix(flag))
    }

    /// The annotations directory of a class: the class annotations, then
    /// the field, method and parameter annotations, every annotation with
    /// its visibility and every element value rendered recursively.
    fn annotations(&mut self, def: &ClassDefItem) -> io::Result<()> {
        let names = self.names;
        let dir = match self.dex.annotations_directory(def) {
            Ok(Some(dir)) => dir,
            Ok(None) => return writeln!(self.out, "    annotations: none"),
            Err(e) => return self.report("    ", "annotations directory", &e),
        };
        writeln!(
            self.out,
            "    annotations @{}: class {}, {}, {}, {}",
            dir.offset(),
            At(dir.class_annotations_off()),
            Count(u64::from(dir.fields_size()), "field"),
            Count(u64::from(dir.methods_size()), "method"),
            Count(u64::from(dir.parameters_size()), "parameter list"),
        )?;
        match dir.class_annotations() {
            Ok(Some(set)) => {
                write!(self.out, "      class")?;
                self.annotation_set(set, "        ")?;
            }
            Ok(None) => {}
            Err(e) => self.report("      ", "class annotations", &e)?,
        }
        for entry in dir.field_annotations() {
            match entry {
                Ok((field, set)) => {
                    write!(self.out, "      field {}", names.field(field))?;
                    self.annotation_set(set, "        ")?;
                }
                Err(e) => self.report("      ", "field annotations", &e)?,
            }
        }
        for entry in dir.method_annotations() {
            match entry {
                Ok((method, set)) => {
                    write!(self.out, "      method {}", names.method(method))?;
                    self.annotation_set(set, "        ")?;
                }
                Err(e) => self.report("      ", "method annotations", &e)?,
            }
        }
        for entry in dir.parameter_annotations() {
            let (method, list) = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    self.report("      ", "parameter annotations", &e)?;
                    continue;
                }
            };
            writeln!(
                self.out,
                "      parameters of {} @{}: {}",
                names.method(method),
                list.offset(),
                Count(u64::from(list.len()), "parameter")
            )?;
            for (i, set) in list.iter().enumerate() {
                match set {
                    Ok(Some(set)) => {
                        write!(self.out, "        [{i}]")?;
                        self.annotation_set(set, "          ")?;
                    }
                    Ok(None) => writeln!(self.out, "        [{i}]: none")?,
                    Err(e) => self.report("        ", "parameter annotation set", &e)?,
                }
            }
        }
        Ok(())
    }

    /// Ends the current line with ` @offset: N annotations` and prints
    /// every annotation of the set on its own line at `indent`.
    fn annotation_set(&mut self, set: AnnotationSet<'_>, indent: &str) -> io::Result<()> {
        let names = self.names;
        writeln!(
            self.out,
            " @{}: {}",
            set.offset(),
            Count(u64::from(set.len()), "annotation")
        )?;
        for annotation in &set {
            match annotation {
                Ok(a) => writeln!(
                    self.out,
                    "{indent}{} {}",
                    a.visibility,
                    names.annotation(a.annotation)
                )?,
                Err(e) => self.report(indent, "annotation", &e)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_flags_render_with_keywords_and_undefined_bits() {
        assert_eq!(
            Access(AccessFlags(0x0009), DeclKind::Method).to_string(),
            "0x0009 public static"
        );
        assert_eq!(
            Access(AccessFlags(0x1_0001), DeclKind::Method).to_string(),
            "0x10001 public constructor"
        );
        assert_eq!(
            Access(AccessFlags(0), DeclKind::Field).to_string(),
            "0x0000"
        );
        // Bit 0x0800 (native) is not a field flag.
        let text = Access(AccessFlags(0x0801), DeclKind::Field).to_string();
        assert_eq!(text, "0x0801 public (undefined bits 0x800)");
    }

    #[test]
    fn counts_and_offsets() {
        assert_eq!(Count(1, "field").to_string(), "1 field");
        assert_eq!(Count(0, "field").to_string(), "0 fields");
        assert_eq!(Count(2, "parameter list").to_string(), "2 parameter lists");
        assert_eq!(At(Some(Offset(0x1f0))).to_string(), "@0x1f0");
        assert_eq!(At(None).to_string(), "none");
        assert_eq!(FlagSuffix(None).to_string(), "");
        assert_eq!(
            FlagSuffix(Some(HiddenApiFlag(2))).to_string(),
            " [hiddenapi: blocked (0x2)]"
        );
    }
}
