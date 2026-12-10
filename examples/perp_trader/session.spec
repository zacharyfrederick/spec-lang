// examples/perp_trader/session.spec — First-principles zero-custody vault authority,
// 1-click paper venue onboarding & `$100k` reset, multi-venue transport link, private
// margin health, subaccount collateral transfers, and dirty-tracked risk settings.

use std::ui::{DraftSubmit, SavedDraft};
use self::account::KillSwitch;
use self::types::{
    Bps, NotionalMicros, RiskPrefs, SubaccountId, SubaccountTransferDraft, TenantId,
    ValidSubaccountTransfer, VenueId,
};

// Client-side zero-custody Ed25519 signer lifecycle (runs in WASM / local keychain).
// Private key bytes exist ONLY while KeyLoaded, Verifying, or Unlocked; `* -> Locked`
// guarantees immediate zeroization from any state.
enum VaultSession {
    Locked
        -> KeyLoaded on LoadKey
        -> Unlocked on RestoreCachedSigner,

    KeyLoaded { key_id: String }
        -> KeyLoaded on LoadKey
        -> Verifying on BeginVerify,

    Verifying { key_id: String }
        -> Unlocked on VerifyOk
        -> KeyLoaded on VerifyRejected,

    Unlocked { key_id: String, margin_enabled: bool }
        -> KeyLoaded on SessionExpired
        -> Unlocked on RestoreCachedSigner,

    * -> Locked on WipeKey,
}

// 1-click paper venue onboarding (`CB SIM` / `KRK SIM`): WASM generates an ephemeral
// Ed25519 keypair locally, registers only the public key on the paper venue, and supports
// deterministic `$100k` simulated account resets.
enum PaperKeyOnboarding {
    Unregistered
        -> GeneratingKey on BeginPaperKeygen,

    GeneratingKey
        -> Registered on RegisterPaperKeyOk
        -> Unregistered on RegisterPaperKeyErr,

    Registered { key_id: String, initial_cash_micros: NotionalMicros }
        -> Registered on ResetPaperBalance,

    * -> Unregistered on ResetOnboarding,
}

invariant PaperKeyOnboarding {
    Registered {
        initial_cash_micros > 0;
    }
}

// Single unified per-venue link distinguishing public market browsing (live WS or degraded
// REST polling for `BottomBar` `REST POLL` status) from authenticated trading streams.
enum VenueLink {
    Offline
        -> PublicOnly on ConnectPublic
        -> RestPollingPublic on FallbackRestPoll
        -> LiveAuth on ConnectAuth
        -> Reconnecting on LinkFault,

    PublicOnly
        -> LiveAuth on UpgradeAuth
        -> RestPollingPublic on FallbackRestPoll
        -> Reconnecting on LinkFault
        -> Offline on Disconnect,

    RestPollingPublic
        -> PublicOnly on ConnectPublic
        -> LiveAuth on UpgradeAuth
        -> Reconnecting on LinkFault
        -> Offline on Disconnect,

    LiveAuth
        -> PublicOnly on DowngradePublic
        -> RestPollingPublic on FallbackRestPoll
        -> Reconnecting on LinkFault
        -> Offline on Disconnect,

    Reconnecting { attempt: u8 }
        -> PublicOnly on ConnectPublic when attempt < 5
        -> RestPollingPublic on FallbackRestPoll
        -> LiveAuth on ConnectAuth when attempt < 5
        -> Offline on RetryExhausted when attempt >= 5
        -> Offline on Disconnect,

    * -> Offline on ForceDisconnect,
}

invariant VenueLink {
    Reconnecting {
        attempt > 0;
    }
}

// Portfolio margin risk tier driven by exchange risk thresholds.
enum MarginHealth {
    Unknown
        -> Healthy on MetricsHealthy
        -> Warning on MetricsWarning
        -> Critical on MetricsCritical
        -> Liquidating on MetricsLiquidating,

    Healthy { margin_ratio_bps: Bps }
        -> Healthy on MetricsHealthy
        -> Warning on MetricsWarning
        -> Critical on MetricsCritical
        -> Liquidating on MetricsLiquidating,

