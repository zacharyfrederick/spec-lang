/// AST & Intermediate Representation for spec-lang v1.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecFile {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Use(UseDecl),
    Type(TypeDef),
    TypeAlias(TypeAliasDef),
    TypeUnion(TypeUnionDef),
    Enum(EnumDef),
    System(SystemDef),
    Invariant(InvariantDef),
    PureFn(PureFnDef),
    Hole(HoleDef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseDecl {
    /// Module path segments, e.g. `["std", "resilience"]` or `["self", "order"]`.
    pub module_path: Vec<String>,
    /// Imported item names, e.g. `["Retrying", "CircuitBreaker"]`.
    pub items: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDef {
    pub name: String,
    pub fields: Vec<Field>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeAliasDef {
    pub name: String,
    pub target: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeUnionDef {
    pub name: String,
    pub variants: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDef {
    pub name: String,
    pub type_params: Vec<String>,
    pub variants: Vec<VariantDef>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Field>,
    pub terminal: bool,
    pub transitions: Vec<Transition>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub target: String,
    pub event: String,
    pub guard: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemDef {
    pub name: String,
    pub fields: Vec<SystemField>,
    pub atomics: Vec<AtomicAction>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicAction {
    pub name: String,
    pub requires: Vec<AtomicRequire>,
    pub steps: Vec<AtomicStep>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicRequire {
    pub expr: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicStep {
    pub field: String,
    /// Source state name, or `"*"` for a wildcard step matching any state with a legal
    /// transition to `to` on `event` (plus idempotent no-op if already in `to` without a self-loop).
    pub from: String,
    pub to: String,
    pub event: String,
    pub span: Span,
}

impl AtomicStep {
    pub fn is_wildcard(&self) -> bool {
        self.from == "*"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemField {
    pub name: String,
    pub ty: String,
    pub initial: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantDef {
    pub target: String,
    pub clauses: Vec<InvariantClause>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvariantClause {
    State {
        state: String,
        exprs: Vec<String>,
        span: Span,
    },
    Transition {
        from: String,
        to: String,
        event: Option<String>,
        exprs: Vec<String>,
        span: Span,
    },
    Global {
        expr: String,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleKind {
    PureFn,
    Effect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PureFnDef {
    pub name: String,
    pub params: Vec<Field>,
    pub ret_ty: String,
    pub body: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoleDef {
    pub kind: HoleKind,
    pub is_async: bool,
    pub name: String,
    pub params: Vec<Field>,
    pub ret_ty: Option<String>,
    pub span: Span,
}
