use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::*;
use crate::lexer::{Token, TokenKind, tokenize};
use crate::loader::{LoadedPackage, canonical_module_key};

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

pub fn check_package(pkg: &LoadedPackage) -> Result<(), Vec<Diagnostic>> {
    let mut diags = Vec::new();
    for (mod_key, dep) in &pkg.modules {
        if let Err(dep_diags) = check_file_with_modules(dep, &pkg.modules) {
            for d in dep_diags {
                diags.push(Diagnostic {
                    message: format!("[{}] {}", mod_key, d.message),
                    span: d.span,
                });
            }
        }
    }
    if let Err(root_diags) = check_file_with_modules(&pkg.root, &pkg.modules) {
        diags.extend(root_diags);
    }
    if diags.is_empty() { Ok(()) } else { Err(diags) }
}

pub fn check(file: &SpecFile) -> Result<(), Vec<Diagnostic>> {
    check_file_with_modules(file, &std::collections::BTreeMap::new())
}

fn check_file_with_modules(
    file: &SpecFile,
    modules: &std::collections::BTreeMap<String, SpecFile>,
) -> Result<(), Vec<Diagnostic>> {
    let mut diags = Vec::new();

    let mut local_enums: HashMap<&str, &EnumDef> = HashMap::new();
    let mut all_enums: HashMap<&str, &EnumDef> = HashMap::new();
    let mut systems: HashMap<&str, &SystemDef> = HashMap::new();
    let mut local_types: HashSet<&str> = HashSet::new();
    let mut known_type_names: HashSet<&str> = HashSet::new();
    let mut type_aliases: HashMap<&str, &str> = HashMap::new();
    let mut type_unions: HashMap<&str, &TypeUnionDef> = HashMap::new();
    let mut local_aliases: Vec<&TypeAliasDef> = Vec::new();

    // Resolve `use` declarations first
    for item in &file.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            let Some(dep) = modules.get(&key) else {
                diags.push(Diagnostic {
                    message: format!("Unloaded module '{}'", key),
                    span: u.span.clone(),
                });
                continue;
            };
            for name in &u.items {
                let mut found = false;
                for dep_item in &dep.items {
                    match dep_item {
                        Item::Enum(e) if &e.name == name => {
                            all_enums.insert(e.name.as_str(), e);
                            known_type_names.insert(e.name.as_str());
                            found = true;
                        }
                        Item::Type(t) if &t.name == name => {
                            known_type_names.insert(t.name.as_str());
                            found = true;
                        }
                        Item::TypeAlias(ta) if &ta.name == name => {
                            type_aliases.insert(ta.name.as_str(), ta.target.as_str());
                            known_type_names.insert(ta.name.as_str());
                            found = true;
                        }
                        Item::TypeUnion(tu) if &tu.name == name => {
                            type_unions.insert(tu.name.as_str(), tu);
                            known_type_names.insert(tu.name.as_str());
                            found = true;
                        }
                        Item::System(s) if &s.name == name => {
                            known_type_names.insert(s.name.as_str());
                            found = true;
                        }
                        Item::PureFn(f) if &f.name == name => {
                            found = true;
                        }
                        _ => {}
                    }
                }
                if !found {
                    diags.push(Diagnostic {
                        message: format!("Module '{}' has no item named '{}'", key, name),
                        span: u.span.clone(),
                    });
                }
            }
        }
    }

    for item in &file.items {
        match item {
            Item::Type(t) => {
                known_type_names.insert(t.name.as_str());
                if !local_types.insert(t.name.as_str()) {
                    diags.push(Diagnostic {
                        message: format!("Duplicate type '{}'", t.name),
                        span: t.span.clone(),
                    });
                }
            }
            Item::TypeAlias(ta) => {
                known_type_names.insert(ta.name.as_str());
                if !local_types.insert(ta.name.as_str()) {
                    diags.push(Diagnostic {
                        message: format!("Duplicate type '{}'", ta.name),
                        span: ta.span.clone(),
                    });
                }
                type_aliases.insert(ta.name.as_str(), ta.target.as_str());
                local_aliases.push(ta);
            }
            Item::TypeUnion(tu) => {
                known_type_names.insert(tu.name.as_str());
                if !local_types.insert(tu.name.as_str()) {
                    diags.push(Diagnostic {
                        message: format!("Duplicate type '{}'", tu.name),
                        span: tu.span.clone(),
                    });
                }
                let mut seen_variants = HashSet::new();
                for v in &tu.variants {
                    if !seen_variants.insert(v.name.as_str()) {
                        diags.push(Diagnostic {
                            message: format!(
                                "Duplicate variant '{}' in type union '{}'",
                                v.name, tu.name
                            ),
                            span: v.span.clone(),
                        });
                    }
                }
                if tu.has_wire_codec() {
                    let mut seen_wire: HashMap<String, &str> = HashMap::new();
                    for v in &tu.variants {
                        let wire = tu.resolved_wire_name(v);
                        if wire.is_empty() {
                            diags.push(Diagnostic {
                                message: format!(
                                    "Wire format string for variant '{}::{}' must not be empty",
                                    tu.name, v.name
                                ),
                                span: v.span.clone(),
                            });
                        } else if let Some(prev) = seen_wire.insert(wire.clone(), v.name.as_str()) {
                            diags.push(Diagnostic {
                                message: format!(
                                    "Duplicate wire format string '{}' in value enum '{}' (variants '{}' and '{}')",
                                    wire, tu.name, prev, v.name
                                ),
                                span: v.span.clone(),
                            });
                        }
                    }
                }
                type_unions.insert(tu.name.as_str(), tu);
            }
            Item::Enum(e) => {
                known_type_names.insert(e.name.as_str());
                if local_enums.insert(e.name.as_str(), e).is_some() {
                    diags.push(Diagnostic {
                        message: format!("Duplicate enum '{}'", e.name),
                        span: e.span.clone(),
                    });
                }
                all_enums.insert(e.name.as_str(), e);
            }
            Item::System(s) if systems.insert(s.name.as_str(), s).is_some() => {
                diags.push(Diagnostic {
                    message: format!("Duplicate system '{}'", s.name),
                    span: s.span.clone(),
                });
            }
            _ => {}
        }
    }

    for ta in &local_aliases {
        let mut seen = HashSet::new();
        seen.insert(ta.name.as_str());
        let mut curr = ta.target.split('<').next().unwrap_or(&ta.target).trim();
        loop {
            if !seen.insert(curr) {
                diags.push(Diagnostic {
                    message: format!("Cyclic type alias '{}'", ta.name),
                    span: ta.span.clone(),
                });
                break;
            }
            if let Some(&next) = type_aliases.get(curr) {
                curr = next.split('<').next().unwrap_or(next).trim();
            } else {
                break;
            }
        }
    }

    for e in local_enums.values() {
        check_enum(e, &type_aliases, &known_type_names, &mut diags);
    }

    for s in systems.values() {
        for field in &s.fields {
            if let Some(init) = &field.initial {
                let base_ty = resolve_alias_base(&field.ty, &type_aliases);
                if let Some(target_enum) = all_enums.get(base_ty) {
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
                } else if let Some(target_union) = type_unions.get(base_ty) {
                    let exists = target_union.variants.iter().any(|v| &v.name == init);
                    if !exists {
                        diags.push(Diagnostic {
                            message: format!(
                                "System '{}' field '{}' initializes '{}' to unknown variant '{}'",
                                s.name, field.name, base_ty, init
                            ),
                            span: field.span.clone(),
                        });
                    }
                }
            }
        }

        // Validate `atomic` actions
        for atomic in &s.atomics {
            let mut seen_atomic_params: HashSet<&str> = HashSet::new();
            for p in &atomic.params {
                if !seen_atomic_params.insert(p.name.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Atomic '{}' in system '{}' declares duplicate parameter '{}'",
                            atomic.name, s.name, p.name
                        ),
                        span: p.span.clone(),
                    });
                }
            }
            let atomic_allowed_idents: HashSet<&str> = atomic
                .params
                .iter()
                .map(|p| p.name.as_str())
                .chain(s.fields.iter().map(|f| f.name.as_str()))
                .chain(known_type_names.iter().copied())
                .collect();

            for req in &atomic.requires {
                check_atomic_require(s, atomic, req, &all_enums, &type_aliases, &mut diags);
            }
            let mut seen_step_fields: HashSet<&str> = HashSet::new();
            for step in &atomic.steps {
                if !seen_step_fields.insert(step.field.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Atomic '{}' in system '{}' steps field '{}' more than once",
                            atomic.name, s.name, step.field
                        ),
                        span: step.span.clone(),
                    });
                    continue;
                }
                let Some(field) = s.fields.iter().find(|f| f.name == step.field) else {
                    diags.push(Diagnostic {
                        message: format!(
                            "Atomic '{}' in system '{}' references unknown field '{}'",
                            atomic.name, s.name, step.field
                        ),
                        span: step.span.clone(),
                    });
                    continue;
                };
                let base_ty = resolve_alias_base(&field.ty, &type_aliases);
                let Some(en) = all_enums.get(base_ty) else {
                    diags.push(Diagnostic {
                        message: format!(
                            "Atomic '{}' field '{}' has non-enum type '{}'",
                            atomic.name, step.field, base_ty
                        ),
                        span: step.span.clone(),
                    });
                    continue;
                };
                let matching_transition: Option<&Transition> = if step.is_wildcard() {
                    if !en.variants.iter().any(|v| v.name == step.to) {
                        diags.push(Diagnostic {
                            message: format!(
                                "Atomic '{}' step '{}: * -> {} on {}' targets unknown state '{}' on '{}'",
                                atomic.name, step.field, step.to, step.event, step.to, en.name
                            ),
                            span: step.span.clone(),
                        });
                        continue;
                    }
                    let matched = en.variants.iter().find_map(|v| {
                        v.transitions
                            .iter()
                            .find(|t| t.target == step.to && t.event == step.event)
                    });
                    if matched.is_none() {
                        diags.push(Diagnostic {
                            message: format!(
                                "Atomic '{}' step '{}: * -> {} on {}' matches no legal transition on '{}'",
                                atomic.name, step.field, step.to, step.event, en.name
                            ),
                            span: step.span.clone(),
                        });
                    }
                    matched
                } else {
                    let matched = en.variants.iter().find_map(|v| {
                        if v.name == step.from {
                            v.transitions
                                .iter()
                                .find(|t| t.target == step.to && t.event == step.event)
                        } else {
                            None
                        }
                    });
                    if matched.is_none() {
                        diags.push(Diagnostic {
                            message: format!(
                                "Atomic '{}' step '{}: {} -> {} on {}' is not a legal transition on '{}'",
                                atomic.name, step.field, step.from, step.to, step.event, en.name
                            ),
                            span: step.span.clone(),
                        });
                    }
                    matched
                };

                if let Some(tr) = matching_transition {
                    if step.event_args.len() != tr.event_params.len() {
                        diags.push(Diagnostic {
                            message: format!(
                                "Atomic '{}' step '{}: {} -> {} on {}' supplies {} argument(s), but event '{}::{}' expects {} parameter(s)",
                                atomic.name,
                                step.field,
                                step.from,
                                step.to,
                                step.event,
                                step.event_args.len(),
                                en.name,
                                step.event,
                                tr.event_params.len()
                            ),
                            span: step.span.clone(),
                        });
                    }
                    for arg_expr in &step.event_args {
                        check_expr_idents(
                            arg_expr,
                            None,
                            &atomic_allowed_idents,
                            &format!(
                                "Atomic '{}' step '{}: {} -> {} on {}' event argument '{}'",
                                atomic.name, step.field, step.from, step.to, step.event, arg_expr
                            ),
                            &step.span,
                            &mut diags,
                        );
                    }
                }
            }
        }
    }

    for item in &file.items {
        if let Item::Invariant(inv) = item {
            if let Some(e) = all_enums.get(inv.target.as_str()) {
                check_enum_invariant(e, inv, &mut diags);
            } else if !systems.contains_key(inv.target.as_str()) {
                diags.push(Diagnostic {
                    message: format!("Invariant targets unknown enum or system '{}'", inv.target),
                    span: inv.span.clone(),
                });
            }
        }
    }

    if diags.is_empty() { Ok(()) } else { Err(diags) }
}

