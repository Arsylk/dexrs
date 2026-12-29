//! Deterministic M:1 cooperative thread scheduler for `EvalMode::Sandbox`.
//!
//! Replaces recursive Rust evaluation of program bytecode in sandbox mode with an explicit,
//! heap-allocated [`EvalFrame`] stack per [`JavaThread`]. All thread state, monitor ownership,
//! wait queues, and looper message queues live in plain inspectable Rust structures inside
//! [`crate::sandbox::SandboxState`] with zero host OS threads and zero `unsafe` code:
//!
//! - `PureFold` never touches this module (zero overhead on deobfuscation).
//! - Program bytecode calls push [`EvalFrame`]s via an internal trampoline signal rather than
//!   growing the Rust call stack.
//! - Nested leaf callbacks from framework registry models (such as `Comparator.compare` or
//!   `InputStream.read`) run with preemption deferred (`allow_trampoline = false`).
//! - When a [`crate::JniBridgeHost`] is attached, the scheduler deterministically interleaves
//!   Java quanta with [`crate::JniBridgeHost::step_native_quantum`] and advances the shared
//!   [`crate::VmClock`] only when both VMs have no runnable threads.

use std::collections::{BTreeMap, VecDeque};
use std::fmt::{self, Write as _};
use std::rc::Rc;

use dexrs_ir::{BlockId, EdgeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{InvokeKind, MethodId, TypeId};

use crate::eval::{Evaluator, LiveFrame, MethodNames};
use crate::policy::{HookCall, MemberKey, NativeStepOutcome};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::registry::NativeHandle;
use crate::value::{EvalValue, Obj, ObjId};

/// Default number of IR instructions executed by a Java thread before yielding when other
/// threads (Java or native) are runnable.
pub(crate) const DEFAULT_JAVA_QUANTUM: usize = 2_000;

/// Default ARM64 instruction quantum requested from an attached native bridge per co-schedule step.
pub(crate) const DEFAULT_NATIVE_QUANTUM: usize = 50_000;

/// Key identifying a Java monitor (`synchronized (obj)` or static `synchronized` class monitor).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MonitorKey {
    Object(ObjId),
    Class(TypeId),
}

impl fmt::Display for MonitorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Object(id) => write!(f, "obj#{id:?}"),
            Self::Class(ty) => write!(f, "class#{ty:?}"),
        }
    }
}

/// How a waiter blocked on a monitor resumes once ownership transfers to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MonitorWaitKind {
    /// Blocked on bytecode `Op::MonitorEnter`; advance `inst_idx` by 1 when ownership transfers.
    Inst,
    /// Blocked entering an `ACC_SYNCHRONIZED` method invocation; re-execute `Op::Invoke` with
    /// `pre_acquired_sync` set.
    SyncInvoke,
    /// Woken from `Object.wait` and waiting to re-acquire its saved re-entrant hold count.
    ObjectWaitReacquire { saved_count: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ObjectWaiter {
    pub thread_id: u64,
    pub saved_count: u32,
    pub deadline_ms: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct MonitorState {
    pub owner: Option<u64>,
    pub count: u32,
    pub lock_waiters: VecDeque<(u64, MonitorWaitKind)>,
    pub cond_waiters: VecDeque<ObjectWaiter>,
}

/// Exact reason a [`JavaThread`] is parked.
#[derive(Clone, Debug)]
pub(crate) enum WaitReason {
    Monitor {
        key: MonitorKey,
        kind: MonitorWaitKind,
    },
    ObjectWait {
        key: MonitorKey,
        saved_count: u32,
        deadline_ms: Option<i64>,
    },
    Latch {
        latch: ObjId,
        timed: bool,
        deadline_ms: Option<i64>,
    },
    Lock {
        lock: ObjId,
        interruptible: bool,
        timed: bool,
        deadline_ms: Option<i64>,
    },
    QueueTake {
        queue: ObjId,
        timed: bool,
        deadline_ms: Option<i64>,
    },
    QueuePut {
        queue: ObjId,
        item: EvalValue,
        timed: bool,
        deadline_ms: Option<i64>,
    },
    FutureGet {
        task: ObjId,
        timed: bool,
        deadline_ms: Option<i64>,
    },
    Join {
        target_tid: u64,
        deadline_ms: Option<i64>,
    },
    Sleep {
        wake_ms: i64,
    },
    LooperIdle {
        looper: ObjId,
    },
    /// `LockSupport.park`: an interrupt ends it without an exception.
    Park {
        deadline_ms: Option<i64>,
    },
}

impl WaitReason {
    pub(crate) fn deadline_ms(&self) -> Option<i64> {
        match *self {
            Self::ObjectWait { deadline_ms, .. }
            | Self::Latch { deadline_ms, .. }
            | Self::Lock { deadline_ms, .. }
            | Self::QueueTake { deadline_ms, .. }
            | Self::QueuePut { deadline_ms, .. }
            | Self::FutureGet { deadline_ms, .. }
            | Self::Join { deadline_ms, .. }
            | Self::Park { deadline_ms } => deadline_ms,
            Self::Sleep { wake_ms } => Some(wake_ms),
            Self::Monitor { .. } | Self::LooperIdle { .. } => None,
        }
    }

    pub(crate) fn is_interruptible(&self) -> bool {
        matches!(
            self,
            Self::ObjectWait { .. }
                | Self::Latch { .. }
                | Self::Lock {
                    interruptible: true,
                    ..
                }
                | Self::QueueTake { .. }
                | Self::QueuePut { .. }
                | Self::FutureGet { .. }
                | Self::Join { .. }
                | Self::Sleep { .. }
                | Self::Park { .. }
        )
    }
}

impl fmt::Display for WaitReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Monitor { key, kind } => write!(f, "Monitor({key}, {kind:?})"),
            Self::ObjectWait {
                key, deadline_ms, ..
            } => write!(f, "Object.wait({key}, deadline={deadline_ms:?})"),
            Self::Latch {
                latch, deadline_ms, ..
            } => write!(
                f,
                "CountDownLatch.await({latch:?}, deadline={deadline_ms:?})"
            ),
            Self::Lock {
                lock, deadline_ms, ..
            } => write!(f, "ReentrantLock({lock:?}, deadline={deadline_ms:?})"),
            Self::QueueTake {
                queue, deadline_ms, ..
            } => write!(f, "BlockingQueue.take({queue:?}, deadline={deadline_ms:?})"),
            Self::QueuePut {
                queue, deadline_ms, ..
            } => write!(f, "BlockingQueue.put({queue:?}, deadline={deadline_ms:?})"),
            Self::FutureGet {
                task, deadline_ms, ..
            } => write!(f, "FutureTask.get({task:?}, deadline={deadline_ms:?})"),
            Self::Join {
                target_tid,
                deadline_ms,
            } => write!(f, "Thread.join(tid={target_tid}, deadline={deadline_ms:?})"),
            Self::Sleep { wake_ms } => write!(f, "Sleep(wake_ms={wake_ms})"),
            Self::LooperIdle { looper } => write!(f, "Looper.loop({looper:?})"),
            Self::Park { deadline_ms } => {
                write!(f, "LockSupport.park(deadline={deadline_ms:?})")
            }
        }
    }
}

/// Outcome delivered to a [`JavaThread`] when it resumes from a blocking call.
#[derive(Clone, Debug)]
pub(crate) enum ResumeOutcome {
    Continue,
    Value(EvalValue),
    ThrowInterrupted,
    ThrowTimeout,
    ThrowCancellation,
    ThrowFutureException(ObjId),
}

/// Lifecycle state of one [`JavaThread`].
#[derive(Clone, Debug)]
pub(crate) enum JavaThreadState {
    Runnable,
    Running,
    Blocked(WaitReason),
    Exited,
}

impl JavaThreadState {
    pub(crate) fn is_alive(&self) -> bool {
        !matches!(self, Self::Exited)
    }
}

impl fmt::Display for JavaThreadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runnable => write!(f, "Runnable"),
            Self::Running => write!(f, "Running"),
            Self::Blocked(reason) => write!(f, "Blocked({reason})"),
            Self::Exited => write!(f, "Exited"),
        }
    }
}

/// One heap-allocated SSA execution frame on a [`JavaThread`]'s call stack.
#[derive(Clone)]
pub(crate) struct EvalFrame {
    pub method: MethodId,
    pub ir: Rc<MethodIr>,
    pub ret_is_ref: bool,
    pub block: BlockId,
    pub inst_idx: usize,
    pub from: Option<(BlockId, EdgeKind)>,
    pub entered_block: bool,
    pub active_exception: Option<EvalValue>,
    pub regs: Vec<Option<EvalValue>>,
    pub caller_ret_dst: Option<ValueId>,
    pub discard_return: bool,
    pub sync_monitor: Option<MonitorKey>,
    pub trace_idx: Option<usize>,
    pub after_hook: Option<(Rc<MethodNames>, HookCall)>,
    pub capture_meta: Option<(Rc<MethodNames>, Vec<EvalValue>)>,
    pub pop_wired_active: bool,
}

impl EvalFrame {
    pub(crate) fn new(
        method: MethodId,
        ir: Rc<MethodIr>,
        ret_is_ref: bool,
        args: &[EvalValue],
        mut regs: Vec<Option<EvalValue>>,
        sync_monitor: Option<MonitorKey>,
    ) -> EvalResult<Self> {
        if ir.params.len() != args.len() {
            return refuse(Reason::Unmodelled, "parameter count");
        }
        regs.clear();
        regs.resize(ir.values.len(), None);
        for (&p, a) in ir.params.iter().zip(args) {
            if let Some(slot) = regs.get_mut(p.index()) {
                *slot = Some(a.clone());
            }
        }
        let block = ir.entry;
        Ok(Self {
            method,
            ir,
            ret_is_ref,
            block,
            inst_idx: 0,
            from: None,
            entered_block: false,
            active_exception: None,
            regs,
            caller_ret_dst: None,
            discard_return: false,
            sync_monitor,
            trace_idx: None,
            after_hook: None,
            capture_meta: None,
            pop_wired_active: false,
        })
    }
}

/// A virtual call a thread or `Looper` makes: `Thread.run()`, `Runnable.run()`,
/// `Handler.dispatchMessage(Message)`.
#[derive(Clone, Debug)]
pub(crate) struct VirtualCall {
    pub receiver: EvalValue,
    pub method_name: &'static str,
    pub desc: &'static str,
    /// The arguments after the receiver.
    pub args: Vec<EvalValue>,
}

impl VirtualCall {
    /// `receiver.run()`.
    pub(crate) fn run(receiver: EvalValue) -> Self {
        Self {
            receiver,
            method_name: "run",
            desc: "()V",
            args: Vec::new(),
        }
    }
}

/// Initial entry work for a newly spawned [`JavaThread`].
#[derive(Clone, Debug)]
pub(crate) enum ThreadEntry {
    /// Make one virtual call.
    Call(VirtualCall),
    /// Run a `FutureTask`'s `Callable`/`Runnable` and publish its outcome + wake `Future.get()`.
    FutureTask {
        task_obj: ObjId,
        task_handle: NativeHandle,
    },
}

/// What `Handler.post` or `Handler.sendMessage` puts on a `Looper`'s queue.
#[derive(Clone, Debug)]
pub(crate) struct LooperMessage {
    pub call: VirtualCall,
    pub due_ms: i64,
}

/// Per-`Looper` message queue.
#[derive(Clone, Debug, Default)]
pub(crate) struct LooperQueue {
    pub messages: VecDeque<LooperMessage>,
    pub quit: bool,
    pub looping_tid: Option<u64>,
}

