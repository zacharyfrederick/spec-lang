use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use spec_lang::ast::Item;
use spec_lang::codegen::{
    CodegenOptions, ReactiveTarget, generate_holes_scaffold, generate_rust_package,
    generate_rust_package_with_options, generate_rust_std_modules, parse_external_mod_arg,
    validate_codegen_options, validate_rust_module_path,
};
use spec_lang::codegen_python::{generate_python_holes_scaffold, generate_python_package};
use spec_lang::hash::{
    compute_spec_hash_with_options, compute_std_spec_hash, verify_generated_sync,
};
use spec_lang::inspect::inspect_package_json;
use spec_lang::loader::{STD_MODULES, std_module_source};
use spec_lang::{check_file, compile_file_to_python, compile_file_to_rust, verify_file};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        process::exit(0);
    }

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print_help();
        }
        "-V" | "--version" => {
            println!("specc {}", VERSION);
        }
        "check" => cmd_check(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "test" => cmd_test(&args[1..]),
        "new" => cmd_new(&args[1..]),
        "std" => cmd_std(&args[1..]),
        other => {
            eprintln!("error: unknown command '{}'\n", other);
            print_help();
            process::exit(2);
        }
    }
}

fn print_help() {
    println!(
        "specc {VERSION} — spec-lang v1 compiler

USAGE:
    specc <COMMAND> [OPTIONS]

COMMANDS:
    check <path>...            Validate one or more .spec files or directories
    verify <path>...           Model-check finite systems & print counterexample traces
    build <file.spec> [OPTS]   Compile a .spec file to Rust or Python
                                 --target <rust|python>  Codegen target (default: rust)
                                 --serde                 Derive serde::Serialize/Deserialize (rust only)
                                 --reactive <leptos>     Emit fine-grained reactive stores (rust only)
                                 --reactive-cfg <feat>   Gate emitted reactive stores behind #[cfg(feature = \"<feat>\")]
                                 --external-std <path>   Reference shared std::* module via `pub use <path>::std_*` (rust only)
                                 --external-mod <k=path> Reference shared local module via `pub use <path> as mod_<k>` (repeatable, rust only)
                                 --only-types            Emit only domain types, aliases, value enums, and pure fns (rust only)
                                 --only-system <Name>    Emit only named root system(s) + referenced FSMs (repeatable, rust only)
                                 -o <out>                Write output to file (default: stdout)
                                 --check                 Verify <out> matches spec & was not hand-edited
                                 --holes <file>          Scaffold starter Holes (no overwrite)
                                 --force                 Overwrite existing --holes file
    inspect <file.spec> [OPTS] Emit spec graph, types, invariants, and holes as JSON
                                 --json                  Output pretty JSON (default)
    test <path>... [OPTS]      Compile .spec file(s) and run `rustc --test` (or `python3`)
                                 --target <rust|python>  Target to test (default: rust)
    new <name>                 Scaffold a ready-to-run Cargo crate wired to app.spec
    std [module | emit]        List embedded std:: modules, print a spec, or emit shared Rust std
                                 emit [--serde] [--check] [-o <out>]  Emit all std::* modules to one Rust file

FLAGS:
    -h, --help                 Show this help message
    -V, --version              Print version"
    );
}

fn collect_spec_files(paths: &[String]) -> Vec<PathBuf> {
    if paths.is_empty() {
        eprintln!("error: expected at least one .spec file or directory");
        process::exit(2);
    }
    let mut out = Vec::new();
    for p in paths {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            let mut entries: Vec<PathBuf> = match fs::read_dir(&pb) {
                Ok(rd) => rd
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("spec"))
                    .collect(),
                Err(e) => {
                    eprintln!("error: failed to read directory '{}': {}", pb.display(), e);
                    process::exit(1);
                }
            };
            entries.sort();
            out.extend(entries);
        } else {
            out.push(pb);
        }
    }
    if out.is_empty() {
        eprintln!("error: no .spec files found");
        process::exit(1);
    }
    out
}

