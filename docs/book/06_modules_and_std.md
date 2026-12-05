# Chapter 6: Modules and the Standard Library (`std`)

Once your specs grow past a single machine, you shouldn't keep rewriting retries, circuit breakers, rate limits, leases, or subscriptions from scratch.

---

## Compressing 40 Lines to 8 with `use std::*`

Instead of re-declaring `Retrying<Req, Res>` in every project, import it from the embedded standard library:

```rust
use std::resilience::Retrying;

system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
```

You can also group imports just like Rust:

```rust
use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::sync::{Idempotency, VersionedCache};
```

---

## Browsing `std` from the CLI

`std` is embedded directly inside the `specc` binary—no package registry or network access required:

```bash
specc std            # list all 5 modules and their exports
specc std net        # print std/net.spec
```

| Module | Exports | Built-in Guarantees |
| :--- | :--- | :--- |
| **`std::resilience`** | `Retrying<Req, Res>`, `CircuitBreaker`, `TokenBucket`, `Bulkhead` | Bounded retries/dead-letter, error tripping, `tokens <= capacity`, `in_flight < limit` |
| **`std::sync`** | `Lease`, `Idempotency<Res>`, `Outbox<Msg>`, `VersionedCache<T>`, `TwoPhaseCommit` | Strictly monotonic fencing tokens, exact-once dedup, durable outbox, `next.version >= prev.version`, prepare/commit atomicity |
| **`std::flow`** | `Approval<Action>`, `SagaStep<Out>`, `Job<In, Out>` | Human sign-off, compensating sagas, lease-expiring worker jobs |
| **`std::net`** | `Connection`, `StreamCursor`, `Subscription` | Bounded reconnects + terminal `Closed`, `next.seq > prev.seq`, `when watchers == 0` unsubscribe guard |
| **`std::ops`** | `GracefulShutdown`, `FeatureFlag` | Draining `in_flight` to `0` before terminal `Stopped`, `pct > 0 && pct <= 100` |

---

## Multi-File Local Modules (`self::` and `super::`)

Split large applications into focused `.spec` files using `self::` and `super::`:

```text
examples/ibkr_order_entry/
├── broker.spec        # BrokerSession (socket + link + rate limit + bulkhead)
├── book.spec          # CampaignPosition (Long/Short) + ReconcileState + SymbolBook
└── order_entry.spec   # Top-level OrderEntryApp + book-wide invariants + holes
```

In `order_entry.spec`:

```rust
use std::ops::{FeatureFlag, GracefulShutdown};
use self::broker::{BrokerSession, IbkrLink};
use self::book::{BrokerSymbol, CampaignBook, CampaignPosition, ReconcileState};
```

`specc build order_entry.spec` resolves all local and transitive `std::` imports into one self-contained Rust module—ready to compile with `rustc` or drop into `src/gen_spec.rs`.

Next: [Chapter 7: Capstone — Holes, `async effect`, and a Real Multi-File System →](07_holes_and_building_a_real_system.md)
