# Chapter 2: State Machines, Payloads, and Guards

## Data Types (`type`)

Use `type` to declare plain domain structs:

```rust
type OrderRequest {
    ticker: String,
    qty: u64,
    limit_price: f64,
}
```

`specc` compiles `type` directly to a `#[derive(Debug, Clone, PartialEq)] pub struct` in Rust. Standard collection aliases `Map<K, V>` and `Set<T>` compile to `BTreeMap<K, V>` and `BTreeSet<T>`.

---

## State Machines (`enum`)

In `spec-lang`, every `enum` is a **state machine**. Variants can carry per-state typed payloads, and arrows (`->`) declare every legal transition:

```rust
enum Position {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long { entry: f64, quantity: u64, stop: f64 }
        -> Long on RaiseStop
        -> Closed on Close,

    Short { entry: f64, quantity: u64, stop: f64 }
        -> Short on LowerStop
        -> Closed on Close,

    Closed -> !,
}
```

### What `specc check` enforces statically
Before any Rust is generated, `specc check` verifies that:
- Every `-> Target` refers to a declared variant.
- Every state is reachable from the first declared variant (no dead/orphan states).
- Terminal states marked with `-> !` have **no** outgoing transitions.
- No state has duplicate unguarded `on Event` transitions.

### Generic State Machines
State machines can be parameterized by type variables, just like Rust enums:

```rust
enum Retrying<Req, Res> {
    Idle -> InFlight on Start,
    InFlight { req: Req, attempt: u8 }
        -> Succeeded on Ok
        -> DeadLetter on FatalErr,
    Succeeded { res: Res } -> !,
    DeadLetter { req: Req, reason: String } -> InFlight on ManualReplay,
}
```

---

## Guards (`when`)

When the same event can lead to different states depending on current state fields, attach a `when` guard:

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

Guards are compiled directly into the generated Rust `transition(...)` method. If a guard evaluates to `false`, `transition(...)` returns `Err(TransitionError::GuardFailed("failures >= 4"))` instead of silently mutating state.

---

## What `specc build` Generates

For every `enum Name`, `specc` emits:
1. `pub enum Name { ... }` — real Rust tagged union with per-state payloads.
2. `pub enum NameEvent { ... }` — every unique `on Event` trigger.
3. `pub fn state_name(&self) -> &'static str` and `pub fn is_terminal(&self) -> bool`.
4. `pub fn transition(self, event: NameEvent, next: Self) -> Result<Self, TransitionError>` — **consumes `self`** by value (preventing use of stale states!), checks that `(prev_variant, event, next_variant)` is a declared edge, evaluates any `when` guard, checks all invariants, and returns `Ok(next)` or `Err(TransitionError)`.

```rust
let pos = Position::Flat
    .transition(PositionEvent::Buy, Position::Long { entry: 100.0, quantity: 10, stop: 95.0 })?;
```

Next: [Chapter 3: Invariants and Collections →](03_invariants_and_collections.md)