fn cmd_check(args: &[String]) {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc check <file.spec | dir>...");
        return;
    }
    let files = collect_spec_files(args);
    let mut failed = 0;

    for input in &files {
        match check_file(input) {
            Ok(pkg) => {
                println!(
                    "ok: {} ({} items, {} imported modules)",
                    input.display(),
                    pkg.root.items.len(),
                    pkg.modules.len()
                );
            }
            Err(errs) => {
                failed += 1;
                for e in errs {
                    eprintln!("error [{}]: {}", input.display(), e);
                }
            }
        }
    }

    if failed > 0 {
        eprintln!(
            "\ncheck failed: {}/{} spec(s) had errors",
            failed,
            files.len()
        );
        process::exit(1);
    }
}

fn cmd_verify(args: &[String]) {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc verify <file.spec | dir>...");
        return;
    }
    let files = collect_spec_files(args);
    let mut failed = 0;

    for input in &files {
        match verify_file(input) {
            Ok(report) => {
                for d in &report.deadlocks {
                    eprintln!("deadlock [{}]: {}", input.display(), d);
                }
                for sys in &report.systems {
                    if let Some(ce) = &sys.counterexample {
                        eprintln!(
                            "COUNTEREXAMPLE [{}] in system `{}`:",
                            input.display(),
                            ce.system
                        );
                        eprintln!("  violated invariant: {}", ce.invariant);
                        let init_s: Vec<String> = ce
                            .initial
                            .iter()
                            .map(|(k, v)| format!("{}: {}", k, v))
                            .collect();
                        eprintln!("  initial: {{ {} }}", init_s.join(", "));
                        for (idx, step) in ce.trace.iter().enumerate() {
                            eprintln!(
                                "  step {}:  {}.{} -> {}",
                                idx + 1,
                                step.field,
                                step.event,
                                step.next_state
                            );
                        }
                        let reached_s: Vec<String> = ce
                            .reached
                            .iter()
                            .map(|(k, v)| format!("{}: {}", k, v))
                            .collect();
                        eprintln!("  reached: {{ {} }}", reached_s.join(", "));
                    } else {
                        println!(
                            "verified: {} system `{}` ({} reachable states, 0 violations)",
                            input.display(),
                            sys.system,
                            sys.states_explored
                        );
                    }
                }
                for skipped in &report.skipped_systems {
                    println!(
                        "skipped: {} system `{}` ({})",
                        input.display(),
                        skipped.system,
                        skipped.reason
                    );
                }
                for warn in &report.warnings {
                    eprintln!("warning [{}]: {}", input.display(), warn);
                }
                if report.systems.is_empty()
                    && report.skipped_systems.is_empty()
                    && report.deadlocks.is_empty()
                {
                    println!("verified: {} (0 deadlocks)", input.display());
                }
                if report.has_failures() {
                    failed += 1;
                }
            }
            Err(errs) => {
                failed += 1;
                for e in errs {
                    eprintln!("error [{}]: {}", input.display(), e);
                }
            }
        }
    }

    if failed > 0 {
        eprintln!(
            "\nverify failed: {}/{} spec(s) found violations",
            failed,
            files.len()
        );
        process::exit(1);
    }
}

