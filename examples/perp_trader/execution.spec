// examples/perp_trader/execution.spec — Kalshi Pro pre-trade sizing & risk engine,
// full /margin order FSM (with amend/decrease, ack-timeout `Unknown` reconciliation,
// and cancel/fill races), anchored Bracket/Trailing Exit Trigger + IOC re-chaser,
// and verified `BracketExecution` coordinator.

use self::types::{
    BookTop, Bps, ContractSpec, EpochMs, EpochSecs, ExitTriggerKind, FeeRates, MarginMetrics,
    NotionalMicros, OrderId, OrderIntent, OrderSide, PriceMicros, QtyCenti, RiskParameters,
    SizedOrder, SubaccountId, TenantId, Ticker, TimeInForce, TriggerId, VenueId,
    stop_clears_liquidation, stop_direction_valid, tp_direction_valid,
};

// Complete perpetual order lifecycle across live Kalshi and paper venues.
enum MarginOrderState {
    Draft {
        client_order_id: String,
        ticker: Ticker,
        subaccount: SubaccountId,
        qty_centi: QtyCenti,
        price_micros: PriceMicros,
    }
        -> RiskChecked on RiskApproved
        -> Rejected on RiskDenied,

    RiskChecked {
        client_order_id: String,
        ticker: Ticker,
        subaccount: SubaccountId,
        qty_centi: QtyCenti,
        price_micros: PriceMicros,
        stop_micros: PriceMicros,
        take_profit_micros: PriceMicros,
        est_liq_micros: PriceMicros,
        liq_buffer_bps: Bps,
        notional_micros: NotionalMicros,
        notional_cap_micros: NotionalMicros,
        side: OrderSide,
        tif: TimeInForce,
        expiration_ts_secs: EpochSecs,
        is_reduce_only: bool,
        reduce_only_requires_ioc: bool,
        is_post_only: bool,
    }
        -> Submitting on DispatchOrder
        -> Rejected on PreSubmitCancelled,

    Submitting {
        client_order_id: String,
        qty_centi: QtyCenti,
        sent_at_ms: EpochMs,
    }
        -> Working on ExchangeAck
        -> Filled on ImmediateFill
        -> Cancelled on IocExpiredEmpty
        -> Rejected on ExchangeReject
        -> Unknown on AckTimeout,

    Working {
        order_id: OrderId,
        qty_centi: QtyCenti,
        filled_centi: QtyCenti,
        remaining_centi: QtyCenti,
        price_micros: PriceMicros,
    }
        -> Working on PartialFill
        -> Working on OrderAmended
        -> Working on OrderDecreased
        -> Filled on FinalFill
        -> Cancelling on RequestCancel
        -> Cancelled on ExchangeCancel,

    Cancelling {
        order_id: OrderId,
        qty_centi: QtyCenti,
        filled_centi: QtyCenti,
        remaining_centi: QtyCenti,
        price_micros: PriceMicros,
    }
        -> Cancelling on PartialFill
        -> Working on CancelRejected
        -> Cancelled on CancelAck
        -> Filled on FinalFill,

    Unknown {
        client_order_id: String,
        sent_at_ms: EpochMs,
    }
        -> Working on ReconciledWorking
        -> Filled on ReconciledFilled
        -> Cancelled on ReconciledCancelled
        -> Rejected on ReconciledNotFound,

    Filled {
        order_id: OrderId,
        total_filled_centi: QtyCenti,
        avg_price_micros: PriceMicros,
    } -> !,

    Cancelled {
        filled_centi: QtyCenti,
        reason: String,
    } -> !,

    Rejected {
        reason: String,
    } -> !,
}

invariant MarginOrderState {
    Draft {
        qty_centi > 0;
        price_micros > 0;
    }

    RiskChecked {
        qty_centi > 0;
        price_micros > 0;
        notional_micros > 0;
        notional_micros <= notional_cap_micros;
        !(is_reduce_only && reduce_only_requires_ioc) || tif == TimeInForce::Ioc || tif == TimeInForce::Fok;
        !is_post_only || (!is_reduce_only && (tif == TimeInForce::Gtc || tif == TimeInForce::Gtd));
        tif != TimeInForce::Gtd || expiration_ts_secs > 0;
        stop_direction_valid(side, price_micros, stop_micros);
        tp_direction_valid(side, price_micros, take_profit_micros);
        stop_clears_liquidation(side, stop_micros, est_liq_micros, liq_buffer_bps);
    }

    Submitting {
        qty_centi > 0;
    }

    Working {
        qty_centi > 0;
        filled_centi >= 0;
        remaining_centi > 0;
        filled_centi + remaining_centi == qty_centi;
        price_micros > 0;
    }

    Cancelling {
        qty_centi > 0;
        filled_centi >= 0;
        remaining_centi > 0;
        filled_centi + remaining_centi == qty_centi;
        price_micros > 0;
    }

    Working -> Working on PartialFill {
        next.filled_centi > prev.filled_centi;
        next.remaining_centi < prev.remaining_centi;
        next.qty_centi == prev.qty_centi;
    }

    Working -> Working on OrderAmended {
        next.filled_centi == prev.filled_centi;
    }

    Working -> Working on OrderDecreased {
        next.qty_centi < prev.qty_centi;
        next.remaining_centi < prev.remaining_centi;
        next.filled_centi == prev.filled_centi;
    }

    Cancelling -> Cancelling on PartialFill {
        next.filled_centi > prev.filled_centi;
        next.remaining_centi < prev.remaining_centi;
        next.qty_centi == prev.qty_centi;
    }

    Filled {
        total_filled_centi > 0;
        avg_price_micros > 0;
    }
}

