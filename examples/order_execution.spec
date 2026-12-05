// Production-style order execution with broker acks, partial fills, cancel race, and kill switch.

@server
@persist
enum Order {
    PendingRisk { ticker: String, qty: u64, limit: f64, stop: f64 }
        -> Submitting on RiskApproved
        -> Rejected on RiskDenied,

    Submitting { qty: u64 }
        -> Working on BrokerAck
        -> Rejected on BrokerReject
        -> Unknown after 5s,

    Working { broker_id: String, filled: u64, remaining: u64 }
        -> Working on PartialFill
        -> Filled on FinalFill
        -> Cancelling on CancelRequest,

    Cancelling { broker_id: String, filled: u64 }
        -> Cancelled on CancelAck
        -> Filled on FinalFill,

    Unknown { sent_at: u64 }
        -> Working on ReconciledOpen
        -> Filled on ReconciledFilled
        -> Rejected on ReconciledNotFound,

    Filled { total_filled: u64, avg_price: f64 } -> !,
    Cancelled { filled: u64 } -> !,
    Rejected { reason: String } -> !,
}

@server
enum KillSwitch {
    Armed -> Tripped on Trip,
    Tripped -> Armed on ManualReset,
}

system ExecutionEngine {
    kill_switch: KillSwitch = Armed,
    order: Order = PendingRisk,
}

rule ExecutionEngine {
    kill_switch enters Tripped => cancel_working_orders;
}

invariant Order {
    Working {
        remaining > 0;
    }

    Working -> Working {
        next.filled >= prev.filled;
        next.remaining <= prev.remaining;
    }
}

effect broker_submit(ticker: String, qty: u64, limit: f64) -> Result<String, String> implement;
effect broker_reconcile(order_id: String) -> Result<String, String> implement;
