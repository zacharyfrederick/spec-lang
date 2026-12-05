// API gateway composing TokenBucket, Bulkhead, CircuitBreaker, and Idempotency from std.

use std::resilience::{CircuitBreaker, TokenBucket, Bulkhead};
use std::sync::Idempotency;

type RouteConfig {
    upstream: String,
    timeout_ms: u64,
}

system ApiGateway {
    config: RouteConfig,
    rate_limit: TokenBucket,
    concurrency: Bulkhead,
    breaker: CircuitBreaker,
    dedup: Idempotency<String> = New,
}

effect forward_request(upstream: String, body: String) -> Result<String, String> implement;
fn extract_idempotency_key(headers: Vec<String>) -> Option<String> implement;
