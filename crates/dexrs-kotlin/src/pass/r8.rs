//! `docs/KOTLIN.md` §4.15, R8 inversions: its rows, which stage K4 fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.15":
    late Class MERGED_CONTINUATION "merged continuation";
    late Body OUTLINE "outline";
    late Class ENUM_UNBOXING "enum unboxing";
    late Body INLINED_ACCESSOR "inlined accessor";
}
