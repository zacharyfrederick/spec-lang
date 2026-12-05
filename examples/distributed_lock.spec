// Lease-based distributed lock built directly on std::sync::Lease.

use std::sync::Lease;

type ResourceKey {
    namespace: String,
    key: String,
}

system DistributedLock {
    resource: ResourceKey,
    lease: Lease,
}

effect write_lease_store(key: String, owner: String, token: u64, ttl_ms: u64) -> Result<(), String> implement;
effect notify_fenced(owner: String, token: u64) -> Result<(), String> implement;
