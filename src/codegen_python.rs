//! Zero-dependency Python 3.11+ code generator (`specc build --target python`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use crate::ast::*;
use crate::hash::{compute_spec_hash, stamp_generated};
use crate::loader::LoadedPackage;

pub fn generate_python_package(pkg: &LoadedPackage) -> String {
    let spec_hash = compute_spec_hash(pkg);
    let mut out = String::new();
    writeln!(out, "from __future__ import annotations").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "from dataclasses import dataclass, replace").unwrap();
    writeln!(out, "from enum import Enum").unwrap();
    writeln!(out, "from typing import Generic, Protocol, TypeVar, Union").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "SPEC_HASH: str = \"{}\"", spec_hash).unwrap();
    writeln!(out).unwrap();
    writeln!(out, "class TransitionError(ValueError):").unwrap();
    writeln!(out, "    pass").unwrap();
    writeln!(out).unwrap();

    // Collect all files in dependency-first order (modules, then root)
    let mut all_files: Vec<&SpecFile> = pkg.modules.values().collect();
    all_files.push(&pkg.root);

    // Collect all generic type parameters across all enums
    let mut type_vars = BTreeSet::new();
    for file in &all_files {
        for item in &file.items {
            if let Item::Enum(e) = item {
                for tp in &e.type_params {
                    type_vars.insert(tp.clone());
                }
            }
        }
    }
    if !type_vars.is_empty() {
        for tv in &type_vars {
            writeln!(out, "{} = TypeVar(\"{}\")", tv, tv).unwrap();
        }
        writeln!(out).unwrap();
    }

    // Build global indices for enums, types, type aliases, type unions, and invariants
    let mut enum_map: HashMap<&str, &EnumDef> = HashMap::new();
    let mut type_map: HashMap<&str, &TypeDef> = HashMap::new();
    let mut type_aliases: HashMap<&str, &str> = HashMap::new();
    let mut type_unions: HashMap<&str, &TypeUnionDef> = HashMap::new();
    let mut invariants_by_target: HashMap<&str, Vec<&InvariantClause>> = HashMap::new();

    for file in &all_files {
        for item in &file.items {
            match item {
                Item::Enum(e) => {
                    enum_map.insert(e.name.as_str(), e);
                }
                Item::Type(t) => {
                    type_map.insert(t.name.as_str(), t);
                }
                Item::TypeAlias(ta) => {
                    type_aliases.insert(ta.name.as_str(), ta.target.as_str());
                }
                Item::TypeUnion(tu) => {
                    type_unions.insert(tu.name.as_str(), tu);
                }
                Item::Invariant(inv) => {
                    let entry = invariants_by_target.entry(inv.target.as_str()).or_default();
                    for clause in &inv.clauses {
                        entry.push(clause);
                    }
                }
                _ => {}
            }
        }
    }

    // Emit type aliases, type unions, types, pure functions, enums, and systems in dependency order (deduplicating by name)
    let mut emitted_types = HashSet::new();
    let mut emitted_fns = HashSet::new();
    let mut emitted_enums = HashSet::new();
    let mut emitted_systems = HashSet::new();

    for file in &all_files {
        for item in &file.items {
            match item {
                Item::TypeAlias(ta) if emitted_types.insert(ta.name.as_str()) => {
                    writeln!(out, "{} = {}\n", ta.name, map_py_type(&ta.target)).unwrap();
                }
                Item::TypeUnion(tu) if emitted_types.insert(tu.name.as_str()) => {
                    emit_py_type_union(&mut out, tu);
                }
                Item::Type(t) if emitted_types.insert(t.name.as_str()) => {
                    emit_py_type(&mut out, t);
                }
                Item::PureFn(f) if emitted_fns.insert(f.name.as_str()) => {
                    emit_py_pure_fn(&mut out, f);
                }
                Item::Enum(e) if emitted_enums.insert(e.name.as_str()) => {
                    let clauses = invariants_by_target
                        .get(e.name.as_str())
                        .map(|v| v.as_slice())
                        .unwrap_or(&[]);
                    emit_py_enum(&mut out, e, clauses);
                }
                Item::System(s) if emitted_systems.insert(s.name.as_str()) => {
                    let clauses = invariants_by_target
                        .get(s.name.as_str())
                        .map(|v| v.as_slice())
                        .unwrap_or(&[]);
                    emit_py_system(
                        &mut out,
                        s,
                        clauses,
                        &enum_map,
                        &type_map,
                        &type_aliases,
                        &type_unions,
                    );
                }
                _ => {}
            }
        }
    }

    // Emit `Holes` Protocol for root file holes
    let holes: Vec<&HoleDef> = pkg
        .root
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Hole(h) => Some(h),
            _ => None,
        })
        .collect();
    if !holes.is_empty() {
        emit_py_holes_protocol(&mut out, &holes);
    }

    stamp_generated(
        "#",
        "@generated by specc (spec-lang v1, target=python) — do not edit manually.",
        &spec_hash,
        &out,
    )
}

pub fn generate_python_holes_scaffold(pkg: &LoadedPackage, gen_mod: &str) -> String {
    let mut out = String::new();
    let holes: Vec<&HoleDef> = pkg
        .root
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Hole(h) => Some(h),
            _ => None,
        })
        .collect();

    writeln!(out, "# Starter implementation of `{}.Holes`.", gen_mod).unwrap();
    writeln!(out, "# Fill in each method; do not edit `{}.py`.", gen_mod).unwrap();
    writeln!(out, "from __future__ import annotations").unwrap();
    writeln!(out).unwrap();
    if holes.is_empty() {
        writeln!(out, "# No `implement;` holes declared in the spec.").unwrap();
        return out;
    }

    writeln!(out, "from {} import *", gen_mod).unwrap();
    writeln!(out).unwrap();
    writeln!(out, "class AppHoles:").unwrap();
    for h in &holes {
        let kw = if h.is_async { "async def" } else { "def" };
        let params: Vec<String> = h
            .params
            .iter()
            .map(|p| format!("{}: {}", p.name, map_py_type(&p.ty)))
            .collect();
        let ret = h
            .ret_ty
            .as_ref()
            .map(|r| map_py_type(r))
            .unwrap_or_else(|| "None".to_string());
        if params.is_empty() {
            writeln!(out, "    {} {}(self) -> {}:", kw, h.name, ret).unwrap();
        } else {
            writeln!(
                out,
                "    {} {}(self, {}) -> {}:",
                kw,
                h.name,
                params.join(", "),
                ret
            )
            .unwrap();
        }
        writeln!(
            out,
            "        raise NotImplementedError(\"implement {}\")",
            h.name
        )
        .unwrap();
        writeln!(out).unwrap();
    }
    out
}

