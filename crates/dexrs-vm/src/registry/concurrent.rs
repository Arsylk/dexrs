//! `java.util.concurrent` executors, futures, latches and locks. The sandbox runs one thread at
//! a time: a task runs to its end inside the call that submits it, as `Thread.start()` and
//! `Handler.post()` do, so a future is always done and a lock is always free.

use super::builtins::make_native;
use super::support::{
    Handled, IAE, NPE, arg, int, long, lost_state, ret_bool, ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, Obj, ObjId};

const EXECUTION: &str = "Ljava/util/concurrent/ExecutionException;";
const REJECTED: &str = "Ljava/util/concurrent/RejectedExecutionException;";

/// An `ExecutorService`.
#[derive(Debug)]
pub struct Executor {
    class: &'static str,
    shutdown: bool,
}

native_object!(Executor, s => s.class);

/// A `FutureTask`.
#[derive(Debug)]
pub struct Task {
    /// The `Callable` or `Runnable` to run, until it ran.
    work: Option<EvalValue>,
    /// What `get()` returns; a `Runnable`'s fixed result until it ran.
    result: EvalValue,
    thrown: Option<EvalValue>,
    cancelled: bool,
}

native_object!(Task, _s => "Ljava/util/concurrent/FutureTask;");

impl Evaluator<'_, '_> {
    /// Runs `task` and keeps its result or exception.
    fn run_task(&mut self, h: &NativeHandle) -> EvalResult<()> {
        let Some(work) = with::<Task, _>(h, |t| t.work.take())? else {
            return Ok(());
        };
        // A `Callable` is one by its class; a lambda implements exactly one of the two.
        let callable = self.instance_of(&work, "Ljava/util/concurrent/Callable;");
        let out = if matches!(callable, Ok(true)) {
            self.java_call(&work, "call", "()Ljava/lang/Object;", &[])
        } else {
            self.java_call(&work, "run", "()V", &[])
        };
        match out {
            Ok(Some(v)) => with::<Task, _>(h, |t| t.result = v),
            Ok(None) => Ok(()),
            Err(r) if r.reason == Reason::Throws => {
                let Some(id) = self.pending_exception.take() else {
                    return Err(r);
                };
                with::<Task, _>(h, |t| t.thrown = Some(EvalValue::Ref(id)))
            }
            Err(r) => Err(r),
        }
    }

    fn new_task(&mut self, work: EvalValue, result: EvalValue) -> EvalResult<EvalValue> {
        self.object_id(&work)?;
        self.alloc_native(make_native(Task {
            work: Some(work),
            result,
            thrown: None,
            cancelled: false,
        }))
    }
}

fn task_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (waiting, result, thrown, cancelled) = with::<Task, _>(h, |t| {
        (
            t.work.is_some(),
            t.result.clone(),
            t.thrown.clone(),
            t.cancelled,
        )
    })?;
    if cancelled {
        return ev.throw_java("Ljava/util/concurrent/CancellationException;", None);
    }
    if waiting {
        return refuse(Reason::Unmodelled, "get() of a FutureTask nothing runs");
    }
    let Some(EvalValue::Ref(cause)) = thrown else {
        return Ok(Some(result));
    };
    let text = ev
        .heap
        .exception_info(cause)
        .map(|i| crate::jdk::stack::format_throwable(&i.class, i.message.as_deref()));
    let stack = ev.capture_stack();
    let id = ev.heap.alloc(Obj::Exception {
        class: EXECUTION.into(),
        message: text.map(String::into_boxed_str),
        message_known: true,
        cause: Some(cause),
        stack,
    })?;
    ev.pending_exception = Some(id);
    refuse(Reason::Throws, "ExecutionException")
}

class! {
    FUTURE_TASK = "Ljava/util/concurrent/FutureTask;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/RunnableFuture;", "Ljava/util/concurrent/ScheduledFuture;",
            "Ljava/util/concurrent/Future;", "Ljava/lang/Runnable;"];
    new "(Ljava/util/concurrent/Callable;)V" => task_init;
    new "(Ljava/lang/Runnable;Ljava/lang/Object;)V" => task_init;
    fn "run" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ev.run_task(h)?;
        void()
    };
    fn "get" "()Ljava/lang/Object;" => task_get;
    fn "get" "(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;" => task_get;
    fn "isDone" | "isCancelled" "()Z" => |ev, _, h, name, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Task, _>(h, |t| {
            t.cancelled || (name == "isDone" && t.work.is_none())
        })?)
    };
    fn "cancel" "(Z)Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Task, _>(h, |t| {
            let waiting = t.work.take().is_some();
            t.cancelled |= waiting;
            waiting
        })?)
    };
}

fn task_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let work = arg(args, 1);
    ev.object_id(&work)?;
    ev.init_native_obj(
        recv,
        make_native(Task {
            work: Some(work),
            result: arg(args, 2),
            thrown: None,
            cancelled: false,
        }),
    )
}

