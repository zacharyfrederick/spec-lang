// examples/mcp_server/session.spec — MCP 3-step handshake lifecycle, transport coupling,
// OAuth/mTLS auth state, `ping` heartbeat liveness, and capability negotiation gates.

use std::net::Connection;
use self::types::{ClientName, EpochMs, ProtocolVersion, RequestId, is_supported_protocol_version};

// MCP 3-step session lifecycle:
// 1. Client sends `initialize` -> `Initializing`
// 2. Server returns `InitializeResult`, client sends `notifications/initialized` -> `Ready`
// 3. Server drains in-flight requests to zero before terminal `Closed`
enum SessionLifecycle {
    Uninitialized
        -> Initializing on RecvInitialize
        -> Closed on TransportDrop,

    Initializing { negotiated_version: ProtocolVersion, client_name: ClientName }
        -> Ready on RecvInitialized
        -> Closed on InitRejected
        -> Closed on TransportDrop,

    Ready { negotiated_version: ProtocolVersion, client_name: ClientName, active_requests: u64 }
        -> Ready on RequestStarted
        -> Ready on RequestFinished when active_requests > 0
        -> Draining on BeginShutdown
        -> Closed on TransportDrop,

    Draining { active_requests: u64 }
        -> Draining on RequestFinished when active_requests > 0
        -> Closed on DrainComplete when active_requests == 0
        -> Closed on ForceClose,

    Closed -> !,

    * -> Closed on TransportDrop,
}

invariant SessionLifecycle {
    Initializing {
        is_supported_protocol_version(negotiated_version);
    }

    Ready {
        is_supported_protocol_version(negotiated_version);
    }

    Initializing -> Ready on RecvInitialized {
        next.negotiated_version == prev.negotiated_version;
        next.active_requests == 0;
    }

    Ready -> Ready on RequestStarted {
        next.negotiated_version == prev.negotiated_version;
        next.active_requests == prev.active_requests + 1;
    }

    Ready -> Ready on RequestFinished {
        next.negotiated_version == prev.negotiated_version;
        next.active_requests + 1 == prev.active_requests;
    }

    Ready -> Draining on BeginShutdown {
        next.active_requests == prev.active_requests;
    }

    Draining -> Draining on RequestFinished {
        next.active_requests + 1 == prev.active_requests;
    }
}

// Per-session authentication lifecycle (OAuth 2.1 bearer / mTLS / local stdio trust).
enum AuthState {
    Unauthenticated
        -> Authenticating on PresentCredentials,

    Authenticating
        -> Authenticated on AuthOk
        -> Rejected on AuthDenied,

    Authenticated { subject: String, expires_at_ms: EpochMs, scope_mask: u32 }
        -> Authenticated on RefreshToken
        -> Expired on TokenExpired
        -> Revoked on Revoke,

    Expired
        -> Authenticating on PresentCredentials
        -> Revoked on Revoke,

    Rejected
        -> Authenticating on PresentCredentials
        -> Revoked on Revoke,

    Revoked -> !,
}

invariant AuthState {
    Authenticated {
        expires_at_ms > 0;
    }

    Authenticated -> Authenticated on RefreshToken {
        next.expires_at_ms >= prev.expires_at_ms;
    }
}

// MCP `ping` heartbeat liveness tracker (3 consecutive misses trip `TimedOut`).
enum HeartbeatState {
    Idle
        -> PingSent on SendPing,

    PingSent { ping_id: RequestId, sent_at_ms: EpochMs }
        -> Idle on RecvPong
        -> Missed on PingTimeout,

    Missed { consecutive_misses: u8 }
        -> PingSent on SendPing when consecutive_misses < 3
        -> TimedOut on PingTimeout when consecutive_misses >= 3
        -> Idle on RecvPong,

    TimedOut -> !,

    * -> Idle on ResetHeartbeat,
}

