// examples/perp_trader/types.spec — Canonical fixed-point aliases, Kalshi Pro & multi-venue
// domain payloads, closed UI preference unions, and authoritative pure fixed-point math.
// Zero IEEE-754 floats and zero state machines: pure library module imported by all subsystems.

type TenantId = String;
type VenueId = String;
type CanonicalSymbol = String;
type Ticker = String;
type OrderId = String;
type TriggerId = String;
type AlertId = String;
type DrawingId = String;

// Fixed-point USD price per contract scaled by 10^6 ($6.921300 = 6_921_300).
type PriceMicros = i64;
// Fixed-point contract count scaled by 10^2 (10.25 contracts = 1_025).
type QtyCenti = i64;
// Underlying units per 1 contract scaled by 10^6 (0.02 shares = 20_000).
type ContractSizeMicros = i64;
// Underlying multiplier scaled by 10^6 (1.0 = 1_000_000; 1000.0 = 1_000_000_000).
type UnderlyingMultMicros = i64;
// Exact intermediate notional / PnL / margin in micro-USD (10^-6 USD) using i128.
type NotionalMicros = i128;
// Basis points (1 bp = 0.01% = 1 / 10_000).
type Bps = u32;
// Scaled leverage in centi-units (100 = 1.00x, 600 = 6.00x).
type LeverageCenti = u32;
// Funding rate / premium in parts-per-million (100 ppm = 1 bp = 0.01%).
type FundingPpm = i64;
// Unix epoch milliseconds.
type EpochMs = u64;
// Unix epoch seconds (Kalshi wire `expiration_time`).
type EpochSecs = u64;
// Margin subaccount number: 0 = primary cross, 1..=63 = cross, 64..=4095 = isolated.
type SubaccountId = u16;

// --- Closed UI & domain value unions (instant choices, not state machines) ---

type Theme = CandleGrid | NordArctic | ObsidianViolet;
type PriceUnit = PerContract | PerShareEquivalent;
type SizeMode = RiskPercent | RiskDollars | Contracts | UsdNotional | MarginCollateral;
type OrderSide = Long | Short;
type OrderType = Limit | MarketIoc;
type TimeInForce = Gtc | Gtd | Ioc | Fok;
type StpMode = TakerAtCross | Maker;
type MarginMode = Cross | Isolated;
type ExitTriggerKind = Bracket | Trailing;
type BookTab = Depth | Tape;
type BlotterTab = Positions | Orders | Triggers | Fills | Performance | Alerts | Inspector | Audit;
type WatchlistFilter = All | Favorites | Crypto | Equities | OpenOnly;
type WatchlistSortKey = Symbol | Price | Change24h | Volume | Funding;
type ModalKind = VaultUnlock | CommandPalette | RiskSettings | ConfirmFlatten | SubaccountTransfer | VenueCompare | ColumnCustomizer;
type DragTarget = DrawerResize | ChartPan | YAxisScale | OrderLineDrag | DrawingAnchor | SubPaneResize;
type DrawingKind = HLine | Trendline | Ruler | RiskRewardLong | RiskRewardShort;
type ChartOverlayKind = DraftEntry | DraftStop | DraftTakeProfit | WorkingOrder | ExitTrigger | PositionEntry | EstLiquidation;
type IndicatorKind = Ema | Sma | Vwap | Bollinger | Volume | Cvd | Rsi | Macd | FundingHistory | BasisSpread | OpenInterest;
type AlertCondition = Crossing | CrossingUp | CrossingDown;
type AlertRepeat = Once | EveryTime;
type NoticeSeverity = Info | Success | Warn | Error;
type MarketSession = Rth | PreMarket | AfterHours | Extended | Crypto24x7;
type FaultKind = SeqGap | MarketHalt | ExchangePause | DropUserWs | PartialStop | FundingSpike;

// --- Venue, exchange status, contract, leverage-tier, fee & risk metadata ---

type VenueCapabilities {
    venue_id: VenueId,
    is_simulated: bool,
    supports_public_ws: bool,
    supports_isolated_margin: bool,
    supports_exit_triggers: bool,
    reduce_only_requires_ioc: bool,
    funding_interval_secs: u64,
    max_leverage_centi: LeverageCenti,
    maker_fee_bps: Bps,
    taker_fee_bps: Bps,
}

type ExchangeStatus {
    venue_id: VenueId,
    exchange_active: bool,
    trading_active: bool,
    estimated_resume_ts_ms: EpochMs,
    oracle_mode: String,
}

// Kalshi notional-tiered leverage estimates for one side (keyed at $1k / $10k / $100k / $1M).
type LeverageTiers {
    lev_1k_centi: LeverageCenti,
    lev_10k_centi: LeverageCenti,
    lev_100k_centi: LeverageCenti,
    lev_1m_centi: LeverageCenti,
}

