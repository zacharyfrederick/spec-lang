// examples/perp_trader/chart_stage.spec — Complete chart workspace, timeframe aggregation
// (`1m/5m/15m/1h/4h/1d`), Y-axis scaling (`AutoScale | ManualScale | LogScale | PercentScale`),
// right-click context menu, full drawing toolkit + undo/redo history + per-ticker persistence,
// draggable Entry/TP/SL brackets with confirmation, DOM/Tape feed, indicators & sub-panes
// (including Funding/Basis/OI), watchlist subscription budget, and Cross-Venue Compare.

use std::ui::{EpochFetch, PointerCapture, StreamViewport, SyncedFeed};
use self::types::{
    BookTab, BookTop, CandleSeries, CanonicalSymbol, ChartDrawing, ChartOrderOverlay,
    ChartOverlayKind, CrossVenueQuote, DragTarget, DrawingId, DrawingKind, FundingRateSnapshot,
    IndicatorConfig, IndicatorKind, OrderId, PriceMicros, Ticker, VenueId, WatchlistFilter,
    WatchlistSortKey,
};

// ===========================================================================
// Chart Timeframe Aggregation, Y-Axis Scaling, Context Menu & Tooling FSMs
// ===========================================================================

// Supported timeframes: raw Kalshi intervals (1m, 1h, 1d) and client-aggregated
// intervals (5m/15m from 1m base bars; 4h from 1h base bars).
enum CandleAggregation {
    Raw { interval_min: u16 }
        -> Raw on SelectRawInterval
        -> Aggregated on SelectAggregatedInterval,

    Aggregated { base_interval_min: u16, target_interval_min: u16 }
        -> Aggregated on SelectAggregatedInterval
        -> Raw on SelectRawInterval,
}

invariant CandleAggregation {
    Raw {
        interval_min == 1 || interval_min == 60 || interval_min == 1440;
    }

    Aggregated {
        (base_interval_min == 1 && (target_interval_min == 5 || target_interval_min == 15))
            || (base_interval_min == 60 && target_interval_min == 240);
    }
}

// Vertical price-axis scaling mode: Auto, Manual stretch/compress, Log, or Percent.
enum ChartYScale {
    AutoScale
        -> ManualScale on DragYAxis
        -> LogScale on EnableLogScale
        -> PercentScale on EnablePercentScale,

    ManualScale { min_micros: PriceMicros, max_micros: PriceMicros }
        -> ManualScale on DragYAxis
        -> LogScale on EnableLogScale
        -> PercentScale on EnablePercentScale,

    LogScale
        -> ManualScale on DragYAxis
        -> PercentScale on EnablePercentScale,

    PercentScale { baseline_micros: PriceMicros }
        -> ManualScale on DragYAxis
        -> LogScale on EnableLogScale,

    * -> AutoScale on ResetYAxis,
}

invariant ChartYScale {
    ManualScale {
        min_micros > 0;
        max_micros > min_micros;
    }

    PercentScale {
        baseline_micros > 0;
    }
}

// Transient right-click chart context menu (`Buy/Sell Limit @ $X`, `Add Alert`, `Add HLine`, `Reset View`).
enum ChartContextMenu {
    Closed
        -> Open on OpenContextMenu,

    Open { price_micros: PriceMicros }
        -> Closed on PickAction
        -> Closed on DismissContextMenu,

    * -> Closed on ForceDismissContextMenu,
}

invariant ChartContextMenu {
    Open {
        price_micros > 0;
    }
}

// Left tool rail & interactive chart editing:
// - `Inspect`: crosshair OHLCV inspection
// - `Drawing { kind }`: `HLine | Trendline | Ruler | RiskRewardLong | RiskRewardShort`
// - `Selected { drawing_id }`: single-object select, anchor drag/move, edit, or delete
// - `DraggingBracket`: dragging Entry, TP, or SL bracket line on the chart
// - `PendingBracketConfirm`: explicit confirmation step after dropping a dragged bracket
enum ChartToolMode {
    Inspect
        -> Drawing on SelectTool
        -> Selected on SelectDrawing
        -> DraggingBracket on GrabBracket,

