//! `docs/KOTLIN.md` §4.1, Metadata and generated members: its rows, which stage K2a fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.1":
    late Class METADATA_ANNOTATIONS "metadata annotations";
    late Body IMPLICIT_UNIT "implicit Unit";
    late Class STATIC_BLOCK "static block";
    late Body INLINE_MARKERS "inline markers";
    late Body REIFIED_MARKER "reified marker";
    late Class INTERFACE_DEFAULTS_ENABLE "interface defaults (enable)";
    late Class INTERFACE_DEFAULTS_DISABLE "interface defaults (disable)";
    late Class NO_JVM_DEFAULT_INTERFACES "no-JVM-default interfaces";
    late Class ENUM_ENTRIES "enum entries";
    late Class FOR_INLINE_COPIES "$$forInline copies";
}
