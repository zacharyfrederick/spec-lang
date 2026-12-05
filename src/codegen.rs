use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use crate::ast::*;
use crate::hash::{compute_spec_hash, stamp_generated};
use crate::loader::{LoadedPackage, canonical_module_key, rust_mod_ident};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodegenOptions {
    pub serde: bool,
}

pub fn generate_rust_package(pkg: &LoadedPackage) -> String {
    generate_rust_package_with_options(pkg, CodegenOptions::default())
}

pub fn generate_rust_package_with_options(pkg: &LoadedPackage, opts: CodegenOptions) -> String {
    let spec_hash = compute_spec_hash(pkg);
    let mut out = String::new();
    writeln!(out, "#![allow(dead_code, unused_variables, clippy::all)]").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "pub const SPEC_HASH: &str = \"{}\";", spec_hash).unwrap();
    writeln!(out).unwrap();

    let needs_btree_map = uses_type(&pkg.root, "Map");
    let needs_btree_set = uses_type(&pkg.root, "Set");
    if needs_btree_map {
        writeln!(out, "use std::collections::BTreeMap;").unwrap();
    }
    if needs_btree_set {
        writeln!(out, "use std::collections::BTreeSet;").unwrap();
    }
    if needs_btree_map || needs_btree_set {
        writeln!(out).unwrap();
    }

    let err_derive = if opts.serde {
        "#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]"
    } else {
        "#[derive(Debug, Clone, PartialEq, Eq)]"
    };
    let meta_derive = if opts.serde {
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]"
    } else {
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]"
    };

    writeln!(
        out,
        "{err_derive}\npub enum TransitionError {{\n    InvalidTransition {{\n        from: &'static str,\n        event: &'static str,\n        to: &'static str,\n    }},\n    GuardFailed(&'static str),\n    InvariantViolation(&'static str),\n}}\n"
    )
    .unwrap();

    writeln!(
        out,
        "impl std::fmt::Display for TransitionError {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        match self {{\n            Self::InvalidTransition {{ from, event, to }} => {{\n                write!(f, \"invalid transition: {{}} --{{}}--> {{}}\", from, event, to)\n            }}\n            Self::GuardFailed(guard) => write!(f, \"guard failed: {{}}\", guard),\n            Self::InvariantViolation(inv) => write!(f, \"invariant violation: {{}}\", inv),\n        }}\n    }}\n}}\n\nimpl std::error::Error for TransitionError {{}}\n"
    )
    .unwrap();

    writeln!(
        out,
        "{meta_derive}\npub struct StateMeta {{\n    pub name: &'static str,\n    pub terminal: bool,\n}}\n\n{meta_derive}\npub struct TransitionMeta {{\n    pub from: &'static str,\n    pub event: &'static str,\n    pub to: &'static str,\n    pub guard: Option<&'static str>,\n}}\n\n{meta_derive}\npub struct MachineMeta {{\n    pub name: &'static str,\n    pub states: &'static [StateMeta],\n    pub transitions: &'static [TransitionMeta],\n}}\n\n{meta_derive}\npub struct TransitionRecord {{\n    pub machine: &'static str,\n    pub from: &'static str,\n    pub event: &'static str,\n    pub to: &'static str,\n    pub spec_hash: &'static str,\n}}\n"
    )
    .unwrap();

    if uses_sum_invariant(pkg) {
        writeln!(
            out,
            "fn __spec_sum<T: std::iter::Sum<T>>(iter: impl Iterator<Item = T>) -> T {{\n    iter.sum()\n}}\n"
        )
        .unwrap();
    }

    // Emit imported modules as inline Rust submodules
    for (mod_key, dep) in &pkg.modules {
        let mod_ident = rust_mod_ident(mod_key);
        writeln!(out, "pub mod {} {{", mod_ident).unwrap();
        let has_enums = dep.items.iter().any(|it| matches!(it, Item::Enum(_)));
        let has_systems = dep.items.iter().any(|it| matches!(it, Item::System(_)));
        if has_enums {
            writeln!(
                out,
                "    use super::{{MachineMeta, SPEC_HASH, StateMeta, TransitionError, TransitionMeta, TransitionRecord}};"
            )
            .unwrap();
        } else if has_systems {
            writeln!(out, "    use super::TransitionError;").unwrap();
        }
        if file_uses_sum_invariant(dep) {
            writeln!(out, "    use super::__spec_sum;").unwrap();
        }
        if uses_type(dep, "Map") {
            writeln!(out, "    use std::collections::BTreeMap;").unwrap();
        }
        if uses_type(dep, "Set") {
            writeln!(out, "    use std::collections::BTreeSet;").unwrap();
        }
        // Re-export transitive `use` imports inside this submodule
        for item in &dep.items {
            if let Item::Use(u) = item {
                let dep_key = canonical_module_key(&u.module_path);
                let dep_ident = rust_mod_ident(&dep_key);
                let target_mod = pkg.modules.get(&dep_key);
                let mut reexports = Vec::new();
                for name in &u.items {
                    reexports.push(name.clone());
                    if let Some(d) = target_mod {
                        let is_enum = d
                            .items
                            .iter()
                            .any(|it| matches!(it, Item::Enum(e) if &e.name == name));
                        if is_enum {
                            reexports.push(format!("{}Event", name));
                        }
                    }
                }
                writeln!(
                    out,
                    "    pub use super::{}::{{{}}};",
                    dep_ident,
                    reexports.join(", ")
                )
                .unwrap();
            }
        }
        writeln!(out).unwrap();

        let mut mod_body = String::new();
        emit_file_items(&mut mod_body, dep, &pkg.modules, false, opts);
        for line in mod_body.lines() {
            if line.is_empty() {
                writeln!(out).unwrap();
            } else {
                writeln!(out, "    {}", line).unwrap();
            }
        }
        writeln!(out, "}}\n").unwrap();
    }

    // Re-export root `use` imports (automatically including `<Enum>Event` for imported enums)
    let mut had_reexport = false;
    for item in &pkg.root.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            let mod_ident = rust_mod_ident(&key);
            let dep = pkg.modules.get(&key);
            let mut reexports = Vec::new();
            for name in &u.items {
                reexports.push(name.clone());
                if let Some(d) = dep {
                    let is_enum = d
                        .items
                        .iter()
                        .any(|it| matches!(it, Item::Enum(e) if &e.name == name));
                    if is_enum {
                        reexports.push(format!("{}Event", name));
                    }
                }
            }
            writeln!(out, "pub use {}::{{{}}};", mod_ident, reexports.join(", ")).unwrap();
            had_reexport = true;
        }
    }
    if had_reexport {
        writeln!(out).unwrap();
    }

    emit_file_items(&mut out, &pkg.root, &pkg.modules, true, opts);
    stamp_generated(
        "//",
        "@generated by specc (spec-lang v1) — do not edit manually.",
        &spec_hash,
        &out,
    )
}

