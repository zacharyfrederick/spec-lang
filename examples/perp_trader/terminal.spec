// examples/perp_trader/terminal.spec — Top-level interactive Kalshi Pro execution shell
// and complete typed Leptos/WASM hole boundary (`PureHoles`, `EffectHoles`, `AsyncHoles`).
// Composes `std::ui`, `self::session`, and `self::types` from first principles.

use std::ui::{ArmedCommit, DraftSubmit, EpochFetch, InputFocus, PointerCapture, SyncedFeed};
use self::account::KillSwitch;
use self::blotter::{BlotterAnalyticsAndAlerts, PortfolioBlotter};
use self::chart_stage::{ChartStage, MarketDiscoveryStage};
use self::session::{SessionCoordinator, VaultSession};
use self::venues::OrderEntryPermission;
use self::types::{
    AlertDraft, BookTop, Bps, CandleBar, CandleSeries, CanonicalSymbol, ChartDrawing,
    ChartOrderOverlay, ContractSpec, CrossVenueQuote, DragTarget, EpochMs, EpochSecs,
    ExchangeStatus, ExitTriggerDraft, ExitTriggerKind, FeeRates, FundingRateSnapshot,
    IndicatorConfig, InspectorSnapshot, LayoutPrefs, MarginMetrics, MarketTab, ModalKind,
    NotionalMicros, OrderBookSnapshot, OrderId, OrderSide, PerformanceSummary, PriceAlert,
    PriceMicros, PriceUnit, QtyCenti, QuickOrder, ReconcileSnapshot, RiskParameters, RiskPrefs,
    SizeMode, SizedOrder, SubaccountId, SubaccountTransferDraft, TableColumnPrefs, TapeTrade,
    TenantId, Theme, Ticker, TicketDraft, TriggerId, ValidExitTrigger, ValidSubaccountTransfer,
    VenueCapabilities, VenueId, is_valid_timeframe,
};

// Kalshi Pro live-tracking limit price peg (`JOIN BID` / `JOIN ASK` / `MID`).
// Typing a manual price detaches back to `Manual`; switching market/tab, wiping vault,
// or losing a live sequenced orderbook resets to `Manual`.
enum PricePegState {
    Manual
        -> JoinBid on PegBid
        -> JoinAsk on PegAsk
        -> JoinMid on PegMid,

    JoinBid
        -> JoinBid on PegBid
        -> JoinBid on RefreshPeg
        -> JoinAsk on PegAsk
        -> JoinMid on PegMid
        -> Manual on DetachPeg,

    JoinAsk
        -> JoinAsk on PegAsk
        -> JoinAsk on RefreshPeg
        -> JoinBid on PegBid
        -> JoinMid on PegMid
        -> Manual on DetachPeg,

    JoinMid
        -> JoinMid on PegMid
        -> JoinMid on RefreshPeg
        -> JoinBid on PegBid
        -> JoinAsk on PegAsk
        -> Manual on DetachPeg,

    * -> Manual on ResetPeg,
}

