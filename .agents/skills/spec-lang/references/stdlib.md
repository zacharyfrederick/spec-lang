# spec-lang Embedded Standard Library (`std::*`)

Inspect any module's exact source at any time with:

```bash
specc std            # List all modules and exports
specc std <module>   # Print full .spec source (resilience | sync | flow | net | ops | ui)
```

---

## `std::resilience`

Reliability, retry, rate-limiting, and concurrency-cap state machines.

| Machine | States (Initial First) | Key Transitions / Guards | Invariants |
| :--- | :--- | :--- | :--- |
| `Retrying<Req, Res>` | `Idle`, `InFlight { req, attempt: u8 }`, `Waiting { req, attempt, retry_at: u64 }`, `Succeeded { res } -> !`, `DeadLetter { req, reason }` | `Start`, `Ok`, `TransientErr` (`attempt < 3` -> `Waiting`, `attempt >= 3` -> `DeadLetter`), `FatalErr`, `RetryDue`, `ManualReplay` | — |
| `CircuitBreaker` | `Closed { failures: u8 }`, `Open { opens_at: u64 }`, `HalfOpen` | `Success`, `Failure` (`failures < 4` -> `Closed`, `failures >= 4` -> `Open`), `CooldownElapsed` | — |
| `TokenBucket` | `Ready { tokens: u64, capacity: u64 }`, `Throttled { capacity: u64 }` | `Consume` (`tokens > 1` -> `Ready`, `tokens == 1` -> `Throttled`), `Refill` | `Ready`: `tokens > 0`, `tokens <= capacity`, `capacity > 0`; `Throttled`: `capacity > 0` |
| `Bulkhead` | `Available { in_flight: u64, limit: u64 }`, `Saturated { limit: u64 }` | `Acquire` (`in_flight + 1 < limit` -> `Available`, `== limit` -> `Saturated`), `Release` (`in_flight > 0`) | `Available`: `limit > 0`, `in_flight < limit`; `Saturated`: `limit > 0` |

## `std::sync`

Distributed coordination, monotonic leases, idempotency, outbox, cache, and 2PC.

| Machine | States (Initial First) | Key Transitions / Guards | Invariants |
| :--- | :--- | :--- | :--- |
| `Lease` | `Unlocked { last_token: u64 }`, `Held { owner, fencing_token: u64, ttl_ms: u64 }`, `Expired { last_token: u64 }` | `Acquire`, `Renew` (`ttl_ms > 0`), `Release`, `LeaseTimeout` | `Held`: `ttl_ms > 0`, `fencing_token > 0`; `Unlocked/Expired -> Held`: `next.fencing_token > prev.last_token`; `Held -> Held`: `next.fencing_token == prev.fencing_token` |
| `Idempotency<Res>` | `New`, `InProgress`, `Completed { res } -> !`, `Failed { reason }` | `Begin`, `Succeed`, `Fail`, `Retry` | — |
| `Outbox<Msg>` | `Pending { msg }`, `Dispatched { msg }`, `Acked -> !`, `DeadLetter { msg, reason }` | `Publish`, `Ack`, `Nack`, `Poison`, `ManualReplay` | — |
| `VersionedCache<T>` | `Empty`, `Loading`, `Fresh { value, version: u64 }`, `Refreshing { value, version: u64 }` | `Fetch`, `LoadOk`, `LoadErr`, `Refresh`, `Evict`, `RefreshOk`, `RefreshErr` | `Refreshing -> Fresh`: `next.version >= prev.version` |
| `TwoPhaseCommit` | `Init`, `Prepared`, `Committed -> !`, `Aborted -> !` | `Prepare`, `Commit`, `Abort` | — |

## `std::flow`

Workflows, human approvals, compensating sagas, and leased background jobs.

| Machine | States (Initial First) | Key Transitions / Guards | Invariants |
| :--- | :--- | :--- | :--- |
| `Approval<Action>` | `Pending { action }`, `Approved { action } -> !`, `Denied { reason } -> !`, `Expired -> !` | `Approve`, `Deny`, `Timeout` | — |
| `SagaStep<Out>` | `Pending`, `Running`, `Committed { out }`, `Compensating`, `Compensated -> !`, `Failed { reason } -> !` | `Start`, `Succeed`, `Fail`, `Compensate`, `CompensateOk`, `CompensateErr` | — |
| `Job<In, Out>` | `Queued { input }`, `Running { input, lease_until: u64 }`, `Done { output } -> !`, `Failed { reason }` | `Claim`, `Complete`, `LeaseExpired`, `PermanentError`, `ManualRetry` | — |

## `std::net`

Network connections, ordered stream cursors, and watcher-guarded subscriptions.

