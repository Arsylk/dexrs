//! Synthetic JVM stack frames (`docs/VM.md` §2).
//!
//! Used to synthesize `java.lang.StackTraceElement` arrays for `Thread.getStackTrace()` /
//! `Throwable.getStackTrace()` and to format uncaught exception traces in
//! [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).

use std::fmt;

/// One synthetic frame on the VM call stack (`docs/VM.md` §2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StackFrame {
    /// Declaring class descriptor (for example `Lcom/example/Main;`).
    pub class_desc: Box<str>,
    /// Method name (for example `decrypt` or `<clinit>`).
    pub method_name: Box<str>,
    /// Source file name from DEX debug info or caller override, if known.
    pub file_name: Option<Box<str>>,
    /// 1-based line number from DEX debug info, or `-1` when unknown.
    pub line_number: i32,
}

impl StackFrame {
    /// Constructs a new stack frame.
    #[must_use]
    pub fn new(
        class_desc: impl Into<Box<str>>,
        method_name: impl Into<Box<str>>,
        file_name: Option<Box<str>>,
        line_number: i32,
    ) -> Self {
        Self {
            class_desc: class_desc.into(),
            method_name: method_name.into(),
            file_name,
            line_number,
        }
    }

    /// Converts `class_desc` (`Lcom/example/Main;`) to a JVM binary class name
    /// (`com.example.Main`), returning the raw string if it is already non-descriptor text.
    #[must_use]
    pub fn binary_class_name(&self) -> String {
        let raw = self
            .class_desc
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .unwrap_or(&self.class_desc);
        raw.replace('/', ".")
    }

    /// Constructs a synthetic [`StackFrame`] from a plugin [`dexrs_plugin::EvalCallerOverride`].
    #[must_use]
    pub fn from_override(c: &dexrs_plugin::EvalCallerOverride) -> Self {
        let class_desc: Box<str> = if c.class_name.starts_with('L') && c.class_name.ends_with(';') {
            c.class_name.clone()
        } else {
            format!("L{};", c.class_name.replace('.', "/")).into_boxed_str()
        };
        Self {
            class_desc,
            method_name: c.method_name.clone(),
            file_name: c.file_name.clone(),
            line_number: c.line_number,
        }
    }
}

impl fmt::Display for StackFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let class = self.binary_class_name();
        match (&self.file_name, self.line_number) {
            (Some(file), line) if line >= 0 => {
                write!(f, "{class}.{}({file}:{line})", self.method_name)
            }
            (Some(file), _) => write!(f, "{class}.{}({file})", self.method_name),
            (None, _) => write!(f, "{class}.{}(Unknown Source)", self.method_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_frame_formats_java_style() {
        let f = StackFrame::new(
            "Lcom/example/Decrypt;",
            "run",
            Some("Decrypt.java".into()),
            42,
        );
        assert_eq!(f.binary_class_name(), "com.example.Decrypt");
        assert_eq!(f.to_string(), "com.example.Decrypt.run(Decrypt.java:42)");

        let unknown = StackFrame::new("Lcom/example/Decrypt;", "run", None, -1);
        assert_eq!(
            unknown.to_string(),
            "com.example.Decrypt.run(Unknown Source)"
        );

        let ov = dexrs_plugin::EvalCallerOverride {
            class_name: "com.example.Caller".into(),
            method_name: "onCreate".into(),
            file_name: Some("Caller.java".into()),
            line_number: 17,
        };
        let from_ov = StackFrame::from_override(&ov);
        assert_eq!(&*from_ov.class_desc, "Lcom/example/Caller;");
        assert_eq!(from_ov.binary_class_name(), "com.example.Caller");
        assert_eq!(
            from_ov.to_string(),
            "com.example.Caller.onCreate(Caller.java:17)"
        );
    }
}
