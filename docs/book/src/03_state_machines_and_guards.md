# Chapter 3: State Machines, Types, and Guards

Now that you've built a working project, here is the complete reference for types, state machines, guards, generics, and the Rust API `specc` generates.

---

## Built-In Types & Plain Structs (`type`)

`spec-lang` uses Rust's primitive type names directly, plus two shorthand collection types:

| `spec-lang` Type | Generated Rust Type |
| :--- | :--- |
| `bool`, `u8`, `u16`, `u32`, `u64`, `usize`, `i64`, `f64`, `String`, `()` | Identical Rust types |
| `Option<T>`, `Result<T, E>`, `Vec<T>` | Identical Rust types |
| `Map<K, V>` | `std::collections::BTreeMap<K, V>` |
| `Set<T>` | `std::collections::BTreeSet<T>` |

Declare plain data structs with `type`:

```rust
type OrderRequest {
    item_id: String,
    qty: u64,
    unit_price: f64,
}
```

---

## Terminal States (`-> !`)

When a lifecycle ends permanently—like a `Committed` transaction or a `Stopped` server—mark it with `-> !`:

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

- `specc check` rejects any outgoing transition from a `-> !` state.
- Wildcard transitions (`* -> ...`) never apply to `-> !` states.
- Generated Rust exposes `is_terminal(&self) -> bool`.

---

## Guards (`when`) & Valid Operators

Guards support standard comparison, boolean, and arithmetic operators over the current state's fields: `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`, `+`, `-`, `*`, `/`, and parentheses.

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

Because `transition(self, event, next)` **consumes `self` by value**, Rust's borrow checker makes it a compile error to accidentally reuse an old state after transitioning:

```rust
fn fail_breaker(cb: CircuitBreaker) -> Result<CircuitBreaker, TransitionError> {
    let opened = cb.transition(
        CircuitBreakerEvent::Failure,
        CircuitBreaker::Open { opens_at: 200 },
    )?;
    // `cb` was moved; attempting to use `cb` here fails to compile.
    Ok(opened)
}
```

---

## Generic State Machines

Parameterize reusable lifecycles with type variables (no trait bounds needed in `.spec`):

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

You instantiate a generic machine inside a `system` (Chapter 4) by supplying concrete type arguments, e.g. `delivery: Retrying<String, u16> = Idle`.

---

## Summary of the Generated Rust API (for `enum Foo`)

| Generated Item | Purpose |
| :--- | :--- |
| `pub enum Foo { ... }` | Tagged union (`#[derive(Debug, Clone, PartialEq)]`) |
| `pub enum FooEvent { ... }` | Copyable event tag enum with `.name(self) -> &'static str` |
| `Foo::state_name(&self) -> &'static str` | Current variant name |
| `Foo::is_terminal(&self) -> bool` | `true` for `-> !` variants |
| `Foo::transition(self, event, next) -> Result<Self, TransitionError>` | Enforces legal edge, `when` guard, state & transition invariants |
| `pub enum TransitionError` | `InvalidTransition { from, event, to }`, `GuardFailed(&'static str)`, `InvariantViolation(&'static str)` |

Next: [Chapter 4: Systems, `specc verify`, and `atomic` Coordination →](04_systems_atomics_and_verification.md)