fn check_enum(
    e: &EnumDef,
    type_aliases: &HashMap<&str, &str>,
    known_type_names: &HashSet<&str>,
    diags: &mut Vec<Diagnostic>,
) {
    let mut variant_names = HashSet::new();
    let mut variant_map: HashMap<&str, &VariantDef> = HashMap::new();
    for v in &e.variants {
        if !variant_names.insert(v.name.as_str()) {
            diags.push(Diagnostic {
                message: format!("Duplicate state '{}' in enum '{}'", v.name, e.name),
                span: v.span.clone(),
            });
        } else {
            variant_map.insert(v.name.as_str(), v);
        }
    }

    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut event_sigs: HashMap<&str, Vec<String>> = HashMap::new();
    let mut event_has_computed: HashSet<&str> = HashSet::new();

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

            if t.guard.is_none() && !unguarded_events.insert(t.event.as_str()) {
                diags.push(Diagnostic {
                    message: format!(
                        "Duplicate unguarded event '{}' on '{}::{}'",
                        t.event, e.name, v.name
                    ),
                    span: t.span.clone(),
                });
            }

            // Validate no duplicate parameter names on this transition's event
            let mut seen_params: HashSet<&str> = HashSet::new();
            for p in &t.event_params {
                if !seen_params.insert(p.name.as_str()) {
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition '{}::{} -> {} on {}' declares duplicate event parameter '{}'",
                            e.name, v.name, t.target, t.event, p.name
                        ),
                        span: p.span.clone(),
                    });
                }
            }

            // Validate consistent event parameter signature across all transitions with the same event
            let sig: Vec<String> = t
                .event_params
                .iter()
                .map(|p| resolve_alias_full(&p.ty, type_aliases).to_string())
                .collect();
            if let Some(prev_sig) = event_sigs.get(t.event.as_str()) {
                if *prev_sig != sig {
                    diags.push(Diagnostic {
                        message: format!(
                            "Event '{}::{}' has inconsistent parameter signature: expected ({}), found ({})",
                            e.name,
                            t.event,
                            prev_sig.join(", "),
                            sig.join(", ")
                        ),
                        span: t.span.clone(),
                    });
                }
            } else {
                event_sigs.insert(t.event.as_str(), sig);
            }

            if t.is_computed() {
                event_has_computed.insert(t.event.as_str());
                if let Some(target_var) = variant_map.get(t.target.as_str()) {
                    check_computed_transition(
                        e,
                        v,
                        target_var,
                        t,
                        type_aliases,
                        known_type_names,
                        diags,
                    );
                }
            }
        }
    }

    // Ensure no computed event mixes computed transitions with classic caller-supplied payload transitions
    for v in &e.variants {
        for t in &v.transitions {
            if event_has_computed.contains(t.event.as_str())
                && !t.is_computed()
                && let Some(target_var) = variant_map.get(t.target.as_str())
                && !target_var.fields.is_empty()
            {
                diags.push(Diagnostic {
                    message: format!(
                        "Event '{}::{}' mixes computed transitions with caller-supplied payload transition '{} -> {}'; add field updates `{{ ... }}` to all payload transitions for '{}'",
                        e.name, t.event, v.name, t.target, t.event
                    ),
                    span: t.span.clone(),
                });
            }
        }
    }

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
                from,
                to,
                event,
                span,
                ..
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
                let has_edge = match event {
                    Some(ev) => from_var
                        .transitions
                        .iter()
                        .any(|t| t.target == *to && t.event == *ev),
                    None => from_var.transitions.iter().any(|t| t.target == *to),
                };
                if !has_edge {
                    let label = match event {
                        Some(ev) => format!("{} -> {} on {}", from, to, ev),
                        None => format!("{} -> {}", from, to),
                    };
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition invariant '{}' does not match any declared transition in '{}'",
                            label, e.name
                        ),
                        span: span.clone(),
                    });
                }
            }
            InvariantClause::Global { .. } => {}
        }
    }
}

