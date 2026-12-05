# Design Notes: A Declarative Spec Language for Human + LLM Systems

## Core Thesis

Maximize the amount of system behavior expressed per line of human-reviewed specification, while boxing LLM-generated code into strictly typed **holes** (`implement;`).

Rather than writing prose prompts and auditing sprawling imperative diffs, a developer authors a compact, formally checkable specification:

- **`type`** — What things are
- **`enum`** — What states they take (with per-state payloads)
- **`->` / `-> !` / `on` / `when`** — What transitions are legal, what triggers them, and what guards permit them
- **`system`** — How independent state machines compose
- **`invariant`** — What must always be true (per-state, across transitions like `Long -> Long { next.stop >= prev.stop; }`, and across a `system`)
- **`fn` / `effect` + `implement;`** — Pure vs. I/O typed holes where an LLM (or human) fills in leaf logic without touching the state machine

---

## Why This Works With LLMs

1. **Eliminates "boolean soup".** Prose prompts lead LLMs to invent overlapping flags (`is_authenticated`, `is_locked`, `is_expired`) that permit illegal states. Explicit state machines force tagged unions where illegal states are unrepresentable.
2. **Keeps invariants front and center.** Transition invariants (e.g., never widen a stop) are structural properties compiled into checks and tests rather than prose guidelines forgotten five refactors later.
3. **Separates pure lifecycle from messy I/O.** Putting `implement;` on `effect send_http(...)` isolates single-attempt HTTP calls from retry loops, backoff timers, and persistence—all of which live in a reusable `Retrying<Req, Res>` state machine.
4. **Enforces hard boundaries via Rust's type system.** Compiling `implement;` declarations into a generated `trait Holes` in a read-only module while the LLM implements that trait in a separate file means `rustc` physically prevents holes from mutating state directly or bypassing transitions.

---

## Prior Art

- **State machines & model checking:** TLA+, Quint, Alloy, Microsoft's P language, Stateright.
- **Tierless / multi-tier full-stack (`@client` / `@server`):** Ur/Web, Links, Electric Clojure, Darklang, Wasp, Encore.
- **Typed holes:** Idris, Agda, Liquid Haskell.

---

## Known Hard Problems & Tradeoffs

1. **Distributed failures & retries:** Never hide retries or sagas behind a magic arrow. Decompose them into explicit, reusable generic state machines (like `Retrying<Req, Res>` or `PendingClose`).
2. **Interleaving explosion:** Composing many small machines creates large event interleavings. A machine-readable IR is the prerequisite to model-checking those interleavings (e.g., via `stateright`).
3. **Live state migrations:** Persisted state machines eventually need schema versioning (`Order@v1 -> Order@v2`) for in-flight rows.
4. **Not everything is a state machine:** Relational queries, vectorized math, and visual layout naturally belong behind `implement;` holes.

---

## Roadmap

- **v1 (implemented here):** Zero-dependency Rust transpiler (`specc`) with 8 fully compiled primitives: `type`, `enum`, `->` / `-> !`, `on`, `when` guards, `system` structs, state/transition/system `invariant`s, and `fn`/`effect` `implement;` holes (`pub trait Holes`).
- **v2:** `stateright` BFS model-checking codegen for finite invariants (catching bugs like uncoordinated `Intersection` timers statically), `after <dur>` timer runtime integration, cross-machine `rule` dispatch, and a `specc fill` CLI loop for synthesizing `todo!()` holes.
- **v3:** `@persist` SQLite/Postgres state snapshotting, audit event logs, deterministic replay harnesses, and `@server` / `@client` / `@remote` / `@replicate` transport & WASM bindings.
