//! One class in smali syntax, as baksmali's `ClassDefinition` writes it:
//! `.class`, `.super`, `.source`, the interfaces, the class annotations,
//! then the static fields, instance fields, direct methods and virtual
//! methods in class-data order, each section under its `#` heading.
//!
//! Like baksmali, a member that the class data lists a second time (ART
//! accepts a repeat through a zero index delta) is printed commented out
//! after a `# duplicate ... ignored` line, a static and an instance field or
//! a direct and a virtual method with the same signature get a warning
//! comment, and the initial value of a static final field that `<clinit>`
//! assigns is left out when it is the default value (the placeholder
//! compilers emit) and announced by a comment otherwise.

use std::collections::HashSet;
use std::fmt::Write as _;

use dexrs_format::{
    AnnotationSet, ClassData, ClassDefIdx, ClassDefItem, EncodedField, EncodedMethod, EncodedValue,
    FieldIdx, HiddenApiFlags, MethodIdx, Result as FormatResult,
};
use dexrs_insn::RefKind;

use crate::Printer;
use crate::code::{Op, sweep};
use crate::error::{Error, Result};
use crate::method::{MethodContext, write_hidden};
use crate::out::Out;
use crate::text::{write_quoted, write_simple_name, write_type};
use crate::value::{is_default, write_annotation_set, write_value};

/// A forward cursor over the sorted `(index, item)` entries of an
/// annotations directory, as dexlib2's `AnnotationIterator.seekTo` walks
/// them: it never moves back, so lookups in member order cost one pass.
struct Seeker<I, K, V> {
    iter: I,
    current: Option<(K, V)>,
    started: bool,
}

impl<I, K, V> Seeker<I, K, V>
where
    I: Iterator<Item = FormatResult<(K, V)>>,
    K: Ord + Copy,
    V: Copy,
{
    fn new(iter: I) -> Self {
        Self {
            iter,
            current: None,
            started: false,
        }
    }

    fn seek(&mut self, key: K) -> Result<Option<V>> {
        if !self.started {
            self.started = true;
            self.current = self.iter.next().transpose()?;
        }
        while let Some((k, _)) = self.current {
            if k >= key {
                break;
            }
            match self.iter.next() {
                Some(next) => self.current = Some(next?),
                None => break,
            }
        }
        Ok(match self.current {
            Some((k, v)) if k == key => Some(v),
            _ => None,
        })
    }
}

/// The hidden-API flags of the class's members, one per member in
/// class-data order.
struct Hidden<'a>(Option<HiddenApiFlags<'a>>);

impl Hidden<'_> {
    fn next(&mut self) -> Result<Option<u32>> {
        match self.0.as_mut().and_then(Iterator::next) {
            Some(flag) => Ok(Some(flag?.bits())),
            None => Ok(None),
        }
    }
}

/// Buffers reused from class to class.
#[derive(Debug, Default)]
pub(crate) struct ClassScratch {
    /// `(name, type)` of the own static fields `<clinit>` writes.
    clinit: HashSet<(u32, u32)>,
    statics: HashSet<(u32, u32)>,
    instances: HashSet<(u32, u32)>,
    directs: HashSet<(u32, u32)>,
    virtuals: HashSet<(u32, u32)>,
}

