//! Cooperative executors, futures, queues, latches and locks. Contended
//! operations suspend the calling guest thread until a wakeup or deadline.

use super::builtins::{make_native, same_reference};
use super::support::{
    Handled, IAE, NPE, arg, int, long, lost_state, ret_bool, ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

const EXECUTION: &str = "Ljava/util/concurrent/ExecutionException;";
const REJECTED: &str = "Ljava/util/concurrent/RejectedExecutionException;";

/// An `ExecutorService`.
#[derive(Debug)]
pub struct Executor {
    class: &'static str,
    shutdown: bool,
    /// `allowCoreThreadTimeOut`.
    core_timeout: bool,
}

native_object!(Executor, s => s.class);

/// A `FutureTask`.
#[derive(Debug)]
pub struct Task {
    /// The `Callable` or `Runnable` to run, until it starts.
    work: Option<EvalValue>,
    /// `true` while an executor worker thread is cooperatively executing this task.
    in_progress: bool,
    /// What `get()` returns; a `Runnable`'s fixed result until it ran.
    result: EvalValue,
    thrown: Option<EvalValue>,
    cancelled: bool,
}

native_object!(Task, _s => "Ljava/util/concurrent/FutureTask;");

pub(crate) fn take_future_work(h: &NativeHandle) -> EvalResult<Option<EvalValue>> {
    with::<Task, _>(h, |t| {
        if t.cancelled {
            return None;
        }
        let w = t.work.take();
        if w.is_some() {
            t.in_progress = true;
        }
        w
    })
}

pub(crate) fn complete_future_ok(
    h: &NativeHandle,
    val: Option<EvalValue>,
) -> EvalResult<EvalValue> {
    with::<Task, _>(h, |t| {
        t.in_progress = false;
        if let Some(v) = val {
            t.result = v;
        }
        t.result.clone()
    })
}

pub(crate) fn complete_future_throw(h: &NativeHandle, exc_id: ObjId) -> EvalResult<()> {
    with::<Task, _>(h, |t| {
        t.in_progress = false;
        t.thrown = Some(EvalValue::Ref(exc_id));
    })
}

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
            in_progress: false,
            result,
            thrown: None,
            cancelled: false,
        }))
    }
}

fn task_get(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (waiting, in_progress, result, thrown, cancelled) = with::<Task, _>(h, |t| {
        (
            t.work.is_some(),
            t.in_progress,
            t.result.clone(),
            t.thrown.clone(),
            t.cancelled,
        )
    })?;
    if cancelled {
        return ev.throw_java("Ljava/util/concurrent/CancellationException;", None);
    }
    if in_progress || waiting {
        if ev.allow_trampoline && in_progress {
            let timed = desc.starts_with("(J");
            let deadline_ms = if timed {
                let d = long(args, 1)?.max(0);
                let millis = match arg(args, 2) {
                    u @ EvalValue::Ref(_) => unit_nanos(ev, &u)?.saturating_mul(d) / 1_000_000,
                    _ => d,
                };
                Some(ev.sandbox_now_ms().saturating_add(millis))
            } else {
                None
            };
            ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                reason: crate::sched::WaitReason::FutureGet {
                    task: id,
                    timed,
                    deadline_ms,
                },
                retry_inst: false,
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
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
            t.cancelled || (name == "isDone" && t.work.is_none() && !t.in_progress)
        })?)
    };
    fn "cancel" "(Z)Z" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let did = with::<Task, _>(h, |t| {
            let waiting = t.work.take().is_some() || t.in_progress;
            t.in_progress = false;
            t.cancelled |= waiting;
            waiting
        })?;
        if did {
            if let Some(sb) = &mut ev.sandbox {
                sb.sched
                    .wake_future(id, &crate::sched::ResumeOutcome::ThrowCancellation);
            }
        }
        ret_bool(did)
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
            in_progress: false,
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
        core_timeout: false,
    }))
    .map(Some)
}

/// `Executors.defaultThreadFactory()`: how many threads it made.
#[derive(Debug)]
pub struct Factory(u32);

native_object!(Factory, _s => "Ljava/util/concurrent/Executors$DefaultThreadFactory;");

class! {
    DEFAULT_THREAD_FACTORY = "Ljava/util/concurrent/Executors$DefaultThreadFactory;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/ThreadFactory;"];
    fn "newThread" "(Ljava/lang/Runnable;)Ljava/lang/Thread;" => |ev, _, h, _, _, args| {
        let n = with::<Factory, _>(h, |f| {
            f.0 += 1;
            f.0
        })?;
        let name = ev.alloc_str(&format!("pool-1-thread-{n}"))?;
        ev.java_new("Ljava/lang/Thread;", "(Ljava/lang/Runnable;Ljava/lang/String;)V", &[arg(args, 1), name])
            .map(Some)
    };
}