fn cmd_build(args: &[String]) {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Usage: specc build <file.spec> [--target rust|python] [--serde] [--reactive leptos] [--reactive-cfg <feature>] [--external-std <rust_mod_path>] [--external-mod <name=rust_mod_path>]... [--only-types | --only-system <Name>...] [-o <output>] [--check] [--holes <holes>] [--force]"
        );
        return;
    }

    let mut input: Option<PathBuf> = None;
    let mut target = "rust".to_string();
    let mut out_path: Option<PathBuf> = None;
    let mut holes_path: Option<PathBuf> = None;
    let mut force = false;
    let mut check_sync = false;
    let mut serde = false;
    let mut reactive = ReactiveTarget::None;
    let mut reactive_cfg: Option<String> = None;
    let mut external_std: Option<String> = None;
    let mut external_mods: BTreeMap<String, String> = BTreeMap::new();
    let mut only_types = false;
    let mut only_systems: BTreeSet<String> = BTreeSet::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected 'rust' or 'python' after '{}'", args[i]);
                    process::exit(2);
                }
                target = args[i + 1].clone();
                i += 2;
            }
            "-o" | "--out" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected path after '{}'", args[i]);
                    process::exit(2);
                }
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--holes" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected path after '--holes'");
                    process::exit(2);
                }
                holes_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            "--check" => {
                check_sync = true;
                i += 1;
            }
            "--serde" => {
                serde = true;
                i += 1;
            }
            "--reactive" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected 'leptos' after '--reactive'");
                    process::exit(2);
                }
                match args[i + 1].as_str() {
                    "leptos" => reactive = ReactiveTarget::Leptos,
                    other => {
                        eprintln!(
                            "error: unsupported reactive target '{}' (expected 'leptos')",
                            other
                        );
                        process::exit(2);
                    }
                }
                i += 2;
            }
            "--reactive-cfg" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected Cargo feature name after '--reactive-cfg'");
                    process::exit(2);
                }
                let feat = args[i + 1].trim();
                if feat.is_empty()
                    || !feat
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    eprintln!(
                        "error: invalid feature name '{}' after '--reactive-cfg'",
                        args[i + 1]
                    );
                    process::exit(2);
                }
                reactive_cfg = Some(feat.to_string());
                i += 2;
            }
            "--external-std" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected Rust module path after '--external-std'");
                    process::exit(1);
                }
                match validate_rust_module_path(&args[i + 1]) {
                    Ok(valid) => external_std = Some(valid),
                    Err(err) => {
                        eprintln!("error: {}", err);
                        process::exit(1);
                    }
                }
                i += 2;
            }
            arg if arg.starts_with("--external-std=") => {
                let raw = &arg["--external-std=".len()..];
                match validate_rust_module_path(raw) {
                    Ok(valid) => external_std = Some(valid),
                    Err(err) => {
                        eprintln!("error: {}", err);
                        process::exit(1);
                    }
                }
                i += 1;
            }
            "--external-mod" => {
                if i + 1 >= args.len() {
                    eprintln!(
                        "error: expected '<spec_mod_name>=<rust_module_path>' after '--external-mod'"
                    );
                    process::exit(1);
                }
                match parse_external_mod_arg(&args[i + 1]) {
                    Ok((name, rust_path)) => {
                        external_mods.insert(name, rust_path);
                    }
                    Err(err) => {
                        eprintln!("error: {}", err);
                        process::exit(1);
                    }
                }
                i += 2;
            }
            arg if arg.starts_with("--external-mod=") => {
                let raw = &arg["--external-mod=".len()..];
                match parse_external_mod_arg(raw) {
                    Ok((name, rust_path)) => {
                        external_mods.insert(name, rust_path);
                    }
                    Err(err) => {
                        eprintln!("error: {}", err);
                        process::exit(1);
                    }
                }
                i += 1;
            }
            "--only-types" => {
                only_types = true;
                i += 1;
            }
            "--only-system" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected system name after '--only-system'");
                    process::exit(1);
                }
                let sys_name = args[i + 1].trim();
                if sys_name.is_empty() {
                    eprintln!("error: system name after '--only-system' must not be empty");
                    process::exit(1);
                }
                only_systems.insert(sys_name.to_string());
                i += 2;
            }
            arg if arg.starts_with("--only-system=") => {
                let sys_name = arg["--only-system=".len()..].trim();
                if sys_name.is_empty() {
                    eprintln!("error: system name after '--only-system=' must not be empty");
                    process::exit(1);
                }
                only_systems.insert(sys_name.to_string());
                i += 1;
            }
            other if !other.starts_with('-') && input.is_none() => {
                input = Some(PathBuf::from(other));
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument '{}'", other);
                process::exit(2);
            }
        }
    }

    let Some(input) = input else {
        eprintln!("error: expected a .spec input file");
        process::exit(2);
    };

    if target != "rust" && target != "python" {
        eprintln!(
            "error: unsupported target '{}' (expected 'rust' or 'python')",
            target
        );
        process::exit(2);
    }

    if serde && target != "rust" {
        eprintln!("error: '--serde' is only supported for '--target rust'");
        process::exit(2);
    }

    if reactive != ReactiveTarget::None && target != "rust" {
        eprintln!("error: '--reactive' is only supported for '--target rust'");
        process::exit(2);
    }

    if reactive_cfg.is_some() && reactive == ReactiveTarget::None {
        eprintln!("error: '--reactive-cfg' requires '--reactive leptos'");
        process::exit(2);
    }

    if external_std.is_some() && target != "rust" {
        eprintln!("error: '--external-std' is only supported for '--target rust'");
        process::exit(1);
    }

    if !external_mods.is_empty() && target != "rust" {
        eprintln!("error: '--external-mod' is only supported for '--target rust'");
        process::exit(1);
    }

    if (only_types || !only_systems.is_empty()) && target != "rust" {
        eprintln!(
            "error: '--only-types' and '--only-system' are only supported for '--target rust'"
        );
        process::exit(1);
    }

    if only_types && !only_systems.is_empty() {
        eprintln!("error: '--only-types' cannot be combined with '--only-system'");
        process::exit(1);
    }

    if only_types && reactive != ReactiveTarget::None {
        eprintln!("error: '--only-types' cannot be combined with '--reactive'");
        process::exit(1);
    }

    let pkg = match check_file(&input) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                eprintln!("error: {}", e);
            }
            process::exit(1);
        }
    };

    let codegen_opts = CodegenOptions {
        serde,
        reactive,
        reactive_cfg,
        external_std,
        external_mods,
        only_types,
        only_systems,
    };

    if target == "rust"
        && let Err(err) = validate_codegen_options(&pkg, &codegen_opts)
    {
        eprintln!("error: {}", err);
        process::exit(1);
    }

    if check_sync {
        let Some(path) = &out_path else {
            eprintln!("error: `--check` requires `-o <generated-file>`");
            process::exit(2);
        };
        let existing = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "error: failed to read generated file '{}' ({}) — run `specc build` first",
                    path.display(),
                    e
                );
                process::exit(1);
            }
        };
        let expected_spec_hash = compute_spec_hash_with_options(
            &pkg,
            codegen_opts.external_std.as_deref(),
            &codegen_opts.external_mods,
            codegen_opts.only_types,
            &codegen_opts.only_systems,
        );
        let comment_prefix = if target == "python" { "#" } else { "//" };
        match verify_generated_sync(&existing, &expected_spec_hash, comment_prefix) {
            Ok(()) => {
                println!(
                    "ok (in sync): {} <-> {} (spec-hash: {})",
                    input.display(),
                    path.display(),
                    expected_spec_hash
                );
                return;
            }
            Err(err) => {
                eprintln!("error [{}]: {}", path.display(), err);
                process::exit(1);
            }
        }
    }

    let generated = if target == "python" {
        generate_python_package(&pkg)
    } else {
        generate_rust_package_with_options(&pkg, codegen_opts)
    };

    if let Some(path) = &out_path {
        write_with_parents(path, &generated);
        println!(
            "built ({}): {} -> {}",
            target,
            input.display(),
            path.display()
        );
    } else {
        print!("{}", generated);
    }

    if let Some(hpath) = &holes_path {
        if hpath.exists() && !force {
            println!(
                "skipped: {} already exists (pass --force to overwrite)",
                hpath.display()
            );
        } else {
            let gen_mod = out_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .unwrap_or("gen_spec");
            let scaffold = if target == "python" {
                generate_python_holes_scaffold(&pkg, gen_mod)
            } else {
                generate_holes_scaffold(&pkg, gen_mod)
            };
            write_with_parents(hpath, &scaffold);
            println!("scaffolded holes ({}): {}", target, hpath.display());
        }
    }
}

