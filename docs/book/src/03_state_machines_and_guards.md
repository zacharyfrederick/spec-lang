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
- Compiles to a plain `#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)] pub enum OrderRole { ... }` in Rust (plus `Serialize`/`Deserialize` under `--serde`) and `class OrderRole(str, Enum)` in Python, with no transition graph or deadlock checks.
- Usable in struct fields, state payloads, `when` guards, `invariant`s, pure `fn` helpers, `implement;` holes, `system` field initializers (`role: OrderRole = Entry`), and `use` imports.

#### Wire-Format Enum Codecs (`#[wire(...)]`)

When a closed value union crosses an HTTP API, JSON payload, or SQL column, attach `#[wire(...)]` so `specc` generates deterministic, zero-dependency string codecs instead of hand-written parsing boilerplate:

```rust
#[wire(snake_case)]
type StagedOrderStatus = PendingApproval | Approved | Executed | Rejected;

type McpScope =
    #[wire("market:read")] MarketRead
  | #[wire("account:read")] AccountRead
  | #[wire("orders:stage")] OrdersStage
  | #[wire("orders:execute")] OrdersExecute;
```

Supported container casings before `type Name = ...;`:

| Attribute | Example (`PendingApproval`) |
| :--- | :--- |
| `#[wire(snake_case)]` | `"pending_approval"` |
| `#[wire(kebab_case)]` | `"pending-approval"` |
| `#[wire(camel_case)]` | `"pendingApproval"` |
| `#[wire(pascal_case)]` | `"PendingApproval"` |
| `#[wire(screaming_snake)]` | `"PENDING_APPROVAL"` |
| `#[wire(lowercase)]` | `"pendingapproval"` |

- **Per-variant explicit overrides:** Place `#[wire("literal")]` before any `|`-separated variant (with or without a container `#[wire(...)]`) for custom wire names such as `"market:read"` or acronym spellings.
- **Compile-time validation:** `specc check` rejects empty wire strings, duplicate resolved wire strings within the same value enum, unknown casing names, and `#[wire(...)]` on non-value-enum items.
- **Generated Rust API:** Any value enum carrying container `#[wire(...)]` or at least one variant `#[wire("...")]` emits `pub const ALL: &'static [Self]`, `pub const fn as_str(&self) -> &'static str`, `AsRef<str>`, `Display`, `FromStr<Err = String>`, and per-variant `#[serde(rename = "...")]` when `--serde` is passed. Unannotated value enums omit these helpers for zero overhead.
- **Generated Python & Introspection:** `--target python` emits the resolved wire strings as `Enum` values (e.g. `MarketRead = "market:read"`), and `specc inspect --json` includes a `"wire"` mapping for annotated value enums.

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

## Parameterized Events & Declarative Field Updates (`on Event(args)` + `..`)

When a state carries several payload fields, constructing the entire next variant at every Rust call site adds repetitive boilerplate. Instead, declare **event parameters** (`on Event(arg: Type)`) and **declarative target field updates** (`-> Target { field = expr, .. }`) directly in the `.spec` ([`examples/wiki_draft.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/examples/wiki_draft.spec)):

```rust
enum WikiDraft {
    Idle
        -> Editing { slug = slug, title = title, body = body, rev = rev }
           on Open(slug: String, title: String, body: String, rev: u64)
           when rev > 0,

    Editing { slug: String, title: String, body: String, rev: u64 }
        -> Editing { body = new_body, rev = rev + 1, .. }
           on EditBody(new_body: String)
        -> Saving { attempt = 1, .. }
           on Save,

    Saving { slug: String, title: String, body: String, rev: u64, attempt: u32 }
        -> Editing { rev = rev + 1, .. } on SaveOk
        -> Saving { attempt = attempt + 1, .. } on RetrySave when attempt < 3
        -> Failed { reason = reason, .. } on SaveErr(reason: String),

    Failed { slug: String, reason: String }
        -> Idle on Reset,
}
```

### Rules & Static Checks (`specc check`)
- **`=` vs `:` syntax:** `:` is always a type annotation (variant fields, `on Event(x: T)`), while `=` inside `-> Target { field = expr, .. }` always computes a target field value—keeping classic caller-supplied transitions 100% unambiguous and backwards-compatible.
- **`..` (or `..prev`) spread:** Copies every remaining field of `Target` that has the same name and compatible type on the source state. `specc check` statically rejects unknown fields, duplicate field assignments, missing target fields, incompatible spread types, and inconsistent parameter signatures when the same event appears on multiple transitions.
- **Shadowing & `prev.<field>`:** Event parameters are in scope in both `when` guards and `field = expr` updates. If an event parameter shares a name with a source state field, the bare identifier resolves to the event parameter and `prev.<field>` explicitly references the source state field.

### Generated Ergonomic Methods
For every computed event on an `enum` (plus unit-target events like `Reset` on an enum with computed transitions), `specc` emits a 1-line `snake_case` method:
- **Rust:** `pub fn edit_body(&mut self, new_body: String) -> Result<TransitionRecord, TransitionError>` — borrows `self`, evaluates `when` guards, builds the next state (cloning spread non-`Copy` fields such as `String`/`Vec` cleanly), validates all state and transition invariants **before** committing `*self = next`, and leaves `self` untouched on any error.
- **Python (`--target python`):** Emits matching `def edit_body(self, new_body: str) -> WikiDraft` methods on every variant dataclass via a shared `__slots__ = ()` base class.

```rust
let mut draft = WikiDraft::Idle;
draft.open("intro".into(), "Intro".into(), "v1".into(), 1)?;
let rec = draft.edit_body("v2".into())?;
assert_eq!(rec.event, "EditBody");
draft.save()?;
draft.retry_save()?; // attempt 1 -> 2
draft.save_ok()?;    // rev 2 -> 3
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
| `Foo::<snake_event>(&mut self, ...) -> Result<TransitionRecord, TransitionError>` | Generated for computed transitions (`-> Target { field = expr, .. }` / `on Event(args)`): computes next state, checks guards & invariants before mutating `self` |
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
