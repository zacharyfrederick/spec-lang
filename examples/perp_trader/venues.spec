// examples/perp_trader/venues.spec — Multi-venue adapter registry (Kalshi, Coinbase SIM,
// Kraken SIM), exchange & market schedule/halt tradability gates (`409 market_inactive`
// guard), sequenced L2 orderbook sync, fee-tier/corporate-action feeds, and cross-venue compare.

use std::net::{StreamCursor, Subscription};
use std::sync::VersionedCache;
use self::types::{
    CandleBar, CanonicalSymbol, ContractSpec, CrossVenueQuote, EpochMs, ExchangeStatus, FeeRates,
    FundingRateSnapshot, NormalizedQuote, NotionalMicros, OrderBookSnapshot, RiskParameters,
    TapeTrade, TenantId, Ticker, VenueCapabilities, VenueId,
};

// Exchange-wide trading gate (mirrors `GET /margin/exchange/status` & WS `exchange_status`).
enum ExchangeGate {
    Closed
        -> ExchangeOnly on ExchangeActivated
        -> TradingOpen on TradingActivated,

    ExchangeOnly
        -> TradingOpen on TradingActivated
        -> Closed on ExchangeDeactivated,

    TradingOpen
        -> Paused on TradingPaused
        -> Closed on ExchangeDeactivated,

    Paused
        -> TradingOpen on TradingResumed
        -> Closed on ExchangeDeactivated,
}

// Per-market schedule & halt gate (`inactive | active | finalized`, `schedule.is_open`, `halt_sources`).
enum MarketSessionGate {
    Inactive
        -> ActiveOpen on MarketOpened
        -> ActiveClosed on MarketActivatedClosed
        -> Finalized on MarketFinalized,

    ActiveOpen
        -> ActiveClosed on SessionClosed
        -> Halted on MarketHalted
        -> Finalized on MarketFinalized,

    ActiveClosed
        -> ActiveOpen on SessionOpened
        -> Halted on MarketHalted
        -> Finalized on MarketFinalized,

    Halted
        -> ActiveOpen on HaltClearedOpen
        -> ActiveClosed on HaltClearedClosed
        -> Finalized on MarketFinalized,

    Finalized -> !,
}

enum OrderEntryPermission {
    Blocked   -> Permitted on GateOpened,
    Permitted -> Blocked   on GateClosed,
}

// Backend per-market sequenced L2 orderbook sync (`orderbook_delta` + `market_version` guard).
enum BookSyncState {
    Empty
        -> Snapshotting on RequestSnapshot,

    Snapshotting
        -> Synced on SnapshotApplied
        -> Empty on SnapshotFailed,

    Synced { last_seq: u64, market_version: i32, last_ts_ms: EpochMs }
        -> Synced on DeltaApplied
        -> Resyncing on SequenceGapDetected
        -> Resyncing on VersionChanged
        -> Resyncing on CrossedBookDetected,

    Resyncing { expected_seq: u64 }
        -> Synced on SnapshotApplied
        -> Empty on SnapshotFailed,
}

invariant BookSyncState {
    Synced {
        last_seq > 0;
        market_version >= 0;
    }

    Synced -> Synced {
        next.last_seq > prev.last_seq;
        next.market_version >= prev.market_version;
    }
}

// Per-venue adapter transport lifecycle.
enum VenueAdapterState {
    Offline
        -> Connecting on BeginConnect,

    Connecting
        -> PublicOnly on PublicReady
        -> Live on FullAuthReady
        -> Degraded on ConnectFailed,

    PublicOnly
        -> Live on FullAuthReady
        -> Degraded on TransportFault
        -> Offline on Disconnect,

    Live
        -> PublicOnly on AuthLost
        -> Degraded on TransportFault
        -> Offline on Disconnect,

    Degraded { attempt: u8 }
        -> Connecting on RetryConnect when attempt < 5
        -> Offline on RetryExhausted when attempt >= 5
        -> Offline on Disconnect,