    Drawing { kind: DrawingKind }
        -> Drawing on SelectTool
        -> Selected on CommitDrawing
        -> Inspect on CancelTool,

    Selected { drawing_id: DrawingId }
        -> Selected on SelectDrawing
        -> Selected on MoveDrawing
        -> Selected on EditDrawingProps
        -> Drawing on SelectTool
        -> DraggingBracket on GrabBracket
        -> Inspect on DeleteDrawing
        -> Inspect on DeselectDrawing,

    DraggingBracket {
        order_id: OrderId,
        old_price_micros: PriceMicros,
        draft_price_micros: PriceMicros,
        is_stop: bool,
        is_tp: bool,
    }
        -> DraggingBracket on MoveBracket
        -> PendingBracketConfirm on ReleaseBracket when draft_price_micros != old_price_micros
        -> Inspect on CancelBracket,

    PendingBracketConfirm {
        order_id: OrderId,
        old_price_micros: PriceMicros,
        new_price_micros: PriceMicros,
        is_stop: bool,
        is_tp: bool,
    }
        -> Inspect on ConfirmBracket
        -> Inspect on CancelBracket,

    * -> Inspect on ResetTool,
}

invariant ChartToolMode {
    DraggingBracket {
        old_price_micros > 0;
        draft_price_micros > 0;
        !(is_stop && is_tp);
    }

    PendingBracketConfirm {
        old_price_micros > 0;
        new_price_micros > 0;
        new_price_micros != old_price_micros;
        !(is_stop && is_tp);
    }
}

// ===========================================================================
// Watchlist Subscription Budget, Cross-Venue Compare & Drawing Undo/Redo FSMs
// ===========================================================================

// Bounded live-telemetry subscription budget for the collapsible Watchlist dock
// (250ms coalesced row updates without unbounded WS topic fan-out).
enum WatchlistSubBudget {
    Idle { max_subs: u16 }
        -> Subscribing on RequestSub,

    Subscribing { active_subs: u16, max_subs: u16 }
        -> Active on SubAck when active_subs < max_subs
        -> Saturated on SubAck when active_subs >= max_subs
        -> Idle on SubEmpty,

    Active { active_subs: u16, max_subs: u16 }
        -> Subscribing on RequestSub when active_subs < max_subs
        -> Active on UnsubAck when active_subs > 1
        -> Idle on UnsubAll,

    Saturated { active_subs: u16, max_subs: u16 }
        -> Active on UnsubAck
        -> Idle on UnsubAll,

    * -> Idle on ResetBudget,
}

invariant WatchlistSubBudget {
    Idle {
        max_subs >= 2;
    }

    Subscribing {
        max_subs >= 2;
        active_subs <= max_subs;
    }

    Active {
        max_subs >= 2;
        active_subs > 0;
        active_subs < max_subs;
    }

    Saturated {
        max_subs >= 2;
        active_subs == max_subs;
    }
}

// Side-by-side Cross-Venue Compare modal/dock lifecycle (`Kalshi` vs `CB SIM` vs `KRK SIM`).
enum VenueComparePanel {
    Closed
        -> Open on OpenCompare,

    Open { symbol: CanonicalSymbol }
        -> Open on SwitchCompareSymbol
        -> Closed on JumpToVenue
        -> Closed on CloseCompare,
}

// Per-ticker drawing undo/redo stack (`⌘Z` / `⌘⇧Z`) with bounded depth tracking.
enum DrawingHistory {
    Clean { max_depth: u16 }
        -> CanUndo on PushEdit,

    CanUndo { undo_depth: u16, max_depth: u16 }
        -> CanUndo on PushEdit
        -> CanUndoRedo on UndoStep when undo_depth > 1
        -> CanRedo on UndoStep when undo_depth == 1,