/// The executor itself: only a cast could tell it from the wrapper.
fn unconfigurable(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let executor = arg(args, 0);
    ev.object_id(&executor)?;
    Ok(Some(executor))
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
    static "defaultThreadFactory" | "privilegedThreadFactory" "()Ljava/util/concurrent/ThreadFactory;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Factory(0))).map(Some)
    };
    static "unconfigurableExecutorService" "(Ljava/util/concurrent/ExecutorService;)Ljava/util/concurrent/ExecutorService;" => unconfigurable;
    static "unconfigurableScheduledExecutorService" "(Ljava/util/concurrent/ScheduledExecutorService;)Ljava/util/concurrent/ScheduledExecutorService;" => unconfigurable;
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
    let delay_ms = if name.starts_with("schedule") {
        let delay = long(args, 2)?.max(0);
        match arg(args, args.len() - 1) {
            unit @ EvalValue::Ref(_) => unit_nanos(ev, &unit)?.saturating_mul(delay) / 1_000_000,
            _ => delay,
        }
    } else {
        0
    };
    let result = if desc.starts_with("(Ljava/lang/Runnable;Ljava/lang/Object;)") {
        arg(args, 2)
    } else {
        EvalValue::Null
    };
    let task = ev.new_task(arg(args, 1), result)?;
    let th = ev.native_of::<Task>(&task).ok_or_else(lost_state)?;
    if ev.allow_trampoline {
        if let EvalValue::Ref(task_obj) = task {
            with::<Task, _>(&th, |t| t.in_progress = true)?;
            let now_ms = ev.sandbox_now_ms();
            let park_delay = delay_ms > 0 && ev.should_park_java_sleep();
            let Some(tid) = ev.sandbox.as_mut().map(|sb| sb.sched.alloc_synthetic_tid()) else {
                return Ok(Some(task));
            };
            let worker_obj = ev.alloc_pool_worker_thread(tid)?;
            if let Some(sb) = &mut ev.sandbox {
                let mut jt = crate::sched::JavaThread::new(tid, worker_obj, false, true);
                jt.pending_entry = Some(crate::sched::ThreadEntry::FutureTask {
                    task_obj,
                    task_handle: th,
                });
                if delay_ms > 0 {
                    if park_delay {
                        jt.state = crate::sched::JavaThreadState::Blocked(
                            crate::sched::WaitReason::Sleep {
                                wake_ms: now_ms.saturating_add(delay_ms),
                            },
                        );
                        sb.sched.threads.insert(tid, jt);
                        return Ok(Some(task));
                    }
                    sb.advance_clock_ms(delay_ms);
                }
                sb.sched.threads.insert(tid, jt);
            } else {
                return Ok(Some(task));
            }
            ev.coop_signal = Some(crate::sched::CoopSignal::SpawnAndYield {
                child_tid: tid,
                caller_ret: Some(task),
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
    }
    if delay_ms > 0 {
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(delay_ms);
        }
    }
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
            core_timeout: false,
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
        if ev.allow_trampoline {
            let Some(tid) = ev
                .sandbox
                .as_mut()
                .map(|sb| sb.sched.alloc_synthetic_tid())
            else {
                return void();
            };
            let worker_obj = ev.alloc_pool_worker_thread(tid)?;
            if let Some(sb) = &mut ev.sandbox {
                let mut jt = crate::sched::JavaThread::new(tid, worker_obj, false, true);
                jt.pending_entry = Some(crate::sched::ThreadEntry::Call(
                    crate::sched::VirtualCall::run(work),
                ));
                sb.sched.threads.insert(tid, jt);
            } else {
                return void();
            }
            ev.coop_signal = Some(crate::sched::CoopSignal::SpawnAndYield {
                child_tid: tid,
                caller_ret: None,
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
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
    fn "allowCoreThreadTimeOut" "(Z)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let on = int(args, 1)? != 0;
        with::<Executor, _>(h, |e| e.core_timeout = on)?;
        void()
    };
    // No worker outlives its task here, so the time itself has no effect.
    fn "setKeepAliveTime" "(JLjava/util/concurrent/TimeUnit;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let time = long(args, 1)?;
        if time < 0 {
            return ev.throw_java(IAE, None);
        }
        if time == 0 && with::<Executor, _>(h, |e| e.core_timeout)? {
            let msg = "Core threads must have nonzero keep alive times";
            return ev.throw_java(IAE, Some(msg));
        }
        ev.object_id(&arg(args, 2))?;
        void()
    };
}

class! {
    SCHEDULED_THREAD_POOL_EXECUTOR = "Ljava/util/concurrent/ScheduledThreadPoolExecutor;" extends "Ljava/util/concurrent/ThreadPoolExecutor;"
        implements ["Ljava/util/concurrent/ScheduledExecutorService;"];
    new "(I)V" => pool_init;
    new "(ILjava/util/concurrent/ThreadFactory;)V" => pool_init;
    fn "setRemoveOnCancelPolicy" | "setExecuteExistingDelayedTasksAfterShutdownPolicy"
        | "setContinueExistingPeriodicTasksAfterShutdownPolicy" "(Z)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "schedule" "(Ljava/lang/Runnable;JLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
    fn "schedule" "(Ljava/util/concurrent/Callable;JLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
    fn "scheduleAtFixedRate" | "scheduleWithFixedDelay" "(Ljava/lang/Runnable;JJLjava/util/concurrent/TimeUnit;)Ljava/util/concurrent/ScheduledFuture;" => submit;
}

/// Cooperative `LinkedBlockingQueue` backed by a `VecDeque` with bounded/unbounded capacity.
#[derive(Debug)]
pub struct BlockingQueueObj {
    class: &'static str,
    items: std::collections::VecDeque<EvalValue>,
    capacity: usize,
}

native_object!(BlockingQueueObj, s => s.class);

fn bq_offer_item(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    item: EvalValue,
    timed: bool,
    deadline_ms: Option<i64>,
    block_if_full: bool,
) -> Handled {
    if item.is_null() {
        return ev.throw_java(NPE, None);
    }
    // Fast path: deliver directly to a parked `take()` / `poll()` waiter!
    let leftover = if let Some(sb) = &mut ev.sandbox {
        sb.sched.try_wake_queue_take(id, item)
    } else {
        Some(item)
    };
    let Some(item) = leftover else {
        return if block_if_full && !timed {
            void()
        } else {
            ret_bool(true)
        };
    };
    let has_room = with::<BlockingQueueObj, _>(h, |q| {
        if q.items.len() < q.capacity {
            q.items.push_back(item.clone());
            true
        } else {
            false
        }
    })?;
    if has_room {
        return if block_if_full && !timed {
            void()
        } else {
            ret_bool(true)
        };
    }
    if block_if_full && ev.allow_trampoline {
        ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
            reason: crate::sched::WaitReason::QueuePut {
                queue: id,
                item,
                timed,
                deadline_ms,
            },
            retry_inst: false,
        });
        return Err(crate::refusal::Refusal::coop_trampoline());
    }
    if block_if_full && !timed {
        return refuse(Reason::Unmodelled, "BlockingQueue.put on full queue");
    }
    ret_bool(false)
}

fn bq_take_item(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    timed: bool,
    deadline_ms: Option<i64>,
    block_if_empty: bool,
) -> Handled {
    let popped = with::<BlockingQueueObj, _>(h, |q| q.items.pop_front())?;
    if let Some(val) = popped {
        if let Some(put_item) = ev
            .sandbox
            .as_mut()
            .and_then(|sb| sb.sched.pop_queue_put_waiter(id))
        {
            with::<BlockingQueueObj, _>(h, |q| q.items.push_back(put_item))?;
        }
        return Ok(Some(val));
    }
    if block_if_empty && ev.allow_trampoline {
        ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
            reason: crate::sched::WaitReason::QueueTake {
                queue: id,
                timed,
                deadline_ms,
            },
            retry_inst: false,
        });
        return Err(crate::refusal::Refusal::coop_trampoline());
    }
    if block_if_empty && !timed {
        return refuse(Reason::Unmodelled, "BlockingQueue.take on empty queue");
    }
    Ok(Some(EvalValue::Null))
}