fn new_executor(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if desc.starts_with("(I") && int(args, 0)? < i32::from(name != "newScheduledThreadPool") {
        return ev.throw_java(IAE, None);
    }
    let class = if name.contains("Scheduled") {
        "Ljava/util/concurrent/ScheduledThreadPoolExecutor;"
    } else {
        "Ljava/util/concurrent/ThreadPoolExecutor;"
    };
    ev.alloc_native(make_native(Executor {
        class,
        shutdown: false,
    }))
    .map(Some)
}

class! {
    EXECUTORS = "Ljava/util/concurrent/Executors;" extends "Ljava/lang/Object;" implements [];
    static "newCachedThreadPool" | "newSingleThreadExecutor" | "newWorkStealingPool" "()Ljava/util/concurrent/ExecutorService;" => new_executor;
    static "newCachedThreadPool" | "newSingleThreadExecutor" "(Ljava/util/concurrent/ThreadFactory;)Ljava/util/concurrent/ExecutorService;" => new_executor;
    static "newFixedThreadPool" | "newWorkStealingPool" "(I)Ljava/util/concurrent/ExecutorService;" => new_executor;
    static "newFixedThreadPool" "(ILjava/util/concurrent/ThreadFactory;)Ljava/util/concurrent/ExecutorService;" => new_executor;
    static "newScheduledThreadPool" "(I)Ljava/util/concurrent/ScheduledExecutorService;" => new_executor;
    static "newScheduledThreadPool" "(ILjava/util/concurrent/ThreadFactory;)Ljava/util/concurrent/ScheduledExecutorService;" => new_executor;
    static "newSingleThreadScheduledExecutor" "()Ljava/util/concurrent/ScheduledExecutorService;" => new_executor;
    static "newSingleThreadScheduledExecutor" "(Ljava/util/concurrent/ThreadFactory;)Ljava/util/concurrent/ScheduledExecutorService;" => new_executor;
}

fn accepting(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    if with::<Executor, _>(h, |e| e.shutdown)? {
        return ev.throw_java(REJECTED, None);
    }
    Ok(())
}

fn submit(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    accepting(ev, h)?;
    if name.starts_with("schedule") {
        // The clock moves to when the task is due; a periodic task runs its first time.
        let delay = long(args, 2)?.max(0);
        let millis = match arg(args, args.len() - 1) {
            unit @ EvalValue::Ref(_) => unit_nanos(ev, &unit)?.saturating_mul(delay) / 1_000_000,
            _ => delay,
        };
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(millis);
        }
    }
    let result = if desc.starts_with("(Ljava/lang/Runnable;Ljava/lang/Object;)") {
        arg(args, 2)
    } else {
        EvalValue::Null
    };
    let task = ev.new_task(arg(args, 1), result)?;
    let th = ev.native_of::<Task>(&task).ok_or_else(lost_state)?;
    ev.run_task(&th)?;
    Ok(Some(task))
}

fn pool_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let scheduled = desc == "(I)V" || !desc.starts_with("(II");
    if !scheduled {
        let (core, max, keep) = (int(args, 1)?, int(args, 2)?, long(args, 3)?);
        if core < 0 || max <= 0 || max < core || keep < 0 {
            return ev.throw_java(IAE, None);
        }
    }
    let class = if scheduled {
        "Ljava/util/concurrent/ScheduledThreadPoolExecutor;"
    } else {
        "Ljava/util/concurrent/ThreadPoolExecutor;"
    };
    ev.init_native_obj(
        recv,
        make_native(Executor {
            class,
            shutdown: false,
        }),
    )
}

