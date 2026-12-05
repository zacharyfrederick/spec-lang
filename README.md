# spec-lang

A compact, Rust-like specification language and zero-dependency v1 compiler (`specc`) that compiles **state machines, guards, invariants, composed systems, and typed `implement;` holes** to **Rust** or **Python 3.11+**.

> **Read the Book:** Start with **[The `spec-lang` Book](docs/book/src/SUMMARY.md)** (`mdbook serve docs/book --open`), or browse **[12+ real-world examples](docs/examples.md)**.

Every primitive listed in this README is parsed, graph-checked, and compiled to standalone Rust or Python 3.11+.

## Why

In AI-assisted coding, the bottleneck is no longer writing code — it is **reviewing it and staying aligned**. When an LLM writes 1,500 lines of imperative Python or Rust across ten files, subtle state bugs slip through review, and three prompts later the agent quietly breaks an invariant you agreed on.

`spec-lang` turns the `.spec` file into an **executable contract between you and the LLM**, optimized for fast human reading and strict compiler enforcement:

1. **The LLM drafts the `.spec` (or you write it together)** — usually 50–200 lines covering states, legal transitions, guards, invariants, and side-effect signatures.
2. **You read and edit the spec in minutes, not hours** — every legal state, edge case, and rule is right in front of you in plain sight, so you and the LLM are always aligned before any implementation code is written.
3. **`specc` locks in the agreement** — checks the graph, model-checks finite systems (`specc verify`), and compiles the spec into standalone **Rust** or **Python 3.11+** (`enum`/dataclass states, `Event` types, guarded transitions, runtime invariant checks, `system` structs, and a `Holes` trait/Protocol).
4. **The LLM fills only the typed `implement;` holes** — implementing pure logic and I/O in a separate file, unable to bypass the state machine or drift from the invariants. And in future sessions, any new agent can read one short `.spec` file to immediately understand the laws of the system.

## Quickstart

```bash
# Install `specc` locally onto your PATH
cargo install --path .

# Scaffold a ready-to-run Cargo project wired to app.spec
specc new my-app && cd my-app && cargo test

# Validate a file or an entire directory of specs
specc check examples/

# Static BFS model-check (prints shortest counterexample trace if an invariant can be broken!)
specc verify examples/traffic_light.spec

# Compile + run tests in one command (Rust or Python)
specc test examples/api_gateway.spec
specc test --target python examples/ibkr_order_entry/order_entry.spec

# Build generated Rust or Python + scaffold starter Holes (won't overwrite existing holes)
specc build examples/webhook_retrying.spec -o src/gen_spec.rs --holes src/holes.rs
specc build examples/webhook_retrying.spec --serde -o src/gen_spec.rs
specc build examples/webhook_retrying.spec --target python -o gen_spec.py --holes holes.py

# Inspect a spec's state machines, types, invariants, and holes as JSON
specc inspect examples/coordinated_intersection.spec --json

# Verify a generated file matches its .spec and was not manually edited (dual spec-hash + body-hash)
specc build --check examples/webhook_retrying.spec -o src/gen_spec.rs

# Browse embedded std:: modules
specc std
specc std resilience
```

## Primitives (v1 — 100% compiled)

| Primitive | Role |
| :--- | :--- |
| `use` | Rust-style imports from embedded `std::*` or local `self::*` / `super::*` `.spec` modules |
| `type` | Domain data structures (`pub struct`) and type aliases (`type Name = TargetType;`) |
| `enum` | State machines with per-state typed payloads (`pub enum` + `Event` + `META` + `transition()` / `transition_audited()`) |
| `->` / `-> !` | Allowed state transitions and terminal states (`is_terminal()`) |
| `on` | Event that triggers a transition |
| `when` | Guard condition compiled into `transition()` |
| `system` | Struct composing multiple machines with initial states (`new()`, `check_invariants()`, and `atomic` blocks with `* -> Target` wildcards & `require` preconditions) |
| `invariant` | State, transition (`From -> To`), and `system` invariants (`is Variant`, `forall`, filtered `sum(... where ...)`, `count`) |
| `fn ... = <expr>;` | Single-expression pure spec helper (`pub fn` / `def`, usable inside `when` guards & `invariant`s) |
| `fn` / `effect` / `async effect` + `implement;` | Pure vs. I/O typed holes compiled into `Holes` plus category-split `PureHoles`, `EffectHoles`, and native async `AsyncHoles` traits/Protocols |

## Standard Library (`std`)

`specc` bundles five verified standard library modules directly into the compiler binary:

- **`std::resilience`** — `Retrying<Req, Res>`, `CircuitBreaker`, `TokenBucket`, `Bulkhead`
- **`std::sync`** — `Lease` (monotonic fencing tokens), `Idempotency<Res>`, `Outbox<Msg>`, `VersionedCache<T>`, `TwoPhaseCommit`
- **`std::flow`** — `Approval<Action>`, `SagaStep<Out>`, `Job<In, Out>`
- **`std::net`** — `Connection`, `StreamCursor` (strictly monotonic sequence numbers), `Subscription` (watcher-guarded streaming)
- **`std::ops`** — `GracefulShutdown` (drains to `in_flight == 0`), `FeatureFlag`

```rust
use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::net::{Connection, StreamCursor};
use std::ops::GracefulShutdown;
use std::sync::{Idempotency, VersionedCache};
```

## Complete Example (Golden Test)

The spec below exercises all 8 v1 primitives in one system. It is extracted directly from this README by `tests/compiler_tests.rs`, diffed against the checked-in output in [`tests/golden/readme_example.rs`](tests/golden/readme_example.rs), and compiled + executed with `rustc --test`.

<!-- golden-spec:start -->
```rust
type AccountConfig {
    ticker: String,
    max_qty: u64,
}

enum Position {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long { entry: f64, quantity: u64, stop: f64 }
        -> Long on RaiseStop when quantity > 0
        -> Closed on Close,

    Short { entry: f64, quantity: u64, stop: f64 }
        -> Short on LowerStop when quantity > 0
        -> Closed on Close,

    Closed -> !,
}

enum KillSwitch {
    Armed -> Tripped on Trip,
    Tripped -> Armed on Reset,
}

system TradingAccount {
    config: AccountConfig,
    kill_switch: KillSwitch = Armed,
    position: Position = Flat,
}

invariant Position {
    Long {
        quantity > 0;
    }

    Short {
        quantity > 0;
    }

    Long -> Long {
        next.stop >= prev.stop;
    }

    Short -> Short {
        next.stop <= prev.stop;
    }
}

invariant TradingAccount {
    !(kill_switch == Tripped && position != Flat && position != Closed);
}

fn risk_approved(entry: f64, stop: f64, qty: u64) -> bool implement;
effect submit_order(ticker: String, qty: u64) -> Result<String, String> implement;
```
<!-- golden-spec:end -->

## Repository Layout

See [`docs/examples.md`](docs/examples.md) for the full catalog of 10 real-world example specifications (auth, escrow, canary rollouts, LLM agents, distributed locks, trading, webhooks, and pipelines).

```text
├── docs/
│   ├── design.md                # Thesis, tradeoffs, and v2/v3 roadmap
│   ├── examples.md              # Catalog of all 11 real-world example specs
│   └── compiler.spec            # Self-hosting spec of the compiler itself
├── std/                         # Embedded standard library (.spec modules)
│   ├── resilience.spec          # Retrying, CircuitBreaker, TokenBucket, Bulkhead
│   ├── sync.spec                # Lease, Idempotency, Outbox, VersionedCache, TwoPhaseCommit
│   ├── flow.spec                # Approval, SagaStep, Job
│   ├── net.spec                 # Connection, StreamCursor
│   └── ops.spec                 # GracefulShutdown, FeatureFlag
├── examples/                    # 11 end-to-end tested .spec programs
├── src/
│   ├── main.rs                  # CLI (`specc check` / `verify` / `build` / `inspect` / `test`)
│   ├── lib.rs                   # Library entrypoints
│   ├── ast.rs                   # AST / IR definitions
│   ├── lexer.rs                 # Tokenizer
│   ├── parser.rs                # Recursive-descent parser
│   ├── loader.rs                # Embedded std + local `use` module loader
│   ├── check.rs                 # State-graph & cross-module validator
│   ├── verify.rs                # Static BFS model checker (`specc verify`)
│   ├── inspect.rs               # Zero-dependency JSON spec introspection (`specc inspect`)
│   ├── codegen.rs               # Rust codegen (`--target rust`, opt-in `--serde`, FSM `META` & `transition_audited`)
│   └── codegen_python.rs        # Python 3.11+ codegen (`--target python`)
└── tests/
    ├── cli_tests.rs             # CLI tests (check, build --holes, test, new, std)
    ├── compiler_tests.rs        # Graph validation, golden diff, and rustc e2e tests
    └── golden/
        └── readme_example.rs    # Checked-in compiled output of the README example
```
