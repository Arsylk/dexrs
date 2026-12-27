//! The unit index answers id lookups in constant time: looking up every member of a unit
//! through [`UnitAst::index`] grows linearly with the unit, where the scans of
//! [`UnitAst::method`] and [`UnitAst::field`] grow quadratically.
//!
//! The size is that of the slowest unit the real-application test reported
//! (`pl/gov/mc/fringers/mobywatel/b.java`, 4,762 methods), built by hand: one class with
//! that many methods and as many fields.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    reason = "a timing test on a unit it built itself"
)]

use std::time::{Duration, Instant};

use dexrs_ast::{ClassAst, FieldAst, JType, MemberAst, MethodAst, MethodKind, UnitAst};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

/// The methods of the slowest unit of the real-application test.
const MOBYWATEL_B: u32 = 4_762;

/// A unit of two classes, the second holding `n` methods and `n` fields.
fn unit(n: u32) -> UnitAst {
    let top = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
    let mut big = ClassAst::new(ClassId(1), TypeId(1), AccessFlags::PUBLIC);
    for i in 0..n {
        big.members.push(MemberAst::Field(FieldAst::new(
            FieldId(i),
            AccessFlags::NONE,
            JType::INT,
        )));
        big.members.push(MemberAst::Method(MethodAst::new(
            MethodId(i),
            MethodKind::Instance,
            AccessFlags::NONE,
            JType::VOID,
        )));
    }
    UnitAst {
        top: ClassId(0),
        classes: vec![top, big],
        kotlin: None,
    }
}

/// The shortest of five runs of `f`.
fn best(mut f: impl FnMut() -> usize) -> Duration {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            assert!(f() > 0);
            t.elapsed()
        })
        .min()
        .unwrap()
}

/// Looks up every method and field of `u` through a fresh index (built inside the timing).
fn by_index(u: &UnitAst, n: u32) -> usize {
    let idx = u.index();
    (0..n)
        .filter(|&i| idx.method(MethodId(i)).is_some() && idx.field(FieldId(i)).is_some())
        .count()
}

/// Looks up every method and field of `u` by the scans.
fn by_scan(u: &UnitAst, n: u32) -> usize {
    (0..n)
        .filter(|&i| u.method(MethodId(i)).is_some() && u.field(FieldId(i)).is_some())
        .count()
}

#[test]
fn index_lookups_grow_linearly_with_the_unit() {
    let small = unit(MOBYWATEL_B);
    let large = unit(MOBYWATEL_B * 4);
    let t = Instant::now();
    let scanned = by_scan(&small, MOBYWATEL_B);
    let t_scan = t.elapsed();
    assert_eq!(by_index(&small, MOBYWATEL_B), scanned);
    let t_small = best(|| by_index(&small, MOBYWATEL_B));
    let t_large = best(|| by_index(&large, MOBYWATEL_B * 4));
    let ratio = t_large.as_secs_f64() / t_small.as_secs_f64().max(1e-9);
    println!(
        "every method and field of a {MOBYWATEL_B}-method class: index {t_small:?} \
         (x4 members: {t_large:?}, ratio {ratio:.1}), scans {t_scan:?}"
    );
    // Linear growth gives about 4, quadratic about 16; the machine is shared and loaded.
    assert!(ratio < 10.0, "ratio {ratio:.1}: {t_small:?} vs {t_large:?}");
    assert!(
        t_small < t_scan,
        "the index ({t_small:?}) is not faster than the scans ({t_scan:?})"
    );
}