class! {
    THREAD_POOL_EXECUTOR = "Ljava/util/concurrent/ThreadPoolExecutor;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/ExecutorService;", "Ljava/util/concurrent/Executor;"];
    new "(IIJLjava/util/concurrent/TimeUnit;Ljava/util/concurrent/BlockingQueue;)V" => pool_init;
    new "(IIJLjava/util/concurrent/TimeUnit;Ljava/util/concurrent/BlockingQueue;Ljava/util/concurrent/ThreadFactory;)V" => pool_init;
    new "(IIJLjava/util/concurrent/TimeUnit;Ljava/util/concurrent/BlockingQueue;Ljava/util/concurrent/RejectedExecutionHandler;)V" => pool_init;
    new "(IIJLjava/util/concurrent/TimeUnit;Ljava/util/concurrent/BlockingQueue;Ljava/util/concurrent/ThreadFactory;Ljava/util/concurrent/RejectedExecutionHandler;)V" => pool_init;
    fn "execute" "(Ljava/lang/Runnable;)V" => |ev, _, h, _, _, args| {
        accepting(ev, h)?;
        let work = arg(args, 1);
        ev.object_id(&work)?;
        ev.java_call(&work, "run", "()V", &[])?;
        void()
    };
    fn "submit" "(Ljava/lang/Runnable;)Ljava/util/concurrent/Future;" => submit;
    fn "submit" "(Ljava/util/concurrent/Callable;)Ljava/util/concurrent/Future;" => submit;
    fn "submit" "(Ljava/lang/Runnable;Ljava/lang/Object;)Ljava/util/concurrent/Future;" => submit;
    fn "invokeAll" "(Ljava/util/Collection;)Ljava/util/List;" => |ev, _, h, _, _, args| {
        accepting(ev, h)?;
        let mut done = Vec::new();
        for work in ev.coll_items(&arg(args, 1))? {
            let task = ev.new_task(work, EvalValue::Null)?;
            let th = ev.native_of::<Task>(&task).ok_or_else(lost_state)?;
            ev.run_task(&th)?;
            done.push(task);
        }
        ev.new_list(done).map(Some)
    };
    fn "shutdown" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Executor, _>(h, |e| e.shutdown = true)?;
        void()
    };
    fn "shutdownNow" "()Ljava/util/List;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Executor, _>(h, |e| e.shutdown = true)?;
        ev.new_list(Vec::new()).map(Some)
    };
    fn "isShutdown" | "isTerminated" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Executor, _>(h, |e| e.shutdown)?)
    };
    fn "awaitTermination" "(JLjava/util/concurrent/TimeUnit;)Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Executor, _>(h, |e| e.shutdown)?)
    };
    fn "allowCoreThreadTimeOut" "(Z)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

class! {
    SCHEDULED_THREAD_POOL_EXECUTOR = "Ljava/util/concurrent/ScheduledThreadPoolExecutor;" extends "Ljava/util/concurrent/ThreadPoolExecutor;"
        implements ["Ljava/util/concurrent/ScheduledExecutorService;"];
    new "(I)V" => pool_init;
    new "(ILjava/util/concurrent/ThreadFactory;)V" => pool_init;
    fn "schedule" "(Ljava/lang/Runnable;JLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
    fn "schedule" "(Ljava/util/concurrent/Callable;JLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
    fn "scheduleAtFixedRate" | "scheduleWithFixedDelay" "(Ljava/lang/Runnable;JJLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
}

class! {
    LINKED_BLOCKING_QUEUE = "Ljava/util/concurrent/LinkedBlockingQueue;" extends "Ljava/util/LinkedList;"
        implements ["Ljava/util/concurrent/BlockingQueue;"];
    new "()V" => |ev, recv, _, _| {
        let kind = super::collections::Kind::List(std::collections::VecDeque::new());
        let class = "Ljava/util/concurrent/LinkedBlockingQueue;";
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(super::collections::Coll::new(class, kind)))
    };
    new "(I)V" => |ev, recv, _, _| {
        let kind = super::collections::Kind::List(std::collections::VecDeque::new());
        let class = "Ljava/util/concurrent/LinkedBlockingQueue;";
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(super::collections::Coll::new(class, kind)))
    };
}

// ---------------------------------------------------------------------------
// CountDownLatch and the locks
// ---------------------------------------------------------------------------

/// `CountDownLatch`.
#[derive(Debug)]
pub struct Latch {
    count: i64,
}

native_object!(Latch, _s => "Ljava/util/concurrent/CountDownLatch;");

class! {
    COUNT_DOWN_LATCH = "Ljava/util/concurrent/CountDownLatch;" extends "Ljava/lang/Object;" implements [];
    new "(I)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let n = int(args, 1)?;
        if n < 0 {
            return ev.throw_java(IAE, Some("count < 0"));
        }
        ev.init_native_obj(recv, make_native(Latch { count: i64::from(n) }))
    };
    fn "countDown" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Latch, _>(h, |l| l.count = (l.count - 1).max(0))?;
        void()
    };
    fn "getCount" "()J" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Latch, _>(h, |l| Some(EvalValue::I64(l.count)))
    };
    fn "await" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        if with::<Latch, _>(h, |l| l.count)? > 0 {
            // Every thread that could count down has already run.
            return refuse(Reason::Unmodelled, "CountDownLatch.await would never return");
        }
        void()
    };
    fn "await" "(JLjava/util/concurrent/TimeUnit;)Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Latch, _>(h, |l| l.count)? == 0)
    };
}

/// A lock and how often its only possible owner holds it.
#[derive(Debug)]
pub struct Lock {
    held: i32,
}

native_object!(Lock, _s => "Ljava/util/concurrent/locks/ReentrantLock;");

