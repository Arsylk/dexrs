//! `Thread`, `Looper`, `Handler` and `HandlerThread`. One thread runs at a time: `start()` and
//! `post()` run their target to its end before they return, with the started thread as
//! `Thread.currentThread()` meanwhile, and move the virtual clock by any delay.

use super::builtins::make_native;
use super::support::{
    Handled, IAE, NPE, arg, int, long, lost_state, ret_bool, ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, ObjId};

/// The state of a `Thread`.
#[derive(Debug)]
pub struct Thread {
    class: &'static str,
    target: EvalValue,
    name: String,
    id: i64,
    started: bool,
    daemon: bool,
    interrupted: bool,
    priority: i32,
    loader: Option<EvalValue>,
    handler: EvalValue,
    /// The looper of a `HandlerThread`, or one `Looper.prepare()` made.
    looper: Option<EvalValue>,
}

impl Thread {
    /// Kernel thread id: the process id for the main thread, one of its own for any other.
    fn tid(&self) -> i32 {
        let own = if self.id == 1 { 0 } else { self.id as i32 };
        crate::device::APP_PID + own
    }
}

native_object!(Thread, s => s.class,
    fn to_java_string(&self) -> Option<String> {
        Some(format!("Thread[{},{},main]", self.name, self.priority))
    }
);

/// A `Looper` and its thread.
#[derive(Debug)]
pub struct Looper {
    thread: EvalValue,
}

native_object!(Looper, _s => "Landroid/os/Looper;");

/// A `Handler` and its looper.
#[derive(Debug)]
pub struct Handler {
    looper: EvalValue,
}

native_object!(Handler, _s => "Landroid/os/Handler;");

/// The handler `RuntimeInit` installs in every app process.
#[derive(Debug)]
pub struct KillHandler;

const KILL_HANDLER_CLASS: &str = "Lcom/android/internal/os/RuntimeInit$KillApplicationHandler;";

native_object!(KillHandler, _s => KILL_HANDLER_CLASS);

impl Evaluator<'_, '_> {
    /// The object kept under `key` for the whole session, made by `new` the first time: what
    /// programs compare with `==`.
    pub(crate) fn singleton(
        &mut self,
        key: &str,
        new: impl FnOnce(&mut Self) -> EvalResult<EvalValue>,
    ) -> EvalResult<EvalValue> {
        let kept = |ev: &Self| {
            ev.sandbox
                .as_ref()
                .and_then(|sb| sb.android.singletons.get(key).cloned())
        };
        if let Some(v) = kept(self) {
            return Ok(v);
        }
        let v = new(self)?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.singletons.insert(key.to_owned(), v.clone());
        }
        Ok(v)
    }

    fn main_thread(&mut self) -> EvalResult<EvalValue> {
        self.singleton("thread:main", |ev| {
            ev.alloc_native(make_native(Thread {
                class: "Ljava/lang/Thread;",
                target: EvalValue::Null,
                name: "main".to_owned(),
                id: 1,
                started: true,
                daemon: false,
                interrupted: false,
                priority: 5,
                loader: None,
                handler: EvalValue::Null,
                looper: None,
            }))
        })
    }

    pub(crate) fn current_thread(&mut self) -> EvalResult<EvalValue> {
        let running = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.running_thread.clone());
        match running {
            Some(t) => Ok(t),
            None => self.main_thread(),
        }
    }

    /// Kernel id of the running thread (`gettid`).
    pub(crate) fn current_tid(&mut self) -> EvalResult<i32> {
        let thread = self.current_thread()?;
        match self.native_of::<Thread>(&thread) {
            Some(h) => with::<Thread, _>(&h, |t| t.tid()),
            None => refuse(Reason::Unmodelled, "id of the current thread"),
        }
    }

    pub(crate) fn main_looper(&mut self) -> EvalResult<EvalValue> {
        let thread = self.main_thread()?;
        self.singleton("looper:main", |ev| {
            ev.alloc_native(make_native(Looper { thread }))
        })
    }

    /// The looper of `thread`, `null` for one that has none.
    fn looper_of(&mut self, thread: &EvalValue) -> EvalResult<EvalValue> {
        if *thread == self.main_thread()? {
            return self.main_looper();
        }
        let Some(h) = self.native_of::<Thread>(thread) else {
            return Ok(EvalValue::Null);
        };
        with::<Thread, _>(&h, |t| t.looper.clone().unwrap_or(EvalValue::Null))
    }

    /// Runs `run()` of thread `t` as the current thread; an exception it lets through goes to
    /// the program's uncaught-exception handler, or ends the evaluation as it ends the process.
    fn run_thread(&mut self, t: &EvalValue, h: &NativeHandle) -> EvalResult<()> {
        let before = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.running_thread.replace(t.clone()));
        let out = self.java_call(t, "run", "()V", &[]);
        if let Some(sb) = &mut self.sandbox {
            sb.android.running_thread = before;
        }
        let Err(refusal) = out else {
            return Ok(());
        };
        let own = with::<Thread, _>(h, |t| t.handler.clone())?;
        let handler = if own.is_null() {
            self.sandbox
                .as_ref()
                .and_then(|sb| sb.android.singletons.get("thread:handler").cloned())
                .filter(|v| self.native_of::<KillHandler>(v).is_none())
                .unwrap_or(EvalValue::Null)
        } else {
            own
        };
        let (Reason::Throws, false, Some(exc)) =
            (refusal.reason, handler.is_null(), self.pending_exception)
        else {
            return Err(refusal);
        };
        self.pending_exception = None;
        let args = [t.clone(), EvalValue::Ref(exc)];
        let desc = "(Ljava/lang/Thread;Ljava/lang/Throwable;)V";
        self.java_call(&handler, "uncaughtException", desc, &args)
            .map(|_| ())
    }
}

