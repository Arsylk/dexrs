//! `android.util.JsonWriter`, which writes through any `Writer`.

use super::ClassDef;
use super::NativeHandle;
use super::builtins::make_native;
use super::support::{
    Handled, IAE, NPE, arg, downcast_mut, int, long, lost_state, ret_bool, void, with,
};
use crate::eval::Evaluator;
use crate::value::{BoxKind, EvalValue, Obj, ObjId};

const ISE: &str = "Ljava/lang/IllegalStateException;";

/// The names of `JsonScope`, which the messages of exceptions show.
const EMPTY_DOCUMENT: &str = "EMPTY_DOCUMENT";
const NONEMPTY_DOCUMENT: &str = "NONEMPTY_DOCUMENT";
const EMPTY_ARRAY: &str = "EMPTY_ARRAY";
const NONEMPTY_ARRAY: &str = "NONEMPTY_ARRAY";
const EMPTY_OBJECT: &str = "EMPTY_OBJECT";
const NONEMPTY_OBJECT: &str = "NONEMPTY_OBJECT";
const DANGLING_NAME: &str = "DANGLING_NAME";

#[derive(Debug)]
pub struct JsonWriter {
    out: EvalValue,
    /// The scopes open now, the document first.
    stack: Vec<&'static str>,
    /// Empty for the compact form.
    indent: Vec<u16>,
    lenient: bool,
}

native_object!(JsonWriter, _s => "Landroid/util/JsonWriter;");

impl JsonWriter {
    fn top(&self) -> &'static str {
        self.stack.last().copied().unwrap_or(NONEMPTY_DOCUMENT)
    }

    fn set_top(&mut self, scope: &'static str) {
        if let Some(top) = self.stack.last_mut() {
            *top = scope;
        }
    }

    fn newline(&self, text: &mut Vec<u16>) {
        if !self.indent.is_empty() {
            text.push(u16::from(b'\n'));
            for _ in 1..self.stack.len() {
                text.extend(&self.indent);
            }
        }
    }

    fn nesting_problem<T>(&self) -> Result<T, String> {
        Err(format!("Nesting problem: [{}]", self.stack.join(", ")))
    }

    /// What goes before a value, or before an object or array (`root`).
    fn before_value(&mut self, root: bool, text: &mut Vec<u16>) -> Result<(), String> {
        match self.top() {
            EMPTY_DOCUMENT if !self.lenient && !root => {
                return Err("JSON must start with an array or an object.".to_owned());
            }
            EMPTY_DOCUMENT => self.set_top(NONEMPTY_DOCUMENT),
            EMPTY_ARRAY => {
                self.set_top(NONEMPTY_ARRAY);
                self.newline(text);
            }
            NONEMPTY_ARRAY => {
                text.push(u16::from(b','));
                self.newline(text);
            }
            DANGLING_NAME => {
                let separator = if self.indent.is_empty() { ":" } else { ": " };
                text.extend(separator.encode_utf16());
                self.set_top(NONEMPTY_OBJECT);
            }
            NONEMPTY_DOCUMENT => {
                return Err("JSON must have only one top-level value.".to_owned());
            }
            _ => return self.nesting_problem(),
        }
        Ok(())
    }

    fn before_name(&mut self, text: &mut Vec<u16>) -> Result<(), String> {
        match self.top() {
            NONEMPTY_OBJECT => text.push(u16::from(b',')),
            EMPTY_OBJECT => {}
            _ => return self.nesting_problem(),
        }
        self.newline(text);
        self.set_top(DANGLING_NAME);
        Ok(())
    }

    fn close(&mut self, empty: &str, nonempty: &str, text: &mut Vec<u16>) -> Result<(), String> {
        let top = self.top();
        if top != empty && top != nonempty {
            return self.nesting_problem();
        }
        self.stack.pop();
        if top == nonempty {
            self.newline(text);
        }
        Ok(())
    }
}

/// Appends `s` as a JSON string.
fn quote(s: &[u16], out: &mut Vec<u16>) {
    out.push(u16::from(b'"'));
    for &c in s {
        let short = match c {
            0x22 | 0x5c => c as u8,
            0x09 => b't',
            0x08 => b'b',
            0x0a => b'n',
            0x0d => b'r',
            0x0c => b'f',
            0..=0x1f | 0x2028 | 0x2029 => {
                out.extend(format!("\\u{c:04x}").encode_utf16());
                continue;
            }
            _ => {
                out.push(c);
                continue;
            }
        };
        out.extend([u16::from(b'\\'), u16::from(short)]);
    }
    out.push(u16::from(b'"'));
}

/// Runs `f` on the writer, writes the text it gives, and returns the writer.
fn emit(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    f: impl FnOnce(&mut JsonWriter, &mut Vec<u16>) -> Result<(), String>,
) -> Handled {
    let mut text = Vec::new();
    let done = {
        let mut w = downcast_mut::<JsonWriter>(h).ok_or_else(lost_state)?;
        f(&mut w, &mut text).map(|()| w.out.clone())
    };
    ev.charge(1 + text.len() as u64)?;
    let out = match done {
        Ok(out) => out,
        Err(message) => return ev.throw_java(ISE, Some(&message)),
    };
    let text = ev.new_units(text)?;
    ev.java_call(&out, "write", "(Ljava/lang/String;)V", &[text])?;
    Ok(Some(EvalValue::Ref(id)))
}