fn emit_py_pure_fn(out: &mut String, f: &PureFnDef) {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, map_py_type(&p.ty)))
        .collect();
    let py_body = rewrite_py_pure_expr(&f.body);
    writeln!(
        out,
        "def {}({}) -> {}:",
        f.name,
        params.join(", "),
        map_py_type(&f.ret_ty)
    )
    .unwrap();
    writeln!(out, "    return {}", py_body).unwrap();
    writeln!(out).unwrap();
}

fn rewrite_py_pure_expr(expr: &str) -> String {
    let mut s = expr.replace("::", ".");
    for ty in [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
        "f32", "f64",
    ] {
        s = s.replace(&format!(" as {}", ty), "");
    }
    let s = rewrite_py_if_else(&s);
    to_py_bool_ops(&s)
}

fn rewrite_py_if_else(expr: &str) -> String {
    let chars: Vec<char> = expr.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some((rendered, next_i)) = try_parse_py_if(&chars, i) {
            out.push_str(&rendered);
            i = next_i;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn try_parse_py_if(chars: &[char], start: usize) -> Option<(String, usize)> {
    // Match standalone keyword `if`
    if start + 2 > chars.len() || chars[start] != 'i' || chars[start + 1] != 'f' {
        return None;
    }
    if start > 0 && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_') {
        return None;
    }
    if start + 2 < chars.len()
        && (chars[start + 2].is_ascii_alphanumeric() || chars[start + 2] == '_')
    {
        return None;
    }
    let mut i = start + 2;
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    // Condition runs until top-level `{`
    let cond_start = i;
    let mut paren_depth = 0usize;
    while i < chars.len() {
        match chars[i] {
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            '{' if paren_depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    if i >= chars.len() || chars[i] != '{' {
        return None;
    }
    let cond: String = chars[cond_start..i].iter().collect();
    let (then_raw, mut j) = extract_balanced_braces(chars, i)?;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    // Expect keyword `else`
    if j + 4 > chars.len()
        || chars[j..j + 4] != ['e', 'l', 's', 'e']
        || (j + 4 < chars.len() && (chars[j + 4].is_ascii_alphanumeric() || chars[j + 4] == '_'))
    {
        return None;
    }
    j += 4;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    let (else_expr, end_i) = if j < chars.len() && chars[j] == '{' {
        let (raw, next_j) = extract_balanced_braces(chars, j)?;
        (rewrite_py_if_else(raw.trim()), next_j)
    } else {
        try_parse_py_if(chars, j)?
    };
    let rendered = format!(
        "(({}) if ({}) else ({}))",
        rewrite_py_if_else(then_raw.trim()),
        rewrite_py_if_else(cond.trim()),
        else_expr
    );
    Some((rendered, end_i))
}

fn extract_balanced_braces(chars: &[char], open_idx: usize) -> Option<(String, usize)> {
    if open_idx >= chars.len() || chars[open_idx] != '{' {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < chars.len() {
        match chars[i] {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let inner: String = chars[open_idx + 1..i].iter().collect();
                    return Some((inner, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn escape_py_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            other => out.push(other),
        }
    }
    out
}

fn emit_py_type_union(out: &mut String, tu: &TypeUnionDef) {
    writeln!(out, "class {}(str, Enum):", tu.name).unwrap();
    for v in &tu.variants {
        let wire = if tu.has_wire_codec() {
            tu.resolved_wire_name(v)
        } else {
            v.name.clone()
        };
        writeln!(out, "    {} = \"{}\"", v.name, escape_py_str(&wire)).unwrap();
    }
    writeln!(out).unwrap();
}

fn emit_py_type(out: &mut String, t: &TypeDef) {
    writeln!(out, "@dataclass(frozen=True, slots=True)").unwrap();
    writeln!(out, "class {}:", t.name).unwrap();
    if t.fields.is_empty() {
        writeln!(out, "    pass").unwrap();
    } else {
        for f in &t.fields {
            writeln!(out, "    {}: {}", f.name, map_py_type(&f.ty)).unwrap();
        }
    }
    writeln!(out).unwrap();
}

fn emit_py_enum(out: &mut String, e: &EnumDef, invariants: &[&InvariantClause]) {
    let mut events = BTreeSet::new();
    for v in &e.variants {
        for t in &v.transitions {
            events.insert(t.event.clone());
        }
    }

    // Event Enum
    let event_enum = format!("{}Event", e.name);
    writeln!(out, "class {}(str, Enum):", event_enum).unwrap();
    if events.is_empty() {
        writeln!(out, "    pass").unwrap();
    } else {
        for ev in &events {
            writeln!(out, "    {} = \"{}\"", to_screaming_snake(ev), ev).unwrap();
        }
    }
    writeln!(out).unwrap();

    let has_computed = py_enum_has_computed_transitions(e);
    let base_cls = format!("_{}Base", e.name);
    let snake = to_snake_case(&e.name);

    if has_computed {
        emit_py_computed_base_class(out, e, invariants, &events, &base_cls, &snake);
    }

    // Variant dataclasses
    let generic_base = match (has_computed, e.type_params.is_empty()) {
        (false, true) => String::new(),
        (false, false) => format!("(Generic[{}])", e.type_params.join(", ")),
        (true, true) => format!("({})", base_cls),
        (true, false) => format!("({}, Generic[{}])", base_cls, e.type_params.join(", ")),
    };
    let mut union_members = Vec::new();
    for v in &e.variants {
        let cls = format!("{}{}", e.name, v.name);
        if e.type_params.is_empty() {
            union_members.push(cls.clone());
        } else {
            union_members.push(format!("{}[{}]", cls, e.type_params.join(", ")));
        }
        writeln!(out, "@dataclass(frozen=True, slots=True)").unwrap();
        writeln!(out, "class {}{}:", cls, generic_base).unwrap();
        if v.fields.is_empty() {
            writeln!(out, "    pass").unwrap();
        } else {
            for f in &v.fields {
                writeln!(out, "    {}: {}", f.name, map_py_type(&f.ty)).unwrap();
            }
        }
        writeln!(out).unwrap();
    }

    writeln!(out, "{} = Union[{}]", e.name, union_members.join(", ")).unwrap();
    writeln!(out).unwrap();

    // state_name helper
    writeln!(out, "def {}_state_name(state: {}) -> str:", snake, e.name).unwrap();
    writeln!(out, "    match state:").unwrap();
    for v in &e.variants {
        writeln!(out, "        case {}{}():", e.name, v.name).unwrap();
        writeln!(out, "            return \"{}\"", v.name).unwrap();
    }
    writeln!(
        out,
        "    raise TransitionError(f\"Unknown state: {{state!r}}\")"
    )
    .unwrap();
    writeln!(out).unwrap();

    // is_terminal helper
    let terminals: Vec<String> = e
        .variants
        .iter()
        .filter(|v| v.terminal)
        .map(|v| format!("{}{}", e.name, v.name))
        .collect();
    writeln!(out, "def {}_is_terminal(state: {}) -> bool:", snake, e.name).unwrap();
    if terminals.is_empty() {
        writeln!(out, "    return False").unwrap();
    } else {
        writeln!(
            out,
            "    return isinstance(state, ({},))",
            terminals.join(", ")
        )
        .unwrap();
    }
    writeln!(out).unwrap();

    // Group transitions by (from, event, to)
    let mut grouped: BTreeMap<(String, String, String), Vec<Option<String>>> = BTreeMap::new();
    for v in &e.variants {
        for t in &v.transitions {
            let effective_guard = t.guard.as_ref().and_then(|g| {
                if py_guard_uses_event_param(g, &t.event_params) {
                    None
                } else {
                    Some(g.clone())
                }
            });
            grouped
                .entry((v.name.clone(), t.event.clone(), t.target.clone()))
                .or_default()
                .push(effective_guard);
        }
    }

    // transition_<enum>(prev, event, next)
    writeln!(
        out,
        "def transition_{}(prev: {}, event: {}, next: {}) -> {}:",
        snake, e.name, event_enum, e.name, e.name
    )
    .unwrap();
    writeln!(out, "    match (prev, event, next):").unwrap();
    for ((from_name, ev_name, to_name), guards) in grouped {
        let from_var = e.variants.iter().find(|x| x.name == from_name).unwrap();
        let to_var = e.variants.iter().find(|x| x.name == to_name).unwrap();
        writeln!(
            out,
            "        case ({}{}(), {}.{}, {}{}()):",
            e.name,
            from_var.name,
            event_enum,
            to_screaming_snake(&ev_name),
            e.name,
            to_var.name
        )
        .unwrap();

        if guards.iter().all(|g| g.is_some()) {
            let raw_guards: Vec<&str> = guards.iter().filter_map(|g| g.as_deref()).collect();
            let rewritten: Vec<String> = raw_guards
                .iter()
                .map(|g| format!("({})", rewrite_py_state_expr(g, &from_var.fields, "prev.")))
                .collect();
            let combined = raw_guards.join(" || ").replace('\"', "\\\"");
            writeln!(
                out,
                "            if not ({}): raise TransitionError(\"GuardFailed: {}\")",
                rewritten.join(" or "),
                combined
            )
            .unwrap();
        }

        for clause in invariants {
            if let InvariantClause::State { state, exprs, .. } = clause
                && state == &to_var.name
            {
                for expr in exprs {
                    let rewritten = rewrite_py_state_expr(expr, &to_var.fields, "next.");
                    let escaped = expr.replace('\"', "\\\"");
                    writeln!(
                        out,
                        "            if not ({}): raise TransitionError(\"InvariantViolation: {}\")",
                        rewritten, escaped
                    )
                    .unwrap();
                }
            }
        }

        for clause in invariants {
            if let InvariantClause::Transition {
                from,
                to,
                event,
                exprs,
                ..
            } = clause
                && from == &from_var.name
                && to == &to_var.name
                && event.as_deref().is_none_or(|ev| ev == ev_name)
            {
                for expr in exprs {
                    let rewritten = to_py_bool_ops(&expr.replace("::", "."));
                    let escaped = expr.replace('\"', "\\\"");
                    writeln!(
                        out,
                        "            if not ({}): raise TransitionError(\"InvariantViolation: {}\")",
                        rewritten, escaped
                    )
                    .unwrap();
                }
            }
        }

        writeln!(out, "            return next").unwrap();
    }
    writeln!(out, "        case _:").unwrap();
    writeln!(
        out,
        "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(prev)}} --{{event.value}}--> {{{}_state_name(next)}}\")",
        snake, snake
    )
    .unwrap();
    writeln!(out).unwrap();
}

fn py_enum_has_computed_transitions(e: &EnumDef) -> bool {
    e.variants
        .iter()
        .any(|v| v.transitions.iter().any(Transition::is_computed))
}

fn py_event_is_computed_method(e: &EnumDef, event_name: &str) -> bool {
    if !py_enum_has_computed_transitions(e) {
        return false;
    }
    let mut found = false;
    for v in &e.variants {
        for t in &v.transitions {
            if t.event == event_name {
                found = true;
                let target_is_unit = e
                    .variants
                    .iter()
                    .find(|tv| tv.name == t.target)
                    .is_some_and(|tv| tv.fields.is_empty());
                if !t.is_computed() && !target_is_unit {
                    return false;
                }
            }
        }
    }
    found
}

fn py_guard_uses_event_param(guard: &str, event_params: &[EventParam]) -> bool {
    if event_params.is_empty() {
        return false;
    }
    let param_names: HashSet<&str> = event_params.iter().map(|p| p.name.as_str()).collect();
    let chars: Vec<char> = guard.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            let prev_is_path = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
            if !prev_is_dot && !prev_is_path {
                let ident: String = chars[start..i].iter().collect();
                if param_names.contains(ident.as_str()) {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

fn rewrite_py_computed_expr(
    expr: &str,
    from_fields: &[Field],
    param_map: &HashMap<&str, &str>,
) -> String {
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            out.push(chars[i]);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    out.push(chars[i]);
                    i += 1;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            let prev_is_path = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
            let next_is_dot = i < chars.len() && chars[i] == '.';
            let next_is_path = i + 1 < chars.len() && chars[i] == ':' && chars[i + 1] == ':';
            let next_is_call = chars[i..]
                .iter()
                .find(|c| !c.is_whitespace())
                .copied()
                == Some('(');

            if !prev_is_dot && !prev_is_path && ident == "prev" && next_is_dot {
                i += 1;
                let fstart = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let fname: String = chars[fstart..i].iter().collect();
                write!(out, "self.{}", fname).unwrap();
            } else if !prev_is_dot && !prev_is_path && !next_is_path && !next_is_call {
                if let Some(&canon) = param_map.get(ident.as_str()) {
                    out.push_str(canon);
                } else if from_fields.iter().any(|f| f.name == ident) {
                    write!(out, "self.{}", ident).unwrap();
                } else {
                    out.push_str(&ident);
                }
            } else {
                out.push_str(&ident);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    rewrite_py_pure_expr(&out)
}

fn emit_py_computed_base_class(
    out: &mut String,
    e: &EnumDef,
    invariants: &[&InvariantClause],
    events: &BTreeSet<String>,
    base_cls: &str,
    snake: &str,
) {
    writeln!(out, "class {}:", base_cls).unwrap();
    writeln!(out, "    __slots__ = ()").unwrap();
    writeln!(out).unwrap();

    for ev_name in events {
        if !py_event_is_computed_method(e, ev_name) {
            continue;
        }
        let mut by_from: Vec<(&VariantDef, Vec<&Transition>)> = Vec::new();
        let mut canonical_params: Option<&[EventParam]> = None;
        let mut distinct_targets: BTreeSet<&str> = BTreeSet::new();

        for v in &e.variants {
            let matching: Vec<&Transition> = v
                .transitions
                .iter()
                .filter(|t| t.event == *ev_name)
                .collect();
            if !matching.is_empty() {
                if canonical_params.is_none() {
                    canonical_params = Some(matching[0].event_params.as_slice());
                }
                for t in &matching {
                    distinct_targets.insert(t.target.as_str());
                }
                by_from.push((v, matching));
            }
        }
        let canonical_params = canonical_params.unwrap_or(&[]);
        let fn_name = to_snake_case(ev_name);
        let invalid_to = if distinct_targets.len() == 1 {
            *distinct_targets.iter().next().unwrap()
        } else {
            "*"
        };

        if canonical_params.is_empty() {
            writeln!(out, "    def {}(self) -> {}:", fn_name, e.name).unwrap();
        } else {
            let params_str: Vec<String> = canonical_params
                .iter()
                .map(|p| format!("{}: {}", p.name, map_py_type(&p.ty)))
                .collect();
            writeln!(
                out,
                "    def {}(self, {}) -> {}:",
                fn_name,
                params_str.join(", "),
                e.name
            )
            .unwrap();
        }

        writeln!(out, "        match self:").unwrap();
        for (from_var, trs) in &by_from {
            writeln!(out, "            case {}{}():", e.name, from_var.name).unwrap();
            if trs.len() == 1 {
                let t = trs[0];
                let param_map: HashMap<&str, &str> = t
                    .event_params
                    .iter()
                    .zip(canonical_params.iter())
                    .map(|(tp, cp)| (tp.name.as_str(), cp.name.as_str()))
                    .collect();
                if let Some(guard) = &t.guard {
                    let cond = rewrite_py_computed_expr(guard, &from_var.fields, &param_map);
                    let escaped = escape_py_str(guard);
                    writeln!(
                        out,
                        "                if not ({}): raise TransitionError(\"GuardFailed: {}\")",
                        cond, escaped
                    )
                    .unwrap();
                }
                emit_py_computed_arm_body(
                    out,
                    "                ",
                    e,
                    from_var,
                    t,
                    &param_map,
                    invariants,
                );
            } else {
                let guarded: Vec<&Transition> =
                    trs.iter().copied().filter(|t| t.guard.is_some()).collect();
                let unguarded: Vec<&Transition> =
                    trs.iter().copied().filter(|t| t.guard.is_none()).collect();

                for (idx, t) in guarded.iter().enumerate() {
                    let param_map: HashMap<&str, &str> = t
                        .event_params
                        .iter()
                        .zip(canonical_params.iter())
                        .map(|(tp, cp)| (tp.name.as_str(), cp.name.as_str()))
                        .collect();
                    let guard = t.guard.as_deref().unwrap();
                    let cond = rewrite_py_computed_expr(guard, &from_var.fields, &param_map);
                    let kw = if idx == 0 { "if" } else { "elif" };
                    writeln!(out, "                {} ({}):", kw, cond).unwrap();
                    emit_py_computed_arm_body(
                        out,
                        "                    ",
                        e,
                        from_var,
                        t,
                        &param_map,
                        invariants,
                    );
                }

                if let Some(t) = unguarded.first() {
                    let param_map: HashMap<&str, &str> = t
                        .event_params
                        .iter()
                        .zip(canonical_params.iter())
                        .map(|(tp, cp)| (tp.name.as_str(), cp.name.as_str()))
                        .collect();
                    writeln!(out, "                else:").unwrap();
                    emit_py_computed_arm_body(
                        out,
                        "                    ",
                        e,
                        from_var,
                        t,
                        &param_map,
                        invariants,
                    );
                } else {
                    let raw_guards: Vec<&str> = guarded
                        .iter()
                        .filter_map(|t| t.guard.as_deref())
                        .collect();
                    let combined = escape_py_str(&raw_guards.join(" || "));
                    writeln!(out, "                else:").unwrap();
                    writeln!(
                        out,
                        "                    raise TransitionError(\"GuardFailed: {}\")",
                        combined
                    )
                    .unwrap();
                }
            }
        }
        writeln!(out, "            case _:").unwrap();
        writeln!(
            out,
            "                raise TransitionError(f\"InvalidTransition: {{{}_state_name(self)}} --{}--> {}\")",
            snake,
            escape_py_str(ev_name),
            escape_py_str(invalid_to)
        )
        .unwrap();
        writeln!(out).unwrap();
    }
}

fn emit_py_computed_arm_body(
    out: &mut String,
    indent: &str,
    e: &EnumDef,
    from_var: &VariantDef,
    t: &Transition,
    param_map: &HashMap<&str, &str>,
    invariants: &[&InvariantClause],
) {
    let to_var = e.variants.iter().find(|v| v.name == t.target).unwrap();
    if to_var.fields.is_empty() {
        writeln!(out, "{indent}next_state = {}{}()", e.name, to_var.name).unwrap();
    } else {
        let mut field_args = Vec::new();
        for tf in &to_var.fields {
            if let Some(upd) = t.field_updates.iter().find(|u| u.field == tf.name) {
                let rhs = rewrite_py_computed_expr(&upd.expr, &from_var.fields, param_map);
                field_args.push(format!("{}={}", tf.name, rhs));
            } else {
                field_args.push(format!("{}=self.{}", tf.name, tf.name));
            }
        }
        writeln!(
            out,
            "{indent}next_state = {}{}({})",
            e.name,
            to_var.name,
            field_args.join(", ")
        )
        .unwrap();
    }

    for clause in invariants {
        if let InvariantClause::State { state, exprs, .. } = clause
            && state == &to_var.name
        {
            for expr in exprs {
                let rewritten = rewrite_py_state_expr(expr, &to_var.fields, "next_state.");
                let escaped = escape_py_str(expr);
                writeln!(
                    out,
                    "{indent}if not ({}): raise TransitionError(\"InvariantViolation: {}\")",
                    rewritten, escaped
                )
                .unwrap();
            }
        }
    }

    let mut had_trans = false;
    for clause in invariants {
        if let InvariantClause::Transition {
            from,
            to,
            event,
            exprs,
            ..
        } = clause
            && from == &from_var.name
            && to == &to_var.name
            && event.as_deref().is_none_or(|ev| ev == t.event)
        {
            if !had_trans {
                writeln!(out, "{indent}prev = self").unwrap();
                writeln!(out, "{indent}next = next_state").unwrap();
                had_trans = true;
            }
            for expr in exprs {
                let rewritten = to_py_bool_ops(&expr.replace("::", "."));
                let escaped = escape_py_str(expr);
                writeln!(
                    out,
                    "{indent}if not ({}): raise TransitionError(\"InvariantViolation: {}\")",
                    rewritten, escaped
                )
                .unwrap();
            }
        }
    }

    writeln!(out, "{indent}return next_state").unwrap();
}

fn rewrite_py_atomic_arg_expr(expr: &str, s: &SystemDef, atomic_params: &[EventParam]) -> String {
    let param_names: HashSet<&str> = atomic_params.iter().map(|p| p.name.as_str()).collect();
    let field_names: HashSet<&str> = s.fields.iter().map(|f| f.name.as_str()).collect();
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            out.push(chars[i]);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    out.push(chars[i]);
                    i += 1;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            let prev_is_path = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
            let next_is_path = i + 1 < chars.len() && chars[i] == ':' && chars[i + 1] == ':';
            let next_is_call = chars[i..]
                .iter()
                .find(|c| !c.is_whitespace())
                .copied()
                == Some('(');
            if !prev_is_dot && !prev_is_path && !next_is_path && !next_is_call {
                if param_names.contains(ident.as_str()) {
                    out.push_str(&ident);
                } else if field_names.contains(ident.as_str()) {
                    write!(out, "candidate.{}", ident).unwrap();
                } else {
                    out.push_str(&ident);
                }
            } else {
                out.push_str(&ident);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    rewrite_py_pure_expr(&out)
}

fn emit_py_system(
    out: &mut String,
    s: &SystemDef,
    invariants: &[&InvariantClause],
    enum_map: &HashMap<&str, &EnumDef>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
    type_unions: &HashMap<&str, &TypeUnionDef>,
) {
    writeln!(out, "@dataclass").unwrap();
    writeln!(out, "class {}:", s.name).unwrap();
    for f in &s.fields {
        writeln!(out, "    {}: {}", f.name, map_py_type(&f.ty)).unwrap();
    }
    writeln!(out).unwrap();

    // Constructor `new(...)`
    let mut params = Vec::new();
    let mut field_inits = Vec::new();
    for f in &s.fields {
        let resolved_ty = resolve_py_alias_ty(&f.ty, type_aliases);
        let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
        let is_unit_enum_initial = f.initial.as_ref().is_some_and(|init_name| {
            enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| &v.name == init_name))
                .is_some_and(|v| v.fields.is_empty())
        });
        let is_union_initial = f.initial.as_ref().is_some_and(|init_name| {
            type_unions
                .get(base_ty)
                .is_some_and(|tu| tu.variants.iter().any(|v| &v.name == init_name))
        });

        if is_unit_enum_initial {
            let init_name = f.initial.as_ref().unwrap();
            field_inits.push(format!("{}={}{}()", f.name, base_ty, init_name));
        } else if is_union_initial {
            let init_name = f.initial.as_ref().unwrap();
            field_inits.push(format!("{}={}.{}", f.name, base_ty, init_name));
        } else {
            params.push(format!("{}: {}", f.name, map_py_type(&f.ty)));
            field_inits.push(format!("{}={}", f.name, f.name));
        }
    }

    writeln!(out, "    @classmethod").unwrap();
    if params.is_empty() {
        writeln!(out, "    def new(cls) -> {}:", s.name).unwrap();
    } else {
        writeln!(
            out,
            "    def new(cls, {}) -> {}:",
            params.join(", "),
            s.name
        )
        .unwrap();
    }
    writeln!(out, "        sys = cls({})", field_inits.join(", ")).unwrap();
    writeln!(out, "        sys.check_invariants()").unwrap();
    writeln!(out, "        return sys").unwrap();
    writeln!(out).unwrap();

    // check_invariants
    writeln!(out, "    def check_invariants(self) -> None:").unwrap();
    let mut had_inv = false;
    for clause in invariants {
        if let InvariantClause::Global { expr, .. } = clause {
            had_inv = true;
            let rewritten = rewrite_py_system_expr(expr, s, enum_map, type_map, type_aliases);
            let escaped = expr.replace('\"', "\\\"");
            writeln!(
                out,
                "        if not ({}): raise TransitionError(\"InvariantViolation: {}\")",
                rewritten, escaped
            )
            .unwrap();
        }
    }
    if !had_inv {
        writeln!(out, "        pass").unwrap();
    }
    writeln!(out).unwrap();

    // `atomic` methods
    for atomic in &s.atomics {
        let fn_name = to_snake_case(&atomic.name);
        let mut extra_params = Vec::new();
        for p in &atomic.params {
            extra_params.push(format!("{}: {}", p.name, map_py_type(&p.ty)));
        }
        for step in &atomic.steps {
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_py_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let en_opt = enum_map.get(base_ty).copied();
            let is_computed =
                en_opt.is_some_and(|en| py_event_is_computed_method(en, &step.event));
            let is_unit_target = en_opt
                .and_then(|e| e.variants.iter().find(|v| v.name == step.to))
                .is_some_and(|v| v.fields.is_empty());
            if !is_computed && !is_unit_target {
                extra_params.push(format!("next_{}: {}", step.field, map_py_type(&field.ty)));
            }
        }

        if extra_params.is_empty() {
            writeln!(out, "    def {}(self) -> None:", fn_name).unwrap();
        } else {
            writeln!(
                out,
                "    def {}(self, {}) -> None:",
                fn_name,
                extra_params.join(", ")
            )
            .unwrap();
        }
        for req in &atomic.requires {
            let rewritten = rewrite_py_system_expr(&req.expr, s, enum_map, type_map, type_aliases);
            let escaped = req.expr.replace('\"', "\\\"");
            writeln!(
                out,
                "        if not ({}): raise TransitionError(\"GuardFailed: {}\")",
                rewritten, escaped
            )
            .unwrap();
        }
        writeln!(out, "        candidate = replace(self)").unwrap();
        for step in &atomic.steps {
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_py_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let en_snake = to_snake_case(base_ty);
            let en_opt = enum_map.get(base_ty).copied();
            let is_computed =
                en_opt.is_some_and(|en| py_event_is_computed_method(en, &step.event));
            let target_variant =
                en_opt.and_then(|e| e.variants.iter().find(|v| v.name == step.to));
            let is_unit_target = target_variant.is_some_and(|v| v.fields.is_empty());
            let target_has_self_loop = target_variant.is_some_and(|v| {
                v.transitions
                    .iter()
                    .any(|t| t.target == step.to && t.event == step.event)
            });

            if is_computed {
                let ev_method = to_snake_case(&step.event);
                let call_args: Vec<String> = step
                    .event_args
                    .iter()
                    .map(|a| rewrite_py_atomic_arg_expr(a, s, &atomic.params))
                    .collect();
                let args_joined = call_args.join(", ");
                if step.is_wildcard() {
                    if target_has_self_loop {
                        writeln!(
                            out,
                            "        candidate.{} = candidate.{}.{}({})",
                            step.field, step.field, ev_method, args_joined
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "        if {}_state_name(candidate.{}) != \"{}\":",
                            en_snake, step.field, step.to
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(self.{})}} --{}--> {{{}_state_name(candidate.{})}}\")",
                            en_snake, step.field, step.event, en_snake, step.field
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            out,
                            "        if {}_state_name(candidate.{}) != \"{}\":",
                            en_snake, step.field, step.to
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "            candidate.{} = candidate.{}.{}({})",
                            step.field, step.field, ev_method, args_joined
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "            if {}_state_name(candidate.{}) != \"{}\":",
                            en_snake, step.field, step.to
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "                raise TransitionError(f\"InvalidTransition: {{{}_state_name(self.{})}} --{}--> {{{}_state_name(candidate.{})}}\")",
                            en_snake, step.field, step.event, en_snake, step.field
                        )
                        .unwrap();
                    }
                } else {
                    writeln!(
                        out,
                        "        if {}_state_name(candidate.{}) != \"{}\":",
                        en_snake, step.field, step.from
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(candidate.{})}} --{}--> {}\")",
                        en_snake, step.field, step.event, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "        candidate.{} = candidate.{}.{}({})",
                        step.field, step.field, ev_method, args_joined
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "        if {}_state_name(candidate.{}) != \"{}\":",
                        en_snake, step.field, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(self.{})}} --{}--> {{{}_state_name(candidate.{})}}\")",
                        en_snake, step.field, step.event, en_snake, step.field
                    )
                    .unwrap();
                }
                continue;
            }

            let next_expr = if is_unit_target {
                format!("{}{}()", base_ty, step.to)
            } else {
                format!("next_{}", step.field)
            };
            if step.is_wildcard() {
                if !is_unit_target {
                    writeln!(
                        out,
                        "        if {}_state_name({}) != \"{}\":",
                        en_snake, next_expr, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(candidate.{})}} --{}--> {{{}_state_name({})}}\")",
                        en_snake, step.field, step.event, en_snake, next_expr
                    )
                    .unwrap();
                }
                if target_has_self_loop {
                    writeln!(
                        out,
                        "        candidate.{} = transition_{}(candidate.{}, {}Event.{}, {})",
                        step.field,
                        en_snake,
                        step.field,
                        base_ty,
                        to_screaming_snake(&step.event),
                        next_expr
                    )
                    .unwrap();
                } else {
                    writeln!(
                        out,
                        "        if {}_state_name(candidate.{}) != \"{}\":",
                        en_snake, step.field, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            candidate.{} = transition_{}(candidate.{}, {}Event.{}, {})",
                        step.field,
                        en_snake,
                        step.field,
                        base_ty,
                        to_screaming_snake(&step.event),
                        next_expr
                    )
                    .unwrap();
                }
            } else {
                writeln!(
                    out,
                    "        if {}_state_name(candidate.{}) != \"{}\":",
                    en_snake, step.field, step.from
                )
                .unwrap();
                writeln!(
                    out,
                    "            raise TransitionError(f\"InvalidTransition: {{{}_state_name(candidate.{})}} --{}--> {}\")",
                    en_snake, step.field, step.event, step.to
                )
                .unwrap();
                writeln!(
                    out,
                    "        candidate.{} = transition_{}(candidate.{}, {}Event.{}, {})",
                    step.field,
                    en_snake,
                    step.field,
                    base_ty,
                    to_screaming_snake(&step.event),
                    next_expr
                )
                .unwrap();
            }
        }
        writeln!(out, "        candidate.check_invariants()").unwrap();
        for step in &atomic.steps {
            writeln!(
                out,
                "        self.{} = candidate.{}",
                step.field, step.field
            )
            .unwrap();
        }
        writeln!(out).unwrap();
    }
}

fn emit_py_hole_method(out: &mut String, h: &HoleDef) {
    let kw = if h.is_async { "async def" } else { "def" };
    let params: Vec<String> = h
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, map_py_type(&p.ty)))
        .collect();
    let ret = h
        .ret_ty
        .as_ref()
        .map(|r| map_py_type(r))
        .unwrap_or_else(|| "None".to_string());
    if params.is_empty() {
        writeln!(out, "    {} {}(self) -> {}: ...", kw, h.name, ret).unwrap();
    } else {
        writeln!(
            out,
            "    {} {}(self, {}) -> {}: ...",
            kw,
            h.name,
            params.join(", "),
            ret
        )
        .unwrap();
    }
}

