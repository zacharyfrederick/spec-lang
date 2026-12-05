// Spec-first per-symbol order book:
// - Single authoritative `SymbolPosition` machine eliminates separate lock sets,
//   illegal Campaign x StopState combinations, and nullable PendingStopMutation.
// - `ReconcileState` replaces the 16-flag ReviewState frozenset.
// - `SymbolBook` holds live exposure directly for Map invariants (no shadow structs).

use std::sync::{Idempotency, VersionedCache};

type Quote {
    symbol: String,
    bid: f64,
    ask: f64,
}

type EntryPlan {
    symbol: String,
    quantity: u64,
    estimated_entry: f64,
    stop_price: f64,
    risk_percent: f64,
}

type ExitPlan {
    symbol: String,
    quantity: u64,
    remaining_quantity: u64,
}

type StopMovePlan {
    symbol: String,
    target_stop: f64,
    protected_r: f64,
}

enum SymbolPosition {
    Flat
        -> Entering on SubmitEntry,

    Entering { order_qty: u64, original_stop: f64 }
        -> Protected on EntryFilled
        -> Flat on EntryCancelled
        -> NeedsReconcile on BrokerAnomaly,

    Protected { qty: u64, avg_price: f64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ModifyingStop on RequestStopMove
        -> PreReducingStop on RequestPartialExit
        -> Closing on RequestFlatten
        -> Flat on StopFilled
        -> NeedsReconcile on BrokerAnomaly,

    ModifyingStop { qty: u64, avg_price: f64, target_stop_qty: u64, target_stop_price: f64, version: u64 }
        -> ModifyingStop on SupersedeStopMove
        -> Protected on StopMoveConfirmed
        -> NeedsReconcile on BrokerAnomaly,

    PreReducingStop { qty: u64, exit_qty: u64, target_stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> Exiting on StopPreReduced
        -> Protected on AbortPartialExit
        -> NeedsReconcile on BrokerAnomaly,

    Exiting { qty: u64, exit_qty: u64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> Protected on PartialExitFilled
        -> Flat on FullExitFilled
        -> NeedsReconcile on BrokerAnomaly,

    Closing { qty: u64 }
        -> Flat on CloseFilled
        -> NeedsReconcile on BrokerAnomaly,

    NeedsReconcile { reason: String }
        -> Protected on ReconciledOpen
        -> Flat on ReconciledFlat,
}

enum ReconcileState {
    Synced
        -> Drifted on PositionDrift,

    Drifted { broker_qty: u64, local_qty: u64 }
        -> Reconciling on StartReconcile,

    Reconciling
        -> Synced on ReconcileOk
        -> ManualReview on ReconcileFailed,

    ManualReview { reason: String }
        -> Synced on OperatorResolved,
}

type SymbolBook {
    symbol: String,
    broker_qty: u64,
    live_stop_qty: u64,
    open_exit_qty: u64,
    position: SymbolPosition,
    reconcile: ReconcileState,
    quote: VersionedCache<Quote>,
    entry_dedup: Idempotency<String>,
}

invariant SymbolPosition {
    Entering {
        order_qty > 0;
        original_stop > 0.0;
    }

    Protected {
        qty > 0;
        avg_price > 0.0;
        stop_qty == qty;
        stop_price > 0.0;
        stop_version > 0;
    }

    ModifyingStop {
        qty > 0;
        target_stop_qty == qty;
        target_stop_price > 0.0;
        version > 0;
    }

    Protected -> ModifyingStop {
        next.version > prev.stop_version;
    }

    ModifyingStop -> ModifyingStop {
        next.version > prev.version;
    }

    PreReducingStop {
        qty > 0;
        exit_qty > 0;
        exit_qty < qty;
        exit_qty + target_stop_qty == qty;
    }

    Exiting {
        qty > 0;
        exit_qty > 0;
        stop_qty + exit_qty == qty;
    }

    Closing {
        qty > 0;
    }
}
