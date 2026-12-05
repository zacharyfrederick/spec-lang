# Introduction

Welcome to *The `spec-lang` Book*!

## What Is `spec-lang`?

`spec-lang` is a small, Rust-like **specification language** and compiler (`specc`) for describing how a software system behaves—its legal states, allowed transitions, guards, invariants, and external I/O boundaries—without drowning in implementation syntax.

It is **not** a general-purpose programming language. You don't write SQL queries, HTTP parsers, math libraries, or UI layouts in `spec-lang`. Instead, `spec-lang` compiles your specification into **real, standalone Rust**:

- Tagged `enum`s with per-state payloads
- Consuming `transition(self, event, next)` methods with compiled `when` guards and `invariant` checks
- Composed `system` structs with `atomic` multi-machine handovers and `Map`/`Vec` collection invariants
- A `pub trait Holes` for every `implement;` declaration, where you—or an LLM—fill in the leaf implementation details

---

## Why Does It Exist?

Software gets hard when the behavior that actually matters—what states are valid, what happens when a network call drops halfway through, what invariants must never break under concurrency—gets scattered across thousands of lines of imperative code.

Eventually, **neither a human nor an LLM can hold the whole program in their head.**

This creates two familiar failure modes:
1. **Boolean soup:** Scattered flags (`is_connected`, `is_locked`, `pending_cancel`, `stop_dirty`) allow dozens of impossible state combinations that you end up defending against with ad-hoc `if` checks everywhere.
2. **LLM drift:** When you prompt an LLM in prose to build or modify a system, invariants buried in paragraph 4 of a prompt quietly disappear three refactors later.

`spec-lang` solves both by **compressing the control plane** into a formal specification that fits in ~50–200 lines:

- **Humans own the spec** — small enough to read in two minutes, formal enough for `specc check` and `specc verify` to validate statically.
- **`specc` + `rustc` enforce the walls** — illegal states won't compile, guards and invariants are checked on every transition, and `implement;` holes live in a separate file (`src/holes.rs`) that physically cannot mutate private state directly.
- **LLMs work inside typed holes** — filling in pure math (`fn`), local I/O (`effect`), and non-blocking network calls (`async effect`) without ever being able to break the architecture.

---

## Why This Works (The Technical Foundation)

This design isn't just stylistic—it rests on five concrete properties from type theory and formal methods:

1. **Sum types collapse exponential state spaces:** Ten boolean flags create 2¹⁰ = 1,024 possible states (most of them illegal). A disjoint union (`enum`) only carries fields in the states where they exist—illegal combinations have cardinality zero.
2. **Inductive invariants:** Checking an invariant on the initial state (`System::new()`) and on every legal transition (`transition()` / `atomic`) is mathematical induction over execution traces—no reachable state can ever violate the invariant.
3. **Decidable verification:** General Turing-complete code cannot be exhaustively verified (Rice's Theorem). Separating a **finite control plane** (`enum` + `system` + `atomic`) from **Turing-complete leaf holes** (`implement;`) makes safety and deadlock checks decidable via graph search (`specc verify`).
4. **Affine ownership:** Consuming `self` in `transition(self, event, next)` uses Rust's move semantics so stale states cease to exist once transitioned—preventing double-closes and use-after-transition bugs at compile time.
5. **Pure transitions + boxed effects:** Isolating I/O behind `trait Holes` keeps the transition engine pure and deterministic, giving you exact event-log replay and physically preventing LLM-written code from mutating state it wasn't given.

---

## What You Will Learn

This book moves progressively from a 4-line turnstile to a multi-file production trading system:

- **Chapters 1–2 (Getting Started):** Install `specc`, break and fix your first state machine, and build a complete Cargo-backed **Vending Machine** project with guards, invariants, and `src/holes.rs`.
- **Chapters 3–5 (Core Language):** Master terminal states (`-> !`), generic machines (`Retrying<Req, Res>`), `prev`/`next` transition invariants, `is Variant`, relational `forall` / filtered `sum` / `count` collection invariants, and static BFS model checking (`specc verify`) with `atomic` steps.
- **Chapters 6–7 (Building Real Systems):** Compress 40-line machines to 8 lines with the embedded `std::` library (`resilience`, `sync`, `flow`, `net`, `ops`), organize multi-file `self::` specs, and walk through a real multi-file **IBKR Order Entry** system.

---

## Reading Locally

This book is built with [`mdBook`](https://rust-lang.github.io/mdBook/):

```bash
mdbook serve docs/book --open
```

Ready to begin? Head to [Chapter 1: Getting Started & Hello, Turnstile →](01_getting_started.md).
