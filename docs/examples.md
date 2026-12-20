# Example Specifications

Every `.spec` file in `examples/` is a complete, checkable v1 program that `cargo test` compiles to standalone Rust and verifies with `rustc --edition=2024 --test`.

## Runnable Starter Projects

Complete, self-contained applications wiring `.spec` → `specc build` → typed `Holes` → runnable binary and tests:

| Target | Project | Commands |
| :--- | :--- | :--- |
| **Rust (Cargo)** | [`examples/projects/rust-vending-machine/`](../examples/projects/rust-vending-machine/) | `cargo test --manifest-path examples/projects/rust-vending-machine/Cargo.toml` |
| **Python 3.11+** | [`examples/projects/python-webhook-worker/`](../examples/projects/python-webhook-worker/) | `python3 -m unittest discover -s examples/projects/python-webhook-worker -p "test_*.py" -v` |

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
| **Frontend UX / Trading** | [`examples/perp_terminal_ux.spec`](../examples/perp_terminal_ux.spec) | First-principles perpetual futures terminal UX composing all 9 `std::ui` machines (`InputFocus`, `PointerCapture`, `EpochFetch`, `SyncedFeed`, `DraftSubmit`, `SavedDraft`, `Optimistic`, `ArmedCommit`, `StreamViewport`) across `PerpTerminalUx` and `AccountPanelUx` — proven 0 violations by `specc verify` |
| **Wire Codecs / APIs** | [`examples/wire_codecs.spec`](../examples/wire_codecs.spec) | Wire-format closed value enums (`#[wire(snake_case)]`, `#[wire(kebab_case)]`, `#[wire(screaming_snake)]`, and per-variant `#[wire("market:read")]` overrides) emitting `ALL`, `as_str()`, `AsRef<str>`, `Display`, `FromStr`, and `--serde` `#[serde(rename = "...")]` |
| **Editors / Stateful UX** | [`examples/wiki_draft.spec`](../examples/wiki_draft.spec) | Parameterized events (`on Open(...)`, `on EditBody(new_body: String)`), declarative field-update transitions with `..` spread (`-> Editing { body = new_body, rev = rev + 1, .. }`), and parameterized `atomic EditWikiBody(new_body: String)` generating 1-line Rust & Python methods — proven 0 violations by `specc verify` |
| **Editors / Local-First WASM** | [`examples/word_processor.spec`](../examples/word_processor.spec) | Local-first collaborative word processor (`WordProcessorSurface` & `CollabDocument`) composing `std::net::Connection` and `std::ui::{EpochFetch, InputFocus, PointerCapture, SavedDraft}` with modal/IME/pointer exclusivity and CRDT sync invariants — proven 0 violations by `specc verify` |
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

## Multi-File Program: Zero-Custody Perp Trader (Full Rewrite Blueprint)

[`examples/perp_trader/`](../examples/perp_trader/) is a complete, audited 9-file rewrite specification (see [`ROADMAP.md`](../examples/perp_trader/ROADMAP.md)) covering backend relay, multi-venue adapters, paper simulator, Kalshi Pro order ticket & leverage math, and Leptos/WASM frontend UX built on `std::ui` (**13 verified systems, 0 violations, 0 warnings**):

