// Spec-first campaign book supporting:
// - Explicit Long and Short lifecycles (impossible to flip sides mid-campaign)
// - Multiple independent campaigns on the same ticker (keyed by campaign_id)
// - Unified stop + exit states (no separate lock sets or nullable PendingStopMutation)

use std::flow::Approval;
use std::net::Subscription;
use std::sync::{Idempotency, VersionedCache};

type Quote {
    symbol: String,
    bid: f64,
    ask: f64,
}

type EntryPlan {
    symbol: String,
    is_short: bool,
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

enum CampaignPosition {
    Flat
        -> EnteringLong on SubmitLongEntry
        -> EnteringShort on SubmitShortEntry,

    // --- Long lifecycle ---
    EnteringLong { order_qty: u64, original_stop: f64 }
        -> ProtectedLong on EntryFilled
        -> Flat on EntryCancelled
        -> NeedsReconcile on BrokerAnomaly,

    ProtectedLong { qty: u64, avg_price: f64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ModifyingLongStop on RequestStopMove
        -> PreReducingLongStop on RequestPartialExit
        -> ClosingLong on RequestFlatten
        -> Closed on StopFilled
        -> NeedsReconcile on BrokerAnomaly,

    ModifyingLongStop { qty: u64, avg_price: f64, target_stop_qty: u64, target_stop_price: f64, version: u64 }
        -> ModifyingLongStop on SupersedeStopMove
        -> ProtectedLong on StopMoveConfirmed
        -> NeedsReconcile on BrokerAnomaly,

    PreReducingLongStop { qty: u64, exit_qty: u64, target_stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ExitingLong on StopPreReduced
        -> ProtectedLong on AbortPartialExit
        -> NeedsReconcile on BrokerAnomaly,

    ExitingLong { qty: u64, exit_qty: u64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ProtectedLong on PartialExitFilled
        -> Closed on FullExitFilled
        -> NeedsReconcile on BrokerAnomaly,

    ClosingLong { qty: u64 }
        -> Closed on CloseFilled
        -> NeedsReconcile on BrokerAnomaly,

    // --- Short lifecycle ---
    EnteringShort { order_qty: u64, original_stop: f64 }
        -> ProtectedShort on EntryFilled
        -> Flat on EntryCancelled
        -> NeedsReconcile on BrokerAnomaly,

    ProtectedShort { qty: u64, avg_price: f64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ModifyingShortStop on RequestStopMove
        -> PreReducingShortStop on RequestPartialExit
        -> ClosingShort on RequestFlatten
        -> Closed on StopFilled
        -> NeedsReconcile on BrokerAnomaly,

    ModifyingShortStop { qty: u64, avg_price: f64, target_stop_qty: u64, target_stop_price: f64, version: u64 }
        -> ModifyingShortStop on SupersedeStopMove
        -> ProtectedShort on StopMoveConfirmed
        -> NeedsReconcile on BrokerAnomaly,

    PreReducingShortStop { qty: u64, exit_qty: u64, target_stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ExitingShort on StopPreReduced
        -> ProtectedShort on AbortPartialExit
        -> NeedsReconcile on BrokerAnomaly,

    ExitingShort { qty: u64, exit_qty: u64, stop_qty: u64, stop_price: f64, stop_version: u64 }
        -> ProtectedShort on PartialExitFilled
        -> Closed on FullExitFilled
        -> NeedsReconcile on BrokerAnomaly,

    ClosingShort { qty: u64 }
        -> Closed on CloseFilled
        -> NeedsReconcile on BrokerAnomaly,

    // --- Reconciliation & Terminal ---
    NeedsReconcile { reason: String }
        -> ProtectedLong on ReconciledLong
        -> ProtectedShort on ReconciledShort
        -> Closed on ReconciledFlat,

    Closed -> !,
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

type BrokerSymbol {
    symbol: String,
    broker_qty: u64,
    subscribed: bool,
    subscription: Subscription,
    quote: VersionedCache<Quote>,
    position_cache: VersionedCache<u64>,
}

type CampaignBook {
    campaign_id: String,
    symbol: String,
    campaign_qty: u64,
    live_stop_qty: u64,
    open_exit_qty: u64,
    position: CampaignPosition,
    reconcile: ReconcileState,
    override_approval: Approval<String>,
    entry_dedup: Idempotency<String>,
}

invariant CampaignPosition {
    // Long invariants
    EnteringLong {
        order_qty > 0;
        original_stop > 0.0;
    }

    ProtectedLong {
        qty > 0;
        avg_price > 0.0;
        stop_qty == qty;
        stop_price > 0.0;
        stop_version > 0;
    }

    ModifyingLongStop {
        qty > 0;
        target_stop_qty == qty;
        target_stop_price > 0.0;
        version > 0;
    }

    ProtectedLong -> ModifyingLongStop {
        next.version > prev.stop_version;
    }

    ModifyingLongStop -> ModifyingLongStop {
        next.version > prev.version;
    }

    PreReducingLongStop {
        qty > 0;
        exit_qty > 0;
        exit_qty < qty;
        exit_qty + target_stop_qty == qty;
    }

    ExitingLong {
        qty > 0;
        exit_qty > 0;
        stop_qty + exit_qty == qty;
    }

    ClosingLong {
        qty > 0;
    }

    // Short invariants
    EnteringShort {
        order_qty > 0;
        original_stop > 0.0;
    }

    ProtectedShort {
        qty > 0;
        avg_price > 0.0;
        stop_qty == qty;
        stop_price > 0.0;
        stop_version > 0;
    }

    ModifyingShortStop {
        qty > 0;
        target_stop_qty == qty;
        target_stop_price > 0.0;
        version > 0;
    }

    ProtectedShort -> ModifyingShortStop {
        next.version > prev.stop_version;
    }

    ModifyingShortStop -> ModifyingShortStop {
        next.version > prev.version;
    }

    PreReducingShortStop {
        qty > 0;
        exit_qty > 0;
        exit_qty < qty;
        exit_qty + target_stop_qty == qty;
    }

    ExitingShort {
        qty > 0;
        exit_qty > 0;
        stop_qty + exit_qty == qty;
    }

    ClosingShort {
        qty > 0;
    }
}