type ContractSpec {
    venue_id: VenueId,
    ticker: Ticker,
    canonical_symbol: CanonicalSymbol,
    market_id: String,
    market_version: i32,
    contract_size_micros: ContractSizeMicros,
    underlying_mult_micros: UnderlyingMultMicros,
    tick_size_micros: PriceMicros,
    min_qty_centi: QtyCenti,
    fractional_enabled: bool,
    has_schedule: bool,
    im_multiplier_bps: Bps,
    market_notional_limit_micros: NotionalMicros,
    long_tiers: LeverageTiers,
    short_tiers: LeverageTiers,
}

type RiskParameters {
    venue_id: VenueId,
    queue_margin_ratio_bps: Bps,
    liq_margin_ratio_bps: Bps,
    default_im_multiplier_bps: Bps,
    liq_buffer_bps: Bps,
    max_brackets_per_position: u8,
}

type FeeRates {
    ticker: Ticker,
    maker_fee_bps: Bps,
    taker_fee_bps: Bps,
}

type NormalizedQuote {
    venue_id: VenueId,
    ticker: Ticker,
    bid_micros: PriceMicros,
    bid_size_centi: QtyCenti,
    ask_micros: PriceMicros,
    ask_size_centi: QtyCenti,
    has_bid: bool,
    has_ask: bool,
    settlement_mark_micros: PriceMicros,
    liquidation_mark_micros: PriceMicros,
    reference_price_micros: PriceMicros,
    next_funding_ms: EpochMs,
    ts_ms: EpochMs,
}

type FundingRateSnapshot {
    venue_id: VenueId,
    symbol: CanonicalSymbol,
    ticker: Ticker,
    index_price_micros: PriceMicros,
    mark_price_micros: PriceMicros,
    premium_ppm: FundingPpm,
    funding_rate_ppm: FundingPpm,
    next_funding_ms: EpochMs,
    ts_ms: EpochMs,
}

type VenueCompareRow {
    venue_id: VenueId,
    ticker: Ticker,
    bid_micros: PriceMicros,
    ask_micros: PriceMicros,
    mark_micros: PriceMicros,
    index_micros: PriceMicros,
    basis_bps: i64,
    funding_rate_ppm: FundingPpm,
    annualized_funding_bps: i64,
}

type CrossVenueQuote {
    symbol: CanonicalSymbol,
    best_bid_venue: VenueId,
    best_bid_micros: PriceMicros,
    best_ask_venue: VenueId,
    best_ask_micros: PriceMicros,
    arb_edge_bps: i64,
    rows: Vec<VenueCompareRow>,
    ts_ms: EpochMs,
}

// --- Execution, Kalshi Pro order ticket, exit triggers & audit payloads ---

type OrderIntent {
    tenant_id: TenantId,
    venue_id: VenueId,
    client_order_id: String,
    client_trigger_id: String,
    ticker: Ticker,
    subaccount: SubaccountId,
    margin_mode: MarginMode,
    side: OrderSide,
    order_type: OrderType,
    tif: TimeInForce,
    expiration_ts_secs: EpochSecs,
    stp: StpMode,
    is_reduce_only: bool,
    is_post_only: bool,
    cancel_on_pause: bool,
    size_mode: SizeMode,
    risk_percent_bps: Bps,
    input_qty_centi: QtyCenti,
    target_notional_micros: NotionalMicros,
    target_margin_micros: NotionalMicros,
    max_risk_micros: NotionalMicros,
    limit_price_micros: PriceMicros,
    stop_price_micros: PriceMicros,
    take_profit_micros: PriceMicros,
    attach_trigger: bool,
    trigger_kind: ExitTriggerKind,
    trail_amount_micros: PriceMicros,
    trail_bps: Bps,
    target_leverage_centi: LeverageCenti,
    max_slippage_bps: Bps,
    expected_market_version: i32,
}

type SizedOrder {
    client_order_id: String,
    client_trigger_id: String,
    venue_id: VenueId,
    ticker: Ticker,
    subaccount: SubaccountId,
    margin_mode: MarginMode,
    side: OrderSide,
    order_type: OrderType,
    tif: TimeInForce,
    expiration_ts_secs: EpochSecs,
    stp: StpMode,
    is_reduce_only: bool,
    is_post_only: bool,
    cancel_on_pause: bool,
    qty_centi: QtyCenti,
    limit_price_micros: PriceMicros,
    attach_trigger: bool,
    trigger_kind: ExitTriggerKind,
    stop_price_micros: PriceMicros,
    take_profit_micros: PriceMicros,
    trail_amount_micros: PriceMicros,
    trail_bps: Bps,
    est_notional_micros: NotionalMicros,
    required_im_micros: NotionalMicros,
    allocated_margin_micros: NotionalMicros,
    required_mm_micros: NotionalMicros,
    est_fee_micros: NotionalMicros,
    effective_leverage_centi: LeverageCenti,
    est_liq_price_micros: PriceMicros,
    liq_distance_bps: Bps,
    est_max_profit_micros: NotionalMicros,
    est_max_loss_micros: NotionalMicros,
    rr_ratio_bps: Bps,
    remaining_available_micros: NotionalMicros,
    notional_headroom_micros: NotionalMicros,
    is_portfolio_hedged: bool,
    market_version: i32,
}

