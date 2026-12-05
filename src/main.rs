use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use spec_lang::{check_file, compile_file_to_rust};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage:");
        eprintln!("  specc check <file.spec>");
        eprintln!("  specc build <file.spec> [-o <output.rs>]");
        process::exit(2);
    }

    let cmd = args[1].as_str();
    let input = PathBuf::from(&args[2]);

    match cmd {
        "check" => match check_file(&input) {
            Ok(pkg) => {
                println!(
                    "ok: {} ({} items, {} imported modules verified)",
                    input.display(),
                    pkg.root.items.len(),
                    pkg.modules.len()
                );
            }
            Err(errs) => {
                for e in errs {
                    eprintln!("error: {}", e);
                }
                process::exit(1);
            }
        },
        "build" => {
            let mut out_path: Option<PathBuf> = None;
            let mut i = 3;
            while i < args.len() {
                if args[i] == "-o" && i + 1 < args.len() {
                    out_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("error: unexpected argument '{}'", args[i]);
                    process::exit(2);
                }
            }

            match compile_file_to_rust(&input) {
                Ok(rust_code) => {
                    if let Some(path) = out_path {
                        if let Err(e) = fs::write(&path, &rust_code) {
                            eprintln!("error: failed to write '{}': {}", path.display(), e);
                            process::exit(1);
                        }
                        println!("built: {} -> {}", input.display(), path.display());
                    } else {
                        print!("{}", rust_code);
                    }
                }
                Err(errs) => {
                    for e in errs {
                        eprintln!("error: {}", e);
                    }
                    process::exit(1);
                }
            }
        }
        other => {
            eprintln!("error: unknown command '{}' (expected 'check' or 'build')", other);
            process::exit(2);
        }
    }
}
