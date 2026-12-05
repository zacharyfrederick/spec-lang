// Generic retrying state machine composed into a webhook delivery system.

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

system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