type TicketDraft {
    ticker: Ticker,
    subaccount: SubaccountId,
    margin_mode: MarginMode,
    side: OrderSide,
    order_type: OrderType,
    tif: TimeInForce,
    expiration_text: String,
    stp: StpMode,
    is_reduce_only: bool,
    is_post_only: bool,
    cancel_on_pause: bool,
    limit_text: String,
    stop_text: String,
    take_profit_text: String,
    size_text: String,
    slippage_bps: Bps,
    target_leverage_centi: LeverageCenti,
    attach_trigger: bool,
    trigger_kind: ExitTriggerKind,
    trail_amount_text: String,
    trail_bps: Bps,
}

type QuickOrder {
    ticker: Ticker,
    subaccount: SubaccountId,
    side: OrderSide,
    price_micros: PriceMicros,
    qty_centi: QtyCenti,
}

type BlotterOrder {
    order_id: OrderId,
    ticker: Ticker,
    subaccount: SubaccountId,
    side: OrderSide,
    tif: TimeInForce,
    status: String,
    price_micros: PriceMicros,
    filled_centi: QtyCenti,
    remaining_centi: QtyCenti,
}

type ExitTriggerDraft {
    trigger_id: TriggerId,
    anchor_order_id: OrderId,
    client_trigger_id: String,
    ticker: Ticker,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    stop_text: String,
    take_profit_text: String,
    trail_amount_text: String,
    trail_bps: Bps,
    qty_text: String,
}

type ValidExitTrigger {
    trigger_id: TriggerId,
    anchor_order_id: OrderId,
    client_trigger_id: String,
    ticker: Ticker,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    stop_micros: PriceMicros,
    take_profit_micros: PriceMicros,
    trail_amount_micros: PriceMicros,
    trail_bps: Bps,
    qty_centi: QtyCenti,
}

// Kalshi `ApplySubaccountTransferRequest` (`POST /portfolio/margin/subaccounts/transfer`):
// cross subaccounts 0..=63, UUID `client_transfer_id`, integer `amount_cents`.
type SubaccountTransferDraft {
    from_subaccount: SubaccountId,
    to_subaccount: SubaccountId,
    amount_text: String,
}

type ValidSubaccountTransfer {
    client_transfer_id: String,
    from_subaccount: SubaccountId,
    to_subaccount: SubaccountId,
    amount_cents: i64,
}

type AuditEvent {
    tenant_id: TenantId,
    venue_id: VenueId,
    seq_id: u64,
    spec_hash: String,
    machine: String,
    from_state: String,
    event: String,
    to_state: String,
    payload_json: String,
    ts_ms: EpochMs,
}

type InspectorSnapshot {
    tenant_id: TenantId,
    venue_id: VenueId,
    machine_count: u32,
    audit_count: u64,
    captured_at_ms: EpochMs,
}

// --- Frontend workspace, chart, drawings, indicators, alerts, performance & blotter ---

type MarketTab {
    tab_id: u64,
    venue: VenueId,
    ticker: Ticker,
    interval_min: u16,
}

type LayoutPrefs {
    theme: Theme,
    venue_filter: String,
    pinned_timeframes_csv: String,
    favorite_tickers_csv: String,
    price_offset_ticks_csv: String,
    price_unit: PriceUnit,
    size_mode: SizeMode,
    book_tab: BookTab,
    blotter_tab: BlotterTab,
    watchlist_filter: WatchlistFilter,
    watchlist_sort: WatchlistSortKey,
    watchlist_sort_desc: bool,
    watchlist_open: bool,
    dom_open: bool,
    drawer_open: bool,
    blotter_open: bool,
    drawer_width: u16,
}

type TableColumnPrefs {
    table_id: String,
    visible_columns_csv: String,
    column_order_csv: String,
    column_widths_csv: String,
    sort_column: String,
    sort_desc: bool,
}

type CandleBar {
    ts_ms: EpochMs,
    open_micros: PriceMicros,
    high_micros: PriceMicros,
    low_micros: PriceMicros,
    close_micros: PriceMicros,
    volume_centi: QtyCenti,
    open_interest_centi: QtyCenti,
    trade_count: u32,
}

type CandleSeries {
    interval_min: u16,
    bar_count: u32,
    last_ts_ms: EpochMs,
}

