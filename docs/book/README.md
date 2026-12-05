# The `spec-lang` Book

*A guide to compressing software into formal, human-readable specifications—and letting `rustc` and LLMs handle the rest.*

## Table of Contents

1. [Getting Started](01_getting_started.md) — Installing `specc`, creating your first project, and the human + LLM contract.
2. [State Machines, Payloads, and Guards](02_state_machines_and_guards.md) — `type`, `enum`, `->` / `-> !`, `on`, `when`, and consuming Rust transitions.
3. [Invariants and Collections](03_invariants_and_collections.md) — State invariants, transition invariants, `is Variant`, and `Map`/`Vec` invariants (`forall`, `sum`, `count`).
4. [Systems, `atomic` Steps, and Model Checking](04_systems_atomics_and_verification.md) — Composing machines, finding bugs statically with `specc verify`, and coordinating with `atomic`.
5. [Modules and the Standard Library (`std`)](05_modules_and_std.md) — Rust-style `use` imports, touring `std::resilience`, `std::sync`, `std::flow`, `std::net`, and `std::ops`, and multi-file projects.
6. [Holes, `async effect`, and the LLM Workflow](06_holes_and_llm_workflow.md) — Drawing the `fn` / `effect` / `async effect` / `enum` boundary and iterating on real systems without drift.

---

*For a catalog of 12+ real-world examples (including multi-file trading and IBKR order entry systems), see [`docs/examples.md`](../examples.md).*
