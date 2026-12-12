//! Device ranges (`docs/DEOBF.md` §11.1): the device- and clock-dependent framework getters
//! the plugin reads as closed ranges (`AndroidApiHandler.RANGES:74-107`), each citing the AOSP
//! sources its bounds were read from, and the range algebra that folds a value only when every
//! value of every range it rests on gives the same result (`Evaluator.singleton`).
//!
//! The evaluator never reads `device-ranges`: a root call of a getter of [`RANGES`] reports its
//! range ([`crate::CallOutcome::range`]) in every mode, and the stage folds what the algebra
//! proves in the mode and counts it otherwise (§11, §12.3). Inside an interpreted body, a
//! simulation or a reflective call such a getter refuses ([`crate::Reason::DeviceRange`]): no
//! evaluator value, fact or memo entry rests on an assumption.
//!
//! [`RangeValue`] ports the plugin's `Evaluator.evalRange`, `rangeOfProducer`, `arithRange`,
//! `compareRanges` and `fitsResult`: each operation gives an interval that holds every result
//! of the operation over its operands' intervals, or `None`; a one-point interval
//! ([`RangeValue::singleton`]) is therefore the value for every value of every source range.
//! Each value carries the rows it rests on ([`RangeSources`]), whose
//! [`lines`](RangeSources::lines) are the method comment's assumption lines (§12.2).

use dexrs_ir::{BinOp, CmpOp, Cond, NumKind, UnOp};
use dexrs_plugin::WireValue;

/// One device-range getter: a static framework method whose result every device returns
/// within `[lo, hi]` (by the AOSP sources read; OEM configuration, user settings and clocks
/// may leave it, which is why the mode is off by default, §11.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceRange {
    /// The declaring class, a descriptor (`Landroid/view/ViewConfiguration;`).
    pub class: &'static str,
    /// The method's name.
    pub name: &'static str,
    /// The method descriptor (`()I`, `()J`, `(I)I`).
    pub descriptor: &'static str,
    /// The lowest value (inclusive): what the `stubs-low` oracle stub returns (§13.4).
    pub lo: i64,
    /// The highest value (inclusive): what the `stubs-high` oracle stub returns.
    pub hi: i64,
    /// The API level that added the method (`platforms/android-37.0/data/api-versions.xml`).
    pub api: u16,
    /// Whether an unread call may be removed (§7.3's pure-query list): `false` for a getter
    /// that can throw.
    pub pure: bool,
    /// The citation the method comment names (§12.2): the AOSP file and the tags read.
    pub cite: &'static str,
    /// Every file read, each with the tags it was read at.
    pub sources: &'static [&'static str],
    /// What the sources show (the values at each tag), and why the bounds hold them.
    pub note: &'static str,
}

impl DeviceRange {
    /// The method comment's assumption line (§12.2):
    /// `assumes ViewConfiguration.getTouchSlop() in [0, 255] (AOSP <file>, <tags>)`.
    #[must_use]
    pub fn assumption(&self) -> String {
        format!(
            "assumes {}.{}({}) in [{}, {}] ({})",
            simple_name(self.class),
            self.name,
            java_params(self.descriptor),
            self.lo,
            self.hi,
            self.cite
        )
    }

    /// Whether the method returns a `long`.
    #[must_use]
    pub fn is_wide(&self) -> bool {
        self.descriptor.ends_with('J')
    }
}

/// The simple name of a class descriptor, a nested class with a dot (`View.MeasureSpec`).
fn simple_name(desc: &str) -> String {
    let inner = desc
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(desc);
    inner.rsplit('/').next().unwrap_or(inner).replace('$', ".")
}