fn cmd_inspect(args: &[String]) {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc inspect <file.spec> [--json]");
        return;
    }

    let mut input: Option<PathBuf> = None;
    for arg in args {
        match arg.as_str() {
            "--json" => {}
            other if !other.starts_with('-') && input.is_none() => {
                input = Some(PathBuf::from(other));
            }
            other => {
                eprintln!("error: unexpected argument '{}'", other);
                process::exit(2);
            }
        }
    }

    let Some(input) = input else {
        eprintln!("error: expected a .spec input file");
        process::exit(2);
    };

    let pkg = match check_file(&input) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                eprintln!("error [{}]: {}", input.display(), e);
            }
            process::exit(1);
        }
    };

    print!("{}", inspect_package_json(&pkg));
}

fn cmd_test(args: &[String]) {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc test [--target rust|python] <file.spec | dir>...");
        return;
    }

    let mut target = "rust".to_string();
    let mut path_args = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "--target" || args[i] == "-t") && i + 1 < args.len() {
            target = args[i + 1].clone();
            i += 2;
        } else {
            path_args.push(args[i].clone());
            i += 1;
        }
    }
    if target != "rust" && target != "python" {
        eprintln!(
            "error: unsupported target '{}' (expected 'rust' or 'python')",
            target
        );
        process::exit(2);
    }

    let files = collect_spec_files(&path_args);
    let tmp = env::temp_dir().join(format!("specc_test_{}", process::id()));
    if let Err(e) = fs::create_dir_all(&tmp) {
        eprintln!("error: failed to create temp dir: {}", e);
        process::exit(1);
    }

    let mut failed = 0;
    for (idx, input) in files.iter().enumerate() {
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("spec");

        if target == "python" {
            let py_code = match compile_file_to_python(input) {
                Ok(code) => code,
                Err(errs) => {
                    failed += 1;
                    for e in errs {
                        eprintln!("error [{}]: {}", input.display(), e);
                    }
                    continue;
                }
            };
            let py_path = tmp.join(format!("{}_{}.py", idx, stem));
            write_with_parents(&py_path, &py_code);
            let run = Command::new("python3").arg(&py_path).output();
            match run {
                Ok(out) if out.status.success() => {
                    println!("test ok (python): {}", input.display());
                }
                Ok(out) => {
                    failed += 1;
                    eprintln!("python3 failed for {}:", input.display());
                    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
                }
                Err(e) => {
                    eprintln!("error: failed to invoke python3: {}", e);
                    process::exit(1);
                }
            }
            continue;
        }

        let rust_code = match compile_file_to_rust(input) {
            Ok(code) => code,
            Err(errs) => {
                failed += 1;
                for e in errs {
                    eprintln!("error [{}]: {}", input.display(), e);
                }
                continue;
            }
        };

        let rs_path = tmp.join(format!("{}_{}.rs", idx, stem));
        let bin_path = tmp.join(format!("{}_{}_bin", idx, stem));
        write_with_parents(&rs_path, &rust_code);

        let compile = Command::new("rustc")
            .arg("--edition=2024")
            .arg("--test")
            .arg(&rs_path)
            .arg("-o")
            .arg(&bin_path)
            .output();

        match compile {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                failed += 1;
                eprintln!("rustc failed for {}:", input.display());
                eprintln!("{}", String::from_utf8_lossy(&out.stderr));
                continue;
            }
            Err(e) => {
                eprintln!("error: failed to invoke rustc: {}", e);
                process::exit(1);
            }
        }

        let run = Command::new(&bin_path).output();
        match run {
            Ok(out) if out.status.success() => {
                println!("test ok: {}", input.display());
            }
            Ok(out) => {
                failed += 1;
                eprintln!("tests failed for {}:", input.display());
                eprintln!("{}", String::from_utf8_lossy(&out.stdout));
                eprintln!("{}", String::from_utf8_lossy(&out.stderr));
            }
            Err(e) => {
                failed += 1;
                eprintln!("error running test binary for {}: {}", input.display(), e);
            }
        }
    }

    let _ = fs::remove_dir_all(&tmp);
    if failed > 0 {
        eprintln!("\ntest failed: {}/{} spec(s) failed", failed, files.len());
        process::exit(1);
    }
    println!(
        "\nall {} spec(s) compiled and passed ({})",
        files.len(),
        target
    );
}

