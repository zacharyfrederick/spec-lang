// examples/mcp_server/server.spec — Top-level Model Context Protocol (MCP) server specification.
// Composes session lifecycle, request/cancellation/approval execution, catalog/subscription sync,
// resilience guards (`Bulkhead`, `TokenBucket`, `CircuitBreaker`, `GracefulShutdown`, `Outbox`),
// collection invariants across registries & in-flight requests, and the full typed Holes boundary.

use std::ops::GracefulShutdown;
use std::resilience::{Bulkhead, CircuitBreaker, TokenBucket};
use std::sync::{Idempotency, Outbox};
use self::types::{
    AuditRecord, ClientCapabilities, Cursor, ElicitationPrompt, ElicitationResponse, LogLevel,
    ProgressUpdate, PromptDescriptor, PromptName, ProtocolVersion, RequestId, ResourceDescriptor,
    ResourceUri, RootDescriptor, RpcErrorCode, RpcRequest, RpcResponse, SamplingRequest,
    ServerCapabilities, ServerInfo, SessionId, ToolCallRequest, ToolCallResult, ToolDescriptor,
    ToolName, TransportKind,
};
use self::session::{AuthState, SessionLifecycle};
use self::requests::InFlightRequest;
use self::catalog::{RegistrySync, WatchedResource};

// Finite dispatch admission gate verified exhaustively by `specc verify`:
// Proves that a request can never enter `Running` unless the server is `Ready`, the MCP session
// is `Ready`, rate limits are not `Throttled`, bulkhead is not `Saturated`, and the upstream
// circuit breaker is not `Open`.
system McpDispatchGate {
    shutdown: GracefulShutdown = Starting,
    session: SessionLifecycle = Uninitialized,
    rate_limit: TokenBucket,
    concurrency: Bulkhead,
    breaker: CircuitBreaker,
    active_call: InFlightRequest,

    // --- Server & session startup ---

    atomic ServerStartupOk {
        shutdown: Starting -> Ready on StartupOk;
    }

    atomic ServerStartupFail {
        require active_call is Failed || active_call is Cancelled || active_call is Responded;
        shutdown: Starting -> Stopped on StartupFailed;
        session:  *        -> Closed  on TransportDrop;
    }

    atomic SessionInitStart {
        require shutdown == Ready;
        session: Uninitialized -> Initializing on RecvInitialize;
    }

    atomic SessionInitComplete {
        require shutdown == Ready;
        session: Initializing -> Ready on RecvInitialized;
    }

    // --- Admission-gated request dispatch ---

    atomic AdmitRequestKeepCapacity {
        require shutdown == Ready;
        require session is Ready;
        require breaker is Closed || breaker == HalfOpen;
        rate_limit:  Ready     -> Ready     on Consume;
        concurrency: Available -> Available on Acquire;
        session:     Ready     -> Ready     on RequestStarted;
        active_call: Pending   -> Running   on BeginExec;
    }

    atomic AdmitRequestThrottleAndSaturate {
        require shutdown == Ready;
        require session is Ready;
        require breaker is Closed || breaker == HalfOpen;
        rate_limit:  Ready     -> Throttled on Consume;
        concurrency: Available -> Saturated on Acquire;
        session:     Ready     -> Ready     on RequestStarted;
        active_call: Pending   -> Running   on BeginExec;
    }

    atomic RefillRateLimit {
        require rate_limit is Ready || rate_limit is Throttled;
        rate_limit: * -> Ready on Refill;
    }

    atomic FinishCallOk {
        require concurrency is Available || concurrency is Saturated;
        require breaker is Closed || breaker == HalfOpen;
        active_call: Running -> Responded on SendResult;
        session:     Ready   -> Ready     on RequestFinished;
        concurrency: *       -> Available on Release;
        breaker:     *       -> Closed    on Success;
    }

    atomic FinishCallFailTripBreaker {
        require concurrency is Available || concurrency is Saturated;
        require breaker is Closed || breaker == HalfOpen;
        active_call: Running -> Failed    on SendError;
        session:     Ready   -> Ready     on RequestFinished;
        concurrency: *       -> Available on Release;
        breaker:     *       -> Open      on Failure;
    }

    atomic CancelRunningCall {
        require concurrency is Available || concurrency is Saturated;
        active_call: Running -> Cancelled on RecvCancel;
        session:     Ready   -> Ready     on RequestFinished;
        concurrency: *       -> Available on Release;
    }

    atomic BreakerCooldown {
        breaker: Open -> HalfOpen on CooldownElapsed;
    }

    // --- Graceful drain & shutdown ---

    atomic BeginServerDrainIdle {
        require !(active_call is Running);
        shutdown: Ready -> Draining on ShutdownSignal;
        session:  Ready -> Draining on BeginShutdown;
    }

    atomic CompleteServerDrain {
        require !(active_call is Running);
        shutdown: Draining -> Stopped on Complete;
        session:  Draining -> Closed  on DrainComplete;
    }
}

invariant McpDispatchGate {
    // A request can only be Running while both server and MCP session are Ready
    !(active_call is Running && shutdown != Ready);
    !(active_call is Running && !(session is Ready));

    // A request can never be Running while the upstream circuit breaker is Open
    !(active_call is Running && breaker is Open);

    // Server never enters Stopped while a request is Running or session is not Closed
    !(shutdown == Stopped && active_call is Running);
    !(shutdown == Stopped && session != Closed);
}

