//! `java.util.logging` with Android's default configuration: the root logger is at `INFO` and
//! writes to logcat, which the app cannot read back.

use super::ClassDef;
use super::NativeHandle;
use super::builtins::make_native;
use super::support::{Handled, IAE, NPE, arg, int, long, ret_bool, ret_int, void, with};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, ObjId};

const LEVELS: &[(&str, i32)] = &[
    ("OFF", i32::MAX),
    ("SEVERE", 1000),
    ("WARNING", 900),
    ("INFO", 800),
    ("CONFIG", 700),
    ("FINE", 500),
    ("FINER", 400),
    ("FINEST", 300),
    ("ALL", i32::MIN),
];

const SUPPLIER: &str = "()Ljava/lang/Object;";

/// The loggers and level constants of a process.
#[derive(Clone, Debug, Default)]
pub(crate) struct LogState {
    /// By name; `""` is the root.
    loggers: std::collections::BTreeMap<String, EvalValue>,
    levels: std::collections::BTreeMap<&'static str, EvalValue>,
}

/// `Level`.
#[derive(Debug)]
pub struct Level {
    name: String,
    value: i32,
}

native_object!(Level, _s => "Ljava/util/logging/Level;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.name.clone())
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<Self>();
        Some(other.is_some_and(|o| o.value == self.value))
    }
    fn java_hash_code(&self) -> Option<i32> {
        Some(self.value)
    }
);

fn level_constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    ev.log_level(name)
}

fn level_text(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let name = with::<Level, _>(h, |l| l.name.clone())?;
    ev.alloc_str(&name).map(Some)
}

class! {
    LEVEL = "Ljava/util/logging/Level;" extends "Ljava/lang/Object;" implements ["Ljava/io/Serializable;"];
    new "(Ljava/lang/String;I)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let name = String::from_utf16_lossy(&ev.units_of(&arg(args, 1))?);
        let value = int(args, 2)?;
        ev.init_native_obj(recv, make_native(Level { name, value }))
    };
    sget "OFF" "Ljava/util/logging/Level;" => level_constant;
    sget "SEVERE" "Ljava/util/logging/Level;" => level_constant;
    sget "WARNING" "Ljava/util/logging/Level;" => level_constant;
    sget "INFO" "Ljava/util/logging/Level;" => level_constant;
    sget "CONFIG" "Ljava/util/logging/Level;" => level_constant;
    sget "FINE" "Ljava/util/logging/Level;" => level_constant;
    sget "FINER" "Ljava/util/logging/Level;" => level_constant;
    sget "FINEST" "Ljava/util/logging/Level;" => level_constant;
    sget "ALL" "Ljava/util/logging/Level;" => level_constant;
    static "parse" "(Ljava/lang/String;)Ljava/util/logging/Level;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let text = String::from_utf16_lossy(&ev.units_of(&arg(args, 0))?);
        let known = LEVELS
            .iter()
            .find(|(name, value)| *name == text || value.to_string() == text);
        match known {
            Some((name, _)) => ev.log_level(name).map(Some),
            None if text.parse::<i32>().is_ok() => refuse(Reason::Unmodelled, "Level.parse of a number"),
            None => ev.throw_java(IAE, Some(&format!("Bad level \"{text}\""))),
        }
    };
    fn "getName" | "getLocalizedName" "()Ljava/lang/String;" => level_text;
    fn "intValue" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Level, _>(h, |l| l.value)?)
    };
}

/// `Logger`.
#[derive(Debug)]
pub struct Logger {
    /// `None` for an anonymous logger.
    name: Option<String>,
    level: EvalValue,
    use_parent: bool,
    handlers: Vec<EvalValue>,
    filter: EvalValue,
}

native_object!(Logger, _s => "Ljava/util/logging/Logger;");

