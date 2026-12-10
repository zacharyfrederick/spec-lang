// examples/perp_trader/blotter.spec — Portfolio Blotter UX & Analytics:
// vault-gated execution controls (per-order optimistic cancel/amend with rollback,
// validated bracket/trailing exit-trigger editor, mutually exclusive emergency flatten
// and isolated-position close), price-alert lifecycle (`Once` vs `EveryTime`),
// dirty-tracked customizable table columns, session PnL performance stats,
// live SM-ISP FSM inspector, audit log, and non-blocking notification feed.

use std::ui::{ArmedCommit, DraftSubmit, EpochFetch, Optimistic, SavedDraft};
use self::session::{MarginHealth, VaultSession};
use self::types::{
    AlertCondition, AlertDraft, AlertId, AlertRepeat, AuditEvent, BlotterOrder, BlotterTab,
    EpochMs, ExitTriggerDraft, InspectorSnapshot, NotificationItem, OrderId, PerformanceSummary,
    PriceAlert, PriceMicros, TableColumnPrefs, Ticker, ValidExitTrigger,
};

// Non-blocking notifications drawer lifecycle.
enum NotificationsDrawer {
    Closed
        -> Open on OpenNotifications,

    Open
        -> Open on MarkAllRead
        -> Closed on CloseNotifications,
}

// Price alert lifecycle supporting `Once` (transitions to `Triggered`) and `EveryTime`
// (re-triggers in place while `Active`), pause/resume, live edits, re-arming, and clear/delete.
enum PriceAlertState {
    Active { alert: PriceAlert }
        -> Active on EditAlert
        -> Active on ReTriggerEveryTime when alert.repeat == AlertRepeat::EveryTime
        -> Triggered on TriggerOnce when alert.repeat == AlertRepeat::Once
        -> Paused on PauseAlert
        -> Deleted on DeleteAlert,

    Paused { alert: PriceAlert }
        -> Paused on EditAlert
        -> Active on ResumeAlert
        -> Deleted on DeleteAlert,

    Triggered { alert: PriceAlert, triggered_at_ms: EpochMs }
        -> Paused on EditAlert
        -> Active on RearmAlert
        -> Deleted on DeleteAlert
        -> Deleted on ClearAlert,

    Deleted -> !,
}

invariant PriceAlertState {
    Active {
        alert.target_price_micros > 0;
    }

    Paused {
        alert.target_price_micros > 0;
    }

    Triggered {
        alert.target_price_micros > 0;
        alert.triggered_count > 0;
        triggered_at_ms > 0;
    }

    Active -> Active on ReTriggerEveryTime {
        next.alert.triggered_count > prev.alert.triggered_count;
    }

    Active -> Triggered on TriggerOnce {
        next.alert.triggered_count > prev.alert.triggered_count;
    }
}

// Deterministic fixed-point alert crossing predicate (zero floats).
fn alert_price_crossed(
    condition: AlertCondition,
    prev_price_micros: PriceMicros,
    curr_price_micros: PriceMicros,
    target_price_micros: PriceMicros,
) -> bool =
    prev_price_micros > 0
        && curr_price_micros > 0
        && target_price_micros > 0
        && ((condition == AlertCondition::CrossingUp
                && prev_price_micros < target_price_micros
                && curr_price_micros >= target_price_micros)
            || (condition == AlertCondition::CrossingDown
                && prev_price_micros > target_price_micros
                && curr_price_micros <= target_price_micros)
            || (condition == AlertCondition::Crossing
                && ((prev_price_micros < target_price_micros
                        && curr_price_micros >= target_price_micros)
                    || (prev_price_micros > target_price_micros
                        && curr_price_micros <= target_price_micros))));

// Per-order optimistic cancel/amend tracker (typed record disambiguates `Optimistic::Pending`).
type TrackedBlotterOrder {
    order_op: Optimistic<BlotterOrder>,
}

