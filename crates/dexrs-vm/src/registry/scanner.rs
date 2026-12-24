//! `java.util.Scanner`.

use super::builtins::make_native;
use super::support::{Handled, IAE, ISE, arg, decode_chunk, ret_bool, void, with};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{CharsetKind, EvalValue, ObjId};

/// What separates the tokens of a [`Scan`].
#[derive(Clone, Debug)]
enum Delimiter {
    /// `\p{javaWhitespace}+`.
    Space,
    /// A fixed string.
    Text(Vec<u16>),
    /// `\A` or `\z`: the rest of the input is one token.
    Never,
}

impl Delimiter {
    /// The length of the delimiter at `at`, `0` for none.
    fn at(&self, buf: &[u16], at: usize) -> usize {
        let rest = buf.get(at..).unwrap_or_default();
        match self {
            Self::Space => rest.iter().take_while(|&&c| is_space(c)).count(),
            Self::Text(t) if rest.starts_with(t) => t.len(),
            Self::Text(_) | Self::Never => 0,
        }
    }
}

/// `Character.isWhitespace`.
fn is_space(c: u16) -> bool {
    matches!(c, 9..=13 | 0x1c..=0x20 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200a)
        || matches!(c, 0x2028 | 0x2029 | 0x205f | 0x3000)
}

/// State of a `java.util.Scanner`. It reads its whole source the first time it needs any of it.
#[derive(Debug)]
struct Scan {
    source: EvalValue,
    charset: CharsetKind,
    buf: Vec<u16>,
    pos: usize,
    delimiter: Delimiter,
    closed: bool,
}

native_object!(Scan, _s => "Ljava/util/Scanner;");

impl Scan {
    /// The next token, as a range of `buf`.
    fn token(&self) -> Option<std::ops::Range<usize>> {
        let start = self.pos + self.delimiter.at(&self.buf, self.pos);
        if start >= self.buf.len() {
            return None;
        }
        let end = (start..self.buf.len())
            .find(|&i| self.delimiter.at(&self.buf, i) > 0)
            .unwrap_or(self.buf.len());
        Some(start..end)
    }

    /// The next line and where the one after it begins.
    fn line(&self) -> Option<(std::ops::Range<usize>, usize)> {
        if self.pos >= self.buf.len() {
            return None;
        }
        let ends = |c: &u16| matches!(c, 0x0a | 0x0d | 0x85 | 0x2028 | 0x2029);
        let rest = self.buf.get(self.pos..)?;
        let end = self.pos + rest.iter().position(ends).unwrap_or(rest.len());
        let next = match self.buf.get(end..) {
            Some([0x0d, 0x0a, ..]) => end + 2,
            Some([_, ..]) => end + 1,
            _ => end,
        };
        Some((self.pos..end, next))
    }

    fn text(&self, span: std::ops::Range<usize>) -> Vec<u16> {
        self.buf.get(span).unwrap_or_default().to_vec()
    }
}

fn scanner_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let first = arg(args, 1);
    let mut scan = Scan {
        source: EvalValue::Null,
        charset: CharsetKind::Utf8,
        buf: Vec::new(),
        pos: 0,
        delimiter: Delimiter::Space,
        closed: false,
    };
    if desc == "(Ljava/lang/String;)V" {
        scan.buf = ev.units_of(&first)?.to_vec();
    } else {
        ev.object_id(&first)?;
        if desc.ends_with("Ljava/lang/String;)V") {
            // `Scanner.toCharset`.
            scan.charset = ev.charset_arg(&arg(args, 2), IAE)?;
        }
        scan.source = match ev.path_of(&first) {
            Some(_) if desc.starts_with("(Ljava/io/File;") => {
                ev.java_new("Ljava/io/FileInputStream;", "(Ljava/io/File;)V", &[first])?
            }
            Some(path) => {
                let bytes = ev.nio_read(&path)?;
                ev.new_byte_stream(&bytes)?
            }
            None => first,
        };
    }
    ev.init_native_obj(recv, make_native(scan))
}

