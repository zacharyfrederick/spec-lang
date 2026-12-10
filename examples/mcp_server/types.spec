// examples/mcp_server/types.spec — Model Context Protocol (MCP 2025-06-18 / 2025-03-26 / 2024-11-05)
// canonical domain types, JSON-RPC 2.0 wire envelopes, capability descriptors, closed unions,
// and pure single-expression protocol helpers.

type SessionId = String;
type RequestId = u64;
type ProgressToken = u64;
type Cursor = String;
type ToolName = String;
type ResourceUri = String;
type PromptName = String;
type ClientName = String;
type EpochMs = u64;
type ProtocolVersion = u32;

// --- Closed protocol & domain value unions (instant choices, not state machines) ---

type TransportKind = Stdio | StreamableHttp;
type AuthScheme = NoAuth | BearerOAuth | Mtls;

// RFC 5424 syslog severity levels used by MCP `logging/setLevel` & `notifications/message`.
type LogLevel = Debug | Info | Notice | Warning | Error | Critical | Alert | Emergency;

// Standard JSON-RPC 2.0 + MCP domain error categories.
type RpcErrorCode =
    ParseError
    | InvalidRequest
    | MethodNotFound
    | InvalidParams
    | InternalError
    | RequestCancelled
    | ResourceNotFound
    | CapabilityNotNegotiated
    | SessionNotReady
    | Unauthorized
    | RateLimited;

type ToolRiskClass = ReadOnly | Write | Destructive | Networked;
type Role = User | Assistant;
type ContentKind = Text | Image | Audio | ResourceLink | EmbeddedResource;
type ElicitationAction = Accept | Decline | Cancel;
type RegistryKind = Tools | Resources | Prompts;

// --- Handshake, capability negotiation, and JSON-RPC 2.0 envelopes ---

type ServerInfo {
    name: String,
    version: String,
    protocol_version: ProtocolVersion,
}

type ClientInfo {
    name: ClientName,
    version: String,
    protocol_version: ProtocolVersion,
}

type ServerCapabilities {
    tools: bool,
    tools_list_changed: bool,
    resources: bool,
    resources_subscribe: bool,
    resources_list_changed: bool,
    prompts: bool,
    prompts_list_changed: bool,
    logging: bool,
    completions: bool,
}

type ClientCapabilities {
    roots: bool,
    roots_list_changed: bool,
    sampling: bool,
    elicitation: bool,
}

type RpcRequest {
    id: RequestId,
    method: String,
    params_json: String,
    progress_token: Option<ProgressToken>,
    received_at_ms: EpochMs,
}

type RpcResponse {
    id: RequestId,
    result_json: String,
    is_error: bool,
    error_code: Option<RpcErrorCode>,
}

type ProgressUpdate {
    token: ProgressToken,
    progress: u64,
    has_total: bool,
    total: u64,
    message: Option<String>,
}

// --- Tools, resources, prompts, roots, sampling, elicitation & audit ---

type ToolDescriptor {
    name: ToolName,
    title: String,
    risk_class: ToolRiskClass,
    idempotent_hint: bool,
    requires_approval: bool,
    schema_hash: String,
}

type ToolCallRequest {
    request_id: RequestId,
    tool_name: ToolName,
    args_json: String,
    idempotency_key: Option<String>,
}

type ToolCallResult {
    is_error: bool,
    content_kind: ContentKind,
    payload_json: String,
    structured_json: Option<String>,
}

type ResourceDescriptor {
    uri: ResourceUri,
    name: String,
    mime_type: String,
    size_bytes: u64,
    subscribable: bool,
}

type PromptDescriptor {
    name: PromptName,
    description: String,
    arg_count: u16,
}

type RootDescriptor {
    uri: String,
    name: String,
}

type SamplingRequest {
    request_id: RequestId,
    max_tokens: u32,
    model_hint: String,
    messages_json: String,
}

type ElicitationPrompt {
    request_id: RequestId,
    message: String,
    schema_json: String,
}

type ElicitationResponse {
    action: ElicitationAction,
    content_json: Option<String>,
}

type AuditRecord {
    seq: u64,
    session_id: SessionId,
    method: String,
    detail: String,
    ts_ms: EpochMs,
}

// ===========================================================================
// Pure Protocol Helpers (usable inside `when` guards, `invariant`s, and code)
// ===========================================================================

// Supported MCP revisions encoded as YYYYMMDD integers.
fn is_supported_protocol_version(ver: ProtocolVersion) -> bool =
    ver == 20241105 || ver == 20250326 || ver == 20250618;

// RFC 5424 severity ordering (0 = Debug, 7 = Emergency).
fn log_level_rank(level: LogLevel) -> u8 =
    if level == LogLevel::Debug {
        0
    } else if level == LogLevel::Info {
        1
    } else if level == LogLevel::Notice {
        2
    } else if level == LogLevel::Warning {
        3
    } else if level == LogLevel::Error {
        4
    } else if level == LogLevel::Critical {
        5
    } else if level == LogLevel::Alert {
        6
    } else {
        7
    };

fn should_emit_log(min_level: LogLevel, msg_level: LogLevel) -> bool =
    log_level_rank(msg_level) >= log_level_rank(min_level);

// Destructive tools always require explicit human/client approval even if hint flag is false.
fn tool_needs_approval(risk: ToolRiskClass, explicit_flag: bool) -> bool =
    explicit_flag || risk == ToolRiskClass::Destructive;

fn progress_within_total(progress: u64, has_total: bool, total: u64) -> bool =
    !has_total || progress <= total;

fn pagination_window_valid(limit: u32, max_page_size: u32) -> bool =
    limit > 0 && limit <= max_page_size;
