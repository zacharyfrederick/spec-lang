// examples/mcp_server/requests.spec — JSON-RPC 2.0 in-flight request execution,
// MCP cancellation races, monotonic progress notifications, human tool approval,
// and server-to-client reverse RPC (`sampling/createMessage`, `elicitation/create`).

use std::flow::Approval;
use std::sync::Idempotency;
use self::types::{
    ProgressToken, RequestId, RpcErrorCode, ToolCallRequest, ToolCallResult,
    progress_within_total,
};

// Per-request lifecycle enforcing at-most-once JSON-RPC 2.0 response semantics:
// Once `Responded`, `Cancelled`, or `Failed` (-> !), no second reply or progress
// notification can ever be emitted for the same `RequestId`.
enum InFlightRequest {
    Pending { id: RequestId, method: String }
        -> Running on BeginExec
        -> Cancelled on RecvCancel
        -> Failed on RejectInvalid,

    Running { id: RequestId, method: String, progress_seq: u64 }
        -> Running on EmitProgress
        -> AwaitingApproval on RequestApproval
        -> AwaitingClient on StartReverseRpc
        -> Responded on SendResult
        -> Failed on SendError
        -> Cancelled on RecvCancel,

    AwaitingApproval { id: RequestId, method: String, progress_seq: u64 }
        -> Running on ApprovalGranted
        -> Failed on ApprovalDenied
        -> Cancelled on RecvCancel,

    AwaitingClient { id: RequestId, method: String, reverse_id: RequestId, progress_seq: u64 }
        -> Running on ReverseRpcReply
        -> Failed on ReverseRpcFailed
        -> Cancelled on RecvCancel,

    Responded { id: RequestId } -> !,
    Cancelled { id: RequestId, reason: String } -> !,
    Failed { id: RequestId, code: RpcErrorCode } -> !,
}

invariant InFlightRequest {
    Pending {
        id > 0;
    }

    Running {
        id > 0;
    }

    AwaitingApproval {
        id > 0;
    }

    AwaitingClient {
        id > 0;
        reverse_id > 0;
    }

    Pending -> Running on BeginExec {
        next.id == prev.id;
        next.progress_seq == 0;
    }

    Running -> Running on EmitProgress {
        next.id == prev.id;
        next.progress_seq > prev.progress_seq;
    }

    Running -> AwaitingApproval on RequestApproval {
        next.id == prev.id;
        next.progress_seq == prev.progress_seq;
    }

    AwaitingApproval -> Running on ApprovalGranted {
        next.id == prev.id;
        next.progress_seq == prev.progress_seq;
    }

    Running -> AwaitingClient on StartReverseRpc {
        next.id == prev.id;
        next.progress_seq == prev.progress_seq;
    }

    AwaitingClient -> Running on ReverseRpcReply {
        next.id == prev.id;
        next.progress_seq == prev.progress_seq;
    }

    Running -> Responded on SendResult {
        next.id == prev.id;
    }
}

// Optional MCP `notifications/progress` stream bound to a caller-supplied `progressToken`.
enum ProgressStream {
    Inactive
        -> Active on AttachToken
        -> Closed on CloseStream,

    Active { token: ProgressToken, current: u64, has_total: bool, total: u64 }
        -> Active on Advance
        -> Closed on CloseStream,

    Closed -> !,

    * -> Closed on CloseStream,
}

invariant ProgressStream {
    Active {
        token > 0;
        progress_within_total(current, has_total, total);
    }

    Active -> Active on Advance {
        next.token == prev.token;
        next.current > prev.current;
    }
}

// Server -> Client reverse JSON-RPC call (`sampling/createMessage`, `elicitation/create`, `roots/list`).
enum ReverseRpcCall {
    Idle
        -> InFlight on SendReverse
        -> Closed on CloseReverse,

    InFlight { call_id: RequestId }
        -> Idle on RecvReverseResult
        -> Idle on RecvReverseError
        -> Closed on CancelReverse,

    Closed -> !,
}

invariant ReverseRpcCall {
    InFlight {
        call_id > 0;
    }
}

