//! `docs/KOTLIN.md` §4.13, Safe calls, elvis, smart casts: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.13":
    late Body SAFE_CALL "safe call";
    late Body ELVIS "elvis";
    late Body SAFE_CAST "as?";
    late Body SMART_CAST "smart cast";
}