    CanUndoRedo { undo_depth: u16, redo_depth: u16, max_depth: u16 }
        -> CanUndo on PushEdit
        -> CanUndoRedo on UndoStep when undo_depth > 1
        -> CanRedo on UndoStep when undo_depth == 1
        -> CanUndoRedo on RedoStep when redo_depth > 1
        -> CanUndo on RedoStep when redo_depth == 1,

    CanRedo { redo_depth: u16, max_depth: u16 }
        -> CanUndo on PushEdit
        -> CanUndoRedo on RedoStep when redo_depth > 1
        -> CanUndo on RedoStep when redo_depth == 1,

    * -> Clean on ResetHistory,
}

invariant DrawingHistory {
    Clean {
        max_depth > 0;
    }

    CanUndo {
        max_depth > 0;
        undo_depth > 0;
        undo_depth <= max_depth;
    }

    CanUndoRedo {
        max_depth > 0;
        undo_depth > 0;
        redo_depth > 0;
        undo_depth + redo_depth <= max_depth;
    }

    CanRedo {
        max_depth > 0;
        redo_depth > 0;
        redo_depth <= max_depth;
    }
}

// Per-(venue, ticker) persisted drawing metadata & undo/redo stack summary.
type TickerDrawingStore {
    venue_id: VenueId,
    ticker: Ticker,
    drawing_count: u16,
    max_drawings: u16,
    undo_depth: u16,
    redo_depth: u16,
    max_history_depth: u16,
}

// ===========================================================================
// Verified System 1: Active Chart Workspace, Feeds, DOM/Tape, Context Menu & Brackets
// ===========================================================================

