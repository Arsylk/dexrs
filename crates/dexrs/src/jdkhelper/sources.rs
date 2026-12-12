//! The helper's sources, embedded in the binary (`docs/DEOBF.md` §3.4), and the javac flags of
//! `tools/jdkhelper/build.sh`.

/// Every source file of `tools/jdkhelper/src/jdkhelper`, by name, in name order.
pub(crate) const SOURCES: &[(&str, &str)] = &[
    (
        "Crypto.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Crypto.java"),
    ),
    (
        "Exec.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Exec.java"),
    ),
    (
        "Json.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Json.java"),
    ),
    (
        "Main.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Main.java"),
    ),
    (
        "Regex.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Regex.java"),
    ),
    (
        "SelfTest.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/SelfTest.java"),
    ),
    (
        "Server.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Server.java"),
    ),
    (
        "SessionStore.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/SessionStore.java"),
    ),
    (
        "UcdData.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/UcdData.java"),
    ),
    (
        "Unicode.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Unicode.java"),
    ),
    (
        "Whitelist.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Whitelist.java"),
    ),
    (
        "Wire.java",
        include_str!("../../../../tools/jdkhelper/src/jdkhelper/Wire.java"),
    ),
];

/// The javac flags of `tools/jdkhelper/build.sh`, before `-d` and the sources.
pub(crate) const JAVAC_FLAGS: &[&str] = &[
    "--release",
    "17",
    "-Xlint:all",
    "-Werror",
    "-encoding",
    "UTF-8",
];

/// `tools/jdkhelper/build.sh`, which the tests compare with [`JAVAC_FLAGS`].
#[cfg(test)]
const BUILD_SCRIPT: &str = include_str!("../../../../tools/jdkhelper/build.sh");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_is_embedded_once_in_name_order() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/jdkhelper/src/jdkhelper");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "java"))
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        on_disk.sort();
        let embedded: Vec<&str> = SOURCES.iter().map(|(n, _)| *n).collect();
        assert_eq!(embedded, on_disk);
        for (name, text) in SOURCES {
            let disk = std::fs::read_to_string(dir.join(name)).unwrap();
            assert_eq!(&disk, text, "{name}");
        }
    }

    #[test]
    fn the_build_script_uses_the_same_flags() {
        assert!(
            BUILD_SCRIPT.contains(&JAVAC_FLAGS.join(" ")),
            "build.sh does not pass `{}`",
            JAVAC_FLAGS.join(" ")
        );
    }

    fn source(name: &str) -> &'static str {
        SOURCES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| *t)
            .unwrap()
    }

    #[test]
    fn the_client_applies_the_helpers_caps() {
        use super::super::client::{
            HELPER_JSON_CONTAINERS, HELPER_JSON_VALUES, MAX_RECIPE_STEPS, MAX_VALUE_ELEMENTS,
        };
        let exec = source("Exec.java");
        assert!(exec.contains(&format!("static final int MAX_STEPS = {MAX_RECIPE_STEPS};")));
        assert_eq!(MAX_VALUE_ELEMENTS, 1 << 22);
        assert!(exec.contains("static final int MAX_SIZE = 1 << 22;"));
        // The reader's budgets the client keeps its frames under (a compile-time check in
        // client.rs).
        let json = source("Json.java");
        assert_eq!(HELPER_JSON_VALUES, 1 << 24);
        assert!(json.contains("static final long MAX_VALUES = 1L << 24;"));
        assert_eq!(HELPER_JSON_CONTAINERS, 1 << 20);
        assert!(json.contains("static final long MAX_CONTAINERS = 1L << 20;"));
    }

    #[test]
    fn the_client_and_the_helper_agree_on_the_versions() {
        let main = SOURCES
            .iter()
            .find(|(n, _)| *n == "Main.java")
            .map(|(_, t)| *t)
            .unwrap();
        assert!(main.contains(&format!(
            "static final String VERSION = \"{}\";",
            super::super::client::HELPER_VERSION
        )));
        assert!(main.contains(&format!(
            "static final int PROTOCOL = {};",
            super::super::client::HELPER_PROTOCOL
        )));
        assert!(main.contains(&format!(
            "static final int SESSION_PROTOCOL = {};",
            super::super::client::HELPER_SESSION_PROTOCOL
        )));
    }
}
