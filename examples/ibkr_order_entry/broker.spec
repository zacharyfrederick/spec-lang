// IBKR broker session: TWS socket, upstream 1100/1101/1102 link, ordered event cursor,
// API concurrency bulkhead, and error circuit breaker.

use std::net::{Connection, StreamCursor};
use std::resilience::{Bulkhead, CircuitBreaker, TokenBucket};

enum IbkrLink {
    Down
        -> Up on SocketConnected,

    Up
        -> LinkLost on Tws1100
        -> Down on SocketDisconnected,

    LinkLost
        -> Resubscribing on Tws1101
        -> Up on Tws1102
        -> Down on SocketDisconnected,

    Resubscribing
        -> Up on QuotesResubscribed
        -> LinkLost on Tws1100
        -> Down on SocketDisconnected,
}

system BrokerSession {
    socket: Connection = Disconnected,
    link: IbkrLink = Down,
    event_stream: StreamCursor = Idle,
    api_rate: TokenBucket,
    api_bulkhead: Bulkhead,
    api_breaker: CircuitBreaker,
}

invariant BrokerSession {
    !(socket == Disconnected && link == Up);
    !(socket == Closed && link == Up);
}