fn check_computed_transition(
    e: &EnumDef,
    from_var: &VariantDef,
    to_var: &VariantDef,
    t: &Transition,
    type_aliases: &HashMap<&str, &str>,
    known_type_names: &HashSet<&str>,
    diags: &mut Vec<Diagnostic>,
) {
    let to_fields: HashMap<&str, &Field> =
        to_var.fields.iter().map(|f| (f.name.as_str(), f)).collect();
    let from_fields: HashMap<&str, &Field> = from_var
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();

    let mut allowed_idents: HashSet<&str> = from_var
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .chain(t.event_params.iter().map(|p| p.name.as_str()))
        .chain(known_type_names.iter().copied())
        .collect();
    for tp in &e.type_params {
        allowed_idents.insert(tp.as_str());
    }

    let mut assigned: HashSet<&str> = HashSet::new();
    for upd in &t.field_updates {
        if !to_fields.contains_key(upd.field.as_str()) {
            let valid_list: Vec<&str> = to_var.fields.iter().map(|f| f.name.as_str()).collect();
            diags.push(Diagnostic {
                message: format!(
                    "Transition '{}::{} -> {} on {}' assigns unknown field '{}' (target '{}' fields: [{}])",
                    e.name,
                    from_var.name,
                    to_var.name,
                    t.event,
                    upd.field,
                    to_var.name,
                    valid_list.join(", ")
                ),
                span: upd.span.clone(),
            });
        } else if !assigned.insert(upd.field.as_str()) {
            diags.push(Diagnostic {
                message: format!(
                    "Transition '{}::{} -> {} on {}' assigns field '{}' more than once",
                    e.name, from_var.name, to_var.name, t.event, upd.field
                ),
                span: upd.span.clone(),
            });
        }

        check_expr_idents(
            &upd.expr,
            Some(from_var),
            &allowed_idents,
            &format!(
                "Transition '{}::{} -> {} on {}' field '{} = {}'",
                e.name, from_var.name, to_var.name, t.event, upd.field, upd.expr
            ),
            &upd.span,
            diags,
        );
    }

    if let Some(guard) = &t.guard {
        check_expr_idents(
            guard,
            Some(from_var),
            &allowed_idents,
            &format!(
                "Transition '{}::{} -> {} on {}' guard 'when {}'",
                e.name, from_var.name, to_var.name, t.event, guard
            ),
            &t.span,
            diags,
        );
    }

    for tf in &to_var.fields {
        if assigned.contains(tf.name.as_str()) {
            continue;
        }
        if t.spread_prev {
            match from_fields.get(tf.name.as_str()) {
                Some(ff) => {
                    let from_ty = resolve_alias_full(&ff.ty, type_aliases);
                    let to_ty = resolve_alias_full(&tf.ty, type_aliases);
                    if from_ty != to_ty {
                        diags.push(Diagnostic {
                            message: format!(
                                "Transition '{}::{} -> {} on {}' uses `..` spread for field '{}', but source type '{}' on '{}' does not match target type '{}' on '{}'",
                                e.name,
                                from_var.name,
                                to_var.name,
                                t.event,
                                tf.name,
                                ff.ty,
                                from_var.name,
                                tf.ty,
                                to_var.name
                            ),
                            span: t.span.clone(),
                        });
                    }
                }
                None => {
                    diags.push(Diagnostic {
                        message: format!(
                            "Transition '{}::{} -> {} on {}' uses `..` spread, but source state '{}' has no field '{}' required by target '{}'",
                            e.name,
                            from_var.name,
                            to_var.name,
                            t.event,
                            from_var.name,
                            tf.name,
                            to_var.name
                        ),
                        span: t.span.clone(),
                    });
                }
            }
        } else {
            diags.push(Diagnostic {
                message: format!(
                    "Computed transition '{}::{} -> {} on {}' is missing field '{}' of target '{}' (assign it explicitly or use `..`)",
                    e.name, from_var.name, to_var.name, t.event, tf.name, to_var.name
                ),
                span: t.span.clone(),
            });
        }
    }
}