fn scanner_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if name == "close" {
        let source = with::<Scan, _>(h, |s| {
            (!std::mem::replace(&mut s.closed, true)).then(|| s.source.clone())
        })?;
        if let Some(source) = source.filter(|s| !s.is_null()) {
            ev.java_call(&source, "close", "()V", &[])?;
        }
        return void();
    }
    if name == "useDelimiter" {
        let pattern = ev.units_of(&arg(args, 1))?;
        let text = String::from_utf16_lossy(&pattern);
        let delimiter = match text.as_str() {
            "\\A" | "\\z" => Delimiter::Never,
            "\\s+" | "\\p{javaWhitespace}+" => Delimiter::Space,
            "\\n" => Delimiter::Text(vec![0x0a]),
            t if !t.is_empty() && !t.contains(|c| "\\[](){}.*+?^$|".contains(c)) => {
                Delimiter::Text(pattern.to_vec())
            }
            _ => return refuse(Reason::Unmodelled, "Scanner delimiter pattern"),
        };
        with::<Scan, _>(h, |s| s.delimiter = delimiter)?;
        return Ok(Some(EvalValue::Ref(id)));
    }
    let (closed, source, charset) =
        with::<Scan, _>(h, |s| (s.closed, s.source.clone(), s.charset))?;
    if closed {
        return ev.throw_java(ISE, Some("Scanner closed"));
    }
    let unread = with::<Scan, _>(h, |s| s.buf.is_empty())?;
    if unread && !source.is_null() {
        let bytes = ev.in_drain(&source)?;
        let (units, _) = decode_chunk(&bytes, charset, true);
        with::<Scan, _>(h, |s| s.buf = units)?;
    }
    let (token, line) = with::<Scan, _>(h, |s| (s.token(), s.line()))?;
    let end = token.as_ref().map(|t| t.end);
    let word = token
        .map(|t| with::<Scan, _>(h, |s| s.text(t)))
        .transpose()?;
    ev.charge(word.as_ref().map_or(0, Vec::len) as u64)?;
    let number = word
        .as_ref()
        .and_then(|w| String::from_utf16_lossy(w).parse::<i64>().ok());
    let int_number = number.and_then(|n| i32::try_from(n).ok());
    let (value, next) = match name {
        "hasNext" => return ret_bool(word.is_some()),
        "hasNextLine" => return ret_bool(line.is_some()),
        "hasNextInt" => return ret_bool(int_number.is_some()),
        "hasNextLong" => return ret_bool(number.is_some()),
        "nextLine" => {
            let Some((span, next)) = line else {
                return ev.throw_java(NO_SUCH_ELEMENT, Some("No line found"));
            };
            let text = with::<Scan, _>(h, |s| s.text(span))?;
            (ev.new_units(text)?, next)
        }
        _ => {
            let (Some(word), Some(end)) = (word, end) else {
                return ev.throw_java(NO_SUCH_ELEMENT, None);
            };
            let value = match (name, int_number, number) {
                ("next", ..) => ev.new_units(word)?,
                ("nextInt", Some(n), _) => EvalValue::I32(n),
                ("nextLong", _, Some(n)) => EvalValue::I64(n),
                _ => return ev.throw_java("Ljava/util/InputMismatchException;", None),
            };
            (value, end)
        }
    };
    with::<Scan, _>(h, |s| s.pos = next)?;
    Ok(Some(value))
}

const NO_SUCH_ELEMENT: &str = "Ljava/util/NoSuchElementException;";

class! {
    /// `java.util.Scanner` over lines, whitespace or fixed delimiters; a real pattern refuses.
    SCANNER = "Ljava/util/Scanner;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/Iterator;", "Ljava/io/Closeable;"];
    new "(Ljava/lang/String;)V" => scanner_init;
    new "(Ljava/io/File;)V" => scanner_init;
    new "(Ljava/io/File;Ljava/lang/String;)V" => scanner_init;
    new "(Ljava/nio/file/Path;)V" => scanner_init;
    new "(Ljava/nio/file/Path;Ljava/lang/String;)V" => scanner_init;
    new "(Ljava/io/InputStream;)V" => scanner_init;
    new "(Ljava/io/InputStream;Ljava/lang/String;)V" => scanner_init;
    fn "hasNext" | "hasNextLine" | "hasNextInt" | "hasNextLong" "()Z" => scanner_call;
    fn "next" | "nextLine" "()Ljava/lang/String;" => scanner_call;
    fn "next" "()Ljava/lang/Object;" => scanner_call;
    fn "nextInt" "()I" => scanner_call;
    fn "nextLong" "()J" => scanner_call;
    fn "useDelimiter" "(Ljava/lang/String;)Ljava/util/Scanner;" => scanner_call;
    fn "close" "()V" => scanner_call;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&SCANNER];
