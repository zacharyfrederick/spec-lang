//! Zero-dependency JSON introspection serializer for `specc inspect`.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fmt::Write;

use crate::ast::*;
use crate::hash::compute_spec_hash;
use crate::loader::{LoadedPackage, canonical_module_key};

pub fn inspect_package_json(pkg: &LoadedPackage) -> String {
    let spec_hash = compute_spec_hash(pkg);

    // Collect reachable items from root and transitively imported modules so
    // `specc inspect` exposes the full active specification graph without
    // pulling in unrelated items from `std::` modules.
    let active = collect_active_module_items(pkg);

    let mut type_aliases: Vec<(Option<&str>, &TypeAliasDef)> = Vec::new();
    let mut type_unions: Vec<(Option<&str>, &TypeUnionDef)> = Vec::new();
    let mut types: Vec<(Option<&str>, &TypeDef)> = Vec::new();
    let mut machines: Vec<(Option<&str>, &EnumDef)> = Vec::new();
    let mut systems: Vec<(Option<&str>, &SystemDef)> = Vec::new();
    let mut invariants: Vec<(Option<&str>, &InvariantDef)> = Vec::new();
    let mut pure_fns: Vec<(Option<&str>, &PureFnDef)> = Vec::new();
    let mut holes: Vec<&HoleDef> = Vec::new();

    for (mod_key, dep) in &pkg.modules {
        let Some(allowed) = active.get(mod_key.as_str()) else {
            continue;
        };
        for item in &dep.items {
            match item {
                Item::TypeAlias(ta) if allowed.contains(ta.name.as_str()) => {
                    type_aliases.push((Some(mod_key.as_str()), ta));
                }
                Item::TypeUnion(tu) if allowed.contains(tu.name.as_str()) => {
                    type_unions.push((Some(mod_key.as_str()), tu));
                }
                Item::Type(t) if allowed.contains(t.name.as_str()) => {
                    types.push((Some(mod_key.as_str()), t));
                }
                Item::Enum(e) if allowed.contains(e.name.as_str()) => {
                    machines.push((Some(mod_key.as_str()), e));
                }
                Item::System(s) if allowed.contains(s.name.as_str()) => {
                    systems.push((Some(mod_key.as_str()), s));
                }
                Item::Invariant(inv) if allowed.contains(inv.target.as_str()) => {
                    invariants.push((Some(mod_key.as_str()), inv));
                }
                Item::PureFn(f) if allowed.contains(f.name.as_str()) => {
                    pure_fns.push((Some(mod_key.as_str()), f));
                }
                _ => {}
            }
        }
    }

    for item in &pkg.root.items {
        match item {
            Item::TypeAlias(ta) => type_aliases.push((None, ta)),
            Item::TypeUnion(tu) => type_unions.push((None, tu)),
            Item::Type(t) => types.push((None, t)),
            Item::Enum(e) => machines.push((None, e)),
            Item::System(s) => systems.push((None, s)),
            Item::Invariant(inv) => invariants.push((None, inv)),
            Item::PureFn(f) => pure_fns.push((None, f)),
            Item::Hole(h) => holes.push(h),
            Item::Use(_) => {}
        }
    }

    let mut out = String::new();
    writeln!(out, "{{").unwrap();
    writeln!(out, "  \"spec_hash\": {},", json_str(&spec_hash)).unwrap();

    // type_aliases
    write_array(
        &mut out,
        2,
        "type_aliases",
        &type_aliases,
        true,
        |out, (m, ta)| {
            writeln!(out, "    {{").unwrap();
            writeln!(out, "      \"name\": {},", json_str(&ta.name)).unwrap();
            writeln!(out, "      \"target\": {},", json_str(&ta.target)).unwrap();
            writeln!(out, "      \"module\": {}", json_opt_str(*m)).unwrap();
            write!(out, "    }}").unwrap();
        },
    );

    // type_unions
    write_array(
        &mut out,
        2,
        "type_unions",
        &type_unions,
        true,
        |out, (m, tu)| {
            writeln!(out, "    {{").unwrap();
            writeln!(out, "      \"name\": {},", json_str(&tu.name)).unwrap();
            writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();
            let variant_names: Vec<String> = tu.variants.iter().map(|v| v.name.clone()).collect();
            if tu.has_wire_codec() {
                write_str_list(out, 6, "variants", &variant_names, true);
                if let Some(wc) = tu.wire_case {
                    writeln!(out, "      \"wire_case\": {},", json_str(wc.as_str())).unwrap();
                }
                writeln!(out, "      \"wire\": {{").unwrap();
                for (idx, v) in tu.variants.iter().enumerate() {
                    let comma = if idx + 1 < tu.variants.len() { "," } else { "" };
                    writeln!(
                        out,
                        "        {}: {}{}",
                        json_str(&v.name),
                        json_str(&tu.resolved_wire_name(v)),
                        comma
                    )
                    .unwrap();
                }
                writeln!(out, "      }}").unwrap();
            } else {
                write_str_list(out, 6, "variants", &variant_names, false);
            }
            write!(out, "    }}").unwrap();
        },
    );

    // types
    write_array(&mut out, 2, "types", &types, true, |out, (m, t)| {
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"name\": {},", json_str(&t.name)).unwrap();
        writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();
        write_fields_array(out, 6, "fields", &t.fields, false);
        write!(out, "    }}").unwrap();
    });

    // machines
    write_array(&mut out, 2, "machines", &machines, true, |out, (m, e)| {
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"name\": {},", json_str(&e.name)).unwrap();
        write!(out, "      \"type_params\": [").unwrap();
        for (i, tp) in e.type_params.iter().enumerate() {
            if i > 0 {
                write!(out, ", ").unwrap();
            }
            write!(out, "{}", json_str(tp)).unwrap();
        }
        writeln!(out, "],").unwrap();
        writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();

        write_array(out, 6, "states", &e.variants, true, |out, v| {
            writeln!(out, "        {{").unwrap();
            writeln!(out, "          \"name\": {},", json_str(&v.name)).unwrap();
            writeln!(out, "          \"terminal\": {},", v.terminal).unwrap();
            write_fields_array(out, 10, "fields", &v.fields, false);
            write!(out, "        }}").unwrap();
        });

        let transitions: Vec<(&str, &Transition)> = e
            .variants
            .iter()
            .flat_map(|v| v.transitions.iter().map(move |t| (v.name.as_str(), t)))
            .collect();
        write_array(
            out,
            6,
            "transitions",
            &transitions,
            false,
            |out, (from, t)| {
                writeln!(out, "        {{").unwrap();
                writeln!(out, "          \"from\": {},", json_str(from)).unwrap();
                writeln!(out, "          \"event\": {},", json_str(&t.event)).unwrap();
                writeln!(out, "          \"to\": {},", json_str(&t.target)).unwrap();
                if t.is_computed() {
                    writeln!(
                        out,
                        "          \"guard\": {},",
                        json_opt_str(t.guard.as_deref())
                    )
                    .unwrap();
                    let param_fields: Vec<Field> = t
                        .event_params
                        .iter()
                        .map(|p| Field {
                            name: p.name.clone(),
                            ty: p.ty.clone(),
                        })
                        .collect();
                    write_fields_array(out, 10, "event_params", &param_fields, true);
                    write_array(
                        out,
                        10,
                        "field_updates",
                        &t.field_updates,
                        true,
                        |out, u| {
                            writeln!(out, "            {{").unwrap();
                            writeln!(out, "              \"field\": {},", json_str(&u.field))
                                .unwrap();
                            writeln!(out, "              \"expr\": {}", json_str(&u.expr)).unwrap();
                            write!(out, "            }}").unwrap();
                        },
                    );
                    writeln!(out, "          \"spread_prev\": {}", t.spread_prev).unwrap();
                } else {
                    writeln!(
                        out,
                        "          \"guard\": {}",
                        json_opt_str(t.guard.as_deref())
                    )
                    .unwrap();
                }
                write!(out, "        }}").unwrap();
            },
        );

        write!(out, "    }}").unwrap();
    });

    // systems
    write_array(&mut out, 2, "systems", &systems, true, |out, (m, s)| {
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"name\": {},", json_str(&s.name)).unwrap();
        writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();

        write_array(out, 6, "fields", &s.fields, true, |out, f| {
            writeln!(out, "        {{").unwrap();
            writeln!(out, "          \"name\": {},", json_str(&f.name)).unwrap();
            writeln!(out, "          \"ty\": {},", json_str(&f.ty)).unwrap();
            writeln!(
                out,
                "          \"initial\": {}",
                json_opt_str(f.initial.as_deref())
            )
            .unwrap();
            write!(out, "        }}").unwrap();
        });

        write_array(out, 6, "atomics", &s.atomics, false, |out, a| {
            writeln!(out, "        {{").unwrap();
            writeln!(out, "          \"name\": {},", json_str(&a.name)).unwrap();
            if !a.params.is_empty() {
                let param_fields: Vec<Field> = a
                    .params
                    .iter()
                    .map(|p| Field {
                        name: p.name.clone(),
                        ty: p.ty.clone(),
                    })
                    .collect();
                write_fields_array(out, 10, "params", &param_fields, true);
            }
            let req_strs: Vec<String> = a.requires.iter().map(|r| r.expr.clone()).collect();
            write_str_list(out, 10, "requires", &req_strs, true);
            write_array(out, 10, "steps", &a.steps, false, |out, st| {
                writeln!(out, "            {{").unwrap();
                writeln!(out, "              \"field\": {},", json_str(&st.field)).unwrap();
                writeln!(out, "              \"from\": {},", json_str(&st.from)).unwrap();
                writeln!(out, "              \"to\": {},", json_str(&st.to)).unwrap();
                if st.event_args.is_empty() {
                    writeln!(out, "              \"event\": {}", json_str(&st.event)).unwrap();
                } else {
                    writeln!(out, "              \"event\": {},", json_str(&st.event)).unwrap();
                    write_str_list(out, 14, "event_args", &st.event_args, false);
                }
                write!(out, "            }}").unwrap();
            });
            write!(out, "        }}").unwrap();
        });

        write!(out, "    }}").unwrap();
    });

    // invariants
    write_array(
        &mut out,
        2,
        "invariants",
        &invariants,
        true,
        |out, (m, inv)| {
            writeln!(out, "    {{").unwrap();
            writeln!(out, "      \"target\": {},", json_str(&inv.target)).unwrap();
            writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();
            write_array(out, 6, "clauses", &inv.clauses, false, |out, c| {
                writeln!(out, "        {{").unwrap();
                match c {
                    InvariantClause::State { state, exprs, .. } => {
                        writeln!(out, "          \"kind\": \"state\",").unwrap();
                        writeln!(out, "          \"state\": {},", json_str(state)).unwrap();
                        write_str_list(out, 10, "exprs", exprs, false);
                    }
                    InvariantClause::Transition {
                        from,
                        to,
                        event,
                        exprs,
                        ..
                    } => {
                        writeln!(out, "          \"kind\": \"transition\",").unwrap();
                        writeln!(out, "          \"from\": {},", json_str(from)).unwrap();
                        writeln!(out, "          \"to\": {},", json_str(to)).unwrap();
                        writeln!(
                            out,
                            "          \"event\": {},",
                            json_opt_str(event.as_deref())
                        )
                        .unwrap();
                        write_str_list(out, 10, "exprs", exprs, false);
                    }
                    InvariantClause::Global { expr, .. } => {
                        writeln!(out, "          \"kind\": \"global\",").unwrap();
                        writeln!(out, "          \"expr\": {}", json_str(expr)).unwrap();
                    }
                }
                write!(out, "        }}").unwrap();
            });
            write!(out, "    }}").unwrap();
        },
    );

    // pure_fns
    write_array(&mut out, 2, "pure_fns", &pure_fns, true, |out, (m, f)| {
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"name\": {},", json_str(&f.name)).unwrap();
        writeln!(out, "      \"module\": {},", json_opt_str(*m)).unwrap();
        write_fields_array(out, 6, "params", &f.params, true);
        writeln!(out, "      \"ret_ty\": {},", json_str(&f.ret_ty)).unwrap();
        writeln!(out, "      \"body\": {}", json_str(&f.body)).unwrap();
        write!(out, "    }}").unwrap();
    });

    // holes
    write_array(&mut out, 2, "holes", &holes, false, |out, h| {
        let kind = match h.kind {
            HoleKind::PureFn => "fn",
            HoleKind::Effect => "effect",
        };
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"kind\": {},", json_str(kind)).unwrap();
        writeln!(out, "      \"is_async\": {},", h.is_async).unwrap();
        writeln!(out, "      \"name\": {},", json_str(&h.name)).unwrap();
        write_fields_array(out, 6, "params", &h.params, true);
        writeln!(
            out,
            "      \"ret_ty\": {}",
            json_opt_str(h.ret_ty.as_deref())
        )
        .unwrap();
        write!(out, "    }}").unwrap();
    });

    writeln!(out, "}}").unwrap();
    out
}