fn check_expr_idents(
    expr: &str,
    from_var: Option<&VariantDef>,
    allowed_idents: &HashSet<&str>,
    context: &str,
    span: &Span,
    diags: &mut Vec<Diagnostic>,
) {
    let Ok(tokens) = tokenize(expr) else {
        return;
    };
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if let TokenKind::Ident(ident) = &tok.kind {
            let prev_kind = idx.checked_sub(1).map(|p| &tokens[p].kind);
            let next_kind = tokens.get(idx + 1).map(|t| &t.kind);

            // Handle `prev.<field>` explicitly
            if ident == "prev"
                && !matches!(prev_kind, Some(TokenKind::Dot | TokenKind::ColonColon))
                && matches!(next_kind, Some(TokenKind::Dot))
            {
                if let Some(fv) = from_var
                    && let Some(Token {
                        kind: TokenKind::Ident(fname),
                        ..
                    }) = tokens.get(idx + 2)
                    && !fv.fields.iter().any(|f| f.name == *fname)
                {
                    diags.push(Diagnostic {
                        message: format!(
                            "{} references unknown source field 'prev.{}' (state '{}' has no field '{}')",
                            context, fname, fv.name, fname
                        ),
                        span: span.clone(),
                    });
                }
                idx += 3;
                continue;
            }

            let preceded_by_member =
                matches!(prev_kind, Some(TokenKind::Dot | TokenKind::ColonColon));
            let followed_by_path_or_call = matches!(
                next_kind,
                Some(TokenKind::ColonColon | TokenKind::LParen | TokenKind::LBrace)
            );
            let is_builtin = matches!(
                ident.as_str(),
                "true"
                    | "false"
                    | "if"
                    | "else"
                    | "as"
                    | "None"
                    | "Some"
                    | "Ok"
                    | "Err"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "u128"
                    | "usize"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "i128"
                    | "isize"
                    | "f32"
                    | "f64"
                    | "bool"
                    | "String"
                    | "Vec"
                    | "Option"
                    | "Result"
            );

            if !preceded_by_member
                && !followed_by_path_or_call
                && !is_builtin
                && !allowed_idents.contains(ident.as_str())
            {
                diags.push(Diagnostic {
                    message: format!("{} references unknown identifier '{}'", context, ident),
                    span: span.clone(),
                });
            }
        }
        idx += 1;
    }
}