fn queue_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
) -> EvalResult<()> {
    ev.charge(1)?;
    let capacity = if desc.starts_with("(I") {
        let n = int(args, 1)?;
        if n <= 0 {
            return ev.throw_java(IAE, None);
        }
        n as usize
    } else if class == SYNCHRONOUS_QUEUE.desc {
        // It holds nothing: an offer succeeds only if a thread waits to take.
        0
    } else {
        i32::MAX as usize
    };
    let items = std::collections::VecDeque::new();
    ev.init_native_obj(
        recv,
        make_native(BlockingQueueObj {
            class,
            items,
            capacity,
        }),
    )
}

/// A class with the members of `LinkedBlockingQueue`; those of a deque's ends are not there.
const fn queue_class(
    desc: &'static str,
    interfaces: &'static [&'static str],
    ctors: &'static [super::CtorDef],
) -> ClassDef {
    ClassDef {
        desc,
        superclass: Some("Ljava/util/AbstractQueue;"),
        interfaces,
        constructible: true,
        static_fields: &[],
        instance_fields: &[],
        ctors,
        static_methods: &[],
        instance_methods: LINKED_BLOCKING_QUEUE.instance_methods,
    }
}

static ARRAY_BLOCKING_QUEUE: ClassDef = queue_class(
    "Ljava/util/concurrent/ArrayBlockingQueue;",
    &["Ljava/util/concurrent/BlockingQueue;"],
    &[
        super::CtorDef {
            desc: "(I)V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, ARRAY_BLOCKING_QUEUE.desc),
        },
        super::CtorDef {
            desc: "(IZ)V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, ARRAY_BLOCKING_QUEUE.desc),
        },
    ],
);