// Kalshi Exit Trigger (`Bracket` TP/SL or `Trailing` watermark stop) + IOC Re-Chaser.
// Because exchange triggers emit reduce-only IOC limits, any partial fill or miss enters
// `ChasingFlat` with stepped slippage up to `max_steps`, escalating to `ManualIntervention`.
enum ExitTriggerState {
    PendingOnEntry {
        trigger_id: TriggerId,
        anchor_order_id: OrderId,
        client_trigger_id: String,
        kind: ExitTriggerKind,
        target_qty_centi: QtyCenti,
    }
        -> Armed on EntryFilled
        -> Canceled on EntryNotFilled,

    Armed {
        trigger_id: TriggerId,
        kind: ExitTriggerKind,
        target_qty_centi: QtyCenti,
        stop_micros: PriceMicros,
        take_profit_micros: PriceMicros,
        trail_amount_micros: PriceMicros,
        trail_bps: Bps,
        est_liq_micros: PriceMicros,
        liq_buffer_bps: Bps,
        side: OrderSide,
    }
        -> Armed on TriggerUpdated
        -> TriggerFired on ExchangeTriggerFired
        -> Canceled on TriggerCanceled,

    TriggerFired {
        trigger_id: TriggerId,
        triggered_order_id: OrderId,
        target_qty_centi: QtyCenti,
        filled_centi: QtyCenti,
        remaining_centi: QtyCenti,
    }
        -> Filled on TriggerFilledAll when remaining_centi == 0
        -> ChasingFlat on IocPartialOrMiss when remaining_centi > 0
        -> Failed on TriggerOrderRejected,

    ChasingFlat {
        trigger_id: TriggerId,
        remaining_centi: QtyCenti,
        chase_step: u8,
        max_steps: u8,
        last_chase_price_micros: PriceMicros,
    }
        -> ChasingFlat on ChasePartialFill when remaining_centi > 0 && chase_step < max_steps
        -> Filled on ChaseCompleted
        -> ManualIntervention on ChaseExhausted when chase_step >= max_steps
        -> ManualIntervention on ChaseRejected,

    ManualIntervention {
        trigger_id: TriggerId,
        remaining_centi: QtyCenti,
        reason: String,
    }
        -> Filled on OperatorFlattened,

    Filled {
        trigger_id: TriggerId,
        total_closed_centi: QtyCenti,
    } -> !,

    Canceled {
        trigger_id: TriggerId,
        reason: String,
    } -> !,

    Failed {
        trigger_id: TriggerId,
        reason: String,
    } -> !,
}

invariant ExitTriggerState {
    PendingOnEntry {
        kind == ExitTriggerKind::Bracket;
        target_qty_centi >= 0;
    }

    Armed {
        target_qty_centi > 0;
        kind != ExitTriggerKind::Bracket || stop_micros > 0 || take_profit_micros > 0;
        kind != ExitTriggerKind::Bracket || (trail_amount_micros == 0 && trail_bps == 0);
        kind != ExitTriggerKind::Trailing
            || (trail_amount_micros > 0 && trail_bps == 0)
            || (trail_amount_micros == 0 && trail_bps >= 1 && trail_bps <= 9999);
        kind != ExitTriggerKind::Trailing || (stop_micros == 0 && take_profit_micros == 0);
        !(stop_micros > 0 && take_profit_micros > 0)
            || (side == OrderSide::Long && take_profit_micros > stop_micros)
            || (side == OrderSide::Short && take_profit_micros < stop_micros);
        stop_clears_liquidation(side, stop_micros, est_liq_micros, liq_buffer_bps);
    }

    TriggerFired {
        target_qty_centi > 0;
        filled_centi >= 0;
        remaining_centi >= 0;
        filled_centi + remaining_centi == target_qty_centi;
    }

    ChasingFlat {
        remaining_centi > 0;
        max_steps > 0;
        chase_step <= max_steps;
        last_chase_price_micros > 0;
    }

    ChasingFlat -> ChasingFlat {
        next.remaining_centi <= prev.remaining_centi;
        next.chase_step > prev.chase_step;
    }

    ManualIntervention {
        remaining_centi > 0;
    }

    Filled {
        total_closed_centi > 0;
    }
}

