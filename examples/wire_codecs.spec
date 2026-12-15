// Wire-format closed value enums (`#[wire(...)]`) for API, SQL, and MCP scopes.

#[wire(snake_case)]
type StagedOrderStatus =
    PendingApproval
  | Approved
  | Executed
  | Rejected
  | Expired;

#[wire(kebab_case)]
type RouteChannel = PublicMarketData | PrivateOrderFlow;

type McpScope =
    #[wire("market:read")] MarketRead
  | #[wire("account:read")] AccountRead
  | #[wire("orders:stage")] OrdersStage
  | #[wire("orders:execute")] OrdersExecute
  | #[wire("risk:emergency")] RiskEmergency;

#[wire(screaming_snake)]
type TimeInForce = GoodTilCanceled | ImmediateOrCancel | FillOrKill;

type StagedOrder {
    id: String,
    status: StagedOrderStatus,
    scope: McpScope,
    tif: TimeInForce,
    channel: RouteChannel,
}

fn scope_is_privileged(scope: McpScope) -> bool =
    scope == McpScope::OrdersExecute || scope == McpScope::RiskEmergency;

enum ApprovalGate {
    Open
        -> Locked on EmergencyTrip,
    Locked
        -> Open on Reset,
}

system ScopeGateway {
    gate: ApprovalGate = Open,
    default_scope: McpScope = MarketRead,
    default_tif: TimeInForce = GoodTilCanceled,
}

invariant ScopeGateway {
    !(gate == Locked && default_scope == McpScope::OrdersExecute);
}

fn authorize_scope(scope: McpScope) -> bool implement;
