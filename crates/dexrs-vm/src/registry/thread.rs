//! `Thread`, `Looper`, `Handler`, `Messenger` and `HandlerThread`. In sandbox mode these run on the
//! deterministic M:1 cooperative scheduler in `crate::sched`, with child-first scheduling on
//! `start()` and `post()` so fire-and-forget tasks finish immediately while blocking or looping
//! threads park and interleave deterministically with other Java and native threads.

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
    native_tid: Option<u32>,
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
    /// Logical Java thread id (`1` for main).
    pub(crate) fn java_id(&self) -> u64 {
        u64::try_from(self.id).unwrap_or(1)
    }

    /// Kernel thread id: the process id for the main thread, one of its own for any other.
    fn tid(&self) -> i32 {
        if let Some(tid) = self.native_tid {
            return tid as i32;
        }
        let own = if self.id == 1 { 0 } else { self.id as i32 };
        crate::device::APP_PID + own
    }
}

pub(crate) fn clear_thread_interrupt(h: &NativeHandle) -> EvalResult<()> {
    with::<Thread, _>(h, |t| t.interrupted = false)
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
    /// `mMessenger`, made when a `Messenger` first asks for it.
    messenger: Option<EvalValue>,
}

native_object!(Handler, _s => "Landroid/os/Handler;");

/// The binder of a `Handler`, `Handler$MessengerImpl`.
#[derive(Debug)]
pub struct MessengerImpl;

native_object!(MessengerImpl, _s => "Landroid/os/Handler$MessengerImpl;");

/// A `Messenger` and the binder it sends to.
#[derive(Debug)]
pub struct Messenger {
    target: EvalValue,
}