| Machine | States (Initial First) | Key Transitions / Guards | Invariants |
| :--- | :--- | :--- | :--- |
| `Connection` | `Disconnected`, `Connecting { attempt: u8 }`, `Connected { session_id }`, `Reconnecting { attempt: u8 }`, `Closed -> !` | `Connect`, `ConnectedOk`, `ConnectFailed` (`attempt < 5` -> `Reconnecting`, `>= 5` -> `Closed`), `Dropped`, `Retry` (`attempt < 5` -> `Connecting`, `>= 5` -> `Closed`), `Close` | — |
| `StreamCursor` | `Idle`, `Syncing`, `Live { seq: u64 }`, `GapDetected { expected: u64 }`, `Closed -> !` | `StartSync`, `Synced`, `Reset`, `Message`, `OutOfOrder`, `Resync`, `Close` | `Live -> Live`: `next.seq > prev.seq` |
| `Subscription` | `Unsubscribed`, `Subscribing { watchers: u64 }`, `Live { watchers, last_seq: u64 }`, `Stale { watchers, last_seq }`, `Failed { reason }` | `Subscribe`, `FirstTick`, `Tick`, `FeedStale`, `Resubscribe`, `SubscribeErr`, `Retry`, `Unsubscribe` (`watchers == 0` from `Subscribing`/`Live`/`Stale`) | `Live -> Live`: `next.last_seq > prev.last_seq` |

## `std::ops`

Service lifecycle draining and progressive feature rollouts.

| Machine | States (Initial First) | Key Transitions / Guards | Invariants |
| :--- | :--- | :--- | :--- |
| `GracefulShutdown` | `Starting`, `Ready`, `Draining { in_flight: u64 }`, `Stopped -> !` | `StartupOk`, `StartupFailed`, `ShutdownSignal`, `RequestFinished` (`in_flight > 0`), `Complete` (`in_flight == 0`) | `Draining -> Draining`: `next.in_flight < prev.in_flight` |
| `FeatureFlag` | `Draft { key }`, `RollingOut { pct: u8 }`, `Paused { last_pct: u8 }`, `Enabled`, `Archived -> !` | `Publish`, `EnableFull`, `UpdatePct`, `Promote`, `Pause`, `Resume`, `Archive` | `RollingOut`: `pct > 0`, `pct <= 100` |

## `std::ui`

Frontend UX state machines for focus, pointer capture, epoch-guarded fetches, feeds, forms, optimistic updates, armed confirmations, and streaming viewports.

| Machine | States (Initial First) | Wildcard Reset | Key Invariants |
| :--- | :--- | :--- | :--- |
| `InputFocus<M>` | `Canvas`, `TextInput`, `Modal { kind: M }` | `* -> Canvas on ResetFocus` | — |
| `PointerCapture<T>` | `Idle`, `Capturing { target: T }` | `* -> Idle on ForceRelease` | — |
| `EpochFetch<T>` | `Empty`, `Loading { epoch }`, `Ready { epoch, data }`, `Refreshing { epoch, data }`, `Failed { epoch, reason }` | `* -> Empty on Clear` | `epoch > 0`; new fetches/refreshes strictly increase `epoch`; `Resolve`/`Reject` preserve `epoch`; `Refreshing -> Ready on RefreshFailed`: `next.epoch <= prev.epoch` |
| `SyncedFeed<T>` | `Empty`, `Syncing { epoch }`, `Live { epoch, seq, data }`, `Stale { epoch, reason }`, `Failed { epoch, reason }` | `* -> Empty on ClearFeed` | `epoch > 0`; `StartSync` strictly increases `epoch`; `Live -> Live`: same `epoch` and `next.seq > prev.seq` |
| `DraftSubmit<Draft, Intent>` | `Empty`, `Editing { draft }`, `Valid { draft, intent }`, `Invalid { draft, reason }`, `Submitting { intent, client_id }` | `* -> Empty on Reset` | — |
| `SavedDraft<T>` | `Clean { saved }`, `Dirty { saved, draft }`, `Saving { saved, draft }`, `SaveFailed { saved, draft, reason }` | — | — |
| `Optimistic<T>` | `Synced { value }`, `Pending { prev, optimistic, req_id }`, `RolledBack { prev, reason }` | — | `Pending`: `req_id > 0` |
| `ArmedCommit<Target>` | `Disarmed`, `Armed`, `Confirming { target }` | `* -> Disarmed on SafetyDisarm` | — |
| `StreamViewport` | `Following { window, min_window, max_window }`, `Pinned { offset, window, min_window, max_window }` | — | `min_window > 0`, `min_window <= window <= max_window`, `Pinned`: `offset > 0` |
