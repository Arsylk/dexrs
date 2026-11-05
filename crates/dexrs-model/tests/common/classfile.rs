//! A minimal JVM class-file reader for the model's tests: just the
//! declarations a class set records, read from one class file into a
//! [`ClassRecord`]. It is a measurement aid, not an oracle: the
//! workspace's reader is `dexrs-classfile`, checked against `javap`.

use dexrs_format::mutf8;
use dexrs_model::classset::{
    ClassRecord, FieldRecord, InnerRecord, MethodRecord, ParamRecord, SetValue,
};

#[derive(Clone, Debug)]
enum Constant {
    None,
    Utf8(String),
    Int(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(u16),
    String(u16),
    Other,
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn u1(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }
    fn u2(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.bytes(2)?.try_into().ok()?))
    }
    fn u4(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.bytes(4)?.try_into().ok()?))
    }
    fn u8(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.bytes(8)?.try_into().ok()?))
    }
}

struct Pool(Vec<Constant>);

impl Pool {
    fn utf8(&self, i: u16) -> Option<String> {
        match self.0.get(usize::from(i))? {
            Constant::Utf8(s) => Some(s.clone()),
            _ => None,
        }
    }

    /// The descriptor of a `CONSTANT_Class` entry.
    fn class(&self, i: u16) -> Option<String> {
        match self.0.get(usize::from(i))? {
            Constant::Class(n) => {
                let name = self.utf8(*n)?;
                Some(if name.starts_with('[') {
                    name
                } else {
                    format!("L{name};")
                })
            }
            _ => None,
        }
    }
}

fn element_value(r: &mut Reader<'_>, pool: &Pool, depth: u32) -> Option<SetValue> {
    if depth > 30 {
        return None;
    }
    let tag = r.u1()?;
    let int = |i: u16| match pool.0.get(usize::from(i)) {
        Some(Constant::Int(v)) => Some(*v),
        _ => None,
    };
    Some(match tag {
        b'B' => SetValue::Byte(int(r.u2()?)? as i8),
        b'C' => SetValue::Char(int(r.u2()?)? as u16),
        b'I' => SetValue::Int(int(r.u2()?)?),
        b'S' => SetValue::Short(int(r.u2()?)? as i16),
        b'Z' => SetValue::Boolean(int(r.u2()?)? != 0),
        b'D' => match pool.0.get(usize::from(r.u2()?))? {
            Constant::Double(d) => SetValue::Double(*d),
            _ => return None,
        },
        b'F' => match pool.0.get(usize::from(r.u2()?))? {
            Constant::Float(f) => SetValue::Float(*f),
            _ => return None,
        },
        b'J' => match pool.0.get(usize::from(r.u2()?))? {
            Constant::Long(l) => SetValue::Long(*l),
            _ => return None,
        },
        b's' => SetValue::String(pool.utf8(r.u2()?)?),
        b'e' => SetValue::Enum {
            ty: pool.utf8(r.u2()?)?,
            name: pool.utf8(r.u2()?)?,
        },
        b'c' => SetValue::Class(pool.utf8(r.u2()?)?),
        b'@' => annotation(r, pool, depth)?,
        b'[' => {
            let n = r.u2()?;
            let mut items = Vec::new();
            for _ in 0..n {
                items.push(element_value(r, pool, depth + 1)?);
            }
            SetValue::Array(items)
        }
        _ => return None,
    })
}

fn annotation(r: &mut Reader<'_>, pool: &Pool, depth: u32) -> Option<SetValue> {
    let ty = pool.utf8(r.u2()?)?;
    let n = r.u2()?;
    let mut elements = Vec::new();
    for _ in 0..n {
        let name = pool.utf8(r.u2()?)?;
        elements.push((name, element_value(r, pool, depth + 1)?));
    }
    Some(SetValue::Annotation { ty, elements })
}