impl Evaluator<'_, '_> {
    /// The constant `Level.name`, the same object each time.
    fn log_level(&mut self, name: &str) -> EvalResult<EvalValue> {
        let Some(&(name, value)) = LEVELS.iter().find(|(n, _)| *n == name) else {
            return refuse(Reason::Unmodelled, "Level constant");
        };
        let known = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.logging.levels.get(name));
        if let Some(level) = known {
            return Ok(level.clone());
        }
        let level = self.alloc_native(make_native(Level {
            name: name.to_owned(),
            value,
        }))?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.logging.levels.insert(name, level.clone());
        }
        Ok(level)
    }

    fn new_logger(&mut self, name: Option<String>, level: EvalValue) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(Logger {
            name,
            level,
            use_parent: true,
            handlers: Vec::new(),
            filter: EvalValue::Null,
        }))
    }

    /// `Logger.getLogger(name)`.
    fn logger(&mut self, name: &str) -> EvalResult<EvalValue> {
        self.charge(1 + name.len() as u64 / 8)?;
        let loggers = self.sandbox.as_ref().map(|sb| &sb.android.logging.loggers);
        if let Some(known) = loggers.and_then(|l| l.get(name)) {
            return Ok(known.clone());
        }
        if loggers.is_some_and(|l| l.len() >= dexrs_plugin::limits::limits().collection_items) {
            return refuse(Reason::Budget, "loggers");
        }
        let level = if name.is_empty() {
            self.log_level("INFO")?
        } else {
            EvalValue::Null
        };
        let logger = self.new_logger(Some(name.to_owned()), level)?;
        if let Some(sb) = &mut self.sandbox {
            let loggers = &mut sb.android.logging.loggers;
            loggers.insert(name.to_owned(), logger.clone());
        }
        Ok(logger)
    }

    /// The nearest logger above one of this name, `None` above the root.
    fn parent_logger(&mut self, name: Option<&str>) -> EvalResult<Option<EvalValue>> {
        let mut rest = match name {
            Some("") => return Ok(None),
            Some(name) => name,
            None => "",
        };
        while let Some((above, _)) = rest.rsplit_once('.') {
            self.charge(1)?;
            let loggers = self.sandbox.as_ref().map(|sb| &sb.android.logging.loggers);
            if let Some(known) = loggers.and_then(|l| l.get(above)) {
                return Ok(Some(known.clone()));
            }
            rest = above;
        }
        self.logger("").map(Some)
    }

    /// The logger and all above it, itself first.
    fn logger_chain(&mut self, logger: &EvalValue) -> EvalResult<Vec<NativeHandle>> {
        let mut chain = Vec::new();
        let mut next = Some(logger.clone());
        while let Some(l) = next {
            let Some(h) = self.native_of::<Logger>(&l) else {
                return refuse(Reason::Unmodelled, "Logger subclass");
            };
            let name = with::<Logger, _>(&h, |l| l.name.clone())?;
            chain.push(h);
            next = self.parent_logger(name.as_deref())?;
        }
        Ok(chain)
    }

    fn level_value(&mut self, level: &EvalValue) -> EvalResult<i32> {
        self.object_id(level)?;
        match self.native_of::<Level>(level) {
            Some(h) => with::<Level, _>(&h, |l| l.value),
            None => refuse(Reason::Unmodelled, "Level object"),
        }
    }

    /// `Logger.isLoggable(level)`.
    fn is_loggable(&mut self, logger: &EvalValue, level: &EvalValue) -> EvalResult<bool> {
        self.charge(1)?;
        let wanted = self.level_value(level)?;
        for h in self.logger_chain(logger)? {
            let own = with::<Logger, _>(&h, |l| l.level.clone())?;
            if !own.is_null() {
                let least = self.level_value(&own)?;
                return Ok(least != i32::MAX && wanted >= least);
            }
        }
        Ok(false)
    }

    /// `Logger.log(record)` of a record whose level passed.
    fn publish(&mut self, logger: &EvalValue, record: &EvalValue) -> Handled {
        const FILTER: &str = "(Ljava/util/logging/LogRecord;)Z";
        const PUBLISH: &str = "(Ljava/util/logging/LogRecord;)V";
        let chain = self.logger_chain(logger)?;
        if let Some(h) = chain.first() {
            let filter = with::<Logger, _>(h, |l| l.filter.clone())?;
            if !filter.is_null()
                && self.java_call_int(
                    &filter,
                    "isLoggable",
                    FILTER,
                    std::slice::from_ref(record),
                )? == 0
            {
                return void();
            }
        }
        for h in chain {
            let (handlers, up) = with::<Logger, _>(&h, |l| (l.handlers.clone(), l.use_parent))?;
            for handler in handlers {
                self.java_call(&handler, "publish", PUBLISH, std::slice::from_ref(record))?;
            }
            if !up {
                break;
            }
        }
        void()
    }
}