fn thread_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let mut i = 1;
    let mut rest = desc.trim_start_matches('(');
    if let Some(r) = rest.strip_prefix("Ljava/lang/ThreadGroup;") {
        rest = r;
        i += 1;
    }
    let mut target = EvalValue::Null;
    if let Some(r) = rest.strip_prefix("Ljava/lang/Runnable;") {
        rest = r;
        target = arg(args, i);
        i += 1;
    }
    let (n, id) = match &mut ev.sandbox {
        Some(sb) => {
            // Ids count every thread, default names only the unnamed ones.
            sb.android.threads_made += 1;
            (sb.android.next_thread_idx, sb.android.threads_made + 1)
        }
        None => return Err(lost_state()),
    };
    let name = if rest.starts_with("Ljava/lang/String;") {
        ev.read_str_req(&arg(args, i), "Thread name")?
    } else {
        if let Some(sb) = &mut ev.sandbox {
            sb.android.next_thread_idx += 1;
        }
        format!("Thread-{n}")
    };
    ev.init_native_obj(
        recv,
        make_native(Thread {
            class: "Ljava/lang/Thread;",
            target,
            name,
            id,
            started: false,
            daemon: false,
            interrupted: false,
            priority: 5,
            loader: None,
            handler: EvalValue::Null,
            looper: None,
        }),
    )
}