fn resolve_alias_full<'a>(ty: &'a str, aliases: &HashMap<&'a str, &'a str>) -> &'a str {
    let mut seen = HashSet::new();
    let mut curr = ty.trim();
    while seen.insert(curr) {
        if let Some(&next) = aliases.get(curr) {
            curr = next.trim();
        } else {
            break;
        }
    }
    curr
}

fn resolve_alias_base<'a>(ty: &'a str, aliases: &HashMap<&'a str, &'a str>) -> &'a str {
    let mut seen = HashSet::new();
    let mut curr = ty.split('<').next().unwrap_or(ty).trim();
    while seen.insert(curr) {
        if let Some(&next) = aliases.get(curr) {
            curr = next.split('<').next().unwrap_or(next).trim();
        } else {
            break;
        }
    }
    curr
}

fn check_atomic_require(
    sys: &SystemDef,
    atomic: &AtomicAction,
    req: &AtomicRequire,
    all_enums: &HashMap<&str, &EnumDef>,
    type_aliases: &HashMap<&str, &str>,
    diags: &mut Vec<Diagnostic>,
) {
    let tokens = match tokenize(&req.expr) {
        Ok(t) => t,
        Err(e) => {
            diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' has invalid require precondition '{}': {}",
                    atomic.name, sys.name, req.expr, e
                ),
                span: req.span.clone(),
            });
            return;
        }
    };
    let mut checker = RequireChecker {
        tokens,
        pos: 0,
        sys,
        atomic,
        req,
        all_enums,
        type_aliases,
        diags,
    };
    if checker.parse_or() && !matches!(checker.peek().kind, TokenKind::Eof) {
        let tok = checker.peek().clone();
        checker.diags.push(Diagnostic {
            message: format!(
                "Atomic '{}' in system '{}' has unexpected token '{}' in require precondition '{}'",
                checker.atomic.name, checker.sys.name, tok.lexeme, checker.req.expr
            ),
            span: checker.req.span.clone(),
        });
    }
}