static LINKED_BLOCKING_DEQUE: ClassDef = queue_class(
    "Ljava/util/concurrent/LinkedBlockingDeque;",
    &[
        "Ljava/util/concurrent/BlockingDeque;",
        "Ljava/util/concurrent/BlockingQueue;",
        "Ljava/util/Deque;",
    ],
    &[
        super::CtorDef {
            desc: "()V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, LINKED_BLOCKING_DEQUE.desc),
        },
        super::CtorDef {
            desc: "(I)V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, LINKED_BLOCKING_DEQUE.desc),
        },
    ],
);

static SYNCHRONOUS_QUEUE: ClassDef = queue_class(
    "Ljava/util/concurrent/SynchronousQueue;",
    &["Ljava/util/concurrent/BlockingQueue;"],
    &[
        super::CtorDef {
            desc: "()V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, SYNCHRONOUS_QUEUE.desc),
        },
        super::CtorDef {
            desc: "(Z)V",
            handler: |ev, recv, d, a| queue_init(ev, recv, d, a, SYNCHRONOUS_QUEUE.desc),
        },
    ],
);

class! {
    LINKED_BLOCKING_QUEUE = "Ljava/util/concurrent/LinkedBlockingQueue;" extends "Ljava/util/AbstractQueue;"
        implements ["Ljava/util/concurrent/BlockingQueue;", "Ljava/util/Queue;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"];
    new "()V" => |ev, recv, d, a| queue_init(ev, recv, d, a, LINKED_BLOCKING_QUEUE.desc);
    new "(I)V" => |ev, recv, d, a| queue_init(ev, recv, d, a, LINKED_BLOCKING_QUEUE.desc);
    fn "put" "(Ljava/lang/Object;)V" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        bq_offer_item(ev, id, h, arg(args, 1), false, None, true)
    };
    fn "offer" "(Ljava/lang/Object;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        bq_offer_item(ev, id, h, arg(args, 1), false, None, false)
    };
    fn "offer" "(Ljava/lang/Object;JLjava/util/concurrent/TimeUnit;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let d = long(args, 2)?.max(0);
        let millis = match arg(args, 3) {
            u @ EvalValue::Ref(_) => unit_nanos(ev, &u)?.saturating_mul(d) / 1_000_000,
            _ => d,
        };
        let dl = (millis > 0).then(|| ev.sandbox_now_ms().saturating_add(millis));
        bq_offer_item(ev, id, h, arg(args, 1), true, dl, millis > 0)
    };
    fn "add" "(Ljava/lang/Object;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let res = bq_offer_item(ev, id, h, arg(args, 1), false, None, false)?;
        if matches!(res, Some(EvalValue::I32(1))) {
            ret_bool(true)
        } else {
            ev.throw_java("Ljava/lang/IllegalStateException;", Some("Queue full"))
        }
    };
    fn "take" "()Ljava/lang/Object;" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        bq_take_item(ev, id, h, false, None, true)
    };
    fn "poll" "()Ljava/lang/Object;" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        bq_take_item(ev, id, h, false, None, false)
    };
    fn "poll" "(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let d = long(args, 1)?.max(0);
        let millis = match arg(args, 2) {
            u @ EvalValue::Ref(_) => unit_nanos(ev, &u)?.saturating_mul(d) / 1_000_000,
            _ => d,
        };
        let dl = (millis > 0).then(|| ev.sandbox_now_ms().saturating_add(millis));
        bq_take_item(ev, id, h, true, dl, millis > 0)
    };
    fn "peek" "()Ljava/lang/Object;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        Ok(Some(with::<BlockingQueueObj, _>(h, |q| {
            q.items.front().cloned().unwrap_or(EvalValue::Null)
        })?))
    };
    fn "size" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<BlockingQueueObj, _>(h, |q| q.items.len() as i32)?)
    };
    fn "isEmpty" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<BlockingQueueObj, _>(h, |q| q.items.is_empty())?)
    };
    fn "remainingCapacity" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<BlockingQueueObj, _>(h, |q| {
            q.capacity.saturating_sub(q.items.len()).min(i32::MAX as usize) as i32
        })?)
    };
    fn "clear" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<BlockingQueueObj, _>(h, |q| q.items.clear())?;
        void()
    };
    fn "iterator" "()Ljava/util/Iterator;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let snapshot: Vec<EvalValue> = with::<BlockingQueueObj, _>(h, |q| q.items.iter().cloned().collect())?;
        let list = ev.new_list(snapshot)?;
        ev.java_call(&list, "iterator", "()Ljava/util/Iterator;", &[])
    };
    fn "toArray" "()[Ljava/lang/Object;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let snapshot: Vec<EvalValue> = with::<BlockingQueueObj, _>(h, |q| q.items.iter().cloned().collect())?;
        let list = ev.new_list(snapshot)?;
        ev.java_call(&list, "toArray", "()[Ljava/lang/Object;", &[])
    };
    fn "contains" "(Ljava/lang/Object;)Z" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let target = arg(args, 1);
        if target.is_null() {
            return ret_bool(false);
        }
        let snapshot: Vec<EvalValue> = with::<BlockingQueueObj, _>(h, |q| q.items.iter().cloned().collect())?;
        for item in snapshot {
            if ev.java_equals(&item, &target)? {
                return ret_bool(true);
            }
        }
        ret_bool(false)
    };
    fn "remove" "(Ljava/lang/Object;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let target = arg(args, 1);
        if target.is_null() {
            return ret_bool(false);
        }
        let snapshot: Vec<EvalValue> = with::<BlockingQueueObj, _>(h, |q| q.items.iter().cloned().collect())?;
        let mut found = None;
        for (i, item) in snapshot.iter().enumerate() {
            if ev.java_equals(item, &target)? {
                found = Some(i);
                break;
            }
        }
        let Some(idx) = found else {
            return ret_bool(false);
        };
        let removed = with::<BlockingQueueObj, _>(h, |q| q.items.remove(idx).is_some())?;
        if removed {
            if let Some(put_item) = ev
                .sandbox
                .as_mut()
                .and_then(|sb| sb.sched.pop_queue_put_waiter(id))
            {
                with::<BlockingQueueObj, _>(h, |q| q.items.push_back(put_item))?;
            }
        }
        ret_bool(removed)
    };
    fn "addAll" "(Ljava/util/Collection;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let items = ev.coll_items(&arg(args, 1))?;
        let mut changed = false;
        for item in items {
            let res = bq_offer_item(ev, id, h, item, false, None, false)?;
            if matches!(res, Some(EvalValue::I32(1))) {
                changed = true;
            } else {
                return ev.throw_java("Ljava/lang/IllegalStateException;", Some("Queue full"));
            }
        }
        ret_bool(changed)
    };
    fn "drainTo" "(Ljava/util/Collection;)I" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let dst = arg(args, 1);
        ev.object_id(&dst)?;
        let mut drained = Vec::new();
        with::<BlockingQueueObj, _>(h, |q| {
            while let Some(v) = q.items.pop_front() {
                drained.push(v);
            }
        })?;
        let n = drained.len();
        for item in drained {
            ev.java_call(&dst, "add", "(Ljava/lang/Object;)Z", &[item])?;
            if let Some(put_item) = ev
                .sandbox
                .as_mut()
                .and_then(|sb| sb.sched.pop_queue_put_waiter(id))
            {
                with::<BlockingQueueObj, _>(h, |q| q.items.push_back(put_item))?;
            }
        }
        ret_int(n as i32)
    };
}

