use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Item, SpecFile, UseDecl};
use crate::parser;

const STD_RESILIENCE: &str = include_str!("../std/resilience.spec");
const STD_SYNC: &str = include_str!("../std/sync.spec");
const STD_FLOW: &str = include_str!("../std/flow.spec");
const STD_NET: &str = include_str!("../std/net.spec");
const STD_OPS: &str = include_str!("../std/ops.spec");
const STD_UI: &str = include_str!("../std/ui.spec");

pub const STD_MODULES: &[&str] = &["resilience", "sync", "flow", "net", "ops", "ui"];

#[derive(Debug, Clone)]
pub struct LoadedPackage {
    pub root: SpecFile,
    pub root_source: String,
    /// Map from canonical module key (e.g. `"std::resilience"`, `"self::order"`) to parsed `SpecFile`.
    pub modules: BTreeMap<String, SpecFile>,
    /// Raw source text for each loaded module, keyed identically to `modules`.
    pub module_sources: BTreeMap<String, String>,
}

pub fn std_module_source(name: &str) -> Option<&'static str> {
    match name {
        "resilience" => Some(STD_RESILIENCE),
        "sync" => Some(STD_SYNC),
        "flow" => Some(STD_FLOW),
        "net" => Some(STD_NET),
        "ops" => Some(STD_OPS),
        "ui" => Some(STD_UI),
        _ => None,
    }
}

pub fn load_from_source(src: &str, base_dir: Option<&Path>) -> Result<LoadedPackage, Vec<String>> {
    let root = parser::parse(src).map_err(|e| vec![e])?;
    let mut modules = BTreeMap::new();
    let mut module_sources = BTreeMap::new();
    let mut visiting = HashSet::new();
    load_imports(
        &root,
        base_dir,
        &mut modules,
        &mut module_sources,
        &mut visiting,
    )?;
    Ok(LoadedPackage {
        root,
        root_source: src.to_string(),
        modules,
        module_sources,
    })
}

pub fn load_from_file(path: &Path) -> Result<LoadedPackage, Vec<String>> {
    let src = fs::read_to_string(path)
        .map_err(|e| vec![format!("failed to read '{}': {}", path.display(), e)])?;
    load_from_source(&src, path.parent())
}

pub fn canonical_module_key(path: &[String]) -> String {
    path.join("::")
}

pub fn rust_mod_ident(module_key: &str) -> String {
    // e.g. "std::resilience" -> "std_resilience", "self::order" -> "mod_order"
    let cleaned = module_key.replace("::", "_");
    if let Some(rest) = cleaned.strip_prefix("self_") {
        format!("mod_{}", rest)
    } else if let Some(rest) = cleaned.strip_prefix("super_") {
        format!("mod_{}", rest)
    } else {
        cleaned
    }
}

fn load_imports(
    file: &SpecFile,
    base_dir: Option<&Path>,
    modules: &mut BTreeMap<String, SpecFile>,
    module_sources: &mut BTreeMap<String, String>,
    visiting: &mut HashSet<String>,
) -> Result<(), Vec<String>> {
    for item in &file.items {
        let Item::Use(u) = item else { continue };
        let key = canonical_module_key(&u.module_path);
        if modules.contains_key(&key) {
            continue;
        }
        if !visiting.insert(key.clone()) {
            return Err(vec![format!(
                "{}:{}: circular import detected for module '{}'",
                u.span.line, u.span.col, key
            )]);
        }

        let (dep_src, dep_dir) = resolve_module_source(u, base_dir)?;
        let dep_spec =
            parser::parse(&dep_src).map_err(|e| vec![format!("in module '{}': {}", key, e)])?;
        load_imports(
            &dep_spec,
            dep_dir.as_deref(),
            modules,
            module_sources,
            visiting,
        )?;
        visiting.remove(&key);
        module_sources.insert(key.clone(), dep_src);
        modules.insert(key, dep_spec);
    }
    Ok(())
}

fn resolve_module_source(
    u: &UseDecl,
    base_dir: Option<&Path>,
) -> Result<(String, Option<PathBuf>), Vec<String>> {
    let path = &u.module_path;
    if path.first().map(|s| s.as_str()) == Some("std") {
        if path.len() != 2 {
            return Err(vec![format!(
                "{}:{}: invalid std module path '{}' (expected `std::<module>`)",
                u.span.line,
                u.span.col,
                path.join("::")
            )]);
        }
        let mod_name = &path[1];
        let src = std_module_source(mod_name).ok_or_else(|| {
            vec![format!(
                "{}:{}: unknown std module '{}' (available: {})",
                u.span.line,
                u.span.col,
                mod_name,
                STD_MODULES
                    .iter()
                    .map(|m| format!("std::{}", m))
                    .collect::<Vec<_>>()
                    .join(", ")
            )]
        })?;
        return Ok((src.to_string(), None));
    }

    // Local relative module: `self::foo` or `super::foo` or `foo`
    let Some(dir) = base_dir else {
        return Err(vec![format!(
            "{}:{}: cannot resolve local module '{}' without a base file path",
            u.span.line,
            u.span.col,
            path.join("::")
        )]);
    };

    let mut target = dir.to_path_buf();
    let mut segs = path.iter().peekable();
    while let Some(seg) = segs.peek() {
        match seg.as_str() {
            "self" => {
                segs.next();
            }
            "super" => {
                segs.next();
                target = target.parent().unwrap_or(&target).to_path_buf();
            }
            _ => break,
        }
    }
    let remaining: Vec<&String> = segs.collect();
    if remaining.is_empty() {
        return Err(vec![format!(
            "{}:{}: empty module path in `use`",
            u.span.line, u.span.col
        )]);
    }
    for (i, seg) in remaining.iter().enumerate() {
        if i + 1 == remaining.len() {
            target.push(format!("{}.spec", seg));
        } else {
            target.push(seg);
        }
    }

    let src = fs::read_to_string(&target).map_err(|e| {
        vec![format!(
            "{}:{}: failed to load module '{}' from '{}': {}",
            u.span.line,
            u.span.col,
            path.join("::"),
            target.display(),
            e
        )]
    })?;
    Ok((src, target.parent().map(|p| p.to_path_buf())))
}
