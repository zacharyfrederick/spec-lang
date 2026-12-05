// Spec-first IBKR Order Entry application composing std:: primitives + BrokerSession + SymbolBook.

use std::ops::GracefulShutdown;
use std::resilience::Retrying;
use std::sync::{Idempotency, Outbox};
use self::broker::{BrokerSession, IbkrLink};
use self::book::{EntryPlan, ExitPlan, Quote, ReconcileState, StopMovePlan, SymbolBook, SymbolPosition};

system OrderEntryApp {
    lifecycle: GracefulShutdown = Starting,
    broker: BrokerSession,
    books: Map<String, SymbolBook>,
    exec_dedup: Map<String, Idempotency<String>>,
    audit_outbox: Outbox<String>,
    journal_export: Retrying<String, u16> = Idle,
}

// Book-wide safety invariants directly over live `books` (no shadow exposure structs)
invariant OrderEntryApp {
    // Never over-protected on any symbol: live stops + working exits <= broker position
    forall b in books { b.live_stop_qty + b.open_exit_qty <= b.broker_qty };

    // Total stop + exit exposure across the entire book never exceeds total broker shares
    sum(b in books => b.live_stop_qty + b.open_exit_qty) <= sum(b in books => b.broker_qty);

    // Zero symbols may violate over-protection
    count(b in books where b.live_stop_qty + b.open_exit_qty > b.broker_qty) == 0;
}

// Pure domain holes (sizing, R-accounting, stop-move math)
fn build_entry_plan(symbol: String, equity: f64, entry: f64, stop: f64, risk_pct: f64) -> Result<EntryPlan, String> implement;
fn build_exit_plan(symbol: String, qty: u64, exit_pct: f64) -> Result<ExitPlan, String> implement;
fn build_stop_move_plan(symbol: String, target_stop: f64) -> Result<StopMovePlan, String> implement;

// External I/O holes (IBKR TWS adapter, SQLite audit outbox, Django journal export)
effect submit_market_entry_with_stop(plan: EntryPlan, idempotency_key: String) -> Result<u64, String> implement;
effect submit_market_exit(plan: ExitPlan, order_id: String) -> Result<u64, String> implement;
effect resize_stop(broker_order_id: u64, quantity: u64, stop_price: f64) -> Result<(), String> implement;
effect cancel_order(broker_order_id: u64) -> Result<(), String> implement;
effect fetch_broker_snapshot(account_label: String) -> Result<u64, String> implement;
effect flush_audit_outbox(event_json: String) -> Result<(), String> implement;
effect export_journal_campaign(payload_json: String) -> Result<u16, String> implement;