// ---------------------------------------------------------------------------
// AtomicMarkableReference
// ---------------------------------------------------------------------------

/// `AtomicMarkableReference`.
#[derive(Debug)]
pub struct Markable {
    value: EvalValue,
    mark: bool,
}

native_object!(Markable, _s => "Ljava/util/concurrent/atomic/AtomicMarkableReference;");

class! {
    ATOMIC_MARKABLE_REFERENCE = "Ljava/util/concurrent/atomic/AtomicMarkableReference;" extends "Ljava/lang/Object;" implements [];
    new "(Ljava/lang/Object;Z)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let (value, mark) = (arg(args, 1), int(args, 2)? != 0);
        ev.init_native_obj(recv, make_native(Markable { value, mark }))
    };
    fn "getReference" "()Ljava/lang/Object;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Markable, _>(h, |m| Some(m.value.clone()))
    };
    fn "isMarked" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Markable, _>(h, |m| m.mark)?)
    };
    fn "get" "([Z)Ljava/lang/Object;" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let holder = arg(args, 1);
        if ev.array_len(&holder)? == 0 {
            return ev.throw_java("Ljava/lang/ArrayIndexOutOfBoundsException;", None);
        }
        let (value, mark) = with::<Markable, _>(h, |m| (m.value.clone(), m.mark))?;
        match &mut ev.heap.array_mut(&holder)?.data {
            ArrData::Z(marks) => {
                if let Some(slot) = marks.first_mut() {
                    *slot = mark;
                }
            }
            _ => return refuse(Reason::Unmodelled, "expected boolean[]"),
        }
        Ok(Some(value))
    };
    fn "set" "(Ljava/lang/Object;Z)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let (value, mark) = (arg(args, 1), int(args, 2)? != 0);
        with::<Markable, _>(h, |m| *m = Markable { value, mark })?;
        void()
    };
    fn "compareAndSet" | "weakCompareAndSet" "(Ljava/lang/Object;Ljava/lang/Object;ZZ)Z" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let (expected, value) = (arg(args, 1), arg(args, 2));
        let (expected_mark, mark) = (int(args, 3)? != 0, int(args, 4)? != 0);
        ret_bool(with::<Markable, _>(h, |m| {
            let same = m.mark == expected_mark && same_reference(&m.value, &expected);
            if same {
                *m = Markable { value, mark };
            }
            same
        })?)
    };
    fn "attemptMark" "(Ljava/lang/Object;Z)Z" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let (expected, mark) = (arg(args, 1), int(args, 2)? != 0);
        ret_bool(with::<Markable, _>(h, |m| {
            let same = same_reference(&m.value, &expected);
            if same {
                m.mark = mark;
            }
            same
        })?)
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
    fn "countDown" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let reached_zero = with::<Latch, _>(h, |l| {
            if l.count > 0 {
                l.count -= 1;
                l.count == 0
            } else {
                false
            }
        })?;
        if reached_zero {
            if let Some(sb) = &mut ev.sandbox {
                sb.sched.wake_latch(id);
            }
        }
        void()
    };
    fn "getCount" "()J" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Latch, _>(h, |l| Some(EvalValue::I64(l.count)))
    };
    fn "await" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        if with::<Latch, _>(h, |l| l.count)? > 0 {
            if ev.allow_trampoline {
                ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                    reason: crate::sched::WaitReason::Latch {
                        latch: id,
                        timed: false,
                        deadline_ms: None,
                    },
                    retry_inst: false,
                });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
            return refuse(Reason::Unmodelled, "CountDownLatch.await would never return");
        }
        void()
    };
    fn "await" "(JLjava/util/concurrent/TimeUnit;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        if with::<Latch, _>(h, |l| l.count)? == 0 {
            return ret_bool(true);
        }
        let d = long(args, 1)?.max(0);
        let millis = match arg(args, 2) {
            u @ EvalValue::Ref(_) => unit_nanos(ev, &u)?.saturating_mul(d) / 1_000_000,
            _ => d,
        };
        if millis > 0 && ev.allow_trampoline {
            let dl = ev.sandbox_now_ms().saturating_add(millis);
            ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                reason: crate::sched::WaitReason::Latch {
                    latch: id,
                    timed: true,
                    deadline_ms: Some(dl),
                },
                retry_inst: false,
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
        ret_bool(false)
    };
}

