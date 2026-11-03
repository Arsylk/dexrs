# dex-rs

A from-scratch DEX/APK disassembler and decompiler in Rust: one SSA
intermediate representation, type inference, pattern-independent structuring,
Kotlin and Java output, and a program model with cross references that the
decompiler is built on.

- `docs/ARCHITECTURE.md`: the design contract every crate follows.
- `docs/ROADMAP.md`: phases and their acceptance criteria.
- `docs/TESTING.md`: the four kinds of tests and how fixtures are built.
- `docs/CONVENTIONS.md`: code rules.

```
scripts/check.sh              # fmt, clippy -D warnings, tests, docs
scripts/check.sh --apk        # plus real-application tests (DEXRS_APKS)
scripts/build-fixtures.sh     # rebuild fixtures/dex and fixtures/ref
cargo run -p dexrs -- info app.apk
```