// Coordinated market-data and interactive canvas stage for the active tab.
// Structurally separates isolated timeframe switches (candles + aggregation only) from
// full market/tab switches (candles + funding + DOM/tape + camera + Y-scale + tool/pointer).
system ChartStage {
    active_venue: VenueId,
    active_ticker: Ticker,
    active_book_tab: BookTab,
    chart_feed: EpochFetch<CandleSeries> = Empty,
    funding_feed: EpochFetch<FundingRateSnapshot> = Empty,
    book_feed: SyncedFeed<BookTop> = Empty,
    aggregation: CandleAggregation,
    chart_view: StreamViewport,
    y_scale: ChartYScale = AutoScale,
    pointer: PointerCapture<DragTarget> = Idle,
    context_menu: ChartContextMenu = Closed,
    tool_mode: ChartToolMode = Inspect,
    overlays: Map<OrderId, ChartOrderOverlay>,

    // Opening a modal aborts any active pointer drag, chart context menu, or tool/bracket edit.
    atomic AbortInteractionsForModal {
        pointer:      * -> Idle    on ForceRelease;
        context_menu: * -> Closed  on ForceDismissContextMenu;
        tool_mode:    * -> Inspect on ResetTool;
    }

    // --- Context switching (isolated timeframe vs. full market switch) ---

    // Switching to a raw timeframe (`1m`, `1h`, `1d`) reloads ONLY candles and resets
    // transient pointer/context-menu/bracket interactions; funding and DOM stay live.
    atomic SwitchTimeframeRaw {
        aggregation:  * -> Raw     on SelectRawInterval;
        chart_feed:   * -> Loading on Fetch;
        pointer:      * -> Idle    on ForceRelease;
        context_menu: * -> Closed  on ForceDismissContextMenu;
        tool_mode:    * -> Inspect on ResetTool;
    }

    // Switching to an aggregated timeframe (`5m`/`15m` from `1m`, `4h` from `1h`).
    atomic SwitchTimeframeAggregated {
        aggregation:  * -> Aggregated on SelectAggregatedInterval;
        chart_feed:   * -> Loading    on Fetch;
        pointer:      * -> Idle       on ForceRelease;
        context_menu: * -> Closed     on ForceDismissContextMenu;
        tool_mode:    * -> Inspect    on ResetTool;
    }

    // Switching market/venue while camera is already Following bumps all three feed epochs
    // and resets Y-scale, pointer, context menu, and tool/bracket state.
    atomic SwitchMarketWhileFollowing {
        require chart_view is Following;
        chart_feed:   * -> Loading   on Fetch;
        funding_feed: * -> Loading   on Fetch;
        book_feed:    * -> Syncing   on StartSync;
        y_scale:      * -> AutoScale on ResetYAxis;
        pointer:      * -> Idle      on ForceRelease;
        context_menu: * -> Closed    on ForceDismissContextMenu;
        tool_mode:    * -> Inspect   on ResetTool;
    }

    // Switching market/venue while camera is Pinned also snaps viewport back to Following.
    atomic SwitchMarketWhilePinned {
        chart_feed:   *      -> Loading   on Fetch;
        funding_feed: *      -> Loading   on Fetch;
        book_feed:    *      -> Syncing   on StartSync;
        chart_view:   Pinned -> Following on SnapToLatest;
        y_scale:      *      -> AutoScale on ResetYAxis;
        pointer:      *      -> Idle      on ForceRelease;
        context_menu: *      -> Closed    on ForceDismissContextMenu;
        tool_mode:    *      -> Inspect   on ResetTool;
    }

    // --- Candle history (`std::ui::EpochFetch`) ---

    atomic CandlesResolved {
        chart_feed: Loading -> Ready on Resolve;
    }

    atomic CandlesLiveTick {
        chart_feed: Ready -> Ready on LiveTick;
    }

    atomic CandlesRefreshStart {
        chart_feed: Ready -> Refreshing on Refresh;
    }

    atomic CandlesRefreshOk {
        chart_feed: Refreshing -> Ready on Resolve;
    }

    atomic CandlesRefreshErr {
        chart_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic CandlesFailed {
        chart_feed: Loading -> Failed on Reject;
    }

    // --- Funding rate & basis query (`std::ui::EpochFetch`) ---

    atomic FundingResolved {
        funding_feed: Loading -> Ready on Resolve;
    }

    atomic FundingRefreshStart {
        funding_feed: Ready -> Refreshing on Refresh;
    }

    atomic FundingRefreshOk {
        funding_feed: Refreshing -> Ready on Resolve;
    }

    atomic FundingRefreshErr {
        funding_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic FundingFailed {
        funding_feed: Loading -> Failed on Reject;
    }

    // --- Sequenced L2 DOM & Trade Tape (`std::ui::SyncedFeed<BookTop>`) ---

    atomic BookSnapshotApplied {
        book_feed: Syncing -> Live on SnapshotReady;
    }

    atomic BookDeltaApplied {
        book_feed: Live -> Live on ApplyDelta;
    }

    atomic BookCrossedOrGapped {
        book_feed: Live -> Stale on TripStale;
    }

    atomic BookSyncFailed {
        book_feed: Syncing -> Failed on SyncError;
    }

    atomic BookResync {
        book_feed: * -> Syncing on StartSync;
    }

    // --- Camera (`StreamViewport`) & Y-axis scaling (`ChartYScale`) ---

    atomic ZoomFollowing {
        require chart_feed is Ready || chart_feed is Refreshing;
        chart_view: Following -> Following on Zoom;
    }

    atomic PanHistoryBack {
        require chart_feed is Ready || chart_feed is Refreshing;
        chart_view: Following -> Pinned on PanBack;
    }

    atomic PanHistoryFurther {
        require chart_feed is Ready || chart_feed is Refreshing;
        chart_view: Pinned -> Pinned on PanBack;
    }

    atomic ZoomPinned {
        require chart_feed is Ready || chart_feed is Refreshing;
        chart_view: Pinned -> Pinned on Zoom;
    }

    // Clicking `Snap to Live` or pressing `0` restores AutoFollow and AutoScale Y-axis.
    atomic SnapToLatestBar {
        chart_view: Pinned -> Following on SnapToLatest;
        y_scale:    *      -> AutoScale on ResetYAxis;
    }

    atomic DragManualYScale {
        require chart_feed is Ready || chart_feed is Refreshing;
        require context_menu == Closed;
        require !(tool_mode is DraggingBracket);
        require !(tool_mode is PendingBracketConfirm);
        y_scale: * -> ManualScale on DragYAxis;
    }

    atomic EnableLogYScale {
        require chart_feed is Ready || chart_feed is Refreshing;
        require y_scale != LogScale;
        y_scale: * -> LogScale on EnableLogScale;
    }

    atomic EnablePercentYScale {
        require chart_feed is Ready || chart_feed is Refreshing;
        require !(y_scale is PercentScale);
        y_scale: * -> PercentScale on EnablePercentScale;
    }

    atomic ResetYScaleAuto {
        require y_scale != AutoScale;
        y_scale: * -> AutoScale on ResetYAxis;
    }

    // --- Right-click ChartContextMenu ---

    atomic OpenChartContextMenu {
        require chart_feed is Ready || chart_feed is Refreshing;
        require pointer == Idle;
        require !(tool_mode is DraggingBracket);
        require !(tool_mode is PendingBracketConfirm);
        context_menu: Closed -> Open on OpenContextMenu;
    }

    atomic PickContextMenuAction {
        context_menu: Open -> Closed on PickAction;
    }

    atomic PickContextMenuResetViewPinned {
        context_menu: Open   -> Closed    on PickAction;
        chart_view:   Pinned -> Following on SnapToLatest;
        y_scale:      *      -> AutoScale on ResetYAxis;
    }

    atomic PickContextMenuResetViewFollowing {
        require chart_view is Following;
        context_menu: Open -> Closed    on PickAction;
        y_scale:      *    -> AutoScale on ResetYAxis;
    }

    atomic DismissChartContextMenu {
        context_menu: Open -> Closed on DismissContextMenu;
    }

    // --- Single-owner pointer capture (pan, Y-axis drag, drawing move, sub-pane resize) ---

    atomic GrabChartPointer {
        require chart_feed is Ready || chart_feed is Refreshing;
        require context_menu == Closed;
        require !(tool_mode is DraggingBracket);
        require !(tool_mode is PendingBracketConfirm);
        pointer: Idle -> Capturing on Grab;
    }

    atomic MoveChartPointer {
        require !(tool_mode is DraggingBracket);
        pointer: Capturing -> Capturing on Move;
    }

    atomic ReleaseChartPointer {
        require !(tool_mode is DraggingBracket);
        pointer: Capturing -> Idle on Release;
    }

    atomic CancelChartPointer {
        require !(tool_mode is DraggingBracket);
        pointer: Capturing -> Idle on Cancel;
    }

    // --- Drawing toolkit (`HLine`, `Trendline`, `Ruler`, `RiskRewardLong`, `RiskRewardShort`) ---

    atomic SelectDrawingTool {
        require chart_feed is Ready || chart_feed is Refreshing;
        require pointer == Idle;
        require !(tool_mode is DraggingBracket);
        require !(tool_mode is PendingBracketConfirm);
        context_menu: * -> Closed  on ForceDismissContextMenu;
        tool_mode:    * -> Drawing on SelectTool;
    }

    atomic CommitNewDrawing {
        require chart_feed is Ready || chart_feed is Refreshing;
        pointer:   *       -> Idle     on ForceRelease;
        tool_mode: Drawing -> Selected on CommitDrawing;
    }

    atomic CancelDrawingTool {
        pointer:   *       -> Idle    on ForceRelease;
        tool_mode: Drawing -> Inspect on CancelTool;
    }

    atomic SelectExistingDrawing {
        require chart_feed is Ready || chart_feed is Refreshing;
        require pointer == Idle;
        require tool_mode == Inspect || tool_mode is Selected;
        context_menu: * -> Closed   on ForceDismissContextMenu;
        tool_mode:    * -> Selected on SelectDrawing;
    }

    atomic MoveSelectedDrawing {
        require chart_feed is Ready || chart_feed is Refreshing;
        require pointer is Capturing;
        tool_mode: Selected -> Selected on MoveDrawing;
    }

    // Editing drawing color or label while selected without grabbing the pointer.
    atomic EditDrawingProps {
        require chart_feed is Ready || chart_feed is Refreshing;
        require pointer == Idle;
        tool_mode: Selected -> Selected on EditDrawingProps;
    }

    atomic DeleteSelectedDrawing {
        require pointer == Idle;
        tool_mode: Selected -> Inspect on DeleteDrawing;
    }

    atomic DeselectDrawing {
        require pointer == Idle;
        tool_mode: Selected -> Inspect on DeselectDrawing;
    }

    // --- Draggable Entry / TP / SL Brackets with explicit `PendingBracketConfirm` ---

    atomic GrabOrderBracket {
        require chart_feed is Ready || chart_feed is Refreshing;
        require context_menu == Closed;
        require tool_mode == Inspect || tool_mode is Selected;
        pointer:   Idle -> Capturing       on Grab;
        tool_mode: *    -> DraggingBracket on GrabBracket;
    }

    atomic DragOrderBracket {
        pointer:   Capturing       -> Capturing       on Move;
        tool_mode: DraggingBracket -> DraggingBracket on MoveBracket;
    }

    atomic ReleaseOrderBracketToConfirm {
        pointer:   Capturing       -> Idle                  on Release;
        tool_mode: DraggingBracket -> PendingBracketConfirm on ReleaseBracket;
    }

    atomic CancelOrderBracketDrag {
        pointer:   Capturing       -> Idle    on Cancel;
        tool_mode: DraggingBracket -> Inspect on CancelBracket;
    }

    atomic ConfirmOrderBracketEdit {
        tool_mode: PendingBracketConfirm -> Inspect on ConfirmBracket;
    }

    atomic CancelOrderBracketConfirm {
        tool_mode: PendingBracketConfirm -> Inspect on CancelBracket;
    }
}

invariant ChartStage {
    // Never leave an Empty chart panned or off AutoScale.
    !(chart_feed == Empty && y_scale != AutoScale);
    !(chart_feed == Empty && chart_view is Pinned);

    // Never hold an active drag, open context menu, or drawing/bracket interaction unless candles are loaded.
    !(!(chart_feed is Ready || chart_feed is Refreshing) && pointer is Capturing);
    !(!(chart_feed is Ready || chart_feed is Refreshing) && context_menu is Open);
    !(!(chart_feed is Ready || chart_feed is Refreshing) && tool_mode != Inspect);

    // Context menu never coexists with an active pointer drag or bracket edit.
    !(context_menu is Open && pointer is Capturing);
    !(context_menu is Open && tool_mode is DraggingBracket);
    !(context_menu is Open && tool_mode is PendingBracketConfirm);

    // Bracket drag strictly owns pointer capture; pending confirmation never holds pointer capture.
    !(tool_mode is DraggingBracket && pointer == Idle);
    !(tool_mode is PendingBracketConfirm && pointer is Capturing);

    // Every rendered chart overlay has positive price, non-zero qty for live orders/positions/triggers
    // (EST LIQ and unsized drafts may have qty_centi == 0), and is never both SL and TP.
    forall o in overlays {
        o.price_micros > 0
            && (overlay_allows_zero_qty(o.kind) || o.qty_centi > 0)
            && !(o.is_stop && o.is_tp)
    };
}

// ===========================================================================
// Verified System 2: Watchlist Budget, Cross-Venue Compare, Indicators & Drawings
// ===========================================================================

system MarketDiscoveryStage {
    watchlist_budget: WatchlistSubBudget,
    watchlist_filter: WatchlistFilter,
    watchlist_sort: WatchlistSortKey,
    watchlist_open: bool,
    watchlist_coalesce_ms: u32,
    compare_panel: VenueComparePanel = Closed,
    compare_feed: EpochFetch<CrossVenueQuote> = Empty,
    drawing_history: DrawingHistory,
    indicators: Map<String, IndicatorConfig>,
    drawings_by_ticker: Map<String, TickerDrawingStore>,
    active_drawings: Map<DrawingId, ChartDrawing>,
    max_enabled_subpanes: usize,
    min_subpane_height_px: u16,
    max_subpane_height_px: u16,

    // --- Watchlist live-telemetry subscription budget (`WatchlistSubBudget`) ---

    atomic RequestWatchlistSub {
        require watchlist_budget is Idle || watchlist_budget is Active;
        watchlist_budget: * -> Subscribing on RequestSub;
    }

    atomic WatchlistSubAckActive {
        watchlist_budget: Subscribing -> Active on SubAck;
    }

    atomic WatchlistSubAckSaturated {
        watchlist_budget: Subscribing -> Saturated on SubAck;
    }

    atomic WatchlistSubEmpty {
        watchlist_budget: Subscribing -> Idle on SubEmpty;
    }

    atomic WatchlistUnsubFromActive {
        watchlist_budget: Active -> Active on UnsubAck;
    }

    atomic WatchlistUnsubFromSaturated {
        watchlist_budget: Saturated -> Active on UnsubAck;
    }

    atomic WatchlistClearSubs {
        require watchlist_budget is Active || watchlist_budget is Saturated;
        watchlist_budget: * -> Idle on UnsubAll;
    }

    atomic ResetWatchlistBudget {
        watchlist_budget: * -> Idle on ResetBudget;
    }

    // --- Cross-Venue Compare (`EpochFetch<CrossVenueQuote>`) ---

    atomic OpenVenueCompare {
        compare_panel: Closed -> Open    on OpenCompare;
        compare_feed:  *      -> Loading on Fetch;
    }

    atomic SwitchCompareSymbol {
        compare_panel: Open -> Open    on SwitchCompareSymbol;
        compare_feed:  *    -> Loading on Fetch;
    }

    atomic CompareQuoteResolved {
        require compare_panel is Open;
        compare_feed: Loading -> Ready on Resolve;
    }

    atomic CompareQuoteRefreshStart {
        require compare_panel is Open;
        compare_feed: Ready -> Refreshing on Refresh;
    }

    atomic CompareQuoteRefreshOk {
        require compare_panel is Open;
        compare_feed: Refreshing -> Ready on Resolve;
    }

    atomic CompareQuoteRefreshErr {
        require compare_panel is Open;
        compare_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic CompareQuoteFailed {
        require compare_panel is Open;
        compare_feed: Loading -> Failed on Reject;
    }

    // Clicking a venue row in Cross-Venue Compare closes the modal, clears its feed,
    // and resets the active ticker's transient drawing undo/redo stack.
    atomic JumpToComparedVenue {
        require compare_feed is Ready || compare_feed is Refreshing;
        compare_panel:   Open -> Closed on JumpToVenue;
        compare_feed:    *    -> Empty  on Clear;
        drawing_history: *    -> Clean  on ResetHistory;
    }

    atomic CloseVenueCompare {
        compare_panel: Open -> Closed on CloseCompare;
        compare_feed:  *    -> Empty  on Clear;
    }

    // --- Per-ticker drawing undo/redo history (`DrawingHistory`) ---

    atomic PushDrawingEdit {
        drawing_history: * -> CanUndo on PushEdit;
    }

    atomic UndoDrawingToUndoRedo {
        require drawing_history is CanUndo || drawing_history is CanUndoRedo;
        drawing_history: * -> CanUndoRedo on UndoStep;
    }

    atomic UndoDrawingToRedoOnly {
        require drawing_history is CanUndo || drawing_history is CanUndoRedo;
        drawing_history: * -> CanRedo on UndoStep;
    }

    atomic RedoDrawingToUndoRedo {
        require drawing_history is CanUndoRedo || drawing_history is CanRedo;
        drawing_history: * -> CanUndoRedo on RedoStep;
    }

    atomic RedoDrawingToUndoOnly {
        require drawing_history is CanUndoRedo || drawing_history is CanRedo;
        drawing_history: * -> CanUndo on RedoStep;
    }

    atomic ResetDrawingHistoryOnSwitch {
        drawing_history: * -> Clean on ResetHistory;
    }
}

invariant MarketDiscoveryStage {
    // Cross-Venue Compare feed is strictly scoped to an open compare panel.
    !(compare_panel == Closed && compare_feed != Empty);
    !(compare_panel is Open && compare_feed == Empty);

    // Watchlist 250ms coalescing cadence & lower sub-pane resize bounds.
    watchlist_coalesce_ms >= 50;
    watchlist_coalesce_ms <= 1000;
    min_subpane_height_px >= 60;
    max_subpane_height_px >= min_subpane_height_px;

    // Indicator & sub-pane (`RSI`, `MACD`, `FundingHistory`, `BasisSpread`, `OpenInterest`) bounds.
    forall ind in indicators { ind.period > 0 };
    forall ind in indicators {
        !ind.enabled
            || !is_subpane_indicator(ind.kind)
            || (ind.pane_height_px >= min_subpane_height_px
                && ind.pane_height_px <= max_subpane_height_px)
    };
    count(ind in indicators where ind.enabled && is_subpane_indicator(ind.kind)) <= max_enabled_subpanes;

    // Per-ticker persisted drawing limits & undo/redo stack depth bounds.
    forall store in drawings_by_ticker { store.drawing_count <= store.max_drawings };
    forall store in drawings_by_ticker { store.undo_depth + store.redo_depth <= store.max_history_depth };

    // Active drawing geometry laws (`HLine`, `Trendline`, `Ruler`, `RiskRewardLong`, `RiskRewardShort`).
    forall d in active_drawings {
        is_valid_drawing_geometry(
            d.kind,
            d.p1_price_micros,
            d.p2_price_micros,
            d.stop_price_micros,
            d.target_price_micros
        )
    };
}

// ===========================================================================
// Pure Chart & Drawing Helpers
// ===========================================================================

fn overlay_allows_zero_qty(kind: ChartOverlayKind) -> bool =
    kind == ChartOverlayKind::EstLiquidation
        || kind == ChartOverlayKind::DraftEntry
        || kind == ChartOverlayKind::DraftStop
        || kind == ChartOverlayKind::DraftTakeProfit;

fn is_subpane_indicator(kind: IndicatorKind) -> bool =
    kind == IndicatorKind::Rsi
        || kind == IndicatorKind::Macd
        || kind == IndicatorKind::FundingHistory
        || kind == IndicatorKind::BasisSpread
        || kind == IndicatorKind::OpenInterest;

fn is_valid_drawing_geometry(
    kind: DrawingKind,
    p1_price_micros: PriceMicros,
    p2_price_micros: PriceMicros,
    stop_price_micros: PriceMicros,
    target_price_micros: PriceMicros,
) -> bool =
    p1_price_micros > 0
        && (!(kind == DrawingKind::Trendline || kind == DrawingKind::Ruler)
            || p2_price_micros > 0)
        && (kind != DrawingKind::RiskRewardLong
            || (stop_price_micros > 0
                && stop_price_micros < p1_price_micros
                && target_price_micros > p1_price_micros))
        && (kind != DrawingKind::RiskRewardShort
            || (target_price_micros > 0
                && target_price_micros < p1_price_micros
                && stop_price_micros > p1_price_micros));
