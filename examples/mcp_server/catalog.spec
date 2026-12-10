// examples/mcp_server/catalog.spec — Dynamic capability registries (`tools`/`resources`/`prompts`
// `list_changed` coalescing), resumable Streamable HTTP SSE streams (`Last-Event-ID`), and
// per-resource subscription + versioned content cache coordination.

use std::net::Subscription;
use std::sync::VersionedCache;
use self::types::{ResourceDescriptor, ResourceUri};

// Versioned catalog sync for `notifications/{tools,resources,prompts}/list_changed`.
// Coalesces rapid mutations while a notification is in flight and strictly increments `version`.
enum RegistrySync {
    Clean { version: u64 }
        -> Dirty on MutateCatalog,

    Dirty { version: u64 }
        -> Dirty on MutateCatalog
        -> Notifying on EmitListChanged,

    Notifying { version: u64 }
        -> Clean on NotifyAck
        -> Dirty on MutateCatalog,
}

invariant RegistrySync {
    Clean -> Dirty on MutateCatalog {
        next.version > prev.version;
    }

    Dirty -> Dirty on MutateCatalog {
        next.version > prev.version;
    }

    Dirty -> Notifying on EmitListChanged {
        next.version == prev.version;
    }

    Notifying -> Clean on NotifyAck {
        next.version == prev.version;
    }

    Notifying -> Dirty on MutateCatalog {
        next.version > prev.version;
    }
}

// MCP Streamable HTTP resumable SSE notification channel with strictly monotonic event IDs.
enum SseEventStream {
    Closed
        -> Open on OpenSse,

    Open { last_event_id: u64 }
        -> Open on EmitEvent
        -> Resuming on SseDisconnect
        -> Closed on CloseSse,

    Resuming { last_event_id: u64 }
        -> Open on ResumeWithLastEventId
        -> Closed on CloseSse,
}

invariant SseEventStream {
    Open -> Open on EmitEvent {
        next.last_event_id > prev.last_event_id;
    }

    Open -> Resuming on SseDisconnect {
        next.last_event_id == prev.last_event_id;
    }

    Resuming -> Open on ResumeWithLastEventId {
        next.last_event_id >= prev.last_event_id;
    }
}

// Per-URI watched resource combining metadata, versioned content cache, and subscription FSM.
type WatchedResource {
    uri: ResourceUri,
    descriptor: ResourceDescriptor,
    cache: VersionedCache<String>,
    subscription: Subscription,
}

// Coordinates catalog `list_changed` emissions, resumable SSE transport, and resource subscription
// notifications so updates are never emitted onto a disconnected stream.
system ResourceSyncCoordinator {
    sse: SseEventStream = Closed,
    registry: RegistrySync,
    subscription: Subscription = Unsubscribed,

    // --- SSE channel lifecycle ---

    atomic OpenStream {
        sse: Closed -> Open on OpenSse;
    }

    atomic DisconnectStream {
        require !(registry is Notifying);
        require !(subscription is Live);
        sse: Open -> Resuming on SseDisconnect;
    }

    atomic DisconnectStreamWithLiveSub {
        require !(registry is Notifying);
        sse:          Open -> Resuming on SseDisconnect;
        subscription: Live -> Stale    on FeedStale;
    }

    atomic ResumeStream {
        sse: Resuming -> Open on ResumeWithLastEventId;
    }

    atomic CloseStream {
        require !(registry is Notifying);
        require subscription == Unsubscribed;
        sse: * -> Closed on CloseSse;
    }

    // --- Registry mutations & `list_changed` notification ---

    atomic MutateCleanRegistry {
        registry: Clean -> Dirty on MutateCatalog;
    }

    atomic MutateDirtyRegistry {
        registry: Dirty -> Dirty on MutateCatalog;
    }

    atomic MutateWhileNotifying {
        registry: Notifying -> Dirty on MutateCatalog;
    }

    atomic EmitRegistryListChanged {
        sse:      Open  -> Open      on EmitEvent;
        registry: Dirty -> Notifying on EmitListChanged;
    }

    atomic AckRegistryListChanged {
        registry: Notifying -> Clean on NotifyAck;
    }

    // --- Resource subscription (`resources/subscribe` & `notifications/resources/updated`) ---

    atomic SubscribeResource {
        require sse is Open;
        subscription: Unsubscribed -> Subscribing on Subscribe;
    }

    atomic ActivateSubscription {
        require sse is Open;
        subscription: Subscribing -> Live on FirstTick;
    }

    atomic FailSubscription {
        subscription: Subscribing -> Failed on SubscribeErr;
    }

    atomic RetrySubscription {
        require sse is Open;
        subscription: Failed -> Subscribing on Retry;
    }

    atomic EmitResourceUpdated {
        sse:          Open -> Open on EmitEvent;
        subscription: Live -> Live on Tick;
    }

    atomic RecoverStaleSubscription {
        require sse is Open;
        subscription: Stale -> Live on Tick;
    }

    atomic UnsubscribeResource {
        require subscription is Subscribing || subscription is Live || subscription is Stale || subscription is Failed;
        subscription: * -> Unsubscribed on Unsubscribe;
    }
}

invariant ResourceSyncCoordinator {
    // Never emit `list_changed` unless SSE stream is Open
    !(registry is Notifying && !(sse is Open));

    // A Live resource subscription requires an Open SSE stream
    !(subscription is Live && !(sse is Open));

    // Closing the SSE stream requires all subscriptions to be Unsubscribed
    !(sse == Closed && subscription != Unsubscribed);
}
