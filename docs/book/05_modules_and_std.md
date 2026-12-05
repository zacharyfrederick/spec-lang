# Chapter 5: Modules and the Standard Library (`std`)

## Rust-Style Imports (`use`)

Split larger systems across multiple `.spec` files using Rust-style `use` declarations:

```rust
use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::sync::Idempotency;
use self::broker::{BrokerSession, IbkrLink};
use super::shared::Quote;
```

- **`std::<module>`** loads from the embedded standard library baked into `specc` (works offline, zero setup).
- **`self::<module>`** and **`super::<module>`** resolve relative `.spec` files on disk.
- `specc check` detects circular imports, missing modules, and nonexistent item names.
- `specc build` emits each imported module as an inline Rust `pub mod` and automatically re-exports `<Enum>Event` alongside every imported `enum`.

---

## Touring the Embedded Standard Library (`specc std`)

Run `specc std` anytime to see every built-in module and export, or `specc std <name>` to read its exact spec:

```bash
specc std
specc std resilience
```

| Module | Exports | What they guard |
| :--- | :--- | :--- |
| **`std::resilience`** | `Retrying<Req, Res>`, `CircuitBreaker`, `TokenBucket`, `Bulkhead` | Bounded retries/dead-lettering, error tripping, API rate caps (`tokens <= capacity`), concurrency caps (`in_flight < limit`) |
| **`std::sync`** | `Lease`, `Idempotency<Res>`, `Outbox<Msg>`, `VersionedCache<T>`, `TwoPhaseCommit` | Monotonic fencing tokens, exact-once execution, durable outbox delivery, stale-overwrite prevention (`next.version >= prev.version`), prepare/commit atomicity |
| **`std::flow`** | `Approval<Action>`, `SagaStep<Out>`, `Job<In, Out>` | Human-in-the-loop sign-off, compensating sagas, lease-expiring background jobs |
| **`std::net`** | `Connection`, `StreamCursor`, `Subscription` | Bounded reconnects + terminal `Closed`, strictly increasing sequence numbers (`next.seq > prev.seq`), watcher-guarded streaming (`when watchers == 0`) |
| **`std::ops`** | `GracefulShutdown`, `FeatureFlag` | Draining `in_flight` to `0` before terminal `Stopped`, percentage-bounded rollouts (`pct > 0 && pct <= 100`) |

---

## Why `std` Matters: Information Density

With `std::`, a complete webhook delivery spec with bounded retries and dead-lettering is **8 lines**:

```rust
use std::resilience::Retrying;

system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
```

And a multi-file production architecture (like [`examples/ibkr_order_entry/`](../../examples/ibkr_order_entry/)) stays under ~200 lines across 3 files (`broker.spec`, `book.spec`, `order_entry.spec`) because all reliability, streaming, caching, and shutdown plumbing comes from `std::`.

Next: [Chapter 6: Holes, `async effect`, and the LLM Workflow →](06_holes_and_llm_workflow.md)
