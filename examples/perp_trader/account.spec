// examples/perp_trader/account.spec — Multi-tenant zero-custody Axum relay, dual-WS bridge,
// per-tenant kill switch, 4-leg REST reconciliation barrier, subaccount transfers,
// Kalshi cross/isolated bracket invariants, tamper-evident audit outbox, and I/O holes.

use std::net::Connection;
use std::ops::GracefulShutdown;
use std::resilience::{Bulkhead, CircuitBreaker, Retrying, TokenBucket};
use std::sync::{Idempotency, Outbox};
use self::execution::{ExitTriggerState, MarginOrderState};
use self::types::{
    AuditEvent, EpochMs, NotionalMicros, OrderId, PriceMicros, QtyCenti, SubaccountId, TenantId,
    Ticker, TriggerId, VenueId,
};
use self::venues::{ExchangeGate, MarketFeedBundle};

// Client-signed Ed25519 session auth status (relay never holds raw private keys).
enum AuthState {
    Unauthenticated
        -> Verifying on BeginVerify,

    Verifying
        -> Authenticated on MarginEnabledOk
        -> Unauthenticated on VerifyFailed,

    Authenticated
        -> Unauthenticated on LockSession
        -> Expired on KeyExpired
        -> Revoked on RevokeKey,

    Expired
        -> Verifying on BeginVerify
        -> Revoked on RevokeKey,

    Revoked -> !,
}

// Low-latency private user WS (`fill` / `user_orders`, unsequenced => requires REST reconcile).
enum UserStreamState {
    Disconnected
        -> Connecting on ConnectUserWs
        -> Closed on CloseUserWs,

    Connecting
        -> Live on UserWsHandshakeOk
        -> Reconnecting on UserWsHandshakeErr
        -> Disconnected on DisconnectUserWs
        -> Closed on CloseUserWs,

    Live { last_heartbeat_ms: EpochMs }
        -> Live on HeartbeatOk
        -> Stale on HeartbeatTimeout
        -> Reconnecting on UserWsDropped
        -> Disconnected on DisconnectUserWs
        -> Closed on CloseUserWs,

    Stale { last_heartbeat_ms: EpochMs }
        -> Live on HeartbeatOk
        -> Reconnecting on ForceReconnect
        -> Disconnected on DisconnectUserWs
        -> Closed on CloseUserWs,

    Reconnecting { attempt: u8 }
        -> Connecting on RetryUserWs when attempt < 5
        -> Closed on RetryUserWs when attempt >= 5
        -> Disconnected on DisconnectUserWs
        -> Closed on CloseUserWs,

    Closed -> !,
}

// Per-browser WS relay bridge lifecycle (makes private WS degradation explicit).
enum RelayBridgeState {
    Init
        -> PublicPolling on StartPublicBridge
        -> DualWsLive on StartDualAuthBridge
        -> MarketOnlyLive on StartMarketOnlyAuthBridge
        -> Closed on CloseBridge,

    PublicPolling
        -> DualWsLive on UpgradeToDualAuth
        -> MarketOnlyLive on UpgradeToMarketOnly
        -> Closed on CloseBridge,

    DualWsLive
        -> UserWsDegraded on UserSocketDropped
        -> PublicPolling on DowngradeToPublic
        -> Closed on CloseBridge,

    MarketOnlyLive
        -> DualWsLive on UpgradeToDualAuth
        -> PublicPolling on DowngradeToPublic
        -> Closed on CloseBridge,

    UserWsDegraded
        -> DualWsLive on UserSocketRecovered
        -> PublicPolling on DowngradeToPublic
        -> Closed on CloseBridge,

    Closed -> !,
}

// Per-tenant daily drawdown / emergency kill-switch.
enum KillSwitch {
    Armed
        -> Tripped on ManualTrip
        -> Tripped on DailyLossBreached
        -> Tripped on ReconcileAnomaly,

    Tripped { reason: String }
        -> Armed on OperatorReset,
}

