//! Wall-clock and CPU-time measurements for scale and budget tests.
//!
//! Budget tests on a shared or loaded host see noisy wall-clock times while process and thread
//! CPU times remain load-independent. On Linux, `/proc/self/stat` reports total process CPU
//! time across all threads (including exited ones, in `USER_HZ = 100` ticks of 10 ms) and
//! `/proc/thread-self/schedstat` reports the calling thread's CPU time in nanoseconds. On
//! other platforms the CPU readers return `None` and callers fall back to wall-clock time.
//!
//! Setting `DEXRS_STRICT_WALL_CLOCK=1` asks budget tests to assert their wall-clock budgets in
//! addition to their CPU-time budgets.

use std::time::{Duration, Instant};

/// Nanoseconds per Linux `/proc/<pid>/stat` clock tick (`USER_HZ = 100`).
const STAT_TICK_MS: u64 = 10;

/// Wall-clock and optional CPU-time durations measured over one span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured {
    /// Elapsed wall-clock time.
    pub wall: Duration,
    /// Elapsed CPU time, when the operating system exposes it.
    pub cpu: Option<Duration>,
}

impl Measured {
    /// CPU time when available, else wall-clock time.
    pub fn cpu_or_wall(self) -> Duration {
        self.cpu.unwrap_or(self.wall)
    }
}

/// A running measurement span capturing both wall-clock and CPU time.
#[derive(Debug, Clone, Copy)]
pub struct CpuTimer {
    wall: Instant,
    cpu: Option<Duration>,
    per_thread: bool,
}

impl CpuTimer {
    /// Starts a timer measuring wall-clock time and whole-process CPU time (summed across all
    /// threads, including `rayon` workers).
    pub fn start_process() -> Self {
        Self {
            wall: Instant::now(),
            cpu: process_cpu_time(),
            per_thread: false,
        }
    }

    /// Starts a timer measuring wall-clock time and calling-thread CPU time (falling back to
    /// whole-process CPU time if per-thread `schedstat` is unavailable).
    pub fn start_thread() -> Self {
        let cpu = thread_cpu_time();
        if cpu.is_some() {
            Self {
                wall: Instant::now(),
                cpu,
                per_thread: true,
            }
        } else {
            Self::start_process()
        }
    }

    /// Stops the timer and returns both wall-clock and CPU durations.
    pub fn finish(self) -> Measured {
        let wall = self.wall.elapsed();
        let end_cpu = if self.per_thread {
            thread_cpu_time()
        } else {
            process_cpu_time()
        };
        let cpu = self
            .cpu
            .zip(end_cpu)
            .map(|(start, end)| end.saturating_sub(start));
        Measured { wall, cpu }
    }
}

/// Total user + kernel CPU time accumulated by this process across all threads, or `None` when
/// unavailable.
pub fn process_cpu_time() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/stat").ok()?;
        parse_proc_stat_cpu(&text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// CPU time accumulated by the calling thread in nanoseconds, or `None` when unavailable.
pub fn thread_cpu_time() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        parse_schedstat_cpu(&text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Returns `true` when `DEXRS_STRICT_WALL_CLOCK` is enabled (`1`, `true`, `yes`, or `on`),
/// asking budget tests to also hard-gate on wall-clock duration.
pub fn strict_wall_clock() -> bool {
    std::env::var("DEXRS_STRICT_WALL_CLOCK").is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Parses `utime + stime` (fields 14 and 15, 1-indexed) from a `/proc/self/stat` line.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_proc_stat_cpu(text: &str) -> Option<Duration> {
    // Field 2 `(comm)` may contain spaces or parentheses, so anchor after the last `)`.
    let after_comm = text.rfind(')')?.checked_add(1)?;
    let rest = text.get(after_comm..)?;
    let mut fields = rest.split_whitespace();
    // Field 3 (`state`) is index 0; fields 14 (`utime`) and 15 (`stime`) are indices 11 and 12.
    let utime: u64 = fields.nth(11)?.parse().ok()?;
    let stime: u64 = fields.next()?.parse().ok()?;
    let ticks = utime.checked_add(stime)?;
    Some(Duration::from_millis(ticks.saturating_mul(STAT_TICK_MS)))
}

/// Parses the on-CPU nanosecond counter (field 0) from `/proc/thread-self/schedstat`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_schedstat_cpu(text: &str) -> Option<Duration> {
    let ns: u64 = text.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(ns))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_with_spaces_and_parens_in_comm() {
        let line = "42 (my (odd) proc) R 1 2 3 0 -1 0 10 0 20 0 123 45 0 0 20 0 1 0 99\n";
        assert_eq!(parse_proc_stat_cpu(line), Some(Duration::from_millis(1680)));
    }

    #[test]
    fn parses_schedstat_nanoseconds() {
        assert_eq!(
            parse_schedstat_cpu("385021 5660 3\n"),
            Some(Duration::from_nanos(385_021))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_cpu_timers_report_cpu_time() {
        let proc_timer = CpuTimer::start_process();
        let thread_timer = CpuTimer::start_thread();
        let mut acc = 0u64;
        for i in 0..200_000u64 {
            acc = acc.wrapping_add(std::hint::black_box(i).wrapping_mul(3));
        }
        std::hint::black_box(acc);
        let p = proc_timer.finish();
        let t = thread_timer.finish();
        assert!(p.cpu.is_some());
        assert!(t.cpu.is_some());
        assert!(t.cpu.unwrap() > Duration::ZERO);
    }
}