    * -> Offline on ForceShutdown,
}

invariant VenueAdapterState {
    Degraded {
        attempt > 0;
    }
}

enum VenueRoutingGate {
    Blocked
        -> ReadOnly on EnableMarketData
        -> Executable on EnableExecution,

    ReadOnly
        -> Executable on EnableExecution
        -> Blocked on BlockVenue,

    Executable
        -> ReadOnly on RestrictToReadOnly
        -> Blocked on BlockVenue,
}

// Shared read-only market feed bundle fanned out across tenants inside `server-relay`.
type MarketFeedBundle {
    spec: ContractSpec,
    subscription: Subscription,
    book_cursor: StreamCursor,
    trade_cursor: StreamCursor,
    book_sync: BookSyncState,
    market_gate: MarketSessionGate,
    quote_cache: VersionedCache<NormalizedQuote>,
    max_quote_age_ms: u64,
    max_spread_bps: u32,
}

// Pre-trade market tradability gate (proven by `specc verify`: prevents `409 market_inactive`).
system MarketTradabilityGate {
    exchange: ExchangeGate = Closed,
    market: MarketSessionGate = Inactive,
    permission: OrderEntryPermission = Blocked,

    atomic ActivateExchange {
        exchange: Closed -> ExchangeOnly on ExchangeActivated;
    }

    atomic OpenExchangeDirect {
        require market != ActiveOpen;
        exchange: Closed -> TradingOpen on TradingActivated;
    }

    atomic OpenExchangeDirectPermitted {
        require market == ActiveOpen;
        exchange: Closed -> TradingOpen on TradingActivated;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic OpenExchangeBlocked {
        require market != ActiveOpen;
        exchange: ExchangeOnly -> TradingOpen on TradingActivated;
    }

    atomic OpenExchangeWhileMarketOpen {
        require market == ActiveOpen;
        exchange: ExchangeOnly -> TradingOpen on TradingActivated;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic OpenExchangeAndMarket {
        exchange: ExchangeOnly -> TradingOpen on TradingActivated;
        market: Inactive -> ActiveOpen on MarketOpened;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic OpenMarketWhileExchangeOpen {
        require exchange == TradingOpen;
        market: Inactive -> ActiveOpen on MarketOpened;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic OpenMarketWhileExchangeClosed {
        require exchange != TradingOpen;
        market: Inactive -> ActiveOpen on MarketOpened;
    }

    atomic ActivateMarketClosed {
        market: Inactive -> ActiveClosed on MarketActivatedClosed;
    }

    atomic PauseExchange {
        exchange: TradingOpen -> Paused on TradingPaused;
        permission: * -> Blocked on GateClosed;
    }

    atomic ResumeExchange {
        require market == ActiveOpen;
        exchange: Paused -> TradingOpen on TradingResumed;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic ResumeExchangeBlocked {
        require market != ActiveOpen;
        exchange: Paused -> TradingOpen on TradingResumed;
    }

    atomic DeactivateExchange {
        require exchange != Closed;
        exchange: * -> Closed on ExchangeDeactivated;
        permission: * -> Blocked on GateClosed;
    }

    atomic CloseMarketSession {
        market: ActiveOpen -> ActiveClosed on SessionClosed;
        permission: * -> Blocked on GateClosed;
    }

    atomic ReopenMarketSession {
        require exchange == TradingOpen;
        market: ActiveClosed -> ActiveOpen on SessionOpened;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic ReopenMarketWhileExchangeClosed {
        require exchange != TradingOpen;
        market: ActiveClosed -> ActiveOpen on SessionOpened;
    }

    atomic HaltMarket {
        market: ActiveOpen -> Halted on MarketHalted;
        permission: * -> Blocked on GateClosed;
    }

    atomic HaltClosedMarket {
        market: ActiveClosed -> Halted on MarketHalted;
    }

    atomic ClearHaltOpen {
        require exchange == TradingOpen;
        market: Halted -> ActiveOpen on HaltClearedOpen;
        permission: Blocked -> Permitted on GateOpened;
    }

    atomic ClearHaltOpenWhileExchangeClosed {
        require exchange != TradingOpen;
        market: Halted -> ActiveOpen on HaltClearedOpen;
    }

    atomic ClearHaltClosed {
        market: Halted -> ActiveClosed on HaltClearedClosed;
    }

    atomic FinalizeMarket {
        require market != Finalized;
        market: * -> Finalized on MarketFinalized;
        permission: * -> Blocked on GateClosed;
    }
}

invariant MarketTradabilityGate {
    !(permission == Permitted && exchange != TradingOpen);
    !(permission == Permitted && market != ActiveOpen);
}

// Coordinated per-venue connection & execution routing gate (proven by `specc verify`).
system VenueConnectionCoordinator {
    adapter: VenueAdapterState = Offline,
    exchange: ExchangeGate = Closed,
    routing: VenueRoutingGate = Blocked,

    atomic StartConnect {
        adapter: Offline -> Connecting on BeginConnect;
    }

    atomic ConnectPublicReady {
        adapter: Connecting -> PublicOnly on PublicReady;
        routing: Blocked -> ReadOnly on EnableMarketData;
    }

    atomic ConnectFullAuthExchangeClosed {
        require exchange != TradingOpen;
        adapter: Connecting -> Live on FullAuthReady;
        routing: Blocked -> ReadOnly on EnableMarketData;
    }

    atomic ConnectFullAuthExchangeOpen {
        require exchange == TradingOpen;
        adapter: Connecting -> Live on FullAuthReady;
        routing: Blocked -> Executable on EnableExecution;
    }

    atomic UpgradePublicToLiveOpen {
        require exchange == TradingOpen;
        adapter: PublicOnly -> Live on FullAuthReady;
        routing: ReadOnly -> Executable on EnableExecution;
    }

    atomic UpgradePublicToLiveClosed {
        require exchange != TradingOpen;
        adapter: PublicOnly -> Live on FullAuthReady;
    }

    atomic ActivateExchange {
        exchange: Closed -> ExchangeOnly on ExchangeActivated;
    }

    atomic OpenExchangeWhileLive {
        require adapter == Live;
        exchange: Closed -> TradingOpen on TradingActivated;
        routing: ReadOnly -> Executable on EnableExecution;
    }

    atomic OpenExchangeWhileNotLive {
        require adapter != Live;
        exchange: Closed -> TradingOpen on TradingActivated;
    }

    atomic OpenFromExchangeOnlyWhileLive {
        require adapter == Live;
        exchange: ExchangeOnly -> TradingOpen on TradingActivated;
        routing: ReadOnly -> Executable on EnableExecution;
    }

    atomic OpenFromExchangeOnlyWhileNotLive {
        require adapter != Live;
        exchange: ExchangeOnly -> TradingOpen on TradingActivated;
    }

    atomic PauseExchangeExecutable {
        exchange: TradingOpen -> Paused on TradingPaused;
        routing: Executable -> ReadOnly on RestrictToReadOnly;
    }

    atomic PauseExchangeNonExecutable {
        require routing != Executable;
        exchange: TradingOpen -> Paused on TradingPaused;
    }

    atomic ResumeExchangeWhileLive {
        require adapter == Live;
        exchange: Paused -> TradingOpen on TradingResumed;
        routing: ReadOnly -> Executable on EnableExecution;
    }

    atomic ResumeExchangeWhileNotLive {
        require adapter != Live;
        exchange: Paused -> TradingOpen on TradingResumed;
    }

    atomic DeactivateExchangeExecutable {
        require exchange != Closed;
        exchange: * -> Closed on ExchangeDeactivated;
        routing: Executable -> ReadOnly on RestrictToReadOnly;
    }

    atomic DeactivateExchangeNonExecutable {
        require exchange != Closed;
        require routing != Executable;
        exchange: * -> Closed on ExchangeDeactivated;
    }

    atomic LoseAuth {
        adapter: Live -> PublicOnly on AuthLost;
        routing: * -> ReadOnly on RestrictToReadOnly;
    }

    atomic FaultFromConnecting {
        adapter: Connecting -> Degraded on ConnectFailed;
    }

    atomic FaultFromActive {
        require adapter == PublicOnly || adapter == Live;
        adapter: * -> Degraded on TransportFault;
        routing: * -> Blocked on BlockVenue;
    }

    atomic RetryFromDegraded {
        adapter: Degraded -> Connecting on RetryConnect;
    }

    atomic ExhaustRetries {
        adapter: Degraded -> Offline on RetryExhausted;
    }

    atomic ShutdownVenue {
        adapter: * -> Offline on ForceShutdown;
        routing: * -> Blocked on BlockVenue;
    }
}

invariant VenueConnectionCoordinator {
    !(routing == Executable && adapter != Live);
    !(routing == Executable && exchange != TradingOpen);
    !(routing != Blocked && adapter == Offline);
    !(routing != Blocked && adapter == Connecting);
    !(routing != Blocked && adapter is Degraded);
}

// --- Pure & Async Venue Market-Data, Fee-Tier, Funding & Cross-Venue Holes ---

fn normalize_market_quote(venue_id: VenueId, raw_json: String) -> Result<NormalizedQuote, String> implement;
fn compare_cross_venue_quotes(symbol: CanonicalSymbol, quotes: Vec<NormalizedQuote>) -> Result<CrossVenueQuote, String> implement;
fn aggregate_candles(base_bars: Vec<CandleBar>, target_interval_min: u16) -> Result<Vec<CandleBar>, String> implement;

async effect venue_list_capabilities() -> Result<Vec<VenueCapabilities>, String> implement;
async effect venue_fetch_status(venue_id: VenueId) -> Result<ExchangeStatus, String> implement;
async effect venue_fetch_markets(venue_id: VenueId) -> Result<Vec<ContractSpec>, String> implement;
async effect venue_fetch_market(venue_id: VenueId, ticker: Ticker) -> Result<ContractSpec, String> implement;
async effect venue_fetch_orderbook(venue_id: VenueId, ticker: Ticker) -> Result<OrderBookSnapshot, String> implement;
async effect venue_fetch_trades(venue_id: VenueId, ticker: Ticker, limit: u32) -> Result<Vec<TapeTrade>, String> implement;
async effect venue_fetch_candlesticks(
    venue_id: VenueId,
    ticker: Ticker,
    interval_min: u16,
    start_ts_ms: EpochMs,
    end_ts_ms: EpochMs,
) -> Result<Vec<CandleBar>, String> implement;
async effect venue_fetch_funding(venue_id: VenueId, ticker: Ticker) -> Result<FundingRateSnapshot, String> implement;
async effect venue_fetch_funding_history(venue_id: VenueId, ticker: Ticker) -> Result<Vec<FundingRateSnapshot>, String> implement;
async effect venue_fetch_premium_index(venue_id: VenueId, ticker: Ticker) -> Result<Vec<FundingRateSnapshot>, String> implement;
async effect venue_fetch_risk_parameters(venue_id: VenueId) -> Result<RiskParameters, String> implement;
async effect venue_fetch_fee_tiers(venue_id: VenueId) -> Result<Vec<FeeRates>, String> implement;
async effect venue_fetch_corporate_actions(venue_id: VenueId, ticker: Ticker) -> Result<String, String> implement;
async effect venue_register_paper_key(
    venue_id: VenueId,
    key_id: String,
    public_key_b64: String,
) -> Result<(), String> implement;
async effect venue_reset_paper_account(
    venue_id: VenueId,
    tenant_id: TenantId,
    starting_cash_micros: NotionalMicros,
    signed_headers_json: String,
) -> Result<(), String> implement;
