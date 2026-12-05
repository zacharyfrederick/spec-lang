// std::sync — Reusable coordination, locking, and delivery-guarantee state machines.

enum Lease {
    Unlocked { last_token: u64 }
        -> Held on Acquire,

    Held { owner: String, fencing_token: u64, ttl_ms: u64 }
        -> Held on Renew when ttl_ms > 0
        -> Unlocked on Release
        -> Expired on LeaseTimeout,

    Expired { last_token: u64 }
        -> Held on Acquire,
}

enum Idempotency<Res> {
    New
        -> InProgress on Begin,

    InProgress
        -> Completed on Succeed
        -> Failed on Fail,

    Completed { res: Res } -> !,

    Failed { reason: String }
        -> InProgress on Retry,
}

enum Outbox<Msg> {
    Pending { msg: Msg }
        -> Dispatched on Publish,

    Dispatched { msg: Msg }
        -> Acked on Ack
        -> Pending on Nack
        -> DeadLetter on Poison,

    Acked -> !,

    DeadLetter { msg: Msg, reason: String }
        -> Pending on ManualReplay,
}

enum VersionedCache<T> {
    Empty
        -> Loading on Fetch,

    Loading
        -> Fresh on LoadOk
        -> Empty on LoadErr,

    Fresh { value: T, version: u64 }
        -> Refreshing on Refresh
        -> Empty on Evict,

    Refreshing { value: T, version: u64 }
        -> Fresh on RefreshOk
        -> Fresh on RefreshErr,
}

enum TwoPhaseCommit {
    Init
        -> Prepared on Prepare
        -> Aborted on Abort,

    Prepared
        -> Committed on Commit
        -> Aborted on Abort,

    Committed -> !,
    Aborted -> !,
}

invariant VersionedCache {
    Refreshing -> Fresh {
        next.version >= prev.version;
    }
}

invariant Lease {
    Held {
        ttl_ms > 0;
        fencing_token > 0;
    }

    Unlocked -> Held {
        next.fencing_token > prev.last_token;
    }

    Expired -> Held {
        next.fencing_token > prev.last_token;
    }

    Held -> Held {
        next.fencing_token == prev.fencing_token;
    }
}
