use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.span.line, self.span.col, self.message)
    }
}

pub fn check(file: &SpecFile) -> Result<(), Vec<Diagnostic>> {
    let mut diags = Vec::new();

    // Index enums and systems
    let mut enums: HashMap<&str, &EnumDef> = HashMap::new();
    let mut systems: HashMap<&str, &SystemDef> = HashMap::new();

    for item in &file.items {
        match item {
            Item::Enum(e) => {
                if enums.insert(e.name.as_str(), e).is_some() {
                    diags.push(Diagnostic {
                        message: format!("Duplicate enum '{}'", e.name),
                        span: e.span.clone(),
                    });
                }
            }
            Item::System(s) => {
                if systems.insert(s.name.as_str(), s).is_some() {
                    diags.push(Diagnostic {
                        message: format!("Duplicate system '{}'", s.name),
                        span: s.span.clone(),
                    });
                }
            }
            _ => {}
        }
    }

    // 1. Validate each enum state machine
    for e in enums.values() {
        check_enum(e, &mut diags);
    }

    // 2. Validate systems (initial states must exist on referenced enum machines)
    for s in systems.values() {
        for field in &s.fields {
            if let Some(init) = &field.initial {
                let base_ty = field.ty.split('<').next().unwrap_or(&field.ty);
                if let Some(target_enum) = enums.get(base_ty) {
                    let exists = target_enum.variants.iter().any(|v| &v.name == init);
                    if !exists {
                        diags.push(Diagnostic {
                            message: format!(
                                "System '{}' field '{}' initializes '{}' to unknown state '{}'",
                                s.name, field.name, base_ty, init
                            ),
                            span: field.span.clone(),
                        });
                    }
                }
            }
        }
    }

    // 3. Validate rules
    for item in &file.items {
        if let Item::Rule(r) = item {
            if !systems.contains_key(r.target.as_str()) && !enums.contains_key(r.target.as_str()) {
                diags.push(Diagnostic {
                    message: format!("Rule targets unknown system or enum '{}'", r.target),
                    span: r.span.clone(),
                });
            }
        }
    }

    // 4. Validate invariants
    for item in &file.items {
        if let Item::Invariant(inv) = item {
            if let Some(e) = enums.get(inv.target.as_str()) {
                check_enum_invariant(e, inv, &mut diags);
            } else if !systems.contains_key(inv.target.as_str()) {
                diags.push(Diagnostic {
                    message: format!("Invariant targets unknown enum or system '{}'", inv.target),
                    span: inv.span.clone(),
                });
            }
        }
    }

    if diags.is_empty() {
        Ok(())
    } else {
        Err(diags)
    }
}

fn check_enum(e: &EnumDef, diags: &mut Vec<Diagnostic>) {
    let mut variant_names = HashSet::new();
    for v in &e.variants {
        if !variant_names.insert(v.name.as_str()) {
            diags.push(Diagnostic {
                message: format!("Duplicate state '{}' in enum '{}'", v.name, e.name),
                span: v.span.clone(),
            });
        }
    }

    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();

    for v in &e.variants {
        if v.terminal && !v.transitions.is_empty() {
            diags.push(Diagnostic {
                message: format!(
                    "Terminal state '{}::{}' (-> !) cannot also have outgoing transitions",
                    e.name, v.name
                ),
                span: v.span.clone(),
            });
        }

        let mut unguarded_events = HashSet::new();
        for t in &v.transitions {
            if !variant_names.contains(t.target.as_str()) {
                diags.push(Diagnostic {
                    message: format!(
                        "Transition from '{}::{}' targets unknown state '{}'",
                        e.name, v.name, t.target
                    ),
                    span: t.span.clone(),
                });
            } else {
                adj.entry(v.name.as_str())
                    .or_default()
                    .push(t.target.as_str());
            }

            if let Trigger::Event(ev) = &t.trigger {
                if t.guard.is_none() && !unguarded_events.insert(ev.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Duplicate unguarded event '{}' on '{}::{}'",
                            ev, e.name, v.name
                        ),
                        span: t.span.clone(),
                    });
                }
            }
        }
    }

    // Reachability BFS from the first declared state
    if let Some(initial) = e.variants.first() {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        visited.insert(initial.name.as_str());
        queue.push_back(initial.name.as_str());

        while let Some(curr) = queue.pop_front() {
            if let Some(neighbors) = adj.get(curr) {
                for &n in neighbors {
                    if visited.insert(n) {
                        queue.push_back(n);
                    }
                }
            }
        }

        for v in &e.variants {
            if !visited.contains(v.name.as_str()) {
                diags.push(Diagnostic {
                    message: format!(
                        "Unreachable state '{}::{}' (cannot be reached from initial state '{}')",
                        e.name, v.name, initial.name
                    ),
                    span: v.span.clone(),
                });
            }
        }
    }
}

fn check_enum_invariant(e: &EnumDef, inv: &InvariantDef, diags: &mut Vec<Diagnostic>) {
    let variant_map: HashMap<&str, &VariantDef> =
        e.variants.iter().map(|v| (v.name.as_str(), v)).collect();

    for clause in &inv.clauses {
        match clause {
            InvariantClause::State { state, span, .. } => {
                if !variant_map.contains_key(state.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Invariant on '{}' references unknown state '{}'",
                            e.name, state
                        ),
                        span: span.clone(),
                    });
                }
            }
            InvariantClause::Transition {
                from, to, span, ..
            } => {
                let Some(from_var) = variant_map.get(from.as_str()) else {
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition invariant on '{}' references unknown state '{}'",
                            e.name, from
                        ),
                        span: span.clone(),
                    });
                    continue;
                };
                if !variant_map.contains_key(to.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition invariant on '{}' references unknown state '{}'",
                            e.name, to
                        ),
                        span: span.clone(),
                    });
                    continue;
                }
                let has_edge = from_var.transitions.iter().any(|t| t.target == *to);
                if !has_edge {
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition invariant '{} -> {}' does not match any declared transition in '{}'",
                            from, to, e.name
                        ),
                        span: span.clone(),
                    });
                }
            }
            InvariantClause::Global { .. } => {}
        }
    }
}
