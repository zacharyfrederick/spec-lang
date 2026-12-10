use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use crate::ast::*;
use crate::hash::{compute_spec_hash, stamp_generated};
use crate::loader::{LoadedPackage, canonical_module_key, rust_mod_ident};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReactiveTarget {
    #[default]
    None,
    Leptos,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodegenOptions {
    pub serde: bool,
    pub reactive: ReactiveTarget,
    pub reactive_cfg: Option<String>,
}

fn emit_reactive_cfg_attr(out: &mut String, indent: &str, opts: &CodegenOptions) {
    if let Some(feat) = &opts.reactive_cfg {
        writeln!(out, "{indent}#[cfg(feature = \"{feat}\")]").unwrap();
    }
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
            if opts.reactive == ReactiveTarget::Leptos {
                emit_reactive_cfg_attr(&mut out, "    ", &opts);
                writeln!(out, "    use super::TransitionRecord;").unwrap();
            }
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
                let mut reactive_reexports = Vec::new();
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
                        if opts.reactive == ReactiveTarget::Leptos {
                            let is_system = d
                                .items
                                .iter()
                                .any(|it| matches!(it, Item::System(s) if &s.name == name));
                            if is_system {
                                reactive_reexports.push(format!("{}Store", name));
                            }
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
                if !reactive_reexports.is_empty() {
                    emit_reactive_cfg_attr(&mut out, "    ", &opts);
                    writeln!(
                        out,
                        "    pub use super::{}::{{{}}};",
                        dep_ident,
                        reactive_reexports.join(", ")
                    )
                    .unwrap();
                }
            }
        }
        writeln!(out).unwrap();

        let mut mod_body = String::new();
        emit_file_items(&mut mod_body, dep, &pkg.modules, false, &opts);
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
            let mut reactive_reexports = Vec::new();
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
                    if opts.reactive == ReactiveTarget::Leptos {
                        let is_system = d
                            .items
                            .iter()
                            .any(|it| matches!(it, Item::System(s) if &s.name == name));
                        if is_system {
                            reactive_reexports.push(format!("{}Store", name));
                        }
                    }
                }
            }
            writeln!(out, "pub use {}::{{{}}};", mod_ident, reexports.join(", ")).unwrap();
            if !reactive_reexports.is_empty() {
                emit_reactive_cfg_attr(&mut out, "", &opts);
                writeln!(
                    out,
                    "pub use {}::{{{}}};",
                    mod_ident,
                    reactive_reexports.join(", ")
                )
                .unwrap();
            }
            had_reexport = true;
        }
    }
    if had_reexport {
        writeln!(out).unwrap();
    }

    emit_file_items(&mut out, &pkg.root, &pkg.modules, true, &opts);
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
    writeln!(
        out,
        "// Fill in each `todo!()` body; do not edit `{}.rs`.",
        gen_mod
    )
    .unwrap();
    writeln!(out).unwrap();
    if holes.is_empty() {
        writeln!(out, "// No `implement;` holes declared in the spec.").unwrap();
        return out;
    }

    let has_async = holes
        .iter()
        .any(|h| h.kind == HoleKind::Effect && h.is_async);

    if has_async {
        let pure_holes: Vec<&HoleDef> = holes
            .iter()
            .copied()
            .filter(|h| h.kind == HoleKind::PureFn)
            .collect();
        let effect_holes: Vec<&HoleDef> = holes
            .iter()
            .copied()
            .filter(|h| h.kind == HoleKind::Effect && !h.is_async)
            .collect();
        let async_holes: Vec<&HoleDef> = holes
            .iter()
            .copied()
            .filter(|h| h.kind == HoleKind::Effect && h.is_async)
            .collect();

        let mut trait_imports = Vec::new();
        if !pure_holes.is_empty() {
            trait_imports.push("PureHoles");
        }
        if !effect_holes.is_empty() {
            trait_imports.push("EffectHoles");
        }
        if !async_holes.is_empty() {
            trait_imports.push("AsyncHoles");
        }
        writeln!(
            out,
            "use crate::{}::{{{}}};",
            gen_mod,
            trait_imports.join(", ")
        )
        .unwrap();
        if uses_type(&pkg.root, "Map") {
            writeln!(out, "use std::collections::BTreeMap;").unwrap();
        }
        if uses_type(&pkg.root, "Set") {
            writeln!(out, "use std::collections::BTreeSet;").unwrap();
        }
        writeln!(out).unwrap();
        writeln!(out, "pub struct AppHoles;").unwrap();

        if !pure_holes.is_empty() {
            writeln!(out).unwrap();
            writeln!(out, "impl PureHoles for AppHoles {{").unwrap();
            for h in &pure_holes {
                let sig = format_rust_hole_sig(h, false);
                writeln!(out, "    {} {{", sig).unwrap();
                writeln!(out, "        todo!(\"implement {}\")", h.name).unwrap();
                writeln!(out, "    }}").unwrap();
            }
            writeln!(out, "}}").unwrap();
        }
        if !effect_holes.is_empty() {
            writeln!(out).unwrap();
            writeln!(out, "impl EffectHoles for AppHoles {{").unwrap();
            for h in &effect_holes {
                let sig = format_rust_hole_sig(h, false);
                writeln!(out, "    {} {{", sig).unwrap();
                writeln!(out, "        todo!(\"implement {}\")", h.name).unwrap();
                writeln!(out, "    }}").unwrap();
            }
            writeln!(out, "}}").unwrap();
        }
        if !async_holes.is_empty() {
            writeln!(out).unwrap();
            writeln!(out, "impl AsyncHoles for AppHoles {{").unwrap();
            for h in &async_holes {
                let sig = format_rust_hole_sig(h, true);
                writeln!(out, "    {} {{", sig).unwrap();
                writeln!(out, "        todo!(\"implement {}\")", h.name).unwrap();
                writeln!(out, "    }}").unwrap();
            }
            writeln!(out, "}}").unwrap();
        }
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
    opts: &CodegenOptions,
) {
    let mut invariants_by_target: HashMap<&str, Vec<&InvariantClause>> = HashMap::new();
    let mut enum_map: HashMap<&str, &EnumDef> = HashMap::new();
    let mut type_aliases: HashMap<&str, &str> = HashMap::new();
    let mut type_unions: HashMap<&str, &TypeUnionDef> = HashMap::new();

    // Include imported enums, type aliases, and type unions in scope for `system` constructors and invariants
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
                            Item::TypeUnion(tu) if &tu.name == name => {
                                type_unions.insert(tu.name.as_str(), tu);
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
            Item::TypeUnion(tu) => {
                type_unions.insert(tu.name.as_str(), tu);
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

    // 0.5. Emit `type Name = A | B | C;` closed value sum types
    let mut local_type_unions = 0usize;
    for item in &file.items {
        if let Item::TypeUnion(tu) = item {
            emit_type_union(out, tu, opts);
            local_type_unions += 1;
        }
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
                        if let Item::Type(t) = dep_item
                            && &t.name == name
                        {
                            type_map.insert(t.name.as_str(), t);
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
    let mut all_enums: HashMap<&str, (&EnumDef, Option<String>)> =
        enum_map.iter().map(|(&k, &v)| (k, (v, None))).collect();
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
                &type_unions,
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
        emit_holes_trait(out, &holes, opts);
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
            local_type_aliases + local_type_unions + local_types + local_pure_fns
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

fn emit_type(out: &mut String, t: &TypeDef, opts: &CodegenOptions) {
    if opts.serde {
        writeln!(
            out,
            "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]"
        )
        .unwrap();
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

fn emit_enum(
    out: &mut String,
    e: &EnumDef,
    invariants: &[&InvariantClause],
    opts: &CodegenOptions,
) {
    let generics = if e.type_params.is_empty() {
        String::new()
    } else {
        format!("<{}>", e.type_params.join(", "))
    };

    if opts.serde {
        writeln!(
            out,
            "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]"
        )
        .unwrap();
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
            writeln!(
                out,
                "            Self::{} {{ .. }} => \"{}\",",
                v.name, v.name
            )
            .unwrap();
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

    for ((from_name, ev_name, to_name), guards) in &grouped {
        let from_var = e.variants.iter().find(|x| x.name == *from_name).unwrap();
        let to_var = e.variants.iter().find(|x| x.name == *to_name).unwrap();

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
            if let InvariantClause::State { state, exprs, .. } = clause
                && state == &to_var.name
            {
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
    writeln!(
        out,
        "        let next_state = self.transition(event, next)?;"
    )
    .unwrap();
    writeln!(out, "        Ok((").unwrap();
    writeln!(out, "            next_state,").unwrap();
    writeln!(out, "            TransitionRecord {{").unwrap();
    writeln!(
        out,
        "                machine: \"{}\",",
        escape_rust_str(&e.name)
    )
    .unwrap();
    writeln!(out, "                from: from_name,").unwrap();
    writeln!(out, "                event: event.name(),").unwrap();
    writeln!(out, "                to: to_name,").unwrap();
    writeln!(out, "                spec_hash: SPEC_HASH,").unwrap();
    writeln!(out, "            }},").unwrap();
    writeln!(out, "        ))").unwrap();
    writeln!(out, "    }}").unwrap();

    if opts.reactive == ReactiveTarget::Leptos {
        writeln!(out).unwrap();
        emit_reactive_cfg_attr(out, "    ", opts);
        writeln!(
            out,
            "    pub fn can_transition_from(&self, event: {}, to_state: &str) -> bool {{",
            event_enum
        )
        .unwrap();
        if grouped.is_empty() {
            writeln!(out, "        let _ = (event, to_state);").unwrap();
            writeln!(out, "        false").unwrap();
        } else {
            writeln!(out, "        match (self, event, to_state) {{").unwrap();
            for ((from_name, ev_name, to_name), guards) in &grouped {
                let from_var = e.variants.iter().find(|x| x.name == *from_name).unwrap();
                if guards.iter().all(|g| g.is_some()) {
                    let prev_pat =
                        variant_bind_pattern(&from_var.name, &from_var.fields, "__prev_");
                    let raw_guards: Vec<&str> =
                        guards.iter().filter_map(|g| g.as_deref()).collect();
                    let cond = if raw_guards.len() == 1 {
                        rewrite_state_expr(raw_guards[0], &from_var.fields, "__prev_")
                    } else {
                        let parts: Vec<String> = raw_guards
                            .iter()
                            .map(|g| {
                                format!("({})", rewrite_state_expr(g, &from_var.fields, "__prev_"))
                            })
                            .collect();
                        parts.join(" || ")
                    };
                    writeln!(
                        out,
                        "            ({}, {}::{}, \"{}\") => {},",
                        prev_pat, event_enum, ev_name, to_name, cond
                    )
                    .unwrap();
                } else {
                    let prev_pat = if from_var.fields.is_empty() {
                        format!("Self::{}", from_var.name)
                    } else {
                        format!("Self::{} {{ .. }}", from_var.name)
                    };
                    writeln!(
                        out,
                        "            ({}, {}::{}, \"{}\") => true,",
                        prev_pat, event_enum, ev_name, to_name
                    )
                    .unwrap();
                }
            }
            writeln!(out, "            _ => false,").unwrap();
            writeln!(out, "        }}").unwrap();
        }
        writeln!(out, "    }}").unwrap();
    }

    writeln!(out, "}}\n").unwrap();
}

fn emit_type_union(out: &mut String, tu: &TypeUnionDef, opts: &CodegenOptions) {
    if opts.serde {
        writeln!(
            out,
            "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]"
        )
        .unwrap();
    } else {
        writeln!(
            out,
            "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]"
        )
        .unwrap();
    }
    writeln!(out, "pub enum {} {{", tu.name).unwrap();
    for v in &tu.variants {
        writeln!(out, "    {},", v).unwrap();
    }
    writeln!(out, "}}\n").unwrap();
}

#[allow(clippy::too_many_arguments)]
fn emit_system(
    out: &mut String,
    s: &SystemDef,
    invariants: &[&InvariantClause],
    enum_map: &HashMap<&str, &EnumDef>,
    all_enums: &HashMap<&str, (&EnumDef, Option<String>)>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
    type_unions: &HashMap<&str, &TypeUnionDef>,
    opts: &CodegenOptions,
) {
    if opts.serde {
        writeln!(
            out,
            "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]"
        )
        .unwrap();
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
                || type_unions
                    .get(base_ty)
                    .is_some_and(|tu| tu.variants.iter().any(|v| v == init_name))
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
    writeln!(
        out,
        "        let sys = Self {{ {} }};",
        field_inits.join(", ")
    )
    .unwrap();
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
            let rewritten =
                rewrite_system_expr(expr, s, enum_map, all_enums, type_map, type_aliases);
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

    if opts.reactive == ReactiveTarget::Leptos {
        emit_leptos_system_store(
            out,
            s,
            invariants,
            enum_map,
            all_enums,
            type_map,
            type_aliases,
            type_unions,
            opts,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_leptos_system_store(
    out: &mut String,
    s: &SystemDef,
    invariants: &[&InvariantClause],
    enum_map: &HashMap<&str, &EnumDef>,
    all_enums: &HashMap<&str, (&EnumDef, Option<String>)>,
    type_map: &HashMap<&str, &TypeDef>,
    type_aliases: &HashMap<&str, &str>,
    type_unions: &HashMap<&str, &TypeUnionDef>,
    opts: &CodegenOptions,
) {
    let store_name = format!("{}Store", s.name);
    let data_name = format!("{}Data", s.name);

    // Precompute rewritten system invariants and which fields each invariant references.
    let mut sys_invs: Vec<(String, String, Vec<&str>)> = Vec::new();
    for clause in invariants {
        if let InvariantClause::Global { expr, .. } = clause {
            let rewritten =
                rewrite_system_expr(expr, s, enum_map, all_enums, type_map, type_aliases);
            let used: Vec<&str> = s
                .fields
                .iter()
                .filter(|f| contains_self_field_ref(&rewritten, &format!("self.{}", f.name)))
                .map(|f| f.name.as_str())
                .collect();
            sys_invs.push((expr.clone(), rewritten, used));
        }
    }

    // Partition fields into enum FSM fields vs plain/collection data fields.
    let mut enum_fields: Vec<&SystemField> = Vec::new();
    let mut plain_fields: Vec<&SystemField> = Vec::new();
    for f in &s.fields {
        let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
        let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
        if enum_map.contains_key(base_ty) {
            enum_fields.push(f);
        } else {
            plain_fields.push(f);
        }
    }

    let atomic_fn_names: HashSet<String> =
        s.atomics.iter().map(|a| to_snake_case(&a.name)).collect();

    if !plain_fields.is_empty() {
        writeln!(
            out,
            "/// Non-FSM data fields of `{}` for invariant-checked batch edits via `{}::update_checked`.",
            s.name, store_name
        )
        .unwrap();
        emit_reactive_cfg_attr(out, "", opts);
        writeln!(out, "#[derive(Debug, Clone, PartialEq)]").unwrap();
        writeln!(out, "pub struct {} {{", data_name).unwrap();
        for f in &plain_fields {
            writeln!(out, "    pub {}: {},", f.name, map_rust_type(&f.ty)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
    }

    writeln!(
        out,
        "/// Fine-grained Leptos 0.7 reactive store for `{}`.",
        s.name
    )
    .unwrap();
    writeln!(
        out,
        "/// Each field is exposed as a read-only `ReadSignal` paired with a private `WriteSignal`"
    )
    .unwrap();
    writeln!(
        out,
        "/// so views cannot bypass FSM transitions or system invariants."
    )
    .unwrap();
    emit_reactive_cfg_attr(out, "", opts);
    writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]").unwrap();
    writeln!(out, "pub struct {} {{", store_name).unwrap();
    for f in &s.fields {
        let ty = map_rust_type(&f.ty);
        writeln!(
            out,
            "    pub {}: leptos::prelude::ReadSignal<{}>,",
            f.name, ty
        )
        .unwrap();
        writeln!(
            out,
            "    __set_{}: leptos::prelude::WriteSignal<{}>,",
            f.name, ty
        )
        .unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    emit_reactive_cfg_attr(out, "", opts);
    writeln!(out, "impl {} {{", store_name).unwrap();

    // `from_system`
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn from_system(sys: {}) -> Self {{", s.name).unwrap();
    if s.fields.is_empty() {
        writeln!(out, "        let _ = sys;").unwrap();
        writeln!(out, "        Self {{}}").unwrap();
    } else {
        for f in &s.fields {
            writeln!(
                out,
                "        let ({}, __set_{}) = leptos::prelude::signal(sys.{});",
                f.name, f.name, f.name
            )
            .unwrap();
        }
        writeln!(out, "        Self {{").unwrap();
        for f in &s.fields {
            writeln!(out, "            {},", f.name).unwrap();
            writeln!(out, "            __set_{},", f.name).unwrap();
        }
        writeln!(out, "        }}").unwrap();
    }
    writeln!(out, "    }}\n").unwrap();

    // `new(...)` matching `System::new(...)`
    let mut params = Vec::new();
    let mut arg_names = Vec::new();
    for f in &s.fields {
        let resolved_ty = resolve_alias_ty(&f.ty, type_aliases);
        let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
        let is_unit_initial = f.initial.as_ref().is_some_and(|init_name| {
            enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| &v.name == init_name))
                .is_some_and(|v| v.fields.is_empty())
                || type_unions
                    .get(base_ty)
                    .is_some_and(|tu| tu.variants.iter().any(|v| v == init_name))
        });
        if !is_unit_initial {
            params.push(format!("{}: {}", f.name, map_rust_type(&f.ty)));
            arg_names.push(f.name.clone());
        }
    }
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(
        out,
        "    pub fn new({}) -> Result<Self, TransitionError> {{",
        params.join(", ")
    )
    .unwrap();
    writeln!(
        out,
        "        Ok(Self::from_system({}::new({})?))",
        s.name,
        arg_names.join(", ")
    )
    .unwrap();
    writeln!(out, "    }}\n").unwrap();

    // `from_signals(...)` for wiring canonical shared signals across sibling stores
    let signal_params: Vec<String> = s
        .fields
        .iter()
        .map(|f| {
            let ty = map_rust_type(&f.ty);
            format!(
                "{}: (leptos::prelude::ReadSignal<{}>, leptos::prelude::WriteSignal<{}>)",
                f.name, ty, ty
            )
        })
        .collect();
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(
        out,
        "    pub fn from_signals({}) -> Result<Self, TransitionError> {{",
        signal_params.join(", ")
    )
    .unwrap();
    if s.fields.is_empty() {
        writeln!(out, "        let store = Self {{}};").unwrap();
    } else {
        writeln!(out, "        let store = Self {{").unwrap();
        for f in &s.fields {
            writeln!(out, "            {}: {}.0,", f.name, f.name).unwrap();
            writeln!(out, "            __set_{}: {}.1,", f.name, f.name).unwrap();
        }
        writeln!(out, "        }};").unwrap();
    }
    writeln!(out, "        store.check_invariants()?;").unwrap();
    writeln!(out, "        Ok(store)").unwrap();
    writeln!(out, "    }}\n").unwrap();

    // Leptos context & lifecycle helpers
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn provide_context(self) {{").unwrap();
    writeln!(out, "        leptos::prelude::provide_context(self);").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn use_context() -> Option<Self> {{").unwrap();
    writeln!(out, "        leptos::prelude::use_context::<Self>()").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn expect_context() -> Self {{").unwrap();
    writeln!(out, "        leptos::prelude::expect_context::<Self>()").unwrap();
    writeln!(out, "    }}\n").unwrap();

    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn dispose(self) {{").unwrap();
    if !s.fields.is_empty() {
        writeln!(out, "        use leptos::prelude::Dispose as _;").unwrap();
        for f in &s.fields {
            writeln!(out, "        self.{}.dispose();", f.name).unwrap();
        }
    }
    writeln!(out, "    }}\n").unwrap();

    // `snapshot(self)` (tracked)
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn snapshot(self) -> {} {{", s.name).unwrap();
    if !s.fields.is_empty() {
        writeln!(out, "        use leptos::prelude::Get as _;").unwrap();
    }
    writeln!(out, "        {} {{", s.name).unwrap();
    for f in &s.fields {
        writeln!(out, "            {}: self.{}.get(),", f.name, f.name).unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}\n").unwrap();

    // `snapshot_untracked(self)`
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn snapshot_untracked(self) -> {} {{", s.name).unwrap();
    if !s.fields.is_empty() {
        writeln!(out, "        use leptos::prelude::GetUntracked as _;").unwrap();
    }
    writeln!(out, "        {} {{", s.name).unwrap();
    for f in &s.fields {
        writeln!(
            out,
            "            {}: self.{}.get_untracked(),",
            f.name, f.name
        )
        .unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}\n").unwrap();

    // `fsm_states(self)` & `fsm_states_untracked(self)` (zero-clone inspector support)
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(
        out,
        "    pub fn fsm_states(self) -> Vec<(&'static str, &'static str)> {{"
    )
    .unwrap();
    if enum_fields.is_empty() {
        writeln!(out, "        Vec::new()").unwrap();
    } else {
        writeln!(out, "        use leptos::prelude::Read as _;").unwrap();
        writeln!(out, "        vec![").unwrap();
        for f in &enum_fields {
            writeln!(
                out,
                "            (\"{}\", (*self.{}.read()).state_name()),",
                f.name, f.name
            )
            .unwrap();
        }
        writeln!(out, "        ]").unwrap();
    }
    writeln!(out, "    }}\n").unwrap();

    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(
        out,
        "    pub fn fsm_states_untracked(self) -> Vec<(&'static str, &'static str)> {{"
    )
    .unwrap();
    if enum_fields.is_empty() {
        writeln!(out, "        Vec::new()").unwrap();
    } else {
        writeln!(out, "        use leptos::prelude::ReadUntracked as _;").unwrap();
        writeln!(out, "        vec![").unwrap();
        for f in &enum_fields {
            writeln!(
                out,
                "            (\"{}\", (*self.{}.read_untracked()).state_name()),",
                f.name, f.name
            )
            .unwrap();
        }
        writeln!(out, "        ]").unwrap();
    }
    writeln!(out, "    }}\n").unwrap();

    // Zero-clone `check_invariants(self)` (`.read_untracked()`)
    let any_inv_uses_field = sys_invs.iter().any(|(_, _, used)| !used.is_empty());
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(
        out,
        "    pub fn check_invariants(self) -> Result<(), TransitionError> {{"
    )
    .unwrap();
    if any_inv_uses_field {
        writeln!(out, "        use leptos::prelude::ReadUntracked as _;").unwrap();
    }
    for (raw, rewritten, used) in &sys_invs {
        let escaped = escape_rust_str(raw);
        let expr_ref = rewrite_store_ref_expr(rewritten, used);
        if used.is_empty() {
            writeln!(
                out,
                "        if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                expr_ref, escaped
            )
            .unwrap();
        } else {
            writeln!(out, "        {{").unwrap();
            for fname in used {
                writeln!(
                    out,
                    "            let __g_{} = self.{}.read_untracked();",
                    fname, fname
                )
                .unwrap();
                writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname).unwrap();
            }
            writeln!(
                out,
                "            if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                expr_ref, escaped
            )
            .unwrap();
            writeln!(out, "        }}").unwrap();
        }
    }
    writeln!(out, "        Ok(())").unwrap();
    writeln!(out, "    }}\n").unwrap();

    // Zero-clone, minimal-subscription `invariants_ok(self)` (`.read()`)
    writeln!(out, "    #[track_caller]").unwrap();
    writeln!(out, "    pub fn invariants_ok(self) -> bool {{").unwrap();
    if any_inv_uses_field {
        writeln!(out, "        use leptos::prelude::Read as _;").unwrap();
    }
    for (_, rewritten, used) in &sys_invs {
        let expr_ref = rewrite_store_ref_expr(rewritten, used);
        if used.is_empty() {
            writeln!(out, "        if !({}) {{ return false; }}", expr_ref).unwrap();
        } else {
            writeln!(out, "        {{").unwrap();
            for fname in used {
                writeln!(
                    out,
                    "            let __g_{} = self.{}.read();",
                    fname, fname
                )
                .unwrap();
                writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname).unwrap();
            }
            writeln!(out, "            if !({}) {{ return false; }}", expr_ref).unwrap();
            writeln!(out, "        }}").unwrap();
        }
    }
    writeln!(out, "        true").unwrap();
    writeln!(out, "    }}").unwrap();

    // Safe targeted mutators for plain/collection fields (`set_<field>`, `update_<field>`)
    for f in &plain_fields {
        let rust_ty = map_rust_type(&f.ty);
        let set_name = format!("set_{}", f.name);
        let upd_name = format!("update_{}", f.name);
        let affected_invs: Vec<&(String, String, Vec<&str>)> = sys_invs
            .iter()
            .filter(|(_, _, used)| used.contains(&f.name.as_str()))
            .collect();

        if !atomic_fn_names.contains(&set_name) {
            writeln!(out).unwrap();
            writeln!(out, "    #[track_caller]").unwrap();
            writeln!(
                out,
                "    pub fn {}(self, next: {}) -> Result<(), TransitionError> {{",
                set_name, rust_ty
            )
            .unwrap();
            writeln!(
                out,
                "        use leptos::prelude::{{ReadUntracked as _, Set as _}};"
            )
            .unwrap();
            for (raw, rewritten, used) in &affected_invs {
                let escaped = escape_rust_str(raw);
                let expr_ref = rewrite_store_ref_expr(rewritten, used);
                writeln!(out, "        {{").unwrap();
                for fname in used {
                    if *fname == f.name.as_str() {
                        writeln!(out, "            let __ref_{} = &next;", fname).unwrap();
                    } else {
                        writeln!(
                            out,
                            "            let __g_{} = self.{}.read_untracked();",
                            fname, fname
                        )
                        .unwrap();
                        writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname)
                            .unwrap();
                    }
                }
                writeln!(
                    out,
                    "            if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                    expr_ref, escaped
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
            }
            writeln!(
                out,
                "        let __changed = next != *self.{}.read_untracked();",
                f.name
            )
            .unwrap();
            writeln!(out, "        if __changed {{").unwrap();
            writeln!(out, "            self.__set_{}.set(next);", f.name).unwrap();
            writeln!(out, "        }}").unwrap();
            writeln!(out, "        Ok(())").unwrap();
            writeln!(out, "    }}").unwrap();

            if !atomic_fn_names.contains(&upd_name) {
                writeln!(out).unwrap();
                writeln!(out, "    #[track_caller]").unwrap();
                writeln!(
                    out,
                    "    pub fn {}<F>(self, f: F) -> Result<(), TransitionError>",
                    upd_name
                )
                .unwrap();
                writeln!(out, "    where").unwrap();
                writeln!(out, "        F: FnOnce(&mut {}),", rust_ty).unwrap();
                writeln!(out, "    {{").unwrap();
                writeln!(out, "        use leptos::prelude::ReadUntracked as _;").unwrap();
                writeln!(
                    out,
                    "        let mut candidate = (*self.{}.read_untracked()).clone();",
                    f.name
                )
                .unwrap();
                writeln!(out, "        f(&mut candidate);").unwrap();
                writeln!(out, "        self.{}(candidate)", set_name).unwrap();
                writeln!(out, "    }}").unwrap();
            }
        }
    }

    // Safe multi-plain-field `update_checked` (never exposes `&mut` access to FSM enum fields!)
    if !plain_fields.is_empty() {
        let plain_names: HashSet<&str> = plain_fields.iter().map(|f| f.name.as_str()).collect();
        let affected_invs: Vec<&(String, String, Vec<&str>)> = sys_invs
            .iter()
            .filter(|(_, _, used)| used.iter().any(|u| plain_names.contains(u)))
            .collect();

        writeln!(out).unwrap();
        writeln!(out, "    #[track_caller]").unwrap();
        writeln!(
            out,
            "    pub fn update_checked<F>(self, f: F) -> Result<(), TransitionError>"
        )
        .unwrap();
        writeln!(out, "    where").unwrap();
        writeln!(out, "        F: FnOnce(&mut {}),", data_name).unwrap();
        writeln!(out, "    {{").unwrap();
        writeln!(
            out,
            "        use leptos::prelude::{{ReadUntracked as _, Set as _}};"
        )
        .unwrap();
        writeln!(out, "        let mut candidate = {} {{", data_name).unwrap();
        for f in &plain_fields {
            writeln!(
                out,
                "            {}: (*self.{}.read_untracked()).clone(),",
                f.name, f.name
            )
            .unwrap();
        }
        writeln!(out, "        }};").unwrap();
        writeln!(out, "        f(&mut candidate);").unwrap();
        for (raw, rewritten, used) in &affected_invs {
            let escaped = escape_rust_str(raw);
            let expr_ref = rewrite_store_ref_expr(rewritten, used);
            writeln!(out, "        {{").unwrap();
            for fname in used {
                if plain_names.contains(fname) {
                    writeln!(
                        out,
                        "            let __ref_{} = &candidate.{};",
                        fname, fname
                    )
                    .unwrap();
                } else {
                    writeln!(
                        out,
                        "            let __g_{} = self.{}.read_untracked();",
                        fname, fname
                    )
                    .unwrap();
                    writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname).unwrap();
                }
            }
            writeln!(
                out,
                "            if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                expr_ref, escaped
            )
            .unwrap();
            writeln!(out, "        }}").unwrap();
        }
        for f in &plain_fields {
            writeln!(
                out,
                "        if candidate.{} != *self.{}.read_untracked() {{",
                f.name, f.name
            )
            .unwrap();
            writeln!(
                out,
                "            self.__set_{}.set(candidate.{});",
                f.name, f.name
            )
            .unwrap();
            writeln!(out, "        }}").unwrap();
        }
        writeln!(out, "        Ok(())").unwrap();
        writeln!(out, "    }}").unwrap();
    }

    // Per-`atomic` zero-clone action + audited action + short-circuiting `can_*` / `_untracked` / `_memo` / `_blockers`
    for atomic in &s.atomics {
        let fn_name = to_snake_case(&atomic.name);
        let mut extra_params = Vec::new();
        let mut extra_args = Vec::new();
        let mut stepped_fields: HashSet<&str> = HashSet::new();

        for step in &atomic.steps {
            stepped_fields.insert(step.field.as_str());
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let is_unit_target = enum_map
                .get(base_ty)
                .and_then(|e| e.variants.iter().find(|v| v.name == step.to))
                .is_some_and(|v| v.fields.is_empty());
            if !is_unit_target {
                extra_params.push(format!("next_{}: {}", step.field, map_rust_type(&field.ty)));
                extra_args.push(format!("next_{}", step.field));
            }
        }

        // Wrapper `<atomic>(self, ...) -> Result<(), TransitionError>`
        writeln!(out).unwrap();
        writeln!(out, "    #[track_caller]").unwrap();
        if extra_params.is_empty() {
            writeln!(
                out,
                "    pub fn {}(self) -> Result<(), TransitionError> {{",
                fn_name
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "    pub fn {}(self, {}) -> Result<(), TransitionError> {{",
                fn_name,
                extra_params.join(", ")
            )
            .unwrap();
        }
        writeln!(
            out,
            "        self.{}_audited({}).map(|_| ())",
            fn_name,
            extra_args.join(", ")
        )
        .unwrap();
        writeln!(out, "    }}").unwrap();

        // Zero-clone `<atomic>_audited(self, ...) -> Result<Vec<TransitionRecord>, TransitionError>`
        writeln!(out).unwrap();
        writeln!(out, "    #[track_caller]").unwrap();
        if extra_params.is_empty() {
            writeln!(
                out,
                "    pub fn {}_audited(self) -> Result<Vec<TransitionRecord>, TransitionError> {{",
                fn_name
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "    pub fn {}_audited(self, {}) -> Result<Vec<TransitionRecord>, TransitionError> {{",
                fn_name,
                extra_params.join(", ")
            )
            .unwrap();
        }

        let mut req_entries: Vec<(String, String, Vec<&str>)> = Vec::new();
        for req in &atomic.requires {
            let rewritten =
                rewrite_system_expr(&req.expr, s, enum_map, all_enums, type_map, type_aliases);
            let used: Vec<&str> = s
                .fields
                .iter()
                .filter(|f| contains_self_field_ref(&rewritten, &format!("self.{}", f.name)))
                .map(|f| f.name.as_str())
                .collect();
            req_entries.push((req.expr.clone(), rewritten, used));
        }

        let need_read_untracked =
            !atomic.steps.is_empty() || req_entries.iter().any(|(_, _, u)| !u.is_empty());
        if !atomic.steps.is_empty() {
            writeln!(
                out,
                "        use leptos::prelude::{{ReadUntracked as _, Set as _}};"
            )
            .unwrap();
        } else if need_read_untracked {
            writeln!(out, "        use leptos::prelude::ReadUntracked as _;").unwrap();
        }

        // 1. Check `requires` with zero clones
        for (raw, rewritten, used) in &req_entries {
            let escaped = escape_rust_str(raw);
            let expr_ref = rewrite_store_ref_expr(rewritten, used);
            if used.is_empty() {
                writeln!(
                    out,
                    "        if !({}) {{ return Err(TransitionError::GuardFailed(\"{}\")); }}",
                    expr_ref, escaped
                )
                .unwrap();
            } else {
                writeln!(out, "        {{").unwrap();
                for fname in used {
                    writeln!(
                        out,
                        "            let __g_{} = self.{}.read_untracked();",
                        fname, fname
                    )
                    .unwrap();
                    writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname).unwrap();
                }
                writeln!(
                    out,
                    "            if !({}) {{ return Err(TransitionError::GuardFailed(\"{}\")); }}",
                    expr_ref, escaped
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
            }
        }

        if atomic.steps.is_empty() {
            writeln!(out, "        self.check_invariants()?;").unwrap();
            writeln!(out, "        Ok(Vec::new())").unwrap();
            writeln!(out, "    }}").unwrap();
        } else {
            // 2. Transition ONLY stepped fields (0 clones for untouched fields or wildcard no-ops)
            writeln!(
                out,
                "        let mut __records: Vec<TransitionRecord> = Vec::with_capacity({});",
                atomic.steps.len()
            )
            .unwrap();

            for step in &atomic.steps {
                let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
                let resolved_ty = resolve_alias_ty(&field.ty, type_aliases);
                let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
                let field_rust_ty = map_rust_type(&field.ty);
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

                writeln!(
                    out,
                    "        let __cand_{}: Option<{}> = {{",
                    step.field, field_rust_ty
                )
                .unwrap();
                if step.is_wildcard() {
                    if !is_unit_target {
                        writeln!(
                            out,
                            "            if {}.state_name() != \"{}\" {{",
                            next_expr, step.to
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "                let __from = (*self.{}.read_untracked()).state_name();",
                            step.field
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "                return Err(TransitionError::InvalidTransition {{ from: __from, event: \"{}\", to: {}.state_name() }});",
                            step.event, next_expr
                        )
                        .unwrap();
                        writeln!(out, "            }}").unwrap();
                    }
                    if target_has_self_loop {
                        writeln!(
                            out,
                            "            let __prev = (*self.{}.read_untracked()).clone();",
                            step.field
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "            let (__next, __rec) = __prev.transition_audited({}Event::{}, {})?;",
                            base_ty, step.event, next_expr
                        )
                        .unwrap();
                        writeln!(out, "            __records.push(__rec);").unwrap();
                        writeln!(
                            out,
                            "            if __next != *self.{}.read_untracked() {{ Some(__next) }} else {{ None }}",
                            step.field
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            out,
                            "            if (*self.{}.read_untracked()).state_name() == \"{}\" {{",
                            step.field, step.to
                        )
                        .unwrap();
                        writeln!(out, "                None").unwrap();
                        writeln!(out, "            }} else {{").unwrap();
                        writeln!(
                            out,
                            "                let __prev = (*self.{}.read_untracked()).clone();",
                            step.field
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "                let (__next, __rec) = __prev.transition_audited({}Event::{}, {})?;",
                            base_ty, step.event, next_expr
                        )
                        .unwrap();
                        writeln!(out, "                __records.push(__rec);").unwrap();
                        writeln!(
                            out,
                            "                if __next != *self.{}.read_untracked() {{ Some(__next) }} else {{ None }}",
                            step.field
                        )
                        .unwrap();
                        writeln!(out, "            }}").unwrap();
                    }
                } else {
                    writeln!(
                        out,
                        "            let __from = (*self.{}.read_untracked()).state_name();",
                        step.field
                    )
                    .unwrap();
                    writeln!(out, "            if __from != \"{}\" {{", step.from).unwrap();
                    writeln!(
                        out,
                        "                return Err(TransitionError::InvalidTransition {{ from: __from, event: \"{}\", to: \"{}\" }});",
                        step.event, step.to
                    )
                    .unwrap();
                    writeln!(out, "            }}").unwrap();
                    writeln!(
                        out,
                        "            let __prev = (*self.{}.read_untracked()).clone();",
                        step.field
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "            let (__next, __rec) = __prev.transition_audited({}Event::{}, {})?;",
                        base_ty, step.event, next_expr
                    )
                    .unwrap();
                    writeln!(out, "            __records.push(__rec);").unwrap();
                    writeln!(
                        out,
                        "            if __next != *self.{}.read_untracked() {{ Some(__next) }} else {{ None }}",
                        step.field
                    )
                    .unwrap();
                }
                writeln!(out, "        }};").unwrap();
            }

            // 3. Check ONLY system invariants whose referenced fields intersect `stepped_fields` (0 clones!)
            for (raw, rewritten, used) in &sys_invs {
                if !used.iter().any(|u| stepped_fields.contains(u)) {
                    continue;
                }
                let escaped = escape_rust_str(raw);
                let expr_ref = rewrite_store_ref_expr(rewritten, used);
                writeln!(out, "        {{").unwrap();
                for fname in used {
                    if stepped_fields.contains(fname) {
                        writeln!(out, "            let __g_{};", fname).unwrap();
                        writeln!(
                            out,
                            "            let __ref_{} = match &__cand_{} {{ Some(__v) => __v, None => {{ __g_{} = self.{}.read_untracked(); &*__g_{} }} }};",
                            fname, fname, fname, fname, fname
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            out,
                            "            let __g_{} = self.{}.read_untracked();",
                            fname, fname
                        )
                        .unwrap();
                        writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname)
                            .unwrap();
                    }
                }
                writeln!(
                    out,
                    "            if !({}) {{ return Err(TransitionError::InvariantViolation(\"{}\")); }}",
                    expr_ref, escaped
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
            }

            // 4. Commit ONLY changed stepped fields (Leptos 0.7 microtask-coalesces sequential `.set()`s)
            for step in &atomic.steps {
                writeln!(
                    out,
                    "        if let Some(__next) = __cand_{} {{",
                    step.field
                )
                .unwrap();
                writeln!(out, "            self.__set_{}.set(__next);", step.field).unwrap();
                writeln!(out, "        }}").unwrap();
            }
            writeln!(out, "        Ok(__records)").unwrap();
            writeln!(out, "    }}").unwrap();
        }

        // Precompute step checks (including enum-level `when` guards via `can_transition_from`)
        let mut step_check_specs: Vec<(String, String, String)> = Vec::new();
        for step in &atomic.steps {
            let field = s.fields.iter().find(|f| f.name == step.field).unwrap();
            let resolved_ty = resolve_alias_ty(&field.ty, type_aliases);
            let base_ty = resolved_ty.split('<').next().unwrap_or(resolved_ty);
            let Some(en) = enum_map.get(base_ty) else {
                continue;
            };
            let target_has_self_loop =
                en.variants
                    .iter()
                    .find(|v| v.name == step.to)
                    .is_some_and(|v| {
                        v.transitions
                            .iter()
                            .any(|t| t.target == step.to && t.event == step.event)
                    });
            let label = format!(
                "{}: {} -> {} on {}",
                step.field, step.from, step.to, step.event
            );
            if step.is_wildcard() {
                let all_unguarded = !target_has_self_loop
                    && en.variants.iter().all(|v| {
                        v.name == step.to
                            || v.transitions.iter().any(|t| {
                                t.target == step.to && t.event == step.event && t.guard.is_none()
                            })
                    });
                if all_unguarded {
                    continue;
                }
                let cond = if target_has_self_loop {
                    format!(
                        "(*__g).can_transition_from({}Event::{}, \"{}\")",
                        base_ty, step.event, step.to
                    )
                } else {
                    format!(
                        "(*__g).state_name() == \"{}\" || (*__g).can_transition_from({}Event::{}, \"{}\")",
                        step.to, base_ty, step.event, step.to
                    )
                };
                step_check_specs.push((step.field.clone(), cond, label));
            } else {
                let cond = format!(
                    "(*__g).state_name() == \"{}\" && (*__g).can_transition_from({}Event::{}, \"{}\")",
                    step.from, base_ty, step.event, step.to
                );
                step_check_specs.push((step.field.clone(), cond, label));
            }
        }

        // Emit `can_<atomic>` (tracked) and `can_<atomic>_untracked` (untracked), both zero-clone & short-circuiting
        for (suffix, trait_path, read_method) in [
            ("", "leptos::prelude::Read", "read"),
            (
                "_untracked",
                "leptos::prelude::ReadUntracked",
                "read_untracked",
            ),
        ] {
            let needs_trait =
                !step_check_specs.is_empty() || req_entries.iter().any(|(_, _, u)| !u.is_empty());
            writeln!(out).unwrap();
            writeln!(out, "    #[track_caller]").unwrap();
            writeln!(out, "    pub fn can_{}{}(self) -> bool {{", fn_name, suffix).unwrap();
            if needs_trait {
                writeln!(out, "        use {} as _;", trait_path).unwrap();
            }
            // Step checks FIRST so cheap state/guard checks short-circuit before high-frequency requires!
            for (fname, cond, _) in &step_check_specs {
                writeln!(
                    out,
                    "        if !{{ let __g = self.{}.{}(); {} }} {{ return false; }}",
                    fname, read_method, cond
                )
                .unwrap();
            }
            for (_, rewritten, used) in &req_entries {
                let expr_ref = rewrite_store_ref_expr(rewritten, used);
                if used.is_empty() {
                    writeln!(out, "        if !({}) {{ return false; }}", expr_ref).unwrap();
                } else {
                    writeln!(out, "        {{").unwrap();
                    for fname in used {
                        writeln!(
                            out,
                            "            let __g_{} = self.{}.{}();",
                            fname, fname, read_method
                        )
                        .unwrap();
                        writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname)
                            .unwrap();
                    }
                    writeln!(out, "            if !({}) {{ return false; }}", expr_ref).unwrap();
                    writeln!(out, "        }}").unwrap();
                }
            }
            writeln!(out, "        true").unwrap();
            writeln!(out, "    }}").unwrap();
        }

        // Emit `can_<atomic>_memo(self) -> leptos::prelude::Memo<bool>`
        writeln!(out).unwrap();
        writeln!(out, "    #[track_caller]").unwrap();
        writeln!(
            out,
            "    pub fn can_{}_memo(self) -> leptos::prelude::Memo<bool> {{",
            fn_name
        )
        .unwrap();
        writeln!(
            out,
            "        leptos::prelude::Memo::new(move |_| self.can_{}())",
            fn_name
        )
        .unwrap();
        writeln!(out, "    }}").unwrap();

        // Emit `can_<atomic>_blockers(self) -> Vec<&'static str>`
        let has_any_check = !step_check_specs.is_empty() || !req_entries.is_empty();
        writeln!(out).unwrap();
        writeln!(out, "    #[track_caller]").unwrap();
        writeln!(
            out,
            "    pub fn can_{}_blockers(self) -> Vec<&'static str> {{",
            fn_name
        )
        .unwrap();
        if !has_any_check {
            writeln!(out, "        Vec::new()").unwrap();
        } else {
            let needs_read =
                !step_check_specs.is_empty() || req_entries.iter().any(|(_, _, u)| !u.is_empty());
            if needs_read {
                writeln!(out, "        use leptos::prelude::Read as _;").unwrap();
            }
            writeln!(
                out,
                "        let mut __blockers: Vec<&'static str> = Vec::new();"
            )
            .unwrap();
            for (fname, cond, label) in &step_check_specs {
                writeln!(
                    out,
                    "        if !{{ let __g = self.{}.read(); {} }} {{ __blockers.push(\"{}\"); }}",
                    fname,
                    cond,
                    escape_rust_str(label)
                )
                .unwrap();
            }
            for (raw, rewritten, used) in &req_entries {
                let expr_ref = rewrite_store_ref_expr(rewritten, used);
                let escaped = escape_rust_str(raw);
                if used.is_empty() {
                    writeln!(
                        out,
                        "        if !({}) {{ __blockers.push(\"{}\"); }}",
                        expr_ref, escaped
                    )
                    .unwrap();
                } else {
                    writeln!(out, "        {{").unwrap();
                    for fname in used {
                        writeln!(
                            out,
                            "            let __g_{} = self.{}.read();",
                            fname, fname
                        )
                        .unwrap();
                        writeln!(out, "            let __ref_{} = &*__g_{};", fname, fname)
                            .unwrap();
                    }
                    writeln!(
                        out,
                        "            if !({}) {{ __blockers.push(\"{}\"); }}",
                        expr_ref, escaped
                    )
                    .unwrap();
                    writeln!(out, "        }}").unwrap();
                }
            }
            writeln!(out, "        __blockers").unwrap();
        }
        writeln!(out, "    }}").unwrap();
    }

    writeln!(out, "}}\n").unwrap();
}

fn contains_self_field_ref(expr: &str, needle: &str) -> bool {
    let bytes = expr.as_bytes();
    let nbytes = needle.as_bytes();
    let mut i = 0;
    while i + nbytes.len() <= bytes.len() {
        if &bytes[i..i + nbytes.len()] == nbytes {
            let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let next_ok = i + nbytes.len() == bytes.len()
                || !(bytes[i + nbytes.len()].is_ascii_alphanumeric()
                    || bytes[i + nbytes.len()] == b'_');
            if prev_ok && next_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Rewrites `self.<field>` to zero-clone `&T` references (`__ref_<field>` when followed by `.` or `[`,
/// otherwise `*__ref_<field>`).
fn rewrite_store_ref_expr(expr: &str, ref_fields: &[&str]) -> String {
    let mut out = expr.to_string();
    let mut sorted: Vec<&str> = ref_fields.to_vec();
    sorted.sort_by_key(|b| std::cmp::Reverse(b.len()));
    for fname in sorted {
        let needle = format!("self.{}", fname);
        let bytes = out.as_bytes();
        let nbytes = needle.as_bytes();
        let mut next = String::with_capacity(out.len() + 16);
        let mut i = 0;
        while i < bytes.len() {
            if i + nbytes.len() <= bytes.len() && &bytes[i..i + nbytes.len()] == nbytes {
                let prev_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let next_byte = bytes.get(i + nbytes.len()).copied();
                let next_ok = next_byte.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_'));
                if prev_ok && next_ok {
                    if matches!(next_byte, Some(b'.' | b'[')) {
                        write!(next, "__ref_{}", fname).unwrap();
                    } else {
                        write!(next, "*__ref_{}", fname).unwrap();
                    }
                    i += nbytes.len();
                    continue;
                }
            }
            next.push(bytes[i] as char);
            i += 1;
        }
        out = next;
    }
    out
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

fn emit_holes_blanket_wrapper(
    out: &mut String,
    trait_name: &str,
    wrapper: &str,
    holes: &[&HoleDef],
    is_async: bool,
) {
    if is_async {
        writeln!(out, "#[allow(async_fn_in_trait)]").unwrap();
    }
    writeln!(
        out,
        "impl<T: {} + ?Sized> {} for {}<T> {{",
        trait_name, trait_name, wrapper
    )
    .unwrap();
    for h in holes {
        let sig = format_rust_hole_sig(h, is_async);
        let arg_names: Vec<&str> = h.params.iter().map(|p| p.name.as_str()).collect();
        let await_suffix = if is_async { ".await" } else { "" };
        writeln!(
            out,
            "    {} {{ (**self).{}({}){} }}",
            sig,
            h.name,
            arg_names.join(", "),
            await_suffix
        )
        .unwrap();
    }
    writeln!(out, "}}\n").unwrap();
}

fn emit_holes_trait(out: &mut String, holes: &[&HoleDef], opts: &CodegenOptions) {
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
        if opts.reactive == ReactiveTarget::Leptos {
            emit_holes_blanket_wrapper(out, "PureHoles", "std::rc::Rc", &pure_holes, false);
            emit_holes_blanket_wrapper(out, "PureHoles", "std::sync::Arc", &pure_holes, false);
        }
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
        if opts.reactive == ReactiveTarget::Leptos {
            emit_holes_blanket_wrapper(out, "EffectHoles", "std::rc::Rc", &effect_holes, false);
            emit_holes_blanket_wrapper(out, "EffectHoles", "std::sync::Arc", &effect_holes, false);
        }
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
        if opts.reactive == ReactiveTarget::Leptos {
            emit_holes_blanket_wrapper(out, "AsyncHoles", "std::rc::Rc", &async_holes, true);
            emit_holes_blanket_wrapper(out, "AsyncHoles", "std::sync::Arc", &async_holes, true);
        }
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
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            let prev_is_path = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
            if !prev_is_dot && !prev_is_path && fields.iter().any(|f| f.name == ident) {
                let prev_non_ws = chars[..start]
                    .iter()
                    .rev()
                    .find(|c| !c.is_whitespace())
                    .copied();
                let next_non_ws = chars[i..].iter().find(|c| !c.is_whitespace()).copied();
                let sole_paren_arg = matches!(prev_non_ws, Some('(' | ','))
                    && matches!(next_non_ws, Some(',' | ')'));
                if sole_paren_arg {
                    out.push_str(&format!("*{}{}", prefix, ident));
                } else {
                    out.push_str(&format!("(*{}{})", prefix, ident));
                }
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

fn collection_element_enum<'a>(
    s: &SystemDef,
    field_name: &str,
    all_enums: &HashMap<&str, (&'a EnumDef, Option<String>)>,
    type_aliases: &HashMap<&str, &str>,
) -> Option<(&'a EnumDef, Option<String>)> {
    let f = s.fields.iter().find(|f| f.name == field_name)?;
    let resolved_ty = resolve_alias_ty(&f.ty, type_aliases).trim();
    let elem_ty = if let Some(inner) = resolved_ty
        .strip_prefix("Map<")
        .and_then(|r| r.strip_suffix('>'))
    {
        // Split top-level comma in `Map<K, V>`
        let mut depth = 0usize;
        let mut split_idx = None;
        for (idx, ch) in inner.char_indices() {
            match ch {
                '<' => depth += 1,
                '>' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    split_idx = Some(idx);
                    break;
                }
                _ => {}
            }
        }
        inner[split_idx? + 1..].trim()
    } else if let Some(inner) = resolved_ty
        .strip_prefix("Vec<")
        .or_else(|| resolved_ty.strip_prefix("Set<"))
        .and_then(|r| r.strip_suffix('>'))
    {
        inner.trim()
    } else {
        return None;
    };
    let resolved_elem = resolve_alias_ty(elem_ty, type_aliases);
    let base_ty = resolved_elem
        .split('<')
        .next()
        .unwrap_or(resolved_elem)
        .trim();
    all_enums.get(base_ty).map(|(e, p)| (*e, p.clone()))
}

#[allow(clippy::too_many_arguments)]
fn rewrite_system_expr_with_bound<'a>(
    expr: &str,
    s: &SystemDef,
    field_to_enum: &HashMap<&str, &'a EnumDef>,
    struct_field_to_enum: &HashMap<&str, (&'a EnumDef, Option<String>)>,
    all_enums: &HashMap<&str, (&'a EnumDef, Option<String>)>,
    variant_to_enum: &HashMap<&str, &str>,
    type_aliases: &HashMap<&str, &str>,
    bound_vars: &[String],
    bound_var_enums: &[(String, &'a EnumDef, Option<String>)],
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
            if ident == "forall"
                && let Some((var, col, body, next_i)) = parse_forall(&chars, i)
            {
                let iter_fn = collection_iter_method(s, &col, type_aliases);
                let mut next_bound = bound_vars.to_vec();
                next_bound.push(var.clone());
                let mut next_bound_enums = bound_var_enums.to_vec();
                if let Some((e, p)) = collection_element_enum(s, &col, all_enums, type_aliases) {
                    next_bound_enums.push((var.clone(), e, p));
                }
                let inner = rewrite_system_expr_with_bound(
                    &body,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    all_enums,
                    variant_to_enum,
                    type_aliases,
                    &next_bound,
                    &next_bound_enums,
                );
                out.push_str(&format!(
                    "self.{}.{}().all(|{}| {})",
                    col, iter_fn, var, inner
                ));
                active_field_enum = None;
                i = next_i;
                continue;
            }

            // `sum(<var> in <field> [where <pred>] => <body>)`
            if ident == "sum"
                && let Some((var, col, pred, body, next_i)) = parse_sum_binder(&chars, i)
            {
                let iter_fn = collection_iter_method(s, &col, type_aliases);
                let mut next_bound = bound_vars.to_vec();
                next_bound.push(var.clone());
                let mut next_bound_enums = bound_var_enums.to_vec();
                if let Some((e, p)) = collection_element_enum(s, &col, all_enums, type_aliases) {
                    next_bound_enums.push((var.clone(), e, p));
                }
                let inner_body = rewrite_system_expr_with_bound(
                    &body,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    all_enums,
                    variant_to_enum,
                    type_aliases,
                    &next_bound,
                    &next_bound_enums,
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
                        &next_bound_enums,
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

            // `count(<var> in <field> where <body>)`
            if ident == "count"
                && let Some((var, col, body, next_i)) = parse_paren_binder(&chars, i, "where")
            {
                let iter_fn = collection_iter_method(s, &col, type_aliases);
                let mut next_bound = bound_vars.to_vec();
                next_bound.push(var.clone());
                let mut next_bound_enums = bound_var_enums.to_vec();
                if let Some((e, p)) = collection_element_enum(s, &col, all_enums, type_aliases) {
                    next_bound_enums.push((var.clone(), e, p));
                }
                let inner = rewrite_system_expr_with_bound(
                    &body,
                    s,
                    field_to_enum,
                    struct_field_to_enum,
                    all_enums,
                    variant_to_enum,
                    type_aliases,
                    &next_bound,
                    &next_bound_enums,
                );
                out.push_str(&format!(
                    "self.{}.{}().filter(|{}| {}).count()",
                    col, iter_fn, var, inner
                ));
                active_field_enum = None;
                i = next_i;
                continue;
            }

            // Check for `<expr> is <Variant>` pattern (e.g., `b.subscription is Live` or `position is Closed`)
            if let Some((lhs_path, last_field, var_name, next_i)) =
                try_parse_is_variant(&ident, &chars, i)
            {
                let lhs_rust = if bound_vars.iter().any(|b| b == &ident) {
                    lhs_path.clone()
                } else if s.fields.iter().any(|f| f.name == ident) {
                    format!("self.{}", lhs_path)
                } else {
                    lhs_path.clone()
                };

                let target_enum: Option<(&EnumDef, Option<&str>)> = bound_var_enums
                    .iter()
                    .rev()
                    .find(|(b, _, _)| b == &lhs_path)
                    .map(|(_, e, p)| (*e, p.as_deref()))
                    .or_else(|| field_to_enum.get(last_field.as_str()).map(|&e| (e, None)))
                    .or_else(|| {
                        struct_field_to_enum
                            .get(last_field.as_str())
                            .map(|(e, p)| (*e, p.as_deref()))
                    })
                    .or_else(|| {
                        all_enums
                            .values()
                            .find(|(e, p)| {
                                p.is_none() && e.variants.iter().any(|v| v.name == var_name)
                            })
                            .map(|(e, _)| (*e, None))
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
    ty.replace("Map<", "BTreeMap<").replace("Set<", "BTreeSet<")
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