/// Cooperative re-entrant lock tracking its owning logical Java thread id and hold count.
#[derive(Debug)]
pub struct Lock {
    owner: Option<u64>,
    held: i32,
}

native_object!(Lock, _s => "Ljava/util/concurrent/locks/ReentrantLock;");

class! {
    REENTRANT_LOCK = "Ljava/util/concurrent/locks/ReentrantLock;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/locks/Lock;", "Ljava/io/Serializable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Lock { owner: None, held: 0 }))
    };
    new "(Z)V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Lock { owner: None, held: 0 }))
    };
    fn "lock" | "lockInterruptibly" "()V" => |ev, id, h, name, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        let acquired = with::<Lock, _>(h, |l| {
            if l.owner.is_none() || l.owner == Some(tid) {
                l.owner = Some(tid);
                l.held += 1;
                true
            } else {
                false
            }
        })?;
        if !acquired {
            if ev.allow_trampoline {
                ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                    reason: crate::sched::WaitReason::Lock {
                        lock: id,
                        interruptible: name == "lockInterruptibly",
                        timed: false,
                        deadline_ms: None,
                    },
                    retry_inst: false,
                });
                return Err(crate::refusal::Refusal::coop_trampoline());
            }
            return refuse(Reason::Unmodelled, "ReentrantLock contention inside native callback");
        }
        void()
    };
    fn "tryLock" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        let acquired = with::<Lock, _>(h, |l| {
            if l.owner.is_none() || l.owner == Some(tid) {
                l.owner = Some(tid);
                l.held += 1;
                true
            } else {
                false
            }
        })?;
        ret_bool(acquired)
    };
    fn "tryLock" "(JLjava/util/concurrent/TimeUnit;)Z" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        let acquired = with::<Lock, _>(h, |l| {
            if l.owner.is_none() || l.owner == Some(tid) {
                l.owner = Some(tid);
                l.held += 1;
                true
            } else {
                false
            }
        })?;
        if acquired {
            return ret_bool(true);
        }
        let d = long(args, 1)?.max(0);
        let millis = match arg(args, 2) {
            u @ EvalValue::Ref(_) => unit_nanos(ev, &u)?.saturating_mul(d) / 1_000_000,
            _ => d,
        };
        if millis > 0 && ev.allow_trampoline {
            let dl = ev.sandbox_now_ms().saturating_add(millis);
            ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                reason: crate::sched::WaitReason::Lock {
                    lock: id,
                    interruptible: true,
                    timed: true,
                    deadline_ms: Some(dl),
                },
                retry_inst: false,
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
        ret_bool(false)
    };
    fn "unlock" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        let (bad_owner, released) = with::<Lock, _>(h, |l| {
            if l.held == 0 || l.owner != Some(tid) {
                (true, false)
            } else {
                l.held -= 1;
                if l.held == 0 {
                    l.owner = None;
                    (false, true)
                } else {
                    (false, false)
                }
            }
        })?;
        if bad_owner {
            return ev.throw_java("Ljava/lang/IllegalMonitorStateException;", None);
        }
        if released {
            if let Some(next_tid) = ev
                .sandbox
                .as_mut()
                .and_then(|sb| sb.sched.pop_lock_waiter(id))
            {
                with::<Lock, _>(h, |l| {
                    l.owner = Some(next_tid);
                    l.held = 1;
                })?;
            }
        }
        void()
    };
    fn "isLocked" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Lock, _>(h, |l| l.held > 0)?)
    };
    fn "isHeldByCurrentThread" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        ret_bool(with::<Lock, _>(h, |l| l.owner == Some(tid) && l.held > 0)?)
    };
    fn "getHoldCount" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        ret_int(with::<Lock, _>(h, |l| if l.owner == Some(tid) { l.held } else { 0 })?)
    };
}

