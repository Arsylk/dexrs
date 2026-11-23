//! `docs/KOTLIN.md` §4.14, Expression forms: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.14":
    late Body IF_EXPRESSION "if expression";
    late Body WHEN_EXPRESSION "when expression";
    late Body TRY_EXPRESSION "try expression";
    late Body IS "is";
    late Body RANGE_CHECK "range check";
    late Body COUNTED_LOOP "counted loop";
}