fn cmd_new(args: &[String]) {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc new <project-dir>");
        return;
    }

    let dir = PathBuf::from(&args[0]);
    if dir.exists() {
        eprintln!("error: target directory '{}' already exists", dir.display());
        process::exit(1);
    }

    let pkg_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("spec_app")
        .replace('-', "_");

    let starter_spec = r#"use std::resilience::Retrying;

type TaskConfig {
    endpoint: String,
}

system App {
    config: TaskConfig,
    delivery: Retrying<String, u16> = Idle,
}

effect send_request(endpoint: String, payload: String) -> Result<u16, String> implement;
"#;

    let spec_path = dir.join("app.spec");
    write_with_parents(&spec_path, starter_spec);

    let pkg = check_file(&spec_path).expect("starter spec must be valid");
    let gen_rust = generate_rust_package(&pkg);
    let holes_rust = generate_holes_scaffold(&pkg, "gen_spec");

    let cargo_toml = format!(
        r#"[package]
name = "{pkg_name}"
version = "0.1.0"
edition = "2024"

[dependencies]
"#
    );

    let main_rs = r#"mod gen_spec;
mod holes;

use gen_spec::{App, Retrying, RetryingEvent, TaskConfig};

fn main() {
    let cfg = TaskConfig {
        endpoint: "https://example.com/webhook".to_string(),
    };
    let mut app = App::new(cfg).expect("initial state is valid");
    app.delivery = app
        .delivery
        .transition(
            RetryingEvent::Start,
            Retrying::InFlight {
                req: "hello".to_string(),
                attempt: 1,
            },
        )
        .expect("start transition is valid");
    println!("current state: {}", app.delivery.state_name());
}
"#;

    let claude_md = r#"# Agent & Contributor Guidelines (Spec-First)

