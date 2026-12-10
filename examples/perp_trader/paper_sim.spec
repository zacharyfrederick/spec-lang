// examples/perp_trader/paper_sim.spec — Simulated multi-venue perpetual exchange engine
// (shared by Coinbase SIM and Kraken SIM): Kalshi-anchored / synthetic index oracle,
// uncrossed L2 matching book, margin/liquidation admission gates, atomic funding settlement
// barrier, and deterministic chaos fault injection (`/_sim/*`).

use self::types::{EpochMs, NotionalMicros, PriceMicros, Ticker, VenueId};
use self::venues::ExchangeGate;

// Underlying index oracle: anchors to Kalshi Demo marks when reachable; falls back cleanly
// to deterministic offline synthetic ticks so cross-venue prices stay coherent.
enum OracleAnchorState {
    Initializing
        -> KalshiAnchored on AnchorKalshiOk
        -> SyntheticStandalone on FallbackSynthetic,

    KalshiAnchored { last_poll_ms: EpochMs }
        -> KalshiAnchored on PollKalshiOk
        -> SyntheticStandalone on KalshiUnreachable,

    SyntheticStandalone { seed: u64 }
        -> KalshiAnchored on AnchorKalshiOk,
}

invariant OracleAnchorState {
    KalshiAnchored {
        last_poll_ms > 0;
    }

    KalshiAnchored -> KalshiAnchored {
        next.last_poll_ms >= prev.last_poll_ms;
    }
}

// Per-market simulated L2 orderbook (uncrossed top-of-book + strictly monotonic seq).
enum SimBookState {
    Empty
        -> Active on SeedLiquidity,

    Active {
        seq: u64,
        best_bid_micros: PriceMicros,
        best_ask_micros: PriceMicros,
        market_version: i32,
    }
        -> Active on BookMutated
        -> Halted on InjectHalt,

    Halted {
        seq: u64,
        market_version: i32,
    }
        -> Active on ClearHalt,
}

invariant SimBookState {
    Active {
        seq > 0;
        best_bid_micros > 0;
        best_ask_micros > best_bid_micros;
        market_version >= 1;
    }

    Active -> Active {
        next.seq > prev.seq;
        next.market_version >= prev.market_version;
    }

    Halted {
        seq > 0;
        market_version >= 1;
    }
}

enum SimAccountHealth {
    Healthy
        -> MarginCall on EquityBelowInitMargin
        -> Liquidating on EquityBelowMaintMargin,

    MarginCall
        -> Healthy on MarginRestored
        -> Liquidating on EquityBelowMaintMargin,

    Liquidating
        -> Healthy on LiquidationCompleted
        -> Bankrupt on EquityExhausted,

    Bankrupt,

    * -> Healthy on PaperAccountReset,
}

enum SimFundingClock {
    Idle
        -> Accruing on StartFundingClock,

    Accruing { next_settlement_ms: EpochMs, sample_count: u32 }
        -> Accruing on RecordPremiumSample
        -> Settling on IntervalElapsed,

    Settling { settlement_ts_ms: EpochMs }
        -> Accruing on SettlementApplied,
}

invariant SimFundingClock {
    Accruing {
        next_settlement_ms > 0;
    }

    Settling {
        settlement_ts_ms > 0;
    }
}

enum SimOrderAdmission {
    Blocked
        -> Open on AllowAllOrders
        -> ReduceOnly on RestrictReduceOnly,

    ReduceOnly
        -> Open on AllowAllOrders
        -> Blocked on BlockAllOrders,

    Open
        -> ReduceOnly on RestrictReduceOnly
        -> Blocked on BlockAllOrders,
}

