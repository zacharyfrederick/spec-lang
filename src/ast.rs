/// AST & Intermediate Representation for spec-lang.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub name: String,
    pub args: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecFile {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Type(TypeDef),
    Enum(EnumDef),
    System(SystemDef),
    Rule(RuleDef),
    Invariant(InvariantDef),
    Hole(HoleDef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDef {
    pub annotations: Vec<Annotation>,
    pub name: String,
    pub fields: Vec<Field>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDef {
    pub annotations: Vec<Annotation>,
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
    pub trigger: Trigger,
    pub guard: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Event(String),
    After(String),
    When(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemDef {
    pub annotations: Vec<Annotation>,
    pub name: String,
    pub fields: Vec<SystemField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemField {
    pub name: String,
    pub ty: String,
    pub initial: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDef {
    pub target: String,
    pub clauses: Vec<RuleClause>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleClause {
    pub condition: String,
    pub action: String,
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
pub struct HoleDef {
    pub annotations: Vec<Annotation>,
    pub kind: HoleKind,
    pub name: String,
    pub params: Vec<Field>,
    pub ret_ty: Option<String>,
    pub span: Span,
}