/// Reads the declarations of one class file.
pub fn read(bytes: &[u8]) -> Option<ClassRecord> {
    let mut r = Reader { b: bytes, at: 0 };
    if r.u4()? != 0xCAFE_BABE {
        return None;
    }
    r.u2()?;
    r.u2()?;
    let count = r.u2()?;
    let mut pool = vec![Constant::None];
    while pool.len() < usize::from(count) {
        let tag = r.u1()?;
        let c = match tag {
            1 => {
                let n = r.u2()?;
                Constant::Utf8(mutf8::decode_lossy(r.bytes(usize::from(n))?).into_owned())
            }
            3 => Constant::Int(r.u4()? as i32),
            4 => Constant::Float(f32::from_bits(r.u4()?)),
            5 => Constant::Long(r.u8()? as i64),
            6 => Constant::Double(f64::from_bits(r.u8()?)),
            7 => Constant::Class(r.u2()?),
            8 => Constant::String(r.u2()?),
            9..=12 | 17 | 18 => {
                r.u4()?;
                Constant::Other
            }
            15 => {
                r.bytes(3)?;
                Constant::Other
            }
            16 | 19 | 20 => {
                r.u2()?;
                Constant::Other
            }
            _ => return None,
        };
        let wide = matches!(c, Constant::Long(_) | Constant::Double(_));
        pool.push(c);
        if wide {
            pool.push(Constant::None);
        }
    }
    let pool = Pool(pool);
    let access = u32::from(r.u2()?);
    let this = pool.class(r.u2()?)?;
    let sup = r.u2()?;
    let superclass = if sup == 0 { None } else { pool.class(sup) };
    let mut record = ClassRecord {
        descriptor: this.clone(),
        access,
        superclass,
        ..ClassRecord::default()
    };
    for _ in 0..r.u2()? {
        record.interfaces.push(pool.class(r.u2()?)?);
    }
    for _ in 0..r.u2()? {
        let mut f = FieldRecord {
            access: u32::from(r.u2()?),
            name: pool.utf8(r.u2()?)?,
            descriptor: pool.utf8(r.u2()?)?,
            ..FieldRecord::default()
        };
        for _ in 0..r.u2()? {
            let name = pool.utf8(r.u2()?)?;
            let len = r.u4()? as usize;
            let mut a = Reader {
                b: r.bytes(len)?,
                at: 0,
            };
            match name.as_str() {
                "Signature" => f.signature = pool.utf8(a.u2()?),
                "ConstantValue" => {
                    f.constant = match pool.0.get(usize::from(a.u2()?))? {
                        Constant::Int(v) => Some(SetValue::Int(*v)),
                        Constant::Float(v) => Some(SetValue::Float(*v)),
                        Constant::Long(v) => Some(SetValue::Long(*v)),
                        Constant::Double(v) => Some(SetValue::Double(*v)),
                        Constant::String(s) => Some(SetValue::String(pool.utf8(*s)?)),
                        _ => None,
                    }
                }
                _ => {}
            }
        }
        record.fields.push(f);
    }
    for _ in 0..r.u2()? {
        let mut m = MethodRecord {
            access: u32::from(r.u2()?),
            name: pool.utf8(r.u2()?)?,
            descriptor: pool.utf8(r.u2()?)?,
            ..MethodRecord::default()
        };
        for _ in 0..r.u2()? {
            let name = pool.utf8(r.u2()?)?;
            let len = r.u4()? as usize;
            let mut a = Reader {
                b: r.bytes(len)?,
                at: 0,
            };
            match name.as_str() {
                "Signature" => m.signature = pool.utf8(a.u2()?),
                "Exceptions" => {
                    for _ in 0..a.u2()? {
                        m.exceptions.push(pool.class(a.u2()?)?);
                    }
                }
                "MethodParameters" => {
                    let mut params = Vec::new();
                    for _ in 0..a.u1()? {
                        let n = a.u2()?;
                        params.push(ParamRecord {
                            name: if n == 0 { None } else { pool.utf8(n) },
                            access: u32::from(a.u2()?),
                        });
                    }
                    m.parameters = Some(params);
                }
                "AnnotationDefault" => m.annotation_default = element_value(&mut a, &pool, 0),
                _ => {}
            }
        }
        record.methods.push(m);
    }
    for _ in 0..r.u2()? {
        let name = pool.utf8(r.u2()?)?;
        let len = r.u4()? as usize;
        let mut a = Reader {
            b: r.bytes(len)?,
            at: 0,
        };
        match name.as_str() {
            "Signature" => record.signature = pool.utf8(a.u2()?),
            "InnerClasses" => {
                for _ in 0..a.u2()? {
                    let (inner, outer, name, flags) = (a.u2()?, a.u2()?, a.u2()?, a.u2()?);
                    let inner = pool.class(inner)?;
                    let outer = if outer == 0 { None } else { pool.class(outer) };
                    let name = if name == 0 { None } else { pool.utf8(name) };
                    if inner == this {
                        record.inner = Some(InnerRecord {
                            outer: outer.clone(),
                            name: name.clone(),
                            access: u32::from(flags),
                        });
                    }
                    if outer.as_deref() == Some(this.as_str()) && name.is_some() {
                        record.member_classes.push(inner);
                    }
                }
            }
            _ => {}
        }
    }
    Some(record)
}