// 4-leg REST reconciliation barrier: `balance?compute_available_balance=true`,
// `positions`, `risk`, and `orders` MUST all succeed before marking `Converged`.
enum ReconcileCycle {
    Idle
        -> Fetching on BeginCycle,

    Fetching {
        balance_ok: bool,
        positions_ok: bool,
        risk_ok: bool,
        orders_ok: bool,
    }
        -> Fetching on LegCompleted
        -> Converged on CommitSnapshot when balance_ok && positions_ok && risk_ok && orders_ok
        -> PartialFailure on LegFailed,

    PartialFailure { reason: String }
        -> Fetching on RetryCycle
        -> Idle on AbortCycle,

    Converged { synced_at_ms: EpochMs, drift_count: u64 }
        -> Idle on ResetCycle,
}

invariant ReconcileCycle {
    Converged {
        synced_at_ms > 0;
    }
}

// Deterministic per-tenant ledger reconciliation state.
enum ReconcileState {
    Bootstrapping
        -> Synced on InitialSnapshotOk,

    Synced { last_sync_ms: EpochMs }
        -> Synced on PeriodicSyncOk
        -> Drifted on PositionDriftDetected
        -> Reconciling on ReconnectResync,

    Drifted { exchange_pos_centi: QtyCenti, local_pos_centi: QtyCenti }
        -> Reconciling on StartReconcile,

    Reconciling
        -> Synced on ReconcileSucceeded,

    ManualReview { reason: String }
        -> Synced on OperatorResolved,

    * -> ManualReview on UnrecoverableAnomaly,
}

invariant ReconcileState {
    Synced {
        last_sync_ms > 0;
    }

    Synced -> Synced {
        next.last_sync_ms >= prev.last_sync_ms;
    }
}

type RestResilienceGates {
    rate: TokenBucket,
    bulkhead: Bulkhead,
    breaker: CircuitBreaker,
}

