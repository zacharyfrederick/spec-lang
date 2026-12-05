# spec-lang

A compact, Rust-like specification language and zero-dependency v0 compiler (`specc`) for expressing system behavior through **state machines, transition invariants, cross-machine rules, and typed `implement;` holes**.

## Why

Instead of prompting an LLM with ambiguous prose and reviewing thousands of lines of imperative code:

1. **Humans own the spec** — states, allowed transitions, invariants, authority boundaries, and side-effect signatures.
2. **The compiler (`specc`) checks the graph and generates Rust** — real tagged `enum`s, an `Event` enum, a consuming `apply(self, event)` transition engine with runtime invariant checks, and a `Holes` trait for every `implement;` declaration.
3. **LLMs fill only the typed holes** — implementing the generated `Holes` trait in a separate file, physically unable to bypass the state machine or mutate private state.

## Quickstart

```bash
# Check a spec for graph/semantic errors (unknown states, transitions out of `!`, unreachable states, etc.)
cargo run -- check examples/position.spec

# Compile a spec into a standalone Rust module
cargo run -- build examples/position.spec -o /tmp/position_gen.rs

# Verify the generated Rust compiles and passes generated tests
rustc --test /tmp/position_gen.rs -o /tmp/position_test && /tmp/position_test

# Run the compiler's own unit & integration test suite
cargo test
```

## Repository Layout

```text
├── docs/
│   ├── design.md                # Thesis, tradeoffs, and roadmap
│   └── compiler.spec            # Self-hosting spec of the compiler itself
├── examples/
│   ├── position.spec            # Trading position with stop-monotonicity invariant
│   ├── traffic_light.spec       # Timers + intersection safety invariant
│   ├── webhook_retrying.spec    # Generic Retrying<Req, Res> + WebhookDelivery + effect + rule
│   ├── order_execution.spec     # Broker acks, partial fills, cancel race, kill switch
│   └── ingestion_pipeline.spec  # Circuit breaker + lease-expiring jobs
└── src/
    ├── main.rs                  # CLI (`specc check` / `specc build`)
    ├── lib.rs                   # Library entrypoints
    ├── ast.rs                   # AST / IR definitions
    ├── lexer.rs                 # Tokenizer
    ├── parser.rs                # Recursive-descent parser
    ├── check.rs                 # State-graph & semantic validator
    └── codegen.rs               # Rust + Holes trait + test generator
```

## Supported v0 Syntax

```rust
enum Position {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long {
        entry: f64,
        quantity: u64,
        stop: f64,
    }
        -> Long on RaiseStop
        -> Flat on Close,

    Short {
        entry: f64,
        quantity: u64,
        stop: f64,
    }
        -> Short on LowerStop
        -> Flat on Close,
}

invariant Position {
    Long -> Long {
        next.stop >= prev.stop;
    }

    Short -> Short {
        next.stop <= prev.stop;
    }
}

effect submit_order(ticker: String, qty: u64) -> Result<String, String> implement;
```

## Primitives

| Primitive | Role |
| :--- | :--- |
| `type` | Domain data structures |
| `enum` | State machines with per-state typed payloads |
| `->` | Allowed state transitions (`-> !` marks terminal states) |
| `on` | Event that triggers a transition |
| `when` | Guard condition permitting a transition |
| `after` | Time-triggered transition |
| `system` | Composition of multiple machines and state |
| `rule` | Cross-machine coordination |
| `invariant` | State and transition properties that must always hold |
| `effect` | External I/O boundary |
| `implement;` | Typed hole left for an LLM or human to fill |
| `@server`, `@client`, `@persist`, `@replicate(...)` | Execution & storage topology annotations |
