# Chapter 6: Holes, `async effect`, and the LLM Workflow

## What Is a Hole?

A **hole** is a typed blank spot declared with `implement;`. You fix the exact name, parameter types, return type, and I/O boundary; the body is left for you or an LLM to fill in inside a separate Rust file (`src/holes.rs`).

`specc` supports three hole flavors, all compiled into `pub trait Holes`:

```rust
// 1. Pure computation — deterministic math, no I/O, no state across calls
fn build_entry_plan(symbol: String, equity: f64, entry: f64, stop: f64, risk_pct: f64)
    -> Result<EntryPlan, String> implement;

// 2. Synchronous / exclusive I/O — local atomic side effect (e.g., SQLite write)
effect flush_audit_outbox(event_json: String) -> Result<(), String> implement;

// 3. Non-blocking / re-entrant I/O — slow network call; other events may interleave while in flight
async effect submit_market_entry_with_stop(plan: EntryPlan, idempotency_key: String)
    -> Result<u64, String> implement;
```

---

## Drawing the Right Boundary: `fn` vs. `effect` vs. `enum`

Keep the spec small and high-leverage by following one rule:

- **Use `fn ... implement;`** for pure math, formatting, parsing, and scoring.
- **Use `effect` / `async effect ... implement;`** for a **single** external I/O call (one HTTP POST, one SQLite insert, one broker packet).
- **Use `enum`** whenever an operation has **multiple failure points, cleanup on disconnect, or state across time**. If an `effect` makes two sequential network calls where step 1 can succeed and step 2 can fail, break it into a state machine calling two smaller `effect`s.

Everything that isn't a state machine or safety invariant—sizing math, SQL queries, wire serialization, UI layout—belongs behind `implement;`.

---

## The Day-to-Day Human + LLM Workflow

### 1. Design and verify in `.spec`
Write or edit `app.spec` until the state graph, guards, invariants, and holes fit in your head. Run:

```bash
specc check app.spec
specc verify app.spec
```

### 2. Generate the locked Rust skeleton
```bash
specc build app.spec -o src/gen_spec.rs --holes src/holes.rs
```

Treat `src/gen_spec.rs` as **read-only**. Never hand-edit it, and instruct your LLM never to touch it.

### 3. Box the LLM into `src/holes.rs`
Prompt the LLM with a tight contract:

> *"Implement `gen_spec::Holes` in `src/holes.rs` and wire the event loop in `src/main.rs`. Do not edit `src/gen_spec.rs`. All state mutations must go through `.transition(...)` or the generated `atomic` methods."*

Because `src/gen_spec.rs` owns the enums, guards, and invariants, `rustc` makes it impossible for the LLM to invent boolean soup, skip states, or widen a stop.

### 4. Iterating later (Zero Drift)
When requirements change:
1. Edit `app.spec` **first**—never ask the LLM to "just add a state" in Rust.
2. Re-run `specc check`, `specc verify`, and `specc build app.spec -o src/gen_spec.rs`.
3. Run `cargo check`—`rustc` immediately lists every exhaustive `match` and `Holes` method that needs updating.
4. Hand those exact compiler errors to the LLM to update `src/holes.rs` and `src/main.rs`.

---

[← Back to Table of Contents](README.md)
