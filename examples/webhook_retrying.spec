// Generic retrying state machine composed into a persisted webhook delivery system.

enum Retrying<Req, Res> {
    Idle
        -> InFlight on Start,

    InFlight { req: Req, attempt: u8 }
        -> Succeeded on Ok
        -> Waiting on TransientErr when attempt < MAX_RETRIES
        -> DeadLetter on FatalErr
        -> DeadLetter on TransientErr when attempt >= MAX_RETRIES,

    Waiting { req: Req, attempt: u8, retry_at: u64 }
        -> InFlight when now >= retry_at,

    Succeeded { res: Res } -> !,

    DeadLetter { req: Req, reason: String }
        -> InFlight on ManualReplay,
}

@server
@persist
system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

rule WebhookDelivery {
    delivery enters InFlight => send_http;
}

invariant WebhookDelivery {
    InFlight -> Waiting {
        next.retry_at > 0;
    }
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