pub fn generate_rust(file: &SpecFile) -> String {
    generate_rust_with_options(file, CodegenOptions::default())
}

pub fn generate_rust_with_options(file: &SpecFile, opts: CodegenOptions) -> String {
    let pkg = LoadedPackage {
        root: file.clone(),
        root_source: String::new(),
        modules: BTreeMap::new(),
        module_sources: BTreeMap::new(),
    };
    generate_rust_package_with_options(&pkg, opts)
}

/// Generates a starter `holes.rs` file implementing `gen_spec::Holes` with `todo!()` bodies.
pub fn generate_holes_scaffold(pkg: &LoadedPackage, gen_mod: &str) -> String {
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

    writeln!(out, "// Starter implementation of `{}::Holes`.", gen_mod).unwrap();
    writeln!(out, "// Fill in each `todo!()` body; do not edit `{}.rs`.", gen_mod).unwrap();
    writeln!(out).unwrap();
    if holes.is_empty() {
        writeln!(out, "// No `implement;` holes declared in the spec.").unwrap();
        return out;
    }

    writeln!(out, "use crate::{}::Holes;", gen_mod).unwrap();
    if uses_type(&pkg.root, "Map") {
        writeln!(out, "use std::collections::BTreeMap;").unwrap();
    }
    if uses_type(&pkg.root, "Set") {
        writeln!(out, "use std::collections::BTreeSet;").unwrap();
    }
    writeln!(out).unwrap();
    writeln!(out, "pub struct AppHoles;").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "impl Holes for AppHoles {{").unwrap();
    for h in &holes {
        let sig = format_rust_hole_sig(h, false);
        writeln!(out, "    {} {{", sig).unwrap();
        writeln!(out, "        todo!(\"implement {}\")", h.name).unwrap();
        writeln!(out, "    }}",).unwrap();
    }
    writeln!(out, "}}").unwrap();
    out
}