native_object!(Messenger, _s => "Landroid/os/Messenger;",
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| o.target == self.target))
    }
    fn java_hash_code(&self) -> Option<i32> {
        match self.target {
            EvalValue::Ref(id) => Some(crate::android_sandbox::sandbox_identity_hash(id)),
            _ => None,
        }
    }
);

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

    pub(crate) fn main_thread(&mut self) -> EvalResult<EvalValue> {
        self.singleton("thread:main", |ev| {
            ev.alloc_native(make_native(Thread {
                class: "Ljava/lang/Thread;",
                target: EvalValue::Null,
                name: "main".to_owned(),
                id: 1,
                native_tid: None,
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

    /// Allocates a synthetic `java.lang.Thread` representing an emulated native worker `tid`
    /// while it executes a JNI callback.
    pub(crate) fn alloc_native_worker_thread(&mut self, native_tid: u32) -> EvalResult<EvalValue> {
        let java_id = self
            .sandbox
            .as_mut()
            .ok_or_else(lost_state)?
            .sched
            .alloc_synthetic_tid();
        self.alloc_native(make_native(Thread {
            class: "Ljava/lang/Thread;",
            target: EvalValue::Null,
            name: format!("NativeThread-{native_tid}"),
            id: i64::try_from(java_id).unwrap_or(i64::MAX),
            native_tid: Some(native_tid),
            started: true,
            daemon: true,
            interrupted: false,
            priority: 5,
            loader: None,
            handler: EvalValue::Null,
            looper: None,
        }))
    }

    /// Allocates a synthetic `java.lang.Thread` for an executor pool worker task with a unique
    /// logical Java thread id so `ThreadLocal` values stay isolated per worker.
    pub(crate) fn alloc_pool_worker_thread(&mut self, java_id: u64) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(Thread {
            class: "Ljava/lang/Thread;",
            target: EvalValue::Null,
            name: format!("pool-thread-{java_id}"),
            id: i64::try_from(java_id).unwrap_or(i64::MAX),
            native_tid: None,
            started: true,
            daemon: true,
            interrupted: false,
            priority: 5,
            loader: None,
            handler: EvalValue::Null,
            looper: None,
        }))
    }

    /// Delivers an uncaught exception from worker thread `t` to its `UncaughtExceptionHandler`
    /// or the process default handler.
    pub(crate) fn deliver_uncaught_exception(
        &mut self,
        t: &EvalValue,
        exc: ObjId,
    ) -> EvalResult<()> {
        let own = match self.native_of::<Thread>(t) {
            Some(h) => with::<Thread, _>(&h, |th| th.handler.clone())?,
            None => EvalValue::Null,
        };
        let handler = if own.is_null() {
            self.sandbox
                .as_ref()
                .and_then(|sb| sb.android.singletons.get("thread:handler").cloned())
                .filter(|v| self.native_of::<KillHandler>(v).is_none())
                .unwrap_or(EvalValue::Null)
        } else {
            own
        };
        if handler.is_null() {
            return Ok(());
        }
        let args = [t.clone(), EvalValue::Ref(exc)];
        let desc = "(Ljava/lang/Thread;Ljava/lang/Throwable;)V";
        self.java_call(&handler, "uncaughtException", desc, &args)
            .map(|_| ())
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
            native_tid: None,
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
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    match name {
        "start" => {
            if with::<Thread, _>(h, |t| std::mem::replace(&mut t.started, true))? {
                return ev.throw_java("Ljava/lang/IllegalThreadStateException;", None);
            }
            if ev.allow_trampoline {
                let (tid, daemon) = with::<Thread, _>(h, |t| (t.java_id(), t.daemon))?;
                if let Some(sb) = &mut ev.sandbox {
                    let mut jt = crate::sched::JavaThread::new(tid, this.clone(), false, daemon);
                    jt.pending_entry = Some(crate::sched::ThreadEntry::Call {
                        receiver: this,
                        method_name: "run",
                        desc: "()V",
                    });
                    sb.sched.threads.insert(tid, jt);
                }
                ev.coop_signal = Some(crate::sched::CoopSignal::SpawnAndYield {
                    child_tid: tid,
                    caller_ret: None,
                });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
            ev.run_thread(&this, h)?;
            void()
        }
        "run" => {
            let target = with::<Thread, _>(h, |t| t.target.clone())?;
            if !target.is_null() {
                if ev.allow_trampoline {
                    if let Some(cls) = ev.heap.runtime_desc(&target) {
                        ev.dispatch_member(&cls, "run", "()V", false, &[target])?;
                        return void();
                    }
                }
                ev.java_call(&target, "run", "()V", &[])?;
            }
            void()
        }
        "join" => {
            let timeout_ms = match desc {
                "(J)V" => {
                    let ms = long(args, 1)?;
                    if ms < 0 {
                        return ev.throw_java(IAE, Some("timeout value is negative"));
                    }
                    ms
                }
                "(JI)V" => {
                    let ms = long(args, 1)?;
                    let ns = int(args, 2)?;
                    if ms < 0 || !(0..=999_999).contains(&ns) {
                        return ev.throw_java(IAE, Some("timeout value out of range"));
                    }
                    ms.saturating_add(i64::from(ns > 0))
                }
                _ => 0,
            };
            let target_tid = with::<Thread, _>(h, |t| t.java_id())?;
            let alive = ev
                .sandbox
                .as_ref()
                .is_some_and(|sb| sb.sched.is_thread_alive(target_tid));
            if alive {
                if !ev.allow_trampoline {
                    return refuse(Reason::Unmodelled, "Thread.join inside native callback");
                }
                let deadline_ms =
                    (timeout_ms > 0).then(|| ev.sandbox_now_ms().saturating_add(timeout_ms));
                ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                    reason: crate::sched::WaitReason::Join {
                        target_tid,
                        deadline_ms,
                    },
                    retry_inst: false,
                });
                return Err(crate::refusal::Refusal::coop_trampoline());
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
        "isAlive" => {
            let tid = with::<Thread, _>(h, |t| t.java_id())?;
            let alive = ev
                .sandbox
                .as_ref()
                .is_some_and(|sb| sb.sched.is_thread_alive(tid));
            let current = ev.current_thread()? == this;
            ret_bool(alive || current || ev.main_thread()? == this)
        }
        "interrupt" => {
            let tid = with::<Thread, _>(h, |t| {
                t.interrupted = true;
                t.java_id()
            })?;
            if let Some(sb) = &mut ev.sandbox {
                sb.sched.interrupt_thread(tid);
            }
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
        _ => {
            if ev.allow_trampoline
                && ev
                    .sandbox
                    .as_ref()
                    .is_some_and(|sb| sb.sched.has_other_runnable())
            {
                ev.coop_signal = Some(crate::sched::CoopSignal::Yield);
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
            void()
        }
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
    // Prepares its looper and enters the cooperative Looper message pump.
    fn "run" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let looper = ev.alloc_native(make_native(Looper {
            thread: EvalValue::Ref(id),
        }))?;
        let looper_id = match looper {
            EvalValue::Ref(lid) => Some(lid),
            _ => None,
        };
        with::<Thread, _>(h, |t| t.looper = Some(looper))?;
        ev.java_call(&EvalValue::Ref(id), "onLooperPrepared", "()V", &[])?;
        if ev.allow_trampoline {
            if let Some(lid) = looper_id {
                ev.coop_signal = Some(crate::sched::CoopSignal::EnterLooperLoop { looper: lid });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
        }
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
        let looper = with::<Thread, _>(h, |t| t.looper.clone())?;
        let had = looper.is_some();
        if let Some(EvalValue::Ref(lid)) = looper {
            let now = ev.sandbox_now_ms();
            if let Some(sb) = &mut ev.sandbox {
                sb.sched.looper_queues.entry(lid).or_default().quit = true;
                sb.sched.wake_looper(lid, now);
            }
        }
        ret_bool(had)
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
        if ev.allow_trampoline {
            let t = ev.current_thread()?;
            if let EvalValue::Ref(lid) = ev.looper_of(&t)? {
                ev.coop_signal = Some(crate::sched::CoopSignal::EnterLooperLoop { looper: lid });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
        }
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
    fn "quit" | "quitSafely" "()V" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        let now = ev.sandbox_now_ms();
        if let Some(sb) = &mut ev.sandbox {
            sb.sched.looper_queues.entry(id).or_default().quit = true;
            sb.sched.wake_looper(id, now);
        }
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
    ev.init_native_obj(
        recv,
        make_native(Handler {
            looper,
            messenger: None,
        }),
    )
}

fn handler_async(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let looper = handler_looper(ev, desc, args, 0)?;
    ev.alloc_native(make_native(Handler {
        looper,
        messenger: None,
    }))
    .map(Some)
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
    let delay = if name == "postDelayed" {
        long(args, args.len() - 1)?.max(0)
    } else if name == "postAtTime" {
        let target_up = long(args, args.len() - 1)?;
        let now_up = ev.sandbox.as_ref().map_or(0, |sb| sb.clock.uptime_ms());
        target_up.saturating_sub(now_up).max(0)
    } else {
        0
    };
    let looper = with::<Handler, _>(h, |h| h.looper.clone())?;
    let now_ms = ev.sandbox_now_ms();

    // If the target Looper has a live thread parked in Looper.loop(), enqueue directly onto it.
    if let EvalValue::Ref(lid) = looper {
        let looping_tid = ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.sched.looper_queues.get(&lid))
            .and_then(|q| q.looping_tid);
        if let Some(ltid) = looping_tid {
            let msg = crate::sched::LooperMessage {
                runnable: work,
                due_ms: now_ms.saturating_add(delay),
            };
            let woken = if let Some(sb) = &mut ev.sandbox {
                let q = sb.sched.looper_queues.entry(lid).or_default();
                if q.quit {
                    return ret_bool(false);
                }
                if name == "postAtFrontOfQueue" {
                    q.messages.push_front(msg);
                } else {
                    q.messages.push_back(msg);
                }
                sb.sched.wake_looper(lid, now_ms)
            } else {
                None
            };
            if delay == 0 && ev.allow_trampoline && woken.is_some() && ltid != ev.current_java_tid()
            {
                ev.coop_signal = Some(crate::sched::CoopSignal::SpawnAndYield {
                    child_tid: ltid,
                    caller_ret: Some(EvalValue::I32(1)),
                });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
            return ret_bool(true);
        }
    }

    // Main looper (or a looper whose thread is not running Looper.loop()): run on that looper's
    // thread. When cooperative trampoline is active, run via a child-first task so blocking waits
    // inside posted Runnables can park and interleave with native/Java threads.
    let thread = match ev.native_of::<Looper>(&looper) {
        Some(l) => Some(with::<Looper, _>(&l, |l| l.thread.clone())?),
        None => None,
    };
    let main = ev.main_thread()?;
    if ev.allow_trampoline {
        let task_thread = thread.clone().unwrap_or_else(|| main.clone());
        let park_delay = delay > 0 && ev.should_park_java_sleep();
        if delay > 0 && !park_delay {
            if let Some(sb) = &mut ev.sandbox {
                sb.advance_clock_ms(delay);
            }
        }
        let child_tid = if let Some(sb) = &mut ev.sandbox {
            let tid = sb.sched.alloc_synthetic_tid();
            let mut jt = crate::sched::JavaThread::new(tid, task_thread, false, true);
            jt.pending_entry = Some(crate::sched::ThreadEntry::Call {
                receiver: work,
                method_name: "run",
                desc: "()V",
            });
            if park_delay {
                jt.state =
                    crate::sched::JavaThreadState::Blocked(crate::sched::WaitReason::Sleep {
                        wake_ms: now_ms.saturating_add(delay),
                    });
                sb.sched.threads.insert(tid, jt);
                return ret_bool(true);
            }
            sb.sched.threads.insert(tid, jt);
            tid
        } else {
            return ret_bool(true);
        };
        ev.coop_signal = Some(crate::sched::CoopSignal::SpawnAndYield {
            child_tid,
            caller_ret: Some(EvalValue::I32(1)),
        });
        return Err(crate::refusal::Refusal::coop_trampoline());
    }

    if delay > 0 {
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(delay);
        }
    }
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

class! {
    MESSENGER_IMPL = "Landroid/os/Handler$MessengerImpl;" extends "Landroid/os/Binder;" implements ["Landroid/os/IMessenger;"];
}

class! {
    MESSENGER = "Landroid/os/Messenger;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "(Landroid/os/Handler;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let handler = arg(args, 1);
        ev.object_id(&handler)?;
        let h = ev.native_of::<Handler>(&handler).ok_or_else(lost_state)?;
        let kept = with::<Handler, _>(&h, |h| h.messenger.clone())?;
        let target = if let Some(kept) = kept {
            kept
        } else {
            let made = ev.alloc_native(make_native(MessengerImpl))?;
            with::<Handler, _>(&h, |h| h.messenger = Some(made.clone()))?;
            made
        };
        ev.init_native_obj(recv, make_native(Messenger { target }))
    };
    new "(Landroid/os/IBinder;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Messenger { target: arg(args, 1) }))
    };
    fn "getBinder" "()Landroid/os/IBinder;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let target = with::<Messenger, _>(h, |m| m.target.clone())?;
        ev.object_id(&target)?;
        Ok(Some(target))
    };
    fn "send" "(Landroid/os/Message;)V" => |_, _, _, _, _, _| {
        // There is no model of `Message`.
        refuse(Reason::Unmodelled, "Messenger.send")
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &THREAD,
    &KILL_APPLICATION_HANDLER,
    &HANDLER_THREAD,
    &LOOPER,
    &HANDLER,
    &MESSENGER_IMPL,
    &MESSENGER,
];