type ChartOrderOverlay {
    order_id: OrderId,
    kind: ChartOverlayKind,
    label: String,
    price_micros: PriceMicros,
    qty_centi: QtyCenti,
    side: OrderSide,
    is_stop: bool,
    is_tp: bool,
}

type ChartDrawing {
    drawing_id: DrawingId,
    venue_id: VenueId,
    ticker: Ticker,
    kind: DrawingKind,
    p1_price_micros: PriceMicros,
    p1_ts_ms: EpochMs,
    p2_price_micros: PriceMicros,
    p2_ts_ms: EpochMs,
    stop_price_micros: PriceMicros,
    target_price_micros: PriceMicros,
    color: String,
    label: String,
}

type IndicatorConfig {
    kind: IndicatorKind,
    period: u16,
    param2: u16,
    param3: u16,
    enabled: bool,
    pane_height_px: u16,
}

type BookLevel {
    price_micros: PriceMicros,
    size_centi: QtyCenti,
    cumulative_centi: QtyCenti,
}

type OrderBookSnapshot {
    ticker: Ticker,
    seq: u64,
    ts_ms: EpochMs,
    bids: Vec<BookLevel>,
    asks: Vec<BookLevel>,
}

type TapeTrade {
    ts_ms: EpochMs,
    price_micros: PriceMicros,
    size_centi: QtyCenti,
    is_buyer_maker: bool,
}

type BookTop {
    best_bid_micros: PriceMicros,
    best_ask_micros: PriceMicros,
    has_bid: bool,
    has_ask: bool,
    spread_bps: Bps,
}

type PriceAlert {
    alert_id: AlertId,
    venue_id: VenueId,
    ticker: Ticker,
    condition: AlertCondition,
    repeat: AlertRepeat,
    target_price_micros: PriceMicros,
    note: String,
    triggered_count: u32,
}

type AlertDraft {
    venue_id: VenueId,
    ticker: Ticker,
    condition: AlertCondition,
    repeat: AlertRepeat,
    target_price_text: String,
    note: String,
}

type NotificationItem {
    id: u64,
    severity: NoticeSeverity,
    title: String,
    detail: String,
    venue_id: VenueId,
    ticker: Ticker,
    ts_ms: EpochMs,
    read: bool,
}

type PerformanceSummary {
    window_label: String,
    realized_pnl_micros: NotionalMicros,
    total_fees_micros: NotionalMicros,
    net_pnl_micros: NotionalMicros,
    fill_count: u32,
    win_count: u32,
    loss_count: u32,
    win_rate_bps: Bps,
    profit_factor_bps: Bps,
    avg_win_micros: NotionalMicros,
    avg_loss_micros: NotionalMicros,
}

type RiskPrefs {
    default_leverage_centi: LeverageCenti,
    max_order_notional_micros: NotionalMicros,
    default_slippage_bps: Bps,
    confirm_one_click: bool,
}

type MarginMetrics {
    cash_balance_micros: NotionalMicros,
    equity_micros: NotionalMicros,
    available_micros: NotionalMicros,
    initial_margin_micros: NotionalMicros,
    maintenance_margin_micros: NotionalMicros,
    resting_orders_margin_micros: NotionalMicros,
    unrealized_pnl_micros: NotionalMicros,
    margin_ratio_bps: Bps,
    account_leverage_centi: LeverageCenti,
    is_portfolio: bool,
    notional_used_micros: NotionalMicros,
    notional_cap_micros: NotionalMicros,
}

type ReconcileSnapshot {
    metrics: MarginMetrics,
    position_count: u32,
    open_order_count: u32,
    fill_count: u32,
    trigger_count: u32,
    synced_at_ms: EpochMs,
}

// ===========================================================================
// Authoritative Pure Fixed-Point Kalshi Perps & TradingView Math Helpers
// ===========================================================================

// Kalshi empty-ask sentinel overflow guard (decimal wire parsers must also reject >= 9e14 USD).
fn is_sentinel_price(price_micros: PriceMicros) -> bool =
    price_micros <= 0 || price_micros >= 900000000000000;

fn quote_side_usable(price_micros: PriceMicros, size_centi: QtyCenti) -> bool =
    size_centi > 0 && !is_sentinel_price(price_micros);

fn is_valid_tick(price_micros: PriceMicros, tick_size_micros: PriceMicros) -> bool =
    tick_size_micros > 0 && price_micros > 0 && (price_micros % tick_size_micros) == 0;

// Floor-snap price down to nearest tick (conservative for buys).
fn snap_price_to_tick(raw_micros: PriceMicros, tick_size_micros: PriceMicros) -> PriceMicros =
    if tick_size_micros <= 0 || raw_micros <= 0 {
        0
    } else {
        (raw_micros / tick_size_micros) * tick_size_micros
    };

