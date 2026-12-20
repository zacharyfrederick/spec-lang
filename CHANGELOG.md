# Changelog

All notable changes to `spec-lang` (`specc`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **External module deduplication (PR #004):** `specc std emit [--serde] [--check] -o <file>` plus `--external-std <rust_path>` and repeatable `--external-mod <name>=<rust_path>` on `specc build` so multi-spec Rust workspaces share one generated `std::*` and local module crate with unified `TransitionError` / `MachineMeta` types (folded into `spec-hash`).
- **Wire-format codecs for closed value enums (PR #005):** `#[wire(snake_case | kebab_case | screaming_snake | pascal_case | camel_case)]` and per-variant `#[wire("...")]` overrides on `type Name = A | B;` emitting `ALL`, `as_str()`, `AsRef<str>`, `Display`, `FromStr`, and `--serde` `#[serde(rename = "...")]` (plus matching Python string `Enum` values). See `examples/wire_codecs.spec`.
- **Scoped / selective Rust builds (PR #006):** `--only-types` (domain types, aliases, wire enums, pure `fn` helpers, and required imports only) and repeatable `--only-system <Name>` (root types, pure helpers, `Holes`, and selected system(s) plus their referenced FSMs), folded into `spec-hash`.
- **Parameterized events & computed transitions (PR #007):** Typed event payloads (`on EditBody(new_body: String)`), declarative field-update transitions with `..` spread (`-> Editing { body = new_body, rev = rev + 1, .. }`), and parameterized `atomic` actions (`atomic EditWikiBody(new_body: String)`) compiling to 1-line Rust, Leptos reactive, and Python methods. See `examples/wiki_draft.spec`.
- **Word processor example:** Added `examples/word_processor.spec` (local-first collaborative word processor with `WordProcessorSurface` and `CollabDocument`, verified 0 violations by `specc verify`).

### Fixed
- Normalized CRLF line endings in Windows tests and enforced LF in `.gitattributes`.
- Formatted Rust sources to satisfy `cargo fmt --all -- --check`.

## [0.1.0] - 2026-12-10

### Added
- **Core v1 language & zero-dependency `specc` compiler:**
  - `type` structs, type aliases (`type Name = Target;`), and closed value sum types (`type Role = Entry | Stop | Exit;`)
  - `enum` state machines with typed per-state payloads, `->` transitions, `-> !` terminal states, `* -> Target` wildcards, `on` events, and `when` guards
  - `system` composition with `atomic` multi-machine transitions (including `* -> Target` wildcards and read-only `require` preconditions)
  - `invariant` blocks for states, transitions (`From -> To [on Event]`), and systems (`is Variant`, `forall`, filtered `sum(... where ...)`, `count`)
  - Single-expression pure `fn ... = <expr>;` spec helpers usable inside guards and invariants
  - Typed `implement;` holes (`fn`, `effect`, `async effect`) compiling into unified `Holes` plus category-split `PureHoles`, `EffectHoles`, and native async `AsyncHoles`
- **Dual codegen targets:** standalone Rust (edition 2024, opt-in `--serde`, opt-in `--reactive leptos` / `--reactive-cfg`, FSM `META` & `transition_audited`) and Python 3.11+ (`--target python`)
- **Static BFS model checker (`specc verify`):** explores reachable states of finite systems and prints shortest counterexample traces on invariant violation
- **Embedded standard library (`std::*`):** `std::resilience`, `std::sync`, `std::flow`, `std::net`, `std::ops`, and `std::ui`
- **CLI workflow:** `specc check`, `verify`, `build` (with `--check` dual spec/body hash verification and `--holes` scaffolding), `inspect --json`, `test`, `new`, and `std`
- **Documentation & ecosystem:** *The `spec-lang` Book* (mdBook), 15+ standalone specs, 4 multi-file architectures, runnable Rust & Python starter projects, VS Code syntax highlighting grammar, and an AI coding agent skill (`.agents/skills/spec-lang/`)