// Vault-gated blotter execution coordinator (exhaustively verified by `specc verify`).
// Covers open-order optimistic cancel/amend, validated bracket/trailing exit triggers,
// emergency flatten all, and isolated/reduce-only position close confirmation.
system PortfolioBlotter {
    active_tab: BlotterTab,
    vault: VaultSession = Locked,
    margin: MarginHealth = Unknown,
    trigger_form: DraftSubmit<ExitTriggerDraft, ValidExitTrigger> = Empty,
    flatten_arm: ArmedCommit<Ticker> = Disarmed,
    isolated_close_arm: ArmedCommit<Ticker> = Disarmed,
    orders: Map<OrderId, TrackedBlotterOrder>,
    max_pending_order_ops: usize,
    active_cross_brackets: u8,
    max_brackets_per_position: u8,

    // --- Vault authority sync ---

    atomic LoadBlotterKey {
        vault: Locked -> KeyLoaded on LoadKey;
    }

    atomic BeginBlotterVerify {
        vault: KeyLoaded -> Verifying on BeginVerify;
    }

    atomic UnlockBlotter {
        vault: Verifying -> Unlocked on VerifyOk;
    }

    atomic RejectBlotterVerify {
        vault: Verifying -> KeyLoaded on VerifyRejected;
    }

    atomic ExpireBlotterSession {
        vault:              Unlocked -> KeyLoaded on SessionExpired;
        margin:             *        -> Unknown   on ResetHealth;
        flatten_arm:        *        -> Disarmed  on SafetyDisarm;
        isolated_close_arm: *        -> Disarmed  on SafetyDisarm;
        trigger_form:       *        -> Empty     on Reset;
    }

    // Wiping the signer immediately disarms emergency flatten & isolated close,
    // clears private margin health, and cancels any active exit-trigger form draft.
    atomic LockBlotter {
        vault:              * -> Locked   on WipeKey;
        margin:             * -> Unknown  on ResetHealth;
        flatten_arm:        * -> Disarmed on SafetyDisarm;
        isolated_close_arm: * -> Disarmed on SafetyDisarm;
        trigger_form:       * -> Empty    on Reset;
    }

    // --- Margin health updates (strictly gated on unlocked vault) ---

    atomic SetMarginHealthy {
        require vault is Unlocked;
        margin: * -> Healthy on MetricsHealthy;
    }

    atomic SetMarginWarning {
        require vault is Unlocked;
        margin: * -> Warning on MetricsWarning;
    }

    atomic SetMarginCritical {
        require vault is Unlocked;
        margin: * -> Critical on MetricsCritical;
    }

    atomic SetMarginLiquidating {
        require vault is Unlocked;
        margin: * -> Liquidating on MetricsLiquidating;
    }

    // --- Bracket & trailing exit-trigger editor (`std::ui::DraftSubmit`) ---

    atomic OpenTriggerEditor {
        require vault is Unlocked;
        trigger_form: Empty -> Editing on Seed;
    }

    atomic EditTriggerDraft {
        trigger_form: Editing -> Editing on Edit;
    }

    atomic ValidateTriggerDraft {
        trigger_form: Editing -> Valid on Validate;
    }

    atomic RejectTriggerDraft {
        trigger_form: Editing -> Invalid on RejectDraft;
    }

    atomic EditValidatedTrigger {
        trigger_form: Valid -> Editing on Edit;
    }

    atomic InvalidateTriggerDraft {
        trigger_form: Valid -> Invalid on Invalidate;
    }

    atomic ReeditInvalidTrigger {
        trigger_form: Invalid -> Editing on Edit;
    }

    atomic RevalidateTriggerDraft {
        trigger_form: Invalid -> Valid on Validate;
    }

    atomic SubmitExitTrigger {
        require vault is Unlocked;
        trigger_form: Valid -> Submitting on Submit;
    }

    atomic ExitTriggerSaved {
        trigger_form: Submitting -> Editing on SubmitOk;
    }

    atomic ExitTriggerRejected {
        trigger_form: Submitting -> Invalid on SubmitErr;
    }

    atomic CloseTriggerEditor {
        require !(trigger_form is Submitting);
        trigger_form: * -> Empty on Reset;
    }

    // --- Two-phase armed emergency flatten all (`std::ui::ArmedCommit`) ---

    atomic ArmFlatten {
        require vault is Unlocked;
        flatten_arm:        Disarmed -> Armed    on Arm;
        isolated_close_arm: *        -> Disarmed on SafetyDisarm;
    }

    atomic DisarmFlatten {
        flatten_arm: Armed -> Disarmed on Disarm;
    }

    atomic StageFlatten {
        require vault is Unlocked;
        flatten_arm: Armed -> Confirming on Stage;
    }

    atomic CommitFlatten {
        require vault is Unlocked;
        flatten_arm: Confirming -> Disarmed on Disarm;
    }

    atomic CancelFlatten {
        flatten_arm: Confirming -> Disarmed on Disarm;
    }

    // --- Two-phase armed isolated/reduce-only position close (`std::ui::ArmedCommit`) ---

    atomic ArmIsolatedClose {
        require vault is Unlocked;
        require flatten_arm == Disarmed;
        isolated_close_arm: Disarmed -> Armed on Arm;
    }

    atomic DisarmIsolatedClose {
        isolated_close_arm: Armed -> Disarmed on Disarm;
    }

    atomic StageIsolatedClose {
        require vault is Unlocked;
        require flatten_arm == Disarmed;
        isolated_close_arm: Armed -> Confirming on Stage;
    }

    atomic CommitIsolatedClose {
        require vault is Unlocked;
        require flatten_arm == Disarmed;
        isolated_close_arm: Confirming -> Disarmed on Disarm;
    }

    atomic CancelIsolatedClose {
        isolated_close_arm: Confirming -> Disarmed on Disarm;
    }
}