// Ceiling-snap price up to nearest tick (conservative for sells / slippage floors).
fn ceil_price_to_tick(raw_micros: PriceMicros, tick_size_micros: PriceMicros) -> PriceMicros =
    if tick_size_micros <= 0 || raw_micros <= 0 {
        0
    } else {
        (((raw_micros as i128) + (tick_size_micros as i128) - 1) / (tick_size_micros as i128) * (tick_size_micros as i128)) as i64
    };

fn is_valid_qty(qty_centi: QtyCenti, min_qty_centi: QtyCenti, fractional_enabled: bool) -> bool =
    min_qty_centi > 0 && qty_centi >= min_qty_centi && (fractional_enabled || (qty_centi % 100) == 0);

fn snap_qty_centi(raw_centi: QtyCenti, min_qty_centi: QtyCenti, fractional_enabled: bool) -> QtyCenti =
    if raw_centi <= 0 || min_qty_centi <= 0 {
        0
    } else if fractional_enabled {
        if raw_centi < min_qty_centi { 0 } else { raw_centi }
    } else if ((raw_centi / 100) * 100) < min_qty_centi {
        0
    } else {
        (raw_centi / 100) * 100
    };

// Conservative ceiling notional in micro-USD: ceil(price_micros * qty_centi / 100).
fn order_notional_ceil(price_micros: PriceMicros, qty_centi: QtyCenti) -> NotionalMicros =
    if price_micros <= 0 || qty_centi <= 0 {
        0
    } else {
        (((price_micros as i128) * (qty_centi as i128)) + 99) / 100
    };

fn is_isolated_subaccount(subaccount: SubaccountId) -> bool =
    subaccount >= 64;

fn margin_mode_matches_subaccount(mode: MarginMode, subaccount: SubaccountId) -> bool =
    (mode == MarginMode::Isolated) == (subaccount >= 64);

// Kalshi API law: `reduce_only: true` requires `Ioc` or `Fok` when `reduce_only_requires_ioc`.
fn reduce_only_tif_valid(is_reduce_only: bool, reduce_only_requires_ioc: bool, tif: TimeInForce) -> bool =
    !(is_reduce_only && reduce_only_requires_ioc) || tif == TimeInForce::Ioc || tif == TimeInForce::Fok;

// Kalshi API law: `post_only: true` requires `Gtc` (or `Gtd`, which sends wire `good_till_canceled`) and `!is_reduce_only`.
fn post_only_flags_valid(is_post_only: bool, is_reduce_only: bool, tif: TimeInForce) -> bool =
    !is_post_only || (!is_reduce_only && (tif == TimeInForce::Gtc || tif == TimeInForce::Gtd));

// Kalshi wire `expiration_time` is Unix seconds; `Gtd` requires future seconds, non-`Gtd` requires 0.
fn gtd_expiration_valid(tif: TimeInForce, expiration_ts_secs: EpochSecs, now_secs: EpochSecs) -> bool =
    if tif == TimeInForce::Gtd {
        expiration_ts_secs > now_secs
    } else {
        expiration_ts_secs == 0
    };

// Exact Kalshi `SetCrossExitTriggerRequest` / `SetIsolatedExitTriggerRequest` law:
// - Isolated: no anchor, no client_trigger_id, no partial count
// - Cross anchored: Bracket only, requires client_trigger_id, count == 0
// - Cross partial count > 0: Bracket only, requires client_trigger_id
// - Cross whole-position replace: count == 0, rejects client_trigger_id
fn exit_trigger_anchor_valid(
    is_isolated: bool,
    kind: ExitTriggerKind,
    has_anchor: bool,
    has_client_trigger_id: bool,
    count_centi: QtyCenti,
) -> bool =
    if is_isolated {
        !has_anchor && !has_client_trigger_id && count_centi == 0
    } else if has_anchor {
        kind == ExitTriggerKind::Bracket && has_client_trigger_id && count_centi == 0
    } else if count_centi > 0 {
        kind == ExitTriggerKind::Bracket && has_client_trigger_id
    } else {
        count_centi == 0 && !has_client_trigger_id
    };

fn can_submit_isolated_close(is_isolated: bool, has_resting_close: bool) -> bool =
    !is_isolated || !has_resting_close;

// Per-contract price = underlying_px * underlying_multiplier * contract_size (all scaled 10^6).
fn contract_price_from_underlying(
    underlying_micros: PriceMicros,
    underlying_mult_micros: UnderlyingMultMicros,
    contract_size_micros: ContractSizeMicros,
) -> PriceMicros =
    if underlying_micros <= 0 || underlying_mult_micros <= 0 || contract_size_micros <= 0 {
        0
    } else {
        (((underlying_micros as i128) * (underlying_mult_micros as i128) * (contract_size_micros as i128)) / 1000000000000) as i64
    };

