//! `docs/KOTLIN.md` §4.9, Properties and accessors: its rows, which stage K2a fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place.

crate::pass::no_op_rows! {
    "4.9":
    late Class PROPERTY "property";
    late Class CUSTOM_ACCESSOR "custom accessor";
    late Class LATEINIT "lateinit";
    late Class CONST "const";
    late Class JVM_FIELD "@JvmField";
    late Class TOP_LEVEL_PROPERTY "top-level property";
    late Class ANNOTATIONS "$annotations";
    late Body JAVA_PROPERTY_SYNTAX "Java property syntax";
}