fn emit_file_items(
    out: &mut String,
    file: &SpecFile,
    modules: &BTreeMap<String, SpecFile>,
    emit_tests: bool,
    opts: CodegenOptions,
) {
    let mut invariants_by_target: HashMap<&str, Vec<&InvariantClause>> = HashMap::new();
    let mut enum_map: HashMap<&str, &EnumDef> = HashMap::new();
    let mut type_aliases: HashMap<&str, &str> = HashMap::new();

    // Include imported enums and type aliases in scope for `system` constructors and invariants
    for item in &file.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            if let Some(dep) = modules.get(&key) {
                for name in &u.items {
                    for dep_item in &dep.items {
                        match dep_item {
                            Item::Enum(e) if &e.name == name => {
                                enum_map.insert(e.name.as_str(), e);
                            }
                            Item::TypeAlias(ta) if &ta.name == name => {
                                type_aliases.insert(ta.name.as_str(), ta.target.as_str());
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    for item in &file.items {
        match item {
            Item::Invariant(inv) => {
                let entry = invariants_by_target.entry(inv.target.as_str()).or_default();
                for clause in &inv.clauses {
                    entry.push(clause);
                }
            }
            Item::Enum(e) => {
                enum_map.insert(e.name.as_str(), e);
            }
            Item::TypeAlias(ta) => {
                type_aliases.insert(ta.name.as_str(), ta.target.as_str());
            }
            _ => {}
        }
    }

    // 0. Emit `type Name = Target;` type aliases
    let mut local_type_aliases = 0usize;
    for item in &file.items {
        if let Item::TypeAlias(ta) = item {
            writeln!(out, "pub type {} = {};", ta.name, map_rust_type(&ta.target)).unwrap();
            local_type_aliases += 1;
        }
    }
    if local_type_aliases > 0 {
        writeln!(out).unwrap();
    }

    // 1. Emit `type` definitions
    let mut type_map: HashMap<&str, &TypeDef> = HashMap::new();
    let mut local_types = 0usize;
    for item in &file.items {
        if let Item::Type(t) = item {
            type_map.insert(t.name.as_str(), t);
            emit_type(out, t, opts);
            local_types += 1;
        }
    }
    for item in &file.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            if let Some(dep) = modules.get(&key) {
                for name in &u.items {
                    for dep_item in &dep.items {
                        if let Item::Type(t) = dep_item {
                            if &t.name == name {
                                type_map.insert(t.name.as_str(), t);
                            }
                        }
                    }
                }
            }
        }
    }

    // 1.5. Emit pure single-expression `fn` helpers (usable in guards, invariants, and app code)
    let mut local_pure_fns = 0usize;
    for item in &file.items {
        if let Item::PureFn(f) = item {
            emit_pure_fn(out, f);
            local_pure_fns += 1;
        }
    }

    // 2. Emit `enum` state machines
    let mut local_enums = Vec::new();
    for item in &file.items {
        if let Item::Enum(e) = item {
            local_enums.push(e);
            let clauses = invariants_by_target
                .get(e.name.as_str())
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            emit_enum(out, e, clauses, opts);
        }
    }

    // Also collect all enums from imported modules (with module prefix if not directly in scope)
    let mut all_enums: HashMap<&str, (&EnumDef, Option<String>)> = enum_map
        .iter()
        .map(|(&k, &v)| (k, (v, None)))
        .collect();
    for (mod_key, dep) in modules {
        let mod_ident = rust_mod_ident(mod_key);
        for dep_item in &dep.items {
            if let Item::Enum(e) = dep_item {
                all_enums
                    .entry(e.name.as_str())
                    .or_insert((e, Some(mod_ident.clone())));
            }
        }
    }

    // 3. Emit `system` structs + constructors + invariant checks
    let mut system_count = 0;
    for item in &file.items {
        if let Item::System(s) = item {
            system_count += 1;
            let clauses = invariants_by_target
                .get(s.name.as_str())
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            emit_system(
                out,
                s,
                clauses,
                &enum_map,
                &all_enums,
                &type_map,
                &type_aliases,
                opts,
            );
        }
    }

    // 4. Emit `Holes` trait for `fn ... implement;` and `effect ... implement;`
    let holes: Vec<&HoleDef> = file
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Hole(h) => Some(h),
            _ => None,
        })
        .collect();
    if !holes.is_empty() {
        emit_holes_trait(out, &holes);
    }

    // 5. Emit generated smoke test
    if emit_tests {
        let machine_count = if !local_enums.is_empty() {
            local_enums.len()
        } else {
            enum_map.len().max(system_count)
        };
        let item_count = if machine_count > 0 {
            machine_count
        } else {
            local_type_aliases + local_types + local_pure_fns
        };
        emit_generated_tests(out, item_count);
    }
}

fn emit_pure_fn(out: &mut String, f: &PureFnDef) {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, map_rust_type(&p.ty)))
        .collect();
    writeln!(
        out,
        "pub fn {}({}) -> {} {{",
        f.name,
        params.join(", "),
        map_rust_type(&f.ret_ty)
    )
    .unwrap();
    writeln!(out, "    {}", f.body).unwrap();
    writeln!(out, "}}\n").unwrap();
}

