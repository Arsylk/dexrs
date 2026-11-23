//! `docs/KOTLIN.md` §4.6, `when`: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.6":
    late Class ENUM_WHEN "enum when";
    late Body ENUM_WHEN_RAW "enum when, raw";
    late Body EXHAUSTIVE_WHEN "exhaustive when";
    late Body STRING_WHEN "string when";
    late Body TYPE_WHEN "type when";
    late Body SUBJECTLESS_WHEN "subject-less when";
    late Body WHEN_ON_INT "when on Int";
}
