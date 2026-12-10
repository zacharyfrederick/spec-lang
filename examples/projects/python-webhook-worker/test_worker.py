"""Unit tests for the spec-driven Python webhook worker."""

from __future__ import annotations

from collections import deque
import unittest

from gen_spec import (
    DeliveryReceipt,
    RetryingDeadLetter,
    RetryingEvent,
    RetryingInFlight,
    RetryingSucceeded,
    TransitionError,
    WebhookEvent,
    transition_retrying,
)
from holes import ScriptedWebhookHoles
from worker import deliver_webhook


class WebhookWorkerTests(unittest.TestCase):
    def _event(self) -> WebhookEvent:
        return WebhookEvent(
            id="evt_42",
            url="https://hooks.example.com/orders",
            payload='{"order_id": 42}',
        )

    def test_retries_transient_503_then_succeeds(self) -> None:
        holes = ScriptedWebhookHoles(
            responses=deque(
                [
                    DeliveryReceipt(status_code=503),
                    "connection reset",
                    DeliveryReceipt(status_code=200),
                ]
            )
        )
        result = deliver_webhook(self._event(), holes)
        self.assertIsInstance(result.delivery, RetryingSucceeded)
        self.assertEqual(holes.dead_letters, [])

    def test_exhausting_three_attempts_routes_to_dead_letter(self) -> None:
        holes = ScriptedWebhookHoles(
            responses=deque(
                [
                    DeliveryReceipt(status_code=503),
                    DeliveryReceipt(status_code=503),
                    DeliveryReceipt(status_code=503),
                ]
            )
        )
        result = deliver_webhook(self._event(), holes)
        self.assertIsInstance(result.delivery, RetryingDeadLetter)
        self.assertEqual(holes.dead_letters, [("evt_42", "HTTP 503")])

    def test_spec_guard_blocks_premature_dead_letter_on_transient_error(self) -> None:
        event = self._event()
        in_flight = RetryingInFlight(req=event, attempt=1)
        with self.assertRaises(TransitionError):
            transition_retrying(
                in_flight,
                RetryingEvent.TRANSIENT_ERR,
                RetryingDeadLetter(req=event, reason="gave up too early"),
            )


if __name__ == "__main__":
    unittest.main()