impl<'a> Printer<'_, 'a> {
    /// Writes class `idx`.
    pub(crate) fn write_class_to(&mut self, idx: ClassDefIdx, out: &mut Out<'_>) -> Result<()> {
        let dex = self.dex;
        let def = dex.class_def(idx)?;
        let data = dex.class_data(&def)?;
        self.find_clinit_fields(&def, data.as_ref())?;
        out.write_str(".class ")?;
        for keyword in def.access.fmt_class().keywords() {
            out.write_str(keyword)?;
            out.write_char(' ')?;
        }
        write_type(out, dex, def.class)?;
        out.write_char('\n')?;
        if def.superclass.is_some() {
            out.write_str(".super ")?;
            write_type(out, dex, def.superclass)?;
            out.write_char('\n')?;
        }
        if def.source_file.is_some() {
            out.write_str(".source ")?;
            write_quoted(out, &dex.string(def.source_file)?)?;
            out.write_char('\n')?;
        }
        let interfaces = dex.interfaces(&def)?;
        if !interfaces.is_empty() {
            out.write_str("\n# interfaces\n")?;
            for t in &interfaces {
                out.write_str(".implements ")?;
                write_type(out, dex, t)?;
                out.write_char('\n')?;
            }
        }
        let dir = dex.annotations_directory(&def)?;
        if let Some(set) = dir
            .as_ref()
            .map(dexrs_format::AnnotationsDirectory::class_annotations)
            .transpose()?
            .flatten()
        {
            if !set.is_empty() {
                out.write_str("\n\n# annotations\n")?;
                write_annotation_set(out, dex, &set)?;
            }
        }
        let Some(data) = data else {
            return Ok(());
        };
        let mut hidden = Hidden(dex.hiddenapi_flags(idx)?);
        self.write_fields(out, &def, &data, dir.as_ref(), &mut hidden)?;
        self.write_methods(out, &def, &data, dir.as_ref(), &mut hidden, None)?;
        Ok(())
    }

    /// Writes the block of method `method` of class `idx`: what
    /// [`write_class_to`](Self::write_class_to) writes for the first definition of the
    /// method in the class data, from `.method` to `.end method`, commented out as there
    /// when baksmali comments it out as a duplicate.
    pub(crate) fn write_method_of(
        &mut self,
        idx: ClassDefIdx,
        method: MethodIdx,
        out: &mut Out<'_>,
    ) -> Result<()> {
        let dex = self.dex;
        let def = dex.class_def(idx)?;
        let not_listed = || Error::Malformed {
            at: def.class_data_off.unwrap_or_else(|| {
                // The class_def_item itself: 32 bytes per entry.
                idx.0
                    .checked_mul(32)
                    .and_then(|rel| dex.header().class_defs_off.checked_add(rel))
                    .unwrap_or(dex.header().class_defs_off)
            }),
            what: "the class data does not list the method",
        };
        let Some(data) = dex.class_data(&def)? else {
            return Err(not_listed());
        };
        let dir = dex.annotations_directory(&def)?;
        // The fields come first in the order of the hidden-API flags.
        let mut hidden = Hidden(dex.hiddenapi_flags(idx)?);
        if hidden.0.is_some() {
            let fields = u64::from(data.static_fields_size())
                .saturating_add(u64::from(data.instance_fields_size()));
            for _ in 0..fields {
                if hidden.next()?.is_none() {
                    break;
                }
            }
        }
        if self.write_methods(out, &def, &data, dir.as_ref(), &mut hidden, Some(method))? {
            Ok(())
        } else {
            Err(not_listed())
        }
    }

    /// Collects the fields of this class that a `<clinit>` writes with an
    /// `sput`, as baksmali's `findFieldsSetInStaticConstructor`.
    fn find_clinit_fields(
        &mut self,
        def: &ClassDefItem,
        data: Option<&ClassData<'a>>,
    ) -> Result<()> {
        let dex = self.dex;
        self.class_scratch.clinit.clear();
        let Some(data) = data else {
            return Ok(());
        };
        let mut previous: Option<MethodIdx> = None;
        for method in data.direct_methods() {
            let method = method?;
            // dexlib2 lists direct methods without the repeats here.
            if previous == Some(method.method_idx) {
                continue;
            }
            previous = Some(method.method_idx);
            let Some(code_off) = method.code_off else {
                continue;
            };
            if dex.string(dex.method(method.method_idx)?.name)? != "<clinit>" {
                continue;
            }
            let code = dex.code(code_off)?;
            let mut insns = std::mem::take(&mut self.scratch_insns);
            let swept = sweep(code.insns, dex.version().number(), code_off, &mut insns);
            if swept.is_ok() {
                for ins in &insns {
                    let Op::Insn(insn) = ins.op else { continue };
                    if !insn.name().starts_with("sput") {
                        continue;
                    }
                    let Some((RefKind::Field, f)) = insn.index() else {
                        continue;
                    };
                    let Ok(field) = dex.field(FieldIdx(f)) else {
                        continue;
                    };
                    if field.class == def.class {
                        self.class_scratch
                            .clinit
                            .insert((field.name.0, field.type_.0));
                    }
                }
            }
            self.scratch_insns = insns;
            swept?;
        }
        Ok(())
    }

    fn write_fields(
        &mut self,
        out: &mut Out<'_>,
        def: &ClassDefItem,
        data: &ClassData<'a>,
        dir: Option<&dexrs_format::AnnotationsDirectory<'a>>,
        hidden: &mut Hidden<'a>,
    ) -> Result<()> {
        let dex = self.dex;
        self.class_scratch.statics.clear();
        self.class_scratch.instances.clear();
        let mut values = dex.static_values(def)?.map(|a| a.iter());
        let mut seeker = Seeker::new(
            dir.map(dexrs_format::AnnotationsDirectory::field_annotations)
                .into_iter()
                .flatten(),
        );
        for (i, field) in data.static_fields().enumerate() {
            let field = field?;
            if i == 0 {
                out.write_str("\n\n# static fields")?;
            }
            out.write_char('\n')?;
            let id = dex.field(field.field_idx)?;
            let key = (id.name.0, id.type_.0);
            let duplicate = !self.class_scratch.statics.insert(key);
            let set_in_clinit = !duplicate && self.class_scratch.clinit.contains(&key);
            let value = values.as_mut().and_then(Iterator::next).transpose()?;
            let annotations = seeker.seek(field.field_idx)?;
            let flags = hidden.next()?;
            if duplicate {
                out.write_str("# duplicate field ignored\n")?;
                out.begin_comment();
            }
            let written = self.write_field(out, field, value, set_in_clinit, annotations, flags);
            if duplicate {
                out.end_comment();
            }
            written?;
        }
        let mut seeker = Seeker::new(
            dir.map(dexrs_format::AnnotationsDirectory::field_annotations)
                .into_iter()
                .flatten(),
        );
        for (i, field) in data.instance_fields().enumerate() {
            let field = field?;
            if i == 0 {
                out.write_str("\n\n# instance fields")?;
            }
            out.write_char('\n')?;
            let id = dex.field(field.field_idx)?;
            let key = (id.name.0, id.type_.0);
            let duplicate = !self.class_scratch.instances.insert(key);
            let annotations = seeker.seek(field.field_idx)?;
            let flags = hidden.next()?;
            if duplicate {
                out.write_str("# duplicate field ignored\n")?;
                out.begin_comment();
            } else if self.class_scratch.statics.contains(&key) {
                out.write_str(
                    "# There is both a static and instance field with this signature.\n\
                     # You will need to rename one of these fields, including all references.\n",
                )?;
            }
            let written = self.write_field(out, field, None, false, annotations, flags);
            if duplicate {
                out.end_comment();
            }
            written?;
        }
        Ok(())
    }

    /// Writes one field, as baksmali's `FieldDefinition`.
    fn write_field(
        &self,
        out: &mut Out<'_>,
        field: EncodedField,
        value: Option<EncodedValue<'a>>,
        set_in_clinit: bool,
        annotations: Option<AnnotationSet<'a>>,
        hidden: Option<u32>,
    ) -> Result<()> {
        let dex = self.dex;
        let mut value = value;
        if set_in_clinit && field.access.is_static() && field.access.is_final() {
            if let Some(v) = &value {
                if is_default(v) {
                    value = None;
                } else {
                    out.write_str(
                        "# The value of this static final field might be set in the static \
                         constructor\n",
                    )?;
                }
            }
        }
        let id = dex.field(field.field_idx)?;
        out.write_str(".field ")?;
        for keyword in field.access.fmt_field().keywords() {
            out.write_str(keyword)?;
            out.write_char(' ')?;
        }
        write_hidden(out, hidden)?;
        write_simple_name(out, &dex.string(id.name)?)?;
        out.write_char(':')?;
        write_type(out, dex, id.type_)?;
        if let Some(v) = &value {
            out.write_str(" = ")?;
            write_value(out, dex, v)?;
        }
        out.write_char('\n')?;
        if let Some(set) = annotations.filter(|s| !s.is_empty()) {
            out.indent(4);
            write_annotation_set(out, dex, &set)?;
            out.deindent(4);
            out.write_str(".end field\n")?;
        }
        Ok(())
    }

    /// Writes the direct and then the virtual methods under their headings; with `only`,
    /// walks them the same way but writes nothing but the block of the first definition
    /// of that method, and stops there. Returns whether it wrote a method block of
    /// `only`.
    fn write_methods(
        &mut self,
        out: &mut Out<'_>,
        def: &ClassDefItem,
        data: &ClassData<'a>,
        dir: Option<&dexrs_format::AnnotationsDirectory<'a>>,
        hidden: &mut Hidden<'a>,
        only: Option<MethodIdx>,
    ) -> Result<bool> {
        self.class_scratch.directs.clear();
        self.class_scratch.virtuals.clear();
        for virtual_ in [false, true] {
            let methods = if virtual_ {
                data.virtual_methods()
            } else {
                data.direct_methods()
            };
            let mut annotations = Seeker::new(
                dir.map(dexrs_format::AnnotationsDirectory::method_annotations)
                    .into_iter()
                    .flatten(),
            );
            let mut parameters = Seeker::new(
                dir.map(dexrs_format::AnnotationsDirectory::parameter_annotations)
                    .into_iter()
                    .flatten(),
            );
            for (i, method) in methods.enumerate() {
                let method: EncodedMethod = method?;
                let wanted = only.is_none_or(|m| m == method.method_idx);
                if only.is_none() {
                    if i == 0 {
                        out.write_str(if virtual_ {
                            "\n\n# virtual methods"
                        } else {
                            "\n\n# direct methods"
                        })?;
                    }
                    out.write_char('\n')?;
                }
                let id = self.dex.method(method.method_idx)?;
                let key = (id.name.0, id.proto.0);
                let set = if virtual_ {
                    &mut self.class_scratch.virtuals
                } else {
                    &mut self.class_scratch.directs
                };
                let duplicate = !set.insert(key);
                let ctx = MethodContext {
                    def: *def,
                    method,
                    hidden: hidden.next()?,
                    annotations: annotations.seek(method.method_idx)?,
                    parameters: parameters.seek(method.method_idx)?,
                };
                if !wanted {
                    continue;
                }
                if only.is_none() {
                    if duplicate {
                        out.write_str("# duplicate method ignored\n")?;
                    } else if virtual_ && self.class_scratch.directs.contains(&key) {
                        out.write_str(
                            "# There is both a direct and virtual method with this signature.\n\
                             # You will need to rename one of these methods, including all \
                             references.\n",
                        )?;
                    }
                }
                if duplicate {
                    out.begin_comment();
                }
                let written = self.write_method_block(out, &ctx);
                if duplicate {
                    out.end_comment();
                }
                written?;
                if only.is_some() {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