/// `log`, `logp` and the methods named after a level.
fn log_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let this = EvalValue::Ref(id);
    // Where the message is.
    let (level, at) = match name {
        "log" => (arg(args, 1), 2),
        "logp" => (arg(args, 1), 4),
        named => (ev.log_level(&named.to_uppercase())?, 1),
    };
    if !ev.is_loggable(&this, &level)? {
        return void();
    }
    let mut message = arg(args, at);
    if desc.contains("Ljava/util/function/Supplier;") {
        message = ev
            .java_call(&message, "get", SUPPLIER, &[])?
            .unwrap_or(EvalValue::Null);
    }
    let last = arg(args, at + 1);
    let (mut thrown, mut parameters) = (EvalValue::Null, EvalValue::Null);
    if desc.ends_with("Ljava/lang/Throwable;)V") {
        thrown = last;
    } else if desc.ends_with("[Ljava/lang/Object;)V") {
        parameters = last;
    } else if desc.ends_with("Ljava/lang/Object;)V") {
        let one = crate::value::ArrData::L(vec![last]);
        parameters = ev.heap.array("[Ljava/lang/Object;", one)?;
    }
    let logger = match with::<Logger, _>(h, |l| l.name.clone())? {
        Some(name) => ev.alloc_str(&name)?,
        None => EvalValue::Null,
    };
    let source = (name == "logp").then(|| (arg(args, 2), arg(args, 3)));
    let millis = ev.sandbox_now_ms();
    let record = ev.alloc_native(make_native(Record {
        level,
        message,
        logger,
        thrown,
        parameters,
        source,
        millis,
    }))?;
    ev.publish(&this, &record)
}

fn logger_get(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let name = arg(args, 0);
    ev.object_id(&name)?;
    let name = String::from_utf16_lossy(&ev.units_of(&name)?);
    ev.logger(&name).map(Some)
}