    Warning { margin_ratio_bps: Bps }
        -> Healthy on MetricsHealthy
        -> Warning on MetricsWarning
        -> Critical on MetricsCritical
        -> Liquidating on MetricsLiquidating,

    Critical { margin_ratio_bps: Bps }
        -> Healthy on MetricsHealthy
        -> Warning on MetricsWarning
        -> Critical on MetricsCritical
        -> Liquidating on MetricsLiquidating,

    Liquidating { margin_ratio_bps: Bps }
        -> Critical on MetricsCritical
        -> Warning on MetricsWarning
        -> Healthy on MetricsHealthy
        -> Liquidating on MetricsLiquidating,

    * -> Unknown on ResetHealth,
}

// Pure validation law for `/portfolio/margin/subaccounts/transfer` (cross subaccounts #0..=63, integer cents).
fn is_valid_subaccount_transfer(
    from_subaccount: SubaccountId,
    to_subaccount: SubaccountId,
    amount_cents: i64,
    available_cents: i64,
) -> bool =
    from_subaccount <= 63
        && to_subaccount <= 63
        && from_subaccount != to_subaccount
        && amount_cents > 0
        && amount_cents <= available_cents;

// Coordinated session boundary per active (tenant, venue).
// Exhaustively verified by `specc verify` for zero-custody, paper onboarding,
// subaccount collateral transfer, private margin telemetry, and settings-write safety.
system SessionCoordinator {
    tenant_id: TenantId,
    venue: VenueId,
    vault: VaultSession = Locked,
    venue_link: VenueLink = Offline,
    margin: MarginHealth = Unknown,
    kill_switch: KillSwitch = Armed,
    paper_onboarding: PaperKeyOnboarding = Unregistered,
    risk_prefs: SavedDraft<RiskPrefs>,
    transfer_form: DraftSubmit<SubaccountTransferDraft, ValidSubaccountTransfer> = Empty,

    // --- Public browsing & degraded REST polling (allowed while Vault is Locked) ---

    atomic ConnectPublicMarketData {
        venue_link: Offline -> PublicOnly on ConnectPublic;
    }

    atomic DisconnectPublicMarketData {
        require venue_link == PublicOnly || venue_link == RestPollingPublic;
        venue_link: * -> Offline on Disconnect;
    }

    atomic FallbackToRestPolling {
        require venue_link != RestPollingPublic;
        venue_link: * -> RestPollingPublic on FallbackRestPoll;
        margin:     * -> Unknown           on ResetHealth;
    }

    atomic UpgradeRestPollToPublic {
        venue_link: RestPollingPublic -> PublicOnly on ConnectPublic;
    }

    atomic UpgradeRestPollToAuth {
        require vault is Unlocked;
        venue_link: RestPollingPublic -> LiveAuth on UpgradeAuth;
    }

    atomic DropLinkToReconnect {
        require venue_link == PublicOnly
            || venue_link == RestPollingPublic
            || venue_link == LiveAuth;
        venue_link: * -> Reconnecting on LinkFault;
        margin:     * -> Unknown      on ResetHealth;
    }

    atomic RecoverPublicLink {
        venue_link: Reconnecting -> PublicOnly on ConnectPublic;
    }

    atomic RecoverAuthLink {
        require vault is Unlocked;
        venue_link: Reconnecting -> LiveAuth on ConnectAuth;
    }

    atomic ExhaustLinkRetries {
        venue_link: Reconnecting -> Offline on RetryExhausted;
        margin:     * -> Unknown            on ResetHealth;
    }

    // --- 1-click paper venue onboarding & `$100k` reset ---

    atomic BeginPaperKeygen {
        require vault == Locked;
        paper_onboarding: Unregistered -> GeneratingKey on BeginPaperKeygen;
    }

    atomic CompletePaperKeygen {
        paper_onboarding: GeneratingKey -> Registered on RegisterPaperKeyOk;
        vault:            Locked        -> KeyLoaded  on LoadKey;
    }

    atomic FailPaperKeygen {
        paper_onboarding: GeneratingKey -> Unregistered on RegisterPaperKeyErr;
    }

    atomic ResetPaperAccount {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        paper_onboarding: Registered -> Registered on ResetPaperBalance;
        margin:           *          -> Unknown    on ResetHealth;
        transfer_form:    *          -> Empty      on Reset;
    }

    // --- Zero-custody vault lifecycle ---

    atomic LoadVaultKey {
        require paper_onboarding == Unregistered;
        vault: Locked -> KeyLoaded on LoadKey;
    }

    atomic ReloadVaultKey {
        vault: KeyLoaded -> KeyLoaded on LoadKey;
    }

    atomic SubmitVaultVerify {
        vault: KeyLoaded -> Verifying on BeginVerify;
    }

    atomic VaultVerifiedUpgradeLink {
        require venue_link == PublicOnly || venue_link == RestPollingPublic;
        vault:      Verifying -> Unlocked on VerifyOk;
        venue_link: *         -> LiveAuth on UpgradeAuth;
    }

    atomic VaultVerifiedConnectLink {
        require venue_link == Offline;
        vault:      Verifying -> Unlocked on VerifyOk;
        venue_link: Offline   -> LiveAuth on ConnectAuth;
    }

    atomic VaultVerifiedWhileReconnecting {
        require venue_link is Reconnecting;
        vault: Verifying -> Unlocked on VerifyOk;
    }

    atomic VaultVerifyFailed {
        vault: Verifying -> KeyLoaded on VerifyRejected;
    }

    atomic ExpireVaultSession {
        require !(risk_prefs is Saving);
        vault:         Unlocked -> KeyLoaded on SessionExpired;
        venue_link:    *        -> Offline   on ForceDisconnect;
        margin:        *        -> Unknown   on ResetHealth;
        transfer_form: *        -> Empty     on Reset;
    }

    // User clicks `Lock` while live: zeroizes local signer, downgrades private WS
    // to public market browsing, hides margin telemetry, and clears paper & transfer state.
    atomic LockVaultToPublic {
        require !(risk_prefs is Saving);
        vault:            *        -> Locked       on WipeKey;
        venue_link:       LiveAuth -> PublicOnly   on DowngradePublic;
        margin:           *        -> Unknown      on ResetHealth;
        paper_onboarding: *        -> Unregistered on ResetOnboarding;
        transfer_form:    *        -> Empty        on Reset;
    }

    // Cancelling or clearing a pending vault unlock while browsing publicly preserves
    // `PublicOnly` / `RestPollingPublic` market data without dropping the feed offline.
    atomic ClearPendingVaultKey {
        require vault is KeyLoaded || vault is Verifying;
        vault:            * -> Locked       on WipeKey;
        paper_onboarding: * -> Unregistered on ResetOnboarding;
    }

    // Emergency / full key wipe: atomically drops link offline, clears private margin metrics,
    // wipes ephemeral paper onboarding state, and clears any active subaccount transfer draft.
    atomic WipeVaultKey {
        require !(risk_prefs is Saving);
        vault:            * -> Locked       on WipeKey;
        venue_link:       * -> Offline      on ForceDisconnect;
        margin:           * -> Unknown      on ResetHealth;
        paper_onboarding: * -> Unregistered on ResetOnboarding;
        transfer_form:    * -> Empty        on Reset;
    }

    // Emergency key wipe is NEVER blocked when a risk-preferences save is in flight.
    atomic WipeVaultWhileSavingRiskPrefs {
        vault:            *      -> Locked       on WipeKey;
        venue_link:       *      -> Offline      on ForceDisconnect;
        margin:           *      -> Unknown      on ResetHealth;
        paper_onboarding: *      -> Unregistered on ResetOnboarding;
        risk_prefs:       Saving -> SaveFailed   on SaveErr;
        transfer_form:    *      -> Empty        on Reset;
    }

    // --- Kill switch (`self::account::KillSwitch`) ---

    atomic TripKillSwitch {
        kill_switch: Armed -> Tripped on ManualTrip;
    }

    atomic TripKillSwitchDailyLoss {
        kill_switch: Armed -> Tripped on DailyLossBreached;
    }

    atomic TripKillSwitchReconcileAnomaly {
        kill_switch: Armed -> Tripped on ReconcileAnomaly;
    }

    atomic ReArmKillSwitch {
        require vault is Unlocked;
        kill_switch: Tripped -> Armed on OperatorReset;
    }

    // --- Private margin updates (strictly gated on LiveAuth + Unlocked) ---

    atomic UpdateMarginHealthy {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        margin: * -> Healthy on MetricsHealthy;
    }

    atomic UpdateMarginWarning {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        margin: * -> Warning on MetricsWarning;
    }

    atomic UpdateMarginCritical {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        margin: * -> Critical on MetricsCritical;
    }

    atomic UpdateMarginLiquidating {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        margin: * -> Liquidating on MetricsLiquidating;
    }

    // --- Subaccount collateral transfer (`std::ui::DraftSubmit`) ---

    atomic OpenTransferForm {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        transfer_form: Empty -> Editing on Seed;
    }

    atomic EditTransferDraft {
        transfer_form: Editing -> Editing on Edit;
    }

    atomic ValidateTransferDraft {
        transfer_form: Editing -> Valid on Validate;
    }

    atomic RejectTransferDraft {
        transfer_form: Editing -> Invalid on RejectDraft;
    }

    atomic ReeditValidTransfer {
        transfer_form: Valid -> Editing on Edit;
    }

    atomic InvalidateTransferDraft {
        transfer_form: Valid -> Invalid on Invalidate;
    }

    atomic ReeditInvalidTransfer {
        transfer_form: Invalid -> Editing on Edit;
    }

    atomic SubmitSubaccountTransfer {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        transfer_form: Valid -> Submitting on Submit;
    }

    atomic SubaccountTransferSucceeded {
        transfer_form: Submitting -> Editing on SubmitOk;
        margin:        *          -> Unknown on ResetHealth;
    }

    atomic SubaccountTransferFailed {
        transfer_form: Submitting -> Invalid on SubmitErr;
    }

    atomic CloseTransferForm {
        require !(transfer_form is Submitting);
        transfer_form: * -> Empty on Reset;
    }

    // --- Risk preferences editor (`std::ui::SavedDraft`) ---

    atomic SyncSavedRiskPrefs {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        risk_prefs: Clean -> Clean on SyncSaved;
    }

    atomic EditRiskPrefs {
        risk_prefs: Clean -> Dirty on EditDraft;
    }

    atomic ContinueEditRiskPrefs {
        risk_prefs: Dirty -> Dirty on EditDraft;
    }

    atomic DiscardRiskPrefs {
        risk_prefs: Dirty -> Clean on Discard;
    }

    atomic SaveRiskPrefs {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        risk_prefs: Dirty -> Saving on Save;
    }

    atomic RiskPrefsSaved {
        risk_prefs: Saving -> Clean on SaveOk;
    }

    atomic RiskPrefsSaveFailed {
        risk_prefs: Saving -> SaveFailed on SaveErr;
    }

    atomic ReeditFailedRiskPrefs {
        risk_prefs: SaveFailed -> Dirty on EditDraft;
    }

    atomic RetrySaveRiskPrefs {
        require vault is Unlocked;
        require venue_link == LiveAuth;
        risk_prefs: SaveFailed -> Saving on RetrySave;
    }

    atomic DiscardFailedRiskPrefs {
        risk_prefs: SaveFailed -> Clean on Discard;
    }
}

invariant SessionCoordinator {
    // Private authenticated WS link can NEVER run unless the local signer is Unlocked.
    !(!(vault is Unlocked) && venue_link == LiveAuth);

    // Private margin health is NEVER displayed while locked or disconnected from LiveAuth.
    !(!(vault is Unlocked) && margin != Unknown);
    !(venue_link != LiveAuth && margin != Unknown);

    // Paper onboarding stays strictly synchronized with vault custody.
    !(paper_onboarding == GeneratingKey && vault != Locked);
    !(vault == Locked && paper_onboarding is Registered);

    // Risk preferences can NEVER be persisted without an unlocked signer.
    !(!(vault is Unlocked) && risk_prefs is Saving);

    // Subaccount collateral transfer can NEVER be submitted (or left open) without an unlocked signer.
    !(!(vault is Unlocked) && transfer_form is Submitting);
    !(!(vault is Unlocked) && transfer_form != Empty);
}
