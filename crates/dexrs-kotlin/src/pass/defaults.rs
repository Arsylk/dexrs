//! `docs/KOTLIN.md` §4.5, Default arguments: its rows, which stage K2b fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.5":
    late Class DEFAULT_FUNCTION "$default function";
    late Body DEFAULT_CALL "$default call";
    late Class DEFAULT_CONSTRUCTOR "$default constructor";
    late Class MARKER_ACCESSOR "marker accessor";
    late Class JVM_OVERLOADS "@JvmOverloads";
}
