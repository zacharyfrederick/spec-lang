# The `spec-lang` Book

*A progressive, hands-on guide to compressing software into formal, human-readable specifications—from a 6-line turnstile to a multi-file IBKR trading engine.*

## Table of Contents

1. [Getting Started & Hello, Turnstile](01_getting_started.md) — Installing `specc`, writing your first 6-line state machine, intentionally breaking it with `specc check`, and inspecting the generated Rust.
2. [Hands-On Tutorial: Building a Vending Machine](02_tutorial_vending_machine.md) — Step-by-step project adding payloads, `when` guards, `invariant`s, `implement;` holes, and real Rust `holes.rs` + `cargo test`.
3. [State Machines, Payloads, and Generics](03_state_machines_and_guards.md) — Deep dive into `type`, `enum`, terminal `-> !`, generic machines (`Retrying<Req, Res>`), and Rust move semantics.
4. [Invariants, `is Variant`, and Collection Logic](04_invariants_and_collections.md) — From simple state checks to `prev`/`next` transition invariants, eliminating shadow booleans with `is`, and relational `forall` / filtered `sum` / `count` over `Map`s.
5. [Systems, `specc verify`, and `atomic` Coordination](05_systems_atomics_and_verification.md) — Catching a real concurrency bug in `Intersection` with static BFS model checking, then proving it safe with `atomic`.
6. [Modules and the Standard Library (`std`)](06_modules_and_std.md) — Compressing 40 lines to 8 with `use std::*`, touring all 5 embedded `std` modules, and organizing multi-file specs.
7. [Capstone: Holes, `async effect`, and a Real Multi-File System](07_holes_and_building_a_real_system.md) — Walking through `examples/ibkr_order_entry/`, drawing the `fn` / `effect` / `async effect` / `enum` boundary, and the Human + LLM workflow.

---

*For the full catalog of runnable examples, see [`docs/examples.md`](../examples.md).*
