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

## Concurrency Model (Declarations, Not Primitives)

`spec-lang` deliberately avoids low-level concurrency primitives (`Mutex`, `Arc`, `spawn`, channels)—those belong in the Rust runtime. Instead, concurrency is expressed through three declarative concepts:

1. **`atomic` multi-machine transitions (implemented):** Declares coordinated steps across multiple machines in a `system` that commit indivisibly after invariant checks—allowing `specc verify` to prove coordinated systems safe (see `examples/coordinated_intersection.spec`).
2. **`async effect` re-entrancy (implemented):** Marks an external I/O hole as non-blocking so readers and LLMs know other events may interleave while the effect is in flight (requiring explicit in-flight states like `EnteringLong`).
3. **`serialized` boundaries (planned):** Declares per-key actor/queue serialization (e.g., per `symbol` or `campaign_id` in a `Map`) so both the driver and model checker know which transitions run concurrently vs. strictly ordered.

---

## Roadmap

- **v1 (implemented here):** Zero-dependency Rust & Python 3.11+ transpiler (`specc`) with `use` modules + 6 embedded `std::` libraries (`resilience`, `sync`, `flow`, `net`, `ops`, `ui`), `type` structs/aliases/unions, `enum`, `->` / `-> !`, `* ->` wildcards, `on`, `when` guards, pure `fn` helpers, `system` + `atomic` transitions (including `* -> Target` wildcards & `require` guards), state/transition/`system` `invariant`s (`is Variant`, `forall`, filtered `sum`, `count`), `specc verify` static BFS model checking, `specc inspect --json`, dual-hash `build --check`, opt-in `--serde` / `--reactive leptos`, and `fn`/`effect`/`async effect` `implement;` holes (unified `Holes` + category-split `PureHoles` / `EffectHoles` / `AsyncHoles`).
- **v2:** Distributed systems verification (`durable`/`volatile` crash recovery, `verify` fault-model blocks with symmetry reduction, `eventually` liveness properties), `serialized` per-key boundaries, `after <dur>` durable timers, cross-machine `rule` dispatch, and `specc fill` hole synthesis.
- **v3:** Durable state snapshotting + deterministic event-log replay, `topology` blocks for multi-tier client/server authority, and `kernel` differential oracles for SIMD/CUDA/Triton & spec-first ML ops.