/// `ReentrantReadWriteLock`. A thread that would have to wait for another refuses.
#[derive(Debug, Default)]
pub struct RwLock {
    writer: Option<u64>,
    writes: i32,
    readers: std::collections::BTreeMap<u64, i32>,
    /// The two views, made with it.
    views: Vec<EvalValue>,
}

native_object!(RwLock, _s => "Ljava/util/concurrent/locks/ReentrantReadWriteLock;");

/// `ReadLock` or `WriteLock` of the lock it names.
#[derive(Debug)]
pub struct RwView {
    of: NativeHandle,
    write: bool,
}

native_object!(RwView, s => if s.write {
    "Ljava/util/concurrent/locks/ReentrantReadWriteLock$WriteLock;"
} else {
    "Ljava/util/concurrent/locks/ReentrantReadWriteLock$ReadLock;"
});

fn rw_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let lock = make_native(RwLock::default());
    for write in [false, true] {
        let of = std::rc::Rc::clone(&lock);
        let view = ev.alloc_native(make_native(RwView { of, write }))?;
        with::<RwLock, _>(&lock, |l| l.views.push(view))?;
    }
    ev.init_native_obj(recv, lock)
}

fn rw_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let tid = ev.current_java_tid();
    with::<RwLock, _>(h, |l| {
        Some(match name {
            "readLock" => l.views.first().cloned().unwrap_or(EvalValue::Null),
            "writeLock" => l.views.get(1).cloned().unwrap_or(EvalValue::Null),
            "isWriteLocked" => EvalValue::boolean(l.writes > 0),
            "isWriteLockedByCurrentThread" => EvalValue::boolean(l.writer == Some(tid)),
            "getReadLockCount" => EvalValue::I32(l.readers.values().sum()),
            "getReadHoldCount" => EvalValue::I32(l.readers.get(&tid).copied().unwrap_or(0)),
            // `getWriteHoldCount`
            _ => EvalValue::I32(if l.writer == Some(tid) { l.writes } else { 0 }),
        })
    })
}

class! {
    READ_WRITE_LOCK = "Ljava/util/concurrent/locks/ReentrantReadWriteLock;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/locks/ReadWriteLock;", "Ljava/io/Serializable;"];
    new "()V" => rw_init;
    new "(Z)V" => rw_init;
    fn "readLock" "()Ljava/util/concurrent/locks/Lock;" => rw_call;
    fn "writeLock" "()Ljava/util/concurrent/locks/Lock;" => rw_call;
    fn "readLock" "()Ljava/util/concurrent/locks/ReentrantReadWriteLock$ReadLock;" => rw_call;
    fn "writeLock" "()Ljava/util/concurrent/locks/ReentrantReadWriteLock$WriteLock;" => rw_call;
    fn "isWriteLocked" | "isWriteLockedByCurrentThread" "()Z" => rw_call;
    fn "getReadLockCount" | "getReadHoldCount" | "getWriteHoldCount" "()I" => rw_call;
}

fn rw_view_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let tid = ev.current_java_tid();
    let (of, write) = with::<RwView, _>(h, |v| (std::rc::Rc::clone(&v.of), v.write))?;
    if name == "unlock" {
        let held = with::<RwLock, _>(&of, |l| {
            if write {
                if l.writer != Some(tid) {
                    return false;
                }
                l.writes -= 1;
                if l.writes == 0 {
                    l.writer = None;
                }
                return true;
            }
            let Some(n) = l.readers.get_mut(&tid) else {
                return false;
            };
            *n -= 1;
            if *n == 0 {
                l.readers.remove(&tid);
            }
            true
        })?;
        if !held {
            return ev.throw_java("Ljava/lang/IllegalMonitorStateException;", None);
        }
        return void();
    }
    let taken = with::<RwLock, _>(&of, |l| {
        let free = l.writer.is_none_or(|w| w == tid);
        if write {
            // A reader cannot upgrade: with its own read lock it would wait for itself.
            if !free || (l.writer.is_none() && !l.readers.is_empty()) {
                return false;
            }
            l.writer = Some(tid);
            l.writes += 1;
        } else {
            if !free {
                return false;
            }
            *l.readers.entry(tid).or_insert(0) += 1;
        }
        true
    })?;
    if name == "tryLock" {
        return ret_bool(taken);
    }
    if !taken {
        return refuse(Reason::Unmodelled, "waiting for a ReentrantReadWriteLock");
    }
    void()
}