// Coordinated zero-custody relay session & dual-WS gate (verified by `specc verify`).
system RelaySessionGate {
    tenant_id: TenantId,
    venue_id: VenueId,
    auth: AuthState = Unauthenticated,
    market_ws: Connection = Disconnected,
    user_ws: UserStreamState = Disconnected,
    bridge: RelayBridgeState = Init,
    resilience: RestResilienceGates,

    atomic StartPublicBridge {
        bridge: Init -> PublicPolling on StartPublicBridge;
    }

    atomic ConnectPublicMarketWs {
        require auth == Unauthenticated;
        market_ws: Disconnected -> Connecting on Connect;
    }

    atomic OpenPublicMarketOnlyFromInit {
        require auth == Unauthenticated;
        market_ws: Connecting -> Connected on ConnectedOk;
        bridge: Init -> MarketOnlyLive on StartMarketOnlyAuthBridge;
    }

    atomic UpgradePublicToMarketOnlyUnauth {
        require auth == Unauthenticated;
        market_ws: Connecting -> Connected on ConnectedOk;
        bridge: PublicPolling -> MarketOnlyLive on UpgradeToMarketOnly;
    }

    atomic MarketWsConnectFailed {
        market_ws: Connecting -> Reconnecting on ConnectFailed;
    }

    atomic RetryMarketWs {
        require auth != Revoked;
        market_ws: Reconnecting -> Connecting on Retry;
    }

    atomic MarketWsDroppedFromDual {
        require bridge == DualWsLive || bridge == UserWsDegraded;
        market_ws: Connected -> Reconnecting on Dropped;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: * -> PublicPolling on DowngradeToPublic;
    }

    atomic MarketWsDroppedFromMarketOnly {
        require bridge == MarketOnlyLive;
        require user_ws == Disconnected;
        market_ws: Connected -> Reconnecting on Dropped;
        bridge: MarketOnlyLive -> PublicPolling on DowngradeToPublic;
    }

    atomic MarketWsDroppedFromMarketOnlyWithUser {
        require bridge == MarketOnlyLive;
        require user_ws != Disconnected && user_ws != Closed;
        market_ws: Connected -> Reconnecting on Dropped;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: MarketOnlyLive -> PublicPolling on DowngradeToPublic;
    }

    atomic MarketWsDroppedWhileNotLiveBridge {
        require bridge == Init || bridge == PublicPolling;
        market_ws: Connected -> Reconnecting on Dropped;
    }

    atomic BeginAuthVerify {
        auth: Unauthenticated -> Verifying on BeginVerify;
    }

    atomic ReverifyExpiredAuth {
        auth: Expired -> Verifying on BeginVerify;
    }

    atomic AuthSucceededOpenMarket {
        auth: Verifying -> Authenticated on MarginEnabledOk;
        market_ws: Disconnected -> Connecting on Connect;
    }

    atomic AuthSucceededReuseMarket {
        require market_ws is Connected;
        auth: Verifying -> Authenticated on MarginEnabledOk;
        user_ws: Disconnected -> Connecting on ConnectUserWs;
    }

    atomic AuthFailed {
        auth: Verifying -> Unauthenticated on VerifyFailed;
    }

    atomic MarketConnectedOpenUser {
        require auth == Authenticated;
        market_ws: Connecting -> Connected on ConnectedOk;
        user_ws: Disconnected -> Connecting on ConnectUserWs;
    }

    atomic UserConnectedDualBridge {
        require auth == Authenticated;
        require market_ws is Connected;
        user_ws: Connecting -> Live on UserWsHandshakeOk;
        bridge: Init -> DualWsLive on StartDualAuthBridge;
    }

    atomic UpgradePublicToDualBridge {
        require auth == Authenticated;
        require market_ws is Connected;
        user_ws: Connecting -> Live on UserWsHandshakeOk;
        bridge: PublicPolling -> DualWsLive on UpgradeToDualAuth;
    }

    atomic UpgradeMarketOnlyToDualBridge {
        require auth == Authenticated;
        require market_ws is Connected;
        user_ws: Connecting -> Live on UserWsHandshakeOk;
        bridge: MarketOnlyLive -> DualWsLive on UpgradeToDualAuth;
    }

    atomic OpenMarketOnlyBridge {
        require auth == Authenticated;
        require market_ws is Connected;
        bridge: Init -> MarketOnlyLive on StartMarketOnlyAuthBridge;
    }

    atomic UpgradePublicToMarketOnlyBridge {
        require auth == Authenticated;
        require market_ws is Connected;
        bridge: PublicPolling -> MarketOnlyLive on UpgradeToMarketOnly;
    }

    atomic UserWsHandshakeFailed {
        user_ws: Connecting -> Reconnecting on UserWsHandshakeErr;
    }

    atomic RetryUserWsBeforeDual {
        require auth == Authenticated;
        require bridge == Init || bridge == PublicPolling || bridge == MarketOnlyLive;
        user_ws: Reconnecting -> Connecting on RetryUserWs;
    }

    atomic UserWsStale {
        user_ws: Live -> Stale on HeartbeatTimeout;
    }

    atomic RecoverStale {
        require auth == Authenticated;
        user_ws: Stale -> Live on HeartbeatOk;
    }

    atomic ForceReconnectStaleUserWs {
        require bridge == DualWsLive;
        user_ws: Stale -> Reconnecting on ForceReconnect;
        bridge: DualWsLive -> UserWsDegraded on UserSocketDropped;
    }

    atomic UserStreamDroppedDegradeBridge {
        user_ws: Live -> Reconnecting on UserWsDropped;
        bridge: DualWsLive -> UserWsDegraded on UserSocketDropped;
    }

    atomic RetryDegradedUserStream {
        require auth == Authenticated;
        require bridge == UserWsDegraded;
        user_ws: Reconnecting -> Connecting on RetryUserWs;
    }

    atomic RecoverDegradedUserStream {
        require auth == Authenticated;
        require market_ws is Connected;
        user_ws: Connecting -> Live on UserWsHandshakeOk;
        bridge: UserWsDegraded -> DualWsLive on UserSocketRecovered;
    }

    atomic CloseRelayBridge {
        require bridge != Closed;
        market_ws: * -> Closed on Close;
        user_ws: * -> Closed on CloseUserWs;
        bridge: * -> Closed on CloseBridge;
    }

    atomic LockVaultToPublic {
        require bridge != Init;
        auth: Authenticated -> Unauthenticated on LockSession;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: * -> PublicPolling on DowngradeToPublic;
    }

    atomic LockVaultFromInit {
        require bridge == Init;
        auth: Authenticated -> Unauthenticated on LockSession;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: Init -> PublicPolling on StartPublicBridge;
    }

    atomic ExpireAuthSession {
        require bridge != Init;
        auth: Authenticated -> Expired on KeyExpired;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: * -> PublicPolling on DowngradeToPublic;
    }

    atomic ExpireAuthFromInit {
        require bridge == Init;
        auth: Authenticated -> Expired on KeyExpired;
        user_ws: * -> Disconnected on DisconnectUserWs;
        bridge: Init -> PublicPolling on StartPublicBridge;
    }

    atomic RevokeAndCloseAll {
        auth: Authenticated -> Revoked on RevokeKey;
        market_ws: * -> Closed on Close;
        user_ws: * -> Closed on CloseUserWs;
        bridge: * -> Closed on CloseBridge;
    }

    atomic RevokeExpiredAndCloseAll {
        auth: Expired -> Revoked on RevokeKey;
        market_ws: * -> Closed on Close;
        user_ws: * -> Closed on CloseUserWs;
        bridge: * -> Closed on CloseBridge;
    }
}

