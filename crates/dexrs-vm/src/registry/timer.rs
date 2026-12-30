//! `java.util.Timer` and `TimerTask`. A timer's thread is a thread of [`crate::sched`] that
//! waits as a `Looper` does. Its one message is the time of the task due next, and each delivery
//! is one round of `TimerThread.mainLoop`.

use super::builtins::make_native;
use super::support::{Handled, IAE, ISE, arg, long, lost_state, ret_bool, ret_int, void, with};
use super::thread::{Thread, start_timer_thread};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sched::{CoopSignal, LooperMessage, VirtualCall};
use crate::value::{EvalValue, ObjId};

/// The state of a `Timer`.
#[derive(Debug)]
pub struct Timer {
    thread: EvalValue,
    /// The scheduler's id of `thread`.
    tid: u64,
    cancelled: bool,
    /// The tasks, in the order they were scheduled.
    queue: Vec<EvalValue>,
}

native_object!(Timer, _s => "Ljava/util/Timer;");

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Virgin,
    Scheduled,
    Executed,
    Cancelled,
}

/// The state of a `TimerTask`.
#[derive(Debug)]
pub struct TimerTask {
    state: State,
    /// Wall time of the next run.
    next: i64,
    /// 0 for one run, positive for a fixed rate, negative for a fixed delay.
    period: i64,
}

native_object!(TimerTask, _s => "Ljava/util/TimerTask;");

fn timer_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let named = desc.starts_with("(Ljava/lang/String;");
    let name = if named {
        ev.read_str_req(&arg(args, 1), "Timer name")?
    } else {
        let android = &mut ev.sandbox.as_mut().ok_or_else(lost_state)?.android;
        android.timers_made += 1;
        format!("Timer-{}", android.timers_made - 1)
    };
    let daemon = desc.ends_with("Z)V") && super::support::int(args, args.len() - 1)? != 0;
    let (thread, tid) = start_timer_thread(ev, recv, name, daemon)?;
    let timer = Timer {
        thread,
        tid,
        cancelled: false,
        queue: Vec::new(),
    };
    ev.init_native_obj(recv, make_native(timer))
}

fn task_state(ev: &Evaluator<'_, '_>, task: &EvalValue) -> EvalResult<NativeHandle> {
    ev.native_of::<TimerTask>(task).ok_or(Refusal::new(
        Reason::Unmodelled,
        "TimerTask without its constructor",
    ))
}