invariant HeartbeatState {
    PingSent {
        ping_id > 0;
    }

    Missed {
        consecutive_misses > 0;
        consecutive_misses <= 3;
    }

    PingSent -> Missed on PingTimeout {
        next.consecutive_misses >= 1;
    }
}

// Negotiated optional capability gate (locked in during `Initializing`, reset on close).
enum CapabilityGate {
    Disabled -> Enabled on EnableCap,
    Enabled -> Disabled on DisableCap,
}

// Coordinated MCP session controller proving:
// - Handshake never advances unless transport is `Connected` and auth is `Authenticated`
// - Optional capabilities (`sampling`, `elicitation`, `subscribe`) are never `Enabled` outside active sessions
// - Heartbeat timeout, auth revocation, or transport closure atomically terminates the session
system SessionCoordinator {
    transport: Connection = Disconnected,
    auth: AuthState = Unauthenticated,
    lifecycle: SessionLifecycle = Uninitialized,
    heartbeat: HeartbeatState = Idle,
    sampling_cap: CapabilityGate = Disabled,
    elicitation_cap: CapabilityGate = Disabled,
    subscribe_cap: CapabilityGate = Disabled,

    // --- Transport & Auth establishment ---

    atomic ConnectStart {
        transport: Disconnected -> Connecting on Connect;
    }

    atomic ConnectOk {
        transport: Connecting -> Connected on ConnectedOk;
    }

    atomic ConnectFailRetry {
        transport: Connecting -> Reconnecting on ConnectFailed;
    }

    atomic ReconnectRetry {
        transport: Reconnecting -> Connecting on Retry;
    }

    atomic PresentAuth {
        require transport is Connected;
        require auth == Unauthenticated || auth == Expired || auth == Rejected;
        auth: * -> Authenticating on PresentCredentials;
    }

    atomic AuthAccepted {
        require transport is Connected;
        auth: Authenticating -> Authenticated on AuthOk;
    }

    atomic AuthRejected {
        auth: Authenticating -> Rejected on AuthDenied;
    }

    atomic RefreshAuth {
        require transport is Connected;
        auth: Authenticated -> Authenticated on RefreshToken;
    }

    atomic ExpireAuth {
        require lifecycle == Uninitialized || lifecycle == Closed;
        auth: Authenticated -> Expired on TokenExpired;
    }

    atomic ExpireAuthAndCloseSession {
        require lifecycle is Initializing || lifecycle is Ready || lifecycle is Draining;
        require heartbeat != TimedOut;
        auth:            Authenticated -> Expired  on TokenExpired;
        lifecycle:       *             -> Closed   on TransportDrop;
        heartbeat:       *             -> Idle     on ResetHeartbeat;
        sampling_cap:    *             -> Disabled on DisableCap;
        elicitation_cap: *             -> Disabled on DisableCap;
        subscribe_cap:   *             -> Disabled on DisableCap;
    }

    atomic RevokeAuthAndTerminate {
        require auth is Authenticated || auth == Expired || auth == Rejected;
        require heartbeat != TimedOut;
        auth:            * -> Revoked  on Revoke;
        transport:       * -> Closed   on Close;
        lifecycle:       * -> Closed   on TransportDrop;
        heartbeat:       * -> Idle     on ResetHeartbeat;
        sampling_cap:    * -> Disabled on DisableCap;
        elicitation_cap: * -> Disabled on DisableCap;
        subscribe_cap:   * -> Disabled on DisableCap;
    }

    // --- 3-step MCP Handshake & Capability Negotiation ---

    atomic BeginInitialize {
        require transport is Connected;
        require auth is Authenticated;
        lifecycle: Uninitialized -> Initializing on RecvInitialize;
    }

    atomic EnableSamplingCap {
        require lifecycle is Initializing;
        sampling_cap: Disabled -> Enabled on EnableCap;
    }

    atomic EnableElicitationCap {
        require lifecycle is Initializing;
        elicitation_cap: Disabled -> Enabled on EnableCap;
    }

    atomic EnableSubscribeCap {
        require lifecycle is Initializing;
        subscribe_cap: Disabled -> Enabled on EnableCap;
    }

    atomic CompleteInitialize {
        require transport is Connected;
        require auth is Authenticated;
        lifecycle: Initializing -> Ready on RecvInitialized;
    }

    atomic RejectInitialize {
        lifecycle:       Initializing -> Closed   on InitRejected;
        sampling_cap:    *            -> Disabled on DisableCap;
        elicitation_cap: *            -> Disabled on DisableCap;
        subscribe_cap:   *            -> Disabled on DisableCap;
    }

    // --- Steady-state request accounting & heartbeat ---

    atomic StartSessionRequest {
        require transport is Connected;
        require auth is Authenticated;
        lifecycle: Ready -> Ready on RequestStarted;
    }

    atomic FinishSessionRequest {
        lifecycle: Ready -> Ready on RequestFinished;
    }

    atomic SendHeartbeatPing {
        require transport is Connected;
        require lifecycle is Ready;
        require heartbeat == Idle || heartbeat is Missed;
        heartbeat: * -> PingSent on SendPing;
    }

    atomic ReceiveHeartbeatPong {
        require heartbeat is PingSent || heartbeat is Missed;
        heartbeat: * -> Idle on RecvPong;
    }

    atomic MissHeartbeat {
        heartbeat: PingSent -> Missed on PingTimeout;
    }

    atomic HeartbeatTimedOut {
        heartbeat:       Missed -> TimedOut on PingTimeout;
        transport:       *      -> Closed   on Close;
        lifecycle:       *      -> Closed   on TransportDrop;
        sampling_cap:    *      -> Disabled on DisableCap;
        elicitation_cap: *      -> Disabled on DisableCap;
        subscribe_cap:   *      -> Disabled on DisableCap;
    }

    // --- Graceful drain & transport drop ---

    atomic BeginSessionDrain {
        require heartbeat != TimedOut;
        lifecycle:       Ready -> Draining on BeginShutdown;
        heartbeat:       *     -> Idle     on ResetHeartbeat;
        sampling_cap:    *     -> Disabled on DisableCap;
        elicitation_cap: *     -> Disabled on DisableCap;
        subscribe_cap:   *     -> Disabled on DisableCap;
    }

    atomic DrainSessionRequest {
        lifecycle: Draining -> Draining on RequestFinished;
    }

    atomic CompleteSessionDrain {
        require heartbeat != TimedOut;
        lifecycle: Draining -> Closed on DrainComplete;
        transport: *        -> Closed on Close;
        heartbeat: *        -> Idle   on ResetHeartbeat;
    }

    atomic DropTransport {
        require heartbeat != TimedOut;
        transport:       * -> Closed   on Close;
        lifecycle:       * -> Closed   on TransportDrop;
        heartbeat:       * -> Idle     on ResetHeartbeat;
        sampling_cap:    * -> Disabled on DisableCap;
        elicitation_cap: * -> Disabled on DisableCap;
        subscribe_cap:   * -> Disabled on DisableCap;
    }
}

invariant SessionCoordinator {
    // Active MCP sessions require both a connected transport and valid authentication
    !((lifecycle is Initializing || lifecycle is Ready) && !(transport is Connected));
    !((lifecycle is Initializing || lifecycle is Ready) && !(auth is Authenticated));

    // Capabilities are never enabled before initialization or after drain/close
    !(sampling_cap == Enabled && !(lifecycle is Initializing || lifecycle is Ready));
    !(elicitation_cap == Enabled && !(lifecycle is Initializing || lifecycle is Ready));
    !(subscribe_cap == Enabled && !(lifecycle is Initializing || lifecycle is Ready));

    // Heartbeat pings only run while session is Ready; timeout forces Closed
    !((heartbeat is PingSent || heartbeat is Missed) && !(lifecycle is Ready));
    !(heartbeat == TimedOut && lifecycle != Closed);
    !(auth == Revoked && lifecycle != Closed);
}
