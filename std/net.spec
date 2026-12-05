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

invariant StreamCursor {
    Live -> Live {
        next.seq > prev.seq;
    }
}
