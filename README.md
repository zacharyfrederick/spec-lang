# spec-lang

A compact, Rust-like specification language and zero-dependency v1 compiler (`specc`) for expressing system behavior through **state machines, guards, invariants, composed systems, and typed `implement;` holes**.

Every primitive listed in this README is parsed, graph-checked, and compiled to standalone Rust.

## Why

Instead of prompting an LLM with ambiguous prose and reviewing thousands of lines of imperative code:

1. **Humans own the spec** — states, legal transitions, guards, invariants, and side-effect signatures.
2. **The compiler (`specc`) checks the graph and generates Rust** — real tagged `enum`s, an `Event` enum, a consuming `transition(self, event, next)` engine with compiled `when` guards and runtime invariant checks, `system` structs with `check_invariants()`, and a `Holes` trait for every `implement;` declaration.
3. **LLMs fill only the typed holes** — implementing the generated `Holes` trait in a separate file, physically unable to bypass the state machine or mutate private state.

## Quickstart

```bash
# Check a spec for graph/semantic errors (unknown states, transitions out of `!`, unreachable states, etc.)
cargo run -- check examples/position.spec

# Compile a spec into a standalone Rust module
cargo run -- build examples/position.spec -o /tmp/position_gen.rs

# Verify the generated Rust compiles and passes generated tests
rustc --edition=2024 --test /tmp/position_gen.rs -o /tmp/position_test && /tmp/position_test

# Run the compiler's own end-to-end test suite
cargo test
```

## Primitives (v1 — 100% compiled)

| Primitive | Role |
| :--- | :--- |
| `type` | Domain data structures (`pub struct`) |
| `enum` | State machines with per-state typed payloads (`pub enum` + `Event` + `transition()`) |
| `->` / `-> !` | Allowed state transitions and terminal states (`is_terminal()`) |
| `on` | Event that triggers a transition |
| `when` | Guard condition compiled into `transition()` |
| `system` | Struct composing multiple machines with initial states (`new()` + `check_invariants()`) |
| `invariant` | State, transition (`From -> To`), and `system`-level invariants |
| `fn` / `effect` + `implement;` | Pure vs. I/O typed holes compiled into `pub trait Holes` |

## Example

```rust
type OrderMeta {
    ticker: String,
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

system Account {
    meta: OrderMeta,
    position: Position = Flat,
}

invariant Position {
    Long {
        quantity > 0;
    }

    Long -> Long {
        next.stop >= prev.stop;
    }
}

fn risk_approved(entry: f64, stop: f64, qty: u64) -> bool implement;
effect submit_order(ticker: String, qty: u64) -> Result<String, String> implement;
```

## Repository Layout

```text
├── docs/
│   ├── design.md                # Thesis, tradeoffs, and v2/v3 roadmap
│   └── compiler.spec            # Self-hosting spec of the compiler itself
├── examples/
│   ├── position.spec            # Trading position with stop-monotonicity invariant
│   ├── traffic_light.spec       # TrafficLight + Intersection cross-machine invariant
│   ├── webhook_retrying.spec    # Generic Retrying<Req, Res> + WebhookDelivery system
│   ├── order_execution.spec     # Broker acks, partial fills, cancel race, kill switch
│   └── ingestion_pipeline.spec  # Circuit breaker with `when` guards + worker jobs
├── src/
│   ├── main.rs                  # CLI (`specc check` / `specc build`)
│   ├── lib.rs                   # Library entrypoints
│   ├── ast.rs                   # AST / IR definitions
│   ├── lexer.rs                 # Tokenizer
│   ├── parser.rs                # Recursive-descent parser
│   ├── check.rs                 # State-graph & semantic validator
│   └── codegen.rs               # Rust + guards + systems + Holes trait codegen
└── tests/
    └── compiler_tests.rs        # Graph validation & rustc end-to-end tests
```
