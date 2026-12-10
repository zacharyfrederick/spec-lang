# Chapter 7: Capstone — Holes, `async effect`, and a Real Multi-File System

To see every feature working together at real-world scale, let's walk through [`examples/ibkr_order_entry/`](https://github.com/zacharyfrederick/spec-lang/tree/main/examples/ibkr_order_entry)—a 3-file live stock-trading order entry engine compressed into ~200 lines of spec.

> **Domain Glossary (for non-traders):**
> - **IBKR / TWS:** Interactive Brokers' desktop trading gateway. Error codes `1100`, `1101`, and `1102` signal upstream broker link loss, market-data reset, and link restoration.
> - **Campaign:** A single trade thesis (either **Long** = profit when price rises, or **Short** = profit when price falls). You can hold multiple independent campaigns on the same stock ticker.
> - **Protective Stop:** A standing broker order that exits your shares if price moves against you.
> - **Over-protection:** Having live stop shares + working partial-exit shares exceed your actual broker shares (if both fill, you accidentally flip to the opposite side!).

---

## 1. File 1: `broker.spec` — Coordinated Connection Gate

`broker.spec` combines `std::net` and `std::resilience` with `atomic` handshakes so `socket` and `link` can never disagree:

```rust
use std::net::{Connection, StreamCursor};
use std::resilience::{Bulkhead, CircuitBreaker, TokenBucket};

system BrokerSession {
    socket: Connection = Disconnected,
    link: IbkrLink = Down,
    event_stream: StreamCursor = Idle,
    api_rate: TokenBucket,
    api_bulkhead: Bulkhead,
    api_breaker: CircuitBreaker,

    atomic CompleteHandshake {
        socket: Connecting -> Connected on ConnectedOk;
        link: Down -> Up on SocketConnected;
    }

    atomic DropAndClose {
        socket: Connected -> Closed on Close;
        link: Up -> Down on SocketDisconnected;
    }
    // ... plus HandleTws1100, HandleTws1101, FinishResubscribe, HandleTws1102
}

invariant BrokerSession {
    !(socket == Disconnected && link == Up);
    !(socket == Closed && link == Up);
}
```

Running `specc verify examples/ibkr_order_entry/broker.spec` exhaustively proves **0 violations** across all reachable states.

---

## 2. File 2: `book.spec` — One Unified Lifecycle + Wildcard Faults

Instead of separate lock flags and a `Campaign × StopState` matrix, `book.spec` defines one Long/Short `CampaignPosition` machine with a wildcard fault rule:

```rust
enum CampaignPosition {
    Flat
        -> EnteringLong on SubmitLongEntry
        -> EnteringShort on SubmitShortEntry,

    ProtectedLong { qty: u64, avg_price: f64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ModifyingLongStop on RequestStopMove
        -> PreReducingLongStop on RequestPartialExit
        -> ClosingLong on RequestFlatten
        -> Closed on StopFilled,
    // ... symmetric Short states ...

    NeedsReconcile { reason: String }
        -> ProtectedLong on ReconciledLong
        -> ProtectedShort on ReconciledShort
        -> Closed on ReconciledFlat,

    Closed -> !,

    * -> NeedsReconcile on BrokerAnomaly,
}
```

Because `ModifyingLongStop` and `PreReducingLongStop` are distinct states, **two concurrent mutations on the same campaign are structurally impossible**—no lock booleans needed.

---

## 3. File 3: `order_entry.spec` — Book Invariants & `async effect`

`order_entry.spec` composes `broker.spec` and `book.spec` with book-wide `Map` invariants and typed holes:

```rust
invariant OrderEntryApp {
    forall c in campaigns { c.live_stop_qty + c.open_exit_qty <= c.campaign_qty };

    forall b in broker_symbols {
        sum(c in campaigns where c.symbol == b.symbol => c.live_stop_qty + c.open_exit_qty) <= b.broker_qty
    };

    count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines;
}

// Pure math — deterministic, zero I/O
fn build_entry_plan(symbol: String, is_short: bool, equity: f64, entry: f64, stop: f64, risk_pct: f64)
    -> Result<EntryPlan, String> implement;

// Synchronous local I/O — atomic SQLite write
effect flush_audit_outbox(event_json: String) -> Result<(), String> implement;

// Non-blocking network I/O — other events (fills, Tws1100) may interleave while in flight
async effect submit_market_entry_with_stop(plan: EntryPlan, idempotency_key: String)
    -> Result<u64, String> implement;
```

### Single-Expression Pure `fn` Helpers (`= <expr>;`)

For tiny, pure formulas that belong in the specification itself—like hardware bit-math, range checks, or unit conversions—you can write a single-expression `fn` without `implement;`:

```rust
fn half_carry(a: u8, b: u8) -> bool = ((a & 0x0F) + (b & 0x0F)) > 0x0F;
fn im2_addr(i: u8, vec: u8) -> u16 = ((i as u16) << 8) | (vec as u16);
```