// Coordinated paper matching, margin/liquidation & funding settlement barrier (verified).
system PaperExchangeEngine {
    exchange: ExchangeGate = Closed,
    book: SimBookState = Empty,
    account: SimAccountHealth = Healthy,
    funding: SimFundingClock = Idle,
    admission: SimOrderAdmission = Blocked,

    atomic ActivateSimExchange {
        exchange: Closed -> ExchangeOnly on ExchangeActivated;
    }

    atomic OpenSimExchangeHealthy {
        require exchange == Closed || exchange == ExchangeOnly;
        require book is Active;
        require funding is Accruing;
        require account == Healthy;
        exchange: * -> TradingOpen on TradingActivated;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic OpenSimExchangeMarginCall {
        require exchange == Closed || exchange == ExchangeOnly;
        require book is Active;
        require funding is Accruing;
        require account == MarginCall;
        exchange: * -> TradingOpen on TradingActivated;
        admission: Blocked -> ReduceOnly on RestrictReduceOnly;
    }

    atomic OpenSimExchangeBlocked {
        require exchange == Closed || exchange == ExchangeOnly;
        require !(book is Active) || !(funding is Accruing) || account == Liquidating || account == Bankrupt;
        exchange: * -> TradingOpen on TradingActivated;
    }

    atomic PauseSimExchange {
        require admission != Blocked;
        exchange: TradingOpen -> Paused on TradingPaused;
        admission: * -> Blocked on BlockAllOrders;
    }

    atomic PauseSimExchangeWhileBlocked {
        require admission == Blocked;
        exchange: TradingOpen -> Paused on TradingPaused;
    }

    atomic ResumeSimExchangeHealthy {
        require book is Active;
        require funding is Accruing;
        require account == Healthy;
        exchange: Paused -> TradingOpen on TradingResumed;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic ResumeSimExchangeMarginCall {
        require book is Active;
        require funding is Accruing;
        require account == MarginCall;
        exchange: Paused -> TradingOpen on TradingResumed;
        admission: Blocked -> ReduceOnly on RestrictReduceOnly;
    }

    atomic ResumeSimExchangeBlocked {
        require !(book is Active) || !(funding is Accruing) || account == Liquidating || account == Bankrupt;
        exchange: Paused -> TradingOpen on TradingResumed;
    }

    atomic DeactivateSimExchange {
        require exchange != Closed;
        require admission != Blocked;
        exchange: * -> Closed on ExchangeDeactivated;
        admission: * -> Blocked on BlockAllOrders;
    }

    atomic DeactivateSimExchangeWhileBlocked {
        require exchange != Closed;
        require admission == Blocked;
        exchange: * -> Closed on ExchangeDeactivated;
    }

    atomic SeedBookHealthy {
        require exchange == TradingOpen;
        require account == Healthy;
        book: Empty -> Active on SeedLiquidity;
        funding: Idle -> Accruing on StartFundingClock;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic SeedBookBlocked {
        require exchange != TradingOpen || account != Healthy;
        book: Empty -> Active on SeedLiquidity;
        funding: Idle -> Accruing on StartFundingClock;
    }

    atomic MutateActiveBook {
        require admission != Blocked;
        book: Active -> Active on BookMutated;
    }

    atomic HaltMarket {
        require admission != Blocked;
        book: Active -> Halted on InjectHalt;
        admission: * -> Blocked on BlockAllOrders;
    }

    atomic HaltMarketWhileBlocked {
        require admission == Blocked;
        book: Active -> Halted on InjectHalt;
    }

    atomic ResumeMarketHealthy {
        require exchange == TradingOpen;
        require account == Healthy;
        require funding is Accruing;
        book: Halted -> Active on ClearHalt;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic ResumeMarketMarginCall {
        require exchange == TradingOpen;
        require account == MarginCall;
        require funding is Accruing;
        book: Halted -> Active on ClearHalt;
        admission: Blocked -> ReduceOnly on RestrictReduceOnly;
    }

    atomic ResumeMarketBlocked {
        require !(funding is Accruing) || exchange != TradingOpen || account == Liquidating || account == Bankrupt;
        book: Halted -> Active on ClearHalt;
    }

    atomic TriggerMarginCallWhileActive {
        require exchange == TradingOpen;
        require book is Active;
        require funding is Accruing;
        account: Healthy -> MarginCall on EquityBelowInitMargin;
        admission: Open -> ReduceOnly on RestrictReduceOnly;
    }

    atomic TriggerMarginCallWhileBlocked {
        require admission == Blocked;
        account: Healthy -> MarginCall on EquityBelowInitMargin;
    }

    atomic RestoreMarginWhileActive {
        require exchange == TradingOpen;
        require book is Active;
        require funding is Accruing;
        account: MarginCall -> Healthy on MarginRestored;
        admission: ReduceOnly -> Open on AllowAllOrders;
    }

    atomic RestoreMarginWhileBlocked {
        require admission == Blocked;
        account: MarginCall -> Healthy on MarginRestored;
    }

    atomic TriggerLiquidation {
        require admission != Blocked;
        require account == Healthy || account == MarginCall;
        account: * -> Liquidating on EquityBelowMaintMargin;
        admission: * -> Blocked on BlockAllOrders;
    }

    atomic TriggerLiquidationWhileBlocked {
        require admission == Blocked;
        require account == Healthy || account == MarginCall;
        account: * -> Liquidating on EquityBelowMaintMargin;
    }

    atomic CompleteLiquidationActive {
        require exchange == TradingOpen;
        require book is Active;
        require funding is Accruing;
        account: Liquidating -> Healthy on LiquidationCompleted;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic CompleteLiquidationBlocked {
        require !(book is Active) || !(funding is Accruing) || exchange != TradingOpen;
        account: Liquidating -> Healthy on LiquidationCompleted;
    }

    atomic MarkBankrupt {
        account: Liquidating -> Bankrupt on EquityExhausted;
    }

    atomic ResetPaperAccountActive {
        require exchange == TradingOpen;
        require book is Active;
        require funding is Accruing;
        account: * -> Healthy on PaperAccountReset;
        admission: * -> Open on AllowAllOrders;
    }

    atomic ResetPaperAccountBlocked {
        require !(book is Active) || !(funding is Accruing) || exchange != TradingOpen;
        account: * -> Healthy on PaperAccountReset;
    }

    atomic SampleFundingPremium {
        funding: Accruing -> Accruing on RecordPremiumSample;
    }

    // Funding settlement atomically blocks order admission so balances cannot race cashflows.
    atomic BeginFundingSettlement {
        require admission != Blocked;
        funding: Accruing -> Settling on IntervalElapsed;
        admission: * -> Blocked on BlockAllOrders;
    }

    atomic BeginFundingSettlementWhileBlocked {
        require admission == Blocked;
        funding: Accruing -> Settling on IntervalElapsed;
    }

    atomic FinishFundingHealthy {
        require exchange == TradingOpen;
        require book is Active;
        require account == Healthy;
        funding: Settling -> Accruing on SettlementApplied;
        admission: Blocked -> Open on AllowAllOrders;
    }

    atomic FinishFundingMarginCall {
        require exchange == TradingOpen;
        require book is Active;
        require account == MarginCall;
        funding: Settling -> Accruing on SettlementApplied;
        admission: Blocked -> ReduceOnly on RestrictReduceOnly;
    }

    atomic FinishFundingBlocked {
        require !(book is Active) || exchange != TradingOpen || account == Liquidating || account == Bankrupt;
        funding: Settling -> Accruing on SettlementApplied;
    }
}

invariant PaperExchangeEngine {
    !(admission == Open && !(book is Active));
    !(admission == Open && account != Healthy);
    !(admission == Open && !(funding is Accruing));
    !(admission != Blocked && !(book is Active));
    !(admission != Blocked && !(funding is Accruing));
    !(admission != Blocked && exchange != TradingOpen);
    !(admission != Blocked && account == Liquidating);
    !(admission != Blocked && account == Bankrupt);
}

// --- Paper Simulator & Chaos Fault-Injection Holes ---

effect sim_step_matching_tick(venue_id: VenueId, now_ms: EpochMs) -> Result<u32, String> implement;
effect sim_settle_funding(venue_id: VenueId, now_ms: EpochMs) -> Result<u32, String> implement;
effect sim_register_paper_key(venue_id: VenueId, key_id: String, public_key_b64: String) -> Result<(), String> implement;
effect sim_reset_paper_account(venue_id: VenueId, key_id: String, cash_micros: NotionalMicros) -> Result<(), String> implement;
effect sim_inject_seq_gap(venue_id: VenueId, ticker: Ticker) -> Result<(), String> implement;
effect sim_inject_partial_stop(venue_id: VenueId, ticker: Ticker) -> Result<(), String> implement;
effect sim_set_market_halted(venue_id: VenueId, ticker: Ticker, halted: bool) -> Result<(), String> implement;
effect sim_set_exchange_trading(venue_id: VenueId, trading_active: bool) -> Result<(), String> implement;
effect sim_fault_drop_user_ws(venue_id: VenueId, key_id: String) -> Result<(), String> implement;
effect sim_inject_funding_spike(venue_id: VenueId, ticker: Ticker, basis_bps: i64) -> Result<(), String> implement;

async effect oracle_poll_kalshi_anchor(anchor_url: String) -> Result<u32, String> implement;
