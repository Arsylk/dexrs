//! The members every `Throwable` has: any exception class of [`crate::jdk::exception_superclass`]
//! can be constructed in the sandbox, by itself or as the superclass of a program class.

use super::support::{Handled, arg, int, long};
use crate::eval::Evaluator;
use crate::jdk;
use crate::refusal::{Reason, refuse};
use crate::stack::StackFrame;
use crate::value::{ArrData, EvalValue, Obj, ObjId};

/// The most causes a printed trace follows.
const MAX_CAUSES: usize = 16;

impl Evaluator<'_, '_> {
    /// Handles `class.name(..)` on a throwable, `None` for a member it does not have here.
    pub(crate) fn try_throwable_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<Handled> {
        if name == "<init>" {
            return jdk::is_exception_class(class)
                .then(|| self.throwable_init(class, desc, args))
                .flatten();
        }
        if !matches!(
            name,
            "setStackTrace"
                | "initCause"
                | "fillInStackTrace"
                | "addSuppressed"
                | "getSuppressed"
                | "printStackTrace"
                | "getUndeclaredThrowable"
        ) {
            return None;
        }
        let EvalValue::Ref(id) = *args.first()? else {
            return None;
        };
        let is_throwable = match self.heap.get(id)? {
            Obj::Exception { .. } => true,
            // A program class: whatever class it names, only a throwable has these members.
            Obj::Scratch(_) => {
                matches!(class, "Ljava/lang/Throwable;") || {
                    let class = std::rc::Rc::clone(&self.heap.get(id)?.class());
                    self.framework_superclass_of(&class)
                        .is_some_and(|c| jdk::is_exception_class(&c))
                }
            }
            _ => false,
        };
        if !is_throwable {
            return None;
        }
        let this = EvalValue::Ref(id);
        match (name, desc) {
            ("setStackTrace", "([Ljava/lang/StackTraceElement;)V") => {
                Some(self.set_stack_trace(id, &arg(args, 1)))
            }
            ("fillInStackTrace", "()Ljava/lang/Throwable;") => Some((|| {
                self.charge(1)?;
                let stack = self.capture_stack();
                self.replace_throwable(id, |i| i.stack = stack);
                Ok(Some(this))
            })()),
            ("initCause", "(Ljava/lang/Throwable;)Ljava/lang/Throwable;") => {
                let cause = arg(args, 1);
                Some((|| {
                    self.charge(1)?;
                    let now = self.heap.exception_info(id).and_then(|i| i.cause);
                    if now.is_some() {
                        return self.throw_java(super::support::ISE, Some("Can't overwrite cause"));
                    }
                    let EvalValue::Ref(cid) = cause else {
                        return Ok(Some(this));
                    };
                    if cid == id {
                        return self
                            .throw_java(super::support::IAE, Some("Self-causation not permitted"));
                    }
                    self.replace_throwable(id, |i| i.cause = Some(cid));
                    Ok(Some(this))
                })())
            }
            ("getUndeclaredThrowable", "()Ljava/lang/Throwable;") => {
                Some(self.charge(1).map(|()| {
                    let cause = self.heap.exception_info(id).and_then(|i| i.cause);
                    Some(cause.map_or(EvalValue::Null, EvalValue::Ref))
                }))
            }
            // Suppressed exceptions only show in traces and `getSuppressed`.
            ("addSuppressed", "(Ljava/lang/Throwable;)V") => Some(self.charge(1).map(|()| None)),
            ("getSuppressed", "()[Ljava/lang/Throwable;") => Some(self.charge(1).and_then(|()| {
                self.heap
                    .array("[Ljava/lang/Throwable;", ArrData::L(Vec::new()))
                    .map(Some)
            })),
            ("printStackTrace", "(Ljava/io/PrintWriter;)V") => {
                let out = arg(args, 1);
                Some((|| {
                    let text = self.stack_trace_text(id);
                    let units: Vec<u16> = text.encode_utf16().collect();
                    self.wr_write(&out, &units)?;
                    Ok(None)
                })())
            }
            _ => None,
        }
    }

