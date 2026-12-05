// Per-symbol mutation serialization & in-flight guards (from coordinator.py).
// Prevents double-click or bridge+window concurrent mutations on the same ticker.

use std::sync::Idempotency;

enum SymbolLock {
    Unlocked
        -> EntryInFlight on AcquireEntry
        -> ExitInFlight on AcquireExit
        -> StopOpInFlight on AcquireStopOp
        -> FlattenInFlight on AcquireFlatten,

    EntryInFlight { request_id: String }
        -> Unlocked on Release,

    ExitInFlight { campaign_id: String }
        -> Unlocked on Release,

    StopOpInFlight { campaign_id: String }
        -> Unlocked on Release,

    FlattenInFlight { symbol: String }
        -> Unlocked on Release,
}

system SymbolGate {
    symbol: String,
    lock: SymbolLock = Unlocked,
    entry_dedup: Idempotency<String> = New,
}
