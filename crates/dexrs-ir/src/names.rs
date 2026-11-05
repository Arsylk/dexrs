//! The symbol names the printer and [`verify_with`](crate::verify_with) look up.

use std::collections::HashMap;

use dexrs_model::{FieldId, FieldSym, MethodId, MethodSym, ProtoId, StringId, Symbols, TypeId};

/// The names of the program-wide ids an IR mentions.
///
/// [`print`](crate::print()) and [`verify_with`](crate::verify_with) take this rather than
/// [`Symbols`] itself, so a method can also be printed with a hand-made table such as
/// [`NameTable`]. Every lookup returns `None` for an id the table does not hold, and
/// neither caller panics on one. `Symbols` implements it through its `get_*` accessors.
pub trait SymbolNames {
    /// The text of string `id`.
    fn string(&self, id: StringId) -> Option<&str>;
    /// The descriptor of type `id`: `Lcom/x/Y;`, `[I`, `V`.
    fn type_desc(&self, id: TypeId) -> Option<&str>;
    /// The return type and the parameter types of prototype `id`.
    fn proto(&self, id: ProtoId) -> Option<(TypeId, &[TypeId])>;
    /// The class, type and name of field `id`.
    fn field(&self, id: FieldId) -> Option<FieldSym>;
    /// The class, prototype and name of method `id`.
    fn method(&self, id: MethodId) -> Option<MethodSym>;
}

impl SymbolNames for Symbols {
    fn string(&self, id: StringId) -> Option<&str> {
        self.get_string(id)
    }

    fn type_desc(&self, id: TypeId) -> Option<&str> {
        self.get_string(self.get_type_string(id)?)
    }

    fn proto(&self, id: ProtoId) -> Option<(TypeId, &[TypeId])> {
        self.get_proto(id).map(|p| (p.ret, &p.params[..]))
    }

    fn field(&self, id: FieldId) -> Option<FieldSym> {
        self.get_field(id).copied()
    }

    fn method(&self, id: MethodId) -> Option<MethodSym> {
        self.get_method(id).copied()
    }
}

/// A [`SymbolNames`] over plain vectors, for IR built by hand in tests and tools.
///
/// The `add_*` methods intern by value and return the same id for the same arguments.
#[derive(Clone, Debug, Default)]
pub struct NameTable {
    strings: Vec<String>,
    string_ids: HashMap<String, StringId>,
    types: Vec<StringId>,
    type_ids: HashMap<StringId, TypeId>,
    protos: Vec<(TypeId, Vec<TypeId>)>,
    proto_ids: HashMap<(TypeId, Vec<TypeId>), ProtoId>,
    fields: Vec<FieldSym>,
    field_ids: HashMap<FieldSym, FieldId>,
    methods: Vec<MethodSym>,
    method_ids: HashMap<MethodSym, MethodId>,
}

impl NameTable {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The id of string `s`.
    pub fn add_string(&mut self, s: &str) -> StringId {
        if let Some(&id) = self.string_ids.get(s) {
            return id;
        }
        let id = StringId(self.strings.len() as u32);
        self.strings.push(s.to_owned());
        self.string_ids.insert(s.to_owned(), id);
        id
    }

    /// The id of the type with descriptor `desc`.
    pub fn add_type(&mut self, desc: &str) -> TypeId {
        let s = self.add_string(desc);
        if let Some(&id) = self.type_ids.get(&s) {
            return id;
        }
        let id = TypeId(self.types.len() as u32);
        self.types.push(s);
        self.type_ids.insert(s, id);
        id
    }

    /// The id of the prototype with return type `ret` and parameter types `params`, all
    /// given as descriptors.
    pub fn add_proto(&mut self, ret: &str, params: &[&str]) -> ProtoId {
        let ret = self.add_type(ret);
        let params: Vec<TypeId> = params.iter().map(|p| self.add_type(p)).collect();
        let key = (ret, params);
        if let Some(&id) = self.proto_ids.get(&key) {
            return id;
        }
        let id = ProtoId(self.protos.len() as u32);
        self.protos.push(key.clone());
        self.proto_ids.insert(key, id);
        id
    }

