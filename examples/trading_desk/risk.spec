// Risk engine: hard limits, halt switch, order rate limiter, broker circuit breaker, and human override approval.

use std::resilience::{TokenBucket, CircuitBreaker};
use std::flow::Approval;

type RiskLimits {
    max_position_qty: u64,
    max_order_notional: f64,
}

enum RiskState {
    Normal -> Halted on Breach,
    Halted -> Normal on Clear,
}

system RiskEngine {
    limits: RiskLimits,
    state: RiskState = Normal,
    order_rate: TokenBucket,
    broker_breaker: CircuitBreaker,
    override_approval: Approval<String>,
}
