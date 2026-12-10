// First-principles UX specification for a zero-custody perpetual futures terminal
// built on `std::ui`. Separates interactive behavior (attention, pointer ownership,
// epoch-guarded feeds, form drafts, armed 1-click execution, settings, optimistic blotter)
// from UI layout/rendering behind typed PureHoles, EffectHoles, and AsyncHoles.

use std::ui::{
    ArmedCommit, DraftSubmit, EpochFetch, InputFocus, Optimistic, PointerCapture, SavedDraft,
    StreamViewport, SyncedFeed,
};

type PriceMicros = i64;
type QtyCenti = i64;

// Instant, unconstrained UI preferences belong in plain `type` unions & structs — not state machines.
type Theme = CandleGrid | NordArctic | ObsidianViolet;
type BlotterTab = Positions | Orders | Fills;
type ModalKind = VaultUnlock | CommandPalette | RiskSettings | ConfirmFlatten;
type DragTarget = PanelResize | ChartPan | YAxisScale | OrderLineDrag;

type MarketCtx {
    venue: String,
    ticker: String,
    interval_min: u16,
}

type LayoutPrefs {
    theme: Theme,
    blotter_tab: BlotterTab,
    watchlist_open: bool,
    dom_open: bool,
    drawer_width: u16,
}

type CandleSeries {
    bar_count: u32,
    last_ts_ms: u64,
}

type BookSnapshot {
    best_bid_micros: PriceMicros,
    best_ask_micros: PriceMicros,
}

type TicketDraft {
    is_long: bool,
    limit_text: String,
    stop_text: String,
    size_text: String,
}

type ValidOrder {
    ticker: String,
    is_long: bool,
    limit_micros: PriceMicros,
    qty_centi: QtyCenti,
}

type QuickOrder {
    price_micros: PriceMicros,
    is_buy: bool,
    qty_centi: QtyCenti,
}

type RiskPrefs {
    default_leverage_centi: u32,
    max_order_notional_micros: i64,
    confirm_one_click: bool,
}

type BlotterOrder {
    order_id: String,
    ticker: String,
    price_micros: PriceMicros,
    remaining_centi: QtyCenti,
}

// Zero-custody signing authority: users can browse public feeds while ReadOnly,
// but execution and settings writes require an unlocked local signer.
enum Authority {
    ReadOnly   -> Authorized on UnlockSigner,
    Authorized -> ReadOnly   on LockSigner,
}

system PerpTerminalUx {
    ctx: MarketCtx,
    layout: LayoutPrefs,
    focus: InputFocus<ModalKind> = Canvas,
    pointer: PointerCapture<DragTarget> = Idle,
    authority: Authority = ReadOnly,
    chart_feed: EpochFetch<CandleSeries> = Empty,
    book_feed: SyncedFeed<BookSnapshot> = Empty,
    ticket: DraftSubmit<TicketDraft, ValidOrder> = Empty,
    quick_arm: ArmedCommit<QuickOrder> = Disarmed,
    chart_view: StreamViewport,

    // --- Context switching ---

    // Timeframe switch reloads only the chart feed and cancels any pointer drag;
    // the orderbook, order ticket, and ladder arming remain untouched.
    atomic SwitchTimeframe {
        chart_feed: * -> Loading on Fetch;
        pointer:    * -> Idle    on ForceRelease;
    }

    // Full market switch atomically bumps feed epochs, snaps chart camera to latest,
    // releases active drags, disarms 1-click ladder, and clears stale ticket drafts.
    atomic SwitchMarket {
        chart_feed: * -> Loading   on Fetch;
        book_feed:  * -> Syncing   on StartSync;
        pointer:    * -> Idle      on ForceRelease;
        quick_arm:  * -> Disarmed  on SafetyDisarm;
        ticket:     * -> Empty     on Reset;
        chart_view: * -> Following on SnapToLatest;
    }

    // --- Keyboard attention & modal exclusivity ---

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

    atomic FocusTextInput {
        focus: Canvas -> TextInput on FocusInput;
    }

    atomic BlurTextInput {
        focus: TextInput -> Canvas on BlurInput;
    }

    // --- Zero-custody vault authority ---

    atomic UnlockVault {
        authority: ReadOnly -> Authorized on UnlockSigner;
    }

    atomic LockVault {
        authority: Authorized -> ReadOnly on LockSigner;
        quick_arm: * -> Disarmed on SafetyDisarm;
        ticket:    * -> Empty    on Reset;
    }

    // --- Single-owner pointer capture & chart viewport ---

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

    atomic PanChartBack {
        require focus == Canvas;
        chart_view: Following -> Pinned on PanBack;
    }

    atomic SnapChartToLatest {
        chart_view: Pinned -> Following on SnapToLatest;
    }

    // Dropping a dragged chart order-line into a validated ticket forces re-validation.
    atomic DropOrderLineToTicket {
        pointer: Capturing -> Idle    on Release;
        ticket:  Valid     -> Editing on Edit;
    }

    // --- Chart history & live L2 book feeds ---

    atomic ChartLoaded {
        chart_feed: Loading -> Ready on Resolve;
    }

    atomic ChartRefreshStart {
        chart_feed: Ready -> Refreshing on Refresh;
    }

    atomic ChartRefreshDone {
        chart_feed: Refreshing -> Ready on Resolve;
    }

    atomic ChartLoadFailed {
        chart_feed: Loading -> Failed on Reject;
    }

    atomic BookSnapshotReady {
        book_feed: Syncing -> Live on SnapshotReady;
    }

    atomic BookDeltaApplied {
        book_feed: Live -> Live on ApplyDelta;
    }

    atomic BookTripStale {
        book_feed: Live -> Stale    on TripStale;
        quick_arm: *    -> Disarmed on SafetyDisarm;
    }

    atomic BookSyncFailed {
        book_feed: Syncing -> Failed   on SyncError;
        quick_arm: *       -> Disarmed on SafetyDisarm;
    }

    atomic ResyncBook {
        book_feed: * -> Syncing  on StartSync;
        quick_arm: * -> Disarmed on SafetyDisarm;
    }

    // --- Order entry ticket ---

    atomic SeedTicket {
        ticket: Empty -> Editing on Seed;
    }

    atomic EditTicket {
        ticket: Editing -> Editing on Edit;
    }

    atomic ValidateTicket {
        ticket: Editing -> Valid on Validate;
    }

    atomic RejectTicketDraft {
        ticket: Editing -> Invalid on RejectDraft;
    }

    atomic ReeditInvalidTicket {
        ticket: Invalid -> Editing on Edit;
    }

    atomic SubmitTicket {
        require focus == Canvas;
        require authority == Authorized;
        require book_feed is Live;
        ticket: Valid -> Submitting on Submit;
    }

    atomic TicketSubmitted {
        ticket: Submitting -> Editing on SubmitOk;
    }

    atomic TicketSubmitFailed {
        ticket: Submitting -> Invalid on SubmitErr;
    }

    // --- 1-click DOM ladder execution ---

    atomic ArmQuickOrder {
        require focus == Canvas;
        require authority == Authorized;
        require book_feed is Live;
        quick_arm: Disarmed -> Armed on Arm;
    }

    atomic DisarmQuickOrder {
        quick_arm: Armed -> Disarmed on Disarm;
    }

    atomic StageQuickOrder {
        require focus == Canvas;
        require authority == Authorized;
        require book_feed is Live;
        quick_arm: Armed -> Confirming on Stage;
    }

    atomic CommitQuickOrder {
        require focus == Canvas;
        require authority == Authorized;
        require book_feed is Live;
        quick_arm: Confirming -> Armed on Commit;
    }

    atomic CancelQuickOrder {
        quick_arm: Confirming -> Armed on Cancel;
    }
}