// Anchored entry + exit-trigger coordinator (exhaustively verified by `specc verify`).
// Proves an anchored bracket/trailing exit trigger can NEVER arm, fire, or chase before entry fills.
system BracketExecution {
    entry: MarginOrderState,
    exit_trigger: ExitTriggerState,

    atomic ApproveEntry {
        entry: Draft -> RiskChecked on RiskApproved;
    }

    atomic RejectEntryRisk {
        entry: Draft -> Rejected on RiskDenied;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic DispatchEntry {
        entry: RiskChecked -> Submitting on DispatchOrder;
    }

    atomic CancelEntryPreSubmit {
        entry: RiskChecked -> Rejected on PreSubmitCancelled;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic AckEntryWorking {
        entry: Submitting -> Working on ExchangeAck;
    }

    atomic ImmediateFillArmsExit {
        entry: Submitting -> Filled on ImmediateFill;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic EntryIocExpiredCancelsExit {
        entry: Submitting -> Cancelled on IocExpiredEmpty;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic EntryFailedCancelsExit {
        entry: Submitting -> Rejected on ExchangeReject;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic EntryAckTimeout {
        entry: Submitting -> Unknown on AckTimeout;
    }

    atomic ReconcileEntryWorking {
        entry: Unknown -> Working on ReconciledWorking;
    }

    atomic ReconcileEntryFilledArmsExit {
        entry: Unknown -> Filled on ReconciledFilled;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic ReconcileEntryCancelledCancelsExit {
        entry: Unknown -> Cancelled on ReconciledCancelled;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic ReconcileEntryNotFoundCancelsExit {
        entry: Unknown -> Rejected on ReconciledNotFound;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic PartialFillArmsExit {
        entry: Working -> Working on PartialFill;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic PartialFillEntry {
        entry: Working -> Working on PartialFill;
    }

    atomic CancelPendingExit {
        require entry is Working;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic AmendEntry {
        entry: Working -> Working on OrderAmended;
    }

    atomic DecreaseEntry {
        entry: Working -> Working on OrderDecreased;
    }

    atomic FinalFillArmsExit {
        entry: Working -> Filled on FinalFill;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic FinalFillAfterPartialArm {
        require !(exit_trigger is PendingOnEntry);
        entry: Working -> Filled on FinalFill;
    }

    atomic RequestCancelEntry {
        entry: Working -> Cancelling on RequestCancel;
    }

    atomic EntryCancelledCancelsExit {
        require exit_trigger is PendingOnEntry;
        entry: Working -> Cancelled on ExchangeCancel;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic EntryCancelledAfterPartialFill {
        require exit_trigger is Armed
            || exit_trigger is TriggerFired
            || exit_trigger is ChasingFlat
            || exit_trigger is ManualIntervention
            || exit_trigger is Filled
            || exit_trigger is Canceled
            || exit_trigger is Failed;
        entry: Working -> Cancelled on ExchangeCancel;
    }

    atomic PartialFillCancellingArmsExit {
        entry: Cancelling -> Cancelling on PartialFill;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic PartialFillCancellingEntry {
        entry: Cancelling -> Cancelling on PartialFill;
    }

    atomic CancelEntryRejected {
        entry: Cancelling -> Working on CancelRejected;
    }

    atomic CancelEntryAckCancelsExit {
        require exit_trigger is PendingOnEntry;
        entry: Cancelling -> Cancelled on CancelAck;
        exit_trigger: PendingOnEntry -> Canceled on EntryNotFilled;
    }

    atomic CancelAckAfterPartialFill {
        require exit_trigger is Armed
            || exit_trigger is TriggerFired
            || exit_trigger is ChasingFlat
            || exit_trigger is ManualIntervention
            || exit_trigger is Filled
            || exit_trigger is Canceled
            || exit_trigger is Failed;
        entry: Cancelling -> Cancelled on CancelAck;
    }

    atomic CancelRaceFinalFillArmsExit {
        entry: Cancelling -> Filled on FinalFill;
        exit_trigger: PendingOnEntry -> Armed on EntryFilled;
    }

    atomic CancelRaceFinalFillAfterPartialArm {
        require !(exit_trigger is PendingOnEntry);
        entry: Cancelling -> Filled on FinalFill;
    }

    atomic UpdateArmedExit {
        require entry is Working || entry is Cancelling || entry is Filled || entry is Cancelled;
        exit_trigger: Armed -> Armed on TriggerUpdated;
    }

    atomic CancelArmedExit {
        require entry is Working || entry is Cancelling || entry is Filled || entry is Cancelled;
        exit_trigger: Armed -> Canceled on TriggerCanceled;
    }

    atomic FireArmedExit {
        require entry is Working || entry is Cancelling || entry is Filled || entry is Cancelled;
        exit_trigger: Armed -> TriggerFired on ExchangeTriggerFired;
    }

    atomic ExitFilledDirectly {
        exit_trigger: TriggerFired -> Filled on TriggerFilledAll;
    }

    atomic ExitEnterChase {
        exit_trigger: TriggerFired -> ChasingFlat on IocPartialOrMiss;
    }

    atomic ExitTriggerRejected {
        exit_trigger: TriggerFired -> Failed on TriggerOrderRejected;
    }

    atomic ExitChasePartialFill {
        exit_trigger: ChasingFlat -> ChasingFlat on ChasePartialFill;
    }

    atomic ExitChaseComplete {
        exit_trigger: ChasingFlat -> Filled on ChaseCompleted;
    }

    atomic ExitChaseExhausted {
        exit_trigger: ChasingFlat -> ManualIntervention on ChaseExhausted;
    }

    atomic ExitChaseRejected {
        exit_trigger: ChasingFlat -> ManualIntervention on ChaseRejected;
    }

    atomic OperatorFlattenManual {
        exit_trigger: ManualIntervention -> Filled on OperatorFlattened;
    }
}

invariant BracketExecution {
    !((entry is Draft || entry is RiskChecked || entry is Submitting || entry is Unknown || entry is Rejected)
        && (exit_trigger is Armed
            || exit_trigger is TriggerFired
            || exit_trigger is ChasingFlat
            || exit_trigger is ManualIntervention
            || exit_trigger is Filled
            || exit_trigger is Failed));
}

// --- Pure Kalshi Pro Pre-Trade Sizing & Async Execution Holes ---

fn size_and_preview_order(
    intent: OrderIntent,
    spec: ContractSpec,
    risk_params: RiskParameters,
    fees: FeeRates,
    account_metrics: MarginMetrics,
    top: BookTop,
    now_secs: EpochSecs,
    market_notional_used_micros: NotionalMicros,
) -> Result<SizedOrder, String> implement;

fn compute_bounded_market_limit(
    side: OrderSide,
    best_bid_micros: PriceMicros,
    best_ask_micros: PriceMicros,
    tick_size_micros: PriceMicros,
    max_slippage_bps: Bps,
) -> Result<PriceMicros, String> implement;

fn compute_ioc_chase_price(
    side: OrderSide,
    best_bid_micros: PriceMicros,
    best_ask_micros: PriceMicros,
    tick_size_micros: PriceMicros,
    chase_step: u8,
    step_slippage_bps: Bps,
) -> Result<PriceMicros, String> implement;

async effect venue_submit_order(
    venue_id: VenueId,
    tenant_id: TenantId,
    order: SizedOrder,
    signed_headers_json: String,
) -> Result<OrderId, String> implement;

async effect venue_amend_order(
    venue_id: VenueId,
    tenant_id: TenantId,
    order_id: OrderId,
    ticker: Ticker,
    side: OrderSide,
    subaccount: SubaccountId,
    new_price_micros: PriceMicros,
    new_count_centi: QtyCenti,
    expiration_ts_secs: EpochSecs,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect venue_decrease_order(
    venue_id: VenueId,
    tenant_id: TenantId,
    order_id: OrderId,
    subaccount: SubaccountId,
    reduce_by_centi: QtyCenti,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect venue_cancel_order(
    venue_id: VenueId,
    tenant_id: TenantId,
    order_id: OrderId,
    subaccount: SubaccountId,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect venue_cancel_all_orders(
    venue_id: VenueId,
    tenant_id: TenantId,
    subaccount: SubaccountId,
    signed_headers_json: String,
) -> Result<u32, String> implement;

async effect venue_set_exit_trigger(
    venue_id: VenueId,
    tenant_id: TenantId,
    ticker: Ticker,
    subaccount: SubaccountId,
    payload_json: String,
    signed_headers_json: String,
) -> Result<TriggerId, String> implement;

async effect venue_update_exit_trigger(
    venue_id: VenueId,
    tenant_id: TenantId,
    ticker: Ticker,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    is_isolated: bool,
    trigger_id: TriggerId,
    payload_json: String,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect venue_delete_exit_trigger(
    venue_id: VenueId,
    tenant_id: TenantId,
    ticker: Ticker,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    is_isolated: bool,
    trigger_id: TriggerId,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect venue_fetch_exit_triggers(
    venue_id: VenueId,
    tenant_id: TenantId,
    signed_headers_json: String,
) -> Result<String, String> implement;
