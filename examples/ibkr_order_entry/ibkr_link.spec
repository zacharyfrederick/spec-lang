// IBKR TWS socket + upstream link state (TWS 1100 link lost, 1101 data lost, 1102 restored).

use std::net::Connection;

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

system BrokerConnection {
    socket: Connection = Disconnected,
    link: IbkrLink = Down,
}

invariant BrokerConnection {
    // Cannot claim IBKR upstream link is Up when the TWS socket is Disconnected or Closed
    !(socket == Disconnected && link == Up);
    !(socket == Closed && link == Up);
}