invariant RelaySessionGate {
    // Private user WS can NEVER be Live unless Authenticated.
    !(auth != Authenticated && user_ws is Live);

    // Dual-WS bridge is NEVER active without Authenticated session and Connected market WS.
    !(bridge == DualWsLive && auth != Authenticated);
    !(bridge == DualWsLive && !(market_ws is Connected));
    !(bridge == MarketOnlyLive && !(market_ws is Connected));

    // A revoked session retains zero open sockets or bridges.
    !(auth == Revoked && market_ws is Connected);
    !(auth == Revoked && user_ws is Live);
    !(auth == Revoked && bridge != Closed);
}

// Per-(subaccount, ticker) position book inside a tenant account.
type TenantPositionBook {
    subaccount: SubaccountId,
    ticker: Ticker,
    is_isolated: bool,
    signed_position_centi: QtyCenti,
    abs_position_centi: QtyCenti,
    entry_price_micros: PriceMicros,
    est_liq_price_micros: PriceMicros,
    has_resting_close: bool,
    active_bracket_count: u8,
    protected_qty_centi: QtyCenti,
    reconcile: ReconcileState,
}

// Isolated single-tenant execution, reconciliation & audit runtime (verified by `specc verify`).
system TenantAccount {
    tenant_id: TenantId,
    venue_id: VenueId,
    user_stream: UserStreamState = Disconnected,
    kill_switch: KillSwitch = Armed,
    reconcile: ReconcileState = Bootstrapping,
    reconcile_cycle: ReconcileCycle = Idle,
    reconcile_retry: Retrying<String, EpochMs> = Idle,
    daily_pnl_micros: NotionalMicros,
    max_daily_loss_micros: NotionalMicros,
    notional_usage_micros: NotionalMicros,
    effective_notional_limit_micros: NotionalMicros,
    open_risk_increasing_order_count: u64,
    positions: Map<String, TenantPositionBook>,
    orders: Map<OrderId, MarginOrderState>,
    triggers: Map<TriggerId, ExitTriggerState>,
    order_dedup: Map<String, Idempotency<OrderId>>,
    fill_dedup: Map<String, Idempotency<String>>,
    audit_outbox: Map<u64, Outbox<AuditEvent>>,

    atomic ConnectUserStream {
        user_stream: Disconnected -> Connecting on ConnectUserWs;
    }

    atomic ActivateUserStream {
        user_stream: Connecting -> Live on UserWsHandshakeOk;
    }

    atomic UserWsHandshakeFailed {
        user_stream: Connecting -> Reconnecting on UserWsHandshakeErr;
    }

    atomic UserStreamStale {
        user_stream: Live -> Stale on HeartbeatTimeout;
    }

    atomic RecoverStaleUserStream {
        user_stream: Stale -> Live on HeartbeatOk;
    }

    atomic ForceReconnectStale {
        user_stream: Stale -> Reconnecting on ForceReconnect;
    }

    atomic DropStreamForcesReconcile {
        user_stream: Live -> Reconnecting on UserWsDropped;
        reconcile: Synced -> Reconciling on ReconnectResync;
    }

    atomic DropStreamWhileNotSynced {
        require !(reconcile is Synced);
        user_stream: Live -> Reconnecting on UserWsDropped;
    }

    atomic RetryUserStream {
        user_stream: Reconnecting -> Connecting on RetryUserWs;
    }

    atomic DisconnectUserStream {
        user_stream: * -> Disconnected on DisconnectUserWs;
    }

    atomic CloseUserStream {
        user_stream: * -> Closed on CloseUserWs;
    }

    atomic StartReconcileFetch {
        reconcile_cycle: Idle -> Fetching on BeginCycle;
    }

    atomic CommitInitialReconcile {
        reconcile_cycle: Fetching -> Converged on CommitSnapshot;
        reconcile: Bootstrapping -> Synced on InitialSnapshotOk;
    }

    atomic CommitPeriodicReconcile {
        reconcile_cycle: Fetching -> Converged on CommitSnapshot;
        reconcile: Synced -> Synced on PeriodicSyncOk;
    }

    atomic CommitDriftReconcile {
        reconcile_cycle: Fetching -> Converged on CommitSnapshot;
        reconcile: Reconciling -> Synced on ReconcileSucceeded;
    }

    atomic AbortPartialReconcile {
        reconcile_cycle: Fetching -> PartialFailure on LegFailed;
    }

    atomic ResetConvergedCycle {
        reconcile_cycle: Converged -> Idle on ResetCycle;
    }

    atomic ResetFailedCycle {
        reconcile_cycle: PartialFailure -> Idle on AbortCycle;
    }

    atomic StartRetryAttempt {
        reconcile_retry: Idle -> InFlight on Start;
    }

    atomic CompleteRetryAttempt {
        reconcile_retry: InFlight -> Succeeded on Ok;
    }

    atomic ScheduleRetryBackoff {
        reconcile_retry: InFlight -> Waiting on TransientErr;
    }

    atomic ResumeRetryAttempt {
        reconcile_retry: Waiting -> InFlight on RetryDue;
    }

    atomic EscalateDeadLetterReconcile {
        reconcile_retry: InFlight -> DeadLetter on TransientErr;
        reconcile: * -> ManualReview on UnrecoverableAnomaly;
    }

    atomic ReplayDeadLetter {
        reconcile_retry: DeadLetter -> InFlight on ManualReplay;
    }

    atomic MarkPositionDrift {
        reconcile: Synced -> Drifted on PositionDriftDetected;
    }

    atomic BeginDriftRepair {
        reconcile: Drifted -> Reconciling on StartReconcile;
    }

    atomic ResolveManualReview {
        reconcile: ManualReview -> Synced on OperatorResolved;
    }

    atomic TripKillSwitchManual {
        kill_switch: Armed -> Tripped on ManualTrip;
    }

    atomic TripKillSwitchDailyLoss {
        kill_switch: Armed -> Tripped on DailyLossBreached;
    }

    atomic TripKillSwitchAnomaly {
        kill_switch: Armed -> Tripped on ReconcileAnomaly;
    }

    atomic ResetKillSwitch {
        kill_switch: Tripped -> Armed on OperatorReset;
    }
}

