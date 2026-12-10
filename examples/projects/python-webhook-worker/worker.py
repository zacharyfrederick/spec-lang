"""Spec-driven webhook delivery worker built on generated `gen_spec.py`."""

from __future__ import annotations

from collections import deque

from gen_spec import (
    DeliveryReceipt,
    Holes,
    RetryingDeadLetter,
    RetryingEvent,
    RetryingInFlight,
    RetryingSucceeded,
    RetryingWaiting,
    WebhookDelivery,
    WebhookEvent,
    is_retryable_status,
    retrying_state_name,
    transition_retrying,
)
from holes import ScriptedWebhookHoles


def deliver_webhook(event: WebhookEvent, holes: Holes) -> WebhookDelivery:
    """Drive `WebhookDelivery` from `Idle` to `Succeeded` or `DeadLetter`."""
    system = WebhookDelivery.new(event=event)
    attempt = 1

    system.delivery = transition_retrying(
        system.delivery,
        RetryingEvent.START,
        RetryingInFlight(req=event, attempt=attempt),
    )

    while isinstance(system.delivery, RetryingInFlight):
        outcome = holes.send_http(event.url, event.payload)

        if isinstance(outcome, DeliveryReceipt) and 200 <= outcome.status_code < 300:
            system.delivery = transition_retrying(
                system.delivery,
                RetryingEvent.OK,
                RetryingSucceeded(res=outcome),
            )
            break

        retryable = isinstance(outcome, str) or is_retryable_status(outcome.status_code)
        reason = (
            outcome
            if isinstance(outcome, str)
            else f"HTTP {outcome.status_code}"
        )

        if not retryable:
            system.delivery = transition_retrying(
                system.delivery,
                RetryingEvent.FATAL_ERR,
                RetryingDeadLetter(req=event, reason=reason),
            )
            holes.record_dead_letter(event.id, reason)
            break

        if attempt < 3:
            system.delivery = transition_retrying(
                system.delivery,
                RetryingEvent.TRANSIENT_ERR,
                RetryingWaiting(req=event, attempt=attempt, retry_at=attempt * 1000),
            )
            attempt += 1
            system.delivery = transition_retrying(
                system.delivery,
                RetryingEvent.RETRY_DUE,
                RetryingInFlight(req=event, attempt=attempt),
            )
        else:
            system.delivery = transition_retrying(
                system.delivery,
                RetryingEvent.TRANSIENT_ERR,
                RetryingDeadLetter(req=event, reason=reason),
            )
            holes.record_dead_letter(event.id, reason)
            break

    return system


if __name__ == "__main__":
    event = WebhookEvent(
        id="evt_01",
        url="https://hooks.example.com/orders",
        payload='{"order_id": 42}',
    )
    holes = ScriptedWebhookHoles(
        responses=deque(
            [
                DeliveryReceipt(status_code=503),
                DeliveryReceipt(status_code=200),
            ]
        )
    )
    final = deliver_webhook(event, holes)
    print(f"Final state: {retrying_state_name(final.delivery)} -> {final.delivery}")