This project is driven by `app.spec` compiled with `specc`.

## Mandatory Spec-First Workflow

1. **Always update `app.spec` first** before changing any state, transition, guard, invariant, or `Holes` signature. Show the `.spec` diff for review before writing implementation code.
2. **Never hand-edit `src/gen_spec.rs`** — it is generated by `specc` and protected by `spec-hash` / `body-hash` headers.
3. **Regenerate and verify after every spec change:**
   ```bash
   specc check app.spec
   specc verify app.spec
   specc build app.spec -o src/gen_spec.rs
   cargo test
   ```
4. **Implement side effects and pure helpers only in `src/holes.rs`** (conforming to the generated `Holes` trait).
5. **Before committing or opening a PR, verify spec/code sync:**
   ```bash
   specc build --check app.spec -o src/gen_spec.rs
   ```
"#;

    write_with_parents(&dir.join("Cargo.toml"), &cargo_toml);
    write_with_parents(&dir.join("CLAUDE.md"), claude_md);
    write_with_parents(&dir.join("src/gen_spec.rs"), &gen_rust);
    write_with_parents(&dir.join("src/holes.rs"), &holes_rust);
    write_with_parents(&dir.join("src/main.rs"), main_rs);

    println!("created spec-lang Rust project at '{}'", dir.display());
    println!("  - app.spec          (edit your specification here)");
    println!("  - CLAUDE.md         (spec-first rules for AI coding agents)");
    println!("  - src/gen_spec.rs   (generated by specc — do not hand-edit)");
    println!("  - src/holes.rs      (implement `Holes` here)");
    println!("  - src/main.rs       (driver entrypoint)");
    println!("\nNext:");
    println!("  cd {} && cargo test", dir.display());
}