fn emit_py_holes_protocol(out: &mut String, holes: &[&HoleDef]) {
    writeln!(out, "class Holes(Protocol):").unwrap();
    writeln!(
        out,
        "    \"\"\"Typed implementation holes declared with `implement;` in the spec.\"\"\""
    )
    .unwrap();
    for h in holes {
        emit_py_hole_method(out, h);
    }
    writeln!(out).unwrap();

    let pure_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::PureFn)
        .collect();
    if !pure_holes.is_empty() {
        writeln!(out, "class PureHoles(Protocol):").unwrap();
        writeln!(
            out,
            "    \"\"\"Pure `fn` implementation holes (deterministic, zero external I/O).\"\"\""
        )
        .unwrap();
        for h in &pure_holes {
            emit_py_hole_method(out, h);
        }
        writeln!(out).unwrap();
    }

    let effect_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::Effect && !h.is_async)
        .collect();
    if !effect_holes.is_empty() {
        writeln!(out, "class EffectHoles(Protocol):").unwrap();
        writeln!(
            out,
            "    \"\"\"Synchronous `effect` implementation holes (local I/O boundary).\"\"\""
        )
        .unwrap();
        for h in &effect_holes {
            emit_py_hole_method(out, h);
        }
        writeln!(out).unwrap();
    }

    let async_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::Effect && h.is_async)
        .collect();
    if !async_holes.is_empty() {
        writeln!(out, "class AsyncHoles(Protocol):").unwrap();
        writeln!(
            out,
            "    \"\"\"Non-blocking `async effect` implementation holes (native `async def`).\"\"\""
        )
        .unwrap();
        for h in &async_holes {
            emit_py_hole_method(out, h);
        }
        writeln!(out).unwrap();
    }
}