fn collect_active_module_items(pkg: &LoadedPackage) -> BTreeMap<&str, HashSet<&str>> {
    let mut active: BTreeMap<&str, HashSet<&str>> = BTreeMap::new();
    let mut queue: VecDeque<(&str, &str)> = VecDeque::new();

    for item in &pkg.root.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            if let Some((mod_key, _)) = pkg.modules.get_key_value(&key) {
                for name in &u.items {
                    if let Some(target_name) =
                        find_declared_name(pkg.modules.get(mod_key).unwrap(), name)
                        && active
                            .entry(mod_key.as_str())
                            .or_default()
                            .insert(target_name)
                    {
                        queue.push_back((mod_key.as_str(), target_name));
                    }
                }
            }
        }
    }

    while let Some((mod_key, item_name)) = queue.pop_front() {
        let Some(dep) = pkg.modules.get(mod_key) else {
            continue;
        };

        // Collect type identifiers referenced by this active item so nested types/enums
        // from the same module or its `use` imports are also included.
        let mut referenced_idents = Vec::new();
        for it in &dep.items {
            match it {
                Item::TypeAlias(ta) if ta.name == item_name => {
                    collect_type_idents(&ta.target, &mut referenced_idents);
                }
                Item::Type(t) if t.name == item_name => {
                    for f in &t.fields {
                        collect_type_idents(&f.ty, &mut referenced_idents);
                    }
                }
                Item::Enum(e) if e.name == item_name => {
                    for v in &e.variants {
                        for f in &v.fields {
                            collect_type_idents(&f.ty, &mut referenced_idents);
                        }
                        for t in &v.transitions {
                            for p in &t.event_params {
                                collect_type_idents(&p.ty, &mut referenced_idents);
                            }
                        }
                    }
                }
                Item::System(s) if s.name == item_name => {
                    for f in &s.fields {
                        collect_type_idents(&f.ty, &mut referenced_idents);
                    }
                    for a in &s.atomics {
                        for p in &a.params {
                            collect_type_idents(&p.ty, &mut referenced_idents);
                        }
                    }
                }
                Item::PureFn(f) if f.name == item_name => {
                    for p in &f.params {
                        collect_type_idents(&p.ty, &mut referenced_idents);
                    }
                    collect_type_idents(&f.ret_ty, &mut referenced_idents);
                }
                _ => {}
            }
        }

        for ident in referenced_idents {
            if let Some(local_name) = find_declared_name(dep, &ident) {
                if active.entry(mod_key).or_default().insert(local_name) {
                    queue.push_back((mod_key, local_name));
                }
                continue;
            }
            for it in &dep.items {
                if let Item::Use(u) = it
                    && u.items.iter().any(|n| n == &ident)
                {
                    let sub_key = canonical_module_key(&u.module_path);
                    if let Some((sub_mod_key, sub_dep)) = pkg.modules.get_key_value(&sub_key)
                        && let Some(sub_name) = find_declared_name(sub_dep, &ident)
                        && active
                            .entry(sub_mod_key.as_str())
                            .or_default()
                            .insert(sub_name)
                    {
                        queue.push_back((sub_mod_key.as_str(), sub_name));
                    }
                }
            }
        }
    }

    active
}