invariant TenantAccount {
    notional_usage_micros <= effective_notional_limit_micros;
    !(kill_switch is Tripped && open_risk_increasing_order_count > 0);
    !(reconcile == Bootstrapping && reconcile_cycle is Converged);

    // Kalshi cross-margin cap (<= 20 brackets) & isolated-margin resting-close exclusion.
    forall p in positions { p.active_bracket_count <= 20 };
    forall p in positions { !p.is_isolated || !(p.has_resting_close && p.active_bracket_count > 0) };
    forall p in positions { p.protected_qty_centi <= p.abs_position_centi };
}

// Top-level multi-tenant platform (shared public feeds + strictly isolated tenant accounts).
system PerpTraderPlatform {
    lifecycle: GracefulShutdown = Starting,
    primary_exchange_gate: ExchangeGate = Closed,
    exchange_gates: Map<VenueId, ExchangeGate>,
    markets: Map<String, MarketFeedBundle>,
    tenants: Map<String, TenantAccount>,
    audit_flush: Map<u64, Retrying<AuditEvent, u64>>,

    atomic BootPlatform {
        lifecycle: Starting -> Ready on StartupOk;
    }

    atomic BootPlatformFailed {
        lifecycle: Starting -> Stopped on StartupFailed;
    }

    atomic OpenExchange {
        require lifecycle == Ready;
        primary_exchange_gate: Closed -> TradingOpen on TradingActivated;
    }

    atomic PauseExchange {
        require lifecycle == Ready;
        primary_exchange_gate: TradingOpen -> Paused on TradingPaused;
    }

    atomic ResumeExchange {
        require lifecycle == Ready;
        primary_exchange_gate: Paused -> TradingOpen on TradingResumed;
    }

    atomic BeginDrain {
        lifecycle: Ready -> Draining on ShutdownSignal;
        primary_exchange_gate: * -> Closed on ExchangeDeactivated;
    }

    atomic CompleteDrain {
        lifecycle: Draining -> Stopped on Complete;
    }
}