// Top-level interactive terminal shell coordinating multi-market tabs, drawer resize bounds,
// exclusive modal/input focus, single-owner pointer capture, zero-custody vault custody,
// chart/book feeds, Kalshi Pro ticket + live price peg, and 1-click DOM ladder safety.
system PerpTerminal {
    active_tab_id: u64,
    tabs: Map<u64, MarketTab>,
    layout: LayoutPrefs,
    focus: InputFocus<ModalKind> = Canvas,
    pointer: PointerCapture<DragTarget> = Idle,
    vault: VaultSession = Locked,
    kill_switch: KillSwitch = Armed,
    tradability: OrderEntryPermission = Blocked,
    chart_feed: EpochFetch<CandleSeries> = Empty,
    book_feed: SyncedFeed<BookTop> = Empty,
    ticket: DraftSubmit<TicketDraft, SizedOrder> = Empty,
    price_peg: PricePegState = Manual,
    quick_arm: ArmedCommit<QuickOrder> = Disarmed,

    // --- Context switching (isolated timeframe vs. full tab/market/venue switch) ---

    // Changing timeframe (`1m/5m/15m/1h/4h/1d`) reloads ONLY candles and cancels any drag;
    // L2 book, order ticket draft, price peg, and 1-click ladder stay untouched.
    atomic SwitchTimeframe {
        chart_feed: * -> Loading on Fetch;
        pointer:    * -> Idle    on ForceRelease;
    }

    // Switching active tab, venue, or market within the same venue reloads feeds with fresh
    // epochs, cancels pointer drags, disarms 1-click ladder, clears stale ticket draft, and resets peg.
    atomic SwitchActiveTab {
        chart_feed: * -> Loading  on Fetch;
        book_feed:  * -> Syncing  on StartSync;
        pointer:    * -> Idle     on ForceRelease;
        quick_arm:  * -> Disarmed on SafetyDisarm;
        ticket:     * -> Empty    on Reset;
        price_peg:  * -> Manual   on ResetPeg;
    }

    // Switching to a tab on a different venue whose local WASM signer is locked.
    atomic SwitchTabToLockedVenue {
        vault:      * -> Locked   on WipeKey;
        chart_feed: * -> Loading  on Fetch;
        book_feed:  * -> Syncing  on StartSync;
        pointer:    * -> Idle     on ForceRelease;
        quick_arm:  * -> Disarmed on SafetyDisarm;
        ticket:     * -> Empty    on Reset;
        price_peg:  * -> Manual   on ResetPeg;
    }

    // Switching to a tab on a different venue that already has an unlocked cached WASM signer.
    atomic SwitchTabToUnlockedVenue {
        require vault == Locked || vault is Unlocked;
        vault:      * -> Unlocked on RestoreCachedSigner;
        chart_feed: * -> Loading  on Fetch;
        book_feed:  * -> Syncing  on StartSync;
        pointer:    * -> Idle     on ForceRelease;
        quick_arm:  * -> Disarmed on SafetyDisarm;
        ticket:     * -> Empty    on Reset;
        price_peg:  * -> Manual   on ResetPeg;
    }

    // --- Keyboard attention & exclusive modal ownership (`std::ui::InputFocus`) ---

    // Opening Spotlight (`⌘K`), Vault, Risk Settings, ConfirmFlatten, SubaccountTransfer,
    // VenueCompare, or ColumnCustomizer locks shortcuts, cancels drags, and disarms 1-click.
    atomic OpenModal {
        require !(focus is Modal);
        focus:     * -> Modal    on OpenModal;
        pointer:   * -> Idle     on ForceRelease;
        quick_arm: * -> Disarmed on SafetyDisarm;
    }

    atomic SwitchModal {
        focus: Modal -> Modal on SwitchModal;
    }

    atomic CloseModal {
        focus: Modal -> Canvas on CloseModal;
    }

    // Focusing any text input suspends single-key trading shortcuts and releases active drags.
    atomic FocusTextInput {
        focus:   Canvas -> TextInput on FocusInput;
        pointer: *      -> Idle      on ForceRelease;
    }

    atomic BlurTextInput {
        focus: TextInput -> Canvas on BlurInput;
    }

    // --- Zero-custody vault authority (`self::session::VaultSession`) ---

    atomic LoadVaultKey {
        vault: Locked -> KeyLoaded on LoadKey;
    }

    atomic ReloadVaultKey {
        vault: KeyLoaded -> KeyLoaded on LoadKey;
    }

    atomic ClearPendingVaultKey {
        require vault is KeyLoaded || vault is Verifying;
        vault: * -> Locked on WipeKey;
    }

    atomic SubmitVaultVerify {
        vault: KeyLoaded -> Verifying on BeginVerify;
    }

    atomic VaultUnlocked {
        vault: Verifying -> Unlocked on VerifyOk;
    }

    atomic VaultVerifyFailed {
        vault: Verifying -> KeyLoaded on VerifyRejected;
    }

    atomic ExpireVaultSession {
        vault:     Unlocked -> KeyLoaded on SessionExpired;
        quick_arm: *        -> Disarmed  on SafetyDisarm;
        ticket:    *        -> Empty     on Reset;
        price_peg: *        -> Manual    on ResetPeg;
    }

    // Instant Lock & RAM zeroization: disarms 1-click ladder, clears active draft, resets peg.
    atomic WipeVaultKey {
        vault:     * -> Locked   on WipeKey;
        quick_arm: * -> Disarmed on SafetyDisarm;
        ticket:    * -> Empty    on Reset;
        price_peg: * -> Manual   on ResetPeg;
    }

    // --- Kill switch (`self::account::KillSwitch`) & tradability (`self::venues::OrderEntryPermission`) ---

    atomic TripTerminalKillSwitch {
        require !(ticket is Submitting);
        kill_switch: Armed -> Tripped  on ManualTrip;
        quick_arm:   *     -> Disarmed on SafetyDisarm;
    }

    atomic TripTerminalKillSwitchAbortSubmit {
        kill_switch: Armed      -> Tripped  on ManualTrip;
        quick_arm:   *          -> Disarmed on SafetyDisarm;
        ticket:      Submitting -> Invalid  on SubmitErr;
    }

    atomic TripTerminalKillSwitchDailyLoss {
        require !(ticket is Submitting);
        kill_switch: Armed -> Tripped  on DailyLossBreached;
        quick_arm:   *     -> Disarmed on SafetyDisarm;
    }

    atomic TripTerminalKillSwitchDailyLossAbortSubmit {
        kill_switch: Armed      -> Tripped  on DailyLossBreached;
        quick_arm:   *          -> Disarmed on SafetyDisarm;
        ticket:      Submitting -> Invalid  on SubmitErr;
    }

    atomic TripTerminalKillSwitchReconcileAnomaly {
        require !(ticket is Submitting);
        kill_switch: Armed -> Tripped  on ReconcileAnomaly;
        quick_arm:   *     -> Disarmed on SafetyDisarm;
    }

    atomic TripTerminalKillSwitchReconcileAnomalyAbortSubmit {
        kill_switch: Armed      -> Tripped  on ReconcileAnomaly;
        quick_arm:   *          -> Disarmed on SafetyDisarm;
        ticket:      Submitting -> Invalid  on SubmitErr;
    }

    atomic ReArmTerminalKillSwitch {
        require vault is Unlocked;
        kill_switch: Tripped -> Armed on OperatorReset;
    }

    atomic OpenMarketTradability {
        tradability: Blocked -> Permitted on GateOpened;
    }

    atomic CloseMarketTradability {
        require !(ticket is Submitting);
        tradability: Permitted -> Blocked  on GateClosed;
        quick_arm:   *         -> Disarmed on SafetyDisarm;
    }

    atomic CloseMarketTradabilityAbortSubmit {
        tradability: Permitted  -> Blocked  on GateClosed;
        quick_arm:   *          -> Disarmed on SafetyDisarm;
        ticket:      Submitting -> Invalid  on SubmitErr;
    }

    // --- Single-owner pointer capture (`std::ui::PointerCapture`) ---

    atomic GrabPointer {
        require focus == Canvas;
        pointer: Idle -> Capturing on Grab;
    }

    atomic MovePointer {
        pointer: Capturing -> Capturing on Move;
    }

    atomic ReleasePointer {
        pointer: Capturing -> Idle on Release;
    }

    atomic CancelPointer {
        pointer: Capturing -> Idle on Cancel;
    }

    // Releasing a dragged chart entry/TP/SL line into an Editing, Valid, or Invalid ticket
    // detaches any live price peg and forces re-validation before submit.
    atomic DropOrderLineToTicket {
        require ticket is Editing || ticket is Valid || ticket is Invalid;
        pointer:   Capturing -> Idle    on Release;
        ticket:    *         -> Editing on Edit;
        price_peg: *         -> Manual  on ResetPeg;
    }

    // --- Chart history (`EpochFetch`) & sequenced L2 orderbook (`SyncedFeed`) ---

    atomic ChartHistoryReady {
        chart_feed: Loading -> Ready on Resolve;
    }

    atomic ChartLiveTick {
        chart_feed: Ready -> Ready on LiveTick;
    }

    atomic ChartRefreshBegin {
        chart_feed: Ready -> Refreshing on Refresh;
    }

    atomic ChartRefreshDone {
        chart_feed: Refreshing -> Ready on Resolve;
    }

    atomic ChartRefreshFailed {
        chart_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic ChartHistoryFailed {
        chart_feed: Loading -> Failed on Reject;
    }

    atomic BookSnapshotReady {
        book_feed: Syncing -> Live on SnapshotReady;
    }

    atomic BookDeltaApplied {
        book_feed: Live -> Live on ApplyDelta;
    }

    // While pegged to live bid/ask/mid, an incoming top-of-book move refreshes the pegged
    // limit price (`RefreshPeg`) and moves any `Valid`/`Invalid` draft back to `Editing`
    // for re-sizing and re-validation.
    atomic BookDeltaRefreshPegBid {
        require ticket is Editing || ticket is Valid || ticket is Invalid;
        book_feed: Live    -> Live    on ApplyDelta;
        price_peg: JoinBid -> JoinBid on RefreshPeg;
        ticket:    *       -> Editing on Edit;
    }

    atomic BookDeltaRefreshPegAsk {
        require ticket is Editing || ticket is Valid || ticket is Invalid;
        book_feed: Live    -> Live    on ApplyDelta;
        price_peg: JoinAsk -> JoinAsk on RefreshPeg;
        ticket:    *       -> Editing on Edit;
    }

    atomic BookDeltaRefreshPegMid {
        require ticket is Editing || ticket is Valid || ticket is Invalid;
        book_feed: Live    -> Live    on ApplyDelta;
        price_peg: JoinMid -> JoinMid on RefreshPeg;
        ticket:    *       -> Editing on Edit;
    }

    // Crossed book or WS sequence gap immediately disarms 1-click ladder and detaches peg.
    atomic BookTripStale {
        book_feed: Live -> Stale    on TripStale;
        quick_arm: *    -> Disarmed on SafetyDisarm;
        price_peg: *    -> Manual   on ResetPeg;
    }

    atomic BookSyncFailed {
        book_feed: Syncing -> Failed   on SyncError;
        quick_arm: *       -> Disarmed on SafetyDisarm;
        price_peg: *       -> Manual   on ResetPeg;
    }

    atomic ResyncBook {
        book_feed: * -> Syncing  on StartSync;
        quick_arm: * -> Disarmed on SafetyDisarm;
        price_peg: * -> Manual   on ResetPeg;
    }

    // --- Kalshi Pro order entry ticket (`DraftSubmit<TicketDraft, SizedOrder>`) & price peg ---

    atomic SeedTicket {
        ticket: Empty -> Editing on Seed;
    }

    // Typing a manual price or clicking offset chips detaches live peg back to `Manual`.
    atomic EditTicketManual {
        ticket:    Editing -> Editing on Edit;
        price_peg: *       -> Manual  on ResetPeg;
    }

    // Adjusting size, leverage, margin mode, TIF, or TP/SL keeps any active live price peg.
    atomic EditTicketKeepPeg {
        ticket: Editing -> Editing on Edit;
    }

    atomic EditValidTicketManual {
        ticket:    Valid -> Editing on Edit;
        price_peg: *     -> Manual  on ResetPeg;
    }

    atomic EditValidTicketKeepPeg {
        ticket: Valid -> Editing on Edit;
    }

    atomic ReeditInvalidTicket {
        ticket:    Invalid -> Editing on Edit;
        price_peg: *       -> Manual  on ResetPeg;
    }

    // Adjusting size, leverage, margin mode, TIF, or TP/SL on an invalid pegged draft keeps the peg.
    atomic ReeditInvalidTicketKeepPeg {
        ticket: Invalid -> Editing on Edit;
    }

    // Engaging `JOIN BID` / `JOIN ASK` / `MID` requires a live book and seeded ticket.
    atomic PegEditingTicketBid {
        require book_feed is Live;
        ticket:    Editing -> Editing on Edit;
        price_peg: *       -> JoinBid on PegBid;
    }

    atomic PegEditingTicketAsk {
        require book_feed is Live;
        ticket:    Editing -> Editing on Edit;
        price_peg: *       -> JoinAsk on PegAsk;
    }

    atomic PegEditingTicketMid {
        require book_feed is Live;
        ticket:    Editing -> Editing on Edit;
        price_peg: *       -> JoinMid on PegMid;
    }

    // Switching peg chip on an already-`Valid` ticket forces re-sizing and re-validation.
    atomic PegValidTicketBid {
        require book_feed is Live;
        ticket:    Valid -> Editing on Edit;
        price_peg: *     -> JoinBid on PegBid;
    }

    atomic PegValidTicketAsk {
        require book_feed is Live;
        ticket:    Valid -> Editing on Edit;
        price_peg: *     -> JoinAsk on PegAsk;
    }

    atomic PegValidTicketMid {
        require book_feed is Live;
        ticket:    Valid -> Editing on Edit;
        price_peg: *     -> JoinMid on PegMid;
    }

    // Clicking a live peg chip on an `Invalid` draft recovers it into `Editing` for re-sizing.
    atomic PegInvalidTicketBid {
        require book_feed is Live;
        ticket:    Invalid -> Editing on Edit;
        price_peg: *       -> JoinBid on PegBid;
    }

    atomic PegInvalidTicketAsk {
        require book_feed is Live;
        ticket:    Invalid -> Editing on Edit;
        price_peg: *       -> JoinAsk on PegAsk;
    }

    atomic PegInvalidTicketMid {
        require book_feed is Live;
        ticket:    Invalid -> Editing on Edit;
        price_peg: *       -> JoinMid on PegMid;
    }

    atomic DetachPricePeg {
        require price_peg != Manual;
        price_peg: * -> Manual on ResetPeg;
    }

    atomic ValidateTicket {
        ticket: Editing -> Valid on Validate;
    }

    atomic RejectTicketDraft {
        ticket: Editing -> Invalid on RejectDraft;
    }

    atomic InvalidateValidTicket {
        ticket: Valid -> Invalid on Invalidate;
    }

    // Clicking a DOM price level (`TKT` mode), chart context menu, or R:R chart tool populates
    // an Empty or active (`Editing`/`Valid`/`Invalid`) ticket, detaches any peg, and forces re-validation.
    atomic PopulateEmptyTicketFromExternal {
        ticket:    Empty -> Editing on Seed;
        price_peg: *     -> Manual  on ResetPeg;
    }

    atomic PopulateActiveTicketFromExternal {
        require ticket is Editing || ticket is Valid || ticket is Invalid;
        ticket:    * -> Editing on Edit;
        price_peg: * -> Manual  on ResetPeg;
    }

    // At-most-once submit gated on no modal open, unlocked zero-custody vault, live book,
    // armed kill switch, and permitted market tradability.
    atomic SubmitTicket {
        require !(focus is Modal);
        require vault is Unlocked;
        require book_feed is Live;
        require kill_switch == Armed;
        require tradability == Permitted;
        ticket: Valid -> Submitting on Submit;
    }

    atomic TicketSubmitted {
        ticket: Submitting -> Editing on SubmitOk;
    }

    atomic TicketSubmitRejected {
        ticket: Submitting -> Invalid on SubmitErr;
    }

    atomic ResetTicket {
        require !(ticket is Submitting);
        ticket:    * -> Empty  on Reset;
        price_peg: * -> Manual on ResetPeg;
    }

    // --- 1-click DOM ladder (`std::ui::ArmedCommit`) ---

    atomic ArmOneClickLadder {
        require focus == Canvas;
        require vault is Unlocked;
        require book_feed is Live;
        require kill_switch == Armed;
        require tradability == Permitted;
        quick_arm: Disarmed -> Armed on Arm;
    }

    atomic DisarmOneClickLadder {
        quick_arm: Armed -> Disarmed on Disarm;
    }

    atomic StageLadderOrder {
        require focus == Canvas;
        require vault is Unlocked;
        require book_feed is Live;
        require kill_switch == Armed;
        require tradability == Permitted;
        quick_arm: Armed -> Confirming on Stage;
    }

    atomic CommitLadderOrder {
        require focus == Canvas;
        require vault is Unlocked;
        require book_feed is Live;
        require kill_switch == Armed;
        require tradability == Permitted;
        quick_arm: Confirming -> Armed on Commit;
    }

    // Clicking `×` on the 1-click confirmation bar immediately disarms the ladder.
    atomic CancelLadderOrder {
        quick_arm: Confirming -> Disarmed on Disarm;
    }
}

invariant PerpTerminal {
    // Kalshi Pro right order-drawer resize bounds (`286..=460px`) & multi-tab integrity.
    layout.drawer_width >= 286;
    layout.drawer_width <= 460;
    count(t in tabs where t.tab_id == active_tab_id) == 1;
    forall t in tabs { is_valid_timeframe(t.interval_min) };

    // Exclusive modal & focus ownership: single pointer capture only on Canvas, never armed under modal.
    !(focus is Modal && pointer is Capturing);
    !(focus == TextInput && pointer is Capturing);
    !(focus is Modal && quick_arm != Disarmed);

    // Zero-custody vault gate: never armed or submitting unless local Ed25519 signer is Unlocked.
    !(!(vault is Unlocked) && quick_arm != Disarmed);
    !(!(vault is Unlocked) && ticket is Submitting);

    // Kill-switch & market tradability gates: never armed or submitting when tripped or blocked.
    !(kill_switch is Tripped && quick_arm != Disarmed);
    !(kill_switch is Tripped && ticket is Submitting);
    !(tradability == Blocked && quick_arm != Disarmed);
    !(tradability == Blocked && ticket is Submitting);

    // Live-book safety gate: 1-click ladder & live price peg never operate on a stale/offline book.
    !(!(book_feed is Live) && quick_arm != Disarmed);
    !(!(book_feed is Live) && price_peg != Manual);

    // Live price peg requires a seeded ticket draft (never orphaned on an Empty ticket).
    !(ticket == Empty && price_peg != Manual);
}

// ===========================================================================
// Typed Leptos / WASM Hole Boundaries (`PureHoles`, `EffectHoles`, `AsyncHoles`)
// ===========================================================================

// --- PureHoles: deterministic domain math, validation, aggregation & projections ---

fn size_and_preview_ticket(
    draft: TicketDraft,
    peg: PricePegState,
    price_unit: PriceUnit,
    size_mode: SizeMode,
    spec: ContractSpec,
    risk_params: RiskParameters,
    fees: FeeRates,
    top: BookTop,
    metrics: MarginMetrics,
    now_secs: EpochSecs,
    market_notional_used_micros: NotionalMicros,
) -> Result<SizedOrder, String> implement;

fn drawing_rr_to_ticket_draft(
    drawing: ChartDrawing,
    spec: ContractSpec,
    price_unit: PriceUnit,
    base: TicketDraft,
) -> Result<TicketDraft, String> implement;

fn validate_exit_trigger(
    draft: ExitTriggerDraft,
    spec: ContractSpec,
    risk_params: RiskParameters,
    side: OrderSide,
    entry_or_mark_micros: PriceMicros,
    abs_position_centi: QtyCenti,
    protected_qty_centi: QtyCenti,
    est_liq_micros: PriceMicros,
    is_isolated: bool,
    has_resting_close: bool,
    active_bracket_count: u8,
) -> Result<ValidExitTrigger, String> implement;

fn validate_price_alert(
    draft: AlertDraft,
    tick_size_micros: PriceMicros,
) -> Result<PriceAlert, String> implement;

fn validate_subaccount_transfer(
    draft: SubaccountTransferDraft,
    available_micros: NotionalMicros,
) -> Result<ValidSubaccountTransfer, String> implement;

fn aggregate_candle_timeframe(
    base_bars: Vec<CandleBar>,
    target_interval_min: u16,
) -> Result<Vec<CandleBar>, String> implement;

fn compute_chart_indicator(
    bars: Vec<CandleBar>,
    config: IndicatorConfig,
) -> Result<Vec<PriceMicros>, String> implement;

fn measure_ruler_delta_bps(
    p1_micros: PriceMicros,
    p2_micros: PriceMicros,
) -> i64 implement;

fn compute_rr_ratio_bps(
    entry_micros: PriceMicros,
    stop_micros: PriceMicros,
    target_micros: PriceMicros,
) -> Bps implement;

fn compute_performance_summary(
    window_label: String,
    fills_json: String,
) -> Result<PerformanceSummary, String> implement;

fn default_table_column_prefs(
    table_id: String,
) -> TableColumnPrefs implement;

// --- EffectHoles: synchronous browser Canvas 2D, storage, theme & RAM Ed25519 custody ---

effect render_chart_canvas(
    series: CandleSeries,
    top: BookTop,
    overlays: Vec<ChartOrderOverlay>,
    drawings: Vec<ChartDrawing>,
    indicators: Vec<IndicatorConfig>,
    theme: Theme,
) -> Result<u32, String> implement;

effect persist_layout_prefs(prefs: LayoutPrefs) -> Result<(), String> implement;
effect persist_table_columns(prefs: TableColumnPrefs) -> Result<(), String> implement;
effect persist_price_alerts(alerts_json: String) -> Result<(), String> implement;
effect persist_indicator_configs(configs: Vec<IndicatorConfig>) -> Result<(), String> implement;
effect apply_dom_theme(theme: Theme) -> Result<(), String> implement;

effect persist_ticker_drawings(
    venue: VenueId,
    ticker: Ticker,
    drawings: Vec<ChartDrawing>,
) -> Result<(), String> implement;

effect load_signer_pem_key(
    key_id: String,
    pem_text: String,
) -> Result<(), String> implement;

effect zeroize_signer_memory() -> Result<(), String> implement;

effect sign_kalshi_request(
    timestamp_ms: EpochMs,
    method: String,
    path_no_query: String,
) -> Result<String, String> implement;

effect connect_relay_ws(
    tenant_id: TenantId,
    venue: VenueId,
    ticker: Ticker,
) -> Result<(), String> implement;

effect disconnect_relay_ws() -> Result<(), String> implement;

// --- AsyncHoles: non-blocking WASM network I/O (`spawn_local`) ---

async effect fetch_venues() -> Result<Vec<VenueCapabilities>, String> implement;

async effect fetch_exchange_status(
    venue: VenueId,
) -> Result<ExchangeStatus, String> implement;

async effect fetch_risk_parameters(
    venue: VenueId,
) -> Result<RiskParameters, String> implement;

async effect fetch_markets(
    venue: VenueId,
) -> Result<Vec<ContractSpec>, String> implement;

async effect fetch_fee_tiers(
    venue: VenueId,
) -> Result<Vec<FeeRates>, String> implement;

async effect verify_vault_session(
    tenant_id: TenantId,
    venue: VenueId,
    key_id: String,
    signed_headers_json: String,
) -> Result<bool, String> implement;

async effect generate_paper_key_and_connect(
    tenant_id: TenantId,
    venue: VenueId,
) -> Result<String, String> implement;

async effect reset_paper_account(
    tenant_id: TenantId,
    venue: VenueId,
    cash_micros: NotionalMicros,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect fetch_candle_history(
    epoch: u64,
    venue: VenueId,
    ticker: Ticker,
    interval_min: u16,
) -> Result<Vec<CandleBar>, String> implement;

async effect fetch_funding_snapshot(
    epoch: u64,
    venue: VenueId,
    ticker: Ticker,
) -> Result<FundingRateSnapshot, String> implement;

async effect fetch_funding_subpane_history(
    epoch: u64,
    venue: VenueId,
    ticker: Ticker,
) -> Result<Vec<FundingRateSnapshot>, String> implement;

async effect fetch_orderbook_snapshot(
    epoch: u64,
    venue: VenueId,
    ticker: Ticker,
) -> Result<OrderBookSnapshot, String> implement;

async effect fetch_recent_trades(
    epoch: u64,
    venue: VenueId,
    ticker: Ticker,
) -> Result<Vec<TapeTrade>, String> implement;

async effect fetch_cross_venue_compare(
    epoch: u64,
    symbol: CanonicalSymbol,
) -> Result<CrossVenueQuote, String> implement;

async effect fetch_performance_summary(
    epoch: u64,
    tenant_id: TenantId,
    venue: VenueId,
    window: String,
) -> Result<PerformanceSummary, String> implement;

async effect fetch_inspector_snapshot(
    epoch: u64,
    tenant_id: TenantId,
    venue: VenueId,
) -> Result<InspectorSnapshot, String> implement;

async effect trigger_account_reconcile(
    tenant_id: TenantId,
    venue: VenueId,
    signed_headers_json: String,
) -> Result<ReconcileSnapshot, String> implement;

async effect submit_signed_order(
    venue: VenueId,
    order: SizedOrder,
    signed_headers_json: String,
) -> Result<OrderId, String> implement;

async effect amend_signed_order(
    venue: VenueId,
    ticker: Ticker,
    order_id: OrderId,
    side: OrderSide,
    subaccount: SubaccountId,
    new_price_micros: PriceMicros,
    new_qty_centi: QtyCenti,
    expiration_ts_secs: EpochSecs,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect decrease_signed_order(
    venue: VenueId,
    order_id: OrderId,
    subaccount: SubaccountId,
    reduce_by_centi: QtyCenti,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect cancel_signed_order(
    venue: VenueId,
    order_id: OrderId,
    subaccount: SubaccountId,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect set_exit_trigger(
    venue: VenueId,
    trigger: ValidExitTrigger,
    signed_headers_json: String,
) -> Result<TriggerId, String> implement;

async effect update_exit_trigger(
    venue: VenueId,
    trigger: ValidExitTrigger,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    is_isolated: bool,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect delete_exit_trigger(
    venue: VenueId,
    ticker: Ticker,
    trigger_id: TriggerId,
    subaccount: SubaccountId,
    kind: ExitTriggerKind,
    is_isolated: bool,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect flatten_all_positions(
    tenant_id: TenantId,
    venue: VenueId,
    signed_headers_json: String,
) -> Result<u32, String> implement;

async effect reset_kill_switch(
    tenant_id: TenantId,
    venue: VenueId,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect save_risk_prefs(
    tenant_id: TenantId,
    venue: VenueId,
    prefs: RiskPrefs,
    signed_headers_json: String,
) -> Result<(), String> implement;

async effect submit_subaccount_transfer(
    tenant_id: TenantId,
    venue: VenueId,
    transfer: ValidSubaccountTransfer,
    signed_headers_json: String,
) -> Result<(), String> implement;
