# Chapter 3: State Machines, Types, and Guards

Now that you've built a working project, here is the complete reference for types, state machines, guards, generics, and the Rust API `specc` generates.

---

## Built-In Types & Plain Structs (`type`)

`spec-lang` uses Rust's primitive type names directly, plus two shorthand collection types:

| `spec-lang` Type | Generated Rust Type |
| :--- | :--- |
| `bool`, `u8`, `u16`, `u32`, `u64`, `u128`, `usize`, `i8`, `i16`, `i32`, `i64`, `i128`, `isize`, `f32`, `f64`, `String`, `()` | Identical Rust types |
| `Option<T>`, `Result<T, E>`, `Vec<T>` | Identical Rust types |
| `Map<K, V>` | `std::collections::BTreeMap<K, V>` |
| `Set<T>` | `std::collections::BTreeSet<T>` |

Declare plain data structs with `type Name { ... }`, or define **type aliases** with `type Name = TargetType;` for domain-specific units (such as scaled fixed-point integers or named collection types):

```rust
type PriceTicks = i64;
type UsdcMicros = i128;

type OrderRequest {
    item_id: String,
    qty: u64,
    limit_price: PriceTicks,
    notional: UsdcMicros,
}
```

Type aliases compile to `pub type Name = ...;` in Rust (mapping `Map<` and `Set<` to `BTreeMap<` and `BTreeSet<`) and `Name = ...` in Python, and can be imported across modules with `use` and used anywhere a type expression is accepted.

### Closed Value Sum Types (`type Name = A | B | C;`)

When a field has a fixed closed set of values—such as an order role, market-data tier, or sort key—and is **not** a state machine with transitions, declare a closed value union under `type`:

```rust
type OrderRole = Entry | ProtectiveStop | PartialExit;

fn is_cancelable(role: OrderRole) -> bool =
    role == OrderRole::PartialExit;
```

- Keeps **`type`** for *what things are* (structs, aliases, closed value unions) and **`enum`** strictly for *what states they take* (state machines with transitions).
- Compiles to a plain `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub enum OrderRole { ... }` in Rust (plus `Serialize`/`Deserialize` under `--serde`) and `class OrderRole(str, Enum)` in Python, with no transition graph or deadlock checks.
- Usable in struct fields, state payloads, `when` guards, `invariant`s, pure `fn` helpers, `implement;` holes, `system` field initializers (`role: OrderRole = Entry`), and `use` imports.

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
| `Foo::META` / `Foo::meta() -> &'static MachineMeta` | Compile-time static state-graph reflection (`StateMeta` + `TransitionMeta`) for visualizers and inspectors |
| `Foo::state_name(&self) -> &'static str` | Current variant name |
| `Foo::is_terminal(&self) -> bool` | `true` for `-> !` variants |
| `Foo::transition(self, event, next) -> Result<Self, TransitionError>` | Enforces legal edge, `when` guard, state & transition invariants |
| `Foo::transition_audited(self, event, next) -> Result<(Self, TransitionRecord), TransitionError>` | Delegates to `transition(...)` and returns a `TransitionRecord` stamped with `SPEC_HASH` for audit logs |
| `pub enum TransitionError` | Implements `std::fmt::Display` and `std::error::Error`; variants `InvalidTransition { from, event, to }`, `GuardFailed(&'static str)`, `InvariantViolation(&'static str)` |

Every generated Rust file also exports four zero-dependency reflection and audit structs—`StateMeta`, `TransitionMeta`, `MachineMeta`, and `TransitionRecord`—so runtime state-machine inspectors and tamper-evident audit logs can query the exact spec graph without parsing `.spec` files at runtime:

```rust
let meta = CircuitBreaker::meta();
assert_eq!(meta.name, "CircuitBreaker");

let (opened, record) = CircuitBreaker::Closed { failures: 4 }.transition_audited(
    CircuitBreakerEvent::Failure,
    CircuitBreaker::Open { opens_at: 200 },
)?;
assert_eq!(record.machine, "CircuitBreaker");
assert_eq!(record.from, "Closed");
assert_eq!(record.event, "Failure");
assert_eq!(record.to, "Open");
assert_eq!(record.spec_hash, SPEC_HASH);
```

Next: [Chapter 4: Systems, `specc verify`, and `atomic` Coordination →](04_systems_atomics_and_verification.md)