These compile directly to normal top-level functions (`pub fn` in Rust, `def` in Python) outside `Holes`, and can be called inside `when` guards, `invariant` blocks, and your application code. Anything needing control flow, lookup tables, or external I/O stays behind `implement;`.

### What Holes & `async effect` Compile To (Unified `Holes` + Category-Split Traits)

`specc` emits **both** the unified `pub trait Holes` (100% backwards-compatible for single-crate projects and `specc build --holes`) **and** category-split traits for each non-empty hole category:

- **`pub trait PureHoles`** — contains only pure `fn ... implement;` methods (zero I/O; can be implemented directly in pure domain or `wasm32` crates).
- **`pub trait EffectHoles`** — contains only synchronous `effect ... implement;` methods (local storage / synchronous I/O crates).
- **`#[allow(async_fn_in_trait)] pub trait AsyncHoles`** — contains only `async effect ... implement;` methods compiled to **native Rust 2024 `async fn`** with zero external crate dependencies (runtime-agnostic: works with `tokio`, `smol`, `futures`, or a custom `std::task::Waker`).

If a spec has zero holes in a category, that split trait is omitted so generated files stay clean.

```rust
pub trait Holes {
    /// Pure `fn` hole (must not perform external I/O).
    fn build_entry_plan(&self, symbol: String, is_short: bool, equity: f64, entry: f64, stop: f64, risk_pct: f64) -> Result<EntryPlan, String>;
    /// External `effect` hole (I/O boundary).
    fn flush_audit_outbox(&self, event_json: String) -> Result<(), String>;
    /// External `async effect` hole (non-blocking; other events may interleave while in flight).
    fn submit_market_entry_with_stop(&self, plan: EntryPlan, idempotency_key: String) -> Result<u64, String>;
}

/// Pure `fn` implementation holes (deterministic, zero external I/O).
pub trait PureHoles {
    /// Pure `fn` hole (must not perform external I/O).
    fn build_entry_plan(&self, symbol: String, is_short: bool, equity: f64, entry: f64, stop: f64, risk_pct: f64) -> Result<EntryPlan, String>;
}

/// Synchronous `effect` implementation holes (local I/O boundary).
pub trait EffectHoles {
    /// External `effect` hole (I/O boundary).
    fn flush_audit_outbox(&self, event_json: String) -> Result<(), String>;
}

/// Non-blocking `async effect` implementation holes (native Rust 2024 `async fn`).
#[allow(async_fn_in_trait)]
pub trait AsyncHoles {
    /// External `async effect` hole (non-blocking; other events may interleave while in flight).
    async fn submit_market_entry_with_stop(&self, plan: EntryPlan, idempotency_key: String) -> Result<u64, String>;
}
```

In multi-crate workspaces, each crate implements only the boundary it owns (`PureHoles` in your shared domain/WASM crate, `EffectHoles` in your persistence layer, and `AsyncHoles` in your Tokio/network adapter)—enforced at compile time without pulling async runtimes into pure crates.

### Driving the Generated System in Rust

```rust
// 1. Atomic broker handshake
broker.begin_connect(Connection::Connecting { attempt: 1 })?;
broker.complete_handshake(Connection::Connected { session_id: "tws-1".to_string() })?;

// 2. Construct app & validate all Map invariants via check_invariants()
let mut app = OrderEntryApp::new(FeatureFlag::Enabled, 100, broker, broker_symbols, campaigns, BTreeMap::new(), outbox)?;
app.check_invariants()?;
```

---

## 4. Targeting Python (`--target python`)

Every `.spec` file—including multi-file `std::` specs like `examples/ibkr_order_entry/order_entry.spec`—also compiles directly to zero-dependency **Python 3.11+**:

```bash
specc build examples/ibkr_order_entry/order_entry.spec --target python -o gen_spec.py --holes holes.py
specc test --target python examples/ibkr_order_entry/order_entry.spec
```

Here is how each `spec-lang` construct maps to Python:

| `spec-lang` | Generated Python |
| :--- | :--- |
| `enum Position { Flat, Long { ... } }` | `@dataclass(frozen=True, slots=True)` variant classes + `Position = Union[...]` |
| `on Event` | `class PositionEvent(str, Enum)` |
| `transition` + `when` + `invariant` | `transition_position(prev, event, next)` using Python `match` (raises `TransitionError`) |
| `system` + `atomic` | `@dataclass` with `System.new(...)`, `check_invariants()`, and `atomic` methods |
| `is Variant` / `forall` / `sum` / `count` | `isinstance(...)`, `all(...)`, `sum(...)` generator expressions |
| `fn` / `effect` / `async effect` | `class Holes(Protocol)` plus category-split `PureHoles`, `EffectHoles`, and `AsyncHoles` (`async def`) |

