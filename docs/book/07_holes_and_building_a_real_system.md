# Chapter 7: Capstone — Holes, `async effect`, and a Real Multi-File System

To see every piece working together at real-world scale, open [`examples/ibkr_order_entry/`](../../examples/ibkr_order_entry/)—a complete IBKR day/swing order entry control plane compressed into **3 files (~200 lines total)**.

---

## 1. Layering a Real System

Rather than mirroring messy imperative classes, the spec splits the app into four clean responsibilities:

1. **Broker Gate (`broker.spec`):**
   Composes `std::net::{Connection, StreamCursor}`, `std::resilience::{TokenBucket, Bulkhead, CircuitBreaker}`, and `IbkrLink` (`Tws1100` / `1101` / `1102`) with `atomic` handshakes (`CompleteHandshake`, `DropAndClose`).
   Running `specc verify examples/ibkr_order_entry/broker.spec` statically proves **0 violations** across all reachable states.
2. **Campaign Lifecycle (`book.spec`):**
   Uses one unified Long/Short `CampaignPosition` machine—making concurrent mutations on the same campaign and `Closed + ActiveStop` states **unrepresentable** without separate lock sets. Pairs it with `ReconcileState`, `std::net::Subscription`, `std::sync::VersionedCache`, and `std::flow::Approval`.
3. **Book-Wide Safety (`order_entry.spec`):**
   Keys `campaigns` by `campaign_id` (allowing multiple campaigns on the same ticker) alongside `broker_symbols`, enforced by three compiled `Map` invariants:
   - Per-campaign safety: `forall c in campaigns { c.live_stop_qty + c.open_exit_qty <= c.campaign_qty };`
   - Per-ticker over-protection: `forall b in broker_symbols { sum(c in campaigns where c.symbol == b.symbol => c.live_stop_qty + c.open_exit_qty) <= b.broker_qty };`
   - IBKR market-data cap: `count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines;`
4. **Ledger & Ops (`order_entry.spec`):**
   `exec_dedup` (`Idempotency`), `audit_outbox` (`Outbox`), `journal_export` (`Retrying`), `adaptive_algo` (`FeatureFlag`), and `lifecycle` (`GracefulShutdown`).

---

## 2. Drawing the `fn` vs. `effect` vs. `async effect` Boundary

```rust
// Pure math — deterministic, zero I/O
fn build_entry_plan(symbol: String, is_short: bool, equity: f64, entry: f64, stop: f64, risk_pct: f64)
    -> Result<EntryPlan, String> implement;

// Synchronous local I/O — atomic SQLite write
effect flush_audit_outbox(event_json: String) -> Result<(), String> implement;

// Non-blocking network I/O — other events (fills, Tws1100) may interleave while in flight
async effect submit_market_entry_with_stop(plan: EntryPlan, idempotency_key: String)
    -> Result<u64, String> implement;
```

**Rule of thumb:**
- Put math, sizing, parsing, and formatting in `fn ... implement;`.
- Put single atomic I/O calls in `effect` / `async effect ... implement;`.
- Put anything with multi-step partial failures, cleanup on disconnect, or cross-entity invariants into an `enum` or `system`.

---

## 3. The Human + LLM Iteration Loop

Once your spec is checked and verified:

```bash
specc check examples/ibkr_order_entry/order_entry.spec
specc verify examples/ibkr_order_entry/broker.spec
specc build examples/ibkr_order_entry/order_entry.spec -o src/gen_spec.rs --holes src/holes.rs
```

1. **Keep `src/gen_spec.rs` read-only.** Never hand-edit it; tell your LLM never to edit it.
2. **Let the LLM implement `src/holes.rs` and `src/main.rs`** against the generated types, `transition(...)`, `atomic` methods, and `check_invariants()`.
3. **When requirements change, edit `.spec` first**, regenerate `src/gen_spec.rs`, run `cargo check`, and hand `rustc`'s exact exhaustiveness/signature errors to the LLM.

The spec stays small enough to hold in your head; `specc` and `rustc` make sure the running program can never drift from it.

---

[← Back to Table of Contents](README.md)