fn emit_type(out: &mut String, t: &TypeDef, opts: CodegenOptions) {
    if opts.serde {
        writeln!(out, "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]").unwrap();
    } else {
        writeln!(out, "#[derive(Debug, Clone, PartialEq)]").unwrap();
    }
    writeln!(out, "pub struct {} {{", t.name).unwrap();
    for f in &t.fields {
        writeln!(out, "    pub {}: {},", f.name, map_rust_type(&f.ty)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();
}

fn emit_machine_meta_literal(out: &mut String, e: &EnumDef, indent: &str) {
    writeln!(out, "MachineMeta {{").unwrap();
    writeln!(out, "{indent}    name: \"{}\",", escape_rust_str(&e.name)).unwrap();
    writeln!(out, "{indent}    states: &[").unwrap();
    for v in &e.variants {
        writeln!(
            out,
            "{indent}        StateMeta {{ name: \"{}\", terminal: {} }},",
            escape_rust_str(&v.name),
            v.terminal
        )
        .unwrap();
    }
    writeln!(out, "{indent}    ],").unwrap();
    writeln!(out, "{indent}    transitions: &[").unwrap();
    for v in &e.variants {
        for t in &v.transitions {
            let guard_str = match &t.guard {
                Some(g) => format!("Some(\"{}\")", escape_rust_str(g)),
                None => "None".to_string(),
            };
            writeln!(
                out,
                "{indent}        TransitionMeta {{ from: \"{}\", event: \"{}\", to: \"{}\", guard: {} }},",
                escape_rust_str(&v.name),
                escape_rust_str(&t.event),
                escape_rust_str(&t.target),
                guard_str
            )
            .unwrap();
        }
    }
    writeln!(out, "{indent}    ],").unwrap();
    write!(out, "{indent}}}").unwrap();
}

fn emit_enum(out: &mut String, e: &EnumDef, invariants: &[&InvariantClause], opts: CodegenOptions) {
    let generics = if e.type_params.is_empty() {
        String::new()
    } else {
        format!("<{}>", e.type_params.join(", "))
    };

    if opts.serde {
        writeln!(out, "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]").unwrap();
    } else {
        writeln!(out, "#[derive(Debug, Clone, PartialEq)]").unwrap();
    }
    writeln!(out, "pub enum {}{} {{", e.name, generics).unwrap();
    for v in &e.variants {
        if v.fields.is_empty() {
            writeln!(out, "    {},", v.name).unwrap();
        } else {
            writeln!(out, "    {} {{", v.name).unwrap();
            for f in &v.fields {
                writeln!(out, "        {}: {},", f.name, map_rust_type(&f.ty)).unwrap();
            }
            writeln!(out, "    }},").unwrap();
        }
    }
    writeln!(out, "}}\n").unwrap();

    let mut events = BTreeSet::new();
    for v in &e.variants {
        for t in &v.transitions {
            events.insert(t.event.clone());
        }
    }

    let event_enum = format!("{}Event", e.name);
    if opts.serde {
        writeln!(
            out,
            "#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]"
        )
        .unwrap();
    } else {
        writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]").unwrap();
    }
    writeln!(out, "pub enum {} {{", event_enum).unwrap();
    for ev in &events {
        writeln!(out, "    {},", ev).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "impl {} {{", event_enum).unwrap();
    writeln!(out, "    pub fn name(self) -> &'static str {{").unwrap();
    writeln!(out, "        match self {{").unwrap();
    for ev in &events {
        writeln!(out, "            Self::{} => \"{}\",", ev, ev).unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}\n").unwrap();

    let generic_meta_const = if e.type_params.is_empty() {
        None
    } else {
        let cname = format!("__META_{}", e.name.to_uppercase());
        write!(out, "const {}: MachineMeta = ", cname).unwrap();
        emit_machine_meta_literal(out, e, "");
        writeln!(out, ";\n").unwrap();
        Some(cname)
    };

    writeln!(out, "impl{} {}{} {{", generics, e.name, generics).unwrap();

    if let Some(cname) = &generic_meta_const {
        writeln!(out, "    pub const META: MachineMeta = {};\n", cname).unwrap();
        writeln!(out, "    pub fn meta() -> &'static MachineMeta {{").unwrap();
        writeln!(out, "        &{}", cname).unwrap();
        writeln!(out, "    }}\n").unwrap();
    } else {
        write!(out, "    pub const META: MachineMeta = ").unwrap();
        emit_machine_meta_literal(out, e, "    ");
        writeln!(out, ";\n").unwrap();
        writeln!(out, "    pub fn meta() -> &'static MachineMeta {{").unwrap();
        writeln!(out, "        &Self::META").unwrap();
        writeln!(out, "    }}\n").unwrap();
    }

    writeln!(out, "    pub fn state_name(&self) -> &'static str {{").unwrap();
    writeln!(out, "        match self {{").unwrap();
    for v in &e.variants {
        if v.fields.is_empty() {
            writeln!(out, "            Self::{} => \"{}\",", v.name, v.name).unwrap();
        } else {
            writeln!(out, "            Self::{} {{ .. }} => \"{}\",", v.name, v.name).unwrap();
        }
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(out, "    pub fn is_terminal(&self) -> bool {{").unwrap();
    let terminals: Vec<&str> = e
        .variants
        .iter()
        .filter(|v| v.terminal)
        .map(|v| v.name.as_str())
        .collect();
    if terminals.is_empty() {
        writeln!(out, "        false").unwrap();
    } else {
        writeln!(out, "        match self {{").unwrap();
        for tname in &terminals {
            let v = e.variants.iter().find(|v| v.name == *tname).unwrap();
            if v.fields.is_empty() {
                writeln!(out, "            Self::{} => true,", tname).unwrap();
            } else {
                writeln!(out, "            Self::{} {{ .. }} => true,", tname).unwrap();
            }
        }
        writeln!(out, "            _ => false,").unwrap();
        writeln!(out, "        }}").unwrap();
    }
    writeln!(out, "    }}\n").unwrap();

    let mut grouped: BTreeMap<(String, String, String), Vec<Option<String>>> = BTreeMap::new();
    for v in &e.variants {
        for t in &v.transitions {
            grouped
                .entry((v.name.clone(), t.event.clone(), t.target.clone()))
                .or_default()
                .push(t.guard.clone());
        }
    }

    writeln!(
        out,
        "    pub fn transition(self, event: {}, next: Self) -> Result<Self, TransitionError> {{",
        event_enum
    )
    .unwrap();
    writeln!(out, "        let from_name = self.state_name();").unwrap();
    writeln!(out, "        let to_name = next.state_name();").unwrap();
    writeln!(out, "        match (&self, event, &next) {{").unwrap();

    for ((from_name, ev_name, to_name), guards) in grouped {
        let from_var = e.variants.iter().find(|x| x.name == from_name).unwrap();
        let to_var = e.variants.iter().find(|x| x.name == to_name).unwrap();

        let prev_pat = variant_bind_pattern(&from_var.name, &from_var.fields, "__prev_");
        let next_pat = variant_bind_pattern(&to_var.name, &to_var.fields, "__next_");

        writeln!(
            out,
            "            ({}, {}::{}, {}) => {{",
            prev_pat, event_enum, ev_name, next_pat
        )
        .unwrap();

        if guards.iter().all(|g| g.is_some()) {
            let raw_guards: Vec<&str> = guards.iter().filter_map(|g| g.as_deref()).collect();
            let rewritten: Vec<String> = raw_guards
                .iter()
                .map(|g| format!("({})", rewrite_state_expr(g, &from_var.fields, "__prev_")))
                .collect();
            let combined_raw = escape_rust_str(&raw_guards.join(" || "));
            writeln!(
                out,
                "                if !({}) {{ return Err(TransitionError::GuardFailed(\"{}\")); }}",
                rewritten.join(" || "),
                combined_raw
            )
            .unwrap();
        }

        for clause in invariants {
            if let InvariantClause::State { state, exprs, .. } = clause {
                if state == &to_var.name {
                    for expr in exprs {
                        let rewritten = rewrite_state_expr(expr, &to_var.fields, "__next_");
                        let escaped = escape_rust_str(expr);
                        writeln!(
                            out,
                            "                if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                            rewritten, escaped
                        )
                        .unwrap();
                    }
                }
            }
        }

        for clause in invariants {
            if let InvariantClause::Transition {
                from, to, exprs, ..
            } = clause
            {
                if from == &from_var.name && to == &to_var.name {
                    for expr in exprs {
                        let rewritten = rewrite_transition_expr(expr);
                        let escaped = escape_rust_str(expr);
                        writeln!(
                            out,
                            "                if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                            rewritten, escaped
                        )
                        .unwrap();
                    }
                }
            }
        }

        writeln!(out, "                Ok(next)").unwrap();
        writeln!(out, "            }}").unwrap();
    }

    writeln!(
        out,
        "            _ => Err(TransitionError::InvalidTransition {{\n                from: from_name,\n                event: event.name(),\n                to: to_name,\n            }}),"
    )
    .unwrap();
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(
        out,
        "    pub fn transition_audited(self, event: {}, next: Self) -> Result<(Self, TransitionRecord), TransitionError> {{",
        event_enum
    )
    .unwrap();
    writeln!(out, "        let from_name = self.state_name();").unwrap();
    writeln!(out, "        let to_name = next.state_name();").unwrap();
    writeln!(out, "        let next_state = self.transition(event, next)?;").unwrap();
    writeln!(out, "        Ok((").unwrap();
    writeln!(out, "            next_state,").unwrap();
    writeln!(out, "            TransitionRecord {{").unwrap();
    writeln!(out, "                machine: \"{}\",", escape_rust_str(&e.name)).unwrap();
    writeln!(out, "                from: from_name,").unwrap();
    writeln!(out, "                event: event.name(),").unwrap();
    writeln!(out, "                to: to_name,").unwrap();
    writeln!(out, "                spec_hash: SPEC_HASH,").unwrap();
    writeln!(out, "            }},").unwrap();
    writeln!(out, "        ))").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}\n").unwrap();
}

fn emit_system(
    out: &mut String,
    s: &SystemDef,
    invariants: &[&InvariantClause],
    enum_map: &HashMap<&str, &EnumDef>,
    all_enums: &HashMap<&str, (&EnumDef, Option<String>)>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
    opts: CodegenOptions,
) {
    if opts.serde {
        writeln!(out, "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]").unwrap();
    } else {
        writeln!(out, "#[derive(Debug, Clone, PartialEq)]").unwrap();
    }
    writeln!(out, "pub struct {} {{", s.name).unwrap();
    for f in &s.fields {
        writeln!(out, "    pub {}: {},", f.name, map_rust_type(&f.ty)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "impl {} {{", s.name).unwrap();

    let mut params = Vec::new();
    let mut field_inits = Vec::new();

    for f in &s.fields {
        let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
        let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
        let is_unit_initial = f.initial.as_ref().is_some_and(|init_name| {
            enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| &v.name == init_name))
                .is_some_and(|v| v.fields.is_empty())
        });

        if is_unit_initial {
            let init_name = f.initial.as_ref().unwrap();
            field_inits.push(format!("{}: {}::{}", f.name, base_ty, init_name));
        } else {
            params.push(format!("{}: {}", f.name, map_rust_type(&f.ty)));
            field_inits.push(f.name.clone());
        }
    }

    writeln!(
        out,
        "    pub fn new({}) -> Result<Self, TransitionError> {{",
        params.join(", ")
    )
    .unwrap();
    writeln!(out, "        let sys = Self {{ {} }};", field_inits.join(", ")).unwrap();
    writeln!(out, "        sys.check_invariants()?;").unwrap();
    writeln!(out, "        Ok(sys)").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(
        out,
        "    pub fn check_invariants(&self) -> Result<(), TransitionError> {{"
    )
    .unwrap();
    for clause in invariants {
        if let InvariantClause::Global { expr, .. } = clause {
            let rewritten = rewrite_system_expr(expr, s, enum_map, all_enums, type_map, type_aliases);
            let escaped = escape_rust_str(expr);
            writeln!(
                out,
                "        if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                rewritten, escaped
            )
            .unwrap();
        }
    }
    writeln!(out, "        Ok(())").unwrap();
    writeln!(out, "    }}").unwrap();

    // Emit `atomic` coordinated transition methods (all-or-nothing commit after invariant check)
    for atomic in &s.atomics {
        let fn_name = to_snake_case(&atomic.name);
        let mut extra_params = Vec::new();
        for step in &atomic.steps {
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let is_unit_target = enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| v.name == step.to))
                .is_some_and(|v| v.fields.is_empty());
            if !is_unit_target {
                extra_params.push(format!("next_{}: {}", step.field, map_rust_type(&field.ty)));
            }
        }

        writeln!(out).unwrap();
        if extra_params.is_empty() {
            writeln!(
                out,
                "    pub fn {}(&mut self) -> Result<(), TransitionError> {{",
                fn_name
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "    pub fn {}(&mut self, {}) -> Result<(), TransitionError> {{",
                fn_name,
                extra_params.join(", ")
            )
            .unwrap();
        }
        for req in &atomic.requires {
            let rewritten =
                rewrite_system_expr(&req.expr, s, enum_map, all_enums, type_map, type_aliases);
            let escaped = escape_rust_str(&req.expr);
            writeln!(
                out,
                "        if !({}) {{ return Err(TransitionError::GuardFailed(\"{}\")); }}",
                rewritten, escaped
            )
            .unwrap();
        }
        if atomic.steps.is_empty() {
            writeln!(out, "        self.check_invariants()?;").unwrap();
            writeln!(out, "        Ok(())").unwrap();
            writeln!(out, "    }}").unwrap();
            continue;
        }
        writeln!(out, "        let mut candidate = self.clone();").unwrap();
        for step in &atomic.steps {
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let target_variant = enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| v.name == step.to));
            let is_unit_target = target_variant.is_some_and(|v| v.fields.is_empty());
            let target_has_self_loop = target_variant.is_some_and(|v| {
                v.transitions
                    .iter()
                    .any(|t| t.target == step.to && t.event == step.event)
            });
            let next_expr = if is_unit_target {
                format!("{}::{}", base_ty, step.to)
            } else {
                format!("next_{}", step.field)
            };
            if step.is_wildcard() {
                if !is_unit_target {
                    writeln!(
                        out,
                        "        if {}.state_name() != \"{}\" {{",
                        next_expr, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            return Err(TransitionError::InvalidTransition {{ from: candidate.{}.state_name(), event: \"{}\", to: {}.state_name() }});",
                        step.field, step.event, next_expr
                    )
                    .unwrap();
                    writeln!(out, "        }}").unwrap();
                }
                if target_has_self_loop {
                    writeln!(
                        out,
                        "        candidate.{} = candidate.{}.transition({}Event::{}, {})?;",
                        step.field, step.field, base_ty, step.event, next_expr
                    )
                    .unwrap();
                } else {
                    writeln!(
                        out,
                        "        if candidate.{}.state_name() != \"{}\" {{",
                        step.field, step.to
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            candidate.{} = candidate.{}.transition({}Event::{}, {})?;",
                        step.field, step.field, base_ty, step.event, next_expr
                    )
                    .unwrap();
                    writeln!(out, "        }}").unwrap();
                }
            } else {
                writeln!(
                    out,
                    "        if candidate.{}.state_name() != \"{}\" {{",
                    step.field, step.from
                )
                .unwrap();
                writeln!(
                    out,
                    "            return Err(TransitionError::InvalidTransition {{ from: candidate.{}.state_name(), event: \"{}\", to: \"{}\" }});",
                    step.field, step.event, step.to
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
                writeln!(
                    out,
                    "        candidate.{} = candidate.{}.transition({}Event::{}, {})?;",
                    step.field, step.field, base_ty, step.event, next_expr
                )
                .unwrap();
            }
        }
        writeln!(out, "        candidate.check_invariants()?;").unwrap();
        writeln!(out, "        *self = candidate;").unwrap();
        writeln!(out, "        Ok(())").unwrap();
        writeln!(out, "    }}").unwrap();
    }

    writeln!(out, "}}\n").unwrap();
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

fn format_rust_hole_sig(h: &HoleDef, async_fn: bool) -> String {
    let params: Vec<String> = h
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, map_rust_type(&p.ty)))
        .collect();
    let ret = h
        .ret_ty
        .as_ref()
        .map(|r| format!(" -> {}", map_rust_type(r)))
        .unwrap_or_default();
    let kw = if async_fn { "async fn" } else { "fn" };
    if params.is_empty() {
        format!("{} {}(&self){}", kw, h.name, ret)
    } else {
        format!("{} {}(&self, {}){}", kw, h.name, params.join(", "), ret)
    }
}