fn rewrite_py_state_expr(expr: &str, fields: &[Field], prefix: &str) -> String {
    let expr = to_py_bool_ops(&expr.replace("::", "."));
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            if !prev_is_dot && fields.iter().any(|f| f.name == ident) {
                out.push_str(prefix);
                out.push_str(&ident);
            } else {
                out.push_str(&ident);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn rewrite_py_system_expr(
    expr: &str,
    s: &SystemDef,
    enum_map: &HashMap<&str, &EnumDef>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
) -> String {
    let mut field_to_enum: HashMap<&str, &EnumDef> = HashMap::new();
    let mut variant_to_enum: HashMap<&str, &str> = HashMap::new();
    for f in &s.fields {
        let resolved_ty = resolve_py_alias_ty(&f.ty, type_aliases);
        let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
        if let Some(e) = enum_map.get(base_ty) {
            field_to_enum.insert(f.name.as_str(), *e);
            for v in &e.variants {
                if v.fields.is_empty() {
                    variant_to_enum.insert(v.name.as_str(), e.name.as_str());
                }
            }
        }
    }

    let mut struct_field_to_enum: HashMap<&str, &EnumDef> = HashMap::new();
    for t in type_map.values() {
        for f in &t.fields {
            let resolved_ty = resolve_py_alias_ty(&f.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            if let Some(e) = enum_map.get(base_ty) {
                struct_field_to_enum.insert(f.name.as_str(), *e);
            }
        }
    }

    let py_expr = rewrite_py_system_expr_bound(
        expr,
        s,
        &field_to_enum,
        &struct_field_to_enum,
        enum_map,
        &variant_to_enum,
        type_aliases,
        &[],
    );
    to_py_bool_ops(&py_expr.replace("::", "."))
}

fn py_iter_suffix(
    s: &SystemDef,
    field_name: &str,
    type_aliases: &HashMap<&str, &str>,
) -> &'static str {
    if let Some(f) = s.fields.iter().find(|f| f.name == field_name) {
        let resolved_ty = resolve_py_alias_ty(&f.ty, type_aliases);
        if resolved_ty.starts_with("Map<") {
            return ".values()";
        }
    }
    ""
}

#[allow(clippy::too_many_arguments)]
fn rewrite_py_system_expr_bound(
    expr: &str,
    s: &SystemDef,
    field_to_enum: &HashMap<&str, &EnumDef>,
    struct_field_to_enum: &HashMap<&str, &EnumDef>,
    enum_map: &HashMap<&str, &EnumDef>,
    variant_to_enum: &HashMap<&str, &str>,
    type_aliases: &HashMap<&str, &str>,
    bound_vars: &[String],
) -> String {
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    let mut active_field_enum: Option<&EnumDef> = None;

    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();

            // `forall <var> in <col> { <body> }`
            if ident == "forall"
                && let Some((var, col, body, next_i)) = parse_forall(&chars, i)
            {
                let suffix = py_iter_suffix(s, &col, type_aliases);
                let mut nb = bound_vars.to_vec();
                nb.push(var.clone());
                let inner = rewrite_py_system_expr_bound(
                    &body,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    enum_map,
                    variant_to_enum,
                    type_aliases,
                    &nb,
                );
                out.push_str(&format!(
                    "all(({}) for {} in self.{}{})",
                    inner, var, col, suffix
                ));
                active_field_enum = None;
                i = next_i;
                continue;
            }

            // `sum(<var> in <col> [where <pred>] => <body>)`
            if ident == "sum"
                && let Some((var, col, pred, body, next_i)) = parse_sum_binder(&chars, i)
            {
                let suffix = py_iter_suffix(s, &col, type_aliases);
                let mut nb = bound_vars.to_vec();
                nb.push(var.clone());
                let inner_body = rewrite_py_system_expr_bound(
                    &body,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    enum_map,
                    variant_to_enum,
                    type_aliases,
                    &nb,
                );
                if let Some(p) = pred {
                    let inner_pred = rewrite_py_system_expr_bound(
                        &p,
                        s,
                        field_to_enum,
                        struct_field_to_enum,
                        enum_map,
                        variant_to_enum,
                        type_aliases,
                        &nb,
                    );
                    out.push_str(&format!(
                        "sum(({}) for {} in self.{}{} if ({}))",
                        inner_body, var, col, suffix, inner_pred
                    ));
                } else {
                    out.push_str(&format!(
                        "sum(({}) for {} in self.{}{})",
                        inner_body, var, col, suffix
                    ));
                }
                active_field_enum = None;
                i = next_i;
                continue;
            }

            // `count(<var> in <col> where <pred>)`
            if ident == "count"
                && let Some((var, col, pred, next_i)) = parse_count_binder(&chars, i)
            {
                let suffix = py_iter_suffix(s, &col, type_aliases);
                let mut nb = bound_vars.to_vec();
                nb.push(var.clone());
                let inner_pred = rewrite_py_system_expr_bound(
                    &pred,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    enum_map,
                    variant_to_enum,
                    type_aliases,
                    &nb,
                );
                out.push_str(&format!(
                    "sum(1 for {} in self.{}{} if ({}))",
                    var, col, suffix, inner_pred
                ));
                active_field_enum = None;
                i = next_i;
                continue;
            }

            // `<expr> is <Variant>`
            if let Some((lhs_path, last_field, var_name, next_i)) =
                try_parse_is_variant(&ident, &chars, i)
            {
                let lhs_py = if bound_vars.iter().any(|b| b == &ident) {
                    lhs_path
                } else if s.fields.iter().any(|f| f.name == ident) {
                    format!("self.{}", lhs_path)
                } else {
                    lhs_path
                };

                let target_enum = field_to_enum
                    .get(last_field.as_str())
                    .copied()
                    .or_else(|| struct_field_to_enum.get(last_field.as_str()).copied())
                    .or_else(|| {
                        enum_map
                            .values()
                            .find(|e| e.variants.iter().any(|v| v.name == var_name))
                            .copied()
                    });

                if let Some(en) = target_enum {
                    out.push_str(&format!("isinstance({}, {}{})", lhs_py, en.name, var_name));
                    active_field_enum = None;
                    i = next_i;
                    continue;
                }
            }

            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            if prev_is_dot || bound_vars.iter().any(|b| b == &ident) {
                out.push_str(&ident);
                active_field_enum = None;
            } else if s.fields.iter().any(|f| f.name == ident) {
                out.push_str(&format!("self.{}", ident));
                active_field_enum = field_to_enum.get(ident.as_str()).copied();
            } else if let Some(en) = active_field_enum {
                if en
                    .variants
                    .iter()
                    .any(|v| v.name == ident && v.fields.is_empty())
                {
                    out.push_str(&format!("{}{}()", en.name, ident));
                } else if let Some(enum_name) = variant_to_enum.get(ident.as_str()) {
                    out.push_str(&format!("{}{}()", enum_name, ident));
                } else {
                    out.push_str(&ident);
                }
                active_field_enum = None;
            } else if let Some(enum_name) = variant_to_enum.get(ident.as_str()) {
                out.push_str(&format!("{}{}()", enum_name, ident));
            } else {
                out.push_str(&ident);
            }
        } else {
            let c = chars[i];
            if matches!(c, '&' | '|' | '(' | ')' | '{' | '}' | ';' | ',') {
                active_field_enum = None;
            }
            out.push(c);
            i += 1;
        }
    }
    out
}