/// The position and time of the task due first.
fn earliest(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<Option<(usize, i64)>> {
    let queue = with::<Timer, _>(h, |t| t.queue.clone())?;
    ev.charge(queue.len() as u64)?;
    let mut best: Option<(usize, i64)> = None;
    for (at, task) in queue.iter().enumerate() {
        let next = with::<TimerTask, _>(&task_state(ev, task)?, |t| t.next)?;
        if best.is_none_or(|(_, first)| next < first) {
            best = Some((at, next));
        }
    }
    Ok(best)
}

/// Has the timer's thread wait for the task due first, or without a limit.
fn arm(ev: &mut Evaluator<'_, '_>, id: ObjId, h: &NativeHandle) -> EvalResult<()> {
    let next = earliest(ev, h)?;
    let thread = with::<Timer, _>(h, |t| t.thread.clone())?;
    let sched = &mut ev.sandbox.as_mut().ok_or_else(lost_state)?.sched;
    let waits = &mut sched.looper_queues.entry(id).or_default().messages;
    waits.clear();
    waits.extend(next.map(|(_, due_ms)| LooperMessage {
        call: VirtualCall {
            receiver: thread,
            method_name: "mainLoop",
            desc: "()V",
            args: Vec::new(),
        },
        due_ms,
    }));
    Ok(())
}

/// One round of `TimerThread.mainLoop()`: runs the first task if its time has come.
fn main_loop(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let timer = with::<Thread, _>(h, |t| t.target().clone())?;
    let id = ev.object_id(&timer)?;
    let h = ev.native_of::<Timer>(&timer).ok_or_else(lost_state)?;
    let now = ev.sandbox_now_ms();
    let Some((at, due)) = earliest(ev, &h)?.filter(|(_, due)| *due <= now) else {
        arm(ev, id, &h)?;
        return void();
    };
    let task = with::<Timer, _>(&h, |t| t.queue.get(at).cloned())?.ok_or_else(lost_state)?;
    let (runs, again) = with::<TimerTask, _>(&task_state(ev, &task)?, |t| {
        if t.state == State::Cancelled {
            return (false, false);
        }
        if t.period == 0 {
            t.state = State::Executed;
            return (true, false);
        }
        let from = if t.period < 0 { now } else { due };
        t.next = from.saturating_add(t.period.saturating_abs());
        (true, true)
    })?;
    if !again {
        with::<Timer, _>(&h, |t| t.queue.remove(at))?;
    }
    arm(ev, id, &h)?;
    if !runs {
        return void();
    }
    ev.tail_call(&task, "run", "()V", &[])
}

fn schedule(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let now = ev.sandbox_now_ms();
    let dated = desc.contains("Ljava/util/Date;");
    if !dated && long(args, 2)? < 0 {
        return ev.throw_java(IAE, Some("Negative delay."));
    }
    let mut period = 0;
    if args.len() > 3 {
        period = long(args, 3)?;
        if period <= 0 {
            return ev.throw_java(IAE, Some("Non-positive period."));
        }
        if name == "schedule" {
            period = -period;
        }
    }
    let next = if dated {
        match ev.java_call(&arg(args, 2), "getTime", "()J", &[])? {
            Some(EvalValue::I64(ms)) => ms,
            _ => return refuse(Reason::Unmodelled, "time of a Date"),
        }
    } else {
        now.wrapping_add(long(args, 2)?)
    };
    if next < 0 {
        return ev.throw_java(IAE, Some("Illegal execution time."));
    }
    // An exception a task lets through ends the thread, and with it the timer.
    let (cancelled, tid) = with::<Timer, _>(h, |t| (t.cancelled, t.tid))?;
    let sched = &ev.sandbox.as_ref().ok_or_else(lost_state)?.sched;
    if cancelled || !sched.is_thread_alive(tid) {
        return ev.throw_java(ISE, Some("Timer already cancelled."));
    }
    let task = arg(args, 1);
    ev.object_id(&task)?;
    let fresh = with::<TimerTask, _>(&task_state(ev, &task)?, |t| {
        let fresh = t.state == State::Virgin;
        if fresh {
            *t = TimerTask {
                state: State::Scheduled,
                next,
                period,
            };
        }
        fresh
    })?;
    if !fresh {
        return ev.throw_java(ISE, Some("Task already scheduled or cancelled"));
    }
    with::<Timer, _>(h, |t| t.queue.push(task))?;
    arm(ev, id, h)?;
    // As `Thread.start()` does, a thread with work to do goes first.
    let woken = ev
        .sandbox
        .as_mut()
        .and_then(|sb| sb.sched.wake_looper(id, now));
    match woken {
        Some(child_tid) if ev.allow_trampoline => {
            ev.coop_signal = Some(CoopSignal::SpawnAndYield {
                child_tid,
                caller_ret: None,
            });
            Err(Refusal::coop_trampoline())
        }
        _ => void(),
    }
}

class! {
    TIMER = "Ljava/util/Timer;" extends "Ljava/lang/Object;" implements [];
    new "()V" => timer_init;
    new "(Z)V" => timer_init;
    new "(Ljava/lang/String;)V" => timer_init;
    new "(Ljava/lang/String;Z)V" => timer_init;
    fn "schedule" "(Ljava/util/TimerTask;J)V" => schedule;
    fn "schedule" "(Ljava/util/TimerTask;Ljava/util/Date;)V" => schedule;
    fn "schedule" | "scheduleAtFixedRate" "(Ljava/util/TimerTask;JJ)V" => schedule;
    fn "schedule" | "scheduleAtFixedRate" "(Ljava/util/TimerTask;Ljava/util/Date;J)V" => schedule;
    fn "cancel" "()V" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        with::<Timer, _>(h, |t| {
            t.cancelled = true;
            t.queue.clear();
        })?;
        arm(ev, id, h)?;
        let now = ev.sandbox_now_ms();
        let sched = &mut ev.sandbox.as_mut().ok_or_else(lost_state)?.sched;
        sched.looper_queues.entry(id).or_default().quit = true;
        // The thread ends.
        sched.wake_looper(id, now);
        void()
    };
    fn "purge" "()I" => |ev, id, h, _, _, _| {
        let queue = with::<Timer, _>(h, |t| t.queue.clone())?;
        ev.charge(1 + queue.len() as u64)?;
        let mut kept = Vec::new();
        for task in &queue {
            let state = with::<TimerTask, _>(&task_state(ev, task)?, |t| t.state)?;
            if state != State::Cancelled {
                kept.push(task.clone());
            }
        }
        let gone = queue.len() - kept.len();
        with::<Timer, _>(h, |t| t.queue = kept)?;
        arm(ev, id, h)?;
        ret_int(i32::try_from(gone).unwrap_or(i32::MAX))
    };
}

class! {
    TIMER_THREAD = "Ljava/util/TimerThread;" extends "Ljava/lang/Thread;" implements [];
    fn "mainLoop" "()V" => main_loop;
}

class! {
    /// Abstract: `run()` is the app's.
    TIMER_TASK = "Ljava/util/TimerTask;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Runnable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(TimerTask {
            state: State::Virgin,
            next: 0,
            period: 0,
        }))
    };
    fn "cancel" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<TimerTask, _>(h, |t| {
            std::mem::replace(&mut t.state, State::Cancelled) == State::Scheduled
        })?)
    };
    fn "scheduledExecutionTime" "()J" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<TimerTask, _>(h, |t| {
            Some(EvalValue::I64(t.next.saturating_sub(t.period.saturating_abs())))
        })
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[&TIMER, &TIMER_THREAD, &TIMER_TASK];
