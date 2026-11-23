//! `docs/KOTLIN.md` §4.12, Delegated properties: its rows, which stage K2a fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.12":
    late Class DELEGATED_PROPERTY "delegated property";
    late Body LOCAL_DELEGATED_PROPERTY "local delegated property";
}