fn underlying_price_from_contract(
    contract_micros: PriceMicros,
    underlying_mult_micros: UnderlyingMultMicros,
    contract_size_micros: ContractSizeMicros,
) -> PriceMicros =
    if contract_micros <= 0 || underlying_mult_micros <= 0 || contract_size_micros <= 0 {
        0
    } else {
        (((contract_micros as i128) * 1000000000000) / ((contract_size_micros as i128) * (underlying_mult_micros as i128))) as i64
    };

// Conservative step-down max leverage across Kalshi's $1k / $10k / $100k / $1M notional tiers.
fn tier_max_leverage_centi(notional_micros: NotionalMicros, tiers: LeverageTiers) -> LeverageCenti =
    if notional_micros <= 1000000000 {
        tiers.lev_1k_centi
    } else if notional_micros <= 10000000000 {
        tiers.lev_10k_centi
    } else if notional_micros <= 100000000000 {
        tiers.lev_100k_centi
    } else {
        tiers.lev_1m_centi
    };

// Required initial margin = ceil(notional * 100 / leverage_centi).
fn required_im_micros(notional_micros: NotionalMicros, leverage_centi: LeverageCenti) -> NotionalMicros =
    if notional_micros <= 0 {
        0
    } else if leverage_centi == 0 {
        notional_micros
    } else {
        ((notional_micros * 100) + ((leverage_centi as i128) - 1)) / (leverage_centi as i128)
    };

// Allocated margin: Cross uses `min_im`; Isolated uses `max(min_im, ceil(notional / target_lev))`.
fn allocated_margin_micros(
    mode: MarginMode,
    notional_micros: NotionalMicros,
    min_im_micros: NotionalMicros,
    target_leverage_centi: LeverageCenti,
) -> NotionalMicros =
    if mode == MarginMode::Cross || target_leverage_centi == 0 {
        min_im_micros
    } else if required_im_micros(notional_micros, target_leverage_centi) > min_im_micros {
        required_im_micros(notional_micros, target_leverage_centi)
    } else {
        min_im_micros
    };

// Maintenance margin from Kalshi's per-ticker `initial_margin_multiplier` (`IM = MM * multiplier`), clamped `<= IM`.
fn required_mm_micros(im_micros: NotionalMicros, im_multiplier_bps: Bps) -> NotionalMicros =
    if im_micros <= 0 {
        0
    } else if im_multiplier_bps <= 10000 {
        im_micros
    } else {
        ((im_micros * 10000) + ((im_multiplier_bps as i128) - 1)) / (im_multiplier_bps as i128)
    };

// Conservative ceiling maintenance margin rate in bps: ceil((1 / max_leverage) / im_multiplier), clamped <= 10_000.
fn mm_rate_bps(max_leverage_centi: LeverageCenti, im_multiplier_bps: Bps) -> Bps =
    if max_leverage_centi == 0
        || im_multiplier_bps == 0
        || ((max_leverage_centi as i128) * (im_multiplier_bps as i128)) <= 1000000
    {
        10000
    } else {
        (((10000000000 as i128) + ((max_leverage_centi as i128) * (im_multiplier_bps as i128)) - 1)
            / ((max_leverage_centi as i128) * (im_multiplier_bps as i128))) as u32
    };

// Ceiling trade fee in micro-USD from `/margin/fee_tiers`.
fn est_fee_micros(notional_micros: NotionalMicros, fee_bps: Bps) -> NotionalMicros =
    if notional_micros <= 0 {
        0
    } else {
        ((notional_micros * (fee_bps as i128)) + 9999) / 10000
    };

// --- 4 Order Ticket Sizing Formulas (Part 3 §3) ---

fn qty_from_usd_notional(target_notional_micros: NotionalMicros, entry_micros: PriceMicros) -> QtyCenti =
    if entry_micros <= 0 || target_notional_micros <= 0 {
        0
    } else {
        ((target_notional_micros * 100) / (entry_micros as i128)) as i64
    };

// Fee-aware collateral sizing: solves `N/L + N*fee <= target_margin` so 100% Max never rejects.
fn qty_from_margin_collateral(
    target_margin_micros: NotionalMicros,
    leverage_centi: LeverageCenti,
    entry_micros: PriceMicros,
    fee_bps: Bps,
) -> QtyCenti =
    if entry_micros <= 0 || target_margin_micros <= 0 || leverage_centi == 0 {
        0
    } else {
        ((target_margin_micros * (leverage_centi as i128) * 1000000)
            / ((entry_micros as i128) * (1000000 + ((leverage_centi as i128) * (fee_bps as i128))))) as i64
    };