/// Thread control block for one Java thread in sandbox mode.
pub(crate) struct JavaThread {
    pub id: u64,
    pub obj: EvalValue,
    pub is_main: bool,
    pub daemon: bool,
    pub frames: Vec<EvalFrame>,
    pub call_stack: Vec<LiveFrame>,
    pub method_stack: Vec<MethodId>,
    pub wired_active: Vec<MemberKey>,
    pub pending_entry: Option<ThreadEntry>,
    pub future_completion: Option<(ObjId, NativeHandle)>,
    pub looper_loop: Option<ObjId>,
    pub pending_exception: Option<ObjId>,
    pub resume_dst: Option<ValueId>,
    pub resume_outcome: Option<ResumeOutcome>,
    /// Monitor already transferred to this thread while waiting to enter an `ACC_SYNCHRONIZED`
    /// method; consumed when `Op::Invoke` re-runs `interpret`.
    pub pre_acquired_sync: Option<MonitorKey>,
    pub state: JavaThreadState,
    pub total_steps: u64,
    /// JNI callbacks return to the waiting native caller even on a worker thread.
    callback_tid: Option<i32>,
    /// An outer scheduler root can finish while a worker callback runs its Java peers.
    finished: Option<EvalResult<Option<EvalValue>>>,
    reflect_depth: usize,
}

impl JavaThread {
    pub(crate) fn new(id: u64, obj: EvalValue, is_main: bool, daemon: bool) -> Self {
        Self {
            id,
            obj,
            is_main,
            daemon,
            frames: Vec::new(),
            call_stack: Vec::new(),
            method_stack: Vec::new(),
            wired_active: Vec::new(),
            pending_entry: None,
            future_completion: None,
            looper_loop: None,
            pending_exception: None,
            resume_dst: None,
            resume_outcome: None,
            pre_acquired_sync: None,
            state: JavaThreadState::Runnable,
            total_steps: 0,
            callback_tid: None,
            finished: None,
            reflect_depth: 0,
        }
    }
}

/// Signal emitted via `Err(Refusal::coop_trampoline())` back to `drive_coop_scheduler`.
pub(crate) enum CoopSignal {
    PushFrame(Box<EvalFrame>),
    Suspend {
        reason: WaitReason,
        retry_inst: bool,
    },
    Yield,
    SpawnAndYield {
        child_tid: u64,
        /// Optional result value returned to the caller (e.g. `Handler.post` → `true`,
        /// `Executor.submit` → `FutureTask`).
        caller_ret: Option<EvalValue>,
    },
    EnterLooperLoop {
        looper: ObjId,
    },
}

/// Cooperative M:1 Java thread scheduler embedded in [`crate::sandbox::SandboxState`].
pub(crate) struct JavaScheduler {
    pub active_tid: u64,
    pub next_synthetic_tid: u64,
    pub quantum: usize,
    pub threads: BTreeMap<u64, JavaThread>,
    pub run_queue: VecDeque<u64>,
    pub monitors: BTreeMap<MonitorKey, MonitorState>,
    pub looper_queues: BTreeMap<ObjId, LooperQueue>,
    /// Cached synthetic `Ljava/lang/Thread;` objects representing native `runidbg` worker TIDs
    /// when they call back into Java via JNI.
    pub native_tid_threads: BTreeMap<u32, EvalValue>,
    /// Restore the previous caller even across native → Java → native → Java.
    pub native_callers: Vec<Option<EvalValue>>,
    /// A sleeping native worker may wake before the next Java sleep ends.
    native_timer_pending: bool,
    /// A bridge stall must survive native fallback handling until the host call returns.
    pub(crate) bridge_stall: Option<Refusal>,
    /// Whether an attached `JniBridgeHost` may currently have runnable background workers.
    pub native_may_have_work: bool,
}

impl Default for JavaScheduler {
    fn default() -> Self {
        Self {
            active_tid: 1,
            next_synthetic_tid: 100_000,
            quantum: DEFAULT_JAVA_QUANTUM,
            threads: BTreeMap::new(),
            run_queue: VecDeque::new(),
            monitors: BTreeMap::new(),
            looper_queues: BTreeMap::new(),
            native_tid_threads: BTreeMap::new(),
            native_callers: Vec::new(),
            native_timer_pending: false,
            bridge_stall: None,
            native_may_have_work: false,
        }
    }
}

impl JavaScheduler {
    pub(crate) fn ensure_main(&mut self, main_thread_obj: EvalValue) {
        if let Some(t) = self.threads.get_mut(&1) {
            t.obj = main_thread_obj;
            t.state = JavaThreadState::Running;
            self.active_tid = 1;
            return;
        }
        let mut main = JavaThread::new(1, main_thread_obj, true, false);
        main.state = JavaThreadState::Running;
        self.threads.insert(1, main);
        self.active_tid = 1;
    }

    pub(crate) fn alloc_synthetic_tid(&mut self) -> u64 {
        let tid = self.next_synthetic_tid;
        self.next_synthetic_tid = self.next_synthetic_tid.saturating_add(1);
        tid
    }

    pub(crate) fn is_thread_alive(&self, tid: u64) -> bool {
        self.threads.get(&tid).is_some_and(|t| t.state.is_alive())
    }

    pub(crate) fn has_other_runnable(&self) -> bool {
        self.run_queue.iter().any(|&tid| {
            tid != self.active_tid
                && self
                    .threads
                    .get(&tid)
                    .is_some_and(|t| matches!(t.state, JavaThreadState::Runnable))
        })
    }

    pub(crate) fn has_other_live_threads(&self) -> bool {
        self.threads
            .iter()
            .any(|(&tid, t)| tid != self.active_tid && t.state.is_alive())
    }

    pub(crate) fn make_runnable(&mut self, tid: u64) {
        if let Some(t) = self.threads.get_mut(&tid) {
            if t.state.is_alive() {
                t.state = JavaThreadState::Runnable;
                if !self.run_queue.contains(&tid) {
                    self.run_queue.push_back(tid);
                }
            }
        }
    }

    pub(crate) fn make_runnable_front(&mut self, tid: u64) {
        if let Some(t) = self.threads.get_mut(&tid) {
            if t.state.is_alive() {
                t.state = JavaThreadState::Runnable;
                self.run_queue.retain(|&q| q != tid);
                self.run_queue.push_front(tid);
            }
        }
    }

    pub(crate) fn pop_next_runnable(&mut self) -> Option<u64> {
        while let Some(tid) = self.run_queue.pop_front() {
            if self
                .threads
                .get(&tid)
                .is_some_and(|t| matches!(t.state, JavaThreadState::Runnable))
            {
                return Some(tid);
            }
        }
        None
    }

    /// Tries to acquire monitor `key` for `tid`. Returns `true` if acquired, `false` if queued.
    pub(crate) fn monitor_enter(
        &mut self,
        key: MonitorKey,
        tid: u64,
        kind: MonitorWaitKind,
    ) -> bool {
        let m = self.monitors.entry(key).or_default();
        match m.owner {
            None => {
                m.owner = Some(tid);
                m.count = 1;
                true
            }
            Some(owner) if owner == tid => {
                m.count = m.count.saturating_add(1);
                true
            }
            Some(_) => {
                if !m.lock_waiters.iter().any(|&(w, _)| w == tid) {
                    m.lock_waiters.push_back((tid, kind));
                }
                false
            }
        }
    }

    /// Releases one hold of monitor `key` by `tid`. Returns `Err(())` if owned by another thread.
    pub(crate) fn monitor_exit(&mut self, key: MonitorKey, tid: u64) -> Result<(), ()> {
        let next = {
            let m = self.monitors.get_mut(&key).ok_or(())?;
            if m.owner != Some(tid) {
                return Err(());
            }
            if m.count > 1 {
                m.count -= 1;
                return Ok(());
            }
            let mut chosen = None;
            while let Some((wtid, wkind)) = m.lock_waiters.pop_front() {
                if self.threads.get(&wtid).is_some_and(|t| {
                    matches!(
                        t.state,
                        JavaThreadState::Blocked(WaitReason::Monitor { key: k, .. }) if k == key
                    )
                }) {
                    chosen = Some((wtid, wkind));
                    break;
                }
            }
            if let Some((wtid, wkind)) = chosen {
                m.owner = Some(wtid);
                m.count = match wkind {
                    MonitorWaitKind::Inst | MonitorWaitKind::SyncInvoke => 1,
                    MonitorWaitKind::ObjectWaitReacquire { saved_count } => saved_count.max(1),
                };
            } else {
                m.owner = None;
                m.count = 0;
            }
            chosen
        };
        if let Some((wtid, wkind)) = next {
            if let Some(t) = self.threads.get_mut(&wtid) {
                match wkind {
                    MonitorWaitKind::Inst => {
                        if let Some(top) = t.frames.last_mut() {
                            top.inst_idx += 1;
                        }
                    }
                    MonitorWaitKind::SyncInvoke => {
                        t.pre_acquired_sync = Some(key);
                    }
                    MonitorWaitKind::ObjectWaitReacquire { .. } => {}
                }
            }
            self.make_runnable(wtid);
        }
        Ok(())
    }

    /// Releases all holds of `key` owned by `tid` (used by `Object.wait`), returning `saved_count`.
    pub(crate) fn object_wait_release(
        &mut self,
        key: MonitorKey,
        tid: u64,
        deadline_ms: Option<i64>,
    ) -> Result<u32, ()> {
        let saved_count = {
            let Some(m) = self.monitors.get_mut(&key) else {
                return Err(());
            };
            if m.owner != Some(tid) || m.count == 0 {
                return Err(());
            }
            let sc = m.count;
            m.count = 1;
            m.cond_waiters.push_back(ObjectWaiter {
                thread_id: tid,
                saved_count: sc,
                deadline_ms,
            });
            sc
        };
        let _ = self.monitor_exit(key, tid);
        Ok(saved_count)
    }

    /// Implements `Object.notify()` (`all = false`) or `Object.notifyAll()` (`all = true`).
    pub(crate) fn object_notify(&mut self, key: MonitorKey, tid: u64, all: bool) -> Result<(), ()> {
        let to_move = {
            let Some(m) = self.monitors.get_mut(&key) else {
                return Err(());
            };
            if m.owner != Some(tid) || m.count == 0 {
                return Err(());
            }
            let mut moved = Vec::new();
            while let Some(w) = m.cond_waiters.pop_front() {
                let waiting = self.threads.get(&w.thread_id).is_some_and(|t| {
                    matches!(
                        t.state,
                        JavaThreadState::Blocked(WaitReason::ObjectWait { key: k, .. }) if k == key
                    )
                });
                if waiting {
                    moved.push(w);
                    if !all {
                        break;
                    }
                }
            }
            moved
        };
        for w in to_move {
            let kind = MonitorWaitKind::ObjectWaitReacquire {
                saved_count: w.saved_count,
            };
            if let Some(m) = self.monitors.get_mut(&key) {
                m.lock_waiters.push_back((w.thread_id, kind));
            }
            if let Some(t) = self.threads.get_mut(&w.thread_id) {
                t.state = JavaThreadState::Blocked(WaitReason::Monitor { key, kind });
            }
        }
        Ok(())
    }