fn cmd_std(args: &[String]) {
    if args.first().map(|s| s.as_str()) == Some("emit") {
        cmd_std_emit(&args[1..]);
        return;
    }

    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Usage:\n  specc std                                         List embedded std:: modules\n  specc std <module>                                Print a module's full specification ({})\n  specc std emit [--serde] [--check] [-o <output>]  Emit all std::* modules to a single Rust file",
            STD_MODULES.join(" | ")
        );
        return;
    }

    if let Some(name) = args.first() {
        match std_module_source(name) {
            Some(src) => print!("{}", src),
            None => {
                eprintln!(
                    "error: unknown std module '{}' (available: {})",
                    name,
                    STD_MODULES.join(", ")
                );
                process::exit(1);
            }
        }
        return;
    }

    println!("Embedded standard library modules:\n");
    for name in STD_MODULES {
        let src = std_module_source(name).unwrap();
        let pkg = spec_lang::check_source(src).unwrap();
        let exports: Vec<String> = pkg
            .root
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Enum(e) => {
                    if e.type_params.is_empty() {
                        Some(e.name.clone())
                    } else {
                        Some(format!("{}<{}>", e.name, e.type_params.join(", ")))
                    }
                }
                Item::Type(t) => Some(t.name.clone()),
                Item::TypeAlias(ta) => Some(ta.name.clone()),
                Item::TypeUnion(tu) => Some(tu.name.clone()),
                _ => None,
            })
            .collect();
        println!("  std::{:<12} {}", name, exports.join(", "));
    }
    println!(
        "\nRun `specc std <module>` to print a module's full specification, or `specc std emit [-o <file>]` to emit a shared Rust std module."
    );
}

fn cmd_std_emit(args: &[String]) {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("Usage: specc std emit [--serde] [--check] [-o <output>]");
        return;
    }

    let mut serde = false;
    let mut check_sync = false;
    let mut out_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--serde" => {
                serde = true;
                i += 1;
            }
            "--check" => {
                check_sync = true;
                i += 1;
            }
            "-o" | "--out" => {
                if i + 1 >= args.len() {
                    eprintln!("error: expected path after '{}'", args[i]);
                    process::exit(1);
                }
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            other => {
                eprintln!("error: unexpected argument '{}' in `specc std emit`", other);
                process::exit(1);
            }
        }
    }

    if check_sync {
        let Some(path) = &out_path else {
            eprintln!("error: `--check` requires `-o <generated-file>`");
            process::exit(1);
        };
        let existing = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "error: failed to read generated file '{}' ({}) — run `specc std emit` first",
                    path.display(),
                    e
                );
                process::exit(1);
            }
        };
        let expected_spec_hash = compute_std_spec_hash(serde);
        match verify_generated_sync(&existing, &expected_spec_hash, "//") {
            Ok(()) => {
                println!(
                    "ok (in sync): std::* <-> {} (spec-hash: {})",
                    path.display(),
                    expected_spec_hash
                );
                return;
            }
            Err(err) => {
                eprintln!("error [{}]: {}", path.display(), err);
                process::exit(1);
            }
        }
    }

    let generated = generate_rust_std_modules(serde);
    if let Some(path) = &out_path {
        write_with_parents(path, &generated);
        println!("built (rust): std::* -> {}", path.display());
    } else {
        print!("{}", generated);
    }
}

fn write_with_parents(path: &Path, content: &str) {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(e) = fs::create_dir_all(parent)
    {
        eprintln!(
            "error: failed to create directory '{}': {}",
            parent.display(),
            e
        );
        process::exit(1);
    }
    if let Err(e) = fs::write(path, content) {
        eprintln!("error: failed to write '{}': {}", path.display(), e);
        process::exit(1);
    }
}