fn thread_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    match name {
        "start" => {
            if with::<Thread, _>(h, |t| std::mem::replace(&mut t.started, true))? {
                return ev.throw_java("Ljava/lang/IllegalThreadStateException;", None);
            }
            ev.run_thread(&this, h)?;
            void()
        }
        "run" => {
            let target = with::<Thread, _>(h, |t| t.target.clone())?;
            if !target.is_null() {
                ev.java_call(&target, "run", "()V", &[])?;
            }
            void()
        }
        "getName" => {
            let n = with::<Thread, _>(h, |t| t.name.clone())?;
            ev.alloc_str(&n).map(Some)
        }
        "setName" => {
            let n = ev.read_str_req(&arg(args, 1), "Thread.setName(null)")?;
            with::<Thread, _>(h, |t| t.name = n)?;
            void()
        }
        "getId" | "threadId" => with::<Thread, _>(h, |t| Some(EvalValue::I64(t.id))),
        "getPriority" => ret_int(with::<Thread, _>(h, |t| t.priority)?),
        "setPriority" => {
            let p = int(args, 1)?;
            if !(1..=10).contains(&p) {
                return ev.throw_java(IAE, Some(&format!("Priority out of range: {p}")));
            }
            with::<Thread, _>(h, |t| t.priority = p)?;
            void()
        }
        "isDaemon" => ret_bool(with::<Thread, _>(h, |t| t.daemon)?),
        "setDaemon" => {
            let on = int(args, 1)? != 0;
            with::<Thread, _>(h, |t| t.daemon = on)?;
            void()
        }
        // A started thread has ended by the time another can ask, but for the callers of the
        // running one.
        "isAlive" => {
            let current = ev.current_thread()? == this;
            ret_bool(current || ev.main_thread()? == this)
        }
        "interrupt" => {
            with::<Thread, _>(h, |t| t.interrupted = true)?;
            void()
        }
        "isInterrupted" => ret_bool(with::<Thread, _>(h, |t| t.interrupted)?),
        "getContextClassLoader" => match with::<Thread, _>(h, |t| t.loader.clone())? {
            Some(l) => Ok(Some(l)),
            None => ev.current_app_class_loader().map(Some),
        },
        "setContextClassLoader" => {
            with::<Thread, _>(h, |t| t.loader = Some(arg(args, 1)))?;
            void()
        }
        "setUncaughtExceptionHandler" => {
            with::<Thread, _>(h, |t| t.handler = arg(args, 1))?;
            void()
        }
        "getUncaughtExceptionHandler" => {
            let own = with::<Thread, _>(h, |t| t.handler.clone())?;
            if own.is_null() {
                refuse(Reason::Unmodelled, "the ThreadGroup as exception handler")
            } else {
                Ok(Some(own))
            }
        }
        // join
        _ => void(),
    }
}

fn thread_static(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    match name {
        "currentThread" => ev.current_thread().map(Some),
        "interrupted" => {
            let t = ev.current_thread()?;
            let h = ev.native_of::<Thread>(&t).ok_or_else(lost_state)?;
            ret_bool(with::<Thread, _>(&h, |t| {
                std::mem::take(&mut t.interrupted)
            })?)
        }
        "getDefaultUncaughtExceptionHandler" => ev
            .singleton("thread:handler", |ev| {
                ev.alloc_native(make_native(KillHandler))
            })
            .map(Some),
        "setDefaultUncaughtExceptionHandler" => {
            if let Some(sb) = &mut ev.sandbox {
                sb.android
                    .singletons
                    .insert("thread:handler".to_owned(), arg(args, 0));
            }
            void()
        }
        // yield
        _ => void(),
    }
}

class! {
    THREAD = "Ljava/lang/Thread;" extends "Ljava/lang/Object;" implements ["Ljava/lang/Runnable;"];
    new "()V" => thread_init;
    new "(Ljava/lang/Runnable;)V" => thread_init;
    new "(Ljava/lang/String;)V" => thread_init;
    new "(Ljava/lang/Runnable;Ljava/lang/String;)V" => thread_init;
    new "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;)V" => thread_init;
    new "(Ljava/lang/ThreadGroup;Ljava/lang/String;)V" => thread_init;
    new "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;)V" => thread_init;
    new "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;J)V" => thread_init;
    static "currentThread" "()Ljava/lang/Thread;" => thread_static;
    static "interrupted" "()Z" => thread_static;
    static "yield" "()V" => thread_static;
    static "getDefaultUncaughtExceptionHandler" "()Ljava/lang/Thread$UncaughtExceptionHandler;" => thread_static;
    static "setDefaultUncaughtExceptionHandler" "(Ljava/lang/Thread$UncaughtExceptionHandler;)V" => thread_static;
    fn "start" | "run" | "join" | "interrupt" "()V" => thread_call;
    fn "join" "(J)V" => thread_call;
    fn "join" "(JI)V" => thread_call;
    fn "getName" "()Ljava/lang/String;" => thread_call;
    fn "setName" "(Ljava/lang/String;)V" => thread_call;
    fn "getId" | "threadId" "()J" => thread_call;
    fn "getPriority" "()I" => thread_call;
    fn "setPriority" "(I)V" => thread_call;
    fn "isDaemon" | "isAlive" | "isInterrupted" "()Z" => thread_call;
    fn "setDaemon" "(Z)V" => thread_call;
    fn "getContextClassLoader" "()Ljava/lang/ClassLoader;" => thread_call;
    fn "setContextClassLoader" "(Ljava/lang/ClassLoader;)V" => thread_call;
    fn "getUncaughtExceptionHandler" "()Ljava/lang/Thread$UncaughtExceptionHandler;" => thread_call;
    fn "setUncaughtExceptionHandler" "(Ljava/lang/Thread$UncaughtExceptionHandler;)V" => thread_call;
}