class! {
    LOGGER = "Ljava/util/logging/Logger;" extends "Ljava/lang/Object;" implements [];
    static "getLogger" "(Ljava/lang/String;)Ljava/util/logging/Logger;" => logger_get;
    static "getGlobal" "()Ljava/util/logging/Logger;" => |ev, _, _, _, _| ev.logger("global").map(Some);
    static "getAnonymousLogger" "()Ljava/util/logging/Logger;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.new_logger(None, EvalValue::Null).map(Some)
    };
    fn "getName" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        match with::<Logger, _>(h, |l| l.name.clone())? {
            Some(name) => ev.alloc_str(&name).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    };
    fn "getParent" "()Ljava/util/logging/Logger;" => |ev, _, h, _, _, _| {
        let name = with::<Logger, _>(h, |l| l.name.clone())?;
        let parent = ev.parent_logger(name.as_deref())?;
        Ok(Some(parent.unwrap_or(EvalValue::Null)))
    };
    fn "getLevel" "()Ljava/util/logging/Level;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Logger, _>(h, |l| l.level.clone()).map(Some)
    };
    fn "setLevel" "(Ljava/util/logging/Level;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<Logger, _>(h, |l| l.level = arg(args, 1))?;
        void()
    };
    fn "isLoggable" "(Ljava/util/logging/Level;)Z" => |ev, id, _, _, _, args| {
        ret_bool(ev.is_loggable(&EvalValue::Ref(id), &arg(args, 1))?)
    };
    fn "getUseParentHandlers" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Logger, _>(h, |l| l.use_parent)?)
    };
    fn "setUseParentHandlers" "(Z)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let on = int(args, 1)? != 0;
        with::<Logger, _>(h, |l| l.use_parent = on)?;
        void()
    };
    fn "getFilter" "()Ljava/util/logging/Filter;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Logger, _>(h, |l| l.filter.clone()).map(Some)
    };
    fn "setFilter" "(Ljava/util/logging/Filter;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<Logger, _>(h, |l| l.filter = arg(args, 1))?;
        void()
    };
    fn "addHandler" "(Ljava/util/logging/Handler;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let handler = arg(args, 1);
        ev.object_id(&handler)?;
        if with::<Logger, _>(h, |l| l.handlers.len())? >= 1024 {
            return refuse(Reason::Budget, "log handlers");
        }
        with::<Logger, _>(h, |l| l.handlers.push(handler))?;
        void()
    };
    fn "removeHandler" "(Ljava/util/logging/Handler;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let gone = arg(args, 1);
        with::<Logger, _>(h, |l| {
            let at = l.handlers.iter().position(|x| super::builtins::same_reference(x, &gone));
            at.map(|i| l.handlers.remove(i))
        })?;
        void()
    };
    fn "getHandlers" "()[Ljava/util/logging/Handler;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let (name, handlers) = with::<Logger, _>(h, |l| (l.name.clone(), l.handlers.clone()))?;
        if name.as_deref() == Some("") {
            return refuse(Reason::Unmodelled, "handlers of the root logger");
        }
        let items = crate::value::ArrData::L(handlers);
        ev.heap.array("[Ljava/util/logging/Handler;", items).map(Some)
    };
    fn "log" "(Ljava/util/logging/LogRecord;)V" => |ev, id, _, _, _, args| {
        let record = arg(args, 1);
        ev.object_id(&record)?;
        let Some(h) = ev.native_of::<Record>(&record) else {
            return refuse(Reason::Unmodelled, "LogRecord object");
        };
        let level = with::<Record, _>(&h, |r| r.level.clone())?;
        let this = EvalValue::Ref(id);
        if ev.is_loggable(&this, &level)? {
            return ev.publish(&this, &record);
        }
        void()
    };
    fn "log" "(Ljava/util/logging/Level;Ljava/lang/String;)V" => log_call;
    fn "log" "(Ljava/util/logging/Level;Ljava/util/function/Supplier;)V" => log_call;
    fn "log" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/Object;)V" => log_call;
    fn "log" "(Ljava/util/logging/Level;Ljava/lang/String;[Ljava/lang/Object;)V" => log_call;
    fn "log" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/Throwable;)V" => log_call;
    fn "logp" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => log_call;
    fn "logp" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V" => log_call;
    fn "logp" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)V" => log_call;
    fn "logp" "(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)V" => log_call;
    fn "severe" | "warning" | "info" | "config" | "fine" | "finer" | "finest" "(Ljava/lang/String;)V" => log_call;
    fn "severe" | "warning" | "info" | "config" | "fine" | "finer" | "finest" "(Ljava/util/function/Supplier;)V" => log_call;
}

/// `LogRecord`.
#[derive(Debug)]
pub struct Record {
    level: EvalValue,
    message: EvalValue,
    logger: EvalValue,
    thrown: EvalValue,
    parameters: EvalValue,
    /// Class and method, if they were given. Android finds them in the stack otherwise.
    source: Option<(EvalValue, EvalValue)>,
    millis: i64,
}

native_object!(Record, _s => "Ljava/util/logging/LogRecord;");

fn record_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let value = with::<Record, _>(h, |r| match name {
        "getLevel" => Some(r.level.clone()),
        "getMessage" => Some(r.message.clone()),
        "getLoggerName" => Some(r.logger.clone()),
        "getThrown" => Some(r.thrown.clone()),
        "getParameters" => Some(r.parameters.clone()),
        "getSourceClassName" => r.source.as_ref().map(|s| s.0.clone()),
        "getSourceMethodName" => r.source.as_ref().map(|s| s.1.clone()),
        _ => Some(EvalValue::I64(r.millis)),
    })?;
    match value {
        Some(v) => Ok(Some(v)),
        None => refuse(Reason::Unmodelled, "source of a LogRecord"),
    }
}

