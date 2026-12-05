// std::flow — Reusable workflow, approval, saga, and background job state machines.

enum Approval<Action> {
    Pending { action: Action }
        -> Approved on Approve
        -> Denied on Deny
        -> Expired on Timeout,

    Approved { action: Action } -> !,
    Denied { reason: String } -> !,
    Expired -> !,
}

enum SagaStep<Out> {
    Pending
        -> Running on Start,

    Running
        -> Committed on Succeed
        -> Failed on Fail,

    Committed { out: Out }
        -> Compensating on Compensate,

    Compensating
        -> Compensated on CompensateOk
        -> Failed on CompensateErr,

    Compensated -> !,
    Failed { reason: String } -> !,
}

enum Job<In, Out> {
    Queued { input: In }
        -> Running on Claim,

    Running { input: In, lease_until: u64 }
        -> Done on Complete
        -> Queued on LeaseExpired
        -> Failed on PermanentError,

    Done { output: Out } -> !,

    Failed { reason: String }
        -> Queued on ManualRetry,
}
