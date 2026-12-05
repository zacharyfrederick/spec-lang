// Top-level specification of src/order_entry/ (DayTradeCoordinator + invariants.py + ports.py).

use std::ops::GracefulShutdown;
use self::ibkr_link::{BrokerConnection, IbkrLink};
use self::campaign::{Campaign, CampaignPosition, DayOrder, EntryPlan, ExitPlan, ProtectiveStop, StopMovePlan};
use self::locks::{SymbolGate, SymbolLock};
use self::stop_workflow::{PartialExitWorkflow, StopMutationTracker};

type SymbolExposure {
    symbol: String,
    broker_qty: u64,
    campaign_qty: u64,
    live_stop_qty: u64,
    open_exit_qty: u64,
}

system OrderEntryApp {
    lifecycle: GracefulShutdown = Starting,
    broker: BrokerConnection,
    symbol_gates: Map<String, SymbolGate>,
    campaigns: Map<String, CampaignPosition>,
    exposures: Map<String, SymbolExposure>,
    exit_workflow: PartialExitWorkflow = Idle,
    stop_tracker: StopMutationTracker = Idle,
}

// Real collection invariants from src/order_entry/core/invariants.py
invariant OrderEntryApp {
    // Even mid-exit, live stops + working exits must never exceed the IBKR position on any symbol
    forall e in exposures { e.live_stop_qty + e.open_exit_qty <= e.broker_qty };

    // Aggregate stop + exit exposure across the entire book never exceeds total broker shares
    sum(e in exposures => e.live_stop_qty + e.open_exit_qty) <= sum(e in exposures => e.broker_qty);

    // Zero symbols may have an over-protected stop+exit combination
    count(e in exposures where e.live_stop_qty + e.open_exit_qty > e.broker_qty) == 0;
}

// Pure domain holes (sizing.py, r_accounting.py)
fn build_entry_plan(symbol: String, equity: f64, entry: f64, stop: f64, risk_pct: f64) -> Result<EntryPlan, String> implement;
fn build_exit_plan(campaign_id: String, symbol: String, qty: u64, exit_pct: f64) -> Result<ExitPlan, String> implement;
fn build_stop_move_plan(campaign_id: String, target_stop: f64) -> Result<StopMovePlan, String> implement;

// External I/O holes (ports.py: DayTradeBroker, DayTradeSessionCache, DayAuditRepository)
effect submit_market_entry_with_stop(plan: EntryPlan, campaign_id: String) -> Result<u64, String> implement;
effect submit_market_exit(plan: ExitPlan, order_id: String) -> Result<u64, String> implement;
effect resize_stop(broker_order_id: u64, quantity: u64, stop_price: f64) -> Result<(), String> implement;
effect cancel_order(broker_order_id: u64) -> Result<(), String> implement;
effect place_protective_stop(campaign_id: String, symbol: String, quantity: u64, stop_price: f64) -> Result<u64, String> implement;
effect fetch_broker_snapshot(account_label: String) -> Result<u64, String> implement;
effect persist_audit_event(campaign_id: String, event_json: String) -> Result<(), String> implement;