fn record_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let v = arg(args, 1);
    if name == "setLevel" {
        ev.object_id(&v)?;
    }
    let null = || (EvalValue::Null, EvalValue::Null);
    with::<Record, _>(h, |r| match name {
        "setLevel" => r.level = v,
        "setMessage" => r.message = v,
        "setLoggerName" => r.logger = v,
        "setThrown" => r.thrown = v,
        "setParameters" => r.parameters = v,
        "setSourceClassName" => r.source.get_or_insert_with(null).0 = v,
        _ => r.source.get_or_insert_with(null).1 = v,
    })?;
    void()
}

class! {
    LOG_RECORD = "Ljava/util/logging/LogRecord;" extends "Ljava/lang/Object;" implements ["Ljava/io/Serializable;"];
    new "(Ljava/util/logging/Level;Ljava/lang/String;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let level = arg(args, 1);
        if level.is_null() {
            return ev.throw_java(NPE, None);
        }
        let record = Record {
            level,
            message: arg(args, 2),
            logger: EvalValue::Null,
            thrown: EvalValue::Null,
            parameters: EvalValue::Null,
            source: None,
            millis: ev.sandbox_now_ms(),
        };
        ev.init_native_obj(recv, make_native(record))
    };
    fn "getLevel" "()Ljava/util/logging/Level;" => record_get;
    fn "getMessage" | "getLoggerName" | "getSourceClassName" | "getSourceMethodName" "()Ljava/lang/String;" => record_get;
    fn "getThrown" "()Ljava/lang/Throwable;" => record_get;
    fn "getParameters" "()[Ljava/lang/Object;" => record_get;
    fn "getMillis" "()J" => record_get;
    fn "setLevel" "(Ljava/util/logging/Level;)V" => record_set;
    fn "setMessage" | "setLoggerName" | "setSourceClassName" | "setSourceMethodName" "(Ljava/lang/String;)V" => record_set;
    fn "setThrown" "(Ljava/lang/Throwable;)V" => record_set;
    fn "setParameters" "([Ljava/lang/Object;)V" => record_set;
    fn "setMillis" "(J)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let millis = long(args, 1)?;
        with::<Record, _>(h, |r| r.millis = millis)?;
        void()
    };
}

/// `Handler`, whose subclass publishes the records.
#[derive(Debug)]
pub struct LogHandler {
    /// `null` until it is set: `ALL`.
    level: EvalValue,
    formatter: EvalValue,
}

native_object!(LogHandler, _s => "Ljava/util/logging/Handler;");

class! {
    LOG_HANDLER = "Ljava/util/logging/Handler;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        let (level, formatter) = (EvalValue::Null, EvalValue::Null);
        ev.init_native_obj(recv, make_native(LogHandler { level, formatter }))
    };
    fn "getLevel" "()Ljava/util/logging/Level;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let level = with::<LogHandler, _>(h, |l| l.level.clone())?;
        if level.is_null() {
            return ev.log_level("ALL").map(Some);
        }
        Ok(Some(level))
    };
    fn "setLevel" "(Ljava/util/logging/Level;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let level = arg(args, 1);
        ev.object_id(&level)?;
        with::<LogHandler, _>(h, |l| l.level = level)?;
        void()
    };
    fn "getFormatter" "()Ljava/util/logging/Formatter;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<LogHandler, _>(h, |l| l.formatter.clone()).map(Some)
    };
    fn "setFormatter" "(Ljava/util/logging/Formatter;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let formatter = arg(args, 1);
        ev.object_id(&formatter)?;
        with::<LogHandler, _>(h, |l| l.formatter = formatter)?;
        void()
    };
    fn "isLoggable" "(Ljava/util/logging/LogRecord;)Z" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let Some(record) = ev.native_of::<Record>(&arg(args, 1)) else {
            return ret_bool(false);
        };
        let own = with::<LogHandler, _>(h, |l| l.level.clone())?;
        if own.is_null() {
            return ret_bool(true);
        }
        let level = with::<Record, _>(&record, |r| r.level.clone())?;
        let (least, level) = (ev.level_value(&own)?, ev.level_value(&level)?);
        ret_bool(least != i32::MAX && level >= least)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[&LEVEL, &LOGGER, &LOG_RECORD, &LOG_HANDLER];