invariant PerpTerminalUx {
    // Plain layout bounds stay in `type` + `invariant` (no layout FSM needed).
    layout.drawer_width >= 280;
    layout.drawer_width <= 460;

    // A modal always owns attention: never dragging or armed underneath.
    !(focus is Modal && pointer is Capturing);
    !(focus is Modal && quick_arm != Disarmed);

    // Zero-custody gate: never armed or submitting while ReadOnly.
    !(authority == ReadOnly && quick_arm != Disarmed);
    !(authority == ReadOnly && ticket is Submitting);

    // 1-click ladder can never be armed or confirming on a non-live orderbook.
    !(!(book_feed is Live) && quick_arm != Disarmed);
}

// Companion account workspace: dirty-tracked risk settings + optimistic blotter actions.
system AccountPanelUx {
    authority: Authority = ReadOnly,
    settings: SavedDraft<RiskPrefs>,
    blotter: Map<String, Optimistic<BlotterOrder>>,
    max_pending_actions: usize,

    atomic UnlockAccount {
        authority: ReadOnly -> Authorized on UnlockSigner;
    }

    atomic LockAccount {
        require !(settings is Saving);
        authority: Authorized -> ReadOnly on LockSigner;
    }

    atomic EditSettings {
        settings: Clean -> Dirty on EditDraft;
    }

    atomic DiscardSettings {
        settings: Dirty -> Clean on Discard;
    }

    atomic SaveSettings {
        require authority == Authorized;
        settings: Dirty -> Saving on Save;
    }

    atomic SettingsSaved {
        settings: Saving -> Clean on SaveOk;
    }

    atomic SettingsSaveFailed {
        settings: Saving -> SaveFailed on SaveErr;
    }

    atomic DiscardFailedSettings {
        settings: SaveFailed -> Clean on Discard;
    }
}

invariant AccountPanelUx {
    !(authority == ReadOnly && settings is Saving);
    count(o in blotter where o is Pending) <= max_pending_actions;
}

// Pure WASM domain logic (compiled into `PureHoles`)
fn validate_order_draft(ctx: MarketCtx, draft: TicketDraft) -> Result<ValidOrder, String> implement;

// Browser/DOM rendering boundary (compiled into `EffectHoles`)
effect render_chart_canvas(series: CandleSeries, view: StreamViewport) -> Result<(), String> implement;

// Non-blocking WASM network boundary (compiled into `AsyncHoles`)
async effect fetch_candles(epoch: u64, ctx: MarketCtx) -> Result<CandleSeries, String> implement;
async effect submit_signed_order(order: ValidOrder, client_id: String) -> Result<String, String> implement;
async effect save_risk_prefs(prefs: RiskPrefs) -> Result<(), String> implement;
