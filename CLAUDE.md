# CLAUDE.md — `spec-lang` Contributor & Agent Guidelines

## Project Philosophy
- **Compression over syntax:** `spec-lang` is a small, formal specification language for state machines, invariants, `system` coordination, and typed `implement;` holes—**not** a general-purpose programming language. Push math, SQL, wire protocols, and UI rendering behind `fn` / `effect` / `async effect` holes.
- **Zero external crate dependencies:** Keep `Cargo.toml` dependency-free so `specc` builds offline in <1s and generated Rust compiles standalone with `rustc --edition=2024 --test`.

## Documentation, Book & Examples Policy
- **Docs & Book required for every feature:** Any new language feature, `std::` addition, codegen target, or CLI change **must** be documented in `README.md` (when user-facing) and **The `spec-lang` Book** (`docs/book/src/`). Run `mdbook build docs/book` to verify the book builds cleanly.
- **Keep `docs/compiler.spec` in sync:** Whenever language features, docs, or the Book are updated, update the self-hosting compiler spec (`docs/compiler.spec`) to stay accurate and verify it passes `specc check docs/compiler.spec`.
- **Examples for important features:** Any important or core feature **must** be exercised in a real runnable example under `examples/` (and listed in `docs/examples.md`) with an end-to-end test in `tests/compiler_tests.rs` or `tests/cli_tests.rs`.
- **Skip examples for obscure edge cases:** Truly obscure or niche features (analogous to esoteric modern C++ corner cases) do **not** need to be forced into the main examples—cover them with focused unit/integration tests instead so the examples stay clean and readable.
- **No forward references in the Book:** Never introduce syntax or keywords in `docs/book/src/` without explaining them first, and keep every book snippet self-contained.

## Verification Before Committing
1. `cargo test` passes with **zero warnings** (including Rust e2e, Python e2e, CLI tests, and the README golden test).
2. `mdbook build docs/book` succeeds cleanly if any book file changed.
3. Keep `tests/golden/readme_example.rs` in sync with `README.md` (`UPDATE_GOLDEN=1 cargo test` only when a codegen change is intentional).