invariant PortfolioBlotter {
    // Zero-custody execution safety: never armed, submitting triggers, or showing private margin
    // while locked (already-dispatched order cancel/amend ops complete or roll back cleanly).
    !(!(vault is Unlocked) && flatten_arm != Disarmed);
    !(!(vault is Unlocked) && isolated_close_arm != Disarmed);
    !(!(vault is Unlocked) && trigger_form is Submitting);
    !(!(vault is Unlocked) && margin != Unknown);

    // Emergency flatten and isolated position close are mutually exclusive when armed.
    !(flatten_arm != Disarmed && isolated_close_arm != Disarmed);

    // Bounded concurrent optimistic order cancels/amends in the open-orders table.
    count(o in orders where o.order_op is Pending) <= max_pending_order_ops;

    // Kalshi cross-margin exit-trigger bracket cap (<= 20 per position).
    max_brackets_per_position <= 20;
    active_cross_brackets <= max_brackets_per_position;
}

// Analytics, alerts, customizable table columns, SM-ISP inspector, audit log, and
// non-blocking notification feed coordinator (exhaustively verified by `specc verify`).
system BlotterAnalyticsAndAlerts {
    vault: VaultSession = Locked,
    column_prefs: SavedDraft<TableColumnPrefs>,
    table_columns: Map<String, SavedDraft<TableColumnPrefs>>,
    alerts: Map<AlertId, PriceAlertState>,
    max_active_alerts: usize,
    alert_form: DraftSubmit<AlertDraft, PriceAlert> = Empty,
    perf_feed: EpochFetch<PerformanceSummary> = Empty,
    inspector_feed: EpochFetch<InspectorSnapshot> = Empty,
    notifications_drawer: NotificationsDrawer = Closed,
    audit_log: Vec<AuditEvent>,
    max_audit_entries: usize,
    notifications: Vec<NotificationItem>,
    unread_count: usize,
    max_notifications: usize,
    visible_toasts: u8,
    max_visible_toasts: u8,

    // --- Vault authority sync (clears private performance stats on lock/expiry) ---

    atomic LoadAnalyticsKey {
        vault: Locked -> KeyLoaded on LoadKey;
    }

    atomic BeginAnalyticsVerify {
        vault: KeyLoaded -> Verifying on BeginVerify;
    }

    atomic UnlockAnalytics {
        vault: Verifying -> Unlocked on VerifyOk;
    }

    atomic RejectAnalyticsVerify {
        vault: Verifying -> KeyLoaded on VerifyRejected;
    }

    atomic ExpireAnalyticsSession {
        vault:     Unlocked -> KeyLoaded on SessionExpired;
        perf_feed: *        -> Empty     on Clear;
    }

    atomic LockAnalyticsSession {
        vault:     * -> Locked on WipeKey;
        perf_feed: * -> Empty  on Clear;
    }

    atomic RefreshAnalyticsOnVenueReset {
        require vault is Unlocked;
        perf_feed:      * -> Loading on Fetch;
        inspector_feed: * -> Loading on Fetch;
        alert_form:     * -> Empty   on Reset;
    }

    // --- Customizable table columns (`std::ui::SavedDraft<TableColumnPrefs>`) ---

    atomic EditTableColumns {
        column_prefs: Clean -> Dirty on EditDraft;
    }

    atomic EditDirtyTableColumns {
        column_prefs: Dirty -> Dirty on EditDraft;
    }

    atomic DiscardTableColumns {
        column_prefs: Dirty -> Clean on Discard;
    }

    atomic SaveTableColumns {
        column_prefs: Dirty -> Saving on Save;
    }

    atomic TableColumnsSaved {
        column_prefs: Saving -> Clean on SaveOk;
    }

    atomic TableColumnsSaveFailed {
        column_prefs: Saving -> SaveFailed on SaveErr;
    }

    atomic RetrySaveTableColumns {
        column_prefs: SaveFailed -> Saving on RetrySave;
    }

    atomic EditFailedTableColumns {
        column_prefs: SaveFailed -> Dirty on EditDraft;
    }

    atomic DiscardFailedTableColumns {
        column_prefs: SaveFailed -> Clean on Discard;
    }

    atomic ResetTableColumnsToDefault {
        column_prefs: Clean -> Clean on SyncSaved;
    }

    atomic ResetDirtyTableColumnsToDefault {
        column_prefs: Dirty -> Clean on Discard;
    }

    atomic ResetFailedTableColumnsToDefault {
        column_prefs: SaveFailed -> Clean on Discard;
    }

    // --- Price alert editor (`std::ui::DraftSubmit<AlertDraft, PriceAlert>`) ---

    atomic OpenAlertEditor {
        alert_form: Empty -> Editing on Seed;
    }

    atomic EditAlertDraft {
        alert_form: Editing -> Editing on Edit;
    }

    atomic ValidateAlertDraft {
        alert_form: Editing -> Valid on Validate;
    }

    atomic RejectAlertDraft {
        alert_form: Editing -> Invalid on RejectDraft;
    }

    atomic EditValidatedAlert {
        alert_form: Valid -> Editing on Edit;
    }

    atomic InvalidateAlertDraft {
        alert_form: Valid -> Invalid on Invalidate;
    }

    atomic ReeditInvalidAlert {
        alert_form: Invalid -> Editing on Edit;
    }

    atomic RevalidateAlertDraft {
        alert_form: Invalid -> Valid on Validate;
    }

    atomic SubmitPriceAlert {
        alert_form: Valid -> Submitting on Submit;
    }

    atomic PriceAlertSaved {
        alert_form: Submitting -> Editing on SubmitOk;
    }

    atomic PriceAlertRejected {
        alert_form: Submitting -> Invalid on SubmitErr;
    }

    atomic CloseAlertEditor {
        require !(alert_form is Submitting);
        alert_form: * -> Empty on Reset;
    }

    // --- Notifications drawer (`NotificationsDrawer`) ---

    atomic OpenNotificationsDrawer {
        notifications_drawer: Closed -> Open on OpenNotifications;
    }

    atomic CloseNotificationsDrawer {
        notifications_drawer: Open -> Closed on CloseNotifications;
    }

    atomic MarkAllNotificationsRead {
        notifications_drawer: Open -> Open on MarkAllRead;
    }

    // --- Performance summary / session PnL (`std::ui::EpochFetch`, vault-gated) ---

    atomic FetchPerformance {
        require vault is Unlocked;
        perf_feed: * -> Loading on Fetch;
    }

    atomic PerformanceResolved {
        perf_feed: Loading -> Ready on Resolve;
    }

    atomic PerformanceFailed {
        perf_feed: Loading -> Failed on Reject;
    }

    atomic RefreshPerformance {
        require vault is Unlocked;
        perf_feed: Ready -> Refreshing on Refresh;
    }

    atomic PerformanceRefreshed {
        perf_feed: Refreshing -> Ready on Resolve;
    }

    atomic PerformanceRefreshFailed {
        perf_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic ClearPerformance {
        perf_feed: * -> Empty on Clear;
    }

    // --- SM-ISP live FSM inspector (`std::ui::EpochFetch`) ---

    atomic FetchInspector {
        inspector_feed: * -> Loading on Fetch;
    }

    atomic InspectorResolved {
        inspector_feed: Loading -> Ready on Resolve;
    }

    atomic InspectorFailed {
        inspector_feed: Loading -> Failed on Reject;
    }

    atomic RefreshInspector {
        inspector_feed: Ready -> Refreshing on Refresh;
    }

    atomic InspectorRefreshed {
        inspector_feed: Refreshing -> Ready on Resolve;
    }

    atomic InspectorRefreshFailed {
        inspector_feed: Refreshing -> Ready on RefreshFailed;
    }

    atomic ClearInspector {
        inspector_feed: * -> Empty on Clear;
    }
}

invariant BlotterAnalyticsAndAlerts {
    // Private session PnL & trade statistics never remain loaded while the vault is locked.
    !(!(vault is Unlocked) && perf_feed != Empty);

    // Bounded active price alerts, audit log history, and non-blocking notifications/toasts.
    count(a in alerts where a is Active) <= max_active_alerts;
    count(n in notifications where !n.read) == unread_count;
    count(n in notifications where true) <= max_notifications;
    visible_toasts <= max_visible_toasts;
    count(e in audit_log where true) <= max_audit_entries;
}
