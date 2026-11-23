//! `docs/KOTLIN.md` §4.7, String templates: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.7":
    late Body TEMPLATE "template";
    late Body STRING_PLUS "stringPlus";
}
