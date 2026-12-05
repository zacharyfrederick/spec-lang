// Spec-first IBKR Order Entry application supporting Long/Short and multiple campaigns per ticker.

use std::ops::{FeatureFlag, GracefulShutdown};
use std::resilience::Retrying;
use std::sync::{Idempotency, Outbox};
use self::broker::{BrokerSession, IbkrLink};
use self::book::{
    BrokerSymbol, CampaignBook, CampaignPosition, EntryPlan, ExitPlan, Quote, ReconcileState,
    StopMovePlan,
};

system OrderEntryApp {
    lifecycle: GracefulShutdown = Starting,
    adaptive_algo: FeatureFlag,
    max_data_lines: usize,
    broker: BrokerSession,
    // Keyed by ticker symbol (IBKR ground truth + streaming subscription + versioned quotes)
    broker_symbols: Map<String, BrokerSymbol>,
    // Keyed by campaign_id (multiple independent campaigns allowed on the same ticker)
    campaigns: Map<String, CampaignBook>,
    exec_dedup: Map<String, Idempotency<String>>,
    audit_outbox: Outbox<String>,
    journal_export: Retrying<String, u16> = Idle,
}

// Book-wide safety invariants across all campaigns, broker positions, and market-data lines
invariant OrderEntryApp {
    // No individual campaign may have stops + open exits exceeding its own quantity
    forall c in campaigns { c.live_stop_qty + c.open_exit_qty <= c.campaign_qty };

    // Aggregate stop + exit exposure across all campaigns never exceeds total broker shares
    sum(c in campaigns => c.live_stop_qty + c.open_exit_qty) <= sum(b in broker_symbols => b.broker_qty);

    // Zero campaigns may be over-protected
    count(c in campaigns where c.live_stop_qty + c.open_exit_qty > c.campaign_qty) == 0;

    // Respect IBKR concurrent market-data line cap
    count(b in broker_symbols where b.subscribed) <= max_data_lines;
}

// Pure domain holes (sizing, R-accounting, stop-move math)
fn build_entry_plan(symbol: String, is_short: bool, equity: f64, entry: f64, stop: f64, risk_pct: f64) -> Result<EntryPlan, String> implement;
fn build_exit_plan(campaign_id: String, symbol: String, qty: u64, exit_pct: f64) -> Result<ExitPlan, String> implement;
fn build_stop_move_plan(campaign_id: String, target_stop: f64) -> Result<StopMovePlan, String> implement;

// External I/O holes (IBKR TWS adapter, market data, SQLite audit outbox, Django journal export)
effect req_mkt_data(symbol: String) -> Result<(), String> implement;
effect cancel_mkt_data(symbol: String) -> Result<(), String> implement;
effect submit_market_entry_with_stop(plan: EntryPlan, idempotency_key: String) -> Result<u64, String> implement;
effect submit_market_exit(plan: ExitPlan, order_id: String) -> Result<u64, String> implement;
effect resize_stop(broker_order_id: u64, quantity: u64, stop_price: f64) -> Result<(), String> implement;
effect cancel_order(broker_order_id: u64) -> Result<(), String> implement;
effect fetch_broker_snapshot(account_label: String) -> Result<u64, String> implement;
effect flush_audit_outbox(event_json: String) -> Result<(), String> implement;
effect export_journal_campaign(payload_json: String) -> Result<u16, String> implement;