    /// Wakes all threads parked in `CountDownLatch.await` on `latch_id`.
    pub(crate) fn wake_latch(&mut self, latch_id: ObjId) {
        let waiters: Vec<(u64, bool)> = self
            .threads
            .iter()
            .filter_map(|(&tid, t)| match t.state {
                JavaThreadState::Blocked(WaitReason::Latch { latch, timed, .. })
                    if latch == latch_id =>
                {
                    Some((tid, timed))
                }
                _ => None,
            })
            .collect();
        for (tid, timed) in waiters {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(if timed {
                    ResumeOutcome::Value(EvalValue::I32(1))
                } else {
                    ResumeOutcome::Continue
                });
            }
            self.make_runnable(tid);
        }
    }

    /// Pops and wakes the head thread waiting on `ReentrantLock` `lock_id`. Returns `Some(wtid)`
    /// when ownership should be transferred to that waiter.
    pub(crate) fn pop_lock_waiter(&mut self, lock_id: ObjId) -> Option<u64> {
        let found = self.threads.iter().find_map(|(&tid, t)| match t.state {
            JavaThreadState::Blocked(WaitReason::Lock { lock, timed, .. }) if lock == lock_id => {
                Some((tid, timed))
            }
            _ => None,
        });
        if let Some((tid, timed)) = found {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(if timed {
                    ResumeOutcome::Value(EvalValue::I32(1))
                } else {
                    ResumeOutcome::Continue
                });
            }
            self.make_runnable(tid);
            return Some(tid);
        }
        None
    }

    /// Delivers `item` directly to the first thread parked in `BlockingQueue.take/poll`, if any.
    pub(crate) fn try_wake_queue_take(
        &mut self,
        queue_id: ObjId,
        item: EvalValue,
    ) -> Option<EvalValue> {
        let found = self.threads.iter().find_map(|(&tid, t)| match t.state {
            JavaThreadState::Blocked(WaitReason::QueueTake { queue, .. }) if queue == queue_id => {
                Some(tid)
            }
            _ => None,
        });
        if let Some(tid) = found {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(ResumeOutcome::Value(item));
            }
            self.make_runnable(tid);
            None
        } else {
            Some(item)
        }
    }

    /// Pops the first thread parked in `BlockingQueue.put/offer` and returns its item to enqueue.
    pub(crate) fn pop_queue_put_waiter(&mut self, queue_id: ObjId) -> Option<EvalValue> {
        let found = self.threads.iter().find_map(|(&tid, t)| match &t.state {
            JavaThreadState::Blocked(WaitReason::QueuePut {
                queue, item, timed, ..
            }) if *queue == queue_id => Some((tid, item.clone(), *timed)),
            _ => None,
        });
        if let Some((tid, item, timed)) = found {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(if timed {
                    ResumeOutcome::Value(EvalValue::I32(1))
                } else {
                    ResumeOutcome::Continue
                });
            }
            self.make_runnable(tid);
            return Some(item);
        }
        None
    }

    /// Wakes all threads waiting on `FutureTask.get()` for `task_id`.
    pub(crate) fn wake_future(&mut self, task_id: ObjId, outcome: &ResumeOutcome) {
        let waiters: Vec<u64> = self
            .threads
            .iter()
            .filter_map(|(&tid, t)| match t.state {
                JavaThreadState::Blocked(WaitReason::FutureGet { task, .. }) if task == task_id => {
                    Some(tid)
                }
                _ => None,
            })
            .collect();
        for tid in waiters {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(outcome.clone());
            }
            self.make_runnable(tid);
        }
    }

    /// Wakes all threads blocked in `Thread.join()` on `target_tid`.
    pub(crate) fn wake_joiners(&mut self, target_tid: u64) {
        let waiters: Vec<u64> = self
            .threads
            .iter()
            .filter_map(|(&tid, t)| match t.state {
                JavaThreadState::Blocked(WaitReason::Join {
                    target_tid: tgt, ..
                }) if tgt == target_tid => Some(tid),
                _ => None,
            })
            .collect();
        for tid in waiters {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.resume_outcome = Some(ResumeOutcome::Continue);
            }
            self.make_runnable(tid);
        }
    }

    /// Wakes the thread parked in `Looper.loop()` for `looper_id` (if ready at `now_ms`).
    pub(crate) fn wake_looper(&mut self, looper_id: ObjId, now_ms: i64) -> Option<u64> {
        let ready = self
            .looper_queues
            .get(&looper_id)
            .is_some_and(|q| q.quit || q.messages.iter().any(|m| m.due_ms <= now_ms));
        if !ready {
            return None;
        }
        let ltid = self
            .looper_queues
            .get(&looper_id)
            .and_then(|q| q.looping_tid)?;
        let is_idle = self.threads.get(&ltid).is_some_and(|t| {
            matches!(
                t.state,
                JavaThreadState::Blocked(WaitReason::LooperIdle { looper }) if looper == looper_id
            )
        });
        if is_idle {
            self.make_runnable(ltid);
            Some(ltid)
        } else {
            None
        }
    }

    /// A timeout or interrupt ends the wait, but Java must own the monitor
    /// again at the original depth before it can return or throw.
    fn reacquire_after_wait(&mut self, tid: u64, key: MonitorKey, saved_count: u32) {
        if let Some(m) = self.monitors.get_mut(&key) {
            m.cond_waiters.retain(|w| w.thread_id != tid);
        }
        let kind = MonitorWaitKind::ObjectWaitReacquire { saved_count };
        if self.monitor_enter(key, tid, kind) {
            if let Some(m) = self.monitors.get_mut(&key) {
                m.count = saved_count.max(1);
            }
            self.make_runnable(tid);
        } else if let Some(t) = self.threads.get_mut(&tid) {
            t.state = JavaThreadState::Blocked(WaitReason::Monitor { key, kind });
        }
    }

    /// Interrupt an interruptible wait. The thread clears its interrupted
    /// status when it actually receives the exception.
    pub(crate) fn interrupt_thread(&mut self, target_tid: u64) -> bool {
        let Some(t) = self.threads.get_mut(&target_tid) else {
            return false;
        };
        let JavaThreadState::Blocked(reason) = &t.state else {
            return false;
        };
        if !reason.is_interruptible() {
            return false;
        }
        t.resume_outcome = Some(match reason {
            WaitReason::Park { .. } => ResumeOutcome::Continue,
            _ => ResumeOutcome::ThrowInterrupted,
        });
        if let WaitReason::ObjectWait {
            key, saved_count, ..
        } = *reason
        {
            self.reacquire_after_wait(target_tid, key, saved_count);
        } else {
            self.make_runnable(target_tid);
        }
        true
    }

    /// Wakes `tid` if `LockSupport.park` holds it.
    pub(crate) fn unpark(&mut self, tid: u64) -> bool {
        let Some(t) = self.threads.get_mut(&tid) else {
            return false;
        };
        if !matches!(t.state, JavaThreadState::Blocked(WaitReason::Park { .. })) {
            return false;
        }
        t.resume_outcome = Some(ResumeOutcome::Continue);
        self.make_runnable(tid);
        true
    }

    /// Earliest wakeup timestamp across all sleeping/timed Java threads and delayed Looper tasks.
    pub(crate) fn earliest_deadline_ms(&self) -> Option<i64> {
        let mut best: Option<i64> = None;
        for t in self.threads.values() {
            if let JavaThreadState::Blocked(ref reason) = t.state {
                if let Some(dl) = reason.deadline_ms() {
                    best = Some(best.map_or(dl, |b| b.min(dl)));
                }
                if let WaitReason::LooperIdle { looper } = *reason {
                    if let Some(q) = self.looper_queues.get(&looper) {
                        for m in &q.messages {
                            best = Some(best.map_or(m.due_ms, |b| b.min(m.due_ms)));
                        }
                    }
                }
            }
        }
        best
    }

    /// Wakes every Java thread whose sleep/timeout/looper deadline is `<= now_ms`.
    pub(crate) fn wake_expired_timers(&mut self, now_ms: i64) -> usize {
        let expired: Vec<(u64, WaitReason)> = self
            .threads
            .iter()
            .filter_map(|(&tid, t)| match &t.state {
                JavaThreadState::Blocked(r) => {
                    if r.deadline_ms().is_some_and(|dl| dl <= now_ms) {
                        Some((tid, r.clone()))
                    } else if let WaitReason::LooperIdle { looper } = *r {
                        let due = self.looper_queues.get(&looper).is_some_and(|q| {
                            q.quit || q.messages.iter().any(|m| m.due_ms <= now_ms)
                        });
                        due.then(|| (tid, r.clone()))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();

        let mut woken = 0usize;
        for (tid, reason) in expired {
            match reason {
                WaitReason::Sleep { .. }
                | WaitReason::Join { .. }
                | WaitReason::Park { .. }
                | WaitReason::LooperIdle { .. } => {
                    if let Some(t) = self.threads.get_mut(&tid) {
                        t.resume_outcome = Some(ResumeOutcome::Continue);
                    }
                    self.make_runnable(tid);
                    woken += 1;
                }
                WaitReason::ObjectWait {
                    key, saved_count, ..
                } => {
                    self.reacquire_after_wait(tid, key, saved_count);
                    woken += 1;
                }
                WaitReason::Latch { timed: true, .. }
                | WaitReason::Lock { timed: true, .. }
                | WaitReason::QueuePut { timed: true, .. } => {
                    if let Some(t) = self.threads.get_mut(&tid) {
                        t.resume_outcome = Some(ResumeOutcome::Value(EvalValue::I32(0)));
                    }
                    self.make_runnable(tid);
                    woken += 1;
                }
                WaitReason::QueueTake { timed: true, .. } => {
                    if let Some(t) = self.threads.get_mut(&tid) {
                        t.resume_outcome = Some(ResumeOutcome::Value(EvalValue::Null));
                    }
                    self.make_runnable(tid);
                    woken += 1;
                }
                WaitReason::FutureGet { timed: true, .. } => {
                    if let Some(t) = self.threads.get_mut(&tid) {
                        t.resume_outcome = Some(ResumeOutcome::ThrowTimeout);
                    }
                    self.make_runnable(tid);
                    woken += 1;
                }
                _ => {}
            }
        }
        woken
    }

    /// Releases every monitor still owned by `tid` (guard against leaked locks on abnormal exit).
    pub(crate) fn release_all_monitors_of(&mut self, tid: u64) {
        let held: Vec<MonitorKey> = self
            .monitors
            .iter()
            .filter_map(|(&k, m)| (m.owner == Some(tid)).then_some(k))
            .collect();
        for key in held {
            if let Some(m) = self.monitors.get_mut(&key) {
                m.count = 1;
            }
            let _ = self.monitor_exit(key, tid);
        }
    }

    /// Human-readable dump of all Java threads for deadlock & trace diagnostics.
    pub(crate) fn dump_threads(
        &self,
        program: &dexrs_model::Program<'_>,
        live: Option<&LiveFrame>,
    ) -> String {
        let s = program.symbols();
        let mut out = String::new();
        for (&tid, t) in &self.threads {
            let active = if tid == self.active_tid { "*" } else { " " };
            let role = if t.is_main { "main" } else { "worker" };
            let callback = t
                .callback_tid
                .map_or_else(String::new, |id| format!(", JNI callback, linux-tid={id}"));
            let top = live
                .filter(|_| tid == self.active_tid)
                .or_else(|| t.call_stack.last());
            let pc = top.map_or(0, |f| f.at);
            let top_desc = top
                .map(|f| f.method)
                .or_else(|| t.frames.last().map(|f| f.method))
                .and_then(|m| s.get_method(m))
                .map_or_else(
                    || "<none>".to_owned(),
                    |ms| {
                        format!(
                            "{}->{}{}",
                            s.type_desc(ms.class),
                            s.get_string(ms.name).unwrap_or("?"),
                            s.proto_descriptor(ms.proto)
                        )
                    },
                );
            let _ = writeln!(
                out,
                "{active}java-tid={} ({role}{callback}, daemon={}, depth={}) top={top_desc} pc=0x{pc:x} state={}",
                t.id,
                t.daemon,
                t.frames.len(),
                t.state
            );
        }
        out
    }
}

/// Reads register `v` from an explicit frame's value array.
fn frame_read(regs: &[Option<EvalValue>], v: ValueId) -> EvalResult<EvalValue> {
    regs.get(v.index())
        .and_then(Option::clone)
        .ok_or_else(|| Refusal::new(Reason::Unmodelled, "unknown operand"))
}

/// Writes `value` into register `v` of an explicit frame's value array.
fn frame_write(regs: &mut [Option<EvalValue>], v: ValueId, value: EvalValue) {
    if let Some(slot) = regs.get_mut(v.index()) {
        *slot = Some(value);
    }
}

impl Evaluator<'_, '_> {
    /// Current logical Java thread id (`1` for main).
    pub(crate) fn current_java_tid(&self) -> u64 {
        if let Some(sb) = &self.sandbox {
            if let Some(ref running) = sb.android.running_thread {
                if let Some(h) = self.native_of::<crate::registry::thread::Thread>(running) {
                    if let Ok(id) = h.try_borrow().map(|o| {
                        o.as_any()
                            .downcast_ref::<crate::registry::thread::Thread>()
                            .map_or(1, crate::registry::thread::Thread::java_id)
                    }) {
                        return id;
                    }
                }
            }
            return sb.sched.active_tid;
        }
        1
    }

    /// Current sandbox wall clock in milliseconds (`0` in `PureFold`).
    pub(crate) fn sandbox_now_ms(&self) -> i64 {
        self.sandbox.as_ref().map_or(0, |sb| sb.clock.wall_ms())
    }

    /// Whether a blocking sleep should park in the cooperative scheduler instead of advancing
    /// the global clock immediately.
    pub(crate) fn should_park_java_sleep(&self) -> bool {
        if !self.allow_trampoline {
            return false;
        }
        let Some(sb) = &self.sandbox else {
            return false;
        };
        sb.sched.has_other_live_threads()
            || (self.jni_bridge.is_some()
                && (sb.sched.native_may_have_work || sb.sched.native_timer_pending))
    }

    /// Sandbox root entry point used by `eval_sandbox` and `SandboxSession`: drives the
    /// deterministic M:1 cooperative scheduler over explicit [`EvalFrame`]s.
    pub(crate) fn invoke_sandbox_root(
        &mut self,
        kind: InvokeKind,
        method: MethodId,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let main_obj = self.main_thread()?;
        let has_bridge = self.jni_bridge.is_some();
        if let Some(sb) = &mut self.sandbox {
            sb.sched.ensure_main(main_obj);
            sb.sched.native_may_have_work = has_bridge;
        }
        // Reset main's per-call stack slices (preserving background threads across SandboxSession calls).
        if let Some(sb) = &mut self.sandbox {
            if let Some(main) = sb.sched.threads.get_mut(&1) {
                main.frames.clear();
                main.finished = None;
                main.call_stack.clear();
                main.method_stack.clear();
                main.wired_active.clear();
                main.pending_exception = None;
                main.resume_dst = None;
                main.resume_outcome = None;
                main.pre_acquired_sync = None;
                main.state = JavaThreadState::Running;
            }
            sb.sched.active_tid = 1;
            sb.android.running_thread = None;
        }

        let prev_tramp = self.allow_trampoline;
        self.allow_trampoline = true;
        self.coop_signal = None;
        let init_res = self.invoke_inner(kind, method, args);
        self.allow_trampoline = prev_tramp;

        match init_res {
            Ok(v) => Ok(v),
            Err(r) if r.is_coop_trampoline() => {
                let Some(sig) = self.coop_signal.take() else {
                    return refuse(Reason::Unmodelled, "empty cooperative trampoline");
                };
                match sig {
                    CoopSignal::PushFrame(frame) => {
                        self.push_frame_on_active(*frame);
                        self.drive_coop_scheduler(None)
                    }
                    CoopSignal::SpawnAndYield {
                        child_tid,
                        caller_ret,
                    } => {
                        // Root method itself was Thread.start / Handler.post / Executor.submit:
                        // let child run before returning caller_ret.
                        self.save_active_thread_slices();
                        if let Some(sb) = &mut self.sandbox {
                            sb.sched.make_runnable_front(child_tid);
                            if let Some(main) = sb.sched.threads.get_mut(&1) {
                                main.state = JavaThreadState::Exited;
                            }
                        }
                        self.pump_runnable_background()?;
                        Ok(caller_ret)
                    }
                    _ => refuse(Reason::Unmodelled, "unexpected root trampoline signal"),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// Drive Java callbacks on the same heap, run queue and clock as the caller.
    /// The native stack remains in the waiting bridge. Its Java caller's frames
    /// must never be unwound by a callback return or a callback exception.
    pub(crate) fn invoke_jni_callback(
        &mut self,
        mut invoke: impl FnMut(&mut Self) -> EvalResult<Option<EvalValue>>,
    ) -> EvalResult<Option<EvalValue>> {
        if self.jni_bridge_depth == 0 || self.sandbox.is_none() {
            return invoke(self);
        }
        self.check_bridge_stall()?;
        let tid = self.current_java_tid();
        let linux_tid = self.current_tid()?;
        let obj = self.current_thread()?;
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::Unmodelled, "missing JNI sandbox");
        };
        let saved_active = sb.sched.active_tid;
        let running = sb.android.running_thread.clone();
        let daemon = sb.sched.threads.get(&tid).map_or(tid != 1, |t| t.daemon);
        let mut callback = JavaThread::new(tid, obj, tid == 1, daemon);
        callback.callback_tid = Some(linux_tid);
        callback.state = JavaThreadState::Running;
        let caller = sb.sched.threads.insert(tid, callback);
        sb.sched.active_tid = tid;

        // Preserve the live prefix for depth checks, hooks and stack traces.
        // On refusal the callback may still be parked with its slices saved.
        let stack = self.stack.clone();
        let calls = self.call_stack.clone();
        let wired = self.wired_active.clone();
        let depth = self.reflect_depth;
        let saved_signal = self.coop_signal.take();
        let saved_tramp = self.allow_trampoline;
        let result = (|| loop {
            self.allow_trampoline = true;
            let out = invoke(self);
            self.allow_trampoline = false;
            if !out.as_ref().is_err_and(Refusal::is_coop_trampoline) {
                return out;
            }
            match self.coop_signal.take() {
                Some(CoopSignal::PushFrame(frame)) => {
                    self.push_frame_on_active(*frame);
                    return self.drive_coop_scheduler(None);
                }
                Some(CoopSignal::Suspend { reason, retry_inst }) => {
                    if let Some(t) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.sched.threads.get_mut(&tid))
                    {
                        t.state = JavaThreadState::Blocked(reason);
                    }
                    let v = self.drive_coop_scheduler(Some(ActiveStepDone::ParkedOrExited))?;
                    if !retry_inst {
                        return Ok(v);
                    }
                    self.charge(1)?;
                }
                Some(CoopSignal::SpawnAndYield {
                    child_tid,
                    caller_ret,
                }) => {
                    self.drive_coop_scheduler(Some(ActiveStepDone::YieldedToChild(child_tid)))?;
                    return Ok(caller_ret);
                }
                Some(CoopSignal::Yield) => {
                    return self.drive_coop_scheduler(Some(ActiveStepDone::QuantumExpired));
                }
                _ => {
                    return refuse(
                        Reason::Unmodelled,
                        "unsupported direct JNI scheduler operation",
                    );
                }
            }
        })();

        self.allow_trampoline = saved_tramp;
        self.coop_signal = saved_signal;
        self.stack = stack;
        self.call_stack = calls;
        self.wired_active = wired;
        self.reflect_depth = depth;
        if let Some(sb) = &mut self.sandbox {
            sb.sched.active_tid = saved_active;
            sb.android.running_thread = running;
            if let Some(callback) = sb.sched.threads.remove(&tid) {
                // Refused callbacks can leave synchronized frames and waiters
                // behind. Release only holds acquired by these frames.
                for frame in callback.frames.iter().rev() {
                    if let Some(key) = frame.sync_monitor {
                        let _ = sb.sched.monitor_exit(key, tid);
                    }
                }
            }
            if result.is_err() {
                sb.sched.run_queue.retain(|&id| id != tid);
                for m in sb.sched.monitors.values_mut() {
                    m.lock_waiters.retain(|&(id, _)| id != tid);
                    m.cond_waiters.retain(|w| w.thread_id != tid);
                }
            }
            if let Some(caller) = caller {
                sb.sched.threads.insert(tid, caller);
            }
        }
        result
    }

    fn push_frame_on_active(&mut self, frame: EvalFrame) {
        let start_cu = frame.ir.block(frame.ir.entry).map_or(0, |b| b.start.0);
        self.call_stack.push(LiveFrame {
            method: frame.method,
            ir: Rc::clone(&frame.ir),
            at: start_cu,
        });
        self.stack.push(frame.method);
        if let Some(sb) = &mut self.sandbox {
            let tid = sb.sched.active_tid;
            if let Some(t) = sb.sched.threads.get_mut(&tid) {
                t.frames.push(frame);
            }
        }
    }

    fn save_active_thread_slices(&mut self) {
        let call_stack = std::mem::take(&mut self.call_stack);
        let method_stack = std::mem::take(&mut self.stack);
        let wired_active = std::mem::take(&mut self.wired_active);
        let pending_exception = self.pending_exception.take();
        if let Some(sb) = &mut self.sandbox {
            let tid = sb.sched.active_tid;
            if let Some(t) = sb.sched.threads.get_mut(&tid) {
                t.reflect_depth = std::mem::take(&mut self.reflect_depth);
                t.call_stack = call_stack;
                t.method_stack = method_stack;
                t.wired_active = wired_active;
                t.pending_exception = pending_exception;
            }
        }
    }

    fn restore_active_thread_slices(&mut self, next_tid: u64) {
        let (call_stack, method_stack, wired_active, pending_exception, running_obj) = {
            let Some(sb) = &mut self.sandbox else {
                return;
            };
            sb.sched.active_tid = next_tid;
            let Some(t) = sb.sched.threads.get_mut(&next_tid) else {
                return;
            };
            t.state = JavaThreadState::Running;
            self.reflect_depth = std::mem::take(&mut t.reflect_depth);
            let running = if t.is_main { None } else { Some(t.obj.clone()) };
            (
                std::mem::take(&mut t.call_stack),
                std::mem::take(&mut t.method_stack),
                std::mem::take(&mut t.wired_active),
                t.pending_exception.take(),
                running,
            )
        };
        self.call_stack = call_stack;
        self.stack = method_stack;
        self.wired_active = wired_active;
        self.pending_exception = pending_exception;
        if let Some(sb) = &mut self.sandbox {
            sb.android.running_thread = running_obj;
        }
    }

    /// Services a single bounded native worker quantum on the attached [`JniBridgeHost`],
    /// preserving the active Java thread's slices around any `jni_callback`s raised by native
    /// worker threads.
    fn step_bridge_quantum(&mut self) -> EvalResult<NativeStepOutcome> {
        let Some(bridge) = self.jni_bridge else {
            return Ok(NativeStepOutcome::None);
        };
        if self.jni_bridge_depth > 0 {
            return Ok(NativeStepOutcome::None);
        }
        // Native-only yields and recurring timers must also consume the session budget.
        self.charge(1)?;
        let saved_tid = self.sandbox.as_ref().map_or(1, |sb| sb.sched.active_tid);
        let saved_tramp = self.allow_trampoline;
        let saved_call_stack = std::mem::take(&mut self.call_stack);
        let saved_stack = std::mem::take(&mut self.stack);
        let saved_wired = std::mem::take(&mut self.wired_active);
        let saved_exc = self.pending_exception.take();
        let saved_running = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.running_thread.take());

        self.allow_trampoline = false;
        self.jni_bridge_depth += 1;
        let outcome = bridge.step_native_quantum(DEFAULT_NATIVE_QUANTUM, self);
        self.jni_bridge_depth = self.jni_bridge_depth.saturating_sub(1);
        self.allow_trampoline = saved_tramp;

        self.call_stack = saved_call_stack;
        self.stack = saved_stack;
        self.wired_active = saved_wired;
        self.pending_exception = saved_exc;
        if let Some(sb) = &mut self.sandbox {
            sb.sched.active_tid = saved_tid;
            sb.android.running_thread = saved_running;
            if let Ok(ref o) = outcome {
                sb.sched.native_timer_pending = matches!(
                    o,
                    NativeStepOutcome::Yielded {
                        earliest_deadline_ms: Some(_),
                        ..
                    } | NativeStepOutcome::Idle {
                        earliest_deadline_ms: Some(_),
                        ..
                    }
                );
                sb.sched.native_may_have_work = matches!(
                    o,
                    NativeStepOutcome::Yielded {
                        runnable_count,
                        ..
                    } if *runnable_count > 0
                );
            }
        }
        self.check_bridge_stall()?;
        if matches!(
            &outcome,
            Ok(NativeStepOutcome::Yielded { .. }
                | NativeStepOutcome::Idle {
                    live_workers: 1..,
                    ..
                })
        ) {
            self.charge(DEFAULT_JAVA_QUANTUM as u64)?;
        }
        outcome
    }

    /// Pumps any currently-runnable background threads (used only when the root call itself was
    /// `Thread.start` / `Handler.post` / `Executor.submit`).
    fn pump_runnable_background(&mut self) -> EvalResult<()> {
        let mut guard = 0usize;
        while guard < 10_000 {
            guard += 1;
            let next = self
                .sandbox
                .as_mut()
                .and_then(|sb| sb.sched.pop_next_runnable());
            let Some(tid) = next else {
                break;
            };
            self.restore_active_thread_slices(tid);
            let done = self.step_active_thread()?;
            self.save_active_thread_slices();
            if let Some(sb) = &mut self.sandbox {
                match done {
                    ActiveStepDone::QuantumExpired => sb.sched.make_runnable(tid),
                    ActiveStepDone::YieldedToChild(child) => {
                        sb.sched.make_runnable(tid);
                        sb.sched.make_runnable_front(child);
                    }
                    ActiveStepDone::ParkedOrExited | ActiveStepDone::RootReturned(_) => {}
                }
            }
        }
        Ok(())
    }

    /// Drive the current root (main or a JNI callback). A direct JNI framework
    /// invocation may already have yielded before any bytecode frame was pushed.
    fn drive_coop_scheduler(
        &mut self,
        mut initial: Option<ActiveStepDone>,
    ) -> EvalResult<Option<EvalValue>> {
        let root = self.sandbox.as_ref().map_or(1, |sb| sb.sched.active_tid);
        let mut last_native_outcome = NativeStepOutcome::None;

        loop {
            let active_tid = self.sandbox.as_ref().map_or(1, |sb| sb.sched.active_tid);

            let step = match initial.take() {
                Some(done) => Ok(done),
                None => self.step_active_thread(),
            };
            // A native worker can wake main and then park in the same callback.
            // Keep the result with its owner until the enclosing drive resumes.
            match step {
                Ok(ActiveStepDone::RootReturned(v)) if active_tid == root => return Ok(v),
                Ok(ActiveStepDone::RootReturned(v)) => self.defer_root_result(active_tid, Ok(v)),
                Err(e) if active_tid != root && self.is_scheduler_root(active_tid) => {
                    self.defer_root_result(active_tid, Err(e));
                }
                Err(e) => return Err(e),
                Ok(ActiveStepDone::QuantumExpired) => {
                    if let Some(sb) = &mut self.sandbox {
                        sb.sched.make_runnable(active_tid);
                    }
                }
                Ok(ActiveStepDone::YieldedToChild(child_tid)) => {
                    if let Some(sb) = &mut self.sandbox {
                        sb.sched.make_runnable(active_tid);
                        sb.sched.make_runnable_front(child_tid);
                    }
                }
                Ok(ActiveStepDone::ParkedOrExited) => {}
            }
            self.save_active_thread_slices();

            // Pick next runnable Java thread or interleave native worker quantum.
            loop {
                let now_ms = self.sandbox_now_ms();
                if let Some(sb) = &mut self.sandbox {
                    sb.sched.wake_expired_timers(now_ms);
                }

                let should_step_native = self.jni_bridge.is_some()
                    && self.jni_bridge_depth == 0
                    && self.sandbox.as_ref().is_some_and(|sb| {
                        sb.sched.native_may_have_work || sb.sched.run_queue.is_empty()
                    });
                if should_step_native {
                    last_native_outcome = self.step_bridge_quantum()?;
                }

                if let Some(done) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.sched.threads.get_mut(&root))
                    .and_then(|t| t.finished.take())
                {
                    self.restore_active_thread_slices(root);
                    return done;
                }
                if let Some(next_tid) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.sched.pop_next_runnable())
                {
                    self.restore_active_thread_slices(next_tid);
                    break;
                }

                // If native still has runnable workers, keep stepping native!
                if matches!(
                    last_native_outcome,
                    NativeStepOutcome::Yielded {
                        runnable_count,
                        ..
                    } if runnable_count > 0
                ) {
                    continue;
                }

                // Neither Java nor native has runnable threads: advance shared clock to earliest
                // timer/timeout across BOTH VMs if one exists.
                let java_dl = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.sched.earliest_deadline_ms());
                let native_dl = match last_native_outcome {
                    NativeStepOutcome::Idle {
                        earliest_deadline_ms,
                        ..
                    }
                    | NativeStepOutcome::Yielded {
                        earliest_deadline_ms,
                        ..
                    } => earliest_deadline_ms,
                    NativeStepOutcome::None => None,
                };
                let earliest = match (java_dl, native_dl) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };

                if let Some(target_ms) = earliest {
                    let now_ms = self.sandbox_now_ms();
                    let delta = target_ms.saturating_sub(now_ms).max(1);
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(delta);
                        let new_now = sb.clock.wall_ms();
                        sb.sched.wake_expired_timers(new_now);
                        if native_dl.is_some_and(|ndl| ndl <= new_now) {
                            sb.sched.native_may_have_work = true;
                        }
                    }
                    continue;
                }

                return Err(self.scheduler_stall(&last_native_outcome));
            }
        }
    }

    fn defer_root_result(&mut self, tid: u64, result: EvalResult<Option<EvalValue>>) {
        if let Some(t) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.sched.threads.get_mut(&tid))
        {
            t.finished = Some(result);
        }
    }

    /// A native callback can block Java progress while the native side is
    /// waiting for its reply. Never poll `step_native` recursively to diagnose it.
    fn scheduler_stall(&mut self, last: &NativeStepOutcome) -> Refusal {
        let native = match last {
            NativeStepOutcome::Idle {
                deadlock_report: Some(rep),
                ..
            } => Some(rep.clone()),
            _ => self
                .jni_bridge
                .and_then(crate::policy::JniBridgeHost::native_thread_dump),
        };
        let detail = if self.jni_bridge_depth > 0 {
            "JNI callback stalled"
        } else {
            "deadlock"
        };
        self.thread_stall(detail, native.as_deref())
    }

    pub(crate) fn thread_stall(&mut self, detail: &'static str, native: Option<&str>) -> Refusal {
        let java = self.sandbox.as_ref().map_or_else(String::new, |sb| {
            sb.sched
                .dump_threads(self.cx.program, self.call_stack.last())
        });
        let native = native.map_or_else(String::new, |rep| format!("\nNative threads:\n{rep}"));
        let failure = Refusal::new(Reason::Unmodelled, detail).with_message(format!(
            "cooperative thread {detail} at {} ms (JNI depth {})\nJava threads:\n{java}{native}",
            self.sandbox_now_ms(),
            self.jni_bridge_depth
        ));
        if self.jni_bridge_depth > 0 {
            if let Some(sb) = &mut self.sandbox {
                sb.sched.bridge_stall.get_or_insert(failure);
            }
        }
        failure
    }

    /// The bridge normally falls back to native models for unmodelled JNI calls.
    /// A stalled callback is conclusive and must survive the round trip, even
    /// when a nested native call would otherwise return a default value.
    pub(crate) fn check_bridge_stall(&mut self) -> EvalResult<()> {
        if let Some(sb) = &mut self.sandbox {
            if let Some(failure) = sb.sched.bridge_stall {
                if self.jni_bridge_depth == 0 {
                    sb.sched.bridge_stall = None;
                }
                return Err(failure);
            }
        }
        Ok(())
    }

    fn is_scheduler_root(&self, tid: u64) -> bool {
        tid == 1
            || self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.sched.threads.get(&tid))
                .is_some_and(|t| t.callback_tid.is_some())
    }

    /// Executes the currently active `JavaThread` for up to one quantum until it returns,
    /// suspends, yields, hits quantum expiry, or terminates.
    fn step_active_thread(&mut self) -> EvalResult<ActiveStepDone> {
        let active_tid = self.sandbox.as_ref().map_or(1, |sb| sb.sched.active_tid);

        // 1. Materialize initial entry frame if this is a freshly started worker thread.
        let pending_entry = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.sched.threads.get_mut(&active_tid))
            .and_then(|t| t.pending_entry.take());
        if let Some(entry) = pending_entry {
            match self.launch_thread_entry(active_tid, entry)? {
                LaunchResult::Pushed => {}
                LaunchResult::Done(ret_opt) => {
                    self.complete_worker_exit(active_tid, Ok(ret_opt))?;
                    return Ok(ActiveStepDone::ParkedOrExited);
                }
                LaunchResult::Threw(refusal) => {
                    self.complete_worker_exit(active_tid, Err(refusal))?;
                    return Ok(ActiveStepDone::ParkedOrExited);
                }
                LaunchResult::Parked => return Ok(ActiveStepDone::ParkedOrExited),
                LaunchResult::YieldedToChild(c) => return Ok(ActiveStepDone::YieldedToChild(c)),
            }
        }

        // 2. Deliver any pending ResumeOutcome from a blocking wait wakeup.
        let resume = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.sched.threads.get_mut(&active_tid))
            .and_then(|t| t.resume_outcome.take().map(|o| (o, t.resume_dst.take())));
        // A direct JNI call to a framework wait has no invoke instruction or
        // destination register. Return its outcome straight to the native caller.
        let direct = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.sched.threads.get(&active_tid))
            .is_some_and(|t| t.callback_tid.is_some() && t.frames.is_empty());
        if let Some((outcome, dst)) = resume {
            match outcome {
                ResumeOutcome::Continue => {}
                ResumeOutcome::Value(val) => {
                    if direct {
                        return Ok(ActiveStepDone::RootReturned(Some(val)));
                    }
                    if let Some(dst_v) = dst {
                        if let Some(sb) = &mut self.sandbox {
                            if let Some(frame) = sb
                                .sched
                                .threads
                                .get_mut(&active_tid)
                                .and_then(|t| t.frames.last_mut())
                            {
                                frame_write(&mut frame.regs, dst_v, val);
                            }
                        }
                    }
                }
                ResumeOutcome::ThrowInterrupted => {
                    self.clear_current_thread_interrupt();
                    let err: EvalResult<()> =
                        self.throw_java("Ljava/lang/InterruptedException;", None);
                    if let Err(r) = err {
                        if !self.unwind_active_exception(active_tid, r)? {
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    }
                }
                ResumeOutcome::ThrowTimeout => {
                    let err: EvalResult<()> =
                        self.throw_java("Ljava/util/concurrent/TimeoutException;", None);
                    if let Err(r) = err {
                        if !self.unwind_active_exception(active_tid, r)? {
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    }
                }
                ResumeOutcome::ThrowCancellation => {
                    let err: EvalResult<()> =
                        self.throw_java("Ljava/util/concurrent/CancellationException;", None);
                    if let Err(r) = err {
                        if !self.unwind_active_exception(active_tid, r)? {
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    }
                }
                ResumeOutcome::ThrowFutureException(cause) => {
                    let err = self.throw_execution_exception(cause);
                    if let Err(r) = err {
                        if !self.unwind_active_exception(active_tid, r)? {
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    }
                }
            }
        }

        if direct {
            return Ok(ActiveStepDone::RootReturned(None));
        }

        // 3. If thread has no frames left and is in a Looper.loop(), pull next due message.
        if self.active_frame_count(active_tid) == 0 {
            match self.try_pump_active_looper(active_tid)? {
                LooperPumpOutcome::Pushed => {}
                LooperPumpOutcome::Parked => return Ok(ActiveStepDone::ParkedOrExited),
                LooperPumpOutcome::Quit | LooperPumpOutcome::NotLooper => {
                    self.complete_worker_exit(active_tid, Ok(None))?;
                    return Ok(ActiveStepDone::ParkedOrExited);
                }
            }
        }

        // 4. Flat bytecode stepping loop up to `quantum` instructions (when other work exists).
        let quantum = self
            .sandbox
            .as_ref()
            .map_or(DEFAULT_JAVA_QUANTUM, |sb| sb.sched.quantum.max(1));
        let mut steps_in_quantum = 0usize;

        loop {
            // Check preemption boundary when another thread or native worker is runnable.
            let should_preempt = steps_in_quantum >= quantum
                && self.sandbox.as_ref().is_some_and(|sb| {
                    sb.sched.has_other_runnable()
                        || (self.jni_bridge.is_some() && sb.sched.native_may_have_work)
                });
            if should_preempt {
                return Ok(ActiveStepDone::QuantumExpired);
            }

            // Pop top frame temporarily out of `threads[active_tid].frames` to borrow `&mut self`
            // cleanly during instruction execution, then push it right back.
            let mut frame = {
                let Some(sb) = &mut self.sandbox else {
                    return refuse(Reason::Unmodelled, "missing sandbox");
                };
                let Some(f) = sb
                    .sched
                    .threads
                    .get_mut(&active_tid)
                    .and_then(|t| t.frames.pop())
                else {
                    // Frame stack emptied!
                    if self.is_scheduler_root(active_tid) {
                        return Ok(ActiveStepDone::RootReturned(None));
                    }
                    match self.try_pump_active_looper(active_tid)? {
                        LooperPumpOutcome::Pushed => continue,
                        LooperPumpOutcome::Parked => return Ok(ActiveStepDone::ParkedOrExited),
                        LooperPumpOutcome::Quit | LooperPumpOutcome::NotLooper => {
                            self.complete_worker_exit(active_tid, Ok(None))?;
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    }
                };
                f
            };

            let step = self.step_one_frame_inst(active_tid, &mut frame);
            steps_in_quantum += 1;
            if let Some(sb) = &mut self.sandbox {
                if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                    t.total_steps = t.total_steps.saturating_add(1);
                }
            }

            match step {
                Ok(FrameStep::Continue) => {
                    self.put_frame_back(active_tid, frame);
                }
                Ok(FrameStep::PushCallee(callee)) => {
                    self.put_frame_back(active_tid, frame);
                    self.push_frame_on_active(*callee);
                }
                Ok(FrameStep::Return(val_opt)) => {
                    let mut out = self.finalize_popped_frame(active_tid, frame, Ok(val_opt))?;
                    if let Some(sb) = &mut self.sandbox {
                        if let Some(caller) = sb
                            .sched
                            .threads
                            .get_mut(&active_tid)
                            .and_then(|t| t.frames.last_mut())
                        {
                            if let (Some(dst), Some(v)) = (out.caller_ret_dst, out.value.take()) {
                                frame_write(&mut caller.regs, dst, v);
                            }
                            continue;
                        }
                    }
                    // Bottom frame of this thread returned!
                    if self.is_scheduler_root(active_tid) {
                        return Ok(ActiveStepDone::RootReturned(out.value));
                    }
                    // If this thread is in a Looper.loop(), continue pumping messages!
                    if self.active_has_looper(active_tid) {
                        match self.try_pump_active_looper(active_tid)? {
                            LooperPumpOutcome::Pushed => continue,
                            LooperPumpOutcome::Parked => return Ok(ActiveStepDone::ParkedOrExited),
                            LooperPumpOutcome::Quit | LooperPumpOutcome::NotLooper => {
                                self.complete_worker_exit(active_tid, Ok(out.value))?;
                                return Ok(ActiveStepDone::ParkedOrExited);
                            }
                        }
                    }
                    self.complete_worker_exit(active_tid, Ok(out.value))?;
                    return Ok(ActiveStepDone::ParkedOrExited);
                }
                Ok(FrameStep::Suspend { reason, dst }) => {
                    self.put_frame_back(active_tid, frame);
                    if let Some(sb) = &mut self.sandbox {
                        if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                            t.resume_dst = dst;
                            t.state = JavaThreadState::Blocked(reason);
                        }
                    }
                    return Ok(ActiveStepDone::ParkedOrExited);
                }
                Ok(FrameStep::Yield) => {
                    self.put_frame_back(active_tid, frame);
                    return Ok(ActiveStepDone::QuantumExpired);
                }
                Ok(FrameStep::SpawnAndYield { child_tid }) => {
                    self.put_frame_back(active_tid, frame);
                    return Ok(ActiveStepDone::YieldedToChild(child_tid));
                }
                Ok(FrameStep::EnterLooperLoop { looper }) => {
                    self.put_frame_back(active_tid, frame);
                    if let Some(sb) = &mut self.sandbox {
                        sb.sched
                            .looper_queues
                            .entry(looper)
                            .or_default()
                            .looping_tid = Some(active_tid);
                        if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                            t.looper_loop = Some(looper);
                        }
                    }
                    match self.try_pump_active_looper(active_tid)? {
                        LooperPumpOutcome::Parked => return Ok(ActiveStepDone::ParkedOrExited),
                        LooperPumpOutcome::Pushed
                        | LooperPumpOutcome::Quit
                        | LooperPumpOutcome::NotLooper => {}
                    }
                }
                Err(r) => {
                    self.put_frame_back(active_tid, frame);
                    if r.reason == Reason::Throws && self.pending_exception.is_some() {
                        if !self.unwind_active_exception(active_tid, r)? {
                            return Ok(ActiveStepDone::ParkedOrExited);
                        }
                    } else if self.is_scheduler_root(active_tid) {
                        return Err(self.annotate_active_refusal(r));
                    } else {
                        // Non-throw refusal on a worker thread terminates the worker cleanly.
                        self.complete_worker_exit(active_tid, Err(r))?;
                        return Ok(ActiveStepDone::ParkedOrExited);
                    }
                }
            }
        }
    }

    fn put_frame_back(&mut self, tid: u64, frame: EvalFrame) {
        if let Some(sb) = &mut self.sandbox {
            if let Some(t) = sb.sched.threads.get_mut(&tid) {
                t.frames.push(frame);
            }
        }
    }

    fn active_frame_count(&self, tid: u64) -> usize {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.sched.threads.get(&tid))
            .map_or(0, |t| t.frames.len())
    }

    fn active_has_looper(&self, tid: u64) -> bool {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.sched.threads.get(&tid))
            .is_some_and(|t| t.looper_loop.is_some())
    }

    fn annotate_active_refusal(&mut self, r: Refusal) -> Refusal {
        let Some(top) = self.call_stack.last() else {
            return r;
        };
        let at = top.at;
        let m = top.method;
        let label = self.names(m).map_or_else(
            |_| format!("method#{m:?}"),
            |n| format!("{}->{}{}", n.class, n.name, n.desc),
        );
        r.with_frame(|| format!("{label} @pc 0x{at:x}"))
    }

    /// Executes one instruction or block terminator in `frame`.
    fn step_one_frame_inst(
        &mut self,
        active_tid: u64,
        frame: &mut EvalFrame,
    ) -> EvalResult<FrameStep> {
        let ir = Rc::clone(&frame.ir);
        let b = ir
            .block(frame.block)
            .ok_or_else(|| Refusal::new(Reason::Unmodelled, "block"))?;

        if !frame.entered_block {
            self.update_line(b.start.0);
            if let Some((pred, edge)) = frame.from {
                self.enter_phis(&ir, frame.block, pred, edge, &mut frame.regs)?;
            }
            frame.entered_block = true;
            frame.inst_idx = 0;
        }

        // Skip leading phis.
        while let Some(&inst_id) = b.insts.get(frame.inst_idx) {
            let inst = ir
                .inst(inst_id)
                .copied()
                .ok_or_else(|| Refusal::new(Reason::Unmodelled, "instruction"))?;
            if inst.op.is_phi() {
                frame.inst_idx += 1;
                continue;
            }
            self.update_line(inst.at.0);

            if let Op::Exception { dst } = inst.op {
                self.charge(1)?;
                let Some(exc) = frame.active_exception.take() else {
                    return refuse(Reason::Unmodelled, "handler entry");
                };
                frame_write(&mut frame.regs, dst, exc);
                frame.inst_idx += 1;
                return Ok(FrameStep::Continue);
            }

            if let Op::MonitorEnter { obj } = inst.op {
                self.charge(1)?;
                let o = frame_read(&frame.regs, obj)?;
                match o {
                    v if v.is_null() => {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "monitor on null",
                        );
                    }
                    EvalValue::Ref(id) => {
                        let key = MonitorKey::Object(id);
                        let acquired = self.sandbox.as_mut().is_none_or(|sb| {
                            sb.sched
                                .monitor_enter(key, active_tid, MonitorWaitKind::Inst)
                        });
                        if acquired {
                            frame.inst_idx += 1;
                            return Ok(FrameStep::Continue);
                        }
                        return Ok(FrameStep::Suspend {
                            reason: WaitReason::Monitor {
                                key,
                                kind: MonitorWaitKind::Inst,
                            },
                            dst: None,
                        });
                    }
                    EvalValue::Class(ref desc) => {
                        if let Some(ty) = self.cx.program.symbols().lookup_type(desc) {
                            let key = MonitorKey::Class(ty);
                            let acquired = self.sandbox.as_mut().is_none_or(|sb| {
                                sb.sched
                                    .monitor_enter(key, active_tid, MonitorWaitKind::Inst)
                            });
                            if acquired {
                                frame.inst_idx += 1;
                                return Ok(FrameStep::Continue);
                            }
                            return Ok(FrameStep::Suspend {
                                reason: WaitReason::Monitor {
                                    key,
                                    kind: MonitorWaitKind::Inst,
                                },
                                dst: None,
                            });
                        }
                        frame.inst_idx += 1;
                        return Ok(FrameStep::Continue);
                    }
                    _ => {
                        frame.inst_idx += 1;
                        return Ok(FrameStep::Continue);
                    }
                }
            }

            if let Op::MonitorExit { obj } = inst.op {
                self.charge(1)?;
                let o = frame_read(&frame.regs, obj)?;
                match o {
                    v if v.is_null() => {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "monitor on null",
                        );
                    }
                    EvalValue::Ref(id) => {
                        let key = MonitorKey::Object(id);
                        if let Some(sb) = &mut self.sandbox {
                            if sb.sched.monitor_exit(key, active_tid).is_err() {
                                return self
                                    .throw_java("Ljava/lang/IllegalMonitorStateException;", None);
                            }
                        }
                    }
                    EvalValue::Class(ref desc) => {
                        if let Some(ty) = self.cx.program.symbols().lookup_type(desc) {
                            let key = MonitorKey::Class(ty);
                            if let Some(sb) = &mut self.sandbox {
                                if sb.sched.monitor_exit(key, active_tid).is_err() {
                                    return self.throw_java(
                                        "Ljava/lang/IllegalMonitorStateException;",
                                        None,
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
                frame.inst_idx += 1;
                return Ok(FrameStep::Continue);
            }

            if let Op::Invoke {
                dst,
                kind,
                target,
                args,
            } = inst.op
            {
                let InvokeTarget::Method(m) = target else {
                    return refuse(Reason::Unmodelled, "call target");
                };
                let argv: Vec<EvalValue> = ir
                    .operands_of(args)
                    .iter()
                    .map(|&a| frame_read(&frame.regs, a))
                    .collect::<EvalResult<_>>()?;
                self.charge(1)?;
                let prev = self.allow_trampoline;
                self.allow_trampoline = true;
                self.coop_signal = None;
                let res = self.invoke_inner(kind, m, &argv);
                self.allow_trampoline = prev;

                match res {
                    Ok(out) => {
                        if let (Some(d), Some(v)) = (dst, out) {
                            frame_write(&mut frame.regs, d, v);
                        }
                        frame.inst_idx += 1;
                        return Ok(FrameStep::Continue);
                    }
                    Err(r) if r.is_coop_trampoline() => {
                        let Some(sig) = self.coop_signal.take() else {
                            return refuse(Reason::Unmodelled, "empty cooperative trampoline");
                        };
                        return match sig {
                            CoopSignal::PushFrame(mut callee) => {
                                callee.caller_ret_dst = dst;
                                frame.inst_idx += 1;
                                Ok(FrameStep::PushCallee(callee))
                            }
                            CoopSignal::Suspend { reason, retry_inst } => {
                                if !retry_inst {
                                    frame.inst_idx += 1;
                                }
                                Ok(FrameStep::Suspend {
                                    reason,
                                    dst: if retry_inst { None } else { dst },
                                })
                            }
                            CoopSignal::Yield => {
                                frame.inst_idx += 1;
                                Ok(FrameStep::Yield)
                            }
                            CoopSignal::SpawnAndYield {
                                child_tid,
                                caller_ret,
                            } => {
                                if let (Some(d), Some(v)) = (dst, caller_ret) {
                                    frame_write(&mut frame.regs, d, v);
                                }
                                frame.inst_idx += 1;
                                Ok(FrameStep::SpawnAndYield { child_tid })
                            }
                            CoopSignal::EnterLooperLoop { looper } => {
                                frame.inst_idx += 1;
                                Ok(FrameStep::EnterLooperLoop { looper })
                            }
                        };
                    }
                    Err(e) => return Err(e),
                }
            }

            // All other non-invoke instructions delegate directly to the existing `exec`.
            self.exec(ir.method, &ir, &inst, &mut frame.regs)?;
            frame.inst_idx += 1;
            return Ok(FrameStep::Continue);
        }

        // End of block instructions: evaluate terminator.
        frame.active_exception = None;
        self.charge(1)?;
        if let Some(at) = b.term_at {
            self.update_line(at.0);
        }
        let (next, edge) = match b.term {
            Terminator::Goto(t) => (
                t,
                if b.term_at.is_some() {
                    EdgeKind::Jump
                } else {
                    EdgeKind::Fallthrough
                },
            ),
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                let taken = self.condition(
                    cond,
                    &frame_read(&frame.regs, lhs)?,
                    rhs.map(|r| frame_read(&frame.regs, r))
                        .transpose()?
                        .as_ref(),
                )?;
                if taken {
                    (then_, EdgeKind::IfTrue)
                } else {
                    (else_, EdgeKind::IfFalse)
                }
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let k = match frame_read(&frame.regs, key)? {
                    EvalValue::I32(k) => k,
                    EvalValue::Opaque(_) => return refuse(Reason::Opaque, "switch on opaque"),
                    _ => return refuse(Reason::Unmodelled, "switch key"),
                };
                let t = ir
                    .switch_table(table)
                    .ok_or_else(|| Refusal::new(Reason::Unmodelled, "switch table"))?;
                match t.cases.iter().find(|c| c.key == k) {
                    Some(c) => (c.target, EdgeKind::Switch(k)),
                    None => (default, EdgeKind::SwitchDefault),
                }
            }
            Terminator::Return(v) => {
                let Some(v) = v else {
                    return Ok(FrameStep::Return(None));
                };
                let mut value = frame_read(&frame.regs, v)?;
                if matches!(value, EvalValue::Par(_)) {
                    return refuse(Reason::Opaque, "parity value returned");
                }
                if frame.ret_is_ref && value.is_null() {
                    value = EvalValue::Null;
                }
                return Ok(FrameStep::Return(Some(value)));
            }
            Terminator::Throw(v) => {
                let val = frame_read(&frame.regs, v)?;
                if val.is_null() {
                    let stack = self.capture_stack();
                    let npe = self.heap.alloc(Obj::Exception {
                        class: Box::from("Ljava/lang/NullPointerException;"),
                        message: None,
                        message_known: false,
                        cause: None,
                        stack,
                    })?;
                    self.pending_exception = Some(npe);
                    return refuse(Reason::Throws, "throw null");
                } else if let EvalValue::Ref(id) = val {
                    if self.is_throwable_obj(id)? {
                        self.pending_exception = Some(id);
                        return refuse(Reason::Throws, "throw");
                    }
                    return refuse(Reason::Unmodelled, "throw non-throwable");
                } else if matches!(val, EvalValue::Opaque(_)) {
                    return refuse(Reason::Opaque, "throw opaque");
                }
                return refuse(Reason::Unmodelled, "throw");
            }
            Terminator::Unreachable => return refuse(Reason::Unmodelled, "unreachable"),
        };

        frame.from = Some((frame.block, edge));
        frame.block = next;
        frame.entered_block = false;
        frame.inst_idx = 0;
        Ok(FrameStep::Continue)
    }

    /// Cleans up a popped `EvalFrame`: releases `sync_monitor`, pops `call_stack`/`stack`/
    /// `wired_active`, fires `after_hook` / `trace_end` / `maybe_capture_call`, and recycles `regs`.
    fn finalize_popped_frame(
        &mut self,
        active_tid: u64,
        mut frame: EvalFrame,
        mut result: EvalResult<Option<EvalValue>>,
    ) -> EvalResult<FinalizedReturn> {
        if let Some(key) = frame.sync_monitor {
            if let Some(sb) = &mut self.sandbox {
                let _ = sb.sched.monitor_exit(key, active_tid);
            }
        }
        self.call_stack.pop();
        self.stack.pop();
        if frame.pop_wired_active {
            self.wired_active.pop();
        }
        if frame.discard_return && result.is_ok() {
            result = Ok(None);
        }
        if let Some((names, call)) = frame.after_hook.take() {
            result = self.run_after_hook(Some(call), &names, result);
        }
        self.trace_end(frame.trace_idx, &result);
        if let (Ok(ret_opt), Some((names, args))) = (&result, &frame.capture_meta) {
            self.maybe_capture_call(names, args, ret_opt.as_ref());
        }
        frame.regs.clear();
        if self.frame_pool.len() < 64 {
            self.frame_pool.push(frame.regs);
        }
        let caller_ret_dst = frame.caller_ret_dst;
        match result {
            Ok(value) => Ok(FinalizedReturn {
                caller_ret_dst,
                value,
            }),
            Err(e) => Err(e),
        }
    }

    /// Unwinds a thrown exception (`self.pending_exception`) through the explicit `EvalFrame`
    /// stack of `active_tid`. Returns `Ok(true)` if caught inside `active_tid`, `Ok(false)` if
    /// uncaught on a worker thread (worker exited cleanly), or `Err(refusal)` if uncaught on main.
    fn unwind_active_exception(&mut self, active_tid: u64, refusal: Refusal) -> EvalResult<bool> {
        let Some(exc_id) = self.pending_exception.take() else {
            return Err(refusal);
        };

        loop {
            let mut frame = {
                let Some(sb) = &mut self.sandbox else {
                    self.pending_exception = Some(exc_id);
                    return Err(refusal);
                };
                let Some(f) = sb
                    .sched
                    .threads
                    .get_mut(&active_tid)
                    .and_then(|t| t.frames.pop())
                else {
                    break;
                };
                f
            };

            let ir = Rc::clone(&frame.ir);
            let catches = ir
                .block(frame.block)
                .map_or(&[][..], |b| b.catches.as_slice());
            self.log_thrown(exc_id, ir.method, catches.is_empty());

            if self.policy.allow_catch_unwinding {
                let mut matched = None;
                for c in catches {
                    self.charge(1)?;
                    let hits = match c.ty {
                        None => true,
                        Some(catch_ty) => self.exception_matches_id(exc_id, catch_ty)?,
                    };
                    if hits {
                        matched = Some(*c);
                        break;
                    }
                }
                if let Some(c) = matched {
                    self.log_caught(exc_id, ir.method);
                    frame.active_exception = Some(EvalValue::Ref(exc_id));
                    frame.from = Some((frame.block, EdgeKind::Catch(c.ty)));
                    frame.block = c.handler;
                    frame.entered_block = false;
                    frame.inst_idx = 0;
                    self.put_frame_back(active_tid, frame);
                    return Ok(true);
                }
            }

            // Not caught in this frame: pop & clean up (releasing synchronized monitor!).
            let _ = self.finalize_popped_frame(active_tid, frame, Err(refusal));
        }

        // Uncaught at the bottom of the thread stack.
        self.pending_exception = Some(exc_id);
        if self.is_scheduler_root(active_tid) {
            return Err(refusal);
        }
        self.complete_worker_exit(active_tid, Err(refusal))?;
        Ok(false)
    }

    fn launch_thread_entry(
        &mut self,
        active_tid: u64,
        entry: ThreadEntry,
    ) -> EvalResult<LaunchResult> {
        let call = match entry {
            ThreadEntry::Call(call) => call,
            ThreadEntry::FutureTask {
                task_obj,
                task_handle,
            } => {
                let work = crate::registry::concurrent::take_future_work(&task_handle)?;
                let Some(work) = work else {
                    return Ok(LaunchResult::Done(None));
                };
                if let Some(sb) = &mut self.sandbox {
                    if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                        t.future_completion = Some((task_obj, task_handle));
                    }
                }
                let is_callable = matches!(
                    self.instance_of(&work, "Ljava/util/concurrent/Callable;"),
                    Ok(true)
                );
                if is_callable {
                    VirtualCall {
                        receiver: work,
                        method_name: "call",
                        desc: "()Ljava/lang/Object;",
                        args: Vec::new(),
                    }
                } else {
                    VirtualCall::run(work)
                }
            }
        };

        let Some(class) = self.heap.runtime_desc(&call.receiver) else {
            return refuse(Reason::Unmodelled, "thread entry receiver class");
        };
        let mut args = vec![call.receiver];
        args.extend(call.args);
        let prev = self.allow_trampoline;
        self.allow_trampoline = true;
        self.coop_signal = None;
        let res = self.dispatch_member(&class, call.method_name, call.desc, false, &args);
        self.allow_trampoline = prev;

        match res {
            Ok(v) => Ok(LaunchResult::Done(v)),
            Err(r) if r.is_coop_trampoline() => {
                let Some(sig) = self.coop_signal.take() else {
                    return Ok(LaunchResult::Done(None));
                };
                match sig {
                    CoopSignal::PushFrame(frame) => {
                        self.push_frame_on_active(*frame);
                        Ok(LaunchResult::Pushed)
                    }
                    CoopSignal::EnterLooperLoop { looper } => {
                        if let Some(sb) = &mut self.sandbox {
                            sb.sched
                                .looper_queues
                                .entry(looper)
                                .or_default()
                                .looping_tid = Some(active_tid);
                            if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                                t.looper_loop = Some(looper);
                            }
                        }
                        match self.try_pump_active_looper(active_tid)? {
                            LooperPumpOutcome::Pushed => Ok(LaunchResult::Pushed),
                            LooperPumpOutcome::Parked => Ok(LaunchResult::Parked),
                            LooperPumpOutcome::Quit | LooperPumpOutcome::NotLooper => {
                                Ok(LaunchResult::Done(None))
                            }
                        }
                    }
                    CoopSignal::SpawnAndYield { child_tid, .. } => {
                        Ok(LaunchResult::YieldedToChild(child_tid))
                    }
                    CoopSignal::Suspend { reason, .. } => {
                        if let Some(sb) = &mut self.sandbox {
                            if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                                t.state = JavaThreadState::Blocked(reason);
                            }
                        }
                        Ok(LaunchResult::Parked)
                    }
                    CoopSignal::Yield => Ok(LaunchResult::Done(None)),
                }
            }
            Err(r) => Ok(LaunchResult::Threw(r)),
        }
    }

    fn try_pump_active_looper(&mut self, active_tid: u64) -> EvalResult<LooperPumpOutcome> {
        let Some(looper) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.sched.threads.get(&active_tid))
            .and_then(|t| t.looper_loop)
        else {
            return Ok(LooperPumpOutcome::NotLooper);
        };
        loop {
            self.charge(1)?;
            let now_ms = self.sandbox_now_ms();
            let next_msg = {
                let Some(sb) = &mut self.sandbox else {
                    return Ok(LooperPumpOutcome::Quit);
                };
                let q = sb.sched.looper_queues.entry(looper).or_default();
                if let Some(pos) = q.messages.iter().position(|m| m.due_ms <= now_ms) {
                    q.messages.remove(pos)
                } else if q.quit {
                    q.looping_tid = None;
                    return Ok(LooperPumpOutcome::Quit);
                } else {
                    if let Some(t) = sb.sched.threads.get_mut(&active_tid) {
                        t.state = JavaThreadState::Blocked(WaitReason::LooperIdle { looper });
                    }
                    return Ok(LooperPumpOutcome::Parked);
                }
            };
            let Some(msg) = next_msg else {
                return Ok(LooperPumpOutcome::Parked);
            };
            return match self.launch_thread_entry(active_tid, ThreadEntry::Call(msg.call))? {
                LaunchResult::Pushed | LaunchResult::YieldedToChild(_) => {
                    Ok(LooperPumpOutcome::Pushed)
                }
                LaunchResult::Done(_) => continue,
                LaunchResult::Parked => Ok(LooperPumpOutcome::Parked),
                LaunchResult::Threw(r) => Err(r),
            };
        }
    }

    fn complete_worker_exit(
        &mut self,
        tid: u64,
        outcome: EvalResult<Option<EvalValue>>,
    ) -> EvalResult<()> {
        let (future_comp, thread_obj) = {
            let Some(sb) = &mut self.sandbox else {
                return Ok(());
            };
            let fc = sb
                .sched
                .threads
                .get_mut(&tid)
                .and_then(|t| t.future_completion.take());
            let obj = sb
                .sched
                .threads
                .get(&tid)
                .map_or(EvalValue::Null, |t| t.obj.clone());
            (fc, obj)
        };

        if let Some((task_id, task_handle)) = future_comp {
            match outcome {
                Ok(v) => {
                    let final_val =
                        crate::registry::concurrent::complete_future_ok(&task_handle, v)?;
                    if let Some(sb) = &mut self.sandbox {
                        sb.sched
                            .wake_future(task_id, &ResumeOutcome::Value(final_val));
                    }
                }
                Err(r) if r.reason == Reason::Throws => {
                    if let Some(exc_id) = self.pending_exception.take() {
                        crate::registry::concurrent::complete_future_throw(&task_handle, exc_id)?;
                        if let Some(sb) = &mut self.sandbox {
                            sb.sched
                                .wake_future(task_id, &ResumeOutcome::ThrowFutureException(exc_id));
                        }
                    }
                }
                Err(_) => {}
            }
        } else if let Err(refusal) = outcome {
            if refusal.reason == Reason::Throws {
                if let Some(exc) = self.pending_exception.take() {
                    self.deliver_uncaught_exception(&thread_obj, exc)?;
                }
            }
        }

        if let Some(sb) = &mut self.sandbox {
            sb.sched.release_all_monitors_of(tid);
            if let Some(t) = sb.sched.threads.get_mut(&tid) {
                t.state = JavaThreadState::Exited;
                t.frames.clear();
                t.call_stack.clear();
                t.method_stack.clear();
                t.wired_active.clear();
            }
            sb.sched.run_queue.retain(|&q| q != tid);
            sb.sched.wake_joiners(tid);
        }
        Ok(())
    }

    fn clear_current_thread_interrupt(&mut self) {
        if let Ok(t) = self.current_thread() {
            if let Some(h) = self.native_of::<crate::registry::thread::Thread>(&t) {
                let _ = crate::registry::thread::clear_thread_interrupt(&h);
            }
        }
    }

    fn throw_execution_exception(&mut self, cause: ObjId) -> EvalResult<Option<EvalValue>> {
        let text = self
            .heap
            .exception_info(cause)
            .map(|i| crate::jdk::stack::format_throwable(&i.class, i.message.as_deref()));
        let stack = self.capture_stack();
        let id = self.heap.alloc(Obj::Exception {
            class: "Ljava/util/concurrent/ExecutionException;".into(),
            message: text.map(String::into_boxed_str),
            message_known: true,
            cause: Some(cause),
            stack,
        })?;
        self.pending_exception = Some(id);
        refuse(Reason::Throws, "ExecutionException")
    }

    /// Handles `java.lang.Object.wait / notify / notifyAll` in sandbox mode.
    pub(crate) fn try_object_monitor_call(
        &mut self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        let is_wait = name == "wait" && matches!(desc, "()V" | "(J)V" | "(JI)V");
        let is_notify = matches!(name, "notify" | "notifyAll") && desc == "()V";
        if !is_wait && !is_notify {
            return None;
        }
        let key = match recv {
            EvalValue::Ref(id) => MonitorKey::Object(*id),
            EvalValue::Class(cls) => match self.cx.program.symbols().lookup_type(cls) {
                Some(ty) => MonitorKey::Class(ty),
                None => return Some(Ok(None)),
            },
            _ => return None,
        };
        if let Err(e) = self.charge(1) {
            return Some(Err(e));
        }
        let tid = self.current_java_tid();

        if is_notify {
            let all = name == "notifyAll";
            let ok = self
                .sandbox
                .as_mut()
                .is_some_and(|sb| sb.sched.object_notify(key, tid, all).is_ok());
            return Some(if ok {
                Ok(None)
            } else {
                self.throw_java(
                    "Ljava/lang/IllegalMonitorStateException;",
                    Some("object not locked by thread before notify()"),
                )
            });
        }

        // wait(), wait(long timeout), wait(long timeout, int nanos)
        let timeout_ms = match desc {
            "(J)V" => match args.get(1) {
                Some(EvalValue::I64(ms)) => *ms,
                _ => return Some(refuse(Reason::Unmodelled, "Object.wait timeout")),
            },
            "(JI)V" => {
                let ms = match args.get(1) {
                    Some(EvalValue::I64(ms)) => *ms,
                    _ => return Some(refuse(Reason::Unmodelled, "Object.wait timeout")),
                };
                let nanos = match args.get(2) {
                    Some(EvalValue::I32(n)) => *n,
                    _ => return Some(refuse(Reason::Unmodelled, "Object.wait nanos")),
                };
                if !(0..=999_999).contains(&nanos) {
                    return Some(self.throw_java(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("nanosecond timeout value out of range"),
                    ));
                }
                if nanos > 0 && (0..i64::MAX).contains(&ms) {
                    ms + 1
                } else {
                    ms
                }
            }
            _ => 0,
        };
        if timeout_ms < 0 {
            return Some(self.throw_java(
                "Ljava/lang/IllegalArgumentException;",
                Some("timeout value is negative"),
            ));
        }
        if !self.allow_trampoline {
            return Some(refuse(
                Reason::Unmodelled,
                "Object.wait inside non-preemptible callback",
            ));
        }
        let deadline_ms =
            (timeout_ms > 0).then(|| self.sandbox_now_ms().saturating_add(timeout_ms));
        let Some(Ok(saved_count)) = self
            .sandbox
            .as_mut()
            .map(|sb| sb.sched.object_wait_release(key, tid, deadline_ms))
        else {
            return Some(self.throw_java(
                "Ljava/lang/IllegalMonitorStateException;",
                Some("object not locked by thread before wait()"),
            ));
        };
        self.coop_signal = Some(CoopSignal::Suspend {
            reason: WaitReason::ObjectWait {
                key,
                saved_count,
                deadline_ms,
            },
            retry_inst: false,
        });
        Some(Err(Refusal::coop_trampoline()))
    }
}

