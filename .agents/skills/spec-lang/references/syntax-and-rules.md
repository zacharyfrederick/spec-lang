# spec-lang v1 Syntax, Semantics, and Diagnostics

## Lexical Rules & Types

- **Comments:** `//` line comments only. Block comments (`/* ... */`) are not supported.
- **Literals in expressions:** numbers (`42`, `100.5`, `1_000`), booleans (`true`, `false`), identifiers/variants. String literals (`"..."`) are allowed in `#[wire("...")]` attributes, not in general guard/invariant expressions.
- **Primitive types:** `u8`, `u16`, `u32`, `u64`, `u128`, `usize`, `i8`, `i16`, `i32`, `i64`, `i128`, `isize`, `f32`, `f64`, `bool`, `String`, `()`.
- **Container types:** `Vec<T>`, `Map<K, V>`, `Set<T>`, `Option<T>`, `Result<T, E>`.

## 1. Imports (`use`)

```rust
use std::resilience::{Retrying, CircuitBreaker};
use std::ui::EpochFetch;
use self::types::{OrderSide, PriceMicros, is_valid_tick};
use super::shared::AccountId;
```

- `std::<module>` loads embedded modules: `resilience`, `sync`, `flow`, `net`, `ops`, `ui`.
- `self::a::b` resolves to `a/b.spec` relative to the current `.spec` file; `super::` walks up one directory per segment.
- Importing an `enum` automatically brings its generated `<Enum>Event` type into scope in compiled Rust output.
- Circular imports are rejected.

## 2. Domain Types (`type`)

```rust
// Record struct
type AccountConfig {
    ticker: String,
    max_qty: u64,
}

// Type alias (cyclic aliases rejected)
type PriceMicros = i64;

// Closed value sum type (instant choice, NOT a state machine)
type OrderSide = Long | Short;

// Wire-format closed value enum with casing rule and per-variant string override
#[wire(snake_case)]
type ApiScope =
    | #[wire("market:read")] MarketRead
    | OrderWrite;
```

`#[wire(...)]` supports `snake_case`, `kebab_case`, `screaming_snake`, `pascal_case`, and `camel_case` on closed value enums (plus per-variant `#[wire("...")]` overrides; duplicate wire strings are rejected). Emits `ALL`, `as_str()`, `AsRef<str>`, `Display`, `FromStr`, and `--serde` `#[serde(rename = "...")]` in Rust, and matching string values on `class Name(str, Enum)` in Python.

## 3. State Machines (`enum`)

```rust
enum Position<T> {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long { entry: f64, quantity: u64, stop: f64, meta: T }
        -> Long on RaiseStop when quantity > 0
        -> Closed on Close,

    Short { entry: f64, quantity: u64, stop: f64, meta: T }
        -> Short on LowerStop when quantity > 0
        -> Closed on Close,

    Closed -> !,

    // Wildcard transition: expands onto every non-terminal variant except `Flat`
    * -> Flat on EmergencyReset,
}
```

Rules enforced by `specc check` and `specc verify`:
- **Initial state:** The first variant is the reachability root. Every other variant must be reachable from it.
- **Terminal states (`-> !`):** Cannot have outgoing transitions.
- **Deadlocks:** Non-terminal variants with zero outgoing transitions fail `specc verify`.
- **Duplicate events:** Two transitions from the same variant with the same `on Event` are only legal if **all** of them have `when` guards (e.g., `when attempt < 3` and `when attempt >= 3`).
- **Guards (`when <expr>`):** Evaluated against the **source** variant's fields (and any event parameters) before transitioning. Can call top-level pure `fn ... = <expr>;` helpers.
- **Parameterized events & computed transitions:** Transitions may declare typed event parameters and declarative field updates with `..` spread: `Editing { title: String, body: String, rev: u64 } -> Editing { body = new_body, rev = rev + 1, .. } on EditBody(new_body: String)`. Generates 1-line event methods on the FSM (and matching parameterized `atomic Action(arg: T)` methods in `system`s).
- **Wildcards (`* -> Target on Event [when guard]`):** Expand onto every non-terminal variant except `Target`, skipping exact duplicates.

## 4. Systems & `atomic` Coordination (`system`)

```rust
system TradingDesk {
    config: AccountConfig,                 // Required argument in TradingDesk::new(config, ...)
    kill_switch: KillSwitch = Armed,       // Unit initial state -> auto-initialized, omitted from new()
    position: Position = Flat,

    atomic TripKillSwitch {
        require !(position is Long);       // Precondition checked before any step
        kill_switch: Armed -> Tripped on Trip;
        position:    *     -> Closed  on Close;
    }
}
```

### `atomic` Semantics
- **`require <expr>;`:** Supports `!`, `&&`, `||`, parentheses, `true`, `false`, and atoms:
  - `field == UnitVariant` / `field != UnitVariant` (unit variants ONLY)
  - `field is Variant` (works for both unit and payload variants; **required** for payload variants)
