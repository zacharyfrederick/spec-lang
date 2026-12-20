---
name: spec-lang
description: >-
  Authors, validates, model-checks, and compiles spec-lang (.spec) specifications
  using the specc compiler targeting Rust or Python 3.11+. Use when creating or
  editing .spec files, designing state machines, guards, invariants, composed
  systems with atomic transitions, or typed implement; holes (fn, effect, async
  effect), reusing std:: modules, running specc commands (check, verify, build,
  inspect, test, new, std), or wiring generated Rust/Python Holes.
---

# spec-lang Skill

Use this workflow to design, verify, compile, and wire `.spec` specifications with `specc` (v1).

## Core Principles

1. **Spec first, code second.** Author or update `.spec` before touching implementation code. Keep the spec concise (states, transitions, guards, invariants, hole signatures).
2. **Never hand-edit generated files.** Outputs from `specc build` carry `spec-hash` and `body-hash` headers checked by `specc build --check`.
3. **Eliminate boolean soup.** Replace overlapping boolean flags with explicit tagged-union `enum` states; use `type Name = A | B;` for instant value choices that are not state machines.
4. **Reuse `std::*` before inventing boilerplate.** Prefer embedded `std::resilience`, `std::sync`, `std::flow`, `std::net`, `std::ops`, and `std::ui` machines.
5. **Box logic & I/O into typed holes.** Keep SQL, wire protocols, rendering, and complex math behind `fn` / `effect` / `async effect ... implement;` holes. For `async effect`, always model explicit in-flight states because other events can interleave while awaited.

## Workflow

### 1. Choose the Right Primitives

| Need | Construct |
| :--- | :--- |
| Domain record | `type Order { id: String, qty: u64 }` |
| Type alias | `type PriceMicros = i64;` |
| Closed value choice (not an FSM) | `#[wire(snake_case)] type Side = Long \| Short;` |
| State machine | `enum Name[<T>] { State { ... } -> Next [{ f = expr, .. }] on Event[(a: T)] [when guard], Done -> !, * -> Reset on Abort }` |
| Multi-machine composition | `system App { a: MachineA = Init, ..., atomic Step[(a: T)] { require ...; a: X -> Y on Ev[(a)]; } }` |
| State / transition / system laws | `invariant Target { State { ...; } From -> To [on Ev] { ...; } <global_expr>; }` |
| Pure helper usable in guards/invariants | `fn is_valid(x: u64) -> bool = x > 0;` |
| Typed implementation hole | `fn` / `effect` / `async effect name(a: T) -> R implement;` |

### 2. Author or Update `.spec`

- Import `std::*` or local `self::mod` / `super::mod` modules at the top with `use`.
- Put the initial state of every `enum` **first** — `specc check` checks reachability from the first variant.
- Mark absorbing states with `-> !` (terminal states cannot have outgoing transitions; non-terminal states with zero outgoing transitions fail `specc verify` as deadlocks).
- Use `is Variant` (not `==` / `!=`) when testing payload-carrying variants in `invariant` or `atomic` `require` clauses.
- Coordinate cross-machine invariants with `atomic` blocks inside `system` so `specc verify` proves safety across reachable interleavings.
- Only `//` line comments are supported (no `/* ... */`). String literals are supported in `#[wire("...")]` attributes (not in general guard/invariant expressions).

For full grammar, collection invariants (`forall`, `sum`, `count`), wildcard semantics, and compiler error fixes, read [references/syntax-and-rules.md](./references/syntax-and-rules.md).
For all 6 embedded `std::*` modules (26 machines), read [references/stdlib.md](./references/stdlib.md).

### 3. Validate and Model-Check

```bash
specc check path/to/app.spec
specc verify path/to/app.spec
```

- Fix every `specc check` graph error (unreachable states, duplicate unguarded events, unknown variants/fields, invalid `atomic` steps or `require` clauses).
- Fix every `specc verify` failure:
  - **Deadlock**: add outgoing transition(s) or mark the state terminal (`-> !`).
  - **Counterexample**: inspect the printed shortest trace; add or tighten `atomic` coordination / `require` preconditions so illegal interleavings are impossible.
  - **Warnings**: address unwired enum fields in `atomic` systems (they multiply BFS states) and blocked wildcard steps (`* -> Target on Ev` from a state lacking that transition).

### 4. Compile & Scaffold Holes

Rust target:

```bash
specc build app.spec -o src/gen_spec.rs --holes src/holes.rs
# Optional: derive serde::Serialize / serde::Deserialize
specc build app.spec --serde -o src/gen_spec.rs
# Optional: share one generated std::* / local module crate across many specs
specc std emit --serde -o src/std_modules.rs
specc build app.spec --serde --external-std crate::std_modules --external-mod common=crate::gen_common -o src/gen_spec.rs
# Optional: emit scoped crates (types only, or selected systems + their FSMs)
specc build app.spec --serde --only-types -o src/gen_types.rs
specc build app.spec --serde --only-system App -o src/gen_app.rs
```

Python 3.11+ target:

```bash
specc build app.spec --target python -o gen_spec.py --holes holes.py
```

- `--holes` will not overwrite an existing file unless `--force` is passed.
- Implement holes only in the separate holes module against `Holes` (or category-split `PureHoles`, `EffectHoles`, `AsyncHoles`).
- For full generated Rust/Python APIs (`transition`, `transition_audited`, `META`, `SPEC_HASH`, Python naming) and `specc inspect` / `specc new`, read [references/codegen-and-cli.md](./references/codegen-and-cli.md).

### 5. Verify Sync & Run Tests

```bash
specc test app.spec                       # Rust smoke compile + test
specc test --target python app.spec       # Python 3.11+ smoke test
specc build --check app.spec -o src/gen_spec.rs
```

Always run `specc build --check` before finishing to confirm the generated file matches the `.spec` (`spec-hash`) and was not hand-edited (`body-hash`).

## Working Inside the `spec-lang` Compiler Repo

When modifying `spec-lang` itself (rather than a downstream `.spec` project):

- Keep `Cargo.toml` zero-dependency.
- Update `README.md`, `docs/book/src/`, and `docs/compiler.spec` (`specc check docs/compiler.spec`) for language/CLI/`std::` changes.
- Verify with `cargo test` (zero warnings) and `mdbook build docs/book` if book files changed.
- Only regenerate `tests/golden/readme_example.rs` via `UPDATE_GOLDEN=1 cargo test` when a codegen change is intentional.