fn to_py_bool_ops(expr: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '&' && chars[i + 1] == '&' {
            out.push_str("and");
            i += 2;
        } else if i + 1 < chars.len() && chars[i] == '|' && chars[i + 1] == '|' {
            out.push_str("or");
            i += 2;
        } else if chars[i] == '!' && !(i + 1 < chars.len() && chars[i + 1] == '=') {
            out.push_str("not ");
            i += 1;
        } else if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            match ident.as_str() {
                "true" => out.push_str("True"),
                "false" => out.push_str("False"),
                _ => out.push_str(&ident),
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn resolve_py_alias_ty<'a>(ty: &'a str, aliases: &HashMap<&'a str, &'a str>) -> &'a str {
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

fn map_py_type(ty: &str) -> String {
    let ty = ty.trim();
    if ty == "()" {
        return "None".to_string();
    }
    if let Some(lt) = ty.find('<') {
        let base = &ty[..lt];
        let inner = &ty[lt + 1..ty.len() - 1];
        let args: Vec<String> = split_top_level_commas(inner)
            .into_iter()
            .map(map_py_type)
            .collect();
        match base {
            "Vec" => format!("list[{}]", args.join(", ")),
            "Map" => format!("dict[{}]", args.join(", ")),
            "Set" => format!("set[{}]", args.join(", ")),
            "Option" => format!("{} | None", args.join(", ")),
            "Result" => args.join(" | "),
            other => format!("{}[{}]", other, args.join(", ")),
        }
    } else {
        match ty {
            "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64"
            | "i128" | "isize" => "int".to_string(),
            "f32" | "f64" => "float".to_string(),
            "String" => "str".to_string(),
            "bool" => "bool".to_string(),
            other => other.to_string(),
        }
    }
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (idx, c) in s.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(s[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        parts.push(s[start..].trim());
    }
    parts
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (idx, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if idx > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn to_screaming_snake(s: &str) -> String {
    to_snake_case(s).to_uppercase()
}

fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

fn read_ident_at(chars: &[char], i: usize) -> Option<(String, usize)> {
    let i = skip_ws(chars, i);
    if i >= chars.len() || !(chars[i].is_ascii_alphabetic() || chars[i] == '_') {
        return None;
    }
    let start = i;
    let mut end = i;
    while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
        end += 1;
    }
    Some((chars[start..end].iter().collect(), end))
}

fn parse_forall(chars: &[char], i: usize) -> Option<(String, String, String, usize)> {
    let (var, i) = read_ident_at(chars, i)?;
    let (in_kw, i) = read_ident_at(chars, i)?;
    if in_kw != "in" {
        return None;
    }
    let (col, i) = read_ident_at(chars, i)?;
    let i = skip_ws(chars, i);
    if i >= chars.len() || chars[i] != '{' {
        return None;
    }
    let mut depth = 1usize;
    let body_start = i + 1;
    let mut j = body_start;
    while j < chars.len() && depth > 0 {
        if chars[j] == '{' {
            depth += 1;
        } else if chars[j] == '}' {
            depth -= 1;
        }
        j += 1;
    }
    if depth != 0 {
        return None;
    }
    let body: String = chars[body_start..j - 1].iter().collect();
    Some((var, col, body.trim().to_string(), j))
}

fn parse_sum_binder(
    chars: &[char],
    i: usize,
) -> Option<(String, String, Option<String>, String, usize)> {
    let i = skip_ws(chars, i);
    if i >= chars.len() || chars[i] != '(' {
        return None;
    }
    let mut depth = 1usize;
    let inner_start = i + 1;
    let mut j = inner_start;
    while j < chars.len() && depth > 0 {
        if chars[j] == '(' {
            depth += 1;
        } else if chars[j] == ')' {
            depth -= 1;
        }
        j += 1;
    }
    if depth != 0 {
        return None;
    }
    let inner: String = chars[inner_start..j - 1].iter().collect();
    let (head, body) = inner.split_once("=>")?;
    let (col_part, pred) = if let Some((left, right)) = head.split_once(" where ") {
        (left, Some(right.trim().to_string()))
    } else {
        (head, None)
    };
    let head_chars: Vec<char> = col_part.chars().collect();
    let (var, hi) = read_ident_at(&head_chars, 0)?;
    let (in_kw, hi) = read_ident_at(&head_chars, hi)?;
    if in_kw != "in" {
        return None;
    }
    let (col, _) = read_ident_at(&head_chars, hi)?;
    Some((var, col, pred, body.trim().to_string(), j))
}

fn parse_count_binder(chars: &[char], i: usize) -> Option<(String, String, String, usize)> {
    let i = skip_ws(chars, i);
    if i >= chars.len() || chars[i] != '(' {
        return None;
    }
    let mut depth = 1usize;
    let inner_start = i + 1;
    let mut j = inner_start;
    while j < chars.len() && depth > 0 {
        if chars[j] == '(' {
            depth += 1;
        } else if chars[j] == ')' {
            depth -= 1;
        }
        j += 1;
    }
    if depth != 0 {
        return None;
    }
    let inner: String = chars[inner_start..j - 1].iter().collect();
    let (head, body) = inner.split_once("where")?;
    let head_chars: Vec<char> = head.chars().collect();
    let (var, hi) = read_ident_at(&head_chars, 0)?;
    let (in_kw, hi) = read_ident_at(&head_chars, hi)?;
    if in_kw != "in" {
        return None;
    }
    let (col, _) = read_ident_at(&head_chars, hi)?;
    Some((var, col, body.trim().to_string(), j))
}

fn try_parse_is_variant(
    first_ident: &str,
    chars: &[char],
    mut i: usize,
) -> Option<(String, String, String, usize)> {
    let mut path = first_ident.to_string();
    let mut last_field = first_ident.to_string();
    while i < chars.len() && chars[i] == '.' {
        i += 1;
        let fstart = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        if i == fstart {
            return None;
        }
        let seg: String = chars[fstart..i].iter().collect();
        path.push('.');
        path.push_str(&seg);
        last_field = seg;
    }
    let (kw, next_i) = read_ident_at(chars, i)?;
    if kw != "is" {
        return None;
    }
    let (variant, end_i) = read_ident_at(chars, next_i)?;
    Some((path, last_field, variant, end_i))
}
