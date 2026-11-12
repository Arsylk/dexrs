//! Generated inputs: smali text assembled into a DEX file at test time with the smali
//! assembler of the jadx distribution (`SMALI_LIB` overrides its `lib` directory), for the
//! scaling tests whose inputs are too large to keep in the repository.

use std::path::PathBuf;
use std::process::Command;

use dexrs_testkit::ScratchDir;

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// Assembles `classes` (file name, smali text) into `classes.dex` in a scratch directory
/// (removed when dropped); `None`, with the reason printed, when `java` or the smali jar is
/// missing.
pub fn assemble(name: &str, classes: &[(String, String)]) -> Option<(ScratchDir, PathBuf)> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("{name}: skipped, no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let scratch = ScratchDir::new(&format!("decompile-{name}"));
    let src = scratch.join("src");
    std::fs::create_dir_all(&src).expect("create the source directory");
    for (file, text) in classes {
        std::fs::write(src.join(file), text).expect("write a smali file");
    }
    let dex = scratch.join("classes.dex");
    // The assembler writes a class after its superclass, recursively: a deep superclass
    // chain needs a deep stack.
    let out = Command::new("java")
        .arg("-Xss512m")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .arg("a")
        .arg("-o")
        .arg(&dex)
        .arg(&src)
        .output();
    match out {
        Ok(o) if o.status.success() && dex.is_file() => Some((scratch, dex)),
        Ok(o) => panic!(
            "{name}: smali failed: {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => {
            eprintln!("{name}: skipped, java cannot run: {e}");
            None
        }
    }
}
