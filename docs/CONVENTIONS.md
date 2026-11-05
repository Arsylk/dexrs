# Conventions

- Edition 2024, stable toolchain pinned in `rust-toolchain.toml`.
- `#![forbid(unsafe_code)]` in every crate except `dexrs-container`, which
  allows it in exactly one function with a `// SAFETY:` comment.
- `#![warn(missing_docs)]` everywhere. Public items carry doc comments that say
  what the item is, not how it is implemented.
- Workspace lints are the law: `cargo clippy --all-targets -- -D warnings`
  must be clean. Do not `#[allow]` a lint without a one-line reason.
- Newtype every table index (DEX tables, model and IR ids) and every offset
  (see ARCHITECTURE.md §3); a position in a `ClassDef` member list stays a
  plain integer. Never `as u32` an
  index; convert through `From`/`TryFrom` helpers that live next to the type.
- Errors: one `Error` enum per crate, `#[non_exhaustive]`, with offsets or
  indices in the variants. `Result<T>` alias per crate. No `unwrap`/`expect`
  on anything derived from input. `expect` is allowed only on values the code
  itself constructed, with the invariant in the message.
- No `println!`/`eprintln!` in library crates. The CLI prints.
- Hot paths allocate nothing. If a function in a hot path needs a buffer, it
  takes `&mut Vec<_>` from the caller.
- Prefer `&[u8]` slicing with explicit bounds checks over `Cursor`-style
  streams in fixed-layout records; use the cursor only for variable-length
  LEB128 sequences.
- Names: `snake_case` functions that read DEX items are named after the item
  in the spec (`class_data_item` -> `class_data`, `encoded_catch_handler_list`
  -> `catch_handlers`). Types are named after the spec with the `_item` suffix
  dropped (`CodeItem` -> `Code`, `DebugInfoItem` -> `DebugInfo`), with two
  exceptions. The records of the id tables and `class_def_item` keep it
  (`ClassDefItem`, `MethodIdItem`, ...), because `dexrs-model` owns the plain
  names for program-wide ids. `map_item` is `MapItem`, because `Map` would
  read as a collection. Apart from each crate's `Error` and `Result`, no two
  public types in the workspace share a name.
- Tests: a module's tests live in the same file; cross-module tests in
  `tests/`. Test names say what they check (`decode_35c_with_five_regs`,
  `truncated_header_is_error`).
- Commits: one phase per commit, message `phase N: <what>`, body lists the
  acceptance items with their status.
- Formatting: `cargo fmt` with the workspace `rustfmt.toml`. Line width 100.
