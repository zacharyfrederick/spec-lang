# Chapter 3: State Machines, Payloads, and Generics

Now that you've built a working project, let's dig deeper into the core building blocks for modeling domain lifecycles.

---

## Plain Data (`type`)

Not everything is a state machine. Configuration, quotes, and plans are plain structs:

```rust
type OrderRequest {
    ticker: String,
    qty: u64,
    limit_price: f64,
}
```

`Map<K, V>` and `Set<T>` compile to Rust's `BTreeMap<K, V>` and `BTreeSet<T>`.

---

## Terminal States (`-> !`)

When a lifecycle ends permanently—like a `Filled` order, a `Refunded` escrow, or a `Stopped` service—mark it with `-> !`:

```rust
enum TwoPhaseCommit {
    Init
        -> Prepared on Prepare
        -> Aborted on Abort,

    Prepared
        -> Committed on Commit
        -> Aborted on Abort,

    Committed -> !,
    Aborted -> !,
}
```

`specc check` rejects any outgoing transition from a `-> !` state, and the generated Rust exposes `is_terminal(&self) -> bool`. Once `Committed`, no late webhook or retry can ever abort it.

---

## Guards (`when`) and Move Semantics

When one event branches into multiple states based on current fields, use `when`:

```rust
enum CircuitBreaker {
    Closed { failures: u8 }
        -> Closed on Success
        -> Closed on Failure when failures < 4
        -> Open on Failure when failures >= 4,

    Open { opens_at: u64 }
        -> HalfOpen on CooldownElapsed,

    HalfOpen
        -> Closed on Success
        -> Open on Failure,
}
```

In Rust, `.transition(self, event, next)` **consumes `self` by value**. If you move `cb` into `Open`, Rust's borrow checker makes it a compile error to accidentally keep using the old `Closed` value afterward:

```rust
let cb = CircuitBreaker::Closed { failures: 4 };
let opened = cb.transition(
    CircuitBreakerEvent::Failure,
    CircuitBreaker::Open { opens_at: 200 },
)?;
// `cb` is moved — using it here won't even compile in Rust!
assert_eq!(opened.state_name(), "Open");
```

---

## Generic State Machines

Just like Rust's `Option<T>` or `Result<T, E>`, you can parameterize state machines so one verified lifecycle works across any payload:

```rust
enum Retrying<Req, Res> {
    Idle
        -> InFlight on Start,

    InFlight { req: Req, attempt: u8 }
        -> Succeeded on Ok
        -> Waiting on TransientErr when attempt < 3
        -> DeadLetter on FatalErr
        -> DeadLetter on TransientErr when attempt >= 3,

    Waiting { req: Req, attempt: u8, retry_at: u64 }
        -> InFlight on RetryDue,

    Succeeded { res: Res } -> !,

    DeadLetter { req: Req, reason: String }
        -> InFlight on ManualReplay,
}
```

You can now instantiate `Retrying<String, u16>` for HTTP webhooks and `Retrying<OrderRequest, String>` for broker orders—sharing the exact same verified retry and dead-letter semantics.

Next: [Chapter 4: Invariants, `is Variant`, and Collection Logic →](04_invariants_and_collections.md)
