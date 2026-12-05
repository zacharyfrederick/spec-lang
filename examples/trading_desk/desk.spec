// Top-level multi-file trading desk composing feed, risk, execution, and std::ops.

use std::ops::{GracefulShutdown, FeatureFlag};
use self::feed::{MarketFeed, Quote};
use self::risk::{RiskEngine, RiskLimits, RiskState};
use self::execution::{OrderTicket, Position};

system TradingDesk {
    lifecycle: GracefulShutdown = Starting,
    live_routing: FeatureFlag,
    feed: MarketFeed,
    risk: RiskEngine,
    ticket: OrderTicket,
}

fn quote_is_valid(quote: Quote) -> bool implement;
fn order_within_limits(limits: RiskLimits, price: f64, qty: u64) -> bool implement;
effect connect_market_feed(endpoint: String) -> Result<String, String> implement;
effect send_broker_order(key: String, ticker: String, qty: u64) -> Result<String, String> implement;
effect emit_audit_event(event: String) -> Result<(), String> implement;