fn value(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let v = arg(args, 1);
    let mut text = Vec::new();
    if name == "nullValue" || (desc.starts_with("(L") && v.is_null()) {
        text.extend("null".encode_utf16());
    } else if desc.starts_with("(Z)") {
        let word = if int(args, 1)? != 0 { "true" } else { "false" };
        text.extend(word.encode_utf16());
    } else if desc.starts_with("(J)") {
        text.extend(long(args, 1)?.to_string().encode_utf16());
    } else if desc.starts_with("(Ljava/lang/String;)") {
        quote(&ev.units_of(&v)?, &mut text);
    } else {
        let number = if desc.starts_with("(D)") {
            EvalValue::Ref(ev.heap.alloc(Obj::Boxed(BoxKind::Double, long(args, 1)?))?)
        } else {
            v
        };
        text = ev.string_value(&number)?.to_vec();
        let shown = String::from_utf16_lossy(&text);
        if matches!(&*shown, "NaN" | "Infinity" | "-Infinity")
            && !with::<JsonWriter, _>(h, |w| w.lenient)?
        {
            let message = format!("Numeric values must be finite, but was {shown}");
            return ev.throw_java(IAE, Some(&message));
        }
    }
    emit(ev, id, h, |w, out| {
        w.before_value(false, out)?;
        out.extend(text);
        Ok(())
    })
}

/// `beginArray`, `endArray`, `beginObject` and `endObject`.
fn bracket(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let (empty, nonempty, open, close) = if name.ends_with("Array") {
        (EMPTY_ARRAY, NONEMPTY_ARRAY, b'[', b']')
    } else {
        (EMPTY_OBJECT, NONEMPTY_OBJECT, b'{', b'}')
    };
    let begins = name.starts_with("begin");
    emit(ev, id, h, |w, out| {
        if begins {
            w.before_value(true, out)?;
            w.stack.push(empty);
        } else {
            w.close(empty, nonempty, out)?;
        }
        out.push(u16::from(if begins { open } else { close }));
        Ok(())
    })
}

class! {
    JSON_WRITER = "Landroid/util/JsonWriter;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Closeable;"];
    new "(Ljava/io/Writer;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let out = arg(args, 1);
        if out.is_null() {
            return ev.throw_java(NPE, Some("out == null"));
        }
        ev.object_id(&out)?;
        ev.init_native_obj(recv, make_native(JsonWriter {
            out,
            stack: vec![EMPTY_DOCUMENT],
            indent: Vec::new(),
            lenient: false,
        }))
    };
    fn "beginArray" | "endArray" | "beginObject" | "endObject" "()Landroid/util/JsonWriter;"
        => bracket;
    fn "name" "(Ljava/lang/String;)Landroid/util/JsonWriter;" => |ev, id, h, _, _, args| {
        if arg(args, 1).is_null() {
            return ev.throw_java(NPE, Some("name == null"));
        }
        let name = ev.units_of(&arg(args, 1))?;
        emit(ev, id, h, |w, out| {
            w.before_name(out)?;
            quote(&name, out);
            Ok(())
        })
    };
    fn "nullValue" "()Landroid/util/JsonWriter;" => value;
    fn "value" "(Ljava/lang/String;)Landroid/util/JsonWriter;" => value;
    fn "value" "(Ljava/lang/Number;)Landroid/util/JsonWriter;" => value;
    fn "value" "(Z)Landroid/util/JsonWriter;" => value;
    fn "value" "(D)Landroid/util/JsonWriter;" => value;
    fn "value" "(J)Landroid/util/JsonWriter;" => value;
    fn "setIndent" "(Ljava/lang/String;)V" => |ev, _, h, _, _, args| {
        let indent = ev.units_of(&arg(args, 1))?.to_vec();
        ev.charge(1 + indent.len() as u64)?;
        downcast_mut::<JsonWriter>(h).ok_or_else(lost_state)?.indent = indent;
        void()
    };
    fn "setLenient" "(Z)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        downcast_mut::<JsonWriter>(h).ok_or_else(lost_state)?.lenient = int(args, 1)? != 0;
        void()
    };
    fn "isLenient" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<JsonWriter, _>(h, |w| w.lenient)?)
    };
    fn "flush" "()V" => |ev, _, h, _, _, _| {
        let out = with::<JsonWriter, _>(h, |w| w.out.clone())?;
        ev.java_call(&out, "flush", "()V", &[])
    };
    fn "close" "()V" => |ev, _, h, _, _, _| {
        let (out, top) = with::<JsonWriter, _>(h, |w| (w.out.clone(), w.top()))?;
        ev.java_call(&out, "close", "()V", &[])?;
        if top != NONEMPTY_DOCUMENT {
            return ev.throw_java("Ljava/io/IOException;", Some("Incomplete document"));
        }
        void()
    };
}

/// Every class of this module.
pub static ALL_CLASSES: &[&ClassDef] = &[&JSON_WRITER];