// Full runtime MCP server state combining collections, capabilities, and resilience machines.
system McpServer {
    info: ServerInfo,
    server_caps: ServerCapabilities,
    client_caps: ClientCapabilities,
    transport_kind: TransportKind = Stdio,
    min_log_level: LogLevel = Info,
    max_concurrent_requests: usize,
    max_subscriptions: usize,
    shutdown: GracefulShutdown = Starting,
    session: SessionLifecycle = Uninitialized,
    auth: AuthState = Unauthenticated,
    rate_limit: TokenBucket,
    concurrency: Bulkhead,
    upstream_breaker: CircuitBreaker,
    tools_registry: RegistrySync,
    resources_registry: RegistrySync,
    prompts_registry: RegistrySync,
    audit_outbox: Outbox<AuditRecord>,
    tools: Map<ToolName, ToolDescriptor>,
    resources: Map<ResourceUri, WatchedResource>,
    prompts: Map<PromptName, PromptDescriptor>,
    roots: Map<String, RootDescriptor>,
    in_flight: Map<RequestId, InFlightRequest>,
    tool_dedup: Map<String, Idempotency<ToolCallResult>>,
}

invariant McpServer {
    // Bounded concurrency and resource subscriptions
    count(r in in_flight where !(r is Responded) && !(r is Cancelled) && !(r is Failed)) <= max_concurrent_requests;
    count(res in resources where !(res.subscription is Unsubscribed)) <= max_subscriptions;

    // Protocol handshake law: no Running requests before `notifications/initialized` or after `Closed`
    !(session == Uninitialized && count(r in in_flight where r is Running) > 0);
    !(session is Initializing && count(r in in_flight where r is Running) > 0);
    !(session == Closed && count(r in in_flight where r is Running || r is Pending || r is AwaitingApproval || r is AwaitingClient) > 0);

    // Graceful shutdown law: Stopped server has zero non-terminal in-flight requests
    !(shutdown == Stopped && count(r in in_flight where r is Running || r is Pending || r is AwaitingApproval || r is AwaitingClient) > 0);

    // Capability gating laws
    !(!server_caps.resources_subscribe && count(res in resources where !(res.subscription is Unsubscribed)) > 0);
    !(!client_caps.sampling && !client_caps.elicitation && !client_caps.roots && count(r in in_flight where r is AwaitingClient) > 0);

    // Every actively subscribed resource must declare `subscribable == true`
    forall res in resources { !(res.subscription is Live) || res.descriptor.subscribable };
}

// ===========================================================================
// Typed Implementation Hole Boundaries (`PureHoles`, `EffectHoles`, `AsyncHoles`)
// ===========================================================================

// --- PureHoles: deterministic JSON-RPC framing, schema validation & cursor math ---

fn parse_jsonrpc_frame(raw_json: String) -> Result<RpcRequest, RpcErrorCode> implement;
fn encode_jsonrpc_response(resp: RpcResponse) -> String implement;
fn encode_progress_notification(update: ProgressUpdate) -> String implement;
fn encode_list_changed_notification(kind: String) -> String implement;
fn negotiate_protocol_version(requested: ProtocolVersion, server_max: ProtocolVersion) -> Result<ProtocolVersion, RpcErrorCode> implement;
fn validate_tool_arguments(tool: ToolDescriptor, args_json: String) -> Result<(), String> implement;
fn paginate_cursors(total_items: u32, cursor: Option<Cursor>, page_size: u32) -> Result<Option<Cursor>, RpcErrorCode> implement;
fn resolve_prompt_template(prompt: PromptDescriptor, args_json: String) -> Result<String, RpcErrorCode> implement;
fn compute_completion_suggestions(ref_kind: String, arg_name: String, prefix: String) -> Vec<String> implement;

// --- EffectHoles: synchronous local framing write, logging, audit outbox & metrics ---

effect write_transport_frame(session_id: SessionId, frame_json: String) -> Result<(), String> implement;
effect emit_structured_log(level: LogLevel, logger: String, payload_json: String) -> Result<(), String> implement;
effect flush_audit_outbox(record: AuditRecord) -> Result<(), String> implement;
effect record_metrics_counter(metric_name: String, delta: u64) -> Result<(), String> implement;

// --- AsyncHoles: non-blocking transport read, auth verification, tools, resources & reverse RPC ---

async effect read_transport_frame(session_id: SessionId) -> Result<Option<String>, String> implement;
async effect verify_bearer_token(token: String) -> Result<String, RpcErrorCode> implement;
async effect execute_tool_handler(call: ToolCallRequest) -> Result<ToolCallResult, RpcErrorCode> implement;
async effect read_resource_content(uri: ResourceUri) -> Result<String, RpcErrorCode> implement;
async effect request_human_approval(call: ToolCallRequest) -> Result<bool, String> implement;
async effect send_sampling_request(session_id: SessionId, req: SamplingRequest) -> Result<String, RpcErrorCode> implement;
async effect send_elicitation_prompt(session_id: SessionId, prompt: ElicitationPrompt) -> Result<ElicitationResponse, RpcErrorCode> implement;
async effect fetch_client_roots(session_id: SessionId) -> Result<Vec<RootDescriptor>, RpcErrorCode> implement;
