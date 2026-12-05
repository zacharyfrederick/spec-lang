// Rate-limited ingestion pipeline with circuit breaker and lease-expiring worker jobs.

enum CircuitBreaker {
    Closed { failures: u8 }
        -> Closed on Success
        -> Closed on Failure when failures < 4
        -> Open on Failure when failures >= 4,

    Open { opens_at: u64 }
        -> HalfOpen after 60s,

    HalfOpen
        -> Closed on Success
        -> Open on Failure,
}

@server
@persist
enum PageJob {
    Queued { url: String }
        -> Fetching on Claim,

    Fetching { url: String, lease_until: u64 }
        -> Parsed on FetchOk
        -> Queued when now >= lease_until
        -> Failed on PermanentError,

    Parsed { url: String, hash: String }
        -> Committed on UpsertOk
        -> Failed on DbError,

    Committed { hash: String } -> !,

    Failed { url: String, error: String }
        -> Queued on ManualRetry,
}

system IngestionPipeline {
    breaker: CircuitBreaker = Closed,
    job: PageJob = Queued,
}

rule IngestionPipeline {
    breaker enters Open => pause_claims;
}

effect fetch_url(url: String) -> Result<String, String> implement;
fn parse_html(html: String) -> Result<Vec<String>, String> implement;
effect upsert_rows(hash: String, rows: Vec<String>) -> Result<(), String> implement;