fn find_declared_name<'a>(file: &'a SpecFile, name: &str) -> Option<&'a str> {
    for item in &file.items {
        match item {
            Item::TypeAlias(ta) if ta.name == name => return Some(ta.name.as_str()),
            Item::TypeUnion(tu) if tu.name == name => return Some(tu.name.as_str()),
            Item::Type(t) if t.name == name => return Some(t.name.as_str()),
            Item::Enum(e) if e.name == name => return Some(e.name.as_str()),
            Item::System(s) if s.name == name => return Some(s.name.as_str()),
            Item::PureFn(f) if f.name == name => return Some(f.name.as_str()),
            _ => {}
        }
    }
    None
}

fn collect_type_idents(ty: &str, out: &mut Vec<String>) {
    let chars: Vec<char> = ty.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            i += 1;
        }
    }
}

fn write_array<T>(
    out: &mut String,
    indent: usize,
    key: &str,
    items: &[T],
    trailing_comma: bool,
    mut render: impl FnMut(&mut String, &T),
) {
    let pad = " ".repeat(indent);
    let comma = if trailing_comma { "," } else { "" };
    if items.is_empty() {
        writeln!(out, "{pad}\"{key}\": []{comma}").unwrap();
        return;
    }
    writeln!(out, "{pad}\"{key}\": [").unwrap();
    for (idx, item) in items.iter().enumerate() {
        render(out, item);
        if idx + 1 < items.len() {
            writeln!(out, ",").unwrap();
        } else {
            writeln!(out).unwrap();
        }
    }
    writeln!(out, "{pad}]{comma}").unwrap();
}

