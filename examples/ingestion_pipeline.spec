// Rate-limited ingestion pipeline composing std::resilience::CircuitBreaker and std::flow::Job.

use std::resilience::CircuitBreaker;
use std::flow::Job;

system IngestionPipeline {
    breaker: CircuitBreaker,
    job: Job<String, Vec<String>>,
}

effect fetch_url(url: String) -> Result<String, String> implement;
fn parse_html(html: String) -> Result<Vec<String>, String> implement;
effect upsert_rows(hash: String, rows: Vec<String>) -> Result<(), String> implement;
