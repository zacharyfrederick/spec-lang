// std::resilience — Reusable reliability & traffic-shaping state machines.

enum Retrying<Req, Res> {
    Idle
        -> InFlight on Start,

    InFlight { req: Req, attempt: u8 }
        -> Succeeded on Ok
        -> Waiting on TransientErr when attempt < 3
        -> DeadLetter on FatalErr
        -> DeadLetter on TransientErr when attempt >= 3,

    Waiting { req: Req, attempt: u8, retry_at: u64 }
        -> InFlight on RetryDue,

    Succeeded { res: Res } -> !,

    DeadLetter { req: Req, reason: String }
        -> InFlight on ManualReplay,
}

enum CircuitBreaker {
    Closed { failures: u8 }
        -> Closed on Success
        -> Closed on Failure when failures < 4
        -> Open on Failure when failures >= 4,

    Open { opens_at: u64 }
        -> HalfOpen on CooldownElapsed,

    HalfOpen
        -> Closed on Success
        -> Open on Failure,
}

enum TokenBucket {
    Ready { tokens: u64, capacity: u64 }
        -> Ready on Consume when tokens > 1
        -> Throttled on Consume when tokens == 1
        -> Ready on Refill,

    Throttled { capacity: u64 }
        -> Ready on Refill,
}

enum Bulkhead {
    Available { in_flight: u64, limit: u64 }
        -> Available on Acquire when in_flight + 1 < limit
        -> Saturated on Acquire when in_flight + 1 == limit
        -> Available on Release when in_flight > 0,

    Saturated { limit: u64 }
        -> Available on Release,
}

invariant TokenBucket {
    Ready {
        tokens > 0;
        tokens <= capacity;
        capacity > 0;
    }

    Throttled {
        capacity > 0;
    }
}

invariant Bulkhead {
    Available {
        limit > 0;
        in_flight < limit;
    }

    Saturated {
        limit > 0;
    }
}
