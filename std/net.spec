// std::net — Reusable connection lifecycle and ordered stream cursor state machines.

enum Connection {
    Disconnected
        -> Connecting on Connect
        -> Closed on Close,

    Connecting { attempt: u8 }
        -> Connected on ConnectedOk
        -> Reconnecting on ConnectFailed when attempt < 5
        -> Closed on ConnectFailed when attempt >= 5
        -> Closed on Close,

    Connected { session_id: String }
        -> Reconnecting on Dropped
        -> Closed on Close,

    Reconnecting { attempt: u8 }
        -> Connecting on Retry when attempt < 5
        -> Closed on Retry when attempt >= 5
        -> Closed on Close,

    Closed -> !,
}

enum StreamCursor {
    Idle
        -> Syncing on StartSync,

    Syncing
        -> Live on Synced
        -> Idle on Reset,

    Live { seq: u64 }
        -> Live on Message
        -> GapDetected on OutOfOrder
        -> Closed on Close,

    GapDetected { expected: u64 }
        -> Syncing on Resync
        -> Closed on Close,

    Closed -> !,
}

enum Subscription {
    Unsubscribed
        -> Subscribing on Subscribe,

    Subscribing { watchers: u64 }
        -> Live on FirstTick
        -> Unsubscribed on Unsubscribe when watchers == 0
        -> Failed on SubscribeErr,

    Live { watchers: u64, last_seq: u64 }
        -> Live on Tick
        -> Stale on FeedStale
        -> Subscribing on Resubscribe
        -> Unsubscribed on Unsubscribe when watchers == 0,

    Stale { watchers: u64, last_seq: u64 }
        -> Live on Tick
        -> Subscribing on Resubscribe
        -> Unsubscribed on Unsubscribe when watchers == 0,

    Failed { reason: String }
        -> Subscribing on Retry
        -> Unsubscribed on Unsubscribe,
}

invariant StreamCursor {
    Live -> Live {
        next.seq > prev.seq;
    }
}

invariant Subscription {
    Live -> Live {
        next.last_seq > prev.last_seq;
    }
}