class! {
    KILL_APPLICATION_HANDLER = "Lcom/android/internal/os/RuntimeInit$KillApplicationHandler;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Thread$UncaughtExceptionHandler;"];
    // Logs the exception and kills the process, which ends what a program chained before it.
    fn "uncaughtException" "(Ljava/lang/Thread;Ljava/lang/Throwable;)V" => |_, _, _, _, _, _| {
        refuse(Reason::Unmodelled, "the process is killed by an uncaught exception")
    };
}

class! {
    HANDLER_THREAD = "Landroid/os/HandlerThread;" extends "Ljava/lang/Thread;" implements [];
    new "(Ljava/lang/String;)V" => |ev, recv, _, args| {
        thread_init(ev, recv, "(Ljava/lang/String;)V", args)?;
        handler_thread(ev, recv)
    };
    new "(Ljava/lang/String;I)V" => |ev, recv, _, args| {
        thread_init(ev, recv, "(Ljava/lang/String;)V", args)?;
        handler_thread(ev, recv)
    };
    // Prepares its looper; the loop itself runs each message as it is posted.
    fn "run" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let looper = ev.alloc_native(make_native(Looper {
            thread: EvalValue::Ref(id),
        }))?;
        with::<Thread, _>(h, |t| t.looper = Some(looper))?;
        ev.java_call(&EvalValue::Ref(id), "onLooperPrepared", "()V", &[])?;
        void()
    };
    fn "onLooperPrepared" "()V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "getLooper" "()Landroid/os/Looper;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Thread, _>(h, |t| Some(t.looper.clone().unwrap_or(EvalValue::Null)))
    };
    fn "getThreadId" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Thread, _>(h, |t| if t.started { t.tid() } else { -1 })?)
    };
    fn "quit" | "quitSafely" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Thread, _>(h, |t| t.looper.is_some())?)
    };
}

fn handler_thread(ev: &mut Evaluator<'_, '_>, recv: &EvalValue) -> EvalResult<()> {
    let h = ev.native_of::<Thread>(recv).ok_or_else(lost_state)?;
    with::<Thread, _>(&h, |t| t.class = "Landroid/os/HandlerThread;")
}

class! {
    LOOPER = "Landroid/os/Looper;" extends "Ljava/lang/Object;" implements [];
    static "getMainLooper" "()Landroid/os/Looper;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.main_looper().map(Some)
    };
    static "myLooper" "()Landroid/os/Looper;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let t = ev.current_thread()?;
        ev.looper_of(&t).map(Some)
    };
    static "prepare" | "prepareMainLooper" "()V" => |ev, _, _, name, _| {
        ev.charge(1)?;
        let t = ev.current_thread()?;
        if name == "prepareMainLooper" || t == ev.main_thread()? {
            // The app's main thread was prepared before its first class loaded.
            return void();
        }
        if !ev.looper_of(&t)?.is_null() {
            let msg = "Only one Looper may be created per thread";
            return ev.throw_java("Ljava/lang/RuntimeException;", Some(msg));
        }
        let looper = ev.alloc_native(make_native(Looper { thread: t.clone() }))?;
        let h = ev.native_of::<Thread>(&t).ok_or_else(lost_state)?;
        with::<Thread, _>(&h, |t| t.looper = Some(looper))?;
        void()
    };
    static "loop" "()V" => |ev, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "getThread" "()Ljava/lang/Thread;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Looper, _>(h, |l| Some(l.thread.clone()))
    };
    fn "isCurrentThread" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let t = with::<Looper, _>(h, |l| l.thread.clone())?;
        ret_bool(t == ev.current_thread()?)
    };
    fn "quit" | "quitSafely" "()V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

