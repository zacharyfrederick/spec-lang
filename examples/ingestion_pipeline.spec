// Rate-limited ingestion pipeline with guarded circuit breaker and lease-expiring worker jobs.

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

enum PageJob {
    Queued { url: String }
        -> Fetching on Claim,

    Fetching { url: String, lease_until: u64 }
        -> Parsed on FetchOk
        -> Queued on LeaseExpired
        -> Failed on PermanentError,

    Parsed { url: String, hash: String }
        -> Committed on UpsertOk
        -> Failed on DbError,

    Committed { hash: String } -> !,

    Failed { url: String, error: String }
        -> Queued on ManualRetry,
}

system IngestionPipeline {
    breaker: CircuitBreaker,
    job: PageJob,
}

effect fetch_url(url: String) -> Result<String, String> implement;
fn parse_html(html: String) -> Result<Vec<String>, String> implement;
effect upsert_rows(hash: String, rows: Vec<String>) -> Result<(), String> implement;