fn hole_kind_doc(h: &HoleDef) -> &'static str {
    match (h.kind, h.is_async) {
        (HoleKind::PureFn, _) => "Pure `fn` hole (must not perform external I/O).",
        (HoleKind::Effect, true) => {
            "External `async effect` hole (non-blocking; other events may interleave while in flight)."
        }
        (HoleKind::Effect, false) => "External `effect` hole (I/O boundary).",
    }
}

fn emit_holes_trait(out: &mut String, holes: &[&HoleDef]) {
    writeln!(
        out,
        "/// Typed implementation holes declared with `implement;` in the spec."
    )
    .unwrap();
    writeln!(
        out,
        "/// Implement this trait in a separate file so holes cannot mutate state directly."
    )
    .unwrap();
    writeln!(out, "pub trait Holes {{").unwrap();
    for h in holes {
        writeln!(out, "    /// {}", hole_kind_doc(h)).unwrap();
        writeln!(out, "    {};", format_rust_hole_sig(h, false)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    let pure_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::PureFn)
        .collect();
    if !pure_holes.is_empty() {
        writeln!(
            out,
            "/// Pure `fn` implementation holes (deterministic, zero external I/O)."
        )
        .unwrap();
        writeln!(out, "pub trait PureHoles {{").unwrap();
        for h in &pure_holes {
            writeln!(out, "    /// {}", hole_kind_doc(h)).unwrap();
            writeln!(out, "    {};", format_rust_hole_sig(h, false)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
    }

    let effect_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::Effect && !h.is_async)
        .collect();
    if !effect_holes.is_empty() {
        writeln!(
            out,
            "/// Synchronous `effect` implementation holes (local I/O boundary)."
        )
        .unwrap();
        writeln!(out, "pub trait EffectHoles {{").unwrap();
        for h in &effect_holes {
            writeln!(out, "    /// {}", hole_kind_doc(h)).unwrap();
            writeln!(out, "    {};", format_rust_hole_sig(h, false)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
    }

    let async_holes: Vec<&HoleDef> = holes
        .iter()
        .copied()
        .filter(|h| h.kind == HoleKind::Effect && h.is_async)
        .collect();
    if !async_holes.is_empty() {
        writeln!(
            out,
            "/// Non-blocking `async effect` implementation holes (native Rust 2024 `async fn`)."
        )
        .unwrap();
        writeln!(out, "#[allow(async_fn_in_trait)]").unwrap();
        writeln!(out, "pub trait AsyncHoles {{").unwrap();
        for h in &async_holes {
            writeln!(out, "    /// {}", hole_kind_doc(h)).unwrap();
            writeln!(out, "    {};", format_rust_hole_sig(h, true)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
    }
}

fn emit_generated_tests(out: &mut String, item_count: usize) {
    writeln!(out, "#[cfg(test)]\nmod generated_tests {{").unwrap();
    writeln!(out, "    #[test]").unwrap();
    writeln!(out, "    fn spec_compiles_and_has_machines() {{").unwrap();
    writeln!(out, "        assert!({} > 0);", item_count).unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}").unwrap();
}

fn variant_bind_pattern(name: &str, fields: &[Field], prefix: &str) -> String {
    if fields.is_empty() {
        format!("Self::{}", name)
    } else {
        let bindings: Vec<String> = fields
            .iter()
            .map(|f| format!("{}: {}{}", f.name, prefix, f.name))
            .collect();
        format!("Self::{} {{ {} }}", name, bindings.join(", "))
    }
}

fn rewrite_transition_expr(expr: &str) -> String {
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
            if (ident == "prev" || ident == "next") && i < chars.len() && chars[i] == '.' {
                i += 1;
                let fstart = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let field: String = chars[fstart..i].iter().collect();
                out.push_str(&format!("(*__{}_{})", ident, field));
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

fn rewrite_state_expr(expr: &str, fields: &[Field], prefix: &str) -> String {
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
            if fields.iter().any(|f| f.name == ident) {
                out.push_str(&format!("(*{}{})", prefix, ident));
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

fn rewrite_system_expr(
    expr: &str,
    s: &SystemDef,
    enum_map: &HashMap<&str, &EnumDef>,
    all_enums: &HashMap<&str, (&EnumDef, Option<String>)>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
) -> String {
    let mut variant_to_enum: HashMap<&str, &str> = HashMap::new();
    let mut field_to_enum: HashMap<&str, &EnumDef> = HashMap::new();
    for f in &s.fields {
        let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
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

    // Map struct field names to their enum type + optional module prefix (for `b.subscription is Live`)
    let mut struct_field_to_enum: HashMap<&str, (&EnumDef, Option<String>)> = HashMap::new();
    for t in type_map.values() {
        for f in &t.fields {
            let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            if let Some((e, prefix)) = all_enums.get(base_ty) {
                struct_field_to_enum.insert(f.name.as_str(), (*e, prefix.clone()));
            }
        }
    }

    rewrite_system_expr_with_bound(
        expr,
        s,
        &field_to_enum,
        &struct_field_to_enum,
        all_enums,
        &variant_to_enum,
        type_aliases,
        &[],
    )
}

fn collection_iter_method(
    s: &SystemDef,
    field_name: &str,
    type_aliases: &HashMap<&str, &str>,
) -> &'static str {
    if let Some(f) = s.fields.iter().find(|f| f.name == field_name) {
        let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
        if resolved_ty.starts_with("Map<") {
            return "values";
        }
    }
    "iter"
}

fn rewrite_system_expr_with_bound(
    expr: &str,
    s: &SystemDef,
    field_to_enum: &HashMap<&str, &EnumDef>,
    struct_field_to_enum: &HashMap<&str, (&EnumDef, Option<String>)>,
    all_enums: &HashMap<&str, (&EnumDef, Option<String>)>,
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

            // `forall <var> in <field> { <body> }`
            if ident == "forall" {
                if let Some((var, col, body, next_i)) = parse_forall(&chars, i) {
                    let iter_fn = collection_iter_method(s, &col, type_aliases);
                    let mut next_bound = bound_vars.to_vec();
                    next_bound.push(var.clone());
                    let inner = rewrite_system_expr_with_bound(
                        &body,
                        s,
                        field_to_enum,
                        struct_field_to_enum,
                        all_enums,
                        variant_to_enum,
                        type_aliases,
                        &next_bound,
                    );
                    out.push_str(&format!("self.{}.{}().all(|{}| {})", col, iter_fn, var, inner));
                    active_field_enum = None;
                    i = next_i;
                    continue;
                }
            }

            // `sum(<var> in <field> [where <pred>] => <body>)`
            if ident == "sum" {
                if let Some((var, col, pred, body, next_i)) = parse_sum_binder(&chars, i) {
                    let iter_fn = collection_iter_method(s, &col, type_aliases);
                    let mut next_bound = bound_vars.to_vec();
                    next_bound.push(var.clone());
                    let inner_body = rewrite_system_expr_with_bound(
                        &body,
                        s,
                        field_to_enum,
                        struct_field_to_enum,
                        all_enums,
                        variant_to_enum,
                        type_aliases,
                        &next_bound,
                    );
                    if let Some(pred_str) = pred {
                        let inner_pred = rewrite_system_expr_with_bound(
                            &pred_str,
                            s,
                            field_to_enum,
                            struct_field_to_enum,
                            all_enums,
                            variant_to_enum,
                            type_aliases,
                            &next_bound,
                        );
                        out.push_str(&format!(
                            "__spec_sum(self.{}.{}().filter(|{}| {}).map(|{}| {}))",
                            col, iter_fn, var, inner_pred, var, inner_body
                        ));
                    } else {
                        out.push_str(&format!(
                            "__spec_sum(self.{}.{}().map(|{}| {}))",
                            col, iter_fn, var, inner_body
                        ));
                    }
                    active_field_enum = None;
                    i = next_i;
                    continue;
                }
            }

            // `count(<var> in <field> where <body>)`
            if ident == "count" {
                if let Some((var, col, body, next_i)) = parse_paren_binder(&chars, i, "where") {
                    let iter_fn = collection_iter_method(s, &col, type_aliases);
                    let mut next_bound = bound_vars.to_vec();
                    next_bound.push(var.clone());
                    let inner = rewrite_system_expr_with_bound(
                        &body,
                        s,
                        field_to_enum,
                        struct_field_to_enum,
                        all_enums,
                        variant_to_enum,
                        type_aliases,
                        &next_bound,
                    );
                    out.push_str(&format!(
                        "self.{}.{}().filter(|{}| {}).count()",
                        col, iter_fn, var, inner
                    ));
                    active_field_enum = None;
                    i = next_i;
                    continue;
                }
            }

            // Check for `<expr> is <Variant>` pattern (e.g., `b.subscription is Live` or `position is Closed`)
            if let Some((lhs_path, last_field, var_name, next_i)) =
                try_parse_is_variant(&ident, &chars, i)
            {
                let lhs_rust = if bound_vars.iter().any(|b| b == &ident) {
                    lhs_path
                } else if s.fields.iter().any(|f| f.name == ident) {
                    format!("self.{}", lhs_path)
                } else {
                    lhs_path
                };

                let target_enum: Option<(&EnumDef, Option<&str>)> = field_to_enum
                    .get(last_field.as_str())
                    .map(|&e| (e, None))
                    .or_else(|| {
                        struct_field_to_enum
                            .get(last_field.as_str())
                            .map(|(e, p)| (*e, p.as_deref()))
                    })
                    .or_else(|| {
                        all_enums
                            .values()
                            .find(|(e, _)| e.variants.iter().any(|v| v.name == var_name))
                            .map(|(e, p)| (*e, p.as_deref()))
                    });

                if let Some((en, mod_prefix)) = target_enum {
                    let enum_path = match mod_prefix {
                        Some(m) => format!("{}::{}", m, en.name),
                        None => en.name.clone(),
                    };
                    let has_fields = en
                        .variants
                        .iter()
                        .find(|v| v.name == var_name)
                        .is_some_and(|v| !v.fields.is_empty());
                    if has_fields {
                        out.push_str(&format!(
                            "matches!({}, {}::{} {{ .. }})",
                            lhs_rust, enum_path, var_name
                        ));
                    } else {
                        out.push_str(&format!(
                            "matches!({}, {}::{})",
                            lhs_rust, enum_path, var_name
                        ));
                    }
                    active_field_enum = None;
                    i = next_i;
                    continue;
                }
            }

            // Don't rewrite field accesses after `.` (e.g. `e.broker_qty`)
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
                    out.push_str(&format!("{}::{}", en.name, ident));
                } else if let Some(enum_name) = variant_to_enum.get(ident.as_str()) {
                    out.push_str(&format!("{}::{}", enum_name, ident));
                } else {
                    out.push_str(&ident);
                }
                active_field_enum = None;
            } else if let Some(enum_name) = variant_to_enum.get(ident.as_str()) {
                out.push_str(&format!("{}::{}", enum_name, ident));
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

fn parse_paren_binder(
    chars: &[char],
    i: usize,
    sep: &str,
) -> Option<(String, String, String, usize)> {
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
    let (head, body) = inner.split_once(sep)?;
    let head_chars: Vec<char> = head.chars().collect();
    let (var, hi) = read_ident_at(&head_chars, 0)?;
    let (in_kw, hi) = read_ident_at(&head_chars, hi)?;
    if in_kw != "in" {
        return None;
    }
    let (col, _) = read_ident_at(&head_chars, hi)?;
    Some((var, col, body.trim().to_string(), j))
}

fn uses_sum_invariant(pkg: &LoadedPackage) -> bool {
    file_uses_sum_invariant(&pkg.root) || pkg.modules.values().any(file_uses_sum_invariant)
}

fn file_uses_sum_invariant(file: &SpecFile) -> bool {
    file.items.iter().any(|it| match it {
        Item::Invariant(inv) => inv.clauses.iter().any(|c| match c {
            InvariantClause::Global { expr, .. } => expr.contains("sum(") || expr.contains("sum ("),
            _ => false,
        }),
        _ => false,
    })
}

fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn resolve_alias_ty<'a>(ty: &'a str, aliases: &HashMap<&'a str, &'a str>) -> &'a str {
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

fn map_rust_type(ty: &str) -> String {
    ty.replace("Map<", "BTreeMap<")
        .replace("Set<", "BTreeSet<")
}

fn uses_type(file: &SpecFile, name: &str) -> bool {
    let needle = format!("{}<", name);
    for item in &file.items {
        match item {
            Item::Type(t) => {
                if t.fields.iter().any(|f| f.ty.contains(&needle)) {
                    return true;
                }
            }
            Item::TypeAlias(ta) => {
                if ta.target.contains(&needle) {
                    return true;
                }
            }
            Item::Enum(e) => {
                if e.variants
                    .iter()
                    .flat_map(|v| v.fields.iter())
                    .any(|f| f.ty.contains(&needle))
                {
                    return true;
                }
            }
            Item::System(s) => {
                if s.fields.iter().any(|f| f.ty.contains(&needle)) {
                    return true;
                }
            }
            Item::PureFn(f) => {
                if f.params.iter().any(|p| p.ty.contains(&needle)) || f.ret_ty.contains(&needle) {
                    return true;
                }
            }
            Item::Hole(h) => {
                if h.params.iter().any(|p| p.ty.contains(&needle))
                    || h.ret_ty
                        .as_ref()
                        .map(|r| r.contains(&needle))
                        .unwrap_or(false)
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
