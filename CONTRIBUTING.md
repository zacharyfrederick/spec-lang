# Contributing to `spec-lang`

Thank you for your interest in contributing to `spec-lang`!

## Guiding Principles

1. **Compression over syntax:** `spec-lang` is a small, formal specification language for state machines, invariants, `system` coordination, and typed `implement;` holes—not a general-purpose programming language.
2. **Zero external crate dependencies:** Keep `Cargo.toml` dependency-free so `specc` builds offline in under a second and generated Rust compiles standalone with `rustc --edition=2024 --test`.
3. **Docs, Book, and Examples stay in sync:** Any user-facing language, `std::`, codegen, or CLI change should update:
   - `README.md` (if user-facing)
   - *The `spec-lang` Book* (`docs/book/src/`, verified with `mdbook build docs/book`)
   - `docs/compiler.spec` (verified with `specc check docs/compiler.spec`)
   - Relevant example(s) under `examples/` and `docs/examples.md`

## Local Setup & Verification

Requirements:
- Rust `1.88+` (Rust edition 2024)
- Python `3.11+` (for `--target python` e2e tests)
- `mdbook` (optional, for building the Book locally)

Run the full check suite before opening a PR:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- check examples/ docs/compiler.spec
cargo run -- verify examples/coordinated_intersection.spec examples/safety_interlock.spec examples/z80_cpu.spec examples/perp_terminal_ux.spec examples/mcp_server/ examples/perp_trader/
mdbook build docs/book
```

If a PR intentionally changes generated Rust code for the README golden example, update the snapshot with:

```bash
UPDATE_GOLDEN=1 cargo test
```

## Pull Request Tips

- Open an issue first for new language syntax or breaking codegen changes so we can agree on the grammar and compression tradeoffs.
- Include focused regression tests in `tests/compiler_tests.rs` or `tests/cli_tests.rs`.
- Keep PRs scoped to one cohesive change.

## Licensing

By contributing to `spec-lang`, you agree that your contributions will be dual-licensed under the MIT License (`LICENSE-MIT`) and Apache License, Version 2.0 (`LICENSE-APACHE`).
