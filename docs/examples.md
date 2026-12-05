# Example Specifications

Every `.spec` file in `examples/` is a complete, checkable v1 program that `cargo test` compiles to standalone Rust and verifies with `rustc --edition=2024 --test`.

## Catalog

| Domain | Spec | Key Primitives & Guarantees |
| :--- | :--- | :--- |
| **Trading** | [`examples/position.spec`](../examples/position.spec) | State invariant (`quantity > 0`), monotonic stop-loss invariants (`next.stop >= prev.stop` on `Long`, `next.stop <= prev.stop` on `Short`), `effect` hole |
| **Trading** | [`examples/order_execution.spec`](../examples/order_execution.spec) | Broker acks, `Unknown` reconciliation state, partial fills (`next.filled >= prev.filled`, `next.remaining <= prev.remaining`), explicit `Cancelling -> Filled` race, `KillSwitch` |
| **Auth / Security** | [`examples/auth_session.spec`](../examples/auth_session.spec) | `when` lockout guards (`failed_attempts < 4` vs `>= 4`), exact increment invariant (`next.failed_attempts == prev.failed_attempts + 1`), `verify_credentials` + `audit_log` holes |
| **Payments** | [`examples/escrow_payment.spec`](../examples/escrow_payment.spec) | Two-party `Escrow` + `Dispute` composed in `system MarketplaceDeal`, cross-machine invariant `!(dispute == Open && escrow == Released)`, terminal `Released`/`Refunded`/`Cancelled` states |
| **DevOps / CI** | [`examples/ci_deployment.spec`](../examples/ci_deployment.spec) | Canary traffic rollout with `when pct < 100` / `when pct == 100` guards, strictly monotonic `next.pct > prev.pct`, cross-machine health gate `!(health == Degraded && rollout == Promoted)` |
| **DevOps / EC2** | [`examples/fleet_deploy.spec`](../examples/fleet_deploy.spec) | Zero-downtime multi-node EC2 rolling deploy: blue/green port isolation (`new_port != old_port`), `when healthy_probes >= 3`, exact rollback restoration, `std::sync::Lease` cluster lock, and `count(n in nodes where n is Live) >= config.min_live` |
| **AI Agents** | [`examples/llm_agent.spec`](../examples/llm_agent.spec) | Deterministic agent lifecycle (`Idle -> Planning -> Executing -> AwaitingApproval -> Completed / Failed`), step-budget guards (`step < max_steps`), strictly increasing `next.step > prev.step`, pure `make_plan`/`evaluate_goal` vs I/O `execute_tool` holes |
| **Distributed Systems** | [`examples/distributed_lock.spec`](../examples/distributed_lock.spec) | Imports `std::sync::Lease` — strictly monotonic fencing tokens (`next.fencing_token > prev.last_token` on acquire, preserved on renew), `ttl_ms > 0` invariant |
| **Distributed Systems** | [`examples/webhook_retrying.spec`](../examples/webhook_retrying.spec) | Imports `std::resilience::Retrying` — composed into `WebhookDelivery` with `attempt < 3` / `>= 3` dead-letter guards and single-attempt `effect send_http` hole |
| **API / Edge** | [`examples/api_gateway.spec`](../examples/api_gateway.spec) | Composes `std::resilience::{CircuitBreaker, TokenBucket, Bulkhead}` + `std::sync::Idempotency` in one 19-line `ApiGateway` spec |
| **Data Pipelines** | [`examples/ingestion_pipeline.spec`](../examples/ingestion_pipeline.spec) | Imports `std::resilience::CircuitBreaker` + `std::flow::Job`, pure `parse_html` vs I/O `fetch_url`/`upsert_rows` holes |
| **Control Systems** | [`examples/traffic_light.spec`](../examples/traffic_light.spec) | `TrafficLight` composed into `system Intersection` with cross-machine safety invariant `!(north_south == Green && east_west == Green)` |
| **Control Systems** | [`examples/safety_interlock.spec`](../examples/safety_interlock.spec) | Wildcard `atomic` steps (`* -> Target on Event`, including idempotent resets and self-looping payload reloads) plus read-only `require` preconditions (`==`, `!=`, `is`), proven 0 violations by `specc verify` |
| **Hardware / CPU** | [`examples/z80_cpu.spec`](../examples/z80_cpu.spec) | Zilog Z80 machine-cycle FSM (`FetchM1`, `Halted`, `Wait`, `NmiAck`, `IntAck`), `atomic` DMA `BUSRQ`/`BUSAK` handoff (verified 0 bus-contention violations by `specc verify`), and pure single-expression ALU helpers (`half_carry`, `im2_addr`, `is_zero`, `is_negative`) |

## Running Any Example

```bash
# Validate the state graph and invariants
cargo run -- check examples/ci_deployment.spec

# Compile to standalone Rust
cargo run -- build examples/ci_deployment.spec -o /tmp/ci_deployment.rs

# Compile and run the generated Rust tests
rustc --edition=2024 --test /tmp/ci_deployment.rs -o /tmp/ci_deployment_test && /tmp/ci_deployment_test
```

## Multi-File Program: Live Trading Desk

[`examples/trading_desk/`](../examples/trading_desk/) demonstrates a multi-file architecture composing local `.spec` modules with all 5 embedded `std::` modules:

- [`feed.spec`](../examples/trading_desk/feed.spec) — `std::net::{Connection, StreamCursor}` + `std::sync::VersionedCache<Quote>`
- [`risk.spec`](../examples/trading_desk/risk.spec) — `std::resilience::{TokenBucket, CircuitBreaker}` + `std::flow::Approval`
- [`execution.spec`](../examples/trading_desk/execution.spec) — `std::resilience::Retrying` + `std::sync::{Idempotency, TwoPhaseCommit}` + `Position`
- [`desk.spec`](../examples/trading_desk/desk.spec) — top-level `TradingDesk` composing all three modules with `std::ops::{GracefulShutdown, FeatureFlag}`

```bash
specc check examples/trading_desk/desk.spec
specc test examples/trading_desk/desk.spec
```

## Multi-File Program: IBKR Order Entry (Spec-First Redesign)

[`examples/ibkr_order_entry/`](../examples/ibkr_order_entry/) is a clean, spec-first IBKR order entry architecture across three files using `std::net`, `std::ops`, `std::resilience`, and `std::sync`:

- [`broker.spec`](../examples/ibkr_order_entry/broker.spec) — TWS socket (`std::net::Connection`), upstream `IbkrLink` (`Tws1100`/`1101`/`1102`), `StreamCursor`, `Bulkhead`, and `CircuitBreaker`
- [`book.spec`](../examples/ibkr_order_entry/book.spec) — explicit Long and Short `CampaignPosition` lifecycles, `ReconcileState`, `BrokerSymbol` (`VersionedCache<Quote>`), and `CampaignBook` keyed by `campaign_id` (multiple campaigns per ticker)
- [`order_entry.spec`](../examples/ibkr_order_entry/order_entry.spec) — `OrderEntryApp` with `GracefulShutdown`, `Outbox`, `Retrying`, and `forall`/`sum`/`count` `Map` invariants across `campaigns` and `broker_symbols`

```bash
specc check examples/ibkr_order_entry/order_entry.spec
specc test examples/ibkr_order_entry/order_entry.spec
```

## Self-Hosting Compiler Spec

See [`docs/compiler.spec`](compiler.spec) for the specification of `spec-lang`'s own compiler and LLM hole-filling pipeline (`HoleJob` + `Build` composed in `SpecCompiler`).
