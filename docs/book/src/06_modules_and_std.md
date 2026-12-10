# Chapter 6: Modules and the Standard Library (`std`)

Once your specs grow past a single machine, you shouldn't keep rewriting retries, circuit breakers, rate limits, leases, or subscriptions from scratch.

---

## Importing from `std::*`

`spec-lang` bundles six verified standard library modules directly inside the `specc` binary. Import items with Rust-style `use` syntax:

```rust
use std::resilience::Retrying;

system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
```

Notice how `WebhookDelivery::new(idempotency_key: String)` takes only the plain field (`idempotency_key`) and automatically initializes `delivery: Retrying::Idle`.

Driving it in Rust:

```rust
let mut wh = WebhookDelivery::new("evt-42".to_string())?;
wh.delivery = wh.delivery.transition(
    RetryingEvent::Start,
    Retrying::InFlight { req: "{\"ok\":true}".to_string(), attempt: 1 },
)?;
```

*(When you import an `enum` like `Retrying`, `specc` automatically re-exports `RetryingEvent` alongside it.)*

You can also group imports:

```rust
use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::sync::{Idempotency, VersionedCache};
```

---

## Browsing `std` from the CLI

```bash
specc std            # list all 6 modules and their exports
specc std ui         # print std/ui.spec
```

| Module | Exports | Plain-English Purpose |
| :--- | :--- | :--- |
| **`std::resilience`** | `Retrying<Req, Res>`, `CircuitBreaker`, `TokenBucket`, `Bulkhead` | Bounded retries + dead-letter queue; trip open after N failures; rate-limit tokens (`tokens <= capacity`); cap concurrent in-flight work (`in_flight < limit`) |
| **`std::sync`** | `Lease`, `Idempotency<Res>`, `Outbox<Msg>`, `VersionedCache<T>`, `TwoPhaseCommit` | Distributed lock with strictly increasing token numbers; at-most-once execution guard; reliable message outbox; cache that rejects older versions; prepare/commit/abort |
| **`std::flow`** | `Approval<Action>`, `SagaStep<Out>`, `Job<In, Out>` | Human sign-off (`Pending -> Approved / Denied / Expired`); reversible workflow step; background job with lease expiration |
| **`std::net`** | `Connection`, `StreamCursor`, `Subscription` | Bounded reconnects + permanent `Closed`; ordered stream rejecting duplicate sequence numbers; live subscription that refuses `Unsubscribe` while `watchers > 0` |
| **`std::ops`** | `GracefulShutdown`, `FeatureFlag` | Service shutdown that drains `in_flight` to `0` before `Stopped`; rollout flag with `pct` in `1..=100` |
| **`std::ui`** | `InputFocus<M>`, `PointerCapture<T>`, `EpochFetch<T>`, `SyncedFeed<T>`, `DraftSubmit<Draft, Intent>`, `SavedDraft<T>`, `Optimistic<T>`, `ArmedCommit<Target>`, `StreamViewport` | Single-owner keyboard/modal focus & pointer capture; monotonic-epoch async queries & live snapshot+delta feeds; validated forms, dirty-tracked settings, optimistic rollbacks, two-phase armed confirmations, and follow/pinned stream viewports |

> **Frontend UX Rule of Thumb:** Put instant, unconstrained UI preferences (themes, active tabs, filters, sidebar toggles) in plain `type` unions and structs with `invariant` bounds—not state machines. Reserve `std::ui` machines for attention/pointer ownership, async races, form/settings lifecycles, and safety-interlocked actions, and push DOM/Canvas rendering behind `EffectHoles` / `PureHoles` (see [`examples/perp_terminal_ux.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/examples/perp_terminal_ux.spec)).

---

## Multi-File Local Modules (`self::` and `super::`)

Split large applications across local `.spec` files using `self::` (same directory) and `super::` (parent directory):

- `use self::broker::{BrokerSession, IbkrLink};` loads `broker.spec` next to the current file.
- `use super::shared::Quote;` loads `../shared.spec`.

When `specc build` compiles a multi-file spec into a single standalone Rust file, each imported module is emitted as an inline Rust submodule (`std::net` → `pub mod std_net`, `self::broker` → `pub mod mod_broker`), and your `use` items are re-exported at the root with `pub use`.

Shared **library modules** that contain only type aliases (`type PriceMicros = i64;`), `type` structs, and pure `fn` helpers (with zero `enum` or `system` machines) are also first-class: they can be imported via `use self::types::{...}` and verified standalone with `specc check` and `specc test`.

Next: [Chapter 7: Capstone — Holes, `async effect`, and a Real Multi-File System →](07_holes_and_building_a_real_system.md)