fn qty_from_dollar_risk(
    max_risk_micros: NotionalMicros,
    entry_micros: PriceMicros,
    stop_micros: PriceMicros,
) -> QtyCenti =
    if max_risk_micros <= 0 || entry_micros <= 0 || stop_micros <= 0 || entry_micros == stop_micros {
        0
    } else if entry_micros > stop_micros {
        ((max_risk_micros * 100) / ((entry_micros - stop_micros) as i128)) as i64
    } else {
        ((max_risk_micros * 100) / ((stop_micros - entry_micros) as i128)) as i64
    };

// Pre-trade isolated / single-position estimated liquidation price (Long, conservative ceil).
// Returns `entry_micros` (fail-closed) when `mm_rate >= 100%` and under-collateralized.
fn est_liq_long_micros(
    entry_micros: PriceMicros,
    qty_centi: QtyCenti,
    margin_micros: NotionalMicros,
    mm_rate_bps_val: Bps,
) -> PriceMicros =
    if entry_micros <= 0 || qty_centi <= 0 {
        0
    } else if ((entry_micros as i128) * (qty_centi as i128)) <= (margin_micros * 100) {
        0
    } else if mm_rate_bps_val >= 10000 {
        entry_micros
    } else {
        ((((((entry_micros as i128) * (qty_centi as i128)) - (margin_micros * 100)) * 10000)
            + ((qty_centi as i128) * (10000 - (mm_rate_bps_val as i128))) - 1)
            / ((qty_centi as i128) * (10000 - (mm_rate_bps_val as i128)))) as i64
    };

// Pre-trade isolated / single-position estimated liquidation price (Short, conservative floor).
fn est_liq_short_micros(
    entry_micros: PriceMicros,
    qty_centi: QtyCenti,
    margin_micros: NotionalMicros,
    mm_rate_bps_val: Bps,
) -> PriceMicros =
    if entry_micros <= 0 || qty_centi <= 0 {
        0
    } else if (((entry_micros as i128) * (qty_centi as i128)) + (margin_micros * 100)) <= 0 {
        0
    } else {
        (((((entry_micros as i128) * (qty_centi as i128)) + (margin_micros * 100)) * 10000)
            / ((qty_centi as i128) * (10000 + (mm_rate_bps_val as i128)))) as i64
    };

fn stop_direction_valid(
    side: OrderSide,
    limit_micros: PriceMicros,
    stop_micros: PriceMicros,
) -> bool =
    stop_micros <= 0
        || (side == OrderSide::Long && stop_micros < limit_micros)
        || (side == OrderSide::Short && stop_micros > limit_micros);

fn tp_direction_valid(
    side: OrderSide,
    limit_micros: PriceMicros,
    tp_micros: PriceMicros,
) -> bool =
    tp_micros <= 0
        || (side == OrderSide::Long && tp_micros > limit_micros)
        || (side == OrderSide::Short && tp_micros < limit_micros);

// Prevents Kalshi `400 stop_loss_past_liquidation`.
// `est_liq_micros <= 0` bypasses only for fully-collateralized Longs (never Shorts).
fn stop_clears_liquidation(
    side: OrderSide,
    stop_micros: PriceMicros,
    est_liq_micros: PriceMicros,
    buffer_bps: Bps,
) -> bool =
    stop_micros <= 0
        || (side == OrderSide::Long
            && (est_liq_micros <= 0
                || (stop_micros as i128)
                    > (est_liq_micros as i128)
                        + ((((est_liq_micros as i128) * (buffer_bps as i128)) + 9999) / 10000)))
        || (side == OrderSide::Short
            && est_liq_micros > 0
            && (stop_micros as i128)
                + ((((stop_micros as i128) * (buffer_bps as i128)) + 9999) / 10000)
                < (est_liq_micros as i128));

// Trailing trigger must set EITHER `trail_amount_micros > 0` OR `trail_bps in 1..=9999` (XOR).
fn trailing_trigger_valid(trail_amount_micros: PriceMicros, trail_bps: Bps) -> bool =
    (trail_amount_micros > 0 && trail_bps == 0)
        || (trail_amount_micros == 0 && trail_bps >= 1 && trail_bps <= 9999);

// Supported chart timeframes: raw Kalshi (1m, 1h, 1d) + aggregated (5m, 15m, 4h).
fn is_valid_timeframe(interval_min: u16) -> bool =
    interval_min == 1
        || interval_min == 5
        || interval_min == 15
        || interval_min == 60
        || interval_min == 240
        || interval_min == 1440;

fn is_valid_ohlc(
    open_micros: PriceMicros,
    high_micros: PriceMicros,
    low_micros: PriceMicros,
    close_micros: PriceMicros,
) -> bool =
    low_micros > 0
        && high_micros >= open_micros
        && high_micros >= close_micros
        && low_micros <= open_micros
        && low_micros <= close_micros;