- [`types.spec`](../examples/perp_trader/types.spec) — fixed-point types, Kalshi Pro tiered leverage/margin/liquidation/sizing math, and closed UI preference unions
- [`venues.spec`](../examples/perp_trader/venues.spec) — `MarketTradabilityGate` (20 states) & `VenueConnectionCoordinator` (15 states), sequenced orderbooks, fee tiers, premium index, and cross-venue compare
- [`execution.spec`](../examples/perp_trader/execution.spec) — `MarginOrderState`, `ExitTriggerState` (Bracket TP/SL + Trailing + IOC re-chaser), and `BracketExecution` (15 states)
- [`account.spec`](../examples/perp_trader/account.spec) — `RelaySessionGate` (19 states), `TenantAccount` (488 states), and `PerpTraderPlatform` (6 states): zero-custody auth, dual-WS bridge, 4-leg reconcile barrier, kill switch, subaccount transfers, and audit outbox
- [`paper_sim.spec`](../examples/perp_trader/paper_sim.spec) — `PaperExchangeEngine` (20 states): simulated Coinbase/Kraken matching, funding settlement barrier, and chaos fault injection
- [`session.spec`](../examples/perp_trader/session.spec) — `SessionCoordinator` (864 states): zero-custody vault, `$100k` paper onboarding, `RestPollingPublic` fallback, subaccount transfers, kill switch, and `SavedDraft<RiskPrefs>`
- [`chart_stage.spec`](../examples/perp_trader/chart_stage.spec) — `ChartStage` (8,069 states) & `MarketDiscoveryStage` (80 states): aggregated timeframes (`1m`–`1d`), `Auto/Manual/Log/%` Y-scale, indicators & Funding/Basis/OI sub-panes, full drawing toolkit + undo/redo, context menu, bracket drags, watchlist budget, and cross-venue compare
- [`blotter.spec`](../examples/perp_trader/blotter.spec) — `PortfolioBlotter` (128 states) & `BlotterAnalyticsAndAlerts` (1,600 states): Positions + customizable columns (`SavedDraft`), optimistic order cancels, exit triggers, performance stats, price alerts, notifications drawer, FSM inspector, and armed emergency flatten
- [`terminal.spec`](../examples/perp_trader/terminal.spec) — `PerpTerminal` (9,930 states): Chrome tabs, `⌘K` spotlight, Kalshi Pro ticket (`JoinBid`/`JoinAsk`/`JoinMid` peg + 4 sizing modes + kill-switch/tradability gates), 1-click DOM ladder, and the canonical Leptos/WASM `PureHoles` / `EffectHoles` / `AsyncHoles` boundary

```bash
specc verify examples/perp_trader/
specc test examples/perp_trader/
specc test --target python examples/perp_trader/
```

## Multi-File Program: Model Context Protocol (MCP) Server

[`examples/mcp_server/`](../examples/mcp_server/) is a complete, 5-file MCP (2025-06-18 / 2025-03-26 / 2024-11-05) server and protocol engine specification (**4 verified systems, 134 reachable states, 0 violations, 0 warnings**):

- [`types.spec`](../examples/mcp_server/types.spec) — JSON-RPC 2.0 envelopes, RFC 5424 `LogLevel`, `RpcErrorCode`, capability descriptors, tool/resource/prompt/sampling/elicitation payloads, and pure protocol helpers (`is_supported_protocol_version`, `log_level_rank`, `should_emit_log`, `tool_needs_approval`, `progress_within_total`, `pagination_window_valid`)
- [`session.spec`](../examples/mcp_server/session.spec) — 3-step MCP handshake (`Uninitialized -> Initializing -> Ready -> Draining -> Closed`), `AuthState`, `HeartbeatState` (`ping` liveness), `CapabilityGate`, and `SessionCoordinator` (53 states)
- [`requests.spec`](../examples/mcp_server/requests.spec) — at-most-once `InFlightRequest` (with cancellation races), monotonic `ProgressStream`, server-to-client `ReverseRpcCall` (`sampling`/`elicitation`/`roots`), and `ToolCallExecution` (23 states) composing `std::flow::Approval` + `std::sync::Idempotency`
- [`catalog.spec`](../examples/mcp_server/catalog.spec) — coalesced `RegistrySync` (`list_changed`), resumable Streamable HTTP `SseEventStream` (`Last-Event-ID`), `WatchedResource` (`VersionedCache` + `Subscription`), and `ResourceSyncCoordinator` (25 states)
- [`server.spec`](../examples/mcp_server/server.spec) — `McpDispatchGate` (33 states, admission-gating `GracefulShutdown`, `SessionLifecycle`, `TokenBucket`, `Bulkhead`, `CircuitBreaker`), full `McpServer` collection invariants (`count`/`forall` across `in_flight` and `resources`), and complete `PureHoles` / `EffectHoles` / `AsyncHoles` boundaries

```bash
specc verify examples/mcp_server/
specc test examples/mcp_server/
specc test --target python examples/mcp_server/
```

## Self-Hosting Compiler Spec

See [`docs/compiler.spec`](compiler.spec) for the specification of `spec-lang`'s own compiler and LLM hole-filling pipeline (`HoleJob` + `Build` composed in `SpecCompiler`).