struct RequireChecker<'a> {
    tokens: Vec<Token>,
    pos: usize,
    sys: &'a SystemDef,
    atomic: &'a AtomicAction,
    req: &'a AtomicRequire,
    all_enums: &'a HashMap<&'a str, &'a EnumDef>,
    type_aliases: &'a HashMap<&'a str, &'a str>,
    diags: &'a mut Vec<Diagnostic>,
}

impl<'a> RequireChecker<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn bump(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn parse_or(&mut self) -> bool {
        if !self.parse_and() {
            return false;
        }
        while self.peek().kind == TokenKind::OrOr {
            self.bump();
            if !self.parse_and() {
                return false;
            }
        }
        true
    }

    fn parse_and(&mut self) -> bool {
        if !self.parse_unary() {
            return false;
        }
        while self.peek().kind == TokenKind::AndAnd {
            self.bump();
            if !self.parse_unary() {
                return false;
            }
        }
        true
    }

    fn parse_unary(&mut self) -> bool {
        if self.peek().kind == TokenKind::Bang {
            self.bump();
            return self.parse_unary();
        }
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            if !self.parse_or() {
                return false;
            }
            if self.peek().kind != TokenKind::RParen {
                self.diags.push(Diagnostic {
                    message: format!(
                        "Atomic '{}' in system '{}' has unclosed '(' in require precondition '{}'",
                        self.atomic.name, self.sys.name, self.req.expr
                    ),
                    span: self.req.span.clone(),
                });
                return false;
            }
            self.bump();
            return true;
        }
        self.parse_atom()
    }

    fn parse_atom(&mut self) -> bool {
        let tok = self.bump();
        let TokenKind::Ident(lhs) = tok.kind else {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' has invalid require precondition '{}' (expected field name, found '{}')",
                    self.atomic.name, self.sys.name, self.req.expr, tok.lexeme
                ),
                span: self.req.span.clone(),
            });
            return false;
        };
        if lhs == "true" || lhs == "false" {
            return true;
        }

        let op_str = match &self.peek().kind {
            TokenKind::EqEq => {
                self.bump();
                "=="
            }
            TokenKind::BangEq => {
                self.bump();
                "!="
            }
            TokenKind::Ident(kw) if kw == "is" => {
                self.bump();
                "is"
            }
            _ => {
                self.diags.push(Diagnostic {
                    message: format!(
                        "Atomic '{}' in system '{}' has invalid require precondition '{}' (expected '==', '!=', or 'is' after '{}')",
                        self.atomic.name, self.sys.name, self.req.expr, lhs
                    ),
                    span: self.req.span.clone(),
                });
                return false;
            }
        };

        let rhs_tok = self.bump();
        let TokenKind::Ident(rhs) = rhs_tok.kind else {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' has invalid require precondition '{}' (expected state name after '{}')",
                    self.atomic.name, self.sys.name, self.req.expr, op_str
                ),
                span: self.req.span.clone(),
            });
            return false;
        };

        let Some(field) = self.sys.fields.iter().find(|f| f.name == lhs) else {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' require clause references unknown field '{}'",
                    self.atomic.name, self.sys.name, lhs
                ),
                span: self.req.span.clone(),
            });
            return true;
        };
        let base_ty = resolve_alias_base(&field.ty, self.type_aliases);
        let Some(en) = self.all_enums.get(base_ty) else {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' require clause field '{}' has non-enum type '{}'",
                    self.atomic.name, self.sys.name, lhs, base_ty
                ),
                span: self.req.span.clone(),
            });
            return true;
        };
        let Some(variant) = en.variants.iter().find(|v| v.name == rhs) else {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' require clause references unknown state '{}::{}'",
                    self.atomic.name, self.sys.name, en.name, rhs
                ),
                span: self.req.span.clone(),
            });
            return true;
        };
        if (op_str == "==" || op_str == "!=") && !variant.fields.is_empty() {
            self.diags.push(Diagnostic {
                message: format!(
                    "Atomic '{}' in system '{}' require clause uses '{}' on payload state '{}::{}'; use '{} is {}' instead",
                    self.atomic.name, self.sys.name, op_str, en.name, rhs, lhs, rhs
                ),
                span: self.req.span.clone(),
            });
        }
        true
    }
}
