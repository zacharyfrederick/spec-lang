// IBKR broker session: TWS socket, upstream 1100/1101/1102 link, ordered event cursor,
// API rate limiter, concurrency bulkhead, and error circuit breaker.
// Coordinated `atomic` steps make `specc verify` prove 0 violations across all reachable states.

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

    atomic BeginConnect {
        socket: Disconnected -> Connecting on Connect;
    }

    atomic CompleteHandshake {
        socket: Connecting -> Connected on ConnectedOk;
        link: Down -> Up on SocketConnected;
    }

    atomic HandleTws1100 {
        link: Up -> LinkLost on Tws1100;
    }

    atomic HandleTws1101 {
        link: LinkLost -> Resubscribing on Tws1101;
    }

    atomic FinishResubscribe {
        link: Resubscribing -> Up on QuotesResubscribed;
    }

    atomic HandleTws1102 {
        link: LinkLost -> Up on Tws1102;
    }

    atomic DropAndClose {
        socket: Connected -> Closed on Close;
        link: Up -> Down on SocketDisconnected;
    }
}

invariant BrokerSession {
    !(socket == Disconnected && link == Up);
    !(socket == Closed && link == Up);
}
