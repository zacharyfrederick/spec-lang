"""Concrete Holes implementation for the Python webhook worker example."""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field

from gen_spec import DeliveryReceipt


@dataclass
class ScriptedWebhookHoles:
    """Deterministic Holes implementation suitable for local runs and unit tests."""

    responses: deque[DeliveryReceipt | str] = field(default_factory=deque)
    dead_letters: list[tuple[str, str]] = field(default_factory=list)

    def send_http(self, url: str, payload: str) -> DeliveryReceipt | str:
        if self.responses:
            return self.responses.popleft()
        return DeliveryReceipt(status_code=200)

    def record_dead_letter(self, event_id: str, reason: str) -> None:
        self.dead_letters.append((event_id, reason))
