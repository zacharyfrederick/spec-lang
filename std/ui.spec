// std::ui — Reusable frontend UX state machines for input focus, pointer capture,
// epoch-guarded async fetches, live feeds, forms, saved settings, optimistic mutations,
// armed confirmations, and streaming viewports.

enum InputFocus<M> {
    Canvas
        -> TextInput on FocusInput
        -> Modal on OpenModal,

    TextInput
        -> Canvas on BlurInput
        -> Modal on OpenModal,

    Modal { kind: M }
        -> Canvas on CloseModal
        -> Modal on SwitchModal,

    * -> Canvas on ResetFocus,
}

enum PointerCapture<T> {
    Idle
        -> Capturing on Grab,

    Capturing { target: T }
        -> Capturing on Move
        -> Idle on Release
        -> Idle on Cancel,

    * -> Idle on ForceRelease,
}

enum EpochFetch<T> {
    Empty
        -> Loading on Fetch,

    Loading { epoch: u64 }
        -> Ready on Resolve
        -> Loading on Fetch
        -> Failed on Reject,

    Ready { epoch: u64, data: T }
        -> Ready on LiveTick
        -> Refreshing on Refresh
        -> Loading on Fetch,

    Refreshing { epoch: u64, data: T }
        -> Ready on Resolve
        -> Ready on RefreshFailed
        -> Loading on Fetch,

    Failed { epoch: u64, reason: String }
        -> Loading on Fetch,

    * -> Empty on Clear,
}

enum SyncedFeed<T> {
    Empty
        -> Syncing on StartSync,

    Syncing { epoch: u64 }
        -> Live on SnapshotReady
        -> Syncing on StartSync
        -> Failed on SyncError,

    Live { epoch: u64, seq: u64, data: T }
        -> Live on ApplyDelta
        -> Syncing on StartSync
        -> Stale on TripStale,

    Stale { epoch: u64, reason: String }
        -> Syncing on StartSync
        -> Failed on SyncError,

    Failed { epoch: u64, reason: String }
        -> Syncing on StartSync,

    * -> Empty on ClearFeed,
}

enum DraftSubmit<Draft, Intent> {
    Empty
        -> Editing on Seed,

    Editing { draft: Draft }
        -> Editing on Edit
        -> Valid on Validate
        -> Invalid on RejectDraft,

    Valid { draft: Draft, intent: Intent }
        -> Editing on Edit
        -> Invalid on Invalidate
        -> Submitting on Submit,

    Invalid { draft: Draft, reason: String }
        -> Editing on Edit
        -> Valid on Validate,

    Submitting { draft: Draft, intent: Intent, client_id: String }
        -> Editing on SubmitOk
        -> Invalid on SubmitErr,

    * -> Empty on Reset,
}

enum SavedDraft<T> {
    Clean { saved: T }
        -> Dirty on EditDraft
        -> Clean on SyncSaved,

    Dirty { saved: T, draft: T }
        -> Dirty on EditDraft
        -> Clean on Discard
        -> Saving on Save,

    Saving { saved: T, draft: T }
        -> Clean on SaveOk
        -> SaveFailed on SaveErr,

    SaveFailed { saved: T, draft: T, reason: String }
        -> Dirty on EditDraft
        -> Saving on RetrySave
        -> Clean on Discard,
}

enum Optimistic<T> {
    Synced { value: T }
        -> Pending on ApplyOptimistic
        -> Synced on ExternalUpdate,

    Pending { prev: T, optimistic: T, req_id: u64 }
        -> Synced on Confirm
        -> RolledBack on Reject,

    RolledBack { prev: T, reason: String }
        -> Synced on Dismiss
        -> Pending on Retry,
}

enum ArmedCommit<Target> {
    Disarmed
        -> Armed on Arm,

    Armed
        -> Confirming on Stage
        -> Disarmed on Disarm,

    Confirming { target: Target }
        -> Armed on Commit
        -> Armed on Cancel
        -> Disarmed on Disarm,

    * -> Disarmed on SafetyDisarm,
}

enum StreamViewport {
    Following { window: u32, min_window: u32, max_window: u32 }
        -> Following on Zoom
        -> Pinned on PanBack,

    Pinned { offset: u32, window: u32, min_window: u32, max_window: u32 }
        -> Pinned on PanBack
        -> Pinned on Zoom
        -> Following on SnapToLatest,
}

invariant EpochFetch {
    Loading {
        epoch > 0;
    }

    Ready {
        epoch > 0;
    }

    Refreshing {
        epoch > 0;
    }

    Failed {
        epoch > 0;
    }

    Loading -> Loading {
        next.epoch > prev.epoch;
    }

    Ready -> Ready on LiveTick {
        next.epoch == prev.epoch;
    }

    Ready -> Loading {
        next.epoch > prev.epoch;
    }

    Ready -> Refreshing {
        next.epoch > prev.epoch;
    }

    Refreshing -> Loading {
        next.epoch > prev.epoch;
    }

    Failed -> Loading {
        next.epoch > prev.epoch;
    }

    Loading -> Ready {
        next.epoch == prev.epoch;
    }

    Loading -> Failed {
        next.epoch == prev.epoch;
    }

    Refreshing -> Ready on Resolve {
        next.epoch == prev.epoch;
    }

    Refreshing -> Ready on RefreshFailed {
        next.epoch <= prev.epoch;
    }
}

invariant SyncedFeed {
    Syncing {
        epoch > 0;
    }

    Live {
        epoch > 0;
    }

    Stale {
        epoch > 0;
    }

    Failed {
        epoch > 0;
    }

    Syncing -> Syncing {
        next.epoch > prev.epoch;
    }

    Live -> Syncing {
        next.epoch > prev.epoch;
    }

    Stale -> Syncing {
        next.epoch > prev.epoch;
    }

    Failed -> Syncing {
        next.epoch > prev.epoch;
    }

    Syncing -> Live {
        next.epoch == prev.epoch;
    }

    Syncing -> Failed {
        next.epoch == prev.epoch;
    }

    Live -> Live {
        next.epoch == prev.epoch;
        next.seq > prev.seq;
    }

    Live -> Stale {
        next.epoch == prev.epoch;
    }
}

invariant Optimistic {
    Pending {
        req_id > 0;
    }
}

invariant StreamViewport {
    Following {
        min_window > 0;
        max_window >= min_window;
        window >= min_window;
        window <= max_window;
    }

    Pinned {
        min_window > 0;
        max_window >= min_window;
        window >= min_window;
        window <= max_window;
        offset > 0;
    }
}
