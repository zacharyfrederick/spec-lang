use std::fs;
use std::path::PathBuf;
use std::process::Command;

use spec_lang::{check_source, compile_to_rust};

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e))
}

#[test]
fn all_repo_specs_pass_check() {
    let specs = [
        "docs/compiler.spec",
        "examples/position.spec",
        "examples/traffic_light.spec",
        "examples/webhook_retrying.spec",
        "examples/order_execution.spec",
        "examples/ingestion_pipeline.spec",
    ];

    for rel in specs {
        let src = repo_file(rel);
        if let Err(errs) = check_source(&src) {
            panic!("spec '{}' failed check:\n{}", rel, errs.join("\n"));
        }
    }
}

#[test]
fn rejects_unknown_target_state() {
    let src = r#"
        enum Bad {
            Start -> Ghost on Go,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("unknown state 'Ghost'")));
}

#[test]
fn rejects_unreachable_state() {
    let src = r#"
        enum Bad {
            Start -> Done on Finish,
            Done -> !,
            Orphan -> Done on Rescue,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Unreachable state 'Bad::Orphan'")));
}

#[test]
fn rejects_outgoing_transition_from_terminal_state() {
    let src = r#"
        enum Bad {
            Start -> Done on Finish,
            Done -> ! -> Start on Reopen,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Terminal state 'Bad::Done'")));
}

#[test]
fn rejects_invariant_for_nonexistent_transition() {
    let src = r#"
        enum Light {
            Red -> Green after 30s,
            Green -> Red after 30s,
        }
        invariant Light {
            Red -> Red { true; }
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.contains("does not match any declared transition")));
}

#[test]
fn generated_examples_compile_and_enforce_invariants() {
    let tmp = std::env::temp_dir().join("spec_lang_e2e");
    fs::create_dir_all(&tmp).unwrap();

    // 1. Verify all 5 concrete example specs compile with rustc --test and pass
    for (name, rel) in [
        ("position", "examples/position.spec"),
        ("traffic_light", "examples/traffic_light.spec"),
        ("webhook_retrying", "examples/webhook_retrying.spec"),
        ("order_execution", "examples/order_execution.spec"),
        ("ingestion_pipeline", "examples/ingestion_pipeline.spec"),
    ] {
        let src = repo_file(rel);
        let mut rust_code = compile_to_rust(&src).unwrap();

        if name == "position" {
            rust_code.push_str(
                r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_stop_monotonicity_and_quantity_invariant() {
        // Zero quantity violates state invariant
        let bad_qty = Position::Flat.transition(
            PositionEvent::Buy,
            Position::Long { entry: 100.0, quantity: 0, stop: 95.0 },
        );
        assert_eq!(bad_qty, Err(TransitionError::InvariantViolation("quantity > 0")));

        // Valid entry
        let pos = Position::Flat
            .transition(
                PositionEvent::Buy,
                Position::Long { entry: 100.0, quantity: 10, stop: 95.0 },
            )
            .expect("valid buy");

        // Raising stop succeeds
        let pos = pos
            .transition(
                PositionEvent::RaiseStop,
                Position::Long { entry: 100.0, quantity: 10, stop: 98.0 },
            )
            .expect("raising stop allowed");

        // Widening stop is rejected by compiled transition invariant
        let widened = pos.clone().transition(
            PositionEvent::RaiseStop,
            Position::Long { entry: 100.0, quantity: 10, stop: 90.0 },
        );
        assert_eq!(
            widened,
            Err(TransitionError::InvariantViolation("next.stop >= prev.stop"))
        );

        // Closing returns to Flat
        let flat = pos
            .transition(PositionEvent::Close, Position::Flat)
            .expect("close allowed");
        assert_eq!(flat, Position::Flat);
    }
}
"#,
            );
        }

        let rs_path = tmp.join(format!("{}.rs", name));
        let bin_path = tmp.join(format!("{}_test", name));
        fs::write(&rs_path, rust_code).unwrap();

        let status = Command::new("rustc")
            .arg("--edition=2024")
            .arg("--test")
            .arg(&rs_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .expect("failed to invoke rustc");
        assert!(status.success(), "rustc failed on generated '{}'", name);

        let run = Command::new(&bin_path)
            .status()
            .expect("failed to run generated test binary");
        assert!(run.success(), "generated tests failed for '{}'", name);
    }
}
