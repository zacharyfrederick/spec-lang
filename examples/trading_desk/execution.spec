// Order execution: idempotent dispatch, retries, two-phase settlement, and stop-monotonic positions.

use std::resilience::Retrying;
use std::sync::{Idempotency, TwoPhaseCommit};

enum Position {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long { entry: f64, quantity: u64, stop: f64 }
        -> Long on RaiseStop when quantity > 0
        -> Closed on Close,

    Short { entry: f64, quantity: u64, stop: f64 }
        -> Short on LowerStop when quantity > 0
        -> Closed on Close,

    Closed -> !,
}

system OrderTicket {
    idempotency_key: String,
    dedup: Idempotency<String> = New,
    dispatch: Retrying<String, String> = Idle,
    settlement: TwoPhaseCommit = Init,
    position: Position = Flat,
}

invariant Position {
    Long {
        quantity > 0;
    }

    Short {
        quantity > 0;
    }

    Long -> Long {
        next.stop >= prev.stop;
    }

    Short -> Short {
        next.stop <= prev.stop;
    }
}

invariant OrderTicket {
    !(settlement == Committed && position == Flat);
}