fn candle_bucket_start_ms(ts_ms: EpochMs, period_min: u16) -> EpochMs =
    if period_min == 0 {
        ts_ms
    } else {
        ts_ms - (ts_ms % ((period_min as u64) * 60000))
    };

fn quote_is_fresh(now_ms: EpochMs, quote_ts_ms: EpochMs, max_age_ms: u64) -> bool =
    now_ms >= quote_ts_ms && (now_ms - quote_ts_ms) <= max_age_ms;

fn spread_within_cap(bid_micros: PriceMicros, ask_micros: PriceMicros, max_spread_bps: Bps) -> bool =
    bid_micros > 0
        && ask_micros >= bid_micros
        && (((ask_micros - bid_micros) as i128) * 10000) <= ((ask_micros as i128) * (max_spread_bps as i128));

fn book_is_uncrossed(top: BookTop) -> bool =
    !(top.has_bid && top.has_ask) || top.best_ask_micros > top.best_bid_micros;

fn signed_cvd_delta_centi(size_centi: QtyCenti, is_buyer_maker: bool) -> QtyCenti =
    if is_buyer_maker { 0 - size_centi } else { size_centi };

fn display_decimals_for_tick(tick_size_micros: PriceMicros) -> u32 =
    if tick_size_micros <= 0 || (tick_size_micros % 10000) == 0 {
        2
    } else if (tick_size_micros % 1000) == 0 {
        3
    } else if (tick_size_micros % 100) == 0 {
        4
    } else if (tick_size_micros % 10) == 0 {
        5
    } else {
        6
    };

fn funding_premium_ppm(mark_micros: PriceMicros, index_micros: PriceMicros) -> FundingPpm =
    if index_micros <= 0 {
        0
    } else {
        ((((mark_micros as i128) - (index_micros as i128)) * 1000000) / (index_micros as i128)) as i64
    };

fn clamp_funding_ppm(raw_ppm: FundingPpm, max_abs_ppm: FundingPpm) -> FundingPpm =
    if raw_ppm > max_abs_ppm {
        max_abs_ppm
    } else if raw_ppm < (0 - max_abs_ppm) {
        0 - max_abs_ppm
    } else {
        raw_ppm
    };

fn funding_payment_micros(
    signed_pos_centi: QtyCenti,
    mark_micros: PriceMicros,
    funding_rate_ppm: FundingPpm,
) -> NotionalMicros =
    0 - (((signed_pos_centi as i128) * (mark_micros as i128) * (funding_rate_ppm as i128)) / 100000000);

fn cross_venue_arb_bps(buy_ask_micros: PriceMicros, sell_bid_micros: PriceMicros) -> i64 =
    if buy_ask_micros <= 0 {
        0
    } else {
        ((((sell_bid_micros as i128) - (buy_ask_micros as i128)) * 10000) / (buy_ask_micros as i128)) as i64
    };

fn unrealized_pnl_micros(
    signed_qty_centi: QtyCenti,
    entry_micros: PriceMicros,
    mark_micros: PriceMicros,
) -> NotionalMicros =
    ((signed_qty_centi as i128) * ((mark_micros as i128) - (entry_micros as i128))) / 100;

fn margin_utilization_bps(used_micros: NotionalMicros, cap_micros: NotionalMicros) -> Bps =
    if cap_micros <= 0 || used_micros <= 0 {
        0
    } else if ((used_micros * 10000) / cap_micros) >= 100000 {
        100000
    } else {
        ((used_micros * 10000) / cap_micros) as u32
    };

fn paper_margin_req_micros(
    abs_pos_centi: QtyCenti,
    mark_micros: PriceMicros,
    margin_bps: Bps,
) -> NotionalMicros =
    if abs_pos_centi <= 0 || mark_micros <= 0 {
        0
    } else {
        ((((((abs_pos_centi as i128) * (mark_micros as i128)) + 99) / 100) * (margin_bps as i128)) + 9999) / 10000
    };

fn paper_fee_micros(notional_micros: NotionalMicros, fee_bps: Bps) -> NotionalMicros =
    if notional_micros <= 0 {
        0
    } else {
        ((notional_micros * (fee_bps as i128)) + 9999) / 10000
    };

fn paper_account_equity_micros(
    settled_funds_micros: NotionalMicros,
    total_unrealized_pnl_micros: NotionalMicros,
) -> NotionalMicros =
    settled_funds_micros + total_unrealized_pnl_micros;

fn paper_available_balance_micros(
    equity_micros: NotionalMicros,
    init_margin_micros: NotionalMicros,
    resting_margin_micros: NotionalMicros,
) -> NotionalMicros =
    if equity_micros > (init_margin_micros + resting_margin_micros) {
        equity_micros - init_margin_micros - resting_margin_micros
    } else {
        0
    };