// Coordinated execution of a single privileged/long-running MCP `tools/call` request.
// `specc verify` proves across all reachable states:
// 1. Never replies `Responded` unless idempotency `dedup` is `Completed` and approval wasn't denied/expired
// 2. Never has an `InFlight` reverse RPC unless the parent request is `AwaitingClient`
// 3. Never leaves `progress` `Active` after the request enters any terminal state
system ToolCallExecution {
    request: InFlightRequest,
    approval: Approval<ToolCallRequest>,
    progress: ProgressStream = Inactive,
    reverse_rpc: ReverseRpcCall = Idle,
    dedup: Idempotency<ToolCallResult> = New,

    atomic BeginToolExec {
        request: Pending -> Running    on BeginExec;
        dedup:   New     -> InProgress on Begin;
    }

    atomic RejectInvalidRequest {
        request:     Pending -> Failed      on RejectInvalid;
        progress:    *       -> Closed      on CloseStream;
        reverse_rpc: Idle    -> Closed      on CloseReverse;
    }

    atomic AttachProgress {
        require request is Running;
        progress: Inactive -> Active on AttachToken;
    }

    atomic EmitProgressTick {
        require progress is Active;
        request:  Running -> Running on EmitProgress;
        progress: Active  -> Active  on Advance;
    }

    // --- Human-in-the-loop approval gate (for destructive/sensitive tools) ---

    atomic PauseForApproval {
        require approval is Pending;
        request: Running -> AwaitingApproval on RequestApproval;
    }

    atomic GrantApproval {
        approval: Pending          -> Approved on Approve;
        request:  AwaitingApproval -> Running  on ApprovalGranted;
    }

    atomic DenyApproval {
        approval:    Pending          -> Denied      on Deny;
        request:     AwaitingApproval -> Failed      on ApprovalDenied;
        dedup:       InProgress       -> Failed      on Fail;
        progress:    *                -> Closed      on CloseStream;
        reverse_rpc: Idle             -> Closed      on CloseReverse;
    }

    atomic ExpireApproval {
        approval:    Pending          -> Expired     on Timeout;
        request:     AwaitingApproval -> Failed      on ApprovalDenied;
        dedup:       InProgress       -> Failed      on Fail;
        progress:    *                -> Closed      on CloseStream;
        reverse_rpc: Idle             -> Closed      on CloseReverse;
    }

    // --- Server -> Client reverse RPC (sampling / elicitation / roots) ---

    atomic StartReverseRpcCall {
        request:     Running -> AwaitingClient on StartReverseRpc;
        reverse_rpc: Idle    -> InFlight       on SendReverse;
    }

    atomic FinishReverseRpcOk {
        reverse_rpc: InFlight       -> Idle    on RecvReverseResult;
        request:     AwaitingClient -> Running on ReverseRpcReply;
    }

    atomic FailReverseRpc {
        reverse_rpc: InFlight       -> Idle   on RecvReverseError;
        request:     AwaitingClient -> Failed on ReverseRpcFailed;
        dedup:       InProgress     -> Failed on Fail;
        progress:    *              -> Closed on CloseStream;
    }

    // --- Completion, failure, and cancellation races ---

    atomic CompleteToolCall {
        require !(approval is Denied) && approval != Expired;
        dedup:       InProgress -> Completed   on Succeed;
        request:     Running    -> Responded   on SendResult;
        progress:    *          -> Closed      on CloseStream;
        reverse_rpc: Idle       -> Closed      on CloseReverse;
    }

    atomic FailToolCall {
        dedup:       InProgress -> Failed      on Fail;
        request:     Running    -> Failed      on SendError;
        progress:    *          -> Closed      on CloseStream;
        reverse_rpc: Idle       -> Closed      on CloseReverse;
    }

    atomic CancelPending {
        request:     Pending -> Cancelled   on RecvCancel;
        progress:    *       -> Closed      on CloseStream;
        reverse_rpc: Idle    -> Closed      on CloseReverse;
    }

    atomic CancelRunning {
        request:     Running    -> Cancelled   on RecvCancel;
        dedup:       InProgress -> Failed      on Fail;
        progress:    *          -> Closed      on CloseStream;
        reverse_rpc: Idle       -> Closed      on CloseReverse;
    }

    atomic CancelWhileAwaitingApproval {
        request:     AwaitingApproval -> Cancelled   on RecvCancel;
        dedup:       InProgress       -> Failed      on Fail;
        progress:    *                -> Closed      on CloseStream;
        reverse_rpc: Idle             -> Closed      on CloseReverse;
    }

    atomic CancelWhileAwaitingClient {
        request:     AwaitingClient -> Cancelled     on RecvCancel;
        reverse_rpc: InFlight       -> Closed        on CancelReverse;
        dedup:       InProgress     -> Failed        on Fail;
        progress:    *              -> Closed        on CloseStream;
    }
}

invariant ToolCallExecution {
    // At-most-once completion requires succeeded idempotency record and non-denied approval
    !(request is Responded && !(dedup is Completed));
    !(request is Responded && (approval is Denied || approval == Expired));

    // Reverse RPC can only be in flight while parent request is explicitly AwaitingClient
    !(reverse_rpc is InFlight && !(request is AwaitingClient));
    !(request is AwaitingClient && !(reverse_rpc is InFlight));

    // No dangling active progress stream after any terminal request outcome
    !((request is Responded || request is Cancelled || request is Failed) && progress is Active);
}