*(Unlike Rust's move semantics, Python cannot prevent holding a stale reference to `prev` after calling `transition_*`, though `frozen=True` prevents in-place mutation and `pyright`/`mypy` enforces exhaustive `match`.)*

---

## 5. Opt-In `serde` Serialization & Static JSON Introspection

### Opt-In `--serde` Builds (Rust)

By default, `specc build` emits 100% zero-dependency Rust so standalone `rustc --edition=2024 --test` works offline with no crates. When your application serializes generated states across an API, WebSocket, or WASM boundary, pass `--serde`:

```bash
specc build examples/ibkr_order_entry/order_entry.spec --serde -o src/gen_spec.rs
```

With `--serde` enabled (Rust target only):
- `type` structs, `enum` state machines, `<Enum>Event` tags, and `system` structs derive `serde::Serialize, serde::Deserialize` (across both the root module and imported submodules).
- `TransitionError`, `StateMeta`, `TransitionMeta`, `MachineMeta`, and `TransitionRecord` derive `serde::Serialize` only (preserving `'static` string slices cleanly).
- `specc build --check` continues to verify both `spec-hash` and `body-hash` on `--serde` output.

### Opt-In Fine-Grained Leptos 0.7 Reactive Stores (`--reactive leptos`)

For Leptos 0.7+ WASM frontends, wrapping an entire `system` in a single coarse `RwSignal<MySystem>` would re-render every pane whenever any field ticks (for example, re-rendering an order ticket on every candle update). Pass `--reactive leptos` (optionally combined with `--serde` and `--reactive-cfg <feature>` to gate generated stores behind `#[cfg(feature = "...")]` for shared backend/WASM spec crates):

```bash
specc build examples/perp_trader/terminal.spec --serde --reactive leptos --reactive-cfg leptos -o src/gen_terminal.rs --holes src/holes.rs
```

For each `system Foo`, `specc` emits `pub struct FooStore` (`#[derive(Debug, Clone, Copy, PartialEq, Eq)]`) with `#[track_caller]` on every method:
- **Read-only encapsulation:** Every field is split once at construction via `leptos::prelude::signal(...)` into `pub <field>: ReadSignal<T>` paired with a private `WriteSignal<T>`, so views read with full fine-grained reactivity (`.read()`, `.with()`, `.get()`) while direct `.set()` calls that would bypass invariants are a compile error.
- **Shared-signal composition & context:** `FooStore::new(...)`, `FooStore::from_system(sys)`, and `FooStore::from_signals(...)` (for sharing canonical `(ReadSignal, WriteSignal)` pairs across sibling stores without split-brain), plus `provide_context()`, `use_context()`, `expect_context()`, and `dispose()`.
- **Zero-clone `atomic` & `*_audited` transitions:** `<atomic>(self, ...)` and `<atomic>_audited(self, ...) -> Result<Vec<TransitionRecord>, TransitionError>` check `require` guards via `.read_untracked()` (0 clones), clone only stepped fields, check only system invariants touching those fields, and commit only changed stepped fields sequentially (Leptos 0.7 auto-coalesces microtask updates).
- **Short-circuiting, `when`-aware affordances:** Every `atomic` emits zero-clone `can_<atomic>(self) -> bool` (checking cheap step + enum `when` guards before high-frequency `require`s), `can_<atomic>_untracked(self) -> bool` (for `on:keydown`/WS callbacks without debug warnings), `can_<atomic>_memo(self) -> Memo<bool>`, and `can_<atomic>_blockers(self) -> Vec<&'static str>` for disabled-button tooltips/CTAs.
- **Safe data updates & inspector support:** Plain/collection fields get targeted `set_<field>` / `update_<field>` mutators plus `update_checked(|data: &mut FooData| ...)` (never exposing `&mut` access to FSM enum fields), alongside zero-clone `check_invariants()`, minimal-subscription `invariants_ok()`, `fsm_states()`, and `Rc<T>` / `Arc<T>` blanket impls on `PureHoles`, `EffectHoles`, and `AsyncHoles` for `spawn_local`. When a spec contains `async effect` holes, `--holes` scaffolds `PureHoles` + `EffectHoles` + `AsyncHoles` automatically.

### Machine-Readable Spec Introspection (`specc inspect --json`)

External tools—such as live state-machine inspectors, documentation generators, or CI policy checks—can extract the complete validated spec graph as JSON with zero dependencies:

```bash
specc inspect examples/ibkr_order_entry/order_entry.spec --json
```

The JSON output includes `spec_hash`, `type_aliases`, `types`, `machines` (states with `terminal` flags and transitions with `from`/`event`/`to`/`guard`), `systems` (fields and `atomic` steps), `invariants`, `pure_fns`, and `holes` (`kind`, `is_async`, `name`, `params`, `ret_ty`).

---

## 6. The Human + LLM Iteration Loop

1. **Edit `.spec` first**—never ask an LLM to "just add a state" in Rust.
2. Run `specc check`, `specc verify`, and `specc build app.spec -o src/gen_spec.rs --holes src/holes.rs`.
3. **Keep `src/gen_spec.rs` read-only.** Let the LLM implement only `src/holes.rs` and the event loop in `src/main.rs`.
4. Whenever the spec changes, run `cargo check` and hand `rustc`'s exact compiler errors to the LLM.

The spec stays small enough to hold in your head; `specc` and `rustc` guarantee the code can never drift away from it.

---

Next: [Chapter 8: Future Work & Horizons →](08_future_work.md)
