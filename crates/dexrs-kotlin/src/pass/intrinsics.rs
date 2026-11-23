//! `docs/KOTLIN.md` §4.8, Intrinsics: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.8":
    late Body PARAMETER_CHECK "parameter check";
    late Body R8_PARAMETER_CHECK "R8 parameter check";
    late Body MISSING_CHECK "missing check";
    late Body EXPRESSION_CHECK "expression check";
    late Body NOT_NULL "!!";
    late Body ARE_EQUAL "areEqual";
    late Body ARE_EQUAL_IEEE "areEqual (IEEE)";
    late Body NON_NULL_CAST "non-null cast";
    late Body COMPARE "compare";
}
