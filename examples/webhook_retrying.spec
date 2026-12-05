// Webhook delivery built directly on std::resilience::Retrying.

use std::resilience::Retrying;

system WebhookDelivery {
    idempotency_key: String,
    delivery: Retrying<String, u16> = Idle,
}

effect send_http(key: String, payload: String) -> Result<u16, String> implement;
