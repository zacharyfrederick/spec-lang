// Market data feed: connection lifecycle, ordered sequence cursor, and versioned quote cache.

use std::net::{Connection, StreamCursor};
use std::sync::VersionedCache;

type Quote {
    ticker: String,
    bid: f64,
    ask: f64,
}

system MarketFeed {
    conn: Connection = Disconnected,
    cursor: StreamCursor = Idle,
    quote_cache: VersionedCache<Quote> = Empty,
}

invariant MarketFeed {
    !(conn == Disconnected && cursor == Syncing);
}
