// Runnable Python 3.11+ starter project: Spec-driven Webhook Delivery Worker.
//
// Re-generate Python code after editing this spec:
//   specc build --target python webhook.spec -o gen_spec.py
// Verify generated code matches this spec and was never hand-edited:
//   specc build --target python --check webhook.spec -o gen_spec.py

use std::resilience::Retrying;

type WebhookEvent {
    id: String,
    url: String,
    payload: String,
}

type DeliveryReceipt {
    status_code: u16,
}

system WebhookDelivery {
    event: WebhookEvent,
    delivery: Retrying<WebhookEvent, DeliveryReceipt> = Idle,
}

fn is_retryable_status(status_code: u16) -> bool = status_code >= 500 || status_code == 429;
effect send_http(url: String, payload: String) -> Result<DeliveryReceipt, String> implement;
effect record_dead_letter(event_id: String, reason: String) -> () implement;
