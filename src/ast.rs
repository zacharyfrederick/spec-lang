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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireCase {
    SnakeCase,
    KebabCase,
    CamelCase,
    PascalCase,
    ScreamingSnake,
    Lowercase,
}

impl WireCase {
    pub const ALL_NAMES: &'static [&'static str] = &[
        "snake_case",
        "kebab_case",
        "camel_case",
        "pascal_case",
        "screaming_snake",
        "lowercase",
    ];

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s {
            "snake_case" => Some(Self::SnakeCase),
            "kebab_case" => Some(Self::KebabCase),
            "camel_case" => Some(Self::CamelCase),
            "pascal_case" => Some(Self::PascalCase),
            "screaming_snake" => Some(Self::ScreamingSnake),
            "lowercase" => Some(Self::Lowercase),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SnakeCase => "snake_case",
            Self::KebabCase => "kebab_case",
            Self::CamelCase => "camel_case",
            Self::PascalCase => "pascal_case",
            Self::ScreamingSnake => "screaming_snake",
            Self::Lowercase => "lowercase",
        }
    }

    /// Deterministically converts a value-enum variant identifier to its wire string.
    ///
    /// Word splitting handles PascalCase, camelCase, snake_case, digits, and uppercase acronyms
    /// (e.g. `PendingApproval` -> `["Pending", "Approval"]`, `APIKey` -> `["API", "Key"]`,
    /// `Http2Client` -> `["Http2", "Client"]`, `OAuthToken` -> `["O", "Auth", "Token"]`).
    pub fn convert(self, variant: &str) -> String {
        let words = split_ident_words(variant);
        match self {
            Self::SnakeCase => words
                .iter()
                .map(|w| w.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join("_"),
            Self::KebabCase => words
                .iter()
                .map(|w| w.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join("-"),
            Self::CamelCase => {
                let mut out = String::new();
                for (idx, w) in words.iter().enumerate() {
                    if idx == 0 {
                        out.push_str(&w.to_ascii_lowercase());
                    } else {
                        let mut chars = w.chars();
                        if let Some(first) = chars.next() {
                            out.push(first.to_ascii_uppercase());
                            for c in chars {
                                out.push(c.to_ascii_lowercase());
                            }
                        }
                    }
                }
                out
            }
            Self::PascalCase => {
                let mut out = String::new();
                for w in &words {
                    let mut chars = w.chars();
                    if let Some(first) = chars.next() {
                        out.push(first.to_ascii_uppercase());
                        out.push_str(chars.as_str());
                    }
                }
                out
            }
            Self::ScreamingSnake => words
                .iter()
                .map(|w| w.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join("_"),
            Self::Lowercase => words
                .iter()
                .map(|w| w.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(""),
        }
    }
}

fn split_ident_words(ident: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for seg in ident.split('_') {
        if seg.is_empty() {
            continue;
        }
        let chars: Vec<(usize, char)> = seg.char_indices().collect();
        let mut word_start = 0usize;
        for idx in 1..chars.len() {
            let prev = chars[idx - 1].1;
            let curr = chars[idx].1;
            let next = chars.get(idx + 1).map(|&(_, c)| c);
            let split_here = (curr.is_ascii_uppercase()
                && (prev.is_ascii_lowercase() || prev.is_ascii_digit()))
                || (curr.is_ascii_uppercase()
                    && prev.is_ascii_uppercase()
                    && next.is_some_and(|n| n.is_ascii_lowercase()));
            if split_here {
                words.push(&seg[word_start..chars[idx].0]);
                word_start = chars[idx].0;
            }
        }
        words.push(&seg[word_start..]);
    }
    words
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeUnionVariant {
    pub name: String,
    pub wire_name: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeUnionDef {
    pub name: String,
    pub wire_case: Option<WireCase>,
    pub variants: Vec<TypeUnionVariant>,
    pub span: Span,
}

impl TypeUnionDef {
    pub fn has_wire_codec(&self) -> bool {
        self.wire_case.is_some() || self.variants.iter().any(|v| v.wire_name.is_some())
    }

    pub fn resolved_wire_name(&self, variant: &TypeUnionVariant) -> String {
        if let Some(explicit) = &variant.wire_name {
            explicit.clone()
        } else if let Some(wc) = self.wire_case {
            wc.convert(&variant.name)
        } else {
            variant.name.clone()
        }
    }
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
pub struct EventParam {
    pub name: String,
    pub ty: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldUpdate {
    pub field: String,
    pub expr: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub target: String,
    pub event: String,
    pub event_params: Vec<EventParam>,
    pub field_updates: Vec<FieldUpdate>,
    pub spread_prev: bool,
    pub guard: Option<String>,
    pub span: Span,
}

impl Transition {
    pub fn is_computed(&self) -> bool {
        !self.field_updates.is_empty() || self.spread_prev || !self.event_params.is_empty()
    }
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
    pub params: Vec<EventParam>,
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
    pub event_args: Vec<String>,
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