fn handler_looper(
    ev: &mut Evaluator<'_, '_>,
    desc: &str,
    args: &[EvalValue],
    at: usize,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    if desc.starts_with("(Landroid/os/Looper;") {
        let looper = arg(args, at);
        if looper.is_null() {
            return ev.throw_java(NPE, None);
        }
        return Ok(looper);
    }
    let t = ev.current_thread()?;
    let looper = ev.looper_of(&t)?;
    if looper.is_null() {
        let name = match ev.native_of::<Thread>(&t) {
            Some(h) => with::<Thread, _>(&h, |t| t.name.clone())?,
            None => String::new(),
        };
        let msg = format!(
            "Can't create handler inside thread Thread[{name},5,main] that has not called Looper.prepare()"
        );
        return ev.throw_java("Ljava/lang/RuntimeException;", Some(&msg));
    }
    Ok(looper)
}

fn handler_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let looper = handler_looper(ev, desc, args, 1)?;
    ev.init_native_obj(recv, make_native(Handler { looper }))
}

fn handler_async(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let looper = handler_looper(ev, desc, args, 0)?;
    ev.alloc_native(make_native(Handler { looper })).map(Some)
}

fn handler_post(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let work = arg(args, 1);
    ev.object_id(&work)?;
    if name == "postDelayed" {
        let delay = long(args, args.len() - 1)?.max(0);
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(delay);
        }
    }
    // The message runs on the looper's thread.
    let looper = with::<Handler, _>(h, |h| h.looper.clone())?;
    let thread = match ev.native_of::<Looper>(&looper) {
        Some(l) => Some(with::<Looper, _>(&l, |l| l.thread.clone())?),
        None => None,
    };
    let main = ev.main_thread()?;
    let before = ev.sandbox.as_mut().and_then(|sb| {
        std::mem::replace(
            &mut sb.android.running_thread,
            thread.filter(|t| *t != main),
        )
    });
    let out = ev.java_call(&work, "run", "()V", &[]);
    if let Some(sb) = &mut ev.sandbox {
        sb.android.running_thread = before;
    }
    out?;
    ret_bool(true)
}

class! {
    HANDLER = "Landroid/os/Handler;" extends "Ljava/lang/Object;" implements [];
    new "()V" => handler_init;
    new "(Landroid/os/Handler$Callback;)V" => handler_init;
    new "(Landroid/os/Looper;)V" => handler_init;
    new "(Landroid/os/Looper;Landroid/os/Handler$Callback;)V" => handler_init;
    static "createAsync" "(Landroid/os/Looper;)Landroid/os/Handler;" => handler_async;
    static "createAsync" "(Landroid/os/Looper;Landroid/os/Handler$Callback;)Landroid/os/Handler;" => handler_async;
    fn "post" | "postAtFrontOfQueue" "(Ljava/lang/Runnable;)Z" => handler_post;
    fn "postDelayed" | "postAtTime" "(Ljava/lang/Runnable;J)Z" => handler_post;
    fn "postDelayed" "(Ljava/lang/Runnable;Ljava/lang/Object;J)Z" => handler_post;
    fn "removeCallbacks" "(Ljava/lang/Runnable;)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "removeCallbacksAndMessages" "(Ljava/lang/Object;)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "getLooper" "()Landroid/os/Looper;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Handler, _>(h, |h| Some(h.looper.clone()))
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &THREAD,
    &KILL_APPLICATION_HANDLER,
    &HANDLER_THREAD,
    &LOOPER,
    &HANDLER,
];