    /// The id of field `name` of type `ty` declared by `class`.
    pub fn add_field(&mut self, class: &str, name: &str, ty: &str) -> FieldId {
        let sym = FieldSym {
            class: self.add_type(class),
            ty: self.add_type(ty),
            name: self.add_string(name),
        };
        if let Some(&id) = self.field_ids.get(&sym) {
            return id;
        }
        let id = FieldId(self.fields.len() as u32);
        self.fields.push(sym);
        self.field_ids.insert(sym, id);
        id
    }

    /// The id of method `name` of `class` returning `ret` and taking `params`.
    pub fn add_method(&mut self, class: &str, name: &str, ret: &str, params: &[&str]) -> MethodId {
        let sym = MethodSym {
            class: self.add_type(class),
            proto: self.add_proto(ret, params),
            name: self.add_string(name),
        };
        if let Some(&id) = self.method_ids.get(&sym) {
            return id;
        }
        let id = MethodId(self.methods.len() as u32);
        self.methods.push(sym);
        self.method_ids.insert(sym, id);
        id
    }
}

impl SymbolNames for NameTable {
    fn string(&self, id: StringId) -> Option<&str> {
        self.strings.get(id.index()).map(String::as_str)
    }

    fn type_desc(&self, id: TypeId) -> Option<&str> {
        self.string(*self.types.get(id.index())?)
    }

    fn proto(&self, id: ProtoId) -> Option<(TypeId, &[TypeId])> {
        self.protos
            .get(id.index())
            .map(|(ret, params)| (*ret, params.as_slice()))
    }

    fn field(&self, id: FieldId) -> Option<FieldSym> {
        self.fields.get(id.index()).copied()
    }

    fn method(&self, id: MethodId) -> Option<MethodSym> {
        self.methods.get(id.index()).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_tables_intern_by_value() {
        let mut t = NameTable::new();
        let m = t.add_method("Lcom/x/Y;", "foo", "I", &["I", "J"]);
        assert_eq!(t.add_method("Lcom/x/Y;", "foo", "I", &["I", "J"]), m);
        let sym = t.method(m).unwrap();
        assert_eq!(t.type_desc(sym.class), Some("Lcom/x/Y;"));
        assert_eq!(t.string(sym.name), Some("foo"));
        let (ret, params) = t.proto(sym.proto).unwrap();
        assert_eq!(t.type_desc(ret), Some("I"));
        assert_eq!(params.len(), 2);
        assert_eq!(t.type_desc(params[1]), Some("J"));
        let f = t.add_field("Lcom/x/Y;", "count", "I");
        assert_eq!(t.field(f).unwrap().ty, ret);
        assert_eq!(t.type_desc(TypeId(999)), None);
        assert_eq!(t.method(MethodId(999)), None);
    }

    #[test]
    fn symbols_answer_through_the_trait() {
        let mut s = Symbols::new();
        let class = s.intern_type("Lcom/x/Y;").unwrap();
        let int = s.intern_type("I").unwrap();
        let proto = s.intern_proto(int, &[int]).unwrap();
        let name = s.intern_string("foo").unwrap();
        let m = s.intern_method(class, name, proto).unwrap();
        let names: &dyn SymbolNames = &s;
        let sym = names.method(m).unwrap();
        assert_eq!(names.type_desc(sym.class), Some("Lcom/x/Y;"));
        assert_eq!(names.string(sym.name), Some("foo"));
        assert_eq!(
            names.proto(sym.proto).map(|(r, p)| (r, p.len())),
            Some((int, 1))
        );
        assert_eq!(names.type_desc(TypeId(77)), None);
        assert_eq!(names.field(FieldId(0)), None);
    }
}