enum ActiveStepDone {
    RootReturned(Option<EvalValue>),
    QuantumExpired,
    YieldedToChild(u64),
    ParkedOrExited,
}

enum LaunchResult {
    Pushed,
    Done(Option<EvalValue>),
    Threw(Refusal),
    Parked,
    YieldedToChild(u64),
}

enum LooperPumpOutcome {
    Pushed,
    Parked,
    Quit,
    NotLooper,
}

enum FrameStep {
    Continue,
    PushCallee(Box<EvalFrame>),
    Return(Option<EvalValue>),
    Suspend {
        reason: WaitReason,
        dst: Option<ValueId>,
    },
    Yield,
    SpawnAndYield {
        child_tid: u64,
    },
    EnterLooperLoop {
        looper: ObjId,
    },
}

struct FinalizedReturn {
    caller_ret_dst: Option<ValueId>,
    value: Option<EvalValue>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_wait_reacquires_every_hold_before_throwing() {
        let mut sched = JavaScheduler::default();
        sched.ensure_main(EvalValue::Null);
        let key = MonitorKey::Object(ObjId(1));
        for _ in 0..2 {
            assert!(sched.monitor_enter(key, 1, MonitorWaitKind::Inst));
        }
        let saved_count = sched.object_wait_release(key, 1, None).unwrap();
        let main = sched.threads.get_mut(&1).unwrap();
        main.state = JavaThreadState::Blocked(WaitReason::ObjectWait {
            key,
            saved_count,
            deadline_ms: None,
        });
        assert!(sched.monitor_enter(key, 2, MonitorWaitKind::Inst));
        assert!(sched.interrupt_thread(1));
        assert_eq!(sched.pop_next_runnable(), None);
        sched.monitor_exit(key, 2).unwrap();
        assert_eq!(sched.pop_next_runnable(), Some(1));
        assert!(matches!(
            sched.threads.get(&1).unwrap().resume_outcome,
            Some(ResumeOutcome::ThrowInterrupted)
        ));
        sched.monitor_exit(key, 1).unwrap();
        sched.monitor_exit(key, 1).unwrap();
        assert!(sched.monitor_exit(key, 1).is_err());
    }
}