invariant PerpTraderPlatform {
    !(lifecycle == Stopped && primary_exchange_gate == TradingOpen);
    !(lifecycle is Draining && primary_exchange_gate == TradingOpen);
    !(lifecycle == Stopped && count(g in exchange_gates where g is TradingOpen) > 0);
    forall t in tenants { t.notional_usage_micros <= t.effective_notional_limit_micros };
    forall t in tenants { !(t.kill_switch is Tripped && t.open_risk_increasing_order_count > 0) };
}

// --- Signing, Audit Storage, Subaccount Transfer & Reconcile Holes ---

fn build_kalshi_presign(timestamp_ms: EpochMs, method: String, path_no_query: String) -> String implement;
fn verify_ed25519_signature(public_key_b64: String, message: String, sig_b64: String) -> bool implement;

effect append_audit_event(event: AuditEvent) -> Result<u64, String> implement;
effect persist_tenant_snapshot(tenant_id: TenantId, snapshot_json: String) -> Result<(), String> implement;

async effect venue_verify_enabled(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<bool, String> implement;
async effect venue_fetch_balance(venue_id: VenueId, tenant_id: TenantId, subaccount: SubaccountId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_positions(venue_id: VenueId, tenant_id: TenantId, subaccount: SubaccountId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_risk(venue_id: VenueId, tenant_id: TenantId, subaccount: SubaccountId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_orders(venue_id: VenueId, tenant_id: TenantId, subaccount: SubaccountId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_fills(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_funding_payments(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_notional_risk_limit(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_corporate_action_payments(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_fetch_subaccounts(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<String, String> implement;
async effect venue_create_subaccount(venue_id: VenueId, tenant_id: TenantId, signed_headers_json: String) -> Result<SubaccountId, String> implement;
async effect venue_transfer_subaccount(
    venue_id: VenueId,
    tenant_id: TenantId,
    client_transfer_id: String,
    from_subaccount: SubaccountId,
    to_subaccount: SubaccountId,
    amount_cents: i64,
    signed_headers_json: String,
) -> Result<(), String> implement;
async effect venue_ws_connect_market(
    venue_id: VenueId,
    url: String,
    active_ticker: Ticker,
    signed_headers_json: String,
) -> Result<String, String> implement;
async effect venue_ws_connect_user(venue_id: VenueId, tenant_id: TenantId, url: String, signed_headers_json: String) -> Result<String, String> implement;