    fn throwable_init(&mut self, class: &str, desc: &str, args: &[EvalValue]) -> Option<Handled> {
        // `AssertionError(Object)` and the reflective wrappers do not follow the common shapes.
        let (row_desc, wrapper) = match (class, desc) {
            (
                "Ljava/lang/AssertionError;",
                "(Ljava/lang/Object;)V" | "(I)V" | "(J)V" | "(C)V" | "(Z)V",
            ) => {
                return Some((|| {
                    let text: Vec<u16> = match desc {
                        "(I)V" => int(args, 1)?.to_string().encode_utf16().collect(),
                        "(J)V" => long(args, 1)?.to_string().encode_utf16().collect(),
                        "(C)V" => vec![int(args, 1)? as u16],
                        "(Z)V" => (int(args, 1)? != 0).to_string().encode_utf16().collect(),
                        _ => self.display(&arg(args, 1))?,
                    };
                    let s = self.new_units(text)?;
                    let recv = arg(args, 0);
                    self.throwable_row("(Ljava/lang/String;)V", &[recv, s])
                })());
            }
            ("Landroid/system/ErrnoException;", "(Ljava/lang/String;I)V") => {
                return Some((|| {
                    let function = self.read_str_opt(&arg(args, 1))?;
                    let e = crate::Errno(int(args, 2)?);
                    let text = e.message(function.as_deref().unwrap_or("null"));
                    let message = self.alloc_str(&text)?;
                    self.throwable_row("(Ljava/lang/String;)V", &[arg(args, 0), message])
                })());
            }
            (
                "Ljava/lang/reflect/InvocationTargetException;"
                | "Ljava/lang/reflect/UndeclaredThrowableException;",
                "(Ljava/lang/Throwable;)V",
            ) => (desc, true),
            _ => (desc, false),
        };
        jdk::lookup("Ljava/lang/Throwable;", "<init>", row_desc)?;
        Some((|| {
            self.throwable_row(row_desc, args)?;
            if wrapper {
                if let Some(EvalValue::Ref(id)) = args.first() {
                    self.replace_throwable(*id, |i| i.message = None);
                }
            }
            Ok(None)
        })())
    }

    fn throwable_row(&mut self, desc: &str, args: &[EvalValue]) -> Handled {
        self.charge(1)?;
        match jdk::lookup("Ljava/lang/Throwable;", "<init>", desc) {
            Some(row) => jdk::stack::throwable_member(self, row, args),
            None => refuse(Reason::Unmodelled, "Throwable constructor"),
        }
    }

    fn replace_throwable(&mut self, id: ObjId, f: impl FnOnce(&mut crate::value::ExceptionInfo)) {
        if let Some(mut i) = self.heap.exception_info(id) {
            f(&mut i);
            self.heap
                .set_exception_meta(id, i.message, i.message_known, i.cause, i.stack);
        }
    }

    fn set_stack_trace(&mut self, id: ObjId, trace: &EvalValue) -> Handled {
        self.charge(1)?;
        let items = match self.heap.array_of(trace)?.map(|a| &a.data) {
            Some(ArrData::L(items)) => items.clone(),
            Some(_) => return refuse(Reason::Unmodelled, "StackTraceElement[]"),
            None => return self.throw_java(super::support::NPE, None),
        };
        self.charge(items.len() as u64)?;
        let mut stack: Vec<StackFrame> = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            if item.is_null() {
                let msg = format!("stackTrace[{i}]");
                return self.throw_java(super::support::NPE, Some(&msg));
            }
            match item {
                EvalValue::Ref(e) => match self.heap.get(*e) {
                    Some(Obj::StackTraceElement(f)) => stack.push(f.clone()),
                    _ => return refuse(Reason::Unmodelled, "StackTraceElement value"),
                },
                _ => return refuse(Reason::Unmodelled, "StackTraceElement value"),
            }
        }
        self.replace_throwable(id, |i| i.stack = stack);
        Ok(None)
    }

    /// The text `Throwable.printStackTrace` writes, without the "... n more" folding.
    pub(crate) fn stack_trace_text(&self, id: ObjId) -> String {
        let mut out = String::new();
        let mut next = Some(id);
        for depth in 0..MAX_CAUSES {
            let Some(info) = next.and_then(|id| self.heap.exception_info(id)) else {
                break;
            };
            if depth > 0 {
                out.push_str("Caused by: ");
            }
            out.push_str(&jdk::stack::format_throwable(
                &info.class,
                info.message.as_deref(),
            ));
            out.push('\n');
            for f in &info.stack {
                out.push_str("\tat ");
                out.push_str(&f.to_string());
                out.push('\n');
            }
            next = info.cause;
        }
        out
    }
}
