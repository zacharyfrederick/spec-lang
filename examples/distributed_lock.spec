// Lease-based distributed lock with strictly monotonic fencing tokens.

type ResourceKey {
    namespace: String,
    key: String,
}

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

system DistributedLock {
    resource: ResourceKey,
    lease: Lease,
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

effect write_lease_store(key: String, owner: String, token: u64, ttl_ms: u64) -> Result<(), String> implement;
effect notify_fenced(owner: String, token: u64) -> Result<(), String> implement;
