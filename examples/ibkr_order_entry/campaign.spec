// Campaign, ProtectiveStop (all 8 StopStates), and DayOrder lifecycles from src/order_entry/core/.

type EntryPlan {
    symbol: String,
    quantity: u64,
    estimated_entry: f64,
    stop_price: f64,
    risk_percent: f64,
}

type ExitPlan {
    campaign_id: String,
    symbol: String,
    quantity: u64,
    remaining_quantity: u64,
}

type StopMovePlan {
    campaign_id: String,
    target_stop: f64,
    protected_r: f64,
}

enum Campaign {
    PendingEntry { original_stop: f64 }
        -> Active on EntryFill
        -> Closed on EntryCancelled
        -> Warning on ReviewFlagged,

    Active { quantity: u64, initial_quantity: u64, avg_price: f64, original_stop: f64 }
        -> Active on PartialFill
        -> Closing on FullExitSubmitted
        -> Closed on ExitCompleted
        -> Warning on ReviewFlagged,

    Closing { quantity: u64, original_stop: f64 }
        -> Closed on ExitCompleted
        -> Active on ExitCancelled
        -> Warning on ReviewFlagged,

    Warning { quantity: u64, original_stop: f64 }
        -> Active on WarningRepaired
        -> Closed on PositionFlat,

    Closed -> !,
}

enum ProtectiveStop {
    None
        -> Pending on StopPlaced
        -> Warning on MissingStop,

    Pending { expected_qty: u64, expected_stop: f64 }
        -> Active on StopConfirmed
        -> CancelPending on PositionClosing
        -> Warning on StopMismatch,

    Active { stop_qty: u64, stop_price: f64 }
        -> ResizePending on ResizeRequested
        -> CancelPending on CancelRequested
        -> None on StopFilled
        -> Warning on StopMismatch,

    ResizePending { expected_qty: u64, expected_stop: f64 }
        -> ResizeSubmitted on ResizeSent
        -> Warning on BrokerReject,

    ResizeSubmitted { expected_qty: u64, expected_stop: f64 }
        -> Active on ResizeConfirmed
        -> Warning on StopMismatch,

    CancelPending
        -> CancelSubmitted on CancelSent
        -> None on AlreadyCancelled
        -> Warning on BrokerReject,

    CancelSubmitted
        -> None on CancelConfirmed
        -> Warning on BrokerReject,

    Warning
        -> Active on WarningRepaired
        -> None on PositionFlat,
}

enum DayOrder {
    Draft { quantity: u64 }
        -> Submitted on OrderSent
        -> Rejected on PreFlightFailed,

    Submitted { quantity: u64 }
        -> Partial on PartialFill
        -> Filled on FullFill
        -> Cancelled on CancelAck
        -> Rejected on BrokerReject,

    Partial { quantity: u64, filled: u64 }
        -> Partial on PartialFill when filled < quantity
        -> Filled on FullFill
        -> Cancelled on CancelAck,

    Filled { filled: u64, avg_price: f64 } -> !,
    Cancelled { filled: u64 } -> !,
    Rejected { reason: String } -> !,
}

system CampaignPosition {
    campaign_id: String,
    symbol: String,
    campaign: Campaign,
    stop: ProtectiveStop = None,
}

invariant Campaign {
    PendingEntry {
        original_stop > 0.0;
    }

    Active {
        quantity > 0;
        initial_quantity > 0;
        avg_price > 0.0;
        original_stop > 0.0;
    }

    Closing {
        quantity > 0;
        original_stop > 0.0;
    }
}

invariant ProtectiveStop {
    Active {
        stop_qty > 0;
        stop_price > 0.0;
    }

    ResizePending {
        expected_qty > 0;
        expected_stop > 0.0;
    }

    ResizeSubmitted {
        expected_qty > 0;
        expected_stop > 0.0;
    }
}

invariant DayOrder {
    Draft {
        quantity > 0;
    }

    Submitted {
        quantity > 0;
    }

    Partial {
        quantity > 0;
        filled > 0;
        filled < quantity;
    }

    Partial -> Partial {
        next.quantity == prev.quantity;
        next.filled > prev.filled;
    }

    Filled {
        filled > 0;
        avg_price > 0.0;
    }
}
