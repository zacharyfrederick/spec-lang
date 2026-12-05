// Trading position with structural stop-loss monotonicity invariants.

enum Position {
    Flat
        -> Long on Buy
        -> Short on Sell,

    Long {
        entry: f64,
        quantity: u64,
        stop: f64,
    }
        -> Long on RaiseStop
        -> Flat on Close,

    Short {
        entry: f64,
        quantity: u64,
        stop: f64,
    }
        -> Short on LowerStop
        -> Flat on Close,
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

effect submit_market_order(ticker: String, quantity: u64) -> Result<String, String> implement;
