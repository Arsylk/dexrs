//! `docs/KOTLIN.md` §4.11, Data and value classes: its rows, which stage K2a fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.11":
    late Class DATA_CLASS "data class";
    late Class DATA_OBJECT "data object";
    late Class VALUE_CLASS "value class";
}