fn write_fields_array(
    out: &mut String,
    indent: usize,
    key: &str,
    fields: &[Field],
    trailing_comma: bool,
) {
    let item_pad = " ".repeat(indent + 2);
    let inner_pad = " ".repeat(indent + 4);
    write_array(out, indent, key, fields, trailing_comma, |out, f| {
        writeln!(out, "{item_pad}{{").unwrap();
        writeln!(out, "{inner_pad}\"name\": {},", json_str(&f.name)).unwrap();
        writeln!(out, "{inner_pad}\"ty\": {}", json_str(&f.ty)).unwrap();
        write!(out, "{item_pad}}}").unwrap();
    });
}

fn write_str_list(
    out: &mut String,
    indent: usize,
    key: &str,
    vals: &[String],
    trailing_comma: bool,
) {
    let pad = " ".repeat(indent);
    let comma = if trailing_comma { "," } else { "" };
    write!(out, "{pad}\"{key}\": [").unwrap();
    for (idx, v) in vals.iter().enumerate() {
        if idx > 0 {
            write!(out, ", ").unwrap();
        }
        write!(out, "{}", json_str(v)).unwrap();
    }
    writeln!(out, "]{comma}").unwrap();
}

fn json_opt_str(s: Option<&str>) -> String {
    match s {
        Some(v) => json_str(v),
        None => "null".to_string(),
    }
}

pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                write!(out, "\\u{:04x}", c as u32).unwrap();
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