class! {
    REENTRANT_LOCK = "Ljava/util/concurrent/locks/ReentrantLock;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/locks/Lock;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Lock { held: 0 }))
    };
    new "(Z)V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Lock { held: 0 }))
    };
    fn "lock" | "lockInterruptibly" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Lock, _>(h, |l| l.held += 1)?;
        void()
    };
    fn "tryLock" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Lock, _>(h, |l| l.held += 1)?;
        ret_bool(true)
    };
    fn "tryLock" "(JLjava/util/concurrent/TimeUnit;)Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Lock, _>(h, |l| l.held += 1)?;
        ret_bool(true)
    };
    fn "unlock" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        if with::<Lock, _>(h, |l| l.held)? == 0 {
            return ev.throw_java("Ljava/lang/IllegalMonitorStateException;", None);
        }
        with::<Lock, _>(h, |l| l.held -= 1)?;
        void()
    };
    fn "isLocked" | "isHeldByCurrentThread" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Lock, _>(h, |l| l.held)? > 0)
    };
    fn "getHoldCount" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Lock, _>(h, |l| l.held)?)
    };
}

// ---------------------------------------------------------------------------
// TimeUnit
// ---------------------------------------------------------------------------

/// The constants of `TimeUnit`, in nanoseconds.
const UNITS: [(&str, i64); 7] = [
    ("NANOSECONDS", 1),
    ("MICROSECONDS", 1_000),
    ("MILLISECONDS", 1_000_000),
    ("SECONDS", 1_000_000_000),
    ("MINUTES", 60_000_000_000),
    ("HOURS", 3_600_000_000_000),
    ("DAYS", 86_400_000_000_000),
];

/// A `TimeUnit`, by its index in `UNITS`.
#[derive(Debug)]
pub struct Unit(usize);

native_object!(Unit, _s => "Ljava/util/concurrent/TimeUnit;",
    fn to_java_string(&self) -> Option<String> {
        UNITS.get(self.0).map(|u| u.0.to_owned())
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| o.0 == self.0))
    }
);

fn unit_nanos(ev: &mut Evaluator<'_, '_>, unit: &EvalValue) -> EvalResult<i64> {
    ev.object_id(unit)?;
    let Some(h) = ev.native_of::<Unit>(unit) else {
        return refuse(Reason::Unmodelled, "TimeUnit value");
    };
    with::<Unit, _>(&h, |u| UNITS.get(u.0).map_or(1, |u| u.1))
}

fn unit_constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let Some(i) = UNITS.iter().position(|u| u.0 == name) else {
        return refuse(Reason::Unmodelled, "TimeUnit constant");
    };
    ev.singleton(name, |ev| ev.alloc_native(make_native(Unit(i))))
}

fn unit_convert(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let own = unit_nanos(ev, &EvalValue::Ref(id))?;
    let v = long(args, 1)?;
    let (from, to) = if name == "convert" {
        let other = arg(args, 2);
        if other.is_null() {
            return ev.throw_java(NPE, None);
        }
        (unit_nanos(ev, &other)?, own)
    } else {
        let target = name.trim_start_matches("to").to_ascii_uppercase();
        let target = match target.as_str() {
            "NANOS" | "MICROS" | "MILLIS" => format!("{target}ECONDS"),
            _ => target,
        };
        let to = UNITS.iter().find(|u| u.0 == target).map_or(1, |u| u.1);
        (own, to)
    };
    // Saturates as the original does; both factors divide one another.
    Ok(Some(EvalValue::I64(if from >= to {
        v.saturating_mul(from / to)
    } else {
        v / (to / from)
    })))
}

class! {
    TIME_UNIT = "Ljava/util/concurrent/TimeUnit;" extends "Ljava/lang/Enum;" implements [];
    sget "NANOSECONDS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "MICROSECONDS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "MILLISECONDS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "SECONDS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "MINUTES" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "HOURS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    sget "DAYS" "Ljava/util/concurrent/TimeUnit;" => unit_constant;
    fn "toNanos" | "toMicros" | "toMillis" | "toSeconds" | "toMinutes" | "toHours" | "toDays" "(J)J" => unit_convert;
    fn "convert" "(JLjava/util/concurrent/TimeUnit;)J" => unit_convert;
    fn "sleep" "(J)V" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let nanos = unit_nanos(ev, &EvalValue::Ref(id))?.saturating_mul(long(args, 1)?.max(0));
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(nanos / 1_000_000);
        }
        void()
    };
    fn "name" | "toString" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<Unit, _>(h, |u| UNITS.get(u.0).map_or("", |u| u.0))?;
        ev.alloc_str(name).map(Some)
    };
    fn "ordinal" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Unit, _>(h, |u| u.0)? as i32)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &FUTURE_TASK,
    &EXECUTORS,
    &THREAD_POOL_EXECUTOR,
    &SCHEDULED_THREAD_POOL_EXECUTOR,
    &LINKED_BLOCKING_QUEUE,
    &COUNT_DOWN_LATCH,
    &REENTRANT_LOCK,
    &TIME_UNIT,
];