- **Explicit step (`field: From -> To on Event[(args...)];`):** Requires `field` to currently be in `From`, runs `transition(Event, next)` (or the computed event method when parameterized), and validates that `From -> To on Event` is a legal transition on the enum. `atomic` blocks may declare parameters `atomic Name(arg: T)` and forward them into steps.
- **Wildcard step (`field: * -> To on Event;`):**
  - If `To` declares a self-loop `To -> To on Event`, the transition always executes.
  - If `To` has **no** self-loop on `Event` and `field` is already in `To`, the step is an **idempotent no-op**.
  - If a reachable non-terminal state lacks a transition to `To` on `Event`, `specc verify` emits a blocked-wildcard warning.
- **Commit semantics:** Executes all steps on a cloned `candidate`, runs `candidate.check_invariants()`, and commits all-or-nothing.
- **Verification semantics (`specc verify`):**
  - Any enum field referenced in at least one `atomic` step moves **only** through declared `atomic` actions during BFS verification.
  - Enum fields NOT referenced by any `atomic` step move freely on every transition.
  - If a system declares `atomic` actions and has an enum field referenced by no `atomic` step, no `require`, and no state invariant, `specc verify` warns that it is unwired and multiplies BFS state space.
  - BFS explores up to `100_000` states per system.

## 5. Invariants (`invariant`)

### Enum Invariants

```rust
invariant Position {
    // State invariant: checked whenever entering `Long`; bare fields refer to `next`
    Long {
        quantity > 0;
    }

    // Transition invariant: checked on `Long -> Long` (any event)
    Long -> Long {
        next.stop >= prev.stop;
    }

    // Event-scoped transition invariant
    Refreshing -> Ready on Resolve {
        next.epoch == prev.epoch;
    }
}
```

- Transition invariants must match a declared edge `From -> To` (and `on Event`, if specified).
- Use `prev.<field>` and `next.<field>` inside transition invariants.

### System Invariants

```rust
invariant OrderEntryApp {
    // Unit variant comparisons
    !(kill_switch == Tripped && position != Flat && position != Closed);

    // Payload-safe variant match (also works on nested struct fields)
    !(vault is Locked && ticket is Submitting);

    // Universal quantifier over Vec, Set, or Map (iterates Map values)
    forall c in campaigns { c.live_stop_qty + c.open_exit_qty <= c.campaign_qty };

    // Filtered or unfiltered sum over Vec, Set, or Map values
    forall b in broker_symbols {
        sum(c in campaigns where c.symbol == b.symbol => c.live_stop_qty + c.open_exit_qty) <= b.broker_qty
    };

    // Count matching elements
    count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines;
}
```

- Note: `specc verify` model-checks boolean state-level invariants over enum fields; collection invariants (`forall`, `sum`, `count`) are enforced at runtime by `check_invariants()` and skipped by static BFS.

## 6. Pure Helpers & Typed Holes

```rust
// Pure single-expression helper (compiled to pub fn / def; usable in guards & invariants)
fn clamp_positive(v: i64) -> i64 =
    if v <= 0 { 0 } else { v };

// Pure deterministic hole (no external I/O)
fn size_order(entry: f64, stop: f64, risk: f64) -> Result<u64, String> implement;

// Synchronous local I/O hole (e.g., SQLite, Canvas 2D, RAM crypto)
effect flush_audit(event_json: String) -> Result<(), String> implement;

// Non-blocking async I/O hole (re-entrant: other events may interleave while awaited)
async effect submit_order(symbol: String, qty: u64) -> Result<u64, String> implement;
```

Pure helper notes:
- Return type (`-> RetType`) is **mandatory** for `fn ... = <expr>;`.
- Supports `if ... { ... } else if ... { ... } else { ... }`, `Enum::Variant` (`::` becomes `.` in Python), and Rust numeric casts `as i128` / `as i64` (automatically stripped in Python codegen).

## Common Diagnostics & Fixes

| Error / Warning | Cause & Fix |
| :--- | :--- |
| `Unreachable state 'E::S'` | `S` cannot be reached from `E`'s first variant. Move initial state first or add a transition path. |
| `Terminal state 'E::S' (-> !) cannot also have outgoing transitions` | Remove `-> !` or remove outgoing `->` edges from `S`. |
| `Duplicate unguarded event 'Ev' on 'E::S'` | Add mutually exclusive `when` guards to every transition sharing `(S, Ev)`. |
| `require clause uses '==' on payload state` | Replace `field == Variant` with `field is Variant` (or `!(field is Variant)`). |
| `Deadlock state 'E::S'` (`specc verify`) | Add outgoing transitions or mark `S -> !`. |
| `COUNTEREXAMPLE` (`specc verify`) | A sequence of legal transitions violates a `system` invariant. Wrap coordinated updates in `atomic` blocks with `require` preconditions. |
| `has unwired enum field` (`specc verify`) | An enum field in an `atomic` system appears in no `atomic`, `require`, or state invariant; wire it or move it to its own subsystem. |
| `Unexpected character '"'` | String literals are not supported in `.spec` expressions; use numeric/enum values or push logic into a hole. |
| Python `SyntaxError: cannot assign to None` | Avoid Python keywords (`None`, `True`, `False`, `Class`) as `type` union variant names (e.g., use `NoAuth` instead of `None`). |
