<div align="center">

# `spec-lang`

**A compact, Rust-like specification language and zero-dependency compiler (`specc`) that verifies state machines, invariants, and composed systems — then compiles them to standalone Rust or Python 3.11+ with typed `implement;` holes.**

[![CI](https://github.com/zacharyfrederick/spec-lang/actions/workflows/ci.yml/badge.svg)](https://github.com/zacharyfrederick/spec-lang/actions/workflows/ci.yml)
[![Book](https://github.com/zacharyfrederick/spec-lang/actions/workflows/book.yml/badge.svg)](https://zacharyfrederick.github.io/spec-lang/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](Cargo.toml)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0-brightgreen.svg)](Cargo.toml)

[**Read The Book**](https://zacharyfrederick.github.io/spec-lang/) · [**Runnable Projects**](examples/projects/) · [**Example Catalog**](docs/examples.md) · [**VS Code Syntax**](editors/vscode/) · [**Agent Skill**](.agents/skills/spec-lang/SKILL.md)

</div>

<p align="center">
  <img src="assets/demo.gif" alt="spec-lang terminal demo: specc verify catching a counterexample, proving the atomic fix safe, and compiling to Rust and Python" width="840" />
</p>

Every primitive in this README is parsed, graph-checked, model-checked (`specc verify`), and compiled to standalone **Rust** (edition 2024) or **Python 3.11+** with zero external crate dependencies.

---

## Why `spec-lang`?

In AI-assisted coding, the bottleneck is no longer writing code — it is **reviewing it and staying aligned**. When an LLM writes 1,500 lines of imperative Python or Rust across ten files, subtle state bugs slip through review, and three prompts later the agent quietly breaks an invariant you agreed on.

`spec-lang` turns a short `.spec` file into an **executable contract between you and the LLM**, optimized for fast human reading and strict compiler enforcement:

1. **Draft the `.spec` first (50–200 lines)** — states, legal transitions, guards, invariants, and side-effect signatures live on one screen.
2. **Verify before writing app code** — `specc check` catches unreachable/dead states, and `specc verify` runs BFS model checking to print the shortest counterexample trace if an invariant can ever break.
3. **Compile to standalone Rust or Python 3.11+** — `specc build` emits checked `enum`/dataclass state machines, `Event` types, runtime invariant enforcement, `system` structs, and typed `Holes` traits/Protocols protected by dual `spec-hash` + `body-hash` verification.
4. **Box implementation code behind `implement;` holes** — humans or LLMs implement leaf logic and I/O in a separate `holes.{rs,py}` file, physically unable to bypass the state machine or drift from invariants across sessions.

---

## Install

```bash
# Install directly from GitHub (requires Rust 1.88+)
cargo install --git https://github.com/zacharyfrederick/spec-lang

# Or clone and install locally (builds offline in <1s, 0 external crates)
git clone https://github.com/zacharyfrederick/spec-lang.git
cd spec-lang && cargo install --path .
```

Prebuilt binaries for **macOS (Apple Silicon / Intel)**, **Linux (`x86_64` / `aarch64`)**, and **Windows (`x86_64`)** are attached to every [GitHub Release](https://github.com/zacharyfrederick/spec-lang/releases).

---

## Quickstart

```bash
# Scaffold a ready-to-run Cargo project wired to app.spec
specc new my-app && cd my-app && cargo test

# Validate a file or directory of specs
specc check examples/

# Static BFS model-check (prints shortest counterexample trace if an invariant can break!)
specc verify examples/traffic_light.spec
specc verify examples/coordinated_intersection.spec

# Compile + run tests in one command (Rust or Python 3.11+)
specc test examples/api_gateway.spec
specc test --target python examples/ibkr_order_entry/order_entry.spec

# Build generated Rust or Python + scaffold starter Holes (won't overwrite existing holes)
specc build examples/webhook_retrying.spec -o src/gen_spec.rs --holes src/holes.rs
specc build examples/webhook_retrying.spec --serde -o src/gen_spec.rs
specc build examples/perp_trader/terminal.spec --serde --reactive leptos --reactive-cfg leptos -o src/gen_spec.rs
specc build examples/webhook_retrying.spec --target python -o gen_spec.py --holes holes.py

# Share one generated `std::*` module + local `.spec` modules across many specs (Rust)
specc std emit --serde -o src/std_modules.rs
specc build app.spec --serde --external-std crate::std_modules --external-mod common=crate::gen_common -o src/gen_app.rs

# Emit lean scoped Rust crates (domain types only, or selected systems + their FSMs)
specc build app.spec --serde --only-types -o src/gen_types.rs
specc build app.spec --serde --only-system OrderGate --only-system RiskGate -o src/gen_gates.rs

# Inspect a spec's state machines, types, invariants, and holes as JSON
specc inspect examples/coordinated_intersection.spec --json

# Verify a generated file matches its .spec and was not manually edited (dual spec-hash + body-hash)
specc build --check examples/webhook_retrying.spec -o src/gen_spec.rs
specc std emit --serde --check -o src/std_modules.rs

# Browse embedded std:: modules
specc std
specc std resilience
```

---

## Runnable Starter Projects

Want to see a complete wired app (`.spec` → `gen_spec` → `holes` → runnable binary + tests)?

| Target | Project | What It Shows |
| :--- | :--- | :--- |
| **Rust (Cargo)** | [`examples/projects/rust-vending-machine/`](examples/projects/rust-vending-machine/) | `enum` + `when` guards + monotonic coin invariants + `* -> OutOfService` wildcard + `Holes` trait + `cargo test` |
| **Python 3.11+** | [`examples/projects/python-webhook-worker/`](examples/projects/python-webhook-worker/) | Composes `std::resilience::Retrying` + `Holes` Protocol + pure spec helper + `unittest` suite |

```bash
# Try the Rust project
cargo test --manifest-path examples/projects/rust-vending-machine/Cargo.toml
cargo run  --manifest-path examples/projects/rust-vending-machine/Cargo.toml

# Try the Python project
python3 examples/projects/python-webhook-worker/worker.py
python3 -m unittest discover -s examples/projects/python-webhook-worker -p "test_*.py" -v
```

---

## Primitives (v1 — 100% Compiled)

| Primitive | Role |
| :--- | :--- |
| `use` | Rust-style imports from embedded `std::*` or local `self::*` / `super::*` `.spec` modules |
| `type` | Domain structs (`pub struct`), type aliases (`type Name = TargetType;`), and closed value sum types (`type Role = Entry \| Stop \| Exit;`) with optional `#[wire(...)]` string codecs (`as_str()`, `ALL`, `Display`, `FromStr`, `AsRef<str>`, `--serde` renames) |
| `enum` | State machines with per-state typed payloads (`pub enum` + `Event` + `META` + `transition()` / `transition_audited()` + 1-line computed event methods) |
| `->` / `-> !` | Allowed state transitions (classic or computed `-> Target { field = expr, .. }`) and terminal states (`is_terminal()`) |
| `on` | Event that triggers a transition, with optional typed payloads `on Event(arg: T)` (also optional scope on transition invariants: `From -> To on Event { ... }`) |
| `when` | Guard condition compiled into `transition()` and computed event methods |
| `system` | Struct composing multiple machines with initial states (`new()`, `check_invariants()`, and `atomic` blocks with optional parameters `atomic Name(arg: T)`, `* -> Target` wildcards & `require` preconditions) |
| `invariant` | State, transition (`From -> To [on Event]`), and `system` invariants (`is Variant`, `forall`, filtered `sum(... where ...)`, `count`) |
| `fn ... = <expr>;` | Single-expression pure spec helper (`pub fn` / `def`, usable inside `when` guards & `invariant`s) |
| `fn` / `effect` / `async effect` + `implement;` | Pure vs. I/O typed holes compiled into `Holes` plus category-split `PureHoles`, `EffectHoles`, and native async `AsyncHoles` traits/Protocols |

---

## Standard Library (`std`)

`specc` bundles six verified standard library modules directly into the compiler binary:

- **`std::resilience`** — `Retrying<Req, Res>`, `CircuitBreaker`, `TokenBucket`, `Bulkhead`
- **`std::sync`** — `Lease` (monotonic fencing tokens), `Idempotency<Res>`, `Outbox<Msg>`, `VersionedCache<T>`, `TwoPhaseCommit`
- **`std::flow`** — `Approval<Action>`, `SagaStep<Out>`, `Job<In, Out>`
- **`std::net`** — `Connection`, `StreamCursor` (strictly monotonic sequence numbers), `Subscription` (watcher-guarded streaming)
- **`std::ops`** — `GracefulShutdown` (drains to `in_flight == 0`), `FeatureFlag`
- **`std::ui`** — `InputFocus<M>`, `PointerCapture<T>`, `EpochFetch<T>`, `SyncedFeed<T>`, `DraftSubmit<Draft, Intent>`, `SavedDraft<T>`, `Optimistic<T>`, `ArmedCommit<Target>`, `StreamViewport`

```rust
use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::net::{Connection, StreamCursor};
use std::ops::GracefulShutdown;
use std::sync::{Idempotency, VersionedCache};
use std::ui::{InputFocus, PointerCapture, EpochFetch, SyncedFeed, DraftSubmit, ArmedCommit};
```

---

## Complete Example (Golden Test)

The spec below exercises the core v1 primitives in one system. It is extracted directly from this README by `tests/compiler_tests.rs`, diffed against the checked-in output in [`tests/golden/readme_example.rs`](tests/golden/readme_example.rs), and compiled + executed with `rustc --test`.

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

---

## Editor Support & AI Coding Agents

- **GitHub syntax highlighting:** `.spec` files highlight automatically on GitHub via [`.gitattributes`](.gitattributes).
- **VS Code / Cursor / Antigravity extension:** install [`editors/vscode/`](editors/vscode/) for dedicated `.spec` syntax highlighting (`type`, `enum`, `system`, `invariant`, `atomic`, `require`, `when`, `implement;`, `prev`/`next`, `-> !`).
- **AI Agent Skill:** copy or symlink [`.agents/skills/spec-lang/`](.agents/skills/spec-lang/SKILL.md) into your project or global skills directory so Claude Code, Codex, Cursor, or Antigravity automatically follows the spec-first workflow (`specc check` → `specc verify` → `specc build` → fill `holes`).

---

## Documentation & Repository Layout

- **The Book:** [**Read online**](https://zacharyfrederick.github.io/spec-lang/) or run `mdbook serve docs/book --open` locally ([`docs/book/src/SUMMARY.md`](docs/book/src/SUMMARY.md)).
- **Example Catalog:** Browse **15+ standalone specs** and **4 multi-file architectures** (Trading Desk, IBKR Order Entry, Zero-Custody Perp Trader, and MCP Server) in [`docs/examples.md`](docs/examples.md).

```text
├── .agents/skills/spec-lang/    # AI coding agent skill for spec-first workflows
├── assets/                      # Terminal demo GIF & social preview banner
├── docs/
│   ├── book/                    # The spec-lang Book (mdBook)
│   ├── design.md                # Thesis, tradeoffs, and v2/v3 roadmap
│   ├── examples.md              # Catalog of standalone, multi-file, and starter examples
│   └── compiler.spec            # Self-hosting spec of the compiler itself
├── editors/vscode/              # VS Code / Cursor TextMate grammar for .spec files
├── std/                         # 6 embedded standard library modules (.spec)
│   ├── resilience.spec          # Retrying, CircuitBreaker, TokenBucket, Bulkhead
│   ├── sync.spec                # Lease, Idempotency, Outbox, VersionedCache, TwoPhaseCommit
│   ├── flow.spec                # Approval, SagaStep, Job
│   ├── net.spec                 # Connection, StreamCursor, Subscription
│   ├── ops.spec                 # GracefulShutdown, FeatureFlag
│   └── ui.spec                  # InputFocus, PointerCapture, EpochFetch, SyncedFeed, ...
├── examples/                    # 15+ standalone specs, 4 multi-file systems & 2 starter projects
│   └── projects/                # Complete runnable Rust (Cargo) and Python 3.11+ apps
├── src/
│   ├── main.rs                  # CLI (`specc check` / `verify` / `build` / `inspect` / `test` / `new` / `std`)
│   ├── lib.rs                   # Library entrypoints
│   ├── ast.rs / lexer.rs / parser.rs / loader.rs
│   ├── check.rs                 # State-graph & cross-module validator
│   ├── verify.rs                # Static BFS model checker (`specc verify`)
│   ├── inspect.rs               # Zero-dependency JSON spec introspection (`specc inspect`)
│   ├── codegen.rs               # Rust codegen (`--serde`, `--reactive leptos`, `META`, `transition_audited`)
│   └── codegen_python.rs        # Python 3.11+ codegen (`--target python`)
└── tests/
    ├── cli_tests.rs             # CLI integration tests
    ├── compiler_tests.rs        # Graph validation, golden diff, and Rust/Python e2e tests
    └── golden/readme_example.rs # Checked-in compiled output of the README example
```

---

## Contributing & License

Contributions are welcome — see [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CHANGELOG.md`](CHANGELOG.md).

Dual-licensed under either of:

- **MIT License** ([`LICENSE-MIT`](LICENSE-MIT))
- **Apache License, Version 2.0** ([`LICENSE-APACHE`](LICENSE-APACHE))

at your option.