class! {
    READ_LOCK = "Ljava/util/concurrent/locks/ReentrantReadWriteLock$ReadLock;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/locks/Lock;", "Ljava/io/Serializable;"];
    fn "lock" | "lockInterruptibly" | "unlock" "()V" => rw_view_call;
    fn "tryLock" "()Z" => rw_view_call;
    fn "tryLock" "(JLjava/util/concurrent/TimeUnit;)Z" => rw_view_call;
}

class! {
    WRITE_LOCK = "Ljava/util/concurrent/locks/ReentrantReadWriteLock$WriteLock;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/concurrent/locks/Lock;", "Ljava/io/Serializable;"];
    fn "lock" | "lockInterruptibly" | "unlock" "()V" => rw_view_call;
    fn "tryLock" "()Z" => rw_view_call;
    fn "tryLock" "(JLjava/util/concurrent/TimeUnit;)Z" => rw_view_call;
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
        let ms = nanos / 1_000_000;
        if ms > 0 && ev.should_park_java_sleep() {
            let wake_ms = ev.sandbox_now_ms().saturating_add(ms);
            ev.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                reason: crate::sched::WaitReason::Sleep { wake_ms },
                retry_inst: false,
            });
            return Err(crate::refusal::Refusal::coop_trampoline());
        }
        if let Some(sb) = &mut ev.sandbox {
            sb.advance_clock_ms(ms);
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

// ---------------------------------------------------------------------------
// ThreadLocalRandom
// ---------------------------------------------------------------------------

/// The one `ThreadLocalRandom`, over a `Random` with a seed of the sandbox. All threads share
/// its sequence.
#[derive(Debug)]
pub struct LocalRandom {
    random: EvalValue,
}

native_object!(LocalRandom, _s => "Ljava/util/concurrent/ThreadLocalRandom;");

fn local_random_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if desc == "(I)I" && int(args, 1)? <= 0 {
        return ev.throw_java(IAE, Some("bound must be positive"));
    }
    if desc == "(II)I" && int(args, 1)? >= int(args, 2)? {
        return ev.throw_java(IAE, Some("bound must be greater than origin"));
    }
    let random = with::<LocalRandom, _>(h, |r| r.random.clone())?;
    ev.java_call(&random, name, desc, args.get(1..).unwrap_or_default())
}

class! {
    THREAD_LOCAL_RANDOM = "Ljava/util/concurrent/ThreadLocalRandom;" extends "Ljava/util/Random;"
        implements ["Ljava/io/Serializable;"];
    static "current" "()Ljava/util/concurrent/ThreadLocalRandom;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.singleton("random:thread-local", |ev| {
            let random = ev.java_new("Ljava/util/Random;", "()V", &[])?;
            ev.alloc_native(make_native(LocalRandom { random }))
        })
        .map(Some)
    };
    fn "nextInt" "()I" => local_random_call;
    fn "nextInt" "(I)I" => local_random_call;
    fn "nextInt" "(II)I" => local_random_call;
    fn "nextLong" "()J" => local_random_call;
    fn "nextBoolean" "()Z" => local_random_call;
    fn "nextDouble" "()D" => local_random_call;
    fn "nextFloat" "()F" => local_random_call;
    fn "nextBytes" "([B)V" => local_random_call;
    fn "setSeed" "(J)V" => |ev, _, _, _, _, _| {
        ev.throw_java("Ljava/lang/UnsupportedOperationException;", None)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &FUTURE_TASK,
    &EXECUTORS,
    &THREAD_POOL_EXECUTOR,
    &SCHEDULED_THREAD_POOL_EXECUTOR,
    &LINKED_BLOCKING_QUEUE,
    &ATOMIC_MARKABLE_REFERENCE,
    &COUNT_DOWN_LATCH,
    &REENTRANT_LOCK,
    &TIME_UNIT,
    &DEFAULT_THREAD_FACTORY,
    &ARRAY_BLOCKING_QUEUE,
    &LINKED_BLOCKING_DEQUE,
    &SYNCHRONOUS_QUEUE,
    &READ_WRITE_LOCK,
    &READ_LOCK,
    &WRITE_LOCK,
    &THREAD_LOCAL_RANDOM,
];