/// The parameter list of a method descriptor in Java (`int, long`); only primitives occur in
/// the table.
fn java_params(desc: &str) -> String {
    let params = desc
        .strip_prefix('(')
        .and_then(|d| d.split(')').next())
        .unwrap_or("");
    params
        .chars()
        .map(|c| match c {
            'I' => "int",
            'J' => "long",
            'Z' => "boolean",
            'B' => "byte",
            'C' => "char",
            'S' => "short",
            'F' => "float",
            'D' => "double",
            _ => "?",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The tags `ViewConfiguration.java` and the other `frameworks/base` files were read at.
macro_rules! tags {
    () => {
        "android-1.6_r1, 2.3_r1, 4.0.1_r1, 4.4.4_r1, 5.0.0_r1, 7.0.0_r1, 9.0.0_r1, 12.0.0_r1, 14.0.0_r1, 16.0.0_r1"
    };
}

/// `ViewConfiguration.java`'s citation.
const VC: &str = concat!(
    "frameworks/base core/java/android/view/ViewConfiguration.java @ ",
    tags!()
);
/// The resource defaults `ViewConfiguration`'s getters read at android-16.
const VC_CONFIG: &str =
    "frameworks/base core/res/res/values/config.xml @ android-16.0.0_r1 (config_*Millis defaults)";
/// The comment's citation of a `ViewConfiguration` row.
const VC_CITE: &str = "AOSP frameworks/base core/java/android/view/ViewConfiguration.java, android-1.6_r1 to android-16.0.0_r1";
/// `SystemClock.java`'s citation.
const SC: &str = concat!(
    "frameworks/base core/java/android/os/SystemClock.java @ ",
    tags!()
);
/// The comment's citation of a `SystemClock` row.
const SC_CITE: &str = "AOSP frameworks/base core/java/android/os/SystemClock.java, android-1.6_r1 to android-16.0.0_r1";
/// `Process.java`'s citation.
const PR: &str = concat!(
    "frameworks/base core/java/android/os/Process.java @ ",
    tags!()
);
/// The comment's citation of a `Process` row.
const PR_CITE: &str =
    "AOSP frameworks/base core/java/android/os/Process.java, android-1.6_r1 to android-16.0.0_r1";
/// The kernel's bound on process and thread ids.
const THREADS_H: &str = "kernel/common include/linux/threads.h @ android14-6.1, android16-6.12 (PID_MAX_LIMIT: 4 * 1024 * 1024 with a 64-bit long, PID_MAX_DEFAULT 0x8000 with a 32-bit one, PAGE_SIZE * 8 under CONFIG_BASE_SMALL)";

/// A row of `ViewConfiguration`.
#[allow(clippy::too_many_arguments, reason = "one row of the table")]
const fn vc(
    name: &'static str,
    descriptor: &'static str,
    lo: i64,
    hi: i64,
    api: u16,
    note: &'static str,
    config: bool,
) -> DeviceRange {
    DeviceRange {
        class: "Landroid/view/ViewConfiguration;",
        name,
        descriptor,
        lo,
        hi,
        api,
        pure: true,
        cite: VC_CITE,
        sources: if config { &[VC, VC_CONFIG] } else { &[VC] },
        note,
    }
}

/// `0xFF`: the plugin's bound of the pixel sizes.
const U8: i64 = 0xFF;
/// `0xFFFF`: the plugin's bound of the durations and velocities.
const U16: i64 = 0xFFFF;

/// The device-range getters, in class, name and descriptor order. The plugin's
/// `AndroidApiHandler.RANGES` less `ViewConfiguration.getLongPressTimeout`,
/// `getKeyRepeatTimeout` and `getKeyRepeatDelay` (they read a `Settings.Secure` value, a user
/// setting no AOSP source bounds: `getLongPressTimeout` from android-4.0.1_r1, the other two at
/// android-16.0.0_r1, where `getKeyRepeatTimeout` returned `getLongPressTimeout()` before), and
/// with `Process.getElapsedCpuTime` from 0 (the sources document elapsed time, not the
/// plugin's "more than a millisecond").
pub static RANGES: &[DeviceRange] = &[
    DeviceRange {
        class: "Landroid/os/Process;",
        name: "getElapsedCpuTime",
        descriptor: "()J",
        lo: 0,
        hi: i64::MAX,
        api: 1,
        pure: true,
        cite: PR_CITE,
        sources: &[PR],
        note: "native at every tag, documented as the elapsed milliseconds the process has run: never negative. The plugin's lower bound 1 (runtime startup spends more than a millisecond) is not in any source read, so the row starts at 0.",
    },
    DeviceRange {
        class: "Landroid/os/Process;",
        name: "getThreadPriority",
        descriptor: "(I)I",
        lo: -20,
        hi: 19,
        api: 1,
        pure: false,
        cite: PR_CITE,
        sources: &[PR],
        note: "native at every tag, documented as a Linux priority level from -20 (highest) to 19 (lowest) for any thread; it throws IllegalArgumentException for a thread that does not exist, so an unread call is not removed.",
    },
    DeviceRange {
        class: "Landroid/os/Process;",
        name: "myPid",
        descriptor: "()I",
        lo: 1,
        hi: (1 << 22) - 1,
        api: 1,
        pure: true,
        cite: "AOSP frameworks/base core/java/android/os/Process.java, android-1.6_r1 to android-16.0.0_r1; kernel/common include/linux/threads.h, android14-6.1 and android16-6.12",
        sources: &[PR, THREADS_H],
        note: "native (1.6 to 4.0.1) or Libcore.os.getpid()/Os.getpid() (4.4.4 on): the kernel's pid, positive and below pid_max, which is at most PID_MAX_LIMIT, at most 4 * 1024 * 1024.",
    },
    DeviceRange {
        class: "Landroid/os/Process;",
        name: "myTid",
        descriptor: "()I",
        lo: 1,
        hi: (1 << 22) - 1,
        api: 1,
        pure: true,
        cite: "AOSP frameworks/base core/java/android/os/Process.java, android-1.6_r1 to android-16.0.0_r1; kernel/common include/linux/threads.h, android14-6.1 and android16-6.12",
        sources: &[PR, THREADS_H],
        note: "native (1.6 to 4.0.1) or Libcore.os.gettid()/Os.gettid() (4.4.4 on): a kernel thread id, from the pid space bounded by PID_MAX_LIMIT.",
    },
    DeviceRange {
        class: "Landroid/os/SystemClock;",
        name: "currentThreadTimeMillis",
        descriptor: "()J",
        lo: 0,
        hi: i64::MAX,
        api: 1,
        pure: true,
        cite: SC_CITE,
        sources: &[SC],
        note: "native at every tag, documented as the milliseconds the current thread has run: never negative, possibly 0.",
    },
    DeviceRange {
        class: "Landroid/os/SystemClock;",
        name: "elapsedRealtime",
        descriptor: "()J",
        lo: 1,
        hi: i64::MAX,
        api: 1,
        pure: true,
        cite: SC_CITE,
        sources: &[SC],
        note: "native at every tag, documented as the milliseconds since boot including deep sleep; an application's code runs only after zygote and the framework have started, so the clock is past 0.",
    },
    DeviceRange {
        class: "Landroid/os/SystemClock;",
        name: "elapsedRealtimeNanos",
        descriptor: "()J",
        lo: 1,
        hi: i64::MAX,
        api: 17,
        pure: true,
        cite: SC_CITE,
        sources: &[SC],
        note: "native from android-4.4.4_r1 (API 17), documented as the nanoseconds since boot including deep sleep; positive once an application runs, as elapsedRealtime.",
    },
    DeviceRange {
        class: "Landroid/os/SystemClock;",
        name: "uptimeMillis",
        descriptor: "()J",
        lo: 1,
        hi: i64::MAX,
        api: 1,
        pure: true,
        cite: SC_CITE,
        sources: &[SC],
        note: "native at every tag, documented as the milliseconds since boot without deep sleep; positive once an application runs, as elapsedRealtime.",
    },
    DeviceRange {
        class: "Landroid/view/KeyEvent;",
        name: "getMaxKeyCode",
        descriptor: "()I",
        lo: 1,
        hi: U16,
        api: 3,
        pure: true,
        cite: "AOSP frameworks/base core/java/android/view/KeyEvent.java, android-1.6_r1 to android-16.0.0_r1",
        sources: &[concat!(
            "frameworks/base core/java/android/view/KeyEvent.java @ ",
            tags!()
        )],
        note: "returns LAST_KEYCODE at every tag: 91, 110, 203, 222, 259, 279, 285, 288, 316, 337 at the tags read.",
    },
    vc(
        "getDoubleTapTimeout",
        "()I",
        1,
        U16,
        3,
        "DOUBLE_TAP_TIMEOUT 300 at every tag; at 16.0.0 the resource config_doubleTapTimeoutMillis, 300.",
        true,
    ),
    vc(
        "getEdgeSlop",
        "()I",
        0,
        U8,
        1,
        "EDGE_SLOP 12 at every tag.",
        false,
    ),
    vc(
        "getFadingEdgeLength",
        "()I",
        0,
        U8,
        1,
        "FADING_EDGE_LENGTH 12 at every tag.",
        false,
    ),
    vc(
        "getGlobalActionKeyTimeout",
        "()J",
        1,
        U16,
        1,
        "GLOBAL_ACTIONS_KEY_TIMEOUT 500 at every tag.",
        false,
    ),
    vc(
        "getJumpTapTimeout",
        "()I",
        1,
        U16,
        1,
        "JUMP_TAP_TIMEOUT 500 at every tag; at 16.0.0 the resource config_jumpTapTimeoutMillis, 500.",
        true,
    ),
    vc(
        "getMaximumDrawingCacheSize",
        "()I",
        0,
        0x00FF_FFFF,
        1,
        "MAXIMUM_DRAWING_CACHE_SIZE 320 * 480 * 4 (1.6, 2.3), 480 * 800 * 4 (4.0.1 on).",
        false,
    ),
    vc(
        "getMaximumFlingVelocity",
        "()I",
        1,
        U16,
        4,
        "MAXIMUM_FLING_VELOCITY 4000 (1.6, 2.3), 8000 (4.0.1 on).",
        false,
    ),
    vc(
        "getMinimumFlingVelocity",
        "()I",
        1,
        U16,
        1,
        "MINIMUM_FLING_VELOCITY 50 at every tag.",
        false,
    ),
    vc(
        "getPressedStateDuration",
        "()I",
        1,
        U16,
        1,
        "PRESSED_STATE_DURATION 85 (1.6), 125 (2.3, 4.0.1), 64 (4.4.4 to 14.0.0); at 16.0.0 the resource config_pressedStateDurationMillis, 64.",
        true,
    ),
    vc(
        "getScrollBarFadeDuration",
        "()I",
        1,
        U16,
        5,
        "SCROLL_BAR_FADE_DURATION 250 at every tag that has it (2.3 on).",
        false,
    ),
    vc(
        "getScrollBarSize",
        "()I",
        0,
        U8,
        1,
        "SCROLL_BAR_SIZE 10 (1.6 to 7.0.0), 4 (9.0.0 on).",
        false,
    ),
    vc(
        "getScrollDefaultDelay",
        "()I",
        1,
        U16,
        5,
        "SCROLL_BAR_DEFAULT_DELAY 300 at every tag that has it (2.3 on).",
        false,
    ),
    vc(
        "getTapTimeout",
        "()I",
        1,
        U16,
        1,
        "TAP_TIMEOUT 100 (1.6), 115 (2.3), 180 (4.0.1, 4.4.4), 100 (5.0.0 to 14.0.0); at 16.0.0 the resource config_tapTimeoutMillis, 100.",
        true,
    ),
    vc(
        "getTouchSlop",
        "()I",
        0,
        U8,
        1,
        "TOUCH_SLOP 25 (1.6), 16 (2.3, 4.0.1), 8 (4.4.4 on).",
        false,
    ),
    vc(
        "getWindowTouchSlop",
        "()I",
        0,
        U8,
        1,
        "WINDOW_TOUCH_SLOP 16 at every tag.",
        false,
    ),
    vc(
        "getZoomControlsTimeout",
        "()J",
        1,
        U16,
        1,
        "ZOOM_CONTROLS_TIMEOUT 3000 at every tag; at 16.0.0 the resource config_zoomControlsTimeoutMillis, 3000.",
        true,
    ),
];

/// The plugin's ranged getters this table does not carry, with the reason (eval5's notes,
/// and the amendment to `docs/DEOBF.md` §11.1).
pub const REMOVED: &[(&str, &str)] = &[
    (
        "ViewConfiguration.getLongPressTimeout",
        "reads Settings.Secure.LONG_PRESS_TIMEOUT from android-4.0.1_r1 on: a user setting no AOSP source bounds",
    ),
    (
        "ViewConfiguration.getKeyRepeatTimeout",
        "getLongPressTimeout() from android-4.0.1_r1, Settings.Secure.KEY_REPEAT_TIMEOUT_MS at android-16.0.0_r1: a user setting",
    ),
    (
        "ViewConfiguration.getKeyRepeatDelay",
        "Settings.Secure.KEY_REPEAT_DELAY_MS at android-16.0.0_r1: a user setting",
    ),
];

// Every row fits a source bit.
const _: () = assert!(RANGES.len() <= 64);

/// The row of static method `name` with `descriptor` declared on `class`.
#[must_use]
pub fn lookup(class: &str, name: &str, descriptor: &str) -> Option<&'static DeviceRange> {
    RANGES
        .iter()
        .find(|r| r.class == class && r.name == name && r.descriptor == descriptor)
}

/// The index of a row of [`RANGES`].
fn index_of(row: &DeviceRange) -> Option<usize> {
    RANGES.iter().position(|r| r == row)
}

/// The rows of [`RANGES`] a value rests on, as a set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RangeSources(u64);

impl RangeSources {
    /// No source: a constant.
    pub const NONE: Self = Self(0);

    /// The source `row` alone.
    #[must_use]
    pub fn of(row: &DeviceRange) -> Self {
        index_of(row).map_or(Self::NONE, |i| Self(1u64 << i))
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The union of two sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The rows, in table order.
    pub fn rows(self) -> impl Iterator<Item = &'static DeviceRange> {
        RANGES
            .iter()
            .enumerate()
            .filter(move |(i, _)| self.0 & (1u64 << i) != 0)
            .map(|(_, r)| r)
    }

    /// The method comment's assumption lines (§12.2), one per row, in table order.
    #[must_use]
    pub fn lines(self) -> Vec<String> {
        self.rows().map(DeviceRange::assumption).collect()
    }

    /// The lines joined with `"; "`: one fold record's `assumption`.
    #[must_use]
    pub fn text(self) -> String {
        self.lines().join("; ")
    }
}

/// A closed interval of `int` or `long` values with the device ranges it rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RangeValue {
    /// The lowest value.
    pub lo: i64,
    /// The highest value.
    pub hi: i64,
    /// Whether the value is a `long` (else an `int`, both ends within 32 bits).
    pub wide: bool,
    /// The rows of [`RANGES`] the interval rests on (none for a constant).
    pub sources: RangeSources,
}

impl RangeValue {
    /// The interval of getter `row`, resting on it.
    #[must_use]
    pub fn of_row(row: &'static DeviceRange) -> Self {
        Self {
            lo: row.lo,
            hi: row.hi,
            wide: row.is_wide(),
            sources: RangeSources::of(row),
        }
    }

    /// The one-point interval of an integral constant (`int`, `char`, `short`, `byte`,
    /// `boolean`, `long`), resting on nothing; `None` for any other value.
    #[must_use]
    pub fn constant(w: &WireValue) -> Option<Self> {
        let (v, wide) = match w {
            WireValue::Int(x) => (i64::from(*x), false),
            WireValue::Char(x) => (i64::from(*x), false),
            WireValue::Short(x) => (i64::from(*x), false),
            WireValue::Byte(x) => (i64::from(*x), false),
            WireValue::Boolean(x) => (i64::from(*x), false),
            WireValue::Long(x) => (*x, true),
            _ => return None,
        };
        Some(Self {
            lo: v,
            hi: v,
            wide,
            sources: RangeSources::NONE,
        })
    }

    /// The value when the interval holds one point (`Evaluator.singleton`): an `int` or a
    /// `long`. A value with sources is a fold resting on them.
    #[must_use]
    pub fn singleton(&self) -> Option<WireValue> {
        if self.lo != self.hi {
            return None;
        }
        Some(if self.wide {
            WireValue::Long(self.lo)
        } else {
            WireValue::Int(i32::try_from(self.lo).ok()?)
        })
    }

    /// Whether the interval is one point.
    #[must_use]
    pub const fn is_constant(&self) -> bool {
        self.lo == self.hi
    }

    /// An interval of the same width resting on `sources`, `None` when an `int` interval
    /// leaves 32 bits (it would wrap: `fitsResult`).
    fn make(lo: i64, hi: i64, wide: bool, sources: RangeSources) -> Option<Self> {
        if lo > hi {
            return None;
        }
        if !wide && (i32::try_from(lo).is_err() || i32::try_from(hi).is_err()) {
            return None;
        }
        Some(Self {
            lo,
            hi,
            wide,
            sources,
        })
    }

    /// `a op b` over `kind` (`Evaluator.arithRange`): `add`, `sub`, `shr` and `ushr` by a
    /// constant, `and` with a constant mask, `mul` by the constant 0 and `div` by a positive
    /// constant; `None` for any other operation, for `float` and `double`, and wherever the
    /// interval could wrap.
    #[must_use]
    pub fn binary(op: BinOp, kind: NumKind, a: &Self, b: &Self) -> Option<Self> {
        let wide = match kind {
            NumKind::Int => false,
            NumKind::Long => true,
            NumKind::Float | NumKind::Double => return None,
        };
        // The shift amount is an `int` whatever the kind; every other operand has the kind.
        let shift = matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Ushr);
        if a.wide != wide || (!shift && b.wide != wide) || (shift && b.wide) {
            return None;
        }
        let sources = a.sources.union(b.sources);
        let mask = if wide { 63 } else { 31 };
        match op {
            BinOp::Add => Self::make(
                a.lo.checked_add(b.lo)?,
                a.hi.checked_add(b.hi)?,
                wide,
                sources,
            ),
            BinOp::Sub => Self::make(
                a.lo.checked_sub(b.hi)?,
                a.hi.checked_sub(b.lo)?,
                wide,
                sources,
            ),
            BinOp::Shr if b.is_constant() => {
                let sh = (b.lo & mask) as u32;
                Self::make(a.lo >> sh, a.hi >> sh, wide, sources)
            }
            BinOp::Ushr if b.is_constant() && a.lo >= 0 => {
                // Over non-negative values `>>>` is `>>`.
                let sh = (b.lo & mask) as u32;
                Self::make(a.lo >> sh, a.hi >> sh, wide, sources)
            }
            BinOp::And => {
                // `x & m` with `x >= 0` and a constant `m >= 0` lies in `[0, min(x, m)]`.
                let (x, m) = if b.is_constant() { (a, b) } else { (b, a) };
                if m.is_constant() && m.lo >= 0 && x.lo >= 0 {
                    Self::make(0, x.hi.min(m.lo), wide, sources)
                } else {
                    None
                }
            }
            BinOp::Mul => {
                let zero = |v: &Self| v.lo == 0 && v.hi == 0;
                if zero(a) || zero(b) {
                    Self::make(0, 0, wide, sources)
                } else {
                    None
                }
            }
            BinOp::Div if b.is_constant() && b.lo > 0 && a.lo >= 0 => {
                Self::make(a.lo / b.lo, a.hi / b.lo, wide, sources)
            }
            _ => None,
        }
    }

    /// `op a`: negation and bitwise not (monotone, refused where they overflow), `int-to-long`,
    /// and the narrowing conversions (`long-to-int`, `int-to-byte`, `int-to-char`,
    /// `int-to-short`) only when both ends survive them unchanged (then every value between
    /// does); `None` for the floating conversions.
    #[must_use]
    pub fn unary(op: UnOp, a: &Self) -> Option<Self> {
        let s = a.sources;
        let keep = |lo: i64, hi: i64, ok: &dyn Fn(i64) -> bool, wide: bool| {
            if ok(lo) && ok(hi) {
                Self::make(lo, hi, wide, s)
            } else {
                None
            }
        };
        match op {
            UnOp::NegInt | UnOp::NegLong => {
                let wide = op == UnOp::NegLong;
                if a.wide != wide {
                    return None;
                }
                Self::make(a.hi.checked_neg()?, a.lo.checked_neg()?, wide, s)
            }
            UnOp::NotInt | UnOp::NotLong => {
                let wide = op == UnOp::NotLong;
                if a.wide != wide {
                    return None;
                }
                // `~x` is `-1 - x`, decreasing and within the width.
                Self::make(!a.hi, !a.lo, wide, s)
            }
            UnOp::IntToLong if !a.wide => Self::make(a.lo, a.hi, true, s),
            UnOp::LongToInt if a.wide => keep(a.lo, a.hi, &|v| i32::try_from(v).is_ok(), false),
            UnOp::IntToByte if !a.wide => keep(a.lo, a.hi, &|v| i8::try_from(v).is_ok(), false),
            UnOp::IntToShort if !a.wide => keep(a.lo, a.hi, &|v| i16::try_from(v).is_ok(), false),
            UnOp::IntToChar if !a.wide => keep(a.lo, a.hi, &|v| u16::try_from(v).is_ok(), false),
            _ => None,
        }
    }

    /// `cmp-long a, b` (`compareRanges`): `-1` or `1` when the intervals are disjoint, `0`
    /// when both are the same point, else `[-1, 1]`; `None` for the floating comparisons.
    #[must_use]
    pub fn compare(op: CmpOp, a: &Self, b: &Self) -> Option<Self> {
        if op != CmpOp::CmpLong || !a.wide || !b.wide {
            return None;
        }
        let s = a.sources.union(b.sources);
        let (lo, hi) = if a.hi < b.lo {
            (-1, -1)
        } else if a.lo > b.hi {
            (1, 1)
        } else if a.is_constant() && b.is_constant() && a.lo == b.lo {
            (0, 0)
        } else {
            (-1, 1)
        };
        Self::make(lo, hi, false, s)
    }

    /// Whether `if-<cond> a, b` (`b` `None`: against zero) holds, when it holds for every pair
    /// of values or for none; `None` otherwise. `int` operands only, as the `if` instructions
    /// take.
    #[must_use]
    pub fn condition(cond: Cond, a: &Self, b: Option<&Self>) -> Option<bool> {
        let zero = Self {
            lo: 0,
            hi: 0,
            wide: false,
            sources: RangeSources::NONE,
        };
        let b = b.unwrap_or(&zero);
        if a.wide || b.wide {
            return None;
        }
        // `lt`: every pair `x < y`, or no pair.
        let lt = || {
            if a.hi < b.lo {
                Some(true)
            } else if a.lo >= b.hi {
                Some(false)
            } else {
                None
            }
        };
        let gt = || {
            if a.lo > b.hi {
                Some(true)
            } else if a.hi <= b.lo {
                Some(false)
            } else {
                None
            }
        };
        let eq = || {
            if a.is_constant() && b.is_constant() {
                Some(a.lo == b.lo)
            } else if a.hi < b.lo || a.lo > b.hi {
                Some(false)
            } else {
                None
            }
        };
        match cond {
            Cond::Eq => eq(),
            Cond::Ne => eq().map(|x| !x),
            Cond::Lt => lt(),
            Cond::Ge => lt().map(|x| !x),
            Cond::Gt => gt(),
            Cond::Le => gt().map(|x| !x),
        }
    }

    /// The case a `switch` on this `int` interval takes for every value: `Some(Some(k))` the
    /// case of key `k`, `Some(None)` the default (no key lies in the interval), `None` when
    /// values take different targets. (Two keys with one target count as different: the
    /// caller decides by key.)
    #[must_use]
    pub fn switch_case(&self, keys: &[i32]) -> Option<Option<i32>> {
        if self.wide {
            return None;
        }
        if self.is_constant() {
            let k = i32::try_from(self.lo).ok()?;
            return Some(keys.contains(&k).then_some(k));
        }
        if keys
            .iter()
            .any(|&k| (self.lo..=self.hi).contains(&i64::from(k)))
        {
            None
        } else {
            Some(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(class: &str, name: &str, desc: &str) -> &'static DeviceRange {
        lookup(class, name, desc).expect("row")
    }

    fn touch_slop() -> RangeValue {
        RangeValue::of_row(row(
            "Landroid/view/ViewConfiguration;",
            "getTouchSlop",
            "()I",
        ))
    }

    fn k(v: i32) -> RangeValue {
        RangeValue::constant(&WireValue::Int(v)).expect("int")
    }

    fn kl(v: i64) -> RangeValue {
        RangeValue::constant(&WireValue::Long(v)).expect("long")
    }

    /// Every row cites the AOSP files and tags it was read from (§11.1: an entry without a
    /// citation is removed), and its comment names one.
    #[test]
    fn every_range_cites_its_sources() {
        assert!(!RANGES.is_empty());
        for r in RANGES {
            let what = format!("{}.{}{}", r.class, r.name, r.descriptor);
            assert!(
                r.cite.starts_with("AOSP ") && r.cite.contains("android-"),
                "{what}: comment citation"
            );
            assert!(!r.sources.is_empty(), "{what}: no sources");
            for s in r.sources {
                let (file, tags) = s.split_once(" @ ").unwrap_or_else(|| panic!("{what}: {s}"));
                assert!(
                    file.contains('/') && !tags.trim().is_empty(),
                    "{what}: source without a file and tags: {s}"
                );
                assert!(
                    tags.contains("android"),
                    "{what}: source without an AOSP tag or branch: {s}"
                );
            }
            assert!(!r.note.is_empty(), "{what}: no note");
            assert!(r.lo <= r.hi, "{what}: empty range");
            if !r.is_wide() {
                assert!(
                    i32::try_from(r.lo).is_ok() && i32::try_from(r.hi).is_ok(),
                    "{what}: int range past 32 bits"
                );
            }
            assert!(r.api >= 1, "{what}: API level");
            assert!(
                r.assumption().starts_with("assumes ") && r.assumption().contains(r.cite),
                "{what}"
            );
        }
    }

    /// The table is sorted and has no duplicate, so `lookup` finds the one row.
    #[test]
    fn rows_are_sorted_and_unique() {
        for w in RANGES.windows(2) {
            let key = |r: &DeviceRange| (r.class, r.name, r.descriptor);
            assert!(
                key(&w[0]) < key(&w[1]),
                "{:?} then {:?}",
                key(&w[0]),
                key(&w[1])
            );
        }
        for (a, why) in REMOVED {
            let name = a.rsplit('.').next().unwrap_or(a);
            assert!(
                RANGES.iter().all(|r| r.name != name),
                "{a} removed ({why}) but present"
            );
        }
    }

    #[test]
    fn comment_lines_name_the_getter_its_range_and_citation() {
        assert_eq!(
            row("Landroid/os/Process;", "getThreadPriority", "(I)I").assumption(),
            "assumes Process.getThreadPriority(int) in [-20, 19] (AOSP frameworks/base core/java/android/os/Process.java, android-1.6_r1 to android-16.0.0_r1)"
        );
        let s = touch_slop().sources;
        assert_eq!(s.lines().len(), 1);
        assert!(
            s.text()
                .starts_with("assumes ViewConfiguration.getTouchSlop() in [0, 255] (AOSP ")
        );
    }

    /// `getTouchSlop() >> 8` is 0 on every device (positive), `% 7` of a clock is not one
    /// value (negative: `notOpaque`).
    #[test]
    fn a_shift_collapses_a_pixel_size_a_remainder_does_not_collapse_a_clock() {
        let r = RangeValue::binary(BinOp::Shr, NumKind::Int, &touch_slop(), &k(8)).unwrap();
        assert_eq!(r.singleton(), Some(WireValue::Int(0)));
        assert!(!r.sources.is_empty());
        let six = RangeValue::binary(BinOp::Sub, NumKind::Int, &k(6), &r).unwrap();
        assert_eq!(six.singleton(), Some(WireValue::Int(6)));
        assert_eq!(six.sources, r.sources);
        let clock = RangeValue::of_row(row("Landroid/os/SystemClock;", "uptimeMillis", "()J"));
        assert_eq!(
            RangeValue::binary(BinOp::Rem, NumKind::Long, &clock, &kl(7)),
            None
        );
        // `getDoubleTapTimeout() >> 16` is 0, `>> 8` is not one value.
        let dt = RangeValue::of_row(row(
            "Landroid/view/ViewConfiguration;",
            "getDoubleTapTimeout",
            "()I",
        ));
        let r16 = RangeValue::binary(BinOp::Shr, NumKind::Int, &dt, &k(16)).unwrap();
        assert_eq!(r16.singleton(), Some(WireValue::Int(0)));
        let r8 = RangeValue::binary(BinOp::Shr, NumKind::Int, &dt, &k(8)).unwrap();
        assert_eq!(r8.singleton(), None);
    }

    #[test]
    fn arithmetic_follows_the_plugin_and_refuses_wrapping() {
        let a = RangeValue {
            lo: 1,
            hi: 10,
            wide: false,
            sources: RangeSources::NONE,
        };
        // add and sub at the ends.
        assert_eq!(
            RangeValue::binary(BinOp::Add, NumKind::Int, &a, &k(5)).map(|r| (r.lo, r.hi)),
            Some((6, 15))
        );
        assert_eq!(
            RangeValue::binary(BinOp::Sub, NumKind::Int, &k(5), &a).map(|r| (r.lo, r.hi)),
            Some((-5, 4))
        );
        // An int result past 32 bits wraps: refused.
        assert_eq!(
            RangeValue::binary(BinOp::Add, NumKind::Int, &a, &k(i32::MAX)),
            None
        );
        // A long clock plus one overflows at its top: refused.
        let clock = RangeValue::of_row(row("Landroid/os/SystemClock;", "elapsedRealtime", "()J"));
        assert_eq!(
            RangeValue::binary(BinOp::Add, NumKind::Long, &clock, &kl(1)),
            None
        );
        // and with a non-negative mask, either side.
        assert_eq!(
            RangeValue::binary(BinOp::And, NumKind::Int, &k(3), &a).map(|r| (r.lo, r.hi)),
            Some((0, 3))
        );
        // and with a negative operand: unknown.
        let neg = RangeValue {
            lo: -1,
            hi: 10,
            ..a
        };
        assert_eq!(
            RangeValue::binary(BinOp::And, NumKind::Int, &neg, &k(3)),
            None
        );
        // ushr of a range reaching below zero: unknown; of a non-negative one: shr.
        assert_eq!(
            RangeValue::binary(BinOp::Ushr, NumKind::Int, &neg, &k(1)),
            None
        );
        assert_eq!(
            RangeValue::binary(BinOp::Ushr, NumKind::Int, &a, &k(1)).map(|r| (r.lo, r.hi)),
            Some((0, 5))
        );
        // mul by zero, either side; by anything else: unknown.
        assert_eq!(
            RangeValue::binary(BinOp::Mul, NumKind::Int, &k(0), &a).and_then(|r| r.singleton()),
            Some(WireValue::Int(0))
        );
        assert_eq!(
            RangeValue::binary(BinOp::Mul, NumKind::Int, &a, &k(2)),
            None
        );
        // div by a positive constant of a non-negative range.
        assert_eq!(
            RangeValue::binary(BinOp::Div, NumKind::Int, &a, &k(100)).and_then(|r| r.singleton()),
            Some(WireValue::Int(0))
        );
        assert_eq!(
            RangeValue::binary(BinOp::Div, NumKind::Int, &a, &k(-1)),
            None
        );
        assert_eq!(
            RangeValue::binary(BinOp::Div, NumKind::Int, &neg, &k(100)),
            None
        );
        // shr by a range: unknown; the shift count masks to 5 bits.
        assert_eq!(RangeValue::binary(BinOp::Shr, NumKind::Int, &a, &a), None);
        assert_eq!(
            RangeValue::binary(BinOp::Shr, NumKind::Int, &touch_slop(), &k(35))
                .map(|r| (r.lo, r.hi)),
            Some((0, 31))
        );
        // or, xor, shl, rem: not ported.
        for op in [BinOp::Or, BinOp::Xor, BinOp::Shl, BinOp::Rem] {
            assert_eq!(
                RangeValue::binary(op, NumKind::Int, &a, &k(1)),
                None,
                "{op:?}"
            );
        }
        // Floating kinds never.
        assert_eq!(
            RangeValue::binary(BinOp::Add, NumKind::Float, &a, &k(1)),
            None
        );
        // Mixed widths never.
        assert_eq!(
            RangeValue::binary(BinOp::Add, NumKind::Int, &a, &kl(1)),
            None
        );
    }

    #[test]
    fn conversions_keep_an_interval_only_where_both_ends_survive() {
        let a = RangeValue {
            lo: 0,
            hi: 255,
            wide: false,
            sources: RangeSources::NONE,
        };
        assert_eq!(RangeValue::unary(UnOp::IntToByte, &a), None);
        assert_eq!(
            RangeValue::unary(UnOp::IntToChar, &a).map(|r| (r.lo, r.hi)),
            Some((0, 255))
        );
        assert_eq!(
            RangeValue::unary(UnOp::IntToLong, &a).map(|r| r.wide),
            Some(true)
        );
        let clock = RangeValue::of_row(row("Landroid/os/SystemClock;", "uptimeMillis", "()J"));
        assert_eq!(RangeValue::unary(UnOp::LongToInt, &clock), None);
        assert_eq!(
            RangeValue::unary(UnOp::NegInt, &a).map(|r| (r.lo, r.hi)),
            Some((-255, 0))
        );
        assert_eq!(
            RangeValue::unary(UnOp::NotInt, &a).map(|r| (r.lo, r.hi)),
            Some((-256, -1))
        );
        let min = RangeValue {
            lo: i64::from(i32::MIN),
            hi: 0,
            ..a
        };
        assert_eq!(RangeValue::unary(UnOp::NegInt, &min), None);
        assert_eq!(RangeValue::unary(UnOp::IntToFloat, &a), None);
    }

    /// `elapsedRealtime() > 0L ? 1 : ..` is 1 (positive); `uptimeMillis() > 5L` is not decided
    /// (negative).
    #[test]
    fn comparisons_and_branches_decide_only_for_every_value() {
        let clock = RangeValue::of_row(row("Landroid/os/SystemClock;", "elapsedRealtime", "()J"));
        let c = RangeValue::compare(CmpOp::CmpLong, &clock, &kl(0)).unwrap();
        assert_eq!(c.singleton(), Some(WireValue::Int(1)));
        assert_eq!(RangeValue::condition(Cond::Gt, &c, None), Some(true));
        assert_eq!(RangeValue::condition(Cond::Le, &c, None), Some(false));
        let c5 = RangeValue::compare(CmpOp::CmpLong, &clock, &kl(5)).unwrap();
        assert_eq!((c5.lo, c5.hi), (-1, 1));
        assert_eq!(RangeValue::condition(Cond::Gt, &c5, None), None);
        assert_eq!(RangeValue::compare(CmpOp::CmplDouble, &clock, &kl(0)), None);
        let p = RangeValue::of_row(row("Landroid/os/Process;", "getThreadPriority", "(I)I"));
        assert_eq!(
            RangeValue::condition(Cond::Lt, &p, Some(&k(20))),
            Some(true)
        );
        assert_eq!(
            RangeValue::condition(Cond::Ge, &p, Some(&k(-20))),
            Some(true)
        );
        assert_eq!(
            RangeValue::condition(Cond::Eq, &p, Some(&k(100))),
            Some(false)
        );
        assert_eq!(
            RangeValue::condition(Cond::Ne, &p, Some(&k(100))),
            Some(true)
        );
        assert_eq!(RangeValue::condition(Cond::Eq, &p, Some(&k(0))), None);
        assert_eq!(RangeValue::condition(Cond::Lt, &p, None), None);
        assert_eq!(p.switch_case(&[100, 200]), Some(None));
        assert_eq!(p.switch_case(&[0, 200]), None);
        assert_eq!(k(200).switch_case(&[0, 200]), Some(Some(200)));
    }

    #[test]
    fn sources_join_over_operations() {
        let a = touch_slop();
        let b = RangeValue::of_row(row(
            "Landroid/view/ViewConfiguration;",
            "getEdgeSlop",
            "()I",
        ));
        let s = RangeValue::binary(BinOp::Add, NumKind::Int, &a, &b).unwrap();
        assert_eq!(s.sources.rows().count(), 2);
        let z = RangeValue::binary(BinOp::Mul, NumKind::Int, &s, &k(0)).unwrap();
        assert_eq!(z.singleton(), Some(WireValue::Int(0)));
        assert_eq!(z.sources.lines().len(), 2);
        assert!(z.sources.text().contains("; "));
        assert!(k(1).sources.is_empty());
    }

    /// The rows' API levels against `api-versions.xml` of the API 37 platform, when present
    /// (a member without its own `since` has its class's).
    #[test]
    fn range_api_levels_match_the_sdk() {
        let path =
            std::path::Path::new("/opt/android-sdk/platforms/android-37.0/data/api-versions.xml");
        let Ok(text) = std::fs::read_to_string(path) else {
            #[allow(clippy::print_stderr, reason = "a skipped test says why")]
            {
                eprintln!(
                    "range_api_levels_match_the_sdk: skipped, no {}",
                    path.display()
                );
            }
            return;
        };
        let attr = |line: &str, key: &str| -> Option<String> {
            let at = line.find(&format!(" {key}=\""))? + key.len() + 3;
            let rest = &line[at..];
            Some(rest[..rest.find('"')?].to_owned())
        };
        let mut checked = 0;
        for r in RANGES {
            let class = r.class.trim_start_matches('L').trim_end_matches(';');
            let mut in_class = false;
            let mut class_since = 1;
            let mut found = None;
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("<class ") {
                    in_class = attr(t, "name").as_deref() == Some(class);
                    if in_class {
                        class_since = attr(t, "since").and_then(|v| v.parse().ok()).unwrap_or(1);
                    }
                } else if in_class
                    && t.starts_with("<method ")
                    && attr(t, "name").as_deref() == Some(&format!("{}{}", r.name, r.descriptor))
                {
                    found = Some(
                        attr(t, "since")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(class_since),
                    );
                }
            }
            let since: u16 = found.unwrap_or_else(|| panic!("{} not in the SDK", r.name));
            assert_eq!(r.api, since, "{}.{}", r.class, r.name);
            checked += 1;
        }
        assert_eq!(checked, RANGES.len());
    }
}
